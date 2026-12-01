//! مدیریت مدل‌ها: فهرست، دانلود با پیشرفت، کش، جریان زنده

use crate::Result;
use farsiscribe_core::error::Error;
use parking_lot::Mutex;
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::Emitter;

/// مشخصات یک مدل Whisper
#[derive(Debug, Clone, serde::Serialize)]
pub struct ModelInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub size_mb: u64,
    pub desc: &'static str,
}

/// فهرست مدل‌های قابل دانلود (ggml از مخزن whisper.cpp در HuggingFace)
pub const MODELS: &[ModelInfo] = &[
    ModelInfo { id: "tiny", label: "Tiny (خیلی سریع)", size_mb: 75, desc: "سریع‌ترین، دقت پایه — مناسب تست سریع" },
    ModelInfo { id: "base", label: "Base", size_mb: 142, desc: "سریع، دقت متوسط" },
    ModelInfo { id: "small", label: "Small", size_mb: 466, desc: "تعادل سرعت و دقت" },
    ModelInfo { id: "medium", label: "Medium", size_mb: 1500, desc: "دقت بالا، کندتر" },
    ModelInfo { id: "large-v3", label: "Large-v3 (پیشنهادی)", size_mb: 2960, desc: "بالاترین دقت برای فارسی" },
    ModelInfo { id: "large-v3-turbo", label: "Large-v3 Turbo", size_mb: 1600, desc: "دقت نزدیک به large-v3 با سرعت چند برابر" },
];

/// پوشهٔ کش مدل‌ها: %LOCALAPPDATA%\FarsiScribe\models
pub fn models_dir() -> Result<PathBuf> {
    let base = dirs::data_local_dir()
        .ok_or_else(|| Error::Internal("پوشهٔ دادهٔ محلی یافت نشد".into()))?;
    let dir = base.join("FarsiScribe").join("models");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// مسیر فایل یک مدل
pub fn model_path(model_id: &str) -> Result<PathBuf> {
    Ok(models_dir()?.join(format!("ggml-{}.bin", model_id)))
}

/// آیا مدل دانلود شده؟
pub fn is_model_downloaded(model_id: &str) -> Result<bool> {
    let p = model_path(model_id)?;
    Ok(p.exists() && fs::metadata(&p)?.len() > 1_000_000)
}

/// فهرست مدل‌ها برای UI
#[tauri::command]
pub fn list_models() -> Result<Vec<serde_json::Value>> {
    let mut out = Vec::new();
    for m in MODELS {
        out.push(serde_json::json!({
            "id": m.id,
            "label": m.label,
            "sizeMb": m.size_mb,
            "desc": m.desc,
            "downloaded": is_model_downloaded(m.id).unwrap_or(false),
        }));
    }
    Ok(out)
}

/// حذف مدل از دیسک
#[tauri::command]
pub fn delete_model(model_id: String) -> Result<()> {
    let p = model_path(&model_id)?;
    if p.exists() {
        fs::remove_file(&p)?;
    }
    Ok(())
}

/// رویدادهای دانلود
pub enum DownloadEvent {
    Progress { downloaded: u64, total: u64 },
    Done,
}

/// دانلود مدل با رویداد `model-download-progress`
///
/// فایل از HuggingFace دانلود و بعد از تکمیل، از .part به نام نهایی منتقل می‌شود
/// تا دانلود ناتمام هرگز به‌عنوان مدل معتبر شناخته نشود.
pub fn download_model(app: &tauri::AppHandle, model_id: &str) -> Result<PathBuf> {
    let info = MODELS
        .iter()
        .find(|m| m.id == model_id)
        .ok_or_else(|| Error::InvalidInput(format!("مدل ناشناخته: {}", model_id)))?;

    let dest = model_path(model_id)?;
    if dest.exists() {
        return Ok(dest);
    }
    let url = format!(
        "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{}.bin",
        model_id
    );

    let app = app.clone();
    let model_id_owned = model_id.to_string();
    let (tx, rx) = std::sync::mpsc::channel::<DownloadEvent>();
    let dest_for_thread = dest.clone();

    let handle = std::thread::spawn(move || -> Result<()> {
        blocking_download(&url, &dest_for_thread, info.size_mb * 1024 * 1024, &tx)
    });

    loop {
        match rx.recv_timeout(std::time::Duration::from_millis(200)) {
            Ok(DownloadEvent::Progress { downloaded, total }) => {
                let percent = if total > 0 {
                    downloaded as f64 / total as f64 * 100.0
                } else {
                    0.0
                };
                let _ = app.emit(
                    "model-download-progress",
                    serde_json::json!({
                        "model": model_id_owned,
                        "downloadedMb": (downloaded as f64 / 1_048_576.0 * 10.0).round() / 10.0,
                        "totalMb": (total as f64 / 1_048_576.0 * 10.0).round() / 10.0,
                        "percent": (percent * 10.0).round() / 10.0,
                    }),
                );
            }
            Ok(DownloadEvent::Done) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if handle.is_finished() {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    handle
        .join()
        .map_err(|_| Error::Internal("نخ دانلود خطا داد".into()))??;

    let _ = app.emit(
        "model-download-progress",
        serde_json::json!({
            "model": model_id_owned,
            "percent": 100.0,
            "done": true,
        }),
    );
    Ok(dest)
}

/// دانلود blocking با reqwest (در نخ جداگانه اجرا می‌شود)
fn blocking_download(
    url: &str,
    dest: &std::path::Path,
    expected_bytes: u64,
    tx: &std::sync::mpsc::Sender<DownloadEvent>,
) -> Result<()> {
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(600))
        .connect_timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| Error::Network(e.to_string()))?;

    let mut resp = client
        .get(url)
        .header("User-Agent", "FarsiScribe/0.1")
        .send()
        .map_err(|e| Error::Network(format!("اتصال شکست خورد: {}", e)))?;

    if !resp.status().is_success() {
        return Err(Error::Network(format!(
            "سرور خطا داد: {} — {}",
            resp.status().as_u16(),
            url
        )));
    }

    let total = resp.content_length().unwrap_or(expected_bytes);
    let mut downloaded: u64 = 0;
    let mut buf = vec![0u8; 512 * 1024];

    let tmp = dest.with_extension("part");
    if tmp.exists() {
        fs::remove_file(&tmp).ok();
    }
    let mut file = fs::File::create(&tmp)?;

    let mut last = std::time::Instant::now();
    loop {
        let n = resp
            .read(&mut buf)
            .map_err(|e| Error::Network(format!("خواندن پاسخ: {}", e)))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        downloaded += n as u64;
        if last.elapsed() >= std::time::Duration::from_millis(500) {
            let _ = tx.send(DownloadEvent::Progress { downloaded, total });
            last = std::time::Instant::now();
        }
    }
    file.flush()?;
    fs::rename(&tmp, dest)?;
    let _ = tx.send(DownloadEvent::Done);
    Ok(())
}

// ══════════════════════════════════════════════════════════════════
//                     جریان زندهٔ ضبط
// ══════════════════════════════════════════════════════════════════
/// بافر اشتراکی صدا + پرچم فعال بودن
pub struct LiveStream {
    /// نمونه‌های f32 (mono، با فرکانس منبع)
    pub samples: Arc<Mutex<Vec<f32>>>,
    pub active: Arc<AtomicBool>,
    pub source: String,
}

impl LiveStream {
    pub fn new(source: &str) -> Self {
        Self {
            samples: Arc::new(Mutex::new(Vec::with_capacity(16_000 * 120))),
            active: Arc::new(AtomicBool::new(false)),
            source: source.to_string(),
        }
    }
}

/// پردازش‌گر زنده: هر ۳۰ ثانیهٔ آماده را ترنسکرایب و رویداد می‌فرستد
pub mod live_processor {
    use super::*;
    use farsiscribe_core::rules::RulesEngine;
    use std::sync::atomic::Ordering;
    use tauri::Manager;

    pub const CHUNK_MS: u64 = 30_000;
    pub const OVERLAP_MS: u64 = 5_000;

    pub fn run(
        app: tauri::AppHandle,
        stream: Arc<LiveStream>,
        opts: farsiscribe_core::rules::RulesOptions,
        sample_rate: u32,
    ) {
        let chunk_samples = (CHUNK_MS * sample_rate as u64 / 1000) as usize;
        let overlap_samples = (OVERLAP_MS * sample_rate as u64 / 1000) as usize;
        let mut consumed: usize = 0;
        let mut total_offset_ms: i64 = 0; // آفست زمانی مطلق (برای جلوگیری از تکرار بخش هم‌پوشان)

        while stream.active.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(700));
            let samples = stream.samples.lock().clone();
            if samples.len() < consumed + chunk_samples {
                continue;
            }
            let start = consumed;
            let end = (consumed + chunk_samples).min(samples.len());
            let chunk: Vec<f32> = samples[start..end].to_vec();
            if chunk.is_empty() {
                continue;
            }
            consumed = end.saturating_sub(overlap_samples);

            let engine_state: tauri::State<crate::AppState> = app.state();
            let mut g = engine_state.engine.lock();
            if let Some(engine) = g.as_mut() {
                match engine.transcribe_chunk(&chunk, sample_rate) {
                    Ok(segs) => {
                        // حذف بخش هم‌پوشان از ابتدای قطعهٔ جدید (تکرار نشود)
                        let cutoff_ms = if total_offset_ms > 0 {
                            (OVERLAP_MS as i64)
                        } else {
                            0
                        };
                        let segs: Vec<_> = segs
                            .into_iter()
                            .filter(|s| s.end_ms > cutoff_ms)
                            .map(|mut s| {
                                s.start_ms = s.start_ms.saturating_sub(cutoff_ms) + total_offset_ms;
                                s.end_ms = s.end_ms.saturating_sub(cutoff_ms) + total_offset_ms;
                                s
                            })
                            .collect();
                        total_offset_ms += (chunk.len() as i64) * 1000 / sample_rate as i64
                            - if total_offset_ms > 0 { OVERLAP_MS as i64 } else { 0 };

                        let result = RulesEngine::new(opts.clone()).process(&segs);
                        let _ = app.emit(
                            "live-transcript",
                            serde_json::json!({
                                "paragraphs": result.paragraphs,
                                "segments": result.segments,
                            }),
                        );
                    }
                    Err(e) => {
                        let _ = app.emit(
                            "live-error",
                            serde_json::json!({ "error": e.to_string() }),
                        );
                    }
                }
            }
        }
    }
}

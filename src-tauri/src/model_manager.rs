//! مدیریت مدل‌ها: فهرست، دانلود با پیشرفت، کش، جریان زنده
//!
//! دانلودر واقعی در `downloader.rs` است (چندکانکشن + ریزوم + پاز).

use crate::downloader::{self, DownloadControl, Downloads, DlEvent};
use crate::Result;
use farsiscribe_core::error::Error;
use parking_lot::Mutex;
use std::fs;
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
    /// URL مستقیم دانلود (اگر خالی باشد، از قالب پیش‌فرض ساخته می‌شود)
    pub url: &'static str,
}

/// فهرست مدل‌های قابل دانلود (ggml از whisper.cpp / فاین‌تیون فارسی)
pub const MODELS: &[ModelInfo] = &[
    ModelInfo { id: "tiny", label: "Tiny (خیلی سریع)", size_mb: 75, desc: "سریع‌ترین، دقت پایه — مناسب تست سریع", url: "" },
    ModelInfo { id: "base", label: "Base", size_mb: 142, desc: "سریع، دقت متوسط", url: "" },
    ModelInfo { id: "small", label: "Small", size_mb: 466, desc: "تعادل سرعت و دقت", url: "" },
    ModelInfo { id: "medium", label: "Medium", size_mb: 1500, desc: "دقت بالا، کندتر", url: "" },
    ModelInfo { id: "large-v3", label: "Large-v3", size_mb: 2960, desc: "مدل رسمی OpenAI — دقت بالا برای همهٔ زبان‌ها", url: "" },
    ModelInfo { id: "large-v3-turbo", label: "Large-v3 Turbo", size_mb: 1600, desc: "نسخهٔ سریع‌شدهٔ large-v3 با دقت نزدیک به آن", url: "" },
    ModelInfo {
        id: "persian-turbo",
        label: "فارسی تیون‌شده — q5_0 (پیشنهادی 🇮🇷)",
        size_mb: 574,
        desc: "فاین‌تیون فارسی large-v3-turbo — کم‌حجم (۵۷۴MB) و سریع",
        url: "https://huggingface.co/pejmans21/whisper-large-v3-turbo-persian-ggml/resolve/main/ggml-large-v3-turbo-persian-q5_0.bin",
    },
    ModelInfo {
        id: "persian-turbo-f16",
        label: "فارسی تیون‌شده — کامل f16 (دقیق‌ترین 🇮🇷)",
        size_mb: 1620,
        desc: "همان فاین‌تیون فارسی در کیفیت کامل (۱.۶GB) — بالاترین دقت فارسی",
        url: "https://huggingface.co/givia/whisper-large-v3-turbo-persian/resolve/main/ggml-persian-v3-turbo.bin",
    },
];

/// URL دانلود یک مدل
fn model_url(m: &ModelInfo) -> String {
    if !m.url.is_empty() {
        return m.url.to_string();
    }
    format!(
        "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{}.bin",
        m.id
    )
}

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

/// آیا مدل دانلود شده؟ (فایل کامل یا .part برای نمایش پیشرفت ریزوم)
pub fn is_model_downloaded(model_id: &str) -> Result<bool> {
    let p = model_path(model_id)?;
    Ok(p.exists() && fs::metadata(&p)?.len() > 1_000_000)
}

/// حجم .part و حجم کل state (برای نمایش «نیمه‌کاره — ادامهٔ دانلود»)
#[tauri::command]
pub fn model_part_info(model_id: String) -> Result<Option<serde_json::Value>> {
    let dest = model_path(&model_id)?;
    if dest.exists() {
        return Ok(None); // کامل است
    }
    let tmp = dest.with_extension("part");
    let sp = std::path::PathBuf::from(format!("{}.state", tmp.display()));
    if !tmp.exists() {
        return Ok(None);
    }
    let (mut done, mut total): (u64, u64) = (0, 0);
    if let Ok(s) = fs::read_to_string(&sp) {
        if let Ok(st) = serde_json::from_str::<serde_json::Value>(&s) {
            total = st.get("total").and_then(|v| v.as_u64()).unwrap_or(0);
            if let Some(map) = st.get("done").and_then(|v| v.as_object()) {
                for (_, v) in map {
                    done += v.as_u64().unwrap_or(0);
                }
            }
        }
    }
    if total == 0 {
        if let Ok(meta) = fs::metadata(&tmp) {
            total = meta.len();
        }
    }
    let percent = if total > 0 { (done as f64 / total as f64 * 100.0).round() } else { 0.0 };
    Ok(Some(serde_json::json!({
        "downloadedMb": (done as f64 / 1_048_576.0 * 10.0).round() / 10.0,
        "totalMb": (total as f64 / 1_048_576.0 * 10.0).round() / 10.0,
        "percent": percent,
    })))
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

/// حذف مدل از دیسک (به همراه فایل‌های ناتمام)
#[tauri::command]
pub fn delete_model(model_id: String) -> Result<()> {
    let p = model_path(&model_id)?;
    if p.exists() {
        fs::remove_file(&p)?;
    }
    let tmp = p.with_extension("part");
    if tmp.exists() {
        fs::remove_file(&tmp).ok();
    }
    let sp = std::path::PathBuf::from(format!("{}.state", tmp.display()));
    if sp.exists() {
        fs::remove_file(&sp).ok();
    }
    Ok(())
}

/// دانلودهای فعال سراسری
pub static DOWNLOADS: once_cell::sync::Lazy<Downloads> =
    once_cell::sync::Lazy::new(Downloads::new);

/// رویدادهای دانلود (پل به downloader.rs)
pub enum DownloadEvent {
    Progress { downloaded: u64, total: u64 },
    Done,
}

/// دانلود مدل با رویداد `model-download-progress`
///
/// چندکانکشن + ریزوم از .part + پاز/لغو از طریق DOWNLOADS.
pub fn download_model(app: &tauri::AppHandle, model_id: &str) -> Result<PathBuf> {
    let info = MODELS
        .iter()
        .find(|m| m.id == model_id)
        .ok_or_else(|| Error::InvalidInput(format!("مدل ناشناخته: {}", model_id)))?;

    let dest = model_path(model_id)?;
    if dest.exists() {
        return Ok(dest);
    }

    let control = DOWNLOADS.get_or_insert(model_id);
    control.paused.store(false, std::sync::atomic::Ordering::Relaxed);
    control.cancelled.store(false, std::sync::atomic::Ordering::Relaxed);
    control.downloaded.store(0, std::sync::atomic::Ordering::Relaxed);

    let url = model_url(info);
    let app = app.clone();
    let model_id_owned = model_id.to_string();
    let (tx, rx) = std::sync::mpsc::channel::<DlEvent>();

    let handle = {
        let url = url.clone();
        let dest = dest.clone();
        let control = control.clone();
        let expected = info.size_mb * 1024 * 1024;
        std::thread::spawn(move || {
            downloader::download_file(&url, &dest, expected, downloader::DEFAULT_CONNECTIONS, &control, &tx)
        })
    };

    let cancelled = Arc::new(AtomicBool::new(false));
    loop {
        // پاز/لغو را به UI هم اعلام می‌کنیم
        let paused = control.paused.load(std::sync::atomic::Ordering::Relaxed);
        match rx.recv_timeout(std::time::Duration::from_millis(200)) {
            Ok(DlEvent::Progress { downloaded, total }) => {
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
                        "paused": paused,
                    }),
                );
            }
            Ok(DlEvent::Done) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if control.cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                    cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
                    break;
                }
                if handle.is_finished() {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    let join_result = handle
        .join()
        .map_err(|_| Error::Internal("نخ دانلود خطا داد".into()));

    DOWNLOADS.remove(model_id);

    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
        // رویداد لغو برای UI
        let _ = app.emit(
            "model-download-cancelled",
            serde_json::json!({ "model": model_id_owned }),
        );
        return Err(Error::InvalidInput("دانلود لغو شد — می‌توانید بعداً از همان‌جا ادامه دهید.".into()));
    }

    join_result??;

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

/// پاز/ادامهٔ دانلود
#[tauri::command]
pub fn pause_download(model_id: String) -> Result<bool> {
    let c = DOWNLOADS.get_or_insert(&model_id);
    let cur = c.paused.load(std::sync::atomic::Ordering::Relaxed);
    c.paused.store(!cur, std::sync::atomic::Ordering::Relaxed);
    Ok(!cur) // وضعیت جدید: true = پاز شده
}

/// لغو دانلود (فایل .part برای ریزوم نگه داشته می‌شود)
#[tauri::command]
pub fn cancel_download(model_id: String) -> Result<()> {
    if let Some(c) = {
        let m = DOWNLOADS.inner.lock();
        m.get(&model_id).cloned()
    } {
        c.cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        c.paused.store(false, std::sync::atomic::Ordering::Relaxed);
    }
    Ok(())
}

/// ایمپورت دستی مدل از فایل (کپی به پوشهٔ مدل‌ها)
#[tauri::command]
pub fn import_model(model_id: String, src_path: String) -> Result<serde_json::Value> {
    let info = MODELS
        .iter()
        .find(|m| m.id == model_id)
        .ok_or_else(|| Error::InvalidInput(format!("مدل ناشناخته: {}", model_id)))?;
    let dest = model_path(&model_id)?;
    let size = downloader::import_model_file(std::path::Path::new(&src_path), &dest)?;
    let _ = info; // فقط برای اعتبارسنجی id
    Ok(serde_json::json!({
        "path": dest.to_string_lossy(),
        "sizeMb": (size as f64 / 1_048_576.0 * 10.0).round() / 10.0,
    }))
}

/// باز کردن پوشهٔ مدل‌ها در Explorer
#[tauri::command]
pub fn open_models_dir() -> Result<String> {
    let dir = models_dir()?;
    let _ = open::that(&dir);
    Ok(dir.to_string_lossy().to_string())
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

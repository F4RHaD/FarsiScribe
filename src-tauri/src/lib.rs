//! FarsiScribe — پوستهٔ Tauri (فقط چسب UI ↔ هسته)
//!
//! تمام منطق در crate مستقل `farsiscribe-core` است؛ اینجا فقط:
//!   - دستورهای Tauri (invoke handler)
//!   - مدیریت مدل (دانلود با رویداد پیشرفت)
//!   - ضبط زنده (cpal / WASAPI loopback)
//!   - ذخیرهٔ خروجی

use farsiscribe_core::error::{Error, Result};
use farsiscribe_core::rules::{
    RawSegment, RulesEngine, RulesOptions, TranscriptResult,
};
use parking_lot::Mutex;
use std::sync::Arc;
use tauri::{Emitter, Manager, State};

mod capture;
mod downloader;
mod model_manager;

// ══════════════════════════════════════════════════════════════════
//                        وضعیت سراسری
// ══════════════════════════════════════════════════════════════════
pub struct AppState {
    /// موتور بارگذاری‌شده
    pub engine: Mutex<Option<farsiscribe_core::engine::whisper_engine::WhisperEngine>>,
    /// جریان زندهٔ فعال
    pub live: Mutex<Option<LiveSession>>,
    /// آخرین نتیجه (برای ذخیره)
    pub last_result: Mutex<Option<TranscriptResult>>,
}

/// جلسهٔ ضبط زنده — تمام فیلدها Send هستند (Stream های cpal/WASAPI
/// داخل نخ‌های اختصاصی خودشان زندگی می‌کنند و با هندل کنترل می‌شوند)
pub struct LiveSession {
    pub stream: Arc<model_manager::LiveStream>,
    /// ضبط میکروفون (همهٔ پلتفرم‌ها) — نخ اختصاصی
    pub mic: Option<capture::MicCaptureHandle>,
    /// ضبط صدای سیستم (فقط ویندوز) — نخ WASAPI loopback
    #[cfg(windows)]
    pub system_handle: Option<capture::SystemCaptureHandle>,
    /// نرخ نمونه‌برداری منبع (برای پردازشگر زنده)
    pub sample_rate: u32,
    /// گزینه‌های قوانین جلسه (برای پردازش پایانی)
    pub opts: RulesOptions,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .manage(AppState {
            engine: Mutex::new(None),
            live: Mutex::new(None),
            last_result: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![
            model_manager::list_models,
            cmd_download_model,
            model_manager::delete_model,
            model_manager::pause_download,
            model_manager::cancel_download,
            model_manager::import_model,
            model_manager::model_part_info,
            model_manager::open_models_dir,
            cmd_gpu_info,
            cmd_transcribe_file,
            cmd_start_live,
            cmd_stop_live,
            capture::cmd_list_audio_devices,
            cmd_save_txt,
            cmd_save_srt,
            cmd_preview_rules,
        ])
        .run(tauri::generate_context!())
        .expect("اجرای FarsiScribe شکست خورد");
}

// ══════════════════════════════════════════════════════════════════
//                          دستورها
// ══════════════════════════════════════════════════════════════════

/// دانلود مدل با رویداد `model-download-progress`
#[tauri::command]
async fn cmd_download_model(app: tauri::AppHandle, model_id: String) -> Result<String> {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        model_manager::download_model(&app2, &model_id)
            .map(|p| p.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| Error::Internal(e.to_string()))?
}

/// ترنسکرایب فایل صوتی/تصویری
#[tauri::command]
async fn cmd_transcribe_file(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    path: String,
    opts: RulesOptions,
    model_id: String,
    use_gpu: Option<bool>,
) -> Result<TranscriptResult> {
    use farsiscribe_core::engine::whisper_engine::{EngineConfig, WhisperEngine};

    // ۱) بررسی مدل
    if !model_manager::is_model_downloaded(&model_id)? {
        return Err(Error::Model(format!(
            "مدل {} دانلود نشده است. ابتدا از بخش «مدل‌ها» آن را دانلود کنید.",
            model_id
        )));
    }
    let mp = model_manager::model_path(&model_id)?
        .to_string_lossy()
        .to_string();

    let _ = app.emit(
        "transcribe-progress",
        serde_json::json!({ "stage": "loading", "percent": 0 }),
    );

    // ۲) بارگذاری موتور (در صورت تغییر مدل)
    let loaded = {
        let g = state.engine.lock();
        g.as_ref().map(|e| e.config.model_path == mp).unwrap_or(false)
    };
    if !loaded {
        let cfg = EngineConfig { model_path: mp, use_gpu: use_gpu.unwrap_or(true), ..Default::default() };
        let eng = tauri::async_runtime::spawn_blocking(move || WhisperEngine::load(cfg))
            .await
            .map_err(|e| Error::Internal(e.to_string()))??;
        *state.engine.lock() = Some(eng);
    }
    let _ = app.emit(
        "transcribe-progress",
        serde_json::json!({ "stage": "loaded", "percent": 5 }),
    );

    // ۳) دیکود فایل
    let _ = app.emit(
        "transcribe-progress",
        serde_json::json!({ "stage": "decoding", "percent": 10 }),
    );
    let decoded = {
        let p = std::path::PathBuf::from(&path);
        tauri::async_runtime::spawn_blocking(move || {
            farsiscribe_core::audio::decoder::decode_file(&p)
        })
        .await
        .map_err(|e| Error::Internal(e.to_string()))??
    };

    let _ = app.emit(
        "transcribe-progress",
        serde_json::json!({ "stage": "transcribing", "percent": 20 }),
    );

    // ۴) تشخیص در قطعات ۳۰ ثانیه‌ای
    let total = decoded.samples.len();
    let chunk_len = 16_000 * 30;
    let mut all: Vec<RawSegment> = Vec::new();

    {
        let mut g = state.engine.lock();
        let eng = g
            .as_mut()
            .ok_or_else(|| Error::Internal("موتور بارگذاری نشده".into()))?;

        let mut done = 0usize;
        for (ci, chunk) in decoded.samples.chunks(chunk_len).enumerate() {
            let mut segs = eng.transcribe(chunk)?;
            let offset_ms = (ci * chunk_len) as i64 * 1000 / 16_000;
            for s in &mut segs {
                s.start_ms += offset_ms;
                s.end_ms += offset_ms;
            }
            all.extend(segs);
            done += chunk.len();
            let percent = 20.0 + 70.0 * (done as f64 / total.max(1) as f64);
            let _ = app.emit(
                "transcribe-progress",
                serde_json::json!({
                    "stage": "transcribing",
                    "percent": (percent * 10.0).round() / 10.0,
                }),
            );
        }
    }

    let _ = app.emit(
        "transcribe-progress",
        serde_json::json!({ "stage": "rules", "percent": 92 }),
    );

    // ۵) قوانین GoTranscript
    let result = RulesEngine::new(opts).process(&all);
    let _ = app.emit(
        "transcribe-progress",
        serde_json::json!({ "stage": "done", "percent": 100 }),
    );

    *state.last_result.lock() = Some(result.clone());
    Ok(result)
}

/// شروع ضبط زنده (mic | system)
#[tauri::command]
async fn cmd_start_live(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    source: String,
    opts: RulesOptions,
    model_id: String,
    use_gpu: Option<bool>,
) -> Result<()> {
    {
        let live = state.live.lock();
        if let Some(s) = live.as_ref() {
            if s.stream.active.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(Error::InvalidInput(
                    "جلسهٔ ضبط فعالی وجود دارد؛ ابتدا متوقفش کنید.".into(),
                ));
            }
        }
    }

    if !model_manager::is_model_downloaded(&model_id)? {
        return Err(Error::Model(format!("مدل {} دانلود نشده است.", model_id)));
    }
    let mp = model_manager::model_path(&model_id)?
        .to_string_lossy()
        .to_string();
    let loaded = {
        let g = state.engine.lock();
        g.as_ref().map(|e| e.config.model_path == mp).unwrap_or(false)
    };
    if !loaded {
        let cfg = farsiscribe_core::engine::whisper_engine::EngineConfig {
            model_path: mp,
            use_gpu: use_gpu.unwrap_or(true),
            ..Default::default()
        };
        let eng = tauri::async_runtime::spawn_blocking(move || {
            farsiscribe_core::engine::whisper_engine::WhisperEngine::load(cfg)
        })
        .await
        .map_err(|e| Error::Internal(e.to_string()))??;
        *state.engine.lock() = Some(eng);
    }

    // شروع ضبط
    let stream = Arc::new(model_manager::LiveStream::new(&source));
    stream.active.store(true, std::sync::atomic::Ordering::Relaxed);

    let mut session = LiveSession {
        stream: stream.clone(),
        mic: None,
        #[cfg(windows)]
        system_handle: None,
        sample_rate: 48_000,
        opts: opts.clone(),
    };

    match source.as_str() {
        "mic" => {
            // cpal::Stream عمداً !Send است؛ در نخ اختصاصی خودش ساخته و
            // نگه‌داری می‌شود و MicCaptureHandle (Send) کنترلش می‌دهد.
            let (handle, _) = capture::start_mic_capture_detached(&stream)?;
            session.mic = Some(handle);
        }
        "system" => {
            #[cfg(windows)]
            {
                let (handle, sr) = capture::start_system_capture(&stream)?;
                session.system_handle = Some(handle);
                session.sample_rate = sr;
            }
            #[cfg(not(windows))]
            {
                return Err(Error::InvalidInput(
                    "ضبط صدای سیستم فقط در ویندوز (WASAPI loopback) پشتیبانی می‌شود.".into(),
                ));
            }
        }
        _ => return Err(Error::InvalidInput(format!("منبع ناشناخته: {}", source))),
    }

    let sr = session.sample_rate;
    *state.live.lock() = Some(session);

    // حلقهٔ پردازش زنده
    let app2 = app.clone();
    std::thread::spawn(move || model_manager::live_processor::run(app2, stream, opts, sr));

    Ok(())
}

/// توقف ضبط و دریافت متن کامل
#[tauri::command]
async fn cmd_stop_live(state: State<'_, AppState>) -> Result<TranscriptResult> {
    let session = state.live.lock().take();
    let Some(session) = session else {
        return Err(Error::InvalidInput("جلسهٔ ضبطی فعال نیست.".into()));
    };

    session
        .stream
        .active
        .store(false, std::sync::atomic::Ordering::Relaxed);

    let LiveSession {
        stream,
        mic,
        #[cfg(windows)]
        system_handle,
        sample_rate,
        opts,
    } = session;

    // توقف منابع ضبط — هر دو هندل Send هستند و JoinHandle هایشان
    // Stream را در نخ خودشان به‌درستی drop می‌کنند
    if let Some(h) = mic {
        h.stop();
    }
    #[cfg(windows)]
    if let Some(h) = system_handle {
        h.stop();
    }

    let samples = stream.samples.lock().clone();
    let empty = TranscriptResult {
        paragraphs: vec![],
        segments: vec![],
        stats: Default::default(),
    };
    if samples.is_empty() {
        *state.last_result.lock() = Some(empty.clone());
        return Ok(empty);
    }

    let mut g = state.engine.lock();
    let eng = g
        .as_mut()
        .ok_or_else(|| Error::Internal("موتور بارگذاری نشده".into()))?;
    let segs = eng.transcribe_chunk(&samples, sample_rate)?;

    let result = RulesEngine::new(opts).process(&segs);
    *state.last_result.lock() = Some(result.clone());
    Ok(result)
}

/// ذخیرهٔ TXT
#[tauri::command]
fn cmd_save_txt(state: State<'_, AppState>, path: String) -> Result<usize> {
    let result = state
        .last_result
        .lock()
        .clone()
        .ok_or_else(|| Error::InvalidInput("نتیجه‌ای برای ذخیره وجود ندارد.".into()))?;
    let mut out = String::new();
    for p in &result.paragraphs {
        out.push_str(&p.text);
        out.push_str("\n\n");
    }
    std::fs::write(&path, out)?;
    Ok(result.paragraphs.len())
}

/// ذخیرهٔ SRT
#[tauri::command]
fn cmd_save_srt(state: State<'_, AppState>, path: String) -> Result<usize> {
    use farsiscribe_core::rules::format_srt_time;
    let result = state
        .last_result
        .lock()
        .clone()
        .ok_or_else(|| Error::InvalidInput("نتیجه‌ای برای ذخیره وجود ندارد.".into()))?;
    let mut out = String::new();
    for e in &result.segments {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            e.index,
            format_srt_time(e.start_ms),
            format_srt_time(e.end_ms),
            e.text
        ));
    }
    std::fs::write(&path, out)?;
    Ok(result.segments.len())
}

/// پیش‌نمایش قوانین روی متن نمونه
#[tauri::command]
fn cmd_preview_rules(text: String, opts: RulesOptions) -> Result<String> {
    let seg = RawSegment {
        start_ms: 0,
        end_ms: 4000,
        text,
        no_speech_prob: 0.1,
    };
    let result = RulesEngine::new(opts).process(&[seg]);
    Ok(result
        .paragraphs
        .first()
        .map(|p| p.text.clone())
        .unwrap_or_default())
}

// ══════════════════════════════════════════════════════════════════
//                        شناسایی GPU
// ══════════════════════════════════════════════════════════════════

/// اطلاعات GPU و backend فعال: نام کارت گرافیک + آیا این بیلد GPU دارد
#[tauri::command]
fn cmd_gpu_info() -> Result<serde_json::Value> {
    Ok(gpu_info())
}

/// جمع‌آوری اطلاعات گرافیک (بدون وابستگی خارجی — WMI در ویندوز)
fn gpu_info() -> serde_json::Value {
    let gpu_backend = if cfg!(feature = "cuda") {
        "cuda"
    } else if cfg!(feature = "vulkan") {
        "vulkan"
    } else {
        "cpu"
    };

    // نام کارت گرافیک از WMI (فقط ویندوز)
    let mut gpu_name = String::new();
    #[cfg(windows)]
    {
        use std::process::Command;
        if let Ok(out) = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "(Get-CimInstance Win32_VideoController | Select-Object -First 1).Name",
            ])
            .output()
        {
            if out.status.success() {
                gpu_name = String::from_utf8_lossy(&out.stdout).trim().to_string();
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(out) = std::process::Command::new("sh")
            .args(["-c", r"lspci | grep -i 'vga\|3d' | head -1 | sed 's/.*: //'"])
            .output()
        {
            if out.status.success() {
                gpu_name = String::from_utf8_lossy(&out.stdout).trim().to_string();
            }
        }
    }

    // تعداد هسته‌های منطقی CPU
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);

    serde_json::json!({
        "gpuBackend": gpu_backend,          // cuda | vulkan | cpu (این بیلد)
        "gpuName": gpu_name,                 // نام کارت گرافیک سیستم
        "hasGpuBuild": gpu_backend != "cpu", // آیا بیلد فعلی GPU دارد
        "cpuCores": cores,
    })
}

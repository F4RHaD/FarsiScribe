//! ضبط زنده: میکروفون (cpal) و صدای سیستم (WASAPI loopback — فقط ویندوز)

use crate::model_manager::LiveStream;
use farsiscribe_core::error::{Error, Result};
use std::sync::Arc;

// متدهای default_input_device و غیره در worker های هر پلتفرم import می‌شوند

/// دستگاه صوتی برای UI
#[derive(Debug, Clone, serde::Serialize)]
pub struct AudioDevice {
    pub name: String,
    pub kind: String,
}

/// فهرست دستگاه‌ها
#[tauri::command]
pub fn cmd_list_audio_devices() -> Result<Vec<AudioDevice>> {
    Ok(list_devices())
}

pub fn list_devices() -> Vec<AudioDevice> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let mut out = Vec::new();
    let host = cpal::default_host();
    if let Some(dev) = host.default_input_device() {
        out.push(AudioDevice {
            name: dev.name().unwrap_or_else(|_| "میکروفون پیش‌فرض".into()),
            kind: "mic".into(),
        });
    }
    #[cfg(windows)]
    {
        out.push(AudioDevice {
            name: "صدای سیستم (خروجی ویندوز)".into(),
            kind: "system".into(),
        });
    }
    out
}

/// هندل توقف ضبط میکروفون — Stream عمداً !Send است، پس در نخ خودش
/// ساخته/نگه‌داری می‌شود و از طریق این هندل (Send) کنترل می‌شود.
pub struct MicCaptureHandle {
    stop: Arc<std::sync::atomic::AtomicBool>,
    done: std::sync::mpsc::Receiver<()>,
}

impl MicCaptureHandle {
    /// توقف ضبط و بستن جریان در نخ خودش
    pub fn stop(self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        // منتظر می‌مانیم تا نخ، Stream را drop کند (سمپل‌های آخر هم می‌رسند)
        let _ = self.done.recv_timeout(std::time::Duration::from_secs(2));
    }
}

/// شروع ضبط میکروفون؛ Stream داخل نخ اختصاصی ساخته و نگه داشته می‌شود
/// (cpal::Stream عمداً !Send است و نمی‌تواند بین نخ‌ها جابجا شود).
pub fn start_mic_capture_detached(stream: &Arc<LiveStream>) -> Result<(MicCaptureHandle, u32)> {
    let samples = stream.samples.clone();
    let active = stream.active.clone();
    let stop_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_for_thread = stop_flag.clone();
    let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();

    let handle = std::thread::Builder::new()
        .name("mic-capture".into())
        .spawn(move || {
            let res = mic_capture_worker(samples, active, stop_for_thread);
            if let Err(e) = res {
                eprintln!("[farsiscribe] خطای ضبط میکروفون: {}", e);
            }
            // اعلام پایان؛ Stream اینجا (در همین نخ) drop شده است
            let _ = done_tx.send(());
        })
        .map_err(|e| Error::Audio(format!("ساخت نخ ضبط میکروفون: {}", e)))?;

    let _ = handle; // نخ جدا اجرا می‌شود؛ اطلاع از پایان از طریق done_rx
    Ok((
        MicCaptureHandle {
            stop: stop_flag,
            done: done_rx,
        },
        0, // sample rate بعد از اولین callback مشخص می‌شود؛ پردازشگر از خود stream می‌خواند
    ))
}

fn mic_capture_worker(
    samples: Arc<parking_lot::Mutex<Vec<f32>>>,
    active: Arc<std::sync::atomic::AtomicBool>,
    stop_flag: Arc<std::sync::atomic::AtomicBool>,
) -> Result<()> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::atomic::Ordering;

    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| Error::Audio("هیچ دستگاه ورودی (میکروفون) یافت نشد".into()))?;

    let config = device
        .default_input_config()
        .map_err(|e| Error::Audio(format!("پیکربندی میکروفون: {}", e)))?;

    let channels = config.channels() as usize;

    let data_cb = move |data: &[f32], _: &cpal::InputCallbackInfo| {
        if !active.load(Ordering::Relaxed) {
            return;
        }
        let mono = if channels > 1 {
            farsiscribe_core::audio::decoder::to_mono(data, channels)
        } else {
            data.to_vec()
        };
        samples.lock().extend_from_slice(&mono);
    };

    let err_cb = |_e| {};

    let s = device
        .build_input_stream(&config.into(), data_cb, err_cb, None)
        .map_err(|e| Error::Audio(format!("ساخت جریان میکروفون: {}", e)))?;
    s.play()
        .map_err(|e| Error::Audio(format!("شروع میکروفون: {}", e)))?;

    // Stream اینجا نگه داشته می‌شود تا stop شود؛ بعد در همین نخ drop می‌گردد
    while !stop_flag.load(Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    drop(s);
    Ok(())
}

// ══════════════════════════════════════════════════════════════════
//        صدای سیستم — WASAPI loopback (فقط ویندوز)
// ══════════════════════════════════════════════════════════════════
/// هندل توقف ضبط سیستم
#[cfg(windows)]
pub struct SystemCaptureHandle {
    thread: Option<std::thread::JoinHandle<()>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(windows)]
impl SystemCaptureHandle {
    pub fn stop(mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(windows)]
impl Drop for SystemCaptureHandle {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// شروع ضبط صدای سیستم:
/// دستگاه خروجی پیش‌فرض (Render) در جهت Capture با AUDCLNT_STREAMFLAGS_LOOPBACK
#[cfg(windows)]
pub fn start_system_capture(stream: &Arc<LiveStream>) -> Result<(SystemCaptureHandle, u32)> {
    use std::sync::atomic::Ordering;

    let samples = stream.samples.clone();
    let active = stream.active.clone();
    let stop_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));

    let stop_for_thread = stop_flag.clone();
    let handle = std::thread::Builder::new()
        .name("wasapi-loopback".into())
        .spawn(move || {
            // خطاها فقط در لاگ دراپ می‌شوند؛ نخ ضبط نباید Result برگرداند
            // تا SystemCaptureHandle ساده و Send بماند.
            if let Err(e) = run_loopback(samples, active, stop_for_thread) {
                eprintln!("[farsiscribe] خطای ضبط سیستم: {}", e);
            }
        })
        .map_err(|e| Error::Audio(format!("ساخت نخ ضبط: {}", e)))?;

    Ok((
        SystemCaptureHandle {
            thread: Some(handle),
            stop: stop_flag,
        },
        48_000,
    ))
}

#[cfg(windows)]
fn run_loopback(
    samples: Arc<parking_lot::Mutex<Vec<f32>>>,
    active: Arc<std::sync::atomic::AtomicBool>,
    stop_flag: Arc<std::sync::atomic::AtomicBool>,
) -> Result<()> {
    use std::sync::atomic::Ordering;

    wasapi::initialize_mta();

    // دستگاه خروجی پیش‌فرض (Render) — در حالت loopback از آن Capture می‌گیریم
    let device = wasapi::get_default_device(&wasapi::Direction::Render)
        .map_err(|e| Error::Audio(format!("دستگاه خروجی پیش‌فرض: {}", e)))?;

    let mut audio_client = device
        .get_iaudioclient()
        .map_err(|e| Error::Audio(format!("گرفتن AudioClient: {}", e)))?;

    // f32 48kHz stereo؛ convert=true باعث می‌شود موتور صدا فرمت را خودش تبدیل کند
    let desired =
        wasapi::WaveFormat::new(32, 32, &wasapi::SampleType::Float, 48_000, 2, None);
    let (def_period, _min_period) = audio_client
        .get_periods()
        .map_err(|e| Error::Audio(format!("دورهٔ دستگاه: {}", e)))?;

    // Render + Capture + Shared + AUDCLNT_STREAMFLAGS_LOOPBACK = ضبط خروجی سیستم
    audio_client
        .initialize_client(
            &desired,
            def_period,
            &wasapi::Direction::Capture,
            &wasapi::ShareMode::Shared,
            true,
        )
        .map_err(|e| Error::Audio(format!("راه‌اندازی loopback: {}", e)))?;

    let capture_client = audio_client
        .get_audiocaptureclient()
        .map_err(|e| Error::Audio(format!("گرفتن CaptureClient: {}", e)))?;

    audio_client
        .start_stream()
        .map_err(|e| Error::Audio(format!("شروع جریان: {}", e)))?;

    let mut queue: std::collections::VecDeque<u8> = std::collections::VecDeque::new();
    let blockalign = desired.get_blockalign() as usize; // 8 بایت (2ch × f32)

    while !stop_flag.load(Ordering::Relaxed) {
        // خواندن همهٔ بسته‌های موجود (polling)
        while capture_client.read_from_device_to_deque(&mut queue).is_ok() {
            if !active.load(Ordering::Relaxed) {
                break;
            }
        }
        while queue.len() >= blockalign {
            let l = f32::from_le_bytes([queue[0], queue[1], queue[2], queue[3]]);
            let r = f32::from_le_bytes([queue[4], queue[5], queue[6], queue[7]]);
            queue.drain(..blockalign);
            samples.lock().push((l + r) / 2.0);
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }

    let _ = audio_client.stop_stream();
    Ok(())
}

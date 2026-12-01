//! ضبط زنده: میکروفون (cpal) و صدای سیستم (WASAPI loopback — فقط ویندوز)

use crate::model_manager::LiveStream;
use farsiscribe_core::error::{Error, Result};
use std::sync::Arc;

// متدهای default_input_device و غیره روی trait هستند و باید import شوند
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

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

/// شروع ضبط میکروفون با cpal
pub fn start_mic_capture(stream: &Arc<LiveStream>) -> Result<(cpal::Stream, u32)> {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| Error::Audio("هیچ دستگاه ورودی (میکروفون) یافت نشد".into()))?;

    let config = device
        .default_input_config()
        .map_err(|e| Error::Audio(format!("پیکربندی میکروفون: {}", e)))?;

    let sr = config.sample_rate().0;
    let channels = config.channels() as usize;

    let samples = stream.samples.clone();
    let active = stream.active.clone();

    let data_cb = move |data: &[f32], _: &cpal::InputCallbackInfo| {
        if !active.load(std::sync::atomic::Ordering::Relaxed) {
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
    Ok((s, sr))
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
            if let Err(e) = run_loopback(&samples, &active, &stop_for_thread) {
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
    samples: &Arc<parking_lot::Mutex<Vec<f32>>>,
    active: &std::sync::atomic::AtomicBool,
    stop_flag: &std::sync::atomic::AtomicBool,
) -> Result<()> {
    use std::sync::atomic::Ordering;

    wasapi::initialize_mta()
        .ok()
        .map_err(|e| Error::Audio(format!("راه‌اندازی WASAPI: {}", e)))?;

    let enumerator = wasapi::DeviceEnumerator::new()
        .map_err(|e| Error::Audio(format!("شمارش دستگاه‌ها: {}", e)))?;
    let device = enumerator
        .get_default_device(wasapi::Direction::Render)
        .map_err(|e| Error::Audio(format!("دستگاه خروجی پیش‌فرض: {}", e)))?;

    let mut audio_client = device
        .get_iaudioclient()
        .map_err(|e| Error::Audio(format!("گرفتن AudioClient: {}", e)))?;

    // f32 48kHz stereo؛ autoconvert باعث می‌شود موتور صدا فرمت را تبدیل کند
    let desired =
        wasapi::WaveFormat::new(32, 32, &wasapi::SampleType::Float, 48_000, 2, None);
    let (def_time, _min_time) = audio_client
        .get_device_period()
        .map_err(|e| Error::Audio(format!("دورهٔ دستگاه: {}", e)))?;

    // دستگاه Render + جهت Capture = loopback
    let mode = wasapi::StreamMode::PollingShared {
        autoconvert: true,
        buffer_duration_hns: def_time,
    };
    audio_client
        .initialize_client(&desired, wasapi::Direction::Capture, mode, None)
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

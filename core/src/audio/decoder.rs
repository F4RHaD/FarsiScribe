//! دیکود فایل صوتی/تصویری به PCM 16kHz mono
//!
//! استراتژی:
//!   1) WAV → دکودر داخلی hound (سریع، بدون وابستگی)
//!   2) MP3/M4A/FLAC/OGG/MP4/MKV/WEBM → اول تلاش برای دکود داخلی ساده،
//!      در صورت شکست فولدبک به ffmpeg/ffprobe اگر در سیستم موجود بود

use crate::error::{Error, Result};
use std::path::Path;
use std::process::Command;

/// فرمت‌های پشتیبانی‌شدهٔ داخلی
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AudioFormat {
    Wav,
    Other,
}

/// تشخیص فرمت از پسوند
pub fn detect_format(path: &Path) -> AudioFormat {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("wav") | Some("wave") => AudioFormat::Wav,
        _ => AudioFormat::Other,
    }
}

/// خروجی دیکود: نمونه‌های mono f32 در [-1, 1] با فرکانس ۱۶kHz
pub struct DecodedAudio {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub duration_ms: i64,
}

/// دیکود فایل به PCM mono 16kHz
pub fn decode_file(path: &Path) -> Result<DecodedAudio> {
    if !path.exists() {
        return Err(Error::InvalidInput(format!(
            "فایل یافت نشد: {}",
            path.display()
        )));
    }

    match detect_format(path) {
        AudioFormat::Wav => decode_wav(path),
        AudioFormat::Other => decode_with_ffmpeg(path),
    }
}

/// دیکود WAV با hound + ری‌سمپل به 16kHz mono
fn decode_wav(path: &Path) -> Result<DecodedAudio> {
    let mut reader = hound::WavReader::open(path)
        .map_err(|e| Error::Audio(format!("بازکردن WAV شکست خورد: {}", e)))?;
    let spec = reader.spec();
    let sr = spec.sample_rate;
    let channels = spec.channels as usize;

    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| Error::Audio(format!("خواندن نمونه‌ها: {}", e)))?,
        hound::SampleFormat::Int => {
            let max = (1i64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|e| Error::Audio(format!("خواندن نمونه‌ها: {}", e)))?
                .into_iter()
                .map(|s| s as f32 / max)
                .collect()
        }
    };

    // ترکیب کانال‌ها به mono
    let mono = if channels > 1 {
        to_mono(&samples, channels)
    } else {
        samples
    };

    // ری‌سمپل به 16kHz
    let out = if sr != 16_000 {
        super::resample::linear_resample(&mono, sr, 16_000)
    } else {
        mono
    };

    let duration_ms = (out.len() as f64 / 16_000.0 * 1000.0) as i64;
    Ok(DecodedAudio {
        samples: out,
        sample_rate: 16_000,
        duration_ms,
    })
}

/// دیکود با ffmpeg (MP3/M4A/MP4/...) — خروجی PCM f32le 16k mono
fn decode_with_ffmpeg(path: &Path) -> Result<DecodedAudio> {
    // پیدا کردن ffmpeg
    let ffmpeg = find_ffmpeg()?;
    let raw = run_ffmpeg_to_pcm(&ffmpeg, path)?;

    // تفسار f32le
    let samples: Vec<f32> = raw
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();

    let duration_ms = (samples.len() as f64 / 16_000.0 * 1000.0) as i64;
    Ok(DecodedAudio {
        samples,
        sample_rate: 16_000,
        duration_ms,
    })
}

fn find_ffmpeg() -> Result<std::path::PathBuf> {
    // ۱) کنار فایل اجرایی برنامه
    if let Ok(exe) = std::env::current_exe() {
        let side = exe
            .parent()
            .map(|p| p.join("ffmpeg.exe"))
            .filter(|p| p.exists());
        if let Some(p) = side {
            return Ok(p);
        }
    }
    // ۲) مسیر PATH
    for name in ["ffmpeg", "ffmpeg.exe"] {
        if let Ok(out) = Command::new(name)
            .arg("-version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
        {
            if out.success() {
                return Ok(std::path::PathBuf::from(name));
            }
        }
    }
    Err(Error::Audio(
        "ffmpeg یافت نشد. برای پشتیبانی از MP3/MP4/M4A ffmpeg را نصب کنید یا فایل WAV بدهید.".into(),
    ))
}

fn run_ffmpeg_to_pcm(ffmpeg: &Path, input: &Path) -> Result<Vec<u8>> {
    let out = Command::new(ffmpeg)
        .args([
            "-i",
            input
                .to_str()
                .ok_or_else(|| Error::InvalidInput("مسیر فایل نامعتبر است".into()))?,
            "-vn", // حذف ویدیو
            "-ac",
            "1",
            "-ar",
            "16000",
            "-f",
            "f32le",
            "-hide_banner",
            "-loglevel",
            "error",
            "pipe:1",
        ])
        .output()
        .map_err(|e| Error::Audio(format!("اجرای ffmpeg: {}", e)))?;

    if !out.status.success() && out.stdout.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(Error::Audio(format!(
            "دیکود فایل شکست خورد: {}",
            err.chars().take(300).collect::<String>()
        )));
    }
    Ok(out.stdout)
}

/// میانگین کانال‌ها → mono
pub fn to_mono(samples: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return samples.to_vec();
    }
    let n = samples.len() / channels;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let mut sum = 0.0;
        for ch in 0..channels {
            sum += samples[i * channels + ch];
        }
        out.push(sum / channels as f32);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mono_downmix() {
        let stereo = [0.5, 0.5, 0.25, -0.25];
        let mono = to_mono(&stereo, 2);
        assert_eq!(mono, vec![0.5, 0.0]);
    }

    #[test]
    fn wav_roundtrip() {
        // ساخت WAV موقت ۱ ثانیه سکوت 44.1kHz و دیکود آن
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..44_100 {
            w.write_sample(0i16).unwrap();
        }
        w.finalize().unwrap();
        let d = decode_file(&path).unwrap();
        assert_eq!(d.sample_rate, 16_000);
        assert!((d.samples.len() as i64 - 16_000).abs() < 200);
    }
}

//! دیکود فایل صوتی/تصویری به PCM 16kHz mono
//!
//! استراتژی:
//!   1) WAV → دکودر داخلی hound (سریع، بدون وابستگی)
//!   2) MP3/M4A/MP4/FLAC/OGG/OPUS/AAC → دکودر داخلی symphonia
//!      (کاملاً آفلاین، بدون نیاز به ffmpeg)
//!   3) فرمت‌های خاص (MKV/WEBM/AVI/MOV/WMA) → ffmpeg اگر در سیستم
//!      موجود بود (فولدبک؛ ویدیوهای خالص معمولاً صدا در MP4 دارند که
//!      symphonia می‌خواند)

use crate::error::{Error, Result};
use std::path::Path;

/// فرمت‌های پشتیبانی‌شده
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AudioFormat {
    Wav,
    /// فرمت‌هایی که symphonia می‌خواند (mp3/m4a/mp4/flac/ogg/opus/aac)
    Symphonia,
    /// فرمت‌های کانتینری که فقط ffmpeg می‌تواند (mkv/webm/avi/mov/wma)
    FfmpegOnly,
    Unknown,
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
        Some("mp3") | Some("m4a") | Some("mp4") | Some("m4b") | Some("flac")
        | Some("ogg") | Some("oga") | Some("opus") | Some("aac") | Some("adts") => {
            AudioFormat::Symphonia
        }
        Some("mkv") | Some("webm") | Some("avi") | Some("mov") | Some("wmv") | Some("wma")
        | Some("mpg") | Some("mpeg") | Some("ts") | Some("3gp") => AudioFormat::FfmpegOnly,
        _ => AudioFormat::Unknown,
    }
}

/// خروجی دیکود: نمونه‌های mono f32 در [-1, 1] با فرکانس ۱۶kHz
#[derive(Debug)]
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

    // فایل‌های صفر بایت یا خیلی کوچک را زودتر رد کن
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.len() < 1024 {
            return Err(Error::Audio(
                "فایل خیلی کوچک است؛ فایل صوتی معتبر انتخاب کنید.".into(),
            ));
        }
    }

    match detect_format(path) {
        AudioFormat::Wav => decode_wav(path),
        AudioFormat::Symphonia => decode_symphonia(path),
        AudioFormat::FfmpegOnly | AudioFormat::Unknown => {
            // اول تلاش با symphonia (probing محتوایی، نه پسوندی)
            match decode_symphonia(path) {
                Ok(d) => Ok(d),
                // فولدبک به ffmpeg فقط برای کانتینرهای ویدیویی
                Err(_) => decode_with_ffmpeg(path),
            }
        }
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

/// دیکود با symphonia (MP3/M4A/MP4/FLAC/OGG/OPUS/AAC) — کاملاً داخلی
fn decode_symphonia(path: &Path) -> Result<DecodedAudio> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let src = std::fs::File::open(path)
        .map_err(|e| Error::Audio(format!("بازکردن فایل شکست خورد: {}", e)))?;
    let mss = MediaSourceStream::new(Box::new(src), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| Error::Audio(format!(
            "تشخیص/بازکردن فرمت شکست خورد: {}{}",
            e,
            ffmpeg_hint(path)
        )))?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| Error::Audio("هیچ مسیر صوتی در فایل پیدا نشد.".into()))?;

    let track_id = track.id;
    let src_rate = track.codec_params.sample_rate.unwrap_or(48_000);
    let src_channels = track
        .codec_params
        .channels
        .map(|c| c.count())
        .unwrap_or(1)
        .max(1);

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| Error::Audio(format!("ساخت دکودر شکست خورد: {}", e)))?;

    let mut samples: Vec<f32> = Vec::new();
    let mut decoded_buf: Option<SampleBuffer<f32>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(symphonia::core::errors::Error::IoError(ref e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break; // پایان فایل
            }
            Err(symphonia::core::errors::Error::ResetRequired) => {
                // کانتینرهای segmented (ogg chain) — دکودر را ادامه می‌دهیم
                continue;
            }
            Err(e) => {
                return Err(Error::Audio(format!("خواندن فایل شکست خورد: {}", e)));
            }
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                let frames = decoded.capacity() as u64 * spec.channels.count() as u64;
                if decoded_buf.is_none() {
                    decoded_buf = Some(SampleBuffer::<f32>::new(
                        decoded.capacity() as u64 * spec.channels.count() as u64,
                        spec,
                    ));
                }
                if let Some(buf) = decoded_buf.as_mut() {
                    buf.copy_interleaved_ref(decoded);
                    // نمونه‌های interleaved → جمع کانال‌ها به mono
                    let ch = spec.channels.count().max(1);
                    for frame in buf.samples().chunks(ch) {
                        let mut sum = 0.0f32;
                        for s in frame {
                            sum += *s;
                        }
                        samples.push(sum / ch as f32);
                    }
                }
                let _ = frames;
            }
            Err(symphonia::core::errors::Error::DecodeError(_)) => {
                continue; // فریم خراب → رد کن و ادامه بده
            }
            Err(symphonia::core::errors::Error::IoError(ref e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(e) => {
                return Err(Error::Audio(format!("دیکود شکست خورد: {}", e)));
            }
        }
    }

    if samples.is_empty() {
        return Err(Error::Audio(
            "هیچ صدا از فایل استخراج نشد؛ ممکن است فایل فقط ویدیو بدون مسیر صوتی باشد.".into(),
        ));
    }

    // نرمال‌سازی نمونه‌های خارج از بازه (برخی دکودرها i16→f32 با مقیاس متفاوت)
    let peak = samples.iter().fold(0.0f32, |a, &b| a.max(b.abs()));
    if peak > 1.5 {
        // احتمالاً مقیاس i16 خام است
        for s in samples.iter_mut() {
            *s /= 32_768.0;
        }
    }

    let out = if src_rate != 16_000 {
        super::resample::linear_resample(&samples, src_rate, 16_000)
    } else {
        samples
    };
    let _ = src_channels;

    let duration_ms = (out.len() as f64 / 16_000.0 * 1000.0) as i64;
    Ok(DecodedAudio {
        samples: out,
        sample_rate: 16_000,
        duration_ms,
    })
}

/// پیام راهنمای نصب ffmpeg فقط برای فرمت‌های ویدیویی خاص
fn ffmpeg_hint(_path: &Path) -> &'static str {
    ""
}

/// دیکود با ffmpeg (MKV/WEBM/AVI/...) — خروجی PCM f32le 16k mono
fn decode_with_ffmpeg(path: &Path) -> Result<DecodedAudio> {
    use std::process::Command;

    let ffmpeg = find_ffmpeg()?;
    let out = Command::new(ffmpeg)
        .args([
            "-i",
            path.to_str()
                .ok_or_else(|| Error::InvalidInput("مسیر فایل نامعتبر است".into()))?,
            "-vn",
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
        .map_err(|_| Error::Audio(NO_FFMPEG_MSG.to_string()))?;

    if !out.status.success() && out.stdout.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(Error::Audio(format!(
            "دیکود فایل شکست خورد: {}",
            err.chars().take(300).collect::<String>()
        )));
    }
    if out.stdout.is_empty() {
        return Err(Error::Audio(NO_FFMPEG_MSG_SHORT.to_string()));
    }

    let samples: Vec<f32> = out
        .stdout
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

const NO_FFMPEG_MSG: &str = "این فرمت (MKV/WEBM/AVI/…) نیاز به ffmpeg دارد. ffmpeg را نصب کنید یا فایل را به MP4/M4A/MP3 تبدیل کنید. راهنما: winget install Gyan.FFmpeg";
const NO_FFMPEG_MSG_SHORT: &str = "از این فایل صدا استخراج نشد؛ فایل را به MP4/MP3 تبدیل کنید یا ffmpeg نصب کنید.";

fn find_ffmpeg() -> Result<std::path::PathBuf> {
    use std::process::Command;
    if let Ok(exe) = std::env::current_exe() {
        let side = exe
            .parent()
            .map(|p| p.join("ffmpeg.exe"))
            .filter(|p| p.exists());
        if let Some(p) = side {
            return Ok(p);
        }
    }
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
    Err(Error::Audio(NO_FFMPEG_MSG.to_string()))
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

    #[test]
    fn format_detection() {
        use std::path::PathBuf;
        assert_eq!(detect_format(&PathBuf::from("a.wav")), AudioFormat::Wav);
        assert_eq!(detect_format(&PathBuf::from("a.MP3")), AudioFormat::Symphonia);
        assert_eq!(detect_format(&PathBuf::from("a.m4a")), AudioFormat::Symphonia);
        assert_eq!(detect_format(&PathBuf::from("a.mp4")), AudioFormat::Symphonia);
        assert_eq!(detect_format(&PathBuf::from("a.mkv")), AudioFormat::FfmpegOnly);
        assert_eq!(detect_format(&PathBuf::from("a.xyz")), AudioFormat::Unknown);
    }

    #[test]
    fn missing_file_err() {
        let e = decode_file(Path::new("/nonexistent/file.mp3")).unwrap_err();
        assert!(e.to_string().contains("یافت نشد"));
    }
}

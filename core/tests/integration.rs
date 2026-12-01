//! تست یکپارچهٔ سرتاسری: دیکود WAV → موتور Whisper → قوانین GoTranscript
//!
//! اجرا: cargo test --test integration -- --nocapture
//! پیش‌نیاز: متغیر محیطی FARSI_SCRIBE_MODEL به فایل ggml (tiny)

use farsiscribe_core::audio::decoder::decode_file;
use farsiscribe_core::engine::whisper_engine::{EngineConfig, WhisperEngine};
use farsiscribe_core::rules::{RulesEngine, RulesOptions, TimestampMode};

#[test]
#[ignore = "نیازمند مدل واقعی: FARSI_SCRIBE_MODEL و FARSI_SCRIBE_AUDIO"]
fn full_pipeline_transcribes_farsi() {
    let model_path = std::env::var("FARSI_SCRIBE_MODEL")
        .expect("FARSI_SCRIBE_MODEL باید به فایل ggml مدل اشاره کند");
    let audio_path = std::env::var("FARSI_SCRIBE_AUDIO")
        .unwrap_or_else(|_| "/tmp/farsi_test/sample1.wav".to_string());

    // ۱) دیکود
    let decoded = decode_file(std::path::Path::new(&audio_path))
        .expect("دیکود فایل صوتی شکست خورد");
    assert!(!decoded.samples.is_empty(), "بافر صوتی خالی است");
    assert_eq!(decoded.sample_rate, 16_000);
    println!(
        "دیکود: {} نمونه = {} میلی‌ثانیه",
        decoded.samples.len(),
        decoded.duration_ms
    );

    // ۲) موتور
    let cfg = EngineConfig {
        model_path,
        threads: 4,
        ..Default::default()
    };
    let mut engine = WhisperEngine::load(cfg).expect("بارگذاری مدل شکست خورد");
    let segments = engine
        .transcribe(&decoded.samples)
        .expect("تشخیص گفتار شکست خورد");
    println!("قطعات تشخیص‌داده‌شده: {}", segments.len());
    for s in &segments {
        println!("  [{} → {}] {}", s.start_ms, s.end_ms, s.text);
    }
    assert!(!segments.is_empty(), "هیچ قطعه‌ای تشخیص داده نشد");

    // ۳) قوانین
    let opts = RulesOptions {
        timestamps: TimestampMode::Every30Sec,
        speaker_labels: true,
        ..Default::default()
    };
    let result = RulesEngine::new(opts).process(&segments);
    println!("── پاراگراف‌ها ──");
    for p in &result.paragraphs {
        println!("  {}", p.text);
    }
    assert!(!result.paragraphs.is_empty());

    // آمار باید معقول باشد
    assert!(result.stats.segments_in >= 1);
    assert!(result.stats.duration_ms > 1000);
}

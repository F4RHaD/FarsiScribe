//! farsiscribe-core — هستهٔ منطق FarsiScribe
//!
//! این crate مستقل از Tauri است تا:
//!   ۱) روی هر پلتفرمی (لینوکس CI) قابل تست باشد
//!   ۲) پوستهٔ Tauri فقط لایهٔ نازک UI باشد
//!
//! ماژول‌ها:
//!   - `rules`     : موتور قوانین GoTranscript فارسی (پست‌پروسسینگ متن)
//!   - `audio`     : دیکود فایل صوتی + ری‌سمپل
//!   - `engine`    : موتور Whisper (بارگذاری مدل، تشخیص)

pub mod audio;
pub mod engine;
pub mod error;
pub mod rules;

pub use error::{Error, Result};

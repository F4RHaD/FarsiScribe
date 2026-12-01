//! خطاهای سراسری FarsiScribe
//!
//! این ماژول انواع خطای یکپارچه‌ی برنامه را تعریف می‌کند تا همهٔ لایه‌ها
//! (موتور Whisper، ضبط صدا، پردازش قوانین، دانلود مدل) از یک نوع خطای مشترک
//! استفاده کنند و پیام‌های کاربرپسند فارسی تولید شود.

use serde::Serialize;

/// نوع خطای یکپارچهٔ برنامه
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// خطای موتور تشخیص گفتار (Whisper)
    #[error("خطای موتور تشخیص گفتار: {0}")]
    Whisper(String),

    /// فایل مدل پیدا نشد یا خراب است
    #[error("مشکل فایل مدل: {0}")]
    Model(String),

    /// خطای خواندن/نوشتن فایل صوتی یا خروجی
    #[error("خطای فایل: {0}")]
    Io(#[from] std::io::Error),

    /// خطای شبکه هنگام دانلود مدل
    #[error("خطای شبکه: {0}")]
    Network(String),

    /// خطای دستگاه صوتی (میکروفون یا صدای سیستم)
    #[error("خطای دستگاه صوتی: {0}")]
    Audio(String),

    /// ورودی نامعتبر از سمت رابط کاربری
    #[error("ورودی نامعتبر: {0}")]
    InvalidInput(String),

    /// خطای داخلی برنامه
    #[error("خطای داخلی: {0}")]
    Internal(String),
}

impl From<whisper_rs::WhisperError> for Error {
    fn from(e: whisper_rs::WhisperError) -> Self {
        Error::Whisper(e.to_string())
    }
}

impl Serialize for Error {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

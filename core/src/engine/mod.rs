//! ماژول موتور: Whisper + زبان‌ها
//!
//! مدیریت مدل/دانلود در پوستهٔ Tauri است (engine/model_manager) چون به
//! رویدادهای UI وابسته است؛ اینجا فقط موتور محض تشخیص قرار دارد.

pub mod whisper_engine;

/// جدول شناسهٔ زبان whisper → کد ISO (زبان‌های پرکاربرد)
pub fn lang_id_to_code(id: i32) -> String {
    match id {
        0 => "en".into(),
        17 => "fa".into(),
        22 => "fr".into(),
        23 => "de".into(),
        24 => "es".into(),
        25 => "it".into(),
        26 => "ja".into(),
        27 => "ko".into(),
        30 => "nl".into(),
        31 => "pl".into(),
        32 => "pt".into(),
        33 => "ro".into(),
        35 => "ru".into(),
        44 => "tr".into(),
        45 => "uk".into(),
        50 => "zh".into(),
        51 => "ar".into(),
        60 => "hi".into(),
        71 => "ur".into(),
        _ => format!("lang-{}", id),
    }
}

/// کد زبان → نام فارسی
pub fn lang_code_to_fa(code: &str) -> String {
    match code {
        "fa" => "فارسی".into(),
        "en" => "انگلیسی".into(),
        "ar" => "عربی".into(),
        "tr" => "ترکی".into(),
        _ => code.to_string(),
    }
}

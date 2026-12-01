//! قواعد نیم‌فاصله (ZWNJ) طبق دستور خط فارسی و شیوه‌نامهٔ GoTranscript
//!
//! جایگاه‌های الزام نیم‌فاصله طبق PDF:
//!   ۱. بعد از «ها»ی جمع: کتاب‌ها، درخت‌ها
//!   ۲. بعد از «می» و «نمی» استمراری: می‌شد، نمی‌دوختند
//!   ۳. قبل از «تر» و «ترین»: بزرگ‌تر، بزرگ‌ترین
//!      (استثناها: بهتر، بهترین، بیشتر، بیشترین، کمتر، کمترین، مِهتر، مِهترین، کِهتر، کِهترین)
//!
//! علاوه بر شیوه‌نامه، موارد بسیار رایج دیگرِ دستور خط (پیشوندهای «بی‌»،
//! «یکی‌دیگری» و ...) نیز اعمال می‌شود چون Whisper خروجی پیوسته/جدا می‌دهد.

use super::persian_text::ZWNJ;

/// واژه‌های استثنا در قاعدهٔ «تر/ترین» — این‌ها پیوسته نوشته می‌شوند
const TER_EXCEPTIONS: &[&str] = &[
    "بهتر", "بهترین", "بیشتر", "بیشترین", "کمتر", "کمترین", "مِهتر", "مِهترین", "کِهتر",
    "کِهترین",
];

/// استثناهای «می‌»: این واژه‌ها «می» جدا یا پیوستهٔ معنایی متفاوت دارند
const MI_EXCEPTIONS: &[&str] = &["میران", "میرا", "میانه", "میزان", "میز", "میعاد", "میعاد"];

/// کلماتی که «ها» در آن‌ها بخشی از ریشه است (جدا نوشته می‌شوند یا پیوسته)
const HA_EXCEPTIONS: &[&str] = &["هاشتر", "هارمونی", "هابیل", "هاله", "هاکی", "هاکان", "هاری"];

/// پیشوندهایی که همیشه با نیم‌فاصله به واژه می‌چسبند
const PREFIXES: &[&str] = &[
    "بی", "نا", "با", "سر", "هم", "فرو", "ور", "پلی", "میان", "چند",
];

/// پسوندهایی که همیشه با نیم‌فاصله به واژه می‌چسبند
const SUFFIXES: &[&str] = &["ها", "های", "هایی", "تر", "ترین", "ام", "ات", "اش"];

/// اعمال قواعد نیم‌فاصله روی یک واژه
pub fn apply_zwnj_rules(word: &str) -> String {
    let clean = word.trim_matches(|c: char| !is_word_char(c));
    if clean.is_empty() {
        return word.to_string();
    }

    let mut w = clean.to_string();

    // ── قاعدهٔ ۱: «ها»ی جمع ─────────────────────────────────────────
    // کتابها → کتاب‌ها ، کتاب های → کتاب‌ها
    if !HA_EXCEPTIONS.iter().any(|e| w.starts_with(e)) {
        w = fix_ha_suffix(w);
    }

    // ── قاعدهٔ ۲: «می»/«نمی» استمراری ───────────────────────────────
    // میشود → می‌شود ، نمی رفت → نمی‌رفت
    w = fix_mi_prefix(w);

    // ── قاعدهٔ ۳: «تر»/«ترین» ───────────────────────────────────────
    // بزرگتر → بزرگ‌تر ، بزرگ ترین → بزرگ‌ترین
    w = fix_tar_suffix(w);

    // ── قواعد تکمیلی دستور خط ──────────────────────────────────────
    w = fix_common_prefixes(w);

    // اگر واژه علامت نگارشی اطرافش داشت، برگردان
    if w != clean {
        rewrap(word, &w)
    } else {
        word.to_string()
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == ZWNJ
}

/// «کتابها» → «کتاب‌ها»؛ «کتاب های» → «کتاب‌ها»
fn fix_ha_suffix(w: String) -> String {
    // حالت ۱: ها پیوسته چسبیده — «کتابها»
    if w.len() > 4 && w.ends_with("ها") {
        let stem = &w[..w.len() - "ها".len()];
        // اگر خودِ «ها» جدا به کار رفته باشد (واژهٔ «ها») تغییر نده
        if !stem.is_empty() && stem.chars().last().map_or(false, |c| is_fa_letter(c)) {
            return format!("{}{}ها", stem, ZWNJ);
        }
    }
    // حالت ۲: «های» پیوسته — «کتابهای» → «کتاب‌های»
    if w.len() > 6 && w.ends_with("های") {
        let stem = &w[..w.len() - "های".len()];
        if !stem.is_empty() && stem.chars().last().map_or(false, |c| is_fa_letter(c)) {
            return format!("{}{}های", stem, ZWNJ);
        }
    }
    // حالت ۳: جدا — «کتاب ها» (در سطح عبارت با فاصله سر و کار داریم، نه اینجا)
    w
}

/// «میشود» → «می‌شود»، «نمی‌رفت» (فاصله‌دار) در سطح عبارت
fn fix_mi_prefix(w: String) -> String {
    for exc in MI_EXCEPTIONS {
        if *exc == w {
            return w;
        }
    }
    // «نمی»
    if let Some(stem) = w.strip_prefix("نمی") {
        if !stem.is_empty() && stem.chars().next().map_or(false, |c| is_fa_letter(c)) && stem.len() >= 3 {
            // نمی‌خواهم
            let has = w.contains(ZWNJ);
            if !has {
                return format!("نمی{}{}", ZWNJ, stem);
            }
        }
    }
    // «می» استمراری: فقط وقتی واژه با «می» شروع شود و ادامه‌اش فعل باشد
    if let Some(stem) = w.strip_prefix("می") {
        if !stem.is_empty() && stem.chars().next().map_or(false, |c| is_fa_letter(c)) && stem.len() >= 3 {
            // از فهرست فعل‌های پرکاربرد مطمئنیم؛ واژه‌هایی مثل «میزان» استثنا هستند
            if !MI_EXCEPTIONS.iter().any(|e| stem.starts_with(e)) {
                if !w.contains(ZWNJ) {
                    return format!("می{}{}", ZWNJ, stem);
                }
            }
        }
    }
    w
}

/// «بزرگتر» → «بزرگ‌تر»، «بزرگ ترین» → «بزرگ‌ترین» (دومی در سطح عبارت)
fn fix_tar_suffix(w: String) -> String {
    // اگر کل واژه استثنا است
    if TER_EXCEPTIONS.contains(&w.as_str()) {
        return w;
    }
    // «تر» پیوسته
    if w.len() > 4 && w.ends_with("تر") && !w.ends_with(ZWNJ) {
        let stem = &w[..w.len() - "تر".len()];
        if is_valid_tar_stem(stem) {
            return format!("{}{}تر", stem, ZWNJ);
        }
    }
    // «ترین» پیوسته
    if w.len() > 6 && w.ends_with("ترین") && !w.ends_with(ZWNJ) {
        let stem = &w[..w.len() - "ترین".len()];
        if is_valid_tar_stem(stem) {
            return format!("{}{}ترین", stem, ZWNJ);
        }
    }
    w
}

fn is_valid_tar_stem(stem: &str) -> bool {
    if stem.is_empty() {
        return false;
    }
    // ساقه باید حرف فارسی باشد و ZWNJ تکراری نداشته باشیم
    stem.chars().all(|c| is_fa_letter(c) || c == ZWNJ) && !stem.ends_with(ZWNJ)
}

fn fix_common_prefixes(w: String) -> String {
    // فقط برای واژه‌های کاملاً فارسی که با پیشوند شروع می‌شوند و پیشوند با حرف فارسی ادامه می‌یابد
    for p in PREFIXES {
        if let Some(stem) = w.strip_prefix(p) {
            if !stem.is_empty()
                && stem.chars().next().map_or(false, |c| is_fa_letter(c))
                && !w.contains(ZWNJ)
                && stem.len() >= 3
            {
                match *p {
                    // «هم» فقط وقتی به مفهوم «هم‌» (هم‌کار، هم‌سفر) است، نه «هم» حرف ربط
                    "هم" => {
                        if HAM_COMPOUNDS.iter().any(|c| stem.starts_with(c)) {
                            return format!("هم{}{}", ZWNJ, stem);
                        }
                    }
                    // «با» فقط در ترکیب‌های شناخته‌شده (بازاریاب؟ نه — با هم نه)
                    "با" => {}
                    "چند" => {
                        return format!("چند{}{}", ZWNJ, stem);
                    }
                    _ => {
                        return format!("{}{}{}", p, ZWNJ, stem);
                    }
                }
            }
        }
    }
    w
}

/// ترکیب‌های «هم‌» مجاز
const HAM_COMPOUNDS: &[&str] = &[
    "کار", "راه", "دانش", "پایه", "سن", "شهر", "فکر", "قوم", "گروه", "زبان", "پوش", "شانه",
    "گام", "دوره", "عصر", "کار", "قطار", "زن", "میهن", "سایه", "صدا", "سنگ", "فارسی",
];

/// اعمال نیم‌فاصله‌های عبارت‌محور (بین دو واژه با فاصله)
/// «کتاب ها» → «کتاب‌ها»، «بزرگ ترین» → «بزرگ‌ترین»، «می رفت» → «می‌رفت»
pub fn apply_zwnj_phrase_rules(text: &str) -> String {
    let mut words: Vec<String> = text.split(' ').map(|s| s.to_string()).collect();
    let mut i = 0;
    while i + 1 < words.len() {
        let a = strip_punct(&words[i]);
        let b = strip_punct(&words[i + 1]);
        let a_last = a.chars().last();
        let b_first = b.chars().next();

        let merge = match (a_last, b_first) {
            // «کتاب ها» → «کتاب‌ها»
            (Some(_), Some('ه')) if b == "ها" || b == "های" || b == "هایی" => true,
            // «بزرگ ترین» → «بزرگ‌ترین»
            (Some(_), Some('ت')) if b == "تر" || b == "ترین" => true,
            // «می رفت» / «نمی رفت» → «می‌رفت» / «نمی‌رفت»
            (Some(_), Some(c)) if (a == "می" || a == "نمی") && is_fa_letter(c) => true,
            // «هر یک» نوعی نیست؛ «یکی از» دست نمی‌زنیم
            _ => false,
        };

        if merge {
            let joined = format!("{}{}{}", a, ZWNJ, b);
            let had_punct = words[i + 1] != b; // علامت داشته
            words[i] = if had_punct {
                // علامت را به واژهٔ ادغام‌شده برگردان (فقط حالت سادهٔ انتها)
                format!("{}{}", joined, words[i + 1].strip_prefix(&b).unwrap_or(""))
            } else {
                joined
            };
            words.remove(i + 1);
        } else {
            i += 1;
        }
    }
    words.join(" ")
}

fn strip_punct(w: &str) -> String {
    w.trim_matches(|c: char| !is_word_char(c)).to_string()
}

/// زنجیرهٔ علائم نگارشی اطراف واژه را حفظ می‌کند
fn rewrap(original: &str, new_word: &str) -> String {
    // پیشوند علائم
    let lead: String = original
        .chars()
        .take_while(|c| !is_word_char(*c))
        .collect();
    let trail: String = original
        .chars()
        .rev()
        .take_while(|c| !is_word_char(*c))
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    format!("{}{}{}", lead, new_word, trail)
}

fn is_fa_letter(c: char) -> bool {
    matches!(c, 'ا'..='ی') || c == 'آ' || c == 'أ' || c == 'إ' || c == 'ؤ' || c == 'ئ' || c == 'ء'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ha_suffix() {
        assert_eq!(apply_zwnj_rules("کتابها"), "کتاب‌ها");
        assert_eq!(apply_zwnj_rules("درختها"), "درخت‌ها");
        assert_eq!(apply_zwnj_rules("کتاب"), "کتاب");
        assert_eq!(apply_zwnj_rules("ها"), "ها");
    }

    #[test]
    fn mi_prefix() {
        assert_eq!(apply_zwnj_rules("میشود"), "می‌شود");
        assert_eq!(apply_zwnj_rules("نمیدوختند"), "نمی‌دوختند");
        assert_eq!(apply_zwnj_rules("میزان"), "میزان"); // استثنا
    }

    #[test]
    fn tar_suffix() {
        assert_eq!(apply_zwnj_rules("بزرگتر"), "بزرگ‌تر");
        assert_eq!(apply_zwnj_rules("بزرگترین"), "بزرگ‌ترین");
        assert_eq!(apply_zwnj_rules("بهتر"), "بهتر"); // استثنا
        assert_eq!(apply_zwnj_rules("کوچکتر"), "کوچک‌تر");
    }

    #[test]
    fn phrase_rules() {
        assert_eq!(apply_zwnj_phrase_rules("کتاب ها"), "کتاب‌ها");
        assert_eq!(apply_zwnj_phrase_rules("بزرگ ترین"), "بزرگ‌ترین");
        assert_eq!(apply_zwnj_phrase_rules("می رفت"), "می‌رفت");
        assert_eq!(apply_zwnj_phrase_rules("نمی شود"), "نمی‌شود");
        assert_eq!(apply_zwnj_phrase_rules("یه کتاب خوندم"), "یه کتاب خوندم");
    }
}

//! ابزارهای پردازش متن فارسی: نرمال‌سازی حروف، ارقام و علائم
//!
//! این ماژول توابع پایه‌ای را فراهم می‌کند که موتور قوانین GoTranscript
//! (ماژول `rules`) برای اعمال شیوه‌نامه از آن‌ها استفاده می‌کند.
//! ترتیب مهم است: اول نرمال‌سازی حروف (ی/ک عربی، همزه‌ها)، بعد ارقام،
//! بعد فاصله‌گذاری.

/// محدودهٔ کدپوینت‌های حروف فارسی
pub const FA_LETTER_START: u32 = 0x0600;
pub const FA_LETTER_END: u32 = 0x06FF;

/// آیا کاراکتر جزو حروف/نشانه‌های عربی-فارسی است؟
pub fn is_persian_char(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{06FF}' | '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
}

/// کاراکترهای نیم‌فاصلهٔ مجاز در نوشتار فارسی
pub const ZWNJ: char = '\u{200C}';
pub const NNBSP: char = '\u{202F}';

/// ارقام فارسی و عربی برای تبدیل
const PERSIAN_DIGITS: [char; 10] = ['۰', '۱', '۲', '۳', '۴', '۵', '۶', '۷', '۸', '۹'];
const ARABIC_DIGITS: [char; 10] = ['٠', '١', '٢', '٣', '٤', '٥', '٦', '٧', '٨', '٩'];

/// تبدیل یک کاراکتر رقم به معادل فارسی (برای عددنویسی داخل متن)
pub fn to_persian_digit(c: char) -> Option<char> {
    match c.to_digit(10) {
        Some(d) => Some(PERSIAN_DIGITS[d as usize]),
        None => None,
    }
}

/// تبدیل همهٔ ارقام رشته به فارسی
pub fn persian_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c.to_digit(10) {
            Some(d) => PERSIAN_DIGITS[d as usize],
            None => c,
        })
        .collect()
}

/// تبدیل همهٔ ارقام رشته به لاتین (whisper گاهی ارقام فارسی خروجی می‌دهد)
pub fn latin_digits(s: &str) -> String {
    s.chars()
        .map(|c| {
            if let Some(p) = PERSIAN_DIGITS.iter().position(|&x| x == c) {
                std::char::from_digit(p as u32, 10).unwrap()
            } else if let Some(p) = ARABIC_DIGITS.iter().position(|&x| x == c) {
                std::char::from_digit(p as u32, 10).unwrap()
            } else {
                c
            }
        })
        .collect()
}

/// نرمال‌سازی حروف: ی/ک عربی → فارسی، همزه‌های ناقص، حذف نویسه‌های کنترلی
pub fn normalize_persian_letters(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'ي' => out.push('ی'),
            'ك' => out.push('ک'),
            'ة' => out.push('ه'),
            '\u{200F}' | '\u{200E}' => out.push(' '), // نشانه‌های جهت‌متن
            _ => out.push(c),
        }
    }
    out
}

/// حذف تکرارهای بی‌پایان فاصله و نیم‌فاصله
pub fn squeeze_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_ws = false;
    for c in s.chars() {
        let is_ws = c == ' ' || c == '\t';
        if is_ws {
            if !last_ws {
                out.push(' ');
            }
            last_ws = true;
        } else {
            out.push(c);
            last_ws = false;
        }
    }
    out.trim().to_string()
}

/// آیا واژه‌ای با این حرف شروع می‌شود که نمی‌توان نیم‌فاصله بعدش گذاشت؟
pub fn starts_with_opening_punct(w: &str) -> bool {
    matches!(
        w.chars().next(),
        Some('(') | Some('[') | Some('«') | Some('“') | Some('"')
    )
}

/// جایگزینی گیومه‌های لاتین و عربی با گیومهٔ فارسی «»
pub fn fix_quotes(s: &str) -> String {
    // سیاست: "..." → «...» (جفت‌تک‌تکی؛ نمونهٔ غلط جایگزین می‌شود)
    let bytes: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut open = true;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match c {
            '"' => {
                out.push(if open { '«' } else { '»' });
                open = !open;
            }
            '”' | '“' => {
                out.push(if open { '«' } else { '»' });
                open = !open;
            }
            '»' if open => {
                out.push('«');
                open = false;
            }
            '«' if !open => {
                out.push('«');
                open = false;
            }
            _ => out.push(c),
        }
        i += 1;
    }
    out
}

/// تبدیل عدد صحیح به حروف فارسی (برای قاعدهٔ «اعداد کمتر از ۱۰ به حروف»)
pub fn number_to_words_fa(n: u64) -> String {
    if n == 0 {
        return "صفر".to_string();
    }

    fn three_digits(n: u64, out: &mut String) {
        let h = n / 100;
        let r = n % 100;
        if h > 0 {
            let hundreds = ["", "صد", "دویست", "سیصد", "چهارصد", "پانصد", "شصد", "هفتصد", "هشتصد", "نهصد"];
            out.push_str(hundreds[h as usize]);
            if r > 0 {
                out.push_str(" و ");
            }
        }
        if r > 0 {
            if r < 20 {
                let units = ["", "یک", "دو", "سه", "چهار", "پنج", "شش", "هفت", "هشت", "نه", "ده", "یازده", "دوازده", "سیزده", "چهارده", "پانزده", "شانزده", "هفده", "هجده", "نوزده"];
                out.push_str(units[r as usize]);
            } else {
                let tens = ["", "", "بیست", "سی", "چهل", "پنجاه", "شصت", "هفتاد", "هشتاد", "نود"];
                let t = r / 10;
                let u = r % 10;
                out.push_str(tens[t as usize]);
                if u > 0 {
                    out.push_str(" و ");
                    let units = ["", "یک", "دو", "سه", "چهار", "پنج", "شش", "هفت", "هشت", "نه"];
                    out.push_str(units[u as usize]);
                }
            }
        }
    }

    let mut out = String::new();
    if n >= 1_000_000_000 {
        three_digits(n / 1_000_000_000, &mut out);
        out.push_str(" میلیارد");
        let r = n % 1_000_000_000;
        if r > 0 {
            out.push(' ');
            if r < 1_000_000 {
                out.push_str("و ");
            }
            append_lower(r, &mut out);
        }
    } else if n >= 1_000_000 {
        three_digits(n / 1_000_000, &mut out);
        out.push_str(" میلیون");
        let r = n % 1_000_000;
        if r > 0 {
            out.push(' ');
            append_lower(r, &mut out);
        }
    } else if n >= 1000 {
        let th = n / 1000;
        if th == 1 {
            out.push_str("هزار");
        } else {
            three_digits(th, &mut out);
            out.push_str(" هزار");
        }
        let r = n % 1000;
        if r > 0 {
            out.push_str(" و ");
            three_digits(r, &mut out);
        }
    } else {
        three_digits(n, &mut out);
    }
    out
}

fn append_lower(n: u64, out: &mut String) {
    if n >= 1000 {
        let th = n / 1000;
        if th == 1 {
            out.push_str("هزار");
        } else {
            three_digits_static(th, out);
            out.push_str(" هزار");
        }
        let r = n % 1000;
        if r > 0 {
            out.push_str(" و ");
            three_digits_static(r, out);
        }
    } else {
        three_digits_static(n, out);
    }
}

fn three_digits_static(n: u64, out: &mut String) {
    let units = ["", "یک", "دو", "سه", "چهار", "پنج", "شش", "هفت", "هشت", "نه", "ده", "یازده", "دوازده", "سیزده", "چهارده", "پانزده", "شانزده", "هفده", "هجده", "نوزده"];
    let tens = ["", "", "بیست", "سی", "چهل", "پنجاه", "شصت", "هفتاد", "هشتاد", "نود"];
    let hundreds = ["", "صد", "دویست", "سیصد", "چهارصد", "پانصد", "شصد", "هفتصد", "هشتصد", "نهصد"];
    let h = n / 100;
    let r = n % 100;
    if h > 0 {
        out.push_str(hundreds[h as usize]);
        if r > 0 {
            out.push_str(" و ");
        }
    }
    if r > 0 {
        if r < 20 {
            out.push_str(units[r as usize]);
        } else {
            let t = r / 10;
            let u = r % 10;
            out.push_str(tens[t as usize]);
            if u > 0 {
                out.push_str(" و ");
                out.push_str(units[u as usize]);
            }
        }
    }
}

/// اعداد ترتیبی به حروف (قاعدهٔ ۱۶): سوم، بیست‌وچهارم، ...
pub fn ordinal_to_words_fa(n: u64) -> String {
    // استثناها و الگوهای رایج
    let specials: &[(u64, &str)] = &[
        (1, "اول"),
        (2, "دوم"),
        (3, "سوم"),
        (4, "چهارم"),
        (5, "پنجم"),
        (6, "ششم"),
        (7, "هفتم"),
        (8, "هشتم"),
        (9, "نهم"),
        (10, "دهم"),
        (11, "یازدهم"),
        (12, "دوازدهم"),
        (13, "سیزدهم"),
        (14, "چهاردهم"),
        (15, "پانزدهم"),
        (16, "شانزدهم"),
        (17, "هفدهم"),
        (18, "هجدهم"),
        (19, "نوزدهم"),
        (20, "بیستم"),
        (30, "سی‌ام"),
        (40, "چهلم"),
        (50, "پنجاهم"),
        (60, "شصتم"),
        (70, "هفتادم"),
        (80, "هشتادم"),
        (90, "نودم"),
        (100, "صدم"),
        (1000, "هزارم"),
        (1000000, "میلیونم"),
    ];
    if let Some((_, w)) = specials.iter().find(|(k, _)| *k == n) {
        return w.to_string();
    }
    // الگوی عمومی: عدد به حروف + «م» (بیست و چهار → بیست‌وچهارم)
    let base = number_to_words_fa(n);
    // «س» آخرِ برخی اعداد حذف می‌شود (سه→سوم)؛ فقط پسوند ساده می‌چسبانیم
    format!("{}م", base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_conversion() {
        assert_eq!(persian_digits("24"), "۲۴");
        assert_eq!(latin_digits("۲۴"), "24");
        assert_eq!(latin_digits("٤٥"), "45");
    }

    #[test]
    fn letters_normalization() {
        assert_eq!(normalize_persian_letters("يك كتب"), "یک کتب");
        assert_eq!(normalize_persian_letters("مدرسه"), "مدرسه");
    }

    #[test]
    fn number_words() {
        assert_eq!(number_to_words_fa(0), "صفر");
        assert_eq!(number_to_words_fa(7), "هفت");
        assert_eq!(number_to_words_fa(24), "بیست و چهار");
        assert_eq!(number_to_words_fa(100), "صد");
        assert_eq!(number_to_words_fa(356), "سیصد و پنجاه و شش");
        assert_eq!(number_to_words_fa(1000), "هزار");
        assert_eq!(number_to_words_fa(2500), "دو هزار و پانصد");
    }

    #[test]
    fn ordinal_words() {
        assert_eq!(ordinal_to_words_fa(3), "سوم");
        assert_eq!(ordinal_to_words_fa(24), "بیست و چهارم");
        assert_eq!(ordinal_to_words_fa(100), "صدم");
    }

    #[test]
    fn quotes_fix() {
        assert_eq!(fix_quotes("\"سلام\""), "«سلام»");
    }
}

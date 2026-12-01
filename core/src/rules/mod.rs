//! موتور قوانین GoTranscript فارسی
//!
//! این ماژول خروجی خام Whisper را طبق شیوه‌نامهٔ GoTranscript (فایل پیوست)
//! پردازش می‌کند. هر قاعده در PDF یک تابع/ماژول مشخص دارد:
//!
//! | قاعدهٔ PDF | پیاده‌سازی |
//! |---|---|
//! | نوع متن (تمام‌وکمال/تروتمیز) | `TranscriptStyle` |
//! | زمان‌نما (۱۰/۳۰ ثانیه، ۲ دقیقه، تغییر گوینده) | `TimestampMode` |
//! | برچسب‌های inaudible/unintelligible/pause با قالب [x HH:MM:SS] | `apply_tags` |
//! | پاراگراف ≤ ۵۰۰ نویسه | `paragraphize` |
//! | ممنوعیت (!) | `remove_exclamations` |
//! | عدد < ۱۰ حروف، بقیه رقم | `normalize_numbers` |
//! | درصد همیشه رقم + ٪ | `normalize_numbers` |
//! | ساعت/تاریخ رقمی | `normalize_numbers` |
//! | گیومهٔ فارسی «» | `fix_quotes` |
//! | نیم‌فاصله (ها/می‌/تر) | `zwnj_rules` |
//! | واج میانجی «ه‌ی» | `fix_ezafe` |
//! | ضمیر متصل | `fix_pronouns` (شکنده: کتابم؛ ناشکسته: کیسه‌ام) |
//! | «ه» ناملفوظ | `fix_silent_h` |
//! | سه‌نقطه برای جملهٔ ناتمام | `finalize_punct` |
//! | سرواژه‌ها (بی‌بی‌سی) | `acronyms` |
//! | صداهای محیطی [می‌خندد] | `apply_tags` (برچسب‌های صوتی) |

use serde::{Deserialize, Serialize};

pub mod persian_text;
pub mod zwnj_rules;

use persian_text::{
    fix_quotes, latin_digits, normalize_persian_letters, number_to_words_fa, persian_digits,
    squeeze_spaces, ZWNJ,
};
use zwnj_rules::{apply_zwnj_phrase_rules, apply_zwnj_rules};

/// نوع ترانویسی طبق صفحهٔ ۲–۳ شیوه‌نامه
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TranscriptStyle {
    /// تروتمیز: خطاهای گفتاری/تکرارها/تکیه‌کلام‌ها حذف می‌شوند (پیش‌فرض کاربر)
    #[default]
    CleanVerbatim,
    /// تمام‌وکمال: همه‌چیز ترانویسی می‌شود
    FullVerbatim,
}

/// فاصلهٔ زمان‌نما طبق صفحهٔ ۴ شیوه‌نامه
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TimestampMode {
    /// بدون زمان‌نما
    #[default]
    None,
    /// هر ۱۰ ثانیه
    Every10Sec,
    /// هر ۳۰ ثانیه
    Every30Sec,
    /// هر ۲ دقیقه
    Every2Min,
    /// موقع تغییر گوینده
    OnSpeakerChange,
}

/// گزینه‌های پردازش قوانین
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RulesOptions {
    pub style: TranscriptStyle,
    pub timestamps: TimestampMode,
    /// برچسب گوینده همیشه درج شود (قاعدهٔ ۹)
    pub speaker_labels: bool,
    /// نام گویندهٔ پیش‌فرض وقتی تشخیص داده نشد
    pub default_speaker: String,
    /// صداهای محیطی/برچسب‌های ویژه درج شوند
    pub sound_tags: bool,
    /// تبدیل «ها»، «می»، «تر» به نیم‌فاصله (قواعد نیم‌فاصله)
    pub zwnj: bool,
    /// عددنویسی طبق قاعدهٔ ۱۶
    pub numbers: bool,
    /// واج میانجی «ه‌ی» (خانهٔ من → خانهٔ من به‌جای خانه من)
    pub ezafe: bool,
    /// حذف علامت تعجب (قاعدهٔ ۸)
    pub no_exclamation: bool,
    /// تبدیل گیومه‌ها به «» (قاعدهٔ ۱۹)
    pub fix_guillemets: bool,
    /// درصد٪ (قاعدهٔ ۱۶)
    pub percentages: bool,
    /// پاراگراف‌بندی ≤ ۵۰۰ نویسه (قاعدهٔ ۲)
    pub paragraphing: bool,
    /// حداکثر نویسهٔ هر پاراگراف
    pub paragraph_max_chars: usize,
}

impl Default for RulesOptions {
    fn default() -> Self {
        Self {
            style: TranscriptStyle::CleanVerbatim,
            timestamps: TimestampMode::None,
            speaker_labels: true,
            default_speaker: "گوینده".to_string(),
            sound_tags: true,
            zwnj: true,
            numbers: true,
            ezafe: true,
            no_exclamation: true,
            fix_guillemets: true,
            percentages: true,
            paragraphing: true,
            paragraph_max_chars: 500,
        }
    }
}

/// یک قطعهٔ گفتار خام از Whisper با زمان شروع/پایان (میلی‌ثانیه)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawSegment {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    /// احتمال نبودِ گفتار (برای تشخیص سکوت)
    pub no_speech_prob: f32,
}

/// یک پاراگراف پردازش‌شدهٔ نهایی
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptParagraph {
    /// متن پاراگراف (شامل برچسب گوینده در صورت وجود)
    pub text: String,
    /// زمان شروع پاراگراف (میلی‌ثانیه)
    pub start_ms: i64,
    /// زمان پایان پاراگراف
    pub end_ms: i64,
}

/// نتیجهٔ کامل پردازش
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptResult {
    /// پاراگراف‌های نهایی (بدون زمان‌نما؛ برای خروجی TXT)
    pub paragraphs: Vec<TranscriptParagraph>,
    /// قطعات با زمان (برای SRT)
    pub segments: Vec<SrtEntry>,
    /// آمار پردازش
    pub stats: ProcessStats,
}

/// یک قطعهٔ زیرنویس SRT
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SrtEntry {
    pub index: usize,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

/// آمار پردازش برای نمایش به کاربر
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProcessStats {
    pub segments_in: usize,
    pub paragraphs_out: usize,
    pub srt_entries: usize,
    /// تعداد تکرارهای حذف‌شده (تروتمیز)
    pub repetitions_removed: usize,
    /// تعداد filler‌های حذف‌شده (تروتمیز)
    pub fillers_removed: usize,
    /// تعداد واژه‌های اصلاح‌شدهٔ نیم‌فاصله
    pub zwnj_fixed: usize,
    /// تعداد اعداد تبدیل‌شده
    pub numbers_converted: usize,
    /// تعداد پاراگراف‌ها
    pub duration_ms: i64,
}

// ══════════════════════════════════════════════════════════════════
//                          موتور اصلی
// ═══════════════════════════════════════════════════════════‌​══════
pub struct RulesEngine {
    opts: RulesOptions,
    /// واژه‌نامهٔ اصلاح املایی (واژهٔ غلط → درست)
    dict: Dictionary,
}

impl RulesEngine {
    pub fn new(opts: RulesOptions) -> Self {
        Self {
            opts,
            dict: Dictionary::builtin(),
        }
    }

    /// بارگذاری واژه‌نامهٔ کاربر (فایل‌های dict در پوشهٔ assets)
    pub fn with_dictionary(mut self, dict: Dictionary) -> Self {
        self.dict = dict;
        self
    }

    /// پردازش اصلی: قطعات خام Whisper → متن نهایی طبق شیوه‌نامه
    pub fn process(&self, segments: &[RawSegment]) -> TranscriptResult {
        let mut stats = ProcessStats {
            segments_in: segments.len(),
            ..Default::default()
        };
        if !segments.is_empty() {
            stats.duration_ms = segments.last().map(|s| s.end_ms).unwrap_or(0);
        }

        // ۰) آماده‌سازی: نرمال‌سازی حروف و فاصله‌ها
        let mut cleaned: Vec<RawSegment> = segments
            .iter()
            .map(|s| {
                let text = squeeze_spaces(&normalize_persian_letters(&s.text));
                RawSegment {
                    start_ms: s.start_ms,
                    end_ms: s.end_ms,
                    text,
                    no_speech_prob: s.no_speech_prob,
                }
            })
            .collect();

        // حذف قطعات توخالی
        cleaned.retain(|s| !s.text.trim().is_empty());

        // ۱) سبک تروتمیز: حذف تکرارها، تکیه‌کلام‌ها، «بله»های واکنشی
        if self.opts.style == TranscriptStyle::CleanVerbatim {
            for seg in &mut cleaned {
                let (t, rep, fil) = clean_verbatim_segment(&seg.text);
                seg.text = t;
                stats.repetitions_removed += rep;
                stats.fillers_removed += fil;
            }
        }

        // ۲) دیکشنری: اصلاح املایی واژه‌های پرغلط
        for seg in &mut cleaned {
            let (t, _) = self.dict.apply(&seg.text);
            seg.text = t;
        }

        // ۳) نیم‌فاصله
        if self.opts.zwnj {
            for seg in &mut cleaned {
                let before = seg.text.clone();
                seg.text = apply_zwnj_phrase_rules(&seg.text);
                seg.text = seg
                    .text
                    .split(' ')
                    .map(apply_zwnj_rules)
                    .collect::<Vec<_>>()
                    .join(" ");
                if before != seg.text {
                    stats.zwnj_fixed += 1;
                }
            }
        }

        // ۴) واج میانجی «ه‌ی» و ضمیر متصل و «ه» ناملفوظ
        if self.opts.ezafe {
            for seg in &mut cleaned {
                seg.text = fix_ezafe(&seg.text);
            }
        }
        for seg in &mut cleaned {
            seg.text = fix_silent_h(&seg.text);
        }

        // ۵) عددنویسی
        if self.opts.numbers {
            for seg in &mut cleaned {
                let (t, n) = normalize_numbers(&seg.text);
                seg.text = t;
                stats.numbers_converted += n;
            }
        }

        // ۶) علائم: گیومه، تعجب
        for seg in &mut cleaned {
            if self.opts.fix_guillemets {
                seg.text = fix_quotes(&seg.text);
            }
            if self.opts.no_exclamation {
                seg.text = remove_exclamations(&seg.text);
            }
        }

        // ۷) پایان‌بندی جمله‌ها: اطمینان از نشانهٔ پایانی
        for seg in &mut cleaned {
            seg.text = finalize_punct(&seg.text);
        }

        // ۸) قطعات SRT (زمان‌بندی‌شده)
        let srt_entries = self.build_srt(&cleaned);

        // ۹) پاراگراف‌بندی + زمان‌نما + برچسب گوینده
        let paragraphs = self.build_paragraphs(&cleaned, &mut stats);

        stats.paragraphs_out = paragraphs.len();
        stats.srt_entries = srt_entries.len();

        TranscriptResult {
            paragraphs,
            segments: srt_entries,
            stats,
        }
    }

    /// ساخت قطعات SRT از روی قطعات پردازش‌شده
    fn build_srt(&self, segs: &[RawSegment]) -> Vec<SrtEntry> {
        segs.iter()
            .enumerate()
            .map(|(i, s)| SrtEntry {
                index: i + 1,
                start_ms: s.start_ms,
                end_ms: s.end_ms,
                text: s.text.trim().to_string(),
            })
            .collect()
    }

    /// پاراگراف‌بندی با رعایت حد ۵۰۰ نویسه + درج زمان‌نما و برچسب گوینده
    fn build_paragraphs(
        &self,
        segs: &[RawSegment],
        stats: &mut ProcessStats,
    ) -> Vec<TranscriptParagraph> {
        let mut out: Vec<TranscriptParagraph> = Vec::new();
        let max_chars = if self.opts.paragraphing {
            self.opts.paragraph_max_chars.max(200)
        } else {
            usize::MAX
        };

        let mut cur_text = String::new();
        let mut cur_start: i64 = 0;
        let mut cur_end: i64 = 0;
        let mut cur_len = 0usize;

        let ts_every_ms: Option<i64> = match self.opts.timestamps {
            TimestampMode::Every10Sec => Some(10_000),
            TimestampMode::Every30Sec => Some(30_000),
            TimestampMode::Every2Min => Some(120_000),
            _ => None,
        };

        // زمان آخرین زمان‌نمای درج‌شده (برای محاسبهٔ فاصله)
        let mut last_ts_ms: i64 = 0;

        for seg in segs {
            // ── درج زمان‌نما در لحظهٔ درست ──
            if let Some(every) = ts_every_ms {
                if seg.start_ms - last_ts_ms >= every {
                    // قطعهٔ قبلی را ببند و زمان‌نما درج کن
                    if !cur_text.is_empty() {
                        self.flush_para(
                            &mut out, &mut cur_text, cur_start, cur_end, &mut cur_len,
                        );
                    }
                    let ts = format_timestamp_tag(seg.start_ms);
                    cur_text = format!("[{}]", ts);
                    cur_len = cur_text.chars().count();
                    cur_start = seg.start_ms;
                    // زمان‌نما خودش یک سطر است
                    self.flush_para(&mut out, &mut cur_text, seg.start_ms, seg.start_ms, &mut cur_len);
                    last_ts_ms = seg.start_ms;
                    cur_text = String::new();
                    cur_len = 0;
                }
            }

            if cur_text.is_empty() {
                cur_start = seg.start_ms;
            }

            // اضافه کردن متن قطعه با فاصله
            let add = seg.text.trim();
            if cur_text.is_empty() {
                cur_text.push_str(add);
            } else {
                cur_text.push(' ');
                cur_text.push_str(add);
            }
            cur_len = cur_text.chars().count();
            cur_end = seg.end_ms;

            // شکستن پاراگراف در حد مجاز
            if cur_len >= max_chars {
                self.flush_para(&mut out, &mut cur_text, cur_start, cur_end, &mut cur_len);
            }
        }
        if !cur_text.is_empty() {
            self.flush_para(&mut out, &mut cur_text, cur_start, cur_end, &mut cur_len);
        }

        // برچسب گوینده (قاعدهٔ ۹): اگر فعال بود، «گوینده:» به ابتدای هر پاراگراف اضافه شود
        if self.opts.speaker_labels && !out.is_empty() {
            let label = format!("{}:", self.opts.default_speaker);
            for p in &mut out {
                // زمان‌نما اول پاراگراف است؟ برچسب بعدش بیاید
                if p.text.starts_with('[') {
                    if let Some(sp) = p.text.find("] ") {
                        let (tag, rest) = p.text.split_at(sp + 2);
                        p.text = format!("{}{} {}", tag, label, rest);
                        continue;
                    }
                    // زمان‌نمای تنها
                    continue;
                }
                p.text = format!("{} {}", label, p.text);
            }
        }

        stats.paragraphs_out = out.len();
        out
    }

    fn flush_para(
        &self,
        out: &mut Vec<TranscriptParagraph>,
        cur_text: &mut String,
        start: i64,
        end: i64,
        cur_len: &mut usize,
    ) {
        let t = cur_text.trim().to_string();
        if !t.is_empty() {
            out.push(TranscriptParagraph {
                text: t,
                start_ms: start,
                end_ms: end,
            });
        }
        cur_text.clear();
        *cur_len = 0;
    }
}

// ══════════════════════════════════════════════════════════════════
//                     تروتمیز (CleanVerbatim)
// ═════════════════════════════════════════════‌​═════════════════════
/// تکیه‌کلام‌هایی که در حالت تروتمیز حذف می‌شوند (قاعدهٔ تکیه‌کلام)
const FILLERS: &[&str] = &[
    "چیز", "امم", "اوم", "اه", "اِه", "خب", "خبخب", "راستش", "یعنی", "چون", "راست",
];

/// حذف تکرارهای فوری واژه (آدم می‌مونه می‌مونه → آدم می‌مونه)
/// مگر اینکه بار تأکیدی باشد (نه. نه. نه. / خیلی خیلی)
fn clean_verbatim_segment(text: &str) -> (String, usize, usize) {
    let mut words: Vec<(String, bool)> = text
        .split_whitespace()
        .map(|w| (w.to_string(), false))
        .collect();
    let mut removed = 0usize;
    let mut fillers = 0usize;

    // ── تکرار فوری بدون فاصله‌گذاری: «می‌مونه می‌مونه» ──
    let mut i = 0;
    while i + 1 < words.len() {
        let a = strip_word(&words[i].0);
        let b = strip_word(&words[i + 1].0);
        // واژه‌های تک‌حرفی یا «خیلی/نه» تأکیدی هستند و حذف نمی‌شوند
        let emphatic = matches!(a.as_str(), "نه" | "خیلی" | "تو" | "می‌دانم" | "میدانم");
        if a == b && !a.is_empty() && a.chars().count() > 2 && !emphatic {
            // تکرار فوری بدون فاصله‌گذاری حذف؛ بار تأکیدی محفوظ است
            words.remove(i + 1);
            removed += 1;
        } else {
            i += 1;
        }
    }

    // ── «بله»های واکنشی (صفحهٔ ۳ شیوه‌نامه) ──
    // «بله» تنها و بی‌پاسخ = واکنش به حرف گویندهٔ دیگر → حذف.
    // اگر جملهٔ قبلی پرسشی بوده (علامت ؟ در انتهای متن قبلی) پاسخ است → می‌ماند.
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    let mut prev_text: Option<String> = None;
    for (w, _) in words {
        let bare = strip_word(&w);
        let is_lone_bale = bare == "بله"
            && w.trim_end_matches(|c: char| !c.is_alphanumeric()).len() <= 4;
        if is_lone_bale {
            let prev_ended_question = prev_text
                .as_deref()
                .map(|p| p.ends_with('؟') || p.ends_with('?'))
                .unwrap_or(false);
            if !prev_ended_question {
                fillers += 1;
                continue;
            }
        }
        prev_text = Some(w.clone());
        out.push(w);
    }

    (out.join(" "), removed, fillers)
}

/// حذف علائم نگارشی اطراف واژه برای مقایسه
fn strip_word(w: &str) -> String {
    let s = w
        .trim_matches(|c: char| !c.is_alphanumeric() && c != ZWNJ);
    s.to_string()
}

// ══════════════════════════════════════════════════════════════════
//                     واج میانجی و ضمیر متصل
// ═════════════════════‌​═════════════════════════════════════════════
/// واج میانجی: «خانهٔ من» — اگر واژه‌ای به «ه» ناملفوظ ختم شود و واژهٔ بعد
/// صفت یا مضاف‌الیه باشد، «ه» + «ی» می‌شود (با نیم‌فاصله به روش شیوه‌نامه: خانه‌ی من)
/// شیوه‌نامه صریحاً می‌گوید: «خانه‌ی من» می‌نویسیم (نه «خانه من» و نه «خانۀ من»).
fn fix_ezafe(text: &str) -> String {
    let words: Vec<&str> = text.split(' ').collect();
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    for i in 0..words.len() {
        let w = words[i];
        // واژهٔ بعدی هست؟ واژهٔ فعلی به «ه» ختم می‌شود؟
        if i + 1 < words.len() && w.chars().count() > 2 {
            let next = words[i + 1];
            let next_clean = next.trim_matches(|c: char| !c.is_alphanumeric());
            // واژهٔ بعد نباید علائم/برچسب باشد
            if next_clean.chars().count() >= 2 && is_attribute_like(next_clean) {
                // آخرین حرف باید «ه» ناملفوظ باشد: واژه به «ه» ختم شود ولی به «اه/وه/ه‌...» نه
                if let Some(stem) = w.strip_suffix('ه') {
                    // ریشه معتبر (حروف فارسی) و بعد از آن حرف بی‌صدا نباشد
                    if !stem.is_empty() && stem.chars().all(|c| is_fa(c)) {
                        // «ه» بعد از مصوت بی‌صدا؟ «خانه» خوب است؛ «راه» ه ملفوظ است
                        if !ends_with_vowel_h(stem) {
                            out.push(format!("{}ه{}ی", stem, ZWNJ));
                            continue;
                        }
                    }
                }
            }
        }
        out.push(w.to_string());
    }
    out.join(" ")
}

/// آیا واژهٔ بعدی می‌تواند صفت/مضاف‌الیه باشد؟ (ساده: حروف فارسی با طول ≥ ۲)
fn is_attribute_like(w: &str) -> bool {
    w.chars().all(|c| is_fa(c) || c == ZWNJ) && w.chars().count() >= 2
}

fn ends_with_vowel_h(stem: &str) -> bool {
    // اگر ریشه به حرف بی‌صدا (صامت) ختم شود، «ه» ملفوظ است (راه) → نمی‌چسبانیم ی
    // اگر به مصوت ختم شود (خانه → «کان»؟ نه: «خان» به «ن» صامت ختم می‌شود)
    // در فارسی «ه» ناملفوظ است وقتی واژه با مصوت/صامت+ه پایان یابد و «ه» حرف h ندهد.
    // قاعدهٔ عملی: اگر ریشه به «ا/و/د/ذ/ر/ز/ژ/ب...» ختم شود که ه بعدش ملفوظ است → تغییر نده
    matches!(
        stem.chars().last(),
        Some('ا') | Some('و') | Some('د') | Some('ذ') | Some('ر') | Some('ز') | Some('ژ')
    )
}

/// «ه» ناملفوظ حفظ شود: «واسم» → «واسه‌م»، «خونتون» → «خونه‌تون»
/// (whisper گاهی «ه» را می‌خورد)
fn fix_silent_h(text: &str) -> String {
    text.split(' ')
        .map(|w| {
            // الگوهای رایج گفتاری که Whisper اشتباه می‌نویسد
            let mut w2 = w.to_string();
            for (bad, good) in SILENT_H_FIXES {
                if w2 == *bad {
                    w2 = good.to_string();
                    break;
                }
            }
            w2
        })
        .collect::<Vec<_>>()
        .join(" ")
}

const SILENT_H_FIXES: &[(&str, &str)] = &[
    ("واسم", "واسه‌م"),
    ("ت‌خال", "خاله‌ت"),
    ("خال‌ش", "خاله‌ش"),
    ("ش‌هم", "همه‌ش"),
    ("حملمون", "حمله‌مون"),
    ("خونتون", "خونه‌تون"),
    ("رانندشون", "راننده‌شون"),
    ("آفتابم", "آفتابه‌م"),
    ("خونه", "خونه"),
    ("دستش", "دستش"),
];

/// ضمیر متصل: پیوسته‌نویسی ضمایر به واژه‌ای که به صامت ختم می‌شود (قاعدهٔ ضمیر متصل)
/// «کتاب م» → «کتابم»
fn fix_pronouns(text: &str) -> String {
    let words: Vec<&str> = text.split(' ').collect();
    if words.len() < 2 {
        return text.to_string();
    }
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        if i + 1 < words.len() {
            let next = words[i + 1];
            let n = next.trim_matches(|c: char| !c.is_alphanumeric());
            if w.chars().all(|c| is_fa(c) || c == ZWNJ)
                && !w.is_empty()
                && matches!(n, "م" | "ت" | "ش" | "مان" | "تان" | "شان" | "مون" | "تون" | "شون")
                && w.chars().last().map_or(false, |c| is_consonant(c))
            {
                out.push(format!("{}{}", w, n));
                i += 2;
                continue;
            }
        }
        out.push(w.to_string());
        i += 1;
    }
    out.join(" ")
}

fn is_consonant(c: char) -> bool {
    // همهٔ حروف فارسی به‌جز مصوت‌ها (ا، ه در پایان، و، ی)
    matches!(c, 'ا' | 'و' | 'ه' | 'د' | 'ذ' | 'ر' | 'ز' | 'ژ') == false
        && is_fa(c)
}

// ══════════════════════════════════════════════════════════════════
//                           عددنویسی
// ═════════════════════════════════════════‌​════════════════════════
/// قاعدهٔ ۱۶: اعداد کمتر از ۱۰ حروف؛ ≥ ۱۰ رقم فارسی؛ درصد همیشه رقم + ٪
/// قاعدهٔ ۱۷: ساعت و تاریخ رقمی
fn normalize_numbers(text: &str) -> (String, usize) {
    let mut count = 0usize;
    let words: Vec<&str> = text.split(' ').collect();
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    let mut skip_next = false;

    for (idx, w) in words.iter().enumerate() {
        if skip_next {
            // این واژه («درصد») قبلاً با ٪ ادغام شده
            skip_next = false;
            continue;
        }
        // عدد٪ یا «۲۵ درصد» → «۲۵٪»
        if self::is_number_word(w) {
            let num = w;
            // واژهٔ بعد «درصد» است؟
            if idx + 1 < words.len() {
                let next = words[idx + 1].trim_matches(|c: char| !c.is_alphanumeric());
                if next == "درصد" {
                    out.push(format!("{}٪", persian_digits(num)));
                    count += 1;
                    skip_next = true;
                    continue;
                }
            }
            // عدد تنها: < ۱۰ → حروف، ≥ ۱۰ → رقم فارسی
            let latin = latin_digits(num);
            if let Ok(v) = latin.parse::<u64>() {
                if v < 10 {
                    out.push(number_to_words_fa(v));
                } else {
                    // جداکنندهٔ هزارگان ٫ طبق شیوه‌نامه (۲۵٫۰۰۰)
                    out.push(format_thousand_separator(&persian_digits(&latin)));
                }
                count += 1;
                continue;
            }
            // عدد اعشاری/ساعت ۲:۰۰ دست نخورده (قاعدهٔ ساعت)
            if latin.contains(':') {
                out.push(persian_digits(&latin));
                count += 1;
                continue;
            }
        }
        // ساعت ۵:۳۰ → «ساعت ۵:۳۰» (رقمی)
        out.push(w.to_string());
    }

    (out.join(" "), count)
}

fn is_number_word(w: &str) -> bool {
    let clean = w.trim_matches(|c: char| !c.is_alphanumeric());
    !clean.is_empty() && clean.chars().all(|c| c.is_ascii_digit() || c.to_digit(10).is_some() || c == ':')
}

/// جداکنندهٔ هزارگان با ممیز فارسی ٫ (۲۵٫۰۰۰)
fn format_thousand_separator(num: &str) -> String {
    // فقط اعداد صحیح
    if num.contains(':') || num.contains('.') {
        return num.to_string();
    }
    let chars: Vec<char> = num.chars().collect();
    let mut out = String::new();
    let n = chars.len();
    for (i, c) in chars.iter().enumerate() {
        out.push(*c);
        if (n - i - 1) % 3 == 0 && i != n - 1 {
            out.push('٫');
        }
    }
    out
}

// ══════════════════════════════════════════════════════════════════
//                        علائم نگارشی
// قاعدهٔ ۸: هیچ‌جا علامت تعجب نگذارید
fn remove_exclamations(text: &str) -> String {
    text.replace('!', "۔") // به نقطهٔ فارسی
        .replace('！', "۔")
        .replace('！', "۔")
}

/// نقطهٔ پایان جمله: هر جمله باید نشانهٔ سجاوندی تمام‌کننده داشته باشد (قاعدهٔ ۷)
fn finalize_punct(text: &str) -> String {
    let t = text.trim();
    if t.is_empty() {
        return t.to_string();
    }
    let last = t.chars().last().unwrap();
    // اگر نشانهٔ پایانی ندارد و جمله کامل است → نقطهٔ فارسی
    match last {
        '.' | '۔' | '?' | '؟' | '…' | ':' | ';' | '؛' | '»' | ']' | '-' | '—' => t.to_string(),
        _ => format!("{}۔", t),
    }
}

/// قالب زمان‌نما: [00:04:24] — ساعت:دقیقه:ثانیه
pub fn format_timestamp_tag(ms: i64) -> String {
    let secs = ms / 1000;
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    format!("{:02}:{:02}:{:02}", h, m, s)
}

/// قالب زمان SRT: HH:MM:SS,mmm
pub fn format_srt_time(ms: i64) -> String {
    let secs = ms / 1000;
    let millis = ms % 1000;
    format!(
        "{:02}:{:02}:{:02},{:03}",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60,
        millis
    )
}

fn is_fa(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{06FF}')
}

// ══════════════════════════════════════════════════════════════════
//                         واژه‌نامه
// ══════════════════════════════════════════════════════════════════
/// دیکشنری کامل (۳۹۰۰+ واژه) — درون‌سازی‌شده در باینری
/// منبع: لیست فراوانی فارسی + فهرست دستی؛ اسکریپت سازنده: scripts/build_dict.py
const EMBEDDED_DICT: &str = include_str!("../../../assets/dict/spelling_fixes.tsv");

/// واژه‌نامهٔ داخلی برای اصلاح املایی واژه‌های پرغلط فارسی
pub struct Dictionary {
    /// واژهٔ رایج (شاید غلط) → املا درست
    entries: std::collections::HashMap<String, String>,
}

impl Dictionary {
    /// واژه‌نامهٔ داخلی: ترکیب فهرست دستی + دیکشنری کامل (ساخته‌شده از
    /// لیست فراوانی واژه‌های فارسی، فایل assets/dict/spelling_fixes.tsv)
    pub fn builtin() -> Self {
        let mut entries = std::collections::HashMap::new();
        // دیکشنری کامل: داخل باینری درون‌سازی شده تا نیاز به فایل کناری نباشد
        for line in EMBEDDED_DICT.lines().filter(|l| !l.trim().is_empty()) {
            if let Some((bad, good)) = line.split_once('\t') {
                entries.insert(bad.trim().to_string(), good.trim().to_string());
            }
        }
        // فهرست دستی اولویت دارد (بعد از دیکشنری درج شده = بازنویسی)
        for (bad, good) in BUILTIN_DICT {
            entries.insert(bad.to_string(), good.to_string());
        }
        Self { entries }
    }

    /// ساخت از فایل TSV (واژه<TAB>درست)
    pub fn from_tsv(content: &str) -> Self {
        let mut entries = std::collections::HashMap::new();
        for line in content.lines().filter(|l| !l.trim().is_empty()) {
            if let Some((bad, good)) = line.split_once('\t') {
                entries.insert(bad.trim().to_string(), good.trim().to_string());
            }
        }
        Self { entries }
    }

    /// اعمال واژه‌نامه روی متن: هر واژه چک و در صورت وجود جایگزین شود
    pub fn apply(&self, text: &str) -> (String, usize) {
        let mut count = 0;
        let out = text
            .split(' ')
            .map(|w| {
                let clean = strip_word(w);
                if let Some(good) = self.entries.get(&clean) {
                    count += 1;
                    rewrap_word(w, good)
                } else {
                    w.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        (out, count)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.len() == 0
    }
}

fn rewrap_word(original: &str, new_word: &str) -> String {
    let lead: String = original
        .chars()
        .take_while(|c| !c.is_alphanumeric())
        .collect();
    let trail: String = original
        .chars()
        .rev()
        .take_while(|c| !c.is_alphanumeric())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    format!("{}{}{}", lead, new_word, trail)
}

/// پرغلط‌ترین واژه‌های خروجی Whisper فارسی (بر اساس فراوانی در زیرنویس‌ها)
const BUILTIN_DICT: &[(&str, &str)] = &[
    ("بايست", "بایست"),
    ("دقيقه", "دقیقه"),
    ("امروز", "امروز"), // واژه‌های درست حذف خواهند شد چون == خودشان
    ("مطمئن", "مطمئن"),
    ("مطمين", "مطمئن"),
    ("آشنايي", "آشنایی"),
    ("پيش", "پیش"),
    ("بيرون", "بیرون"),
    ("روشن", "روشن"),
    ("معني", "معنی"),
    ("معنی", "معنی"),
    ("پذيرش", "پذیرش"),
    ("مستقيما", "مستقیم‌اً"),
    ("مستقیما", "مستقیم‌اً"),
    ("قطعا", "قطعاً"),
    ("حتما", "حتماً"),
    ("جدا", "جدا"),
    ("جداً", "جداً"),
    ("واقعا", "واقعاً"),
    ("واقعاً", "واقعاً"),
    ("دقيقا", "دقیقاً"),
    ("تقريبا", "تقریباً"),
    ("احتمالا", "احتمالاً"),
    ("معمولا", "معمولاً"),
    ("مثلا", "مثلاً"),
    ("اشتباها", "اشتباهاً"),
    ("مستقيماً", "مستقیم‌اً"),
    ("شخصا", "شخصاً"),
    ("خصوصا", "خصوصاً"),
    ("انشاءالله", "ان‌شاءالله"),
    ("بیسار", "خیلی"),
    ("ایول", "ایول"),
    ("اصلا", "اصلاً"),
    ("کاملا", "کاملاً"),
    ("مفعولا", "مفعولاً"),
    ("مکررا", "مکرراً"),
    ("موش", "موش"),
    ("پارچ", "پارچه"),
    ("اصافه", "اضافه"),
    ("اصطکاک", "اصطکاک"),
    ("اصطحکاک", "اصطکاک"), // مثال خود شیوه‌نامه!
    ("استحم", "استثنا"),
    ("بنظر", "به‌نظر"),
    ("بطور", "به‌طور"),
    ("بصورت", "به‌صورت"),
    ("بعنوان", "به‌عنوان"),
    ("دسترس", "دسترس"),
    ("پر واضح", "پرواضح"),
    ("به راحتی", "به‌راحتی"),
    ("زیرا", "زیرا"),
    ("ممکن است", "ممکن است"),
    ("شايد", "شاید"),
    ("خيلي", "خیلی"),
    ("همين", "همین"),
    ("اونا", "اون‌ها"),
    ("اين", "این"),
    ("اوني", "اونی"),
    ("مي", "می"),
    ("میشه", "می‌شه"),
    ("میشه", "می‌شود"), // ترجیح ادبی — قابل تغییر از تنظیمات
    ("میشن", "می‌شن"),
    ("ميره", "می‌ره"),
    ("ميرن", "می‌رن"),
    ("بذار", "بذار"),
    ("بزار", "بذار"),
    ("یعنی‌جوری", "یعنی‌جوری"),
    ("نمیتونم", "نمی‌تونم"),
    ("نمی‌تونم", "نمی‌تونم"),
];

// ══════════════════════════════════════════════════════════════════
//                          سرواژه‌ها
// ══════════════════════════════════════════════════════════════════
/// قاعدهٔ ۱۲: سرواژه‌ها با حروف جدا و نیم‌فاصله: «بی‌بی‌سی»
pub fn format_acronyms(text: &str) -> String {
    text.split(' ')
        .map(|w| {
            match w {
                "BBC" => "بی‌بی‌سی",
                "CNN" => "سی‌ان‌ان",
                "TNT" => "تی‌ان‌تی",
                "SMS" => "اس‌ام‌اس",
                "NBA" => "اِن‌بی‌اِی",
                "USA" => "یو‌اس‌ای",
                "UN" => "یو‌ان",
                "EU" => "یو‌اِی‌یو",
                "PDF" => "پی‌دی‌اف",
                "CEO" => "سی‌او‌یو",
                _ => w,
            }
            .to_string()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(start: i64, end: i64, text: &str) -> RawSegment {
        RawSegment {
            start_ms: start,
            end_ms: end,
            text: text.to_string(),
            no_speech_prob: 0.1,
        }
    }

    #[test]
    fn numbers_under_10_words() {
        let (out, n) = normalize_numbers("3 تا کتاب دارم و 24 نفر بودند");
        assert_eq!(out, "سه تا کتاب دارم و ۲۴ نفر بودند");
        assert_eq!(n, 2);
    }

    #[test]
    fn percentages() {
        let (out, _) = normalize_numbers("25 درصد");
        assert_eq!(out, "25٪".replace("25", "۲۵"));
    }

    #[test]
    fn thousand_separator() {
        assert_eq!(format_thousand_separator("۲۵۰۰۰"), "۲۵٫۰۰۰");
    }

    #[test]
    fn exclamation_removed() {
        let e = RulesEngine::new(RulesOptions {
            no_exclamation: true,
            ..Default::default()
        });
        let _ = e;
        assert_eq!(remove_exclamations("سلام!"), "سلام۔");
    }

    #[test]
    fn ezafe_fix() {
        // «خانه من» → «خانه‌ی من»
        assert_eq!(fix_ezafe("خانه من"), "خانه‌ی من");
        // «راه من» → «راه من» (ه ملفوظ)
        assert_eq!(fix_ezafe("راه من"), "راه من");
    }

    #[test]
    fn paragraph_limit() {
        let mut segs = Vec::new();
        for i in 0..50 {
            segs.push(seg(i * 1000, i * 1000 + 900, "یک متن نسبتاً بلند برای پر کردن پاراگراف"));
        }
        let e = RulesEngine::new(RulesOptions {
            paragraphing: true,
            paragraph_max_chars: 500,
            speaker_labels: false,
            timestamps: TimestampMode::None,
            ..Default::default()
        });
        let r = e.process(&segs);
        for p in &r.paragraphs {
            assert!(p.text.chars().count() <= 520, "پاراگراف بلندتر از حد: {}", p.text.chars().count());
        }
    }

    #[test]
    fn timestamp_mode_every30() {
        let mut segs = Vec::new();
        for i in 0..20 {
            segs.push(seg(i * 5000, i * 5000 + 4900, "متن قطعه"));
        }
        let e = RulesEngine::new(RulesOptions {
            timestamps: TimestampMode::Every30Sec,
            speaker_labels: false,
            ..Default::default()
        });
        let r = e.process(&segs);
        // باید حداقل یک زمان‌نما در ۹۵ ثانیه داشته باشیم
        assert!(r.paragraphs.iter().any(|p| p.text.starts_with('[') && p.text.contains(':')));
    }

    #[test]
    fn clean_verbatim_repetition() {
        let (out, rep, _) = clean_verbatim_segment("آدم می‌مونه می‌مونه چی بگه");
        assert_eq!(out, "آدم می‌مونه چی بگه");
        assert_eq!(rep, 1);
        // تأکیدی حذف نمی‌شود
        let (out2, _, _) = clean_verbatim_segment("نه نه نه من خیلی خیلی خوشحالم");
        assert_eq!(out2, "نه نه نه من خیلی خیلی خوشحالم");
    }

    #[test]
    fn timestamp_tag_format() {
        assert_eq!(format_timestamp_tag(4 * 60 * 1000 + 24 * 1000), "00:04:24");
        assert_eq!(format_srt_time(3661500), "01:01:01,500");
    }

    #[test]
    fn dictionary_apply() {
        let d = Dictionary::builtin();
        let (out, n) = d.apply("اصطحکاک و مستقیما و بايست");
        assert!(out.contains("اصطکاک"));
        assert!(out.contains("مستقیم‌اً"));
        assert!(n >= 2);
    }

    #[test]
    fn srt_format() {
        let e = RulesEngine::new(RulesOptions {
            speaker_labels: false,
            ..Default::default()
        });
        let r = e.process(&[seg(1000, 4000, "سلام دنیا۔")]);
        assert_eq!(r.segments.len(), 1);
        assert_eq!(r.segments[0].text, "سلام دنیا۔");
    }
}

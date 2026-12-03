//! دانلودر قدرتمند مدل‌ها: چندکانکشن موازی + ریزوم + پاز + تلاش مجدد
//!
//! استراتژی:
//!   - فایل به N بخش تقسیم و هر بخش با Range request جداگانه دانلود می‌شود
//!     (سرعت چند برابر روی لینک‌های کند به ازای هر کانکشن)
//!   - پیشرفت هر بخش در یک فایل .state (JSON) ذخیره می‌شود → ریزوم دقیق
//!   - پاز: پرچم AtomicBool که حلقهٔ دانلود چک می‌کند
//!   - تلاش مجدد: هر بخش تا ۵ بار با backoff تلاش می‌شود
//!   - در پایان، بخش‌ها به هم چسبانده و به نام نهایی منتقل می‌شوند

use crate::Result;
use farsiscribe_core::error::Error;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

/// تعداد کانکشن موازی پیش‌فرض
pub const DEFAULT_CONNECTIONS: u32 = 4;
/// حداکثر تلاش مجدد هر بخش
const MAX_RETRIES: u32 = 5;

/// وضعیت دانلود (برای ریزوم)
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DownloadState {
    /// URL فایل
    pub url: String,
    /// حجم کل (بایت) — ۰ یعنی نامشخص
    pub total: u64,
    /// تعداد بخش‌ها
    pub parts: u32,
    /// بایت‌های کامل‌شدهٔ هر بخش (اندیس → بایت)
    pub done: HashMap<u32, u64>,
}

/// کنترل‌کنندهٔ دانلود (پاز/لغو)
pub struct DownloadControl {
    /// پاز = true
    pub paused: Arc<AtomicBool>,
    /// لغو = true
    pub cancelled: Arc<AtomicBool>,
    /// بایت‌های دانلودشده (جهانی)
    pub downloaded: Arc<AtomicU64>,
}

impl DownloadControl {
    pub fn new() -> Self {
        Self {
            paused: Arc::new(AtomicBool::new(false)),
            cancelled: Arc::new(AtomicBool::new(false)),
            downloaded: Arc::new(AtomicU64::new(0)),
        }
    }
}

impl Default for DownloadControl {
    fn default() -> Self {
        Self::new()
    }
}

/// دانلودهای فعال (model_id → control)
pub struct Downloads {
    pub inner: parking_lot::Mutex<HashMap<String, Arc<DownloadControl>>>,
}

impl Downloads {
    pub fn new() -> Self {
        Self {
            inner: parking_lot::Mutex::new(HashMap::new()),
        }
    }
    pub fn get_or_insert(&self, id: &str) -> Arc<DownloadControl> {
        let mut m = self.inner.lock();
        m.entry(id.to_string()).or_insert_with(|| Arc::new(DownloadControl::new())).clone()
    }
    pub fn remove(&self, id: &str) {
        self.inner.lock().remove(id);
    }
    pub fn is_paused(&self, id: &str) -> bool {
        self.inner.lock().get(id).map(|c| c.paused.load(Ordering::Relaxed)).unwrap_or(false)
    }
}

impl Default for Downloads {
    fn default() -> Self {
        Self::new()
    }
}

/// مسیر فایل state برای ریزوم
fn state_path(tmp: &Path) -> PathBuf {
    PathBuf::from(format!("{}.state", tmp.display()))
}

/// تشخیص پشتیبانی سرور از Range (Accept-Ranges: bytes + کد 206)
fn probe_range_support(client: &reqwest::blocking::Client, url: &str) -> Result<(bool, u64)> {
    let resp = client
        .get(url)
        .header("Range", "bytes=0-0")
        .header("User-Agent", "FarsiScribe/0.1")
        .send()
        .map_err(|e| Error::Network(format!("اتصال به سرور برقرار نشد: {}", e)))?;
    if !resp.status().is_success() {
        return Err(Error::Network(format!(
            "سرور خطا داد: {} — لطفاً اینترنت خود را بررسی کنید",
            resp.status().as_u16()
        )));
    }
    let total = resp
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split('/').nth(1))
        .and_then(|v| v.parse::<u64>().ok())
        .or_else(|| resp.content_length())
        .unwrap_or(0);
    let accepts = resp
        .headers()
        .get("accept-ranges")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.to_ascii_lowercase().contains("bytes"))
        .unwrap_or(false)
        || resp.status().as_u16() == 206;
    Ok((accepts, total))
}

/// رویداد پیشرفت برای UI
pub enum DlEvent {
    Progress { downloaded: u64, total: u64 },
    Done,
}

/// دانلود فایل با چندکانکشن + ریزوم + پاز + تلاش مجدد
///
/// `tx` هر ۳۰۰ میلی‌ثانیه پیشرفت را می‌گیرد (فراخواننده حلقهٔ رویداد دارد).
pub fn download_file(
    url: &str,
    dest: &Path,
    expected_bytes: u64,
    connections: u32,
    control: &DownloadControl,
    tx: &std::sync::mpsc::Sender<DlEvent>,
) -> Result<()> {
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .connect_timeout(std::time::Duration::from_secs(30))
        .pool_max_idle_per_host((connections + 2) as usize)
        .build()
        .map_err(|e| Error::Network(e.to_string()))?;

    // ۱) تشخیص Range و حجم
    let (range_ok, mut total) = probe_range_support(&client, url)?;
    if total == 0 {
        total = expected_bytes;
    }
    if total == 0 {
        return Err(Error::Network("حجم فایل از سرور قابل تشخیص نبود".into()));
    }

    let tmp = dest.with_extension("part");
    let sp = state_path(&tmp);

    // ۲) بارگذاری یا ساخت state
    let mut state: DownloadState = if sp.exists() {
        fs::read_to_string(&sp)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .filter(|s: &DownloadState| s.url == url)
            .unwrap_or_default()
    } else {
        DownloadState::default()
    };
    state.url = url.to_string();
    state.total = total;

    let use_parts = range_ok && connections > 1;
    let parts: u32 = if use_parts { connections } else { 1 };
    state.parts = parts;

    // فایل part همیشه به اندازهٔ کل preallocate می‌شود (نوشتن در آفست)
    {
        let mut f = fs::OpenOptions::new().create(true).write(true).open(&tmp)?;
        let cur_len = f.metadata()?.len();
        if cur_len < total {
            f.set_len(total)?;
        }
    }

    // ۳) محدودهٔ هر بخش
    let part_size = total / parts as u64;
    let part_ranges: Vec<(u64, u64)> = (0..parts)
        .map(|i| {
            let start = i as u64 * part_size;
            let end = if i == parts - 1 { total - 1 } else { start + part_size - 1 };
            (start, end)
        })
        .collect();

    // بایت‌های از قبل کامل‌شده
    let already: u64 = part_ranges
        .iter()
        .enumerate()
        .map(|(i, (s, e))| {
            let need = e - s + 1;
            let d = state.done.get(&(i as u32)).copied().unwrap_or(0).min(need);
            d
        })
        .sum();
    control.downloaded.store(already, Ordering::Relaxed);

    // ۴) دانلود بخش‌ها در نخ‌های موازی
    let state_lock = Arc::new(parking_lot::Mutex::new(state));
    let mut handles = Vec::new();
    for (i, (start, end)) in part_ranges.iter().enumerate() {
        let i = i as u32;
        let need = end - start + 1;
        let done = state_lock.lock().done.get(&i).copied().unwrap_or(0).min(need);
        if done >= need {
            continue; // بخش قبلاً کامل است
        }
        let client = client.clone();
        let url = url.to_string();
        let tmp = tmp.clone();
        let state_lock = state_lock.clone();
        let control_paused = control.paused.clone();
        let control_cancel = control.cancelled.clone();
        let counter = control.downloaded.clone();
        let tx = tx.clone();
        handles.push(std::thread::spawn(move || -> Result<()> {
            let mut attempt: u32 = 0;
            loop {
                if control_cancel.load(Ordering::Relaxed) {
                    return Err(Error::InvalidInput("دانلود لغو شد".into()));
                }
                // پاز: منتظر بمان
                while control_paused.load(Ordering::Relaxed) && !control_cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(300));
                }
                if control_cancel.load(Ordering::Relaxed) {
                    return Err(Error::InvalidInput("دانلود لغو شد".into()));
                }

                let done_now = state_lock.lock().done.get(&i).copied().unwrap_or(0);
                let offset = start + done_now;
                let remaining = end + 1 - offset;
                attempt += 1;

                let req = client
                    .get(&url)
                    .header("Range", format!("bytes={}-{}", offset, end))
                    .header("User-Agent", "FarsiScribe/0.1");
                match req.send() {
                    Ok(resp) if resp.status().is_success() || resp.status().as_u16() == 206 => {
                        let mut f = fs::OpenOptions::new().write(true).open(&tmp)?;
                        f.seek(std::io::SeekFrom::Start(offset))?;
                        let mut reader = resp;
                        let mut buf = vec![0u8; 256 * 1024];
                        let mut written = done_now;
                        loop {
                            if control_cancel.load(Ordering::Relaxed) {
                                return Err(Error::InvalidInput("دانلود لغو شد".into()));
                            }
                            let n = match reader.read(&mut buf) {
                                Ok(n) => n,
                                Err(e) => {
                                    // خطای خواندن → ذخیرهٔ پیشرفت و تلاش مجدد
                                    let mut st = state_lock.lock();
                                    st.done.insert(i, written);
                                    let _ = fs::write(&state_path(&tmp), serde_json::to_vec(&*st).unwrap_or_default());
                                    if attempt >= MAX_RETRIES {
                                        return Err(Error::Network(format!("خواندن پاسخ: {}", e)));
                                    }
                                    std::thread::sleep(std::time::Duration::from_millis(800u64 * attempt as u64));
                                    break;
                                }
                            };
                            if n == 0 {
                                // پایان بخش
                                if written >= end - start + 1 {
                                    let mut st = state_lock.lock();
                                    st.done.insert(i, written);
                                    let _ = fs::write(&state_path(&tmp), serde_json::to_vec(&*st).unwrap_or_default());
                                    return Ok(());
                                }
                                // اتصال زودتر بسته شد → تلاش مجدد از جای فعلی
                                let mut st = state_lock.lock();
                                st.done.insert(i, written);
                                let _ = fs::write(&state_path(&tmp), serde_json::to_vec(&*st).unwrap_or_default());
                                if attempt >= MAX_RETRIES {
                                    return Err(Error::Network("اتصال پیش از اتمام فایل بسته شد".into()));
                                }
                                std::thread::sleep(std::time::Duration::from_millis(800u64 * attempt as u64));
                                break;
                            }
                            f.write_all(&buf[..n])?;
                            written += n as u64;
                            counter.fetch_add(n as u64, Ordering::Relaxed);
                            let mut st = state_lock.lock();
                            st.done.insert(i, written);
                            drop(st);
                            // state هر ۲ مگابایت روی دیسک ذخیره می‌شود
                            if written % (2 * 1024 * 1024) < (n as u64) {
                                let st = state_lock.lock();
                                let _ = fs::write(&state_path(&tmp), serde_json::to_vec(&*st).unwrap_or_default());
                            }
                        }
                    }
                    Ok(resp) => {
                        if attempt >= MAX_RETRIES {
                            return Err(Error::Network(format!(
                                "سرور خطا داد: {} — لطفاً بعداً دوباره تلاش کنید",
                                resp.status().as_u16()
                            )));
                        }
                        std::thread::sleep(std::time::Duration::from_millis(800u64 * attempt as u64));
                    }
                    Err(e) => {
                        let mut st = state_lock.lock();
                        st.done.insert(i, state_lock.lock().done.get(&i).copied().unwrap_or(0));
                        drop(st);
                        if attempt >= MAX_RETRIES {
                            return Err(Error::Network(format!("اتصال شکست خورد: {}", e)));
                        }
                        std::thread::sleep(std::time::Duration::from_millis(800u64 * attempt as u64));
                    }
                }
            }
        }));
    }

    // ۵) حلقهٔ پیشرفت — منتظر پایان همهٔ بخش‌ها
    let last_err: Option<String> = loop {
        if control.cancelled.load(Ordering::Relaxed) {
            for h in &handles {
                // نخ‌ها خودشان cancellation را می‌بینند
            }
            let _ = tx.send(DlEvent::Done);
            return Err(Error::InvalidInput("دانلود لغو شد".into()));
        }
        let finished: Vec<bool> = handles.iter().map(|h| h.is_finished()).collect();
        let dl = control.downloaded.load(Ordering::Relaxed);
        let _ = tx.send(DlEvent::Progress { downloaded: dl.min(total), total });
        if finished.iter().all(|&f| f) {
            break None;
        }
        // اگر همهٔ نخ‌ها مرده بودند ولی خطایی برگرداندند (بعد از join می‌فهمیم)
        std::thread::sleep(std::time::Duration::from_millis(300));
    };

    if let Some(e) = last_err {
        return Err(Error::Network(e));
    }

    // ۶) join و بررسی خطا
    let mut first_err: Option<String> = None;
    for h in handles {
        match h.join() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                if !e.to_string().contains("لغو شد") {
                    first_err = first_err.or(Some(e.to_string()));
                }
            }
            Err(_) => first_err = first_err.or(Some("نخ دانلود خطا داد".into())),
        }
    }
    if let Some(e) = first_err {
        return Err(Error::Network(format!(
            "دانلود ناتمام ماند: {}. دوباره تلاش کنید — از همان‌جا ادامه می‌یابد.",
            e
        )));
    }

    // ۷) بررسی حجم نهایی و انتقال به نام اصلی
    let got = fs::metadata(&tmp)?.len();
    if got != total {
        return Err(Error::Network(format!(
            "حجم فایل دانلودشده ({:.1} مگابایت) با حجم اعلامی ({:.1} مگابایت) فرق دارد",
            got as f64 / 1_048_576.0,
            total as f64 / 1_048_576.0
        )));
    }
    fs::rename(&tmp, dest)?;
    fs::remove_file(&sp).ok();
    let _ = tx.send(DlEvent::Done);
    Ok(())
}

/// ایمپورت دستی: کپی فایل مدل از مسیر دلخواه به پوشهٔ مدل‌ها
pub fn import_model_file(src: &Path, dest: &Path) -> Result<u64> {
    if !src.exists() {
        return Err(Error::InvalidInput(format!("فایل یافت نشد: {}", src.display())));
    }
    let size = fs::metadata(src)?.len();
    if size < 1_000_000 {
        return Err(Error::InvalidInput(
            "این فایل معتبر به نظر نمی‌رسد (کوچک‌تر از ۱ مگابایت).".into(),
        ));
    }
    // بررسی magic عددی GGML (whisper.cpp): بایت‌های ۰..۴ باید عدد little-endian معتبر باشند
    let mut f = fs::File::open(src)?;
    let mut magic = [0u8; 4];
    use std::io::Read as _;
    let _ = f.read_exact(&mut magic);
    let magic_val = u32::from_le_bytes(magic);
    // magicهای مجاز whisper.cpp: 0x67676d6c (ggml) — مدل‌های قدیمی‌تر 0x67676d66
    if magic_val != 0x67676d6c && magic_val != 0x67676d66 {
        return Err(Error::InvalidInput(
            "این فایل مدل معتبر Whisper (GGML) نیست. فایل‌های ggml-*.bin را انتخاب کنید.".into(),
        ));
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(src, dest)?;
    Ok(size)
}

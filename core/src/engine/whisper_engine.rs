//! موتور تشخیص گفتار Whisper (whisper-rs + backend Vulkan)
//!
//! این ماژول بارگذاری مدل، پیکربندی FullParams و اجرای تشخیص را انجام می‌دهد.
//! روی ویندوز با فعال بودن feature «vulkan»، شتاب GPU (NVIDIA/AMD/Intel) استفاده می‌شود.

use crate::error::{Error, Result};
use crate::rules::RawSegment;
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState,
};

/// پیکربندی اجرای موتور
#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// مسیر فایل مدل ggml
    pub model_path: String,
    /// تعداد رشته‌های CPU (در حالت GPU اثر کم دارد)
    pub threads: i32,
    /// دمای نمونه‌برداری (پایین‌تر = قطعی‌تر)
    pub temperature: f32,
    /// زبان اجباری (فارسی = "fa")
    pub language: Option<String>,
    /// استفاده از GPU (در صورت در دسترس بودن backend)
    pub use_gpu: bool,
    /// شناسهٔ GPU
    pub gpu_device: i32,
    /// beam search با اندازهٔ ۵ (دقیق‌تر از greedy)
    pub beam_size: i32,
    /// بهترین‌ِ بین چند دمای مختلف
    pub best_of: i32,
    /// حداکثر طول قطعه (توکن)
    pub max_len: i32,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            model_path: String::new(),
            threads: 4,
            temperature: 0.0,
            language: Some("fa".to_string()),
            use_gpu: true,
            gpu_device: 0,
            beam_size: 5,
            best_of: 5,
            max_len: 0,
        }
    }
}

/// موتور بارگذاری‌شدهٔ Whisper
pub struct WhisperEngine {
    pub ctx: WhisperContext,
    pub state: WhisperState,
    pub config: EngineConfig,
}

impl WhisperEngine {
    /// بارگذاری مدل از فایل
    pub fn load(config: EngineConfig) -> Result<Self> {
        if config.model_path.is_empty() {
            return Err(Error::Model("مسیر مدل خالی است".into()));
        }
        let path = std::path::Path::new(&config.model_path);
        if !path.exists() {
            return Err(Error::Model(format!(
                "فایل مدل یافت نشد: {}",
                config.model_path
            )));
        }

        // خاموشی لاگ‌های پرحرف whisper.cpp (بدون log_backend → noop)
        whisper_rs::install_logging_hooks();

        let mut ctx_params = WhisperContextParameters::new();
        // GPU فقط وقتی که با feature ساخته شده باشد استفاده می‌شود
        ctx_params.use_gpu = cfg!(any(feature = "cuda", feature = "vulkan")) && config.use_gpu;
        ctx_params.gpu_device = config.gpu_device;

        let ctx = WhisperContext::new_with_params(
            path,
            ctx_params,
        )
        .map_err(|e| Error::Model(format!("بارگذاری مدل شکست خورد: {}", e)))?;

        let state = ctx.create_state().map_err(|e| {
            Error::Model(format!("ساخت state شکست خورد: {}", e))
        })?;

        Ok(Self { ctx, state, config })
    }

    /// تشخیص گفتار روی نمونه‌های PCM 16kHz mono
    ///
    /// `data`: نمونه‌های f32 در بازهٔ [-1, 1]
    pub fn transcribe(&mut self, data: &[f32]) -> Result<Vec<RawSegment>> {
        self.transcribe_inner(data, 16_000)
    }

    /// تشخیص روی قطعهٔ زنده با فرکانس نمونه‌برداری دلخواه (ری‌سمپل می‌شود)
    pub fn transcribe_chunk(&mut self, data: &[f32], sample_rate: u32) -> Result<Vec<RawSegment>> {
        let resampled = if sample_rate != 16_000 {
            crate::audio::resample::linear_resample(data, sample_rate, 16_000)
        } else {
            data.to_vec()
        };
        self.transcribe_inner(&resampled, 16_000)
    }

    fn transcribe_inner(&mut self, data: &[f32], _sr: u32) -> Result<Vec<RawSegment>> {
        if data.is_empty() {
            return Ok(vec![]);
        }

        let mut params = FullParams::new(SamplingStrategy::BeamSearch {
            beam_size: self.config.beam_size,
            patience: -1.0,
        });

        params.set_n_threads(self.config.threads);
        params.set_language(self.config.language.as_deref());
        params.set_translate(false);
        params.set_print_progress(false);
        params.set_print_special(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        params.set_no_timestamps(false);
        // قطعات کوتاه‌تر برای زمان‌نمایی دقیق‌تر در SRT
        params.set_max_len(if self.config.max_len > 0 {
            self.config.max_len
        } else {
            0
        });
        // کاهش توهم در سکوت
        params.set_no_speech_thold(0.6);
        params.set_entropy_thold(2.4);
        params.set_logprob_thold(-1.0);
        // بدون زمینهٔ قبلی برای هر قطعهٔ زنده (جلوگیری از تکرار توهمی)
        params.set_no_context(true);
        params.set_suppress_blank(true);

        self.state
            .full(params, data)
            .map_err(|e| Error::Whisper(format!("اجرای تشخیص شکست خورد: {}", e)))?;

        let n = self.state.full_n_segments();
        let mut out = Vec::with_capacity(n.max(0) as usize);
        for i in 0..n {
            let seg = match self.state.get_segment(i) {
                Some(s) => s,
                None => continue,
            };
            let text = seg
                .to_str_lossy()
                .map(|t| t.to_string())
                .unwrap_or_default();
            let t0 = seg.start_timestamp(); // صدم‌ثانیه
            let t1 = seg.end_timestamp();
            let no_speech = seg.no_speech_probability();
            out.push(RawSegment {
                start_ms: t0 * 10,
                end_ms: t1 * 10,
                text: text.trim().to_string(),
                no_speech_prob: no_speech,
            });
        }
        Ok(out)
    }

    /// تشخیص زبان (اگر لازم شد)
    #[allow(dead_code)]
    pub fn detect_language(&mut self, data: &[f32]) -> Result<String> {
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_n_threads(self.config.threads);
        self.state
            .full(params, data)
            .map_err(|e| Error::Whisper(e.to_string()))?;
        let id = self.state.full_lang_id_from_state();
        Ok(crate::engine::lang_id_to_code(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_config_defaults() {
        let c = EngineConfig::default();
        assert_eq!(c.language.as_deref(), Some("fa"));
        assert!(c.use_gpu);
        assert_eq!(c.beam_size, 5);
    }
}

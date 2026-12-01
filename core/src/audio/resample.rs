//! ری‌سمپل خطی (کافی برای گفتار 16kHz)

/// ری‌سمپل خطی با درون‌یابی
pub fn linear_resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let out_len = (input.len() as f64 / ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src_pos = i as f64 * ratio;
        let i0 = src_pos.floor() as usize;
        let i1 = (i0 + 1).min(input.len() - 1);
        let frac = (src_pos - i0 as f64) as f32;
        out.push(input[i0] * (1.0 - frac) + input[i1] * frac);
    }
    out
}

/// نرمال‌سازی بلندی صدا به بازهٔ [-1,1] (محافظت در برابر کلیپ)
pub fn normalize(samples: &[f32]) -> Vec<f32> {
    let peak = samples.iter().fold(0.0f32, |a, &b| a.max(b.abs()));
    if peak > 1.0 {
        samples.iter().map(|&s| s / peak).collect()
    } else {
        samples.to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_length() {
        // ۱ ثانیه 48kHz → ۱۶ ثانیه 16k
        let input = vec![0.0f32; 48_000];
        let out = linear_resample(&input, 48_000, 16_000);
        assert_eq!(out.len(), 16_000);
    }

    #[test]
    fn resample_values() {
        let input = vec![0.0, 0.5, 1.0];
        let out = linear_resample(&input, 3, 6);
        assert_eq!(out.len(), 6);
        assert!((out[1] - 0.25).abs() < 1e-6);
    }

    #[test]
    fn norm() {
        let out = normalize(&[0.5, 2.0]);
        assert!(out[1] <= 1.0);
    }
}

//! ERB perceptual frequency warps, mu-law loudness mapping, and partition-of-unity cosine filterbank transforms.

use std::f64::consts::PI;
use std::fmt;
use std::sync::Arc;

use num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use crate::types::{EarFilterbank, EarGrid};

/// Converts frequency in Hz (`>= 0`) to Glasberg & Moore ERB-rate coordinates.
pub fn erb_from_hz(hz: f64) -> f64 {
    21.4 * (0.00437 * hz.max(0.0) + 1.0).log10()
}

/// Converts Glasberg & Moore ERB-rate coordinates back to frequency in Hz.
pub fn hz_from_erb(erb: f64) -> f64 {
    (10.0_f64.powf(erb.max(0.0) / 21.4) - 1.0) / 0.00437
}

/// Returns the Equivalent Rectangular Bandwidth (in Hz) at center frequency `hz`.
pub fn erb_bandwidth_hz(hz: f64) -> f64 {
    24.7 * (0.00437 * hz.max(0.0) + 1.0)
}

/// Applies signed mu-law perceptual loudness compression (`mu > 0`) mapping `[-1, 1]` to `[-1, 1]`.
pub fn loudness_map(mu: f64, x: f64) -> f64 {
    if mu <= 0.0 || x == 0.0 {
        return x;
    }
    x.signum() * (1.0 + mu * x.abs()).ln() / (1.0 + mu).ln()
}

/// Raised-cosine partition-of-unity ERB filterbank with periodic Hann STFT overlap-add synthesis.
#[derive(Clone)]
pub struct CosineEarFilterbank {
    grid: EarGrid,
    window: Vec<f64>,
    fft_forward: Arc<dyn Fft<f64>>,
    fft_inverse: Arc<dyn Fft<f64>>,
}

impl fmt::Debug for CosineEarFilterbank {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CosineEarFilterbank")
            .field("grid", &self.grid)
            .finish()
    }
}

impl CosineEarFilterbank {
    /// Builds a partition-of-unity ERB filterbank spanning `[20 Hz, Nyquist]` with `num_bands` bands.
    pub fn new(sample_rate: u32, fft_size: usize, hop_size: usize, num_bands: usize) -> Self {
        let fft_size = fft_size.max(4);
        let hop_size = hop_size.clamp(1, fft_size - 1);
        let num_bands = num_bands.max(1);
        let num_bins = fft_size / 2 + 1;

        let sr_f64 = sample_rate.max(1) as f64;
        let nyquist = sr_f64 * 0.5;
        let min_hz = 20.0_f64.min(nyquist * 0.5);
        let e_min = erb_from_hz(min_hz);
        let e_max = erb_from_hz(nyquist.max(min_hz + 1.0));

        let mut band_center_erb = Vec::with_capacity(num_bands);
        let mut band_center_hz = Vec::with_capacity(num_bands);
        let mut band_bandwidth_hz = Vec::with_capacity(num_bands);

        if num_bands == 1 {
            let center_erb = 0.5 * (e_min + e_max);
            let center_hz = hz_from_erb(center_erb);
            band_center_erb.push(center_erb);
            band_center_hz.push(center_hz);
            band_bandwidth_hz.push(erb_bandwidth_hz(center_hz));
        } else {
            let step = (e_max - e_min) / (num_bands - 1) as f64;
            for b in 0..num_bands {
                let center_erb = e_min + step * (b as f64);
                let center_hz = hz_from_erb(center_erb);
                band_center_erb.push(center_erb);
                band_center_hz.push(center_hz);
                band_bandwidth_hz.push(erb_bandwidth_hz(center_hz));
            }
        }

        let mut band_weights = vec![vec![0.0_f64; num_bins]; num_bands];
        if num_bands == 1 {
            band_weights[0].fill(1.0);
        } else {
            let d_e = (e_max - e_min) / (num_bands - 1) as f64;
            for k in 0..num_bins {
                let freq_hz = (k as f64) * sr_f64 / (fft_size as f64);
                let e_k = erb_from_hz(freq_hz);

                if e_k <= e_min || d_e <= 0.0 {
                    band_weights[0][k] = 1.0;
                    continue;
                }
                if e_k >= e_max {
                    band_weights[num_bands - 1][k] = 1.0;
                    continue;
                }

                let mut sum = 0.0;
                let mut max_b = 0;
                let mut max_w = -1.0;
                for (b, (&center_erb, row)) in band_center_erb
                    .iter()
                    .zip(band_weights.iter_mut())
                    .enumerate()
                {
                    let dist = (e_k - center_erb).abs();
                    let w = if dist < d_e {
                        0.5 * (1.0 + (PI * dist / d_e).cos())
                    } else {
                        0.0
                    };
                    row[k] = w;
                    sum += w;
                    if w > max_w {
                        max_w = w;
                        max_b = b;
                    }
                }

                if sum > 0.0 {
                    let inv_sum = 1.0 / sum;
                    let mut normalized_sum = 0.0;
                    for row in &mut band_weights {
                        row[k] *= inv_sum;
                        normalized_sum += row[k];
                    }
                    band_weights[max_b][k] =
                        (band_weights[max_b][k] + (1.0 - normalized_sum)).max(0.0);
                } else {
                    // Fallback to nearest ERB center if numerical underflow occurs
                    let mut best_b = 0;
                    let mut best_dist = f64::INFINITY;
                    for (b, &center_erb) in band_center_erb.iter().enumerate() {
                        let dist = (e_k - center_erb).abs();
                        if dist < best_dist {
                            best_dist = dist;
                            best_b = b;
                        }
                    }
                    band_weights[best_b][k] = 1.0;
                }
            }
        }

        // Periodic Hann window for exact COLA reconstruction at 75% overlap (and any hop <= N/2).
        let window: Vec<f64> = (0..fft_size)
            .map(|n| 0.5 * (1.0 - (2.0 * PI * (n as f64) / (fft_size as f64)).cos()))
            .collect();

        let mut planner = FftPlanner::<f64>::new();
        let fft_forward = planner.plan_fft_forward(fft_size);
        let fft_inverse = planner.plan_fft_inverse(fft_size);

        let grid = EarGrid {
            sample_rate,
            fft_size,
            hop_size,
            num_bands,
            band_center_erb,
            band_center_hz,
            band_bandwidth_hz,
            band_weights,
        };

        Self {
            grid,
            window,
            fft_forward,
            fft_inverse,
        }
    }

    fn padded_framing(&self, pcm: &[f64]) -> (usize, usize, usize, Vec<f64>) {
        let len = pcm.len();
        let fft_size = self.grid.fft_size;
        let hop_size = self.grid.hop_size;
        let pad = fft_size - hop_size;
        let num_frames = (pad + len - 1) / hop_size + 1;
        let buf_len = (num_frames - 1) * hop_size + fft_size;

        let mut x_pad = vec![0.0_f64; buf_len];
        x_pad[pad..pad + len].copy_from_slice(pcm);
        (pad, num_frames, buf_len, x_pad)
    }
}

impl EarFilterbank for CosineEarFilterbank {
    fn grid(&self) -> &EarGrid {
        &self.grid
    }

    fn analyze_channel(&self, pcm: &[f64]) -> Vec<Vec<f64>> {
        let len = pcm.len();
        let num_bands = self.grid.num_bands;
        if len == 0 {
            return vec![Vec::new(); num_bands];
        }

        let fft_size = self.grid.fft_size;
        let hop_size = self.grid.hop_size;
        let inv_n = 1.0 / (fft_size as f64);
        let (pad, num_frames, buf_len, x_pad) = self.padded_framing(pcm);

        let mut subbands_pad = vec![vec![0.0_f64; buf_len]; num_bands];
        let mut norm = vec![0.0_f64; buf_len];

        let mut fft_in = vec![Complex::new(0.0_f64, 0.0_f64); fft_size];
        let mut band_spec = vec![Complex::new(0.0_f64, 0.0_f64); fft_size];

        let half_bins = fft_size / 2;
        let has_nyquist = fft_size % 2 == 0;

        let mirror_end = if has_nyquist {
            half_bins
        } else {
            half_bins + 1
        };
        let pos_len = mirror_end - 1;
        let neg_start = fft_size - mirror_end + 1;

        for frame_idx in 0..num_frames {
            let start = frame_idx * hop_size;
            for ((fft_slot, &w), (&x_val, norm_slot)) in
                fft_in.iter_mut().zip(self.window.iter()).zip(
                    x_pad[start..start + fft_size]
                        .iter()
                        .zip(norm[start..start + fft_size].iter_mut()),
                )
            {
                *fft_slot = Complex::new(x_val * w, 0.0);
                *norm_slot += w * w;
            }

            self.fft_forward.process(&mut fft_in);

            for (subband_pad, weights) in subbands_pad.iter_mut().zip(self.grid.band_weights.iter())
            {
                band_spec[0] = fft_in[0] * weights[0];
                let (bs_pos, bs_neg) = band_spec.split_at_mut(neg_start);
                for ((((&w, &in_pos), &in_neg), dst_pos), dst_neg) in weights[1..mirror_end]
                    .iter()
                    .zip(fft_in[1..mirror_end].iter())
                    .zip(fft_in[neg_start..fft_size].iter().rev())
                    .zip(bs_pos[1..mirror_end].iter_mut())
                    .zip(bs_neg[..pos_len].iter_mut().rev())
                {
                    *dst_pos = in_pos * w;
                    *dst_neg = in_neg * w;
                }
                if has_nyquist {
                    band_spec[half_bins] = fft_in[half_bins] * weights[half_bins];
                }

                self.fft_inverse.process(&mut band_spec);

                let dst = &mut subband_pad[start..start + fft_size];
                for (dst_slot, (c, &w)) in
                    dst.iter_mut().zip(band_spec.iter().zip(self.window.iter()))
                {
                    *dst_slot += c.re * inv_n * w;
                }
            }
        }

        let mut out = vec![vec![0.0_f64; len]; num_bands];
        for (i, &denom) in norm[pad..pad + len].iter().enumerate() {
            if denom > 1e-15 {
                let inv_denom = 1.0 / denom;
                for (out_band, pad_band) in out.iter_mut().zip(subbands_pad.iter()) {
                    out_band[i] = pad_band[pad + i] * inv_denom;
                }
            }
        }
        out
    }

    fn synthesize_channel(&self, subbands: &[Vec<f64>], len: usize) -> Vec<f64> {
        let mut out = vec![0.0_f64; len];
        for band in subbands {
            let n = len.min(band.len());
            for (out_slot, &b_val) in out[..n].iter_mut().zip(band[..n].iter()) {
                *out_slot += b_val;
            }
        }
        out
    }

    fn shape_bands_time(&self, pcm: &[f64], gains_per_band_frame: &[Vec<f64>]) -> Vec<f64> {
        let len = pcm.len();
        if len == 0 {
            return Vec::new();
        }

        let fft_size = self.grid.fft_size;
        let hop_size = self.grid.hop_size;
        let num_bins = fft_size / 2 + 1;
        let inv_n = 1.0 / (fft_size as f64);
        let (pad, num_frames, buf_len, x_pad) = self.padded_framing(pcm);

        let mut out_pad = vec![0.0_f64; buf_len];
        let mut norm = vec![0.0_f64; buf_len];

        let mut fft_buf = vec![Complex::new(0.0_f64, 0.0_f64); fft_size];
        let mut bin_gains = vec![0.0_f64; num_bins];

        let half_bins = fft_size / 2;
        let has_nyquist = fft_size % 2 == 0;
        let mirror_end = if has_nyquist {
            half_bins
        } else {
            half_bins + 1
        };
        let pos_len = mirror_end - 1;
        let neg_start = fft_size - mirror_end + 1;
        let gains_empty = gains_per_band_frame.is_empty();

        for frame_idx in 0..num_frames {
            let start = frame_idx * hop_size;
            for ((fft_slot, &w), (&x_val, norm_slot)) in
                fft_buf.iter_mut().zip(self.window.iter()).zip(
                    x_pad[start..start + fft_size]
                        .iter()
                        .zip(norm[start..start + fft_size].iter_mut()),
                )
            {
                *fft_slot = Complex::new(x_val * w, 0.0);
                *norm_slot += w * w;
            }

            self.fft_forward.process(&mut fft_buf);

            if gains_empty {
                bin_gains.fill(1.0);
            } else {
                let center_sample = start as isize + half_bins as isize - pad as isize;
                let clamped_sample = center_sample.clamp(0, (len - 1) as isize) as usize;
                let target_frame = clamped_sample / hop_size;

                bin_gains.fill(0.0);
                for (b, weights) in self.grid.band_weights.iter().enumerate() {
                    let g = if b < gains_per_band_frame.len() {
                        let band_gains = &gains_per_band_frame[b];
                        if band_gains.is_empty() {
                            1.0
                        } else {
                            band_gains[target_frame.min(band_gains.len() - 1)]
                        }
                    } else {
                        0.0
                    };
                    if g != 0.0 {
                        for (bg, &w) in bin_gains.iter_mut().zip(weights.iter()) {
                            *bg += g * w;
                        }
                    }
                }
            }

            fft_buf[0] *= bin_gains[0];
            let (fb_pos, fb_neg) = fft_buf.split_at_mut(neg_start);
            for ((&g, pos_slot), neg_slot) in bin_gains[1..mirror_end]
                .iter()
                .zip(fb_pos[1..mirror_end].iter_mut())
                .zip(fb_neg[..pos_len].iter_mut().rev())
            {
                *pos_slot *= g;
                *neg_slot *= g;
            }
            if has_nyquist {
                fft_buf[half_bins] *= bin_gains[half_bins];
            }

            self.fft_inverse.process(&mut fft_buf);

            let dst = &mut out_pad[start..start + fft_size];
            for (dst_slot, (c, &w)) in dst.iter_mut().zip(fft_buf.iter().zip(self.window.iter())) {
                *dst_slot += c.re * inv_n * w;
            }
        }

        let mut out = vec![0.0_f64; len];
        for (out_slot, (&out_v, &denom)) in out.iter_mut().zip(
            out_pad[pad..pad + len]
                .iter()
                .zip(norm[pad..pad + len].iter()),
        ) {
            if denom > 1e-15 {
                *out_slot = out_v / denom;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn residual_db(reference: &[f64], reconstructed: &[f64]) -> f64 {
        assert_eq!(reference.len(), reconstructed.len());
        let sig_energy: f64 = reference.iter().map(|x| x * x).sum();
        let err_energy: f64 = reference
            .iter()
            .zip(reconstructed.iter())
            .map(|(a, b)| (a - b) * (a - b))
            .sum();
        if err_energy <= 0.0 {
            return -300.0;
        }
        10.0 * (err_energy / sig_energy.max(1e-30)).log10()
    }

    #[test]
    fn erb_scale_and_partition_of_unity() {
        assert_eq!(erb_from_hz(0.0), 0.0);
        for &f in &[20.0, 55.0, 440.0, 1000.0, 8000.0, 22050.0] {
            let e = erb_from_hz(f);
            let f_rt = hz_from_erb(e);
            assert!((f - f_rt).abs() < 1e-9);
        }
        assert!((loudness_map(255.0, 0.0)).abs() < 1e-15);
        assert!((loudness_map(255.0, 1.0) - 1.0).abs() < 1e-12);

        let fb = CosineEarFilterbank::new(48_000, 2048, 512, 48);
        let grid = fb.grid();
        assert_eq!(grid.num_bands, 48);
        assert_eq!(grid.band_weights.len(), 48);
        let num_bins = 2048 / 2 + 1;
        let mut col_sums = vec![0.0_f64; num_bins];
        for bw in &grid.band_weights {
            assert_eq!(bw.len(), num_bins);
            for (sum_slot, &w) in col_sums.iter_mut().zip(bw.iter()) {
                assert!(w >= 0.0);
                *sum_slot += w;
            }
        }
        for (k, &sum) in col_sums.iter().enumerate() {
            assert!((sum - 1.0).abs() < 1e-14, "bin {k} sum = {sum}");
        }
    }

    #[test]
    fn identity_reconstruction_under_minus_90_db() {
        let fb = CosineEarFilterbank::new(48_000, 2048, 512, 48);
        for &len in &[137usize, 512, 2048, 5003, 12345] {
            let pcm: Vec<f64> = (0..len)
                .map(|i| {
                    let t = i as f64 / 48_000.0;
                    0.5 * (2.0 * PI * 440.0 * t).sin()
                        + 0.3 * (2.0 * PI * 1760.0 * t).cos()
                        + if i == len / 3 { 0.4 } else { 0.0 }
                })
                .collect();

            let subbands = fb.analyze_channel(&pcm);
            let rec = fb.synthesize_channel(&subbands, pcm.len());
            let db_sub = residual_db(&pcm, &rec);
            assert!(
                db_sub < -90.0,
                "analyze/synthesize null {db_sub} dB for len={len}"
            );

            let num_gain_frames = len.div_ceil(512) + 1;
            let ones = vec![vec![1.0_f64; num_gain_frames]; 48];
            let shaped = fb.shape_bands_time(&pcm, &ones);
            let db_shape = residual_db(&pcm, &shaped);
            assert!(
                db_shape < -90.0,
                "shape_bands_time null {db_shape} dB for len={len}"
            );
        }
    }
}

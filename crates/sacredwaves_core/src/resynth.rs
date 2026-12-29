//! Phase-coherent tonal integration, unstretched transient placement, and OLA-stretched dust resynthesis.

use std::f64::consts::PI;
use std::sync::atomic::{AtomicU64, Ordering};

use num_complex::Complex;
use rustfft::FftPlanner;

use crate::ear_space::{hz_from_erb, CosineEarFilterbank};
use crate::nonlinear_chamber::AudioWarmthLut;
use crate::types::{
    AudioBuffer, CoherentSynthesizer, DustLayer, EarFilterbank, EarGrid, LayerMask,
    LayerWarmthState, SculptParams, SoundAnatomy, SynthesizeResult, TonalLayer, TransientLayer,
};

#[inline]
fn is_cancelled(cancel: Option<(&AtomicU64, u64)>) -> bool {
    match cancel {
        Some((gen, expected)) => gen.load(Ordering::Relaxed) != expected,
        None => false,
    }
}

#[inline]
fn splitmix64_u64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Advances instantaneous phase by one sample at `freq_hz` and `sample_rate`.
pub fn integrate_phase(phase: f64, freq_hz: f64, sample_rate: f64) -> f64 {
    if sample_rate <= 0.0 || !sample_rate.is_finite() || !freq_hz.is_finite() {
        return phase;
    }
    phase + 2.0 * PI * (freq_hz / sample_rate)
}

#[inline]
fn soft_ceiling(x: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    let abs_x = x.abs();
    if abs_x <= 0.9999 {
        return x;
    }
    let headroom = 0.0001;
    let compressed = 0.9999 + headroom * ((abs_x - 0.9999) / headroom).tanh();
    x.signum() * compressed
}

fn compensate_warmth_channel(
    pre_ch: &[f64],
    post_ch: &mut [f64],
    warmth: LayerWarmthState,
    sample_rate: u32,
) {
    if !warmth.drive.is_finite() || warmth.drive <= 0.0 || post_ch.is_empty() {
        return;
    }
    if warmth.asymmetry.is_finite() && warmth.asymmetry.abs() > 1e-6 {
        let sr = sample_rate.max(1) as f64;
        let r = (-2.0 * PI * 7.0 / sr).exp();
        let mut prev_x = 0.0_f64;
        let mut prev_y = 0.0_f64;
        for slot in post_ch.iter_mut() {
            let x = if slot.is_finite() { *slot } else { 0.0 };
            let y = x - prev_x + r * prev_y;
            prev_x = x;
            prev_y = y;
            *slot = y;
        }
    }
    let n = pre_ch.len().min(post_ch.len());
    if n == 0 {
        return;
    }
    let pre_sq: f64 = pre_ch[..n]
        .iter()
        .filter(|s| s.is_finite())
        .map(|s| s * s)
        .sum();
    let post_sq: f64 = post_ch[..n]
        .iter()
        .filter(|s| s.is_finite())
        .map(|s| s * s)
        .sum();
    let pre_rms = (pre_sq / n as f64).sqrt();
    let post_rms = (post_sq / n as f64).sqrt();
    if pre_rms > 1e-12 && post_rms > 1e-12 {
        let gain = (pre_rms / post_rms).clamp(0.25, 4.0);
        for slot in post_ch.iter_mut() {
            *slot *= gain;
        }
    }
}

fn compensate_warmth_channels(
    pre_out: &[Vec<f64>],
    out: &mut [Vec<f64>],
    warmth: LayerWarmthState,
    sample_rate: u32,
) {
    if !warmth.drive.is_finite() || warmth.drive <= 0.0 {
        return;
    }
    for (pre_ch, post_ch) in pre_out.iter().zip(out.iter_mut()) {
        compensate_warmth_channel(pre_ch, post_ch, warmth, sample_rate);
    }
}

/// Stage 3 Sub-Bass Lock configuration protecting `< cutoff_hz` tonal partials from Stage 4 warmth saturation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SubCleanLock {
    /// Frequency cutoff in Hz below which Stage 4 warmth drive is attenuated (default `100.0`).
    pub cutoff_hz: f64,
    /// Normalized `[0.0, 1.0]` lock strength scaling warmth drive by `(1.0 - strength)` (default `0.0`).
    pub strength: f64,
}

impl Default for SubCleanLock {
    fn default() -> Self {
        Self {
            cutoff_hz: 100.0,
            strength: 0.0,
        }
    }
}

/// Resynthesis output and protection options for `PhaseCoherentSynthesizer::synthesize_with_stats_with_options`.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct SynthesisOptions {
    /// Master output gain trim in dB, clamped to `[-36.0, 24.0]` (default `0.0`).
    pub output_gain_db: f64,
    /// When `true`, skips the `0.9999` soft ceiling limiter (default `false`).
    pub bypass_ceiling: bool,
    /// Non-destructive layer enable mask for solo/mute auditioning and stem export.
    pub mask: LayerMask,
    /// Stage 3 Sub-Bass Lock configuration protecting `< cutoff_hz` tonal partials from Stage 4 warmth.
    pub sub_clean: SubCleanLock,
}

/// Synthesizes the tonal partial-track layer via sample-by-sample onset-locked phase integration.
/// Applies `apply_audio_warmth` to each individual partial waveform before summing across partials.
pub fn synthesize_tonal_layer(
    tonal: &TonalLayer,
    grid: &EarGrid,
    total_samples: usize,
    num_channels: usize,
    time_stretch: f64,
    warmth: LayerWarmthState,
) -> Vec<Vec<f64>> {
    synthesize_tonal_layer_with_sub_clean(
        tonal,
        grid,
        total_samples,
        num_channels,
        time_stretch,
        warmth,
        SubCleanLock::default(),
    )
}

/// Synthesizes the tonal partial-track layer via sample-by-sample onset-locked phase integration
/// while scaling Stage 4 warmth drive by `(1.0 - sub_clean.strength)` on partials below `sub_clean.cutoff_hz`.
///
/// Non-finite `sub_clean.cutoff_hz` values default to `100.0` Hz (clamped to `>= 0.0`), and
/// `sub_clean.strength` is clamped to `[0.0, 1.0]` (non-finite defaults to `0.0`). When
/// `sub_clean.strength >= 1.0`, partials strictly below `sub_clean.cutoff_hz` bypass warmth
/// saturation, DC-blocking, and RMS makeup compensation completely.
pub fn synthesize_tonal_layer_with_sub_clean(
    tonal: &TonalLayer,
    grid: &EarGrid,
    total_samples: usize,
    num_channels: usize,
    time_stretch: f64,
    warmth: LayerWarmthState,
    sub_clean: SubCleanLock,
) -> Vec<Vec<f64>> {
    synthesize_tonal_layer_cancellable(
        tonal,
        grid,
        total_samples,
        num_channels,
        time_stretch,
        None,
        (warmth, sub_clean),
    )
    .unwrap_or_default()
}

fn synthesize_tonal_layer_cancellable(
    tonal: &TonalLayer,
    grid: &EarGrid,
    total_samples: usize,
    num_channels: usize,
    time_stretch: f64,
    cancel: Option<(&AtomicU64, u64)>,
    warmth_and_sub_clean: (LayerWarmthState, SubCleanLock),
) -> Option<Vec<Vec<f64>>> {
    let (warmth, sub_clean_cfg) = warmth_and_sub_clean;
    let mut out = vec![vec![0.0; total_samples]; num_channels];
    if total_samples == 0 || num_channels == 0 {
        return Some(out);
    }

    let sr = (grid.sample_rate.max(1)) as f64;
    let hop = (grid.hop_size.max(1)) as f64;
    let stretch = if time_stretch.is_finite() {
        time_stretch.clamp(0.05, 12.0)
    } else {
        1.0
    };
    let nyquist = 0.5 * sr;
    let aa_start = 0.45 * sr;
    let sub_clean = if sub_clean_cfg.strength.is_finite() {
        sub_clean_cfg.strength.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cutoff_hz = if sub_clean_cfg.cutoff_hz.is_finite() {
        sub_clean_cfg.cutoff_hz.max(0.0)
    } else {
        100.0
    };
    let has_warmth = warmth.drive.is_finite() && warmth.drive > 0.0;
    let main_lut = has_warmth.then(|| AudioWarmthLut::new(warmth.drive, warmth.asymmetry));
    let sub_lut = (has_warmth && sub_clean > 0.0 && sub_clean < 1.0)
        .then(|| AudioWarmthLut::new(warmth.drive * (1.0 - sub_clean), warmth.asymmetry));
    let mut pre_out = if has_warmth {
        vec![vec![0.0; total_samples]; num_channels]
    } else {
        Vec::new()
    };
    let mut clean_out: Vec<Vec<f64>> = Vec::new();

    for track in &tonal.tracks {
        if is_cancelled(cancel) {
            return None;
        }
        if track.channel >= num_channels || track.points.is_empty() {
            continue;
        }
        let max_amp = track
            .points
            .iter()
            .map(|pt| (pt.amp_smooth + pt.amp_drift).max(0.0))
            .fold(0.0_f64, f64::max);
        if max_amp <= 1e-12 {
            continue;
        }

        let pts = &track.points;
        let first_frame = pts[0].frame as f64;
        let last_frame = pts[pts.len() - 1].frame as f64;

        let t_start_f = first_frame * hop * stretch;
        let t_end_f = (last_frame * hop + hop) * stretch;

        let start_sample = (t_start_f.round() as usize).min(total_samples);
        let end_sample = (t_end_f.round() as usize).min(total_samples);
        if end_sample <= start_sample {
            continue;
        }

        let track_len = end_sample - start_sample;
        let fade_samples = ((0.005 * sr).round() as usize).min(track_len / 2);

        let mut phase = if track.onset_phase.is_finite() {
            track.onset_phase
        } else {
            0.0
        };
        let mut seg = 0usize;

        let load_seg = |s: usize| -> (f64, f64, f64, f64, f64, f64) {
            if s + 1 < pts.len() {
                let p0 = &pts[s];
                let p1 = &pts[s + 1];
                let t0 = (p0.frame as f64) * hop * stretch;
                let t1 = (p1.frame as f64) * hop * stretch;
                let inv_seg_span = if t1 > t0 + 1e-12 {
                    1.0 / (t1 - t0)
                } else {
                    0.0
                };
                let f0 = hz_from_erb((p0.erb_smooth + p0.erb_drift).max(0.0));
                let f1 = hz_from_erb((p1.erb_smooth + p1.erb_drift).max(0.0));
                let a0 = (p0.amp_smooth + p0.amp_drift).max(0.0);
                let a1 = (p1.amp_smooth + p1.amp_drift).max(0.0);
                (t0, inv_seg_span, f0, f1, a0, a1)
            } else {
                let p = &pts[pts.len() - 1];
                let t0 = (p.frame as f64) * hop * stretch;
                let f0 = hz_from_erb((p.erb_smooth + p.erb_drift).max(0.0));
                let a0 = (p.amp_smooth + p.amp_drift).max(0.0);
                (t0, 0.0, f0, f0, a0, a0)
            }
        };

        let (mut t0, mut inv_seg_span, mut f0, mut f1, mut a0, mut a1) = load_seg(seg);
        let ch_out = &mut out[track.channel][start_sample..end_sample];

        for (rel, out_slot) in ch_out.iter_mut().enumerate() {
            if (rel & 2047) == 0 && is_cancelled(cancel) {
                return None;
            }
            let n = start_sample + rel;
            let t_n = n as f64;
            let mut seg_changed = false;
            while seg + 1 < pts.len() && (pts[seg + 1].frame as f64) * hop * stretch <= t_n {
                seg += 1;
                seg_changed = true;
            }
            if seg_changed {
                (t0, inv_seg_span, f0, f1, a0, a1) = load_seg(seg);
            }

            let (freq_hz, amp_total) = if seg + 1 < pts.len() {
                let alpha = if t_n <= t0 || inv_seg_span == 0.0 {
                    0.0
                } else {
                    ((t_n - t0) * inv_seg_span).clamp(0.0, 1.0)
                };
                (f0 + alpha * (f1 - f0), a0 + alpha * (a1 - a0))
            } else {
                (f0, a0)
            };

            let aa_gain = if !freq_hz.is_finite() || freq_hz >= nyquist {
                0.0
            } else if freq_hz > aa_start {
                ((nyquist - freq_hz) / (nyquist - aa_start)).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let freq_clamped = if freq_hz.is_finite() {
                freq_hz.clamp(0.0, 0.499 * sr)
            } else {
                0.0
            };

            let mut fade = 1.0;
            if fade_samples > 0 {
                let rem = track_len - 1 - rel;
                if rel < fade_samples {
                    let u = (rel as f64 + 0.5) / fade_samples as f64;
                    fade *= 0.5 * (1.0 - (PI * u).cos());
                }
                if rem < fade_samples {
                    let u = (rem as f64 + 0.5) / fade_samples as f64;
                    fade *= 0.5 * (1.0 - (PI * u).cos());
                }
            }

            let raw_sample = amp_total * aa_gain * fade * phase.cos();
            if has_warmth {
                if sub_clean > 0.0 && freq_hz.is_finite() && freq_hz < cutoff_hz {
                    if sub_clean >= 1.0 {
                        if raw_sample.is_finite() {
                            if clean_out.is_empty() {
                                clean_out = vec![vec![0.0; total_samples]; num_channels];
                            }
                            clean_out[track.channel][n] += raw_sample;
                        }
                    } else {
                        if raw_sample.is_finite() {
                            pre_out[track.channel][n] += raw_sample;
                        }
                        let warped = sub_lut.as_ref().expect("sub_lut").eval(raw_sample);
                        if warped.is_finite() {
                            *out_slot += warped;
                        }
                    }
                } else {
                    if raw_sample.is_finite() {
                        pre_out[track.channel][n] += raw_sample;
                    }
                    let warped = main_lut.as_ref().expect("main_lut").eval(raw_sample);
                    if warped.is_finite() {
                        *out_slot += warped;
                    }
                }
            } else if raw_sample.is_finite() {
                *out_slot += raw_sample;
            }
            phase = integrate_phase(phase, freq_clamped, sr);
        }
    }

    if has_warmth {
        compensate_warmth_channels(&pre_out, &mut out, warmth, grid.sample_rate);
        if !clean_out.is_empty() {
            for (out_ch, clean_ch) in out.iter_mut().zip(clean_out.iter()) {
                for (out_slot, &clean_val) in out_ch.iter_mut().zip(clean_ch.iter()) {
                    *out_slot += clean_val;
                }
            }
        }
    }

    Some(out)
}

/// Synthesizes localized transient events anchored at stretched `peak_sample` timestamps
/// with unstretched local attack waveforms. Applies `apply_audio_warmth` per event before summing.
pub fn synthesize_transient_layer(
    transients: &TransientLayer,
    total_samples: usize,
    num_channels: usize,
    time_stretch: f64,
    warmth: LayerWarmthState,
) -> Vec<Vec<f64>> {
    synthesize_transient_layer_cancellable(
        transients,
        total_samples,
        num_channels,
        time_stretch,
        warmth,
        48_000,
        None,
    )
    .unwrap_or_default()
}

fn synthesize_transient_layer_cancellable(
    transients: &TransientLayer,
    total_samples: usize,
    num_channels: usize,
    time_stretch: f64,
    warmth: LayerWarmthState,
    sample_rate: u32,
    cancel: Option<(&AtomicU64, u64)>,
) -> Option<Vec<Vec<f64>>> {
    let mut out = vec![vec![0.0; total_samples]; num_channels];
    if total_samples == 0 || num_channels == 0 || transients.events.is_empty() {
        return Some(out);
    }

    let any_active = transients
        .events
        .iter()
        .any(|ev| ev.local_waveform.iter().any(|s| s.abs() > 1e-12));
    if !any_active {
        return Some(out);
    }

    let stretch = if time_stretch.is_finite() {
        time_stretch.clamp(0.05, 12.0)
    } else {
        1.0
    };
    let has_warmth = warmth.drive.is_finite() && warmth.drive > 0.0;
    let warmth_lut = has_warmth.then(|| AudioWarmthLut::new(warmth.drive, warmth.asymmetry));
    let mut pre_out = if has_warmth {
        vec![vec![0.0; total_samples]; num_channels]
    } else {
        Vec::new()
    };

    for event in &transients.events {
        if is_cancelled(cancel) {
            return None;
        }
        if event.channel >= num_channels || event.local_waveform.is_empty() {
            continue;
        }
        let peak_sample_out = ((event.peak_sample as f64) * stretch).round() as isize;
        let half = (event.local_waveform.len() / 2) as isize;

        for (i, &sample) in event.local_waveform.iter().enumerate() {
            let pos = peak_sample_out + (i as isize - half);
            if pos >= 0 && (pos as usize) < total_samples {
                let idx = pos as usize;
                if let Some(lut) = warmth_lut.as_ref() {
                    if sample.is_finite() {
                        pre_out[event.channel][idx] += sample;
                    }
                    let warped = lut.eval(sample);
                    if warped.is_finite() {
                        out[event.channel][idx] += warped;
                    }
                } else if sample.is_finite() {
                    out[event.channel][idx] += sample;
                }
            }
        }
    }

    if has_warmth {
        compensate_warmth_channels(&pre_out, &mut out, warmth, sample_rate);
    }

    Some(out)
}

#[inline]
fn reflect_index(idx: usize, len: usize) -> usize {
    if len <= 1 {
        return 0;
    }
    if idx < len {
        return idx;
    }
    let period = 2 * (len - 1);
    let m = idx % period;
    if m < len {
        m
    } else {
        period - m
    }
}

/// Deterministic Hann-windowed OLA grain time-stretcher with grain-start jitter and AC-only polarity
/// decorrelation when `stretch != 1.0`, preserving DC/constant signals and exact COLA normalization.
fn stretch_residual_ola_cancellable(
    raw: &[f64],
    total_samples: usize,
    stretch: f64,
    cancel: Option<(&AtomicU64, u64)>,
) -> Option<Vec<f64>> {
    if total_samples == 0 {
        return Some(Vec::new());
    }
    if raw.is_empty() {
        return Some(vec![0.0; total_samples]);
    }
    if (stretch - 1.0).abs() <= 1e-6 {
        let mut buf = vec![0.0; total_samples];
        let copy_len = raw.len().min(total_samples);
        buf[..copy_len].copy_from_slice(&raw[..copy_len]);
        return Some(buf);
    }

    let grain_len = 2048usize;
    let syn_hop = 512usize;

    let mut hann = Vec::with_capacity(grain_len);
    for i in 0..grain_len {
        let w = 0.5 * (1.0 - (2.0 * PI * (i as f64 + 0.5) / grain_len as f64).cos());
        hann.push(w);
    }

    let mut dc_out = vec![0.0; total_samples];
    let mut dc_norm = vec![0.0; total_samples];
    let mut ac_out = vec![0.0; total_samples];
    let mut ac_norm_sq = vec![0.0; total_samples];
    let mut grain_samples = vec![0.0; grain_len];

    let num_grains = total_samples.div_ceil(syn_hop);
    for m in 0..num_grains {
        if is_cancelled(cancel) {
            return None;
        }
        let out_start = m * syn_hop;
        let ana_center = ((out_start as f64) / stretch).round() as isize;
        let z1 = splitmix64_u64(m as u64);
        let jitter_span = (2 * syn_hop + 1) as u64;
        let jitter = ((z1 % jitter_span) as isize) - (syn_hop as isize);
        let ana_start = (ana_center + jitter).max(0) as usize;

        let z2 = splitmix64_u64((m as u64) ^ 0xA5A5_5A5A_1234_5678);
        let pol = if (z2 & 1) == 0 { 1.0 } else { -1.0 };

        let mut valid_len = 0usize;
        let mut grain_sum = 0.0_f64;
        let mut finite_count = 0usize;
        for (i, slot) in grain_samples.iter_mut().enumerate() {
            let out_idx = out_start + i;
            if out_idx >= total_samples {
                break;
            }
            let ana_idx = reflect_index(ana_start + i, raw.len());
            let s = raw[ana_idx];
            if s.is_finite() {
                *slot = s;
                grain_sum += s;
                finite_count += 1;
            } else {
                *slot = f64::NAN;
            }
            valid_len = i + 1;
        }

        let grain_mean = if finite_count > 0 {
            grain_sum / (finite_count as f64)
        } else {
            0.0
        };

        for (i, &s) in grain_samples[..valid_len].iter().enumerate() {
            if s.is_finite() {
                let w = hann[i];
                let out_idx = out_start + i;
                dc_out[out_idx] += w * grain_mean;
                dc_norm[out_idx] += w;
                ac_out[out_idx] += w * pol * (s - grain_mean);
                ac_norm_sq[out_idx] += w * w;
            }
        }
    }

    let mut out = vec![0.0; total_samples];
    for (out_slot, (((&dc_v, &dc_n), &ac_v), &ac_n)) in out.iter_mut().zip(
        dc_out
            .iter()
            .zip(dc_norm.iter())
            .zip(ac_out.iter())
            .zip(ac_norm_sq.iter()),
    ) {
        let dc = if dc_n > 1e-12 { dc_v / dc_n } else { 0.0 };
        let ac = if ac_n > 1e-24 {
            ac_v / ac_n.sqrt()
        } else {
            0.0
        };
        *out_slot = dc + ac;
    }

    Some(out)
}

#[cfg(test)]
fn stretch_residual_ola(raw: &[f64], total_samples: usize, stretch: f64) -> Vec<f64> {
    stretch_residual_ola_cancellable(raw, total_samples, stretch, None).unwrap_or_default()
}

fn shape_bands_time_cancellable(
    grid: &EarGrid,
    pcm: &[f64],
    gains_per_band_frame: &[Vec<f64>],
    cancel: Option<(&AtomicU64, u64)>,
) -> Option<Vec<f64>> {
    let len = pcm.len();
    if len == 0 {
        return Some(Vec::new());
    }

    let fft_size = grid.fft_size.max(4);
    let hop_size = grid.hop_size.clamp(1, fft_size - 1);
    let num_bands = grid.num_bands.max(1);
    let num_bins = fft_size / 2 + 1;
    let inv_n = 1.0 / (fft_size as f64);

    let pad = fft_size - hop_size;
    let num_frames = (pad + len - 1) / hop_size + 1;
    let buf_len = (num_frames - 1) * hop_size + fft_size;

    let mut x_pad = vec![0.0_f64; buf_len];
    x_pad[pad..pad + len].copy_from_slice(pcm);

    let window: Vec<f64> = (0..fft_size)
        .map(|n| 0.5 * (1.0 - (2.0 * PI * (n as f64) / (fft_size as f64)).cos()))
        .collect();

    let mut planner = FftPlanner::<f64>::new();
    let fft_forward = planner.plan_fft_forward(fft_size);
    let fft_inverse = planner.plan_fft_inverse(fft_size);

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
    let pos_len = mirror_end.saturating_sub(1);
    let neg_start = fft_size - mirror_end + 1;
    let gains_empty = gains_per_band_frame.is_empty();

    for frame_idx in 0..num_frames {
        if is_cancelled(cancel) {
            return None;
        }
        let start = frame_idx * hop_size;
        for ((fft_slot, &w), (&x_val, norm_slot)) in fft_buf.iter_mut().zip(window.iter()).zip(
            x_pad[start..start + fft_size]
                .iter()
                .zip(norm[start..start + fft_size].iter_mut()),
        ) {
            *fft_slot = Complex::new(x_val * w, 0.0);
            *norm_slot += w * w;
        }

        fft_forward.process(&mut fft_buf);

        if gains_empty {
            bin_gains.fill(1.0);
        } else {
            let center_sample = start as isize + half_bins as isize - pad as isize;
            let clamped_sample = center_sample.clamp(0, (len - 1) as isize) as usize;
            let target_frame = clamped_sample / hop_size;

            bin_gains.fill(0.0);
            for (b, weights) in grid.band_weights.iter().take(num_bands).enumerate() {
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
        if pos_len > 0 {
            let (fb_pos, fb_neg) = fft_buf.split_at_mut(neg_start);
            for ((&g, pos_slot), neg_slot) in bin_gains[1..mirror_end]
                .iter()
                .zip(fb_pos[1..mirror_end].iter_mut())
                .zip(fb_neg[..pos_len].iter_mut().rev())
            {
                *pos_slot *= g;
                *neg_slot *= g;
            }
        }
        if has_nyquist {
            fft_buf[half_bins] *= bin_gains[half_bins];
        }

        fft_inverse.process(&mut fft_buf);

        let dst = &mut out_pad[start..start + fft_size];
        for (dst_slot, (c, &w)) in dst.iter_mut().zip(fft_buf.iter().zip(window.iter())) {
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
    Some(out)
}

#[inline]
fn sample_envelope_linear(env: &[f64], out_frame: usize, stretch: f64) -> f64 {
    if env.is_empty() {
        return 0.0;
    }
    if (stretch - 1.0).abs() < 1e-9 {
        return if out_frame < env.len() {
            env[out_frame]
        } else {
            0.0
        };
    }
    let pos = (out_frame as f64) / stretch;
    let max_idx = env.len() - 1;
    let f0 = (pos.floor() as usize).min(max_idx);
    let f1 = (f0 + 1).min(max_idx);
    let frac = (pos - f0 as f64).clamp(0.0, 1.0);
    env[f0] * (1.0 - frac) + env[f1] * frac
}

/// Deterministic zero-mean, unit-RMS noise excitation for unseeded shimmer bands (`orig <= 1e-12 && target > 1e-12`).
fn deterministic_shimmer_seed(ch: usize, len: usize) -> Vec<f64> {
    let mut state = (ch as u64)
        .wrapping_add(1)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut out = Vec::with_capacity(len);
    // Uniform on [-sqrt(3), sqrt(3)] has variance 1.0 (RMS = 1.0).
    let scale = 3.0_f64.sqrt();
    for _ in 0..len {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        let u = ((z >> 11) as f64) * (1.0 / ((1u64 << 53) as f64)); // [0, 1)
        out.push((2.0 * u - 1.0) * scale);
    }
    out
}

/// Synthesizes the stochastic dust layer via deterministic OLA residual stretching and
/// per-band frame-domain envelope ratio shaping, applying `apply_audio_warmth` per sample.
pub fn synthesize_dust_layer(
    dust: &DustLayer,
    filterbank: &CosineEarFilterbank,
    total_samples: usize,
    time_stretch: f64,
    warmth: LayerWarmthState,
) -> Vec<Vec<f64>> {
    synthesize_dust_layer_cancellable(dust, filterbank, total_samples, time_stretch, warmth, None)
        .unwrap_or_default()
}

fn synthesize_dust_layer_cancellable(
    dust: &DustLayer,
    filterbank: &CosineEarFilterbank,
    total_samples: usize,
    time_stretch: f64,
    warmth: LayerWarmthState,
    cancel: Option<(&AtomicU64, u64)>,
) -> Option<Vec<Vec<f64>>> {
    let num_channels = dust.raw_residual.len().max(dust.band_envelopes.len());
    let mut out = vec![vec![0.0; total_samples]; num_channels];
    if total_samples == 0 || num_channels == 0 {
        return Some(out);
    }

    let grid = filterbank.grid();
    let num_bands = grid.num_bands;
    let hop = grid.hop_size.max(1);
    if num_bands == 0 {
        return Some(out);
    }

    let stretch = if time_stretch.is_finite() {
        time_stretch.clamp(0.05, 12.0)
    } else {
        1.0
    };
    let is_unity_stretch = (stretch - 1.0).abs() < 1e-9;
    let has_warmth = warmth.drive.is_finite() && warmth.drive > 0.0;
    let warmth_lut = has_warmth.then(|| AudioWarmthLut::new(warmth.drive, warmth.asymmetry));

    let stretched_frames = ((dust.num_frames as f64) * stretch).round().max(1.0) as usize;
    let min_frames_for_len = total_samples.div_ceil(hop) + 2;
    let out_frames = if is_unity_stretch {
        dust.num_frames.max(min_frames_for_len)
    } else {
        stretched_frames.max(min_frames_for_len)
    };

    for (ch, ch_out) in out.iter_mut().enumerate() {
        if is_cancelled(cancel) {
            return None;
        }

        let target_ch = dust.band_envelopes.get(ch);
        let has_target_energy = target_ch
            .map(|bands| bands.iter().flatten().any(|&v| v > 1e-12))
            .unwrap_or(false);
        if !has_target_energy {
            continue;
        }

        let raw = dust
            .raw_residual
            .get(ch)
            .map(|v| v.as_slice())
            .unwrap_or(&[]);

        let mut stretched_residual = if is_unity_stretch {
            let mut buf = vec![0.0; total_samples];
            let copy_len = raw.len().min(total_samples);
            buf[..copy_len].copy_from_slice(&raw[..copy_len]);
            buf
        } else {
            stretch_residual_ola_cancellable(raw, total_samples, stretch, cancel)?
        };

        let orig_ch = dust.orig_band_envelopes.get(ch);

        let mut ratio_gains = vec![vec![0.0; out_frames]; num_bands];
        let mut excite_gains = vec![vec![0.0; out_frames]; num_bands];
        let mut has_unseeded_excite = false;

        for (b, (r_row, e_row)) in ratio_gains
            .iter_mut()
            .zip(excite_gains.iter_mut())
            .enumerate()
        {
            let orig_band = orig_ch
                .and_then(|bands| bands.get(b))
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            let target_band = target_ch
                .and_then(|bands| bands.get(b))
                .map(|v| v.as_slice())
                .unwrap_or(&[]);

            for (f, (r_slot, e_slot)) in r_row.iter_mut().zip(e_row.iter_mut()).enumerate() {
                let orig = sample_envelope_linear(orig_band, f, stretch).max(0.0);
                let target = sample_envelope_linear(target_band, f, stretch).max(0.0);
                if orig > 1e-12 {
                    *r_slot = (target / orig).clamp(0.0, 16.0);
                } else if target > 1e-12 {
                    *r_slot = 0.0;
                    *e_slot = target.clamp(0.0, 1.0);
                    has_unseeded_excite = true;
                } else {
                    *r_slot = 0.0;
                }
            }
        }

        // Ensure raw residual contains no non-finite values before filterbank shaping.
        for s in &mut stretched_residual {
            if !s.is_finite() {
                *s = 0.0;
            }
        }

        let mut shaped = if cancel.is_some() {
            shape_bands_time_cancellable(grid, &stretched_residual, &ratio_gains, cancel)?
        } else {
            filterbank.shape_bands_time(&stretched_residual, &ratio_gains)
        };
        shaped.resize(total_samples, 0.0);

        if has_unseeded_excite {
            let seed = deterministic_shimmer_seed(ch, total_samples);
            let excited = if cancel.is_some() {
                shape_bands_time_cancellable(grid, &seed, &excite_gains, cancel)?
            } else {
                filterbank.shape_bands_time(&seed, &excite_gains)
            };
            for (sh_slot, &ex_val) in shaped.iter_mut().zip(excited.iter()) {
                if ex_val.is_finite() {
                    *sh_slot += ex_val;
                }
            }
        }

        for (slot, &s_sh) in ch_out.iter_mut().zip(shaped.iter()) {
            let s = if let Some(lut) = warmth_lut.as_ref() {
                lut.eval(s_sh)
            } else {
                s_sh
            };
            *slot = if s.is_finite() { s } else { 0.0 };
        }
        if has_warmth {
            compensate_warmth_channel(&shaped, ch_out, warmth, grid.sample_rate);
        }
    }

    Some(out)
}

/// Phase-coherent synthesizer uniting tonal partial integration, transient placement, and OLA dust shaping.
#[derive(Clone, Debug, Default)]
pub struct PhaseCoherentSynthesizer;

impl PhaseCoherentSynthesizer {
    /// Creates a new `PhaseCoherentSynthesizer`.
    pub fn new() -> Self {
        Self
    }

    /// Synthesizes `anatomy` using `time_stretch`, `output_gain_db`, and `bypass_ceiling` from `params`.
    pub fn synthesize_params(
        &self,
        anatomy: &SoundAnatomy,
        params: &SculptParams,
    ) -> SynthesizeResult {
        self.synthesize_params_with_mask(anatomy, params, LayerMask::default())
    }

    /// Synthesizes `anatomy` using `params` and a non-destructive `LayerMask`.
    pub fn synthesize_params_with_mask(
        &self,
        anatomy: &SoundAnatomy,
        params: &SculptParams,
        mask: LayerMask,
    ) -> SynthesizeResult {
        let options = SynthesisOptions {
            output_gain_db: params.output_gain_db,
            bypass_ceiling: params.bypass_ceiling,
            mask,
            sub_clean: SubCleanLock {
                cutoff_hz: params.psycho.sub_clean_cutoff_hz,
                strength: params.effective_sub_lock(),
            },
        };
        self.synthesize_with_stats_with_options(anatomy, params.macros.time_stretch, options, None)
            .expect("uncancelled synthesis cannot return None")
    }

    /// Synthesizes `anatomy` with optional layer masking, output gain trim, ceiling bypass, and cancellation token.
    pub fn synthesize_with_stats(
        &self,
        anatomy: &SoundAnatomy,
        time_stretch: f64,
        output_gain_db: f64,
        bypass_ceiling: bool,
        mask: LayerMask,
        cancel: Option<(&AtomicU64, u64)>,
    ) -> Option<SynthesizeResult> {
        let options = SynthesisOptions {
            output_gain_db,
            bypass_ceiling,
            mask,
            sub_clean: SubCleanLock::default(),
        };
        self.synthesize_with_stats_with_options(anatomy, time_stretch, options, cancel)
    }

    /// Synthesizes `anatomy` with `SynthesisOptions` (layer mask, output gain trim, ceiling bypass,
    /// and Stage 3 Sub-Bass Lock warmth protection) and an optional cancellation token.
    pub fn synthesize_with_stats_with_options(
        &self,
        anatomy: &SoundAnatomy,
        time_stretch: f64,
        options: SynthesisOptions,
        cancel: Option<(&AtomicU64, u64)>,
    ) -> Option<SynthesizeResult> {
        let stretch = if time_stretch.is_finite() {
            time_stretch.clamp(0.05, 12.0)
        } else {
            1.0
        };
        let gain_db = if options.output_gain_db.is_finite() {
            options.output_gain_db.clamp(-36.0, 24.0)
        } else {
            0.0
        };
        let out_gain = 10.0_f64.powf(gain_db / 20.0);
        let mask = options.mask;
        let bypass_ceiling = options.bypass_ceiling;

        let out_samples = ((anatomy.total_samples as f64) * stretch).round().max(0.0) as usize;
        let num_channels = anatomy.num_channels.max(1);

        let fft_size = if anatomy.grid.fft_size > 0 {
            anatomy.grid.fft_size
        } else {
            2048
        };
        let hop_size = if anatomy.grid.hop_size > 0 {
            anatomy.grid.hop_size
        } else {
            512
        };
        let num_bands = if anatomy.grid.num_bands > 0 {
            anatomy.grid.num_bands
        } else {
            48
        };
        let filterbank =
            CosineEarFilterbank::new(anatomy.sample_rate, fft_size, hop_size, num_bands);

        let y_tonal = if mask.tonal {
            synthesize_tonal_layer_cancellable(
                &anatomy.tonal,
                &anatomy.grid,
                out_samples,
                num_channels,
                stretch,
                cancel,
                (anatomy.tonal_warmth, options.sub_clean),
            )?
        } else {
            vec![vec![0.0; out_samples]; num_channels]
        };

        let y_transient = if mask.transients {
            synthesize_transient_layer_cancellable(
                &anatomy.transients,
                out_samples,
                num_channels,
                stretch,
                anatomy.transient_warmth,
                anatomy.sample_rate,
                cancel,
            )?
        } else {
            vec![vec![0.0; out_samples]; num_channels]
        };

        let y_dust = if mask.dust {
            synthesize_dust_layer_cancellable(
                &anatomy.dust,
                &filterbank,
                out_samples,
                stretch,
                anatomy.dust_warmth,
                cancel,
            )?
        } else {
            vec![vec![0.0; out_samples]; num_channels]
        };

        let mut ceiling_samples = 0usize;
        let mut limited_samples = 0usize;
        let mut over_0dbfs_samples = 0usize;
        let mut pre_ceiling_peak = 0.0_f64;
        let mut layer_energies = [0.0_f64; 3];
        let mut channels = vec![vec![0.0; out_samples]; num_channels];

        for (ch, ch_out) in channels.iter_mut().enumerate() {
            if is_cancelled(cancel) {
                return None;
            }
            let t_ch = y_tonal.get(ch);
            let tr_ch = y_transient.get(ch);
            let d_ch = y_dust.get(ch);
            for (n, slot) in ch_out.iter_mut().enumerate() {
                let s_t = t_ch.and_then(|v| v.get(n)).copied().unwrap_or(0.0) * out_gain;
                let s_tr = tr_ch.and_then(|v| v.get(n)).copied().unwrap_or(0.0) * out_gain;
                let s_d = d_ch.and_then(|v| v.get(n)).copied().unwrap_or(0.0) * out_gain;
                layer_energies[0] += s_t * s_t;
                layer_energies[1] += s_tr * s_tr;
                layer_energies[2] += s_d * s_d;
                let sum = s_t + s_tr + s_d;
                if sum.is_finite() {
                    let abs_sum = sum.abs();
                    pre_ceiling_peak = pre_ceiling_peak.max(abs_sum);
                    if abs_sum > 1.0 {
                        over_0dbfs_samples += 1;
                    }
                }
                *slot = if bypass_ceiling {
                    if sum.is_finite() {
                        sum
                    } else {
                        0.0
                    }
                } else {
                    let out_val = soft_ceiling(sum);
                    if sum.is_finite() && sum.abs() > 0.9999 {
                        ceiling_samples += 1;
                    }
                    if sum.is_finite() && (out_val - sum).abs() > 1e-15 {
                        limited_samples += 1;
                    }
                    out_val
                };
            }
        }

        Some(SynthesizeResult {
            audio: AudioBuffer {
                sample_rate: anatomy.sample_rate,
                channels,
            },
            ceiling_samples,
            pre_ceiling_peak,
            limited_samples,
            over_0dbfs_samples,
            layer_energies,
        })
    }

    /// Synthesizes `anatomy` with output gain trim and optional ceiling bypass.
    pub fn synthesize_with_options(
        &self,
        anatomy: &SoundAnatomy,
        time_stretch: f64,
        output_gain_db: f64,
        bypass_ceiling: bool,
    ) -> AudioBuffer {
        self.synthesize_with_stats(
            anatomy,
            time_stretch,
            output_gain_db,
            bypass_ceiling,
            LayerMask::default(),
            None,
        )
        .expect("uncancelled synthesis cannot return None")
        .audio
    }
}

impl CoherentSynthesizer for PhaseCoherentSynthesizer {
    fn synthesize(&self, anatomy: &SoundAnatomy, time_stretch: f64) -> AudioBuffer {
        self.synthesize_with_options(anatomy, time_stretch, 0.0, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ear_space::erb_from_hz;
    use crate::types::{PartialPoint, PartialTrack, TransientEvent};

    fn dummy_grid(sample_rate: u32) -> EarGrid {
        EarGrid {
            sample_rate,
            fft_size: 2048,
            hop_size: 512,
            num_bands: 48,
            band_center_erb: vec![],
            band_center_hz: vec![],
            band_bandwidth_hz: vec![],
            band_weights: vec![],
        }
    }

    #[test]
    fn tonal_non_integer_stretch_phase_continuity() {
        let sr = 44100;
        let grid = dummy_grid(sr);
        let erb_440 = erb_from_hz(440.0);
        let num_frames = 80usize;
        let points = (0..num_frames)
            .map(|f| PartialPoint {
                frame: f,
                erb_smooth: erb_440,
                erb_drift: 0.0,
                amp_smooth: 0.5,
                amp_drift: 0.0,
                inst_phase: 0.0,
            })
            .collect();
        let tonal = TonalLayer {
            tracks: vec![PartialTrack {
                id: 1,
                channel: 0,
                onset_frame: 0,
                onset_phase: 0.25,
                points,
            }],
        };

        for &stretch in &[0.75, 1.0, 1.618] {
            let out_len = ((num_frames * 512) as f64 * stretch).round() as usize;
            let y = synthesize_tonal_layer(
                &tonal,
                &grid,
                out_len,
                1,
                stretch,
                LayerWarmthState::default(),
            );
            assert_eq!(y[0].len(), out_len);
            assert!(y[0].iter().all(|s| s.is_finite()));

            // Check interior (beyond 5 ms fade) second-difference bound matches continuous 440 Hz sine.
            let fade = (0.005 * sr as f64).round() as usize + 10;
            let mut max_d2 = 0.0_f64;
            for w in y[0][fade..out_len - fade].windows(3) {
                let d2 = (w[2] - 2.0 * w[1] + w[0]).abs();
                max_d2 = max_d2.max(d2);
            }
            let expected_d2 = 0.5 * (2.0 * PI * 440.0 / sr as f64).powi(2);
            assert!(
                (max_d2 - expected_d2).abs() < 1e-3,
                "stretch={stretch}: max_d2={max_d2}, expected={expected_d2}"
            );
        }
    }

    #[test]
    fn transient_stretch_preserves_attack_shape_and_crest() {
        let mut wf = vec![0.0; 101];
        wf[50] = 0.9;
        wf[51] = -0.45;
        let transients = TransientLayer {
            events: vec![TransientEvent {
                id: 1,
                channel: 0,
                peak_sample: 5000,
                frame_index: 9,
                duration_samples: 101,
                band_energies: vec![],
                local_waveform: wf,
            }],
        };

        let y = synthesize_transient_layer(&transients, 20000, 1, 2.0, LayerWarmthState::default());
        assert!((y[0][10000] - 0.9).abs() < 1e-12);
        assert!((y[0][10001] - (-0.45)).abs() < 1e-12);
        assert_eq!(y[0][9949], 0.0);
        assert_eq!(y[0][10051], 0.0);
    }

    #[test]
    fn tonal_warmth_applied_per_partial_before_summation() {
        let sr = 44100;
        let grid = dummy_grid(sr);
        let erb = erb_from_hz(440.0);
        let track1 = PartialTrack {
            id: 1,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: (0..20)
                .map(|f| PartialPoint {
                    frame: f,
                    erb_smooth: erb,
                    erb_drift: 0.0,
                    amp_smooth: 0.8,
                    amp_drift: 0.0,
                    inst_phase: 0.0,
                })
                .collect(),
        };
        let track2 = PartialTrack {
            id: 2,
            channel: 0,
            onset_frame: 0,
            onset_phase: PI, // exact opposite phase
            points: track1.points.clone(),
        };
        // With positive asymmetry, apply_audio_warmth(x) + apply_audio_warmth(-x) != 0
        // because saturation is applied per partial before summing.
        let warmth = LayerWarmthState {
            drive: 2.0,
            asymmetry: 0.8,
        };
        let y = synthesize_tonal_layer(
            &TonalLayer {
                tracks: vec![track1, track2],
            },
            &grid,
            8000,
            1,
            1.0,
            warmth,
        );
        let max_abs = y[0].iter().map(|s| s.abs()).fold(0.0_f64, f64::max);
        assert!(
            max_abs > 1e-3,
            "expected asymmetric per-partial harmonics, got {max_abs}"
        );
    }

    #[test]
    fn ola_stretch_preserves_constant_signal_decorrelates_noise_and_soft_ceiling_bounds() {
        let raw = vec![0.42; 8192];
        for &stretch in &[0.75, 1.618, 4.0] {
            let out_len = (raw.len() as f64 * stretch).round() as usize;
            let stretched = stretch_residual_ola(&raw, out_len, stretch);
            assert_eq!(stretched.len(), out_len);
            for &s in &stretched {
                assert!((s - 0.42).abs() < 1e-9, "got {s}");
            }
        }

        // Verify 4.0x stretched white noise has low lag-384 autocorrelation (< 0.25)
        let mut seed = 0x1234_5678_9ABC_DEF0_u64;
        let noise: Vec<f64> = (0..16_384)
            .map(|_| {
                seed = splitmix64_u64(seed);
                let u = ((seed >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
                2.0 * u - 1.0
            })
            .collect();
        let stretched_noise = stretch_residual_ola(&noise, 65_536, 4.0);
        let lag = 384usize;
        let mut num = 0.0_f64;
        let mut den = 0.0_f64;
        for (&a, &b) in stretched_noise.iter().zip(stretched_noise[lag..].iter()) {
            num += a * b;
            den += a * a;
        }
        let acf = (num / den.max(1e-18)).abs();
        assert!(
            acf < 0.25,
            "4.0x OLA stretched noise lag-384 autocorrelation too high: {acf}"
        );

        assert_eq!(soft_ceiling(0.9999), 0.9999);
        assert_eq!(soft_ceiling(-0.5), -0.5);
        assert!(soft_ceiling(50.0) <= 1.0 && soft_ceiling(50.0) > 0.9999);
        assert!(soft_ceiling(-50.0) >= -1.0 && soft_ceiling(-50.0) < -0.9999);
        assert_eq!(soft_ceiling(f64::NAN), 0.0);
        assert_eq!(soft_ceiling(f64::INFINITY), 0.0);
    }

    #[test]
    fn dust_shimmer_excite_produces_finite_nonzero_output() {
        let fb = CosineEarFilterbank::new(44100, 2048, 512, 48);
        let dust = DustLayer {
            num_frames: 10,
            orig_band_envelopes: vec![vec![vec![0.0; 10]; 48]],
            band_envelopes: vec![vec![vec![0.25; 10]; 48]],
            raw_residual: vec![vec![0.0; 4096]],
        };
        let y = synthesize_dust_layer(&dust, &fb, 4096, 1.0, LayerWarmthState::default());
        assert_eq!(y.len(), 1);
        assert_eq!(y[0].len(), 4096);
        assert!(y[0].iter().all(|s| s.is_finite()));
        let energy: f64 = y[0].iter().map(|s| s * s).sum();
        assert!(
            energy > 1e-6,
            "expected shimmer excitation energy > 1e-6, got {energy}"
        );
    }

    #[test]
    fn synthesize_with_stats_supports_mask_bypass_and_cancel() {
        let fb = CosineEarFilterbank::new(44_100, 2048, 512, 48);
        let grid = fb.grid().clone();
        let anatomy = SoundAnatomy {
            sample_rate: 44_100,
            num_channels: 1,
            total_samples: 4096,
            grid,
            tonal: TonalLayer {
                tracks: vec![PartialTrack {
                    id: 1,
                    channel: 0,
                    onset_frame: 0,
                    onset_phase: 0.0,
                    points: (0..8)
                        .map(|f| PartialPoint {
                            frame: f,
                            erb_smooth: erb_from_hz(440.0),
                            erb_drift: 0.0,
                            amp_smooth: 0.8,
                            amp_drift: 0.0,
                            inst_phase: 0.0,
                        })
                        .collect(),
                }],
            },
            transients: TransientLayer {
                events: vec![TransientEvent {
                    id: 1,
                    channel: 0,
                    peak_sample: 1000,
                    frame_index: 1,
                    duration_samples: 4,
                    band_energies: vec![0.5; 48],
                    local_waveform: vec![0.0, 0.9, 0.0, 0.0],
                }],
            },
            dust: DustLayer {
                num_frames: 8,
                orig_band_envelopes: vec![vec![vec![0.1; 8]; 48]],
                band_envelopes: vec![vec![vec![0.1; 8]; 48]],
                raw_residual: vec![vec![0.05; 4096]],
            },
            tonal_warmth: LayerWarmthState::default(),
            transient_warmth: LayerWarmthState::default(),
            dust_warmth: LayerWarmthState::default(),
        };

        let syn = PhaseCoherentSynthesizer::new();
        let res = syn
            .synthesize_with_stats(
                &anatomy,
                1.0,
                6.0,
                true,
                LayerMask::from_solo_mute(false, true, false, false, false, false),
                None,
            )
            .unwrap();
        assert_eq!(res.layer_energies[0], 0.0);
        assert!(res.layer_energies[1] > 1.0);
        assert_eq!(res.layer_energies[2], 0.0);
        assert_eq!(res.ceiling_samples, 0);
        assert_eq!(res.limited_samples, 0);
        assert!(res.over_0dbfs_samples > 0);
        assert!(res.pre_ceiling_peak > 1.2);
        let peak = res.audio.peak();
        assert!(
            peak > 1.2,
            "bypass_ceiling should preserve >1.0 peak, got {peak}"
        );

        let res_limited = syn
            .synthesize_with_stats(
                &anatomy,
                1.0,
                6.0,
                false,
                LayerMask::from_solo_mute(false, true, false, false, false, false),
                None,
            )
            .unwrap();
        assert!(res_limited.ceiling_samples > 0);
        assert!(res_limited.limited_samples > 0);
        assert!(res_limited.over_0dbfs_samples > 0);
        assert!(res_limited.pre_ceiling_peak > 1.2);
        assert!(res_limited.audio.peak() <= 1.0);

        let gen = AtomicU64::new(2);
        let cancelled = syn.synthesize_with_stats(
            &anatomy,
            1.0,
            0.0,
            false,
            LayerMask::default(),
            Some((&gen, 1)),
        );
        assert!(cancelled.is_none());
    }

    #[test]
    fn asymmetric_warmth_removes_dc_and_matches_rms() {
        use crate::types::{AnatomyOperator, MorphologyDecomposer};
        let sr = 48_000u32;
        let len = 48_000usize;
        let sig: Vec<f64> = (0..len)
            .map(|n| 0.45 * (2.0 * PI * 220.0 * n as f64 / sr as f64).sin())
            .collect();
        let buf = AudioBuffer::mono(sr, sig);
        let anat = crate::DefaultMorphologyDecomposer::new()
            .decompose(&buf)
            .unwrap();
        let syn = PhaseCoherentSynthesizer::new();
        let op = crate::UnifiedAnatomyOperator::new();

        let ref_res = syn.synthesize_params(&anat, &SculptParams::default());
        let ref_rms = ref_res.audio.rms();

        let warm_params = SculptParams {
            nonlinear: crate::NonlinearParams {
                warmth_drive: 2.8,
                warmth_asymmetry: -0.6,
                ..crate::NonlinearParams::default()
            },
            ..SculptParams::default()
        };
        let warm_anat = op.apply(&anat, &warm_params);
        let warm_res = syn.synthesize_params(&warm_anat, &warm_params);
        let warm_rms = warm_res.audio.rms();
        let dc_mean = warm_res.audio.channels[0][4096..].iter().sum::<f64>() / (len - 4096) as f64;
        let rms_delta_db = 20.0 * (warm_rms / ref_rms.max(1e-18)).log10();

        assert!(
            dc_mean.abs() < 2e-3,
            "asymmetric warmth DC offset too large: {dc_mean}"
        );
        assert!(
            rms_delta_db.abs() < 1.0,
            "asymmetric warmth shifted RMS by {rms_delta_db:.2} dB"
        );
    }

    #[test]
    fn sub_bass_lock_scales_warmth_drive_and_bypasses_compensation_at_full_lock() {
        let sr = 48_000;
        let grid = dummy_grid(sr);
        let len = 8192;
        let make_track = |id: u64, freq_hz: f64, amp: f64| PartialTrack {
            id,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: (0..20)
                .map(|f| PartialPoint {
                    frame: f,
                    erb_smooth: erb_from_hz(freq_hz),
                    erb_drift: 0.0,
                    amp_smooth: amp,
                    amp_drift: 0.0,
                    inst_phase: 0.0,
                })
                .collect(),
        };

        // 1. Sub-only (< 100 Hz) with 100% Sub-Bass Lock is bit-exact to zero warmth
        //    (no warmth distortion, no 7 Hz DC-blocker, no RMS makeup gain).
        let sub_only = TonalLayer {
            tracks: vec![make_track(1, 55.0, 0.7)],
        };
        let warmth = LayerWarmthState {
            drive: 3.0,
            asymmetry: -0.7,
        };
        let un_warmed = synthesize_tonal_layer_with_sub_clean(
            &sub_only,
            &grid,
            len,
            1,
            1.0,
            LayerWarmthState::default(),
            SubCleanLock::default(),
        );
        let locked_sub = synthesize_tonal_layer_with_sub_clean(
            &sub_only,
            &grid,
            len,
            1,
            1.0,
            warmth,
            SubCleanLock {
                cutoff_hz: 100.0,
                strength: 1.0,
            },
        );
        assert_eq!(
            locked_sub, un_warmed,
            "100% Sub-Bass Lock must leave < cutoff_hz sub-bass bit-identical to un-warmed output"
        );

        // 2. Partials at >= cutoff_hz (both 100.0 Hz boundary and 440.0 Hz) saturate identically
        //    whether sub_clean.strength is 0.0 or 1.0.
        for &upper_hz in &[100.0, 440.0] {
            let upper_only = TonalLayer {
                tracks: vec![make_track(2, upper_hz, 0.7)],
            };
            let upper_unlocked = synthesize_tonal_layer_with_sub_clean(
                &upper_only,
                &grid,
                len,
                1,
                1.0,
                warmth,
                SubCleanLock::default(),
            );
            let upper_locked = synthesize_tonal_layer_with_sub_clean(
                &upper_only,
                &grid,
                len,
                1,
                1.0,
                warmth,
                SubCleanLock {
                    cutoff_hz: 100.0,
                    strength: 1.0,
                },
            );
            assert_eq!(
                upper_locked, upper_unlocked,
                ">= cutoff_hz partial ({upper_hz} Hz) must saturate identically at 100% Sub-Bass Lock"
            );
            let upper_clean = synthesize_tonal_layer_with_sub_clean(
                &upper_only,
                &grid,
                len,
                1,
                1.0,
                LayerWarmthState::default(),
                SubCleanLock::default(),
            );
            let max_diff = upper_locked[0]
                .iter()
                .zip(&upper_clean[0])
                .map(|(a, b)| (a - b).abs())
                .fold(0.0_f64, f64::max);
            assert!(
                max_diff > 1e-3,
                "expected >= cutoff_hz partial ({upper_hz} Hz) to saturate, max_diff={max_diff}"
            );
        }

        // 3. sub_clean.strength = 0.5 scales < cutoff_hz drive by 0.5.
        let half_locked = synthesize_tonal_layer_with_sub_clean(
            &sub_only,
            &grid,
            len,
            1,
            1.0,
            warmth,
            SubCleanLock {
                cutoff_hz: 100.0,
                strength: 0.5,
            },
        );
        let half_drive_warmth = LayerWarmthState {
            drive: warmth.drive * 0.5,
            asymmetry: warmth.asymmetry,
        };
        let half_drive_ref = synthesize_tonal_layer_with_sub_clean(
            &sub_only,
            &grid,
            len,
            1,
            1.0,
            half_drive_warmth,
            SubCleanLock::default(),
        );
        assert_eq!(
            half_locked, half_drive_ref,
            "sub_clean.strength = 0.5 must scale < cutoff_hz drive by 0.5"
        );

        // 4. PhaseCoherentSynthesizer::synthesize_with_stats_with_options honors SubCleanLock.
        let fb = CosineEarFilterbank::new(sr, 2048, 512, 48);
        let sub_anatomy = SoundAnatomy {
            sample_rate: sr,
            num_channels: 1,
            total_samples: len,
            grid: fb.grid().clone(),
            tonal: sub_only,
            transients: TransientLayer { events: vec![] },
            dust: DustLayer {
                num_frames: 20,
                orig_band_envelopes: vec![vec![vec![0.0; 20]; 48]],
                band_envelopes: vec![vec![vec![0.0; 20]; 48]],
                raw_residual: vec![vec![0.0; len]],
            },
            tonal_warmth: warmth,
            transient_warmth: LayerWarmthState::default(),
            dust_warmth: LayerWarmthState::default(),
        };
        let syn = PhaseCoherentSynthesizer::new();
        let res_locked = syn
            .synthesize_with_stats_with_options(
                &sub_anatomy,
                1.0,
                SynthesisOptions {
                    sub_clean: SubCleanLock {
                        cutoff_hz: 100.0,
                        strength: 1.0,
                    },
                    ..SynthesisOptions::default()
                },
                None,
            )
            .unwrap();
        assert_eq!(res_locked.audio.channels, un_warmed);
    }
}

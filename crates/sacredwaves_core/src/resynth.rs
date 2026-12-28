//! Phase-coherent tonal integration, unstretched transient placement, and OLA-stretched dust resynthesis.

use std::f64::consts::PI;

use crate::ear_space::{hz_from_erb, CosineEarFilterbank};
use crate::nonlinear_chamber::asymmetric_warmth;
use crate::types::{
    AudioBuffer, CoherentSynthesizer, DustLayer, EarFilterbank, EarGrid, LayerWarmthState,
    SoundAnatomy, TonalLayer, TransientLayer,
};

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
    if abs_x <= 0.99 {
        return x;
    }
    let headroom = 0.01;
    let compressed = 0.99 + headroom * ((abs_x - 0.99) / headroom).tanh();
    x.signum() * compressed
}

/// Synthesizes the tonal partial-track layer via sample-by-sample onset-locked phase integration.
/// Applies `asymmetric_warmth` to each individual partial waveform before summing across partials.
pub fn synthesize_tonal_layer(
    tonal: &TonalLayer,
    grid: &EarGrid,
    total_samples: usize,
    num_channels: usize,
    time_stretch: f64,
    warmth: LayerWarmthState,
) -> Vec<Vec<f64>> {
    let mut out = vec![vec![0.0; total_samples]; num_channels];
    if total_samples == 0 || num_channels == 0 {
        return out;
    }

    let sr = (grid.sample_rate.max(1)) as f64;
    let hop = (grid.hop_size.max(1)) as f64;
    let stretch = if time_stretch.is_finite() {
        time_stretch.max(0.05)
    } else {
        1.0
    };
    let nyquist = 0.5 * sr;
    let aa_start = 0.45 * sr;

    for track in &tonal.tracks {
        if track.channel >= num_channels || track.points.is_empty() {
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

        for n in start_sample..end_sample {
            let t_n = n as f64;
            while seg + 1 < pts.len() && (pts[seg + 1].frame as f64) * hop * stretch <= t_n {
                seg += 1;
            }

            let (erb_total, amp_total) = if seg + 1 < pts.len() {
                let p0 = &pts[seg];
                let p1 = &pts[seg + 1];
                let t0 = (p0.frame as f64) * hop * stretch;
                let t1 = (p1.frame as f64) * hop * stretch;
                let alpha = if t_n <= t0 || t1 <= t0 + 1e-12 {
                    0.0
                } else {
                    ((t_n - t0) / (t1 - t0)).clamp(0.0, 1.0)
                };
                let e0 = p0.erb_smooth + p0.erb_drift;
                let e1 = p1.erb_smooth + p1.erb_drift;
                let a0 = (p0.amp_smooth + p0.amp_drift).max(0.0);
                let a1 = (p1.amp_smooth + p1.amp_drift).max(0.0);
                (e0 + alpha * (e1 - e0), a0 + alpha * (a1 - a0))
            } else {
                let p = &pts[pts.len() - 1];
                (
                    p.erb_smooth + p.erb_drift,
                    (p.amp_smooth + p.amp_drift).max(0.0),
                )
            };

            let freq_hz = hz_from_erb(erb_total.max(0.0));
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
                let rel = n - start_sample;
                let rem = end_sample - 1 - n;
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
            let warped = asymmetric_warmth(warmth.drive, warmth.asymmetry, raw_sample);
            if warped.is_finite() {
                out[track.channel][n] += warped;
            }
            phase = integrate_phase(phase, freq_clamped, sr);
        }
    }

    out
}

/// Synthesizes localized transient events anchored at stretched `peak_sample` timestamps
/// with unstretched local attack waveforms. Applies `asymmetric_warmth` per event before summing.
pub fn synthesize_transient_layer(
    transients: &TransientLayer,
    total_samples: usize,
    num_channels: usize,
    time_stretch: f64,
    warmth: LayerWarmthState,
) -> Vec<Vec<f64>> {
    let mut out = vec![vec![0.0; total_samples]; num_channels];
    if total_samples == 0 || num_channels == 0 {
        return out;
    }

    let stretch = if time_stretch.is_finite() {
        time_stretch.max(0.05)
    } else {
        1.0
    };

    for event in &transients.events {
        if event.channel >= num_channels || event.local_waveform.is_empty() {
            continue;
        }
        let peak_sample_out = ((event.peak_sample as f64) * stretch).round() as isize;
        let half = (event.local_waveform.len() / 2) as isize;

        for (i, &sample) in event.local_waveform.iter().enumerate() {
            let pos = peak_sample_out + (i as isize - half);
            if pos >= 0 && (pos as usize) < total_samples {
                let warped = asymmetric_warmth(warmth.drive, warmth.asymmetry, sample);
                if warped.is_finite() {
                    out[event.channel][pos as usize] += warped;
                }
            }
        }
    }

    out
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

/// Deterministic Hann-windowed OLA grain time-stretcher (zero random phase, exact COLA normalization).
fn stretch_residual_ola(raw: &[f64], total_samples: usize, stretch: f64) -> Vec<f64> {
    if total_samples == 0 {
        return Vec::new();
    }
    if raw.is_empty() {
        return vec![0.0; total_samples];
    }

    let grain_len = 2048usize;
    let syn_hop = 512usize;

    let mut hann = Vec::with_capacity(grain_len);
    for i in 0..grain_len {
        let w = 0.5 * (1.0 - (2.0 * PI * (i as f64 + 0.5) / grain_len as f64).cos());
        hann.push(w);
    }

    let mut out = vec![0.0; total_samples];
    let mut norm = vec![0.0; total_samples];

    let num_grains = total_samples.div_ceil(syn_hop);
    for m in 0..num_grains {
        let out_start = m * syn_hop;
        let ana_start = ((out_start as f64) / stretch).round() as usize;

        for (i, &w) in hann.iter().enumerate() {
            let out_idx = out_start + i;
            if out_idx >= total_samples {
                break;
            }
            let ana_idx = reflect_index(ana_start + i, raw.len());
            let s = raw[ana_idx];
            if s.is_finite() {
                out[out_idx] += w * s;
                norm[out_idx] += w;
            }
        }
    }

    for n in 0..total_samples {
        if norm[n] > 1e-12 {
            out[n] /= norm[n];
        } else {
            out[n] = 0.0;
        }
    }

    out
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
/// per-band frame-domain envelope ratio shaping, applying `asymmetric_warmth` per sample.
pub fn synthesize_dust_layer(
    dust: &DustLayer,
    filterbank: &CosineEarFilterbank,
    total_samples: usize,
    time_stretch: f64,
    warmth: LayerWarmthState,
) -> Vec<Vec<f64>> {
    let num_channels = dust.raw_residual.len().max(dust.band_envelopes.len());
    let mut out = vec![vec![0.0; total_samples]; num_channels];
    if total_samples == 0 || num_channels == 0 {
        return out;
    }

    let grid = filterbank.grid();
    let num_bands = grid.num_bands;
    let hop = grid.hop_size.max(1);
    if num_bands == 0 {
        return out;
    }

    let stretch = if time_stretch.is_finite() {
        time_stretch.max(0.05)
    } else {
        1.0
    };
    let is_unity_stretch = (stretch - 1.0).abs() < 1e-9;

    let stretched_frames = ((dust.num_frames as f64) * stretch).round().max(1.0) as usize;
    let min_frames_for_len = total_samples.div_ceil(hop) + 2;
    let out_frames = if is_unity_stretch {
        dust.num_frames.max(min_frames_for_len)
    } else {
        stretched_frames.max(min_frames_for_len)
    };

    for (ch, ch_out) in out.iter_mut().enumerate() {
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
            stretch_residual_ola(raw, total_samples, stretch)
        };

        let orig_ch = dust.orig_band_envelopes.get(ch);
        let target_ch = dust.band_envelopes.get(ch);

        let mut ratio_gains = vec![vec![0.0; out_frames]; num_bands];
        let mut excite_gains = vec![vec![0.0; out_frames]; num_bands];
        let mut has_unseeded_excite = false;

        for b in 0..num_bands {
            let orig_band = orig_ch
                .and_then(|bands| bands.get(b))
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            let target_band = target_ch
                .and_then(|bands| bands.get(b))
                .map(|v| v.as_slice())
                .unwrap_or(&[]);

            for f in 0..out_frames {
                let orig = sample_envelope_linear(orig_band, f, stretch).max(0.0);
                let target = sample_envelope_linear(target_band, f, stretch).max(0.0);
                if orig > 1e-12 {
                    ratio_gains[b][f] = (target / orig).clamp(0.0, 16.0);
                } else if target > 1e-12 {
                    ratio_gains[b][f] = 0.0;
                    excite_gains[b][f] = target.clamp(0.0, 1.0);
                    has_unseeded_excite = true;
                } else {
                    ratio_gains[b][f] = 0.0;
                }
            }
        }

        // Ensure raw residual contains no non-finite values before filterbank shaping.
        for s in &mut stretched_residual {
            if !s.is_finite() {
                *s = 0.0;
            }
        }

        let mut shaped = filterbank.shape_bands_time(&stretched_residual, &ratio_gains);
        shaped.resize(total_samples, 0.0);

        if has_unseeded_excite {
            let seed = deterministic_shimmer_seed(ch, total_samples);
            let excited = filterbank.shape_bands_time(&seed, &excite_gains);
            let n_copy = excited.len().min(total_samples);
            for n in 0..n_copy {
                if excited[n].is_finite() {
                    shaped[n] += excited[n];
                }
            }
        }

        for (slot, &s_sh) in ch_out.iter_mut().zip(shaped.iter()) {
            let s = asymmetric_warmth(warmth.drive, warmth.asymmetry, s_sh);
            *slot = if s.is_finite() { s } else { 0.0 };
        }
    }

    out
}

#[derive(Clone, Debug, Default)]
pub struct PhaseCoherentSynthesizer;

impl PhaseCoherentSynthesizer {
    pub fn new() -> Self {
        Self
    }
}

impl CoherentSynthesizer for PhaseCoherentSynthesizer {
    fn synthesize(&self, anatomy: &SoundAnatomy, time_stretch: f64) -> AudioBuffer {
        let stretch = if time_stretch.is_finite() {
            time_stretch.max(0.05)
        } else {
            1.0
        };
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

        let y_tonal = synthesize_tonal_layer(
            &anatomy.tonal,
            &anatomy.grid,
            out_samples,
            num_channels,
            stretch,
            anatomy.tonal_warmth,
        );
        let y_transient = synthesize_transient_layer(
            &anatomy.transients,
            out_samples,
            num_channels,
            stretch,
            anatomy.transient_warmth,
        );
        let y_dust = synthesize_dust_layer(
            &anatomy.dust,
            &filterbank,
            out_samples,
            stretch,
            anatomy.dust_warmth,
        );

        let mut channels = vec![vec![0.0; out_samples]; num_channels];
        for (ch, ch_out) in channels.iter_mut().enumerate() {
            let t_ch = y_tonal.get(ch);
            let tr_ch = y_transient.get(ch);
            let d_ch = y_dust.get(ch);
            for (n, slot) in ch_out.iter_mut().enumerate() {
                let s_t = t_ch.and_then(|v| v.get(n)).copied().unwrap_or(0.0);
                let s_tr = tr_ch.and_then(|v| v.get(n)).copied().unwrap_or(0.0);
                let s_d = d_ch.and_then(|v| v.get(n)).copied().unwrap_or(0.0);
                let sum = s_t + s_tr + s_d;
                *slot = soft_ceiling(sum);
            }
        }

        AudioBuffer {
            sample_rate: anatomy.sample_rate,
            channels,
        }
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
            for n in (fade + 1)..(out_len - fade - 1) {
                let d2 = (y[0][n + 1] - 2.0 * y[0][n] + y[0][n - 1]).abs();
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
        // With positive asymmetry, asymmetric_warmth(x) + asymmetric_warmth(-x) != 0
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
    fn ola_stretch_preserves_constant_signal_and_soft_ceiling_bounds() {
        let raw = vec![0.42; 8192];
        for &stretch in &[0.75, 1.618] {
            let out_len = (raw.len() as f64 * stretch).round() as usize;
            let stretched = stretch_residual_ola(&raw, out_len, stretch);
            assert_eq!(stretched.len(), out_len);
            for &s in &stretched {
                assert!((s - 0.42).abs() < 1e-9, "got {s}");
            }
        }

        assert_eq!(soft_ceiling(0.99), 0.99);
        assert_eq!(soft_ceiling(-0.5), -0.5);
        assert!(soft_ceiling(50.0) <= 1.0 && soft_ceiling(50.0) > 0.99);
        assert!(soft_ceiling(-50.0) >= -1.0 && soft_ceiling(-50.0) < -0.99);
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
}

//! Perceptual descriptor extraction and Phase 1 macro-lens warps across tonal, transient, and dust morphologies.

use std::collections::BTreeMap;

use num_complex::Complex;
use rustfft::FftPlanner;

use crate::ear_space::{erb_from_hz, hz_from_erb, loudness_map};
use crate::psychoacoustics::plomp_levelt_roughness;
use crate::types::{
    AudioBuffer, DustLayer, EarGrid, ExtractedMacroProfile, LayerMask, MacroControls,
    MacroExtractor, SculptParams, SoundAnatomy, TonalLayer, TransientLayer,
};

/// Default perceptual telemetry extractor computing layer ratios, centroid, roughness, sub correlation, and histograms.
#[derive(Clone, Debug, Default)]
pub struct DefaultMacroExtractor;

impl DefaultMacroExtractor {
    /// Creates a new `DefaultMacroExtractor`.
    pub fn new() -> Self {
        Self
    }
}

fn nearest_band_index(band_center_erb: &[f64], erb: f64) -> usize {
    if band_center_erb.is_empty() {
        return 0;
    }
    let mut best_idx = 0usize;
    let mut best_dist = (band_center_erb[0] - erb).abs();
    for (idx, &center) in band_center_erb.iter().enumerate().skip(1) {
        let d = (center - erb).abs();
        if d < best_dist {
            best_dist = d;
            best_idx = idx;
        }
    }
    best_idx
}

impl MacroExtractor for DefaultMacroExtractor {
    fn extract_summary(&self, anatomy: &SoundAnatomy) -> ExtractedMacroProfile {
        let num_bands = anatomy.grid.num_bands;
        let hop = (anatomy.grid.hop_size.max(1)) as f64;
        let mut hist = vec![0.0; num_bands];

        let mut tonal_energy = 0.0;
        let mut sub_tonal_energy = 0.0;
        let mut drift_sq_weighted = 0.0;
        let mut drift_weight_sum = 0.0;

        // Track per-track peak amplitude for `significant_partial_count`.
        let mut track_peaks: Vec<f64> = Vec::with_capacity(anatomy.tonal.tracks.len());
        let mut global_peak_amp = 0.0_f64;

        // Group active partial points by (channel, frame) for roughness estimation.
        let mut frame_partials: BTreeMap<(usize, usize), Vec<(f64, f64)>> = BTreeMap::new();

        for track in &anatomy.tonal.tracks {
            let mut tr_peak = 0.0_f64;
            for pt in &track.points {
                let amp = (pt.amp_smooth + pt.amp_drift).max(0.0);
                tr_peak = tr_peak.max(amp);
                global_peak_amp = global_peak_amp.max(amp);
                let erb = (pt.erb_smooth + pt.erb_drift).max(0.0);
                let e = 0.5 * amp * amp * hop;
                tonal_energy += e;

                if num_bands > 0 {
                    let idx = nearest_band_index(&anatomy.grid.band_center_erb, erb);
                    hist[idx] += e;
                }

                if hz_from_erb(erb) < 100.0 {
                    sub_tonal_energy += e;
                }

                let w = amp * amp;
                drift_sq_weighted += w * pt.erb_drift * pt.erb_drift;
                drift_weight_sum += w;

                if amp > 1e-12 {
                    frame_partials
                        .entry((track.channel, pt.frame))
                        .or_default()
                        .push((erb, amp));
                }
            }
            track_peaks.push(tr_peak);
        }

        let significant_partial_count = if global_peak_amp > 1e-12 {
            let sig_thresh = 0.01 * global_peak_amp;
            track_peaks.iter().filter(|&&p| p >= sig_thresh).count()
        } else {
            0
        };

        let mut transient_energy = 0.0;
        let mut active_transient_events = 0usize;
        for ev in &anatomy.transients.events {
            let lw_e: f64 = ev.local_waveform.iter().map(|&s| s * s).sum();
            let be_sum: f64 = ev.band_energies.iter().map(|&x| x.max(0.0)).sum();
            let ev_e = if lw_e > 0.0 { lw_e } else { be_sum };
            if ev_e > 1e-18 {
                active_transient_events += 1;
            }
            transient_energy += ev_e;

            if num_bands > 0 && ev.band_energies.len() == num_bands && be_sum > 1e-18 {
                let scale = ev_e / be_sum;
                for (h, &be) in hist.iter_mut().zip(ev.band_energies.iter()) {
                    *h += be.max(0.0) * scale;
                }
            }
        }

        let mut orig_dust_env_energy = 0.0;
        for ch_bands in &anatomy.dust.orig_band_envelopes {
            for frames in ch_bands {
                orig_dust_env_energy += frames
                    .iter()
                    .map(|&v| {
                        let c = v.max(0.0);
                        c * c * hop
                    })
                    .sum::<f64>();
            }
        }

        let mut dust_env_energy = 0.0;
        for ch_bands in &anatomy.dust.band_envelopes {
            for (b, frames) in ch_bands.iter().enumerate() {
                let band_e: f64 = frames.iter().map(|&v| v.max(0.0) * v.max(0.0) * hop).sum();
                dust_env_energy += band_e;
                if b < num_bands {
                    hist[b] += band_e;
                }
            }
        }

        let dust_energy = if !anatomy.dust.raw_residual.is_empty() {
            let mut raw_dust_energy = 0.0;
            for ch_res in &anatomy.dust.raw_residual {
                raw_dust_energy += ch_res.iter().map(|&s| s * s).sum::<f64>();
            }
            if orig_dust_env_energy > 1e-18 {
                if dust_env_energy <= 1e-12 {
                    0.0
                } else {
                    raw_dust_energy * (dust_env_energy / orig_dust_env_energy)
                }
            } else {
                raw_dust_energy
            }
        } else {
            dust_env_energy
        };

        let total_energy = tonal_energy + transient_energy + dust_energy;
        let tonal_energy_ratio = if total_energy > 1e-18 {
            (tonal_energy / total_energy).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let transient_energy_ratio = if total_energy > 1e-18 {
            (transient_energy / total_energy).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let dust_energy_ratio = if total_energy > 1e-18 {
            (dust_energy / total_energy).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let hist_max = hist.iter().copied().fold(0.0_f64, f64::max);
        let band_loudness_histogram: Vec<f64> = if hist_max > 1e-18 {
            hist.iter()
                .map(|&v| loudness_map(9.0, (v / hist_max).clamp(0.0, 1.0)).clamp(0.0, 1.0))
                .collect()
        } else {
            vec![0.0; num_bands]
        };

        let hist_sum: f64 = hist.iter().sum();
        if hist_sum > 1e-18 {
            for v in &mut hist {
                *v /= hist_sum;
            }
        }

        let mut mean_erb_centroid = 0.0;
        let mut spectral_spread_erb = 0.0;
        if hist_sum > 1e-18 && anatomy.grid.band_center_erb.len() == num_bands {
            for (&h, &center) in hist.iter().zip(anatomy.grid.band_center_erb.iter()) {
                mean_erb_centroid += h * center;
            }
            let mut var = 0.0;
            for (&h, &center) in hist.iter().zip(anatomy.grid.band_center_erb.iter()) {
                let d = center - mean_erb_centroid;
                var += h * d * d;
            }
            spectral_spread_erb = var.max(0.0).sqrt();
        }
        let mean_centroid_hz = if hist_sum > 1e-18 {
            hz_from_erb(mean_erb_centroid)
        } else {
            0.0
        };

        let sub_bass_ratio = if hist_sum > 1e-18 && anatomy.grid.band_center_hz.len() == num_bands {
            let mut s = 0.0;
            for (&h, &hz) in hist.iter().zip(anatomy.grid.band_center_hz.iter()) {
                if hz < 100.0 {
                    s += h;
                }
            }
            s.clamp(0.0, 1.0)
        } else if total_energy > 1e-18 {
            (sub_tonal_energy / total_energy).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let duration_sec = (anatomy.total_samples as f64) / (anatomy.sample_rate.max(1) as f64);
        let transient_density_hz = if duration_sec > 0.0 {
            (active_transient_events as f64 / anatomy.num_channels.max(1) as f64) / duration_sec
        } else {
            0.0
        };

        let drift_volatility = if drift_weight_sum > 1e-18 {
            (drift_sq_weighted / drift_weight_sum).max(0.0).sqrt()
        } else {
            0.0
        };

        let mut rough_num = 0.0;
        let mut rough_den = 0.0;
        for pts in frame_partials.values() {
            if pts.len() < 2 {
                continue;
            }
            let amp_sum: f64 = pts.iter().map(|&(_, a)| a).sum();
            let frame_den = amp_sum * amp_sum;
            if frame_den <= 1e-18 {
                continue;
            }
            let mut pair_sum = 0.0;
            for (i, pi) in pts.iter().enumerate() {
                for pj in &pts[i + 1..] {
                    let delta_erb = (pi.0 - pj.0).abs();
                    let r = plomp_levelt_roughness(delta_erb);
                    pair_sum += 2.0 * pi.1 * pj.1 * r;
                }
            }
            rough_num += pair_sum;
            rough_den += frame_den;
        }
        let roughness_index = if rough_den > 1e-18 {
            (rough_num / rough_den).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let sub_lr_correlation = compute_sub_lr_correlation(anatomy, 100.0);

        ExtractedMacroProfile {
            tonal_energy_ratio,
            transient_density_hz,
            transient_energy_ratio,
            dust_energy_ratio,
            mean_erb_centroid,
            mean_centroid_hz,
            drift_volatility,
            roughness_index,
            sub_bass_ratio,
            spectral_spread_erb,
            band_energy_histogram: hist,
            band_loudness_histogram,
            significant_partial_count,
            sub_lr_correlation,
        }
    }
}

/// Computes stereo L/R correlation below `cutoff_hz` using tonal phasors and dust envelopes.
pub fn compute_sub_lr_correlation(anatomy: &SoundAnatomy, cutoff_hz: f64) -> f64 {
    if anatomy.num_channels < 2 || !cutoff_hz.is_finite() || cutoff_hz <= 0.0 {
        return 1.0;
    }

    let num_bands = anatomy.grid.num_bands;
    let mut sub_tonal_phasors: BTreeMap<(usize, usize), ([f64; 2], [f64; 2])> = BTreeMap::new();
    for track in &anatomy.tonal.tracks {
        if track.channel >= 2 {
            continue;
        }
        for pt in &track.points {
            let amp = (pt.amp_smooth + pt.amp_drift).max(0.0);
            if amp <= 1e-12 {
                continue;
            }
            let erb = (pt.erb_smooth + pt.erb_drift).max(0.0);
            if hz_from_erb(erb) < cutoff_hz {
                let b = if num_bands > 0 {
                    nearest_band_index(&anatomy.grid.band_center_erb, erb)
                } else {
                    0
                };
                let entry = sub_tonal_phasors
                    .entry((pt.frame, b))
                    .or_insert(([0.0; 2], [0.0; 2]));
                let (s, c) = pt.inst_phase.sin_cos();
                entry.0[track.channel] += amp * c;
                entry.1[track.channel] += amp * s;
            }
        }
    }

    let mut dot = 0.0_f64;
    let mut norm_l = 0.0_f64;
    let mut norm_r = 0.0_f64;
    for (re, im) in sub_tonal_phasors.values() {
        dot += re[0] * re[1] + im[0] * im[1];
        norm_l += re[0] * re[0] + im[0] * im[0];
        norm_r += re[1] * re[1] + im[1] * im[1];
    }
    if norm_l > 1e-18 && norm_r > 1e-18 {
        (dot / (norm_l * norm_r).sqrt()).clamp(-1.0, 1.0)
    } else if norm_l > 1e-18 || norm_r > 1e-18 {
        0.0
    } else if anatomy.dust.band_envelopes.len() >= 2 {
        let mut d_dot = 0.0_f64;
        let mut d_l = 0.0_f64;
        let mut d_r = 0.0_f64;
        let ch_l = &anatomy.dust.band_envelopes[0];
        let ch_r = &anatomy.dust.band_envelopes[1];
        for (b, (bl, br)) in ch_l.iter().zip(ch_r.iter()).enumerate() {
            let band_hz = anatomy
                .grid
                .band_center_hz
                .get(b)
                .copied()
                .or_else(|| anatomy.grid.band_center_erb.get(b).map(|&e| hz_from_erb(e)))
                .unwrap_or(1000.0);
            if band_hz < cutoff_hz {
                for (&vl, &vr) in bl.iter().zip(br.iter()) {
                    let al = vl.max(0.0);
                    let ar = vr.max(0.0);
                    d_dot += al * ar;
                    d_l += al * al;
                    d_r += ar * ar;
                }
            }
        }
        if d_l > 1e-18 && d_r > 1e-18 {
            (d_dot / (d_l * d_r).sqrt()).clamp(-1.0, 1.0)
        } else if d_l > 1e-18 || d_r > 1e-18 {
            0.0
        } else {
            1.0
        }
    } else {
        1.0
    }
}

/// Computes per-band L/R phasor correlation `[-1.0, 1.0]` and stereo energy weights across all ERB bands.
pub fn compute_band_lr_correlation_and_weights(
    anatomy: &SoundAnatomy,
    ir_band_energy_histogram: &[f64],
) -> (Vec<f64>, Vec<f64>) {
    let num_bands = anatomy.grid.num_bands;
    if num_bands == 0 {
        return (Vec::new(), Vec::new());
    }
    if anatomy.num_channels < 2 {
        let corr = vec![1.0; num_bands];
        let weight = (0..num_bands)
            .map(|b| {
                let v = ir_band_energy_histogram.get(b).copied().unwrap_or(0.0);
                if v.is_finite() && v > 0.0 {
                    v
                } else {
                    0.0
                }
            })
            .collect();
        return (corr, weight);
    }

    let mut band_phasors: BTreeMap<(usize, usize), ([f64; 2], [f64; 2])> = BTreeMap::new();
    for track in &anatomy.tonal.tracks {
        if track.channel >= 2 {
            continue;
        }
        for pt in &track.points {
            let amp = (pt.amp_smooth + pt.amp_drift).max(0.0);
            if amp <= 1e-12 {
                continue;
            }
            let erb = (pt.erb_smooth + pt.erb_drift).max(0.0);
            let b = nearest_band_index(&anatomy.grid.band_center_erb, erb);
            let entry = band_phasors
                .entry((pt.frame, b))
                .or_insert(([0.0; 2], [0.0; 2]));
            let (s, c) = pt.inst_phase.sin_cos();
            entry.0[track.channel] += amp * c;
            entry.1[track.channel] += amp * s;
        }
    }

    let mut dot = vec![0.0_f64; num_bands];
    let mut norm_l = vec![0.0_f64; num_bands];
    let mut norm_r = vec![0.0_f64; num_bands];
    for ((_, b), (re, im)) in &band_phasors {
        if *b < num_bands {
            dot[*b] += re[0] * re[1] + im[0] * im[1];
            norm_l[*b] += re[0] * re[0] + im[0] * im[0];
            norm_r[*b] += re[1] * re[1] + im[1] * im[1];
        }
    }

    if anatomy.dust.band_envelopes.len() >= 2 {
        let ch_l = &anatomy.dust.band_envelopes[0];
        let ch_r = &anatomy.dust.band_envelopes[1];
        for ((b_dot, (b_l, b_r)), (bl, br)) in dot
            .iter_mut()
            .zip(norm_l.iter_mut().zip(norm_r.iter_mut()))
            .zip(ch_l.iter().zip(ch_r.iter()))
        {
            if *b_l <= 1e-18 && *b_r <= 1e-18 {
                let mut d_dot = 0.0_f64;
                let mut d_l = 0.0_f64;
                let mut d_r = 0.0_f64;
                for (&vl, &vr) in bl.iter().zip(br.iter()) {
                    let al = vl.max(0.0);
                    let ar = vr.max(0.0);
                    d_dot += al * ar;
                    d_l += al * al;
                    d_r += ar * ar;
                }
                *b_dot = d_dot;
                *b_l = d_l;
                *b_r = d_r;
            }
        }
    }

    let mut corr = Vec::with_capacity(num_bands);
    let mut weight = Vec::with_capacity(num_bands);
    for ((&d, &l), &r) in dot.iter().zip(norm_l.iter()).zip(norm_r.iter()) {
        let c = if l > 1e-18 && r > 1e-18 {
            (d / (l * r).sqrt()).clamp(-1.0, 1.0)
        } else if l > 1e-18 || r > 1e-18 {
            0.0
        } else {
            1.0
        };
        let w = if l > 1e-18 && r > 1e-18 {
            (l * r).sqrt()
        } else if l > 1e-18 || r > 1e-18 {
            0.5 * (l + r)
        } else {
            0.0
        };
        corr.push(c);
        weight.push(w);
    }
    (corr, weight)
}

/// Computes an STFT-based ERB band energy histogram of `rendered` normalized to `rendered / dry` mean-square energy.
pub fn compute_pcm_band_energy_histogram(
    dry: &AudioBuffer,
    rendered: &AudioBuffer,
    grid: &EarGrid,
) -> Vec<f64> {
    let num_bands = grid.num_bands.max(1);
    let mut dry_sum_sq = 0.0_f64;
    let mut dry_count = 0usize;
    for ch in &dry.channels {
        for &s in ch {
            if s.is_finite() {
                dry_sum_sq += s * s;
            }
            dry_count += 1;
        }
    }
    let dry_ms = if dry_count > 0 {
        (dry_sum_sq / dry_count as f64).max(1e-18)
    } else {
        1e-18
    };

    let mut out_sum_sq = 0.0_f64;
    let mut out_count = 0usize;
    for ch in &rendered.channels {
        for &s in ch {
            if s.is_finite() {
                out_sum_sq += s * s;
            }
            out_count += 1;
        }
    }
    let out_ms = if out_count > 0 {
        out_sum_sq / out_count as f64
    } else {
        0.0
    };
    if out_ms <= 1e-24 || rendered.channels.is_empty() {
        return vec![0.0; num_bands];
    }

    let fft_size = grid.fft_size.max(4);
    let hop_size = grid.hop_size.clamp(1, fft_size - 1);
    let num_bins = fft_size / 2 + 1;
    let half_bins = fft_size / 2;
    let has_nyquist = fft_size % 2 == 0;

    let window: Vec<f64> = (0..fft_size)
        .map(|n| 0.5 * (1.0 - (2.0 * std::f64::consts::PI * (n as f64) / (fft_size as f64)).cos()))
        .collect();
    let win_sq_sum = window.iter().map(|w| w * w).sum::<f64>().max(1e-12);
    let norm = 1.0 / (fft_size as f64 * win_sq_sum);

    let mut planner = FftPlanner::<f64>::new();
    let fft_forward = planner.plan_fft_forward(fft_size);
    let mut fft_buf = vec![Complex::new(0.0_f64, 0.0_f64); fft_size];
    let mut band_sums = vec![0.0_f64; num_bands];
    let has_weights = grid.band_weights.len() == num_bands && !grid.band_weights.is_empty();

    for ch in &rendered.channels {
        if ch.is_empty() {
            continue;
        }
        let num_frames = ch.len().div_ceil(hop_size);
        for f in 0..num_frames {
            let start = f * hop_size;
            for (n, (slot, &win)) in fft_buf.iter_mut().zip(window.iter()).enumerate() {
                let s = ch.get(start + n).copied().unwrap_or(0.0);
                let clean = if s.is_finite() { s } else { 0.0 };
                *slot = Complex::new(clean * win, 0.0);
            }
            fft_forward.process(&mut fft_buf);

            if has_weights {
                for (b, weights) in grid.band_weights.iter().enumerate() {
                    let bins = weights.len().min(num_bins);
                    let mut e = 0.0_f64;
                    for (k, &w) in weights[..bins].iter().enumerate() {
                        if w > 0.0 {
                            let mult = if k == 0 || (has_nyquist && k == half_bins) {
                                1.0
                            } else {
                                2.0
                            };
                            e += w * fft_buf[k].norm_sqr() * mult * norm;
                        }
                    }
                    band_sums[b] += e;
                }
            } else {
                let bins_per_band = (num_bins / num_bands).max(1);
                for (b, slot) in band_sums.iter_mut().enumerate() {
                    let k0 = b * bins_per_band;
                    let k1 = ((b + 1) * bins_per_band).min(num_bins);
                    let mut e = 0.0_f64;
                    for (k, bin) in fft_buf.iter().enumerate().take(k1).skip(k0) {
                        let mult = if k == 0 || (has_nyquist && k == half_bins) {
                            1.0
                        } else {
                            2.0
                        };
                        e += bin.norm_sqr() * mult * norm;
                    }
                    *slot += e;
                }
            }
        }
    }

    let total_band_e: f64 = band_sums.iter().sum();
    if total_band_e > 1e-24 {
        let ratio_scale = (out_ms / dry_ms) / total_band_e;
        band_sums
            .into_iter()
            .map(|v| (v * ratio_scale).max(0.0))
            .collect()
    } else {
        vec![0.0; num_bands]
    }
}

/// Computes unnormalized per-layer `[tonal, transients, dust]` ERB band energy histograms from `anatomy` IR data.
pub fn compute_raw_layer_histograms(anatomy: &SoundAnatomy, mask: LayerMask) -> [Vec<f64>; 3] {
    let num_bands = anatomy.grid.num_bands.max(1);
    let hop = anatomy.grid.hop_size.max(1) as f64;
    let mut tonal_hist = vec![0.0_f64; num_bands];
    let mut trans_hist = vec![0.0_f64; num_bands];
    let mut dust_hist = vec![0.0_f64; num_bands];

    if mask.tonal {
        for track in &anatomy.tonal.tracks {
            for pt in &track.points {
                let amp = (pt.amp_smooth + pt.amp_drift).max(0.0);
                let erb = (pt.erb_smooth + pt.erb_drift).max(0.0);
                let e = 0.5 * amp * amp * hop;
                let b = nearest_band_index(&anatomy.grid.band_center_erb, erb);
                tonal_hist[b] += e;
            }
        }
    }

    if mask.transients {
        for ev in &anatomy.transients.events {
            let lw_e: f64 = ev.local_waveform.iter().map(|&s| s * s).sum();
            let be_sum: f64 = ev.band_energies.iter().map(|&x| x.max(0.0)).sum();
            let ev_e = if lw_e > 0.0 { lw_e } else { be_sum };
            if ev.band_energies.len() == num_bands && be_sum > 1e-18 {
                let scale = ev_e / be_sum;
                for (h, &be) in trans_hist.iter_mut().zip(ev.band_energies.iter()) {
                    *h += be.max(0.0) * scale;
                }
            }
        }
    }

    if mask.dust {
        let mut orig_dust_env_energy = 0.0;
        for ch_bands in &anatomy.dust.orig_band_envelopes {
            for frames in ch_bands {
                orig_dust_env_energy += frames
                    .iter()
                    .map(|&v| {
                        let c = v.max(0.0);
                        c * c * hop
                    })
                    .sum::<f64>();
            }
        }
        let mut dust_env_energy = 0.0;
        for ch_bands in &anatomy.dust.band_envelopes {
            for (b, frames) in ch_bands.iter().enumerate() {
                let band_e: f64 = frames.iter().map(|&v| v.max(0.0) * v.max(0.0) * hop).sum();
                dust_env_energy += band_e;
                if b < num_bands {
                    dust_hist[b] += band_e;
                }
            }
        }
        if !anatomy.dust.raw_residual.is_empty() && orig_dust_env_energy > 1e-18 {
            let mut raw_dust_energy = 0.0;
            for ch_res in &anatomy.dust.raw_residual {
                raw_dust_energy += ch_res.iter().map(|&s| s * s).sum::<f64>();
            }
            let target_dust_energy = if dust_env_energy <= 1e-12 {
                0.0
            } else {
                raw_dust_energy * (dust_env_energy / orig_dust_env_energy)
            };
            if dust_env_energy > 1e-18 {
                let scale = target_dust_energy / dust_env_energy;
                for v in &mut dust_hist {
                    *v *= scale;
                }
            }
        }
    }

    [tonal_hist, trans_hist, dust_hist]
}

/// Computes Parseval-normalized per-layer `[tonal, transients, dust]` ERB band energy histograms summing to `1.0` when non-silent.
pub fn compute_ir_layer_histograms(anatomy: &SoundAnatomy, mask: LayerMask) -> [Vec<f64>; 3] {
    let [mut tonal, mut transients, mut dust] = compute_raw_layer_histograms(anatomy, mask);
    let total_e: f64 =
        tonal.iter().sum::<f64>() + transients.iter().sum::<f64>() + dust.iter().sum::<f64>();
    if total_e > 1e-18 {
        for v in &mut tonal {
            *v /= total_e;
        }
        for v in &mut transients {
            *v /= total_e;
        }
        for v in &mut dust {
            *v /= total_e;
        }
    }
    [tonal, transients, dust]
}

/// Scales a raw layer histogram (or `fallback` if `raw` is silent) to sum to `target_sum`.
pub fn scale_layer_histogram(raw: &[f64], fallback: &[f64], target_sum: f64) -> Vec<f64> {
    if !target_sum.is_finite() || target_sum <= 1e-24 {
        return vec![0.0; raw.len().max(fallback.len())];
    }
    let raw_sum: f64 = raw.iter().sum();
    if raw_sum > 1e-18 {
        let scale = target_sum / raw_sum;
        return raw.iter().map(|&v| (v * scale).max(0.0)).collect();
    }
    let fb_sum: f64 = fallback.iter().sum();
    if fb_sum > 1e-18 {
        let scale = target_sum / fb_sum;
        return fallback.iter().map(|&v| (v * scale).max(0.0)).collect();
    }
    vec![0.0; raw.len().max(fallback.len())]
}

/// Unified time-domain PCM macro telemetry alongside the underlying Parseval-IR profile.
#[derive(Clone, Debug)]
pub struct PcmMacroTelemetry {
    /// Time-domain PCM perceptual macro profile aligned with synthesized layer energies.
    pub profile: ExtractedMacroProfile,
    /// Parseval-IR perceptual macro profile computed directly from `SoundAnatomy`.
    pub ir_profile: ExtractedMacroProfile,
    /// Normalized PCM ERB band energy histogram (identical to `profile.band_energy_histogram`).
    pub band_energy_histogram: Vec<f64>,
    /// Per-layer `[tonal, transients, dust]` ERB band energy histograms scaled to PCM layer ratios.
    pub layer_histograms: [Vec<f64>; 3],
    /// Normalized layer energy ratios and roughness `[r_tonal, r_transients, r_dust, roughness]`.
    pub ratios: [f64; 4],
    /// Scalar telemetry `[centroid_erb, spread_erb, drift_volatility, sub_bass_ratio, transient_density_hz, sub_lr_correlation]`.
    pub scalars: [f64; 6],
}

/// Computes unified time-domain PCM macro telemetry and scaled per-layer histograms from `dry`, `rendered`, and `sculpted`.
pub fn compute_pcm_macro_telemetry(
    dry: &AudioBuffer,
    rendered: &AudioBuffer,
    sculpted: &SoundAnatomy,
    params: &SculptParams,
    mask: LayerMask,
    layer_energies: &[f64; 3],
) -> PcmMacroTelemetry {
    let masked_owned;
    let active_anatomy: &SoundAnatomy = if mask == LayerMask::default() {
        sculpted
    } else {
        masked_owned = SoundAnatomy {
            sample_rate: sculpted.sample_rate,
            num_channels: sculpted.num_channels,
            total_samples: sculpted.total_samples,
            grid: sculpted.grid.clone(),
            tonal: if mask.tonal {
                sculpted.tonal.clone()
            } else {
                TonalLayer { tracks: Vec::new() }
            },
            transients: if mask.transients {
                sculpted.transients.clone()
            } else {
                TransientLayer { events: Vec::new() }
            },
            dust: if mask.dust {
                sculpted.dust.clone()
            } else {
                DustLayer {
                    num_frames: 0,
                    orig_band_envelopes: Vec::new(),
                    band_envelopes: Vec::new(),
                    raw_residual: Vec::new(),
                }
            },
            tonal_warmth: sculpted.tonal_warmth,
            transient_warmth: sculpted.transient_warmth,
            dust_warmth: sculpted.dust_warmth,
        };
        &masked_owned
    };
    let ir_profile = DefaultMacroExtractor::new().extract_summary(active_anatomy);

    let hist = compute_pcm_band_energy_histogram(dry, rendered, &sculpted.grid);

    let e_sum = layer_energies.iter().copied().sum::<f64>();
    let (r_tonal, r_trans, r_dust) = if e_sum > 1e-18 {
        (
            (layer_energies[0] / e_sum).clamp(0.0, 1.0),
            (layer_energies[1] / e_sum).clamp(0.0, 1.0),
            (layer_energies[2] / e_sum).clamp(0.0, 1.0),
        )
    } else {
        (0.0, 0.0, 0.0)
    };
    let roughness = if mask.tonal && ir_profile.roughness_index.is_finite() {
        ir_profile.roughness_index.clamp(0.0, 1.0)
    } else {
        0.0
    };

    let hist_sum: f64 = hist.iter().sum();
    let [raw_tonal, raw_trans, raw_dust] = compute_raw_layer_histograms(sculpted, mask);
    let layer_histograms = [
        scale_layer_histogram(&raw_tonal, &hist, r_tonal * hist_sum),
        scale_layer_histogram(&raw_trans, &hist, r_trans * hist_sum),
        scale_layer_histogram(&raw_dust, &hist, r_dust * hist_sum),
    ];

    let active_cutoff = if params.psycho.sub_clean_cutoff_hz.is_finite()
        && params.psycho.sub_clean_cutoff_hz > 0.0
    {
        params.psycho.sub_clean_cutoff_hz
    } else {
        100.0
    };
    let (centroid_erb, spread_erb, sub_bass_ratio) =
        if hist_sum > 1e-18 && sculpted.grid.band_center_erb.len() == hist.len() {
            let mut centroid = 0.0_f64;
            for (&h, &e) in hist.iter().zip(sculpted.grid.band_center_erb.iter()) {
                centroid += (h / hist_sum) * e;
            }
            let mut var = 0.0_f64;
            for (&h, &e) in hist.iter().zip(sculpted.grid.band_center_erb.iter()) {
                let d = e - centroid;
                var += (h / hist_sum) * d * d;
            }
            let sub = if sculpted.grid.band_center_hz.len() == hist.len() {
                hist.iter()
                    .zip(sculpted.grid.band_center_hz.iter())
                    .filter(|(_, &hz)| hz < active_cutoff)
                    .map(|(&h, _)| h / hist_sum)
                    .sum::<f64>()
                    .clamp(0.0, 1.0)
            } else {
                ir_profile.sub_bass_ratio
            };
            (centroid, var.max(0.0).sqrt(), sub)
        } else {
            (0.0, 0.0, 0.0)
        };

    let drift_volatility = if mask.tonal {
        ir_profile.drift_volatility
    } else {
        0.0
    };
    let out_dur = rendered.duration_sec();
    let transient_density_hz =
        if mask.transients && params.macros.hit_punch > 1e-12 && out_dur > 0.0 {
            let active_events = sculpted
                .transients
                .events
                .iter()
                .filter(|ev| {
                    ev.local_waveform.iter().map(|s| s * s).sum::<f64>() > 1e-18
                        || ev.band_energies.iter().any(|&x| x > 1e-18)
                })
                .count();
            (active_events as f64 / sculpted.num_channels.max(1) as f64) / out_dur
        } else {
            0.0
        };
    let raw_sub_lr = compute_sub_lr_correlation(active_anatomy, active_cutoff);
    let sub_lr_corr = if raw_sub_lr.is_finite() {
        raw_sub_lr.clamp(-1.0, 1.0)
    } else {
        1.0
    };

    let hist_max = hist.iter().copied().fold(0.0_f64, f64::max);
    let band_loudness_histogram = if hist_max > 1e-18 {
        hist.iter()
            .map(|&v| loudness_map(9.0, (v / hist_max).clamp(0.0, 1.0)).clamp(0.0, 1.0))
            .collect()
    } else {
        vec![0.0; hist.len()]
    };
    let mean_centroid_hz = if hist_sum > 1e-18 {
        hz_from_erb(centroid_erb)
    } else {
        0.0
    };
    let profile = ExtractedMacroProfile {
        tonal_energy_ratio: r_tonal,
        transient_density_hz,
        transient_energy_ratio: r_trans,
        dust_energy_ratio: r_dust,
        mean_erb_centroid: centroid_erb,
        mean_centroid_hz,
        drift_volatility,
        roughness_index: roughness,
        sub_bass_ratio,
        spectral_spread_erb: spread_erb,
        band_energy_histogram: hist.clone(),
        band_loudness_histogram,
        significant_partial_count: ir_profile.significant_partial_count,
        sub_lr_correlation: sub_lr_corr,
    };

    PcmMacroTelemetry {
        profile,
        ir_profile,
        band_energy_histogram: hist,
        layer_histograms,
        ratios: [r_tonal, r_trans, r_dust, roughness],
        scalars: [
            centroid_erb,
            spread_erb,
            drift_volatility,
            sub_bass_ratio,
            transient_density_hz,
            sub_lr_corr,
        ],
    }
}

/// Applies Phase 1 macro warps directly inside `SoundAnatomy`.
pub fn apply_phase1_macros(
    anatomy: &SoundAnatomy,
    macros: &MacroControls,
    sub_clean_cutoff_hz: f64,
    effective_sub_clean: f64,
    extreme_physics: bool,
) -> SoundAnatomy {
    let is_identity = macros.pitch_shift_erb == 0.0
        && macros.pitch_shift_semitones == 0.0
        && macros.dispersion_stretch == 1.0
        && macros.tone_body_tilt == 0.0
        && macros.micro_drift_scale == 1.0
        && macros.hit_punch == 1.0
        && macros.tonal_mix == 1.0
        && macros.dust_mix == 1.0;

    if is_identity {
        return anatomy.clone();
    }

    let (
        max_pitch,
        max_semitones,
        min_disp,
        max_disp,
        max_tilt,
        max_drift,
        max_punch,
        max_tonal,
        max_dust,
    ) = if extreme_physics {
        (24.0, 48.0, 0.05, 8.0, 3.0, 10.0, 8.0, 6.0, 6.0)
    } else {
        (12.0, 24.0, 0.25, 3.0, 1.0, 3.0, 3.0, 2.0, 2.5)
    };

    let pitch_shift = if macros.pitch_shift_erb.is_finite() {
        macros.pitch_shift_erb.clamp(-max_pitch, max_pitch)
    } else {
        0.0
    };
    let pitch_semitones = if macros.pitch_shift_semitones.is_finite() {
        macros
            .pitch_shift_semitones
            .clamp(-max_semitones, max_semitones)
    } else {
        0.0
    };
    let dispersion = if macros.dispersion_stretch.is_finite() {
        macros.dispersion_stretch.clamp(min_disp, max_disp)
    } else {
        1.0
    };
    let tilt = if macros.tone_body_tilt.is_finite() {
        macros.tone_body_tilt.clamp(-max_tilt, max_tilt)
    } else {
        0.0
    };
    let drift_scale = if macros.micro_drift_scale.is_finite() {
        macros.micro_drift_scale.clamp(0.0, max_drift)
    } else {
        1.0
    };
    let hit_punch = if macros.hit_punch.is_finite() {
        macros.hit_punch.clamp(0.0, max_punch)
    } else {
        1.0
    };
    let tonal_mix = if macros.tonal_mix.is_finite() {
        macros.tonal_mix.clamp(0.0, max_tonal)
    } else {
        1.0
    };
    let dust_mix = if macros.dust_mix.is_finite() {
        macros.dust_mix.clamp(0.0, max_dust)
    } else {
        1.0
    };

    let sub_clean = if effective_sub_clean.is_finite() {
        effective_sub_clean.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cutoff_hz = if sub_clean_cutoff_hz.is_finite() {
        sub_clean_cutoff_hz.max(0.0)
    } else {
        100.0
    };

    let mut out = anatomy.clone();

    // Precompute stabilized lowest-partial ERB anchor E_0 per (channel, frame) for dispersion_stretch.
    // Ignores ultra-faint <= -60 dB tails relative to frame peak, then applies a 5-frame moving average
    // strictly over active frames present in each channel. When `sub_clean > 0.0`, prefer anchoring `E_0`
    // at or above `cutoff_hz` (falling back to any active partial only when no upper partial exists).
    let do_dispersion = (dispersion - 1.0).abs() > 1e-12;
    let mut smoothed_e0: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    let mut min_erb_fallback: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    if do_dispersion {
        let mut frame_peak_amp: BTreeMap<(usize, usize), f64> = BTreeMap::new();
        let mut min_erb_any: BTreeMap<(usize, usize), f64> = BTreeMap::new();
        let mut min_erb_upper: BTreeMap<(usize, usize), f64> = BTreeMap::new();
        for track in &anatomy.tonal.tracks {
            for pt in &track.points {
                let key = (track.channel, pt.frame);
                let amp = (pt.amp_smooth + pt.amp_drift).max(0.0);
                frame_peak_amp
                    .entry(key)
                    .and_modify(|p| {
                        if amp > *p {
                            *p = amp;
                        }
                    })
                    .or_insert(amp);
                min_erb_any
                    .entry(key)
                    .and_modify(|e| {
                        if pt.erb_smooth < *e {
                            *e = pt.erb_smooth;
                        }
                    })
                    .or_insert(pt.erb_smooth);
                if sub_clean > 0.0 && hz_from_erb(pt.erb_smooth.max(0.0)) >= cutoff_hz {
                    min_erb_upper
                        .entry(key)
                        .and_modify(|e| {
                            if pt.erb_smooth < *e {
                                *e = pt.erb_smooth;
                            }
                        })
                        .or_insert(pt.erb_smooth);
                }
            }
        }
        for (key, e_any) in min_erb_any {
            let chosen = min_erb_upper.get(&key).copied().unwrap_or(e_any);
            min_erb_fallback.insert(key, chosen);
        }

        let mut raw_e0_any: BTreeMap<usize, BTreeMap<usize, f64>> = BTreeMap::new();
        let mut raw_e0_upper: BTreeMap<usize, BTreeMap<usize, f64>> = BTreeMap::new();
        for track in &anatomy.tonal.tracks {
            for pt in &track.points {
                let key = (track.channel, pt.frame);
                let amp = (pt.amp_smooth + pt.amp_drift).max(0.0);
                let peak = frame_peak_amp.get(&key).copied().unwrap_or(0.0);
                if amp > 1e-9 && amp > 1e-3 * peak {
                    raw_e0_any
                        .entry(track.channel)
                        .or_default()
                        .entry(pt.frame)
                        .and_modify(|e| {
                            if pt.erb_smooth < *e {
                                *e = pt.erb_smooth;
                            }
                        })
                        .or_insert(pt.erb_smooth);
                    if sub_clean > 0.0 && hz_from_erb(pt.erb_smooth.max(0.0)) >= cutoff_hz {
                        raw_e0_upper
                            .entry(track.channel)
                            .or_default()
                            .entry(pt.frame)
                            .and_modify(|e| {
                                if pt.erb_smooth < *e {
                                    *e = pt.erb_smooth;
                                }
                            })
                            .or_insert(pt.erb_smooth);
                    }
                }
            }
        }

        for (ch, frame_map_any) in raw_e0_any {
            let upper_map = raw_e0_upper.get(&ch);
            let active_frames: Vec<(usize, f64)> = frame_map_any
                .into_iter()
                .map(|(frame, e_any)| {
                    let chosen = upper_map
                        .and_then(|m| m.get(&frame).copied())
                        .unwrap_or(e_any);
                    (frame, chosen)
                })
                .collect();
            let len = active_frames.len();
            for (idx, &(frame, _)) in active_frames.iter().enumerate() {
                let lo = idx.saturating_sub(2);
                let hi = (idx + 2).min(len - 1);
                let sum: f64 = active_frames[lo..=hi].iter().map(|&(_, e)| e).sum();
                let avg = sum / ((hi - lo + 1) as f64);
                smoothed_e0.insert((ch, frame), avg);
            }
        }
    }

    let erb_pivot = erb_from_hz(1000.0);
    let do_tilt = tilt.abs() > 1e-12;
    let do_semitones = pitch_semitones.abs() > 1e-12;

    for track in &mut out.tonal.tracks {
        let ch = track.channel;
        for pt in &mut track.points {
            let orig_hz = hz_from_erb(pt.erb_smooth.max(0.0));
            let sub_factor = if orig_hz < cutoff_hz {
                1.0 - sub_clean
            } else {
                1.0
            };

            let mut new_erb = pt.erb_smooth;
            if do_dispersion {
                let key = (ch, pt.frame);
                if let Some(&e0) = smoothed_e0.get(&key).or_else(|| min_erb_fallback.get(&key)) {
                    let eff_disp = 1.0 + (dispersion - 1.0) * sub_factor;
                    new_erb = e0 + eff_disp * (new_erb - e0);
                }
            }

            if pitch_shift.abs() > 1e-12 {
                new_erb += pitch_shift * sub_factor;
            }
            if do_semitones {
                let hz = hz_from_erb(new_erb.max(0.0))
                    * 2.0_f64.powf((pitch_semitones * sub_factor) / 12.0);
                new_erb = erb_from_hz(hz);
            }
            pt.erb_smooth = new_erb.max(0.0);

            if (drift_scale - 1.0).abs() > 1e-12 {
                pt.erb_drift *= drift_scale;
                pt.amp_drift *= drift_scale;
            }

            let tilt_gain = if do_tilt {
                let norm_offset = (pt.erb_smooth - erb_pivot) / 15.0;
                let eff_tilt = tilt * sub_factor;
                2.0_f64.powf((eff_tilt * norm_offset).clamp(-4.0, 4.0))
            } else {
                1.0
            };
            let amp_scale = tonal_mix * tilt_gain;
            if (amp_scale - 1.0).abs() > 1e-12 {
                pt.amp_smooth = (pt.amp_smooth * amp_scale).max(0.0);
                pt.amp_drift *= amp_scale;
            }
        }
    }

    if (hit_punch - 1.0).abs() > 1e-12 {
        for ev in &mut out.transients.events {
            for s in &mut ev.local_waveform {
                *s *= hit_punch;
            }
            for e in &mut ev.band_energies {
                *e = (*e * hit_punch).max(0.0);
            }
        }
    }

    let num_bands = out.grid.num_bands;
    for ch_bands in &mut out.dust.band_envelopes {
        for (b, band_frames) in ch_bands.iter_mut().enumerate() {
            let band_erb = if b < out.grid.band_center_erb.len() {
                out.grid.band_center_erb[b]
            } else if num_bands > 0 {
                let frac = (b as f64) / (num_bands.max(1) as f64);
                frac * 38.0
            } else {
                0.0
            };
            let band_hz = if b < out.grid.band_center_hz.len() {
                out.grid.band_center_hz[b]
            } else {
                hz_from_erb(band_erb.max(0.0))
            };
            let band_sub_factor = if band_hz < cutoff_hz {
                1.0 - sub_clean
            } else {
                1.0
            };
            let tilt_gain = if do_tilt && num_bands > 0 {
                let norm_offset = (band_erb - erb_pivot) / 15.0;
                let eff_tilt = tilt * band_sub_factor;
                2.0_f64.powf((eff_tilt * norm_offset).clamp(-4.0, 4.0))
            } else {
                1.0
            };
            let scale = dust_mix * tilt_gain;
            if (scale - 1.0).abs() > 1e-12 {
                for v in band_frames {
                    *v = (*v * scale).max(0.0);
                }
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{
        DustLayer, EarGrid, LayerWarmthState, PartialPoint, PartialTrack, TonalLayer,
        TransientEvent, TransientLayer,
    };

    fn sample_anatomy() -> SoundAnatomy {
        let band_center_hz = vec![55.0, 220.0, 440.0, 1000.0, 4000.0];
        let band_center_erb: Vec<f64> = band_center_hz.iter().map(|&f| erb_from_hz(f)).collect();
        let grid = EarGrid {
            sample_rate: 44100,
            fft_size: 2048,
            hop_size: 512,
            num_bands: 5,
            band_center_erb,
            band_center_hz,
            band_bandwidth_hz: vec![25.0, 45.0, 70.0, 130.0, 450.0],
            band_weights: vec![],
        };
        let erb_55 = erb_from_hz(55.0);
        let erb_440 = erb_from_hz(440.0);
        SoundAnatomy {
            sample_rate: 44100,
            num_channels: 1,
            total_samples: 44100,
            grid,
            tonal: TonalLayer {
                tracks: vec![
                    PartialTrack {
                        id: 1,
                        channel: 0,
                        onset_frame: 0,
                        onset_phase: 0.0,
                        points: vec![
                            PartialPoint {
                                frame: 0,
                                erb_smooth: erb_55,
                                erb_drift: 0.02,
                                amp_smooth: 0.6,
                                amp_drift: 0.01,
                                inst_phase: 0.0,
                            },
                            PartialPoint {
                                frame: 1,
                                erb_smooth: erb_55,
                                erb_drift: -0.02,
                                amp_smooth: 0.6,
                                amp_drift: -0.01,
                                inst_phase: 0.1,
                            },
                        ],
                    },
                    PartialTrack {
                        id: 2,
                        channel: 0,
                        onset_frame: 0,
                        onset_phase: 0.0,
                        points: vec![
                            PartialPoint {
                                frame: 0,
                                erb_smooth: erb_440,
                                erb_drift: 0.05,
                                amp_smooth: 0.4,
                                amp_drift: 0.02,
                                inst_phase: 0.0,
                            },
                            PartialPoint {
                                frame: 1,
                                erb_smooth: erb_440,
                                erb_drift: -0.05,
                                amp_smooth: 0.4,
                                amp_drift: -0.02,
                                inst_phase: 0.2,
                            },
                        ],
                    },
                ],
            },
            transients: TransientLayer {
                events: vec![TransientEvent {
                    id: 1,
                    channel: 0,
                    peak_sample: 1000,
                    frame_index: 2,
                    duration_samples: 4,
                    band_energies: vec![0.1, 0.2, 0.3, 0.2, 0.2],
                    local_waveform: vec![0.2, 0.8, -0.3, 0.1],
                }],
            },
            dust: DustLayer {
                num_frames: 2,
                orig_band_envelopes: vec![vec![vec![0.1, 0.1]; 5]],
                band_envelopes: vec![vec![vec![0.1, 0.1]; 5]],
                raw_residual: vec![vec![0.05; 100]],
            },
            tonal_warmth: LayerWarmthState::default(),
            transient_warmth: LayerWarmthState::default(),
            dust_warmth: LayerWarmthState::default(),
        }
    }

    #[test]
    fn identity_macros_is_exact_noop() {
        let a = sample_anatomy();
        let macros = MacroControls {
            time_stretch: 2.0, // time_stretch is passed to synthesizer, not Phase 1 anatomy warp
            ..Default::default()
        };
        let b = apply_phase1_macros(&a, &macros, 100.0, 1.0, false);
        assert_eq!(
            b.tonal.tracks[0].points[0].erb_smooth,
            a.tonal.tracks[0].points[0].erb_smooth
        );
        assert_eq!(
            b.tonal.tracks[1].points[0].amp_smooth,
            a.tonal.tracks[1].points[0].amp_smooth
        );
        assert_eq!(
            b.transients.events[0].local_waveform,
            a.transients.events[0].local_waveform
        );
        assert_eq!(b.dust.band_envelopes, a.dust.band_envelopes);
    }

    #[test]
    fn pitch_shift_respects_sub_clean_and_dispersion_anchors_lowest_partial() {
        let mut a = sample_anatomy();
        let erb_880 = erb_from_hz(880.0);
        a.tonal.tracks.push(PartialTrack {
            id: 3,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: vec![
                PartialPoint {
                    frame: 0,
                    erb_smooth: erb_880,
                    erb_drift: 0.0,
                    amp_smooth: 0.3,
                    amp_drift: 0.0,
                    inst_phase: 0.0,
                },
                PartialPoint {
                    frame: 1,
                    erb_smooth: erb_880,
                    erb_drift: 0.0,
                    amp_smooth: 0.3,
                    amp_drift: 0.0,
                    inst_phase: 0.0,
                },
            ],
        });
        let macros = MacroControls {
            pitch_shift_erb: 3.0,
            dispersion_stretch: 2.0,
            ..Default::default()
        };
        let b = apply_phase1_macros(&a, &macros, 100.0, 1.0, false);

        let e0_sub = a.tonal.tracks[0].points[0].erb_smooth;
        let e1_anchor = a.tonal.tracks[1].points[0].erb_smooth;
        let e2_upper = a.tonal.tracks[2].points[0].erb_smooth;
        // 55 Hz < 100 Hz with effective_sub_clean = 1.0 stays completely locked
        assert!((b.tonal.tracks[0].points[0].erb_smooth - e0_sub).abs() < 1e-12);
        // When sub_clean > 0.0, E_0 anchors above cutoff_hz (at 440 Hz), so 440 Hz shifts by +3.0 ERB
        assert!((b.tonal.tracks[1].points[0].erb_smooth - (e1_anchor + 3.0)).abs() < 1e-12);
        // 880 Hz stretches by 2.0 around the above-cutoff E_0 anchor (440 Hz) and shifts by +3.0 ERB
        let expected_e2 = e1_anchor + 2.0 * (e2_upper - e1_anchor) + 3.0;
        assert!((b.tonal.tracks[2].points[0].erb_smooth - expected_e2).abs() < 1e-12);

        // Musical semitone transposition doubles frequency at +12 st while keeping <100 Hz sub locked
        let st_macros = MacroControls {
            pitch_shift_semitones: 12.0,
            ..Default::default()
        };
        let b_st = apply_phase1_macros(&a, &st_macros, 100.0, 1.0, false);
        assert!((b_st.tonal.tracks[0].points[0].erb_smooth - e0_sub).abs() < 1e-12);
        assert!((hz_from_erb(b_st.tonal.tracks[1].points[0].erb_smooth) - 880.0).abs() < 1e-6);
    }

    #[test]
    fn sub_clean_protects_sub_partials_and_sub_dust_from_tilt() {
        let a = sample_anatomy();
        let macros = MacroControls {
            tone_body_tilt: -1.0,
            ..Default::default()
        };
        let b = apply_phase1_macros(&a, &macros, 100.0, 1.0, false);
        // 55 Hz partial (< 100 Hz) amp preserved under sub_clean = 1.0
        assert!((b.tonal.tracks[0].points[0].amp_smooth - 0.6).abs() < 1e-12);
        // 55 Hz dust band (band 0) preserved under sub_clean = 1.0
        assert!((b.dust.band_envelopes[0][0][0] - 0.1).abs() < 1e-12);
        // 4000 Hz dust band (band 4) attenuated by negative tilt
        assert!(b.dust.band_envelopes[0][4][0] < 0.1);
    }

    #[test]
    fn dispersion_anchor_ignores_minus_60db_decay_tails() {
        let mut a = sample_anatomy();
        // Add a faint 20 Hz tail (< -60 dB below 0.6) at frame 1 only
        a.tonal.tracks.push(PartialTrack {
            id: 99,
            channel: 0,
            onset_frame: 1,
            onset_phase: 0.0,
            points: vec![PartialPoint {
                frame: 1,
                erb_smooth: erb_from_hz(20.0),
                erb_drift: 0.0,
                amp_smooth: 1e-4,
                amp_drift: 0.0,
                inst_phase: 0.0,
            }],
        });
        let macros = MacroControls {
            dispersion_stretch: 2.0,
            ..Default::default()
        };
        let b = apply_phase1_macros(&a, &macros, 100.0, 0.0, false);
        let e_f0 = b.tonal.tracks[1].points[0].erb_smooth;
        let e_f1 = b.tonal.tracks[1].points[1].erb_smooth;
        assert!(
            (e_f0 - e_f1).abs() < 1e-12,
            "faint <-60dB tail must not shift dispersion anchor: f0={e_f0}, f1={e_f1}"
        );
    }

    #[test]
    fn macro_extractor_outputs_valid_normalized_profile() {
        let a = sample_anatomy();
        let ext = DefaultMacroExtractor::new();
        let prof = ext.extract_summary(&a);

        assert_eq!(prof.band_energy_histogram.len(), 5);
        assert_eq!(prof.band_loudness_histogram.len(), 5);
        let hist_sum: f64 = prof.band_energy_histogram.iter().sum();
        assert!((hist_sum - 1.0).abs() < 1e-9);
        assert!(prof
            .band_loudness_histogram
            .iter()
            .all(|&v| (0.0..=1.0).contains(&v)));
        assert!(prof.tonal_energy_ratio > 0.0 && prof.tonal_energy_ratio <= 1.0);
        assert!(prof.transient_energy_ratio > 0.0 && prof.transient_energy_ratio <= 1.0);
        assert!(prof.dust_energy_ratio >= 0.0 && prof.dust_energy_ratio <= 1.0);
        let ratio_sum =
            prof.tonal_energy_ratio + prof.transient_energy_ratio + prof.dust_energy_ratio;
        assert!((ratio_sum - 1.0).abs() < 1e-9);
        assert!(prof.sub_bass_ratio > 0.0 && prof.sub_bass_ratio <= 1.0);
        assert!((prof.transient_density_hz - 1.0).abs() < 1e-9);
        assert!(prof.drift_volatility > 0.0);
        assert!(prof.roughness_index >= 0.0 && prof.roughness_index <= 1.0);
        assert!(prof.mean_erb_centroid > 0.0);
        assert!(prof.mean_centroid_hz > 0.0);
        assert!(prof.spectral_spread_erb >= 0.0);

        // Zeroing dust band envelopes must report dust_energy_ratio == 0.0 even when raw_residual is non-empty
        let mut muted_dust = a.clone();
        for ch_b in &mut muted_dust.dust.band_envelopes {
            for b in ch_b {
                b.fill(0.0);
            }
        }
        let muted_prof = ext.extract_summary(&muted_dust);
        assert_eq!(muted_prof.dust_energy_ratio, 0.0);
    }

    #[test]
    fn zero_amplitude_tonal_tracks_yield_zero_drift_volatility() {
        let mut a = sample_anatomy();
        for tr in &mut a.tonal.tracks {
            for pt in &mut tr.points {
                pt.amp_smooth = 0.0;
                pt.amp_drift = 0.0;
                pt.erb_drift = 0.25;
            }
        }
        let prof = DefaultMacroExtractor::new().extract_summary(&a);
        assert_eq!(prof.drift_volatility, 0.0);
    }

    #[test]
    fn compute_sub_lr_correlation_respects_configurable_cutoff() {
        let mut a = sample_anatomy();
        a.num_channels = 2;
        a.dust.band_envelopes.push(a.dust.band_envelopes[0].clone());
        a.dust.orig_band_envelopes = a.dust.band_envelopes.clone();
        // Track 0 (ch 0) at 55 Hz (in-phase with ch 1); Track 1 (ch 0) at 150 Hz (out-of-phase with ch 1).
        let erb_55 = erb_from_hz(55.0);
        let erb_150 = erb_from_hz(150.0);
        a.tonal.tracks = vec![
            PartialTrack {
                id: 1,
                channel: 0,
                onset_frame: 0,
                onset_phase: 0.0,
                points: vec![PartialPoint {
                    frame: 0,
                    erb_smooth: erb_55,
                    erb_drift: 0.0,
                    amp_smooth: 0.5,
                    amp_drift: 0.0,
                    inst_phase: 0.0,
                }],
            },
            PartialTrack {
                id: 2,
                channel: 1,
                onset_frame: 0,
                onset_phase: 0.0,
                points: vec![PartialPoint {
                    frame: 0,
                    erb_smooth: erb_55,
                    erb_drift: 0.0,
                    amp_smooth: 0.5,
                    amp_drift: 0.0,
                    inst_phase: 0.0,
                }],
            },
            PartialTrack {
                id: 3,
                channel: 0,
                onset_frame: 0,
                onset_phase: 0.0,
                points: vec![PartialPoint {
                    frame: 0,
                    erb_smooth: erb_150,
                    erb_drift: 0.0,
                    amp_smooth: 0.5,
                    amp_drift: 0.0,
                    inst_phase: 0.0,
                }],
            },
            PartialTrack {
                id: 4,
                channel: 1,
                onset_frame: 0,
                onset_phase: std::f64::consts::PI,
                points: vec![PartialPoint {
                    frame: 0,
                    erb_smooth: erb_150,
                    erb_drift: 0.0,
                    amp_smooth: 0.5,
                    amp_drift: 0.0,
                    inst_phase: std::f64::consts::PI,
                }],
            },
        ];

        // Below 100 Hz only the in-phase 55 Hz pair contributes -> +1.0.
        let c100 = compute_sub_lr_correlation(&a, 100.0);
        assert!((c100 - 1.0).abs() < 1e-12, "c100={c100}");

        // Below 200 Hz both pairs contribute (+1 and -1 equal energy) -> 0.0.
        let c200 = compute_sub_lr_correlation(&a, 200.0);
        assert!(c200.abs() < 1e-12, "c200={c200}");
    }

    #[test]
    fn compute_pcm_macro_telemetry_aligns_profile_ratios_and_layer_histograms() {
        let a = sample_anatomy();
        let n = 44100;
        let samples: Vec<f64> = (0..n)
            .map(|i| {
                let t = i as f64 / 44100.0;
                0.35 * (2.0 * std::f64::consts::PI * 440.0 * t).sin()
                    + 0.25 * (2.0 * std::f64::consts::PI * 55.0 * t).sin()
            })
            .collect();
        let dry = AudioBuffer {
            sample_rate: 44100,
            channels: vec![samples.clone()],
        };
        let rendered = AudioBuffer {
            sample_rate: 44100,
            channels: vec![samples],
        };
        let params = SculptParams::default();
        let layer_energies = [0.6, 0.3, 0.1];

        let tel = compute_pcm_macro_telemetry(
            &dry,
            &rendered,
            &a,
            &params,
            LayerMask::default(),
            &layer_energies,
        );

        assert_eq!(tel.band_energy_histogram.len(), a.grid.num_bands);
        assert_eq!(tel.profile.band_energy_histogram, tel.band_energy_histogram);
        assert!((tel.profile.tonal_energy_ratio - 0.6).abs() < 1e-12);
        assert!((tel.profile.transient_energy_ratio - 0.3).abs() < 1e-12);
        assert!((tel.profile.dust_energy_ratio - 0.1).abs() < 1e-12);
        assert!((tel.ratios[0] - 0.6).abs() < 1e-12);
        assert!((tel.ratios[1] - 0.3).abs() < 1e-12);
        assert!((tel.ratios[2] - 0.1).abs() < 1e-12);
        assert!((tel.scalars[0] - tel.profile.mean_erb_centroid).abs() < 1e-12);
        assert!((tel.scalars[1] - tel.profile.spectral_spread_erb).abs() < 1e-12);
        assert!((tel.scalars[2] - tel.profile.drift_volatility).abs() < 1e-12);
        assert!((tel.scalars[3] - tel.profile.sub_bass_ratio).abs() < 1e-12);
        assert!((tel.scalars[4] - tel.profile.transient_density_hz).abs() < 1e-12);
        assert!((tel.scalars[5] - tel.profile.sub_lr_correlation).abs() < 1e-12);

        let hist_sum: f64 = tel.band_energy_histogram.iter().sum();
        assert!((hist_sum - 1.0).abs() < 1e-6);
        let layer_sum: f64 = tel
            .layer_histograms
            .iter()
            .flat_map(|h| h.iter().copied())
            .sum();
        assert!((layer_sum - hist_sum).abs() < 1e-6);

        let masked = compute_pcm_macro_telemetry(
            &dry,
            &rendered,
            &a,
            &params,
            LayerMask {
                tonal: false,
                transients: true,
                dust: false,
            },
            &[0.0, 1.0, 0.0],
        );
        assert_eq!(masked.profile.drift_volatility, 0.0);
        assert_eq!(masked.profile.roughness_index, 0.0);
        assert_eq!(masked.ratios[3], 0.0);
        assert!(masked.layer_histograms[0].iter().all(|&v| v == 0.0));
        assert!(masked.layer_histograms[2].iter().all(|&v| v == 0.0));
    }
}

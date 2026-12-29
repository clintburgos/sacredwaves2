//! Lookahead broadband crest transient detection, overlap-safe waveform isolation, and identity residual subtraction.

use num_complex::Complex;
use rustfft::FftPlanner;

use crate::ear_space::CosineEarFilterbank;
use crate::types::{AudioBuffer, EarFilterbank, LayerWarmthState, TransientEvent, TransientLayer};

/// Computes median of a slice without mutating the original slice.
fn median_of(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut buf = values.to_vec();
    let mid = buf.len() / 2;
    buf.select_nth_unstable_by(mid, |a, b| a.total_cmp(b));
    if buf.len() % 2 == 1 {
        buf[mid]
    } else {
        let lower = buf[..mid].iter().copied().fold(f64::NEG_INFINITY, f64::max);
        0.5 * (lower + buf[mid])
    }
}

/// Computes band energies from a centered Hann-windowed STFT frame.
fn compute_stft_band_energies(
    pcm: &[f64],
    fft_size: usize,
    hop_size: usize,
    num_frames: usize,
    band_weights: &[Vec<f64>],
    num_bands: usize,
) -> Vec<Vec<f64>> {
    let mut planner = FftPlanner::<f64>::new();
    let fft = planner.plan_fft_forward(fft_size);
    let half_fft = fft_size / 2;
    let total_samples = pcm.len();

    let hann: Vec<f64> = (0..fft_size)
        .map(|j| 0.5 * (1.0 - (2.0 * std::f64::consts::PI * j as f64 / fft_size as f64).cos()))
        .collect();

    let mut band_energies = vec![vec![0.0; num_frames]; num_bands];
    let mut buf = vec![Complex::new(0.0, 0.0); fft_size];
    let inv_n2 = 1.0 / (fft_size as f64 * fft_size as f64);

    for f in 0..num_frames {
        let center = (f * hop_size) as isize;
        for slot in buf.iter_mut() {
            *slot = Complex::new(0.0, 0.0);
        }
        for u in -(half_fft as isize)..(half_fft as isize) {
            let idx = center + u;
            if idx >= 0 && (idx as usize) < total_samples {
                let w = hann[(u + half_fft as isize) as usize];
                let slot = u.rem_euclid(fft_size as isize) as usize;
                buf[slot] = Complex::new(w * pcm[idx as usize], 0.0);
            }
        }
        fft.process(&mut buf);

        if band_weights.len() == num_bands && !band_weights.is_empty() {
            for (row, wb) in band_energies.iter_mut().zip(band_weights.iter()) {
                let bins = wb.len().min(half_fft + 1);
                let mut e = 0.0;
                for (&w, &c) in wb[..bins].iter().zip(buf[..bins].iter()) {
                    e += w * c.norm_sqr() * inv_n2;
                }
                row[f] = e;
            }
        } else {
            let bins_per_band = ((half_fft + 1) / num_bands.max(1)).max(1);
            for (b, row) in band_energies.iter_mut().enumerate() {
                let k_start = b * bins_per_band;
                let k_end = ((b + 1) * bins_per_band).min(half_fft + 1);
                let mut e = 0.0;
                for bin in &buf[k_start..k_end] {
                    e += bin.norm_sqr() * inv_n2;
                }
                row[f] = e;
            }
        }
    }

    band_energies
}

/// Applies per-band transient spectral mask inside a localized window around `peak_sample`,
/// then returns the masked waveform of length `duration_samples` (before final overlap-safe taper).
fn extract_band_masked_segment(
    pcm: &[f64],
    peak_sample: usize,
    half_win: usize,
    duration_samples: usize,
    band_mask: &[f64],
    band_weights: &[Vec<f64>],
    grid_fft_size: usize,
) -> Vec<f64> {
    let total_samples = pcm.len();
    let n_fft = duration_samples
        .next_power_of_two()
        .max(grid_fft_size)
        .max(64);
    let mut planner = FftPlanner::<f64>::new();
    let fft_fwd = planner.plan_fft_forward(n_fft);
    let fft_inv = planner.plan_fft_inverse(n_fft);

    let mut buf = vec![Complex::new(0.0, 0.0); n_fft];
    for (i, slot) in buf.iter_mut().take(duration_samples).enumerate() {
        let pos = peak_sample as isize - half_win as isize + i as isize;
        if pos >= 0 && (pos as usize) < total_samples {
            // Pre-window gently inside FFT to suppress circular wrap artifacts
            let w = 0.5
                * (1.0
                    - (2.0 * std::f64::consts::PI * i as f64
                        / (duration_samples - 1).max(1) as f64)
                        .cos());
            *slot = Complex::new(pcm[pos as usize] * w, 0.0);
        }
    }

    fft_fwd.process(&mut buf);

    let half_n = n_fft / 2;
    let grid_half = grid_fft_size / 2;
    let num_bands = band_mask.len();

    let mut bin_gain = vec![1.0_f64; half_n + 1];
    if band_weights.len() == num_bands && !band_weights.is_empty() && grid_half > 0 {
        for (k, gain_slot) in bin_gain.iter_mut().enumerate() {
            let gk_f = (k as f64 * grid_half as f64) / half_n.max(1) as f64;
            let gk0 = (gk_f.floor() as usize).min(grid_half);
            let gk1 = (gk0 + 1).min(grid_half);
            let frac = gk_f - gk0 as f64;

            let mut m = 0.0;
            let mut wsum = 0.0;
            for (wb, &bm) in band_weights.iter().zip(band_mask.iter()) {
                if gk1 < wb.len() {
                    let w = wb[gk0] * (1.0 - frac) + wb[gk1] * frac;
                    m += w * bm;
                    wsum += w;
                }
            }
            *gain_slot = if wsum > 1e-12 {
                (m / wsum).clamp(0.0, 1.0)
            } else {
                1.0
            };
        }
    }

    buf[0] *= bin_gain[0];
    let pos_len = half_n.saturating_sub(1);
    if pos_len > 0 {
        let neg_start = n_fft - half_n + 1;
        let (b_pos, b_neg) = buf.split_at_mut(neg_start);
        for ((&g, pos_slot), neg_slot) in bin_gain[1..half_n]
            .iter()
            .zip(b_pos[1..half_n].iter_mut())
            .zip(b_neg[..pos_len].iter_mut().rev())
        {
            *pos_slot *= g;
            *neg_slot *= g;
        }
    }
    if n_fft % 2 == 0 {
        buf[half_n] *= bin_gain[half_n];
    }

    fft_inv.process(&mut buf);

    let inv_n = 1.0 / n_fft as f64;
    let mut out = vec![0.0; duration_samples];
    for (i, slot) in out.iter_mut().enumerate() {
        let w = 0.5
            * (1.0
                - (2.0 * std::f64::consts::PI * i as f64 / (duration_samples - 1).max(1) as f64)
                    .cos());
        let raw_s = {
            let pos = peak_sample as isize - half_win as isize + i as isize;
            if pos >= 0 && (pos as usize) < total_samples {
                pcm[pos as usize]
            } else {
                0.0
            }
        };
        // Masked reconstruction blended smoothly with Hann window so peak stays exact
        let masked_windowed = buf[i].re * inv_n;
        // Avoid amplifying/dividing by tiny w at window tails; if w > 0.1 recover un-prewindowed masked sample
        *slot = if w > 0.05 {
            (masked_windowed / w).clamp(-raw_s.abs() * 2.0 - 1e-12, raw_s.abs() * 2.0 + 1e-12)
        } else {
            masked_windowed
        };
    }

    out
}

/// Partition weights across potentially overlapping `±20 ms` Hann windows so their sum never exceeds 1.0.
fn overlap_safe_tapers(
    peak_samples: &[usize],
    half_win: usize,
    duration_samples: usize,
    total_samples: usize,
) -> Vec<Vec<f64>> {
    let hann: Vec<f64> = (0..duration_samples)
        .map(|i| {
            0.5 * (1.0
                - (2.0 * std::f64::consts::PI * i as f64 / (duration_samples - 1).max(1) as f64)
                    .cos())
        })
        .collect();

    let mut weight_sum = vec![0.0_f64; total_samples];
    for &peak in peak_samples {
        for (i, &h) in hann.iter().enumerate() {
            let pos = peak as isize - half_win as isize + i as isize;
            if pos >= 0 && (pos as usize) < total_samples {
                weight_sum[pos as usize] += h;
            }
        }
    }

    peak_samples
        .iter()
        .map(|&peak| {
            let mut taper = vec![0.0_f64; duration_samples];
            for (i, (slot, &h)) in taper.iter_mut().zip(hann.iter()).enumerate() {
                let pos = peak as isize - half_win as isize + i as isize;
                if pos >= 0 && (pos as usize) < total_samples {
                    let denom = weight_sum[pos as usize].max(1.0);
                    *slot = h / denom;
                }
            }
            taper
        })
        .collect()
}

/// Extracts localized broadband transient attacks and returns `(TransientLayer, residual_audio)`.
pub fn extract_transients(
    audio: &AudioBuffer,
    filterbank: &CosineEarFilterbank,
) -> (TransientLayer, AudioBuffer) {
    let num_channels = audio.channels.len();
    let total_samples = audio.channels.first().map_or(0, Vec::len);
    if num_channels == 0 || total_samples == 0 || audio.sample_rate == 0 {
        return (TransientLayer { events: Vec::new() }, audio.clone());
    }

    let grid = filterbank.grid();
    let fs = audio.sample_rate as f64;
    let fft_size = grid.fft_size.max(64);
    let hop_size = grid.hop_size.max(1);
    let num_bands = grid.num_bands.max(1);
    let num_frames = total_samples.div_ceil(hop_size);

    // 1. Per-channel STFT band energies + mid/sum band energy
    let ch_band_energies: Vec<Vec<Vec<f64>>> = audio
        .channels
        .iter()
        .map(|pcm| {
            compute_stft_band_energies(
                pcm,
                fft_size,
                hop_size,
                num_frames,
                &grid.band_weights,
                num_bands,
            )
        })
        .collect();

    let mut mid_band_energies = vec![vec![0.0; num_frames]; num_bands];
    for ch_bands in &ch_band_energies {
        for (mid_row, ch_row) in mid_band_energies.iter_mut().zip(ch_bands.iter()) {
            for (m, &c) in mid_row.iter_mut().zip(ch_row.iter()) {
                *m += c / num_channels as f64;
            }
        }
    }

    // 2. Process over 1.5s lookahead chunks (~1-2 s budget) for baseline energy & crest score
    let lookahead_frames = ((1.5 * fs) / hop_size as f64).round().max(16.0) as usize;
    let mut lookahead_band_mean = vec![vec![0.0; num_frames]; num_bands];
    for chunk_start in (0..num_frames).step_by(lookahead_frames) {
        let chunk_end = (chunk_start + lookahead_frames).min(num_frames);
        let len = (chunk_end - chunk_start).max(1) as f64;
        for (mid_row, look_row) in mid_band_energies.iter().zip(lookahead_band_mean.iter_mut()) {
            let sum: f64 = mid_row[chunk_start..chunk_end].iter().sum();
            let mean = sum / len;
            look_row[chunk_start..chunk_end].fill(mean);
        }
    }

    let global_max_energy = mid_band_energies
        .iter()
        .flat_map(|row| row.iter())
        .copied()
        .fold(0.0_f64, f64::max);

    if global_max_energy <= 1e-18 {
        return (TransientLayer { events: Vec::new() }, audio.clone());
    }

    // 3. Per-band causal+anti-causal median-normalized temporal crest score S_b(t)
    let med_radius = 8usize;
    let mut crest = vec![vec![0.0_f64; num_frames]; num_bands];
    let mut band_masks = vec![vec![0.0_f64; num_frames]; num_bands];
    let mut onset_score = vec![0.0_f64; num_frames];

    for (f, score_slot) in onset_score.iter_mut().enumerate() {
        let u_start = f.saturating_sub(med_radius);
        let u_end = (f + med_radius + 1).min(num_frames);

        let total_e: f64 = mid_band_energies.iter().map(|row| row[f]).sum();
        let mut sum_log_crest = 0.0;
        let mut active_jump_bands = 0usize;

        for (((mid_row, look_row), crest_row), mask_row) in mid_band_energies
            .iter()
            .zip(lookahead_band_mean.iter())
            .zip(crest.iter_mut())
            .zip(band_masks.iter_mut())
        {
            let e = mid_row[f];
            let med = median_of(&mid_row[u_start..u_end]);
            let eps = 1e-4 * look_row[f] + 1e-7 * global_max_energy + 1e-18;
            let s_b = e / (med + eps);
            crest_row[f] = s_b;

            let rising = if f == 0 {
                s_b > 2.0
            } else {
                e > 1.15 * mid_row[f - 1] || s_b > 2.2
            };

            let mask_b = if rising && s_b > 1.3 {
                ((s_b - 1.3) / (s_b + 0.5)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            mask_row[f] = mask_b;

            if rising && s_b > 2.0 {
                active_jump_bands += 1;
            }
            sum_log_crest += s_b.max(1.0).ln();
        }

        let broadband_frac = active_jump_bands as f64 / num_bands as f64;
        let mean_log_crest = sum_log_crest / num_bands as f64;
        // Require broadband impulsive crest across perceptual bands
        if broadband_frac >= 0.22 && mean_log_crest >= 0.35 && total_e > 1e-7 * global_max_energy {
            *score_slot = mean_log_crest * (0.5 + broadband_frac);
        }
    }

    // 4. Peak-pick candidate frames & anchor at exact sample peak with >= 30 ms refractory spacing
    let mut candidates: Vec<(usize, f64)> = Vec::new();
    for (f, &s) in onset_score.iter().enumerate() {
        if s <= 0.0 {
            continue;
        }
        let left = if f > 0 { onset_score[f - 1] } else { 0.0 };
        let right = onset_score.get(f + 1).copied().unwrap_or(0.0);
        if (f + 1 == num_frames || s > right) && s >= left {
            candidates.push((f, s));
        }
    }

    // Sort strongest-first to enforce 30 ms refractory spacing without letting pre-echo win
    candidates.sort_by(|a, b| b.1.total_cmp(&a.1));

    let min_refractory_samples = (0.030 * fs).round().max(1.0) as usize;
    let search_half = hop_size;
    let win_5ms = (0.005 * fs).round().max(1.0) as usize;
    let win_10ms = (0.010 * fs).round().max(1.0) as usize;
    let win_20ms = (0.020 * fs).round().max(1.0) as usize;
    let win_80ms = (0.080 * fs).round().max(2.0) as usize;
    let mut chosen: Vec<(usize, usize)> = Vec::new(); // (frame_index, peak_sample)

    for (f, _score) in candidates {
        let center = (f * hop_size).min(total_samples - 1);
        let s_start = center.saturating_sub(search_half);
        let s_end = (center + search_half + 1).min(total_samples);

        let d2_power_at = |n: usize| -> f64 {
            if n == 0 || n + 1 >= total_samples {
                0.0
            } else {
                audio
                    .channels
                    .iter()
                    .map(|ch| {
                        let d = ch[n] - 0.5 * (ch[n - 1] + ch[n + 1]);
                        d * d
                    })
                    .sum()
            }
        };
        let raw_power_at =
            |n: usize| -> f64 { audio.channels.iter().map(|ch| ch[n] * ch[n]).sum() };

        let mut best_raw_sample = center;
        let mut best_raw_power = -1.0_f64;
        let mut best_d2_sample = center;
        let mut best_d2_power = -1.0_f64;
        for n in s_start..s_end {
            let p = raw_power_at(n);
            if p > best_raw_power {
                best_raw_power = p;
                best_raw_sample = n;
            }
            let dp = d2_power_at(n);
            if dp > best_d2_power {
                best_d2_power = dp;
                best_d2_sample = n;
            }
        }

        // Check d2 innovation crest around `best_d2_sample` to catch sharp clicks riding on loud tones
        let d2_surround = {
            let mut sum = 0.0;
            let mut cnt = 0usize;
            let l0 = best_d2_sample.saturating_sub(win_80ms);
            let l1 = best_d2_sample.saturating_sub(win_20ms);
            for n in l0..l1 {
                sum += d2_power_at(n);
                cnt += 1;
            }
            let r0 = (best_d2_sample + win_20ms).min(total_samples);
            let r1 = (best_d2_sample + win_80ms).min(total_samples);
            for n in r0..r1 {
                sum += d2_power_at(n);
                cnt += 1;
            }
            if cnt > 0 {
                sum / cnt as f64
            } else {
                best_d2_power
            }
        };
        let is_sharp_d2_impulse = best_d2_power > 4.5 * (d2_surround + 1e-18);

        let best_sample = if is_sharp_d2_impulse {
            best_d2_sample
        } else {
            best_raw_sample
        };
        let best_power = raw_power_at(best_sample).max(best_d2_power);

        // Verify localized temporal crest so steady-tone boundary frames are not misclassified
        let p_peak = {
            let a = best_sample.saturating_sub(win_5ms);
            let b = (best_sample + win_5ms + 1).min(total_samples);
            (a..b).map(raw_power_at).fold(0.0_f64, f64::max)
        };
        let e_inner = {
            let a = best_sample.saturating_sub(win_10ms);
            let b = (best_sample + win_10ms + 1).min(total_samples);
            let sum: f64 = (a..b).map(raw_power_at).sum();
            sum / (b - a).max(1) as f64
        };
        let e_surround = {
            let mut sum = 0.0;
            let mut cnt = 0usize;
            let l0 = best_sample.saturating_sub(win_80ms);
            let l1 = best_sample.saturating_sub(win_20ms);
            for n in l0..l1 {
                sum += raw_power_at(n);
                cnt += 1;
            }
            let r0 = (best_sample + win_20ms).min(total_samples);
            let r1 = (best_sample + win_80ms).min(total_samples);
            for n in r0..r1 {
                sum += raw_power_at(n);
                cnt += 1;
            }
            if cnt > 0 {
                sum / cnt as f64
            } else {
                e_inner
            }
        };
        let temporal_impulse = is_sharp_d2_impulse
            || p_peak > 2.6 * (e_surround + 1e-18)
            || e_inner > 1.35 * (e_surround + 1e-18);

        let too_close = chosen
            .iter()
            .any(|&(_, prev_peak)| prev_peak.abs_diff(best_sample) < min_refractory_samples);
        if !too_close && best_power > 1e-16 && temporal_impulse {
            chosen.push((f, best_sample));
        }
    }

    // Sort chronologically
    chosen.sort_by_key(|&(_, peak)| peak);

    let half_win = (0.020 * fs).round().max(1.0) as usize;
    let duration_samples = 2 * half_win + 1;

    let peak_samples: Vec<usize> = chosen.iter().map(|&(_, p)| p).collect();
    let tapers = overlap_safe_tapers(&peak_samples, half_win, duration_samples, total_samples);

    let mut events = Vec::with_capacity(chosen.len() * num_channels);
    let mut next_id = 0u64;

    for (idx, &(frame_idx, peak_sample)) in chosen.iter().enumerate() {
        let mask: Vec<f64> = (0..num_bands).map(|b| band_masks[b][frame_idx]).collect();
        let taper = &tapers[idx];

        for (ch, (pcm, ch_bands)) in audio
            .channels
            .iter()
            .zip(ch_band_energies.iter())
            .enumerate()
        {
            let seg = extract_band_masked_segment(
                pcm,
                peak_sample,
                half_win,
                duration_samples,
                &mask,
                &grid.band_weights,
                fft_size,
            );
            let local_waveform: Vec<f64> =
                seg.iter().zip(taper.iter()).map(|(&s, &t)| s * t).collect();

            let band_energies: Vec<f64> = ch_bands
                .iter()
                .zip(mask.iter())
                .map(|(row, &m)| row[frame_idx] * m)
                .collect();

            events.push(TransientEvent {
                id: next_id,
                channel: ch,
                peak_sample,
                frame_index: frame_idx,
                duration_samples,
                band_energies,
                local_waveform,
            });
            next_id += 1;
        }
    }

    let transients = TransientLayer { events };

    // Overlap-Safe Identity Subtraction via the shared synthesis kernel
    let x_transients = crate::resynth::synthesize_transient_layer(
        &transients,
        total_samples,
        num_channels,
        1.0,
        LayerWarmthState::default(),
    );

    let mut res_channels = Vec::with_capacity(num_channels);
    for (x_orig, x_t) in audio.channels.iter().zip(x_transients.iter()) {
        let r: Vec<f64> = x_orig[..total_samples]
            .iter()
            .zip(x_t[..total_samples].iter())
            .map(|(&o, &t)| o - t)
            .collect();
        res_channels.push(r);
    }

    (
        transients,
        AudioBuffer {
            sample_rate: audio.sample_rate,
            channels: res_channels,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_of_odd_and_even() {
        assert!((median_of(&[5.0, 1.0, 3.0, 2.0, 4.0]) - 3.0).abs() < 1e-12);
        assert!((median_of(&[10.0, 2.0, 6.0, 4.0]) - 5.0).abs() < 1e-12);
    }

    #[test]
    fn overlap_safe_taper_never_exceeds_unity() {
        let total = 4000;
        let half_win = 882;
        let duration = 2 * half_win + 1;
        let peaks = vec![1000, 1400, 2200];
        let tapers = overlap_safe_tapers(&peaks, half_win, duration, total);
        let mut sum = vec![0.0; total];
        for (p_idx, &peak) in peaks.iter().enumerate() {
            for (i, &w) in tapers[p_idx].iter().enumerate() {
                let pos = peak as isize - half_win as isize + i as isize;
                if pos >= 0 && (pos as usize) < total {
                    sum[pos as usize] += w;
                }
            }
        }
        for s in sum {
            assert!(s <= 1.0 + 1e-12, "overlap taper exceeded 1.0: {s}");
        }
    }
}

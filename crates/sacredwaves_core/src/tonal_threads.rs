//! Phase-tracked sinusoidal partial extraction, gap bridging, and smoothed frequency/amplitude trajectory decomposition.

use std::f64::consts::PI;

use num_complex::Complex;
use rustfft::FftPlanner;

use crate::ear_space::{erb_from_hz, hz_from_erb};
use crate::types::{
    AudioBuffer, EarGrid, LayerWarmthState, PartialPoint, PartialTrack, TonalLayer,
};

const MAX_PEAKS_PER_FRAME: usize = 64;
const MAX_LINK_DELTA_ERB: f64 = 0.45;

#[derive(Clone, Debug)]
struct Peak {
    bin_k: usize,
    delta_parab: f64,
    erb: f64,
    amp: f64,
    raw_phase: f64,
}

#[derive(Clone, Debug)]
struct RawPoint {
    frame: usize,
    bin_k: usize,
    delta_parab: f64,
    erb: f64,
    amp: f64,
    raw_phase: f64,
    is_interior: bool,
}

#[derive(Clone, Debug)]
struct ActiveTrack {
    channel: usize,
    points: Vec<RawPoint>,
    last_frame: usize,
    last_erb: f64,
    last_amp: f64,
    last_phase: f64,
}

#[inline]
fn wrap_pi(angle: f64) -> f64 {
    let two_pi = 2.0 * PI;
    let mut a = (angle + PI).rem_euclid(two_pi) - PI;
    if a <= -PI {
        a += two_pi;
    }
    a
}

/// Normalized mainlobe attenuation of periodic Hann window at fractional bin offset `delta in [-0.5, 0.5]`.
#[inline]
fn hann_mainlobe_gain(delta: f64) -> f64 {
    let d = delta.abs();
    if d < 1e-6 {
        1.0
    } else if d >= 0.999 {
        0.5
    } else {
        let pi_d = PI * d;
        (pi_d.sin() / (pi_d * (1.0 - d * d))).max(0.5)
    }
}

/// 7-frame symmetric moving-average filter (radius 3, symmetrically clamped at track boundaries).
fn symmetric_ma_7(values: &[f64]) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![0.0_f64; n];
    for (i, slot) in out.iter_mut().enumerate() {
        let r = i.min(n - 1 - i).min(3);
        let start = i - r;
        let end = i + r;
        let sum: f64 = values[start..=end].iter().sum();
        *slot = sum / (end - start + 1) as f64;
    }
    out
}

/// Extracts up to `MAX_PEAKS_PER_FRAME` quadratic-interpolated spectral peaks for one frame.
fn extract_frame_peaks(
    spectrum: &[Complex<f64>],
    fft_size: usize,
    fs: f64,
    active_win_sum: f64,
    global_mag_floor: f64,
) -> Vec<Peak> {
    let half_fft = fft_size / 2;
    if half_fft < 3 || active_win_sum <= 1e-12 {
        return Vec::new();
    }

    let mags: Vec<f64> = (0..=half_fft).map(|k| spectrum[k].norm()).collect();
    let frame_max = mags[1..half_fft].iter().copied().fold(0.0_f64, f64::max);
    let threshold = global_mag_floor.max(1e-5 * frame_max);
    if frame_max <= threshold {
        return Vec::new();
    }

    let mut peaks = Vec::new();
    for k in 1..half_fft {
        let m0 = mags[k];
        if m0 <= threshold {
            continue;
        }
        let ml = mags[k - 1];
        let mr = mags[k + 1];
        if !(m0 > ml && m0 >= mr) {
            continue;
        }

        let yl = ml.max(1e-30).ln();
        let y0 = m0.max(1e-30).ln();
        let yr = mr.max(1e-30).ln();
        let denom = yl - 2.0 * y0 + yr;
        let delta = if denom < -1e-12 {
            (0.5 * (yl - yr) / denom).clamp(-0.5, 0.5)
        } else {
            0.0
        };

        let bin_exact = (k as f64 + delta).clamp(0.5, (half_fft as f64) - 0.5);
        let freq_hz = (bin_exact * fs / fft_size as f64).clamp(1.0, 0.499 * fs);
        let erb = erb_from_hz(freq_hz);

        // Periodic Hann coherent gain = 0.5 * fft_size (or active_win_sum at boundaries),
        // and real cos() splits amplitude by 0.5 across +-freq => factor 2.0 / (active_win_sum * lobe_gain).
        let lobe_gain = hann_mainlobe_gain(delta);
        let amp = (2.0 * m0) / (active_win_sum * lobe_gain);
        let raw_phase = spectrum[k].arg();

        if amp.is_finite() && erb.is_finite() && raw_phase.is_finite() {
            peaks.push(Peak {
                bin_k: k,
                delta_parab: delta,
                erb,
                amp,
                raw_phase,
            });
        }
    }

    if peaks.len() > MAX_PEAKS_PER_FRAME {
        peaks.sort_by(|a, b| b.amp.total_cmp(&a.amp));
        peaks.truncate(MAX_PEAKS_PER_FRAME);
    }
    peaks
}

fn finalize_track(
    id: u64,
    raw: ActiveTrack,
    fft_size: usize,
    hop_size: usize,
    fs: f64,
) -> PartialTrack {
    let n = raw.points.len();
    let erbs_parab: Vec<f64> = raw.points.iter().map(|p| p.erb).collect();
    let mut amps: Vec<f64> = raw.points.iter().map(|p| p.amp).collect();

    // Unwrap instantaneous phase forward from point 0 using initial parabolic frequency estimate
    let mut inst_phases = vec![0.0_f64; n];
    inst_phases[0] = wrap_pi(raw.points[0].raw_phase);
    for i in 1..n {
        let df = (raw.points[i].frame - raw.points[i - 1].frame) as f64;
        let dt = df * hop_size as f64 / fs;
        let f_prev = hz_from_erb(erbs_parab[i - 1]);
        let f_curr = hz_from_erb(erbs_parab[i]);
        let f_mid = 0.5 * (f_prev + f_curr);
        let pred = inst_phases[i - 1] + 2.0 * PI * f_mid * dt;
        let diff = wrap_pi(raw.points[i].raw_phase - pred);
        inst_phases[i] = pred + diff;
    }

    // Re-anchor phase from first unbiased interior frame if track starts at a zero-padded boundary
    if !raw.points[0].is_interior {
        if let Some(int_idx) = raw.points.iter().position(|p| p.is_interior) {
            let offset = wrap_pi(raw.points[int_idx].raw_phase - inst_phases[int_idx]);
            for ph in inst_phases.iter_mut() {
                *ph += offset;
            }
        }
    }

    // Refine instantaneous frequency from interior phase differences so open-loop phase integration
    // in `synthesize_tonal_layer` stays phase-locked across the full track duration.
    let bin_hz = fs / fft_size as f64;
    let dt_hop = hop_size as f64 / fs;
    let mut freq_refined: Vec<f64> = erbs_parab.iter().map(|&e| hz_from_erb(e)).collect();
    let mut has_refined = vec![false; n];

    for i in 0..n {
        if !raw.points[i].is_interior {
            continue;
        }
        let f_parab = freq_refined[i];
        let f_est =
            if i > 0 && i + 1 < n && raw.points[i - 1].is_interior && raw.points[i + 1].is_interior
            {
                let dt = (raw.points[i + 1].frame - raw.points[i - 1].frame) as f64 * dt_hop;
                Some((inst_phases[i + 1] - inst_phases[i - 1]) / (2.0 * PI * dt))
            } else if i + 1 < n && raw.points[i + 1].is_interior {
                let dt = (raw.points[i + 1].frame - raw.points[i].frame) as f64 * dt_hop;
                Some((inst_phases[i + 1] - inst_phases[i]) / (2.0 * PI * dt))
            } else if i > 0 && raw.points[i - 1].is_interior {
                let dt = (raw.points[i].frame - raw.points[i - 1].frame) as f64 * dt_hop;
                Some((inst_phases[i] - inst_phases[i - 1]) / (2.0 * PI * dt))
            } else {
                None
            };

        if let Some(f_c) = f_est {
            if f_c.is_finite() && (f_c - f_parab).abs() <= 0.75 * bin_hz {
                freq_refined[i] = f_c.clamp(1.0, 0.499 * fs);
                has_refined[i] = true;
            }
        }
    }

    // Propagate refined interior frequency to boundary frames (and refine amplitude gain)
    if let Some(first_ref) = has_refined.iter().position(|&r| r) {
        let f0 = freq_refined[first_ref];
        freq_refined[..first_ref].fill(f0);
        // Back-integrate exact onset phase from `first_ref`
        for i in (0..first_ref).rev() {
            let dt = (raw.points[i + 1].frame - raw.points[i].frame) as f64 * dt_hop;
            let f_mid = 0.5 * (freq_refined[i] + freq_refined[i + 1]);
            inst_phases[i] = inst_phases[i + 1] - 2.0 * PI * f_mid * dt;
        }
    }
    if let Some(last_ref) = has_refined.iter().rposition(|&r| r) {
        let fl = freq_refined[last_ref];
        freq_refined[(last_ref + 1)..n].fill(fl);
    }

    for i in 0..n {
        if has_refined[i] && raw.points[i].bin_k > 0 {
            let delta_ref = (freq_refined[i] / bin_hz) - raw.points[i].bin_k as f64;
            if delta_ref.abs() <= 0.65 {
                let g_old = hann_mainlobe_gain(raw.points[i].delta_parab);
                let g_new = hann_mainlobe_gain(delta_ref);
                amps[i] *= g_old / g_new;
            }
        }
    }
    // Also replace boundary-frame amplitude distortion when interior frames exist
    if let Some(first_int) = raw.points.iter().position(|p| p.is_interior) {
        for i in 0..first_int {
            amps[i] = amps[first_int];
        }
    }
    if let Some(last_int) = raw.points.iter().rposition(|p| p.is_interior) {
        for i in (last_int + 1)..n {
            amps[i] = amps[last_int];
        }
    }

    let erbs: Vec<f64> = freq_refined.iter().map(|&f| erb_from_hz(f)).collect();
    let erb_smooth = symmetric_ma_7(&erbs);
    let amp_smooth: Vec<f64> = symmetric_ma_7(&amps)
        .into_iter()
        .map(|a| a.max(0.0))
        .collect();

    let onset_frame = raw.points[0].frame;
    let onset_phase = wrap_pi(inst_phases[0]);
    let phase_shift = onset_phase - inst_phases[0];

    let mut points = Vec::with_capacity(n);
    for i in 0..n {
        points.push(PartialPoint {
            frame: raw.points[i].frame,
            erb_smooth: erb_smooth[i],
            erb_drift: erbs[i] - erb_smooth[i],
            amp_smooth: amp_smooth[i],
            amp_drift: amps[i] - amp_smooth[i],
            inst_phase: inst_phases[i] + phase_shift,
        });
    }

    PartialTrack {
        id,
        channel: raw.channel,
        onset_frame,
        onset_phase,
        points,
    }
}

/// Tracks phase-locked sinusoidal partial trajectories and subtracts them to yield the dust residual.
pub fn track_tonal_layer(residual: &AudioBuffer, grid: &EarGrid) -> (TonalLayer, AudioBuffer) {
    let num_channels = residual.channels.len();
    let total_samples = residual.channels.first().map_or(0, Vec::len);
    if num_channels == 0 || total_samples == 0 || residual.sample_rate == 0 {
        return (TonalLayer { tracks: Vec::new() }, residual.clone());
    }

    let fs = residual.sample_rate as f64;
    let fft_size = grid.fft_size.max(64);
    let hop_size = grid.hop_size.max(1);
    let half_fft = fft_size / 2;
    let num_frames = total_samples.div_ceil(hop_size);

    let hann: Vec<f64> = (0..fft_size)
        .map(|j| 0.5 * (1.0 - (2.0 * PI * j as f64 / fft_size as f64).cos()))
        .collect();

    let mut planner = FftPlanner::<f64>::new();
    let fft = planner.plan_fft_forward(fft_size);

    let mut completed_tracks: Vec<PartialTrack> = Vec::new();
    let mut next_id = 0u64;

    for ch in 0..num_channels {
        let pcm = &residual.channels[ch];
        let peak_pcm = pcm.iter().copied().map(f64::abs).fold(0.0_f64, f64::max);
        if peak_pcm <= 1e-12 {
            continue;
        }
        let global_mag_floor = 1e-5 * peak_pcm * (0.25 * fft_size as f64);

        let mut frame_peaks: Vec<(Vec<Peak>, bool)> = Vec::with_capacity(num_frames);
        let mut buf = vec![Complex::new(0.0, 0.0); fft_size];

        for f in 0..num_frames {
            let center = (f * hop_size) as isize;
            for slot in buf.iter_mut() {
                *slot = Complex::new(0.0, 0.0);
            }
            let mut active_win_sum = 0.0;
            for u in -(half_fft as isize)..(half_fft as isize) {
                let idx = center + u;
                if idx >= 0 && (idx as usize) < total_samples {
                    let w = hann[(u + half_fft as isize) as usize];
                    active_win_sum += w;
                    let slot = u.rem_euclid(fft_size as isize) as usize;
                    buf[slot] = Complex::new(w * pcm[idx as usize], 0.0);
                }
            }
            fft.process(&mut buf);

            let is_interior =
                center >= half_fft as isize && (center as usize + half_fft) <= total_samples;
            let peaks = extract_frame_peaks(&buf, fft_size, fs, active_win_sum, global_mag_floor);
            frame_peaks.push((peaks, is_interior));
        }

        // Link peaks across frames with |Delta E| <= 0.45 ERB and 1-frame gap bridging
        let mut active: Vec<ActiveTrack> = Vec::new();
        let mut finished_raw: Vec<ActiveTrack> = Vec::new();

        for (f, (peaks, is_interior)) in frame_peaks.iter().enumerate() {
            let is_interior = *is_interior;

            // Build all eligible (track_idx, peak_idx, cost) pairs
            let mut pairs: Vec<(usize, usize, f64)> = Vec::new();
            for (t_idx, tr) in active.iter().enumerate() {
                let gap = f.saturating_sub(tr.last_frame);
                if gap == 0 || gap > 2 {
                    continue;
                }
                let gap_penalty = if gap == 2 { 0.15 } else { 0.0 };
                let dt = (gap as f64) * (hop_size as f64) / fs;
                for (p_idx, pk) in peaks.iter().enumerate() {
                    let d_erb = (pk.erb - tr.last_erb).abs();
                    if d_erb <= MAX_LINK_DELTA_ERB {
                        let f_mid = 0.5 * (hz_from_erb(tr.last_erb) + hz_from_erb(pk.erb));
                        let pred_phase = tr.last_phase + 2.0 * PI * f_mid * dt;
                        let phase_jump = wrap_pi(pk.raw_phase - pred_phase).abs() > 0.45 * PI;
                        let amp_jump = gap == 1 && tr.last_amp > 0.0 && pk.amp > 2.4 * tr.last_amp;
                        if phase_jump || amp_jump {
                            continue;
                        }
                        let amp_ratio = ((pk.amp + 1e-12) / (tr.last_amp + 1e-12)).ln().abs();
                        let cost = d_erb + 0.05 * amp_ratio + gap_penalty;
                        pairs.push((t_idx, p_idx, cost));
                    }
                }
            }
            pairs.sort_by(|a, b| a.2.total_cmp(&b.2));

            let mut matched_track = vec![false; active.len()];
            let mut matched_peak = vec![false; peaks.len()];

            for (t_idx, p_idx, _cost) in pairs {
                if matched_track[t_idx] || matched_peak[p_idx] {
                    continue;
                }
                matched_track[t_idx] = true;
                matched_peak[p_idx] = true;

                let tr = &mut active[t_idx];
                let pk = &peaks[p_idx];
                let gap = f - tr.last_frame;
                if gap == 2 {
                    // Bridge 1-frame gap with midpoint interpolation so frames stay contiguous
                    let prev = tr.points.last().unwrap().clone();
                    let mid_erb = 0.5 * (prev.erb + pk.erb);
                    let mid_amp = 0.5 * (prev.amp + pk.amp);
                    let dt = hop_size as f64 / fs;
                    let mid_phase = wrap_pi(prev.raw_phase + 2.0 * PI * hz_from_erb(mid_erb) * dt);
                    tr.points.push(RawPoint {
                        frame: f - 1,
                        bin_k: prev.bin_k,
                        delta_parab: 0.0,
                        erb: mid_erb,
                        amp: mid_amp,
                        raw_phase: mid_phase,
                        is_interior: prev.is_interior && is_interior,
                    });
                }

                tr.points.push(RawPoint {
                    frame: f,
                    bin_k: pk.bin_k,
                    delta_parab: pk.delta_parab,
                    erb: pk.erb,
                    amp: pk.amp,
                    raw_phase: pk.raw_phase,
                    is_interior,
                });
                tr.last_frame = f;
                tr.last_erb = pk.erb;
                tr.last_amp = pk.amp;
                tr.last_phase = pk.raw_phase;
            }

            // Retire tracks that missed > 1 frame (i.e. last_frame + 2 <= f)
            let mut remaining = Vec::with_capacity(active.len());
            for tr in active.into_iter() {
                if f - tr.last_frame >= 2 {
                    if tr.points.len() >= 2 {
                        finished_raw.push(tr);
                    }
                } else {
                    remaining.push(tr);
                }
            }
            active = remaining;

            // Spawn new tracks for unmatched peaks
            for (p_idx, pk) in peaks.iter().enumerate() {
                if !matched_peak[p_idx] {
                    active.push(ActiveTrack {
                        channel: ch,
                        points: vec![RawPoint {
                            frame: f,
                            bin_k: pk.bin_k,
                            delta_parab: pk.delta_parab,
                            erb: pk.erb,
                            amp: pk.amp,
                            raw_phase: pk.raw_phase,
                            is_interior,
                        }],
                        last_frame: f,
                        last_erb: pk.erb,
                        last_amp: pk.amp,
                        last_phase: pk.raw_phase,
                    });
                }
            }
        }

        // Flush remaining tracks; discard 1-frame blips into residual
        for tr in active {
            if tr.points.len() >= 2 {
                finished_raw.push(tr);
            }
        }

        for raw_tr in finished_raw {
            completed_tracks.push(finalize_track(next_id, raw_tr, fft_size, hop_size, fs));
            next_id += 1;
        }
    }

    let tonal = TonalLayer {
        tracks: completed_tracks,
    };

    // Shared Synthesis Kernel subtraction: x_dust_raw = x_res - x_tonal
    let x_tonal = crate::resynth::synthesize_tonal_layer(
        &tonal,
        grid,
        total_samples,
        num_channels,
        1.0,
        LayerWarmthState::default(),
    );

    let mut dust_channels = Vec::with_capacity(num_channels);
    for (x_res, x_t) in residual.channels.iter().zip(x_tonal.iter()) {
        let d: Vec<f64> = x_res[..total_samples]
            .iter()
            .zip(x_t[..total_samples].iter())
            .map(|(&r, &t)| r - t)
            .collect();
        dust_channels.push(d);
    }

    (
        tonal,
        AudioBuffer {
            sample_rate: residual.sample_rate,
            channels: dust_channels,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symmetric_ma_7_preserves_constant_and_linear() {
        let vals = vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
        let smooth = symmetric_ma_7(&vals);
        for (a, b) in vals.iter().zip(smooth.iter()) {
            assert!((a - b).abs() < 1e-12);
        }
    }

    #[test]
    fn hann_centered_peak_recovers_exact_amplitude_and_phase() {
        let fs = 44100.0;
        let fft_size = 2048;
        let half_fft = fft_size / 2;
        // Non-bin-centered frequency
        let freq = 440.0;
        let amp_true = 0.73;
        let phi_center_true = 1.234;

        let hann: Vec<f64> = (0..fft_size)
            .map(|j| 0.5 * (1.0 - (2.0 * PI * j as f64 / fft_size as f64).cos()))
            .collect();

        let mut buf = vec![Complex::new(0.0, 0.0); fft_size];
        let mut active_sum = 0.0;
        for u in -(half_fft as isize)..(half_fft as isize) {
            let w = hann[(u + half_fft as isize) as usize];
            active_sum += w;
            let sample = amp_true * (2.0 * PI * freq * (u as f64) / fs + phi_center_true).cos();
            let slot = u.rem_euclid(fft_size as isize) as usize;
            buf[slot] = Complex::new(w * sample, 0.0);
        }

        let mut planner = FftPlanner::<f64>::new();
        let fft = planner.plan_fft_forward(fft_size);
        fft.process(&mut buf);

        let peaks = extract_frame_peaks(&buf, fft_size, fs, active_sum, 1e-8);
        assert_eq!(peaks.len(), 1);
        let p = &peaks[0];
        let est_freq = hz_from_erb(p.erb);
        assert!((est_freq - freq).abs() < 0.25, "est_freq={est_freq}");
        assert!((p.amp - amp_true).abs() < 0.005, "est_amp={}", p.amp);
        assert!(wrap_pi(p.raw_phase - phi_center_true).abs() < 0.01);
    }
}

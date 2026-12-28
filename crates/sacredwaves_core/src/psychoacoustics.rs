//! Plomp-Levelt dissonance gravity, missing-fundamental harmonics, sub-bass locking, and roughness modulation.

use std::collections::BTreeMap;
use std::f64::consts::PI;

use crate::ear_space::{erb_from_hz, hz_from_erb};
use crate::types::{PartialPoint, PartialTrack, PsychoParams, SoundAnatomy};

type PartialIndexEntry = (usize, usize, f64, f64);
type FramePartialMap = BTreeMap<(usize, usize), Vec<PartialIndexEntry>>;
type PartialPhaseEntry = (usize, usize, f64, f64, f64);
type FramePhasePartialMap = BTreeMap<(usize, usize), Vec<PartialPhaseEntry>>;
type FundamentalInfo = (f64, f64, f64);
type ChannelFundamentalMap = BTreeMap<usize, BTreeMap<usize, FundamentalInfo>>;

const PLOMP_A: f64 = 0.84;
const PLOMP_B: f64 = 1.38;
const PLOMP_S: f64 = 3.68;

#[inline]
fn plomp_r_max() -> f64 {
    (PLOMP_A / PLOMP_B).powf(PLOMP_A / (PLOMP_B - PLOMP_A))
        - (PLOMP_A / PLOMP_B).powf(PLOMP_B / (PLOMP_B - PLOMP_A))
}

/// Normalized Plomp–Levelt / Sethares critical-band roughness kernel in ERB coordinates.
/// Satisfies `r(delta_erb) == 0.0` for `delta_erb <= 0.0` and `0.0 <= r(delta_erb) <= 1.0`.
pub fn plomp_levelt_roughness(delta_erb: f64) -> f64 {
    if !delta_erb.is_finite() || delta_erb <= 0.0 {
        return 0.0;
    }
    let r_max = plomp_r_max();
    let val =
        ((-PLOMP_A * PLOMP_S * delta_erb).exp() - (-PLOMP_B * PLOMP_S * delta_erb).exp()) / r_max;
    val.clamp(0.0, 1.0)
}

/// Analytical derivative `dr / d(delta_erb)` for `delta_erb > 0.0`.
#[inline]
fn plomp_levelt_roughness_deriv(delta_erb: f64) -> f64 {
    if !delta_erb.is_finite() || delta_erb <= 0.0 {
        return 0.0;
    }
    let r_max = plomp_r_max();
    let alpha = PLOMP_A * PLOMP_S;
    let beta = PLOMP_B * PLOMP_S;
    (beta * (-beta * delta_erb).exp() - alpha * (-alpha * delta_erb).exp()) / r_max
}

/// Enforces `< cutoff_hz` sub-bass phase & pitch purity:
/// attenuates pitch/amplitude micro-drift and suppresses weaker beating partials within `0.35 ERB`.
pub fn apply_sub_clean_lock(anatomy: &mut SoundAnatomy, cutoff_hz: f64, strength: f64) {
    if !strength.is_finite() || !cutoff_hz.is_finite() || cutoff_hz <= 0.0 {
        return;
    }
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.0 {
        return;
    }
    let keep = 1.0 - s;

    // 1) Attenuate micro-drift on all sub partials below `cutoff_hz`.
    // Also index sub partials by `(channel, frame)` for local beating suppression.
    let mut per_ch_frame: FramePartialMap = BTreeMap::new();
    for (ti, track) in anatomy.tonal.tracks.iter_mut().enumerate() {
        for (pi, pt) in track.points.iter_mut().enumerate() {
            if hz_from_erb(pt.erb_smooth) < cutoff_hz {
                pt.erb_drift *= keep;
                pt.amp_drift *= keep;
                per_ch_frame
                    .entry((track.channel, pt.frame))
                    .or_default()
                    .push((ti, pi, pt.erb_smooth, pt.amp_smooth.abs()));
            }
        }
    }

    // 2) Suppress weaker competing sub beaters within `0.35 ERB` of each local strongest sub partial.
    const SUB_CLUSTER_ERB: f64 = 0.35;
    for (_key, mut candidates) in per_ch_frame {
        if candidates.len() < 2 {
            continue;
        }
        candidates.sort_by(|a, b| {
            b.3.partial_cmp(&a.3)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
                .then_with(|| a.1.cmp(&b.1))
        });

        let mut handled = vec![false; candidates.len()];
        for i in 0..candidates.len() {
            if handled[i] {
                continue;
            }
            handled[i] = true;
            let anchor_erb = candidates[i].2;
            for j in (i + 1)..candidates.len() {
                if handled[j] {
                    continue;
                }
                if (candidates[j].2 - anchor_erb).abs() <= SUB_CLUSTER_ERB {
                    handled[j] = true;
                    let (ti, pi, _, _) = candidates[j];
                    let pt = &mut anatomy.tonal.tracks[ti].points[pi];
                    pt.amp_smooth *= keep;
                    pt.amp_drift *= keep;
                }
            }
        }
    }
}

/// Step 1: Continuous sensory-dissonance gravity on upper partials (`>= cutoff_hz`).
/// Negative `effective_dissonance` pulls partials smoothly into consonance valleys;
/// positive `effective_dissonance` pushes partials toward peak roughness (`ΔE ≈ 0.25 ERB`).
fn apply_dissonance_gravity(
    anatomy: &mut SoundAnatomy,
    cutoff_hz: f64,
    effective_dissonance: f64,
    extreme_physics: bool,
) {
    if !effective_dissonance.is_finite() || effective_dissonance == 0.0 {
        return;
    }

    let max_disp = if extreme_physics { 4.0 } else { 1.5 };
    let min_upper_erb = if cutoff_hz > 0.0 {
        erb_from_hz(cutoff_hz)
    } else {
        0.0
    };
    let nyquist_hz = (anatomy.sample_rate.max(2) as f64) * 0.5;
    let max_erb = erb_from_hz(nyquist_hz).max(min_upper_erb + 0.1);

    // Group active upper partial points by `(channel, frame)`.
    let mut per_ch_frame: FramePartialMap = BTreeMap::new();
    for (ti, track) in anatomy.tonal.tracks.iter().enumerate() {
        for (pi, pt) in track.points.iter().enumerate() {
            if pt.amp_smooth > 1e-9
                && pt.erb_smooth.is_finite()
                && hz_from_erb(pt.erb_smooth) >= cutoff_hz
            {
                per_ch_frame
                    .entry((track.channel, pt.frame))
                    .or_default()
                    .push((ti, pi, pt.erb_smooth, pt.amp_smooth));
            }
        }
    }

    // Store per-point new ERB values before writing back so we can apply light temporal smoothing.
    let orig_erbs: Vec<Vec<f64>> = anatomy
        .tonal
        .tracks
        .iter()
        .map(|t| t.points.iter().map(|p| p.erb_smooth).collect())
        .collect();
    let mut target_erbs = orig_erbs.clone();

    let diss_sign = effective_dissonance.signum(); // -1 = consonance descent, +1 = roughness ascent
    let diss_mag = effective_dissonance.abs();
    let num_steps: usize = 10;
    let step_lr: f64 = 0.03 * diss_mag;
    let max_substep: f64 = 0.08 * diss_mag.max(1.0);

    for (_key, group) in per_ch_frame {
        if group.len() < 2 {
            continue;
        }
        let n = group.len();
        let amp_max = group.iter().map(|x| x.3).fold(0.0_f64, f64::max).max(1e-12);
        let init_erb: Vec<f64> = group.iter().map(|x| x.2).collect();
        let norm_amp: Vec<f64> = group
            .iter()
            .map(|x| (x.3 / amp_max).clamp(0.0, 1.0))
            .collect();
        let mut cur_erb = init_erb.clone();
        let mut next_erb = init_erb.clone();

        for _step in 0..num_steps {
            for i in 0..n {
                let mut grad = 0.0_f64;
                let mut weight_sum = 0.0_f64;
                for j in 0..n {
                    if i == j {
                        continue;
                    }
                    let w = norm_amp[j];
                    weight_sum += w;
                    let diff = cur_erb[i] - cur_erb[j];
                    let delta = diff.abs();
                    if delta < 1e-5 {
                        // Exact unison: already minimum roughness for consonance;
                        // break symmetry deterministically when pushing toward gritty rub.
                        if diss_sign > 0.0 {
                            let tie_dir = if i < j { -1.0 } else { 1.0 };
                            grad += w * PLOMP_S * tie_dir;
                        }
                    } else {
                        let d_r = plomp_levelt_roughness_deriv(delta);
                        grad += w * d_r * diff.signum();
                    }
                }
                let norm_grad = grad / weight_sum.max(1.0);
                // Consonance (diss_sign < 0) moves down gradient (-); clash (diss_sign > 0) moves up (+).
                let step_delta = (diss_sign * step_lr * norm_grad).clamp(-max_substep, max_substep);
                let displaced = (cur_erb[i] + step_delta)
                    .clamp(init_erb[i] - max_disp, init_erb[i] + max_disp)
                    .clamp(min_upper_erb, max_erb);
                next_erb[i] = displaced;
            }
            cur_erb.copy_from_slice(&next_erb);
        }

        for i in 0..n {
            let (ti, pi, _, _) = group[i];
            target_erbs[ti][pi] = cur_erb[i];
        }
    }

    // Light 3-tap temporal smoothing on displacement along each track to avoid frame-to-frame jitter.
    for (ti, track) in anatomy.tonal.tracks.iter_mut().enumerate() {
        let len = track.points.len();
        if len == 0 {
            continue;
        }
        let deltas: Vec<f64> = (0..len)
            .map(|pi| target_erbs[ti][pi] - orig_erbs[ti][pi])
            .collect();
        for (pi, pt) in track.points.iter_mut().enumerate() {
            if hz_from_erb(orig_erbs[ti][pi]) < cutoff_hz {
                continue;
            }
            let smoothed_delta = if len >= 3 && pi > 0 && pi + 1 < len {
                let prev_active = hz_from_erb(orig_erbs[ti][pi - 1]) >= cutoff_hz;
                let next_active = hz_from_erb(orig_erbs[ti][pi + 1]) >= cutoff_hz;
                if prev_active && next_active {
                    0.25 * deltas[pi - 1] + 0.5 * deltas[pi] + 0.25 * deltas[pi + 1]
                } else {
                    deltas[pi]
                }
            } else {
                deltas[pi]
            };
            let clamped_delta = smoothed_delta.clamp(-max_disp, max_disp);
            pt.erb_smooth = (orig_erbs[ti][pi] + clamped_delta).clamp(min_upper_erb, max_erb);
        }
    }
}

/// Step 2: Missing-fundamental harmonic illusion (`28 Hz .. 160 Hz` lowest strong tonal f0).
/// Synthesizes or reinforces phase-locked harmonics `2*f0, 3*f0, 4*f0` with weights
/// `[0.5, 0.35, 0.2] * strength` without attenuating physical `<100 Hz` energy.
fn apply_missing_fundamental(anatomy: &mut SoundAnatomy, strength: f64, extreme_physics: bool) {
    if !strength.is_finite() || strength <= 0.0 {
        return;
    }
    let max_mf = if extreme_physics { 2.0 } else { 1.0 };
    let mf = strength.clamp(0.0, max_mf);
    if mf <= 0.0 {
        return;
    }

    let nyquist_hz = (anatomy.sample_rate.max(2) as f64) * 0.49;
    let weights: [(usize, f64); 3] = [(2, 0.5 * mf), (3, 0.35 * mf), (4, 0.2 * mf)];

    // Collect frame max amplitude and candidate points in `[28.0 Hz .. 160.0 Hz]` per `(channel, frame)`.
    let mut frame_max_amp: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    let mut frame_points: FramePhasePartialMap = BTreeMap::new();

    for (ti, track) in anatomy.tonal.tracks.iter().enumerate() {
        for (pi, pt) in track.points.iter().enumerate() {
            if pt.amp_smooth <= 0.0 || !pt.erb_smooth.is_finite() {
                continue;
            }
            let key = (track.channel, pt.frame);
            let entry = frame_max_amp.entry(key).or_insert(0.0);
            if pt.amp_smooth > *entry {
                *entry = pt.amp_smooth;
            }
            frame_points.entry(key).or_default().push((
                ti,
                pi,
                pt.erb_smooth,
                pt.amp_smooth,
                pt.inst_phase,
            ));
        }
    }

    // Per channel, identify lowest strong f0 per frame.
    let mut per_ch_f0: ChannelFundamentalMap = BTreeMap::new();
    for ((ch, frame), pts) in &frame_points {
        let max_amp = *frame_max_amp.get(&(*ch, *frame)).unwrap_or(&0.0);
        if max_amp <= 1e-9 {
            continue;
        }
        let min_strong_amp = 0.05 * max_amp;
        let mut best: Option<(f64, f64, f64)> = None; // (f0_hz, amp, inst_phase)
        for &(_ti, _pi, erb, amp, phase) in pts {
            if amp < min_strong_amp {
                continue;
            }
            let hz = hz_from_erb(erb);
            if (28.0..=160.0).contains(&hz) {
                match best {
                    None => best = Some((hz, amp, phase)),
                    Some((best_hz, _, _)) if hz < best_hz => best = Some((hz, amp, phase)),
                    _ => {}
                }
            }
        }
        if let Some(f0) = best {
            per_ch_f0.entry(*ch).or_default().insert(*frame, f0);
        }
    }

    if per_ch_f0.is_empty() {
        return;
    }

    let mut next_id = anatomy.tonal.tracks.iter().map(|t| t.id).max().unwrap_or(0) + 1;
    let mut new_tracks: Vec<PartialTrack> = Vec::new();

    const MATCH_TOL_ERB: f64 = 0.15;

    for (ch, frames_map) in per_ch_f0 {
        for &(harm_mult, weight) in &weights {
            let mut active_points: Vec<PartialPoint> = Vec::new();
            let mut prev_frame: Option<usize> = None;

            for (&frame, &(f0_hz, f0_amp, f0_phase)) in &frames_map {
                let harm_hz = (harm_mult as f64) * f0_hz;
                if harm_hz >= nyquist_hz {
                    continue;
                }
                let harm_erb = erb_from_hz(harm_hz);
                let add_amp = (weight * f0_amp).max(0.0);
                if add_amp <= 1e-12 {
                    continue;
                }

                // Check if an existing partial in this `(ch, frame)` already occupies `harm_erb`.
                let mut existing_match: Option<(usize, usize)> = None;
                let mut best_dist = MATCH_TOL_ERB;
                if let Some(pts) = frame_points.get(&(ch, frame)) {
                    for &(ti, pi, erb, _amp, _phase) in pts {
                        let d = (erb - harm_erb).abs();
                        if d <= best_dist {
                            best_dist = d;
                            existing_match = Some((ti, pi));
                        }
                    }
                }

                if let Some((ti, pi)) = existing_match {
                    anatomy.tonal.tracks[ti].points[pi].amp_smooth += add_amp;
                    // Flush any in-progress synthetic segment.
                    if !active_points.is_empty() {
                        let onset_frame = active_points[0].frame;
                        let onset_phase = active_points[0].inst_phase;
                        new_tracks.push(PartialTrack {
                            id: next_id,
                            channel: ch,
                            onset_frame,
                            onset_phase,
                            points: std::mem::take(&mut active_points),
                        });
                        next_id += 1;
                    }
                    prev_frame = None;
                } else {
                    // Break track on frame gaps > 1.
                    if let Some(pf) = prev_frame {
                        if frame > pf + 1 && !active_points.is_empty() {
                            let onset_frame = active_points[0].frame;
                            let onset_phase = active_points[0].inst_phase;
                            new_tracks.push(PartialTrack {
                                id: next_id,
                                channel: ch,
                                onset_frame,
                                onset_phase,
                                points: std::mem::take(&mut active_points),
                            });
                            next_id += 1;
                        }
                    }
                    let harm_phase = ((harm_mult as f64) * f0_phase).rem_euclid(2.0 * PI);
                    active_points.push(PartialPoint {
                        frame,
                        erb_smooth: harm_erb,
                        erb_drift: 0.0,
                        amp_smooth: add_amp,
                        amp_drift: 0.0,
                        inst_phase: harm_phase,
                    });
                    prev_frame = Some(frame);
                }
            }

            if !active_points.is_empty() {
                let onset_frame = active_points[0].frame;
                let onset_phase = active_points[0].inst_phase;
                new_tracks.push(PartialTrack {
                    id: next_id,
                    channel: ch,
                    onset_frame,
                    onset_phase,
                    points: active_points,
                });
                next_id += 1;
            }
        }
    }

    anatomy.tonal.tracks.extend(new_tracks);
}

/// Step 4: Critical-band roughness trajectories on upper partials and dust envelopes (`>= cutoff_hz`).
/// Modulates at critical-band beating rates (`25–65 Hz` across mid/high ERBs) while enforcing
/// `amp_smooth + amp_drift >= 0.0` and non-negative dust envelopes.
fn apply_roughness_trajectories(
    anatomy: &mut SoundAnatomy,
    cutoff_hz: f64,
    roughness_boost: f64,
    extreme_physics: bool,
) {
    if !roughness_boost.is_finite() || roughness_boost <= 0.0 {
        return;
    }
    let max_rb = if extreme_physics { 4.0 } else { 2.0 };
    let rb = roughness_boost.clamp(0.0, max_rb);
    if rb <= 0.0 {
        return;
    }

    let sr = anatomy.sample_rate.max(1) as f64;
    let hop = anatomy.grid.hop_size.max(1) as f64;
    let cutoff_erb = erb_from_hz(cutoff_hz.max(0.0));
    let max_erb = erb_from_hz(sr * 0.5).max(cutoff_erb + 1.0);
    let erb_span = (max_erb - cutoff_erb).max(1.0);
    let depth = (0.35 * rb).clamp(0.0, 0.95);

    // Modulate upper-band tonal partial `amp_drift`.
    for track in &mut anatomy.tonal.tracks {
        let phase_offset = ((track.id as f64) * 0.618_033_988_75).fract() * 2.0 * PI;
        for pt in &mut track.points {
            if hz_from_erb(pt.erb_smooth) < cutoff_hz {
                continue;
            }
            let norm_erb = ((pt.erb_smooth - cutoff_erb) / erb_span).clamp(0.0, 1.0);
            let beat_hz = 25.0 + 40.0 * norm_erb; // [25.0 .. 65.0] Hz
            let t = (pt.frame as f64 * hop) / sr;
            let mod_wave = (2.0 * PI * beat_hz * t + phase_offset).sin();
            let base_amp = pt.amp_smooth.max(0.0);
            let candidate_drift = pt.amp_drift + depth * base_amp * mod_wave;
            pt.amp_drift = candidate_drift.clamp(-base_amp, base_amp * (1.0 + depth));
        }
    }

    // Modulate upper-band dust envelopes (`>= cutoff_hz`).
    let num_bands = anatomy.grid.num_bands;
    for ch in 0..anatomy.dust.band_envelopes.len() {
        let ch_bands = &mut anatomy.dust.band_envelopes[ch];
        for (b, frames) in ch_bands.iter_mut().enumerate() {
            let band_hz = if b < anatomy.grid.band_center_hz.len() {
                anatomy.grid.band_center_hz[b]
            } else if b < anatomy.grid.band_center_erb.len() {
                hz_from_erb(anatomy.grid.band_center_erb[b])
            } else if num_bands > 0 {
                let frac = (b as f64 + 0.5) / (num_bands as f64);
                hz_from_erb(cutoff_erb * frac)
            } else {
                0.0
            };
            if band_hz < cutoff_hz {
                continue;
            }
            let band_erb = erb_from_hz(band_hz);
            let norm_erb = ((band_erb - cutoff_erb) / erb_span).clamp(0.0, 1.0);
            let beat_hz = 25.0 + 40.0 * norm_erb;
            let phase_offset = ((b as f64) * 0.381_966_011_25).fract() * 2.0 * PI;
            for (f, env) in frames.iter_mut().enumerate() {
                let t = (f as f64 * hop) / sr;
                let mod_wave = (2.0 * PI * beat_hz * t + phase_offset).sin();
                let mod_factor = (1.0 + depth * mod_wave).clamp(0.0, 1.0 + depth);
                *env = (*env * mod_factor).max(0.0);
            }
        }
    }
}

/// Applies all Phase 3 psychoacoustic & cochlear illusion transforms in canonical §5.3 order:
/// 1) Continuous sensory-dissonance gravity (`>= sub_clean_cutoff_hz`)
/// 2) Missing-fundamental harmonic illusion (`2*f0, 3*f0, 4*f0` for `f0 in [28..160] Hz`)
/// 3) Clean-sub lock (`< sub_clean_cutoff_hz`)
/// 4) Critical-band roughness trajectories (`>= sub_clean_cutoff_hz`)
pub fn apply_psychoacoustics(
    anatomy: &SoundAnatomy,
    psycho: &PsychoParams,
    blend_clash: f64,
    sub_lock: f64,
    extreme_physics: bool,
) -> SoundAnatomy {
    let mut out = anatomy.clone();

    let cutoff_hz = if psycho.sub_clean_cutoff_hz.is_finite() && psycho.sub_clean_cutoff_hz >= 0.0 {
        psycho.sub_clean_cutoff_hz
    } else {
        100.0
    };

    let sub_lock_clean = if sub_lock.is_finite() { sub_lock } else { 0.0 };
    let psycho_sub_clean = if psycho.sub_clean_strength.is_finite() {
        psycho.sub_clean_strength
    } else {
        0.0
    };
    let effective_sub_clean = sub_lock_clean.max(psycho_sub_clean).clamp(0.0, 1.0);

    let max_diss = if extreme_physics { 3.0 } else { 1.0 };
    let clash_clean = if blend_clash.is_finite() {
        blend_clash
    } else {
        0.0
    };
    let gravity_clean = if psycho.dissonance_gravity.is_finite() {
        psycho.dissonance_gravity
    } else {
        0.0
    };
    let effective_dissonance = (clash_clean + gravity_clean).clamp(-max_diss, max_diss);

    // 1) Continuous sensory-dissonance gravity (never touches < cutoff_hz).
    if effective_dissonance != 0.0 {
        apply_dissonance_gravity(&mut out, cutoff_hz, effective_dissonance, extreme_physics);
    }

    // 2) Missing-fundamental harmonic illusion (does not attenuate < 100 Hz physical energy).
    if psycho.missing_fundamental > 0.0 {
        apply_missing_fundamental(&mut out, psycho.missing_fundamental, extreme_physics);
    }

    // 3) Clean-sub lock (< cutoff_hz drift & beating suppression).
    if effective_sub_clean > 0.0 {
        apply_sub_clean_lock(&mut out, cutoff_hz, effective_sub_clean);
    }

    // 4) Critical-band roughness trajectories (>= cutoff_hz).
    if psycho.roughness_boost > 0.0 {
        apply_roughness_trajectories(&mut out, cutoff_hz, psycho.roughness_boost, extreme_physics);
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{DustLayer, EarGrid, LayerWarmthState, TonalLayer, TransientLayer};

    fn make_test_anatomy(tracks: Vec<PartialTrack>, num_frames: usize) -> SoundAnatomy {
        let num_bands = 8;
        let band_center_hz: Vec<f64> = (0..num_bands)
            .map(|b| 50.0 * 2.0_f64.powf(b as f64))
            .collect();
        let band_center_erb: Vec<f64> = band_center_hz.iter().map(|&f| erb_from_hz(f)).collect();
        let band_bandwidth_hz = vec![50.0; num_bands];
        let grid = EarGrid {
            sample_rate: 48_000,
            fft_size: 2048,
            hop_size: 512,
            num_bands,
            band_center_erb,
            band_center_hz,
            band_bandwidth_hz,
            band_weights: vec![],
        };
        let env = vec![vec![vec![0.25; num_frames]; num_bands]];
        SoundAnatomy {
            sample_rate: 48_000,
            num_channels: 1,
            total_samples: num_frames * 512,
            grid,
            tonal: TonalLayer { tracks },
            transients: TransientLayer { events: vec![] },
            dust: DustLayer {
                num_frames,
                orig_band_envelopes: env.clone(),
                band_envelopes: env,
                raw_residual: vec![vec![0.0; num_frames * 512]],
            },
            tonal_warmth: LayerWarmthState::default(),
            transient_warmth: LayerWarmthState::default(),
            dust_warmth: LayerWarmthState::default(),
        }
    }

    #[test]
    fn plomp_levelt_bounds_and_peak() {
        assert_eq!(plomp_levelt_roughness(0.0), 0.0);
        assert_eq!(plomp_levelt_roughness(-0.5), 0.0);
        assert_eq!(plomp_levelt_roughness(f64::NAN), 0.0);
        for i in 0..500 {
            let d = (i as f64) * 0.02;
            let r = plomp_levelt_roughness(d);
            assert!((0.0..=1.0).contains(&r), "r({d}) = {r} out of [0,1]");
        }
        let peak = plomp_levelt_roughness(0.25);
        assert!(peak > 0.99, "peak near 0.25 ERB should be ~1.0, got {peak}");
    }

    #[test]
    fn sub_clean_lock_zeroes_drift_and_suppresses_beaters() {
        let sub_main = PartialTrack {
            id: 1,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: vec![PartialPoint {
                frame: 0,
                erb_smooth: erb_from_hz(55.0),
                erb_drift: 0.12,
                amp_smooth: 0.8,
                amp_drift: 0.09,
                inst_phase: 0.2,
            }],
        };
        let sub_beater = PartialTrack {
            id: 2,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: vec![PartialPoint {
                frame: 0,
                erb_smooth: erb_from_hz(55.0) + 0.15,
                erb_drift: 0.05,
                amp_smooth: 0.3,
                amp_drift: 0.02,
                inst_phase: 0.5,
            }],
        };
        let upper = PartialTrack {
            id: 3,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: vec![PartialPoint {
                frame: 0,
                erb_smooth: erb_from_hz(440.0),
                erb_drift: 0.22,
                amp_smooth: 0.6,
                amp_drift: 0.1,
                inst_phase: 1.0,
            }],
        };

        let mut anatomy = make_test_anatomy(vec![sub_main, sub_beater, upper], 1);
        apply_sub_clean_lock(&mut anatomy, 100.0, 1.0);

        let p0 = &anatomy.tonal.tracks[0].points[0];
        assert_eq!(p0.erb_drift, 0.0);
        assert_eq!(p0.amp_drift, 0.0);
        assert!((p0.amp_smooth - 0.8).abs() < 1e-12);

        let p1 = &anatomy.tonal.tracks[1].points[0];
        assert_eq!(p1.erb_drift, 0.0);
        assert_eq!(p1.amp_drift, 0.0);
        assert_eq!(p1.amp_smooth, 0.0);

        let p2 = &anatomy.tonal.tracks[2].points[0];
        assert!((p2.erb_drift - 0.22).abs() < 1e-12);
        assert!((p2.amp_drift - 0.1).abs() < 1e-12);
    }

    #[test]
    fn dissonance_gravity_protects_sub_and_moves_upper_appropriately() {
        let sub = PartialTrack {
            id: 1,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: vec![PartialPoint {
                frame: 0,
                erb_smooth: erb_from_hz(55.0),
                erb_drift: 0.1,
                amp_smooth: 0.9,
                amp_drift: 0.05,
                inst_phase: 0.0,
            }],
        };
        let e1 = erb_from_hz(440.0);
        let e2 = e1 + 0.45; // rough interval (> 0.25 ERB)
        let u1 = PartialTrack {
            id: 2,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: vec![PartialPoint {
                frame: 0,
                erb_smooth: e1,
                erb_drift: 0.0,
                amp_smooth: 0.5,
                amp_drift: 0.0,
                inst_phase: 0.0,
            }],
        };
        let u2 = PartialTrack {
            id: 3,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: vec![PartialPoint {
                frame: 0,
                erb_smooth: e2,
                erb_drift: 0.0,
                amp_smooth: 0.5,
                amp_drift: 0.0,
                inst_phase: 0.0,
            }],
        };
        let anatomy = make_test_anatomy(vec![sub, u1, u2], 1);

        // Consonance pull (-1.0) should separate partials farther apart (> 0.45 ERB).
        let p_cons = PsychoParams {
            dissonance_gravity: -1.0,
            sub_clean_strength: 1.0,
            ..Default::default()
        };
        let out_cons = apply_psychoacoustics(&anatomy, &p_cons, 0.0, 1.0, false);
        let d_cons = (out_cons.tonal.tracks[2].points[0].erb_smooth
            - out_cons.tonal.tracks[1].points[0].erb_smooth)
            .abs();
        assert!(
            d_cons > 0.45,
            "consonance should widen from 0.45 ERB, got {d_cons}"
        );
        assert!((out_cons.tonal.tracks[0].points[0].erb_smooth - erb_from_hz(55.0)).abs() < 1e-12);
        assert_eq!(out_cons.tonal.tracks[0].points[0].erb_drift, 0.0);

        // Gritty rub (+1.0) should pull 0.45 ERB closer toward peak roughness (~0.25 ERB).
        let p_clash = PsychoParams {
            dissonance_gravity: 1.0,
            sub_clean_strength: 1.0,
            ..Default::default()
        };
        let out_clash = apply_psychoacoustics(&anatomy, &p_clash, 0.0, 1.0, false);
        let d_clash = (out_clash.tonal.tracks[2].points[0].erb_smooth
            - out_clash.tonal.tracks[1].points[0].erb_smooth)
            .abs();
        assert!(
            (0.20..0.45).contains(&d_clash),
            "clash should converge toward ~0.25 ERB, got {d_clash}"
        );
        assert!((out_clash.tonal.tracks[0].points[0].erb_smooth - erb_from_hz(55.0)).abs() < 1e-12);
    }

    #[test]
    fn missing_fundamental_adds_harmonics_without_attenuating_sub() {
        let f0_hz = 60.0;
        let f0_track = PartialTrack {
            id: 1,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.3,
            points: vec![
                PartialPoint {
                    frame: 0,
                    erb_smooth: erb_from_hz(f0_hz),
                    erb_drift: 0.0,
                    amp_smooth: 0.8,
                    amp_drift: 0.0,
                    inst_phase: 0.3,
                },
                PartialPoint {
                    frame: 1,
                    erb_smooth: erb_from_hz(f0_hz),
                    erb_drift: 0.0,
                    amp_smooth: 0.8,
                    amp_drift: 0.0,
                    inst_phase: 0.7,
                },
            ],
        };
        let anatomy = make_test_anatomy(vec![f0_track], 2);
        let psycho = PsychoParams {
            missing_fundamental: 0.5,
            ..Default::default()
        };
        let out = apply_psychoacoustics(&anatomy, &psycho, 0.0, 0.0, false);

        // Original 60 Hz track amplitude preserved untouched.
        assert!((out.tonal.tracks[0].points[0].amp_smooth - 0.8).abs() < 1e-12);
        assert_eq!(out.tonal.tracks.len(), 4); // f0 + 2*f0, 3*f0, 4*f0

        let expected = [(120.0, 0.4), (180.0, 0.28), (240.0, 0.16)];
        for (i, &(hz, amp)) in expected.iter().enumerate() {
            let pt = &out.tonal.tracks[i + 1].points[0];
            assert!((hz_from_erb(pt.erb_smooth) - hz).abs() < 1e-6);
            assert!((pt.amp_smooth - amp * 0.5).abs() < 1e-12);
        }

        // Also supports deep 28..44 Hz sub-bass fundamentals (e.g., 35 Hz).
        let deep_sub = PartialTrack {
            id: 1,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: vec![PartialPoint {
                frame: 0,
                erb_smooth: erb_from_hz(35.0),
                erb_drift: 0.0,
                amp_smooth: 0.8,
                amp_drift: 0.0,
                inst_phase: 0.0,
            }],
        };
        let deep_out = apply_psychoacoustics(
            &make_test_anatomy(vec![deep_sub], 1),
            &PsychoParams {
                missing_fundamental: 1.0,
                ..Default::default()
            },
            0.0,
            0.0,
            false,
        );
        assert_eq!(deep_out.tonal.tracks.len(), 4);
        assert!((hz_from_erb(deep_out.tonal.tracks[1].points[0].erb_smooth) - 70.0).abs() < 1e-6);
    }

    #[test]
    fn roughness_trajectories_keep_amplitudes_nonnegative_and_sub_untouched() {
        let sub = PartialTrack {
            id: 1,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: (0..10)
                .map(|f| PartialPoint {
                    frame: f,
                    erb_smooth: erb_from_hz(60.0),
                    erb_drift: 0.0,
                    amp_smooth: 0.5,
                    amp_drift: 0.0,
                    inst_phase: 0.0,
                })
                .collect(),
        };
        let upper = PartialTrack {
            id: 2,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: (0..10)
                .map(|f| PartialPoint {
                    frame: f,
                    erb_smooth: erb_from_hz(1500.0),
                    erb_drift: 0.0,
                    amp_smooth: 0.5,
                    amp_drift: 0.0,
                    inst_phase: 0.0,
                })
                .collect(),
        };
        let anatomy = make_test_anatomy(vec![sub, upper], 10);
        let psycho = PsychoParams {
            roughness_boost: 1.5,
            ..Default::default()
        };
        let out = apply_psychoacoustics(&anatomy, &psycho, 0.0, 0.0, false);

        for pt in &out.tonal.tracks[0].points {
            assert_eq!(pt.amp_drift, 0.0);
        }
        let mut any_nonzero = false;
        for pt in &out.tonal.tracks[1].points {
            assert!(pt.amp_smooth + pt.amp_drift >= 0.0);
            if pt.amp_drift.abs() > 1e-6 {
                any_nonzero = true;
            }
        }
        assert!(any_nonzero);
        // Sub dust band 0 (50 Hz) untouched, upper dust bands >= 100 Hz non-negative.
        for &v in &out.dust.band_envelopes[0][0] {
            assert!((v - 0.25).abs() < 1e-12);
        }
        for band in &out.dust.band_envelopes[0] {
            for &v in band {
                assert!(v >= 0.0 && v.is_finite());
            }
        }
    }

    #[test]
    fn identity_and_extreme_physics_bounds() {
        let e1 = erb_from_hz(300.0);
        let t1 = PartialTrack {
            id: 1,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: vec![PartialPoint {
                frame: 0,
                erb_smooth: e1,
                erb_drift: 0.05,
                amp_smooth: 0.7,
                amp_drift: 0.02,
                inst_phase: 0.1,
            }],
        };
        let t2 = PartialTrack {
            id: 2,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: vec![PartialPoint {
                frame: 0,
                erb_smooth: e1 + 0.5,
                erb_drift: -0.04,
                amp_smooth: 0.7,
                amp_drift: -0.01,
                inst_phase: 0.2,
            }],
        };
        let anatomy = make_test_anatomy(vec![t1, t2], 1);

        // Default params = exact mathematical identity.
        let id_out = apply_psychoacoustics(&anatomy, &PsychoParams::default(), 0.0, 0.0, false);
        assert_eq!(id_out.tonal.tracks.len(), anatomy.tonal.tracks.len());
        for (a, b) in anatomy.tonal.tracks.iter().zip(id_out.tonal.tracks.iter()) {
            for (pa, pb) in a.points.iter().zip(b.points.iter()) {
                assert_eq!(pa.erb_smooth, pb.erb_smooth);
                assert_eq!(pa.erb_drift, pb.erb_drift);
                assert_eq!(pa.amp_smooth, pb.amp_smooth);
                assert_eq!(pa.amp_drift, pb.amp_drift);
            }
        }

        // Non-extreme displacement bounded by 1.5 ERB; extreme bounded by 4.0 ERB, all finite.
        let p = PsychoParams {
            dissonance_gravity: -5.0,
            roughness_boost: 10.0,
            ..Default::default()
        };
        let clamped_out = apply_psychoacoustics(&anatomy, &p, -5.0, 0.5, false);
        let extreme_out = apply_psychoacoustics(&anatomy, &p, -5.0, 0.5, true);
        for (i, tr) in clamped_out.tonal.tracks.iter().enumerate() {
            let orig = anatomy.tonal.tracks[i].points[0].erb_smooth;
            let disp = (tr.points[0].erb_smooth - orig).abs();
            assert!(disp <= 1.5 + 1e-12 && tr.points[0].erb_smooth.is_finite());
        }
        for (i, tr) in extreme_out.tonal.tracks.iter().enumerate() {
            let orig = anatomy.tonal.tracks[i].points[0].erb_smooth;
            let disp = (tr.points[0].erb_smooth - orig).abs();
            assert!(disp <= 4.0 + 1e-12 && tr.points[0].erb_smooth.is_finite());
        }
    }
}

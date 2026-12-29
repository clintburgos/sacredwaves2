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
        let mut i = 0;
        while i < candidates.len() {
            if !handled[i] {
                handled[i] = true;
                let anchor_erb = candidates[i].2;
                for (h_slot, &(ti, pi, erb, _)) in
                    handled[i + 1..].iter_mut().zip(candidates[i + 1..].iter())
                {
                    if !*h_slot && (erb - anchor_erb).abs() <= SUB_CLUSTER_ERB {
                        *h_slot = true;
                        let pt = &mut anatomy.tonal.tracks[ti].points[pi];
                        pt.amp_smooth *= keep;
                        pt.amp_drift *= keep;
                    }
                }
            }
            i += 1;
        }
    }
}

/// Stereo-pooled continuous sensory-dissonance gravity on upper partials (`>= cutoff_hz`).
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
    let pool_stereo = anatomy.num_channels == 2;

    // Group active upper partial points by `frame` when stereo (pooling L+R to preserve balance)
    // or `(channel, frame)` otherwise.
    let mut per_group: FramePartialMap = BTreeMap::new();
    for (ti, track) in anatomy.tonal.tracks.iter().enumerate() {
        let group_ch = if pool_stereo { 0 } else { track.channel };
        for (pi, pt) in track.points.iter().enumerate() {
            if pt.amp_smooth > 1e-9
                && pt.erb_smooth.is_finite()
                && hz_from_erb(pt.erb_smooth) >= cutoff_hz
            {
                per_group.entry((group_ch, pt.frame)).or_default().push((
                    ti,
                    pi,
                    pt.erb_smooth,
                    pt.amp_smooth,
                ));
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

    for (_key, group) in per_group {
        // Cluster opposite-channel coincident partials (within 0.05 ERB) into a single pooled
        // oscillator so symmetric or panned stereo chords receive identical L/R ERB shifts.
        struct PooledCluster {
            erb: f64,
            amp: f64,
            members: Vec<(usize, usize)>,
        }
        let mut clusters: Vec<PooledCluster> = Vec::new();
        for &(ti, pi, erb, amp) in &group {
            let ch = anatomy.tonal.tracks[ti].channel;
            if pool_stereo {
                if let Some(cluster) = clusters.iter_mut().find(|c| {
                    (c.erb - erb).abs() < 0.05
                        && c.members
                            .iter()
                            .all(|&(mti, _)| anatomy.tonal.tracks[mti].channel != ch)
                }) {
                    let total_amp = cluster.amp + amp;
                    if total_amp > 0.0 {
                        cluster.erb = (cluster.erb * cluster.amp + erb * amp) / total_amp;
                    }
                    cluster.amp = total_amp;
                    cluster.members.push((ti, pi));
                    continue;
                }
            }
            clusters.push(PooledCluster {
                erb,
                amp,
                members: vec![(ti, pi)],
            });
        }

        if clusters.len() < 2 {
            continue;
        }
        let amp_max = clusters
            .iter()
            .map(|c| c.amp)
            .fold(0.0_f64, f64::max)
            .max(1e-12);
        let init_erb: Vec<f64> = clusters.iter().map(|c| c.erb).collect();
        let norm_amp: Vec<f64> = clusters
            .iter()
            .map(|c| (c.amp / amp_max).clamp(0.0, 1.0))
            .collect();
        let mut cur_erb = init_erb.clone();
        let mut next_erb = init_erb.clone();

        for _step in 0..num_steps {
            for (i, (next_slot, &init_e)) in next_erb.iter_mut().zip(init_erb.iter()).enumerate() {
                let cur_i = cur_erb[i];
                let mut grad = 0.0_f64;
                let mut weight_sum = 0.0_f64;
                for (j, (&cur_j, &w)) in cur_erb.iter().zip(norm_amp.iter()).enumerate() {
                    if i == j {
                        continue;
                    }
                    weight_sum += w;
                    let diff = cur_i - cur_j;
                    let delta = diff.abs();
                    if delta < 1e-5 {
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
                let step_delta = (diss_sign * step_lr * norm_grad).clamp(-max_substep, max_substep);
                let displaced = (cur_i + step_delta)
                    .clamp(init_e - max_disp, init_e + max_disp)
                    .clamp(min_upper_erb, max_erb);
                *next_slot = displaced;
            }
            cur_erb.copy_from_slice(&next_erb);
        }

        for (c, final_erb) in clusters.iter().zip(cur_erb) {
            let delta = final_erb - c.erb;
            for &(ti, pi) in &c.members {
                target_erbs[ti][pi] = (orig_erbs[ti][pi] + delta).clamp(min_upper_erb, max_erb);
            }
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

    let orig_track_count = anatomy.tonal.tracks.len();
    let mut next_id = anatomy.tonal.tracks.iter().map(|t| t.id).max().unwrap_or(0) + 1;
    let mut new_tracks: Vec<PartialTrack> = Vec::new();
    let mut existing_additions: Vec<(usize, usize, usize, usize, f64)> = Vec::new();
    let mut frame_sum_before: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    let mut frame_sum_after: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    for ((ch, frame), pts) in &frame_points {
        let sum: f64 = pts.iter().map(|&(_, _, _, amp, _)| amp.max(0.0)).sum();
        frame_sum_before.insert((*ch, *frame), sum);
        frame_sum_after.insert((*ch, *frame), sum);
    }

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
                let mut existing_match: Option<(usize, usize, f64)> = None;
                let mut best_dist = MATCH_TOL_ERB;
                if let Some(pts) = frame_points.get(&(ch, frame)) {
                    for &(ti, pi, erb, amp, _phase) in pts {
                        let d = (erb - harm_erb).abs();
                        if d <= best_dist {
                            best_dist = d;
                            existing_match = Some((ti, pi, amp));
                        }
                    }
                }

                if let Some((ti, pi, orig_amp)) = existing_match {
                    let reinforce_amp = (add_amp - orig_amp).max(0.0);
                    if reinforce_amp > 1e-12 {
                        existing_additions.push((ti, pi, ch, frame, reinforce_amp));
                        *frame_sum_after.entry((ch, frame)).or_insert(0.0) += reinforce_amp;
                    }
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
                    *frame_sum_after.entry((ch, frame)).or_insert(0.0) += add_amp;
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

    // Gentle auto-headroom compensation applied strictly to newly added harmonic amplitudes
    // (`existing_additions` + `new_tracks`), preserving 100% of every pre-existing partial.
    let mut frame_comp: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    for (key, &sum_after) in &frame_sum_after {
        let sum_before = frame_sum_before.get(key).copied().unwrap_or(0.0);
        if sum_after > sum_before && sum_before > 1e-12 && sum_after > 1e-12 {
            let ratio = (sum_before / sum_after).clamp(0.0, 1.0);
            let comp = ratio.powf(0.75).max(0.5);
            frame_comp.insert(*key, comp);
        }
    }
    for (ti, pi, ch, frame, add_amp) in existing_additions {
        let comp = frame_comp.get(&(ch, frame)).copied().unwrap_or(1.0);
        anatomy.tonal.tracks[ti].points[pi].amp_smooth += add_amp * comp;
    }
    if !frame_comp.is_empty() {
        for track in &mut anatomy.tonal.tracks[orig_track_count..] {
            for pt in &mut track.points {
                if let Some(&comp) = frame_comp.get(&(track.channel, pt.frame)) {
                    pt.amp_smooth *= comp;
                    pt.amp_drift *= comp;
                }
            }
        }
    }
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
    for ch_bands in &mut anatomy.dust.band_envelopes {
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

/// Folds stereo `< cutoff_hz` tonal partials and dust band envelopes to mono phase/energy alignment.
pub fn apply_sub_mono_fold(anatomy: &mut SoundAnatomy, cutoff_hz: f64) {
    if anatomy.num_channels != 2 || !cutoff_hz.is_finite() || cutoff_hz <= 0.0 {
        return;
    }

    // 1) Fold `< cutoff_hz` dust envelopes symmetrically: 0.5 * (L + R).
    if anatomy.dust.band_envelopes.len() >= 2 {
        let (left_ch, right_ch) = anatomy.dust.band_envelopes.split_at_mut(1);
        for (b, (left_band, right_band)) in left_ch[0]
            .iter_mut()
            .zip(right_ch[0].iter_mut())
            .enumerate()
        {
            let band_hz = anatomy
                .grid
                .band_center_hz
                .get(b)
                .copied()
                .or_else(|| anatomy.grid.band_center_erb.get(b).map(|&e| hz_from_erb(e)))
                .unwrap_or(1000.0);
            if band_hz < cutoff_hz {
                for (vl, vr) in left_band.iter_mut().zip(right_band.iter_mut()) {
                    let avg = 0.5 * (vl.max(0.0) + vr.max(0.0));
                    *vl = avg;
                    *vr = avg;
                }
            }
        }
    }

    // 2) Fold `< cutoff_hz` tonal tracks symmetrically across L and R.
    let mut sub_indices: Vec<usize> = Vec::new();
    for (ti, tr) in anatomy.tonal.tracks.iter().enumerate() {
        if tr.channel < 2
            && tr
                .points
                .iter()
                .any(|pt| hz_from_erb(pt.erb_smooth) < cutoff_hz && pt.amp_smooth > 1e-12)
        {
            sub_indices.push(ti);
        }
    }
    if sub_indices.is_empty() {
        return;
    }

    let track_meta: Vec<(usize, usize, f64, f64)> = sub_indices
        .iter()
        .map(|&ti| {
            let tr = &anatomy.tonal.tracks[ti];
            let sub_pts: Vec<&PartialPoint> = tr
                .points
                .iter()
                .filter(|pt| hz_from_erb(pt.erb_smooth) < cutoff_hz)
                .collect();
            let mean_erb = if sub_pts.is_empty() {
                0.0
            } else {
                sub_pts.iter().map(|p| p.erb_smooth).sum::<f64>() / (sub_pts.len() as f64)
            };
            let peak_amp = sub_pts
                .iter()
                .map(|p| (p.amp_smooth + p.amp_drift).max(0.0))
                .fold(0.0_f64, f64::max);
            (tr.channel, tr.onset_frame, mean_erb, peak_amp)
        })
        .collect();

    let mut paired = vec![false; sub_indices.len()];
    let mut next_id = anatomy.tonal.tracks.iter().map(|t| t.id).max().unwrap_or(0) + 1;
    let mut cloned_tracks: Vec<PartialTrack> = Vec::new();

    for (i, (&ti_l, &meta_i)) in sub_indices.iter().zip(track_meta.iter()).enumerate() {
        if paired[i] || meta_i.0 != 0 {
            continue;
        }
        let mut best_j: Option<usize> = None;
        let mut best_dist = 0.45_f64;
        for (j, (&is_paired, &meta_j)) in paired.iter().zip(track_meta.iter()).enumerate() {
            if is_paired || meta_j.0 != 1 {
                continue;
            }
            if meta_i.1.abs_diff(meta_j.1) > 2 {
                continue;
            }
            let d_erb = (meta_i.2 - meta_j.2).abs();
            if d_erb <= best_dist {
                best_dist = d_erb;
                best_j = Some(j);
            }
        }

        if let Some(j) = best_j {
            paired[i] = true;
            paired[j] = true;
            let ti_r = sub_indices[j];
            let l_stronger = meta_i.3 >= track_meta[j].3;

            let (low, high) = if ti_l < ti_r {
                let (a, b) = anatomy.tonal.tracks.split_at_mut(ti_r);
                (&mut a[ti_l], &mut b[0])
            } else {
                let (a, b) = anatomy.tonal.tracks.split_at_mut(ti_l);
                (&mut b[0], &mut a[ti_r])
            };
            let (tr_l, tr_r) = if ti_l < ti_r {
                (low, high)
            } else {
                (high, low)
            };

            let ref_onset_phase = if l_stronger {
                tr_l.onset_phase
            } else {
                tr_r.onset_phase
            };
            tr_l.onset_phase = ref_onset_phase;
            tr_r.onset_phase = ref_onset_phase;

            // Index right frames by frame index for O(1) matching.
            let r_by_frame: BTreeMap<usize, usize> = tr_r
                .points
                .iter()
                .enumerate()
                .map(|(idx, pt)| (pt.frame, idx))
                .collect();

            for pl in &mut tr_l.points {
                if hz_from_erb(pl.erb_smooth) >= cutoff_hz {
                    continue;
                }
                if let Some(&rj) = r_by_frame.get(&pl.frame) {
                    let pr = &mut tr_r.points[rj];
                    let avg_erb = 0.5 * (pl.erb_smooth + pr.erb_smooth);
                    let avg_erb_drift = 0.5 * (pl.erb_drift + pr.erb_drift);
                    let avg_amp = 0.5 * (pl.amp_smooth + pr.amp_smooth);
                    let avg_amp_drift = 0.5 * (pl.amp_drift + pr.amp_drift);
                    let ref_phase = if l_stronger {
                        pl.inst_phase
                    } else {
                        pr.inst_phase
                    };
                    pl.erb_smooth = avg_erb;
                    pr.erb_smooth = avg_erb;
                    pl.erb_drift = avg_erb_drift;
                    pr.erb_drift = avg_erb_drift;
                    pl.amp_smooth = avg_amp;
                    pr.amp_smooth = avg_amp;
                    pl.amp_drift = avg_amp_drift;
                    pr.amp_drift = avg_amp_drift;
                    pl.inst_phase = ref_phase;
                    pr.inst_phase = ref_phase;
                }
            }
        }
    }

    // Any unpaired sub partial gets halved and mirrored into the opposite channel.
    for (idx, &ti) in sub_indices.iter().enumerate() {
        if paired[idx] {
            continue;
        }
        let tr = &mut anatomy.tonal.tracks[ti];
        let other_ch = 1 - tr.channel;
        let mut mirror_pts = Vec::new();
        for pt in &mut tr.points {
            if hz_from_erb(pt.erb_smooth) < cutoff_hz {
                pt.amp_smooth *= 0.5;
                pt.amp_drift *= 0.5;
                mirror_pts.push(pt.clone());
            }
        }
        if !mirror_pts.is_empty() {
            let onset_frame = mirror_pts[0].frame;
            let onset_phase = tr.onset_phase;
            cloned_tracks.push(PartialTrack {
                id: next_id,
                channel: other_ch,
                onset_frame,
                onset_phase,
                points: mirror_pts,
            });
            next_id += 1;
        }
    }

    anatomy.tonal.tracks.extend(cloned_tracks);
}

/// Applies all Phase 3 psychoacoustic & cochlear illusion transforms:
/// 1) Stereo-pooled sensory-dissonance gravity (`>= sub_clean_cutoff_hz`)
/// 2) Clean-sub lock (`< sub_clean_cutoff_hz`, before missing-fundamental so `2f0..4f0` stay intact)
/// 3) Missing-fundamental harmonic illusion (`2*f0, 3*f0, 4*f0` for `f0 in [28..160] Hz`)
/// 4) Critical-band roughness trajectories (`>= sub_clean_cutoff_hz`)
/// 5) Optional stereo sub mono-fold (`< sub_clean_cutoff_hz`)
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
    let effective_dissonance = if gravity_clean != 0.0 || clash_clean == 0.0 {
        gravity_clean
    } else {
        clash_clean
    }
    .clamp(-max_diss, max_diss);

    // 1) Continuous sensory-dissonance gravity (never touches < cutoff_hz).
    if effective_dissonance != 0.0 {
        apply_dissonance_gravity(&mut out, cutoff_hz, effective_dissonance, extreme_physics);
    }

    // 2) Clean-sub lock (< cutoff_hz drift & beating suppression) BEFORE missing_fundamental
    //    so newly synthesized 2*f0 harmonics (e.g. 70..98 Hz) are never suppressed as sub beaters.
    if effective_sub_clean > 0.0 {
        apply_sub_clean_lock(&mut out, cutoff_hz, effective_sub_clean);
    }

    // 3) Missing-fundamental harmonic illusion (does not attenuate < 100 Hz physical energy).
    if psycho.missing_fundamental > 0.0 {
        apply_missing_fundamental(&mut out, psycho.missing_fundamental, extreme_physics);
    }

    // 4) Critical-band roughness trajectories (>= cutoff_hz).
    if psycho.roughness_boost > 0.0 {
        apply_roughness_trajectories(&mut out, cutoff_hz, psycho.roughness_boost, extreme_physics);
    }

    // 5) Optional stereo < cutoff_hz mono-fold.
    if psycho.sub_mono_fold {
        apply_sub_mono_fold(&mut out, cutoff_hz);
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

        // Pre-existing f0 partial remains 100% unattenuated while synthesized 2f0/3f0/4f0 carry `comp`.
        let sum_before = 0.8_f64;
        let sum_after = 0.8 + 0.5 * (0.4 + 0.28 + 0.16);
        let comp = (sum_before / sum_after).powf(0.75).max(0.5);
        assert!((out.tonal.tracks[0].points[0].amp_smooth - 0.8).abs() < 1e-12);
        assert_eq!(out.tonal.tracks.len(), 4); // f0 + 2*f0, 3*f0, 4*f0

        let expected = [(120.0, 0.4), (180.0, 0.28), (240.0, 0.16)];
        for (i, &(hz, amp)) in expected.iter().enumerate() {
            let pt = &out.tonal.tracks[i + 1].points[0];
            assert!((hz_from_erb(pt.erb_smooth) - hz).abs() < 1e-6);
            assert!((pt.amp_smooth - amp * 0.5 * comp).abs() < 1e-12);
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

    #[test]
    fn canonical_dissonance_precedence_and_missing_fund_headroom() {
        let e1 = erb_from_hz(440.0);
        let t1 = PartialTrack {
            id: 1,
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
        let t2 = PartialTrack {
            id: 2,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: vec![PartialPoint {
                frame: 0,
                erb_smooth: e1 + 0.45,
                erb_drift: 0.0,
                amp_smooth: 0.5,
                amp_drift: 0.0,
                inst_phase: 0.0,
            }],
        };
        let anatomy = make_test_anatomy(vec![t1, t2], 1);
        let out_grav = apply_psychoacoustics(
            &anatomy,
            &PsychoParams {
                dissonance_gravity: 0.5,
                ..Default::default()
            },
            0.0,
            0.0,
            false,
        );
        // When both dissonance_gravity and blend_clash are non-zero, dissonance_gravity takes precedence.
        let out_both = apply_psychoacoustics(
            &anatomy,
            &PsychoParams {
                dissonance_gravity: 0.5,
                ..Default::default()
            },
            -1.0,
            0.0,
            false,
        );
        assert!(
            (out_both.tonal.tracks[0].points[0].erb_smooth
                - out_grav.tonal.tracks[0].points[0].erb_smooth)
                .abs()
                < 1e-12
        );

        // Missing fundamental = 1.0 on demo:corner4 stays near 0 dBFS without +2.9 dBFS spike.
        use crate::types::MorphologyDecomposer;
        let corner4 = crate::load_demo_corner("demo:corner4_subbass").unwrap();
        let anat4 = crate::DefaultMorphologyDecomposer::new()
            .decompose(&corner4)
            .unwrap();
        let mf_params = crate::SculptParams {
            psycho: PsychoParams {
                missing_fundamental: 1.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let sculpted = crate::AnatomyOperator::apply(
            &crate::UnifiedAnatomyOperator::new(),
            &anat4,
            &mf_params,
        );
        let res = crate::PhaseCoherentSynthesizer::new().synthesize_params(&sculpted, &mf_params);
        let peak_db = 20.0 * res.pre_ceiling_peak.max(1e-15).log10();
        assert!(
            peak_db < 1.2,
            "missing_fundamental=1.0 on demo:corner4 spiked too high: +{peak_db:.2} dBFS"
        );
    }

    #[test]
    fn missing_fundamental_corner4_preserves_sub_and_rms() {
        use crate::types::{AnatomyOperator, CoherentSynthesizer, MorphologyDecomposer};

        let corner4 = crate::load_demo_corner("demo:corner4_subbass").unwrap();
        let anat4 = crate::DefaultMorphologyDecomposer::new()
            .decompose(&corner4)
            .unwrap();

        let mf_params = crate::SculptParams {
            psycho: PsychoParams {
                missing_fundamental: 1.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let sculpted = crate::UnifiedAnatomyOperator::new().apply(&anat4, &mf_params);

        // Every pre-existing < 100 Hz partial must retain >= 100% of its original amplitude (never attenuated).
        for (orig_tr, sc_tr) in anat4.tonal.tracks.iter().zip(sculpted.tonal.tracks.iter()) {
            for (op, sp) in orig_tr.points.iter().zip(sc_tr.points.iter()) {
                if hz_from_erb(op.erb_smooth) < 100.0 {
                    assert!(
                        sp.amp_smooth >= op.amp_smooth - 1e-12,
                        "sub partial attenuated: orig={}, after={}",
                        op.amp_smooth,
                        sp.amp_smooth
                    );
                }
            }
        }

        let syn = crate::PhaseCoherentSynthesizer::new();
        let id_res = syn.synthesize(&anat4, 1.0);
        let mf_res = syn.synthesize_params(&sculpted, &mf_params);

        let rms_db = |buf: &crate::AudioBuffer| -> f64 {
            let mut sq = 0.0;
            let mut n = 0usize;
            for ch in &buf.channels {
                for &s in ch {
                    sq += s * s;
                    n += 1;
                }
            }
            let rms = if n > 0 { (sq / (n as f64)).sqrt() } else { 0.0 };
            20.0 * rms.max(1e-15).log10()
        };

        let id_rms_db = rms_db(&id_res);
        let mf_rms_db = rms_db(&mf_res.audio);
        assert!(
            mf_rms_db >= id_rms_db - 0.25,
            "missing_fundamental dropped RMS too much: id={id_rms_db:.2} dB, mf={mf_rms_db:.2} dB"
        );
        let peak_db = 20.0 * mf_res.pre_ceiling_peak.max(1e-15).log10();
        assert!(
            peak_db < 1.2,
            "missing_fundamental=1.0 on demo:corner4 spiked too high: +{peak_db:.2} dBFS"
        );
    }
}

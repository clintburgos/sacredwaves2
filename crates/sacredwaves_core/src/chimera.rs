//! Cross-sound morphology grafting using time alignment, ERB grid mapping, and 1D optimal-transport body interpolation.

use crate::types::{
    AlignmentMode, ChimeraComposer, ChimeraParams, DustLayer, PartialPoint, PartialTrack,
    SculptError, SoundAnatomy, TonalLayer, TransientEvent, TransientLayer,
};

/// Linearly interpolates between `a` and `b`, clamping `t` to `[0.0, 1.0]`.
pub fn envelope_lerp(a: &[f64], b: &[f64], t: f64) -> Vec<f64> {
    let t = clamp_unit(t);
    let len = a.len().max(b.len());
    (0..len)
        .map(|i| {
            let va = a.get(i).copied().unwrap_or(0.0);
            let vb = b.get(i).copied().unwrap_or(0.0);
            (1.0 - t) * va + t * vb
        })
        .collect()
}

/// Continuous quantile vector interpolation `(1 - t) * a[i] + t * b[i]`
/// matching `EnvelopeTransport.lean` `displaceQuant`.
pub fn quantile_displace(a: &[f64], b: &[f64], t: f64) -> Vec<f64> {
    envelope_lerp(a, b, t)
}

/// 1D quantile/CDF optimal-transport interpolation between nonnegative discrete
/// distributions `p_host` and `p_donor` normalized to sum `1.0`.
/// Conserves total mass (`1.0`) and nonnegativity (`>= 0.0`).
pub fn transport_distribution(p_host: &[f64], p_donor: &[f64], t: f64) -> Vec<f64> {
    let n = p_host.len().max(p_donor.len());
    if n == 0 {
        return Vec::new();
    }
    let t = clamp_unit(t);
    let a = normalize_distribution(p_host, n);
    let b = normalize_distribution(p_donor, n);

    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }

    let mut out = vec![0.0; n];
    let mut flows = Vec::with_capacity(2 * n);
    let mut src_indices = Vec::with_capacity(2 * n);
    let mut dst_indices = Vec::with_capacity(2 * n);
    let mut i = 0usize;
    let mut j = 0usize;
    let mut rem_a = a[0];
    let mut rem_b = b[0];

    while i < n && j < n {
        if rem_a <= 0.0 {
            i += 1;
            if i < n {
                rem_a = a[i];
            }
            continue;
        }
        if rem_b <= 0.0 {
            j += 1;
            if j < n {
                rem_b = b[j];
            }
            continue;
        }

        let flow = rem_a.min(rem_b);
        flows.push(flow);
        src_indices.push(i as f64);
        dst_indices.push(j as f64);

        if rem_a <= rem_b {
            rem_b -= flow;
            i += 1;
            if i < n {
                rem_a = a[i];
            }
        } else {
            rem_a -= flow;
            j += 1;
            if j < n {
                rem_b = b[j];
            }
        }
    }

    let z_vec = quantile_displace(&src_indices, &dst_indices, t);
    for (flow, z_raw) in flows.into_iter().zip(z_vec) {
        let z = z_raw.clamp(0.0, (n - 1) as f64);
        let lo = (z.floor() as usize).min(n - 1);
        let frac = z - (lo as f64);
        if lo + 1 < n {
            out[lo] += flow * (1.0 - frac);
            out[lo + 1] += flow * frac;
        } else {
            out[n - 1] += flow;
        }
    }

    let sum: f64 = out.iter().sum();
    if sum > 0.0 {
        for v in &mut out {
            *v = (*v / sum).max(0.0);
        }
    } else {
        let uniform = 1.0 / (n as f64);
        out.fill(uniform);
    }
    out
}

/// Default Phase 4 cross-sound chimera composer combining optimal-transport body, drift, transient, and dust grafts.
#[derive(Clone, Debug, Default)]
pub struct DefaultChimeraComposer;

impl DefaultChimeraComposer {
    /// Creates a new `DefaultChimeraComposer`.
    pub fn new() -> Self {
        Self
    }
}

impl ChimeraComposer for DefaultChimeraComposer {
    fn compose(
        &self,
        host: &SoundAnatomy,
        donor: &SoundAnatomy,
        graft: &ChimeraParams,
    ) -> Result<SoundAnatomy, SculptError> {
        validate_anatomy(host, "host")?;
        validate_anatomy(donor, "donor")?;

        let t_body = clamp_unit(graft.body_from_donor);
        let t_drift = clamp_unit(graft.drift_from_donor);
        let t_trans = clamp_unit(graft.transients_from_donor);
        let t_dust = clamp_unit(graft.dust_from_donor);

        if t_body == 0.0 && t_drift == 0.0 && t_trans == 0.0 && t_dust == 0.0 {
            return Ok(host.clone());
        }

        let host_samples = host.total_samples;
        let host_frames = host.dust.num_frames.max(1);

        // 1. Sample-rate, channel, and ERB-grid alignment of Donor onto Host's space.
        let donor_in_host_space = map_donor_to_host_space(donor, host);

        // 2. Align Donor clip length to Host duration using the requested AlignmentMode.
        let aligned_donor = align_donor_to_host(
            &donor_in_host_space,
            host_samples,
            host_frames,
            host.sample_rate,
            host.grid.hop_size,
            graft.alignment,
        );

        let mut out = host.clone();

        // 3a. Body transport (`body_from_donor`)
        if t_body > 0.0 {
            apply_body_graft(
                &mut out,
                &aligned_donor,
                t_body,
                if graft.extreme_physics { 32.0 } else { 8.0 },
            );
        }

        // 3b. Micro-drift graft (`drift_from_donor`)
        if t_drift > 0.0 {
            apply_drift_graft(&mut out, &aligned_donor, t_drift);
        }

        // 3c. Transient graft (`transients_from_donor`)
        if t_trans > 0.0 {
            apply_transient_graft(&mut out, &aligned_donor, t_trans);
        }

        // 3d. Dust graft (`dust_from_donor`)
        if t_dust > 0.0 {
            apply_dust_graft(&mut out, &aligned_donor, t_dust);
        }

        Ok(out)
    }
}

fn clamp_unit(t: f64) -> f64 {
    if t.is_nan() {
        0.0
    } else {
        t.clamp(0.0, 1.0)
    }
}

fn normalize_distribution(p: &[f64], len: usize) -> Vec<f64> {
    let mut norm = vec![0.0; len];
    let mut sum = 0.0;
    for (i, slot) in norm.iter_mut().enumerate() {
        let v = p.get(i).copied().unwrap_or(0.0);
        let clean = if v.is_finite() && v > 0.0 { v } else { 0.0 };
        *slot = clean;
        sum += clean;
    }
    if sum > 1e-18 {
        for v in &mut norm {
            *v /= sum;
        }
    } else if len > 0 {
        let uniform = 1.0 / (len as f64);
        norm.fill(uniform);
    }
    norm
}

fn validate_anatomy(a: &SoundAnatomy, label: &str) -> Result<(), SculptError> {
    if a.sample_rate == 0 {
        return Err(SculptError::InvalidAudio(format!(
            "{label} has zero sample_rate"
        )));
    }
    if a.num_channels == 0 {
        return Err(SculptError::InvalidAudio(format!(
            "{label} has zero channels"
        )));
    }
    if a.grid.num_bands == 0 {
        return Err(SculptError::InvalidAudio(format!(
            "{label} EarGrid has zero bands"
        )));
    }
    if a.grid.hop_size == 0 {
        return Err(SculptError::InvalidAudio(format!(
            "{label} EarGrid has zero hop_size"
        )));
    }
    Ok(())
}

fn adapt_channels(donor: &SoundAnatomy, target_channels: usize) -> SoundAnatomy {
    if donor.num_channels == target_channels {
        return donor.clone();
    }
    let mut out = donor.clone();
    out.num_channels = target_channels;

    if donor.num_channels == 1 && target_channels == 2 {
        let raw0 = donor
            .dust
            .raw_residual
            .first()
            .cloned()
            .unwrap_or_else(|| vec![0.0; donor.total_samples]);
        out.dust.raw_residual = vec![raw0.clone(), raw0];

        let orig0 = donor
            .dust
            .orig_band_envelopes
            .first()
            .cloned()
            .unwrap_or_else(|| vec![vec![0.0; donor.dust.num_frames]; donor.grid.num_bands]);
        out.dust.orig_band_envelopes = vec![orig0.clone(), orig0];

        let env0 = donor
            .dust
            .band_envelopes
            .first()
            .cloned()
            .unwrap_or_else(|| vec![vec![0.0; donor.dust.num_frames]; donor.grid.num_bands]);
        out.dust.band_envelopes = vec![env0.clone(), env0];

        let mut tracks = Vec::with_capacity(donor.tonal.tracks.len() * 2);
        let mut next_id = 1u64;
        for t in &donor.tonal.tracks {
            let mut t0 = t.clone();
            t0.channel = 0;
            t0.id = next_id;
            next_id += 1;
            let mut t1 = t0.clone();
            t1.channel = 1;
            t1.id = next_id;
            next_id += 1;
            tracks.push(t0);
            tracks.push(t1);
        }
        out.tonal.tracks = tracks;

        let mut events = Vec::with_capacity(donor.transients.events.len() * 2);
        let mut ev_id = 1u64;
        for ev in &donor.transients.events {
            let mut e0 = ev.clone();
            e0.channel = 0;
            e0.id = ev_id;
            ev_id += 1;
            let mut e1 = e0.clone();
            e1.channel = 1;
            e1.id = ev_id;
            ev_id += 1;
            events.push(e0);
            events.push(e1);
        }
        out.transients.events = events;
        return out;
    }

    if donor.num_channels >= 2 && target_channels == 1 {
        let len = donor
            .dust
            .raw_residual
            .iter()
            .map(|c| c.len())
            .max()
            .unwrap_or(donor.total_samples);
        let mut mono_raw = vec![0.0; len];
        let l = &donor.dust.raw_residual[0];
        let r = &donor.dust.raw_residual[1];
        for (i, slot) in mono_raw.iter_mut().enumerate() {
            let lv = l.get(i).copied().unwrap_or(0.0);
            let rv = r.get(i).copied().unwrap_or(0.0);
            *slot = 0.5 * (lv + rv);
        }
        out.dust.raw_residual = vec![mono_raw];

        out.dust.orig_band_envelopes = vec![average_two_channel_envelopes(
            donor.dust.orig_band_envelopes.first(),
            donor.dust.orig_band_envelopes.get(1),
            donor.grid.num_bands,
            donor.dust.num_frames,
        )];
        out.dust.band_envelopes = vec![average_two_channel_envelopes(
            donor.dust.band_envelopes.first(),
            donor.dust.band_envelopes.get(1),
            donor.grid.num_bands,
            donor.dust.num_frames,
        )];

        let mut tracks = Vec::with_capacity(donor.tonal.tracks.len());
        for (idx, t) in donor.tonal.tracks.iter().enumerate() {
            if t.channel < 2 {
                let mut tm = t.clone();
                tm.id = (idx as u64) + 1;
                tm.channel = 0;
                for pt in &mut tm.points {
                    pt.amp_smooth *= 0.5;
                    pt.amp_drift *= 0.5;
                }
                tracks.push(tm);
            }
        }
        out.tonal.tracks = tracks;

        let mut events = Vec::with_capacity(donor.transients.events.len());
        for (idx, ev) in donor.transients.events.iter().enumerate() {
            if ev.channel < 2 {
                let mut em = ev.clone();
                em.id = (idx as u64) + 1;
                em.channel = 0;
                for s in &mut em.local_waveform {
                    *s *= 0.5;
                }
                for e in &mut em.band_energies {
                    *e *= 0.5;
                }
                events.push(em);
            }
        }
        out.transients.events = events;
        return out;
    }

    // General fallback for any other channel count.
    out.dust.raw_residual = (0..target_channels)
        .map(|ch| {
            donor
                .dust
                .raw_residual
                .get(ch % donor.num_channels)
                .cloned()
                .unwrap_or_else(|| vec![0.0; donor.total_samples])
        })
        .collect();
    out.dust.orig_band_envelopes = (0..target_channels)
        .map(|ch| {
            donor
                .dust
                .orig_band_envelopes
                .get(ch % donor.num_channels)
                .cloned()
                .unwrap_or_else(|| vec![vec![0.0; donor.dust.num_frames]; donor.grid.num_bands])
        })
        .collect();
    out.dust.band_envelopes = (0..target_channels)
        .map(|ch| {
            donor
                .dust
                .band_envelopes
                .get(ch % donor.num_channels)
                .cloned()
                .unwrap_or_else(|| vec![vec![0.0; donor.dust.num_frames]; donor.grid.num_bands])
        })
        .collect();
    for t in &mut out.tonal.tracks {
        t.channel %= target_channels;
    }
    for e in &mut out.transients.events {
        e.channel %= target_channels;
    }
    out
}

fn average_two_channel_envelopes(
    l: Option<&Vec<Vec<f64>>>,
    r: Option<&Vec<Vec<f64>>>,
    num_bands: usize,
    num_frames: usize,
) -> Vec<Vec<f64>> {
    let mut out = vec![vec![0.0; num_frames]; num_bands];
    for (b, row_out) in out.iter_mut().enumerate() {
        for (f, slot) in row_out.iter_mut().enumerate() {
            let lv = l
                .and_then(|c| c.get(b))
                .and_then(|row| row.get(f))
                .copied()
                .unwrap_or(0.0);
            let rv = r
                .and_then(|c| c.get(b))
                .and_then(|row| row.get(f))
                .copied()
                .unwrap_or(lv);
            *slot = 0.5 * (lv + rv);
        }
    }
    out
}

fn cubic_catmull_rom(samples: &[f64], pos: f64) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let i = pos.floor() as isize;
    let u = pos - (i as f64);
    let get = |idx: isize| -> f64 {
        if idx < 0 || (idx as usize) >= samples.len() {
            0.0
        } else {
            samples[idx as usize]
        }
    };
    let pm1 = get(i - 1);
    let p0 = get(i);
    let p1 = get(i + 1);
    let p2 = get(i + 2);
    let u2 = u * u;
    let u3 = u2 * u;
    0.5 * ((2.0 * p0)
        + (-pm1 + p1) * u
        + (2.0 * pm1 - 5.0 * p0 + 4.0 * p1 - p2) * u2
        + (-pm1 + 3.0 * p0 - 3.0 * p1 + p2) * u3)
}

fn resample_waveform_catmull_rom(samples: &[f64], ratio: f64) -> Vec<f64> {
    if samples.is_empty() {
        return Vec::new();
    }
    if (ratio - 1.0).abs() < 1e-12 {
        return samples.to_vec();
    }
    let new_len = ((samples.len() as f64) * ratio).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(new_len);
    for n in 0..new_len {
        let pos = (n as f64) / ratio;
        out.push(cubic_catmull_rom(samples, pos));
    }
    out
}

fn piecewise_linear_interp(xs: &[f64], ys: &[f64], x: f64) -> f64 {
    if xs.is_empty() || ys.is_empty() {
        return 0.0;
    }
    let len = xs.len().min(ys.len());
    if len == 1 || x <= xs[0] {
        return ys[0];
    }
    if x >= xs[len - 1] {
        return ys[len - 1];
    }
    let hi = xs[..len].partition_point(|&v| v <= x).clamp(1, len - 1);
    let lo = hi - 1;
    let span = xs[hi] - xs[lo];
    if span.abs() <= 1e-12 {
        return ys[lo];
    }
    let alpha = ((x - xs[lo]) / span).clamp(0.0, 1.0);
    (1.0 - alpha) * ys[lo] + alpha * ys[hi]
}

fn interp_partial_point(points: &[PartialPoint], src_frame: f64, out_frame: usize) -> PartialPoint {
    if points.len() == 1 || src_frame <= (points[0].frame as f64) {
        let mut p = points[0].clone();
        p.frame = out_frame;
        return p;
    }
    let last = points.len() - 1;
    if src_frame >= (points[last].frame as f64) {
        let mut p = points[last].clone();
        p.frame = out_frame;
        return p;
    }
    let hi = points
        .partition_point(|pt| (pt.frame as f64) <= src_frame)
        .clamp(1, last);
    let lo = hi - 1;
    let a = &points[lo];
    let b = &points[hi];
    let span = (b.frame as f64) - (a.frame as f64);
    let alpha = if span > 1e-12 {
        ((src_frame - (a.frame as f64)) / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    PartialPoint {
        frame: out_frame,
        erb_smooth: (1.0 - alpha) * a.erb_smooth + alpha * b.erb_smooth,
        erb_drift: (1.0 - alpha) * a.erb_drift + alpha * b.erb_drift,
        amp_smooth: ((1.0 - alpha) * a.amp_smooth + alpha * b.amp_smooth).max(0.0),
        amp_drift: (1.0 - alpha) * a.amp_drift + alpha * b.amp_drift,
        inst_phase: (1.0 - alpha) * a.inst_phase + alpha * b.inst_phase,
    }
}

fn rescale_partial_tracks(
    tracks: &[PartialTrack],
    frame_scale: f64,
    max_frames: usize,
) -> Vec<PartialTrack> {
    if max_frames == 0 || frame_scale <= 0.0 {
        return Vec::new();
    }
    if (frame_scale - 1.0).abs() < 1e-12 {
        return tracks
            .iter()
            .filter_map(|tr| {
                let points: Vec<PartialPoint> = tr
                    .points
                    .iter()
                    .filter(|p| p.frame < max_frames)
                    .cloned()
                    .collect();
                if points.is_empty() {
                    None
                } else {
                    let mut cloned = tr.clone();
                    cloned.onset_frame = tr.onset_frame.min(max_frames - 1);
                    cloned.points = points;
                    Some(cloned)
                }
            })
            .collect();
    }

    let mut out = Vec::with_capacity(tracks.len());
    for tr in tracks {
        if tr.points.is_empty() {
            continue;
        }
        let f_start = tr.points.first().unwrap().frame as f64;
        let f_end = tr.points.last().unwrap().frame as f64;
        let out_start = (f_start * frame_scale).round().max(0.0) as usize;
        let out_end = (f_end * frame_scale).round().max(0.0) as usize;
        if out_start >= max_frames {
            continue;
        }
        let clamped_end = out_end.min(max_frames - 1);
        let mut points = Vec::with_capacity(clamped_end - out_start + 1);
        for out_f in out_start..=clamped_end {
            let src_f = (out_f as f64) / frame_scale;
            points.push(interp_partial_point(&tr.points, src_f, out_f));
        }
        if !points.is_empty() {
            out.push(PartialTrack {
                id: tr.id,
                channel: tr.channel,
                onset_frame: ((tr.onset_frame as f64) * frame_scale)
                    .round()
                    .clamp(0.0, (max_frames - 1) as f64) as usize,
                onset_phase: tr.onset_phase,
                points,
            });
        }
    }
    out
}

fn resample_envelopes_time(envs: &[Vec<Vec<f64>>], target_frames: usize) -> Vec<Vec<Vec<f64>>> {
    let target_frames = target_frames.max(1);
    envs.iter()
        .map(|ch_bands| {
            ch_bands
                .iter()
                .map(|row| {
                    if row.is_empty() {
                        return vec![0.0; target_frames];
                    }
                    if row.len() == target_frames {
                        return row.clone();
                    }
                    if row.len() == 1 {
                        return vec![row[0]; target_frames];
                    }
                    let src_last = (row.len() - 1) as f64;
                    let dst_last = (target_frames - 1).max(1) as f64;
                    (0..target_frames)
                        .map(|f| {
                            let pos = (f as f64) * src_last / dst_last;
                            let lo = (pos.floor() as usize).min(row.len() - 1);
                            let hi = (lo + 1).min(row.len() - 1);
                            let alpha = pos - (lo as f64);
                            ((1.0 - alpha) * row[lo] + alpha * row[hi]).max(0.0)
                        })
                        .collect()
                })
                .collect()
        })
        .collect()
}

fn map_band_envelopes_erb(
    envs: &[Vec<Vec<f64>>],
    donor_erb: &[f64],
    host_erb: &[f64],
    num_frames: usize,
) -> Vec<Vec<Vec<f64>>> {
    let host_bands = host_erb.len();
    if donor_erb.is_empty() || donor_erb == host_erb {
        return envs.to_vec();
    }
    envs.iter()
        .map(|ch_bands| {
            let mut out_ch = vec![vec![0.0; num_frames]; host_bands];
            let donor_bands = ch_bands.len().min(donor_erb.len());
            if donor_bands == 0 {
                return out_ch;
            }
            let mut col = vec![0.0; donor_bands];
            for f in 0..num_frames {
                for (slot, ch_band) in col.iter_mut().zip(ch_bands.iter()) {
                    *slot = ch_band.get(f).copied().unwrap_or(0.0);
                }
                for (out_row, &hb_erb) in out_ch.iter_mut().zip(host_erb.iter()) {
                    out_row[f] =
                        piecewise_linear_interp(&donor_erb[..donor_bands], &col, hb_erb).max(0.0);
                }
            }
            out_ch
        })
        .collect()
}

fn map_donor_to_host_space(donor: &SoundAnatomy, host: &SoundAnatomy) -> SoundAnatomy {
    let adapted = adapt_channels(donor, host.num_channels);

    let sr_ratio = (host.sample_rate as f64) / (adapted.sample_rate as f64);
    let dt_donor = (adapted.grid.hop_size as f64) / (adapted.sample_rate as f64);
    let dt_host = (host.grid.hop_size as f64) / (host.sample_rate as f64);
    let frame_scale = dt_donor / dt_host;

    let new_total_samples = ((adapted.total_samples as f64) * sr_ratio).round().max(0.0) as usize;
    let new_num_frames = ((adapted.dust.num_frames.max(1) as f64) * frame_scale)
        .round()
        .max(1.0) as usize;

    let raw_residual: Vec<Vec<f64>> = adapted
        .dust
        .raw_residual
        .iter()
        .map(|ch| resample_waveform_catmull_rom(ch, sr_ratio))
        .collect();

    let time_orig_envs = if (frame_scale - 1.0).abs() < 1e-12 {
        adapted.dust.orig_band_envelopes.clone()
    } else {
        resample_envelopes_time(&adapted.dust.orig_band_envelopes, new_num_frames)
    };
    let time_band_envs = if (frame_scale - 1.0).abs() < 1e-12 {
        adapted.dust.band_envelopes.clone()
    } else {
        resample_envelopes_time(&adapted.dust.band_envelopes, new_num_frames)
    };

    let mapped_orig_envs = map_band_envelopes_erb(
        &time_orig_envs,
        &adapted.grid.band_center_erb,
        &host.grid.band_center_erb,
        new_num_frames,
    );
    let mapped_band_envs = map_band_envelopes_erb(
        &time_band_envs,
        &adapted.grid.band_center_erb,
        &host.grid.band_center_erb,
        new_num_frames,
    );

    let mapped_tracks = rescale_partial_tracks(&adapted.tonal.tracks, frame_scale, new_num_frames);

    let mapped_events: Vec<TransientEvent> = adapted
        .transients
        .events
        .iter()
        .map(|ev| {
            let local_waveform = resample_waveform_catmull_rom(&ev.local_waveform, sr_ratio);
            let peak_sample = ((ev.peak_sample as f64) * sr_ratio).round().max(0.0) as usize;
            let duration_samples = if local_waveform.is_empty() {
                ((ev.duration_samples as f64) * sr_ratio).round().max(0.0) as usize
            } else {
                local_waveform.len()
            };
            let band_energies = if adapted.grid.band_center_erb.is_empty()
                || adapted.grid.band_center_erb == host.grid.band_center_erb
                || ev.band_energies.is_empty()
            {
                ev.band_energies.clone()
            } else {
                let n_src = ev
                    .band_energies
                    .len()
                    .min(adapted.grid.band_center_erb.len());
                host.grid
                    .band_center_erb
                    .iter()
                    .map(|&hb_erb| {
                        piecewise_linear_interp(
                            &adapted.grid.band_center_erb[..n_src],
                            &ev.band_energies[..n_src],
                            hb_erb,
                        )
                        .max(0.0)
                    })
                    .collect()
            };
            TransientEvent {
                id: ev.id,
                channel: ev.channel,
                peak_sample,
                frame_index: peak_sample / host.grid.hop_size,
                duration_samples,
                band_energies,
                local_waveform,
            }
        })
        .collect();

    SoundAnatomy {
        sample_rate: host.sample_rate,
        num_channels: host.num_channels,
        total_samples: new_total_samples,
        grid: host.grid.clone(),
        tonal: TonalLayer {
            tracks: mapped_tracks,
        },
        transients: TransientLayer {
            events: mapped_events,
        },
        dust: DustLayer {
            num_frames: new_num_frames,
            orig_band_envelopes: mapped_orig_envs,
            band_envelopes: mapped_band_envs,
            raw_residual,
        },
        tonal_warmth: adapted.tonal_warmth,
        transient_warmth: adapted.transient_warmth,
        dust_warmth: adapted.dust_warmth,
    }
}

fn align_donor_to_host(
    donor: &SoundAnatomy,
    host_samples: usize,
    host_frames: usize,
    host_sample_rate: u32,
    host_hop_size: usize,
    mode: AlignmentMode,
) -> SoundAnatomy {
    let donor_samples = donor.total_samples.max(
        donor
            .dust
            .raw_residual
            .first()
            .map(|v| v.len())
            .unwrap_or(0),
    );
    let donor_frames = donor.dust.num_frames.max(1);

    if donor_samples == host_samples && donor_frames == host_frames {
        return donor.clone();
    }

    match mode {
        AlignmentMode::TrimOrPadToHost => align_trim_or_pad(donor, host_samples, host_frames),
        AlignmentMode::LoopDonor => align_loop(
            donor,
            host_samples,
            host_frames,
            host_sample_rate,
            host_hop_size,
        ),
        AlignmentMode::StretchDonorToHost => {
            align_stretch(donor, host_samples, host_frames, host_hop_size)
        }
    }
}

fn align_trim_or_pad(
    donor: &SoundAnatomy,
    host_samples: usize,
    host_frames: usize,
) -> SoundAnatomy {
    let mut out = donor.clone();
    out.total_samples = host_samples;
    out.dust.num_frames = host_frames;

    for ch in &mut out.dust.raw_residual {
        ch.resize(host_samples, 0.0);
    }
    for env_set in [
        &mut out.dust.orig_band_envelopes,
        &mut out.dust.band_envelopes,
    ] {
        for ch_bands in env_set.iter_mut() {
            for row in ch_bands.iter_mut() {
                row.resize(host_frames, 0.0);
            }
        }
    }

    out.tonal.tracks = out
        .tonal
        .tracks
        .into_iter()
        .filter_map(|mut tr| {
            tr.points.retain(|pt| pt.frame < host_frames);
            if tr.points.is_empty() {
                None
            } else {
                tr.onset_frame = tr.onset_frame.min(host_frames - 1);
                Some(tr)
            }
        })
        .collect();

    out.transients
        .events
        .retain(|ev| ev.peak_sample < host_samples);

    out
}

fn loop_raw_with_crossfade(src: &[f64], target_len: usize, fade_samples: usize) -> Vec<f64> {
    if target_len == 0 {
        return Vec::new();
    }
    if src.is_empty() {
        return vec![0.0; target_len];
    }
    if src.len() >= target_len {
        return src[..target_len].to_vec();
    }
    let fade = fade_samples.min(src.len() / 4);
    if fade == 0 {
        return (0..target_len).map(|i| src[i % src.len()]).collect();
    }

    // Overlap-add each loop repetition by `fade` samples with a complementary
    // linear crossfade at every wrap boundary.
    let step = (src.len() - fade).max(1);
    let mut out = vec![0.0; target_len];
    let mut start = 0usize;
    let mut copy_idx = 0usize;
    while start < target_len {
        let end = (start + src.len()).min(target_len);
        for (k, slot) in out[start..end].iter_mut().enumerate() {
            let mut w = 1.0;
            if copy_idx > 0 && k < fade {
                w *= (k as f64) / (fade as f64);
            }
            if k >= src.len() - fade && start + step < target_len {
                let tail_k = src.len() - 1 - k;
                w *= (tail_k as f64) / (fade as f64);
            }
            *slot += w * src[k];
        }
        start += step;
        copy_idx += 1;
    }
    out
}

fn loop_envelopes_with_crossfade(
    src_envs: &[Vec<Vec<f64>>],
    target_frames: usize,
    fade_frames: usize,
) -> Vec<Vec<Vec<f64>>> {
    src_envs
        .iter()
        .map(|ch_bands| {
            ch_bands
                .iter()
                .map(|row| {
                    if row.is_empty() {
                        return vec![0.0; target_frames];
                    }
                    if row.len() >= target_frames {
                        return row[..target_frames].to_vec();
                    }
                    let fade = fade_frames.min(row.len() / 4);
                    if fade == 0 {
                        return (0..target_frames).map(|f| row[f % row.len()]).collect();
                    }
                    let step = (row.len() - fade).max(1);
                    let mut out = vec![0.0; target_frames];
                    let mut start = 0usize;
                    let mut copy_idx = 0usize;
                    while start < target_frames {
                        let end = (start + row.len()).min(target_frames);
                        for (k, slot) in out[start..end].iter_mut().enumerate() {
                            let mut w = 1.0;
                            if copy_idx > 0 && k < fade {
                                w *= (k as f64) / (fade as f64);
                            }
                            if k >= row.len() - fade && start + step < target_frames {
                                let tail_k = row.len() - 1 - k;
                                w *= (tail_k as f64) / (fade as f64);
                            }
                            *slot += (w * row[k]).max(0.0);
                        }
                        start += step;
                        copy_idx += 1;
                    }
                    out
                })
                .collect()
        })
        .collect()
}

fn align_loop(
    donor: &SoundAnatomy,
    host_samples: usize,
    host_frames: usize,
    host_sample_rate: u32,
    host_hop_size: usize,
) -> SoundAnatomy {
    let donor_samples = donor
        .total_samples
        .max(
            donor
                .dust
                .raw_residual
                .first()
                .map(|v| v.len())
                .unwrap_or(0),
        )
        .max(1);
    let donor_frames = donor.dust.num_frames.max(1);

    let fade_samples = ((0.010 * (host_sample_rate as f64)).round() as usize).max(1);
    let fade_frames = ((0.010 * (host_sample_rate as f64)) / (host_hop_size as f64))
        .round()
        .max(1.0) as usize;

    let mut out = donor.clone();
    out.total_samples = host_samples;
    out.dust.num_frames = host_frames;

    out.dust.raw_residual = donor
        .dust
        .raw_residual
        .iter()
        .map(|ch| loop_raw_with_crossfade(ch, host_samples, fade_samples))
        .collect();
    out.dust.orig_band_envelopes =
        loop_envelopes_with_crossfade(&donor.dust.orig_band_envelopes, host_frames, fade_frames);
    out.dust.band_envelopes =
        loop_envelopes_with_crossfade(&donor.dust.band_envelopes, host_frames, fade_frames);

    let mut tracks = Vec::new();
    let mut next_id = 1u64;
    let mut frame_offset = 0usize;
    while frame_offset < host_frames {
        for tr in &donor.tonal.tracks {
            let mut cloned_points = Vec::new();
            for pt in &tr.points {
                let f = pt.frame + frame_offset;
                if f < host_frames {
                    let mut p = pt.clone();
                    p.frame = f;
                    cloned_points.push(p);
                }
            }
            if !cloned_points.is_empty() {
                tracks.push(PartialTrack {
                    id: next_id,
                    channel: tr.channel,
                    onset_frame: (tr.onset_frame + frame_offset).min(host_frames - 1),
                    onset_phase: tr.onset_phase,
                    points: cloned_points,
                });
                next_id += 1;
            }
        }
        frame_offset += donor_frames;
    }
    out.tonal.tracks = tracks;

    let mut events = Vec::new();
    let mut ev_id = 1u64;
    let mut sample_offset = 0usize;
    while sample_offset < host_samples {
        for ev in &donor.transients.events {
            let peak = ev.peak_sample + sample_offset;
            if peak < host_samples {
                let mut e = ev.clone();
                e.id = ev_id;
                e.peak_sample = peak;
                e.frame_index = peak / host_hop_size;
                events.push(e);
                ev_id += 1;
            }
        }
        sample_offset += donor_samples;
    }
    out.transients.events = events;

    out
}

/// Deterministic Hann-windowed OLA grain time-stretch of `src` to `target_len`.
fn stretch_residual_hann_ola(src: &[f64], target_len: usize) -> Vec<f64> {
    if target_len == 0 {
        return Vec::new();
    }
    if src.is_empty() {
        return vec![0.0; target_len];
    }
    if src.len() == target_len {
        return src.to_vec();
    }
    if src.len() < 16 {
        let ratio = (target_len as f64) / (src.len() as f64);
        return resample_waveform_catmull_rom(src, ratio)[..target_len].to_vec();
    }

    let grain_len = 2048usize.min(src.len()).max(32);
    let syn_hop = (grain_len / 4).max(8);
    let scale = (target_len as f64) / (src.len() as f64);

    let window: Vec<f64> = (0..grain_len)
        .map(|i| {
            let phase = 2.0 * std::f64::consts::PI * (i as f64) / (grain_len as f64);
            0.5 * (1.0 - phase.cos())
        })
        .collect();

    let mut out = vec![0.0; target_len];
    let mut w_sum = vec![0.0; target_len];

    let mut out_pos = 0usize;
    while out_pos < target_len {
        let ana_start = ((out_pos as f64) / scale).round() as usize;
        let clamped_ana = ana_start.min(src.len().saturating_sub(1));
        let end = (out_pos + grain_len).min(target_len);
        for (k, ((out_slot, w_slot), &w)) in out[out_pos..end]
            .iter_mut()
            .zip(w_sum[out_pos..end].iter_mut())
            .zip(window.iter())
            .enumerate()
        {
            let src_idx = clamped_ana + k;
            let sample = src.get(src_idx).copied().unwrap_or(0.0);
            *out_slot += w * sample;
            *w_slot += w;
        }
        out_pos += syn_hop;
    }

    for (out_slot, &w) in out.iter_mut().zip(w_sum.iter()) {
        if w > 1e-12 {
            *out_slot /= w;
        }
    }
    out
}

fn align_stretch(
    donor: &SoundAnatomy,
    host_samples: usize,
    host_frames: usize,
    host_hop_size: usize,
) -> SoundAnatomy {
    let donor_samples = donor
        .total_samples
        .max(
            donor
                .dust
                .raw_residual
                .first()
                .map(|v| v.len())
                .unwrap_or(0),
        )
        .max(1);
    let donor_frames = donor.dust.num_frames.max(1);

    let scale_f = (host_frames as f64) / (donor_frames as f64);
    let scale_s = (host_samples as f64) / (donor_samples as f64);

    let mut out = donor.clone();
    out.total_samples = host_samples;
    out.dust.num_frames = host_frames;

    out.dust.raw_residual = donor
        .dust
        .raw_residual
        .iter()
        .map(|ch| stretch_residual_hann_ola(ch, host_samples))
        .collect();
    out.dust.orig_band_envelopes =
        resample_envelopes_time(&donor.dust.orig_band_envelopes, host_frames);
    out.dust.band_envelopes = resample_envelopes_time(&donor.dust.band_envelopes, host_frames);

    out.tonal.tracks = rescale_partial_tracks(&donor.tonal.tracks, scale_f, host_frames);

    out.transients.events = donor
        .transients
        .events
        .iter()
        .map(|ev| {
            let mut e = ev.clone();
            let peak = ((ev.peak_sample as f64) * scale_s)
                .round()
                .clamp(0.0, host_samples.saturating_sub(1) as f64) as usize;
            e.peak_sample = peak;
            e.frame_index = peak / host_hop_size;
            e
        })
        .collect();

    out
}

fn erb_to_band_index(erb: f64, band_center_erb: &[f64]) -> usize {
    if band_center_erb.len() <= 1 {
        return 0;
    }
    let idx = band_center_erb.partition_point(|&c| c < erb);
    if idx == 0 {
        0
    } else if idx >= band_center_erb.len() {
        band_center_erb.len() - 1
    } else if (band_center_erb[idx] - erb).abs() < (erb - band_center_erb[idx - 1]).abs() {
        idx
    } else {
        idx - 1
    }
}

fn quantile_contour_fallback(p_host: &[f64], p_donor_norm: &[f64]) -> Vec<f64> {
    let n = p_host.len().min(p_donor_norm.len());
    if n == 0 {
        return Vec::new();
    }
    // Lightly smooth donor distribution across neighboring ERB bands so narrow peaks
    // evaluate to a smooth local spectral contour density.
    let smoothed_donor: Vec<f64> = (0..n)
        .map(|k| {
            let prev = p_donor_norm[k.saturating_sub(1)];
            let curr = p_donor_norm[k];
            let next = p_donor_norm[(k + 1).min(n - 1)];
            0.2 * prev + 0.6 * curr + 0.2 * next
        })
        .collect();

    // Build Donor cumulative quantile intervals for active Donor bands.
    let mut donor_intervals: Vec<(f64, f64, usize)> = Vec::with_capacity(n);
    let mut d_cum = 0.0_f64;
    for (k, &mass) in p_donor_norm.iter().take(n).enumerate() {
        if mass > 1e-18 {
            donor_intervals.push((d_cum, d_cum + mass, k));
            d_cum += mass;
        }
    }

    let sample_donor_at_quantile = |q: f64| -> f64 {
        if donor_intervals.is_empty() || d_cum <= 1e-18 {
            return 1.0;
        }
        let q_scaled = q.clamp(0.0, 1.0) * d_cum;
        let idx = donor_intervals
            .partition_point(|&(lo, hi, _)| hi < q_scaled && (lo <= hi))
            .min(donor_intervals.len() - 1);
        let (lo, hi, band_k) = donor_intervals[idx];
        let span = (hi - lo).max(1e-18);
        let local_frac = ((q_scaled - lo) / span).clamp(0.0, 1.0);
        let band_pos = ((band_k as f64) + local_frac - 0.5).clamp(0.0, (n - 1) as f64);
        let lo_b = (band_pos.floor() as usize).min(n - 1);
        let hi_b = (lo_b + 1).min(n - 1);
        let alpha = band_pos - (lo_b as f64);
        (1.0 - alpha) * smoothed_donor[lo_b] + alpha * smoothed_donor[hi_b]
    };

    let mut m_quantile = vec![0.0; p_host.len()];
    let mut h_cum = 0.0_f64;
    let mut q_sum = 0.0_f64;
    for (slot, &h_mass) in m_quantile.iter_mut().zip(p_host.iter()).take(n) {
        if h_mass > 1e-18 {
            let q_mid = h_cum + 0.5 * h_mass;
            h_cum += h_mass;
            let density = sample_donor_at_quantile(q_mid).max(1e-12);
            let val = h_mass * density;
            *slot = val;
            q_sum += val;
        }
    }

    if q_sum > 1e-18 {
        for slot in &mut m_quantile {
            *slot /= q_sum;
        }
    } else {
        m_quantile.copy_from_slice(p_host);
    }
    m_quantile
}

fn apply_body_graft(host: &mut SoundAnatomy, donor: &SoundAnatomy, t_body: f64, max_ratio: f64) {
    if t_body <= 0.0 || host.grid.num_bands == 0 {
        return;
    }
    let num_channels = host.num_channels;
    let num_bands = host.grid.num_bands;
    let num_frames = host.dust.num_frames.max(1);
    let band_centers = &host.grid.band_center_erb;

    // Pre-index host partial point indices by (ch, frame) for O(N) per-frame lookup.
    let mut host_at_frame: Vec<Vec<Vec<(usize, usize)>>> =
        vec![vec![Vec::new(); num_frames]; num_channels];
    for (ti, tr) in host.tonal.tracks.iter().enumerate() {
        if tr.channel < num_channels {
            for (pi, pt) in tr.points.iter().enumerate() {
                if pt.frame < num_frames {
                    host_at_frame[tr.channel][pt.frame].push((ti, pi));
                }
            }
        }
    }

    // Pre-accumulate donor tonal band distributions and tonal frame energy per (ch, frame).
    let mut donor_tonal_dist = vec![vec![vec![0.0; num_bands]; num_frames]; num_channels];
    let mut donor_tonal_energy = vec![vec![0.0; num_frames]; num_channels];
    for tr in &donor.tonal.tracks {
        if tr.channel < num_channels {
            for pt in &tr.points {
                if pt.frame < num_frames {
                    let b = erb_to_band_index(pt.erb_smooth, band_centers);
                    let amp = pt.amp_smooth.max(0.0);
                    donor_tonal_dist[tr.channel][pt.frame][b] += amp;
                    donor_tonal_energy[tr.channel][pt.frame] += amp * amp;
                }
            }
        }
    }

    for (ch, (host_ch_frames, (donor_ch_frames, donor_ch_energies))) in host_at_frame
        .iter()
        .zip(donor_tonal_dist.iter_mut().zip(donor_tonal_energy.iter()))
        .enumerate()
    {
        for (f, (refs, (donor_dist, &donor_tonal_e))) in host_ch_frames
            .iter()
            .zip(donor_ch_frames.iter_mut().zip(donor_ch_energies.iter()))
            .enumerate()
        {
            if refs.is_empty() {
                continue;
            }

            let mut p_host = vec![0.0; num_bands];
            let mut host_sum = 0.0;
            let mut e_host = 0.0;
            let mut orig_partials = Vec::with_capacity(refs.len());
            for &(ti, pi) in refs {
                let pt = &host.tonal.tracks[ti].points[pi];
                let b = erb_to_band_index(pt.erb_smooth, band_centers);
                let amp = pt.amp_smooth.max(0.0);
                orig_partials.push((amp, pt.amp_drift));
                e_host += amp * amp;
                p_host[b] += amp;
                host_sum += amp;
            }
            if host_sum <= 1e-12 {
                continue;
            }
            for v in &mut p_host {
                *v /= host_sum;
            }

            let mut p_donor = donor_dist.clone();
            let donor_tonal_sum: f64 = p_donor.iter().sum();
            let e_donor_tonal = if donor_tonal_sum > 1e-12 {
                donor_tonal_e
            } else {
                e_host
            };
            if donor_tonal_sum <= 1e-12 {
                // Fallback to donor dust band envelope at (ch, f) when donor has no tonal partials here.
                for (b, slot) in p_donor.iter_mut().enumerate() {
                    *slot = donor
                        .dust
                        .band_envelopes
                        .get(ch)
                        .and_then(|cb| cb.get(b))
                        .and_then(|row| row.get(f))
                        .copied()
                        .unwrap_or(0.0)
                        .max(0.0);
                }
            }
            let donor_sum: f64 = p_donor.iter().sum();
            if donor_sum <= 1e-12 {
                continue;
            }

            let p_donor_norm = normalize_distribution(&p_donor, num_bands);
            let overlap: f64 = p_host
                .iter()
                .zip(p_donor_norm.iter())
                .map(|(&a, &b)| a.min(b))
                .sum();

            let m_ot = transport_distribution(&p_host, &p_donor, t_body);
            let mut m_eff = m_ot;
            if overlap < 0.15 {
                let m_quantile = quantile_contour_fallback(&p_host, &p_donor_norm);
                let q_blend = ((0.15 - overlap) / 0.15).clamp(0.0, 1.0) * t_body;
                for (me, &mq) in m_eff.iter_mut().zip(m_quantile.iter()) {
                    *me = (1.0 - q_blend) * *me + q_blend * mq;
                }
                let m_sum: f64 = m_eff.iter().sum();
                if m_sum > 1e-18 {
                    for me in &mut m_eff {
                        *me = (*me / m_sum).max(0.0);
                    }
                } else {
                    m_eff = p_host.clone();
                }
            }

            let mut e_after = 0.0;
            for (&(ti, pi), &(orig_smooth, orig_drift)) in refs.iter().zip(orig_partials.iter()) {
                let pt = &mut host.tonal.tracks[ti].points[pi];
                let b = erb_to_band_index(pt.erb_smooth, band_centers);
                let r_raw = if p_host[b] > 1e-12 {
                    (m_eff[b] / p_host[b]).clamp(0.0, max_ratio)
                } else {
                    1.0
                };
                let new_smooth = (orig_smooth * r_raw).max(0.0);
                pt.amp_smooth = new_smooth;
                pt.amp_drift = orig_drift * r_raw;
                e_after += new_smooth * new_smooth;
            }

            let e_target =
                (1.0 - t_body) * e_host + t_body * e_donor_tonal.clamp(0.25 * e_host, 4.0 * e_host);
            if e_host > 1e-18 && e_after > 1e-18 {
                let norm_scale = (e_target / e_after).sqrt();
                for (&(ti, pi), &(orig_smooth, orig_drift)) in refs.iter().zip(orig_partials.iter())
                {
                    let pt = &mut host.tonal.tracks[ti].points[pi];
                    if orig_smooth > 1e-18 {
                        let total_gain =
                            ((pt.amp_smooth * norm_scale) / orig_smooth).clamp(0.0, max_ratio);
                        pt.amp_smooth = orig_smooth * total_gain;
                        pt.amp_drift = orig_drift * total_gain;
                    } else {
                        pt.amp_smooth = 0.0;
                        pt.amp_drift = (pt.amp_drift * norm_scale)
                            .clamp(-max_ratio * orig_drift.abs(), max_ratio * orig_drift.abs());
                    }
                }
            }
        }
    }
}

fn apply_drift_graft(host: &mut SoundAnatomy, donor: &SoundAnatomy, t_drift: f64) {
    let num_channels = host.num_channels;
    let num_frames = host.dust.num_frames.max(1);

    // Build per-(ch, frame) sorted list of (erb_smooth, erb_drift, amp_drift).
    let mut donor_at_frame: Vec<Vec<Vec<(f64, f64, f64)>>> =
        vec![vec![Vec::new(); num_frames]; num_channels];
    let mut donor_all_channel: Vec<Vec<(f64, f64, f64)>> = vec![Vec::new(); num_channels];

    for tr in &donor.tonal.tracks {
        if tr.channel < num_channels {
            for pt in &tr.points {
                if pt.frame < num_frames {
                    let entry = (pt.erb_smooth, pt.erb_drift, pt.amp_drift);
                    donor_at_frame[tr.channel][pt.frame].push(entry);
                    donor_all_channel[tr.channel].push(entry);
                }
            }
        }
    }
    for (ch_frames, ch_all) in donor_at_frame.iter_mut().zip(donor_all_channel.iter_mut()) {
        for frame_list in ch_frames {
            frame_list.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        ch_all.sort_by(|a, b| a.0.total_cmp(&b.0));
    }

    for tr in &mut host.tonal.tracks {
        if tr.channel >= num_channels {
            continue;
        }
        for pt in &mut tr.points {
            if pt.frame >= num_frames {
                continue;
            }
            let candidates = &donor_at_frame[tr.channel][pt.frame];
            let nearest = if !candidates.is_empty() {
                find_nearest_erb(candidates, pt.erb_smooth)
            } else if !donor_all_channel[tr.channel].is_empty() {
                find_nearest_erb(&donor_all_channel[tr.channel], pt.erb_smooth)
            } else {
                (pt.erb_smooth, pt.erb_drift, pt.amp_drift)
            };
            pt.erb_drift = (1.0 - t_drift) * pt.erb_drift + t_drift * nearest.1;
            pt.amp_drift = (1.0 - t_drift) * pt.amp_drift + t_drift * nearest.2;
        }
    }
}

fn find_nearest_erb(sorted: &[(f64, f64, f64)], erb: f64) -> (f64, f64, f64) {
    if sorted.len() == 1 {
        return sorted[0];
    }
    let idx = sorted.partition_point(|entry| entry.0 < erb);
    if idx == 0 {
        sorted[0]
    } else if idx >= sorted.len() {
        sorted[sorted.len() - 1]
    } else if (sorted[idx].0 - erb).abs() < (erb - sorted[idx - 1].0).abs() {
        sorted[idx]
    } else {
        sorted[idx - 1]
    }
}

fn apply_transient_graft(host: &mut SoundAnatomy, donor: &SoundAnatomy, t_trans: f64) {
    let host_scale = 1.0 - t_trans;
    let mut combined = Vec::new();
    let mut next_id = 1u64;

    if host_scale > 1e-12 {
        for ev in &host.transients.events {
            let mut scaled = ev.clone();
            scaled.id = next_id;
            next_id += 1;
            for s in &mut scaled.local_waveform {
                *s *= host_scale;
            }
            for e in &mut scaled.band_energies {
                *e *= host_scale;
            }
            combined.push(scaled);
        }
    }

    if t_trans > 1e-12 {
        for ev in &donor.transients.events {
            let mut scaled = ev.clone();
            scaled.id = next_id;
            next_id += 1;
            for s in &mut scaled.local_waveform {
                *s *= t_trans;
            }
            for e in &mut scaled.band_energies {
                *e *= t_trans;
            }
            combined.push(scaled);
        }
    }

    combined.sort_by_key(|ev| (ev.channel, ev.peak_sample, ev.id));
    host.transients.events = combined;
}

fn frame_correlation(h: &[f64], d: &[f64], start: usize, end: usize) -> f64 {
    let mut dot = 0.0;
    let mut hh = 0.0;
    let mut dd = 0.0;
    for i in start..end {
        let hv = h.get(i).copied().unwrap_or(0.0);
        let dv = d.get(i).copied().unwrap_or(0.0);
        dot += hv * dv;
        hh += hv * hv;
        dd += dv * dv;
    }
    let denom = (hh * dd).sqrt();
    if denom > 1e-12 {
        (dot / denom).clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

fn apply_dust_graft(host: &mut SoundAnatomy, donor: &SoundAnatomy, t_dust: f64) {
    let num_channels = host.num_channels;
    let num_bands = host.grid.num_bands;
    let num_frames = host.dust.num_frames.max(1);
    let total_samples = host.total_samples;
    let hop_size = host.grid.hop_size.max(1);
    let win_half = (host.grid.fft_size / 2).max(hop_size);

    for ch in 0..num_channels {
        let host_raw = host
            .dust
            .raw_residual
            .get(ch)
            .cloned()
            .unwrap_or_else(|| vec![0.0; total_samples]);
        let donor_raw = donor
            .dust
            .raw_residual
            .get(ch)
            .cloned()
            .unwrap_or_else(|| vec![0.0; total_samples]);

        // Cross-blend time-domain stochastic residual.
        let mut blended_raw = vec![0.0; total_samples];
        for (s, slot) in blended_raw.iter_mut().enumerate() {
            let hv = host_raw.get(s).copied().unwrap_or(0.0);
            let dv = donor_raw.get(s).copied().unwrap_or(0.0);
            *slot = (1.0 - t_dust) * hv + t_dust * dv;
        }

        // Compute per-frame empirical correlation so `orig_band_envelopes` tracks
        // the true energy of `(1 - t) * host_raw + t * donor_raw`.
        let mut orig_blended = vec![vec![0.0; num_frames]; num_bands];
        let mut target_blended = vec![vec![0.0; num_frames]; num_bands];

        let mut h_target_col = vec![0.0; num_bands];
        let mut d_target_col = vec![0.0; num_bands];

        for f in 0..num_frames {
            let center = (f * hop_size).min(total_samples);
            let w_start = center.saturating_sub(win_half);
            let w_end = (center + win_half).min(total_samples);
            let rho = frame_correlation(&host_raw, &donor_raw, w_start, w_end);

            let mut sum_h = 0.0;
            let mut sum_d = 0.0;
            for (b, ((orig_row, h_t_slot), d_t_slot)) in orig_blended
                .iter_mut()
                .zip(h_target_col.iter_mut())
                .zip(d_target_col.iter_mut())
                .enumerate()
            {
                let h_orig = host
                    .dust
                    .orig_band_envelopes
                    .get(ch)
                    .and_then(|cb| cb.get(b))
                    .and_then(|row| row.get(f))
                    .copied()
                    .unwrap_or(0.0)
                    .max(0.0);
                let d_orig = donor
                    .dust
                    .orig_band_envelopes
                    .get(ch)
                    .and_then(|cb| cb.get(b))
                    .and_then(|row| row.get(f))
                    .copied()
                    .unwrap_or(0.0)
                    .max(0.0);

                let orig_sq = (1.0 - t_dust).powi(2) * h_orig * h_orig
                    + t_dust.powi(2) * d_orig * d_orig
                    + 2.0 * (1.0 - t_dust) * t_dust * rho * h_orig * d_orig;
                orig_row[f] = orig_sq.max(0.0).sqrt();

                let h_tgt = host
                    .dust
                    .band_envelopes
                    .get(ch)
                    .and_then(|cb| cb.get(b))
                    .and_then(|row| row.get(f))
                    .copied()
                    .unwrap_or(0.0)
                    .max(0.0);
                let d_tgt = donor
                    .dust
                    .band_envelopes
                    .get(ch)
                    .and_then(|cb| cb.get(b))
                    .and_then(|row| row.get(f))
                    .copied()
                    .unwrap_or(0.0)
                    .max(0.0);

                *h_t_slot = h_tgt;
                *d_t_slot = d_tgt;
                sum_h += h_tgt;
                sum_d += d_tgt;
            }

            let total_mass = (1.0 - t_dust) * sum_h + t_dust * sum_d;
            if total_mass > 1e-12 {
                let transported = if sum_h > 1e-12 && sum_d > 1e-12 {
                    transport_distribution(&h_target_col, &d_target_col, t_dust)
                } else if sum_d > 1e-12 {
                    normalize_distribution(&d_target_col, num_bands)
                } else {
                    normalize_distribution(&h_target_col, num_bands)
                };
                for (row, &tr_val) in target_blended.iter_mut().zip(transported.iter()) {
                    row[f] = total_mass * tr_val;
                }
            }
        }

        if ch < host.dust.raw_residual.len() {
            host.dust.raw_residual[ch] = blended_raw;
        } else {
            host.dust.raw_residual.push(blended_raw);
        }
        if ch < host.dust.orig_band_envelopes.len() {
            host.dust.orig_band_envelopes[ch] = orig_blended;
        } else {
            host.dust.orig_band_envelopes.push(orig_blended);
        }
        if ch < host.dust.band_envelopes.len() {
            host.dust.band_envelopes[ch] = target_blended;
        } else {
            host.dust.band_envelopes.push(target_blended);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ear_space::erb_from_hz;
    use crate::types::{EarGrid, LayerWarmthState};

    fn make_test_grid(sample_rate: u32, hop_size: usize, num_bands: usize) -> EarGrid {
        let e_min = erb_from_hz(20.0);
        let e_max = erb_from_hz((sample_rate as f64) * 0.5);
        let band_center_erb: Vec<f64> = (0..num_bands)
            .map(|b| e_min + (e_max - e_min) * ((b as f64) + 0.5) / (num_bands as f64))
            .collect();
        EarGrid {
            sample_rate,
            fft_size: 2048,
            hop_size,
            num_bands,
            band_center_erb,
            band_center_hz: vec![440.0; num_bands],
            band_bandwidth_hz: vec![50.0; num_bands],
            band_weights: Vec::new(),
        }
    }

    fn make_test_anatomy(
        sample_rate: u32,
        num_channels: usize,
        num_frames: usize,
        hop_size: usize,
    ) -> SoundAnatomy {
        let total_samples = num_frames * hop_size;
        let num_bands = 16;
        SoundAnatomy {
            sample_rate,
            num_channels,
            total_samples,
            grid: make_test_grid(sample_rate, hop_size, num_bands),
            tonal: TonalLayer { tracks: Vec::new() },
            transients: TransientLayer { events: Vec::new() },
            dust: DustLayer {
                num_frames,
                orig_band_envelopes: vec![vec![vec![0.1; num_frames]; num_bands]; num_channels],
                band_envelopes: vec![vec![vec![0.1; num_frames]; num_bands]; num_channels],
                raw_residual: vec![vec![0.05; total_samples]; num_channels],
            },
            tonal_warmth: LayerWarmthState::default(),
            transient_warmth: LayerWarmthState::default(),
            dust_warmth: LayerWarmthState::default(),
        }
    }

    #[test]
    fn transport_distribution_conserves_mass_and_endpoints() {
        let host = vec![0.7, 0.2, 0.1, 0.0];
        let donor = vec![0.0, 0.1, 0.3, 0.6];

        let t0 = transport_distribution(&host, &donor, 0.0);
        let t1 = transport_distribution(&host, &donor, 1.0);
        let t_mid = transport_distribution(&host, &donor, 0.5);

        assert!((t0.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        assert!((t1.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        assert!((t_mid.iter().sum::<f64>() - 1.0).abs() < 1e-12);

        for ((((&v0, &vh), &v1), &vd), &vm) in t0.iter().zip(&host).zip(&t1).zip(&donor).zip(&t_mid)
        {
            assert!((v0 - vh).abs() < 1e-12);
            assert!((v1 - vd).abs() < 1e-12);
            assert!(vm >= 0.0);
        }
    }

    #[test]
    fn chimera_zero_graft_is_exact_identity() {
        let host = make_test_anatomy(48000, 2, 20, 512);
        let donor = make_test_anatomy(44100, 1, 10, 512);
        let composer = DefaultChimeraComposer::new();
        let out = composer
            .compose(&host, &donor, &ChimeraParams::default())
            .unwrap();
        assert_eq!(out.total_samples, host.total_samples);
        assert_eq!(out.num_channels, host.num_channels);
        assert_eq!(out.dust.raw_residual, host.dust.raw_residual);
    }

    #[test]
    fn chimera_handles_sr_channel_and_all_alignment_modes() {
        let mut host = make_test_anatomy(48000, 2, 24, 512);
        let mut donor = make_test_anatomy(44100, 1, 10, 512);

        host.tonal.tracks.push(PartialTrack {
            id: 1,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: (0..24)
                .map(|f| PartialPoint {
                    frame: f,
                    erb_smooth: 10.0,
                    erb_drift: 0.01,
                    amp_smooth: 0.5,
                    amp_drift: 0.02,
                    inst_phase: 0.0,
                })
                .collect(),
        });

        donor.tonal.tracks.push(PartialTrack {
            id: 1,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: (0..10)
                .map(|f| PartialPoint {
                    frame: f,
                    erb_smooth: 12.0,
                    erb_drift: 0.09,
                    amp_smooth: 0.8,
                    amp_drift: -0.04,
                    inst_phase: 0.0,
                })
                .collect(),
        });
        donor.transients.events.push(TransientEvent {
            id: 1,
            channel: 0,
            peak_sample: 1024,
            frame_index: 2,
            duration_samples: 64,
            band_energies: vec![0.4; 16],
            local_waveform: vec![0.25; 64],
        });

        let composer = DefaultChimeraComposer::new();
        for alignment in [
            AlignmentMode::LoopDonor,
            AlignmentMode::StretchDonorToHost,
            AlignmentMode::TrimOrPadToHost,
        ] {
            let out = composer
                .compose(
                    &host,
                    &donor,
                    &ChimeraParams {
                        alignment,
                        body_from_donor: 0.5,
                        drift_from_donor: 0.75,
                        transients_from_donor: 0.8,
                        dust_from_donor: 0.6,
                        extreme_physics: false,
                    },
                )
                .unwrap();
            assert_eq!(out.sample_rate, 48000);
            assert_eq!(out.num_channels, 2);
            assert_eq!(out.total_samples, host.total_samples);
            assert_eq!(out.dust.num_frames, host.dust.num_frames);
            assert_eq!(out.dust.raw_residual[0].len(), host.total_samples);
            assert!(!out.transients.events.is_empty());
        }
    }

    #[test]
    fn drift_graft_preserves_host_when_donor_has_no_tonal_tracks() {
        let mut host = make_test_anatomy(48_000, 1, 8, 512);
        let donor = make_test_anatomy(48_000, 1, 8, 512);
        host.tonal.tracks.push(PartialTrack {
            id: 1,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: vec![PartialPoint {
                frame: 0,
                erb_smooth: 10.0,
                erb_drift: 0.12,
                amp_smooth: 0.5,
                amp_drift: 0.03,
                inst_phase: 0.0,
            }],
        });

        let out = DefaultChimeraComposer::new()
            .compose(
                &host,
                &donor,
                &ChimeraParams {
                    drift_from_donor: 1.0,
                    ..ChimeraParams::default()
                },
            )
            .unwrap();
        assert!((out.tonal.tracks[0].points[0].erb_drift - 0.12).abs() < 1e-12);
        assert!((out.tonal.tracks[0].points[0].amp_drift - 0.03).abs() < 1e-12);
    }

    #[test]
    fn disjoint_register_body_graft_preserves_body_energy_and_zero_identity() {
        use crate::types::{CoherentSynthesizer, MorphologyDecomposer};

        let dec = crate::DefaultMorphologyDecomposer::new();
        let syn = crate::PhaseCoherentSynthesizer::new();
        let composer = DefaultChimeraComposer::new();

        let host_audio = crate::load_demo_corner("demo:corner3_microtexture").unwrap();
        let donor_audio = crate::load_demo_corner("demo:corner2_polyphonic").unwrap();
        let host = dec.decompose(&host_audio).unwrap();
        let donor = dec.decompose(&donor_audio).unwrap();

        let tonal_energy = |anat: &SoundAnatomy| -> f64 {
            anat.tonal
                .tracks
                .iter()
                .flat_map(|tr| tr.points.iter())
                .map(|pt| {
                    let a = pt.amp_smooth.max(0.0);
                    a * a
                })
                .sum()
        };

        // t_body == 0.0 preserves exact -300 dB identity.
        let id_anat = composer
            .compose(&host, &donor, &ChimeraParams::default())
            .unwrap();
        let host_wav = syn.synthesize(&host, 1.0);
        let id_wav = syn.synthesize(&id_anat, 1.0);
        let mut sig = 0.0;
        let mut err = 0.0;
        for (a, b) in host_wav.channels.iter().zip(id_wav.channels.iter()) {
            for (&sa, &sb) in a.iter().zip(b.iter()) {
                sig += sa * sa;
                let d = sa - sb;
                err += d * d;
            }
        }
        let null_db = if err <= 0.0 {
            -300.0
        } else {
            10.0 * (err / sig.max(1e-30)).log10()
        };
        assert!(
            null_db <= -299.0,
            "expected -300 dB identity, got {null_db} dB"
        );

        // Disjoint-register body_from_donor == 1.0 preserves >= 25% of Host Body energy.
        let host_body_e = tonal_energy(&host);
        let grafted = composer
            .compose(
                &host,
                &donor,
                &ChimeraParams {
                    body_from_donor: 1.0,
                    ..ChimeraParams::default()
                },
            )
            .unwrap();
        let grafted_body_e = tonal_energy(&grafted);
        assert!(
            host_body_e > 0.0 && grafted_body_e >= 0.25 * host_body_e,
            "disjoint body graft collapsed energy: host={host_body_e:.3}, grafted={grafted_body_e:.3}"
        );
    }
}

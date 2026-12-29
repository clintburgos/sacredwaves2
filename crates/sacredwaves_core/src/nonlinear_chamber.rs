//! Per-layer dynamic squeeze, stepped lattice fracture, cross-layer coupling, and bounded asymmetric warmth.

use crate::ear_space::{erb_from_hz, hz_from_erb};
use crate::types::{LayerWarmthState, NonlinearParams, SculptParams, SoundAnatomy};

/// Collects user-facing parameter-interaction warnings for a `SculptParams` configuration.
pub fn collect_sculpt_warnings(params: &SculptParams) -> Vec<&'static str> {
    let mut warnings = Vec::new();
    let n = &params.nonlinear;
    let has_squeeze = n.squeeze_amount > 0.0
        || n.body_squeeze.is_some_and(|v| v > 0.0)
        || n.hits_squeeze.is_some_and(|v| v > 0.0)
        || n.dust_squeeze.is_some_and(|v| v > 0.0);
    if has_squeeze && n.squeeze_ratio <= 1.0 {
        warnings.push(
            "Per-Band Squeeze > 0 has no effect when Squeeze Ratio is 1.0:1 (pass --squeeze-ratio > 1.0, default 2.5)",
        );
    }
    if n.preserve_transient_crest && n.hits_squeeze.unwrap_or(0.0) > 0.0 {
        warnings.push(
            "Hits Squeeze Override (--hits-squeeze) is bypassed while Keep Drum Snap (--bypass-hits-squeeze) is enabled; pass --no-bypass-hits-squeeze or uncheck Keep Drum Snap",
        );
    }
    if n.transient_nonlinear == 0.0 && n.hits_warmth.unwrap_or(0.0) > 0.0 {
        if n.preserve_transient_crest {
            warnings.push(
                "Hits Warmth Override (--hits-warmth) > 0 overrides Hits FX Mix (--hits-fx) = 0 while Keep Drum Snap (--bypass-hits-squeeze) is enabled; clear Hits Warmth Override for dry Hits",
            );
        } else {
            warnings.push(
                "Hits Warmth Override (--hits-warmth) > 0 overrides Hits FX Mix (--hits-fx) = 0; clear Hits Warmth Override for dry Hits",
            );
        }
    }
    if !n.preserve_transient_crest
        && n.transient_nonlinear == 0.0
        && n.hits_squeeze.unwrap_or(0.0) > 0.0
    {
        warnings.push(
            "Hits Squeeze Override (--hits-squeeze) > 0 overrides Hits FX Mix (--hits-fx) = 0; clear Hits Squeeze Override or enable Keep Drum Snap (--bypass-hits-squeeze) for dry Hits",
        );
    }
    if n.tonal_nonlinear == 0.0 && n.body_warmth.unwrap_or(0.0) > 0.0 {
        warnings.push(
            "Body Warmth Override (--body-warmth) > 0 overrides Body FX Mix (--body-fx) = 0; clear Body Warmth Override for dry Body",
        );
    }
    if n.tonal_nonlinear == 0.0 && n.body_squeeze.unwrap_or(0.0) > 0.0 {
        warnings.push(
            "Body Squeeze Override (--body-squeeze) > 0 overrides Body FX Mix (--body-fx) = 0; clear Body Squeeze Override for dry Body",
        );
    }
    if n.dust_nonlinear == 0.0 && n.dust_warmth.unwrap_or(0.0) > 0.0 {
        warnings.push(
            "Dust Warmth Override (--dust-warmth) > 0 overrides Dust FX Mix (--dust-fx) = 0; clear Dust Warmth Override for dry Dust",
        );
    }
    if n.dust_nonlinear == 0.0 && n.dust_squeeze.unwrap_or(0.0) > 0.0 {
        warnings.push(
            "Dust Squeeze Override (--dust-squeeze) > 0 overrides Dust FX Mix (--dust-fx) = 0; clear Dust Squeeze Override for dry Dust",
        );
    }
    warnings
}

#[inline]
fn clamp_finite(value: f64, min: f64, max: f64) -> f64 {
    if value.is_nan() {
        min
    } else {
        value.clamp(min, max)
    }
}

/// Bounded asymmetric hyperbolic tangent saturator (`asymmetricWarmth` in `NonlinearBounds.lean`).
pub fn asymmetric_warmth(drive: f64, asymmetry: f64, x: f64) -> f64 {
    if drive <= 0.0 {
        return x;
    }
    let c = 0.4 * asymmetry.clamp(-1.0, 1.0);
    let tc = c.tanh();
    ((drive * x + c).tanh() - tc) / (1.0 + tc.abs())
}

/// Smooth unity-slope audio-layer saturator approaching `x` continuously as `drive -> 0+`
/// while staying strictly bounded in `(-1.0, 1.0)` for all positive drives.
pub fn apply_audio_warmth(drive: f64, asymmetry: f64, x: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    if !drive.is_finite() || drive <= 0.0 {
        return x;
    }
    let p = 2.0 + 2.0 / drive.clamp(1e-3, 1.0);
    let abs_x = x.abs();
    let g = if abs_x <= 1.0 {
        x / (1.0 + abs_x.powf(p)).powf(1.0 / p)
    } else {
        x.signum() / (1.0 + abs_x.powf(-p)).powf(1.0 / p)
    };
    let beta = drive / (drive + 0.25);
    (1.0 - beta) * g + beta * asymmetric_warmth(1.0 + drive, asymmetry, x)
}

const AUDIO_WARMTH_LUT_LEN: usize = 4097;
const AUDIO_WARMTH_LUT_CENTER: usize = 2048;
const AUDIO_WARMTH_LUT_SCALE: f64 = 512.0;
const AUDIO_WARMTH_LUT_HALF_RANGE: f64 = 4.0;

/// Precomputed piecewise-linear lookup table for `apply_audio_warmth` over `[-4.0, 4.0]`.
#[derive(Clone, Debug)]
pub(crate) struct AudioWarmthLut {
    table: Vec<f64>,
    drive: f64,
    asymmetry: f64,
}

impl AudioWarmthLut {
    /// Builds a `4097`-point lookup table over `[-4.0, 4.0]` using `apply_audio_warmth`.
    pub(crate) fn new(drive: f64, asymmetry: f64) -> Self {
        let mut table = Vec::with_capacity(AUDIO_WARMTH_LUT_LEN);
        for i in 0..AUDIO_WARMTH_LUT_LEN {
            let x = (i as f64 - AUDIO_WARMTH_LUT_CENTER as f64) / AUDIO_WARMTH_LUT_SCALE;
            table.push(apply_audio_warmth(drive, asymmetry, x));
        }
        Self {
            table,
            drive,
            asymmetry,
        }
    }

    /// Evaluates the warmed sample via linear interpolation inside `(-4.0, 4.0)` and exact fallback outside.
    #[inline]
    pub(crate) fn eval(&self, x: f64) -> f64 {
        if !x.is_finite() {
            return 0.0;
        }
        if x.abs() < AUDIO_WARMTH_LUT_HALF_RANGE {
            let u = x * AUDIO_WARMTH_LUT_SCALE + AUDIO_WARMTH_LUT_CENTER as f64;
            let idx = (u as usize).min(AUDIO_WARMTH_LUT_LEN - 2);
            let frac = (u - idx as f64).clamp(0.0, 1.0);
            self.table[idx] * (1.0 - frac) + self.table[idx + 1] * frac
        } else {
            apply_audio_warmth(self.drive, self.asymmetry, x)
        }
    }
}

/// Nearest-grid quantization (`nearestFracture` in `NonlinearBounds.lean`) with error `<= step / 2`.
pub fn nearest_fracture(step: f64, x: f64) -> f64 {
    if step <= 0.0 || !step.is_finite() || !x.is_finite() {
        return x;
    }
    step * (x / step).round()
}

/// Compresses values above `threshold` by `ratio` and applies linear `makeup` gain.
pub fn bucket_squeeze(threshold: f64, ratio: f64, makeup: f64, x: f64) -> f64 {
    let t = if threshold.is_nan() {
        f64::MIN_POSITIVE
    } else {
        threshold.max(f64::MIN_POSITIVE)
    };
    let r = if ratio.is_nan() { 1.0 } else { ratio.max(1.0) };
    let m = if makeup.is_nan() {
        0.0
    } else {
        makeup.max(0.0)
    };
    let abs_x = x.abs();
    if abs_x <= t || r <= 1.0 {
        m * x
    } else {
        let compressed = (t + (abs_x - t) / r).min(abs_x);
        m * compressed * x.signum()
    }
}

/// Quantizes `|x|` downward onto a uniform grid of spacing `step` (passive: `|q| <= |x|`).
pub fn stepped_fracture(step: f64, x: f64) -> f64 {
    if step <= 0.0 || !step.is_finite() || x == 0.0 || !x.is_finite() {
        return x;
    }
    let abs_x = x.abs();
    let q = (step * (abs_x / step).floor()).min(abs_x);
    x.signum() * q
}

/// Computes bounded transient-to-layer ducking gain in `[0.15, 1.0]`.
pub fn transient_duck_gain(duck_amount: f64, envelope: f64) -> f64 {
    let d = clamp_finite(duck_amount, 0.0, 1.0);
    let e = clamp_finite(envelope, 0.0, 1.0);
    (1.0 - 0.85 * d * e).clamp(0.15, 1.0)
}

#[inline]
fn squeeze_params(squeeze_amount: f64, ratio: f64) -> (f64, f64) {
    let s = clamp_finite(squeeze_amount, 0.0, 1.0);
    let r = if ratio.is_finite() {
        ratio.max(1.0)
    } else {
        1.0
    };
    let one_minus_s = 1.0 - s;
    let rel_t = (0.105 + 0.895 * one_minus_s * one_minus_s).clamp(0.105, 1.0);
    let compressed_peak = rel_t + (1.0 - rel_t) / r;
    let makeup = if compressed_peak > 1e-12 {
        (1.0 / compressed_peak).clamp(1.0, 2.5)
    } else {
        1.0
    };
    (rel_t, makeup)
}

fn nearest_erb_band(erb: f64, band_centers: &[f64]) -> usize {
    if band_centers.is_empty() {
        return ((erb.max(0.0) * 1.2).round() as usize).min(47);
    }
    if band_centers.len() == 1 || erb <= band_centers[0] {
        return 0;
    }
    let last = band_centers.len() - 1;
    if erb >= band_centers[last] {
        return last;
    }
    let hi = band_centers.partition_point(|&c| c < erb).clamp(1, last);
    let lo = hi - 1;
    if (band_centers[hi] - erb).abs() < (erb - band_centers[lo]).abs() {
        hi
    } else {
        lo
    }
}

fn project_erb_to_band_weights(erb: f64, band_centers: &[f64]) -> Option<(usize, f64, usize, f64)> {
    let n = band_centers.len();
    if n == 0 {
        return None;
    }
    if n == 1 || erb <= band_centers[0] {
        return Some((0, 1.0, 0, 0.0));
    }
    if erb >= band_centers[n - 1] {
        return Some((n - 1, 1.0, n - 1, 0.0));
    }
    let idx = band_centers.partition_point(|&c| c < erb);
    let hi = idx.min(n - 1);
    let lo = hi.saturating_sub(1);
    let span = (band_centers[hi] - band_centers[lo]).max(1e-12);
    let w_hi = ((erb - band_centers[lo]) / span).clamp(0.0, 1.0);
    let w_lo = 1.0 - w_hi;
    Some((lo, w_lo, hi, w_hi))
}

/// Applies Phase 2 nonlinearities with default mute/sub-protection context.
pub fn apply_nonlinear_chamber(
    anatomy: &SoundAnatomy,
    params: &NonlinearParams,
    extreme_physics: bool,
) -> SoundAnatomy {
    apply_nonlinear_chamber_full(anatomy, params, false, 100.0, 0.0, 1.0, extreme_physics)
}

/// Applies Phase 2 squeeze, lattice fracture, cross-layer coupling, and warmth state,
/// respecting `dust_muted` and `< sub_clean_cutoff_hz` sub-bass pitch protection.
pub fn apply_nonlinear_chamber_with_context(
    anatomy: &SoundAnatomy,
    params: &NonlinearParams,
    dust_muted: bool,
    sub_clean_cutoff_hz: f64,
    effective_sub_clean: f64,
    extreme_physics: bool,
) -> SoundAnatomy {
    apply_nonlinear_chamber_full(
        anatomy,
        params,
        dust_muted,
        sub_clean_cutoff_hz,
        effective_sub_clean,
        1.0,
        extreme_physics,
    )
}

/// Applies Phase 2 squeeze, lattice fracture, stretch-aware cross-layer coupling, and per-layer warmth state.
pub fn apply_nonlinear_chamber_full(
    anatomy: &SoundAnatomy,
    params: &NonlinearParams,
    dust_muted: bool,
    sub_clean_cutoff_hz: f64,
    effective_sub_clean: f64,
    time_stretch: f64,
    extreme_physics: bool,
) -> SoundAnatomy {
    if params == &NonlinearParams::default() {
        return anatomy.clone();
    }

    let mut out = anatomy.clone();

    let squeeze_amt = clamp_finite(params.squeeze_amount, 0.0, 1.0);
    let max_ratio = if extreme_physics { 32.0 } else { 16.0 };
    let squeeze_ratio = clamp_finite(params.squeeze_ratio, 1.0, max_ratio);
    let fracture_s = clamp_finite(params.fracture_steps, 0.0, 1.0);
    let duck_amt = clamp_finite(params.transient_duck_tonal, 0.0, 1.0);
    let duck_dust_amt = clamp_finite(params.duck_dust, 0.0, 1.0);
    let excite_amt = clamp_finite(params.tonal_excite_dust, 0.0, 1.0);
    let tonal_nl = clamp_finite(params.tonal_nonlinear, 0.0, 1.0);
    let trans_nl = clamp_finite(params.transient_nonlinear, 0.0, 1.0);
    let dust_nl = clamp_finite(params.dust_nonlinear, 0.0, 1.0);

    let sub_clean = clamp_finite(effective_sub_clean, 0.0, 1.0);
    let cutoff_hz = if sub_clean_cutoff_hz.is_finite() {
        sub_clean_cutoff_hz.max(0.0)
    } else {
        100.0
    };
    let stretch = if time_stretch.is_finite() {
        time_stretch.clamp(0.1, 12.0)
    } else {
        1.0
    };

    let hop = out.grid.hop_size.max(1);

    // Precompute transient duck triggers BEFORE squeeze/fracture mutate `ev.local_waveform`.
    let max_partial_frame = out
        .tonal
        .tracks
        .iter()
        .flat_map(|t| t.points.iter().map(|p| p.frame))
        .max()
        .unwrap_or(0);
    let num_frames = out
        .dust
        .num_frames
        .max(out.total_samples.div_ceil(hop))
        .max(max_partial_frame + 1);
    let pre_squeeze_triggers: Option<Vec<f64>> = if (duck_amt > 0.0 || duck_dust_amt > 0.0)
        && !out.transients.events.is_empty()
        && num_frames > 0
    {
        let max_ev_peak = out
            .transients
            .events
            .iter()
            .map(|ev| {
                let w_peak = ev
                    .local_waveform
                    .iter()
                    .map(|s| s.abs())
                    .fold(0.0_f64, f64::max);
                if w_peak > 0.0 {
                    w_peak
                } else {
                    ev.band_energies.iter().copied().fold(0.0_f64, f64::max)
                }
            })
            .fold(0.0_f64, f64::max);
        if max_ev_peak > 1e-12 {
            let mut triggers = vec![0.0_f64; num_frames];
            for ev in &out.transients.events {
                let w_peak = ev
                    .local_waveform
                    .iter()
                    .map(|s| s.abs())
                    .fold(0.0_f64, f64::max);
                let strength = if w_peak > 0.0 {
                    w_peak / max_ev_peak
                } else {
                    ev.band_energies.iter().copied().fold(0.0_f64, f64::max) / max_ev_peak
                };
                let frame = (ev.peak_sample / hop)
                    .min(ev.frame_index)
                    .min(num_frames - 1);
                triggers[frame] = triggers[frame].max(strength.clamp(0.0, 1.0));
            }
            Some(triggers)
        } else {
            None
        }
    } else {
        None
    };

    // a) Stereo-linked per-bucket dynamic squeeze independently per ERB band/frame, dust band/frame, and transient event.
    let eff_tonal_squeeze = params
        .body_squeeze
        .map(|v| clamp_finite(v, 0.0, 1.0))
        .unwrap_or(squeeze_amt * tonal_nl);
    if eff_tonal_squeeze > 0.0 && squeeze_ratio > 1.0 && !out.tonal.tracks.is_empty() {
        let (rel_t, makeup) = squeeze_params(eff_tonal_squeeze, squeeze_ratio);
        let num_erb_bands = if !out.grid.band_center_erb.is_empty() {
            out.grid.band_center_erb.len()
        } else {
            48
        };
        let max_tonal_frames = out
            .tonal
            .tracks
            .iter()
            .flat_map(|t| t.points.iter().map(|p| p.frame + 1))
            .max()
            .unwrap_or(0);

        let mut band_peak = vec![0.0_f64; num_erb_bands];
        let mut frame_band_det = if out.num_channels == 2 && max_tonal_frames > 0 {
            vec![vec![0.0_f64; max_tonal_frames]; num_erb_bands]
        } else {
            Vec::new()
        };

        for track in &out.tonal.tracks {
            for p in &track.points {
                let b = nearest_erb_band(p.erb_smooth, &out.grid.band_center_erb);
                let amp = p.amp_smooth.abs();
                if amp > band_peak[b] {
                    band_peak[b] = amp;
                }
                if !frame_band_det.is_empty()
                    && p.frame < max_tonal_frames
                    && amp > frame_band_det[b][p.frame]
                {
                    frame_band_det[b][p.frame] = amp;
                }
            }
        }

        for track in &mut out.tonal.tracks {
            for p in &mut track.points {
                let orig_hz = hz_from_erb(p.erb_smooth.max(0.0));
                let sub_factor = if orig_hz < cutoff_hz {
                    1.0 - sub_clean
                } else {
                    1.0
                };
                if sub_factor <= 0.0 {
                    continue;
                }
                let b = nearest_erb_band(p.erb_smooth, &out.grid.band_center_erb);
                let peak = band_peak[b];
                if peak > 1e-12 {
                    let amp = p.amp_smooth.abs();
                    let det = if !frame_band_det.is_empty() && p.frame < max_tonal_frames {
                        frame_band_det[b][p.frame].max(amp)
                    } else {
                        amp
                    };
                    if det > 1e-12 {
                        let threshold = rel_t * peak;
                        let gr =
                            bucket_squeeze(threshold, squeeze_ratio, makeup, det).max(0.0) / det;
                        let eff_gr = 1.0 + sub_factor * (gr - 1.0);
                        p.amp_smooth = (p.amp_smooth * eff_gr).max(0.0);
                    } else {
                        p.amp_smooth *= 1.0 - sub_factor;
                    }
                }
            }
        }
    }

    let eff_dust_squeeze = params
        .dust_squeeze
        .map(|v| clamp_finite(v, 0.0, 1.0))
        .unwrap_or(squeeze_amt * dust_nl);
    if eff_dust_squeeze > 0.0 && squeeze_ratio > 1.0 {
        let (rel_t, makeup) = squeeze_params(eff_dust_squeeze, squeeze_ratio);
        let num_bands = out
            .dust
            .band_envelopes
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(0);
        for b in 0..num_bands {
            let band_hz = out
                .grid
                .band_center_hz
                .get(b)
                .copied()
                .or_else(|| out.grid.band_center_erb.get(b).map(|&e| hz_from_erb(e)))
                .unwrap_or(1000.0);
            let sub_factor = if band_hz < cutoff_hz {
                1.0 - sub_clean
            } else {
                1.0
            };
            if sub_factor <= 0.0 {
                continue;
            }
            let shared_peak = out
                .dust
                .band_envelopes
                .iter()
                .filter_map(|ch_bands| ch_bands.get(b))
                .flat_map(|band| band.iter())
                .map(|v| v.abs())
                .fold(0.0_f64, f64::max);
            if shared_peak > 1e-12 {
                let threshold = rel_t * shared_peak;
                if out.num_channels == 2 && out.dust.band_envelopes.len() >= 2 {
                    let (left_ch, right_ch) = out.dust.band_envelopes.split_at_mut(1);
                    if let (Some(l_band), Some(r_band)) =
                        (left_ch[0].get_mut(b), right_ch[0].get_mut(b))
                    {
                        for (lv, rv) in l_band.iter_mut().zip(r_band.iter_mut()) {
                            let l = lv.max(0.0);
                            let r = rv.max(0.0);
                            let det = l.max(r);
                            if det > 1e-12 {
                                let gr = bucket_squeeze(threshold, squeeze_ratio, makeup, det)
                                    .max(0.0)
                                    / det;
                                let eff_gr = 1.0 + sub_factor * (gr - 1.0);
                                *lv = l * eff_gr;
                                *rv = r * eff_gr;
                            } else {
                                *lv = l * (1.0 - sub_factor);
                                *rv = r * (1.0 - sub_factor);
                            }
                        }
                    }
                } else {
                    for ch_bands in &mut out.dust.band_envelopes {
                        if let Some(band) = ch_bands.get_mut(b) {
                            for env in band {
                                let orig = *env;
                                let q =
                                    bucket_squeeze(threshold, squeeze_ratio, makeup, orig).max(0.0);
                                *env = (orig + sub_factor * (q - orig)).max(0.0);
                            }
                        }
                    }
                }
            }
        }
    }

    let eff_trans_squeeze = params
        .hits_squeeze
        .map(|v| clamp_finite(v, 0.0, 1.0))
        .unwrap_or(squeeze_amt * trans_nl);
    if !params.preserve_transient_crest && eff_trans_squeeze > 0.0 && squeeze_ratio > 1.0 {
        let (rel_t, makeup) = squeeze_params(eff_trans_squeeze, squeeze_ratio);
        let raw_peaks: Vec<f64> = out
            .transients
            .events
            .iter()
            .map(|ev| {
                ev.local_waveform
                    .iter()
                    .map(|s| s.abs())
                    .fold(0.0_f64, f64::max)
            })
            .collect();
        let mut linked_ev_peaks = raw_peaks.clone();
        if out.num_channels == 2 {
            for (i, ev_i) in out.transients.events.iter().enumerate() {
                let mut shared = raw_peaks[i];
                for (j, ev_j) in out.transients.events.iter().enumerate() {
                    if ev_j.channel != ev_i.channel
                        && ev_i.peak_sample.abs_diff(ev_j.peak_sample) <= hop
                    {
                        shared = shared.max(raw_peaks[j]);
                    }
                }
                linked_ev_peaks[i] = shared;
            }
        }

        for (ev, peak) in out.transients.events.iter_mut().zip(linked_ev_peaks) {
            if peak > 1e-12 {
                let threshold = rel_t * peak;
                let orig_sq_sum: f64 = ev.local_waveform.iter().map(|s| s * s).sum();
                for s in &mut ev.local_waveform {
                    *s = bucket_squeeze(threshold, squeeze_ratio, makeup, *s);
                }
                let new_sq_sum: f64 = ev.local_waveform.iter().map(|s| s * s).sum();
                if orig_sq_sum > 1e-24 {
                    let rms_scale = (new_sq_sum / orig_sq_sum).sqrt();
                    for e in &mut ev.band_energies {
                        *e *= rms_scale;
                    }
                }
            }
        }
    }

    // b) Stepped digital fracture on partial amp_smooth, erb_smooth, dust band_envelopes, and transient waveforms.
    let frac_span = if extreme_physics { 0.43 } else { 0.25 };
    let eff_tonal_frac = fracture_s * tonal_nl;
    if eff_tonal_frac > 0.0 {
        let delta_a = 0.02 + frac_span * eff_tonal_frac;
        let delta_e = 0.15 + 1.2 * eff_tonal_frac;

        for track in &mut out.tonal.tracks {
            let peak = track
                .points
                .iter()
                .map(|p| p.amp_smooth.abs())
                .fold(0.0_f64, f64::max);
            for p in &mut track.points {
                let orig_erb = p.erb_smooth;
                let orig_hz = hz_from_erb(orig_erb.max(0.0));
                let sub_factor = if orig_hz < cutoff_hz {
                    1.0 - sub_clean
                } else {
                    1.0
                };
                if peak > 1e-12 && sub_factor > 0.0 {
                    let old_amp = p.amp_smooth;
                    let q_amp = stepped_fracture(delta_a * peak, old_amp).max(0.0);
                    let new_amp = (old_amp + sub_factor * (q_amp - old_amp)).max(0.0);
                    if old_amp > 1e-12 {
                        let drift_scale = (new_amp / old_amp).clamp(0.0, 1.0);
                        p.amp_drift *= 1.0 + sub_factor * (drift_scale - 1.0);
                    }
                    p.amp_smooth = new_amp;
                }
                let quantized_erb = nearest_fracture(delta_e, orig_erb).max(0.0);
                p.erb_smooth = (orig_erb + sub_factor * (quantized_erb - orig_erb)).max(0.0);
            }
        }
    }

    let eff_dust_frac = fracture_s * dust_nl;
    if eff_dust_frac > 0.0 {
        let delta_a = 0.02 + frac_span * eff_dust_frac;
        for ch_bands in &mut out.dust.band_envelopes {
            for (b, band) in ch_bands.iter_mut().enumerate() {
                let band_hz = out
                    .grid
                    .band_center_hz
                    .get(b)
                    .copied()
                    .or_else(|| out.grid.band_center_erb.get(b).map(|&e| hz_from_erb(e)))
                    .unwrap_or(1000.0);
                let sub_factor = if band_hz < cutoff_hz {
                    1.0 - sub_clean
                } else {
                    1.0
                };
                if sub_factor <= 0.0 {
                    continue;
                }
                let peak = band.iter().map(|v| v.abs()).fold(0.0_f64, f64::max);
                if peak > 1e-12 {
                    let step = delta_a * peak;
                    for env in band {
                        let orig = *env;
                        let q = stepped_fracture(step, orig).max(0.0);
                        *env = (orig + sub_factor * (q - orig)).max(0.0);
                    }
                }
            }
        }
    }

    let eff_trans_frac = fracture_s * trans_nl;
    if eff_trans_frac > 0.0 {
        let delta_a = 0.02 + frac_span * eff_trans_frac;
        for ev in &mut out.transients.events {
            let peak = ev
                .local_waveform
                .iter()
                .map(|s| s.abs())
                .fold(0.0_f64, f64::max);
            if peak > 1e-12 {
                let orig_sq_sum: f64 = ev.local_waveform.iter().map(|s| s * s).sum();
                let step = delta_a * peak;
                for s in &mut ev.local_waveform {
                    *s = stepped_fracture(step, *s);
                }
                let new_sq_sum: f64 = ev.local_waveform.iter().map(|s| s * s).sum();
                if orig_sq_sum > 1e-24 {
                    let rms_scale = (new_sq_sum / orig_sq_sum).sqrt();
                    for e in &mut ev.band_energies {
                        *e *= rms_scale;
                    }
                }
            }
        }
    }

    // c) Bounded cross-layer coupling using pre-squeeze transient triggers and stretch-aware release.
    if let Some(triggers) = pre_squeeze_triggers {
        let sr = out.sample_rate.max(1) as f64;
        let hop_sec = hop as f64 / sr;
        let tau_sec = (clamp_finite(params.duck_release_ms, 10.0, 1000.0) / 1000.0) / stretch;
        let decay = (-hop_sec / tau_sec).exp();
        let mut e_trans = vec![0.0_f64; num_frames];
        let mut env = 0.0_f64;
        for (slot, &trig) in e_trans.iter_mut().zip(triggers.iter()) {
            env = (env * decay).max(trig).clamp(0.0, 1.0);
            *slot = env;
        }

        if duck_amt > 0.0 {
            for track in &mut out.tonal.tracks {
                for p in &mut track.points {
                    let e = e_trans.get(p.frame).copied().unwrap_or(0.0);
                    let gain = transient_duck_gain(duck_amt, e);
                    p.amp_smooth *= gain;
                    p.amp_drift *= gain;
                }
            }
        }

        if duck_dust_amt > 0.0 {
            for ch_bands in &mut out.dust.band_envelopes {
                for band in ch_bands {
                    for (f, env_val) in band.iter_mut().enumerate() {
                        let e = e_trans.get(f).copied().unwrap_or(0.0);
                        let gain = transient_duck_gain(duck_dust_amt, e);
                        *env_val = (*env_val * gain).max(0.0);
                    }
                }
            }
        }
    }

    if excite_amt > 0.0 && !dust_muted && !out.dust.band_envelopes.is_empty() {
        let num_ch = out.dust.band_envelopes.len();
        let num_bands = out.dust.band_envelopes[0].len();
        let dust_frames = out.dust.band_envelopes[0]
            .first()
            .map(|v| v.len())
            .unwrap_or(0);

        if num_bands > 0 && dust_frames > 0 {
            let fallback_centers: Vec<f64> = if out.grid.band_center_erb.len() == num_bands {
                Vec::new()
            } else {
                let min_e = erb_from_hz(20.0);
                let max_e = erb_from_hz((out.sample_rate.max(40) as f64) * 0.5);
                (0..num_bands)
                    .map(|b| {
                        if num_bands == 1 {
                            0.5 * (min_e + max_e)
                        } else {
                            min_e + (max_e - min_e) * (b as f64 / (num_bands - 1) as f64)
                        }
                    })
                    .collect()
            };
            let centers = if out.grid.band_center_erb.len() == num_bands {
                &out.grid.band_center_erb
            } else {
                &fallback_centers
            };

            let mut tonal_sq = vec![vec![vec![0.0_f64; dust_frames]; num_bands]; num_ch];
            for track in &out.tonal.tracks {
                let ch = track.channel.min(num_ch - 1);
                for p in &track.points {
                    if p.frame >= dust_frames {
                        continue;
                    }
                    let amp = (p.amp_smooth + p.amp_drift).max(0.0);
                    if amp <= 1e-12 {
                        continue;
                    }
                    let erb = (p.erb_smooth + p.erb_drift).max(0.0);
                    if let Some((b0, w0, b1, w1)) = project_erb_to_band_weights(erb, centers) {
                        let e2 = amp * amp;
                        tonal_sq[ch][b0][p.frame] += w0 * e2;
                        if b1 != b0 {
                            tonal_sq[ch][b1][p.frame] += w1 * e2;
                        }
                    }
                }
            }

            for (ch_dust, ch_tonal) in out.dust.band_envelopes.iter_mut().zip(tonal_sq.iter()) {
                for (band_dust, band_tonal) in ch_dust.iter_mut().zip(ch_tonal.iter()) {
                    for (env, &sq) in band_dust.iter_mut().zip(band_tonal.iter()) {
                        let tonal_band_env = sq.sqrt();
                        let delta = (0.5 * excite_amt * tonal_band_env).clamp(0.0, 0.5);
                        *env += delta;
                    }
                }
            }
        }
    }

    // d) Per-layer warmth state applied inside CoherentSynthesizer before summation.
    let max_drive = if extreme_physics { 12.0 } else { 4.0 };
    let clamped_drive = clamp_finite(params.warmth_drive, 0.0, max_drive);
    let asym = clamp_finite(params.warmth_asymmetry, -1.0, 1.0);
    out.tonal_warmth = LayerWarmthState {
        drive: params
            .body_warmth
            .map(|v| clamp_finite(v, 0.0, max_drive))
            .unwrap_or(clamped_drive * tonal_nl),
        asymmetry: asym,
    };
    out.transient_warmth = LayerWarmthState {
        drive: params
            .hits_warmth
            .map(|v| clamp_finite(v, 0.0, max_drive))
            .unwrap_or(clamped_drive * trans_nl),
        asymmetry: asym,
    };
    out.dust_warmth = LayerWarmthState {
        drive: params
            .dust_warmth
            .map(|v| clamp_finite(v, 0.0, max_drive))
            .unwrap_or(clamped_drive * dust_nl),
        asymmetry: asym,
    };

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{
        DustLayer, EarGrid, PartialPoint, PartialTrack, TonalLayer, TransientEvent, TransientLayer,
    };
    use std::f64::consts::PI;

    fn dummy_anatomy() -> SoundAnatomy {
        let num_bands = 4;
        let num_frames = 8;
        let grid = EarGrid {
            sample_rate: 48_000,
            fft_size: 2048,
            hop_size: 512,
            num_bands,
            band_center_erb: vec![2.0, 6.0, 12.0, 20.0],
            band_center_hz: vec![60.0, 220.0, 650.0, 1800.0],
            band_bandwidth_hz: vec![30.0, 50.0, 95.0, 220.0],
            band_weights: vec![vec![0.25; 1025]; num_bands],
        };
        let track = PartialTrack {
            id: 1,
            channel: 0,
            onset_frame: 0,
            onset_phase: 0.0,
            points: (0..num_frames)
                .map(|f| PartialPoint {
                    frame: f,
                    erb_smooth: 10.0,
                    erb_drift: 0.05,
                    amp_smooth: if f == 0 { 0.8 } else { 0.2 },
                    amp_drift: 0.02,
                    inst_phase: f as f64 * 0.1,
                })
                .collect(),
        };
        let event = TransientEvent {
            id: 1,
            channel: 0,
            peak_sample: 512,
            frame_index: 1,
            duration_samples: 64,
            band_energies: vec![0.4, 0.3, 0.2, 0.1],
            local_waveform: vec![0.9; 64],
        };
        let dust_env = vec![vec![vec![0.1; num_frames]; num_bands]];
        SoundAnatomy {
            sample_rate: 48_000,
            num_channels: 1,
            total_samples: num_frames * 512,
            grid,
            tonal: TonalLayer {
                tracks: vec![track],
            },
            transients: TransientLayer {
                events: vec![event],
            },
            dust: DustLayer {
                num_frames,
                orig_band_envelopes: dust_env.clone(),
                band_envelopes: dust_env,
                raw_residual: vec![vec![0.01; num_frames * 512]],
            },
            tonal_warmth: LayerWarmthState::default(),
            transient_warmth: LayerWarmthState::default(),
            dust_warmth: LayerWarmthState::default(),
        }
    }

    #[test]
    fn warmth_satisfies_bounds_and_monotonicity() {
        assert_eq!(asymmetric_warmth(0.0, 0.7, 0.42), 0.42);
        assert_eq!(asymmetric_warmth(-1.0, 0.7, -0.42), -0.42);
        for &a in &[-1.0, -0.5, 0.0, 0.65, 1.0] {
            for &d in &[0.1, 1.5, 4.0, 12.0] {
                assert_eq!(asymmetric_warmth(d, a, 0.0), 0.0);
                let mut prev = asymmetric_warmth(d, a, -1.0);
                assert!(prev.abs() < 1.0);
                for i in -9..=10 {
                    let x = i as f64 * 0.1;
                    let w = asymmetric_warmth(d, a, x);
                    assert!(w.abs() < 1.0);
                    assert!(
                        w > prev,
                        "expected strict monotonicity at d={d}, a={a}, x={x}"
                    );
                    prev = w;
                }
            }
        }
    }

    #[test]
    fn audio_warmth_preserves_chord_rms_and_small_drive_continuity() {
        let sr = 48_000.0;
        let n = 4800usize;
        let chord: Vec<f64> = (0..n)
            .map(|i| {
                let t = i as f64 / sr;
                0.22 * (2.0 * PI * 261.63 * t).sin()
                    + 0.22 * (2.0 * PI * 329.63 * t).sin()
                    + 0.22 * (2.0 * PI * 392.00 * t).sin()
                    + 0.18 * (2.0 * PI * 493.88 * t).sin()
            })
            .collect();
        let in_rms = (chord.iter().map(|s| s * s).sum::<f64>() / n as f64).sqrt();
        for &asym in &[-0.8, 0.0, 0.8] {
            let out: Vec<f64> = chord
                .iter()
                .map(|&s| apply_audio_warmth(0.25, asym, s))
                .collect();
            assert!(out.iter().all(|s| s.is_finite() && s.abs() < 1.0));
            let out_rms = (out.iter().map(|s| s * s).sum::<f64>() / n as f64).sqrt();
            let delta_db = 20.0 * (out_rms / in_rms).log10();
            assert!(
                delta_db.abs() <= 2.5,
                "warmth drive=0.25 asym={asym} shifted chord RMS by {delta_db:.3} dB"
            );
        }

        // Continuity at drive -> 0+ and exact zero-DC / unit bound
        assert_eq!(apply_audio_warmth(0.0, 0.5, 0.95), 0.95);
        assert_eq!(apply_audio_warmth(0.25, 0.9, 0.0), 0.0);
        let small = apply_audio_warmth(1e-4, 0.5, 0.95);
        assert!(
            (small - 0.95).abs() < 5e-4,
            "expected smooth continuity at drive=1e-4, got {small}"
        );
        let tiny = apply_audio_warmth(1e-9, 0.5, 0.95);
        assert!(
            (tiny - 0.95).abs() < 1e-8,
            "expected drive -> 0+ convergence, got {tiny}"
        );
        assert!(apply_audio_warmth(0.01, 0.5, 10.0).abs() < 1.0);
    }

    #[test]
    fn squeeze_clamps_and_respects_bound() {
        for &(t, r, m, x) in &[
            (0.0, 0.5, -1.0, 0.5),
            (0.2, 4.0, 1.5, 0.8),
            (0.2, 4.0, 1.5, -0.8),
            (0.3, 1.0, 2.0, 0.1),
        ] {
            let y = bucket_squeeze(t, r, m, x);
            assert!(y.abs() <= m.max(0.0) * x.abs());
        }
    }

    #[test]
    fn fracture_is_passive_and_within_step() {
        assert_eq!(stepped_fracture(0.0, 0.42), 0.42);
        for &step in &[0.05, 0.1, 0.37, 1.2] {
            for &x in &[-1.33, -0.5, -0.01, 0.0, 0.01, 0.7, 1.44] {
                let q = stepped_fracture(step, x);
                assert!(q.abs() <= x.abs(), "step={step}, x={x}, q={q}");
                assert!((q - x).abs() <= step + 1e-12, "step={step}, x={x}, q={q}");

                let nq = nearest_fracture(step, x);
                assert!(
                    (nq - x).abs() <= step * 0.5 + 1e-12,
                    "nearest_fracture step={step}, x={x}, nq={nq}"
                );
            }
        }
    }

    #[test]
    fn duck_gain_is_strictly_bounded() {
        assert_eq!(transient_duck_gain(-1.0, 0.5), 1.0);
        let max_duck = transient_duck_gain(2.0, 2.0);
        assert!((0.15..=1.0).contains(&max_duck));
        assert!((max_duck - 0.15).abs() < 1e-12);
        assert!((transient_duck_gain(0.5, 0.5) - 0.7875).abs() < 1e-12);
    }

    #[test]
    fn default_params_is_exact_noop() {
        let a = dummy_anatomy();
        let b = apply_nonlinear_chamber(&a, &NonlinearParams::default(), false);
        assert_eq!(
            b.tonal.tracks[0].points.len(),
            a.tonal.tracks[0].points.len()
        );
        assert_eq!(b.tonal_warmth, LayerWarmthState::default());
        assert_eq!(
            b.tonal.tracks[0].points[0].amp_smooth,
            a.tonal.tracks[0].points[0].amp_smooth
        );
        assert_eq!(b.dust.band_envelopes, a.dust.band_envelopes);
    }

    #[test]
    fn chamber_applies_squeeze_fracture_coupling_and_warmth() {
        let a = dummy_anatomy();
        let params = NonlinearParams {
            squeeze_amount: 0.75,
            squeeze_ratio: 6.0,
            warmth_drive: 8.0,
            warmth_asymmetry: 0.5,
            fracture_steps: 0.5,
            transient_duck_tonal: 0.8,
            tonal_excite_dust: 0.6,
            ..NonlinearParams::default()
        };
        let std_out = apply_nonlinear_chamber(&a, &params, false);
        assert_eq!(std_out.tonal_warmth.drive, 4.0);
        assert_eq!(std_out.transient_warmth.drive, 4.0);
        assert_eq!(std_out.dust_warmth.drive, 4.0);

        let ext_out = apply_nonlinear_chamber(&a, &params, true);
        assert_eq!(ext_out.tonal_warmth.drive, 8.0);
        // Ducking at frame 1 should reduce tonal amp compared to frame 0 or original
        assert!(
            ext_out.tonal.tracks[0].points[1].amp_smooth < a.tonal.tracks[0].points[1].amp_smooth
        );
        // ERB lattice delta_e = 0.15 + 1.2 * 0.5 = 0.75 -> 10.0 rounds to 9.75
        assert!((ext_out.tonal.tracks[0].points[0].erb_smooth - 9.75).abs() < 1e-12);
        // Tonal excitation increases dust envelope near ERB 9.75 (bands 1 and 2)
        assert!(ext_out.dust.band_envelopes[0][2][0] > a.dust.band_envelopes[0][2][0]);
    }

    #[test]
    fn context_respects_dust_muted_sub_protection_and_per_layer_nl() {
        let mut a = dummy_anatomy();
        a.tonal.tracks[0].points[0].erb_smooth = erb_from_hz(55.0);
        // Simulate dust_mix = 0.0
        for ch_b in &mut a.dust.band_envelopes {
            for b in ch_b {
                b.fill(0.0);
            }
        }
        let params = NonlinearParams {
            squeeze_amount: 0.8,
            squeeze_ratio: 8.0,
            warmth_drive: 3.0,
            fracture_steps: 0.6,
            tonal_excite_dust: 0.9,
            transient_nonlinear: 0.0,
            ..NonlinearParams::default()
        };
        let out = apply_nonlinear_chamber_with_context(&a, &params, true, 100.0, 1.0, false);
        // dust_muted=true prevents shimmer injection
        assert!(out.dust.band_envelopes[0]
            .iter()
            .flatten()
            .all(|&v| v == 0.0));
        // transient_nonlinear=0.0 preserves raw transient waveform and sets transient warmth drive to 0
        assert_eq!(
            out.transients.events[0].local_waveform,
            a.transients.events[0].local_waveform
        );
        assert_eq!(out.transient_warmth.drive, 0.0);
        assert_eq!(out.tonal_warmth.drive, 3.0);
        // 55 Hz < 100 Hz with effective_sub_clean=1.0 is protected from ERB fracture
        assert!((out.tonal.tracks[0].points[0].erb_smooth - erb_from_hz(55.0)).abs() < 1e-12);
    }

    #[test]
    fn per_layer_overrides_sub_lock_transient_fracture_and_stretch_release() {
        let mut a = dummy_anatomy();
        // Put tonal track at 55 Hz (< 100 Hz)
        a.tonal.tracks[0].points[0].erb_smooth = erb_from_hz(55.0);
        let orig_sub_amp = a.tonal.tracks[0].points[0].amp_smooth;
        let orig_sub_dust = a.dust.band_envelopes[0][0][0];

        // 1. Sub-Lock = 1.0 shields <100 Hz tonal amp and dust band from squeeze and amplitude fracture,
        // while transient fracture quantizes Hits and per-layer overrides decouple squeeze & warmth.
        let params = NonlinearParams {
            squeeze_amount: 0.9,
            squeeze_ratio: 10.0,
            warmth_drive: 1.0,
            fracture_steps: 0.7,
            body_squeeze: Some(0.0),
            hits_squeeze: Some(0.0),
            dust_squeeze: Some(0.9),
            body_warmth: Some(0.0),
            hits_warmth: Some(2.5),
            dust_warmth: Some(0.5),
            ..NonlinearParams::default()
        };
        let out = apply_nonlinear_chamber_full(&a, &params, false, 100.0, 1.0, 1.0, true);
        assert_eq!(out.tonal_warmth.drive, 0.0);
        assert_eq!(out.transient_warmth.drive, 2.5);
        assert_eq!(out.dust_warmth.drive, 0.5);
        assert!((out.tonal.tracks[0].points[0].amp_smooth - orig_sub_amp).abs() < 1e-12);
        assert!((out.dust.band_envelopes[0][0][0] - orig_sub_dust).abs() < 1e-12);
        assert_ne!(
            out.transients.events[0].local_waveform,
            a.transients.events[0].local_waveform
        );

        // 2. Stretch-aware release: 2x stretch uses tau_sec / 2 in analysis frames so wall-clock release stays true.
        let duck_params = NonlinearParams {
            transient_duck_tonal: 1.0,
            duck_release_ms: 120.0,
            ..NonlinearParams::default()
        };
        let out_1x = apply_nonlinear_chamber_full(&a, &duck_params, false, 100.0, 0.0, 1.0, false);
        let out_2x = apply_nonlinear_chamber_full(&a, &duck_params, false, 100.0, 0.0, 2.0, false);
        assert!(
            out_2x.tonal.tracks[0].points[4].amp_smooth
                > out_1x.tonal.tracks[0].points[4].amp_smooth + 1e-3,
            "2x time_stretch should recover faster in analysis frames to preserve wall-clock release ms"
        );
    }

    #[test]
    fn squeeze_params_is_continuous_and_monotonic_on_demo_corner1() {
        use crate::{
            load_audio, AnatomyOperator, DefaultMorphologyDecomposer, LayerMask,
            MorphologyDecomposer, PhaseCoherentSynthesizer, UnifiedAnatomyOperator,
        };

        for &r in &[1.0, 2.5, 6.0, 16.0, 32.0, f64::NAN, f64::INFINITY] {
            let (t0, m0) = squeeze_params(0.0, r);
            assert!((t0 - 1.0).abs() < 1e-12, "r={r}: rel_t(0)={t0}");
            assert!((m0 - 1.0).abs() < 1e-12, "r={r}: makeup(0)={m0}");

            let (t1, _m1) = squeeze_params(1.0, r);
            assert!((t1 - 0.105).abs() < 1e-12, "r={r}: rel_t(1)={t1}");
        }

        let buf = load_audio("demo:corner1_percussive").expect("load corner1");
        let anat = DefaultMorphologyDecomposer::new()
            .decompose(&buf)
            .expect("decompose corner1");
        let op = UnifiedAnatomyOperator::new();
        let syn = PhaseCoherentSynthesizer::new();

        let rms_of = |params: &SculptParams, mask: LayerMask| -> f64 {
            let sculpted = op.apply(&anat, params);
            syn.synthesize_with_stats(&sculpted, 1.0, 0.0, false, mask, None)
                .expect("synthesize")
                .audio
                .rms()
        };

        let levels = [0.0, 0.05, 0.10, 0.25, 0.50];
        let mut prev_body = 0.0_f64;
        let mut prev_hits = 0.0_f64;
        for &s in &levels {
            let body_p = SculptParams {
                nonlinear: NonlinearParams {
                    squeeze_ratio: 6.0,
                    body_squeeze: Some(s),
                    ..NonlinearParams::default()
                },
                ..SculptParams::default()
            };
            let body_rms = rms_of(
                &body_p,
                LayerMask {
                    tonal: true,
                    transients: false,
                    dust: false,
                },
            );
            assert!(
                body_rms >= prev_body,
                "body RMS dipped at s={s}: {body_rms} < {prev_body}"
            );
            if s > 0.0 {
                assert!(
                    body_rms > prev_body,
                    "body RMS did not strictly increase at s={s}: {body_rms} <= {prev_body}"
                );
            }
            prev_body = body_rms;

            let hits_p = SculptParams {
                nonlinear: NonlinearParams {
                    squeeze_ratio: 6.0,
                    hits_squeeze: Some(s),
                    preserve_transient_crest: false,
                    ..NonlinearParams::default()
                },
                ..SculptParams::default()
            };
            let hits_rms = rms_of(
                &hits_p,
                LayerMask {
                    tonal: false,
                    transients: true,
                    dust: false,
                },
            );
            assert!(
                hits_rms >= prev_hits,
                "hits RMS dipped at s={s}: {hits_rms} < {prev_hits}"
            );
            if s > 0.0 {
                assert!(
                    hits_rms > prev_hits,
                    "hits RMS did not strictly increase at s={s}: {hits_rms} <= {prev_hits}"
                );
            }
            prev_hits = hits_rms;
        }
    }

    #[test]
    fn collect_sculpt_warnings_covers_hits_warmth_with_and_without_keep_drum_snap() {
        let mut with_snap = SculptParams::default();
        with_snap.nonlinear.preserve_transient_crest = true;
        with_snap.nonlinear.transient_nonlinear = 0.0;
        with_snap.nonlinear.hits_warmth = Some(1.2);
        let w_snap = collect_sculpt_warnings(&with_snap);
        assert!(w_snap.contains(
            &"Hits Warmth Override (--hits-warmth) > 0 overrides Hits FX Mix (--hits-fx) = 0 while Keep Drum Snap (--bypass-hits-squeeze) is enabled; clear Hits Warmth Override for dry Hits"
        ));

        let mut without_snap = SculptParams::default();
        without_snap.nonlinear.preserve_transient_crest = false;
        without_snap.nonlinear.transient_nonlinear = 0.0;
        without_snap.nonlinear.hits_warmth = Some(1.2);
        let w_nosnap = collect_sculpt_warnings(&without_snap);
        assert!(w_nosnap.contains(
            &"Hits Warmth Override (--hits-warmth) > 0 overrides Hits FX Mix (--hits-fx) = 0; clear Hits Warmth Override for dry Hits"
        ));

        let mut zero_override = SculptParams::default();
        zero_override.nonlinear.preserve_transient_crest = false;
        zero_override.nonlinear.transient_nonlinear = 0.0;
        zero_override.nonlinear.hits_warmth = Some(0.0);
        assert!(collect_sculpt_warnings(&zero_override).is_empty());
    }

    #[test]
    fn collect_sculpt_warnings_covers_three_layer_override_matrix_and_builtin_presets() {
        let raw_field_names = [
            "preserve_transient_crest",
            "transient_nonlinear",
            "tonal_nonlinear",
            "dust_nonlinear",
            "squeeze_ratio",
            "body_warmth",
            "body_squeeze",
            "hits_warmth",
            "hits_squeeze",
            "dust_warmth",
            "dust_squeeze",
        ];

        // Hits squeeze override: fires only when Keep Drum Snap is off.
        let mut hits_sq_bypassed = SculptParams::default();
        hits_sq_bypassed.nonlinear.preserve_transient_crest = true;
        hits_sq_bypassed.nonlinear.transient_nonlinear = 0.0;
        hits_sq_bypassed.nonlinear.hits_squeeze = Some(0.4);
        let w_bypassed = collect_sculpt_warnings(&hits_sq_bypassed);
        assert_eq!(w_bypassed.len(), 1);
        assert!(w_bypassed.contains(
            &"Hits Squeeze Override (--hits-squeeze) is bypassed while Keep Drum Snap (--bypass-hits-squeeze) is enabled; pass --no-bypass-hits-squeeze or uncheck Keep Drum Snap"
        ));

        let mut hits_sq_override = SculptParams::default();
        hits_sq_override.nonlinear.preserve_transient_crest = false;
        hits_sq_override.nonlinear.transient_nonlinear = 0.0;
        hits_sq_override.nonlinear.hits_squeeze = Some(0.4);
        let w_hits_sq = collect_sculpt_warnings(&hits_sq_override);
        assert_eq!(w_hits_sq.len(), 1);
        assert!(w_hits_sq.contains(
            &"Hits Squeeze Override (--hits-squeeze) > 0 overrides Hits FX Mix (--hits-fx) = 0; clear Hits Squeeze Override or enable Keep Drum Snap (--bypass-hits-squeeze) for dry Hits"
        ));

        // Body warmth & squeeze overrides.
        let mut body_overrides = SculptParams::default();
        body_overrides.nonlinear.tonal_nonlinear = 0.0;
        body_overrides.nonlinear.body_warmth = Some(0.5);
        body_overrides.nonlinear.body_squeeze = Some(0.3);
        let w_body = collect_sculpt_warnings(&body_overrides);
        assert_eq!(w_body.len(), 2);
        assert!(w_body.contains(
            &"Body Warmth Override (--body-warmth) > 0 overrides Body FX Mix (--body-fx) = 0; clear Body Warmth Override for dry Body"
        ));
        assert!(w_body.contains(
            &"Body Squeeze Override (--body-squeeze) > 0 overrides Body FX Mix (--body-fx) = 0; clear Body Squeeze Override for dry Body"
        ));

        // Dust warmth & squeeze overrides.
        let mut dust_overrides = SculptParams::default();
        dust_overrides.nonlinear.dust_nonlinear = 0.0;
        dust_overrides.nonlinear.dust_warmth = Some(0.5);
        dust_overrides.nonlinear.dust_squeeze = Some(0.3);
        let w_dust = collect_sculpt_warnings(&dust_overrides);
        assert_eq!(w_dust.len(), 2);
        assert!(w_dust.contains(
            &"Dust Warmth Override (--dust-warmth) > 0 overrides Dust FX Mix (--dust-fx) = 0; clear Dust Warmth Override for dry Dust"
        ));
        assert!(w_dust.contains(
            &"Dust Squeeze Override (--dust-squeeze) > 0 overrides Dust FX Mix (--dust-fx) = 0; clear Dust Squeeze Override for dry Dust"
        ));

        // All 5 new warnings together plus hits warmth, and ensure zero raw struct identifiers.
        let mut all_overrides = SculptParams::default();
        all_overrides.nonlinear.preserve_transient_crest = false;
        all_overrides.nonlinear.transient_nonlinear = 0.0;
        all_overrides.nonlinear.tonal_nonlinear = 0.0;
        all_overrides.nonlinear.dust_nonlinear = 0.0;
        all_overrides.nonlinear.hits_warmth = Some(0.5);
        all_overrides.nonlinear.hits_squeeze = Some(0.5);
        all_overrides.nonlinear.body_warmth = Some(0.5);
        all_overrides.nonlinear.body_squeeze = Some(0.5);
        all_overrides.nonlinear.dust_warmth = Some(0.5);
        all_overrides.nonlinear.dust_squeeze = Some(0.5);
        let w_all = collect_sculpt_warnings(&all_overrides);
        assert_eq!(w_all.len(), 6);
        for msg in &w_all {
            for field in &raw_field_names {
                assert!(
                    !msg.contains(field),
                    "warning {msg:?} leaked raw struct identifier {field:?}"
                );
            }
        }

        // Some(0.0) and non-zero FX Mix emit no override warnings.
        let mut dry_zeros = SculptParams::default();
        dry_zeros.nonlinear.preserve_transient_crest = false;
        dry_zeros.nonlinear.transient_nonlinear = 0.0;
        dry_zeros.nonlinear.tonal_nonlinear = 0.0;
        dry_zeros.nonlinear.dust_nonlinear = 0.0;
        dry_zeros.nonlinear.hits_warmth = Some(0.0);
        dry_zeros.nonlinear.hits_squeeze = Some(0.0);
        dry_zeros.nonlinear.body_warmth = Some(0.0);
        dry_zeros.nonlinear.body_squeeze = Some(0.0);
        dry_zeros.nonlinear.dust_warmth = Some(0.0);
        dry_zeros.nonlinear.dust_squeeze = Some(0.0);
        assert!(collect_sculpt_warnings(&dry_zeros).is_empty());

        let mut active_fx = SculptParams::default();
        active_fx.nonlinear.preserve_transient_crest = false;
        active_fx.nonlinear.transient_nonlinear = 0.5;
        active_fx.nonlinear.tonal_nonlinear = 0.5;
        active_fx.nonlinear.dust_nonlinear = 0.5;
        active_fx.nonlinear.hits_warmth = Some(0.5);
        active_fx.nonlinear.hits_squeeze = Some(0.5);
        active_fx.nonlinear.body_warmth = Some(0.5);
        active_fx.nonlinear.body_squeeze = Some(0.5);
        active_fx.nonlinear.dust_warmth = Some(0.5);
        active_fx.nonlinear.dust_squeeze = Some(0.5);
        assert!(collect_sculpt_warnings(&active_fx).is_empty());

        // All 17 built-in presets produce zero warnings.
        let presets = crate::presets::builtin_presets();
        assert_eq!(presets.len(), 17);
        for spec in &presets {
            let w = collect_sculpt_warnings(&spec.params);
            assert!(
                w.is_empty(),
                "built-in preset {} produced unexpected warnings: {w:?}",
                spec.slug
            );
        }
    }
}

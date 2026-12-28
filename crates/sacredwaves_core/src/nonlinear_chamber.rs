//! Per-layer dynamic squeeze, stepped lattice fracture, cross-layer coupling, and bounded asymmetric warmth.

use crate::ear_space::erb_from_hz;
use crate::types::{LayerWarmthState, NonlinearParams, SoundAnatomy};

#[inline]
fn clamp_finite(value: f64, min: f64, max: f64) -> f64 {
    if value.is_nan() {
        min
    } else {
        value.clamp(min, max)
    }
}

pub fn asymmetric_warmth(drive: f64, asymmetry: f64, x: f64) -> f64 {
    if drive <= 0.0 {
        return x;
    }
    let c = 0.4 * asymmetry.clamp(-1.0, 1.0);
    let tc = c.tanh();
    ((drive * x + c).tanh() - tc) / (1.0 + tc.abs())
}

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

pub fn stepped_fracture(step: f64, x: f64) -> f64 {
    if step <= 0.0 || !step.is_finite() || x == 0.0 || !x.is_finite() {
        return x;
    }
    let abs_x = x.abs();
    let q = (step * (abs_x / step).floor()).min(abs_x);
    x.signum() * q
}

pub fn transient_duck_gain(duck_amount: f64, envelope: f64) -> f64 {
    let d = clamp_finite(duck_amount, 0.0, 1.0);
    let e = clamp_finite(envelope, 0.0, 1.0);
    (1.0 - 0.85 * d * e).clamp(0.15, 1.0)
}

#[inline]
fn squeeze_params(squeeze_amount: f64, ratio: f64) -> (f64, f64) {
    let rel_t = 0.35 * (1.0 - 0.7 * squeeze_amount);
    let compressed_peak = rel_t + (1.0 - rel_t) / ratio;
    let target_makeup = if compressed_peak > 1e-12 {
        1.0 / compressed_peak
    } else {
        1.0
    };
    let makeup = (1.0 + squeeze_amount * (target_makeup - 1.0)).clamp(1.0, 2.5);
    (rel_t, makeup)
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

pub fn apply_nonlinear_chamber(
    anatomy: &SoundAnatomy,
    params: &NonlinearParams,
    extreme_physics: bool,
) -> SoundAnatomy {
    if params == &NonlinearParams::default() {
        return anatomy.clone();
    }

    let mut out = anatomy.clone();

    let squeeze_amt = clamp_finite(params.squeeze_amount, 0.0, 1.0);
    let max_ratio = if extreme_physics { 64.0 } else { 16.0 };
    let squeeze_ratio = clamp_finite(params.squeeze_ratio, 1.0, max_ratio);
    let fracture_s = clamp_finite(params.fracture_steps, 0.0, 1.0);
    let duck_amt = clamp_finite(params.transient_duck_tonal, 0.0, 1.0);
    let excite_amt = clamp_finite(params.tonal_excite_dust, 0.0, 1.0);

    // a) Per-bucket dynamic squeeze independently per partial, dust band, and transient event.
    if squeeze_amt > 0.0 && squeeze_ratio > 1.0 {
        let (rel_t, makeup) = squeeze_params(squeeze_amt, squeeze_ratio);

        for track in &mut out.tonal.tracks {
            let peak = track
                .points
                .iter()
                .map(|p| p.amp_smooth.abs())
                .fold(0.0_f64, f64::max);
            if peak > 1e-12 {
                let threshold = rel_t * peak;
                for p in &mut track.points {
                    p.amp_smooth =
                        bucket_squeeze(threshold, squeeze_ratio, makeup, p.amp_smooth).max(0.0);
                }
            }
        }

        for ch_bands in &mut out.dust.band_envelopes {
            for band in ch_bands {
                let peak = band.iter().map(|v| v.abs()).fold(0.0_f64, f64::max);
                if peak > 1e-12 {
                    let threshold = rel_t * peak;
                    for env in band {
                        *env = bucket_squeeze(threshold, squeeze_ratio, makeup, *env).max(0.0);
                    }
                }
            }
        }

        for ev in &mut out.transients.events {
            let peak = ev
                .local_waveform
                .iter()
                .map(|s| s.abs())
                .fold(0.0_f64, f64::max);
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

    // b) Stepped digital fracture on partial amp_smooth, erb_smooth, and dust band_envelopes.
    if fracture_s > 0.0 {
        let delta_a = 0.02 + 0.25 * fracture_s;
        let delta_e = 0.15 + 1.2 * fracture_s;

        for track in &mut out.tonal.tracks {
            let peak = track
                .points
                .iter()
                .map(|p| p.amp_smooth.abs())
                .fold(0.0_f64, f64::max);
            for p in &mut track.points {
                if peak > 1e-12 {
                    let old_amp = p.amp_smooth;
                    let new_amp = stepped_fracture(delta_a * peak, old_amp).max(0.0);
                    if old_amp > 1e-12 {
                        p.amp_drift *= (new_amp / old_amp).clamp(0.0, 1.0);
                    }
                    p.amp_smooth = new_amp;
                }
                p.erb_smooth = ((p.erb_smooth / delta_e).round() * delta_e).max(0.0);
            }
        }

        for ch_bands in &mut out.dust.band_envelopes {
            for band in ch_bands {
                let peak = band.iter().map(|v| v.abs()).fold(0.0_f64, f64::max);
                if peak > 1e-12 {
                    let step = delta_a * peak;
                    for env in band {
                        *env = stepped_fracture(step, *env).max(0.0);
                    }
                }
            }
        }
    }

    // c) Bounded cross-layer coupling.
    let hop = out.grid.hop_size.max(1);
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

    if duck_amt > 0.0 && !out.transients.events.is_empty() && num_frames > 0 {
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

            let sr = out.sample_rate.max(1) as f64;
            let hop_sec = hop as f64 / sr;
            let decay = (-hop_sec / 0.120).exp();
            let mut e_trans = vec![0.0_f64; num_frames];
            let mut env = 0.0_f64;
            for f in 0..num_frames {
                env = (env * decay).max(triggers[f]).clamp(0.0, 1.0);
                e_trans[f] = env;
            }

            for track in &mut out.tonal.tracks {
                for p in &mut track.points {
                    let e = e_trans.get(p.frame).copied().unwrap_or(0.0);
                    let gain = transient_duck_gain(duck_amt, e);
                    p.amp_smooth *= gain;
                    p.amp_drift *= gain;
                }
            }
        }
    }

    if excite_amt > 0.0 && !out.dust.band_envelopes.is_empty() {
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
    let warmth = LayerWarmthState {
        drive: clamp_finite(params.warmth_drive, 0.0, max_drive),
        asymmetry: clamp_finite(params.warmth_asymmetry, -1.0, 1.0),
    };
    out.tonal_warmth = warmth;
    out.transient_warmth = warmth;
    out.dust_warmth = warmth;

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{
        DustLayer, EarGrid, PartialPoint, PartialTrack, TonalLayer, TransientEvent, TransientLayer,
    };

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
}

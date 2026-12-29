//! Deterministic in-memory four-corner stereo demo fixtures for zero-file onboarding and regression testing.

use std::f64::consts::PI;

use crate::types::{AudioBuffer, SculptError};

/// Metadata describing a built-in deterministic demo audio corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DemoFixtureSpec {
    /// Virtual URI slug (e.g. `"demo:corner1_percussive"`).
    pub slug: &'static str,
    /// Filename-safe short slug (e.g. `"corner1_percussive"`).
    pub short_slug: &'static str,
    /// Human-readable UI/CLI display label.
    pub label: &'static str,
    /// Brief plain-English description of the fixture's sonic morphology.
    pub description: &'static str,
    /// Duration in seconds.
    pub duration_sec: f64,
    /// Sample rate in Hz.
    pub sample_rate: u32,
}

const DEMO_SPECS: [DemoFixtureSpec; 4] = [
    DemoFixtureSpec {
        slug: "demo:corner1_percussive",
        short_slug: "corner1_percussive",
        label: "Demo 1 · Boom-Bap Drum & Sub Loop",
        description: "120 BPM punchy kick, crisp snare wire burst, offbeat hi-hats, 55/110 Hz bass groove, and subtle vinyl dust.",
        duration_sec: 2.0,
        sample_rate: 44_100,
    },
    DemoFixtureSpec {
        slug: "demo:corner2_polyphonic",
        short_slug: "corner2_polyphonic",
        label: "Demo 2 · Warm Electric-Piano Chord Progression",
        description: "Lush stereo polyphonic 9th chord progression with natural 4.8 Hz vibrato drift, bell tines, and room air.",
        duration_sec: 2.0,
        sample_rate: 48_000,
    },
    DemoFixtureSpec {
        slug: "demo:corner3_microtexture",
        short_slug: "corner3_microtexture",
        label: "Demo 3 · Skittering Creature Granular Foley",
        description: "Fluttering resonant click bursts, chirping FM formants (vowel-like tone shapes), and textured crackling grit.",
        duration_sec: 2.0,
        sample_rate: 48_000,
    },
    DemoFixtureSpec {
        slug: "demo:corner4_subbass",
        short_slug: "corner4_subbass",
        label: "Demo 4 · Deep Sub-Bass & Harmonic Pulse",
        description: "Clean 42-55 Hz sub-bass pulse paired with upper harmonic shimmer and minimal dust.",
        duration_sec: 2.0,
        sample_rate: 48_000,
    },
];

/// Returns all 4 built-in deterministic demo corner specifications.
pub fn demo_corners() -> Vec<DemoFixtureSpec> {
    DEMO_SPECS.to_vec()
}

/// Returns `true` when `path` uses the virtual `demo:` URI prefix.
pub fn is_demo_uri(path: &str) -> bool {
    let trimmed = path.trim();
    trimmed.len() >= 5 && trimmed[..5].eq_ignore_ascii_case("demo:")
}

/// Resolves canonical `demo:*` URIs and aliases to one of the 4 canonical `demo:corner*` slugs.
pub fn resolve_demo_slug(spec: &str) -> Option<&'static str> {
    let norm = spec.trim().to_ascii_lowercase().replace('-', "_");
    let stripped = norm.strip_prefix("demo:").unwrap_or(&norm);
    match stripped {
        "corner1_percussive" | "corner1" | "percussive" => Some("demo:corner1_percussive"),
        "corner2_polyphonic" | "corner2" | "polyphonic" => Some("demo:corner2_polyphonic"),
        "corner3_microtexture" | "corner3" | "microtexture" => Some("demo:corner3_microtexture"),
        "corner4_subbass" | "corner4" | "subbass" => Some("demo:corner4_subbass"),
        _ => None,
    }
}

/// Synthesizes one of the 4 built-in deterministic stereo demo corners in memory.
pub fn load_demo_corner(spec: &str) -> Result<AudioBuffer, SculptError> {
    let canonical = resolve_demo_slug(spec).ok_or_else(|| {
        SculptError::InvalidParameter(format!(
            "Unknown demo fixture '{spec}' (expected demo:corner1_percussive..demo:corner4_subbass)"
        ))
    })?;
    let mut buf = match canonical {
        "demo:corner1_percussive" => synth_corner1_percussive(),
        "demo:corner2_polyphonic" => synth_corner2_polyphonic(),
        "demo:corner3_microtexture" => synth_corner3_microtexture(),
        "demo:corner4_subbass" => synth_corner4_subbass(),
        _ => unreachable!(),
    };
    normalize_peak(&mut buf, 0.85);
    Ok(buf)
}

#[inline]
fn splitmix64(state: &mut u64) -> f64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let u = ((z >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
    2.0 * u - 1.0
}

fn normalize_peak(buf: &mut AudioBuffer, target_peak: f64) {
    let max_abs = buf
        .channels
        .iter()
        .flat_map(|ch| ch.iter())
        .map(|s| s.abs())
        .fold(0.0_f64, f64::max);
    if max_abs > 1e-12 {
        let scale = (target_peak / max_abs).min(1.0);
        if !(0.4..=0.94).contains(&max_abs) {
            let g = target_peak / max_abs;
            for ch in &mut buf.channels {
                for s in ch {
                    *s *= g;
                }
            }
        } else if scale < 1.0 {
            for ch in &mut buf.channels {
                for s in ch {
                    *s *= scale;
                }
            }
        }
    }
}

fn synth_corner1_percussive() -> AudioBuffer {
    let sr = 44_100u32;
    let sr_f = sr as f64;
    let len = (2.0 * sr_f) as usize;
    let mut left = vec![0.0_f64; len];
    let mut right = vec![0.0_f64; len];
    let mut rng_l = 0xC04E_1001_u64;
    let mut rng_r = 0xC04E_1002_u64;

    // 55/110 Hz warm bass groove across 2.0s (4 beats at 120 BPM)
    let bass_notes: [(f64, f64, f64); 4] = [
        (0.0, 0.5, 55.0),
        (0.5, 1.0, 55.0),
        (1.0, 1.5, 65.406),
        (1.5, 2.0, 73.416),
    ];
    for &(t0, t1, f0) in &bass_notes {
        let i0 = (t0 * sr_f) as usize;
        let i1 = ((t1 * sr_f) as usize).min(len);
        let dur_samples = i1.saturating_sub(i0);
        let att_mul = (-1.0 / (0.008 * sr_f)).exp();
        let dec_mul = (-1.0 / (0.35 * sr_f)).exp();
        let rel_samples = (0.015 * sr_f).round() as usize;
        let mut att_inv = 1.0_f64;
        let mut dec = 1.0_f64;
        let dphi = 2.0 * PI * f0 / sr_f;
        let mut phase = 0.0_f64;
        for (k, i) in (i0..i1).enumerate() {
            let rel = if dur_samples > rel_samples && k > dur_samples - rel_samples {
                (dur_samples - k) as f64 / rel_samples as f64
            } else {
                1.0
            };
            let env = (1.0 - att_inv) * dec * rel;
            let (s1, c1) = phase.sin_cos();
            let s2 = 2.0 * s1 * c1;
            let s3 = s1 * (3.0 - 4.0 * s1 * s1);
            let s = 0.36 * env * (s1 + 0.38 * s2 + 0.14 * s3);
            left[i] += s;
            right[i] += s;
            att_inv *= att_mul;
            dec *= dec_mul;
            phase += dphi;
        }
    }

    // Punchy kicks at 0.0, 0.375, 1.0, 1.375
    for &onset in &[0.0_f64, 0.375, 1.0, 1.375] {
        let i0 = (onset * sr_f) as usize;
        let k_len = (0.28 * sr_f) as usize;
        let mut phase = 0.0_f64;
        for k in 0..k_len {
            let idx = i0 + k;
            if idx >= len {
                break;
            }
            let t = k as f64 / sr_f;
            let f = 48.0 + 135.0 * (-t / 0.022).exp();
            phase += 2.0 * PI * f / sr_f;
            let body = 0.72 * phase.sin() * (-t / 0.09).exp();
            let click = if k < 64 {
                0.35 * (1.0 - k as f64 / 64.0) * (2.0 * PI * 1800.0 * t).cos()
            } else {
                0.0
            };
            let s = body + click;
            left[idx] += s;
            right[idx] += s;
        }
    }

    // Crisp snare snaps + wire burst at 0.5 and 1.5
    for &onset in &[0.5_f64, 1.5] {
        let i0 = (onset * sr_f) as usize;
        let s_len = (0.22 * sr_f) as usize;
        let mut lp_l = 0.0_f64;
        let mut lp_r = 0.0_f64;
        for k in 0..s_len {
            let idx = i0 + k;
            if idx >= len {
                break;
            }
            let t = k as f64 / sr_f;
            let snap = 0.48
                * (2.0 * PI * (185.0 + 90.0 * (-t / 0.015).exp()) * t).sin()
                * (-t / 0.045).exp();
            let n_l = splitmix64(&mut rng_l);
            let n_r = splitmix64(&mut rng_r);
            // High-pass wire character via 1-pole difference
            let wire_l = (n_l - 0.55 * lp_l) * 0.34 * (-t / 0.075).exp();
            let wire_r = (n_r - 0.55 * lp_r) * 0.34 * (-t / 0.075).exp();
            lp_l = n_l;
            lp_r = n_r;
            left[idx] += snap + wire_l;
            right[idx] += snap + wire_r;
        }
    }

    // Offbeat hi-hat ticks every 0.25s (slightly panned)
    for step in 0..8 {
        let onset = step as f64 * 0.25;
        let i0 = (onset * sr_f) as usize;
        let h_len = (0.055 * sr_f) as usize;
        let pan_l = if step % 2 == 0 { 0.72 } else { 0.55 };
        let pan_r = if step % 2 == 0 { 0.55 } else { 0.72 };
        let accent = if step % 2 == 1 { 0.26 } else { 0.14 };
        let mut prev_l = 0.0;
        let mut prev_r = 0.0;
        for k in 0..h_len {
            let idx = i0 + k;
            if idx >= len {
                break;
            }
            let t = k as f64 / sr_f;
            let nl = splitmix64(&mut rng_l);
            let nr = splitmix64(&mut rng_r);
            let hp_l = nl - prev_l;
            let hp_r = nr - prev_r;
            prev_l = nl;
            prev_r = nr;
            let env = accent * (-t / 0.016).exp();
            left[idx] += pan_l * env * hp_l;
            right[idx] += pan_r * env * hp_r;
        }
    }

    // Subtle vinyl dust floor
    for (l, r) in left.iter_mut().zip(right.iter_mut()) {
        *l += 0.008 * splitmix64(&mut rng_l);
        *r += 0.008 * splitmix64(&mut rng_r);
    }

    AudioBuffer::stereo(sr, left, right)
}

fn synth_corner2_polyphonic() -> AudioBuffer {
    let sr = 48_000u32;
    let sr_f = sr as f64;
    let len = (2.0 * sr_f) as usize;
    let mut left = vec![0.0_f64; len];
    let mut right = vec![0.0_f64; len];
    let mut rng_l = 0xC04E_2001_u64;
    let mut rng_r = 0xC04E_2002_u64;

    // Two warm 9th chord voicings: Fmaj9 (0.0..1.0s) and G9sus/Em9 (1.0..2.0s)
    type ChordSpec = (f64, f64, [(f64, f64); 5]);
    let chords: [ChordSpec; 2] = [
        (
            0.0,
            1.0,
            [
                (174.614, 0.0),
                (220.000, -0.35),
                (261.626, 0.30),
                (329.628, -0.55),
                (391.995, 0.55),
            ],
        ),
        (
            1.0,
            2.0,
            [
                (164.814, 0.0),
                (246.942, 0.35),
                (293.665, -0.30),
                (369.994, 0.55),
                (440.000, -0.55),
            ],
        ),
    ];

    for (c_idx, &(t0, t1, voices)) in chords.iter().enumerate() {
        let i0 = (t0 * sr_f) as usize;
        let i1 = ((t1 * sr_f) as usize).min(len);
        let dur_samples = i1.saturating_sub(i0);
        let rel_samples = (0.05 * sr_f).round() as usize;
        let att_mul = (-1.0 / (0.012 * sr_f)).exp();
        let body_mul = (-1.0 / (0.95 * sr_f)).exp();
        let tine_mul = (-1.0 / (0.085 * sr_f)).exp();
        let dvib = 2.0 * PI * 4.8 / sr_f;
        for (v_idx, &(freq, pan)) in voices.iter().enumerate() {
            let gain_l = ((1.0 - pan) * 0.5).sqrt();
            let gain_r = ((1.0 + pan) * 0.5).sqrt();
            let mut phase_f = (v_idx as f64) * 0.41 + (c_idx as f64) * 0.17;
            let mut phase_tine = 0.0_f64;
            let mut phase_vib = v_idx as f64 * 0.7;
            let mut att_inv = 1.0_f64;
            let mut body_dec = 1.0_f64;
            let mut tine_dec = 1.0_f64;
            let dphi_base = 2.0 * PI * freq / sr_f;
            let dphi_tine = 4.0 * dphi_base;
            for (k, i) in (i0..i1).enumerate() {
                let release = if dur_samples > rel_samples && k > dur_samples - rel_samples {
                    (dur_samples - k) as f64 / rel_samples as f64
                } else {
                    1.0
                };
                let body_env = (1.0 - att_inv) * release * body_dec;
                let vib = 1.0 + 0.0032 * phase_vib.sin();
                phase_f += dphi_base * vib;
                phase_tine += dphi_tine;
                phase_vib += dvib;

                let (s1, c1) = phase_f.sin_cos();
                let s2 = 2.0 * s1 * c1;
                let s3 = s1 * (3.0 - 4.0 * s1 * s1);
                let tone = s1 + 0.24 * s2 + 0.08 * s3 + 0.18 * tine_dec * phase_tine.sin();
                let s = 0.18 * body_env * tone;
                left[i] += gain_l * s;
                right[i] += gain_r * s;
                att_inv *= att_mul;
                body_dec *= body_mul;
                tine_dec *= tine_mul;
            }
        }
    }

    // Gentle stereo room air
    let mut prev_l = 0.0;
    let mut prev_r = 0.0;
    for (l, r) in left.iter_mut().zip(right.iter_mut()) {
        let nl = splitmix64(&mut rng_l);
        let nr = splitmix64(&mut rng_r);
        let air_l = 0.65 * prev_l + 0.35 * nl;
        let air_r = 0.65 * prev_r + 0.35 * nr;
        prev_l = air_l;
        prev_r = air_r;
        *l += 0.009 * air_l;
        *r += 0.009 * air_r;
    }

    AudioBuffer::stereo(sr, left, right)
}

fn synth_corner3_microtexture() -> AudioBuffer {
    let sr = 48_000u32;
    let sr_f = sr as f64;
    let len = (2.0 * sr_f) as usize;
    let mut left = vec![0.0_f64; len];
    let mut right = vec![0.0_f64; len];
    let mut rng = 0xC04E_3001_u64;

    // Textured stochastic grit bed with undulating bandpass-like envelope
    let mut lp_l = 0.0_f64;
    let mut lp_r = 0.0_f64;
    for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
        let t = i as f64 / sr_f;
        let flutter = 0.35 + 0.65 * (0.5 + 0.5 * (2.0 * PI * (3.5 + 2.5 * t) * t).sin());
        let nl = splitmix64(&mut rng);
        let nr = splitmix64(&mut rng);
        lp_l = 0.55 * lp_l + 0.45 * nl;
        lp_r = 0.55 * lp_r + 0.45 * nr;
        *l += 0.09 * flutter * (nl - lp_l * 0.6);
        *r += 0.09 * flutter * (nr - lp_r * 0.6);
    }

    // Skittering chirping FM formants + resonant micro-click bursts
    let mut onset_t = 0.04_f64;
    let mut idx_event = 0usize;
    while onset_t < 1.92 {
        let i0 = (onset_t * sr_f) as usize;
        let dur = 0.025 + 0.04 * (splitmix64(&mut rng) * 0.5 + 0.5);
        let e_len = (dur * sr_f) as usize;
        let base_hz = 650.0 + 2200.0 * (splitmix64(&mut rng) * 0.5 + 0.5);
        let sweep_hz = 400.0 * splitmix64(&mut rng);
        let mod_hz = 75.0 + 180.0 * (splitmix64(&mut rng) * 0.5 + 0.5);
        let pan = if idx_event % 2 == 0 {
            -0.65 * (splitmix64(&mut rng).abs())
        } else {
            0.65 * (splitmix64(&mut rng).abs())
        };
        let gain_l = ((1.0 - pan) * 0.5).sqrt();
        let gain_r = ((1.0 + pan) * 0.5).sqrt();
        let mut phase = 0.0_f64;
        for k in 0..e_len {
            let idx = i0 + k;
            if idx >= len {
                break;
            }
            let t = k as f64 / sr_f;
            let u = t / dur;
            let env = (PI * u).sin().powi(2) * 0.42;
            let inst_hz = (base_hz + sweep_hz * u + 280.0 * (2.0 * PI * mod_hz * t).sin())
                .clamp(200.0, 9000.0);
            phase += 2.0 * PI * inst_hz / sr_f;
            let click = if k < 24 {
                0.35 * (1.0 - k as f64 / 24.0) * (2.0 * PI * 3200.0 * t).cos()
            } else {
                0.0
            };
            let s = env * phase.sin() + click;
            left[idx] += gain_l * s;
            right[idx] += gain_r * s;
        }
        onset_t += 0.048 + 0.065 * (splitmix64(&mut rng) * 0.5 + 0.5);
        idx_event += 1;
    }

    AudioBuffer::stereo(sr, left, right)
}

fn synth_corner4_subbass() -> AudioBuffer {
    let sr = 48_000u32;
    let sr_f = sr as f64;
    let len = (2.0 * sr_f) as usize;
    let mut left = vec![0.0_f64; len];
    let mut right = vec![0.0_f64; len];
    let mut rng_l = 0xC04E_4001_u64;
    let mut rng_r = 0xC04E_4002_u64;

    // Deep sub-bass pulse (42 -> 49 -> 55 -> 44 Hz) with subtle upper harmonic shimmer
    let steps: [(f64, f64, f64); 4] = [
        (0.0, 0.5, 42.0),
        (0.5, 1.0, 49.0),
        (1.0, 1.5, 55.0),
        (1.5, 2.0, 44.0),
    ];
    let mut phase_sub = 0.0_f64;
    let mut phase_shimmer_l = 0.0_f64;
    let mut phase_shimmer_r = 0.19_f64;

    let att_mul = (-1.0 / (0.014 * sr_f)).exp();
    let dec_mul = (-1.0 / (0.28 * sr_f)).exp();
    let rel_samples = (0.025 * sr_f).round() as usize;

    for &(t0, t1, f0) in &steps {
        let i0 = (t0 * sr_f) as usize;
        let i1 = ((t1 * sr_f) as usize).min(len);
        let dur_samples = i1.saturating_sub(i0);
        let mut att_inv = 1.0_f64;
        let mut dec = 1.0_f64;
        let dphi_sub = 2.0 * PI * f0 / sr_f;
        let dphi_shim_l = 2.0 * PI * (f0 * 4.0 * 0.998) / sr_f;
        let dphi_shim_r = 2.0 * PI * (f0 * 4.0 * 1.002) / sr_f;
        for (k, i) in (i0..i1).enumerate() {
            let release = if dur_samples > rel_samples && k > dur_samples - rel_samples {
                (dur_samples - k) as f64 / rel_samples as f64
            } else {
                1.0
            };
            let pulse = (1.0 - att_inv) * release * (0.45 + 0.55 * dec);
            phase_sub += dphi_sub;
            phase_shimmer_l += dphi_shim_l;
            phase_shimmer_r += dphi_shim_r;

            let (ss, cs) = phase_sub.sin_cos();
            let (sl, cl) = phase_shimmer_l.sin_cos();
            let (sr_sin, cr_cos) = phase_shimmer_r.sin_cos();
            let sub = 0.72 * ss + 0.16 * (2.0 * ss * cs);
            let shim_l = 0.09 * sl + 0.04 * (2.0 * sl * cl);
            let shim_r = 0.09 * sr_sin + 0.04 * (2.0 * sr_sin * cr_cos);
            let dust_l = 0.004 * splitmix64(&mut rng_l);
            let dust_r = 0.004 * splitmix64(&mut rng_r);

            left[i] = pulse * (sub + shim_l) + dust_l;
            right[i] = pulse * (sub + shim_r) + dust_r;
            att_inv *= att_mul;
            dec *= dec_mul;
        }
    }

    AudioBuffer::stereo(sr, left, right)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn four_demo_corners_are_fast_stereo_bounded_and_distinct() {
        let specs = demo_corners();
        assert_eq!(specs.len(), 4);

        let start = Instant::now();
        let mut peaks = Vec::new();
        for spec in &specs {
            assert!(is_demo_uri(spec.slug));
            assert_eq!(resolve_demo_slug(spec.slug), Some(spec.slug));
            assert_eq!(resolve_demo_slug(spec.short_slug), Some(spec.slug));

            let buf = load_demo_corner(spec.slug).expect("demo corner should load");
            assert_eq!(buf.sample_rate, spec.sample_rate);
            assert_eq!(buf.channels.len(), 2);
            assert!((buf.duration_sec() - spec.duration_sec).abs() < 1e-3);
            for ch in &buf.channels {
                assert!(ch.iter().all(|s| s.is_finite() && s.abs() <= 0.95));
            }
            let peak = buf
                .channels
                .iter()
                .flat_map(|c| c.iter())
                .map(|s| s.abs())
                .fold(0.0_f64, f64::max);
            assert!(peak > 0.25, "demo {} too quiet: peak={peak}", spec.slug);
            peaks.push(peak);
        }
        let elapsed = start.elapsed();
        // Uncontended release generation is < 20 ms; allow 1500 ms headroom for 50+ thread parallel CPU contention.
        assert!(
            elapsed.as_millis() < 1500,
            "generating 4 demo corners took {:?} (expected <1500 ms even under parallel test contention)",
            elapsed
        );

        assert_eq!(
            resolve_demo_slug("demo:corner1"),
            Some("demo:corner1_percussive")
        );
        assert_eq!(
            resolve_demo_slug("demo:polyphonic"),
            Some("demo:corner2_polyphonic")
        );
        assert!(load_demo_corner("demo:nonexistent").is_err());
    }
}

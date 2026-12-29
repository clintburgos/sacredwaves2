//! Synthetic and real-audio integration tests exercising all presets, cross-rate chimeras, extreme physics, and WAV roundtrips.

use std::f64::consts::PI;
use std::path::PathBuf;

use sacredwaves_core::audio_io::{
    encode_wav_bytes, load_audio, load_audio_bytes, trim_audio_seconds,
};
use sacredwaves_core::presets::{builtin_presets, find_preset};
use sacredwaves_core::{
    AlignmentMode, AnatomyOperator, AudioBuffer, ChimeraComposer, ChimeraParams,
    CoherentSynthesizer, DefaultChimeraComposer, DefaultMacroExtractor,
    DefaultMorphologyDecomposer, ExportBitDepth, MacroControls, MacroExtractor,
    MorphologyDecomposer, NonlinearParams, PhaseCoherentSynthesizer, PsychoParams, SculptParams,
    SoundAnatomy, UnifiedAnatomyOperator,
};

const DEMO_CORNERS: &[(&str, &str)] = &[
    ("corner1_percussive", "demo:corner1_percussive"),
    ("corner2_polyphonic", "demo:corner2_polyphonic"),
    ("corner3_microtexture", "demo:corner3_microtexture"),
    ("corner4_subbass", "demo:corner4_subbass"),
];

fn resolve_corner_source(slug: &str, demo_uri: &str) -> PathBuf {
    if let Ok(dir_str) = std::env::var("SACREDWAVES_FIXTURES_DIR") {
        let trimmed = dir_str.trim();
        if !trimmed.is_empty() {
            let dir = PathBuf::from(trimmed);
            let short = slug.split('_').next().unwrap_or(slug);
            for stem in [slug, short] {
                for ext in ["wav", "flac", "m4a", "aiff", "aif", "mp3", "ogg"] {
                    let candidate = dir.join(format!("{stem}.{ext}"));
                    if candidate.exists() {
                        return candidate;
                    }
                }
            }
        }
    }
    PathBuf::from(demo_uri)
}

fn spec_presets() -> Vec<(&'static str, SculptParams)> {
    let p1 = SculptParams::default();

    let p2 = SculptParams {
        macros: MacroControls {
            dispersion_stretch: 2.15,
            time_stretch: 1.45,
            tone_body_tilt: 0.25,
            micro_drift_scale: 1.3,
            ..MacroControls::default()
        },
        ..SculptParams::default()
    };

    let p3 = SculptParams {
        nonlinear: NonlinearParams {
            squeeze_amount: 0.75,
            squeeze_ratio: 6.0,
            warmth_drive: 2.2,
            warmth_asymmetry: 0.65,
            transient_duck_tonal: 0.45,
            tonal_excite_dust: 0.35,
            ..NonlinearParams::default()
        },
        ..SculptParams::default()
    };

    let p4 = SculptParams {
        macros: MacroControls {
            dust_mix: 1.25,
            ..MacroControls::default()
        },
        nonlinear: NonlinearParams {
            fracture_steps: 0.65,
            warmth_drive: 0.8,
            ..NonlinearParams::default()
        },
        ..SculptParams::default()
    };

    let p5 = SculptParams {
        macros: MacroControls {
            tonal_mix: 1.0,
            hit_punch: 0.0,
            dust_mix: 0.0,
            ..MacroControls::default()
        },
        ..SculptParams::default()
    };

    let p6 = SculptParams {
        macros: MacroControls {
            tonal_mix: 0.0,
            hit_punch: 0.0,
            dust_mix: 1.0,
            ..MacroControls::default()
        },
        ..SculptParams::default()
    };

    let p6b = SculptParams {
        macros: MacroControls {
            tonal_mix: 0.0,
            hit_punch: 1.0,
            dust_mix: 0.0,
            ..MacroControls::default()
        },
        ..SculptParams::default()
    };

    let p7 = SculptParams {
        macros: MacroControls {
            blend_clash: 0.75,
            sub_lock: 1.0,
            ..MacroControls::default()
        },
        psycho: PsychoParams {
            dissonance_gravity: 0.75,
            roughness_boost: 0.6,
            sub_clean_strength: 1.0,
            missing_fundamental: 0.55,
            ..PsychoParams::default()
        },
        ..SculptParams::default()
    };

    vec![
        ("01_unedited_rebuild", p1),
        ("02_inharmonic_glass_bell", p2),
        ("03_per_layer_squeeze_warmth", p3),
        ("04_digital_fracture", p4),
        ("05_body_only", p5),
        ("06_dust_only", p6),
        ("07_psycho_dissonance_sublock", p7),
        ("06b_hits_only", p6b),
    ]
}

fn extreme_glass_fracture_params() -> SculptParams {
    SculptParams {
        extreme_physics: true,
        macros: MacroControls {
            dispersion_stretch: 4.5,
            time_stretch: 2.5,
            ..MacroControls::default()
        },
        nonlinear: NonlinearParams {
            warmth_drive: 6.0,
            fracture_steps: 0.85,
            ..NonlinearParams::default()
        },
        ..SculptParams::default()
    }
}

fn slice_audio(buf: &AudioBuffer, max_seconds: f64) -> AudioBuffer {
    let max_samples = (buf.sample_rate as f64 * max_seconds).round() as usize;
    let channels = buf
        .channels
        .iter()
        .map(|ch| ch[..ch.len().min(max_samples)].to_vec())
        .collect();
    AudioBuffer {
        sample_rate: buf.sample_rate,
        channels,
    }
}

fn buffer_rms(buf: &AudioBuffer) -> f64 {
    let mut sum_sq = 0.0;
    let mut count = 0usize;
    for ch in &buf.channels {
        for &s in ch {
            assert!(
                s.is_finite(),
                "non-finite sample encountered in audio buffer"
            );
            sum_sq += s * s;
            count += 1;
        }
    }
    if count == 0 {
        0.0
    } else {
        (sum_sq / count as f64).sqrt()
    }
}

fn normalized_l2_distance(a: &AudioBuffer, b: &AudioBuffer) -> f64 {
    let ch_count = a.channels.len().min(b.channels.len());
    let mut diff_sq = 0.0;
    let mut ref_sq = 0.0;
    for (ca, cb) in a.channels.iter().zip(&b.channels).take(ch_count) {
        for (&sa, &sb) in ca.iter().zip(cb) {
            let d = sa - sb;
            diff_sq += d * d;
            ref_sq += sa * sa + sb * sb;
        }
    }
    if ref_sq <= 1e-12 {
        0.0
    } else {
        (diff_sq / ref_sq).sqrt()
    }
}

fn verify_wav_roundtrip(buf: &AudioBuffer) {
    for &depth in &[ExportBitDepth::Pcm24, ExportBitDepth::Float32] {
        let bytes = encode_wav_bytes(buf, depth).expect("encode_wav_bytes");
        assert!(bytes.len() > 44, "WAV output too small");
        let decoded = load_audio_bytes(&bytes, Some("wav")).expect("load_audio_bytes");
        assert_eq!(decoded.sample_rate, buf.sample_rate);
        assert_eq!(decoded.channels.len(), buf.channels.len());
        assert_eq!(decoded.channels[0].len(), buf.channels[0].len());

        let dec_rms = buffer_rms(&decoded);
        assert!(dec_rms > 1e-5, "decoded WAV round-trip unexpectedly silent");
        let max_err = buf
            .channels
            .iter()
            .zip(&decoded.channels)
            .flat_map(|(a, b)| {
                a.iter()
                    .zip(b)
                    .map(|(&x, &y)| (x.clamp(-1.0, 1.0) - y).abs())
            })
            .fold(0.0_f64, f64::max);
        let tol = match depth {
            ExportBitDepth::Pcm24 => 2e-6,
            ExportBitDepth::Float32 => 1e-5,
            ExportBitDepth::Pcm16 => 1e-4,
        };
        assert!(
            max_err < tol,
            "WAV round-trip error {max_err} >= {tol} for {depth:?}"
        );
    }

    // Verify Pcm24 safely clamps >1.0 extreme_physics samples without integer wrap.
    let overdriven = AudioBuffer {
        sample_rate: 48_000,
        channels: vec![vec![1.75, -1.75, 0.5, -0.5]],
    };
    let pcm24_bytes =
        encode_wav_bytes(&overdriven, ExportBitDepth::Pcm24).expect("encode clamped pcm24");
    let decoded_over = load_audio_bytes(&pcm24_bytes, Some("wav")).expect("decode clamped pcm24");
    assert!(decoded_over.channels[0][0] > 0.99 && decoded_over.channels[0][0] <= 1.0 + 1e-6);
    assert!(decoded_over.channels[0][1] < -0.99 && decoded_over.channels[0][1] >= -1.0 - 1e-6);
}

fn verify_corner_presets_and_layers(
    name: &str,
    anatomy: &SoundAnatomy,
    operator: &UnifiedAnatomyOperator,
    synth: &PhaseCoherentSynthesizer,
) -> Vec<(String, AudioBuffer)> {
    let profile = DefaultMacroExtractor::new().extract_summary(anatomy);
    assert!(profile.mean_erb_centroid.is_finite());
    assert!(profile.tonal_energy_ratio.is_finite());
    assert!(profile.dust_energy_ratio.is_finite());

    let mut rendered = Vec::new();
    for (slug, params) in spec_presets() {
        let sculpted = operator.apply(anatomy, &params);
        let out = synth.synthesize(&sculpted, params.macros.time_stretch);
        let out_rms = buffer_rms(&out);
        let expects_silence = slug == "06b_hits_only" && anatomy.transients.events.is_empty();
        if !expects_silence {
            assert!(
                out_rms > 1e-5,
                "[{name}] preset {slug} produced silent output (rms={out_rms})"
            );
        }
        rendered.push((slug.to_string(), out));
    }

    // Verify Body-Only (idx 4) vs Dust-Only (idx 5) differ significantly.
    let body_only = &rendered[4].1;
    let dust_only = &rendered[5].1;
    let layer_diff = normalized_l2_distance(body_only, dust_only);
    assert!(
        layer_diff > 0.05,
        "[{name}] body_only and dust_only collapsed together (diff={layer_diff:.4})"
    );

    // Verify every pair of distinct presets produces differentiated audio.
    for (i, ri) in rendered.iter().enumerate() {
        for rj in &rendered[i + 1..] {
            let diff = normalized_l2_distance(&ri.1, &rj.1);
            assert!(
                diff > 1e-3,
                "[{name}] presets {} and {} are insufficiently differentiated (diff={diff:.6})",
                ri.0,
                rj.0
            );
        }
    }

    verify_wav_roundtrip(&rendered[0].1);
    rendered
}

fn make_synthetic_corners() -> Vec<(&'static str, AudioBuffer)> {
    let make = |sr: u32, dur: f64, mode: usize| -> AudioBuffer {
        let n = (sr as f64 * dur) as usize;
        let mut l = Vec::with_capacity(n);
        let mut r = Vec::with_capacity(n);
        let mut seed: u64 = 0x1234_5678_9ABC_DEF0 ^ (mode as u64);
        for i in 0..n {
            let t = i as f64 / sr as f64;
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let noise = ((seed >> 33) as f64 / u32::MAX as f64) * 2.0 - 1.0;
            let (sl, sr_v) = match mode {
                0 => {
                    // Corner 1: 44.1 kHz percussive loop + bass pulse
                    let phase_in_beat = (t * 4.0).fract();
                    let hit = if phase_in_beat < 0.015 {
                        (1.0 - phase_in_beat / 0.015) * 0.75 * (2.0 * PI * 140.0 * t).sin()
                    } else {
                        0.0
                    };
                    let tone = 0.22 * (2.0 * PI * 110.0 * t).sin();
                    (hit + tone + 0.05 * noise, hit * 0.9 + tone + 0.04 * noise)
                }
                1 => {
                    // Corner 2: 48 kHz polyphonic chord
                    let chord = 0.20 * (2.0 * PI * 261.63 * t).sin()
                        + 0.16 * (2.0 * PI * 329.63 * t).sin()
                        + 0.14 * (2.0 * PI * 392.00 * t).sin();
                    (chord + 0.03 * noise, chord * 0.95 - 0.03 * noise)
                }
                2 => {
                    // Corner 3: 48 kHz skittering microtexture (chirping FM + grit)
                    let f = 900.0 + 350.0 * (2.0 * PI * 7.5 * t).sin();
                    let env = 0.5 + 0.5 * (2.0 * PI * 11.0 * t).sin();
                    let tex = 0.22 * env * (2.0 * PI * f * t).sin() + 0.12 * noise;
                    (tex, 0.9 * tex)
                }
                _ => {
                    // Corner 4: 48 kHz sub-bass + upper harmonic shimmer
                    let sub = 0.45 * (2.0 * PI * 55.0 * t).sin()
                        + 0.12 * (2.0 * PI * 110.0 * t).sin()
                        + 0.05 * noise;
                    (sub, sub * 0.98)
                }
            };
            l.push(sl.clamp(-0.98, 0.98));
            r.push(sr_v.clamp(-0.98, 0.98));
        }
        AudioBuffer {
            sample_rate: sr,
            channels: vec![l, r],
        }
    };

    vec![
        ("synth_corner1_percussive", make(44_100, 1.5, 0)),
        ("synth_corner2_polyphonic", make(48_000, 1.5, 1)),
        ("synth_corner3_microtexture", make(48_000, 1.5, 2)),
        ("synth_corner4_subbass", make(48_000, 1.5, 3)),
    ]
}

fn verify_chimeras_and_extreme(
    anatomies: &[(&str, SoundAnatomy)],
    operator: &UnifiedAnatomyOperator,
    composer: &DefaultChimeraComposer,
    synth: &PhaseCoherentSynthesizer,
) {
    // 1. 48 kHz Host (corner2) + 44.1 kHz Donor (corner1), LoopDonor
    let g1 = ChimeraParams {
        alignment: AlignmentMode::LoopDonor,
        transients_from_donor: 0.85,
        dust_from_donor: 0.75,
        body_from_donor: 0.25,
        ..ChimeraParams::default()
    };

    let chimera1 = composer
        .compose(&anatomies[1].1, &anatomies[0].1, &g1)
        .expect("compose 48kHz host + 44.1kHz donor");
    let out1 = synth.synthesize(&chimera1, 1.0);
    assert_eq!(out1.sample_rate, anatomies[1].1.sample_rate);
    assert_eq!(out1.channels.len(), anatomies[1].1.num_channels);
    assert_eq!(out1.channels[0].len(), anatomies[1].1.total_samples);
    assert!(buffer_rms(&out1) > 1e-5, "chimera1 silent");

    let host_plain = synth.synthesize(&anatomies[1].1, 1.0);
    assert!(
        normalized_l2_distance(&host_plain, &out1) > 1e-3,
        "chimera1 indistinguishable from plain host"
    );
    verify_wav_roundtrip(&out1);

    // 2. StretchDonorToHost + drift_from_donor + dust_from_donor (corner4 + corner3)
    let g2 = ChimeraParams {
        alignment: AlignmentMode::StretchDonorToHost,
        drift_from_donor: 0.90,
        dust_from_donor: 0.60,
        ..ChimeraParams::default()
    };

    let chimera2 = composer
        .compose(&anatomies[3].1, &anatomies[2].1, &g2)
        .expect("compose StretchDonorToHost");
    let out2 = synth.synthesize(&chimera2, 1.0);
    assert_eq!(out2.sample_rate, anatomies[3].1.sample_rate);
    assert_eq!(out2.channels[0].len(), anatomies[3].1.total_samples);
    assert!(buffer_rms(&out2) > 1e-5, "chimera2 silent");

    // 3. TrimOrPadToHost cross-rate sanity check
    let g3 = ChimeraParams {
        alignment: AlignmentMode::TrimOrPadToHost,
        body_from_donor: 0.5,
        ..ChimeraParams::default()
    };
    let chimera3 = composer
        .compose(&anatomies[0].1, &anatomies[1].1, &g3)
        .expect("compose TrimOrPadToHost 44.1kHz + 48kHz");
    let out3 = synth.synthesize(&chimera3, 1.0);
    assert_eq!(out3.sample_rate, anatomies[0].1.sample_rate);
    assert!(buffer_rms(&out3) > 1e-5, "chimera3 silent");

    // 4. Extreme Physics render on corner1
    let ext_p = extreme_glass_fracture_params();
    let ext_anat = operator.apply(&anatomies[0].1, &ext_p);
    let ext_out = synth.synthesize(&ext_anat, ext_p.macros.time_stretch);
    assert!(buffer_rms(&ext_out) > 1e-5, "extreme physics output silent");
    verify_wav_roundtrip(&ext_out);
}

#[test]
fn torture_suite_synthetic_pipeline_and_presets() {
    let presets = builtin_presets();
    assert!(
        presets.len() >= 7,
        "expected >= 7 builtin presets, got {}",
        presets.len()
    );

    let decomposer = DefaultMorphologyDecomposer::new();
    let operator = UnifiedAnatomyOperator::new();
    let composer = DefaultChimeraComposer::new();
    let synth = PhaseCoherentSynthesizer::new();

    let corners = make_synthetic_corners();
    let mut anatomies = Vec::with_capacity(corners.len());
    for (name, buf) in &corners {
        let anat = decomposer
            .decompose(buf)
            .expect("decompose synthetic corner");
        verify_corner_presets_and_layers(name, &anat, &operator, &synth);
        anatomies.push((*name, anat));
    }

    verify_chimeras_and_extreme(&anatomies, &operator, &composer, &synth);
}

#[test]
fn torture_suite_four_corner_fixtures_fast_slice() {
    let resolved: Vec<(&str, PathBuf)> = DEMO_CORNERS
        .iter()
        .map(|(slug, uri)| (*slug, resolve_corner_source(slug, uri)))
        .collect();

    let decomposer = DefaultMorphologyDecomposer::new();
    let operator = UnifiedAnatomyOperator::new();
    let composer = DefaultChimeraComposer::new();
    let synth = PhaseCoherentSynthesizer::new();

    let mut anatomies = Vec::with_capacity(resolved.len());
    for (name, source) in &resolved {
        let full = load_audio(source).unwrap_or_else(|e| panic!("load {}: {e}", source.display()));
        let slice = slice_audio(&full, 2.5);
        let anat = decomposer
            .decompose(&slice)
            .unwrap_or_else(|e| panic!("decompose {name}: {e}"));
        verify_corner_presets_and_layers(name, &anat, &operator, &synth);
        anatomies.push((*name, anat));
    }

    verify_chimeras_and_extreme(&anatomies, &operator, &composer, &synth);
}

#[test]
fn regression_torture_suite_includes_hits_only() {
    let presets = builtin_presets();
    for slug in ["05_body_only", "06b_hits_only", "06_dust_only"] {
        assert!(
            presets.iter().any(|p| p.slug == slug),
            "builtin_presets missing {slug}"
        );
    }
    assert!(
        spec_presets()
            .iter()
            .any(|(slug, _)| *slug == "06b_hits_only"),
        "spec_presets missing 06b_hits_only"
    );

    for (alias, expected_slug) in [
        ("06b_hits_only", "06b_hits_only"),
        ("hits_only", "06b_hits_only"),
        ("transients_only", "06b_hits_only"),
        ("06b", "06b_hits_only"),
        ("05_body_only", "05_body_only"),
        ("body_only", "05_body_only"),
        ("06_dust_only", "06_dust_only"),
        ("dust_only", "06_dust_only"),
    ] {
        let resolved =
            find_preset(alias).unwrap_or_else(|| panic!("find_preset({alias}) failed to resolve"));
        assert_eq!(resolved.slug, expected_slug);
        assert_eq!(
            SculptParams::from_preset(alias).unwrap(),
            resolved.params,
            "SculptParams::from_preset({alias}) mismatch"
        );
    }

    let hits_params = SculptParams::from_preset("hits_only").unwrap();
    assert_eq!(hits_params.macros.tonal_mix, 0.0);
    assert_eq!(hits_params.macros.hit_punch, 1.0);
    assert_eq!(hits_params.macros.dust_mix, 0.0);

    let buf = trim_audio_seconds(&load_audio("demo:corner1_percussive").unwrap(), Some(1.0));
    let anat = DefaultMorphologyDecomposer::new().decompose(&buf).unwrap();
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();

    let body_out = syn.synthesize(
        &op.apply(&anat, &SculptParams::from_preset("body_only").unwrap()),
        1.0,
    );
    let hits_out = syn.synthesize(&op.apply(&anat, &hits_params), 1.0);
    let dust_out = syn.synthesize(
        &op.apply(&anat, &SculptParams::from_preset("dust_only").unwrap()),
        1.0,
    );
    assert!(
        buffer_rms(&hits_out) > 1e-4,
        "hits_only output unexpectedly silent"
    );
    assert!(normalized_l2_distance(&body_out, &hits_out) > 0.05);
    assert!(normalized_l2_distance(&hits_out, &dust_out) > 0.05);
    assert!(normalized_l2_distance(&body_out, &dust_out) > 0.05);
}

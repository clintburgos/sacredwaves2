//! Edge-case regression tests covering silence, short buffers, DC, Nyquist, impulses, cross-rate chimeras, and M4A roundtrips.

use std::f64::consts::PI;
use std::fs;
use std::path::PathBuf;

use sacredwaves_core::audio_io::{
    encode_wav_bytes, load_audio, load_audio_bytes, trim_audio_seconds,
};
use sacredwaves_core::ear_space::{erb_from_hz, hz_from_erb, CosineEarFilterbank};
use sacredwaves_core::nonlinear_chamber::apply_audio_warmth;
use sacredwaves_core::resynth::{synthesize_dust_layer, PhaseCoherentSynthesizer};
use sacredwaves_core::{
    builtin_presets, merge_sculpt_patch_json, parse_patch_layer_mask, AlignmentMode,
    AnatomyOperator, AudioBuffer, ChimeraComposer, ChimeraParams, CoherentSynthesizer,
    DefaultChimeraComposer, DefaultMacroExtractor, DefaultMorphologyDecomposer, DustLayer,
    EarFilterbank, ExportBitDepth, LayerMask, LayerWarmthState, MacroControls, MacroExtractor,
    MorphologyDecomposer, NonlinearParams, PartialPoint, PartialTrack, PsychoParams, SculptError,
    SculptParams, SoundAnatomy, TonalLayer, TransientEvent, TransientLayer, UnifiedAnatomyOperator,
};

fn assert_all_finite(buf: &AudioBuffer, label: &str) {
    assert_eq!(
        buf.channels.iter().map(|c| c.len()).min(),
        buf.channels.iter().map(|c| c.len()).max(),
        "[{label}] channel lengths mismatch"
    );
    for (ch_idx, ch) in buf.channels.iter().enumerate() {
        for (i, &s) in ch.iter().enumerate() {
            assert!(
                s.is_finite(),
                "[{label}] non-finite sample at ch={ch_idx}, idx={i}: {s}"
            );
        }
    }
}

fn buffer_rms(buf: &AudioBuffer) -> f64 {
    let mut sum_sq = 0.0;
    let mut n = 0usize;
    for ch in &buf.channels {
        for &s in ch {
            sum_sq += s * s;
            n += 1;
        }
    }
    if n == 0 {
        0.0
    } else {
        (sum_sq / n as f64).sqrt()
    }
}

fn null_db(reference: &AudioBuffer, reconstructed: &AudioBuffer) -> f64 {
    let mut sig = 0.0;
    let mut err = 0.0;
    for (a, b) in reference.channels.iter().zip(&reconstructed.channels) {
        for (&sa, &sb) in a.iter().zip(b) {
            sig += sa * sa;
            let d = sa - sb;
            err += d * d;
        }
    }
    if err <= 0.0 {
        -300.0
    } else {
        10.0 * (err / sig.max(1e-30)).log10()
    }
}

#[test]
fn probe_pure_silence_identity_and_extreme_excursions() {
    let dec = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();
    let ext = DefaultMacroExtractor::new();

    for &(sr, ch, len) in &[(44_100, 1, 2048), (48_000, 2, 4096)] {
        let silence = AudioBuffer {
            sample_rate: sr,
            channels: vec![vec![0.0; len]; ch],
        };
        let anat = dec.decompose(&silence).expect("decompose silence");
        assert_eq!(anat.tonal.tracks.len(), 0);
        assert_eq!(anat.transients.events.len(), 0);

        let prof = ext.extract_summary(&anat);
        assert!(prof.tonal_energy_ratio.is_finite());
        assert!(prof.dust_energy_ratio.is_finite());
        assert!(prof.mean_erb_centroid.is_finite());

        let id_out = syn.synthesize(&op.apply(&anat, &SculptParams::default()), 1.0);
        assert_all_finite(&id_out, "silence_identity");
        assert!(buffer_rms(&id_out) < 1e-12, "silence identity not silent");

        let extreme = SculptParams {
            extreme_physics: true,
            macros: MacroControls {
                time_stretch: 2.0,
                pitch_shift_erb: 6.0,
                dispersion_stretch: 4.0,
                tonal_mix: 2.0,
                dust_mix: 2.0,
                ..MacroControls::default()
            },
            nonlinear: NonlinearParams {
                squeeze_amount: 1.0,
                squeeze_ratio: 32.0,
                warmth_drive: 12.0,
                warmth_asymmetry: 1.0,
                fracture_steps: 1.0,
                transient_duck_tonal: 1.0,
                tonal_excite_dust: 1.0,
                ..NonlinearParams::default()
            },
            psycho: PsychoParams {
                dissonance_gravity: 3.0,
                roughness_boost: 4.0,
                missing_fundamental: 2.0,
                ..PsychoParams::default()
            },
            ..SculptParams::default()
        };

        let ext_out = syn.synthesize(&op.apply(&anat, &extreme), extreme.macros.time_stretch);
        assert_all_finite(&ext_out, "silence_extreme");
        assert!(
            buffer_rms(&ext_out) < 1e-12,
            "extreme parameters invented energy from pure silence: rms={}",
            buffer_rms(&ext_out)
        );
    }
}

#[test]
fn probe_short_buffers_1_17_100_and_512_samples() {
    let dec = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();

    for &len in &[1usize, 17usize, 100usize, 512usize] {
        let sr = 48_000u32;
        let ch0: Vec<f64> = (0..len)
            .map(|i| {
                let t = i as f64 / sr as f64;
                0.5 * (2.0 * PI * 440.0 * t).sin() + if i == len / 2 { 0.3 } else { 0.0 }
            })
            .collect();
        let buf = AudioBuffer {
            sample_rate: sr,
            channels: vec![ch0],
        };
        let anat = dec.decompose(&buf).expect("decompose short buffer");
        let id_out = syn.synthesize(&anat, 1.0);
        assert_all_finite(&id_out, &format!("short_{len}_id"));
        assert_eq!(id_out.channels[0].len(), len);
        let db = null_db(&buf, &id_out);
        assert!(
            db < -40.0,
            "short buffer len={len} identity null={db:.2} dB"
        );

        for &stretch in &[0.1_f64, 10.0_f64] {
            let p = SculptParams {
                extreme_physics: true,
                macros: MacroControls {
                    time_stretch: stretch,
                    ..MacroControls::default()
                },
                nonlinear: NonlinearParams {
                    warmth_drive: 12.0,
                    fracture_steps: 1.0,
                    ..NonlinearParams::default()
                },
                ..SculptParams::default()
            };
            let out = syn.synthesize(&op.apply(&anat, &p), stretch);
            assert_all_finite(&out, &format!("short_{len}_stretch_{stretch}"));
            if len >= 10 {
                assert!(!out.channels[0].is_empty());
            }
        }
    }
}

#[test]
fn probe_dc_offset_and_nyquist_adjacent_20khz() {
    let dec = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();

    let sr = 48_000u32;
    let len = 8_192usize;
    let dc = AudioBuffer {
        sample_rate: sr,
        channels: vec![vec![0.45; len]],
    };
    let anat_dc = dec.decompose(&dc).expect("decompose DC");
    let recon_dc = syn.synthesize(&anat_dc, 1.0);
    assert_all_finite(&recon_dc, "dc_identity");
    let dc_db = null_db(&dc, &recon_dc);
    assert!(dc_db < -40.0, "pure DC identity rebuild null={dc_db:.2} dB");

    for &test_sr in &[44_100u32, 48_000u32] {
        let n = 8_192usize;
        let tone_20k: Vec<f64> = (0..n)
            .map(|i| 0.5 * (2.0 * PI * 20_000.0 * (i as f64 / test_sr as f64)).sin())
            .collect();
        let buf = AudioBuffer {
            sample_rate: test_sr,
            channels: vec![tone_20k],
        };
        let anat = dec.decompose(&buf).expect("decompose 20kHz");
        let recon = syn.synthesize(&anat, 1.0);
        assert_all_finite(&recon, &format!("20khz_{test_sr}"));
        let db = null_db(&buf, &recon);
        assert!(db < -40.0, "20kHz at {test_sr} Hz identity null={db:.2} dB");

        let p = SculptParams {
            macros: MacroControls {
                pitch_shift_erb: 4.0,
                ..MacroControls::default()
            },
            ..SculptParams::default()
        };
        let pitched = syn.synthesize(&op.apply(&anat, &p), 1.0);
        assert_all_finite(&pitched, &format!("20khz_up_{test_sr}"));
    }
}

#[test]
fn probe_single_sample_impulse() {
    let dec = DefaultMorphologyDecomposer::new();
    let syn = PhaseCoherentSynthesizer::new();

    for &(len, imp_idx) in &[(16_384usize, 8_192usize), (512, 256), (100, 50)] {
        let mut ch = vec![0.0; len];
        ch[imp_idx] = 0.9;
        let buf = AudioBuffer {
            sample_rate: 44_100,
            channels: vec![ch],
        };
        let anat = dec.decompose(&buf).expect("decompose impulse");
        let recon = syn.synthesize(&anat, 1.0);
        assert_all_finite(&recon, &format!("impulse_{len}"));
        let db = null_db(&buf, &recon);
        assert!(db < -40.0, "impulse len={len} identity null={db:.2} dB");

        let stretched = syn.synthesize(&anat, 2.0);
        assert_all_finite(&stretched, &format!("impulse_{len}_2x"));
        assert!(
            buffer_rms(&stretched) > 1e-5,
            "stretched impulse len={len} went silent"
        );
    }
}

#[test]
fn probe_chimera_channel_and_sample_rate_mismatches() {
    let dec = DefaultMorphologyDecomposer::new();
    let comp = DefaultChimeraComposer::new();
    let syn = PhaseCoherentSynthesizer::new();

    let make_tone = |sr: u32, ch: usize, dur: f64, f0: f64, has_click: bool| -> AudioBuffer {
        let n = (sr as f64 * dur) as usize;
        let mut channels = Vec::with_capacity(ch);
        for c in 0..ch {
            let mut v = Vec::with_capacity(n);
            for i in 0..n {
                let t = i as f64 / sr as f64;
                let vibrato = 0.01 * (2.0 * PI * 5.0 * t).sin();
                let s = 0.35 * (2.0 * PI * (f0 * (1.0 + vibrato)) * t + c as f64 * 0.4).sin()
                    + 0.03 * ((i * 7919 + c * 101) % 97) as f64 / 97.0;
                v.push(s);
            }
            if has_click && n > 4000 {
                v[n / 2] += 0.6;
            }
            channels.push(v);
        }
        AudioBuffer {
            sample_rate: sr,
            channels,
        }
    };

    let mono_44k = dec
        .decompose(&make_tone(44_100, 1, 0.25, 220.0, false))
        .unwrap();
    let stereo_48k = dec
        .decompose(&make_tone(48_000, 2, 0.4, 330.0, true))
        .unwrap();

    for &mode in &[
        AlignmentMode::LoopDonor,
        AlignmentMode::StretchDonorToHost,
        AlignmentMode::TrimOrPadToHost,
    ] {
        let graft = ChimeraParams {
            alignment: mode,
            body_from_donor: 0.5,
            drift_from_donor: 0.75,
            transients_from_donor: 0.8,
            dust_from_donor: 0.65,
            extreme_physics: false,
        };

        let c_ms = comp
            .compose(&mono_44k, &stereo_48k, &graft)
            .expect("mono+stereo");
        let y_ms = syn.synthesize(&c_ms, 1.0);
        assert_all_finite(&y_ms, &format!("chimera_mono44_stereo48_{mode:?}"));
        assert_eq!(y_ms.sample_rate, 44_100);
        assert_eq!(y_ms.channels.len(), 1);
        assert_eq!(y_ms.channels[0].len(), mono_44k.total_samples);

        let c_sm = comp
            .compose(&stereo_48k, &mono_44k, &graft)
            .expect("stereo+mono");
        let y_sm = syn.synthesize(&c_sm, 1.0);
        assert_all_finite(&y_sm, &format!("chimera_stereo48_mono44_{mode:?}"));
        assert_eq!(y_sm.sample_rate, 48_000);
        assert_eq!(y_sm.channels.len(), 2);
        assert_eq!(y_sm.channels[0].len(), stereo_48k.total_samples);
    }
}

#[test]
fn probe_extreme_parameter_excursions_and_wav_export() {
    let dec = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();

    let sr = 48_000u32;
    let n = 6_000usize; // 0.125 s -> 1.25 s at 10x
    let pcm: Vec<f64> = (0..n)
        .map(|i| {
            let t = i as f64 / sr as f64;
            0.4 * (2.0 * PI * 110.0 * t).sin()
                + 0.3 * (2.0 * PI * 277.18 * t).sin()
                + 0.2 * (2.0 * PI * 440.0 * t).sin()
                + if i == 3_000 { 0.7 } else { 0.0 }
        })
        .collect();
    let buf = AudioBuffer {
        sample_rate: sr,
        channels: vec![pcm.clone(), pcm],
    };
    let anat = dec.decompose(&buf).unwrap();

    for &stretch in &[0.1_f64, 10.0_f64] {
        for &diss in &[-3.0_f64, 3.0_f64] {
            let p = SculptParams {
                extreme_physics: true,
                macros: MacroControls {
                    time_stretch: stretch,
                    dispersion_stretch: 6.0,
                    ..MacroControls::default()
                },
                nonlinear: NonlinearParams {
                    warmth_drive: 12.0,
                    warmth_asymmetry: if diss < 0.0 { -1.0 } else { 1.0 },
                    fracture_steps: 1.0,
                    squeeze_amount: 1.0,
                    squeeze_ratio: 32.0,
                    ..NonlinearParams::default()
                },
                psycho: PsychoParams {
                    dissonance_gravity: diss,
                    roughness_boost: 4.0,
                    missing_fundamental: 1.5,
                    ..PsychoParams::default()
                },
                ..SculptParams::default()
            };

            let sculpted = op.apply(&anat, &p);
            let out = syn.synthesize(&sculpted, stretch);
            assert_all_finite(&out, &format!("extreme_stretch_{stretch}_diss_{diss}"));
            assert_eq!(
                out.channels[0].len(),
                ((n as f64) * stretch).round() as usize
            );
            assert!(buffer_rms(&out) > 1e-5);

            for &depth in &[ExportBitDepth::Pcm24, ExportBitDepth::Float32] {
                let bytes = encode_wav_bytes(&out, depth).expect("encode extreme wav");
                let dec_wav = load_audio_bytes(&bytes, Some("wav")).expect("decode extreme wav");
                assert_all_finite(&dec_wav, &format!("extreme_wav_{depth:?}_{stretch}"));
            }
        }
    }
}

#[test]
fn probe_erb_zero_clamp_and_negative_pitch_shift() {
    let dec = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();

    let sr = 48_000u32;
    let n = 6_000usize;
    let pcm: Vec<f64> = (0..n)
        .map(|i| 0.5 * (2.0 * PI * 80.0 * (i as f64 / sr as f64)).sin())
        .collect();
    let anat = dec
        .decompose(&AudioBuffer {
            sample_rate: sr,
            channels: vec![pcm],
        })
        .unwrap();

    let p = SculptParams {
        extreme_physics: true,
        macros: MacroControls {
            pitch_shift_erb: -24.0,
            dispersion_stretch: 0.05,
            ..MacroControls::default()
        },
        ..SculptParams::default()
    };
    let out = syn.synthesize(&op.apply(&anat, &p), 1.0);
    assert_all_finite(&out, "negative_erb_clamp");
    assert_eq!(erb_from_hz(0.0), 0.0);
}

#[test]
fn regression_multichannel_m4a_load_and_e2e_decompose_synthesize() {
    let dec = DefaultMorphologyDecomposer::new();
    let syn = PhaseCoherentSynthesizer::new();

    // Always run portable e2e load -> trim -> decompose -> synthesize on built-in demo audio.
    let demo_buf = load_audio("demo:corner1_percussive").expect("load_audio demo:corner1");
    let demo_slice = trim_audio_seconds(&demo_buf, Some(1.5));
    let demo_anat = dec
        .decompose(&demo_slice)
        .expect("decompose 1.5s demo:corner1");
    let demo_recon = syn.synthesize(&demo_anat, 1.0);
    assert_eq!(demo_recon.sample_rate, demo_slice.sample_rate);
    assert_eq!(demo_recon.channels.len(), demo_slice.channels.len());
    assert_eq!(demo_recon.channels[0].len(), demo_slice.channels[0].len());
    assert_all_finite(&demo_recon, "demo_corner1_e2e_synth");
    assert!(null_db(&demo_slice, &demo_recon) < -35.0);

    // Optional external M4A check when SACREDWAVES_TEST_M4A is configured on the host.
    let m4a_path = match std::env::var("SACREDWAVES_TEST_M4A") {
        Ok(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => return,
    };
    if !m4a_path.exists() {
        return;
    }

    let buf_path = load_audio(&m4a_path).expect("load_audio on SACREDWAVES_TEST_M4A");
    assert_eq!(buf_path.channels.len(), 2);
    assert!(!buf_path.channels[0].is_empty());
    assert_all_finite(&buf_path, "test_m4a_load_audio");

    let raw_bytes = fs::read(&m4a_path).expect("read SACREDWAVES_TEST_M4A bytes");
    let buf_bytes =
        load_audio_bytes(&raw_bytes, Some("m4a")).expect("load_audio_bytes on test m4a");
    assert_eq!(buf_bytes.sample_rate, buf_path.sample_rate);
    assert_eq!(buf_bytes.channels.len(), 2);
    assert_eq!(buf_bytes.channels[0].len(), buf_path.channels[0].len());
    assert_all_finite(&buf_bytes, "test_m4a_load_audio_bytes");

    let slice = trim_audio_seconds(&buf_path, Some(2.0));
    let anat = dec
        .decompose(&slice)
        .expect("decompose 2s slice of SACREDWAVES_TEST_M4A");
    let recon = syn.synthesize(&anat, 1.0);
    assert_eq!(recon.sample_rate, slice.sample_rate);
    assert_eq!(recon.channels.len(), 2);
    assert_eq!(recon.channels[0].len(), slice.channels[0].len());
    assert_all_finite(&recon, "test_m4a_2s_e2e_synth");
    assert!(
        buffer_rms(&recon) > 1e-4,
        "synthesized SACREDWAVES_TEST_M4A unexpectedly silent"
    );
    let db = null_db(&slice, &recon);
    assert!(
        db < -35.0,
        "SACREDWAVES_TEST_M4A 2s identity rebuild null={db:.2} dB"
    );
}

#[test]
fn regression_soft_ceiling_and_bypass_ceiling() {
    let dec = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();

    // 1. Near-full-scale 0.9999 signal under 01_unedited_rebuild has zero ceiling squash.
    let sr = 48_000u32;
    let len = 4_096usize;
    let mut pulse = vec![0.0_f64; len];
    pulse[2_048] = 0.9999;
    pulse[2_049] = -0.9999;
    let buf = AudioBuffer::mono(sr, pulse);
    let anat = dec.decompose(&buf).expect("decompose 0.9999 pulse");
    let rebuild_params = SculptParams::from_preset("01_unedited_rebuild").unwrap();
    let sculpted = op.apply(&anat, &rebuild_params);
    let res = syn
        .synthesize_with_stats(&sculpted, 1.0, 0.0, false, LayerMask::default(), None)
        .unwrap();
    assert_eq!(
        res.ceiling_samples, 0,
        "01_unedited_rebuild of 0.9999 signal triggered soft_ceiling ({} samples)",
        res.ceiling_samples
    );
    assert!((res.audio.channels[0][2_048] - 0.9999).abs() < 1e-3);

    // Direct 0.9999 transient anatomy passes untouched without ceiling squash.
    let grid = CosineEarFilterbank::new(sr, 2048, 512, 48).grid().clone();
    let direct_anat = SoundAnatomy {
        sample_rate: sr,
        num_channels: 1,
        total_samples: 1024,
        grid,
        tonal: TonalLayer { tracks: vec![] },
        transients: TransientLayer {
            events: vec![TransientEvent {
                id: 1,
                channel: 0,
                peak_sample: 512,
                frame_index: 1,
                duration_samples: 3,
                band_energies: vec![0.5; 48],
                local_waveform: vec![0.9999, -0.9999, 0.5],
            }],
        },
        dust: DustLayer {
            num_frames: 2,
            orig_band_envelopes: vec![vec![vec![0.0; 2]; 48]],
            band_envelopes: vec![vec![vec![0.0; 2]; 48]],
            raw_residual: vec![vec![0.0; 1024]],
        },
        tonal_warmth: LayerWarmthState::default(),
        transient_warmth: LayerWarmthState::default(),
        dust_warmth: LayerWarmthState::default(),
    };
    let direct_out = syn.synthesize_with_options(&direct_anat, 1.0, 0.0, false);
    assert_eq!(direct_out.channels[0][511], 0.9999);
    assert_eq!(direct_out.channels[0][512], -0.9999);

    // 2. bypass_ceiling: true passes > 1.0 values untouched via synthesize_with_options.
    let limited = syn.synthesize_with_options(&direct_anat, 1.0, 6.0, false);
    let bypassed = syn.synthesize_with_options(&direct_anat, 1.0, 6.0, true);
    let expected_gain = 10.0_f64.powf(6.0 / 20.0);
    assert!(limited.channels[0][511] <= 1.0 && limited.channels[0][511] > 0.9999);
    assert!(
        (bypassed.channels[0][511] - 0.9999 * expected_gain).abs() < 1e-12,
        "bypass_ceiling did not pass >1.0 value untouched: got {}",
        bypassed.channels[0][511]
    );
    assert!(
        (bypassed.channels[0][512] + 0.9999 * expected_gain).abs() < 1e-12,
        "bypass_ceiling did not pass <-1.0 value untouched: got {}",
        bypassed.channels[0][512]
    );
}

#[test]
fn regression_dust_mix_zero_mutes_excite_dust_and_energy_ratio() {
    let buf = load_audio("demo:corner2_polyphonic").expect("load demo:corner2");
    let slice = trim_audio_seconds(&buf, Some(1.0));
    let dec = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();
    let ext = DefaultMacroExtractor::new();

    let anat = dec.decompose(&slice).expect("decompose corner2");
    let params = SculptParams {
        macros: MacroControls {
            dust_mix: 0.0,
            ..MacroControls::default()
        },
        nonlinear: NonlinearParams {
            tonal_excite_dust: 1.0,
            ..NonlinearParams::default()
        },
        ..SculptParams::default()
    };

    let sculpted = op.apply(&anat, &params);
    let profile = ext.extract_summary(&sculpted);
    assert_eq!(
        profile.dust_energy_ratio, 0.0,
        "dust_mix=0.0 with tonal_excite_dust>0 must yield dust_energy_ratio == 0.0"
    );

    let dust_only = syn
        .synthesize_with_stats(
            &sculpted,
            1.0,
            0.0,
            false,
            LayerMask {
                tonal: false,
                transients: false,
                dust: true,
            },
            None,
        )
        .unwrap();
    assert_eq!(dust_only.layer_energies[2], 0.0);
    assert_eq!(buffer_rms(&dust_only.audio), 0.0);
}

#[test]
fn regression_transient_nonlinear_zero_preserves_crest() {
    let buf = load_audio("demo:corner1_percussive").expect("load demo:corner1");
    let slice = trim_audio_seconds(&buf, Some(1.0));
    let dec = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();

    let anat = dec.decompose(&slice).expect("decompose corner1");
    assert!(
        !anat.transients.events.is_empty(),
        "demo:corner1 must contain transient events"
    );

    let params = SculptParams {
        macros: MacroControls {
            tonal_mix: 0.0,
            dust_mix: 0.0,
            hit_punch: 1.0,
            ..MacroControls::default()
        },
        nonlinear: NonlinearParams {
            squeeze_amount: 1.0,
            squeeze_ratio: 16.0,
            warmth_drive: 4.0,
            warmth_asymmetry: 0.75,
            fracture_steps: 0.8,
            transient_nonlinear: 0.0,
            ..NonlinearParams::default()
        },
        ..SculptParams::default()
    };

    let sculpted = op.apply(&anat, &params);
    assert_eq!(sculpted.transient_warmth.drive, 0.0);
    for (orig, after) in anat
        .transients
        .events
        .iter()
        .zip(&sculpted.transients.events)
    {
        assert_eq!(orig.local_waveform, after.local_waveform);
    }

    let trans_mask = LayerMask {
        tonal: false,
        transients: true,
        dust: false,
    };
    let raw_trans = syn
        .synthesize_with_stats(&anat, 1.0, 0.0, false, trans_mask, None)
        .unwrap()
        .audio;
    let sculpted_trans = syn
        .synthesize_with_stats(&sculpted, 1.0, 0.0, false, trans_mask, None)
        .unwrap()
        .audio;

    let crest = |b: &AudioBuffer| -> f64 {
        let peak = b
            .channels
            .iter()
            .flat_map(|c| c.iter())
            .map(|s| s.abs())
            .fold(0.0_f64, f64::max);
        peak / buffer_rms(b).max(1e-18)
    };
    assert!(
        (crest(&raw_trans) - crest(&sculpted_trans)).abs() < 1e-12,
        "transient_nonlinear=0.0 altered transient crest factor"
    );
}

#[test]
fn regression_audio_warmth_chord_rms_and_continuity() {
    let sr = 48_000.0;
    let n = 4_800usize;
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

    for &asym in &[-0.8_f64, 0.0, 0.8] {
        let out: Vec<f64> = chord
            .iter()
            .map(|&s| apply_audio_warmth(0.25, asym, s))
            .collect();
        assert!(out.iter().all(|s| s.is_finite() && s.abs() < 1.0));
        let out_rms = (out.iter().map(|s| s * s).sum::<f64>() / n as f64).sqrt();
        let delta_db = 20.0 * (out_rms / in_rms).log10();
        assert!(
            delta_db.abs() <= 2.5,
            "apply_audio_warmth(0.25, {asym}, chord) shifted RMS by {delta_db:.3} dB (> ±2.5 dB)"
        );

        for &x in &[-0.95_f64, -0.5, 0.0, 0.5, 0.95] {
            let y = apply_audio_warmth(1e-4, asym, x);
            assert!(
                (y - x).abs() < 5e-4,
                "discontinuity at drive=1e-4, asym={asym}, x={x}: y={y}"
            );
        }
    }
}

#[test]
fn regression_4x_stretched_noise_no_ola_comb_filtering() {
    let mut state = 0x9876_5432_10FE_DCBA_u64;
    let noise: Vec<f64> = (0..16_384)
        .map(|_| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let u = ((state >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
            2.0 * u - 1.0
        })
        .collect();

    let fb = CosineEarFilterbank::new(48_000, 2048, 512, 48);
    let num_frames = 16_384 / 512;
    let uniform_env = vec![vec![vec![0.5; num_frames]; 48]];
    let dust = DustLayer {
        num_frames,
        orig_band_envelopes: uniform_env.clone(),
        band_envelopes: uniform_env,
        raw_residual: vec![noise],
    };

    let out = synthesize_dust_layer(&dust, &fb, 65_536, 4.0, LayerWarmthState::default());
    let y = &out[0];
    let lag = 384usize;
    let mut num = 0.0_f64;
    let mut den = 0.0_f64;
    for (&yi, &yj) in y.iter().zip(&y[lag..]) {
        num += yi * yj;
        den += yi * yi;
    }
    let acf = (num / den.max(1e-18)).abs();
    assert!(
        acf < 0.25,
        "4.0x stretched noise lag-384 autocorrelation {acf:.4} >= 0.25 (periodic OLA comb filtering)"
    );
}

#[test]
fn regression_sub_lock_95hz_protects_tilt_and_erb_fracture() {
    let op = UnifiedAnatomyOperator::new();
    let fb = CosineEarFilterbank::new(48_000, 2048, 512, 48);
    let grid = fb.grid().clone();

    let erb_60 = erb_from_hz(60.0);
    let erb_90 = erb_from_hz(90.0);
    let erb_4k = erb_from_hz(4000.0);
    let make_track = |id: u64, erb: f64, amp: f64| PartialTrack {
        id,
        channel: 0,
        onset_frame: 0,
        onset_phase: 0.0,
        points: (0..6)
            .map(|frame| PartialPoint {
                frame,
                erb_smooth: erb,
                erb_drift: 0.05,
                amp_smooth: amp,
                amp_drift: 0.02,
                inst_phase: 0.0,
            })
            .collect(),
    };

    let anat = SoundAnatomy {
        sample_rate: 48_000,
        num_channels: 1,
        total_samples: 6 * 512,
        grid,
        tonal: TonalLayer {
            tracks: vec![
                make_track(1, erb_60, 0.7),
                make_track(2, erb_90, 0.6),
                make_track(3, erb_4k, 0.5),
            ],
        },
        transients: TransientLayer { events: vec![] },
        dust: DustLayer {
            num_frames: 6,
            orig_band_envelopes: vec![vec![vec![0.0; 6]; 48]],
            band_envelopes: vec![vec![vec![0.0; 6]; 48]],
            raw_residual: vec![vec![0.0; 6 * 512]],
        },
        tonal_warmth: LayerWarmthState::default(),
        transient_warmth: LayerWarmthState::default(),
        dust_warmth: LayerWarmthState::default(),
    };

    // 1. Sub lock protects < 95 Hz partials from tone_body_tilt while tilting >= 95 Hz.
    let tilt_params = SculptParams {
        macros: MacroControls {
            sub_lock: 1.0,
            tone_body_tilt: -1.0,
            ..MacroControls::default()
        },
        psycho: PsychoParams {
            sub_clean_cutoff_hz: 95.0,
            ..PsychoParams::default()
        },
        ..SculptParams::default()
    };
    let tilted = op.apply(&anat, &tilt_params);
    assert!((tilted.tonal.tracks[0].points[0].amp_smooth - 0.7).abs() < 1e-12);
    assert!((tilted.tonal.tracks[1].points[0].amp_smooth - 0.6).abs() < 1e-12);
    assert!(tilted.tonal.tracks[2].points[0].amp_smooth < 0.5);

    // 2. Sub lock protects < 95 Hz partials from Phase 2 ERB fracture while quantizing >= 95 Hz.
    let frac_params = SculptParams {
        macros: MacroControls {
            sub_lock: 1.0,
            tone_body_tilt: 0.5,
            ..MacroControls::default()
        },
        nonlinear: NonlinearParams {
            fracture_steps: 0.75,
            ..NonlinearParams::default()
        },
        psycho: PsychoParams {
            sub_clean_cutoff_hz: 95.0,
            ..PsychoParams::default()
        },
        ..SculptParams::default()
    };
    let fractured = op.apply(&anat, &frac_params);
    assert!((hz_from_erb(fractured.tonal.tracks[0].points[0].erb_smooth) - 60.0).abs() < 1e-9);
    assert!((hz_from_erb(fractured.tonal.tracks[1].points[0].erb_smooth) - 90.0).abs() < 1e-9);
    assert!(
        (fractured.tonal.tracks[2].points[0].erb_smooth - erb_4k).abs() > 1e-3,
        "4000 Hz upper partial should be quantized by Phase 2 ERB fracture"
    );
}

#[test]
fn regression_macro_profile_ratios_and_loudness_bounds() {
    let dec = DefaultMorphologyDecomposer::new();
    let ext = DefaultMacroExtractor::new();

    for uri in [
        "demo:corner1_percussive",
        "demo:corner2_polyphonic",
        "demo:corner3_microtexture",
        "demo:corner4_subbass",
    ] {
        let buf = trim_audio_seconds(&load_audio(uri).expect("load demo"), Some(1.0));
        let anat = dec.decompose(&buf).expect("decompose demo");
        let prof = ext.extract_summary(&anat);

        let ratio_sum =
            prof.tonal_energy_ratio + prof.transient_energy_ratio + prof.dust_energy_ratio;
        assert!(
            (ratio_sum - 1.0).abs() < 1e-6,
            "[{uri}] energy ratios sum to {ratio_sum}, expected ~1.0"
        );
        for (idx, &v) in prof.band_loudness_histogram.iter().enumerate() {
            assert!(
                v.is_finite() && (0.0..=1.0).contains(&v),
                "[{uri}] band_loudness_histogram[{idx}] out of [0, 1]: {v}"
            );
        }
    }
}

#[test]
fn regression_demo_corners_load_and_synthesize_cleanly() {
    let dec = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();
    let preset = SculptParams::from_preset("02_inharmonic_glass_bell").unwrap();

    for (uri, alias, expected_sr) in [
        ("demo:corner1_percussive", "demo:corner1", 44_100u32),
        ("demo:corner2_polyphonic", "demo:corner2", 48_000u32),
        ("demo:corner3_microtexture", "demo:corner3", 48_000u32),
        ("demo:corner4_subbass", "demo:corner4", 48_000u32),
    ] {
        let buf = load_audio(uri).expect("load canonical demo URI");
        let buf_alias = load_audio(alias).expect("load short demo alias");
        assert_eq!(buf.sample_rate, expected_sr);
        assert_eq!(buf.channels.len(), 2);
        assert_eq!(buf, buf_alias);

        let slice = trim_audio_seconds(&buf, Some(0.5));
        let anat = dec.decompose(&slice).expect("decompose demo corner");
        let sculpted = op.apply(&anat, &preset);
        let out = syn.synthesize(&sculpted, preset.macros.time_stretch);
        assert_all_finite(&out, uri);
        assert_eq!(out.sample_rate, expected_sr);
        assert_eq!(out.channels.len(), 2);
        assert!(buffer_rms(&out) > 1e-4, "[{uri}] synthesized silent");
    }
}

#[test]
fn regression_4x_dust_ola_preserves_unity_rms_and_dc() {
    let mut state = 0x55AA_1234_9876_FEDC_u64;
    let noise: Vec<f64> = (0..16_384)
        .map(|_| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let u = ((state >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
            0.2 * (2.0 * u - 1.0)
        })
        .collect();

    let fb = CosineEarFilterbank::new(48_000, 2048, 512, 48);
    let num_frames = 16_384 / 512;
    let uniform_env = vec![vec![vec![0.5; num_frames]; 48]];
    let dust = DustLayer {
        num_frames,
        orig_band_envelopes: uniform_env.clone(),
        band_envelopes: uniform_env,
        raw_residual: vec![noise],
    };

    let y1 = synthesize_dust_layer(&dust, &fb, 16_384, 1.0, LayerWarmthState::default());
    let rms1 = AudioBuffer::mono(48_000, y1[0].clone()).rms();

    for &stretch in &[4.0_f64, 8.0_f64] {
        let len = (16_384.0 * stretch) as usize;
        let ys = synthesize_dust_layer(&dust, &fb, len, stretch, LayerWarmthState::default());
        let rms_s = AudioBuffer::mono(48_000, ys[0].clone()).rms();
        let diff_db = 20.0 * (rms_s / rms1.max(1e-18)).log10();
        assert!(
            diff_db.abs() <= 1.0,
            "{stretch}x OLA dust RMS drifted by {diff_db:.3} dB (expected within ±1.0 dB)"
        );
    }

    // Exact DC signal preservation check
    let dc_dust = DustLayer {
        num_frames,
        orig_band_envelopes: vec![vec![vec![0.42; num_frames]; 48]],
        band_envelopes: vec![vec![vec![0.42; num_frames]; 48]],
        raw_residual: vec![vec![0.42; 16_384]],
    };
    let dc_out = synthesize_dust_layer(&dc_dust, &fb, 65_536, 4.0, LayerWarmthState::default());
    let mean_dc = dc_out[0][4096..61_440].iter().sum::<f64>() / (61_440 - 4096) as f64;
    assert!(
        (mean_dc - 0.42).abs() < 1e-3,
        "4x DC dust drifted from 0.42 to {mean_dc}"
    );
}

#[test]
fn regression_stereo_balance_preserved_on_shimmer_chord_polish() {
    let dec = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();

    // 1. Built-in symmetric/panned electric-piano chord progression (full 2.0s untrimmed)
    let chord = load_audio("demo:corner2_polyphonic").expect("load corner2");
    let in_l = AudioBuffer::mono(chord.sample_rate, chord.channels[0].clone()).rms();
    let in_r = AudioBuffer::mono(chord.sample_rate, chord.channels[1].clone()).rms();
    let in_bal_db = 20.0 * (in_l / in_r.max(1e-18)).log10();

    let anat = dec.decompose(&chord).expect("decompose corner2");
    for slug in ["11_shimmer_chord_polish", "03_per_layer_squeeze_warmth"] {
        let params = SculptParams::from_preset(slug).unwrap();
        let sculpted = op.apply(&anat, &params);
        let res = syn.synthesize_params(&sculpted, &params);
        let out_l = AudioBuffer::mono(res.audio.sample_rate, res.audio.channels[0].clone()).rms();
        let out_r = AudioBuffer::mono(res.audio.sample_rate, res.audio.channels[1].clone()).rms();
        let out_bal_db = 20.0 * (out_l / out_r.max(1e-18)).log10();
        assert!(
            (out_bal_db - in_bal_db).abs() < 0.25,
            "[{slug}] stereo L/R balance shifted from {in_bal_db:.3} dB to {out_bal_db:.3} dB"
        );
    }

    // 2. Centered stereo dissonant interval under shimmer_chord_polish stays sample-balanced
    let sr = 48_000u32;
    let n = 12_000usize;
    let mono_chord: Vec<f64> = (0..n)
        .map(|i| {
            let t = i as f64 / sr as f64;
            0.3 * (2.0 * PI * 440.0 * t).sin() + 0.3 * (2.0 * PI * 490.0 * t).sin()
        })
        .collect();
    let centered = AudioBuffer::stereo(sr, mono_chord.clone(), mono_chord);
    let anat_c = dec.decompose(&centered).unwrap();
    let p11 = SculptParams::from_preset("11_shimmer_chord_polish").unwrap();
    let out_c = syn.synthesize_params(&op.apply(&anat_c, &p11), &p11).audio;
    let out_cl = AudioBuffer::mono(sr, out_c.channels[0].clone()).rms();
    let out_cr = AudioBuffer::mono(sr, out_c.channels[1].clone()).rms();
    assert!(
        (20.0 * (out_cl / out_cr.max(1e-18)).log10()).abs() < 0.05,
        "centered stereo chord lost L/R balance: L={out_cl}, R={out_cr}"
    );
}

#[test]
fn regression_merge_sculpt_patch_json_and_levenshtein_hints() {
    let base = SculptParams::from_preset("02_inharmonic_glass_bell").unwrap();
    let (merged, chimera) = merge_sculpt_patch_json(
        &base,
        None,
        r#"{"output_gain_db":-4.0,"macros":{"dust_mix":0.5}}"#,
    )
    .unwrap();
    assert!(chimera.is_none());
    assert!((merged.macros.dispersion_stretch - 2.15).abs() < 1e-12);
    assert!((merged.macros.time_stretch - 1.45).abs() < 1e-12);
    assert!((merged.macros.dust_mix - 0.5).abs() < 1e-12);
    assert!((merged.output_gain_db - (-4.0)).abs() < 1e-12);

    let err_typo =
        merge_sculpt_patch_json(&base, None, r#"{"nonlinear":{"warmth_drve":1.0}}"#).unwrap_err();
    match err_typo {
        SculptError::InvalidParameter(msg) => {
            assert!(msg.contains("warmth_drive"), "expected hint, got: {msg}");
        }
        other => panic!("expected InvalidParameter, got {other:?}"),
    }

    let mask =
        parse_patch_layer_mask(r#"{"layer_mask":{"tonal":true,"transients":false,"dust":true}}"#)
            .unwrap()
            .unwrap();
    assert!(mask.tonal && !mask.transients && mask.dust);
}

#[test]
fn regression_sub_mono_fold_and_missing_fundamental_before_sub_lock() {
    let op = UnifiedAnatomyOperator::new();
    let ext = DefaultMacroExtractor::new();
    let fb = CosineEarFilterbank::new(48_000, 2048, 512, 48);
    let grid = fb.grid().clone();

    // Stereo 55 Hz bass with 90-degree L/R phase offset -> sub_lr_correlation ~ 0.0 before fold, ~ +1.0 after fold.
    let make_sub = |ch: usize, phase_off: f64| PartialTrack {
        id: ch as u64 + 1,
        channel: ch,
        onset_frame: 0,
        onset_phase: phase_off,
        points: (0..8)
            .map(|frame| PartialPoint {
                frame,
                erb_smooth: erb_from_hz(55.0),
                erb_drift: 0.0,
                amp_smooth: 0.7,
                amp_drift: 0.0,
                inst_phase: phase_off + frame as f64 * 0.35,
            })
            .collect(),
    };
    let stereo_sub = SoundAnatomy {
        sample_rate: 48_000,
        num_channels: 2,
        total_samples: 8 * 512,
        grid: grid.clone(),
        tonal: TonalLayer {
            tracks: vec![make_sub(0, 0.0), make_sub(1, PI * 0.5)],
        },
        transients: TransientLayer { events: vec![] },
        dust: DustLayer {
            num_frames: 8,
            orig_band_envelopes: vec![vec![vec![0.1; 8]; 48], vec![vec![0.3; 8]; 48]],
            band_envelopes: vec![vec![vec![0.1; 8]; 48], vec![vec![0.3; 8]; 48]],
            raw_residual: vec![vec![0.0; 8 * 512]; 2],
        },
        tonal_warmth: LayerWarmthState::default(),
        transient_warmth: LayerWarmthState::default(),
        dust_warmth: LayerWarmthState::default(),
    };
    let prof_before = ext.extract_summary(&stereo_sub);
    assert!(
        prof_before.sub_lr_correlation.abs() < 0.1,
        "expected ~0.0 L/R sub correlation before fold, got {}",
        prof_before.sub_lr_correlation
    );

    let fold_params = SculptParams {
        psycho: PsychoParams {
            sub_mono_fold: true,
            sub_clean_cutoff_hz: 100.0,
            ..PsychoParams::default()
        },
        ..SculptParams::default()
    };
    let folded = op.apply(&stereo_sub, &fold_params);
    let prof_after = ext.extract_summary(&folded);
    assert!(
        prof_after.sub_lr_correlation > 0.99,
        "sub_mono_fold must raise sub_lr_correlation to >0.99, got {}",
        prof_after.sub_lr_correlation
    );
    assert!((folded.dust.band_envelopes[0][0][0] - 0.2).abs() < 1e-12);
    assert!((folded.dust.band_envelopes[1][0][0] - 0.2).abs() < 1e-12);

    // 35 Hz fundamental + sub_lock = 1.0 + missing_fundamental = 1.0:
    // newly synthesized 2*f0 = 70 Hz (< 100 Hz) must NOT be suppressed as a sub beater.
    let sub_35 = SoundAnatomy {
        sample_rate: 48_000,
        num_channels: 1,
        total_samples: 8 * 512,
        grid,
        tonal: TonalLayer {
            tracks: vec![PartialTrack {
                id: 1,
                channel: 0,
                onset_frame: 0,
                onset_phase: 0.0,
                points: (0..8)
                    .map(|frame| PartialPoint {
                        frame,
                        erb_smooth: erb_from_hz(35.0),
                        erb_drift: 0.0,
                        amp_smooth: 0.8,
                        amp_drift: 0.0,
                        inst_phase: frame as f64 * 0.2,
                    })
                    .collect(),
            }],
        },
        transients: TransientLayer { events: vec![] },
        dust: DustLayer {
            num_frames: 8,
            orig_band_envelopes: vec![vec![vec![0.0; 8]; 48]],
            band_envelopes: vec![vec![vec![0.0; 8]; 48]],
            raw_residual: vec![vec![0.0; 8 * 512]],
        },
        tonal_warmth: LayerWarmthState::default(),
        transient_warmth: LayerWarmthState::default(),
        dust_warmth: LayerWarmthState::default(),
    };
    let mf_params = SculptParams {
        macros: MacroControls {
            sub_lock: 1.0,
            ..MacroControls::default()
        },
        psycho: PsychoParams {
            sub_clean_cutoff_hz: 100.0,
            sub_clean_strength: 1.0,
            missing_fundamental: 1.0,
            ..PsychoParams::default()
        },
        ..SculptParams::default()
    };
    let mf_out = op.apply(&sub_35, &mf_params);
    let has_70hz = mf_out.tonal.tracks.iter().any(|t| {
        t.points
            .first()
            .map(|p| (hz_from_erb(p.erb_smooth) - 70.0).abs() < 0.5 && p.amp_smooth > 0.2)
            .unwrap_or(false)
    });
    assert!(
        has_70hz,
        "2*f0 (70 Hz) harmonic was suppressed by sub_clean_lock instead of preserved"
    );
}

#[test]
fn regression_preserve_transient_crest_and_duck_release_ms() {
    let op = UnifiedAnatomyOperator::new();
    let fb = CosineEarFilterbank::new(48_000, 2048, 512, 48);
    let grid = fb.grid().clone();

    let anat = SoundAnatomy {
        sample_rate: 48_000,
        num_channels: 1,
        total_samples: 24 * 512,
        grid,
        tonal: TonalLayer {
            tracks: vec![PartialTrack {
                id: 1,
                channel: 0,
                onset_frame: 0,
                onset_phase: 0.0,
                points: (0..24)
                    .map(|frame| PartialPoint {
                        frame,
                        erb_smooth: erb_from_hz(440.0),
                        erb_drift: 0.0,
                        amp_smooth: 0.5,
                        amp_drift: 0.0,
                        inst_phase: 0.0,
                    })
                    .collect(),
            }],
        },
        transients: TransientLayer {
            events: vec![TransientEvent {
                id: 1,
                channel: 0,
                peak_sample: 512,
                frame_index: 1,
                duration_samples: 5,
                band_energies: vec![0.4; 48],
                local_waveform: vec![0.1, 0.2, 0.9, 0.2, 0.1],
            }],
        },
        dust: DustLayer {
            num_frames: 24,
            orig_band_envelopes: vec![vec![vec![0.0; 24]; 48]],
            band_envelopes: vec![vec![vec![0.0; 24]; 48]],
            raw_residual: vec![vec![0.0; 24 * 512]],
        },
        tonal_warmth: LayerWarmthState::default(),
        transient_warmth: LayerWarmthState::default(),
        dust_warmth: LayerWarmthState::default(),
    };

    // 1. preserve_transient_crest skips bucket_squeeze on transients while still allowing warmth
    let p_crest = SculptParams {
        nonlinear: NonlinearParams {
            squeeze_amount: 1.0,
            squeeze_ratio: 16.0,
            warmth_drive: 1.5,
            transient_nonlinear: 1.0,
            preserve_transient_crest: true,
            ..NonlinearParams::default()
        },
        ..SculptParams::default()
    };
    let out_crest = op.apply(&anat, &p_crest);
    assert_eq!(
        out_crest.transients.events[0].local_waveform,
        anat.transients.events[0].local_waveform
    );
    assert_eq!(out_crest.transient_warmth.drive, 1.5);

    // 2. Configurable duck_release_ms (20 ms recovers much faster than 500 ms at frame 8)
    let p_fast = SculptParams {
        nonlinear: NonlinearParams {
            transient_duck_tonal: 1.0,
            duck_release_ms: 20.0,
            ..NonlinearParams::default()
        },
        ..SculptParams::default()
    };
    let p_slow = SculptParams {
        nonlinear: NonlinearParams {
            transient_duck_tonal: 1.0,
            duck_release_ms: 500.0,
            ..NonlinearParams::default()
        },
        ..SculptParams::default()
    };
    let out_fast = op.apply(&anat, &p_fast);
    let out_slow = op.apply(&anat, &p_slow);
    assert!(
        out_fast.tonal.tracks[0].points[8].amp_smooth
            > out_slow.tonal.tracks[0].points[8].amp_smooth + 0.1,
        "20ms duck release should recover faster than 500ms at frame 8"
    );
}

#[test]
fn regression_4096_fft_decomposition_and_significant_partial_count() {
    let buf = trim_audio_seconds(
        &load_audio("demo:corner4_subbass").expect("load corner4"),
        Some(1.0),
    );
    let dec = DefaultMorphologyDecomposer::with_fft_size(4096);
    let anat = dec.decompose(&buf).expect("4096-pt decomposition");
    assert_eq!(anat.grid.fft_size, 4096);
    assert_eq!(anat.grid.hop_size, 512);
    assert_eq!(anat.grid.num_bands, 48);

    let prof = DefaultMacroExtractor::new().extract_summary(&anat);
    assert!(prof.significant_partial_count > 0);
    assert!(prof.significant_partial_count <= anat.tonal.tracks.len());
    assert!(prof.sub_lr_correlation > 0.9);

    let syn = PhaseCoherentSynthesizer::new();
    let res = syn.synthesize_params(&anat, &SculptParams::default());
    assert!(null_db(&buf, &res.audio) < -35.0);

    assert!(matches!(
        DefaultMorphologyDecomposer::new().decompose_with_fft_size(&buf, 1024),
        Err(SculptError::InvalidParameter(_))
    ));
}

#[test]
fn regression_zero_limiting_factory_presets_on_demo_corners() {
    let dec = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();
    let presets = builtin_presets();

    let anatomies: Vec<(&str, SoundAnatomy)> = [
        "demo:corner1_percussive",
        "demo:corner2_polyphonic",
        "demo:corner3_microtexture",
        "demo:corner4_subbass",
    ]
    .into_iter()
    .map(|uri| {
        let buf = load_audio(uri).unwrap();
        (uri, dec.decompose(&buf).unwrap())
    })
    .collect();

    let mut limiting_hits = Vec::new();
    for spec in &presets {
        if spec.params.extreme_physics {
            continue;
        }
        for (uri, anat) in &anatomies {
            let sculpted = op.apply(anat, &spec.params);
            let res = syn.synthesize_params(&sculpted, &spec.params);
            if res.limited_samples > 0 {
                limiting_hits.push(format!(
                    "{} on {}: {} samples (pre_peak={:.4})",
                    spec.slug, uri, res.limited_samples, res.pre_ceiling_peak
                ));
            }
        }
    }
    assert!(
        limiting_hits.is_empty(),
        "factory presets triggered limiting:\n{}",
        limiting_hits.join("\n")
    );
}

#[test]
fn regression_fft_4096_tonal_phase_capture_and_energy_conservation() {
    let dec = DefaultMorphologyDecomposer::new();
    let syn = PhaseCoherentSynthesizer::new();

    for uri in ["demo:corner1_percussive", "demo:corner2_polyphonic"] {
        let buf = load_audio(uri).expect("load demo corner");
        let anat = dec
            .decompose_with_fft_size(&buf, 4096)
            .expect("decompose with fft_size 4096");
        assert_eq!(anat.grid.fft_size, 4096);
        assert_eq!(anat.grid.hop_size, 512);
        assert_eq!(anat.grid.num_bands, 48);

        let recon_full = syn
            .synthesize_with_stats(&anat, 1.0, 0.0, true, LayerMask::default(), None)
            .expect("uncancelled full synthesis");
        let identity_null_db = null_db(&buf, &recon_full.audio).max(-300.0);
        assert!(
            (identity_null_db - (-300.0)).abs() < 0.01,
            "[{uri}] expected -300.00 dB identity_null_db at fft_size=4096, got {identity_null_db:.4}"
        );

        let recon_tt = syn
            .synthesize_with_stats(
                &anat,
                1.0,
                0.0,
                true,
                LayerMask {
                    tonal: true,
                    transients: true,
                    dust: false,
                },
                None,
            )
            .expect("uncancelled tonal+transient synthesis");
        let capture_db = null_db(&buf, &recon_tt.audio).max(-300.0);
        assert!(
            capture_db <= -7.5,
            "[{uri}] fft_size=4096 tonal_plus_transient_capture_db={capture_db:.2} dB > -7.5 dB"
        );

        let input_energy: f64 = buf
            .channels
            .iter()
            .flat_map(|c| c.iter())
            .map(|&s| s * s)
            .sum();
        let layer_energy_sum: f64 = recon_full.layer_energies.iter().sum();
        assert!(
            layer_energy_sum <= 1.05 * input_energy,
            "[{uri}] fft_size=4096 sum(layer_energies)={layer_energy_sum:.2} > 1.05 * input_energy={:.2}",
            1.05 * input_energy
        );
    }
}

#[test]
fn regression_squeeze_ratio_default_2_5_preserves_neutral_null_and_activates_squeeze() {
    assert!((NonlinearParams::default().squeeze_ratio - 2.5).abs() < 1e-12);

    let buf = trim_audio_seconds(
        &load_audio("demo:corner1_percussive").expect("load corner1"),
        Some(1.0),
    );
    let anat = DefaultMorphologyDecomposer::new()
        .decompose(&buf)
        .expect("decompose corner1");
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();

    let neutral = SculptParams::default();
    let neutral_res = syn.synthesize_params(
        &op.apply(&anat, &neutral),
        &SculptParams {
            bypass_ceiling: true,
            ..neutral
        },
    );
    let neutral_null_db = null_db(&buf, &neutral_res.audio).max(-300.0);
    assert!(
        (neutral_null_db - (-300.0)).abs() < 0.01,
        "SculptParams::default() must preserve -300.00 dB null with squeeze_ratio=2.5, got {neutral_null_db:.4}"
    );

    let squeezed_global = SculptParams {
        nonlinear: NonlinearParams {
            squeeze_amount: 0.8,
            ..NonlinearParams::default()
        },
        ..SculptParams::default()
    };
    let squeezed_res = syn.synthesize_params(&op.apply(&anat, &squeezed_global), &squeezed_global);
    assert_all_finite(&squeezed_res.audio, "squeeze_amount_0_8_default_ratio");
    let diff_global_db = null_db(&buf, &squeezed_res.audio);
    assert!(
        diff_global_db > -30.0,
        "squeeze_amount=0.8 with default squeeze_ratio=2.5 produced negligible difference: {diff_global_db:.2} dB"
    );

    let squeezed_body = SculptParams {
        nonlinear: NonlinearParams {
            body_squeeze: Some(0.8),
            ..NonlinearParams::default()
        },
        ..SculptParams::default()
    };
    let body_res = syn.synthesize_params(&op.apply(&anat, &squeezed_body), &squeezed_body);
    assert_all_finite(&body_res.audio, "body_squeeze_0_8_default_ratio");
    let diff_body_db = null_db(&buf, &body_res.audio);
    assert!(
        diff_body_db > -35.0,
        "body_squeeze=0.8 with default squeeze_ratio=2.5 produced negligible difference: {diff_body_db:.2} dB"
    );
}

#[test]
fn regression_macros_psycho_sync_and_merge_patch() {
    let presets = builtin_presets();
    for spec in &presets {
        assert_eq!(
            spec.params.macros.sub_lock, spec.params.psycho.sub_clean_strength,
            "preset {} macros.sub_lock != psycho.sub_clean_strength",
            spec.slug
        );
        assert_eq!(
            spec.params.macros.blend_clash, spec.params.psycho.dissonance_gravity,
            "preset {} macros.blend_clash != psycho.dissonance_gravity",
            spec.slug
        );
    }

    let p7 = SculptParams::from_preset("07_psycho_dissonance_sublock").unwrap();
    assert!((p7.macros.sub_lock - 1.0).abs() < 1e-12);
    assert!((p7.psycho.sub_clean_strength - 1.0).abs() < 1e-12);
    assert!((p7.psycho.dissonance_gravity - 0.75).abs() < 1e-12);
    assert!((p7.macros.blend_clash - 0.75).abs() < 1e-12);

    // 1. Editing only macros.blend_clash updates both siblings symmetrically.
    let (merged_clash, _) =
        merge_sculpt_patch_json(&p7, None, r#"{"macros":{"blend_clash":-0.5}}"#).unwrap();
    assert!((merged_clash.psycho.dissonance_gravity - (-0.5)).abs() < 1e-12);
    assert!((merged_clash.macros.blend_clash - (-0.5)).abs() < 1e-12);
    assert!((merged_clash.macros.sub_lock - 1.0).abs() < 1e-12);
    assert!((merged_clash.psycho.sub_clean_strength - 1.0).abs() < 1e-12);

    // 2. Editing only macros.sub_lock updates both siblings symmetrically.
    let (merged_sub, _) =
        merge_sculpt_patch_json(&p7, None, r#"{"macros":{"sub_lock":0.35}}"#).unwrap();
    assert!((merged_sub.macros.sub_lock - 0.35).abs() < 1e-12);
    assert!((merged_sub.psycho.sub_clean_strength - 0.35).abs() < 1e-12);
    assert!((merged_sub.psycho.dissonance_gravity - 0.75).abs() < 1e-12);
    assert!((merged_sub.macros.blend_clash - 0.75).abs() < 1e-12);

    // 3. Editing only psycho.* updates both siblings symmetrically.
    let (merged_psycho_only, _) = merge_sculpt_patch_json(
        &p7,
        None,
        r#"{"psycho":{"dissonance_gravity":-0.25,"sub_clean_strength":0.4}}"#,
    )
    .unwrap();
    assert!((merged_psycho_only.psycho.dissonance_gravity - (-0.25)).abs() < 1e-12);
    assert!((merged_psycho_only.macros.blend_clash - (-0.25)).abs() < 1e-12);
    assert!((merged_psycho_only.psycho.sub_clean_strength - 0.4).abs() < 1e-12);
    assert!((merged_psycho_only.macros.sub_lock - 0.4).abs() < 1e-12);

    // 4a. Both present, only macros.* changed relative to base -> macros.* wins.
    let (merged_macros_changed, _) = merge_sculpt_patch_json(
        &p7,
        None,
        r#"{"macros":{"blend_clash":0.15,"sub_lock":0.2},"psycho":{"dissonance_gravity":0.75,"sub_clean_strength":1.0}}"#,
    )
    .unwrap();
    assert!((merged_macros_changed.psycho.dissonance_gravity - 0.15).abs() < 1e-12);
    assert!((merged_macros_changed.macros.blend_clash - 0.15).abs() < 1e-12);
    assert!((merged_macros_changed.macros.sub_lock - 0.2).abs() < 1e-12);
    assert!((merged_macros_changed.psycho.sub_clean_strength - 0.2).abs() < 1e-12);

    // 4b. Both present, only psycho.* changed relative to base -> psycho.* wins.
    let (merged_psycho_changed, _) = merge_sculpt_patch_json(
        &p7,
        None,
        r#"{"macros":{"blend_clash":0.75,"sub_lock":1.0},"psycho":{"dissonance_gravity":0.0,"sub_clean_strength":0.0}}"#,
    )
    .unwrap();
    assert_eq!(merged_psycho_changed.psycho.dissonance_gravity, 0.0);
    assert_eq!(merged_psycho_changed.macros.blend_clash, 0.0);
    assert_eq!(merged_psycho_changed.macros.sub_lock, 0.0);
    assert_eq!(merged_psycho_changed.psycho.sub_clean_strength, 0.0);

    // 4c. Both present and both changed relative to base -> canonical psycho.* wins.
    let (merged_both_changed, _) = merge_sculpt_patch_json(
        &p7,
        None,
        r#"{"macros":{"blend_clash":-0.5,"sub_lock":0.2},"psycho":{"dissonance_gravity":0.25,"sub_clean_strength":0.6}}"#,
    )
    .unwrap();
    assert!((merged_both_changed.psycho.dissonance_gravity - 0.25).abs() < 1e-12);
    assert!((merged_both_changed.macros.blend_clash - 0.25).abs() < 1e-12);
    assert!((merged_both_changed.macros.sub_lock - 0.6).abs() < 1e-12);
    assert!((merged_both_changed.psycho.sub_clean_strength - 0.6).abs() < 1e-12);
}

#[cfg(feature = "workbench")]
#[test]
fn regression_workbench_single_mode_guard_and_layer_histograms_header() {
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::sync::mpsc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use sacredwaves_core::workbench_server::serve_workbench_with_hook;

    fn http_req(addr: SocketAddr, req: &[u8]) -> (String, Vec<u8>) {
        let mut client = TcpStream::connect(addr).expect("connect loopback");
        let _ = client.set_read_timeout(Some(Duration::from_secs(30)));
        client.write_all(req).expect("write request");
        client.flush().expect("flush");
        let mut raw = Vec::new();
        client.read_to_end(&mut raw).expect("read response");
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|idx| idx + 4)
            .expect("http header terminator");
        (
            String::from_utf8_lossy(&raw[..split]).to_string(),
            raw[split..].to_vec(),
        )
    }

    fn post_json(addr: SocketAddr, path: &str, body: &[u8]) -> (String, Vec<u8>) {
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            std::str::from_utf8(body).unwrap()
        );
        http_req(addr, req.as_bytes())
    }

    fn header_val<'a>(head: &'a str, name: &str) -> Option<&'a str> {
        let target = format!("{}:", name.to_ascii_lowercase());
        head.lines()
            .find(|l| l.to_ascii_lowercase().starts_with(&target))
            .and_then(|l| l.split_once(':'))
            .map(|(_, v)| v.trim())
    }

    fn count_json_array_numbers(json: &str, key: &str) -> Option<usize> {
        let needle = format!("\"{key}\":[");
        let start = json.find(&needle)? + needle.len();
        let end = start + json[start..].find(']')?;
        let slice = json[start..end].trim();
        if slice.is_empty() {
            return Some(0);
        }
        let mut count = 0usize;
        for part in slice.split(',') {
            let v: f64 = part.trim().parse().ok()?;
            if !v.is_finite() {
                return None;
            }
            count += 1;
        }
        Some(count)
    }

    let tmp_dir = std::env::temp_dir().join(format!(
        "sacredwaves_r5_wb_reg_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&tmp_dir).unwrap();

    let (tx, rx) = mpsc::channel();
    let srv_dir = tmp_dir.clone();
    std::thread::spawn(move || {
        let _ = serve_workbench_with_hook(0, &srv_dir, true, move |port| {
            let _ = tx.send(port);
        });
    });
    let port = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();

    // Load only Host (no Donor loaded)
    let (h_ana, _) = post_json(
        addr,
        "/api/analyze",
        br#"{"path":"demo:corner1_percussive","slot":"host","max_seconds":0.4}"#,
    );
    assert!(h_ana.starts_with("HTTP/1.1 200 OK"), "got:\n{h_ana}");

    let (h_gp0, _) = http_req(addr, b"GET /api/patch HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(h_gp0.starts_with("HTTP/1.1 200 OK"));
    assert_eq!(header_val(&h_gp0, "X-Active-Patch-Version"), Some("0"));

    // 1. Default POST /api/preview emits X-Layer-Histograms and X-Active-Patch-Version
    let (h_def, _) = post_json(
        addr,
        "/api/preview",
        br#"{"mode":"single","host_id":"host"}"#,
    );
    assert!(h_def.starts_with("HTTP/1.1 200 OK"), "got:\n{h_def}");
    let expose = header_val(&h_def, "Access-Control-Expose-Headers").unwrap();
    assert!(expose.contains("X-Layer-Histograms"), "got: {expose}");
    assert!(expose.contains("X-Active-Patch-Version"), "got: {expose}");
    assert_eq!(header_val(&h_def, "X-Active-Patch-Version"), Some("0"));
    let lh_header = header_val(&h_def, "X-Layer-Histograms").expect("missing X-Layer-Histograms");
    assert_eq!(count_json_array_numbers(lh_header, "tonal"), Some(48));
    assert_eq!(count_json_array_numbers(lh_header, "transients"), Some(48));
    assert_eq!(count_json_array_numbers(lh_header, "dust"), Some(48));
    let default_rms: f64 = header_val(&h_def, "X-Output-Rms-Dbfs")
        .unwrap()
        .parse()
        .unwrap();

    // 2. "mode": "single" + "preset": "body_x_drum_hits" does NOT require Donor or run Chimera
    let (h_guard, b_guard) = post_json(
        addr,
        "/api/preview?telemetry=json",
        br#"{"mode":"single","host_id":"host","preset":"body_x_drum_hits"}"#,
    );
    assert!(
        h_guard.starts_with("HTTP/1.1 200 OK"),
        "single mode + recipe preset failed without donor:\n{h_guard}\n{}",
        String::from_utf8_lossy(&b_guard)
    );
    assert!(header_val(&h_guard, "X-Layer-Histograms").is_some());
    assert_eq!(header_val(&h_guard, "X-Active-Patch-Version"), Some("0"));

    // 3. POST /api/patch updates active_patch used by subsequent POST /api/preview omitting params/preset
    let (h_pp, _) = post_json(addr, "/api/patch", br#"{"output_gain_db":-6.0}"#);
    assert!(h_pp.starts_with("HTTP/1.1 200 OK"));
    assert_eq!(header_val(&h_pp, "X-Active-Patch-Version"), Some("1"));

    let (h_after, _) = post_json(addr, "/api/preview", br#"{"host_id":"host"}"#);
    assert!(h_after.starts_with("HTTP/1.1 200 OK"));
    assert_eq!(header_val(&h_after, "X-Active-Patch-Version"), Some("1"));
    assert!(header_val(&h_after, "X-Layer-Histograms").is_some());
    let patched_rms: f64 = header_val(&h_after, "X-Output-Rms-Dbfs")
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        (patched_rms - (default_rms - 6.0)).abs() < 0.25,
        "subsequent preview did not use -6 dB active_patch: default={default_rms:.2}, patched={patched_rms:.2}"
    );

    let _ = fs::remove_dir_all(&tmp_dir);
}

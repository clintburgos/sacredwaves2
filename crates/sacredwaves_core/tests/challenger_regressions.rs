//! Edge-case regression tests covering silence, short buffers, DC, Nyquist, impulses, cross-rate chimeras, and M4A roundtrips.

use std::f64::consts::PI;
use std::fs;
use std::path::PathBuf;

use sacredwaves_core::audio_io::{
    encode_wav_bytes, load_audio, load_audio_bytes, trim_audio_seconds,
};
use sacredwaves_core::ear_space::erb_from_hz;
use sacredwaves_core::resynth::PhaseCoherentSynthesizer;
use sacredwaves_core::{
    AlignmentMode, AnatomyOperator, AudioBuffer, ChimeraComposer, ChimeraParams,
    CoherentSynthesizer, DefaultChimeraComposer, DefaultMacroExtractor,
    DefaultMorphologyDecomposer, ExportBitDepth, MacroControls, MacroExtractor,
    MorphologyDecomposer, NonlinearParams, PsychoParams, SculptParams, UnifiedAnatomyOperator,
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
            },
            psycho: PsychoParams {
                dissonance_gravity: 3.0,
                roughness_boost: 4.0,
                missing_fundamental: 2.0,
                ..PsychoParams::default()
            },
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
    let Ok(home) = std::env::var("HOME") else {
        return;
    };
    let m4a_path = PathBuf::from(home).join("Music/inspo-clips/chosen/light.m4a");
    if !m4a_path.exists() {
        return;
    }

    let buf_path = load_audio(&m4a_path).expect("load_audio on light.m4a");
    assert_eq!(buf_path.sample_rate, 48_000);
    assert_eq!(buf_path.channels.len(), 2);
    assert!(!buf_path.channels[0].is_empty());
    assert_all_finite(&buf_path, "light_m4a_load_audio");

    let raw_bytes = fs::read(&m4a_path).expect("read light.m4a bytes");
    let buf_bytes =
        load_audio_bytes(&raw_bytes, Some("m4a")).expect("load_audio_bytes on light.m4a");
    assert_eq!(buf_bytes.sample_rate, 48_000);
    assert_eq!(buf_bytes.channels.len(), 2);
    assert_eq!(buf_bytes.channels[0].len(), buf_path.channels[0].len());
    assert_all_finite(&buf_bytes, "light_m4a_load_audio_bytes");

    let slice = trim_audio_seconds(&buf_path, Some(2.0));
    assert_eq!(slice.channels[0].len(), 96_000);

    let dec = DefaultMorphologyDecomposer::new();
    let syn = PhaseCoherentSynthesizer::new();
    let anat = dec
        .decompose(&slice)
        .expect("decompose 2s slice of light.m4a");
    let recon = syn.synthesize(&anat, 1.0);
    assert_eq!(recon.sample_rate, 48_000);
    assert_eq!(recon.channels.len(), 2);
    assert_eq!(recon.channels[0].len(), slice.channels[0].len());
    assert_all_finite(&recon, "light_m4a_2s_e2e_synth");
    assert!(
        buffer_rms(&recon) > 1e-4,
        "synthesized light.m4a unexpectedly silent"
    );
    let db = null_db(&slice, &recon);
    assert!(db < -35.0, "light.m4a 2s identity rebuild null={db:.2} dB");
}

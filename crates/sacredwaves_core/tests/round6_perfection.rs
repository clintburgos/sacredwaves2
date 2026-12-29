//! Black-box Round 6 acceptance and regression tests for DSP, psychoacoustics, JSON merge parity, and the HTTP workbench.

use sacredwaves_core::audio_io::{load_audio, trim_audio_seconds};
use sacredwaves_core::ear_space::hz_from_erb;
use sacredwaves_core::{
    builtin_chimera_recipes, builtin_presets, merge_sculpt_patch_json, AnatomyOperator,
    AudioBuffer, ChimeraComposer, ChimeraParams, CoherentSynthesizer, DefaultChimeraComposer,
    DefaultMacroExtractor, DefaultMorphologyDecomposer, MacroExtractor, MorphologyDecomposer,
    PhaseCoherentSynthesizer, PsychoParams, SculptParams, SoundAnatomy, UnifiedAnatomyOperator,
};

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

fn anatomy_tonal_body_energy(anatomy: &SoundAnatomy) -> f64 {
    anatomy
        .tonal
        .tracks
        .iter()
        .flat_map(|t| t.points.iter())
        .map(|pt| {
            let a = (pt.amp_smooth + pt.amp_drift).max(0.0);
            a * a
        })
        .sum()
}

fn sub_band_tonal_energy(anatomy: &SoundAnatomy, cutoff_hz: f64) -> f64 {
    anatomy
        .tonal
        .tracks
        .iter()
        .flat_map(|t| t.points.iter())
        .filter(|pt| hz_from_erb(pt.erb_smooth + pt.erb_drift) < cutoff_hz)
        .map(|pt| {
            let a = (pt.amp_smooth + pt.amp_drift).max(0.0);
            a * a
        })
        .sum()
}

#[test]
fn body_graft_disjoint_register_preserves_energy_and_zero_is_identity() {
    let dec = DefaultMorphologyDecomposer::new();
    let composer = DefaultChimeraComposer::new();
    let syn = PhaseCoherentSynthesizer::new();

    let host_buf = trim_audio_seconds(&load_audio("demo:corner3").unwrap(), Some(1.0));
    let donor_buf = trim_audio_seconds(&load_audio("demo:corner2").unwrap(), Some(1.0));
    let host_anat = dec.decompose(&host_buf).unwrap();
    let donor_anat = dec.decompose(&donor_buf).unwrap();

    let host_body_anat_e = anatomy_tonal_body_energy(&host_anat);
    let host_body_pcm_e = syn
        .synthesize_params_with_mask(
            &host_anat,
            &SculptParams {
                bypass_ceiling: true,
                ..SculptParams::default()
            },
            sacredwaves_core::LayerMask {
                tonal: true,
                transients: false,
                dust: false,
            },
        )
        .layer_energies[0];

    // body_from_donor = 0.0 -> exact -300 dB identity
    let id_anat = composer
        .compose(&host_anat, &donor_anat, &ChimeraParams::default())
        .unwrap();
    let id_audio = syn.synthesize(&id_anat, 1.0);
    let id_null = null_db(&host_buf, &id_audio);
    assert!(
        id_null <= -299.9,
        "expected -300 dB identity for body_from_donor=0.0, got {id_null:.3} dB"
    );

    // body_from_donor = 1.0 -> disjoint-register Body graft retains >= 25% of Host Body energy
    let graft = ChimeraParams {
        body_from_donor: 1.0,
        ..ChimeraParams::default()
    };
    let grafted_anat = composer.compose(&host_anat, &donor_anat, &graft).unwrap();
    let grafted_body_anat_e = anatomy_tonal_body_energy(&grafted_anat);
    assert!(
        grafted_body_anat_e >= 0.25 * host_body_anat_e,
        "disjoint body graft collapsed anatomical energy: host={host_body_anat_e:.4}, grafted={grafted_body_anat_e:.4}"
    );
    let grafted_body_pcm_e = syn
        .synthesize_params_with_mask(
            &grafted_anat,
            &SculptParams {
                bypass_ceiling: true,
                ..SculptParams::default()
            },
            sacredwaves_core::LayerMask {
                tonal: true,
                transients: false,
                dust: false,
            },
        )
        .layer_energies[0];
    assert!(
        grafted_body_pcm_e >= 0.25 * host_body_pcm_e,
        "disjoint body graft collapsed PCM tonal energy: host={host_body_pcm_e:.4}, grafted={grafted_body_pcm_e:.4}"
    );
}

#[test]
fn missing_fundamental_corner4_preserves_sub_energy_rms_and_headroom() {
    let dec = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();

    let buf = trim_audio_seconds(&load_audio("demo:corner4").unwrap(), Some(1.0));
    let anat = dec.decompose(&buf).unwrap();
    let orig_sub_e = sub_band_tonal_energy(&anat, 100.0);
    assert!(
        orig_sub_e > 1e-3,
        "corner4 must have strong < 100 Hz energy"
    );

    let id_params = SculptParams::default();
    let id_res = syn.synthesize_params(&op.apply(&anat, &id_params), &id_params);
    let id_rms_db = 20.0 * buffer_rms(&id_res.audio).max(1e-15).log10();

    let mf_params = SculptParams {
        psycho: PsychoParams {
            missing_fundamental: 1.0,
            ..PsychoParams::default()
        },
        ..SculptParams::default()
    };
    let mf_anat = op.apply(&anat, &mf_params);
    assert!(mf_anat.tonal.tracks.len() >= anat.tonal.tracks.len());
    let mut sub56_found = false;
    for (orig_tr, mf_tr) in anat.tonal.tracks.iter().zip(mf_anat.tonal.tracks.iter()) {
        for (orig_pt, mf_pt) in orig_tr.points.iter().zip(mf_tr.points.iter()) {
            let hz = hz_from_erb(orig_pt.erb_smooth);
            if hz < 100.0 {
                assert!(
                    mf_pt.amp_smooth >= orig_pt.amp_smooth - 1e-12,
                    "< 100 Hz partial attenuated at {hz:.1} Hz: orig={}, after={}",
                    orig_pt.amp_smooth,
                    mf_pt.amp_smooth
                );
                if hz < 56.0 && orig_pt.amp_smooth > 1e-6 {
                    sub56_found = true;
                    assert!(
                        (mf_pt.amp_smooth - orig_pt.amp_smooth).abs() <= 1e-12,
                        "< 56 Hz fundamental amplitude altered: orig={}, after={}",
                        orig_pt.amp_smooth,
                        mf_pt.amp_smooth
                    );
                }
            }
        }
    }
    assert!(
        sub56_found,
        "expected < 56 Hz fundamental partials in corner4"
    );
    let mf_sub_e = sub_band_tonal_energy(&mf_anat, 100.0);
    assert!(
        mf_sub_e >= orig_sub_e - 1e-12,
        "< 100 Hz physical sub energy attenuated: orig={orig_sub_e:.9}, after={mf_sub_e:.9}"
    );

    let mf_res = syn.synthesize_params(&mf_anat, &mf_params);
    let mf_rms_db = 20.0 * buffer_rms(&mf_res.audio).max(1e-15).log10();
    assert!(
        mf_rms_db >= id_rms_db - 0.25,
        "missing_fundamental dropped RMS below tolerance: id={id_rms_db:.3} dBFS, mf={mf_rms_db:.3} dBFS"
    );

    let pre_peak_dbfs = 20.0 * mf_res.pre_ceiling_peak.max(1e-15).log10();
    assert!(
        pre_peak_dbfs < 1.2,
        "pre_ceiling_peak exceeded +1.2 dBFS: {pre_peak_dbfs:.3} dBFS"
    );
}

#[test]
fn dust_only_zero_tonal_amplitude_reports_zero_drift_volatility() {
    let dec = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let ext = DefaultMacroExtractor::new();

    let buf = trim_audio_seconds(&load_audio("demo:corner2").unwrap(), Some(0.8));
    let anat = dec.decompose(&buf).unwrap();
    let dust_only = SculptParams::from_preset("06_dust_only").unwrap();
    let sculpted = op.apply(&anat, &dust_only);
    let profile = ext.extract_summary(&sculpted);

    assert_eq!(
        profile.drift_volatility, 0.0,
        "expected drift_volatility == 0.0 when tonal_mix == 0.0, got {}",
        profile.drift_volatility
    );
}

#[test]
fn synced_pairs_invariant_and_four_direction_merge_parity_in_core() {
    for spec in builtin_presets() {
        assert_eq!(
            spec.params.macros.sub_lock, spec.params.psycho.sub_clean_strength,
            "preset {} sub_lock != sub_clean_strength",
            spec.slug
        );
        assert_eq!(
            spec.params.macros.blend_clash, spec.params.psycho.dissonance_gravity,
            "preset {} blend_clash != dissonance_gravity",
            spec.slug
        );
    }
    for rec in builtin_chimera_recipes() {
        assert_eq!(
            rec.params.macros.sub_lock, rec.params.psycho.sub_clean_strength,
            "recipe {} sub_lock != sub_clean_strength",
            rec.slug
        );
        assert_eq!(
            rec.params.macros.blend_clash, rec.params.psycho.dissonance_gravity,
            "recipe {} blend_clash != dissonance_gravity",
            rec.slug
        );
    }

    let p7 = SculptParams::from_preset("07_psycho_dissonance_sublock").unwrap();
    assert!((p7.macros.sub_lock - 1.0).abs() < 1e-12);
    assert!((p7.psycho.sub_clean_strength - 1.0).abs() < 1e-12);
    assert!((p7.macros.blend_clash - 0.75).abs() < 1e-12);
    assert!((p7.psycho.dissonance_gravity - 0.75).abs() < 1e-12);

    // Direction 1: only psycho.sub_clean_strength: 0
    let (m1, _) = merge_sculpt_patch_json(
        &p7,
        None,
        r#"{"params":{"psycho":{"sub_clean_strength":0}}}"#,
    )
    .unwrap();
    assert_eq!(m1.macros.sub_lock, 0.0);
    assert_eq!(m1.psycho.sub_clean_strength, 0.0);

    // Direction 2: full patch changing only macros.sub_lock: 0 while psycho.sub_clean_strength remains 1
    let mut full2 = p7.clone();
    full2.macros.sub_lock = 0.0;
    let json2 = format!(
        r#"{{"macros":{{"sub_lock":{},"blend_clash":{}}},"psycho":{{"sub_clean_strength":{},"dissonance_gravity":{}}}}}"#,
        full2.macros.sub_lock,
        full2.macros.blend_clash,
        full2.psycho.sub_clean_strength,
        full2.psycho.dissonance_gravity
    );
    let (m2, _) = merge_sculpt_patch_json(&p7, None, &json2).unwrap();
    assert_eq!(m2.macros.sub_lock, 0.0);
    assert_eq!(m2.psycho.sub_clean_strength, 0.0);

    // Direction 3: only psycho.dissonance_gravity: -0.6
    let (m3, _) = merge_sculpt_patch_json(
        &p7,
        None,
        r#"{"params":{"psycho":{"dissonance_gravity":-0.6}}}"#,
    )
    .unwrap();
    assert!((m3.macros.blend_clash - (-0.6)).abs() < 1e-12);
    assert!((m3.psycho.dissonance_gravity - (-0.6)).abs() < 1e-12);

    // Direction 4: full patch changing only macros.blend_clash: -0.8 while psycho.dissonance_gravity remains 0.75
    let json4 = r#"{"macros":{"sub_lock":1.0,"blend_clash":-0.8},"psycho":{"sub_clean_strength":1.0,"dissonance_gravity":0.75}}"#;
    let (m4, _) = merge_sculpt_patch_json(&p7, None, json4).unwrap();
    assert!((m4.macros.blend_clash - (-0.8)).abs() < 1e-12);
    assert!((m4.psycho.dissonance_gravity - (-0.8)).abs() < 1e-12);
}

#[test]
fn rust_struct_single_field_mutation_symmetry_and_partial_eq() {
    let p7 = SculptParams::from_preset("07_psycho_dissonance_sublock").unwrap();

    // PartialEq ignores internal baseline tracker fields (base_sub_lock, base_dissonance).
    let mut p7_diff_base = p7.clone();
    p7_diff_base.base_sub_lock = 0.25;
    p7_diff_base.base_dissonance = -0.5;
    assert_eq!(p7, p7_diff_base);

    let dec = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();
    let buf = trim_audio_seconds(&load_audio("demo:corner4").unwrap(), Some(0.5));
    let anat = dec.decompose(&buf).unwrap();

    // Sub-bass lock single-field mutation symmetry:
    // Mutating ONLY psycho.sub_clean_strength = 0.0 vs ONLY macros.sub_lock = 0.0
    let mut p_sub_canon = p7.clone();
    p_sub_canon.psycho.sub_clean_strength = 0.0;
    let mut p_sub_alias = p7.clone();
    p_sub_alias.macros.sub_lock = 0.0;
    assert_eq!(p_sub_canon.effective_sub_lock(), 0.0);
    assert_eq!(p_sub_alias.effective_sub_lock(), 0.0);

    let audio_sub_canon = syn
        .synthesize_params(&op.apply(&anat, &p_sub_canon), &p_sub_canon)
        .audio;
    let audio_sub_alias = syn
        .synthesize_params(&op.apply(&anat, &p_sub_alias), &p_sub_alias)
        .audio;
    assert!(
        null_db(&audio_sub_canon, &audio_sub_alias) <= -299.9,
        "expected bit-exact DSP parity for single-field sub_lock vs sub_clean_strength mutation"
    );

    // Dissonance gravity single-field mutation symmetry (-0.6):
    let mut p_diss_alias = p7.clone();
    p_diss_alias.macros.blend_clash = -0.6;
    let mut p_diss_canon = p7.clone();
    p_diss_canon.psycho.dissonance_gravity = -0.6;
    assert!((p_diss_alias.effective_dissonance_gravity() - (-0.6)).abs() < 1e-12);
    assert!((p_diss_canon.effective_dissonance_gravity() - (-0.6)).abs() < 1e-12);

    let audio_diss_alias = syn
        .synthesize_params(&op.apply(&anat, &p_diss_alias), &p_diss_alias)
        .audio;
    let audio_diss_canon = syn
        .synthesize_params(&op.apply(&anat, &p_diss_canon), &p_diss_canon)
        .audio;
    assert!(
        null_db(&audio_diss_alias, &audio_diss_canon) <= -299.9,
        "expected bit-exact DSP parity for single-field blend_clash vs dissonance_gravity = -0.6"
    );

    // Dissonance gravity single-field mutation symmetry (0.0):
    let mut p_zero_canon = p7.clone();
    p_zero_canon.psycho.dissonance_gravity = 0.0;
    let mut p_zero_alias = p7.clone();
    p_zero_alias.macros.blend_clash = 0.0;
    assert_eq!(p_zero_canon.effective_dissonance_gravity(), 0.0);
    assert_eq!(p_zero_alias.effective_dissonance_gravity(), 0.0);

    let audio_zero_canon = syn
        .synthesize_params(&op.apply(&anat, &p_zero_canon), &p_zero_canon)
        .audio;
    let audio_zero_alias = syn
        .synthesize_params(&op.apply(&anat, &p_zero_alias), &p_zero_alias)
        .audio;
    assert!(
        null_db(&audio_zero_canon, &audio_zero_alias) <= -299.9,
        "expected bit-exact DSP parity for single-field dissonance_gravity vs blend_clash = 0.0"
    );
}

#[test]
fn web_app_js_clip_warn_dialog_not_bypassed_by_click_event() {
    let app_js = include_str!("../web/app.js");

    assert!(
        !app_js.contains(r#"addEventListener("click", exportThreeStems)"#),
        "exportThreeStems must not be bound directly to click event"
    );
    assert!(
        !app_js.contains(r#"addEventListener("click", exportThreeStemsZip)"#),
        "exportThreeStemsZip must not be bound directly to click event"
    );
    assert!(
        app_js.contains(r#"addEventListener("click", () => exportThreeStems())"#),
        "expected arrow wrapper for exportThreeStems click handler"
    );
    assert!(
        app_js.contains(r#"addEventListener("click", () => exportThreeStemsZip())"#),
        "expected arrow wrapper for exportThreeStemsZip click handler"
    );

    // Every export guard must require strict `bypassGuard !== true` so an Event object can never bypass it.
    assert_eq!(
        app_js.matches("bypassGuard !== true").count(),
        4,
        "expected strict `bypassGuard !== true` across exportWav (2), exportThreeStems (1), and exportThreeStemsZip (1)"
    );
    assert!(
        !app_js.contains("!bypassGuard"),
        "truthy `!bypassGuard` check can be bypassed by Event objects"
    );
}

#[cfg(feature = "workbench")]
mod http_tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::{mpsc, Mutex};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use sacredwaves_core::audio_io::encode_wav_bytes;
    use sacredwaves_core::workbench_server::serve_workbench_with_hook;
    use sacredwaves_core::ExportBitDepth;

    #[derive(Clone, Debug, PartialEq)]
    enum JsonVal {
        Null,
        Bool(bool),
        Num(f64),
        Str(String),
        Arr(Vec<JsonVal>),
        Obj(BTreeMap<String, JsonVal>),
    }

    impl JsonVal {
        fn as_str(&self) -> Option<&str> {
            match self {
                JsonVal::Str(s) => Some(s),
                _ => None,
            }
        }

        fn as_f64(&self) -> Option<f64> {
            match self {
                JsonVal::Num(n) => Some(*n),
                _ => None,
            }
        }

        fn as_bool(&self) -> Option<bool> {
            match self {
                JsonVal::Bool(b) => Some(*b),
                _ => None,
            }
        }

        fn as_arr(&self) -> Option<&[JsonVal]> {
            match self {
                JsonVal::Arr(a) => Some(a),
                _ => None,
            }
        }

        fn get(&self, key: &str) -> Option<&JsonVal> {
            match self {
                JsonVal::Obj(m) => m.get(key),
                _ => None,
            }
        }
    }

    struct MiniJson<'a> {
        bytes: &'a [u8],
        pos: usize,
    }

    impl<'a> MiniJson<'a> {
        fn parse(src: &'a str) -> Result<JsonVal, String> {
            let mut p = Self {
                bytes: src.as_bytes(),
                pos: 0,
            };
            let v = p.val()?;
            p.ws();
            if p.pos != p.bytes.len() {
                return Err(format!("trailing bytes at {}", p.pos));
            }
            Ok(v)
        }

        fn ws(&mut self) {
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
                self.pos += 1;
            }
        }

        fn val(&mut self) -> Result<JsonVal, String> {
            self.ws();
            let b = *self.bytes.get(self.pos).ok_or("unexpected EOF")?;
            match b {
                b'n' => {
                    self.expect(b"null")?;
                    Ok(JsonVal::Null)
                }
                b't' => {
                    self.expect(b"true")?;
                    Ok(JsonVal::Bool(true))
                }
                b'f' => {
                    self.expect(b"false")?;
                    Ok(JsonVal::Bool(false))
                }
                b'"' => self.str_lit().map(JsonVal::Str),
                b'[' => self.arr(),
                b'{' => self.obj(),
                b'-' | b'0'..=b'9' => self.num(),
                _ => Err(format!("unexpected byte '{}' at {}", b as char, self.pos)),
            }
        }

        fn expect(&mut self, tok: &[u8]) -> Result<(), String> {
            if self.bytes[self.pos..].starts_with(tok) {
                self.pos += tok.len();
                Ok(())
            } else {
                Err(format!("expected token at {}", self.pos))
            }
        }

        fn str_lit(&mut self) -> Result<String, String> {
            self.pos += 1;
            let mut out = String::new();
            while self.pos < self.bytes.len() {
                let b = self.bytes[self.pos];
                self.pos += 1;
                if b == b'"' {
                    return Ok(out);
                }
                if b == b'\\' {
                    let esc = *self.bytes.get(self.pos).ok_or("unterminated escape")?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\x08'),
                        b'f' => out.push('\x0c'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hex = std::str::from_utf8(
                                self.bytes
                                    .get(self.pos..self.pos + 4)
                                    .ok_or("bad unicode escape")?,
                            )
                            .map_err(|e| e.to_string())?;
                            self.pos += 4;
                            let code = u32::from_str_radix(hex, 16).map_err(|e| e.to_string())?;
                            out.push(char::from_u32(code).ok_or("invalid codepoint")?);
                        }
                        other => return Err(format!("unknown escape \\{}", other as char)),
                    }
                } else {
                    let start = self.pos - 1;
                    while self.pos < self.bytes.len()
                        && self.bytes[self.pos] >= 0x80
                        && (self.bytes[self.pos] & 0xC0) == 0x80
                    {
                        self.pos += 1;
                    }
                    let s = std::str::from_utf8(&self.bytes[start..self.pos])
                        .map_err(|e| e.to_string())?;
                    out.push_str(s);
                }
            }
            Err("unterminated string".to_string())
        }

        fn num(&mut self) -> Result<JsonVal, String> {
            let start = self.pos;
            if self.bytes.get(self.pos) == Some(&b'-') {
                self.pos += 1;
            }
            while self.bytes.get(self.pos).is_some_and(|b| {
                b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-')
            }) {
                if matches!(self.bytes[self.pos], b'+' | b'-')
                    && !matches!(self.bytes[self.pos - 1], b'e' | b'E')
                {
                    break;
                }
                self.pos += 1;
            }
            let s = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| e.to_string())?;
            let n = s.parse::<f64>().map_err(|e| e.to_string())?;
            Ok(JsonVal::Num(n))
        }

        fn arr(&mut self) -> Result<JsonVal, String> {
            self.pos += 1;
            let mut items = Vec::new();
            loop {
                self.ws();
                if self.bytes.get(self.pos) == Some(&b']') {
                    self.pos += 1;
                    return Ok(JsonVal::Arr(items));
                }
                items.push(self.val()?);
                self.ws();
                match self.bytes.get(self.pos) {
                    Some(&b',') => self.pos += 1,
                    Some(&b']') => {
                        self.pos += 1;
                        return Ok(JsonVal::Arr(items));
                    }
                    _ => return Err(format!("expected ',' or ']' at {}", self.pos)),
                }
            }
        }

        fn obj(&mut self) -> Result<JsonVal, String> {
            self.pos += 1;
            let mut map = BTreeMap::new();
            loop {
                self.ws();
                if self.bytes.get(self.pos) == Some(&b'}') {
                    self.pos += 1;
                    return Ok(JsonVal::Obj(map));
                }
                if self.bytes.get(self.pos) != Some(&b'"') {
                    return Err(format!("expected string key at {}", self.pos));
                }
                let k = self.str_lit()?;
                self.ws();
                if self.bytes.get(self.pos) != Some(&b':') {
                    return Err(format!("expected ':' at {}", self.pos));
                }
                self.pos += 1;
                let v = self.val()?;
                map.insert(k, v);
                self.ws();
                match self.bytes.get(self.pos) {
                    Some(&b',') => self.pos += 1,
                    Some(&b'}') => {
                        self.pos += 1;
                        return Ok(JsonVal::Obj(map));
                    }
                    _ => return Err(format!("expected ',' or '}}' at {}", self.pos)),
                }
            }
        }
    }

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    struct EnvVarGuard {
        key: &'static str,
        prev: Option<String>,
    }

    impl EnvVarGuard {
        fn set(key: &'static str, val: &Path) -> Self {
            let prev = std::env::var(key).ok();
            std::env::set_var(key, val);
            Self { key, prev }
        }
    }

    impl Drop for EnvVarGuard {
        fn drop(&mut self) {
            match &self.prev {
                Some(v) => std::env::set_var(self.key, v),
                None => std::env::remove_var(self.key),
            }
        }
    }

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(prefix: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "{prefix}_{}_{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn start_server(exports_dir: &Path) -> SocketAddr {
        let (tx, rx) = mpsc::channel();
        let dir = exports_dir.to_path_buf();
        std::thread::spawn(move || {
            let _ = serve_workbench_with_hook(0, &dir, true, move |port| {
                let _ = tx.send(port);
            });
        });
        let port = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        format!("127.0.0.1:{port}").parse().unwrap()
    }

    fn http_raw(addr: SocketAddr, req: &[u8]) -> (String, Vec<u8>) {
        let mut client = TcpStream::connect(addr).unwrap();
        let _ = client.set_read_timeout(Some(Duration::from_secs(30)));
        client.write_all(req).unwrap();
        client.flush().unwrap();
        let mut raw = Vec::new();
        client.read_to_end(&mut raw).unwrap();
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|i| i + 4)
            .unwrap();
        (
            String::from_utf8_lossy(&raw[..split]).to_string(),
            raw[split..].to_vec(),
        )
    }

    fn post_json(addr: SocketAddr, path: &str, body: &str) -> (String, Vec<u8>) {
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        http_raw(addr, req.as_bytes())
    }

    fn get_req(addr: SocketAddr, path: &str) -> (String, Vec<u8>) {
        let req = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n");
        http_raw(addr, req.as_bytes())
    }

    fn header_val<'a>(head: &'a str, name: &str) -> Option<&'a str> {
        let prefix = format!("{}:", name.to_ascii_lowercase());
        head.lines()
            .find(|l| l.to_ascii_lowercase().starts_with(&prefix))
            .and_then(|l| l.split_once(':'))
            .map(|(_, v)| v.trim())
    }

    fn balanced_parens(s: &str) -> bool {
        let mut depth = 0isize;
        for ch in s.chars() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth < 0 {
                        return false;
                    }
                }
                _ => {}
            }
        }
        depth == 0
    }

    #[test]
    fn http_four_direction_merge_parity_and_telemetry() {
        let tmp = TempDirGuard::new("sacredwaves_r6_http_parity");
        let addr = start_server(&tmp.0);

        let (h_a, _) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner4","slot":"host","max_seconds":0.35}"#,
        );
        assert!(h_a.starts_with("HTTP/1.1 200 OK"));

        // Direction 1 & 2 via POST /api/patch over 07_psycho_dissonance_sublock
        let (h_p1, b_p1) = post_json(
            addr,
            "/api/patch",
            r#"{"preset":"07_psycho_dissonance_sublock","params":{"psycho":{"sub_clean_strength":0}}}"#,
        );
        assert!(h_p1.starts_with("HTTP/1.1 200 OK"));
        let j_p1 = MiniJson::parse(std::str::from_utf8(&b_p1).unwrap()).unwrap();
        assert_eq!(
            j_p1.get("macros")
                .and_then(|m| m.get("sub_lock"))
                .and_then(JsonVal::as_f64),
            Some(0.0)
        );
        assert_eq!(
            j_p1.get("psycho")
                .and_then(|p| p.get("sub_clean_strength"))
                .and_then(JsonVal::as_f64),
            Some(0.0)
        );

        let (h_p2, b_p2) = post_json(
            addr,
            "/api/patch",
            r#"{"preset":"07_psycho_dissonance_sublock","params":{"macros":{"sub_lock":0},"psycho":{"sub_clean_strength":1}}}"#,
        );
        assert!(h_p2.starts_with("HTTP/1.1 200 OK"));
        let j_p2 = MiniJson::parse(std::str::from_utf8(&b_p2).unwrap()).unwrap();
        assert_eq!(
            j_p2.get("macros")
                .and_then(|m| m.get("sub_lock"))
                .and_then(JsonVal::as_f64),
            Some(0.0)
        );
        assert_eq!(
            j_p2.get("psycho")
                .and_then(|p| p.get("sub_clean_strength"))
                .and_then(JsonVal::as_f64),
            Some(0.0)
        );

        // Direction 3 & 4 via POST /api/patch
        let (h_p3, b_p3) = post_json(
            addr,
            "/api/patch",
            r#"{"preset":"07_psycho_dissonance_sublock","params":{"psycho":{"dissonance_gravity":-0.6}}}"#,
        );
        assert!(h_p3.starts_with("HTTP/1.1 200 OK"));
        let j_p3 = MiniJson::parse(std::str::from_utf8(&b_p3).unwrap()).unwrap();
        assert!(
            (j_p3
                .get("macros")
                .and_then(|m| m.get("blend_clash"))
                .and_then(JsonVal::as_f64)
                .unwrap()
                - (-0.6))
                .abs()
                < 1e-12
        );
        assert!(
            (j_p3
                .get("psycho")
                .and_then(|p| p.get("dissonance_gravity"))
                .and_then(JsonVal::as_f64)
                .unwrap()
                - (-0.6))
                .abs()
                < 1e-12
        );

        let (h_p4, b_p4) = post_json(
            addr,
            "/api/patch",
            r#"{"preset":"07_psycho_dissonance_sublock","params":{"macros":{"blend_clash":-0.8},"psycho":{"dissonance_gravity":0.75}}}"#,
        );
        assert!(h_p4.starts_with("HTTP/1.1 200 OK"));
        let j_p4 = MiniJson::parse(std::str::from_utf8(&b_p4).unwrap()).unwrap();
        assert!(
            (j_p4
                .get("macros")
                .and_then(|m| m.get("blend_clash"))
                .and_then(JsonVal::as_f64)
                .unwrap()
                - (-0.8))
                .abs()
                < 1e-12
        );
        assert!(
            (j_p4
                .get("psycho")
                .and_then(|p| p.get("dissonance_gravity"))
                .and_then(JsonVal::as_f64)
                .unwrap()
                - (-0.8))
                .abs()
                < 1e-12
        );

        // POST /api/preview?telemetry=json: identical roughness_index & sub_bass_ratio for legacy-only vs canonical-only
        let (_, b_sub_leg) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"host","preset":"07_psycho_dissonance_sublock","params":{"macros":{"sub_lock":0.0}}}"#,
        );
        let (_, b_sub_can) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"host","preset":"07_psycho_dissonance_sublock","params":{"psycho":{"sub_clean_strength":0.0}}}"#,
        );
        let j_sub_leg = MiniJson::parse(std::str::from_utf8(&b_sub_leg).unwrap()).unwrap();
        let j_sub_can = MiniJson::parse(std::str::from_utf8(&b_sub_can).unwrap()).unwrap();
        assert_eq!(
            j_sub_leg
                .get("sculpted_profile")
                .and_then(|p| p.get("sub_bass_ratio"))
                .and_then(JsonVal::as_f64),
            j_sub_can
                .get("sculpted_profile")
                .and_then(|p| p.get("sub_bass_ratio"))
                .and_then(JsonVal::as_f64)
        );

        let (_, b_dis_leg) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"host","preset":"07_psycho_dissonance_sublock","params":{"macros":{"blend_clash":-0.6}}}"#,
        );
        let (_, b_dis_can) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"host","preset":"07_psycho_dissonance_sublock","params":{"psycho":{"dissonance_gravity":-0.6}}}"#,
        );
        let j_dis_leg = MiniJson::parse(std::str::from_utf8(&b_dis_leg).unwrap()).unwrap();
        let j_dis_can = MiniJson::parse(std::str::from_utf8(&b_dis_can).unwrap()).unwrap();
        assert_eq!(
            j_dis_leg
                .get("sculpted_profile")
                .and_then(|p| p.get("roughness_index"))
                .and_then(JsonVal::as_f64),
            j_dis_can
                .get("sculpted_profile")
                .and_then(|p| p.get("roughness_index"))
                .and_then(JsonVal::as_f64)
        );
    }

    #[test]
    fn http_validation_quantized_preview_layer_mask_analyze_sub_cutoff_and_lineage() {
        let tmp = TempDirGuard::new("sacredwaves_r6_http_api");
        let addr = start_server(&tmp.0);

        let (h_a1, b_a1) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.3}"#,
        );
        assert!(h_a1.starts_with("HTTP/1.1 200 OK"));
        let j_a1 = MiniJson::parse(std::str::from_utf8(&b_a1).unwrap()).unwrap();
        assert_eq!(
            j_a1.get("ir_band_energy_histogram")
                .and_then(JsonVal::as_arr)
                .unwrap()
                .len(),
            48
        );
        assert_eq!(
            j_a1.get("profile")
                .and_then(|p| p.get("band_energy_histogram"))
                .and_then(JsonVal::as_arr)
                .unwrap()
                .len(),
            48
        );

        let (h_a2, _) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner2","slot":"donor","max_seconds":0.3}"#,
        );
        assert!(h_a2.starts_with("HTTP/1.1 200 OK"));

        // Strict HTTP 400 validation across all 5 endpoints
        for ep in [
            "/api/preview",
            "/api/export",
            "/api/export-stems",
            "/api/export-stems-zip",
            "/api/bounce",
        ] {
            for bad in [
                r#"{"host_id":"host","unexpected_key":true}"#,
                r#"{"host_id":"host","params":{"output_gain_db":"loud"}}"#,
                r#"{"host_id":"host","bit_depth":8}"#,
                r#"{"host_id":"host","bit_depth":"24f"}"#,
            ] {
                let (h, b) = post_json(addr, ep, bad);
                assert!(
                    h.starts_with("HTTP/1.1 400"),
                    "expected 400 for {ep} {bad}, got {h}: {}",
                    String::from_utf8_lossy(&b)
                );
            }
        }

        // bit_depth: 16, bypass_ceiling: true on boosted audio -> post-quantization X-Output-Peak-Dbfs <= 0.0 matching WAV
        let (h_wav16, b_wav16) = post_json(
            addr,
            "/api/preview",
            r#"{"mode":"single","host_id":"host","bit_depth":16,"params":{"output_gain_db":12.0,"bypass_ceiling":true}}"#,
        );
        assert!(h_wav16.starts_with("HTTP/1.1 200 OK"));
        let hdr_peak: f64 = header_val(&h_wav16, "X-Output-Peak-Dbfs")
            .unwrap()
            .parse()
            .unwrap();
        assert!(hdr_peak <= 0.0, "expected <= 0.0 dBFS, got {hdr_peak}");
        let decoded = sacredwaves_core::audio_io::load_audio_bytes(&b_wav16, Some("wav")).unwrap();
        let wav_peak_dbfs = 20.0 * decoded.peak().max(1e-15).log10();
        assert!(
            (hdr_peak - wav_peak_dbfs).abs() < 0.02,
            "header peak {hdr_peak:.4} != 16-bit WAV peak {wav_peak_dbfs:.4}"
        );

        // POST /api/patch with layer_mask persists to GET /api/patch
        let (h_pm, _) = post_json(
            addr,
            "/api/patch",
            r#"{"layer_mask":{"tonal":true,"transients":false,"dust":true}}"#,
        );
        assert!(h_pm.starts_with("HTTP/1.1 200 OK"));
        let (h_gp, b_gp) = get_req(addr, "/api/patch");
        assert!(h_gp.starts_with("HTTP/1.1 200 OK"));
        let j_gp = MiniJson::parse(std::str::from_utf8(&b_gp).unwrap()).unwrap();
        assert_eq!(
            j_gp.get("layer_mask")
                .and_then(|m| m.get("transients"))
                .and_then(JsonVal::as_bool),
            Some(false)
        );
        assert_eq!(
            j_gp.get("layer_mask")
                .and_then(|m| m.get("dust"))
                .and_then(JsonVal::as_bool),
            Some(true)
        );

        // Reset layer_mask for remaining checks
        let (h_pm_reset, _) = post_json(
            addr,
            "/api/patch",
            r#"{"layer_mask":{"tonal":true,"transients":true,"dust":true}}"#,
        );
        assert!(h_pm_reset.starts_with("HTTP/1.1 200 OK"));

        // sub_clean_cutoff_hz: 60 reflects cutoff in sub_lr_correlation
        let sr = 44_100u32;
        let len = 16_384usize;
        let (left, right): (Vec<f64>, Vec<f64>) = (0..len)
            .map(|n| {
                let t = n as f64 / sr as f64;
                let s80 = 0.5 * (2.0 * std::f64::consts::PI * 80.0 * t).sin();
                (s80, -s80)
            })
            .unzip();
        let st_wav = encode_wav_bytes(
            &AudioBuffer::stereo(sr, left, right),
            ExportBitDepth::Float32,
        )
        .unwrap();
        let up_head = format!(
            "POST /api/upload?slot=sub_test&name=sub_test.wav HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n",
            st_wav.len()
        );
        let mut up_raw = up_head.into_bytes();
        up_raw.extend_from_slice(&st_wav);
        let (h_up, _) = http_raw(addr, &up_raw);
        assert!(h_up.starts_with("HTTP/1.1 200 OK"));

        let (h_c60, b_c60) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"sub_test","params":{"psycho":{"sub_clean_cutoff_hz":60}}}"#,
        );
        assert!(h_c60.starts_with("HTTP/1.1 200 OK"));
        let corr60_hdr: f64 = header_val(&h_c60, "X-Output-Sub-Lr-Corr")
            .unwrap()
            .parse()
            .unwrap();
        let corr60_json = MiniJson::parse(std::str::from_utf8(&b_c60).unwrap())
            .unwrap()
            .get("sculpted_profile")
            .and_then(|p| p.get("sub_lr_correlation"))
            .and_then(JsonVal::as_f64)
            .unwrap();
        let (h_c110, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"sub_test","params":{"psycho":{"sub_clean_cutoff_hz":110}}}"#,
        );
        let corr110_hdr: f64 = header_val(&h_c110, "X-Output-Sub-Lr-Corr")
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            corr60_hdr > 0.8 && (corr60_hdr - corr60_json).abs() < 1e-6 && corr110_hdr < 0.0,
            "sub_lr_correlation did not reflect cutoff=60 vs 110: corr60={corr60_hdr}, corr110={corr110_hdr}"
        );

        // Nested Chimera bounces never produce unmatched '(' or ')' in lineage
        for pass in 1..=6 {
            let target = if pass % 2 == 1 { "host" } else { "donor" };
            let body = format!(
                r#"{{"mode":"chimera","target_slot":"{target}","host_id":"host","donor_id":"donor","label":"04_digital_fracture_nested_chimera_hop_{pass}"}}"#
            );
            let (hb, bb) = post_json(addr, "/api/bounce", &body);
            assert!(hb.starts_with("HTTP/1.1 200 OK"));
            let lin = MiniJson::parse(std::str::from_utf8(&bb).unwrap())
                .unwrap()
                .get("lineage")
                .and_then(JsonVal::as_str)
                .unwrap()
                .to_string();
            assert!(
                balanced_parens(&lin),
                "unmatched parentheses in bounce pass {pass} lineage: {lin}"
            );
        }
    }

    #[test]
    fn http_fixtures_scans_all_new_audio_extensions() {
        let _lock = ENV_LOCK.lock().unwrap();
        let fix_dir = TempDirGuard::new("sacredwaves_r6_fixtures");
        let srv_dir = TempDirGuard::new("sacredwaves_r6_fix_srv");

        let expected_names = [
            "clip_a.aac",
            "clip_b.opus",
            "clip_c.caf",
            "clip_d.ogg",
            "clip_e.mp4",
        ];
        for name in expected_names {
            fs::write(fix_dir.0.join(name), b"stub").unwrap();
        }
        fs::write(fix_dir.0.join("ignore.txt"), b"text").unwrap();

        let _env = EnvVarGuard::set("SACREDWAVES_FIXTURES_DIR", &fix_dir.0);
        let addr = start_server(&srv_dir.0);

        let (head, body) = get_req(addr, "/api/fixtures");
        assert!(head.starts_with("HTTP/1.1 200 OK"));
        let j = MiniJson::parse(std::str::from_utf8(&body).unwrap()).unwrap();
        let labels: Vec<String> = j
            .get("fixtures")
            .and_then(JsonVal::as_arr)
            .unwrap()
            .iter()
            .filter_map(|f| f.get("label").and_then(JsonVal::as_str).map(str::to_string))
            .collect();

        for name in expected_names {
            assert!(
                labels.iter().any(|l| l == name),
                "expected GET /api/fixtures to include {name}, got {labels:?}"
            );
        }
        assert!(!labels.iter().any(|l| l == "ignore.txt"));
    }
}

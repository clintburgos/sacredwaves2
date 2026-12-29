//! Black-box Round 7 acceptance and regression tests covering struct mutation symmetry, squeeze warnings, telemetry parity, bounce undo, and web UI contracts.

use sacredwaves_core::audio_io::{load_audio, trim_audio_seconds};
use sacredwaves_core::{
    collect_sculpt_warnings, AnatomyOperator, AudioBuffer, DefaultMacroExtractor,
    DefaultMorphologyDecomposer, MacroExtractor, MorphologyDecomposer, PhaseCoherentSynthesizer,
    SculptParams, UnifiedAnatomyOperator,
};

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
fn rust_struct_single_field_mutation_symmetry_and_partial_eq() {
    let p7 = SculptParams::from_preset("07_psycho_dissonance_sublock").unwrap();

    let mut p7_diff_base = p7.clone();
    p7_diff_base.base_sub_lock = 0.35;
    p7_diff_base.base_dissonance = -0.45;
    assert_eq!(
        p7, p7_diff_base,
        "PartialEq must ignore internal base_sub_lock/base_dissonance tracker fields"
    );

    let dec = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();
    let buf = trim_audio_seconds(&load_audio("demo:corner4").unwrap(), Some(0.45));
    let anat = dec.decompose(&buf).unwrap();

    let audio_base = syn.synthesize_params(&op.apply(&anat, &p7), &p7).audio;

    // 1. Sub-lock single-field mutation symmetry (0.0)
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
        "single-field sub_clean_strength=0.0 vs sub_lock=0.0 must yield identical DSP output"
    );
    assert!(
        null_db(&audio_base, &audio_sub_alias) > -200.0,
        "mutating only macros.sub_lock=0.0 must change audio relative to preset baseline"
    );

    // 2. Dissonance single-field mutation symmetry (-0.6)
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
        "single-field blend_clash=-0.6 vs dissonance_gravity=-0.6 must yield identical DSP output"
    );
    assert!(
        null_db(&audio_base, &audio_diss_alias) > -200.0,
        "mutating only macros.blend_clash=-0.6 must change audio relative to preset baseline"
    );

    // 3. Dissonance single-field mutation symmetry (0.0)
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
        "single-field dissonance_gravity=0.0 vs blend_clash=0.0 must yield identical DSP output"
    );
}

#[test]
fn collect_sculpt_warnings_reports_hits_squeeze_bypass_and_squeeze_ratio() {
    let mut p = SculptParams::from_preset("industrial").unwrap();
    assert!(p.nonlinear.preserve_transient_crest);
    assert!(
        collect_sculpt_warnings(&p).is_empty(),
        "industrial preset baseline should have no warnings"
    );

    p.nonlinear.hits_squeeze = Some(0.8);
    let warns = collect_sculpt_warnings(&p);
    assert!(
        warns
            .iter()
            .any(|w| w.contains("hits_squeeze override is bypassed")
                && w.contains("--no-bypass-hits-squeeze")),
        "expected hits_squeeze bypass warning, got {warns:?}"
    );

    p.nonlinear.preserve_transient_crest = false;
    assert!(
        collect_sculpt_warnings(&p).is_empty(),
        "clearing preserve_transient_crest should resolve hits_squeeze bypass warning"
    );

    p.nonlinear.squeeze_ratio = 1.0;
    let ratio_warns = collect_sculpt_warnings(&p);
    assert!(
        ratio_warns
            .iter()
            .any(|w| w.contains("squeeze > 0") && w.contains("squeeze_ratio is 1.0:1")),
        "expected squeeze_ratio warning, got {ratio_warns:?}"
    );
}

#[test]
fn default_macro_extractor_zeroes_transient_density_when_hit_punch_zero_or_silent() {
    let dec = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let ext = DefaultMacroExtractor::new();

    let buf = trim_audio_seconds(&load_audio("demo:corner1").unwrap(), Some(0.45));
    let anat = dec.decompose(&buf).unwrap();
    let base_prof = ext.extract_summary(&anat);
    assert!(
        base_prof.transient_density_hz > 0.0,
        "corner1 must contain detectable transient events"
    );

    let mut zero_punch = SculptParams::default();
    zero_punch.macros.hit_punch = 0.0;
    let sculpted = op.apply(&anat, &zero_punch);
    let zero_prof = ext.extract_summary(&sculpted);
    assert_eq!(
        zero_prof.transient_density_hz, 0.0,
        "hit_punch=0.0 must report transient_density_hz == 0.0"
    );

    let mut silent_anat = anat.clone();
    for ev in &mut silent_anat.transients.events {
        ev.local_waveform.fill(0.0);
        ev.band_energies.fill(0.0);
    }
    let silent_prof = ext.extract_summary(&silent_anat);
    assert_eq!(
        silent_prof.transient_density_hz, 0.0,
        "zeroed transient stem events must report transient_density_hz == 0.0"
    );
}

#[test]
fn web_ui_round7_contracts_wcag_warmth_focus_solo_bypass_waveform_and_rehydration() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");
    let app_js = include_str!("../web/app.js");

    // 1. Plain-English clarity & Design Phase mapping (P02, P04, P17)
    assert!(index_html.contains("Diff (Null)"));
    assert!(index_html.contains("Reset all controls to neutral defaults"));
    assert!(app_js.contains("Reset all controls to neutral defaults"));
    assert!(!index_html.contains("exact identity"));
    assert!(!app_js.contains("exact identity"));
    assert!(index_html.contains(
        r#"Keeps deep bass <span id="help-sub-cutoff-label">(&lt;100 Hz)</span> clean, steady, and solid"#
    ));
    assert!(index_html.contains("Smooth (-1) pulls nearby chord tones into warm harmony"));
    assert!(index_html.contains("Bell Dispersion is near 1.00x"));
    assert!(index_html.contains("Blends Host and Donor drum hits (0% = Host hits, 50% = 50/50 mix, 100% = replaces Host hits with Donor hits"));
    assert!(index_html.contains("Blends Host and Donor air/texture (0% = Host texture, 50% = 50/50 mix, 100% = replaces Host texture with Donor texture"));
    assert!(index_html.contains(
        "Lets loud sustained notes breathe extra air and vinyl shimmer into the Dust layer"
    ));
    assert!(index_html.contains(
        "Difference between original and rebuilt sound (-300 dB = bit-for-bit identical)"
    ));
    assert!(index_html.contains(
        "Share of energy held by Body + Hits; more negative dB means less leftover Dust"
    ));
    assert!(index_html.contains(
        "Matches perceived ear loudness between Dry and Wet so volume jumps don't fool your ears"
    ));
    for phase in [
        "Stage 1 [Phase 4]",
        "Stage 2 [Design Phase 1: Macro Lenses]",
        "Stage 3 [Phase 3]",
        "Stage 4 [Phase 2]",
        "Stage 5 [Output]",
    ] {
        assert!(
            index_html.contains(phase),
            "expected Concept Guide phase mapping '{phase}' in index.html"
        );
    }
    assert!(index_html.contains("<kbd>Alt+Arrow</kbd>"));
    assert!(index_html.contains(r#"id="hits-squeeze-warn""#));
    assert!(index_html.contains(r#"id="uncheck-keep-drum-snap-btn""#));
    assert!(index_html.contains(r#"id="paste-patch-error""#));
    assert!(index_html.contains(r#"class="modal-inline-error""#));

    // 2. WCAG contrast, legend [hidden], and 13-inch responsive CSS contracts (P07, P16, P26, P27, P30)
    assert!(style_css.contains(".leg-item[hidden] {\n  display: none !important;\n}"));
    assert!(style_css.contains(".modal-inline-error {"));
    assert!(style_css.contains(".chamber-panel.is-bypassed > .sliders-list > .ceiling-check {"));
    assert!(!style_css.contains("opacity: 0.7;"));
    assert!(style_css.contains("#586d8e"));
    assert!(style_css.contains("#fbbf24"));
    assert!(app_js.contains("#586d8e"));
    assert!(app_js.contains("#fbbf24"));
    assert!(style_css.contains("@media (max-width: 1400px)"));
    assert!(style_css.contains("@media (max-width: 1360px) and (min-width: 1181px)"));
    assert!(style_css.contains("min-width: 180px;"));

    // 3. Warmth linquad curve, Alt+Arrow stepping, Auto blur, solo, bypass, waveform, focus, and rehydration (P06, P07, P10, P16, P19, P26, P28, P30)
    for param in ["warmth_drive", "body_warmth", "hits_warmth", "dust_warmth"] {
        let needle = format!(r#"{param}: {{ type: "linquad", linear: 0.25, uiStep: 0.01 }}"#);
        assert!(
            app_js.contains(&needle),
            "expected linquad warmth curve for {param}"
        );
    }
    assert!(app_js.contains(r#"curve.type === "linquad""#));
    assert!(app_js.contains("ev.altKey || ev.shiftKey"));
    assert!(app_js.contains("const mult = ev.altKey ? 0.1 : 10;"));
    assert!(app_js.contains(r#"editor.placeholder = "Auto""#));
    let inline_edit_start = app_js
        .find("function startInlineEdit(")
        .expect("startInlineEdit in app.js");
    let inline_edit_body = &app_js[inline_edit_start..];
    let inline_edit_end = inline_edit_body
        .find("\n  function ")
        .unwrap_or(inline_edit_body.len());
    let inline_edit_fn = &inline_edit_body[..inline_edit_end];
    assert!(inline_edit_fn.contains("let finished = false;"));
    assert!(inline_edit_fn
        .contains("if (finished || !wrap.isConnected) return;\n      finished = true;"));
    assert!(app_js.contains("if (s.standby) stateEl.textContent = \"Standby\";"));
    assert!(app_js.contains("const prevPitchUnit = state.pitchUnit;"));
    assert!(app_js.contains("is bypassed — un-bypass"));
    assert!(app_js.contains("state.pendingAnalyses > 0"));
    assert!(app_js.contains("dBuf.numberOfChannels"));
    assert!(app_js.contains("midY + amp * (h * 0.48)"));
    assert!(app_js.contains("els.pastePatchDialog?.open && els.pastePatchError"));
    assert!(app_js.contains("wasSingleMode: !wasChimera"));
    assert!(app_js.contains("json.cleared === true || json.loaded === false"));
    assert!(app_js.contains("fetchInitialSlots()"));
    assert!(app_js.contains("driftCents(dp.mean_erb_centroid, dp.drift_volatility)"));
    assert!(app_js.contains(r#"parts.push("--sub-clean-cutoff""#));
    assert!(app_js.contains("uncheckKeepDrumSnapBtn"));
}

#[cfg(feature = "workbench")]
mod workbench_and_cli_tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::{mpsc, OnceLock};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use sacredwaves_core::workbench_server::serve_workbench_with_hook;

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

    fn sacredwaves_bin() -> PathBuf {
        static BIN: OnceLock<PathBuf> = OnceLock::new();
        BIN.get_or_init(|| {
            if let Some(p) = option_env!("CARGO_BIN_EXE_sacredwaves") {
                return PathBuf::from(p);
            }
            let current_exe = std::env::current_exe().expect("current_exe");
            let profile_dir = current_exe
                .parent()
                .and_then(|p| p.parent())
                .expect("target profile dir");
            let candidate =
                profile_dir.join(format!("sacredwaves{}", std::env::consts::EXE_SUFFIX));
            let is_release = profile_dir
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s == "release");
            let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .and_then(Path::parent)
                .expect("workspace root");
            let mut cmd = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
            cmd.current_dir(workspace_root)
                .args(["build", "--quiet", "--bin", "sacredwaves"]);
            if is_release {
                cmd.arg("--release");
            }
            let status = cmd.status().expect("build sacredwaves binary");
            assert!(status.success(), "cargo build --bin sacredwaves failed");
            assert!(
                candidate.is_file(),
                "expected sacredwaves binary at {}",
                candidate.display()
            );
            candidate
        })
        .clone()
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

    fn extract_48_hist(arr: &[JsonVal]) -> Vec<f64> {
        assert_eq!(arr.len(), 48, "expected 48 ERB histogram bands");
        arr.iter()
            .map(|v| {
                let n = v.as_f64().expect("finite number in histogram");
                assert!(n.is_finite() && n >= 0.0, "invalid histogram bin {n}");
                n
            })
            .collect()
    }

    #[test]
    fn cli_industrial_hits_squeeze_bypass_and_no_bypass_behavior() {
        let bin = sacredwaves_bin();
        let tmp = TempDirGuard::new("sacredwaves_r7_cli_hits");
        let run = |name: &str, extra_args: &[&str]| -> (JsonVal, String) {
            let wav = tmp.0.join(format!("{name}.wav"));
            let mut args = vec![
                "sculpt",
                "demo:corner1",
                "--max-seconds",
                "0.35",
                "--preset",
                "industrial",
                "--json",
                "-o",
                wav.to_str().unwrap(),
            ];
            args.extend_from_slice(extra_args);
            let out = Command::new(&bin).args(&args).output().unwrap();
            assert!(
                out.status.success(),
                "CLI sculpt ({name}) failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let parsed = MiniJson::parse(std::str::from_utf8(&out.stdout).unwrap()).unwrap();
            let stderr = String::from_utf8_lossy(&out.stderr).to_string();
            (parsed, stderr)
        };

        // 1. Baseline industrial preset preserves transient crest
        let (j_base, _) = run("base", &[]);
        assert_eq!(
            j_base
                .get("params")
                .and_then(|p| p.get("nonlinear"))
                .and_then(|n| n.get("preserve_transient_crest"))
                .and_then(JsonVal::as_bool),
            Some(true)
        );
        let base_hits_e = j_base
            .get("layer_energies")
            .and_then(JsonVal::as_arr)
            .unwrap()[1]
            .as_f64()
            .unwrap();
        assert!(base_hits_e > 1e-4, "expected measurable hits energy");

        // 2. Explicit --bypass-hits-squeeze alongside --hits-squeeze emits warning and skips squeeze
        let (j_bypass, stderr_bypass) = run(
            "bypass",
            &["--hits-squeeze", "0.8", "--bypass-hits-squeeze"],
        );
        assert_eq!(
            j_bypass
                .get("params")
                .and_then(|p| p.get("nonlinear"))
                .and_then(|n| n.get("preserve_transient_crest"))
                .and_then(JsonVal::as_bool),
            Some(true)
        );
        let bypass_warns = j_bypass.get("warnings").and_then(JsonVal::as_arr).unwrap();
        assert!(
            bypass_warns.iter().any(|w| {
                w.as_str()
                    .is_some_and(|s| s.contains("hits_squeeze override is bypassed"))
            }),
            "expected hits_squeeze warning in JSON warnings: {bypass_warns:?}"
        );
        assert!(
            stderr_bypass.contains("hits_squeeze override is bypassed"),
            "expected hits_squeeze warning on stderr: {stderr_bypass}"
        );
        let bypass_hits_e = j_bypass
            .get("layer_energies")
            .and_then(JsonVal::as_arr)
            .unwrap()[1]
            .as_f64()
            .unwrap();
        assert!(
            (bypass_hits_e - base_hits_e).abs() <= 1e-6,
            "bypassed hits_squeeze should keep hits energy unchanged: base={base_hits_e}, bypass={bypass_hits_e}"
        );

        // 3. --hits-squeeze without --bypass-hits-squeeze auto-clears preserve_transient_crest and squeezes hits
        let (j_auto, stderr_auto) = run("auto", &["--hits-squeeze", "0.8"]);
        assert_eq!(
            j_auto
                .get("params")
                .and_then(|p| p.get("nonlinear"))
                .and_then(|n| n.get("preserve_transient_crest"))
                .and_then(JsonVal::as_bool),
            Some(false)
        );
        let auto_warns = j_auto.get("warnings").and_then(JsonVal::as_arr).unwrap();
        assert!(
            !auto_warns.iter().any(|w| {
                w.as_str()
                    .is_some_and(|s| s.contains("hits_squeeze override is bypassed"))
            }),
            "unexpected hits_squeeze bypass warning when auto-cleared: {auto_warns:?}"
        );
        assert!(!stderr_auto.contains("hits_squeeze override is bypassed"));
        let auto_hits_e = j_auto
            .get("layer_energies")
            .and_then(JsonVal::as_arr)
            .unwrap()[1]
            .as_f64()
            .unwrap();
        assert!(
            (auto_hits_e - base_hits_e).abs() > 0.05 * base_hits_e,
            "expected hits energy to squeeze (change under dynamic compression + makeup) when auto-cleared: base={base_hits_e}, auto={auto_hits_e}"
        );

        // 4. Explicit --no-bypass-hits-squeeze clears preserve_transient_crest and matches auto-clear squeeze
        let (j_nobypass, stderr_nobypass) = run(
            "nobypass",
            &["--hits-squeeze", "0.8", "--no-bypass-hits-squeeze"],
        );
        assert_eq!(
            j_nobypass
                .get("params")
                .and_then(|p| p.get("nonlinear"))
                .and_then(|n| n.get("preserve_transient_crest"))
                .and_then(JsonVal::as_bool),
            Some(false)
        );
        assert!(!stderr_nobypass.contains("hits_squeeze override is bypassed"));
        let nobypass_hits_e = j_nobypass
            .get("layer_energies")
            .and_then(JsonVal::as_arr)
            .unwrap()[1]
            .as_f64()
            .unwrap();
        assert!(
            (nobypass_hits_e - auto_hits_e).abs() <= 1e-6
                && (nobypass_hits_e - base_hits_e).abs() > 0.05 * base_hits_e,
            "expected --no-bypass-hits-squeeze to match squeezed hits energy: base={base_hits_e}, auto={auto_hits_e}, nobypass={nobypass_hits_e}"
        );
    }

    #[test]
    fn http_preview_telemetry_roughness_and_zero_transient_density() {
        let tmp = TempDirGuard::new("sacredwaves_r7_http_preview_tel");
        let addr = start_server(&tmp.0);

        let (h_a, _) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.35}"#,
        );
        assert!(h_a.starts_with("HTTP/1.1 200 OK"));

        let (h_def, b_def) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"host"}"#,
        );
        assert!(h_def.starts_with("HTTP/1.1 200 OK"));
        let j_def = MiniJson::parse(std::str::from_utf8(&b_def).unwrap()).unwrap();
        let def_prof = j_def.get("sculpted_profile").unwrap();
        let def_rough = def_prof
            .get("roughness_index")
            .and_then(JsonVal::as_f64)
            .unwrap();
        assert!(def_rough.is_finite() && def_rough >= 0.0);
        let def_td = def_prof
            .get("transient_density_hz")
            .and_then(JsonVal::as_f64)
            .unwrap();
        assert!(
            def_td > 0.0,
            "expected positive transient_density_hz on corner1"
        );

        // hit_punch = 0.0 -> transient_density_hz == 0.0
        let (h_hp0, b_hp0) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"host","params":{"macros":{"hit_punch":0.0}}}"#,
        );
        assert!(h_hp0.starts_with("HTTP/1.1 200 OK"));
        let j_hp0 = MiniJson::parse(std::str::from_utf8(&b_hp0).unwrap()).unwrap();
        let hp0_prof = j_hp0.get("sculpted_profile").unwrap();
        assert!(hp0_prof
            .get("roughness_index")
            .and_then(JsonVal::as_f64)
            .is_some());
        assert_eq!(
            hp0_prof
                .get("transient_density_hz")
                .and_then(JsonVal::as_f64),
            Some(0.0)
        );

        // Silent transient stem (layer_mask.transients = false) -> transient_density_hz == 0.0
        let (h_mask, b_mask) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"host","layer_mask":{"tonal":true,"transients":false,"dust":true}}"#,
        );
        assert!(h_mask.starts_with("HTTP/1.1 200 OK"));
        let j_mask = MiniJson::parse(std::str::from_utf8(&b_mask).unwrap()).unwrap();
        let mask_prof = j_mask.get("sculpted_profile").unwrap();
        assert!(mask_prof
            .get("roughness_index")
            .and_then(JsonVal::as_f64)
            .is_some());
        assert_eq!(
            mask_prof
                .get("transient_density_hz")
                .and_then(JsonVal::as_f64),
            Some(0.0)
        );
    }

    #[test]
    fn cli_analyze_json_and_http_analyze_parity_pcm_and_fast() {
        let bin = sacredwaves_bin();
        let tmp = TempDirGuard::new("sacredwaves_r7_analyze_parity");
        let addr = start_server(&tmp.0);

        let (h_http, b_http) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.35}"#,
        );
        assert!(h_http.starts_with("HTTP/1.1 200 OK"));
        let j_http = MiniJson::parse(std::str::from_utf8(&b_http).unwrap()).unwrap();
        assert_eq!(
            j_http
                .get("profile")
                .and_then(|p| p.get("sub_cutoff_hz"))
                .and_then(JsonVal::as_f64),
            Some(100.0)
        );
        let http_lh = j_http.get("layer_histograms").unwrap();
        let http_tonal = extract_48_hist(http_lh.get("tonal").and_then(JsonVal::as_arr).unwrap());
        let http_trans =
            extract_48_hist(http_lh.get("transients").and_then(JsonVal::as_arr).unwrap());
        let http_dust = extract_48_hist(http_lh.get("dust").and_then(JsonVal::as_arr).unwrap());
        let http_ir_hist = extract_48_hist(
            j_http
                .get("ir_band_energy_histogram")
                .and_then(JsonVal::as_arr)
                .unwrap(),
        );

        // 1. Default PCM mode: sacredwaves analyze demo:corner1 --max-seconds 0.35 --json
        let out_pcm = Command::new(&bin)
            .args(["analyze", "demo:corner1", "--max-seconds", "0.35", "--json"])
            .output()
            .unwrap();
        assert!(
            out_pcm.status.success(),
            "CLI analyze PCM failed: {}",
            String::from_utf8_lossy(&out_pcm.stderr)
        );
        let j_pcm = MiniJson::parse(std::str::from_utf8(&out_pcm.stdout).unwrap()).unwrap();
        assert_eq!(
            j_pcm
                .get("profile")
                .and_then(|p| p.get("sub_cutoff_hz"))
                .and_then(JsonVal::as_f64),
            Some(100.0)
        );
        let pcm_lh = j_pcm.get("layer_histograms").unwrap();
        let pcm_tonal = extract_48_hist(pcm_lh.get("tonal").and_then(JsonVal::as_arr).unwrap());
        let pcm_trans =
            extract_48_hist(pcm_lh.get("transients").and_then(JsonVal::as_arr).unwrap());
        let pcm_dust = extract_48_hist(pcm_lh.get("dust").and_then(JsonVal::as_arr).unwrap());
        let pcm_total_sum: f64 = pcm_tonal.iter().chain(&pcm_trans).chain(&pcm_dust).sum();
        assert!(
            (pcm_total_sum - 1.0).abs() < 1e-4,
            "PCM layer_histograms sum should normalize to 1.0, got {pcm_total_sum}"
        );
        let cli_ir_hist = extract_48_hist(
            j_pcm
                .get("profile")
                .and_then(|p| p.get("band_energy_histogram"))
                .and_then(JsonVal::as_arr)
                .unwrap(),
        );
        for (a, b) in cli_ir_hist.iter().zip(&http_ir_hist) {
            assert!(
                (a - b).abs() < 1e-5,
                "CLI vs HTTP IR band_energy_histogram mismatch: {a} vs {b}"
            );
        }

        // 2. --fast IR mode: sacredwaves analyze demo:corner1 --max-seconds 0.35 --fast --json
        let out_fast = Command::new(&bin)
            .args([
                "analyze",
                "demo:corner1",
                "--max-seconds",
                "0.35",
                "--fast",
                "--json",
            ])
            .output()
            .unwrap();
        assert!(
            out_fast.status.success(),
            "CLI analyze --fast failed: {}",
            String::from_utf8_lossy(&out_fast.stderr)
        );
        let j_fast = MiniJson::parse(std::str::from_utf8(&out_fast.stdout).unwrap()).unwrap();
        assert_eq!(
            j_fast
                .get("profile")
                .and_then(|p| p.get("sub_cutoff_hz"))
                .and_then(JsonVal::as_f64),
            Some(100.0)
        );
        let fast_lh = j_fast.get("layer_histograms").unwrap();
        let fast_tonal = extract_48_hist(fast_lh.get("tonal").and_then(JsonVal::as_arr).unwrap());
        let fast_trans =
            extract_48_hist(fast_lh.get("transients").and_then(JsonVal::as_arr).unwrap());
        let fast_dust = extract_48_hist(fast_lh.get("dust").and_then(JsonVal::as_arr).unwrap());

        for (layer, cli_vec, http_vec) in [
            ("tonal", &fast_tonal, &http_tonal),
            ("transients", &fast_trans, &http_trans),
            ("dust", &fast_dust, &http_dust),
        ] {
            for (band, (a, b)) in cli_vec.iter().zip(http_vec).enumerate() {
                assert!(
                    (a - b).abs() < 1e-5,
                    "CLI --fast vs HTTP /api/analyze {layer}[{band}] mismatch: {a} vs {b}"
                );
            }
        }
    }

    #[test]
    fn http_bounce_empty_donor_undo_clears_and_get_slots_rehydrates() {
        let tmp = TempDirGuard::new("sacredwaves_r7_bounce_undo");
        let addr = start_server(&tmp.0);

        let (h_a, _) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.35}"#,
        );
        assert!(h_a.starts_with("HTTP/1.1 200 OK"));

        // Verify GET /api/slots initially contains only host with full telemetry
        let (h_s0, b_s0) = get_req(addr, "/api/slots");
        assert!(h_s0.starts_with("HTTP/1.1 200 OK"));
        let j_s0 = MiniJson::parse(std::str::from_utf8(&b_s0).unwrap()).unwrap();
        let slots0 = j_s0.get("slots").and_then(JsonVal::as_arr).unwrap();
        assert_eq!(slots0.len(), 1);
        assert_eq!(slots0[0].get("id").and_then(JsonVal::as_str), Some("host"));
        assert_eq!(
            slots0[0]
                .get("profile")
                .and_then(|p| p.get("sub_cutoff_hz"))
                .and_then(JsonVal::as_f64),
            Some(100.0)
        );
        assert!(slots0[0].get("layer_histograms").is_some());
        assert_eq!(
            slots0[0].get("can_undo").and_then(JsonVal::as_bool),
            Some(false)
        );

        // Bounce onto empty donor slot
        let (h_b, b_b) = post_json(
            addr,
            "/api/bounce",
            r#"{"mode":"single","target_slot":"donor","host_id":"host","label":"Sculpt (+3.0 st)"}"#,
        );
        assert!(h_b.starts_with("HTTP/1.1 200 OK"));
        let j_b = MiniJson::parse(std::str::from_utf8(&b_b).unwrap()).unwrap();
        assert_eq!(j_b.get("id").and_then(JsonVal::as_str), Some("donor"));
        assert_eq!(j_b.get("can_undo").and_then(JsonVal::as_bool), Some(true));
        assert_eq!(j_b.get("undo_depth").and_then(JsonVal::as_f64), Some(1.0));

        // GET /api/slots exposes both donor and host with full rehydration telemetry
        let (h_s1, b_s1) = get_req(addr, "/api/slots");
        assert!(h_s1.starts_with("HTTP/1.1 200 OK"));
        let j_s1 = MiniJson::parse(std::str::from_utf8(&b_s1).unwrap()).unwrap();
        let slots1 = j_s1.get("slots").and_then(JsonVal::as_arr).unwrap();
        assert_eq!(slots1.len(), 2);
        let donor_rehydrated = slots1
            .iter()
            .find(|s| s.get("id").and_then(JsonVal::as_str) == Some("donor"))
            .expect("donor slot in GET /api/slots");
        assert_eq!(
            donor_rehydrated.get("lineage").and_then(JsonVal::as_str),
            Some("Sculpt (+3.0 st)")
        );
        assert_eq!(
            donor_rehydrated.get("can_undo").and_then(JsonVal::as_bool),
            Some(true)
        );
        assert!(donor_rehydrated.get("band_center_hz").is_some());
        assert!(donor_rehydrated.get("ir_band_energy_histogram").is_some());
        assert!(donor_rehydrated.get("layer_histograms").is_some());
        assert!(donor_rehydrated
            .get("profile")
            .and_then(|p| p.get("band_energy_histogram"))
            .is_some());

        // Undo bounce on donor clears the previously empty slot cleanly
        let (h_u, b_u) = post_json(addr, "/api/undo-bounce", r#"{"slot":"donor"}"#);
        assert!(h_u.starts_with("HTTP/1.1 200 OK"));
        let j_u = MiniJson::parse(std::str::from_utf8(&b_u).unwrap()).unwrap();
        assert_eq!(j_u.get("cleared").and_then(JsonVal::as_bool), Some(true));
        assert_eq!(j_u.get("loaded").and_then(JsonVal::as_bool), Some(false));
        assert_eq!(j_u.get("slot").and_then(JsonVal::as_str), Some("donor"));
        assert_eq!(j_u.get("undo_depth").and_then(JsonVal::as_f64), Some(0.0));
        assert_eq!(j_u.get("can_undo").and_then(JsonVal::as_bool), Some(false));

        // GET /api/slots confirms donor is removed
        let (h_s2, b_s2) = get_req(addr, "/api/slots");
        assert!(h_s2.starts_with("HTTP/1.1 200 OK"));
        let j_s2 = MiniJson::parse(std::str::from_utf8(&b_s2).unwrap()).unwrap();
        let slots2 = j_s2.get("slots").and_then(JsonVal::as_arr).unwrap();
        assert_eq!(slots2.len(), 1);
        assert_eq!(slots2[0].get("id").and_then(JsonVal::as_str), Some("host"));

        // Second undo on cleared donor returns 400 Bad Request
        let (h_u2, _) = post_json(addr, "/api/undo-bounce", r#"{"slot":"donor"}"#);
        assert!(h_u2.starts_with("HTTP/1.1 400"));
    }
}

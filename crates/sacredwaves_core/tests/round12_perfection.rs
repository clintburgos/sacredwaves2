//! Black-box Round 12 acceptance and regression tests covering unified PCM telemetry parity, bidirectional patch sync, absolute export paths, plain-English presets and UI, and README contracts.

use sacredwaves_core::presets::{builtin_presets, find_preset};

#[test]
fn presets_round12_plain_english_titles_and_descriptions() {
    let glass = find_preset("02_inharmonic_glass_bell").expect("02_inharmonic_glass_bell preset");
    assert_eq!(glass.name, "Shimmering Glass Bell");

    for query in [
        "Shimmering Glass Bell",
        "Inharmonic Glass Bell",
        "Inharmonic Glass Bell (Stretched Overtones)",
        "glass_bell",
    ] {
        let found = find_preset(query).expect("preset query must resolve");
        assert_eq!(found.slug, "02_inharmonic_glass_bell");
    }

    let p06 = find_preset("06_dust_only").expect("06_dust_only");
    assert!(p06.description.contains("at full natural level"));
    let p06b = find_preset("06b_hits_only").expect("06b_hits_only");
    assert!(p06b.description.contains("at full natural level"));

    let p13 = find_preset("13_vhs_wobble_pad").expect("13_vhs_wobble_pad");
    assert!(p13.description.contains("warm worn-cassette saturation"));

    let p15 = find_preset("15_mpc12_crunch").expect("15_mpc12_crunch");
    assert!(p15.description.contains("thick dusty drum-sampler grit"));

    let p16 = find_preset("16_industrial_techno_punch").expect("16_industrial_techno_punch");
    assert!(p16
        .description
        .to_ascii_lowercase()
        .contains("heavy distorted drum slam"));

    for p in builtin_presets() {
        let desc_lc = p.description.to_ascii_lowercase();
        for jargon in [
            "even + odd harmonics",
            "odd-harmonic",
            "even-order",
            "unity gain",
        ] {
            assert!(
                !desc_lc.contains(jargon),
                "preset {} still contains jargon '{jargon}': {}",
                p.slug,
                p.description
            );
        }
    }
}

#[test]
fn web_ui_and_readme_round12_contracts() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");
    let app_js = include_str!("../web/app.js");
    let readme = include_str!("../../../README.md");

    // 1. index.html Round 12 contracts (P02, P26)
    for needle in [
        "Body · <i class=\"swatch swatch-hits-layer\"></i>Hits · <i class=\"swatch swatch-dust-layer\"></i>Dust (solid = Sculpted, dashed = Input)",
        r#"<label for="s-warmth_asymmetry">Warmth Bias</label>"#,
        r#"<span class="s-val-text">0.00 Pure Tape</span>"#,
        r#"Dusty Lo-Fi ↔ Pure Tape ↔ Tube Bite: Center (0) gives smooth, balanced tape warmth. Sliding left (-1) tilts the wave for thick, dusty lo-fi warmth; sliding right (+1) tilts the opposite side for punchy, forward tube bite (adds rich asymmetric warmth either way<span class="cli-hint">; CLI: <span class="nowrap">--warmth-bias</span> · JSON: nonlinear.warmth_asymmetry</span>)."#,
        "across each ear-tuned frequency band",
        "each ear-tuned frequency band",
        "How fast Tones and Dust bounce back to full volume after each drum hit (20–500 ms)",
        "safe speaker and headphone volume",
    ] {
        assert!(
            index_html.contains(needle),
            "expected Round 12 string in index.html: {needle}"
        );
    }
    for forbidden in [
        "per ERB band",
        "each ERB band",
        "Release recovery time constant",
        "attenuated safe DAC level",
        "odd-harmonic",
        "even-order",
    ] {
        assert!(
            !index_html.contains(forbidden),
            "stale jargon '{forbidden}' must not appear in index.html"
        );
    }

    // 2. style.css Round 12 contracts (P07, P21)
    assert!(!style_css.contains("opacity: 0.7;"));
    for needle in [
        "#m-post-null.is-stale {",
        ".s-val:disabled,\n.slider-row.is-modified .s-val:disabled,\n.chimera-panel.is-inactive .slider-row.is-modified .s-val,\n.chimera-panel.is-inactive .chimera-controls-body .s-val {",
        "opacity: 0.75;",
    ] {
        assert!(
            style_css.contains(needle),
            "expected Round 12 CSS rule in style.css: {needle}"
        );
    }

    // 3. app.js Round 12 contracts (P02, P07, P21, P25, P26)
    // Hover readout refresh after renderPreview() and fetchLayerHistogramsTelemetry()
    let render_start = app_js
        .find("async function renderPreview(")
        .expect("renderPreview in app.js");
    let render_end = app_js[render_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - render_start);
    let render_fn = &app_js[render_start..render_start + render_end];
    let draw_pos = render_fn
        .find("drawHistogram();")
        .expect("drawHistogram() in renderPreview");
    let hover_pos = render_fn
        .find("if (state.hoverIndex !== null) updateReadoutForIndex(state.hoverIndex);")
        .expect("updateReadoutForIndex after drawHistogram() in renderPreview");
    assert!(
        hover_pos > draw_pos,
        "hover readout refresh must run after drawHistogram() in renderPreview()"
    );
    assert!(render_fn.contains(
        "const bitDepth = hasAudioContextSupport() || isCeilingEffectivelyBypassed() ? 32 : 16;"
    ));
    assert!(render_fn.contains("sync_patch: wantsSyncPatch"));

    // Dashed Input baseline overlays in 3-Layer Split
    let layers_start = app_js
        .find("function drawLayersSpectrumView(")
        .expect("drawLayersSpectrumView in app.js");
    let layers_end = app_js[layers_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - layers_start);
    let layers_fn = &app_js[layers_start..layers_start + layers_end];
    assert!(layers_fn.contains("state.hostLayerHistograms"));
    assert!(layers_fn.contains("ctx.setLineDash(dashed ? [4, 3] : [])"));
    assert!(layers_fn.contains("rgba(56, 189, 248, 0.45)"));
    assert!(layers_fn.contains("rgba(251, 191, 36, 0.45)"));
    assert!(layers_fn.contains("rgba(52, 211, 153, 0.45)"));

    // Stale #m-post-null indicator
    let stale_start = app_js
        .find("function markGainStripStale(")
        .expect("markGainStripStale in app.js");
    let stale_end = app_js[stale_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - stale_start);
    let stale_fn = &app_js[stale_start..stale_start + stale_end];
    assert!(
        stale_fn.contains(r#"els.mPostNull.textContent = "Stale — re-render required";"#)
            && stale_fn.contains(r#"els.mPostNull.classList.add("is-stale");"#)
    );

    // sanitizeSlotFilenameHint in buildCliCommand(), copyJsonPatch() #export-status, single startup pullServerPatch
    let cli_start = app_js
        .find("function buildCliCommand(")
        .expect("buildCliCommand in app.js");
    let cli_end = app_js[cli_start..]
        .find("\n  async function ")
        .unwrap_or(app_js.len() - cli_start);
    let cli_fn = &app_js[cli_start..cli_start + cli_end];
    assert!(cli_fn.contains(r#"slotSavedWavFilename("host")"#));
    assert!(cli_fn.contains(r#"slotSavedWavFilename("donor")"#));

    let copy_json_start = app_js
        .find("async function copyJsonPatch(")
        .expect("copyJsonPatch in app.js");
    let copy_json_end = app_js[copy_json_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - copy_json_start);
    let copy_json_fn = &app_js[copy_json_start..copy_json_start + copy_json_end];
    assert!(copy_json_fn
        .contains(r#"els.cliToolsStatus.textContent = "Copied JSON patch to clipboard";"#));

    // Only 2 pullServerPatch({ onlyIfNewer: true, silent: true }) calls: 1 in focus handler, 1 in loadInitialData()
    assert_eq!(
        app_js
            .matches("pullServerPatch({ onlyIfNewer: true, silent: true });")
            .count(),
        2,
        "expected single startup pullServerPatch plus window focus listener"
    );

    // Bypassed checkbox guards & resetSingleSliderRow bypassed reminder
    assert!(app_js.contains("Stage 5 is bypassed — un-bypass Stage 5 to hear ceiling changes"));
    assert!(app_js.contains("Stage 4 is bypassed — un-bypass Stage 4 to hear drum snap changes"));
    let reset_row_start = app_js
        .find("function resetSingleSliderRow(")
        .expect("resetSingleSliderRow in app.js");
    let reset_row_end = app_js[reset_row_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - reset_row_start);
    let reset_row_fn = &app_js[reset_row_start..reset_row_start + reset_row_end];
    assert!(reset_row_fn.contains(
        "`${baseMsg} (${stageLabel} is bypassed — un-bypass ${stageLabel} to hear changes)`"
    ));

    // Plain-English Warmth Bias readouts
    for needle in [
        r#"warmth_asymmetry: (val = 0) => (val <= -0.0005 ? "Dusty Lo-Fi" : val >= 0.0005 ? "Tube Bite" : "Pure Tape")"#,
        r#"return "0.00 Pure Tape";"#,
        r#"? `+${fmtFixed(a, resolvedDef)} Tube Bite` : `${fmtFixed(a, resolvedDef)} Dusty Lo-Fi`"#,
    ] {
        assert!(
            app_js.contains(needle),
            "expected Round 12 warmth_asymmetry contract in app.js: {needle}"
        );
    }

    // 4. README.md Round 12 contracts (P01 prebuilt-first clone snippet + P11/P26 time_domain_pcm docs)
    let install_sh_pos = readme
        .find("./scripts/install.sh")
        .expect("./scripts/install.sh in README.md");
    let build_src_pos = readme
        .find("#### Build from Source")
        .expect("Build from Source heading in README.md");
    let rustc_pos = readme
        .find("rustc --version")
        .expect("rustc --version under Build from Source in README.md");
    assert!(
        install_sh_pos < build_src_pos && build_src_pos < rustc_pos,
        "local clone ./scripts/install.sh must come BEFORE rustc --version under Build from Source"
    );
    assert!(
        readme.contains(r#""energy_estimator": "time_domain_pcm""#)
            && readme.contains(r#""ir_profile""#)
            && readme.contains(r#""ir_band_energy_histogram""#)
            && readme.contains(r#""ir_layer_histograms""#)
    );
}

#[cfg(feature = "workbench")]
mod workbench_tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use sacredwaves_core::workbench_server::serve_workbench_with_hook;
    use sacredwaves_core::{save_wav, AudioBuffer, ExportBitDepth};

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

    struct RelDirGuard(PathBuf);

    impl Drop for RelDirGuard {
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

    fn header_val<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
        let needle = name.to_ascii_lowercase();
        headers.lines().find_map(|line| {
            let (k, v) = line.split_once(':')?;
            if k.trim().to_ascii_lowercase() == needle {
                Some(v.trim())
            } else {
                None
            }
        })
    }

    fn f64_vec(arr: &[JsonVal]) -> Vec<f64> {
        arr.iter().map(|v| v.as_f64().unwrap()).collect()
    }

    fn assert_analyze_matches_identity_preview(addr: SocketAddr, slot: &str, ana: &JsonVal) {
        assert_eq!(
            ana.get("energy_estimator").and_then(JsonVal::as_str),
            Some("time_domain_pcm")
        );
        assert!(ana.get("ir_profile").is_some());
        assert!(ana.get("ir_band_energy_histogram").is_some());
        assert!(ana.get("ir_layer_histograms").is_some());

        let preview_body = format!(r#"{{"mode":"single","host_id":"{slot}"}}"#);
        let (h_prev, b_prev) = post_json(addr, "/api/preview?telemetry=json", &preview_body);
        assert!(h_prev.starts_with("HTTP/1.1 200 OK"));
        let prev = MiniJson::parse(std::str::from_utf8(&b_prev).unwrap()).unwrap();

        let ana_prof = ana.get("profile").unwrap();
        let prev_prof = prev.get("sculpted_profile").unwrap();
        let prev_ratios = prev
            .get("sculpted_ratios")
            .and_then(JsonVal::as_arr)
            .unwrap();

        assert!(
            (ana_prof
                .get("tonal_energy_ratio")
                .and_then(JsonVal::as_f64)
                .unwrap()
                - prev_ratios[0].as_f64().unwrap())
            .abs()
                < 1e-9
        );
        assert!(
            (ana_prof
                .get("transient_energy_ratio")
                .and_then(JsonVal::as_f64)
                .unwrap()
                - prev_ratios[1].as_f64().unwrap())
            .abs()
                < 1e-9
        );
        assert!(
            (ana_prof
                .get("dust_energy_ratio")
                .and_then(JsonVal::as_f64)
                .unwrap()
                - prev_ratios[2].as_f64().unwrap())
            .abs()
                < 1e-9
        );
        assert!(
            (ana_prof
                .get("sub_bass_ratio")
                .and_then(JsonVal::as_f64)
                .unwrap()
                - prev_prof
                    .get("sub_bass_ratio")
                    .and_then(JsonVal::as_f64)
                    .unwrap())
            .abs()
                < 1e-9
        );
        assert!(
            (ana_prof
                .get("mean_erb_centroid")
                .and_then(JsonVal::as_f64)
                .unwrap()
                - prev_prof
                    .get("centroid_erb")
                    .and_then(JsonVal::as_f64)
                    .unwrap())
            .abs()
                < 1e-9
        );
        assert!(
            (ana_prof
                .get("spectral_spread_erb")
                .and_then(JsonVal::as_f64)
                .unwrap()
                - prev_prof
                    .get("spread_erb")
                    .and_then(JsonVal::as_f64)
                    .unwrap())
            .abs()
                < 1e-9
        );

        let ana_hist = f64_vec(
            ana_prof
                .get("band_energy_histogram")
                .and_then(JsonVal::as_arr)
                .unwrap(),
        );
        let prev_hist = f64_vec(
            prev.get("sculpted_histogram")
                .and_then(JsonVal::as_arr)
                .unwrap(),
        );
        assert_eq!(ana_hist.len(), 48);
        assert_eq!(prev_hist.len(), 48);
        for (idx, (a, b)) in ana_hist.iter().zip(&prev_hist).enumerate() {
            assert!(
                (a - b).abs() < 1e-9,
                "band_energy_histogram[{idx}] mismatch on {slot}: {a} vs {b}"
            );
        }

        let ana_lh = ana.get("layer_histograms").unwrap();
        let prev_lh = prev.get("layer_histograms").unwrap();
        for layer in ["tonal", "transients", "dust"] {
            let a_v = f64_vec(ana_lh.get(layer).and_then(JsonVal::as_arr).unwrap());
            let p_v = f64_vec(prev_lh.get(layer).and_then(JsonVal::as_arr).unwrap());
            assert_eq!(a_v.len(), 48);
            assert_eq!(p_v.len(), 48);
            for (idx, (a, b)) in a_v.iter().zip(&p_v).enumerate() {
                assert!(
                    (a - b).abs() < 1e-9,
                    "layer_histograms.{layer}[{idx}] mismatch on {slot}: {a} vs {b}"
                );
            }
        }

        // Mathematical consistency: sub_bass_ratio matches <100 Hz fraction of band_energy_histogram
        let hz_arr = f64_vec(ana.get("band_center_hz").and_then(JsonVal::as_arr).unwrap());
        let total: f64 = ana_hist.iter().sum();
        let sub_sum: f64 = ana_hist
            .iter()
            .zip(&hz_arr)
            .filter(|(_, &hz)| hz < 100.0)
            .map(|(&e, _)| e)
            .sum();
        let expected_sub = if total > 1e-18 { sub_sum / total } else { 0.0 };
        let got_sub = ana_prof
            .get("sub_bass_ratio")
            .and_then(JsonVal::as_f64)
            .unwrap();
        assert!(
            (got_sub - expected_sub).abs() < 1e-9,
            "sub_bass_ratio ({got_sub}) != histogram <100 Hz ratio ({expected_sub})"
        );
    }

    #[test]
    fn http_analyze_vs_identity_preview_pcm_parity_math_and_hot_clip() {
        let tmp = TempDirGuard::new("sacredwaves_r12_pcm_parity");
        let addr = start_server(&tmp.0);

        // 1. Standard clip (demo:corner1)
        let (h_a, b_a) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.35}"#,
        );
        assert!(h_a.starts_with("HTTP/1.1 200 OK"));
        let ana = MiniJson::parse(std::str::from_utf8(&b_a).unwrap()).unwrap();
        assert_analyze_matches_identity_preview(addr, "host", &ana);

        // 2. Hot (>0 dBFS) 32-bit float WAV verifying bypass_ceiling=false parity
        let sr = 44_100u32;
        let len = sr as usize / 2;
        let samples: Vec<f64> = (0..len)
            .map(|i| {
                let t = i as f64 / sr as f64;
                1.5 * ((2.0 * std::f64::consts::PI * 65.0 * t).sin()
                    + 0.4 * (2.0 * std::f64::consts::PI * 440.0 * t).sin())
            })
            .collect();
        let hot_path = tmp.0.join("hot_peak.wav");
        save_wav(
            &hot_path,
            &AudioBuffer::mono(sr, samples),
            ExportBitDepth::Float32,
        )
        .unwrap();
        let hot_req = format!(
            r#"{{"path":"{}","slot":"hot_host"}}"#,
            hot_path.to_str().unwrap().replace('\\', "\\\\")
        );
        let (h_hot, b_hot) = post_json(addr, "/api/analyze", &hot_req);
        assert!(h_hot.starts_with("HTTP/1.1 200 OK"));
        let ana_hot = MiniJson::parse(std::str::from_utf8(&b_hot).unwrap()).unwrap();
        assert_analyze_matches_identity_preview(addr, "hot_host", &ana_hot);
    }

    #[test]
    fn http_bidirectional_patch_sync_isolation_and_fresh_version() {
        let tmp = TempDirGuard::new("sacredwaves_r12_patch_sync");
        let addr = start_server(&tmp.0);

        // 1. Fresh server starts at X-Active-Patch-Version: 0
        let (h_p0, b_p0) = get_req(addr, "/api/patch");
        assert!(h_p0.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(header_val(&h_p0, "X-Active-Patch-Version"), Some("0"));
        let j_p0 = MiniJson::parse(std::str::from_utf8(&b_p0).unwrap()).unwrap();
        assert_eq!(
            j_p0.get("output_gain_db").and_then(JsonVal::as_f64),
            Some(0.0)
        );

        assert!(post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.25}"#
        )
        .0
        .starts_with("HTTP/1.1 200 OK"));
        assert!(post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"p25_host","max_seconds":0.25}"#
        )
        .0
        .starts_with("HTTP/1.1 200 OK"));

        // 2. Preview on isolated slot without sync_patch (or sync_patch: false) does NOT mutate /api/patch
        let (h_iso, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"p25_host","params":{"output_gain_db":-5.0}}"#,
        );
        assert!(h_iso.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(header_val(&h_iso, "X-Active-Patch-Version"), Some("0"));

        let (h_iso2, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"host","sync_patch":false,"params":{"output_gain_db":-5.0}}"#,
        );
        assert!(h_iso2.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(header_val(&h_iso2, "X-Active-Patch-Version"), Some("0"));

        // 3. Invalid non-bool sync_patch yields 400
        let (h_bad, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"host","sync_patch":"yes"}"#,
        );
        assert!(h_bad.starts_with("HTTP/1.1 400"));

        // 4. Preview with sync_patch: true updates /api/patch and increments X-Active-Patch-Version
        let (h_sync, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"host","sync_patch":true,"params":{"output_gain_db":-3.25},"solo_tonal":true}"#,
        );
        assert!(h_sync.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(header_val(&h_sync, "X-Active-Patch-Version"), Some("1"));

        let (h_p1, b_p1) = get_req(addr, "/api/patch");
        assert!(h_p1.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(header_val(&h_p1, "X-Active-Patch-Version"), Some("1"));
        let j_p1 = MiniJson::parse(std::str::from_utf8(&b_p1).unwrap()).unwrap();
        assert_eq!(
            j_p1.get("output_gain_db").and_then(JsonVal::as_f64),
            Some(-3.25)
        );
        assert_eq!(
            j_p1.get("layer_mask")
                .and_then(|m| m.get("tonal"))
                .and_then(|v| match v {
                    JsonVal::Bool(b) => Some(*b),
                    _ => None,
                }),
            Some(true)
        );

        // 5. Concurrent POST /api/patch must never be clobbered by an overlapping sync_patch preview
        let preview_body = r#"{"mode":"single","host_id":"host","sync_patch":true,"params":{"output_gain_db":-2.0,"macros":{"time_stretch":1.75}}}"#;
        let preview_req = format!(
            "POST /api/preview?telemetry=json HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{preview_body}",
            preview_body.len()
        );
        let mut preview_client = TcpStream::connect(addr).unwrap();
        let _ = preview_client.set_read_timeout(Some(Duration::from_secs(30)));
        preview_client.write_all(preview_req.as_bytes()).unwrap();
        preview_client.flush().unwrap();

        let (h_p2, _) = post_json(addr, "/api/patch", r#"{"params":{"output_gain_db":-7.0}}"#);
        assert!(h_p2.starts_with("HTTP/1.1 200 OK"));
        let v_patch: u64 = header_val(&h_p2, "X-Active-Patch-Version")
            .unwrap()
            .parse()
            .unwrap();

        let mut raw_prev = Vec::new();
        preview_client.read_to_end(&mut raw_prev).unwrap();
        let split = raw_prev
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|i| i + 4)
            .unwrap();
        let h_prev_conc = String::from_utf8_lossy(&raw_prev[..split]).to_string();
        assert!(h_prev_conc.starts_with("HTTP/1.1 200 OK"));
        let v_prev: u64 = header_val(&h_prev_conc, "X-Active-Patch-Version")
            .unwrap()
            .parse()
            .unwrap();

        let (h_final, b_final) = get_req(addr, "/api/patch");
        assert!(h_final.starts_with("HTTP/1.1 200 OK"));
        let j_final = MiniJson::parse(std::str::from_utf8(&b_final).unwrap()).unwrap();
        let final_gain = j_final.get("output_gain_db").and_then(JsonVal::as_f64);
        if v_prev <= v_patch {
            assert_eq!(
                final_gain,
                Some(-7.0),
                "concurrent POST /api/patch (v={v_patch}) must not be overwritten by overlapping sync_patch preview (v={v_prev})"
            );
        } else {
            assert_eq!(
                final_gain,
                Some(-2.0),
                "sequentially later sync_patch preview (v={v_prev} > v={v_patch}) must match active patch"
            );
        }
    }

    #[test]
    fn http_relative_exports_dir_yields_absolute_export_paths() {
        let rel = PathBuf::from(format!(
            "target/r12_rel_exports_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _guard = RelDirGuard(rel.clone());
        let addr = start_server(&rel);

        assert!(post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.2}"#
        )
        .0
        .starts_with("HTTP/1.1 200 OK"));

        let (h_exp, b_exp) = post_json(
            addr,
            "/api/export",
            r#"{"mode":"single","host_id":"host","bit_depth":24,"filename":"rel_abs.wav"}"#,
        );
        assert!(h_exp.starts_with("HTTP/1.1 200 OK"));
        let j_exp = MiniJson::parse(std::str::from_utf8(&b_exp).unwrap()).unwrap();
        let exported_path = j_exp
            .get("exported_path")
            .and_then(JsonVal::as_str)
            .unwrap();
        let sidecar_path = j_exp
            .get("sidecar_json_path")
            .and_then(JsonVal::as_str)
            .unwrap();
        assert!(
            Path::new(exported_path).is_absolute() && Path::new(exported_path).is_file(),
            "expected existing absolute exported_path, got: {exported_path}"
        );
        assert!(
            Path::new(sidecar_path).is_absolute() && Path::new(sidecar_path).is_file(),
            "expected existing absolute sidecar_json_path, got: {sidecar_path}"
        );
    }
}

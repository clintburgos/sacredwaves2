//! Black-box Round 27 acceptance and regression tests covering Windows JSON path escaping, hits-warmth warnings, video-only MP4/ffmpeg decode errors, README nesting docs, canonical HTTP JSON, 3-arg psychoacoustics parity, dual-ellipsis lineage truncation, Web UI contracts, and stdin Node behavioral harnesses.

#![warn(missing_docs)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use sacredwaves_core::audio_io::load_audio_bytes;
use sacredwaves_core::nonlinear_chamber::collect_sculpt_warnings;
use sacredwaves_core::psychoacoustics::apply_psychoacoustics;
use sacredwaves_core::{
    load_audio, trim_audio_seconds, AnatomyOperator, DefaultMorphologyDecomposer,
    MorphologyDecomposer, PsychoParams, SculptError, SculptParams, SoundAnatomy,
    UnifiedAnatomyOperator,
};

#[derive(Clone, Debug, PartialEq)]
enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(std::collections::BTreeMap<String, JsonVal>),
}

impl JsonVal {
    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s),
            _ => None,
        }
    }

    #[cfg(feature = "workbench")]
    fn as_f64(&self) -> Option<f64> {
        match self {
            JsonVal::Num(n) => Some(*n),
            _ => None,
        }
    }

    #[cfg(feature = "workbench")]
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
                let s =
                    std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| e.to_string())?;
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
        while self
            .bytes
            .get(self.pos)
            .is_some_and(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'))
        {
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
        let mut map = std::collections::BTreeMap::new();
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

fn assert_anatomy_eq(a: &SoundAnatomy, b: &SoundAnatomy) {
    assert_eq!(a.sample_rate, b.sample_rate);
    assert_eq!(a.num_channels, b.num_channels);
    assert_eq!(a.total_samples, b.total_samples);
    assert_eq!(a.tonal.tracks.len(), b.tonal.tracks.len());
    for (ta, tb) in a.tonal.tracks.iter().zip(b.tonal.tracks.iter()) {
        assert_eq!(ta.id, tb.id);
        assert_eq!(ta.channel, tb.channel);
        assert_eq!(ta.points.len(), tb.points.len());
        for (pa, pb) in ta.points.iter().zip(tb.points.iter()) {
            assert_eq!(pa.frame, pb.frame);
            assert!((pa.erb_smooth - pb.erb_smooth).abs() < 1e-12);
            assert!((pa.erb_drift - pb.erb_drift).abs() < 1e-12);
            assert!((pa.amp_smooth - pb.amp_smooth).abs() < 1e-12);
            assert!((pa.amp_drift - pb.amp_drift).abs() < 1e-12);
            assert!((pa.inst_phase - pb.inst_phase).abs() < 1e-12);
        }
    }
    assert_eq!(a.transients.events.len(), b.transients.events.len());
    assert_eq!(a.dust.band_envelopes.len(), b.dust.band_envelopes.len());
    for (ca, cb) in a
        .dust
        .band_envelopes
        .iter()
        .zip(b.dust.band_envelopes.iter())
    {
        assert_eq!(ca, cb);
    }
    assert_eq!(a.tonal_warmth, b.tonal_warmth);
    assert_eq!(a.transient_warmth, b.transient_warmth);
    assert_eq!(a.dust_warmth, b.dust_warmth);
}

#[test]
fn round27_round8_windows_json_path_escaping() {
    let r8 = include_str!("round8_perfection.rs");
    assert!(
        r8.contains("missing_path.to_string_lossy().replace('\\\\', \"\\\\\\\\\")"),
        "round8_perfection.rs must escape Windows backslashes for missing_path"
    );
    assert!(
        r8.contains("wav_path.to_string_lossy().replace('\\\\', \"\\\\\\\\\")"),
        "round8_perfection.rs must escape Windows backslashes for wav_path"
    );

    let win_path = r"C:\Users\runneradmin\AppData\Local\Temp\missing.wav";
    let payload = format!(
        r#"{{"path":"{}","slot":"host"}}"#,
        win_path.replace('\\', "\\\\")
    );
    let parsed = MiniJson::parse(&payload).expect("escaped Windows path payload must parse");
    assert_eq!(parsed.get("path").and_then(JsonVal::as_str), Some(win_path));
    assert_eq!(parsed.get("slot").and_then(JsonVal::as_str), Some("host"));
}

#[test]
fn round27_collect_sculpt_warnings_hits_warmth_with_and_without_keep_drum_snap() {
    let mut with_snap = SculptParams::default();
    with_snap.nonlinear.transient_nonlinear = 0.0;
    with_snap.nonlinear.hits_warmth = Some(1.5);
    with_snap.nonlinear.preserve_transient_crest = true;
    let w_snap = collect_sculpt_warnings(&with_snap);
    assert_eq!(
        w_snap,
        vec![
            "Hits Warmth Override (--hits-warmth) > 0 overrides Hits FX Mix (--hits-fx) = 0 while Keep Drum Snap (--bypass-hits-squeeze) is enabled; clear Hits Warmth Override for dry Hits"
        ]
    );

    let mut without_snap = SculptParams::default();
    without_snap.nonlinear.transient_nonlinear = 0.0;
    without_snap.nonlinear.hits_warmth = Some(1.5);
    without_snap.nonlinear.preserve_transient_crest = false;
    let w_no_snap = collect_sculpt_warnings(&without_snap);
    assert_eq!(
        w_no_snap,
        vec![
            "Hits Warmth Override (--hits-warmth) > 0 overrides Hits FX Mix (--hits-fx) = 0; clear Hits Warmth Override for dry Hits"
        ]
    );
    assert!(!w_no_snap[0].contains("while Keep Drum Snap"));

    for hw in [None, Some(0.0)] {
        for snap in [false, true] {
            let mut p = SculptParams::default();
            p.nonlinear.transient_nonlinear = 0.0;
            p.nonlinear.hits_warmth = hw;
            p.nonlinear.preserve_transient_crest = snap;
            let w = collect_sculpt_warnings(&p);
            assert!(
                w.is_empty(),
                "expected no warnings for hits_warmth={hw:?}, snap={snap}: {w:?}"
            );
        }
    }

    for msg in w_snap.iter().chain(w_no_snap.iter()) {
        for raw in [
            "preserve_transient_crest",
            "transient_nonlinear",
            "squeeze_ratio",
            "hits_warmth",
        ] {
            assert!(
                !msg.contains(raw),
                "warning must not leak raw field '{raw}': {msg}"
            );
        }
    }
}

#[test]
fn round27_audio_io_invalid_mp4_single_ext_list_and_ffmpeg_error() {
    let ffmpeg_available = Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success());

    let empty_err =
        load_audio_bytes(b"", Some("mp4")).expect_err("empty .mp4 slice must fail decode");
    assert!(
        matches!(empty_err, SculptError::InvalidAudio(_)),
        "expected SculptError::InvalidAudio for empty slice, got {empty_err:?}"
    );

    let cases: [&[u8]; 2] = [
        b"not-a-valid-mp4-container",
        b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom",
    ];
    for bytes in cases {
        let err =
            load_audio_bytes(bytes, Some("mp4")).expect_err("invalid .mp4 bytes must fail decode");
        let msg = match err {
            SculptError::Decode(m) => m,
            other => panic!("expected SculptError::Decode, got {other:?}"),
        };
        assert_eq!(
            msg.matches(".wav").count(),
            1,
            "expected single unified 11-extension list (.wav once) in: {msg}"
        );
        assert_eq!(
            msg.matches(".opus").count(),
            1,
            "expected single unified 11-extension list (.opus once) in: {msg}"
        );
        if ffmpeg_available {
            assert!(
                !msg.contains("or install ffmpeg"),
                "must not suggest 'or install ffmpeg' when ffmpeg ran on host: {msg}"
            );
        }
    }
}

#[test]
fn round27_readme_post_api_analyze_profile_sub_lr_correlation() {
    let readme = include_str!("../../../README.md");
    let analyze_line = readme
        .lines()
        .find(|line| line.contains("**`POST /api/analyze` Request"))
        .expect("README.md must document POST /api/analyze Request");

    assert!(
        analyze_line.contains("`profile.sub_lr_correlation` / `ir_profile.sub_lr_correlation`,"),
        "POST /api/analyze line must document nested profile.sub_lr_correlation / ir_profile.sub_lr_correlation: {analyze_line}"
    );
    assert!(
        !analyze_line.contains(" `sub_lr_correlation`,"),
        "POST /api/analyze line must not list top-level `sub_lr_correlation`: {analyze_line}"
    );
    for required in [
        "`tonal_plus_transient_capture_db`",
        "`band_lr_correlation`",
        "`band_lr_energy_weights`",
    ] {
        assert!(
            analyze_line.contains(required),
            "POST /api/analyze line must retain {required}: {analyze_line}"
        );
    }
}

#[test]
fn round27_apply_psychoacoustics_3arg_and_unified_operator_parity() {
    let raw_audio = load_audio("demo:corner4").expect("load demo:corner4");
    let clip = trim_audio_seconds(&raw_audio, Some(0.25));
    let anatomy = DefaultMorphologyDecomposer::new()
        .decompose(&clip)
        .expect("decompose demo:corner4");
    let op = UnifiedAnatomyOperator::new();

    for extreme in [false, true] {
        let psycho = PsychoParams {
            dissonance_gravity: 1.4,
            roughness_boost: 0.35,
            sub_clean_cutoff_hz: 110.0,
            sub_clean_strength: 0.75,
            missing_fundamental: 0.5,
            sub_mono_fold: true,
        };
        let direct = apply_psychoacoustics(&anatomy, &psycho, extreme);

        let canonical_params = SculptParams {
            extreme_physics: extreme,
            psycho: psycho.clone(),
            ..Default::default()
        };
        let via_op_canonical = op.apply(&anatomy, &canonical_params);
        assert_anatomy_eq(&direct, &via_op_canonical);

        let mut legacy_params = SculptParams {
            extreme_physics: extreme,
            ..Default::default()
        };
        legacy_params.macros.sub_lock = 0.75;
        legacy_params.macros.blend_clash = 1.4;
        legacy_params.psycho.roughness_boost = 0.35;
        legacy_params.psycho.sub_clean_cutoff_hz = 110.0;
        legacy_params.psycho.missing_fundamental = 0.5;
        legacy_params.psycho.sub_mono_fold = true;
        let via_op_legacy = op.apply(&anatomy, &legacy_params);
        assert_anatomy_eq(&direct, &via_op_legacy);
    }
}

#[test]
fn round27_web_html_and_css_contracts() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");

    // 1. Sub-Bass Lock and Chord Smooth <-> Clash help strings
    assert!(
        index_html.contains(
            r#"id="help-sub_lock_unified">Keeps deep bass <span id="help-sub-cutoff-label">(&lt;100 Hz)</span> clean, steady, and solid even during heavy chord or lo-fi edits<span class="cli-hint"> (CLI: <span class="nowrap">--sub-lock</span> / <span class="nowrap">--sub-clean</span> · JSON: psycho.sub_clean_strength)</span>.</p>"#
        ),
        "#help-sub_lock_unified must include canonical JSON key psycho.sub_clean_strength"
    );
    assert!(
        index_html.contains(r#"<span class="cli-hint"> (Dissonance Gravity · CLI: <span class="nowrap">--dissonance</span> / <span class="nowrap">--blend-clash</span> · JSON: psycho.dissonance_gravity)</span>.</p>"#),
        "#help-clash_unified must include canonical JSON key psycho.dissonance_gravity"
    );

    // 2. Concept Guide JSON Patch Field Names mapping all 4 fields
    let concepts_start = index_html
        .find(r#"<div id="panel-concepts-tab""#)
        .expect("Concept Guide tab panel");
    let concepts_end = index_html[concepts_start..]
        .find("</dialog>")
        .map(|off| concepts_start + off)
        .expect("closing dialog tag after Concept Guide");
    let concepts_slice = &index_html[concepts_start..concepts_end];
    for expected in [
        "JSON Patch Field Names",
        "<code>psycho.sub_clean_strength</code>",
        "<code>psycho.dissonance_gravity</code>",
        "<code>macros.tone_body_tilt</code>",
        "<code>nonlinear.warmth_asymmetry</code>",
    ] {
        assert!(
            concepts_slice.contains(expected),
            "Concept Guide must contain {expected}"
        );
    }

    // 3. Zero forbidden DSP jargon in web/index.html
    for forbidden in ["Plomp-Levelt", "CDF", "Stochastic Grit", "Asymmetry"] {
        assert!(
            !index_html.contains(forbidden),
            "web/index.html must not contain forbidden DSP jargon '{forbidden}'"
        );
    }

    // 4. .bc-item and .ob-step wrapping each step + arrow
    assert_eq!(
        index_html.matches(r#"<span class="bc-item">"#).count(),
        5,
        "expected 5 .bc-item wrappers in .signal-breadcrumb"
    );
    assert_eq!(
        index_html.matches(r#"<span class="ob-step">"#).count(),
        3,
        "expected 3 .ob-step wrappers in #onboarding-banner"
    );

    // 5. CSS rules for .bc-item, .ob-step, and @media (max-width: 900px) .export-group / #export-filename
    assert!(
        style_css
            .contains(".bc-item,\n.ob-step {\n  display: inline-flex;\n  align-items: center;")
            || (style_css.contains(".bc-item,") && style_css.contains("display: inline-flex;")),
        "style.css must style .bc-item and .ob-step as inline-flex"
    );
    let m900_idx = style_css
        .find("@media (max-width: 900px) {")
        .expect("standalone @media (max-width: 900px) block");
    let m820_idx = style_css
        .find("@media (max-width: 820px) {")
        .expect("@media (max-width: 820px) block");
    let m760_idx = style_css
        .find("@media (max-width: 760px) {")
        .expect("@media (max-width: 760px) block");
    let m900_slice = &style_css[m900_idx..m820_idx];
    assert!(
        m900_slice.contains(".export-group {")
            && m900_slice.contains("flex: 1 1 100%;")
            && m900_slice.contains("flex-wrap: nowrap;")
            && m900_slice.contains("#export-filename {"),
        "standalone @media (max-width: 900px) must lay out .export-group and #export-filename on one row: {m900_slice}"
    );
    let m820_slice = &style_css[m820_idx..m760_idx];
    assert!(
        !m820_slice.contains(".export-group"),
        "@media (max-width: 820px) must not wrap .export-group: {m820_slice}"
    );

    // 6. Per-slot Undo A/B tooltips omit (Shift+U), while global #undo-bounce-btn retains it
    assert!(
        index_html.contains(
            r#"id="host-undo-bounce-btn" class="btn btn-ghost btn-compact" disabled hidden title="Restore previous Slot A Host audio before last Slot A bounce""#
        ),
        "#host-undo-bounce-btn tooltip must match and omit (Shift+U)"
    );
    assert!(
        index_html.contains(
            r#"id="donor-undo-bounce-btn" class="btn btn-ghost btn-compact" disabled hidden title="Restore previous Slot B Donor audio before last Slot B bounce""#
        ),
        "#donor-undo-bounce-btn tooltip must match and omit (Shift+U)"
    );
    assert!(
        index_html.contains(
            r#"id="undo-bounce-btn" class="btn btn-ghost btn-compact" disabled title="Restore previous slot audio before last bounce (Shift+U)""#
        ),
        "#undo-bounce-btn must retain (Shift+U) tooltip"
    );
}

#[test]
fn round27_web_ui_node_stdin_behavioral_tests() {
    let node_ver = Command::new("node").arg("--version").output();
    let Ok(ver) = node_ver else {
        return;
    };
    if !ver.status.success() {
        return;
    }

    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let js_check = Command::new("node")
        .args(["--check", "web/app.js"])
        .current_dir(manifest_dir)
        .output()
        .expect("run node --check");
    assert!(
        js_check.status.success(),
        "node --check web/app.js failed: {}",
        String::from_utf8_lossy(&js_check.stderr)
    );

    let harness = r#"
const fs = require('fs');
const vm = require('vm');
const assert = require('assert');

const html = fs.readFileSync('web/index.html', 'utf8');
const rawAppJs = fs.readFileSync('web/app.js', 'utf8');

class FakeClassList {
  constructor() { this._set = new Set(); }
  add(...xs) { xs.forEach((x) => this._set.add(x)); }
  remove(...xs) { xs.forEach((x) => this._set.delete(x)); }
  toggle(x, force) {
    if (force === undefined) {
      if (this._set.has(x)) { this._set.delete(x); return false; }
      this._set.add(x); return true;
    }
    if (force) this._set.add(x); else this._set.delete(x);
    return Boolean(force);
  }
  contains(x) { return this._set.has(x); }
}

function makeCanvasCtx() {
  return {
    save() {}, restore() {}, scale() {}, clearRect() {}, fillRect() {},
    beginPath() {}, moveTo() {}, lineTo() {}, stroke() {}, setLineDash() {},
    measureText(s) { return { width: String(s).length * 7 }; },
    fillText() {}, createLinearGradient() { return { addColorStop() {} }; },
    strokeStyle: '', fillStyle: '', font: '', textAlign: '', lineWidth: 1,
  };
}

function matchSimpleSelector(el, sel) {
  if (!sel) return false;
  if (sel === 'input[type="range"]') return el.tagName === 'INPUT' && el.type === 'range';
  if (sel === 'label') return el.tagName === 'LABEL';
  if (sel.startsWith('.')) {
    const parts = sel.slice(1).split('.').filter(Boolean);
    return parts.every((c) => el.classList.contains(c));
  }
  if (sel.startsWith('#')) return el.id === sel.slice(1);
  return false;
}

class FakeElement {
  constructor(tag = 'div', id = '') {
    this.tagName = tag.toUpperCase();
    this.id = id;
    this.dataset = {};
    this.style = {};
    this.classList = new FakeClassList();
    this.children = [];
    this.parentElement = null;
    this.attributes = {};
    this._listeners = {};
    this._innerHTML = '';
    this.textContent = '';
    this.value = '';
    this.checked = false;
    this.disabled = false;
    this.hidden = false;
    this.title = '';
    this.href = '';
    this.download = '';
    this.min = '';
    this.max = '';
    this.step = '';
    this.type = '';
    this.options = [];
    this.files = [];
    this.open = false;
    this.paused = true;
    this.currentTime = 0;
    this.duration = NaN;
    this.src = '';
    this.clientWidth = 800;
    this.clientHeight = 260;
    this._ctx2d = makeCanvasCtx();
  }
  get parentNode() { return this.parentElement; }
  get className() { return Array.from(this.classList._set).join(' '); }
  set className(v) {
    this.classList._set.clear();
    String(v || '').trim().split(/\s+/).filter(Boolean).forEach((c) => this.classList.add(c));
  }
  get innerHTML() { return this._innerHTML; }
  set innerHTML(v) {
    this._innerHTML = String(v);
    if (v === '') this.children = [];
  }
  appendChild(child) {
    child.parentElement = this;
    this.children.push(child);
    return child;
  }
  insertBefore(child, ref) {
    child.parentElement = this;
    const idx = this.children.indexOf(ref);
    if (idx >= 0) this.children.splice(idx, 0, child);
    else this.children.push(child);
    return child;
  }
  remove() {
    if (!this.parentElement) return;
    this.parentElement.children = this.parentElement.children.filter((c) => c !== this);
    this.parentElement = null;
  }
  setAttribute(k, v) { this.attributes[k] = String(v); }
  getAttribute(k) { return this.attributes[k] ?? null; }
  removeAttribute(k) { delete this.attributes[k]; }
  hasAttribute(k) { return k in this.attributes; }
  addEventListener(ev, fn) {
    if (!this._listeners[ev]) this._listeners[ev] = [];
    this._listeners[ev].push(fn);
  }
  dispatchEvent(ev) {
    const evt = { preventDefault() {}, stopPropagation() {}, ...ev };
    for (const fn of (this._listeners[evt.type] || [])) fn(evt);
  }
  closest(sel) {
    let cur = this;
    while (cur) {
      if (matchSimpleSelector(cur, sel)) return cur;
      cur = cur.parentElement;
    }
    return null;
  }
  querySelector(sel) { return this.querySelectorAll(sel)[0] || null; }
  querySelectorAll(sel) {
    const out = [];
    const walk = (node) => {
      for (const ch of node.children) {
        if (matchSimpleSelector(ch, sel)) out.push(ch);
        walk(ch);
      }
    };
    walk(this);
    return out;
  }
  contains(other) {
    let cur = other;
    while (cur) {
      if (cur === this) return true;
      cur = cur.parentElement;
    }
    return false;
  }
  focus() {}
  setPointerCapture() {}
  releasePointerCapture() {}
  pause() { this.paused = true; }
  play() { this.paused = false; return Promise.resolve(); }
  load() {}
  showModal() { this.open = true; }
  close() { this.open = false; }
  getBoundingClientRect() { return { left: 0, top: 0, width: this.clientWidth, height: this.clientHeight }; }
  getContext(kind) { return kind === '2d' ? this._ctx2d : null; }
}

const baseDefaults = {
  extreme_physics: false,
  output_gain_db: 0,
  bypass_ceiling: false,
  macros: {
    pitch_shift_erb: 0,
    pitch_shift_semitones: 0,
    dispersion_stretch: 1,
    time_stretch: 1,
    tone_body_tilt: 0,
    micro_drift_scale: 1,
    hit_punch: 1,
    tonal_mix: 1,
    dust_mix: 1,
    sub_lock: 0,
    blend_clash: 0,
  },
  nonlinear: {
    squeeze_amount: 0,
    squeeze_ratio: 2.5,
    warmth_drive: 0,
    warmth_asymmetry: 0,
    fracture_steps: 0,
    transient_duck_tonal: 0,
    tonal_excite_dust: 0,
    tonal_nonlinear: 1,
    transient_nonlinear: 1,
    dust_nonlinear: 1,
    duck_dust: 0,
    duck_release_ms: 120,
    preserve_transient_crest: false,
    body_squeeze: null,
    hits_squeeze: null,
    dust_squeeze: null,
    body_warmth: null,
    hits_warmth: null,
    dust_warmth: null,
  },
  psycho: {
    dissonance_gravity: 0,
    roughness_boost: 0,
    sub_clean_cutoff_hz: 100,
    sub_clean_strength: 0,
    missing_fundamental: 0,
    sub_mono_fold: false,
  },
};

const defaultPresetsPayload = {
  schema_version: 1,
  defaults: baseDefaults,
  chimera_defaults: {
    alignment: 'loop',
    body_from_donor: 0,
    drift_from_donor: 0,
    transients_from_donor: 0,
    dust_from_donor: 0,
    extreme_physics: false,
  },
  presets: [
    { slug: '01_unedited_rebuild', name: 'Unedited Rebuild', description: 'Ref', params: baseDefaults },
  ],
  chimera_recipes: [],
  ranges: null,
};

async function bootFreshApp() {
  const byId = new Map();
  const sliderRows = [];
  const allClasses = new Map();
  const docListeners = {};
  const winListeners = {};
  const storage = new Map();
  const fetchCalls = [];

  const getEl = (id, tag = 'div') => {
    if (!byId.has(id)) byId.set(id, new FakeElement(tag, id));
    return byId.get(id);
  };

  getEl('auto-preview', 'input').checked = false;
  getEl('chimera-alignment', 'select').value = 'loop';
  getEl('host-file', 'input').type = 'file';
  getEl('donor-file', 'input').type = 'file';
  getEl('export-filename', 'input').type = 'text';
  getEl('error-banner', 'div').hidden = true;

  const chamberPanels = {
    chimera: getEl('chimera-panel', 'section'),
    macros: getEl('chamber-macros', 'section'),
    psycho: getEl('chamber-psycho', 'section'),
    nonlinear: getEl('chamber-nonlinear', 'section'),
    output: getEl('chamber-output', 'section'),
  };
  const bypassButtons = [];
  for (const [grp, panel] of Object.entries(chamberPanels)) {
    const btn = getEl(`bypass-${grp}-btn`, 'button');
    btn.classList.add('chamber-bypass');
    btn.dataset.chamber = grp;
    panel.appendChild(btn);
    bypassButtons.push(btn);
  }
  const subLockZone = getEl('sub-lock-zone', 'div');
  subLockZone.classList.add('sub-lock-zone');
  chamberPanels.psycho.appendChild(subLockZone);

  const fakeDocument = {
    body: new FakeElement('body', ''),
    activeElement: null,
    getElementById(id) {
      let tag = 'div';
      if (id.includes('btn') || id.startsWith('v-') || id === 'pitch-unit-toggle') tag = 'button';
      if (
        id.includes('checkbox') ||
        id === 'auto-preview' ||
        id === 'loop-toggle' ||
        id === 'extreme-physics' ||
        id === 'sub-mono-fold' ||
        id === 'preserve-transient-crest' ||
        id === 'bypass-ceiling' ||
        id === 'sync-patch-toggle' ||
        id === 'reset-after-bounce' ||
        id === 'host-file' ||
        id === 'donor-file' ||
        id === 'import-patch-file' ||
        id === 'export-filename' ||
        id === 'mutate-seed-input' ||
        id === 'host-max-sec' ||
        id === 'donor-max-sec'
      ) {
        tag = 'input';
      }
      if (id === 'chimera-alignment') tag = 'select';
      if (id === 'erb-canvas') tag = 'canvas';
      if (id === 'preview-audio') tag = 'audio';
      const el = getEl(id, tag);
      if (
        tag === 'input' &&
        id !== 'host-file' &&
        id !== 'donor-file' &&
        id !== 'import-patch-file' &&
        id !== 'export-filename' &&
        id !== 'mutate-seed-input' &&
        id !== 'host-max-sec' &&
        id !== 'donor-max-sec'
      ) {
        el.type = 'checkbox';
      }
      return el;
    },
    querySelector(sel) {
      if (sel.startsWith('.slider-row[data-param="')) {
        const p = sel.match(/data-param="([^"]+)"/)?.[1];
        return sliderRows.find((r) => r.dataset.param === p) || null;
      }
      if (sel.startsWith('.chamber-bypass[data-chamber="')) {
        const ch = sel.match(/data-chamber="([^"]+)"/)?.[1];
        return bypassButtons.find((b) => b.dataset.chamber === ch) || null;
      }
      if (allClasses.has(sel)) return allClasses.get(sel)[0] || null;
      return new FakeElement('div', '');
    },
    querySelectorAll(sel) {
      if (allClasses.has(sel)) return allClasses.get(sel);
      return [];
    },
    createElement(tag) { return new FakeElement(tag, ''); },
    createTextNode(txt) { return { nodeType: 3, textContent: String(txt), parentElement: null }; },
    addEventListener(ev, fn) {
      if (!docListeners[ev]) docListeners[ev] = [];
      docListeners[ev].push(fn);
    },
    dispatchEvent(ev) {
      for (const fn of (docListeners[ev.type] || [])) fn(ev);
    },
  };

  for (const panel of Object.values(chamberPanels)) {
    panel.classList.add('panel', 'chamber-panel');
    fakeDocument.body.appendChild(panel);
  }

  const rowRegex = /<div class="slider-row([^"]*)"([^>]*)>([\s\S]*?)<input type="range"([^>]+)>/g;
  let m;
  while ((m = rowRegex.exec(html)) !== null) {
    const [, extraCls, rowAttrs, inner, inputAttrs] = m;
    const attr = (s, k) => s.match(new RegExp(`${k}="([^"]+)"`))?.[1] || '';
    const grp = attr(rowAttrs, 'data-group');
    const param = attr(rowAttrs, 'data-param');
    const defVal = attr(rowAttrs, 'data-default') || '0';
    if (!param) continue;
    const row = new FakeElement('div', '');
    row.classList.add('slider-row');
    extraCls.trim().split(/\s+/).filter(Boolean).forEach((c) => row.classList.add(c));
    row.dataset.group = grp;
    row.dataset.param = param;
    row.dataset.default = defVal;
    if (rowAttrs.includes('data-optional="true"')) row.dataset.optional = 'true';
    if (rowAttrs.includes('data-override-active="false"')) row.dataset.overrideActive = 'false';

    const lblMatch = inner.match(/<label[^>]*>([^<]+)<\/label>/);
    const lbl = new FakeElement('label', '');
    lbl.textContent = lblMatch ? lblMatch[1].trim() : param;
    row.appendChild(lbl);

    const sValMatch = inner.match(/<button[^>]*class="s-val" id="([^"]+)"[^>]*>/);
    const sValBtn = getEl(sValMatch ? sValMatch[1] : `v-${param}`, 'button');
    sValBtn.classList.add('s-val');
    const sValTxt = new FakeElement('span', '');
    sValTxt.classList.add('s-val-text');
    sValBtn.appendChild(sValTxt);
    row.appendChild(sValBtn);

    const inputId = attr(inputAttrs, 'id');
    const inp = getEl(inputId, 'input');
    inp.type = 'range';
    inp.min = attr(inputAttrs, 'min');
    inp.max = attr(inputAttrs, 'max');
    inp.step = attr(inputAttrs, 'step');
    inp.value = attr(inputAttrs, 'value');
    row.appendChild(inp);

    const helpEl = getEl(`help-${param}`, 'p');
    helpEl.classList.add('s-help');
    row.appendChild(helpEl);

    const hostPanel = (param === 'sub_lock_unified' || param === 'sub_clean_cutoff_hz')
      ? subLockZone
      : (chamberPanels[grp] || fakeDocument.body);
    hostPanel.appendChild(row);
    sliderRows.push(row);
  }

  const legLayers = new FakeElement('span', '');
  legLayers.classList.add('leg-layers');
  allClasses.set('.leg-layers', [legLayers]);
  allClasses.set('.slider-row', sliderRows);
  allClasses.set('.solo-btn', []);
  allClasses.set('.mute-btn', []);
  allClasses.set('.layer-chip', []);
  allClasses.set('.chamber-bypass', bypassButtons);
  allClasses.set('.chamber-reset', []);
  allClasses.set('.chamber-mutate', []);
  allClasses.set('.lock-pin', []);
  allClasses.set('.preset-btn', []);
  allClasses.set('.ab-toggle', []);
  allClasses.set('.quick-corner-btn', []);
  allClasses.set('[data-canvas-view]', []);
  allClasses.set('[data-scale-mode]', []);

  const fetchHandler = async (url) => {
    fetchCalls.push(url);
    if (url === '/api/presets') return { ok: true, status: 200, json: async () => defaultPresetsPayload };
    if (url === '/api/fixtures') return { ok: true, status: 200, json: async () => ({ fixtures: [], exports: [] }) };
    if (url === '/api/slots') return { ok: true, status: 200, json: async () => ({ slots: [] }) };
    if (url.startsWith('/api/patch')) return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => baseDefaults };
    return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => ({}), arrayBuffer: async () => new ArrayBuffer(16) };
  };

  const fakeWindow = {
    devicePixelRatio: 1,
    addEventListener(ev, fn) {
      if (!winListeners[ev]) winListeners[ev] = [];
      winListeners[ev].push(fn);
    },
    dispatchEvent(ev) {
      const evt = { preventDefault() {}, stopPropagation() {}, ...ev };
      for (const fn of (winListeners[evt.type] || [])) fn(evt);
    },
    matchMedia: () => ({ matches: false }),
    AudioContext: class {
      constructor() { this.destination = {}; this.currentTime = 0; this.state = 'running'; }
      createGain() { return { gain: { value: 1, setValueAtTime() {}, setTargetAtTime() {}, cancelScheduledValues() {} }, connect() {}, disconnect() {} }; }
      createBiquadFilter() { return { type: '', frequency: { value: 0 }, Q: { value: 0 }, connect() {}, disconnect() {} }; }
      createBufferSource() { return { buffer: null, loop: false, connect() {}, start() {}, stop() {}, disconnect() {}, onended: null }; }
      decodeAudioData() { return Promise.resolve({ duration: 1.0, sampleRate: 44100, numberOfChannels: 2, length: 44100, getChannelData: () => new Float32Array(44100) }); }
      resume() { return Promise.resolve(); }
    },
  };

  const sandbox = {
    window: fakeWindow,
    document: fakeDocument,
    localStorage: {
      getItem: (k) => (storage.has(k) ? storage.get(k) : null),
      setItem: (k, v) => storage.set(k, String(v)),
      removeItem: (k) => storage.delete(k),
    },
    navigator: { clipboard: { writeText: async () => {} } },
    fetch: (...args) => fetchHandler(...args),
    URL: { createObjectURL: () => 'blob:test', revokeObjectURL() {} },
    Blob: class { constructor(parts) { this.parts = parts; } },
    AbortController: class { constructor() { this.signal = {}; } abort() {} },
    requestAnimationFrame: () => 1,
    cancelAnimationFrame() {},
    setTimeout,
    clearTimeout,
    setInterval: () => 1,
    clearInterval() {},
    performance: { now: () => Date.now() },
    Date, Math, Number, String, Boolean, Array, Object, JSON, Set, Map, Promise, Error, Float32Array,
    encodeURIComponent, decodeURIComponent, console,
  };
  sandbox.window.localStorage = sandbox.localStorage;
  sandbox.globalThis = sandbox;

  const injectNeedle = '\n  init();\n})();';
  assert(rawAppJs.includes(injectNeedle), 'expected init() at end of app.js');
  const instrumented = rawAppJs.replace(
    injectNeedle,
    `\n  globalThis.__sw = {
      state, els, sliderRows, setSliderModelValue, getSliderModelValue,
      updateSliderDisplay, applyChamberBypassUi, uploadSlotFile, undoParamEdit,
      __initPromise: init(),
    };\n})();`
  );

  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;
  return { sw, fakeDocument, fakeWindow, fetchCalls };
}

(async () => {
  // 1. Drag + immediate double-click reset preserves BOTH undo entries (pointermove >= 3px AND multi-input)
  for (const mode of ['pointermove', 'multi_input']) {
    const { sw, fakeDocument } = await bootFreshApp();
    const row = sw.sliderRows().find((r) => r.dataset.param === 'tone_body_tilt');
    const input = row.querySelector('input[type="range"]');
    const wrap = input.parentElement;
    assert(wrap && wrap.classList.contains('range-wrap'), 'expected .range-wrap parent');

    sw.setSliderModelValue(row, 0.25, false);
    sw.updateSliderDisplay(row);
    sw.state.undoStack.length = 0;

    input.dispatchEvent({ type: 'pointerdown', shiftKey: false, altKey: false, clientX: 100 });
    if (mode === 'pointermove') {
      input.dispatchEvent({ type: 'pointermove', clientX: 120 });
      input.value = '0.65';
      input.dispatchEvent({ type: 'input' });
    } else {
      input.value = '0.45';
      input.dispatchEvent({ type: 'input' });
      input.value = '0.65';
      input.dispatchEvent({ type: 'input' });
    }
    input.dispatchEvent({ type: 'change' });
    assert.strictEqual(sw.state.undoStack.length, 1, `${mode}: drag must push 1st undo snapshot`);

    // Immediate (< 500ms) double-click reset on .range-wrap
    wrap.dispatchEvent({ type: 'dblclick' });
    assert.strictEqual(
      sw.state.undoStack.length,
      2,
      `${mode}: immediate dblclick after drag must preserve drag undo entry + push reset entry`
    );
    assert(Math.abs(sw.getSliderModelValue(row)) < 1e-6, 'dblclick must reset slider to 0');

    // First Cmd/Ctrl+Z restores dragged value (0.65); second restores original (0.25)
    fakeDocument.dispatchEvent({
      type: 'keydown',
      key: 'z',
      metaKey: true,
      ctrlKey: false,
      shiftKey: false,
      altKey: false,
      preventDefault() {},
    });
    assert(
      Math.abs(sw.getSliderModelValue(row) - 0.65) < 1e-4,
      `${mode}: 1st Cmd+Z must restore dragged value 0.65, got ${sw.getSliderModelValue(row)}`
    );

    fakeDocument.dispatchEvent({
      type: 'keydown',
      key: 'z',
      metaKey: true,
      ctrlKey: false,
      shiftKey: false,
      altKey: false,
      preventDefault() {},
    });
    assert(
      Math.abs(sw.getSliderModelValue(row) - 0.25) < 1e-4,
      `${mode}: 2nd Cmd+Z must restore original value 0.25, got ${sw.getSliderModelValue(row)}`
    );
  }

  // 2. Folder drop on slot drop zone and window triggers folder error without uploading
  {
    const { sw, fakeWindow, fetchCalls } = await bootFreshApp();
    const initialFetchCount = fetchCalls.length;
    const folderDropEv = {
      type: 'drop',
      dataTransfer: {
        items: [{ webkitGetAsEntry: () => ({ isDirectory: true }) }],
        files: [],
      },
    };

    sw.els.errorBanner.hidden = true;
    sw.els.errorMsg.textContent = '';
    sw.els.panelHost.dispatchEvent(folderDropEv);
    assert.strictEqual(sw.els.errorBanner.hidden, false, 'slot folder drop must show error banner');
    assert(
      sw.els.errorMsg.textContent.includes('Cannot load a folder'),
      `unexpected slot folder error: ${sw.els.errorMsg.textContent}`
    );

    sw.els.errorBanner.hidden = true;
    sw.els.errorMsg.textContent = '';
    fakeWindow.dispatchEvent(folderDropEv);
    assert.strictEqual(sw.els.errorBanner.hidden, false, 'window folder drop must show error banner');
    assert(
      sw.els.errorMsg.textContent.includes('Cannot load a folder'),
      `unexpected window folder error: ${sw.els.errorMsg.textContent}`
    );

    assert.strictEqual(fetchCalls.length, initialFetchCount, 'folder drop must not invoke fetch');
  }

  // 3. uploadSlotFile with 0-byte File emits empty-file error without fetching /api/analyze or /api/upload
  {
    const { sw, fetchCalls } = await bootFreshApp();
    const initialFetchCount = fetchCalls.length;
    await sw.uploadSlotFile('host', {
      name: 'empty.wav',
      size: 0,
      arrayBuffer: async () => new ArrayBuffer(0),
    });
    assert.strictEqual(sw.els.errorBanner.hidden, false);
    assert.strictEqual(
      sw.els.errorMsg.textContent,
      "File 'empty.wav' is empty (0 bytes) — choose a non-empty audio file."
    );
    assert.strictEqual(fetchCalls.length, initialFetchCount, '0-byte upload must not invoke fetch');
  }

  // 4. updateSliderDisplay on modified slider inside bypassed chamber paints #d5deea (not #64748b)
  {
    const { sw } = await bootFreshApp();
    const tiltRow = sw.sliderRows().find((r) => r.dataset.param === 'tone_body_tilt');
    const tiltInput = tiltRow.querySelector('input[type="range"]');
    sw.setSliderModelValue(tiltRow, 0.35, false);
    sw.applyChamberBypassUi('macros', true);
    sw.updateSliderDisplay(tiltRow);
    assert(
      tiltInput.style.background.includes('#d5deea'),
      `bypassed modified slider fill must use #d5deea, got: ${tiltInput.style.background}`
    );
    assert(
      !tiltInput.style.background.includes('#64748b'),
      `bypassed modified slider fill must not use #64748b, got: ${tiltInput.style.background}`
    );

    // Sub-Bass Lock (.is-bypass-exempt) inside bypassed Stage 3 remains active amber #fbbf24
    const subLockRow = sw.sliderRows().find((r) => r.dataset.param === 'sub_lock_unified');
    const subLockInput = subLockRow.querySelector('input[type="range"]');
    sw.setSliderModelValue(subLockRow, 0.5, false);
    sw.applyChamberBypassUi('psycho', true);
    sw.updateSliderDisplay(subLockRow);
    assert(
      subLockInput.style.background.includes('#fbbf24'),
      `exempt sub_lock_unified slider must retain #fbbf24 fill, got: ${subLockInput.style.background}`
    );
  }
})().catch((err) => {
  console.error(err);
  process.exit(1);
});
"#;

    let mut child = Command::new("node")
        .arg("-")
        .current_dir(manifest_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn node -");
    child
        .stdin
        .take()
        .expect("open node stdin")
        .write_all(harness.as_bytes())
        .expect("write harness to node stdin");
    let out = child.wait_with_output().expect("wait for node -");
    assert!(
        out.status.success(),
        "node - stdin behavioral harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[cfg(feature = "workbench")]
mod workbench_round27_tests {
    use std::fs;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use sacredwaves_core::workbench_server::{bound_lineage, serve_workbench_with_hook};

    use super::{JsonVal, MiniJson};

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

    fn assert_canonical_params_obj(
        params: &JsonVal,
        expected_sub_clean: Option<f64>,
        expected_dissonance: Option<f64>,
        label: &str,
    ) {
        let macros = params
            .get("macros")
            .unwrap_or_else(|| panic!("{label}: missing macros"));
        assert!(
            macros.get("sub_lock").is_none(),
            "{label}: deprecated macros.sub_lock must be omitted"
        );
        assert!(
            macros.get("blend_clash").is_none(),
            "{label}: deprecated macros.blend_clash must be omitted"
        );
        let psycho = params
            .get("psycho")
            .unwrap_or_else(|| panic!("{label}: missing psycho"));
        let sub_clean = psycho
            .get("sub_clean_strength")
            .and_then(JsonVal::as_f64)
            .unwrap_or_else(|| panic!("{label}: missing psycho.sub_clean_strength"));
        let diss = psycho
            .get("dissonance_gravity")
            .and_then(JsonVal::as_f64)
            .unwrap_or_else(|| panic!("{label}: missing psycho.dissonance_gravity"));
        if let Some(exp) = expected_sub_clean {
            assert!(
                (sub_clean - exp).abs() < 1e-12,
                "{label}: sub_clean_strength expected {exp}, got {sub_clean}"
            );
        }
        if let Some(exp) = expected_dissonance {
            assert!(
                (diss - exp).abs() < 1e-12,
                "{label}: dissonance_gravity expected {exp}, got {diss}"
            );
        }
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
    fn http_round27_canonical_json_presets_patch_and_export_sidecar() {
        let tmp = TempDirGuard::new("sacredwaves_r27_canon_http");
        let addr = start_server(&tmp.0);

        // 1. GET /api/presets emits canonical JSON in defaults and every preset
        let (h_presets, b_presets) = get_req(addr, "/api/presets");
        assert!(h_presets.starts_with("HTTP/1.1 200 OK"));
        let j_presets = MiniJson::parse(std::str::from_utf8(&b_presets).unwrap()).unwrap();
        assert_canonical_params_obj(
            j_presets.get("defaults").unwrap(),
            Some(0.0),
            Some(0.0),
            "GET /api/presets defaults",
        );
        for (idx, preset) in j_presets
            .get("presets")
            .and_then(JsonVal::as_arr)
            .unwrap()
            .iter()
            .enumerate()
        {
            assert_canonical_params_obj(
                preset.get("params").unwrap(),
                None,
                None,
                &format!("GET /api/presets[{idx}]"),
            );
        }

        // 2. GET /api/patch emits canonical JSON
        let (h_gp, b_gp) = get_req(addr, "/api/patch");
        assert!(h_gp.starts_with("HTTP/1.1 200 OK"));
        let j_gp = MiniJson::parse(std::str::from_utf8(&b_gp).unwrap()).unwrap();
        assert_canonical_params_obj(&j_gp, Some(0.0), Some(0.0), "GET /api/patch");

        // 3. POST /api/patch with canonical keys returns canonical JSON
        let (h_pc, b_pc) = post_json(
            addr,
            "/api/patch",
            r#"{"params":{"psycho":{"sub_clean_strength":0.6,"dissonance_gravity":-0.4}}}"#,
        );
        assert!(h_pc.starts_with("HTTP/1.1 200 OK"));
        let j_pc = MiniJson::parse(std::str::from_utf8(&b_pc).unwrap()).unwrap();
        assert_canonical_params_obj(&j_pc, Some(0.6), Some(-0.4), "POST /api/patch canonical");

        // 4. POST /api/patch still accepts legacy macros.sub_lock / macros.blend_clash while emitting canonical JSON
        let (h_pl, b_pl) = post_json(
            addr,
            "/api/patch",
            r#"{"params":{"macros":{"sub_lock":0.85,"blend_clash":0.5}}}"#,
        );
        assert!(h_pl.starts_with("HTTP/1.1 200 OK"));
        let j_pl = MiniJson::parse(std::str::from_utf8(&b_pl).unwrap()).unwrap();
        assert_canonical_params_obj(&j_pl, Some(0.85), Some(0.5), "POST /api/patch legacy");

        // 5. POST /api/export writes sidecar .json omitting macros.sub_lock / macros.blend_clash
        let (h_ana, _) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.25}"#,
        );
        assert!(h_ana.starts_with("HTTP/1.1 200 OK"));

        let (h_exp, b_exp) = post_json(
            addr,
            "/api/export",
            r#"{"mode":"single","host_id":"host","bit_depth":24,"params":{"macros":{"sub_lock":0.85,"blend_clash":0.5}}}"#,
        );
        assert!(h_exp.starts_with("HTTP/1.1 200 OK"));
        let j_exp = MiniJson::parse(std::str::from_utf8(&b_exp).unwrap()).unwrap();
        let sidecar_path = j_exp
            .get("sidecar_json_path")
            .and_then(JsonVal::as_str)
            .expect("sidecar_json_path in POST /api/export response");
        let sidecar_raw = fs::read_to_string(sidecar_path).expect("read exported sidecar .json");
        let j_sidecar = MiniJson::parse(&sidecar_raw).expect("parse exported sidecar .json");
        assert_canonical_params_obj(
            j_sidecar.get("params").unwrap(),
            Some(0.85),
            Some(0.5),
            "POST /api/export sidecar.json",
        );
    }

    #[test]
    fn bound_lineage_round27_dual_ellipsis_truncation_sweep() {
        let lineages = [
            "((demo:corner1 -> 01_very_long_branch_hop_alpha) x (demo:corner1 -> 02_very_long_branch_hop_beta))",
            "((demo:corner1 -> 01_very_long_branch_hop_alpha -> Bounce #2) x (demo:corner1 -> 02_very_long_branch_hop_beta -> Bounce #3)) -> Bounce #4 -> Bounce #5",
            "(demo:corner1_percussive -> 04_digital_fracture_pass_1 -> 07_psycho_pass_2) x (demo:corner2_polyphonic -> 09_dusty_lofi_pass_1 -> 10_sub_pass_2)",
        ];

        for raw in lineages {
            for max_chars in 1..=120 {
                let out = bound_lineage(raw, max_chars);
                let char_len = out.chars().count();
                assert!(
                    char_len <= max_chars,
                    "bound_lineage({raw:?}, {max_chars}) exceeded budget: len={char_len}, out={out:?}"
                );
                assert!(
                    balanced_parens(&out),
                    "bound_lineage({raw:?}, {max_chars}) unbalanced parens: {out:?}"
                );
                assert!(
                    !out.ends_with('#'),
                    "bound_lineage({raw:?}, {max_chars}) left dangling '#': {out:?}"
                );
            }
        }

        // Verify dual-ellipsis (`…prefix…`) kicks in when a multi-hop shared-root branch's last_hop exceeds tight branch budget
        let tight = bound_lineage(
            "((demo:corner1 -> 01_very_long_branch_hop_alpha) x (demo:corner1 -> 02_very_long_branch_hop_beta))",
            28,
        );
        assert!(tight.chars().count() <= 28 && balanced_parens(&tight));
        assert!(
            tight.contains("…01_ver")
                && tight.contains("…02_ver")
                && tight.matches('…').count() >= 4,
            "expected dual-ellipsis branch truncation (`…<prefix>…`), got: {tight:?}"
        );
    }
}

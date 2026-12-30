//! Black-box Round 33b acceptance and regression tests covering Single Sound de-clutter, CLI/JSON hint toggles, plain-English telemetry and fixture hygiene, inline 12x unlock with 0.0005 stepping and 2-mute solo highlighting, and deprecated mirror annotations.

#![warn(missing_docs)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use sacredwaves_core::presets::builtin_presets;

fn json_escape_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[test]
fn round33b_static_html_css_cli_and_preset_contracts() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");
    let app_js = include_str!("../web/app.js");
    let cli_main = include_str!("../../sacredwaves_cli/src/main.rs");

    // Area 1 (P01): Single Sound Mode De-Clutter CSS & HTML
    let inactive_body_start = style_css
        .find(".chimera-panel.is-inactive .chimera-controls-body {")
        .expect(".chimera-panel.is-inactive .chimera-controls-body rule");
    let inactive_body_end = style_css[inactive_body_start..]
        .find('}')
        .expect("closing brace for .chimera-panel.is-inactive .chimera-controls-body");
    assert!(
        style_css[inactive_body_start..inactive_body_start + inactive_body_end]
            .contains("display: none;"),
        ".chimera-panel.is-inactive .chimera-controls-body must set display: none;"
    );
    assert!(
        style_css.contains(".chimera-panel.is-inactive .panel-head {\n  margin-bottom: 0;\n}"),
        ".chimera-panel.is-inactive .panel-head must set margin-bottom: 0;"
    );
    assert!(
        style_css.contains(".chimera-panel.is-inactive .chimera-controls-body .s-val"),
        ".chimera-panel.is-inactive .chimera-controls-body .s-val must remain intact"
    );
    let media_901 = style_css
        .find("@media (min-width: 901px)")
        .expect("@media (min-width: 901px) in style.css");
    let media_901_end = style_css[media_901 + 1..]
        .find("@media ")
        .map(|off| media_901 + 1 + off)
        .unwrap_or(style_css.len());
    assert!(
        style_css[media_901..media_901_end].contains(
            ".grid-top:has(#panel-donor.is-collapsed) {\n    grid-template-columns: minmax(0, 2.15fr) minmax(240px, 0.85fr);\n  }"
        ),
        "@media (min-width: 901px) must include .grid-top:has(#panel-donor.is-collapsed)"
    );
    assert!(
        index_html.contains(r#"<span class="phase-pill" id="chimera-state-pill">Standby (Single Mode)</span>"#)
            && index_html.contains(r#"<button type="button" id="enable-chimera-panel-btn" class="btn btn-accent btn-compact">Enable Source Blend (Chimera Graft)</button>"#),
        "#chimera-state-pill and #enable-chimera-panel-btn must remain in #chimera-panel"
    );

    // Area 2 (P01+P02+P23): #toggle-cli-hints-btn, .cli-hint CSS, and 39 clean .s-help spans
    let tools_start = index_html
        .find(r#"<div class="tools-bar">"#)
        .expect(".tools-bar in index.html");
    let after_tools = &index_html[tools_start..];
    let mut tools_depth = 0usize;
    let mut tools_idx = 0usize;
    let mut tools_end = None;
    while tools_idx < after_tools.len() {
        if after_tools[tools_idx..].starts_with("<div") {
            let next_byte = after_tools.as_bytes().get(tools_idx + 4).copied();
            if matches!(next_byte, Some(b'>' | b' ' | b'\n' | b'\r' | b'\t')) {
                tools_depth += 1;
            }
            tools_idx += 4;
        } else if after_tools[tools_idx..].starts_with("</div>") {
            tools_depth = tools_depth.saturating_sub(1);
            tools_idx += 6;
            if tools_depth == 0 {
                tools_end = Some(tools_idx);
                break;
            }
        } else {
            tools_idx += after_tools[tools_idx..]
                .chars()
                .next()
                .map_or(1, char::len_utf8);
        }
    }
    let tools_end = tools_end.expect("balanced closing </div> for .tools-bar");
    let tools_block = &after_tools[..tools_end];
    let toggle_pos = tools_block
        .find(
            r#"<button type="button" id="toggle-cli-hints-btn" class="btn btn-ghost btn-compact" aria-pressed="false" title="Show or hide CLI flag and JSON field hints inside slider descriptions">Show CLI / JSON Flags</button>"#,
        )
        .expect("#toggle-cli-hints-btn inside .tools-bar");
    let reset_pos = tools_block
        .find(r#"id="reset-identity-btn""#)
        .expect("#reset-identity-btn inside .tools-bar");
    assert!(
        toggle_pos < reset_pos,
        "#toggle-cli-hints-btn must appear before #reset-identity-btn"
    );

    assert!(style_css.contains(".cli-hint {\n  display: none;\n}"));
    assert!(style_css.contains("body.show-cli-hints .cli-hint {\n  display: inline;\n}"));

    let mut cli_hint_count = 0usize;
    let mut scan = 0usize;
    while let Some(rel) = index_html[scan..].find(r#"<p class="s-help"#) {
        let start = scan + rel;
        let end_rel = index_html[start..]
            .find("</p>")
            .expect("closing </p> for .s-help");
        let block = &index_html[start..start + end_rel];
        if let Some(hint_start) = block.find(r#"<span class="cli-hint">"#) {
            cli_hint_count += 1;
            let after_hint = &block[hint_start..];
            // Strip the single <span class="cli-hint">...</span> (allowing nested <span class="nowrap">...</span>)
            let mut depth = 0usize;
            let mut idx = 0usize;
            let mut end_hint = None;
            while idx < after_hint.len() {
                if after_hint[idx..].starts_with("<span") {
                    depth += 1;
                    idx += 5;
                } else if after_hint[idx..].starts_with("</span>") {
                    depth = depth.saturating_sub(1);
                    idx += 7;
                    if depth == 0 {
                        end_hint = Some(idx);
                        break;
                    }
                } else {
                    idx += after_hint[idx..].chars().next().map_or(1, char::len_utf8);
                }
            }
            let end_hint = end_hint.expect("balanced </span> for .cli-hint");
            let stripped = format!("{}{}", &block[..hint_start], &after_hint[end_hint..]);
            assert!(
                !stripped.contains("--"),
                ".s-help with .cli-hint hidden must not leak raw '--' flags: {stripped}"
            );
            for bad in ["()", "( )", "(;", ";)", " ;", " ."] {
                assert!(
                    !stripped.contains(bad),
                    ".s-help with .cli-hint hidden must not leave dangling '{bad}': {stripped}"
                );
            }
        }
        scan = start + end_rel + 4;
    }
    assert_eq!(
        cli_hint_count, 39,
        "expected all 39 .s-help CLI/JSON hints wrapped in .cli-hint, found {cli_hint_count}"
    );

    // Rust presets.rs still retains the CLI --only-* tip for CLI consumers
    for (slug, flag) in [
        ("05_body_only", "--only-body"),
        ("06_dust_only", "--only-dust"),
        ("06b_hits_only", "--only-hits"),
    ] {
        let p = builtin_presets()
            .into_iter()
            .find(|p| p.slug == slug)
            .expect("solo preset in builtin_presets");
        assert!(
            p.description.contains("Tip: on the CLI, pass") && p.description.contains(flag),
            "builtin_presets() must retain CLI tip for {slug}: {}",
            p.description
        );
    }

    // Area 3 (P02): #help-fracture_steps clarification + lockstep preservations
    assert!(
        index_html.contains(
            r#"<p class="s-help" id="help-fracture_steps">Steps note and overtone pitches and volume envelopes cleanly per ear-band onto a crisp digital grid without harsh whole-mix bitcrusher aliasing, while honoring Sub-Lock<span class="cli-hint"> (CLI: <span class="nowrap">--fracture</span> · JSON: nonlinear.fracture_steps)</span>.</p>"#
        ),
        "#help-fracture_steps must contain plain-English volume-envelope clarification"
    );
    assert!(
        index_html.contains("±6.0 dB per ±15 ear-bands around 1 kHz"),
        "#help-tone_body_tilt lockstep phrase must be preserved"
    );
    assert!(
        index_html.contains(
            r#"<dt><span id="m-sub-corr-label">Sub-Bass Stereo Match (&lt;100 Hz)</span> <span class="metric-hint">+1 mono · 0 wide</span></dt>"#
        ),
        "#m-sub-corr-label lockstep markup must be preserved"
    );

    // Area 4 (P06): #inline-extreme-time-btn, .unit-toggle-btn[hidden], .layer-chip classes, squeeze_ratio unchanged
    let ts_start = index_html
        .find(r#"data-param="time_stretch""#)
        .expect("time_stretch slider-row");
    let ts_end = index_html[ts_start..]
        .find("</div>\n              <input")
        .expect("end of time_stretch .s-head");
    let ts_head = &index_html[ts_start..ts_start + ts_end];
    let lbl_pos = ts_head
        .find(r#"<label for="s-time_stretch">Time Stretch</label>"#)
        .expect("Time Stretch label");
    let inline_btn_pos = ts_head
        .find(
            r#"<button type="button" id="inline-extreme-time-btn" class="unit-toggle-btn" title="Enable Extreme Physics to unlock up to 12.00x Time Stretch">Unlock 12x</button>"#,
        )
        .expect("#inline-extreme-time-btn");
    let lock_pos = ts_head
        .find(r#"data-lock-param="time_stretch""#)
        .expect("time_stretch lock pin");
    assert!(
        lbl_pos < inline_btn_pos && inline_btn_pos < lock_pos,
        "#inline-extreme-time-btn must sit between Time Stretch label and Lock pin"
    );
    assert!(style_css.contains(".unit-toggle-btn[hidden] {\n  display: none;\n}"));
    assert!(style_css.contains(".layer-chip.is-silenced {"));
    assert!(style_css.contains(".layer-chip.is-active-layer {"));
    assert!(app_js.contains(r#"squeeze_ratio: { type: "log" },"#));

    // Area 5 (P23): Deprecated struct mirror annotations in CLI main.rs
    assert!(cli_main.contains(
        "(deprecated v0.1 struct/input mirror of psycho.sub_clean_strength; omitted from canonical JSON)"
    ));
    assert!(cli_main.contains(
        "(deprecated v0.1 struct/input mirror of psycho.dissonance_gravity; omitted from canonical JSON)"
    ));
}

#[test]
fn round33b_web_ui_node_stdin_behavioral_tests() {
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

    let solo_descs: Vec<(String, String, String)> =
        ["05_body_only", "06b_hits_only", "06_dust_only"]
            .into_iter()
            .map(|slug| {
                let p = builtin_presets()
                    .into_iter()
                    .find(|x| x.slug == slug)
                    .expect("solo preset");
                (
                    p.slug.to_string(),
                    p.name.to_string(),
                    p.description.to_string(),
                )
            })
            .collect();
    let solo_presets_json = format!(
        "[{}]",
        solo_descs
            .iter()
            .map(|(slug, name, desc)| format!(
                "{{\"slug\":{},\"name\":{},\"description\":{}}}",
                json_escape_str(slug),
                json_escape_str(name),
                json_escape_str(desc)
            ))
            .collect::<Vec<_>>()
            .join(",")
    );

    let harness_template = r#"
const fs = require('fs');
const vm = require('vm');
const assert = require('assert');

const html = fs.readFileSync('web/index.html', 'utf8');
const rawAppJs = fs.readFileSync('web/app.js', 'utf8');
const realSoloPresets = __SOLO_PRESETS_JSON__;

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
    measureText(s) { return { width: String(s).length * 6.5 }; },
    fillText() {}, createLinearGradient() { return { addColorStop() {} }; },
    strokeStyle: '', fillStyle: '', font: '', textAlign: '', textBaseline: '', lineWidth: 1,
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
  constructor(tag = 'div', id = '', ownerDoc = null) {
    this.tagName = tag.toUpperCase();
    this.id = id;
    this._ownerDoc = ownerDoc;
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
    this.inert = false;
    this.title = '';
    this.min = '';
    this.max = '';
    this.step = '';
    this.type = '';
    this.files = [];
    this.open = false;
    this.paused = true;
    this.currentTime = 0;
    this.duration = NaN;
    this.src = '';
    this.clientWidth = 840;
    this.clientHeight = 205;
    this.offsetTop = 0;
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
  get options() {
    const opts = [];
    const walk = (n) => {
      for (const ch of n.children) {
        if (ch.tagName === 'OPTION') opts.push(ch);
        walk(ch);
      }
    };
    walk(this);
    return opts;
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
  replaceWith(...nodes) {
    if (!this.parentElement) return;
    const parent = this.parentElement;
    const idx = parent.children.indexOf(this);
    if (idx < 0) return;
    for (const n of nodes) n.parentElement = parent;
    parent.children.splice(idx, 1, ...nodes);
    this.parentElement = null;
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
    const evt = { preventDefault() {}, stopPropagation() {}, target: this, ...ev };
    for (const fn of (this._listeners[evt.type] || [])) fn(evt);
  }
  async click(evOverrides = {}) {
    for (const fn of (this._listeners.click || [])) {
      await fn({ type: 'click', preventDefault() {}, stopPropagation() {}, ...evOverrides });
    }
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
  focus() {
    if (this._ownerDoc) this._ownerDoc.activeElement = this;
  }
  select() {}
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

const clone = (v) => JSON.parse(JSON.stringify(v));

function makePresetsPayload() {
  return {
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
      { slug: '01_unedited_rebuild', name: 'Unedited Rebuild', description: 'Ref', params: clone(baseDefaults) },
      ...realSoloPresets.map((p) => {
        const params = clone(baseDefaults);
        if (p.slug === '05_body_only') { params.macros.hit_punch = 0; params.macros.dust_mix = 0; }
        if (p.slug === '06b_hits_only') { params.macros.tonal_mix = 0; params.macros.dust_mix = 0; }
        if (p.slug === '06_dust_only') { params.macros.tonal_mix = 0; params.macros.hit_punch = 0; }
        return { ...p, params };
      }),
    ],
    chimera_recipes: [
      {
        slug: 'body_x_drum_hits',
        name: 'Body x Drum Hits',
        description: 'Graft hits. Tip: on the CLI, pass --only-body for dry check.',
        params: clone(baseDefaults),
        chimera: { alignment: 'loop', body_from_donor: 0, drift_from_donor: 0, transients_from_donor: 1, dust_from_donor: 0, extreme_physics: false },
      },
    ],
    ranges: {
      normal: {
        pitch_shift_erb: [-12, 12, 0.01],
        pitch_shift_semitones: [-24, 24, 0.1],
        dispersion_stretch: [0.25, 3, 0.01],
        time_stretch: [0.25, 8, 0.01],
        tone_body_tilt: [-1, 1, 0.01],
        micro_drift_scale: [0, 3, 0.01],
        hit_punch: [0, 3, 0.01],
        tonal_mix: [0, 2, 0.01],
        dust_mix: [0, 2.5, 0.01],
        sub_clean_strength: [0, 1, 0.01],
        sub_clean_cutoff_hz: [40, 160, 1],
        dissonance_gravity: [-1, 1, 0.01],
        roughness_boost: [0, 2, 0.01],
        missing_fundamental: [0, 1, 0.01],
        squeeze_amount: [0, 1, 0.01],
        squeeze_ratio: [1, 16, 0.1],
        warmth_drive: [0, 4, 0.01],
        warmth_asymmetry: [-1, 1, 0.01],
        fracture_steps: [0, 1, 0.01],
        transient_duck_tonal: [0, 1, 0.01],
        duck_dust: [0, 1, 0.01],
        duck_release_ms: [20, 500, 1],
        tonal_excite_dust: [0, 1, 0.01],
        tonal_nonlinear: [0, 1, 0.01],
        transient_nonlinear: [0, 1, 0.01],
        dust_nonlinear: [0, 1, 0.01],
        output_gain_db: [-24, 12, 0.1],
      },
      extreme: {
        pitch_shift_erb: [-24, 24, 0.01],
        pitch_shift_semitones: [-48, 48, 0.1],
        dispersion_stretch: [0.05, 8, 0.01],
        time_stretch: [0.1, 12, 0.01],
        output_gain_db: [-36, 24, 0.1],
        warmth_drive: [0, 8, 0.01],
      },
    },
  };
}

function makeHeaders(map = {}) {
  const lower = Object.fromEntries(Object.entries(map).map(([k, v]) => [k.toLowerCase(), String(v)]));
  return { get: (k) => lower[String(k).toLowerCase()] ?? null };
}

function makeSlot(id, path = `demo:${id}`, overrides = {}) {
  return {
    id,
    loaded: true,
    path,
    duration_sec: 1.5,
    sample_rate: 44100,
    channels: 2,
    peak_dbfs: -3.0,
    rms_dbfs: -12.0,
    tonal_tracks: 4,
    transient_events: 5,
    profile: {
      tonal_energy_ratio: 0.5,
      transient_energy_ratio: 0.3,
      dust_energy_ratio: 0.2,
      mean_erb_centroid: 12.0,
      spectral_spread_erb: 4.0,
      drift_volatility: 0.05,
      roughness_index: 0.1,
      sub_bass_ratio: 0.2,
      transient_density_hz: 2.0,
      sub_lr_correlation: 0.9,
      band_energy_histogram: Array(48).fill(0.25),
    },
    band_center_hz: Array.from({ length: 48 }, (_, i) => 50 + i * 200),
    band_center_erb: Array.from({ length: 48 }, (_, i) => 2 + i * 0.7),
    ...overrides,
  };
}

const sharedStorage = new Map();

async function bootApp({ customFetch = null, preserveStorage = false } = {}) {
  if (!preserveStorage) sharedStorage.clear();
  const byId = new Map();
  const sliderRows = [];
  const allClasses = new Map();
  const fakeDocument = {
    body: null,
    activeElement: null,
    getElementById(id) {
      let tag = 'div';
      if (id.includes('btn') || id.startsWith('v-')) tag = 'button';
      if (
        id.includes('checkbox') ||
        id === 'auto-preview' ||
        id === 'rms-level-match' ||
        id === 'loop-toggle' ||
        id === 'extreme-physics' ||
        id === 'sub-mono-fold' ||
        id === 'preserve-transient-crest' ||
        id === 'bypass-ceiling' ||
        id === 'reset-after-bounce'
      ) {
        tag = 'input';
      }
      if (id === 'erb-canvas') tag = 'canvas';
      if (id === 'preview-audio') tag = 'audio';
      if (['host-fixture', 'donor-fixture', 'chimera-alignment', 'stem-bit-depth', 'mutate-intensity'].includes(id)) {
        tag = 'select';
      }
      const el = getEl(id, tag);
      if (tag === 'input' && !['host-file', 'donor-file', 'import-patch-file', 'export-filename', 'mutate-seed-input', 'host-max-sec', 'donor-max-sec'].includes(id)) {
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
        return (allClasses.get('.chamber-bypass') || []).find((b) => b.dataset.chamber === ch) || null;
      }
      if (allClasses.has(sel)) return allClasses.get(sel)[0] || null;
      return new FakeElement('div', '', fakeDocument);
    },
    querySelectorAll(sel) {
      if (allClasses.has(sel)) return allClasses.get(sel);
      return [];
    },
    createElement(tag) {
      return new FakeElement(tag, '', fakeDocument);
    },
    createTextNode(txt) { return { nodeType: 3, textContent: String(txt), parentElement: null }; },
    addEventListener() {},
    dispatchEvent() {},
  };
  const getEl = (id, tag = 'div') => {
    if (!byId.has(id)) byId.set(id, new FakeElement(tag, id, fakeDocument));
    return byId.get(id);
  };
  fakeDocument.body = new FakeElement('body', '', fakeDocument);

  getEl('auto-preview', 'input').checked = false;
  getEl('toggle-cli-hints-btn', 'button').textContent = 'Show CLI / JSON Flags';
  getEl('toggle-cli-hints-btn', 'button').setAttribute('aria-pressed', 'false');
  getEl('enable-chimera-panel-btn', 'button').textContent = 'Enable Source Blend (Chimera Graft)';
  getEl('chimera-state-pill', 'span').textContent = 'Standby (Single Mode)';
  getEl('inline-extreme-time-btn', 'button').textContent = 'Unlock 12x';
  getEl('export-24-btn', 'button').classList.add('btn', 'btn-primary', 'btn-compact');
  getEl('export-32-btn', 'button').classList.add('btn', 'btn-secondary', 'btn-compact');

  const chimeraPanel = getEl('chimera-panel', 'section');
  const chimeraControlsBody = getEl('chimera-controls-body', 'div');
  chimeraPanel.appendChild(chimeraControlsBody);

  const chamberBypassBtns = [];
  const chamberResetBtns = [];
  const chamberMutateBtns = [];
  for (const ch of ['chimera', 'macros', 'psycho', 'nonlinear', 'output']) {
    const bp = getEl(`bypass-${ch}-btn`, 'button');
    bp.classList.add('chamber-bypass');
    bp.dataset.chamber = ch;
    chamberBypassBtns.push(bp);
    const rs = getEl(`reset-${ch}-btn`, 'button');
    rs.classList.add('chamber-reset');
    rs.dataset.chamber = ch;
    chamberResetBtns.push(rs);
    if (ch !== 'output') {
      const mt = getEl(`mutate-${ch}-btn`, 'button');
      mt.classList.add('chamber-mutate');
      mt.dataset.chamber = ch;
      chamberMutateBtns.push(mt);
    }
  }
  chimeraPanel.appendChild(getEl('bypass-chimera-btn', 'button'));
  chimeraPanel.appendChild(getEl('reset-chimera-btn', 'button'));
  chimeraPanel.appendChild(getEl('mutate-chimera-btn', 'button'));

  const soloBtns = [];
  const muteBtns = [];
  const layerChips = [];
  for (const layer of ['tonal', 'transients', 'dust']) {
    const chip = new FakeElement('div', '', fakeDocument);
    chip.classList.add('layer-chip');
    chip.dataset.layerChip = layer;
    const sBtn = new FakeElement('button', '', fakeDocument);
    sBtn.classList.add('sm-btn', 'solo-btn');
    sBtn.dataset.layer = layer;
    const mBtn = new FakeElement('button', '', fakeDocument);
    mBtn.classList.add('sm-btn', 'mute-btn');
    mBtn.dataset.layer = layer;
    chip.appendChild(sBtn);
    chip.appendChild(mBtn);
    layerChips.push(chip);
    soloBtns.push(sBtn);
    muteBtns.push(mBtn);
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
    const row = new FakeElement('div', '', fakeDocument);
    row.classList.add('slider-row');
    extraCls.trim().split(/\s+/).filter(Boolean).forEach((c) => row.classList.add(c));
    row.dataset.group = grp;
    row.dataset.param = param;
    row.dataset.default = defVal;
    if (rowAttrs.includes('data-optional="true"')) row.dataset.optional = 'true';
    if (rowAttrs.includes('data-override-active="false"')) row.dataset.overrideActive = 'false';

    const lblMatch = inner.match(/<label[^>]*>([^<]+)<\/label>/);
    const lbl = new FakeElement('label', '', fakeDocument);
    lbl.textContent = lblMatch ? lblMatch[1].trim() : param;
    row.appendChild(lbl);

    const sValMatch = inner.match(/<button[^>]*class="s-val" id="([^"]+)"[^>]*>/);
    const sValBtn = getEl(sValMatch ? sValMatch[1] : `v-${param}`, 'button');
    sValBtn.classList.add('s-val');
    const sValTxt = new FakeElement('span', '', fakeDocument);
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

    const lockMatch = inner.match(/data-lock-param="([^"]+)"/);
    if (lockMatch) {
      const lBtn = new FakeElement('button', '', fakeDocument);
      lBtn.classList.add('lock-pin');
      lBtn.dataset.lockParam = lockMatch[1];
      row.appendChild(lBtn);
    }

    fakeDocument.body.appendChild(row);
    sliderRows.push(row);
  }

  allClasses.set('.slider-row', sliderRows);
  allClasses.set('.lock-pin', sliderRows.map((r) => r.querySelector('.lock-pin')).filter(Boolean));
  allClasses.set('.solo-btn', soloBtns);
  allClasses.set('.mute-btn', muteBtns);
  allClasses.set('.layer-chip', layerChips);
  allClasses.set('.chamber-bypass', chamberBypassBtns);
  allClasses.set('.chamber-reset', chamberResetBtns);
  allClasses.set('.chamber-mutate', chamberMutateBtns);
  for (const cls of ['.preset-btn', '.ab-toggle', '.quick-corner-btn', '[data-canvas-view]', '[data-scale-mode]', '.bc-step']) {
    allClasses.set(cls, []);
  }

  const defaultFixturesPayload = {
    fixtures: [
      { path: 'demo:corner1_percussive', label: 'Demo 1: Percussive', builtin: true, slug: 'corner1_percussive' },
      { path: 'demo:corner2_polyphonic', label: 'Demo 2: Polyphonic', builtin: true, slug: 'corner2_polyphonic' },
    ],
    exports: [],
  };

  const sandbox = {
    window: {
      devicePixelRatio: 1,
      matchMedia: () => ({ matches: false }),
      addEventListener() {},
    },
    document: fakeDocument,
    localStorage: {
      getItem: (k) => (sharedStorage.has(k) ? sharedStorage.get(k) : null),
      setItem: (k, v) => sharedStorage.set(k, String(v)),
    },
    performance: { now: () => 1000 },
    AbortController,
    AudioContext: undefined,
    webkitAudioContext: undefined,
    URL: { createObjectURL: () => 'blob:mock', revokeObjectURL() {} },
    Blob: class FakeBlob { constructor(parts, opts) { this.parts = parts; this.opts = opts; } },
    navigator: { clipboard: { writeText: async () => {} } },
    setTimeout,
    clearTimeout,
    setInterval,
    clearInterval,
    fetch: async (url, opts) => {
      if (customFetch) {
        const res = await customFetch(url, opts);
        if (res) return res;
      }
      if (url === '/api/presets') {
        return { ok: true, status: 200, headers: makeHeaders(), json: async () => makePresetsPayload() };
      }
      if (url === '/api/fixtures') {
        return { ok: true, status: 200, headers: makeHeaders(), json: async () => clone(defaultFixturesPayload) };
      }
      if (url === '/api/slots') {
        return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({ slots: [] }) };
      }
      if (url === '/api/patch') {
        return { ok: true, status: 200, headers: makeHeaders({ 'X-Active-Patch-Version': '0' }), json: async () => ({}) };
      }
      if (url === '/api/preview') {
        return {
          ok: true,
          status: 200,
          headers: makeHeaders({
            'X-Render-Ms': '12',
            'X-Output-Duration-Sec': '1.0',
            'X-Output-Peak-Dbfs': '-3.0',
            'X-Output-Rms-Dbfs': '-12.0',
            'X-Pre-Ceiling-Peak-Dbfs': '-3.0',
            'X-Crest-Factor-Db': '9.0',
          }),
          arrayBuffer: async () => new ArrayBuffer(16),
        };
      }
      return { ok: false, status: 404, headers: makeHeaders(), json: async () => ({ error: 'not mocked' }) };
    },
  };
  sandbox.window.document = fakeDocument;
  sandbox.globalThis = sandbox;

  const injectNeedle = '  init();\n})();';
  assert(rawAppJs.includes(injectNeedle), 'expected init() needle at end of web/app.js');
  const instrumented = rawAppJs.replace(
    injectNeedle,
    `\n  globalThis.__sw = {
    state, els, CURVED_PARAMS,
    setMode, setShowCliHints, stripCliPresetTip, makePresetButton, previewPresetSummary,
    refreshPresetModifiedBadges, formatValue, renderTelemetry, updateSlotUi, loadFixtures,
    setExtremePhysics, applySculptParams, renderPreview, setSliderModelValue, getSliderModelValue,
    isOffGridValue, toggleSolo, toggleMute, clearSoloMute, updateLayerButtonStates, updateSoloMuteUi,
    sliderRows, __initPromise: init(),
  };\n})();`
  );

  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;
  return { sw, fakeDocument };
}

(async () => {
  // === Area 1 (P01): Single Sound Mode De-Clutter & inert Stage 1 controls ===
  {
    const { sw } = await bootApp();
    assert.strictEqual(sw.state.mode, 'single');
    assert.strictEqual(sw.els.chimeraPanel.classList.contains('is-inactive'), true);
    assert.strictEqual(sw.els.chimeraControlsBody.inert, true);
    assert.strictEqual(sw.els.enableChimeraPanelBtn.hidden, false);
    assert.strictEqual(sw.els.chimeraStatePill.textContent, 'Standby (Single Mode)');
    assert.strictEqual(sw.els.chimeraAlignment.disabled, true);
    for (const r of sw.sliderRows().filter((x) => x.dataset.group === 'chimera')) {
      assert.strictEqual(r.querySelector('input[type="range"]').disabled, true);
      assert.strictEqual(r.querySelector('.s-val').disabled, true);
      assert.strictEqual(r.querySelector('.lock-pin').disabled, true);
    }

    sw.setMode('chimera');
    assert.strictEqual(sw.els.chimeraPanel.classList.contains('is-inactive'), false);
    assert.strictEqual(sw.els.chimeraControlsBody.inert, false);
    assert.strictEqual(sw.els.enableChimeraPanelBtn.hidden, true);
    assert.strictEqual(sw.els.chimeraAlignment.disabled, false);
    for (const r of sw.sliderRows().filter((x) => x.dataset.group === 'chimera')) {
      assert.strictEqual(r.querySelector('input[type="range"]').disabled, false);
    }
  }

  // === Area 2 (P01+P02+P23): CLI/JSON Hints Toggle & Stripped Preset Tips ===
  {
    const { sw, fakeDocument } = await bootApp();
    assert.strictEqual(sw.state.showCliHints, false);
    assert.strictEqual(fakeDocument.body.classList.contains('show-cli-hints'), false);
    assert.strictEqual(sw.els.toggleCliHintsBtn.getAttribute('aria-pressed'), 'false');
    assert.strictEqual(sw.els.toggleCliHintsBtn.textContent, 'Show CLI / JSON Flags');

    // Toggle on via button click and persist across reload
    await sw.els.toggleCliHintsBtn.click();
    assert.strictEqual(sw.state.showCliHints, true);
    assert.strictEqual(fakeDocument.body.classList.contains('show-cli-hints'), true);
    assert.strictEqual(sw.els.toggleCliHintsBtn.getAttribute('aria-pressed'), 'true');
    assert.strictEqual(sw.els.toggleCliHintsBtn.textContent, 'Show CLI / JSON Flags');

    const { sw: reloaded, fakeDocument: reloadedDoc } = await bootApp({ preserveStorage: true });
    assert.strictEqual(reloaded.state.showCliHints, true);
    assert.strictEqual(reloadedDoc.body.classList.contains('show-cli-hints'), true);
    assert.strictEqual(reloaded.els.toggleCliHintsBtn.getAttribute('aria-pressed'), 'true');

    reloaded.setShowCliHints(false);
    assert.strictEqual(reloaded.state.showCliHints, false);
    assert.strictEqual(reloadedDoc.body.classList.contains('show-cli-hints'), false);
    assert.strictEqual(reloaded.els.toggleCliHintsBtn.getAttribute('aria-pressed'), 'false');

    // Preset CLI tips stripped from makePresetButton, #preset-summary, and #preset-guide-list
    for (const slug of ['05_body_only', '06b_hits_only', '06_dust_only']) {
      const soloPreset = sw.state.presets.find((p) => p.slug === slug);
      assert(soloPreset && soloPreset.description.includes('--only-'), `expected real CLI tip on ${slug}`);
      const btn = sw.makePresetButton(soloPreset);
      assert(!btn.title.includes('Tip: on the CLI'), `btn.title leaked CLI tip: ${btn.title}`);
      assert(!btn.title.includes('--only-'), `btn.title leaked --only- flag: ${btn.title}`);
      sw.previewPresetSummary(soloPreset);
      assert(!sw.els.presetSummary.textContent.includes('Tip: on the CLI'));
      assert(!sw.els.presetSummary.textContent.includes('--only-'));
      sw.state.activePresetSlug = slug;
      sw.refreshPresetModifiedBadges();
      assert(!sw.els.presetSummary.textContent.includes('Tip: on the CLI'));
      assert(!sw.els.presetSummary.textContent.includes('--only-'));
    }

    const guideText = [];
    const walkGuide = (node) => {
      if (node.textContent) guideText.push(node.textContent);
      for (const ch of node.children || []) walkGuide(ch);
    };
    walkGuide(sw.els.presetGuideList);
    const fullGuideStr = guideText.join(' ');
    assert(fullGuideStr.includes('Body Only:'), 'preset guide must render presets');
    assert(!fullGuideStr.includes('Tip: on the CLI'), `preset guide leaked CLI tip: ${fullGuideStr}`);
    assert(!fullGuideStr.includes('--only-'), `preset guide leaked --only- flag: ${fullGuideStr}`);
  }

  // === Area 3 (P02): Telemetry Plain-English Labels, Slot Metadata & Fixture Hygiene ===
  {
    const { sw } = await bootApp({
      customFetch: (url) => {
        if (url === '/api/fixtures') {
          return Promise.resolve({
            ok: true,
            status: 200,
            headers: makeHeaders(),
            json: async () => ({
              fixtures: [
                { path: 'fixtures/torture_suite/corner1_02.wav', label: 'torture_suite/corner1_02.wav', builtin: false },
                { path: 'C:\\audio\\torture_suite\\take.wav', label: 'take.wav', builtin: false },
                { path: 'demo:corner1_percussive', label: 'Demo 1: Percussive', builtin: true, slug: 'corner1_percussive' },
                { path: 'fixtures/clean_kick.wav', label: 'clean_kick.wav', builtin: false },
              ],
              exports: [
                { path: 'exports/torture_suite/bad_export.wav', label: 'bad_export.wav', group: 'torture_suite', bytes: 2048 },
                { path: 'exports/my_mix.wav', label: 'my_mix.wav', group: 'top-level', bytes: 4096 },
                { path: 'exports/stems/body.wav', label: 'body.wav', group: 'stems', bytes: 8192 },
              ],
            }),
          });
        }
        return null;
      },
    });

    // 3A. formatValue("pitch_shift_erb", ...) omits (~+0.00 ear-bands) when |erbApprox| < 0.01
    sw.state.pitchUnit = 'st';
    assert.strictEqual(sw.formatValue('pitch_shift_erb', 0.01), '+0.01 st');
    assert.strictEqual(sw.formatValue('pitch_shift_erb', -0.01), '-0.01 st');
    assert.strictEqual(sw.formatValue('pitch_shift_erb', 0.02), '+0.02 st');
    assert.strictEqual(sw.formatValue('pitch_shift_erb', -0.02), '-0.02 st');
    assert(!sw.formatValue('pitch_shift_erb', 0.02).includes('ear-bands'));
    assert.strictEqual(sw.formatValue('pitch_shift_erb', 12), '+12.0 st (~+5.53 ear-bands)');
    assert.strictEqual(sw.formatValue('pitch_shift_erb', -2), '-2.0 st (~-0.86 ear-bands)');

    // 3B. renderTelemetry(): #m-roughness, #m-sub-corr, #m-spread
    const slot = makeSlot('host', 'demo:corner1_percussive', {
      channels: 2,
      profile: {
        ...makeSlot('host').profile,
        roughness_index: 0.1,
        spectral_spread_erb: 4.0,
        mean_erb_centroid: 12.0,
      },
      band_lr_correlation: [0.9],
      band_lr_energy_weights: [1.0],
      band_center_hz: [60],
    });
    sw.state.sculptedRatios = null;
    sw.state.sculptedProfile = null;
    sw.state.sculptedHistogram = [];
    sw.renderTelemetry(slot);
    assert.strictEqual(sw.els.mRoughness.textContent, '10% (Mild)');
    assert.strictEqual(sw.els.mRoughness.title, 'Audible beating / grit percentage (0% = smooth chords, higher % = grittier harmonic rub)');
    assert.strictEqual(sw.els.mSpread.textContent, '~0.9 octaves · Balanced');
    assert.strictEqual(sw.els.mSubCorr.textContent, 'Mono (+0.90)');

    // All #m-sub-corr categories (mono + stereo)
    sw.renderTelemetry(makeSlot('host', 'demo:corner1_percussive', { channels: 1 }));
    assert.strictEqual(sw.els.mSubCorr.textContent, '100% Mono (1.00)');

    for (const [corr, expected] of [
      [0.997, '100% Mono (1.00)'],
      [0.88, 'Mono (+0.88)'],
      [0.52, 'Centered (+0.52)'],
      [0.0, 'Wide Stereo (0.00)'],
      [-0.45, 'Phase Issue (-0.45)'],
    ]) {
      sw.renderTelemetry(
        makeSlot('host', 'demo:corner1_percussive', {
          channels: 2,
          band_lr_correlation: [corr],
          band_lr_energy_weights: [1.0],
          band_center_hz: [60],
        })
      );
      assert.strictEqual(sw.els.mSubCorr.textContent, expected, `corr=${corr}`);
    }

    // Rendered before -> after arrows for #m-roughness, #m-sub-corr, #m-spread
    sw.state.sculptedRatios = [0.45, 0.30, 0.25, 0.25];
    sw.state.sculptedHistogram = Array(48).fill(0.25);
    sw.state.sculptedProfile = {
      centroidErb: 13.0,
      spreadErb: 5.5,
      driftVolatility: 0.06,
      subBassRatio: 0.2,
      transientDensityHz: 2.0,
      inputSubLrCorr: 0.45,
      subLrCorr: 0.98,
    };
    sw.renderTelemetry(slot);
    assert.strictEqual(sw.els.mRoughness.textContent, '10% → 25% (Gritty)');
    assert(sw.els.mRoughness.innerHTML.includes('<span class="nowrap">→ 25%</span>'));
    assert.strictEqual(sw.els.mRoughness.title, 'Audible beating / grit percentage (0% = smooth chords, higher % = grittier harmonic rub)');
    assert.strictEqual(sw.els.mSubCorr.textContent, 'Centered (+0.45) → Mono (+0.98)');
    assert(sw.els.mSubCorr.innerHTML.includes('<span class="nowrap">→ Mono (+0.98)</span>'));
    assert(sw.els.mSpread.textContent.includes('octaves · Balanced'));
    assert(sw.els.mSpread.innerHTML.includes('octaves</span>'));

    // 3C. updateSlotUi friendly Demo 1..4 names, full .title, and title clear on unload
    const demoNames = [
      ['demo:corner1_percussive', 'Demo 1 · Boom-Bap Drum & Sub Loop'],
      ['demo:corner2_polyphonic', 'Demo 2 · Warm Electric-Piano Chord Progression'],
      ['demo:corner3_microtexture', 'Demo 3 · Skittering Creature Granular Foley'],
      ['demo:corner4_subbass', 'Demo 4 · Deep Sub-Bass & Harmonic Pulse'],
    ];
    for (const [uri, friendly] of demoNames) {
      sw.updateSlotUi('host', makeSlot('host', uri));
      assert(sw.els.hostMeta.textContent.startsWith(`${friendly} — `), sw.els.hostMeta.textContent);
      assert(sw.els.hostMeta.title.includes(uri) && sw.els.hostMeta.title.includes('44100 Hz'));
    }
    sw.updateSlotUi('host', makeSlot('host', 'demo:corner2_polyphonic', { was_trimmed: true, original_duration_sec: 12.0 }));
    assert(sw.els.hostMeta.textContent.startsWith('Trimmed to '), sw.els.hostMeta.textContent);
    assert(sw.els.hostMeta.title.includes('demo:corner2_polyphonic') && sw.els.hostMeta.title.includes('trimmed from 12.0s'));
    sw.updateSlotUi('host', null);
    assert.strictEqual(sw.els.hostMeta.title, '', 'updateSlotUi("host", null) must clear meta.title');

    // 3D. loadFixtures() filtering, filteredFixtures[0].path fallback, and Saved Exports optgroup
    const hostOpts = sw.els.hostFixture.options;
    const hostVals = hostOpts.map((o) => o.value);
    assert(!hostVals.some((v) => /torture_suite/i.test(v)), `torture_suite leaked into options: ${hostVals}`);
    assert.strictEqual(sw.els.hostFixture.value, 'demo:corner1_percussive', 'must fall back to filteredFixtures[0].path');
    assert(hostVals.includes('exports/my_mix.wav'));
    assert(hostVals.includes('exports/stems/body.wav'));
    const exportOptgroups = sw.els.hostFixture.children.filter((c) => c.tagName === 'OPTGROUP' && c.label === 'Saved Exports');
    assert.strictEqual(exportOptgroups.length, 1, 'exports must be grouped in one Saved Exports optgroup');
    const exportLabels = exportOptgroups[0].children.map((o) => o.textContent);
    assert(exportLabels.some((t) => t.startsWith('my_mix.wav (')));
    assert(exportLabels.some((t) => t.startsWith('stems/body.wav (')));
  }

  // === Area 4 (P06): Inline Unlock 12x, Clamp Notice Preservation, 0.0005 Step, & 2-Mute Solo Highlight ===
  {
    const { sw, fakeDocument } = await bootApp();
    sw.state.host = makeSlot('host');
    const tsRow = sw.sliderRows().find((r) => r.dataset.param === 'time_stretch');
    const tsInput = tsRow.querySelector('input[type="range"]');

    // 4A. Inline Unlock 12x button click
    assert.strictEqual(sw.els.inlineExtremeTimeBtn.hidden, false);
    await sw.els.inlineExtremeTimeBtn.click();
    assert.strictEqual(sw.state.extremePhysics, true);
    assert.strictEqual(sw.els.extremeCheck.checked, true);
    assert.strictEqual(sw.els.inlineExtremeTimeBtn.hidden, true);
    assert.strictEqual(fakeDocument.activeElement, tsInput);
    assert.strictEqual(sw.els.statusText.textContent, 'Extreme Physics enabled — Time Stretch unlocked up to 12.00x');
    sw.setSliderModelValue(tsRow, 12.0, false);
    assert.strictEqual(sw.getSliderModelValue(tsRow), 12.0);

    // 4B. Clamping notice preserved across renderPreview(), cleared on second render or applySculptParams()
    sw.setSliderModelValue(tsRow, 10.0, false);
    sw.setExtremePhysics(false);
    assert(sw.state.pendingClampNotice && sw.state.pendingClampNotice.includes('Time Stretch'));
    assert(sw.els.statusText.textContent.startsWith('Extreme Physics off — clamped to standard limits: Time Stretch'));
    await sw.renderPreview();
    assert.strictEqual(
      sw.els.statusText.textContent,
      'Preview ready — Extreme Physics off — clamped to standard limits: Time Stretch'
    );
    assert.strictEqual(sw.state.pendingClampNotice, null);
    await sw.renderPreview();
    assert.strictEqual(sw.els.statusText.textContent, 'Preview ready');

    sw.setExtremePhysics(true);
    sw.setSliderModelValue(tsRow, 10.0, false);
    sw.setExtremePhysics(false);
    assert(sw.state.pendingClampNotice !== null);
    sw.applySculptParams(clone(baseDefaults));
    assert.strictEqual(sw.state.pendingClampNotice, null);

    // 4C. CURVED_PARAMS uiStep: 0.0005, 8-decimal quantization, smooth ~0.01x-0.03x stepping in 6.00x-12.00x
    assert.strictEqual(sw.CURVED_PARAMS.time_stretch.uiStep, 0.0005);
    assert.strictEqual(sw.CURVED_PARAMS.dispersion_stretch.uiStep, 0.0005);
    assert.strictEqual(sw.CURVED_PARAMS.squeeze_ratio.uiStep, undefined);
    sw.setExtremePhysics(true, { notifyClamp: false });
    sw.setSliderModelValue(tsRow, 6.0, false);
    const startK = Math.ceil(Number(tsInput.value) / 0.0005);
    let prevM = 6.0;
    for (let k = startK; k <= 2000; k++) {
      const u = Number((k * 0.0005).toFixed(4));
      const m = Number((1.0 * Math.pow(12.0 / 1.0, (Math.min(1, u) - 0.5) * 2)).toFixed(8));
      assert(m - prevM < 0.04, `step jump at k=${k} (u=${u}) too coarse: ${prevM} -> ${m}`);
      sw.setSliderModelValue(tsRow, m, false);
      assert.strictEqual(sw.isOffGridValue(tsRow, sw.getSliderModelValue(tsRow)), false, `off-grid at m=${m}`);
      prevM = m;
    }

    // 4D. 2-Mute solo button highlight & .layer-chip .is-active-layer / .is-silenced
    const makeSoloBtn = (slug, label) => {
      const b = new FakeElement('button', '', fakeDocument);
      b.classList.add('preset-btn');
      b.dataset.slug = slug;
      b.dataset.baseName = label;
      b.textContent = label;
      sw.els.soloPresetButtons.appendChild(b);
      return b;
    };
    const bodyOnlyBtn = makeSoloBtn('05_body_only', 'Body Only');
    const hitsOnlyBtn = makeSoloBtn('06b_hits_only', 'Hits Only');
    const dustOnlyBtn = makeSoloBtn('06_dust_only', 'Dust Only');
    const chipFor = (layer) => fakeDocument.querySelectorAll('.layer-chip').find((c) => c.dataset.layerChip === layer);

    // Mute Hits + Dust -> Body Only highlighted & Body chip .is-active-layer
    sw.toggleMute('transients');
    sw.toggleMute('dust');
    assert.strictEqual(bodyOnlyBtn.classList.contains('active'), true);
    assert.strictEqual(bodyOnlyBtn.getAttribute('aria-pressed'), 'true');
    assert.strictEqual(hitsOnlyBtn.classList.contains('active'), false);
    assert.strictEqual(dustOnlyBtn.classList.contains('active'), false);
    assert.strictEqual(chipFor('tonal').classList.contains('is-active-layer'), true);
    assert.strictEqual(chipFor('tonal').classList.contains('is-silenced'), false);
    assert.strictEqual(chipFor('transients').classList.contains('is-silenced'), true);
    assert.strictEqual(chipFor('dust').classList.contains('is-silenced'), true);

    // Clear and test [S] Solo Hits -> Hits Only highlighted
    sw.clearSoloMute();
    assert.strictEqual(bodyOnlyBtn.classList.contains('active'), false);
    assert.strictEqual(chipFor('tonal').classList.contains('is-active-layer'), false);
    assert.strictEqual(chipFor('transients').classList.contains('is-silenced'), false);

    sw.toggleSolo('transients');
    assert.strictEqual(hitsOnlyBtn.classList.contains('active'), true);
    assert.strictEqual(hitsOnlyBtn.getAttribute('aria-pressed'), 'true');
    assert.strictEqual(chipFor('transients').classList.contains('is-active-layer'), true);
    assert.strictEqual(chipFor('tonal').classList.contains('is-silenced'), true);
    assert.strictEqual(chipFor('dust').classList.contains('is-silenced'), true);
  }
})();
"#;

    let harness = harness_template.replace("__SOLO_PRESETS_JSON__", &solo_presets_json);
    let mut child = Command::new("node")
        .arg("-")
        .current_dir(manifest_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn node");
    {
        let mut stdin = child.stdin.take().expect("node stdin");
        stdin
            .write_all(harness.as_bytes())
            .expect("write JS harness to node stdin");
    }
    let eval_out = child.wait_with_output().expect("wait for node");
    assert!(
        eval_out.status.success(),
        "Round 33b Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

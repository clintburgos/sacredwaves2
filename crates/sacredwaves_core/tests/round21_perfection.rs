//! Black-box Round 21 acceptance and regression tests covering universal CLI/Web JSON patch replay, Workbench bit-depth string parsing, directory/user-preset export, plain-English copy, solo-clears-mute, bypassed modified styling, distinct Save A/B labels, slot WAV downloads, reset-after-bounce persistence, and donor bounce lineage.

#![warn(missing_docs)]

use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use sacredwaves_core::presets::merge_sculpt_patch_json;
use sacredwaves_core::SculptParams;

fn extract_js_string_array(source: &str, const_name: &str) -> BTreeSet<String> {
    let needle = format!("const {const_name} = [");
    let start = source
        .find(&needle)
        .unwrap_or_else(|| panic!("missing '{needle}'"));
    let body = &source[start + needle.len()..];
    let end = body
        .find("];")
        .unwrap_or_else(|| panic!("missing '];' for {const_name}"));
    let mut keys = BTreeSet::new();
    for part in body[..end].split('"').skip(1).step_by(2) {
        keys.insert(part.to_string());
    }
    keys
}

fn extract_rust_slice_keys(source: &str, const_name: &str) -> BTreeSet<String> {
    let needle = format!("const {const_name}: &[&str] = &[");
    let start = source
        .find(&needle)
        .unwrap_or_else(|| panic!("missing '{needle}'"));
    let body = &source[start + needle.len()..];
    let end = body
        .find("];")
        .unwrap_or_else(|| panic!("missing '];' for {const_name}"));
    let mut keys = BTreeSet::new();
    for part in body[..end].split('"').skip(1).step_by(2) {
        keys.insert(part.to_string());
    }
    keys
}

#[test]
fn presets_round21_root_readonly_keys_parity_and_alignment_hint() {
    let presets_rs = include_str!("../src/presets.rs");
    let app_js = include_str!("../web/app.js");

    let rust_keys = extract_rust_slice_keys(presets_rs, "ROOT_READONLY_KEYS");
    let js_keys = extract_js_string_array(app_js, "ROOT_READONLY_KEYS");

    for required in [
        "host_path",
        "donor_path",
        "mutation_seed",
        "items",
        "stems",
        "out_dir",
        "count",
        "failed_count",
        "errors",
        "renders",
    ] {
        assert!(
            rust_keys.contains(required),
            "presets.rs ROOT_READONLY_KEYS missing '{required}'"
        );
        assert!(
            js_keys.contains(required),
            "web/app.js ROOT_READONLY_KEYS missing '{required}'"
        );
    }
    assert_eq!(
        rust_keys, js_keys,
        "presets.rs and web/app.js ROOT_READONLY_KEYS must match in exact lockstep"
    );
    assert!(
        !rust_keys.contains("alignment") && !js_keys.contains("alignment"),
        "ROOT_READONLY_KEYS must NOT contain 'alignment' (nested under chimera.alignment)"
    );

    let base = SculptParams::default();

    // Chimera --json envelope with host_path, donor_path, mutation_seed, bit_depth
    let chimera_json = r#"{
      "schema_version": 1,
      "host_path": "demo:corner2_polyphonic",
      "donor_path": "demo:corner1_percussive",
      "output_path": "out.wav",
      "bit_depth": "24-bit PCM",
      "recipe": "body_x_drum_hits",
      "preset": null,
      "mutation_seed": 42,
      "chimera": { "alignment": "loop", "body_from_donor": 0.65 },
      "params": {
        "output_gain_db": -1.5,
        "macros": { "tonal_mix": 0.9 }
      }
    }"#;
    let (p_ch, c_ch) = merge_sculpt_patch_json(&base, None, chimera_json)
        .expect("chimera --json shape must merge cleanly");
    assert!((p_ch.output_gain_db - (-1.5)).abs() < 1e-12);
    assert!((p_ch.macros.tonal_mix - 0.9).abs() < 1e-12);
    assert!((c_ch.expect("chimera params").body_from_donor - 0.65).abs() < 1e-12);

    // Batch stems --json envelope with items, out_dir, count, failed_count, mutation_seed
    let stems_batch_json = r#"{
      "schema_version": 1,
      "out_dir": "exports/stems",
      "bit_depth": "32-bit Float",
      "preset": "09_dusty_lofi_cassette",
      "mutation_seed": 7,
      "count": 2,
      "failed_count": 0,
      "warnings": [],
      "errors": [],
      "params": {
        "output_gain_db": -2.5,
        "macros": { "dust_mix": 1.25 }
      },
      "items": [
        { "input_path": "a.wav", "render_ms": 12, "stems": [] }
      ]
    }"#;
    let (p_st, c_st) = merge_sculpt_patch_json(&base, None, stems_batch_json)
        .expect("stems batch --json shape must merge cleanly");
    assert!(c_st.is_none());
    assert!((p_st.output_gain_db - (-2.5)).abs() < 1e-12);
    assert!((p_st.macros.dust_mix - 1.25).abs() < 1e-12);

    // Mis-nested root "alignment" must still be rejected with chimera.alignment hint
    let err = merge_sculpt_patch_json(&base, None, r#"{"alignment":"loop"}"#)
        .expect_err("root alignment must still fail");
    let msg = err.to_string();
    assert!(
        msg.contains("chimera.alignment"),
        "expected 'chimera.alignment' diagnostic for root alignment, got: {msg}"
    );
}

#[test]
fn web_ui_round21_static_and_behavioral_harness() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");
    let app_js = include_str!("../web/app.js");

    // 1. Plain-English #help-pitch_shift_erb and arrow-key canvas readout copy
    assert!(
        index_html.contains(
            r#"Semitones keeps chords and melodies in tune; ERB Warp shifts along ear-spaced pitch bands, bending overtones into metallic bell or glass timbres<span class="cli-hint"> (CLI: <span class="nowrap">--pitch-semitones</span> / <span class="nowrap">--pitch-erb</span> · JSON: macros.pitch_shift_semitones / macros.pitch_shift_erb)</span>."#
        ),
        "#help-pitch_shift_erb must contain Round 21 plain-English copy"
    );
    assert!(
        !index_html.contains("inner-ear critical-band spacing"),
        "stale 'inner-ear critical-band spacing' must be removed from index.html"
    );
    assert!(
        index_html.contains("(← / → arrow keys)"),
        "#canvas-hover-readout in index.html must use (← / → arrow keys)"
    );
    assert!(
        !index_html.contains("(ArrowLeft/ArrowRight)"),
        "index.html must not contain '(ArrowLeft/ArrowRight)'"
    );
    assert!(
        !app_js.contains("(ArrowLeft/ArrowRight)"),
        "app.js must not contain '(ArrowLeft/ArrowRight)'"
    );

    // 2. Distinct accessible names on #snap-a-btn / #snap-b-btn vs #save-snap-a-btn / #save-snap-b-btn
    let snap_a_line = index_html
        .lines()
        .find(|l| l.contains(r#"id="snap-a-btn""#))
        .expect("#snap-a-btn line");
    let snap_b_line = index_html
        .lines()
        .find(|l| l.contains(r#"id="snap-b-btn""#))
        .expect("#snap-b-btn line");
    let save_snap_a_line = index_html
        .lines()
        .find(|l| l.contains(r#"id="save-snap-a-btn""#))
        .expect("#save-snap-a-btn line");
    let save_snap_b_line = index_html
        .lines()
        .find(|l| l.contains(r#"id="save-snap-b-btn""#))
        .expect("#save-snap-b-btn line");
    assert!(snap_a_line.contains(r#"aria-label="Save Snapshot A""#));
    assert!(!snap_a_line.contains("aria-pressed"));
    assert!(snap_b_line.contains(r#"aria-label="Save Snapshot B""#));
    assert!(!snap_b_line.contains("aria-pressed"));
    assert!(save_snap_a_line.contains(r#"aria-label="Write Current Settings to Snapshot A""#));
    assert!(save_snap_b_line.contains(r#"aria-label="Write Current Settings to Snapshot B""#));

    // 3. Save Slot WAV buttons present in Host and Donor headers
    let dl_host_line = index_html
        .lines()
        .find(|l| l.contains(r#"id="download-host-slot-btn""#))
        .expect("#download-host-slot-btn in index.html");
    let dl_donor_line = index_html
        .lines()
        .find(|l| l.contains(r#"id="download-donor-slot-btn""#))
        .expect("#download-donor-slot-btn in index.html");
    assert!(dl_host_line.contains("Save Slot WAV") && dl_host_line.contains("disabled hidden"));
    assert!(dl_donor_line.contains("Save Slot WAV") && dl_donor_line.contains("disabled hidden"));

    // 4. Bypassed chamber modified vs unmodified styling in style.css
    for css_rule in [
        ".chamber-panel.is-bypassed .slider-row:not(.is-bypass-exempt) .s-val {\n  color: var(--muted-dim);\n}",
        ".chamber-panel.is-bypassed .slider-row.is-modified:not(.is-bypass-exempt) .s-head label {\n  color: var(--muted-dim);\n}",
        ".chamber-panel.is-bypassed .slider-row.is-modified:not(.is-bypass-exempt) .s-val {\n  color: #e5c77b;\n  border-color: rgba(245, 158, 11, 0.38);\n}",
        ".chamber-panel.is-bypassed .slider-row:not(.is-bypass-exempt) input[type=\"range\"]::-webkit-slider-thumb {\n  background: #e2e8f0;\n  border: 2px solid #090c12;",
        ".chamber-panel.is-bypassed .slider-row.is-modified:not(.is-bypass-exempt) input[type=\"range\"]::-webkit-slider-thumb {\n  background: #edd28a;\n  border: 2px solid #090c12;",
        ".chamber-panel.is-bypassed .slider-row:not(.is-bypass-exempt) input[type=\"range\"]::-moz-range-thumb {\n  background: #e2e8f0;\n  border: 2px solid #090c12;",
        ".chamber-panel.is-bypassed .slider-row.is-modified:not(.is-bypass-exempt) input[type=\"range\"]::-moz-range-thumb {\n  background: #edd28a;\n  border: 2px solid #090c12;",
    ] {
        assert!(
            style_css.contains(css_rule),
            "expected Round 21 bypassed chamber CSS rule in style.css:\n{css_rule}"
        );
    }

    // 5. Static checks on toggleSolo mute auto-clear & resetAfterBounce persistence
    let toggle_solo_start = app_js
        .find("function toggleSolo(layer)")
        .expect("toggleSolo in app.js");
    let toggle_solo_end = app_js[toggle_solo_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - toggle_solo_start);
    let toggle_solo_fn = &app_js[toggle_solo_start..toggle_solo_start + toggle_solo_end];
    assert!(
        toggle_solo_fn.contains("state.mute[layer] = false"),
        "toggleSolo must auto-clear state.mute[layer] = false"
    );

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
    for (const fn of (this._listeners[ev.type] || [])) fn(ev);
  }
  async click(evOverrides = {}) {
    if (this.tagName === 'A') {
      downloads.push({ href: this.href, download: this.download });
    }
    for (const fn of (this._listeners.click || [])) {
      await fn({ type: 'click', preventDefault() {}, ...evOverrides });
    }
  }
  closest(sel) {
    let cur = this;
    while (cur) {
      if (sel.startsWith('.') && cur.classList.contains(sel.slice(1))) return cur;
      if (sel.startsWith('#') && cur.id === sel.slice(1)) return cur;
      cur = cur.parentElement;
    }
    return null;
  }
  querySelector(sel) { return this.querySelectorAll(sel)[0] || null; }
  querySelectorAll(sel) {
    const out = [];
    const match = (el) => {
      if (sel === 'input[type="range"]') return el.tagName === 'INPUT' && el.type === 'range';
      if (sel === 'label') return el.tagName === 'LABEL';
      if (sel === '.s-val') return el.classList.contains('s-val');
      if (sel === '.s-val-text') return el.classList.contains('s-val-text');
      if (sel === '.s-help') return el.classList.contains('s-help');
      if (sel.startsWith('.')) return el.classList.contains(sel.slice(1));
      if (sel.startsWith('#')) return el.id === sel.slice(1);
      return false;
    };
    const walk = (node) => {
      for (const ch of node.children) {
        if (match(ch)) out.push(ch);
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
  pause() { this.paused = true; }
  play() { this.paused = false; return Promise.resolve(); }
  load() {}
  showModal() { this.open = true; }
  close() { this.open = false; }
  getBoundingClientRect() { return { left: 0, top: 0, width: this.clientWidth, height: this.clientHeight }; }
  getContext(kind) { return kind === '2d' ? this._ctx2d : null; }
}

const downloads = [];
const createdBlobs = [];
const analyzedUrls = [];
const byId = new Map();
const sliderRows = [];
const allClasses = new Map();
const docListeners = {};
const getEl = (id, tag = 'div') => {
  if (!byId.has(id)) byId.set(id, new FakeElement(tag, id));
  return byId.get(id);
};

// Seed elements whose initial HTML attributes/text are checked by JS
const pitchHelpText = 'Semitones keeps chords and melodies in tune; ERB Warp shifts along ear-spaced pitch bands, bending overtones into metallic bell or glass timbres (CLI: --pitch-semitones / --pitch-erb).';
getEl('help-pitch_shift_erb', 'p').textContent = pitchHelpText;
getEl('reset-after-bounce', 'input').checked = true;
getEl('download-host-slot-btn', 'button').hidden = true;
getEl('download-host-slot-btn', 'button').disabled = true;
getEl('download-donor-slot-btn', 'button').hidden = true;
getEl('download-donor-slot-btn', 'button').disabled = true;
getEl('snap-a-btn', 'button').setAttribute('aria-label', 'Save Snapshot A');
getEl('snap-b-btn', 'button').setAttribute('aria-label', 'Save Snapshot B');

const fakeDocument = {
  body: new FakeElement('body', ''),
  activeElement: null,
  getElementById(id) {
    let tag = 'div';
    if (id.includes('btn') || id.startsWith('v-')) tag = 'button';
    if (id.includes('checkbox') || id === 'auto-preview' || id === 'loop-toggle' || id === 'extreme-physics' || id === 'sub-mono-fold' || id === 'preserve-transient-crest' || id === 'bypass-ceiling' || id === 'sync-patch-toggle' || id === 'reset-after-bounce') tag = 'input';
    if (id === 'erb-canvas') tag = 'canvas';
    if (id === 'preview-audio') tag = 'audio';
    const el = getEl(id, tag);
    if (tag === 'input' && id !== 'host-file' && id !== 'donor-file' && id !== 'import-patch-file' && id !== 'export-filename' && id !== 'mutate-seed-input' && id !== 'host-max-sec' && id !== 'donor-max-sec') {
      el.type = 'checkbox';
    }
    return el;
  },
  querySelector(sel) {
    if (sel.startsWith('.slider-row[data-param="')) {
      const p = sel.match(/data-param="([^"]+)"/)?.[1];
      return sliderRows.find((r) => r.dataset.param === p) || null;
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

  fakeDocument.body.appendChild(row);
  sliderRows.push(row);
}

const soloBtns = ['tonal', 'transients', 'dust'].map((layer) => {
  const b = new FakeElement('button', '');
  b.classList.add('sm-btn', 'solo-btn');
  b.dataset.layer = layer;
  return b;
});
const muteBtns = ['tonal', 'transients', 'dust'].map((layer) => {
  const b = new FakeElement('button', '');
  b.classList.add('sm-btn', 'mute-btn');
  b.dataset.layer = layer;
  return b;
});

const legLayers = new FakeElement('span', '');
legLayers.classList.add('leg-layers');
allClasses.set('.leg-layers', [legLayers]);
allClasses.set('.slider-row', sliderRows);
allClasses.set('.lock-pin', []);
allClasses.set('.solo-btn', soloBtns);
allClasses.set('.mute-btn', muteBtns);
allClasses.set('.layer-chip', []);
allClasses.set('.chamber-bypass', []);
allClasses.set('.chamber-reset', []);
allClasses.set('.chamber-mutate', []);
allClasses.set('.preset-btn', []);
allClasses.set('.ab-toggle', []);
allClasses.set('.quick-corner-btn', []);
allClasses.set('[data-canvas-view]', []);
allClasses.set('[data-scale-mode]', []);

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
    { slug: '01_unedited_rebuild', name: 'Unedited Rebuild', description: 'Ref', params: clone(baseDefaults) },
  ],
  chimera_recipes: [
    {
      slug: 'body_x_drum_hits',
      name: 'Body \u00d7 Drum Hits',
      description: 'Blend body and hits',
      params: clone(baseDefaults),
      chimera: {
        alignment: 'loop',
        body_from_donor: 0,
        drift_from_donor: 0.15,
        transients_from_donor: 1,
        dust_from_donor: 0.35,
        extreme_physics: false,
      },
    },
  ],
  ranges: null,
};

const fetchHandler = async (url) => {
  if (url === '/api/analyze') analyzedUrls.push(url);
  if (url === '/api/presets') return { ok: true, status: 200, json: async () => defaultPresetsPayload };
  if (url === '/api/fixtures') return { ok: true, status: 200, json: async () => ({ fixtures: [], exports: [] }) };
  if (url === '/api/slots') return { ok: true, status: 200, json: async () => ({ slots: [] }) };
  if (url.startsWith('/api/patch')) {
    return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => baseDefaults };
  }
  return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => ({}), arrayBuffer: async () => new ArrayBuffer(16) };
};

const fakeWindow = {
  devicePixelRatio: 1,
  addEventListener() {},
  matchMedia: () => ({ matches: false }),
  AudioContext: class {
    constructor() { this.destination = {}; this.currentTime = 0; this.state = 'running'; }
    createGain() { return { gain: { value: 1, setValueAtTime() {}, setTargetAtTime() {}, cancelScheduledValues() {} }, connect() {}, disconnect() {} }; }
    createBiquadFilter() { return { type: '', frequency: { value: 0 }, Q: { value: 0 }, connect() {}, disconnect() {} }; }
    createBufferSource() { return { buffer: null, loop: false, connect() {}, start() {}, stop() {}, disconnect() {}, onended: null }; }
    decodeAudioData() { return Promise.resolve({ duration: 0.5, sampleRate: 44100, numberOfChannels: 1, length: 100, getChannelData: () => new Float32Array(100) }); }
    resume() { return Promise.resolve(); }
  },
};

const storage = new Map();
let blobSeq = 0;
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
  URL: {
    createObjectURL: (blob) => {
      blobSeq += 1;
      const u = `blob:test/${blobSeq}`;
      createdBlobs.push({ url: u, blob });
      return u;
    },
    revokeObjectURL() {},
  },
  Blob: class { constructor(parts, opts) { this.parts = parts; this.opts = opts; } },
  AbortController: class { constructor() { this.signal = {}; } abort() {} },
  requestAnimationFrame: () => 1,
  cancelAnimationFrame() {},
  setTimeout,
  clearTimeout,
  setInterval: () => 1,
  clearInterval() {},
  performance: { now: () => Date.now() },
  Date,
  Math,
  Number,
  String,
  Boolean,
  Array,
  Object,
  JSON,
  Set,
  Map,
  Promise,
  Error,
  Float32Array,
  encodeURIComponent,
  decodeURIComponent,
  console,
};
sandbox.window.localStorage = sandbox.localStorage;
sandbox.globalThis = sandbox;

const injectNeedle = '\n  init();\n})();';
assert(rawAppJs.includes(injectNeedle), 'expected init() at end of app.js');
const instrumented = rawAppJs.replace(
  injectNeedle,
  `\n  globalThis.__sw = {
    state, els, collectRawState,
    importJsonPatchText, renderUserPresets,
    saveLocalState, restoreLocalState,
    toggleSolo, toggleMute,
    updateSlotUi, updateActionButtonsState,
    setPitchUnit, setCanvasView, defaultCanvasReadoutText,
    __initPromise: init(),
  };\n})();`
);

(async () => {
  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;

  // --- Item 1: Universal CLI --json patch import in Web UI (chimera, sculpt --mutate, stems single/batch) ---
  const cliChimeraJson = {
    schema_version: 1,
    host_path: 'demo:corner2_polyphonic',
    donor_path: 'demo:corner1_percussive',
    output_path: 'out.wav',
    bit_depth: '24-bit PCM',
    recipe: 'body_x_drum_hits',
    preset: null,
    mutation_seed: 77,
    render_ms: 15,
    sample_rate: 48000,
    channels: 2,
    total_samples: 48000,
    duration_sec: 1.0,
    rms: 0.1,
    peak: 0.5,
    rms_dbfs: -20,
    peak_dbfs: -6,
    pre_ceiling_peak_dbfs: -6,
    crest_factor_db: 14,
    clipped_samples: 0,
    ceiling_samples: 0,
    limited_samples: 0,
    over_0dbfs_samples: 0,
    layer_energies: [1, 1, 1],
    layer_percentages: [33, 33, 34],
    layer_mask: { tonal: true, transients: true, dust: false },
    warnings: [],
    chimera: { alignment: 'stretch', body_from_donor: 0.45, drift_from_donor: 0.2, transients_from_donor: 0.8, dust_from_donor: 0.1, extreme_physics: false },
    params: { ...clone(baseDefaults), output_gain_db: -2.0 },
    per_channel: [],
  };
  assert.strictEqual(sw.importJsonPatchText(JSON.stringify(cliChimeraJson), 'chimera.json'), true);
  assert.strictEqual(sw.state.mode, 'chimera');
  assert.strictEqual(sw.els.chimeraAlignment.value, 'stretch');
  assert.strictEqual(sw.collectRawState().params.output_gain_db, -2.0);

  const cliSculptMutateJson = {
    schema_version: 1,
    input_path: 'demo:corner1',
    output_path: 'mut.wav',
    bit_depth: '16-bit PCM',
    preset: '01_unedited_rebuild',
    mutation_seed: 99,
    render_ms: 10,
    layer_mask: { tonal: true, transients: true, dust: true },
    warnings: [],
    params: { ...clone(baseDefaults), output_gain_db: -3.5 },
  };
  assert.strictEqual(sw.importJsonPatchText(JSON.stringify(cliSculptMutateJson), 'sculpt.json'), true);
  assert.strictEqual(sw.collectRawState().params.output_gain_db, -3.5);

  const cliStemsBatchJson = {
    schema_version: 1,
    out_dir: 'exports/stems',
    bit_depth: '32-bit Float',
    preset: '01_unedited_rebuild',
    mutation_seed: 12,
    count: 2,
    failed_count: 0,
    layer_mask: { tonal: true, transients: false, dust: true },
    warnings: [],
    errors: [],
    params: { ...clone(baseDefaults), output_gain_db: -4.25 },
    items: [{ input_path: 'a.wav', render_ms: 8, stems: [] }],
  };
  assert.strictEqual(sw.importJsonPatchText(JSON.stringify(cliStemsBatchJson), 'stems_batch.json'), true);
  assert.strictEqual(sw.collectRawState().params.output_gain_db, -4.25);

  // Root alignment must still be rejected with chimera.alignment hint
  sw.els.errorMsg.textContent = '';
  assert.strictEqual(sw.importJsonPatchText(JSON.stringify({ alignment: 'loop' }), 'bad_align.json'), false);
  assert.match(sw.els.errorMsg.textContent, /chimera\.alignment/);

  // --- Item 2: renderUserPresets() 1-click JSON export button without loading audio or /api/analyze ---
  const customPatch = {
    schema_version: 1,
    mode: 'single',
    params: { ...clone(baseDefaults), output_gain_db: -6.0 },
    layer_mask: { tonal: true, transients: true, dust: true },
    bypassed: { macros: false, nonlinear: false, psycho: false, chimera: false, output: false },
  };
  sw.state.userPresets = [{ name: 'My Warm Tape / 01', patch: customPatch }];
  sw.state.host = null;
  sw.state.donor = null;
  const stateBeforeExport = JSON.stringify(sw.collectRawState());
  sw.renderUserPresets();

  const wraps = sw.els.userPresetButtons.children;
  assert.strictEqual(wraps.length, 1);
  const chipBtns = wraps[0].children;
  assert.strictEqual(chipBtns.length, 3, 'user preset chip must contain [Load, Export ⇩, Delete ×]');
  const expBtn = chipBtns[1];
  assert.strictEqual(expBtn.textContent, '⇩');
  assert.strictEqual(expBtn.getAttribute('aria-label'), "Export User Preset 'My Warm Tape / 01' as JSON");
  assert.strictEqual(expBtn.title, "Download 'My Warm Tape / 01' patch JSON without loading audio");

  const dlCountBefore = downloads.length;
  const analyzeCountBefore = analyzedUrls.length;
  await expBtn.click();
  assert.strictEqual(downloads.length, dlCountBefore + 1);
  assert.strictEqual(downloads[downloads.length - 1].download, 'My_Warm_Tape_01.json');
  assert.strictEqual(analyzedUrls.length, analyzeCountBefore, 'export must not call /api/analyze');
  assert.strictEqual(sw.state.host, null, 'export must not load demo audio into host');
  assert.strictEqual(JSON.stringify(sw.collectRawState()), stateBeforeExport, 'export must not mutate state');
  const lastBlob = createdBlobs[createdBlobs.length - 1].blob;
  assert.strictEqual(lastBlob.opts.type, 'application/json');
  assert.deepStrictEqual(JSON.parse(lastBlob.parts[0]), customPatch);

  // --- Item 3: setPitchUnit preserves #help-pitch_shift_erb & defaultCanvasReadoutText uses (← / → arrow keys) ---
  const helpPitchEl = fakeDocument.getElementById('help-pitch_shift_erb');
  sw.setPitchUnit('erb', false);
  assert.strictEqual(helpPitchEl.textContent, pitchHelpText);
  sw.setPitchUnit('st', false);
  assert.strictEqual(helpPitchEl.textContent, pitchHelpText);

  for (const view of ['spectrum', 'layers', 'waveform']) {
    sw.setCanvasView(view, false);
    const txt = sw.defaultCanvasReadoutText();
    assert(txt.includes('(← / → arrow keys)'), `view '${view}' readout must include '(← / → arrow keys)', got: ${txt}`);
    assert(!txt.includes('ArrowLeft') && !txt.includes('ArrowRight'), `view '${view}' readout must not mention ArrowLeft/ArrowRight`);
  }

  // --- Item 4: toggleSolo(layer) auto-clears state.mute[layer] = false ---
  for (const layer of ['tonal', 'transients', 'dust']) {
    sw.state.solo[layer] = false;
    sw.state.mute[layer] = true;
    sw.toggleSolo(layer);
    assert.strictEqual(sw.state.solo[layer], true, `${layer} solo must become true`);
    assert.strictEqual(sw.state.mute[layer], false, `${layer} mute must auto-clear when solo enabled`);
  }

  // --- Item 8A: Save Slot WAV button gating & /api/original?slot=...&bit_depth=24 download ---
  sw.updateSlotUi('host', null);
  sw.updateSlotUi('donor', null);
  assert.strictEqual(sw.els.downloadHostSlotBtn.hidden, true);
  assert.strictEqual(sw.els.downloadHostSlotBtn.disabled, true);
  assert.strictEqual(sw.els.downloadDonorSlotBtn.hidden, true);
  assert.strictEqual(sw.els.downloadDonorSlotBtn.disabled, true);

  sw.updateSlotUi('host', {
    id: 'host',
    path: 'demo:corner1_percussive',
    cli_path: 'demo:corner1_percussive',
    duration_sec: 1.0,
    sample_rate: 44100,
    channels: 2,
    peak_dbfs: -3.0,
    rms_dbfs: -12.0,
    lineage: 'BounceHost (#1)',
    bounced_from: 'host (demo:corner1_percussive)',
  });
  sw.updateSlotUi('donor', {
    id: 'donor',
    path: 'my_donor.m4a',
    cli_path: 'my_donor.m4a',
    duration_sec: 1.0,
    sample_rate: 44100,
    channels: 2,
    peak_dbfs: -3.0,
    rms_dbfs: -12.0,
    lineage: 'BounceDonor (#2)',
    bounced_from: 'donor (my_donor.m4a)',
  });

  assert.strictEqual(sw.els.downloadHostSlotBtn.hidden, false);
  assert.strictEqual(sw.els.downloadHostSlotBtn.disabled, false);
  assert.strictEqual(sw.els.downloadDonorSlotBtn.hidden, false);
  assert.strictEqual(sw.els.downloadDonorSlotBtn.disabled, false);

  await sw.els.downloadHostSlotBtn.click();
  assert.deepStrictEqual(downloads[downloads.length - 1], {
    href: '/api/original?slot=host',
    download: 'corner1_percussive_slotA.wav',
  });
  await sw.els.downloadDonorSlotBtn.click();
  assert.deepStrictEqual(downloads[downloads.length - 1], {
    href: '/api/original?slot=donor',
    download: 'my_donor_slotB.wav',
  });

  // --- Item 8C: #sticky-bounce-badge shows A: ... · B: ... / A: ... / B: ... with full bounced_from in .title ---
  assert.strictEqual(sw.els.stickyBounceBadge.hidden, false);
  assert.strictEqual(sw.els.stickyBounceBadge.textContent, 'A: BounceHost (#1) · B: BounceDonor (#2)');
  assert.strictEqual(
    sw.els.stickyBounceBadge.title,
    'A: BounceHost (#1) · From: host (demo:corner1_percussive) | B: BounceDonor (#2) · From: donor (my_donor.m4a)'
  );

  sw.updateSlotUi('donor', { ...sw.state.donor, lineage: null, bounced_from: null });
  assert.strictEqual(sw.els.stickyBounceBadge.hidden, false);
  assert.strictEqual(sw.els.stickyBounceBadge.textContent, 'A: BounceHost (#1)');
  assert.strictEqual(sw.els.stickyBounceBadge.title, 'A: BounceHost (#1) · From: host (demo:corner1_percussive)'
    .replace('A: ', ''));

  sw.updateSlotUi('host', null);
  sw.updateSlotUi('donor', {
    ...sw.state.donor,
    lineage: 'BounceDonor (#2)',
    bounced_from: 'donor (my_donor.m4a)',
  });
  assert.strictEqual(sw.els.stickyBounceBadge.hidden, false);
  assert.strictEqual(sw.els.stickyBounceBadge.textContent, 'B: BounceDonor (#2)');
  assert.strictEqual(sw.els.stickyBounceBadge.title, 'BounceDonor (#2) · From: donor (my_donor.m4a)');

  sw.updateSlotUi('donor', null);
  assert.strictEqual(sw.els.stickyBounceBadge.hidden, true);
  assert.strictEqual(sw.els.stickyBounceBadge.textContent, '');

  // --- Item 8B: #reset-after-bounce persisted in saveLocalState/restoreLocalState & change listener ---
  assert.strictEqual(sw.els.resetAfterBounce.checked, true);
  sw.els.resetAfterBounce.checked = false;
  sw.els.resetAfterBounce.dispatchEvent({ type: 'change' });
  const savedJson = JSON.parse(storage.get('sacredwaves_workbench_v3'));
  assert.strictEqual(savedJson.resetAfterBounce, false, 'change listener must persist resetAfterBounce: false');

  sw.els.resetAfterBounce.checked = true;
  sw.restoreLocalState();
  assert.strictEqual(sw.els.resetAfterBounce.checked, false, 'restoreLocalState must restore resetAfterBounce: false');

  sw.els.resetAfterBounce.checked = true;
  sw.els.resetAfterBounce.dispatchEvent({ type: 'change' });
  sw.els.resetAfterBounce.checked = false;
  sw.restoreLocalState();
  assert.strictEqual(sw.els.resetAfterBounce.checked, true, 'restoreLocalState must restore resetAfterBounce: true');
})();
"#;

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
        "Web UI Round 21 Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

#[cfg(feature = "workbench")]
mod workbench_round21_tests {
    use std::fs;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use sacredwaves_core::workbench_server::serve_workbench_with_hook;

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

    fn post_json(addr: SocketAddr, path: &str, body: &str) -> (String, Vec<u8>) {
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let mut client = TcpStream::connect(addr).unwrap();
        let _ = client.set_read_timeout(Some(Duration::from_secs(30)));
        client.write_all(req.as_bytes()).unwrap();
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

    #[test]
    fn http_round21_accepts_cli_bit_depth_labels_and_cli_json_envelopes() {
        let tmp = TempDirGuard::new("sacredwaves_r21_http");
        let addr = start_server(&tmp.0);

        let (ha, _) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.15}"#,
        );
        assert!(ha.starts_with("HTTP/1.1 200 OK"));
        let (hb, _) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner2","slot":"donor","max_seconds":0.15}"#,
        );
        assert!(hb.starts_with("HTTP/1.1 200 OK"));

        // Valid CLI --json bit_depth labels across /api/patch, /api/preview, and /api/export
        for ep in ["/api/patch", "/api/preview", "/api/export"] {
            for label in [
                "16-bit PCM",
                "24-bit PCM",
                "32-bit Float",
                "24-bit pcm",
                "32-bit float",
            ] {
                let body = if ep == "/api/patch" {
                    format!(
                        r#"{{"schema_version":1,"host_path":"demo:corner1","donor_path":"demo:corner2","mutation_seed":7,"bit_depth":"{label}","items":[],"params":{{"output_gain_db":-1.0}}}}"#
                    )
                } else {
                    format!(
                        r#"{{"host_id":"host","bit_depth":"{label}","params":{{"output_gain_db":-1.0}}}}"#
                    )
                };
                let (hdr, resp) = post_json(addr, ep, &body);
                assert!(
                    hdr.starts_with("HTTP/1.1 200 OK"),
                    "{ep} with bit_depth='{label}' must succeed, got:\n{hdr}\n{}",
                    String::from_utf8_lossy(&resp)
                );
            }

            // Invalid bit_depth values must still be rejected with 400 Bad Request
            for bad in [r#""24f""#, r#""8""#, "8"] {
                let body = if ep == "/api/patch" {
                    format!(r#"{{"bit_depth":{bad},"params":{{"output_gain_db":0.0}}}}"#)
                } else {
                    format!(r#"{{"host_id":"host","bit_depth":{bad}}}"#)
                };
                let (hdr, resp) = post_json(addr, ep, &body);
                assert!(
                    hdr.starts_with("HTTP/1.1 400 Bad Request"),
                    "{ep} with invalid bit_depth={bad} must return 400, got:\n{hdr}\n{}",
                    String::from_utf8_lossy(&resp)
                );
            }
        }
    }
}

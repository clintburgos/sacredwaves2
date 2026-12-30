//! Black-box Round 22 acceptance and regression tests covering lossless auto-32f slot WAV downloads, CLI filename parity, inclusive transient copy, sub-step stretch precision, Pitch Mode feedback, preset-aware mirror conflict warnings, and persistent bounce-undo snapshots.

#![warn(missing_docs)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use sacredwaves_core::presets::{
    find_preset, merge_sculpt_patch_json, merge_sculpt_patch_json_with_warnings,
    validate_and_merge_sculpt_params_json, validate_and_merge_sculpt_params_json_with_warnings,
};
use sacredwaves_core::SculptParams;

#[test]
fn presets_round22_preset_aware_patch_merge_and_mirror_conflict_warnings() {
    let p7 = find_preset("07_psycho_dissonance_sublock")
        .expect("preset 07_psycho_dissonance_sublock")
        .params;
    assert!((p7.macros.sub_lock - 1.0).abs() < 1e-12);
    assert!((p7.psycho.sub_clean_strength - 1.0).abs() < 1e-12);
    assert!((p7.macros.blend_clash - 0.75).abs() < 1e-12);
    assert!((p7.psycho.dissonance_gravity - 0.75).abs() < 1e-12);

    let default_base = SculptParams::default();

    // 1. Wrapped AND flat JSON patch with root "preset" where ONLY macros.blend_clash is edited:
    // preset 07 seeds the base, so macros.blend_clash wins with zero conflict warnings.
    for (label, patch_json) in [
        (
            "wrapped blend_clash",
            r#"{"preset":"07_psycho_dissonance_sublock","params":{"macros":{"blend_clash":-0.5}}}"#,
        ),
        (
            "flat blend_clash",
            r#"{"preset":"07_psycho_dissonance_sublock","macros":{"blend_clash":-0.5}}"#,
        ),
    ] {
        let (merged, chim, warnings) =
            merge_sculpt_patch_json_with_warnings(&default_base, None, patch_json)
                .unwrap_or_else(|e| panic!("{label} failed: {e}"));
        assert!(chim.is_none());
        assert!(
            warnings.is_empty(),
            "{label} must emit zero warnings, got: {warnings:?}"
        );
        assert!((merged.macros.blend_clash - (-0.5)).abs() < 1e-12);
        assert!((merged.psycho.dissonance_gravity - (-0.5)).abs() < 1e-12);
        assert!(
            (merged.psycho.sub_clean_strength - 1.0).abs() < 1e-12,
            "{label} must inherit preset 07 sub_clean_strength=1.0"
        );
        assert!((merged.output_gain_db - p7.output_gain_db).abs() < 1e-12);

        // Backward-compatible signature produces identical SculptParams.
        let (compat, _) = merge_sculpt_patch_json(&default_base, None, patch_json).unwrap();
        assert_eq!(merged, compat);
    }

    // Same for editing ONLY macros.sub_lock on wrapped and flat preset-07 patches.
    for (label, patch_json) in [
        (
            "wrapped sub_lock",
            r#"{"preset":"07_psycho_dissonance_sublock","params":{"macros":{"sub_lock":0.25}}}"#,
        ),
        (
            "flat sub_lock",
            r#"{"preset":"07_psycho_dissonance_sublock","macros":{"sub_lock":0.25}}"#,
        ),
    ] {
        let (merged, _, warnings) =
            merge_sculpt_patch_json_with_warnings(&default_base, None, patch_json)
                .unwrap_or_else(|e| panic!("{label} failed: {e}"));
        assert!(
            warnings.is_empty(),
            "{label} must emit zero warnings, got: {warnings:?}"
        );
        assert!((merged.macros.sub_lock - 0.25).abs() < 1e-12);
        assert!((merged.psycho.sub_clean_strength - 0.25).abs() < 1e-12);
        assert!((merged.psycho.dissonance_gravity - 0.75).abs() < 1e-12);
    }

    // 2. Both mirror & canonical present, both differ from base, and disagree -> canonical wins + warning.
    let conflict_clash_wrapped = r#"{
        "preset": "07_psycho_dissonance_sublock",
        "params": {
            "macros": { "blend_clash": 0.25 },
            "psycho": { "dissonance_gravity": -0.4 }
        }
    }"#;
    let (m_cw, _, w_cw) =
        merge_sculpt_patch_json_with_warnings(&default_base, None, conflict_clash_wrapped).unwrap();
    assert!((m_cw.psycho.dissonance_gravity - (-0.4)).abs() < 1e-12);
    assert!((m_cw.macros.blend_clash - (-0.4)).abs() < 1e-12);
    assert_eq!(w_cw.len(), 1, "expected 1 clash warning, got: {w_cw:?}");
    assert_eq!(
        w_cw[0],
        "JSON patch has differing psycho.dissonance_gravity (-0.4) and legacy mirror macros.blend_clash (0.25); using canonical psycho.dissonance_gravity (omit macros.blend_clash or set both equal)"
    );

    let conflict_sub_flat = r#"{
        "preset": "07_psycho_dissonance_sublock",
        "macros": { "sub_lock": 0.2 },
        "psycho": { "sub_clean_strength": 0.6 }
    }"#;
    let (m_sf, _, w_sf) =
        merge_sculpt_patch_json_with_warnings(&default_base, None, conflict_sub_flat).unwrap();
    assert!((m_sf.psycho.sub_clean_strength - 0.6).abs() < 1e-12);
    assert!((m_sf.macros.sub_lock - 0.6).abs() < 1e-12);
    assert_eq!(w_sf.len(), 1, "expected 1 sub warning, got: {w_sf:?}");
    assert_eq!(
        w_sf[0],
        "JSON patch has differing psycho.sub_clean_strength (0.6) and legacy mirror macros.sub_lock (0.2); using canonical psycho.sub_clean_strength (omit macros.sub_lock or set both equal)"
    );

    // validate_and_merge_sculpt_params_json_with_warnings surfaces both conflict warnings cleanly.
    let both_conflict = r#"{
        "macros": { "sub_lock": 0.2, "blend_clash": 0.25 },
        "psycho": { "sub_clean_strength": 0.6, "dissonance_gravity": -0.4 }
    }"#;
    let (vp, vw) = validate_and_merge_sculpt_params_json_with_warnings(&p7, both_conflict).unwrap();
    assert!((vp.psycho.sub_clean_strength - 0.6).abs() < 1e-12);
    assert!((vp.psycho.dissonance_gravity - (-0.4)).abs() < 1e-12);
    assert_eq!(vw.len(), 2, "expected 2 conflict warnings, got: {vw:?}");
    let vp_compat = validate_and_merge_sculpt_params_json(&p7, both_conflict).unwrap();
    assert_eq!(vp, vp_compat);

    // 3. Both changed from base AND equal (|m - p| <= 1e-6) -> zero warnings.
    let equal_patch = r#"{
        "preset": "07_psycho_dissonance_sublock",
        "params": {
            "macros": { "sub_lock": 0.35, "blend_clash": -0.25 },
            "psycho": { "sub_clean_strength": 0.35, "dissonance_gravity": -0.25 }
        }
    }"#;
    let (m_eq, _, w_eq) =
        merge_sculpt_patch_json_with_warnings(&default_base, None, equal_patch).unwrap();
    assert!(
        w_eq.is_empty(),
        "equal mirror/canonical must not warn: {w_eq:?}"
    );
    assert!((m_eq.psycho.sub_clean_strength - 0.35).abs() < 1e-12);
    assert!((m_eq.psycho.dissonance_gravity - (-0.25)).abs() < 1e-12);

    // 4. Explicit non-default base takes precedence over root "preset".
    let override_base = find_preset("02_inharmonic_glass_bell")
        .expect("preset 02_inharmonic_glass_bell")
        .params;
    let patch_with_other_preset = r#"{
        "preset": "07_psycho_dissonance_sublock",
        "params": { "output_gain_db": -1.25 }
    }"#;
    let (m_ov, _, w_ov) =
        merge_sculpt_patch_json_with_warnings(&override_base, None, patch_with_other_preset)
            .unwrap();
    assert!(w_ov.is_empty());
    assert!((m_ov.output_gain_db - (-1.25)).abs() < 1e-12);
    assert!(
        (m_ov.macros.dispersion_stretch - override_base.macros.dispersion_stretch).abs() < 1e-12,
        "non-default base must take precedence over root 'preset'"
    );
    assert!(
        m_ov.psycho.sub_clean_strength.abs() < 1e-12,
        "non-default base must not be overwritten by root 'preset'"
    );
}

#[test]
fn web_ui_round22_static_and_behavioral_harness() {
    let index_html = include_str!("../web/index.html");
    let app_js = include_str!("../web/app.js");

    // 1. Static HTML checks
    assert!(
        index_html.contains("impacts, attacks &amp; drum hits"),
        "Stage 1 Chimera copy must use 'impacts, attacks &amp; drum hits'"
    );
    assert!(
        index_html.contains(
            r#"Blends Host and Donor impacts, attacks &amp; drum hits (0% = Host hits, 50% = 50/50 mix, 100% = replaces Host hits with Donor hits<span class="cli-hint">; CLI: <span class="nowrap">--transients</span> · JSON: chimera.transients_from_donor</span>)."#
        ),
        "#help-transients_from_donor must contain Round 22 copy"
    );
    assert!(
        index_html.contains(
            "Strongest at normal or compact Bell Dispersion (&lt;= 1.00x); wide stretch (&gt; 1.50x) spreads overtones apart and softens the shift"
        ),
        "#help-clash_unified must contain Round 22 Bell Dispersion copy"
    );
    assert!(
        index_html.contains(
            r#"title="In-Tune Musical Pitch Mode — keeps chords &amp; intervals harmonic (--pitch-semitones)""#
        ),
        "#pitch-unit-toggle must contain Semitones tooltip"
    );
    assert!(
        index_html.contains(
            r#"title="Download current Slot A (Host) WAV (24-bit PCM, or 32-bit Float when >0 dBFS)""#
        ) && index_html.contains(
            r#"title="Download current Slot B (Donor) WAV (24-bit PCM, or 32-bit Float when >0 dBFS)""#
        ),
        "Save Slot WAV buttons must document lossless 24-bit / auto-32f behavior"
    );
    assert!(app_js.contains("function slotSavedWavFilename(slot)"));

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
  async click(evOverrides = {}, onLinkClick = null) {
    if (this.tagName === 'A' && onLinkClick) {
      onLinkClick({ href: this.href, download: this.download });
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
  chimera_recipes: [],
  ranges: {
    normal: {
      pitch_shift_erb: [-12, 12, 0.01],
      pitch_shift_semitones: [-24, 24, 0.1],
      dispersion_stretch: [0.5, 2.0, 0.01],
      time_stretch: [0.5, 2.0, 0.01],
    },
    extreme: {
      pitch_shift_erb: [-24, 24, 0.01],
      pitch_shift_semitones: [-48, 48, 0.1],
      dispersion_stretch: [0.05, 8.0, 0.01],
      time_stretch: [0.1, 12.0, 0.01],
    },
  },
};

const makeSlotPayload = (id, path, extra = {}) => ({
  id,
  path,
  cli_path: extra.cli_path !== undefined ? extra.cli_path : path,
  duration_sec: 1.0,
  sample_rate: 44100,
  channels: 2,
  peak_dbfs: -3.0,
  rms_dbfs: -12.0,
  tonal_tracks: 4,
  transient_events: 4,
  was_trimmed: false,
  original_duration_sec: 1.0,
  can_undo: false,
  undo_depth: 0,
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
  layer_histograms: {
    tonal: Array(48).fill(0.25),
    transients: Array(48).fill(0.1),
    dust: Array(48).fill(0.1),
  },
  band_center_hz: Array.from({ length: 48 }, (_, i) => 50 + i * 200),
  band_center_erb: Array.from({ length: 48 }, (_, i) => 2 + i * 0.7),
  ...extra,
});

const storage = new Map();

async function bootFreshApp({ customFetch = null } = {}) {
  const downloads = [];
  const byId = new Map();
  const sliderRows = [];
  const allClasses = new Map();
  const getEl = (id, tag = 'div') => {
    if (!byId.has(id)) byId.set(id, new FakeElement(tag, id));
    return byId.get(id);
  };

  getEl('reset-after-bounce', 'input').checked = true;
  getEl('auto-preview', 'input').checked = false;
  getEl('pitch-unit-toggle', 'button').title =
    'In-Tune Musical Pitch Mode — keeps chords & intervals harmonic (--pitch-semitones)';

  const fakeDocument = {
    body: new FakeElement('body', ''),
    activeElement: null,
    getElementById(id) {
      let tag = 'div';
      if (id.includes('btn') || id.startsWith('v-') || id === 'pitch-unit-toggle') tag = 'button';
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
    createElement(tag) {
      const el = new FakeElement(tag, '');
      if (tag === 'a') {
        const origClick = el.click.bind(el);
        el.click = (ov) => origClick(ov, (d) => downloads.push(d));
      }
      return el;
    },
    createTextNode(txt) { return { nodeType: 3, textContent: String(txt), parentElement: null }; },
    addEventListener() {},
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

  const legLayers = new FakeElement('span', '');
  legLayers.classList.add('leg-layers');
  allClasses.set('.leg-layers', [legLayers]);
  allClasses.set('.slider-row', sliderRows);
  allClasses.set('.solo-btn', []);
  allClasses.set('.mute-btn', []);
  allClasses.set('.layer-chip', []);
  allClasses.set('.chamber-bypass', []);
  allClasses.set('.chamber-reset', []);
  allClasses.set('.chamber-mutate', []);
  allClasses.set('.lock-pin', []);
  allClasses.set('.preset-btn', []);
  allClasses.set('.ab-toggle', []);
  allClasses.set('.quick-corner-btn', []);
  allClasses.set('[data-canvas-view]', []);
  allClasses.set('[data-scale-mode]', []);

  const fetchHandler = async (url, init = {}) => {
    if (customFetch) {
      const out = await customFetch(url, init);
      if (out) return out;
    }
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
      state, els, sliderRows, formatValue, setSliderModelValue, updateSliderDisplay,
      setMode, updateSlotUi, slotSavedWavFilename, downloadSlotWav, buildCliCommand,
      setPitchUnit, togglePitchUnitFromUser,
      bounceToSlot, undoBounce, saveLocalState, restoreLocalState, collectRawState,
      __initPromise: init(),
    };\n})();`
  );

  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;
  return { sw, downloads };
}

(async () => {
  // --- Session 1: Save Slot WAV & Copy CLI Command parity + Sub-step stretch + Pitch Mode ---
  const { sw, downloads } = await bootFreshApp();

  // 1A. Hot (>0 dBFS) host slot & clean donor slot with cli_path: null
  sw.setMode('chimera');
  sw.updateSlotUi('host', makeSlotPayload('host', 'my hot take (v1).wav', { cli_path: null, peak_dbfs: 2.35 }));
  sw.updateSlotUi('donor', makeSlotPayload('donor', 'clean_hit.flac', { cli_path: null, peak_dbfs: -3.5 }));

  const hostSavedName = sw.slotSavedWavFilename('host');
  const donorSavedName = sw.slotSavedWavFilename('donor');
  assert.strictEqual(hostSavedName, 'my_hot_take_v1_slotA.wav');
  assert.strictEqual(donorSavedName, 'clean_hit_slotB.wav');

  sw.downloadSlotWav('host');
  assert.deepStrictEqual(downloads[downloads.length - 1], {
    href: '/api/original?slot=host',
    download: hostSavedName,
  });
  assert.strictEqual(
    sw.els.statusText.textContent,
    `Saved Slot A (Host) WAV (${hostSavedName}) (auto-promoted to 32-bit Float to preserve >0 dBFS headroom)`
  );

  sw.downloadSlotWav('donor');
  assert.deepStrictEqual(downloads[downloads.length - 1], {
    href: '/api/original?slot=donor',
    download: donorSavedName,
  });
  assert.strictEqual(
    sw.els.statusText.textContent,
    `Downloading Slot B (Donor) WAV (${donorSavedName})`
  );

  const chimCmd = sw.buildCliCommand();
  assert(
    chimCmd.startsWith(`sacredwaves chimera ${hostSavedName} ${donorSavedName} `),
    `Chimera CLI command must match Save Slot WAV filenames verbatim, got: ${chimCmd}`
  );

  sw.setMode('single');
  const singleCmd = sw.buildCliCommand();
  assert(
    singleCmd.startsWith(`sacredwaves sculpt ${hostSavedName} `),
    `Single CLI command must match Save Slot WAV filename verbatim, got: ${singleCmd}`
  );

  // Leading-dash uploaded filename preserves leading '-' and triggers '--' end-of-options
  sw.updateSlotUi('host', makeSlotPayload('host', '-weird (take 1).wav', { cli_path: null, peak_dbfs: -1.0 }));
  const dashName = sw.slotSavedWavFilename('host');
  assert.strictEqual(dashName, '-weird_take_1_slotA.wav');
  sw.downloadSlotWav('host');
  assert.deepStrictEqual(downloads[downloads.length - 1], {
    href: '/api/original?slot=host',
    download: dashName,
  });
  const dashCmd = sw.buildCliCommand();
  assert(
    dashCmd.includes(` -- ${dashName}`),
    `Leading-dash CLI command must include ' -- ${dashName}', got: ${dashCmd}`
  );

  // 1B. Fine sub-step display precision on time_stretch & dispersion_stretch
  const dispRow = sw.sliderRows().find((r) => r.dataset.param === 'dispersion_stretch');
  const timeRow = sw.sliderRows().find((r) => r.dataset.param === 'time_stretch');
  assert(dispRow && timeRow);

  const stretchCases = [
    [1.0, '1.00x', '1.00x', false],
    [1.0002, '1.00x', '1.00x', false],
    [1.00035, '1.00x', '1.00x', false],
    [0.99965, '1.00x', '1.00x', false],
    [1.0004, '1.0004x', '1.0004x slower', true],
    [0.9996, '0.9996x', '0.9996x faster', true],
    [1.00044, '1.0004x', '1.0004x slower', true],
    [0.99956, '0.9996x', '0.9996x faster', true],
    [1.001, '1.001x', '1.001x slower', true],
  ];
  for (const [val, expDisp, expTime, expMod] of stretchCases) {
    assert.strictEqual(sw.formatValue('dispersion_stretch', val, 1), expDisp, `dispersion ${val}`);
    assert.strictEqual(sw.formatValue('time_stretch', val, 1), expTime, `time ${val}`);
    sw.setSliderModelValue(dispRow, val, true);
    sw.updateSliderDisplay(dispRow);
    assert.strictEqual(dispRow.querySelector('.s-val-text').textContent, expDisp);
    assert.strictEqual(dispRow.classList.contains('is-modified'), expMod);

    sw.setSliderModelValue(timeRow, val, true);
    sw.updateSliderDisplay(timeRow);
    assert.strictEqual(timeRow.querySelector('.s-val-text').textContent, expTime);
    assert.strictEqual(timeRow.classList.contains('is-modified'), expMod);
  }

  // 1C. Pitch Mode tooltips & togglePitchUnitFromUser() explicit status notice
  const pitchRow = sw.sliderRows().find((r) => r.dataset.param === 'pitch_shift_erb');
  assert.strictEqual(
    sw.els.pitchUnitToggle.title,
    'In-Tune Musical Pitch Mode — keeps chords & intervals harmonic (--pitch-semitones)'
  );
  sw.setSliderModelValue(pitchRow, 0, false);
  sw.togglePitchUnitFromUser();
  assert.strictEqual(sw.state.pitchUnit, 'erb');
  assert.strictEqual(
    sw.els.pitchUnitToggle.title,
    'Inharmonic Ear-Band Warp Mode — bends overtone spacing into bell/glass timbres (--pitch-erb)'
  );
  assert.strictEqual(sw.els.statusText.textContent, 'Pitch unit: ERB Warp');
  sw.togglePitchUnitFromUser();
  assert.strictEqual(sw.state.pitchUnit, 'st');
  assert.strictEqual(sw.els.statusText.textContent, 'Pitch unit: Semitones');

  sw.setSliderModelValue(pitchRow, 3.0, false);
  sw.togglePitchUnitFromUser();
  assert.strictEqual(sw.state.pitchUnit, 'erb');
  assert.strictEqual(
    sw.els.statusText.textContent,
    'Switched Pitch Mode to ERB Warp (inharmonic overtone bend)'
  );
  sw.togglePitchUnitFromUser();
  assert.strictEqual(sw.state.pitchUnit, 'st');
  assert.strictEqual(
    sw.els.statusText.textContent,
    'Switched Pitch Mode to Semitones (in-tune harmonic shift)'
  );

  // --- Session 2 -> 3: Persist bounceUndoHistory, bounceOrderStack, & pitchUnit across browser reload ---
  storage.clear();
  const s2 = (await bootFreshApp({
    customFetch: async (url) => {
      if (url === '/api/bounce') {
        return {
          ok: true,
          status: 200,
          headers: { get: () => '0' },
          json: async () => makeSlotPayload('host', 'demo:corner1', {
            can_undo: true,
            undo_depth: 1,
            lineage: 'Sculpt (-3.5 dB)',
          }),
        };
      }
      return null;
    },
  })).sw;

  s2.setMode('single');
  s2.updateSlotUi('host', makeSlotPayload('host', 'demo:corner1', { can_undo: false, undo_depth: 0 }));
  s2.els.resetAfterBounce.checked = true;
  s2.setPitchUnit('erb', false);
  s2.setSliderModelValue(s2.sliderRows().find((r) => r.dataset.param === 'pitch_shift_erb'), 0, false);
  s2.setSliderModelValue(s2.sliderRows().find((r) => r.dataset.param === 'output_gain_db'), -3.5, false);
  s2.setSliderModelValue(s2.sliderRows().find((r) => r.dataset.param === 'warmth_drive'), 1.25, false);

  await s2.bounceToSlot('host');
  assert.strictEqual(s2.collectRawState().params.output_gain_db, 0, 'resetAfterBounce must reset sliders');
  assert.strictEqual(s2.state.bounceUndoHistory.host.length, 1);
  assert.deepStrictEqual(s2.state.bounceOrderStack, ['host']);

  // Simulated browser reload (brand-new vm context sharing localStorage, server reports host undo_depth: 1)
  const s3 = (await bootFreshApp({
    customFetch: async (url) => {
      if (url === '/api/slots') {
        return {
          ok: true,
          status: 200,
          json: async () => ({
            slots: [makeSlotPayload('host', 'demo:corner1', { can_undo: true, undo_depth: 1 })],
          }),
        };
      }
      if (url === '/api/undo-bounce') {
        return {
          ok: true,
          status: 200,
          headers: { get: () => '0' },
          json: async () => makeSlotPayload('host', 'demo:corner1', { can_undo: false, undo_depth: 0 }),
        };
      }
      return null;
    },
  })).sw;

  assert.strictEqual(s3.state.bounceUndoHistory.host.length, 1, 'reload must restore bounceUndoHistory.host');
  assert.deepStrictEqual(s3.state.bounceOrderStack, ['host'], 'reload must restore bounceOrderStack');
  await s3.undoBounce();
  assert.strictEqual(s3.collectRawState().params.output_gain_db, -3.5, 'undoBounce after reload must restore output_gain_db');
  assert.strictEqual(s3.collectRawState().params.nonlinear.warmth_drive, 1.25, 'undoBounce after reload must restore warmth_drive');
  assert.strictEqual(s3.state.pitchUnit, 'erb', 'undoBounce after reload must restore pitchUnit even at 0.0 pitch');
  assert.strictEqual(s3.state.bounceUndoHistory.host.length, 0);
  assert.deepStrictEqual(s3.state.bounceOrderStack, []);

  // --- Session 4: Bounded 8-entry cap, unknown-key sanitization, can_undo-without-undo_depth, and stale pruning ---
  const rawStored = JSON.parse(storage.get('sacredwaves_workbench_v3') || '{}');
  const mkEntry = (gain) => ({
    didReset: true,
    prevSnap: JSON.stringify({ ...s3.collectRawState(), pitchUnit: 'erb', params: { ...clone(baseDefaults), output_gain_db: gain } }),
    wasSingleMode: true,
  });
  rawStored.bounceUndoHistory = {
    host: Array.from({ length: 10 }, (_, i) => mkEntry(-1 - i)),
    donor: [mkEntry(-0.5), mkEntry(-0.75)],
    bogus_slot: [mkEntry(-9)],
  };
  rawStored.bounceOrderStack = ['host', 'donor', 'bogus_slot', 'host', 'host'];
  storage.set('sacredwaves_workbench_v3', JSON.stringify(rawStored));

  // Case 4A: can_undo: true WITHOUT undo_depth preserves history (bounded to 8, bogus_slot stripped)
  const s4a = (await bootFreshApp({
    customFetch: async (url) => {
      if (url === '/api/slots') {
        return {
          ok: true,
          status: 200,
          json: async () => ({
            slots: [
              makeSlotPayload('host', 'demo:corner1', { can_undo: true, undo_depth: undefined }),
              makeSlotPayload('donor', 'demo:corner2', { can_undo: true, undo_depth: undefined }),
            ],
          }),
        };
      }
      return null;
    },
  })).sw;
  assert.strictEqual(s4a.state.bounceUndoHistory.host.length, 8, 'must cap persisted host history to 8 entries');
  assert.strictEqual(s4a.state.bounceUndoHistory.donor.length, 2);
  assert.strictEqual(s4a.state.bounceUndoHistory.bogus_slot, undefined, 'must ignore unknown slot keys');
  assert.deepStrictEqual(s4a.state.bounceOrderStack, ['host', 'donor', 'host', 'host']);

  // Case 4B: server undo_depth pruning (host undo_depth: 1, donor undo_depth: 0)
  const s4b = (await bootFreshApp({
    customFetch: async (url) => {
      if (url === '/api/slots') {
        return {
          ok: true,
          status: 200,
          json: async () => ({
            slots: [
              makeSlotPayload('host', 'demo:corner1', { can_undo: true, undo_depth: 1 }),
              makeSlotPayload('donor', 'demo:corner2', { can_undo: false, undo_depth: 0 }),
            ],
          }),
        };
      }
      return null;
    },
  })).sw;
  assert.strictEqual(s4b.state.bounceUndoHistory.host.length, 1, 'must trim host history to server undo_depth=1');
  assert.strictEqual(
    JSON.parse(s4b.state.bounceUndoHistory.host[0].prevSnap).params.output_gain_db,
    -10,
    'must retain the most recent host undo entry'
  );
  assert.strictEqual(s4b.state.bounceUndoHistory.donor.length, 0, 'must clear donor history when undo_depth=0');
  assert.deepStrictEqual(s4b.state.bounceOrderStack, ['host'], 'must prune bounceOrderStack to active undo_depth');

  // Case 4C: reload with pitchUnit: "erb" at 0.0 pitch when server /api/patch has activePatchVersion > 0
  storage.clear();
  const s4cInit = (await bootFreshApp()).sw;
  s4cInit.setPitchUnit('erb', true);
  const s4cReload = (await bootFreshApp({
    customFetch: async (url) => {
      if (url.startsWith('/api/patch')) {
        return {
          ok: true,
          status: 200,
          headers: { get: () => '5' },
          json: async () => ({ ...clone(baseDefaults), output_gain_db: -1.5 }),
        };
      }
      return null;
    },
  })).sw;
  assert.strictEqual(
    s4cReload.state.pitchUnit,
    'erb',
    'reload at 0.0 pitch must preserve pitchUnit: "erb" even when server /api/patch has activePatchVersion > 0'
  );

  // Case 4D: corrupt localStorage JSON degrades cleanly without throwing
  storage.set('sacredwaves_workbench_v3', '{corrupt json!!!');
  const s4d = (await bootFreshApp()).sw;
  assert.strictEqual(JSON.stringify(s4d.state.bounceUndoHistory), '{"host":[],"donor":[]}');
  assert.strictEqual(JSON.stringify(s4d.state.bounceOrderStack), '[]');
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
        "Web UI Round 22 Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

#[cfg(feature = "workbench")]
mod workbench_round22_tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{Cursor, Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use sacredwaves_core::audio_io::encode_wav_bytes;
    use sacredwaves_core::workbench_server::serve_workbench_with_hook;
    use sacredwaves_core::{AudioBuffer, ExportBitDepth};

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
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        http_raw(addr, req.as_bytes())
    }

    fn post_bytes(addr: SocketAddr, path: &str, body: &[u8]) -> (String, Vec<u8>) {
        let hdr = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let mut req = hdr.into_bytes();
        req.extend_from_slice(body);
        http_raw(addr, &req)
    }

    fn get_req(addr: SocketAddr, path: &str) -> (String, Vec<u8>) {
        let req = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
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

    #[test]
    fn http_round22_get_original_lossless_auto_float32_and_pcm24() {
        let tmp = TempDirGuard::new("sacredwaves_r22_original");
        let addr = start_server(&tmp.0);

        // 1. Standard clip (peak <= 1.0) without bit_depth serves lossless 24-bit PCM.
        let (h_a, _) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.2}"#,
        );
        assert!(h_a.starts_with("HTTP/1.1 200 OK"));

        let (h_orig, b_orig) = get_req(addr, "/api/original?slot=host");
        assert!(h_orig.starts_with("HTTP/1.1 200 OK"));
        let reader_24 = hound::WavReader::new(Cursor::new(&b_orig)).expect("parse 24-bit WAV");
        assert_eq!(reader_24.spec().bits_per_sample, 24);
        assert_eq!(reader_24.spec().sample_format, hound::SampleFormat::Int);

        // 2. Hot (>0 dBFS) upload without bit_depth auto-promotes to unclipped 32-bit Float WAV.
        let sr = 44_100u32;
        let samples: Vec<f64> = (0..4410)
            .map(|i| 1.75 * (std::f64::consts::TAU * 220.0 * i as f64 / sr as f64).sin())
            .collect();
        let hot_wav = encode_wav_bytes(&AudioBuffer::mono(sr, samples), ExportBitDepth::Float32)
            .expect("encode hot float32 wav");
        let (h_up, _) = post_bytes(addr, "/api/upload?slot=host&name=hot_input.wav", &hot_wav);
        assert!(h_up.starts_with("HTTP/1.1 200 OK"), "upload failed: {h_up}");

        let (h_hot, b_hot) = get_req(addr, "/api/original?slot=host");
        assert!(h_hot.starts_with("HTTP/1.1 200 OK"));
        let mut reader_32 = hound::WavReader::new(Cursor::new(&b_hot)).expect("parse 32f WAV");
        assert_eq!(reader_32.spec().bits_per_sample, 32);
        assert_eq!(reader_32.spec().sample_format, hound::SampleFormat::Float);
        let max_abs = reader_32
            .samples::<f32>()
            .map(|s| s.unwrap().abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_abs > 1.5,
            "hot /api/original must preserve >0 dBFS unclipped peak, got {max_abs}"
        );

        // Explicit bit_depth=24 and bit_depth=16 overrides remain honored.
        let (h_24, b_24) = get_req(addr, "/api/original?slot=host&bit_depth=24");
        assert!(h_24.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(
            hound::WavReader::new(Cursor::new(&b_24))
                .unwrap()
                .spec()
                .bits_per_sample,
            24
        );
        let (h_16, b_16) = get_req(addr, "/api/original?slot=host&bit_depth=16");
        assert!(h_16.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(
            hound::WavReader::new(Cursor::new(&b_16))
                .unwrap()
                .spec()
                .bits_per_sample,
            16
        );

        // 3. Hot bounce onto donor (>0 dBFS) auto-promotes GET /api/original?slot=donor to 32f.
        let (h_c1, _) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.2}"#,
        );
        assert!(h_c1.starts_with("HTTP/1.1 200 OK"));
        let (h_b, _) = post_json(
            addr,
            "/api/bounce",
            r#"{"mode":"single","target_slot":"donor","host_id":"host","params":{"bypass_ceiling":true,"output_gain_db":12.0}}"#,
        );
        assert!(
            h_b.starts_with("HTTP/1.1 200 OK"),
            "hot bounce failed: {h_b}"
        );

        let (h_don, b_don) = get_req(addr, "/api/original?slot=donor");
        assert!(h_don.starts_with("HTTP/1.1 200 OK"));
        let mut reader_don = hound::WavReader::new(Cursor::new(&b_don)).expect("parse donor 32f");
        assert_eq!(reader_don.spec().bits_per_sample, 32);
        assert_eq!(reader_don.spec().sample_format, hound::SampleFormat::Float);
        let don_peak = reader_don
            .samples::<f32>()
            .map(|s| s.unwrap().abs())
            .fold(0.0f32, f32::max);
        assert!(
            don_peak > 1.0,
            "hot bounced donor /api/original must preserve >0 dBFS peak, got {don_peak}"
        );
    }

    #[test]
    fn http_round22_mirror_conflict_warnings_across_patch_preview_export_bounce_stems() {
        let tmp = TempDirGuard::new("sacredwaves_r22_warnings");
        let addr = start_server(&tmp.0);

        assert!(post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.15}"#
        )
        .0
        .starts_with("HTTP/1.1 200 OK"));
        assert!(post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner2","slot":"donor","max_seconds":0.15}"#
        )
        .0
        .starts_with("HTTP/1.1 200 OK"));

        // Non-conflicting preset-aware POST /api/patch emits zero warnings and omits X-Sculpt-Warnings.
        let (h_clean, b_clean) = post_json(
            addr,
            "/api/patch",
            r#"{"preset":"07_psycho_dissonance_sublock","params":{"macros":{"blend_clash":-0.5}}}"#,
        );
        assert!(h_clean.starts_with("HTTP/1.1 200 OK"));
        assert!(header_val(&h_clean, "X-Sculpt-Warnings").is_none());
        let j_clean = MiniJson::parse(std::str::from_utf8(&b_clean).unwrap()).unwrap();
        assert!(j_clean.get("warnings").is_none());
        assert_eq!(
            j_clean
                .get("psycho")
                .and_then(|p| p.get("dissonance_gravity"))
                .and_then(JsonVal::as_f64),
            Some(-0.5)
        );

        let conflict_params = r#""preset":"07_psycho_dissonance_sublock","params":{"macros":{"blend_clash":0.25},"psycho":{"dissonance_gravity":-0.4}}"#;
        let assert_conflict_warning = |hdrs: &str, body: &[u8], ep: &str| {
            let warn_hdr = header_val(hdrs, "X-Sculpt-Warnings")
                .unwrap_or_else(|| panic!("{ep} missing X-Sculpt-Warnings header:\n{hdrs}"));
            assert!(
                warn_hdr.contains("psycho.dissonance_gravity (-0.4)")
                    && warn_hdr.contains("macros.blend_clash (0.25)"),
                "{ep} unexpected X-Sculpt-Warnings: {warn_hdr}"
            );
            let parsed = MiniJson::parse(std::str::from_utf8(body).unwrap())
                .unwrap_or_else(|e| panic!("{ep} invalid JSON: {e}"));
            let warns = parsed
                .get("warnings")
                .and_then(JsonVal::as_arr)
                .unwrap_or_else(|| panic!("{ep} missing JSON warnings array"));
            assert!(
                warns.iter().any(|w| {
                    w.as_str()
                        .is_some_and(|s| s.contains("psycho.dissonance_gravity (-0.4)"))
                }),
                "{ep} JSON warnings missing conflict message: {warns:?}"
            );
        };

        // 1. POST /api/patch
        let (h_p, b_p) = post_json(addr, "/api/patch", &format!("{{{conflict_params}}}"));
        assert!(h_p.starts_with("HTTP/1.1 200 OK"));
        assert_conflict_warning(&h_p, &b_p, "POST /api/patch");
        let j_p = MiniJson::parse(std::str::from_utf8(&b_p).unwrap()).unwrap();
        assert_eq!(
            j_p.get("psycho")
                .and_then(|p| p.get("dissonance_gravity"))
                .and_then(JsonVal::as_f64),
            Some(-0.4)
        );

        // 2. POST /api/preview?telemetry=json
        let (h_prev, b_prev) = post_json(
            addr,
            "/api/preview?telemetry=json",
            &format!(r#"{{"mode":"single","host_id":"host",{conflict_params}}}"#),
        );
        assert!(h_prev.starts_with("HTTP/1.1 200 OK"));
        assert_conflict_warning(&h_prev, &b_prev, "POST /api/preview");

        // 3. POST /api/export
        let (h_exp, b_exp) = post_json(
            addr,
            "/api/export",
            &format!(r#"{{"mode":"single","host_id":"host","bit_depth":24,{conflict_params}}}"#),
        );
        assert!(h_exp.starts_with("HTTP/1.1 200 OK"));
        assert_conflict_warning(&h_exp, &b_exp, "POST /api/export");

        // 4. POST /api/bounce
        let (h_bnc, b_bnc) = post_json(
            addr,
            "/api/bounce",
            &format!(
                r#"{{"mode":"single","target_slot":"donor","host_id":"host",{conflict_params}}}"#
            ),
        );
        assert!(h_bnc.starts_with("HTTP/1.1 200 OK"));
        assert_conflict_warning(&h_bnc, &b_bnc, "POST /api/bounce");

        // 5. POST /api/export-stems
        let (h_st, b_st) = post_json(
            addr,
            "/api/export-stems",
            &format!(r#"{{"mode":"single","host_id":"host","bit_depth":24,{conflict_params}}}"#),
        );
        assert!(h_st.starts_with("HTTP/1.1 200 OK"));
        assert_conflict_warning(&h_st, &b_st, "POST /api/export-stems");

        // 6. POST /api/export-stems-zip (must preserve X-Stems-Telemetry-Json alongside X-Sculpt-Warnings)
        let (h_zip, b_zip) = post_json(
            addr,
            "/api/export-stems-zip",
            &format!(r#"{{"mode":"single","host_id":"host","bit_depth":24,{conflict_params}}}"#),
        );
        assert!(h_zip.starts_with("HTTP/1.1 200 OK"));
        assert!(
            header_val(&h_zip, "X-Stems-Telemetry-Json").is_some(),
            "POST /api/export-stems-zip must preserve X-Stems-Telemetry-Json alongside X-Sculpt-Warnings:\n{h_zip}"
        );
        assert_conflict_warning(&h_zip, &b_zip, "POST /api/export-stems-zip");
    }
}

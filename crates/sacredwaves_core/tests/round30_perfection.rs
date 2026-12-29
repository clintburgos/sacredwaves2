//! Black-box Round 30 acceptance and regression tests covering 3-layer FX=0 override warnings, pitch-unit preservation across presets/recipes/patches, wrapped flow arrow hiding, shortened Chord Smooth <-> Clash UI labels, recursive batching docs, and Cargo packaging metadata.

#![warn(missing_docs)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use sacredwaves_core::nonlinear_chamber::collect_sculpt_warnings;
use sacredwaves_core::presets::builtin_presets;
use sacredwaves_core::SculptParams;

#[test]
fn round30_collect_sculpt_warnings_full_3_layer_matrix_and_17_presets() {
    let expected_hits_squeeze = "Hits Squeeze Override (--hits-squeeze) > 0 overrides Hits FX Mix (--hits-fx) = 0; clear Hits Squeeze Override or enable Keep Drum Snap (--bypass-hits-squeeze) for dry Hits";
    let expected_hits_bypass = "Hits Squeeze Override (--hits-squeeze) is bypassed while Keep Drum Snap (--bypass-hits-squeeze) is enabled; pass --no-bypass-hits-squeeze or uncheck Keep Drum Snap";
    let expected_body_warmth = "Body Warmth Override (--body-warmth) > 0 overrides Body FX Mix (--body-fx) = 0; clear Body Warmth Override for dry Body";
    let expected_body_squeeze = "Body Squeeze Override (--body-squeeze) > 0 overrides Body FX Mix (--body-fx) = 0; clear Body Squeeze Override for dry Body";
    let expected_dust_warmth = "Dust Warmth Override (--dust-warmth) > 0 overrides Dust FX Mix (--dust-fx) = 0; clear Dust Warmth Override for dry Dust";
    let expected_dust_squeeze = "Dust Squeeze Override (--dust-squeeze) > 0 overrides Dust FX Mix (--dust-fx) = 0; clear Dust Squeeze Override for dry Dust";

    // 1. Hits Squeeze Override with preserve_transient_crest = false vs true
    let mut hits_no_snap = SculptParams::default();
    hits_no_snap.nonlinear.transient_nonlinear = 0.0;
    hits_no_snap.nonlinear.hits_squeeze = Some(0.45);
    hits_no_snap.nonlinear.preserve_transient_crest = false;
    assert_eq!(
        collect_sculpt_warnings(&hits_no_snap),
        vec![expected_hits_squeeze]
    );

    let mut hits_with_snap = SculptParams::default();
    hits_with_snap.nonlinear.transient_nonlinear = 0.0;
    hits_with_snap.nonlinear.hits_squeeze = Some(0.45);
    hits_with_snap.nonlinear.preserve_transient_crest = true;
    let w_snap = collect_sculpt_warnings(&hits_with_snap);
    assert_eq!(w_snap, vec![expected_hits_bypass]);
    assert!(
        !w_snap.contains(&expected_hits_squeeze),
        "preserve_transient_crest=true must emit only bypass warning, never override warning"
    );

    // 2. Body Warmth & Body Squeeze Overrides when tonal_nonlinear == 0.0
    let mut body_warmth = SculptParams::default();
    body_warmth.nonlinear.tonal_nonlinear = 0.0;
    body_warmth.nonlinear.body_warmth = Some(1.2);
    assert_eq!(
        collect_sculpt_warnings(&body_warmth),
        vec![expected_body_warmth]
    );

    let mut body_squeeze = SculptParams::default();
    body_squeeze.nonlinear.tonal_nonlinear = 0.0;
    body_squeeze.nonlinear.body_squeeze = Some(0.6);
    assert_eq!(
        collect_sculpt_warnings(&body_squeeze),
        vec![expected_body_squeeze]
    );

    // 3. Dust Warmth & Dust Squeeze Overrides when dust_nonlinear == 0.0
    let mut dust_warmth = SculptParams::default();
    dust_warmth.nonlinear.dust_nonlinear = 0.0;
    dust_warmth.nonlinear.dust_warmth = Some(0.9);
    assert_eq!(
        collect_sculpt_warnings(&dust_warmth),
        vec![expected_dust_warmth]
    );

    let mut dust_squeeze = SculptParams::default();
    dust_squeeze.nonlinear.dust_nonlinear = 0.0;
    dust_squeeze.nonlinear.dust_squeeze = Some(0.4);
    assert_eq!(
        collect_sculpt_warnings(&dust_squeeze),
        vec![expected_dust_squeeze]
    );

    // 4. Combined 3-layer matrix emits all 5 new warnings + existing hits warmth warning
    let mut all_layers = SculptParams::default();
    all_layers.nonlinear.tonal_nonlinear = 0.0;
    all_layers.nonlinear.transient_nonlinear = 0.0;
    all_layers.nonlinear.dust_nonlinear = 0.0;
    all_layers.nonlinear.preserve_transient_crest = false;
    all_layers.nonlinear.body_warmth = Some(0.5);
    all_layers.nonlinear.body_squeeze = Some(0.3);
    all_layers.nonlinear.hits_warmth = Some(0.5);
    all_layers.nonlinear.hits_squeeze = Some(0.3);
    all_layers.nonlinear.dust_warmth = Some(0.5);
    all_layers.nonlinear.dust_squeeze = Some(0.3);
    let combined = collect_sculpt_warnings(&all_layers);
    for expected in [
        expected_hits_squeeze,
        expected_body_warmth,
        expected_body_squeeze,
        expected_dust_warmth,
        expected_dust_squeeze,
    ] {
        assert!(
            combined.contains(&expected),
            "missing expected warning '{expected}' in {combined:?}"
        );
    }

    // 5. No raw struct field names anywhere in any warning string
    for msg in &combined {
        for raw in [
            "preserve_transient_crest",
            "transient_nonlinear",
            "tonal_nonlinear",
            "dust_nonlinear",
            "squeeze_ratio",
            "body_warmth",
            "body_squeeze",
            "hits_warmth",
            "hits_squeeze",
            "dust_warmth",
            "dust_squeeze",
        ] {
            assert!(
                !msg.contains(raw),
                "warning leaked raw struct field '{raw}': {msg}"
            );
        }
    }

    // 6. None and Some(0.0) emit no warnings when *_nonlinear == 0.0
    for zero_val in [None, Some(0.0)] {
        let mut dry = SculptParams::default();
        dry.nonlinear.tonal_nonlinear = 0.0;
        dry.nonlinear.transient_nonlinear = 0.0;
        dry.nonlinear.dust_nonlinear = 0.0;
        dry.nonlinear.body_warmth = zero_val;
        dry.nonlinear.body_squeeze = zero_val;
        dry.nonlinear.hits_warmth = zero_val;
        dry.nonlinear.hits_squeeze = zero_val;
        dry.nonlinear.dust_warmth = zero_val;
        dry.nonlinear.dust_squeeze = zero_val;
        assert!(
            collect_sculpt_warnings(&dry).is_empty(),
            "expected zero warnings for {zero_val:?}, got {:?}",
            collect_sculpt_warnings(&dry)
        );
    }

    // 7. Non-zero *_nonlinear suppresses FX=0 override warnings
    let mut wet = all_layers;
    wet.nonlinear.tonal_nonlinear = 0.25;
    wet.nonlinear.transient_nonlinear = 0.25;
    wet.nonlinear.dust_nonlinear = 0.25;
    assert!(
        collect_sculpt_warnings(&wet).is_empty(),
        "expected no FX=0 warnings when *_nonlinear > 0, got {:?}",
        collect_sculpt_warnings(&wet)
    );

    // 8. All 17 built-in presets emit zero warnings
    let presets = builtin_presets();
    assert_eq!(presets.len(), 17, "expected 17 built-in presets");
    for spec in &presets {
        let warnings = collect_sculpt_warnings(&spec.params);
        assert!(
            warnings.is_empty(),
            "built-in preset '{}' produced warnings: {warnings:?}",
            spec.slug
        );
    }
}

#[test]
fn round30_web_ui_node_stdin_behavioral_tests() {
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
  async click(evOverrides = {}) {
    for (const fn of (this._listeners.click || [])) {
      await fn({ type: 'click', preventDefault() {}, ...evOverrides });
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

const clone = (v) => JSON.parse(JSON.stringify(v));

const lofiParams = clone(baseDefaults);
lofiParams.nonlinear.warmth_drive = 1.8;

const erbShiftParams = clone(baseDefaults);
erbShiftParams.macros.pitch_shift_erb = 2.5;

const stShiftParams = clone(baseDefaults);
stShiftParams.macros.pitch_shift_semitones = -5.0;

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
    { slug: '09_dusty_lofi_cassette', name: 'Dusty Lo-Fi Cassette', description: 'Lo-Fi', params: lofiParams },
    { slug: '10_erb_warp_preset', name: 'ERB Warp Preset', description: 'ERB non-zero', params: erbShiftParams },
    { slug: '11_semitone_preset', name: 'Semitone Preset', description: 'ST non-zero', params: stShiftParams },
  ],
  chimera_recipes: [
    {
      slug: '01_body_x_drum_hits',
      name: 'Body x Drum Hits',
      description: 'Neutral pitch graft',
      params: clone(baseDefaults),
      chimera: {
        alignment: 'loop',
        body_from_donor: 0.2,
        drift_from_donor: 0.1,
        transients_from_donor: 0.9,
        dust_from_donor: 0.3,
        extreme_physics: false,
      },
    },
    {
      slug: '02_erb_graft',
      name: 'ERB Graft',
      description: 'ERB pitch graft',
      params: erbShiftParams,
      chimera: {
        alignment: 'loop',
        body_from_donor: 0.5,
        drift_from_donor: 0.0,
        transients_from_donor: 0.5,
        dust_from_donor: 0.2,
        extreme_physics: false,
      },
    },
    {
      slug: '03_st_graft',
      name: 'ST Graft',
      description: 'Semitone pitch graft',
      params: stShiftParams,
      chimera: {
        alignment: 'loop',
        body_from_donor: 0.5,
        drift_from_donor: 0.0,
        transients_from_donor: 0.5,
        dust_from_donor: 0.2,
        extreme_physics: false,
      },
    },
  ],
  ranges: null,
};

function makeHeaders(map = {}) {
  const lower = Object.fromEntries(Object.entries(map).map(([k, v]) => [k.toLowerCase(), String(v)]));
  return { get: (k) => lower[String(k).toLowerCase()] ?? null };
}

function makeSlot(id) {
  return {
    id,
    loaded: true,
    path: `demo:${id}`,
    duration_sec: 1.0,
    sample_rate: 44100,
    channels: 2,
    peak_dbfs: -3.0,
    rms_dbfs: -12.0,
    tonal_tracks: 4,
    transient_events: 4,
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
  };
}

async function bootApp() {
  const byId = new Map();
  const sliderRows = [];
  const allClasses = new Map();
  const storage = new Map();
  const windowListeners = {};
  const getEl = (id, tag = 'div') => {
    if (!byId.has(id)) byId.set(id, new FakeElement(tag, id));
    return byId.get(id);
  };

  getEl('auto-preview', 'input').checked = false;

  // Build .signal-breadcrumb with 5 .bc-item (items #2..#5 have leading .bc-arrow)
  const breadcrumbNav = new FakeElement('nav', '');
  breadcrumbNav.classList.add('signal-breadcrumb');
  const bcItems = ['chimera', 'macros', 'psycho', 'nonlinear', 'output'].map((stageKey, idx) => {
    const item = new FakeElement('span', '');
    item.classList.add('bc-item');
    if (idx > 0) {
      const arrow = new FakeElement('span', '');
      arrow.classList.add('bc-arrow');
      arrow.textContent = '→';
      item.appendChild(arrow);
    }
    const btn = new FakeElement('button', '');
    btn.classList.add('bc-step');
    btn.dataset.stageKey = stageKey;
    item.appendChild(btn);
    const stateSpan = getEl(`bc-state-${stageKey}`, 'span');
    stateSpan.classList.add('bc-state');
    item.appendChild(stateSpan);
    breadcrumbNav.appendChild(item);
    return item;
  });

  // Build .onboarding-steps with 3 .ob-step (steps #2..#3 have leading .ob-arrow)
  const onboardingSteps = new FakeElement('div', '');
  onboardingSteps.classList.add('onboarding-steps');
  const obSteps = [0, 1, 2].map((idx) => {
    const step = new FakeElement('span', '');
    step.classList.add('ob-step');
    if (idx > 0) {
      const arrow = new FakeElement('span', '');
      arrow.classList.add('ob-arrow');
      arrow.textContent = '→';
      step.appendChild(arrow);
    }
    const txt = new FakeElement('span', '');
    txt.textContent = `Step ${idx + 1}`;
    step.appendChild(txt);
    onboardingSteps.appendChild(step);
    return step;
  });

  const fakeDocument = {
    body: new FakeElement('body', ''),
    activeElement: null,
    getElementById(id) {
      let tag = 'div';
      if (id.includes('btn') || id.startsWith('v-') || id === 'pitch-unit-toggle' || id === 'load-demo-cta') tag = 'button';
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
      if (sel === '.signal-breadcrumb') return breadcrumbNav;
      if (sel === '.onboarding-steps') return onboardingSteps;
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

    const sValMatch = inner.match(/<button[^>]*class="s-val" id="([^"]+)"[^>]*>/);
    const sValBtn = getEl(sValMatch ? sValMatch[1] : `v-${param}`, 'button');
    sValBtn.classList.add('s-val');
    const sValTxt = new FakeElement('span', '');
    sValTxt.classList.add('s-val-text');
    sValBtn.appendChild(sValTxt);
    row.appendChild(sValBtn);

    const inp = getEl(attr(inputAttrs, 'id'), 'input');
    inp.type = 'range';
    inp.min = attr(inputAttrs, 'min');
    inp.max = attr(inputAttrs, 'max');
    inp.step = attr(inputAttrs, 'step');
    inp.value = attr(inputAttrs, 'value');
    row.appendChild(inp);

    fakeDocument.body.appendChild(row);
    sliderRows.push(row);
  }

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

  const fetchHandler = async (url) => {
    if (url === '/api/presets') return { ok: true, status: 200, headers: makeHeaders(), json: async () => defaultPresetsPayload };
    if (url === '/api/fixtures') return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({ fixtures: [], exports: [] }) };
    if (url === '/api/slots') return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({ slots: [] }) };
    if (url.startsWith('/api/patch')) return { ok: true, status: 200, headers: makeHeaders({ 'X-Active-Patch-Version': '0' }), json: async () => baseDefaults };
    return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({}), arrayBuffer: async () => new ArrayBuffer(16) };
  };

  const fakeWindow = {
    devicePixelRatio: 1,
    addEventListener(ev, fn) {
      if (!windowListeners[ev]) windowListeners[ev] = [];
      windowListeners[ev].push(fn);
    },
    dispatchEvent(ev) {
      for (const fn of (windowListeners[ev.type] || [])) fn(ev);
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
    AbortController: class { constructor() { this.signal = { aborted: false }; } abort() { this.signal.aborted = true; } },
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
      state, els, sliderRows,
      setPitchUnit, applySculptParams, importJsonPatchText,
      syncWrappedFlowArrows,
      __initPromise: init(),
    };\n})();`
  );

  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;
  return { sw, fakeWindow, bcItems, obSteps };
}

(async () => {
  // === Item 2 (P19): Preserve state.pitchUnit across Sculpt Presets, Chimera Recipes & JSON Patches ===
  {
    const { sw } = await bootApp();
    sw.state.host = makeSlot('host');
    sw.state.donor = makeSlot('donor');

    const presetBtns = sw.els.presetButtons.querySelectorAll('.preset-btn');
    const lofiBtn = presetBtns.find((b) => b.dataset.slug === '09_dusty_lofi_cassette');
    const erbPresetBtn = presetBtns.find((b) => b.dataset.slug === '10_erb_warp_preset');
    const stPresetBtn = presetBtns.find((b) => b.dataset.slug === '11_semitone_preset');
    assert(lofiBtn && erbPresetBtn && stPresetBtn, 'expected preset buttons');

    const recipeBtns = sw.els.recipeButtons.querySelectorAll('.preset-btn');
    const neutralRecipeBtn = recipeBtns.find((b) => b.dataset.slug === '01_body_x_drum_hits');
    const erbRecipeBtn = recipeBtns.find((b) => b.dataset.slug === '02_erb_graft');
    const stRecipeBtn = recipeBtns.find((b) => b.dataset.slug === '03_st_graft');
    assert(neutralRecipeBtn && erbRecipeBtn && stRecipeBtn, 'expected recipe buttons');

    // 1. User chooses "erb"; neutral (0, 0) Sculpt Preset keeps "erb"
    sw.setPitchUnit('erb', false);
    assert.strictEqual(sw.state.pitchUnit, 'erb');
    await lofiBtn.click();
    assert.strictEqual(sw.state.pitchUnit, 'erb', 'neutral preset must preserve erb');

    // 2. Neutral (0, 0) Chimera Recipe keeps "erb"
    await neutralRecipeBtn.click();
    assert.strictEqual(sw.state.pitchUnit, 'erb', 'neutral recipe must preserve erb');

    // 3. Neutral (0, 0) JSON patch keeps "erb"
    assert.strictEqual(
      sw.importJsonPatchText(
        JSON.stringify({ params: { nonlinear: { warmth_drive: 1.2 } } }),
        'neutral.json'
      ),
      true
    );
    assert.strictEqual(sw.state.pitchUnit, 'erb', 'neutral JSON patch must preserve erb');

    // 4. User chooses "st"; neutral preset/recipe/patch keeps "st"
    sw.setPitchUnit('st', false);
    await lofiBtn.click();
    assert.strictEqual(sw.state.pitchUnit, 'st', 'neutral preset must preserve st');
    await neutralRecipeBtn.click();
    assert.strictEqual(sw.state.pitchUnit, 'st', 'neutral recipe must preserve st');
    sw.importJsonPatchText(
      JSON.stringify({ params: { nonlinear: { warmth_drive: 0.7 } } }),
      'neutral_st.json'
    );
    assert.strictEqual(sw.state.pitchUnit, 'st', 'neutral JSON patch must preserve st');

    // 5. Active non-zero pitch_shift_erb switches "st" -> "erb" across preset, recipe, and JSON patch
    sw.setPitchUnit('st', false);
    await erbPresetBtn.click();
    assert.strictEqual(sw.state.pitchUnit, 'erb', 'non-zero ERB preset must switch to erb');

    sw.setPitchUnit('st', false);
    await erbRecipeBtn.click();
    assert.strictEqual(sw.state.pitchUnit, 'erb', 'non-zero ERB recipe must switch to erb');

    sw.setPitchUnit('st', false);
    sw.importJsonPatchText(
      JSON.stringify({ params: { macros: { pitch_shift_erb: 1.5, pitch_shift_semitones: 0 } } }),
      'erb_patch.json'
    );
    assert.strictEqual(sw.state.pitchUnit, 'erb', 'non-zero ERB JSON patch must switch to erb');

    // 6. Active non-zero pitch_shift_semitones switches "erb" -> "st" across preset, recipe, and JSON patch
    sw.setPitchUnit('erb', false);
    await stPresetBtn.click();
    assert.strictEqual(sw.state.pitchUnit, 'st', 'non-zero semitone preset must switch to st');

    sw.setPitchUnit('erb', false);
    await stRecipeBtn.click();
    assert.strictEqual(sw.state.pitchUnit, 'st', 'non-zero semitone recipe must switch to st');

    sw.setPitchUnit('erb', false);
    sw.importJsonPatchText(
      JSON.stringify({ params: { macros: { pitch_shift_erb: 0, pitch_shift_semitones: -3.0 } } }),
      'st_patch.json'
    );
    assert.strictEqual(sw.state.pitchUnit, 'st', 'non-zero semitone JSON patch must switch to st');
  }

  // === Item 3 (P27 #1): syncWrappedFlowArrows hides wrapped leading arrows & restores on resize ===
  {
    const { sw, fakeWindow, bcItems, obSteps } = await bootApp();

    // 1. Single-row layout (all offsetTop = 0): all arrows visible (hidden === false)
    bcItems.forEach((it) => { it.offsetTop = 0; });
    obSteps.forEach((it) => { it.offsetTop = 0; });
    sw.syncWrappedFlowArrows();
    assert.strictEqual(bcItems[0].querySelector('.bc-arrow'), null, 'bc item #1 has no arrow');
    for (let i = 1; i < bcItems.length; i++) {
      assert.strictEqual(
        bcItems[i].querySelector('.bc-arrow').hidden,
        false,
        `bc item #${i + 1} arrow must be visible on single row`
      );
    }
    assert.strictEqual(obSteps[0].querySelector('.ob-arrow'), null, 'ob step #1 has no arrow');
    for (let i = 1; i < obSteps.length; i++) {
      assert.strictEqual(
        obSteps[i].querySelector('.ob-arrow').hidden,
        false,
        `ob step #${i + 1} arrow must be visible on single row`
      );
    }

    // 2. Wrapped layout: item 3 wraps to row 2 (offsetTop=32), item 4 stays on row 2 (offsetTop=32);
    //    onboarding step 2 wraps to row 2 (offsetTop=28)
    bcItems[0].offsetTop = 0;
    bcItems[1].offsetTop = 0;
    bcItems[2].offsetTop = 0;
    bcItems[3].offsetTop = 32;
    bcItems[4].offsetTop = 32;
    obSteps[0].offsetTop = 0;
    obSteps[1].offsetTop = 0;
    obSteps[2].offsetTop = 28;
    sw.syncWrappedFlowArrows();

    assert.strictEqual(bcItems[1].querySelector('.bc-arrow').hidden, false);
    assert.strictEqual(bcItems[2].querySelector('.bc-arrow').hidden, false);
    assert.strictEqual(
      bcItems[3].querySelector('.bc-arrow').hidden,
      true,
      'wrapped bcItem[3] leading arrow must be hidden'
    );
    assert.strictEqual(
      bcItems[4].querySelector('.bc-arrow').hidden,
      false,
      'same-row bcItem[4] leading arrow must remain visible between item 4 and item 5'
    );
    assert.strictEqual(obSteps[1].querySelector('.ob-arrow').hidden, false);
    assert.strictEqual(
      obSteps[2].querySelector('.ob-arrow').hidden,
      true,
      'wrapped obStep[2] leading arrow must be hidden'
    );

    // 3. Resize back to single-row (all offsetTop = 0) and fire window resize event
    bcItems.forEach((it) => { it.offsetTop = 0; });
    obSteps.forEach((it) => { it.offsetTop = 0; });
    fakeWindow.dispatchEvent({ type: 'resize' });
    for (let i = 1; i < bcItems.length; i++) {
      assert.strictEqual(
        bcItems[i].querySelector('.bc-arrow').hidden,
        false,
        `bc item #${i + 1} arrow must restore visible after resize back to single row`
      );
    }
    for (let i = 1; i < obSteps.length; i++) {
      assert.strictEqual(
        obSteps[i].querySelector('.ob-arrow').hidden,
        false,
        `ob step #${i + 1} arrow must restore visible after resize back to single row`
      );
    }
  }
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
        "Web UI Round 30 Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

#[test]
fn round30_web_html_and_css_contracts() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");

    // 1. Breadcrumb .bc-item wrappers (5 items; #1 no arrow, #2..#5 start with leading arrow)
    let bc_nav_start = index_html
        .find(r#"<nav class="signal-breadcrumb""#)
        .expect(".signal-breadcrumb in web/index.html");
    let bc_nav_end = index_html[bc_nav_start..]
        .find("</nav>")
        .map(|i| bc_nav_start + i)
        .expect("closing </nav> for .signal-breadcrumb");
    let bc_slice = &index_html[bc_nav_start..bc_nav_end];
    let bc_chunks: Vec<&str> = bc_slice
        .split(r#"<span class="bc-item">"#)
        .skip(1)
        .collect();
    assert_eq!(bc_chunks.len(), 5, "expected 5 .bc-item wrappers");
    assert!(
        !bc_chunks[0].contains("bc-arrow"),
        ".bc-item #1 must have no .bc-arrow: {}",
        bc_chunks[0]
    );
    for (idx, chunk) in bc_chunks.iter().enumerate().skip(1) {
        let trimmed = chunk.trim_start();
        assert!(
            trimmed.starts_with(r#"<span class="bc-arrow" aria-hidden="true">→</span>"#),
            ".bc-item #{} must start with leading .bc-arrow: {trimmed}",
            idx + 1
        );
        let arrow_pos = chunk.find(r#"class="bc-arrow""#).unwrap();
        let btn_pos = chunk.find(r#"class="bc-step""#).unwrap();
        assert!(
            arrow_pos < btn_pos,
            ".bc-item #{} leading .bc-arrow must precede <button class=\"bc-step\">",
            idx + 1
        );
    }

    // 2. Onboarding .ob-step wrappers (3 steps; #1 no arrow, #2..#3 start with leading arrow)
    let ob_start = index_html
        .find(r#"<div class="onboarding-steps">"#)
        .expect(".onboarding-steps in web/index.html");
    let ob_end = index_html[ob_start..]
        .find("</div>")
        .map(|i| ob_start + i)
        .expect("closing </div> for .onboarding-steps");
    let ob_slice = &index_html[ob_start..ob_end];
    let ob_chunks: Vec<&str> = ob_slice
        .split(r#"<span class="ob-step">"#)
        .skip(1)
        .collect();
    assert_eq!(ob_chunks.len(), 3, "expected 3 .ob-step wrappers");
    assert!(
        !ob_chunks[0].contains("ob-arrow"),
        ".ob-step #1 must have no .ob-arrow: {}",
        ob_chunks[0]
    );
    for (idx, chunk) in ob_chunks.iter().enumerate().skip(1) {
        let trimmed = chunk.trim_start();
        assert!(
            trimmed.starts_with(r#"<span class="ob-arrow" aria-hidden="true">→</span>"#),
            ".ob-step #{} must start with leading .ob-arrow: {trimmed}",
            idx + 1
        );
    }

    // 3. Item 4 (P27 #2): Shortened Chord Smooth <-> Clash label & full #help-clash_unified copy
    assert!(
        index_html.contains(r#"<label for="s-clash_unified">Chord Smooth ↔ Clash</label>"#),
        "web/index.html must use shortened Chord Smooth <-> Clash label"
    );
    assert!(
        !index_html.contains(
            r#"<label for="s-clash_unified">Chord Smooth ↔ Clash (Harmonic Blend / Tension)</label>"#
        ),
        "web/index.html must not keep long parenthetical on #s-clash_unified label"
    );
    assert!(
        index_html.contains(
            "Harmonic Blend / Tension · Blend-Clash / Dissonance Gravity · CLI: --dissonance / --blend-clash · JSON: psycho.dissonance_gravity"
        ),
        "#help-clash_unified must retain Harmonic Blend / Tension · Blend-Clash / Dissonance Gravity"
    );

    // 4. CSS contracts: @media (max-width: 1400px), no @media (max-width: 1260px), inline-flex, [hidden]
    assert!(
        !style_css.contains("@media (max-width: 1260px)"),
        "web/style.css must not contain separate @media (max-width: 1260px) block"
    );
    let m1400_start = style_css
        .find("@media (max-width: 1400px) {")
        .expect("@media (max-width: 1400px) block in web/style.css");
    let m1400_end = style_css[m1400_start + 1..]
        .find("@media ")
        .map(|i| m1400_start + 1 + i)
        .unwrap_or(style_css.len());
    let m1400_slice = &style_css[m1400_start..m1400_end];
    for needle in [
        ".signal-breadcrumb {",
        "padding: 6px 10px;",
        "gap: 4px;",
        ".bc-step {",
        "padding: 3px 6px;",
        "font-size: 10.5px;",
        ".bc-state {",
        "font-size: 11px;",
    ] {
        assert!(
            m1400_slice.contains(needle),
            "@media (max-width: 1400px) must contain '{needle}':\n{m1400_slice}"
        );
    }
    assert!(
        style_css
            .contains(".bc-item,\n.ob-step {\n  display: inline-flex;\n  align-items: center;"),
        "web/style.css must preserve .bc-item, .ob-step inline-flex rule"
    );
    assert!(
        style_css.contains(".bc-arrow[hidden],\n.ob-arrow[hidden] {\n  display: none;\n}")
            || (style_css.contains(".bc-arrow[hidden]")
                && style_css.contains(".ob-arrow[hidden]")
                && style_css.contains("display: none;")),
        "web/style.css must hide .bc-arrow[hidden] and .ob-arrow[hidden]"
    );
}

#[test]
fn round30_readme_and_cargo_metadata_contracts() {
    let readme = include_str!("../../../README.md");
    let root_toml = include_str!("../../../Cargo.toml");
    let core_toml = include_str!("../Cargo.toml");
    let cli_toml = include_str!("../../sacredwaves_cli/Cargo.toml");

    // 1. README synopsis, Piping & Batching, and I/O, Analysis & Patching
    for synopsis_line in [
        "sacredwaves sculpt <input|-> ... (-o <out.wav|-> | --out-dir <dir>) [-r] [OPTIONS]",
        "sacredwaves chimera <host> [<host2> ...] <donor> (-o <out.wav|-> | --out-dir <dir>) [-r] [OPTIONS]",
        "sacredwaves stems <input|-> ... --out-dir <dir> [-r] [OPTIONS]",
    ] {
        assert!(
            readme.contains(synopsis_line),
            "README.md CLI synopsis missing: {synopsis_line}"
        );
    }

    let piping_line = readme
        .lines()
        .find(|line| line.starts_with("**Piping & Batching:**"))
        .expect("README.md **Piping & Batching:** paragraph");
    for needle in [
        "-r, --recursive",
        "preserving subfolder structure",
        "kicks_2",
    ] {
        assert!(
            piping_line.contains(needle),
            "**Piping & Batching:** missing '{needle}':\n{piping_line}"
        );
    }

    let io_line = readme
        .lines()
        .find(|line| line.contains("**I/O, Analysis & Patching**"))
        .expect("README.md **I/O, Analysis & Patching** row");
    assert!(
        io_line.contains("`--out-dir <dir>`, `-r, --recursive`"),
        "**I/O, Analysis & Patching** must list `-r, --recursive` right after `--out-dir <dir>`: {io_line}"
    );

    // 2. Cargo.toml metadata
    assert!(
        root_toml
            .contains(r#"documentation = "https://github.com/clintburgos/sacredwaves2#readme""#),
        "root Cargo.toml must point documentation to GitHub README"
    );
    assert!(
        core_toml.contains("documentation.workspace = true")
            && core_toml.contains(r#"exclude = ["tests/**"]"#),
        "sacredwaves_core/Cargo.toml must inherit workspace documentation and exclude tests/**"
    );
    assert!(
        cli_toml.contains("documentation.workspace = true")
            && cli_toml.contains(r#"exclude = ["tests/**"]"#),
        "sacredwaves_cli/Cargo.toml must inherit workspace documentation and exclude tests/**"
    );
}

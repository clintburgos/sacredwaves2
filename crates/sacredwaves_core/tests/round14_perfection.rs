//! Black-box Round 14 acceptance and regression tests covering nonlinear bypass warnings, preview telemetry schema symmetry, canonical Stage 3 mirror docs, and Web UI behavioral contracts.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use sacredwaves_core::nonlinear_chamber::collect_sculpt_warnings;
use sacredwaves_core::SculptParams;

#[test]
fn nonlinear_round14_collect_sculpt_warnings_hits_warmth_conflict() {
    let mut conflict = SculptParams::default();
    conflict.nonlinear.preserve_transient_crest = true;
    conflict.nonlinear.transient_nonlinear = 0.0;
    conflict.nonlinear.hits_warmth = Some(2.0);
    let warnings = collect_sculpt_warnings(&conflict);
    assert!(
        warnings.contains(
            &"Hits Warmth Override (--hits-warmth) > 0 overrides Hits FX Mix (--hits-fx) = 0 while Keep Drum Snap (--bypass-hits-squeeze) is enabled; clear Hits Warmth Override for dry Hits"
        ),
        "expected hits_warmth conflict warning, got: {warnings:?}"
    );

    let mut allowed = SculptParams::default();
    allowed.nonlinear.transient_nonlinear = 1.0;
    allowed.nonlinear.preserve_transient_crest = false;
    allowed.nonlinear.hits_warmth = Some(2.5);
    let ok_warnings = collect_sculpt_warnings(&allowed);
    assert!(
        !ok_warnings.contains(
            &"Hits Warmth Override (--hits-warmth) > 0 overrides Hits FX Mix (--hits-fx) = 0 while Keep Drum Snap (--bypass-hits-squeeze) is enabled; clear Hits Warmth Override for dry Hits"
        ),
        "unexpected hits_warmth conflict warning when transient_nonlinear=1.0: {ok_warnings:?}"
    );
}

#[test]
fn types_and_readme_round14_canonical_stage3_mirror_docs() {
    let types_rs = include_str!("../src/types.rs");
    let readme = include_str!("../../../README.md");

    assert!(
        types_rs.contains("`psycho.dissonance_gravity` and `psycho.sub_clean_strength` are canonical, so partial JSON patches and Rust callers only need to set one key"),
        "expected canonical Stage 3 mirror doc note on SculptParams in types.rs"
    );
    assert!(
        types_rs.contains(
            "exists solely as an auto-synced v0.1 mirror of canonical `psycho.sub_clean_strength`"
        ) && types_rs.contains(
            "exists solely as an auto-synced v0.1 mirror of canonical `psycho.dissonance_gravity`"
        ),
        "expected v0.1 mirror doc notes on MacroControls in types.rs"
    );
    assert!(
        readme.contains("**Canonical keys vs. v0.1 mirror:** `psycho.dissonance_gravity` and `psycho.sub_clean_strength` are canonical, so partial JSON patches and Rust callers only need to set one key (browser patch export emits only the canonical `psycho.*` keys, and `macros.*` exists solely as an auto-synced v0.1 mirror)."),
        "expected canonical vs v0.1 mirror note in README.md"
    );
}

#[test]
fn web_ui_round14_contracts_and_behavioral_harness() {
    let index_html = include_str!("../web/index.html");

    assert!(
        index_html.contains(
            r#"id="bypass-nonlinear-btn" class="btn btn-ghost btn-compact chamber-bypass" data-chamber="nonlinear" aria-pressed="false" aria-label="Bypass Stage 4 Compression, Warmth &amp; Grit" title="Bypass Stage 4 Compression, Warmth &amp; Grit""#
        ),
        "expected plain-English Stage 4 bypass tooltip and aria-label in index.html"
    );

    let node_ver = Command::new("node").arg("--version").output();
    if let Ok(ver) = node_ver {
        if ver.status.success() {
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

function makeCanvasCtx(drawLog) {
  return {
    _dash: [],
    save() {},
    restore() {},
    scale() {},
    clearRect() {},
    fillRect() {},
    beginPath() {},
    moveTo() {},
    lineTo() {},
    stroke() { drawLog.strokes.push({ dash: [...this._dash], strokeStyle: this.strokeStyle }); },
    setLineDash(d) { this._dash = [...d]; drawLog.dashes.push([...d]); },
    fillText(text, x, y) { drawLog.texts.push({ text: String(text), x, y }); },
    createLinearGradient() { return { addColorStop() {} }; },
    strokeStyle: '',
    fillStyle: '',
    font: '',
    textAlign: '',
    lineWidth: 1,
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
    this.min = '';
    this.max = '';
    this.step = '';
    this.type = '';
    this.options = [];
    this.files = [];
    this.open = false;
    this.clientWidth = 800;
    this.clientHeight = 260;
    this._ctxLog = { dashes: [], strokes: [], texts: [] };
    this._ctx2d = makeCanvasCtx(this._ctxLog);
  }
  get parentNode() { return this.parentElement; }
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
  async click() {
    for (const fn of (this._listeners.click || [])) await fn({ type: 'click', preventDefault() {} });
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
  showModal() { this.open = true; }
  close() { this.open = false; }
  getBoundingClientRect() { return { left: 0, top: 0, width: 800, height: 260 }; }
  getContext(kind) { return kind === '2d' ? this._ctx2d : null; }
}

const byId = new Map();
const sliderRows = [];
const allClasses = new Map();
const getEl = (id, tag = 'div') => {
  if (!byId.has(id)) byId.set(id, new FakeElement(tag, id));
  return byId.get(id);
};

// Parse all real slider-row elements from index.html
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

  sliderRows.push(row);
}

// Register structural UI buttons/elements expected by bindEvents/init
const legLayers = new FakeElement('span', '');
legLayers.classList.add('leg-layers');
allClasses.set('.leg-layers', [legLayers]);
allClasses.set('.slider-row', sliderRows);
allClasses.set('.chamber-bypass', []);
allClasses.set('.chamber-reset', []);
allClasses.set('.chamber-mutate', []);
allClasses.set('.lock-pin', []);
allClasses.set('.preset-btn', []);
allClasses.set('.ab-toggle', []);
allClasses.set('.quick-corner-btn', []);
allClasses.set('[data-canvas-view]', []);
allClasses.set('[data-scale-mode]', []);

const defaultPresetsPayload = {
  schema_version: 1,
  defaults: {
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
  },
  chimera_defaults: {
    alignment: 'loop',
    body_from_donor: 0,
    drift_from_donor: 0,
    transients_from_donor: 0,
    dust_from_donor: 0,
    extreme_physics: false,
  },
  presets: [],
  chimera_recipes: [
    {
      slug: 'body_x_drum_hits',
      name: 'Body x Drum Hits',
      description: 'Test recipe',
      recommended_host_demo: 'demo:corner2',
      recommended_donor_demo: 'demo:corner1',
      chimera: {
        alignment: 'loop',
        body_from_donor: 0,
        drift_from_donor: 0,
        transients_from_donor: 1,
        dust_from_donor: 0,
        extreme_physics: false,
      },
      params: null,
    },
  ],
  ranges: null,
};

let fetchHandler = async (url) => {
  if (url === '/api/presets') {
    return { ok: true, status: 200, json: async () => defaultPresetsPayload };
  }
  if (url === '/api/fixtures') {
    return { ok: true, status: 200, json: async () => ({ fixtures: [] }) };
  }
  if (url === '/api/slots') {
    return { ok: true, status: 200, json: async () => ({ slots: [] }) };
  }
  if (url.startsWith('/api/patch')) {
    return {
      ok: true,
      status: 200,
      headers: { get: () => '0' },
      json: async () => defaultPresetsPayload.defaults,
    };
  }
  return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => ({}), arrayBuffer: async () => new ArrayBuffer(8) };
};

const fakeDocument = {
  body: new FakeElement('body', ''),
  activeElement: null,
  getElementById(id) {
    let tag = 'div';
    if (id.includes('btn') || id.startsWith('v-')) tag = 'button';
    if (id.includes('checkbox') || id === 'auto-preview' || id === 'loop-toggle' || id === 'extreme-physics' || id === 'sub-mono-fold' || id === 'preserve-transient-crest' || id === 'bypass-ceiling' || id === 'sync-patch-toggle') tag = 'input';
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
  addEventListener() {},
};

const fakeWindow = {
  devicePixelRatio: 1,
  addEventListener() {},
  matchMedia: () => ({ matches: false }),
  AudioContext: class {
    constructor() { this.destination = {}; this.currentTime = 0; }
    createGain() { return { gain: { value: 1, setValueAtTime() {} }, connect() {} }; }
    createBiquadFilter() { return { type: '', frequency: { value: 0 }, Q: { value: 0 }, connect() {} }; }
    createBufferSource() { return { buffer: null, loop: false, connect() {}, start() {}, stop() {}, disconnect() {}, onended: null }; }
    decodeAudioData() { return Promise.resolve({ duration: 0.5, sampleRate: 44100, numberOfChannels: 1, getChannelData: () => new Float32Array(100) }); }
    resume() { return Promise.resolve(); }
  },
};

const storage = new Map();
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
    state, els, buildJsonPatchObject, mergeSculptParamsObj, collectRawState,
    resetSingleSliderRow, uploadSlotFile, analyzeFixture, syncSliderChange,
    drawLayersSpectrumView, drawHistogram, updateReadoutForIndex,
    startInstantDemoStream, renderPreview, sliderRows,
    setSliderModelValue, getSliderModelValue,
    __initPromise: init(),
  };\n})();`
);

(async () => {
  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;

  // 1. buildJsonPatchObject omits macros.sub_lock and macros.blend_clash while keeping psycho.*; collectRawState stays untouched; mergeSculptParamsObj re-mirrors on load
  const subRow = sw.sliderRows().find((r) => r.dataset.param === 'sub_lock_unified');
  const clashRow = sw.sliderRows().find((r) => r.dataset.param === 'clash_unified');
  sw.setSliderModelValue(subRow, 0.42, false);
  sw.setSliderModelValue(clashRow, -0.35, false);

  const raw = sw.collectRawState();
  assert.strictEqual(raw.params.macros.sub_lock, 0.42, 'collectRawState must keep macros.sub_lock');
  assert.strictEqual(raw.params.macros.blend_clash, -0.35, 'collectRawState must keep macros.blend_clash');

  const exportedPatch = sw.buildJsonPatchObject();
  assert.strictEqual('sub_lock' in exportedPatch.params.macros, false, 'exported macros must omit sub_lock');
  assert.strictEqual('blend_clash' in exportedPatch.params.macros, false, 'exported macros must omit blend_clash');
  assert.strictEqual(exportedPatch.params.psycho.sub_clean_strength, 0.42);
  assert.strictEqual(exportedPatch.params.psycho.dissonance_gravity, -0.35);

  const remerged = sw.mergeSculptParamsObj(defaultPresetsPayload.defaults, exportedPatch.params);
  assert.strictEqual(remerged.macros.sub_lock, 0.42, 'mergeSculptParamsObj must re-mirror sub_lock');
  assert.strictEqual(remerged.macros.blend_clash, -0.35, 'mergeSculptParamsObj must re-mirror blend_clash');
  assert.strictEqual(remerged.psycho.sub_clean_strength, 0.42);
  assert.strictEqual(remerged.psycho.dissonance_gravity, -0.35);

  // Reset those sliders cleanly before next check
  sw.setSliderModelValue(subRow, 0, false);
  sw.setSliderModelValue(clashRow, 0, false);

  // 2. resetSingleSliderRow no-op guard (normal & optional "Auto" rows)
  const sqRow = sw.sliderRows().find((r) => r.dataset.param === 'squeeze_amount');
  const hitsWarmRow = sw.sliderRows().find((r) => r.dataset.param === 'hits_warmth');
  sw.state.undoStack.length = 0;
  sw.state.gainStripStale = false;
  sw.state.pendingPatchSync = false;
  sw.els.mPostNull.textContent = '-300.0 dB';
  sw.els.mPostNull.classList.remove('is-stale');

  sw.resetSingleSliderRow(sqRow);
  assert.strictEqual(sw.state.undoStack.length, 0, 'no-op reset must not push undo');
  assert.strictEqual(sw.state.gainStripStale, false, 'no-op reset must not mark gain strip stale');
  assert.strictEqual(sw.state.pendingPatchSync, false, 'no-op reset must not trigger patch sync');
  assert.strictEqual(sw.els.mPostNull.classList.contains('is-stale'), false);
  assert.strictEqual(sw.els.statusText.textContent, 'Per-Band Squeeze already at default');

  sw.state.bypassed.nonlinear = true;
  sw.resetSingleSliderRow(sqRow);
  assert.strictEqual(sw.els.statusText.textContent, 'Per-Band Squeeze already at default (Stage 4 is bypassed)');
  sw.state.bypassed.nonlinear = false;

  sw.resetSingleSliderRow(hitsWarmRow);
  assert.strictEqual(sw.state.undoStack.length, 0, 'no-op optional reset must not push undo');
  assert.strictEqual(sw.state.gainStripStale, false, 'no-op optional reset must not mark stale');
  assert.strictEqual(sw.els.statusText.textContent, 'Hits Warmth Override already at default');

  // Non-default reset still pushes undo and marks stale
  sw.setSliderModelValue(sqRow, 0.5, false);
  sw.resetSingleSliderRow(sqRow);
  assert.strictEqual(sw.state.undoStack.length, 1, 'active reset must push undo');
  assert.strictEqual(sw.state.gainStripStale, true, 'active reset must mark gain strip stale');

  // 3. uploadSlotFile & analyzeFixture preserve state.cachedFiles[slot] on HTTP 400
  const keptFile = { name: 'kept.wav', size: 1024, arrayBuffer: async () => new ArrayBuffer(16) };
  const badFile = { name: 'bad.wav', size: 1024, arrayBuffer: async () => new ArrayBuffer(16) };
  const goodFile = { name: 'good.wav', size: 1024, arrayBuffer: async () => new ArrayBuffer(16) };
  sw.state.cachedFiles.host = keptFile;
  fetchHandler = async (url) => {
    if (url.startsWith('/api/upload') || url === '/api/analyze') {
      return { ok: false, status: 400, json: async () => ({ error: 'bad input' }) };
    }
    return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => ({}) };
  };
  await sw.uploadSlotFile('host', badFile);
  assert.strictEqual(sw.state.cachedFiles.host, keptFile, 'HTTP 400 upload must preserve cachedFiles.host');
  await sw.analyzeFixture('host', 'demo:corner1');
  assert.strictEqual(sw.state.cachedFiles.host, keptFile, 'HTTP 400 analyze must preserve cachedFiles.host');

  const makeSlotPayload = (slot, path) => ({
    slot,
    path,
    duration_sec: 1.0,
    sample_rate: 44100,
    channels: 1,
    peak_dbfs: -1.5,
    rms_dbfs: -14.2,
    crest_factor_db: 12.7,
    tonal_tracks: 12,
    transient_events: 8,
    significant_partial_count: 5,
    band_center_hz: new Array(48).fill(440),
    band_center_erb: new Array(48).fill(10),
    layer_histograms: {
      tonal: new Array(48).fill(1/144),
      transients: new Array(48).fill(1/144),
      dust: new Array(48).fill(1/144),
    },
    profile: {
      tonal_energy_ratio: 0.5,
      transient_energy_ratio: 0.3,
      dust_energy_ratio: 0.2,
      mean_erb_centroid: 10.0,
      mean_centroid_hz: 440.0,
      spectral_spread_erb: 2.5,
      drift_volatility: 0.01,
      roughness_index: 0.05,
      sub_bass_ratio: 0.1,
      sub_lr_correlation: 1.0,
      transient_density_hz: 8.0,
      band_energy_histogram: new Array(48).fill(1/48),
      band_loudness_histogram: new Array(48).fill(0.5),
    },
  });

  fetchHandler = async (url) => {
    if (url.startsWith('/api/upload')) {
      return { ok: true, status: 200, json: async () => makeSlotPayload('host', 'good.wav') };
    }
    if (url === '/api/analyze') {
      return { ok: true, status: 200, json: async () => makeSlotPayload('host', 'demo:corner1') };
    }
    return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => ({}), arrayBuffer: async () => new ArrayBuffer(8) };
  };
  await sw.uploadSlotFile('host', goodFile);
  assert.strictEqual(sw.state.cachedFiles.host, goodFile, 'HTTP 200 upload updates cachedFiles.host');
  await sw.analyzeFixture('host', 'demo:corner1');
  assert.strictEqual(sw.state.cachedFiles.host, null, 'HTTP 200 analyze clears cachedFiles.host');

  // 4. syncSliderChange sets queued status when !state.host
  sw.state.host = null;
  sw.syncSliderChange(sqRow, { triggerRender: true, persist: false });
  assert.strictEqual(
    sw.els.statusText.textContent,
    'Setting queued — click Load & Play Built-in Demo, drop a file, or press Render Preview to hear it'
  );

  // 5. recipeButtons click invokes startInstantDemoStream immediately when !state.host and renders preview even if autoPreview unchecked
  sw.state.host = null;
  sw.state.donor = null;
  sw.els.autoPreview.checked = false;
  const calledUrls = [];
  fetchHandler = async (url, init) => {
    calledUrls.push(url);
    if (url.startsWith('/api/original?demo=')) {
      return { ok: true, status: 200, arrayBuffer: async () => new ArrayBuffer(16) };
    }
    if (url === '/api/analyze') {
      const body = init?.body ? JSON.parse(init.body) : {};
      return { ok: true, status: 200, json: async () => makeSlotPayload(body.slot || 'host', body.path || 'demo:corner2') };
    }
    if (url.startsWith('/api/preview')) {
      return {
        ok: true,
        status: 200,
        headers: { get: (h) => (h === 'X-Output-Peak-Dbfs' ? '-1.0' : h === 'X-Active-Patch-Version' ? '1' : null) },
        arrayBuffer: async () => new ArrayBuffer(16),
      };
    }
    return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => ({}), arrayBuffer: async () => new ArrayBuffer(8) };
  };
  const recipeBtn = sw.els.recipeButtons.children[0];
  assert(recipeBtn, 'expected rendered recipe button');
  await recipeBtn.click();
  assert(calledUrls.some((u) => u.startsWith('/api/original?demo=corner2')), 'recipe click must invoke instant demo stream when !state.host');
  assert(calledUrls.some((u) => u.startsWith('/api/preview')), 'recipe click must call renderPreview even when autoPreview is unchecked');

  // 6. drawLayersSpectrumView dashed pre-preview curves, .leg-layers text, and Input->Sculpted readout
  const hostLayers = {
    tonal: new Array(48).fill(0.25),
    transients: new Array(48).fill(0.125),
    dust: new Array(48).fill(0.0625),
  };
  sw.state.host = makeSlotPayload('host', 'demo:corner1');
  sw.state.host.band_center_hz = new Array(48).fill(500);
  sw.state.host.band_center_erb = new Array(48).fill(10.7);
  sw.state.host.profile.band_energy_histogram = new Array(48).fill(0.25);
  sw.state.hostLayerHistograms = hostLayers;
  sw.state.sculptedLayerHistograms = null;
  sw.state.canvasView = 'layers';
  sw.state.scaleMode = 'peak';
  const ctx = sw.els.canvas.getContext('2d');
  sw.els.canvas._ctxLog.strokes.length = 0;
  sw.drawLayersSpectrumView(ctx, 44, 16, 700, 220, 800, 260);
  assert(
    sw.els.canvas._ctxLog.strokes.some((s) => s.dash.length === 2 && s.dash[0] === 4 && s.dash[1] === 3),
    'pre-preview 3-Layer Split must draw dashed curves'
  );
  assert(legLayers.innerHTML.includes('dashed = Input baseline'), 'pre-preview legend must note dashed Input baseline');
  sw.updateReadoutForIndex(0);
  assert(!sw.els.canvasHoverReadout.textContent.includes('→'), 'pre-preview readout must stay single-value');

  sw.state.sculptedLayerHistograms = {
    tonal: new Array(48).fill(0.5),
    transients: new Array(48).fill(0.25),
    dust: new Array(48).fill(0.125),
  };
  sw.drawLayersSpectrumView(ctx, 44, 16, 700, 220, 800, 260);
  assert(legLayers.innerHTML.includes('solid = Sculpted, dashed = Input'), 'post-preview legend must switch to solid vs dashed');
  sw.updateReadoutForIndex(0);
  assert(sw.els.canvasHoverReadout.textContent.includes('Body: 0.0→0.0 dB') || sw.els.canvasHoverReadout.textContent.includes('→'), 'post-preview layers readout must show Input->Sculpted');

  // 7. drawHistogram shared mode Input-referenced topDb, "0 dB (Input peak)", and readout parity
  sw.state.canvasView = 'spectrum';
  sw.state.scaleMode = 'shared';
  const hostHist = new Array(48).fill(0.01);
  hostHist[10] = 0.25;
  const sculptedHist = new Array(48).fill(0.01);
  sculptedHist[10] = 0.50; // +3.01 dB relative to maxHost
  sw.state.host.profile.band_energy_histogram = hostHist;
  sw.state.sculptedHistogram = sculptedHist;
  sw.els.canvas._ctxLog.texts.length = 0;
  sw.drawHistogram();
  const texts = sw.els.canvas._ctxLog.texts.map((t) => t.text);
  assert(texts.includes('+3.0dB'), `expected +3.0dB top gridline label, got: ${JSON.stringify(texts)}`);
  assert(texts.includes('0 dB (Input peak)'), `expected 0 dB (Input peak) line label, got: ${JSON.stringify(texts)}`);

  sw.updateReadoutForIndex(10);
  assert(
    sw.els.canvasHoverReadout.textContent.includes('Input: 0.0 dB · Sculpted: +3.0 dB'),
    `expected Input-referenced readout at boosted bin, got: ${sw.els.canvasHoverReadout.textContent}`
  );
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
                "Web UI behavioral Node harness failed:\nstdout: {}\nstderr: {}",
                String::from_utf8_lossy(&eval_out.stdout),
                String::from_utf8_lossy(&eval_out.stderr)
            );
        }
    }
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

    use sacredwaves_core::ear_space::hz_from_erb;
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
        fn as_f64(&self) -> Option<f64> {
            match self {
                JsonVal::Num(n) => Some(*n),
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
    fn http_preview_telemetry_json_schema_symmetry() {
        let tmp = TempDirGuard::new("sacredwaves_r14_preview_schema");
        let addr = start_server(&tmp.0);

        let (h_a, _) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.3}"#,
        );
        assert!(h_a.starts_with("HTTP/1.1 200 OK"));

        let (h_p, b_p) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"host"}"#,
        );
        assert!(h_p.starts_with("HTTP/1.1 200 OK"));
        let prev = MiniJson::parse(std::str::from_utf8(&b_p).unwrap()).unwrap();
        let prof = prev
            .get("sculpted_profile")
            .expect("sculpted_profile in preview telemetry");

        let required_keys = [
            "centroid_erb",
            "spread_erb",
            "mean_erb_centroid",
            "spectral_spread_erb",
            "mean_centroid_hz",
            "sub_cutoff_hz",
            "drift_volatility",
            "roughness_index",
            "sub_bass_ratio",
            "transient_density_hz",
            "sub_lr_correlation",
            "input_sub_lr_correlation",
        ];
        for key in required_keys {
            assert!(
                prof.get(key).and_then(JsonVal::as_f64).is_some(),
                "sculpted_profile missing numeric key '{key}': {prof:?}"
            );
        }

        let centroid_erb = prof.get("centroid_erb").and_then(JsonVal::as_f64).unwrap();
        let spread_erb = prof.get("spread_erb").and_then(JsonVal::as_f64).unwrap();
        let mean_erb_centroid = prof
            .get("mean_erb_centroid")
            .and_then(JsonVal::as_f64)
            .unwrap();
        let spectral_spread_erb = prof
            .get("spectral_spread_erb")
            .and_then(JsonVal::as_f64)
            .unwrap();
        let mean_centroid_hz = prof
            .get("mean_centroid_hz")
            .and_then(JsonVal::as_f64)
            .unwrap();
        let sub_cutoff_hz = prof.get("sub_cutoff_hz").and_then(JsonVal::as_f64).unwrap();

        assert!((mean_erb_centroid - centroid_erb).abs() < 1e-12);
        assert!((spectral_spread_erb - spread_erb).abs() < 1e-12);
        assert!((mean_centroid_hz - hz_from_erb(centroid_erb)).abs() < 1e-9);
        assert!((sub_cutoff_hz - 100.0).abs() < 1e-12);

        let (h_p2, b_p2) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","host_id":"host","params":{"psycho":{"sub_clean_cutoff_hz":125.0}}}"#,
        );
        assert!(h_p2.starts_with("HTTP/1.1 200 OK"));
        let prev2 = MiniJson::parse(std::str::from_utf8(&b_p2).unwrap()).unwrap();
        let sub2 = prev2
            .get("sculpted_profile")
            .and_then(|p| p.get("sub_cutoff_hz"))
            .and_then(JsonVal::as_f64)
            .unwrap();
        assert!((sub2 - 125.0).abs() < 1e-12);
    }
}

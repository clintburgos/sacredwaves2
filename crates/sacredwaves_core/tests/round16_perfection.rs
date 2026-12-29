//! Black-box Round 16 acceptance and regression tests covering plain-English ERB/warning copy, Chimera preset export fallback, and Web UI behavioral contracts.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use sacredwaves_core::nonlinear_chamber::collect_sculpt_warnings;
use sacredwaves_core::SculptParams;

#[test]
fn readme_round16_plain_english_erb_plomp_levelt_and_step0_path() {
    let readme = include_str!("../../../README.md");

    // 1. Plain-English ERB gloss at first mention
    assert!(
        readme
            .contains("ear-tuned pitch bands [ERB — spaced how human ears hear low-to-high notes]"),
        "README.md missing plain-English ERB gloss at first mention"
    );

    // 2. Chord Smooth/Clash [Plomp–Levelt...] in Signal Flow diagram & prose
    assert!(
        readme.contains("Chord Smooth/Clash [Plomp–Levelt harmonic blend & tension]"),
        "README.md Signal Flow diagram missing Chord Smooth/Clash [Plomp–Levelt harmonic blend & tension]"
    );
    assert!(
        readme.contains(
            "smooths beating chord clash or adds bell-like harmonic tension between upper partials"
        ) && readme.contains("[Plomp–Levelt curve]"),
        "README.md prose missing plain-English Chord Smooth/Clash + [Plomp–Levelt curve] gloss"
    );

    // 3. Step 0 export PATH="$HOME/.local/bin:$PATH" note
    assert!(
        readme.contains(r#"export PATH="$HOME/.local/bin:$PATH""#),
        "README.md Step 0 missing ~/.local/bin PATH export note"
    );
}

#[test]
fn nonlinear_round16_collect_sculpt_warnings_plain_english_no_raw_identifiers() {
    // 1. Per-Band Squeeze > 0 with Squeeze Ratio = 1.0:1
    let mut sq = SculptParams::default();
    sq.nonlinear.squeeze_amount = 0.5;
    sq.nonlinear.squeeze_ratio = 1.0;
    let sq_warnings = collect_sculpt_warnings(&sq);
    assert!(
        sq_warnings
            .iter()
            .any(|w| w.contains("Per-Band Squeeze") && w.contains("Squeeze Ratio is 1.0:1")),
        "expected plain-English Per-Band Squeeze / Squeeze Ratio is 1.0:1 warning, got: {sq_warnings:?}"
    );

    // 2. Hits Squeeze Override (--hits-squeeze) while Keep Drum Snap (--bypass-hits-squeeze) enabled
    let mut hs = SculptParams::default();
    hs.nonlinear.preserve_transient_crest = true;
    hs.nonlinear.hits_squeeze = Some(0.6);
    let hs_warnings = collect_sculpt_warnings(&hs);
    assert!(
        hs_warnings.iter().any(|w| {
            w.contains("Hits Squeeze Override (--hits-squeeze)")
                && w.contains("Keep Drum Snap (--bypass-hits-squeeze)")
        }),
        "expected plain-English Hits Squeeze Override / Keep Drum Snap warning, got: {hs_warnings:?}"
    );

    // 3. Hits Warmth Override (--hits-warmth) > 0 while Hits FX Mix (--hits-fx) = 0 and Keep Drum Snap enabled
    let mut hw = SculptParams::default();
    hw.nonlinear.preserve_transient_crest = true;
    hw.nonlinear.transient_nonlinear = 0.0;
    hw.nonlinear.hits_warmth = Some(1.5);
    let hw_warnings = collect_sculpt_warnings(&hw);
    assert!(
        hw_warnings.iter().any(|w| {
            w.contains("Hits Warmth Override (--hits-warmth)")
                && w.contains("Hits FX Mix (--hits-fx)")
                && w.contains("Keep Drum Snap (--bypass-hits-squeeze)")
        }),
        "expected plain-English Hits Warmth Override / Hits FX Mix warning, got: {hw_warnings:?}"
    );

    // None of the warnings may leak raw internal struct field identifiers.
    for w in sq_warnings
        .iter()
        .chain(hs_warnings.iter())
        .chain(hw_warnings.iter())
    {
        for raw_ident in [
            "preserve_transient_crest",
            "transient_nonlinear",
            "squeeze_ratio",
        ] {
            assert!(
                !w.contains(raw_ident),
                "collect_sculpt_warnings leaked raw identifier '{raw_ident}': {w}"
            );
        }
    }

    // Default parameters emit zero warnings.
    assert!(collect_sculpt_warnings(&SculptParams::default()).is_empty());
}

#[test]
fn web_ui_round16_behavioral_harness() {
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

// Intentionally omits measureText and roundRect to enforce FakeCtx compatibility.
function makeCanvasCtx(drawLog) {
  return {
    _dash: [],
    save() {},
    restore() {},
    scale() {},
    clearRect() {},
    fillRect(x, y, w, h) {
      drawLog.rects.push({ x, y, w, h, fillStyle: this.fillStyle });
    },
    beginPath() {},
    moveTo() {},
    lineTo() {},
    stroke() { drawLog.strokes.push({ dash: [...this._dash], strokeStyle: this.strokeStyle }); },
    setLineDash(d) { this._dash = [...d]; drawLog.dashes.push([...d]); },
    fillText(text, x, y, maxWidth) {
      drawLog.texts.push({
        text: String(text),
        x,
        y,
        maxWidth,
        font: this.font,
        textAlign: this.textAlign,
        fillStyle: this.fillStyle,
      });
    },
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
    this.inputMode = '';
    this.placeholder = '';
    this.options = [];
    this.files = [];
    this.open = false;
    this.paused = true;
    this.currentTime = 0;
    this.duration = NaN;
    this.src = '';
    this.clientWidth = 800;
    this.clientHeight = 260;
    this._ctxLog = { dashes: [], strokes: [], texts: [], rects: [] };
    this._ctx2d = makeCanvasCtx(this._ctxLog);
  }
  get parentNode() { return this.parentElement; }
  get isConnected() {
    let cur = this;
    while (cur) {
      if (cur === fakeDocument.body) return true;
      cur = cur.parentElement;
    }
    return false;
  }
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
  replaceWith(node) {
    if (!this.parentElement) return;
    const idx = this.parentElement.children.indexOf(this);
    node.parentElement = this.parentElement;
    if (idx >= 0) this.parentElement.children.splice(idx, 1, node);
    else this.parentElement.children.push(node);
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
      if (sel === '.s-val-input') return el.classList.contains('s-val-input');
      if (sel === '.s-val-unit') return el.classList.contains('s-val-unit');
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
  select() {}
  blur() {}
  pause() { this.paused = true; }
  play() { this.paused = false; return Promise.resolve(); }
  showModal() { this.open = true; }
  close() { this.open = false; }
  getBoundingClientRect() { return { left: 0, top: 0, width: this.clientWidth, height: this.clientHeight }; }
  getContext(kind) { return kind === '2d' ? this._ctx2d : null; }
}

const byId = new Map();
const sliderRows = [];
const allClasses = new Map();
const getEl = (id, tag = 'div') => {
  if (!byId.has(id)) byId.set(id, new FakeElement(tag, id));
  return byId.get(id);
};

const bcSteps = new Map();
for (const key of ['chimera', 'macros', 'psycho', 'nonlinear', 'output']) {
  const btn = new FakeElement('button', '');
  btn.classList.add('bc-step');
  btn.dataset.stageKey = key;
  const stateSpan = getEl(`bc-state-${key}`, 'span');
  stateSpan.classList.add('bc-state');
  btn.appendChild(stateSpan);
  bcSteps.set(key, btn);
}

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
    const bcMatch = sel.match(/^\.bc-step\[data-stage-key="([^"]+)"\]$/);
    if (bcMatch) return bcSteps.get(bcMatch[1]) || null;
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
  createTextNode(txt) {
    return { nodeType: 3, textContent: String(txt), parentElement: null };
  },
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
  ranges: null,
};

const makeAnalyzeSlotPayload = (slot, path) => ({
  id: slot,
  path,
  duration_sec: 1.0,
  sample_rate: 44100,
  channels: 2,
  peak_dbfs: -3.0,
  rms_dbfs: -12.0,
  tonal_tracks: 4,
  transient_events: 4,
  was_trimmed: false,
  original_duration_sec: 1.0,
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
});

const fetchLog = [];
let fetchHandler = async (url, init = {}) => {
  fetchLog.push({ url, method: init.method || 'GET', body: init.body || null });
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
      json: async () => baseDefaults,
    };
  }
  if (url.startsWith('/api/original')) {
    return {
      ok: true,
      status: 200,
      headers: { get: () => '0' },
      arrayBuffer: async () => new ArrayBuffer(16),
    };
  }
  if (url === '/api/analyze') {
    const req = JSON.parse(init.body || '{}');
    return {
      ok: true,
      status: 200,
      headers: { get: () => '0' },
      json: async () => makeAnalyzeSlotPayload(req.slot || 'host', req.path || 'demo:corner1_percussive'),
    };
  }
  if (url.startsWith('/api/preview')) {
    return {
      ok: true,
      status: 200,
      headers: {
        get: (h) => {
          const map = {
            'X-Active-Patch-Version': '1',
            'X-Render-Ms': '12',
            'X-Output-Duration-Sec': '1.0',
            'X-Output-Peak-Dbfs': '-3.0',
            'X-Output-Rms-Dbfs': '-12.0',
            'X-Pre-Ceiling-Peak-Dbfs': '-3.0',
            'X-Ceiling-Samples': '0',
            'X-Sculpted-Histogram': Array(48).fill('0.25').join(','),
          };
          return map[h] ?? null;
        },
      },
      json: async () => ({}),
      arrayBuffer: async () => new ArrayBuffer(16),
    };
  }
  return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => ({}), arrayBuffer: async () => new ArrayBuffer(8) };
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
    state, els, sliderRows, setSliderModelValue,
    toggleSolo, toggleMute, mutateParameters,
    updateStageBreadcrumb, updateSlotUi, renderUserPresets,
    drawCanvasBadgesAndHover, drawLayersSpectrumView, startInlineEdit,
    __initPromise: init(),
  };\n})();`
);

(async () => {
  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;

  // 1. toggleSolo, toggleMute, mutateParameters unloaded status hint
  sw.state.host = null;
  sw.toggleSolo('tonal');
  assert(
    sw.els.statusText.textContent.includes('Load & Play Built-in Demo'),
    `unloaded toggleSolo must include Load & Play Built-in Demo hint, got: ${sw.els.statusText.textContent}`
  );
  sw.toggleMute('dust');
  assert(
    sw.els.statusText.textContent.includes('Load & Play Built-in Demo'),
    `unloaded toggleMute must include Load & Play Built-in Demo hint, got: ${sw.els.statusText.textContent}`
  );
  // Reset solo/mute & unlock sliders so mutateParameters modifies state
  sw.state.solo = { tonal: false, transients: false, dust: false };
  sw.state.mute = { tonal: false, transients: false, dust: false };
  if (sw.els.mutateIntensity) sw.els.mutateIntensity.value = '0.25';
  sw.mutateParameters(null);
  assert(
    sw.els.statusText.textContent.includes('Load & Play Built-in Demo'),
    `unloaded mutateParameters must include Load & Play Built-in Demo hint, got: ${sw.els.statusText.textContent}`
  );

  // 2. updateStageBreadcrumb Standby/Queued when !state.host -> Active/Modified via updateSlotUi
  sw.state.host = null;
  for (const r of sw.sliderRows()) {
    sw.setSliderModelValue(r, Number(r.dataset.default || 0), false);
    r.classList.remove('is-modified');
  }
  const tiltRow = sw.sliderRows().find((r) => r.dataset.param === 'tone_body_tilt');
  sw.setSliderModelValue(tiltRow, 0.5, false);
  tiltRow.classList.add('is-modified');
  sw.updateStageBreadcrumb();
  assert.strictEqual(fakeDocument.getElementById('bc-state-macros').textContent, 'Queued');
  assert.strictEqual(fakeDocument.getElementById('bc-state-psycho').textContent, 'Standby');

  sw.updateSlotUi('host', makeAnalyzeSlotPayload('host', 'demo:corner1'));
  assert.strictEqual(fakeDocument.getElementById('bc-state-macros').textContent, 'Modified');
  assert.strictEqual(fakeDocument.getElementById('bc-state-psycho').textContent, 'Active');

  // 3. renderUserPresets click handler when unloaded (Single + Chimera)
  sw.els.autoPreview.checked = true;
  sw.state.userPresets = [
    {
      name: 'UserSinglePreset',
      patch: { mode: 'single', params: clone(baseDefaults) },
    },
    {
      name: 'UserChimeraPreset',
      patch: {
        mode: 'chimera',
        params: clone(baseDefaults),
        chimera: { alignment: 'loop', body_from_donor: 0.5, drift_from_donor: 0, transients_from_donor: 0, dust_from_donor: 0 },
      },
    },
  ];
  sw.renderUserPresets();
  const presetBtns = sw.els.userPresetButtons.children
    .map((wrap) => wrap.querySelector('.preset-btn'))
    .filter(Boolean);
  assert.strictEqual(presetBtns.length, 2);

  // Single user preset while unloaded
  sw.state.host = null;
  sw.state.donor = null;
  sw.state.wetAudioBuffer = null;
  fetchLog.length = 0;
  await presetBtns[0].click();
  await new Promise((r) => setTimeout(r, 20));
  assert(
    fetchLog.some((f) => f.url.startsWith('/api/original?demo=corner1_percussive')),
    `Single user preset click must trigger startInstantDemoStream, got: ${JSON.stringify(fetchLog)}`
  );
  assert(
    fetchLog.some((f) => f.url === '/api/analyze' && JSON.parse(f.body).slot === 'host'),
    `Single user preset click must analyze demo host, got: ${JSON.stringify(fetchLog)}`
  );
  assert(
    fetchLog.some((f) => f.url === '/api/preview'),
    `Single user preset click must trigger renderPreview, got: ${JSON.stringify(fetchLog)}`
  );

  // Chimera user preset while unloaded
  sw.state.host = null;
  sw.state.donor = null;
  sw.state.wetAudioBuffer = null;
  fetchLog.length = 0;
  await presetBtns[1].click();
  await new Promise((r) => setTimeout(r, 20));
  assert(
    fetchLog.some((f) => f.url.startsWith('/api/original?demo=corner1_percussive')),
    'Chimera user preset click must trigger startInstantDemoStream'
  );
  assert(
    fetchLog.some((f) => f.url === '/api/analyze' && JSON.parse(f.body).slot === 'host'),
    'Chimera user preset click must analyze demo host'
  );
  assert(
    fetchLog.some((f) => f.url === '/api/analyze' && JSON.parse(f.body).slot === 'donor'),
    'Chimera user preset click must analyze demo donor'
  );
  assert(
    fetchLog.some((f) => f.url === '/api/preview'),
    'Chimera user preset click must trigger renderPreview'
  );

  // 4. drawCanvasBadgesAndHover STALE badge with FakeCtx (no measureText / no roundRect)
  const ctx = sw.els.canvas.getContext('2d');
  assert.strictEqual(typeof ctx.measureText, 'undefined');
  assert.strictEqual(typeof ctx.roundRect, 'undefined');

  sw.state.gainStripStale = true;
  sw.state.sculptedHistogram = [];
  sw.state.sculptedLayerHistograms = null;
  sw.state.waveformEnvelope = [];
  sw.els.canvas._ctxLog.texts.length = 0;
  sw.drawCanvasBadgesAndHover(ctx, 44, 10, 700, 160, 800, 48);
  assert(
    !sw.els.canvas._ctxLog.texts.some((t) => t.text.includes('STALE — click Render Preview')),
    'STALE badge must NOT draw without a prior render'
  );

  sw.state.gainStripStale = false;
  sw.state.sculptedHistogram = [0.5, 0.4];
  sw.els.canvas._ctxLog.texts.length = 0;
  sw.drawCanvasBadgesAndHover(ctx, 44, 10, 700, 160, 800, 48);
  assert(
    !sw.els.canvas._ctxLog.texts.some((t) => t.text.includes('STALE — click Render Preview')),
    'STALE badge must NOT draw when clean'
  );

  sw.state.gainStripStale = true;
  sw.els.canvas._ctxLog.texts.length = 0;
  sw.drawCanvasBadgesAndHover(ctx, 44, 10, 700, 160, 800, 48);
  assert(
    sw.els.canvas._ctxLog.texts.some((t) => t.text === 'STALE — click Render Preview'),
    `STALE badge must draw when gainStripStale + prior render exist, got: ${JSON.stringify(sw.els.canvas._ctxLog.texts)}`
  );

  // 5. drawLayersSpectrumView Input-referenced dynamic dB ticks when Sculpted peak > Input peak in shared mode
  sw.state.gainStripStale = false;
  sw.state.scaleMode = 'shared';
  sw.state.hostLayerHistograms = {
    tonal: Array(48).fill(0.25),
    transients: Array(48).fill(0.1),
    dust: Array(48).fill(0.1),
  };
  sw.state.sculptedLayerHistograms = {
    tonal: Array(48).fill(1.0),
    transients: Array(48).fill(0.2),
    dust: Array(48).fill(0.1),
  };
  sw.els.canvas._ctxLog.texts.length = 0;
  sw.drawLayersSpectrumView(ctx, 44, 10, 700, 160, 800, 205);
  const layerTexts = sw.els.canvas._ctxLog.texts.map((t) => t.text);
  assert(
    layerTexts.some((t) => /^\+\d+\.\d+dB$/.test(t)),
    `drawLayersSpectrumView must shift Y-axis ticks above 0.0dB when Sculpted > Input peak, got: ${JSON.stringify(layerTexts)}`
  );
  assert(
    layerTexts.includes('0 dB (Input peak)'),
    `drawLayersSpectrumView must draw '0 dB (Input peak)' reference label, got: ${JSON.stringify(layerTexts)}`
  );

  // 6. startInlineEdit live input refreshes unitEl.textContent for bipolar descriptors
  for (const [param, typedVal, expectedUnit] of [
    ['warmth_asymmetry', '-0.5', 'Dusty Lo-Fi'],
    ['tone_body_tilt', '-0.5', 'Dark'],
    ['clash_unified', '0.5', 'Clash'],
  ]) {
    const row = sw.sliderRows().find((r) => r.dataset.param === param);
    assert(row, `missing slider row for ${param}`);
    const input = row.querySelector('input[type="range"]');
    const readout = row.querySelector('.s-val');
    sw.startInlineEdit(row, input, readout);
    const editor = row.querySelector('.s-val-input');
    const unitEl = row.querySelector('.s-val-unit');
    assert(editor && unitEl, `expected inline editor and unit element for ${param}`);
    editor.value = typedVal;
    editor.dispatchEvent({ type: 'input' });
    assert.strictEqual(
      unitEl.textContent,
      expectedUnit,
      `${param} inline input '${typedVal}' should live-update unitEl to '${expectedUnit}', got '${unitEl.textContent}'`
    );
    editor.dispatchEvent({ type: 'keydown', key: 'Escape', preventDefault() {}, stopPropagation() {} });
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
                "Web UI Round 16 Node harness failed:\nstdout: {}\nstderr: {}",
                String::from_utf8_lossy(&eval_out.stdout),
                String::from_utf8_lossy(&eval_out.stderr)
            );
        }
    }
}

#[cfg(feature = "workbench")]
mod workbench_round16_tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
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
    fn http_post_export_and_stems_chimera_recipe_null_falls_back_to_preset() {
        let tmp = TempDirGuard::new("sacredwaves_r16_export_preset_fallback");
        let addr = start_server(&tmp.0);

        let (ha, _) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.2}"#,
        );
        assert!(ha.starts_with("HTTP/1.1 200 OK"));
        let (hb, _) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner2","slot":"donor","max_seconds":0.2}"#,
        );
        assert!(hb.starts_with("HTTP/1.1 200 OK"));

        // 1. POST /api/export in Chimera mode with "recipe": null, "preset": "09_dusty_lofi_cassette"
        let (he, be) = post_json(
            addr,
            "/api/export",
            r#"{"mode":"chimera","host_id":"host","donor_id":"donor","recipe":null,"preset":"09_dusty_lofi_cassette","filename":""}"#,
        );
        assert!(
            he.starts_with("HTTP/1.1 200 OK"),
            "POST /api/export failed: {he}\n{}",
            String::from_utf8_lossy(&be)
        );
        let exp_json = MiniJson::parse(std::str::from_utf8(&be).unwrap()).unwrap();
        let wav_name = exp_json
            .get("filename")
            .and_then(JsonVal::as_str)
            .expect("filename in /api/export response");
        assert!(
            wav_name.contains("09_dusty_lofi_cassette"),
            "expected exported WAV filename to include '09_dusty_lofi_cassette', got: {wav_name}"
        );

        let sidecar_path = exp_json
            .get("sidecar_json_path")
            .and_then(JsonVal::as_str)
            .expect("sidecar_json_path in /api/export response");
        let sidecar_raw = fs::read_to_string(sidecar_path).unwrap();
        let sidecar = MiniJson::parse(&sidecar_raw).unwrap();
        assert_eq!(
            sidecar.get("preset").and_then(JsonVal::as_str),
            Some("09_dusty_lofi_cassette"),
            "expected sidecar JSON preset to fall back to '09_dusty_lofi_cassette', got: {sidecar_raw}"
        );

        // 2. POST /api/export-stems with "recipe": null, "preset": "09_dusty_lofi_cassette"
        let (hs, bs) = post_json(
            addr,
            "/api/export-stems",
            r#"{"mode":"chimera","host_id":"host","donor_id":"donor","recipe":null,"preset":"09_dusty_lofi_cassette","base_name":""}"#,
        );
        assert!(
            hs.starts_with("HTTP/1.1 200 OK"),
            "POST /api/export-stems failed: {hs}\n{}",
            String::from_utf8_lossy(&bs)
        );
        let stems_json = MiniJson::parse(std::str::from_utf8(&bs).unwrap()).unwrap();
        let stems = stems_json
            .get("stems")
            .and_then(JsonVal::as_arr)
            .expect("stems array in /api/export-stems response");
        assert_eq!(stems.len(), 3);
        for stem in stems {
            let s_name = stem
                .get("filename")
                .and_then(JsonVal::as_str)
                .expect("filename in stem entry");
            assert!(
                s_name.contains("09_dusty_lofi_cassette"),
                "expected stem filename to include '09_dusty_lofi_cassette', got: {s_name}"
            );
        }
    }
}

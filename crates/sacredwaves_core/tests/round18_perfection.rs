//! Black-box Round 18 acceptance and regression tests covering throttle-free stem export, full-window drop routing, musician CLI flags, HTTP mode validation, ARIA semantics, and shared-ancestor lineage disambiguation.

#![warn(missing_docs)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[test]
fn web_ui_round18_static_contracts() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");
    let app_js = include_str!("../web/app.js");

    // P01: Single-file ZIP button appears before Save 3 Stems to Disk button, and no staggered multi-download loop remains.
    let zip_pos = index_html
        .find(r#"id="export-stems-zip-btn""#)
        .expect("#export-stems-zip-btn in index.html");
    let disk_pos = index_html
        .find(r#"id="export-stems-btn""#)
        .expect("#export-stems-btn in index.html");
    assert!(
        zip_pos < disk_pos,
        "#export-stems-zip-btn must precede #export-stems-btn in index.html"
    );
    assert!(
        index_html.contains("Download 3 Stems (.zip)"),
        "expected 'Download 3 Stems (.zip)' label on #export-stems-zip-btn"
    );
    assert!(
        index_html.contains("Save 3 Stems to Disk"),
        "expected 'Save 3 Stems to Disk' label on #export-stems-btn"
    );
    assert!(
        !app_js.contains("setTimeout(() => triggerBrowserDownload("),
        "exportThreeStems() must not schedule staggered multi-download setTimeout calls"
    );
    assert!(
        app_js.contains(r#"addEventListener("click", () => exportThreeStems())"#)
            && app_js.contains(r#"addEventListener("click", () => exportThreeStemsZip())"#)
            && app_js.matches("bypassGuard !== true").count() == 4,
        "exportThreeStems/exportThreeStemsZip arrow wrappers and strict bypassGuard !== true x 4 must be preserved"
    );

    // P16: #lock-all-btn must NOT carry aria-pressed; .btn.is-all-locked must be styled; #clip-warn-dialog must carry aria-describedby="clip-warn-msg".
    let lock_btn_start = index_html
        .find(r#"id="lock-all-btn""#)
        .expect("#lock-all-btn in index.html");
    let lock_btn_line_start = index_html[..lock_btn_start]
        .rfind('<')
        .expect("start tag of #lock-all-btn");
    let lock_btn_line_end = index_html[lock_btn_start..]
        .find('>')
        .expect("end of #lock-all-btn tag")
        + lock_btn_start;
    let lock_btn_tag = &index_html[lock_btn_line_start..=lock_btn_line_end];
    assert!(
        !lock_btn_tag.contains("aria-pressed"),
        "#lock-all-btn must not have aria-pressed in index.html: {lock_btn_tag}"
    );
    assert!(
        style_css.contains(".btn.is-all-locked"),
        "style.css must define .btn.is-all-locked visual highlight"
    );

    let clip_dlg_start = index_html
        .find(r#"id="clip-warn-dialog""#)
        .expect("#clip-warn-dialog in index.html");
    let clip_dlg_end = index_html[clip_dlg_start..]
        .find('>')
        .expect("end of #clip-warn-dialog tag")
        + clip_dlg_start;
    let clip_dlg_tag = &index_html[clip_dlg_start..=clip_dlg_end];
    assert!(
        clip_dlg_tag.contains(r#"aria-labelledby="clip-warn-title""#)
            && clip_dlg_tag.contains(r#"aria-describedby="clip-warn-msg""#),
        "#clip-warn-dialog must include both aria-labelledby=\"clip-warn-title\" and aria-describedby=\"clip-warn-msg\": {clip_dlg_tag}"
    );
}

#[test]
fn web_ui_round18_behavioral_harness() {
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
    save() {},
    restore() {},
    scale() {},
    clearRect() {},
    fillRect() {},
    beginPath() {},
    moveTo() {},
    lineTo() {},
    stroke() {},
    setLineDash() {},
    fillText() {},
    createLinearGradient() { return { addColorStop() {} }; },
    strokeStyle: '',
    fillStyle: '',
    font: '',
    textAlign: '',
    lineWidth: 1,
  };
}

const anchorClickLog = [];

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
    this._ctx2d = makeCanvasCtx();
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
    if (this.tagName === 'A') {
      anchorClickLog.push({ href: this.href, download: this.download });
    }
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
      if (sel === '.lock-pin') return el.classList.contains('lock-pin');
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
  load() {}
  showModal() { this.open = true; }
  close() { this.open = false; }
  getBoundingClientRect() { return { left: 0, top: 0, width: this.clientWidth, height: this.clientHeight }; }
  getContext(kind) { return kind === '2d' ? this._ctx2d : null; }
}

const byId = new Map();
const sliderRows = [];
const lockPins = [];
const allClasses = new Map();
const getEl = (id, tag = 'div') => {
  if (!byId.has(id)) byId.set(id, new FakeElement(tag, id));
  return byId.get(id);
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
  createTextNode(txt) {
    return { nodeType: 3, textContent: String(txt), parentElement: null };
  },
  addEventListener() {},
};

// Pre-seed #lock-all-btn without aria-pressed matching index.html.
getEl('lock-all-btn', 'button').textContent = 'Lock All';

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

  const lockMatch = inner.match(/<button[^>]*class="lock-pin"[^>]*data-lock-param="([^"]+)"[^>]*aria-pressed="([^"]+)"[^>]*>/);
  if (lockMatch) {
    const pin = new FakeElement('button', '');
    pin.classList.add('lock-pin');
    pin.dataset.lockParam = lockMatch[1];
    pin.setAttribute('aria-pressed', lockMatch[2]);
    pin.textContent = lockMatch[2] === 'true' ? 'Locked' : 'Lock';
    row.appendChild(pin);
    lockPins.push(pin);
  }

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
allClasses.set('.lock-pin', lockPins);
allClasses.set('.solo-btn', []);
allClasses.set('.mute-btn', []);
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
  chimera_recipes: [],
  ranges: null,
};

const makeSlotPayload = (slot, path) => ({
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

const fetchCalls = [];
const fetchHandler = async (url, init = {}) => {
  fetchCalls.push({ url, method: init.method || 'GET', body: init.body || null });
  if (url === '/api/presets') return { ok: true, status: 200, json: async () => defaultPresetsPayload };
  if (url === '/api/fixtures') return { ok: true, status: 200, json: async () => ({ fixtures: [] }) };
  if (url === '/api/slots') return { ok: true, status: 200, json: async () => ({ slots: [] }) };
  if (url.startsWith('/api/patch')) {
    return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => baseDefaults };
  }
  if (url.startsWith('/api/upload')) {
    const slotMatch = url.match(/slot=([^&]+)/);
    const nameMatch = url.match(/name=([^&]+)/);
    const slot = slotMatch ? decodeURIComponent(slotMatch[1]) : 'host';
    const name = nameMatch ? decodeURIComponent(nameMatch[1]) : 'upload.wav';
    return {
      ok: true,
      status: 200,
      headers: { get: () => '0' },
      json: async () => makeSlotPayload(slot, name),
    };
  }
  if (url === '/api/export-stems') {
    return {
      ok: true,
      status: 200,
      headers: { get: () => '0' },
      json: async () => ({
        stems: [
          { layer: 'body', filename: 'clip_body.wav', download_url: '/exports/clip_body.wav', exported_path: '/tmp/exports/clip_body.wav', bytes: 2048, peak_dbfs: -3.2 },
          { layer: 'hits', filename: 'clip_hits.wav', download_url: '/exports/clip_hits.wav', exported_path: '/tmp/exports/clip_hits.wav', bytes: 1024, peak_dbfs: -4.1 },
          { layer: 'dust', filename: 'clip_dust.wav', download_url: '/exports/clip_dust.wav', exported_path: '/tmp/exports/clip_dust.wav', bytes: 1536, peak_dbfs: -12.0 },
        ],
      }),
    };
  }
  if (url === '/api/export-stems-zip') {
    return {
      ok: true,
      status: 200,
      headers: { get: () => '0' },
      json: async () => ({
        filename: 'clip_stems_24bit.zip',
        download_url: '/exports/clip_stems_24bit.zip',
        exported_path: '/tmp/exports/clip_stems_24bit.zip',
        bytes: 4096,
      }),
    };
  }
  return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => ({}), arrayBuffer: async () => new ArrayBuffer(8) };
};

const windowListeners = {};
const fakeWindow = {
  devicePixelRatio: 1,
  addEventListener(ev, fn) {
    if (!windowListeners[ev]) windowListeners[ev] = [];
    windowListeners[ev].push(fn);
  },
  async dispatchEvent(ev) {
    for (const fn of (windowListeners[ev.type] || [])) {
      await fn(ev);
    }
  },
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
  Uint8Array,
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
    state, els, sliderRows,
    setMode, setSliderModelValue, syncLockPinsUi,
    exportThreeStems, exportThreeStemsZip,
    buildCliCommand, updateSlotUi, updateActionButtonsState,
    __initPromise: init(),
  };\n})();`
);

function makeFakeFile(name, textBody = '') {
  return {
    name,
    size: Math.max(64, textBody.length),
    async arrayBuffer() { return new Uint8Array(64).buffer; },
    async text() { return textBody; },
  };
}

(async () => {
  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;

  // --- P01: exportThreeStems() does not fire staggered multi-downloads, renders 3 links, and sets disk status ---
  sw.setMode('single');
  sw.state.host = makeSlotPayload('host', 'demo:corner1');
  sw.els.autoPreview.checked = false;
  anchorClickLog.length = 0;
  fetchCalls.length = 0;

  await sw.exportThreeStems(true, 24);
  assert.strictEqual(
    anchorClickLog.length,
    0,
    `exportThreeStems() must NOT auto-trigger browser downloads, got: ${JSON.stringify(anchorClickLog)}`
  );
  assert(
    fetchCalls.some((c) => c.url === '/api/export-stems' && c.method === 'POST'),
    'exportThreeStems() must POST /api/export-stems'
  );
  const stemLinks = sw.els.exportStatus.children.filter((c) => c.tagName === 'A');
  assert.strictEqual(stemLinks.length, 3, 'exportThreeStems() must render 3 individual stem links');
  assert(stemLinks[0].textContent.startsWith('BODY '), 'first stem link must be BODY');
  assert(stemLinks[1].textContent.startsWith('HITS '), 'second stem link must be HITS');
  assert(stemLinks[2].textContent.startsWith('DUST '), 'third stem link must be DUST');
  assert.strictEqual(
    sw.els.statusText.textContent,
    'Saved 3 stems to disk (links ready below)'
  );

  // Confirm exportThreeStemsZip() performs a single .zip triggerBrowserDownload click.
  anchorClickLog.length = 0;
  await sw.exportThreeStemsZip(true, 24);
  assert.strictEqual(anchorClickLog.length, 1, 'exportThreeStemsZip() must trigger exactly 1 browser download');
  assert(anchorClickLog[0].download.endsWith('.zip'), 'exportThreeStemsZip() download must be .zip');

  // --- P01: Full-window drop-anywhere routing ---
  // 1) Single mode -> uploads directly to host
  sw.setMode('single');
  sw.state.host = null;
  sw.state.donor = null;
  fetchCalls.length = 0;
  await fakeWindow.dispatchEvent({
    type: 'drop',
    preventDefault() {},
    dataTransfer: { files: [makeFakeFile('single_drop.wav')] },
  });
  await new Promise((r) => setTimeout(r, 15));
  assert(
    fetchCalls.some((c) => c.url.startsWith('/api/upload?slot=host')),
    `Single mode window drop must upload to host, got: ${JSON.stringify(fetchCalls)}`
  );
  assert.strictEqual(sw.state.host?.path, 'single_drop.wav');

  // 2) Chimera mode empty -> uploads directly to host
  sw.setMode('chimera');
  sw.state.host = null;
  sw.state.donor = null;
  fetchCalls.length = 0;
  await fakeWindow.dispatchEvent({
    type: 'drop',
    preventDefault() {},
    dataTransfer: { files: [makeFakeFile('chimera_empty_drop.wav')] },
  });
  await new Promise((r) => setTimeout(r, 15));
  assert(
    fetchCalls.some((c) => c.url.startsWith('/api/upload?slot=host')),
    `Chimera empty window drop must upload to host, got: ${JSON.stringify(fetchCalls)}`
  );
  assert.strictEqual(sw.state.host?.path, 'chimera_empty_drop.wav');
  assert.strictEqual(sw.state.donor, null);

  // 3) Chimera mode host-only -> uploads directly to donor
  fetchCalls.length = 0;
  await fakeWindow.dispatchEvent({
    type: 'drop',
    preventDefault() {},
    dataTransfer: { files: [makeFakeFile('chimera_donor_drop.wav')] },
  });
  await new Promise((r) => setTimeout(r, 15));
  assert(
    fetchCalls.some((c) => c.url.startsWith('/api/upload?slot=donor')),
    `Chimera host-only window drop must upload to donor, got: ${JSON.stringify(fetchCalls)}`
  );
  assert.strictEqual(sw.state.host?.path, 'chimera_empty_drop.wav');
  assert.strictEqual(sw.state.donor?.path, 'chimera_donor_drop.wav');

  // 4) Chimera mode both-loaded -> disambiguation status without upload or overwrite
  fetchCalls.length = 0;
  await fakeWindow.dispatchEvent({
    type: 'drop',
    preventDefault() {},
    dataTransfer: { files: [makeFakeFile('third_audio.wav')] },
  });
  await new Promise((r) => setTimeout(r, 15));
  assert(
    !fetchCalls.some((c) => c.url.startsWith('/api/upload')),
    `Chimera both-loaded window drop must NOT upload, got: ${JSON.stringify(fetchCalls)}`
  );
  assert.strictEqual(sw.state.host?.path, 'chimera_empty_drop.wav');
  assert.strictEqual(sw.state.donor?.path, 'chimera_donor_drop.wav');
  assert.strictEqual(
    sw.els.statusText.textContent,
    'Both Host & Donor are loaded — drop directly onto Slot A (Host) or Slot B (Donor) to replace one'
  );

  // 5) JSON patch drop imports patch without audio upload
  fetchCalls.length = 0;
  const patchJson = JSON.stringify({ schema_version: 1, mode: 'single', params: clone(baseDefaults) });
  await fakeWindow.dispatchEvent({
    type: 'drop',
    preventDefault() {},
    dataTransfer: { files: [makeFakeFile('test_patch.json', patchJson)] },
  });
  await new Promise((r) => setTimeout(r, 15));
  assert(!fetchCalls.some((c) => c.url.startsWith('/api/upload')), 'JSON drop must not upload audio');
  assert.strictEqual(sw.state.mode, 'single');

  // --- P02: buildCliCommand() emits --blend-clash and --grit, never --dissonance or --roughness ---
  const clashRow = sw.sliderRows().find((r) => r.dataset.param === 'clash_unified');
  const gritRow = sw.sliderRows().find((r) => r.dataset.param === 'roughness_boost');
  assert(clashRow && gritRow, 'clash_unified and roughness_boost slider rows required');
  sw.setSliderModelValue(clashRow, -0.35, false);
  sw.setSliderModelValue(gritRow, 0.42, false);

  sw.setMode('single');
  sw.state.host = { ...makeSlotPayload('host', 'demo:corner1'), cli_path: 'demo:corner1' };
  const singleCmd = sw.buildCliCommand();
  assert(singleCmd.includes('--blend-clash -0.35'), `expected --blend-clash in single CLI cmd: ${singleCmd}`);
  assert(singleCmd.includes('--grit 0.42'), `expected --grit in single CLI cmd: ${singleCmd}`);
  assert(!singleCmd.includes('--dissonance'), `must not emit --dissonance: ${singleCmd}`);
  assert(!singleCmd.includes('--roughness'), `must not emit --roughness: ${singleCmd}`);

  sw.setMode('chimera');
  sw.state.donor = { ...makeSlotPayload('donor', 'demo:corner2'), cli_path: 'demo:corner2' };
  const chimeraCmd = sw.buildCliCommand();
  assert(chimeraCmd.includes('--blend-clash -0.35'), `expected --blend-clash in chimera CLI cmd: ${chimeraCmd}`);
  assert(chimeraCmd.includes('--grit 0.42'), `expected --grit in chimera CLI cmd: ${chimeraCmd}`);
  assert(!chimeraCmd.includes('--dissonance'), `must not emit --dissonance in chimera: ${chimeraCmd}`);
  assert(!chimeraCmd.includes('--roughness'), `must not emit --roughness in chimera: ${chimeraCmd}`);

  // --- P16: #lock-all-btn has NO aria-pressed and toggles .is-all-locked + Lock All / Unlock All ---
  const lockAllBtn = sw.els.lockAllBtn;
  assert(lockPins.length > 0, 'expected parsed .lock-pin buttons from index.html');
  sw.syncLockPinsUi();
  assert.strictEqual(lockAllBtn.hasAttribute('aria-pressed'), false, '#lock-all-btn must not have aria-pressed initially');
  assert.strictEqual(lockAllBtn.textContent, 'Lock All');
  assert.strictEqual(lockAllBtn.classList.contains('is-all-locked'), false);

  await lockAllBtn.click();
  assert.strictEqual(lockAllBtn.hasAttribute('aria-pressed'), false, '#lock-all-btn must not gain aria-pressed after Lock All click');
  assert.strictEqual(lockAllBtn.textContent, 'Unlock All');
  assert.strictEqual(lockAllBtn.classList.contains('is-all-locked'), true, '.is-all-locked must be true when all sliders locked');

  await lockAllBtn.click();
  assert.strictEqual(lockAllBtn.hasAttribute('aria-pressed'), false, '#lock-all-btn must not gain aria-pressed after Unlock All click');
  assert.strictEqual(lockAllBtn.textContent, 'Lock All');
  assert.strictEqual(lockAllBtn.classList.contains('is-all-locked'), false, '.is-all-locked must be false when unlocked');

  // --- P28: Full lineage & bounced_from .title tooltips on #host-lineage, #donor-lineage, #sticky-bounce-badge ---
  sw.setMode('chimera');
  const hostLineage = '(02_inhar… x …LoFi Body (#2)) -> ChimeraMerge (#3)';
  const hostFrom = 'host (02_inharmonic_glass_bell) x donor (02_inharmonic_glass_bell -> LoFi Body (#2))';
  const donorLineage = '02_inharmonic_glass_bell -> LoFi Body (#2)';
  const donorFrom = 'donor (02_inharmonic_glass_bell.wav)';

  sw.updateSlotUi('host', {
    ...makeSlotPayload('host', 'chimera.wav'),
    lineage: hostLineage,
    bounced_from: hostFrom,
  });
  sw.updateSlotUi('donor', {
    ...makeSlotPayload('donor', 'lofi.wav'),
    lineage: donorLineage,
    bounced_from: donorFrom,
  });

  assert.strictEqual(sw.els.hostLineage.textContent, hostLineage);
  assert.strictEqual(sw.els.hostLineage.hidden, false);
  assert(
    sw.els.hostLineage.title.includes(hostLineage) && sw.els.hostLineage.title.includes(hostFrom),
    `#host-lineage.title must contain full lineage & bounced_from, got: ${sw.els.hostLineage.title}`
  );

  assert.strictEqual(sw.els.donorLineage.textContent, donorLineage);
  assert.strictEqual(sw.els.donorLineage.hidden, false);
  assert(
    sw.els.donorLineage.title.includes(donorLineage) && sw.els.donorLineage.title.includes(donorFrom),
    `#donor-lineage.title must contain full lineage & bounced_from, got: ${sw.els.donorLineage.title}`
  );

  assert.strictEqual(sw.els.stickyBounceBadge.hidden, false);
  assert.strictEqual(sw.els.stickyBounceBadge.textContent, `A: ${hostLineage} · B: ${donorLineage}`);
  assert(
    sw.els.stickyBounceBadge.title.includes(hostLineage) &&
      sw.els.stickyBounceBadge.title.includes(hostFrom) &&
      sw.els.stickyBounceBadge.title.includes(donorLineage) &&
      sw.els.stickyBounceBadge.title.includes(donorFrom),
    `#sticky-bounce-badge.title must contain full Host & Donor lineage & bounced_from, got: ${sw.els.stickyBounceBadge.title}`
  );

  // Clearing host slot falls back to Donor-only badge; clearing donor hides badge cleanly
  sw.updateSlotUi('host', null);
  assert.strictEqual(sw.els.hostLineage.hidden, true);
  assert.strictEqual(sw.els.hostLineage.title, '');
  assert.strictEqual(sw.els.stickyBounceBadge.hidden, false);
  assert.strictEqual(sw.els.stickyBounceBadge.textContent, `B: ${donorLineage}`);
  assert(
    sw.els.stickyBounceBadge.title.includes(donorLineage) &&
      sw.els.stickyBounceBadge.title.includes(donorFrom),
    `#sticky-bounce-badge.title must fall back to Donor lineage & bounced_from, got: ${sw.els.stickyBounceBadge.title}`
  );

  sw.updateSlotUi('donor', null);
  assert.strictEqual(sw.els.donorLineage.hidden, true);
  assert.strictEqual(sw.els.donorLineage.title, '');
  assert.strictEqual(sw.els.stickyBounceBadge.hidden, true);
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
        "Web UI Round 18 Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

#[cfg(feature = "workbench")]
mod workbench_round18_tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use sacredwaves_core::workbench_server::serve_workbench_with_hook;

    const MAX_LINEAGE_CHARS: usize = 72;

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

    fn request_raw(addr: SocketAddr, req: &str) -> (String, Vec<u8>) {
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

    fn get_path(addr: SocketAddr, path: &str) -> (String, Vec<u8>) {
        let req = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        request_raw(addr, &req)
    }

    fn post_json(addr: SocketAddr, path: &str, body: &str) -> (String, Vec<u8>) {
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        request_raw(addr, &req)
    }

    fn header_val(hdr: &str, name: &str) -> Option<String> {
        let target = name.to_ascii_lowercase();
        for line in hdr.lines() {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().to_ascii_lowercase() == target {
                    return Some(v.trim().to_string());
                }
            }
        }
        None
    }

    fn has_balanced_parens(s: &str) -> bool {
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
    fn http_mode_validation_rejects_invalid_and_preserves_valid_across_all_endpoints() {
        let tmp = TempDirGuard::new("sacredwaves_r18_http_mode");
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

        let endpoints = [
            "/api/preview",
            "/api/export",
            "/api/export-stems",
            "/api/export_stems",
            "/api/export-stems-zip",
            "/api/export_stems_zip",
            "/api/patch",
        ];

        let invalid_modes = [
            (r#""invalid_mode""#, true),
            (r#""""#, true),
            (r#"" single""#, true),
            ("123", false),
            ("true", false),
            ("{}", false),
        ];

        // Seed known baseline patch version before testing invalid /api/patch calls.
        let (h_seed, _) = post_json(
            addr,
            "/api/patch",
            r#"{"mode":"single","params":{"output_gain_db":-1.25}}"#,
        );
        assert!(h_seed.starts_with("HTTP/1.1 200 OK"));
        let baseline_ver = header_val(&h_seed, "X-Active-Patch-Version").unwrap();

        for ep in endpoints {
            for (bad_mode, is_string) in invalid_modes {
                let body = if ep == "/api/patch" {
                    format!(r#"{{"mode":{bad_mode},"params":{{"output_gain_db":2.5}}}}"#)
                } else {
                    format!(r#"{{"host_id":"host","donor_id":"donor","mode":{bad_mode}}}"#)
                };
                let (hdr, resp) = post_json(addr, ep, &body);
                assert!(
                    hdr.starts_with("HTTP/1.1 400 Bad Request"),
                    "{ep} with mode={bad_mode} must return 400 Bad Request, got:\n{hdr}"
                );
                let parsed = MiniJson::parse(std::str::from_utf8(&resp).unwrap()).unwrap();
                let err_msg = parsed
                    .get("error")
                    .and_then(JsonVal::as_str)
                    .expect("error string in 400 JSON");
                if is_string || ep == "/api/patch" {
                    assert!(
                        err_msg.contains("invalid mode"),
                        "{ep} with mode={bad_mode} error must mention 'invalid mode', got: {err_msg}"
                    );
                } else {
                    assert!(
                        err_msg.contains("invalid mode")
                            || err_msg.contains("JSON field 'mode' must be a string or null"),
                        "{ep} with mode={bad_mode} error must clearly reject invalid mode type, got: {err_msg}"
                    );
                }
            }
        }

        // Verify failed /api/patch calls never mutated active_patch_version or params.
        let (h_get_patch, b_get_patch) = get_path(addr, "/api/patch");
        assert!(h_get_patch.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(
            header_val(&h_get_patch, "X-Active-Patch-Version").as_deref(),
            Some(baseline_ver.as_str())
        );
        let patch_txt = std::str::from_utf8(&b_get_patch).unwrap();
        let patch_json = MiniJson::parse(patch_txt).unwrap();
        let stored_gain = match patch_json.get("output_gain_db") {
            Some(JsonVal::Num(n)) => *n,
            other => {
                panic!("expected output_gain_db in GET /api/patch, got {other:?}: {patch_txt}")
            }
        };
        assert!(
            (stored_gain - (-1.25)).abs() < 1e-12,
            "invalid mode in POST /api/patch must not mutate output_gain_db: got {stored_gain} in {patch_txt}"
        );

        // Valid modes: "single", "chimera", null, and omitted mode (including chimera graft object without mode).
        for ep in endpoints {
            let valid_bodies: Vec<String> = if ep == "/api/patch" {
                vec![
                    r#"{"mode":"single","params":{"output_gain_db":0.0}}"#.to_string(),
                    r#"{"mode":"chimera","params":{"output_gain_db":0.0},"chimera":{"body_from_donor":0.5}}"#.to_string(),
                    r#"{"mode":null,"params":{"output_gain_db":0.0}}"#.to_string(),
                    r#"{"params":{"output_gain_db":0.0}}"#.to_string(),
                ]
            } else {
                vec![
                    r#"{"host_id":"host","mode":"single"}"#.to_string(),
                    r#"{"host_id":"host","donor_id":"donor","mode":"chimera","chimera":{"body_from_donor":0.5}}"#.to_string(),
                    r#"{"host_id":"host","mode":null}"#.to_string(),
                    r#"{"host_id":"host","donor_id":"donor","chimera":{"body_from_donor":0.5}}"#.to_string(),
                ]
            };

            for body in &valid_bodies {
                let (hdr, resp) = post_json(addr, ep, body);
                assert!(
                    hdr.starts_with("HTTP/1.1 200 OK"),
                    "{ep} with valid body {body} must return 200 OK, got:\n{hdr}\n{}",
                    String::from_utf8_lossy(&resp)
                );
            }
        }

        // Also check GET /api/export-stems-zip and GET /api/export_stems_zip aliases return 200 OK.
        for zip_get in [
            "/api/export-stems-zip?slot=host&bit_depth=24",
            "/api/export_stems_zip?slot=host&bit_depth=24",
        ] {
            let (hdr, _) = get_path(addr, zip_get);
            assert!(
                hdr.starts_with("HTTP/1.1 200 OK"),
                "{zip_get} must return 200 OK, got:\n{hdr}"
            );
        }
    }

    #[test]
    fn http_post_bounce_disambiguates_shared_ancestor_parent_branches() {
        let tmp = TempDirGuard::new("sacredwaves_r18_http_shared_lineage");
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

        // Case 1: Host = "02_inharmonic_glass_bell", Donor = "02_inharmonic_glass_bell -> LoFi Body (#2)"
        let (h_host, _) = post_json(
            addr,
            "/api/bounce",
            r#"{"mode":"single","target_slot":"host","host_id":"host","label":"02_inharmonic_glass_bell"}"#,
        );
        assert!(h_host.starts_with("HTTP/1.1 200 OK"));

        let (h_d1, _) = post_json(
            addr,
            "/api/bounce",
            r#"{"mode":"single","target_slot":"donor","host_id":"donor","label":"02_inharmonic_glass_bell"}"#,
        );
        assert!(h_d1.starts_with("HTTP/1.1 200 OK"));
        let (h_d2, b_d2) = post_json(
            addr,
            "/api/bounce",
            r#"{"mode":"single","target_slot":"donor","host_id":"donor","label":"LoFi Body"}"#,
        );
        assert!(h_d2.starts_with("HTTP/1.1 200 OK"));
        let donor_lin = MiniJson::parse(std::str::from_utf8(&b_d2).unwrap())
            .unwrap()
            .get("lineage")
            .and_then(JsonVal::as_str)
            .unwrap()
            .to_string();
        assert_eq!(donor_lin, "02_inharmonic_glass_bell -> LoFi Body (#2)");

        let (h_merge1, b_merge1) = post_json(
            addr,
            "/api/bounce",
            r#"{"mode":"chimera","target_slot":"host","host_id":"host","donor_id":"donor","label":"ChimeraGlassLoFiMerge"}"#,
        );
        assert!(h_merge1.starts_with("HTTP/1.1 200 OK"));
        let lin_merge1 = MiniJson::parse(std::str::from_utf8(&b_merge1).unwrap())
            .unwrap()
            .get("lineage")
            .and_then(JsonVal::as_str)
            .unwrap()
            .to_string();
        assert!(
            lin_merge1.chars().count() <= MAX_LINEAGE_CHARS,
            "shared-ancestor lineage exceeded {MAX_LINEAGE_CHARS}: {lin_merge1}"
        );
        assert!(
            has_balanced_parens(&lin_merge1),
            "unbalanced parens in shared-ancestor lineage: {lin_merge1}"
        );
        assert!(
            lin_merge1.contains("02_inhar") && lin_merge1.contains("LoFi Body (#2)"),
            "expected tail-preserving disambiguation keeping '02_inhar...' and 'LoFi Body (#2)', got: {lin_merge1}"
        );

        // Case 2: Two multi-hop branches sharing a long root diverge on their latest hops.
        let (h_ra, _) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.15}"#,
        );
        assert!(h_ra.starts_with("HTTP/1.1 200 OK"));
        let (h_rb, _) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner2","slot":"donor","max_seconds":0.15}"#,
        );
        assert!(h_rb.starts_with("HTTP/1.1 200 OK"));

        for (slot, tail_lbl) in [("host", "AlphaTail"), ("donor", "BetaTail")] {
            let root_body = format!(
                r#"{{"mode":"single","target_slot":"{slot}","host_id":"{slot}","label":"SharedRootPresetLongName"}}"#
            );
            let (h1, _) = post_json(addr, "/api/bounce", &root_body);
            assert!(h1.starts_with("HTTP/1.1 200 OK"));

            let tail_body = format!(
                r#"{{"mode":"single","target_slot":"{slot}","host_id":"{slot}","label":"{tail_lbl}"}}"#
            );
            let (h2, _) = post_json(addr, "/api/bounce", &tail_body);
            assert!(h2.starts_with("HTTP/1.1 200 OK"));
        }

        let (h_merge2, b_merge2) = post_json(
            addr,
            "/api/bounce",
            r#"{"mode":"chimera","target_slot":"host","host_id":"host","donor_id":"donor","label":"FinalJoin"}"#,
        );
        assert!(h_merge2.starts_with("HTTP/1.1 200 OK"));
        let lin_merge2 = MiniJson::parse(std::str::from_utf8(&b_merge2).unwrap())
            .unwrap()
            .get("lineage")
            .and_then(JsonVal::as_str)
            .unwrap()
            .to_string();
        assert!(
            lin_merge2.chars().count() <= MAX_LINEAGE_CHARS,
            "dual multi-hop shared-root lineage exceeded {MAX_LINEAGE_CHARS}: {lin_merge2}"
        );
        assert!(
            has_balanced_parens(&lin_merge2),
            "unbalanced parens in dual multi-hop lineage: {lin_merge2}"
        );
        assert!(
            lin_merge2.contains("AlphaTail") && lin_merge2.contains("BetaTail"),
            "expected both diverging tail hops 'AlphaTail' and 'BetaTail', got: {lin_merge2}"
        );
    }
}

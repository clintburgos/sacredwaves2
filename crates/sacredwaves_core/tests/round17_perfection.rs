//! Black-box Round 17 acceptance and regression tests covering README persistent PATH, CSS specificity and wrapping, and Web UI behavioral contracts.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[test]
fn readme_round17_step0_retains_path_export_and_mentions_shell_profile() {
    let readme = include_str!("../../../README.md");
    let mac_marker = "# macOS / Linux:";
    let win_marker = "# Windows PowerShell";
    let mac_start = readme
        .find(mac_marker)
        .expect("Step 0 # macOS / Linux: block in README.md");
    let win_start = readme
        .find(win_marker)
        .expect("Step 0 # Windows PowerShell block in README.md");
    let mac_block = &readme[mac_start..win_start];

    assert!(
        mac_block.contains(r#"export PATH="$HOME/.local/bin:$PATH""#),
        "README.md Step 0 macOS/Linux block must retain export PATH=\"$HOME/.local/bin:$PATH\""
    );
    assert!(
        mac_block.contains("shell profile"),
        "README.md Step 0 macOS/Linux block must mention shell profile:\n{mac_block}"
    );
    assert!(
        !mac_block.contains("for rc in ~/.zshrc ~/.bashrc"),
        "README.md Step 0 macOS/Linux block must not contain legacy for-rc loop:\n{mac_block}"
    );
}

#[test]
fn style_css_round17_export_status_pre_wrap_and_s_val_input_specificity() {
    let css = include_str!("../web/style.css");

    // 1. .export-status preserves line breaks via white-space: pre-wrap;
    let export_start = css
        .find(".export-status {")
        .expect(".export-status rule in style.css");
    let export_end = css[export_start..]
        .find('}')
        .expect("closing brace for .export-status");
    let export_rule = &css[export_start..export_start + export_end];
    assert!(
        export_rule.contains("white-space: pre-wrap;"),
        ".export-status must include white-space: pre-wrap;, got:\n{export_rule}"
    );

    // 2. .s-val-input selector beats input[type="number"], input[type="text"] (0,1,1) specificity
    let base_input_pos = css
        .find("input[type=\"number\"],\ninput[type=\"text\"]")
        .expect("base input[type=number], input[type=text] rule in style.css");
    let compact_sel = r#"input.s-val-input[type="number"], input.s-val-input[type="text"], input.s-val-input, .s-val-input"#;
    let compact_pos = css
        .find(compact_sel)
        .expect("higher-specificity .s-val-input selector in style.css");
    assert!(
        compact_pos > base_input_pos,
        "compact .s-val-input rule should appear after base input rule"
    );
    let compact_end = css[compact_pos..]
        .find('}')
        .expect("closing brace for compact .s-val-input rule");
    let compact_rule = &css[compact_pos..compact_pos + compact_end];
    for prop in ["width: 82px;", "padding: 2px 5px;", "font-size: 11px;"] {
        assert!(
            compact_rule.contains(prop),
            "compact .s-val-input rule missing '{prop}':\n{compact_rule}"
        );
    }
}

#[test]
fn web_ui_round17_behavioral_harness() {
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
  load() {}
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
  ranges: {
    normal: {
      dispersion_stretch: [0.5, 2.0, 0.01],
      warmth_drive: [0.0, 3.0, 0.01],
      body_squeeze: [0.0, 1.0, 0.01],
    },
    extreme: {
      dispersion_stretch: [0.1, 4.0, 0.01],
      warmth_drive: [0.0, 8.0, 0.01],
      body_squeeze: [0.0, 2.0, 0.01],
    },
  },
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

let customFetchHandler = null;
const makePreviewResponse = (status = 200) => ({
  ok: status >= 200 && status < 300,
  status,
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
});

const defaultFetchHandler = async (url, init = {}) => {
  if (customFetchHandler) {
    const out = await customFetchHandler(url, init);
    if (out) return out;
  }
  if (url === '/api/presets') return { ok: true, status: 200, json: async () => defaultPresetsPayload };
  if (url === '/api/fixtures') return { ok: true, status: 200, json: async () => ({ fixtures: [] }) };
  if (url === '/api/slots') return { ok: true, status: 200, json: async () => ({ slots: [] }) };
  if (url.startsWith('/api/patch')) {
    return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => baseDefaults };
  }
  if (url.startsWith('/api/original')) {
    return { ok: true, status: 200, headers: { get: () => '0' }, arrayBuffer: async () => new ArrayBuffer(16) };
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
  if (url.startsWith('/api/preview')) return makePreviewResponse(200);
  return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => ({}), arrayBuffer: async () => new ArrayBuffer(8) };
};

let clipboardImpl = async () => {};
const revokedUrls = [];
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
  navigator: { clipboard: { writeText: (txt) => clipboardImpl(txt) } },
  fetch: (...args) => defaultFetchHandler(...args),
  URL: {
    createObjectURL: () => 'blob:test-preview',
    revokeObjectURL: (u) => revokedUrls.push(u),
  },
  Blob: class { constructor(parts) { this.parts = parts; } },
  AbortController: class {
    constructor() {
      this.aborted = false;
      this.signal = { aborted: false, listeners: [] };
    }
    abort() {
      this.aborted = true;
      this.signal.aborted = true;
      for (const fn of this.signal.listeners) fn();
    }
  },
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
    state, els, sliderRows, INLINE_UNITS, formatValue,
    setMode, setSliderModelValue, updateSliderDisplay,
    setExtremePhysics, applySculptParams,
    buildCliCommand, copyCliCommand, loadBuiltInDemo,
    markGainStripStale, renderPreview, updateSlotUi,
    __initPromise: init(),
  };\n})();`
);

(async () => {
  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;

  // 1. Single-line zsh-safe buildCliCommand() & copyCliCommand() disk-save reminder
  let copiedText = null;
  clipboardImpl = async (txt) => { copiedText = txt; };

  sw.setMode('single');
  sw.state.host = { ...makeAnalyzeSlotPayload('host', 'my host (bounce).wav'), cli_path: null };
  sw.state.donor = null;
  const singleCmd = sw.buildCliCommand();
  assert(!singleCmd.includes('# Export bounced'), 'buildCliCommand must never contain # Export bounced');
  assert(!singleCmd.includes('\n'), `buildCliCommand single mode must be single-line, got:\n${singleCmd}`);
  assert(singleCmd.startsWith('sacredwaves sculpt '), `expected sacredwaves sculpt command, got: ${singleCmd}`);
  assert(singleCmd.includes('my_host_bounce_slotA.wav'), `expected sanitized host hint, got: ${singleCmd}`);

  await sw.copyCliCommand();
  assert.strictEqual(copiedText, singleCmd);
  assert(
    sw.els.statusText.textContent.includes('save/export Host Slot WAV to disk first'),
    `Single clipboard success must show Host reminder in #status-text, got: ${sw.els.statusText.textContent}`
  );
  assert(
    sw.els.cliToolsStatus.textContent.includes('Save/export Host Slot WAV to disk first'),
    `Single clipboard success must show Host reminder in #cli-tools-status, got: ${sw.els.cliToolsStatus.textContent}`
  );

  // Fallback path when clipboard rejects (Single mode)
  clipboardImpl = async () => { throw new Error('clipboard denied'); };
  await sw.copyCliCommand();
  assert(
    sw.els.statusText.textContent.includes('save/export Host Slot WAV to disk first'),
    `Single clipboard fallback must show Host reminder in #status-text, got: ${sw.els.statusText.textContent}`
  );
  assert(
    sw.els.cliToolsStatus.textContent.includes(singleCmd) &&
      sw.els.cliToolsStatus.textContent.includes('Save/export Host Slot WAV to disk first'),
    `Single clipboard fallback must include cmd and Host reminder in #cli-tools-status, got: ${sw.els.cliToolsStatus.textContent}`
  );

  // Chimera mode with missing cli_path on both host and donor
  sw.setMode('chimera');
  sw.state.host = { ...makeAnalyzeSlotPayload('host', 'host_upload.wav'), cli_path: null };
  sw.state.donor = { ...makeAnalyzeSlotPayload('donor', 'donor_upload.wav'), cli_path: null };
  const chimeraCmd = sw.buildCliCommand();
  assert(!chimeraCmd.includes('# Export bounced'), 'chimera buildCliCommand must never contain # Export bounced');
  assert(!chimeraCmd.includes('\n'), `chimera buildCliCommand must be single-line, got:\n${chimeraCmd}`);
  assert(chimeraCmd.startsWith('sacredwaves chimera '), `expected sacredwaves chimera command, got: ${chimeraCmd}`);

  clipboardImpl = async (txt) => { copiedText = txt; };
  await sw.copyCliCommand();
  assert.strictEqual(copiedText, chimeraCmd);
  assert(
    sw.els.statusText.textContent.includes('save/export Host & Donor Slot WAV to disk first') &&
      sw.els.cliToolsStatus.textContent.includes('Save/export Host & Donor Slot WAV to disk first'),
    'Chimera clipboard success must show Host & Donor reminder'
  );

  clipboardImpl = async () => { throw new Error('clipboard denied'); };
  await sw.copyCliCommand();
  assert(
    sw.els.statusText.textContent.includes('save/export Host & Donor Slot WAV to disk first') &&
      sw.els.cliToolsStatus.textContent.includes('Save/export Host & Donor Slot WAV to disk first'),
    'Chimera clipboard fallback must show Host & Donor reminder'
  );

  // No reminder when cli_path is populated
  sw.state.host = { ...makeAnalyzeSlotPayload('host', 'demo:corner1'), cli_path: 'demo:corner1' };
  sw.state.donor = { ...makeAnalyzeSlotPayload('donor', 'demo:corner2'), cli_path: 'demo:corner2' };
  clipboardImpl = async (txt) => { copiedText = txt; };
  await sw.copyCliCommand();
  assert(!sw.els.cliToolsStatus.textContent.includes('Save/export'), 'cli_path present must not emit disk-save reminder');

  // 2. loadBuiltInDemo() state.demoLoading guard keeps renderPreviewBtn disabled across analyzeFixture -> updateSlotUi
  sw.setMode('single');
  sw.state.host = null;
  sw.state.donor = null;
  let releasePreview;
  const previewGate = new Promise((resolve) => { releasePreview = resolve; });
  let sawAnalyzeMidFlight = false;
  customFetchHandler = async (url) => {
    if (url.startsWith('/api/preview')) {
      // At this point analyzeFixture() -> updateSlotUi('host', ...) has already completed!
      assert.strictEqual(sw.state.demoLoading, true, 'state.demoLoading must remain true while loadBuiltInDemo renders');
      assert.strictEqual(
        sw.els.renderPreviewBtn.disabled,
        true,
        'renderPreviewBtn.disabled must stay true after updateSlotUi during loadBuiltInDemo'
      );
      assert(
        sw.els.renderPreviewBtn.classList.contains('is-busy-btn'),
        'renderPreviewBtn must retain is-busy-btn during loadBuiltInDemo'
      );
      sawAnalyzeMidFlight = true;
      await previewGate;
      return makePreviewResponse(200);
    }
    return null;
  };
  const demoPromise = sw.loadBuiltInDemo();
  assert.strictEqual(sw.state.demoLoading, true, 'loadBuiltInDemo must immediately set state.demoLoading = true');
  assert.strictEqual(sw.els.renderPreviewBtn.disabled, true, 'loadBuiltInDemo must disable renderPreviewBtn immediately');
  await new Promise((r) => setTimeout(r, 10));
  assert(sawAnalyzeMidFlight, 'expected loadBuiltInDemo to reach /api/preview');
  releasePreview();
  await demoPromise;
  customFetchHandler = null;
  assert.strictEqual(sw.state.demoLoading, false, 'loadBuiltInDemo must reset state.demoLoading = false');
  assert.strictEqual(sw.els.renderPreviewBtn.disabled, false, 'loadBuiltInDemo must re-enable renderPreviewBtn in finally');
  assert(!sw.els.renderPreviewBtn.classList.contains('is-busy-btn'), 'loadBuiltInDemo must clear is-busy-btn in finally');

  // 3. warmth_asymmetry fine-step precision, 0.0005 boundary sweep, & INLINE_UNITS alignment
  const warmRow = sw.sliderRows().find((r) => r.dataset.param === 'warmth_asymmetry');
  assert(warmRow, 'warmth_asymmetry row missing');
  const warmReadout = warmRow.querySelector('.s-val-text');

  const warmSweep = [
    [-0.005, '-0.005 Dusty Lo-Fi', 'Dusty Lo-Fi', true],
    [-0.004, '-0.004 Dusty Lo-Fi', 'Dusty Lo-Fi', true],
    [-0.002, '-0.002 Dusty Lo-Fi', 'Dusty Lo-Fi', true],
    [-0.0005, '-0.001 Dusty Lo-Fi', 'Dusty Lo-Fi', true],
    [-0.0004, '0.00 Pure Tape', 'Pure Tape', false],
    [0, '0.00 Pure Tape', 'Pure Tape', false],
    [0.0004, '0.00 Pure Tape', 'Pure Tape', false],
    [0.0005, '+0.001 Tube Bite', 'Tube Bite', true],
    [0.002, '+0.002 Tube Bite', 'Tube Bite', true],
    [0.004, '+0.004 Tube Bite', 'Tube Bite', true],
    [0.005, '+0.005 Tube Bite', 'Tube Bite', true],
  ];
  for (const [val, expectedText, expectedUnit, expectedModified] of warmSweep) {
    assert.strictEqual(
      sw.INLINE_UNITS.warmth_asymmetry(val),
      expectedUnit,
      `INLINE_UNITS.warmth_asymmetry(${val}) mismatch`
    );
    assert.strictEqual(
      sw.formatValue('warmth_asymmetry', val, 0),
      expectedText,
      `formatValue('warmth_asymmetry', ${val}, 0) mismatch`
    );
    sw.setSliderModelValue(warmRow, val, true);
    sw.updateSliderDisplay(warmRow);
    assert.strictEqual(
      warmReadout.textContent,
      expectedText,
      `updateSliderDisplay warmth_asymmetry(${val}) readout mismatch`
    );
    assert.strictEqual(
      warmRow.classList.contains('is-modified'),
      expectedModified,
      `updateSliderDisplay warmth_asymmetry(${val}) .is-modified mismatch`
    );
    assert(
      !warmReadout.textContent.includes('0.000'),
      `warmth_asymmetry(${val}) must never emit 0.000 artifact: ${warmReadout.textContent}`
    );
  }

  // 4. Extreme Physics off clamping notice vs applySculptParams() and inactive optional rows
  const dispRow = sw.sliderRows().find((r) => r.dataset.param === 'dispersion_stretch');
  const bodySqRow = sw.sliderRows().find((r) => r.dataset.param === 'body_squeeze');
  assert(dispRow && bodySqRow, 'expected dispersion_stretch and body_squeeze rows');

  sw.setExtremePhysics(true);
  sw.setSliderModelValue(dispRow, 3.5, false);
  // Leave body_squeeze inactive with an out-of-standard value to verify inactive optional rows are skipped.
  bodySqRow.dataset.overrideActive = 'false';
  sw.setSliderModelValue(bodySqRow, 1.8, false);

  sw.els.extremeCheck.checked = false;
  sw.els.extremeCheck.dispatchEvent({ type: 'change' });
  const dispLabel = dispRow.querySelector('label').textContent.replace(/\s+/g, ' ').trim();
  const bodySqLabel = bodySqRow.querySelector('label').textContent.replace(/\s+/g, ' ').trim();
  assert.strictEqual(sw.state.extremePhysics, false);
  assert(
    sw.els.statusText.textContent.startsWith('Extreme Physics off — clamped to standard limits: ') &&
      sw.els.statusText.textContent.includes(dispLabel),
    `Expected Extreme Physics off clamping notice mentioning '${dispLabel}', got: ${sw.els.statusText.textContent}`
  );
  assert(
    !sw.els.statusText.textContent.includes(bodySqLabel),
    `Inactive optional row '${bodySqLabel}' must not appear in clamping notice, got: ${sw.els.statusText.textContent}`
  );

  // applySculptParams() loading a non-extreme patch while Extreme Physics was active must NOT emit false-positive clamp notice
  sw.setExtremePhysics(true);
  sw.setSliderModelValue(dispRow, 3.5, false);
  sw.els.statusText.textContent = 'Clean Status';
  sw.applySculptParams(clone(baseDefaults));
  assert.strictEqual(sw.state.extremePhysics, false);
  assert(
    !sw.els.statusText.textContent.includes('Extreme Physics off — clamped'),
    `applySculptParams() must not emit false-positive clamp notice, got: ${sw.els.statusText.textContent}`
  );

  // 5. markGainStripStale() immediately redraws 'STALE — click Render Preview' on #erb-canvas (including cancelPreviewBtn / AbortError / 499)
  sw.state.host = makeAnalyzeSlotPayload('host', 'demo:corner1');
  sw.state.outputTelemetry = {
    durationSec: 1.0,
    peakDbfs: -3.0,
    rmsDbfs: -12.0,
    preCeilingPeakDbfs: -3.0,
    crestDb: 9.0,
    channelPeaks: null,
    channelRms: null,
    ceilingSamples: 0,
    limitedSamples: 0,
    over0dbfsSamples: 0,
  };
  sw.state.sculptedHistogram = Array(48).fill(0.3);
  sw.state.gainStripStale = false;

  sw.els.canvas._ctxLog.texts.length = 0;
  sw.markGainStripStale();
  assert(
    sw.els.canvas._ctxLog.texts.some((t) => t.text === 'STALE — click Render Preview'),
    `markGainStripStale() must immediately draw STALE badge on #erb-canvas, got: ${JSON.stringify(sw.els.canvas._ctxLog.texts)}`
  );

  // Via cancelPreviewBtn
  sw.state.gainStripStale = false;
  sw.els.canvas._ctxLog.texts.length = 0;
  sw.state.previewAbort = new sandbox.AbortController();
  await sw.els.cancelPreviewBtn.click();
  assert.strictEqual(sw.state.gainStripStale, true);
  assert(
    sw.els.canvas._ctxLog.texts.some((t) => t.text === 'STALE — click Render Preview'),
    'cancelPreviewBtn click with prior render telemetry must immediately draw STALE badge'
  );

  // Via AbortError in renderPreview
  sw.state.gainStripStale = false;
  sw.els.canvas._ctxLog.texts.length = 0;
  customFetchHandler = async (url) => {
    if (url.startsWith('/api/preview')) {
      const err = new Error('aborted');
      err.name = 'AbortError';
      throw err;
    }
    return null;
  };
  await sw.renderPreview();
  customFetchHandler = null;
  assert.strictEqual(sw.state.gainStripStale, true);
  assert(
    sw.els.canvas._ctxLog.texts.some((t) => t.text === 'STALE — click Render Preview'),
    'AbortError in renderPreview with prior render telemetry must immediately draw STALE badge'
  );

  // Via HTTP 499 in renderPreview
  sw.state.gainStripStale = false;
  sw.els.canvas._ctxLog.texts.length = 0;
  customFetchHandler = async (url) => (url.startsWith('/api/preview') ? makePreviewResponse(499) : null);
  await sw.renderPreview();
  customFetchHandler = null;
  assert.strictEqual(sw.state.gainStripStale, true);
  assert(
    sw.els.canvas._ctxLog.texts.some((t) => t.text === 'STALE — click Render Preview'),
    'HTTP 499 in renderPreview with prior render telemetry must immediately draw STALE badge'
  );

  // 6. updateSlotUi("donor", ...) in Chimera mode with autoPreview.checked = false after prior render
  sw.setMode('chimera');
  sw.els.autoPreview.checked = false;
  sw.state.abMode = 'wet';
  sw.state.isPlaying = true;
  sw.state.wetAudioBuffer = { duration: 1.0 };
  revokedUrls.length = 0;
  sw.state.previewBlobUrl = 'blob:old-chimera-wet';
  sw.state.outputTelemetry = {
    durationSec: 1.0,
    peakDbfs: -3.0,
    rmsDbfs: -12.0,
    preCeilingPeakDbfs: -3.0,
    crestDb: 9.0,
    channelPeaks: null,
    channelRms: null,
    ceilingSamples: 0,
    limitedSamples: 0,
    over0dbfsSamples: 0,
  };
  sw.state.sculptedHistogram = Array(48).fill(0.3);
  sw.state.gainStripStale = false;
  sw.els.canvas._ctxLog.texts.length = 0;

  const donorUpdateRes = sw.updateSlotUi('donor', makeAnalyzeSlotPayload('donor', 'demo:corner2_polyphonic'));
  assert.strictEqual(donorUpdateRes.stoppedStaleWet, true, 'updateSlotUi("donor", data) must return stoppedStaleWet: true');
  assert.strictEqual(sw.state.isPlaying, false, 'updateSlotUi("donor", data) must stop active wet playback');
  assert.strictEqual(sw.state.wetAudioBuffer, null, 'updateSlotUi("donor", data) must null state.wetAudioBuffer');
  assert.strictEqual(sw.state.previewBlobUrl, null, 'updateSlotUi("donor", data) must null state.previewBlobUrl');
  assert(revokedUrls.includes('blob:old-chimera-wet'), 'updateSlotUi("donor", data) must revoke old blob URL');
  assert.strictEqual(sw.state.gainStripStale, true, 'updateSlotUi("donor", data) must set state.gainStripStale = true');
  assert(
    sw.els.canvas._ctxLog.texts.some((t) => t.text === 'STALE — click Render Preview'),
    'updateSlotUi("donor", data) must immediately draw STALE badge on #erb-canvas'
  );

  // Also verify updateSlotUi("donor", null) stops stale wet playback and returns { stoppedStaleWet: true }
  sw.state.abMode = 'wet';
  sw.state.isPlaying = true;
  sw.state.wetAudioBuffer = { duration: 1.0 };
  sw.state.previewBlobUrl = 'blob:old-chimera-wet-2';
  sw.state.gainStripStale = false;
  sw.els.canvas._ctxLog.texts.length = 0;

  const donorNullRes = sw.updateSlotUi('donor', null);
  assert.strictEqual(donorNullRes.stoppedStaleWet, true, 'updateSlotUi("donor", null) must return stoppedStaleWet: true when wet playback stopped');
  assert.strictEqual(sw.state.isPlaying, false, 'updateSlotUi("donor", null) must stop active wet playback');
  assert.strictEqual(sw.state.wetAudioBuffer, null, 'updateSlotUi("donor", null) must null state.wetAudioBuffer');
  assert.strictEqual(sw.state.previewBlobUrl, null, 'updateSlotUi("donor", null) must null state.previewBlobUrl');
  assert.strictEqual(sw.state.gainStripStale, true, 'updateSlotUi("donor", null) must mark state.gainStripStale = true');
  assert(
    sw.els.canvas._ctxLog.texts.some((t) => t.text === 'STALE — load Donor (Slot B) to render'),
    'updateSlotUi("donor", null) must draw STALE badge on #erb-canvas'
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
        "Web UI Round 17 Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

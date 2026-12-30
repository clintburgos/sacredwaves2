//! Black-box Round 24 acceptance and regression tests covering `#help-clash_unified` ERB copy, Stage 1 Chimera terminology, Lean elan PATH sourcing, Chimera-first Slot A UX, flat root HTTP patch payloads, and truncated lineage cleanup.

#![warn(missing_docs)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use sacredwaves_core::presets::validate_http_patch_root_keys;

#[test]
fn round24_static_ui_and_readme_contracts() {
    let index_html = include_str!("../web/index.html");
    let app_js = include_str!("../web/app.js");
    let readme = include_str!("../../../README.md");

    // Item 1: #help-clash_unified explains (~¢) while preserving prior regression phrases.
    assert!(
        index_html.contains(
            r#"<p class="s-help" id="help-clash_unified">Smooth (-1) pulls nearby chord tones into warm harmony; Clash (+1) adds bell-like shimmer and metallic chord tension (the ~¢ readout shows how far nearby chord tones can nudge in musical cents — 100¢ = 1 semitone). Strongest at normal or compact Bell Dispersion (&lt;= 1.00x); wide stretch (&gt; 1.50x) spreads overtones apart and softens the shift<span class="cli-hint"> (Dissonance Gravity · CLI: <span class="nowrap">--dissonance</span> / <span class="nowrap">--blend-clash</span> · JSON: psycho.dissonance_gravity)</span>.</p>"#
        ),
        "#help-clash_unified must match Round 34 exact copy"
    );

    // Item 2: Zero case-insensitive occurrences of "Layer Blend" in web/index.html and web/app.js,
    // and presence of all 6 Stage 1 Chimera Graft replacements.
    assert!(
        !index_html.to_ascii_lowercase().contains("layer blend"),
        "web/index.html must not contain 'Layer Blend'"
    );
    assert!(
        !app_js.to_ascii_lowercase().contains("layer blend"),
        "web/app.js must not contain 'Layer Blend'"
    );
    assert!(
        index_html.contains(
            r#"<span class="donor-collapsed-hint" id="donor-collapsed-hint">Drop Donor audio here or click Enable Chimera Graft</span>"#
        ),
        "#donor-collapsed-hint replacement missing"
    );
    assert!(
        index_html.contains(
            r#"<button type="button" id="enable-chimera-slot-btn" class="btn btn-accent btn-compact" hidden>Enable Source Blend (Chimera Graft)</button>"#
        ),
        "#enable-chimera-slot-btn replacement missing"
    );
    assert!(
        index_html.contains(
            r#"<div class="meta-line" id="donor-meta">Optional in Single Sound mode; required for Stage 1 Source Blend (Chimera Graft).</div>"#
        ),
        "#donor-meta replacement missing"
    );
    assert!(
        index_html.contains(
            r#"<button type="button" id="enable-chimera-panel-btn" class="btn btn-accent btn-compact">Enable Source Blend (Chimera Graft)</button>"#
        ),
        "#enable-chimera-panel-btn replacement missing"
    );
    assert!(
        app_js.contains(
            r#""Optional in Single Sound mode; required for Stage 1 Source Blend (Chimera Graft).""#
        ),
        "app.js updateSlotUi donor-meta replacement missing"
    );
    assert!(
        app_js.contains(r#"showError("Load Donor audio in Slot B for Chimera Graft mode");"#),
        "app.js renderPreview missing-donor error replacement missing"
    );
    assert!(
        app_js.contains(r#"showError("Load Donor audio for Chimera mode");"#),
        "app.js exportWav missing-donor message must remain intact"
    );

    // Item 3: README Lean 4 verification snippet sources "$HOME/.elan/env" after elan-init.sh.
    assert!(
        readme.contains("curl https://raw.githubusercontent.com/leanprover/elan/master/elan-init.sh -sSf | sh -s -- -y"),
        "README.md missing elan-init.sh install line"
    );
    assert!(
        readme.contains(r#". "$HOME/.elan/env""#),
        "README.md Lean snippet must source \"$HOME/.elan/env\""
    );
}

#[test]
fn web_ui_round24_chimera_first_slot_a_no_premature_error_harness() {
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
  ranges: null,
};

const makeSlotPayload = (id, path) => ({
  id,
  path,
  cli_path: path,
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
});

function makeHeaders(map = {}) {
  const lower = Object.fromEntries(Object.entries(map).map(([k, v]) => [k.toLowerCase(), String(v)]));
  return { get: (k) => lower[String(k).toLowerCase()] ?? null };
}

async function bootApp() {
  const fetchCalls = [];
  const byId = new Map();
  const sliderRows = [];
  const allClasses = new Map();
  const storage = new Map();
  const getEl = (id, tag = 'div') => {
    if (!byId.has(id)) byId.set(id, new FakeElement(tag, id));
    return byId.get(id);
  };

  getEl('auto-preview', 'input').checked = true;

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
    const inp = getEl(attr(inputAttrs, 'id'), 'input');
    inp.type = 'range';
    inp.min = attr(inputAttrs, 'min');
    inp.max = attr(inputAttrs, 'max');
    inp.step = attr(inputAttrs, 'step');
    inp.value = attr(inputAttrs, 'value');
    row.appendChild(inp);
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
    fetchCalls.push({ url, method: init.method || 'GET', body: init.body || null });
    if (url === '/api/presets') return { ok: true, status: 200, headers: makeHeaders(), json: async () => defaultPresetsPayload };
    if (url === '/api/fixtures') {
      return {
        ok: true,
        status: 200,
        headers: makeHeaders(),
        json: async () => ({
          fixtures: [
            { path: 'demo:corner1_percussive', slug: 'corner1_percussive', label: 'Demo 1 · Percussive', builtin: true, description: 'Corner 1' },
            { path: 'demo:corner2_harmonic', slug: 'corner2_harmonic', label: 'Demo 2 · Harmonic', builtin: true, description: 'Corner 2' },
          ],
          exports: [],
        }),
      };
    }
    if (url === '/api/slots') return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({ slots: [] }) };
    if (url.startsWith('/api/patch')) return { ok: true, status: 200, headers: makeHeaders({ 'X-Active-Patch-Version': '0' }), json: async () => baseDefaults };
    if (url === '/api/analyze') {
      const req = JSON.parse(init.body || '{}');
      return { ok: true, status: 200, headers: makeHeaders(), json: async () => makeSlotPayload(req.slot || 'host', req.path || 'demo:corner1') };
    }
    if (url === '/api/preview') {
      return {
        ok: true,
        status: 200,
        headers: makeHeaders({
          'X-Render-Ms': '12.5',
          'X-Output-Duration-Sec': '1.0',
          'X-Output-Peak-Dbfs': '-2.5',
          'X-Output-Rms-Dbfs': '-12.0',
          'X-Pre-Ceiling-Peak-Dbfs': '-2.5',
          'X-Output-Crest-Db': '9.5',
          'X-Active-Patch-Version': '1',
          'X-Sculpted-Histogram': Array(48).fill('0.2').join(','),
          'X-Sculpted-Ratios': '0.5,0.3,0.2,0.1',
          'X-Sculpted-Profile': '12,4,0.05,0.2,2,0.9',
          'X-Waveform-Envelope': '0.5:0.4:0.2:0.15',
        }),
        arrayBuffer: async () => new ArrayBuffer(32),
      };
    }
    if (url.startsWith('/api/original')) {
      return { ok: true, status: 200, headers: makeHeaders(), arrayBuffer: async () => new ArrayBuffer(32) };
    }
    return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({}), arrayBuffer: async () => new ArrayBuffer(16) };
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
      state, els, setMode, analyzeFixture,
      __initPromise: init(),
    };\n})();`
  );

  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;
  return { sw, fetchCalls };
}

(async () => {
  // 1. Chimera mode first (no host, no donor): click Slot A Demo 1-4 chip.
  const { sw, fetchCalls } = await bootApp();
  sw.setMode('chimera');
  assert.strictEqual(sw.state.mode, 'chimera');
  assert.strictEqual(sw.state.host, null);
  assert.strictEqual(sw.state.donor, null);
  fetchCalls.length = 0;

  const hostChip = sw.els.hostQuickCorners.querySelectorAll('.corner-chip')[0];
  assert(hostChip, 'expected Slot A quick-corner chip');
  await hostChip.click();

  assert(
    fetchCalls.some((c) => c.url === '/api/analyze' && JSON.parse(c.body).slot === 'host'),
    `expected /api/analyze for Slot A, got: ${JSON.stringify(fetchCalls)}`
  );
  assert(
    !fetchCalls.some((c) => c.url.startsWith('/api/original?demo=')),
    `must NOT call startInstantDemoStream (/api/original?demo=...) when Chimera donor is missing: ${JSON.stringify(fetchCalls)}`
  );
  assert(
    !fetchCalls.some((c) => c.url === '/api/preview'),
    `must NOT call /api/preview when Chimera donor is missing: ${JSON.stringify(fetchCalls)}`
  );
  assert.strictEqual(sw.els.errorBanner.hidden, true, '#error-banner must stay hidden');
  assert.strictEqual(
    sw.els.statusText.textContent,
    'Host analyzed — choose Demo 1–4 or drop audio in Slot B (Donor) to render Chimera Graft'
  );

  // 2. Direct analyzeFixture('host', ..., { autoPlay: true }) in chimera mode without donor also suppresses renderPreview & error banner.
  fetchCalls.length = 0;
  await sw.analyzeFixture('host', 'demo:corner1_percussive', null, { autoPlay: true });
  assert(fetchCalls.some((c) => c.url === '/api/analyze'));
  assert(!fetchCalls.some((c) => c.url === '/api/preview'));
  assert.strictEqual(sw.els.errorBanner.hidden, true);
  assert.strictEqual(
    sw.els.statusText.textContent,
    'Host analyzed — choose Demo 1–4 or drop audio in Slot B (Donor) to render Chimera Graft'
  );

  // 3. Loading Slot B (donor) quick-corner chip next triggers renderPreview cleanly with no error banner.
  fetchCalls.length = 0;
  const donorChip = sw.els.donorQuickCorners.querySelectorAll('.corner-chip')[1];
  assert(donorChip, 'expected Slot B quick-corner chip');
  await donorChip.click();
  assert(
    fetchCalls.some((c) => c.url === '/api/analyze' && JSON.parse(c.body).slot === 'donor'),
    'expected /api/analyze for Slot B'
  );
  assert(
    fetchCalls.some((c) => c.url === '/api/preview'),
    'expected /api/preview once both Host and Donor are loaded in Chimera mode'
  );
  assert.strictEqual(sw.els.errorBanner.hidden, true, 'error banner must remain hidden after Donor load');

  // 4. Regression: in Chimera mode with donor ALREADY loaded and !state.host, clicking Slot A chip resets userPausedDuringLoad & starts instant demo + renderPreview.
  const { sw: sw2, fetchCalls: fetchCalls2 } = await bootApp();
  sw2.setMode('chimera');
  await sw2.analyzeFixture('donor', 'demo:corner2_harmonic', null, { skipAutoPreview: true });
  assert(sw2.state.donor && !sw2.state.host);
  sw2.state.userPausedDuringLoad = true;
  fetchCalls2.length = 0;
  const hostChip2 = sw2.els.hostQuickCorners.querySelectorAll('.corner-chip')[0];
  await hostChip2.click();
  assert.strictEqual(sw2.state.userPausedDuringLoad, false);
  assert(fetchCalls2.some((c) => c.url.startsWith('/api/original?demo=')));
  assert(fetchCalls2.some((c) => c.url === '/api/preview'));
  assert.strictEqual(sw2.els.errorBanner.hidden, true);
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
        "Web UI Round 24 Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

#[test]
fn presets_round24_validate_http_patch_root_keys_accepts_flat_and_rejects_misplaced() {
    // Accepts flat root SCULPT_TOP_KEYS + slot/host_id + null optional root fields.
    let valid_flat = r#"{
        "slot": "host",
        "host_id": "host",
        "extreme_physics": false,
        "output_gain_db": -3.25,
        "bypass_ceiling": false,
        "macros": { "pitch_shift_erb": 0.5, "time_stretch": 1.1 },
        "nonlinear": { "warmth_drive": 1.2 },
        "psycho": { "sub_clean_strength": 0.8, "dissonance_gravity": -0.25 },
        "layer_mask": { "tonal": true, "transients": false, "dust": true },
        "params": null
    }"#;
    validate_http_patch_root_keys(valid_flat, &["slot", "host_id"])
        .expect("flat root SCULPT_TOP_KEYS with slot/host_id must pass");

    // Rejects invalid sub-keys inside root macros/nonlinear/psycho.
    for (label, bad_json) in [
        (
            "root macros typo",
            r#"{"slot":"host","macros":{"bogus":1}}"#,
        ),
        (
            "root nonlinear typo",
            r#"{"slot":"host","nonlinear":{"bogus":1}}"#,
        ),
        (
            "root psycho typo",
            r#"{"slot":"host","psycho":{"bogus":1}}"#,
        ),
    ] {
        let err = validate_http_patch_root_keys(bad_json, &["slot", "host_id"])
            .expect_err(&format!("{label} must fail"));
        let msg = err.to_string();
        assert!(
            msg.contains("Unknown JSON key 'bogus'"),
            "{label} unexpected error: {msg}"
        );
    }

    // Rejects misplaced leaf key at root with macros.* hint.
    let misplaced = validate_http_patch_root_keys(r#"{"pitch_shift_erb": 1.0}"#, &["slot"])
        .expect_err("misplaced leaf key at root must fail");
    let misplaced_msg = misplaced.to_string();
    assert!(
        misplaced_msg.contains("macros.pitch_shift_erb"),
        "expected macros.pitch_shift_erb hint, got: {misplaced_msg}"
    );
}

#[cfg(feature = "workbench")]
mod workbench_round24_tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use sacredwaves_core::workbench_server::{bound_lineage, serve_workbench_with_hook};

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

    fn http_request(addr: SocketAddr, method: &str, path: &str, body: &str) -> (String, Vec<u8>) {
        let req = if method == "GET" {
            format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        } else {
            format!(
                "{method} {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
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

    fn has_no_dangling_hash(s: &str) -> bool {
        let bytes = s.as_bytes();
        for (idx, &b) in bytes.iter().enumerate() {
            if b == b'#' && !bytes.get(idx + 1).is_some_and(u8::is_ascii_digit) {
                return false;
            }
        }
        !s.contains("#)") && !s.contains("#…")
    }

    #[test]
    fn http_round24_flat_sculpt_payloads_and_sibling_endpoints() {
        let tmp = TempDirGuard::new("sacredwaves_r24_http_flat_patch");
        let addr = start_server(&tmp.0);

        let (ha, _) = http_request(
            addr,
            "POST",
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.2}"#,
        );
        assert!(ha.starts_with("HTTP/1.1 200 OK"), "analyze failed:\n{ha}");

        // Configure server active patch with preset 07, output_gain_db -3.25, and custom layer_mask.
        let (hp, _) = http_request(
            addr,
            "POST",
            "/api/patch",
            r#"{"preset":"07_psycho_dissonance_sublock","params":{"output_gain_db":-3.25},"layer_mask":{"tonal":true,"transients":false,"dust":true}}"#,
        );
        assert!(
            hp.starts_with("HTTP/1.1 200 OK"),
            "post patch failed:\n{hp}"
        );

        // Fetch GET /api/patch (flat SculptParams + layer_mask).
        let (hg, patch_bytes) = http_request(addr, "GET", "/api/patch", "");
        assert!(hg.starts_with("HTTP/1.1 200 OK"), "get patch failed:\n{hg}");
        let patch_str = std::str::from_utf8(&patch_bytes).unwrap().trim();
        assert!(
            patch_str.starts_with('{'),
            "expected JSON object from GET /api/patch: {patch_str}"
        );

        // Reference wrapped payload telemetry.
        let (hw, wrapped_bytes) = http_request(
            addr,
            "POST",
            "/api/preview?telemetry=json",
            r#"{"slot":"host","preset":"07_psycho_dissonance_sublock","params":{"output_gain_db":-3.25},"layer_mask":{"tonal":true,"transients":false,"dust":true}}"#,
        );
        assert!(
            hw.starts_with("HTTP/1.1 200 OK"),
            "wrapped preview failed:\n{hw}"
        );
        let wrapped = MiniJson::parse(std::str::from_utf8(&wrapped_bytes).unwrap()).unwrap();

        // Inject "slot":"host" and "host_id":"host" into GET /api/patch output and POST to /api/preview?telemetry=json.
        for key in ["slot", "host_id"] {
            let flat_req = format!(r#"{{"{key}":"host",{}"#, &patch_str[1..]);
            let (hf, flat_bytes) =
                http_request(addr, "POST", "/api/preview?telemetry=json", &flat_req);
            assert!(
                hf.starts_with("HTTP/1.1 200 OK"),
                "flat preview ({key}) failed:\n{hf}\nbody: {}",
                String::from_utf8_lossy(&flat_bytes)
            );
            let flat = MiniJson::parse(std::str::from_utf8(&flat_bytes).unwrap()).unwrap();
            assert!(
                (flat
                    .get("output_peak_dbfs")
                    .and_then(JsonVal::as_f64)
                    .unwrap()
                    - wrapped
                        .get("output_peak_dbfs")
                        .and_then(JsonVal::as_f64)
                        .unwrap())
                .abs()
                    < 1e-9,
                "flat ({key}) output_peak_dbfs mismatch"
            );
            assert!(
                (flat
                    .get("output_rms_dbfs")
                    .and_then(JsonVal::as_f64)
                    .unwrap()
                    - wrapped
                        .get("output_rms_dbfs")
                        .and_then(JsonVal::as_f64)
                        .unwrap())
                .abs()
                    < 1e-9,
                "flat ({key}) output_rms_dbfs mismatch"
            );
            assert_eq!(
                flat.get("sculpted_ratios"),
                wrapped.get("sculpted_ratios"),
                "flat ({key}) sculpted_ratios mismatch"
            );
            assert_eq!(
                flat.get("sculpted_histogram"),
                wrapped.get("sculpted_histogram"),
                "flat ({key}) sculpted_histogram mismatch"
            );
        }

        // Flat payload smoke checks across sibling render endpoints.
        let minimal_flat =
            r#"{"slot":"host","output_gain_db":-2.0,"macros":{"tone_body_tilt":0.2}}"#;
        for (endpoint, body) in [
            (
                "/api/export",
                r#"{"slot":"host","output_gain_db":-2.0,"macros":{"tone_body_tilt":0.2},"filename":"flat_export"}"#,
            ),
            (
                "/api/export-stems",
                r#"{"slot":"host","output_gain_db":-2.0,"macros":{"tone_body_tilt":0.2},"base_name":"flat_stems"}"#,
            ),
            (
                "/api/export-stems-zip",
                r#"{"slot":"host","output_gain_db":-2.0,"macros":{"tone_body_tilt":0.2},"base_name":"flat_zip"}"#,
            ),
            ("/api/bounce", minimal_flat),
        ] {
            let (hdr, resp) = http_request(addr, "POST", endpoint, body);
            assert!(
                hdr.starts_with("HTTP/1.1 200 OK"),
                "{endpoint} flat payload failed:\n{hdr}\n{}",
                String::from_utf8_lossy(&resp)
            );
        }

        // Validation rejections: misplaced leaf key & invalid root macros sub-key -> 400 Bad Request.
        let (h_leaf, b_leaf) = http_request(
            addr,
            "POST",
            "/api/preview?telemetry=json",
            r#"{"slot":"host","pitch_shift_erb":1.0}"#,
        );
        assert!(
            h_leaf.starts_with("HTTP/1.1 400 Bad Request"),
            "expected 400 for misplaced root leaf key, got:\n{h_leaf}"
        );
        let leaf_err = MiniJson::parse(std::str::from_utf8(&b_leaf).unwrap())
            .unwrap()
            .get("error")
            .and_then(JsonVal::as_str)
            .unwrap()
            .to_string();
        assert!(
            leaf_err.contains("macros.pitch_shift_erb"),
            "expected macros.pitch_shift_erb hint in 400 response, got: {leaf_err}"
        );

        let (h_bogus, b_bogus) = http_request(
            addr,
            "POST",
            "/api/preview?telemetry=json",
            r#"{"slot":"host","macros":{"bogus":1}}"#,
        );
        assert!(
            h_bogus.starts_with("HTTP/1.1 400 Bad Request"),
            "expected 400 for bogus root macros sub-key, got:\n{h_bogus}"
        );
        let bogus_err = MiniJson::parse(std::str::from_utf8(&b_bogus).unwrap())
            .unwrap()
            .get("error")
            .and_then(JsonVal::as_str)
            .unwrap()
            .to_string();
        assert!(
            bogus_err.contains("Unknown JSON key 'bogus'"),
            "unexpected error for bogus sub-key: {bogus_err}"
        );
    }

    #[test]
    fn lineage_round24_truncation_sweep_and_live_three_pass_chimera_bounce() {
        let samples = [
            "(Dusty Lo-Fi Cassette -> Warm Tape (#2) x Bell -> Inharmonic Glass Bell (#2)) -> Chimera Graft (#3)",
            "(SharedRoot -> Host Alpha (#2) x SharedRoot -> Donor Beta (#2)) -> Chimera Graft (#3)",
            "((A -> B (#2) x C -> D (#2)) -> E (#3) x F -> G (#2)) -> Final Chimera (#4)",
        ];

        for raw in samples {
            for max_chars in 1..=120 {
                let out = bound_lineage(raw, max_chars);
                assert!(
                    out.chars().count() <= max_chars,
                    "bound_lineage({max_chars}) exceeded budget ({} > {max_chars}): {out:?}",
                    out.chars().count()
                );
                assert!(
                    has_balanced_parens(&out),
                    "bound_lineage({max_chars}) unbalanced parens: {out:?}"
                );
                assert!(
                    has_no_dangling_hash(&out),
                    "bound_lineage({max_chars}) produced dangling '#' or '#)'/'#…': {out:?}"
                );
            }
        }

        // Live 3-pass POST /api/bounce Chimera test.
        let tmp = TempDirGuard::new("sacredwaves_r24_chimera_bounce");
        let addr = start_server(&tmp.0);

        let (ha, _) = http_request(
            addr,
            "POST",
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.2}"#,
        );
        assert!(ha.starts_with("HTTP/1.1 200 OK"));
        let (hb, _) = http_request(
            addr,
            "POST",
            "/api/analyze",
            r#"{"path":"demo:corner2","slot":"donor","max_seconds":0.2}"#,
        );
        assert!(hb.starts_with("HTTP/1.1 200 OK"));

        // Pass 1: initial Host bounce and Donor bounce.
        let (h1a, _) = http_request(
            addr,
            "POST",
            "/api/bounce",
            r#"{"mode":"single","target_slot":"host","host_id":"host","label":"Dusty Lo-Fi Cassette"}"#,
        );
        assert!(h1a.starts_with("HTTP/1.1 200 OK"));
        let (h1b, _) = http_request(
            addr,
            "POST",
            "/api/bounce",
            r#"{"mode":"single","target_slot":"donor","host_id":"donor","label":"Bell"}"#,
        );
        assert!(h1b.starts_with("HTTP/1.1 200 OK"));

        // Pass 2: sculpt both branches so each carries (#2).
        let (h2a, b2a) = http_request(
            addr,
            "POST",
            "/api/bounce",
            r#"{"mode":"single","target_slot":"host","host_id":"host","label":"Warm Tape"}"#,
        );
        assert!(h2a.starts_with("HTTP/1.1 200 OK"));
        let lin2a = MiniJson::parse(std::str::from_utf8(&b2a).unwrap())
            .unwrap()
            .get("lineage")
            .and_then(JsonVal::as_str)
            .unwrap()
            .to_string();
        assert_eq!(lin2a, "Dusty Lo-Fi Cassette -> Warm Tape (#2)");

        let (h2b, b2b) = http_request(
            addr,
            "POST",
            "/api/bounce",
            r#"{"mode":"single","target_slot":"donor","host_id":"donor","label":"Inharmonic Glass Bell"}"#,
        );
        assert!(h2b.starts_with("HTTP/1.1 200 OK"));
        let lin2b = MiniJson::parse(std::str::from_utf8(&b2b).unwrap())
            .unwrap()
            .get("lineage")
            .and_then(JsonVal::as_str)
            .unwrap()
            .to_string();
        assert_eq!(lin2b, "Bell -> Inharmonic Glass Bell (#2)");

        // Pass 3: Chimera bounce combining both (#2) branches -> Chimera Graft (#3).
        let (h3, b3) = http_request(
            addr,
            "POST",
            "/api/bounce",
            r#"{"mode":"chimera","target_slot":"host","host_id":"host","donor_id":"donor","label":"Chimera Graft"}"#,
        );
        assert!(h3.starts_with("HTTP/1.1 200 OK"));
        let lin3 = MiniJson::parse(std::str::from_utf8(&b3).unwrap())
            .unwrap()
            .get("lineage")
            .and_then(JsonVal::as_str)
            .unwrap()
            .to_string();

        assert!(
            lin3.chars().count() <= 72,
            "pass 3 Chimera lineage exceeded 72 chars: {lin3}"
        );
        assert!(has_balanced_parens(&lin3), "unbalanced parens: {lin3}");
        assert!(
            has_no_dangling_hash(&lin3),
            "pass 3 Chimera lineage contains dangling '#' or '#)'/'#…': {lin3}"
        );
        assert!(
            lin3.contains("Chimera Graft (#3)"),
            "pass 3 Chimera lineage must retain final hop: {lin3}"
        );
    }
}

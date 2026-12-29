//! Black-box Round 31 acceptance and regression tests covering Chimera state-pill accuracy, Patch JSON stem sidecar links, additive CLI-to-HTTP telemetry JSON parity, and responsive status-pill layout rules.

#![warn(missing_docs)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[test]
fn round31_web_ui_node_stdin_behavioral_tests() {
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
    this.inert = false;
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
  setAttribute(k, v) {
    this.attributes[k] = String(v);
    if (k === 'title') this.title = String(v);
  }
  getAttribute(k) {
    if (k === 'title' && this.title) return this.title;
    return this.attributes[k] ?? null;
  }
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

function makeHeaders(map = {}) {
  const lower = Object.fromEntries(Object.entries(map).map(([k, v]) => [k.toLowerCase(), String(v)]));
  return { get: (k) => lower[String(k).toLowerCase()] ?? null };
}

async function bootApp(getExportStemsPayload) {
  const byId = new Map();
  const sliderRows = [];
  const allClasses = new Map();
  const storage = new Map();
  const getEl = (id, tag = 'div') => {
    if (!byId.has(id)) byId.set(id, new FakeElement(tag, id));
    return byId.get(id);
  };

  getEl('auto-preview', 'input').checked = false;

  const bypassButtons = ['macros', 'nonlinear', 'psycho', 'chimera', 'output'].map((ch) => {
    const btn = new FakeElement('button', '');
    btn.classList.add('chamber-bypass');
    btn.dataset.chamber = ch;
    return btn;
  });

  const bcButtons = ['chimera', 'macros', 'psycho', 'nonlinear', 'output'].map((stageKey) => {
    const btn = new FakeElement('button', '');
    btn.classList.add('bc-step');
    btn.dataset.stageKey = stageKey;
    getEl(`bc-state-${stageKey}`, 'span').classList.add('bc-state');
    return btn;
  });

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
      if (sel.startsWith('.chamber-bypass[data-chamber="')) {
        const ch = sel.match(/data-chamber="([^"]+)"/)?.[1];
        return bypassButtons.find((b) => b.dataset.chamber === ch) || null;
      }
      if (sel.startsWith('.bc-step[data-stage-key="')) {
        const sk = sel.match(/data-stage-key="([^"]+)"/)?.[1];
        return bcButtons.find((b) => b.dataset.stageKey === sk) || null;
      }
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
    if (url === '/api/presets') return { ok: true, status: 200, headers: makeHeaders(), json: async () => defaultPresetsPayload };
    if (url === '/api/fixtures') return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({ fixtures: [], exports: [] }) };
    if (url === '/api/slots') return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({ slots: [] }) };
    if (url.startsWith('/api/patch')) return { ok: true, status: 200, headers: makeHeaders({ 'X-Active-Patch-Version': '0' }), json: async () => baseDefaults };
    if (url === '/api/export-stems') {
      return { ok: true, status: 200, headers: makeHeaders(), json: async () => getExportStemsPayload() };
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
    AbortController: class { constructor() { this.signal = { aborted: false }; } abort() { this.signal.aborted = true; } },
    requestAnimationFrame: () => 1,
    cancelAnimationFrame() {},
    setTimeout,
    clearTimeout,
    setInterval: () => 1,
    clearInterval() {},
    performance: { now: () => Date.now() },
    Date, Math, Number, String, Boolean, Array, Object, JSON, Set, Map, Promise, Error, Float32Array, Uint8Array,
    encodeURIComponent, decodeURIComponent, console,
  };
  sandbox.window.localStorage = sandbox.localStorage;
  sandbox.globalThis = sandbox;

  const injectNeedle = '\n  init();\n})();';
  assert(rawAppJs.includes(injectNeedle), 'expected init() at end of app.js');
  const instrumented = rawAppJs.replace(
    injectNeedle,
    `\n  globalThis.__sw = {
      state, els,
      setMode, updateSlotUi, applyChamberBypassUi,
      updateStageBreadcrumb, updateChimeraStatePill, exportThreeStems,
      __initPromise: init(),
    };\n})();`
  );

  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;
  return sw;
}

(async () => {
  let exportStemsResponse = null;
  const sw = await bootApp(() => exportStemsResponse);
  const hostSlot = makeSlotPayload('host', 'demo:corner1');
  const donorSlot = makeSlotPayload('donor', 'demo:corner2');

  // === P04: updateChimeraStatePill() across all 6 states via setMode, updateSlotUi, applyChamberBypassUi, updateStageBreadcrumb ===
  // 1. Single mode -> Standby (Single Mode)
  sw.setMode('single');
  assert.strictEqual(sw.els.chimeraStatePill.textContent, 'Standby (Single Mode)');

  // 2. Chimera mode with neither Slot A nor Slot B loaded -> Awaiting Host + Donor (Slots A & B)
  sw.updateSlotUi('host', null);
  sw.updateSlotUi('donor', null);
  sw.setMode('chimera');
  assert.strictEqual(sw.els.chimeraStatePill.textContent, 'Awaiting Host + Donor (Slots A & B)');

  // 3. Load Slot A (host) without Slot B (donor) -> Awaiting Donor (Load Slot B)
  sw.updateSlotUi('host', hostSlot);
  assert.strictEqual(sw.els.chimeraStatePill.textContent, 'Awaiting Donor (Load Slot B)');

  // 4. Unload Slot A and load Slot B -> Awaiting Host (Load Slot A)
  sw.updateSlotUi('host', null);
  sw.updateSlotUi('donor', donorSlot);
  assert.strictEqual(sw.els.chimeraStatePill.textContent, 'Awaiting Host (Load Slot A)');

  // 5. Load Slot A while Slot B is loaded -> Active (Host + Donor)
  sw.updateSlotUi('host', hostSlot);
  assert.strictEqual(sw.els.chimeraStatePill.textContent, 'Active (Host + Donor)');

  // 6. Bypass Chimera chamber -> Bypassed (Host Only) (even with both slots loaded)
  sw.applyChamberBypassUi('chimera', true);
  assert.strictEqual(sw.els.chimeraStatePill.textContent, 'Bypassed (Host Only)');

  // Switching back to Single mode still overrides bypass text -> Standby (Single Mode)
  sw.setMode('single');
  assert.strictEqual(sw.els.chimeraStatePill.textContent, 'Standby (Single Mode)');

  // Back to Chimera while still bypassed -> Bypassed (Host Only)
  sw.setMode('chimera');
  assert.strictEqual(sw.els.chimeraStatePill.textContent, 'Bypassed (Host Only)');

  // Unbypass Chimera -> Active (Host + Donor)
  sw.applyChamberBypassUi('chimera', false);
  assert.strictEqual(sw.els.chimeraStatePill.textContent, 'Active (Host + Donor)');

  // Unload Slot B -> Awaiting Donor (Load Slot B)
  sw.updateSlotUi('donor', null);
  assert.strictEqual(sw.els.chimeraStatePill.textContent, 'Awaiting Donor (Load Slot B)');

  // updateStageBreadcrumb() syncs pill after state change
  sw.state.donor = donorSlot;
  sw.updateStageBreadcrumb();
  assert.strictEqual(sw.els.chimeraStatePill.textContent, 'Active (Host + Donor)');

  // Null-safety when els.chimeraStatePill is absent
  const savedPill = sw.els.chimeraStatePill;
  sw.els.chimeraStatePill = null;
  sw.updateChimeraStatePill();
  sw.els.chimeraStatePill = savedPill;

  // === P10: exportThreeStems() Patch JSON sidecar link ===
  sw.setMode('single');
  sw.state.host = hostSlot;
  sw.els.autoPreview.checked = false;

  const baseStems = [
    { layer: 'body', filename: 'clip_body.wav', download_url: '/api/exports/clip_body.wav', exported_path: '/tmp/exports/clip_body.wav', bytes: 2048, peak_dbfs: -3.2 },
    { layer: 'hits', filename: 'clip_hits.wav', download_url: '/api/exports/clip_hits.wav', exported_path: '/tmp/exports/clip_hits.wav', bytes: 1024, peak_dbfs: -4.1 },
    { layer: 'dust', filename: 'clip_dust.wav', download_url: '/api/exports/clip_dust.wav', exported_path: '/tmp/exports/clip_dust.wav', bytes: 1536, peak_dbfs: -12.0 },
  ];

  // Case A: sidecar_download_url present (percent-encoded URL without sidecar_filename) -> 4 <a> links
  exportStemsResponse = {
    stems: baseStems,
    sidecar_json_path: '/tmp/exports/my clip_stems_24bit.json',
    sidecar_download_url: '/api/exports/my%20clip_stems_24bit.json',
  };
  await sw.exportThreeStems(true, 24);
  let links = sw.els.exportStatus.children.filter((c) => c.tagName === 'A');
  assert.strictEqual(links.length, 4, 'expected 3 stem links + Patch JSON link');
  assert(links[0].textContent.startsWith('BODY '));
  assert(links[1].textContent.startsWith('HITS '));
  assert(links[2].textContent.startsWith('DUST '));
  assert.strictEqual(links[3].textContent, 'Patch JSON');
  assert.strictEqual(links[3].href, '/api/exports/my%20clip_stems_24bit.json');
  assert.strictEqual(links[3].download, 'my clip_stems_24bit.json');

  // Case B: sidecar_download_url + explicit sidecar_filename -> uses sidecar_filename
  exportStemsResponse = {
    stems: baseStems,
    sidecar_download_url: '/api/exports/clip_stems.json',
    sidecar_filename: 'custom_patch_name.json',
  };
  await sw.exportThreeStems(true, 24);
  links = sw.els.exportStatus.children.filter((c) => c.tagName === 'A');
  assert.strictEqual(links.length, 4);
  assert.strictEqual(links[3].textContent, 'Patch JSON');
  assert.strictEqual(links[3].href, '/api/exports/clip_stems.json');
  assert.strictEqual(links[3].download, 'custom_patch_name.json');

  // Case C: legacy payload omitting sidecar_download_url -> exactly 3 <a> links
  exportStemsResponse = { stems: baseStems };
  await sw.exportThreeStems(true, 24);
  links = sw.els.exportStatus.children.filter((c) => c.tagName === 'A');
  assert.strictEqual(links.length, 3, 'legacy payload without sidecar_download_url must render 3 stem links');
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
        "Web UI Round 31 Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

#[test]
fn round31_css_and_readme_contracts() {
    let style_css = include_str!("../web/style.css");
    let readme = include_str!("../../../README.md");

    // P27: Responsive .status-pill and .sticky-strip-row layout rules
    let status_pill_start = style_css
        .find(".status-pill {")
        .expect(".status-pill rule in web/style.css");
    let status_pill_end = style_css[status_pill_start..]
        .find('}')
        .map(|i| status_pill_start + i)
        .expect("closing brace for .status-pill");
    let status_pill_block = &style_css[status_pill_start..status_pill_end];
    for prop in ["flex: 0 1 auto;", "min-width: 140px;", "max-width: 100%;"] {
        assert!(
            status_pill_block.contains(prop),
            ".status-pill missing '{prop}':\n{status_pill_block}"
        );
    }
    assert!(
        !status_pill_block.contains("max-width: 480px"),
        ".status-pill must not cap max-width at 480px:\n{status_pill_block}"
    );

    let sibling_rule_start = style_css
        .find(".sticky-strip-row > :not(.status-pill) {")
        .expect(".sticky-strip-row > :not(.status-pill) rule in web/style.css");
    let sibling_rule_end = style_css[sibling_rule_start..]
        .find('}')
        .map(|i| sibling_rule_start + i)
        .expect("closing brace for .sticky-strip-row > :not(.status-pill)");
    let sibling_rule_block = &style_css[sibling_rule_start..sibling_rule_end];
    assert!(
        sibling_rule_block.contains("flex-shrink: 0;"),
        ".sticky-strip-row > :not(.status-pill) must set flex-shrink: 0;\n{sibling_rule_block}"
    );

    let strip_row_start = style_css
        .find(".sticky-strip-row {")
        .expect("base .sticky-strip-row rule in web/style.css");
    let strip_row_end = style_css[strip_row_start..]
        .find('}')
        .map(|i| strip_row_start + i)
        .expect("closing brace for base .sticky-strip-row");
    let strip_row_block = &style_css[strip_row_start..strip_row_end];
    assert!(
        strip_row_block.contains("flex-wrap: wrap;"),
        "base .sticky-strip-row must preserve flex-wrap: wrap;\n{strip_row_block}"
    );

    let m901_start = style_css
        .find("@media (min-width: 901px)")
        .expect("@media (min-width: 901px) in web/style.css");
    let m901_tail = &style_css[m901_start..];
    let m901_row_start = m901_tail
        .find(".sticky-strip-row {")
        .expect(".sticky-strip-row inside @media (min-width: 901px)");
    let m901_row_end = m901_tail[m901_row_start..]
        .find('}')
        .map(|i| m901_row_start + i)
        .expect("closing brace for @media (min-width: 901px) .sticky-strip-row");
    let m901_row_block = &m901_tail[m901_row_start..m901_row_end];
    assert!(
        m901_row_block.contains("flex-wrap: nowrap;"),
        "@media (min-width: 901px) .sticky-strip-row must set flex-wrap: nowrap;\n{m901_row_block}"
    );

    // P08 + P11 README checks
    assert!(
        readme.contains("sacredwaves presets") && readme.contains("--cards"),
        "README.md must document `sacredwaves presets ... --cards`"
    );
    assert!(
        readme.contains("schema_version: 1") || readme.contains("`schema_version: 1`"),
        "README.md must document unified `schema_version: 1` telemetry parity"
    );
}

#[cfg(feature = "workbench")]
mod workbench_round31_http_tests {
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

        fn as_obj(&self) -> Option<&BTreeMap<String, JsonVal>> {
            match self {
                JsonVal::Obj(m) => Some(m),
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
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        request_raw(addr, &req)
    }

    fn assert_tri_pct(arr: &[JsonVal], label: &str) {
        assert_eq!(arr.len(), 3, "{label} must have 3 elements");
        let sum: f64 = arr
            .iter()
            .map(|v| {
                let n = v.as_f64().unwrap_or_else(|| panic!("{label} non-numeric"));
                assert!(n.is_finite() && n >= 0.0, "{label} bad value {n}");
                n
            })
            .sum();
        assert!(
            (sum - 100.0).abs() < 1e-3,
            "{label} percentages must sum to ~100.0, got {sum}"
        );
    }

    #[test]
    fn http_round31_export_stems_sidecar_and_telemetry_parity() {
        let tmp = TempDirGuard::new("sacredwaves_r31_http");
        let addr = start_server(&tmp.0);

        // 1. P11: POST /api/analyze additive CLI<->HTTP parity + legacy fields intact
        let (an_hdrs, an_body) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.25}"#,
        );
        assert!(an_hdrs.starts_with("HTTP/1.1 200 OK"), "hdrs: {an_hdrs}");
        let an_json = MiniJson::parse(&String::from_utf8_lossy(&an_body)).unwrap();

        assert_eq!(
            an_json.get("schema_version").and_then(JsonVal::as_f64),
            Some(1.0)
        );
        let anatomy = an_json
            .get("anatomy")
            .and_then(JsonVal::as_obj)
            .expect("POST /api/analyze must include anatomy object");
        assert_eq!(
            anatomy.len(),
            14,
            "anatomy must expose exact 14 fields: {anatomy:?}"
        );
        for key in [
            "fft_size",
            "hop_size",
            "num_bands",
            "num_frames",
            "partial_count",
            "tonal_track_count",
            "partial_point_count",
            "significant_partial_count",
            "transient_count",
            "transient_event_count",
            "dust_rms",
            "band_center_hz",
            "band_center_erb",
            "band_bandwidth_hz",
        ] {
            assert!(
                anatomy.contains_key(key),
                "anatomy missing required field '{key}'"
            );
        }
        let num_bands = anatomy["num_bands"].as_f64().unwrap() as usize;
        assert_eq!(anatomy["band_center_hz"].as_arr().unwrap().len(), num_bands);
        assert_eq!(
            anatomy["band_center_erb"].as_arr().unwrap().len(),
            num_bands
        );
        assert_eq!(
            anatomy["band_bandwidth_hz"].as_arr().unwrap().len(),
            num_bands
        );

        let le = an_json
            .get("layer_energies")
            .and_then(JsonVal::as_arr)
            .expect("layer_energies array");
        assert_eq!(le.len(), 3);
        let lp = an_json
            .get("layer_percentages")
            .and_then(JsonVal::as_arr)
            .expect("layer_percentages array");
        assert_tri_pct(lp, "layer_percentages");

        let ple = an_json
            .get("parseval_layer_energies")
            .and_then(JsonVal::as_arr)
            .expect("parseval_layer_energies array");
        assert_eq!(ple.len(), 3);
        let plp = an_json
            .get("parseval_layer_percentages")
            .and_then(JsonVal::as_arr)
            .expect("parseval_layer_percentages array");
        assert_tri_pct(plp, "parseval_layer_percentages");

        let channels = an_json.get("channels").and_then(JsonVal::as_f64).unwrap() as usize;
        let per_ch = an_json
            .get("per_channel")
            .and_then(JsonVal::as_arr)
            .expect("per_channel array");
        assert_eq!(per_ch.len(), channels);
        for ch in per_ch {
            let obj = ch.as_obj().expect("per_channel element object");
            for field in [
                "channel",
                "rms",
                "peak",
                "rms_dbfs",
                "peak_dbfs",
                "crest_factor_db",
            ] {
                assert!(
                    obj.get(field).and_then(JsonVal::as_f64).is_some(),
                    "per_channel missing numeric field '{field}'"
                );
            }
        }

        for legacy_key in [
            "id",
            "path",
            "duration_sec",
            "original_duration_sec",
            "was_trimmed",
            "sample_rate",
            "channels",
            "rms_dbfs",
            "peak_dbfs",
            "identity_null_db",
            "tonal_plus_transient_capture_db",
            "tonal_tracks",
            "partial_point_count",
            "significant_partial_count",
            "transient_events",
            "dust_rms",
            "fft_size",
            "hop_size",
            "band_center_hz",
            "band_center_erb",
            "band_bandwidth_hz",
            "band_lr_correlation",
            "band_lr_energy_weights",
            "energy_estimator",
            "layer_histograms",
            "ir_band_energy_histogram",
            "ir_layer_histograms",
            "ir_profile",
            "profile",
        ] {
            assert!(
                an_json.get(legacy_key).is_some(),
                "POST /api/analyze dropped legacy key '{legacy_key}'"
            );
        }

        // 2. P11: POST /api/preview?telemetry=json additive parity + legacy fields intact
        let (pv_hdrs, pv_body) = post_json(
            addr,
            "/api/preview?telemetry=json",
            r#"{"mode":"single","slot":"host","bit_depth":16,"params":{"nonlinear":{"warmth_drive":0.5}}}"#,
        );
        assert!(pv_hdrs.starts_with("HTTP/1.1 200 OK"), "hdrs: {pv_hdrs}");
        let pv_json = MiniJson::parse(&String::from_utf8_lossy(&pv_body)).unwrap();

        assert_eq!(
            pv_json.get("schema_version").and_then(JsonVal::as_f64),
            Some(1.0)
        );
        let pv_ratios = pv_json
            .get("sculpted_ratios")
            .and_then(JsonVal::as_arr)
            .expect("sculpted_ratios");
        assert_eq!(pv_ratios.len(), 4);
        let pv_pct = pv_json
            .get("layer_percentages")
            .and_then(JsonVal::as_arr)
            .expect("layer_percentages");
        assert_eq!(pv_pct.len(), 3);
        for idx in 0..3 {
            let expected = pv_ratios[idx].as_f64().unwrap() * 100.0;
            let got = pv_pct[idx].as_f64().unwrap();
            assert!(
                (got - expected).abs() < 1e-6,
                "layer_percentages[{idx}] mismatch: {got} vs {expected}"
            );
        }

        let sp = pv_json
            .get("sculpted_profile")
            .and_then(JsonVal::as_obj)
            .expect("sculpted_profile object");
        for (k, idx) in [
            ("tonal_energy_ratio", 0usize),
            ("transient_energy_ratio", 1usize),
            ("dust_energy_ratio", 2usize),
        ] {
            let got = sp.get(k).and_then(JsonVal::as_f64).unwrap();
            let expected = pv_ratios[idx].as_f64().unwrap();
            assert!(
                (got - expected).abs() < 1e-9,
                "sculpted_profile.{k} mismatch: {got} vs {expected}"
            );
        }
        let sp_hist = sp
            .get("band_energy_histogram")
            .and_then(JsonVal::as_arr)
            .expect("sculpted_profile.band_energy_histogram");
        assert_eq!(sp_hist.len(), 48);
        assert_eq!(
            sp_hist,
            pv_json
                .get("sculpted_histogram")
                .and_then(JsonVal::as_arr)
                .unwrap()
        );

        for sp_legacy in [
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
        ] {
            assert!(
                sp.contains_key(sp_legacy),
                "sculpted_profile dropped legacy key '{sp_legacy}'"
            );
        }
        for top_legacy in [
            "render_ms",
            "duration_sec",
            "output_peak_dbfs",
            "output_rms_dbfs",
            "pre_ceiling_peak_dbfs",
            "crest_factor_db",
            "channel_peaks_dbfs",
            "channel_rms_dbfs",
            "clipped_samples",
            "ceiling_samples",
            "limited_samples",
            "over_0dbfs_samples",
            "post_render_null_db",
            "warnings",
            "sculpted_histogram",
            "layer_histograms",
            "sculpted_ratios",
            "sculpted_profile",
            "waveform_envelope",
        ] {
            assert!(
                pv_json.get(top_legacy).is_some(),
                "POST /api/preview?telemetry=json dropped legacy key '{top_legacy}'"
            );
        }

        // 3. P10: Live POST /api/export-stems returns reachable sidecar_download_url
        let (st_hdrs, st_body) = post_json(
            addr,
            "/api/export-stems",
            r#"{"mode":"single","host_id":"host","bit_depth":24,"base_name":"r31_stems"}"#,
        );
        assert!(st_hdrs.starts_with("HTTP/1.1 200 OK"), "hdrs: {st_hdrs}");
        let st_json = MiniJson::parse(&String::from_utf8_lossy(&st_body)).unwrap();
        assert_eq!(
            st_json
                .get("stems")
                .and_then(JsonVal::as_arr)
                .unwrap()
                .len(),
            3
        );
        let sidecar_url = st_json
            .get("sidecar_download_url")
            .and_then(JsonVal::as_str)
            .expect("POST /api/export-stems must return sidecar_download_url");
        assert!(sidecar_url.starts_with("/api/exports/"));

        let (sc_hdrs, sc_body) = get_path(addr, sidecar_url);
        assert!(sc_hdrs.starts_with("HTTP/1.1 200 OK"), "hdrs: {sc_hdrs}");
        let sc_json = MiniJson::parse(&String::from_utf8_lossy(&sc_body)).unwrap();
        assert_eq!(
            sc_json.get("schema_version").and_then(JsonVal::as_f64),
            Some(1.0)
        );
        let macros = sc_json
            .get("params")
            .and_then(|p| p.get("macros"))
            .and_then(JsonVal::as_obj)
            .expect("sidecar params.macros");
        assert!(!macros.contains_key("sub_lock"));
        assert!(!macros.contains_key("blend_clash"));
    }
}

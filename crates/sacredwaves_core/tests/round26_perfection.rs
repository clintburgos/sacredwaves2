//! Black-box Round 26 acceptance and regression tests covering neutral reset short-circuits, no-op Shift-drag short-circuits, Chimera mode preservation on Slot A bounce undo, cross-platform changelog accuracy, and Windows stdin Node harnesses.

#![warn(missing_docs)]

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[test]
fn round26_changelog_cross_platform_ci_summary() {
    let changelog = include_str!("../../../CHANGELOG.md");
    assert!(
        changelog.contains(
            "across Ubuntu, macOS (x86_64 + Apple Silicon aarch64-apple-darwin target), and Windows"
        ),
        "CHANGELOG.md must document Ubuntu, macOS (x86_64 + aarch64-apple-darwin), and Windows CI"
    );
    assert!(
        !changelog.contains("across Ubuntu/macOS,"),
        "CHANGELOG.md must not retain stale 'across Ubuntu/macOS,' summary"
    );
}

#[test]
fn round26_windows_ci_no_node_dash_e_in_tests() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tests_dir = manifest_dir.join("tests");

    for round in 13..=26 {
        let path = tests_dir.join(format!("round{round}_perfection.rs"));
        assert!(
            path.is_file(),
            "expected regression test file to exist: {}",
            path.display()
        );
    }

    let dash_e = ["-", "e"].concat();
    let quoted_dash_e = format!("\"{dash_e}\"");
    let mut entries: Vec<_> = fs::read_dir(&tests_dir)
        .expect("read tests directory")
        .map(|res| res.expect("dir entry").path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "rs"))
        .collect();
    entries.sort();

    assert!(
        !entries.is_empty(),
        "expected .rs integration tests in {}",
        tests_dir.display()
    );

    for path in entries {
        let src = fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
        assert!(
            !src.contains(&quoted_dash_e),
            "{} must pipe JS harnesses to `node -` via stdin instead of passing {quoted_dash_e} on the command line",
            path.display()
        );
    }
}

#[test]
fn web_ui_round26_behavioral_harness() {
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
lofiParams.macros.tone_body_tilt = -0.45;
lofiParams.nonlinear.warmth_drive = 1.15;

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
  ],
  chimera_recipes: [],
  ranges: null,
};

const makeSlotPayload = (id, path, opts = {}) => ({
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
  can_undo: Boolean(opts.can_undo),
  undo_depth: opts.undo_depth || 0,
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

async function bootFreshApp() {
  const byId = new Map();
  const sliderRows = [];
  const allClasses = new Map();
  const docListeners = {};
  const storage = new Map();

  const getEl = (id, tag = 'div') => {
    if (!byId.has(id)) byId.set(id, new FakeElement(tag, id));
    return byId.get(id);
  };

  getEl('auto-preview', 'input').checked = false;
  getEl('chimera-alignment', 'select').value = 'loop';
  getEl('host-file', 'input').type = 'file';
  getEl('donor-file', 'input').type = 'file';
  getEl('export-filename', 'input').type = 'text';

  const fakeDocument = {
    body: new FakeElement('body', ''),
    activeElement: null,
    getElementById(id) {
      let tag = 'div';
      if (id.includes('btn') || id.startsWith('v-') || id === 'pitch-unit-toggle') tag = 'button';
      if (
        id.includes('checkbox') ||
        id === 'auto-preview' ||
        id === 'loop-toggle' ||
        id === 'extreme-physics' ||
        id === 'sub-mono-fold' ||
        id === 'preserve-transient-crest' ||
        id === 'bypass-ceiling' ||
        id === 'sync-patch-toggle' ||
        id === 'reset-after-bounce' ||
        id === 'host-file' ||
        id === 'donor-file' ||
        id === 'import-patch-file' ||
        id === 'export-filename' ||
        id === 'mutate-seed-input' ||
        id === 'host-max-sec' ||
        id === 'donor-max-sec'
      ) {
        tag = 'input';
      }
      if (id === 'chimera-alignment') tag = 'select';
      if (id === 'erb-canvas') tag = 'canvas';
      if (id === 'preview-audio') tag = 'audio';
      const el = getEl(id, tag);
      if (
        tag === 'input' &&
        id !== 'host-file' &&
        id !== 'donor-file' &&
        id !== 'import-patch-file' &&
        id !== 'export-filename' &&
        id !== 'mutate-seed-input' &&
        id !== 'host-max-sec' &&
        id !== 'donor-max-sec'
      ) {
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
    if (url === '/api/presets') return { ok: true, status: 200, json: async () => defaultPresetsPayload };
    if (url === '/api/fixtures') return { ok: true, status: 200, json: async () => ({ fixtures: [], exports: [] }) };
    if (url === '/api/slots') return { ok: true, status: 200, json: async () => ({ slots: [] }) };
    if (url === '/api/bounce') {
      const req = init?.body ? JSON.parse(init.body) : {};
      const slot = req.target_slot || 'host';
      return {
        ok: true,
        status: 200,
        headers: { get: () => '0' },
        json: async () => makeSlotPayload(slot, `bounce:${slot}:1`, { can_undo: true, undo_depth: 1 }),
      };
    }
    if (url === '/api/undo-bounce') {
      const req = init?.body ? JSON.parse(init.body) : {};
      const slot = req.slot || 'host';
      const json = slot === 'donor'
        ? { cleared: true, loaded: false }
        : makeSlotPayload('host', 'demo:corner1_percussive', { can_undo: false, undo_depth: 0 });
      return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => json };
    }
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
      decodeAudioData() {
        return Promise.resolve({ duration: 1.0, sampleRate: 44100, numberOfChannels: 2, length: 44100, getChannelData: () => new Float32Array(44100) });
      }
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
      state, els, sliderRows, setSliderModelValue, getSliderModelValue,
      updateSliderDisplay, updateSlotUi, setMode, resetChamber,
      resetAllParameters, applyChamberBypassUi, bounceToSlot, undoBounce,
      __initPromise: init(),
    };\n})();`
  );

  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;
  return { sw, fakeDocument };
}

function clearResetTestSignals(sw, sentinelStatus = 'Baseline') {
  clearTimeout(sw.state.previewTimer);
  sw.state.previewTimer = null;
  clearTimeout(sw.state.patchSyncTimer);
  sw.state.patchSyncTimer = null;
  sw.state.undoStack.length = 0;
  sw.state.redoStack.length = 0;
  sw.state.gainStripStale = false;
  sw.state.pendingPatchSync = false;
  sw.els.statusText.textContent = sentinelStatus;
}

(async () => {
  // === P07 Item 1: Short-circuit neutral resetChamber() & resetAllParameters(true) ===
  {
    const { sw, fakeDocument } = await bootFreshApp();
    sw.updateSlotUi('host', makeSlotPayload('host', 'demo:corner1_percussive'));
    sw.els.autoPreview.checked = true;

    // 1. resetChamber('macros') at neutral defaults short-circuits before undo/stale/sync/preview.
    clearResetTestSignals(sw);
    sw.resetChamber('macros');
    assert.strictEqual(
      sw.els.statusText.textContent,
      'Stage 2 (Pitch, Time & 3-Layer Mix) already at neutral defaults'
    );
    assert.strictEqual(sw.state.undoStack.length, 0);
    assert.strictEqual(sw.state.gainStripStale, false);
    assert.strictEqual(sw.state.pendingPatchSync, false);
    assert.strictEqual(sw.state.previewTimer, null);

    // 2. resetChamber('macros') when Stage 2 IS bypassed does NOT short-circuit even with default sliders.
    sw.applyChamberBypassUi('macros', true);
    clearResetTestSignals(sw);
    sw.resetChamber('macros');
    assert.strictEqual(sw.state.bypassed.macros, false);
    assert.strictEqual(sw.state.undoStack.length, 1);
    assert.strictEqual(sw.state.gainStripStale, true);
    assert.strictEqual(sw.state.pendingPatchSync, true);
    assert.notStrictEqual(sw.state.previewTimer, null);
    assert.strictEqual(
      sw.els.statusText.textContent,
      'Reset Stage 2 (Pitch, Time & 3-Layer Mix)'
    );

    // 3. resetAllParameters(true) when already at neutral defaults short-circuits.
    clearResetTestSignals(sw);
    sw.resetAllParameters(true);
    assert.strictEqual(
      sw.els.statusText.textContent,
      'All controls already at neutral defaults'
    );
    assert.strictEqual(sw.state.undoStack.length, 0);
    assert.strictEqual(sw.state.gainStripStale, false);
    assert.strictEqual(sw.state.pendingPatchSync, false);
    assert.strictEqual(sw.state.previewTimer, null);

    // 4. Shift+R hotkey at neutral defaults preserves 'All controls already at neutral defaults'.
    clearResetTestSignals(sw, 'Before Shift+R');
    fakeDocument.dispatchEvent({
      type: 'keydown',
      key: 'R',
      shiftKey: true,
      metaKey: false,
      ctrlKey: false,
      altKey: false,
      preventDefault() {},
    });
    assert.strictEqual(
      sw.els.statusText.textContent,
      'All controls already at neutral defaults'
    );
    assert.strictEqual(sw.state.undoStack.length, 0);
    assert.strictEqual(sw.state.gainStripStale, false);
    assert.strictEqual(sw.state.pendingPatchSync, false);
    assert.strictEqual(sw.state.previewTimer, null);

    // 5. resetAllParameters(false) internal path still runs markGainStripStale() and leaves status untouched.
    clearResetTestSignals(sw, 'Internal Sentinel');
    sw.resetAllParameters(false);
    assert.strictEqual(sw.state.gainStripStale, true);
    assert.strictEqual(sw.els.statusText.textContent, 'Internal Sentinel');
    assert.strictEqual(sw.state.undoStack.length, 0);
    assert.strictEqual(sw.state.pendingPatchSync, false);
    assert.strictEqual(sw.state.previewTimer, null);
    clearResetTestSignals(sw);

    // === P07 Item 2: finishShiftDrag() without movement ===
    const tiltRow = sw.sliderRows().find((r) => r.dataset.param === 'tone_body_tilt');
    const tiltInput = tiltRow.querySelector('input[type="range"]');
    assert(tiltRow && tiltInput);
    const expectedStep = tiltInput.step;

    // No-op Shift+pointerdown + pointerup without pointermove.
    clearResetTestSignals(sw);
    tiltInput.dispatchEvent({
      type: 'pointerdown',
      shiftKey: true,
      altKey: false,
      clientX: 200,
      pointerId: 11,
      preventDefault() {},
      stopPropagation() {},
    });
    assert.strictEqual(tiltInput.step, 'any');
    tiltInput.dispatchEvent({ type: 'pointerup', pointerId: 11, preventDefault() {} });
    assert.strictEqual(tiltInput.step, expectedStep);
    assert.strictEqual(sw.state.undoStack.length, 0);
    assert.strictEqual(sw.state.gainStripStale, false);
    assert.strictEqual(sw.state.pendingPatchSync, false);
    assert.strictEqual(sw.state.previewTimer, null);

    // No-op Shift+pointerdown + pointercancel without pointermove.
    clearResetTestSignals(sw);
    tiltInput.dispatchEvent({
      type: 'pointerdown',
      shiftKey: true,
      altKey: false,
      clientX: 200,
      pointerId: 12,
      preventDefault() {},
      stopPropagation() {},
    });
    assert.strictEqual(tiltInput.step, 'any');
    tiltInput.dispatchEvent({ type: 'pointercancel', pointerId: 12, preventDefault() {} });
    assert.strictEqual(tiltInput.step, expectedStep);
    assert.strictEqual(sw.state.undoStack.length, 0);
    assert.strictEqual(sw.state.gainStripStale, false);
    assert.strictEqual(sw.state.pendingPatchSync, false);
    assert.strictEqual(sw.state.previewTimer, null);

    // Real Shift+pointerdown + pointermove + pointerup pushes undo and calls syncSliderChange.
    clearResetTestSignals(sw);
    tiltInput.dispatchEvent({
      type: 'pointerdown',
      shiftKey: true,
      altKey: false,
      clientX: 200,
      pointerId: 13,
      preventDefault() {},
      stopPropagation() {},
    });
    tiltInput.dispatchEvent({ type: 'pointermove', clientX: 280, pointerId: 13 });
    tiltInput.dispatchEvent({ type: 'pointerup', pointerId: 13, preventDefault() {} });
    assert.strictEqual(sw.state.undoStack.length, 1);
    assert.strictEqual(sw.state.gainStripStale, true);
    assert.strictEqual(sw.state.pendingPatchSync, true);
    assert.notStrictEqual(sw.state.previewTimer, null);
    clearResetTestSignals(sw);
  }

  // === P28: Preserve Chimera mode on undoBounce('host') when state.donor is loaded ===
  {
    const { sw } = await bootFreshApp();
    sw.els.autoPreview.checked = false;
    sw.els.resetAfterBounce.checked = true;
    sw.setMode('single', { persist: false });
    sw.updateSlotUi('host', makeSlotPayload('host', 'demo:corner1_percussive'));

    const tiltRow = sw.sliderRows().find((r) => r.dataset.param === 'tone_body_tilt');
    const warmthRow = sw.sliderRows().find((r) => r.dataset.param === 'warmth_drive');
    sw.setSliderModelValue(tiltRow, 0.35, false);
    sw.setSliderModelValue(warmthRow, 1.25, false);
    sw.updateSliderDisplay(tiltRow);
    sw.updateSliderDisplay(warmthRow);
    sw.state.activePresetSlug = '09_dusty_lofi_cassette';

    // Bounce Host A while in Single mode (prevSnap.mode === 'single', didReset === true).
    await sw.bounceToSlot('host');
    assert.strictEqual(sw.state.host.can_undo, true);
    assert(Math.abs(sw.getSliderModelValue(tiltRow)) < 1e-6);

    // Load Donor B and enter Chimera mode, then undo Slot A bounce.
    sw.updateSlotUi('donor', makeSlotPayload('donor', 'demo:corner2_polyphonic'));
    sw.setMode('chimera');
    assert.strictEqual(sw.state.mode, 'chimera');
    assert.notStrictEqual(sw.state.donor, null);

    await sw.undoBounce('host');
    assert.strictEqual(sw.state.mode, 'chimera', 'undoBounce("host") must preserve Chimera mode when donor is loaded');
    assert.notStrictEqual(sw.state.donor, null, 'undoBounce("host") must preserve loaded donor');
    assert(Math.abs(sw.getSliderModelValue(tiltRow) - 0.35) < 1e-4, 'pre-bounce tilt must restore');
    assert(Math.abs(sw.getSliderModelValue(warmthRow) - 1.25) < 1e-4, 'pre-bounce warmth must restore');
    assert.strictEqual(sw.state.activePresetSlug, '09_dusty_lofi_cassette');
    clearResetTestSignals(sw);
  }

  // === P28 regression check: undoBounce('donor') from Single mode when cleared still reverts to 'single' ===
  {
    const { sw } = await bootFreshApp();
    sw.els.autoPreview.checked = false;
    sw.els.resetAfterBounce.checked = true;
    sw.setMode('single', { persist: false });
    sw.updateSlotUi('host', makeSlotPayload('host', 'demo:corner1_percussive'));

    const tiltRow = sw.sliderRows().find((r) => r.dataset.param === 'tone_body_tilt');
    sw.setSliderModelValue(tiltRow, -0.25, false);
    sw.updateSliderDisplay(tiltRow);

    await sw.bounceToSlot('donor');
    assert.strictEqual(sw.state.mode, 'chimera');
    assert.notStrictEqual(sw.state.donor, null);

    await sw.undoBounce('donor');
    assert.strictEqual(sw.state.donor, null);
    assert.strictEqual(sw.state.mode, 'single', 'undoBounce("donor") cleared from Single mode must revert to single');
    assert(Math.abs(sw.getSliderModelValue(tiltRow) - (-0.25)) < 1e-4, 'pre-bounce tilt must restore');
    clearResetTestSignals(sw);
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
        "Web UI Round 26 Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

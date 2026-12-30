//! Black-box Round 23 acceptance and regression tests covering Stage 2 tooltip labels, plain-English glosses, onboarding-aware unloaded hints, symmetric ERB/dB readouts, and unified null-audition mismatch guards.

#![warn(missing_docs)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use sacredwaves_core::demo_fixtures::demo_corners;

#[test]
fn round23_static_ui_and_demo_fixture_contracts() {
    let index_html = include_str!("../web/index.html");
    let app_js = include_str!("../web/app.js");

    // Item 1: Stage 2 bypass tooltip label consistency & absence of "Macro Lenses".
    assert!(
        index_html.contains(
            r#"id="bypass-macros-btn" class="btn btn-ghost btn-compact chamber-bypass" data-chamber="macros" aria-pressed="false" aria-label="Bypass Stage 2 Pitch, Time and 3-Layer Mix" title="Bypass Stage 2 Pitch, Time &amp; 3-Layer Mix""#
        ),
        "#bypass-macros-btn title must match Stage 2 Pitch, Time & 3-Layer Mix"
    );
    assert!(
        !index_html.contains("Macro Lenses"),
        "web/index.html must not contain user-facing 'Macro Lenses'"
    );
    assert!(
        !app_js.contains("Macro Lenses"),
        "web/app.js must not contain user-facing 'Macro Lenses'"
    );

    // Item 2: Plain-English gloss on Demo 3 fixture & #monitor-trim-readout tooltip.
    let corners = demo_corners();
    let demo3 = corners
        .iter()
        .find(|d| d.slug == "demo:corner3_microtexture")
        .expect("demo:corner3_microtexture fixture");
    assert_eq!(
        demo3.description,
        "Fluttering resonant click bursts, chirping FM formants (vowel-like tone shapes), and textured crackling grit."
    );
    assert!(
        index_html.contains(
            r#"id="monitor-trim-readout" title="Live playback volume trim applied for Loudness Match &amp; speaker safety""#
        ),
        "#monitor-trim-readout title must use plain-English volume trim & speaker safety copy"
    );
    assert!(
        !app_js.contains("gain attenuation") && !app_js.contains("DAC safety"),
        "web/app.js must not contain 'gain attenuation' or 'DAC safety'"
    );
    assert!(
        !app_js.contains("monitorTrimReadout.title"),
        "web/app.js must not overwrite els.monitorTrimReadout.title"
    );

    // Item 3: Initial unloaded #host-meta text matches visible-banner wording.
    assert!(
        index_html.contains(
            r#"<div class="meta-line" id="host-meta">No host analyzed yet. Click "Load &amp; Play Built-in Demo", Play, or Demo 1–4, or drop a file.</div>"#
        ),
        "initial #host-meta must match visible-banner wording"
    );

    // Item 4: Initial symmetric physical-unit readouts & help copy in web/index.html.
    assert!(
        index_html.contains(
            r#"id="v-pitch_shift_erb" title="Click to type exact value · Double-click / Alt+Click slider or press R to reset"><span class="sr-only">Edit Pitch Shift: </span><span class="s-val-text">0.0 st</span>"#
        ),
        "initial pitch_shift_erb readout must show 0.0 st"
    );
    assert!(
        index_html.contains(
            r#"id="v-tone_body_tilt" title="Click to type exact value · Double-click / Alt+Click slider or press R to reset"><span class="sr-only">Edit Tone Brightness Tilt: </span><span class="s-val-text">0.00 Flat (0.0 dB)</span>"#
        ),
        "initial tone_body_tilt readout must show 0.00 Flat (0.0 dB)"
    );
    assert!(
        index_html.contains(
            r#"Tilts tonal Body brightness around 1 kHz (negative = dark/warm, positive = airy/bright) while honoring Sub-Bass Lock (±6.0 dB per ±15 ear-bands around 1 kHz<span class="cli-hint">; CLI: <span class="nowrap">--tone-tilt</span> · JSON: macros.tone_body_tilt</span>)."#
        ),
        "#help-tone_body_tilt must document ±6.0 dB per ±15 ear-bands around 1 kHz"
    );
    assert!(
        index_html.contains(
            r#"id="v-clash_unified" title="Click to type exact value · Double-click / Alt+Click slider or press R to reset"><span class="sr-only">Edit Chord Smooth to Clash: </span><span class="s-val-text">0.00 Neutral</span>"#
        ),
        "initial clash_unified readout must show 0.00 Neutral"
    );
}

#[test]
fn web_ui_round23_behavioral_harness() {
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
      tone_body_tilt: [-1, 1, 0.01],
      dissonance_gravity: [-1, 1, 0.01],
    },
    extreme: {
      pitch_shift_erb: [-24, 24, 0.01],
      pitch_shift_semitones: [-48, 48, 0.1],
      dispersion_stretch: [0.05, 8.0, 0.01],
      time_stretch: [0.1, 12.0, 0.01],
      tone_body_tilt: [-5, 5, 0.01],
      dissonance_gravity: [-20, 20, 0.01],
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

async function bootFreshApp({ customFetch = null, customDecode = null } = {}) {
  const byId = new Map();
  const sliderRows = [];
  const allClasses = new Map();
  const docListeners = {};
  const getEl = (id, tag = 'div') => {
    if (!byId.has(id)) byId.set(id, new FakeElement(tag, id));
    return byId.get(id);
  };

  getEl('auto-preview', 'input').checked = false;
  getEl('ab-dry-btn', 'button').dataset.ab = 'dry';
  getEl('ab-wet-btn', 'button').dataset.ab = 'wet';
  getEl('ab-null-btn', 'button').dataset.ab = 'null';
  getEl('sticky-ab-dry-btn', 'button').dataset.ab = 'dry';
  getEl('sticky-ab-wet-btn', 'button').dataset.ab = 'wet';
  getEl('sticky-ab-null-btn', 'button').dataset.ab = 'null';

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
      decodeAudioData(buf) {
        if (customDecode) return Promise.resolve(customDecode(buf));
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
      state, els, sliderRows, INLINE_UNITS,
      formatValue, setSliderModelValue, updateSliderDisplay, setExtremePhysics,
      collectModifiedEditSummaries, buildDescriptiveBounceLabel,
      updateSlotUi, syncSliderChange, mutateParameters, toggleSolo, toggleMute,
      updateActionButtonsState, isNullAuditionStretchMismatched, setAbMode,
      fetchDryAudioBuffer, renderPreview, restoreLocalState,
      __initPromise: init(),
    };\n})();`
  );

  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;
  return { sw, fakeDocument };
}

(async () => {
  // === Item 3: Unloaded #host-meta & status hints before/after dismissing #onboarding-banner ===
  storage.clear();
  const { sw, fakeDocument } = await bootFreshApp();
  const VISIBLE_HOST_META =
    'No host analyzed yet. Click "Load & Play Built-in Demo", Play, or Demo 1–4, or drop a file.';
  const DISMISSED_HOST_META =
    'No host analyzed yet. Click Play or Render Preview, choose Demo 1–4, or drop a file.';

  assert.strictEqual(sw.els.onboardingBanner.hidden, false);
  assert.strictEqual(sw.els.hostMeta.textContent, VISIBLE_HOST_META);

  const tiltRow = sw.sliderRows().find((r) => r.dataset.param === 'tone_body_tilt');
  const clashRow = sw.sliderRows().find((r) => r.dataset.param === 'clash_unified');
  const pitchRow = sw.sliderRows().find((r) => r.dataset.param === 'pitch_shift_erb');
  const stretchRow = sw.sliderRows().find((r) => r.dataset.param === 'time_stretch');
  assert(tiltRow && clashRow && pitchRow && stretchRow);

  sw.state.host = null;
  sw.syncSliderChange(tiltRow, { triggerRender: true, persist: false });
  assert.strictEqual(
    sw.els.statusText.textContent,
    'Setting queued — click Load & Play Built-in Demo, drop a file, or press Render Preview to hear it'
  );
  sw.toggleSolo('tonal');
  assert(sw.els.statusText.textContent.includes('click Load & Play Built-in Demo or drop a file to hear it'));
  sw.toggleMute('dust');
  assert(sw.els.statusText.textContent.includes('click Load & Play Built-in Demo or drop a file to hear it'));
  if (sw.els.mutateIntensity) sw.els.mutateIntensity.value = '0.25';
  sw.mutateParameters(null);
  assert(sw.els.statusText.textContent.includes('click Load & Play Built-in Demo or drop a file to hear it'));

  // Dismiss via #dismiss-onboarding-btn click
  await sw.els.dismissOnboardingBtn.click();
  assert.strictEqual(sw.els.onboardingBanner.hidden, true);
  assert.strictEqual(sw.els.hostMeta.textContent, DISMISSED_HOST_META);

  sw.syncSliderChange(tiltRow, { triggerRender: true, persist: false });
  assert.strictEqual(
    sw.els.statusText.textContent,
    'Setting queued — click Play, choose Demo 1–4, or drop a file to hear it'
  );
  assert(!sw.els.statusText.textContent.includes('Load & Play Built-in Demo'));

  sw.toggleSolo('tonal');
  assert(
    sw.els.statusText.textContent.endsWith('— click Play, choose Demo 1–4, or drop a file to hear it'),
    `dismissed toggleSolo hint mismatch: ${sw.els.statusText.textContent}`
  );
  assert(!sw.els.statusText.textContent.includes('Load & Play Built-in Demo'));

  sw.toggleMute('dust');
  assert(
    sw.els.statusText.textContent.endsWith('— click Play, choose Demo 1–4, or drop a file to hear it'),
    `dismissed toggleMute hint mismatch: ${sw.els.statusText.textContent}`
  );

  sw.mutateParameters(null);
  assert(
    sw.els.statusText.textContent.includes('— click Play, choose Demo 1–4, or drop a file to hear it'),
    `dismissed mutateParameters hint mismatch: ${sw.els.statusText.textContent}`
  );
  assert(!sw.els.statusText.textContent.includes('Load & Play Built-in Demo'));

  // updateSlotUi("host", null) while dismissed keeps dismissed wording
  sw.updateSlotUi('host', makeSlotPayload('host', 'demo:corner1_percussive'));
  assert(sw.els.hostMeta.textContent.includes('Demo 1 · Boom-Bap Drum & Sub Loop'));
  assert(sw.els.hostMeta.title.includes('demo:corner1_percussive'));
  sw.updateSlotUi('host', null);
  assert.strictEqual(sw.els.hostMeta.textContent, DISMISSED_HOST_META);

  // Fresh VM reload with saved.onboardingDismissed === true in localStorage
  const reloaded = (await bootFreshApp()).sw;
  assert.strictEqual(reloaded.els.onboardingBanner.hidden, true);
  assert.strictEqual(reloaded.els.hostMeta.textContent, DISMISSED_HOST_META);
  reloaded.syncSliderChange(reloaded.sliderRows().find((r) => r.dataset.param === 'tone_body_tilt'), {
    triggerRender: true,
    persist: false,
  });
  assert.strictEqual(
    reloaded.els.statusText.textContent,
    'Setting queued — click Play, choose Demo 1–4, or drop a file to hear it'
  );

  // === Item 4: Symmetric physical units in visible readouts + concise bounce badges ===
  // 4A. pitch_shift_erb in Semitones mode
  assert.strictEqual(sw.state.pitchUnit, 'st');
  assert.strictEqual(sw.formatValue('pitch_shift_erb', 0), '0.0 st');
  assert.strictEqual(sw.formatValue('pitch_shift_erb', -0.002), '0.0 st');
  assert.strictEqual(sw.formatValue('pitch_shift_erb', 12), '+12.0 st (~+5.53 ear-bands)');
  assert.strictEqual(sw.formatValue('pitch_shift_erb', -2), '-2.0 st (~-0.86 ear-bands)');

  sw.setSliderModelValue(pitchRow, 12, false);
  sw.updateSliderDisplay(pitchRow);
  const pitchBtn = pitchRow.querySelector('.s-val');
  assert.strictEqual(pitchBtn.querySelector('.s-val-text').textContent, '+12.0 st (~+5.53 ear-bands)');
  assert(
    pitchBtn.title.includes('ERB ear-band shift'),
    `expected readout.title to preserve 'ERB ear-band shift', got: ${pitchBtn.title}`
  );

  // 4B. tone_body_tilt + INLINE_UNITS preservation
  assert.strictEqual(sw.formatValue('tone_body_tilt', 0), '0.00 Flat (0.0 dB)');
  assert.strictEqual(sw.formatValue('tone_body_tilt', 1), '+1.00 Bright (+6.0 dB)');
  assert.strictEqual(sw.formatValue('tone_body_tilt', -1), '-1.00 Dark (-6.0 dB)');
  assert.strictEqual(sw.formatValue('tone_body_tilt', -0.001), '-0.001 Dark (0.0 dB)');
  sw.setExtremePhysics(true, { notifyClamp: false });
  assert.strictEqual(sw.formatValue('tone_body_tilt', 5), '+5.00 Bright (+24.1 dB)');
  assert.strictEqual(sw.INLINE_UNITS.tone_body_tilt(0), 'Dark/Bright');
  assert.strictEqual(sw.INLINE_UNITS.tone_body_tilt(0.5), 'Bright');
  assert.strictEqual(sw.INLINE_UNITS.tone_body_tilt(-0.5), 'Dark');

  // 4C. clash_unified + extremePhysics cap + INLINE_UNITS preservation
  sw.setExtremePhysics(false, { notifyClamp: false });
  assert.strictEqual(sw.formatValue('clash_unified', 0), '0.00 Neutral');
  assert.strictEqual(sw.formatValue('clash_unified', 0.45), '+0.45 Clash (~31¢)');
  assert.strictEqual(sw.formatValue('clash_unified', -0.45), '-0.45 Smooth (~31¢)');
  assert.strictEqual(sw.formatValue('clash_unified', 6), '+6.00 Clash (~337¢)');
  sw.setExtremePhysics(true, { notifyClamp: false });
  assert.strictEqual(sw.formatValue('clash_unified', 20), '+20.00 Clash (~878¢)');
  sw.setExtremePhysics(false, { notifyClamp: false });
  assert.strictEqual(sw.INLINE_UNITS.clash_unified(0), 'Smooth/Clash');
  assert.strictEqual(sw.INLINE_UNITS.clash_unified(0.45), 'Clash');
  assert.strictEqual(sw.INLINE_UNITS.clash_unified(-0.45), 'Smooth');

  // 4D. Compact bounce lineage summaries strip parenthetical units
  for (const r of sw.sliderRows()) {
    sw.setSliderModelValue(r, Number(r.dataset.default || 0), false);
    sw.updateSliderDisplay(r);
  }
  sw.state.activePresetSlug = null;
  sw.state.activeRecipeSlug = null;
  sw.setSliderModelValue(tiltRow, 0.25, false);
  sw.updateSliderDisplay(tiltRow);
  sw.setSliderModelValue(clashRow, -0.5, false);
  sw.updateSliderDisplay(clashRow);
  const summaries = Array.from(sw.collectModifiedEditSummaries(false));
  assert.deepStrictEqual(summaries, ['Tilt +0.25 Bright', 'Chord -0.50 Smooth']);
  assert.strictEqual(
    sw.buildDescriptiveBounceLabel(false),
    'Sculpt (Tilt +0.25 Bright, Chord -0.50 Smooth)'
  );

  sw.setSliderModelValue(tiltRow, 0, false);
  sw.updateSliderDisplay(tiltRow);
  sw.setSliderModelValue(clashRow, 0, false);
  sw.updateSliderDisplay(clashRow);
  sw.setSliderModelValue(pitchRow, 2.0, false);
  sw.updateSliderDisplay(pitchRow);
  assert.deepStrictEqual(Array.from(sw.collectModifiedEditSummaries(false)), ['+2.0 st']);
  sw.setSliderModelValue(pitchRow, 0, false);
  sw.updateSliderDisplay(pitchRow);

  // === Item 5: Unified What Changed (null) disable guard across sub-1% stretch & buffer mismatch ===
  const EXPECTED_NULL_DISABLED_TITLE =
    'What Changed (Sculpted minus Original) requires Time Stretch = 1.00x (equal Wet and Dry lengths)';
  const EXPECTED_NULL_ENABLED_TITLE =
    'What Changed — subtracts Original from Sculpted so silence ("null") means zero change (Key: N)';

  sw.updateSlotUi('host', makeSlotPayload('host', 'demo:corner1_percussive'));
  sw.state.dryAudioBuffer = { duration: 1.0, length: 44100, sampleRate: 44100, numberOfChannels: 2, getChannelData: () => new Float32Array(44100) };
  sw.state.wetAudioBuffer = { duration: 1.0, length: 44100, sampleRate: 44100, numberOfChannels: 2, getChannelData: () => new Float32Array(44100) };
  sw.state.previewBlobUrl = 'webaudio:32f';
  sw.setSliderModelValue(stretchRow, 1.0, false);
  sw.updateActionButtonsState();

  assert.strictEqual(sw.isNullAuditionStretchMismatched(), false);
  assert.strictEqual(sw.els.abNullBtn.disabled, false);
  assert.strictEqual(sw.els.stickyAbNullBtn.disabled, false);
  assert.strictEqual(sw.els.abNullBtn.title, EXPECTED_NULL_ENABLED_TITLE);
  assert.strictEqual(sw.els.stickyAbNullBtn.title, EXPECTED_NULL_ENABLED_TITLE);

  // 1.0002 is within STRETCH_TOL (< 0.0004 - 1e-9) -> allowed
  sw.setSliderModelValue(stretchRow, 1.0002, true);
  assert.strictEqual(sw.isNullAuditionStretchMismatched(), false);

  // Sub-1% stretch values (1.0004, 1.008, 0.9996) MUST disable What Changed
  for (const subPct of [1.0004, 1.008, 0.9996]) {
    sw.setSliderModelValue(stretchRow, 1.0, false);
    sw.updateActionButtonsState();
    sw.setAbMode('null');
    assert.strictEqual(sw.state.abMode, 'null');

    sw.setSliderModelValue(stretchRow, subPct, true);
    sw.updateActionButtonsState();
    assert.strictEqual(sw.isNullAuditionStretchMismatched(), true, `expected mismatch at ${subPct}`);
    assert.strictEqual(sw.els.abNullBtn.disabled, true, `#ab-null-btn disabled at ${subPct}`);
    assert.strictEqual(sw.els.stickyAbNullBtn.disabled, true, `#sticky-ab-null-btn disabled at ${subPct}`);
    assert.strictEqual(sw.els.abNullBtn.title, EXPECTED_NULL_DISABLED_TITLE);
    assert.strictEqual(sw.els.stickyAbNullBtn.title, EXPECTED_NULL_DISABLED_TITLE);
    assert.strictEqual(sw.state.abMode, 'wet', `abMode must fall back to wet at ${subPct}`);

    // Direct setAbMode('null') refuses & falls back to 'wet'
    sw.setAbMode('null');
    assert.strictEqual(sw.state.abMode, 'wet');
    assert.strictEqual(sw.els.abWetBtn.classList.contains('active'), true);
    assert.strictEqual(sw.els.stickyAbWetBtn.classList.contains('active'), true);
    assert.strictEqual(sw.els.statusText.textContent, EXPECTED_NULL_DISABLED_TITLE);

    // Click handler on #ab-null-btn / #sticky-ab-null-btn preserves refusal message
    await sw.els.abNullBtn.click();
    assert.strictEqual(sw.state.abMode, 'wet');
    assert.strictEqual(sw.els.statusText.textContent, EXPECTED_NULL_DISABLED_TITLE);

    // 'n' / 'N' keydown ignored when mismatched
    fakeDocument.dispatchEvent({ type: 'keydown', key: 'n', shiftKey: false, metaKey: false, ctrlKey: false, altKey: false, preventDefault() {} });
    assert.strictEqual(sw.state.abMode, 'wet', `'n' must be ignored at ${subPct}`);
    fakeDocument.dispatchEvent({ type: 'keydown', key: 'N', shiftKey: false, metaKey: false, ctrlKey: false, altKey: false, preventDefault() {} });
    assert.strictEqual(sw.state.abMode, 'wet', `'N' must be ignored at ${subPct}`);
  }

  // Buffer duration delta > 0.02s AND <= 0.02s with sample-length delta > 1ms while time_stretch === 1.0
  sw.setSliderModelValue(stretchRow, 1.0, false);
  sw.state.wetAudioBuffer = { duration: 1.03, length: 45423, sampleRate: 44100, numberOfChannels: 2, getChannelData: () => new Float32Array(45423) };
  assert.strictEqual(sw.isNullAuditionStretchMismatched(), true, 'duration delta > 0.02s must mismatch');
  sw.updateActionButtonsState();
  assert.strictEqual(sw.els.abNullBtn.disabled, true);

  // Sub-20ms duration delta (5 ms = 220 samples > 44 samples tolerance at 44.1 kHz)
  sw.state.wetAudioBuffer = { duration: 1.005, length: 44320, sampleRate: 44100, numberOfChannels: 2, getChannelData: () => new Float32Array(44320) };
  assert.strictEqual(sw.isNullAuditionStretchMismatched(), true, 'sample-length delta > 1ms must mismatch even when duration delta <= 0.02s');
  sw.updateActionButtonsState();
  assert.strictEqual(sw.els.abNullBtn.disabled, true);
  sw.setAbMode('null');
  assert.strictEqual(sw.state.abMode, 'wet');
  fakeDocument.dispatchEvent({ type: 'keydown', key: 'n', shiftKey: false, metaKey: false, ctrlKey: false, altKey: false, preventDefault() {} });
  assert.strictEqual(sw.state.abMode, 'wet', `'n' must be ignored on buffer length mismatch`);

  // Within 1 ms sample tolerance (20 samples <= 44) -> enabled and 'n' switches to 'null'
  sw.state.wetAudioBuffer = { duration: 1.0004, length: 44120, sampleRate: 44100, numberOfChannels: 2, getChannelData: () => new Float32Array(44120) };
  assert.strictEqual(sw.isNullAuditionStretchMismatched(), false);
  sw.updateActionButtonsState();
  assert.strictEqual(sw.els.abNullBtn.disabled, false);
  fakeDocument.dispatchEvent({ type: 'keydown', key: 'n', shiftKey: false, metaKey: false, ctrlKey: false, altKey: false, preventDefault() {} });
  assert.strictEqual(sw.state.abMode, 'null');

  // fetchDryAudioBuffer decode completion immediately calls updateActionButtonsState()
  let nextDecodeBuf = { duration: 1.0, length: 44100, sampleRate: 44100, numberOfChannels: 2, getChannelData: () => new Float32Array(44100) };
  const decBoot = await bootFreshApp({
    customFetch: async (url) => {
      if (url.startsWith('/api/preview')) {
        return {
          ok: true,
          status: 200,
          headers: { get: (k) => (k === 'X-Output-Duration-Sec' ? '1.005' : k === 'X-Output-Peak-Dbfs' ? '-3.0' : k === 'X-Output-Rms-Dbfs' ? '-12.0' : null) },
          arrayBuffer: async () => new ArrayBuffer(16),
        };
      }
      return null;
    },
    customDecode: () => nextDecodeBuf,
  });
  const decSw = decBoot.sw;
  decSw.updateSlotUi('host', makeSlotPayload('host', 'demo:corner1_percussive'));
  decSw.state.wetAudioBuffer = { duration: 1.0, length: 44100, sampleRate: 44100, numberOfChannels: 2, getChannelData: () => new Float32Array(44100) };
  decSw.state.dryAudioBuffer = { duration: 1.0, length: 44100, sampleRate: 44100, numberOfChannels: 2, getChannelData: () => new Float32Array(44100) };
  decSw.state.previewBlobUrl = 'webaudio:32f';
  decSw.updateActionButtonsState();
  decSw.setAbMode('null');
  assert.strictEqual(decSw.state.abMode, 'null');
  assert.strictEqual(decSw.els.abNullBtn.disabled, false);

  // When fetchDryAudioBuffer resolves with a mismatched buffer, updateActionButtonsState() runs immediately
  nextDecodeBuf = { duration: 1.05, length: 46305, sampleRate: 44100, numberOfChannels: 2, getChannelData: () => new Float32Array(46305) };
  decSw.state.dryBufferUrl = '/api/original?slot=host&bit_depth=32&t=r23';
  await decSw.fetchDryAudioBuffer(decSw.state.dryBufferUrl);
  assert.strictEqual(decSw.els.abNullBtn.disabled, true, 'fetchDryAudioBuffer must call updateActionButtonsState() after decode');
  assert.strictEqual(decSw.els.stickyAbNullBtn.disabled, true);
  assert.strictEqual(decSw.state.abMode, 'wet');

  // Reset dry buffer to 1.0s and verify renderPreview() decodeAudioData calls updateActionButtonsState() immediately
  decSw.state.dryAudioBuffer = { duration: 1.0, length: 44100, sampleRate: 44100, numberOfChannels: 2, getChannelData: () => new Float32Array(44100) };
  decSw.state.wetAudioBuffer = { duration: 1.0, length: 44100, sampleRate: 44100, numberOfChannels: 2, getChannelData: () => new Float32Array(44100) };
  decSw.updateActionButtonsState();
  decSw.setAbMode('null');
  assert.strictEqual(decSw.state.abMode, 'null');

  // Hook statusText/mTonal to assert abNullBtn is already disabled right after wetAudioBuffer decode before post-telemetry render
  let disabledAtRenderTelemetry = null;
  const origMTonal = decSw.els.mTonal;
  let mTonalTxt = origMTonal.textContent;
  Object.defineProperty(origMTonal, 'textContent', {
    get() { return mTonalTxt; },
    set(v) {
      mTonalTxt = v;
      if (disabledAtRenderTelemetry === null) {
        disabledAtRenderTelemetry = decSw.els.abNullBtn.disabled;
      }
    },
  });
  nextDecodeBuf = { duration: 1.005, length: 44320, sampleRate: 44100, numberOfChannels: 2, getChannelData: () => new Float32Array(44320) };
  await decSw.renderPreview();
  assert.strictEqual(disabledAtRenderTelemetry, true, 'renderPreview must call updateActionButtonsState() immediately after state.wetAudioBuffer = decoded');
  assert.strictEqual(decSw.els.abNullBtn.disabled, true);
  assert.strictEqual(decSw.state.abMode, 'wet');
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
        "Web UI Round 23 Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

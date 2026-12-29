//! Black-box Round 32 acceptance and regression tests covering live and server Stage 4 sculpt-override warnings, deterministic undo-bounce focus restoration, and 14-key HTTP analyze anatomy parity.

#![warn(missing_docs)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[test]
fn round32_p08_dom_placement_contract() {
    let html = include_str!("../web/index.html");

    let nonlinear_start = html
        .find("id=\"chamber-nonlinear\"")
        .expect("#chamber-nonlinear in web/index.html");
    let nonlinear_end = html[nonlinear_start..]
        .find("</section>")
        .map(|i| nonlinear_start + i)
        .expect("closing </section> for #chamber-nonlinear");
    let nonlinear_block = &html[nonlinear_start..nonlinear_end];

    let details_start = nonlinear_block
        .find("id=\"per-layer-nl-details\"")
        .expect("#per-layer-nl-details inside #chamber-nonlinear");
    let details_close = nonlinear_block[details_start..]
        .find("</details>")
        .map(|i| details_start + i + "</details>".len())
        .expect("closing </details> for #per-layer-nl-details");

    let after_details = nonlinear_block[details_close..].trim();
    assert!(
        after_details.starts_with("<div id=\"sculpt-override-warn\""),
        "#sculpt-override-warn must appear immediately after </details> of #per-layer-nl-details, found:\n{after_details}"
    );
    assert!(
        !nonlinear_block[details_start..details_close].contains("id=\"sculpt-override-warn\""),
        "#sculpt-override-warn must not be nested inside #per-layer-nl-details"
    );

    let warn_end = after_details
        .find("</div>")
        .map(|i| i + "</div>".len())
        .expect("closing </div> for #sculpt-override-warn");
    let warn_tag = &after_details[..warn_end];
    for required_attr in ["class=\"s-warn\"", "hidden", "role=\"status\""] {
        assert!(
            warn_tag.contains(required_attr),
            "#sculpt-override-warn missing '{required_attr}': {warn_tag}"
        );
    }
}

#[test]
fn round32_p08_and_p16_web_ui_node_stdin_behavioral_tests() {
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
  if (sel === '[hidden]') return Boolean(el.hidden);
  if (sel.startsWith('.')) {
    const parts = sel.slice(1).split('.').filter(Boolean);
    return parts.every((c) => el.classList.contains(c));
  }
  if (sel.startsWith('#')) return el.id === sel.slice(1);
  return false;
}

const focusPolicy = { blurOnDisableOrHide: true };
let fakeDocumentRef = null;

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
    this._disabled = false;
    this._hidden = false;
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
  get disabled() { return this._disabled; }
  set disabled(v) {
    this._disabled = Boolean(v);
    if (
      focusPolicy.blurOnDisableOrHide &&
      this._disabled &&
      fakeDocumentRef &&
      fakeDocumentRef.activeElement === this
    ) {
      fakeDocumentRef.activeElement = fakeDocumentRef.body;
    }
  }
  get hidden() { return this._hidden; }
  set hidden(v) {
    this._hidden = Boolean(v);
    if (
      focusPolicy.blurOnDisableOrHide &&
      this._hidden &&
      fakeDocumentRef &&
      fakeDocumentRef.activeElement === this
    ) {
      fakeDocumentRef.activeElement = fakeDocumentRef.body;
    }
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
  focus() {
    if (fakeDocumentRef && !this._disabled && !this._hidden && !this.closest('[hidden]')) {
      fakeDocumentRef.activeElement = this;
    }
  }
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
const bodyOnlyParams = clone(baseDefaults);
bodyOnlyParams.macros.hit_punch = 0;
bodyOnlyParams.macros.dust_mix = 0;
const lofiParams = clone(baseDefaults);
lofiParams.nonlinear.warmth_drive = 1.8;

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
    { slug: '05_body_only', name: 'Body Only', description: 'Body solo', params: bodyOnlyParams },
    { slug: '09_dusty_lofi_cassette', name: 'Dusty Lo-Fi Cassette', description: 'Lo-Fi', params: lofiParams },
  ],
  chimera_recipes: [],
  ranges: null,
};

function makeHeaders(map = {}) {
  const lower = Object.fromEntries(Object.entries(map).map(([k, v]) => [k.toLowerCase(), String(v)]));
  return { get: (k) => lower[String(k).toLowerCase()] ?? null };
}

function makeSlot(id, extras = {}) {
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
    band_center_hz: Array.from({ length: 48 }, (_, i) => 50 + i * 200),
    band_center_erb: Array.from({ length: 48 }, (_, i) => 2 + i * 0.7),
    ...extras,
  };
}

async function bootApp(customFetch) {
  const byId = new Map();
  const sliderRows = [];
  const allClasses = new Map();
  const storage = new Map();
  const getEl = (id, tag = 'div') => {
    if (!byId.has(id)) byId.set(id, new FakeElement(tag, id));
    return byId.get(id);
  };

  getEl('auto-preview', 'input').checked = false;

  const bodyEl = new FakeElement('body', '');
  const fakeDocument = {
    body: bodyEl,
    activeElement: bodyEl,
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
  fakeDocumentRef = fakeDocument;

  // Build realistic DOM hierarchy for P08 (#chamber-nonlinear) & P16 (#panel-host, #panel-donor, #error-banner)
  const chamberNonlinear = getEl('chamber-nonlinear', 'section');
  chamberNonlinear.classList.add('panel', 'chamber-panel');
  bodyEl.appendChild(chamberNonlinear);
  const perLayerDetails = getEl('per-layer-nl-details', 'details');
  chamberNonlinear.appendChild(perLayerDetails);
  const hitsSqWarn = getEl('hits-squeeze-warn', 'div');
  hitsSqWarn.classList.add('s-warn');
  hitsSqWarn.hidden = true;
  perLayerDetails.appendChild(hitsSqWarn);
  const sculptOverrideWarn = getEl('sculpt-override-warn', 'div');
  sculptOverrideWarn.classList.add('s-warn');
  sculptOverrideWarn.hidden = true;
  chamberNonlinear.appendChild(sculptOverrideWarn);

  const bypassButtons = ['macros', 'nonlinear', 'psycho', 'chimera', 'output'].map((ch) => {
    const btn = getEl(`bypass-${ch}-btn`, 'button');
    btn.classList.add('chamber-bypass');
    btn.dataset.chamber = ch;
    if (ch === 'nonlinear') chamberNonlinear.appendChild(btn);
    return btn;
  });
  const resetNonlinearBtn = getEl('reset-nonlinear-btn', 'button');
  resetNonlinearBtn.classList.add('chamber-reset');
  resetNonlinearBtn.dataset.chamber = 'nonlinear';
  const mutateNonlinearBtn = getEl('mutate-nonlinear-btn', 'button');
  mutateNonlinearBtn.classList.add('chamber-mutate');
  mutateNonlinearBtn.dataset.chamber = 'nonlinear';

  const panelHost = getEl('panel-host', 'article');
  panelHost.classList.add('panel', 'slot-panel');
  bodyEl.appendChild(panelHost);
  const hostHead = new FakeElement('div', '');
  hostHead.classList.add('panel-head');
  panelHost.appendChild(hostHead);
  hostHead.appendChild(getEl('download-host-slot-btn', 'button'));
  hostHead.appendChild(getEl('host-undo-bounce-btn', 'button'));
  panelHost.appendChild(getEl('host-fixture', 'select'));
  panelHost.appendChild(getEl('host-load-btn', 'button'));

  const panelDonor = getEl('panel-donor', 'article');
  panelDonor.classList.add('panel', 'slot-panel');
  bodyEl.appendChild(panelDonor);
  const donorHead = new FakeElement('div', '');
  donorHead.classList.add('panel-head');
  panelDonor.appendChild(donorHead);
  donorHead.appendChild(getEl('download-donor-slot-btn', 'button'));
  donorHead.appendChild(getEl('donor-undo-bounce-btn', 'button'));
  const donorSlotBody = getEl('donor-slot-body', 'div');
  donorSlotBody.classList.add('slot-body');
  panelDonor.appendChild(donorSlotBody);
  donorSlotBody.appendChild(getEl('donor-fixture', 'select'));
  donorSlotBody.appendChild(getEl('donor-load-btn', 'button'));

  const errorBanner = getEl('error-banner', 'div');
  errorBanner.hidden = true;
  bodyEl.appendChild(errorBanner);
  errorBanner.appendChild(getEl('error-msg', 'div'));
  errorBanner.appendChild(getEl('error-retry-btn', 'button'));
  errorBanner.appendChild(getEl('error-dismiss-btn', 'button'));
  errorBanner.appendChild(getEl('error-load-demo-btn', 'button'));

  bodyEl.appendChild(getEl('bounce-host-btn', 'button'));
  bodyEl.appendChild(getEl('bounce-donor-btn', 'button'));
  bodyEl.appendChild(getEl('undo-bounce-btn', 'button'));
  bodyEl.appendChild(getEl('render-preview-btn', 'button'));
  bodyEl.appendChild(getEl('sticky-play-btn', 'button'));
  bodyEl.appendChild(getEl('ab-dry-btn', 'button'));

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

    if (grp === 'nonlinear') {
      chamberNonlinear.appendChild(row);
    } else {
      bodyEl.appendChild(row);
    }
    sliderRows.push(row);
  }

  allClasses.set('.slider-row', sliderRows);
  allClasses.set('.solo-btn', []);
  allClasses.set('.mute-btn', []);
  allClasses.set('.layer-chip', []);
  allClasses.set('.chamber-bypass', bypassButtons);
  allClasses.set('.chamber-reset', [resetNonlinearBtn]);
  allClasses.set('.chamber-mutate', [mutateNonlinearBtn]);
  allClasses.set('.lock-pin', []);
  allClasses.set('.preset-btn', []);
  allClasses.set('.ab-toggle', []);
  allClasses.set('.quick-corner-btn', []);
  allClasses.set('[data-canvas-view]', []);
  allClasses.set('[data-scale-mode]', []);

  const fetchHandler = async (url, init) => {
    if (customFetch) {
      const handled = await customFetch(url, init);
      if (handled) return handled;
    }
    if (url === '/api/presets') return { ok: true, status: 200, headers: makeHeaders(), json: async () => defaultPresetsPayload };
    if (url === '/api/fixtures') return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({ fixtures: [], exports: [] }) };
    if (url === '/api/slots') return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({ slots: [] }) };
    if (url.startsWith('/api/patch')) return { ok: true, status: 200, headers: makeHeaders({ 'X-Active-Patch-Version': '0' }), json: async () => baseDefaults };
    return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({}), arrayBuffer: async () => new ArrayBuffer(64) };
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
    Date, Math, Number, String, Boolean, Array, Object, JSON, Set, Map, Promise, Error, Float32Array, Uint8Array, BigInt,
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
      setMode, applyChamberBypassUi, applySculptParams,
      updateGatedSliderStates, updateAllSliderDisplays, updateActionButtonsState,
      updateSlotUi, renderPreview, undoBounce, resetChamber, resetAllParameters,
      restoreFullSnapshotObj, mutateParameters, setExtremePhysics, syncSliderChange,
      __initPromise: init(),
    };\n})();`
  );

  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;
  return { sw, fakeDocument };
}

function setParam(sw, param, val, { optionalActive = true } = {}) {
  const row = sw.sliderRows().find((r) => r.dataset.param === param);
  assert(row, `missing slider row ${param}`);
  const inp = row.querySelector('input[type="range"]');
  if (row.dataset.optional === 'true') {
    row.dataset.overrideActive = optionalActive ? 'true' : 'false';
  }
  inp.value = String(val);
  row.dataset.exactModelVal = String(val);
  sw.updateAllSliderDisplays();
  return { row, inp };
}

(async () => {
  // =========================================================================
  // PART 1: P08 — Live 0% FX Mix Override Warnings & X-Sculpt-Warnings Surface
  // =========================================================================
  {
    let nextPreviewHeaders = {};
    const { sw, fakeDocument } = await bootApp(async (url) => {
      if (url === '/api/preview') {
        return {
          ok: true,
          status: 200,
          headers: makeHeaders({
            'X-Render-Ms': '12',
            'X-Output-Duration-Sec': '1.0',
            'X-Output-Peak-Dbfs': '-3.0',
            'X-Output-Rms-Dbfs': '-12.0',
            ...nextPreviewHeaders,
          }),
          arrayBuffer: async () => new ArrayBuffer(64),
        };
      }
      return null;
    });

    sw.state.host = makeSlot('host');
    assert(sw.els.sculptOverrideWarn, 'els.sculptOverrideWarn must be wired');
    assert(Array.isArray(sw.state.serverSculptWarnings), 'state.serverSculptWarnings must initialize to []');
    assert.strictEqual(sw.els.sculptOverrideWarn.hidden, true, 'warn banner starts hidden');

    // 1a. Body Warmth & Body Squeeze at Body FX Mix = 0%
    setParam(sw, 'tonal_nonlinear', 0);
    setParam(sw, 'body_warmth', 1.2);
    assert.strictEqual(sw.els.sculptOverrideWarn.hidden, false);
    assert(sw.els.sculptOverrideWarn.textContent.includes('Body Warmth Override'));

    setParam(sw, 'body_warmth', 0, { optionalActive: false });
    setParam(sw, 'squeeze_ratio', 2.5);
    setParam(sw, 'body_squeeze', 0.4);
    assert.strictEqual(sw.els.sculptOverrideWarn.hidden, false);
    assert(sw.els.sculptOverrideWarn.textContent.includes('Body Squeeze Override'));

    // Squeeze Ratio = 1.0 suppresses live Body Squeeze 0% FX Mix notice
    setParam(sw, 'squeeze_ratio', 1.0);
    assert.strictEqual(sw.els.sculptOverrideWarn.hidden, true, 'squeezeRatio <= 1.0 suppresses body squeeze notice');
    setParam(sw, 'body_squeeze', 0, { optionalActive: false });
    setParam(sw, 'tonal_nonlinear', 1);
    setParam(sw, 'squeeze_ratio', 2.5);

    // 1b. Hits Warmth & Hits Squeeze at Hits FX Mix = 0% (respecting Keep Drum Snap)
    setParam(sw, 'transient_nonlinear', 0);
    sw.els.preserveTransientCrest.checked = true;
    setParam(sw, 'hits_warmth', 0.9);
    assert.strictEqual(sw.els.sculptOverrideWarn.hidden, false);
    assert(sw.els.sculptOverrideWarn.textContent.includes('Hits Warmth Override'));

    setParam(sw, 'hits_warmth', 0, { optionalActive: false });
    setParam(sw, 'hits_squeeze', 0.5);
    assert.strictEqual(
      sw.els.sculptOverrideWarn.hidden,
      true,
      'Keep Drum Snap = true must suppress Hits Squeeze 0% FX Mix notice (#hits-squeeze-warn covers it)'
    );

    sw.els.preserveTransientCrest.checked = false;
    sw.updateGatedSliderStates();
    assert.strictEqual(sw.els.sculptOverrideWarn.hidden, false);
    assert(sw.els.sculptOverrideWarn.textContent.includes('Hits Squeeze Override'));

    setParam(sw, 'squeeze_ratio', 1.0);
    assert.strictEqual(sw.els.sculptOverrideWarn.hidden, true, 'squeezeRatio <= 1.0 suppresses hits squeeze notice');
    setParam(sw, 'hits_squeeze', 0, { optionalActive: false });
    setParam(sw, 'transient_nonlinear', 1);
    setParam(sw, 'squeeze_ratio', 2.5);

    // 1c. Dust Warmth & Dust Squeeze at Dust FX Mix = 0%
    setParam(sw, 'dust_nonlinear', 0);
    setParam(sw, 'dust_warmth', 1.1);
    assert.strictEqual(sw.els.sculptOverrideWarn.hidden, false);
    assert(sw.els.sculptOverrideWarn.textContent.includes('Dust Warmth Override'));

    setParam(sw, 'dust_warmth', 0, { optionalActive: false });
    setParam(sw, 'dust_squeeze', 0.6);
    assert.strictEqual(sw.els.sculptOverrideWarn.hidden, false);
    assert(sw.els.sculptOverrideWarn.textContent.includes('Dust Squeeze Override'));

    setParam(sw, 'squeeze_ratio', 1.0);
    assert.strictEqual(sw.els.sculptOverrideWarn.hidden, true, 'squeezeRatio <= 1.0 suppresses dust squeeze notice');

    // 1d. Bypassing Stage 4 suppresses live 0% FX Mix warnings
    setParam(sw, 'squeeze_ratio', 2.5);
    assert.strictEqual(sw.els.sculptOverrideWarn.hidden, false);
    sw.applyChamberBypassUi('nonlinear', true);
    assert.strictEqual(sw.els.sculptOverrideWarn.hidden, true, 'bypassed.nonlinear suppresses live notices');
    sw.applyChamberBypassUi('nonlinear', false);
    assert.strictEqual(sw.els.sculptOverrideWarn.hidden, false);

    // 1e. Clearing state.serverSculptWarnings across all state-change paths
    const assertClearedBy = async (label, fn) => {
      sw.state.serverSculptWarnings = ['Server warning stale check'];
      await fn();
      assert.strictEqual(
        sw.state.serverSculptWarnings.length,
        0,
        `expected state.serverSculptWarnings cleared on ${label}`
      );
    };

    const tiltRow = sw.sliderRows().find((r) => r.dataset.param === 'tone_body_tilt');
    await assertClearedBy('slider input', () => {
      tiltRow.querySelector('input[type="range"]').value = '0.25';
      tiltRow.querySelector('input[type="range"]').dispatchEvent({ type: 'input' });
    });
    await assertClearedBy('preserveTransientCrest checkbox', () => {
      sw.els.preserveTransientCrest.checked = true;
      sw.els.preserveTransientCrest.dispatchEvent({ type: 'change' });
    });
    await assertClearedBy('uncheckKeepDrumSnapBtn click', () => sw.els.uncheckKeepDrumSnapBtn.click());
    await assertClearedBy('subMonoFold checkbox', () => {
      sw.els.subMonoFold.checked = true;
      sw.els.subMonoFold.dispatchEvent({ type: 'change' });
    });
    await assertClearedBy('bypassCeiling checkbox', () => {
      sw.els.bypassCeiling.checked = true;
      sw.els.bypassCeiling.dispatchEvent({ type: 'change' });
    });
    await assertClearedBy('chimeraAlignment change', () => {
      sw.els.chimeraAlignment.value = 'stretch';
      sw.els.chimeraAlignment.dispatchEvent({ type: 'change' });
    });
    await assertClearedBy('setExtremePhysics', () => sw.setExtremePhysics(true));
    await assertClearedBy('extremeCheck change', () => {
      sw.els.extremeCheck.checked = false;
      sw.els.extremeCheck.dispatchEvent({ type: 'change' });
    });
    await assertClearedBy('setMode', () => sw.setMode('chimera'));
    sw.setMode('single');
    await assertClearedBy('chamber bypass button', () => {
      fakeDocument.querySelector('.chamber-bypass[data-chamber="nonlinear"]').click();
    });
    sw.applyChamberBypassUi('nonlinear', false);

    const normalPresetBtn = sw.els.presetButtons.querySelectorAll('.preset-btn')
      .find((b) => b.dataset.slug === '09_dusty_lofi_cassette');
    assert(normalPresetBtn, 'expected 09_dusty_lofi_cassette preset button');
    await assertClearedBy('normal preset button', () => normalPresetBtn.click());

    const soloPresetBtn = sw.els.soloPresetButtons.querySelectorAll('.preset-btn')
      .find((b) => b.dataset.slug === '05_body_only');
    assert(soloPresetBtn, 'expected 05_body_only solo preset button');
    await assertClearedBy('solo preset button', () => soloPresetBtn.click());

    await assertClearedBy('resetChamber', () => sw.resetChamber('nonlinear'));
    await assertClearedBy('mutateParameters', () => sw.mutateParameters('nonlinear'));
    await assertClearedBy('restoreFullSnapshotObj', () => sw.restoreFullSnapshotObj({ params: clone(baseDefaults) }));
    await assertClearedBy('resetAllParameters', () => sw.resetAllParameters(true));

    // 1f. renderPreview() parses X-Sculpt-Warnings, deduplicates against #squeeze-ratio-warn / #hits-squeeze-warn & live notices, and formats status
    sw.resetAllParameters(false);
    setParam(sw, 'tonal_nonlinear', 0);
    setParam(sw, 'body_warmth', 1.0);
    setParam(sw, 'squeeze_amount', 0.5);
    setParam(sw, 'squeeze_ratio', 1.0);
    sw.els.preserveTransientCrest.checked = true;
    setParam(sw, 'hits_squeeze', 0.4);
    sw.updateGatedSliderStates();
    assert.strictEqual(sw.els.squeezeRatioWarn.hidden, false);
    assert.strictEqual(sw.els.hitsSqueezeWarn.hidden, false);

    nextPreviewHeaders = {
      'X-Sculpt-Warnings': [
        'Per-Band Squeeze > 0 has no effect when Squeeze Ratio is 1.0:1 (pass --squeeze-ratio > 1.0, default 2.5)',
        'Hits Squeeze Override (--hits-squeeze) is bypassed while Keep Drum Snap (--bypass-hits-squeeze) is enabled; pass --no-bypass-hits-squeeze or uncheck Keep Drum Snap',
        'Body Warmth Override (--body-warmth) > 0 overrides Body FX Mix (--body-fx) = 0; clear Body Warmth Override for dry Body',
        'Extra server sculpt notice',
      ].join(' | '),
    };
    await sw.renderPreview();
    assert.strictEqual(sw.state.serverSculptWarnings.length, 4);
    assert.strictEqual(
      sw.els.statusText.textContent,
      'Preview ready — Note: Per-Band Squeeze > 0 has no effect when Squeeze Ratio is 1.0:1 (pass --squeeze-ratio > 1.0, default 2.5)'
    );
    assert.strictEqual(sw.els.sculptOverrideWarn.hidden, false);
    const warnTxt = sw.els.sculptOverrideWarn.textContent;
    assert(warnTxt.includes('Extra server sculpt notice'), `expected extra server notice in '${warnTxt}'`);
    assert(!warnTxt.includes('Squeeze Ratio is 1.0:1'), `must not duplicate #squeeze-ratio-warn in '${warnTxt}'`);
    assert(!warnTxt.includes('bypassed while Keep Drum Snap'), `must not duplicate #hits-squeeze-warn in '${warnTxt}'`);
    assert(!warnTxt.includes('--body-warmth'), `must not duplicate server Body Warmth Override in '${warnTxt}'`);
    assert.strictEqual(warnTxt.split(' · ').length, 2, `expected 1 live notice + 1 extra server notice in '${warnTxt}'`);

    // 1g. Clean render (no X-Sculpt-Warnings header) keeps exact "Preview ready"
    sw.resetAllParameters(false);
    nextPreviewHeaders = {};
    await sw.renderPreview();
    assert.strictEqual(sw.state.serverSculptWarnings.length, 0);
    assert.strictEqual(sw.els.sculptOverrideWarn.hidden, true);
    assert.strictEqual(sw.els.statusText.textContent, 'Preview ready');
  }

  // =========================================================================
  // PART 2: P16 — Deterministic Keyboard Focus Restoration for Undo Bounce
  // =========================================================================
  {
    let undoQueue = [];
    let duringPreviewHook = null;

    const { sw, fakeDocument } = await bootApp(async (url) => {
      if (url === '/api/undo-bounce') {
        const next = undoQueue.shift();
        assert(next, 'unexpected /api/undo-bounce call');
        return next;
      }
      if (url === '/api/preview') {
        if (duringPreviewHook) duringPreviewHook();
        return {
          ok: true,
          status: 200,
          headers: makeHeaders({
            'X-Render-Ms': '5',
            'X-Output-Duration-Sec': '1.0',
            'X-Output-Peak-Dbfs': '-3.0',
            'X-Output-Rms-Dbfs': '-12.0',
          }),
          arrayBuffer: async () => new ArrayBuffer(64),
        };
      }
      return null;
    });

    const resetUndoTestState = ({ hostDepth = 0, donorDepth = 0, mode = 'single', hasHost = true, hasDonor = false } = {}) => {
      sw.els.autoPreview.checked = false;
      sw.state.host = hasHost ? makeSlot('host', { can_undo: hostDepth > 0, undo_depth: hostDepth }) : null;
      sw.state.donor = hasDonor ? makeSlot('donor', { can_undo: donorDepth > 0, undo_depth: donorDepth }) : null;
      sw.setMode(mode);
      sw.state.bounceUndoHistory = {
        host: Array.from({ length: hostDepth }, () => ({ didReset: false, prevSnap: null, wasSingleMode: false })),
        donor: Array.from({ length: donorDepth }, () => ({ didReset: false, prevSnap: null, wasSingleMode: false })),
      };
      sw.state.bounceOrderStack = [
        ...Array.from({ length: hostDepth }, () => 'host'),
        ...Array.from({ length: donorDepth }, () => 'donor'),
      ];
      sw.updateActionButtonsState();
    };

    // 2a. 2/3 -> 1/3 keeps focus on #host-undo-bounce-btn even when browser auto-blurs disabled button to body
    focusPolicy.blurOnDisableOrHide = true;
    resetUndoTestState({ hostDepth: 2, mode: 'single' });
    sw.els.hostUndoBounceBtn.focus();
    assert.strictEqual(fakeDocument.activeElement, sw.els.hostUndoBounceBtn);
    undoQueue.push({
      ok: true,
      status: 200,
      headers: makeHeaders(),
      json: async () => makeSlot('host', { can_undo: true, undo_depth: 1 }),
    });
    await sw.undoBounce('host');
    assert.strictEqual(sw.els.hostUndoBounceBtn.textContent, 'Undo A (1/3)');
    assert.strictEqual(
      fakeDocument.activeElement,
      sw.els.hostUndoBounceBtn,
      '2/3 -> 1/3 must restore focus onto #host-undo-bounce-btn after busy disable'
    );

    // 2b. 2/3 -> 1/3 on #donor-undo-bounce-btn in Single mode (where #panel-donor has .is-collapsed) keeps focus!
    resetUndoTestState({ hostDepth: 0, donorDepth: 2, mode: 'single', hasHost: true, hasDonor: true });
    assert(fakeDocument.getElementById('panel-donor').classList.contains('is-collapsed'));
    sw.els.donorUndoBounceBtn.focus();
    assert.strictEqual(fakeDocument.activeElement, sw.els.donorUndoBounceBtn);
    undoQueue.push({
      ok: true,
      status: 200,
      headers: makeHeaders(),
      json: async () => makeSlot('donor', { can_undo: true, undo_depth: 1 }),
    });
    await sw.undoBounce('donor');
    assert.strictEqual(sw.els.donorUndoBounceBtn.textContent, 'Undo B (1/3)');
    assert.strictEqual(
      fakeDocument.activeElement,
      sw.els.donorUndoBounceBtn,
      '2/3 -> 1/3 on #donor-undo-bounce-btn must keep focus even when #panel-donor is collapsed'
    );

    // 2c. #host-undo-bounce-btn 1/3 -> 0/3 fallback chain:
    // Case 1: Host still loaded (undo_depth: 0) -> lands on #bounce-host-btn
    resetUndoTestState({ hostDepth: 1, mode: 'single' });
    sw.els.hostUndoBounceBtn.focus();
    undoQueue.push({
      ok: true,
      status: 200,
      headers: makeHeaders(),
      json: async () => makeSlot('host', { can_undo: false, undo_depth: 0 }),
    });
    await sw.undoBounce('host');
    assert.strictEqual(fakeDocument.activeElement, sw.els.bounceHostBtn);

    // Case 2: Host cleared -> #bounce-host-btn disabled & #download-host-slot-btn hidden -> lands on #host-fixture
    resetUndoTestState({ hostDepth: 1, mode: 'single' });
    sw.els.hostUndoBounceBtn.focus();
    undoQueue.push({
      ok: true,
      status: 200,
      headers: makeHeaders(),
      json: async () => ({ cleared: true, loaded: false }),
    });
    await sw.undoBounce('host');
    assert.strictEqual(fakeDocument.activeElement, sw.els.hostFixture);

    // Case 3: Host cleared and #host-fixture + #host-load-btn disabled -> falls through to #render-preview-btn
    resetUndoTestState({ hostDepth: 1, mode: 'single' });
    sw.els.hostFixture.disabled = true;
    sw.els.hostLoadBtn.disabled = true;
    sw.els.hostUndoBounceBtn.focus();
    undoQueue.push({
      ok: true,
      status: 200,
      headers: makeHeaders(),
      json: async () => ({ cleared: true, loaded: false }),
    });
    await sw.undoBounce('host');
    assert.strictEqual(fakeDocument.activeElement, sw.els.renderPreviewBtn);
    sw.els.hostFixture.disabled = false;
    sw.els.hostLoadBtn.disabled = false;

    // 2d. #donor-undo-bounce-btn 1/3 -> 0/3 fallback chain:
    // Case 1: Donor remains loaded in Chimera mode -> lands on #bounce-donor-btn
    resetUndoTestState({ hostDepth: 0, donorDepth: 1, mode: 'chimera', hasHost: true, hasDonor: true });
    sw.els.donorUndoBounceBtn.focus();
    undoQueue.push({
      ok: true,
      status: 200,
      headers: makeHeaders(),
      json: async () => makeSlot('donor', { can_undo: false, undo_depth: 0 }),
    });
    await sw.undoBounce('donor');
    assert.strictEqual(fakeDocument.activeElement, sw.els.bounceDonorBtn);

    // Case 2: Donor cleared in Chimera mode (no collapse) -> #bounce-donor-btn disabled & #download-donor-slot-btn hidden -> lands on #donor-fixture
    resetUndoTestState({ hostDepth: 0, donorDepth: 1, mode: 'chimera', hasHost: true, hasDonor: true });
    sw.els.donorUndoBounceBtn.focus();
    undoQueue.push({
      ok: true,
      status: 200,
      headers: makeHeaders(),
      json: async () => ({ cleared: true, loaded: false }),
    });
    await sw.undoBounce('donor');
    assert.strictEqual(fakeDocument.activeElement, sw.els.donorFixture);

    // Case 3a: Donor cleared AND wasSingleMode collapses #panel-donor with Host loaded -> lands on #bounce-donor-btn (readyToRender is true in Single mode)
    resetUndoTestState({ hostDepth: 0, donorDepth: 1, mode: 'chimera', hasHost: true, hasDonor: true });
    sw.state.bounceUndoHistory.donor[0].wasSingleMode = true;
    sw.els.donorUndoBounceBtn.focus();
    undoQueue.push({
      ok: true,
      status: 200,
      headers: makeHeaders(),
      json: async () => ({ cleared: true, loaded: false }),
    });
    await sw.undoBounce('donor');
    assert(fakeDocument.getElementById('panel-donor').classList.contains('is-collapsed'));
    assert.strictEqual(
      fakeDocument.activeElement?.id,
      'bounce-donor-btn',
      'collapsed donor undo with loaded host lands on #bounce-donor-btn'
    );

    // Case 3b: Donor cleared AND wasSingleMode collapses #panel-donor when Host is unloaded -> skips collapsed .slot-body (#donor-fixture, #donor-load-btn) -> lands on #host-fixture
    resetUndoTestState({ hostDepth: 0, donorDepth: 1, mode: 'chimera', hasHost: false, hasDonor: true });
    sw.state.bounceUndoHistory.donor[0].wasSingleMode = true;
    sw.els.donorUndoBounceBtn.focus();
    undoQueue.push({
      ok: true,
      status: 200,
      headers: makeHeaders(),
      json: async () => ({ cleared: true, loaded: false }),
    });
    await sw.undoBounce('donor');
    assert(fakeDocument.getElementById('panel-donor').classList.contains('is-collapsed'));
    assert.strictEqual(
      fakeDocument.activeElement?.id,
      'host-fixture',
      'collapsed .slot-body must skip #donor-fixture/#donor-load-btn and land on #host-fixture'
    );

    // 2e. #undo-bounce-btn behavior:
    // Case 1: Host undo empties while Donor still has 1/3 -> #undo-bounce-btn switches to "Undo Donor (1/3)" and keeps focus!
    resetUndoTestState({ hostDepth: 1, donorDepth: 1, mode: 'chimera', hasHost: true, hasDonor: true });
    sw.state.bounceOrderStack = ['donor', 'host'];
    sw.els.undoBounceBtn.focus();
    undoQueue.push({
      ok: true,
      status: 200,
      headers: makeHeaders(),
      json: async () => makeSlot('host', { can_undo: false, undo_depth: 0 }),
    });
    await sw.undoBounce();
    assert.strictEqual(sw.els.undoBounceBtn.textContent, 'Undo Donor (1/3)');
    assert.strictEqual(fakeDocument.activeElement?.id, 'undo-bounce-btn');

    // Case 2: Single host 1/3 -> 0/3 keeping host audio -> lands on #bounce-host-btn
    resetUndoTestState({ hostDepth: 1, donorDepth: 0, mode: 'single', hasHost: true, hasDonor: false });
    sw.els.undoBounceBtn.focus();
    undoQueue.push({
      ok: true,
      status: 200,
      headers: makeHeaders(),
      json: async () => makeSlot('host', { can_undo: false, undo_depth: 0 }),
    });
    await sw.undoBounce();
    assert.strictEqual(fakeDocument.activeElement, sw.els.bounceHostBtn);

    // Case 3: Single host 1/3 -> 0/3 cleared host -> lands on #render-preview-btn
    resetUndoTestState({ hostDepth: 1, donorDepth: 0, mode: 'single', hasHost: true, hasDonor: false });
    sw.els.undoBounceBtn.focus();
    undoQueue.push({
      ok: true,
      status: 200,
      headers: makeHeaders(),
      json: async () => ({ cleared: true, loaded: false }),
    });
    await sw.undoBounce();
    assert.strictEqual(fakeDocument.activeElement, sw.els.renderPreviewBtn);

    // 2f. Error banner focus is NOT stolen when undoBounce fails and user/handler focuses #error-retry-btn
    resetUndoTestState({ hostDepth: 1, mode: 'single' });
    sw.els.hostUndoBounceBtn.focus();
    undoQueue.push({
      ok: false,
      status: 500,
      headers: makeHeaders(),
      json: async () => {
        sw.els.errorBanner.hidden = false;
        sw.els.errorRetryBtn.hidden = false;
        sw.els.errorRetryBtn.focus();
        return { error: 'boom' };
      },
    });
    await sw.undoBounce('host');
    assert.strictEqual(
      fakeDocument.activeElement,
      sw.els.errorRetryBtn,
      '#error-banner retry button focus must not be stolen by undoBounce finally'
    );
    sw.els.errorBanner.hidden = true;

    // 2g. Intentional focus moved during await renderPreview() is NOT stolen
    resetUndoTestState({ hostDepth: 2, mode: 'single' });
    sw.els.autoPreview.checked = true;
    sw.els.hostUndoBounceBtn.focus();
    undoQueue.push({
      ok: true,
      status: 200,
      headers: makeHeaders(),
      json: async () => makeSlot('host', { can_undo: true, undo_depth: 1 }),
    });
    duringPreviewHook = () => {
      sw.els.abDryBtn.disabled = false;
      sw.els.abDryBtn.focus();
    };
    await sw.undoBounce('host');
    duringPreviewHook = null;
    assert.strictEqual(
      fakeDocument.activeElement,
      sw.els.abDryBtn,
      'intentional focus moved during await renderPreview() must not be stolen'
    );

    // 2h. updateActionButtonsState() when !state.slotMutationBusy moves focus off hiding/disabling undo buttons
    for (const [btnName, setupFn, expectedFallback] of [
      [
        '#host-undo-bounce-btn',
        () => {
          resetUndoTestState({ hostDepth: 1, mode: 'single' });
          sw.els.hostUndoBounceBtn.focus();
          sw.state.host.undo_depth = 0;
          sw.state.host.can_undo = false;
        },
        () => sw.els.bounceHostBtn,
      ],
      [
        '#donor-undo-bounce-btn',
        () => {
          resetUndoTestState({ hostDepth: 0, donorDepth: 1, mode: 'chimera', hasHost: true, hasDonor: true });
          sw.els.donorUndoBounceBtn.focus();
          sw.state.donor.undo_depth = 0;
          sw.state.donor.can_undo = false;
        },
        () => sw.els.bounceDonorBtn,
      ],
      [
        '#undo-bounce-btn',
        () => {
          resetUndoTestState({ hostDepth: 1, mode: 'single' });
          sw.els.undoBounceBtn.focus();
          sw.state.host.undo_depth = 0;
          sw.state.host.can_undo = false;
          sw.state.bounceOrderStack = [];
        },
        () => sw.els.bounceHostBtn,
      ],
    ]) {
      focusPolicy.blurOnDisableOrHide = false;
      setupFn();
      sw.state.slotMutationBusy = false;
      sw.updateActionButtonsState();
      assert.strictEqual(
        fakeDocument.activeElement,
        expectedFallback(),
        `updateActionButtonsState() must move focus off ${btnName} when !slotMutationBusy`
      );
      focusPolicy.blurOnDisableOrHide = true;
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
        "Web UI Round 32 Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

#[cfg(feature = "workbench")]
mod workbench_round32_http_tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use sacredwaves_core::presets::builtin_presets;
    use sacredwaves_core::workbench_server::serve_workbench_with_hook;
    use sacredwaves_core::SculptParams;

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

    fn post_json(addr: SocketAddr, path: &str, body: &str) -> (String, Vec<u8>) {
        let mut client = TcpStream::connect(addr).unwrap();
        let _ = client.set_read_timeout(Some(Duration::from_secs(30)));
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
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

    fn find_header<'a>(hdrs: &'a str, name: &str) -> Option<&'a str> {
        let target = name.to_ascii_lowercase();
        for line in hdrs.lines().skip(1) {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().to_ascii_lowercase() == target {
                    return Some(v.trim());
                }
            }
        }
        None
    }

    fn opt_f64_json(v: Option<f64>) -> String {
        match v {
            Some(n) => format!("{n}"),
            None => "null".to_string(),
        }
    }

    fn sculpt_params_to_json(p: &SculptParams) -> String {
        format!(
            concat!(
                "{{",
                "\"extreme_physics\":{},",
                "\"output_gain_db\":{},",
                "\"bypass_ceiling\":{},",
                "\"macros\":{{",
                "\"pitch_shift_erb\":{},",
                "\"pitch_shift_semitones\":{},",
                "\"dispersion_stretch\":{},",
                "\"time_stretch\":{},",
                "\"tone_body_tilt\":{},",
                "\"micro_drift_scale\":{},",
                "\"hit_punch\":{},",
                "\"tonal_mix\":{},",
                "\"dust_mix\":{},",
                "\"sub_lock\":{},",
                "\"blend_clash\":{}",
                "}},",
                "\"nonlinear\":{{",
                "\"squeeze_amount\":{},",
                "\"squeeze_ratio\":{},",
                "\"warmth_drive\":{},",
                "\"warmth_asymmetry\":{},",
                "\"fracture_steps\":{},",
                "\"transient_duck_tonal\":{},",
                "\"tonal_excite_dust\":{},",
                "\"tonal_nonlinear\":{},",
                "\"transient_nonlinear\":{},",
                "\"dust_nonlinear\":{},",
                "\"duck_dust\":{},",
                "\"duck_release_ms\":{},",
                "\"preserve_transient_crest\":{},",
                "\"body_squeeze\":{},",
                "\"hits_squeeze\":{},",
                "\"dust_squeeze\":{},",
                "\"body_warmth\":{},",
                "\"hits_warmth\":{},",
                "\"dust_warmth\":{}",
                "}},",
                "\"psycho\":{{",
                "\"dissonance_gravity\":{},",
                "\"roughness_boost\":{},",
                "\"sub_clean_cutoff_hz\":{},",
                "\"sub_clean_strength\":{},",
                "\"missing_fundamental\":{},",
                "\"sub_mono_fold\":{}",
                "}}",
                "}}"
            ),
            p.extreme_physics,
            p.output_gain_db,
            p.bypass_ceiling,
            p.macros.pitch_shift_erb,
            p.macros.pitch_shift_semitones,
            p.macros.dispersion_stretch,
            p.macros.time_stretch,
            p.macros.tone_body_tilt,
            p.macros.micro_drift_scale,
            p.macros.hit_punch,
            p.macros.tonal_mix,
            p.macros.dust_mix,
            p.macros.sub_lock,
            p.macros.blend_clash,
            p.nonlinear.squeeze_amount,
            p.nonlinear.squeeze_ratio,
            p.nonlinear.warmth_drive,
            p.nonlinear.warmth_asymmetry,
            p.nonlinear.fracture_steps,
            p.nonlinear.transient_duck_tonal,
            p.nonlinear.tonal_excite_dust,
            p.nonlinear.tonal_nonlinear,
            p.nonlinear.transient_nonlinear,
            p.nonlinear.dust_nonlinear,
            p.nonlinear.duck_dust,
            p.nonlinear.duck_release_ms,
            p.nonlinear.preserve_transient_crest,
            opt_f64_json(p.nonlinear.body_squeeze),
            opt_f64_json(p.nonlinear.hits_squeeze),
            opt_f64_json(p.nonlinear.dust_squeeze),
            opt_f64_json(p.nonlinear.body_warmth),
            opt_f64_json(p.nonlinear.hits_warmth),
            opt_f64_json(p.nonlinear.dust_warmth),
            p.psycho.dissonance_gravity,
            p.psycho.roughness_boost,
            p.psycho.sub_clean_cutoff_hz,
            p.psycho.sub_clean_strength,
            p.psycho.missing_fundamental,
            p.psycho.sub_mono_fold,
        )
    }

    #[test]
    fn http_round32_analyze_14_keys_and_17_presets_zero_sculpt_warnings() {
        let tmp = TempDirGuard::new("sacredwaves_r32_http");
        let addr = start_server(&tmp.0);

        // 1. P11: POST /api/analyze emits exact 14 anatomy keys
        let (an_hdrs, an_body) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.25}"#,
        );
        assert!(an_hdrs.starts_with("HTTP/1.1 200 OK"), "hdrs: {an_hdrs}");
        let an_json = MiniJson::parse(&String::from_utf8_lossy(&an_body)).unwrap();
        let anatomy = an_json
            .get("anatomy")
            .and_then(JsonVal::as_obj)
            .expect("POST /api/analyze must include anatomy object");

        let mut expected_keys = vec![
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
        ];
        expected_keys.sort_unstable();
        let actual_keys: Vec<&str> = anatomy.keys().map(String::as_str).collect();
        assert_eq!(
            actual_keys, expected_keys,
            "POST /api/analyze anatomy keys must match canonical 14-key contract"
        );
        assert_eq!(anatomy["partial_count"], anatomy["tonal_track_count"]);
        assert_eq!(anatomy["transient_count"], anatomy["transient_event_count"]);

        let num_bands = anatomy["num_bands"].as_f64().unwrap() as usize;
        assert!(num_bands > 0);
        for grid_key in ["band_center_hz", "band_center_erb", "band_bandwidth_hz"] {
            let arr = anatomy[grid_key].as_arr().unwrap();
            assert_eq!(arr.len(), num_bands, "{grid_key} length != num_bands");
        }

        // 2. P08: All 17 built-in presets emit zero X-Sculpt-Warnings over HTTP /api/preview
        let presets = builtin_presets();
        assert_eq!(presets.len(), 17, "expected 17 built-in presets");
        for spec in &presets {
            let body = format!(
                r#"{{"mode":"single","slot":"host","bit_depth":16,"params":{}}}"#,
                sculpt_params_to_json(&spec.params)
            );
            let (pv_hdrs, _) = post_json(addr, "/api/preview", &body);
            assert!(
                pv_hdrs.starts_with("HTTP/1.1 200 OK"),
                "preset '{}' preview failed: {pv_hdrs}",
                spec.slug
            );
            assert_eq!(
                find_header(&pv_hdrs, "X-Sculpt-Warnings"),
                None,
                "built-in preset '{}' must emit zero X-Sculpt-Warnings, got: {pv_hdrs}",
                spec.slug
            );
        }

        // 3. P08: 0% FX Mix override emits X-Sculpt-Warnings header over HTTP /api/preview
        let mut override_params = SculptParams::default();
        override_params.nonlinear.tonal_nonlinear = 0.0;
        override_params.nonlinear.body_warmth = Some(1.0);
        let override_body = format!(
            r#"{{"mode":"single","slot":"host","bit_depth":16,"params":{}}}"#,
            sculpt_params_to_json(&override_params)
        );
        let (ov_hdrs, _) = post_json(addr, "/api/preview", &override_body);
        assert!(ov_hdrs.starts_with("HTTP/1.1 200 OK"), "hdrs: {ov_hdrs}");
        let warn_hdr = find_header(&ov_hdrs, "X-Sculpt-Warnings")
            .expect("expected X-Sculpt-Warnings header for Body Warmth Override at Body FX = 0");
        assert!(
            warn_hdr.contains("Body Warmth Override"),
            "unexpected X-Sculpt-Warnings: {warn_hdr}"
        );
    }
}

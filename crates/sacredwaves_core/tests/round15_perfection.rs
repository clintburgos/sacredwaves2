//! Black-box Round 15 acceptance and regression tests covering directory errors, dual-parent Chimera lineage preservation, README Stage 4 flags, and Web UI behavioral contracts.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use sacredwaves_core::audio_io::load_audio;
use sacredwaves_core::SculptError;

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

#[test]
fn audio_io_round15_load_audio_directory_returns_invalid_audio() {
    let dir = TempDirGuard::new("sacredwaves_r15_load_audio_dir");
    let err = load_audio(&dir.0).expect_err("directory path must fail load_audio");
    match err {
        SculptError::InvalidAudio(msg) => {
            assert!(
                msg.contains("is a directory"),
                "expected explicit 'is a directory' message, got: {msg}"
            );
            assert!(
                !msg.contains("external fallback (afconvert/ffmpeg) failed"),
                "must not fall through to external decoder for directory: {msg}"
            );
        }
        other => panic!("expected SculptError::InvalidAudio, got: {other:?}"),
    }
}

#[test]
fn readme_round15_stage4_flags_and_human_placeholders() {
    let readme = include_str!("../../../README.md");

    let stage4_line = readme
        .lines()
        .find(|line| line.contains("**Stage 4 Nonlinear Chamber**"))
        .expect("Stage 4 Nonlinear Chamber row in README.md");
    for needle in [
        "--body-fx <0..1>",
        "--tonal-nl",
        "--hits-fx <0..1>",
        "--transient-nl",
        "--dust-fx <0..1>",
        "--dust-nl",
        "--squeeze-ratio <ratio>",
        "--warmth <drive>",
        "--{body,hits,dust}-warmth <drive>",
    ] {
        assert!(
            stage4_line.contains(needle),
            "README Stage 4 row missing '{needle}':\n{stage4_line}"
        );
    }

    for needle in [
        "--max-seconds <sec>",
        "--seed <seed>",
        "--pitch-erb <erb>",
        "--dispersion <ratio>",
        "--time-stretch <ratio>",
        "--tone-tilt <-1..1>",
        "--micro-drift <ratio>",
        "--punch <ratio>",
        "--tonal-mix <ratio>",
        "--dust-mix <ratio>",
        "--blend-clash <-1..1>",
        "--grit <0..2>",
        "--missing-fund <0..1>",
        r"?slot=<id>&name=<file>&max_seconds=<sec>&fft_size=<2048\|4096>",
    ] {
        assert!(
            readme.contains(needle),
            "README.md missing human placeholder '{needle}'"
        );
    }
}

#[test]
fn web_ui_round15_contracts_and_behavioral_harness() {
    let index_html = include_str!("../web/index.html");
    let app_js = include_str!("../web/app.js");

    // 1. Static Item 2 & Item 4 contracts in web/index.html
    assert!(index_html.contains(
        r#"<p class="subtitle">Deterministic 3-Layer Splitter (Body · Hits · Dust) · Natural-Phase (zero-AI, smudge-free) · Ear-Tuned Pitch Bands (ERB — spaced how human ears hear low-to-high notes)</p>"#
    ));
    let sub_start = index_html
        .find(r#"<p class="subtitle">"#)
        .expect(".subtitle in index.html");
    let sub_end = index_html[sub_start..]
        .find("</p>")
        .expect("</p> for .subtitle");
    let subtitle_line = &index_html[sub_start..sub_start + sub_end];
    assert!(subtitle_line.contains("Natural-Phase (zero-AI, smudge-free)"));
    assert_eq!(
        subtitle_line
            .to_ascii_lowercase()
            .matches("zero-ai")
            .count()
            + subtitle_line
                .to_ascii_lowercase()
                .matches("zero ai")
                .count(),
        1
    );

    assert!(index_html.contains(
        r#"<label class="extreme-toggle" title="Unlock extra-wide sound-design slider ranges (volume stays safely capped unless Bypass Soft-Ceiling Limiter is checked)">"#
    ));
    assert!(index_html.contains(r#"<label for="s-clash_unified">Chord Smooth ↔ Clash</label>"#));
    assert!(index_html.contains(
        r#"Smooth (-1) pulls nearby chord tones into warm harmony; Clash (+1) adds bell-like shimmer and metallic chord tension (the ~¢ readout shows how far nearby chord tones can nudge in musical cents — 100¢ = 1 semitone). Strongest at normal or compact Bell Dispersion (&lt;= 1.00x); wide stretch (&gt; 1.50x) spreads overtones apart and softens the shift<span class="cli-hint"> (Dissonance Gravity · CLI: <span class="nowrap">--dissonance</span> / <span class="nowrap">--blend-clash</span> · JSON: psycho.dissonance_gravity)</span>."#
    ));
    assert!(index_html.contains(
        "via Chord Smooth ↔ Clash (CLI: <code>--dissonance</code> / <code>--blend-clash</code>)"
    ));
    assert!(index_html.contains(
        r#"<span><strong>Step 3:</strong> Audition Dry, Wet, or What Changed (subtracts Original from Sculpted so silence = zero change), solo layers, bounce, or download WAV.</span>"#
    ));
    assert!(index_html
        .contains(r#"<span><kbd>A</kbd>/<kbd>B</kbd>/<kbd>N</kbd> Dry/Wet/What Changed</span>"#));

    assert!(app_js.contains("function drawCenteredCanvasPlaceholder("));
    assert!(app_js.contains("function describeLayerMaskTag("));

    // 2. Node VM behavioral checks for Items 2, 4, 5, 6, and 7.2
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
    measureText(s) { return { width: String(s).length * 7.2 }; },
    fillText(text, x, y, maxWidth) {
      drawLog.texts.push({
        text: String(text),
        x,
        y,
        maxWidth,
        font: this.font,
        textAlign: this.textAlign,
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
    this.options = [];
    this.files = [];
    this.open = false;
    this.clientWidth = 800;
    this.clientHeight = 260;
    this._ctxLog = { dashes: [], strokes: [], texts: [] };
    this._ctx2d = makeCanvasCtx(this._ctxLog);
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

const soloBtns = ['tonal', 'transients', 'dust'].map((layer) => {
  const b = new FakeElement('button', '');
  b.classList.add('solo-btn');
  b.dataset.layer = layer;
  return b;
});
const muteBtns = ['tonal', 'transients', 'dust'].map((layer) => {
  const b = new FakeElement('button', '');
  b.classList.add('mute-btn');
  b.dataset.layer = layer;
  return b;
});
const layerChips = ['tonal', 'transients', 'dust'].map((layer) => {
  const c = new FakeElement('span', '');
  c.classList.add('layer-chip');
  c.dataset.layerChip = layer;
  return c;
});

const legLayers = new FakeElement('span', '');
legLayers.classList.add('leg-layers');
allClasses.set('.leg-layers', [legLayers]);
allClasses.set('.slider-row', sliderRows);
allClasses.set('.solo-btn', soloBtns);
allClasses.set('.mute-btn', muteBtns);
allClasses.set('.layer-chip', layerChips);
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
const makePreset = (slug, name, description, tweak = () => {}) => {
  const params = clone(baseDefaults);
  tweak(params);
  return { slug, name, description, params };
};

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
  // Intentionally matches Rust builtin_presets() slug order: 05 -> 06_dust -> 06b_hits
  presets: [
    makePreset('01_unedited_rebuild', 'Unedited Rebuild', 'Bit-transparent reference'),
    makePreset('04_digital_fracture', 'Digital Fracture', 'Stepped glitch', (p) => { p.nonlinear.fracture_steps = 4; }),
    makePreset('05_body_only', 'Body Only', 'Harmonic body layer only', (p) => { p.macros.hit_punch = 0; p.macros.dust_mix = 0; }),
    makePreset('06_dust_only', 'Dust Only', 'Texture dust layer only', (p) => { p.macros.tonal_mix = 0; p.macros.hit_punch = 0; }),
    makePreset('06b_hits_only', 'Hits Only', 'Percussive hits layer only', (p) => { p.macros.tonal_mix = 0; p.macros.dust_mix = 0; }),
    makePreset('07_psycho_dissonance_sublock', 'Chord Smooth/Grit + Sub-Bass Lock', 'Chord blend and sub lock', (p) => { p.psycho.sub_clean_strength = 0.8; }),
  ],
  chimera_recipes: [],
  ranges: null,
};

let serverPatchPayload = clone(baseDefaults);
let serverPatchVer = 0;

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
      headers: { get: (h) => (h === 'X-Active-Patch-Version' ? String(serverPatchVer) : null) },
      json: async () => serverPatchPayload,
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
  createTextNode(txt) {
    return { nodeType: 3, textContent: String(txt), parentElement: null };
  },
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
    state, els, formatValue, setSliderModelValue, sliderRows,
    importJsonPatchText, pullServerPatch, toggleSolo, toggleMute,
    buildJsonPatchObject, buildDescriptiveBounceLabel,
    drawHistogram, updateActionButtonsState,
    __initPromise: init(),
  };\n})();`
);

(async () => {
  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;

  // Item 4: clash_unified formatted labels use Smooth / Clash
  assert.strictEqual(sw.formatValue('clash_unified', 0.45), '+0.45 Clash (~31¢)');
  assert.strictEqual(sw.formatValue('clash_unified', -0.45), '-0.45 Smooth (~31¢)');

  // Item 2: What Changed tooltip in updateActionButtonsState
  sw.state.host = { path: 'demo:corner1' };
  const stretchRow = sw.sliderRows().find((r) => r.dataset.param === 'time_stretch');
  sw.setSliderModelValue(stretchRow, 1.0, false);
  sw.updateActionButtonsState();
  assert.strictEqual(
    sw.els.abNullBtn.title,
    'What Changed — subtracts Original from Sculpted so silence ("null") means zero change (Key: N)'
  );
  sw.setSliderModelValue(stretchRow, 1.25, false);
  sw.updateActionButtonsState();
  assert.strictEqual(
    sw.els.abNullBtn.title,
    'What Changed (Sculpted minus Original) requires Time Stretch = 1.00x (equal Wet and Dry lengths)'
  );
  sw.setSliderModelValue(stretchRow, 1.0, false);
  sw.state.host = null;

  // Item 5.2: #preset-guide-list canonical ordering Body Only -> Hits Only -> Dust Only
  const sculptGuideSec = sw.els.presetGuideList.children[0];
  assert(sculptGuideSec, 'expected Sculpt Presets section in #preset-guide-list');
  const guideUl = sculptGuideSec.children.find((c) => c.tagName === 'UL');
  const guideNames = guideUl.children.map((li) => li.children[0].textContent.replace(/: $/, ''));
  const idxBody = guideNames.indexOf('Body Only');
  const idxHits = guideNames.indexOf('Hits Only');
  const idxDust = guideNames.indexOf('Dust Only');
  assert(idxBody >= 0 && idxHits === idxBody + 1 && idxDust === idxHits + 1,
    `expected canonical Body Only -> Hits Only -> Dust Only order in #preset-guide-list, got: ${JSON.stringify(guideNames)}`);

  // Item 5.1: Solo-mask round-trip highlighting in importJsonPatchText & pullServerPatch
  const hitsOnlyBtn = sw.els.soloPresetButtons.children.find((b) => b.dataset.slug === '06b_hits_only');
  assert(hitsOnlyBtn, 'expected 06b_hits_only button in #solo-preset-buttons');

  const hitsMaskPatch = {
    schema_version: 1,
    mode: 'single',
    preset: null,
    layer_mask: { tonal: false, transients: true, dust: false },
    params: clone(baseDefaults),
  };
  const okImport = sw.importJsonPatchText(JSON.stringify(hitsMaskPatch), 'hits_mask.json');
  assert.strictEqual(okImport, true);
  assert.deepStrictEqual({ ...sw.state.solo }, { tonal: false, transients: true, dust: false });
  assert.deepStrictEqual({ ...sw.state.mute }, { tonal: false, transients: false, dust: false });
  assert.strictEqual(hitsOnlyBtn.classList.contains('active'), true, 'Hits Only button must gain .active class');
  assert.strictEqual(hitsOnlyBtn.getAttribute('aria-pressed'), 'true', 'Hits Only button must have aria-pressed=true');
  assert.strictEqual(soloBtns[1].getAttribute('aria-pressed'), 'true', 'Hits [S] button must have aria-pressed=true');

  // Reset to dual-layer mask then pull single-layer mask from /api/patch
  sw.importJsonPatchText(JSON.stringify({
    schema_version: 1,
    mode: 'single',
    preset: null,
    layer_mask: { tonal: true, transients: false, dust: true },
    params: clone(baseDefaults),
  }), 'dual_mask.json');
  assert.deepStrictEqual({ ...sw.state.solo }, { tonal: false, transients: false, dust: false });
  assert.deepStrictEqual({ ...sw.state.mute }, { tonal: false, transients: true, dust: false });
  assert.strictEqual(hitsOnlyBtn.classList.contains('active'), false);

  serverPatchVer = 2;
  serverPatchPayload = {
    ...clone(baseDefaults),
    layer_mask: { tonal: false, transients: true, dust: false },
  };
  const pulled = await sw.pullServerPatch();
  assert.strictEqual(pulled, true);
  assert.deepStrictEqual({ ...sw.state.solo }, { tonal: false, transients: true, dust: false });
  assert.deepStrictEqual({ ...sw.state.mute }, { tonal: false, transients: false, dust: false });
  assert.strictEqual(hitsOnlyBtn.classList.contains('active'), true);
  assert.strictEqual(hitsOnlyBtn.getAttribute('aria-pressed'), 'true');
  assert.strictEqual(soloBtns[1].getAttribute('aria-pressed'), 'true');

  // Item 6: Empty-state placeholder wrapping/fitting on narrow #erb-canvas across all 4 views
  sw.state.host = null;
  sw.state.donor = null;
  sw.state.hostLayerHistograms = null;
  sw.state.sculptedLayerHistograms = null;
  sw.state.sculptedHistogram = null;
  sw.state.dryAudioBuffer = null;
  sw.state.waveformEnvelope = [];
  sw.els.canvas.clientWidth = 360;
  sw.els.canvas.clientHeight = 205;
  const maxAllowedW = 360 - 44 - 12 - 16; // w - 16

  for (const [viewName, expectedSub] of [
    ['spectrum', '48-band inner-ear spectrum'],
    ['layers', 'Body, Hits, and Dust'],
    ['delta', 'Sculpted − Input'],
    ['waveform', 'Peak & RMS waveform'],
  ]) {
    sw.state.canvasView = viewName;
    sw.els.canvas._ctxLog.texts.length = 0;
    sw.drawHistogram();
    const drawn = sw.els.canvas._ctxLog.texts.filter(
      (t) => t.font === '12px ui-monospace, monospace' && t.textAlign === 'center'
    );
    assert(drawn.length >= 2, `narrow view '${viewName}' should wrap long placeholder into 2 lines, got: ${JSON.stringify(drawn)}`);
    const combined = drawn.map((d) => d.text).join(' ');
    assert(combined.includes(expectedSub), `view '${viewName}' placeholder missing '${expectedSub}': ${combined}`);
    for (const d of drawn) {
      assert(typeof d.maxWidth === 'number' && d.maxWidth <= maxAllowedW + 1,
        `view '${viewName}' fillText must supply bounded maxWidth <= ${maxAllowedW}, got ${d.maxWidth}`);
    }
  }

  // Item 7.2: buildDescriptiveBounceLabel includes layer-mask tags when manual [S]/[M] chips are active
  sw.state.activePresetSlug = null;
  sw.state.activeRecipeSlug = null;
  sw.state.solo = { tonal: false, transients: false, dust: false };
  sw.state.mute = { tonal: false, transients: false, dust: false };
  sw.toggleSolo('transients');
  assert.strictEqual(sw.buildDescriptiveBounceLabel(false), 'Sculpt (Hits Solo)');

  sw.state.solo = { tonal: false, transients: false, dust: false };
  sw.state.mute = { tonal: false, transients: false, dust: false };
  sw.toggleMute('transients');
  assert.strictEqual(sw.buildDescriptiveBounceLabel(true), 'Chimera (Body+Dust)');

  // Preset + manual solo includes tag without falsely flagging modified
  sw.state.activePresetSlug = '01_unedited_rebuild';
  sw.state.solo = { tonal: true, transients: false, dust: false };
  sw.state.mute = { tonal: false, transients: false, dust: false };
  assert.strictEqual(sw.buildDescriptiveBounceLabel(false), 'Unedited Rebuild (Body Solo)');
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
                "Web UI Round 15 Node harness failed:\nstdout: {}\nstderr: {}",
                String::from_utf8_lossy(&eval_out.stdout),
                String::from_utf8_lossy(&eval_out.stderr)
            );
        }
    }
}

#[cfg(feature = "workbench")]
mod workbench_round15_tests {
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
    fn http_post_analyze_directory_returns_400() {
        let tmp = TempDirGuard::new("sacredwaves_r15_http_dir");
        let addr = start_server(&tmp.0);
        let dir_json = tmp.0.to_string_lossy().replace('\\', "\\\\");
        let body = format!(r#"{{"path":"{dir_json}","slot":"host"}}"#);
        let (hdr, resp) = post_json(addr, "/api/analyze", &body);
        assert!(
            hdr.starts_with("HTTP/1.1 400 Bad Request"),
            "expected HTTP 400 for directory path, got:\n{hdr}"
        );
        let parsed = MiniJson::parse(std::str::from_utf8(&resp).unwrap()).unwrap();
        let err_msg = parsed
            .get("error")
            .and_then(JsonVal::as_str)
            .expect("error string in 400 JSON");
        assert!(
            err_msg.contains("is a directory"),
            "expected 'is a directory' in 400 response, got: {err_msg}"
        );
    }

    #[test]
    fn http_post_bounce_preserves_dual_parent_chimera_lineage_across_three_passes() {
        let tmp = TempDirGuard::new("sacredwaves_r15_http_chimera_lineage");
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

        // Pass 1: independent Host and Donor bounces establish distinct parent branches.
        let (h1, b1) = post_json(
            addr,
            "/api/bounce",
            r#"{"mode":"single","target_slot":"host","host_id":"host","label":"HostAlphaBranch"}"#,
        );
        assert!(h1.starts_with("HTTP/1.1 200 OK"));
        let lin1 = MiniJson::parse(std::str::from_utf8(&b1).unwrap())
            .unwrap()
            .get("lineage")
            .and_then(JsonVal::as_str)
            .unwrap()
            .to_string();
        assert_eq!(lin1, "HostAlphaBranch");

        let (hd1, bd1) = post_json(
            addr,
            "/api/bounce",
            r#"{"mode":"single","target_slot":"donor","host_id":"donor","label":"DonorBetaBranch"}"#,
        );
        assert!(hd1.starts_with("HTTP/1.1 200 OK"));
        let lind1 = MiniJson::parse(std::str::from_utf8(&bd1).unwrap())
            .unwrap()
            .get("lineage")
            .and_then(JsonVal::as_str)
            .unwrap()
            .to_string();
        assert_eq!(lind1, "DonorBetaBranch");

        // Pass 2: Chimera merge exceeding MAX_LINEAGE_CHARS preserves BOTH parent branches + latest hop.
        let (h2, b2) = post_json(
            addr,
            "/api/bounce",
            r#"{"mode":"chimera","target_slot":"host","host_id":"host","donor_id":"donor","label":"ChimeraMidFusionPassLongName"}"#,
        );
        assert!(h2.starts_with("HTTP/1.1 200 OK"));
        let lin2 = MiniJson::parse(std::str::from_utf8(&b2).unwrap())
            .unwrap()
            .get("lineage")
            .and_then(JsonVal::as_str)
            .unwrap()
            .to_string();
        assert!(
            lin2.chars().count() <= MAX_LINEAGE_CHARS,
            "pass 2 lineage exceeded {MAX_LINEAGE_CHARS}: {lin2}"
        );
        assert!(has_balanced_parens(&lin2), "unbalanced pass 2: {lin2}");
        assert!(
            lin2.contains("Host")
                && lin2.contains("Donor")
                && lin2.contains("ChimeraMidFusionPassLongName (#2)"),
            "pass 2 lineage must preserve both Host & Donor parents and latest hop: {lin2}"
        );

        // Pass 3: Subsequent Chimera pass remains bounded, balanced, and retains both parent branches + (#3).
        let (h3, b3) = post_json(
            addr,
            "/api/bounce",
            r#"{"mode":"chimera","target_slot":"host","host_id":"host","donor_id":"donor","label":"FinalChimeraHopThree"}"#,
        );
        assert!(h3.starts_with("HTTP/1.1 200 OK"));
        let lin3 = MiniJson::parse(std::str::from_utf8(&b3).unwrap())
            .unwrap()
            .get("lineage")
            .and_then(JsonVal::as_str)
            .unwrap()
            .to_string();
        assert!(
            lin3.chars().count() <= MAX_LINEAGE_CHARS,
            "pass 3 lineage exceeded {MAX_LINEAGE_CHARS}: {lin3}"
        );
        assert!(has_balanced_parens(&lin3), "unbalanced pass 3: {lin3}");
        assert!(
            lin3.contains("Host")
                && lin3.contains("Donor")
                && lin3.contains("FinalChimeraHopThree (#3)"),
            "pass 3 lineage must preserve both Host & Donor parents and latest hop: {lin3}"
        );
    }
}

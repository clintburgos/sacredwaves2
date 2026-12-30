//! Black-box Round 33 acceptance and regression tests covering inline Enter commit, aborted 499 preview preservation, Warmth Bias and help copy polish, contrast/layout CSS, slot dropdown sync, 0 dB pill backdrop, telemetry hit-density arrows, 32-bit float button highlighting, export status updates, waveform RMS readout, and clean slider double-click reset.

#![warn(missing_docs)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[test]
fn round33_static_html_and_css_contracts() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");

    // Item 3: Shortened Warmth Bias label + full gradient spectrum in #help-warmth_asymmetry
    assert!(
        index_html.contains(r#"<label for="s-warmth_asymmetry">Warmth Bias</label>"#),
        "expected shortened Warmth Bias label"
    );
    assert!(
        !index_html.contains(
            r#"<label for="s-warmth_asymmetry">Warmth Bias (Dusty Lo-Fi ↔ Pure Tape ↔ Tube Bite)</label>"#
        ),
        "long parenthetical must be removed from #s-warmth_asymmetry label"
    );
    assert!(
        index_html.contains(
            r#"<p class="s-help" id="help-warmth_asymmetry">Dusty Lo-Fi ↔ Pure Tape ↔ Tube Bite: Center (0) gives smooth, balanced tape warmth. Sliding left (-1) tilts the wave for thick, dusty lo-fi warmth; sliding right (+1) tilts the opposite side for punchy, forward tube bite (adds rich asymmetric warmth either way<span class="cli-hint">; CLI: <span class="nowrap">--warmth-bias</span> · JSON: nonlinear.warmth_asymmetry</span>).</p>"#
        ),
        "#help-warmth_asymmetry must keep full Dusty Lo-Fi <-> Pure Tape <-> Tube Bite explanation"
    );

    // Item 4: Shortcut keycaps stay on one line
    assert!(
        index_html.contains(
            r#"<div><dt class="shortcut-keys"><kbd>A</kbd> / <kbd>B</kbd> / <kbd>N</kbd></dt>"#
        ),
        "A / B / N shortcut row must use .shortcut-keys"
    );
    let kbd_start = style_css.find("kbd {").expect("kbd rule in style.css");
    let kbd_end = style_css[kbd_start..]
        .find('}')
        .expect("closing brace for kbd");
    assert!(
        style_css[kbd_start..kbd_start + kbd_end].contains("white-space: nowrap;"),
        "kbd rule must enforce white-space: nowrap;"
    );
    assert!(
        style_css.contains(".shortcut-keys {\n  white-space: nowrap;\n  flex-shrink: 0;\n}"),
        ".shortcut-keys rule must enforce white-space: nowrap; flex-shrink: 0;"
    );
    let media_540 = style_css
        .find("@media (max-width: 540px)")
        .expect("@media (max-width: 540px)");
    assert!(
        style_css[media_540..].contains(".shortcuts-list > div {\n    flex-wrap: wrap;\n  }")
            && style_css[media_540..].contains(".shortcuts-list dd {\n    text-align: left;\n  }"),
        "@media (max-width: 540px) must wrap .shortcuts-list rows cleanly"
    );

    // Item 5: Disabled Stage 1 range slider track & thumb contrast
    assert!(
        style_css.contains(
            "input[type=\"range\"]:disabled {\n  background: #597096 !important;\n  border-color: #7f99c2;"
        ),
        "disabled range track must use #597096 / #7f99c2"
    );
    assert!(
        style_css.contains(
            "input[type=\"range\"]:disabled::-webkit-slider-thumb {\n  background: #cbd5e1;"
        ),
        "disabled webkit slider thumb must use #cbd5e1"
    );
    assert!(
        style_css
            .contains("input[type=\"range\"]:disabled::-moz-range-thumb {\n  background: #cbd5e1;"),
        "disabled moz slider thumb must use #cbd5e1"
    );
    assert!(
        style_css.contains(
            ".slider-row.is-modified input[type=\"range\"]:disabled::-webkit-slider-thumb {\n  background: #b8c7dc;"
        ) && style_css.contains(
            ".slider-row.is-modified input[type=\"range\"]:disabled::-moz-range-thumb {\n  background: #b8c7dc;"
        ),
        "modified disabled slider thumbs must remain #b8c7dc"
    );

    // Item 8: .nowrap utility class in style.css
    assert!(
        style_css.contains(".nowrap {\n  white-space: nowrap;\n}"),
        ".nowrap utility class must exist in style.css"
    );

    // Item 11: Waveform legend label spans in index.html
    assert!(
        index_html.contains(
            r#"<span class="leg-item"><i class="swatch swatch-host"></i><span id="legend-host-label">Input Host</span></span>"#
        ),
        "#legend-host-label span must exist in index.html"
    );
    assert!(
        index_html.contains(
            r#"<span class="leg-item"><i class="swatch swatch-sculpted"></i><span id="legend-sculpted-label">Sculpted Output</span></span>"#
        ),
        "#legend-sculpted-label span must exist in index.html"
    );

    // Item 12: .range-default-tick crispness & .s-val-edit-wrap gap spacing
    let edit_wrap_start = style_css
        .find(".s-val-edit-wrap {")
        .expect(".s-val-edit-wrap rule in style.css");
    let edit_wrap_end = style_css[edit_wrap_start..]
        .find('}')
        .expect("closing brace for .s-val-edit-wrap");
    assert!(
        style_css[edit_wrap_start..edit_wrap_start + edit_wrap_end].contains("gap: 8px;"),
        ".s-val-edit-wrap must use gap: 8px;"
    );
    let tick_start = style_css
        .find(".range-default-tick {")
        .expect(".range-default-tick rule in style.css");
    let tick_end = style_css[tick_start..]
        .find('}')
        .expect("closing brace for .range-default-tick");
    let tick_block = &style_css[tick_start..tick_start + tick_end];
    assert!(
        tick_block.contains("top: 1px;") && tick_block.contains("bottom: 1px;"),
        ".range-default-tick must use top: 1px; bottom: 1px;"
    );

    // Item 14: Dispersion hint, non-breaking --flag tokens in every .s-help, trimmed #help-clash_unified
    assert!(
        index_html.contains(
            r#"<p class="s-help" id="help-dispersion_stretch">Stretches or compresses upper harmonic overtone spacing around the lowest tracked note (or lowest note above Sub Cutoff when Sub-Bass Lock is active) into bell or glass tones (&gt;1.00x = wider bell/metallic overtones; &lt;1.00x = tighter harmonics<span class="cli-hint">; CLI: <span class="nowrap">--dispersion</span> · JSON: macros.dispersion_stretch</span>).</p>"#
        ),
        "#help-dispersion_stretch must include concise direction hint and nowrap CLI flag"
    );
    assert!(
        index_html.contains(
            r#"<p class="s-help" id="help-clash_unified">Smooth (-1) pulls nearby chord tones into warm harmony; Clash (+1) adds bell-like shimmer and metallic chord tension (the ~¢ readout shows how far nearby chord tones can nudge in musical cents — 100¢ = 1 semitone). Strongest at normal or compact Bell Dispersion (&lt;= 1.00x); wide stretch (&gt; 1.50x) spreads overtones apart and softens the shift<span class="cli-hint"> (Dissonance Gravity · CLI: <span class="nowrap">--dissonance</span> / <span class="nowrap">--blend-clash</span> · JSON: psycho.dissonance_gravity)</span>.</p>"#
        ),
        "#help-clash_unified must trim redundant historical synonyms while keeping core guidance"
    );
    assert!(
        !index_html.contains("Harmonic Blend / Tension · Blend-Clash / Dissonance Gravity"),
        "redundant historical synonyms must be removed from #help-clash_unified"
    );

    // Verify every CLI --flag token inside every <p class="s-help"...>...</p> is wrapped in <span class="nowrap">
    let mut search_pos = 0;
    let mut help_count = 0usize;
    while let Some(rel) = index_html[search_pos..].find(r#"<p class="s-help"#) {
        let start = search_pos + rel;
        let end_rel = index_html[start..]
            .find("</p>")
            .expect("closing </p> for .s-help");
        let block = &index_html[start..start + end_rel];
        help_count += 1;
        let mut scan = 0;
        while let Some(dash_rel) = block[scan..].find("--") {
            let dash_idx = scan + dash_rel;
            let after = &block[dash_idx + 2..];
            let starts_flag = after.chars().next().is_some_and(|c| c.is_ascii_lowercase());
            if starts_flag {
                let prefix = &block[..dash_idx];
                assert!(
                    prefix.ends_with(r#"<span class="nowrap">"#),
                    "CLI flag in .s-help must be wrapped in <span class=\"nowrap\">: {block}"
                );
            }
            scan = dash_idx + 2;
        }
        search_pos = start + end_rel + 4;
    }
    assert!(
        help_count >= 25,
        "expected all .s-help blocks scanned, got {help_count}"
    );
}

#[test]
fn round33_web_ui_node_stdin_behavioral_tests() {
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
      drawLog.ops.push({ type: 'fillRect', x, y, w, h, fillStyle: this.fillStyle });
    },
    beginPath() {},
    moveTo() {},
    lineTo() {},
    stroke() {},
    setLineDash(d) { this._dash = [...d]; },
    measureText(s) { return { width: String(s).length * 6.5 }; },
    fillText(text, x, y, maxWidth) {
      drawLog.ops.push({
        type: 'fillText',
        text: String(text),
        x,
        y,
        maxWidth,
        fillStyle: this.fillStyle,
        font: this.font,
        textAlign: this.textAlign,
        textBaseline: this.textBaseline,
      });
    },
    createLinearGradient() { return { addColorStop() {} }; },
    strokeStyle: '',
    fillStyle: '',
    font: '',
    textAlign: '',
    textBaseline: '',
    lineWidth: 1,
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
  constructor(tag = 'div', id = '', ownerDoc = null) {
    this.tagName = tag.toUpperCase();
    this.id = id;
    this._ownerDoc = ownerDoc;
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
    this.clientWidth = 840;
    this.clientHeight = 205;
    this.offsetTop = 0;
    this._ctxLog = { ops: [] };
    this._ctx2d = makeCanvasCtx(this._ctxLog);
  }
  get parentNode() { return this.parentElement; }
  get isConnected() {
    let cur = this;
    while (cur) {
      if (this._ownerDoc && cur === this._ownerDoc.body) return true;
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
  replaceWith(...nodes) {
    if (!this.parentElement) return;
    const parent = this.parentElement;
    const idx = parent.children.indexOf(this);
    if (idx < 0) return;
    for (const n of nodes) n.parentElement = parent;
    parent.children.splice(idx, 1, ...nodes);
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
    const evt = { preventDefault() {}, stopPropagation() {}, target: this, ...ev };
    for (const fn of (this._listeners[evt.type] || [])) fn(evt);
  }
  async click(evOverrides = {}) {
    for (const fn of (this._listeners.click || [])) {
      await fn({ type: 'click', preventDefault() {}, stopPropagation() {}, ...evOverrides });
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
    if (this._ownerDoc) this._ownerDoc.activeElement = this;
  }
  select() {}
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
      pitch_shift_erb: [-12, 12],
      pitch_shift_semitones: [-24, 24],
      dispersion_stretch: [0.25, 3],
      time_stretch: [0.25, 8],
      tone_body_tilt: [-1, 1],
      micro_drift_scale: [0, 3],
      hit_punch: [0, 3],
      tonal_mix: [0, 2],
      dust_mix: [0, 2.5],
      sub_clean_strength: [0, 1],
      sub_clean_cutoff_hz: [40, 160],
      dissonance_gravity: [-1, 1],
      roughness_boost: [0, 2],
      missing_fundamental: [0, 1],
      squeeze_amount: [0, 1],
      squeeze_ratio: [1, 16],
      warmth_drive: [0, 4],
      warmth_asymmetry: [-1, 1],
      fracture_steps: [0, 1],
      transient_duck_tonal: [0, 1],
      duck_dust: [0, 1],
      duck_release_ms: [20, 500],
      tonal_excite_dust: [0, 1],
      tonal_nonlinear: [0, 1],
      transient_nonlinear: [0, 1],
      dust_nonlinear: [0, 1],
      output_gain_db: [-24, 12],
    },
    extreme: {
      output_gain_db: [-36, 24],
      warmth_drive: [0, 8],
    },
  },
};

function makeHeaders(map = {}) {
  const lower = Object.fromEntries(Object.entries(map).map(([k, v]) => [k.toLowerCase(), String(v)]));
  return { get: (k) => lower[String(k).toLowerCase()] ?? null };
}

function makeSlot(id, overrides = {}) {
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
    ...overrides,
  };
}

async function bootApp({ customFetch = null } = {}) {
  const byId = new Map();
  const sliderRows = [];
  const allClasses = new Map();
  const storage = new Map();
  const downloads = [];
  const docListeners = {};
  const fakeDocument = {
    body: null,
    activeElement: null,
    getElementById(id) {
      let tag = 'div';
      if (id.includes('btn') || id.startsWith('v-')) tag = 'button';
      if (
        id.includes('checkbox') ||
        id === 'auto-preview' ||
        id === 'rms-level-match' ||
        id === 'loop-toggle' ||
        id === 'extreme-physics' ||
        id === 'sub-mono-fold' ||
        id === 'preserve-transient-crest' ||
        id === 'bypass-ceiling' ||
        id === 'sync-patch-toggle' ||
        id === 'reset-after-bounce'
      ) {
        tag = 'input';
      }
      if (id === 'erb-canvas') tag = 'canvas';
      if (id === 'preview-audio') tag = 'audio';
      if (id === 'host-fixture' || id === 'donor-fixture' || id === 'chimera-alignment' || id === 'stem-bit-depth' || id === 'mutate-intensity') {
        tag = 'select';
      }
      const el = getEl(id, tag);
      if (tag === 'input' && !['host-file', 'donor-file', 'import-patch-file', 'export-filename', 'mutate-seed-input', 'host-max-sec', 'donor-max-sec'].includes(id)) {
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
      return new FakeElement('div', '', fakeDocument);
    },
    querySelectorAll(sel) {
      if (allClasses.has(sel)) return allClasses.get(sel);
      return [];
    },
    createElement(tag) {
      const el = new FakeElement(tag, '', fakeDocument);
      if (tag === 'a') {
        el.click = async () => { downloads.push({ href: el.href, download: el.download }); };
      }
      return el;
    },
    createTextNode(txt) { return { nodeType: 3, textContent: String(txt), parentElement: null }; },
    addEventListener(ev, fn) {
      if (!docListeners[ev]) docListeners[ev] = [];
      docListeners[ev].push(fn);
    },
    dispatchEvent(ev) {
      const evt = { preventDefault() {}, stopPropagation() {}, ...ev };
      for (const fn of (docListeners[evt.type] || [])) fn(evt);
    },
  };
  const getEl = (id, tag = 'div') => {
    if (!byId.has(id)) byId.set(id, new FakeElement(tag, id, fakeDocument));
    return byId.get(id);
  };
  fakeDocument.body = new FakeElement('body', '', fakeDocument);

  getEl('auto-preview', 'input').checked = false;
  getEl('export-24-btn', 'button').classList.add('btn', 'btn-primary', 'btn-compact');
  getEl('export-32-btn', 'button').classList.add('btn', 'btn-secondary', 'btn-compact');

  const rowRegex = /<div class="slider-row([^"]*)"([^>]*)>([\s\S]*?)<input type="range"([^>]+)>/g;
  let m;
  while ((m = rowRegex.exec(html)) !== null) {
    const [, extraCls, rowAttrs, inner, inputAttrs] = m;
    const attr = (s, k) => s.match(new RegExp(`${k}="([^"]+)"`))?.[1] || '';
    const grp = attr(rowAttrs, 'data-group');
    const param = attr(rowAttrs, 'data-param');
    const defVal = attr(rowAttrs, 'data-default') || '0';
    if (!param) continue;
    const row = new FakeElement('div', '', fakeDocument);
    row.classList.add('slider-row');
    extraCls.trim().split(/\s+/).filter(Boolean).forEach((c) => row.classList.add(c));
    row.dataset.group = grp;
    row.dataset.param = param;
    row.dataset.default = defVal;
    if (rowAttrs.includes('data-optional="true"')) row.dataset.optional = 'true';
    if (rowAttrs.includes('data-override-active="false"')) row.dataset.overrideActive = 'false';

    const lblMatch = inner.match(/<label[^>]*>([^<]+)<\/label>/);
    const lbl = new FakeElement('label', '', fakeDocument);
    lbl.textContent = lblMatch ? lblMatch[1].trim() : param;
    row.appendChild(lbl);

    const sValMatch = inner.match(/<button[^>]*class="s-val" id="([^"]+)"[^>]*>/);
    const sValBtn = getEl(sValMatch ? sValMatch[1] : `v-${param}`, 'button');
    sValBtn.classList.add('s-val');
    const sValTxt = new FakeElement('span', '', fakeDocument);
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

  allClasses.set('.slider-row', sliderRows);
  for (const cls of [
    '.lock-pin', '.solo-btn', '.mute-btn', '.layer-chip',
    '.chamber-bypass', '.chamber-reset', '.chamber-mutate',
    '.preset-btn', '.ab-toggle', '.quick-corner-btn',
    '[data-canvas-view]', '[data-scale-mode]', '.bc-step',
  ]) {
    allClasses.set(cls, []);
  }
  const legLayers = new FakeElement('span', '', fakeDocument);
  legLayers.classList.add('leg-layers');
  allClasses.set('.leg-layers', [legLayers]);

  const sandbox = {
    window: {
      devicePixelRatio: 1,
      matchMedia: () => ({ matches: false }),
      addEventListener() {},
    },
    document: fakeDocument,
    localStorage: {
      getItem: (k) => (storage.has(k) ? storage.get(k) : null),
      setItem: (k, v) => storage.set(k, String(v)),
    },
    performance: { now: () => 1000 },
    AbortController,
    AudioContext: undefined,
    webkitAudioContext: undefined,
    URL: {
      createObjectURL: () => 'blob:mock-url',
      revokeObjectURL() {},
    },
    Blob: class FakeBlob {
      constructor(parts, opts) { this.parts = parts; this.opts = opts; }
    },
    navigator: { clipboard: { writeText: async () => {} } },
    setTimeout,
    clearTimeout,
    setInterval,
    clearInterval,
    fetch: async (url, opts) => {
      if (customFetch) {
        const res = await customFetch(url, opts);
        if (res) return res;
      }
      if (url === '/api/presets') {
        return { ok: true, status: 200, headers: makeHeaders(), json: async () => clone(defaultPresetsPayload) };
      }
      if (url === '/api/fixtures') {
        return {
          ok: true,
          status: 200,
          headers: makeHeaders(),
          json: async () => ({
            demo_corners: [
              { slug: 'demo:corner1_percussive', name: 'Corner 1' },
              { slug: 'demo:corner2_polyphonic', name: 'Corner 2' },
              { slug: 'demo:corner3_microtexture', name: 'Corner 3' },
            ],
            fixtures: [],
          }),
        };
      }
      if (url === '/api/slots') {
        return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({ host: null, donor: null }) };
      }
      if (url === '/api/patch') {
        return { ok: true, status: 200, headers: makeHeaders({ 'X-Active-Patch-Version': '0' }), json: async () => ({}) };
      }
      return { ok: false, status: 404, headers: makeHeaders(), json: async () => ({ error: 'not mocked' }) };
    },
  };
  sandbox.window.document = fakeDocument;
  sandbox.globalThis = sandbox;

  const injectNeedle = '  init();\n})();';
  assert(rawAppJs.includes(injectNeedle), 'expected init() needle at end of web/app.js');
  const instrumented = rawAppJs.replace(
    injectNeedle,
    `\n  globalThis.__sw = {
    state, els, collectRawState,
    updateSlotUi, drawHistogram, drawLayersSpectrumView,
    renderTelemetry, updateGainStagingStrip, updateActionButtonsState,
    exportJsonPatch, importJsonPatchText,
    setCanvasView, updateReadoutForIndex, defaultCanvasReadoutText,
    renderPreview, scheduleAutoPreview, undoParamEdit,
    sliderRows, startInlineEdit,
    __initPromise: init(),
  };\n})();`
  );

  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;
  return { sw, fakeDocument, downloads };
}

(async () => {
  // === Item 1 (P16 + P30): Inline Numeric Editor Enter commits once without re-opening ===
  {
    const { sw } = await bootApp();
    const row = sw.sliderRows().find((r) => r.dataset.param === 'output_gain_db');
    const readout = row.querySelector('.s-val');
    await readout.click();
    let editor = row.querySelector('.s-val-input');
    assert(editor, 'clicking readout must open .s-val-input');
    editor.value = '-3.5';
    editor.dispatchEvent({ type: 'keydown', key: 'Enter' });
    // Simulate synthetic browser click on newly restored readout right after Enter focus
    await readout.click();
    assert.strictEqual(row.querySelector('.s-val-input'), null, 'synthetic click after Enter must NOT re-open inline editor');
    assert(readout.isConnected, 'readout button must remain connected after Enter');
    assert.strictEqual(readout.querySelector('.s-val-text').textContent, '-3.5 dB');
    assert.strictEqual(sw.collectRawState().params.output_gain_db, -3.5);

    // Genuine click after >200 ms re-opens inline editor normally
    await new Promise((r) => setTimeout(r, 220));
    await readout.click();
    editor = row.querySelector('.s-val-input');
    assert(editor, 'genuine click after 200ms must re-open inline editor');
    editor.dispatchEvent({ type: 'keydown', key: 'Escape' });
  }

  // === Item 2 (P30): HTTP 499 / AbortError does NOT overwrite 'Render: Queued...' while timer is pending ===
  {
    let fetchMode = '499';
    let deferredResolve = null;
    const { sw } = await bootApp({
      customFetch: (url) => {
        if (url === '/api/preview') {
          if (fetchMode === '499') {
            return Promise.resolve({ ok: false, status: 499, headers: makeHeaders() });
          }
          if (fetchMode === 'abort') {
            const err = new Error('aborted');
            err.name = 'AbortError';
            return Promise.reject(err);
          }
          return new Promise((resolve) => {
            deferredResolve = resolve;
          });
        }
        return null;
      },
    });
    sw.state.host = makeSlot('host');

    // Simulate HTTP 499 resolving while another debounced preview is queued
    const p499 = sw.renderPreview();
    sw.state.previewTimer = 9999;
    sw.els.renderMs.textContent = 'Render: Queued...';
    await p499;
    assert.strictEqual(sw.els.renderMs.textContent, 'Render: Queued...', '499 must not overwrite Render: Queued...');

    // Simulate AbortError catching while another debounced preview is queued
    fetchMode = 'abort';
    const pAbort = sw.renderPreview();
    sw.state.previewTimer = 9999;
    sw.els.renderMs.textContent = 'Render: Queued...';
    await pAbort;
    assert.strictEqual(sw.els.renderMs.textContent, 'Render: Queued...', 'AbortError must not overwrite Render: Queued...');

    // Explicit #cancel-preview-btn click while a preview is in flight still sets Render: Cancelled
    fetchMode = 'pending';
    sw.state.previewTimer = null;
    const pPending = sw.renderPreview();
    await new Promise((r) => setTimeout(r, 0));
    await sw.els.cancelPreviewBtn.click();
    assert.strictEqual(sw.els.renderMs.textContent, 'Render: Cancelled');
    if (deferredResolve) deferredResolve({ ok: false, status: 499, headers: makeHeaders() });
    await pPending;
  }

  // === Item 6 (P03): updateSlotUi syncs #host-fixture / #donor-fixture <select> ===
  {
    const { sw } = await bootApp();
    sw.els.hostFixture.options = [
      { value: 'demo:corner1_percussive' },
      { value: 'demo:corner2_polyphonic' },
    ];
    sw.els.donorFixture.options = [
      { value: 'demo:corner1_percussive' },
      { value: 'demo:corner3_microtexture' },
    ];
    sw.els.hostFixture.value = 'demo:corner1_percussive';
    sw.els.donorFixture.value = 'demo:corner3_microtexture';

    sw.updateSlotUi('host', makeSlot('host', { path: 'demo:corner2_polyphonic' }));
    sw.updateSlotUi('donor', makeSlot('donor', { path: 'demo:corner1_percussive' }));
    assert.strictEqual(sw.els.hostFixture.value, 'demo:corner2_polyphonic');
    assert.strictEqual(sw.els.donorFixture.value, 'demo:corner1_percussive');

    // Non-matching uploaded local path preserves existing dropdown selection
    sw.updateSlotUi('host', makeSlot('host', { path: 'uploaded_beat.wav' }));
    assert.strictEqual(sw.els.hostFixture.value, 'demo:corner2_polyphonic');
  }

  // === Item 7 (P03 + P05 + P17): '0 dB (Input peak)' backdrop pill & offset on Spectrum and 3-Layer Split ===
  {
    const { sw } = await bootApp();
    const hostHist = Array(48).fill(0.01);
    hostHist[5] = 0.25;
    const sculptedHist = Array(48).fill(0.01);
    sculptedHist[5] = 0.353; // ~+1.5 dB -> small topDb (< 16px from padT)
    sw.state.host = makeSlot('host', {
      profile: { ...makeSlot('host').profile, band_energy_histogram: hostHist },
    });
    sw.state.sculptedHistogram = sculptedHist;
    sw.state.scaleMode = 'shared';
    sw.state.canvasView = 'spectrum';

    sw.els.canvas._ctxLog.ops.length = 0;
    sw.drawHistogram();
    const specOps = sw.els.canvas._ctxLog.ops;
    const specTxtIdx = specOps.findIndex((o) => o.type === 'fillText' && o.text === '0 dB (Input peak)');
    assert(specTxtIdx > 0, 'drawHistogram must draw 0 dB (Input peak)');
    const specPill = specOps[specTxtIdx - 1];
    assert.strictEqual(specPill.type, 'fillRect', '0 dB label must be preceded by backdrop fillRect');
    assert.strictEqual(specPill.fillStyle, 'rgba(15, 22, 34, 0.85)');
    assert.strictEqual(specOps[specTxtIdx].x, 44 + 8);
    assert.strictEqual(specOps[specTxtIdx].textAlign, 'left');
    assert.strictEqual(specOps[specTxtIdx].textBaseline, 'alphabetic');
    assert(specOps[specTxtIdx].y >= 16 + 14, `expected label offset below top tick, got y=${specOps[specTxtIdx].y}`);

    // 3-Layer Split canvas
    const inLayers = { tonal: Array(48).fill(0.25), transients: Array(48).fill(0.1), dust: Array(48).fill(0.05) };
    const outLayers = { tonal: Array(48).fill(0.353), transients: Array(48).fill(0.1), dust: Array(48).fill(0.05) };
    sw.state.hostLayerHistograms = inLayers;
    sw.state.sculptedLayerHistograms = outLayers;
    sw.els.canvas._ctxLog.ops.length = 0;
    sw.drawLayersSpectrumView(sw.els.canvas.getContext('2d'), 44, 16, 784, 165, 840, 205);
    const layerOps = sw.els.canvas._ctxLog.ops;
    const layerTxtIdx = layerOps.findIndex((o) => o.type === 'fillText' && o.text === '0 dB (Input peak)');
    assert(layerTxtIdx > 0, 'drawLayersSpectrumView must draw 0 dB (Input peak)');
    assert.strictEqual(layerOps[layerTxtIdx - 1].type, 'fillRect');
    assert.strictEqual(layerOps[layerTxtIdx - 1].fillStyle, 'rgba(15, 22, 34, 0.85)');
    assert.strictEqual(layerOps[layerTxtIdx].x, 44 + 8);
    assert(layerOps[layerTxtIdx].y >= 16 + 14);
  }

  // === Item 8 (P04 + P26): Hit density before -> after & .nowrap telemetry arrows ===
  {
    const { sw } = await bootApp();
    const host = makeSlot('host');
    sw.state.sculptedRatios = [0.45, 0.35, 0.20, 0.08];
    sw.state.sculptedHistogram = Array(48).fill(0.25);
    sw.state.sculptedProfile = {
      centroidErb: 14.0,
      spreadErb: 4.5,
      driftVolatility: 0.06,
      subBassRatio: 0.22,
      transientDensityHz: 3.5,
      subLrCorr: 0.85,
      inputSubLrCorr: 0.90,
    };
    sw.renderTelemetry(host);
    assert(sw.els.mTransient.textContent.includes('2.00→3.50 hits/s'), sw.els.mTransient.textContent);
    assert(sw.els.mTransient.innerHTML.includes('<span class="nowrap">2.00→3.50 hits/s</span>'), sw.els.mTransient.innerHTML);
    assert(sw.els.mTransient.innerHTML.includes('<span class="nowrap">→ 35.0%</span>'), sw.els.mTransient.innerHTML);
    for (const el of [
      sw.els.mTonal, sw.els.mDust, sw.els.mRoughness,
      sw.els.mCentroid, sw.els.mSpread, sw.els.mDrift,
      sw.els.mSub, sw.els.mSubCorr,
    ]) {
      assert(el.innerHTML.includes('<span class="nowrap">'), `${el.id} must wrap arrow in .nowrap`);
    }

    // No redundant before->after when change < 0.01 hits/s
    sw.state.sculptedProfile.transientDensityHz = 2.004;
    sw.renderTelemetry(host);
    assert(sw.els.mTransient.textContent.startsWith('2.00 hits/s · '), sw.els.mTransient.textContent);
    assert(!sw.els.mTransient.textContent.includes('2.00→2.00'), sw.els.mTransient.textContent);
  }

  // === Item 9 (P05): Highlight #export-32-btn when bypassed & over 0 dBFS ===
  {
    const { sw } = await bootApp();
    sw.state.host = makeSlot('host');
    sw.state.outputTelemetry = {
      durationSec: 1.0,
      peakDbfs: 1.8,
      rmsDbfs: -6.0,
      preCeilingPeakDbfs: 1.8,
      over0dbfsSamples: 24,
      ceilingSamples: 0,
    };
    sw.els.bypassCeiling.checked = true;
    sw.state.bypassed.output = false;
    sw.updateGainStagingStrip(false);
    assert(sw.els.export32Btn.classList.contains('btn-primary'), '#export-32-btn must get btn-primary when bypassed & >0 dBFS');
    assert(sw.els.export24Btn.classList.contains('btn-secondary'), '#export-24-btn must become btn-secondary');

    // Also persists across updateActionButtonsState while stale
    sw.state.gainStripStale = true;
    sw.updateActionButtonsState();
    assert(sw.els.export32Btn.classList.contains('btn-primary'));

    // Unchecking bypassCeiling restores #export-24-btn as btn-primary
    sw.els.bypassCeiling.checked = false;
    sw.updateGainStagingStrip(false);
    assert(sw.els.export24Btn.classList.contains('btn-primary'), '#export-24-btn must restore btn-primary when limiter active');
    assert(sw.els.export32Btn.classList.contains('btn-secondary'));
  }

  // === Item 10 (P10 + P25): #export-status updates on exportJsonPatch & clean importJsonPatchText ===
  {
    const { sw } = await bootApp();
    sw.els.exportFilename.value = 'my_track.wav';
    sw.exportJsonPatch();
    assert.strictEqual(sw.els.cliToolsStatus.textContent, 'Exported my_track_patch.json');

    sw.els.exportFilename.value = '';
    sw.exportJsonPatch();
    assert.strictEqual(sw.els.cliToolsStatus.textContent, 'Exported sacredwaves_patch.json');

    const ok = sw.importJsonPatchText(
      JSON.stringify({ params: { nonlinear: { warmth_drive: 1.5 } } }),
      'clean.json'
    );
    assert.strictEqual(ok, true);
    assert.strictEqual(sw.els.cliToolsStatus.textContent, 'Loaded clean.json (ready to preview or export)');
  }

  // === Item 11 (P26): Waveform hover Peak & RMS dBFS readout and legend labels ===
  {
    const { sw } = await bootApp();
    sw.state.host = makeSlot('host');
    sw.state.outputTelemetry = { durationSec: 1.0, peakDbfs: -1.9, rmsDbfs: -8.0 };
    sw.state.waveformEnvelope = [{ inPeak: 0.5, outPeak: 0.8, inRms: 0.25, outRms: 0.4 }];
    sw.setCanvasView('waveform', false);
    assert.strictEqual(sw.els.legendHostLabel.textContent, 'Input Host (outer Peak / inner RMS)');
    assert.strictEqual(sw.els.legendSculptedLabel.textContent, 'Sculpted Output (outer Peak / inner RMS)');
    assert(sw.defaultCanvasReadoutText().includes('Peak & RMS dBFS'), sw.defaultCanvasReadoutText());

    sw.updateReadoutForIndex(0);
    assert(
      sw.els.canvasHoverReadout.textContent.includes('In Peak -6.0 / RMS -12.0 · Out Peak -1.9 / RMS -8.0 dBFS'),
      sw.els.canvasHoverReadout.textContent
    );

    sw.setCanvasView('spectrum', false);
    assert.strictEqual(sw.els.legendHostLabel.textContent, 'Input Host');
    assert.strictEqual(sw.els.legendSculptedLabel.textContent, 'Sculpted Output');
  }

  // === Item 13 (P07): Clean off-center double-click reset on range sliders ===
  {
    // Case A: pointerdown -> input -> change -> pointerdown -> dblclick
    const { sw } = await bootApp();
    const row = sw.sliderRows().find((r) => r.dataset.param === 'warmth_drive');
    const wrap = row.querySelector('.range-wrap');
    const input = row.querySelector('input[type="range"]');

    // Set initial non-zero value
    input.value = '0.4';
    input.dispatchEvent({ type: 'input' });
    const initialVal = sw.collectRawState().params.nonlinear.warmth_drive;
    assert(initialVal > 0.05, 'initial warmth_drive must be non-zero');
    sw.state.undoStack.length = 0;

    // Off-center click sequence before dblclick
    input.dispatchEvent({ type: 'pointerdown', clientX: 200 });
    input.value = '0.8';
    input.dispatchEvent({ type: 'input' });
    input.dispatchEvent({ type: 'change' });
    input.dispatchEvent({ type: 'pointerdown', clientX: 200 });
    wrap.dispatchEvent({ type: 'dblclick' });

    assert.strictEqual(Number(input.value), 0, 'dblclick must reset slider to default 0');
    assert.strictEqual(sw.state.undoStack.length, 1, 'off-center dblclick must collapse into 1 undo entry');
    sw.undoParamEdit();
    assert(Math.abs(sw.collectRawState().params.nonlinear.warmth_drive - initialVal) < 1e-6, 'single Cmd+Z must restore initialVal');

    // Case B: pointerdown -> input -> dblclick -> delayed change
    sw.state.undoStack.length = 0;
    input.value = '0.4';
    input.dispatchEvent({ type: 'input' });
    sw.state.undoStack.length = 0;
    input.dispatchEvent({ type: 'pointerdown', clientX: 210 });
    input.value = '0.8';
    input.dispatchEvent({ type: 'input' });
    wrap.dispatchEvent({ type: 'dblclick' });
    input.dispatchEvent({ type: 'change' });
    assert.strictEqual(Number(input.value), 0);
    assert.strictEqual(sw.state.undoStack.length, 1, 'delayed change after dblclick must NOT push extra undo entry');
    sw.undoParamEdit();
    assert(Math.abs(sw.collectRawState().params.nonlinear.warmth_drive - initialVal) < 1e-6);

    // Case C: Real drag (>= 3px pointermove) -> change -> immediate dblclick keeps 2 undo entries
    sw.state.undoStack.length = 0;
    input.value = '0.4';
    input.dispatchEvent({ type: 'input' });
    sw.state.undoStack.length = 0;
    input.dispatchEvent({ type: 'pointerdown', clientX: 100 });
    input.dispatchEvent({ type: 'pointermove', clientX: 140 });
    input.value = '0.8';
    input.dispatchEvent({ type: 'input' });
    input.dispatchEvent({ type: 'change' });
    input.dispatchEvent({ type: 'pointerdown', clientX: 140 });
    wrap.dispatchEvent({ type: 'dblclick' });
    assert.strictEqual(Number(input.value), 0);
    assert.strictEqual(sw.state.undoStack.length, 2, 'real drag followed by dblclick must keep 2 undo entries');
  }

  // === Item 13 Case D (Live Challenger regression): unfocused off-center dblclick + focus + Cmd+Z + blur ===
  {
    const { sw, fakeDocument } = await bootApp();
    const row = sw.sliderRows().find((r) => r.dataset.param === 'warmth_drive');
    const wrap = row.querySelector('.range-wrap');
    const input = row.querySelector('input[type="range"]');

    // Start unfocused at 4.00x Drive (input.value = "1")
    fakeDocument.activeElement = null;
    input.value = '1';
    input.dispatchEvent({ type: 'input' });
    assert.strictEqual(sw.collectRawState().params.nonlinear.warmth_drive, 4);
    sw.state.undoStack.length = 0;

    // Exact browser sequence for unfocused off-center dblclick:
    // pointerdown -> input (seek to 0.76) -> focus -> change -> pointerdown -> dblclick
    input.dispatchEvent({ type: 'pointerdown', clientX: 250 });
    input.value = '0.76';
    input.dispatchEvent({ type: 'input' });
    fakeDocument.activeElement = input;
    input.dispatchEvent({ type: 'focus' });
    input.dispatchEvent({ type: 'change' });
    input.dispatchEvent({ type: 'pointerdown', clientX: 250 });
    wrap.dispatchEvent({ type: 'dblclick' });

    assert.strictEqual(Number(input.value), 0, 'dblclick must reset slider to 0');
    assert.strictEqual(sw.state.undoStack.length, 1, 'undoStack must have only 1 entry (pre-gesture 4.0)');

    // Dispatch real Cmd+Z keydown on document, then blur
    fakeDocument.dispatchEvent({ type: 'keydown', metaKey: true, key: 'z' });
    fakeDocument.activeElement = fakeDocument.body;
    input.dispatchEvent({ type: 'blur' });

    assert.strictEqual(input.value, '1', 'single Cmd+Z must restore input.value === "1"');
    assert.strictEqual(sw.collectRawState().params.nonlinear.warmth_drive, 4, 'single Cmd+Z must restore 4.00x Drive');
    assert.strictEqual(sw.state.undoStack.length, 0, 'undoStack must have zero leaked intermediate seek snapshots');

    // Also verify blur BEFORE Cmd+Z does not leak kbSnapBefore
    fakeDocument.activeElement = null;
    input.value = '1';
    input.dispatchEvent({ type: 'input' });
    sw.state.undoStack.length = 0;
    input.dispatchEvent({ type: 'pointerdown', clientX: 250 });
    input.value = '0.76';
    input.dispatchEvent({ type: 'input' });
    fakeDocument.activeElement = input;
    input.dispatchEvent({ type: 'focus' });
    input.dispatchEvent({ type: 'change' });
    input.dispatchEvent({ type: 'pointerdown', clientX: 250 });
    wrap.dispatchEvent({ type: 'dblclick' });
    fakeDocument.activeElement = fakeDocument.body;
    input.dispatchEvent({ type: 'blur' });
    assert.strictEqual(sw.state.undoStack.length, 1, 'blur after dblclick must not push intermediate seek snapshot');
    fakeDocument.dispatchEvent({ type: 'keydown', ctrlKey: true, key: 'z' });
    assert.strictEqual(input.value, '1');
    assert.strictEqual(sw.collectRawState().params.nonlinear.warmth_drive, 4);
    assert.strictEqual(sw.state.undoStack.length, 0);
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
        "Round 33 Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

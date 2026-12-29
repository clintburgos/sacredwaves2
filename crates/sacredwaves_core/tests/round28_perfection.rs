//! Black-box Round 28 acceptance and regression tests covering plain-English metric tooltips, musician-friendly slider readouts, CLI wording and canonical JSON docs, Stage-to-Phase mapping, hidden-donor scaling exclusion, and cancelled-preview request-ID guards.

#![warn(missing_docs)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[test]
fn round28_static_ui_cli_readme_design_spec_and_types_contracts() {
    let index_html = include_str!("../web/index.html");
    let app_js = include_str!("../web/app.js");
    let readme = include_str!("../../../README.md");
    let design_spec = include_str!("../../../DESIGN_SPEC.md");
    let types_rs = include_str!("../src/types.rs");
    let cli_main = include_str!("../../sacredwaves_cli/src/main.rs");

    // Item 2 (P02 + P19): Initial web/index.html slider readouts & #help-clash_unified cents copy.
    assert!(
        index_html.contains(
            r#"id="v-pitch_shift_erb" title="Click to type exact value · Double-click / Alt+Click slider or press R to reset"><span class="sr-only">Edit Pitch Shift: </span><span class="s-val-text">0.0 st</span>"#
        ),
        "initial #v-pitch_shift_erb must be '0.0 st' without raw ERB clutter"
    );
    assert!(
        !index_html.contains("0.0 st (~0.00 ERB)"),
        "web/index.html must not contain stale '0.0 st (~0.00 ERB)'"
    );
    assert!(
        index_html.contains(
            r#"id="v-clash_unified" title="Click to type exact value · Double-click / Alt+Click slider or press R to reset"><span class="sr-only">Edit Chord Smooth to Clash: </span><span class="s-val-text">0.00 Neutral</span>"#
        ),
        "initial #v-clash_unified must be '0.00 Neutral'"
    );
    assert!(
        !index_html.contains("0.00 Neutral (0.00 ERB)"),
        "web/index.html must not contain stale '0.00 Neutral (0.00 ERB)'"
    );
    assert!(
        index_html.contains(
            "(the ~¢ readout shows how far nearby chord tones can nudge in musical cents — 100¢ = 1 semitone)"
        ),
        "#help-clash_unified must explain ~¢ readout in musical cents"
    );

    // Item 3 (P02): Warmer musician-first CLI wording in sacredwaves_cli/src/main.rs.
    assert!(
        !cli_main.contains("Tape vibrato/pitch-flutter volatility multiplier"),
        "stale '--micro-drift' flutter volatility phrasing must be absent from main.rs"
    );
    assert!(
        !cli_main.contains("(vibrato/flutter scale)"),
        "stale '(vibrato/flutter scale)' legend must be absent from main.rs"
    );
    assert_eq!(
        cli_main
            .matches("Tape vibrato & natural pitch-wobble depth multiplier (default: 1.0)")
            .count(),
        3,
        "sculpt --help, chimera --help, and stems --help must all document the musician-first --micro-drift description"
    );
    assert_eq!(
        cli_main.matches("(vibrato & pitch-wobble depth)").count(),
        2,
        "both presets --full and recipes --full Key legends must use '(vibrato & pitch-wobble depth)'"
    );
    assert!(
        cli_main.contains("DRIFT = Stage 1 --drift (donor vibrato & pitch-wobble)"),
        "recipes --full Key legend must update Stage 1 DRIFT description"
    );
    assert!(
        cli_main.contains(
            "PARAMETER RANGES (CLI flag | What it does | JSON key | nominal -> --extreme):"
        ),
        "format_ranges_table() must expose the plain-English 'What it does' column"
    );
    for label in [
        "Chord smooth <-> clash",
        "Tape/tube warmth character",
        "Small-speaker bass harmonics",
        "Vibrato & wobble depth",
        "Body Stage 4 FX mix",
        "Hits Stage 4 FX mix",
        "Dust Stage 4 FX mix",
    ] {
        assert!(
            cli_main.contains(label),
            "plain_label_for_param() missing musician-first label '{label}'"
        );
    }
    assert!(
        !cli_main.contains("nonlinear FX") && !cli_main.contains("nonlinear mix"),
        "main.rs must avoid 'nonlinear FX' / 'nonlinear mix' phrasing"
    );
    assert_eq!(
        cli_main
            .matches("Columns (see plain-English Key below, or run 'sacredwaves presets --cards' for 80-column cards or 'sacredwaves presets <name>' for a single-preset card):")
            .count(),
        2,
        "both print_presets_full_table and print_recipes_full_table must include the !quiet musician header note"
    );

    // Item 4 (P23): README.md & main.rs help presets canonical JSON alignment.
    let get_patch_hdr = readme
        .find("**`GET /api/patch` (`200 OK`, header `X-Active-Patch-Version`):**")
        .expect("GET /api/patch section in README.md");
    let post_patch_hdr = readme
        .find("**`POST /api/patch` Request & Response")
        .expect("POST /api/patch section in README.md");
    let get_patch_block = &readme[get_patch_hdr..post_patch_hdr];
    assert!(
        !get_patch_block.contains("sub_lock") && !get_patch_block.contains("blend_clash"),
        "README.md GET /api/patch JSON example must omit sub_lock and blend_clash:\n{get_patch_block}"
    );
    assert!(
        readme.contains("**Canonical keys vs. v0.1 mirror:** `psycho.dissonance_gravity` and `psycho.sub_clean_strength` are canonical"),
        "README.md must preserve the Canonical keys vs. v0.1 mirror bullet"
    );
    for needle in [
        "All canonical JSON outputs (`GET /api/presets`, `GET /api/patch`, `POST /api/export` sidecars, Web UI patch export, and CLI `--write-patch` / `--json`) emit only canonical `psycho.sub_clean_strength` and `psycho.dissonance_gravity` (omitting `macros.sub_lock` and `macros.blend_clash`)",
        "while incoming JSON patch mergers (`--params-json`, `POST /api/patch`, `POST /api/preview`) and Rust `SculptParams` fields still accept `macros.sub_lock` and `macros.blend_clash` as deprecated auto-synced v0.1 compatibility mirrors",
    ] {
        assert!(
            readme.contains(needle),
            "README.md missing canonical JSON mirror note: {needle}"
        );
    }
    for needle in [
        "All canonical JSON outputs (GET /api/presets, GET /api/patch, POST /api/export sidecars,",
        "Web UI patch export, and CLI --write-patch / --json) emit only canonical",
        "psycho.sub_clean_strength and psycho.dissonance_gravity (omitting macros.sub_lock and",
        "macros.blend_clash), while incoming JSON patch mergers (--params-json, POST /api/patch,",
        "POST /api/preview) and Rust SculptParams fields still accept macros.sub_lock and",
        "macros.blend_clash as deprecated auto-synced v0.1 compatibility mirrors",
    ] {
        assert!(
            cli_main.contains(needle),
            "main.rs help presets JSON MIRRORS block missing '{needle}'"
        );
    }

    // Item 5 (P23): Explicit 5-row Execution Stage <-> Design Phase table in DESIGN_SPEC.md & types.rs docs.
    let roadmap_pos = design_spec
        .find("### In-Scope Phased Roadmap")
        .expect("In-Scope Phased Roadmap heading in DESIGN_SPEC.md");
    let phase1_pos = design_spec
        .find("1. **Phase 1")
        .expect("1. **Phase 1 in DESIGN_SPEC.md");
    let table_slice = &design_spec[roadmap_pos..phase1_pos];
    for row_needle in [
        "| Execution / UI Stage | Design Phase | Rust Struct / Module | Signal-Flow Rationale |",
        "| **Stage 1** | Phase 4 | `ChimeraParams` / `chimera.rs` |",
        "| **Stage 2** | Phase 1 | `MacroControls` / `macro_lenses.rs` |",
        "| **Stage 3** | Phase 3 | `PsychoParams` / `psychoacoustics.rs` |",
        "| **Stage 4** | Phase 2 | `NonlinearParams` / `nonlinear_chamber.rs` |",
        "| **Stage 5** | Output | `LayerMask` + `output_gain_db` / `resynth.rs` |",
    ] {
        assert!(
            table_slice.contains(row_needle),
            "DESIGN_SPEC.md roadmap section missing mapping row '{row_needle}'"
        );
    }

    for doc_needle in [
        "/// Execution Stage 2 (Design Phase 1) macro levers operating in ERB coordinates and layer gains.",
        "/// Execution Stage 4 (Design Phase 2) nonlinear chamber parameters for per-layer squeeze, warmth, fracture, and coupling.",
        "/// Execution Stage 3 (Design Phase 3) psychoacoustic and cochlear illusion controls.",
        "/// Execution Stage 1 (Design Phase 4) cross-sound chimera morphology grafting controls.",
        "resolved symmetrically relative to `base_sub_lock` by `SculptParams::effective_sub_lock()`",
        "resolved symmetrically relative to `base_dissonance` by `SculptParams::effective_dissonance_gravity()`",
    ] {
        assert!(
            types_rs.contains(doc_needle),
            "types.rs missing expected stage/symmetry doc comment: {doc_needle}"
        );
    }
    assert_eq!(
        types_rs
            .matches(
                "omitted from canonical CLI/HTTP/Web JSON outputs and retained solely for Rust v0.1 struct and incoming JSON patch compatibility"
            )
            .count(),
        2,
        "MacroControls::sub_lock and MacroControls::blend_clash must both state canonical JSON omission"
    );

    // Item 7 (P30): Static check for post-await reqId guards and cancel handler increment in app.js.
    let cancel_idx = app_js
        .find("els.cancelPreviewBtn.addEventListener(\"click\"")
        .expect("cancelPreviewBtn listener in app.js");
    let cancel_block = &app_js[cancel_idx..cancel_idx + 240];
    assert!(
        cancel_block.contains("state.activePreviewReqId += 1;"),
        "cancelPreviewBtn listener must increment state.activePreviewReqId"
    );
}

#[test]
fn web_ui_round28_behavioral_harness() {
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
    setLineDash(d) { this._dash = [...d]; },
    measureText(s) { return { width: String(s).length * 7 }; },
    fillText(text, x, y, maxWidth) {
      drawLog.texts.push({ text: String(text), x, y, maxWidth, textAlign: this.textAlign });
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
    this.files = [];
    this.open = false;
    this.paused = true;
    this.currentTime = 0;
    this.duration = NaN;
    this.src = '';
    this.clientWidth = 800;
    this.clientHeight = 260;
    this._ctxLog = { rects: [], strokes: [], texts: [] };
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

function makeHeaders(map = {}) {
  const lower = Object.fromEntries(Object.entries(map).map(([k, v]) => [k.toLowerCase(), String(v)]));
  return { get: (k) => lower[String(k).toLowerCase()] ?? null };
}

function deferred() {
  let resolve, reject;
  const promise = new Promise((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
}

async function bootApp({ customFetch = null, customResume = null } = {}) {
  const byId = new Map();
  const sliderRows = [];
  const allClasses = new Map();
  const storage = new Map();
  const getEl = (id, tag = 'div') => {
    if (!byId.has(id)) byId.set(id, new FakeElement(tag, id));
    return byId.get(id);
  };

  getEl('auto-preview', 'input').checked = false;

  // Wire .metric parent elements parsed from web/index.html around #m-* elements.
  const metricRegex = /<div class="metric" title="([^"]+)">[\s\S]*?<dd id="([^"]+)">/g;
  let mm;
  while ((mm = metricRegex.exec(html)) !== null) {
    const [, tip, ddId] = mm;
    const card = new FakeElement('div', '');
    card.classList.add('metric');
    card.setAttribute('title', tip);
    const dd = getEl(ddId, 'dd');
    card.appendChild(dd);
  }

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
    if (url === '/api/presets') return { ok: true, status: 200, headers: makeHeaders(), json: async () => defaultPresetsPayload };
    if (url === '/api/fixtures') return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({ fixtures: [], exports: [] }) };
    if (url === '/api/slots') return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({ slots: [] }) };
    if (url.startsWith('/api/patch')) return { ok: true, status: 200, headers: makeHeaders({ 'X-Active-Patch-Version': '0' }), json: async () => baseDefaults };
    return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({}), arrayBuffer: async () => new ArrayBuffer(16) };
  };

  const fakeWindow = {
    devicePixelRatio: 1,
    addEventListener() {},
    matchMedia: () => ({ matches: false }),
    AudioContext: class {
      constructor() { this.destination = {}; this.currentTime = 0; this.state = customResume ? 'suspended' : 'running'; }
      createGain() { return { gain: { value: 1, setValueAtTime() {}, setTargetAtTime() {}, cancelScheduledValues() {} }, connect() {}, disconnect() {} }; }
      createBiquadFilter() { return { type: '', frequency: { value: 0 }, Q: { value: 0 }, connect() {}, disconnect() {} }; }
      createBufferSource() { return { buffer: null, loop: false, connect() {}, start() {}, stop() {}, disconnect() {}, onended: null }; }
      decodeAudioData() { return Promise.resolve({ duration: 1.0, sampleRate: 44100, numberOfChannels: 2, length: 44100, getChannelData: () => new Float32Array(44100) }); }
      resume() {
        this.state = 'running';
        return customResume ? customResume() : Promise.resolve();
      }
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
    AbortController: class {
      constructor() { this.signal = { aborted: false }; }
      abort() { this.signal.aborted = true; }
    },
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
      state, els, sliderRows,
      renderTelemetry, formatValue, setSliderModelValue, updateSliderDisplay,
      setExtremePhysics, setMode, drawHistogram, renderPreview,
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
  const sw = await bootApp();

  // === Item 1 (P02): Plain-English .metric card tooltips preserved pre- and post-render ===
  const hostSlot = {
    id: 'host',
    path: 'demo:corner1_percussive',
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
  };

  sw.state.sculptedProfile = null;
  sw.renderTelemetry(hostSlot);
  assert.strictEqual(
    sw.els.mCentroid.title,
    'Perceptual brightness center (~Hz and ERB inner-ear coordinate) (12.00 ERB)'
  );
  assert.strictEqual(
    sw.els.mSpread.title,
    'Frequency width across inner-ear ERB critical bands (4.00 ERB)'
  );
  assert.strictEqual(
    sw.els.mDrift.title,
    'Average vibrato and micro-pitch wobble across Body tones (0.0500 ERB)'
  );

  sw.state.sculptedProfile = {
    centroidErb: 14.5,
    spreadErb: 5.25,
    driftVolatility: 0.1234,
    subBassRatio: 0.25,
    transientDensityHz: 3.0,
    subLrCorr: 0.88,
    inputSubLrCorr: 0.9,
  };
  sw.renderTelemetry(hostSlot);
  assert.strictEqual(
    sw.els.mCentroid.title,
    'Perceptual brightness center (~Hz and ERB inner-ear coordinate) (12.00 → 14.50 ERB)'
  );
  assert.strictEqual(
    sw.els.mSpread.title,
    'Frequency width across inner-ear ERB critical bands (4.00 → 5.25 ERB)'
  );
  assert.strictEqual(
    sw.els.mDrift.title,
    'Average vibrato and micro-pitch wobble across Body tones (0.0500 → 0.1234 ERB)'
  );

  // === Item 2 (P02 + P19): Slider readouts & hover titles ===
  const pitchRow = sw.sliderRows().find((r) => r.dataset.param === 'pitch_shift_erb');
  const clashRow = sw.sliderRows().find((r) => r.dataset.param === 'clash_unified');
  const pitchBtn = pitchRow.querySelector('.s-val');
  const clashBtn = clashRow.querySelector('.s-val');

  // Semitones mode: zero raw ERB in visible readout, ear-bands when non-zero, ERB in title
  sw.state.pitchUnit = 'st';
  assert.strictEqual(sw.formatValue('pitch_shift_erb', 0), '0.0 st');
  assert.strictEqual(sw.formatValue('pitch_shift_erb', -0.002), '0.0 st');
  assert.strictEqual(sw.formatValue('pitch_shift_erb', 12), '+12.0 st (~+5.53 ear-bands)');
  assert(!sw.formatValue('pitch_shift_erb', 12).includes('ERB'));
  sw.setSliderModelValue(pitchRow, 12, false);
  sw.updateSliderDisplay(pitchRow);
  assert.strictEqual(pitchBtn.querySelector('.s-val-text').textContent, '+12.0 st (~+5.53 ear-bands)');
  assert(pitchBtn.title.includes('ERB ear-band shift'));

  // ERB mode unchanged
  sw.state.pitchUnit = 'erb';
  assert.strictEqual(sw.formatValue('pitch_shift_erb', 0), '0.00 ERB (~0.0 st)');
  assert.strictEqual(sw.formatValue('pitch_shift_erb', 2.5), '+2.50 ERB (~+5.6 st)');
  sw.state.pitchUnit = 'st';

  // clash_unified cents readout + critical-band nudge hover tooltip + extreme cap
  sw.setExtremePhysics(false, { notifyClamp: false });
  assert.strictEqual(sw.formatValue('clash_unified', 0), '0.00 Neutral');
  assert.strictEqual(sw.formatValue('clash_unified', 0.45), '+0.45 Clash (~31¢)');
  assert.strictEqual(sw.formatValue('clash_unified', -0.45), '-0.45 Smooth (~31¢)');
  assert.strictEqual(sw.formatValue('clash_unified', 6), '+6.00 Clash (~337¢)');
  sw.setExtremePhysics(true, { notifyClamp: false });
  assert.strictEqual(sw.formatValue('clash_unified', 20), '+20.00 Clash (~878¢)');
  sw.setExtremePhysics(false, { notifyClamp: false });

  sw.setSliderModelValue(clashRow, 0.45, false);
  sw.updateSliderDisplay(clashRow);
  assert.strictEqual(clashBtn.querySelector('.s-val-text').textContent, '+0.45 Clash (~31¢)');
  assert.strictEqual(
    clashBtn.title,
    'Click to type exact value · Double-click / Alt+Click slider or press R to reset · Max critical-band pitch nudge: ~31¢ (~0.14 ERB ear-bands at 1 kHz)'
  );
  sw.setSliderModelValue(clashRow, 0, false);
  sw.updateSliderDisplay(clashRow);
  assert.strictEqual(clashBtn.querySelector('.s-val-text').textContent, '0.00 Neutral');
  assert.strictEqual(
    clashBtn.title,
    'Click to type exact value · Double-click / Alt+Click slider or press R to reset'
  );

  // === Item 6 (P26): Hidden Donor must not affect sharedMax in Single Sound mode ===
  sw.state.canvasView = 'spectrum';
  sw.state.scaleMode = 'shared';
  sw.state.host = {
    ...hostSlot,
    profile: { ...hostSlot.profile, band_energy_histogram: Array(48).fill(0.25) },
  };
  sw.state.sculptedHistogram = Array(48).fill(0.25);

  const snapshotSpectrum = () => {
    sw.els.canvas._ctxLog.rects.length = 0;
    sw.els.canvas._ctxLog.strokes.length = 0;
    sw.els.canvas._ctxLog.texts.length = 0;
    sw.drawHistogram();
    return {
      rects: sw.els.canvas._ctxLog.rects.map((r) => ({ h: Number(r.h.toFixed(4)), y: Number(r.y.toFixed(4)) })),
      donorStrokes: sw.els.canvas._ctxLog.strokes.filter((s) => s.strokeStyle === '#f59e0b').length,
      dbLabels: sw.els.canvas._ctxLog.texts.filter((t) => t.text.endsWith('dB')).map((t) => t.text),
    };
  };

  sw.setMode('single');
  sw.state.donor = null;
  const baselineSingle = snapshotSpectrum();
  assert.strictEqual(baselineSingle.donorStrokes, 0);

  // Hidden high-amplitude Donor (10.0 >> 0.25) in Single Sound mode MUST leave Host/Sculpted & Y-axis identical
  sw.state.donor = {
    ...hostSlot,
    id: 'donor',
    profile: { ...hostSlot.profile, band_energy_histogram: Array(48).fill(10.0) },
  };
  const singleWithHiddenDonor = snapshotSpectrum();
  assert.deepStrictEqual(singleWithHiddenDonor, baselineSingle);
  assert.deepStrictEqual(singleWithHiddenDonor.dbLabels, ['0dB', '-12dB', '-24dB', '-36dB', '-48dB']);

  // In Chimera mode, Donor IS shown and sharedMax scales up to +16.0dB headroom
  sw.setMode('chimera');
  const chimeraWithDonor = snapshotSpectrum();
  assert.strictEqual(chimeraWithDonor.donorStrokes, 1);
  assert(
    chimeraWithDonor.dbLabels[0].startsWith('+16.'),
    `expected +16.0dB top tick in Chimera mode, got: ${JSON.stringify(chimeraWithDonor.dbLabels)}`
  );
  assert.notDeepStrictEqual(chimeraWithDonor.rects.slice(0, 48), baselineSingle.rects.slice(0, 48));

  // Unloaded Host + loaded Donor in Single mode shows Donor stroke
  sw.setMode('single');
  sw.state.host = null;
  sw.state.sculptedHistogram = [];
  const unloadedHostWithDonor = snapshotSpectrum();
  assert.strictEqual(unloadedHostWithDonor.donorStrokes, 1, 'expected Donor stroke when Host is unloaded');

  // Waveform view invariance against hidden Donor buffer in Single mode
  sw.state.canvasView = 'waveform';
  sw.state.scaleMode = 'shared';
  sw.state.host = hostSlot;
  sw.state.dryAudioBuffer = {
    numberOfChannels: 1,
    length: 256,
    getChannelData: () => new Float32Array(256).fill(0.5),
  };
  sw.state.waveformEnvelope = Array(32).fill({ inPeak: 0.5, outPeak: 0.5, inRms: 0.3, outRms: 0.3 });
  sw.state.donorAudioBuffer = null;
  sw.els.canvas._ctxLog.rects.length = 0;
  sw.els.canvas._ctxLog.texts.length = 0;
  sw.drawHistogram();
  const wfBaseRects = sw.els.canvas._ctxLog.rects.map((r) => Number(r.h.toFixed(4)));
  const wfBaseTexts = sw.els.canvas._ctxLog.texts.map((t) => t.text);

  sw.state.donorAudioBuffer = {
    numberOfChannels: 1,
    length: 256,
    getChannelData: () => new Float32Array(256).fill(8.0),
  };
  sw.els.canvas._ctxLog.rects.length = 0;
  sw.els.canvas._ctxLog.texts.length = 0;
  sw.drawHistogram();
  assert.deepStrictEqual(
    sw.els.canvas._ctxLog.rects.map((r) => Number(r.h.toFixed(4))),
    wfBaseRects,
    'hidden Donor audio buffer must not alter waveform bars in Single mode'
  );
  assert.deepStrictEqual(
    sw.els.canvas._ctxLog.texts.map((t) => t.text),
    wfBaseTexts,
    'hidden Donor audio buffer must not alter waveform Y-axis in Single mode'
  );

  // === Item 7 (P30): Cancel race — activePreviewReqId increment & post-await guards ===
  // Case A: Cancel while await fetch("/api/preview") is still pending, then stale fetch resolves
  let previewFetchDeferred = null;
  const swCancelFetch = await bootApp({
    customFetch: (url) => {
      if (url === '/api/preview') {
        previewFetchDeferred = deferred();
        return previewFetchDeferred.promise;
      }
      return null;
    },
  });
  swCancelFetch.state.host = hostSlot;
  swCancelFetch.state.outputTelemetry = null;
  const reqBeforeCancel = swCancelFetch.state.activePreviewReqId;
  const renderPromiseA = swCancelFetch.renderPreview({ autoPlay: false });
  assert.strictEqual(swCancelFetch.state.activePreviewReqId, reqBeforeCancel + 1);

  await swCancelFetch.els.cancelPreviewBtn.click();
  assert.strictEqual(
    swCancelFetch.state.activePreviewReqId,
    reqBeforeCancel + 2,
    '#cancel-preview-btn click must increment state.activePreviewReqId'
  );
  assert.strictEqual(swCancelFetch.els.renderMs.textContent, 'Render: Cancelled');

  // Now resolve the stale fetch response; renderPreview must exit immediately without mutating state
  previewFetchDeferred.resolve({
    ok: true,
    status: 200,
    headers: makeHeaders({
      'X-Render-Ms': '88.0',
      'X-Output-Duration-Sec': '1.0',
      'X-Output-Peak-Dbfs': '-0.5',
      'X-Output-Rms-Dbfs': '-8.0',
    }),
    arrayBuffer: async () => new ArrayBuffer(32),
  });
  await renderPromiseA;
  assert.strictEqual(swCancelFetch.els.renderMs.textContent, 'Render: Cancelled');
  assert.strictEqual(swCancelFetch.state.outputTelemetry, null);

  // Case B: Cancel while await startWebAudioPlayback() (ctx.resume()) is pending, then resume resolves
  let resumeDeferred = null;
  const swCancelPlay = await bootApp({
    customFetch: (url) => {
      if (url === '/api/preview') {
        return Promise.resolve({
          ok: true,
          status: 200,
          headers: makeHeaders({
            'X-Render-Ms': '15.2',
            'X-Output-Duration-Sec': '1.0',
            'X-Output-Peak-Dbfs': '-2.0',
            'X-Output-Rms-Dbfs': '-12.0',
          }),
          arrayBuffer: async () => new ArrayBuffer(32),
        });
      }
      return null;
    },
    customResume: () => {
      resumeDeferred = deferred();
      return resumeDeferred.promise;
    },
  });
  swCancelPlay.state.host = hostSlot;
  const renderPromiseB = swCancelPlay.renderPreview({ autoPlay: true });
  // Wait for fetch -> decodeAudioData -> startWebAudioPlayback -> ctx.resume()
  for (let i = 0; i < 20 && !resumeDeferred; i++) {
    await new Promise((r) => setTimeout(r, 0));
  }
  assert(resumeDeferred, 'expected renderPreview to reach await startWebAudioPlayback (ctx.resume)');
  const reqAtResume = swCancelPlay.state.activePreviewReqId;

  await swCancelPlay.els.cancelPreviewBtn.click();
  assert.strictEqual(swCancelPlay.state.activePreviewReqId, reqAtResume + 1);
  assert.strictEqual(swCancelPlay.els.renderMs.textContent, 'Render: Cancelled');
  const snapshotTelemetryAfterCancel = JSON.stringify(swCancelPlay.state.outputTelemetry);

  resumeDeferred.resolve();
  await renderPromiseB;
  assert.strictEqual(swCancelPlay.els.renderMs.textContent, 'Render: Cancelled');
  assert.strictEqual(
    JSON.stringify(swCancelPlay.state.outputTelemetry),
    snapshotTelemetryAfterCancel,
    'state.outputTelemetry must remain unmutated after stale startWebAudioPlayback resolves'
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
        "Web UI Round 28 Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

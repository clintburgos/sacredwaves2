//! Black-box Round 25 acceptance and regression tests covering plain-English solo copy, batch directory docs, canonical JSON formatting, Web UI accessibility/precision/layout/lineage contracts, and cross-platform CI invariants.

#![warn(missing_docs)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use sacredwaves_core::presets::{
    builtin_presets, find_preset, format_canonical_sculpt_params_json, format_sculpt_params_json,
    parse_sculpt_patch_json,
};
use sacredwaves_core::SculptParams;

#[test]
fn round25_solo_preset_descriptions_and_readme_replace_layermask_jargon() {
    for slug in ["05_body_only", "06_dust_only", "06b_hits_only"] {
        let spec = find_preset(slug).unwrap_or_else(|| panic!("missing preset {slug}"));
        assert!(
            spec.description
                .contains("to apply a non-destructive layer solo on top of any --preset."),
            "{slug} description must use plain 'layer solo' copy, got: {}",
            spec.description
        );
        assert!(
            !spec.description.contains("LayerMask solo"),
            "{slug} description must not contain 'LayerMask solo': {}",
            spec.description
        );
    }

    for spec in builtin_presets() {
        assert!(
            !spec.description.contains("LayerMask solo"),
            "preset {} description must not contain 'LayerMask solo'",
            spec.slug
        );
    }

    let readme = include_str!("../../../README.md");
    assert!(
        readme.contains("applies a non-destructive layer solo on top of any `--preset`"),
        "README.md solo tip must use plain 'layer solo' copy"
    );
    assert!(
        !readme.contains("LayerMask solo"),
        "README.md must not contain 'LayerMask solo'"
    );
}

#[test]
fn round25_readme_documents_top_level_directory_scan_and_subdirectories() {
    let readme = include_str!("../../../README.md");
    assert!(
        readme.contains("top-level supported audio files")
            && readme.contains("sorted alphabetically")
            && readme.contains("pack/kicks pack/snares")
            && readme.contains("pack/*/"),
        "README.md batch notes must document top-level folder scan, alphabetical order, and subdirectory usage"
    );
}

#[test]
fn round25_canonical_sculpt_params_json_omits_deprecated_mirrors_and_roundtrips() {
    let mut p_preset =
        SculptParams::from_preset("07_psycho_dissonance_sublock").expect("preset 07");
    let canon_preset = format_canonical_sculpt_params_json(&p_preset);
    assert!(
        !canon_preset.contains(r#""sub_lock":"#) && !canon_preset.contains(r#""blend_clash":"#),
        "canonical JSON must omit macros.sub_lock and macros.blend_clash:\n{canon_preset}"
    );
    assert!(
        canon_preset.contains(r#""dissonance_gravity":0.75"#)
            && canon_preset.contains(r#""sub_clean_strength":1"#),
        "canonical JSON must emit canonical psycho fields:\n{canon_preset}"
    );
    let (rt_preset, _) =
        parse_sculpt_patch_json(&canon_preset).expect("round-trip canonical preset JSON");
    assert!((rt_preset.psycho.dissonance_gravity - 0.75).abs() < 1e-12);
    assert!((rt_preset.macros.blend_clash - 0.75).abs() < 1e-12);
    assert!((rt_preset.psycho.sub_clean_strength - 1.0).abs() < 1e-12);
    assert!((rt_preset.macros.sub_lock - 1.0).abs() < 1e-12);

    // Mirror-only mutation in Rust must still emit synced effective values under canonical psycho.* keys.
    p_preset.macros.blend_clash = -0.35;
    p_preset.macros.sub_lock = 0.4;
    let canon_mut = format_canonical_sculpt_params_json(&p_preset);
    assert!(
        !canon_mut.contains(r#""sub_lock":"#) && !canon_mut.contains(r#""blend_clash":"#),
        "canonical JSON must omit macros mirrors even after mirror mutation:\n{canon_mut}"
    );
    assert!(
        canon_mut.contains(r#""dissonance_gravity":-0.35"#)
            && canon_mut.contains(r#""sub_clean_strength":0.4"#),
        "canonical JSON must emit effective synced values in psycho.*:\n{canon_mut}"
    );
    let (rt_mut, _) =
        parse_sculpt_patch_json(&canon_mut).expect("round-trip mutated canonical JSON");
    assert!((rt_mut.psycho.dissonance_gravity - (-0.35)).abs() < 1e-12);
    assert!((rt_mut.macros.blend_clash - (-0.35)).abs() < 1e-12);
    assert!((rt_mut.psycho.sub_clean_strength - 0.4).abs() < 1e-12);
    assert!((rt_mut.macros.sub_lock - 0.4).abs() < 1e-12);

    // Backwards-compatible format_sculpt_params_json / SculptParams::to_json() preserves mirrors.
    let compat_json = format_sculpt_params_json(&p_preset);
    assert_eq!(compat_json, p_preset.to_json());
    assert!(
        compat_json.contains(r#""sub_lock":0.4"#)
            && compat_json.contains(r#""blend_clash":-0.35"#),
        "format_sculpt_params_json must preserve v0.1 mirrors for API compatibility:\n{compat_json}"
    );
}

#[test]
fn round25_web_ui_aria_and_topbar_css_static_contracts() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");

    // P16: initial #pitch-unit-toggle aria-label + preset group role="group" & aria-labelledby.
    assert!(
        index_html.contains(
            r#"<button type="button" id="pitch-unit-toggle" class="unit-toggle-btn" aria-pressed="true" aria-label="Pitch Mode: Semitones (activate to switch to ERB Warp)" title="In-Tune Musical Pitch Mode — keeps chords &amp; intervals harmonic (--pitch-semitones)">Semitones</button>"#
        ),
        "#pitch-unit-toggle initial aria-label must match Semitones mode copy"
    );
    assert!(
        index_html.contains(r#"<span class="preset-lbl" id="preset-group-lbl">Sculpt Presets:</span>"#)
            && index_html.contains(r#"<div id="preset-buttons" class="preset-buttons preset-groups" role="group" aria-labelledby="preset-group-lbl"></div>"#),
        "#preset-buttons must have role='group' and aria-labelledby='preset-group-lbl'"
    );
    assert!(
        index_html.contains(r#"<span class="preset-lbl" id="recipe-group-lbl">Chimera Recipes:</span>"#)
            && index_html.contains(r#"<div id="recipe-buttons" class="preset-buttons" role="group" aria-labelledby="recipe-group-lbl"></div>"#),
        "#recipe-buttons must have role='group' and aria-labelledby='recipe-group-lbl'"
    );
    assert!(
        index_html.contains(r#"<span class="preset-lbl" id="user-preset-group-lbl">User Presets:</span>"#)
            && index_html.contains(r#"<div id="user-preset-buttons" class="preset-buttons" role="group" aria-labelledby="user-preset-group-lbl"></div>"#),
        "#user-preset-buttons must have role='group' and aria-labelledby='user-preset-group-lbl'"
    );

    // P27: single-row .topbar layout above 1180px while preserving @media (max-width: 1180px) wrap.
    let media_1180 = style_css
        .find("@media (max-width: 1180px)")
        .expect("missing @media (max-width: 1180px) in style.css");
    let base_css = &style_css[..media_1180];

    let extract_rule = |src: &str, selector: &str| -> String {
        let needle = format!("{selector} {{");
        let start = src
            .find(&needle)
            .unwrap_or_else(|| panic!("missing CSS rule {needle}"));
        let rest = &src[start..];
        let end = rest.find('}').expect("closing brace for CSS rule");
        rest[..=end].to_string()
    };

    let topbar_rule = extract_rule(base_css, ".topbar");
    assert!(
        topbar_rule.contains("flex-wrap: nowrap;") && !topbar_rule.contains("flex-wrap: wrap;"),
        "base .topbar must use flex-wrap: nowrap;\n{topbar_rule}"
    );
    let brand_rule = extract_rule(base_css, ".brand");
    assert!(
        brand_rule.contains("flex: 1 1 auto;") && brand_rule.contains("min-width: 0;"),
        "base .brand must include flex: 1 1 auto; and min-width: 0;\n{brand_rule}"
    );
    let brand_mark_rule = extract_rule(base_css, ".brand-mark");
    assert!(
        brand_mark_rule.contains("flex: 0 0 auto;"),
        "base .brand-mark must include flex: 0 0 auto;\n{brand_mark_rule}"
    );
    let controls_rule = extract_rule(base_css, ".topbar-controls");
    assert!(
        controls_rule.contains("flex-wrap: nowrap;")
            && controls_rule.contains("flex: 0 0 auto;")
            && !controls_rule.contains("flex-wrap: wrap;"),
        "base .topbar-controls must use flex-wrap: nowrap; and flex: 0 0 auto;\n{controls_rule}"
    );

    let media_block = &style_css[media_1180..];
    assert!(
        media_block.contains(".topbar,")
            && media_block.contains(".topbar-controls,")
            && media_block.contains("flex-wrap: wrap;"),
        "@media (max-width: 1180px) must keep wrapping .topbar and .topbar-controls"
    );
}

#[test]
fn web_ui_round25_behavioral_harness() {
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
const lofiParams = clone(baseDefaults);
lofiParams.macros.tone_body_tilt = -0.45;
lofiParams.nonlinear.warmth_drive = 1.15;

const recipeChimera = {
  alignment: 'loop',
  body_from_donor: 0.8,
  drift_from_donor: 0.25,
  transients_from_donor: 0,
  dust_from_donor: 0.5,
  extreme_physics: false,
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
  presets: [
    { slug: '01_unedited_rebuild', name: 'Unedited Rebuild', description: 'Ref', params: clone(baseDefaults) },
    { slug: '09_dusty_lofi_cassette', name: 'Dusty Lo-Fi Cassette', description: 'Lo-Fi', params: lofiParams },
  ],
  chimera_recipes: [
    {
      slug: 'body_x_drum_hits',
      name: 'Body × Drum Hits',
      description: 'Recipe',
      chimera: recipeChimera,
      params: clone(baseDefaults),
    },
  ],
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
  const hostFile = getEl('host-file', 'input');
  hostFile.type = 'file';
  const donorFile = getEl('donor-file', 'input');
  donorFile.type = 'file';
  const exportFilename = getEl('export-filename', 'input');
  exportFilename.type = 'text';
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

  const fetchHandler = async (url) => {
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
      state, els, sliderRows, setPitchUnit, formatValue, setSliderModelValue,
      updateSliderDisplay, updateSlotUi, updateActionButtonsState,
      buildDescriptiveBounceLabel, setMode, applySculptParams, applyChimeraParams,
      __initPromise: init(),
    };\n})();`
  );

  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;
  return { sw, fakeDocument, hostFile, donorFile, exportFilename };
}

(async () => {
  const { sw, fakeDocument, hostFile, donorFile, exportFilename } = await bootFreshApp();

  // === Item 3 (P16): Dynamic #pitch-unit-toggle aria-label & file-input global shortcuts ===
  assert.strictEqual(
    sw.els.pitchUnitToggle.getAttribute('aria-label'),
    'Pitch Mode: Semitones (activate to switch to ERB Warp)'
  );
  sw.setPitchUnit('erb', false);
  assert.strictEqual(
    sw.els.pitchUnitToggle.getAttribute('aria-label'),
    'Pitch Mode: ERB Warp (activate to switch to Semitones)'
  );
  sw.setPitchUnit('st', false);
  assert.strictEqual(
    sw.els.pitchUnitToggle.getAttribute('aria-label'),
    'Pitch Mode: Semitones (activate to switch to ERB Warp)'
  );

  // Set up loaded audio + buffers so A/B/N shortcuts can switch modes.
  sw.updateSlotUi('host', makeSlotPayload('host', 'demo:corner1_percussive'));
  sw.state.dryAudioBuffer = { duration: 1.0, length: 44100, sampleRate: 44100, numberOfChannels: 2, getChannelData: () => new Float32Array(44100) };
  sw.state.wetAudioBuffer = { duration: 1.0, length: 44100, sampleRate: 44100, numberOfChannels: 2, getChannelData: () => new Float32Array(44100) };
  sw.state.previewBlobUrl = 'webaudio:32f';
  sw.updateActionButtonsState();

  for (const fileEl of [hostFile, donorFile]) {
    fakeDocument.activeElement = fileEl;
    assert.strictEqual(sw.state.isPlaying, false);

    // Space must return early without preventDefault or starting playback so native file picker works.
    let spacePrevented = false;
    fakeDocument.dispatchEvent({
      type: 'keydown',
      key: ' ',
      shiftKey: false,
      metaKey: false,
      ctrlKey: false,
      altKey: false,
      preventDefault() { spacePrevented = true; },
    });
    assert.strictEqual(spacePrevented, false, `Space on #${fileEl.id} must not call preventDefault`);
    assert.strictEqual(sw.state.isPlaying, false, `Space on #${fileEl.id} must not toggle playback`);

    // A, B, N, 1-3, ?, Shift+R must fire when focus is on input[type="file"].
    fakeDocument.dispatchEvent({ type: 'keydown', key: 'a', shiftKey: false, metaKey: false, ctrlKey: false, altKey: false, preventDefault() {} });
    assert.strictEqual(sw.state.abMode, 'dry', `key 'a' on #${fileEl.id} must switch to dry`);

    fakeDocument.dispatchEvent({ type: 'keydown', key: 'n', shiftKey: false, metaKey: false, ctrlKey: false, altKey: false, preventDefault() {} });
    assert.strictEqual(sw.state.abMode, 'null', `key 'n' on #${fileEl.id} must switch to null`);

    fakeDocument.dispatchEvent({ type: 'keydown', key: 'b', shiftKey: false, metaKey: false, ctrlKey: false, altKey: false, preventDefault() {} });
    assert.strictEqual(sw.state.abMode, 'wet', `key 'b' on #${fileEl.id} must switch to wet`);

    fakeDocument.dispatchEvent({ type: 'keydown', key: '1', shiftKey: false, metaKey: false, ctrlKey: false, altKey: false, preventDefault() {} });
    assert.deepStrictEqual(
      { tonal: sw.state.solo.tonal, hits: sw.state.solo.transients, dust: sw.state.solo.dust },
      { tonal: true, hits: false, dust: false },
      `key '1' on #${fileEl.id} must solo Body`
    );

    fakeDocument.dispatchEvent({ type: 'keydown', key: '2', shiftKey: false, metaKey: false, ctrlKey: false, altKey: false, preventDefault() {} });
    assert.deepStrictEqual(
      { tonal: sw.state.solo.tonal, hits: sw.state.solo.transients, dust: sw.state.solo.dust },
      { tonal: true, hits: true, dust: false },
      `key '2' on #${fileEl.id} must toggle Hits solo`
    );

    fakeDocument.dispatchEvent({ type: 'keydown', key: '3', shiftKey: false, metaKey: false, ctrlKey: false, altKey: false, preventDefault() {} });
    assert.deepStrictEqual(
      { tonal: sw.state.solo.tonal, hits: sw.state.solo.transients, dust: sw.state.solo.dust },
      { tonal: true, hits: true, dust: true },
      `key '3' on #${fileEl.id} must toggle Dust solo`
    );

    const tiltRow = sw.sliderRows().find((r) => r.dataset.param === 'tone_body_tilt');
    sw.setSliderModelValue(tiltRow, 0.5, false);
    fakeDocument.dispatchEvent({ type: 'keydown', key: 'R', shiftKey: true, metaKey: false, ctrlKey: false, altKey: false, preventDefault() {} });
    assert.strictEqual(Number(tiltRow.querySelector('input[type="range"]').value), 0, `Shift+R on #${fileEl.id} must reset sliders`);
    assert.deepStrictEqual(
      { tonal: sw.state.solo.tonal, hits: sw.state.solo.transients, dust: sw.state.solo.dust },
      { tonal: false, hits: false, dust: false },
      `Shift+R on #${fileEl.id} must reset solo flags`
    );

    assert.strictEqual(sw.els.shortcutsModal.open, false);
    fakeDocument.dispatchEvent({ type: 'keydown', key: '?', shiftKey: true, metaKey: false, ctrlKey: false, altKey: false, preventDefault() {} });
    assert.strictEqual(sw.els.shortcutsModal.open, true, `key '?' on #${fileEl.id} must open shortcuts modal`);
    fakeDocument.dispatchEvent({ type: 'keydown', key: '?', shiftKey: true, metaKey: false, ctrlKey: false, altKey: false, preventDefault() {} });
    assert.strictEqual(sw.els.shortcutsModal.open, false);
  }

  // Regular text input still blocks global shortcuts.
  fakeDocument.activeElement = exportFilename;
  fakeDocument.dispatchEvent({ type: 'keydown', key: 'a', shiftKey: false, metaKey: false, ctrlKey: false, altKey: false, preventDefault() {} });
  assert.strictEqual(sw.state.abMode, 'wet', 'text input focus must still block global shortcuts');
  fakeDocument.activeElement = null;

  // === Item 4 (P19): Unmodified pointerdown preserves exactModelVal/step="any"; input clears it; sub-tenth squeeze_ratio & output_gain_db ===
  const sqRow = sw.sliderRows().find((r) => r.dataset.param === 'squeeze_ratio');
  const sqInput = sqRow.querySelector('input[type="range"]');
  const gainRow = sw.sliderRows().find((r) => r.dataset.param === 'output_gain_db');
  const gainInput = gainRow.querySelector('input[type="range"]');
  const tsRow = sw.sliderRows().find((r) => r.dataset.param === 'time_stretch');
  const tsInput = tsRow.querySelector('input[type="range"]');
  assert(sqRow && sqInput && gainRow && gainInput && tsRow && tsInput);

  sqRow.dataset.exactModelVal = '2.5004';
  sqInput.step = 'any';
  sqInput.value = '0.5';
  sqInput.dispatchEvent({
    type: 'pointerdown',
    shiftKey: false,
    altKey: false,
    clientX: 100,
    pointerId: 1,
    preventDefault() {},
    stopPropagation() {},
  });
  assert.strictEqual(sqInput.step, 'any', 'unmodified pointerdown must keep step="any" when exactModelVal is set');
  assert.strictEqual(sqRow.dataset.exactModelVal, '2.5004', 'unmodified pointerdown must preserve exactModelVal');

  sqInput.value = '0.55';
  sqInput.dispatchEvent({ type: 'input' });
  assert.strictEqual(sqRow.dataset.exactModelVal, undefined, 'input event must clear exactModelVal');
  assert.strictEqual(sqInput.step, '0.001', 'input event on curved slider must restore uiStep');

  gainRow.dataset.exactModelVal = '-0.005';
  gainInput.step = 'any';
  gainInput.value = '-0.005';
  gainInput.dispatchEvent({
    type: 'pointerdown',
    shiftKey: false,
    altKey: false,
    clientX: 100,
    pointerId: 1,
    preventDefault() {},
    stopPropagation() {},
  });
  assert.strictEqual(gainInput.step, 'any', 'unmodified pointerdown on linear slider must keep step="any" when exactModelVal is set');
  assert.strictEqual(gainRow.dataset.exactModelVal, '-0.005');
  gainInput.value = '0.1';
  gainInput.dispatchEvent({ type: 'input' });
  assert.strictEqual(gainRow.dataset.exactModelVal, undefined);
  assert.strictEqual(gainInput.step, '0.1', 'input event on linear slider must restore coarse step');

  // Unmodified pointerdown WITHOUT exactModelVal restores coarse step.
  delete tsRow.dataset.exactModelVal;
  tsInput.step = 'any';
  tsInput.dispatchEvent({
    type: 'pointerdown',
    shiftKey: false,
    altKey: false,
    clientX: 100,
    pointerId: 1,
    preventDefault() {},
    stopPropagation() {},
  });
  assert.notStrictEqual(tsInput.step, 'any', 'unmodified pointerdown without exactModelVal must restore coarse step');

  // formatValue & updateSliderDisplay sub-tenth + STRETCH_TOL precision checks.
  assert.strictEqual(sw.formatValue('squeeze_ratio', 2.5), '2.5:1');
  assert.strictEqual(sw.formatValue('squeeze_ratio', 2.5002), '2.5:1');
  assert.strictEqual(sw.formatValue('squeeze_ratio', 2.5004), '2.500:1');
  assert.strictEqual(sw.formatValue('squeeze_ratio', 2.501), '2.501:1');
  assert.strictEqual(sw.formatValue('squeeze_ratio', 2.55), '2.55:1');

  assert.strictEqual(sw.formatValue('output_gain_db', 0), '0.0 dB');
  assert.strictEqual(sw.formatValue('output_gain_db', 0.0002), '0.0 dB');
  assert.strictEqual(sw.formatValue('output_gain_db', 0.001), '+0.001 dB');
  assert.strictEqual(sw.formatValue('output_gain_db', -0.005), '-0.005 dB');
  assert.strictEqual(sw.formatValue('output_gain_db', -0.01), '-0.01 dB');

  sw.setSliderModelValue(sqRow, 2.5002, false);
  sw.updateSliderDisplay(sqRow);
  assert.strictEqual(sqRow.classList.contains('is-modified'), false);
  sw.setSliderModelValue(sqRow, 2.5004, false);
  sw.updateSliderDisplay(sqRow);
  assert.strictEqual(sqRow.classList.contains('is-modified'), true);
  assert.strictEqual(sqRow.querySelector('.s-val-text').textContent, '2.500:1');

  sw.setSliderModelValue(gainRow, 0.0002, false);
  sw.updateSliderDisplay(gainRow);
  assert.strictEqual(gainRow.classList.contains('is-modified'), false);
  sw.setSliderModelValue(gainRow, -0.005, false);
  sw.updateSliderDisplay(gainRow);
  assert.strictEqual(gainRow.classList.contains('is-modified'), true);
  assert.strictEqual(gainRow.querySelector('.s-val-text').textContent, '-0.005 dB');

  // === Item 7 (P28): buildDescriptiveBounceLabel Chimera blend/recipe + Sculpt preset ===
  // Reset sliders & masks first.
  for (const r of sw.sliderRows()) {
    sw.setSliderModelValue(r, Number(r.dataset.default || 0), false);
    sw.updateSliderDisplay(r);
  }
  sw.state.solo = { tonal: false, transients: false, dust: false };
  sw.state.mute = { tonal: false, transients: false, dust: false };

  sw.updateSlotUi('donor', makeSlotPayload('donor', 'demo:corner2_polyphonic'));
  sw.setMode('chimera', { persist: false });

  // 1. Clicking a Chimera recipe sets activeRecipeSlug without activePresetSlug.
  const recipeBtn = sw.els.recipeButtons
    .querySelectorAll('.preset-btn')
    .find((b) => b.dataset.slug === 'body_x_drum_hits');
  assert(recipeBtn, 'expected body_x_drum_hits recipe button');
  await recipeBtn.click();
  assert.strictEqual(sw.buildDescriptiveBounceLabel(true), 'Body × Drum Hits');

  // 2. Clicking a Sculpt preset in Chimera mode preserves Stage 1 donor blend -> "Chimera + <Preset Name>".
  const lofiBtn = sw.els.presetButtons
    .querySelectorAll('.preset-btn')
    .find((b) => b.dataset.slug === '09_dusty_lofi_cassette');
  assert(lofiBtn, 'expected 09_dusty_lofi_cassette preset button');
  await lofiBtn.click();
  assert.strictEqual(
    sw.buildDescriptiveBounceLabel(true),
    'Chimera + Dusty Lo-Fi Cassette'
  );

  // 3. When activeRecipeSlug is also present alongside activePresetSlug -> "<Recipe Name> + <Preset Name>".
  sw.state.activeRecipeSlug = 'body_x_drum_hits';
  assert.strictEqual(
    sw.buildDescriptiveBounceLabel(true),
    'Body × Drum Hits + Dusty Lo-Fi Cassette'
  );

  // Stage 2-5 tweak still appends edit badge after Chimera prefix + Preset Name.
  const tiltRow2 = sw.sliderRows().find((r) => r.dataset.param === 'tone_body_tilt');
  sw.setSliderModelValue(tiltRow2, 0.25, false);
  sw.updateSliderDisplay(tiltRow2);
  assert.strictEqual(
    sw.buildDescriptiveBounceLabel(true),
    'Body × Drum Hits + Dusty Lo-Fi Cassette (Donor Body 80%, Donor Drift 25%)'
  );
  // With only one donor slider active, Stage 2-5 edit also appears in the two-item badge summary.
  const driftDonorRow = sw.sliderRows().find((r) => r.dataset.param === 'drift_from_donor');
  const dustDonorRow = sw.sliderRows().find((r) => r.dataset.param === 'dust_from_donor');
  sw.setSliderModelValue(driftDonorRow, 0, false);
  sw.updateSliderDisplay(driftDonorRow);
  sw.setSliderModelValue(dustDonorRow, 0, false);
  sw.updateSliderDisplay(dustDonorRow);
  assert.strictEqual(
    sw.buildDescriptiveBounceLabel(true),
    'Body × Drum Hits + Dusty Lo-Fi Cassette (Donor Body 80%, Tilt +0.25 Bright)'
  );
  sw.setSliderModelValue(tiltRow2, -0.45, false);
  sw.updateSliderDisplay(tiltRow2);

  // 4. Bypassed Chimera omits the Chimera prefix.
  sw.state.bypassed.chimera = true;
  assert.strictEqual(
    sw.buildDescriptiveBounceLabel(true),
    'Dusty Lo-Fi Cassette'
  );

  // 5. Single mode leaves bounce label unchanged.
  sw.state.bypassed.chimera = false;
  sw.setMode('single', { persist: false });
  assert.strictEqual(
    sw.buildDescriptiveBounceLabel(false),
    'Dusty Lo-Fi Cassette'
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
        "Web UI Round 25 Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

#[test]
fn round25_cross_platform_ci_matrix_and_gitattributes() {
    let gitattributes = include_str!("../../../.gitattributes");
    assert!(
        gitattributes.contains("* text=auto eol=lf"),
        ".gitattributes must enforce LF line endings via '* text=auto eol=lf'"
    );

    let ci_yml = include_str!("../../../.github/workflows/ci.yml");
    for needle in [
        "label: ubuntu-latest",
        "os: ubuntu-latest",
        "label: macos-15-intel + aarch64-apple-darwin",
        "os: macos-15-intel",
        "extra_target: aarch64-apple-darwin",
        "label: windows-latest",
        "os: windows-latest",
        "targets: ${{ matrix.extra_target }}",
        "if: runner.os != 'Windows'",
        "shell: bash",
        "Verify Apple Silicon aarch64-apple-darwin target build",
        "if: matrix.extra_target != ''",
        "cargo check --workspace --all-targets --target ${{ matrix.extra_target }}",
        "cargo build --release -p sacredwaves_cli --target ${{ matrix.extra_target }}",
    ] {
        assert!(
            ci_yml.contains(needle),
            ".github/workflows/ci.yml missing required P29 entry '{needle}'"
        );
    }

    let autocrlf_pos = ci_yml
        .find("git config --global core.autocrlf false")
        .expect("ci.yml must configure git core.autocrlf false");
    let checkout_pos = ci_yml
        .find("uses: actions/checkout@v4")
        .expect("ci.yml must use actions/checkout@v4");
    assert!(
        autocrlf_pos < checkout_pos,
        "git config --global core.autocrlf false must run BEFORE actions/checkout@v4"
    );

    let round19 = include_str!("round19_perfection.rs");
    assert!(
        round19.contains("#[cfg(unix)]\n#[test]\nfn install_sh_round19_posix_and_profile_isolation()")
            || round19.contains("#[test]\n#[cfg(unix)]\nfn install_sh_round19_posix_and_profile_isolation()")
            || round19.contains("#[cfg(unix)]\nfn install_sh_round19_posix_and_profile_isolation()"),
        "round19_perfection.rs must gate install_sh_round19_posix_and_profile_isolation with #[cfg(unix)]"
    );
}

//! Black-box Round 34b acceptance and regression tests covering export-status placement and collapse, the CLI/JSON tools drawer, Stage 4/5 desktop grid layout, preset-summary proximity, and short-viewport fold responsiveness.

#![warn(missing_docs)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn extract_balanced_tag<'a>(
    src: &'a str,
    start: usize,
    open_prefix: &str,
    close_tag: &str,
) -> &'a str {
    let slice = &src[start..];
    let mut depth = 0usize;
    let mut idx = 0usize;
    while idx < slice.len() {
        if slice[idx..].starts_with(open_prefix) {
            let next = slice.as_bytes().get(idx + open_prefix.len()).copied();
            if matches!(next, Some(b'>' | b' ' | b'\n' | b'\r' | b'\t')) {
                depth += 1;
            }
            idx += open_prefix.len();
        } else if slice[idx..].starts_with(close_tag) {
            depth = depth.saturating_sub(1);
            idx += close_tag.len();
            if depth == 0 {
                return &slice[..idx];
            }
        } else {
            idx += slice[idx..].chars().next().map_or(1, char::len_utf8);
        }
    }
    panic!("unbalanced tag {open_prefix}..{close_tag}");
}

fn extract_balanced_braces(src: &str, open_brace: usize) -> &str {
    let slice = &src[open_brace..];
    let mut depth = 0usize;
    for (idx, ch) in slice.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return &slice[..=idx];
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced CSS braces");
}

fn extract_css_block<'a>(css: &'a str, selector_needle: &str) -> &'a str {
    let start = css
        .find(selector_needle)
        .unwrap_or_else(|| panic!("missing CSS selector '{selector_needle}'"));
    let brace = css[start..]
        .find('{')
        .map(|off| start + off)
        .unwrap_or_else(|| panic!("missing '{{' for '{selector_needle}'"));
    extract_balanced_braces(css, brace)
}

#[test]
fn round34b_static_html_css_layout_and_proximity_contracts() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");

    // Extract .transport-panel to verify Item 1 (#export-status) and Item 3 (#preset-summary)
    let transport_start = index_html
        .find(r#"<section class="panel transport-panel"#)
        .expect(".transport-panel in index.html");
    let transport_block =
        extract_balanced_tag(index_html, transport_start, "<section", "</section>");

    let toolbar_start = transport_block
        .find(r#"<div class="studio-toolbar">"#)
        .expect(".studio-toolbar inside .transport-panel");
    let toolbar_block = extract_balanced_tag(transport_block, toolbar_start, "<div", "</div>");
    let toolbar_end = toolbar_start + toolbar_block.len();

    let export_status_pos = transport_block
        .find(r#"<div class="export-status" id="export-status" role="status" aria-live="polite"></div>"#)
        .expect("#export-status inside .transport-panel");
    let preset_summary_pos = transport_block
        .find(r#"<div class="preset-summary" id="preset-summary" aria-live="polite">"#)
        .expect("#preset-summary inside .transport-panel");
    let sculpt_presets_pos = transport_block
        .find(r#"id="preset-group-lbl""#)
        .expect("Sculpt Presets label inside .transport-panel");
    let recipe_bar_pos = transport_block
        .find(r#"id="recipe-bar""#)
        .expect("#recipe-bar inside .transport-panel");

    // Item 1 (P01) + Item 3 (P17): exact vertical order inside .transport-panel
    assert!(
        toolbar_end < export_status_pos
            && export_status_pos < preset_summary_pos
            && preset_summary_pos < sculpt_presets_pos
            && sculpt_presets_pos < recipe_bar_pos,
        "expected order: .studio-toolbar -> #export-status -> #preset-summary -> Sculpt Presets -> Chimera Recipes"
    );
    let between_toolbar_and_summary = &transport_block[toolbar_end..preset_summary_pos];
    assert!(
        !between_toolbar_and_summary.contains(r#"class="preset-bar""#),
        "no .preset-bar may appear between .studio-toolbar and #preset-summary"
    );
    let between_summary_and_sculpt = &transport_block[preset_summary_pos..sculpt_presets_pos];
    assert!(
        between_summary_and_sculpt.contains(r#"class="preset-bar""#),
        "Sculpt Presets .preset-bar must immediately follow #preset-summary"
    );

    // Item 1 (P01) CSS: .export-status preserves white-space: pre-wrap; and #export-status:empty collapses
    let export_status_rule = extract_css_block(style_css, ".export-status {");
    assert!(
        export_status_rule.contains("white-space: pre-wrap;"),
        ".export-status must preserve white-space: pre-wrap;"
    );
    let export_a_pos = style_css
        .find(".export-status a {")
        .expect(".export-status a rule");
    let empty_pos = style_css
        .find("#export-status:empty {")
        .expect("#export-status:empty rule");
    let chambers_pos = style_css
        .find(".chambers-grid {")
        .expect(".chambers-grid rule");
    assert!(
        export_a_pos < empty_pos && empty_pos < chambers_pos,
        "#export-status:empty must sit directly after .export-status a and before .chambers-grid"
    );
    let export_empty_rule = extract_css_block(style_css, "#export-status:empty {");
    assert!(
        export_empty_rule.contains("display: none;"),
        "#export-status:empty must set display: none;"
    );

    // Item 2 (P02+P01): #cli-tools-drawer inside .tools-bar, default closed, wrapping all 7 controls
    let tools_start = transport_block
        .find(r#"<div class="tools-bar">"#)
        .expect(".tools-bar inside .transport-panel");
    let tools_block = extract_balanced_tag(transport_block, tools_start, "<div", "</div>");
    let drawer_start = tools_block
        .find(r#"<details class="cli-tools-drawer" id="cli-tools-drawer">"#)
        .expect("#cli-tools-drawer inside .tools-bar");
    let drawer_block = extract_balanced_tag(tools_block, drawer_start, "<details", "</details>");
    let drawer_open_tag_end = drawer_block.find('>').expect("closing '>' of <details>");
    assert!(
        !drawer_block[..drawer_open_tag_end].contains(" open"),
        "#cli-tools-drawer must default closed without an open attribute"
    );
    assert!(
        drawer_block.contains(
            r#"<summary class="btn btn-ghost btn-compact">CLI &amp; JSON Tools</summary>"#
        ),
        "#cli-tools-drawer must include expected <summary>"
    );

    let drawer_body_start = drawer_block
        .find(r#"<div class="cli-tools-drawer-body">"#)
        .expect(".cli-tools-drawer-body inside #cli-tools-drawer");
    let drawer_body = extract_balanced_tag(drawer_block, drawer_body_start, "<div", "</div>");
    for control_id in [
        "copy-cli-btn",
        "copy-json-patch-btn",
        "paste-patch-btn",
        "export-patch-btn",
        "import-patch-btn",
        "import-patch-file",
        "pull-patch-btn",
        "toggle-cli-hints-btn",
    ] {
        assert!(
            drawer_body.contains(&format!(r#"id="{control_id}""#)),
            "expected #{control_id} inside .cli-tools-drawer-body"
        );
    }
    assert!(
        !index_html.contains(r#"id="paste-json-patch-btn""#),
        "must preserve id=\"paste-patch-btn\" instead of renaming to paste-json-patch-btn"
    );

    let reset_pos_in_tools = tools_block
        .find(r#"id="reset-identity-btn""#)
        .expect("#reset-identity-btn inside .tools-bar");
    assert!(
        reset_pos_in_tools > drawer_start + drawer_block.len(),
        "#reset-identity-btn must sit outside </details> inside .tools-bar"
    );

    // Item 2 CSS: drawer styling + desktop 2-col chambers + Stage 1/4/5 full-width + Stage 5 2-col row
    assert!(style_css.contains(".cli-tools-drawer {"));
    assert!(style_css.contains(".cli-tools-drawer[open]"));
    let drawer_body_css = extract_css_block(style_css, ".cli-tools-drawer-body {");
    for decl in ["display: flex;", "flex-wrap: wrap;", "align-items: center;"] {
        assert!(
            drawer_body_css.contains(decl),
            ".cli-tools-drawer-body missing '{decl}':\n{drawer_body_css}"
        );
    }

    let chambers_grid_css = extract_css_block(style_css, ".chambers-grid {");
    assert!(
        chambers_grid_css.contains("grid-template-columns: repeat(2, minmax(0, 1fr));"),
        "desktop .chambers-grid must use 2 columns:\n{chambers_grid_css}"
    );
    assert!(
        !style_css.contains("grid-column: 1 / span 2;"),
        "legacy #chamber-nonlinear 1 / span 2 rule must be replaced by 1 / -1"
    );

    let full_span_needle = "#chimera-panel,\n#chamber-nonlinear,\n#chamber-output {";
    let full_span_css = extract_css_block(style_css, full_span_needle);
    assert!(
        full_span_css.contains("grid-column: 1 / -1;"),
        "Stages 1, 4, 5 must span full width (1 / -1):\n{full_span_css}"
    );

    let media_820_css = extract_css_block(style_css, "@media (max-width: 820px) {");
    assert!(
        media_820_css.contains("grid-template-columns: 1fr;")
            && media_820_css.contains("grid-column: auto;"),
        "@media (max-width: 820px) must reset .chambers-grid to 1fr and grid-column: auto"
    );

    let media_901_css = extract_css_block(style_css, "@media (min-width: 901px) {");
    assert!(
        media_901_css.contains("#chamber-output .sliders-list")
            && media_901_css.contains("display: grid;")
            && media_901_css.contains("grid-template-columns: repeat(2, minmax(0, 1fr));")
            && media_901_css.contains("#chamber-output .sliders-list > .slider-row")
            && media_901_css.contains("#chamber-output .sliders-list > .ceiling-check")
            && media_901_css.contains("#chamber-output .sliders-list > .check-help"),
        "@media (min-width: 901px) must lay out #chamber-output .sliders-list in 2 columns:\n{media_901_css}"
    );

    // Lockstep selector & HTML direct-child checks
    assert!(
        style_css.contains(".chamber-panel.is-bypassed > .sliders-list > .ceiling-check {"),
        "must preserve .chamber-panel.is-bypassed > .sliders-list > .ceiling-check selector"
    );
    let output_start = index_html
        .find(r#"id="chamber-output""#)
        .expect("#chamber-output in index.html");
    let output_block = extract_balanced_tag(index_html, output_start, "<section", "</section>");
    let output_sliders_start = output_block
        .find(r#"<div class="sliders-list">"#)
        .expect(".sliders-list inside #chamber-output");
    let output_sliders = extract_balanced_tag(output_block, output_sliders_start, "<div", "</div>");
    assert!(
        output_sliders.contains(r#"<label class="ceiling-check""#),
        ".ceiling-check must remain inside #chamber-output > .sliders-list"
    );

    let sliders_list_pos = style_css
        .find(".sliders-list {")
        .expect(".sliders-list rule");
    let sliders_2col_pos = style_css
        .find(".sliders-list.sliders-list-2col {")
        .expect(".sliders-list.sliders-list-2col rule");
    assert!(sliders_list_pos < sliders_2col_pos);
    assert!(style_css.contains("#chimera-panel.is-active .chamber-actions {"));
    assert!(style_css.contains("@media (max-width: 1360px) and (min-width: 1181px) {"));

    // Item 4 (P27+P04): @media (max-height: 820px) ordering, selectors, and vertical tightening
    let height_820_pos = style_css
        .find("@media (max-height: 820px) {")
        .expect("@media (max-height: 820px) in style.css");
    let height_820_narrow_pos = style_css
        .find("@media (max-height: 820px) and (max-width: 1180px) {")
        .expect("@media (max-height: 820px) and (max-width: 1180px) in style.css");
    let reduced_motion_pos = style_css
        .find("@media (prefers-reduced-motion: reduce) {")
        .expect("@media (prefers-reduced-motion: reduce) in style.css");
    for width_mq in [
        "@media (max-width: 1400px) {",
        "@media (max-width: 1180px) {",
        "@media (max-width: 900px) {",
        "@media (max-width: 820px) {",
        "@media (max-width: 760px) {",
        "@media (max-width: 540px) {",
    ] {
        let w_pos = style_css
            .find(width_mq)
            .unwrap_or_else(|| panic!("missing {width_mq}"));
        assert!(
            w_pos < height_820_pos,
            "{width_mq} must appear before @media (max-height: 820px)"
        );
    }
    assert!(
        height_820_pos < height_820_narrow_pos && height_820_narrow_pos < reduced_motion_pos,
        "@media (max-height: 820px) blocks must appear before @media (prefers-reduced-motion: reduce)"
    );

    let height_820_css = extract_css_block(style_css, "@media (max-height: 820px) {");
    for needle in [
        ".shell,\n  .app-shell",
        ".topbar",
        ".onboarding-banner",
        ".sticky-strip-row",
        ".signal-breadcrumb",
        ".slot-panel",
        ".file-drop,\n  .dropzone",
        "flex-wrap: nowrap;",
        ".telemetry-panel",
        "#erb-canvas",
    ] {
        assert!(
            height_820_css.contains(needle),
            "@media (max-height: 820px) missing '{needle}':\n{height_820_css}"
        );
    }
    let erb_height_rule = extract_css_block(height_820_css, "#erb-canvas {");
    assert!(
        erb_height_rule.contains("height: 144px;"),
        "@media (max-height: 820px) must compact #erb-canvas to 144px:\n{erb_height_rule}"
    );

    let height_820_narrow_css = extract_css_block(
        style_css,
        "@media (max-height: 820px) and (max-width: 1180px) {",
    );
    for needle in [
        ".topbar",
        ".onboarding-banner",
        ".slot-panel",
        "#erb-canvas",
    ] {
        assert!(
            height_820_narrow_css.contains(needle),
            "@media (max-height: 820px) and (max-width: 1180px) missing '{needle}'"
        );
    }
    let narrow_erb_rule = extract_css_block(height_820_narrow_css, "#erb-canvas {");
    assert!(
        narrow_erb_rule.contains("height: 136px;"),
        "@media (max-height: 820px) and (max-width: 1180px) must compact #erb-canvas to 136px"
    );
}

#[test]
fn round34b_cli_tools_drawer_and_paste_patch_node_stdin_tests() {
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
    measureText(s) { return { width: String(s).length * 6.5 }; },
    fillText() {}, createLinearGradient() { return { addColorStop() {} }; },
    strokeStyle: '', fillStyle: '', font: '', textAlign: '', textBaseline: '', lineWidth: 1,
  };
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
    this.inert = false;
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
    this.clientWidth = 840;
    this.clientHeight = 144;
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
  get options() { return []; }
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
  closest() { return null; }
  querySelector(sel) {
    if (sel === 'input[type="range"]') return this.children.find((c) => c.tagName === 'INPUT' && c.type === 'range') || null;
    if (sel === '.s-val') return this.children.find((c) => c.classList.contains('s-val')) || null;
    if (sel === '.lock-pin') return this.children.find((c) => c.classList.contains('lock-pin')) || null;
    if (sel === 'label') return this.children.find((c) => c.tagName === 'LABEL') || null;
    return null;
  }
  querySelectorAll() { return []; }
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

function makePresetsPayload() {
  return {
    schema_version: 1,
    defaults: clone(baseDefaults),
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
        dispersion_stretch: [0.25, 3, 0.01],
        time_stretch: [0.25, 8, 0.01],
        tone_body_tilt: [-1, 1, 0.01],
        micro_drift_scale: [0, 3, 0.01],
        hit_punch: [0, 3, 0.01],
        tonal_mix: [0, 2, 0.01],
        dust_mix: [0, 2.5, 0.01],
        sub_clean_strength: [0, 1, 0.01],
        sub_clean_cutoff_hz: [40, 160, 1],
        dissonance_gravity: [-1, 1, 0.01],
        roughness_boost: [0, 2, 0.01],
        missing_fundamental: [0, 1, 0.01],
        squeeze_amount: [0, 1, 0.01],
        squeeze_ratio: [1, 16, 0.1],
        warmth_drive: [0, 4, 0.01],
        warmth_asymmetry: [-1, 1, 0.01],
        fracture_steps: [0, 1, 0.01],
        transient_duck_tonal: [0, 1, 0.01],
        duck_dust: [0, 1, 0.01],
        duck_release_ms: [20, 500, 1],
        tonal_excite_dust: [0, 1, 0.01],
        tonal_nonlinear: [0, 1, 0.01],
        transient_nonlinear: [0, 1, 0.01],
        dust_nonlinear: [0, 1, 0.01],
        output_gain_db: [-24, 12, 0.1],
      },
      extreme: {
        pitch_shift_erb: [-24, 24, 0.01],
        pitch_shift_semitones: [-48, 48, 0.1],
        dispersion_stretch: [0.05, 8, 0.01],
        time_stretch: [0.1, 12, 0.01],
        output_gain_db: [-36, 24, 0.1],
        warmth_drive: [0, 8, 0.01],
      },
    },
  };
}

const sharedStorage = new Map();

async function bootApp({ preserveStorage = false } = {}) {
  if (!preserveStorage) sharedStorage.clear();
  const byId = new Map();
  const sliderRows = [];
  const fakeDocument = {
    body: null,
    activeElement: null,
    getElementById(id) {
      let tag = 'div';
      if (id.includes('btn') || id.startsWith('v-')) tag = 'button';
      if (id === 'cli-tools-drawer') tag = 'details';
      if (id.includes('dialog')) tag = 'dialog';
      if (id === 'paste-patch-textarea') tag = 'textarea';
      if (id === 'erb-canvas') tag = 'canvas';
      if (id === 'preview-audio') tag = 'audio';
      if (['host-fixture', 'donor-fixture', 'chimera-alignment', 'stem-bit-depth', 'mutate-intensity'].includes(id)) {
        tag = 'select';
      }
      if ([
        'auto-preview', 'rms-level-match', 'loop-toggle', 'extreme-physics',
        'sub-mono-fold', 'preserve-transient-crest', 'bypass-ceiling', 'reset-after-bounce',
      ].includes(id)) {
        tag = 'input';
      }
      const el = getEl(id, tag);
      if (tag === 'input') el.type = 'checkbox';
      return el;
    },
    querySelector(sel) {
      if (sel.startsWith('.slider-row[data-param="')) {
        const p = sel.match(/data-param="([^"]+)"/)?.[1];
        return sliderRows.find((r) => r.dataset.param === p) || null;
      }
      return new FakeElement('div', '', fakeDocument);
    },
    querySelectorAll(sel) {
      if (sel === '.slider-row') return sliderRows;
      return [];
    },
    createElement(tag) { return new FakeElement(tag, '', fakeDocument); },
    createTextNode(txt) { return { nodeType: 3, textContent: String(txt), parentElement: null }; },
    addEventListener() {},
    dispatchEvent() {},
  };
  const getEl = (id, tag = 'div') => {
    if (!byId.has(id)) byId.set(id, new FakeElement(tag, id, fakeDocument));
    return byId.get(id);
  };
  fakeDocument.body = new FakeElement('body', '', fakeDocument);
  getEl('auto-preview', 'input').checked = false;
  getEl('cli-tools-drawer', 'details').open = false;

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
    sliderRows.push(row);
  }

  const sandbox = {
    window: {
      devicePixelRatio: 1,
      matchMedia: () => ({ matches: false }),
      addEventListener() {},
    },
    document: fakeDocument,
    localStorage: {
      getItem: (k) => (sharedStorage.has(k) ? sharedStorage.get(k) : null),
      setItem: (k, v) => sharedStorage.set(k, String(v)),
    },
    performance: { now: () => 1000 },
    AbortController,
    AudioContext: undefined,
    webkitAudioContext: undefined,
    URL: { createObjectURL: () => 'blob:mock', revokeObjectURL() {} },
    Blob: class FakeBlob { constructor(parts, opts) { this.parts = parts; this.opts = opts; } },
    navigator: { clipboard: { writeText: async () => {} } },
    setTimeout,
    clearTimeout,
    setInterval,
    clearInterval,
    fetch: async (url) => {
      if (url === '/api/presets') {
        return { ok: true, status: 200, headers: { get: () => null }, json: async () => makePresetsPayload() };
      }
      if (url === '/api/fixtures') {
        return { ok: true, status: 200, headers: { get: () => null }, json: async () => ({ fixtures: [], exports: [] }) };
      }
      if (url === '/api/slots') {
        return { ok: true, status: 200, headers: { get: () => null }, json: async () => ({ slots: [] }) };
      }
      if (url === '/api/patch') {
        return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => ({}) };
      }
      return { ok: false, status: 404, headers: { get: () => null }, json: async () => ({ error: 'not mocked' }) };
    },
  };
  sandbox.window.document = fakeDocument;
  sandbox.globalThis = sandbox;

  const injectNeedle = '  init();\n})();';
  assert(rawAppJs.includes(injectNeedle), 'expected init() needle at end of web/app.js');
  const instrumented = rawAppJs.replace(
    injectNeedle,
    `\n  globalThis.__sw = { state, els, setShowCliHints, collectRawState, __initPromise: init() };\n})();`
  );

  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;
  return { sw, fakeDocument };
}

(async () => {
  // 1. Default boot: #cli-tools-drawer is closed and showCliHints is false
  {
    const { sw, fakeDocument } = await bootApp();
    assert(sw.els.cliToolsDrawer, 'els.cliToolsDrawer must be wired in app.js');
    assert.strictEqual(sw.state.showCliHints, false);
    assert.strictEqual(sw.els.cliToolsDrawer.open, false);
    assert.strictEqual(fakeDocument.body.classList.contains('show-cli-hints'), false);

    // 2. Clicking #toggle-cli-hints-btn turns showCliHints on AND auto-opens #cli-tools-drawer
    await sw.els.toggleCliHintsBtn.click();
    assert.strictEqual(sw.state.showCliHints, true);
    assert.strictEqual(fakeDocument.body.classList.contains('show-cli-hints'), true);
    assert.strictEqual(sw.els.cliToolsDrawer.open, true);

    // 3. Reloading with localStorage showCliHints: true auto-opens #cli-tools-drawer
    const { sw: reloadedOn, fakeDocument: docOn } = await bootApp({ preserveStorage: true });
    assert.strictEqual(reloadedOn.state.showCliHints, true);
    assert.strictEqual(docOn.body.classList.contains('show-cli-hints'), true);
    assert.strictEqual(reloadedOn.els.cliToolsDrawer.open, true);

    // Disabling hints via click turns showCliHints off without slamming the drawer shut
    await reloadedOn.els.toggleCliHintsBtn.click();
    assert.strictEqual(reloadedOn.state.showCliHints, false);
    assert.strictEqual(docOn.body.classList.contains('show-cli-hints'), false);
    assert.strictEqual(reloadedOn.els.cliToolsDrawer.open, true);

    // Reloading with localStorage showCliHints: false leaves #cli-tools-drawer closed
    const { sw: reloadedOff } = await bootApp({ preserveStorage: true });
    assert.strictEqual(reloadedOff.state.showCliHints, false);
    assert.strictEqual(reloadedOff.els.cliToolsDrawer.open, false);
  }

  // 4. #paste-patch-btn still opens #paste-patch-dialog and loads pasted JSON patch
  {
    const { sw, fakeDocument } = await bootApp();
    assert.strictEqual(sw.els.pastePatchDialog.open, false);
    sw.els.pastePatchTextarea.value = 'stale text';
    sw.els.pastePatchError.hidden = false;
    sw.els.pastePatchError.textContent = 'old error';

    await sw.els.pastePatchBtn.click();
    assert.strictEqual(sw.els.pastePatchDialog.open, true);
    assert.strictEqual(sw.els.pastePatchTextarea.value, '');
    assert.strictEqual(sw.els.pastePatchError.hidden, true);
    assert.strictEqual(sw.els.pastePatchError.textContent, '');
    assert.strictEqual(fakeDocument.activeElement, sw.els.pastePatchTextarea);

    await sw.els.pastePatchCancelBtn.click();
    assert.strictEqual(sw.els.pastePatchDialog.open, false);

    await sw.els.pastePatchBtn.click();
    assert.strictEqual(sw.els.pastePatchDialog.open, true);
    sw.els.pastePatchTextarea.value = JSON.stringify({ macros: { hit_punch: 1.75 } });
    await sw.els.pastePatchLoadBtn.click();
    assert.strictEqual(sw.els.pastePatchDialog.open, false);
    assert.ok(Math.abs(sw.collectRawState().params.macros.hit_punch - 1.75) < 1e-9);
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
        "Round 34b Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

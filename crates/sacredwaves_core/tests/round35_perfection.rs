//! Black-box Round 35 acceptance tests covering DAW drag-out WAV links and unzipped stems, grit tooltip and preset guide grouping, solo/mute exclusivity with the All Layers indicator, CLI drawer status routing, range focus rings and pending-autoplay Space toggles, first Alt-step stretch notches, reversible stem depth promotion, and canvas placeholder contrast.

#![warn(missing_docs)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use sacredwaves_core::presets::{builtin_chimera_recipes, builtin_presets};
use sacredwaves_core::SculptParams;

fn json_escape_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn find_cli_binary() -> Option<PathBuf> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir.parent()?.parent()?;
    let bin_name = format!("sacredwaves{}", std::env::consts::EXE_SUFFIX);
    for profile in ["release", "debug"] {
        let candidate = workspace_root.join("target").join(profile).join(&bin_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn serialize_sculpt_params_json(p: &SculptParams) -> String {
    let opt = |v: Option<f64>| match v {
        Some(n) => format!("{n}"),
        None => "null".to_string(),
    };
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
            "\"dust_mix\":{}",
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
        opt(p.nonlinear.body_squeeze),
        opt(p.nonlinear.hits_squeeze),
        opt(p.nonlinear.dust_squeeze),
        opt(p.nonlinear.body_warmth),
        opt(p.nonlinear.hits_warmth),
        opt(p.nonlinear.dust_warmth),
        p.psycho.dissonance_gravity,
        p.psycho.roughness_boost,
        p.psycho.sub_clean_cutoff_hz,
        p.psycho.sub_clean_strength,
        p.psycho.missing_fundamental,
        p.psycho.sub_mono_fold,
    )
}

fn extract_css_block<'a>(css: &'a str, selector: &str) -> &'a str {
    let start = css
        .find(selector)
        .unwrap_or_else(|| panic!("missing CSS selector {selector}"));
    let end = css[start..].find('}').expect("closing brace") + start;
    &css[start..=end]
}

fn extract_fn<'a>(js: &'a str, signature: &str) -> &'a str {
    let start = js
        .find(signature)
        .unwrap_or_else(|| panic!("missing app.js function {signature}"));
    let end = js[start + signature.len()..]
        .find("\n  }\n")
        .map(|e| start + signature.len() + e + 4)
        .unwrap_or(js.len());
    &js[start..end]
}

#[test]
fn round35_static_html_css_readme_and_cli_contracts() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");
    let app_js = include_str!("../web/app.js");
    let readme = include_str!("../../../README.md");
    let cli_main = include_str!("../../sacredwaves_cli/src/main.rs");

    // P01: #drag-wet-daw-btn sits inside .export-group right after #export-32-btn.
    let drag_tag = r##"<a id="drag-wet-daw-btn" class="btn btn-ghost btn-compact daw-drag-link" href="#" hidden draggable="true" title="Drag rendered Wet WAV directly into Ableton Simpler / DAW / Finder (or click to download)">Drag WAV to DAW</a>"##;
    let export32_pos = index_html
        .find(r#"id="export-32-btn""#)
        .expect("#export-32-btn");
    let drag_pos = index_html.find(drag_tag).expect("#drag-wet-daw-btn tag");
    let group_pos = index_html
        .find(r#"<div class="export-group">"#)
        .expect(".export-group");
    assert!(group_pos < export32_pos && export32_pos < drag_pos);
    assert!(
        !index_html[export32_pos..drag_pos].contains("</div>"),
        "#drag-wet-daw-btn must stay inside .export-group"
    );
    let zip_pos = index_html
        .find(r#"id="export-stems-zip-btn""#)
        .expect("zip btn");
    let stems_pos = index_html
        .find(r#"id="export-stems-btn""#)
        .expect("stems btn");
    assert!(zip_pos < stems_pos);
    assert!(index_html.contains(">Save 3 Stems to Disk (3 WAVs)</button>"));
    for needle in [
        r#"<label for="s-hit_punch">Hits Mix (Punch &amp; Attacks)</label>"#,
        r#"<span class="sr-only">Edit Hits Mix: </span>"#,
        r#"<p class="s-help" id="help-hit_punch">Sets volume of isolated percussive drum attacks (0%–300%) independently of sustained Body tones<span class="cli-hint"> (CLI: <span class="nowrap">--punch</span> · JSON: macros.hit_punch)</span>.</p>"#,
        r#"<div class="metric" title="Audible beating / grit percentage (0% = smooth chords, higher % = grittier harmonic rub)">"#,
        r#"<button type="button" id="clear-sm-btn" class="btn btn-ghost btn-compact active" aria-pressed="true""#,
        r#"id="help-dispersion_stretch""#,
        "ERB Warp",
    ] {
        assert!(index_html.contains(needle), "index.html missing {needle}");
    }
    assert!(app_js.contains(r#"dispersion_stretch: "Bell/Glass","#));
    assert_eq!(index_html.matches(r#"<span class="cli-hint">"#).count(), 39);

    // P10: #cli-tools-status follows .tools-bar at the bottom of .transport-panel.
    let tools_pos = index_html
        .find(r#"<div class="tools-bar">"#)
        .expect(".tools-bar");
    let reset_pos = index_html
        .find(r#"id="reset-identity-btn""#)
        .expect("reset btn");
    let drawer_close = index_html[tools_pos..]
        .find("</details>")
        .expect("drawer close")
        + tools_pos;
    assert!(
        drawer_close < reset_pos,
        "#reset-identity-btn stays outside </details>"
    );
    let status_tag = r#"<div class="export-status cli-tools-status" id="cli-tools-status" role="status" aria-live="polite"></div>"#;
    let status_pos = index_html.find(status_tag).expect("#cli-tools-status");
    let between = &index_html[reset_pos..status_pos];
    assert_eq!(
        between.matches("</div>").count(),
        1,
        "status directly after .tools-bar"
    );
    assert!(index_html[status_pos..]
        .trim_start_matches(status_tag)
        .trim_start()
        .starts_with("</section>"));

    // CSS contracts.
    let drag_css = extract_css_block(style_css, ".daw-drag-link {");
    assert!(drag_css.contains("cursor: grab;") && drag_css.contains("text-decoration: none;"));
    assert!(extract_css_block(style_css, ".daw-drag-link:active {").contains("cursor: grabbing;"));
    let pressed_pos = style_css
        .find(".btn[aria-pressed=\"true\"]")
        .expect(".btn[aria-pressed]");
    let clear_pos = style_css
        .find("#clear-sm-btn.active,\n#clear-sm-btn[aria-pressed=\"true\"] {")
        .expect("#clear-sm-btn active rule");
    assert!(pressed_pos < clear_pos);
    let export_empty = style_css
        .find("#export-status:empty {")
        .expect("#export-status:empty");
    let body_pos = style_css
        .find(".cli-tools-drawer-body {")
        .expect("drawer body");
    let cli_empty = style_css
        .find("#cli-tools-status:empty {")
        .expect("#cli-tools-status:empty");
    let chambers = style_css.find(".chambers-grid {").expect(".chambers-grid");
    assert!(export_empty < chambers && body_pos < cli_empty && cli_empty < chambers);
    assert!(extract_css_block(style_css, "#cli-tools-status:empty {").contains("display: none;"));
    let open_css = extract_css_block(style_css, ".cli-tools-drawer[open] {");
    assert!(open_css.contains("flex-basis: 100%;") && open_css.contains("order: 10;"));
    let focus_css = extract_css_block(style_css, "input[type=\"range\"]:focus-visible {");
    for decl in [
        "outline: 2px solid var(--accent-strong);",
        "outline-offset: 5px;",
        "border-radius: 999px;",
    ] {
        assert!(focus_css.contains(decl), "range focus ring missing {decl}");
    }
    for thumb in ["::-webkit-slider-thumb", "::-moz-range-thumb"] {
        let sel = format!(
            "input[type=\"range\"]:focus-visible{thumb},\n.slider-row.is-modified input[type=\"range\"]:focus-visible{thumb} {{"
        );
        assert!(
            extract_css_block(style_css, &sel)
                .contains("box-shadow: 0 0 0 2px #090c12, 0 0 0 4.5px #7dd3fc;"),
            "missing focus thumb ring for {thumb}"
        );
    }
    assert!(style_css.contains(
        "input[type=\"range\"]:disabled {\n  background: #597096 !important;\n  border-color: #7f99c2;"
    ));
    assert!(!style_css.contains("#4f6384"));

    // app.js invariants and wiring that the DOM harness cannot reach.
    assert!(app_js.contains("const STRETCH_TOL = 0.0004 - 1e-9;"));
    assert!(app_js.contains("if (ev.altKey || ev.shiftKey) {"));
    assert!(app_js.contains("const mult = ev.altKey ? 0.1 : 10;"));
    assert_eq!(app_js.matches("bypassGuard !== true").count(), 4);
    assert!(!app_js.contains("setTimeout(() => triggerBrowserDownload("));
    let bypass_handler_pos = app_js
        .find("applyChamberBypassUi(ch, !state.bypassed[ch]);")
        .expect("chamber bypass handler");
    let sync_pos = app_js[bypass_handler_pos..]
        .find("syncStemDepthWithCeiling();")
        .expect("Stage 5 bypass re-syncs stem depth");
    assert!(
        sync_pos < 200,
        "syncStemDepthWithCeiling must follow the Stage 5 bypass toggle"
    );
    let render_fn = extract_fn(app_js, "async function renderPreview(opts = {}) {");
    assert!(render_fn.contains(r#"state.previewBlobUrl = "webaudio:32f";"#));
    assert!(render_fn.contains("state.wetDownloadBlobUrl ="));
    assert!(render_fn.contains("updateDragWetDawBtn();"));
    assert!(render_fn
        .contains("if (autoPlay && !state.userPausedDuringLoad) state.pendingAutoPlay = true;"));
    assert!(extract_fn(app_js, "async function loadBuiltInDemo() {")
        .contains("state.pendingAutoPlay = true;"));
    assert!(extract_fn(
        app_js,
        "async function startInstantDemoStream(demoSlug, token) {"
    )
    .contains("state.pendingAutoPlay = true;"));
    for fn_sig in [
        "function markGainStripStale() {",
        "function updateSlotUi(slot, data) {",
        "function invalidateChimeraDonorWetState() {",
        "function updateActionButtonsState() {",
        "function setMode(mode, opts = {}) {",
    ] {
        assert!(
            extract_fn(app_js, fn_sig).contains("updateDragWetDawBtn();"),
            "{fn_sig} must refresh #drag-wet-daw-btn"
        );
    }

    // P01 README: one-line PATH chains + collapsed deep-reference sections.
    let mac_start = readme.find("# macOS / Linux:").expect("mac block");
    let win_start = readme.find("# Windows PowerShell").expect("win block");
    let mac_block = &readme[mac_start..win_start];
    let curl_line = mac_block
        .lines()
        .find(|l| l.starts_with("curl -fsSL "))
        .expect("curl line");
    assert!(curl_line.contains(r#"| sh && export PATH="$HOME/.local/bin:$PATH""#));
    assert!(curl_line.contains("shell profile"));
    let build_pos = readme
        .find("#### Build from Source")
        .expect("build from source");
    let local_pos = readme
        .find(r#"./scripts/install.sh && export PATH="$HOME/.local/bin:$PATH""#)
        .expect("local clone PATH chain");
    assert!(local_pos < build_pos);
    let first_details = readme.find("<details>").expect("<details> blocks");
    for open_heading in [
        "## Zero-Assumption Quickstart",
        "### Musician's Plain-English Parameter Cheat Sheet",
        "## Signal Flow & The 3 Physical Morphologies",
        "## CLI Reference",
    ] {
        let pos = readme.find(open_heading).expect(open_heading);
        assert!(
            pos < first_details,
            "{open_heading} must stay open above collapsed sections"
        );
    }
    for heading in [
        "### `analyze --json` Normalization Formulas",
        "## HTTP Workbench API",
        "## Formal Verification (Lean 4 <-> `theorem_gate.rs`)",
        "## Module Map",
    ] {
        let pos = readme.find(&format!("\n{heading}\n")).expect(heading);
        let open = readme[..pos]
            .rfind("<details><summary><strong>")
            .expect("details open");
        let close_before = readme[..pos].rfind("</details>").unwrap_or(0);
        assert!(
            close_before < open,
            "{heading} must sit inside its own <details>"
        );
        assert!(readme[open..pos]
            .trim_end()
            .ends_with("</strong></summary>"));
    }
    assert_eq!(
        readme.matches("<details>").count(),
        readme.matches("</details>").count()
    );

    // P02 CLI: presets --help lists summaries before ranges and JSON MIRRORS.
    let help_start = cli_main
        .find("    sacredwaves presets [<slug_or_name>] [OPTIONS]")
        .expect("presets help arm");
    let help_arm = &cli_main[help_start..help_start + 4000];
    let fmt_pos = help_arm
        .find("{}\n{}\n{}\nJSON MIRRORS:")
        .expect("summaries before JSON MIRRORS");
    let mirrors_end = help_arm[fmt_pos..]
        .find("\",\n")
        .expect("format string end")
        + fmt_pos;
    let args = &help_arm[mirrors_end..];
    let p = args
        .find("format_presets_summary()")
        .expect("presets summary arg");
    let r = args
        .find("format_recipes_summary()")
        .expect("recipes summary arg");
    let t = args.find("format_ranges_table()").expect("ranges arg");
    assert!(p < r && r < t);
}

#[test]
fn round35_cli_presets_help_ordering_live() {
    let Some(bin) = find_cli_binary() else {
        return;
    };
    let out = Command::new(&bin)
        .args(["presets", "--help"])
        .output()
        .expect("run presets --help");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    let positions: Vec<usize> = [
        "OPTIONS:",
        "BUILT-IN PRESETS:",
        "BUILT-IN CHIMERA RECIPES:",
        "PARAMETER RANGES",
        "JSON MIRRORS:",
    ]
    .iter()
    .map(|n| {
        text.find(n)
            .unwrap_or_else(|| panic!("presets --help missing {n}"))
    })
    .collect();
    assert!(
        positions.windows(2).all(|w| w[0] < w[1]),
        "presets --help order must be OPTIONS -> presets -> recipes -> ranges -> JSON MIRRORS:\n{text}"
    );
}

#[test]
fn round35_web_ui_node_stdin_behavioral_contracts() {
    let Ok(ver) = Command::new("node").arg("--version").output() else {
        return;
    };
    if !ver.status.success() {
        return;
    }
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));

    let all_presets_json: String = {
        let items: Vec<String> = builtin_presets()
            .iter()
            .map(|p| {
                format!(
                    "{{\"slug\":{},\"name\":{},\"description\":{},\"params\":{}}}",
                    json_escape_str(p.slug),
                    json_escape_str(p.name),
                    json_escape_str(p.description),
                    serialize_sculpt_params_json(&p.params),
                )
            })
            .collect();
        format!("[{}]", items.join(","))
    };
    let all_recipes_json: String = {
        let items: Vec<String> = builtin_chimera_recipes()
            .iter()
            .map(|r| {
                format!(
                    "{{\"slug\":{},\"name\":{},\"description\":{},\"params\":{},\"chimera\":{{\"alignment\":\"loop\",\"body_from_donor\":{},\"drift_from_donor\":{},\"transients_from_donor\":{},\"dust_from_donor\":{},\"extreme_physics\":{}}}}}",
                    json_escape_str(r.slug),
                    json_escape_str(r.name),
                    json_escape_str(r.description),
                    serialize_sculpt_params_json(&r.params),
                    r.chimera.body_from_donor,
                    r.chimera.drift_from_donor,
                    r.chimera.transients_from_donor,
                    r.chimera.dust_from_donor,
                    r.chimera.extreme_physics,
                )
            })
            .collect();
        format!("[{}]", items.join(","))
    };

    let harness_template = r#"
const fs = require('fs');
const vm = require('vm');
const assert = require('assert');

const html = fs.readFileSync('web/index.html', 'utf8');
const rawAppJs = fs.readFileSync('web/app.js', 'utf8');
const PRESETS_FIXTURE = __PRESETS_FIXTURE__;
const RECIPES_FIXTURE = __RECIPES_FIXTURE__;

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

function makeCanvasCtx(drawLog, withMeasureText = true) {
  const ctx = {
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
    fillText(text, x, y, maxWidth) {
      drawLog.texts.push({
        text: String(text),
        x, y, maxWidth,
        font: this.font,
        textAlign: this.textAlign,
        fillStyle: this.fillStyle,
      });
    },
    createLinearGradient() { return { addColorStop() {} }; },
    strokeStyle: '',
    fillStyle: '',
    font: '',
    textAlign: '',
    lineWidth: 1,
  };
  if (withMeasureText) {
    ctx.measureText = (txt) => {
      drawLog.measureFontLog.push(ctx.font);
      return { width: String(txt).length * 6.0 };
    };
  }
  return ctx;
}

class FakeElement {
  constructor(tag = 'div', id = '', docRef = null) {
    this.tagName = tag.toUpperCase();
    this.id = id;
    this._doc = docRef;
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
    this.paused = true;
    this.currentTime = 0;
    this.duration = NaN;
    this.src = '';
    this.clientWidth = 800;
    this.clientHeight = 260;
    this._ctxLog = { rects: [], strokes: [], texts: [], measureFontLog: [] };
    this._ctx2d = makeCanvasCtx(this._ctxLog, true);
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
  replaceWith(node) {
    if (!this.parentElement) return;
    const idx = this.parentElement.children.indexOf(this);
    node.parentElement = this.parentElement;
    if (idx >= 0) this.parentElement.children.splice(idx, 1, node);
    else this.parentElement.children.push(node);
    this.parentElement = null;
  }
  remove() {
    if (!this.parentElement) return;
    this.parentElement.children = this.parentElement.children.filter((c) => c !== this);
    this.parentElement = null;
  }
  contains(other) {
    let cur = other;
    while (cur) {
      if (cur === this) return true;
      cur = cur.parentElement;
    }
    return false;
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
  focus() { if (this._doc) this._doc.activeElement = this; }
  select() {}
  blur() {}
  pause() { this.paused = true; }
  play() { this.paused = false; return Promise.resolve(); }
  load() {}
  showModal() { this.open = true; }
  close() { this.open = false; }
  getBoundingClientRect() { return { left: 0, top: 0, width: this.clientWidth, height: this.clientHeight }; }
  getContext(kind) { return kind === '2d' ? this._ctx2d : null; }
}

const clone = (v) => JSON.parse(JSON.stringify(v));
const makeHeaders = (map = {}) => {
  const lower = Object.fromEntries(Object.entries(map).map(([k, v]) => [k.toLowerCase(), String(v)]));
  return { get: (k) => lower[String(k).toLowerCase()] ?? null };
};

async function bootApp() {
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
      if (tag === 'input' && !['host-file', 'donor-file', 'import-patch-file', 'export-filename', 'mutate-seed-input', 'host-max-sec', 'donor-max-sec', 'user-preset-name-input'].includes(id)) {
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

  const baseDefaults = clone(PRESETS_FIXTURE.find((p) => p.slug === '01_unedited_rebuild').params);
  const presetsPayload = {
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
    presets: PRESETS_FIXTURE,
    chimera_recipes: RECIPES_FIXTURE,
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
        pitch_shift_erb: [-24, 24],
        pitch_shift_semitones: [-48, 48],
        dispersion_stretch: [0.05, 8],
        time_stretch: [0.1, 12],
        warmth_drive: [0, 8],
        output_gain_db: [-36, 24],
      },
    },
  };

  const sandbox = {
    window: { devicePixelRatio: 1, matchMedia: () => ({ matches: false }), addEventListener() {} },
    document: fakeDocument,
    localStorage: {
      getItem: (k) => (storage.has(k) ? storage.get(k) : null),
      setItem: (k, v) => storage.set(k, String(v)),
    },
    performance: { now: () => 1000 },
    AbortController,
    AudioContext: undefined,
    webkitAudioContext: undefined,
    URL: Object.assign(class MockURL extends URL {}, { createObjectURL: () => 'blob:mock-url', revokeObjectURL() {} }),
    Blob: class FakeBlob { constructor(parts, opts) { this.parts = parts; this.opts = opts; } },
    navigator: { clipboard: { writeText: async () => {} } },
    setTimeout,
    clearTimeout,
    setInterval,
    clearInterval,
    fetch: async (url, opts) => {
      if (globalThis.__fetchHook) {
        const hooked = await globalThis.__fetchHook(url, opts);
        if (hooked) return hooked;
      }
      if (url === '/api/presets') {
        return { ok: true, status: 200, headers: makeHeaders(), json: async () => clone(presetsPayload) };
      }
      if (url === '/api/fixtures') {
        return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({ demo_corners: [], fixtures: [] }) };
      }
      if (url === '/api/slots') {
        return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({ host: null, donor: null }) };
      }
      if (url === '/api/patch') {
        return { ok: true, status: 200, headers: makeHeaders({ 'X-Active-Patch-Version': '0' }), json: async () => ({}) };
      }
      return { ok: false, status: 404, headers: makeHeaders(), json: async () => ({}) };
    },
  };
  sandbox.window.document = fakeDocument;
  sandbox.globalThis = sandbox;

  const injectNeedle = '  init();\n})();';
  assert(rawAppJs.includes(injectNeedle), 'expected init() needle');
  const instrumented = rawAppJs.replace(
    injectNeedle,
    `\n  globalThis.__sw = {
    state, els, sliderRows, setMode, updateActionButtonsState, markGainStripStale,
    makeDawDraggableWavLink, updateDragWetDawBtn, exportWav, exportThreeStems,
    renderTelemetry, toggleMute, toggleSolo, updateSoloMuteUi,
    copyCliCommand, copyJsonPatch, exportJsonPatch, importJsonPatchText, setStatus,
    syncPlayButtonLabels, togglePlayPause, renderPreview,
    getSliderModelValue, setSliderModelValue, updateSliderDisplay,
    syncStemDepthWithCeiling, resetAllParameters, drawCenteredCanvasPlaceholder,
    __initPromise: init(),
  };\n})();`
  );
  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;
  return { sw, fakeDocument, downloads };
}

function makeSlot(id, path = `demo:${id}`, overrides = {}) {
  return {
    id,
    loaded: true,
    path,
    duration_sec: 1.5,
    sample_rate: 44100,
    channels: 2,
    peak_dbfs: -3.0,
    rms_dbfs: -12.0,
    tonal_tracks: 4,
    transient_events: 5,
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

function makeDragEvent() {
  const data = {};
  return {
    type: 'dragstart',
    prevented: false,
    data,
    preventDefault() { this.prevented = true; },
    dataTransfer: { effectAllowed: '', setData(k, v) { data[k] = v; } },
  };
}

const tick = () => new Promise((r) => setTimeout(r, 0));
const ROUGH_TIP = 'Audible beating / grit percentage (0% = smooth chords, higher % = grittier harmonic rub)';
const DAW_TITLE = 'Click to download WAV, or drag directly into Ableton Simpler / DAW / Finder';

(async () => {
  // === P01: makeDawDraggableWavLink attributes + dragstart payload ===
  {
    const { sw, fakeDocument } = await bootApp();
    const link = fakeDocument.createElement('a');
    sw.makeDawDraggableWavLink(link, 'kick.wav', '/api/exports/kick.wav', 'exports/kick.wav');
    assert.strictEqual(link.draggable, true);
    assert(link.classList.contains('daw-drag-link'));
    assert.strictEqual(link.title, DAW_TITLE);
    assert.strictEqual(link._dawDragData.absUrl, 'http://127.0.0.1:7878/api/exports/kick.wav');
    const ev = makeDragEvent();
    link.dispatchEvent(ev);
    assert.strictEqual(ev.dataTransfer.effectAllowed, 'copy');
    assert.strictEqual(ev.data.DownloadURL, 'audio/wav:kick.wav:http://127.0.0.1:7878/api/exports/kick.wav');
    assert.strictEqual(ev.data['text/uri-list'], 'http://127.0.0.1:7878/api/exports/kick.wav');
    assert.strictEqual(ev.data['text/plain'], 'exports/kick.wav');
    // Re-binding must not stack dragstart listeners.
    sw.makeDawDraggableWavLink(link, 'snare.wav', '/api/exports/snare.wav', '');
    assert.strictEqual(link._listeners.dragstart.length, 1);
    const ev2 = makeDragEvent();
    link.dispatchEvent(ev2);
    assert.strictEqual(ev2.data['text/plain'], 'http://127.0.0.1:7878/api/exports/snare.wav');
    // Cleared payload cancels the drag.
    link._dawDragData = null;
    const ev3 = makeDragEvent();
    link.dispatchEvent(ev3);
    assert.strictEqual(ev3.prevented, true);
    assert.strictEqual(sw.makeDawDraggableWavLink(null, 'x.wav', '/x.wav', ''), undefined);
  }

  // === P01: exportWav drag link + #drag-wet-daw-btn lifecycle ===
  {
    const { sw, downloads } = await bootApp();
    globalThis.__fetchHook = async (url) => {
      if (url === '/api/export') {
        return {
          ok: true, status: 200, headers: makeHeaders(),
          json: async () => ({
            filename: 'r35_mix.wav', download_url: '/api/exports/r35_mix.wav', exported_path: 'exports/r35_mix.wav',
            bytes: 4096, duration_sec: 1.5, peak_dbfs: -1.0, bit_depth: 24,
          }),
        };
      }
      return null;
    };
    sw.state.host = makeSlot('host', 'demo:corner1_percussive');
    sw.state.gainStripStale = false;
    sw.updateActionButtonsState();
    assert.strictEqual(sw.els.dragWetDawBtn.hidden, true, 'no wet render yet -> hidden');
    await sw.exportWav(24, true);
    const kids = sw.els.exportStatus.children;
    assert(kids[0].textContent.endsWith(' — click to download or drag to DAW:'), kids[0].textContent);
    const wavLink = kids.find((c) => c.tagName === 'A' && c.download === 'r35_mix.wav');
    assert(wavLink && wavLink.draggable === true && wavLink.classList.contains('daw-drag-link'));
    assert.deepStrictEqual(JSON.parse(JSON.stringify(sw.state.lastExportedWav)), {
      filename: 'r35_mix.wav', downloadUrl: '/api/exports/r35_mix.wav', exportedPath: 'exports/r35_mix.wav',
    });
    assert(downloads.some((d) => d.href === '/api/exports/r35_mix.wav'));
    const btn = sw.els.dragWetDawBtn;
    assert.strictEqual(btn.hidden, false);
    assert.strictEqual(btn.href, '/api/exports/r35_mix.wav');
    assert.strictEqual(btn.download, 'r35_mix.wav');
    assert.strictEqual(btn._dawDragData.exportedDiskPath, 'exports/r35_mix.wav');

    // Stale wet audio hides the drag source.
    sw.markGainStripStale();
    assert.strictEqual(btn.hidden, true);
    assert.strictEqual(btn.href, '#');
    assert.strictEqual(btn._dawDragData, null);

    // Fresh 32-bit float render blob is preferred when no disk export exists.
    sw.state.gainStripStale = false;
    sw.state.lastExportedWav = null;
    sw.state.previewBlobUrl = 'webaudio:32f';
    sw.state.wetDownloadBlobUrl = 'blob:r35-wet';
    sw.updateDragWetDawBtn();
    assert.strictEqual(btn.hidden, false);
    assert.strictEqual(btn.href, 'blob:r35-wet');
    assert.strictEqual(btn.download, 'sacredwaves_wet.wav');
    // The webaudio:32f sentinel is never offered as a download URL.
    sw.state.wetDownloadBlobUrl = null;
    sw.updateDragWetDawBtn();
    assert.strictEqual(btn.hidden, true);
    // 16-bit fallback blob is offered.
    sw.state.previewBlobUrl = 'blob:r35-16';
    sw.updateDragWetDawBtn();
    assert.strictEqual(btn.href, 'blob:r35-16');
    // Chimera without Donor hides it.
    sw.setMode('chimera');
    assert.strictEqual(btn.hidden, true);
    sw.setMode('single');
    assert.strictEqual(btn.hidden, false);
    globalThis.__fetchHook = null;
  }

  // === P01: exportThreeStems unzipped drag links + Download All 3 WAVs button ===
  {
    const { sw, downloads } = await bootApp();
    const stems = ['body', 'hits', 'dust'].map((layer) => ({
      layer, filename: `r35_${layer}.wav`, download_url: `/api/exports/r35_${layer}.wav`,
      exported_path: `exports/r35_${layer}.wav`, bytes: 2048,
    }));
    globalThis.__fetchHook = async (url) => {
      if (url === '/api/export-stems') {
        return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({ stems }) };
      }
      return null;
    };
    sw.state.host = makeSlot('host', 'demo:corner1_percussive');
    sw.els.stemBitDepth.value = '24';
    await sw.exportThreeStems(true);
    const kids = sw.els.exportStatus.children;
    assert.strictEqual(kids[0].textContent, 'Saved 3 unzipped WAV stems to disk (24-bit) — click to download or drag to DAW:');
    const links = kids.filter((c) => c.tagName === 'A');
    assert.strictEqual(links.length, 3, 'button must not change A-link counts');
    for (const l of links) {
      assert.strictEqual(l.draggable, true);
      assert(l.classList.contains('daw-drag-link'));
      assert(l._dawDragData.absUrl.startsWith('http://127.0.0.1:7878/api/exports/r35_'));
    }
    const allBtn = kids.find((c) => c.tagName === 'BUTTON' && c.textContent === 'Download All 3 WAVs');
    assert(allBtn, 'Download All 3 WAVs button inside #export-status');
    assert.strictEqual(allBtn.type, 'button');
    assert(allBtn.classList.contains('btn-secondary') && allBtn.classList.contains('btn-compact'));
    const before = downloads.length;
    await allBtn.click();
    assert.deepStrictEqual(
      downloads.slice(before).map((d) => d.download),
      ['r35_body.wav', 'r35_hits.wav', 'r35_dust.wav'],
      'all 3 downloads fire synchronously in one click'
    );
    globalThis.__fetchHook = null;
  }

  // === P02: #m-roughness tooltip + #preset-guide-list 3 sections ===
  {
    const { sw } = await bootApp();
    sw.state.sculptedRatios = null;
    sw.state.sculptedProfile = null;
    sw.renderTelemetry(makeSlot('host'));
    assert.strictEqual(sw.els.mRoughness.title, ROUGH_TIP);
    sw.state.sculptedRatios = [0.5, 0.3, 0.2, 0.25];
    sw.renderTelemetry(makeSlot('host'));
    assert.strictEqual(sw.els.mRoughness.title, ROUGH_TIP);
    sw.state.sculptedRatios = null;

    const secs = sw.els.presetGuideList.children;
    const heading = (sec) => sec.children.find((c) => c.tagName === 'H3').textContent;
    const names = (sec) => sec.children.find((c) => c.tagName === 'UL').children.map((li) => li.children[0].textContent.replace(/: $/, ''));
    assert.deepStrictEqual(secs.map(heading), [
      '1-Click Layer Solos (Layers Bar)',
      'Sculpt Presets (Stages 2–5)',
      'Chimera Recipes (Stage 1–5 Cross-Grafts)',
    ]);
    assert.deepStrictEqual(names(secs[0]), ['Body Only', 'Hits Only', 'Dust Only']);
    for (const solo of ['Body Only', 'Hits Only', 'Dust Only']) {
      assert(!names(secs[1]).includes(solo), `${solo} must not repeat in Sculpt Presets`);
    }
    assert.strictEqual(names(secs[1]).length + 3, PRESETS_FIXTURE.length);
  }

  // === P06 + P16: toggleMute clears Solo; #clear-sm-btn All Layers indicator ===
  {
    const { sw } = await bootApp();
    sw.updateSoloMuteUi();
    assert.strictEqual(sw.els.clearSmBtn.getAttribute('aria-pressed'), 'true');
    assert(sw.els.clearSmBtn.classList.contains('active'));
    sw.toggleSolo('tonal');
    assert.strictEqual(sw.state.solo.tonal, true);
    assert.strictEqual(sw.els.clearSmBtn.getAttribute('aria-pressed'), 'false');
    assert(!sw.els.clearSmBtn.classList.contains('active'));
    sw.toggleMute('tonal');
    assert.strictEqual(sw.state.mute.tonal, true);
    assert.strictEqual(sw.state.solo.tonal, false, 'muting a soloed layer must clear its Solo');
    assert.strictEqual(sw.els.clearSmBtn.getAttribute('aria-pressed'), 'false');
    sw.toggleMute('tonal');
    assert.strictEqual(sw.state.mute.tonal, false);
    assert.strictEqual(sw.state.solo.tonal, false, 'unmuting never resurrects Solo');
    assert.strictEqual(sw.els.clearSmBtn.getAttribute('aria-pressed'), 'true');
    assert(sw.els.clearSmBtn.classList.contains('active'));
  }

  // === P10: CLI drawer feedback routes to #cli-tools-status; #status-text title ===
  {
    const { sw } = await bootApp();
    sw.state.host = makeSlot('host', 'demo:corner1_percussive', { cli_path: 'demo:corner1_percussive' });
    sw.els.exportStatus.textContent = 'sentinel-keep';
    await sw.copyJsonPatch();
    assert.strictEqual(sw.els.cliToolsStatus.textContent, 'Copied JSON patch to clipboard');
    sw.els.exportFilename.value = 'r35_track.wav';
    sw.exportJsonPatch();
    assert.strictEqual(sw.els.cliToolsStatus.textContent, 'Exported r35_track_patch.json');
    await sw.copyCliCommand();
    assert(sw.els.cliToolsStatus.textContent.startsWith('Copied: sacredwaves'), sw.els.cliToolsStatus.textContent);
    assert.strictEqual(
      sw.importJsonPatchText(JSON.stringify({ params: { nonlinear: { warmth_drive: 1.5 } } }), 'r35.json'),
      true
    );
    assert.strictEqual(sw.els.cliToolsStatus.textContent, 'Loaded r35.json (ready to preview or export)');
    assert.strictEqual(sw.els.exportStatus.textContent, 'sentinel-keep');
    sw.setStatus('ok', 'Round 35 long status text');
    assert.strictEqual(sw.els.statusText.textContent, 'Round 35 long status text');
    assert.strictEqual(sw.els.statusText.title, 'Round 35 long status text');
  }

  // === P16: rapid Space toggles while autoplay is pending ===
  {
    const { sw } = await bootApp();
    assert.strictEqual(sw.state.pendingAutoPlay, false);
    sw.state.host = null;
    sw.state.pendingAutoPlay = true;
    sw.state.userPausedDuringLoad = false;
    sw.syncPlayButtonLabels(false);
    assert.strictEqual(sw.els.playPauseBtn.textContent, 'Pause', 'pending autoplay reads as playing');
    await sw.togglePlayPause();
    assert.strictEqual(sw.state.userPausedDuringLoad, true);
    assert.strictEqual(sw.state.pendingAutoPlay, false);
    assert.strictEqual(sw.els.playPauseBtn.textContent, 'Play');
    assert.strictEqual(sw.els.statusText.textContent, 'Paused (loading demo...)');
    sw.els.loadDemoCta.disabled = true;
    await sw.togglePlayPause();
    assert.strictEqual(sw.state.userPausedDuringLoad, false);
    assert.strictEqual(sw.state.pendingAutoPlay, true);
    assert.strictEqual(sw.els.playPauseBtn.textContent, 'Pause');
    assert.strictEqual(sw.els.statusText.textContent, 'Resuming demo...');
    sw.els.loadDemoCta.disabled = false;
    sw.state.pendingAutoPlay = false;

    // renderPreview({ autoPlay: true }) owns pendingAutoPlay until its request settles.
    let resolvePreview = null;
    globalThis.__fetchHook = async (url) => {
      if (url === '/api/preview') return new Promise((r) => { resolvePreview = r; });
      return null;
    };
    sw.state.host = makeSlot('host', 'demo:corner1_percussive');
    const p = sw.renderPreview({ autoPlay: true });
    await tick();
    assert.strictEqual(sw.state.pendingAutoPlay, true);
    sw.syncPlayButtonLabels(false);
    assert.strictEqual(sw.els.playPauseBtn.textContent, 'Pause');
    await sw.togglePlayPause();
    assert.strictEqual(sw.state.userPausedDuringLoad, true, 'Space during host render pauses immediately');
    assert.strictEqual(sw.state.pendingAutoPlay, false);
    assert.strictEqual(sw.els.playPauseBtn.textContent, 'Play');
    sw.state.userPausedDuringLoad = false;
    const p2 = sw.renderPreview({ autoPlay: true });
    await tick();
    assert.strictEqual(sw.state.pendingAutoPlay, true);
    resolvePreview({ ok: false, status: 500, headers: makeHeaders(), json: async () => ({ error: 'r35 boom' }) });
    await p2;
    await p;
    assert.strictEqual(sw.state.pendingAutoPlay, false, 'errored render clears pendingAutoPlay');
    assert.strictEqual(sw.els.playPauseBtn.textContent, 'Play');
    globalThis.__fetchHook = null;
  }

  // === P19: first Alt+Arrow step on time_stretch & dispersion_stretch lands on 0.0005 ===
  {
    const { sw, fakeDocument } = await bootApp();
    const keyEv = (key) => ({
      type: 'keydown', key, altKey: true, shiftKey: false, metaKey: false, ctrlKey: false,
      preventDefault() {}, stopPropagation() {},
    });
    for (const [param, key, expected] of [
      ['time_stretch', 'ArrowRight', 1.0005],
      ['time_stretch', 'ArrowLeft', 0.9995],
      ['dispersion_stretch', 'ArrowRight', 1.0005],
      ['dispersion_stretch', 'ArrowLeft', 0.9995],
    ]) {
      const row = sw.sliderRows().find((r) => r.dataset.param === param);
      sw.setSliderModelValue(row, 1.0, false);
      delete row.dataset.exactModelVal;
      sw.updateSliderDisplay(row);
      const inp = fakeDocument.getElementById(`s-${param}`);
      inp.dispatchEvent(keyEv(key));
      const got = sw.getSliderModelValue(row);
      assert(Math.abs(got - expected) < 1e-9, `${param} ${key}: expected ${expected}, got ${got}`);
      assert(Math.abs(got - 1) >= 0.0004 - 1e-9, 'first Alt step must clear STRETCH_TOL');
      assert(row.classList.contains('is-modified'), `${param} must be marked modified`);
      const readout = fakeDocument.getElementById(`v-${param}`).children.find((c) => c.classList.contains('s-val-text'));
      assert(readout.textContent.includes(String(expected)), `${param} readout: ${readout.textContent}`);
    }
  }

  // === P21: reversible #stem-bit-depth auto-promotion ===
  {
    const { sw } = await bootApp();
    const sel = sw.els.stemBitDepth;
    sel.value = '24';
    sw.state.bypassed.output = false;
    sw.els.bypassCeiling.checked = true;
    sw.syncStemDepthWithCeiling();
    assert.strictEqual(sel.value, '32');
    assert.strictEqual(sw.state.autoPromotedStemDepth, true);
    assert.strictEqual(sw.state.stemDepthBeforeBypass, '24');
    sw.els.bypassCeiling.checked = false;
    sw.syncStemDepthWithCeiling();
    assert.strictEqual(sel.value, '24', 'un-bypass restores the prior depth');
    assert.strictEqual(sw.state.autoPromotedStemDepth, false);

    sel.value = '16';
    sel.dispatchEvent({ type: 'change' });
    assert.strictEqual(sw.state.stemDepthBeforeBypass, '16');
    sw.els.bypassCeiling.checked = true;
    sw.syncStemDepthWithCeiling();
    assert.strictEqual(sel.value, '32');
    sw.state.bypassed.output = true; // Stage 5 bypass disables the ceiling bypass entirely
    sw.syncStemDepthWithCeiling();
    assert.strictEqual(sel.value, '16');

    // A manual pick while promoted is respected (no restore on un-bypass).
    sw.state.bypassed.output = false;
    sw.syncStemDepthWithCeiling();
    assert.strictEqual(sel.value, '32');
    sel.value = '32';
    sel.dispatchEvent({ type: 'change' });
    assert.strictEqual(sw.state.autoPromotedStemDepth, false);
    sw.els.bypassCeiling.checked = false;
    sw.syncStemDepthWithCeiling();
    assert.strictEqual(sel.value, '32');

    sel.value = '16';
    sw.resetAllParameters(true);
    assert.strictEqual(sel.value, '24');
    assert.strictEqual(sw.state.autoPromotedStemDepth, false);
    assert.strictEqual(sw.state.stemDepthBeforeBypass, '24');
  }

  // === P30: canvas placeholder pill backing (with and without rect support) ===
  {
    const { sw } = await bootApp();
    const log = [];
    const ctx = {
      font: '', textAlign: '', fillStyle: '', strokeStyle: '', lineWidth: 0,
      measureText: (s) => ({ width: String(s).length * 6 }),
      fillRect(x, y, w, h) { log.push({ op: 'fillRect', x, y, w, h, fillStyle: this.fillStyle }); },
      strokeRect(x, y, w, h) { log.push({ op: 'strokeRect', x, y, w, h, strokeStyle: this.strokeStyle, lineWidth: this.lineWidth }); },
      setLineDash() {},
      fillText(text, x, y) { log.push({ op: 'fillText', text, x, y, fillStyle: this.fillStyle }); },
    };
    sw.drawCenteredCanvasPlaceholder(ctx, 'Load a sound', 0, 0, 400, 200);
    assert.deepStrictEqual(log.map((e) => e.op), ['fillRect', 'strokeRect', 'fillText']);
    assert.strictEqual(log[0].fillStyle, 'rgba(11, 15, 23, 0.92)');
    assert.strictEqual(log[0].y, 100 - 15);
    assert.strictEqual(log[0].h, 24);
    assert(Math.abs(log[0].x + log[0].w / 2 - 200) < 1e-9, 'pill centered on cx');
    assert.strictEqual(log[1].strokeStyle, 'rgba(115, 140, 179, 0.28)');
    assert.strictEqual(log[1].lineWidth, 1);
    assert.strictEqual(log[2].fillStyle, '#a6b7d0');

    log.length = 0;
    sw.drawCenteredCanvasPlaceholder(ctx, 'Render a preview to compare the sculpted spectrum', 0, 0, 160, 200);
    assert.deepStrictEqual(log.map((e) => e.op), ['fillRect', 'strokeRect', 'fillText', 'fillText']);
    assert.strictEqual(log[0].y, 100 - 22);
    assert.strictEqual(log[0].h, 40);
    assert.strictEqual(log[2].fillStyle, '#a6b7d0');

    const bare = { font: '', textAlign: '', fillStyle: '', fillText() { bare.calls += 1; }, calls: 0 };
    sw.drawCenteredCanvasPlaceholder(bare, 'Load a sound', 0, 0, 400, 200);
    assert.strictEqual(bare.calls, 1, 'mock canvases without fillRect/strokeRect still draw text');
  }
})().catch((err) => {
  console.error(err && err.stack ? err.stack : err);
  process.exit(1);
});
"#;

    let harness = harness_template
        .replace("__PRESETS_FIXTURE__", &all_presets_json)
        .replace("__RECIPES_FIXTURE__", &all_recipes_json);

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
    let out = child.wait_with_output().expect("wait for node");
    assert!(
        out.status.success(),
        "Round 35 Node behavioral harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

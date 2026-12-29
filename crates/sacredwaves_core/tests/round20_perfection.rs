//! Black-box Round 20 acceptance and regression tests covering tonal warmth LUT speed and invariants, non-destructive solo preset tips, README telemetry/solo documentation, and Web UI behavioral contracts.

#![warn(missing_docs)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

use sacredwaves_core::audio_io::{load_audio, trim_audio_seconds};
use sacredwaves_core::ear_space::erb_from_hz;
use sacredwaves_core::nonlinear_chamber::apply_audio_warmth;
use sacredwaves_core::presets::{find_preset, UnifiedAnatomyOperator};
use sacredwaves_core::resynth::{
    synthesize_tonal_layer, synthesize_tonal_layer_with_sub_clean, SubCleanLock,
};
use sacredwaves_core::{
    AnatomyOperator, CosineEarFilterbank, DefaultMorphologyDecomposer, EarFilterbank,
    LayerWarmthState, MorphologyDecomposer, PartialPoint, PartialTrack, PhaseCoherentSynthesizer,
    SculptParams, TonalLayer,
};

#[test]
fn core_round20_glacial_ambient_drone_speed_and_warmth_lut_invariants() {
    let raw = load_audio("demo:corner2").expect("load demo:corner2");
    let audio = trim_audio_seconds(&raw, Some(2.0));
    let params = SculptParams::from_preset("14_glacial_ambient_drone")
        .expect("load 14_glacial_ambient_drone");

    let decomposer = DefaultMorphologyDecomposer::new();
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();

    let anatomy = decomposer.decompose(&audio).expect("decompose corner2");
    let sculpted = op.apply(&anatomy, &params);

    let t0 = Instant::now();
    let synth_res = syn.synthesize_params(&sculpted, &params);
    let elapsed = t0.elapsed();
    let elapsed_ms = elapsed.as_secs_f64() * 1000.0;
    eprintln!("[round20] 14_glacial_ambient_drone 2s synthesis: {elapsed_ms:.2} ms");

    if !cfg!(debug_assertions) {
        assert!(
            elapsed.as_secs_f64() < 8.0,
            "14_glacial_ambient_drone 2s tonal resynthesis took {elapsed_ms:.2} ms (limit < 8000 ms)"
        );
    }

    assert!(!synth_res.audio.channels.is_empty());
    assert!(synth_res.audio.channels[0].iter().all(|s| s.is_finite()));
    let rms = synth_res.audio.rms();
    assert!(
        rms.is_finite() && rms > 1e-4,
        "14_glacial_ambient_drone output should be non-silent, got rms={rms}"
    );
    assert!(
        synth_res.layer_energies.iter().all(|e| e.is_finite()),
        "layer energies must be finite: {:?}",
        synth_res.layer_energies
    );

    // Public apply_audio_warmth invariants: zero-DC at silence, strict unit bound, antisymmetry when asym=0.
    for &drive in &[0.35, 1.0, 4.0, 12.0] {
        assert_eq!(apply_audio_warmth(drive, 0.0, 0.0), 0.0);
        assert_eq!(apply_audio_warmth(drive, -0.6, 0.0), 0.0);
        for &x in &[-5.0, -3.9, -1.0, -0.5, 0.5, 1.0, 3.9, 5.0] {
            let y = apply_audio_warmth(drive, 0.4, x);
            assert!(
                y.is_finite() && y.abs() < 1.0,
                "drive={drive}, x={x} produced out-of-bounds y={y}"
            );
            let y_pos = apply_audio_warmth(drive, 0.0, x);
            let y_neg = apply_audio_warmth(drive, 0.0, -x);
            assert!(
                (y_pos + y_neg).abs() < 1e-12,
                "symmetric warmth failed antisymmetry at drive={drive}, x={x}"
            );
        }
    }

    // Verify tonal_warmth is applied per-partial before summation with LUT accuracy & zero-DC silence.
    let sr = 48_000u32;
    let fb = CosineEarFilterbank::new(sr, 2048, 512, 48);
    let grid = fb.grid().clone();
    let len = 4096usize;

    let silent_layer = TonalLayer { tracks: vec![] };
    let silent_out = synthesize_tonal_layer(
        &silent_layer,
        &grid,
        len,
        1,
        1.0,
        LayerWarmthState {
            drive: 2.5,
            asymmetry: 0.5,
        },
    );
    assert!(
        silent_out[0].iter().all(|&s| s == 0.0),
        "warmth on silent tonal layer must stay exact 0.0"
    );

    let make_track = |id: u64, freq_hz: f64, amp: f64| PartialTrack {
        id,
        channel: 0,
        onset_frame: 0,
        onset_phase: 0.0,
        points: (0..12)
            .map(|f| PartialPoint {
                frame: f,
                erb_smooth: erb_from_hz(freq_hz),
                erb_drift: 0.0,
                amp_smooth: amp,
                amp_drift: 0.0,
                inst_phase: 0.0,
            })
            .collect(),
    };

    // Single partial at 440 Hz compared directly against clean synthesis -> apply_audio_warmth + RMS makeup.
    let single = TonalLayer {
        tracks: vec![make_track(1, 440.0, 0.7)],
    };
    let clean_single =
        synthesize_tonal_layer(&single, &grid, len, 1, 1.0, LayerWarmthState::default());
    // Also verify onset_phase = PI/2 starts near zero and preserves zero-DC.
    let mut zero_start_track = make_track(99, 440.0, 0.7);
    zero_start_track.onset_phase = std::f64::consts::FRAC_PI_2;
    let zero_start_out = synthesize_tonal_layer(
        &TonalLayer {
            tracks: vec![zero_start_track],
        },
        &grid,
        len,
        1,
        1.0,
        LayerWarmthState {
            drive: 1.0,
            asymmetry: -0.5,
        },
    );
    assert!(
        zero_start_out[0][0].abs() < 1e-12,
        "zero-crossing sample must stay at ~0.0 even with asymmetric warmth, got {}",
        zero_start_out[0][0]
    );

    for &drive in &[0.35, 1.0, 12.0] {
        let warmth = LayerWarmthState {
            drive,
            asymmetry: 0.0,
        };
        let lut_out = synthesize_tonal_layer(&single, &grid, len, 1, 1.0, warmth);

        let pre = &clean_single[0];
        let mut expected: Vec<f64> = pre
            .iter()
            .map(|&s| apply_audio_warmth(drive, 0.0, s))
            .collect();
        let pre_rms = (pre.iter().map(|s| s * s).sum::<f64>() / len as f64).sqrt();
        let post_rms = (expected.iter().map(|s| s * s).sum::<f64>() / len as f64).sqrt();
        let gain = (pre_rms / post_rms).clamp(0.25, 4.0);
        for s in &mut expected {
            *s *= gain;
        }
        let max_err = lut_out[0]
            .iter()
            .zip(&expected)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        let tol = if drive >= 10.0 { 1e-4 } else { 1e-5 };
        assert!(
            max_err < tol,
            "LUT tonal output diverged from exact apply_audio_warmth at drive={drive}: max_err={max_err}"
        );
    }

    // Two partials summed after per-partial warmth differ from warming their linear sum.
    let two_partials = TonalLayer {
        tracks: vec![make_track(1, 330.0, 0.65), make_track(2, 550.0, 0.65)],
    };
    let clean_sum = synthesize_tonal_layer(
        &two_partials,
        &grid,
        len,
        1,
        1.0,
        LayerWarmthState::default(),
    );
    let per_partial_warm = synthesize_tonal_layer_with_sub_clean(
        &two_partials,
        &grid,
        len,
        1,
        1.0,
        LayerWarmthState {
            drive: 3.0,
            asymmetry: 0.0,
        },
        SubCleanLock::default(),
    );
    let post_sum_warm: Vec<f64> = clean_sum[0]
        .iter()
        .map(|&s| apply_audio_warmth(3.0, 0.0, s))
        .collect();
    let max_diff = per_partial_warm[0]
        .iter()
        .zip(&post_sum_warm)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f64, f64::max);
    assert!(
        max_diff > 1e-2,
        "per-partial LUT warmth must differ from post-summation warmth, max_diff={max_diff}"
    );
}

#[test]
fn presets_round20_solo_tips_and_params_preserved() {
    let p05 = find_preset("05_body_only").expect("05_body_only");
    assert_eq!(p05.params.macros.tonal_mix, 1.0);
    assert_eq!(p05.params.macros.hit_punch, 0.0);
    assert_eq!(p05.params.macros.dust_mix, 0.0);
    assert!(p05.description.contains("--only-body"));
    assert!(p05.description.contains("--solo body"));
    assert!(p05
        .description
        .contains("layer solo on top of any --preset"));

    let p06 = find_preset("06_dust_only").expect("06_dust_only");
    assert_eq!(p06.params.macros.tonal_mix, 0.0);
    assert_eq!(p06.params.macros.hit_punch, 0.0);
    assert_eq!(p06.params.macros.dust_mix, 1.0);
    assert!(p06.description.contains("at full natural level"));
    assert!(p06.description.contains("--only-dust"));
    assert!(p06.description.contains("--solo dust"));
    assert!(p06
        .description
        .contains("layer solo on top of any --preset"));

    let p06b = find_preset("06b_hits_only").expect("06b_hits_only");
    assert_eq!(p06b.params.macros.tonal_mix, 0.0);
    assert_eq!(p06b.params.macros.hit_punch, 1.0);
    assert_eq!(p06b.params.macros.dust_mix, 0.0);
    assert!(p06b.description.contains("at full natural level"));
    assert!(p06b.description.contains("--only-hits"));
    assert!(p06b.description.contains("--solo hits"));
    assert!(p06b
        .description
        .contains("layer solo on top of any --preset"));
}

#[test]
fn readme_round20_telemetry_fields_and_solo_tip() {
    let readme = include_str!("../../../README.md");

    let norm_start = readme
        .find("### `analyze --json` Normalization Formulas")
        .expect("analyze --json Normalization Formulas heading");
    let schema_start = readme
        .find("### Minimal JSON Schemas")
        .expect("Minimal JSON Schemas heading");
    assert!(norm_start < schema_start);

    let norm_section = &readme[norm_start..schema_start];
    for field in [
        "tonal_plus_transient_capture_db",
        "band_lr_correlation",
        "band_lr_energy_weights",
    ] {
        assert!(
            norm_section.contains(field),
            "Normalization Formulas section missing '{field}'"
        );
    }

    let api_analyze_line = readme
        .lines()
        .find(|line| line.contains("**`POST /api/analyze` Request"))
        .expect("POST /api/analyze Request documentation line in README.md");
    for field in [
        "tonal_plus_transient_capture_db",
        "band_lr_correlation",
        "band_lr_energy_weights",
    ] {
        assert!(
            api_analyze_line.contains(field),
            "POST /api/analyze summary missing '{field}':\n{api_analyze_line}"
        );
    }

    assert!(readme.contains("Non-Destructive CLI Solo Tip"));
    assert!(readme.contains("--only-body"));
    assert!(readme.contains("--only-hits"));
    assert!(readme.contains("--only-dust"));
    assert!(readme.contains("--solo body|hits|dust"));
}

#[test]
fn web_ui_round20_static_and_behavioral_harness() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");

    // Item 3: paste-patch placeholder updated to 09_dusty_lofi_cassette
    assert!(
        index_html.contains(
            r#"<textarea id="paste-patch-textarea" rows="10" placeholder='{"preset": "09_dusty_lofi_cassette", "params": {...}}'></textarea>"#
        ),
        "#paste-patch-textarea must use 09_dusty_lofi_cassette placeholder"
    );
    assert!(
        !index_html.contains(r#"placeholder='{"preset": "07_psycho_dissonance_sublock""#),
        "#paste-patch-textarea must not use 07_psycho_dissonance_sublock placeholder"
    );

    // Item 6: WAI-ARIA Snapshot A/B buttons never carry aria-pressed and CSS styles .btn.has-snapshot
    let snap_a_line = index_html
        .lines()
        .find(|l| l.contains(r#"id="snap-a-btn""#))
        .expect("#snap-a-btn in index.html");
    let snap_b_line = index_html
        .lines()
        .find(|l| l.contains(r#"id="snap-b-btn""#))
        .expect("#snap-b-btn in index.html");
    assert!(snap_a_line.contains(r#"aria-label="Save Snapshot A""#));
    assert!(snap_b_line.contains(r#"aria-label="Save Snapshot B""#));
    assert!(!snap_a_line.contains("aria-pressed"));
    assert!(!snap_b_line.contains("aria-pressed"));
    assert!(style_css.contains(".btn.has-snapshot"));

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

const byId = new Map();
const sliderRows = [];
const allClasses = new Map();
const docListeners = {};
const getEl = (id, tag = 'div') => {
  if (!byId.has(id)) byId.set(id, new FakeElement(tag, id));
  return byId.get(id);
};

// Initialize Snapshot A/B attributes as declared in index.html
getEl('snap-a-btn', 'button').setAttribute('aria-label', 'Save Snapshot A');
getEl('snap-a-btn', 'button').textContent = 'Snap A';
getEl('snap-b-btn', 'button').setAttribute('aria-label', 'Save Snapshot B');
getEl('snap-b-btn', 'button').textContent = 'Snap B';

const fakeDocument = {
  body: new FakeElement('body', ''),
  activeElement: null,
  getElementById(id) {
    let tag = 'div';
    if (id.includes('btn') || id.startsWith('v-')) tag = 'button';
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
allClasses.set('.lock-pin', []);
allClasses.set('.solo-btn', []);
allClasses.set('.mute-btn', []);
allClasses.set('.layer-chip', []);
allClasses.set('.chamber-bypass', []);
allClasses.set('.chamber-reset', []);
allClasses.set('.chamber-mutate', []);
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
const lofiParams = clone(baseDefaults);
lofiParams.macros.tonal_mix = 0.85;
lofiParams.nonlinear.warmth_drive = 1.4;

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
      slug: '01_body_x_drum_hits',
      name: 'Body \u00d7 Drum Hits',
      description: 'Blend body and hits',
      params: clone(baseDefaults),
      chimera: {
        alignment: 'loop',
        body_from_donor: 1,
        drift_from_donor: 0,
        transients_from_donor: 0,
        dust_from_donor: 0,
        extreme_physics: false,
      },
    },
  ],
  ranges: null,
};

let customFetchHook = null;
const fetchHandler = async (url, init = {}) => {
  if (customFetchHook) {
    const out = await customFetchHook(url, init);
    if (out !== undefined) return out;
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
    decodeAudioData() { return Promise.resolve({ duration: 0.5, sampleRate: 44100, numberOfChannels: 1, length: 100, getChannelData: () => new Float32Array(100) }); }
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
    state, els, collectRawState,
    buildDescriptiveBounceLabel, buildCliCommand,
    importJsonPatchText, handleSnapshot, clearSnapshotSlot,
    updateGainStagingStrip, updateActionButtonsState,
    bounceToSlot, undoBounce, swapSlots,
    exportWav, exportThreeStems, renderPreview,
    __initPromise: init(),
  };\n})();`
);

(async () => {
  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;

  // --- Item 3: Friendly preset & recipe names in buildDescriptiveBounceLabel + slug fallback ---
  sw.importJsonPatchText(JSON.stringify({ preset: '09_dusty_lofi_cassette' }), 'lofi');
  assert.strictEqual(sw.buildDescriptiveBounceLabel(false), 'Dusty Lo-Fi Cassette');
  sw.state.solo = { tonal: true, transients: false, dust: false };
  sw.state.mute = { tonal: false, transients: false, dust: false };
  assert.strictEqual(sw.buildDescriptiveBounceLabel(false), 'Dusty Lo-Fi Cassette (Body Solo)');

  sw.state.solo = { tonal: false, transients: false, dust: false };
  sw.importJsonPatchText(JSON.stringify({ mode: 'chimera', recipe: '01_body_x_drum_hits' }), 'recipe');
  assert.strictEqual(sw.buildDescriptiveBounceLabel(true), 'Body \u00d7 Drum Hits');

  // Slug fallback when preset/recipe arrays do not contain the slug
  const savedPresets = [...sw.state.presets];
  const savedRecipes = [...sw.state.chimeraRecipes];
  sw.state.presets = [];
  sw.state.chimeraRecipes = [];
  sw.state.activePresetSlug = '09_dusty_lofi_cassette';
  sw.state.activeRecipeSlug = null;
  assert.strictEqual(sw.buildDescriptiveBounceLabel(false), '09_dusty_lofi_cassette');
  sw.state.activePresetSlug = null;
  sw.state.activeRecipeSlug = '01_body_x_drum_hits';
  assert.strictEqual(sw.buildDescriptiveBounceLabel(true), '01_body_x_drum_hits');
  sw.state.presets = savedPresets;
  sw.state.chimeraRecipes = savedRecipes;

  // --- Item 4A: Strict nested JSON patch key validation without mutating state or undoStack ---
  sw.importJsonPatchText(JSON.stringify({ preset: '01_unedited_rebuild' }), 'baseline');
  const snapBefore = JSON.stringify(sw.collectRawState());
  const undoLenBefore = sw.state.undoStack.length;

  const badPatches = [
    [{ params: { macros: { pitch_shft_erb: 1.0 } } }, /did you mean 'pitch_shift_erb'\?/],
    [{ params: { nonlinear: { warmth_drve: 1.0 } } }, /did you mean 'warmth_drive'\?/],
    [{ params: { psycho: { sub_clen_strength: 0.5 } } }, /did you mean 'sub_clean_strength'\?/],
    [{ chimera: { body_frm_donor: 0.5 } }, /did you mean 'body_from_donor'\?/],
    [{ bypassed: { macrs: true } }, /did you mean 'macros'\?/],
    [{ layer_mask: { tonl: false } }, /did you mean 'tonal'\?/],
    [{ pitch_shift_erb: 1.0 }, /did you mean 'macros\.pitch_shift_erb'\?/],
    [{ params: { pitch_shift_erb: 1.0 } }, /did you mean 'macros\.pitch_shift_erb'\?/],
    [{ params: [] }, /'params' field must be an object or null/],
    [{ chimera: { alignment: 'bogus_align' } }, /Invalid chimera\.alignment/],
    [{ params: { outpt_gain_db: 1.0 } }, /did you mean 'output_gain_db'\?/],
  ];
  for (const [patchObj, re] of badPatches) {
    sw.els.errorMsg.textContent = '';
    const ok = sw.importJsonPatchText(JSON.stringify(patchObj), 'bad_patch.json');
    assert.strictEqual(ok, false, `expected rejection for ${JSON.stringify(patchObj)}`);
    assert.match(sw.els.errorMsg.textContent, re, `unexpected error for ${JSON.stringify(patchObj)}: ${sw.els.errorMsg.textContent}`);
    assert.strictEqual(JSON.stringify(sw.collectRawState()), snapBefore, 'failed import must not mutate state');
    assert.strictEqual(sw.state.undoStack.length, undoLenBefore, 'failed import must not mutate undoStack');
  }

  // Valid wrapped patch with null optional overrides and chimera alignment aliases
  for (const [alias, canonical] of [
    ['LoopDonor', 'loop'],
    ['StretchDonorToHost', 'stretch'],
    ['TrimOrPadToHost', 'trim'],
  ]) {
    const validWrapped = {
      schema_version: 1,
      mode: 'chimera',
      params: {
        output_gain_db: -1.5,
        macros: { pitch_shift_erb: 0.5 },
        nonlinear: {
          body_squeeze: null,
          hits_squeeze: null,
          dust_squeeze: null,
          body_warmth: null,
          hits_warmth: null,
          dust_warmth: null,
          warmth_drive: 1.2,
        },
        psycho: { sub_clean_strength: 0.7 },
      },
      chimera: { alignment: alias, body_from_donor: 0.8 },
      bypassed: { macros: false, nonlinear: false, psycho: false, chimera: false, output: false },
      layer_mask: { tonal: true, transients: true, dust: false },
    };
    assert.strictEqual(sw.importJsonPatchText(JSON.stringify(validWrapped), 'valid_wrapped.json'), true);
    assert.strictEqual(sw.els.chimeraAlignment.value, canonical);
  }

  // Valid bare-root patch
  const bareRoot = {
    macros: { tonal_mix: 0.9 },
    nonlinear: { body_warmth: null, hits_squeeze: 0.25 },
    psycho: { roughness_boost: 0.4 },
    output_gain_db: 0.5,
  };
  assert.strictEqual(sw.importJsonPatchText(JSON.stringify(bareRoot), 'bare_root.json'), true);

  // --- Item 4B: buildCliCommand() inserts '--' before leading-dash paths ---
  sw.importJsonPatchText(JSON.stringify({ preset: '01_unedited_rebuild' }), 'reset');
  sw.state.mode = 'single';
  sw.state.host = { path: '-leading_host.wav', cli_path: '-leading_host.wav', fft_size: 2048 };
  sw.state.donor = null;
  sw.els.exportFilename.value = 'my_out';
  const singleDashCmd = sw.buildCliCommand();
  assert(
    singleDashCmd.includes(' -o my_out.wav --bit-depth 24 -- -leading_host.wav'),
    `expected flags before -- then -leading_host.wav, got: ${singleDashCmd}`
  );

  sw.state.mode = 'chimera';
  sw.state.host = { path: 'normal_host.wav', cli_path: 'normal_host.wav', fft_size: 2048 };
  sw.state.donor = { path: '-leading_donor.wav', cli_path: '-leading_donor.wav', fft_size: 2048 };
  const chimeraDashCmd = sw.buildCliCommand();
  assert(
    chimeraDashCmd.includes(' --align loop -o my_out.wav --bit-depth 24 -- normal_host.wav -leading_donor.wav'),
    `expected flags before -- then positional paths in chimera, got: ${chimeraDashCmd}`
  );

  sw.state.mode = 'single';
  sw.state.host = { path: 'demo:corner1', cli_path: 'demo:corner1', fft_size: 2048, duration_sec: 1.0, sample_rate: 44100, channels: 2, peak_dbfs: -3.0, rms_dbfs: -12.0 };
  const normalCmd = sw.buildCliCommand();
  assert(!normalCmd.includes(' -- '), `normal path must not insert --: ${normalCmd}`);
  assert(normalCmd.startsWith('sacredwaves sculpt demo:corner1 '));

  // --- Item 6: WAI-ARIA Snapshot A/B buttons ---
  assert.strictEqual(sw.els.snapABtn.hasAttribute('aria-pressed'), false);
  assert.strictEqual(sw.els.snapABtn.getAttribute('aria-label'), 'Save Snapshot A');
  assert.strictEqual(sw.els.snapBBtn.hasAttribute('aria-pressed'), false);
  assert.strictEqual(sw.els.snapBBtn.getAttribute('aria-label'), 'Save Snapshot B');

  await sw.els.snapABtn.click({ shiftKey: false });
  assert.strictEqual(sw.els.snapABtn.hasAttribute('aria-pressed'), false, 'saving Snap A must not set aria-pressed');
  assert.strictEqual(sw.els.snapABtn.classList.contains('has-snapshot'), true);
  assert.strictEqual(sw.els.snapABtn.getAttribute('aria-label'), 'Recall Snapshot A (Shift+Click to overwrite)');

  await sw.els.snapABtn.click({ shiftKey: true });
  assert.strictEqual(sw.els.snapABtn.hasAttribute('aria-pressed'), false);
  assert.strictEqual(sw.els.snapABtn.classList.contains('has-snapshot'), true);
  assert.strictEqual(sw.els.snapABtn.getAttribute('aria-label'), 'Recall Snapshot A (Shift+Click to overwrite)');

  sw.clearSnapshotSlot('A', sw.els.snapABtn);
  assert.strictEqual(sw.els.snapABtn.hasAttribute('aria-pressed'), false);
  assert.strictEqual(sw.els.snapABtn.classList.contains('has-snapshot'), false);
  assert.strictEqual(sw.els.snapABtn.getAttribute('aria-label'), 'Save Snapshot A');
  assert.strictEqual(sw.els.snapABtn.textContent, 'Snap A');

  // --- Item 7: '1 sample' vs 'N samples' grammar ---
  sw.state.gainStripStale = false;
  sw.els.bypassCeiling.checked = false;
  sw.state.outputTelemetry = {
    durationSec: 1.0,
    peakDbfs: 0.0,
    rmsDbfs: -10.0,
    preCeilingPeakDbfs: 0.02,
    limitedSamples: 1,
    ceilingSamples: 1,
    over0dbfsSamples: 0,
  };
  sw.updateGainStagingStrip(false);
  assert.strictEqual(sw.els.gsCeiling.textContent, 'Soft-Limited (1 sample \u00b7 <0.1 dB trimmed)');

  sw.state.outputTelemetry.limitedSamples = 2;
  sw.state.outputTelemetry.ceilingSamples = 2;
  sw.updateGainStagingStrip(false);
  assert.strictEqual(sw.els.gsCeiling.textContent, 'Soft-Limited (2 samples \u00b7 <0.1 dB trimmed)');

  // Verify real renderPreview header parsing with X-Limited-Samples: 1
  customFetchHook = async (url) => {
    if (url.startsWith('/api/preview')) {
      return {
        ok: true,
        status: 200,
        headers: {
          get: (h) => ({
            'X-Active-Patch-Version': '1',
            'X-Render-Ms': '8',
            'X-Output-Duration-Sec': '1.0',
            'X-Output-Peak-Dbfs': '0.0',
            'X-Output-Rms-Dbfs': '-10.0',
            'X-Pre-Ceiling-Peak-Dbfs': '0.02',
            'X-Ceiling-Samples': '1',
            'X-Limited-Samples': '1',
            'X-Over-0dbfs-Samples': '0',
            'X-Sculpted-Histogram': Array(48).fill('0.1').join(','),
          }[h] ?? null),
        },
        json: async () => ({}),
        arrayBuffer: async () => new ArrayBuffer(16),
      };
    }
    return undefined;
  };
  clearTimeout(sw.state.previewTimer);
  sw.state.host = {
    id: 'host',
    path: 'demo:corner1',
    cli_path: 'demo:corner1',
    duration_sec: 1.0,
    sample_rate: 44100,
    channels: 2,
    peak_dbfs: -3.0,
    rms_dbfs: -12.0,
  };
  await sw.renderPreview();
  assert.strictEqual(sw.els.errorBanner.hidden, true, 'renderPreview should succeed without error');
  assert.strictEqual(sw.els.gsCeiling.textContent, 'Soft-Limited (1 sample \u00b7 <0.1 dB trimmed)');

  // Bypassed ceiling over 0 dBFS: 1 over vs 2 overs + clipWarnDialog singular/plural
  sw.els.bypassCeiling.checked = true;
  sw.state.gainStripStale = false;
  sw.state.outputTelemetry = {
    durationSec: 1.0,
    peakDbfs: 0.4,
    rmsDbfs: -8.0,
    preCeilingPeakDbfs: 0.4,
    limitedSamples: 0,
    ceilingSamples: 1,
    over0dbfsSamples: 1,
  };
  sw.updateGainStagingStrip(false);
  assert.match(sw.els.gsCeiling.textContent, /1 over \u2014 use 32-bit Float/);
  await sw.exportWav(24);
  assert.match(sw.els.clipWarnMsg.textContent, /\(1 sample over 0 dBFS\)/);
  sw.els.clipWarnDialog.close();

  sw.state.outputTelemetry.over0dbfsSamples = 2;
  sw.updateGainStagingStrip(false);
  assert.match(sw.els.gsCeiling.textContent, /2 overs \u2014 use 32-bit Float/);
  await sw.exportWav(24);
  assert.match(sw.els.clipWarnMsg.textContent, /\(2 samples over 0 dBFS\)/);
  sw.els.clipWarnDialog.close();
  sw.els.bypassCeiling.checked = false;
  customFetchHook = null;

  // --- Item 8: state.slotMutationBusy concurrency lock & 7-button disable + finally recovery ---
  const slotButtons = [
    sw.els.bounceHostBtn,
    sw.els.bounceDonorBtn,
    sw.els.undoBounceBtn,
    sw.els.hostUndoBounceBtn,
    sw.els.donorUndoBounceBtn,
    sw.els.swapSlotsBtn,
    sw.els.chimeraSwapBtn,
  ];
  sw.state.mode = 'single';
  sw.state.host = {
    id: 'host',
    path: 'demo:corner1',
    cli_path: 'demo:corner1',
    duration_sec: 1.0,
    sample_rate: 44100,
    channels: 2,
    peak_dbfs: -3.0,
    rms_dbfs: -12.0,
    can_undo: true,
    undo_depth: 1,
  };
  sw.state.donor = {
    id: 'donor',
    path: 'demo:corner2',
    cli_path: 'demo:corner2',
    duration_sec: 1.0,
    sample_rate: 44100,
    channels: 2,
    peak_dbfs: -3.0,
    rms_dbfs: -12.0,
    can_undo: true,
    undo_depth: 1,
  };
  sw.els.autoPreview.checked = false;
  sw.updateActionButtonsState();

  let resolveInFlight;
  let mutationFetches = 0;
  customFetchHook = async (url) => {
    if (url === '/api/bounce' || url === '/api/undo-bounce' || url === '/api/swap') {
      mutationFetches += 1;
      return new Promise((resolve) => {
        resolveInFlight = resolve;
      });
    }
    return undefined;
  };

  const pBounce = sw.bounceToSlot('host');
  assert.strictEqual(sw.state.slotMutationBusy, true);
  for (const btn of slotButtons) {
    assert.strictEqual(btn.disabled, true, `button #${btn.id} must be disabled while slotMutationBusy`);
  }

  // Overlapping programmatic calls and Shift+B/D/U/S hotkeys must be ignored while in flight
  await sw.bounceToSlot('donor');
  await sw.undoBounce('host');
  await sw.swapSlots();
  for (const k of ['B', 'D', 'U', 'S']) {
    fakeDocument.dispatchEvent({ type: 'keydown', shiftKey: true, key: k, preventDefault() {} });
  }
  assert.strictEqual(mutationFetches, 1, 'overlapping slot mutations must not dispatch extra fetches');

  resolveInFlight({
    ok: true,
    status: 200,
    json: async () => ({ ...sw.state.host, undo_depth: 2, can_undo: true }),
  });
  await pBounce;
  assert.strictEqual(sw.state.slotMutationBusy, false);
  assert.strictEqual(sw.els.bounceHostBtn.disabled, false);
  assert.strictEqual(sw.els.swapSlotsBtn.disabled, false);

  // Verify finally unlocks & restores buttons even when fetch rejects
  let rejectInFlight;
  customFetchHook = async (url) => {
    if (url === '/api/swap') {
      mutationFetches += 1;
      return new Promise((_, reject) => {
        rejectInFlight = reject;
      });
    }
    return undefined;
  };
  const pSwap = sw.swapSlots();
  assert.strictEqual(sw.state.slotMutationBusy, true);
  for (const btn of slotButtons) {
    assert.strictEqual(btn.disabled, true);
  }
  rejectInFlight(new Error('network boom'));
  await pSwap;
  assert.strictEqual(sw.state.slotMutationBusy, false, 'finally must clear slotMutationBusy on rejection');
  assert.strictEqual(sw.els.swapSlotsBtn.disabled, false, 'finally must re-enable swapSlotsBtn on rejection');
  assert.strictEqual(sw.els.bounceHostBtn.disabled, false);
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
        "Web UI Round 20 Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

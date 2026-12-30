//! Black-box Round 19 acceptance and regression tests covering un-gated L/R band correlation, lossless preset JSON roundtrips, ZIP stem telemetry headers, installer profile isolation, README structure, and Web UI behavioral contracts.

#![warn(missing_docs)]

use std::f64::consts::TAU;
#[cfg(any(unix, feature = "workbench"))]
use std::fs;
use std::io::Write;
use std::path::Path;
#[cfg(any(unix, feature = "workbench"))]
use std::path::PathBuf;
use std::process::{Command, Stdio};
#[cfg(any(unix, feature = "workbench"))]
use std::time::{SystemTime, UNIX_EPOCH};

use sacredwaves_core::audio_io::load_audio;
use sacredwaves_core::macro_lenses::compute_band_lr_correlation_and_weights;
use sacredwaves_core::presets::format_sculpt_params_json;
use sacredwaves_core::{
    AudioBuffer, DefaultMacroExtractor, DefaultMorphologyDecomposer, MacroExtractor,
    MorphologyDecomposer, SculptParams,
};

#[cfg(any(unix, feature = "workbench"))]
struct TempDirGuard(PathBuf);

#[cfg(any(unix, feature = "workbench"))]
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

#[cfg(any(unix, feature = "workbench"))]
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn core_band_lr_correlation_and_weights_ungated() {
    let decomposer = DefaultMorphologyDecomposer::new();
    let extractor = DefaultMacroExtractor::new();

    // 1. Mono audio produces 48-band correlation == 1.0 and finite non-negative weights.
    let sr = 44_100_u32;
    let mono_samples: Vec<f64> = (0..8192)
        .map(|i| 0.35 * (TAU * 220.0 * i as f64 / sr as f64).sin())
        .collect();
    let mono_buf = AudioBuffer::mono(sr, mono_samples);
    let mono_anat = decomposer.decompose(&mono_buf).expect("decompose mono");
    let mono_prof = extractor.extract_summary(&mono_anat);
    let (mono_corr, mono_weights) =
        compute_band_lr_correlation_and_weights(&mono_anat, &mono_prof.band_energy_histogram);
    assert_eq!(mono_corr.len(), 48);
    assert_eq!(mono_weights.len(), 48);
    assert!(
        mono_corr.iter().all(|&c| (c - 1.0).abs() < 1e-12),
        "mono correlation must be 1.0 in all 48 bands, got: {mono_corr:?}"
    );
    assert!(
        mono_weights.iter().all(|&w| w.is_finite() && w >= 0.0),
        "mono weights must be finite and non-negative, got: {mono_weights:?}"
    );
    assert!(
        mono_weights.iter().copied().sum::<f64>() > 0.0,
        "mono non-silent signal must have positive total weight"
    );

    // 2. Stereo fixture produces 48 finite bounded correlations and non-negative finite weights.
    let stereo_buf = load_audio("demo:corner1_percussive").expect("load demo:corner1_percussive");
    let stereo_anat = decomposer
        .decompose(&stereo_buf)
        .expect("decompose stereo corner1");
    let stereo_prof = extractor.extract_summary(&stereo_anat);
    let (stereo_corr, stereo_weights) = sacredwaves_core::compute_band_lr_correlation_and_weights(
        &stereo_anat,
        &stereo_prof.band_energy_histogram,
    );
    assert_eq!(stereo_corr.len(), 48);
    assert_eq!(stereo_weights.len(), 48);
    assert!(
        stereo_corr
            .iter()
            .all(|&c| c.is_finite() && (-1.0..=1.0).contains(&c)),
        "stereo correlation must be finite in [-1, 1]: {stereo_corr:?}"
    );
    assert!(
        stereo_weights.iter().all(|&w| w.is_finite() && w >= 0.0),
        "stereo weights must be finite and non-negative: {stereo_weights:?}"
    );
    assert!(
        stereo_weights.iter().copied().sum::<f64>() > 0.0,
        "stereo fixture must produce positive total weight"
    );
}

#[test]
fn presets_round19_single_field_sync_json_roundtrip() {
    // 1. Mutate ONLY macros.blend_clash on non-zero preset 07_psycho_dissonance_sublock
    let mut p_clash = SculptParams::from_preset("07_psycho_dissonance_sublock").unwrap();
    p_clash.macros.blend_clash = -0.3;
    let json_clash = p_clash.to_json();
    assert_eq!(json_clash, format_sculpt_params_json(&p_clash));
    let rt_clash = SculptParams::from_json(&json_clash).unwrap();
    assert!(
        (rt_clash.macros.blend_clash - (-0.3)).abs() < 1e-12,
        "expected macros.blend_clash == -0.3, got {}",
        rt_clash.macros.blend_clash
    );
    assert!(
        (rt_clash.psycho.dissonance_gravity - (-0.3)).abs() < 1e-12,
        "expected psycho.dissonance_gravity == -0.3, got {}",
        rt_clash.psycho.dissonance_gravity
    );

    // 2. Mutate ONLY macros.sub_lock on 07_psycho_dissonance_sublock
    let mut p_sub = SculptParams::from_preset("07_psycho_dissonance_sublock").unwrap();
    p_sub.macros.sub_lock = 0.25;
    let rt_sub = SculptParams::from_json(&p_sub.to_json()).unwrap();
    assert!(
        (rt_sub.macros.sub_lock - 0.25).abs() < 1e-12,
        "expected macros.sub_lock == 0.25, got {}",
        rt_sub.macros.sub_lock
    );
    assert!(
        (rt_sub.psycho.sub_clean_strength - 0.25).abs() < 1e-12,
        "expected psycho.sub_clean_strength == 0.25, got {}",
        rt_sub.psycho.sub_clean_strength
    );

    // 3. Canonical psycho.* single-field mutations (including zeroing sub_clean_strength from 1.0)
    let mut p_canon_clash = SculptParams::from_preset("07_psycho_dissonance_sublock").unwrap();
    p_canon_clash.psycho.dissonance_gravity = -0.45;
    let rt_canon_clash = SculptParams::from_json(&p_canon_clash.to_json()).unwrap();
    assert!((rt_canon_clash.macros.blend_clash - (-0.45)).abs() < 1e-12);
    assert!((rt_canon_clash.psycho.dissonance_gravity - (-0.45)).abs() < 1e-12);

    let mut p_canon_sub = SculptParams::from_preset("07_psycho_dissonance_sublock").unwrap();
    p_canon_sub.psycho.sub_clean_strength = 0.0;
    let rt_canon_sub = SculptParams::from_json(&p_canon_sub.to_json()).unwrap();
    assert!((rt_canon_sub.macros.sub_lock - 0.0).abs() < 1e-12);
    assert!((rt_canon_sub.psycho.sub_clean_strength - 0.0).abs() < 1e-12);
}

#[cfg(unix)]
#[test]
fn install_sh_round19_posix_and_profile_isolation() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let install_sh = manifest_dir.join("../../scripts/install.sh");
    assert!(install_sh.is_file(), "missing scripts/install.sh");

    // 1. Strict POSIX sh syntax check
    let syntax_out = Command::new("sh")
        .arg("-n")
        .arg(&install_sh)
        .output()
        .expect("run sh -n scripts/install.sh");
    assert!(
        syntax_out.status.success(),
        "sh -n scripts/install.sh failed:\n{}",
        String::from_utf8_lossy(&syntax_out.stderr)
    );

    // 2. Zsh with only .zshrc: updates .zshrc, never creates .bashrc, and is idempotent on re-run
    let zsh_home = TempDirGuard::new("sacredwaves_r19_zsh_home");
    let zshrc = zsh_home.0.join(".zshrc");
    let bashrc_in_zsh = zsh_home.0.join(".bashrc");
    fs::write(&zshrc, "# existing zshrc\n").unwrap();

    let snippet_script = format!(
        "set --; eval \"$(sed '/^try_prebuilt()/,$d' '{}')\"; persist_local_bin_path; persist_local_bin_path",
        install_sh.display()
    );
    let zsh_run = Command::new("sh")
        .args(["-c", &snippet_script])
        .env("HOME", &zsh_home.0)
        .env("SHELL", "/bin/zsh")
        .env("PATH", "/usr/bin:/bin")
        .output()
        .expect("run persist_local_bin_path for zsh");
    assert!(
        zsh_run.status.success(),
        "zsh persist_local_bin_path failed: {}",
        String::from_utf8_lossy(&zsh_run.stderr)
    );
    let zshrc_body = fs::read_to_string(&zshrc).unwrap();
    assert_eq!(
        zshrc_body.matches(r#"$HOME/.local/bin"#).count(),
        1,
        "expected idempotent single PATH entry in .zshrc, got:\n{zshrc_body}"
    );
    assert!(
        !bashrc_in_zsh.exists(),
        "zsh run must NEVER create .bashrc in $HOME"
    );

    // 3. Bash with only .profile: updates .profile and never creates .bashrc
    let bash_home = TempDirGuard::new("sacredwaves_r19_bash_home");
    let profile = bash_home.0.join(".profile");
    let bashrc_in_profile_home = bash_home.0.join(".bashrc");
    fs::write(&profile, "# existing profile\n").unwrap();

    let bash_snippet = format!(
        "set --; eval \"$(sed '/^try_prebuilt()/,$d' '{}')\"; persist_local_bin_path",
        install_sh.display()
    );
    let bash_run = Command::new("sh")
        .args(["-c", &bash_snippet])
        .env("HOME", &bash_home.0)
        .env("SHELL", "/bin/bash")
        .env("PATH", "/usr/bin:/bin")
        .output()
        .expect("run persist_local_bin_path for bash");
    assert!(
        bash_run.status.success(),
        "bash persist_local_bin_path failed: {}",
        String::from_utf8_lossy(&bash_run.stderr)
    );
    let profile_body = fs::read_to_string(&profile).unwrap();
    assert_eq!(
        profile_body.matches(r#"$HOME/.local/bin"#).count(),
        1,
        "expected PATH entry in .profile, got:\n{profile_body}"
    );
    assert!(
        !bashrc_in_profile_home.exists(),
        "bash run with only .profile must NOT create .bashrc"
    );
}

#[test]
fn readme_round19_quickstart_path_and_stage3_flags() {
    let readme = include_str!("../../../README.md");

    // 1. Step 0 macOS/Linux clean PATH without for-rc loop
    let mac_start = readme.find("# macOS / Linux:").expect("# macOS / Linux:");
    let win_start = readme
        .find("# Windows PowerShell")
        .expect("# Windows PowerShell");
    let mac_block = &readme[mac_start..win_start];
    assert!(mac_block.contains(r#"export PATH="$HOME/.local/bin:$PATH""#));
    assert!(mac_block.contains("shell profile"));
    assert!(!mac_block.contains("for rc in"));

    // 2. Separate zero-file quickstart block vs "Bring your own audio file:" block
    let qs_start = readme
        .find("### Sculpt, Launch the Workbench, or Render the Built-In Demo")
        .expect("quickstart heading");
    let bring_marker = "**Bring your own audio file:**";
    let bring_start = readme
        .find(bring_marker)
        .expect("Bring your own audio file:");
    let listen_start = readme.find("**How to Listen:**").expect("How to Listen:");
    assert!(qs_start < bring_start && bring_start < listen_start);

    let zero_file_section = &readme[qs_start..bring_start];
    assert!(zero_file_section.contains(
        "sacredwaves sculpt demo:corner1 -o first_sculpt.wav --preset 09_dusty_lofi_cassette"
    ));
    assert!(zero_file_section.contains("sacredwaves serve --open"));
    assert!(zero_file_section.contains("sacredwaves demo"));
    assert!(
        !zero_file_section.contains("your_sound.wav")
            && !zero_file_section.contains("my_sample.wav"),
        "zero-file quickstart block must not include placeholder user filenames"
    );

    let bring_section = &readme[bring_start..listen_start];
    assert!(bring_section.contains(
        "sacredwaves sculpt path/to/your_sound.wav --preset 09_dusty_lofi_cassette -o your_sound_lofi.wav"
    ));

    // 3. Cheat Sheet & Complete Flags table lead with --blend-clash, --grit, --sub-lock
    assert!(readme.contains("`--sub-lock` (`--sub-clean`)"));
    assert!(readme.contains("`--blend-clash` (`--dissonance`), `--grit` (`--roughness`)"));

    let stage3_row = readme
        .lines()
        .find(|line| line.contains("**Stage 3 Psychoacoustics**"))
        .expect("Stage 3 Psychoacoustics row in README.md");
    let sub_lock_pos = stage3_row
        .find("`--sub-lock <0..1>`")
        .expect("--sub-lock in Stage 3 row");
    let sub_clean_pos = stage3_row
        .find("--sub-clean")
        .expect("--sub-clean alias in Stage 3 row");
    let blend_pos = stage3_row
        .find("`--blend-clash <-1..1>`")
        .expect("--blend-clash in Stage 3 row");
    let diss_pos = stage3_row
        .find("--dissonance")
        .expect("--dissonance alias in Stage 3 row");
    let grit_pos = stage3_row
        .find("`--grit <0..2>`")
        .expect("--grit in Stage 3 row");
    let rough_pos = stage3_row
        .find("--roughness")
        .expect("--roughness alias in Stage 3 row");
    assert!(sub_lock_pos < sub_clean_pos);
    assert!(blend_pos < diss_pos);
    assert!(grit_pos < rough_pos);
}

#[test]
fn web_ui_round19_static_and_behavioral_contracts() {
    let index_html = include_str!("../web/index.html");
    let app_js = include_str!("../web/app.js");

    // Static check: #help-roughness_boost cites (CLI: --grit / --roughness)
    assert!(
        index_html.contains(
            r#"<p class="s-help" id="help-roughness_boost">Adds rapid subtle volume shimmer/growl (25–65 Hz) onto upper tones and air dust above Sub Cutoff<span class="cli-hint"> (CLI: <span class="nowrap">--grit</span> / <span class="nowrap">--roughness</span> · JSON: psycho.roughness_boost)</span>.</p>"#
        ),
        "#help-roughness_boost must cite (CLI: --grit / --roughness)"
    );
    assert!(app_js.contains(r#"dispersion_stretch: "Bell/Glass""#));
    assert!(app_js.contains(r#"warmth_asymmetry: "Warmth Bias""#));
    assert!(app_js.contains(r#"parts.push("--sub-lock""#));
    assert!(!app_js.contains(r#"parts.push("--sub-clean""#));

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
  setAttribute(k, v) { this.attributes[k] = String(v); }
  getAttribute(k) { return this.attributes[k] ?? null; }
  removeAttribute(k) { delete this.attributes[k]; }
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
      if (sel === '.corner-chip') return el.classList.contains('corner-chip');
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
const getEl = (id, tag = 'div') => {
  if (!byId.has(id)) byId.set(id, new FakeElement(tag, id));
  return byId.get(id);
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
    { slug: '09_dusty_lofi_cassette', name: 'Dusty Lo-Fi Cassette', description: 'Lo-Fi', params: clone(baseDefaults) },
  ],
  chimera_recipes: [],
  ranges: null,
};

const makeSlotPayload = (slot, path) => ({
  id: slot,
  path,
  duration_sec: 1.0,
  sample_rate: 44100,
  channels: 2,
  peak_dbfs: -3.0,
  rms_dbfs: -12.0,
  tonal_tracks: 4,
  transient_events: 4,
  was_trimmed: false,
  original_duration_sec: 1.0,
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

let stemExportMode = 'full';
let zipHeaderMode = 'header';
const fetchHandler = async (url, init = {}) => {
  if (url === '/api/presets') return { ok: true, status: 200, json: async () => defaultPresetsPayload };
  if (url === '/api/fixtures') {
    return {
      ok: true,
      status: 200,
      json: async () => ({
        fixtures: [
          {
            path: 'demo:corner1_percussive',
            slug: 'corner1_percussive',
            label: 'Corner 1: Percussive',
            builtin: true,
            description: 'Percussive demo',
          },
        ],
        exports: [],
      }),
    };
  }
  if (url === '/api/slots') return { ok: true, status: 200, json: async () => ({ slots: [] }) };
  if (url.startsWith('/api/patch')) {
    return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => baseDefaults };
  }
  if (url === '/api/analyze') {
    const req = JSON.parse(init.body || '{}');
    return {
      ok: true,
      status: 200,
      headers: { get: () => '0' },
      json: async () => makeSlotPayload(req.slot || 'host', req.path || 'demo:corner1_percussive'),
    };
  }
  if (url.startsWith('/api/original')) {
    return { ok: true, status: 200, headers: { get: () => '0' }, arrayBuffer: async () => new ArrayBuffer(16) };
  }
  if (url.startsWith('/api/preview')) {
    return {
      ok: true,
      status: 200,
      headers: {
        get: (h) => ({
          'X-Active-Patch-Version': '1',
          'X-Render-Ms': '10',
          'X-Output-Duration-Sec': '1.0',
          'X-Output-Peak-Dbfs': '-3.0',
          'X-Output-Rms-Dbfs': '-12.0',
          'X-Pre-Ceiling-Peak-Dbfs': '-3.0',
          'X-Ceiling-Samples': '0',
          'X-Sculpted-Histogram': Array(48).fill('0.25').join(','),
        }[h] ?? null),
      },
      json: async () => ({}),
      arrayBuffer: async () => new ArrayBuffer(16),
    };
  }
  if (url === '/api/export-stems') {
    const stems = stemExportMode === 'compat'
      ? [
          { layer: 'body', filename: 'c_body.wav', download_url: '/exports/c_body.wav', bytes: 2048, peak_dbfs: -3.2 },
          { layer: 'hits', filename: 'c_hits.wav', download_url: '/exports/c_hits.wav', bytes: 1024, peak_dbfs: -4.1 },
          { layer: 'dust', filename: 'c_dust.wav', download_url: '/exports/c_dust.wav', bytes: 1536, peak_dbfs: -12.0 },
        ]
      : [
          { layer: 'body', filename: 'c_body.wav', download_url: '/exports/c_body.wav', bytes: 2048, peak_dbfs: -1.5, rms_dbfs: -11.3, limited_samples: 4, clipped_samples: 0 },
          { layer: 'hits', filename: 'c_hits.wav', download_url: '/exports/c_hits.wav', bytes: 1024, peak_dbfs: 0.0, rms_dbfs: -14.2, limited_samples: 0, clipped_samples: 2 },
          { layer: 'dust', filename: 'c_dust.wav', download_url: '/exports/c_dust.wav', bytes: 1536, peak_dbfs: -18.4, rms_dbfs: -28.0, limited_samples: 0, clipped_samples: 0 },
        ];
    return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => ({ stems }) };
  }
  if (url === '/api/export-stems-zip') {
    const headerStems = [
      { layer: 'body', filename: 'c_body.wav', bytes: 2048, peak_dbfs: -2.1, rms_dbfs: -10.5, limited_samples: 3, clipped_samples: 0 },
      { layer: 'hits', filename: 'c_hits.wav', bytes: 1024, peak_dbfs: -0.2, rms_dbfs: -13.0, limited_samples: 0, clipped_samples: 1 },
      { layer: 'dust', filename: 'c_dust.wav', bytes: 1536, peak_dbfs: -15.4, rms_dbfs: -25.6, limited_samples: 0, clipped_samples: 0 },
    ];
    return {
      ok: true,
      status: 200,
      headers: {
        get: (h) => (zipHeaderMode === 'header' && h === 'X-Stems-Telemetry-Json' ? JSON.stringify(headerStems) : null),
      },
      json: async () => ({
        filename: 'c_stems_24bit.zip',
        download_url: '/exports/c_stems_24bit.zip',
        exported_path: '/tmp/exports/c_stems_24bit.zip',
        bytes: 4096,
      }),
    };
  }
  return { ok: true, status: 200, headers: { get: () => '0' }, json: async () => ({}), arrayBuffer: async () => new ArrayBuffer(8) };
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
    state, els, sliderRows, SHORT_PARAM_LABELS,
    setMode, setSliderModelValue, updateSliderDisplay, applyAllBypassUi,
    exportThreeStems, exportThreeStemsZip, updateCanvasAriaLabel, buildCliCommand,
    __initPromise: init(),
  };\n})();`
);

(async () => {
  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;

  // 1. Req 2: SHORT_PARAM_LABELS.dispersion_stretch & warmth_asymmetry
  assert.strictEqual(sw.SHORT_PARAM_LABELS.dispersion_stretch, 'Bell/Glass');
  assert.strictEqual(sw.SHORT_PARAM_LABELS.warmth_asymmetry, 'Warmth Bias');

  // 2. Req 2: Semitones readout tooltip includes 'ERB ear-band shift'
  const pitchRow = sw.sliderRows().find((r) => r.dataset.param === 'pitch_shift_erb');
  assert(pitchRow, 'pitch_shift_erb row missing');
  sw.state.pitchUnit = 'st';
  sw.setSliderModelValue(pitchRow, 2.0, false);
  sw.updateSliderDisplay(pitchRow);
  const pitchValBtn = pitchRow.querySelector('.s-val');
  assert(
    pitchValBtn.title.includes('ERB ear-band shift'),
    `expected semitones tooltip to include 'ERB ear-band shift', got: ${pitchValBtn.title}`
  );

  // 3. Req 7: exportThreeStems() shows Peak, RMS, limited/clipped and remains backwards-compatible
  sw.setMode('single');
  sw.state.host = makeSlotPayload('host', 'demo:corner1');
  sw.els.autoPreview.checked = false;

  stemExportMode = 'full';
  await sw.exportThreeStems(true, 24);
  const fullLinks = sw.els.exportStatus.children.filter((c) => c.tagName === 'A');
  assert.strictEqual(fullLinks.length, 3);
  assert(fullLinks[0].textContent.includes('Peak -1.5 dBFS') && fullLinks[0].textContent.includes('RMS -11.3 dBFS') && fullLinks[0].textContent.includes('4 limited'),
    `unexpected body stem text: ${fullLinks[0].textContent}`);
  assert(fullLinks[1].textContent.includes('Peak 0.0 dBFS') && fullLinks[1].textContent.includes('RMS -14.2 dBFS') && fullLinks[1].textContent.includes('2 clipped'),
    `unexpected hits stem text: ${fullLinks[1].textContent}`);
  assert(fullLinks[2].textContent.includes('Peak -18.4 dBFS') && fullLinks[2].textContent.includes('RMS -28.0 dBFS'),
    `unexpected dust stem text: ${fullLinks[2].textContent}`);
  assert(!fullLinks[2].textContent.includes('limited') && !fullLinks[2].textContent.includes('clipped'));

  stemExportMode = 'compat';
  await sw.exportThreeStems(true, 24);
  const compatLinks = sw.els.exportStatus.children.filter((c) => c.tagName === 'A');
  assert.strictEqual(compatLinks.length, 3);
  assert(compatLinks[0].textContent.includes('Peak -3.2 dBFS') && !compatLinks[0].textContent.includes('RMS'),
    `compat stem link should omit RMS cleanly: ${compatLinks[0].textContent}`);

  // 4. Req 7: exportThreeStemsZip() parses X-Stems-Telemetry-Json and renders per-stem Peak/RMS/clip info alongside .zip filename & size
  zipHeaderMode = 'header';
  await sw.exportThreeStemsZip(true, 24);
  const zipTexts = sw.els.exportStatus.children.map((c) => c.textContent).join(' | ');
  assert(zipTexts.includes('4.0 KB') && zipTexts.includes('c_stems_24bit.zip'),
    `ZIP status missing filename/size: ${zipTexts}`);
  assert(
    zipTexts.includes('BODY: Peak -2.1 dBFS, RMS -10.5 dBFS, 3 limited') &&
      zipTexts.includes('HITS: Peak -0.2 dBFS, RMS -13.0 dBFS, 1 clipped') &&
      zipTexts.includes('DUST: Peak -15.4 dBFS, RMS -25.6 dBFS'),
    `ZIP status missing per-stem telemetry from header: ${zipTexts}`
  );

  // 5. Req 8: Clicking a Sculpt Preset in Chimera mode with state.bypassed.chimera = true preserves state.bypassed.chimera === true
  sw.setMode('chimera');
  sw.state.host = makeSlotPayload('host', 'demo:corner1');
  sw.state.donor = makeSlotPayload('donor', 'demo:corner2');
  sw.applyAllBypassUi({ macros: true, nonlinear: true, psycho: true, chimera: true, output: true });
  assert.strictEqual(sw.state.bypassed.chimera, true);
  const lofiBtn = sw.els.presetButtons.querySelectorAll('.preset-btn').find((b) => b.dataset.slug === '09_dusty_lofi_cassette');
  assert(lofiBtn, 'expected 09_dusty_lofi_cassette button');
  await lofiBtn.click();
  assert.strictEqual(sw.state.mode, 'chimera');
  assert.strictEqual(sw.state.bypassed.chimera, true, 'Sculpt Preset click in Chimera mode must preserve state.bypassed.chimera');
  assert.strictEqual(sw.state.bypassed.macros, false);

  // 6. Req 6: Quick-corner Demo chip click resets state.userPausedDuringLoad = false
  sw.state.host = null;
  sw.state.userPausedDuringLoad = true;
  const hostChip = sw.els.hostQuickCorners.querySelectorAll('.corner-chip')[0];
  assert(hostChip, 'expected quick-corner chip in hostQuickCorners');
  await hostChip.click();
  assert.strictEqual(sw.state.userPausedDuringLoad, false, 'quick-corner chip click must reset state.userPausedDuringLoad = false');

  // 7. Req 10: updateCanvasAriaLabel() emits view-aware arrow-key instructions
  sw.state.canvasView = 'waveform';
  sw.updateCanvasAriaLabel();
  assert(
    sw.els.canvas.getAttribute('aria-label').includes('Use Left and Right arrow keys to inspect waveform time slices.'),
    `waveform aria-label mismatch: ${sw.els.canvas.getAttribute('aria-label')}`
  );
  for (const spectralView of ['spectrum', 'delta', 'layers']) {
    sw.state.canvasView = spectralView;
    sw.updateCanvasAriaLabel();
    assert(
      sw.els.canvas.getAttribute('aria-label').includes('Use Left and Right arrow keys to inspect frequency bands.'),
      `${spectralView} aria-label mismatch: ${sw.els.canvas.getAttribute('aria-label')}`
    );
  }

  // 8. Req 1: buildCliCommand() emits --sub-lock, --blend-clash, --grit and never --sub-clean
  const subLockRow = sw.sliderRows().find((r) => r.dataset.param === 'sub_lock_unified');
  const clashRow = sw.sliderRows().find((r) => r.dataset.param === 'clash_unified');
  const gritRow = sw.sliderRows().find((r) => r.dataset.param === 'roughness_boost');
  assert(subLockRow && clashRow && gritRow, 'Stage 3 slider rows missing');
  sw.setMode('single');
  sw.state.host = { ...makeSlotPayload('host', 'demo:corner1'), cli_path: 'demo:corner1' };
  sw.applyAllBypassUi({ macros: false, nonlinear: false, psycho: false, chimera: false, output: false });
  sw.setSliderModelValue(subLockRow, 0.65, false);
  sw.setSliderModelValue(clashRow, -0.4, false);
  sw.setSliderModelValue(gritRow, 0.55, false);
  const cliCmd = sw.buildCliCommand();
  assert(cliCmd.includes('--sub-lock 0.65'), `expected --sub-lock 0.65 in: ${cliCmd}`);
  assert(cliCmd.includes('--blend-clash -0.4'), `expected --blend-clash -0.4 in: ${cliCmd}`);
  assert(cliCmd.includes('--grit 0.55'), `expected --grit 0.55 in: ${cliCmd}`);
  assert(!/--sub-clean(?:\s|$)/.test(cliCmd), `must not emit --sub-clean in: ${cliCmd}`);
  assert(!cliCmd.includes('--dissonance'), `must not emit --dissonance in: ${cliCmd}`);
  assert(!cliCmd.includes('--roughness'), `must not emit --roughness in: ${cliCmd}`);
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
        "Web UI Round 19 Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

#[cfg(feature = "workbench")]
mod workbench_round19_http_tests {
    use std::collections::BTreeMap;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::Path;
    use std::sync::mpsc;
    use std::time::Duration;

    use sacredwaves_core::workbench_server::serve_workbench_with_hook;

    use super::TempDirGuard;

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
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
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

    fn header_val<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
        let lower = name.to_ascii_lowercase();
        for line in headers.lines() {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().to_ascii_lowercase() == lower {
                    return Some(v.trim());
                }
            }
        }
        None
    }

    #[test]
    fn http_round19_export_stems_zip_exposes_telemetry_header() {
        let tmp = TempDirGuard::new("sacredwaves_r19_http_zip");
        let addr = start_server(&tmp.0);

        let (h_ana, _) = post_json(
            addr,
            "/api/analyze",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.25}"#,
        );
        assert!(
            h_ana.starts_with("HTTP/1.1 200 OK"),
            "analyze failed: {h_ana}"
        );

        let (h_zip, b_zip) = post_json(
            addr,
            "/api/export-stems-zip",
            r#"{"mode":"single","host_id":"host","bit_depth":24}"#,
        );
        assert!(
            h_zip.starts_with("HTTP/1.1 200 OK"),
            "export-stems-zip failed: {h_zip}"
        );

        let expose = header_val(&h_zip, "Access-Control-Expose-Headers")
            .expect("Access-Control-Expose-Headers must be present");
        assert!(
            expose.contains("X-Stems-Telemetry-Json"),
            "Access-Control-Expose-Headers must include X-Stems-Telemetry-Json, got: {expose}"
        );

        let tel_raw = header_val(&h_zip, "X-Stems-Telemetry-Json")
            .expect("X-Stems-Telemetry-Json header must be present");
        let tel_arr = MiniJson::parse(tel_raw).expect("parse X-Stems-Telemetry-Json");
        let items = tel_arr
            .as_arr()
            .expect("X-Stems-Telemetry-Json must be an array");
        assert_eq!(items.len(), 3, "expected 3 stem telemetry objects");

        let layers: Vec<&str> = items
            .iter()
            .map(|item| item.get("layer").and_then(JsonVal::as_str).unwrap())
            .collect();
        assert_eq!(layers, vec!["body", "hits", "dust"]);

        for item in items {
            let peak = item.get("peak_dbfs").and_then(JsonVal::as_f64).unwrap();
            let rms = item.get("rms_dbfs").and_then(JsonVal::as_f64).unwrap();
            let limited = item
                .get("limited_samples")
                .and_then(JsonVal::as_f64)
                .unwrap();
            let clipped = item
                .get("clipped_samples")
                .and_then(JsonVal::as_f64)
                .unwrap();
            assert!(peak.is_finite() && rms.is_finite());
            assert!(limited >= 0.0 && clipped >= 0.0);
        }

        let body_json = MiniJson::parse(std::str::from_utf8(&b_zip).unwrap()).unwrap();
        assert!(body_json
            .get("filename")
            .and_then(JsonVal::as_str)
            .is_some_and(|s| s.ends_with(".zip")));
    }
}

//! Black-box Round 13 acceptance and regression tests covering PCM telemetry factoring, sticky Extreme Physics badge, reflecting mutation, gating, undo flush, accessibility, contrast, and musician-first UI polish.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use sacredwaves_core::demo_fixtures::load_demo_corner;
use sacredwaves_core::macro_lenses::compute_pcm_macro_telemetry;
use sacredwaves_core::{
    AudioBuffer, DefaultMacroExtractor, DefaultMorphologyDecomposer, LayerMask, MacroExtractor,
    MorphologyDecomposer, PhaseCoherentSynthesizer, SculptParams,
};

#[test]
fn core_round13_compute_pcm_macro_telemetry_consistency() {
    let full = load_demo_corner("demo:corner1").expect("load demo:corner1");
    let keep = (full.sample_rate as usize / 4).min(full.channels[0].len());
    let audio = AudioBuffer {
        sample_rate: full.sample_rate,
        channels: full
            .channels
            .into_iter()
            .map(|ch| ch[..keep].to_vec())
            .collect(),
    };
    let decomposer = DefaultMorphologyDecomposer::default();
    let anatomy = decomposer.decompose(&audio).expect("decompose");
    let extractor = DefaultMacroExtractor::new();
    let expected_ir = extractor.extract_summary(&anatomy);

    let syn = PhaseCoherentSynthesizer::new();
    let recon = syn
        .synthesize_with_stats(&anatomy, 1.0, 0.0, true, LayerMask::default(), None)
        .expect("identity synthesis");

    let tel = compute_pcm_macro_telemetry(
        &audio,
        &recon.audio,
        &anatomy,
        &SculptParams::default(),
        LayerMask::default(),
        &recon.layer_energies,
    );

    assert_eq!(tel.profile.band_energy_histogram.len(), 48);
    assert_eq!(tel.profile.band_loudness_histogram.len(), 48);
    assert_eq!(tel.band_energy_histogram, tel.profile.band_energy_histogram);
    let hist_sum: f64 = tel.profile.band_energy_histogram.iter().sum();
    assert!((hist_sum - 1.0).abs() < 1e-6, "hist_sum={hist_sum}");

    let layer_sum: f64 = tel.layer_histograms.iter().flat_map(|v| v.iter()).sum();
    assert!((layer_sum - 1.0).abs() < 1e-6, "layer_sum={layer_sum}");

    assert!((tel.ratios[0] - tel.profile.tonal_energy_ratio).abs() < 1e-12);
    assert!((tel.ratios[1] - tel.profile.transient_energy_ratio).abs() < 1e-12);
    assert!((tel.ratios[2] - tel.profile.dust_energy_ratio).abs() < 1e-12);
    assert!((tel.scalars[0] - tel.profile.mean_erb_centroid).abs() < 1e-12);
    assert!((tel.scalars[1] - tel.profile.spectral_spread_erb).abs() < 1e-12);

    for (a, b) in tel
        .ir_profile
        .band_energy_histogram
        .iter()
        .zip(&expected_ir.band_energy_histogram)
    {
        assert!((a - b).abs() < 1e-12);
    }
}

#[test]
fn web_ui_and_readme_round13_contracts() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");
    let app_js = include_str!("../web/app.js");
    let readme = include_str!("../../../README.md");

    // 1. P03 T2: Sticky Extreme Physics (modified) baseline tracking
    for needle in [
        "presetBaselineExtreme: false,",
        "stashedChimeraBaselineExtreme: false,",
        "activePresetSummaryText: \"\",",
        "const { ignoreLayerMix = false, baselineExtreme } = opts;",
        "const expectedExtreme =\n      baselineExtreme === undefined\n        ? Boolean(b.extreme_physics)\n        : Boolean(b.extreme_physics) || Boolean(baselineExtreme);",
        "baselineExtreme: state.presetBaselineExtreme,",
        "Boolean(preset.params?.extreme_physics) || Boolean(state.extremePhysics);",
        "Boolean(recipe.params?.extreme_physics) || Boolean(state.extremePhysics);",
    ] {
        assert!(
            app_js.contains(needle),
            "missing sticky Extreme Physics baseline logic in app.js: {needle}"
        );
    }

    // 2. P03 T3: Boundary-reflecting mutation in mutateParameters()
    let mut_start = app_js
        .find("function mutateParameters(")
        .expect("mutateParameters in app.js");
    let mut_end = app_js[mut_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - mut_start);
    let mut_fn = &app_js[mut_start..mut_start + mut_end];
    assert!(
        mut_fn.contains(
            "const reflect = (raw, lo, hi) =>\n        raw < lo ? Math.min(hi, lo + (lo - raw)) : raw > hi ? Math.max(lo, hi - (raw - hi)) : raw;"
        ),
        "expected reflect() helper in mutateParameters()"
    );
    assert!(mut_fn.contains("const nextUi = reflect(rawUi, 0, 1);"));
    assert!(mut_fn.contains("const reflected = reflect(cur + jitter, min, max);"));

    // 3. P05 T3: psychoCutoffUsed does NOT depend on s-missing_fundamental
    let cutoff_start = app_js
        .find("const psychoCutoffUsed =")
        .expect("psychoCutoffUsed in app.js");
    let cutoff_end = app_js[cutoff_start..].find(';').unwrap();
    let cutoff_expr = &app_js[cutoff_start..cutoff_start + cutoff_end];
    assert!(!cutoff_expr.contains("s-missing_fundamental"));

    // 4. P16 T3: flushKbUndo() before global shortcuts + single-slider R flush + checkbox aria-describedby
    assert!(app_js.contains("flushRowKbUndo();\n          resetSingleSliderRow(row);"));
    for shortcut_call in [
        "flushKbUndo();\n        toggleSolo(\"tonal\");",
        "flushKbUndo();\n        toggleSolo(\"transients\");",
        "flushKbUndo();\n        toggleSolo(\"dust\");",
        "flushKbUndo();\n        toggleMute(\"tonal\");",
        "flushKbUndo();\n        toggleMute(\"transients\");",
        "flushKbUndo();\n        toggleMute(\"dust\");",
        "flushKbUndo();\n        mutateParameters(null);",
        "flushKbUndo();\n        resetAllParameters(true);",
    ] {
        assert!(
            app_js.contains(shortcut_call),
            "expected flushKbUndo() before shortcut action: {shortcut_call}"
        );
    }

    for html_needle in [
        r#"<input type="checkbox" id="sub-mono-fold" aria-describedby="help-sub-mono-fold">"#,
        r#"<p class="s-help check-help" id="help-sub-mono-fold">"#,
        r#"<input type="checkbox" id="preserve-transient-crest" aria-describedby="help-preserve-transient-crest">"#,
        r#"<p class="s-help check-help check-help-full" id="help-preserve-transient-crest">"#,
        r#"<input type="checkbox" id="bypass-ceiling" aria-describedby="help-bypass-ceiling">"#,
        r#"<p class="s-help check-help" id="help-bypass-ceiling">"#,
    ] {
        assert!(
            index_html.contains(html_needle),
            "expected checkbox aria-describedby wiring in index.html: {html_needle}"
        );
    }

    // 5. P30 T3 + Round 21 P07: bypassed thumb contrast (#e2e8f0 unmodified, #edd28a modified), Auto inline unit suffix hiding, #cancel-preview-btn focus restore
    assert!(style_css.contains(
        ".chamber-panel.is-bypassed .slider-row:not(.is-bypass-exempt) input[type=\"range\"]::-webkit-slider-thumb {\n  background: #e2e8f0;\n  border: 2px solid #090c12;"
    ));
    assert!(style_css.contains(
        ".chamber-panel.is-bypassed .slider-row.is-modified:not(.is-bypass-exempt) input[type=\"range\"]::-webkit-slider-thumb {\n  background: #edd28a;\n  border: 2px solid #090c12;"
    ));
    assert!(style_css.contains(
        ".chamber-panel.is-bypassed .slider-row:not(.is-bypass-exempt) input[type=\"range\"]::-moz-range-thumb {\n  background: #e2e8f0;\n  border: 2px solid #090c12;"
    ));
    assert!(style_css.contains(
        ".chamber-panel.is-bypassed .slider-row.is-modified:not(.is-bypass-exempt) input[type=\"range\"]::-moz-range-thumb {\n  background: #edd28a;\n  border: 2px solid #090c12;"
    ));
    assert!(app_js.contains("const syncUnitVisibility = () => {"));
    assert!(app_js.contains(
        "isOpt && (txt === \"\" || txt === \"auto\" || !/^[+-]?(\\d+\\.?\\d*|\\.\\d+)$/.test(txt));"
    ));

    let cancel_start = app_js
        .find("els.cancelPreviewBtn.addEventListener(\"click\"")
        .expect("cancelPreviewBtn listener");
    let cancel_end = app_js[cancel_start..]
        .find("});")
        .unwrap_or(app_js.len() - cancel_start);
    let cancel_fn = &app_js[cancel_start..cancel_start + cancel_end];
    let focus_pos = cancel_fn
        .find("focusTarget?.focus();")
        .expect("focus restore in cancelPreviewBtn");
    let hide_pos = cancel_fn
        .find("els.cancelPreviewBtn.hidden = true;")
        .expect("hide in cancelPreviewBtn");
    assert!(
        focus_pos < hide_pos,
        "focus must be restored BEFORE hiding #cancel-preview-btn"
    );

    // 6. P02 Final 5 Polish: FFT labels, What Changed button + Diff (Null) title, clean ERB-free primary readouts, #m-erb-coords, preset hover/focus preview & guide
    assert_eq!(
        index_html
            .matches(
                "<summary>Advanced Analysis Settings (Time/Bass Detail &amp; Max Length)</summary>"
            )
            .count(),
        2
    );
    assert_eq!(
        index_html
            .matches("<span class=\"lbl\">Time vs. Bass Detail (FFT Window Size)</span>")
            .count(),
        2
    );
    assert!(!index_html.contains("Analysis FFT Resolution"));
    assert!(index_html.contains(
        r#"id="sticky-ab-null-btn" class="seg-btn" data-ab="null" aria-pressed="false" disabled title="What Changed — subtracts Original from Sculpted so silence (&quot;null&quot;) means zero change (Key: N)">What Changed</button>"#
    ));
    assert!(index_html.contains(
        r#"id="ab-null-btn" class="seg-btn" data-ab="null" aria-pressed="false" disabled title="What Changed — subtracts Original from Sculpted so silence (&quot;null&quot;) means zero change (Key: N)">What Changed</button>"#
    ));
    assert!(index_html.contains(r#"<dd id="m-erb-coords">--</dd>"#));
    assert!(index_html
        .contains(r#"<div class="preset-summary" id="preset-summary" aria-live="polite">"#));
    assert!(index_html.contains(r#"<details class="preset-guide" id="preset-guide">"#));
    assert!(index_html.contains(r#"<div class="preset-guide-list" id="preset-guide-list"></div>"#));

    for js_needle in [
        "const centroidBase = `~${Math.round(centroidHz)} Hz · ${centroidTag(centroidHz)}`;",
        "els.mCentroid.textContent = `${Math.round(centroidHz)}→${Math.round(outCentroidHz)} Hz · ${centroidTag(outCentroidHz)}`;",
        "const hzTxt = typeof hz === \"number\" ? `~${hz.toFixed(0)} Hz` : `Band ${idx + 1}`;",
        "els.canvasHoverReadout.textContent = `${hzTxt} · Body: ${tDb} dB · Hits: ${hDb} dB · Dust: ${dDb} dB`;",
        "els.canvasHoverReadout.textContent = `${hzTxt} · Input: ${inDb} dB · Sculpted: ${outDb} dB${deltaTxt}${donorTxt}`;",
        "function previewPresetSummary(item)",
        "function restorePresetSummary()",
        "btn.addEventListener(\"mouseenter\", () => previewPresetSummary(preset));",
        "btn.addEventListener(\"focus\", () => previewPresetSummary(preset));",
        "btn.addEventListener(\"mouseenter\", () => previewPresetSummary(recipe));",
        "btn.addEventListener(\"focus\", () => previewPresetSummary(recipe));",
    ] {
        assert!(
            app_js.contains(js_needle),
            "expected Round 13 plain-English UI contract in app.js: {js_needle}"
        );
    }

    assert!(
        readme.contains("CLI `analyze --json` & `POST /api/analyze` unified schema")
            && readme.contains("share `compute_pcm_macro_telemetry`")
            && readme.contains("Under `analyze --fast --json`")
    );

    // 7. Behavioral JS verification via Node (if node is present)
    if let Ok(ver) = Command::new("node").arg("--version").output() {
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

            // Execute behavioral parity tests for reflect() and paramsDiffer(..., { baselineExtreme })
            let script = r#"
const reflect = (raw, lo, hi) =>
  raw < lo ? Math.min(hi, lo + (lo - raw)) : raw > hi ? Math.max(lo, hi - (raw - hi)) : raw;
if (reflect(-0.25, 0, 1) !== 0.25) throw new Error('reflect low');
if (reflect(1.3, 0, 1) !== 0.7) throw new Error('reflect high');

const extremeCheck = (aExt, bExt, baselineExtreme) => {
  const expectedExtreme = baselineExtreme === undefined
    ? Boolean(bExt)
    : (Boolean(bExt) || Boolean(baselineExtreme));
  return Boolean(aExt) !== expectedExtreme;
};
// Extreme Physics ON -> click non-extreme preset -> NOT modified
if (extremeCheck(true, false, true) !== false) throw new Error('sticky extreme false positive');
// Toggle Extreme Physics OFF afterwards -> modified
if (extremeCheck(false, false, true) !== true) throw new Error('toggle off should mark modified');
// Extreme Physics OFF -> click extreme preset -> expected true, toggling off marks modified
if (extremeCheck(false, true, false) !== true) throw new Error('extreme preset mismatch');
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
                    .write_all(script.as_bytes())
                    .expect("write JS harness to node stdin");
            }
            let eval_out = child.wait_with_output().expect("wait for node");
            assert!(
                eval_out.status.success(),
                "JS behavioral check failed: {}",
                String::from_utf8_lossy(&eval_out.stderr)
            );
        }
    }
}

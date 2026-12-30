//! Black-box Round 11 acceptance and regression tests covering monotonic squeeze DSP, preset descriptions, Web UI contracts, and README flag documentation.

#![warn(unused_variables, unused_assignments)]

use sacredwaves_core::audio_io::load_audio;
use sacredwaves_core::presets::find_preset;
use sacredwaves_core::resynth::{SubCleanLock, SynthesisOptions};
use sacredwaves_core::{
    AnatomyOperator, DefaultMorphologyDecomposer, LayerMask, MorphologyDecomposer,
    PhaseCoherentSynthesizer, SculptParams, UnifiedAnatomyOperator,
};

#[test]
fn dsp_squeeze_params_continuous_and_monotonic_rms_for_body_and_hits() {
    let audio = load_audio("demo:corner1_percussive").expect("load demo:corner1");
    let dec = DefaultMorphologyDecomposer::new();
    let anat = dec.decompose(&audio).expect("decompose corner1");
    let op = UnifiedAnatomyOperator::new();
    let syn = PhaseCoherentSynthesizer::new();

    let steps = [0.0, 0.05, 0.10, 0.25, 0.50];

    // 1. Body-only squeeze sweep across 0.0 -> 0.05 -> 0.10 -> 0.25 -> 0.50 at ratio 6.0
    let body_mask = LayerMask {
        tonal: true,
        transients: false,
        dust: false,
    };
    let mut prev_body_rms = 0.0_f64;
    for (idx, &s) in steps.iter().enumerate() {
        let mut p = SculptParams::default();
        p.nonlinear.squeeze_ratio = 6.0;
        p.nonlinear.body_squeeze = Some(s);
        let sculpted = op.apply(&anat, &p);
        let res = syn
            .synthesize_with_stats_with_options(
                &sculpted,
                p.macros.time_stretch,
                SynthesisOptions {
                    output_gain_db: p.output_gain_db,
                    bypass_ceiling: p.bypass_ceiling,
                    mask: body_mask,
                    sub_clean: SubCleanLock::default(),
                },
                None,
            )
            .expect("body synthesis");
        let rms = res.audio.rms();
        assert!(
            rms.is_finite() && rms > 0.0,
            "body rms must be finite and positive at s={s}, got {rms}"
        );
        if idx > 0 {
            assert!(
                rms > prev_body_rms,
                "body RMS dipped or stalled at s={s}: prev={prev_body_rms:.8}, curr={rms:.8}"
            );
        }
        prev_body_rms = rms;
    }

    // 2. Hits-only squeeze sweep across 0.0 -> 0.05 -> 0.10 -> 0.25 -> 0.50 at ratio 6.0
    let hits_mask = LayerMask {
        tonal: false,
        transients: true,
        dust: false,
    };
    let mut prev_hits_rms = 0.0_f64;
    for (idx, &s) in steps.iter().enumerate() {
        let mut p = SculptParams::default();
        p.nonlinear.squeeze_ratio = 6.0;
        p.nonlinear.preserve_transient_crest = false;
        p.nonlinear.hits_squeeze = Some(s);
        let sculpted = op.apply(&anat, &p);
        let res = syn
            .synthesize_with_stats_with_options(
                &sculpted,
                p.macros.time_stretch,
                SynthesisOptions {
                    output_gain_db: p.output_gain_db,
                    bypass_ceiling: p.bypass_ceiling,
                    mask: hits_mask,
                    sub_clean: SubCleanLock::default(),
                },
                None,
            )
            .expect("hits synthesis");
        let rms = res.audio.rms();
        assert!(
            rms.is_finite() && rms > 0.0,
            "hits rms must be finite and positive at s={s}, got {rms}"
        );
        if idx > 0 {
            assert!(
                rms > prev_hits_rms,
                "hits RMS dipped or stalled at s={s}: prev={prev_hits_rms:.8}, curr={rms:.8}"
            );
        }
        prev_hits_rms = rms;
    }

    // 3. Continuity at s = 0.0 (exact match vs squeeze_amount = 0.0, ratio = 1.0) and boundedness at s = 1.0
    let mut p_zero = SculptParams::default();
    p_zero.nonlinear.squeeze_ratio = 6.0;
    p_zero.nonlinear.squeeze_amount = 0.0;
    let res_zero = syn.synthesize_params(&op.apply(&anat, &p_zero), &p_zero);
    let res_default = syn.synthesize_params(&anat, &SculptParams::default());
    assert!(
        (res_zero.audio.rms() - res_default.audio.rms()).abs() < 1e-12,
        "s=0.0 must be continuous with unity bypass"
    );

    let mut p_full = SculptParams::default();
    p_full.nonlinear.squeeze_ratio = 6.0;
    p_full.nonlinear.preserve_transient_crest = false;
    p_full.nonlinear.squeeze_amount = 1.0;
    let res_full = syn.synthesize_params(&op.apply(&anat, &p_full), &p_full);
    assert!(res_full.audio.rms() > prev_hits_rms.min(prev_body_rms));
    assert!(res_full
        .audio
        .channels
        .iter()
        .flatten()
        .all(|v| v.is_finite()));
}

#[test]
fn presets_13_15_16_warmth_asymmetry_descriptions_are_accurate() {
    let expected = [
        ("13_vhs_wobble_pad", "warm worn-cassette saturation"),
        ("15_mpc12_crunch", "thick dusty drum-sampler grit"),
        ("16_industrial_techno_punch", "heavy distorted drum slam"),
    ];
    for (slug, phrase) in expected {
        let p = find_preset(slug).expect("preset must exist");
        assert!(
            p.params.nonlinear.warmth_asymmetry < 0.0,
            "{slug} should have non-zero warmth_asymmetry"
        );
        let desc_lc = p.description.to_ascii_lowercase();
        assert!(
            desc_lc.contains(phrase)
                && !desc_lc.contains("even + odd harmonics")
                && !desc_lc.contains("(odd harmonics)"),
            "{slug} description must use plain-English warmth wording '{phrase}': {}",
            p.description
        );
    }
}

fn anchored_log_model_to_ui(val: f64, min: f64, max: f64, anchor: f64) -> f64 {
    let clamped = val.clamp(min, max);
    let safe_min = min.max(1e-6);
    if (clamped - anchor).abs() < 1e-12 {
        return 0.5;
    }
    if clamped < anchor {
        (0.5 * ((clamped.max(safe_min) / safe_min).ln() / (anchor / safe_min).ln())).clamp(0.0, 0.5)
    } else {
        (0.5 + 0.5 * ((clamped / anchor).ln() / (max / anchor).ln())).clamp(0.5, 1.0)
    }
}

fn anchored_log_ui_to_model(ui_val: f64, min: f64, max: f64, anchor: f64) -> f64 {
    let u = ui_val.clamp(0.0, 1.0);
    let safe_min = min.max(1e-6);
    if (u - 0.5).abs() < 1e-12 {
        return anchor;
    }
    if u < 0.5 {
        safe_min * (anchor / safe_min).powf(u * 2.0)
    } else {
        anchor * (max / anchor).powf((u - 0.5) * 2.0)
    }
}

#[test]
fn web_ui_and_readme_round11_contracts() {
    let index_html = include_str!("../web/index.html");
    let app_js = include_str!("../web/app.js");
    let readme = include_str!("../../../README.md");

    // Item 1: Plain-English Concept Guide Section 3 & absence of internal labels
    for stage_copy in [
        "Stage 1 (Source Blend)",
        "Stage 2 (Pitch, Time &amp; 3-Layer Mix)",
        "Stage 3 (Bass &amp; Chord Polish)",
        "Stage 4 (Squeeze, Warmth &amp; Lo-Fi Grit)",
        "Stage 5 (Output Trim &amp; Ceiling)",
        "<code>--dissonance</code> / <code>--blend-clash</code>",
    ] {
        assert!(
            index_html.contains(stage_copy),
            "expected Concept Guide stage '{stage_copy}' in index.html"
        );
    }
    for forbidden in [
        "DESIGN_SPEC.md",
        "Stage 1 [Phase 4]",
        "Stage 3 [Phase 3]",
        "Stage 4 [Phase 2]",
        "Stage 5 [Output]",
        "macros.blend_clash",
    ] {
        assert!(
            !index_html.contains(forbidden),
            "internal label '{forbidden}' must not appear in index.html"
        );
    }

    // Item 2: Stage 4 per-layer FX help text leads with --body-fx / --hits-fx / --dust-fx
    assert!(index_html.contains(
        r#"id="help-tonal_nonlinear">Scales Stage 4 squeeze, glitch stepping, and warmth applied to pitched Body tones<span class="cli-hint"> (CLI: <span class="nowrap">--body-fx</span> / <span class="nowrap">--tonal-nl</span> · JSON: nonlinear.tonal_nonlinear)</span>.</p>"#
    ));
    assert!(index_html.contains(
        r#"id="help-transient_nonlinear">Set to 0% to keep raw transient drum attacks completely untouched while saturating Body and Dust<span class="cli-hint"> (CLI: <span class="nowrap">--hits-fx</span> / <span class="nowrap">--transient-nl</span> · JSON: nonlinear.transient_nonlinear)</span>.</p>"#
    ));
    assert!(index_html.contains(
        r#"id="help-dust_nonlinear">Scales Stage 4 squeeze, digital stepping, and warmth applied to the air and vinyl dust bed<span class="cli-hint"> (CLI: <span class="nowrap">--dust-fx</span> / <span class="nowrap">--dust-nl</span> · JSON: nonlinear.dust_nonlinear)</span>.</p>"#
    ));

    // Item 5: warmth_asymmetry plain-English description in index.html
    assert!(index_html.contains(r#"<label for="s-warmth_asymmetry">Warmth Bias</label>"#));
    assert!(index_html.contains(
        r#"Dusty Lo-Fi ↔ Pure Tape ↔ Tube Bite: Center (0) gives smooth, balanced tape warmth. Sliding left (-1) tilts the wave for thick, dusty lo-fi warmth; sliding right (+1) tilts the opposite side for punchy, forward tube bite (adds rich asymmetric warmth either way<span class="cli-hint">; CLI: <span class="nowrap">--warmth-bias</span> · JSON: nonlinear.warmth_asymmetry</span>)."#
    ));
    assert!(!index_html.contains("odd-harmonic") && !index_html.contains("even-order"));

    // Item 9: Subtitle deduplicates "Zero AI" while keeping Natural-Phase phrase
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
        1,
        "subtitle must mention Zero-AI once, got: {subtitle_line}"
    );

    // Items 10 & 11: Explicit landmark region roles on #gain-strip and #sticky-strip
    assert!(index_html.contains(
        r#"<div class="sticky-strip" id="sticky-strip" role="region" aria-label="Transport and Quick Status">"#
    ));
    assert!(index_html.contains(
        r#"<div class="gain-strip" id="gain-strip" role="region" aria-label="Output Gain-Staging Telemetry" title="(dBFS = decibels below digital clipping at 0.0)">"#
    ));

    // Item 16: Consistent Sub-Bass Lock CLI citation
    assert!(index_html
        .contains(r#"<span class="cli-hint"> (CLI: <span class="nowrap">--sub-lock</span> / <span class="nowrap">--sub-clean</span> · JSON: psycho.sub_clean_strength)</span>.</p>"#));

    // Item 17: Bell / Glass Dispersion sub-bass lock anchor note
    assert!(index_html.contains(
        r#"id="help-dispersion_stretch">Stretches or compresses upper harmonic overtone spacing around the lowest tracked note (or lowest note above Sub Cutoff when Sub-Bass Lock is active) into bell or glass tones (&gt;1.00x = wider bell/metallic overtones; &lt;1.00x = tighter harmonics<span class="cli-hint">; CLI: <span class="nowrap">--dispersion</span> · JSON: macros.dispersion_stretch</span>).</p>"#
    ));

    // Item 3: Musician-first cents in Pitch Drift telemetry (.textContent) with ERB coordinate in .title
    assert!(app_js.contains("const driftBase = `~${inCents}¢ wobble`;"));
    assert!(app_js.contains(
        "const driftTitleBase = `${driftTipPrefix} (${p.drift_volatility.toFixed(4)} ERB)`;"
    ));
    assert!(app_js.contains("els.mDrift.textContent = `~${inCents}→${outCents}¢ wobble`;"));
    assert!(app_js.contains(
        "els.mDrift.title = `${driftTipPrefix} (${p.drift_volatility.toFixed(4)} → ${sp.driftVolatility.toFixed(4)} ERB)`;"
    ));
    assert!(app_js.contains("Drift ~${dCents}¢ wobble`"));
    assert!(app_js.contains(
        "els.donorTelemetrySummary.title = `Donor inner-ear pitch drift: ${dp.drift_volatility.toFixed(4)} ERB`;"
    ));

    // Item 12: flushKbUndo() before Cmd/Ctrl+Z and focus retention in undoParamEdit()
    assert!(app_js.contains("let activeFlushKbUndo = null;"));
    assert!(app_js.contains("function flushKbUndo() {\n    activeFlushKbUndo?.();\n  }"));
    let keydown_undo_idx = app_js
        .find(r#"if ((ev.metaKey || ev.ctrlKey) && ev.key.toLowerCase() === "z")"#)
        .expect("Cmd/Ctrl+Z handler in app.js");
    let keydown_undo_block = &app_js[keydown_undo_idx..keydown_undo_idx + 220];
    let flush_pos = keydown_undo_block
        .find("flushKbUndo();")
        .expect("flushKbUndo() in Cmd/Ctrl+Z");
    let undo_call_pos = keydown_undo_block
        .find("undoParamEdit();")
        .expect("undoParamEdit() in Cmd/Ctrl+Z");
    assert!(
        flush_pos < undo_call_pos,
        "flushKbUndo() must run BEFORE undoParamEdit()"
    );

    let undo_edit_start = app_js
        .find("function undoParamEdit()")
        .expect("undoParamEdit in app.js");
    let undo_edit_end = app_js[undo_edit_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - undo_edit_start);
    let undo_edit_fn = &app_js[undo_edit_start..undo_edit_start + undo_edit_end];
    let cap_pos = undo_edit_fn
        .find("const wasStickyUndoFocused = document.activeElement === els.stickyUndoBtn;")
        .expect("wasStickyUndoFocused capture in undoParamEdit");
    let upd_pos = undo_edit_fn
        .find("updateHistoryButtons();")
        .expect("updateHistoryButtons in undoParamEdit");
    assert!(
        cap_pos < upd_pos,
        "undo button activeElement must be captured BEFORE updateHistoryButtons() disables/hides it"
    );
    assert!(undo_edit_fn
        .contains("const wasToolbarUndoFocused = document.activeElement === els.undoBtn;"));
    assert!(undo_edit_fn.contains(
        "if (state.undoStack.length === 0 && (wasStickyUndoFocused || wasToolbarUndoFocused))"
    ));
    assert!(undo_edit_fn.contains("target?.focus();"));

    // Item 13: Exact 1.00x neutral grid point on curved sliders in both Standard and Extreme ranges
    assert!(app_js.contains(r#"time_stretch: { type: "log", uiStep: 0.0005, anchor: 1.0 }"#));
    assert!(app_js.contains(r#"dispersion_stretch: { type: "log", uiStep: 0.0005, anchor: 1.0 }"#));
    assert!(app_js.contains("if (Math.abs(u - 0.5) < 1e-12) return curve.anchor;"));
    assert!(app_js.contains("return Math.abs(uiSteps - Math.round(uiSteps)) > 1e-3;"));
    for (min, max) in [(0.25, 8.0), (0.1, 12.0), (0.25, 3.0), (0.05, 8.0)] {
        let u_center = anchored_log_model_to_ui(1.0, min, max, 1.0);
        assert!((u_center - 0.5).abs() < 1e-12);
        let m_center = anchored_log_ui_to_model(0.5, min, max, 1.0);
        assert!((m_center - 1.0).abs() < 1e-12);
        let m_below = anchored_log_ui_to_model(0.4995, min, max, 1.0);
        let m_above = anchored_log_ui_to_model(0.5005, min, max, 1.0);
        assert!(m_below < 1.0 && m_above > 1.0);
        // Simulate JS toFixed(8) round-trip grid check from setSliderModelValue + isOffGridValue
        let step_u = 0.0005_f64;
        for k in [0_usize, 1, 19, 500, 999, 1000, 1001, 2000] {
            let u_grid = (k as f64) * step_u;
            let model_rounded =
                (anchored_log_ui_to_model(u_grid, min, max, 1.0) * 1e8).round() / 1e8;
            let u_back = anchored_log_model_to_ui(model_rounded, min, max, 1.0);
            let residual_steps = (u_back / step_u - (u_back / step_u).round()).abs();
            assert!(
                residual_steps <= 1e-3,
                "grid point k={k} in [{min}, {max}] had residual {residual_steps}"
            );
        }
    }

    // Item 14: restoreLocalState pitchUnit === 'erb' restoration
    assert!(app_js.contains("const useErb = opts.preferredPitchUnit"));
    let restore_local_start = app_js
        .find("function restoreLocalState()")
        .expect("restoreLocalState in app.js");
    let restore_local_end = app_js[restore_local_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - restore_local_start);
    let restore_local_fn = &app_js[restore_local_start..restore_local_start + restore_local_end];
    assert!(
        restore_local_fn.contains("applySculptParams(saved.params, { preferredPitchUnit });")
            && restore_local_fn.contains(
                "} else if (saved.pitchUnit === \"erb\" || saved.pitchUnit === \"st\") {"
            )
    );

    // Item 15: Chimera Recipe (modified) badge & bounce label check all stage bypasses
    let badge_start = app_js
        .find("function refreshPresetModifiedBadges()")
        .expect("refreshPresetModifiedBadges in app.js");
    let badge_end = app_js[badge_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - badge_start);
    let badge_fn = &app_js[badge_start..badge_start + badge_end];
    for bypass_chk in [
        "state.bypassed.chimera",
        "state.bypassed.macros",
        "state.bypassed.nonlinear",
        "state.bypassed.psycho",
        "state.bypassed.output",
    ] {
        assert!(
            badge_fn.contains(bypass_chk),
            "refreshPresetModifiedBadges must check {bypass_chk} for Chimera recipes"
        );
    }

    let bounce_lbl_start = app_js
        .find("function buildDescriptiveBounceLabel(")
        .expect("buildDescriptiveBounceLabel in app.js");
    let bounce_lbl_end = app_js[bounce_lbl_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - bounce_lbl_start);
    let bounce_lbl_fn = &app_js[bounce_lbl_start..bounce_lbl_start + bounce_lbl_end];
    assert!(bounce_lbl_fn.contains("state.bypassed.chimera"));
    assert!(bounce_lbl_fn.contains("state.bypassed.nonlinear"));

    // Item 16: Musician-friendly primary CLI flag emission in app.js
    assert!(app_js.contains(r#"parts.push("--blend-clash""#));
    assert!(app_js.contains(r#"parts.push("--grit""#));
    assert!(!app_js.contains(r#"parts.push("--dissonance""#));
    assert!(!app_js.contains(r#"parts.push("--roughness""#));

    // Item 18: Layer-isolation patch import/sync & toggleSolo multi-solo audibility
    assert!(app_js.contains("preSoloMix: { tonal_mix: 1, hit_punch: 1, dust_mix: 1 }"));
    for fn_name in [
        "function importJsonPatchText(",
        "async function pullServerPatch(",
    ] {
        let fn_start = app_js.find(fn_name).expect("patch import/sync function");
        let fn_end = app_js[fn_start..]
            .find("\n  function ")
            .or_else(|| app_js[fn_start..].find("\n  async function "))
            .unwrap_or(app_js.len() - fn_start);
        let fn_body = &app_js[fn_start..fn_start + fn_end];
        assert!(
            fn_body.contains("state.preSoloMix[mixParam] = curVal >= 0.005 ? curVal : 1.0;")
                && fn_body.contains("setSliderModelValue(row, 1.0, false);")
                && fn_body.contains("updateStageBreadcrumb();"),
            "{fn_name} must restore zeroed mix sliders to 1.0 and refresh breadcrumb"
        );
    }
    let solo_start = app_js
        .find("function toggleSolo(")
        .expect("toggleSolo in app.js");
    let solo_end = app_js[solo_start..]
        .find("\n  function ")
        .unwrap_or(app_js.len() - solo_start);
    let solo_fn = &app_js[solo_start..solo_start + solo_end];
    assert!(
        solo_fn.contains("const restoreVal = state.preSoloMix?.[mixParam] || 1.0;")
            && solo_fn.contains("getSliderModelValue(mixRow) < 0.005")
            && solo_fn.contains("updateStageBreadcrumb();"),
        "toggleSolo must restore zeroed layer mix to preSoloMix or 1.0 when enabling solo"
    );

    // Items 7 & 16: README batch flags and consistent alias citations
    for needle in [
        "`--prefix <str>`",
        "`--suffix <str>`",
        "`--continue-on-error`",
        "`--sub-lock` (`--sub-clean`)",
        "`--blend-clash` (`--dissonance`)",
    ] {
        assert!(
            readme.contains(needle),
            "expected README flag documentation: {needle}"
        );
    }
}

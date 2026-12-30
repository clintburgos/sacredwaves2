//! Black-box Round 34 acceptance and regression tests covering preset JSON round-trip compatibility, unknown preset and recipe warnings, plain-English UI glosses and layout CSS, CLI chimera help and original WAV Content-Disposition headers, user preset delete undo and export status, concept guide phase mapping and full JSON hints, smart STALE canvas badges, compact shortcuts modals, and sticky badge sizing.

#![warn(missing_docs)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use sacredwaves_core::presets::{
    builtin_chimera_recipes, builtin_presets, find_chimera_recipe, find_preset,
    merge_sculpt_patch_json_with_warnings, validate_http_patch_root_keys,
};
use sacredwaves_core::{SculptError, SculptParams};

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
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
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

fn build_preset_cli_envelope_json(slug: &str) -> String {
    let spec = find_preset(slug).expect("preset must exist");
    let params_json = serialize_sculpt_params_json(&spec.params);
    format!(
        "{{\"schema_version\":1,\"kind\":\"preset\",\"slug\":{},\"name\":{},\"aliases\":[],\"description\":{},\"extreme_physics\":{},\"non_default_params\":{{}},\"cli_flags\":[],\"equivalent_command\":\"sacredwaves sculpt <input.wav> -o <out.wav>\",\"params\":{params_json}}}",
        json_escape_str(spec.slug),
        json_escape_str(spec.name),
        json_escape_str(spec.description),
        spec.params.extreme_physics,
    )
}

#[test]
fn round34_presets_bug1_and_bug2_rust_contracts() {
    // Item 1 (P10 Bug #1): wrapped presets <slug> --json envelopes with root extreme_physics round-trip cleanly
    for slug in [
        "01_unedited_rebuild",
        "08_extreme_glass_fracture",
        "09_dusty_lofi_cassette",
    ] {
        let spec = find_preset(slug).expect("builtin preset");
        let envelope = build_preset_cli_envelope_json(slug);
        let (merged, chimera_opt, warnings) =
            merge_sculpt_patch_json_with_warnings(&SculptParams::default(), None, &envelope)
                .unwrap_or_else(|e| panic!("wrapped {slug} envelope must merge cleanly: {e}"));
        assert!(
            warnings.is_empty(),
            "wrapped {slug} envelope must emit zero warnings, got {warnings:?}"
        );
        assert!(chimera_opt.is_none());
        assert_eq!(merged.extreme_physics, spec.params.extreme_physics);
        assert!(
            (merged.macros.time_stretch - spec.params.macros.time_stretch).abs() < 1e-12,
            "{slug} time_stretch mismatch"
        );
        assert!(
            (merged.nonlinear.fracture_steps - spec.params.nonlinear.fracture_steps).abs() < 1e-12,
            "{slug} fracture_steps mismatch"
        );
    }

    // Wrapped patch: params.extreme_physics governs sculpting bounds even if root metadata extreme_physics is false
    let governed = r#"{
        "schema_version": 1,
        "extreme_physics": false,
        "params": {
            "extreme_physics": true,
            "macros": { "time_stretch": 10.5 }
        }
    }"#;
    let (gov_params, _, gov_warn) =
        merge_sculpt_patch_json_with_warnings(&SculptParams::default(), None, governed)
            .expect("params.extreme_physics=true must govern wrapped patch");
    assert!(gov_warn.is_empty());
    assert!(gov_params.extreme_physics);
    assert!((gov_params.macros.time_stretch - 10.5).abs() < 1e-12);

    // Bare patch without "params": root "extreme_physics": true still applies to out.extreme_physics
    let bare = r#"{"extreme_physics": true, "macros": {"time_stretch": 10.0}}"#;
    let (bare_params, _, bare_warn) =
        merge_sculpt_patch_json_with_warnings(&SculptParams::default(), None, bare)
            .expect("bare extreme_physics patch must apply");
    assert!(bare_warn.is_empty());
    assert!(bare_params.extreme_physics);
    assert!((bare_params.macros.time_stretch - 10.0).abs() < 1e-12);

    // HTTP root validation: bool extreme_physics accepted, non-bool rejected with InvalidParameter
    validate_http_patch_root_keys(
        r#"{"extreme_physics": true, "macros": {"time_stretch": 10.0}}"#,
        &[],
    )
    .expect("bool root extreme_physics must be accepted by validate_http_patch_root_keys");
    for bad in [
        r#"{"extreme_physics": "yes"}"#,
        r#"{"extreme_physics": 1}"#,
        r#"{"extreme_physics": {}}"#,
    ] {
        let err = validate_http_patch_root_keys(bad, &[])
            .expect_err("non-bool root extreme_physics must be rejected");
        assert!(
            matches!(err, SculptError::InvalidParameter(_)),
            "expected InvalidParameter for {bad}, got {err:?}"
        );
    }

    // Item 2 (P10 Bug #2): table-driven warning and precedence checks
    let default_base = SculptParams::default();
    let lofi_base = find_preset("09_dusty_lofi_cassette").unwrap().params;
    let hits_recipe = find_chimera_recipe("body_x_drum_hits").unwrap();

    struct Bug2Case<'a> {
        label: &'a str,
        base: &'a SculptParams,
        json: &'a str,
        expected_warnings: &'a [&'a str],
        expected_hit_punch: f64,
        expected_tone_tilt: f64,
        expects_chimera: bool,
    }

    let cases = [
        Bug2Case {
            label: "unknown preset bare",
            base: &default_base,
            json: r#"{"preset": "nonexistent_preset_r34", "macros": {"hit_punch": 1.6}}"#,
            expected_warnings: &[
                "Unknown preset 'nonexistent_preset_r34' in JSON patch; falling back to default base parameters",
            ],
            expected_hit_punch: 1.6,
            expected_tone_tilt: 0.0,
            expects_chimera: false,
        },
        Bug2Case {
            label: "unknown preset wrapped",
            base: &default_base,
            json: r#"{"preset": "bad_wrapped_p", "params": {"macros": {"hit_punch": 1.4}}}"#,
            expected_warnings: &[
                "Unknown preset 'bad_wrapped_p' in JSON patch; falling back to default base parameters",
            ],
            expected_hit_punch: 1.4,
            expected_tone_tilt: 0.0,
            expects_chimera: false,
        },
        Bug2Case {
            label: "unknown recipe",
            base: &default_base,
            json: r#"{"recipe": "nonexistent_recipe_r34", "params": {"macros": {"hit_punch": 1.3}}}"#,
            expected_warnings: &[
                "Unknown recipe 'nonexistent_recipe_r34' in JSON patch; falling back to default base parameters",
            ],
            expected_hit_punch: 1.3,
            expected_tone_tilt: 0.0,
            expects_chimera: false,
        },
        Bug2Case {
            label: "if/else-if precedence: unknown recipe + valid preset warns on recipe and falls back to default",
            base: &default_base,
            json: r#"{"recipe": "bad_recipe_first", "preset": "09_dusty_lofi_cassette"}"#,
            expected_warnings: &[
                "Unknown recipe 'bad_recipe_first' in JSON patch; falling back to default base parameters",
            ],
            expected_hit_punch: 1.0,
            expected_tone_tilt: 0.0,
            expects_chimera: false,
        },
        Bug2Case {
            label: "valid recipe + unknown preset applies recipe with zero warnings",
            base: &default_base,
            json: r#"{"recipe": "body_x_drum_hits", "preset": "ignored_unknown_preset"}"#,
            expected_warnings: &[],
            expected_hit_punch: hits_recipe.params.macros.hit_punch,
            expected_tone_tilt: hits_recipe.params.macros.tone_body_tilt,
            expects_chimera: true,
        },
        Bug2Case {
            label: "placeholders single and chimera do not warn",
            base: &default_base,
            json: r#"{"preset": "Single", "recipe": "CHIMERA", "macros": {"hit_punch": 1.2}}"#,
            expected_warnings: &[],
            expected_hit_punch: 1.2,
            expected_tone_tilt: 0.0,
            expects_chimera: false,
        },
        Bug2Case {
            label: "explicit non-default base preserves precedence without warning",
            base: &lofi_base,
            json: r#"{"preset": "unknown_ignored", "recipe": "unknown_ignored_too"}"#,
            expected_warnings: &[],
            expected_hit_punch: lofi_base.macros.hit_punch,
            expected_tone_tilt: lofi_base.macros.tone_body_tilt,
            expects_chimera: false,
        },
    ];

    for c in cases {
        let (out, chimera_out, warnings) =
            merge_sculpt_patch_json_with_warnings(c.base, None, c.json)
                .unwrap_or_else(|e| panic!("{}: unexpected error {e}", c.label));
        let warn_refs: Vec<&str> = warnings.iter().map(String::as_str).collect();
        assert_eq!(warn_refs, c.expected_warnings, "{}", c.label);
        assert!(
            (out.macros.hit_punch - c.expected_hit_punch).abs() < 1e-9,
            "{}: hit_punch mismatch",
            c.label
        );
        assert!(
            (out.macros.tone_body_tilt - c.expected_tone_tilt).abs() < 1e-9,
            "{}: tone_body_tilt mismatch",
            c.label
        );
        assert_eq!(chimera_out.is_some(), c.expects_chimera, "{}", c.label);
    }
}

#[test]
fn round34_static_html_css_and_cli_help_contracts() {
    let index_html = include_str!("../web/index.html");
    let style_css = include_str!("../web/style.css");
    let cli_main = include_str!("../../sacredwaves_cli/src/main.rs");

    // Item 3 (P02): Plain-English glosses, #gain-strip tooltip/hint, and Stage 1 .chamber-actions CSS
    assert!(
        index_html.contains(
            r#"<p class="s-help" id="help-roughness_boost">Adds rapid subtle volume shimmer/growl (25–65 Hz) onto upper tones and air dust above Sub Cutoff<span class="cli-hint"> (CLI: <span class="nowrap">--grit</span> / <span class="nowrap">--roughness</span> · JSON: psycho.roughness_boost)</span>.</p>"#
        ),
        "#help-roughness_boost must contain plain-English volume shimmer/growl copy + JSON path"
    );
    assert!(
        index_html.contains("adds bell-like shimmer and metallic chord tension"),
        "#help-clash_unified must contain 'metallic chord tension'"
    );
    assert!(
        index_html.contains(
            r#"<div class="gain-strip" id="gain-strip" role="region" aria-label="Output Gain-Staging Telemetry" title="(dBFS = decibels below digital clipping at 0.0)">"#
        ),
        "#gain-strip must carry dBFS tooltip"
    );
    assert!(
        index_html.contains(
            r#"<span class="gs-hint" title="dBFS = decibels below digital clipping at 0.0">(0 dBFS = clip)</span>"#
        ),
        "#gain-strip must include inline .gs-hint"
    );
    assert!(style_css.contains(".gs-hint {\n  color: var(--muted);\n  font-size: 10px;\n}"));

    let active_actions_start = style_css
        .find("#chimera-panel.is-active .chamber-actions {")
        .expect("#chimera-panel.is-active .chamber-actions rule");
    let active_actions_end = style_css[active_actions_start..]
        .find('}')
        .expect("closing brace for #chimera-panel.is-active .chamber-actions");
    let active_actions_rule =
        &style_css[active_actions_start..active_actions_start + active_actions_end];
    assert!(
        active_actions_rule.contains("flex-wrap: nowrap;")
            && active_actions_rule.contains("flex: 0 0 auto;")
            && active_actions_rule.contains("max-width: 100%;"),
        "#chimera-panel.is-active .chamber-actions must set flex-wrap: nowrap, flex: 0 0 auto, and max-width: 100%"
    );

    let general_actions_start = style_css
        .find(".chamber-actions {")
        .expect("general .chamber-actions rule");
    let general_actions_end = style_css[general_actions_start..]
        .find('}')
        .expect("closing brace for .chamber-actions");
    assert!(
        style_css[general_actions_start..general_actions_start + general_actions_end]
            .contains("flex-wrap: wrap;"),
        "general .chamber-actions (including .is-inactive) must keep flex-wrap: wrap;"
    );

    let media_1360 = style_css
        .find("@media (max-width: 1360px) and (min-width: 1181px)")
        .expect("@media (max-width: 1360px) and (min-width: 1181px)");
    let media_1360_end = style_css[media_1360 + 1..]
        .find("@media ")
        .map(|off| media_1360 + 1 + off)
        .unwrap_or(style_css.len());
    let media_1360_block = &style_css[media_1360..media_1360_end];
    for needle in [
        "#chimera-panel.is-active .chamber-actions {\n    gap: 4px;\n  }",
        "#chimera-panel.is-active .chamber-actions .btn-compact {\n    flex: 0 0 auto;\n    padding: 3px 6px;\n    font-size: 10.5px;\n  }",
        "#chimera-panel.is-active .chamber-actions .phase-pill {\n    max-width: 145px;\n    white-space: normal;\n    line-height: 1.15;\n    text-align: center;\n    padding: 2px 6px;\n    font-size: 10px;\n  }",
    ] {
        assert!(
            media_1360_block.contains(needle),
            "@media (max-width: 1360px) must tighten active Chimera actions: missing {needle}"
        );
    }

    let media_540 = style_css
        .find("@media (max-width: 540px)")
        .expect("@media (max-width: 540px)");
    assert!(
        style_css[media_540..].contains("#chimera-panel.is-active .chamber-actions {\n    flex-wrap: wrap;\n    flex: 1 1 auto;\n  }"),
        "@media (max-width: 540px) must re-enable flex-wrap on active Chimera actions"
    );

    // Item 4 (P04): chimera --help length authority sentence
    assert!(
        cli_main.contains("Host also determines the output length (via --align), sample rate, and channel count (mono/stereo); Donor is automatically resampled and mono/stereo-matched before grafting."),
        "sacredwaves_cli/src/main.rs must document host length authority in chimera --help"
    );

    // Item 6 (P17 + P23 + P25): #panel-concepts-tab Stage<->Phase bridge + all 39 .cli-hint JSON paths
    let concepts_start = index_html
        .find(r#"id="panel-concepts-tab""#)
        .expect("#panel-concepts-tab");
    let concepts_end = index_html[concepts_start..]
        .find("</dialog>")
        .expect("</dialog> after #panel-concepts-tab");
    let concepts_panel = &index_html[concepts_start..concepts_start + concepts_end];
    assert!(
        concepts_panel.contains(
            "Stage 1 = Phase 4 (Chimera) · Stage 2 = Phase 1 (Macros) · Stage 3 = Phase 3 (Psychoacoustics) · Stage 4 = Phase 2 (Nonlinear)"
        ),
        "#panel-concepts-tab must contain Stage<->Phase bridge note"
    );

    let expected_json_hints = [
        ("help-body_from_donor", "JSON: chimera.body_from_donor"),
        ("help-drift_from_donor", "JSON: chimera.drift_from_donor"),
        (
            "help-transients_from_donor",
            "JSON: chimera.transients_from_donor",
        ),
        ("help-dust_from_donor", "JSON: chimera.dust_from_donor"),
        (
            "help-pitch_shift_erb",
            "JSON: macros.pitch_shift_semitones / macros.pitch_shift_erb",
        ),
        ("help-dispersion_stretch", "JSON: macros.dispersion_stretch"),
        ("help-time_stretch", "JSON: macros.time_stretch"),
        ("help-tone_body_tilt", "JSON: macros.tone_body_tilt"),
        ("help-micro_drift_scale", "JSON: macros.micro_drift_scale"),
        ("help-hit_punch", "JSON: macros.hit_punch"),
        ("help-tonal_mix", "JSON: macros.tonal_mix"),
        ("help-dust_mix", "JSON: macros.dust_mix"),
        ("help-sub_lock_unified", "JSON: psycho.sub_clean_strength"),
        (
            "help-sub_clean_cutoff_hz",
            "JSON: psycho.sub_clean_cutoff_hz",
        ),
        ("help-sub-mono-fold", "JSON: psycho.sub_mono_fold"),
        ("help-clash_unified", "JSON: psycho.dissonance_gravity"),
        ("help-roughness_boost", "JSON: psycho.roughness_boost"),
        (
            "help-missing_fundamental",
            "JSON: psycho.missing_fundamental",
        ),
        ("help-squeeze_amount", "JSON: nonlinear.squeeze_amount"),
        ("help-squeeze_ratio", "JSON: nonlinear.squeeze_ratio"),
        ("help-warmth_drive", "JSON: nonlinear.warmth_drive"),
        ("help-warmth_asymmetry", "JSON: nonlinear.warmth_asymmetry"),
        ("help-fracture_steps", "JSON: nonlinear.fracture_steps"),
        (
            "help-transient_duck_tonal",
            "JSON: nonlinear.transient_duck_tonal",
        ),
        ("help-duck_dust", "JSON: nonlinear.duck_dust"),
        ("help-duck_release_ms", "JSON: nonlinear.duck_release_ms"),
        (
            "help-tonal_excite_dust",
            "JSON: nonlinear.tonal_excite_dust",
        ),
        ("help-tonal_nonlinear", "JSON: nonlinear.tonal_nonlinear"),
        (
            "help-transient_nonlinear",
            "JSON: nonlinear.transient_nonlinear",
        ),
        ("help-dust_nonlinear", "JSON: nonlinear.dust_nonlinear"),
        (
            "help-preserve-transient-crest",
            "JSON: nonlinear.preserve_transient_crest",
        ),
        ("help-body_squeeze", "JSON: nonlinear.body_squeeze"),
        ("help-body_warmth", "JSON: nonlinear.body_warmth"),
        ("help-hits_squeeze", "JSON: nonlinear.hits_squeeze"),
        ("help-hits_warmth", "JSON: nonlinear.hits_warmth"),
        ("help-dust_squeeze", "JSON: nonlinear.dust_squeeze"),
        ("help-dust_warmth", "JSON: nonlinear.dust_warmth"),
        ("help-output_gain_db", "JSON: output_gain_db"),
        ("help-bypass-ceiling", "JSON: bypass_ceiling"),
    ];
    assert_eq!(expected_json_hints.len(), 39);

    let mut hint_total = 0usize;
    for (id, json_needle) in expected_json_hints {
        let marker = format!("id=\"{id}\"");
        let pos = index_html
            .find(&marker)
            .unwrap_or_else(|| panic!("missing #{id} in index.html"));
        let end = index_html[pos..]
            .find("</p>")
            .unwrap_or_else(|| panic!("missing closing </p> for #{id}"));
        let block = &index_html[pos..pos + end];
        let hint_pos = block
            .find(r#"<span class="cli-hint">"#)
            .unwrap_or_else(|| panic!("#{id} missing <span class=\"cli-hint\">"));
        let hint_slice = &block[hint_pos..];
        assert!(
            hint_slice.contains(json_needle),
            "#{id} .cli-hint missing '{json_needle}': {hint_slice}"
        );
        // Every --flag token in .cli-hint must be preceded by <span class="nowrap">
        let mut fscan = 0usize;
        while let Some(rel) = hint_slice[fscan..].find("--") {
            let abs = fscan + rel;
            assert!(
                hint_slice[..abs].ends_with(r#"<span class="nowrap">"#),
                "#{id} --flag must be wrapped in <span class=\"nowrap\">: {hint_slice}"
            );
            fscan = abs + 2;
        }
        hint_total += 1;
    }
    assert_eq!(hint_total, 39);

    // Item 7 (P26): scroll-margin-top on stage panels
    assert!(
        style_css.contains("#chimera-panel,\n.chamber-panel {\n  scroll-margin-top: 76px;\n}"),
        "style.css must set scroll-margin-top: 76px on #chimera-panel, .chamber-panel"
    );

    // Item 8 (P27): .shortcuts-modal vertical guard
    let modal_start = style_css
        .find(".shortcuts-modal {")
        .expect(".shortcuts-modal rule in style.css");
    let modal_end = style_css[modal_start..]
        .find('}')
        .expect("closing brace for .shortcuts-modal");
    let modal_rule = &style_css[modal_start..modal_start + modal_end];
    assert!(
        modal_rule.contains("max-height: calc(100vh - 36px);")
            && modal_rule.contains("overflow-y: auto;"),
        ".shortcuts-modal must enforce max-height: calc(100vh - 36px) and overflow-y: auto"
    );

    // Item 9 (P28): .sticky-meta-badge width
    let badge_start = style_css
        .find(".sticky-meta-badge {")
        .expect(".sticky-meta-badge rule in style.css");
    let badge_end = style_css[badge_start..]
        .find('}')
        .expect("closing brace for .sticky-meta-badge");
    assert!(
        style_css[badge_start..badge_start + badge_end].contains("max-width: min(420px, 38vw);"),
        ".sticky-meta-badge must set max-width: min(420px, 38vw);"
    );
}

#[test]
fn round34_cli_live_roundtrip_and_warnings() {
    let Some(bin) = find_cli_binary() else {
        return;
    };

    // Item 4 (P04): chimera --help output
    let help_out = Command::new(&bin)
        .args(["chimera", "--help"])
        .output()
        .expect("run chimera --help");
    assert_eq!(help_out.status.code(), Some(0));
    let help_stdout = String::from_utf8_lossy(&help_out.stdout);
    assert!(
        help_stdout.contains(
            "Host also determines the output length (via --align), sample rate, and channel count"
        ),
        "live chimera --help missing length authority note:\n{help_stdout}"
    );

    let tmp = TempDirGuard::new("sacredwaves_r34_cli");

    // Item 1 (P10 Bug #1): sacredwaves presets <slug> --json | sacredwaves sculpt --params-json -
    for slug in ["01_unedited_rebuild", "08_extreme_glass_fracture"] {
        let preset_out = Command::new(&bin)
            .args(["presets", slug, "--json"])
            .output()
            .expect("run presets --json");
        assert_eq!(
            preset_out.status.code(),
            Some(0),
            "presets {slug} --json failed: {}",
            String::from_utf8_lossy(&preset_out.stderr)
        );
        let out_wav = tmp.0.join(format!("{slug}.wav"));
        let mut child = Command::new(&bin)
            .args([
                "sculpt",
                "demo:corner1_percussive",
                "--max-seconds",
                "0.1",
                "-o",
                out_wav.to_str().unwrap(),
                "--params-json",
                "-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn sculpt --params-json -");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&preset_out.stdout)
            .expect("pipe preset json to sculpt");
        let sculpt_out = child.wait_with_output().expect("wait sculpt");
        assert_eq!(
            sculpt_out.status.code(),
            Some(0),
            "sculpt round-trip failed for {slug}:\nstderr: {}",
            String::from_utf8_lossy(&sculpt_out.stderr)
        );
        assert!(out_wav.is_file(), "expected sculpted WAV for {slug}");
    }

    // Item 2 (P10 Bug #2): CLI stderr + --json warnings on unknown preset and unknown recipe
    for (patch_name, json_body, expected_warn) in [
        (
            "bad_preset.json",
            r#"{"preset":"no_such_preset_r34","params":{"macros":{"hit_punch":1.2}}}"#,
            "Unknown preset 'no_such_preset_r34' in JSON patch; falling back to default base parameters",
        ),
        (
            "bad_recipe.json",
            r#"{"recipe":"no_such_recipe_r34","params":{"macros":{"hit_punch":1.2}}}"#,
            "Unknown recipe 'no_such_recipe_r34' in JSON patch; falling back to default base parameters",
        ),
    ] {
        let patch_path = tmp.0.join(patch_name);
        std::fs::write(&patch_path, json_body).unwrap();
        let out_wav = tmp.0.join(format!("{patch_name}.wav"));
        let out = Command::new(&bin)
            .args([
                "sculpt",
                "demo:corner1_percussive",
                "--max-seconds",
                "0.1",
                "-o",
                out_wav.to_str().unwrap(),
                "--params-json",
                patch_path.to_str().unwrap(),
                "--json",
            ])
            .output()
            .expect("run sculpt with unknown preset/recipe");
        assert_eq!(out.status.code(), Some(0));
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stderr.contains(expected_warn),
            "CLI stderr missing '{expected_warn}':\n{stderr}"
        );
        assert!(
            stdout.contains(expected_warn),
            "CLI --json stdout missing '{expected_warn}' in warnings:\n{stdout}"
        );
    }
}

#[test]
fn round34_web_ui_node_stdin_behavioral_contracts() {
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

    let glass_envelope = build_preset_cli_envelope_json("08_extreme_glass_fracture");
    let unedited_envelope = build_preset_cli_envelope_json("01_unedited_rebuild");

    let all_presets_json: String = {
        let mut items = Vec::new();
        for p in builtin_presets() {
            items.push(format!(
                "{{\"slug\":{},\"name\":{},\"description\":{},\"params\":{}}}",
                json_escape_str(p.slug),
                json_escape_str(p.name),
                json_escape_str(p.description),
                serialize_sculpt_params_json(&p.params),
            ));
        }
        format!("[{}]", items.join(","))
    };
    let all_recipes_json: String = {
        let mut items = Vec::new();
        for r in builtin_chimera_recipes() {
            items.push(format!(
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
            ));
        }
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
const GLASS_ENVELOPE = __GLASS_ENVELOPE__;
const UNEDITED_ENVELOPE = __UNEDITED_ENVELOPE__;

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
    URL: { createObjectURL: () => 'blob:mock-url', revokeObjectURL() {} },
    Blob: class FakeBlob { constructor(parts, opts) { this.parts = parts; this.opts = opts; } },
    navigator: { clipboard: { writeText: async () => {} } },
    setTimeout,
    clearTimeout,
    setInterval,
    clearInterval,
    fetch: async (url) => {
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
    state, els, collectRawState,
    importJsonPatchText, commitUserPresetSave,
    undoParamEdit, pushUndoSnapshot, updateHistoryButtons,
    setMode, updateActionButtonsState, markGainStripStale, drawHistogram,
    sliderRows,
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
  // === Item 1 (P10 Bug #1): Web UI importJsonPatchText round-trips presets <slug> --json envelopes ===
  {
    const { sw } = await bootApp();
    assert.strictEqual(sw.importJsonPatchText(JSON.stringify(UNEDITED_ENVELOPE)), true);
    assert.strictEqual(sw.collectRawState().params.extreme_physics, false);
    assert(!sw.els.cliToolsStatus.textContent.includes('Unknown JSON key'));

    assert.strictEqual(sw.importJsonPatchText(JSON.stringify(GLASS_ENVELOPE)), true);
    assert.strictEqual(sw.collectRawState().params.extreme_physics, true);
    assert.strictEqual(sw.els.extremeCheck.checked, true);

    // Bare extreme_physics patch still works
    assert.strictEqual(
      sw.importJsonPatchText(JSON.stringify({ extreme_physics: true, macros: { time_stretch: 10.5 } })),
      true
    );
    assert.strictEqual(sw.collectRawState().params.extreme_physics, true);
    assert.ok(Math.abs(sw.collectRawState().params.macros.time_stretch - 10.5) < 1e-9);
  }

  // === Item 2 (P10 Bug #2): Web UI importJsonPatchText warns on unknown preset/recipe & preserves precedence ===
  {
    const { sw } = await bootApp();

    const warnP = "Unknown preset 'unknown_p_r34' in JSON patch; falling back to default base parameters";
    assert.strictEqual(
      sw.importJsonPatchText(JSON.stringify({ preset: 'unknown_p_r34', params: { macros: { hit_punch: 1.5 } } })),
      true
    );
    assert.ok(sw.els.statusText.textContent.includes(warnP), sw.els.statusText.textContent);
    assert.ok(sw.els.cliToolsStatus.textContent.includes(warnP), sw.els.cliToolsStatus.textContent);
    assert.ok(Math.abs(sw.collectRawState().params.macros.hit_punch - 1.5) < 1e-9);

    const warnR = "Unknown recipe 'unknown_r_r34' in JSON patch; falling back to default base parameters";
    assert.strictEqual(
      sw.importJsonPatchText(JSON.stringify({ recipe: 'unknown_r_r34' })),
      true
    );
    assert.ok(sw.els.statusText.textContent.includes(warnR), sw.els.statusText.textContent);
    assert.ok(sw.els.cliToolsStatus.textContent.includes(warnR), sw.els.cliToolsStatus.textContent);

    // Precedence: unknown recipe + valid preset warns on recipe and falls back to default (if / else if)
    assert.strictEqual(
      sw.importJsonPatchText(JSON.stringify({ recipe: 'unknown_r_r34', preset: '09_dusty_lofi_cassette' })),
      true
    );
    assert.ok(sw.els.cliToolsStatus.textContent.includes(warnR), sw.els.cliToolsStatus.textContent);
    assert.ok(Math.abs(sw.collectRawState().params.macros.tone_body_tilt) < 1e-9);

    // Placeholders "single" and "chimera" must NOT warn
    assert.strictEqual(
      sw.importJsonPatchText(JSON.stringify({ preset: 'Single', recipe: 'chimera', macros: { hit_punch: 1.1 } })),
      true
    );
    assert(!sw.els.cliToolsStatus.textContent.includes('Unknown '), sw.els.cliToolsStatus.textContent);
  }

  // === Item 5 (P10 T3): User Preset export status + delete undo via button & Ctrl/Cmd+Z ===
  {
    const { sw, fakeDocument, downloads } = await bootApp();
    sw.commitUserPresetSave('My R34 Patch');
    assert.strictEqual(sw.state.userPresets.length, 1);

    const getBtns = () => {
      const wrap = sw.els.userPresetButtons.children.find((c) => c.classList.contains('user-preset-wrap'));
      assert(wrap, 'expected .user-preset-wrap');
      return {
        loadBtn: wrap.children[0],
        expBtn: wrap.children[1],
        delBtn: wrap.children[2],
      };
    };

    // Export button (⇩) updates #export-status to "Exported " + fname
    await getBtns().expBtn.click();
    assert.strictEqual(sw.els.exportStatus.textContent, 'Exported My_R34_Patch.json');
    assert.strictEqual(downloads.length, 1);
    assert.strictEqual(downloads[0].download, 'My_R34_Patch.json');

    // Delete button (×) stores lastDeletedUserPreset, enables undo & sticky undo, and sets status
    await getBtns().delBtn.click();
    assert.strictEqual(sw.state.userPresets.length, 0);
    assert(sw.state.lastDeletedUserPreset, 'lastDeletedUserPreset must be stored');
    assert.strictEqual(sw.els.undoBtn.disabled, false);
    assert.strictEqual(sw.els.stickyUndoBtn.disabled, false);
    assert.strictEqual(sw.els.stickyUndoBtn.hidden, false);
    assert.strictEqual(
      sw.els.statusText.textContent,
      "Deleted preset 'My R34 Patch' — click Undo or Ctrl/Cmd+Z to restore"
    );

    // Restore via #undo-btn
    await sw.els.undoBtn.click();
    assert.strictEqual(sw.state.userPresets.length, 1);
    assert.strictEqual(sw.state.userPresets[0].name, 'My R34 Patch');
    assert.strictEqual(sw.state.lastDeletedUserPreset, null);
    assert.strictEqual(sw.els.statusText.textContent, "Restored user preset 'My R34 Patch'");

    // Delete again and restore via Ctrl+Z while #undo-btn is focused (checks focus-capture ordering)
    await getBtns().delBtn.click();
    assert.strictEqual(sw.state.userPresets.length, 0);
    sw.els.undoBtn.focus();
    assert.strictEqual(fakeDocument.activeElement, sw.els.undoBtn);
    fakeDocument.dispatchEvent({ type: 'keydown', ctrlKey: true, key: 'z' });
    assert.strictEqual(sw.state.userPresets.length, 1);
    assert.strictEqual(sw.state.lastDeletedUserPreset, null);
    assert.strictEqual(fakeDocument.activeElement, sw.els.saveUserPresetBtn);

    // Subsequent param edit clears lastDeletedUserPreset so Undo reverts param edit instead
    await getBtns().delBtn.click();
    assert(sw.state.lastDeletedUserPreset);
    sw.pushUndoSnapshot();
    assert.strictEqual(sw.state.lastDeletedUserPreset, null);
  }

  // === Item 7 (P26): Smart STALE badge positioning, ctx.font order, FakeCtx safety, Chimera Donor message ===
  {
    const { sw } = await bootApp();
    sw.state.host = {
      id: 'host',
      loaded: true,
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
    sw.state.sculptedHistogram = Array(48).fill(0.3);
    sw.setMode('single');
    sw.updateActionButtonsState();
    assert.strictEqual(sw.els.renderPreviewBtn.disabled, false);

    // 1. Single mode with measureText: ctx.font set before measureText, top-right placement
    sw.els.canvas._ctxLog.texts.length = 0;
    sw.els.canvas._ctxLog.rects.length = 0;
    sw.els.canvas._ctxLog.measureFontLog.length = 0;
    sw.markGainStripStale();
    const staleTxt = sw.els.canvas._ctxLog.texts.find((t) => t.text === 'STALE — click Render Preview');
    assert(staleTxt, 'expected STALE — click Render Preview in single mode');
    assert(staleTxt.x > 400, `STALE badge must sit in top-right corner, got x=${staleTxt.x}`);
    assert.strictEqual(
      sw.els.canvas._ctxLog.measureFontLog[sw.els.canvas._ctxLog.measureFontLog.length - 1],
      '10px ui-monospace, monospace',
      'ctx.font must be set before measureText'
    );
    assert(
      sw.els.canvas._ctxLog.rects.some((r) => r.fillStyle === 'rgba(15, 23, 42, 0.92)'),
      'STALE badge must draw dark backdrop pill'
    );

    // 2. FakeCtx without measureText and without roundRect
    const noMeasureLog = { rects: [], strokes: [], texts: [], measureFontLog: [] };
    sw.els.canvas._ctx2d = makeCanvasCtx(noMeasureLog, false);
    sw.markGainStripStale();
    assert(
      noMeasureLog.texts.some((t) => t.text === 'STALE — click Render Preview'),
      'STALE badge must render safely on FakeCtx without measureText/roundRect'
    );

    // 3. Chimera mode with missing Donor (renderPreviewBtn.disabled === true)
    sw.state.donor = null;
    sw.setMode('chimera');
    sw.updateActionButtonsState();
    assert.strictEqual(sw.els.renderPreviewBtn.disabled, true);
    noMeasureLog.texts.length = 0;
    sw.markGainStripStale();
    assert(
      noMeasureLog.texts.some((t) => t.text === 'STALE — load Donor (Slot B) to render'),
      `expected Donor-missing STALE text in Chimera mode, got: ${JSON.stringify(noMeasureLog.texts)}`
    );
  }
})();
"#;

    let harness = harness_template
        .replace("__PRESETS_FIXTURE__", &all_presets_json)
        .replace("__RECIPES_FIXTURE__", &all_recipes_json)
        .replace("__GLASS_ENVELOPE__", &glass_envelope)
        .replace("__UNEDITED_ENVELOPE__", &unedited_envelope);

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
        "Round 34 Node behavioral harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[cfg(feature = "workbench")]
mod workbench_round34_tests {
    use std::fs;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use sacredwaves_core::audio_io::encode_wav_bytes;
    use sacredwaves_core::workbench_server::serve_workbench_with_hook;
    use sacredwaves_core::{AudioBuffer, ExportBitDepth};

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

    fn parse_http_response(raw: &[u8]) -> (u16, String, Vec<(String, String)>, Vec<u8>) {
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("HTTP header terminator");
        let head = std::str::from_utf8(&raw[..split]).expect("UTF-8 headers");
        let mut lines = head.split("\r\n");
        let status_line = lines.next().expect("status line");
        let status_code = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .expect("status code");
        let mut headers = Vec::new();
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
            }
        }
        (
            status_code,
            status_line.to_string(),
            headers,
            raw[split + 4..].to_vec(),
        )
    }

    fn http_request(
        addr: SocketAddr,
        method: &str,
        path: &str,
        content_type: Option<&str>,
        body: &[u8],
    ) -> (u16, String, Vec<(String, String)>, Vec<u8>) {
        let mut stream = TcpStream::connect(addr).expect("connect workbench");
        stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Length: {}\r\n",
            body.len()
        );
        if let Some(ct) = content_type {
            req.push_str(&format!("Content-Type: {ct}\r\n"));
        }
        req.push_str("\r\n");
        stream.write_all(req.as_bytes()).unwrap();
        if !body.is_empty() {
            stream.write_all(body).unwrap();
        }
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).unwrap();
        parse_http_response(&buf)
    }

    fn start_test_server(exports_dir: PathBuf) -> (SocketAddr, std::thread::JoinHandle<()>) {
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let _ = serve_workbench_with_hook(0, &exports_dir, true, move |port| {
                let _ = tx.send(SocketAddr::from(([127, 0, 0, 1], port)));
            });
        });
        let addr = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("workbench bind addr");
        (addr, handle)
    }

    fn header_val<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        let target = name.to_ascii_lowercase();
        headers
            .iter()
            .find(|(k, _)| *k == target)
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn http_round34_get_head_original_content_disposition_and_patch_warnings() {
        let tmp = TempDirGuard::new("sacredwaves_r34_http");
        let (addr, _handle) = start_test_server(tmp.0.clone());

        // Item 4 (P04): GET & HEAD /api/original?demo=... return Content-Disposition: attachment
        for method in ["HEAD", "GET"] {
            let (code, _, headers, body) =
                http_request(addr, method, "/api/original?demo=corner1", None, &[]);
            assert_eq!(code, 200, "{method} /api/original?demo=corner1");
            assert_eq!(
                header_val(&headers, "content-disposition"),
                Some(r#"attachment; filename="corner1_percussive.wav""#)
            );
            assert_eq!(header_val(&headers, "cache-control"), Some("no-store"));
            if method == "HEAD" {
                assert!(body.is_empty(), "HEAD /api/original must return empty body");
            } else {
                assert!(
                    body.starts_with(b"RIFF"),
                    "GET /api/original must return WAV bytes"
                );
            }
        }

        // Upload slot with adversarial Windows + quote + semicolon filename, then check GET & HEAD ?slot=host
        let samples: Vec<f64> = (0..4410)
            .map(|i| 0.25 * (2.0 * std::f64::consts::PI * 220.0 * i as f64 / 44100.0).sin())
            .collect();
        let wav = AudioBuffer {
            channels: vec![samples],
            sample_rate: 44100,
        };
        let wav_bytes = encode_wav_bytes(&wav, ExportBitDepth::Pcm24).expect("encode test wav");

        for (encoded_name, expected_filename) in [
            ("C%3A%5Cdir%5Cmy%20%22bad%22%3Bclip.wav", "my_badclip.wav"),
            (
                "%2Ftmp%2Fnested%2Fsub%20%22quote%22%20test.wav",
                "sub_quote_test.wav",
            ),
        ] {
            let upload_path = format!("/api/upload?slot=host&name={encoded_name}");
            let (up_code, _, _, up_body) = http_request(
                addr,
                "POST",
                &upload_path,
                Some("application/octet-stream"),
                &wav_bytes,
            );
            assert_eq!(
                up_code,
                200,
                "upload {encoded_name} failed: {}",
                String::from_utf8_lossy(&up_body)
            );

            for method in ["HEAD", "GET"] {
                let (code, _, headers, body) =
                    http_request(addr, method, "/api/original?slot=host", None, &[]);
                assert_eq!(code, 200);
                let disp = header_val(&headers, "content-disposition")
                    .expect("Content-Disposition header");
                let expected_disp = format!("attachment; filename=\"{expected_filename}\"");
                assert_eq!(disp, expected_disp);
                let inner_name = disp
                    .strip_prefix("attachment; filename=\"")
                    .and_then(|s| s.strip_suffix('"'))
                    .expect("quoted filename");
                let stem = inner_name.strip_suffix(".wav").expect(".wav suffix");
                assert!(
                    !stem.is_empty()
                        && stem
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
                    "sanitized filename stem must contain only [A-Za-z0-9_-]: {inner_name}"
                );
                if method == "HEAD" {
                    assert!(body.is_empty());
                } else {
                    assert!(body.starts_with(b"RIFF"));
                }
            }
        }

        // Item 1 (P10 Bug #1): HTTP non-bool root "extreme_physics" still rejected; bool accepted
        let (bad_code, _, _, bad_body) = http_request(
            addr,
            "POST",
            "/api/patch",
            Some("application/json"),
            br#"{"extreme_physics":"nope"}"#,
        );
        assert_eq!(
            bad_code,
            400,
            "expected 400 for non-bool HTTP extreme_physics: {}",
            String::from_utf8_lossy(&bad_body)
        );

        let (ok_ep_code, _, _, ok_ep_body) = http_request(
            addr,
            "POST",
            "/api/patch",
            Some("application/json"),
            br#"{"extreme_physics":true,"macros":{"time_stretch":10.0}}"#,
        );
        assert_eq!(
            ok_ep_code,
            200,
            "expected 200 for bool HTTP extreme_physics: {}",
            String::from_utf8_lossy(&ok_ep_body)
        );

        // Item 1 (P10 Bug #1): HTTP /api/patch accepts wrapped presets <slug> --json envelope with top-level extreme_physics
        let glass_envelope = super::build_preset_cli_envelope_json("08_extreme_glass_fracture");
        let (ok_glass_code, _, _, ok_glass_body) = http_request(
            addr,
            "POST",
            "/api/patch",
            Some("application/json"),
            glass_envelope.as_bytes(),
        );
        assert_eq!(
            ok_glass_code,
            200,
            "expected 200 for wrapped 08_extreme_glass_fracture envelope on HTTP /api/patch: {}",
            String::from_utf8_lossy(&ok_glass_body)
        );

        // HTTP /api/patch still rejects unknown preset/recipe with 400 Bad Request
        let (unknown_code, _, _, unknown_body) = http_request(
            addr,
            "POST",
            "/api/patch",
            Some("application/json"),
            br#"{"preset":"nonexistent_http_r34"}"#,
        );
        assert_eq!(unknown_code, 400);
        assert!(
            String::from_utf8_lossy(&unknown_body)
                .contains("Unknown preset 'nonexistent_http_r34'"),
            "unexpected 400 body: {}",
            String::from_utf8_lossy(&unknown_body)
        );
    }
}

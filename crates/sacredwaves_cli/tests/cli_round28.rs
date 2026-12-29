//! Black-box CLI Round 28 acceptance and regression tests covering musician-first help wording, plain-English parameter range labels, canonical JSON mirror docs, and presets full-table headers under default and quiet modes.

#![warn(missing_docs)]

use std::path::PathBuf;
use std::process::Command;

fn sacredwaves_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_sacredwaves"))
}

fn run_cli(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(sacredwaves_bin())
        .args(args)
        .output()
        .expect("execute sacredwaves binary");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

#[test]
fn cli_round28_musician_first_help_wording_and_ranges_column() {
    let (c_sc, o_sc, e_sc) = run_cli(&["sculpt", "--help"]);
    assert_eq!(c_sc, 0, "sculpt --help stderr: {e_sc}");
    assert!(
        o_sc.contains("Tape vibrato & natural pitch-wobble depth multiplier (default: 1.0)"),
        "sculpt --help missing updated --micro-drift description:\n{o_sc}"
    );
    assert!(
        !o_sc.contains("pitch-flutter volatility"),
        "sculpt --help must not retain 'pitch-flutter volatility':\n{o_sc}"
    );
    assert!(
        o_sc.contains(
            "PARAMETER RANGES (CLI flag | What it does | JSON key | nominal -> --extreme):"
        ),
        "sculpt --help missing 'What it does' PARAMETER RANGES header:\n{o_sc}"
    );
    let ranges = o_sc
        .split("PARAMETER RANGES")
        .nth(1)
        .unwrap_or_else(|| panic!("sculpt --help missing PARAMETER RANGES:\n{o_sc}"));
    for (flag, plain_label, json_tag) in [
        (
            "--blend-clash, --dissonance",
            "Chord smooth <-> clash",
            "(JSON: psycho.dissonance_gravity ↔ macros.blend_clash)",
        ),
        (
            "--warmth-bias",
            "Tape/tube warmth character",
            "(JSON: nonlinear.warmth_asymmetry)",
        ),
        (
            "--missing-fund",
            "Small-speaker bass harmonics",
            "(JSON: psycho.missing_fundamental)",
        ),
        (
            "--micro-drift",
            "Vibrato & wobble depth",
            "(JSON: macros.micro_drift_scale)",
        ),
        (
            "--body-fx",
            "Body Stage 4 FX mix",
            "(JSON: nonlinear.tonal_nonlinear)",
        ),
        (
            "--hits-fx",
            "Hits Stage 4 FX mix",
            "(JSON: nonlinear.transient_nonlinear)",
        ),
        (
            "--dust-fx",
            "Dust Stage 4 FX mix",
            "(JSON: nonlinear.dust_nonlinear)",
        ),
    ] {
        let line = ranges
            .lines()
            .map(str::trim_start)
            .find(|l| l.starts_with(flag))
            .unwrap_or_else(|| panic!("sculpt --help PARAMETER RANGES missing {flag}:\n{ranges}"));
        let l_pos = line
            .find(plain_label)
            .unwrap_or_else(|| panic!("missing '{plain_label}' on line:\n{line}"));
        let j_pos = line
            .find(json_tag)
            .unwrap_or_else(|| panic!("missing '{json_tag}' on line:\n{line}"));
        assert!(
            l_pos < j_pos,
            "plain-English label '{plain_label}' must appear before '{json_tag}' on line:\n{line}"
        );
    }

    let (c_ch, o_ch, e_ch) = run_cli(&["chimera", "--help"]);
    assert_eq!(c_ch, 0, "chimera --help stderr: {e_ch}");
    assert!(
        o_ch.contains(
            "Graft Donor vibrato & natural pitch-wobble contour onto Host Body [0..1] (vs --micro-drift scale)"
        ),
        "chimera --help missing updated --drift description:\n{o_ch}"
    );
    assert!(
        o_ch.contains("Tape vibrato & natural pitch-wobble depth multiplier (default: 1.0)"),
        "chimera --help missing updated --micro-drift description:\n{o_ch}"
    );
    assert!(
        o_ch.contains(
            "PARAMETER RANGES (CLI flag | What it does | JSON key | nominal -> --extreme):"
        ),
        "chimera --help missing 'What it does' PARAMETER RANGES header:\n{o_ch}"
    );

    let (c_st, o_st, e_st) = run_cli(&["stems", "--help"]);
    assert_eq!(c_st, 0, "stems --help stderr: {e_st}");
    assert!(
        o_st.contains(
            "--micro-drift <ratio> (Tape vibrato & natural pitch-wobble depth multiplier (default: 1.0))"
        ),
        "stems --help missing explicit --micro-drift musician-first description:\n{o_st}"
    );
}

#[test]
fn cli_round28_help_presets_canonical_json_docs_and_full_table_modes() {
    let (c_hp, o_hp, e_hp) = run_cli(&["help", "presets"]);
    assert_eq!(c_hp, 0, "help presets stderr: {e_hp}");
    for needle in [
        "All canonical JSON outputs (GET /api/presets, GET /api/patch, POST /api/export sidecars,",
        "Web UI patch export, and CLI --write-patch / --json) emit only canonical",
        "psycho.sub_clean_strength and psycho.dissonance_gravity (omitting macros.sub_lock and",
        "macros.blend_clash), while incoming JSON patch mergers (--params-json, POST /api/patch,",
        "POST /api/preview) and Rust SculptParams fields still accept macros.sub_lock and",
        "macros.blend_clash as deprecated auto-synced v0.1 compatibility mirrors",
    ] {
        assert!(
            o_hp.contains(needle),
            "sacredwaves help presets missing '{needle}':\n{o_hp}"
        );
    }

    let (c_def, o_def, e_def) = run_cli(&["presets"]);
    assert_eq!(c_def, 0, "presets stderr: {e_def}");
    assert!(
        o_def.contains("BUILT-IN PRESETS:") && o_def.contains("BUILT-IN CHIMERA RECIPES:"),
        "sacredwaves presets default output missing summary sections:\n{o_def}"
    );

    let header_note = "Columns (see plain-English Key below, or run 'sacredwaves presets --cards' for 80-column cards or 'sacredwaves presets <name>' for a single-preset card):";

    // presets --full (!quiet vs -q)
    let (c_pf, o_pf, e_pf) = run_cli(&["presets", "--full"]);
    assert_eq!(c_pf, 0, "presets --full stderr: {e_pf}");
    let mut pf_lines = o_pf.lines();
    assert_eq!(
        pf_lines.next(),
        Some(header_note),
        "presets --full must print friendly header note right above SLUG row:\n{o_pf}"
    );
    assert!(
        pf_lines.next().is_some_and(|l| l.starts_with("SLUG ")),
        "presets --full must print SLUG header row immediately below note:\n{o_pf}"
    );
    assert!(
        o_pf.contains("DRIFT = --micro-drift (vibrato & pitch-wobble depth)"),
        "presets --full Key legend missing updated DRIFT note:\n{o_pf}"
    );

    let (c_pfq, o_pfq, e_pfq) = run_cli(&["presets", "--full", "-q"]);
    assert_eq!(c_pfq, 0, "presets --full -q stderr: {e_pfq}");
    assert!(
        !o_pfq.contains(header_note) && !o_pfq.contains("Key:"),
        "presets --full -q must suppress friendly note and Key legend:\n{o_pfq}"
    );
    assert!(
        o_pfq.lines().next().is_some_and(|l| l.starts_with("SLUG ")),
        "presets --full -q must start directly with SLUG header row:\n{o_pfq}"
    );

    // presets --recipes --full (!quiet vs -q)
    let (c_rf, o_rf, e_rf) = run_cli(&["presets", "--recipes", "--full"]);
    assert_eq!(c_rf, 0, "presets --recipes --full stderr: {e_rf}");
    let mut rf_lines = o_rf.lines();
    assert_eq!(
        rf_lines.next(),
        Some(header_note),
        "presets --recipes --full must print friendly header note right above RECIPE row:\n{o_rf}"
    );
    assert!(
        rf_lines.next().is_some_and(|l| l.starts_with("RECIPE ")),
        "presets --recipes --full must print RECIPE header row immediately below note:\n{o_rf}"
    );
    assert!(
        o_rf.contains("DRIFT = Stage 1 --drift (donor vibrato & pitch-wobble)")
            && o_rf.contains("MDRFT = --micro-drift (vibrato & pitch-wobble depth)"),
        "presets --recipes --full Key legend missing updated DRIFT / MDRFT notes:\n{o_rf}"
    );

    let (c_rfq, o_rfq, e_rfq) = run_cli(&["presets", "--recipes", "--full", "-q"]);
    assert_eq!(c_rfq, 0, "presets --recipes --full -q stderr: {e_rfq}");
    assert!(
        !o_rfq.contains(header_note) && !o_rfq.contains("Key:"),
        "presets --recipes --full -q must suppress friendly note and Key legend:\n{o_rfq}"
    );
    assert!(
        o_rfq
            .lines()
            .next()
            .is_some_and(|l| l.starts_with("RECIPE ")),
        "presets --recipes --full -q must start directly with RECIPE header row:\n{o_rfq}"
    );
}

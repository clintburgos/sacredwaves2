//! Black-box CLI Round 22 acceptance and regression tests covering boolean `--flag=value` rejection, value-taking `--flag=value` & `--` passthrough, preset-aware `--write-patch`, mirror/canonical conflict warnings, and deprecated mirror documentation.

#![warn(missing_docs)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use sacredwaves_core::audio_io::save_wav;
use sacredwaves_core::presets::parse_sculpt_patch_json;
use sacredwaves_core::{AudioBuffer, ExportBitDepth};

fn sacredwaves_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_sacredwaves"))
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
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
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

fn run_cli_in_dir(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(sacredwaves_bin())
        .current_dir(dir)
        .args(args)
        .output()
        .expect("execute sacredwaves binary in dir");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

fn run_cli_with_stdin(args: &[&str], stdin_data: &str) -> (i32, String, String) {
    let mut child = Command::new(sacredwaves_bin())
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn sacredwaves binary");
    child
        .stdin
        .as_mut()
        .expect("stdin pipe")
        .write_all(stdin_data.as_bytes())
        .expect("write stdin");
    let out = child.wait_with_output().expect("wait sacredwaves binary");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

fn write_test_wav(path: &Path, freq_hz: f64) {
    let sr = 44_100u32;
    let n = 6_615usize;
    let samples: Vec<f64> = (0..n)
        .map(|i| 0.30 * (std::f64::consts::TAU * freq_hz * i as f64 / sr as f64).sin())
        .collect();
    save_wav(path, &AudioBuffer::mono(sr, samples), ExportBitDepth::Pcm24).expect("write test WAV");
}

#[test]
fn cli_round22_rejects_boolean_flag_with_equals_value_and_preserves_value_flags_and_dash_dash() {
    let tmp = TempDirGuard::new("sacredwaves_cli_r22_bool_eq");
    let unused_out = tmp.0.join("unused.wav");
    let unused_str = unused_out.to_str().unwrap();

    // 1. Boolean flags with `=val` must exit 2 and explain that the flag takes no value.
    let cases: &[(&[&str], &str)] = &[
        (&["analyze", "--fast=true", "demo:corner1"], "--fast"),
        (&["presets", "--json=true"], "--json"),
        (&["--help=true"], "--help"),
        (&["--version=1"], "--version"),
        (
            &["sculpt", "demo:corner1", "--extreme=true", "-o", unused_str],
            "--extreme",
        ),
        (
            &[
                "sculpt",
                "demo:corner1",
                "--bypass-ceiling=false",
                "-o",
                unused_str,
            ],
            "--bypass-ceiling",
        ),
        (&["presets", "--recipes=foo"], "--recipes"),
        (&["presets", "--full=1"], "--full"),
        (&["torture-suite", "--synthetic=true"], "--synthetic"),
        (&["serve", "--open=1"], "--open"),
        (
            &[
                "sculpt",
                "demo:corner1",
                "--sub-mono=true",
                "-o",
                unused_str,
            ],
            "--sub-mono",
        ),
        (
            &[
                "sculpt",
                "demo:corner1",
                "--mutate-all=false",
                "-o",
                unused_str,
            ],
            "--mutate-all",
        ),
        (
            &[
                "sculpt",
                "demo:corner1",
                "--continue-on-error=1",
                "-o",
                unused_str,
            ],
            "--continue-on-error",
        ),
        (
            &[
                "sculpt",
                "demo:corner1",
                "--only-body=true",
                "-o",
                unused_str,
            ],
            "--only-body",
        ),
        (
            &[
                "sculpt",
                "demo:corner1",
                "--bypass-hits-fx=true",
                "-o",
                unused_str,
            ],
            "--bypass-hits-fx",
        ),
        (&["presets", "-q=true"], "-q"),
    ];

    for (args, expected_flag) in cases {
        let (code, _, stderr) = run_cli(args);
        assert_eq!(
            code, 2,
            "expected exit 2 for {args:?}, got {code}, stderr:\n{stderr}"
        );
        assert!(
            stderr.contains(&format!("flag '{expected_flag}' does not take a value")),
            "expected 'does not take a value' for '{expected_flag}' in {args:?}, got:\n{stderr}"
        );
    }

    // 2. --json mode emits structured JSON error on stderr with exit_code: 2
    let (code_j, stdout_j, stderr_j) =
        run_cli(&["analyze", "--fast=true", "demo:corner1", "--json"]);
    assert_eq!(code_j, 2);
    assert!(
        stdout_j.trim().is_empty(),
        "expected empty stdout: {stdout_j}"
    );
    assert!(
        stderr_j.contains(r#""exit_code":2"#) && stderr_j.contains("does not take a value"),
        "expected structured JSON error on stderr, got:\n{stderr_j}"
    );

    // 3. Value-taking --flag=val still succeeds cleanly
    let ir_path = tmp.0.join("host.swir");
    let (c_ir, _, e_ir) = run_cli(&[
        "analyze",
        "demo:corner1",
        "--max-seconds=0.15",
        &format!("--export-ir={}", ir_path.display()),
    ]);
    assert_eq!(c_ir, 0, "analyze --export-ir= failed: {e_ir}");
    assert!(ir_path.is_file());

    let stems_dir = tmp.0.join("stems_eq");
    let out_wav = tmp.0.join("sculpt_eq.wav");
    let (c_sc, _, e_sc) = run_cli(&[
        "sculpt",
        &format!("--load-ir={}", ir_path.display()),
        "--bit-depth=16",
        &format!("--export-stems={}", stems_dir.display()),
        &format!("-o={}", out_wav.display()),
    ]);
    assert_eq!(c_sc, 0, "sculpt with --flag=val failed: {e_sc}");
    assert!(out_wav.is_file());
    assert!(stems_dir.is_dir());

    // 4. `-- --fast=true` treats `--fast=true` as a literal positional filename after `--`
    let literal_file = tmp.0.join("--fast=true");
    write_test_wav(&literal_file, 220.0);
    let literal_out = tmp.0.join("from_literal.wav");
    let (c_dd, _, e_dd) = run_cli_in_dir(
        &tmp.0,
        &[
            "sculpt",
            "--max-seconds=0.15",
            "-o",
            literal_out.to_str().unwrap(),
            "--",
            "--fast=true",
        ],
    );
    assert_eq!(
        c_dd, 0,
        "sculpt -- --fast=true must treat '--fast=true' as positional filename: {e_dd}"
    );
    assert!(literal_out.is_file());
}

#[test]
fn cli_round22_preset_write_patch_and_mirror_conflict_warnings() {
    let tmp = TempDirGuard::new("sacredwaves_cli_r22_preset_patch");

    // 1. --write-patch with --preset 07_psycho_dissonance_sublock on sculpt and stems includes root "preset"
    let sculpt_patch = tmp.0.join("sculpt_p07.json");
    let sculpt_wav = tmp.0.join("sculpt_p07.wav");
    let (c_s, _, e_s) = run_cli(&[
        "sculpt",
        "demo:corner1",
        "--max-seconds",
        "0.15",
        "--preset",
        "07_psycho_dissonance_sublock",
        "--write-patch",
        sculpt_patch.to_str().unwrap(),
        "-o",
        sculpt_wav.to_str().unwrap(),
    ]);
    assert_eq!(c_s, 0, "sculpt --write-patch failed: {e_s}");
    let sculpt_patch_txt = fs::read_to_string(&sculpt_patch).unwrap();
    assert!(
        sculpt_patch_txt.contains(r#""preset": "07_psycho_dissonance_sublock""#),
        "sculpt --write-patch must include root preset slug:\n{sculpt_patch_txt}"
    );
    assert!(
        !sculpt_patch_txt.contains("sub_lock")
            && !sculpt_patch_txt.contains("blend_clash")
            && sculpt_patch_txt.contains(r#""dissonance_gravity":0.75"#)
            && sculpt_patch_txt.contains(r#""sub_clean_strength":1"#),
        "sculpt --write-patch must emit canonical psycho fields and omit deprecated mirrors:\n{sculpt_patch_txt}"
    );

    let stems_dir = tmp.0.join("stems_p07");
    let stems_patch = tmp.0.join("stems_p07.json");
    let (c_st, _, e_st) = run_cli(&[
        "stems",
        "demo:corner1",
        "--max-seconds",
        "0.15",
        "--preset",
        "07_psycho_dissonance_sublock",
        "--write-patch",
        stems_patch.to_str().unwrap(),
        "--out-dir",
        stems_dir.to_str().unwrap(),
    ]);
    assert_eq!(c_st, 0, "stems --write-patch failed: {e_st}");
    let stems_patch_txt = fs::read_to_string(&stems_patch).unwrap();
    assert!(
        stems_patch_txt.contains(r#""preset": "07_psycho_dissonance_sublock""#),
        "stems --write-patch must include root preset slug:\n{stems_patch_txt}"
    );
    assert!(
        !stems_patch_txt.contains("sub_lock")
            && !stems_patch_txt.contains("blend_clash")
            && stems_patch_txt.contains(r#""dissonance_gravity":0.75"#)
            && stems_patch_txt.contains(r#""sub_clean_strength":1"#),
        "stems --write-patch must emit canonical psycho fields and omit deprecated mirrors:\n{stems_patch_txt}"
    );

    // 2. Insert ONLY legacy params.macros.blend_clash = -0.5 while psycho.dissonance_gravity stays 0.75 -> applies -0.5 with zero warnings
    let edited_patch_txt =
        sculpt_patch_txt.replacen(r#""macros":{"#, r#""macros":{"blend_clash":-0.5,"#, 1);
    assert_ne!(edited_patch_txt, sculpt_patch_txt);
    let edited_patch_path = tmp.0.join("edited_mirror_only.json");
    fs::write(&edited_patch_path, &edited_patch_txt).unwrap();

    let replayed_wav = tmp.0.join("replayed_mirror.wav");
    let replayed_out_patch = tmp.0.join("replayed_mirror_out.json");
    let (c_rep, o_rep, e_rep) = run_cli(&[
        "sculpt",
        "demo:corner1",
        "--max-seconds",
        "0.15",
        "--params-json",
        edited_patch_path.to_str().unwrap(),
        "--write-patch",
        replayed_out_patch.to_str().unwrap(),
        "-o",
        replayed_wav.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_rep, 0, "replay mirror-only patch failed: {e_rep}");
    assert!(
        o_rep.contains(r#""warnings": []"#),
        "mirror-only edit on preset patch must produce zero warnings:\n{o_rep}"
    );
    let (parsed_rep, _) =
        parse_sculpt_patch_json(&fs::read_to_string(&replayed_out_patch).unwrap()).unwrap();
    assert!((parsed_rep.macros.blend_clash - (-0.5)).abs() < 1e-12);
    assert!((parsed_rep.psycho.dissonance_gravity - (-0.5)).abs() < 1e-12);

    // 3. Conflicting mirror & canonical fields in --params-json -> canonical wins AND conflict warning on stderr + --json warnings
    let conflict_json = r#"{
        "preset": "07_psycho_dissonance_sublock",
        "params": {
            "macros": { "sub_lock": 0.2, "blend_clash": 0.25 },
            "psycho": { "sub_clean_strength": 0.6, "dissonance_gravity": -0.4 }
        }
    }"#;
    let conflict_out_wav = tmp.0.join("conflict.wav");
    let conflict_out_patch = tmp.0.join("conflict_out.json");
    let (c_cf, o_cf, e_cf) = run_cli_with_stdin(
        &[
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.15",
            "--params-json",
            "-",
            "--write-patch",
            conflict_out_patch.to_str().unwrap(),
            "-o",
            conflict_out_wav.to_str().unwrap(),
            "--json",
        ],
        conflict_json,
    );
    assert_eq!(c_cf, 0, "conflicting patch replay failed: {e_cf}");
    assert!(
        e_cf.contains("psycho.dissonance_gravity (-0.4)")
            && e_cf.contains("macros.blend_clash (0.25)")
            && e_cf.contains("psycho.sub_clean_strength (0.6)")
            && e_cf.contains("macros.sub_lock (0.2)"),
        "stderr must emit conflict warnings, got:\n{e_cf}"
    );
    assert!(
        o_cf.contains("psycho.dissonance_gravity (-0.4)")
            && o_cf.contains("psycho.sub_clean_strength (0.6)"),
        "--json stdout must include conflict warnings array, got:\n{o_cf}"
    );
    let (parsed_cf, _) =
        parse_sculpt_patch_json(&fs::read_to_string(&conflict_out_patch).unwrap()).unwrap();
    assert!((parsed_cf.psycho.sub_clean_strength - 0.6).abs() < 1e-12);
    assert!((parsed_cf.macros.sub_lock - 0.6).abs() < 1e-12);
    assert!((parsed_cf.psycho.dissonance_gravity - (-0.4)).abs() < 1e-12);
    assert!((parsed_cf.macros.blend_clash - (-0.4)).abs() < 1e-12);
}

#[test]
fn cli_round22_presets_help_and_readme_document_deprecated_mirror_pairs() {
    let (code, stdout, stderr) = run_cli(&["presets", "--help"]);
    assert_eq!(code, 0, "presets --help failed: {stderr}");
    assert!(
        stdout.contains("macros.sub_lock")
            && stdout.contains("macros.blend_clash")
            && stdout.contains("psycho.sub_clean_strength")
            && stdout.contains("psycho.dissonance_gravity")
            && stdout.contains("deprecated"),
        "sacredwaves presets --help must document deprecated v0.1 compatibility mirrors:\n{stdout}"
    );

    let readme = include_str!("../../../README.md");
    assert!(
        readme.contains("macros.sub_lock")
            && readme.contains("macros.blend_clash")
            && readme.contains("psycho.sub_clean_strength")
            && readme.contains("psycho.dissonance_gravity")
            && readme.contains("deprecated"),
        "README.md must document deprecated v0.1 compatibility mirrors"
    );
}

//! Black-box CLI Round 25 acceptance and regression tests covering plain-English solo tips, variadic sculpt usage and top-level directory guidance, and canonical JSON output omitting deprecated mirrors.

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
fn cli_round25_plain_layer_solo_copy_replaces_layermask_jargon() {
    let (c_list, o_list, e_list) = run_cli(&["presets"]);
    assert_eq!(c_list, 0, "presets failed: {e_list}");
    assert!(
        o_list.contains("layer solo on top of any --preset") && !o_list.contains("LayerMask solo"),
        "sacredwaves presets must use 'layer solo' instead of 'LayerMask solo':\n{o_list}"
    );

    for slug in ["05_body_only", "06_dust_only", "06b_hits_only"] {
        let (code, stdout, stderr) = run_cli(&["presets", slug]);
        assert_eq!(code, 0, "presets {slug} failed: {stderr}");
        assert!(
            stdout.contains("layer solo on top of any --preset")
                && !stdout.contains("LayerMask solo"),
            "sacredwaves presets {slug} must use 'layer solo' instead of 'LayerMask solo':\n{stdout}"
        );
    }

    for sub in ["sculpt", "chimera", "presets", "stems"] {
        let (code, stdout, stderr) = run_cli(&[sub, "--help"]);
        assert_eq!(code, 0, "{sub} --help failed: {stderr}");
        assert!(
            stdout.contains("layer solo on top of any --preset")
                && !stdout.contains("LayerMask solo"),
            "{sub} --help must use 'layer solo' instead of 'LayerMask solo':\n{stdout}"
        );
    }
}

#[test]
fn cli_round25_sculpt_variadic_usage_and_top_level_dir_guidance() {
    let (c_sc, o_sc, e_sc) = run_cli(&["sculpt", "--help"]);
    assert_eq!(c_sc, 0, "sculpt --help failed: {e_sc}");
    assert!(
        o_sc.contains("<input_path|demo:corner*|->..."),
        "sculpt --help USAGE must show variadic <input_path|demo:corner*|->...:\n{o_sc}"
    );

    let (c_st, o_st, e_st) = run_cli(&["stems", "--help"]);
    assert_eq!(c_st, 0, "stems --help failed: {e_st}");
    for (sub, stdout) in [("sculpt", &o_sc), ("stems", &o_st)] {
        assert!(
            stdout.contains("top-level supported audio files")
                && stdout.contains("pack/kicks pack/snares"),
            "{sub} --help must explain top-level folder scan and subdir usage:\n{stdout}"
        );
    }

    // Directory containing only subdirectories (nested WAVs) exits 2 with top-level scan hint and no out_dir created.
    let tmp = TempDirGuard::new("sacredwaves_cli_r25_nested_dir");
    let pack_dir = tmp.0.join("pack");
    let sub_kicks = pack_dir.join("kicks");
    let sub_snares = pack_dir.join("snares");
    fs::create_dir_all(&sub_kicks).unwrap();
    fs::create_dir_all(&sub_snares).unwrap();
    write_test_wav(&sub_kicks.join("kick.wav"), 110.0);
    write_test_wav(&sub_snares.join("snare.wav"), 220.0);

    let out_dir = tmp.0.join("should_not_exist_out");
    let (code, _, stderr) = run_cli(&[
        "sculpt",
        pack_dir.to_str().unwrap(),
        "--out-dir",
        out_dir.to_str().unwrap(),
    ]);
    assert_eq!(code, 2, "expected exit 2, got {code}, stderr:\n{stderr}");
    assert!(
        stderr.contains("is a directory containing zero supported audio files"),
        "expected zero supported audio files message, got:\n{stderr}"
    );
    assert!(
        stderr.contains(
            "directory inputs scan top-level audio files only; pass subdirectories directly"
        ),
        "expected top-level directory hint, got:\n{stderr}"
    );
    assert!(
        !out_dir.exists(),
        "failed nested directory scan must not create out_dir"
    );
}

#[test]
fn cli_round25_canonical_json_omits_deprecated_mirrors_while_accepting_legacy_input() {
    let tmp = TempDirGuard::new("sacredwaves_cli_r25_canonical_json");

    // 1. sculpt --write-patch and --json omit macros.sub_lock & macros.blend_clash while emitting psycho.*
    let patch_path = tmp.0.join("p07_patch.json");
    let sculpt_wav = tmp.0.join("p07_sculpt.wav");
    let (c_sc, o_sc, e_sc) = run_cli(&[
        "sculpt",
        "demo:corner1",
        "--max-seconds",
        "0.15",
        "--preset",
        "07_psycho_dissonance_sublock",
        "--write-patch",
        patch_path.to_str().unwrap(),
        "-o",
        sculpt_wav.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_sc, 0, "sculpt --write-patch --json failed: {e_sc}");
    let patch_txt = fs::read_to_string(&patch_path).unwrap();
    for (label, txt) in [
        ("sculpt --write-patch", &patch_txt),
        ("sculpt --json", &o_sc),
    ] {
        assert!(
            !txt.contains(r#""sub_lock":"#) && !txt.contains(r#""blend_clash":"#),
            "{label} must omit deprecated macros.sub_lock and macros.blend_clash:\n{txt}"
        );
        assert!(
            txt.contains(r#""psycho":{"#)
                && txt.contains(r#""dissonance_gravity":0.75"#)
                && txt.contains(r#""sub_clean_strength":1"#),
            "{label} must emit canonical psycho.* values:\n{txt}"
        );
    }

    // 2. chimera --json omits mirrors
    let chim_wav = tmp.0.join("p07_chimera.wav");
    let (c_ch, o_ch, e_ch) = run_cli(&[
        "chimera",
        "demo:corner2",
        "demo:corner1",
        "--max-seconds",
        "0.15",
        "--preset",
        "07_psycho_dissonance_sublock",
        "--body",
        "0.4",
        "-o",
        chim_wav.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_ch, 0, "chimera --json failed: {e_ch}");
    assert!(
        !o_ch.contains(r#""sub_lock":"#)
            && !o_ch.contains(r#""blend_clash":"#)
            && o_ch.contains(r#""dissonance_gravity":0.75"#)
            && o_ch.contains(r#""sub_clean_strength":1"#),
        "chimera --json must emit canonical psycho.* and omit deprecated mirrors:\n{o_ch}"
    );

    // 3. stems --json omits mirrors
    let stems_dir = tmp.0.join("p07_stems");
    let (c_st, o_st, e_st) = run_cli(&[
        "stems",
        "demo:corner1",
        "--max-seconds",
        "0.15",
        "--preset",
        "07_psycho_dissonance_sublock",
        "--out-dir",
        stems_dir.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_st, 0, "stems --json failed: {e_st}");
    assert!(
        !o_st.contains(r#""sub_lock":"#)
            && !o_st.contains(r#""blend_clash":"#)
            && o_st.contains(r#""dissonance_gravity":0.75"#)
            && o_st.contains(r#""sub_clean_strength":1"#),
        "stems --json must emit canonical psycho.* and omit deprecated mirrors:\n{o_st}"
    );

    // 4. presets --json and presets 07_psycho_dissonance_sublock --json omit mirrors
    let (c_pj, o_pj, e_pj) = run_cli(&["presets", "--json"]);
    assert_eq!(c_pj, 0, "presets --json failed: {e_pj}");
    assert!(
        !o_pj.contains(r#""sub_lock":"#) && !o_pj.contains(r#""blend_clash":"#),
        "presets --json must omit deprecated mirrors:\n{o_pj}"
    );
    assert!(
        o_pj.contains(r#""dissonance_gravity":0.75"#) && o_pj.contains(r#""sub_clean_strength":1"#),
        "presets --json must emit canonical psycho.* values"
    );

    let (c_p7j, o_p7j, e_p7j) = run_cli(&["presets", "07_psycho_dissonance_sublock", "--json"]);
    assert_eq!(c_p7j, 0, "presets 07 --json failed: {e_p7j}");
    assert!(
        !o_p7j.contains(r#""sub_lock":"#)
            && !o_p7j.contains(r#""blend_clash":"#)
            && o_p7j.contains(r#""dissonance_gravity":0.75"#)
            && o_p7j.contains(r#""sub_clean_strength":1"#),
        "presets 07 --json must emit canonical psycho.* and omit deprecated mirrors:\n{o_p7j}"
    );

    // 5. Legacy partial JSON patch via --params-json - still merges cleanly into canonical output
    let legacy_wav = tmp.0.join("legacy_merge.wav");
    let legacy_patch = tmp.0.join("legacy_out_patch.json");
    let (c_leg, o_leg, e_leg) = run_cli_with_stdin(
        &[
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.15",
            "--params-json",
            "-",
            "--write-patch",
            legacy_patch.to_str().unwrap(),
            "-o",
            legacy_wav.to_str().unwrap(),
            "--json",
        ],
        r#"{"macros":{"blend_clash":-0.5,"sub_lock":0.25}}"#,
    );
    assert_eq!(c_leg, 0, "legacy --params-json - merge failed: {e_leg}");
    assert!(
        o_leg.contains(r#""warnings": []"#),
        "legacy mirror patch must merge with zero warnings:\n{o_leg}"
    );
    let legacy_out_txt = fs::read_to_string(&legacy_patch).unwrap();
    assert!(
        !legacy_out_txt.contains(r#""sub_lock":"#)
            && !legacy_out_txt.contains(r#""blend_clash":"#)
            && legacy_out_txt.contains(r#""dissonance_gravity":-0.5"#)
            && legacy_out_txt.contains(r#""sub_clean_strength":0.25"#),
        "canonical patch output after legacy merge must emit canonical psycho.* without mirrors:\n{legacy_out_txt}"
    );
    let (parsed_leg, _) = parse_sculpt_patch_json(&legacy_out_txt).unwrap();
    assert!((parsed_leg.psycho.dissonance_gravity - (-0.5)).abs() < 1e-12);
    assert!((parsed_leg.macros.blend_clash - (-0.5)).abs() < 1e-12);
    assert!((parsed_leg.psycho.sub_clean_strength - 0.25).abs() < 1e-12);
    assert!((parsed_leg.macros.sub_lock - 0.25).abs() < 1e-12);

    // 6. presets 07_psycho_dissonance_sublock --full retains mirror notes
    let (c_full, o_full, e_full) = run_cli(&["presets", "07_psycho_dissonance_sublock", "--full"]);
    assert_eq!(c_full, 0, "presets 07 --full failed: {e_full}");
    assert!(
        o_full.contains("sub_lock") && o_full.contains("blend_clash"),
        "presets 07 --full must retain mirror notes:\n{o_full}"
    );
}

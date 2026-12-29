//! Black-box CLI Round 21 acceptance and regression tests covering universal JSON patch piping, directory batch expansion, Stage 4 FX copy, demo/torture-suite --out-dir aliases, and reverse-prefix flag hints.

#![warn(missing_docs)]

use std::fs;
use std::io::Write;
use std::path::PathBuf;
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

fn write_test_wav(path: &std::path::Path, freq_hz: f64) {
    let sr = 44_100u32;
    let n = 6_615usize; // 0.15s
    let samples: Vec<f64> = (0..n)
        .map(|i| 0.30 * (std::f64::consts::TAU * freq_hz * i as f64 / sr as f64).sin())
        .collect();
    save_wav(path, &AudioBuffer::mono(sr, samples), ExportBitDepth::Pcm24).expect("write test WAV");
}

#[test]
fn cli_round21_universal_json_to_params_json_roundtrip() {
    let tmp = TempDirGuard::new("sacredwaves_cli_r21_json_pipe");
    let stems_dir = tmp.0.join("stems_single");
    let batch_dir = tmp.0.join("batch_in");
    let batch_stems_dir = tmp.0.join("stems_batch");
    fs::create_dir_all(&batch_dir).unwrap();
    write_test_wav(&batch_dir.join("a_tone.wav"), 220.0);
    write_test_wav(&batch_dir.join("b_tone.wav"), 330.0);

    // 1. stems (single) --json emits "params" and pipes cleanly into sculpt and chimera
    let (c_st1, o_st1, e_st1) = run_cli(&[
        "stems",
        "demo:corner1",
        "--max-seconds",
        "0.15",
        "--warmth",
        "1.35",
        "--out-dir",
        stems_dir.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_st1, 0, "stems single --json failed: {e_st1}");
    assert!(
        o_st1.contains(r#""params":"#) && o_st1.contains(r#""stems":"#),
        "single stems --json must emit params and stems:\n{o_st1}"
    );

    let sc_from_st1 = tmp.0.join("sculpt_from_st1.wav");
    let ch_from_st1 = tmp.0.join("chimera_from_st1.wav");
    let (c1, _, e1) = run_cli_with_stdin(
        &[
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.15",
            "--params-json",
            "-",
            "-o",
            sc_from_st1.to_str().unwrap(),
        ],
        &o_st1,
    );
    assert_eq!(
        c1, 0,
        "sculpt --params-json - from single stems failed: {e1}"
    );
    let (c2, _, e2) = run_cli_with_stdin(
        &[
            "chimera",
            "demo:corner2",
            "demo:corner1",
            "--max-seconds",
            "0.15",
            "--params-json",
            "-",
            "-o",
            ch_from_st1.to_str().unwrap(),
        ],
        &o_st1,
    );
    assert_eq!(
        c2, 0,
        "chimera --params-json - from single stems failed: {e2}"
    );

    // 2. stems (batch multi-file) --json emits "params" & "items" and pipes cleanly
    let (c_stb, o_stb, e_stb) = run_cli(&[
        "stems",
        batch_dir.to_str().unwrap(),
        "--warmth",
        "1.15",
        "--out-dir",
        batch_stems_dir.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_stb, 0, "stems batch --json failed: {e_stb}");
    assert!(
        o_stb.contains(r#""params":"#) && o_stb.contains(r#""items":"#),
        "batch stems --json must emit params and items:\n{o_stb}"
    );
    let sc_from_stb = tmp.0.join("sculpt_from_stb.wav");
    let ch_from_stb = tmp.0.join("chimera_from_stb.wav");
    let (c3, _, e3) = run_cli_with_stdin(
        &[
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.15",
            "--params-json",
            "-",
            "-o",
            sc_from_stb.to_str().unwrap(),
        ],
        &o_stb,
    );
    assert_eq!(
        c3, 0,
        "sculpt --params-json - from batch stems failed: {e3}"
    );
    let (c4, _, e4) = run_cli_with_stdin(
        &[
            "chimera",
            "demo:corner2",
            "demo:corner1",
            "--max-seconds",
            "0.15",
            "--params-json",
            "-",
            "-o",
            ch_from_stb.to_str().unwrap(),
        ],
        &o_stb,
    );
    assert_eq!(
        c4, 0,
        "chimera --params-json - from batch stems failed: {e4}"
    );

    // 3. sculpt --mutate 0.3 --seed 7 --json pipes into sculpt --params-json - and preserves params
    let mut_wav = tmp.0.join("mutated.wav");
    let (c_mut, o_mut, e_mut) = run_cli(&[
        "sculpt",
        "demo:corner1",
        "--max-seconds",
        "0.15",
        "--mutate",
        "0.3",
        "--seed",
        "7",
        "-o",
        mut_wav.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_mut, 0, "sculpt --mutate --json failed: {e_mut}");
    assert!(o_mut.contains(r#""mutation_seed": 7"#));

    let replayed_wav = tmp.0.join("replayed_mut.wav");
    let replayed_patch = tmp.0.join("replayed_mut_patch.json");
    let (c_rep, _, e_rep) = run_cli_with_stdin(
        &[
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.15",
            "--params-json",
            "-",
            "--write-patch",
            replayed_patch.to_str().unwrap(),
            "-o",
            replayed_wav.to_str().unwrap(),
        ],
        &o_mut,
    );
    assert_eq!(
        c_rep, 0,
        "sculpt --params-json - from mutated --json failed: {e_rep}"
    );
    let (p_orig, _) = parse_sculpt_patch_json(&o_mut).expect("parse original mutate json");
    let (p_rep, _) = parse_sculpt_patch_json(&fs::read_to_string(&replayed_patch).unwrap())
        .expect("parse replayed patch");
    assert_eq!(
        p_orig, p_rep,
        "replayed mutated parameters must match identically"
    );

    // 4. chimera --json pipes cleanly into both chimera --params-json - and sculpt --params-json -
    let chim_wav = tmp.0.join("chim1.wav");
    let (c_ch, o_ch, e_ch) = run_cli(&[
        "chimera",
        "demo:corner2",
        "demo:corner1",
        "--max-seconds",
        "0.15",
        "--body",
        "0.5",
        "--warmth",
        "1.2",
        "-o",
        chim_wav.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_ch, 0, "chimera --json failed: {e_ch}");
    assert!(o_ch.contains(r#""host_path":"#) && o_ch.contains(r#""donor_path":"#));

    let chim_rep = tmp.0.join("chim_rep.wav");
    let chim_patch = tmp.0.join("chim_rep_patch.json");
    let (c_ch_rep, _, e_ch_rep) = run_cli_with_stdin(
        &[
            "chimera",
            "demo:corner2",
            "demo:corner1",
            "--max-seconds",
            "0.15",
            "--params-json",
            "-",
            "--write-patch",
            chim_patch.to_str().unwrap(),
            "-o",
            chim_rep.to_str().unwrap(),
        ],
        &o_ch,
    );
    assert_eq!(
        c_ch_rep, 0,
        "chimera --params-json - from chimera --json failed: {e_ch_rep}"
    );
    let (cp_orig, cc_orig) = parse_sculpt_patch_json(&o_ch).expect("parse chimera --json");
    let (cp_rep, cc_rep) = parse_sculpt_patch_json(&fs::read_to_string(&chim_patch).unwrap())
        .expect("parse replayed chimera patch");
    assert_eq!(cp_orig, cp_rep);
    assert_eq!(cc_orig, cc_rep);

    let sc_from_chim = tmp.0.join("sculpt_from_chim.wav");
    let (c_sc_ch, _, e_sc_ch) = run_cli_with_stdin(
        &[
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.15",
            "--params-json",
            "-",
            "-o",
            sc_from_chim.to_str().unwrap(),
        ],
        &o_ch,
    );
    assert_eq!(
        c_sc_ch, 0,
        "sculpt --params-json - from chimera --json failed: {e_sc_ch}"
    );
}

#[test]
fn cli_round21_directory_batch_expansion_and_deferred_outdir_creation() {
    let tmp = TempDirGuard::new("sacredwaves_cli_r21_dir_batch");

    let empty_dir = tmp.0.join("empty_dir");
    fs::create_dir_all(&empty_dir).unwrap();

    let mixed_dir = tmp.0.join("mixed_dir");
    fs::create_dir_all(&mixed_dir).unwrap();
    write_test_wav(&mixed_dir.join("b_second.wav"), 440.0);
    write_test_wav(&mixed_dir.join("a_first.wav"), 220.0);
    // Non-audio cache files inside directory must be skipped, not decoded.
    fs::write(mixed_dir.join("ignored.swir"), b"NOT_AUDIO").unwrap();
    fs::write(mixed_dir.join("ignored.ir"), b"NOT_AUDIO").unwrap();

    let donor_wav = tmp.0.join("donor.wav");
    write_test_wav(&donor_wav, 330.0);

    // 1. sculpt <dir> without --out-dir exits 2 with both required phrases and leaves no output dir behind
    let unused_out = tmp.0.join("should_not_exist.wav");
    let (c_no_out, _, e_no_out) = run_cli(&[
        "sculpt",
        mixed_dir.to_str().unwrap(),
        "-o",
        unused_out.to_str().unwrap(),
    ]);
    assert_eq!(
        c_no_out, 2,
        "sculpt <dir> -o must exit 2, got stderr: {e_no_out}"
    );
    assert!(
        e_no_out.contains("requires --out-dir") && e_no_out.contains("is a directory"),
        "expected 'requires --out-dir' and 'is a directory' in stderr, got:\n{e_no_out}"
    );
    assert!(!unused_out.exists());

    // 2. sculpt <empty_dir> --out-dir <new_out> exits 2 and does NOT create <new_out>
    let new_out_empty = tmp.0.join("new_out_empty");
    let (c_empty, _, e_empty) = run_cli(&[
        "sculpt",
        empty_dir.to_str().unwrap(),
        "--out-dir",
        new_out_empty.to_str().unwrap(),
    ]);
    assert_eq!(
        c_empty, 2,
        "sculpt <empty_dir> must exit 2, got stderr: {e_empty}"
    );
    assert!(
        e_empty.contains("zero supported audio files"),
        "stderr: {e_empty}"
    );
    assert!(
        !new_out_empty.exists(),
        "empty_dir failure must not create out_dir"
    );

    // 3. sculpt <missing.wav> --out-dir <new_out> fails and does NOT create <new_out>
    let new_out_missing = tmp.0.join("new_out_missing");
    let missing_wav = tmp.0.join("does_not_exist.wav");
    let (c_miss, _, _) = run_cli(&[
        "sculpt",
        missing_wav.to_str().unwrap(),
        "--out-dir",
        new_out_missing.to_str().unwrap(),
    ]);
    assert_ne!(c_miss, 0);
    assert!(
        !new_out_missing.exists(),
        "missing input failure must not create out_dir"
    );

    // 4. sculpt <dir_with_wavs_and_swir> --out-dir <out> --json sorts files & skips .swir/.ir
    let sculpt_batch_out = tmp.0.join("sculpt_batch_out");
    let (c_sc_dir, o_sc_dir, e_sc_dir) = run_cli(&[
        "sculpt",
        mixed_dir.to_str().unwrap(),
        "--out-dir",
        sculpt_batch_out.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_sc_dir, 0, "sculpt <mixed_dir> failed: {e_sc_dir}");
    assert!(
        o_sc_dir.contains(r#""count": 2"#),
        "expected count 2:\n{o_sc_dir}"
    );
    let pos_a = o_sc_dir.find("a_first.wav").expect("a_first.wav in JSON");
    let pos_b = o_sc_dir.find("b_second.wav").expect("b_second.wav in JSON");
    assert!(pos_a < pos_b, "files must be sorted lexicographically");
    assert!(!o_sc_dir.contains("ignored.swir") && !o_sc_dir.contains("ignored.ir"));

    // 5. stems <dir_with_wavs> --out-dir <out> --json processes batch and emits "params" + "items"
    let stems_batch_out = tmp.0.join("stems_batch_out");
    let (c_st_dir, o_st_dir, e_st_dir) = run_cli(&[
        "stems",
        mixed_dir.to_str().unwrap(),
        "--out-dir",
        stems_batch_out.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_st_dir, 0, "stems <mixed_dir> failed: {e_st_dir}");
    assert!(
        o_st_dir.contains(r#""params":"#)
            && o_st_dir.contains(r#""items":"#)
            && o_st_dir.contains(r#""count": 2"#),
        "expected params, items, count=2 in stems dir JSON:\n{o_st_dir}"
    );

    // 6. chimera <host_dir> <donor.wav> --out-dir <out> --json succeeds
    let chim_batch_out = tmp.0.join("chim_batch_out");
    let (c_ch_dir, o_ch_dir, e_ch_dir) = run_cli(&[
        "chimera",
        mixed_dir.to_str().unwrap(),
        donor_wav.to_str().unwrap(),
        "--body",
        "0.4",
        "--out-dir",
        chim_batch_out.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_ch_dir, 0, "chimera <host_dir> <donor> failed: {e_ch_dir}");
    assert!(
        o_ch_dir.contains(r#""count": 2"#),
        "expected count=2:\n{o_ch_dir}"
    );

    // 7. chimera <host.wav> <donor_dir> and --load-ir <ir> <donor_dir> exit 2 without creating <new_out>
    let new_out_donor_dir = tmp.0.join("new_out_donor_dir");
    let (c_don_dir, _, e_don_dir) = run_cli(&[
        "chimera",
        donor_wav.to_str().unwrap(),
        mixed_dir.to_str().unwrap(),
        "--out-dir",
        new_out_donor_dir.to_str().unwrap(),
    ]);
    assert_eq!(
        c_don_dir, 2,
        "chimera with donor dir must exit 2: {e_don_dir}"
    );
    assert!(e_don_dir.contains("is a directory") && e_don_dir.contains("donor"));
    assert!(!new_out_donor_dir.exists());

    let host_ir = tmp.0.join("host.swir");
    let (c_ir, _, e_ir) = run_cli(&[
        "analyze",
        donor_wav.to_str().unwrap(),
        "--export-ir",
        host_ir.to_str().unwrap(),
    ]);
    assert_eq!(c_ir, 0, "analyze --export-ir failed: {e_ir}");

    let new_out_ir_donor = tmp.0.join("new_out_ir_donor");
    let (c_ir_don, _, e_ir_don) = run_cli(&[
        "chimera",
        "--load-ir",
        host_ir.to_str().unwrap(),
        mixed_dir.to_str().unwrap(),
        "--out-dir",
        new_out_ir_donor.to_str().unwrap(),
    ]);
    assert_eq!(
        c_ir_don, 2,
        "chimera --load-ir <ir> <donor_dir> must exit 2: {e_ir_don}"
    );
    assert!(e_ir_don.contains("is a directory") && e_ir_don.contains("donor"));
    assert!(!new_out_ir_donor.exists());
}

#[test]
fn cli_round21_stage4_fx_copy_out_dir_aliases_and_reverse_prefix_hints() {
    // 1. Plain-English "Stage 4 FX" in help sculpt, zero "nonlinear FX"/"nonlinear mix" across help sculpt/chimera/stems and presets/recipes --full
    let (c_hs, o_hs, e_hs) = run_cli(&["help", "sculpt"]);
    assert_eq!(c_hs, 0, "help sculpt failed: {e_hs}");
    assert!(
        o_hs.contains("Stage 4 FX"),
        "help sculpt must mention 'Stage 4 FX':\n{o_hs}"
    );
    for sub in ["sculpt", "chimera", "stems"] {
        let (code, stdout, stderr) = run_cli(&["help", sub]);
        assert_eq!(code, 0, "help {sub} failed: {stderr}");
        assert!(
            !stdout.contains("nonlinear FX") && !stdout.contains("nonlinear mix"),
            "help {sub} must not contain 'nonlinear FX' or 'nonlinear mix':\n{stdout}"
        );
    }

    for args in [
        &["presets", "--full"][..],
        &["presets", "--recipes", "--full"][..],
        &["presets", "--all", "--full"][..],
    ] {
        let (code, stdout, stderr) = run_cli(args);
        assert_eq!(code, 0, "{args:?} failed: {stderr}");
        assert!(
            stdout.contains("Stage 4 FX mix"),
            "{args:?} Key: legend must mention 'Stage 4 FX mix':\n{stdout}"
        );
        assert!(
            !stdout.contains("nonlinear FX") && !stdout.contains("nonlinear mix"),
            "{args:?} must not contain 'nonlinear FX' or 'nonlinear mix':\n{stdout}"
        );
    }

    // 2. --out-dir alias documented and functional on demo & torture-suite
    for sub in ["demo", "torture-suite"] {
        let (code, stdout, stderr) = run_cli(&[sub, "--help"]);
        assert_eq!(code, 0, "{sub} --help failed: {stderr}");
        assert!(
            stdout.contains("--out, --out-dir"),
            "{sub} --help must document '--out, --out-dir':\n{stdout}"
        );
    }

    let tmp = TempDirGuard::new("sacredwaves_cli_r21_outdir_alias");
    let demo_out = tmp.0.join("demo_via_outdir");
    let (c_demo, _, e_demo) = run_cli(&["demo", "--out-dir", demo_out.to_str().unwrap(), "--json"]);
    assert_eq!(c_demo, 0, "demo --out-dir failed: {e_demo}");
    assert!(demo_out.is_dir());

    let ts_out = tmp.0.join("ts_via_outdir");
    let (c_ts, _, e_ts) = run_cli(&[
        "torture-suite",
        "--synthetic",
        "--max-seconds",
        "0.2",
        "--out-dir",
        ts_out.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_ts, 0, "torture-suite --out-dir failed: {e_ts}");
    assert!(ts_out.join("manifest.json").is_file());

    // 3. Reverse-prefix closest_match suggestion
    let (c_wd, _, e_wd) = run_cli(&["sculpt", "--warmth-drive"]);
    assert_eq!(c_wd, 2);
    assert!(
        e_wd.contains("did you mean '--warmth'?"),
        "expected reverse-prefix suggestion '--warmth' for '--warmth-drive', got:\n{e_wd}"
    );

    let (c_wb, _, e_wb) = run_cli(&["sculpt", "--warmth-bias-extra"]);
    assert_eq!(c_wb, 2);
    assert!(
        e_wb.contains("did you mean '--warmth-bias'?"),
        "expected longest reverse-prefix suggestion '--warmth-bias' for '--warmth-bias-extra', got:\n{e_wb}"
    );
}

//! Black-box CLI Round 15 acceptance and regression tests covering friendly placeholders, 3-layer cache clarification, Brightness Center wording, and directory input rejection.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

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

#[test]
fn cli_round15_friendly_placeholders_swir_clarification_and_brightness_center() {
    let bin = sacredwaves_bin();

    // 1. Top-level --help and every subcommand help must be free of Rust primitive placeholders.
    let top_help = Command::new(&bin).arg("--help").output().expect("--help");
    assert!(top_help.status.success());
    let top_str = String::from_utf8_lossy(&top_help.stdout);
    for forbidden in ["<f64>", "<u64>", "<u16>", "<usize>"] {
        assert!(
            !top_str.contains(forbidden),
            "--help must not contain Rust primitive placeholder '{forbidden}':\n{top_str}"
        );
    }
    assert!(
        top_str.contains("3-layer analysis cache")
            && top_str.contains("not a reverb impulse response")
            && top_str.contains(".swir"),
        "--help must clarify .swir as a 3-layer analysis cache (not a reverb impulse response):\n{top_str}"
    );

    for subcmd in [
        "analyze",
        "sculpt",
        "chimera",
        "stems",
        "torture-suite",
        "serve",
        "inspect-ir",
    ] {
        let out = Command::new(&bin)
            .args(["help", subcmd])
            .output()
            .expect("help subcmd");
        assert!(out.status.success(), "help {subcmd} failed");
        let text = String::from_utf8_lossy(&out.stdout);
        for forbidden in ["<f64>", "<u64>", "<u16>", "<usize>"] {
            assert!(
                !text.contains(forbidden),
                "help {subcmd} must not contain Rust primitive placeholder '{forbidden}':\n{text}"
            );
        }
    }

    // Spot-check human-unit placeholders across subcommands.
    let help_analyze = String::from_utf8(
        Command::new(&bin)
            .args(["help", "analyze"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert!(help_analyze.contains("--max-seconds <sec>"));
    assert!(
        help_analyze.contains("--export-ir <file.swir>")
            && help_analyze.contains("3-layer analysis cache")
            && help_analyze.contains("not a reverb impulse response")
    );

    let help_sculpt = String::from_utf8(
        Command::new(&bin)
            .args(["help", "sculpt"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    for needle in [
        "--max-seconds <sec>",
        "--seed <seed>",
        "--pitch-erb <erb>",
        "--dispersion <ratio>",
        "--time-stretch <ratio>",
        "--tone-tilt <-1..1>",
        "--micro-drift <ratio>",
        "--punch <ratio>",
        "--tonal-mix <ratio>",
        "--dust-mix <ratio>",
        "--missing-fund <0..1>",
        "--squeeze <0..1>",
        "--squeeze-ratio <ratio>",
        "--warmth <drive>",
        "--warmth-bias <-1..1>",
        "--fracture <0..1>",
        "--duck <0..1>",
        "--shimmer <0..1>",
        "--body-fx <0..1>",
        "--hits-fx <0..1>",
        "--dust-fx <0..1>",
        "--duck-dust <0..1>",
        "--body-warmth <drive>",
        "--hits-warmth <drive>",
        "--dust-warmth <drive>",
        "--save-ir <file.swir>",
        "--load-ir <file.swir>",
        "3-layer analysis cache",
        "not a reverb impulse response",
    ] {
        assert!(
            help_sculpt.contains(needle),
            "help sculpt missing '{needle}':\n{help_sculpt}"
        );
    }

    let help_chimera = String::from_utf8(
        Command::new(&bin)
            .args(["help", "chimera"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    for needle in [
        "--body <0..1>",
        "--drift, --donor-drift <0..1>",
        "--transients <0..1>",
        "--dust <0..1>",
        "--max-seconds <sec>",
        "--seed <seed>",
        "--pitch-erb <erb>",
        "--warmth <drive>",
        "--warmth-bias <-1..1>",
        "--save-ir <file.swir>",
        "--load-ir <file.swir>",
        "3-layer analysis cache",
    ] {
        assert!(
            help_chimera.contains(needle),
            "help chimera missing '{needle}':\n{help_chimera}"
        );
    }

    let help_stems = String::from_utf8(
        Command::new(&bin)
            .args(["help", "stems"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert!(
        help_stems.contains("--max-seconds <sec>")
            && help_stems.contains("--seed <seed>")
            && help_stems.contains("--save-ir <file.swir>")
            && help_stems.contains("--load-ir <file.swir>")
            && help_stems.contains("3-layer analysis cache")
    );

    let help_torture = String::from_utf8(
        Command::new(&bin)
            .args(["help", "torture-suite"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert!(help_torture.contains("--max-seconds <sec>"));

    let help_serve = String::from_utf8(
        Command::new(&bin)
            .args(["help", "serve"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert!(help_serve.contains("--port <port>"));

    let help_inspect_ir = String::from_utf8(
        Command::new(&bin)
            .args(["help", "inspect-ir"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert!(
        help_inspect_ir.contains("SWIR0001")
            && help_inspect_ir.contains(".swir")
            && help_inspect_ir.contains("3-layer analysis cache")
            && help_inspect_ir.contains("not a reverb impulse response")
    );

    // 2. analyze and inspect-ir print "wobble at Brightness Center" while preserving existing labels.
    let tmp = TempDirGuard::new("sacredwaves_r15_brightness_center");
    let swir_path = tmp.0.join("corner1.swir");

    let ana_out = Command::new(&bin)
        .args([
            "analyze",
            "demo:corner1",
            "--max-seconds",
            "0.2",
            "--export-ir",
            swir_path.to_str().unwrap(),
        ])
        .output()
        .expect("analyze demo:corner1");
    assert!(
        ana_out.status.success(),
        "analyze failed: {}",
        String::from_utf8_lossy(&ana_out.stderr)
    );
    let ana_str = String::from_utf8_lossy(&ana_out.stdout);
    assert!(
        ana_str.contains("wobble at Brightness Center")
            && !ana_str.contains("wobble at centroid")
            && ana_str.contains("Tone, Grit & Texture:")
            && ana_str.contains("Grit / Beating (Roughness):")
            && ana_str.contains("[inner-ear critical band]"),
        "unexpected analyze output:\n{ana_str}"
    );

    let inspect_out = Command::new(&bin)
        .args(["inspect-ir", swir_path.to_str().unwrap()])
        .output()
        .expect("inspect-ir");
    assert!(inspect_out.status.success());
    let inspect_str = String::from_utf8_lossy(&inspect_out.stdout);
    assert!(
        inspect_str.contains("wobble at Brightness Center")
            && !inspect_str.contains("wobble at centroid")
            && inspect_str.contains("Tone, Grit & Texture:")
            && inspect_str.contains("Grit / Beating (Roughness):"),
        "unexpected inspect-ir output:\n{inspect_str}"
    );
}

#[test]
fn cli_round15_directory_input_returns_explicit_error_and_batch_outdir_works() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r15_dir_input");
    let dir_arg = tmp.0.to_str().unwrap();
    let out_wav = tmp.0.join("out.wav");
    let out_dir = tmp.0.join("batch_out");
    fs::create_dir_all(&out_dir).unwrap();

    for args in [
        vec!["analyze", dir_arg],
        vec!["inspect-ir", dir_arg],
        vec!["sculpt", dir_arg, "-o", out_wav.to_str().unwrap()],
        vec!["stems", dir_arg, "--out-dir", out_dir.to_str().unwrap()],
        vec![
            "chimera",
            dir_arg,
            "demo:corner2",
            "-o",
            out_wav.to_str().unwrap(),
        ],
    ] {
        let out = Command::new(&bin).args(&args).output().expect("run cli");
        assert!(
            !out.status.success(),
            "expected non-zero exit for directory input {args:?}"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("is a directory"),
            "expected explicit 'is a directory' error for {args:?}, got:\n{stderr}"
        );
        assert!(
            !stderr.contains("external fallback (afconvert/ffmpeg) failed"),
            "must not emit decoder fallback error for directory {args:?}, got:\n{stderr}"
        );
    }

    // Batch --out-dir with valid audio/demo input remains intact.
    let batch_sculpt = Command::new(&bin)
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.1",
            "--out-dir",
            out_dir.to_str().unwrap(),
        ])
        .output()
        .expect("batch sculpt");
    assert!(
        batch_sculpt.status.success(),
        "batch sculpt with --out-dir failed: {}",
        String::from_utf8_lossy(&batch_sculpt.stderr)
    );
}

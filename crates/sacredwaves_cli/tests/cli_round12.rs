//! Black-box CLI Round 12 acceptance tests covering plain-English help/analyze wording and primary sculpt flags.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use sacredwaves_core::audio_io::load_audio;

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
fn cli_round12_plain_english_help_and_analyze_output() {
    let bin = sacredwaves_bin();

    // 1. help analyze plain-English --fast wording without raw parseval_ir_fast
    let ha = Command::new(&bin)
        .args(["help", "analyze"])
        .output()
        .unwrap();
    assert!(ha.status.success());
    let ha_str = String::from_utf8_lossy(&ha.stdout);
    assert!(
        ha_str.contains(
            "Skip audio rebuild for ~3x faster scanning (estimates loudness directly from the 3-layer analysis)"
        ) && !ha_str.contains("parseval_ir_fast"),
        "unexpected help analyze output:\n{ha_str}"
    );

    // 2. analyze demo:corner1 human text reports Punch (Crest): ... (peak-to-average snap)
    let ana = Command::new(&bin)
        .args(["analyze", "demo:corner1", "--max-seconds", "0.25", "--fast"])
        .output()
        .unwrap();
    assert!(
        ana.status.success(),
        "analyze failed: {}",
        String::from_utf8_lossy(&ana.stderr)
    );
    let ana_str = String::from_utf8_lossy(&ana.stdout);
    assert!(
        ana_str.contains("Punch (Crest):") && ana_str.contains("(peak-to-average snap)"),
        "expected Punch (Crest) readout in analyze stdout:\n{ana_str}"
    );

    // 3. help sculpt and help chimera plain-English --warmth-bias, primary flags, and script aliases
    for subcmd in ["sculpt", "chimera"] {
        let out = Command::new(&bin).args(["help", subcmd]).output().unwrap();
        assert!(out.status.success());
        let s = String::from_utf8_lossy(&out.stdout);
        for needle in [
            "--warmth-bias",
            "0.0 = balanced pure tape warmth; <0 = dusty lo-fi warmth, >0 = punchy tube bite [-1..1]",
            "--body-fx",
            "--hits-fx",
            "--dust-fx",
            "--bypass-hits-squeeze",
            "--dissonance",
            "--sub-lock",
            "SCRIPT ALIASES:",
        ] {
            assert!(
                s.contains(needle),
                "expected '{needle}' in help {subcmd}:\n{s}"
            );
        }
        assert!(
            !s.contains("odd-harmonic") && !s.contains("even-order"),
            "help {subcmd} must not contain academic harmonic jargon:\n{s}"
        );
    }
}

#[test]
fn cli_round12_sculpt_primary_flags_execution() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r12_cli_sculpt");
    let out_wav = tmp.0.join("r12_sculpt.wav");

    let out = Command::new(&bin)
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.3",
            "--warmth",
            "1.0",
            "--warmth-bias",
            "-0.45",
            "--body-fx",
            "0.8",
            "--hits-fx",
            "0.5",
            "--dust-fx",
            "0.9",
            "--bypass-hits-squeeze",
            "--dissonance",
            "-0.2",
            "--sub-lock",
            "0.8",
            "-o",
            out_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "sculpt with primary Round 12 flags failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out_wav.is_file(), "expected output WAV on disk");

    let audio = load_audio(&out_wav).expect("load sculpted WAV");
    assert!(audio.rms() > 1e-4 && audio.channels.iter().flatten().all(|s| s.is_finite()));
}

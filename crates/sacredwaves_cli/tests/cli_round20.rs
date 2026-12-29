//! Black-box CLI Round 20 acceptance and benchmark tests covering 14_glacial_ambient_drone release speed, non-destructive solo tips, and leading-dash filename handling after end-of-options.

#![warn(missing_docs)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use sacredwaves_core::audio_io::{load_audio, save_wav};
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

fn run_cli_in_dir(cwd: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(sacredwaves_bin())
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("execute sacredwaves binary in cwd");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

#[test]
fn cli_round20_glacial_ambient_drone_2s_benchmark() {
    let tmp = TempDirGuard::new("sacredwaves_cli_r20_glacial");
    let out_wav = tmp.0.join("glacial_2s.wav");
    let out_str = out_wav.to_str().unwrap();

    let t0 = Instant::now();
    let (code, stdout, stderr) = run_cli(&[
        "sculpt",
        "demo:corner2",
        "--max-seconds",
        "2.0",
        "--preset",
        "14_glacial_ambient_drone",
        "-o",
        out_str,
    ]);
    let elapsed = t0.elapsed();
    let elapsed_ms = elapsed.as_secs_f64() * 1000.0;
    eprintln!("[cli_round20] 14_glacial_ambient_drone 2s CLI sculpt: {elapsed_ms:.2} ms");

    assert_eq!(
        code, 0,
        "sculpt 14_glacial_ambient_drone failed:\nstdout: {stdout}\nstderr: {stderr}"
    );
    if !cfg!(debug_assertions) {
        assert!(
            elapsed.as_secs_f64() < 8.0,
            "14_glacial_ambient_drone 2s CLI sculpt took {elapsed_ms:.2} ms (limit < 8000 ms)"
        );
    }

    assert!(out_wav.is_file(), "expected output WAV at {out_str}");
    let rendered = load_audio(&out_wav).expect("load rendered glacial WAV");
    assert!(rendered.duration_sec() > 1.5);
    assert!(
        rendered.rms().is_finite() && rendered.rms() > 1e-4,
        "expected non-silent output WAV, got rms={}",
        rendered.rms()
    );
}

#[test]
fn cli_round20_non_destructive_solo_tips_in_presets_and_help() {
    let (c_list, o_list, e_list) = run_cli(&["presets"]);
    assert_eq!(c_list, 0, "presets stderr: {e_list}");
    for needle in [
        "--only-body (--solo body)",
        "--only-hits (--solo hits)",
        "--only-dust (--solo dust)",
        "LayerMask solo on top of any --preset",
    ] {
        assert!(
            o_list.contains(needle),
            "sacredwaves presets missing '{needle}':\n{o_list}"
        );
    }

    for (slug, flag) in [
        ("05_body_only", "--only-body (--solo body)"),
        ("06b_hits_only", "--only-hits (--solo hits)"),
        ("06_dust_only", "--only-dust (--solo dust)"),
    ] {
        let (c_p, o_p, e_p) = run_cli(&["presets", slug]);
        assert_eq!(c_p, 0, "presets {slug} stderr: {e_p}");
        assert!(
            o_p.contains(flag),
            "sacredwaves presets {slug} missing '{flag}':\n{o_p}"
        );
        assert!(
            o_p.contains("LayerMask solo on top of any --preset"),
            "sacredwaves presets {slug} missing LayerMask solo tip:\n{o_p}"
        );
    }

    for sub in ["sculpt", "stems", "presets"] {
        let (c_h, o_h, e_h) = run_cli(&[sub, "--help"]);
        assert_eq!(c_h, 0, "{sub} --help stderr: {e_h}");
        assert!(
            o_h.contains("--only-body")
                && o_h.contains("--only-hits")
                && o_h.contains("--only-dust")
                && o_h.contains("--solo body|hits|dust"),
            "{sub} --help missing non-destructive solo options:\n{o_h}"
        );
        assert!(
            o_h.contains("LayerMask solo on top of any --preset"),
            "{sub} --help missing LayerMask solo tip:\n{o_h}"
        );
    }
}

#[test]
fn cli_round20_end_of_options_accepts_leading_dash_filenames() {
    let tmp = TempDirGuard::new("sacredwaves_cli_r20_dashes");

    // Generate short synthetic mono fixtures with leading-dash filenames.
    let sr = 44_100u32;
    let n = 8820usize; // 0.2s
    let tone_a: Vec<f64> = (0..n)
        .map(|i| 0.35 * (std::f64::consts::TAU * 220.0 * i as f64 / sr as f64).sin())
        .collect();
    let tone_b: Vec<f64> = (0..n)
        .map(|i| 0.35 * (std::f64::consts::TAU * 330.0 * i as f64 / sr as f64).sin())
        .collect();
    save_wav(
        tmp.0.join("-leading_in.wav"),
        &AudioBuffer::mono(sr, tone_a),
        ExportBitDepth::Pcm24,
    )
    .expect("write -leading_in.wav");
    save_wav(
        tmp.0.join("-leading_donor.wav"),
        &AudioBuffer::mono(sr, tone_b),
        ExportBitDepth::Pcm24,
    )
    .expect("write -leading_donor.wav");

    // 1. analyze --fast --export-ir -leading_cache.swir --json -- -leading_in.wav
    let (c_an, o_an, e_an) = run_cli_in_dir(
        &tmp.0,
        &[
            "analyze",
            "--fast",
            "--export-ir",
            "-leading_cache.swir",
            "--json",
            "--",
            "-leading_in.wav",
        ],
    );
    assert_eq!(
        c_an, 0,
        "analyze -- -leading_in.wav failed:\nstdout: {o_an}\nstderr: {e_an}"
    );
    assert!(tmp.0.join("-leading_cache.swir").is_file());
    assert!(o_an.contains(r#""input_path": "-leading_in.wav""#));

    // 2. inspect-ir --json -- -leading_cache.swir
    let (c_ir, o_ir, e_ir) = run_cli_in_dir(
        &tmp.0,
        &["inspect-ir", "--json", "--", "-leading_cache.swir"],
    );
    assert_eq!(
        c_ir, 0,
        "inspect-ir -- -leading_cache.swir failed:\nstdout: {o_ir}\nstderr: {e_ir}"
    );
    assert!(o_ir.contains(r#""band_center_hz""#));

    // 3. sculpt -o -leading_out.wav --preset 01_unedited_rebuild -- -leading_in.wav
    let (c_sc, o_sc, e_sc) = run_cli_in_dir(
        &tmp.0,
        &[
            "sculpt",
            "--preset",
            "01_unedited_rebuild",
            "-o",
            "-leading_out.wav",
            "--",
            "-leading_in.wav",
        ],
    );
    assert_eq!(
        c_sc, 0,
        "sculpt -- -leading_in.wav failed:\nstdout: {o_sc}\nstderr: {e_sc}"
    );
    assert!(tmp.0.join("-leading_out.wav").is_file());

    // 4. chimera --body 0.5 -o -leading_chimera.wav -- -leading_in.wav -leading_donor.wav
    let (c_ch, o_ch, e_ch) = run_cli_in_dir(
        &tmp.0,
        &[
            "chimera",
            "--body",
            "0.5",
            "-o",
            "-leading_chimera.wav",
            "--",
            "-leading_in.wav",
            "-leading_donor.wav",
        ],
    );
    assert_eq!(
        c_ch, 0,
        "chimera -- -leading_in.wav -leading_donor.wav failed:\nstdout: {o_ch}\nstderr: {e_ch}"
    );
    assert!(tmp.0.join("-leading_chimera.wav").is_file());

    // 5. stems --out-dir -leading_stems --only-body -- -leading_in.wav
    let (c_st, o_st, e_st) = run_cli_in_dir(
        &tmp.0,
        &[
            "stems",
            "--out-dir",
            "-leading_stems",
            "--only-body",
            "--",
            "-leading_in.wav",
        ],
    );
    assert_eq!(
        c_st, 0,
        "stems -- -leading_in.wav failed:\nstdout: {o_st}\nstderr: {e_st}"
    );
    assert!(tmp.0.join("-leading_stems").is_dir());
}

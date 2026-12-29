//! Black-box CLI Round 17 acceptance and regression tests covering octave spread formatting, Chimera patch rejection in stems, recipe/prefix suggestions, and quiet table legend suppression.

#![warn(missing_docs)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use sacredwaves_core::ear_space::hz_from_erb;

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

#[derive(Clone, Debug, PartialEq)]
enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(BTreeMap<String, JsonVal>),
}

impl JsonVal {
    fn as_f64(&self) -> Option<f64> {
        match self {
            JsonVal::Num(n) => Some(*n),
            _ => None,
        }
    }

    fn get(&self, key: &str) -> Option<&JsonVal> {
        match self {
            JsonVal::Obj(m) => m.get(key),
            _ => None,
        }
    }
}

struct MiniJson<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> MiniJson<'a> {
    fn parse(src: &'a str) -> Result<JsonVal, String> {
        let mut p = Self {
            bytes: src.as_bytes(),
            pos: 0,
        };
        let v = p.val()?;
        p.ws();
        if p.pos != p.bytes.len() {
            return Err(format!("trailing bytes at {}", p.pos));
        }
        Ok(v)
    }

    fn ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn val(&mut self) -> Result<JsonVal, String> {
        self.ws();
        let b = *self.bytes.get(self.pos).ok_or("unexpected EOF")?;
        match b {
            b'n' => {
                self.expect(b"null")?;
                Ok(JsonVal::Null)
            }
            b't' => {
                self.expect(b"true")?;
                Ok(JsonVal::Bool(true))
            }
            b'f' => {
                self.expect(b"false")?;
                Ok(JsonVal::Bool(false))
            }
            b'"' => self.str_lit().map(JsonVal::Str),
            b'[' => self.arr(),
            b'{' => self.obj(),
            b'-' | b'0'..=b'9' => self.num(),
            _ => Err(format!("unexpected byte '{}' at {}", b as char, self.pos)),
        }
    }

    fn expect(&mut self, tok: &[u8]) -> Result<(), String> {
        if self.bytes[self.pos..].starts_with(tok) {
            self.pos += tok.len();
            Ok(())
        } else {
            Err(format!("expected token at {}", self.pos))
        }
    }

    fn str_lit(&mut self) -> Result<String, String> {
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                let esc = *self.bytes.get(self.pos).ok_or("unterminated escape")?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0c'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let hex = std::str::from_utf8(
                            self.bytes
                                .get(self.pos..self.pos + 4)
                                .ok_or("bad unicode escape")?,
                        )
                        .map_err(|e| e.to_string())?;
                        self.pos += 4;
                        let code = u32::from_str_radix(hex, 16).map_err(|e| e.to_string())?;
                        out.push(char::from_u32(code).ok_or("invalid codepoint")?);
                    }
                    other => return Err(format!("unknown escape \\{}", other as char)),
                }
            } else {
                let start = self.pos - 1;
                while self.pos < self.bytes.len()
                    && self.bytes[self.pos] >= 0x80
                    && (self.bytes[self.pos] & 0xC0) == 0x80
                {
                    self.pos += 1;
                }
                let s =
                    std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| e.to_string())?;
                out.push_str(s);
            }
        }
        Err("unterminated string".to_string())
    }

    fn num(&mut self) -> Result<JsonVal, String> {
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos].is_ascii_digit()
                || matches!(self.bytes[self.pos], b'.' | b'e' | b'E' | b'+' | b'-'))
        {
            if matches!(self.bytes[self.pos], b'+' | b'-')
                && !matches!(self.bytes[self.pos - 1], b'e' | b'E')
            {
                break;
            }
            self.pos += 1;
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| e.to_string())?;
        let n = s.parse::<f64>().map_err(|e| e.to_string())?;
        Ok(JsonVal::Num(n))
    }

    fn arr(&mut self) -> Result<JsonVal, String> {
        self.pos += 1;
        let mut out = Vec::new();
        loop {
            self.ws();
            if self.bytes.get(self.pos) == Some(&b']') {
                self.pos += 1;
                return Ok(JsonVal::Arr(out));
            }
            out.push(self.val()?);
            self.ws();
            match self.bytes.get(self.pos) {
                Some(&b',') => self.pos += 1,
                Some(&b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Arr(out));
                }
                _ => return Err(format!("expected ',' or ']' at {}", self.pos)),
            }
        }
    }

    fn obj(&mut self) -> Result<JsonVal, String> {
        self.pos += 1;
        let mut out = BTreeMap::new();
        loop {
            self.ws();
            if self.bytes.get(self.pos) == Some(&b'}') {
                self.pos += 1;
                return Ok(JsonVal::Obj(out));
            }
            if self.bytes.get(self.pos) != Some(&b'"') {
                return Err(format!("expected string key at {}", self.pos));
            }
            let k = self.str_lit()?;
            self.ws();
            if self.bytes.get(self.pos) != Some(&b':') {
                return Err(format!("expected ':' at {}", self.pos));
            }
            self.pos += 1;
            let v = self.val()?;
            out.insert(k, v);
            self.ws();
            match self.bytes.get(self.pos) {
                Some(&b',') => self.pos += 1,
                Some(&b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Obj(out));
                }
                _ => return Err(format!("expected ',' or '}}' at {}", self.pos)),
            }
        }
    }
}

fn expected_approx_octaves(centroid_erb: f64, spread_erb: f64) -> f64 {
    if !centroid_erb.is_finite() || !spread_erb.is_finite() || spread_erb <= 0.0 {
        return 0.0;
    }
    if centroid_erb > 0.5 {
        let lo = hz_from_erb((centroid_erb - 0.5 * spread_erb).max(0.0)).max(20.0);
        let hi = hz_from_erb(centroid_erb + 0.5 * spread_erb);
        if hi.is_finite() && lo.is_finite() && hi > lo {
            (hi / lo).log2().max(0.0)
        } else {
            0.0
        }
    } else {
        (spread_erb / 3.5).max(0.0)
    }
}

fn spread_label(spread_erb: f64) -> &'static str {
    if spread_erb < 2.5 {
        "Focused"
    } else if spread_erb < 6.0 {
        "Balanced"
    } else {
        "Wide"
    }
}

#[test]
fn cli_round17_analyze_and_inspect_ir_print_octave_spread_and_preserve_json() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r17_octave_spread");
    let ir_path = tmp.0.join("corner1.swir");

    // 1. Run `analyze --json --export-ir` to capture exact telemetry values and IR file.
    let json_out = Command::new(&bin)
        .args([
            "analyze",
            "demo:corner1",
            "--max-seconds",
            "0.25",
            "--export-ir",
            ir_path.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        json_out.status.success(),
        "analyze --json failed: {}",
        String::from_utf8_lossy(&json_out.stderr)
    );
    let parsed = MiniJson::parse(String::from_utf8_lossy(&json_out.stdout).trim()).unwrap();

    let pcm_profile = parsed.get("profile").expect("profile in analyze --json");
    let pcm_centroid = pcm_profile
        .get("mean_erb_centroid")
        .and_then(JsonVal::as_f64)
        .expect("profile.mean_erb_centroid");
    let pcm_spread = pcm_profile
        .get("spectral_spread_erb")
        .and_then(JsonVal::as_f64)
        .expect("profile.spectral_spread_erb");
    let expected_analyze_frag = format!(
        "~{:.1} oct · {} ({:.2} ERB)",
        expected_approx_octaves(pcm_centroid, pcm_spread),
        spread_label(pcm_spread),
        pcm_spread
    );

    let ir_profile = parsed
        .get("ir_profile")
        .expect("ir_profile in analyze --json");
    let ir_centroid = ir_profile
        .get("mean_erb_centroid")
        .and_then(JsonVal::as_f64)
        .expect("ir_profile.mean_erb_centroid");
    let ir_spread = ir_profile
        .get("spectral_spread_erb")
        .and_then(JsonVal::as_f64)
        .expect("ir_profile.spectral_spread_erb");
    let expected_ir_frag = format!(
        "~{:.1} oct · {} ({:.2} ERB)",
        expected_approx_octaves(ir_centroid, ir_spread),
        spread_label(ir_spread),
        ir_spread
    );

    // 2. Verify `analyze` human text output prints `~<N.N> oct · <Focused|Balanced|Wide> (<X.XX> ERB)`.
    let analyze_txt_out = Command::new(&bin)
        .args(["analyze", "demo:corner1", "--max-seconds", "0.25"])
        .output()
        .unwrap();
    assert!(
        analyze_txt_out.status.success(),
        "analyze text failed: {}",
        String::from_utf8_lossy(&analyze_txt_out.stderr)
    );
    let analyze_txt = String::from_utf8_lossy(&analyze_txt_out.stdout);
    let analyze_bc_line = analyze_txt
        .lines()
        .find(|l| l.starts_with("Brightness Center:"))
        .expect("Brightness Center line in analyze output");
    assert!(
        analyze_bc_line.contains(&expected_analyze_frag),
        "expected '{expected_analyze_frag}' in analyze Brightness Center line, got:\n{analyze_bc_line}"
    );
    assert!(
        !analyze_bc_line.contains("spread "),
        "analyze Brightness Center must no longer print raw 'spread ... ERB': {analyze_bc_line}"
    );

    // 3. Verify `inspect-ir` human text output and JSON `spectral_spread_erb`.
    let inspect_txt_out = Command::new(&bin)
        .args(["inspect-ir", ir_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        inspect_txt_out.status.success(),
        "inspect-ir text failed: {}",
        String::from_utf8_lossy(&inspect_txt_out.stderr)
    );
    let inspect_txt = String::from_utf8_lossy(&inspect_txt_out.stdout);
    let inspect_bc_line = inspect_txt
        .lines()
        .find(|l| l.starts_with("Brightness Center:"))
        .expect("Brightness Center line in inspect-ir output");
    assert!(
        inspect_bc_line.contains(&expected_ir_frag),
        "expected '{expected_ir_frag}' in inspect-ir Brightness Center line, got:\n{inspect_bc_line}"
    );

    let inspect_json_out = Command::new(&bin)
        .args(["inspect-ir", ir_path.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(inspect_json_out.status.success());
    let inspect_parsed =
        MiniJson::parse(String::from_utf8_lossy(&inspect_json_out.stdout).trim()).unwrap();
    let inspect_spread = inspect_parsed
        .get("profile")
        .and_then(|p| p.get("spectral_spread_erb"))
        .and_then(JsonVal::as_f64)
        .expect("inspect-ir JSON profile.spectral_spread_erb preserved");
    assert!((inspect_spread - ir_spread).abs() < 1e-6);
}

#[test]
fn cli_round17_stems_rejects_chimera_patches_and_accepts_single_null_chimera() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r17_stems_patch");
    let out_dir = tmp.0.join("stems");
    fs::create_dir_all(&out_dir).unwrap();

    // Reject both "mode": "chimera" and non-null "chimera" graft settings (and "recipe") with exit code 2.
    let reject_cases = [
        (
            "mode_chimera.json",
            r#"{"schema_version":1,"mode":"chimera","params":{"output_gain_db":0.0},"chimera":null}"#,
        ),
        (
            "non_null_chimera.json",
            r#"{"schema_version":1,"mode":"single","params":{"output_gain_db":0.0},"chimera":{"alignment":"loop","body_from_donor":0.5,"drift_from_donor":0.0,"transients_from_donor":0.0,"dust_from_donor":0.0}}"#,
        ),
        (
            "recipe_field.json",
            r#"{"schema_version":1,"recipe":"body_x_drum_hits","params":{"output_gain_db":0.0}}"#,
        ),
    ];

    for (fname, json_body) in reject_cases {
        let patch_path = tmp.0.join(fname);
        fs::write(&patch_path, json_body).unwrap();
        let out = Command::new(&bin)
            .args([
                "stems",
                "demo:corner1",
                "--max-seconds",
                "0.1",
                "--out-dir",
                out_dir.to_str().unwrap(),
                "--params-json",
                patch_path.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(2),
            "{fname} should exit with code 2 in stems --params-json, got {:?}\nstderr: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("sacredwaves chimera"),
            "{fname} error must mention 'sacredwaves chimera', got:\n{stderr}"
        );
    }

    // Succeed cleanly for {"mode": "single", "chimera": null}.
    let single_patch = tmp.0.join("single_patch.json");
    fs::write(
        &single_patch,
        r#"{"schema_version":1,"mode":"single","params":{"output_gain_db":-1.5},"chimera":null}"#,
    )
    .unwrap();
    let ok_out = Command::new(&bin)
        .args([
            "stems",
            "demo:corner1",
            "--max-seconds",
            "0.1",
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--params-json",
            single_patch.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        ok_out.status.success(),
        "stems --params-json with single mode + chimera:null failed: {}",
        String::from_utf8_lossy(&ok_out.stderr)
    );
}

#[test]
fn cli_round17_presets_recipe_typo_and_prefix_flag_suggestions() {
    let bin = sacredwaves_bin();

    // 1. `presets body_x_drum_hit` (without `--recipes`) exits 2 and suggests `body_x_drum_hits`.
    let recipe_typo = Command::new(&bin)
        .args(["presets", "body_x_drum_hit"])
        .output()
        .unwrap();
    assert_eq!(recipe_typo.status.code(), Some(2));
    let recipe_typo_err = String::from_utf8_lossy(&recipe_typo.stderr);
    assert!(
        recipe_typo_err.contains("did you mean 'body_x_drum_hits'?"),
        "expected recipe suggestion 'body_x_drum_hits', got:\n{recipe_typo_err}"
    );

    // 2. `presets unknown_slug` exits 2 and does not emit bogus suggestion.
    let bogus_preset = Command::new(&bin)
        .args(["presets", "unknown_slug"])
        .output()
        .unwrap();
    assert_eq!(bogus_preset.status.code(), Some(2));
    let bogus_preset_err = String::from_utf8_lossy(&bogus_preset.stderr);
    assert!(
        !bogus_preset_err.contains("did you mean"),
        "presets unknown_slug must not suggest bogus candidates, got:\n{bogus_preset_err}"
    );

    // 3. Unknown prefix flag `--disp` on `sculpt` exits 2 and suggests `--dispersion`.
    let disp_out = Command::new(&bin)
        .args(["sculpt", "demo:corner1", "--disp"])
        .output()
        .unwrap();
    assert_eq!(disp_out.status.code(), Some(2));
    let disp_err = String::from_utf8_lossy(&disp_out.stderr);
    assert!(
        disp_err.contains("did you mean '--dispersion'?"),
        "expected '--dispersion' suggestion for --disp, got:\n{disp_err}"
    );

    // 4. `--foo` and `--ab` do not match `--dispersion`, and unrelated `--xyz` emits no suggestion.
    for bad_flag in ["--foo", "--ab"] {
        let out = Command::new(&bin)
            .args(["sculpt", "demo:corner1", bad_flag])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2));
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            !err.contains("--dispersion"),
            "{bad_flag} must not match --dispersion, got:\n{err}"
        );
    }
    let xyz_out = Command::new(&bin)
        .args(["sculpt", "demo:corner1", "--xyz"])
        .output()
        .unwrap();
    assert_eq!(xyz_out.status.code(), Some(2));
    let xyz_err = String::from_utf8_lossy(&xyz_out.stderr);
    assert!(
        !xyz_err.contains("did you mean"),
        "--xyz must not emit a bogus suggestion, got:\n{xyz_err}"
    );
}

#[test]
fn cli_round17_presets_full_quiet_suppresses_key_legend_only_when_quiet() {
    let bin = sacredwaves_bin();

    let cases: [(&[&str], &[&str], bool); 6] = [
        (
            &["presets", "--full", "-q"],
            &["SLUG", "01_unedited_rebuild"],
            false,
        ),
        (
            &["presets", "--recipes", "--full", "-q"],
            &["RECIPE", "body_x_drum_hits"],
            false,
        ),
        (
            &["presets", "--all", "--full", "-q"],
            &["SLUG", "01_unedited_rebuild", "RECIPE", "body_x_drum_hits"],
            false,
        ),
        (
            &["presets", "--full"],
            &["SLUG", "01_unedited_rebuild"],
            true,
        ),
        (
            &["presets", "--recipes", "--full"],
            &["RECIPE", "body_x_drum_hits"],
            true,
        ),
        (
            &["presets", "--all", "--full"],
            &["SLUG", "01_unedited_rebuild", "RECIPE", "body_x_drum_hits"],
            true,
        ),
    ];

    for (args, expected_rows, expect_key) in cases {
        let out = Command::new(&bin).args(args).output().unwrap();
        assert!(
            out.status.success(),
            "command {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        for row_tok in expected_rows {
            assert!(
                stdout.contains(row_tok),
                "{:?} missing expected table row/header '{row_tok}'",
                args
            );
        }
        let has_key = stdout.lines().any(|l| l.starts_with("Key: "));
        assert_eq!(
            has_key, expect_key,
            "{:?} Key: legend presence mismatch (expected {expect_key}, got {has_key})",
            args
        );
    }
}

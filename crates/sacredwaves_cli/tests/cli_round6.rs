//! Black-box CLI Round 6 acceptance tests exercising pipes, presets, mutations, warnings, wording, and AAC fixtures.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_sacredwaves")
}

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "{prefix}_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Debug)]
enum JsonVal {
    Null,
    Bool,
    Num(f64),
    Str,
    Arr,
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
                Ok(JsonVal::Bool)
            }
            b'f' => {
                self.expect(b"false")?;
                Ok(JsonVal::Bool)
            }
            b'"' => {
                self.str_lit()?;
                Ok(JsonVal::Str)
            }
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
        while self
            .bytes
            .get(self.pos)
            .is_some_and(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'))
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
        loop {
            self.ws();
            if self.bytes.get(self.pos) == Some(&b']') {
                self.pos += 1;
                return Ok(JsonVal::Arr);
            }
            self.val()?;
            self.ws();
            match self.bytes.get(self.pos) {
                Some(&b',') => self.pos += 1,
                Some(&b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Arr);
                }
                _ => return Err(format!("expected ',' or ']' at {}", self.pos)),
            }
        }
    }

    fn obj(&mut self) -> Result<JsonVal, String> {
        self.pos += 1;
        let mut map = BTreeMap::new();
        loop {
            self.ws();
            if self.bytes.get(self.pos) == Some(&b'}') {
                self.pos += 1;
                return Ok(JsonVal::Obj(map));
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
            map.insert(k, v);
            self.ws();
            match self.bytes.get(self.pos) {
                Some(&b',') => self.pos += 1,
                Some(&b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Obj(map));
                }
                _ => return Err(format!("expected ',' or '}}' at {}", self.pos)),
            }
        }
    }
}

fn run_cli_with_stdin(args: &[&str], stdin_bytes: &[u8]) -> std::process::Output {
    let mut child = Command::new(bin())
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn sacredwaves");
    if let Some(mut sin) = child.stdin.take() {
        sin.write_all(stdin_bytes).unwrap();
    }
    child.wait_with_output().unwrap()
}

#[test]
fn cli_write_patch_stdout_and_sculpt_json_pipe_succeed_without_quiet() {
    let tmp = TempDirGuard::new("sacredwaves_cli_r6_pipes");
    let a_wav = tmp.0.join("a.wav");
    let b_wav = tmp.0.join("b.wav");
    let c_wav = tmp.0.join("c.wav");

    // 1. sculpt --write-patch - -o a.wav | sculpt --params-json - -o b.wav (without -q)
    let out1 = Command::new(bin())
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.25",
            "--preset",
            "09_dusty_lofi_cassette",
            "--write-patch",
            "-",
            "-o",
            a_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out1.status.success(),
        "step 1 failed: {}",
        String::from_utf8_lossy(&out1.stderr)
    );
    let patch_stdout = String::from_utf8(out1.stdout).unwrap();
    assert!(
        MiniJson::parse(patch_stdout.trim()).is_ok(),
        "expected pure JSON on stdout from --write-patch -, got:\n{patch_stdout}"
    );
    assert!(a_wav.is_file());

    let out2 = run_cli_with_stdin(
        &[
            "sculpt",
            "demo:corner2",
            "--max-seconds",
            "0.25",
            "--params-json",
            "-",
            "-o",
            b_wav.to_str().unwrap(),
        ],
        patch_stdout.as_bytes(),
    );
    assert!(
        out2.status.success(),
        "piping --write-patch - into --params-json - failed: {}",
        String::from_utf8_lossy(&out2.stderr)
    );
    assert!(b_wav.is_file());

    // 2. sculpt --json piped into sculpt --params-json -
    let out_json = Command::new(bin())
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.25",
            "--preset",
            "02_inharmonic_glass_bell",
            "--json",
            "-o",
            c_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out_json.status.success(),
        "sculpt --json failed: {}",
        String::from_utf8_lossy(&out_json.stderr)
    );

    let d_wav = tmp.0.join("d.wav");
    let out_pipe_json = run_cli_with_stdin(
        &[
            "sculpt",
            "demo:corner2",
            "--max-seconds",
            "0.25",
            "--params-json",
            "-",
            "-o",
            d_wav.to_str().unwrap(),
        ],
        &out_json.stdout,
    );
    assert!(
        out_pipe_json.status.success(),
        "piping sculpt --json into --params-json - failed: {}",
        String::from_utf8_lossy(&out_pipe_json.stderr)
    );
    assert!(d_wav.is_file());
}

#[test]
fn cli_four_direction_json_merge_parity_over_preset_07() {
    struct ParityCase {
        patch: &'static str,
        macro_key: &'static str,
        macro_expected: f64,
        psycho_key: &'static str,
        psycho_expected: f64,
    }

    let tmp = TempDirGuard::new("sacredwaves_cli_r6_parity");
    let out_wav = tmp.0.join("p.wav");

    let cases = [
        ParityCase {
            patch: r#"{"psycho":{"sub_clean_strength":0}}"#,
            macro_key: "sub_lock",
            macro_expected: 0.0,
            psycho_key: "sub_clean_strength",
            psycho_expected: 0.0,
        },
        ParityCase {
            patch: r#"{"macros":{"sub_lock":0},"psycho":{"sub_clean_strength":1}}"#,
            macro_key: "sub_lock",
            macro_expected: 0.0,
            psycho_key: "sub_clean_strength",
            psycho_expected: 0.0,
        },
        ParityCase {
            patch: r#"{"psycho":{"dissonance_gravity":-0.6}}"#,
            macro_key: "blend_clash",
            macro_expected: -0.6,
            psycho_key: "dissonance_gravity",
            psycho_expected: -0.6,
        },
        ParityCase {
            patch: r#"{"macros":{"blend_clash":-0.8},"psycho":{"dissonance_gravity":0.75}}"#,
            macro_key: "blend_clash",
            macro_expected: -0.8,
            psycho_key: "dissonance_gravity",
            psycho_expected: -0.8,
        },
    ];

    for (idx, c) in cases.iter().enumerate() {
        let out = run_cli_with_stdin(
            &[
                "sculpt",
                "demo:corner4",
                "--max-seconds",
                "0.2",
                "--preset",
                "07_psycho_dissonance_sublock",
                "--params-json",
                "-",
                "--write-patch",
                "-",
                "-o",
                out_wav.to_str().unwrap(),
            ],
            c.patch.as_bytes(),
        );
        assert!(
            out.status.success(),
            "case {idx} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8(out.stdout).unwrap();
        let parsed = MiniJson::parse(stdout.trim()).unwrap();
        let params_obj = parsed.get("params").unwrap_or(&parsed);
        let m_got = params_obj
            .get("macros")
            .and_then(|m| m.get(c.macro_key))
            .and_then(JsonVal::as_f64)
            .unwrap();
        let p_got = params_obj
            .get("psycho")
            .and_then(|p| p.get(c.psycho_key))
            .and_then(JsonVal::as_f64)
            .unwrap();
        assert!(
            (m_got - c.macro_expected).abs() < 1e-9 && (p_got - c.psycho_expected).abs() < 1e-9,
            "case {idx}: expected {}={}, {}={}, got {m_got}, {p_got}",
            c.macro_key,
            c.macro_expected,
            c.psycho_key,
            c.psycho_expected
        );
    }
}

#[test]
fn cli_presets_recipes_guard_full_tables_mutate_warnings_and_wording() {
    // 1. presets 01_unedited_rebuild --recipes exits 2
    let bad_rec = Command::new(bin())
        .args(["presets", "01_unedited_rebuild", "--recipes"])
        .output()
        .unwrap();
    assert_eq!(bad_rec.status.code(), Some(2));

    // 2. presets --full shows FRAC / DISS / MFND; presets --all --full includes recipes table
    let full = Command::new(bin())
        .args(["presets", "--full"])
        .output()
        .unwrap();
    assert!(full.status.success());
    let full_str = String::from_utf8_lossy(&full.stdout);
    assert!(full_str.contains("FRAC"), "missing FRAC in presets --full");
    assert!(full_str.contains("DISS"), "missing DISS in presets --full");
    assert!(full_str.contains("MFND"), "missing MFND in presets --full");

    let all_full = Command::new(bin())
        .args(["presets", "--all", "--full"])
        .output()
        .unwrap();
    assert!(all_full.status.success());
    let all_full_str = String::from_utf8_lossy(&all_full.stdout);
    assert!(all_full_str.contains("RECIPE"));
    assert!(all_full_str.contains("body_x_drum_hits"));

    // 3. sculpt --mutate 0.5 --mutate-all --write-patch - never sets both pitch representations non-zero
    let tmp = TempDirGuard::new("sacredwaves_cli_r6_mutate");
    let mut_wav = tmp.0.join("mut.wav");
    for seed in ["1", "42", "999"] {
        let out_def = Command::new(bin())
            .args([
                "sculpt",
                "demo:corner1",
                "--max-seconds",
                "0.15",
                "--mutate",
                "0.5",
                "--mutate-all",
                "--seed",
                seed,
                "--write-patch",
                "-",
                "-o",
                mut_wav.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(out_def.status.success());
        let j = MiniJson::parse(String::from_utf8_lossy(&out_def.stdout).trim()).unwrap();
        let j_params = j.get("params").unwrap_or(&j);
        let erb = j_params
            .get("macros")
            .and_then(|m| m.get("pitch_shift_erb"))
            .and_then(JsonVal::as_f64)
            .unwrap();
        let st = j_params
            .get("macros")
            .and_then(|m| m.get("pitch_shift_semitones"))
            .and_then(JsonVal::as_f64)
            .unwrap();
        assert!(
            !(erb.abs() > 1e-12 && st.abs() > 1e-12),
            "seed {seed}: both pitch_shift_erb ({erb}) and pitch_shift_semitones ({st}) mutated"
        );

        let out_erb = Command::new(bin())
            .args([
                "sculpt",
                "demo:corner1",
                "--max-seconds",
                "0.15",
                "--pitch-erb",
                "2.0",
                "--mutate",
                "0.5",
                "--mutate-all",
                "--seed",
                seed,
                "--write-patch",
                "-",
                "-o",
                mut_wav.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(out_erb.status.success());
        let j2 = MiniJson::parse(String::from_utf8_lossy(&out_erb.stdout).trim()).unwrap();
        let j2_params = j2.get("params").unwrap_or(&j2);
        let erb2 = j2_params
            .get("macros")
            .and_then(|m| m.get("pitch_shift_erb"))
            .and_then(JsonVal::as_f64)
            .unwrap();
        let st2 = j2_params
            .get("macros")
            .and_then(|m| m.get("pitch_shift_semitones"))
            .and_then(JsonVal::as_f64)
            .unwrap();
        assert!(
            erb2.abs() > 1e-12 && st2.abs() <= 1e-12,
            "seed {seed} starting with pitch-erb: got erb={erb2}, st={st2}"
        );
    }

    // 4. sculpt --fracture 1.5 warning does NOT say "without --extreme"
    let frac_wav = tmp.0.join("frac.wav");
    let frac_out = Command::new(bin())
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.15",
            "--fracture",
            "1.5",
            "-o",
            frac_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(frac_out.status.success());
    let frac_err = String::from_utf8_lossy(&frac_out.stderr);
    assert!(
        frac_err.contains("fixed bounds") && !frac_err.contains("without --extreme"),
        "unexpected fracture warning: {frac_err}"
    );

    // 5. presets 07 shows updated musician-friendly title, presets 03 emits --warmth-bias (not --asymmetry),
    //    plus P02/P04 wording in help chimera/sculpt & analyze
    let p7_out = Command::new(bin())
        .args(["presets", "07_psycho_dissonance_sublock"])
        .output()
        .unwrap();
    assert!(p7_out.status.success());
    let p7_str = String::from_utf8_lossy(&p7_out.stdout);
    assert!(
        p7_str.contains("Chord Smooth/Grit + Sub-Bass Lock"),
        "got:\n{p7_str}"
    );

    let p3_out = Command::new(bin())
        .args(["presets", "03_per_layer_squeeze_warmth"])
        .output()
        .unwrap();
    assert!(p3_out.status.success());
    let p3_str = String::from_utf8_lossy(&p3_out.stdout);
    assert!(p3_str.contains("--warmth-bias"), "got:\n{p3_str}");
    assert!(!p3_str.contains("--asymmetry"), "got:\n{p3_str}");

    let help_chim = Command::new(bin())
        .args(["help", "chimera"])
        .output()
        .unwrap();
    assert!(help_chim.status.success());
    let hc_str = String::from_utf8_lossy(&help_chim.stdout);
    assert!(hc_str.contains("(shapes active Host tones)"));
    assert!(!hc_str.contains("1D optimal transport"));

    let help_sculpt = Command::new(bin())
        .args(["help", "sculpt"])
        .output()
        .unwrap();
    assert!(help_sculpt.status.success());
    let hs_str = String::from_utf8_lossy(&help_sculpt.stdout);
    assert!(hs_str.contains("(Chord Clarity & Sub-Bass)"));
    assert!(hs_str.contains("(Punch, Squeeze & Tape/Tube Warmth)"));

    let ana_out = Command::new(bin())
        .args(["analyze", "demo:corner1", "--max-seconds", "0.2"])
        .output()
        .unwrap();
    assert!(ana_out.status.success());
    let ana_str = String::from_utf8_lossy(&ana_out.stdout);
    assert!(
        ana_str.contains("[inner-ear critical band]"),
        "got:\n{ana_str}"
    );
    assert!(
        ana_str.contains("L/R stereo match: +1 mono .. 0 wide"),
        "got:\n{ana_str}"
    );
}

fn create_real_aac_file(wav_src: &Path, aac_dst: &Path) -> bool {
    if Path::new("/usr/bin/afconvert").exists() {
        if let Ok(out) = Command::new("/usr/bin/afconvert")
            .args(["-f", "adts", "-d", "aac"])
            .arg(wav_src)
            .arg(aac_dst)
            .output()
        {
            if out.status.success() && aac_dst.is_file() {
                return true;
            }
        }
    }
    if let Ok(out) = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-i"])
        .arg(wav_src)
        .args(["-c:a", "aac"])
        .arg(aac_dst)
        .output()
    {
        if out.status.success() && aac_dst.is_file() {
            return true;
        }
    }
    false
}

#[test]
fn cli_torture_suite_accepts_fixtures_dir_with_aac() {
    let tmp = TempDirGuard::new("sacredwaves_cli_r6_aac");
    let fix_dir = tmp.0.join("fixtures");
    let out_dir = tmp.0.join("torture_out");
    fs::create_dir_all(&fix_dir).unwrap();

    let src_wav = tmp.0.join("seed.wav");
    let wav_res = Command::new(bin())
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.25",
            "-o",
            src_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(wav_res.status.success());

    let aac_path = fix_dir.join("corner1_percussive.aac");
    assert!(
        create_real_aac_file(&src_wav, &aac_path),
        "failed to synthesize .aac fixture via afconvert/ffmpeg"
    );

    let ts = Command::new(bin())
        .args([
            "torture-suite",
            "--fixtures-dir",
            fix_dir.to_str().unwrap(),
            "--max-seconds",
            "0.25",
            "--out",
            out_dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        ts.status.success(),
        "torture-suite --fixtures-dir with .aac failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&ts.stdout),
        String::from_utf8_lossy(&ts.stderr)
    );
    let ts_stdout = String::from_utf8_lossy(&ts.stdout);
    assert!(
        ts_stdout.contains("corner1_percussive.aac"),
        "expected .aac fixture in torture-suite JSON output, got:\n{ts_stdout}"
    );
}

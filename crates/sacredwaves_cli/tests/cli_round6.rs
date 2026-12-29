//! Black-box CLI Round 6 acceptance tests exercising pipes, presets, mutations, warnings, wording, and AAC fixtures.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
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
        assert!(
            params_obj
                .get("macros")
                .and_then(|m| m.get(c.macro_key))
                .is_none(),
            "case {idx}: canonical --write-patch must omit deprecated mirror macros.{}",
            c.macro_key
        );
        let p_got = params_obj
            .get("psycho")
            .and_then(|p| p.get(c.psycho_key))
            .and_then(JsonVal::as_f64)
            .unwrap();
        assert!(
            (p_got - c.psycho_expected).abs() < 1e-9,
            "case {idx}: expected {}={}, got {p_got}",
            c.psycho_key,
            c.psycho_expected
        );
        let (reloaded, _) = sacredwaves_core::presets::parse_sculpt_patch_json(&stdout).unwrap();
        let (m_reloaded, p_reloaded) = match c.macro_key {
            "sub_lock" => (reloaded.macros.sub_lock, reloaded.psycho.sub_clean_strength),
            "blend_clash" => (
                reloaded.macros.blend_clash,
                reloaded.psycho.dissonance_gravity,
            ),
            other => panic!("unexpected macro_key {other}"),
        };
        assert!(
            (m_reloaded - c.macro_expected).abs() < 1e-9
                && (p_reloaded - c.psycho_expected).abs() < 1e-9,
            "case {idx}: parse_sculpt_patch_json expected {}={}, {}={}, got {m_reloaded}, {p_reloaded}",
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

    // 2. presets --full shows FRAC / BLEND / GRIT / MFND; presets --all --full includes recipes table
    let full = Command::new(bin())
        .args(["presets", "--full"])
        .output()
        .unwrap();
    assert!(full.status.success());
    let full_str = String::from_utf8_lossy(&full.stdout);
    assert!(full_str.contains("FRAC"), "missing FRAC in presets --full");
    assert!(
        full_str.contains("BLEND"),
        "missing BLEND in presets --full"
    );
    assert!(full_str.contains("GRIT"), "missing GRIT in presets --full");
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
    assert!(hs_str.contains("STAGE 3: CHORD CLARITY & SUB-BASS [Design Phase 3]:"));
    assert!(hs_str.contains("STAGE 4: SQUEEZE, WARMTH & LO-FI GRIT [Design Phase 2]:"));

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

/// Minimal 9-frame (9216 samples at 44.1 kHz stereo) valid non-silent AAC-LC ADTS fixture.
const TINY_ADTS_AAC: &[u8] = &[
    0xff, 0xf9, 0x50, 0xa0, 0x01, 0xa0, 0x00, 0x21, 0x00, 0x03, 0x40, 0x68, 0x1c, 0xff, 0xf9, 0x50,
    0xa0, 0x2d, 0x00, 0x00, 0x21, 0x0c, 0x0f, 0x93, 0xff, 0xff, 0xff, 0xff, 0xfc, 0x15, 0xbe, 0x08,
    0x84, 0x0c, 0xbf, 0xc7, 0xaf, 0xad, 0xdf, 0xb6, 0x46, 0x7b, 0xa8, 0x18, 0x17, 0x2a, 0xef, 0x4d,
    0x4f, 0x21, 0xef, 0x01, 0x12, 0x54, 0x92, 0x76, 0xb9, 0x31, 0x2f, 0x4b, 0xff, 0x12, 0x42, 0x3f,
    0xd2, 0x5b, 0xf2, 0x70, 0x4f, 0xfa, 0x4e, 0x7f, 0x91, 0xc0, 0x9f, 0xf9, 0x92, 0x7f, 0xc2, 0x92,
    0x4b, 0xfd, 0x34, 0xbf, 0xc8, 0x30, 0x87, 0xf8, 0x37, 0xff, 0x86, 0x61, 0x3f, 0xc3, 0xd7, 0xf2,
    0x84, 0x27, 0xfd, 0x79, 0x7f, 0xb5, 0xd9, 0x3f, 0xed, 0xab, 0xf7, 0xac, 0x87, 0xf1, 0xe7, 0xfe,
    0x80, 0x24, 0x7f, 0xb1, 0xbf, 0xf1, 0x61, 0x27, 0xfe, 0x59, 0x6f, 0xee, 0x12, 0x43, 0xed, 0x67,
    0xe0, 0x60, 0x8b, 0xf8, 0x79, 0x0f, 0xa1, 0x3f, 0x29, 0x49, 0xfc, 0x7e, 0xfc, 0x0f, 0x12, 0xf9,
    0x51, 0xf8, 0xf2, 0x21, 0xf7, 0x7b, 0x88, 0x12, 0xc7, 0x77, 0xb2, 0x3a, 0x6f, 0x48, 0x13, 0xf6,
    0xde, 0xc0, 0x87, 0x9c, 0x7c, 0xca, 0x45, 0x76, 0xaa, 0x78, 0x84, 0xe6, 0x5e, 0xc1, 0xb1, 0x36,
    0x63, 0x73, 0xb8, 0xaa, 0xe9, 0x8f, 0x04, 0x07, 0x4e, 0xff, 0x2d, 0x5b, 0x4b, 0x6a, 0x1e, 0xc3,
    0x9b, 0x01, 0xb8, 0xfc, 0xf8, 0xda, 0xc0, 0xa7, 0x57, 0xa4, 0xb5, 0xaf, 0x46, 0x76, 0x66, 0x38,
    0x0b, 0xa8, 0x96, 0xfc, 0x1d, 0xff, 0x1c, 0x4b, 0xf9, 0xc3, 0xc1, 0x99, 0xd2, 0xb6, 0x64, 0xa9,
    0x30, 0x89, 0xb6, 0xb1, 0x10, 0x61, 0xc7, 0xd7, 0xeb, 0xaf, 0x83, 0xf8, 0x9f, 0x7f, 0xce, 0xe7,
    0x72, 0x68, 0x2e, 0x56, 0x5c, 0x9a, 0x64, 0x01, 0xfe, 0x02, 0x24, 0x50, 0xb9, 0x39, 0x18, 0x09,
    0x49, 0x68, 0x62, 0xe7, 0x5e, 0x84, 0x4b, 0xc8, 0x7e, 0x2d, 0x21, 0xf4, 0xc7, 0xe8, 0x81, 0x3f,
    0xe9, 0xd7, 0xfd, 0xda, 0xc9, 0x7e, 0x95, 0xbe, 0x23, 0x93, 0xf1, 0xdf, 0xe1, 0x08, 0x87, 0xe0,
    0x1b, 0xfb, 0x46, 0x10, 0xfd, 0x25, 0xfa, 0x94, 0x87, 0xf5, 0x98, 0xfe, 0xa2, 0x64, 0x3f, 0x70,
    0x9f, 0xe1, 0xe8, 0x21, 0xfe, 0x76, 0xcf, 0xf2, 0xd2, 0x10, 0xfe, 0xf5, 0xbf, 0x7e, 0x49, 0xfe,
    0x52, 0xff, 0x15, 0x24, 0x7d, 0x19, 0xf5, 0x74, 0x9f, 0xc6, 0x7e, 0xa8, 0x4d, 0x2a, 0x20, 0x0a,
    0xe4, 0x30, 0x70, 0x89, 0xce, 0xc0, 0x12, 0x09, 0xea, 0x50, 0xce, 0x85, 0xba, 0x4d, 0xd7, 0x74,
    0xc2, 0x28, 0xd3, 0xcb, 0x78, 0xad, 0xc8, 0xa2, 0x84, 0xd5, 0x4e, 0xf4, 0x4a, 0xda, 0x41, 0xf3,
    0x5d, 0x9a, 0x9a, 0x49, 0xb8, 0xff, 0xf9, 0x50, 0xa0, 0x17, 0x60, 0x00, 0x21, 0x0c, 0x0f, 0x90,
    0x33, 0xff, 0xff, 0xff, 0xfc, 0xa5, 0x9e, 0x0a, 0xc7, 0x43, 0x05, 0xde, 0xb1, 0x9e, 0xd7, 0x73,
    0xcf, 0x1a, 0x3d, 0xac, 0xbd, 0xf4, 0x61, 0x72, 0xaa, 0x05, 0x10, 0xe1, 0x0f, 0x1f, 0x3a, 0xb3,
    0xea, 0x0c, 0xf5, 0x51, 0xe3, 0x89, 0x62, 0xd3, 0xa3, 0xe3, 0x4b, 0xff, 0xf0, 0x48, 0x72, 0xa7,
    0xd8, 0xa8, 0xd8, 0xdc, 0xfa, 0xcc, 0x5a, 0xa5, 0xc9, 0xad, 0xf6, 0x82, 0xde, 0x6f, 0xb4, 0x4c,
    0x7d, 0x6f, 0x81, 0x38, 0xd2, 0x84, 0x38, 0xe3, 0x76, 0xaf, 0x06, 0xb7, 0x56, 0x20, 0x52, 0x31,
    0xa4, 0x81, 0x7c, 0xf2, 0x42, 0xd1, 0x24, 0x09, 0x5f, 0x44, 0xc1, 0xd9, 0x8c, 0xd9, 0x26, 0x39,
    0x59, 0xaa, 0xc7, 0xab, 0x2f, 0x05, 0xda, 0xee, 0xb5, 0xae, 0x7c, 0x49, 0x65, 0x61, 0xa2, 0x80,
    0x42, 0x10, 0xb8, 0xaf, 0x26, 0x33, 0x5f, 0xbb, 0xf0, 0xe6, 0x7e, 0x31, 0xa5, 0x2e, 0x55, 0x40,
    0x84, 0x1a, 0x21, 0xe3, 0xe1, 0x49, 0x09, 0x29, 0xab, 0x86, 0x91, 0xb8, 0xe4, 0x32, 0x21, 0xbd,
    0x88, 0x4d, 0x5c, 0x58, 0x00, 0x7c, 0xc4, 0x98, 0x35, 0x0a, 0x54, 0x54, 0xd1, 0x58, 0x95, 0xd2,
    0x9d, 0xda, 0x82, 0xd5, 0x55, 0x9c, 0x99, 0xc7, 0x01, 0x43, 0xea, 0xdb, 0x13, 0x91, 0x67, 0xe0,
    0xff, 0xf9, 0x50, 0xa0, 0x0e, 0xa0, 0x00, 0x21, 0x0c, 0x0f, 0x90, 0x00, 0x7f, 0xff, 0xff, 0xfc,
    0xbd, 0x98, 0x94, 0xc5, 0x11, 0x06, 0x4f, 0xf8, 0xfa, 0xe3, 0xb7, 0x9b, 0xd6, 0xb8, 0xfc, 0x6b,
    0x53, 0xe9, 0x58, 0x17, 0x29, 0x20, 0x51, 0xe3, 0x0b, 0x9a, 0x8d, 0x9d, 0x81, 0xff, 0x58, 0x22,
    0x8b, 0x28, 0xee, 0xb4, 0x8b, 0x8f, 0x54, 0xd1, 0xfa, 0xea, 0x9e, 0x79, 0xe7, 0x9e, 0x79, 0xe7,
    0x9e, 0x7e, 0x69, 0xe7, 0x9f, 0x75, 0xfd, 0xb4, 0xd7, 0xaf, 0x09, 0x8b, 0x17, 0x37, 0xbe, 0xda,
    0x6a, 0x12, 0x64, 0x37, 0x32, 0x00, 0x3d, 0xeb, 0xde, 0x86, 0x9a, 0x00, 0x22, 0x0e, 0xc4, 0x0b,
    0x10, 0x86, 0xd6, 0xf5, 0x9f, 0xff, 0x22, 0xe5, 0x34, 0x08, 0x1c, 0x02, 0xbc, 0x18, 0x3e, 0x27,
    0x59, 0x3d, 0x5c, 0xa8, 0x1c, 0xff, 0xf9, 0x50, 0xa0, 0x10, 0x00, 0x00, 0x21, 0x0c, 0x0f, 0x90,
    0x40, 0xff, 0xff, 0xff, 0xfc, 0xc5, 0x99, 0x1e, 0x43, 0x02, 0x08, 0x42, 0x67, 0xce, 0xc7, 0x5c,
    0x6b, 0x5a, 0xfc, 0x6b, 0xae, 0x09, 0x06, 0x6d, 0x72, 0xaa, 0x06, 0x1f, 0x00, 0x00, 0x0f, 0x34,
    0xb5, 0x46, 0x3d, 0x25, 0x5a, 0xc7, 0xb1, 0x2c, 0x2c, 0x8c, 0x97, 0xa9, 0xac, 0x77, 0x38, 0x81,
    0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0xab, 0x83, 0x03, 0x7e, 0xac, 0x0d,
    0xa9, 0xb4, 0x30, 0x30, 0x32, 0x23, 0x60, 0xd5, 0xfc, 0x32, 0x46, 0xd9, 0x67, 0xc3, 0x7e, 0x78,
    0xa7, 0x25, 0x1d, 0x00, 0x02, 0xec, 0x15, 0x14, 0x00, 0x44, 0x1d, 0x88, 0x12, 0x23, 0x0d, 0x8d,
    0xef, 0xff, 0xe1, 0xe4, 0xb9, 0x47, 0x03, 0x08, 0x18, 0x19, 0x0e, 0xad, 0x21, 0x08, 0x4a, 0xa3,
    0x20, 0xe4, 0xac, 0x5f, 0x1e, 0xff, 0xf9, 0x50, 0xa0, 0x0d, 0xc0, 0x00, 0x21, 0x0c, 0x0f, 0x80,
    0x20, 0xff, 0xff, 0xff, 0xfc, 0xb5, 0x99, 0x16, 0xc2, 0x21, 0x06, 0xde, 0xfd, 0xef, 0x47, 0x1a,
    0xd7, 0x1a, 0x9f, 0xcd, 0xe9, 0xe4, 0xc5, 0xca, 0x48, 0x14, 0x38, 0xb2, 0xe2, 0x3a, 0xda, 0xc5,
    0x68, 0x4a, 0xef, 0x05, 0xa4, 0xee, 0xfb, 0x1a, 0x2b, 0xff, 0x61, 0x96, 0x59, 0x65, 0x96, 0x59,
    0x5d, 0xcc, 0xa3, 0x96, 0x59, 0x65, 0x96, 0x5a, 0x98, 0x78, 0x8a, 0x49, 0x40, 0xa3, 0xc6, 0x58,
    0x9f, 0x42, 0x0a, 0x6c, 0x4d, 0x63, 0x04, 0x88, 0xc3, 0x65, 0x78, 0x96, 0xe7, 0x7f, 0xfe, 0xf7,
    0x4b, 0x94, 0xd0, 0x27, 0xf0, 0x08, 0x35, 0x7f, 0x64, 0x0d, 0xfe, 0x58, 0xce, 0xa8, 0x40, 0x6a,
    0x01, 0x03, 0x80, 0xff, 0xf9, 0x50, 0xa0, 0x12, 0xe0, 0x00, 0x21, 0x0c, 0x0f, 0x80, 0x00, 0xff,
    0xff, 0xff, 0xfc, 0xcd, 0x99, 0x8c, 0x42, 0x63, 0x89, 0x00, 0x62, 0x10, 0x99, 0xfa, 0x3a, 0x2f,
    0xa7, 0x1f, 0x8b, 0xd7, 0xc6, 0x79, 0x0a, 0x53, 0x6b, 0x95, 0x77, 0xa8, 0x00, 0x7f, 0x80, 0x87,
    0x8a, 0x3e, 0xd1, 0xa4, 0xe7, 0xc2, 0x4c, 0xb1, 0x55, 0x07, 0xc6, 0x49, 0xae, 0x21, 0x00, 0xf0,
    0x5a, 0x5d, 0x9d, 0x84, 0x00, 0xc8, 0xcb, 0xaf, 0x09, 0x9e, 0x81, 0x45, 0x1b, 0x34, 0xcf, 0x2a,
    0x0b, 0x0e, 0xcf, 0x6e, 0x5d, 0x27, 0x59, 0xc6, 0x69, 0x28, 0xaa, 0x8b, 0x27, 0x01, 0xa8, 0xc5,
    0x06, 0x15, 0x05, 0x13, 0x66, 0xcc, 0x86, 0xcf, 0xd8, 0x23, 0xfa, 0xd8, 0x88, 0x58, 0x50, 0x01,
    0x10, 0x76, 0x20, 0x48, 0x90, 0x04, 0x21, 0x03, 0x08, 0x42, 0x09, 0xb9, 0xeb, 0xff, 0xe4, 0x9a,
    0x56, 0x2e, 0x55, 0xc0, 0xa1, 0xe0, 0x1e, 0x02, 0x1e, 0x23, 0x53, 0xa2, 0x53, 0x75, 0x35, 0x67,
    0x92, 0xa7, 0x15, 0x8b, 0xb9, 0x0b, 0x04, 0x44, 0x43, 0x80, 0xff, 0xf9, 0x50, 0xa0, 0x1a, 0xa0,
    0x00, 0x21, 0x0c, 0x0f, 0x90, 0x03, 0xbf, 0xff, 0xff, 0xfc, 0xa5, 0x9e, 0x0a, 0x41, 0x84, 0x21,
    0x04, 0x61, 0x46, 0xff, 0x8d, 0x6d, 0xd4, 0x9f, 0x13, 0xe2, 0x7d, 0x71, 0xd2, 0x00, 0xc1, 0x72,
    0xa2, 0x05, 0x05, 0x00, 0x0f, 0x53, 0x7f, 0xbc, 0xa9, 0xc7, 0x76, 0x41, 0xfc, 0x16, 0xb3, 0xe2,
    0x13, 0x1c, 0x03, 0xf6, 0x71, 0xe8, 0xe3, 0x07, 0x3c, 0x08, 0xb3, 0x00, 0x73, 0x0b, 0x71, 0x11,
    0xef, 0x7e, 0x31, 0x48, 0xe3, 0x44, 0x46, 0x34, 0x68, 0xb9, 0xd3, 0x54, 0x57, 0x6b, 0xae, 0x9a,
    0xce, 0x37, 0xb3, 0xdd, 0x62, 0x98, 0xa9, 0xa5, 0x39, 0x9a, 0xaa, 0x99, 0xcc, 0xb9, 0x28, 0x52,
    0x70, 0x69, 0x23, 0x75, 0x85, 0x46, 0x92, 0xc2, 0x5f, 0xda, 0xf3, 0x58, 0x03, 0x0f, 0x73, 0xd2,
    0x35, 0x38, 0xf4, 0xd7, 0x40, 0xec, 0xd1, 0x13, 0x15, 0x32, 0xf5, 0xd9, 0x55, 0xb6, 0x0c, 0xa6,
    0x02, 0x69, 0x91, 0x1d, 0x9c, 0x84, 0x03, 0x45, 0x85, 0x9e, 0x9b, 0xea, 0xea, 0x87, 0xc7, 0xfa,
    0x3e, 0xec, 0xb9, 0x02, 0xe5, 0x2c, 0x08, 0x0a, 0x4d, 0xa1, 0x8c, 0xdf, 0x87, 0xcd, 0x7a, 0x7f,
    0xd3, 0x39, 0x36, 0x04, 0xca, 0xdf, 0x42, 0x98, 0x56, 0x85, 0x9e, 0x75, 0x3c, 0xf3, 0x4c, 0xe1,
    0x1f, 0x96, 0xd4, 0xdd, 0xef, 0xe4, 0x5a, 0xbd, 0x79, 0xe6, 0xbd, 0x98, 0x62, 0xc5, 0xb1, 0x00,
    0x62, 0xc5, 0x99, 0x92, 0x69, 0xb1, 0x97, 0x29, 0xa6, 0x8b, 0x17, 0xc1, 0x6e, 0x4b, 0x80, 0xff,
    0xf9, 0x50, 0xa0, 0x0e, 0x00, 0x00, 0x21, 0x0c, 0x04, 0x4d, 0x30, 0x04, 0x42, 0x0f, 0x85, 0xe4,
    0x18, 0x33, 0xfd, 0x0b, 0x95, 0x70, 0xb8, 0x98, 0x78, 0x00, 0x07, 0x99, 0x25, 0xb6, 0x58, 0xef,
    0x17, 0x2c, 0x4e, 0x1b, 0x07, 0x39, 0x6b, 0xb4, 0xe5, 0x59, 0x1a, 0x93, 0xdc, 0x65, 0x5e, 0x96,
    0x3a, 0x45, 0xea, 0x0d, 0x81, 0x6e, 0x0a, 0x07, 0x77, 0x3b, 0xdc, 0xa1, 0xe9, 0x82, 0x40, 0xf8,
    0x4f, 0x0c, 0x93, 0x6e, 0x9c, 0x1f, 0xc9, 0x72, 0xb2, 0x06, 0x15, 0x0e, 0x00, 0x00, 0x0f, 0x70,
    0x5b, 0x2e, 0xf9, 0xc6, 0xe1, 0x2a, 0xd5, 0x9b, 0x14, 0x8b, 0xd5, 0x46, 0xa1, 0x5f, 0x9c, 0x56,
    0xb2, 0x5a, 0xda, 0x68, 0xd6, 0xcc, 0x53, 0x0b, 0x7c, 0x9c, 0x41, 0xc3, 0x5e, 0xbd, 0x6e,
];

#[test]
fn cli_torture_suite_accepts_fixtures_dir_with_aac() {
    let decoded = sacredwaves_core::audio_io::load_audio_bytes(TINY_ADTS_AAC, Some("aac"))
        .expect("embedded ADTS AAC fixture must decode natively without external tools");
    assert_eq!(decoded.sample_rate, 44_100);
    assert_eq!(decoded.channels.len(), 2);
    assert!(
        decoded.channels[0].len() >= 4096,
        "expected >= 4096 samples, got {}",
        decoded.channels[0].len()
    );
    assert!(decoded.rms() > 1e-4, "expected non-silent AAC fixture");

    let tmp = TempDirGuard::new("sacredwaves_cli_r6_aac");
    let fix_dir = tmp.0.join("fixtures");
    let out_dir = tmp.0.join("torture_out");
    fs::create_dir_all(&fix_dir).unwrap();

    let aac_path = fix_dir.join("corner1_percussive.aac");
    fs::write(&aac_path, TINY_ADTS_AAC).unwrap();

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

#[test]
fn cli_round8_fx_aliases_preset_order_mirror_notes_and_telemetry_labels() {
    let tmp = TempDirGuard::new("sacredwaves_cli_r8");

    // 1. --body-fx / --hits-fx / --dust-fx aliases in sculpt -> JSON patch parity
    let fx_wav = tmp.0.join("fx.wav");
    let fx_out = Command::new(bin())
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.15",
            "--body-fx",
            "0.75",
            "--hits-fx",
            "0.45",
            "--dust-fx",
            "0.25",
            "--write-patch",
            "-",
            "-o",
            fx_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        fx_out.status.success(),
        "sculpt with --body-fx/--hits-fx/--dust-fx failed: {}",
        String::from_utf8_lossy(&fx_out.stderr)
    );
    let fx_json = MiniJson::parse(String::from_utf8_lossy(&fx_out.stdout).trim()).unwrap();
    let fx_nl = fx_json
        .get("params")
        .unwrap_or(&fx_json)
        .get("nonlinear")
        .unwrap();
    assert!(
        (fx_nl
            .get("tonal_nonlinear")
            .and_then(JsonVal::as_f64)
            .unwrap()
            - 0.75)
            .abs()
            < 1e-9
    );
    assert!(
        (fx_nl
            .get("transient_nonlinear")
            .and_then(JsonVal::as_f64)
            .unwrap()
            - 0.45)
            .abs()
            < 1e-9
    );
    assert!(
        (fx_nl
            .get("dust_nonlinear")
            .and_then(JsonVal::as_f64)
            .unwrap()
            - 0.25)
            .abs()
            < 1e-9
    );

    // 2. presets ordering: 05_body_only -> 06_dust_only -> 06b_hits_only -> 07_psycho_dissonance_sublock
    let presets_q = Command::new(bin())
        .args(["presets", "-q"])
        .output()
        .unwrap();
    assert!(presets_q.status.success());
    let slugs: Vec<&str> = std::str::from_utf8(&presets_q.stdout)
        .unwrap()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let i05 = slugs.iter().position(|&s| s == "05_body_only").unwrap();
    let i06 = slugs.iter().position(|&s| s == "06_dust_only").unwrap();
    let i06b = slugs.iter().position(|&s| s == "06b_hits_only").unwrap();
    let i07 = slugs
        .iter()
        .position(|&s| s == "07_psycho_dissonance_sublock")
        .unwrap();
    assert!(
        i05 < i06 && i06 < i06b && i06b < i07,
        "expected 05 -> 06 -> 06b -> 07 preset order, got {slugs:?}"
    );

    // 3. presets chord_sublock alias & --full mirror note
    let chord_alias = Command::new(bin())
        .args(["presets", "chord_sublock"])
        .output()
        .unwrap();
    assert!(chord_alias.status.success());
    let chord_str = String::from_utf8_lossy(&chord_alias.stdout);
    assert!(
        chord_str.contains("07_psycho_dissonance_sublock"),
        "expected chord_sublock alias to resolve to 07_psycho_dissonance_sublock, got:\n{chord_str}"
    );

    let p7_full = Command::new(bin())
        .args(["presets", "07_psycho_dissonance_sublock", "--full"])
        .output()
        .unwrap();
    assert!(p7_full.status.success());
    let p7_full_str = String::from_utf8_lossy(&p7_full.stdout);
    assert!(
        p7_full_str.contains(
            "(deprecated v0.1 struct/input mirror of psycho.sub_clean_strength; omitted from canonical JSON)"
        ),
        "missing sub_lock mirror note in presets --full:\n{p7_full_str}"
    );
    assert!(
        p7_full_str.contains(
            "(deprecated v0.1 struct/input mirror of psycho.dissonance_gravity; omitted from canonical JSON)"
        ),
        "missing blend_clash mirror note in presets --full:\n{p7_full_str}"
    );

    let glass_full = Command::new(bin())
        .args(["presets", "glass_bell", "--full"])
        .output()
        .unwrap();
    assert!(glass_full.status.success());
    let glass_full_str = String::from_utf8_lossy(&glass_full.stdout);
    assert!(
        glass_full_str.contains("macros.sub_lock")
            && glass_full_str.contains(
                "(deprecated v0.1 struct/input mirror of psycho.sub_clean_strength; omitted from canonical JSON)"
            ),
        "missing sub_lock mirror note in presets glass_bell --full:\n{glass_full_str}"
    );
    assert!(
        glass_full_str.contains("macros.blend_clash")
            && glass_full_str.contains(
                "(deprecated v0.1 struct/input mirror of psycho.dissonance_gravity; omitted from canonical JSON)"
            ),
        "missing blend_clash mirror note in presets glass_bell --full:\n{glass_full_str}"
    );

    // 4. analyze "Body+Hits hold" output, analyze --help --fast description, and unified qualitative labels
    let ana_help = Command::new(bin())
        .args(["analyze", "--help"])
        .output()
        .unwrap();
    assert!(ana_help.status.success());
    let ah_str = String::from_utf8_lossy(&ana_help.stdout);
    assert!(
        ah_str.contains(
            "Skip audio rebuild for ~3x faster scanning (estimates loudness directly from the 3-layer analysis)"
        ) && !ah_str.contains("parseval_ir_fast"),
        "expected plain-English --fast description in analyze --help, got:\n{ah_str}"
    );

    let ana_out = Command::new(bin())
        .args(["analyze", "demo:corner1", "--max-seconds", "0.2"])
        .output()
        .unwrap();
    assert!(ana_out.status.success());
    let ana_str = String::from_utf8_lossy(&ana_out.stdout);
    assert!(
        ana_str.contains("Body+Hits hold") && ana_str.contains("leftover Dust"),
        "expected Body+Hits hold readout in analyze stdout, got:\n{ana_str}"
    );
    assert!(
        ["Smooth", "Mild", "Gritty", "Harsh"]
            .iter()
            .any(|lbl| ana_str.contains(lbl)),
        "expected unified roughness label in analyze stdout:\n{ana_str}"
    );
    assert!(
        ["Focused", "Balanced", "Wide"]
            .iter()
            .any(|lbl| ana_str.contains(lbl)),
        "expected unified spread label in analyze stdout:\n{ana_str}"
    );
}

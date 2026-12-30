//! Black-box CLI Round 19 acceptance and regression tests covering unified Stage 3 flags, chimera host-authority help, L/R band correlation and inspect-ir JSON schemas, and strict --help dispatch.

#![warn(missing_docs)]

use std::collections::BTreeMap;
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
    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s),
            _ => None,
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            JsonVal::Num(n) => Some(*n),
            _ => None,
        }
    }

    fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Arr(a) => Some(a),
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
        let mut items = Vec::new();
        loop {
            self.ws();
            if self.bytes.get(self.pos) == Some(&b']') {
                self.pos += 1;
                return Ok(JsonVal::Arr(items));
            }
            items.push(self.val()?);
            self.ws();
            match self.bytes.get(self.pos) {
                Some(&b',') => self.pos += 1,
                Some(&b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Arr(items));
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
fn cli_round19_stage3_primary_flags_in_ranges_and_presets() {
    for sub in ["sculpt", "presets"] {
        let (code, stdout, stderr) = run_cli(&[sub, "--help"]);
        assert_eq!(code, 0, "{sub} --help stderr: {stderr}");
        let ranges = stdout
            .split("PARAMETER RANGES")
            .nth(1)
            .unwrap_or_else(|| panic!("{sub} --help missing PARAMETER RANGES:\n{stdout}"));
        for (flag, plain_label, json_tag) in [
            (
                "--blend-clash, --dissonance",
                "Chord smooth <-> clash",
                "(JSON: psycho.dissonance_gravity ↔ macros.blend_clash)",
            ),
            (
                "--grit, --roughness",
                "Harmonic buzz & growl",
                "(JSON: psycho.roughness_boost)",
            ),
            (
                "--sub-lock, --sub-clean",
                "Sub-bass lock shield",
                "(JSON: psycho.sub_clean_strength ↔ macros.sub_lock)",
            ),
        ] {
            let line = ranges
                .lines()
                .map(str::trim_start)
                .find(|l| l.starts_with(flag))
                .unwrap_or_else(|| {
                    panic!("{sub} --help PARAMETER RANGES missing '{flag}':\n{ranges}")
                });
            let label_pos = line.find(plain_label).unwrap_or_else(|| {
                panic!("{sub} --help PARAMETER RANGES missing '{plain_label}' on line:\n{line}")
            });
            let json_pos = line.find(json_tag).unwrap_or_else(|| {
                panic!("{sub} --help PARAMETER RANGES missing '{json_tag}' on line:\n{line}")
            });
            assert!(
                label_pos < json_pos,
                "{sub} --help plain-English label '{plain_label}' must appear before '{json_tag}' on line:\n{line}"
            );
        }
    }

    // presets 07_psycho_dissonance_sublock text and --json emit --blend-clash, --grit, and --sub-lock
    let (code_txt, out_txt, err_txt) = run_cli(&["presets", "07_psycho_dissonance_sublock"]);
    assert_eq!(code_txt, 0, "stderr: {err_txt}");
    assert!(out_txt.contains("--blend-clash"));
    assert!(out_txt.contains("--grit"));
    assert!(out_txt.contains("--sub-lock"));
    assert!(!out_txt.contains("--dissonance"));
    assert!(!out_txt.contains("--roughness"));
    assert!(!out_txt.contains("--sub-clean "));

    let (code_json, out_json, err_json) =
        run_cli(&["presets", "07_psycho_dissonance_sublock", "--json"]);
    assert_eq!(code_json, 0, "stderr: {err_json}");
    let parsed_07 = MiniJson::parse(&out_json).expect("parse preset 07 json");
    let flags_07: Vec<&str> = parsed_07
        .get("cli_flags")
        .and_then(JsonVal::as_arr)
        .expect("cli_flags array")
        .iter()
        .filter_map(JsonVal::as_str)
        .collect();
    assert!(
        flags_07.iter().any(|f| f.starts_with("--blend-clash ")),
        "expected --blend-clash in preset 07 cli_flags: {flags_07:?}"
    );
    assert!(
        flags_07.iter().any(|f| f.starts_with("--sub-lock ")),
        "expected --sub-lock in preset 07 cli_flags: {flags_07:?}"
    );
    assert!(
        flags_07.iter().any(|f| f.starts_with("--grit ")),
        "expected --grit in preset 07 cli_flags: {flags_07:?}"
    );
    assert!(!flags_07.iter().any(|f| f.starts_with("--dissonance ")
        || f.starts_with("--sub-clean ")
        || f.starts_with("--roughness ")));
    let eq_07 = parsed_07
        .get("equivalent_command")
        .and_then(JsonVal::as_str)
        .expect("equivalent_command");
    assert!(
        eq_07.contains("--blend-clash ")
            && eq_07.contains("--sub-lock ")
            && eq_07.contains("--grit "),
        "equivalent_command missing primary flags: {eq_07}"
    );

    // Other presets with non-default Stage 3 fields also emit primary flags
    for (slug, expected_prefix) in [
        ("10_clean_sub_phone_bass", "--sub-lock "),
        ("11_shimmer_chord_polish", "--blend-clash "),
        ("16_industrial_techno_punch", "--sub-lock "),
    ] {
        let (c_t, o_t, e_t) = run_cli(&["presets", slug]);
        assert_eq!(c_t, 0, "{slug} stderr: {e_t}");
        assert!(
            o_t.contains(expected_prefix),
            "{slug} text missing '{expected_prefix}':\n{o_t}"
        );

        let (c_j, o_j, e_j) = run_cli(&["presets", slug, "--json"]);
        assert_eq!(c_j, 0, "{slug} --json stderr: {e_j}");
        let parsed = MiniJson::parse(&o_j).expect("parse preset json");
        let flags: Vec<&str> = parsed
            .get("cli_flags")
            .and_then(JsonVal::as_arr)
            .expect("cli_flags array")
            .iter()
            .filter_map(JsonVal::as_str)
            .collect();
        assert!(
            flags.iter().any(|f| f.starts_with(expected_prefix)),
            "{slug} --json missing '{expected_prefix}': {flags:?}"
        );
    }
}

#[test]
fn cli_round19_chimera_help_documents_host_authority() {
    let (code, stdout, stderr) = run_cli(&["chimera", "--help"]);
    assert_eq!(code, 0, "chimera --help stderr: {stderr}");
    assert!(
        stdout.contains("Host also determines the output length (via --align), sample rate, and channel count (mono/stereo); Donor is automatically resampled and mono/stereo-matched before grafting."),
        "chimera --help missing host SR/channel authority sentence:\n{stdout}"
    );
}

#[test]
fn cli_round19_analyze_and_inspect_ir_json_schemas() {
    let tmp = TempDirGuard::new("sacredwaves_cli_r19_ir");
    let swir_path = tmp.0.join("corner1.swir");
    let swir_str = swir_path.to_str().unwrap();

    // 1. Default analyze --json emits 48-length band_lr_correlation and band_lr_energy_weights
    let (c_def, o_def, e_def) =
        run_cli(&["analyze", "demo:corner1", "--max-seconds", "0.2", "--json"]);
    assert_eq!(c_def, 0, "analyze --json stderr: {e_def}");
    let j_def = MiniJson::parse(&o_def).expect("parse analyze --json");
    for field in ["band_lr_correlation", "band_lr_energy_weights"] {
        let arr = j_def
            .get(field)
            .and_then(JsonVal::as_arr)
            .unwrap_or_else(|| panic!("analyze --json missing {field}"));
        assert_eq!(arr.len(), 48, "{field} must have length 48");
        assert!(arr.iter().all(|v| v.as_f64().is_some_and(f64::is_finite)));
    }

    // 2. Fast analyze --json --export-ir emits 48-length L/R arrays too
    let (c_fast, o_fast, e_fast) = run_cli(&[
        "analyze",
        "demo:corner1",
        "--max-seconds",
        "0.2",
        "--fast",
        "--export-ir",
        swir_str,
        "--json",
    ]);
    assert_eq!(c_fast, 0, "analyze --fast --json stderr: {e_fast}");
    let j_fast = MiniJson::parse(&o_fast).expect("parse analyze --fast --json");
    for field in ["band_lr_correlation", "band_lr_energy_weights"] {
        let arr = j_fast
            .get(field)
            .and_then(JsonVal::as_arr)
            .unwrap_or_else(|| panic!("analyze --fast --json missing {field}"));
        assert_eq!(arr.len(), 48, "fast {field} must have length 48");
        assert!(arr.iter().all(|v| v.as_f64().is_some_and(f64::is_finite)));
    }

    // 3. inspect-ir --json emits 48-length ERB grid arrays under anatomy and layer_histograms matching analyze --fast --json
    let (c_ir, o_ir, e_ir) = run_cli(&["inspect-ir", swir_str, "--json"]);
    assert_eq!(c_ir, 0, "inspect-ir --json stderr: {e_ir}");
    let j_ir = MiniJson::parse(&o_ir).expect("parse inspect-ir --json");
    let anatomy = j_ir.get("anatomy").expect("inspect-ir anatomy object");
    for grid_field in ["band_center_hz", "band_center_erb", "band_bandwidth_hz"] {
        let arr = anatomy
            .get(grid_field)
            .and_then(JsonVal::as_arr)
            .unwrap_or_else(|| panic!("inspect-ir anatomy missing {grid_field}"));
        assert_eq!(arr.len(), 48, "anatomy.{grid_field} must have length 48");
        assert!(arr.iter().all(|v| v.as_f64().is_some_and(f64::is_finite)));
    }

    let ir_layers = j_ir
        .get("layer_histograms")
        .expect("inspect-ir layer_histograms");
    let fast_layers = j_fast
        .get("layer_histograms")
        .expect("analyze --fast layer_histograms");
    for layer_key in ["tonal", "transients", "dust"] {
        let a = ir_layers
            .get(layer_key)
            .and_then(JsonVal::as_arr)
            .unwrap_or_else(|| panic!("inspect-ir layer_histograms.{layer_key} missing"));
        let b = fast_layers
            .get(layer_key)
            .and_then(JsonVal::as_arr)
            .unwrap_or_else(|| panic!("analyze --fast layer_histograms.{layer_key} missing"));
        assert_eq!(a.len(), 48);
        assert_eq!(b.len(), 48);
        for (i, (va, vb)) in a.iter().zip(b.iter()).enumerate() {
            let fa = va.as_f64().unwrap();
            let fb = vb.as_f64().unwrap();
            assert!(
                (fa - fb).abs() < 1e-12,
                "layer_histograms.{layer_key}[{i}] mismatch: inspect-ir={fa}, analyze --fast={fb}"
            );
        }
    }
}

#[test]
fn cli_round19_help_subcommand_dispatch_and_strict_rejection() {
    for (help_flag, sub) in [("--help", "sculpt"), ("-h", "analyze")] {
        let (c_dash, o_dash, e_dash) = run_cli(&[help_flag, sub]);
        let (c_word, o_word, e_word) = run_cli(&["help", sub]);
        assert_eq!(c_dash, 0, "{help_flag} {sub} stderr: {e_dash}");
        assert_eq!(c_word, 0, "help {sub} stderr: {e_word}");
        assert_eq!(
            o_dash, o_word,
            "'{help_flag} {sub}' must match 'help {sub}'"
        );
    }

    for bogus in [
        &["--help=sculpt"][..],
        &["-h=sculpt"][..],
        &["--help", "bogus"][..],
        &["--help", "sculpt", "extra"][..],
        &["-h", "a", "b"][..],
    ] {
        let (code, _stdout, stderr) = run_cli(bogus);
        assert_eq!(
            code, 2,
            "expected exit code 2 for {bogus:?}, got {code} (stderr: {stderr})"
        );
        assert!(
            !stderr.trim().is_empty(),
            "expected non-empty stderr for {bogus:?}"
        );
    }
}

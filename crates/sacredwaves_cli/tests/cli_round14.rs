//! Black-box CLI Round 14 acceptance and regression tests covering Stage 3 help copy, .swir consistency, inspect-ir and analyze JSON parity, and layer FX bypass override handling.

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

#[test]
fn cli_round14_stage3_help_copy_and_swir_consistency() {
    let bin = sacredwaves_bin();

    let sculpt_help = Command::new(&bin)
        .args(["help", "sculpt"])
        .output()
        .expect("help sculpt");
    assert!(sculpt_help.status.success());
    let sh = String::from_utf8_lossy(&sculpt_help.stdout);
    assert!(
        sh.contains("--grit, --roughness <0..2>       Harmonic Buzz & Growl [0..2, extreme 0..4] (default: 0.0)"),
        "help sculpt missing updated --grit, --roughness line:\n{sh}"
    );
    assert!(
        sh.contains("--sub-lock, --sub-clean <0..1>   Sub-Bass Lock shield below Sub Cutoff [0..1] (default: 0.0)"),
        "help sculpt missing inline --sub-lock, --sub-clean line:\n{sh}"
    );

    for subcmd in ["sculpt", "chimera", "stems", "inspect-ir"] {
        let out = Command::new(&bin)
            .args(["help", subcmd])
            .output()
            .expect("help subcmd");
        assert!(out.status.success(), "help {subcmd} failed");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            !text.contains(".ir>"),
            "help {subcmd} must not contain stale .ir> extension:\n{text}"
        );
        assert!(
            text.contains(".swir"),
            "help {subcmd} must reference .swir:\n{text}"
        );
        if subcmd != "inspect-ir" {
            assert!(
                text.contains("--grit, --roughness <0..2>"),
                "help {subcmd} missing --grit, --roughness <0..2>:\n{text}"
            );
            assert!(
                text.contains("--sub-lock, --sub-clean <0..1>"),
                "help {subcmd} missing --sub-lock, --sub-clean <0..1>:\n{text}"
            );
        }
    }

    for err_args in [
        vec!["chimera", "demo:corner1", "-o", "out.wav"],
        vec![
            "chimera",
            "--load-ir",
            "dummy.swir",
            "demo:corner1",
            "demo:corner2",
            "-o",
            "out.wav",
        ],
        vec!["inspect-ir"],
        vec!["inspect-ir", "a.swir", "b.swir"],
    ] {
        let out = Command::new(&bin).args(&err_args).output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected usage exit 2 for {err_args:?}"
        );
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            !err.contains(".ir>"),
            "error output for {err_args:?} must not contain .ir>:\n{err}"
        );
        assert!(
            err.contains(".swir"),
            "error output for {err_args:?} should reference .swir:\n{err}"
        );
    }
}

#[test]
fn cli_round14_inspect_ir_and_analyze_json_parity() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r14_inspect_ir");
    let swir_path = tmp.0.join("corner1.swir");

    let ana_export = Command::new(&bin)
        .args([
            "analyze",
            "demo:corner1",
            "--max-seconds",
            "0.2",
            "--export-ir",
            swir_path.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        ana_export.status.success(),
        "analyze --export-ir failed: {}",
        String::from_utf8_lossy(&ana_export.stderr)
    );
    let ana_default_json =
        MiniJson::parse(String::from_utf8_lossy(&ana_export.stdout).trim()).unwrap();
    let def_sig = ana_default_json
        .get("significant_partial_count")
        .and_then(JsonVal::as_f64)
        .expect("top-level significant_partial_count in default analyze --json");
    let def_prof_sig = ana_default_json
        .get("profile")
        .and_then(|p| p.get("significant_partial_count"))
        .and_then(JsonVal::as_f64)
        .unwrap();
    assert!((def_sig - def_prof_sig).abs() < 1e-12);

    let ana_fast = Command::new(&bin)
        .args([
            "analyze",
            "demo:corner1",
            "--max-seconds",
            "0.2",
            "--fast",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(ana_fast.status.success());
    let ana_fast_json = MiniJson::parse(String::from_utf8_lossy(&ana_fast.stdout).trim()).unwrap();
    assert_eq!(
        ana_fast_json
            .get("energy_estimator")
            .and_then(JsonVal::as_str),
        Some("parseval_ir_fast")
    );
    let fast_sig = ana_fast_json
        .get("significant_partial_count")
        .and_then(JsonVal::as_f64)
        .expect("top-level significant_partial_count in analyze --fast --json");
    let fast_prof_sig = ana_fast_json
        .get("profile")
        .and_then(|p| p.get("significant_partial_count"))
        .and_then(JsonVal::as_f64)
        .unwrap();
    assert!((fast_sig - fast_prof_sig).abs() < 1e-12);

    let inspect_human = Command::new(&bin)
        .args(["inspect-ir", swir_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(inspect_human.status.success());
    let ih_str = String::from_utf8_lossy(&inspect_human.stdout);
    assert!(
        ih_str.contains("Tone, Grit & Texture:"),
        "inspect-ir human text missing 'Tone, Grit & Texture:':\n{ih_str}"
    );
    assert!(
        ih_str.contains("Grit / Beating (Roughness):"),
        "inspect-ir human text missing 'Grit / Beating (Roughness):':\n{ih_str}"
    );
    assert!(
        !ih_str.contains("Partials & Texture:"),
        "inspect-ir human text must not print 'Partials & Texture:':\n{ih_str}"
    );

    let inspect_json_out = Command::new(&bin)
        .args(["inspect-ir", swir_path.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(inspect_json_out.status.success());
    let ij = MiniJson::parse(String::from_utf8_lossy(&inspect_json_out.stdout).trim()).unwrap();
    assert_eq!(
        ij.get("energy_estimator").and_then(JsonVal::as_str),
        Some("parseval_ir_fast")
    );
    let ir_sig = ij
        .get("significant_partial_count")
        .and_then(JsonVal::as_f64)
        .expect("top-level significant_partial_count in inspect-ir --json");
    let ir_prof_sig = ij
        .get("profile")
        .and_then(|p| p.get("significant_partial_count"))
        .and_then(JsonVal::as_f64)
        .unwrap();
    assert!((ir_sig - ir_prof_sig).abs() < 1e-12);
    assert!((ir_sig - fast_sig).abs() < 1e-12);
}

#[test]
fn cli_round14_bypass_layer_fx_clears_overrides_and_warns_both_orders() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r14_bypass_fx");

    struct BypassCase<'a> {
        label: &'a str,
        baseline_flags: &'a [&'a str],
        order_a_flags: &'a [&'a str],
        order_b_flags: &'a [&'a str],
        cleared_fields: &'a [&'a str],
        expected_warnings: &'a [&'a str],
    }

    let cases = [
        BypassCase {
            label: "hits_warmth",
            baseline_flags: &["--bypass-hits-fx"],
            order_a_flags: &["--bypass-hits-fx", "--hits-warmth", "2.0"],
            order_b_flags: &["--hits-warmth", "2.0", "--bypass-hits-fx"],
            cleared_fields: &["hits_warmth"],
            expected_warnings: &[
                "Hits Warmth Override (--hits-warmth) is bypassed because --bypass-hits-fx was passed",
            ],
        },
        BypassCase {
            label: "hits_squeeze",
            baseline_flags: &["--bypass-hits-fx"],
            order_a_flags: &["--bypass-hits-fx", "--hits-squeeze", "0.8"],
            order_b_flags: &["--hits-squeeze", "0.8", "--bypass-hits-fx"],
            cleared_fields: &["hits_squeeze"],
            expected_warnings: &[
                "Hits Squeeze Override (--hits-squeeze) is bypassed because --bypass-hits-fx was passed",
            ],
        },
        BypassCase {
            label: "body_fx",
            baseline_flags: &["--bypass-body-fx"],
            order_a_flags: &[
                "--bypass-body-fx",
                "--body-warmth",
                "1.5",
                "--body-squeeze",
                "0.7",
            ],
            order_b_flags: &[
                "--body-warmth",
                "1.5",
                "--body-squeeze",
                "0.7",
                "--bypass-body-fx",
            ],
            cleared_fields: &["body_warmth", "body_squeeze"],
            expected_warnings: &[
                "Body Warmth Override (--body-warmth) is bypassed because --bypass-body-fx was passed",
                "Body Squeeze Override (--body-squeeze) is bypassed because --bypass-body-fx was passed",
            ],
        },
        BypassCase {
            label: "dust_fx",
            baseline_flags: &["--bypass-dust-fx"],
            order_a_flags: &[
                "--bypass-dust-fx",
                "--dust-warmth",
                "1.5",
                "--dust-squeeze",
                "0.7",
            ],
            order_b_flags: &[
                "--dust-warmth",
                "1.5",
                "--dust-squeeze",
                "0.7",
                "--bypass-dust-fx",
            ],
            cleared_fields: &["dust_warmth", "dust_squeeze"],
            expected_warnings: &[
                "Dust Warmth Override (--dust-warmth) is bypassed because --bypass-dust-fx was passed",
                "Dust Squeeze Override (--dust-squeeze) is bypassed because --bypass-dust-fx was passed",
            ],
        },
    ];

    for case in cases {
        let base_wav = tmp.0.join(format!("{}_base.wav", case.label));
        let mut base_args = vec![
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.18",
            "--json",
            "-o",
            base_wav.to_str().unwrap(),
        ];
        base_args.extend_from_slice(case.baseline_flags);
        let base_out = Command::new(&bin).args(&base_args).output().unwrap();
        assert!(
            base_out.status.success(),
            "{} baseline failed: {}",
            case.label,
            String::from_utf8_lossy(&base_out.stderr)
        );
        let base_json = MiniJson::parse(String::from_utf8_lossy(&base_out.stdout).trim()).unwrap();
        let base_crest = base_json
            .get("crest_factor_db")
            .and_then(JsonVal::as_f64)
            .unwrap();
        let base_bytes = fs::read(&base_wav).unwrap();

        for (ord_name, flags) in [
            ("order_a", case.order_a_flags),
            ("order_b", case.order_b_flags),
        ] {
            let wav = tmp.0.join(format!("{}_{ord_name}.wav", case.label));
            let patch = tmp.0.join(format!("{}_{ord_name}.json", case.label));
            let mut args = vec![
                "sculpt",
                "demo:corner1",
                "--max-seconds",
                "0.18",
                "--json",
                "--write-patch",
                patch.to_str().unwrap(),
                "-o",
                wav.to_str().unwrap(),
            ];
            args.extend_from_slice(flags);

            let out = Command::new(&bin).args(&args).output().unwrap();
            assert!(
                out.status.success(),
                "{} {ord_name} failed: {}",
                case.label,
                String::from_utf8_lossy(&out.stderr)
            );

            let stdout_json = MiniJson::parse(String::from_utf8_lossy(&out.stdout).trim()).unwrap();
            let stderr_str = String::from_utf8_lossy(&out.stderr);
            let warns = stdout_json
                .get("warnings")
                .and_then(JsonVal::as_arr)
                .expect("warnings array in JSON output");

            for expected_warn in case.expected_warnings {
                assert!(
                    warns.iter().any(|w| w.as_str() == Some(*expected_warn)),
                    "{} {ord_name}: missing JSON warning '{expected_warn}' in {warns:?}",
                    case.label
                );
                assert!(
                    stderr_str.contains(expected_warn),
                    "{} {ord_name}: missing stderr warning '{expected_warn}' in:\n{stderr_str}",
                    case.label
                );
            }

            let patch_json = MiniJson::parse(&fs::read_to_string(&patch).unwrap()).unwrap();
            let nl = patch_json
                .get("params")
                .and_then(|p| p.get("nonlinear"))
                .expect("params.nonlinear in patch");
            for field in case.cleared_fields {
                assert_eq!(
                    nl.get(field),
                    Some(&JsonVal::Null),
                    "{} {ord_name}: expected nonlinear.{field} == null in patch",
                    case.label
                );
            }

            let crest = stdout_json
                .get("crest_factor_db")
                .and_then(JsonVal::as_f64)
                .unwrap();
            assert!(
                (crest - base_crest).abs() < 1e-12,
                "{} {ord_name}: crest mismatch {crest} vs {base_crest}",
                case.label
            );

            let bytes = fs::read(&wav).unwrap();
            assert_eq!(
                bytes, base_bytes,
                "{} {ord_name}: WAV bytes must match dry baseline bit-for-bit",
                case.label
            );
        }
    }
}

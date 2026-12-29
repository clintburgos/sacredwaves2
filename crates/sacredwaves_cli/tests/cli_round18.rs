//! Black-box CLI Round 18 acceptance and regression tests covering plain-English help glosses and end-to-end --blend-clash and --grit flag handling.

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

#[test]
fn cli_round18_help_plain_english_fft_size_and_extreme_glosses() {
    let bin = sacredwaves_bin();

    for subcmd in ["analyze", "sculpt", "chimera", "stems", "torture-suite"] {
        let out = Command::new(&bin).args(["help", subcmd]).output().unwrap();
        assert!(
            out.status.success(),
            "help {subcmd} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let help = String::from_utf8_lossy(&out.stdout);
        assert!(
            help.contains(
                "Analysis window: 2048 tight drums, 4096 deep bass & bells (default: 2048)"
            ),
            "help {subcmd} missing plain-English --fft-size gloss:\n{help}"
        );
        assert!(
            !help.contains("STFT window size"),
            "help {subcmd} must not contain stale 'STFT window size':\n{help}"
        );
    }

    for subcmd in ["sculpt", "chimera", "stems"] {
        let out = Command::new(&bin).args(["help", subcmd]).output().unwrap();
        assert!(
            out.status.success(),
            "help {subcmd} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let help = String::from_utf8_lossy(&out.stdout);
        assert!(
            help.contains("Unlock extra-wide sound-design slider ranges"),
            "help {subcmd} missing plain-English --extreme gloss:\n{help}"
        );
        assert!(
            !help.contains("Enable super-physical parameter bounds"),
            "help {subcmd} must not contain stale 'Enable super-physical parameter bounds':\n{help}"
        );
    }
}

#[test]
fn cli_round18_sculpt_and_chimera_accept_blend_clash_and_grit_flags() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r18_cli_flags");

    let sculpt_wav = tmp.0.join("r18_sculpt.wav");
    let sculpt_patch = tmp.0.join("r18_sculpt.json");
    let s_out = Command::new(&bin)
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.12",
            "--blend-clash",
            "-0.35",
            "--grit",
            "0.42",
            "--write-patch",
            sculpt_patch.to_str().unwrap(),
            "-o",
            sculpt_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        s_out.status.success(),
        "sculpt --blend-clash --grit failed: {}",
        String::from_utf8_lossy(&s_out.stderr)
    );
    assert!(
        fs::metadata(&sculpt_wav)
            .map(|m| m.len() > 44)
            .unwrap_or(false),
        "sculpt output WAV must be non-empty"
    );
    let sj = MiniJson::parse(&fs::read_to_string(&sculpt_patch).unwrap()).unwrap();
    let s_diss = sj
        .get("params")
        .and_then(|p| p.get("psycho"))
        .and_then(|y| y.get("dissonance_gravity"))
        .and_then(JsonVal::as_f64)
        .expect("sculpt dissonance_gravity in patch");
    let s_rough = sj
        .get("params")
        .and_then(|p| p.get("psycho"))
        .and_then(|y| y.get("roughness_boost"))
        .and_then(JsonVal::as_f64)
        .expect("sculpt roughness_boost in patch");
    assert!((s_diss - (-0.35)).abs() < 1e-12);
    assert!((s_rough - 0.42).abs() < 1e-12);

    let chim_wav = tmp.0.join("r18_chimera.wav");
    let chim_patch = tmp.0.join("r18_chimera.json");
    let c_out = Command::new(&bin)
        .args([
            "chimera",
            "demo:corner1",
            "demo:corner3",
            "--max-seconds",
            "0.12",
            "--blend-clash",
            "0.28",
            "--grit",
            "0.31",
            "--write-patch",
            chim_patch.to_str().unwrap(),
            "-o",
            chim_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        c_out.status.success(),
        "chimera --blend-clash --grit failed: {}",
        String::from_utf8_lossy(&c_out.stderr)
    );
    assert!(
        fs::metadata(&chim_wav)
            .map(|m| m.len() > 44)
            .unwrap_or(false),
        "chimera output WAV must be non-empty"
    );
    let cj = MiniJson::parse(&fs::read_to_string(&chim_patch).unwrap()).unwrap();
    let c_diss = cj
        .get("params")
        .and_then(|p| p.get("psycho"))
        .and_then(|y| y.get("dissonance_gravity"))
        .and_then(JsonVal::as_f64)
        .expect("chimera dissonance_gravity in patch");
    let c_rough = cj
        .get("params")
        .and_then(|p| p.get("psycho"))
        .and_then(|y| y.get("roughness_boost"))
        .and_then(JsonVal::as_f64)
        .expect("chimera roughness_boost in patch");
    assert!((c_diss - 0.28).abs() < 1e-12);
    assert!((c_rough - 0.31).abs() < 1e-12);
}

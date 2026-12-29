//! Black-box CLI Round 11 acceptance and regression tests covering monotonic squeeze WAV RMS, help text clarity, clean JSON warnings, presets table header, and inspect-ir profile parity.

use std::collections::BTreeMap;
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

#[test]
fn cli_round11_monotonic_squeeze_rms_for_hits_and_body() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r11_squeeze");
    let ir_path = tmp.0.join("corner1.swir");

    let ana = Command::new(&bin)
        .args([
            "analyze",
            "demo:corner1",
            "--export-ir",
            ir_path.to_str().unwrap(),
            "--fast",
        ])
        .output()
        .unwrap();
    assert!(
        ana.status.success(),
        "analyze --export-ir failed: {}",
        String::from_utf8_lossy(&ana.stderr)
    );

    let steps = ["0.0", "0.05", "0.10", "0.25", "0.50"];

    for (mode_flag, squeeze_flag, extra) in [
        (
            "--only-hits",
            "--hits-squeeze",
            vec!["--no-bypass-hits-squeeze"],
        ),
        ("--only-body", "--body-squeeze", vec![]),
    ] {
        let mut prev_rms = 0.0_f64;
        for (idx, &step) in steps.iter().enumerate() {
            let wav_path = tmp.0.join(format!(
                "{}_{idx}.wav",
                squeeze_flag.trim_start_matches('-')
            ));
            let mut args = vec![
                "sculpt",
                "--load-ir",
                ir_path.to_str().unwrap(),
                "--squeeze-ratio",
                "6",
                mode_flag,
                squeeze_flag,
                step,
                "--bit-depth",
                "32f",
                "-o",
                wav_path.to_str().unwrap(),
            ];
            args.extend_from_slice(&extra);

            let out = Command::new(&bin).args(&args).output().unwrap();
            assert!(
                out.status.success(),
                "sculpt {mode_flag} {squeeze_flag}={step} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let wav = load_audio(&wav_path).expect("load sculpted wav");
            let rms = wav.rms();
            assert!(rms.is_finite() && rms > 0.0);
            if idx > 0 {
                assert!(
                    rms > prev_rms,
                    "CLI {mode_flag} {squeeze_flag}={step} RMS dipped or stalled: prev={prev_rms:.8}, curr={rms:.8}"
                );
            }
            prev_rms = rms;
        }
    }
}

#[test]
fn cli_round11_help_clarity_json_warnings_presets_table_and_inspect_ir_parity() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r11_cli");

    // 1. Item 3: help analyze plain-English explanation without raw parseval_ir_fast
    let ha = Command::new(&bin)
        .args(["help", "analyze"])
        .output()
        .unwrap();
    assert!(ha.status.success());
    let ha_str = String::from_utf8_lossy(&ha.stdout);
    for needle in [
        "Skip audio rebuild for ~3x faster scanning (estimates loudness directly from the 3-layer analysis)",
        "Body tones, Hits transients, Dust texture",
    ] {
        assert!(
            ha_str.contains(needle),
            "expected '{needle}' in help analyze:\n{ha_str}"
        );
    }
    assert!(
        !ha_str.contains("parseval_ir_fast"),
        "help analyze must not expose raw parseval_ir_fast:\n{ha_str}"
    );

    // 2. Item 5: help sculpt plain-English --warmth-bias description
    let hs = Command::new(&bin)
        .args(["help", "sculpt"])
        .output()
        .unwrap();
    assert!(hs.status.success());
    let hs_str = String::from_utf8_lossy(&hs.stdout);
    assert!(
        hs_str.contains("--warmth-bias <-1..1>")
            && hs_str.contains(
                "0.0 = balanced pure tape warmth; <0 = dusty lo-fi warmth, >0 = punchy tube bite [-1..1]"
            )
            && !hs_str.contains("odd-harmonic")
            && !hs_str.contains("even-order"),
        "expected plain-English --warmth-bias help in help sculpt:\n{hs_str}"
    );

    // 3. Item 6: JSON "warnings" has NO "warning: " prefix while stderr retains "warning: "
    let warn_wav = tmp.0.join("warn.wav");
    let warn_out = Command::new(&bin)
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.25",
            "--preset",
            "industrial",
            "--hits-squeeze",
            "0.8",
            "--bypass-hits-squeeze",
            "--pitch-semitones",
            "99",
            "--json",
            "-o",
            warn_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(warn_out.status.success());
    let stderr_str = String::from_utf8_lossy(&warn_out.stderr);
    assert!(
        stderr_str.contains("warning: "),
        "expected 'warning: ' prefix on stderr, got:\n{stderr_str}"
    );
    let warn_json = MiniJson::parse(std::str::from_utf8(&warn_out.stdout).unwrap()).unwrap();
    let warnings = warn_json
        .get("warnings")
        .and_then(JsonVal::as_arr)
        .expect("warnings array");
    assert!(
        warnings.len() >= 2,
        "expected >= 2 warnings, got {warnings:?}"
    );
    for w in warnings {
        let s = w.as_str().expect("string warning");
        assert!(
            !s.starts_with("warning: "),
            "JSON warning must NOT have 'warning: ' prefix: {s}"
        );
    }

    // 4. Item 6 & 16: presets --full uses KEEP_SNAP instead of CREST and emits complete Key legend
    let pf = Command::new(&bin)
        .args(["presets", "--full"])
        .output()
        .unwrap();
    assert!(pf.status.success());
    let pf_str = String::from_utf8_lossy(&pf.stdout);
    let header_line = pf_str
        .lines()
        .find(|l| l.starts_with("SLUG "))
        .expect("presets --full header");
    assert!(header_line.contains("KEEP_SNAP"));
    assert!(!header_line.contains("CREST"));
    assert!(header_line.contains("W_BIAS"));
    assert!(header_line.contains("DUCKB"));
    assert!(header_line.contains("HITS_FX"));
    assert!(header_line.contains("BLEND"));
    assert!(header_line.contains("GRIT"));
    let key_line = pf_str
        .lines()
        .find(|l| l.starts_with("Key: "))
        .expect("expected Key: legend line in presets --full");
    for col in header_line.split_whitespace() {
        assert!(
            key_line.contains(col),
            "presets --full Key: legend missing column '{col}':\n{key_line}"
        );
    }
    for mapping in [
        "KEEP_SNAP = --bypass-hits-squeeze",
        "BLEND = --blend-clash / --dissonance",
        "GRIT = --grit / --roughness",
        "SUBLK = --sub-lock / --sub-clean",
        "W_BIAS = --warmth-bias",
    ] {
        assert!(
            key_line.contains(mapping),
            "expected '{mapping}' in presets --full Key: legend:\n{key_line}"
        );
    }

    // 5. Item 8: inspect-ir --json profile schema parity with analyze --json ir_profile and analyze --fast --json profile
    let ir_path = tmp.0.join("parity.swir");
    let ana_json_out = Command::new(&bin)
        .args([
            "analyze",
            "demo:corner1",
            "--max-seconds",
            "0.35",
            "--export-ir",
            ir_path.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(ana_json_out.status.success());
    let ana_j = MiniJson::parse(std::str::from_utf8(&ana_json_out.stdout).unwrap()).unwrap();

    let ana_fast_out = Command::new(&bin)
        .args([
            "analyze",
            "demo:corner1",
            "--max-seconds",
            "0.35",
            "--fast",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(ana_fast_out.status.success());
    let ana_fast_j = MiniJson::parse(std::str::from_utf8(&ana_fast_out.stdout).unwrap()).unwrap();

    let insp_out = Command::new(&bin)
        .args(["inspect-ir", ir_path.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(insp_out.status.success());
    let insp_j = MiniJson::parse(std::str::from_utf8(&insp_out.stdout).unwrap()).unwrap();

    let ana_ir_prof = ana_j.get("ir_profile").expect("analyze ir_profile");
    let ana_fast_prof = ana_fast_j.get("profile").expect("analyze --fast profile");
    let insp_prof = insp_j.get("profile").expect("inspect-ir profile");

    assert_eq!(
        insp_prof.get("sub_cutoff_hz").and_then(JsonVal::as_f64),
        Some(100.0)
    );
    assert_eq!(
        insp_prof.get("sub_cutoff_hz").and_then(JsonVal::as_f64),
        ana_ir_prof.get("sub_cutoff_hz").and_then(JsonVal::as_f64)
    );
    assert_eq!(
        insp_prof.get("sub_cutoff_hz").and_then(JsonVal::as_f64),
        ana_fast_prof.get("sub_cutoff_hz").and_then(JsonVal::as_f64)
    );

    for hist_key in ["band_energy_histogram", "band_loudness_histogram"] {
        let a_arr = ana_ir_prof
            .get(hist_key)
            .and_then(JsonVal::as_arr)
            .expect("analyze ir_profile histogram");
        let f_arr = ana_fast_prof
            .get(hist_key)
            .and_then(JsonVal::as_arr)
            .expect("analyze --fast profile histogram");
        let i_arr = insp_prof
            .get(hist_key)
            .and_then(JsonVal::as_arr)
            .expect("inspect-ir histogram");
        assert_eq!(a_arr.len(), 48, "{hist_key} len in analyze ir_profile");
        assert_eq!(f_arr.len(), 48, "{hist_key} len in analyze --fast");
        assert_eq!(i_arr.len(), 48, "{hist_key} len in inspect-ir");
        for (idx, ((av, fv), iv)) in a_arr.iter().zip(f_arr).zip(i_arr).enumerate() {
            let a = av.as_f64().unwrap();
            let f = fv.as_f64().unwrap();
            let i = iv.as_f64().unwrap();
            assert!(
                (a - i).abs() < 1e-6 && (f - i).abs() < 1e-6,
                "{hist_key}[{idx}] mismatch between analyze ir_profile ({a}), --fast ({f}), and inspect-ir ({i})"
            );
        }
    }
}

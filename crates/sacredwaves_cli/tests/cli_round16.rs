//! Black-box CLI Round 16 acceptance and regression tests covering fresh mutation seeds, nested JSON range paths, plain-English bypass warnings, and multi-input stem-prefix rejection.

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
    Int(u64),
    Float(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(BTreeMap<String, JsonVal>),
}

impl JsonVal {
    fn as_u64(&self) -> Option<u64> {
        match self {
            JsonVal::Int(n) => Some(*n),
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
        if !s.contains(['.', 'e', 'E', '-']) {
            if let Ok(u) = s.parse::<u64>() {
                return Ok(JsonVal::Int(u));
            }
        }
        let n = s.parse::<f64>().map_err(|e| e.to_string())?;
        Ok(JsonVal::Float(n))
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
fn cli_round16_mutate_without_seed_uses_fresh_entropy_and_replays_with_seed() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r16_mutate_seed");

    // 1. sculpt --mutate 0.25 without --seed across two runs -> distinct seeds, stderr replay note, quiet suppression, exact replay
    let s1_wav = tmp.0.join("sculpt1.wav");
    let s1_patch = tmp.0.join("sculpt1.json");
    let s1 = Command::new(&bin)
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.12",
            "--mutate",
            "0.25",
            "--json",
            "--write-patch",
            s1_patch.to_str().unwrap(),
            "-o",
            s1_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        s1.status.success(),
        "sculpt run 1 failed: {}",
        String::from_utf8_lossy(&s1.stderr)
    );
    let s1_json = MiniJson::parse(String::from_utf8_lossy(&s1.stdout).trim()).unwrap();
    let seed1 = s1_json
        .get("mutation_seed")
        .and_then(JsonVal::as_u64)
        .expect("mutation_seed integer in sculpt --json");
    assert_ne!(seed1, 0, "fresh mutation_seed must be non-zero");

    let s1_err = String::from_utf8_lossy(&s1.stderr);
    let expected_s1_note = format!("Mutated (seed: {seed1} — pass --seed {seed1} to replay)");
    assert!(
        s1_err.contains(&expected_s1_note),
        "expected '{expected_s1_note}' on stderr, got:\n{s1_err}"
    );

    let s2_wav = tmp.0.join("sculpt2.wav");
    let s2 = Command::new(&bin)
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.12",
            "--mutate",
            "0.25",
            "--json",
            "-o",
            s2_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(s2.status.success());
    let s2_json = MiniJson::parse(String::from_utf8_lossy(&s2.stdout).trim()).unwrap();
    let seed2 = s2_json
        .get("mutation_seed")
        .and_then(JsonVal::as_u64)
        .expect("mutation_seed in sculpt run 2");
    assert_ne!(seed2, 0);
    assert_ne!(
        seed1, seed2,
        "two unseeded sculpt --mutate runs must produce distinct seeds ({seed1} vs {seed2})"
    );

    // Replay with --seed <seed1> reproduces exact patch and WAV bytes.
    let s1_replay_wav = tmp.0.join("sculpt1_replay.wav");
    let s1_replay_patch = tmp.0.join("sculpt1_replay.json");
    let seed1_str = seed1.to_string();
    let s1_replay = Command::new(&bin)
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.12",
            "--mutate",
            "0.25",
            "--seed",
            &seed1_str,
            "--quiet",
            "--json",
            "--write-patch",
            s1_replay_patch.to_str().unwrap(),
            "-o",
            s1_replay_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(s1_replay.status.success());
    let s1_quiet_err = String::from_utf8_lossy(&s1_replay.stderr);
    assert!(
        !s1_quiet_err.contains("Mutated (seed:"),
        "--quiet must suppress Mutated seed note on stderr, got:\n{s1_quiet_err}"
    );
    let s1_replay_json =
        MiniJson::parse(String::from_utf8_lossy(&s1_replay.stdout).trim()).unwrap();
    assert_eq!(
        s1_replay_json
            .get("mutation_seed")
            .and_then(JsonVal::as_u64),
        Some(seed1)
    );
    assert_eq!(
        fs::read_to_string(&s1_patch).unwrap(),
        fs::read_to_string(&s1_replay_patch).unwrap(),
        "sculpt replay with --seed {seed1} must reproduce identical patch"
    );
    assert_eq!(
        fs::read(&s1_wav).unwrap(),
        fs::read(&s1_replay_wav).unwrap(),
        "sculpt replay with --seed {seed1} must reproduce identical WAV bytes"
    );

    // 2. chimera --mutate 0.25 without --seed across two runs + quiet + replay
    let c1_wav = tmp.0.join("chimera1.wav");
    let c1_patch = tmp.0.join("chimera1.json");
    let c1 = Command::new(&bin)
        .args([
            "chimera",
            "demo:corner1",
            "demo:corner2",
            "--max-seconds",
            "0.12",
            "--mutate",
            "0.25",
            "--json",
            "--write-patch",
            c1_patch.to_str().unwrap(),
            "-o",
            c1_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        c1.status.success(),
        "chimera run 1 failed: {}",
        String::from_utf8_lossy(&c1.stderr)
    );
    let c1_json = MiniJson::parse(String::from_utf8_lossy(&c1.stdout).trim()).unwrap();
    let cseed1 = c1_json
        .get("mutation_seed")
        .and_then(JsonVal::as_u64)
        .expect("mutation_seed integer in chimera --json");
    assert_ne!(cseed1, 0);
    let c1_err = String::from_utf8_lossy(&c1.stderr);
    let expected_c1_note = format!("Mutated (seed: {cseed1} — pass --seed {cseed1} to replay)");
    assert!(
        c1_err.contains(&expected_c1_note),
        "expected '{expected_c1_note}' on chimera stderr, got:\n{c1_err}"
    );

    let c2_wav = tmp.0.join("chimera2.wav");
    let c2 = Command::new(&bin)
        .args([
            "chimera",
            "demo:corner1",
            "demo:corner2",
            "--max-seconds",
            "0.12",
            "--mutate",
            "0.25",
            "--json",
            "-o",
            c2_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(c2.status.success());
    let c2_json = MiniJson::parse(String::from_utf8_lossy(&c2.stdout).trim()).unwrap();
    let cseed2 = c2_json
        .get("mutation_seed")
        .and_then(JsonVal::as_u64)
        .expect("mutation_seed in chimera run 2");
    assert_ne!(cseed2, 0);
    assert_ne!(
        cseed1, cseed2,
        "two unseeded chimera --mutate runs must produce distinct seeds ({cseed1} vs {cseed2})"
    );

    let c1_replay_wav = tmp.0.join("chimera1_replay.wav");
    let c1_replay_patch = tmp.0.join("chimera1_replay.json");
    let cseed1_str = cseed1.to_string();
    let c1_replay = Command::new(&bin)
        .args([
            "chimera",
            "demo:corner1",
            "demo:corner2",
            "--max-seconds",
            "0.12",
            "--mutate",
            "0.25",
            "--seed",
            &cseed1_str,
            "--quiet",
            "--json",
            "--write-patch",
            c1_replay_patch.to_str().unwrap(),
            "-o",
            c1_replay_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(c1_replay.status.success());
    let c1_quiet_err = String::from_utf8_lossy(&c1_replay.stderr);
    assert!(
        !c1_quiet_err.contains("Mutated (seed:"),
        "chimera --quiet must suppress Mutated seed note on stderr, got:\n{c1_quiet_err}"
    );
    assert_eq!(
        fs::read_to_string(&c1_patch).unwrap(),
        fs::read_to_string(&c1_replay_patch).unwrap(),
        "chimera replay with --seed {cseed1} must reproduce identical patch"
    );
    assert_eq!(
        fs::read(&c1_wav).unwrap(),
        fs::read(&c1_replay_wav).unwrap(),
        "chimera replay with --seed {cseed1} must reproduce identical WAV bytes"
    );
}

#[test]
fn cli_round16_help_seed_disclosure_and_nested_json_ranges_table() {
    let bin = sacredwaves_bin();

    let sculpt_help = String::from_utf8(
        Command::new(&bin)
            .args(["sculpt", "--help"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let chimera_help = String::from_utf8(
        Command::new(&bin)
            .args(["chimera", "--help"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let presets_out =
        String::from_utf8(Command::new(&bin).arg("presets").output().unwrap().stdout).unwrap();

    // 1. Fresh default seed behavior disclosed on --seed <seed>
    for (name, text) in [
        ("sculpt --help", &sculpt_help),
        ("chimera --help", &chimera_help),
    ] {
        assert!(
            text.contains("--seed <seed>") && text.contains("fresh random seed per run"),
            "{name} must disclose fresh random seed per run on --seed <seed>:\n{text}"
        );
    }

    // 2. Nested JSON dot-paths in format_ranges_table() across presets, sculpt --help, chimera --help
    for (name, text) in [
        ("presets", &presets_out),
        ("sculpt --help", &sculpt_help),
        ("chimera --help", &chimera_help),
    ] {
        for needle in [
            "(JSON: macros.pitch_shift_erb)",
            "(JSON: nonlinear.squeeze_amount)",
            "(JSON: psycho.roughness_boost)",
            "(JSON: output_gain_db)",
            "(JSON: psycho.dissonance_gravity ↔ macros.blend_clash)",
            "(JSON: psycho.sub_clean_strength ↔ macros.sub_lock)",
        ] {
            assert!(
                text.contains(needle),
                "{name} format_ranges_table() missing '{needle}':\n{text}"
            );
        }
        for bare in [
            "(JSON: pitch_shift_erb)",
            "(JSON: squeeze_amount)",
            "(JSON: roughness_boost)",
        ] {
            assert!(
                !text.contains(bare),
                "{name} format_ranges_table() must not emit unnested '{bare}'"
            );
        }
    }
}

#[test]
fn cli_round16_bypass_fx_plain_english_warnings() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r16_bypass_warnings");

    let cases = [
        (
            "hits",
            vec!["--bypass-hits-fx", "--hits-warmth", "0.4"],
            "Hits Warmth Override (--hits-warmth) is bypassed because --bypass-hits-fx was passed",
        ),
        (
            "body",
            vec!["--bypass-body-fx", "--body-warmth", "0.4"],
            "Body Warmth Override (--body-warmth) is bypassed because --bypass-body-fx was passed",
        ),
        (
            "dust",
            vec!["--bypass-dust-fx", "--dust-squeeze", "0.5"],
            "Dust Squeeze Override (--dust-squeeze) is bypassed because --bypass-dust-fx was passed",
        ),
    ];

    for (tag, flags, expected_warn) in cases {
        let out_wav = tmp.0.join(format!("{tag}.wav"));
        let mut args = vec![
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.12",
            "-o",
            out_wav.to_str().unwrap(),
        ];
        args.extend_from_slice(&flags);
        let out = Command::new(&bin).args(&args).output().unwrap();
        assert!(
            out.status.success(),
            "{tag} bypass case failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(expected_warn),
            "expected plain-English warning '{expected_warn}', got:\n{stderr}"
        );
        for raw in [
            "preserve_transient_crest",
            "transient_nonlinear",
            "hits_warmth override",
            "body_warmth override",
            "dust_squeeze override",
        ] {
            assert!(
                !stderr.contains(raw),
                "stderr leaked raw struct identifier '{raw}':\n{stderr}"
            );
        }
    }
}

#[test]
fn cli_round16_sculpt_rejects_stem_prefix_on_multi_input_batch() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r16_stem_prefix");
    let out_dir = tmp.0.join("out");
    let stems_dir = tmp.0.join("stems");
    let single_stems_dir = tmp.0.join("single_stems");
    let single_wav = tmp.0.join("single.wav");
    fs::create_dir_all(&out_dir).unwrap();
    fs::create_dir_all(&stems_dir).unwrap();
    fs::create_dir_all(&single_stems_dir).unwrap();

    // 1. Multi-input sculpt with --export-stems and --stem-prefix must exit with code 2 and actionable error.
    let batch_out = Command::new(&bin)
        .args([
            "sculpt",
            "demo:corner1",
            "demo:corner2",
            "--max-seconds",
            "0.1",
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--export-stems",
            stems_dir.to_str().unwrap(),
            "--stem-prefix",
            "foo",
        ])
        .output()
        .unwrap();
    assert_eq!(
        batch_out.status.code(),
        Some(2),
        "expected exit code 2 for multi-input sculpt --export-stems --stem-prefix, got {:?}\nstderr: {}",
        batch_out.status.code(),
        String::from_utf8_lossy(&batch_out.stderr)
    );
    let stderr = String::from_utf8_lossy(&batch_out.stderr);
    assert!(
        stderr.contains("--stem-prefix")
            && stderr.contains("single input")
            && stderr.contains("--out-dir"),
        "expected actionable --stem-prefix batch error, got:\n{stderr}"
    );

    // 2. Single-input sculpt with --export-stems --stem-prefix still succeeds.
    let single_out = Command::new(&bin)
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.1",
            "-o",
            single_wav.to_str().unwrap(),
            "--export-stems",
            single_stems_dir.to_str().unwrap(),
            "--stem-prefix",
            "foo",
        ])
        .output()
        .unwrap();
    assert!(
        single_out.status.success(),
        "single-input sculpt --export-stems --stem-prefix failed: {}",
        String::from_utf8_lossy(&single_out.stderr)
    );
    for layer in ["body", "hits", "dust"] {
        assert!(
            single_stems_dir.join(format!("foo_{layer}.wav")).exists(),
            "expected single-input stem foo_{layer}.wav"
        );
    }
}

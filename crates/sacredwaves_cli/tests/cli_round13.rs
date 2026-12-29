//! Black-box CLI Round 13 acceptance and regression tests covering analyze parity, reflecting mutation, JSON stderr purity, proportional typo caps, presets legend, and --grit.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sacredwaves_core::workbench_server::serve_workbench_with_hook;
use sacredwaves_core::{save_wav, AudioBuffer, ExportBitDepth};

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
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.bytes.get(self.pos) == Some(&b'.') {
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        if matches!(self.bytes.get(self.pos), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.bytes.get(self.pos), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| e.to_string())?;
        let n: f64 = s
            .parse()
            .map_err(|e: std::num::ParseFloatError| e.to_string())?;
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
                Some(b',') => self.pos += 1,
                Some(b']') => {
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
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Obj(out));
                }
                _ => return Err(format!("expected ',' or '}}' at {}", self.pos)),
            }
        }
    }
}

fn start_server(exports_dir: &Path) -> SocketAddr {
    let (tx, rx) = mpsc::channel();
    let dir = exports_dir.to_path_buf();
    std::thread::spawn(move || {
        let _ = serve_workbench_with_hook(0, &dir, true, move |port| {
            let _ = tx.send(port);
        });
    });
    let port = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("server bound");
    format!("127.0.0.1:{port}").parse().unwrap()
}

fn post_json(addr: SocketAddr, path: &str, body: &str) -> (String, Vec<u8>) {
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut stream = TcpStream::connect(addr).unwrap();
    let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
    stream.write_all(req.as_bytes()).unwrap();
    stream.flush().unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| i + 4)
        .expect("http headers");
    (
        String::from_utf8_lossy(&raw[..split]).to_string(),
        raw[split..].to_vec(),
    )
}

fn f64_vec(arr: &[JsonVal]) -> Vec<f64> {
    arr.iter().map(|v| v.as_f64().unwrap()).collect()
}

fn assert_profiles_close(label: &str, cli_p: &JsonVal, http_p: &JsonVal, tol: f64) {
    for key in [
        "tonal_energy_ratio",
        "transient_density_hz",
        "transient_energy_ratio",
        "dust_energy_ratio",
        "mean_erb_centroid",
        "mean_centroid_hz",
        "drift_volatility",
        "roughness_index",
        "sub_bass_ratio",
        "sub_cutoff_hz",
        "spectral_spread_erb",
        "significant_partial_count",
        "sub_lr_correlation",
    ] {
        let a = cli_p
            .get(key)
            .and_then(JsonVal::as_f64)
            .unwrap_or_else(|| panic!("{label}: missing {key} in CLI profile"));
        let b = http_p
            .get(key)
            .and_then(JsonVal::as_f64)
            .unwrap_or_else(|| panic!("{label}: missing {key} in HTTP profile"));
        assert!(
            (a - b).abs() <= tol,
            "{label}.{key} mismatch: CLI={a} vs HTTP={b}"
        );
    }
    for hist_key in ["band_energy_histogram", "band_loudness_histogram"] {
        let a_v = f64_vec(cli_p.get(hist_key).and_then(JsonVal::as_arr).unwrap());
        let b_v = f64_vec(http_p.get(hist_key).and_then(JsonVal::as_arr).unwrap());
        assert_eq!(a_v.len(), 48);
        assert_eq!(b_v.len(), 48);
        for (idx, (a, b)) in a_v.iter().zip(&b_v).enumerate() {
            assert!(
                (a - b).abs() <= tol,
                "{label}.{hist_key}[{idx}] mismatch: CLI={a} vs HTTP={b}"
            );
        }
    }
}

fn assert_layer_hists_close(label: &str, cli_lh: &JsonVal, http_lh: &JsonVal, tol: f64) {
    for layer in ["tonal", "transients", "dust"] {
        let a_v = f64_vec(cli_lh.get(layer).and_then(JsonVal::as_arr).unwrap());
        let b_v = f64_vec(http_lh.get(layer).and_then(JsonVal::as_arr).unwrap());
        assert_eq!(a_v.len(), 48);
        assert_eq!(b_v.len(), 48);
        for (idx, (a, b)) in a_v.iter().zip(&b_v).enumerate() {
            assert!(
                (a - b).abs() <= tol,
                "{label}.{layer}[{idx}] mismatch: CLI={a} vs HTTP={b}"
            );
        }
    }
}

#[test]
fn cli_round13_analyze_json_full_http_parity_and_grit_wording() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r13_analyze_parity");
    let addr = start_server(&tmp.0);

    // Hot >0 dBFS synthetic WAV so bypass_ceiling=false parity is also verified
    let sr = 44_100u32;
    let len = sr as usize / 3;
    let samples: Vec<f64> = (0..len)
        .map(|i| {
            let t = i as f64 / sr as f64;
            1.6 * ((2.0 * std::f64::consts::PI * 70.0 * t).sin()
                + 0.45 * (2.0 * std::f64::consts::PI * 520.0 * t).sin())
        })
        .collect();
    let hot_wav = tmp.0.join("hot_r13.wav");
    save_wav(
        &hot_wav,
        &AudioBuffer::mono(sr, samples),
        ExportBitDepth::Float32,
    )
    .unwrap();

    let hot_str = hot_wav.to_str().unwrap();
    let cases = [
        (
            "demo_corner1",
            "demo:corner1",
            r#"{"path":"demo:corner1","slot":"host","max_seconds":0.35}"#.to_string(),
            vec!["analyze", "demo:corner1", "--max-seconds", "0.35", "--json"],
            vec![
                "analyze",
                "demo:corner1",
                "--max-seconds",
                "0.35",
                "--fast",
                "--json",
            ],
        ),
        (
            "hot_float_wav",
            hot_str,
            format!(
                r#"{{"path":"{}","slot":"hot","max_seconds":0.35}}"#,
                hot_str.replace('\\', "\\\\")
            ),
            vec!["analyze", hot_str, "--max-seconds", "0.35", "--json"],
            vec![
                "analyze",
                hot_str,
                "--max-seconds",
                "0.35",
                "--fast",
                "--json",
            ],
        ),
    ];

    for (name, _path, http_body, cli_pcm_args, cli_fast_args) in cases {
        let (h_http, b_http) = post_json(addr, "/api/analyze", &http_body);
        assert!(h_http.starts_with("HTTP/1.1 200 OK"), "{name}: {h_http}");
        let j_http = MiniJson::parse(std::str::from_utf8(&b_http).unwrap()).unwrap();

        let out_pcm = Command::new(&bin).args(&cli_pcm_args).output().unwrap();
        assert!(
            out_pcm.status.success(),
            "{name} PCM failed: {}",
            String::from_utf8_lossy(&out_pcm.stderr)
        );
        let j_pcm = MiniJson::parse(std::str::from_utf8(&out_pcm.stdout).unwrap()).unwrap();
        assert_eq!(
            j_pcm.get("energy_estimator").and_then(JsonVal::as_str),
            Some("time_domain_pcm")
        );
        assert_profiles_close(
            &format!("{name}.pcm.profile"),
            j_pcm.get("profile").unwrap(),
            j_http.get("profile").unwrap(),
            1e-6,
        );
        assert_layer_hists_close(
            &format!("{name}.pcm.layer_histograms"),
            j_pcm.get("layer_histograms").unwrap(),
            j_http.get("layer_histograms").unwrap(),
            1e-6,
        );
        assert_profiles_close(
            &format!("{name}.ir_profile"),
            j_pcm.get("ir_profile").unwrap(),
            j_http.get("ir_profile").unwrap(),
            1e-6,
        );
        assert_layer_hists_close(
            &format!("{name}.ir_layer_histograms"),
            j_pcm.get("ir_layer_histograms").unwrap(),
            j_http.get("ir_layer_histograms").unwrap(),
            1e-6,
        );
        let cli_ir_band = f64_vec(
            j_pcm
                .get("ir_band_energy_histogram")
                .and_then(JsonVal::as_arr)
                .unwrap(),
        );
        let http_ir_band = f64_vec(
            j_http
                .get("ir_band_energy_histogram")
                .and_then(JsonVal::as_arr)
                .unwrap(),
        );
        for (idx, (a, b)) in cli_ir_band.iter().zip(&http_ir_band).enumerate() {
            assert!(
                (a - b).abs() <= 1e-6,
                "{name}.ir_band_energy_histogram[{idx}] mismatch: {a} vs {b}"
            );
        }

        let cli_pct = f64_vec(
            j_pcm
                .get("layer_percentages")
                .and_then(JsonVal::as_arr)
                .unwrap(),
        );
        let http_p = j_http.get("profile").unwrap();
        let http_pct = [
            http_p
                .get("tonal_energy_ratio")
                .and_then(JsonVal::as_f64)
                .unwrap()
                * 100.0,
            http_p
                .get("transient_energy_ratio")
                .and_then(JsonVal::as_f64)
                .unwrap()
                * 100.0,
            http_p
                .get("dust_energy_ratio")
                .and_then(JsonVal::as_f64)
                .unwrap()
                * 100.0,
        ];
        for (idx, (a, b)) in cli_pct.iter().zip(http_pct).enumerate() {
            assert!(
                (a - b).abs() <= 1e-5,
                "{name}.layer_percentages[{idx}] mismatch: {a} vs {b}"
            );
        }

        // --fast mode sets profile & layer_histograms to Parseval-IR while still emitting ir_* fields
        let out_fast = Command::new(&bin).args(&cli_fast_args).output().unwrap();
        assert!(out_fast.status.success());
        let j_fast = MiniJson::parse(std::str::from_utf8(&out_fast.stdout).unwrap()).unwrap();
        assert_eq!(
            j_fast.get("energy_estimator").and_then(JsonVal::as_str),
            Some("parseval_ir_fast")
        );
        assert_profiles_close(
            &format!("{name}.fast.profile"),
            j_fast.get("profile").unwrap(),
            j_http.get("ir_profile").unwrap(),
            1e-6,
        );
        assert_layer_hists_close(
            &format!("{name}.fast.layer_histograms"),
            j_fast.get("layer_histograms").unwrap(),
            j_http.get("ir_layer_histograms").unwrap(),
            1e-6,
        );
        assert!(j_fast.get("ir_profile").is_some());
    }

    // Human text analyze uses "Tone, Grit & Texture:" and "Grit / Beating (Roughness):"
    let human = Command::new(&bin)
        .args(["analyze", "demo:corner1", "--max-seconds", "0.25"])
        .output()
        .unwrap();
    assert!(human.status.success());
    let h_str = String::from_utf8_lossy(&human.stdout);
    assert!(h_str.contains("Tone, Grit & Texture:"), "got:\n{h_str}");
    assert!(
        h_str.contains("Grit / Beating (Roughness):"),
        "got:\n{h_str}"
    );
    assert!(!h_str.contains("Texture & Partials:"), "got:\n{h_str}");
}

#[test]
fn cli_round13_chimera_boundary_reflecting_mutation() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r13_chimera_mutate");
    let out1 = tmp.0.join("mut1.wav");
    let out2 = tmp.0.join("mut2.wav");

    let run_mut = |wav: &Path| {
        Command::new(&bin)
            .args([
                "chimera",
                "demo:corner1",
                "demo:corner3",
                "--extreme",
                "--mutate",
                "0.5",
                "--mutate-all",
                "--seed",
                "42",
                "--max-seconds",
                "0.15",
                "--write-patch",
                "-",
                "-o",
                wav.to_str().unwrap(),
            ])
            .output()
            .unwrap()
    };

    let res1 = run_mut(&out1);
    assert!(
        res1.status.success(),
        "chimera --mutate failed: {}",
        String::from_utf8_lossy(&res1.stderr)
    );
    let res2 = run_mut(&out2);
    assert!(res2.status.success());

    let s1 = String::from_utf8(res1.stdout).unwrap();
    let s2 = String::from_utf8(res2.stdout).unwrap();
    assert_eq!(s1, s2, "seed 42 mutation must be deterministic");

    let j = MiniJson::parse(s1.trim()).unwrap();
    let ch = j.get("chimera").expect("chimera object in patch");
    for field in [
        "body_from_donor",
        "drift_from_donor",
        "transients_from_donor",
        "dust_from_donor",
    ] {
        let v = ch.get(field).and_then(JsonVal::as_f64).unwrap();
        assert!(
            v > 0.0 && v <= 1.0,
            "chimera.{field} with boundary reflection must be in (0, 1], got {v}"
        );
    }
    let nl = j
        .get("params")
        .and_then(|p| p.get("nonlinear"))
        .expect("nonlinear object");
    for field in ["warmth_drive", "fracture_steps"] {
        let v = nl.get(field).and_then(JsonVal::as_f64).unwrap();
        assert!(v >= 0.0, "nonlinear.{field} must stay >= 0.0, got {v}");
    }
}

#[test]
fn cli_round13_json_stderr_purity_on_error_and_warnings_on_success() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r13_json_stderr");
    let missing_out = tmp.0.join("missing_out.wav");

    // 1. Failing --json command with pre-flight --time-stretch 99 warning & --bypass-ceiling note (NO -q)
    let fail_single = Command::new(&bin)
        .args([
            "sculpt",
            "/nonexistent_sacredwaves_r13_input.wav",
            "-o",
            missing_out.to_str().unwrap(),
            "--time-stretch",
            "99",
            "--bypass-ceiling",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(fail_single.status.code(), Some(1));
    assert!(
        fail_single.stdout.is_empty(),
        "failing --json run should not write stdout, got: {}",
        String::from_utf8_lossy(&fail_single.stdout)
    );
    let err_stderr = String::from_utf8(fail_single.stderr).unwrap();
    assert!(
        !err_stderr.contains("warning:") && !err_stderr.contains("note:"),
        "failing --json stderr must not contain plain-text warning/note prefixes:\n{err_stderr}"
    );
    let err_json = MiniJson::parse(err_stderr.trim()).unwrap_or_else(|e| {
        panic!("failing --json stderr must be 100% valid JSON ({e}):\n{err_stderr}")
    });
    assert_eq!(
        err_json.get("schema_version").and_then(JsonVal::as_f64),
        Some(1.0)
    );
    assert_eq!(
        err_json
            .get("error")
            .and_then(|e| e.get("kind"))
            .and_then(JsonVal::as_str),
        Some("runtime")
    );
    let err_warns = err_json
        .get("warnings")
        .and_then(JsonVal::as_arr)
        .expect("warnings array in JSON error when pre-flight warnings buffered");
    assert!(
        err_warns
            .iter()
            .any(|w| w.as_str().is_some_and(|s| s.contains("--time-stretch"))),
        "expected --time-stretch clamp warning inside JSON error.warnings: {err_warns:?}"
    );

    // 2. Failing --continue-on-error batch where all inputs fail still yields pure JSON stderr
    let batch_dir = tmp.0.join("batch_fail");
    let fail_batch = Command::new(&bin)
        .args([
            "sculpt",
            "/nonexistent_r13_a.wav",
            "/nonexistent_r13_b.wav",
            "--out-dir",
            batch_dir.to_str().unwrap(),
            "--continue-on-error",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(fail_batch.status.code(), Some(1));
    let batch_stderr = String::from_utf8(fail_batch.stderr).unwrap();
    let batch_json = MiniJson::parse(batch_stderr.trim()).unwrap_or_else(|e| {
        panic!("batch failure stderr must be pure JSON ({e}):\n{batch_stderr}")
    });
    assert_eq!(
        batch_json
            .get("error")
            .and_then(|e| e.get("exit_code"))
            .and_then(JsonVal::as_f64),
        Some(1.0)
    );
    assert!(
        batch_json
            .get("warnings")
            .and_then(JsonVal::as_arr)
            .is_some_and(|w| w.len() >= 2),
        "expected skipped warnings in JSON error: {batch_stderr}"
    );

    // 3. Succeeding --json command without -q preserves warning:/note: on stderr AND emits JSON on stdout
    let ok_dir = tmp.0.join("batch_ok");
    let ok_out = Command::new(&bin)
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.1",
            "--time-stretch",
            "99",
            "--bypass-ceiling",
            "--out-dir",
            ok_dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(ok_out.status.success());
    let ok_stdout_json = MiniJson::parse(String::from_utf8_lossy(&ok_out.stdout).trim()).unwrap();
    let ok_warns = ok_stdout_json
        .get("warnings")
        .and_then(JsonVal::as_arr)
        .expect("warnings array in ok_stdout_json");
    assert!(
        ok_warns.iter().any(|w| w
            .as_str()
            .is_some_and(|s| s.contains("--bypass-ceiling enabled without --bit-depth"))),
        "expected --bypass-ceiling auto-32f warning in ok_stdout_json[\"warnings\"]: {ok_warns:?}"
    );
    let ok_stderr = String::from_utf8_lossy(&ok_out.stderr);
    assert!(
        ok_stderr.contains("warning: ") && !ok_stderr.contains("note: --bypass-ceiling"),
        "succeeding --json without -q must emit warning: on stderr without note: --bypass-ceiling:\n{ok_stderr}"
    );
}

#[test]
fn cli_round13_proportional_typo_suggestions_presets_full_and_grit_flag() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r13_typos_grit");

    // 1. Unrelated slugs do NOT suggest 'clean_sub' or any bogus preset/recipe
    let unk_json = Command::new(&bin)
        .args(["presets", "unknown_slug", "--json"])
        .output()
        .unwrap();
    assert_eq!(unk_json.status.code(), Some(2));
    let unk_err_str = String::from_utf8(unk_json.stderr).unwrap();
    let unk_err_json = MiniJson::parse(unk_err_str.trim()).unwrap();
    let hint = unk_err_json
        .get("error")
        .and_then(|e| e.get("hint"))
        .and_then(JsonVal::as_str)
        .unwrap_or("");
    assert!(
        !hint.contains("clean_sub") && !hint.contains("did you mean"),
        "unknown_slug must not suggest a preset, got: {hint}"
    );

    let unk_rec = Command::new(&bin)
        .args([
            "chimera",
            "demo:corner1",
            "demo:corner2",
            "--recipe",
            "totally_unrelated_recipe_name",
            "--json",
            "--out-dir",
            tmp.0.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(unk_rec.status.code(), Some(2));
    let unk_rec_json = MiniJson::parse(String::from_utf8_lossy(&unk_rec.stderr).trim()).unwrap();
    let rec_hint = unk_rec_json
        .get("error")
        .and_then(|e| e.get("hint"))
        .and_then(JsonVal::as_str)
        .unwrap_or("");
    assert!(
        !rec_hint.contains("did you mean"),
        "unrelated recipe must not suggest a recipe, got: {rec_hint}"
    );

    // 2. Real typos suggest the right preset or recipe
    for (typo, expected) in [
        ("vhs_woble", "vhs_wobble"),
        ("glss_bell", "glass_bell"),
        ("cassete", "cassette"),
    ] {
        let out = Command::new(&bin).args(["presets", typo]).output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(expected),
            "typo '{typo}' should suggest '{expected}', got:\n{stderr}"
        );
    }

    let rec_typo = Command::new(&bin)
        .args([
            "chimera",
            "demo:corner1",
            "demo:corner2",
            "--recipe",
            "body_x_drum_hit",
            "--out-dir",
            tmp.0.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(rec_typo.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&rec_typo.stderr).contains("body_x_drum_hits"),
        "recipe typo should suggest body_x_drum_hits"
    );

    // 3. presets --all --full covers every preset AND recipe table header in Key: legends
    let all_full = Command::new(&bin)
        .args(["presets", "--all", "--full"])
        .output()
        .unwrap();
    assert!(all_full.status.success());
    let all_str = String::from_utf8_lossy(&all_full.stdout);
    let key_lines: Vec<&str> = all_str.lines().filter(|l| l.starts_with("Key: ")).collect();
    assert_eq!(
        key_lines.len(),
        2,
        "expected both preset Key: and recipe Key: lines:\n{all_str}"
    );
    let recipe_header = all_str
        .lines()
        .find(|l| l.starts_with("RECIPE "))
        .expect("RECIPE header in presets --all --full");
    for col in recipe_header.split_whitespace() {
        assert!(
            key_lines[1].contains(col),
            "recipe Key: legend missing column '{col}':\n{}",
            key_lines[1]
        );
    }

    // 4. Musician-first Stage 3 flags in help and --grit execution on sculpt & chimera
    for subcmd in ["sculpt", "chimera", "stems"] {
        let h = Command::new(&bin).args(["help", subcmd]).output().unwrap();
        assert!(h.status.success());
        let hs = String::from_utf8_lossy(&h.stdout);
        assert!(
            hs.contains("--blend-clash") && hs.contains("--grit"),
            "help {subcmd} must list --blend-clash and --grit:\n{hs}"
        );
    }

    let sculpt_wav = tmp.0.join("grit_sculpt.wav");
    let sculpt_patch = tmp.0.join("grit_sculpt.json");
    let s_out = Command::new(&bin)
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.12",
            "--grit",
            "0.37",
            "--write-patch",
            sculpt_patch.to_str().unwrap(),
            "-o",
            sculpt_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        s_out.status.success(),
        "sculpt --grit failed: {}",
        String::from_utf8_lossy(&s_out.stderr)
    );
    let sj = MiniJson::parse(&fs::read_to_string(&sculpt_patch).unwrap()).unwrap();
    let s_rough = sj
        .get("params")
        .and_then(|p| p.get("psycho"))
        .and_then(|y| y.get("roughness_boost"))
        .and_then(JsonVal::as_f64)
        .unwrap();
    assert!((s_rough - 0.37).abs() < 1e-12);

    let chim_wav = tmp.0.join("grit_chimera.wav");
    let chim_patch = tmp.0.join("grit_chimera.json");
    let c_out = Command::new(&bin)
        .args([
            "chimera",
            "demo:corner1",
            "demo:corner3",
            "--max-seconds",
            "0.12",
            "--grit",
            "0.41",
            "--write-patch",
            chim_patch.to_str().unwrap(),
            "-o",
            chim_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        c_out.status.success(),
        "chimera --grit failed: {}",
        String::from_utf8_lossy(&c_out.stderr)
    );
    let cj = MiniJson::parse(&fs::read_to_string(&chim_patch).unwrap()).unwrap();
    let c_rough = cj
        .get("params")
        .and_then(|p| p.get("psycho"))
        .and_then(|y| y.get("roughness_boost"))
        .and_then(JsonVal::as_f64)
        .unwrap();
    assert!((c_rough - 0.41).abs() < 1e-12);
}

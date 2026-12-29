//! Black-box CLI integration tests moved from core suites covering Rounds 7–10 CLI parity, warnings, dBFS readouts, and flag symmetry.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sacredwaves_core::workbench_server::serve_workbench_with_hook;
use sacredwaves_core::{load_audio, save_wav, AudioBuffer, ExportBitDepth};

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

    fn as_bool(&self) -> Option<bool> {
        match self {
            JsonVal::Bool(b) => Some(*b),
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

fn start_server(exports_dir: &Path) -> SocketAddr {
    let (tx, rx) = mpsc::channel();
    let dir = exports_dir.to_path_buf();
    std::thread::spawn(move || {
        let _ = serve_workbench_with_hook(0, &dir, true, move |port| {
            let _ = tx.send(port);
        });
    });
    let port = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    format!("127.0.0.1:{port}").parse().unwrap()
}

fn http_raw(addr: SocketAddr, req: &[u8]) -> (String, Vec<u8>) {
    let mut client = TcpStream::connect(addr).unwrap();
    let _ = client.set_read_timeout(Some(Duration::from_secs(30)));
    client.write_all(req).unwrap();
    client.flush().unwrap();
    let mut raw = Vec::new();
    client.read_to_end(&mut raw).unwrap();
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| i + 4)
        .unwrap();
    (
        String::from_utf8_lossy(&raw[..split]).to_string(),
        raw[split..].to_vec(),
    )
}

fn post_json(addr: SocketAddr, path: &str, body: &str) -> (String, Vec<u8>) {
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    http_raw(addr, req.as_bytes())
}

fn extract_48_hist(arr: &[JsonVal]) -> Vec<f64> {
    assert_eq!(arr.len(), 48, "expected 48 ERB histogram bands");
    arr.iter()
        .map(|v| {
            let n = v.as_f64().expect("finite number in histogram");
            assert!(n.is_finite() && n >= 0.0, "invalid histogram bin {n}");
            n
        })
        .collect()
}

#[test]
fn cli_industrial_hits_squeeze_bypass_and_no_bypass_behavior() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r7_cli_hits");
    let run = |name: &str, extra_args: &[&str]| -> (JsonVal, String) {
        let wav = tmp.0.join(format!("{name}.wav"));
        let mut args = vec![
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.35",
            "--preset",
            "industrial",
            "--json",
            "-o",
            wav.to_str().unwrap(),
        ];
        args.extend_from_slice(extra_args);
        let out = Command::new(&bin).args(&args).output().unwrap();
        assert!(
            out.status.success(),
            "CLI sculpt ({name}) failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let parsed = MiniJson::parse(std::str::from_utf8(&out.stdout).unwrap()).unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        (parsed, stderr)
    };

    // 1. Baseline industrial preset preserves transient crest
    let (j_base, _) = run("base", &[]);
    assert_eq!(
        j_base
            .get("params")
            .and_then(|p| p.get("nonlinear"))
            .and_then(|n| n.get("preserve_transient_crest"))
            .and_then(JsonVal::as_bool),
        Some(true)
    );
    let base_hits_e = j_base
        .get("layer_energies")
        .and_then(JsonVal::as_arr)
        .unwrap()[1]
        .as_f64()
        .unwrap();
    assert!(base_hits_e > 1e-4, "expected measurable hits energy");

    // 2. Explicit --bypass-hits-squeeze alongside --hits-squeeze emits warning and skips squeeze
    let (j_bypass, stderr_bypass) = run(
        "bypass",
        &["--hits-squeeze", "0.8", "--bypass-hits-squeeze"],
    );
    assert_eq!(
        j_bypass
            .get("params")
            .and_then(|p| p.get("nonlinear"))
            .and_then(|n| n.get("preserve_transient_crest"))
            .and_then(JsonVal::as_bool),
        Some(true)
    );
    let bypass_warns = j_bypass.get("warnings").and_then(JsonVal::as_arr).unwrap();
    assert!(
        bypass_warns.iter().any(|w| {
            w.as_str()
                .is_some_and(|s| s.contains("Hits Squeeze Override (--hits-squeeze) is bypassed"))
        }),
        "expected hits_squeeze warning in JSON warnings: {bypass_warns:?}"
    );
    assert!(
        stderr_bypass.contains("Hits Squeeze Override (--hits-squeeze) is bypassed"),
        "expected hits_squeeze warning on stderr: {stderr_bypass}"
    );
    let bypass_hits_e = j_bypass
        .get("layer_energies")
        .and_then(JsonVal::as_arr)
        .unwrap()[1]
        .as_f64()
        .unwrap();
    assert!(
        (bypass_hits_e - base_hits_e).abs() <= 1e-6,
        "bypassed hits_squeeze should keep hits energy unchanged: base={base_hits_e}, bypass={bypass_hits_e}"
    );

    // 3. --hits-squeeze without --bypass-hits-squeeze auto-clears preserve_transient_crest and squeezes hits
    let (j_auto, stderr_auto) = run("auto", &["--hits-squeeze", "0.8"]);
    assert_eq!(
        j_auto
            .get("params")
            .and_then(|p| p.get("nonlinear"))
            .and_then(|n| n.get("preserve_transient_crest"))
            .and_then(JsonVal::as_bool),
        Some(false)
    );
    let auto_warns = j_auto.get("warnings").and_then(JsonVal::as_arr).unwrap();
    assert!(
        !auto_warns.iter().any(|w| {
            w.as_str()
                .is_some_and(|s| s.contains("Hits Squeeze Override (--hits-squeeze) is bypassed"))
        }),
        "unexpected hits_squeeze bypass warning when auto-cleared: {auto_warns:?}"
    );
    assert!(!stderr_auto.contains("Hits Squeeze Override (--hits-squeeze) is bypassed"));
    let auto_hits_e = j_auto
        .get("layer_energies")
        .and_then(JsonVal::as_arr)
        .unwrap()[1]
        .as_f64()
        .unwrap();
    assert!(
        (auto_hits_e - base_hits_e).abs() > 0.05 * base_hits_e,
        "expected hits energy to squeeze (change under dynamic compression + makeup) when auto-cleared: base={base_hits_e}, auto={auto_hits_e}"
    );

    // 4. Explicit --no-bypass-hits-squeeze clears preserve_transient_crest and matches auto-clear squeeze
    let (j_nobypass, stderr_nobypass) = run(
        "nobypass",
        &["--hits-squeeze", "0.8", "--no-bypass-hits-squeeze"],
    );
    assert_eq!(
        j_nobypass
            .get("params")
            .and_then(|p| p.get("nonlinear"))
            .and_then(|n| n.get("preserve_transient_crest"))
            .and_then(JsonVal::as_bool),
        Some(false)
    );
    assert!(!stderr_nobypass.contains("Hits Squeeze Override (--hits-squeeze) is bypassed"));
    let nobypass_hits_e = j_nobypass
        .get("layer_energies")
        .and_then(JsonVal::as_arr)
        .unwrap()[1]
        .as_f64()
        .unwrap();
    assert!(
        (nobypass_hits_e - auto_hits_e).abs() <= 1e-6
            && (nobypass_hits_e - base_hits_e).abs() > 0.05 * base_hits_e,
        "expected --no-bypass-hits-squeeze to match squeezed hits energy: base={base_hits_e}, auto={auto_hits_e}, nobypass={nobypass_hits_e}"
    );
}

#[test]
fn cli_analyze_json_and_http_analyze_parity_pcm_and_fast() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r7_analyze_parity");
    let addr = start_server(&tmp.0);

    let (h_http, b_http) = post_json(
        addr,
        "/api/analyze",
        r#"{"path":"demo:corner1","slot":"host","max_seconds":0.35}"#,
    );
    assert!(h_http.starts_with("HTTP/1.1 200 OK"));
    let j_http = MiniJson::parse(std::str::from_utf8(&b_http).unwrap()).unwrap();
    assert_eq!(
        j_http
            .get("profile")
            .and_then(|p| p.get("sub_cutoff_hz"))
            .and_then(JsonVal::as_f64),
        Some(100.0)
    );
    let http_lh = j_http.get("layer_histograms").unwrap();
    let http_tonal = extract_48_hist(http_lh.get("tonal").and_then(JsonVal::as_arr).unwrap());
    let http_trans = extract_48_hist(http_lh.get("transients").and_then(JsonVal::as_arr).unwrap());
    let http_dust = extract_48_hist(http_lh.get("dust").and_then(JsonVal::as_arr).unwrap());
    let http_ir_hist = extract_48_hist(
        j_http
            .get("ir_band_energy_histogram")
            .and_then(JsonVal::as_arr)
            .unwrap(),
    );

    // 1. Default PCM mode: sacredwaves analyze demo:corner1 --max-seconds 0.35 --json
    let out_pcm = Command::new(&bin)
        .args(["analyze", "demo:corner1", "--max-seconds", "0.35", "--json"])
        .output()
        .unwrap();
    assert!(
        out_pcm.status.success(),
        "CLI analyze PCM failed: {}",
        String::from_utf8_lossy(&out_pcm.stderr)
    );
    let j_pcm = MiniJson::parse(std::str::from_utf8(&out_pcm.stdout).unwrap()).unwrap();
    assert_eq!(
        j_pcm
            .get("profile")
            .and_then(|p| p.get("sub_cutoff_hz"))
            .and_then(JsonVal::as_f64),
        Some(100.0)
    );
    let pcm_lh = j_pcm.get("layer_histograms").unwrap();
    let pcm_tonal = extract_48_hist(pcm_lh.get("tonal").and_then(JsonVal::as_arr).unwrap());
    let pcm_trans = extract_48_hist(pcm_lh.get("transients").and_then(JsonVal::as_arr).unwrap());
    let pcm_dust = extract_48_hist(pcm_lh.get("dust").and_then(JsonVal::as_arr).unwrap());
    let pcm_total_sum: f64 = pcm_tonal.iter().chain(&pcm_trans).chain(&pcm_dust).sum();
    assert!(
        (pcm_total_sum - 1.0).abs() < 1e-4,
        "PCM layer_histograms sum should normalize to 1.0, got {pcm_total_sum}"
    );
    let cli_pcm_hist = extract_48_hist(
        j_pcm
            .get("profile")
            .and_then(|p| p.get("band_energy_histogram"))
            .and_then(JsonVal::as_arr)
            .unwrap(),
    );
    let http_pcm_hist = extract_48_hist(
        j_http
            .get("profile")
            .and_then(|p| p.get("band_energy_histogram"))
            .and_then(JsonVal::as_arr)
            .unwrap(),
    );
    for (a, b) in cli_pcm_hist.iter().zip(&http_pcm_hist) {
        assert!(
            (a - b).abs() < 1e-6,
            "CLI vs HTTP PCM band_energy_histogram mismatch: {a} vs {b}"
        );
    }
    for (layer, cli_vec, http_vec) in [
        ("tonal", &pcm_tonal, &http_tonal),
        ("transients", &pcm_trans, &http_trans),
        ("dust", &pcm_dust, &http_dust),
    ] {
        for (band, (a, b)) in cli_vec.iter().zip(http_vec).enumerate() {
            assert!(
                (a - b).abs() < 1e-6,
                "CLI vs HTTP PCM layer_histograms {layer}[{band}] mismatch: {a} vs {b}"
            );
        }
    }
    let cli_ir_hist = extract_48_hist(
        j_pcm
            .get("ir_band_energy_histogram")
            .and_then(JsonVal::as_arr)
            .unwrap(),
    );
    let cli_ir_profile_hist = extract_48_hist(
        j_pcm
            .get("ir_profile")
            .and_then(|p| p.get("band_energy_histogram"))
            .and_then(JsonVal::as_arr)
            .unwrap(),
    );
    for (a, b) in cli_ir_hist.iter().zip(&http_ir_hist) {
        assert!(
            (a - b).abs() < 1e-5,
            "CLI vs HTTP ir_band_energy_histogram mismatch: {a} vs {b}"
        );
    }
    for (a, b) in cli_ir_profile_hist.iter().zip(&http_ir_hist) {
        assert!(
            (a - b).abs() < 1e-5,
            "CLI vs HTTP ir_profile.band_energy_histogram mismatch: {a} vs {b}"
        );
    }

    // 2. --fast IR mode: sacredwaves analyze demo:corner1 --max-seconds 0.35 --fast --json
    let out_fast = Command::new(&bin)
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
    assert!(
        out_fast.status.success(),
        "CLI analyze --fast failed: {}",
        String::from_utf8_lossy(&out_fast.stderr)
    );
    let j_fast = MiniJson::parse(std::str::from_utf8(&out_fast.stdout).unwrap()).unwrap();
    assert_eq!(
        j_fast
            .get("profile")
            .and_then(|p| p.get("sub_cutoff_hz"))
            .and_then(JsonVal::as_f64),
        Some(100.0)
    );
    let fast_lh = j_fast.get("layer_histograms").unwrap();
    let fast_tonal = extract_48_hist(fast_lh.get("tonal").and_then(JsonVal::as_arr).unwrap());
    let fast_trans = extract_48_hist(fast_lh.get("transients").and_then(JsonVal::as_arr).unwrap());
    let fast_dust = extract_48_hist(fast_lh.get("dust").and_then(JsonVal::as_arr).unwrap());

    let http_ir_lh = j_http.get("ir_layer_histograms").unwrap();
    let http_ir_tonal = extract_48_hist(http_ir_lh.get("tonal").and_then(JsonVal::as_arr).unwrap());
    let http_ir_trans = extract_48_hist(
        http_ir_lh
            .get("transients")
            .and_then(JsonVal::as_arr)
            .unwrap(),
    );
    let http_ir_dust = extract_48_hist(http_ir_lh.get("dust").and_then(JsonVal::as_arr).unwrap());

    for (layer, cli_vec, http_vec) in [
        ("tonal", &fast_tonal, &http_ir_tonal),
        ("transients", &fast_trans, &http_ir_trans),
        ("dust", &fast_dust, &http_ir_dust),
    ] {
        for (band, (a, b)) in cli_vec.iter().zip(http_vec).enumerate() {
            assert!(
                (a - b).abs() < 1e-5,
                "CLI --fast vs HTTP /api/analyze ir_layer_histograms {layer}[{band}] mismatch: {a} vs {b}"
            );
        }
    }

    // 3. HTTP /api/analyze PCM layer_histograms & profile match identity POST /api/preview?telemetry=json
    let (h_prev, b_prev) = post_json(
        addr,
        "/api/preview?telemetry=json",
        r#"{"mode":"single","host_id":"host"}"#,
    );
    assert!(h_prev.starts_with("HTTP/1.1 200 OK"));
    let j_prev = MiniJson::parse(std::str::from_utf8(&b_prev).unwrap()).unwrap();
    let prev_lh = j_prev.get("layer_histograms").unwrap();
    let prev_tonal = extract_48_hist(prev_lh.get("tonal").and_then(JsonVal::as_arr).unwrap());
    let prev_trans = extract_48_hist(prev_lh.get("transients").and_then(JsonVal::as_arr).unwrap());
    let prev_dust = extract_48_hist(prev_lh.get("dust").and_then(JsonVal::as_arr).unwrap());
    for (layer, a_vec, p_vec) in [
        ("tonal", &http_tonal, &prev_tonal),
        ("transients", &http_trans, &prev_trans),
        ("dust", &http_dust, &prev_dust),
    ] {
        for (band, (a, p)) in a_vec.iter().zip(p_vec).enumerate() {
            assert!(
                (a - p).abs() < 1e-9,
                "HTTP /api/analyze vs identity /api/preview {layer}[{band}] mismatch: {a} vs {p}"
            );
        }
    }

    let ana_prof = j_http.get("profile").unwrap();
    let prev_prof = j_prev.get("sculpted_profile").unwrap();
    let prev_ratios = j_prev
        .get("sculpted_ratios")
        .and_then(JsonVal::as_arr)
        .unwrap();
    assert!(
        (ana_prof
            .get("tonal_energy_ratio")
            .and_then(JsonVal::as_f64)
            .unwrap()
            - prev_ratios[0].as_f64().unwrap())
        .abs()
            < 1e-9
    );
    assert!(
        (ana_prof
            .get("transient_energy_ratio")
            .and_then(JsonVal::as_f64)
            .unwrap()
            - prev_ratios[1].as_f64().unwrap())
        .abs()
            < 1e-9
    );
    assert!(
        (ana_prof
            .get("dust_energy_ratio")
            .and_then(JsonVal::as_f64)
            .unwrap()
            - prev_ratios[2].as_f64().unwrap())
        .abs()
            < 1e-9
    );
    assert!(
        (ana_prof
            .get("sub_bass_ratio")
            .and_then(JsonVal::as_f64)
            .unwrap()
            - prev_prof
                .get("sub_bass_ratio")
                .and_then(JsonVal::as_f64)
                .unwrap())
        .abs()
            < 1e-9
    );
    assert!(
        (ana_prof
            .get("mean_erb_centroid")
            .and_then(JsonVal::as_f64)
            .unwrap()
            - prev_prof
                .get("centroid_erb")
                .and_then(JsonVal::as_f64)
                .unwrap())
        .abs()
            < 1e-9
    );
    assert!(
        (ana_prof
            .get("spectral_spread_erb")
            .and_then(JsonVal::as_f64)
            .unwrap()
            - prev_prof
                .get("spread_erb")
                .and_then(JsonVal::as_f64)
                .unwrap())
        .abs()
            < 1e-9
    );
}

#[test]
fn cli_round9_analyze_dbfs_help_mirrors_and_transients_symmetry() {
    let bin = sacredwaves_bin();

    // 1. analyze reports Dust Level in dBFS (RMS ...) while keeping JSON dust_rms intact
    let ana = Command::new(&bin)
        .args(["analyze", "demo:corner1", "--max-seconds", "0.2"])
        .output()
        .unwrap();
    assert!(ana.status.success());
    let ana_str = String::from_utf8_lossy(&ana.stdout);
    assert!(
        ana_str.contains("Dust Level ") && ana_str.contains(" dBFS (RMS "),
        "expected Dust Level dBFS readout in analyze stdout, got:\n{ana_str}"
    );

    let ana_json = Command::new(&bin)
        .args(["analyze", "demo:corner1", "--max-seconds", "0.2", "--json"])
        .output()
        .unwrap();
    assert!(ana_json.status.success());
    let aj = MiniJson::parse(String::from_utf8_lossy(&ana_json.stdout).trim()).unwrap();
    assert!(aj
        .get("anatomy")
        .and_then(|a| a.get("dust_rms"))
        .and_then(JsonVal::as_f64)
        .is_some());

    // 2. help sculpt shows mirrored JSON keys & distinct hits-fx vs hits-squeeze pairs
    let hs = Command::new(&bin)
        .args(["help", "sculpt"])
        .output()
        .unwrap();
    assert!(hs.status.success());
    let hs_str = String::from_utf8_lossy(&hs.stdout);
    for needle in [
        "(JSON: psycho.dissonance_gravity ↔ macros.blend_clash)",
        "(JSON: psycho.sub_clean_strength ↔ macros.sub_lock)",
        "--no-bypass-hits-fx",
        "--no-preserve-transients",
        "--no-bypass-hits-squeeze",
    ] {
        assert!(
            hs_str.contains(needle),
            "expected '{needle}' in help sculpt output:\n{hs_str}"
        );
    }

    for subcmd in ["chimera", "stems"] {
        let h = Command::new(&bin).args(["help", subcmd]).output().unwrap();
        assert!(h.status.success());
        let h_str = String::from_utf8_lossy(&h.stdout);
        assert!(
            h_str.contains("--no-bypass-hits-fx"),
            "expected --no-bypass-hits-fx in help {subcmd}"
        );
    }

    // 3. sculpt --preset 03_per_layer_squeeze_warmth --no-preserve-transients vs --no-bypass-hits-squeeze
    struct SymmetryCase {
        name: &'static str,
        extra: &'static [&'static str],
        expect_crest: bool,
        expect_trans_nl: f64,
    }
    let cases = [
        SymmetryCase {
            name: "preset03_base",
            extra: &[],
            expect_crest: false,
            expect_trans_nl: 0.0,
        },
        SymmetryCase {
            name: "no_preserve_transients",
            extra: &["--no-preserve-transients"],
            expect_crest: false,
            expect_trans_nl: 1.0,
        },
        SymmetryCase {
            name: "no_bypass_hits_fx",
            extra: &["--no-bypass-hits-fx"],
            expect_crest: false,
            expect_trans_nl: 1.0,
        },
        SymmetryCase {
            name: "no_bypass_hits_squeeze",
            extra: &["--no-bypass-hits-squeeze"],
            expect_crest: false,
            expect_trans_nl: 0.0,
        },
        SymmetryCase {
            name: "preserve_then_no_preserve",
            extra: &["--preserve-transients", "--no-preserve-transients"],
            expect_crest: false,
            expect_trans_nl: 1.0,
        },
        SymmetryCase {
            name: "no_preserve_then_hits_fx_zero",
            extra: &["--no-preserve-transients", "--hits-fx", "0"],
            expect_crest: false,
            expect_trans_nl: 0.0,
        },
    ];

    let tmp = TempDirGuard::new("sacredwaves_r9_cli_sym");
    for case in &cases {
        let out_wav = tmp.0.join(format!("{}.wav", case.name));
        let mut args = vec![
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.15",
            "--preset",
            "03_per_layer_squeeze_warmth",
            "--write-patch",
            "-",
            "-o",
            out_wav.to_str().unwrap(),
        ];
        args.extend_from_slice(case.extra);
        let out = Command::new(&bin).args(&args).output().unwrap();
        assert!(
            out.status.success(),
            "case {} failed: {}",
            case.name,
            String::from_utf8_lossy(&out.stderr)
        );
        let parsed = MiniJson::parse(String::from_utf8_lossy(&out.stdout).trim()).unwrap();
        let nl = parsed
            .get("params")
            .unwrap_or(&parsed)
            .get("nonlinear")
            .unwrap();
        assert_eq!(
            nl.get("preserve_transient_crest")
                .and_then(JsonVal::as_bool),
            Some(case.expect_crest),
            "case {} preserve_transient_crest mismatch",
            case.name
        );
        let got_nl = nl
            .get("transient_nonlinear")
            .and_then(JsonVal::as_f64)
            .unwrap();
        assert!(
            (got_nl - case.expect_trans_nl).abs() < 1e-9,
            "case {} transient_nonlinear mismatch: expected {}, got {got_nl}",
            case.name,
            case.expect_trans_nl
        );
    }
}

#[test]
fn cli_round10_readouts_os_tip_json_and_sub_lock_warmth() {
    let bin = sacredwaves_bin();
    let tmp = TempDirGuard::new("sacredwaves_r10_cli");

    let assert_human_readout = |label: &str, stdout: &str| {
        assert!(
            stdout.contains("Peak ")
                && stdout.contains(" dBFS (before limiter ")
                && stdout.contains(" dBFS) · RMS ")
                && stdout.contains(" dBFS · Punch (Crest) ")
                && stdout.contains(" dB · Clipped: ")
                && stdout.contains(" · Over 0 dBFS: ")
                && stdout.contains(" · Limited: "),
            "{label} human-readable stdout missing Round 10 readout fields:\n{stdout}"
        );
        assert!(
            !stdout.contains("pre-ceil") && !stdout.contains("over0="),
            "{label} stdout must not contain stale 'pre-ceil' or 'over0=':\n{stdout}"
        );
    };

    // 1. sculpt human-readable stdout + OS-aware Tip + --json stability (P02, P14, P25)
    let sculpt_wav = tmp.0.join("sculpt_out.wav");
    let sculpt_human = Command::new(&bin)
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.2",
            "--preset",
            "09_dusty_lofi_cassette",
            "-o",
            sculpt_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        sculpt_human.status.success(),
        "sculpt human failed: {}",
        String::from_utf8_lossy(&sculpt_human.stderr)
    );
    let sculpt_str = String::from_utf8_lossy(&sculpt_human.stdout);
    assert_human_readout("sculpt", &sculpt_str);

    #[cfg(target_os = "macos")]
    let expected_tip = "afplay / your audio player";
    #[cfg(target_os = "linux")]
    let expected_tip = "aplay / xdg-open / your audio player";
    #[cfg(target_os = "windows")]
    let expected_tip = "start / your audio player";
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    let expected_tip = "your audio player";
    assert!(
        sculpt_str.contains(&format!(
            "Tip: audition '{}' with {expected_tip}",
            sculpt_wav.display()
        )),
        "expected OS-aware Tip '{expected_tip}' in sculpt stdout:\n{sculpt_str}"
    );
    #[cfg(not(target_os = "macos"))]
    assert!(
        !sculpt_str.contains("afplay"),
        "non-macOS Tip must not mention afplay:\n{sculpt_str}"
    );

    let sculpt_json_wav = tmp.0.join("sculpt_json.wav");
    let sculpt_json = Command::new(&bin)
        .args([
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.2",
            "--preset",
            "09_dusty_lofi_cassette",
            "--json",
            "-o",
            sculpt_json_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(sculpt_json.status.success());
    let sj = MiniJson::parse(String::from_utf8_lossy(&sculpt_json.stdout).trim()).unwrap();
    assert_eq!(
        sj.get("schema_version").and_then(JsonVal::as_f64),
        Some(1.0)
    );
    assert!(sj.get("peak_dbfs").and_then(JsonVal::as_f64).is_some());
    assert!(sj.get("rms_dbfs").and_then(JsonVal::as_f64).is_some());
    assert!(sj
        .get("crest_factor_db")
        .and_then(JsonVal::as_f64)
        .is_some());
    assert!(sj
        .get("pre_ceiling_peak_dbfs")
        .and_then(JsonVal::as_f64)
        .is_some());
    assert!(sj
        .get("over_0dbfs_samples")
        .and_then(JsonVal::as_f64)
        .is_some());

    // 2. chimera human-readable stdout + --json stability (P02, P25)
    let chimera_wav = tmp.0.join("chimera_out.wav");
    let chimera_human = Command::new(&bin)
        .args([
            "chimera",
            "demo:corner1",
            "demo:corner2",
            "--max-seconds",
            "0.2",
            "--body",
            "0.4",
            "-o",
            chimera_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        chimera_human.status.success(),
        "chimera human failed: {}",
        String::from_utf8_lossy(&chimera_human.stderr)
    );
    let chimera_str = String::from_utf8_lossy(&chimera_human.stdout);
    assert_human_readout("chimera", &chimera_str);

    let chimera_json_wav = tmp.0.join("chimera_json.wav");
    let chimera_json = Command::new(&bin)
        .args([
            "chimera",
            "demo:corner1",
            "demo:corner2",
            "--max-seconds",
            "0.2",
            "--body",
            "0.4",
            "--json",
            "-o",
            chimera_json_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(chimera_json.status.success());
    let cj = MiniJson::parse(String::from_utf8_lossy(&chimera_json.stdout).trim()).unwrap();
    assert_eq!(
        cj.get("schema_version").and_then(JsonVal::as_f64),
        Some(1.0)
    );
    assert!(cj.get("chimera").is_some());
    assert!(cj.get("peak_dbfs").and_then(JsonVal::as_f64).is_some());
    assert!(cj.get("rms_dbfs").and_then(JsonVal::as_f64).is_some());
    assert!(cj
        .get("crest_factor_db")
        .and_then(JsonVal::as_f64)
        .is_some());

    // 3. P05 CLI: 100% Sub-Bass Lock + warmth (0.8) keeps < cutoff_hz sub-bass intact
    let sr = 44_100u32;
    let n_frames = (0.5 * sr as f64) as usize;
    let fade = (0.03 * sr as f64) as usize;
    let sub_samples: Vec<f64> = (0..n_frames)
        .map(|i| {
            let t = i as f64 / sr as f64;
            let env = if i < fade {
                0.5 * (1.0 - (std::f64::consts::PI * i as f64 / fade as f64).cos())
            } else if i + fade >= n_frames {
                let k = n_frames - 1 - i;
                0.5 * (1.0 - (std::f64::consts::PI * k as f64 / fade as f64).cos())
            } else {
                1.0
            };
            0.7 * env * (2.0 * std::f64::consts::PI * 55.0 * t).sin()
        })
        .collect();
    let sub_in_wav = tmp.0.join("sub_55hz.wav");
    save_wav(
        &sub_in_wav,
        &AudioBuffer::mono(sr, sub_samples),
        ExportBitDepth::Float32,
    )
    .unwrap();

    let run_sub = |name: &str, extra: &[&str]| -> AudioBuffer {
        let out_wav = tmp.0.join(format!("{name}.wav"));
        let mut args = vec![
            "sculpt",
            sub_in_wav.to_str().unwrap(),
            "--solo",
            "body",
            "--bit-depth",
            "32f",
            "-o",
            out_wav.to_str().unwrap(),
        ];
        args.extend_from_slice(extra);
        let out = Command::new(&bin).args(&args).output().unwrap();
        assert!(
            out.status.success(),
            "sub_lock run {name} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        load_audio(out_wav.to_str().unwrap()).unwrap()
    };

    let locked_unwarmed = run_sub(
        "sub_locked_unwarmed",
        &[
            "--warmth",
            "0",
            "--sub-clean",
            "1.0",
            "--sub-clean-cutoff",
            "100",
        ],
    );
    let locked_warmed = run_sub(
        "sub_locked_warmed",
        &[
            "--warmth",
            "0.8",
            "--warmth-bias",
            "-0.7",
            "--sub-clean",
            "1.0",
            "--sub-clean-cutoff",
            "100",
        ],
    );
    let unlocked_unwarmed = run_sub(
        "sub_unlocked_unwarmed",
        &[
            "--warmth",
            "0",
            "--sub-clean",
            "0.0",
            "--sub-clean-cutoff",
            "100",
        ],
    );
    let unlocked_warmed = run_sub(
        "sub_unlocked_warmed",
        &[
            "--warmth",
            "0.8",
            "--warmth-bias",
            "-0.7",
            "--sub-clean",
            "0.0",
            "--sub-clean-cutoff",
            "100",
        ],
    );

    let max_diff = |a: &AudioBuffer, b: &AudioBuffer| -> f64 {
        a.channels[0]
            .iter()
            .zip(&b.channels[0])
            .map(|(x, y)| (x - y).abs())
            .fold(0.0_f64, f64::max)
    };
    let locked_diff = max_diff(&locked_warmed, &locked_unwarmed);
    let unlocked_diff = max_diff(&unlocked_warmed, &unlocked_unwarmed);
    assert!(
        locked_diff <= 1e-4 && locked_diff * 50.0 < unlocked_diff,
        "100% Sub-Bass Lock must keep <100 Hz sub-bass intact under warmth 0.8 (locked_diff={locked_diff}, unlocked_diff={unlocked_diff})"
    );
    assert!(
        unlocked_diff > 1e-3,
        "0% Sub-Bass Lock should allow warmth 0.8 to saturate 55 Hz sub-bass (unlocked_diff={unlocked_diff})"
    );
}

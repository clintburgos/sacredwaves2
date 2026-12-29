//! Black-box CLI Round 32 acceptance and regression tests covering exact 14-key anatomy symmetry across CLI analyze, fast analyze, inspect-ir, and HTTP workbench responses.

#![warn(missing_docs)]

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sacredwaves_core::workbench_server::serve_workbench_with_hook;

fn sacredwaves_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_sacredwaves"))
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

    fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Arr(a) => Some(a),
            _ => None,
        }
    }

    fn as_obj(&self) -> Option<&BTreeMap<String, JsonVal>> {
        match self {
            JsonVal::Obj(m) => Some(m),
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

fn post_json(addr: SocketAddr, path: &str, body: &str) -> (String, String) {
    let mut client = TcpStream::connect(addr).unwrap();
    let _ = client.set_read_timeout(Some(Duration::from_secs(30)));
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    client.write_all(req.as_bytes()).unwrap();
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
        String::from_utf8_lossy(&raw[split..]).to_string(),
    )
}

fn assert_canonical_14_anatomy_keys(root: &JsonVal, context: &str) -> Vec<String> {
    let anatomy = root
        .get("anatomy")
        .and_then(JsonVal::as_obj)
        .unwrap_or_else(|| panic!("{context} missing anatomy object"));

    let mut expected = vec![
        "fft_size",
        "hop_size",
        "num_bands",
        "num_frames",
        "partial_count",
        "tonal_track_count",
        "partial_point_count",
        "significant_partial_count",
        "transient_count",
        "transient_event_count",
        "dust_rms",
        "band_center_hz",
        "band_center_erb",
        "band_bandwidth_hz",
    ];
    expected.sort_unstable();

    let keys: Vec<String> = anatomy.keys().cloned().collect();
    assert_eq!(
        keys.len(),
        14,
        "{context} expected 14 anatomy keys: {keys:?}"
    );
    let key_refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    assert_eq!(
        key_refs, expected,
        "{context} anatomy keys mismatch canonical 14-key contract"
    );

    assert_eq!(
        anatomy["partial_count"], anatomy["tonal_track_count"],
        "{context} partial_count must equal tonal_track_count"
    );
    assert_eq!(
        anatomy["transient_count"], anatomy["transient_event_count"],
        "{context} transient_count must equal transient_event_count"
    );

    let num_bands = anatomy["num_bands"]
        .as_f64()
        .unwrap_or_else(|| panic!("{context} num_bands not numeric")) as usize;
    assert!(num_bands > 0, "{context} num_bands must be > 0");

    for grid_key in ["band_center_hz", "band_center_erb", "band_bandwidth_hz"] {
        let arr = anatomy[grid_key]
            .as_arr()
            .unwrap_or_else(|| panic!("{context} {grid_key} not array"));
        assert!(!arr.is_empty(), "{context} {grid_key} must be non-empty");
        assert_eq!(
            arr.len(),
            num_bands,
            "{context} {grid_key} len ({}) != num_bands ({num_bands})",
            arr.len()
        );
    }

    keys
}

#[test]
fn cli_round32_p11_exact_14_key_anatomy_symmetry() {
    let tmp = TempDirGuard::new("sacredwaves_cli_r32");
    let swir_path = tmp.0.join("corner1.swir");
    let swir_str = swir_path.to_str().expect("valid temp swir path");

    // 1. sacredwaves analyze demo:corner1 --json (and export .swir)
    let (c_an, o_an, e_an) =
        run_cli(&["analyze", "demo:corner1", "--export-ir", swir_str, "--json"]);
    assert_eq!(c_an, 0, "analyze --json stderr: {e_an}");
    let j_an = MiniJson::parse(o_an.trim()).expect("parse analyze --json");
    let keys_an = assert_canonical_14_anatomy_keys(&j_an, "analyze demo:corner1 --json");

    // 2. sacredwaves analyze demo:corner1 --fast --json
    let (c_fast, o_fast, e_fast) = run_cli(&["analyze", "demo:corner1", "--fast", "--json"]);
    assert_eq!(c_fast, 0, "analyze --fast --json stderr: {e_fast}");
    let j_fast = MiniJson::parse(o_fast.trim()).expect("parse analyze --fast --json");
    let keys_fast = assert_canonical_14_anatomy_keys(&j_fast, "analyze demo:corner1 --fast --json");
    assert_eq!(keys_an, keys_fast);

    // 3. sacredwaves inspect-ir <file.swir> --json
    assert!(swir_path.is_file(), "expected exported .swir file");
    let (c_ir, o_ir, e_ir) = run_cli(&["inspect-ir", swir_str, "--json"]);
    assert_eq!(c_ir, 0, "inspect-ir --json stderr: {e_ir}");
    let j_ir = MiniJson::parse(o_ir.trim()).expect("parse inspect-ir --json");
    let keys_ir = assert_canonical_14_anatomy_keys(&j_ir, "inspect-ir --json");
    assert_eq!(keys_an, keys_ir);

    // 4. Live HTTP POST /api/analyze 14-key parity
    let addr = start_server(&tmp.0);
    let (http_hdrs, http_body) = post_json(
        addr,
        "/api/analyze",
        r#"{"path":"demo:corner1","slot":"host"}"#,
    );
    assert!(
        http_hdrs.starts_with("HTTP/1.1 200 OK"),
        "HTTP /api/analyze failed: {http_hdrs}"
    );
    let j_http = MiniJson::parse(http_body.trim()).expect("parse HTTP /api/analyze JSON");
    let keys_http = assert_canonical_14_anatomy_keys(&j_http, "HTTP POST /api/analyze");
    assert_eq!(keys_an, keys_http);

    // Cross-check exact value parity between CLI analyze --json and HTTP POST /api/analyze
    let a_cli = j_an.get("anatomy").unwrap().as_obj().unwrap();
    let a_http = j_http.get("anatomy").unwrap().as_obj().unwrap();
    for key in [
        "fft_size",
        "hop_size",
        "num_bands",
        "num_frames",
        "partial_count",
        "tonal_track_count",
        "partial_point_count",
        "significant_partial_count",
        "transient_count",
        "transient_event_count",
    ] {
        assert_eq!(
            a_cli[key], a_http[key],
            "CLI vs HTTP anatomy['{key}'] value mismatch"
        );
    }

    // 5. Optional Node stdin Object.keys(...).sort() 14-for-14 verification when node is available
    let node_ver = Command::new("node").arg("--version").output();
    if let Ok(ver) = node_ver {
        if ver.status.success() {
            let js = r#"
const assert = require('assert');
const cli = JSON.parse(process.env.SW_CLI_JSON);
const fast = JSON.parse(process.env.SW_FAST_JSON);
const ir = JSON.parse(process.env.SW_IR_JSON);
const http = JSON.parse(process.env.SW_HTTP_JSON);
const cliKeys = Object.keys(cli.anatomy).sort();
assert.strictEqual(cliKeys.length, 14);
assert.deepStrictEqual(Object.keys(fast.anatomy).sort(), cliKeys);
assert.deepStrictEqual(Object.keys(ir.anatomy).sort(), cliKeys);
assert.deepStrictEqual(Object.keys(http.anatomy).sort(), cliKeys);
for (const doc of [cli, fast, ir, http]) {
  const a = doc.anatomy;
  assert(a.num_bands > 0);
  assert.strictEqual(a.band_center_hz.length, a.num_bands);
  assert.strictEqual(a.band_center_erb.length, a.num_bands);
  assert.strictEqual(a.band_bandwidth_hz.length, a.num_bands);
}
"#;
            let mut child = Command::new("node")
                .arg("-")
                .env("SW_CLI_JSON", o_an.trim())
                .env("SW_FAST_JSON", o_fast.trim())
                .env("SW_IR_JSON", o_ir.trim())
                .env("SW_HTTP_JSON", http_body.trim())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn node");
            {
                let mut stdin = child.stdin.take().expect("node stdin");
                stdin
                    .write_all(js.as_bytes())
                    .expect("write JS to node stdin");
            }
            let out = child.wait_with_output().expect("wait for node");
            assert!(
                out.status.success(),
                "Node 14-key symmetry check failed:\nstdout: {}\nstderr: {}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
}

//! Black-box Round 29 acceptance and regression tests covering solo mix preservation, README/CSS contracts, preview timer cancellation, JSON clamp/mirror warnings, copyCliCommand privacy hints, detectLayerSoloSlug custom-mix handling, auto-demo busy gating, undoBounce retry preservation, and HTTP /api/patch clamping.

#![warn(missing_docs)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use sacredwaves_core::presets::{builtin_presets, collect_json_range_clamp_warnings};
use sacredwaves_core::{ChimeraParams, SculptParams};

#[test]
fn round29_static_readme_css_and_presets_contracts() {
    let readme = include_str!("../../../README.md");
    let style_css = include_str!("../web/style.css");

    // Item 2 (P06): builtin_presets() numerical slug stability preserved.
    let presets = builtin_presets();
    let slugs: Vec<&str> = presets.iter().map(|p| p.slug).collect();
    let idx_05 = slugs.iter().position(|&s| s == "05_body_only").unwrap();
    let idx_06 = slugs.iter().position(|&s| s == "06_dust_only").unwrap();
    let idx_06b = slugs.iter().position(|&s| s == "06b_hits_only").unwrap();
    assert_eq!(idx_06, idx_05 + 1);
    assert_eq!(idx_06b, idx_06 + 1);

    // Item 2 & Item 9 (P06 + P15): README 3-command quickstart order (sculpt -> demo -> serve --open)
    // and Non-Destructive CLI Solo Tip parenthetical slug-order explanation.
    let qs_start = readme
        .find("### Sculpt, Launch the Workbench, or Render the Built-In Demo")
        .expect("Quickstart section in README.md");
    let qs_end = readme[qs_start..]
        .find("**Bring your own audio file:**")
        .map(|i| qs_start + i)
        .unwrap_or(readme.len());
    let qs_block = &readme[qs_start..qs_end];

    let pos_1 = qs_block
        .find("# 1. Sculpt a built-in drum & sub loop")
        .expect("# 1. sculpt comment in quickstart");
    let pos_2 = qs_block
        .find("# 2. Render a 5-file showcase")
        .expect("# 2. demo comment in quickstart");
    let pos_3 = qs_block
        .find("# 3. Launch the zero-framework local Web Workbench")
        .expect("# 3. serve comment in quickstart");
    assert!(
        pos_1 < pos_2 && pos_2 < pos_3,
        "quickstart commands must be ordered #1 sculpt -> #2 demo -> #3 serve --open:\n{qs_block}"
    );
    let cmd_demo = qs_block
        .find("sacredwaves demo")
        .expect("sacredwaves demo in quickstart");
    let cmd_serve = qs_block
        .find("sacredwaves serve --open")
        .expect("sacredwaves serve --open in quickstart");
    assert!(
        cmd_demo < cmd_serve,
        "sacredwaves demo must appear before foreground sacredwaves serve --open"
    );
    assert!(
        qs_block.contains("Ctrl+C"),
        "quickstart #3 serve --open must note foreground Ctrl+C behavior"
    );

    let solo_tip_pos = readme
        .find("**Non-Destructive CLI Solo Tip:**")
        .expect("Non-Destructive CLI Solo Tip in README.md");
    let solo_tip_line = readme[solo_tip_pos..].lines().next().unwrap_or("");
    assert!(
        solo_tip_line.contains("05 -> 06 -> 06b")
            && solo_tip_line.contains("Body -> Hits -> Dust")
            && solo_tip_line.contains("applies a non-destructive layer solo on top of any `--preset`")
            && !solo_tip_line.contains("LayerMask solo"),
        "Non-Destructive CLI Solo Tip must explain 05 -> 06 -> 06b vs Body -> Hits -> Dust without 'LayerMask solo':\n{solo_tip_line}"
    );

    // Item 13 (P30): High-contrast #b8c7dc modified disabled slider thumbs in style.css.
    for needle in [
        ".slider-row.is-modified input[type=\"range\"]:disabled::-webkit-slider-thumb {\n  background: #b8c7dc;",
        ".slider-row.is-modified input[type=\"range\"]:disabled::-moz-range-thumb {\n  background: #b8c7dc;",
    ] {
        assert!(
            style_css.contains(needle),
            "expected high-contrast #b8c7dc disabled modified thumb in style.css: {needle}"
        );
    }
    assert!(
        !style_css.contains(".slider-row.is-modified input[type=\"range\"]:disabled::-webkit-slider-thumb {\n  background: #64748b;")
            && !style_css.contains(".slider-row.is-modified input[type=\"range\"]:disabled::-moz-range-thumb {\n  background: #64748b;"),
        "stale #64748b disabled modified thumb must be removed from style.css"
    );
}

#[test]
fn round29_collect_json_range_clamp_warnings_contract() {
    assert!(
        collect_json_range_clamp_warnings(&SculptParams::default(), None).is_empty(),
        "default SculptParams must produce zero clamp warnings"
    );

    // Nominal vs extreme_physics vs fixed bounds, plus mirror deduplication & non-finite Option<f64>.
    let mut p_nom = SculptParams::default();
    p_nom.nonlinear.warmth_drive = 8.5; // nominal [0..4], extreme [0..12]
    p_nom.nonlinear.squeeze_amount = 1.5; // fixed [0..1]
    p_nom.nonlinear.body_warmth = Some(f64::NAN);
    p_nom.macros.sub_lock = 2.0; // skipped mirror (only psycho.sub_clean_strength checked)
    p_nom.psycho.sub_clean_strength = 2.0; // fixed [0..1]

    let w_nom = collect_json_range_clamp_warnings(&p_nom, None);
    assert!(
        w_nom.iter().any(|w| w.contains("JSON parameter 'nonlinear.warmth_drive' value 8.5 exceeds nominal bounds without extreme_physics [0 .. 4]; clamping to 4 (set \"extreme_physics\": true or pass --extreme for [0 .. 12])")),
        "missing nominal warning for warmth_drive: {w_nom:?}"
    );
    assert!(
        w_nom.iter().any(|w| w.contains("JSON parameter 'nonlinear.squeeze_amount' value 1.5 exceeds fixed bounds [0 .. 1]; clamping to 1")),
        "missing fixed warning for squeeze_amount: {w_nom:?}"
    );
    assert!(
        w_nom.iter().any(|w| w.contains(
            "JSON parameter 'nonlinear.body_warmth' value NaN is non-finite; clearing to null"
        )),
        "missing non-finite Option<f64> warning: {w_nom:?}"
    );
    assert_eq!(
        w_nom
            .iter()
            .filter(|w| w.contains("sub_clean_strength") || w.contains("sub_lock"))
            .count(),
        1,
        "synced mirror sub_lock/sub_clean_strength must warn only once: {w_nom:?}"
    );

    // With extreme_physics = true, warmth_drive = 8.5 is in bounds, warmth_drive = 99 warns against extreme bounds,
    // and ChimeraParams fields check [0..1].
    let mut p_ext = SculptParams {
        extreme_physics: true,
        output_gain_db: 40.0,
        ..SculptParams::default()
    };
    p_ext.nonlinear.warmth_drive = 8.5;
    let c_bad = ChimeraParams {
        body_from_donor: 1.5,
        dust_from_donor: -0.25,
        ..ChimeraParams::default()
    };
    let w_ext = collect_json_range_clamp_warnings(&p_ext, Some(&c_bad));
    assert!(
        !w_ext.iter().any(|w| w.contains("warmth_drive")),
        "warmth_drive=8.5 must be valid under extreme_physics: {w_ext:?}"
    );
    assert!(
        w_ext.iter().any(|w| w.contains("JSON parameter 'output_gain_db' value 40 exceeds extreme bounds [-36 .. 24]; clamping to 24")),
        "expected extreme bounds warning for output_gain_db: {w_ext:?}"
    );
    assert!(
        w_ext.iter().any(|w| w.contains("JSON parameter 'chimera.body_from_donor' value 1.5 exceeds fixed bounds [0 .. 1]; clamping to 1")),
        "expected chimera.body_from_donor warning: {w_ext:?}"
    );
    assert!(
        w_ext.iter().any(|w| w.contains("JSON parameter 'chimera.dust_from_donor' value -0.25 exceeds fixed bounds [0 .. 1]; clamping to 0")),
        "expected chimera.dust_from_donor warning: {w_ext:?}"
    );
}

#[cfg(feature = "workbench")]
mod workbench_round29_http_tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use sacredwaves_core::workbench_server::serve_workbench_with_hook;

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
                    let s = std::str::from_utf8(&self.bytes[start..self.pos])
                        .map_err(|e| e.to_string())?;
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
            while self.bytes.get(self.pos).is_some_and(|b| {
                b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-')
            }) {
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

    fn post_json(addr: SocketAddr, path: &str, body: &str) -> (String, Vec<u8>) {
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let mut client = TcpStream::connect(addr).unwrap();
        let _ = client.set_read_timeout(Some(Duration::from_secs(30)));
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
            raw[split..].to_vec(),
        )
    }

    fn header_val<'a>(hdrs: &'a str, name: &str) -> Option<&'a str> {
        let needle = format!("{}:", name.to_ascii_lowercase());
        hdrs.lines().find_map(|line| {
            let lower = line.to_ascii_lowercase();
            if lower.starts_with(&needle) {
                Some(line[needle.len()..].trim())
            } else {
                None
            }
        })
    }

    #[test]
    fn post_patch_emits_range_clamp_warnings_and_clamps_chimera() {
        let tmp = TempDirGuard::new("sacredwaves_r29_http");
        let addr = start_server(&tmp.0);

        // Out-of-range SculptParams & ChimeraParams on POST /api/patch
        let (hdrs, body) = post_json(
            addr,
            "/api/patch",
            r#"{"mode":"chimera","params":{"nonlinear":{"warmth_drive":8.5}},"chimera":{"body_from_donor":1.5,"dust_from_donor":-0.4}}"#,
        );
        assert!(hdrs.starts_with("HTTP/1.1 200 OK"), "hdrs: {hdrs}");
        let warn_hdr = header_val(&hdrs, "X-Sculpt-Warnings")
            .expect("X-Sculpt-Warnings header on out-of-range POST /api/patch");
        assert!(warn_hdr.contains("nonlinear.warmth_drive") && warn_hdr.contains("8.5"));
        assert!(warn_hdr.contains("chimera.body_from_donor") && warn_hdr.contains("1.5"));
        assert!(warn_hdr.contains("chimera.dust_from_donor") && warn_hdr.contains("-0.4"));

        let parsed = MiniJson::parse(std::str::from_utf8(&body).unwrap()).unwrap();
        let warns = parsed
            .get("warnings")
            .and_then(JsonVal::as_arr)
            .expect("warnings array in POST /api/patch response");
        assert!(
            warns.iter().any(|w| w
                .as_str()
                .is_some_and(|s| s.contains("nonlinear.warmth_drive"))),
            "missing warmth_drive warning in JSON response: {warns:?}"
        );
        assert!(
            warns.iter().any(|w| w
                .as_str()
                .is_some_and(|s| s.contains("chimera.body_from_donor"))),
            "missing chimera.body_from_donor warning in JSON response: {warns:?}"
        );
        assert_eq!(
            parsed
                .get("nonlinear")
                .and_then(|n| n.get("warmth_drive"))
                .and_then(JsonVal::as_f64),
            Some(4.0)
        );
        assert_eq!(
            parsed
                .get("chimera")
                .and_then(|c| c.get("body_from_donor"))
                .and_then(JsonVal::as_f64),
            Some(1.0)
        );
        assert_eq!(
            parsed
                .get("chimera")
                .and_then(|c| c.get("dust_from_donor"))
                .and_then(JsonVal::as_f64),
            Some(0.0)
        );

        // Clean POST /api/patch emits no X-Sculpt-Warnings or warnings field
        let (clean_hdrs, clean_body) = post_json(
            addr,
            "/api/patch",
            r#"{"mode":"single","params":{"nonlinear":{"warmth_drive":1.2}}}"#,
        );
        assert!(clean_hdrs.starts_with("HTTP/1.1 200 OK"));
        assert!(header_val(&clean_hdrs, "X-Sculpt-Warnings").is_none());
        let clean_parsed = MiniJson::parse(std::str::from_utf8(&clean_body).unwrap()).unwrap();
        assert!(clean_parsed.get("warnings").is_none());
    }
}

#[test]
fn web_ui_round29_behavioral_harness() {
    let node_ver = Command::new("node").arg("--version").output();
    let Ok(ver) = node_ver else {
        return;
    };
    if !ver.status.success() {
        return;
    }

    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let js_check = Command::new("node")
        .args(["--check", "web/app.js"])
        .current_dir(manifest_dir)
        .output()
        .expect("run node --check");
    assert!(
        js_check.status.success(),
        "node --check web/app.js failed: {}",
        String::from_utf8_lossy(&js_check.stderr)
    );

    let harness = r#"
const fs = require('fs');
const vm = require('vm');
const assert = require('assert');

const html = fs.readFileSync('web/index.html', 'utf8');
const rawAppJs = fs.readFileSync('web/app.js', 'utf8');

class FakeClassList {
  constructor() { this._set = new Set(); }
  add(...xs) { xs.forEach((x) => this._set.add(x)); }
  remove(...xs) { xs.forEach((x) => this._set.delete(x)); }
  toggle(x, force) {
    if (force === undefined) {
      if (this._set.has(x)) { this._set.delete(x); return false; }
      this._set.add(x); return true;
    }
    if (force) this._set.add(x); else this._set.delete(x);
    return Boolean(force);
  }
  contains(x) { return this._set.has(x); }
}

function makeCanvasCtx() {
  return {
    save() {}, restore() {}, scale() {}, clearRect() {}, fillRect() {},
    beginPath() {}, moveTo() {}, lineTo() {}, stroke() {}, setLineDash() {},
    measureText(s) { return { width: String(s).length * 7 }; },
    fillText() {},
    createLinearGradient() { return { addColorStop() {} }; },
    strokeStyle: '', fillStyle: '', font: '', textAlign: '', lineWidth: 1,
  };
}

class FakeElement {
  constructor(tag = 'div', id = '') {
    this.tagName = tag.toUpperCase();
    this.id = id;
    this.dataset = {};
    this.style = {};
    this.classList = new FakeClassList();
    this.children = [];
    this.parentElement = null;
    this.attributes = {};
    this._listeners = {};
    this._innerHTML = '';
    this.textContent = '';
    this.value = '';
    this.checked = false;
    this.disabled = false;
    this.hidden = false;
    this.title = '';
    this.min = '';
    this.max = '';
    this.step = '';
    this.type = '';
    this.files = [];
    this.open = false;
    this.paused = true;
    this.currentTime = 0;
    this.duration = NaN;
    this.src = '';
    this.clientWidth = 800;
    this.clientHeight = 260;
    this._ctx2d = makeCanvasCtx();
  }
  get parentNode() { return this.parentElement; }
  get className() { return Array.from(this.classList._set).join(' '); }
  set className(v) {
    this.classList._set.clear();
    String(v || '').trim().split(/\s+/).filter(Boolean).forEach((c) => this.classList.add(c));
  }
  get innerHTML() { return this._innerHTML; }
  set innerHTML(v) {
    this._innerHTML = String(v);
    if (v === '') this.children = [];
  }
  get options() {
    const opts = [];
    const walk = (n) => {
      for (const ch of n.children) {
        if (ch.tagName === 'OPTION') opts.push(ch);
        walk(ch);
      }
    };
    walk(this);
    return opts;
  }
  appendChild(child) {
    child.parentElement = this;
    this.children.push(child);
    return child;
  }
  insertBefore(child, ref) {
    child.parentElement = this;
    const idx = this.children.indexOf(ref);
    if (idx >= 0) this.children.splice(idx, 0, child);
    else this.children.push(child);
    return child;
  }
  remove() {
    if (!this.parentElement) return;
    this.parentElement.children = this.parentElement.children.filter((c) => c !== this);
    this.parentElement = null;
  }
  setAttribute(k, v) {
    this.attributes[k] = String(v);
    if (k === 'title') this.title = String(v);
  }
  getAttribute(k) {
    if (k === 'title' && this.title) return this.title;
    return this.attributes[k] ?? null;
  }
  removeAttribute(k) { delete this.attributes[k]; }
  hasAttribute(k) { return k in this.attributes; }
  addEventListener(ev, fn) {
    if (!this._listeners[ev]) this._listeners[ev] = [];
    this._listeners[ev].push(fn);
  }
  dispatchEvent(ev) {
    for (const fn of (this._listeners[ev.type] || [])) fn(ev);
  }
  async click(evOverrides = {}) {
    for (const fn of (this._listeners.click || [])) {
      await fn({ type: 'click', preventDefault() {}, ...evOverrides });
    }
  }
  closest(sel) {
    let cur = this;
    while (cur) {
      if (sel.startsWith('.') && cur.classList.contains(sel.slice(1))) return cur;
      if (sel.startsWith('#') && cur.id === sel.slice(1)) return cur;
      cur = cur.parentElement;
    }
    return null;
  }
  querySelector(sel) { return this.querySelectorAll(sel)[0] || null; }
  querySelectorAll(sel) {
    const out = [];
    const match = (el) => {
      if (sel === 'input[type="range"]') return el.tagName === 'INPUT' && el.type === 'range';
      if (sel === 'label') return el.tagName === 'LABEL';
      if (sel === '.s-val') return el.classList.contains('s-val');
      if (sel === '.s-val-text') return el.classList.contains('s-val-text');
      if (sel === '.s-help') return el.classList.contains('s-help');
      if (sel === '.preset-btn') return el.classList.contains('preset-btn');
      if (sel.startsWith('.')) return el.classList.contains(sel.slice(1));
      if (sel.startsWith('#')) return el.id === sel.slice(1);
      return false;
    };
    const walk = (node) => {
      for (const ch of node.children) {
        if (match(ch)) out.push(ch);
        walk(ch);
      }
    };
    walk(this);
    return out;
  }
  contains(other) {
    let cur = other;
    while (cur) {
      if (cur === this) return true;
      cur = cur.parentElement;
    }
    return false;
  }
  focus() {}
  pause() { this.paused = true; }
  play() { this.paused = false; return Promise.resolve(); }
  load() {}
  showModal() { this.open = true; }
  close() { this.open = false; }
  getBoundingClientRect() { return { left: 0, top: 0, width: this.clientWidth, height: this.clientHeight }; }
  getContext(kind) { return kind === '2d' ? this._ctx2d : null; }
}

const baseDefaults = {
  extreme_physics: false,
  output_gain_db: 0,
  bypass_ceiling: false,
  macros: {
    pitch_shift_erb: 0,
    pitch_shift_semitones: 0,
    dispersion_stretch: 1,
    time_stretch: 1,
    tone_body_tilt: 0,
    micro_drift_scale: 1,
    hit_punch: 1,
    tonal_mix: 1,
    dust_mix: 1,
    sub_lock: 0,
    blend_clash: 0,
  },
  nonlinear: {
    squeeze_amount: 0,
    squeeze_ratio: 2.5,
    warmth_drive: 0,
    warmth_asymmetry: 0,
    fracture_steps: 0,
    transient_duck_tonal: 0,
    tonal_excite_dust: 0,
    tonal_nonlinear: 1,
    transient_nonlinear: 1,
    dust_nonlinear: 1,
    duck_dust: 0,
    duck_release_ms: 120,
    preserve_transient_crest: false,
    body_squeeze: null,
    hits_squeeze: null,
    dust_squeeze: null,
    body_warmth: null,
    hits_warmth: null,
    dust_warmth: null,
  },
  psycho: {
    dissonance_gravity: 0,
    roughness_boost: 0,
    sub_clean_cutoff_hz: 100,
    sub_clean_strength: 0,
    missing_fundamental: 0,
    sub_mono_fold: false,
  },
};

const clone = (v) => JSON.parse(JSON.stringify(v));

const bodyOnlyParams = clone(baseDefaults);
bodyOnlyParams.macros.tonal_mix = 1;
bodyOnlyParams.macros.hit_punch = 0;
bodyOnlyParams.macros.dust_mix = 0;

const hitsOnlyParams = clone(baseDefaults);
hitsOnlyParams.macros.tonal_mix = 0;
hitsOnlyParams.macros.hit_punch = 1;
hitsOnlyParams.macros.dust_mix = 0;

const dustOnlyParams = clone(baseDefaults);
dustOnlyParams.macros.tonal_mix = 0;
dustOnlyParams.macros.hit_punch = 0;
dustOnlyParams.macros.dust_mix = 1;

const lofiParams = clone(baseDefaults);
lofiParams.nonlinear.warmth_drive = 1.8;

const defaultPresetsPayload = {
  schema_version: 1,
  defaults: baseDefaults,
  chimera_defaults: {
    alignment: 'loop',
    body_from_donor: 0,
    drift_from_donor: 0,
    transients_from_donor: 0,
    dust_from_donor: 0,
    extreme_physics: false,
  },
  presets: [
    { slug: '01_unedited_rebuild', name: 'Unedited Rebuild', description: 'Ref', params: clone(baseDefaults) },
    { slug: '05_body_only', name: 'Body Only', description: 'Body', params: bodyOnlyParams },
    { slug: '06_dust_only', name: 'Dust Only', description: 'Dust', params: dustOnlyParams },
    { slug: '06b_hits_only', name: 'Hits Only', description: 'Hits', params: hitsOnlyParams },
    { slug: '09_dusty_lofi_cassette', name: 'Dusty Lo-Fi Cassette', description: 'Lo-Fi', params: lofiParams },
  ],
  chimera_recipes: [
    {
      slug: '01_body_x_drum_hits',
      name: 'Body x Drum Hits',
      description: 'Graft',
      params: clone(baseDefaults),
      chimera: {
        alignment: 'loop',
        body_from_donor: 0.2,
        drift_from_donor: 0.1,
        transients_from_donor: 0.9,
        dust_from_donor: 0.3,
        extreme_physics: false,
      },
    },
  ],
  ranges: {
    normal: {
      pitch_shift_erb: [-12, 12, 0.01],
      pitch_shift_semitones: [-24, 24, 0.1],
      dispersion_stretch: [0.5, 2.0, 0.01],
      time_stretch: [0.5, 2.0, 0.01],
      tone_body_tilt: [-1, 1, 0.01],
      warmth_drive: [0, 4, 0.01],
      squeeze_amount: [0, 1, 0.01],
      dissonance_gravity: [-1, 1, 0.01],
      sub_clean_strength: [0, 1, 0.01],
      output_gain_db: [-24, 12, 0.1],
    },
    extreme: {
      pitch_shift_erb: [-24, 24, 0.01],
      pitch_shift_semitones: [-48, 48, 0.1],
      dispersion_stretch: [0.05, 8.0, 0.01],
      time_stretch: [0.1, 12.0, 0.01],
      tone_body_tilt: [-5, 5, 0.01],
      warmth_drive: [0, 12, 0.01],
      squeeze_amount: [0, 1, 0.01],
      dissonance_gravity: [-3, 3, 0.01],
      sub_clean_strength: [0, 1, 0.01],
      output_gain_db: [-36, 24, 0.1],
    },
  },
};

function makeHeaders(map = {}) {
  const lower = Object.fromEntries(Object.entries(map).map(([k, v]) => [k.toLowerCase(), String(v)]));
  return { get: (k) => lower[String(k).toLowerCase()] ?? null };
}

function deferred() {
  let resolve, reject;
  const promise = new Promise((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
}

function makeSlot(id, extras = {}) {
  return {
    id,
    loaded: true,
    path: `demo:${id}`,
    duration_sec: 1.0,
    sample_rate: 44100,
    channels: 2,
    peak_dbfs: -3.0,
    rms_dbfs: -12.0,
    tonal_tracks: 4,
    transient_events: 4,
    profile: {
      tonal_energy_ratio: 0.5,
      transient_energy_ratio: 0.3,
      dust_energy_ratio: 0.2,
      mean_erb_centroid: 12.0,
      spectral_spread_erb: 4.0,
      drift_volatility: 0.05,
      roughness_index: 0.1,
      sub_bass_ratio: 0.2,
      transient_density_hz: 2.0,
      sub_lr_correlation: 0.9,
      band_energy_histogram: Array(48).fill(0.25),
    },
    band_center_hz: Array.from({ length: 48 }, (_, i) => 50 + i * 200),
    band_center_erb: Array.from({ length: 48 }, (_, i) => 2 + i * 0.7),
    ...extras,
  };
}

async function bootApp({ customFetch = null, clipboardObj = null } = {}) {
  const byId = new Map();
  const sliderRows = [];
  const allClasses = new Map();
  const storage = new Map();
  const getEl = (id, tag = 'div') => {
    if (!byId.has(id)) byId.set(id, new FakeElement(tag, id));
    return byId.get(id);
  };

  getEl('auto-preview', 'input').checked = false;

  const fakeDocument = {
    body: new FakeElement('body', ''),
    activeElement: null,
    getElementById(id) {
      let tag = 'div';
      if (id.includes('btn') || id.startsWith('v-') || id === 'pitch-unit-toggle' || id === 'load-demo-cta') tag = 'button';
      if (id.includes('checkbox') || id === 'auto-preview' || id === 'loop-toggle' || id === 'extreme-physics' || id === 'sub-mono-fold' || id === 'preserve-transient-crest' || id === 'bypass-ceiling' || id === 'sync-patch-toggle' || id === 'reset-after-bounce') tag = 'input';
      if (id === 'erb-canvas') tag = 'canvas';
      if (id === 'preview-audio') tag = 'audio';
      const el = getEl(id, tag);
      if (tag === 'input' && id !== 'host-file' && id !== 'donor-file' && id !== 'import-patch-file' && id !== 'export-filename' && id !== 'mutate-seed-input' && id !== 'host-max-sec' && id !== 'donor-max-sec') {
        el.type = 'checkbox';
      }
      return el;
    },
    querySelector(sel) {
      if (sel.startsWith('.slider-row[data-param="')) {
        const p = sel.match(/data-param="([^"]+)"/)?.[1];
        return sliderRows.find((r) => r.dataset.param === p) || null;
      }
      if (allClasses.has(sel)) return allClasses.get(sel)[0] || null;
      return new FakeElement('div', '');
    },
    querySelectorAll(sel) {
      if (allClasses.has(sel)) return allClasses.get(sel);
      return [];
    },
    createElement(tag) { return new FakeElement(tag, ''); },
    createTextNode(txt) { return { nodeType: 3, textContent: String(txt), parentElement: null }; },
    addEventListener() {},
  };

  const rowRegex = /<div class="slider-row([^"]*)"([^>]*)>([\s\S]*?)<input type="range"([^>]+)>/g;
  let m;
  while ((m = rowRegex.exec(html)) !== null) {
    const [, extraCls, rowAttrs, inner, inputAttrs] = m;
    const attr = (s, k) => s.match(new RegExp(`${k}="([^"]+)"`))?.[1] || '';
    const grp = attr(rowAttrs, 'data-group');
    const param = attr(rowAttrs, 'data-param');
    const defVal = attr(rowAttrs, 'data-default') || '0';
    if (!param) continue;
    const row = new FakeElement('div', '');
    row.classList.add('slider-row');
    extraCls.trim().split(/\s+/).filter(Boolean).forEach((c) => row.classList.add(c));
    row.dataset.group = grp;
    row.dataset.param = param;
    row.dataset.default = defVal;
    if (rowAttrs.includes('data-optional="true"')) row.dataset.optional = 'true';
    if (rowAttrs.includes('data-override-active="false"')) row.dataset.overrideActive = 'false';

    const sValMatch = inner.match(/<button[^>]*class="s-val" id="([^"]+)"[^>]*>/);
    const sValBtn = getEl(sValMatch ? sValMatch[1] : `v-${param}`, 'button');
    sValBtn.classList.add('s-val');
    const sValTxt = new FakeElement('span', '');
    sValTxt.classList.add('s-val-text');
    sValBtn.appendChild(sValTxt);
    row.appendChild(sValBtn);

    const inp = getEl(attr(inputAttrs, 'id'), 'input');
    inp.type = 'range';
    inp.min = attr(inputAttrs, 'min');
    inp.max = attr(inputAttrs, 'max');
    inp.step = attr(inputAttrs, 'step');
    inp.value = attr(inputAttrs, 'value');
    row.appendChild(inp);

    fakeDocument.body.appendChild(row);
    sliderRows.push(row);
  }

  allClasses.set('.slider-row', sliderRows);
  allClasses.set('.solo-btn', []);
  allClasses.set('.mute-btn', []);
  allClasses.set('.layer-chip', []);
  allClasses.set('.chamber-bypass', []);
  allClasses.set('.chamber-reset', []);
  allClasses.set('.chamber-mutate', []);
  allClasses.set('.lock-pin', []);
  allClasses.set('.preset-btn', []);
  allClasses.set('.ab-toggle', []);
  allClasses.set('.quick-corner-btn', []);
  allClasses.set('[data-canvas-view]', []);
  allClasses.set('[data-scale-mode]', []);

  const fetchHandler = async (url, init = {}) => {
    if (customFetch) {
      const out = await customFetch(url, init);
      if (out) return out;
    }
    if (url === '/api/presets') return { ok: true, status: 200, headers: makeHeaders(), json: async () => defaultPresetsPayload };
    if (url === '/api/fixtures') return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({ fixtures: [], exports: [] }) };
    if (url === '/api/slots') return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({ slots: [] }) };
    if (url.startsWith('/api/patch')) return { ok: true, status: 200, headers: makeHeaders({ 'X-Active-Patch-Version': '0' }), json: async () => baseDefaults };
    return { ok: true, status: 200, headers: makeHeaders(), json: async () => ({}), arrayBuffer: async () => new ArrayBuffer(16) };
  };

  const fakeWindow = {
    devicePixelRatio: 1,
    addEventListener() {},
    matchMedia: () => ({ matches: false }),
    AudioContext: class {
      constructor() { this.destination = {}; this.currentTime = 0; this.state = 'running'; }
      createGain() { return { gain: { value: 1, setValueAtTime() {}, setTargetAtTime() {}, cancelScheduledValues() {} }, connect() {}, disconnect() {} }; }
      createBiquadFilter() { return { type: '', frequency: { value: 0 }, Q: { value: 0 }, connect() {}, disconnect() {} }; }
      createBufferSource() { return { buffer: null, loop: false, connect() {}, start() {}, stop() {}, disconnect() {}, onended: null }; }
      decodeAudioData() { return Promise.resolve({ duration: 1.0, sampleRate: 44100, numberOfChannels: 2, length: 44100, getChannelData: () => new Float32Array(44100) }); }
      resume() { return Promise.resolve(); }
    },
  };

  const sandbox = {
    window: fakeWindow,
    document: fakeDocument,
    localStorage: {
      getItem: (k) => (storage.has(k) ? storage.get(k) : null),
      setItem: (k, v) => storage.set(k, String(v)),
      removeItem: (k) => storage.delete(k),
    },
    navigator: { clipboard: clipboardObj || { writeText: async () => {} } },
    fetch: (...args) => fetchHandler(...args),
    URL: { createObjectURL: () => 'blob:test', revokeObjectURL() {} },
    Blob: class { constructor(parts) { this.parts = parts; } },
    AbortController: class {
      constructor() { this.signal = { aborted: false }; }
      abort() { this.signal.aborted = true; }
    },
    requestAnimationFrame: () => 1,
    cancelAnimationFrame() {},
    setTimeout,
    clearTimeout,
    setInterval: () => 1,
    clearInterval() {},
    performance: { now: () => Date.now() },
    Date, Math, Number, String, Boolean, Array, Object, JSON, Set, Map, Promise, Error, Float32Array,
    encodeURIComponent, decodeURIComponent, console,
  };
  sandbox.window.localStorage = sandbox.localStorage;
  sandbox.globalThis = sandbox;

  const injectNeedle = '\n  init();\n})();';
  assert(rawAppJs.includes(injectNeedle), 'expected init() at end of app.js');
  const instrumented = rawAppJs.replace(
    injectNeedle,
    `\n  globalThis.__sw = {
      state, els, sliderRows,
      getSliderModelValue, setSliderModelValue, applySculptParams, restoreFullSnapshotObj,
      resetChamber, clearSoloMute, scheduleAutoPreview, renderPreview,
      copyCliCommand, buildCliCommand, slotSavedWavFilename,
      mergeSculptParamsObj, detectLayerSoloSlug, importJsonPatchText,
      undoBounce, collectRawState,
      __initPromise: init(),
    };\n})();`
  );

  vm.createContext(sandbox);
  vm.runInContext(instrumented, sandbox);
  const sw = sandbox.__sw;
  await sw.__initPromise;
  return sw;
}

(async () => {
  // === Item 1 (P06): makePresetButton solo buttons preserve manually zeroed Stage 2 mix sliders ===
  {
    const sw = await bootApp();
    sw.state.host = makeSlot('host', { path: 'demo:corner1_percussive' });
    const rowTonal = sw.sliderRows().find((r) => r.dataset.param === 'tonal_mix');
    const rowHits = sw.sliderRows().find((r) => r.dataset.param === 'hit_punch');
    const rowDust = sw.sliderRows().find((r) => r.dataset.param === 'dust_mix');
    const soloBtns = sw.els.soloPresetButtons.querySelectorAll('.preset-btn');
    const bodyBtn = soloBtns.find((b) => b.dataset.slug === '05_body_only');
    const hitsBtn = soloBtns.find((b) => b.dataset.slug === '06b_hits_only');
    const dustBtn = soloBtns.find((b) => b.dataset.slug === '06_dust_only');
    assert(bodyBtn && hitsBtn && dustBtn, 'expected 3 solo preset buttons');

    // User manually zeros tonal_mix and dust_mix while keeping hit_punch = 0.8
    sw.setSliderModelValue(rowTonal, 0, false);
    sw.setSliderModelValue(rowHits, 0.8, false);
    sw.setSliderModelValue(rowDust, 0, false);

    // 1. Toggle Body Only ON: raises ONLY tonal_mix to 1.0, leaves dust_mix = 0 & hit_punch = 0.8
    await bodyBtn.click();
    assert.strictEqual(sw.state.solo.tonal, true);
    assert.strictEqual(sw.getSliderModelValue(rowTonal), 1.0);
    assert.strictEqual(sw.getSliderModelValue(rowHits), 0.8);
    assert.strictEqual(sw.getSliderModelValue(rowDust), 0);
    assert.strictEqual(sw.state.autoRaisedSoloMix.tonal_mix, true);
    assert.strictEqual(sw.state.autoRaisedSoloMix.dust_mix, false);
    assert.strictEqual(sw.state.preSoloMix.tonal_mix, 0);

    // 2. Toggle Body Only OFF: restores tonal_mix to 0 while keeping dust_mix = 0 & hit_punch = 0.8
    await bodyBtn.click();
    assert.strictEqual(sw.state.solo.tonal, false);
    assert.strictEqual(sw.getSliderModelValue(rowTonal), 0);
    assert.strictEqual(sw.getSliderModelValue(rowHits), 0.8);
    assert.strictEqual(sw.getSliderModelValue(rowDust), 0);
    assert.strictEqual(sw.state.autoRaisedSoloMix.tonal_mix, false);

    // 3. Switch between solo buttons (Body Only -> Hits Only):
    // Body Only raises tonal_mix=1.0; switching to Hits Only restores tonal_mix=0 and preserves hit_punch=0.8 & dust_mix=0
    await bodyBtn.click();
    assert.strictEqual(sw.getSliderModelValue(rowTonal), 1.0);
    await hitsBtn.click();
    assert.strictEqual(sw.state.solo.transients, true);
    assert.strictEqual(sw.getSliderModelValue(rowTonal), 0);
    assert.strictEqual(sw.getSliderModelValue(rowHits), 0.8);
    assert.strictEqual(sw.getSliderModelValue(rowDust), 0);
    assert.strictEqual(sw.state.autoRaisedSoloMix.tonal_mix, false);
    assert.strictEqual(sw.state.autoRaisedSoloMix.hit_punch, false);

    // 4. Switch to Dust Only -> auto-raises dust_mix to 1.0, then clearSoloMute() restores dust_mix to 0
    await dustBtn.click();
    assert.strictEqual(sw.state.solo.dust, true);
    assert.strictEqual(sw.getSliderModelValue(rowDust), 1.0);
    assert.strictEqual(sw.state.autoRaisedSoloMix.dust_mix, true);
    sw.clearSoloMute();
    assert.strictEqual(sw.state.solo.dust, false);
    assert.strictEqual(sw.getSliderModelValue(rowDust), 0);
    assert.strictEqual(sw.getSliderModelValue(rowTonal), 0);
    assert.strictEqual(sw.getSliderModelValue(rowHits), 0.8);
    assert.strictEqual(sw.state.autoRaisedSoloMix.dust_mix, false);

    // 5. Verify autoRaisedSoloMix clears on wasSoloPreset, applySculptParams, restoreFullSnapshotObj, and resetChamber("macros")
    await bodyBtn.click();
    assert.strictEqual(sw.state.autoRaisedSoloMix.tonal_mix, true);
    sw.applySculptParams(clone(baseDefaults));
    assert.deepStrictEqual(clone(sw.state.autoRaisedSoloMix), { tonal_mix: false, hit_punch: false, dust_mix: false });

    sw.clearSoloMute();
    sw.setSliderModelValue(rowTonal, 0, false);
    await bodyBtn.click();
    assert.strictEqual(sw.state.autoRaisedSoloMix.tonal_mix, true);
    sw.resetChamber('macros');
    assert.deepStrictEqual(clone(sw.state.autoRaisedSoloMix), { tonal_mix: false, hit_punch: false, dust_mix: false });

    sw.clearSoloMute();
    sw.setSliderModelValue(rowTonal, 0, false);
    await bodyBtn.click();
    assert.strictEqual(sw.state.autoRaisedSoloMix.tonal_mix, true);
    const snap = sw.collectRawState();
    sw.restoreFullSnapshotObj(snap);
    assert.deepStrictEqual(clone(sw.state.autoRaisedSoloMix), { tonal_mix: false, hit_punch: false, dust_mix: false });

    // wasSoloPreset = true path: import solo preset then click solo button clears autoRaisedSoloMix
    assert.strictEqual(sw.importJsonPatchText(JSON.stringify({ preset: '05_body_only' }), 'solo.json'), true);
    sw.state.autoRaisedSoloMix.tonal_mix = true;
    await hitsBtn.click();
    assert.deepStrictEqual(clone(sw.state.autoRaisedSoloMix), { tonal_mix: false, hit_punch: false, dust_mix: false });
  }

  // === Item 3 (P07): renderPreview() cancels pending state.previewTimer ===
  {
    let previewFetchCount = 0;
    const sw = await bootApp({
      customFetch: (url) => {
        if (url === '/api/preview') {
          previewFetchCount += 1;
          return Promise.resolve({
            ok: true,
            status: 200,
            headers: makeHeaders({ 'X-Render-Ms': '12.0', 'X-Output-Duration-Sec': '1.0' }),
            arrayBuffer: async () => new ArrayBuffer(32),
          });
        }
        return null;
      },
    });
    sw.state.host = makeSlot('host');
    sw.els.autoPreview.checked = true;
    sw.scheduleAutoPreview();
    assert.notStrictEqual(sw.state.previewTimer, null, 'scheduleAutoPreview must arm state.previewTimer');
    await sw.renderPreview({ autoPlay: false });
    assert.strictEqual(sw.state.previewTimer, null, 'renderPreview must clear state.previewTimer');
    assert.strictEqual(previewFetchCount, 1);
    await new Promise((r) => setTimeout(r, 240));
    assert.strictEqual(previewFetchCount, 1, 'cancelled debounce timer must NOT trigger a second renderPreview');
  }

  // === Item 4 (P10) + Item 12 (P23): Web UI JSON patch pre-clamp & mirror conflict warnings ===
  {
    const sw = await bootApp();
    sw.els.exportStatus.textContent = 'sentinel-keep';
    // Clean import updates #export-status with Loaded ... ready message
    const cleanOk = sw.importJsonPatchText(
      JSON.stringify({ params: { nonlinear: { warmth_drive: 1.5 } } }),
      'clean.json'
    );
    assert.strictEqual(cleanOk, true);
    assert.strictEqual(sw.els.cliToolsStatus.textContent, 'Loaded clean.json (ready to preview or export)');
    assert.strictEqual(sw.els.exportStatus.textContent, 'sentinel-keep', '#export-status must keep export links when CLI drawer feedback routes to #cli-tools-status');

    // Out-of-bounds + mirror conflict warnings appear in both statusText and #export-status
    const warnOk = sw.importJsonPatchText(
      JSON.stringify({
        params: {
          macros: { sub_lock: 0.9, blend_clash: 0.7 },
          nonlinear: { warmth_drive: 8.5 },
          psycho: { sub_clean_strength: 0.2, dissonance_gravity: -0.3 },
        },
      }),
      'bad_patch.json'
    );
    assert.strictEqual(warnOk, true);
    assert(sw.els.statusText.textContent.includes('nonlinear.warmth_drive (8.5 → 4)'), sw.els.statusText.textContent);
    assert(sw.els.statusText.textContent.includes('macros.sub_lock conflicts with canonical psycho.sub_clean_strength'), sw.els.statusText.textContent);
    assert(sw.els.statusText.textContent.includes('macros.blend_clash conflicts with canonical psycho.dissonance_gravity'), sw.els.statusText.textContent);
    assert(sw.els.cliToolsStatus.textContent.includes('nonlinear.warmth_drive (8.5 → 4)'), sw.els.cliToolsStatus.textContent);
    assert(sw.els.cliToolsStatus.textContent.includes('macros.sub_lock conflicts with canonical psycho.sub_clean_strength'), sw.els.cliToolsStatus.textContent);
    assert(sw.els.cliToolsStatus.textContent.includes('macros.blend_clash conflicts with canonical psycho.dissonance_gravity'), sw.els.cliToolsStatus.textContent);

    // Direct mergeSculptParamsObj warning collection check
    const mergeWarns = [];
    const merged = sw.mergeSculptParamsObj(
      baseDefaults,
      { macros: { sub_lock: 0.8 }, psycho: { sub_clean_strength: 0.3 } },
      { warnings: mergeWarns }
    );
    assert.strictEqual(merged.psycho.sub_clean_strength, 0.3);
    assert.strictEqual(mergeWarns.length, 1);
    assert(mergeWarns[0].includes('macros.sub_lock conflicts with canonical psycho.sub_clean_strength'));
  }

  // === Item 6 (P10): copyCliCommand() browser path-privacy & local filename explanation ===
  {
    let copied = '';
    const sw = await bootApp({
      clipboardObj: { writeText: async (t) => { copied = t; } },
    });

    // Unbounced uploaded Host file in single mode
    sw.state.mode = 'single';
    sw.state.host = makeSlot('host', { path: 'kick_loop.wav', name: 'kick_loop.wav', cli_path: null, can_undo: false });
    sw.state.donor = null;
    await sw.copyCliCommand();
    assert(copied.includes(sw.slotSavedWavFilename('host')), `expected slotSavedWavFilename in CLI cmd: ${copied}`);
    assert(sw.els.cliToolsStatus.textContent.includes('save/export Host Slot WAV to disk first before running') || sw.els.cliToolsStatus.textContent.includes('Save/export Host Slot WAV to disk first before running'));
    assert(sw.els.cliToolsStatus.textContent.includes("replace 'kick_loop_slotA.wav' with your local 'kick_loop.wav' path — browsers hide local folder paths on drag-and-drop"), sw.els.cliToolsStatus.textContent);

    // Unbounced uploaded Host + Donor in chimera mode (using .path fallback when .name absent)
    sw.state.mode = 'chimera';
    sw.state.host = makeSlot('host', { path: 'host_drag.wav', cli_path: null, can_undo: false });
    sw.state.donor = makeSlot('donor', { path: 'donor_drag.wav', name: 'donor_drag.wav', cli_path: null, can_undo: false });
    await sw.copyCliCommand();
    assert(sw.els.cliToolsStatus.textContent.includes("replace 'host_drag_slotA.wav' / 'donor_drag_slotB.wav' with your local 'host_drag.wav' / 'donor_drag.wav' paths — browsers hide local folder paths on drag-and-drop"), sw.els.cliToolsStatus.textContent);

    // Bounced slot (can_undo = true) does NOT append drag-and-drop privacy hint
    sw.state.mode = 'single';
    sw.state.host = makeSlot('host', { path: 'bounced_host.wav', name: 'bounced_host.wav', cli_path: null, can_undo: true });
    await sw.copyCliCommand();
    assert(!sw.els.cliToolsStatus.textContent.includes('browsers hide local folder paths on drag-and-drop'), sw.els.cliToolsStatus.textContent);

    // Built-in demo fixture with cli_path does NOT emit export warning or privacy hint
    sw.state.host = makeSlot('host', { path: 'demo:corner1_percussive', cli_path: 'demo:corner1_percussive', can_undo: false });
    await sw.copyCliCommand();
    assert(!sw.els.cliToolsStatus.textContent.includes('Save/export'));
    assert(!sw.els.cliToolsStatus.textContent.includes('browsers hide local folder paths'));
  }

  // === Item 8 (P10): detectLayerSoloSlug preserves custom multi-layer tweaks ===
  {
    const sw = await bootApp();
    // Pure solo patch -> detected
    assert.strictEqual(
      sw.detectLayerSoloSlug({
        preset: '05_body_only',
        params: { macros: { tonal_mix: 1.0, hit_punch: 0.0, dust_mix: 0.0 } },
      }),
      '05_body_only'
    );
    // Solo preset paired with >= 2 non-zero mix sliders -> returns null, importJsonPatchText keeps (modified) without forcing state.solo
    assert.strictEqual(
      sw.detectLayerSoloSlug({
        preset: '05_body_only',
        params: { macros: { tonal_mix: 1.0, hit_punch: 0.5, dust_mix: 0.0 } },
      }),
      null
    );
    assert.strictEqual(
      sw.detectLayerSoloSlug({
        preset: '06b_hits_only',
        params: { macros: { tonal_mix: 0.3, hit_punch: 1.0, dust_mix: 0.0 } },
      }),
      null
    );
    assert.strictEqual(
      sw.detectLayerSoloSlug({
        preset: '06_dust_only',
        params: { macros: { tonal_mix: 0.0, hit_punch: 0.4, dust_mix: 1.0 } },
      }),
      null
    );

    sw.importJsonPatchText(
      JSON.stringify({
        preset: '05_body_only',
        params: { macros: { tonal_mix: 1.0, hit_punch: 0.6, dust_mix: 0.0 } },
      }),
      'custom_body.json'
    );
    assert.strictEqual(sw.state.activePresetSlug, '05_body_only');
    assert.deepStrictEqual(clone(sw.state.solo), { tonal: false, transients: false, dust: false });
    const rowHits = sw.sliderRows().find((r) => r.dataset.param === 'hit_punch');
    assert.strictEqual(sw.getSliderModelValue(rowHits), 0.6);
  }

  // === Item 10 (P15): Auto-demo load sets state.demoLoading & disables #load-demo-cta for presets & recipes ===
  {
    let analyzeGate = null;
    const sw = await bootApp({
      customFetch: (url, init) => {
        if (url === '/api/analyze') {
          const body = JSON.parse(init.body || '{}');
          return (async () => {
            if (analyzeGate) await analyzeGate.promise;
            return {
              ok: true,
              status: 200,
              headers: makeHeaders(),
              json: async () => makeSlot(body.slot || 'host', { path: body.path || 'demo:corner1_percussive' }),
            };
          })();
        }
        if (url === '/api/preview') {
          return Promise.resolve({
            ok: true,
            status: 200,
            headers: makeHeaders({ 'X-Render-Ms': '5.0', 'X-Output-Duration-Sec': '1.0' }),
            arrayBuffer: async () => new ArrayBuffer(32),
          });
        }
        return null;
      },
    });

    // Case A: Sculpt Preset auto-demo load
    sw.state.host = null;
    sw.state.donor = null;
    analyzeGate = deferred();
    const lofiBtn = sw.els.presetButtons.querySelectorAll('.preset-btn').find((b) => b.dataset.slug === '09_dusty_lofi_cassette');
    assert(lofiBtn, 'expected 09_dusty_lofi_cassette button');
    const presetClickP = lofiBtn.click();
    assert.strictEqual(sw.state.demoLoading, true, 'demoLoading must be true while preset auto-demo is in flight');
    assert.strictEqual(sw.els.loadDemoCta.disabled, true, '#load-demo-cta must be disabled during preset auto-demo');
    assert.strictEqual(sw.els.loadDemoCta.textContent, 'Loading Demo...');
    analyzeGate.resolve();
    await presetClickP;
    assert.strictEqual(sw.state.demoLoading, false);
    assert.strictEqual(sw.els.loadDemoCta.disabled, false);
    assert.strictEqual(sw.els.loadDemoCta.textContent, 'Load & Play Built-in Demo');

    // Case B: Chimera Recipe auto-demo load (even when analyze fails, finally restores state)
    sw.state.host = null;
    sw.state.donor = null;
    analyzeGate = deferred();
    const recBtn = sw.els.recipeButtons.querySelectorAll('.preset-btn').find((b) => b.dataset.slug === '01_body_x_drum_hits');
    assert(recBtn, 'expected 01_body_x_drum_hits recipe button');
    const recClickP = recBtn.click();
    assert.strictEqual(sw.state.demoLoading, true, 'demoLoading must be true while recipe auto-demo is in flight');
    assert.strictEqual(sw.els.loadDemoCta.disabled, true, '#load-demo-cta must be disabled during recipe auto-demo');
    analyzeGate.reject(new Error('simulated analyze failure'));
    await recClickP;
    assert.strictEqual(sw.state.demoLoading, false, 'demoLoading must reset in finally');
    assert.strictEqual(sw.els.loadDemoCta.disabled, false, '#load-demo-cta must re-enable in finally');
  }

  // === Item 14 (P30): undoBounce() preserves bounceOrderStack on failure & attaches retry callback ===
  {
    let undoMode = 'http_500';
    const sw = await bootApp({
      customFetch: (url) => {
        if (url === '/api/undo-bounce') {
          if (undoMode === 'http_500') {
            return Promise.resolve({
              ok: false,
              status: 500,
              headers: makeHeaders(),
              json: async () => ({ error: 'disk busy' }),
            });
          }
          if (undoMode === 'network_err') {
            return Promise.reject(new Error('offline'));
          }
          return Promise.resolve({
            ok: true,
            status: 200,
            headers: makeHeaders(),
            json: async () => makeSlot('host', { can_undo: false }),
          });
        }
        return null;
      },
    });
    sw.state.host = makeSlot('host', { can_undo: true });
    sw.state.bounceOrderStack = ['host'];
    sw.state.bounceUndoHistory = { host: [{ didReset: false }] };

    // 1. HTTP 500: stack preserved & retry callback attached
    await sw.undoBounce();
    assert.deepStrictEqual(clone(sw.state.bounceOrderStack), ['host']);
    assert.strictEqual(sw.state.bounceUndoHistory.host.length, 1);
    assert.strictEqual(sw.els.errorBanner.hidden, false);
    assert.strictEqual(sw.els.errorRetryBtn.hidden, false);

    // 2. Retry via #error-retry-btn hits network error: stack still preserved
    undoMode = 'network_err';
    await sw.els.errorRetryBtn.click();
    for (let i = 0; i < 20 && sw.state.slotMutationBusy; i++) {
      await new Promise((r) => setTimeout(r, 0));
    }
    assert.deepStrictEqual(clone(sw.state.bounceOrderStack), ['host']);
    assert.strictEqual(sw.state.bounceUndoHistory.host.length, 1);
    assert.strictEqual(sw.els.errorRetryBtn.hidden, false);

    // 3. Retry via #error-retry-btn succeeds: stack & undo history finally popped
    undoMode = 'ok';
    await sw.els.errorRetryBtn.click();
    for (let i = 0; i < 20 && sw.state.slotMutationBusy; i++) {
      await new Promise((r) => setTimeout(r, 0));
    }
    assert.deepStrictEqual(clone(sw.state.bounceOrderStack), []);
    assert.strictEqual(sw.state.bounceUndoHistory.host.length, 0);
    assert.strictEqual(sw.els.errorBanner.hidden, true);
  }
})();
"#;

    let mut child = Command::new("node")
        .arg("-")
        .current_dir(manifest_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn node");
    {
        let mut stdin = child.stdin.take().expect("node stdin");
        stdin
            .write_all(harness.as_bytes())
            .expect("write JS harness to node stdin");
    }
    let eval_out = child.wait_with_output().expect("wait for node");
    assert!(
        eval_out.status.success(),
        "Web UI Round 29 Node harness failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&eval_out.stdout),
        String::from_utf8_lossy(&eval_out.stderr)
    );
}

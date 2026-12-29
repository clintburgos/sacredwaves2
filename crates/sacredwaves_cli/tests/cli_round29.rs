//! Black-box CLI Round 29 acceptance and regression tests covering presets isolation note, JSON range-clamp warnings across sculpt/stems/chimera, recursive and multi-dir sample-pack batching, --bypass-ceiling JSON warnings, and exact CLI flag alias echoing.

#![warn(missing_docs)]

use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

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

fn write_tiny_wav(path: &Path, freq_hz: f64) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let sr = 44_100u32;
    let n = 4410usize;
    let samples: Vec<f64> = (0..n)
        .map(|i| {
            let t = i as f64 / sr as f64;
            0.35 * (TAU * freq_hz * t).sin()
        })
        .collect();
    let buf = AudioBuffer::stereo(sr, samples.clone(), samples);
    save_wav(path, &buf, ExportBitDepth::Pcm16).unwrap();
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
fn cli_round29_presets_slug_order_and_isolation_note() {
    let (code, stdout, stderr) = run_cli(&["presets"]);
    assert_eq!(code, 0, "presets stderr: {stderr}");

    let p05 = stdout
        .find("05_body_only")
        .expect("05_body_only in presets");
    let p06 = stdout
        .find("06_dust_only")
        .expect("06_dust_only in presets");
    let p06b = stdout
        .find("06b_hits_only")
        .expect("06b_hits_only in presets");
    assert!(
        p05 < p06 && p06 < p06b,
        "presets summary must retain 05_body_only -> 06_dust_only -> 06b_hits_only order:\n{stdout}"
    );
    assert!(
        stdout.contains("Note (Body -> Hits -> Dust Isolation): 05_body_only, 06b_hits_only, and 06_dust_only (ordered 05 -> 06 -> 06b for v0.1 slug stability)"),
        "presets summary missing isolation ordering note:\n{stdout}"
    );
    assert!(
        !stdout.contains("LayerMask solo"),
        "presets summary must not use 'LayerMask solo':\n{stdout}"
    );
}

#[test]
fn cli_round29_json_range_clamp_warnings_and_extreme_handling() {
    let tmp = TempDirGuard::new("sacredwaves_r29_json_clamp");
    let patch_nom = tmp.0.join("patch_nom.json");
    fs::write(
        &patch_nom,
        r#"{
  "params": {
    "macros": { "sub_lock": 2.0 },
    "nonlinear": { "warmth_drive": 8.5 },
    "psycho": { "sub_clean_strength": 2.0 }
  }
}"#,
    )
    .unwrap();
    let patch_nom_s = patch_nom.to_str().unwrap();

    // 1. sculpt human stderr warnings
    let out_wav = tmp.0.join("sculpt_nom.wav");
    let (c_sc, _o_sc, e_sc) = run_cli(&[
        "sculpt",
        "demo:corner1",
        "--max-seconds",
        "0.1",
        "--params-json",
        patch_nom_s,
        "-o",
        out_wav.to_str().unwrap(),
    ]);
    assert_eq!(c_sc, 0, "sculpt stderr: {e_sc}");
    assert!(
        e_sc.contains("warning: JSON parameter 'nonlinear.warmth_drive' value 8.5 exceeds nominal bounds without extreme_physics [0 .. 4]; clamping to 4"),
        "sculpt stderr missing nominal warmth_drive warning:\n{e_sc}"
    );
    assert_eq!(
        e_sc.matches("sub_clean_strength").count(),
        1,
        "synced mirror must emit one sub_clean_strength warning:\n{e_sc}"
    );

    // 2. sculpt --json warnings array + --extreme silencing nominal warmth_drive warning
    let out_json_wav = tmp.0.join("sculpt_json.wav");
    let (c_sj, o_sj, e_sj) = run_cli(&[
        "sculpt",
        "demo:corner1",
        "--max-seconds",
        "0.1",
        "--params-json",
        patch_nom_s,
        "-o",
        out_json_wav.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_sj, 0, "sculpt --json stderr: {e_sj}");
    let j_sj = MiniJson::parse(o_sj.trim()).unwrap();
    let w_sj = j_sj.get("warnings").and_then(JsonVal::as_arr).unwrap();
    assert!(
        w_sj.iter().any(|w| w
            .as_str()
            .is_some_and(|s| s.contains("nonlinear.warmth_drive"))),
        "sculpt --json missing warmth_drive warning: {w_sj:?}"
    );
    assert_eq!(
        w_sj.iter()
            .filter(|w| w
                .as_str()
                .is_some_and(|s| s.contains("sub_clean_strength") || s.contains("sub_lock")))
            .count(),
        1,
        "sculpt --json must not double-warn on synced mirrors: {w_sj:?}"
    );

    let out_ext_wav = tmp.0.join("sculpt_ext.wav");
    let (c_se, o_se, e_se) = run_cli(&[
        "sculpt",
        "demo:corner1",
        "--max-seconds",
        "0.1",
        "--params-json",
        patch_nom_s,
        "--extreme",
        "-o",
        out_ext_wav.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_se, 0, "sculpt --extreme stderr: {e_se}");
    let j_se = MiniJson::parse(o_se.trim()).unwrap();
    let w_se = j_se.get("warnings").and_then(JsonVal::as_arr).unwrap();
    assert!(
        !w_se
            .iter()
            .any(|w| w.as_str().is_some_and(|s| s.contains("warmth_drive"))),
        "--extreme must silence nominal warmth_drive clamp warning: {w_se:?}"
    );
    assert!(
        w_se.iter()
            .any(|w| w.as_str().is_some_and(|s| s.contains("sub_clean_strength"))),
        "fixed-bounds sub_clean_strength warning must remain under --extreme: {w_se:?}"
    );

    // 3. stems --json warnings array
    let stems_dir = tmp.0.join("stems_out");
    let (c_st, o_st, e_st) = run_cli(&[
        "stems",
        "demo:corner1",
        "--max-seconds",
        "0.1",
        "--params-json",
        patch_nom_s,
        "--out-dir",
        stems_dir.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_st, 0, "stems --json stderr: {e_st}");
    let j_st = MiniJson::parse(o_st.trim()).unwrap();
    let w_st = j_st.get("warnings").and_then(JsonVal::as_arr).unwrap();
    assert!(
        w_st.iter().any(|w| w
            .as_str()
            .is_some_and(|s| s.contains("nonlinear.warmth_drive"))),
        "stems --json missing warmth_drive warning: {w_st:?}"
    );

    // 4. chimera --json warnings array (SculptParams + ChimeraParams)
    let patch_chim = tmp.0.join("patch_chim.json");
    fs::write(
        &patch_chim,
        r#"{
  "mode": "chimera",
  "params": { "nonlinear": { "warmth_drive": 8.5 } },
  "chimera": { "body_from_donor": 1.5 }
}"#,
    )
    .unwrap();
    let chim_wav = tmp.0.join("chim_out.wav");
    let (c_ch, o_ch, e_ch) = run_cli(&[
        "chimera",
        "demo:corner1",
        "demo:corner2",
        "--max-seconds",
        "0.1",
        "--params-json",
        patch_chim.to_str().unwrap(),
        "-o",
        chim_wav.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_ch, 0, "chimera --json stderr: {e_ch}");
    let j_ch = MiniJson::parse(o_ch.trim()).unwrap();
    let w_ch = j_ch.get("warnings").and_then(JsonVal::as_arr).unwrap();
    assert!(
        w_ch.iter().any(|w| w
            .as_str()
            .is_some_and(|s| s.contains("nonlinear.warmth_drive"))),
        "chimera --json missing warmth_drive warning: {w_ch:?}"
    );
    assert!(
        w_ch.iter().any(|w| w
            .as_str()
            .is_some_and(|s| s.contains("chimera.body_from_donor"))),
        "chimera --json missing chimera.body_from_donor warning: {w_ch:?}"
    );
}

#[test]
fn cli_round29_recursive_and_multi_dir_sample_pack_batching() {
    let tmp = TempDirGuard::new("sacredwaves_r29_pack");

    // Pack 1: nested folders with colliding basenames (`kicks/01.wav`, `snares/01.wav`, `kicks/deep/01.wav`)
    let pack = tmp.0.join("pack");
    write_tiny_wav(&pack.join("kicks/01.wav"), 110.0);
    write_tiny_wav(&pack.join("kicks/deep/01.wav"), 140.0);
    write_tiny_wav(&pack.join("snares/01.wav"), 330.0);
    write_tiny_wav(&pack.join("top.wav"), 220.0);

    // A. Non-recursive directory with ONLY subdirs exits 2, does not create out_dir, and hints `-r / --recursive`
    let only_subdirs = tmp.0.join("only_subdirs");
    write_tiny_wav(&only_subdirs.join("sub1/a.wav"), 220.0);
    let unused_out = tmp.0.join("unused_out");
    let (c_fail, _o_fail, e_fail) = run_cli(&[
        "sculpt",
        only_subdirs.to_str().unwrap(),
        "--out-dir",
        unused_out.to_str().unwrap(),
    ]);
    assert_eq!(c_fail, 2);
    assert!(
        !unused_out.exists(),
        "out_dir must not be created on directory validation failure"
    );
    assert!(
        e_fail.contains("is a directory containing zero supported audio files")
            && e_fail.contains("-r / --recursive"),
        "expected exit-2 hint mentioning -r / --recursive:\n{e_fail}"
    );

    // B. Non-recursive directory containing BOTH top-level audio files AND subdirs warns on stderr and --json warnings
    let out_flat = tmp.0.join("out_flat");
    let (c_flat, o_flat, e_flat) = run_cli(&[
        "sculpt",
        pack.to_str().unwrap(),
        "--out-dir",
        out_flat.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_flat, 0, "flat sculpt stderr: {e_flat}");
    assert!(out_flat.join("top.wav").is_file());
    assert!(!out_flat.join("kicks").exists());
    let j_flat = MiniJson::parse(o_flat.trim()).unwrap();
    let w_flat = j_flat.get("warnings").and_then(JsonVal::as_arr).unwrap();
    assert!(
        w_flat.iter().any(|w| {
            w.as_str().is_some_and(|s| {
                s.contains("skipped subdirectories (kicks, snares)")
                    && s.contains("-r / --recursive")
            })
        }),
        "expected skipped-subdirectories warning in --json warnings: {w_flat:?}"
    );
    assert!(
        e_flat.contains("warning: ") && e_flat.contains("skipped subdirectories (kicks, snares)"),
        "expected skipped-subdirectories warning on stderr:\n{e_flat}"
    );

    // C. Recursive sculpt (`-r`) preserves nested folders, deterministic order, per-subdir stem dedup (no 01_2.wav),
    //    AND preserves subdirs inside --export-stems
    let out_rec = tmp.0.join("out_rec");
    let stems_rec = tmp.0.join("stems_rec");
    let (c_rec, o_rec, e_rec) = run_cli(&[
        "sculpt",
        pack.to_str().unwrap(),
        "-r",
        "--out-dir",
        out_rec.to_str().unwrap(),
        "--export-stems",
        stems_rec.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_rec, 0, "recursive sculpt stderr: {e_rec}");
    assert!(out_rec.join("kicks/01.wav").is_file());
    assert!(out_rec.join("kicks/deep/01.wav").is_file());
    assert!(out_rec.join("snares/01.wav").is_file());
    assert!(out_rec.join("top.wav").is_file());
    assert!(!out_rec.join("01_2.wav").exists());
    assert!(stems_rec.join("kicks/01_body.wav").is_file());
    assert!(stems_rec.join("kicks/deep/01_body.wav").is_file());
    assert!(stems_rec.join("snares/01_body.wav").is_file());
    let j_rec = MiniJson::parse(o_rec.trim()).unwrap();
    let renders = j_rec.get("renders").and_then(JsonVal::as_arr).unwrap();
    assert_eq!(renders.len(), 4);
    let outs: Vec<&str> = renders
        .iter()
        .map(|r| r.get("output_path").and_then(JsonVal::as_str).unwrap())
        .collect();
    // Deterministic pre-order traversal: sorted files at each directory level, then sorted subdirs
    assert!(outs[0].ends_with("top.wav"), "outs: {outs:?}");
    assert!(
        outs[1].ends_with("kicks/01.wav") || outs[1].ends_with("kicks\\01.wav"),
        "outs: {outs:?}"
    );
    assert!(
        outs[2].ends_with("deep/01.wav") || outs[2].ends_with("deep\\01.wav"),
        "outs: {outs:?}"
    );
    assert!(
        outs[3].ends_with("snares/01.wav") || outs[3].ends_with("snares\\01.wav"),
        "outs: {outs:?}"
    );

    // D. Recursive `stems -r` and recursive `chimera -r` preserve folder structure
    let out_stems_cmd = tmp.0.join("out_stems_cmd");
    let (c_st, o_st, e_st) = run_cli(&[
        "stems",
        pack.to_str().unwrap(),
        "--recursive",
        "--layers",
        "body",
        "--out-dir",
        out_stems_cmd.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_st, 0, "recursive stems stderr: {e_st}");
    let j_st = MiniJson::parse(o_st.trim()).unwrap();
    assert_eq!(j_st.get("count").and_then(JsonVal::as_f64), Some(4.0));
    assert!(out_stems_cmd.join("kicks/01_body.wav").is_file());
    assert!(out_stems_cmd.join("kicks/deep/01_body.wav").is_file());
    assert!(out_stems_cmd.join("snares/01_body.wav").is_file());
    assert!(out_stems_cmd.join("top_body.wav").is_file());

    let donor = tmp.0.join("donor.wav");
    write_tiny_wav(&donor, 180.0);
    let out_chim = tmp.0.join("out_chim");
    let (c_ch, o_ch, e_ch) = run_cli(&[
        "chimera",
        pack.to_str().unwrap(),
        donor.to_str().unwrap(),
        "-r",
        "--out-dir",
        out_chim.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_ch, 0, "recursive chimera stderr: {e_ch}");
    let j_ch = MiniJson::parse(o_ch.trim()).unwrap();
    assert_eq!(j_ch.get("count").and_then(JsonVal::as_f64), Some(4.0));
    assert!(out_chim.join("kicks/01_x_donor.wav").is_file());
    assert!(out_chim.join("kicks/deep/01_x_donor.wav").is_file());
    assert!(out_chim.join("snares/01_x_donor.wav").is_file());
    assert!(out_chim.join("top_x_donor.wav").is_file());
    assert!(!out_chim.join("01_2_x_donor.wav").exists());

    // E. Multi-dir direct arguments without `-r` automatically scope under dir basenames and disambiguate duplicate names
    let set1_kicks = tmp.0.join("set1/kicks");
    let set2_kicks = tmp.0.join("set2/kicks");
    let snares_dir = pack.join("snares");
    write_tiny_wav(&set1_kicks.join("01.wav"), 90.0);
    write_tiny_wav(&set2_kicks.join("01.wav"), 100.0);
    let out_multi = tmp.0.join("out_multi");
    let (c_m, o_m, e_m) = run_cli(&[
        "sculpt",
        set1_kicks.to_str().unwrap(),
        snares_dir.to_str().unwrap(),
        set2_kicks.to_str().unwrap(),
        "--out-dir",
        out_multi.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_m, 0, "multi-dir sculpt stderr: {e_m}");
    let j_m = MiniJson::parse(o_m.trim()).unwrap();
    assert_eq!(j_m.get("count").and_then(JsonVal::as_f64), Some(3.0));
    assert!(out_multi.join("kicks/01.wav").is_file());
    assert!(out_multi.join("snares/01.wav").is_file());
    assert!(out_multi.join("kicks_2/01.wav").is_file());
}

#[test]
fn cli_round29_bypass_ceiling_json_warnings_and_quiet_suppression() {
    let tmp = TempDirGuard::new("sacredwaves_r29_bypass_json");
    let patch = tmp.0.join("bypass_patch.json");
    fs::write(&patch, r#"{"params":{"bypass_ceiling":true}}"#).unwrap();

    // 1. sculpt via --params-json + --json (without -q)
    let wav_sc = tmp.0.join("sc.wav");
    let (c_sc, o_sc, e_sc) = run_cli(&[
        "sculpt",
        "demo:corner1",
        "--max-seconds",
        "0.1",
        "--params-json",
        patch.to_str().unwrap(),
        "-o",
        wav_sc.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_sc, 0, "sculpt stderr: {e_sc}");
    let j_sc = MiniJson::parse(o_sc.trim()).unwrap();
    let w_sc = j_sc.get("warnings").and_then(JsonVal::as_arr).unwrap();
    assert!(
        w_sc.iter().any(|w| {
            w.as_str()
                .is_some_and(|s| s.contains("--bypass-ceiling enabled without --bit-depth"))
        }),
        "missing auto-32f warning in sculpt --json: {w_sc:?}"
    );
    assert!(
        e_sc.contains("warning: --bypass-ceiling enabled without --bit-depth")
            && !e_sc.contains("note: --bypass-ceiling"),
        "expected warning: without note: on stderr:\n{e_sc}"
    );

    // 2. stems via CLI flag --bypass-ceiling + --json -q (suppresses stderr warning:)
    let stems_dir = tmp.0.join("stems_bypass");
    let (c_st, o_st, e_st) = run_cli(&[
        "stems",
        "demo:corner1",
        "--max-seconds",
        "0.1",
        "--bypass-ceiling",
        "--out-dir",
        stems_dir.to_str().unwrap(),
        "--json",
        "-q",
    ]);
    assert_eq!(c_st, 0, "stems stderr: {e_st}");
    assert!(
        !e_st.contains("warning:") && !e_st.contains("note:"),
        "-q --json must suppress stderr warning/note:\n{e_st}"
    );
    let j_st = MiniJson::parse(o_st.trim()).unwrap();
    let w_st = j_st.get("warnings").and_then(JsonVal::as_arr).unwrap();
    assert!(
        w_st.iter().any(|w| {
            w.as_str()
                .is_some_and(|s| s.contains("--bypass-ceiling enabled without --bit-depth"))
        }),
        "missing auto-32f warning in stems --json -q: {w_st:?}"
    );

    // 3. chimera via --bypass-ceiling + --json
    let wav_ch = tmp.0.join("ch.wav");
    let (c_ch, o_ch, e_ch) = run_cli(&[
        "chimera",
        "demo:corner1",
        "demo:corner2",
        "--max-seconds",
        "0.1",
        "--bypass-ceiling",
        "-o",
        wav_ch.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(c_ch, 0, "chimera stderr: {e_ch}");
    let j_ch = MiniJson::parse(o_ch.trim()).unwrap();
    let w_ch = j_ch.get("warnings").and_then(JsonVal::as_arr).unwrap();
    assert!(
        w_ch.iter().any(|w| {
            w.as_str()
                .is_some_and(|s| s.contains("--bypass-ceiling enabled without --bit-depth"))
        }),
        "missing auto-32f warning in chimera --json: {w_ch:?}"
    );
}

#[test]
fn cli_round29_echoes_exact_user_flag_alias_in_range_warnings() {
    let tmp = TempDirGuard::new("sacredwaves_r29_flag_alias");

    for (flag, val, expected_prefix) in [
        ("--sub-lock", "2.0", "--sub-lock value 2"),
        ("--sub-clean", "2.0", "--sub-clean value 2"),
        ("--blend-clash", "2.0", "--blend-clash value 2"),
        ("--dissonance", "2.0", "--dissonance value 2"),
    ] {
        let out_wav = tmp.0.join(format!("{}.wav", flag.trim_start_matches('-')));
        let (code, stdout, stderr) = run_cli(&[
            "sculpt",
            "demo:corner1",
            "--max-seconds",
            "0.1",
            flag,
            val,
            "-o",
            out_wav.to_str().unwrap(),
            "--json",
        ]);
        assert_eq!(code, 0, "{flag} stderr: {stderr}");
        let j = MiniJson::parse(stdout.trim()).unwrap();
        let warns = j.get("warnings").and_then(JsonVal::as_arr).unwrap();
        assert!(
            warns
                .iter()
                .any(|w| w.as_str().is_some_and(|s| s.contains(expected_prefix))),
            "expected '{expected_prefix}' in JSON warnings for {flag}: {warns:?}"
        );
        assert!(
            stderr.contains(expected_prefix),
            "expected '{expected_prefix}' on stderr for {flag}:\n{stderr}"
        );
    }
}

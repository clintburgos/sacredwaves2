//! Black-box CLI Round 31 acceptance and regression tests covering presets narrow-terminal cards, full preset/recipe JSON metadata parity, and analyze JSON telemetry structure.

#![warn(missing_docs)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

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
    fn as_bool(&self) -> Option<bool> {
        match self {
            JsonVal::Bool(b) => Some(*b),
            _ => None,
        }
    }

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

fn assert_max_line_width(output: &str, max_cols: usize, context: &str) {
    assert!(!output.trim().is_empty(), "{context} produced empty stdout");
    for (idx, line) in output.lines().enumerate() {
        let len = line.chars().count();
        assert!(
            len <= max_cols,
            "{context} line {} exceeds {max_cols} chars ({len} chars): {line}",
            idx + 1
        );
    }
}

fn assert_canonical_params(params: &JsonVal, context: &str) {
    let macros = params
        .get("macros")
        .and_then(JsonVal::as_obj)
        .unwrap_or_else(|| panic!("{context} missing params.macros"));
    assert!(
        !macros.contains_key("sub_lock") && !macros.contains_key("blend_clash"),
        "{context} params.macros must omit deprecated sub_lock/blend_clash: {macros:?}"
    );
    let psycho = params
        .get("psycho")
        .and_then(JsonVal::as_obj)
        .unwrap_or_else(|| panic!("{context} missing params.psycho"));
    assert!(
        psycho.contains_key("sub_clean_strength") && psycho.contains_key("dissonance_gravity"),
        "{context} params.psycho must emit canonical keys: {psycho:?}"
    );
}

fn assert_preset_json_shape(obj: &JsonVal, expect_schema_version: bool, context: &str) {
    if expect_schema_version {
        assert_eq!(
            obj.get("schema_version").and_then(JsonVal::as_f64),
            Some(1.0),
            "{context} missing schema_version: 1"
        );
    }
    assert_eq!(
        obj.get("kind").and_then(JsonVal::as_str),
        Some("preset"),
        "{context} kind must be 'preset'"
    );
    let slug = obj
        .get("slug")
        .and_then(JsonVal::as_str)
        .unwrap_or_else(|| panic!("{context} missing slug"));
    assert!(
        obj.get("name").and_then(JsonVal::as_str).is_some(),
        "{context} missing name"
    );
    assert!(
        obj.get("aliases").and_then(JsonVal::as_arr).is_some(),
        "{context} missing aliases array"
    );
    assert!(
        obj.get("description").and_then(JsonVal::as_str).is_some(),
        "{context} missing description"
    );
    assert!(
        obj.get("extreme_physics")
            .and_then(JsonVal::as_bool)
            .is_some(),
        "{context} missing extreme_physics bool"
    );
    let nd = obj
        .get("non_default_params")
        .and_then(JsonVal::as_obj)
        .unwrap_or_else(|| panic!("{context} missing non_default_params object"));
    let flags = obj
        .get("cli_flags")
        .and_then(JsonVal::as_arr)
        .unwrap_or_else(|| panic!("{context} missing cli_flags array"));
    let cmd = obj
        .get("equivalent_command")
        .and_then(JsonVal::as_str)
        .unwrap_or_else(|| panic!("{context} missing equivalent_command string"));
    assert!(
        cmd.starts_with("sacredwaves sculpt <input.wav> -o <out.wav>"),
        "{context} unexpected equivalent_command: {cmd}"
    );
    if slug == "01_unedited_rebuild" {
        assert!(
            nd.is_empty(),
            "{context} 01_unedited_rebuild non_default_params must be empty"
        );
        assert!(
            flags.is_empty(),
            "{context} 01_unedited_rebuild cli_flags must be empty"
        );
    } else {
        assert!(
            !nd.is_empty(),
            "{context} {slug} non_default_params must be non-empty"
        );
        assert!(
            !flags.is_empty(),
            "{context} {slug} cli_flags must be non-empty"
        );
    }
    let params = obj
        .get("params")
        .unwrap_or_else(|| panic!("{context} missing params"));
    assert_canonical_params(params, context);
}

fn assert_recipe_json_shape(obj: &JsonVal, expect_schema_version: bool, context: &str) {
    if expect_schema_version {
        assert_eq!(
            obj.get("schema_version").and_then(JsonVal::as_f64),
            Some(1.0),
            "{context} missing schema_version: 1"
        );
    }
    assert_eq!(
        obj.get("kind").and_then(JsonVal::as_str),
        Some("chimera_recipe"),
        "{context} kind must be 'chimera_recipe'"
    );
    assert!(
        obj.get("slug").and_then(JsonVal::as_str).is_some(),
        "{context} missing slug"
    );
    assert!(
        obj.get("name").and_then(JsonVal::as_str).is_some(),
        "{context} missing name"
    );
    let aliases = obj
        .get("aliases")
        .and_then(JsonVal::as_arr)
        .unwrap_or_else(|| panic!("{context} missing aliases array"));
    assert!(aliases.is_empty(), "{context} recipe aliases must be []");
    assert!(
        obj.get("description").and_then(JsonVal::as_str).is_some(),
        "{context} missing description"
    );
    assert!(
        obj.get("recommended_host_demo")
            .and_then(JsonVal::as_str)
            .is_some(),
        "{context} missing recommended_host_demo"
    );
    assert!(
        obj.get("recommended_donor_demo")
            .and_then(JsonVal::as_str)
            .is_some(),
        "{context} missing recommended_donor_demo"
    );
    let nd = obj
        .get("non_default_params")
        .and_then(JsonVal::as_obj)
        .unwrap_or_else(|| panic!("{context} missing non_default_params object"));
    let flags = obj
        .get("cli_flags")
        .and_then(JsonVal::as_arr)
        .unwrap_or_else(|| panic!("{context} missing cli_flags array"));
    assert!(
        !nd.is_empty(),
        "{context} recipe non_default_params must be non-empty"
    );
    assert!(
        !flags.is_empty(),
        "{context} recipe cli_flags must be non-empty"
    );
    let cmd = obj
        .get("equivalent_command")
        .and_then(JsonVal::as_str)
        .unwrap_or_else(|| panic!("{context} missing equivalent_command"));
    assert!(
        cmd.starts_with("sacredwaves chimera "),
        "{context} unexpected recipe equivalent_command: {cmd}"
    );
    assert!(
        obj.get("chimera").and_then(JsonVal::as_obj).is_some(),
        "{context} missing chimera object"
    );
    let params = obj
        .get("params")
        .unwrap_or_else(|| panic!("{context} missing params"));
    assert_canonical_params(params, context);
}

#[test]
fn cli_round31_presets_cards_and_discovery() {
    // 1. presets --help mentions --cards
    let (c_h, o_h, e_h) = run_cli(&["presets", "--help"]);
    assert_eq!(c_h, 0, "presets --help stderr: {e_h}");
    assert!(
        o_h.contains("--cards"),
        "presets --help must document --cards:\n{o_h}"
    );

    // 2. presets --cards (17 preset cards, <= 78 cols, 01_unedited_rebuild shows (neutral defaults))
    let (c_pc, o_pc, e_pc) = run_cli(&["presets", "--cards"]);
    assert_eq!(c_pc, 0, "presets --cards stderr: {e_pc}");
    assert_max_line_width(&o_pc, 78, "presets --cards");
    assert!(
        o_pc.contains("01_unedited_rebuild") && o_pc.contains("(neutral defaults)"),
        "presets --cards must show 01_unedited_rebuild with (neutral defaults):\n{o_pc}"
    );
    assert!(
        o_pc.contains("16_industrial_techno_punch") && o_pc.contains("--recipes --cards"),
        "presets --cards must include all 17 presets and recipe discovery tip:\n{o_pc}"
    );

    // 3. presets --recipes --cards (7 recipe cards, <= 78 cols)
    let (c_rc, o_rc, e_rc) = run_cli(&["presets", "--recipes", "--cards"]);
    assert_eq!(c_rc, 0, "presets --recipes --cards stderr: {e_rc}");
    assert_max_line_width(&o_rc, 78, "presets --recipes --cards");
    assert!(
        o_rc.contains("body_x_drum_hits") && o_rc.contains("formant_choir_doubler"),
        "presets --recipes --cards must list all 7 chimera recipes:\n{o_rc}"
    );

    // 4. presets --all --cards (17 presets + 7 recipes, <= 78 cols)
    let (c_ac, o_ac, e_ac) = run_cli(&["presets", "--all", "--cards"]);
    assert_eq!(c_ac, 0, "presets --all --cards stderr: {e_ac}");
    assert_max_line_width(&o_ac, 78, "presets --all --cards");
    assert!(
        o_ac.contains("01_unedited_rebuild") && o_ac.contains("body_x_drum_hits"),
        "presets --all --cards must include both presets and recipes:\n{o_ac}"
    );

    // 5. presets <slug> --cards (preset + recipe, <= 78 cols)
    let (c_sc1, o_sc1, e_sc1) = run_cli(&["presets", "01_unedited_rebuild", "--cards"]);
    assert_eq!(
        c_sc1, 0,
        "presets 01_unedited_rebuild --cards stderr: {e_sc1}"
    );
    assert_max_line_width(&o_sc1, 78, "presets 01_unedited_rebuild --cards");
    assert!(
        o_sc1.contains("(neutral defaults)"),
        "single-preset card for 01_unedited_rebuild must show (neutral defaults):\n{o_sc1}"
    );

    let (c_sc2, o_sc2, e_sc2) = run_cli(&["presets", "07_psycho_dissonance_sublock", "--cards"]);
    assert_eq!(
        c_sc2, 0,
        "presets 07_psycho_dissonance_sublock --cards stderr: {e_sc2}"
    );
    assert_max_line_width(&o_sc2, 78, "presets 07_psycho_dissonance_sublock --cards");
    assert!(
        o_sc2.contains("CLI Flags:")
            && (o_sc2.contains("--sub-lock") || o_sc2.contains("--sub-clean"))
            && (o_sc2.contains("--blend-clash") || o_sc2.contains("--dissonance")),
        "single-preset card must include CLI flags:\n{o_sc2}"
    );

    let (c_scr, o_scr, e_scr) = run_cli(&["presets", "body_x_drum_hits", "--cards"]);
    assert_eq!(c_scr, 0, "presets body_x_drum_hits --cards stderr: {e_scr}");
    assert_max_line_width(&o_scr, 78, "presets body_x_drum_hits --cards");
    assert!(
        o_scr.contains("Demo Pair:") && o_scr.contains("body_x_drum_hits"),
        "single-recipe card must show Demo Pair and slug:\n{o_scr}"
    );

    // 6. presets --cards -q (<= 78 cols, suppresses footer tip)
    let (c_qc, o_qc, e_qc) = run_cli(&["presets", "--cards", "-q"]);
    assert_eq!(c_qc, 0, "presets --cards -q stderr: {e_qc}");
    assert_max_line_width(&o_qc, 78, "presets --cards -q");
    assert!(
        !o_qc.contains("--recipes --cards"),
        "presets --cards -q must suppress footer tip:\n{o_qc}"
    );

    // 7. Rejection cases: --cards=1 and --cards --full both exit 2
    let (c_val, _o_val, e_val) = run_cli(&["presets", "--cards=1"]);
    assert_eq!(c_val, 2, "presets --cards=1 must exit 2, stderr: {e_val}");
    assert!(
        e_val.contains("flag '--cards' does not take a value"),
        "presets --cards=1 unexpected stderr:\n{e_val}"
    );

    let (c_comb, _o_comb, e_comb) = run_cli(&["presets", "--cards", "--full"]);
    assert_eq!(
        c_comb, 2,
        "presets --cards --full must exit 2, stderr: {e_comb}"
    );
    assert!(
        e_comb.contains("cannot combine --cards and --full"),
        "presets --cards --full unexpected stderr:\n{e_comb}"
    );

    // 8. presets --full & --recipes --full still emit 27-col / 23-col tables + updated header note
    let expected_header_note = "Columns (see plain-English Key below, or run 'sacredwaves presets --cards' for 80-column cards or 'sacredwaves presets <name>' for a single-preset card):";

    let (c_pf, o_pf, e_pf) = run_cli(&["presets", "--full"]);
    assert_eq!(c_pf, 0, "presets --full stderr: {e_pf}");
    let mut pf_lines = o_pf.lines();
    assert_eq!(pf_lines.next(), Some(expected_header_note));
    let slug_hdr = pf_lines.next().expect("SLUG header row");
    assert!(slug_hdr.starts_with("SLUG "));
    assert_eq!(slug_hdr.split_whitespace().count(), 27);

    let (c_rf, o_rf, e_rf) = run_cli(&["presets", "--recipes", "--full"]);
    assert_eq!(c_rf, 0, "presets --recipes --full stderr: {e_rf}");
    let mut rf_lines = o_rf.lines();
    assert_eq!(rf_lines.next(), Some(expected_header_note));
    let recipe_hdr = rf_lines.next().expect("RECIPE header row");
    assert!(recipe_hdr.starts_with("RECIPE "));
    assert_eq!(recipe_hdr.split_whitespace().count(), 23);
}

#[test]
fn cli_round31_presets_json_full_metadata_parity() {
    // 1. presets --json and presets --all --json
    for args in [
        &["presets", "--json"][..],
        &["presets", "--all", "--json"][..],
    ] {
        let label = args.join(" ");
        let (code, stdout, stderr) = run_cli(args);
        assert_eq!(code, 0, "{label} stderr: {stderr}");
        let root = MiniJson::parse(stdout.trim()).unwrap();
        assert_eq!(
            root.get("schema_version").and_then(JsonVal::as_f64),
            Some(1.0)
        );
        let presets = root
            .get("presets")
            .and_then(JsonVal::as_arr)
            .expect("presets array");
        assert_eq!(presets.len(), 17);
        for (i, p) in presets.iter().enumerate() {
            assert_preset_json_shape(p, false, &format!("{label} presets[{i}]"));
        }
        let recipes = root
            .get("chimera_recipes")
            .and_then(JsonVal::as_arr)
            .expect("chimera_recipes array");
        assert_eq!(recipes.len(), 7);
        for (i, r) in recipes.iter().enumerate() {
            assert_recipe_json_shape(r, false, &format!("{label} chimera_recipes[{i}]"));
        }
        let ranges = root.get("ranges").expect("ranges object");
        assert!(ranges.get("normal").and_then(JsonVal::as_arr).is_some());
        assert!(ranges.get("extreme").and_then(JsonVal::as_arr).is_some());
    }

    // 2. presets --recipes --json
    let (c_rj, o_rj, e_rj) = run_cli(&["presets", "--recipes", "--json"]);
    assert_eq!(c_rj, 0, "presets --recipes --json stderr: {e_rj}");
    let rj = MiniJson::parse(o_rj.trim()).unwrap();
    assert_eq!(
        rj.get("schema_version").and_then(JsonVal::as_f64),
        Some(1.0)
    );
    let r_arr = rj
        .get("chimera_recipes")
        .and_then(JsonVal::as_arr)
        .expect("chimera_recipes array");
    assert_eq!(r_arr.len(), 7);
    for (i, r) in r_arr.iter().enumerate() {
        assert_recipe_json_shape(r, false, &format!("presets --recipes --json [{i}]"));
    }

    // 3. presets <slug> --json (preset + recipe parity)
    for slug in ["01_unedited_rebuild", "07_psycho_dissonance_sublock"] {
        let (code, stdout, stderr) = run_cli(&["presets", slug, "--json"]);
        assert_eq!(code, 0, "presets {slug} --json stderr: {stderr}");
        let obj = MiniJson::parse(stdout.trim()).unwrap();
        assert_preset_json_shape(&obj, true, &format!("presets {slug} --json"));
    }

    let (c_rs, o_rs, e_rs) = run_cli(&["presets", "body_x_drum_hits", "--json"]);
    assert_eq!(c_rs, 0, "presets body_x_drum_hits --json stderr: {e_rs}");
    let rs_obj = MiniJson::parse(o_rs.trim()).unwrap();
    assert_recipe_json_shape(&rs_obj, true, "presets body_x_drum_hits --json");
}

#[test]
fn cli_round31_analyze_json_telemetry_cross_check() {
    let (code, stdout, stderr) = run_cli(&["analyze", "demo:corner1", "--json"]);
    assert_eq!(code, 0, "analyze demo:corner1 --json stderr: {stderr}");
    let j = MiniJson::parse(stdout.trim()).unwrap();

    assert_eq!(j.get("schema_version").and_then(JsonVal::as_f64), Some(1.0));

    let anatomy = j
        .get("anatomy")
        .and_then(JsonVal::as_obj)
        .expect("analyze --json missing anatomy object");
    for key in [
        "fft_size",
        "hop_size",
        "partial_count",
        "partial_point_count",
        "transient_count",
        "dust_rms",
        "num_frames",
        "num_bands",
        "band_center_hz",
        "band_center_erb",
        "band_bandwidth_hz",
    ] {
        assert!(anatomy.contains_key(key), "anatomy missing '{key}'");
    }
    let num_bands = anatomy["num_bands"].as_f64().unwrap() as usize;
    assert_eq!(anatomy["band_center_hz"].as_arr().unwrap().len(), num_bands);
    assert_eq!(
        anatomy["band_center_erb"].as_arr().unwrap().len(),
        num_bands
    );
    assert_eq!(
        anatomy["band_bandwidth_hz"].as_arr().unwrap().len(),
        num_bands
    );

    for arr_key in ["layer_energies", "parseval_layer_energies"] {
        let arr = j
            .get(arr_key)
            .and_then(JsonVal::as_arr)
            .unwrap_or_else(|| panic!("missing {arr_key}"));
        assert_eq!(arr.len(), 3);
        for v in arr {
            let n = v.as_f64().unwrap();
            assert!(n.is_finite() && n >= 0.0);
        }
    }

    for pct_key in ["layer_percentages", "parseval_layer_percentages"] {
        let arr = j
            .get(pct_key)
            .and_then(JsonVal::as_arr)
            .unwrap_or_else(|| panic!("missing {pct_key}"));
        assert_eq!(arr.len(), 3);
        let sum: f64 = arr.iter().map(|v| v.as_f64().unwrap()).sum();
        assert!(
            (sum - 100.0).abs() < 1e-3,
            "{pct_key} must sum to ~100.0, got {sum}"
        );
    }

    let channels = j.get("channels").and_then(JsonVal::as_f64).unwrap() as usize;
    let per_ch = j
        .get("per_channel")
        .and_then(JsonVal::as_arr)
        .expect("missing per_channel array");
    assert_eq!(per_ch.len(), channels);
    for ch in per_ch {
        let obj = ch.as_obj().expect("per_channel entry object");
        for field in [
            "channel",
            "rms",
            "peak",
            "rms_dbfs",
            "peak_dbfs",
            "crest_factor_db",
        ] {
            assert!(
                obj.get(field).and_then(JsonVal::as_f64).is_some(),
                "per_channel entry missing numeric field '{field}'"
            );
        }
    }
}

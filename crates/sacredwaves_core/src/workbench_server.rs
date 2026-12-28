//! Zero-dependency local HTTP workbench server exposing fixture audition, sculpting, chimera grafting, and WAV export.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::audio_io;
use crate::chimera::DefaultChimeraComposer;
use crate::dust_bed::DefaultMorphologyDecomposer;
use crate::macro_lenses::DefaultMacroExtractor;
use crate::presets::{builtin_presets, json_escape, json_unescape, UnifiedAnatomyOperator};
use crate::resynth::PhaseCoherentSynthesizer;
use crate::types::{
    AlignmentMode, AnatomyOperator, AudioBuffer, ChimeraComposer, ChimeraParams,
    CoherentSynthesizer, ExportBitDepth, ExtractedMacroProfile, MacroControls, MacroExtractor,
    MorphologyDecomposer, NonlinearParams, PsychoParams, SculptError, SculptParams, SoundAnatomy,
};

const INDEX_HTML: &str = include_str!("../web/index.html");
const STYLE_CSS: &str = include_str!("../web/style.css");
const APP_JS: &str = include_str!("../web/app.js");

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 50 * 1024 * 1024;

#[derive(Clone, Debug)]
struct FixtureDef {
    slug: &'static str,
    label: &'static str,
    path: &'static str,
    recommended_max_seconds: f64,
}

const FOUR_CORNER_FIXTURES: [FixtureDef; 4] = [
    FixtureDef {
        slug: "corner1_percussive",
        label: "Corner 1 · Percussive (Loop HipHop)",
        path: "~/RustroverProjects/brut/samples/Loop HipHop.wav",
        recommended_max_seconds: 0.0,
    },
    FixtureDef {
        slug: "corner2_polyphonic",
        label: "Corner 2 · Polyphonic (Music for Cats)",
        path: "~/Music/unreleased/Vday 2023/2. Bubu - Music for Cats.wav",
        recommended_max_seconds: 12.0,
    },
    FixtureDef {
        slug: "corner3_microtexture",
        label: "Corner 3 · Microtexture (Skittering Creature)",
        path: "~/Music/suno sounds/A Skittering Self-conscious Creature, Fluttering About At Varying Rates, From... (1).wav",
        recommended_max_seconds: 12.0,
    },
    FixtureDef {
        slug: "corner4_subbass",
        label: "Corner 4 · Sub-Bass (Undulating Dark Depth)",
        path: "~/Music/suno sounds/Undulating Dark Depth, Like A Sea Creature Thrashing Thousands Of Miles Away,... (1).wav",
        recommended_max_seconds: 12.0,
    },
];

fn expand_tilde_path(raw: &str) -> PathBuf {
    if raw == "~" {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home);
        }
    } else if let Some(rest) = raw.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(raw)
}

#[derive(Clone)]
struct CachedSlot {
    id: String,
    path: String,
    duration_sec: f64,
    sample_rate: u32,
    channels: usize,
    anatomy: SoundAnatomy,
    profile: ExtractedMacroProfile,
}

struct WorkbenchState {
    slots: Mutex<HashMap<String, CachedSlot>>,
    exports_dir: PathBuf,
}

pub fn serve_workbench(port: u16, exports_dir: &Path) -> Result<(), SculptError> {
    fs::create_dir_all(exports_dir).map_err(|e| {
        SculptError::Io(format!(
            "Failed to create exports dir {}: {e}",
            exports_dir.display()
        ))
    })?;

    let addr = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&addr)
        .map_err(|e| SculptError::Io(format!("Failed to bind {addr}: {e}")))?;

    let state = Arc::new(WorkbenchState {
        slots: Mutex::new(HashMap::new()),
        exports_dir: exports_dir.to_path_buf(),
    });

    eprintln!("sacredwaves2 workbench listening on http://{addr}");
    eprintln!("exports directory: {}", exports_dir.display());

    for stream_res in listener.incoming() {
        match stream_res {
            Ok(stream) => {
                let st = Arc::clone(&state);
                thread::spawn(move || {
                    if let Err(err) = handle_connection(stream, &st) {
                        eprintln!("[workbench] connection error: {err}");
                    }
                });
            }
            Err(err) => {
                eprintln!("[workbench] accept error: {err}");
            }
        }
    }

    Ok(())
}

struct HttpRequest {
    method: String,
    path: String,
    query: HashMap<String, String>,
    body: Vec<u8>,
}

enum HttpReadError {
    Status(u16, &'static str, String),
    Io(String),
}

fn handle_connection(mut stream: TcpStream, state: &WorkbenchState) -> Result<(), SculptError> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));

    let req = match read_http_request(&mut stream) {
        Ok(Some(req)) => req,
        Ok(None) => return Ok(()),
        Err(HttpReadError::Status(code, reason, msg)) => {
            send_json_error(&mut stream, code, reason, &msg)?;
            return Ok(());
        }
        Err(HttpReadError::Io(msg)) => {
            return Err(SculptError::Io(msg));
        }
    };

    route_request(&mut stream, state, &req)
}

fn read_http_request(stream: &mut TcpStream) -> Result<Option<HttpRequest>, HttpReadError> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() >= MAX_HEADER_BYTES {
            return Err(HttpReadError::Status(
                431,
                "Request Header Fields Too Large",
                "HTTP headers exceed 64 KiB limit".to_string(),
            ));
        }
        match stream.read(&mut chunk) {
            Ok(0) => {
                if buf.is_empty() {
                    return Ok(None);
                }
                return Err(HttpReadError::Status(
                    400,
                    "Bad Request",
                    "Unexpected EOF while reading HTTP headers".to_string(),
                ));
            }
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) => return Err(HttpReadError::Io(format!("Socket read failed: {e}"))),
        }
    };

    let header_str = std::str::from_utf8(&buf[..header_end - 4]).map_err(|_| {
        HttpReadError::Status(400, "Bad Request", "Non-UTF8 HTTP headers".to_string())
    })?;

    let mut lines = header_str.split("\r\n");
    let request_line = lines.next().ok_or_else(|| {
        HttpReadError::Status(400, "Bad Request", "Missing HTTP request line".to_string())
    })?;

    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| {
            HttpReadError::Status(400, "Bad Request", "Missing HTTP method".to_string())
        })?
        .to_ascii_uppercase();
    let target = parts.next().ok_or_else(|| {
        HttpReadError::Status(400, "Bad Request", "Missing HTTP target".to_string())
    })?;

    let mut content_length: usize = 0;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((name, val)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = val.trim().parse::<usize>().map_err(|_| {
                    HttpReadError::Status(
                        400,
                        "Bad Request",
                        "Invalid Content-Length header".to_string(),
                    )
                })?;
            }
        }
    }

    if content_length > MAX_BODY_BYTES {
        return Err(HttpReadError::Status(
            413,
            "Payload Too Large",
            format!(
                "Request body exceeds {} MB limit",
                MAX_BODY_BYTES / (1024 * 1024)
            ),
        ));
    }

    let already = &buf[header_end..];
    let mut body = Vec::with_capacity(content_length);
    if already.len() >= content_length {
        body.extend_from_slice(&already[..content_length]);
    } else {
        body.extend_from_slice(already);
        let remaining = content_length - already.len();
        let start = body.len();
        body.resize(content_length, 0);
        if remaining > 0 {
            stream.read_exact(&mut body[start..]).map_err(|e| {
                HttpReadError::Io(format!("Failed reading {remaining} body bytes: {e}"))
            })?;
        }
    }

    let (raw_path, raw_query) = match target.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (target, None),
    };

    let path = percent_decode(raw_path).map_err(|e| {
        HttpReadError::Status(
            400,
            "Bad Request",
            format!("Invalid URL path encoding: {e}"),
        )
    })?;
    let query = match raw_query {
        Some(q) => parse_query(q).map_err(|e| {
            HttpReadError::Status(
                400,
                "Bad Request",
                format!("Invalid URL query encoding: {e}"),
            )
        })?,
        None => HashMap::new(),
    };

    Ok(Some(HttpRequest {
        method,
        path,
        query,
        body,
    }))
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|idx| idx + 4)
}

fn route_request(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    req: &HttpRequest,
) -> Result<(), SculptError> {
    if req.method == "OPTIONS" {
        return send_response(stream, 204, "No Content", "text/plain", &[], &[]);
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => send_response(
            stream,
            200,
            "OK",
            "text/html; charset=utf-8",
            INDEX_HTML.as_bytes(),
            &[],
        ),
        ("GET", "/style.css") => send_response(
            stream,
            200,
            "OK",
            "text/css; charset=utf-8",
            STYLE_CSS.as_bytes(),
            &[],
        ),
        ("GET", "/app.js") => send_response(
            stream,
            200,
            "OK",
            "application/javascript; charset=utf-8",
            APP_JS.as_bytes(),
            &[],
        ),
        ("GET", "/api/presets") => handle_get_presets(stream),
        ("GET", "/api/fixtures") => handle_get_fixtures(stream, state),
        ("POST", "/api/analyze") => handle_post_analyze(stream, state, &req.body),
        ("POST", "/api/upload") => handle_post_upload(stream, state, &req.query, &req.body),
        ("POST", "/api/preview") => handle_post_preview(stream, state, &req.body),
        ("POST", "/api/export") => handle_post_export(stream, state, &req.body),
        _ => send_json_error(
            stream,
            404,
            "Not Found",
            &format!("Unknown route: {} {}", req.method, req.path),
        ),
    }
}

fn handle_get_presets(stream: &mut TcpStream) -> Result<(), SculptError> {
    let presets = builtin_presets();
    let defaults = SculptParams::default();

    let mut out = String::from("{\"presets\":[");
    for (idx, p) in presets.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push('{');
        out.push_str(&format!("\"slug\":{},", json_str(p.slug)));
        out.push_str(&format!("\"name\":{},", json_str(p.name)));
        out.push_str(&format!("\"description\":{},", json_str(p.description)));
        out.push_str("\"params\":");
        out.push_str(&serialize_sculpt_params(&p.params));
        out.push('}');
    }
    out.push_str("],\"defaults\":");
    out.push_str(&serialize_sculpt_params(&defaults));
    out.push_str(",\"chimera_defaults\":");
    out.push_str(&serialize_chimera_params(&ChimeraParams::default()));
    out.push_str(",\"ranges\":{");
    out.push_str("\"normal\":{");
    out.push_str("\"pitch_shift_erb\":[-12.0,12.0,0.1],");
    out.push_str("\"dispersion_stretch\":[0.25,3.0,0.01],");
    out.push_str("\"time_stretch\":[0.25,4.0,0.01],");
    out.push_str("\"tone_body_tilt\":[-1.0,1.0,0.01],");
    out.push_str("\"micro_drift_scale\":[0.0,3.0,0.01],");
    out.push_str("\"hit_punch\":[0.0,3.0,0.01],");
    out.push_str("\"tonal_mix\":[0.0,2.0,0.01],");
    out.push_str("\"dust_mix\":[0.0,2.5,0.01],");
    out.push_str("\"sub_lock\":[0.0,1.0,0.01],");
    out.push_str("\"blend_clash\":[-1.0,1.0,0.01],");
    out.push_str("\"squeeze_amount\":[0.0,1.0,0.01],");
    out.push_str("\"squeeze_ratio\":[1.0,16.0,0.1],");
    out.push_str("\"warmth_drive\":[0.0,4.0,0.01],");
    out.push_str("\"warmth_asymmetry\":[-1.0,1.0,0.01],");
    out.push_str("\"fracture_steps\":[0.0,1.0,0.01],");
    out.push_str("\"transient_duck_tonal\":[0.0,1.0,0.01],");
    out.push_str("\"tonal_excite_dust\":[0.0,1.0,0.01],");
    out.push_str("\"dissonance_gravity\":[-1.0,1.0,0.01],");
    out.push_str("\"roughness_boost\":[0.0,2.0,0.01],");
    out.push_str("\"sub_clean_cutoff_hz\":[40.0,160.0,1.0],");
    out.push_str("\"sub_clean_strength\":[0.0,1.0,0.01],");
    out.push_str("\"missing_fundamental\":[0.0,1.0,0.01]");
    out.push_str("},\"extreme\":{");
    out.push_str("\"pitch_shift_erb\":[-24.0,24.0,0.1],");
    out.push_str("\"dispersion_stretch\":[0.05,8.0,0.01],");
    out.push_str("\"time_stretch\":[0.1,10.0,0.01],");
    out.push_str("\"tone_body_tilt\":[-2.5,2.5,0.01],");
    out.push_str("\"micro_drift_scale\":[0.0,8.0,0.01],");
    out.push_str("\"hit_punch\":[0.0,6.0,0.01],");
    out.push_str("\"tonal_mix\":[0.0,4.0,0.01],");
    out.push_str("\"dust_mix\":[0.0,5.0,0.01],");
    out.push_str("\"sub_lock\":[0.0,1.0,0.01],");
    out.push_str("\"blend_clash\":[-3.0,3.0,0.01],");
    out.push_str("\"squeeze_amount\":[0.0,1.0,0.01],");
    out.push_str("\"squeeze_ratio\":[1.0,32.0,0.1],");
    out.push_str("\"warmth_drive\":[0.0,12.0,0.01],");
    out.push_str("\"warmth_asymmetry\":[-1.0,1.0,0.01],");
    out.push_str("\"fracture_steps\":[0.0,1.0,0.01],");
    out.push_str("\"transient_duck_tonal\":[0.0,1.0,0.01],");
    out.push_str("\"tonal_excite_dust\":[0.0,1.0,0.01],");
    out.push_str("\"dissonance_gravity\":[-3.0,3.0,0.01],");
    out.push_str("\"roughness_boost\":[0.0,5.0,0.01],");
    out.push_str("\"sub_clean_cutoff_hz\":[40.0,220.0,1.0],");
    out.push_str("\"sub_clean_strength\":[0.0,1.0,0.01],");
    out.push_str("\"missing_fundamental\":[0.0,2.0,0.01]");
    out.push_str("}}}");

    send_json_ok(stream, &out)
}

fn handle_get_fixtures(stream: &mut TcpStream, state: &WorkbenchState) -> Result<(), SculptError> {
    let mut out = String::from("{\"fixtures\":[");
    for (idx, fix) in FOUR_CORNER_FIXTURES.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let resolved = expand_tilde_path(fix.path);
        let exists = resolved.is_file();
        out.push('{');
        out.push_str(&format!("\"slug\":{},", json_str(fix.slug)));
        out.push_str(&format!("\"label\":{},", json_str(fix.label)));
        out.push_str(&format!("\"path\":{},", json_str(fix.path)));
        out.push_str(&format!("\"exists\":{},", exists));
        out.push_str(&format!(
            "\"recommended_max_seconds\":{}",
            json_num(fix.recommended_max_seconds)
        ));
        out.push('}');
    }
    out.push_str("],\"exports\":[");

    let mut exported_files = Vec::new();
    collect_wav_files(&state.exports_dir, &state.exports_dir, &mut exported_files);
    exported_files.sort_by(|a, b| a.0.cmp(&b.0));

    for (idx, (rel_name, full_path, bytes)) in exported_files.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push('{');
        out.push_str(&format!("\"name\":{},", json_str(rel_name)));
        out.push_str(&format!(
            "\"path\":{},",
            json_str(&full_path.to_string_lossy())
        ));
        out.push_str(&format!("\"bytes\":{bytes}"));
        out.push('}');
    }

    out.push_str("]}");
    send_json_ok(stream, &out)
}

fn collect_wav_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf, u64)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_wav_files(root, &path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("wav"))
            .unwrap_or(false)
        {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .to_string();
            let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
            out.push((rel, path, bytes));
        }
    }
}

fn handle_post_analyze(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    body: &[u8],
) -> Result<(), SculptError> {
    let body_str = match std::str::from_utf8(body) {
        Ok(s) => s,
        Err(_) => return send_json_error(stream, 400, "Bad Request", "Body is not valid UTF-8"),
    };
    let json = match parse_json(body_str) {
        Ok(v) => v,
        Err(e) => {
            return send_json_error(stream, 400, "Bad Request", &format!("Invalid JSON: {e}"))
        }
    };

    let Some(path) = json.get("path").and_then(JsonValue::as_str) else {
        return send_json_error(stream, 400, "Bad Request", "Missing required 'path' field");
    };
    let slot = json
        .get("slot")
        .and_then(JsonValue::as_str)
        .unwrap_or("host");
    if slot != "host" && slot != "donor" {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            "Field 'slot' must be 'host' or 'donor'",
        );
    }
    let max_seconds = json
        .get("max_seconds")
        .and_then(JsonValue::as_f64)
        .unwrap_or(15.0);

    let resolved_path = expand_tilde_path(path);
    let mut audio = match audio_io::load_audio(&resolved_path) {
        Ok(a) => a,
        Err(e) => {
            return send_json_error(
                stream,
                400,
                "Bad Request",
                &format!("Audio decode error: {e}"),
            )
        }
    };
    trim_audio_buffer(&mut audio, max_seconds);

    match analyze_and_cache(state, slot, path, &audio) {
        Ok(payload) => send_json_ok(stream, &payload),
        Err(e) => send_json_error(stream, 500, "Internal Server Error", &format!("{e}")),
    }
}

fn handle_post_upload(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    query: &HashMap<String, String>,
    body: &[u8],
) -> Result<(), SculptError> {
    if body.is_empty() {
        return send_json_error(stream, 400, "Bad Request", "Upload body is empty");
    }

    let slot = query.get("slot").map(|s| s.as_str()).unwrap_or("host");
    if slot != "host" && slot != "donor" {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            "Query param 'slot' must be 'host' or 'donor'",
        );
    }

    let name = query
        .get("name")
        .map(|s| s.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("upload.wav");
    let max_seconds = query
        .get("max_seconds")
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(15.0);

    let hint_ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());

    let mut audio = match audio_io::load_audio_bytes(body, hint_ext.as_deref()) {
        Ok(a) => a,
        Err(e) => {
            return send_json_error(
                stream,
                400,
                "Bad Request",
                &format!("Audio upload decode error: {e}"),
            )
        }
    };
    trim_audio_buffer(&mut audio, max_seconds);

    match analyze_and_cache(state, slot, name, &audio) {
        Ok(payload) => send_json_ok(stream, &payload),
        Err(e) => send_json_error(stream, 500, "Internal Server Error", &format!("{e}")),
    }
}

fn trim_audio_buffer(audio: &mut AudioBuffer, max_seconds: f64) {
    if max_seconds.is_finite() && max_seconds > 0.0 && audio.sample_rate > 0 {
        let max_samples = (max_seconds * audio.sample_rate as f64).round() as usize;
        for ch in &mut audio.channels {
            if ch.len() > max_samples {
                ch.truncate(max_samples);
            }
        }
    }
}

fn analyze_and_cache(
    state: &WorkbenchState,
    slot: &str,
    path_label: &str,
    audio: &AudioBuffer,
) -> Result<String, SculptError> {
    let anatomy = DefaultMorphologyDecomposer::new().decompose(audio)?;
    let profile = DefaultMacroExtractor::new().extract_summary(&anatomy);

    let duration_sec = if anatomy.sample_rate > 0 {
        anatomy.total_samples as f64 / anatomy.sample_rate as f64
    } else {
        0.0
    };

    let cached = CachedSlot {
        id: slot.to_string(),
        path: path_label.to_string(),
        duration_sec,
        sample_rate: anatomy.sample_rate,
        channels: anatomy.num_channels,
        anatomy,
        profile,
    };

    let json_payload = serialize_slot_response(&cached);
    let mut guard = state
        .slots
        .lock()
        .map_err(|_| SculptError::Io("State lock poisoned".to_string()))?;
    guard.insert(slot.to_string(), cached);

    Ok(json_payload)
}

fn handle_post_preview(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    body: &[u8],
) -> Result<(), SculptError> {
    let started = Instant::now();
    let body_str = match std::str::from_utf8(body) {
        Ok(s) => s,
        Err(_) => return send_json_error(stream, 400, "Bad Request", "Body is not valid UTF-8"),
    };
    let json = match parse_json(body_str) {
        Ok(v) => v,
        Err(e) => {
            return send_json_error(stream, 400, "Bad Request", &format!("Invalid JSON: {e}"))
        }
    };

    let (rendered, _sculpt_params) = match render_from_request(state, &json) {
        Ok(res) => res,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };

    let wav_bytes = match audio_io::encode_wav_bytes(&rendered, ExportBitDepth::Pcm16) {
        Ok(b) => b,
        Err(e) => {
            return send_json_error(
                stream,
                500,
                "Internal Server Error",
                &format!("WAV encode failed: {e}"),
            )
        }
    };

    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let ms_header = format!("{elapsed_ms:.2}");
    send_response(
        stream,
        200,
        "OK",
        "audio/wav",
        &wav_bytes,
        &[("X-Render-Ms", &ms_header), ("Cache-Control", "no-store")],
    )
}

fn handle_post_export(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    body: &[u8],
) -> Result<(), SculptError> {
    let body_str = match std::str::from_utf8(body) {
        Ok(s) => s,
        Err(_) => return send_json_error(stream, 400, "Bad Request", "Body is not valid UTF-8"),
    };
    let json = match parse_json(body_str) {
        Ok(v) => v,
        Err(e) => {
            return send_json_error(stream, 400, "Bad Request", &format!("Invalid JSON: {e}"))
        }
    };

    let depth = match json.get("bit_depth") {
        Some(JsonValue::Number(n)) if (*n - 32.0).abs() < 0.5 => ExportBitDepth::Float32,
        Some(JsonValue::Number(n)) if (*n - 16.0).abs() < 0.5 => ExportBitDepth::Pcm16,
        Some(JsonValue::String(s)) if s.eq_ignore_ascii_case("float32") || s == "32" => {
            ExportBitDepth::Float32
        }
        Some(JsonValue::String(s)) if s.eq_ignore_ascii_case("pcm16") || s == "16" => {
            ExportBitDepth::Pcm16
        }
        _ => ExportBitDepth::Pcm24,
    };

    let mode = json
        .get("mode")
        .and_then(JsonValue::as_str)
        .unwrap_or("single");
    let requested_name = json
        .get("filename")
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    let safe_name = sanitize_export_filename(requested_name, mode, depth);
    let dest_path = state.exports_dir.join(&safe_name);

    let (rendered, _params) = match render_from_request(state, &json) {
        Ok(res) => res,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };

    if let Err(e) = audio_io::save_wav(&dest_path, &rendered, depth) {
        return send_json_error(
            stream,
            500,
            "Internal Server Error",
            &format!("Failed to write WAV export: {e}"),
        );
    }

    let bytes = fs::metadata(&dest_path).map(|m| m.len()).unwrap_or(0);
    let bit_label = match depth {
        ExportBitDepth::Pcm16 => "16",
        ExportBitDepth::Pcm24 => "24",
        ExportBitDepth::Float32 => "32f",
    };

    let payload = format!(
        "{{\"exported_path\":{},\"filename\":{},\"bytes\":{},\"bit_depth\":{}}}",
        json_str(&dest_path.to_string_lossy()),
        json_str(&safe_name),
        bytes,
        json_str(bit_label)
    );
    send_json_ok(stream, &payload)
}

fn render_from_request(
    state: &WorkbenchState,
    json: &JsonValue,
) -> Result<(AudioBuffer, SculptParams), (u16, &'static str, String)> {
    let mode = json
        .get("mode")
        .and_then(JsonValue::as_str)
        .unwrap_or("single");
    let host_id = json
        .get("host_id")
        .and_then(JsonValue::as_str)
        .unwrap_or("host");
    let donor_id = json
        .get("donor_id")
        .and_then(JsonValue::as_str)
        .unwrap_or("donor");

    let sculpt_params = json
        .get("params")
        .map(parse_sculpt_params)
        .unwrap_or_default();

    // Clone only the needed SoundAnatomy out of the Mutex before running DSP synthesis.
    let (host_anatomy, donor_anatomy) = {
        let guard = state.slots.lock().map_err(|_| {
            (
                500,
                "Internal Server Error",
                "Workbench state lock poisoned".to_string(),
            )
        })?;
        let host = guard
            .get(host_id)
            .map(|s| s.anatomy.clone())
            .ok_or_else(|| {
                (
                    400,
                    "Bad Request",
                    format!("Host slot '{host_id}' is not loaded. Analyze or upload audio first."),
                )
            })?;
        let donor = if mode.eq_ignore_ascii_case("chimera") {
            Some(
                guard
                    .get(donor_id)
                    .map(|s| s.anatomy.clone())
                    .ok_or_else(|| {
                        (
                            400,
                            "Bad Request",
                            format!(
                                "Donor slot '{donor_id}' is not loaded. Load a donor audio clip for Chimera mode."
                            ),
                        )
                    })?,
            )
        } else {
            None
        };
        (host, donor)
    };

    let base_anatomy = if let Some(donor) = donor_anatomy {
        let chimera_params = json
            .get("chimera")
            .map(|v| parse_chimera_params(v, sculpt_params.extreme_physics))
            .unwrap_or_else(|| ChimeraParams {
                extreme_physics: sculpt_params.extreme_physics,
                ..ChimeraParams::default()
            });
        DefaultChimeraComposer::new()
            .compose(&host_anatomy, &donor, &chimera_params)
            .map_err(|e| {
                (
                    500,
                    "Internal Server Error",
                    format!("Chimera composition failed: {e}"),
                )
            })?
    } else {
        host_anatomy
    };

    let sculpted = UnifiedAnatomyOperator::new().apply(&base_anatomy, &sculpt_params);
    let rendered =
        PhaseCoherentSynthesizer::new().synthesize(&sculpted, sculpt_params.macros.time_stretch);

    Ok((rendered, sculpt_params))
}

fn sanitize_export_filename(raw: &str, mode: &str, depth: ExportBitDepth) -> String {
    let base_input = Path::new(raw.trim())
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");

    let mut clean = String::new();
    for ch in base_input.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ' ') {
            clean.push(ch);
        } else {
            clean.push('_');
        }
    }
    let clean = clean.trim().trim_matches('.').to_string();

    let stem = if clean.is_empty() {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let depth_tag = match depth {
            ExportBitDepth::Pcm16 => "16bit",
            ExportBitDepth::Pcm24 => "24bit",
            ExportBitDepth::Float32 => "32f",
        };
        format!("sacredwaves_{mode}_{depth_tag}_{ts}")
    } else if let Some(stripped) = clean
        .strip_suffix(".wav")
        .or_else(|| clean.strip_suffix(".WAV"))
    {
        stripped.trim().to_string()
    } else {
        clean
    };

    let final_stem = if stem.is_empty() {
        "sacredwaves_export".to_string()
    } else {
        stem.replace("..", "_")
    };

    format!("{final_stem}.wav")
}

fn parse_sculpt_params(val: &JsonValue) -> SculptParams {
    let mut out = SculptParams::default();
    if let Some(ext) = val.get("extreme_physics").and_then(JsonValue::as_bool) {
        out.extreme_physics = ext;
    }

    if let Some(m) = val.get("macros") {
        let d = &mut out.macros;
        set_finite(m, "pitch_shift_erb", &mut d.pitch_shift_erb);
        set_finite(m, "dispersion_stretch", &mut d.dispersion_stretch);
        set_finite(m, "time_stretch", &mut d.time_stretch);
        set_finite(m, "tone_body_tilt", &mut d.tone_body_tilt);
        set_finite(m, "micro_drift_scale", &mut d.micro_drift_scale);
        set_finite(m, "hit_punch", &mut d.hit_punch);
        set_finite(m, "tonal_mix", &mut d.tonal_mix);
        set_finite(m, "dust_mix", &mut d.dust_mix);
        set_finite(m, "sub_lock", &mut d.sub_lock);
        set_finite(m, "blend_clash", &mut d.blend_clash);
    }

    if let Some(n) = val.get("nonlinear") {
        let d = &mut out.nonlinear;
        set_finite(n, "squeeze_amount", &mut d.squeeze_amount);
        set_finite(n, "squeeze_ratio", &mut d.squeeze_ratio);
        set_finite(n, "warmth_drive", &mut d.warmth_drive);
        set_finite(n, "warmth_asymmetry", &mut d.warmth_asymmetry);
        set_finite(n, "fracture_steps", &mut d.fracture_steps);
        set_finite(n, "transient_duck_tonal", &mut d.transient_duck_tonal);
        set_finite(n, "tonal_excite_dust", &mut d.tonal_excite_dust);
    }

    if let Some(p) = val.get("psycho") {
        let d = &mut out.psycho;
        set_finite(p, "dissonance_gravity", &mut d.dissonance_gravity);
        set_finite(p, "roughness_boost", &mut d.roughness_boost);
        set_finite(p, "sub_clean_cutoff_hz", &mut d.sub_clean_cutoff_hz);
        set_finite(p, "sub_clean_strength", &mut d.sub_clean_strength);
        set_finite(p, "missing_fundamental", &mut d.missing_fundamental);
    }

    out
}

fn parse_chimera_params(val: &JsonValue, extreme_fallback: bool) -> ChimeraParams {
    let mut out = ChimeraParams {
        extreme_physics: extreme_fallback,
        ..ChimeraParams::default()
    };

    if let Some(align) = val.get("alignment").and_then(JsonValue::as_str) {
        out.alignment = match align.to_ascii_lowercase().as_str() {
            "stretch" | "stretchdonortohost" | "stretch_donor_to_host" => {
                AlignmentMode::StretchDonorToHost
            }
            "trim" | "trimorpadtohost" | "trim_or_pad_to_host" => AlignmentMode::TrimOrPadToHost,
            _ => AlignmentMode::LoopDonor,
        };
    }

    set_finite(val, "body_from_donor", &mut out.body_from_donor);
    set_finite(val, "drift_from_donor", &mut out.drift_from_donor);
    set_finite(val, "transients_from_donor", &mut out.transients_from_donor);
    set_finite(val, "dust_from_donor", &mut out.dust_from_donor);
    if let Some(ext) = val.get("extreme_physics").and_then(JsonValue::as_bool) {
        out.extreme_physics = ext;
    }

    out
}

fn set_finite(obj: &JsonValue, key: &str, target: &mut f64) {
    if let Some(v) = obj.get(key).and_then(JsonValue::as_f64) {
        if v.is_finite() {
            *target = v;
        }
    }
}

fn serialize_slot_response(slot: &CachedSlot) -> String {
    let mut out = String::from("{");
    out.push_str(&format!("\"id\":{},", json_str(&slot.id)));
    out.push_str(&format!("\"path\":{},", json_str(&slot.path)));
    out.push_str(&format!(
        "\"duration_sec\":{},",
        json_num(slot.duration_sec)
    ));
    out.push_str(&format!("\"sample_rate\":{},", slot.sample_rate));
    out.push_str(&format!("\"channels\":{},", slot.channels));
    out.push_str(&format!(
        "\"tonal_tracks\":{},",
        slot.anatomy.tonal.tracks.len()
    ));
    out.push_str(&format!(
        "\"transient_events\":{},",
        slot.anatomy.transients.events.len()
    ));
    out.push_str("\"profile\":");
    out.push_str(&serialize_profile(&slot.profile));
    out.push('}');
    out
}

fn serialize_profile(p: &ExtractedMacroProfile) -> String {
    let mut out = String::from("{");
    out.push_str(&format!(
        "\"tonal_energy_ratio\":{},",
        json_num(p.tonal_energy_ratio)
    ));
    out.push_str(&format!(
        "\"transient_density_hz\":{},",
        json_num(p.transient_density_hz)
    ));
    out.push_str(&format!(
        "\"dust_energy_ratio\":{},",
        json_num(p.dust_energy_ratio)
    ));
    out.push_str(&format!(
        "\"mean_erb_centroid\":{},",
        json_num(p.mean_erb_centroid)
    ));
    out.push_str(&format!(
        "\"drift_volatility\":{},",
        json_num(p.drift_volatility)
    ));
    out.push_str(&format!(
        "\"roughness_index\":{},",
        json_num(p.roughness_index)
    ));
    out.push_str(&format!(
        "\"sub_bass_ratio\":{},",
        json_num(p.sub_bass_ratio)
    ));
    out.push_str(&format!(
        "\"spectral_spread_erb\":{},",
        json_num(p.spectral_spread_erb)
    ));
    out.push_str("\"band_energy_histogram\":[");
    for (idx, v) in p.band_energy_histogram.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&json_num(*v));
    }
    out.push_str("]}");
    out
}

fn serialize_sculpt_params(p: &SculptParams) -> String {
    let m: &MacroControls = &p.macros;
    let n: &NonlinearParams = &p.nonlinear;
    let y: &PsychoParams = &p.psycho;
    format!(
        "{{\"extreme_physics\":{},\"macros\":{{\"pitch_shift_erb\":{},\"dispersion_stretch\":{},\"time_stretch\":{},\"tone_body_tilt\":{},\"micro_drift_scale\":{},\"hit_punch\":{},\"tonal_mix\":{},\"dust_mix\":{},\"sub_lock\":{},\"blend_clash\":{}}},\"nonlinear\":{{\"squeeze_amount\":{},\"squeeze_ratio\":{},\"warmth_drive\":{},\"warmth_asymmetry\":{},\"fracture_steps\":{},\"transient_duck_tonal\":{},\"tonal_excite_dust\":{}}},\"psycho\":{{\"dissonance_gravity\":{},\"roughness_boost\":{},\"sub_clean_cutoff_hz\":{},\"sub_clean_strength\":{},\"missing_fundamental\":{}}}}}",
        p.extreme_physics,
        json_num(m.pitch_shift_erb),
        json_num(m.dispersion_stretch),
        json_num(m.time_stretch),
        json_num(m.tone_body_tilt),
        json_num(m.micro_drift_scale),
        json_num(m.hit_punch),
        json_num(m.tonal_mix),
        json_num(m.dust_mix),
        json_num(m.sub_lock),
        json_num(m.blend_clash),
        json_num(n.squeeze_amount),
        json_num(n.squeeze_ratio),
        json_num(n.warmth_drive),
        json_num(n.warmth_asymmetry),
        json_num(n.fracture_steps),
        json_num(n.transient_duck_tonal),
        json_num(n.tonal_excite_dust),
        json_num(y.dissonance_gravity),
        json_num(y.roughness_boost),
        json_num(y.sub_clean_cutoff_hz),
        json_num(y.sub_clean_strength),
        json_num(y.missing_fundamental),
    )
}

fn serialize_chimera_params(c: &ChimeraParams) -> String {
    let align = match c.alignment {
        AlignmentMode::LoopDonor => "loop",
        AlignmentMode::StretchDonorToHost => "stretch",
        AlignmentMode::TrimOrPadToHost => "trim",
    };
    format!(
        "{{\"alignment\":{},\"body_from_donor\":{},\"drift_from_donor\":{},\"transients_from_donor\":{},\"dust_from_donor\":{},\"extreme_physics\":{}}}",
        json_str(align),
        json_num(c.body_from_donor),
        json_num(c.drift_from_donor),
        json_num(c.transients_from_donor),
        json_num(c.dust_from_donor),
        c.extreme_physics
    )
}

fn json_str(s: &str) -> String {
    format!("\"{}\"", json_escape(s))
}

fn json_num(v: f64) -> String {
    if !v.is_finite() || v == 0.0 {
        "0".to_string()
    } else {
        format!("{v}")
    }
}

fn send_json_ok(stream: &mut TcpStream, json: &str) -> Result<(), SculptError> {
    send_response(
        stream,
        200,
        "OK",
        "application/json; charset=utf-8",
        json.as_bytes(),
        &[("Cache-Control", "no-store")],
    )
}

fn send_json_error(
    stream: &mut TcpStream,
    code: u16,
    reason: &str,
    message: &str,
) -> Result<(), SculptError> {
    let payload = format!("{{\"error\":{}}}", json_str(message));
    send_response(
        stream,
        code,
        reason,
        "application/json; charset=utf-8",
        payload.as_bytes(),
        &[("Cache-Control", "no-store")],
    )
}

fn send_response(
    stream: &mut TcpStream,
    code: u16,
    reason: &str,
    content_type: &str,
    body: &[u8],
    extra_headers: &[(&str, &str)],
) -> Result<(), SculptError> {
    let mut head = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nAccess-Control-Expose-Headers: X-Render-Ms\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        head.push_str(k);
        head.push_str(": ");
        head.push_str(v);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");

    stream
        .write_all(head.as_bytes())
        .map_err(|e| SculptError::Io(format!("Failed writing HTTP response header: {e}")))?;
    if !body.is_empty() {
        stream
            .write_all(body)
            .map_err(|e| SculptError::Io(format!("Failed writing HTTP response body: {e}")))?;
    }
    stream
        .flush()
        .map_err(|e| SculptError::Io(format!("Failed flushing HTTP response: {e}")))?;
    Ok(())
}

pub fn percent_decode(input: &str) -> Result<String, SculptError> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(SculptError::InvalidParameter(
                    "Truncated percent-escape in URL".to_string(),
                ));
            }
            let hi = hex_val(bytes[i + 1]).ok_or_else(|| {
                SculptError::InvalidParameter("Invalid hex digit in URL percent-escape".to_string())
            })?;
            let lo = hex_val(bytes[i + 2]).ok_or_else(|| {
                SculptError::InvalidParameter("Invalid hex digit in URL percent-escape".to_string())
            })?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out)
        .map_err(|e| SculptError::InvalidParameter(format!("Invalid UTF-8 in URL: {e}")))
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_query(query: &str) -> Result<HashMap<String, String>, SculptError> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (percent_decode(k)?, percent_decode(v)?),
            None => (percent_decode(pair)?, String::new()),
        };
        map.insert(k, v);
    }
    Ok(map)
}

#[derive(Clone, Debug, PartialEq)]
enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

impl JsonValue {
    fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            JsonValue::Object(entries) => {
                entries.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v)
            }
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            JsonValue::Number(n) => Some(*n),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            JsonValue::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

fn parse_json(input: &str) -> Result<JsonValue, SculptError> {
    let mut parser = JsonParser {
        src: input,
        bytes: input.as_bytes(),
        pos: 0,
    };
    parser.skip_ws();
    let val = parser.parse_value()?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(SculptError::InvalidParameter(format!(
            "Trailing JSON content at byte {}",
            parser.pos
        )));
    }
    Ok(val)
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<JsonValue, SculptError> {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => self.parse_string().map(JsonValue::String),
            Some(b't') => self.expect_literal(b"true", JsonValue::Bool(true)),
            Some(b'f') => self.expect_literal(b"false", JsonValue::Bool(false)),
            Some(b'n') => self.expect_literal(b"null", JsonValue::Null),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            Some(c) => Err(SculptError::InvalidParameter(format!(
                "Unexpected JSON byte '{}' at {}",
                c as char, self.pos
            ))),
            None => Err(SculptError::InvalidParameter(
                "Unexpected end of JSON".to_string(),
            )),
        }
    }

    fn expect_literal(&mut self, lit: &[u8], val: JsonValue) -> Result<JsonValue, SculptError> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err(SculptError::InvalidParameter(format!(
                "Invalid JSON literal at byte {}",
                self.pos
            )))
        }
    }

    fn parse_string(&mut self) -> Result<String, SculptError> {
        if self.peek() != Some(b'"') {
            return Err(SculptError::InvalidParameter("Expected '\"'".to_string()));
        }
        self.pos += 1;
        let start = self.pos;
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'"' => {
                    let raw = &self.src[start..self.pos];
                    self.pos += 1;
                    return json_unescape(raw);
                }
                b'\\' => {
                    self.pos += 1;
                    if self.pos >= self.bytes.len() {
                        return Err(SculptError::InvalidParameter(
                            "Unterminated JSON string escape".to_string(),
                        ));
                    }
                    self.pos += 1;
                }
                b if b < 0x20 => {
                    return Err(SculptError::InvalidParameter(
                        "Unescaped control char in JSON string".to_string(),
                    ));
                }
                _ => {
                    self.pos += 1;
                }
            }
        }
        Err(SculptError::InvalidParameter(
            "Unterminated JSON string".to_string(),
        ))
    }

    fn parse_number(&mut self) -> Result<JsonValue, SculptError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => {
                return Err(SculptError::InvalidParameter(format!(
                    "Invalid JSON number at byte {}",
                    self.pos
                )));
            }
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(SculptError::InvalidParameter(
                    "Invalid JSON fraction".to_string(),
                ));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(SculptError::InvalidParameter(
                    "Invalid JSON exponent".to_string(),
                ));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let num_str = &self.src[start..self.pos];
        let val = num_str.parse::<f64>().map_err(|e| {
            SculptError::InvalidParameter(format!("Failed parsing JSON number '{num_str}': {e}"))
        })?;
        Ok(JsonValue::Number(val))
    }

    fn parse_array(&mut self) -> Result<JsonValue, SculptError> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(items));
                }
                _ => {
                    return Err(SculptError::InvalidParameter(format!(
                        "Expected ',' or ']' in JSON array at byte {}",
                        self.pos
                    )));
                }
            }
        }
    }

    fn parse_object(&mut self) -> Result<JsonValue, SculptError> {
        self.pos += 1; // '{'
        let mut entries = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(entries));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(SculptError::InvalidParameter(format!(
                    "Expected ':' after JSON key at byte {}",
                    self.pos
                )));
            }
            self.pos += 1;
            let val = self.parse_value()?;
            entries.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Object(entries));
                }
                _ => {
                    return Err(SculptError::InvalidParameter(format!(
                        "Expected ',' or '}}' in JSON object at byte {}",
                        self.pos
                    )));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_decode_handles_corners_3_and_4_filenames() {
        let encoded = "A%20Skittering%20Self-conscious%20Creature%2C%20Fluttering%20About%20At%20Varying%20Rates%2C%20From...%20%281%29.wav";
        let decoded = percent_decode(encoded).expect("decode corner 3");
        assert_eq!(
            decoded,
            "A Skittering Self-conscious Creature, Fluttering About At Varying Rates, From... (1).wav"
        );
    }

    #[test]
    fn sanitize_export_filename_strips_traversal_and_adds_wav() {
        assert_eq!(
            sanitize_export_filename("../../secret/my mix (v2)", "single", ExportBitDepth::Pcm24),
            "my mix _v2_.wav"
        );
        let auto = sanitize_export_filename("", "chimera", ExportBitDepth::Float32);
        assert!(auto.starts_with("sacredwaves_chimera_32f_"));
        assert!(auto.ends_with(".wav"));
    }

    #[test]
    fn trim_audio_buffer_respects_max_seconds() {
        let mut buf = AudioBuffer {
            sample_rate: 1000,
            channels: vec![vec![0.1; 5000], vec![0.2; 5000]],
        };
        trim_audio_buffer(&mut buf, 1.5);
        assert_eq!(buf.channels[0].len(), 1500);
        assert_eq!(buf.channels[1].len(), 1500);
    }

    #[test]
    fn json_parser_handles_escapes_unicode_and_scientific_numbers() {
        let raw = r#"{"path":"C:\\sounds\\A, B... (1).wav","u":"\u0041\uD834\uDD1E","n":-1.25e2,"ok":true,"arr":[1,2,null]}"#;
        let v = parse_json(raw).expect("parse json");
        assert_eq!(
            v.get("path").and_then(JsonValue::as_str),
            Some("C:\\sounds\\A, B... (1).wav")
        );
        assert_eq!(v.get("u").and_then(JsonValue::as_str), Some("A\u{1D11E}"));
        assert_eq!(v.get("n").and_then(JsonValue::as_f64), Some(-125.0));
        assert_eq!(v.get("ok").and_then(JsonValue::as_bool), Some(true));
    }

    fn http_exchange(addr: std::net::SocketAddr, request: &[u8]) -> (String, Vec<u8>) {
        let mut client = TcpStream::connect(addr).expect("connect loopback");
        client.write_all(request).expect("write request");
        client.flush().expect("flush");
        let mut raw = Vec::new();
        client.read_to_end(&mut raw).expect("read response");
        let split = find_header_end(&raw).expect("http header terminator");
        let head = String::from_utf8_lossy(&raw[..split]).to_string();
        let body = raw[split..].to_vec();
        (head, body)
    }

    #[test]
    fn workbench_http_endpoints_end_to_end() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_test_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();

        let state = Arc::new(WorkbenchState {
            slots: Mutex::new(HashMap::new()),
            exports_dir: tmp_dir.clone(),
        });
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let st_bg = Arc::clone(&state);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let s = Arc::clone(&st_bg);
                thread::spawn(move || {
                    let _ = handle_connection(stream, &s);
                });
            }
        });

        // 1. Static UI assets
        let (head, body) = http_exchange(addr, b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(head.starts_with("HTTP/1.1 200 OK"));
        assert!(String::from_utf8_lossy(&body).contains("SACREDWAVES"));

        let (head_css, _) =
            http_exchange(addr, b"GET /style.css HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(head_css.starts_with("HTTP/1.1 200 OK"));
        let (head_js, _) = http_exchange(addr, b"GET /app.js HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(head_js.starts_with("HTTP/1.1 200 OK"));

        // 2. Presets & Fixtures
        let (head_p, body_p) = http_exchange(
            addr,
            b"GET /api/presets HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(head_p.starts_with("HTTP/1.1 200 OK"));
        let presets_json = parse_json(std::str::from_utf8(&body_p).unwrap()).unwrap();
        assert!(presets_json.get("presets").is_some());
        assert!(presets_json.get("ranges").is_some());

        let (head_f, body_f) = http_exchange(
            addr,
            b"GET /api/fixtures HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(head_f.starts_with("HTTP/1.1 200 OK"));
        assert!(String::from_utf8_lossy(&body_f).contains("corner1_percussive"));

        // 3. Upload synthetic sine WAV to host & donor (with encoded special chars in filename)
        let sr = 44100u32;
        let len = 22050usize; // 0.5s
        let sine: Vec<f64> = (0..len)
            .map(|n| 0.4 * (2.0 * std::f64::consts::PI * 220.0 * (n as f64 / sr as f64)).sin())
            .collect();
        let wav_bytes = audio_io::encode_wav_bytes(
            &AudioBuffer {
                sample_rate: sr,
                channels: vec![sine.clone()],
            },
            ExportBitDepth::Pcm16,
        )
        .unwrap();

        let upload_req_head = format!(
            "POST /api/upload?slot=host&name=A%20Test%2C%20Clip...%20%281%29.wav&max_seconds=0.5 HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n",
            wav_bytes.len()
        );
        let mut upload_req = upload_req_head.into_bytes();
        upload_req.extend_from_slice(&wav_bytes);
        let (head_u, body_u) = http_exchange(addr, &upload_req);
        assert!(
            head_u.starts_with("HTTP/1.1 200 OK"),
            "upload head: {head_u}"
        );
        let up_json = parse_json(std::str::from_utf8(&body_u).unwrap()).unwrap();
        assert_eq!(up_json.get("id").and_then(JsonValue::as_str), Some("host"));
        assert_eq!(
            up_json.get("path").and_then(JsonValue::as_str),
            Some("A Test, Clip... (1).wav")
        );

        let donor_head = format!(
            "POST /api/upload?slot=donor&name=donor.wav&max_seconds=0.5 HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n",
            wav_bytes.len()
        );
        let mut donor_req = donor_head.into_bytes();
        donor_req.extend_from_slice(&wav_bytes);
        let (head_d, _) = http_exchange(addr, &donor_req);
        assert!(head_d.starts_with("HTTP/1.1 200 OK"));

        // 4. Preview (Single & Chimera)
        let preview_body =
            br#"{"mode":"single","host_id":"host","params":{"macros":{"pitch_shift_erb":1.5}}}"#;
        let preview_req = format!(
            "POST /api/preview HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{}",
            preview_body.len(),
            std::str::from_utf8(preview_body).unwrap()
        );
        let (head_prev, body_prev) = http_exchange(addr, preview_req.as_bytes());
        assert!(head_prev.starts_with("HTTP/1.1 200 OK"));
        assert!(head_prev.contains("Content-Type: audio/wav"));
        assert!(head_prev.contains("X-Render-Ms:"));
        assert!(body_prev.starts_with(b"RIFF"));

        let chimera_body = br#"{"mode":"chimera","host_id":"host","donor_id":"donor","chimera":{"alignment":"stretch","body_from_donor":0.5,"drift_from_donor":0.5,"transients_from_donor":0.5,"dust_from_donor":0.5}}"#;
        let chimera_req = format!(
            "POST /api/preview HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{}",
            chimera_body.len(),
            std::str::from_utf8(chimera_body).unwrap()
        );
        let (head_chim, body_chim) = http_exchange(addr, chimera_req.as_bytes());
        assert!(head_chim.starts_with("HTTP/1.1 200 OK"));
        assert!(body_chim.starts_with(b"RIFF"));

        // 5. Export 24-bit WAV
        let export_body =
            br#"{"mode":"single","host_id":"host","bit_depth":24,"filename":"wb_smoke_test"}"#;
        let export_req = format!(
            "POST /api/export HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{}",
            export_body.len(),
            std::str::from_utf8(export_body).unwrap()
        );
        let (head_exp, body_exp) = http_exchange(addr, export_req.as_bytes());
        assert!(head_exp.starts_with("HTTP/1.1 200 OK"));
        let exp_json = parse_json(std::str::from_utf8(&body_exp).unwrap()).unwrap();
        let exported_path = exp_json
            .get("exported_path")
            .and_then(JsonValue::as_str)
            .unwrap();
        assert!(Path::new(exported_path).is_file());

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}

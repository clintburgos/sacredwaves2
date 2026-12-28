//! Zero-dependency local HTTP workbench server exposing fixture audition, sculpting, chimera grafting, and WAV export.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::audio_io;
use crate::chimera::DefaultChimeraComposer;
use crate::demo_fixtures::{demo_corners, is_demo_uri, resolve_demo_slug};
use crate::dust_bed::DefaultMorphologyDecomposer;
use crate::macro_lenses::DefaultMacroExtractor;
use crate::presets::{
    builtin_chimera_recipes, builtin_presets, clamp_sculpt_params, json_escape, json_unescape,
    parameter_ranges, UnifiedAnatomyOperator,
};
use crate::resynth::PhaseCoherentSynthesizer;
use crate::types::{
    AlignmentMode, AnatomyOperator, AudioBuffer, ChimeraComposer, ChimeraParams, DustLayer,
    ExportBitDepth, ExtractedMacroProfile, LayerMask, MacroControls, MacroExtractor,
    MorphologyDecomposer, NonlinearParams, PsychoParams, SculptError, SculptParams, SoundAnatomy,
    SynthesizeResult, TonalLayer, TransientLayer,
};

const INDEX_HTML: &str = include_str!("../web/index.html");
const STYLE_CSS: &str = include_str!("../web/style.css");
const APP_JS: &str = include_str!("../web/app.js");

const FAVICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="7" fill="#0b0e14"/><path d="M4 16c3-7 6-7 9 0s6 7 9 0 4-5 6-1" fill="none" stroke="#38bdf8" stroke-width="2.6" stroke-linecap="round"/><path d="M4 21c3-4 6-4 9 0s6 4 9 0 4-3 6-1" fill="none" stroke="#f59e0b" stroke-width="2" stroke-linecap="round"/></svg>"##;

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 50 * 1024 * 1024;
const MAX_UNDO_DEPTH: usize = 3;
const DBFS_FLOOR: f64 = -300.0;
const EXPOSE_HEADERS: &str = "X-Render-Ms, X-Output-Duration-Sec, X-Output-Peak-Dbfs, X-Output-Rms-Dbfs, X-Ceiling-Samples, X-Sculpted-Histogram, X-Sculpted-Ratios, X-Waveform-Envelope";

#[derive(Clone)]
struct CachedSlot {
    id: String,
    path: String,
    dry_audio: AudioBuffer,
    was_trimmed: bool,
    original_duration_sec: f64,
    duration_sec: f64,
    sample_rate: u32,
    channels: usize,
    rms_dbfs: f64,
    peak_dbfs: f64,
    lineage: Option<String>,
    anatomy: SoundAnatomy,
    profile: ExtractedMacroProfile,
}

struct SlotCacheMeta<'a> {
    path_label: &'a str,
    was_trimmed: bool,
    original_duration_sec: f64,
    lineage: Option<String>,
    clear_undo: bool,
}

struct WorkbenchState {
    slots: Mutex<HashMap<String, CachedSlot>>,
    undo_stacks: Mutex<HashMap<String, Vec<CachedSlot>>>,
    preview_gen: AtomicU64,
    exports_dir: PathBuf,
}

impl WorkbenchState {
    fn new(exports_dir: PathBuf) -> Self {
        Self {
            slots: Mutex::new(HashMap::new()),
            undo_stacks: Mutex::new(HashMap::new()),
            preview_gen: AtomicU64::new(0),
            exports_dir,
        }
    }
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

    let state = Arc::new(WorkbenchState::new(exports_dir.to_path_buf()));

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
    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(120)));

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
        return send_response(stream, 204, "No Content", "text/plain", &[], &[], true);
    }

    if req.method == "GET" {
        if let Some(filename) = req.path.strip_prefix("/api/exports/") {
            return handle_get_export_file(stream, state, filename);
        }
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("HEAD", "/") | ("HEAD", "/index.html") => send_response(
            stream,
            200,
            "OK",
            "text/html; charset=utf-8",
            INDEX_HTML.as_bytes(),
            &[],
            false,
        ),
        ("HEAD", "/style.css") => send_response(
            stream,
            200,
            "OK",
            "text/css; charset=utf-8",
            STYLE_CSS.as_bytes(),
            &[],
            false,
        ),
        ("HEAD", "/app.js") => send_response(
            stream,
            200,
            "OK",
            "application/javascript; charset=utf-8",
            APP_JS.as_bytes(),
            &[],
            false,
        ),
        ("HEAD", "/favicon.ico") => send_response(
            stream,
            200,
            "OK",
            "image/svg+xml",
            FAVICON_SVG.as_bytes(),
            &[("Cache-Control", "public, max-age=86400")],
            false,
        ),
        ("GET", "/") | ("GET", "/index.html") => send_response(
            stream,
            200,
            "OK",
            "text/html; charset=utf-8",
            INDEX_HTML.as_bytes(),
            &[],
            true,
        ),
        ("GET", "/style.css") => send_response(
            stream,
            200,
            "OK",
            "text/css; charset=utf-8",
            STYLE_CSS.as_bytes(),
            &[],
            true,
        ),
        ("GET", "/app.js") => send_response(
            stream,
            200,
            "OK",
            "application/javascript; charset=utf-8",
            APP_JS.as_bytes(),
            &[],
            true,
        ),
        ("GET", "/favicon.ico") => send_response(
            stream,
            200,
            "OK",
            "image/svg+xml",
            FAVICON_SVG.as_bytes(),
            &[("Cache-Control", "public, max-age=86400")],
            true,
        ),
        ("GET", "/api/presets") => handle_get_presets(stream),
        ("GET", "/api/fixtures") => handle_get_fixtures(stream, state),
        ("GET", "/api/slots") => handle_get_slots(stream, state),
        ("GET", "/api/original") => handle_get_original(stream, state, &req.query),
        ("POST", "/api/analyze") => handle_post_analyze(stream, state, &req.body),
        ("POST", "/api/upload") => handle_post_upload(stream, state, &req.query, &req.body),
        ("POST", "/api/swap") => handle_post_swap(stream, state, &req.body),
        ("POST", "/api/bounce") => handle_post_bounce(stream, state, &req.body),
        ("POST", "/api/undo-bounce") => handle_post_undo_bounce(stream, state, &req.body),
        ("POST", "/api/preview") => handle_post_preview(stream, state, &req.body),
        ("POST", "/api/export") => handle_post_export(stream, state, &req.body),
        ("POST", "/api/export-stems") => handle_post_export_stems(stream, state, &req.body),
        _ => send_json_error(
            stream,
            404,
            "Not Found",
            &format!("Unknown route: {} {}", req.method, req.path),
        ),
    }
}

fn is_valid_slot_id(slot: &str) -> bool {
    let len = slot.len();
    (1..=64).contains(&len)
        && slot
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn handle_get_presets(stream: &mut TcpStream) -> Result<(), SculptError> {
    let presets = builtin_presets();
    let recipes = builtin_chimera_recipes();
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
    out.push_str("],\"chimera_recipes\":[");
    for (idx, r) in recipes.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push('{');
        out.push_str(&format!("\"slug\":{},", json_str(r.slug)));
        out.push_str(&format!("\"name\":{},", json_str(r.name)));
        out.push_str(&format!("\"description\":{},", json_str(r.description)));
        out.push_str("\"chimera\":");
        out.push_str(&serialize_chimera_params(&r.chimera));
        out.push_str(",\"params\":");
        out.push_str(&serialize_sculpt_params(&r.params));
        out.push('}');
    }
    out.push_str("],\"defaults\":");
    out.push_str(&serialize_sculpt_params(&defaults));
    out.push_str(",\"chimera_defaults\":");
    out.push_str(&serialize_chimera_params(&ChimeraParams::default()));
    out.push_str(",\"ranges\":{\"normal\":");
    out.push_str(&serialize_range_map(false));
    out.push_str(",\"extreme\":");
    out.push_str(&serialize_range_map(true));
    out.push_str("}}");

    send_json_ok(stream, &out)
}

fn serialize_range_map(extreme: bool) -> String {
    let mut out = String::from("{");
    for (idx, r) in parameter_ranges(extreme).iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{}:[{},{},{}]",
            json_str(r.name),
            json_num(r.min),
            json_num(r.max),
            json_num(r.step)
        ));
    }
    out.push('}');
    out
}

fn clean_display_path(raw: &str) -> String {
    if is_demo_uri(raw) {
        return resolve_demo_slug(raw).unwrap_or(raw).to_string();
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() && raw.starts_with(&home) {
            let trimmed = raw[home.len()..].trim_start_matches('/');
            return if trimmed.is_empty() {
                "~".to_string()
            } else {
                Path::new(trimmed)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(trimmed)
                    .to_string()
            };
        }
    }
    raw.to_string()
}

fn is_supported_audio_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "wav" | "m4a" | "flac" | "aif" | "aiff" | "mp3"
            )
        })
        .unwrap_or(false)
}

fn handle_get_fixtures(stream: &mut TcpStream, state: &WorkbenchState) -> Result<(), SculptError> {
    let mut out = String::from("{\"fixtures\":[");
    let corners = demo_corners();
    for (idx, fix) in corners.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push('{');
        out.push_str(&format!("\"slug\":{},", json_str(fix.short_slug)));
        out.push_str(&format!("\"label\":{},", json_str(fix.label)));
        out.push_str(&format!("\"path\":{},", json_str(fix.slug)));
        out.push_str(&format!("\"description\":{},", json_str(fix.description)));
        out.push_str("\"exists\":true,\"builtin\":true,\"recommended_max_seconds\":0}");
    }

    let mut emitted_count = corners.len();
    if let Ok(dir_str) = std::env::var("SACREDWAVES_FIXTURES_DIR") {
        let dir = PathBuf::from(dir_str.trim());
        if dir.is_dir() {
            let mut extra_files = Vec::new();
            collect_audio_files(&dir, &dir, &mut extra_files, false);
            extra_files.sort_by(|a, b| a.rel_name.cmp(&b.rel_name));
            for item in extra_files {
                if emitted_count > 0 {
                    out.push(',');
                }
                emitted_count += 1;
                let display = item.rel_name.replace('\\', "/");
                let slug = format!("dir_{}", sanitize_slug_component(&display));
                let token_path = format!("fixture:{display}");
                out.push('{');
                out.push_str(&format!("\"slug\":{},", json_str(&slug)));
                out.push_str(&format!("\"label\":{},", json_str(&display)));
                out.push_str(&format!("\"path\":{},", json_str(&token_path)));
                out.push_str("\"description\":\"External fixture from SACREDWAVES_FIXTURES_DIR\",");
                out.push_str("\"exists\":true,\"builtin\":false,\"recommended_max_seconds\":12}");
            }
        }
    }

    out.push_str("],\"exports\":[");

    let mut exported_files = Vec::new();
    collect_audio_files(
        &state.exports_dir,
        &state.exports_dir,
        &mut exported_files,
        true,
    );
    exported_files.sort_by(|a, b| {
        b.mtime_sec
            .cmp(&a.mtime_sec)
            .then_with(|| a.rel_name.cmp(&b.rel_name))
    });

    for (idx, item) in exported_files.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let rel_norm = item.rel_name.replace('\\', "/");
        let group = match Path::new(&rel_norm).parent().and_then(|p| p.to_str()) {
            Some("") | None => "top-level".to_string(),
            Some(parent) => parent.to_string(),
        };
        let label = Path::new(&rel_norm)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&rel_norm)
            .to_string();
        let token_path = format!("export:{rel_norm}");
        out.push('{');
        out.push_str(&format!("\"name\":{},", json_str(&rel_norm)));
        out.push_str(&format!("\"label\":{},", json_str(&label)));
        out.push_str(&format!("\"group\":{},", json_str(&group)));
        out.push_str(&format!("\"path\":{},", json_str(&token_path)));
        if !rel_norm.contains('/') {
            let dl_url = format!("/api/exports/{}", percent_encode_component(&rel_norm));
            out.push_str(&format!("\"download_url\":{},", json_str(&dl_url)));
        } else {
            out.push_str("\"download_url\":null,");
        }
        out.push_str(&format!("\"mtime_sec\":{},", item.mtime_sec));
        out.push_str(&format!("\"bytes\":{}", item.bytes));
        out.push('}');
    }

    out.push_str("]}");
    send_json_ok(stream, &out)
}

struct DiscoveredFile {
    rel_name: String,
    bytes: u64,
    mtime_sec: u64,
}

fn collect_audio_files(root: &Path, dir: &Path, out: &mut Vec<DiscoveredFile>, wav_only: bool) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_audio_files(root, &path, out, wav_only);
        } else {
            let matched = if wav_only {
                path.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("wav"))
                    .unwrap_or(false)
            } else {
                is_supported_audio_ext(&path)
            };
            if matched {
                let rel_name = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .to_string();
                let meta = entry.metadata().ok();
                let bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let mtime_sec = meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                out.push(DiscoveredFile {
                    rel_name,
                    bytes,
                    mtime_sec,
                });
            }
        }
    }
}

fn sanitize_slug_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_matches('_').to_string()
}

fn handle_get_slots(stream: &mut TcpStream, state: &WorkbenchState) -> Result<(), SculptError> {
    let guard = state
        .slots
        .lock()
        .map_err(|_| SculptError::Io("State lock poisoned".to_string()))?;
    let undo_guard = state
        .undo_stacks
        .lock()
        .map_err(|_| SculptError::Io("Undo lock poisoned".to_string()))?;

    let mut keys: Vec<&String> = guard.keys().collect();
    keys.sort();

    let mut out = String::from("{\"slots\":[");
    for (idx, key) in keys.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let slot = &guard[*key];
        let undo_depth = undo_guard.get(*key).map(Vec::len).unwrap_or(0);
        out.push_str(&serialize_slot_response(slot, undo_depth));
    }
    out.push_str("]}");
    send_json_ok(stream, &out)
}

fn handle_get_original(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    query: &HashMap<String, String>,
) -> Result<(), SculptError> {
    let slot = query.get("slot").map(String::as_str).unwrap_or("host");
    if !is_valid_slot_id(slot) {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            "Field 'slot' must match [A-Za-z0-9_-]{1,64}",
        );
    }

    let dry_audio = {
        let guard = state
            .slots
            .lock()
            .map_err(|_| SculptError::Io("State lock poisoned".to_string()))?;
        guard.get(slot).map(|s| s.dry_audio.clone())
    };

    let Some(audio) = dry_audio else {
        return send_json_error(
            stream,
            404,
            "Not Found",
            &format!("Slot '{slot}' is not loaded"),
        );
    };

    let wav_bytes = audio_io::encode_wav_bytes(&audio, ExportBitDepth::Pcm16)
        .map_err(|e| SculptError::Io(format!("Failed encoding original WAV for '{slot}': {e}")))?;

    send_response(
        stream,
        200,
        "OK",
        "audio/wav",
        &wav_bytes,
        &[("Cache-Control", "no-store")],
        true,
    )
}

fn handle_get_export_file(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    raw_filename: &str,
) -> Result<(), SculptError> {
    if raw_filename.is_empty()
        || raw_filename.contains('/')
        || raw_filename.contains('\\')
        || raw_filename.contains("..")
    {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            "Export filename must be a single path component",
        );
    }

    let lower = raw_filename.to_ascii_lowercase();
    let content_type = if lower.ends_with(".wav") {
        "audio/wav"
    } else if lower.ends_with(".json") {
        "application/json; charset=utf-8"
    } else {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            "Only .wav and .json export downloads are permitted",
        );
    };

    let Ok(canon_dir) = fs::canonicalize(&state.exports_dir) else {
        return send_json_error(stream, 404, "Not Found", "Exports directory unavailable");
    };
    let candidate = state.exports_dir.join(raw_filename);
    let Ok(canon_file) = fs::canonicalize(&candidate) else {
        return send_json_error(
            stream,
            404,
            "Not Found",
            &format!("Export file '{raw_filename}' not found"),
        );
    };
    if !canon_file.starts_with(&canon_dir) || !canon_file.is_file() {
        return send_json_error(
            stream,
            403,
            "Forbidden",
            "Access denied outside exports dir",
        );
    }

    let bytes = fs::read(&canon_file).map_err(|e| SculptError::Io(e.to_string()))?;
    let safe_disp = raw_filename.replace('"', "_");
    let disp_header = format!("attachment; filename=\"{safe_disp}\"");
    send_response(
        stream,
        200,
        "OK",
        content_type,
        &bytes,
        &[
            ("Content-Disposition", &disp_header),
            ("Cache-Control", "no-store"),
        ],
        true,
    )
}

fn resolve_fixture_or_file_path(
    state: &WorkbenchState,
    raw: &str,
) -> Result<(PathBuf, String), String> {
    if is_demo_uri(raw) {
        let canonical = resolve_demo_slug(raw).unwrap_or(raw).to_string();
        return Ok((PathBuf::from(&canonical), canonical));
    }
    if let Some(rel) = raw.strip_prefix("export:") {
        let clean_rel = rel.trim_start_matches(['/', '\\']);
        if clean_rel.contains("..") {
            return Err("Invalid export reference".to_string());
        }
        let target = state.exports_dir.join(clean_rel);
        let canon_dir = fs::canonicalize(&state.exports_dir)
            .map_err(|e| format!("Exports directory unavailable: {e}"))?;
        let canon_target =
            fs::canonicalize(&target).map_err(|e| format!("Export not found: {e}"))?;
        if !canon_target.starts_with(&canon_dir) {
            return Err("Export path escapes exports directory".to_string());
        }
        return Ok((canon_target, clean_rel.to_string()));
    }
    if let Some(rel) = raw.strip_prefix("fixture:") {
        let clean_rel = rel.trim_start_matches(['/', '\\']);
        if clean_rel.contains("..") {
            return Err("Invalid fixture reference".to_string());
        }
        let dir = std::env::var("SACREDWAVES_FIXTURES_DIR")
            .map_err(|_| "SACREDWAVES_FIXTURES_DIR is not set".to_string())?;
        let base = PathBuf::from(dir.trim());
        let canon_dir =
            fs::canonicalize(&base).map_err(|e| format!("Fixtures directory error: {e}"))?;
        let canon_target = fs::canonicalize(base.join(clean_rel))
            .map_err(|e| format!("Fixture not found: {e}"))?;
        if !canon_target.starts_with(&canon_dir) {
            return Err("Fixture path escapes SACREDWAVES_FIXTURES_DIR".to_string());
        }
        return Ok((canon_target, clean_rel.to_string()));
    }
    let expanded = expand_tilde_path(raw);
    let display = clean_display_path(raw);
    Ok((expanded, display))
}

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
    if !is_valid_slot_id(slot) {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            "Field 'slot' must match [A-Za-z0-9_-]{1,64}",
        );
    }
    let max_seconds = json
        .get("max_seconds")
        .and_then(JsonValue::as_f64)
        .unwrap_or(15.0);

    let (resolved_path, display_label) = match resolve_fixture_or_file_path(state, path) {
        Ok(res) => res,
        Err(msg) => return send_json_error(stream, 400, "Bad Request", &msg),
    };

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
    let original_duration_sec = audio.duration_sec();
    let was_trimmed = trim_audio_buffer(&mut audio, max_seconds);

    let meta = SlotCacheMeta {
        path_label: &display_label,
        was_trimmed,
        original_duration_sec,
        lineage: None,
        clear_undo: true,
    };
    match analyze_and_cache(state, slot, audio, meta) {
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
    if !is_valid_slot_id(slot) {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            "Query param 'slot' must match [A-Za-z0-9_-]{1,64}",
        );
    }

    let name = query
        .get("name")
        .map(|s| s.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("upload.wav");
    let clean_name = Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("upload.wav")
        .to_string();
    let max_seconds = query
        .get("max_seconds")
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(15.0);

    let hint_ext = Path::new(&clean_name)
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
    let original_duration_sec = audio.duration_sec();
    let was_trimmed = trim_audio_buffer(&mut audio, max_seconds);

    let meta = SlotCacheMeta {
        path_label: &clean_name,
        was_trimmed,
        original_duration_sec,
        lineage: None,
        clear_undo: true,
    };
    match analyze_and_cache(state, slot, audio, meta) {
        Ok(payload) => send_json_ok(stream, &payload),
        Err(e) => send_json_error(stream, 500, "Internal Server Error", &format!("{e}")),
    }
}

fn trim_audio_buffer(audio: &mut AudioBuffer, max_seconds: f64) -> bool {
    if max_seconds.is_finite() && max_seconds > 0.0 && audio.sample_rate > 0 {
        let max_samples = (max_seconds * audio.sample_rate as f64).round() as usize;
        let orig_samples = audio.channels.first().map(Vec::len).unwrap_or(0);
        if orig_samples > max_samples {
            for ch in &mut audio.channels {
                if ch.len() > max_samples {
                    ch.truncate(max_samples);
                }
            }
            return true;
        }
    }
    false
}

fn compute_audio_dbfs(audio: &AudioBuffer) -> (f64, f64) {
    let mut sum_sq = 0.0_f64;
    let mut count = 0usize;
    let mut peak = 0.0_f64;
    for ch in &audio.channels {
        for &s in ch {
            if s.is_finite() {
                let a = s.abs();
                if a > peak {
                    peak = a;
                }
                sum_sq += s * s;
            }
            count += 1;
        }
    }
    let rms = if count > 0 {
        (sum_sq / count as f64).sqrt()
    } else {
        0.0
    };
    (amp_to_dbfs(rms), amp_to_dbfs(peak))
}

#[inline]
fn amp_to_dbfs(amp: f64) -> f64 {
    if !amp.is_finite() || amp <= 1e-15 {
        DBFS_FLOOR
    } else {
        (20.0 * amp.log10()).max(DBFS_FLOOR)
    }
}

fn analyze_and_cache(
    state: &WorkbenchState,
    slot: &str,
    audio: AudioBuffer,
    meta: SlotCacheMeta<'_>,
) -> Result<String, SculptError> {
    let anatomy = DefaultMorphologyDecomposer::new().decompose(&audio)?;
    let profile = DefaultMacroExtractor::new().extract_summary(&anatomy);
    let (rms_dbfs, peak_dbfs) = compute_audio_dbfs(&audio);

    let duration_sec = if anatomy.sample_rate > 0 {
        anatomy.total_samples as f64 / anatomy.sample_rate as f64
    } else {
        0.0
    };

    let cached = CachedSlot {
        id: slot.to_string(),
        path: meta.path_label.to_string(),
        dry_audio: audio,
        was_trimmed: meta.was_trimmed,
        original_duration_sec: meta.original_duration_sec,
        duration_sec,
        sample_rate: anatomy.sample_rate,
        channels: anatomy.num_channels,
        rms_dbfs,
        peak_dbfs,
        lineage: meta.lineage,
        anatomy,
        profile,
    };

    let mut guard = state
        .slots
        .lock()
        .map_err(|_| SculptError::Io("State lock poisoned".to_string()))?;
    let mut undo_guard = state
        .undo_stacks
        .lock()
        .map_err(|_| SculptError::Io("Undo lock poisoned".to_string()))?;

    if meta.clear_undo {
        undo_guard.remove(slot);
    } else if let Some(prev) = guard.get(slot).cloned() {
        let stack = undo_guard.entry(slot.to_string()).or_default();
        if stack.len() >= MAX_UNDO_DEPTH {
            stack.remove(0);
        }
        stack.push(prev);
    }

    let undo_depth = undo_guard.get(slot).map(Vec::len).unwrap_or(0);
    let json_payload = serialize_slot_response(&cached, undo_depth);
    guard.insert(slot.to_string(), cached);

    Ok(json_payload)
}

fn handle_post_swap(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    body: &[u8],
) -> Result<(), SculptError> {
    let json = if body.is_empty() {
        JsonValue::Object(Vec::new())
    } else {
        let body_str = match std::str::from_utf8(body) {
            Ok(s) => s,
            Err(_) => {
                return send_json_error(stream, 400, "Bad Request", "Body is not valid UTF-8")
            }
        };
        match parse_json(body_str) {
            Ok(v) => v,
            Err(e) => {
                return send_json_error(stream, 400, "Bad Request", &format!("Invalid JSON: {e}"))
            }
        }
    };

    let slot_a = json
        .get("slot_a")
        .and_then(JsonValue::as_str)
        .unwrap_or("host");
    let slot_b = json
        .get("slot_b")
        .and_then(JsonValue::as_str)
        .unwrap_or("donor");
    if !is_valid_slot_id(slot_a) || !is_valid_slot_id(slot_b) {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            "Slot IDs must match [A-Za-z0-9_-]{1,64}",
        );
    }
    if slot_a == slot_b {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            "slot_a and slot_b must be distinct",
        );
    }

    let mut guard = state
        .slots
        .lock()
        .map_err(|_| SculptError::Io("State lock poisoned".to_string()))?;
    let mut undo_guard = state
        .undo_stacks
        .lock()
        .map_err(|_| SculptError::Io("Undo lock poisoned".to_string()))?;

    let old_a = guard.remove(slot_a);
    let old_b = guard.remove(slot_b);
    if old_a.is_none() && old_b.is_none() {
        return send_json_error(stream, 400, "Bad Request", "Neither slot is loaded to swap");
    }

    let stack_a = undo_guard.remove(slot_a);
    let stack_b = undo_guard.remove(slot_b);

    if let Some(mut item) = old_b {
        item.id = slot_a.to_string();
        guard.insert(slot_a.to_string(), item);
    }
    if let Some(mut item) = old_a {
        item.id = slot_b.to_string();
        guard.insert(slot_b.to_string(), item);
    }

    if let Some(mut st) = stack_b {
        for item in &mut st {
            item.id = slot_a.to_string();
        }
        undo_guard.insert(slot_a.to_string(), st);
    }
    if let Some(mut st) = stack_a {
        for item in &mut st {
            item.id = slot_b.to_string();
        }
        undo_guard.insert(slot_b.to_string(), st);
    }

    let new_a_json = guard
        .get(slot_a)
        .map(|s| {
            let depth = undo_guard.get(slot_a).map(Vec::len).unwrap_or(0);
            serialize_slot_response(s, depth)
        })
        .unwrap_or_else(|| "null".to_string());
    let new_b_json = guard
        .get(slot_b)
        .map(|s| {
            let depth = undo_guard.get(slot_b).map(Vec::len).unwrap_or(0);
            serialize_slot_response(s, depth)
        })
        .unwrap_or_else(|| "null".to_string());

    let payload = format!("{{\"host\":{new_a_json},\"donor\":{new_b_json}}}");
    send_json_ok(stream, &payload)
}

fn handle_post_bounce(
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

    let target_slot = json
        .get("target_slot")
        .and_then(JsonValue::as_str)
        .unwrap_or("host");
    if !is_valid_slot_id(target_slot) {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            "Field 'target_slot' must match [A-Za-z0-9_-]{1,64}",
        );
    }

    let rendered = match render_from_request(state, &json, LayerMask::default(), None) {
        Ok(res) => res,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };

    let raw_label = json
        .get("label")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let mode_tag = json
        .get("mode")
        .and_then(JsonValue::as_str)
        .unwrap_or("single");
    let bounce_label = raw_label
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("Bounce ({mode_tag})"));

    let duration_sec = rendered.synth.audio.duration_sec();
    let display_name = format!("{}.wav", sanitize_slug_component(&bounce_label));
    let meta = SlotCacheMeta {
        path_label: if display_name == ".wav" {
            "bounced.wav"
        } else {
            &display_name
        },
        was_trimmed: false,
        original_duration_sec: duration_sec,
        lineage: Some(bounce_label),
        clear_undo: false,
    };

    match analyze_and_cache(state, target_slot, rendered.synth.audio, meta) {
        Ok(payload) => send_json_ok(stream, &payload),
        Err(e) => send_json_error(stream, 500, "Internal Server Error", &format!("{e}")),
    }
}

fn handle_post_undo_bounce(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    body: &[u8],
) -> Result<(), SculptError> {
    let json = if body.is_empty() {
        JsonValue::Object(Vec::new())
    } else {
        let body_str = match std::str::from_utf8(body) {
            Ok(s) => s,
            Err(_) => {
                return send_json_error(stream, 400, "Bad Request", "Body is not valid UTF-8")
            }
        };
        match parse_json(body_str) {
            Ok(v) => v,
            Err(e) => {
                return send_json_error(stream, 400, "Bad Request", &format!("Invalid JSON: {e}"))
            }
        }
    };

    let slot = json
        .get("slot")
        .and_then(JsonValue::as_str)
        .unwrap_or("host");
    if !is_valid_slot_id(slot) {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            "Field 'slot' must match [A-Za-z0-9_-]{1,64}",
        );
    }

    let mut guard = state
        .slots
        .lock()
        .map_err(|_| SculptError::Io("State lock poisoned".to_string()))?;
    let mut undo_guard = state
        .undo_stacks
        .lock()
        .map_err(|_| SculptError::Io("Undo lock poisoned".to_string()))?;

    let Some(mut restored) = undo_guard.get_mut(slot).and_then(Vec::pop) else {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            &format!("No bounce undo history available for slot '{slot}'"),
        );
    };
    restored.id = slot.to_string();
    let remaining = undo_guard.get(slot).map(Vec::len).unwrap_or(0);
    let json_payload = serialize_slot_response(&restored, remaining);
    guard.insert(slot.to_string(), restored);

    send_json_ok(stream, &json_payload)
}

fn parse_bit_depth_value(val: Option<&JsonValue>, default: ExportBitDepth) -> ExportBitDepth {
    match val {
        Some(JsonValue::Number(n)) if (*n - 32.0).abs() < 0.5 => ExportBitDepth::Float32,
        Some(JsonValue::Number(n)) if (*n - 24.0).abs() < 0.5 => ExportBitDepth::Pcm24,
        Some(JsonValue::Number(n)) if (*n - 16.0).abs() < 0.5 => ExportBitDepth::Pcm16,
        Some(JsonValue::String(s)) if s.eq_ignore_ascii_case("float32") || s == "32" => {
            ExportBitDepth::Float32
        }
        Some(JsonValue::String(s)) if s.eq_ignore_ascii_case("pcm24") || s == "24" => {
            ExportBitDepth::Pcm24
        }
        Some(JsonValue::String(s)) if s.eq_ignore_ascii_case("pcm16") || s == "16" => {
            ExportBitDepth::Pcm16
        }
        _ => default,
    }
}

fn parse_layer_mask(json: &JsonValue) -> LayerMask {
    let flag = |key: &str| json.get(key).and_then(JsonValue::as_bool).unwrap_or(false);
    LayerMask::from_solo_mute(
        flag("solo_tonal"),
        flag("solo_transients"),
        flag("solo_dust"),
        flag("mute_tonal"),
        flag("mute_transients"),
        flag("mute_dust"),
    )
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

    let depth = parse_bit_depth_value(json.get("bit_depth"), ExportBitDepth::Pcm16);
    let mask = parse_layer_mask(&json);
    let my_gen = state.preview_gen.fetch_add(1, Ordering::SeqCst) + 1;

    let rendered = match render_from_request(state, &json, mask, Some((&state.preview_gen, my_gen)))
    {
        Ok(res) => res,
        Err((499, _, msg)) => return send_json_error(stream, 499, "Request Cancelled", &msg),
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };

    let wav_bytes = match audio_io::encode_wav_bytes(&rendered.synth.audio, depth) {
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

    let (hist_header, ratios_header) =
        compute_sculpted_telemetry(&rendered.sculpted, mask, &rendered.synth.layer_energies);
    let wf_header = compute_waveform_envelope(&rendered.host_dry, &rendered.synth.audio);
    let (out_rms_dbfs, out_peak_dbfs) = compute_audio_dbfs(&rendered.synth.audio);
    let out_dur = rendered.synth.audio.duration_sec();

    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let ms_header = format!("{elapsed_ms:.2}");
    let dur_header = format!("{out_dur:.4}");
    let peak_header = format!("{out_peak_dbfs:.2}");
    let rms_header = format!("{out_rms_dbfs:.2}");
    let ceil_header = rendered.synth.ceiling_samples.to_string();

    send_response(
        stream,
        200,
        "OK",
        "audio/wav",
        &wav_bytes,
        &[
            ("X-Render-Ms", &ms_header),
            ("X-Output-Duration-Sec", &dur_header),
            ("X-Output-Peak-Dbfs", &peak_header),
            ("X-Output-Rms-Dbfs", &rms_header),
            ("X-Ceiling-Samples", &ceil_header),
            ("X-Sculpted-Histogram", &hist_header),
            ("X-Sculpted-Ratios", &ratios_header),
            ("X-Waveform-Envelope", &wf_header),
            ("Cache-Control", "no-store"),
        ],
        true,
    )
}

fn compute_sculpted_telemetry(
    sculpted: &SoundAnatomy,
    mask: LayerMask,
    layer_energies: &[f64; 3],
) -> (String, String) {
    let profile = if mask == LayerMask::default() {
        DefaultMacroExtractor::new().extract_summary(sculpted)
    } else {
        let masked = SoundAnatomy {
            sample_rate: sculpted.sample_rate,
            num_channels: sculpted.num_channels,
            total_samples: sculpted.total_samples,
            grid: sculpted.grid.clone(),
            tonal: if mask.tonal {
                sculpted.tonal.clone()
            } else {
                TonalLayer { tracks: Vec::new() }
            },
            transients: if mask.transients {
                sculpted.transients.clone()
            } else {
                TransientLayer { events: Vec::new() }
            },
            dust: if mask.dust {
                sculpted.dust.clone()
            } else {
                DustLayer {
                    num_frames: 0,
                    orig_band_envelopes: Vec::new(),
                    band_envelopes: Vec::new(),
                    raw_residual: Vec::new(),
                }
            },
            tonal_warmth: sculpted.tonal_warmth,
            transient_warmth: sculpted.transient_warmth,
            dust_warmth: sculpted.dust_warmth,
        };
        DefaultMacroExtractor::new().extract_summary(&masked)
    };

    let hist_str = profile
        .band_energy_histogram
        .iter()
        .map(|v| {
            let clean = if v.is_finite() { v.max(0.0) } else { 0.0 };
            format!("{clean:.6}")
        })
        .collect::<Vec<String>>()
        .join(",");

    let e_sum = layer_energies.iter().copied().sum::<f64>();
    let (r_tonal, r_trans, r_dust) = if e_sum > 1e-18 {
        (
            (layer_energies[0] / e_sum).clamp(0.0, 1.0),
            (layer_energies[1] / e_sum).clamp(0.0, 1.0),
            (layer_energies[2] / e_sum).clamp(0.0, 1.0),
        )
    } else {
        (0.0, 0.0, 0.0)
    };
    let roughness = if mask.tonal && profile.roughness_index.is_finite() {
        profile.roughness_index.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let ratios_str = format!("{r_tonal:.6},{r_trans:.6},{r_dust:.6},{roughness:.6}");

    (hist_str, ratios_str)
}

fn compute_waveform_envelope(dry: &AudioBuffer, rendered: &AudioBuffer) -> String {
    const BINS: usize = 64;
    let in_len = dry.channels.first().map(Vec::len).unwrap_or(0);
    let out_len = rendered.channels.first().map(Vec::len).unwrap_or(0);
    let mut parts = Vec::with_capacity(BINS);

    for b in 0..BINS {
        let in_peak = slice_peak_abs(&dry.channels, b, BINS, in_len);
        let out_peak = slice_peak_abs(&rendered.channels, b, BINS, out_len);
        parts.push(format!("{in_peak:.4}:{out_peak:.4}"));
    }

    parts.join(",")
}

fn slice_peak_abs(channels: &[Vec<f64>], bin: usize, bins: usize, total_len: usize) -> f64 {
    if total_len == 0 || channels.is_empty() {
        return 0.0;
    }
    let start = (bin * total_len) / bins;
    let end = (((bin + 1) * total_len) / bins)
        .max(start + 1)
        .min(total_len);
    let mut peak = 0.0_f64;
    for ch in channels {
        for &s in &ch[start..end.min(ch.len())] {
            if s.is_finite() {
                let a = s.abs();
                if a > peak {
                    peak = a;
                }
            }
        }
    }
    peak
}

fn handle_post_export(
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

    let depth = parse_bit_depth_value(json.get("bit_depth"), ExportBitDepth::Pcm24);
    let mask = parse_layer_mask(&json);
    let mode = json
        .get("mode")
        .and_then(JsonValue::as_str)
        .unwrap_or("single");
    let preset_tag = json
        .get("preset")
        .and_then(JsonValue::as_str)
        .unwrap_or(mode);
    let requested_name = json
        .get("filename")
        .and_then(JsonValue::as_str)
        .unwrap_or("");

    let rendered = match render_from_request(state, &json, mask, None) {
        Ok(res) => res,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };

    let safe_name =
        build_smart_export_filename(requested_name, &rendered.host_label, preset_tag, depth);
    let dest_path = state.exports_dir.join(&safe_name);

    if let Err(e) = audio_io::save_wav(&dest_path, &rendered.synth.audio, depth) {
        return send_json_error(
            stream,
            500,
            "Internal Server Error",
            &format!("Failed to write WAV export: {e}"),
        );
    }

    let sidecar_name = format!("{}.json", safe_name.trim_end_matches(".wav"));
    let sidecar_path = state.exports_dir.join(&sidecar_name);
    let sidecar_json = build_patch_sidecar_json(
        mode,
        preset_tag,
        depth,
        &rendered.params,
        rendered.chimera.as_ref(),
    );
    if let Err(e) = fs::write(&sidecar_path, sidecar_json.as_bytes()) {
        return send_json_error(
            stream,
            500,
            "Internal Server Error",
            &format!("Failed to write sidecar JSON: {e}"),
        );
    }

    let bytes = fs::metadata(&dest_path).map(|m| m.len()).unwrap_or(0);
    let bit_label = bit_depth_tag(depth);
    let (rms_dbfs, peak_dbfs) = compute_audio_dbfs(&rendered.synth.audio);
    let duration_sec = rendered.synth.audio.duration_sec();
    let render_ms = started.elapsed().as_millis();
    let dl_url = format!("/api/exports/{}", percent_encode_component(&safe_name));
    let sidecar_dl_url = format!("/api/exports/{}", percent_encode_component(&sidecar_name));

    let payload = format!(
        "{{\"exported_path\":{},\"filename\":{},\"download_url\":{},\"sidecar_json_path\":{},\"sidecar_download_url\":{},\"bytes\":{},\"bit_depth\":{},\"duration_sec\":{},\"rms_dbfs\":{},\"peak_dbfs\":{},\"render_ms\":{}}}",
        json_str(&dest_path.to_string_lossy()),
        json_str(&safe_name),
        json_str(&dl_url),
        json_str(&sidecar_path.to_string_lossy()),
        json_str(&sidecar_dl_url),
        bytes,
        json_str(bit_label),
        json_num(duration_sec),
        json_num(rms_dbfs),
        json_num(peak_dbfs),
        render_ms
    );
    send_json_ok(stream, &payload)
}

fn handle_post_export_stems(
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

    let depth = parse_bit_depth_value(json.get("bit_depth"), ExportBitDepth::Pcm24);
    let prepared = match compose_and_sculpt(state, &json) {
        Ok(p) => p,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };

    let requested_base = json
        .get("base_name")
        .or_else(|| json.get("filename"))
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    let raw_stem = if !requested_base.trim().is_empty() {
        requested_base.trim().trim_end_matches(".wav").to_string()
    } else {
        clean_stem_from_label(&prepared.host_label)
    };
    let safe_base = sanitize_stem_token(&raw_stem, "sacredwaves_stems");

    let synth = PhaseCoherentSynthesizer::new();
    let layers = [
        (
            "body",
            LayerMask {
                tonal: true,
                transients: false,
                dust: false,
            },
        ),
        (
            "hits",
            LayerMask {
                tonal: false,
                transients: true,
                dust: false,
            },
        ),
        (
            "dust",
            LayerMask {
                tonal: false,
                transients: false,
                dust: true,
            },
        ),
    ];

    let mut out = String::from("{\"stems\":[");
    for (idx, (layer_name, mask)) in layers.iter().enumerate() {
        let Some(res) = synth.synthesize_with_stats(
            &prepared.sculpted,
            prepared.params.macros.time_stretch,
            prepared.params.output_gain_db,
            prepared.params.bypass_ceiling,
            *mask,
            None,
        ) else {
            return send_json_error(
                stream,
                500,
                "Internal Server Error",
                "Stem synthesis unexpectedly cancelled",
            );
        };
        let filename = format!("{safe_base}_{layer_name}.wav");
        let dest = state.exports_dir.join(&filename);
        if let Err(e) = audio_io::save_wav(&dest, &res.audio, depth) {
            return send_json_error(
                stream,
                500,
                "Internal Server Error",
                &format!("Failed writing stem '{filename}': {e}"),
            );
        }
        let bytes = fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
        let dl_url = format!("/api/exports/{}", percent_encode_component(&filename));
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"layer\":{},\"filename\":{},\"exported_path\":{},\"download_url\":{},\"bytes\":{}}}",
            json_str(layer_name),
            json_str(&filename),
            json_str(&dest.to_string_lossy()),
            json_str(&dl_url),
            bytes
        ));
    }
    out.push_str("]}");
    send_json_ok(stream, &out)
}

struct PreparedSculpt {
    sculpted: SoundAnatomy,
    params: SculptParams,
    chimera: Option<ChimeraParams>,
    host_dry: AudioBuffer,
    host_label: String,
}

struct RenderOutput {
    synth: SynthesizeResult,
    sculpted: SoundAnatomy,
    params: SculptParams,
    chimera: Option<ChimeraParams>,
    host_dry: AudioBuffer,
    host_label: String,
}

fn compose_and_sculpt(
    state: &WorkbenchState,
    json: &JsonValue,
) -> Result<PreparedSculpt, (u16, &'static str, String)> {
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
    if !is_valid_slot_id(host_id) || !is_valid_slot_id(donor_id) {
        return Err((
            400,
            "Bad Request",
            "Slot IDs must match [A-Za-z0-9_-]{1,64}".to_string(),
        ));
    }

    let mut sculpt_params = json
        .get("params")
        .map(parse_sculpt_params)
        .unwrap_or_default();
    clamp_sculpt_params(&mut sculpt_params);

    let (host_anatomy, host_dry, host_label, donor_anatomy) = {
        let guard = state.slots.lock().map_err(|_| {
            (
                500,
                "Internal Server Error",
                "Workbench state lock poisoned".to_string(),
            )
        })?;
        let host_slot = guard.get(host_id).ok_or_else(|| {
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
        (
            host_slot.anatomy.clone(),
            host_slot.dry_audio.clone(),
            host_slot.path.clone(),
            donor,
        )
    };

    let (base_anatomy, chimera_used) = if let Some(donor) = donor_anatomy {
        let chimera_params = json
            .get("chimera")
            .map(|v| parse_chimera_params(v, sculpt_params.extreme_physics))
            .unwrap_or_else(|| ChimeraParams {
                extreme_physics: sculpt_params.extreme_physics,
                ..ChimeraParams::default()
            });
        let composed = DefaultChimeraComposer::new()
            .compose(&host_anatomy, &donor, &chimera_params)
            .map_err(|e| {
                (
                    500,
                    "Internal Server Error",
                    format!("Chimera composition failed: {e}"),
                )
            })?;
        (composed, Some(chimera_params))
    } else {
        (host_anatomy, None)
    };

    let sculpted = UnifiedAnatomyOperator::new().apply(&base_anatomy, &sculpt_params);
    Ok(PreparedSculpt {
        sculpted,
        params: sculpt_params,
        chimera: chimera_used,
        host_dry,
        host_label,
    })
}

fn render_from_request(
    state: &WorkbenchState,
    json: &JsonValue,
    mask: LayerMask,
    cancel: Option<(&AtomicU64, u64)>,
) -> Result<RenderOutput, (u16, &'static str, String)> {
    let prepared = compose_and_sculpt(state, json)?;
    let synth = PhaseCoherentSynthesizer::new()
        .synthesize_with_stats(
            &prepared.sculpted,
            prepared.params.macros.time_stretch,
            prepared.params.output_gain_db,
            prepared.params.bypass_ceiling,
            mask,
            cancel,
        )
        .ok_or((499, "Request Cancelled", "Preview superseded".to_string()))?;

    Ok(RenderOutput {
        synth,
        sculpted: prepared.sculpted,
        params: prepared.params,
        chimera: prepared.chimera,
        host_dry: prepared.host_dry,
        host_label: prepared.host_label,
    })
}

fn bit_depth_tag(depth: ExportBitDepth) -> &'static str {
    match depth {
        ExportBitDepth::Pcm16 => "16",
        ExportBitDepth::Pcm24 => "24",
        ExportBitDepth::Float32 => "32f",
    }
}

fn clean_stem_from_label(label: &str) -> String {
    let trimmed = label.trim();
    if let Some(rest) = trimmed.strip_prefix("demo:") {
        return rest.to_string();
    }
    let file = Path::new(trimmed)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("sacredwaves");
    file.to_string()
}

fn sanitize_stem_token(raw: &str, fallback: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
            out.push(ch);
        } else if (ch == ' ' || ch == '.' || ch == ':') && !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed
    }
}

fn build_smart_export_filename(
    raw: &str,
    host_label: &str,
    preset_tag: &str,
    depth: ExportBitDepth,
) -> String {
    if raw.trim().is_empty() {
        let host_stem = sanitize_stem_token(&clean_stem_from_label(host_label), "audio");
        let preset_stem = sanitize_stem_token(preset_tag, "sculpt");
        let depth_tag = match depth {
            ExportBitDepth::Pcm16 => "16bit",
            ExportBitDepth::Pcm24 => "24bit",
            ExportBitDepth::Float32 => "32f",
        };
        return format!("{host_stem}_{preset_stem}_{depth_tag}.wav");
    }
    sanitize_export_filename(raw, preset_tag, depth)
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

fn build_patch_sidecar_json(
    mode: &str,
    preset: &str,
    depth: ExportBitDepth,
    params: &SculptParams,
    chimera: Option<&ChimeraParams>,
) -> String {
    let chimera_json = chimera
        .map(serialize_chimera_params)
        .unwrap_or_else(|| "null".to_string());
    format!(
        "{{\"schema_version\":1,\"mode\":{},\"preset\":{},\"bit_depth\":{},\"params\":{},\"chimera\":{}}}",
        json_str(mode),
        json_str(preset),
        json_str(bit_depth_tag(depth)),
        serialize_sculpt_params(params),
        chimera_json
    )
}

fn parse_sculpt_params(val: &JsonValue) -> SculptParams {
    let mut out = SculptParams::default();
    if let Some(ext) = val.get("extreme_physics").and_then(JsonValue::as_bool) {
        out.extreme_physics = ext;
    }
    set_finite(val, "output_gain_db", &mut out.output_gain_db);
    if let Some(bc) = val.get("bypass_ceiling").and_then(JsonValue::as_bool) {
        out.bypass_ceiling = bc;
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
        set_finite(n, "tonal_nonlinear", &mut d.tonal_nonlinear);
        set_finite(n, "transient_nonlinear", &mut d.transient_nonlinear);
        set_finite(n, "dust_nonlinear", &mut d.dust_nonlinear);
        set_finite(n, "duck_dust", &mut d.duck_dust);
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

fn serialize_num_array(vals: &[f64]) -> String {
    let mut out = String::from("[");
    for (idx, v) in vals.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&json_num(*v));
    }
    out.push(']');
    out
}

fn serialize_slot_response(slot: &CachedSlot, undo_depth: usize) -> String {
    let mut out = String::from("{");
    out.push_str(&format!("\"id\":{},", json_str(&slot.id)));
    out.push_str(&format!("\"path\":{},", json_str(&slot.path)));
    out.push_str(&format!(
        "\"duration_sec\":{},",
        json_num(slot.duration_sec)
    ));
    out.push_str(&format!(
        "\"original_duration_sec\":{},",
        json_num(slot.original_duration_sec)
    ));
    out.push_str(&format!("\"was_trimmed\":{},", slot.was_trimmed));
    out.push_str(&format!("\"sample_rate\":{},", slot.sample_rate));
    out.push_str(&format!("\"channels\":{},", slot.channels));
    out.push_str(&format!("\"rms_dbfs\":{},", json_num(slot.rms_dbfs)));
    out.push_str(&format!("\"peak_dbfs\":{},", json_num(slot.peak_dbfs)));
    match &slot.lineage {
        Some(l) => out.push_str(&format!("\"lineage\":{},", json_str(l))),
        None => out.push_str("\"lineage\":null,"),
    }
    out.push_str(&format!("\"can_undo\":{},", undo_depth > 0));
    out.push_str(&format!("\"undo_depth\":{},", undo_depth));
    out.push_str(&format!(
        "\"tonal_tracks\":{},",
        slot.anatomy.tonal.tracks.len()
    ));
    out.push_str(&format!(
        "\"transient_events\":{},",
        slot.anatomy.transients.events.len()
    ));
    out.push_str("\"band_center_hz\":");
    out.push_str(&serialize_num_array(&slot.anatomy.grid.band_center_hz));
    out.push_str(",\"band_center_erb\":");
    out.push_str(&serialize_num_array(&slot.anatomy.grid.band_center_erb));
    out.push_str(",\"profile\":");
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
        "\"transient_energy_ratio\":{},",
        json_num(p.transient_energy_ratio)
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
    out.push_str("\"band_energy_histogram\":");
    out.push_str(&serialize_num_array(&p.band_energy_histogram));
    out.push_str(",\"band_loudness_histogram\":");
    out.push_str(&serialize_num_array(&p.band_loudness_histogram));
    out.push('}');
    out
}

fn serialize_sculpt_params(p: &SculptParams) -> String {
    let m: &MacroControls = &p.macros;
    let n: &NonlinearParams = &p.nonlinear;
    let y: &PsychoParams = &p.psycho;
    format!(
        "{{\"extreme_physics\":{},\"output_gain_db\":{},\"bypass_ceiling\":{},\"macros\":{{\"pitch_shift_erb\":{},\"dispersion_stretch\":{},\"time_stretch\":{},\"tone_body_tilt\":{},\"micro_drift_scale\":{},\"hit_punch\":{},\"tonal_mix\":{},\"dust_mix\":{},\"sub_lock\":{},\"blend_clash\":{}}},\"nonlinear\":{{\"squeeze_amount\":{},\"squeeze_ratio\":{},\"warmth_drive\":{},\"warmth_asymmetry\":{},\"fracture_steps\":{},\"transient_duck_tonal\":{},\"tonal_excite_dust\":{},\"tonal_nonlinear\":{},\"transient_nonlinear\":{},\"dust_nonlinear\":{},\"duck_dust\":{}}},\"psycho\":{{\"dissonance_gravity\":{},\"roughness_boost\":{},\"sub_clean_cutoff_hz\":{},\"sub_clean_strength\":{},\"missing_fundamental\":{}}}}}",
        p.extreme_physics,
        json_num(p.output_gain_db),
        p.bypass_ceiling,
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
        json_num(n.tonal_nonlinear),
        json_num(n.transient_nonlinear),
        json_num(n.dust_nonlinear),
        json_num(n.duck_dust),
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
        true,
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
        true,
    )
}

fn send_response(
    stream: &mut TcpStream,
    code: u16,
    reason: &str,
    content_type: &str,
    body: &[u8],
    extra_headers: &[(&str, &str)],
    send_body: bool,
) -> Result<(), SculptError> {
    let mut head = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, HEAD, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nAccess-Control-Expose-Headers: {EXPOSE_HEADERS}\r\nConnection: close\r\n",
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
    if send_body && !body.is_empty() {
        stream
            .write_all(body)
            .map_err(|e| SculptError::Io(format!("Failed writing HTTP response body: {e}")))?;
    }
    stream
        .flush()
        .map_err(|e| SculptError::Io(format!("Failed flushing HTTP response: {e}")))?;
    Ok(())
}

pub fn percent_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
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

    #[cfg(test)]
    fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            JsonValue::Array(items) => Some(items.as_slice()),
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
        self.pos += 1;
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
        self.pos += 1;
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
        assert!(trim_audio_buffer(&mut buf, 1.5));
        assert_eq!(buf.channels[0].len(), 1500);
        assert_eq!(buf.channels[1].len(), 1500);
        assert!(!trim_audio_buffer(&mut buf, 0.0));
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

    fn start_test_server(tmp_dir: &Path) -> (std::net::SocketAddr, Arc<WorkbenchState>) {
        let state = Arc::new(WorkbenchState::new(tmp_dir.to_path_buf()));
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
        (addr, state)
    }

    fn post_json(addr: std::net::SocketAddr, path: &str, json_body: &[u8]) -> (String, Vec<u8>) {
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            json_body.len(),
            std::str::from_utf8(json_body).unwrap()
        );
        http_exchange(addr, req.as_bytes())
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
        let (addr, _state) = start_test_server(&tmp_dir);

        // 1. Static UI assets, HEAD /, and /favicon.ico
        let (head_h, body_h) = http_exchange(addr, b"HEAD / HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(head_h.starts_with("HTTP/1.1 200 OK"));
        assert!(head_h.contains("Content-Length:"));
        assert!(body_h.is_empty(), "HEAD / must return empty body");

        let (head_fav, body_fav) = http_exchange(
            addr,
            b"GET /favicon.ico HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(head_fav.starts_with("HTTP/1.1 200 OK"));
        assert!(head_fav.contains("image/svg+xml"));
        assert!(String::from_utf8_lossy(&body_fav).contains("<svg"));

        let (head, body) = http_exchange(addr, b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(head.starts_with("HTTP/1.1 200 OK"));
        assert!(String::from_utf8_lossy(&body).contains("SACREDWAVES"));

        let (head_css, _) =
            http_exchange(addr, b"GET /style.css HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(head_css.starts_with("HTTP/1.1 200 OK"));
        let (head_js, _) = http_exchange(addr, b"GET /app.js HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(head_js.starts_with("HTTP/1.1 200 OK"));

        // 2. Presets (12 presets + 5 chimera recipes + ranges) & Built-in Demo Fixtures
        let (head_p, body_p) = http_exchange(
            addr,
            b"GET /api/presets HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(head_p.starts_with("HTTP/1.1 200 OK"));
        let presets_json = parse_json(std::str::from_utf8(&body_p).unwrap()).unwrap();
        assert_eq!(
            presets_json
                .get("presets")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            12
        );
        assert_eq!(
            presets_json
                .get("chimera_recipes")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            5
        );
        assert!(presets_json.get("ranges").is_some());

        let (head_f, body_f) = http_exchange(
            addr,
            b"GET /api/fixtures HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(head_f.starts_with("HTTP/1.1 200 OK"));
        let fix_json = parse_json(std::str::from_utf8(&body_f).unwrap()).unwrap();
        let fix_arr = fix_json
            .get("fixtures")
            .and_then(JsonValue::as_array)
            .unwrap();
        assert!(fix_arr.len() >= 4);
        assert_eq!(
            fix_arr[0].get("exists").and_then(JsonValue::as_bool),
            Some(true)
        );
        assert_eq!(
            fix_arr[0].get("builtin").and_then(JsonValue::as_bool),
            Some(true)
        );

        // 3. Analyze built-in demo:corner1 into custom slot + host, and verify /api/slots & /api/original
        let (head_a, body_a) = post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner1","slot":"host","max_seconds":0.5}"#,
        );
        assert!(head_a.starts_with("HTTP/1.1 200 OK"));
        let slot_a = parse_json(std::str::from_utf8(&body_a).unwrap()).unwrap();
        assert_eq!(
            slot_a.get("was_trimmed").and_then(JsonValue::as_bool),
            Some(true)
        );
        assert!(
            slot_a
                .get("band_center_hz")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len()
                == 48
        );
        assert!(slot_a
            .get("profile")
            .and_then(|p| p.get("transient_energy_ratio"))
            .and_then(JsonValue::as_f64)
            .is_some());

        let (head_orig, body_orig) = http_exchange(
            addr,
            b"GET /api/original?slot=host HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(head_orig.starts_with("HTTP/1.1 200 OK"));
        assert!(head_orig.contains("audio/wav"));
        assert!(body_orig.starts_with(b"RIFF"));

        let (head_custom, _) = post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner4","slot":"aux_bus_1","max_seconds":0.4}"#,
        );
        assert!(head_custom.starts_with("HTTP/1.1 200 OK"));

        let (head_slots, body_slots) =
            http_exchange(addr, b"GET /api/slots HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(head_slots.starts_with("HTTP/1.1 200 OK"));
        let slots_json = parse_json(std::str::from_utf8(&body_slots).unwrap()).unwrap();
        assert_eq!(
            slots_json
                .get("slots")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            2
        );

        // 4. Swap single-loaded host -> donor and back, then load donor too
        let (head_sw1, body_sw1) = post_json(addr, "/api/swap", br#"{}"#);
        assert!(head_sw1.starts_with("HTTP/1.1 200 OK"));
        let sw1 = parse_json(std::str::from_utf8(&body_sw1).unwrap()).unwrap();
        assert!(matches!(sw1.get("host"), Some(JsonValue::Null)));
        assert_eq!(
            sw1.get("donor")
                .and_then(|d| d.get("id"))
                .and_then(JsonValue::as_str),
            Some("donor")
        );

        let (head_sw2, _) = post_json(addr, "/api/swap", br#"{}"#);
        assert!(head_sw2.starts_with("HTTP/1.1 200 OK"));

        let (head_d, _) = post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner2","slot":"donor","max_seconds":0.5}"#,
        );
        assert!(head_d.starts_with("HTTP/1.1 200 OK"));

        // 5. Preview headers + solo/mute (dust solo -> tonal & transient energy ratios == 0)
        let (head_prev, body_prev) = post_json(
            addr,
            "/api/preview",
            br#"{"mode":"single","host_id":"host","solo_dust":true,"params":{"macros":{"pitch_shift_erb":1.5}}}"#,
        );
        assert!(head_prev.starts_with("HTTP/1.1 200 OK"));
        assert!(head_prev.contains("X-Render-Ms:"));
        assert!(head_prev.contains("X-Output-Duration-Sec:"));
        assert!(head_prev.contains("X-Output-Peak-Dbfs:"));
        assert!(head_prev.contains("X-Output-Rms-Dbfs:"));
        assert!(head_prev.contains("X-Ceiling-Samples:"));
        assert!(head_prev.contains("X-Sculpted-Histogram:"));
        assert!(head_prev.contains("X-Sculpted-Ratios:"));
        assert!(head_prev.contains("X-Waveform-Envelope:"));
        assert!(body_prev.starts_with(b"RIFF"));
        let ratios_line = head_prev
            .lines()
            .find(|l| l.to_ascii_lowercase().starts_with("x-sculpted-ratios:"))
            .unwrap();
        let ratio_vals: Vec<f64> = ratios_line
            .split_once(':')
            .unwrap()
            .1
            .trim()
            .split(',')
            .map(|s| s.parse::<f64>().unwrap())
            .collect();
        assert_eq!(ratio_vals.len(), 4);
        assert_eq!(ratio_vals[0], 0.0);
        assert_eq!(ratio_vals[1], 0.0);

        // 6. Bounce & Undo Bounce
        let (head_b, body_b) = post_json(
            addr,
            "/api/bounce",
            br#"{"target_slot":"host","mode":"single","host_id":"host","label":"Glass Bounce","params":{"macros":{"dispersion_stretch":1.8}}}"#,
        );
        assert!(head_b.starts_with("HTTP/1.1 200 OK"));
        let b_json = parse_json(std::str::from_utf8(&body_b).unwrap()).unwrap();
        assert_eq!(
            b_json.get("can_undo").and_then(JsonValue::as_bool),
            Some(true)
        );
        assert_eq!(
            b_json.get("lineage").and_then(JsonValue::as_str),
            Some("Glass Bounce")
        );

        let (head_ub, body_ub) = post_json(addr, "/api/undo-bounce", br#"{"slot":"host"}"#);
        assert!(head_ub.starts_with("HTTP/1.1 200 OK"));
        let ub_json = parse_json(std::str::from_utf8(&body_ub).unwrap()).unwrap();
        assert_eq!(
            ub_json.get("can_undo").and_then(JsonValue::as_bool),
            Some(false)
        );

        // 7. Export WAV + sidecar + GET /api/exports/<file> + traversal guard + Export 3 stems
        let (head_exp, body_exp) = post_json(
            addr,
            "/api/export",
            br#"{"mode":"single","host_id":"host","bit_depth":24,"preset":"02_inharmonic_glass_bell"}"#,
        );
        assert!(head_exp.starts_with("HTTP/1.1 200 OK"));
        let exp_json = parse_json(std::str::from_utf8(&body_exp).unwrap()).unwrap();
        let dl_url = exp_json
            .get("download_url")
            .and_then(JsonValue::as_str)
            .unwrap();
        let sidecar_path = exp_json
            .get("sidecar_json_path")
            .and_then(JsonValue::as_str)
            .unwrap();
        assert!(Path::new(sidecar_path).is_file());

        let get_exp_req = format!("GET {dl_url} HTTP/1.1\r\nHost: localhost\r\n\r\n");
        let (head_dl, body_dl) = http_exchange(addr, get_exp_req.as_bytes());
        assert!(head_dl.starts_with("HTTP/1.1 200 OK"));
        assert!(head_dl.contains("Content-Disposition: attachment"));
        assert!(body_dl.starts_with(b"RIFF"));

        let (head_trav, _) = http_exchange(
            addr,
            b"GET /api/exports/..%2Fsecret.wav HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(head_trav.starts_with("HTTP/1.1 400"));

        let (head_stems, body_stems) = post_json(
            addr,
            "/api/export-stems",
            br#"{"mode":"single","host_id":"host","bit_depth":16,"base_name":"test_stems"}"#,
        );
        assert!(head_stems.starts_with("HTTP/1.1 200 OK"));
        let stems_json = parse_json(std::str::from_utf8(&body_stems).unwrap()).unwrap();
        let stems_arr = stems_json
            .get("stems")
            .and_then(JsonValue::as_array)
            .unwrap();
        assert_eq!(stems_arr.len(), 3);
        for stem in stems_arr {
            let p = stem
                .get("exported_path")
                .and_then(JsonValue::as_str)
                .unwrap();
            assert!(Path::new(p).is_file());
        }

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn preview_cancellation_returns_499_when_superseded() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_cancel_test_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let (addr, state) = start_test_server(&tmp_dir);

        let (head_a, _) = post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner2","slot":"host","max_seconds":0.5}"#,
        );
        assert!(head_a.starts_with("HTTP/1.1 200 OK"));

        // Verify direct render_from_request cancellation when preview_gen advances past my_gen.
        let my_gen = state.preview_gen.fetch_add(1, Ordering::SeqCst) + 1;
        state.preview_gen.fetch_add(1, Ordering::SeqCst);
        let req_json = parse_json(r#"{"mode":"single","host_id":"host"}"#).unwrap();
        let res = render_from_request(
            &state,
            &req_json,
            LayerMask::default(),
            Some((&state.preview_gen, my_gen)),
        );
        assert!(matches!(res, Err((499, _, _))));

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}

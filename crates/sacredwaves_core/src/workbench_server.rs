//! Zero-dependency local HTTP workbench server exposing fixture audition, sculpting, chimera grafting, and WAV export.

use std::collections::HashMap;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::audio_io;
use crate::chimera::DefaultChimeraComposer;
use crate::demo_fixtures::{demo_corners, is_demo_uri, load_demo_corner, resolve_demo_slug};
use crate::dust_bed::DefaultMorphologyDecomposer;
use crate::macro_lenses::{
    compute_ir_layer_histograms, compute_pcm_macro_telemetry, compute_sub_lr_correlation,
    DefaultMacroExtractor,
};
use crate::nonlinear_chamber::collect_sculpt_warnings;
use crate::presets::{
    builtin_chimera_recipes, builtin_presets, clamp_sculpt_params,
    collect_json_range_clamp_warnings, find_chimera_recipe, find_param_range, find_preset,
    format_canonical_sculpt_params_json, format_chimera_params_json, json_escape, json_unescape,
    merge_sculpt_patch_json_with_warnings, parameter_ranges, parse_chimera_params_json,
    parse_patch_layer_mask, parse_sculpt_patch_json, validate_and_merge_chimera_json,
    validate_and_merge_sculpt_params_json_with_warnings, validate_http_patch_root_keys,
    UnifiedAnatomyOperator, SCULPT_TOP_KEYS,
};
use crate::resynth::{PhaseCoherentSynthesizer, SubCleanLock, SynthesisOptions};
use crate::types::{
    AlignmentMode, AnatomyOperator, AudioBuffer, ChimeraComposer, ChimeraParams, ExportBitDepth,
    ExtractedMacroProfile, LayerMask, MacroControls, MacroExtractor, MorphologyDecomposer,
    NonlinearParams, SculptError, SculptParams, SoundAnatomy, SynthesizeResult,
};

const INDEX_HTML: &str = include_str!("../web/index.html");
const STYLE_CSS: &str = include_str!("../web/style.css");
const APP_JS: &str = include_str!("../web/app.js");

const FAVICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="7" fill="#0b0e14"/><path d="M4 16c3-7 6-7 9 0s6 7 9 0 4-5 6-1" fill="none" stroke="#38bdf8" stroke-width="2.6" stroke-linecap="round"/><path d="M4 21c3-4 6-4 9 0s6 4 9 0 4-3 6-1" fill="none" stroke="#f59e0b" stroke-width="2" stroke-linecap="round"/></svg>"##;

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 50 * 1024 * 1024;
const MAX_UNDO_DEPTH: usize = 3;
const MAX_LINEAGE_CHARS: usize = 72;
const DBFS_FLOOR: f64 = -300.0;
const CSP_HEADER: &str = "default-src 'self'; img-src 'self' data:; media-src 'self' blob:; style-src 'self' 'unsafe-inline';";
const EXPOSE_HEADERS: &str = "X-Render-Ms, X-Output-Duration-Sec, X-Output-Peak-Dbfs, X-Output-Rms-Dbfs, X-Pre-Ceiling-Peak-Dbfs, X-Output-Crest-Db, X-Output-Channel-Peaks, X-Output-Channel-Rms, X-Clipped-Samples, X-Ceiling-Samples, X-Limited-Samples, X-Over-0dbfs-Samples, X-Input-Sub-Lr-Corr, X-Output-Sub-Lr-Corr, X-Post-Render-Null-Db, X-Sculpted-Histogram, X-Layer-Histograms, X-Sculpted-Ratios, X-Sculpted-Profile, X-Waveform-Envelope, X-Active-Patch-Version, X-Sculpt-Warnings, X-Stems-Telemetry-Json";

const COMMON_HTTP_RENDER_KEYS: &[&str] = &[
    "host_id",
    "donor_id",
    "slot",
    "solo_tonal",
    "solo_transients",
    "solo_dust",
    "mute_tonal",
    "mute_transients",
    "mute_dust",
];

const HTTP_SLOT_ID_KEYS: &[&str] = &["host_id", "donor_id", "slot", "target_slot"];
const HTTP_SOLO_MUTE_KEYS: &[&str] = &[
    "solo_tonal",
    "solo_transients",
    "solo_dust",
    "mute_tonal",
    "mute_transients",
    "mute_dust",
];

#[derive(Clone)]
struct LayerHistograms {
    tonal: Vec<f64>,
    transients: Vec<f64>,
    dust: Vec<f64>,
}

#[derive(Clone)]
struct ChannelSlotMetrics {
    channel: usize,
    rms: f64,
    peak: f64,
    rms_dbfs: f64,
    peak_dbfs: f64,
    crest_factor_db: f64,
}

#[derive(Clone)]
struct CachedSlot {
    id: String,
    path: String,
    cli_path: Option<String>,
    dry_audio: AudioBuffer,
    was_trimmed: bool,
    original_duration_sec: f64,
    duration_sec: f64,
    sample_rate: u32,
    channels: usize,
    rms_dbfs: f64,
    peak_dbfs: f64,
    identity_null_db: f64,
    tonal_plus_transient_capture_db: f64,
    partial_point_count: usize,
    dust_rms: f64,
    lineage: Option<String>,
    bounced_from: Option<String>,
    bounce_count: usize,
    anatomy: SoundAnatomy,
    profile: ExtractedMacroProfile,
    ir_profile: ExtractedMacroProfile,
    ir_band_energy_histogram: Vec<f64>,
    ir_layer_histograms: LayerHistograms,
    band_lr_correlation: Vec<f64>,
    band_lr_energy_weights: Vec<f64>,
    layer_histograms: LayerHistograms,
    layer_energies: [f64; 3],
    layer_percentages: [f64; 3],
    parseval_layer_energies: [f64; 3],
    parseval_layer_percentages: [f64; 3],
    per_channel: Vec<ChannelSlotMetrics>,
}

struct SlotCacheMeta<'a> {
    path_label: &'a str,
    cli_path: Option<String>,
    fft_size: usize,
    was_trimmed: bool,
    original_duration_sec: f64,
    lineage: Option<String>,
    bounced_from: Option<String>,
    bounce_count: usize,
    clear_undo: bool,
}

struct WorkbenchState {
    slots: Mutex<HashMap<String, CachedSlot>>,
    undo_stacks: Mutex<HashMap<String, Vec<Option<CachedSlot>>>>,
    preview_gens: Mutex<HashMap<String, Arc<AtomicU64>>>,
    active_patch: Mutex<Option<String>>,
    active_layer_mask: Mutex<LayerMask>,
    active_patch_version: AtomicU64,
    exports_dir: PathBuf,
}

impl WorkbenchState {
    fn new(exports_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&exports_dir);
        let exports_dir = fs::canonicalize(&exports_dir).unwrap_or_else(|_| {
            if exports_dir.is_relative() {
                std::env::current_dir()
                    .map(|cwd| cwd.join(&exports_dir))
                    .unwrap_or(exports_dir)
            } else {
                exports_dir
            }
        });
        Self {
            slots: Mutex::new(HashMap::new()),
            undo_stacks: Mutex::new(HashMap::new()),
            preview_gens: Mutex::new(HashMap::new()),
            active_patch: Mutex::new(None),
            active_layer_mask: Mutex::new(LayerMask::default()),
            active_patch_version: AtomicU64::new(0),
            exports_dir,
        }
    }

    fn next_preview_gen(&self, host_id: &str) -> Result<(Arc<AtomicU64>, u64), SculptError> {
        let counter = {
            let mut guard = self
                .preview_gens
                .lock()
                .map_err(|_| SculptError::Io("Preview gen lock poisoned".to_string()))?;
            Arc::clone(
                guard
                    .entry(host_id.to_string())
                    .or_insert_with(|| Arc::new(AtomicU64::new(0))),
            )
        };
        let gen = counter.fetch_add(1, Ordering::SeqCst) + 1;
        Ok((counter, gen))
    }
}

/// Starts the local HTTP workbench server on `127.0.0.1:<port>` with exports written to `exports_dir`.
pub fn serve_workbench(port: u16, exports_dir: &Path) -> Result<(), SculptError> {
    serve_workbench_with_hook(port, exports_dir, false, |_| {})
}

/// Starts the local HTTP workbench server, binds first, invokes `on_ready(actual_port)` once listening, and optionally suppresses startup logs when `quiet` is `true`.
pub fn serve_workbench_with_hook<F>(
    port: u16,
    exports_dir: &Path,
    quiet: bool,
    on_ready: F,
) -> Result<(), SculptError>
where
    F: FnOnce(u16),
{
    fs::create_dir_all(exports_dir).map_err(|e| {
        SculptError::Io(format!(
            "Failed to create exports dir {}: {e}",
            exports_dir.display()
        ))
    })?;

    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|e| {
        if e.kind() == ErrorKind::AddrInUse {
            SculptError::Io(format!(
                "Port {port} is already in use on 127.0.0.1 (try `--port 7880 --open` or `--port 0` for an automatic free port): {e}"
            ))
        } else {
            SculptError::Io(format!("Failed to bind 127.0.0.1:{port}: {e}"))
        }
    })?;

    let actual_port = listener
        .local_addr()
        .map_err(|e| SculptError::Io(format!("Failed to inspect bound socket address: {e}")))?
        .port();

    let state = Arc::new(WorkbenchState::new(exports_dir.to_path_buf()));

    if !quiet {
        println!(
            "SacredWaves Workbench listening on http://127.0.0.1:{actual_port} (exports: {}) — press Ctrl+C to stop",
            exports_dir.display()
        );
    }

    on_ready(actual_port);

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

    if req.method == "GET" || req.method == "HEAD" {
        if let Some(relpath) = req.path.strip_prefix("/api/exports/") {
            return handle_get_export_file(stream, state, relpath, req.method == "GET");
        }
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("HEAD", "/") | ("HEAD", "/index.html") => send_response(
            stream,
            200,
            "OK",
            "text/html; charset=utf-8",
            INDEX_HTML.as_bytes(),
            &[("Content-Security-Policy", CSP_HEADER)],
            false,
        ),
        ("HEAD", "/style.css") => send_response(
            stream,
            200,
            "OK",
            "text/css; charset=utf-8",
            STYLE_CSS.as_bytes(),
            &[("Content-Security-Policy", CSP_HEADER)],
            false,
        ),
        ("HEAD", "/app.js") => send_response(
            stream,
            200,
            "OK",
            "application/javascript; charset=utf-8",
            APP_JS.as_bytes(),
            &[("Content-Security-Policy", CSP_HEADER)],
            false,
        ),
        ("HEAD", "/favicon.ico") => send_response(
            stream,
            200,
            "OK",
            "image/svg+xml",
            FAVICON_SVG.as_bytes(),
            &[
                ("Content-Security-Policy", CSP_HEADER),
                ("Cache-Control", "public, max-age=86400"),
            ],
            false,
        ),
        ("HEAD", "/api/original") => handle_get_original(stream, state, &req.query, false),
        ("GET", "/") | ("GET", "/index.html") => send_response(
            stream,
            200,
            "OK",
            "text/html; charset=utf-8",
            INDEX_HTML.as_bytes(),
            &[("Content-Security-Policy", CSP_HEADER)],
            true,
        ),
        ("GET", "/style.css") => send_response(
            stream,
            200,
            "OK",
            "text/css; charset=utf-8",
            STYLE_CSS.as_bytes(),
            &[("Content-Security-Policy", CSP_HEADER)],
            true,
        ),
        ("GET", "/app.js") => send_response(
            stream,
            200,
            "OK",
            "application/javascript; charset=utf-8",
            APP_JS.as_bytes(),
            &[("Content-Security-Policy", CSP_HEADER)],
            true,
        ),
        ("GET", "/favicon.ico") => send_response(
            stream,
            200,
            "OK",
            "image/svg+xml",
            FAVICON_SVG.as_bytes(),
            &[
                ("Content-Security-Policy", CSP_HEADER),
                ("Cache-Control", "public, max-age=86400"),
            ],
            true,
        ),
        ("GET", "/api/health") => handle_get_health(stream, state),
        ("GET", "/api/presets") => handle_get_presets(stream),
        ("GET", "/api/fixtures") => handle_get_fixtures(stream, state),
        ("GET", "/api/slots") => handle_get_slots(stream, state),
        ("DELETE", "/api/slots") => handle_delete_slots(stream, state, &req.query),
        ("GET", "/api/patch") => handle_get_patch(stream, state),
        ("POST", "/api/patch") => handle_post_patch(stream, state, &req.body),
        ("GET", "/api/original") => handle_get_original(stream, state, &req.query, true),
        ("POST", "/api/analyze") => handle_post_analyze(stream, state, &req.body),
        ("POST", "/api/upload") => handle_post_upload(stream, state, &req.query, &req.body),
        ("POST", "/api/swap") => handle_post_swap(stream, state, &req.body),
        ("POST", "/api/bounce") => handle_post_bounce(stream, state, &req.body),
        ("POST", "/api/undo-bounce") => handle_post_undo_bounce(stream, state, &req.body),
        ("POST", "/api/preview") => handle_post_preview(stream, state, &req.query, &req.body),
        ("POST", "/api/export") => handle_post_export(stream, state, &req.body),
        ("POST", "/api/export-stems") | ("POST", "/api/export_stems") => {
            handle_post_export_stems(stream, state, &req.body)
        }
        ("GET", "/api/export-stems-zip") | ("GET", "/api/export_stems_zip") => {
            handle_get_export_stems_zip(stream, state, &req.query)
        }
        ("POST", "/api/export-stems-zip") | ("POST", "/api/export_stems_zip") => {
            handle_post_export_stems_zip(stream, state, &req.body)
        }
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

fn handle_get_health(stream: &mut TcpStream, state: &WorkbenchState) -> Result<(), SculptError> {
    let slots_loaded = state
        .slots
        .lock()
        .map_err(|_| SculptError::Io("State lock poisoned".to_string()))?
        .len();
    let patch_ver = state
        .active_patch_version
        .load(Ordering::SeqCst)
        .to_string();
    let payload = format!(
        "{{\"status\":\"ok\",\"version\":{},\"slots_loaded\":{slots_loaded}}}",
        json_str(env!("CARGO_PKG_VERSION"))
    );
    send_json_ok_with_headers(
        stream,
        &payload,
        &[("X-Active-Patch-Version", patch_ver.as_str())],
    )
}

fn preset_aliases_for_slug(slug: &str) -> Vec<&'static str> {
    match slug {
        "01_unedited_rebuild" => vec!["unedited"],
        "02_inharmonic_glass_bell" => vec!["glass_bell"],
        "03_per_layer_squeeze_warmth" => vec!["squeeze_warmth"],
        "04_digital_fracture" => vec!["fracture"],
        "05_body_only" => vec!["body_only"],
        "06_dust_only" => vec!["dust_only"],
        "06b_hits_only" => vec!["hits_only", "transients_only"],
        "07_psycho_dissonance_sublock" => vec!["chord_sublock", "sublock"],
        "08_extreme_glass_fracture" => vec!["extreme_glass"],
        "09_dusty_lofi_cassette" => vec!["lofi", "lofi_cassette", "cassette"],
        "10_clean_sub_phone_bass" => vec!["clean_sub"],
        "11_shimmer_chord_polish" => vec!["shimmer_polish"],
        "12_sp404_vinyl_glue" => vec!["sp404", "vinyl_glue"],
        "13_vhs_wobble_pad" => vec!["vhs_wobble", "vhs"],
        "14_glacial_ambient_drone" => vec!["glacial_drone", "ambient_drone"],
        "15_mpc12_crunch" => vec!["mpc12", "mpc12_crunch"],
        "16_industrial_techno_punch" => vec!["industrial", "industrial_punch", "techno_punch"],
        _ => Vec::new(),
    }
}

fn serialize_str_array(items: &[&str]) -> String {
    let mut out = String::from("[");
    for (idx, s) in items.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&json_str(s));
    }
    out.push(']');
    out
}

fn handle_get_presets(stream: &mut TcpStream) -> Result<(), SculptError> {
    let presets = builtin_presets();
    let recipes = builtin_chimera_recipes();
    let defaults = SculptParams::default();

    let mut out = String::from("{\"schema_version\":1,\"presets\":[");
    for (idx, p) in presets.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let aliases = preset_aliases_for_slug(p.slug);
        out.push('{');
        out.push_str(&format!("\"slug\":{},", json_str(p.slug)));
        out.push_str(&format!("\"name\":{},", json_str(p.name)));
        out.push_str(&format!("\"aliases\":{},", serialize_str_array(&aliases)));
        out.push_str(&format!(
            "\"extreme_physics\":{},",
            p.params.extreme_physics
        ));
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
        out.push_str(&format!(
            "\"recommended_host_demo\":{},",
            json_str(r.recommended_host_demo)
        ));
        out.push_str(&format!(
            "\"recommended_donor_demo\":{},",
            json_str(r.recommended_donor_demo)
        ));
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
                "wav"
                    | "m4a"
                    | "mp4"
                    | "flac"
                    | "aif"
                    | "aiff"
                    | "mp3"
                    | "caf"
                    | "ogg"
                    | "opus"
                    | "aac"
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
        let encoded_rel = rel_norm
            .split('/')
            .map(percent_encode_component)
            .collect::<Vec<_>>()
            .join("/");
        let dl_url = format!("/api/exports/{encoded_rel}");
        out.push_str(&format!("\"download_url\":{},", json_str(&dl_url)));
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

fn handle_delete_slots(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    query: &HashMap<String, String>,
) -> Result<(), SculptError> {
    let mut guard = state
        .slots
        .lock()
        .map_err(|_| SculptError::Io("State lock poisoned".to_string()))?;
    let mut undo_guard = state
        .undo_stacks
        .lock()
        .map_err(|_| SculptError::Io("Undo lock poisoned".to_string()))?;
    let mut gen_guard = state
        .preview_gens
        .lock()
        .map_err(|_| SculptError::Io("Preview gen lock poisoned".to_string()))?;

    let deleted = if let Some(slot) = query.get("slot") {
        if !is_valid_slot_id(slot) {
            return send_json_error(
                stream,
                400,
                "Bad Request",
                "Query param 'slot' must match [A-Za-z0-9_-]{1,64}",
            );
        }
        let existed = guard.remove(slot).is_some();
        undo_guard.remove(slot);
        gen_guard.remove(slot);
        usize::from(existed)
    } else {
        let count = guard.len();
        guard.clear();
        undo_guard.clear();
        gen_guard.clear();
        count
    };

    let remaining = guard.len();
    let payload = format!("{{\"deleted\":{deleted},\"remaining\":{remaining}}}");
    send_json_ok(stream, &payload)
}

fn format_active_patch_json(
    params: &SculptParams,
    chimera: Option<&ChimeraParams>,
    layer_mask: LayerMask,
) -> String {
    let base = format_canonical_sculpt_params_json(params);
    let trimmed = base.strip_suffix('}').unwrap_or(&base);
    let mask_json = format!(
        "{{\"tonal\":{},\"transients\":{},\"dust\":{}}}",
        layer_mask.tonal, layer_mask.transients, layer_mask.dust
    );
    if let Some(c) = chimera {
        format!(
            "{trimmed},\"layer_mask\":{mask_json},\"chimera\":{}}}",
            format_chimera_params_json(c)
        )
    } else {
        format!("{trimmed},\"layer_mask\":{mask_json}}}")
    }
}

fn handle_get_patch(stream: &mut TcpStream, state: &WorkbenchState) -> Result<(), SculptError> {
    let guard = state
        .active_patch
        .lock()
        .map_err(|_| SculptError::Io("Patch lock poisoned".to_string()))?;
    let mask = *state
        .active_layer_mask
        .lock()
        .map_err(|_| SculptError::Io("Layer mask lock poisoned".to_string()))?;
    let patch_ver = state
        .active_patch_version
        .load(Ordering::SeqCst)
        .to_string();
    let payload = match guard.as_ref() {
        Some(json) => json.clone(),
        None => format_active_patch_json(&SculptParams::default(), None, mask),
    };
    send_json_ok_with_headers(
        stream,
        &payload,
        &[("X-Active-Patch-Version", patch_ver.as_str())],
    )
}

fn handle_post_patch(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    body: &[u8],
) -> Result<(), SculptError> {
    let body_str = match std::str::from_utf8(body) {
        Ok(s) => s.trim(),
        Err(_) => return send_json_error(stream, 400, "Bad Request", "Body is not valid UTF-8"),
    };
    if body_str.is_empty() {
        return send_json_error(stream, 400, "Bad Request", "Patch JSON body is empty");
    }

    let parsed_val = match parse_json(body_str) {
        Ok(v) if matches!(v, JsonValue::Object(_)) => v,
        Ok(_) => {
            return send_json_error(
                stream,
                400,
                "Bad Request",
                "JSON patch root must be an object",
            )
        }
        Err(e) => {
            return send_json_error(stream, 400, "Bad Request", &format!("Invalid JSON: {e}"))
        }
    };

    if let Err(msg) = validate_bit_depth_value(parsed_val.get("bit_depth"), ExportBitDepth::Pcm24) {
        return send_json_error(stream, 400, "Bad Request", &msg);
    }
    let mode_opt = match validate_mode_value(parsed_val.get("mode")) {
        Ok(m) => m,
        Err(msg) => return send_json_error(stream, 400, "Bad Request", &msg),
    };

    let mut has_solo_mute_bool = false;
    let mut has_solo_mute_key = false;
    for k in HTTP_SOLO_MUTE_KEYS {
        if let Some(v) = parsed_val.get(k) {
            has_solo_mute_key = true;
            match v {
                JsonValue::Null => {}
                JsonValue::Bool(_) => has_solo_mute_bool = true,
                _ => {
                    return send_json_error(
                        stream,
                        400,
                        "Bad Request",
                        &format!("JSON field '{k}' must be a boolean or null"),
                    );
                }
            }
        }
    }

    let explicit_layer_mask = match parse_patch_layer_mask(body_str) {
        Ok(m) => m,
        Err(e) => return send_json_error(stream, 400, "Bad Request", &format!("{e}")),
    };

    let merge_body_str = if has_solo_mute_key {
        if let JsonValue::Object(entries) = &parsed_val {
            let filtered: Vec<(String, JsonValue)> = entries
                .iter()
                .filter(|(k, _)| !HTTP_SOLO_MUTE_KEYS.contains(&k.as_str()))
                .cloned()
                .collect();
            serialize_json_value(&JsonValue::Object(filtered))
        } else {
            body_str.to_string()
        }
    } else {
        body_str.to_string()
    };

    let explicit_single = mode_opt == Some("single");
    let req_recipe = parsed_val
        .get("recipe")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let req_preset = parsed_val
        .get("preset")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut guard = state
        .active_patch
        .lock()
        .map_err(|_| SculptError::Io("Patch lock poisoned".to_string()))?;
    let mut mask_guard = state
        .active_layer_mask
        .lock()
        .map_err(|_| SculptError::Io("Layer mask lock poisoned".to_string()))?;

    let (mut base_params, mut base_chimera) = match guard.as_ref() {
        Some(prev) => parse_sculpt_patch_json(prev).unwrap_or_default(),
        None => (SculptParams::default(), None),
    };

    if let Some(r_name) = req_recipe {
        let is_placeholder =
            r_name.eq_ignore_ascii_case("single") || r_name.eq_ignore_ascii_case("chimera");
        if !is_placeholder && !explicit_single {
            if let Some(rec) = find_chimera_recipe(r_name) {
                base_params = rec.params;
                base_chimera = Some(rec.chimera);
            } else {
                return send_json_error(
                    stream,
                    400,
                    "Bad Request",
                    &format!("Unknown chimera recipe '{r_name}'"),
                );
            }
        }
    } else if let Some(p_name) = req_preset {
        let is_placeholder =
            p_name.eq_ignore_ascii_case("single") || p_name.eq_ignore_ascii_case("chimera");
        if !is_placeholder {
            if let Some(spec) = find_preset(p_name) {
                base_params = spec.params;
                base_chimera = None;
            } else if !explicit_single {
                if let Some(rec) = find_chimera_recipe(p_name) {
                    base_params = rec.params;
                    base_chimera = Some(rec.chimera);
                } else {
                    return send_json_error(
                        stream,
                        400,
                        "Bad Request",
                        &format!("Unknown preset '{p_name}'"),
                    );
                }
            } else if find_chimera_recipe(p_name).is_none() {
                return send_json_error(
                    stream,
                    400,
                    "Bad Request",
                    &format!("Unknown preset '{p_name}'"),
                );
            }
        }
    }

    if explicit_single {
        base_chimera = None;
    }

    let (mut next_params, mut next_chimera, mut patch_warnings) =
        match merge_sculpt_patch_json_with_warnings(
            &base_params,
            base_chimera.as_ref(),
            &merge_body_str,
        ) {
            Ok((p, c, w)) => (p, c, w),
            Err(merge_err) => match parse_chimera_params_json(&merge_body_str) {
                Ok(c) => (base_params, Some(c), Vec::new()),
                Err(_) => {
                    return send_json_error(
                        stream,
                        400,
                        "Bad Request",
                        &format!("Invalid patch JSON: {merge_err}"),
                    );
                }
            },
        };

    if explicit_single {
        next_chimera = None;
    }
    patch_warnings.extend(collect_json_range_clamp_warnings(
        &next_params,
        next_chimera.as_ref(),
    ));
    clamp_sculpt_params(&mut next_params);
    if let Some(cp) = &mut next_chimera {
        for f in [
            &mut cp.body_from_donor,
            &mut cp.drift_from_donor,
            &mut cp.transients_from_donor,
            &mut cp.dust_from_donor,
        ] {
            *f = if f.is_finite() {
                f.clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
    }

    let next_mask = if let Some(m) = explicit_layer_mask {
        m
    } else if has_solo_mute_bool {
        parse_layer_mask(&parsed_val)
    } else {
        *mask_guard
    };
    *mask_guard = next_mask;

    let updated = format_active_patch_json(&next_params, next_chimera.as_ref(), next_mask);
    *guard = Some(updated.clone());
    let next_ver = (state.active_patch_version.fetch_add(1, Ordering::SeqCst) + 1).to_string();
    if patch_warnings.is_empty() {
        send_json_ok_with_headers(
            stream,
            &updated,
            &[("X-Active-Patch-Version", next_ver.as_str())],
        )
    } else {
        let warning_refs: Vec<&str> = patch_warnings.iter().map(String::as_str).collect();
        let warnings_json = serialize_str_array(&warning_refs);
        let warnings_header = patch_warnings.join(" | ");
        let trimmed = updated.strip_suffix('}').unwrap_or(&updated);
        let body_with_warnings = format!("{trimmed},\"warnings\":{warnings_json}}}");
        send_json_ok_with_headers(
            stream,
            &body_with_warnings,
            &[
                ("X-Active-Patch-Version", next_ver.as_str()),
                ("X-Sculpt-Warnings", warnings_header.as_str()),
            ],
        )
    }
}

fn handle_get_original(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    query: &HashMap<String, String>,
    send_body: bool,
) -> Result<(), SculptError> {
    let (audio, safe_filename) = if let Some(demo_slug) = query
        .get("demo")
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match load_demo_corner(demo_slug) {
            Ok(a) => {
                let resolved = resolve_demo_slug(demo_slug).unwrap_or(demo_slug);
                let stem = sanitize_stem_token(&clean_stem_from_label(resolved), "demo");
                (a, format!("{stem}.wav"))
            }
            Err(e) => {
                return send_json_error(stream, 400, "Bad Request", &format!("{e}"));
            }
        }
    } else {
        let slot = query.get("slot").map(String::as_str).unwrap_or("host");
        if !is_valid_slot_id(slot) {
            return send_json_error(
                stream,
                400,
                "Bad Request",
                "Field 'slot' must match [A-Za-z0-9_-]{1,64}",
            );
        }

        let slot_info = {
            let guard = state
                .slots
                .lock()
                .map_err(|_| SculptError::Io("State lock poisoned".to_string()))?;
            guard
                .get(slot)
                .map(|s| (s.dry_audio.clone(), s.path.clone()))
        };

        let Some((audio, slot_path)) = slot_info else {
            return send_json_error(
                stream,
                404,
                "Not Found",
                &format!("Slot '{slot}' is not loaded"),
            );
        };
        let base_name = slot_path.rsplit(['/', '\\']).next().unwrap_or(&slot_path);
        let stem = sanitize_stem_token(&clean_stem_from_label(base_name), slot);
        (audio, format!("{stem}.wav"))
    };

    let default_depth = if audio.peak() > 1.0 {
        ExportBitDepth::Float32
    } else {
        ExportBitDepth::Pcm24
    };
    let depth = match query.get("bit_depth").map(String::as_str) {
        Some("32") | Some("32f") | Some("float32") => ExportBitDepth::Float32,
        Some("24") | Some("pcm24") => ExportBitDepth::Pcm24,
        Some("16") | Some("pcm16") => ExportBitDepth::Pcm16,
        _ => default_depth,
    };

    let wav_bytes = audio_io::encode_wav_bytes(&audio, depth)
        .map_err(|e| SculptError::Io(format!("Failed encoding original WAV: {e}")))?;
    let disp_header = format!("attachment; filename=\"{safe_filename}\"");

    send_response(
        stream,
        200,
        "OK",
        "audio/wav",
        &wav_bytes,
        &[
            ("Content-Disposition", &disp_header),
            ("Cache-Control", "no-store"),
        ],
        send_body,
    )
}

fn handle_get_export_file(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    raw_relpath: &str,
    send_body: bool,
) -> Result<(), SculptError> {
    if raw_relpath.is_empty()
        || raw_relpath.starts_with('/')
        || raw_relpath.contains('\\')
        || raw_relpath
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            "Export path must be a safe relative path inside exports directory",
        );
    }

    let lower = raw_relpath.to_ascii_lowercase();
    let content_type = if lower.ends_with(".wav") {
        "audio/wav"
    } else if lower.ends_with(".json") {
        "application/json; charset=utf-8"
    } else if lower.ends_with(".zip") {
        "application/zip"
    } else {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            "Only .wav, .json, and .zip export downloads are permitted",
        );
    };

    let Ok(canon_dir) = fs::canonicalize(&state.exports_dir) else {
        return send_json_error(stream, 404, "Not Found", "Exports directory unavailable");
    };
    let candidate = state.exports_dir.join(raw_relpath);
    let Ok(canon_file) = fs::canonicalize(&candidate) else {
        return send_json_error(
            stream,
            404,
            "Not Found",
            &format!("Export file '{raw_relpath}' not found"),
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

    let file_len = fs::metadata(&canon_file)
        .map(|m| m.len() as usize)
        .unwrap_or(0);
    let basename = Path::new(raw_relpath)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("export.wav");
    let safe_disp = basename.replace('"', "_");
    let disp_header = format!("attachment; filename=\"{safe_disp}\"");

    if send_body {
        let bytes = fs::read(&canon_file).map_err(|e| SculptError::Io(e.to_string()))?;
        send_response_len(
            stream,
            HttpHead {
                code: 200,
                reason: "OK",
                content_type,
                content_len: bytes.len(),
            },
            &bytes,
            &[
                ("Content-Disposition", &disp_header),
                ("Cache-Control", "no-store"),
            ],
            true,
        )
    } else {
        send_response_len(
            stream,
            HttpHead {
                code: 200,
                reason: "OK",
                content_type,
                content_len: file_len,
            },
            &[],
            &[
                ("Content-Disposition", &disp_header),
                ("Cache-Control", "no-store"),
            ],
            false,
        )
    }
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
    let max_seconds = match json.get("max_seconds") {
        None | Some(JsonValue::Null) => 15.0,
        Some(JsonValue::Number(n)) if n.is_finite() && *n >= 0.0 => *n,
        Some(_) => {
            return send_json_error(
                stream,
                400,
                "Bad Request",
                "Field 'max_seconds' must be a non-negative finite number",
            )
        }
    };
    let fft_size = match json.get("fft_size") {
        None | Some(JsonValue::Null) => 2048usize,
        Some(JsonValue::Number(n))
            if n.is_finite()
                && (*n - n.round()).abs() < 1e-9
                && matches!(n.round() as usize, 2048 | 4096) =>
        {
            n.round() as usize
        }
        Some(_) => {
            return send_json_error(
                stream,
                400,
                "Bad Request",
                "Field 'fft_size' must be 2048 or 4096",
            )
        }
    };

    let (resolved_path, display_label) = match resolve_fixture_or_file_path(state, path) {
        Ok(res) => res,
        Err(msg) => return send_json_error(stream, 400, "Bad Request", &msg),
    };
    if !is_demo_uri(path) && !resolved_path.exists() {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            &format!("Audio file not found: '{path}'"),
        );
    }
    if !is_demo_uri(path) && resolved_path.is_dir() {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            &format!(
                "'{}' is a directory, not an audio file (pass an audio file like .wav/.flac/.mp3/.m4a, or use sculpt/stems with --out-dir for folder batch processing)",
                resolved_path.display()
            ),
        );
    }
    let cli_path = if is_demo_uri(path) {
        Some(display_label.clone())
    } else {
        Some(resolved_path.to_string_lossy().to_string())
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
        cli_path,
        fft_size,
        was_trimmed,
        original_duration_sec,
        lineage: None,
        bounced_from: None,
        bounce_count: 0,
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

    let max_seconds = match query.get("max_seconds") {
        None => 15.0,
        Some(raw) => match raw.trim().parse::<f64>() {
            Ok(v) if v.is_finite() && v >= 0.0 => v,
            _ => {
                return send_json_error(
                    stream,
                    400,
                    "Bad Request",
                    "Query param 'max_seconds' must be a non-negative finite number",
                )
            }
        },
    };
    let fft_size = match query.get("fft_size") {
        None => 2048usize,
        Some(raw) => match raw.trim().parse::<usize>() {
            Ok(n @ (2048 | 4096)) => n,
            _ => {
                return send_json_error(
                    stream,
                    400,
                    "Bad Request",
                    "Query param 'fft_size' must be 2048 or 4096",
                )
            }
        },
    };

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
        cli_path: None,
        fft_size,
        was_trimmed,
        original_duration_sec,
        lineage: None,
        bounced_from: None,
        bounce_count: 0,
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

fn compute_null_db(orig: &AudioBuffer, recon: &AudioBuffer) -> f64 {
    let mut sig_sq = 0.0_f64;
    let mut err_sq = 0.0_f64;
    for (ch_o, ch_r) in orig.channels.iter().zip(recon.channels.iter()) {
        let len = ch_o.len().min(ch_r.len());
        for (&a_raw, &b_raw) in ch_o[..len].iter().zip(ch_r[..len].iter()) {
            let a = if a_raw.is_finite() { a_raw } else { 0.0 };
            let b = if b_raw.is_finite() { b_raw } else { 0.0 };
            sig_sq += a * a;
            let d = a - b;
            err_sq += d * d;
        }
        for &s in &ch_o[len..] {
            if s.is_finite() {
                sig_sq += s * s;
                err_sq += s * s;
            }
        }
    }
    if err_sq <= 0.0 {
        DBFS_FLOOR
    } else {
        (10.0 * (err_sq / sig_sq.max(1e-30)).log10()).max(DBFS_FLOOR)
    }
}

fn compute_slice_rms(channels: &[Vec<f64>]) -> f64 {
    let mut sum_sq = 0.0_f64;
    let mut count = 0usize;
    for ch in channels {
        for &s in ch {
            if s.is_finite() {
                sum_sq += s * s;
                count += 1;
            }
        }
    }
    if count > 0 {
        (sum_sq / count as f64).sqrt()
    } else {
        0.0
    }
}

fn compute_layer_percentages(energies: [f64; 3]) -> [f64; 3] {
    let sum = energies[0] + energies[1] + energies[2];
    if !sum.is_finite() || sum <= 1e-18 {
        [0.0, 0.0, 0.0]
    } else {
        [
            100.0 * energies[0] / sum,
            100.0 * energies[1] / sum,
            100.0 * energies[2] / sum,
        ]
    }
}

fn compute_anatomy_layer_energies(anatomy: &SoundAnatomy) -> [f64; 3] {
    let hop = anatomy.grid.hop_size.max(1) as f64;
    let tonal_e: f64 = anatomy
        .tonal
        .tracks
        .iter()
        .flat_map(|tr| tr.points.iter())
        .map(|pt| {
            let amp = (pt.amp_smooth + pt.amp_drift).max(0.0);
            0.5 * hop * amp * amp
        })
        .sum();
    let trans_e: f64 = anatomy
        .transients
        .events
        .iter()
        .flat_map(|ev| ev.local_waveform.iter())
        .map(|&s| if s.is_finite() { s * s } else { 0.0 })
        .sum();
    let dust_e: f64 = anatomy
        .dust
        .raw_residual
        .iter()
        .flat_map(|ch| ch.iter())
        .map(|&s| if s.is_finite() { s * s } else { 0.0 })
        .sum();
    [tonal_e, trans_e, dust_e]
}

fn compute_per_channel_slot_metrics(audio: &AudioBuffer) -> Vec<ChannelSlotMetrics> {
    let mut per_channel = Vec::with_capacity(audio.channels.len());
    for (idx, ch) in audio.channels.iter().enumerate() {
        let mut ch_sq = 0.0_f64;
        let mut ch_n = 0usize;
        let mut ch_peak = 0.0_f64;
        for &s in ch {
            if s.is_finite() {
                ch_sq += s * s;
                let a = s.abs();
                if a > ch_peak {
                    ch_peak = a;
                }
                ch_n += 1;
            }
        }
        let ch_rms = if ch_n > 0 {
            (ch_sq / ch_n as f64).sqrt()
        } else {
            0.0
        };
        let ch_rms_db = amp_to_dbfs(ch_rms);
        let ch_peak_db = amp_to_dbfs(ch_peak);
        let ch_crest = if ch_rms > 1e-15 && ch_peak > 1e-15 {
            ch_peak_db - ch_rms_db
        } else {
            0.0
        };
        per_channel.push(ChannelSlotMetrics {
            channel: idx,
            rms: ch_rms,
            peak: ch_peak,
            rms_dbfs: ch_rms_db,
            peak_dbfs: ch_peak_db,
            crest_factor_db: ch_crest,
        });
    }
    per_channel
}

fn analyze_and_cache(
    state: &WorkbenchState,
    slot: &str,
    audio: AudioBuffer,
    meta: SlotCacheMeta<'_>,
) -> Result<String, SculptError> {
    let anatomy = DefaultMorphologyDecomposer::with_fft_size(meta.fft_size).decompose(&audio)?;
    let ir_profile = DefaultMacroExtractor::new().extract_summary(&anatomy);
    let ir_band_energy_histogram = ir_profile.band_energy_histogram.clone();
    let ir_layer_histograms = compute_layer_histograms(&anatomy, LayerMask::default());
    let (band_lr_correlation, band_lr_energy_weights) =
        crate::macro_lenses::compute_band_lr_correlation_and_weights(
            &anatomy,
            &ir_band_energy_histogram,
        );
    let (rms_dbfs, peak_dbfs) = compute_audio_dbfs(&audio);
    let per_channel = compute_per_channel_slot_metrics(&audio);

    let syn = PhaseCoherentSynthesizer::new();
    let recon_full = syn
        .synthesize_with_stats(&anatomy, 1.0, 0.0, true, LayerMask::default(), None)
        .expect("uncancelled synthesis");
    let identity_null_db = compute_null_db(&audio, &recon_full.audio);
    let recon_limited;
    let tel_recon = if recon_full.pre_ceiling_peak <= 0.9999 {
        &recon_full
    } else {
        recon_limited = syn
            .synthesize_with_stats(&anatomy, 1.0, 0.0, false, LayerMask::default(), None)
            .expect("uncancelled synthesis");
        &recon_limited
    };
    let telemetry = compute_pcm_macro_telemetry(
        &audio,
        &tel_recon.audio,
        &anatomy,
        &SculptParams::default(),
        LayerMask::default(),
        &tel_recon.layer_energies,
    );
    let layer_energies = tel_recon.layer_energies;
    let layer_percentages = compute_layer_percentages(layer_energies);
    let parseval_layer_energies = compute_anatomy_layer_energies(&anatomy);
    let parseval_layer_percentages = compute_layer_percentages(parseval_layer_energies);
    let [layer_tonal, layer_transients, layer_dust] = telemetry.layer_histograms;
    let layer_histograms = LayerHistograms {
        tonal: layer_tonal,
        transients: layer_transients,
        dust: layer_dust,
    };
    let profile = telemetry.profile;
    let recon_tt = syn
        .synthesize_with_stats(
            &anatomy,
            1.0,
            0.0,
            true,
            LayerMask {
                tonal: true,
                transients: true,
                dust: false,
            },
            None,
        )
        .expect("uncancelled synthesis");
    let tonal_plus_transient_capture_db = compute_null_db(&audio, &recon_tt.audio);

    let partial_point_count = anatomy.tonal.tracks.iter().map(|t| t.points.len()).sum();
    let dust_rms = compute_slice_rms(&anatomy.dust.raw_residual);

    let duration_sec = if anatomy.sample_rate > 0 {
        anatomy.total_samples as f64 / anatomy.sample_rate as f64
    } else {
        0.0
    };

    let cached = CachedSlot {
        id: slot.to_string(),
        path: meta.path_label.to_string(),
        cli_path: meta.cli_path,
        dry_audio: audio,
        was_trimmed: meta.was_trimmed,
        original_duration_sec: meta.original_duration_sec,
        duration_sec,
        sample_rate: anatomy.sample_rate,
        channels: anatomy.num_channels,
        rms_dbfs,
        peak_dbfs,
        identity_null_db,
        tonal_plus_transient_capture_db,
        partial_point_count,
        dust_rms,
        lineage: meta.lineage,
        bounced_from: meta.bounced_from,
        bounce_count: meta.bounce_count,
        anatomy,
        profile,
        ir_profile,
        ir_band_energy_histogram,
        ir_layer_histograms,
        band_lr_correlation,
        band_lr_energy_weights,
        layer_histograms,
        layer_energies,
        layer_percentages,
        parseval_layer_energies,
        parseval_layer_percentages,
        per_channel,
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
    } else {
        let prev = guard.get(slot).cloned();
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
        for item in st.iter_mut().flatten() {
            item.id = slot_a.to_string();
        }
        undo_guard.insert(slot_a.to_string(), st);
    }
    if let Some(mut st) = stack_a {
        for item in st.iter_mut().flatten() {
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

fn validate_http_request_json(
    body_str: &str,
    endpoint_extra: &[&str],
) -> Result<JsonValue, (u16, &'static str, String)> {
    let mut allowed = Vec::with_capacity(COMMON_HTTP_RENDER_KEYS.len() + endpoint_extra.len());
    allowed.extend_from_slice(COMMON_HTTP_RENDER_KEYS);
    allowed.extend_from_slice(endpoint_extra);

    validate_http_patch_root_keys(body_str, &allowed)
        .map_err(|e| (400, "Bad Request", e.to_string()))?;

    let json =
        parse_json(body_str).map_err(|e| (400, "Bad Request", format!("Invalid JSON: {e}")))?;

    for k in HTTP_SLOT_ID_KEYS {
        if let Some(val) = json.get(k) {
            if !matches!(val, JsonValue::Null | JsonValue::String(_)) {
                return Err((
                    400,
                    "Bad Request",
                    format!("JSON field '{k}' must be a string or null"),
                ));
            }
        }
    }
    for k in HTTP_SOLO_MUTE_KEYS {
        if let Some(val) = json.get(k) {
            if !matches!(val, JsonValue::Null | JsonValue::Bool(_)) {
                return Err((
                    400,
                    "Bad Request",
                    format!("JSON field '{k}' must be a boolean or null"),
                ));
            }
        }
    }
    validate_bit_depth_value(json.get("bit_depth"), ExportBitDepth::Pcm16)
        .map_err(|msg| (400, "Bad Request", msg))?;
    validate_mode_value(json.get("mode")).map_err(|msg| (400, "Bad Request", msg))?;

    Ok(json)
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
    let json = match validate_http_request_json(body_str, &["target_slot", "label"]) {
        Ok(v) => v,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };

    let host_id = json
        .get("host_id")
        .or_else(|| json.get("slot"))
        .and_then(JsonValue::as_str)
        .unwrap_or("host");
    let donor_id = json
        .get("donor_id")
        .and_then(JsonValue::as_str)
        .unwrap_or("donor");
    let target_slot = json
        .get("target_slot")
        .and_then(JsonValue::as_str)
        .unwrap_or("host");
    if !is_valid_slot_id(target_slot) || !is_valid_slot_id(host_id) || !is_valid_slot_id(donor_id) {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            "Slot IDs must match [A-Za-z0-9_-]{1,64}",
        );
    }

    let mask = match resolve_request_layer_mask(state, &json) {
        Ok(m) => m,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };
    let rendered = match render_from_request(state, &json, mask, None) {
        Ok(res) => res,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };

    let raw_label = json
        .get("label")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let mode_tag = match validate_mode_value(json.get("mode")) {
        Ok(m) => m.unwrap_or("single"),
        Err(msg) => return send_json_error(stream, 400, "Bad Request", &msg),
    };
    let bounce_label = raw_label
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("Bounce ({mode_tag})"));

    let is_chimera = rendered.chimera.is_some();
    let (prev_lineage, prev_bounce_count, bounced_from) = {
        let guard = state
            .slots
            .lock()
            .map_err(|_| SculptError::Io("State lock poisoned".to_string()))?;
        let host_slot = guard.get(host_id);
        let host_lineage = host_slot.and_then(|s| s.lineage.clone());
        let host_count = host_slot.map(|s| s.bounce_count).unwrap_or(0);
        let host_name = host_slot
            .map(|s| s.path.as_str())
            .unwrap_or(&rendered.host_label);

        if is_chimera {
            let donor_slot = guard.get(donor_id);
            let donor_lineage = donor_slot.and_then(|s| s.lineage.clone());
            let donor_count = donor_slot.map(|s| s.bounce_count).unwrap_or(0);
            let donor_name = donor_slot
                .map(|s| s.path.as_str())
                .or(rendered.donor_label.as_deref())
                .unwrap_or(donor_id);
            let combined_lineage = match (host_lineage, donor_lineage) {
                (Some(hl), Some(dl)) if hl != dl => Some(format!("({hl} x {dl})")),
                (Some(hl), Some(_)) => Some(hl),
                (Some(hl), None) => Some(format!("({hl} x {donor_name})")),
                (None, Some(dl)) => Some(format!("({host_name} x {dl})")),
                (None, None) => None,
            };
            (
                combined_lineage,
                host_count.max(donor_count),
                Some(format!(
                    "{host_id} ({host_name}) x {donor_id} ({donor_name})"
                )),
            )
        } else {
            (
                host_lineage,
                host_count,
                Some(format!("{host_id} ({host_name})")),
            )
        }
    };
    let next_bounce_count = prev_bounce_count + 1;
    let raw_lineage = match prev_lineage {
        Some(prev) if prev_bounce_count > 0 => {
            format!("{prev} -> {bounce_label} (#{next_bounce_count})")
        }
        _ => bounce_label.clone(),
    };
    let final_lineage = bound_lineage(&raw_lineage, MAX_LINEAGE_CHARS);

    let duration_sec = rendered.synth.audio.duration_sec();
    let display_name = format!("{}.wav", sanitize_slug_component(&bounce_label));
    let fft_size = match rendered.sculpted.grid.fft_size {
        4096 => 4096,
        _ => 2048,
    };
    let meta = SlotCacheMeta {
        path_label: if display_name == ".wav" {
            "bounced.wav"
        } else {
            &display_name
        },
        cli_path: None,
        fft_size,
        was_trimmed: false,
        original_duration_sec: duration_sec,
        lineage: Some(final_lineage),
        bounced_from,
        bounce_count: next_bounce_count,
        clear_undo: false,
    };

    let warnings = combine_warnings(&rendered.range_warnings, &rendered.params);
    let warning_refs: Vec<&str> = warnings.iter().map(String::as_str).collect();
    let warnings_json = serialize_str_array(&warning_refs);
    let warnings_header = warnings.join(" | ");

    match analyze_and_cache(state, target_slot, rendered.synth.audio, meta) {
        Ok(payload) => {
            let trimmed = payload.strip_suffix('}').unwrap_or(&payload);
            let final_payload = format!("{trimmed},\"warnings\":{warnings_json}}}");
            if warnings.is_empty() {
                send_json_ok(stream, &final_payload)
            } else {
                send_json_ok_with_headers(
                    stream,
                    &final_payload,
                    &[("X-Sculpt-Warnings", warnings_header.as_str())],
                )
            }
        }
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

    let Some(entry) = undo_guard.get_mut(slot).and_then(Vec::pop) else {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            &format!("No bounce undo history available for slot '{slot}'"),
        );
    };
    let remaining = undo_guard.get(slot).map(Vec::len).unwrap_or(0);
    if remaining == 0 {
        undo_guard.remove(slot);
    }

    match entry {
        Some(mut restored) => {
            restored.id = slot.to_string();
            let json_payload = serialize_slot_response(&restored, remaining);
            guard.insert(slot.to_string(), restored);
            send_json_ok(stream, &json_payload)
        }
        None => {
            guard.remove(slot);
            let json_payload = format!(
                "{{\"cleared\":true,\"loaded\":false,\"slot\":{},\"undo_depth\":{},\"can_undo\":{}}}",
                json_str(slot),
                remaining,
                remaining > 0
            );
            send_json_ok(stream, &json_payload)
        }
    }
}

fn validate_mode_value(val: Option<&JsonValue>) -> Result<Option<&'static str>, String> {
    match val {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::String(s)) => {
            if s.eq_ignore_ascii_case("single") {
                Ok(Some("single"))
            } else if s.eq_ignore_ascii_case("chimera") {
                Ok(Some("chimera"))
            } else {
                Err(format!(
                    "invalid mode '{s}': expected 'single' or 'chimera'"
                ))
            }
        }
        Some(_) => Err("invalid mode: expected string 'single' or 'chimera' (or null)".to_string()),
    }
}

fn validate_bit_depth_value(
    val: Option<&JsonValue>,
    default: ExportBitDepth,
) -> Result<ExportBitDepth, String> {
    match val {
        None | Some(JsonValue::Null) => Ok(default),
        Some(JsonValue::Number(n)) if n.is_finite() && (*n - n.round()).abs() < 1e-9 => {
            match n.round() as i64 {
                32 => Ok(ExportBitDepth::Float32),
                24 => Ok(ExportBitDepth::Pcm24),
                16 => Ok(ExportBitDepth::Pcm16),
                other => Err(format!(
                    "Invalid bit_depth '{other}' (expected 16, 24, or 32/32f)"
                )),
            }
        }
        Some(JsonValue::Number(n)) => Err(format!(
            "Invalid bit_depth '{n}' (expected 16, 24, or 32/32f)"
        )),
        Some(JsonValue::String(s)) => {
            let trimmed = s.trim();
            if trimmed.eq_ignore_ascii_case("float32")
                || trimmed.eq_ignore_ascii_case("32f")
                || trimmed.eq_ignore_ascii_case("32-bit float")
                || trimmed == "32"
            {
                Ok(ExportBitDepth::Float32)
            } else if trimmed.eq_ignore_ascii_case("pcm24")
                || trimmed.eq_ignore_ascii_case("24-bit pcm")
                || trimmed == "24"
            {
                Ok(ExportBitDepth::Pcm24)
            } else if trimmed.eq_ignore_ascii_case("pcm16")
                || trimmed.eq_ignore_ascii_case("16-bit pcm")
                || trimmed == "16"
            {
                Ok(ExportBitDepth::Pcm16)
            } else {
                Err(format!(
                    "Invalid bit_depth '{s}' (expected 16, 24, or 32/32f)"
                ))
            }
        }
        Some(_) => Err("Invalid bit_depth (expected 16, 24, or 32/32f)".to_string()),
    }
}

fn parse_layer_mask(json: &JsonValue) -> LayerMask {
    let flag = |key: &str| json.get(key).and_then(JsonValue::as_bool).unwrap_or(false);
    let has_solo_mute = flag("solo_tonal")
        || flag("solo_transients")
        || flag("solo_dust")
        || flag("mute_tonal")
        || flag("mute_transients")
        || flag("mute_dust");
    if !has_solo_mute {
        if let Some(lm) = json
            .get("layer_mask")
            .filter(|v| !matches!(v, JsonValue::Null))
        {
            let mut mask = LayerMask::default();
            if let Some(b) = lm.get("tonal").and_then(JsonValue::as_bool) {
                mask.tonal = b;
            }
            if let Some(b) = lm.get("transients").and_then(JsonValue::as_bool) {
                mask.transients = b;
            }
            if let Some(b) = lm.get("dust").and_then(JsonValue::as_bool) {
                mask.dust = b;
            }
            return mask;
        }
    }
    LayerMask::from_solo_mute(
        flag("solo_tonal"),
        flag("solo_transients"),
        flag("solo_dust"),
        flag("mute_tonal"),
        flag("mute_transients"),
        flag("mute_dust"),
    )
}

fn has_flat_sculpt_keys(json: &JsonValue) -> bool {
    SCULPT_TOP_KEYS
        .iter()
        .any(|k| json.get(k).is_some_and(|v| !matches!(v, JsonValue::Null)))
}

fn resolve_request_layer_mask(
    state: &WorkbenchState,
    json: &JsonValue,
) -> Result<LayerMask, (u16, &'static str, String)> {
    let has_explicit_solo_mute = HTTP_SOLO_MUTE_KEYS
        .iter()
        .any(|k| json.get(k).is_some_and(|v| !matches!(v, JsonValue::Null)));
    let has_explicit_layer_mask = json
        .get("layer_mask")
        .is_some_and(|v| !matches!(v, JsonValue::Null));
    if has_explicit_solo_mute || has_explicit_layer_mask {
        return Ok(parse_layer_mask(json));
    }

    let has_wrapped_params = json
        .get("params")
        .is_some_and(|v| !matches!(v, JsonValue::Null));
    let has_params = has_wrapped_params || has_flat_sculpt_keys(json);
    let has_chimera = json
        .get("chimera")
        .is_some_and(|v| !matches!(v, JsonValue::Null));
    let has_recipe = json
        .get("recipe")
        .and_then(JsonValue::as_str)
        .is_some_and(|s| !s.trim().is_empty());
    let has_preset = json
        .get("preset")
        .and_then(JsonValue::as_str)
        .is_some_and(|s| !s.trim().is_empty());

    if !has_params && !has_chimera && !has_recipe && !has_preset {
        let guard = state.active_layer_mask.lock().map_err(|_| {
            (
                500,
                "Internal Server Error",
                "Layer mask lock poisoned".to_string(),
            )
        })?;
        return Ok(*guard);
    }

    Ok(LayerMask::default())
}

fn handle_post_preview(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    query: &HashMap<String, String>,
    body: &[u8],
) -> Result<(), SculptError> {
    let started = Instant::now();
    let body_str = match std::str::from_utf8(body) {
        Ok(s) => s,
        Err(_) => return send_json_error(stream, 400, "Bad Request", "Body is not valid UTF-8"),
    };
    let json = match validate_http_request_json(body_str, &["sync_patch"]) {
        Ok(v) => v,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };

    let host_id = json
        .get("host_id")
        .or_else(|| json.get("slot"))
        .and_then(JsonValue::as_str)
        .unwrap_or("host");
    if !is_valid_slot_id(host_id) {
        return send_json_error(
            stream,
            400,
            "Bad Request",
            "Slot IDs must match [A-Za-z0-9_-]{1,64}",
        );
    }

    let sync_patch = match json.get("sync_patch") {
        None | Some(JsonValue::Null) => false,
        Some(JsonValue::Bool(b)) => *b,
        Some(_) => {
            return send_json_error(
                stream,
                400,
                "Bad Request",
                "JSON field 'sync_patch' must be a boolean or null",
            );
        }
    };

    let depth = match validate_bit_depth_value(json.get("bit_depth"), ExportBitDepth::Pcm16) {
        Ok(d) => d,
        Err(msg) => return send_json_error(stream, 400, "Bad Request", &msg),
    };
    let mask = match resolve_request_layer_mask(state, &json) {
        Ok(m) => m,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };
    let (gen_counter, my_gen) = state.next_preview_gen(host_id)?;
    let pre_render_ver = state.active_patch_version.load(Ordering::SeqCst);

    let rendered =
        match render_from_request(state, &json, mask, Some((gen_counter.as_ref(), my_gen))) {
            Ok(res) => res,
            Err((499, _, msg)) => return send_json_error(stream, 499, "Request Cancelled", &msg),
            Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
        };

    if sync_patch {
        let mut guard = state
            .active_patch
            .lock()
            .map_err(|_| SculptError::Io("Patch lock poisoned".to_string()))?;
        let mut mask_guard = state
            .active_layer_mask
            .lock()
            .map_err(|_| SculptError::Io("Layer mask lock poisoned".to_string()))?;
        if state
            .active_patch_version
            .compare_exchange(
                pre_render_ver,
                pre_render_ver + 1,
                Ordering::SeqCst,
                Ordering::SeqCst,
            )
            .is_ok()
        {
            *mask_guard = mask;
            *guard = Some(format_active_patch_json(
                &rendered.params,
                rendered.chimera.as_ref(),
                mask,
            ));
        }
    }

    let telemetry_only = query.get("telemetry").map(String::as_str) == Some("json");
    let wav_bytes = if telemetry_only {
        Vec::new()
    } else {
        match audio_io::encode_wav_bytes(&rendered.synth.audio, depth) {
            Ok(b) => b,
            Err(e) => {
                return send_json_error(
                    stream,
                    500,
                    "Internal Server Error",
                    &format!("WAV encode failed: {e}"),
                )
            }
        }
    };

    let (hist_vals, ratios_vals, profile_vals, layer_hists) = compute_sculpted_telemetry(
        &rendered.host_dry,
        &rendered.synth.audio,
        &rendered.sculpted,
        &rendered.params,
        mask,
        &rendered.synth.layer_energies,
    );
    let hist_header = hist_vals
        .iter()
        .map(|v| format!("{:.6}", if v.is_finite() { v.max(0.0) } else { 0.0 }))
        .collect::<Vec<_>>()
        .join(",");
    let ratios_header = format!(
        "{:.6},{:.6},{:.6},{:.6}",
        ratios_vals[0], ratios_vals[1], ratios_vals[2], ratios_vals[3]
    );
    let profile_header = format!(
        "{:.4},{:.4},{:.4},{:.4},{:.4},{:.4}",
        profile_vals[0],
        profile_vals[1],
        profile_vals[2],
        profile_vals[3],
        profile_vals[4],
        profile_vals[5]
    );

    let post_render_null_db = if (rendered.params.macros.time_stretch - 1.0).abs() <= 1e-6 {
        Some(compute_null_db(&rendered.host_dry, &rendered.synth.audio))
    } else {
        None
    };

    let wf_header = compute_waveform_envelope(&rendered.host_dry, &rendered.synth.audio);
    let qstats = audio_io::measure_quantized_wav_stats(&rendered.synth.audio, depth);
    let out_rms_dbfs = qstats.rms_dbfs;
    let out_peak_dbfs = qstats.peak_dbfs;
    let pre_ceil_peak_dbfs = amp_to_dbfs(rendered.synth.pre_ceiling_peak);
    let crest_db = qstats.crest_factor_db;
    let ch_peaks = &qstats.channel_peaks_dbfs;
    let ch_rms = &qstats.channel_rms_dbfs;
    let ch_peaks_header = format_dbfs_csv(ch_peaks);
    let ch_rms_header = format_dbfs_csv(ch_rms);
    let out_dur = rendered.synth.audio.duration_sec();

    let layer_hists_header = serialize_layer_histograms(&layer_hists);
    let patch_ver_header = state
        .active_patch_version
        .load(Ordering::SeqCst)
        .to_string();
    let warnings = combine_warnings(&rendered.range_warnings, &rendered.params);
    let warning_refs: Vec<&str> = warnings.iter().map(String::as_str).collect();
    let warnings_header = warnings.join(" | ");

    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let ms_header = format!("{elapsed_ms:.2}");
    let dur_header = format!("{out_dur:.4}");
    let peak_header = format!("{out_peak_dbfs:.2}");
    let rms_header = format!("{out_rms_dbfs:.2}");
    let pre_peak_header = format!("{pre_ceil_peak_dbfs:.2}");
    let crest_header = format!("{crest_db:.2}");
    let clipped_header = qstats.clipped_samples.to_string();
    let ceil_header = rendered.synth.ceiling_samples.to_string();
    let limited_header = rendered.synth.limited_samples.to_string();
    let over0_header = rendered.synth.over_0dbfs_samples.to_string();
    let input_sub_lr_corr_header = format!("{:.4}", rendered.input_sub_lr_corr);
    let sub_lr_corr_header = format!("{:.4}", profile_vals[5]);
    let post_null_header = match post_render_null_db {
        Some(v) => format!("{v:.2}"),
        None => "null".to_string(),
    };

    let mut headers = vec![
        ("X-Render-Ms", ms_header.as_str()),
        ("X-Output-Duration-Sec", dur_header.as_str()),
        ("X-Output-Peak-Dbfs", peak_header.as_str()),
        ("X-Output-Rms-Dbfs", rms_header.as_str()),
        ("X-Pre-Ceiling-Peak-Dbfs", pre_peak_header.as_str()),
        ("X-Output-Crest-Db", crest_header.as_str()),
        ("X-Output-Channel-Peaks", ch_peaks_header.as_str()),
        ("X-Output-Channel-Rms", ch_rms_header.as_str()),
        ("X-Clipped-Samples", clipped_header.as_str()),
        ("X-Ceiling-Samples", ceil_header.as_str()),
        ("X-Limited-Samples", limited_header.as_str()),
        ("X-Over-0dbfs-Samples", over0_header.as_str()),
        ("X-Input-Sub-Lr-Corr", input_sub_lr_corr_header.as_str()),
        ("X-Output-Sub-Lr-Corr", sub_lr_corr_header.as_str()),
        ("X-Post-Render-Null-Db", post_null_header.as_str()),
        ("X-Sculpted-Histogram", hist_header.as_str()),
        ("X-Layer-Histograms", layer_hists_header.as_str()),
        ("X-Sculpted-Ratios", ratios_header.as_str()),
        ("X-Sculpted-Profile", profile_header.as_str()),
        ("X-Waveform-Envelope", wf_header.as_str()),
        ("X-Active-Patch-Version", patch_ver_header.as_str()),
        ("Cache-Control", "no-store"),
    ];
    if !warnings.is_empty() {
        headers.push(("X-Sculpt-Warnings", warnings_header.as_str()));
    }

    if telemetry_only {
        let post_null_json = match post_render_null_db {
            Some(v) => json_num(v),
            None => "null".to_string(),
        };
        let warnings_json = serialize_str_array(&warning_refs);
        let mean_centroid_hz = if hist_vals.iter().sum::<f64>() > 1e-18 {
            crate::ear_space::hz_from_erb(profile_vals[0])
        } else {
            0.0
        };
        let sub_cutoff_hz = if rendered.params.psycho.sub_clean_cutoff_hz.is_finite()
            && rendered.params.psycho.sub_clean_cutoff_hz > 0.0
        {
            rendered.params.psycho.sub_clean_cutoff_hz
        } else {
            100.0
        };
        let layer_percentages = [
            ratios_vals[0] * 100.0,
            ratios_vals[1] * 100.0,
            ratios_vals[2] * 100.0,
        ];
        let hist_json = serialize_num_array(&hist_vals);
        let json_body = format!(
            "{{\"schema_version\":1,\"render_ms\":{},\"duration_sec\":{},\"output_peak_dbfs\":{},\"output_rms_dbfs\":{},\"pre_ceiling_peak_dbfs\":{},\"crest_factor_db\":{},\"channel_peaks_dbfs\":{},\"channel_rms_dbfs\":{},\"clipped_samples\":{},\"ceiling_samples\":{},\"limited_samples\":{},\"over_0dbfs_samples\":{},\"post_render_null_db\":{},\"warnings\":{},\"layer_percentages\":{},\"sculpted_histogram\":{},\"layer_histograms\":{},\"sculpted_ratios\":[{},{},{},{}],\"sculpted_profile\":{{\"tonal_energy_ratio\":{},\"transient_energy_ratio\":{},\"dust_energy_ratio\":{},\"centroid_erb\":{},\"spread_erb\":{},\"mean_erb_centroid\":{},\"spectral_spread_erb\":{},\"mean_centroid_hz\":{},\"sub_cutoff_hz\":{},\"drift_volatility\":{},\"roughness_index\":{},\"sub_bass_ratio\":{},\"transient_density_hz\":{},\"sub_lr_correlation\":{},\"input_sub_lr_correlation\":{},\"band_energy_histogram\":{}}},\"waveform_envelope\":{}}}",
            json_num(elapsed_ms),
            json_num(out_dur),
            json_num(out_peak_dbfs),
            json_num(out_rms_dbfs),
            json_num(pre_ceil_peak_dbfs),
            json_num(crest_db),
            serialize_num_array(ch_peaks),
            serialize_num_array(ch_rms),
            qstats.clipped_samples,
            rendered.synth.ceiling_samples,
            rendered.synth.limited_samples,
            rendered.synth.over_0dbfs_samples,
            post_null_json,
            warnings_json,
            serialize_num_array(&layer_percentages),
            hist_json,
            layer_hists_header,
            json_num(ratios_vals[0]),
            json_num(ratios_vals[1]),
            json_num(ratios_vals[2]),
            json_num(ratios_vals[3]),
            json_num(ratios_vals[0]),
            json_num(ratios_vals[1]),
            json_num(ratios_vals[2]),
            json_num(profile_vals[0]),
            json_num(profile_vals[1]),
            json_num(profile_vals[0]),
            json_num(profile_vals[1]),
            json_num(mean_centroid_hz),
            json_num(sub_cutoff_hz),
            json_num(profile_vals[2]),
            json_num(ratios_vals[3]),
            json_num(profile_vals[3]),
            json_num(profile_vals[4]),
            json_num(profile_vals[5]),
            json_num(rendered.input_sub_lr_corr),
            hist_json,
            json_str(&wf_header),
        );
        send_response(
            stream,
            200,
            "OK",
            "application/json; charset=utf-8",
            json_body.as_bytes(),
            &headers,
            true,
        )
    } else {
        send_response(stream, 200, "OK", "audio/wav", &wav_bytes, &headers, true)
    }
}

fn format_dbfs_csv(vals: &[f64]) -> String {
    vals.iter()
        .map(|v| format!("{v:.2}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn compute_layer_histograms(anatomy: &SoundAnatomy, mask: LayerMask) -> LayerHistograms {
    let [tonal, transients, dust] = compute_ir_layer_histograms(anatomy, mask);
    LayerHistograms {
        tonal,
        transients,
        dust,
    }
}

fn compute_sculpted_telemetry(
    dry: &AudioBuffer,
    rendered: &AudioBuffer,
    sculpted: &SoundAnatomy,
    params: &SculptParams,
    mask: LayerMask,
    layer_energies: &[f64; 3],
) -> (Vec<f64>, [f64; 4], [f64; 6], LayerHistograms) {
    let telemetry =
        compute_pcm_macro_telemetry(dry, rendered, sculpted, params, mask, layer_energies);
    let [tonal, transients, dust] = telemetry.layer_histograms;
    (
        telemetry.band_energy_histogram,
        telemetry.ratios,
        telemetry.scalars,
        LayerHistograms {
            tonal,
            transients,
            dust,
        },
    )
}

fn compute_waveform_envelope(dry: &AudioBuffer, rendered: &AudioBuffer) -> String {
    const BINS: usize = 128;
    let in_len = dry.channels.first().map(Vec::len).unwrap_or(0);
    let out_len = rendered.channels.first().map(Vec::len).unwrap_or(0);
    let mut parts = Vec::with_capacity(BINS);

    for b in 0..BINS {
        let (in_peak, in_rms) = slice_peak_and_rms(&dry.channels, b, BINS, in_len);
        let (out_peak, out_rms) = slice_peak_and_rms(&rendered.channels, b, BINS, out_len);
        parts.push(format!(
            "{in_peak:.4}:{out_peak:.4}:{in_rms:.4}:{out_rms:.4}"
        ));
    }

    parts.join(",")
}

fn slice_peak_and_rms(
    channels: &[Vec<f64>],
    bin: usize,
    bins: usize,
    total_len: usize,
) -> (f64, f64) {
    if total_len == 0 || channels.is_empty() {
        return (0.0, 0.0);
    }
    let start = ((bin * total_len) / bins).min(total_len);
    let end = (((bin + 1) * total_len) / bins)
        .max(start + 1)
        .min(total_len);
    if start >= end {
        return (0.0, 0.0);
    }
    let mut peak = 0.0_f64;
    let mut sum_sq = 0.0_f64;
    let mut count = 0usize;
    for ch in channels {
        let ch_end = end.min(ch.len());
        if start < ch_end {
            for &s in &ch[start..ch_end] {
                if s.is_finite() {
                    let a = s.abs();
                    if a > peak {
                        peak = a;
                    }
                    sum_sq += s * s;
                    count += 1;
                }
            }
        }
    }
    let rms = if count > 0 {
        (sum_sq / count as f64).sqrt()
    } else {
        0.0
    };
    (peak, rms)
}

fn resolve_export_preset_tag<'a>(json: &'a JsonValue, mode: &'a str) -> &'a str {
    json.get("recipe")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            json.get("preset")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or(mode)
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
    let json = match validate_http_request_json(body_str, &["filename"]) {
        Ok(v) => v,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };

    let depth = match validate_bit_depth_value(json.get("bit_depth"), ExportBitDepth::Pcm24) {
        Ok(d) => d,
        Err(msg) => return send_json_error(stream, 400, "Bad Request", &msg),
    };
    let mask = match resolve_request_layer_mask(state, &json) {
        Ok(m) => m,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };
    let mode = match validate_mode_value(json.get("mode")) {
        Ok(m) => m.unwrap_or("single"),
        Err(msg) => return send_json_error(stream, 400, "Bad Request", &msg),
    };
    let preset_tag = resolve_export_preset_tag(&json, mode);
    let requested_name = json
        .get("filename")
        .and_then(JsonValue::as_str)
        .unwrap_or("");

    let rendered = match render_from_request(state, &json, mask, None) {
        Ok(res) => res,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };

    let safe_name = build_smart_export_filename(
        &state.exports_dir,
        requested_name,
        &rendered.host_label,
        rendered.donor_label.as_deref(),
        preset_tag,
        mask,
        depth,
    );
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
        mask,
        json.get("bypassed"),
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
    let qstats = audio_io::measure_quantized_wav_stats(&rendered.synth.audio, depth);
    let pre_ceiling_peak_dbfs = amp_to_dbfs(rendered.synth.pre_ceiling_peak);
    let duration_sec = rendered.synth.audio.duration_sec();
    let render_ms = started.elapsed().as_millis();
    let dl_url = format!("/api/exports/{}", percent_encode_component(&safe_name));
    let sidecar_dl_url = format!("/api/exports/{}", percent_encode_component(&sidecar_name));

    let warnings = combine_warnings(&rendered.range_warnings, &rendered.params);
    let warning_refs: Vec<&str> = warnings.iter().map(String::as_str).collect();
    let warnings_json = serialize_str_array(&warning_refs);
    let warnings_header = warnings.join(" | ");

    let payload = format!(
        "{{\"exported_path\":{},\"filename\":{},\"download_url\":{},\"sidecar_json_path\":{},\"sidecar_download_url\":{},\"bytes\":{},\"bit_depth\":{},\"duration_sec\":{},\"rms_dbfs\":{},\"peak_dbfs\":{},\"pre_ceiling_peak_dbfs\":{},\"crest_factor_db\":{},\"channel_peaks_dbfs\":{},\"channel_rms_dbfs\":{},\"clipped_samples\":{},\"ceiling_samples\":{},\"limited_samples\":{},\"over_0dbfs_samples\":{},\"render_ms\":{},\"warnings\":{}}}",
        json_str(&dest_path.to_string_lossy()),
        json_str(&safe_name),
        json_str(&dl_url),
        json_str(&sidecar_path.to_string_lossy()),
        json_str(&sidecar_dl_url),
        bytes,
        json_str(bit_label),
        json_num(duration_sec),
        json_num(qstats.rms_dbfs),
        json_num(qstats.peak_dbfs),
        json_num(pre_ceiling_peak_dbfs),
        json_num(qstats.crest_factor_db),
        serialize_num_array(&qstats.channel_peaks_dbfs),
        serialize_num_array(&qstats.channel_rms_dbfs),
        qstats.clipped_samples,
        rendered.synth.ceiling_samples,
        rendered.synth.limited_samples,
        rendered.synth.over_0dbfs_samples,
        render_ms,
        warnings_json
    );
    if warnings.is_empty() {
        send_json_ok(stream, &payload)
    } else {
        send_json_ok_with_headers(
            stream,
            &payload,
            &[("X-Sculpt-Warnings", warnings_header.as_str())],
        )
    }
}

fn collision_safe_filename(exports_dir: &Path, base_stem: &str, ext: &str) -> String {
    let first = format!("{base_stem}.{ext}");
    if !exports_dir.join(&first).exists() {
        return first;
    }
    for idx in 1..10_000 {
        let candidate = format!("{base_stem}_{idx:02}.{ext}");
        if !exports_dir.join(&candidate).exists() {
            return candidate;
        }
    }
    first
}

fn build_smart_stem_subject(host_label: &str, donor_label: Option<&str>) -> String {
    let host_stem = sanitize_stem_token(&clean_stem_from_label(host_label), "audio");
    match donor_label {
        Some(dl) => {
            let donor_stem = sanitize_stem_token(&clean_stem_from_label(dl), "donor");
            format!("{host_stem}_x_{donor_stem}")
        }
        None => host_stem,
    }
}

fn preset_tag_already_names_layer(preset_stem: &str, layer_tag: &str) -> bool {
    if !matches!(layer_tag, "body" | "hits" | "dust") {
        return false;
    }
    let p_low = preset_stem.to_ascii_lowercase();
    p_low == layer_tag
        || p_low == format!("{layer_tag}_only")
        || p_low.ends_with(&format!("_{layer_tag}_only"))
        || p_low.ends_with(&format!("_{layer_tag}"))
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
    let json = match validate_http_request_json(body_str, &["base_name", "filename"]) {
        Ok(v) => v,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };

    let depth = match validate_bit_depth_value(json.get("bit_depth"), ExportBitDepth::Pcm24) {
        Ok(d) => d,
        Err(msg) => return send_json_error(stream, 400, "Bad Request", &msg),
    };
    let mode = match validate_mode_value(json.get("mode")) {
        Ok(m) => m.unwrap_or("single"),
        Err(msg) => return send_json_error(stream, 400, "Bad Request", &msg),
    };
    let preset_tag = resolve_export_preset_tag(&json, mode);
    let prepared = match compose_and_sculpt(state, &json) {
        Ok(p) => p,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };

    let requested_base = json
        .get("base_name")
        .or_else(|| json.get("filename"))
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .trim();
    let explicit_stem = if !requested_base.is_empty() {
        let cleaned = sanitize_export_filename(requested_base, mode, depth);
        Some(cleaned.trim_end_matches(".wav").to_string())
    } else {
        None
    };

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
        let Some(res) = synth.synthesize_with_stats_with_options(
            &prepared.sculpted,
            prepared.params.macros.time_stretch,
            SynthesisOptions {
                output_gain_db: prepared.params.output_gain_db,
                bypass_ceiling: prepared.params.bypass_ceiling,
                mask: *mask,
                sub_clean: SubCleanLock {
                    cutoff_hz: prepared.params.psycho.sub_clean_cutoff_hz,
                    strength: prepared.params.effective_sub_lock(),
                },
            },
            None,
        ) else {
            return send_json_error(
                stream,
                500,
                "Internal Server Error",
                "Stem synthesis unexpectedly cancelled",
            );
        };
        let filename = match &explicit_stem {
            Some(base) => {
                collision_safe_filename(&state.exports_dir, &format!("{base}_{layer_name}"), "wav")
            }
            None => build_smart_export_filename(
                &state.exports_dir,
                "",
                &prepared.host_label,
                prepared.donor_label.as_deref(),
                preset_tag,
                *mask,
                depth,
            ),
        };
        let dest = state.exports_dir.join(&filename);
        if let Err(e) = audio_io::save_wav(&dest, &res.audio, depth) {
            return send_json_error(
                stream,
                500,
                "Internal Server Error",
                &format!("Failed writing stem '{filename}': {e}"),
            );
        }
        let qstats = audio_io::measure_quantized_wav_stats(&res.audio, depth);
        let pre_ceiling_peak_dbfs = amp_to_dbfs(res.pre_ceiling_peak);
        let bytes = fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
        let dl_url = format!("/api/exports/{}", percent_encode_component(&filename));
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"layer\":{},\"filename\":{},\"exported_path\":{},\"download_url\":{},\"bytes\":{},\"peak_dbfs\":{},\"rms_dbfs\":{},\"crest_factor_db\":{},\"pre_ceiling_peak_dbfs\":{},\"channel_peaks_dbfs\":{},\"channel_rms_dbfs\":{},\"clipped_samples\":{},\"limited_samples\":{},\"over_0dbfs_samples\":{}}}",
            json_str(layer_name),
            json_str(&filename),
            json_str(&dest.to_string_lossy()),
            json_str(&dl_url),
            bytes,
            json_num(qstats.peak_dbfs),
            json_num(qstats.rms_dbfs),
            json_num(qstats.crest_factor_db),
            json_num(pre_ceiling_peak_dbfs),
            serialize_num_array(&qstats.channel_peaks_dbfs),
            serialize_num_array(&qstats.channel_rms_dbfs),
            qstats.clipped_samples,
            res.limited_samples,
            res.over_0dbfs_samples,
        ));
    }

    let sidecar_stem = match &explicit_stem {
        Some(base) => format!("{base}_patch"),
        None => {
            let subj =
                build_smart_stem_subject(&prepared.host_label, prepared.donor_label.as_deref());
            let p_stem = sanitize_stem_token(preset_tag, "sculpt");
            let d_tag = match depth {
                ExportBitDepth::Pcm16 => "16bit",
                ExportBitDepth::Pcm24 => "24bit",
                ExportBitDepth::Float32 => "32f",
            };
            format!("{subj}_{p_stem}_{d_tag}_stems")
        }
    };
    let sidecar_name = collision_safe_filename(&state.exports_dir, &sidecar_stem, "json");
    let sidecar_path = state.exports_dir.join(&sidecar_name);
    let sidecar_json = build_patch_sidecar_json(
        mode,
        preset_tag,
        depth,
        LayerMask::default(),
        json.get("bypassed"),
        &prepared.params,
        prepared.chimera.as_ref(),
    );
    if let Err(e) = fs::write(&sidecar_path, sidecar_json.as_bytes()) {
        return send_json_error(
            stream,
            500,
            "Internal Server Error",
            &format!("Failed to write stems sidecar JSON: {e}"),
        );
    }
    let sidecar_dl_url = format!("/api/exports/{}", percent_encode_component(&sidecar_name));
    let warnings = combine_warnings(&prepared.range_warnings, &prepared.params);
    if warnings.is_empty() {
        out.push_str(&format!(
            "],\"sidecar_json_path\":{},\"sidecar_download_url\":{}}}",
            json_str(&sidecar_path.to_string_lossy()),
            json_str(&sidecar_dl_url),
        ));
        send_json_ok(stream, &out)
    } else {
        let warning_refs: Vec<&str> = warnings.iter().map(String::as_str).collect();
        let warnings_json = serialize_str_array(&warning_refs);
        let warnings_header = warnings.join(" | ");
        out.push_str(&format!(
            "],\"sidecar_json_path\":{},\"sidecar_download_url\":{},\"warnings\":{}}}",
            json_str(&sidecar_path.to_string_lossy()),
            json_str(&sidecar_dl_url),
            warnings_json,
        ));
        send_json_ok_with_headers(
            stream,
            &out,
            &[("X-Sculpt-Warnings", warnings_header.as_str())],
        )
    }
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn build_store_zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, SculptError> {
    if entries.len() > usize::from(u16::MAX) {
        return Err(SculptError::InvalidParameter(
            "Too many ZIP entries".to_string(),
        ));
    }
    let total_payload: usize = entries.iter().map(|(n, d)| n.len() + d.len()).sum();
    let mut out = Vec::with_capacity(total_payload + entries.len() * 96 + 32);

    struct CentralEntry<'a> {
        name: &'a [u8],
        crc: u32,
        size: u32,
        offset: u32,
    }

    let mut cd_entries = Vec::with_capacity(entries.len());
    for &(name, data) in entries {
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len())
            .map_err(|_| SculptError::InvalidParameter("ZIP filename too long".to_string()))?;
        let size = u32::try_from(data.len())
            .map_err(|_| SculptError::InvalidParameter("ZIP entry exceeds 4 GiB".to_string()))?;
        let offset = u32::try_from(out.len())
            .map_err(|_| SculptError::InvalidParameter("ZIP archive exceeds 4 GiB".to_string()))?;
        let crc = crc32_ieee(data);

        // Local file header (30 bytes + filename)
        out.extend_from_slice(&0x0403_4B50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&0x0800_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0x5421_u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        cd_entries.push(CentralEntry {
            name: name_bytes,
            crc,
            size,
            offset,
        });
    }

    let cd_offset = u32::try_from(out.len())
        .map_err(|_| SculptError::InvalidParameter("ZIP archive exceeds 4 GiB".to_string()))?;
    for entry in &cd_entries {
        let name_len = entry.name.len() as u16;
        // Central directory file header (46 bytes + filename)
        out.extend_from_slice(&0x0201_4B50_u32.to_le_bytes());
        out.extend_from_slice(&((3_u16 << 8) | 20_u16).to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&0x0800_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0x5421_u16.to_le_bytes());
        out.extend_from_slice(&entry.crc.to_le_bytes());
        out.extend_from_slice(&entry.size.to_le_bytes());
        out.extend_from_slice(&entry.size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&(0o100_644_u32 << 16).to_le_bytes());
        out.extend_from_slice(&entry.offset.to_le_bytes());
        out.extend_from_slice(entry.name);
    }

    let cd_size = u32::try_from(out.len())
        .map_err(|_| SculptError::InvalidParameter("ZIP archive exceeds 4 GiB".to_string()))?
        - cd_offset;
    let count = cd_entries.len() as u16;
    // End of central directory record (22 bytes)
    out.extend_from_slice(&0x0605_4B50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());

    Ok(out)
}

fn handle_post_export_stems_zip(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    body: &[u8],
) -> Result<(), SculptError> {
    let body_str = match std::str::from_utf8(body) {
        Ok(s) => s,
        Err(_) => return send_json_error(stream, 400, "Bad Request", "Body is not valid UTF-8"),
    };
    let json = match validate_http_request_json(body_str, &["base_name", "filename"]) {
        Ok(v) => v,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };
    export_stems_zip_from_json(stream, state, &json)
}

fn handle_get_export_stems_zip(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    query: &HashMap<String, String>,
) -> Result<(), SculptError> {
    let mut entries = Vec::new();
    if let Some(host_id) = query.get("host_id").or_else(|| query.get("slot")) {
        entries.push(("host_id".to_string(), JsonValue::String(host_id.clone())));
    }
    if let Some(donor_id) = query.get("donor_id") {
        entries.push(("donor_id".to_string(), JsonValue::String(donor_id.clone())));
    }
    if let Some(mode) = query.get("mode") {
        entries.push(("mode".to_string(), JsonValue::String(mode.clone())));
    }
    if let Some(bit_depth) = query.get("bit_depth") {
        entries.push((
            "bit_depth".to_string(),
            JsonValue::String(bit_depth.clone()),
        ));
    }
    if let Some(preset) = query.get("preset") {
        entries.push(("preset".to_string(), JsonValue::String(preset.clone())));
    }
    if let Some(recipe) = query.get("recipe") {
        entries.push(("recipe".to_string(), JsonValue::String(recipe.clone())));
    }
    if let Some(base_name) = query.get("base_name").or_else(|| query.get("filename")) {
        entries.push((
            "base_name".to_string(),
            JsonValue::String(base_name.clone()),
        ));
    }
    let json = JsonValue::Object(entries);
    export_stems_zip_from_json(stream, state, &json)
}

fn export_stems_zip_from_json(
    stream: &mut TcpStream,
    state: &WorkbenchState,
    json: &JsonValue,
) -> Result<(), SculptError> {
    let depth = match validate_bit_depth_value(json.get("bit_depth"), ExportBitDepth::Pcm24) {
        Ok(d) => d,
        Err(msg) => return send_json_error(stream, 400, "Bad Request", &msg),
    };
    let mode = match validate_mode_value(json.get("mode")) {
        Ok(m) => m.unwrap_or("single"),
        Err(msg) => return send_json_error(stream, 400, "Bad Request", &msg),
    };
    let preset_tag = resolve_export_preset_tag(json, mode);
    let prepared = match compose_and_sculpt(state, json) {
        Ok(p) => p,
        Err((code, reason, msg)) => return send_json_error(stream, code, reason, &msg),
    };

    let requested_base = json
        .get("base_name")
        .or_else(|| json.get("filename"))
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .trim();
    let entry_base = if !requested_base.is_empty() {
        let cleaned = sanitize_export_filename(requested_base, mode, depth);
        cleaned.trim_end_matches(".wav").to_string()
    } else {
        let subj = build_smart_stem_subject(&prepared.host_label, prepared.donor_label.as_deref());
        let p_stem = sanitize_stem_token(preset_tag, "sculpt");
        let d_tag = match depth {
            ExportBitDepth::Pcm16 => "16bit",
            ExportBitDepth::Pcm24 => "24bit",
            ExportBitDepth::Float32 => "32f",
        };
        format!("{subj}_{p_stem}_{d_tag}")
    };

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

    struct ZipStemBlob {
        layer_name: &'static str,
        entry_name: String,
        wav_bytes: Vec<u8>,
        qstats: audio_io::QuantizedStats,
        limited_samples: usize,
        over_0dbfs_samples: usize,
        pre_ceiling_peak_dbfs: f64,
    }

    let mut stem_blobs: Vec<ZipStemBlob> = Vec::with_capacity(3);
    for (layer_name, mask) in layers {
        let Some(res) = synth.synthesize_with_stats_with_options(
            &prepared.sculpted,
            prepared.params.macros.time_stretch,
            SynthesisOptions {
                output_gain_db: prepared.params.output_gain_db,
                bypass_ceiling: prepared.params.bypass_ceiling,
                mask,
                sub_clean: SubCleanLock {
                    cutoff_hz: prepared.params.psycho.sub_clean_cutoff_hz,
                    strength: prepared.params.effective_sub_lock(),
                },
            },
            None,
        ) else {
            return send_json_error(
                stream,
                500,
                "Internal Server Error",
                "Stem synthesis unexpectedly cancelled",
            );
        };
        let wav_bytes = match audio_io::encode_wav_bytes(&res.audio, depth) {
            Ok(b) => b,
            Err(e) => {
                return send_json_error(
                    stream,
                    500,
                    "Internal Server Error",
                    &format!("Failed encoding stem WAV '{layer_name}': {e}"),
                );
            }
        };
        let qstats = audio_io::measure_quantized_wav_stats(&res.audio, depth);
        let pre_ceiling_peak_dbfs = amp_to_dbfs(res.pre_ceiling_peak);
        let entry_name = format!("{entry_base}_{layer_name}.wav");
        stem_blobs.push(ZipStemBlob {
            layer_name,
            entry_name,
            wav_bytes,
            qstats,
            limited_samples: res.limited_samples,
            over_0dbfs_samples: res.over_0dbfs_samples,
            pre_ceiling_peak_dbfs,
        });
    }

    let sidecar_name = format!("{entry_base}_patch.json");
    let sidecar_json = build_patch_sidecar_json(
        mode,
        preset_tag,
        depth,
        LayerMask::default(),
        json.get("bypassed"),
        &prepared.params,
        prepared.chimera.as_ref(),
    );

    let mut zip_entries: Vec<(&str, &[u8])> = Vec::with_capacity(4);
    for blob in &stem_blobs {
        zip_entries.push((blob.entry_name.as_str(), blob.wav_bytes.as_slice()));
    }
    zip_entries.push((sidecar_name.as_str(), sidecar_json.as_bytes()));

    let zip_bytes = match build_store_zip(&zip_entries) {
        Ok(z) => z,
        Err(e) => {
            return send_json_error(
                stream,
                500,
                "Internal Server Error",
                &format!("Failed building stems ZIP archive: {e}"),
            );
        }
    };

    let zip_stem_base = if entry_base.ends_with("_stems") {
        entry_base.clone()
    } else {
        format!("{entry_base}_stems")
    };
    let zip_filename = collision_safe_filename(&state.exports_dir, &zip_stem_base, "zip");
    let zip_path = state.exports_dir.join(&zip_filename);
    if let Err(e) = fs::write(&zip_path, &zip_bytes) {
        return send_json_error(
            stream,
            500,
            "Internal Server Error",
            &format!("Failed writing stems ZIP '{zip_filename}': {e}"),
        );
    }

    let dl_url = format!("/api/exports/{}", percent_encode_component(&zip_filename));
    let mut stems_json = String::from("[");
    for (idx, blob) in stem_blobs.iter().enumerate() {
        if idx > 0 {
            stems_json.push(',');
        }
        stems_json.push_str(&format!(
            "{{\"layer\":{},\"filename\":{},\"bytes\":{},\"peak_dbfs\":{},\"rms_dbfs\":{},\"crest_factor_db\":{},\"pre_ceiling_peak_dbfs\":{},\"channel_peaks_dbfs\":{},\"channel_rms_dbfs\":{},\"clipped_samples\":{},\"limited_samples\":{},\"over_0dbfs_samples\":{}}}",
            json_str(blob.layer_name),
            json_str(&blob.entry_name),
            blob.wav_bytes.len(),
            json_num(blob.qstats.peak_dbfs),
            json_num(blob.qstats.rms_dbfs),
            json_num(blob.qstats.crest_factor_db),
            json_num(blob.pre_ceiling_peak_dbfs),
            serialize_num_array(&blob.qstats.channel_peaks_dbfs),
            serialize_num_array(&blob.qstats.channel_rms_dbfs),
            blob.qstats.clipped_samples,
            blob.limited_samples,
            blob.over_0dbfs_samples,
        ));
    }
    stems_json.push(']');

    let warnings = combine_warnings(&prepared.range_warnings, &prepared.params);
    let warnings_header = warnings.join(" | ");
    let payload = if warnings.is_empty() {
        format!(
            "{{\"filename\":{},\"exported_path\":{},\"download_url\":{},\"bytes\":{},\"bit_depth\":{},\"sidecar_filename\":{},\"stems\":{}}}",
            json_str(&zip_filename),
            json_str(&zip_path.to_string_lossy()),
            json_str(&dl_url),
            zip_bytes.len(),
            json_str(bit_depth_tag(depth)),
            json_str(&sidecar_name),
            stems_json,
        )
    } else {
        let warning_refs: Vec<&str> = warnings.iter().map(String::as_str).collect();
        let warnings_json = serialize_str_array(&warning_refs);
        format!(
            "{{\"filename\":{},\"exported_path\":{},\"download_url\":{},\"bytes\":{},\"bit_depth\":{},\"sidecar_filename\":{},\"stems\":{},\"warnings\":{}}}",
            json_str(&zip_filename),
            json_str(&zip_path.to_string_lossy()),
            json_str(&dl_url),
            zip_bytes.len(),
            json_str(bit_depth_tag(depth)),
            json_str(&sidecar_name),
            stems_json,
            warnings_json,
        )
    };
    let mut headers = vec![("X-Stems-Telemetry-Json", stems_json.as_str())];
    if !warnings.is_empty() {
        headers.push(("X-Sculpt-Warnings", warnings_header.as_str()));
    }
    send_json_ok_with_headers(stream, &payload, &headers)
}

struct PreparedSculpt {
    sculpted: SoundAnatomy,
    params: SculptParams,
    chimera: Option<ChimeraParams>,
    host_dry: AudioBuffer,
    host_label: String,
    donor_label: Option<String>,
    input_sub_lr_corr: f64,
    range_warnings: Vec<String>,
}

struct RenderOutput {
    synth: SynthesizeResult,
    sculpted: SoundAnatomy,
    params: SculptParams,
    chimera: Option<ChimeraParams>,
    host_dry: AudioBuffer,
    host_label: String,
    donor_label: Option<String>,
    input_sub_lr_corr: f64,
    range_warnings: Vec<String>,
}

fn check_param_range_warn(name: &str, val: f64, extreme: bool, warnings: &mut Vec<String>) {
    let Some(r) = find_param_range(name, extreme) else {
        return;
    };
    if !val.is_finite() || val < r.min || val > r.max {
        let clamped = if val.is_finite() {
            val.clamp(r.min, r.max)
        } else {
            r.min
        };
        let mode_hint = if extreme {
            "extreme bounds"
        } else if find_param_range(name, true)
            .is_some_and(|r_ext| r_ext.min == r.min && r_ext.max == r.max)
        {
            "fixed bounds"
        } else {
            "nominal bounds without extreme_physics"
        };
        warnings.push(format!(
            "{name} value {val} exceeds {mode_hint} [{} .. {}]; clamping to {clamped}",
            r.min, r.max
        ));
    }
}

fn collect_preclamp_range_warnings(
    params: &SculptParams,
    chimera: Option<&ChimeraParams>,
) -> Vec<String> {
    let mut warnings = Vec::new();
    let ext = params.extreme_physics;
    let m = &params.macros;
    let n = &params.nonlinear;
    let y = &params.psycho;

    let scalar_checks: [(&str, f64); 27] = [
        ("pitch_shift_erb", m.pitch_shift_erb),
        ("pitch_shift_semitones", m.pitch_shift_semitones),
        ("dispersion_stretch", m.dispersion_stretch),
        ("time_stretch", m.time_stretch),
        ("tone_body_tilt", m.tone_body_tilt),
        ("micro_drift_scale", m.micro_drift_scale),
        ("hit_punch", m.hit_punch),
        ("tonal_mix", m.tonal_mix),
        ("dust_mix", m.dust_mix),
        ("squeeze_amount", n.squeeze_amount),
        ("squeeze_ratio", n.squeeze_ratio),
        ("warmth_drive", n.warmth_drive),
        ("warmth_asymmetry", n.warmth_asymmetry),
        ("fracture_steps", n.fracture_steps),
        ("transient_duck_tonal", n.transient_duck_tonal),
        ("tonal_excite_dust", n.tonal_excite_dust),
        ("tonal_nonlinear", n.tonal_nonlinear),
        ("transient_nonlinear", n.transient_nonlinear),
        ("dust_nonlinear", n.dust_nonlinear),
        ("duck_dust", n.duck_dust),
        ("duck_release_ms", n.duck_release_ms),
        ("dissonance_gravity", y.dissonance_gravity),
        ("roughness_boost", y.roughness_boost),
        ("sub_clean_cutoff_hz", y.sub_clean_cutoff_hz),
        ("sub_clean_strength", y.sub_clean_strength),
        ("missing_fundamental", y.missing_fundamental),
        ("output_gain_db", params.output_gain_db),
    ];
    for (name, val) in scalar_checks {
        check_param_range_warn(name, val, ext, &mut warnings);
    }

    let opt_checks: [(&str, Option<f64>); 6] = [
        ("body_squeeze", n.body_squeeze),
        ("hits_squeeze", n.hits_squeeze),
        ("dust_squeeze", n.dust_squeeze),
        ("body_warmth", n.body_warmth),
        ("hits_warmth", n.hits_warmth),
        ("dust_warmth", n.dust_warmth),
    ];
    for (name, maybe_val) in opt_checks {
        if let Some(val) = maybe_val {
            check_param_range_warn(name, val, ext, &mut warnings);
        }
    }

    if let Some(c) = chimera {
        for (name, val) in [
            ("body_from_donor", c.body_from_donor),
            ("drift_from_donor", c.drift_from_donor),
            ("transients_from_donor", c.transients_from_donor),
            ("dust_from_donor", c.dust_from_donor),
        ] {
            if !val.is_finite() || !(0.0..=1.0).contains(&val) {
                let clamped = if val.is_finite() {
                    val.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                warnings.push(format!(
                    "{name} value {val} exceeds fixed bounds [{} .. {}]; clamping to {clamped}",
                    0.0, 1.0
                ));
            }
        }
    }

    warnings
}

fn combine_warnings(range_warnings: &[String], params: &SculptParams) -> Vec<String> {
    let mut all = range_warnings.to_vec();
    for w in collect_sculpt_warnings(params) {
        all.push(w.to_string());
    }
    all
}

fn compose_and_sculpt(
    state: &WorkbenchState,
    json: &JsonValue,
) -> Result<PreparedSculpt, (u16, &'static str, String)> {
    let mode_opt =
        validate_mode_value(json.get("mode")).map_err(|msg| (400, "Bad Request", msg))?;
    let explicit_single = mode_opt == Some("single");
    let explicit_chimera = mode_opt == Some("chimera");
    let host_id = json
        .get("host_id")
        .or_else(|| json.get("slot"))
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

    let has_wrapped_params = json
        .get("params")
        .is_some_and(|v| !matches!(v, JsonValue::Null));
    let has_flat_params = has_flat_sculpt_keys(json);
    let has_params = has_wrapped_params || has_flat_params;
    let has_chimera = json
        .get("chimera")
        .is_some_and(|v| !matches!(v, JsonValue::Null));
    let mut sculpt_params = SculptParams::default();
    let mut chimera_base: Option<ChimeraParams> = None;

    let recipe_name = json
        .get("recipe")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let preset_name = json
        .get("preset")
        .and_then(JsonValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if !has_params && !has_chimera && recipe_name.is_none() && preset_name.is_none() {
        let active_patch_json = state
            .active_patch
            .lock()
            .map_err(|_| {
                (
                    500,
                    "Internal Server Error",
                    "Patch lock poisoned".to_string(),
                )
            })?
            .clone();
        if let Some(patch_str) = active_patch_json {
            if let Ok((p, c)) = parse_sculpt_patch_json(&patch_str) {
                sculpt_params = p;
                if !explicit_single {
                    chimera_base = c;
                }
            }
        }
    } else if !explicit_single {
        if let Some(r_name) = recipe_name {
            if let Some(rec) = find_chimera_recipe(r_name) {
                sculpt_params = rec.params;
                chimera_base = Some(rec.chimera);
            } else if !has_params
                || !(r_name.eq_ignore_ascii_case("single")
                    || r_name.eq_ignore_ascii_case("chimera"))
            {
                return Err((
                    400,
                    "Bad Request",
                    format!("Unknown chimera recipe '{r_name}'"),
                ));
            }
        } else if let Some(p_name) = preset_name {
            let is_placeholder =
                p_name.eq_ignore_ascii_case("single") || p_name.eq_ignore_ascii_case("chimera");
            if is_placeholder && has_params {
                // Legacy UI mode placeholder when explicit params are provided.
            } else if let Some(p) = find_preset(p_name) {
                sculpt_params = p.params;
            } else if let Some(rec) = find_chimera_recipe(p_name) {
                sculpt_params = rec.params;
                chimera_base = Some(rec.chimera);
            } else if !has_params || !is_placeholder {
                return Err((400, "Bad Request", format!("Unknown preset '{p_name}'")));
            }
        }
    } else if let Some(p_name) = preset_name {
        let is_placeholder =
            p_name.eq_ignore_ascii_case("single") || p_name.eq_ignore_ascii_case("chimera");
        if is_placeholder && has_params {
            // Legacy UI mode placeholder when explicit params are provided.
        } else if let Some(p) = find_preset(p_name) {
            sculpt_params = p.params;
        } else if (!has_params || !is_placeholder) && find_chimera_recipe(p_name).is_none() {
            return Err((400, "Bad Request", format!("Unknown preset '{p_name}'")));
        }
    }

    if explicit_single {
        chimera_base = None;
    }

    let mut merge_warnings = Vec::new();
    if has_flat_params {
        if let JsonValue::Object(entries) = json {
            let flat_entries: Vec<(String, JsonValue)> = entries
                .iter()
                .filter(|(k, v)| {
                    SCULPT_TOP_KEYS.contains(&k.as_str()) && !matches!(v, JsonValue::Null)
                })
                .cloned()
                .collect();
            let flat_json = serialize_json_value(&JsonValue::Object(flat_entries));
            let (merged, w) =
                validate_and_merge_sculpt_params_json_with_warnings(&sculpt_params, &flat_json)
                    .map_err(|e| (400, "Bad Request", e.to_string()))?;
            sculpt_params = merged;
            merge_warnings.extend(w);
        }
    }
    if let Some(params_val) = json.get("params") {
        if !matches!(params_val, JsonValue::Null) {
            let params_json = serialize_json_value(params_val);
            let (merged, w) =
                validate_and_merge_sculpt_params_json_with_warnings(&sculpt_params, &params_json)
                    .map_err(|e| (400, "Bad Request", e.to_string()))?;
            sculpt_params = merged;
            merge_warnings.extend(w);
        }
    }

    let validated_chimera_req = if let Some(c_val) = json
        .get("chimera")
        .filter(|v| !matches!(v, JsonValue::Null))
    {
        let chimera_json = serialize_json_value(c_val);
        Some(
            validate_and_merge_chimera_json(
                chimera_base.as_ref(),
                sculpt_params.extreme_physics,
                &chimera_json,
            )
            .map_err(|e| (400, "Bad Request", e.to_string()))?,
        )
    } else {
        None
    };

    let mut bp_chimera = false;
    if let Some(bp) = json
        .get("bypassed")
        .filter(|v| !matches!(v, JsonValue::Null))
    {
        if bp.get("macros").and_then(JsonValue::as_bool) == Some(true) {
            let keep_sub_lock = sculpt_params.macros.sub_lock;
            let keep_blend_clash = sculpt_params.macros.blend_clash;
            sculpt_params.macros = MacroControls {
                sub_lock: keep_sub_lock,
                blend_clash: keep_blend_clash,
                ..MacroControls::default()
            };
        }
        if bp.get("nonlinear").and_then(JsonValue::as_bool) == Some(true) {
            sculpt_params.nonlinear = NonlinearParams::default();
        }
        if bp.get("psycho").and_then(JsonValue::as_bool) == Some(true) {
            sculpt_params.psycho.dissonance_gravity = 0.0;
            sculpt_params.psycho.roughness_boost = 0.0;
            sculpt_params.psycho.missing_fundamental = 0.0;
            sculpt_params.macros.blend_clash = 0.0;
        }
        if bp.get("output").and_then(JsonValue::as_bool) == Some(true) {
            sculpt_params.output_gain_db = 0.0;
            sculpt_params.bypass_ceiling = false;
        }
        bp_chimera = bp.get("chimera").and_then(JsonValue::as_bool) == Some(true);
    }

    let want_chimera =
        !explicit_single && (explicit_chimera || chimera_base.is_some() || has_chimera);
    let mut chimera_candidate = if want_chimera {
        let mut cp = if bp_chimera {
            ChimeraParams {
                extreme_physics: sculpt_params.extreme_physics,
                ..ChimeraParams::default()
            }
        } else if let Some(cp) = validated_chimera_req {
            cp
        } else {
            chimera_base.unwrap_or_else(|| ChimeraParams {
                extreme_physics: sculpt_params.extreme_physics,
                ..ChimeraParams::default()
            })
        };
        cp.extreme_physics = cp.extreme_physics || sculpt_params.extreme_physics;
        Some(cp)
    } else {
        None
    };

    let mut range_warnings = merge_warnings;
    range_warnings.extend(collect_preclamp_range_warnings(
        &sculpt_params,
        chimera_candidate.as_ref(),
    ));

    clamp_sculpt_params(&mut sculpt_params);
    if let Some(cp) = &mut chimera_candidate {
        for f in [
            &mut cp.body_from_donor,
            &mut cp.drift_from_donor,
            &mut cp.transients_from_donor,
            &mut cp.dust_from_donor,
        ] {
            *f = if f.is_finite() {
                f.clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
    }

    let (host_anatomy, host_dry, host_label, donor_info) = {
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
        let donor = if want_chimera {
            Some(
                guard
                    .get(donor_id)
                    .map(|s| (s.anatomy.clone(), s.path.clone()))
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

    let active_cutoff = if sculpt_params.psycho.sub_clean_cutoff_hz.is_finite()
        && sculpt_params.psycho.sub_clean_cutoff_hz > 0.0
    {
        sculpt_params.psycho.sub_clean_cutoff_hz
    } else {
        100.0
    };
    let raw_in_sub_lr = compute_sub_lr_correlation(&host_anatomy, active_cutoff);
    let input_sub_lr_corr = if raw_in_sub_lr.is_finite() {
        raw_in_sub_lr.clamp(-1.0, 1.0)
    } else {
        1.0
    };

    let (base_anatomy, chimera_used, donor_label) = if let Some((donor, d_label)) = donor_info {
        let chimera_params = chimera_candidate.unwrap_or_else(|| ChimeraParams {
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
        (composed, Some(chimera_params), Some(d_label))
    } else {
        (host_anatomy, None, None)
    };

    let sculpted = UnifiedAnatomyOperator::new().apply(&base_anatomy, &sculpt_params);
    Ok(PreparedSculpt {
        sculpted,
        params: sculpt_params,
        chimera: chimera_used,
        host_dry,
        host_label,
        donor_label,
        input_sub_lr_corr,
        range_warnings,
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
        .synthesize_with_stats_with_options(
            &prepared.sculpted,
            prepared.params.macros.time_stretch,
            SynthesisOptions {
                output_gain_db: prepared.params.output_gain_db,
                bypass_ceiling: prepared.params.bypass_ceiling,
                mask,
                sub_clean: SubCleanLock {
                    cutoff_hz: prepared.params.psycho.sub_clean_cutoff_hz,
                    strength: prepared.params.effective_sub_lock(),
                },
            },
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
        donor_label: prepared.donor_label,
        input_sub_lr_corr: prepared.input_sub_lr_corr,
        range_warnings: prepared.range_warnings,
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

fn balance_lineage_parens(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut keep = vec![true; chars.len()];
    let mut open_stack: Vec<usize> = Vec::new();
    for (idx, &ch) in chars.iter().enumerate() {
        match ch {
            '(' => open_stack.push(idx),
            ')' => {
                if open_stack.pop().is_none() {
                    keep[idx] = false;
                }
            }
            _ => {}
        }
    }
    for open_idx in open_stack {
        keep[open_idx] = false;
    }
    chars
        .into_iter()
        .zip(keep)
        .filter_map(|(ch, k)| k.then_some(ch))
        .collect()
}

fn split_depth0_arrows(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut iter = s.char_indices().peekable();
    while let Some((idx, ch)) = iter.next() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ' ' if depth == 0 && s[idx..].starts_with(" -> ") => {
                parts.push(&s[start..idx]);
                start = idx + 4;
                iter.next();
                iter.next();
                iter.next();
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts
}

fn strip_matched_outer_parens(mut s: &str) -> &str {
    loop {
        let trimmed = s.trim();
        if !(trimmed.starts_with('(') && trimmed.ends_with(')')) {
            return trimmed;
        }
        let mut depth = 0usize;
        let mut matched_end = false;
        for (idx, ch) in trimmed.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        matched_end = idx + ch.len_utf8() == trimmed.len();
                        break;
                    }
                }
                _ => {}
            }
        }
        if matched_end {
            s = &trimmed[1..trimmed.len() - 1];
        } else {
            return trimmed;
        }
    }
}

fn find_depth0_dual_join(s: &str) -> Option<(&str, &str, &str)> {
    let mut depth = 0usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => {
                let rest = &s[idx..];
                for sep in [" x ", " × ", " + "] {
                    if rest.starts_with(sep) {
                        let left = s[..idx].trim();
                        let right = s[idx + sep.len()..].trim();
                        if !left.is_empty() && !right.is_empty() {
                            return Some((left, sep, right));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn clean_truncated_lineage_prefix(prefix_raw: &str) -> &str {
    let mut open_stack: Vec<usize> = Vec::new();
    for (idx, ch) in prefix_raw.char_indices() {
        match ch {
            '(' => open_stack.push(idx),
            ')' => {
                open_stack.pop();
            }
            _ => {}
        }
    }
    for open_idx in open_stack {
        let before = prefix_raw[..open_idx].trim_end_matches([' ', '(', '#', '-', '>']);
        if !before.is_empty() {
            return before;
        }
    }
    prefix_raw.trim_end_matches([' ', '(', '#', '-', '>'])
}

fn abbreviate_branch(branch: &str, max_len: usize) -> String {
    let clean = strip_matched_outer_parens(branch);
    let clean = if clean.is_empty() {
        branch.trim()
    } else {
        clean
    };
    if clean.chars().count() <= max_len {
        return balance_lineage_parens(clean);
    }
    if max_len == 0 {
        return String::new();
    }
    if max_len == 1 {
        return "…".to_string();
    }
    let prefix_raw: String = clean.chars().take(max_len - 1).collect();
    let trimmed = clean_truncated_lineage_prefix(&prefix_raw);
    let prefix = if trimmed.is_empty() {
        prefix_raw.as_str()
    } else {
        trimmed
    };
    balance_lineage_parens(&format!("{prefix}…"))
}

fn abbreviate_branch_tail(branch: &str, max_len: usize) -> String {
    let clean = strip_matched_outer_parens(branch);
    let clean = if clean.is_empty() {
        branch.trim()
    } else {
        clean
    };
    if clean.chars().count() <= max_len {
        return balance_lineage_parens(clean);
    }
    if max_len == 0 {
        return String::new();
    }
    if max_len == 1 {
        return "…".to_string();
    }
    let hops = split_depth0_arrows(clean);
    if hops.len() <= 1 {
        return abbreviate_branch(clean, max_len);
    }
    for start in 1..hops.len() {
        let suffix = hops[start..]
            .iter()
            .map(|h| h.trim())
            .collect::<Vec<_>>()
            .join(" -> ");
        let candidate = format!("…-> {suffix}");
        if candidate.chars().count() <= max_len {
            return balance_lineage_parens(&candidate);
        }
    }
    let last_hop = hops.last().map(|h| h.trim()).unwrap_or(clean);
    let tight_candidate = format!("…{last_hop}");
    if tight_candidate.chars().count() <= max_len {
        return balance_lineage_parens(&tight_candidate);
    }
    if max_len >= 3 {
        let prefix_raw: String = last_hop.chars().take(max_len - 2).collect();
        let trimmed = clean_truncated_lineage_prefix(&prefix_raw);
        let prefix = if trimmed.is_empty() {
            prefix_raw.as_str()
        } else {
            trimmed
        };
        balance_lineage_parens(&format!("…{prefix}…"))
    } else {
        let prefix_raw: String = last_hop.chars().take(max_len - 1).collect();
        let trimmed = clean_truncated_lineage_prefix(&prefix_raw);
        let prefix = if trimmed.is_empty() {
            prefix_raw.as_str()
        } else {
            trimmed
        };
        balance_lineage_parens(&format!("…{prefix}"))
    }
}

/// Bounds a bounce or chimera lineage string to at most `max_chars` characters while keeping
/// parentheses balanced and avoiding truncated pass-count suffixes.
#[doc(hidden)]
pub fn bound_lineage(raw: &str, max_chars: usize) -> String {
    if raw.chars().count() <= max_chars {
        return raw.to_string();
    }
    let depth0_parts = split_depth0_arrows(raw);
    let merge_expr = depth0_parts[0].trim();
    let tail_hops = &depth0_parts[1..];
    let can_parse_dual =
        !tail_hops.is_empty() || (merge_expr.starts_with('(') && merge_expr.ends_with(')'));
    if can_parse_dual {
        let merge_inner = strip_matched_outer_parens(merge_expr);
        if let Some((left_branch, sep, right_branch)) = find_depth0_dual_join(merge_inner) {
            let sep_chars = sep.chars().count();
            let left_clean = strip_matched_outer_parens(left_branch);
            let right_clean = strip_matched_outer_parens(right_branch);
            let left_clean_len = left_clean.chars().count().max(1);
            let right_clean_len = right_clean.chars().count().max(1);
            let min_parents_total = left_clean_len.min(5) + right_clean_len.min(5);

            let format_dual = |remaining: usize, tail_str: Option<&str>| -> String {
                let half = remaining / 2;
                let (left_budget, right_budget) = if left_clean_len <= half {
                    (left_clean_len, remaining.saturating_sub(left_clean_len))
                } else if right_clean_len <= remaining.saturating_sub(half) {
                    (remaining.saturating_sub(right_clean_len), right_clean_len)
                } else {
                    (remaining - half, half)
                };
                let left_hops = split_depth0_arrows(left_clean);
                let right_hops = split_depth0_arrows(right_clean);
                let prefix_len = left_budget.min(right_budget).saturating_sub(1).clamp(4, 12);
                let left_chars: Vec<char> = left_clean.chars().collect();
                let right_chars: Vec<char> = right_clean.chars().collect();
                let colliding_prefix = left_chars.len() >= prefix_len
                    && right_chars.len() >= prefix_len
                    && left_chars[..prefix_len] == right_chars[..prefix_len];
                let shares_root = left_hops[0].trim() == right_hops[0].trim() || colliding_prefix;

                let left_short = if shares_root && left_hops.len() > 1 {
                    abbreviate_branch_tail(left_branch, left_budget)
                } else {
                    abbreviate_branch(left_branch, left_budget)
                };
                let right_short = if shares_root && right_hops.len() > 1 {
                    abbreviate_branch_tail(right_branch, right_budget)
                } else {
                    abbreviate_branch(right_branch, right_budget)
                };
                let raw_out = match tail_str {
                    Some(tail) => format!("({left_short}{sep}{right_short}) -> {tail}"),
                    None => format!("({left_short}{sep}{right_short})"),
                };
                balance_lineage_parens(&raw_out)
            };

            if tail_hops.is_empty() {
                let overhead = 2 + sep_chars;
                if max_chars >= overhead + min_parents_total {
                    return format_dual(max_chars - overhead, None);
                }
            } else {
                let mut best_tail: Option<String> = None;
                for start_idx in 0..tail_hops.len() {
                    let candidate_tail = tail_hops[start_idx..].join(" -> ");
                    let overhead = 2 + sep_chars + 4 + candidate_tail.chars().count();
                    if max_chars >= overhead + min_parents_total {
                        best_tail = Some(candidate_tail);
                        break;
                    }
                }
                if let Some(tail) = best_tail {
                    let overhead = 2 + sep_chars + 4 + tail.chars().count();
                    return format_dual(max_chars - overhead, Some(&tail));
                }
            }
        }
    }

    let hops: Vec<&str> = raw.split(" -> ").collect();
    if hops.len() > 1 {
        let prefix = "… -> ";
        let prefix_len = prefix.chars().count();
        let mut kept: Vec<&str> = Vec::new();
        let mut used = prefix_len;
        for &hop in hops.iter().rev() {
            let hop_len = hop.chars().count();
            let extra = if kept.is_empty() {
                hop_len
            } else {
                hop_len + 4
            };
            if used + extra <= max_chars {
                kept.push(hop);
                used += extra;
            } else {
                break;
            }
        }
        if !kept.is_empty() {
            kept.reverse();
            return balance_lineage_parens(&format!("{prefix}{}", kept.join(" -> ")));
        }
    }
    let tail_budget = max_chars.saturating_sub(1);
    let chars: Vec<char> = raw.chars().collect();
    if chars.len() > tail_budget {
        let tail: String = chars[chars.len() - tail_budget..].iter().collect();
        return balance_lineage_parens(&format!("…{tail}"));
    }
    balance_lineage_parens(raw)
}

fn build_smart_export_filename(
    exports_dir: &Path,
    raw: &str,
    host_label: &str,
    donor_label: Option<&str>,
    preset_tag: &str,
    mask: LayerMask,
    depth: ExportBitDepth,
) -> String {
    if raw.trim().is_empty() {
        let host_stem = sanitize_stem_token(&clean_stem_from_label(host_label), "audio");
        let subject_stem = match donor_label {
            Some(dl) => {
                let donor_stem = sanitize_stem_token(&clean_stem_from_label(dl), "donor");
                format!("{host_stem}_x_{donor_stem}")
            }
            None => host_stem,
        };
        let preset_stem = sanitize_stem_token(preset_tag, "sculpt");
        let mask_tag = match (mask.tonal, mask.transients, mask.dust) {
            (true, true, true) => None,
            (true, false, false) => Some("body"),
            (false, true, false) => Some("hits"),
            (false, false, true) => Some("dust"),
            (true, true, false) => Some("body_hits"),
            (true, false, true) => Some("body_dust"),
            (false, true, true) => Some("hits_dust"),
            (false, false, false) => Some("muted"),
        }
        .filter(|mt| !preset_tag_already_names_layer(&preset_stem, mt));
        let depth_tag = match depth {
            ExportBitDepth::Pcm16 => "16bit",
            ExportBitDepth::Pcm24 => "24bit",
            ExportBitDepth::Float32 => "32f",
        };
        let base = match mask_tag {
            Some(mt) => format!("{subject_stem}_{preset_stem}_{mt}_{depth_tag}"),
            None => format!("{subject_stem}_{preset_stem}_{depth_tag}"),
        };
        return collision_safe_filename(exports_dir, &base, "wav");
    }
    let cleaned = sanitize_export_filename(raw, preset_tag, depth);
    let stem = cleaned.strip_suffix(".wav").unwrap_or(&cleaned);
    collision_safe_filename(exports_dir, stem, "wav")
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
    } else {
        let lower = clean.to_ascii_lowercase();
        if lower.ends_with(".wav") {
            clean[..clean.len() - 4].trim().to_string()
        } else if lower.ends_with(".json") {
            clean[..clean.len() - 5].trim().to_string()
        } else {
            clean
        }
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
    mask: LayerMask,
    bypassed_val: Option<&JsonValue>,
    params: &SculptParams,
    chimera: Option<&ChimeraParams>,
) -> String {
    let chimera_json = chimera
        .map(serialize_chimera_params)
        .unwrap_or_else(|| "null".to_string());
    let b_flag = |k: &str| {
        bypassed_val
            .and_then(|b| b.get(k))
            .and_then(JsonValue::as_bool)
            .unwrap_or(false)
    };
    let bypassed_json = format!(
        "{{\"macros\":{},\"nonlinear\":{},\"psycho\":{},\"chimera\":{},\"output\":{}}}",
        b_flag("macros"),
        b_flag("nonlinear"),
        b_flag("psycho"),
        b_flag("chimera"),
        b_flag("output"),
    );
    let mask_json = format!(
        "{{\"tonal\":{},\"transients\":{},\"dust\":{}}}",
        mask.tonal, mask.transients, mask.dust
    );
    format!(
        "{{\"schema_version\":1,\"mode\":{},\"preset\":{},\"bit_depth\":{},\"layer_mask\":{},\"bypassed\":{},\"params\":{},\"chimera\":{}}}",
        json_str(mode),
        json_str(preset),
        json_str(bit_depth_tag(depth)),
        mask_json,
        bypassed_json,
        serialize_sculpt_params(params),
        chimera_json
    )
}

fn serialize_layer_histograms(lh: &LayerHistograms) -> String {
    format!(
        "{{\"tonal\":{},\"transients\":{},\"dust\":{}}}",
        serialize_num_array(&lh.tonal),
        serialize_num_array(&lh.transients),
        serialize_num_array(&lh.dust)
    )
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

fn serialize_per_channel_metrics(per_channel: &[ChannelSlotMetrics]) -> String {
    let mut out = String::from("[");
    for (idx, c) in per_channel.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"channel\":{},\"rms\":{},\"peak\":{},\"rms_dbfs\":{},\"peak_dbfs\":{},\"crest_factor_db\":{}}}",
            c.channel,
            json_num(c.rms),
            json_num(c.peak),
            json_num(c.rms_dbfs),
            json_num(c.peak_dbfs),
            json_num(c.crest_factor_db),
        ));
    }
    out.push(']');
    out
}

fn serialize_slot_response(slot: &CachedSlot, undo_depth: usize) -> String {
    let band_center_hz = serialize_num_array(&slot.anatomy.grid.band_center_hz);
    let band_center_erb = serialize_num_array(&slot.anatomy.grid.band_center_erb);
    let band_bandwidth_hz = serialize_num_array(&slot.anatomy.grid.band_bandwidth_hz);
    let tonal_tracks = slot.anatomy.tonal.tracks.len();
    let transient_events = slot.anatomy.transients.events.len();

    let mut out = String::from("{\"schema_version\":1,");
    out.push_str(&format!("\"id\":{},", json_str(&slot.id)));
    out.push_str(&format!("\"path\":{},", json_str(&slot.path)));
    match &slot.cli_path {
        Some(cp) => out.push_str(&format!("\"cli_path\":{},", json_str(cp))),
        None => out.push_str("\"cli_path\":null,"),
    }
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
    out.push_str(&format!(
        "\"identity_null_db\":{},",
        json_num(slot.identity_null_db)
    ));
    out.push_str(&format!(
        "\"tonal_plus_transient_capture_db\":{},",
        json_num(slot.tonal_plus_transient_capture_db)
    ));
    match &slot.lineage {
        Some(l) => out.push_str(&format!("\"lineage\":{},", json_str(l))),
        None => out.push_str("\"lineage\":null,"),
    }
    match &slot.bounced_from {
        Some(bf) => out.push_str(&format!("\"bounced_from\":{},", json_str(bf))),
        None => out.push_str("\"bounced_from\":null,"),
    }
    out.push_str(&format!("\"can_undo\":{},", undo_depth > 0));
    out.push_str(&format!("\"undo_depth\":{},", undo_depth));
    out.push_str(&format!("\"tonal_tracks\":{tonal_tracks},"));
    out.push_str(&format!(
        "\"partial_point_count\":{},",
        slot.partial_point_count
    ));
    out.push_str(&format!(
        "\"significant_partial_count\":{},",
        slot.profile.significant_partial_count
    ));
    out.push_str(&format!("\"transient_events\":{transient_events},"));
    out.push_str(&format!("\"dust_rms\":{},", json_num(slot.dust_rms)));
    out.push_str(&format!("\"fft_size\":{},", slot.anatomy.grid.fft_size));
    out.push_str(&format!("\"hop_size\":{},", slot.anatomy.grid.hop_size));
    out.push_str("\"band_center_hz\":");
    out.push_str(&band_center_hz);
    out.push_str(",\"band_center_erb\":");
    out.push_str(&band_center_erb);
    out.push_str(",\"band_bandwidth_hz\":");
    out.push_str(&band_bandwidth_hz);
    out.push_str(",\"band_lr_correlation\":");
    out.push_str(&serialize_num_array(&slot.band_lr_correlation));
    out.push_str(",\"band_lr_energy_weights\":");
    out.push_str(&serialize_num_array(&slot.band_lr_energy_weights));
    out.push_str(",\"energy_estimator\":\"time_domain_pcm\"");
    out.push_str(",\"layer_energies\":");
    out.push_str(&serialize_num_array(&slot.layer_energies));
    out.push_str(",\"layer_percentages\":");
    out.push_str(&serialize_num_array(&slot.layer_percentages));
    out.push_str(",\"parseval_layer_energies\":");
    out.push_str(&serialize_num_array(&slot.parseval_layer_energies));
    out.push_str(",\"parseval_layer_percentages\":");
    out.push_str(&serialize_num_array(&slot.parseval_layer_percentages));
    out.push_str(",\"per_channel\":");
    out.push_str(&serialize_per_channel_metrics(&slot.per_channel));
    out.push_str(&format!(
        ",\"anatomy\":{{\"fft_size\":{},\"hop_size\":{},\"num_bands\":{},\"num_frames\":{},\"partial_count\":{},\"tonal_track_count\":{},\"partial_point_count\":{},\"significant_partial_count\":{},\"transient_count\":{},\"transient_event_count\":{},\"dust_rms\":{},\"band_center_hz\":{},\"band_center_erb\":{},\"band_bandwidth_hz\":{}}}",
        slot.anatomy.grid.fft_size,
        slot.anatomy.grid.hop_size,
        slot.anatomy.grid.num_bands,
        slot.anatomy.dust.num_frames,
        tonal_tracks,
        tonal_tracks,
        slot.partial_point_count,
        slot.profile.significant_partial_count,
        transient_events,
        transient_events,
        json_num(slot.dust_rms),
        band_center_hz,
        band_center_erb,
        band_bandwidth_hz,
    ));
    out.push_str(",\"layer_histograms\":");
    out.push_str(&serialize_layer_histograms(&slot.layer_histograms));
    out.push_str(",\"ir_band_energy_histogram\":");
    out.push_str(&serialize_num_array(&slot.ir_band_energy_histogram));
    out.push_str(",\"ir_layer_histograms\":");
    out.push_str(&serialize_layer_histograms(&slot.ir_layer_histograms));
    out.push_str(",\"ir_profile\":");
    out.push_str(&serialize_profile(&slot.ir_profile));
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
        "\"mean_centroid_hz\":{},",
        json_num(p.mean_centroid_hz)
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
    out.push_str("\"sub_cutoff_hz\":100,");
    out.push_str(&format!(
        "\"spectral_spread_erb\":{},",
        json_num(p.spectral_spread_erb)
    ));
    out.push_str(&format!(
        "\"significant_partial_count\":{},",
        p.significant_partial_count
    ));
    out.push_str(&format!(
        "\"sub_lr_correlation\":{},",
        json_num(p.sub_lr_correlation)
    ));
    out.push_str("\"band_energy_histogram\":");
    out.push_str(&serialize_num_array(&p.band_energy_histogram));
    out.push_str(",\"band_loudness_histogram\":");
    out.push_str(&serialize_num_array(&p.band_loudness_histogram));
    out.push('}');
    out
}

fn serialize_sculpt_params(p: &SculptParams) -> String {
    format_canonical_sculpt_params_json(p)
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
    send_json_ok_with_headers(stream, json, &[])
}

fn send_json_ok_with_headers(
    stream: &mut TcpStream,
    json: &str,
    extra_headers: &[(&str, &str)],
) -> Result<(), SculptError> {
    let mut headers = Vec::with_capacity(1 + extra_headers.len());
    headers.push(("Cache-Control", "no-store"));
    headers.extend_from_slice(extra_headers);
    send_response(
        stream,
        200,
        "OK",
        "application/json; charset=utf-8",
        json.as_bytes(),
        &headers,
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

struct HttpHead<'a> {
    code: u16,
    reason: &'a str,
    content_type: &'a str,
    content_len: usize,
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
    send_response_len(
        stream,
        HttpHead {
            code,
            reason,
            content_type,
            content_len: body.len(),
        },
        body,
        extra_headers,
        send_body,
    )
}

fn send_response_len(
    stream: &mut TcpStream,
    meta: HttpHead<'_>,
    body: &[u8],
    extra_headers: &[(&str, &str)],
    send_body: bool,
) -> Result<(), SculptError> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, DELETE, HEAD, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nAccess-Control-Expose-Headers: {EXPOSE_HEADERS}\r\nConnection: close\r\n",
        meta.code, meta.reason, meta.content_type, meta.content_len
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

/// Percent-encodes a single URL path component according to RFC 3986 unreserved characters.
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

/// Percent-decodes a URL path or query string component as UTF-8.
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

    #[cfg(test)]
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

fn serialize_json_value(val: &JsonValue) -> String {
    match val {
        JsonValue::Null => "null".to_string(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Number(n) => {
            if n.is_finite() {
                format!("{n}")
            } else {
                "null".to_string()
            }
        }
        JsonValue::String(s) => json_str(s),
        JsonValue::Array(items) => {
            let inner: Vec<String> = items.iter().map(serialize_json_value).collect();
            format!("[{}]", inner.join(","))
        }
        JsonValue::Object(entries) => {
            let inner: Vec<String> = entries
                .iter()
                .map(|(k, v)| format!("{}:{}", json_str(k), serialize_json_value(v)))
                .collect();
            format!("{{{}}}", inner.join(","))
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
        if !val.is_finite() {
            return Err(SculptError::InvalidParameter(format!(
                "Non-finite JSON number '{num_str}'"
            )));
        }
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

    fn header_value<'a>(head: &'a str, name: &str) -> Option<&'a str> {
        let target = format!("{}:", name.to_ascii_lowercase());
        head.lines()
            .find(|l| l.to_ascii_lowercase().starts_with(&target))
            .and_then(|l| l.split_once(':'))
            .map(|(_, v)| v.trim())
    }

    #[test]
    fn workbench_http_endpoints_end_to_end() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_test_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let (addr, _state) = start_test_server(&tmp_dir);

        // 1. Static UI assets, HEAD /, /favicon.ico, and /api/health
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

        let (head_health, body_health) =
            http_exchange(addr, b"GET /api/health HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(head_health.starts_with("HTTP/1.1 200 OK"));
        let health_json = parse_json(std::str::from_utf8(&body_health).unwrap()).unwrap();
        assert_eq!(
            health_json.get("status").and_then(JsonValue::as_str),
            Some("ok")
        );
        assert_eq!(
            health_json.get("slots_loaded").and_then(JsonValue::as_f64),
            Some(0.0)
        );

        let (head, body) = http_exchange(addr, b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(head.starts_with("HTTP/1.1 200 OK"));
        assert!(String::from_utf8_lossy(&body).contains("SACREDWAVES"));

        let (head_css, _) =
            http_exchange(addr, b"GET /style.css HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(head_css.starts_with("HTTP/1.1 200 OK"));
        let (head_js, _) = http_exchange(addr, b"GET /app.js HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(head_js.starts_with("HTTP/1.1 200 OK"));

        // 2. Presets (17 presets + 7 chimera recipes + schema_version + duck_release_ms range + aliases + extreme_physics)
        let (head_p, body_p) = http_exchange(
            addr,
            b"GET /api/presets HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(head_p.starts_with("HTTP/1.1 200 OK"));
        let presets_json = parse_json(std::str::from_utf8(&body_p).unwrap()).unwrap();
        assert_eq!(
            presets_json
                .get("schema_version")
                .and_then(JsonValue::as_f64),
            Some(1.0)
        );
        let presets_arr = presets_json
            .get("presets")
            .and_then(JsonValue::as_array)
            .unwrap();
        assert_eq!(presets_arr.len(), 17);
        assert!(presets_arr[0]
            .get("aliases")
            .and_then(JsonValue::as_array)
            .is_some());
        assert_eq!(
            presets_arr[0]
                .get("extreme_physics")
                .and_then(JsonValue::as_bool),
            Some(false)
        );
        let recipes_arr = presets_json
            .get("chimera_recipes")
            .and_then(JsonValue::as_array)
            .unwrap();
        assert_eq!(recipes_arr.len(), 7);
        assert!(recipes_arr[0]
            .get("recommended_host_demo")
            .and_then(JsonValue::as_str)
            .unwrap()
            .starts_with("demo:"));
        assert!(recipes_arr[0]
            .get("recommended_donor_demo")
            .and_then(JsonValue::as_str)
            .unwrap()
            .starts_with("demo:"));
        assert!(presets_json
            .get("ranges")
            .and_then(|r| r.get("normal"))
            .and_then(|n| n.get("duck_release_ms"))
            .is_some());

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

        // 3. Analyze built-in demo:corner1 into host, inspect M3 telemetry fields, HEAD/GET /api/original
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
        assert_eq!(
            slot_a.get("cli_path").and_then(JsonValue::as_str),
            Some("demo:corner1_percussive")
        );
        assert_eq!(
            slot_a.get("fft_size").and_then(JsonValue::as_f64),
            Some(2048.0)
        );
        assert_eq!(
            slot_a.get("hop_size").and_then(JsonValue::as_f64),
            Some(512.0)
        );
        assert!(slot_a
            .get("identity_null_db")
            .and_then(JsonValue::as_f64)
            .is_some());
        assert!(slot_a
            .get("tonal_plus_transient_capture_db")
            .and_then(JsonValue::as_f64)
            .is_some());
        assert!(slot_a
            .get("partial_point_count")
            .and_then(JsonValue::as_f64)
            .is_some());
        assert!(slot_a
            .get("significant_partial_count")
            .and_then(JsonValue::as_f64)
            .is_some());
        assert!(slot_a.get("dust_rms").and_then(JsonValue::as_f64).is_some());
        assert_eq!(
            slot_a
                .get("band_center_hz")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            48
        );
        assert!(slot_a
            .get("profile")
            .and_then(|p| p.get("transient_energy_ratio"))
            .and_then(JsonValue::as_f64)
            .is_some());

        let (head_orig_h, body_orig_h) = http_exchange(
            addr,
            b"HEAD /api/original?slot=host HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(head_orig_h.starts_with("HTTP/1.1 200 OK"));
        assert!(head_orig_h.contains("audio/wav"));
        assert!(
            body_orig_h.is_empty(),
            "HEAD /api/original must have empty body"
        );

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
            br#"{"path":"demo:corner4","slot":"aux_bus_1","max_seconds":0.4,"fft_size":4096}"#,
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
        for h in [
            "X-Render-Ms",
            "X-Output-Duration-Sec",
            "X-Output-Peak-Dbfs",
            "X-Output-Rms-Dbfs",
            "X-Pre-Ceiling-Peak-Dbfs",
            "X-Output-Crest-Db",
            "X-Output-Channel-Peaks",
            "X-Output-Channel-Rms",
            "X-Ceiling-Samples",
            "X-Limited-Samples",
            "X-Over-0dbfs-Samples",
            "X-Sculpted-Histogram",
            "X-Sculpted-Ratios",
            "X-Sculpted-Profile",
            "X-Waveform-Envelope",
        ] {
            assert!(
                header_value(&head_prev, h).is_some(),
                "missing header {h} in:\n{head_prev}"
            );
        }
        assert!(body_prev.starts_with(b"RIFF"));
        let ratio_vals: Vec<f64> = header_value(&head_prev, "X-Sculpted-Ratios")
            .unwrap()
            .split(',')
            .map(|s| s.parse::<f64>().unwrap())
            .collect();
        assert_eq!(ratio_vals.len(), 4);
        assert_eq!(ratio_vals[0], 0.0);
        assert_eq!(ratio_vals[1], 0.0);

        // 6. Bounce & Undo Bounce + DELETE /api/slots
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
        assert!(matches!(b_json.get("cli_path"), Some(JsonValue::Null)));

        let (head_ub, body_ub) = post_json(addr, "/api/undo-bounce", br#"{"slot":"host"}"#);
        assert!(head_ub.starts_with("HTTP/1.1 200 OK"));
        let ub_json = parse_json(std::str::from_utf8(&body_ub).unwrap()).unwrap();
        assert_eq!(
            ub_json.get("can_undo").and_then(JsonValue::as_bool),
            Some(false)
        );

        // 7. Export WAV + sidecar + GET/HEAD /api/exports/<file> + traversal guard + Export 3 stems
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
        let sidecar_text = fs::read_to_string(sidecar_path).unwrap();
        let sidecar_parsed = parse_json(&sidecar_text).unwrap();
        assert!(sidecar_parsed.get("layer_mask").is_some());
        assert!(sidecar_parsed.get("bypassed").is_some());
        assert!(exp_json.get("pre_ceiling_peak_dbfs").is_some());
        assert!(exp_json.get("crest_factor_db").is_some());
        assert!(exp_json.get("limited_samples").is_some());
        assert!(exp_json.get("over_0dbfs_samples").is_some());
        assert!(exp_json.get("channel_peaks_dbfs").is_some());
        assert!(exp_json.get("channel_rms_dbfs").is_some());

        let get_exp_req = format!("GET {dl_url} HTTP/1.1\r\nHost: localhost\r\n\r\n");
        let (head_dl, body_dl) = http_exchange(addr, get_exp_req.as_bytes());
        assert!(head_dl.starts_with("HTTP/1.1 200 OK"));
        assert!(head_dl.contains("Content-Disposition: attachment"));
        assert!(body_dl.starts_with(b"RIFF"));

        let head_exp_req = format!("HEAD {dl_url} HTTP/1.1\r\nHost: localhost\r\n\r\n");
        let (head_dl_h, body_dl_h) = http_exchange(addr, head_exp_req.as_bytes());
        assert!(head_dl_h.starts_with("HTTP/1.1 200 OK"));
        assert!(body_dl_h.is_empty());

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

        // 8. DELETE /api/slots?slot=aux_bus_1 and DELETE /api/slots
        let (head_del1, body_del1) = http_exchange(
            addr,
            b"DELETE /api/slots?slot=aux_bus_1 HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(head_del1.starts_with("HTTP/1.1 200 OK"));
        let del1_json = parse_json(std::str::from_utf8(&body_del1).unwrap()).unwrap();
        assert_eq!(
            del1_json.get("deleted").and_then(JsonValue::as_f64),
            Some(1.0)
        );
        assert_eq!(
            del1_json.get("remaining").and_then(JsonValue::as_f64),
            Some(2.0)
        );

        let (head_del_all, body_del_all) = http_exchange(
            addr,
            b"DELETE /api/slots HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(head_del_all.starts_with("HTTP/1.1 200 OK"));
        let del_all_json = parse_json(std::str::from_utf8(&body_del_all).unwrap()).unwrap();
        assert_eq!(
            del_all_json.get("deleted").and_then(JsonValue::as_f64),
            Some(2.0)
        );
        assert_eq!(
            del_all_json.get("remaining").and_then(JsonValue::as_f64),
            Some(0.0)
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn preview_cancellation_is_scoped_per_host_id() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_cancel_test_{}_{}",
            std::process::id(),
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
            br#"{"path":"demo:corner2","slot":"slot_a","max_seconds":0.3}"#,
        );
        assert!(head_a.starts_with("HTTP/1.1 200 OK"));
        let (head_b, _) = post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner4","slot":"slot_b","max_seconds":0.3}"#,
        );
        assert!(head_b.starts_with("HTTP/1.1 200 OK"));

        let (ctr_a, gen_a) = state.next_preview_gen("slot_a").unwrap();
        let (ctr_b, gen_b) = state.next_preview_gen("slot_b").unwrap();
        // Advancing slot_a must cancel slot_a's older request, while slot_b stays valid.
        let _ = state.next_preview_gen("slot_a").unwrap();

        let req_a = parse_json(r#"{"mode":"single","host_id":"slot_a"}"#).unwrap();
        let res_a =
            render_from_request(&state, &req_a, LayerMask::default(), Some((&ctr_a, gen_a)));
        assert!(matches!(res_a, Err((499, _, _))));

        let req_b = parse_json(r#"{"mode":"single","host_id":"slot_b"}"#).unwrap();
        let res_b =
            render_from_request(&state, &req_b, LayerMask::default(), Some((&ctr_b, gen_b)));
        assert!(res_b.is_ok(), "slot_b must not be cancelled by slot_a");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn bounce_respects_layer_mask_and_accumulates_lineage() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_bounce_mask_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let (addr, _state) = start_test_server(&tmp_dir);

        // Upload a clean 440 Hz sine + single sharp transient click so layer isolation is unambiguous.
        let sr = 44_100u32;
        let len = 22_050usize;
        let mut sig: Vec<f64> = (0..len)
            .map(|n| 0.55 * (2.0 * std::f64::consts::PI * 440.0 * n as f64 / sr as f64).sin())
            .collect();
        sig[11_000] += 0.85;
        let wav =
            audio_io::encode_wav_bytes(&AudioBuffer::mono(sr, sig), ExportBitDepth::Pcm16).unwrap();
        let req_up = format!(
            "POST /api/upload?slot=host&name=sine_click.wav HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n",
            wav.len()
        );
        let mut raw_up = req_up.into_bytes();
        raw_up.extend_from_slice(&wav);
        let (head_up, body_up) = http_exchange(addr, &raw_up);
        assert!(head_up.starts_with("HTTP/1.1 200 OK"));
        let orig_slot = parse_json(std::str::from_utf8(&body_up).unwrap()).unwrap();
        let orig_rms = orig_slot
            .get("rms_dbfs")
            .and_then(JsonValue::as_f64)
            .unwrap();
        assert!(
            orig_slot
                .get("transient_events")
                .and_then(JsonValue::as_f64)
                .unwrap()
                >= 1.0
        );

        // Bounce #1 with solo_transients: true -> strips the 440 Hz sine body, keeping only the click!
        let (head_b1, body_b1) = post_json(
            addr,
            "/api/bounce",
            br#"{"target_slot":"host","host_id":"host","solo_transients":true,"label":"Hits Pass"}"#,
        );
        assert!(head_b1.starts_with("HTTP/1.1 200 OK"));
        let b1 = parse_json(std::str::from_utf8(&body_b1).unwrap()).unwrap();
        assert_eq!(
            b1.get("lineage").and_then(JsonValue::as_str),
            Some("Hits Pass")
        );
        let b1_rms = b1.get("rms_dbfs").and_then(JsonValue::as_f64).unwrap();
        assert!(
            b1_rms < orig_rms - 10.0,
            "solo_transients bounce should strip sustained 440 Hz sine: orig_rms={orig_rms}, b1_rms={b1_rms}"
        );
        assert!(
            b1.get("transient_events")
                .and_then(JsonValue::as_f64)
                .unwrap()
                >= 1.0
        );

        // Bounce #2 with solo_dust: true -> strips the transient click too and accumulates pass #2 in lineage!
        let (head_b2, body_b2) = post_json(
            addr,
            "/api/bounce",
            br#"{"target_slot":"host","host_id":"host","solo_dust":true,"label":"Dust Pass"}"#,
        );
        assert!(head_b2.starts_with("HTTP/1.1 200 OK"));
        let b2 = parse_json(std::str::from_utf8(&body_b2).unwrap()).unwrap();
        let lin2 = b2.get("lineage").and_then(JsonValue::as_str).unwrap();
        assert!(lin2.contains("Hits Pass"), "got {lin2}");
        assert!(lin2.contains("Dust Pass"), "got {lin2}");
        assert!(lin2.contains("#2"), "got {lin2}");
        let b2_rms = b2.get("rms_dbfs").and_then(JsonValue::as_f64).unwrap();
        assert!(
            b2_rms < b1_rms - 10.0,
            "solo_dust bounce after solo_transients should drop transient energy too: b1_rms={b1_rms}, b2_rms={b2_rms}"
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn preview_supports_slot_preset_partial_merge_telemetry_json_and_float32() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_prev_m3_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let (addr, _state) = start_test_server(&tmp_dir);

        let (head_a, _) = post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner2","slot":"custom_slot","max_seconds":0.4}"#,
        );
        assert!(head_a.starts_with("HTTP/1.1 200 OK"));

        // Unknown preset without params -> 400
        let (head_bad_p, _) = post_json(
            addr,
            "/api/preview",
            br#"{"slot":"custom_slot","preset":"nonexistent_preset"}"#,
        );
        assert!(head_bad_p.starts_with("HTTP/1.1 400"));

        // slot alias + preset + partial params merge + ?telemetry=json (no RIFF WAV bytes)
        let (head_tel, body_tel) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"slot":"custom_slot","preset":"02_inharmonic_glass_bell","params":{"output_gain_db":-3.0}}"#,
        );
        assert!(head_tel.starts_with("HTTP/1.1 200 OK"));
        assert!(head_tel.contains("application/json"));
        assert!(!body_tel.starts_with(b"RIFF"));
        let tel_json = parse_json(std::str::from_utf8(&body_tel).unwrap()).unwrap();
        assert!(tel_json.get("crest_factor_db").is_some());
        assert!(tel_json.get("channel_peaks_dbfs").is_some());
        assert!(tel_json.get("channel_rms_dbfs").is_some());
        assert!(tel_json.get("limited_samples").is_some());
        assert!(tel_json.get("over_0dbfs_samples").is_some());
        assert!(tel_json.get("pre_ceiling_peak_dbfs").is_some());
        assert!(tel_json.get("sculpted_profile").is_some());

        // Verify sculpted_histogram registers +6 dB output_gain_db (~4x energy vs 0 dB)
        let (_, body_t0) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"slot":"custom_slot","params":{"output_gain_db":0.0}}"#,
        );
        let (_, body_t6) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"slot":"custom_slot","params":{"output_gain_db":6.0,"bypass_ceiling":true}}"#,
        );
        let sum_hist = |b: &[u8]| -> f64 {
            parse_json(std::str::from_utf8(b).unwrap())
                .unwrap()
                .get("sculpted_histogram")
                .and_then(JsonValue::as_array)
                .unwrap()
                .iter()
                .filter_map(JsonValue::as_f64)
                .sum()
        };
        let e0 = sum_hist(&body_t0);
        let e6 = sum_hist(&body_t6);
        assert!(
            e6 > e0 * 3.5 && e6 < e0 * 4.5,
            "expected +6 dB histogram energy ~4x 0 dB: e0={e0}, e6={e6}"
        );

        // bit_depth: 32 + bypass_ceiling + output_gain_db: 12 -> 32-bit Float WAV preserving > 1.0 peaks & X-Over-0dbfs-Samples > 0
        let (head_32f, body_32f) = post_json(
            addr,
            "/api/preview",
            br#"{"slot":"custom_slot","bit_depth":32,"params":{"output_gain_db":12.0,"bypass_ceiling":true}}"#,
        );
        assert!(head_32f.starts_with("HTTP/1.1 200 OK"));
        assert!(body_32f.starts_with(b"RIFF"));
        assert_eq!(&body_32f[34..36], &[32, 0], "expected 32 bits per sample");
        let decoded_32f = audio_io::load_audio_bytes(&body_32f, Some("wav")).unwrap();
        assert!(
            decoded_32f.peak() > 1.2,
            "expected Float32 preview WAV to preserve > 0 dBFS peak, got {}",
            decoded_32f.peak()
        );
        let over0: usize = header_value(&head_32f, "X-Over-0dbfs-Samples")
            .unwrap()
            .parse()
            .unwrap();
        assert!(over0 > 0, "expected >0 over-0dBFS samples at +12 dB bypass");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn validation_exports_subdirs_collision_filenames_and_bind_hook() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_val_m3_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let sub_dir = tmp_dir.join("session_a");
        fs::create_dir_all(&sub_dir).unwrap();
        let (addr, _state) = start_test_server(&tmp_dir);

        // Invalid fft_size on /api/analyze and /api/upload -> 400
        let (h_fft1, _) = post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner1","fft_size":1024}"#,
        );
        assert!(h_fft1.starts_with("HTTP/1.1 400"));

        let wav = audio_io::encode_wav_bytes(
            &AudioBuffer::mono(44_100, vec![0.25; 2048]),
            ExportBitDepth::Pcm16,
        )
        .unwrap();
        let req_bad_max = format!(
            "POST /api/upload?slot=host&max_seconds=abc HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n",
            wav.len()
        );
        let mut raw_req = req_bad_max.into_bytes();
        raw_req.extend_from_slice(&wav);
        let (h_max, _) = http_exchange(addr, &raw_req);
        assert!(h_max.starts_with("HTTP/1.1 400"));

        let req_bad_fft = format!(
            "POST /api/upload?slot=host&fft_size=512 HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n",
            wav.len()
        );
        let mut raw_req2 = req_bad_fft.into_bytes();
        raw_req2.extend_from_slice(&wav);
        let (h_fft2, _) = http_exchange(addr, &raw_req2);
        assert!(h_fft2.starts_with("HTTP/1.1 400"));

        // Valid upload + collision-safe export filenames
        let req_ok = format!(
            "POST /api/upload?slot=host&name=take1.wav&max_seconds=0 HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n",
            wav.len()
        );
        let mut raw_ok = req_ok.into_bytes();
        raw_ok.extend_from_slice(&wav);
        let (h_up, b_up) = http_exchange(addr, &raw_ok);
        assert!(h_up.starts_with("HTTP/1.1 200 OK"));
        let up_json = parse_json(std::str::from_utf8(&b_up).unwrap()).unwrap();
        assert!(matches!(up_json.get("cli_path"), Some(JsonValue::Null)));

        let (_, b_e1) = post_json(
            addr,
            "/api/export",
            br#"{"host_id":"host","preset":"01_unedited_rebuild","bit_depth":24}"#,
        );
        let (_, b_e2) = post_json(
            addr,
            "/api/export",
            br#"{"host_id":"host","preset":"01_unedited_rebuild","bit_depth":24}"#,
        );
        let f1 = parse_json(std::str::from_utf8(&b_e1).unwrap())
            .unwrap()
            .get("filename")
            .and_then(JsonValue::as_str)
            .unwrap()
            .to_string();
        let f2 = parse_json(std::str::from_utf8(&b_e2).unwrap())
            .unwrap()
            .get("filename")
            .and_then(JsonValue::as_str)
            .unwrap()
            .to_string();
        assert_ne!(f1, f2);
        assert!(
            f2.ends_with("_01.wav"),
            "expected _01 collision suffix, got {f2}"
        );

        // Subdirectory export GET/HEAD + fixtures download_url
        audio_io::save_wav(
            sub_dir.join("nested.wav"),
            &AudioBuffer::mono(44_100, vec![0.1; 1024]),
            ExportBitDepth::Pcm16,
        )
        .unwrap();
        let (h_fix, b_fix) = http_exchange(
            addr,
            b"GET /api/fixtures HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(h_fix.starts_with("HTTP/1.1 200 OK"));
        let fix_str = std::str::from_utf8(&b_fix).unwrap();
        assert!(
            fix_str.contains("/api/exports/session_a/nested.wav"),
            "missing subdirectory download_url in {fix_str}"
        );

        let (h_sub_h, b_sub_h) = http_exchange(
            addr,
            b"HEAD /api/exports/session_a/nested.wav HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(h_sub_h.starts_with("HTTP/1.1 200 OK"));
        assert!(b_sub_h.is_empty());

        let (h_sub_g, b_sub_g) = http_exchange(
            addr,
            b"GET /api/exports/session_a/nested.wav HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(h_sub_g.starts_with("HTTP/1.1 200 OK"));
        assert!(b_sub_g.starts_with(b"RIFF"));

        // Bind-first AddrInUse hint check + ephemeral port 0 hook check
        let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
        let busy_port = occupied.local_addr().unwrap().port();
        let err = serve_workbench_with_hook(busy_port, &tmp_dir, true, |_| {}).unwrap_err();
        let err_msg = err.to_string();
        assert!(err_msg.contains("--port 7880 --open"), "got: {err_msg}");
        assert!(err_msg.contains("--port 0"), "got: {err_msg}");

        let (tx, rx) = std::sync::mpsc::channel();
        let tmp_ephemeral = tmp_dir.join("ephemeral_exports");
        thread::spawn(move || {
            let _ = serve_workbench_with_hook(0, &tmp_ephemeral, true, move |p| {
                let _ = tx.send(p);
            });
        });
        let bound_port = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(bound_port > 0);
        let ephem_addr: std::net::SocketAddr = format!("127.0.0.1:{bound_port}").parse().unwrap();
        let (h_ephem, b_ephem) = http_exchange(
            ephem_addr,
            b"GET /api/health HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(h_ephem.starts_with("HTTP/1.1 200 OK"));
        assert!(String::from_utf8_lossy(&b_ephem).contains("\"status\":\"ok\""));

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn instant_demo_original_patch_bridge_and_security_headers() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_m3_patch_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let (addr, _state) = start_test_server(&tmp_dir);

        // CSP on static/HTML responses
        for req in [
            b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n".as_slice(),
            b"HEAD /index.html HTTP/1.1\r\nHost: localhost\r\n\r\n".as_slice(),
            b"GET /style.css HTTP/1.1\r\nHost: localhost\r\n\r\n".as_slice(),
            b"GET /app.js HTTP/1.1\r\nHost: localhost\r\n\r\n".as_slice(),
            b"GET /favicon.ico HTTP/1.1\r\nHost: localhost\r\n\r\n".as_slice(),
        ] {
            let (head, _) = http_exchange(addr, req);
            assert!(head.starts_with("HTTP/1.1 200 OK"));
            let csp = header_value(&head, "Content-Security-Policy").expect("missing CSP");
            assert!(csp.contains("default-src 'self'"), "got {csp}");
            assert!(csp.contains("media-src 'self' blob:"), "got {csp}");
        }

        // GET & HEAD /api/original?demo=<slug> BEFORE any /api/analyze call
        let (head_orig_h, body_orig_h) = http_exchange(
            addr,
            b"HEAD /api/original?demo=corner1_percussive HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(head_orig_h.starts_with("HTTP/1.1 200 OK"));
        assert!(head_orig_h.contains("audio/wav"));
        assert!(body_orig_h.is_empty());

        let (head_orig_g, body_orig_g) = http_exchange(
            addr,
            b"GET /api/original?demo=demo:corner2 HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(head_orig_g.starts_with("HTTP/1.1 200 OK"));
        assert!(body_orig_g.starts_with(b"RIFF"));

        let (head_orig_bad, _) = http_exchange(
            addr,
            b"GET /api/original?demo=nonexistent_demo HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(head_orig_bad.starts_with("HTTP/1.1 400"));

        // GET /api/patch returns SculptParams::default() JSON when unset
        let (h_gp0, b_gp0) =
            http_exchange(addr, b"GET /api/patch HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(h_gp0.starts_with("HTTP/1.1 200 OK"));
        let p0 = SculptParams::from_json(std::str::from_utf8(&b_gp0).unwrap()).unwrap();
        assert_eq!(p0, SculptParams::default());

        // POST /api/patch validates, merges, and persists patch + chimera + bypassed.output reset
        let (h_pp1, b_pp1) = post_json(
            addr,
            "/api/patch",
            br#"{"macros":{"pitch_shift_semitones":7.0},"nonlinear":{"body_squeeze":0.45},"output_gain_db":12.0,"bypass_ceiling":true,"bypassed":{"output":true}}"#,
        );
        assert!(h_pp1.starts_with("HTTP/1.1 200 OK"));
        let p1 = SculptParams::from_json(std::str::from_utf8(&b_pp1).unwrap()).unwrap();
        assert!((p1.macros.pitch_shift_semitones - 7.0).abs() < 1e-12);
        assert_eq!(p1.nonlinear.body_squeeze, Some(0.45));
        assert_eq!(p1.output_gain_db, 0.0);
        assert!(!p1.bypass_ceiling);

        let (h_pp_chim, b_pp_chim) = post_json(
            addr,
            "/api/patch",
            br#"{"alignment":"stretch","body_from_donor":0.6}"#,
        );
        assert!(h_pp_chim.starts_with("HTTP/1.1 200 OK"));
        let c1 = ChimeraParams::from_json(std::str::from_utf8(&b_pp_chim).unwrap()).unwrap();
        assert_eq!(c1.alignment, AlignmentMode::StretchDonorToHost);
        assert!((c1.body_from_donor - 0.6).abs() < 1e-12);

        let (h_gp1, b_gp1) =
            http_exchange(addr, b"GET /api/patch HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(h_gp1.starts_with("HTTP/1.1 200 OK"));
        let p_persisted = SculptParams::from_json(std::str::from_utf8(&b_gp1).unwrap()).unwrap();
        assert!((p_persisted.macros.pitch_shift_semitones - 7.0).abs() < 1e-12);

        // Invalid key returns 400
        let (h_pp_bad, _) = post_json(addr, "/api/patch", br#"{"macros":{"pitch_shft_erb":1.0}}"#);
        assert!(h_pp_bad.starts_with("HTTP/1.1 400"));

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn telemetry_headers_layer_histograms_delta_flatness_and_128_bin_waveform() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_m3_tel_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let (addr, _state) = start_test_server(&tmp_dir);

        let (head_a, body_a) = post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner1","slot":"host","max_seconds":0.4}"#,
        );
        assert!(head_a.starts_with("HTTP/1.1 200 OK"));
        let slot_json = parse_json(std::str::from_utf8(&body_a).unwrap()).unwrap();
        assert!(slot_json
            .get("profile")
            .and_then(|p| p.get("mean_centroid_hz"))
            .and_then(JsonValue::as_f64)
            .is_some());
        let slot_lh = slot_json.get("layer_histograms").unwrap();
        assert_eq!(
            slot_lh
                .get("tonal")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            48
        );
        assert_eq!(
            slot_lh
                .get("transients")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            48
        );
        assert_eq!(
            slot_lh
                .get("dust")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            48
        );

        let input_hist: Vec<f64> = slot_json
            .get("profile")
            .and_then(|p| p.get("band_energy_histogram"))
            .and_then(JsonValue::as_array)
            .unwrap()
            .iter()
            .filter_map(JsonValue::as_f64)
            .collect();

        // 01_unedited_rebuild -> flat ~0.0 dB Delta curve, post_render_null_db present, 128-bin 4-field waveform, 6-field profile
        let (head_u, body_u) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"host_id":"host","preset":"01_unedited_rebuild"}"#,
        );
        assert!(head_u.starts_with("HTTP/1.1 200 OK"));
        let expose = header_value(&head_u, "Access-Control-Expose-Headers").unwrap();
        assert!(expose.contains("X-Output-Sub-Lr-Corr"));
        assert!(expose.contains("X-Post-Render-Null-Db"));
        assert!(header_value(&head_u, "X-Output-Sub-Lr-Corr").is_some());
        assert!(header_value(&head_u, "X-Post-Render-Null-Db").is_some());

        let prof_csv: Vec<&str> = header_value(&head_u, "X-Sculpted-Profile")
            .unwrap()
            .split(',')
            .collect();
        assert_eq!(prof_csv.len(), 6);

        let wf_bins: Vec<&str> = header_value(&head_u, "X-Waveform-Envelope")
            .unwrap()
            .split(',')
            .collect();
        assert_eq!(wf_bins.len(), 128);
        for bin in &wf_bins {
            let parts: Vec<&str> = bin.split(':').collect();
            assert_eq!(
                parts.len(),
                4,
                "expected inPeak:outPeak:inRms:outRms in {bin}"
            );
        }

        let tel_u = parse_json(std::str::from_utf8(&body_u).unwrap()).unwrap();
        assert!(tel_u
            .get("post_render_null_db")
            .and_then(JsonValue::as_f64)
            .is_some());
        assert!(tel_u
            .get("sculpted_profile")
            .and_then(|p| p.get("sub_lr_correlation"))
            .and_then(JsonValue::as_f64)
            .is_some());
        let tel_lh = tel_u.get("layer_histograms").unwrap();
        assert_eq!(
            tel_lh
                .get("tonal")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            48
        );

        let out_hist: Vec<f64> = tel_u
            .get("sculpted_histogram")
            .and_then(JsonValue::as_array)
            .unwrap()
            .iter()
            .filter_map(JsonValue::as_f64)
            .collect();
        let max_in = input_hist.iter().copied().fold(0.0_f64, f64::max);
        let max_out = out_hist.iter().copied().fold(0.0_f64, f64::max);
        for (i, (&hi, &ho)) in input_hist.iter().zip(out_hist.iter()).enumerate() {
            if hi > 1e-3 * max_in {
                let db_in = 10.0 * (hi / max_in).log10();
                let db_out = 10.0 * (ho / max_out).log10();
                assert!(
                    (db_out - db_in).abs() < 1.0,
                    "band {i} unedited delta too large: in={db_in:.2} dB, out={db_out:.2} dB"
                );
            }
        }

        // time_stretch != 1.0 -> post_render_null_db is null
        let (head_ts, body_ts) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"host_id":"host","params":{"macros":{"time_stretch":1.5}}}"#,
        );
        assert_eq!(
            header_value(&head_ts, "X-Post-Render-Null-Db"),
            Some("null")
        );
        let tel_ts = parse_json(std::str::from_utf8(&body_ts).unwrap()).unwrap();
        assert!(matches!(
            tel_ts.get("post_render_null_db"),
            Some(JsonValue::Null)
        ));

        // Semitones, per-layer overrides, and bypassed.psycho/output resets while keeping sub_lock and chimera=None in single mode
        let (head_bp, body_bp) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"mode":"single","host_id":"host","bypassed":{"macros":false,"nonlinear":false,"psycho":true,"chimera":true,"output":true},"params":{"output_gain_db":12.0,"bypass_ceiling":true,"macros":{"pitch_shift_semitones":12.0,"sub_lock":1.0},"nonlinear":{"body_squeeze":0.5,"hits_warmth":1.0},"psycho":{"dissonance_gravity":0.9,"missing_fundamental":0.8,"sub_clean_cutoff_hz":95.0,"sub_mono_fold":true}}}"#,
        );
        assert!(head_bp.starts_with("HTTP/1.1 200 OK"));
        let tel_bp = parse_json(std::str::from_utf8(&body_bp).unwrap()).unwrap();
        assert!(tel_bp.get("sculpted_profile").is_some());
        assert_eq!(
            tel_bp.get("over_0dbfs_samples").and_then(JsonValue::as_f64),
            Some(0.0)
        );
        assert!(
            tel_bp
                .get("output_peak_dbfs")
                .and_then(JsonValue::as_f64)
                .unwrap()
                <= 0.0
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn export_quantized_clipping_stems_zip_and_bounce_provenance() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_m3_exp_zip_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let (addr, _state) = start_test_server(&tmp_dir);

        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);

        post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner1","slot":"host","max_seconds":0.35}"#,
        );
        post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner2","slot":"donor","max_seconds":0.35}"#,
        );

        // 1. Quantized clipped_samples on /api/export (16-bit PCM with +12 dB bypass_ceiling vs 32f)
        let (h_clip16, b_clip16) = post_json(
            addr,
            "/api/export",
            br#"{"host_id":"host","bit_depth":16,"params":{"output_gain_db":12.0,"bypass_ceiling":true}}"#,
        );
        assert!(h_clip16.starts_with("HTTP/1.1 200 OK"));
        let j_clip16 = parse_json(std::str::from_utf8(&b_clip16).unwrap()).unwrap();
        assert!(
            j_clip16
                .get("clipped_samples")
                .and_then(JsonValue::as_f64)
                .unwrap()
                > 0.0
        );
        assert!(
            j_clip16
                .get("peak_dbfs")
                .and_then(JsonValue::as_f64)
                .unwrap()
                <= 0.001
        );

        let (_, b_clip32) = post_json(
            addr,
            "/api/export",
            br#"{"host_id":"host","bit_depth":32,"params":{"output_gain_db":12.0,"bypass_ceiling":true}}"#,
        );
        let j_clip32 = parse_json(std::str::from_utf8(&b_clip32).unwrap()).unwrap();
        assert_eq!(
            j_clip32.get("clipped_samples").and_then(JsonValue::as_f64),
            Some(0.0)
        );
        assert!(
            j_clip32
                .get("peak_dbfs")
                .and_then(JsonValue::as_f64)
                .unwrap()
                > 1.0
        );

        // 2. /api/export-stems with base_name suffixing + per-stem metrics + smart deduplication
        let (h_st1, b_st1) = post_json(
            addr,
            "/api/export-stems",
            br#"{"host_id":"host","bit_depth":16,"base_name":"my_mix.wav","params":{"output_gain_db":12.0,"bypass_ceiling":true}}"#,
        );
        assert!(h_st1.starts_with("HTTP/1.1 200 OK"));
        let j_st1 = parse_json(std::str::from_utf8(&b_st1).unwrap()).unwrap();
        assert!(j_st1.get("sidecar_json_path").is_some());
        let stems1 = j_st1.get("stems").and_then(JsonValue::as_array).unwrap();
        assert_eq!(stems1.len(), 3);
        let names1: Vec<&str> = stems1
            .iter()
            .map(|s| s.get("filename").and_then(JsonValue::as_str).unwrap())
            .collect();
        assert_eq!(
            names1,
            vec!["my_mix_body.wav", "my_mix_hits.wav", "my_mix_dust.wav"]
        );
        for stem in stems1 {
            assert!(stem.get("peak_dbfs").and_then(JsonValue::as_f64).is_some());
            assert!(stem.get("rms_dbfs").and_then(JsonValue::as_f64).is_some());
            assert!(stem
                .get("clipped_samples")
                .and_then(JsonValue::as_f64)
                .is_some());
            assert!(stem
                .get("limited_samples")
                .and_then(JsonValue::as_f64)
                .is_some());
            assert!(stem
                .get("over_0dbfs_samples")
                .and_then(JsonValue::as_f64)
                .is_some());
        }

        // Empty base_name + 06b_hits_only deduplicates _hits_only_hits_
        let (_, b_st_smart) = post_json(
            addr,
            "/api/export-stems",
            br#"{"host_id":"host","bit_depth":24,"preset":"06b_hits_only"}"#,
        );
        let j_st_smart = parse_json(std::str::from_utf8(&b_st_smart).unwrap()).unwrap();
        let hits_name = j_st_smart
            .get("stems")
            .and_then(JsonValue::as_array)
            .unwrap()[1]
            .get("filename")
            .and_then(JsonValue::as_str)
            .unwrap();
        assert!(
            !hits_name.contains("hits_only_hits"),
            "smart stem name duplicated mask tag: {hits_name}"
        );

        // 3. POST & GET /api/export-stems-zip + GET /api/exports/*.zip
        let (h_zip_p, b_zip_p) = post_json(
            addr,
            "/api/export-stems-zip",
            br#"{"host_id":"host","bit_depth":16,"base_name":"bundle_pack"}"#,
        );
        assert!(h_zip_p.starts_with("HTTP/1.1 200 OK"));
        let j_zip_p = parse_json(std::str::from_utf8(&b_zip_p).unwrap()).unwrap();
        assert_eq!(
            j_zip_p.get("filename").and_then(JsonValue::as_str),
            Some("bundle_pack_stems.zip")
        );
        let zip_dl = j_zip_p
            .get("download_url")
            .and_then(JsonValue::as_str)
            .unwrap();
        let zip_stems = j_zip_p.get("stems").and_then(JsonValue::as_array).unwrap();
        assert_eq!(zip_stems.len(), 3);

        let get_zip_req = format!("GET {zip_dl} HTTP/1.1\r\nHost: localhost\r\n\r\n");
        let (h_dlz, b_dlz) = http_exchange(addr, get_zip_req.as_bytes());
        assert!(h_dlz.starts_with("HTTP/1.1 200 OK"));
        assert!(h_dlz.contains("application/zip"));
        assert!(
            b_dlz.starts_with(b"PK\x03\x04"),
            "missing ZIP local header magic"
        );
        assert!(
            b_dlz.windows(4).any(|w| w == b"PK\x01\x02"),
            "missing ZIP central directory magic"
        );
        assert!(
            b_dlz.windows(4).any(|w| w == b"PK\x05\x06"),
            "missing ZIP EOCD magic"
        );
        let zip_str = String::from_utf8_lossy(&b_dlz);
        assert!(zip_str.contains("bundle_pack_body.wav"));
        assert!(zip_str.contains("bundle_pack_hits.wav"));
        assert!(zip_str.contains("bundle_pack_dust.wav"));
        assert!(zip_str.contains("bundle_pack_patch.json"));

        let (h_zip_g, b_zip_g) = http_exchange(
            addr,
            b"GET /api/export-stems-zip?slot=host&bit_depth=16&base_name=quick_link HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(h_zip_g.starts_with("HTTP/1.1 200 OK"));
        let j_zip_g = parse_json(std::str::from_utf8(&b_zip_g).unwrap()).unwrap();
        assert_eq!(
            j_zip_g.get("filename").and_then(JsonValue::as_str),
            Some("quick_link_stems.zip")
        );

        // 4. Bounce provenance reads from host_id + donor_id rather than target_slot's unrelated lineage
        post_json(
            addr,
            "/api/bounce",
            br#"{"target_slot":"host","host_id":"host","label":"Host Pass 1"}"#,
        );
        let (h_b_donor, b_b_donor) = post_json(
            addr,
            "/api/bounce",
            br#"{"target_slot":"donor","host_id":"host","label":"To Donor"}"#,
        );
        assert!(h_b_donor.starts_with("HTTP/1.1 200 OK"));
        let j_bd = parse_json(std::str::from_utf8(&b_b_donor).unwrap()).unwrap();
        let lin_bd = j_bd.get("lineage").and_then(JsonValue::as_str).unwrap();
        assert!(
            lin_bd.contains("Host Pass 1"),
            "expected source host lineage, got {lin_bd}"
        );
        assert!(lin_bd.contains("To Donor"), "got {lin_bd}");
        assert!(lin_bd.contains("#2"), "got {lin_bd}");
        let bf = j_bd
            .get("bounced_from")
            .and_then(JsonValue::as_str)
            .unwrap();
        assert!(bf.contains("host"), "got bounced_from={bf}");

        // Chimera bounce combines host_id and donor_id provenance
        let (h_b_chim, b_b_chim) = post_json(
            addr,
            "/api/bounce",
            br#"{"mode":"chimera","target_slot":"host","host_id":"host","donor_id":"donor","label":"Chimera Pass"}"#,
        );
        assert!(h_b_chim.starts_with("HTTP/1.1 200 OK"));
        let j_bc = parse_json(std::str::from_utf8(&b_b_chim).unwrap()).unwrap();
        let lin_bc = j_bc.get("lineage").and_then(JsonValue::as_str).unwrap();
        assert!(lin_bc.contains("Host Pass 1"), "got {lin_bc}");
        assert!(lin_bc.contains("To Donor"), "got {lin_bc}");
        assert!(lin_bc.contains("Chimera Pass"), "got {lin_bc}");
        let bf_chim = j_bc
            .get("bounced_from")
            .and_then(JsonValue::as_str)
            .unwrap();
        assert!(
            bf_chim.contains("host") && bf_chim.contains("donor"),
            "got {bf_chim}"
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn round5_patch_sync_single_guard_headers_collision_lineage_and_warnings() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_r5_m2_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let (addr, _state) = start_test_server(&tmp_dir);

        // 1. EXPOSE_HEADERS & initial X-Active-Patch-Version == 0
        let (h_health0, _) =
            http_exchange(addr, b"GET /api/health HTTP/1.1\r\nHost: localhost\r\n\r\n");
        let expose = header_value(&h_health0, "Access-Control-Expose-Headers").unwrap();
        for h in [
            "X-Layer-Histograms",
            "X-Active-Patch-Version",
            "X-Sculpt-Warnings",
        ] {
            assert!(
                expose.contains(h),
                "missing {h} in EXPOSE_HEADERS: {expose}"
            );
        }
        assert_eq!(
            header_value(&h_health0, "X-Active-Patch-Version"),
            Some("0")
        );

        let (h_gp0, _) = http_exchange(addr, b"GET /api/patch HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert_eq!(header_value(&h_gp0, "X-Active-Patch-Version"), Some("0"));

        // Analyze host only (donor not yet loaded)
        let (h_a, _) = post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner1","slot":"host","max_seconds":0.3}"#,
        );
        assert!(h_a.starts_with("HTTP/1.1 200 OK"));

        // 2. POST /api/patch increments version, supports named preset & recipe & partial merge
        let (h_p1, b_p1) = post_json(
            addr,
            "/api/patch",
            br#"{"preset":"02_inharmonic_glass_bell","params":{"output_gain_db":-2.0}}"#,
        );
        assert!(h_p1.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(header_value(&h_p1, "X-Active-Patch-Version"), Some("1"));
        let p1 = SculptParams::from_json(std::str::from_utf8(&b_p1).unwrap()).unwrap();
        assert!((p1.macros.dispersion_stretch - 2.15).abs() < 1e-12);
        assert!((p1.output_gain_db - (-2.0)).abs() < 1e-12);

        // Partial update merges onto active_patch and increments version to 2
        let (h_p2, b_p2) = post_json(
            addr,
            "/api/patch",
            br#"{"macros":{"pitch_shift_semitones":3.0}}"#,
        );
        assert!(h_p2.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(header_value(&h_p2, "X-Active-Patch-Version"), Some("2"));
        let p2 = SculptParams::from_json(std::str::from_utf8(&b_p2).unwrap()).unwrap();
        assert!((p2.macros.dispersion_stretch - 2.15).abs() < 1e-12);
        assert!((p2.macros.pitch_shift_semitones - 3.0).abs() < 1e-12);

        // /api/preview omitting params/preset/recipe/chimera uses active_patch and emits X-Active-Patch-Version + X-Layer-Histograms
        let (h_prev_wav, b_prev_wav) = post_json(
            addr,
            "/api/preview",
            br#"{"host_id":"host","params":null,"preset":null,"recipe":null,"chimera":null}"#,
        );
        assert!(h_prev_wav.starts_with("HTTP/1.1 200 OK"));
        assert!(b_prev_wav.starts_with(b"RIFF"));
        assert_eq!(
            header_value(&h_prev_wav, "X-Active-Patch-Version"),
            Some("2")
        );
        let lh_hdr = header_value(&h_prev_wav, "X-Layer-Histograms").expect("X-Layer-Histograms");
        let lh_parsed = parse_json(lh_hdr).unwrap();
        assert_eq!(
            lh_parsed
                .get("tonal")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            48
        );

        // 3. Recipe via POST /api/patch -> omitted mode requires Donor; explicit mode=="single" guards against Donor
        let (h_p3, _) = post_json(addr, "/api/patch", br#"{"recipe":"body_x_drum_hits"}"#);
        assert!(h_p3.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(header_value(&h_p3, "X-Active-Patch-Version"), Some("3"));

        let (h_no_donor, _) = post_json(addr, "/api/preview", br#"{"host_id":"host"}"#);
        assert!(
            h_no_donor.starts_with("HTTP/1.1 400"),
            "omitted mode should use active_patch chimera and require donor: {h_no_donor}"
        );

        // Explicit mode=="single" with lingering recipe in preset/recipe/active_patch succeeds without Donor!
        let (h_single1, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"mode":"single","host_id":"host","preset":"body_x_drum_hits","chimera":null}"#,
        );
        assert!(h_single1.starts_with("HTTP/1.1 200 OK"), "{h_single1}");
        assert!(header_value(&h_single1, "X-Layer-Histograms").is_some());

        let (h_single2, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"mode":"single","host_id":"host","recipe":"body_x_drum_hits","chimera":{"body_from_donor":1.0}}"#,
        );
        assert!(h_single2.starts_with("HTTP/1.1 200 OK"), "{h_single2}");

        let (h_single3, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"mode":"single","host_id":"host"}"#,
        );
        assert!(h_single3.starts_with("HTTP/1.1 200 OK"), "{h_single3}");

        // Load donor and verify omitted mode with {"chimera": ...} or {"recipe": ...} works
        post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner2","slot":"donor","max_seconds":0.3}"#,
        );
        let (h_chim_omit, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"host_id":"host","chimera":{"body_from_donor":0.5}}"#,
        );
        assert!(h_chim_omit.starts_with("HTTP/1.1 200 OK"));

        // 4. Squeeze ratio no-op warning (P08)
        let (h_warn_wav, _) = post_json(
            addr,
            "/api/preview",
            br#"{"mode":"single","host_id":"host","params":{"nonlinear":{"squeeze_amount":0.5,"squeeze_ratio":1.0}}}"#,
        );
        assert!(h_warn_wav.starts_with("HTTP/1.1 200 OK"));
        let w_hdr =
            header_value(&h_warn_wav, "X-Sculpt-Warnings").expect("missing X-Sculpt-Warnings");
        assert!(w_hdr.contains("Squeeze Ratio is 1.0:1"), "got: {w_hdr}");

        let (h_warn_tel, b_warn_tel) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"mode":"single","host_id":"host","params":{"nonlinear":{"body_squeeze":0.4,"squeeze_ratio":1.0}}}"#,
        );
        assert!(header_value(&h_warn_tel, "X-Sculpt-Warnings").is_some());
        let tel_w = parse_json(std::str::from_utf8(&b_warn_tel).unwrap()).unwrap();
        let warn_arr = tel_w.get("warnings").and_then(JsonValue::as_array).unwrap();
        assert_eq!(warn_arr.len(), 1);
        assert!(warn_arr[0]
            .as_str()
            .unwrap()
            .contains("Squeeze Ratio is 1.0:1"));

        let (h_nowarn, b_nowarn) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"mode":"single","host_id":"host","params":{"nonlinear":{"squeeze_amount":0.5,"squeeze_ratio":2.5}}}"#,
        );
        assert!(header_value(&h_nowarn, "X-Sculpt-Warnings").is_none());
        let tel_nw = parse_json(std::str::from_utf8(&b_nowarn).unwrap()).unwrap();
        assert_eq!(
            tel_nw
                .get("warnings")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            0
        );

        // 5. Custom filename collision safety (P18)
        let (_, b_ce1) = post_json(
            addr,
            "/api/export",
            br#"{"mode":"single","host_id":"host","filename":"custom_take.wav","bit_depth":24}"#,
        );
        let (_, b_ce2) = post_json(
            addr,
            "/api/export",
            br#"{"mode":"single","host_id":"host","filename":"custom_take.json","bit_depth":24}"#,
        );
        let (_, b_ce3) = post_json(
            addr,
            "/api/export",
            br#"{"mode":"single","host_id":"host","filename":"custom_take","bit_depth":24}"#,
        );
        let cf1 = parse_json(std::str::from_utf8(&b_ce1).unwrap())
            .unwrap()
            .get("filename")
            .and_then(JsonValue::as_str)
            .unwrap()
            .to_string();
        let cf2 = parse_json(std::str::from_utf8(&b_ce2).unwrap())
            .unwrap()
            .get("filename")
            .and_then(JsonValue::as_str)
            .unwrap()
            .to_string();
        let cf3 = parse_json(std::str::from_utf8(&b_ce3).unwrap())
            .unwrap()
            .get("filename")
            .and_then(JsonValue::as_str)
            .unwrap()
            .to_string();
        assert_eq!(cf1, "custom_take.wav");
        assert_eq!(cf2, "custom_take_01.wav");
        assert_eq!(cf3, "custom_take_02.wav");

        // 6. Bounded bounce lineage (P28)
        let mut last_lin = String::new();
        for pass in 1..=6 {
            let body = format!(
                "{{\"mode\":\"single\",\"target_slot\":\"host\",\"host_id\":\"host\",\"label\":\"03_per_layer_squeeze_warmth_pass_{pass}\"}}"
            );
            let (hb, bb) = post_json(addr, "/api/bounce", body.as_bytes());
            assert!(hb.starts_with("HTTP/1.1 200 OK"));
            last_lin = parse_json(std::str::from_utf8(&bb).unwrap())
                .unwrap()
                .get("lineage")
                .and_then(JsonValue::as_str)
                .unwrap()
                .to_string();
        }
        assert!(
            last_lin.chars().count() <= MAX_LINEAGE_CHARS,
            "lineage exceeded {MAX_LINEAGE_CHARS} chars ({}): {last_lin}",
            last_lin.chars().count()
        );
        assert!(last_lin.starts_with("… -> "), "got: {last_lin}");
        assert!(
            last_lin.contains("pass_6 (#6)"),
            "missing latest hop in: {last_lin}"
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    fn has_balanced_parens(s: &str) -> bool {
        let mut depth = 0isize;
        for ch in s.chars() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth < 0 {
                        return false;
                    }
                }
                _ => {}
            }
        }
        depth == 0
    }

    #[test]
    fn bound_lineage_preserves_balanced_parentheses_across_deep_chimera_bounces() {
        let nested_1 = "((02_glass (#1) x 04_digital_fracture (#2)) -> 03_squeeze (#3) x (05_body (#1) x 06_dust (#2)) -> 09_lofi (#3)) -> body_x_drum_hits (#4)";
        for limit in [24, 36, 48, MAX_LINEAGE_CHARS, 120] {
            let bounded = bound_lineage(nested_1, limit);
            assert!(
                bounded.chars().count() <= limit,
                "limit={limit}: len={} in '{bounded}'",
                bounded.chars().count()
            );
            assert!(
                has_balanced_parens(&bounded),
                "unbalanced parens for limit={limit}: '{bounded}'"
            );
        }

        let exact_case = "(01_unedited (#1) -> 02_glass (#2) x 04_digital_fracture (#3)) -> body_x_drum_hits (#4)";
        let out = bound_lineage(exact_case, 60);
        assert!(has_balanced_parens(&out), "unbalanced: '{out}'");
        assert!(out.contains("body_x_drum_hits (#4)"), "got: '{out}'");
        assert!(out.contains("01_unedited"), "lost host head: '{out}'");
        assert!(out.contains("04_digital"), "lost donor head: '{out}'");
    }

    #[test]
    fn bound_lineage_preserves_dual_parents_across_three_pass_and_post_merge_chains() {
        // 3-pass dual-parent Chimera lineage with '+' and 'x' separators
        let plus_case = "(HostPassLongTake_v2 (#1) + LoFi Body (#2)) -> Chimera Fusion (#3)";
        let out_plus = bound_lineage(plus_case, 58);
        assert!(
            out_plus.chars().count() <= 58 && has_balanced_parens(&out_plus),
            "out_plus={out_plus}"
        );
        assert!(out_plus.contains("HostPass"), "got: '{out_plus}'");
        assert!(out_plus.contains("LoFi Body (#2)"), "got: '{out_plus}'");
        assert!(
            out_plus.contains("Chimera Fusion (#3)"),
            "got: '{out_plus}'"
        );

        let x_case =
            "(HostSculpt_LongName_Take01 (#1) x DonorBody_LongName (#2)) -> Chimera Fusion (#3)";
        let out_x = bound_lineage(x_case, MAX_LINEAGE_CHARS);
        assert!(
            out_x.chars().count() <= MAX_LINEAGE_CHARS && has_balanced_parens(&out_x),
            "out_x={out_x}"
        );
        assert!(out_x.contains("HostSculpt"), "got: '{out_x}'");
        assert!(out_x.contains("DonorBody"), "got: '{out_x}'");
        assert!(out_x.contains("Chimera Fusion (#3)"), "got: '{out_x}'");

        // Multi-hop post-merge chain: ((A -> B) x (C -> D)) -> Chimera (#3) -> Tilt (#4)
        let multi_hop = "((AlphaBranchName (#1) -> BetaPass (#2)) × (GammaBranchName (#1) -> DeltaPass (#2))) -> Chimera (#3) -> Tilt (#4)";
        let out_multi_72 = bound_lineage(multi_hop, MAX_LINEAGE_CHARS);
        assert!(
            out_multi_72.chars().count() <= MAX_LINEAGE_CHARS && has_balanced_parens(&out_multi_72),
            "out_multi_72={out_multi_72}"
        );
        assert!(out_multi_72.contains("Alpha"), "got: '{out_multi_72}'");
        assert!(out_multi_72.contains("Gamma"), "got: '{out_multi_72}'");
        assert!(
            out_multi_72.contains("Chimera (#3) -> Tilt (#4)"),
            "got: '{out_multi_72}'"
        );

        // Medium budget keeps both parents alongside full post-merge chain
        let out_multi_44 = bound_lineage(multi_hop, 44);
        assert!(
            out_multi_44.chars().count() <= 44 && has_balanced_parens(&out_multi_44),
            "out_multi_44={out_multi_44}"
        );
        assert!(out_multi_44.contains("Alph"), "got: '{out_multi_44}'");
        assert!(out_multi_44.contains("Gamm"), "got: '{out_multi_44}'");
        assert!(
            out_multi_44.contains("Chimera (#3) -> Tilt (#4)"),
            "got: '{out_multi_44}'"
        );

        // Tighter budget drops earlier post-merge hop while keeping both parents + latest hop
        let out_multi_36 = bound_lineage(multi_hop, 36);
        assert!(
            out_multi_36.chars().count() <= 36 && has_balanced_parens(&out_multi_36),
            "out_multi_36={out_multi_36}"
        );
        assert!(out_multi_36.contains("Alpha"), "got: '{out_multi_36}'");
        assert!(out_multi_36.contains("Gamma"), "got: '{out_multi_36}'");
        assert!(out_multi_36.contains("Tilt (#4)"), "got: '{out_multi_36}'");
        assert!(
            !out_multi_36.contains("Chimera (#3)"),
            "got: '{out_multi_36}'"
        );
    }

    #[test]
    fn post_analyze_rejects_directory_with_http_400_and_bounce_preserves_unbounced_parent() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_r15_dir_lin_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let (addr, _state) = start_test_server(&tmp_dir);

        let dir_str = tmp_dir.to_string_lossy().to_string();
        let req_dir = format!("{{\"path\":{},\"slot\":\"host\"}}", json_str(&dir_str));
        let (h_dir, b_dir) = post_json(addr, "/api/analyze", req_dir.as_bytes());
        assert!(h_dir.starts_with("HTTP/1.1 400"), "got: {h_dir}");
        let err_dir = parse_json(std::str::from_utf8(&b_dir).unwrap())
            .unwrap()
            .get("error")
            .and_then(JsonValue::as_str)
            .unwrap()
            .to_string();
        assert!(
            err_dir.contains("is a directory, not an audio file"),
            "got: {err_dir}"
        );

        // Load host and donor, bounce host once, then Chimera bounce with unbounced donor
        post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner1","slot":"host","max_seconds":0.3}"#,
        );
        post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner2","slot":"donor","max_seconds":0.3}"#,
        );
        post_json(
            addr,
            "/api/bounce",
            br#"{"mode":"single","target_slot":"host","host_id":"host","label":"HostWarm (#1)"}"#,
        );
        let (h_chim, b_chim) = post_json(
            addr,
            "/api/bounce",
            br#"{"mode":"chimera","target_slot":"host","host_id":"host","donor_id":"donor","label":"Chimera Fusion"}"#,
        );
        assert!(h_chim.starts_with("HTTP/1.1 200 OK"), "got: {h_chim}");
        let lin_chim = parse_json(std::str::from_utf8(&b_chim).unwrap())
            .unwrap()
            .get("lineage")
            .and_then(JsonValue::as_str)
            .unwrap()
            .to_string();
        assert!(
            lin_chim.contains("HostWarm")
                && lin_chim.contains("corner2")
                && lin_chim.contains("Chimera Fusion"),
            "expected both bounced host and unbounced donor in lineage, got: '{lin_chim}'"
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn is_supported_audio_ext_accepts_all_eleven_formats() {
        for ext in [
            "wav", "m4a", "mp4", "flac", "aif", "aiff", "mp3", "caf", "ogg", "opus", "aac",
        ] {
            assert!(
                is_supported_audio_ext(Path::new(&format!("clip.{ext}"))),
                "expected .{ext} to be supported"
            );
            assert!(
                is_supported_audio_ext(Path::new(&format!("CLIP.{}", ext.to_ascii_uppercase()))),
                "expected uppercase .{} to be supported",
                ext.to_ascii_uppercase()
            );
        }
        assert!(!is_supported_audio_ext(Path::new("notes.txt")));
        assert!(!is_supported_audio_ext(Path::new("patch.json")));
    }

    #[test]
    fn round6_strict_validation_quantized_preview_layer_mask_sync_and_telemetry() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_r6_m3a_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let (addr, _state) = start_test_server(&tmp_dir);

        // 1. Analyze returns both PCM-matched profile.band_energy_histogram and ir_band_energy_histogram
        let (h_a, b_a) = post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner2","slot":"host","max_seconds":0.35}"#,
        );
        assert!(h_a.starts_with("HTTP/1.1 200 OK"));
        let slot_a = parse_json(std::str::from_utf8(&b_a).unwrap()).unwrap();
        assert_eq!(
            slot_a
                .get("ir_band_energy_histogram")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            48
        );
        assert_eq!(
            slot_a
                .get("profile")
                .and_then(|p| p.get("band_energy_histogram"))
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            48
        );

        // 2. Strict HTTP 400 validation across preview, export, export-stems, export-stems-zip, bounce
        for ep in [
            "/api/preview",
            "/api/export",
            "/api/export-stems",
            "/api/export-stems-zip",
            "/api/bounce",
        ] {
            for bad_body in [
                br#"[1, 2, 3]"#.as_slice(),
                br#"{"host_id":"host","unknown_root_key":1}"#.as_slice(),
                br#"{"host_id":"host","params":{"unknown_param":1}}"#.as_slice(),
                br#"{"host_id":"host","params":{"output_gain_db":"loud"}}"#.as_slice(),
                br#"{"host_id":"host","params":{"bypass_ceiling":"yes"}}"#.as_slice(),
                br#"{"host_id":"host","chimera":{"bogus_chimera":0.5}}"#.as_slice(),
                br#"{"host_id":"host","layer_mask":{"bogus":true}}"#.as_slice(),
                br#"{"host_id":"host","layer_mask":{"tonal":"yes"}}"#.as_slice(),
                br#"{"host_id":"host","bypassed":{"unknown":true}}"#.as_slice(),
                br#"{"host_id":"host","solo_tonal":"yes"}"#.as_slice(),
                br#"{"host_id":"host","bit_depth":8}"#.as_slice(),
                br#"{"host_id":"host","bit_depth":"24f"}"#.as_slice(),
            ] {
                let (h, b) = post_json(addr, ep, bad_body);
                assert!(
                    h.starts_with("HTTP/1.1 400"),
                    "expected 400 on {ep} for {}, got {h}: {}",
                    String::from_utf8_lossy(bad_body),
                    String::from_utf8_lossy(&b)
                );
                let j = parse_json(std::str::from_utf8(&b).unwrap()).unwrap();
                assert!(j.get("error").and_then(JsonValue::as_str).is_some());
            }
        }

        // Null optional fields are accepted cleanly (200 OK)
        let (h_nulls, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"host_id":"host","params":null,"preset":null,"recipe":null,"chimera":null,"bypassed":null,"layer_mask":null,"bit_depth":null}"#,
        );
        assert!(h_nulls.starts_with("HTTP/1.1 200 OK"), "{h_nulls}");

        // 3. Post-quantization headers on POST /api/preview (16-bit vs 32-bit at +12 dB bypass_ceiling)
        let (h_p16, b_p16) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"host_id":"host","bit_depth":16,"params":{"output_gain_db":12.0,"bypass_ceiling":true}}"#,
        );
        assert!(h_p16.starts_with("HTTP/1.1 200 OK"));
        let peak16: f64 = header_value(&h_p16, "X-Output-Peak-Dbfs")
            .unwrap()
            .parse()
            .unwrap();
        let pre16: f64 = header_value(&h_p16, "X-Pre-Ceiling-Peak-Dbfs")
            .unwrap()
            .parse()
            .unwrap();
        let clipped16: usize = header_value(&h_p16, "X-Clipped-Samples")
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            peak16 <= 0.01,
            "16-bit quantized preview peak must be <= 0 dBFS, got {peak16}"
        );
        assert!(
            pre16 > 1.0,
            "pre-ceiling float peak should remain > 1 dBFS, got {pre16}"
        );
        assert!(clipped16 > 0, "expected clipped samples on 16-bit +12 dB");
        let tel16 = parse_json(std::str::from_utf8(&b_p16).unwrap()).unwrap();
        assert!(
            tel16
                .get("output_peak_dbfs")
                .and_then(JsonValue::as_f64)
                .unwrap()
                <= 0.01
        );
        assert_eq!(
            tel16.get("clipped_samples").and_then(JsonValue::as_f64),
            Some(clipped16 as f64)
        );

        let (h_p32, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"host_id":"host","bit_depth":"32f","params":{"output_gain_db":12.0,"bypass_ceiling":true}}"#,
        );
        assert!(h_p32.starts_with("HTTP/1.1 200 OK"));
        let peak32: f64 = header_value(&h_p32, "X-Output-Peak-Dbfs")
            .unwrap()
            .parse()
            .unwrap();
        let clipped32: usize = header_value(&h_p32, "X-Clipped-Samples")
            .unwrap()
            .parse()
            .unwrap();
        assert!(peak32 > 1.0, "32f peak should exceed 0 dBFS, got {peak32}");
        assert_eq!(clipped32, 0);

        // 4. active_layer_mask persistence via /api/patch -> /api/preview
        let (h_pm, b_pm) = post_json(
            addr,
            "/api/patch",
            br#"{"preset":"07_psycho_dissonance_sublock","layer_mask":{"tonal":true,"transients":false,"dust":false},"params":{"macros":{"blend_clash":0.35},"psycho":{"dissonance_gravity":0.75}}}"#,
        );
        assert!(h_pm.starts_with("HTTP/1.1 200 OK"));
        let j_pm = parse_json(std::str::from_utf8(&b_pm).unwrap()).unwrap();
        assert_eq!(
            j_pm.get("layer_mask")
                .and_then(|m| m.get("transients"))
                .and_then(JsonValue::as_bool),
            Some(false)
        );
        assert!(
            j_pm.get("macros")
                .and_then(|m| m.get("blend_clash"))
                .is_none(),
            "canonical HTTP patch JSON must omit macros.blend_clash"
        );
        assert!(
            j_pm.get("macros").and_then(|m| m.get("sub_lock")).is_none(),
            "canonical HTTP patch JSON must omit macros.sub_lock"
        );
        assert_eq!(
            j_pm.get("psycho")
                .and_then(|p| p.get("dissonance_gravity"))
                .and_then(JsonValue::as_f64),
            Some(0.35)
        );
        assert_eq!(
            j_pm.get("psycho")
                .and_then(|p| p.get("sub_clean_strength"))
                .and_then(JsonValue::as_f64),
            Some(1.0)
        );

        let (h_gp, b_gp) =
            http_exchange(addr, b"GET /api/patch HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(h_gp.starts_with("HTTP/1.1 200 OK"));
        let j_gp = parse_json(std::str::from_utf8(&b_gp).unwrap()).unwrap();
        assert_eq!(
            j_gp.get("layer_mask")
                .and_then(|m| m.get("dust"))
                .and_then(JsonValue::as_bool),
            Some(false)
        );

        let (h_prev_mask, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"host_id":"host"}"#,
        );
        assert!(h_prev_mask.starts_with("HTTP/1.1 200 OK"));
        let r_vals: Vec<f64> = header_value(&h_prev_mask, "X-Sculpted-Ratios")
            .unwrap()
            .split(',')
            .map(|s| s.parse::<f64>().unwrap())
            .collect();
        assert_eq!(r_vals[1], 0.0, "persisted layer_mask must mute transients");
        assert_eq!(r_vals[2], 0.0, "persisted layer_mask must mute dust");

        // 5. sub_lr_correlation dynamically tracks sub_clean_cutoff_hz
        // Upload stereo buffer with correlated 60 Hz sub and decorrelated (anti-phase) 130 Hz bass
        let sr = 44_100u32;
        let len = 16_384usize;
        let mut left = Vec::with_capacity(len);
        let mut right = Vec::with_capacity(len);
        for n in 0..len {
            let t = n as f64 / sr as f64;
            let s60 = 0.25 * (2.0 * std::f64::consts::PI * 60.0 * t).sin();
            let s130 = 0.45 * (2.0 * std::f64::consts::PI * 130.0 * t).sin();
            left.push(s60 + s130);
            right.push(s60 - s130);
        }
        let st_wav = audio_io::encode_wav_bytes(
            &AudioBuffer {
                sample_rate: sr,
                channels: vec![left, right],
            },
            ExportBitDepth::Float32,
        )
        .unwrap();
        let req_up = format!(
            "POST /api/upload?slot=stereo_sub&name=stereo_sub.wav HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n",
            st_wav.len()
        );
        let mut raw_up = req_up.into_bytes();
        raw_up.extend_from_slice(&st_wav);
        let (h_sup, _) = http_exchange(addr, &raw_up);
        assert!(h_sup.starts_with("HTTP/1.1 200 OK"));

        let (h_c90, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"mode":"single","host_id":"stereo_sub","params":{"psycho":{"sub_clean_cutoff_hz":90.0}}}"#,
        );
        let corr_90: f64 = header_value(&h_c90, "X-Output-Sub-Lr-Corr")
            .unwrap()
            .parse()
            .unwrap();
        let (h_c160, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"mode":"single","host_id":"stereo_sub","params":{"psycho":{"sub_clean_cutoff_hz":160.0}}}"#,
        );
        let corr_160: f64 = header_value(&h_c160, "X-Output-Sub-Lr-Corr")
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            corr_90 > 0.8 && corr_160 < 0.0,
            "expected sub_lr_correlation to track sub_clean_cutoff_hz: corr_90={corr_90}, corr_160={corr_160}"
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn round8_missing_file_band_lr_input_corr_and_preclamp_warnings() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_r8_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let (addr, _state) = start_test_server(&tmp_dir);

        // 1. /api/presets includes chord_sublock alias on 07_psycho_dissonance_sublock
        let (_, body_p) = http_exchange(
            addr,
            b"GET /api/presets HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        let presets_json = parse_json(std::str::from_utf8(&body_p).unwrap()).unwrap();
        let p07 = presets_json
            .get("presets")
            .and_then(JsonValue::as_array)
            .unwrap()
            .iter()
            .find(|p| {
                p.get("slug").and_then(JsonValue::as_str) == Some("07_psycho_dissonance_sublock")
            })
            .unwrap();
        let aliases07: Vec<&str> = p07
            .get("aliases")
            .and_then(JsonValue::as_array)
            .unwrap()
            .iter()
            .filter_map(JsonValue::as_str)
            .collect();
        assert_eq!(aliases07, vec!["chord_sublock", "sublock"]);

        // 2. Missing file on POST /api/analyze emits explicit "Audio file not found: '<path>'"
        let missing_path = tmp_dir.join("definitely_missing_take.wav");
        let missing_str = missing_path.to_string_lossy().to_string();
        let req_missing = format!("{{\"path\":{},\"slot\":\"host\"}}", json_str(&missing_str));
        let (h_miss, b_miss) = post_json(addr, "/api/analyze", req_missing.as_bytes());
        assert!(h_miss.starts_with("HTTP/1.1 400"));
        let err_miss = parse_json(std::str::from_utf8(&b_miss).unwrap())
            .unwrap()
            .get("error")
            .and_then(JsonValue::as_str)
            .unwrap()
            .to_string();
        assert_eq!(err_miss, format!("Audio file not found: '{missing_str}'"));

        // 3. Stereo upload & GET /api/slots emit band_bandwidth_hz, band_lr_correlation, band_lr_energy_weights
        let sr = 44_100u32;
        let len = 16_384usize;
        let mut left = Vec::with_capacity(len);
        let mut right = Vec::with_capacity(len);
        for n in 0..len {
            let t = n as f64 / sr as f64;
            let s60 = 0.25 * (2.0 * std::f64::consts::PI * 60.0 * t).sin();
            let s130 = 0.45 * (2.0 * std::f64::consts::PI * 130.0 * t).sin();
            left.push(s60 + s130);
            right.push(s60 - s130);
        }
        let st_wav = audio_io::encode_wav_bytes(
            &AudioBuffer {
                sample_rate: sr,
                channels: vec![left, right],
            },
            ExportBitDepth::Float32,
        )
        .unwrap();
        let req_up = format!(
            "POST /api/upload?slot=host&name=stereo_sub.wav HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n",
            st_wav.len()
        );
        let mut raw_up = req_up.into_bytes();
        raw_up.extend_from_slice(&st_wav);
        let (h_up, b_up) = http_exchange(addr, &raw_up);
        assert!(h_up.starts_with("HTTP/1.1 200 OK"));
        let slot_up = parse_json(std::str::from_utf8(&b_up).unwrap()).unwrap();
        assert_eq!(
            slot_up
                .get("band_bandwidth_hz")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            48
        );
        assert_eq!(
            slot_up
                .get("band_lr_correlation")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            48
        );
        assert_eq!(
            slot_up
                .get("band_lr_energy_weights")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            48
        );

        let (h_slots, b_slots) =
            http_exchange(addr, b"GET /api/slots HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(h_slots.starts_with("HTTP/1.1 200 OK"));
        let slots_arr = parse_json(std::str::from_utf8(&b_slots).unwrap())
            .unwrap()
            .get("slots")
            .and_then(JsonValue::as_array)
            .unwrap()
            .to_vec();
        assert!(slots_arr[0].get("band_bandwidth_hz").is_some());
        assert!(slots_arr[0].get("band_lr_correlation").is_some());
        assert!(slots_arr[0].get("band_lr_energy_weights").is_some());

        // 4. X-Input-Sub-Lr-Corr and input_sub_lr_correlation dynamically track sub_clean_cutoff_hz
        let (h_in90, b_in90) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"mode":"single","host_id":"host","params":{"psycho":{"sub_clean_cutoff_hz":90.0,"sub_clean_strength":1.0,"sub_mono_fold":true}}}"#,
        );
        assert!(h_in90.starts_with("HTTP/1.1 200 OK"));
        let expose = header_value(&h_in90, "Access-Control-Expose-Headers").unwrap();
        assert!(expose.contains("X-Input-Sub-Lr-Corr"));
        let in90: f64 = header_value(&h_in90, "X-Input-Sub-Lr-Corr")
            .unwrap()
            .parse()
            .unwrap();
        let j_in90 = parse_json(std::str::from_utf8(&b_in90).unwrap()).unwrap();
        let json_in90 = j_in90
            .get("sculpted_profile")
            .and_then(|p| p.get("input_sub_lr_correlation"))
            .and_then(JsonValue::as_f64)
            .unwrap();
        assert!((in90 - json_in90).abs() < 1e-3);
        assert!(
            in90 > 0.8,
            "expected <90 Hz input sub corr > 0.8, got {in90}"
        );

        let (h_in160, b_in160) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"mode":"single","host_id":"host","params":{"psycho":{"sub_clean_cutoff_hz":160.0,"sub_clean_strength":1.0,"sub_mono_fold":true}}}"#,
        );
        assert!(h_in160.starts_with("HTTP/1.1 200 OK"));
        let in160: f64 = header_value(&h_in160, "X-Input-Sub-Lr-Corr")
            .unwrap()
            .parse()
            .unwrap();
        let out160: f64 = header_value(&h_in160, "X-Output-Sub-Lr-Corr")
            .unwrap()
            .parse()
            .unwrap();
        let j_in160 = parse_json(std::str::from_utf8(&b_in160).unwrap()).unwrap();
        let json_in160 = j_in160
            .get("sculpted_profile")
            .and_then(|p| p.get("input_sub_lr_correlation"))
            .and_then(JsonValue::as_f64)
            .unwrap();
        assert!((in160 - json_in160).abs() < 1e-3);
        assert!(
            in160 < 0.0 && out160 > 0.8,
            "expected <160 Hz input corr < 0 and mono-folded output > 0.8: in160={in160}, out160={out160}"
        );

        // 5. Pre-clamp parameter warnings on /api/preview, /api/export, and /api/bounce (SculptParams + ChimeraParams)
        let (h_pw, b_pw) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"mode":"single","host_id":"host","params":{"macros":{"pitch_shift_erb":999.0},"nonlinear":{"squeeze_amount":2.5,"body_squeeze":-0.25}}}"#,
        );
        assert!(h_pw.starts_with("HTTP/1.1 200 OK"));
        let pw_hdr = header_value(&h_pw, "X-Sculpt-Warnings").unwrap();
        assert!(pw_hdr
            .contains("pitch_shift_erb value 999 exceeds nominal bounds without extreme_physics"));
        assert!(pw_hdr.contains("squeeze_amount value 2.5 exceeds fixed bounds"));
        assert!(pw_hdr.contains("body_squeeze value -0.25 exceeds fixed bounds"));
        let pw_json = parse_json(std::str::from_utf8(&b_pw).unwrap()).unwrap();
        assert_eq!(
            pw_json
                .get("warnings")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            3
        );

        // Load donor and check ChimeraParams + extreme_physics warnings on /api/export and /api/bounce
        post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner2","slot":"donor","max_seconds":0.3}"#,
        );
        let (h_ew, b_ew) = post_json(
            addr,
            "/api/export",
            br#"{"mode":"chimera","host_id":"host","donor_id":"donor","bit_depth":24,"params":{"extreme_physics":true,"nonlinear":{"warmth_drive":99.0}},"chimera":{"body_from_donor":1.5}}"#,
        );
        assert!(h_ew.starts_with("HTTP/1.1 200 OK"));
        let ew_hdr = header_value(&h_ew, "X-Sculpt-Warnings").unwrap();
        assert!(ew_hdr
            .contains("warmth_drive value 99 exceeds extreme bounds [0 .. 12]; clamping to 12"));
        assert!(ew_hdr
            .contains("body_from_donor value 1.5 exceeds fixed bounds [0 .. 1]; clamping to 1"));
        let ew_json = parse_json(std::str::from_utf8(&b_ew).unwrap()).unwrap();
        assert_eq!(
            ew_json
                .get("warnings")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            2
        );

        let (h_bw, b_bw) = post_json(
            addr,
            "/api/bounce",
            br#"{"target_slot":"host","mode":"chimera","host_id":"host","donor_id":"donor","params":{"macros":{"pitch_shift_erb":999.0}},"chimera":{"dust_from_donor":-0.5}}"#,
        );
        assert!(h_bw.starts_with("HTTP/1.1 200 OK"));
        let bw_hdr = header_value(&h_bw, "X-Sculpt-Warnings").unwrap();
        assert!(bw_hdr
            .contains("pitch_shift_erb value 999 exceeds nominal bounds without extreme_physics"));
        assert!(bw_hdr
            .contains("dust_from_donor value -0.5 exceeds fixed bounds [0 .. 1]; clamping to 0"));
        let bw_json = parse_json(std::str::from_utf8(&b_bw).unwrap()).unwrap();
        assert_eq!(
            bw_json
                .get("warnings")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            2
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn round12_pcm_telemetry_parity_sync_patch_and_absolute_exports() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_r12_m1_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let (addr, state) = start_test_server(&tmp_dir);

        // 1. Absolute exports_dir resolution on relative path
        let rel_name = format!("target/sacredwaves_rel_exports_test_{}", std::process::id());
        let rel_state = WorkbenchState::new(PathBuf::from(&rel_name));
        assert!(
            rel_state.exports_dir.is_absolute(),
            "expected absolute exports_dir, got {:?}",
            rel_state.exports_dir
        );
        let _ = fs::remove_dir_all(&rel_state.exports_dir);

        // 2. Analyze vs identity preview parity on >0 dBFS peak buffer
        let sr = 44_100u32;
        let len = 8_192usize;
        let mut samples = Vec::with_capacity(len);
        for n in 0..len {
            let t = n as f64 / sr as f64;
            samples.push(
                1.25 * (2.0 * std::f64::consts::PI * 65.0 * t).sin()
                    + 0.35 * (2.0 * std::f64::consts::PI * 660.0 * t).sin(),
            );
        }
        let hot_wav =
            audio_io::encode_wav_bytes(&AudioBuffer::mono(sr, samples), ExportBitDepth::Float32)
                .unwrap();
        let req_up = format!(
            "POST /api/upload?slot=hot_host&name=hot.wav HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n",
            hot_wav.len()
        );
        let mut raw_up = req_up.into_bytes();
        raw_up.extend_from_slice(&hot_wav);
        let (h_up, b_up) = http_exchange(addr, &raw_up);
        assert!(h_up.starts_with("HTTP/1.1 200 OK"));
        let slot_j = parse_json(std::str::from_utf8(&b_up).unwrap()).unwrap();
        assert_eq!(
            slot_j.get("energy_estimator").and_then(JsonValue::as_str),
            Some("time_domain_pcm")
        );
        assert!(slot_j.get("ir_profile").is_some());
        assert!(slot_j.get("ir_layer_histograms").is_some());
        assert!(slot_j.get("ir_band_energy_histogram").is_some());

        let (h_prev, b_prev) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"host_id":"hot_host","mode":"single","params":{}}"#,
        );
        assert!(h_prev.starts_with("HTTP/1.1 200 OK"));
        let prev_j = parse_json(std::str::from_utf8(&b_prev).unwrap()).unwrap();

        let slot_prof = slot_j.get("profile").unwrap();
        let prev_prof = prev_j.get("sculpted_profile").unwrap();
        let prev_ratios = prev_j
            .get("sculpted_ratios")
            .and_then(JsonValue::as_array)
            .unwrap();
        for (idx, field) in [
            "tonal_energy_ratio",
            "transient_energy_ratio",
            "dust_energy_ratio",
            "roughness_index",
        ]
        .iter()
        .enumerate()
        {
            let a = slot_prof.get(field).and_then(JsonValue::as_f64).unwrap();
            let b = prev_ratios[idx].as_f64().unwrap();
            assert!((a - b).abs() < 1e-5, "{field}: analyze={a} vs preview={b}");
        }
        for (s_field, p_field) in [
            ("mean_erb_centroid", "centroid_erb"),
            ("spectral_spread_erb", "spread_erb"),
            ("drift_volatility", "drift_volatility"),
            ("sub_bass_ratio", "sub_bass_ratio"),
            ("transient_density_hz", "transient_density_hz"),
            ("sub_lr_correlation", "sub_lr_correlation"),
        ] {
            let a = slot_prof.get(s_field).and_then(JsonValue::as_f64).unwrap();
            let b = prev_prof.get(p_field).and_then(JsonValue::as_f64).unwrap();
            assert!(
                (a - b).abs() < 1e-3,
                "{s_field}: analyze={a} vs preview={b}"
            );
        }
        let s_hist = slot_prof
            .get("band_energy_histogram")
            .and_then(JsonValue::as_array)
            .unwrap();
        let p_hist = prev_j
            .get("sculpted_histogram")
            .and_then(JsonValue::as_array)
            .unwrap();
        for (i, (sa, pb)) in s_hist.iter().zip(p_hist.iter()).enumerate() {
            let a = sa.as_f64().unwrap();
            let b = pb.as_f64().unwrap();
            assert!(
                (a - b).abs() < 1e-5,
                "hist[{i}]: analyze={a} vs preview={b}"
            );
        }
        for layer in ["tonal", "transients", "dust"] {
            let sa = slot_j
                .get("layer_histograms")
                .and_then(|lh| lh.get(layer))
                .and_then(JsonValue::as_array)
                .unwrap();
            let pb = prev_j
                .get("layer_histograms")
                .and_then(|lh| lh.get(layer))
                .and_then(JsonValue::as_array)
                .unwrap();
            for (i, (a, b)) in sa.iter().zip(pb.iter()).enumerate() {
                let va = a.as_f64().unwrap();
                let vb = b.as_f64().unwrap();
                assert!((va - vb).abs() < 1e-5, "layer {layer}[{i}]: {va} vs {vb}");
            }
        }

        // 3. sync_patch validation & bidirectional commit without clobbering on omitted/false
        let (h_bad_sp, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"host_id":"hot_host","sync_patch":"yes"}"#,
        );
        assert!(h_bad_sp.starts_with("HTTP/1.1 400"));

        assert_eq!(state.active_patch_version.load(Ordering::SeqCst), 0);
        let (h_no_sync, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"host_id":"hot_host","sync_patch":false,"params":{"output_gain_db":-2.0}}"#,
        );
        assert!(h_no_sync.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(
            header_value(&h_no_sync, "X-Active-Patch-Version"),
            Some("0")
        );
        assert_eq!(state.active_patch_version.load(Ordering::SeqCst), 0);

        let (h_sync, _) = post_json(
            addr,
            "/api/preview?telemetry=json",
            br#"{"host_id":"hot_host","sync_patch":true,"solo_tonal":true,"params":{"output_gain_db":-3.5}}"#,
        );
        assert!(h_sync.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(header_value(&h_sync, "X-Active-Patch-Version"), Some("1"));
        let (h_gp, b_gp) =
            http_exchange(addr, b"GET /api/patch HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(h_gp.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(header_value(&h_gp, "X-Active-Patch-Version"), Some("1"));
        let jp = parse_json(std::str::from_utf8(&b_gp).unwrap()).unwrap();
        assert_eq!(
            jp.get("output_gain_db").and_then(JsonValue::as_f64),
            Some(-3.5)
        );
        assert_eq!(
            jp.get("layer_mask")
                .and_then(|m| m.get("transients"))
                .and_then(JsonValue::as_bool),
            Some(false)
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn resolve_export_preset_tag_falls_back_past_null_or_empty_recipe() {
        let null_recipe =
            parse_json(r#"{"mode":"chimera","recipe":null,"preset":"09_dusty_lofi_cassette"}"#)
                .unwrap();
        assert_eq!(
            resolve_export_preset_tag(&null_recipe, "chimera"),
            "09_dusty_lofi_cassette"
        );

        let blank_recipe =
            parse_json(r#"{"mode":"chimera","recipe":"   ","preset":"02_inharmonic_glass_bell"}"#)
                .unwrap();
        assert_eq!(
            resolve_export_preset_tag(&blank_recipe, "chimera"),
            "02_inharmonic_glass_bell"
        );

        let both_null = parse_json(r#"{"mode":"chimera","recipe":null,"preset":null}"#).unwrap();
        assert_eq!(resolve_export_preset_tag(&both_null, "chimera"), "chimera");

        let explicit_recipe = parse_json(
            r#"{"mode":"chimera","recipe":"body_x_drum_hits","preset":"09_dusty_lofi_cassette"}"#,
        )
        .unwrap();
        assert_eq!(
            resolve_export_preset_tag(&explicit_recipe, "chimera"),
            "body_x_drum_hits"
        );
    }

    #[test]
    fn validate_mode_value_and_routes_enforce_strict_bad_request() {
        assert_eq!(validate_mode_value(None).unwrap(), None);
        assert_eq!(validate_mode_value(Some(&JsonValue::Null)).unwrap(), None);
        assert_eq!(
            validate_mode_value(Some(&JsonValue::String("single".into()))).unwrap(),
            Some("single")
        );
        assert_eq!(
            validate_mode_value(Some(&JsonValue::String("CHIMERA".into()))).unwrap(),
            Some("chimera")
        );
        for bad in [
            JsonValue::String("invalid_mode".into()),
            JsonValue::String(String::new()),
            JsonValue::String(" single".into()),
            JsonValue::Number(1.0),
            JsonValue::Bool(true),
            JsonValue::Array(Vec::new()),
            JsonValue::Object(Vec::new()),
        ] {
            assert!(
                validate_mode_value(Some(&bad)).is_err(),
                "expected invalid mode for {bad:?}"
            );
        }

        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_r18_mode_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let (addr, state) = start_test_server(&tmp_dir);

        post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner1","slot":"host","max_seconds":0.25}"#,
        );
        post_json(
            addr,
            "/api/analyze",
            br#"{"path":"demo:corner2","slot":"donor","max_seconds":0.25}"#,
        );

        for ep in [
            "/api/preview",
            "/api/export",
            "/api/export-stems",
            "/api/export_stems",
            "/api/export-stems-zip",
            "/api/export_stems_zip",
            "/api/patch",
            "/api/bounce",
        ] {
            let (h_bad_str, b_bad_str) =
                post_json(addr, ep, br#"{"mode":"invalid_mode","host_id":"host"}"#);
            assert!(
                h_bad_str.starts_with("HTTP/1.1 400"),
                "expected 400 on {ep}: {h_bad_str}"
            );
            let err_str = parse_json(std::str::from_utf8(&b_bad_str).unwrap())
                .unwrap()
                .get("error")
                .and_then(JsonValue::as_str)
                .unwrap()
                .to_string();
            assert!(err_str.contains("invalid mode"), "got {err_str}");

            let (h_bad_num, _) = post_json(addr, ep, br#"{"mode":42,"host_id":"host"}"#);
            assert!(
                h_bad_num.starts_with("HTTP/1.1 400"),
                "expected 400 on {ep} for numeric mode: {h_bad_num}"
            );
        }

        let (h_get_bad, _) = http_exchange(
            addr,
            b"GET /api/export_stems_zip?slot=host&mode=bogus HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(h_get_bad.starts_with("HTTP/1.1 400"), "got {h_get_bad}");

        // Valid modes, null, and omitted mode with chimera continue returning 200 OK
        assert_eq!(state.active_patch_version.load(Ordering::SeqCst), 0);
        for (ep, body) in [
            (
                "/api/preview?telemetry=json",
                br#"{"mode":"single","host_id":"host"}"#.as_slice(),
            ),
            (
                "/api/preview?telemetry=json",
                br#"{"mode":"chimera","host_id":"host","donor_id":"donor"}"#.as_slice(),
            ),
            (
                "/api/preview?telemetry=json",
                br#"{"mode":null,"host_id":"host"}"#.as_slice(),
            ),
            (
                "/api/preview?telemetry=json",
                br#"{"host_id":"host","chimera":{"body_from_donor":0.5}}"#.as_slice(),
            ),
            (
                "/api/export_stems",
                br#"{"mode":"single","host_id":"host","base_name":"alias_stems"}"#.as_slice(),
            ),
            (
                "/api/export_stems_zip",
                br#"{"mode":"single","host_id":"host","base_name":"alias_zip"}"#.as_slice(),
            ),
        ] {
            let (h_ok, _) = post_json(addr, ep, body);
            assert!(
                h_ok.starts_with("HTTP/1.1 200 OK"),
                "expected 200 on {ep}: {h_ok}"
            );
        }
        let (h_get_ok, _) = http_exchange(
            addr,
            b"GET /api/export_stems_zip?slot=host&mode=single&base_name=alias_get HTTP/1.1\r\nHost: localhost\r\n\r\n",
        );
        assert!(h_get_ok.starts_with("HTTP/1.1 200 OK"), "got {h_get_ok}");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn bound_lineage_disambiguates_shared_ancestor_parent_branches_by_tail_hop() {
        let shared = "(02_inharmonic_glass_bell x 02_inharmonic_glass_bell -> LoFi Body (#2)) -> Chimera Fusion (#3)";
        let out = bound_lineage(shared, MAX_LINEAGE_CHARS);
        assert!(
            out.chars().count() <= MAX_LINEAGE_CHARS && has_balanced_parens(&out),
            "out={out}"
        );
        assert!(out.contains("02_inharmonic"), "missing root in '{out}'");
        assert!(
            out.contains("LoFi Body (#2)"),
            "expected diverging tail hop preserved in '{out}'"
        );
        assert!(
            out.contains("Chimera Fusion (#3)"),
            "missing merge hop in '{out}'"
        );

        let both_multi = "(02_inharmonic_glass_bell -> Warmth (#2) x 02_inharmonic_glass_bell -> LoFi Body (#2)) -> Chimera (#3)";
        let out_both = bound_lineage(both_multi, MAX_LINEAGE_CHARS);
        assert!(
            out_both.chars().count() <= MAX_LINEAGE_CHARS && has_balanced_parens(&out_both),
            "out_both={out_both}"
        );
        assert!(
            out_both.contains("Warmth (#2)") && out_both.contains("LoFi Body (#2)"),
            "expected both diverging tail hops preserved in '{out_both}'"
        );

        let tight = bound_lineage(shared, 54);
        assert!(
            tight.chars().count() <= 54 && has_balanced_parens(&tight),
            "tight={tight}"
        );
        assert!(
            tight.contains("…LoFi Body") || tight.contains("…-> LoFi Body"),
            "expected tail-preserving truncation in '{tight}'"
        );
    }

    #[test]
    fn abbreviate_branch_tail_uses_dual_ellipsis_and_bounds_lengths_0_to_30() {
        let branch = "02_inharmonic_glass_bell -> LoFi Body (#2)";
        for max_len in 0..=30 {
            let out = abbreviate_branch_tail(branch, max_len);
            let char_len = out.chars().count();
            assert!(
                char_len <= max_len,
                "max_len={max_len} exceeded: len={char_len}, out={out}"
            );
            assert!(
                has_balanced_parens(&out),
                "unbalanced parens for max_len={max_len}: {out}"
            );
            match max_len {
                0 => assert_eq!(out, ""),
                1 => assert_eq!(out, "…"),
                2 => assert!(out.starts_with('…') && !out.ends_with('…'), "out={out}"),
                3..=14 => assert!(
                    out.starts_with('…') && out.ends_with('…'),
                    "expected dual-ellipsis for max_len={max_len}, got {out}"
                ),
                _ => {}
            }
        }
        assert_eq!(abbreviate_branch_tail(branch, 10), "…LoFi Bod…");
        assert_eq!(abbreviate_branch_tail(branch, 13), "…LoFi Body…");
    }

    #[test]
    fn round29_post_patch_emits_range_clamp_warnings_and_clamps_chimera() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "sacredwaves_wb_r29_patch_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();
        let (addr, _state) = start_test_server(&tmp_dir);

        let (h_p1, b_p1) = post_json(
            addr,
            "/api/patch",
            br#"{"params":{"macros":{"sub_lock":2.5},"nonlinear":{"warmth_drive":8.5},"psycho":{"sub_clean_strength":2.5}},"chimera":{"body_from_donor":1.75,"dust_from_donor":-0.25}}"#,
        );
        assert!(h_p1.starts_with("HTTP/1.1 200 OK"), "got: {h_p1}");
        let hdr_warn = header_value(&h_p1, "X-Sculpt-Warnings").unwrap();
        assert!(hdr_warn.contains("JSON parameter 'nonlinear.warmth_drive' value 8.5 exceeds nominal bounds without extreme_physics [0 .. 4]; clamping to 4 (set \"extreme_physics\": true or pass --extreme for [0 .. 12])"));
        assert!(hdr_warn.contains("JSON parameter 'chimera.body_from_donor' value 1.75 exceeds fixed bounds [0 .. 1]; clamping to 1"));
        assert!(hdr_warn.contains("JSON parameter 'chimera.dust_from_donor' value -0.25 exceeds fixed bounds [0 .. 1]; clamping to 0"));
        assert!(!hdr_warn.contains("macros.sub_lock"));

        let j_p1 = parse_json(std::str::from_utf8(&b_p1).unwrap()).unwrap();
        let warnings = j_p1.get("warnings").and_then(JsonValue::as_array).unwrap();
        assert_eq!(warnings.len(), 4, "warnings: {warnings:?}");
        assert_eq!(
            j_p1.get("nonlinear")
                .and_then(|n| n.get("warmth_drive"))
                .and_then(JsonValue::as_f64),
            Some(4.0)
        );
        assert_eq!(
            j_p1.get("psycho")
                .and_then(|p| p.get("sub_clean_strength"))
                .and_then(JsonValue::as_f64),
            Some(1.0)
        );
        assert_eq!(
            j_p1.get("chimera")
                .and_then(|c| c.get("body_from_donor"))
                .and_then(JsonValue::as_f64),
            Some(1.0)
        );
        assert_eq!(
            j_p1.get("chimera")
                .and_then(|c| c.get("dust_from_donor"))
                .and_then(JsonValue::as_f64),
            Some(0.0)
        );

        // Bare Chimera fallback also emits range clamp warnings and stores clamped values.
        let (h_p2, b_p2) = post_json(addr, "/api/patch", br#"{"drift_from_donor":2.5}"#);
        assert!(h_p2.starts_with("HTTP/1.1 200 OK"), "got: {h_p2}");
        let j_p2 = parse_json(std::str::from_utf8(&b_p2).unwrap()).unwrap();
        let w2 = j_p2.get("warnings").and_then(JsonValue::as_array).unwrap();
        assert_eq!(w2.len(), 1, "warnings: {w2:?}");
        assert_eq!(
            w2[0].as_str().unwrap(),
            "JSON parameter 'chimera.drift_from_donor' value 2.5 exceeds fixed bounds [0 .. 1]; clamping to 1"
        );
        assert_eq!(
            j_p2.get("chimera")
                .and_then(|c| c.get("drift_from_donor"))
                .and_then(JsonValue::as_f64),
            Some(1.0)
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}

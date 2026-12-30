//! Command-line interface and local workbench launcher for SacredWaves deterministic audio sculpting.

use std::env;
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sacredwaves_core::audio_io;
use sacredwaves_core::demo_fixtures;
use sacredwaves_core::presets::{self, ParamRange};
use sacredwaves_core::resynth::{SubCleanLock, SynthesisOptions};
use sacredwaves_core::workbench_server;
use sacredwaves_core::{
    AlignmentMode, AnatomyOperator, AudioBuffer, ChimeraComposer, ChimeraParams,
    DefaultChimeraComposer, DefaultMacroExtractor, DefaultMorphologyDecomposer, DustLayer, EarGrid,
    ExportBitDepth, ExtractedMacroProfile, LayerMask, LayerWarmthState, MacroExtractor,
    MorphologyDecomposer, PartialPoint, PartialTrack, PhaseCoherentSynthesizer, SculptParams,
    SoundAnatomy, SynthesizeResult, TonalLayer, TransientEvent, TransientLayer,
    UnifiedAnatomyOperator,
};

const VERSION_STR: &str = concat!("sacredwaves ", env!("CARGO_PKG_VERSION"));
const TOOL_VERSION: &str = env!("CARGO_PKG_VERSION");
const DBFS_FLOOR: f64 = -300.0;

fn write_stdout_bytes(bytes: &[u8]) {
    let mut out = io::stdout().lock();
    if let Err(err) = out.write_all(bytes) {
        if err.kind() == io::ErrorKind::BrokenPipe {
            process::exit(0);
        }
        eprintln!("error: failed to write to stdout: {err}");
        process::exit(ExitKind::Runtime as i32);
    }
    if let Err(err) = out.flush() {
        if err.kind() == io::ErrorKind::BrokenPipe {
            process::exit(0);
        }
    }
}

fn write_stdout_str(s: &str) {
    write_stdout_bytes(s.as_bytes());
}

macro_rules! out_println {
    () => {
        write_stdout_str("\n")
    };
    ($($arg:tt)*) => {
        write_stdout_str(&format!("{}\n", format_args!($($arg)*)))
    };
}

macro_rules! out_print {
    ($($arg:tt)*) => {
        write_stdout_str(&format!("{}", format_args!($($arg)*)))
    };
}

const SUBCOMMANDS: &[&str] = &[
    "analyze",
    "sculpt",
    "chimera",
    "presets",
    "stems",
    "demo",
    "torture-suite",
    "inspect-ir",
    "serve",
    "help",
    "version",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExitKind {
    Runtime = 1,
    Usage = 2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CliError {
    kind: ExitKind,
    message: String,
    hint: Option<String>,
}

impl CliError {
    fn usage(message: impl Into<String>, hint: Option<String>) -> Self {
        Self {
            kind: ExitKind::Usage,
            message: message.into(),
            hint,
        }
    }

    fn runtime(message: impl Into<String>, hint: Option<String>) -> Self {
        Self {
            kind: ExitKind::Runtime,
            message: message.into(),
            hint,
        }
    }
}

struct ChannelMetrics {
    channel: usize,
    rms: f64,
    peak: f64,
    rms_dbfs: f64,
    peak_dbfs: f64,
    crest_factor_db: f64,
}

struct AudioMetrics {
    duration_sec: f64,
    total_samples: usize,
    rms: f64,
    peak: f64,
    rms_dbfs: f64,
    peak_dbfs: f64,
    crest_factor_db: f64,
    clipped_samples: usize,
    per_channel: Vec<ChannelMetrics>,
}

#[derive(Debug)]
struct ResolvedCorner {
    slug: &'static str,
    input_spec: String,
}

struct ManifestFixture {
    slug: String,
    path: String,
    provenance: &'static str,
    sample_rate: u32,
    channels: usize,
    duration_sec: f64,
    transient_count: usize,
    partial_count: usize,
    identity_null_db: f64,
    tonal_plus_transient_capture_db: f64,
    decompose_ms: u128,
}

struct ManifestRender {
    category: String,
    corner: String,
    preset: String,
    provenance: &'static str,
    output_path: String,
    duration_sec: f64,
    rms: f64,
    peak: f64,
    rms_dbfs: f64,
    peak_dbfs: f64,
    pre_ceiling_peak_dbfs: f64,
    crest_factor_db: f64,
    ceiling_samples: usize,
    limited_samples: usize,
    layer_percentages: [f64; 3],
    transient_count: usize,
    synthesize_ms: u128,
    render_ms: u128,
}

struct StemRenderInfo {
    layer: &'static str,
    output_path: String,
    metrics: AudioMetrics,
    ceiling_samples: usize,
    limited_samples: usize,
    over_0dbfs_samples: usize,
    pre_ceiling_peak_dbfs: f64,
}

struct DemoRenderInfo {
    name: &'static str,
    source: &'static str,
    preset: &'static str,
    output_path: String,
    metrics: AudioMetrics,
    ceiling_samples: usize,
    limited_samples: usize,
    over_0dbfs_samples: usize,
    pre_ceiling_peak_dbfs: f64,
    layer_percentages: [f64; 3],
    render_ms: u128,
}

const TORTURE_PRESET_SLUGS: &[&str] = &[
    "01_unedited_rebuild",
    "02_inharmonic_glass_bell",
    "03_per_layer_squeeze_warmth",
    "04_digital_fracture",
    "05_body_only",
    "06_dust_only",
    "06b_hits_only",
    "07_psycho_dissonance_sublock",
];

fn has_json_flag(args: &[String]) -> bool {
    for arg in args {
        if arg == "--" {
            break;
        }
        if arg == "--json" {
            return true;
        }
    }
    false
}

fn has_quiet_flag(args: &[String]) -> bool {
    for arg in args {
        if arg == "--" {
            break;
        }
        if matches!(arg.as_str(), "-q" | "--quiet") {
            return true;
        }
    }
    false
}

#[derive(Default)]
struct JsonStderrBuf {
    warnings: Vec<String>,
    notes: Vec<String>,
}

thread_local! {
    static JSON_STDERR_LINES_BUF: std::cell::RefCell<Option<JsonStderrBuf>> =
        const { std::cell::RefCell::new(None) };
}

struct JsonStderrGuard {
    active: bool,
}

impl JsonStderrGuard {
    fn enter(active: bool) -> Self {
        if active {
            JSON_STDERR_LINES_BUF.with(|cell| {
                *cell.borrow_mut() = Some(JsonStderrBuf::default());
            });
        }
        Self { active }
    }

    fn take(&mut self) -> JsonStderrBuf {
        if !self.active {
            return JsonStderrBuf::default();
        }
        self.active = false;
        JSON_STDERR_LINES_BUF.with(|cell| cell.borrow_mut().take().unwrap_or_default())
    }
}

impl Drop for JsonStderrGuard {
    fn drop(&mut self) {
        if self.active {
            JSON_STDERR_LINES_BUF.with(|cell| {
                *cell.borrow_mut() = None;
            });
        }
    }
}

fn emit_cli_warning(msg: &str, quiet: bool, json_output: bool) {
    if json_output {
        let buffered = JSON_STDERR_LINES_BUF.with(|cell| {
            if let Some(ref mut buf) = *cell.borrow_mut() {
                buf.warnings.push(msg.to_string());
                true
            } else {
                false
            }
        });
        if buffered {
            return;
        }
    }
    if !quiet {
        eprintln!("warning: {msg}");
    }
}

fn emit_cli_note(msg: &str, quiet: bool) {
    let buffered = JSON_STDERR_LINES_BUF.with(|cell| {
        if let Some(ref mut buf) = *cell.borrow_mut() {
            buf.notes.push(msg.to_string());
            true
        } else {
            false
        }
    });
    if buffered {
        return;
    }
    if !quiet {
        eprintln!("{msg}");
    }
}

fn format_cli_error_json(err: &CliError) -> String {
    let kind = match err.kind {
        ExitKind::Runtime => "runtime",
        ExitKind::Usage => "usage",
    };
    let hint_json = err
        .hint
        .as_deref()
        .map(json_str)
        .unwrap_or_else(|| "null".to_string());
    format!(
        "{{\"schema_version\":1,\"error\":{{\"kind\":{},\"exit_code\":{},\"message\":{},\"hint\":{}}}}}",
        json_str(kind),
        err.kind as i32,
        json_str(&err.message),
        hint_json
    )
}

fn format_cli_error_json_with_warnings(err: &CliError, warnings: &[String]) -> String {
    if warnings.is_empty() {
        return format_cli_error_json(err);
    }
    let kind = match err.kind {
        ExitKind::Runtime => "runtime",
        ExitKind::Usage => "usage",
    };
    let hint_json = err
        .hint
        .as_deref()
        .map(json_str)
        .unwrap_or_else(|| "null".to_string());
    let warnings_refs: Vec<&str> = warnings.iter().map(|s| s.as_str()).collect();
    let warnings_json = format_json_str_array(&warnings_refs);
    format!(
        "{{\"schema_version\":1,\"error\":{{\"kind\":{},\"exit_code\":{},\"message\":{},\"hint\":{}}},\"warnings\":[{}]}}",
        json_str(kind),
        err.kind as i32,
        json_str(&err.message),
        hint_json,
        warnings_json
    )
}

fn main() {
    let raw_args: Vec<String> = env::args().collect();
    let args = normalize_args(&raw_args[1..]);
    let json_errors = has_json_flag(&args);
    let quiet = has_quiet_flag(&args);
    let mut stderr_guard = JsonStderrGuard::enter(json_errors);
    match run(&args) {
        Ok(()) => {
            let buf = stderr_guard.take();
            if !quiet {
                for w in buf.warnings {
                    eprintln!("warning: {w}");
                }
                for n in buf.notes {
                    eprintln!("{n}");
                }
            }
        }
        Err(err) => {
            let buf = stderr_guard.take();
            if json_errors {
                eprintln!(
                    "{}",
                    format_cli_error_json_with_warnings(&err, &buf.warnings)
                );
            } else {
                eprintln!("error: {}", err.message);
                if let Some(hint) = err.hint {
                    eprintln!("hint: {hint}");
                }
            }
            process::exit(err.kind as i32);
        }
    }
}

fn is_boolean_flag(flag: &str) -> bool {
    matches!(
        flag,
        "-h" | "--help"
            | "-v"
            | "-V"
            | "--version"
            | "-q"
            | "--quiet"
            | "-r"
            | "--recursive"
            | "--json"
            | "--fast"
            | "--include-ir"
            | "--continue-on-error"
            | "--only-body"
            | "--only-hits"
            | "--only-dust"
            | "--mutate-all"
            | "--extreme"
            | "--bypass-ceiling"
            | "--sub-mono"
            | "--bypass-body-fx"
            | "--no-bypass-body-fx"
            | "--bypass-hits-fx"
            | "--no-bypass-hits-fx"
            | "--preserve-transients"
            | "--no-preserve-transients"
            | "--bypass-hits-squeeze"
            | "--no-bypass-hits-squeeze"
            | "--preserve-transient-crest"
            | "--no-preserve-transient-crest"
            | "--bypass-dust-fx"
            | "--no-bypass-dust-fx"
            | "--recipes"
            | "--all"
            | "--cards"
            | "--full"
            | "--synthetic"
            | "--open"
    )
}

fn normalize_args(raw: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(raw.len());
    let mut after_double_dash = false;
    for arg in raw {
        if after_double_dash {
            out.push(arg.clone());
            continue;
        }
        if arg == "--" {
            after_double_dash = true;
            out.push(arg.clone());
            continue;
        }
        if arg.starts_with("--") {
            if let Some((flag, val)) = arg.split_once('=') {
                if !is_boolean_flag(flag) {
                    out.push(flag.to_string());
                    out.push(val.to_string());
                    continue;
                }
            }
        } else if arg.starts_with('-') && arg.len() >= 3 {
            let bytes = arg.as_bytes();
            if bytes[1].is_ascii_alphabetic() && bytes[2] == b'=' && !is_boolean_flag(&arg[..2]) {
                out.push(arg[..2].to_string());
                out.push(arg[3..].to_string());
                continue;
            }
        }
        out.push(arg.clone());
    }
    out
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    if a_chars.is_empty() {
        return b_chars.len();
    }
    if b_chars.is_empty() {
        return a_chars.len();
    }
    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut curr = vec![0usize; b_chars.len() + 1];
    for (i, &ca) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b_chars.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b_chars.len()]
}

fn closest_match<'a>(query: &str, candidates: &[&'a str], max_dist: usize) -> Option<&'a str> {
    let q = query.to_ascii_lowercase();
    let q_len = q.chars().count();
    let len_cap = match q_len {
        0..=2 => 0,
        3..=4 => 1,
        5..=7 => 2,
        _ => 3,
    };
    let effective_max = max_dist.min(len_cap);
    let mut best: Option<(&'a str, usize)> = None;
    for &cand in candidates {
        let c_lower = cand.to_ascii_lowercase();
        let c_len = c_lower.chars().count();
        let d = levenshtein(&q, &c_lower);
        if d <= effective_max && d < q_len.min(c_len) {
            match best {
                Some((_, best_d)) if d >= best_d => {}
                _ => best = Some((cand, d)),
            }
        }
    }
    if best.is_some() {
        return best.map(|(cand, _)| cand);
    }
    if let Some(after_dashes) = q.strip_prefix("--") {
        if after_dashes.chars().count() >= 3 {
            let mut prefix_best: Option<(&'a str, usize)> = None;
            for &cand in candidates {
                if !cand.starts_with("--") {
                    continue;
                }
                let c_lower = cand.to_ascii_lowercase();
                if c_lower.starts_with(&q) {
                    let c_len = c_lower.chars().count();
                    match prefix_best {
                        Some((_, best_len)) if c_len >= best_len => {}
                        _ => prefix_best = Some((cand, c_len)),
                    }
                }
            }
            if prefix_best.is_some() {
                return prefix_best.map(|(cand, _)| cand);
            }
            let mut reverse_best: Option<(&'a str, usize)> = None;
            for &cand in candidates {
                if !cand.starts_with("--") {
                    continue;
                }
                let c_lower = cand.to_ascii_lowercase();
                let c_len = c_lower.chars().count();
                if c_len >= 5 && q.starts_with(&c_lower) {
                    match reverse_best {
                        Some((_, best_len)) if c_len <= best_len => {}
                        _ => reverse_best = Some((cand, c_len)),
                    }
                }
            }
            return reverse_best.map(|(cand, _)| cand);
        }
    }
    None
}

fn unknown_flag_error(flag: &str, subcmd: &str, valid_flags: &[&str]) -> CliError {
    if let Some((name, _)) = flag.split_once('=') {
        if is_boolean_flag(name) && valid_flags.contains(&name) {
            return CliError::usage(
                format!("flag '{name}' does not take a value (got '{flag}'; pass '{name}' alone)"),
                Some(format!(
                    "run 'sacredwaves {subcmd} --help' for valid options"
                )),
            );
        }
    }
    let hint = match closest_match(flag, valid_flags, 4) {
        Some(sug) => format!("did you mean '{sug}'? run 'sacredwaves {subcmd} --help'"),
        None => format!("run 'sacredwaves {subcmd} --help' for valid options"),
    };
    CliError::usage(format!("unknown flag '{flag}' for '{subcmd}'"), Some(hint))
}

fn aliases_for_slug(slug: &str) -> &'static [&'static str] {
    match slug {
        "01_unedited_rebuild" => &["unedited"],
        "02_inharmonic_glass_bell" => &["glass_bell"],
        "03_per_layer_squeeze_warmth" => &["squeeze_warmth"],
        "04_digital_fracture" => &["fracture"],
        "05_body_only" => &["body_only"],
        "06_dust_only" => &["dust_only"],
        "06b_hits_only" => &["hits_only", "transients_only"],
        "07_psycho_dissonance_sublock" => &["chord_sublock", "sublock"],
        "08_extreme_glass_fracture" => &["extreme_glass"],
        "09_dusty_lofi_cassette" => &["lofi", "lofi_cassette", "cassette"],
        "10_clean_sub_phone_bass" => &["clean_sub"],
        "11_shimmer_chord_polish" => &["shimmer_polish"],
        "12_sp404_vinyl_glue" => &["sp404", "vinyl_glue"],
        "13_vhs_wobble_pad" => &["vhs_wobble", "vhs"],
        "14_glacial_ambient_drone" => &["glacial_drone", "ambient_drone"],
        "15_mpc12_crunch" => &["mpc12", "mpc12_crunch"],
        "16_industrial_techno_punch" => &["industrial", "industrial_punch", "techno_punch"],
        _ => &[],
    }
}

fn closest_substring_or_edit<'a>(
    query: &str,
    candidates: &[&'a str],
    max_dist: usize,
) -> Option<&'a str> {
    let q_norm = query.trim().to_ascii_lowercase().replace('-', "_");
    let q_chars = q_norm.chars().count();
    let mut best_edit: Option<(&'a str, usize, bool)> = None;
    let mut best_sub: Option<(&'a str, usize)> = None;
    for &cand in candidates {
        let c_norm = cand.to_ascii_lowercase().replace('-', "_");
        let c_chars = c_norm.chars().count();
        let d = levenshtein(&q_norm, &c_norm);
        let is_sub = q_chars >= 3 && (c_norm.contains(&q_norm) || q_norm.contains(&c_norm));
        if d <= max_dist.min(4) && d * 5 <= q_chars.max(c_chars) * 2 && d < q_chars.min(c_chars) {
            let replace = match best_edit {
                None => true,
                Some((_, bd, b_sub)) => d < bd || (d == bd && is_sub && !b_sub),
            };
            if replace {
                best_edit = Some((cand, d, is_sub));
            }
        }
        if is_sub && best_sub.map(|(_, bd)| d < bd).unwrap_or(true) {
            best_sub = Some((cand, d));
        }
    }
    best_edit
        .map(|(c, _, _)| c)
        .or_else(|| best_sub.map(|(c, _)| c))
}

fn unknown_preset_error_impl(name: &str, include_recipes: bool) -> CliError {
    let all = presets::builtin_presets();
    let recipes = if include_recipes {
        presets::builtin_chimera_recipes()
    } else {
        Vec::new()
    };
    let mut candidates: Vec<&str> = Vec::with_capacity(all.len() * 4 + recipes.len() * 3);
    for p in &all {
        candidates.extend_from_slice(aliases_for_slug(p.slug));
        candidates.push(p.slug);
        if let Some((_, tail)) = p.slug.split_once('_') {
            candidates.push(tail);
        }
        candidates.push(p.name);
    }
    for r in &recipes {
        candidates.push(r.slug);
        candidates.push(r.name);
        if let Some(short) = r.name.split(" (").next() {
            if short != r.name {
                candidates.push(short);
            }
        }
    }
    let noun = if include_recipes {
        "preset or recipe"
    } else {
        "preset"
    };
    let list_suffix = if include_recipes {
        "presets and recipes"
    } else {
        "presets"
    };
    let hint = match closest_substring_or_edit(name, &candidates, 4) {
        Some(sug) => {
            format!("did you mean '{sug}'? run 'sacredwaves presets' to list all {list_suffix}")
        }
        None => format!("run 'sacredwaves presets' to list all built-in {list_suffix}"),
    };
    CliError::usage(format!("unknown {noun} '{name}'"), Some(hint))
}

fn unknown_preset_error(name: &str) -> CliError {
    unknown_preset_error_impl(name, false)
}

fn unknown_preset_or_recipe_error(name: &str) -> CliError {
    unknown_preset_error_impl(name, true)
}

fn unknown_recipe_error(name: &str) -> CliError {
    let all = presets::builtin_chimera_recipes();
    let mut candidates: Vec<&str> = Vec::with_capacity(all.len() * 2);
    for r in &all {
        candidates.push(r.slug);
        candidates.push(r.name);
    }
    let hint = match closest_substring_or_edit(name, &candidates, 4) {
        Some(sug) => format!("did you mean '{sug}'? run 'sacredwaves presets' to list all recipes"),
        None => "run 'sacredwaves presets' to list all built-in chimera recipes".to_string(),
    };
    CliError::usage(format!("unknown chimera recipe '{name}'"), Some(hint))
}

fn print_bare_quickstart() {
    out_println!("Try an instant 5-file demo:  sacredwaves demo");
    out_println!("Open the local workbench:    sacredwaves serve --open");
    out_println!("Full CLI reference:          sacredwaves --help");
}

fn run(args: &[String]) -> Result<(), CliError> {
    if args.is_empty() {
        print_bare_quickstart();
        return Ok(());
    }

    match args[0].as_str() {
        "-v" | "-V" | "--version" | "version" => {
            if args.len() == 2 && matches!(args[1].as_str(), "-h" | "--help") {
                return print_subcommand_help("version");
            }
            if args.len() > 1 {
                return Err(CliError::usage(
                    format!("unexpected argument '{}' after '{}'", args[1], args[0]),
                    Some("usage: sacredwaves --version".to_string()),
                ));
            }
            out_println!("{VERSION_STR}");
            Ok(())
        }
        "-h" | "--help" => {
            if args.len() == 1 {
                print_top_help();
                Ok(())
            } else if args.len() == 2 {
                print_subcommand_help(&args[1])
            } else {
                Err(CliError::usage(
                    format!("expected at most one topic after '{}'", args[0]),
                    Some("usage: sacredwaves --help [<subcommand>]".to_string()),
                ))
            }
        }
        "help" => {
            if args.len() == 1 {
                print_top_help();
                Ok(())
            } else if args.len() == 2 {
                if matches!(args[1].as_str(), "-h" | "--help") {
                    print_subcommand_help("help")
                } else {
                    print_subcommand_help(&args[1])
                }
            } else {
                Err(CliError::usage(
                    "expected at most one topic after 'help'",
                    Some("usage: sacredwaves help <subcommand>".to_string()),
                ))
            }
        }
        "analyze" => cmd_analyze(&args[1..]),
        "sculpt" => cmd_sculpt(&args[1..]),
        "chimera" => cmd_chimera(&args[1..]),
        "presets" => cmd_presets(&args[1..]),
        "stems" => cmd_stems(&args[1..]),
        "demo" => cmd_demo(&args[1..]),
        "torture-suite" => cmd_torture_suite(&args[1..]),
        "inspect-ir" => cmd_inspect_ir(&args[1..]),
        "serve" => cmd_serve(&args[1..]),
        other if other.starts_with('-') => {
            const TOP_FLAGS: &[&str] = &["-h", "--help", "-v", "-V", "--version"];
            if let Some((name, _)) = other.split_once('=') {
                if is_boolean_flag(name) && TOP_FLAGS.contains(&name) {
                    return Err(CliError::usage(
                        format!(
                            "flag '{name}' does not take a value (got '{other}'; pass '{name}' alone)"
                        ),
                        Some("run 'sacredwaves --help' for valid commands and options".to_string()),
                    ));
                }
            }
            let hint = match closest_match(other, TOP_FLAGS, 4) {
                Some(sug) => format!(
                    "did you mean '{sug}'? run 'sacredwaves --help' for valid commands and options"
                ),
                None => "run 'sacredwaves --help' for valid commands and options".to_string(),
            };
            Err(CliError::usage(
                format!("unknown top-level option '{other}'"),
                Some(hint),
            ))
        }
        other => {
            let hint = match closest_match(other, SUBCOMMANDS, 4) {
                Some(sug) => {
                    format!("did you mean '{sug}'? run 'sacredwaves --help' for all commands")
                }
                None => "run 'sacredwaves --help' to list available commands".to_string(),
            };
            Err(CliError::usage(
                format!("unknown subcommand '{other}'"),
                Some(hint),
            ))
        }
    }
}

fn print_top_help() {
    out_println!(
        "\
{VERSION_STR} — deterministic zero-AI inner-ear audio decomposition & sculpting CLI

USAGE:
    sacredwaves <COMMAND> [OPTIONS]

COMMANDS:
    analyze         Split audio into Body, Hits, and Dust layers and print musical telemetry
    sculpt          Sculpt Body, Hits, and Dust with presets, JSON patches, and studio FX
    chimera         Blend Body, Hits, and Dust from a Donor sound onto a Host sound
    presets         List built-in presets/recipes or inspect a specific preset
    stems           Decompose audio and export Body, Hits, and Dust WAV stems
    demo            Render the 5-file built-in demo showcase (< 3s, no files needed)
    torture-suite   Render the 4-corner benchmark suite + manifest.json
    inspect-ir      Inspect a saved 3-layer analysis cache (.swir — Body/Hits/Dust breakdown, not a reverb impulse response)
    serve           Start the local zero-framework HTTP workbench server
    help            Show top-level or per-subcommand help
    version         Print version information

OPTIONS:
    -h, --help      Print help (use 'sacredwaves help <command>' for details)
    -v, -V, --version  Print version

PIPING & END-OF-OPTIONS:
    Use '-' as <input_path> to read audio from stdin, '--params-json -' / '--write-patch -'
    for stdin/stdout JSON patches, and '-o -' to write WAV bytes to stdout.
    Pass '--' before positional arguments that begin with '-' (stops option parsing).

BUILT-IN DEMO URIS (short aliases demo:corner1..4 also supported):
    demo:corner1_percussive   (demo:corner1)
    demo:corner2_polyphonic   (demo:corner2)
    demo:corner3_microtexture (demo:corner3)
    demo:corner4_subbass      (demo:corner4)

EXIT CODES:
    0   Success
    1   Runtime, I/O, audio decode, or synthesis failure
    2   Invalid CLI usage, unknown flag/preset, or out-of-range syntax"
    );
}

fn cli_flag_for_param(name: &str) -> &'static str {
    match name {
        "pitch_shift_erb" => "--pitch-erb",
        "pitch_shift_semitones" => "--pitch-semitones",
        "dispersion_stretch" => "--dispersion",
        "time_stretch" => "--time-stretch",
        "tone_body_tilt" => "--tone-tilt",
        "micro_drift_scale" => "--micro-drift",
        "hit_punch" => "--punch",
        "tonal_mix" => "--tonal-mix",
        "dust_mix" => "--dust-mix",
        "squeeze_amount" => "--squeeze",
        "squeeze_ratio" => "--squeeze-ratio",
        "warmth_drive" => "--warmth",
        "warmth_asymmetry" => "--warmth-bias",
        "fracture_steps" => "--fracture",
        "transient_duck_tonal" => "--duck",
        "tonal_excite_dust" => "--shimmer",
        "tonal_nonlinear" => "--body-fx / --tonal-nl",
        "transient_nonlinear" => "--hits-fx / --transient-nl",
        "dust_nonlinear" => "--dust-fx / --dust-nl",
        "duck_dust" => "--duck-dust",
        "duck_release_ms" => "--duck-release-ms",
        "body_squeeze" => "--body-squeeze",
        "hits_squeeze" => "--hits-squeeze",
        "dust_squeeze" => "--dust-squeeze",
        "body_warmth" => "--body-warmth",
        "hits_warmth" => "--hits-warmth",
        "dust_warmth" => "--dust-warmth",
        "dissonance_gravity" | "blend_clash" => "--blend-clash",
        "roughness_boost" => "--grit",
        "sub_clean_cutoff_hz" => "--sub-clean-cutoff",
        "sub_clean_strength" | "sub_lock" => "--sub-lock",
        "missing_fundamental" => "--missing-fund",
        "output_gain_db" => "--output-gain-db",
        _ => "(none)",
    }
}

fn json_path_for_param(name: &str) -> String {
    match name {
        "pitch_shift_erb"
        | "pitch_shift_semitones"
        | "dispersion_stretch"
        | "time_stretch"
        | "tone_body_tilt"
        | "micro_drift_scale"
        | "hit_punch"
        | "tonal_mix"
        | "dust_mix" => format!("macros.{name}"),
        "squeeze_amount"
        | "squeeze_ratio"
        | "warmth_drive"
        | "warmth_asymmetry"
        | "fracture_steps"
        | "transient_duck_tonal"
        | "tonal_excite_dust"
        | "tonal_nonlinear"
        | "transient_nonlinear"
        | "dust_nonlinear"
        | "duck_dust"
        | "duck_release_ms"
        | "body_squeeze"
        | "hits_squeeze"
        | "dust_squeeze"
        | "body_warmth"
        | "hits_warmth"
        | "dust_warmth" => format!("nonlinear.{name}"),
        "roughness_boost" | "sub_clean_cutoff_hz" | "missing_fundamental" => {
            format!("psycho.{name}")
        }
        "output_gain_db" => "output_gain_db".to_string(),
        _ => name.to_string(),
    }
}

fn plain_label_for_param(name: &str) -> &'static str {
    match name {
        "pitch_shift_erb" => "Inner-ear pitch shift (ERB)",
        "pitch_shift_semitones" => "Musical transpose (semitones)",
        "dispersion_stretch" => "Harmonic overtone stretch",
        "time_stretch" => "Body & Dust time stretch",
        "tone_body_tilt" => "Brightness tilt around 1 kHz",
        "micro_drift_scale" => "Vibrato & wobble depth",
        "hit_punch" => "Drum & attack Hits level",
        "tonal_mix" => "Sustained tonal Body level",
        "dust_mix" => "Air & texture Dust level",
        "squeeze_amount" => "Per-band dynamic squeeze",
        "squeeze_ratio" => "Squeeze compression ratio",
        "warmth_drive" => "Tape/tube warmth saturation",
        "warmth_asymmetry" => "Tape/tube warmth character",
        "fracture_steps" => "Lo-fi digital grid stepping",
        "transient_duck_tonal" => "Sidechain-duck Body on Hits",
        "tonal_excite_dust" => "Excite airy Dust from Body",
        "tonal_nonlinear" => "Body Stage 4 FX mix",
        "transient_nonlinear" => "Hits Stage 4 FX mix",
        "dust_nonlinear" => "Dust Stage 4 FX mix",
        "duck_dust" => "Sidechain-duck Dust on Hits",
        "duck_release_ms" => "Sidechain ducking release ms",
        "body_squeeze" => "Body-only dynamic squeeze",
        "hits_squeeze" => "Hits-only dynamic squeeze",
        "dust_squeeze" => "Dust-only dynamic squeeze",
        "body_warmth" => "Body-only saturation drive",
        "hits_warmth" => "Hits-only saturation drive",
        "dust_warmth" => "Dust-only saturation drive",
        "dissonance_gravity" | "blend_clash" => "Chord smooth <-> clash",
        "roughness_boost" => "Harmonic buzz & growl",
        "sub_clean_cutoff_hz" => "Sub-bass protection cutoff Hz",
        "sub_clean_strength" | "sub_lock" => "Sub-bass lock shield",
        "missing_fundamental" => "Small-speaker bass harmonics",
        "output_gain_db" => "Master output trim (dB)",
        _ => "Sculpt parameter",
    }
}

fn format_ranges_table() -> String {
    let normal = presets::parameter_ranges(false);
    let extreme = presets::parameter_ranges(true);
    let mut out = String::from(
        "PARAMETER RANGES (CLI flag | What it does | JSON key | nominal -> --extreme):\n",
    );
    for (n, e) in normal.iter().zip(extreme.iter()) {
        let cli_col = match n.name {
            "dissonance_gravity" => "--blend-clash, --dissonance",
            "roughness_boost" => "--grit, --roughness",
            "sub_clean_strength" => "--sub-lock, --sub-clean",
            _ => cli_flag_for_param(n.name),
        };
        let plain_label = plain_label_for_param(n.name);
        let json_tag = match n.name {
            "dissonance_gravity" => {
                "(JSON: psycho.dissonance_gravity ↔ macros.blend_clash)".to_string()
            }
            "sub_clean_strength" => {
                "(JSON: psycho.sub_clean_strength ↔ macros.sub_lock)".to_string()
            }
            _ => format!("(JSON: {})", json_path_for_param(n.name)),
        };
        out.push_str(&format!(
            "    {:<28} {:<32} {:<56} [{:.2} .. {:.2}]  (extreme: [{:.2} .. {:.2}], step {:.2})\n",
            cli_col, plain_label, json_tag, n.min, n.max, e.min, e.max, n.step
        ));
    }
    out
}

fn format_presets_summary() -> String {
    let mut out = String::from("BUILT-IN PRESETS:\n");
    for p in presets::builtin_presets() {
        let ext = if p.params.extreme_physics {
            " [extreme]"
        } else {
            ""
        };
        let aliases = aliases_for_slug(p.slug);
        let alias_str = match aliases.len() {
            0 => String::new(),
            1 => format!(" [alias: {}]", aliases[0]),
            _ => format!(" [aliases: {}]", aliases.join(", ")),
        };
        out.push_str(&format!(
            "    {:<28} {}{}{} — {}\n",
            p.slug, p.name, ext, alias_str, p.description
        ));
    }
    out.push_str(
        "    Note (Body -> Hits -> Dust Isolation): 05_body_only, 06b_hits_only, and 06_dust_only (ordered 05 -> 06 -> 06b for v0.1 slug stability) zero muted mix macros for standalone use; pass --only-body, --only-hits, or --only-dust (--solo body|hits|dust) to solo layers non-destructively via LayerMask on top of any --preset (matching the Web UI buttons).\n",
    );
    out
}

fn format_recipes_summary() -> String {
    let mut out = String::from("BUILT-IN CHIMERA RECIPES:\n");
    for r in presets::builtin_chimera_recipes() {
        out.push_str(&format!(
            "    {:<24} {} ({} x {}) — {}\n",
            r.slug, r.name, r.recommended_host_demo, r.recommended_donor_demo, r.description
        ));
    }
    out
}

fn print_subcommand_help(subcmd: &str) -> Result<(), CliError> {
    match subcmd {
        "analyze" => out_println!(
            "\
USAGE:
    sacredwaves analyze <input_path|demo:corner*|-> [OPTIONS]

OPTIONS:
    --fft-size 2048|4096  Analysis window: 2048 tight drums, 4096 deep bass & bells (default: 2048)
    --max-seconds <sec>   Trim input clip before analysis (0 = full untrimmed clip)
    --fast                Skip audio rebuild for ~3x faster scanning (estimates loudness directly from the 3-layer analysis)
    --export-ir <file.swir>  Save binary 3-layer analysis cache (.swir — Body tones, Hits transients, Dust texture, not a reverb impulse response)
    --include-ir          Include serialized IR summary inside --json output
    --json                Emit schema_version 1 JSON telemetry
    -q, --quiet           Print compact core telemetry only (suppresses auxiliary tips)
    -h, --help            Print help for analyze"
        ),
        "sculpt" => {
            out_println!(
                "\
USAGE:
    sacredwaves sculpt <input_path|demo:corner*|->... (-o <output.wav|-> | --out-dir <dir>) [OPTIONS]
    sacredwaves sculpt --load-ir <file.swir> (-o <output.wav|-> | --out-dir <dir>) [OPTIONS]

OPTIONS:
    -o, --output <path|->      Output .wav path (or '-' for stdout WAV; conflicts with --out-dir/--json)
    --out-dir <dir>            Batch output directory for 1+ inputs (conflicts with -o; directory inputs scan top-level supported audio files sorted alphabetically—pass subdirectories like pack/kicks pack/snares or pack/*/ for nested sample packs)
    -r, --recursive            Recursively walk directory inputs and preserve subfolder structure under --out-dir
    --prefix <str>             Batch filename prefix when using --out-dir
    --suffix <str>             Batch filename suffix (before .wav) when using --out-dir
    --continue-on-error        Keep processing remaining batch inputs if one fails
    --preset <name>            Base built-in preset slug, alias, or name
    --params-json <file|->     Load JSON patch (or '-' for stdin) and merge onto --preset
    --write-patch <file|->     Write resolved SculptParams JSON patch (or '-' for stdout)
    --export-stems <dir>       Also export *_body.wav, *_hits.wav, *_dust.wav stems
    --stem-prefix <prefix>     Override stem filename prefix (default: -o stem or input stem)
    --layers <list|all>        Non-destructively keep comma-separated layers (body,hits,dust,all)
    --only-body                Non-destructively isolate Body layer (alias for --solo body)
    --only-hits                Non-destructively isolate Hits layer (alias for --solo hits)
    --only-dust                Non-destructively isolate Dust layer (alias for --solo dust)
    --solo body|hits|dust      Non-destructively solo layer (repeatable)
    --mute body|hits|dust      Non-destructively mute layer (repeatable)
    Tip (Solo vs Preset):      --only-body / --only-hits / --only-dust (--solo body|hits|dust) applies a non-destructive layer solo on top of any --preset (matching the Web UI's Body Only / Hits Only / Dust Only buttons).
    --fft-size 2048|4096       Analysis window: 2048 tight drums, 4096 deep bass & bells (default: 2048)
    --save-ir <file.swir>      Save 3-layer analysis cache (.swir — Body/Hits/Dust breakdown, not a reverb impulse response; single input only)
    --load-ir <file.swir>      Skip audio load/decompose and reuse a saved .swir 3-layer analysis cache
    --bit-depth 16|24|32|32f|float32  Output WAV format (default: 24; auto-promotes to 32f with --bypass-ceiling)
    --max-seconds <sec>        Trim input audio (0 = full untrimmed clip)
    --mutate <0..1>            Apply deterministic random parameter perturbation
    --mutate-all               Also mutate Pitch, Time Stretch, and Sub-Lock during --mutate
    --seed <seed>              Deterministic RNG seed for --mutate (default: fresh random seed per run, printed for replay)
    --extreme                  Unlock extra-wide sound-design slider ranges
    -q, --quiet                Suppress warnings and progress lines
    --json                     Emit schema_version 1 JSON summary
    -h, --help                 Print help for sculpt

SIGNAL FLOW (Note: Stage 1 Source Blend is handled by 'sacredwaves chimera'):

STAGE 2: PITCH, TIME & 3-LAYER MIX [Design Phase 1]:
    --pitch-semitones <st>     Musical transpose in semitones (2^(st/12) Hz; respects --sub-clean)
    --pitch-erb <erb>          Shift frequencies along the ear's pitch scale (warps overtones bell-like, unlike musical --pitch-semitones; default: 0.0)
    --dispersion <ratio>       Harmonic stretch: >1 bell/metallic sheen, <1 tighter harmonics (default: 1.0)
    --time-stretch <ratio>     Onset-locked duration scale: >1 slower wash, <1 tighter (default: 1.0)
    --tone-tilt <-1..1>        Brightness tilt around 1 kHz: <0 darker/warmer, >0 brighter (default: 0.0)
    --micro-drift <ratio>      Tape vibrato & natural pitch-wobble depth multiplier (default: 1.0)
    --punch <ratio>            Drum/attack transient Hits gain multiplier (default: 1.0)
    --tonal-mix <ratio>        Sustained tonal Body gain multiplier (default: 1.0)
    --dust-mix <ratio>         Air/breath/vinyl Dust texture gain multiplier (default: 1.0)

STAGE 3: CHORD CLARITY & SUB-BASS [Design Phase 3]:
    --blend-clash, --dissonance <-1..1>  Harmonic Blend (-1 smooth) <-> Clash (+1 bell tension)
    --grit, --roughness <0..2>       Harmonic Buzz & Growl [0..2, extreme 0..4] (default: 0.0)
    --sub-clean-cutoff <hz>    Sub-bass protection frequency cutoff in Hz (default: 100.0)
    --sub-lock, --sub-clean <0..1>   Sub-Bass Lock shield below Sub Cutoff [0..1] (default: 0.0)
    --sub-mono                 Fold stereo <cutoff Hz sub bass to mono phase alignment
    --missing-fund <0..1>      Synthesize upper harmonics so low bass reads on small speakers

STAGE 4: SQUEEZE, WARMTH & LO-FI GRIT [Design Phase 2]:
    --squeeze <0..1>           Per-band dynamic compression punch [0..1] (default: 0.0)
    --squeeze-ratio <ratio>    Squeeze compression ratio >=1.0 (default: 2.5; 1.0 disables squeeze)
    --warmth <drive>           Analog tape/tube harmonic saturation drive (default: 0.0)
    --warmth-bias <-1..1>      0.0 = balanced pure tape warmth; <0 = dusty lo-fi warmth, >0 = punchy tube bite [-1..1]
    --fracture <0..1>          Digital grid stepping on pitch/level [0..1] (default: 0.0)
    --duck <0..1>              Sidechain-duck sustained Body on drum Hits [0..1] (default: 0.0)
    --duck-release-ms <ms>     Sidechain ducking release time in ms (default: 120.0)
    --shimmer <0..1>           Excite airy Dust from bright tonal Body [0..1] (default: 0.0)
    --body-fx <0..1>           Body FX mix scale (scales Squeeze, Warmth, and Fracture on Body) [0..1] (default: 1.0)
    --bypass-body-fx           Bypass all Body Stage 4 FX
    --no-bypass-body-fx        Re-enable Body Stage 4 FX on presets that bypass it
    --hits-fx <0..1>           Hits FX mix scale (scales Squeeze, Warmth, and Fracture on Hits) [0..1] (default: 1.0)
    --bypass-hits-fx           Bypass all Hits Stage 4 FX
    --no-bypass-hits-fx        Re-enable Hits Stage 4 FX on presets that bypass it
    --bypass-hits-squeeze      Skip Hits dynamic squeeze while keeping warmth
    --no-bypass-hits-squeeze   Re-enable Hits dynamic squeeze on presets that bypass it
    --dust-fx <0..1>           Dust FX mix scale (scales Squeeze, Warmth, and Fracture on Dust) [0..1] (default: 1.0)
    --bypass-dust-fx           Bypass all Dust Stage 4 FX
    --no-bypass-dust-fx        Re-enable Dust Stage 4 FX on presets that bypass it
    --duck-dust <0..1>         Sidechain-duck Dust on drum Hits [0..1] (default: 0.0)
    --body-squeeze <0..1>      Override Body-only dynamic squeeze [0..1]
    --hits-squeeze <0..1>      Override Hits-only dynamic squeeze [0..1]
    --dust-squeeze <0..1>      Override Dust-only dynamic squeeze [0..1]
    --body-warmth <drive>      Override Body-only saturation drive
    --hits-warmth <drive>      Override Hits-only saturation drive
    --dust-warmth <drive>      Override Dust-only saturation drive

STAGE 5: OUTPUT GAIN & SAFETY LIMITER:
    --output-gain-db <db>      Master trim dB before soft ceiling (default: 0.0)
    --bypass-ceiling           Bypass 0.9999 soft-ceiling limiter (auto-uses 32f unless --bit-depth given)

SCRIPT ALIASES:
    --drift (--micro-drift), --sub-clean (--sub-lock), --dissonance (--blend-clash),
    --roughness (--grit), --asymmetry (--warmth-bias), --tonal-nl (--body-fx),
    --transient-nl (--hits-fx), --dust-nl (--dust-fx),
    --preserve-transients (--bypass-hits-fx),
    --no-preserve-transients (--no-bypass-hits-fx),
    --preserve-transient-crest (--bypass-hits-squeeze),
    --no-preserve-transient-crest (--no-bypass-hits-squeeze)

PRECEDENCE:
    default -> --preset -> --params-json (merged) -> CLI flags -> --mutate

{}
{}",
                format_presets_summary(),
                format_ranges_table()
            );
        }
        "chimera" => {
            out_println!(
                "\
USAGE:
    sacredwaves chimera <host_path|demo:corner*|-> <donor_path|demo:corner*|-> -o <output.wav|-> [OPTIONS]
    sacredwaves chimera <host1> [<host2> ...] <donor> --out-dir <dir> [OPTIONS]
    sacredwaves chimera --load-ir <composed.swir> (-o <output.wav|-> | --out-dir <dir>) [OPTIONS]
    sacredwaves chimera --load-ir <host.swir> <donor> -o <output.wav|-> [OPTIONS]

STAGE 1: CHIMERA SOURCE BLEND OPTIONS (Host x Donor):
    -o, --output <path|->      Output .wav path (or '-' for stdout WAV; conflicts with --out-dir)
    --out-dir <dir>            Batch output directory for 1+ hosts against 1 donor (last arg = donor)
    -r, --recursive            Recursively walk host directory inputs and preserve subfolder structure under --out-dir
    --prefix <str>             Batch filename prefix when using --out-dir
    --suffix <str>             Batch filename suffix (before .wav) when using --out-dir
    --continue-on-error        Keep processing remaining batch hosts if one fails
    --recipe <name>            Curated built-in chimera recipe
    --preset <name>            Built-in sculpt preset applied after blending
    --params-json <file|->     Load JSON patch (or '-' for stdin) and merge onto recipe/preset
    --write-patch <file|->     Write resolved SculptParams + ChimeraParams JSON patch (or '-')
    --export-stems <dir>       Also export *_body.wav, *_hits.wav, *_dust.wav stems
    --stem-prefix <prefix>     Override stem filename prefix (default: -o stem or host_x_donor)
    --layers <list|all>        Non-destructively keep comma-separated layers (body,hits,dust,all)
    --only-body                Non-destructively isolate Body layer (alias for --solo body)
    --only-hits                Non-destructively isolate Hits layer (alias for --solo hits)
    --only-dust                Non-destructively isolate Dust layer (alias for --solo dust)
    --solo body|hits|dust      Non-destructively solo layer (repeatable)
    --mute body|hits|dust      Non-destructively mute layer (repeatable)
    Tip (Solo vs Preset):      --only-body / --only-hits / --only-dust (--solo body|hits|dust) applies a non-destructive layer solo on top of any --preset (matching the Web UI's Body Only / Hits Only / Dust Only buttons).
    --fft-size 2048|4096       Analysis window: 2048 tight drums, 4096 deep bass & bells (default: 2048)
    --save-ir <file.swir>      Save 3-layer analysis cache (.swir — Body/Hits/Dust breakdown, not a reverb impulse response; single host only)
    --load-ir <file.swir>      Skip audio load/decompose and reuse a saved .swir 3-layer analysis cache (0 positionals = composed, 1 donor = host)
    --align loop|stretch|trim  Clip length alignment (default: loop)
    --body <0..1>              Blend Host tone shape toward Donor tone shape [0..1] (0=Host, 1=Donor; shapes active Host tones)
    --drift, --donor-drift <0..1>  Graft Donor vibrato & natural pitch-wobble contour onto Host Body [0..1] (vs --micro-drift scale)
    --transients <0..1>        Crossfade Hits (1 - t) * Host + t * Donor [0..1] (0.0=100% Host, 0.5=50/50 blend, 1.0=100% Donor replacement; default: 0.0)
    --dust <0..1>              Crossfade Dust (1 - t) * Host + t * Donor [0..1] (0.0=100% Host, 0.5=50/50 blend, 1.0=100% Donor replacement; default: 0.0)
    --bit-depth 16|24|32|32f|float32  Output WAV format (default: 24; auto-promotes to 32f with --bypass-ceiling)
    --max-seconds <sec>        Trim host/donor audio (0 = full untrimmed clip)
    --mutate <0..1>            Apply deterministic random perturbation
    --mutate-all               Also mutate Pitch, Time Stretch, and Sub-Lock during --mutate
    --seed <seed>              Deterministic RNG seed for --mutate (default: fresh random seed per run, printed for replay)
    --extreme                  Unlock extra-wide sound-design slider ranges
    -q, --quiet                Suppress warnings and progress lines
    --json                     Emit schema_version 1 JSON summary
    -h, --help                 Print help for chimera

HOW CHIMERA BLENDING WORKS:
    --body reshapes the Host's brightness & tone color toward the Donor's tone shape while keeping the Host's pitched notes intact
    (shapes active Host tones). --drift / --donor-drift transfers the Donor's vibrato and flutter onto Host notes (whereas
    --micro-drift scales overall drift depth). --transients and --dust crossfade via (1 - t) * Host + t * Donor:
    0.0 keeps 100% Host, 0.5 blends 50/50, and 1.0 replaces Host Hits/Dust completely with Donor (not additive layering).
    Host also determines the output length (via --align), sample rate, and channel count (mono/stereo); Donor is automatically resampled and mono/stereo-matched before grafting.

STAGE 2-5 SCULPT FLAGS (applied after Stage 1 Chimera blend):
    --pitch-semitones <st>, --pitch-erb <erb>, --dispersion <ratio>, --time-stretch <ratio>,
    --tone-tilt <-1..1>, --micro-drift <ratio> (Tape vibrato & natural pitch-wobble depth multiplier (default: 1.0)), --punch <ratio>, --tonal-mix <ratio>, --dust-mix <ratio>,
    --blend-clash, --dissonance <-1..1>, --grit, --roughness <0..2>, --sub-lock, --sub-clean <0..1>, --sub-clean-cutoff <hz>, --sub-mono,
    --missing-fund <0..1>, --squeeze <0..1>, --squeeze-ratio <ratio>, --warmth <drive>,
    --warmth-bias <-1..1> (0.0 = balanced pure tape warmth; <0 = dusty lo-fi warmth, >0 = punchy tube bite [-1..1]),
    --fracture <0..1>, --duck <0..1>, --duck-dust <0..1>, --duck-release-ms <ms>, --shimmer <0..1>,
    --body-fx <0..1>, --hits-fx <0..1>, --dust-fx <0..1>,
    --bypass-body-fx, --no-bypass-body-fx, --bypass-hits-fx, --no-bypass-hits-fx,
    --bypass-hits-squeeze, --no-bypass-hits-squeeze, --bypass-dust-fx, --no-bypass-dust-fx,
    --body-squeeze <0..1>, --hits-squeeze <0..1>, --dust-squeeze <0..1>,
    --body-warmth <drive>, --hits-warmth <drive>, --dust-warmth <drive>,
    --output-gain-db <db>, --bypass-ceiling

SCRIPT ALIASES:
    --sub-clean (--sub-lock), --dissonance (--blend-clash), --roughness (--grit),
    --asymmetry (--warmth-bias), --tonal-nl (--body-fx), --transient-nl (--hits-fx), --dust-nl (--dust-fx),
    --preserve-transients (--bypass-hits-fx), --no-preserve-transients (--no-bypass-hits-fx),
    --preserve-transient-crest (--bypass-hits-squeeze),
    --no-preserve-transient-crest (--no-bypass-hits-squeeze)

PRECEDENCE:
    default -> --recipe -> --preset -> --params-json (merged) -> CLI flags -> --mutate

{}
{}
{}",
                format_recipes_summary(),
                format_presets_summary(),
                format_ranges_table()
            );
        }
        "presets" => {
            out_println!(
                "\
USAGE:
    sacredwaves presets [<slug_or_name>] [OPTIONS]

OPTIONS:
    --recipes     Show only built-in Chimera recipes
    --all         Expand --full or --cards to include Chimera recipes, or emit 'preset/recipe\tslug' lines under -q (default already shows both summaries)
    --cards       Print <= 78-column cards (all presets/recipes, or a single preset/recipe)
    --full        Print full parameter table (all presets) or all fields incl. defaults (single preset)
    --json        Emit schema_version 1 JSON listing presets/recipes or inspecting one
    -q, --quiet   Print bare slugs one per line (preset slugs by default, recipe slugs with --recipes, or 'preset/recipe\\tslug' with --all; keeps --cards/--full tables without headers/notes)
    -h, --help    Print help for presets

TIP:
    --only-body / --only-hits / --only-dust (--solo body|hits|dust) on sculpt/stems/chimera
    applies a non-destructive layer solo on top of any --preset (matching the Web UI's
    Body Only / Hits Only / Dust Only buttons).

JSON MIRRORS:
    All canonical JSON outputs (GET /api/presets, GET /api/patch, POST /api/export sidecars,
    Web UI patch export, and CLI --write-patch / --json) emit only canonical
    psycho.sub_clean_strength and psycho.dissonance_gravity (omitting macros.sub_lock and
    macros.blend_clash), while incoming JSON patch mergers (--params-json, POST /api/patch,
    POST /api/preview) and Rust SculptParams fields still accept macros.sub_lock and
    macros.blend_clash as deprecated auto-synced v0.1 compatibility mirrors (so hand-authored
    JSON patches should edit psycho.* or omit the unused mirror).

{}
{}
{}",
                format_presets_summary(),
                format_recipes_summary(),
                format_ranges_table()
            );
        }
        "stems" => out_println!(
            "\
USAGE:
    sacredwaves stems <input_path|demo:corner*|->... --out-dir <dir> [OPTIONS]
    sacredwaves stems --load-ir <file.swir> --out-dir <dir> [OPTIONS]

OPTIONS:
    --out-dir <dir>            Output directory for *_body.wav, *_hits.wav, *_dust.wav (required; directory inputs scan top-level supported audio files sorted alphabetically—pass subdirectories like pack/kicks pack/snares or pack/*/ for nested packs)
    -r, --recursive            Recursively walk directory inputs and preserve subfolder structure under --out-dir
    --stem-prefix <prefix>     Override stem filename prefix (single input only)
    --prefix <str>             Batch filename prefix for stem outputs
    --suffix <str>             Batch filename suffix (inserted before _body/_hits/_dust.wav)
    --continue-on-error        Keep processing remaining batch inputs if one fails
    --preset <name>            Built-in preset applied before stem rendering
    --params-json <file|->     Load JSON patch (or '-' for stdin) and merge onto --preset
    --write-patch <file|->     Write resolved SculptParams JSON patch
    --layers <list|all>        Export only comma-separated layers (body,hits,dust,all)
    --only-body                Export only Body stem (alias for --solo body)
    --only-hits                Export only Hits stem (alias for --solo hits)
    --only-dust                Export only Dust stem (alias for --solo dust)
    --solo body|hits|dust      Export only soloed stem layer(s) (repeatable)
    --mute body|hits|dust      Omit muted stem layer(s) (repeatable)
    Tip (Solo vs Preset):      --only-body / --only-hits / --only-dust (--solo body|hits|dust) applies a non-destructive layer solo on top of any --preset (matching the Web UI's Body Only / Hits Only / Dust Only buttons).
    --fft-size 2048|4096       Analysis window: 2048 tight drums, 4096 deep bass & bells (default: 2048)
    --save-ir <file.swir>      Save 3-layer analysis cache (.swir — Body/Hits/Dust breakdown, not a reverb impulse response; single input only)
    --load-ir <file.swir>      Skip audio load/decompose and reuse a saved .swir 3-layer analysis cache
    --bit-depth 16|24|32|32f|float32  Output WAV format (default: 24; auto-promotes to 32f with --bypass-ceiling)
    --max-seconds <sec>        Trim input clip before analysis (0 = full untrimmed clip)
    --mutate <0..1>            Apply deterministic random perturbation
    --mutate-all               Also mutate Pitch, Time Stretch, and Sub-Lock during --mutate
    --seed <seed>              Deterministic RNG seed for --mutate (default: fresh random seed per run, printed for replay)
    --extreme                  Unlock extra-wide sound-design slider ranges
    --json                     Emit schema_version 1 JSON summary
    -q, --quiet                Suppress progress lines
    -h, --help                 Print help for stems

STAGE 2-5 SCULPT FLAGS:
    Supports all sculpt Stage 2-5 flags including --pitch-erb, --pitch-semitones,
    --micro-drift <ratio> (Tape vibrato & natural pitch-wobble depth multiplier (default: 1.0)),
    --sub-lock, --sub-clean <0..1>, --blend-clash / --dissonance, --grit, --roughness <0..2>, --duck-release-ms,
    --asymmetry / --warmth-bias, --body-fx / --tonal-nl, --hits-fx / --transient-nl, --dust-fx / --dust-nl,
    --bypass-body-fx, --no-bypass-body-fx,
    --bypass-hits-fx (--preserve-transients),
    --no-bypass-hits-fx (--no-preserve-transients),
    --bypass-hits-squeeze (--preserve-transient-crest),
    --no-bypass-hits-squeeze (--no-preserve-transient-crest),
    --bypass-dust-fx, --no-bypass-dust-fx,
    --body-squeeze, --hits-squeeze, --dust-squeeze, --body-warmth, --hits-warmth, --dust-warmth,
    --sub-mono, --output-gain-db, --bypass-ceiling."
        ),
        "demo" => out_println!(
            "\
USAGE:
    sacredwaves demo [OPTIONS]

Renders the 5-file built-in showcase (01_demo1_original, 02_demo2_glass_bell,
03_demo1_squeeze_warmth, 04_demo2_lofi_cassette, 05_chimera_body_x_drum_hits)
using zero external audio files.

OPTIONS:
    --out, --out-dir <dir>            Output directory (default: exports/demo_showcase)
    --bit-depth 16|24|32|32f|float32  Output WAV format (default: 24)
    --json                            Emit schema_version 1 JSON summary
    -q, --quiet                       Suppress progress lines
    -h, --help                        Print help for demo"
        ),
        "torture-suite" => out_println!(
            "\
USAGE:
    sacredwaves torture-suite [OPTIONS]

Resolves 4 corner fixtures (via --fixtures-dir / SACREDWAVES_FIXTURES_DIR with
automatic per-corner fallback to built-in demo:corner1..4 when a folder has 1-3 files)
and renders 8 presets + 3 Phase 4/extreme renders + manifest.json.

OPTIONS:
    --out, --out-dir <dir>            Output directory (default: exports/torture_suite)
    --bit-depth 16|24|32|32f|float32  Output WAV format (default: 24)
    --fft-size 2048|4096              Analysis window: 2048 tight drums, 4096 deep bass & bells (default: 2048)
    --max-seconds <sec>               Max clip duration per fixture (default: 12.0; 0 = untrimmed)
    --synthetic                       Force built-in deterministic demo:corner1..4 fixtures
    --fixtures-dir <dir>              Directory of local audio fixtures (.wav/.m4a/.mp4/.flac/.aif/.aiff/.mp3/.caf/.ogg/.opus/.aac; errors if missing/empty)
    --json                            Emit schema_version 1 JSON summary
    -q, --quiet                       Suppress progress lines
    -h, --help                        Print help for torture-suite"
        ),
        "inspect-ir" => out_println!(
            "\
USAGE:
    sacredwaves inspect-ir <file.swir> [OPTIONS]

Inspects a SWIR0001 3-layer analysis cache (.swir — saved Body, Hits, and Dust breakdown, not a reverb impulse response) produced by
'sacredwaves analyze --export-ir' or '--save-ir'.

OPTIONS:
    --json        Emit schema_version 1 JSON IR summary
    -q, --quiet   Suppress auxiliary lines
    -h, --help    Print help for inspect-ir"
        ),
        "serve" => out_println!(
            "\
USAGE:
    sacredwaves serve [OPTIONS]

OPTIONS:
    --port <port>     TCP port to bind (default: 7878; 0 picks an ephemeral port)
    --exports <dir>   Directory for exported WAVs and JSON patches (default: exports)
    --open            Open http://127.0.0.1:<port> in default web browser
    -q, --quiet       Suppress startup banner
    -h, --help        Print help for serve"
        ),
        "version" => out_println!("USAGE:\n    sacredwaves version"),
        "help" => out_println!("USAGE:\n    sacredwaves help [subcommand]"),
        other => {
            let hint = match closest_match(other, SUBCOMMANDS, 4) {
                Some(sug) => format!("did you mean '{sug}'?"),
                None => "run 'sacredwaves --help' to list valid commands".to_string(),
            };
            return Err(CliError::usage(
                format!("unknown help topic '{other}'"),
                Some(hint),
            ));
        }
    }
    Ok(())
}

fn expand_tilde(raw: &str) -> PathBuf {
    if raw == "~" {
        if let Ok(home) = env::var("HOME") {
            return PathBuf::from(home);
        }
    } else if let Some(rest) = raw.strip_prefix("~/") {
        if let Ok(home) = env::var("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(raw)
}

fn resolve_input_path(raw: &str) -> PathBuf {
    if demo_fixtures::is_demo_uri(raw) {
        PathBuf::from(raw.trim())
    } else {
        expand_tilde(raw)
    }
}

fn is_directory_input(raw: &str) -> bool {
    !demo_fixtures::is_demo_uri(raw) && raw.trim() != "-" && resolve_input_path(raw).is_dir()
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BatchInputItem {
    input: String,
    rel_dir: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ExpandedBatchInputs {
    items: Vec<BatchInputItem>,
    warnings: Vec<String>,
}

fn resolve_unique_scope_dir(
    dir_path: &Path,
    used_scopes: &mut std::collections::HashSet<String>,
) -> PathBuf {
    let base_os = dir_path
        .file_name()
        .map(|n| n.to_os_string())
        .or_else(|| {
            fs::canonicalize(dir_path)
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_os_string()))
        })
        .unwrap_or_else(|| std::ffi::OsString::from("dir"));
    let raw_str = base_os.to_string_lossy();
    let base_str = if raw_str.is_empty() || raw_str == "." || raw_str == ".." {
        "dir".to_string()
    } else {
        raw_str.to_string()
    };
    let mut candidate = base_str.clone();
    let mut idx = 2usize;
    while !used_scopes.insert(candidate.to_ascii_lowercase()) {
        candidate = format!("{base_str}_{idx}");
        idx += 1;
    }
    PathBuf::from(candidate)
}

fn collect_recursive_audio_files(
    dir_path: &Path,
    rel_dir: &Path,
    visited_dirs: &mut std::collections::HashSet<PathBuf>,
    items: &mut Vec<BatchInputItem>,
) -> Result<(), CliError> {
    let entries = fs::read_dir(dir_path).map_err(|e| {
        CliError::usage(
            format!("cannot read directory '{}': {e}", dir_path.display()),
            None,
        )
    })?;
    let mut files: Vec<(String, String, PathBuf)> = Vec::new();
    let mut subdirs: Vec<(String, String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if p.is_dir() {
            subdirs.push((lower, name, p));
        } else if p.is_file() && is_audio_file(&p) {
            files.push((lower, name, p));
        }
    }
    files.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    subdirs.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });

    for (_, _, p) in files {
        items.push(BatchInputItem {
            input: p.to_string_lossy().to_string(),
            rel_dir: rel_dir.to_path_buf(),
        });
    }
    for (_, sub_name, sub_path) in subdirs {
        if let Ok(canon) = fs::canonicalize(&sub_path) {
            if !visited_dirs.insert(canon) {
                continue;
            }
        }
        let next_rel = rel_dir.join(&sub_name);
        collect_recursive_audio_files(&sub_path, &next_rel, visited_dirs, items)?;
    }
    Ok(())
}

fn expand_batch_inputs(
    inputs: &[String],
    recursive: bool,
) -> Result<ExpandedBatchInputs, CliError> {
    let dir_input_count = inputs.iter().filter(|r| is_directory_input(r)).count();
    let mut used_scopes: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut expanded = Vec::with_capacity(inputs.len());
    let mut warnings = Vec::new();

    for raw in inputs {
        if !is_directory_input(raw) {
            expanded.push(BatchInputItem {
                input: raw.clone(),
                rel_dir: PathBuf::new(),
            });
            continue;
        }
        let dir_path = resolve_input_path(raw);
        let scope_dir = if dir_input_count >= 2 {
            resolve_unique_scope_dir(&dir_path, &mut used_scopes)
        } else {
            PathBuf::new()
        };

        if recursive {
            let mut visited_dirs: std::collections::HashSet<PathBuf> =
                std::collections::HashSet::new();
            if let Ok(canon) = fs::canonicalize(&dir_path) {
                visited_dirs.insert(canon);
            }
            let start_len = expanded.len();
            collect_recursive_audio_files(&dir_path, &scope_dir, &mut visited_dirs, &mut expanded)?;
            if expanded.len() == start_len {
                return Err(CliError::usage(
                    format!(
                        "'{}' is a directory containing zero supported audio files (.wav, .flac, .mp3, .m4a, .aac, .ogg, .aif, .aiff, .mp4, .caf, .opus)",
                        dir_path.display()
                    ),
                    Some("pass a directory containing supported audio files".to_string()),
                ));
            }
            continue;
        }

        let entries = fs::read_dir(&dir_path).map_err(|e| {
            CliError::usage(
                format!("cannot read directory '{}': {e}", dir_path.display()),
                None,
            )
        })?;
        let mut matched: Vec<(String, String, PathBuf)> = Vec::new();
        let mut subdirs: Vec<(String, String)> = Vec::new();
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    subdirs.push((name.to_ascii_lowercase(), name.to_string()));
                }
            } else if p.is_file() && is_audio_file(&p) {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    matched.push((name.to_ascii_lowercase(), name.to_string(), p));
                }
            }
        }
        if matched.is_empty() {
            let hint = if !subdirs.is_empty() {
                let base_lossy = dir_path.to_string_lossy();
                let base = base_lossy.trim_end_matches(['/', '\\']);
                format!(
                    "directory inputs scan top-level audio files only; pass subdirectories directly (e.g. '{base}/sub1' '{base}/sub2') or add -r / --recursive"
                )
            } else {
                "pass a directory containing supported audio files".to_string()
            };
            return Err(CliError::usage(
                format!(
                    "'{}' is a directory containing zero supported audio files (.wav, .flac, .mp3, .m4a, .aac, .ogg, .aif, .aiff, .mp4, .caf, .opus)",
                    dir_path.display()
                ),
                Some(hint),
            ));
        }
        if !subdirs.is_empty() {
            subdirs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            let names: Vec<&str> = subdirs.iter().map(|(_, n)| n.as_str()).collect();
            let noun = if subdirs.len() == 1 {
                "subdirectory"
            } else {
                "subdirectories"
            };
            warnings.push(format!(
                "directory '{}' contains {} skipped {noun} ({}); pass -r / --recursive to include nested subfolders while preserving sample-pack folder structure",
                dir_path.display(),
                subdirs.len(),
                names.join(", ")
            ));
        }
        matched.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        for (_, _, p) in matched {
            expanded.push(BatchInputItem {
                input: p.to_string_lossy().to_string(),
                rel_dir: scope_dir.clone(),
            });
        }
    }

    Ok(ExpandedBatchInputs {
        items: expanded,
        warnings,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum OutputTarget {
    File(PathBuf),
    Stdout,
}

fn validate_output_path(raw: &str, flag: &str) -> Result<PathBuf, CliError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CliError::usage(
            format!("'{flag}' requires a non-empty path"),
            Some("provide a valid output file or directory path".to_string()),
        ));
    }
    if trimmed == "-" {
        return Err(CliError::usage(
            format!("literal '-' is not allowed for '{flag}'"),
            Some("output path cannot be '-' (stdout is reserved); provide a file path".to_string()),
        ));
    }
    Ok(expand_tilde(trimmed))
}

fn validate_wav_output(raw: &str, flag: &str) -> Result<OutputTarget, CliError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CliError::usage(
            format!("'{flag}' requires a non-empty .wav path or '-'"),
            Some("example: -o output.wav or -o -".to_string()),
        ));
    }
    if trimmed == "-" {
        return Ok(OutputTarget::Stdout);
    }
    let path = expand_tilde(trimmed);
    let is_wav = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("wav"))
        .unwrap_or(false);
    if !is_wav {
        return Err(CliError::usage(
            format!(
                "output path '{trimmed}' for '{flag}' must end with '.wav' (or use '-' for stdout)"
            ),
            Some("provide a path ending with .wav, e.g. -o output.wav".to_string()),
        ));
    }
    Ok(OutputTarget::File(path))
}

fn sanitize_filename_stem(raw_input: &str) -> String {
    if raw_input.trim() == "-" {
        return "stdin".to_string();
    }
    let base = if demo_fixtures::is_demo_uri(raw_input) {
        if let Some(canonical) = demo_fixtures::resolve_demo_slug(raw_input) {
            canonical.strip_prefix("demo:").unwrap_or(canonical)
        } else {
            raw_input.trim().strip_prefix("demo:").unwrap_or(raw_input)
        }
    } else {
        Path::new(raw_input)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("audio")
    };

    let mut clean = String::with_capacity(base.len());
    for ch in base.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-') {
            clean.push(ch);
        } else {
            clean.push('_');
        }
    }
    let clean = clean.trim_matches('_').to_string();
    if clean.is_empty() {
        "audio".to_string()
    } else {
        clean
    }
}

fn next_value(args: &[String], idx: &mut usize, flag: &str) -> Result<String, CliError> {
    *idx += 1;
    args.get(*idx).cloned().ok_or_else(|| {
        CliError::usage(
            format!("flag '{flag}' requires a value"),
            Some("provide a value after the flag".to_string()),
        )
    })
}

fn parse_f64_arg(args: &[String], idx: &mut usize, flag: &str) -> Result<f64, CliError> {
    let raw = next_value(args, idx, flag)?;
    let val = raw.parse::<f64>().map_err(|_| {
        CliError::usage(
            format!("invalid float for '{flag}': '{raw}'"),
            Some("expected a finite decimal number".to_string()),
        )
    })?;
    if !val.is_finite() {
        return Err(CliError::usage(
            format!("non-finite float for '{flag}': '{raw}'"),
            Some("expected a finite decimal number".to_string()),
        ));
    }
    Ok(val)
}

fn parse_positive_f64_arg(args: &[String], idx: &mut usize, flag: &str) -> Result<f64, CliError> {
    let val = parse_f64_arg(args, idx, flag)?;
    if val <= 0.0 {
        return Err(CliError::usage(
            format!("'{flag}' must be > 0.0 (got {val})"),
            None,
        ));
    }
    Ok(val)
}

fn parse_nonnegative_f64_arg(
    args: &[String],
    idx: &mut usize,
    flag: &str,
) -> Result<f64, CliError> {
    let val = parse_f64_arg(args, idx, flag)?;
    if val < 0.0 {
        return Err(CliError::usage(
            format!("'{flag}' must be >= 0.0 (0 means full untrimmed clip; got {val})"),
            None,
        ));
    }
    Ok(val)
}

fn parse_unit_f64_arg(args: &[String], idx: &mut usize, flag: &str) -> Result<f64, CliError> {
    let val = parse_f64_arg(args, idx, flag)?;
    if !(0.0..=1.0).contains(&val) {
        return Err(CliError::usage(
            format!("'{flag}' must be in [0.0, 1.0] (got {val})"),
            None,
        ));
    }
    Ok(val)
}

fn parse_u16_arg(args: &[String], idx: &mut usize, flag: &str) -> Result<u16, CliError> {
    let raw = next_value(args, idx, flag)?;
    raw.parse::<u16>().map_err(|_| {
        CliError::usage(
            format!("invalid port/integer for '{flag}': '{raw}'"),
            Some("expected an integer in 0..65535".to_string()),
        )
    })
}

fn parse_u64_arg(args: &[String], idx: &mut usize, flag: &str) -> Result<u64, CliError> {
    let raw = next_value(args, idx, flag)?;
    raw.parse::<u64>().map_err(|_| {
        CliError::usage(
            format!("invalid unsigned integer for '{flag}': '{raw}'"),
            Some("expected a non-negative integer".to_string()),
        )
    })
}

fn parse_fft_size_arg(args: &[String], idx: &mut usize, flag: &str) -> Result<usize, CliError> {
    let raw = next_value(args, idx, flag)?;
    match raw.trim() {
        "2048" => Ok(2048),
        "4096" => Ok(4096),
        _ => Err(CliError::usage(
            format!("invalid --fft-size '{raw}'"),
            Some("expected 2048 or 4096".to_string()),
        )),
    }
}

fn parse_bit_depth(raw: &str) -> Result<ExportBitDepth, CliError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "16" => Ok(ExportBitDepth::Pcm16),
        "24" => Ok(ExportBitDepth::Pcm24),
        "32" | "32f" | "float32" => Ok(ExportBitDepth::Float32),
        _ => Err(CliError::usage(
            format!("invalid --bit-depth '{raw}'"),
            Some("expected 16, 24, 32, 32f, or float32".to_string()),
        )),
    }
}

#[derive(Default, Clone, Copy)]
struct SoloMuteSelection {
    explicit_layers: Option<LayerMask>,
    solo_tonal: bool,
    solo_transients: bool,
    solo_dust: bool,
    mute_tonal: bool,
    mute_transients: bool,
    mute_dust: bool,
}

impl SoloMuteSelection {
    fn any_set(self) -> bool {
        self.explicit_layers.is_some()
            || self.solo_tonal
            || self.solo_transients
            || self.solo_dust
            || self.mute_tonal
            || self.mute_transients
            || self.mute_dust
    }

    fn parse_layers(&mut self, raw: &str) -> Result<(), CliError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(CliError::usage(
                "--layers requires a comma-separated list of body, hits, dust, or all",
                Some("example: --layers body,hits".to_string()),
            ));
        }
        let mut mask = LayerMask {
            tonal: false,
            transients: false,
            dust: false,
        };
        for part in trimmed.split(',') {
            let tok = part.trim().to_ascii_lowercase();
            match tok.as_str() {
                "body" | "tonal" => mask.tonal = true,
                "hits" | "transients" | "transient" => mask.transients = true,
                "dust" => mask.dust = true,
                "all" => {
                    mask.tonal = true;
                    mask.transients = true;
                    mask.dust = true;
                }
                "" => {
                    return Err(CliError::usage(
                        format!("empty layer entry in --layers '{raw}'"),
                        Some("expected comma-separated body, hits, dust, or all".to_string()),
                    ));
                }
                other => {
                    return Err(CliError::usage(
                        format!("invalid layer '{other}' for --layers"),
                        Some("expected comma-separated body, hits, dust, or all".to_string()),
                    ));
                }
            }
        }
        self.explicit_layers = Some(mask);
        Ok(())
    }

    fn parse_solo(&mut self, raw: &str) -> Result<(), CliError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "body" | "tonal" => self.solo_tonal = true,
            "hits" | "transients" | "transient" => self.solo_transients = true,
            "dust" => self.solo_dust = true,
            _ => {
                return Err(CliError::usage(
                    format!("invalid layer '{raw}' for --solo"),
                    Some("expected body, hits, or dust".to_string()),
                ));
            }
        }
        Ok(())
    }

    fn parse_mute(&mut self, raw: &str) -> Result<(), CliError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "body" | "tonal" => self.mute_tonal = true,
            "hits" | "transients" | "transient" => self.mute_transients = true,
            "dust" => self.mute_dust = true,
            _ => {
                return Err(CliError::usage(
                    format!("invalid layer '{raw}' for --mute"),
                    Some("expected body, hits, or dust".to_string()),
                ));
            }
        }
        Ok(())
    }

    fn resolve(self, json_mask: Option<LayerMask>) -> LayerMask {
        if !self.any_set() {
            return json_mask.unwrap_or_default();
        }
        let base = self.explicit_layers.unwrap_or_default();
        let any_solo = self.solo_tonal || self.solo_transients || self.solo_dust;
        LayerMask {
            tonal: base.tonal && (!any_solo || self.solo_tonal) && !self.mute_tonal,
            transients: base.transients
                && (!any_solo || self.solo_transients)
                && !self.mute_transients,
            dust: base.dust && (!any_solo || self.solo_dust) && !self.mute_dust,
        }
    }
}

fn load_audio_input(raw: &str) -> Result<AudioBuffer, CliError> {
    if raw.trim() == "-" {
        let mut bytes = Vec::new();
        io::stdin().read_to_end(&mut bytes).map_err(|e| {
            CliError::runtime(format!("failed to read audio bytes from stdin: {e}"), None)
        })?;
        audio_io::load_audio_bytes(&bytes, None).map_err(|e| {
            CliError::runtime(
                format!("failed to decode audio from stdin: {e}"),
                Some("pipe valid WAV/FLAC/M4A/MP3 audio bytes into stdin".to_string()),
            )
        })
    } else {
        let path = resolve_input_path(raw);
        audio_io::load_audio(&path).map_err(|e| {
            CliError::runtime(
                format!("failed to load '{}': {e}", path.display()),
                Some(
                    "pass a valid audio path, '-' for stdin, or built-in URI like demo:corner1_percussive"
                        .to_string(),
                ),
            )
        })
    }
}

fn display_input_label(raw: &str) -> String {
    if raw.trim() == "-" {
        "-".to_string()
    } else {
        resolve_input_path(raw).to_string_lossy().to_string()
    }
}

fn bit_depth_label(depth: ExportBitDepth) -> &'static str {
    match depth {
        ExportBitDepth::Pcm16 => "16-bit PCM",
        ExportBitDepth::Pcm24 => "24-bit PCM",
        ExportBitDepth::Float32 => "32-bit Float",
    }
}

fn parse_alignment(raw: &str) -> Result<AlignmentMode, CliError> {
    match raw.to_ascii_lowercase().as_str() {
        "loop" | "loop_donor" | "loopdonor" => Ok(AlignmentMode::LoopDonor),
        "stretch" | "stretch_donor_to_host" | "stretchdonortohost" => {
            Ok(AlignmentMode::StretchDonorToHost)
        }
        "trim" | "pad" | "trim_or_pad" | "trim_or_pad_to_host" | "trimorpadtohost" => {
            Ok(AlignmentMode::TrimOrPadToHost)
        }
        _ => Err(CliError::usage(
            format!("invalid --align '{raw}'"),
            Some("expected loop, stretch, or trim".to_string()),
        )),
    }
}

fn alignment_slug(mode: AlignmentMode) -> &'static str {
    match mode {
        AlignmentMode::LoopDonor => "loop",
        AlignmentMode::StretchDonorToHost => "stretch",
        AlignmentMode::TrimOrPadToHost => "trim",
    }
}

fn trim_audio(mut audio: AudioBuffer, max_seconds: Option<f64>) -> Result<AudioBuffer, CliError> {
    if audio.sample_rate == 0 || audio.channels.is_empty() {
        return Err(CliError::runtime(
            "loaded audio buffer is empty or has invalid sample rate",
            None,
        ));
    }
    if let Some(secs) = max_seconds {
        if !secs.is_finite() || secs < 0.0 {
            return Err(CliError::usage(
                format!("--max-seconds must be >= 0 (got {secs})"),
                Some("use 0 for the full untrimmed clip".to_string()),
            ));
        }
        if secs == 0.0 {
            return Ok(audio);
        }
        let max_samples = ((secs * audio.sample_rate as f64).round() as usize).max(1);
        for ch in &mut audio.channels {
            if ch.len() > max_samples {
                ch.truncate(max_samples);
            }
        }
    }
    Ok(audio)
}

fn ensure_parent_dir(path: &Path) -> Result<(), CliError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| {
                CliError::runtime(
                    format!(
                        "failed to create output directory '{}': {e}",
                        parent.display()
                    ),
                    None,
                )
            })?;
        }
    }
    Ok(())
}

fn amp_to_dbfs(amp: f64) -> f64 {
    if !amp.is_finite() || amp <= 1e-15 {
        DBFS_FLOOR
    } else {
        (20.0 * amp.log10()).max(DBFS_FLOOR)
    }
}

fn dbfs_to_amp(db: f64) -> f64 {
    if !db.is_finite() || db <= DBFS_FLOOR {
        0.0
    } else {
        10.0_f64.powf(db / 20.0)
    }
}

fn sanitize_affix(raw: &str, flag: &str) -> Result<String, CliError> {
    if raw.contains('/') || raw.contains('\\') || raw.contains("..") {
        return Err(CliError::usage(
            format!("'{flag}' cannot contain path separators or '..' (got '{raw}')"),
            Some("use simple filename characters such as letters, digits, '_', or '-'".to_string()),
        ));
    }
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    Ok(clean)
}

fn compute_audio_metrics_with_quantized(
    audio: &AudioBuffer,
    depth: Option<ExportBitDepth>,
) -> AudioMetrics {
    let total_samples = audio.channels.first().map_or(0, |c| c.len());
    let duration_sec = if audio.sample_rate > 0 {
        total_samples as f64 / audio.sample_rate as f64
    } else {
        0.0
    };

    if let Some(d) = depth {
        let q = audio_io::measure_quantized_wav_stats(audio, d);
        let per_channel = q
            .channel_rms_dbfs
            .iter()
            .zip(&q.channel_peaks_dbfs)
            .enumerate()
            .map(|(idx, (&ch_rms_db, &ch_peak_db))| {
                let ch_rms = dbfs_to_amp(ch_rms_db);
                let ch_peak = dbfs_to_amp(ch_peak_db);
                let ch_crest = if ch_rms > 1e-15 && ch_peak > 1e-15 {
                    ch_peak_db - ch_rms_db
                } else {
                    0.0
                };
                ChannelMetrics {
                    channel: idx,
                    rms: ch_rms,
                    peak: ch_peak,
                    rms_dbfs: ch_rms_db,
                    peak_dbfs: ch_peak_db,
                    crest_factor_db: ch_crest,
                }
            })
            .collect();
        return AudioMetrics {
            duration_sec,
            total_samples,
            rms: dbfs_to_amp(q.rms_dbfs),
            peak: dbfs_to_amp(q.peak_dbfs),
            rms_dbfs: q.rms_dbfs,
            peak_dbfs: q.peak_dbfs,
            crest_factor_db: q.crest_factor_db,
            clipped_samples: q.clipped_samples,
            per_channel,
        };
    }

    let mut sum_sq = 0.0_f64;
    let mut count = 0usize;
    let mut peak = 0.0_f64;
    let mut per_channel = Vec::with_capacity(audio.channels.len());

    for (idx, ch) in audio.channels.iter().enumerate() {
        let mut ch_sq = 0.0_f64;
        let mut ch_n = 0usize;
        let mut ch_peak = 0.0_f64;
        for &s in ch {
            if s.is_finite() {
                let sq = s * s;
                sum_sq += sq;
                ch_sq += sq;
                let a = s.abs();
                if a > peak {
                    peak = a;
                }
                if a > ch_peak {
                    ch_peak = a;
                }
                count += 1;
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
        per_channel.push(ChannelMetrics {
            channel: idx,
            rms: ch_rms,
            peak: ch_peak,
            rms_dbfs: ch_rms_db,
            peak_dbfs: ch_peak_db,
            crest_factor_db: ch_crest,
        });
    }

    let rms = if count > 0 {
        (sum_sq / count as f64).sqrt()
    } else {
        0.0
    };
    let rms_dbfs = amp_to_dbfs(rms);
    let peak_dbfs = amp_to_dbfs(peak);
    let crest_factor_db = if rms > 1e-15 && peak > 1e-15 {
        peak_dbfs - rms_dbfs
    } else {
        0.0
    };

    AudioMetrics {
        duration_sec,
        total_samples,
        rms,
        peak,
        rms_dbfs,
        peak_dbfs,
        crest_factor_db,
        clipped_samples: 0,
        per_channel,
    }
}

fn compute_audio_metrics(audio: &AudioBuffer) -> AudioMetrics {
    compute_audio_metrics_with_quantized(audio, None)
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

fn compute_identity_null_db(reference: &AudioBuffer, reconstructed: &AudioBuffer) -> f64 {
    let mut sig = 0.0_f64;
    let mut err = 0.0_f64;
    for (a, b) in reference.channels.iter().zip(&reconstructed.channels) {
        for (&sa, &sb) in a.iter().zip(b.iter()) {
            if sa.is_finite() && sb.is_finite() {
                sig += sa * sa;
                let d = sa - sb;
                err += d * d;
            }
        }
    }
    if err <= 0.0 {
        DBFS_FLOOR
    } else {
        (10.0 * (err / sig.max(1e-30)).log10()).max(DBFS_FLOOR)
    }
}

fn compute_dust_rms(anatomy: &SoundAnatomy) -> f64 {
    let mut sum_sq = 0.0_f64;
    let mut count = 0usize;
    for ch in &anatomy.dust.raw_residual {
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

fn fmt_json_f64(v: f64) -> String {
    if !v.is_finite() {
        return "0.0".to_string();
    }
    let clean = if v == 0.0 { 0.0 } else { v };
    format!("{clean}")
}

fn json_str(s: &str) -> String {
    format!("\"{}\"", presets::json_escape(s))
}

fn format_json_f64_array(vals: &[f64]) -> String {
    vals.iter()
        .map(|&v| fmt_json_f64(v))
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_per_channel_json(per_channel: &[ChannelMetrics], indent: &str) -> String {
    let mut out = String::from("[\n");
    for (idx, c) in per_channel.iter().enumerate() {
        let comma = if idx + 1 < per_channel.len() { "," } else { "" };
        out.push_str(&format!(
            "{indent}  {{\n{indent}    \"channel\": {},\n{indent}    \"rms\": {},\n{indent}    \"peak\": {},\n{indent}    \"rms_dbfs\": {},\n{indent}    \"peak_dbfs\": {},\n{indent}    \"crest_factor_db\": {}\n{indent}  }}{}\n",
            c.channel,
            fmt_json_f64(c.rms),
            fmt_json_f64(c.peak),
            fmt_json_f64(c.rms_dbfs),
            fmt_json_f64(c.peak_dbfs),
            fmt_json_f64(c.crest_factor_db),
            comma
        ));
    }
    out.push_str(&format!("{indent}]"));
    out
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

fn format_layer_mask_json(mask: LayerMask) -> String {
    format!(
        "{{\"tonal\": {}, \"transients\": {}, \"dust\": {}}}",
        mask.tonal, mask.transients, mask.dust
    )
}

fn format_patch_json(
    params: &SculptParams,
    chimera: Option<&ChimeraParams>,
    recipe: Option<&str>,
    preset: Option<&str>,
    mask: Option<LayerMask>,
) -> String {
    let mut out = String::from("{\n  \"schema_version\": 1,\n");
    if chimera.is_some() {
        out.push_str("  \"mode\": \"chimera\",\n");
    }
    if let Some(slug) = recipe {
        out.push_str(&format!("  \"recipe\": {},\n", json_str(slug)));
    }
    if let Some(slug) = preset {
        out.push_str(&format!("  \"preset\": {},\n", json_str(slug)));
    }
    if let Some(m) = mask {
        out.push_str(&format!(
            "  \"layer_mask\": {},\n",
            format_layer_mask_json(m)
        ));
    }
    out.push_str("  \"params\": ");
    out.push_str(&presets::format_canonical_sculpt_params_json(params));
    if let Some(ch) = chimera {
        out.push_str(",\n  \"chimera\": ");
        out.push_str(&presets::format_chimera_params_json(ch));
    }
    out.push_str("\n}\n");
    out
}

fn write_patch_target(
    target: &OutputTarget,
    params: &SculptParams,
    chimera: Option<&ChimeraParams>,
    recipe: Option<&str>,
    preset: Option<&str>,
    mask: LayerMask,
) -> Result<(), CliError> {
    let content = format_patch_json(params, chimera, recipe, preset, Some(mask));
    match target {
        OutputTarget::Stdout => {
            write_stdout_str(&content);
            Ok(())
        }
        OutputTarget::File(path) => {
            ensure_parent_dir(path)?;
            fs::write(path, content).map_err(|e| {
                CliError::runtime(
                    format!("failed to write patch '{}': {e}", path.display()),
                    None,
                )
            })
        }
    }
}

fn read_patch_json_raw(spec: &str) -> Result<String, CliError> {
    if spec == "-" {
        let mut buf = String::new();
        io::stdin().read_to_string(&mut buf).map_err(|e| {
            CliError::runtime(format!("failed to read JSON patch from stdin: {e}"), None)
        })?;
        Ok(buf)
    } else {
        let path = expand_tilde(spec);
        fs::read_to_string(&path).map_err(|e| {
            CliError::runtime(
                format!("failed to read JSON patch '{}': {e}", path.display()),
                None,
            )
        })
    }
}

struct MergedPatchJson {
    params: SculptParams,
    chimera: Option<ChimeraParams>,
    mask: Option<LayerMask>,
    warnings: Vec<String>,
}

fn merge_patch_json_str(
    base_params: &SculptParams,
    base_chimera: Option<&ChimeraParams>,
    raw: &str,
    spec: &str,
) -> Result<MergedPatchJson, CliError> {
    let (params, chimera, warnings) = presets::merge_sculpt_patch_json_with_warnings(
        base_params,
        base_chimera,
        raw,
    )
    .map_err(|e| {
        CliError::usage(
            format!("invalid JSON patch '{spec}': {e}"),
            Some("expected wrapped {\"params\": {...}} or bare SculptParams JSON".to_string()),
        )
    })?;
    let mask = presets::parse_patch_layer_mask(raw).map_err(|e| {
        CliError::usage(
            format!("invalid JSON patch '{spec}': {e}"),
            Some(
                "expected layer_mask object with boolean tonal/transients/dust fields".to_string(),
            ),
        )
    })?;
    Ok(MergedPatchJson {
        params,
        chimera,
        mask,
        warnings,
    })
}

const IR_MAGIC: &[u8; 8] = b"SWIR0001";
const MAX_IR_VEC_LEN: usize = 50_000_000;

struct BinWriter {
    buf: Vec<u8>,
}

impl BinWriter {
    fn new() -> Self {
        let mut buf = Vec::with_capacity(64 * 1024);
        buf.extend_from_slice(IR_MAGIC);
        Self { buf }
    }

    fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn usize(&mut self, v: usize) {
        self.u64(v as u64);
    }

    fn f64(&mut self, v: f64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn f64_vec(&mut self, vs: &[f64]) {
        self.usize(vs.len());
        for &v in vs {
            self.f64(v);
        }
    }

    fn f64_vec2(&mut self, vss: &[Vec<f64>]) {
        self.usize(vss.len());
        for vs in vss {
            self.f64_vec(vs);
        }
    }

    fn f64_vec3(&mut self, vsss: &[Vec<Vec<f64>>]) {
        self.usize(vsss.len());
        for vss in vsss {
            self.f64_vec2(vss);
        }
    }
}

struct BinReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> BinReader<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self, CliError> {
        if bytes.len() < IR_MAGIC.len() || &bytes[..IR_MAGIC.len()] != IR_MAGIC {
            return Err(CliError::runtime(
                "invalid IR cache header (expected SacredWaves SWIR0001)",
                None,
            ));
        }
        Ok(Self {
            bytes,
            pos: IR_MAGIC.len(),
        })
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], CliError> {
        if self.bytes.len().saturating_sub(self.pos) < n {
            return Err(CliError::runtime("truncated IR cache file", None));
        }
        let s = &self.bytes[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn u32(&mut self) -> Result<u32, CliError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Result<u64, CliError> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn usize_bounded(&mut self, max_len: usize) -> Result<usize, CliError> {
        let v = self.u64()? as usize;
        if v > max_len {
            return Err(CliError::runtime(
                "corrupt IR cache vector length exceeds bounds",
                None,
            ));
        }
        Ok(v)
    }

    fn f64(&mut self) -> Result<f64, CliError> {
        let b = self.take(8)?;
        Ok(f64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn f64_vec(&mut self) -> Result<Vec<f64>, CliError> {
        let n = self.usize_bounded(MAX_IR_VEC_LEN)?;
        let mut out = Vec::with_capacity(n.min(4096));
        for _ in 0..n {
            out.push(self.f64()?);
        }
        Ok(out)
    }

    fn f64_vec2(&mut self) -> Result<Vec<Vec<f64>>, CliError> {
        let n = self.usize_bounded(65_536)?;
        let mut out = Vec::with_capacity(n.min(256));
        for _ in 0..n {
            out.push(self.f64_vec()?);
        }
        Ok(out)
    }

    fn f64_vec3(&mut self) -> Result<Vec<Vec<Vec<f64>>>, CliError> {
        let n = self.usize_bounded(16)?;
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(self.f64_vec2()?);
        }
        Ok(out)
    }
}

fn save_anatomy_ir(path: &Path, anatomy: &SoundAnatomy) -> Result<(), CliError> {
    ensure_parent_dir(path)?;
    let mut w = BinWriter::new();
    w.u32(anatomy.sample_rate);
    w.usize(anatomy.num_channels);
    w.usize(anatomy.total_samples);

    w.u32(anatomy.grid.sample_rate);
    w.usize(anatomy.grid.fft_size);
    w.usize(anatomy.grid.hop_size);
    w.usize(anatomy.grid.num_bands);
    w.f64_vec(&anatomy.grid.band_center_erb);
    w.f64_vec(&anatomy.grid.band_center_hz);
    w.f64_vec(&anatomy.grid.band_bandwidth_hz);
    w.f64_vec2(&anatomy.grid.band_weights);

    w.usize(anatomy.tonal.tracks.len());
    for tr in &anatomy.tonal.tracks {
        w.u64(tr.id);
        w.usize(tr.channel);
        w.usize(tr.onset_frame);
        w.f64(tr.onset_phase);
        w.usize(tr.points.len());
        for pt in &tr.points {
            w.usize(pt.frame);
            w.f64(pt.erb_smooth);
            w.f64(pt.erb_drift);
            w.f64(pt.amp_smooth);
            w.f64(pt.amp_drift);
            w.f64(pt.inst_phase);
        }
    }

    w.usize(anatomy.transients.events.len());
    for ev in &anatomy.transients.events {
        w.u64(ev.id);
        w.usize(ev.channel);
        w.usize(ev.peak_sample);
        w.usize(ev.frame_index);
        w.usize(ev.duration_samples);
        w.f64_vec(&ev.band_energies);
        w.f64_vec(&ev.local_waveform);
    }

    w.usize(anatomy.dust.num_frames);
    w.f64_vec3(&anatomy.dust.orig_band_envelopes);
    w.f64_vec3(&anatomy.dust.band_envelopes);
    w.f64_vec2(&anatomy.dust.raw_residual);

    for wm in [
        anatomy.tonal_warmth,
        anatomy.transient_warmth,
        anatomy.dust_warmth,
    ] {
        w.f64(wm.drive);
        w.f64(wm.asymmetry);
    }

    fs::write(path, &w.buf).map_err(|e| {
        CliError::runtime(
            format!("failed to write IR cache '{}': {e}", path.display()),
            None,
        )
    })
}

fn load_anatomy_ir(path: &Path) -> Result<SoundAnatomy, CliError> {
    if path.is_dir() {
        return Err(CliError::runtime(
            format!(
                "'{}' is a directory, not a .swir analysis cache file",
                path.display()
            ),
            Some(
                "pass a .swir file produced by 'sacredwaves analyze --export-ir' or '--save-ir'"
                    .to_string(),
            ),
        ));
    }
    let bytes = fs::read(path).map_err(|e| {
        CliError::runtime(
            format!("failed to read IR cache '{}': {e}", path.display()),
            None,
        )
    })?;
    let mut r = BinReader::new(&bytes)?;
    let sample_rate = r.u32()?;
    let num_channels = r.usize_bounded(16)?;
    let total_samples = r.usize_bounded(MAX_IR_VEC_LEN)?;

    let grid = EarGrid {
        sample_rate: r.u32()?,
        fft_size: r.usize_bounded(65_536)?,
        hop_size: r.usize_bounded(65_536)?,
        num_bands: r.usize_bounded(1024)?,
        band_center_erb: r.f64_vec()?,
        band_center_hz: r.f64_vec()?,
        band_bandwidth_hz: r.f64_vec()?,
        band_weights: r.f64_vec2()?,
    };

    let track_count = r.usize_bounded(2_000_000)?;
    let mut tracks = Vec::with_capacity(track_count.min(4096));
    for _ in 0..track_count {
        let id = r.u64()?;
        let channel = r.usize_bounded(16)?;
        let onset_frame = r.usize_bounded(MAX_IR_VEC_LEN)?;
        let onset_phase = r.f64()?;
        let pt_count = r.usize_bounded(2_000_000)?;
        let mut points = Vec::with_capacity(pt_count.min(512));
        for _ in 0..pt_count {
            points.push(PartialPoint {
                frame: r.usize_bounded(MAX_IR_VEC_LEN)?,
                erb_smooth: r.f64()?,
                erb_drift: r.f64()?,
                amp_smooth: r.f64()?,
                amp_drift: r.f64()?,
                inst_phase: r.f64()?,
            });
        }
        tracks.push(PartialTrack {
            id,
            channel,
            onset_frame,
            onset_phase,
            points,
        });
    }

    let event_count = r.usize_bounded(2_000_000)?;
    let mut events = Vec::with_capacity(event_count.min(4096));
    for _ in 0..event_count {
        events.push(TransientEvent {
            id: r.u64()?,
            channel: r.usize_bounded(16)?,
            peak_sample: r.usize_bounded(MAX_IR_VEC_LEN)?,
            frame_index: r.usize_bounded(MAX_IR_VEC_LEN)?,
            duration_samples: r.usize_bounded(MAX_IR_VEC_LEN)?,
            band_energies: r.f64_vec()?,
            local_waveform: r.f64_vec()?,
        });
    }

    let dust = DustLayer {
        num_frames: r.usize_bounded(MAX_IR_VEC_LEN)?,
        orig_band_envelopes: r.f64_vec3()?,
        band_envelopes: r.f64_vec3()?,
        raw_residual: r.f64_vec2()?,
    };

    let tonal_warmth = LayerWarmthState {
        drive: r.f64()?,
        asymmetry: r.f64()?,
    };
    let transient_warmth = LayerWarmthState {
        drive: r.f64()?,
        asymmetry: r.f64()?,
    };
    let dust_warmth = LayerWarmthState {
        drive: r.f64()?,
        asymmetry: r.f64()?,
    };

    Ok(SoundAnatomy {
        sample_rate,
        num_channels,
        total_samples,
        grid,
        tonal: TonalLayer { tracks },
        transients: TransientLayer { events },
        dust,
        tonal_warmth,
        transient_warmth,
        dust_warmth,
    })
}

fn splitmix64_unit(state: &mut u64) -> f64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let u = ((z >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
    2.0 * u - 1.0
}

fn reflect_into_range(raw: f64, min: f64, max: f64) -> f64 {
    if raw < min {
        (min + (min - raw)).clamp(min, max)
    } else if raw > max {
        (max - (raw - max)).clamp(min, max)
    } else {
        raw
    }
}

fn mutate_field(val: &mut f64, name: &str, amount: f64, extreme: bool, rng: &mut u64) {
    if let Some(r) = presets::find_param_range(name, extreme) {
        let span = (r.max - r.min).max(0.0);
        let delta = splitmix64_unit(rng) * amount * 0.5 * span;
        *val = reflect_into_range(*val + delta, r.min, r.max);
    }
}

fn mutate_ratio_field(val: &mut f64, name: &str, amount: f64, extreme: bool, rng: &mut u64) {
    if let Some(r) = presets::find_param_range(name, extreme) {
        let u = splitmix64_unit(rng);
        let base = if *val > 1e-6 { *val } else { r.min.max(0.05) };
        *val = reflect_into_range(base * (u * amount).exp2(), r.min, r.max);
    }
}

static MUTATION_SEED_COUNTER: AtomicU64 = AtomicU64::new(1);

fn generate_mutation_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let nanos_lo = nanos as u64;
    let nanos_hi = (nanos >> 64) as u64;
    let pid = u64::from(process::id());
    let seq = MUTATION_SEED_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut x = nanos_lo
        ^ nanos_hi.rotate_left(17)
        ^ pid.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ seq.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    if x == 0 {
        0x5AC2_ED01_9E37_79B9
    } else {
        x
    }
}

fn apply_mutation(
    params: &mut SculptParams,
    chimera: Option<&mut ChimeraParams>,
    amount: f64,
    seed: u64,
    mutate_all: bool,
) {
    if amount <= 0.0 {
        return;
    }
    let mut rng = seed ^ 0x5AC2_ED01_9E37_79B9;
    let ext = params.extreme_physics;

    if mutate_all {
        if params.macros.pitch_shift_erb.abs() > 1e-12 {
            mutate_field(
                &mut params.macros.pitch_shift_erb,
                "pitch_shift_erb",
                amount,
                ext,
                &mut rng,
            );
        } else {
            mutate_field(
                &mut params.macros.pitch_shift_semitones,
                "pitch_shift_semitones",
                amount,
                ext,
                &mut rng,
            );
        }
        mutate_ratio_field(
            &mut params.macros.time_stretch,
            "time_stretch",
            amount,
            ext,
            &mut rng,
        );
        mutate_ratio_field(
            &mut params.psycho.sub_clean_cutoff_hz,
            "sub_clean_cutoff_hz",
            amount,
            ext,
            &mut rng,
        );
        mutate_field(
            &mut params.psycho.sub_clean_strength,
            "sub_clean_strength",
            amount,
            ext,
            &mut rng,
        );
        params.macros.sub_lock = params.psycho.sub_clean_strength;
    }

    mutate_ratio_field(
        &mut params.macros.dispersion_stretch,
        "dispersion_stretch",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.macros.tone_body_tilt,
        "tone_body_tilt",
        amount,
        ext,
        &mut rng,
    );
    mutate_ratio_field(
        &mut params.macros.micro_drift_scale,
        "micro_drift_scale",
        amount,
        ext,
        &mut rng,
    );
    mutate_ratio_field(
        &mut params.macros.hit_punch,
        "hit_punch",
        amount,
        ext,
        &mut rng,
    );
    mutate_ratio_field(
        &mut params.macros.tonal_mix,
        "tonal_mix",
        amount,
        ext,
        &mut rng,
    );
    mutate_ratio_field(
        &mut params.macros.dust_mix,
        "dust_mix",
        amount,
        ext,
        &mut rng,
    );

    mutate_field(
        &mut params.nonlinear.squeeze_amount,
        "squeeze_amount",
        amount,
        ext,
        &mut rng,
    );
    mutate_ratio_field(
        &mut params.nonlinear.squeeze_ratio,
        "squeeze_ratio",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.nonlinear.warmth_drive,
        "warmth_drive",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.nonlinear.warmth_asymmetry,
        "warmth_asymmetry",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.nonlinear.fracture_steps,
        "fracture_steps",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.nonlinear.transient_duck_tonal,
        "transient_duck_tonal",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.nonlinear.tonal_excite_dust,
        "tonal_excite_dust",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.nonlinear.tonal_nonlinear,
        "tonal_nonlinear",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.nonlinear.transient_nonlinear,
        "transient_nonlinear",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.nonlinear.dust_nonlinear,
        "dust_nonlinear",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.nonlinear.duck_dust,
        "duck_dust",
        amount,
        ext,
        &mut rng,
    );
    mutate_ratio_field(
        &mut params.nonlinear.duck_release_ms,
        "duck_release_ms",
        amount,
        ext,
        &mut rng,
    );
    for (opt_val, name) in [
        (&mut params.nonlinear.body_squeeze, "body_squeeze"),
        (&mut params.nonlinear.hits_squeeze, "hits_squeeze"),
        (&mut params.nonlinear.dust_squeeze, "dust_squeeze"),
        (&mut params.nonlinear.body_warmth, "body_warmth"),
        (&mut params.nonlinear.hits_warmth, "hits_warmth"),
        (&mut params.nonlinear.dust_warmth, "dust_warmth"),
    ] {
        if let Some(ref mut v) = opt_val {
            mutate_field(v, name, amount, ext, &mut rng);
        }
    }

    mutate_field(
        &mut params.psycho.dissonance_gravity,
        "dissonance_gravity",
        amount,
        ext,
        &mut rng,
    );
    params.macros.blend_clash = params.psycho.dissonance_gravity;
    params.macros.sub_lock = params.psycho.sub_clean_strength;
    mutate_field(
        &mut params.psycho.roughness_boost,
        "roughness_boost",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.psycho.missing_fundamental,
        "missing_fundamental",
        amount,
        ext,
        &mut rng,
    );

    if let Some(ch) = chimera {
        for field in [
            &mut ch.body_from_donor,
            &mut ch.drift_from_donor,
            &mut ch.transients_from_donor,
            &mut ch.dust_from_donor,
        ] {
            let delta = splitmix64_unit(&mut rng) * amount * 0.5;
            *field = reflect_into_range(*field + delta, 0.0, 1.0);
        }
    }
}

#[derive(Default)]
struct SculptOverrides {
    pitch_erb: Option<f64>,
    pitch_semitones: Option<f64>,
    dispersion: Option<f64>,
    time_stretch: Option<f64>,
    tone_tilt: Option<f64>,
    micro_drift: Option<f64>,
    punch: Option<f64>,
    tonal_mix: Option<f64>,
    dust_mix: Option<f64>,
    sub_clean_strength: Option<f64>,
    dissonance_gravity: Option<f64>,
    squeeze: Option<f64>,
    squeeze_ratio: Option<f64>,
    warmth: Option<f64>,
    asymmetry: Option<f64>,
    fracture: Option<f64>,
    duck: Option<f64>,
    duck_release_ms: Option<f64>,
    shimmer: Option<f64>,
    tonal_nl: Option<f64>,
    explicit_bypass_body_fx: bool,
    restore_body_fx_if_zero: bool,
    transient_nl: Option<f64>,
    explicit_bypass_hits_fx: bool,
    restore_hits_fx_if_zero: bool,
    preserve_transient_crest: Option<bool>,
    explicit_bypass_hits_squeeze: bool,
    dust_nl: Option<f64>,
    explicit_bypass_dust_fx: bool,
    restore_dust_fx_if_zero: bool,
    duck_dust: Option<f64>,
    body_squeeze: Option<f64>,
    hits_squeeze: Option<f64>,
    dust_squeeze: Option<f64>,
    body_warmth: Option<f64>,
    hits_warmth: Option<f64>,
    dust_warmth: Option<f64>,
    roughness: Option<f64>,
    sub_clean_cutoff: Option<f64>,
    sub_mono_fold: Option<bool>,
    missing_fund: Option<f64>,
    output_gain_db: Option<f64>,
    bypass_ceiling: Option<bool>,
    extreme: bool,
    used_flags: std::collections::HashMap<&'static str, String>,
}

impl SculptOverrides {
    fn try_parse_flag(
        &mut self,
        flag: &str,
        args: &[String],
        i: &mut usize,
        allow_drift_alias: bool,
    ) -> Result<bool, CliError> {
        match flag {
            "--pitch-erb" => {
                self.pitch_erb = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("pitch_shift_erb", flag.to_string());
            }
            "--pitch-semitones" => {
                self.pitch_semitones = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags
                    .insert("pitch_shift_semitones", flag.to_string());
            }
            "--dispersion" => {
                self.dispersion = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags
                    .insert("dispersion_stretch", flag.to_string());
            }
            "--time-stretch" => {
                self.time_stretch = Some(parse_positive_f64_arg(args, i, flag)?);
                self.used_flags.insert("time_stretch", flag.to_string());
            }
            "--tone-tilt" => {
                self.tone_tilt = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("tone_body_tilt", flag.to_string());
            }
            "--micro-drift" => {
                self.micro_drift = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags
                    .insert("micro_drift_scale", flag.to_string());
            }
            "--drift" if allow_drift_alias => {
                self.micro_drift = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags
                    .insert("micro_drift_scale", flag.to_string());
            }
            "--punch" => {
                self.punch = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("hit_punch", flag.to_string());
            }
            "--tonal-mix" => {
                self.tonal_mix = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("tonal_mix", flag.to_string());
            }
            "--dust-mix" => {
                self.dust_mix = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("dust_mix", flag.to_string());
            }
            "--sub-lock" | "--sub-clean" => {
                self.sub_clean_strength = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags
                    .insert("sub_clean_strength", flag.to_string());
            }
            "--blend-clash" | "--dissonance" => {
                self.dissonance_gravity = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags
                    .insert("dissonance_gravity", flag.to_string());
            }
            "--squeeze" => {
                self.squeeze = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("squeeze_amount", flag.to_string());
            }
            "--squeeze-ratio" => {
                self.squeeze_ratio = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("squeeze_ratio", flag.to_string());
            }
            "--warmth" => {
                self.warmth = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("warmth_drive", flag.to_string());
            }
            "--asymmetry" | "--warmth-bias" => {
                self.asymmetry = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("warmth_asymmetry", flag.to_string());
            }
            "--fracture" => {
                self.fracture = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("fracture_steps", flag.to_string());
            }
            "--duck" => {
                self.duck = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags
                    .insert("transient_duck_tonal", flag.to_string());
            }
            "--duck-release-ms" => {
                self.duck_release_ms = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("duck_release_ms", flag.to_string());
            }
            "--shimmer" => {
                self.shimmer = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags
                    .insert("tonal_excite_dust", flag.to_string());
            }
            "--tonal-nl" | "--body-fx" => {
                self.tonal_nl = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("tonal_nonlinear", flag.to_string());
                self.explicit_bypass_body_fx = false;
                self.restore_body_fx_if_zero = false;
            }
            "--bypass-body-fx" => {
                self.tonal_nl = Some(0.0);
                self.explicit_bypass_body_fx = true;
                self.restore_body_fx_if_zero = false;
            }
            "--no-bypass-body-fx" => {
                self.explicit_bypass_body_fx = false;
                self.restore_body_fx_if_zero = true;
                if self.tonal_nl == Some(0.0) {
                    self.tonal_nl = None;
                }
            }
            "--transient-nl" | "--hits-fx" => {
                self.transient_nl = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags
                    .insert("transient_nonlinear", flag.to_string());
                self.explicit_bypass_hits_fx = false;
                self.restore_hits_fx_if_zero = false;
            }
            "--preserve-transients" | "--bypass-hits-fx" => {
                self.transient_nl = Some(0.0);
                self.preserve_transient_crest = Some(true);
                self.explicit_bypass_hits_fx = true;
                self.restore_hits_fx_if_zero = false;
            }
            "--preserve-transient-crest" | "--bypass-hits-squeeze" => {
                self.preserve_transient_crest = Some(true);
                self.explicit_bypass_hits_squeeze = true;
            }
            "--no-preserve-transients" | "--no-bypass-hits-fx" => {
                self.preserve_transient_crest = Some(false);
                self.explicit_bypass_hits_squeeze = false;
                self.explicit_bypass_hits_fx = false;
                self.restore_hits_fx_if_zero = true;
                if self.transient_nl == Some(0.0) {
                    self.transient_nl = None;
                }
            }
            "--no-bypass-hits-squeeze" | "--no-preserve-transient-crest" => {
                self.preserve_transient_crest = Some(false);
                self.explicit_bypass_hits_squeeze = false;
            }
            "--dust-nl" | "--dust-fx" => {
                self.dust_nl = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("dust_nonlinear", flag.to_string());
                self.explicit_bypass_dust_fx = false;
                self.restore_dust_fx_if_zero = false;
            }
            "--bypass-dust-fx" => {
                self.dust_nl = Some(0.0);
                self.explicit_bypass_dust_fx = true;
                self.restore_dust_fx_if_zero = false;
            }
            "--no-bypass-dust-fx" => {
                self.explicit_bypass_dust_fx = false;
                self.restore_dust_fx_if_zero = true;
                if self.dust_nl == Some(0.0) {
                    self.dust_nl = None;
                }
            }
            "--duck-dust" => {
                self.duck_dust = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("duck_dust", flag.to_string());
            }
            "--body-squeeze" => {
                self.body_squeeze = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("body_squeeze", flag.to_string());
            }
            "--hits-squeeze" => {
                self.hits_squeeze = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("hits_squeeze", flag.to_string());
            }
            "--dust-squeeze" => {
                self.dust_squeeze = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("dust_squeeze", flag.to_string());
            }
            "--body-warmth" => {
                self.body_warmth = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("body_warmth", flag.to_string());
            }
            "--hits-warmth" => {
                self.hits_warmth = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("hits_warmth", flag.to_string());
            }
            "--dust-warmth" => {
                self.dust_warmth = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("dust_warmth", flag.to_string());
            }
            "--roughness" | "--grit" => {
                self.roughness = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("roughness_boost", flag.to_string());
            }
            "--sub-clean-cutoff" => {
                self.sub_clean_cutoff = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags
                    .insert("sub_clean_cutoff_hz", flag.to_string());
            }
            "--sub-mono" => self.sub_mono_fold = Some(true),
            "--missing-fund" => {
                self.missing_fund = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags
                    .insert("missing_fundamental", flag.to_string());
            }
            "--output-gain-db" => {
                self.output_gain_db = Some(parse_f64_arg(args, i, flag)?);
                self.used_flags.insert("output_gain_db", flag.to_string());
            }
            "--bypass-ceiling" => self.bypass_ceiling = Some(true),
            "--extreme" => self.extreme = true,
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn collect_range_warnings(&self, extreme: bool) -> Vec<String> {
        let mut warnings = Vec::new();
        let checks: [(&str, &str, Option<f64>); 33] = [
            ("--pitch-erb", "pitch_shift_erb", self.pitch_erb),
            (
                "--pitch-semitones",
                "pitch_shift_semitones",
                self.pitch_semitones,
            ),
            ("--dispersion", "dispersion_stretch", self.dispersion),
            ("--time-stretch", "time_stretch", self.time_stretch),
            ("--tone-tilt", "tone_body_tilt", self.tone_tilt),
            ("--micro-drift", "micro_drift_scale", self.micro_drift),
            ("--punch", "hit_punch", self.punch),
            ("--tonal-mix", "tonal_mix", self.tonal_mix),
            ("--dust-mix", "dust_mix", self.dust_mix),
            ("--sub-clean", "sub_clean_strength", self.sub_clean_strength),
            (
                "--dissonance",
                "dissonance_gravity",
                self.dissonance_gravity,
            ),
            ("--squeeze", "squeeze_amount", self.squeeze),
            ("--squeeze-ratio", "squeeze_ratio", self.squeeze_ratio),
            ("--warmth", "warmth_drive", self.warmth),
            ("--asymmetry", "warmth_asymmetry", self.asymmetry),
            ("--fracture", "fracture_steps", self.fracture),
            ("--duck", "transient_duck_tonal", self.duck),
            ("--duck-release-ms", "duck_release_ms", self.duck_release_ms),
            ("--shimmer", "tonal_excite_dust", self.shimmer),
            ("--tonal-nl", "tonal_nonlinear", self.tonal_nl),
            ("--transient-nl", "transient_nonlinear", self.transient_nl),
            ("--dust-nl", "dust_nonlinear", self.dust_nl),
            ("--duck-dust", "duck_dust", self.duck_dust),
            ("--body-squeeze", "body_squeeze", self.body_squeeze),
            ("--hits-squeeze", "hits_squeeze", self.hits_squeeze),
            ("--dust-squeeze", "dust_squeeze", self.dust_squeeze),
            ("--body-warmth", "body_warmth", self.body_warmth),
            ("--hits-warmth", "hits_warmth", self.hits_warmth),
            ("--dust-warmth", "dust_warmth", self.dust_warmth),
            ("--roughness", "roughness_boost", self.roughness),
            (
                "--sub-clean-cutoff",
                "sub_clean_cutoff_hz",
                self.sub_clean_cutoff,
            ),
            ("--missing-fund", "missing_fundamental", self.missing_fund),
            ("--output-gain-db", "output_gain_db", self.output_gain_db),
        ];

        for (default_flag, param_name, maybe_val) in checks {
            if let Some(val) = maybe_val {
                if let Some(r) = presets::find_param_range(param_name, extreme) {
                    if val < r.min || val > r.max {
                        let flag = self
                            .used_flags
                            .get(param_name)
                            .map(String::as_str)
                            .unwrap_or(default_flag);
                        let clamped = val.clamp(r.min, r.max);
                        let mode_hint = if extreme {
                            "extreme bounds"
                        } else if presets::find_param_range(param_name, true)
                            .is_some_and(|r_ext| r_ext.min == r.min && r_ext.max == r.max)
                        {
                            "fixed bounds"
                        } else {
                            "nominal bounds without --extreme"
                        };
                        warnings.push(format!(
                            "{flag} value {val} exceeds {mode_hint} [{} .. {}]; clamping to {clamped}",
                            r.min, r.max
                        ));
                    }
                }
            }
        }
        warnings
    }

    fn collect_bypass_conflict_warnings(&self) -> Vec<String> {
        let mut warnings = Vec::new();
        if self.explicit_bypass_body_fx {
            if self.body_warmth.is_some_and(|v| v > 0.0) {
                warnings.push(
                    "Body Warmth Override (--body-warmth) is bypassed because --bypass-body-fx was passed"
                        .to_string(),
                );
            }
            if self.body_squeeze.is_some_and(|v| v > 0.0) {
                warnings.push(
                    "Body Squeeze Override (--body-squeeze) is bypassed because --bypass-body-fx was passed"
                        .to_string(),
                );
            }
        }
        if self.explicit_bypass_hits_fx {
            if self.hits_warmth.is_some_and(|v| v > 0.0) {
                warnings.push(
                    "Hits Warmth Override (--hits-warmth) is bypassed because --bypass-hits-fx was passed"
                        .to_string(),
                );
            }
            if self.hits_squeeze.is_some_and(|v| v > 0.0) {
                warnings.push(
                    "Hits Squeeze Override (--hits-squeeze) is bypassed because --bypass-hits-fx was passed"
                        .to_string(),
                );
            }
        }
        if self.explicit_bypass_dust_fx {
            if self.dust_warmth.is_some_and(|v| v > 0.0) {
                warnings.push(
                    "Dust Warmth Override (--dust-warmth) is bypassed because --bypass-dust-fx was passed"
                        .to_string(),
                );
            }
            if self.dust_squeeze.is_some_and(|v| v > 0.0) {
                warnings.push(
                    "Dust Squeeze Override (--dust-squeeze) is bypassed because --bypass-dust-fx was passed"
                        .to_string(),
                );
            }
        }
        warnings
    }

    fn apply_to(&self, params: &mut SculptParams) {
        if let Some(v) = self.pitch_erb {
            params.macros.pitch_shift_erb = v;
        }
        if let Some(v) = self.pitch_semitones {
            params.macros.pitch_shift_semitones = v;
        }
        if let Some(v) = self.dispersion {
            params.macros.dispersion_stretch = v;
        }
        if let Some(v) = self.time_stretch {
            params.macros.time_stretch = v;
        }
        if let Some(v) = self.tone_tilt {
            params.macros.tone_body_tilt = v;
        }
        if let Some(v) = self.micro_drift {
            params.macros.micro_drift_scale = v;
        }
        if let Some(v) = self.punch {
            params.macros.hit_punch = v;
        }
        if let Some(v) = self.tonal_mix {
            params.macros.tonal_mix = v;
        }
        if let Some(v) = self.dust_mix {
            params.macros.dust_mix = v;
        }
        if let Some(v) = self.sub_clean_strength {
            params.macros.sub_lock = v;
            params.psycho.sub_clean_strength = v;
        }
        if let Some(v) = self.dissonance_gravity {
            params.psycho.dissonance_gravity = v;
            params.macros.blend_clash = v;
        }
        if let Some(v) = self.squeeze {
            params.nonlinear.squeeze_amount = v;
        }
        if let Some(v) = self.squeeze_ratio {
            params.nonlinear.squeeze_ratio = v;
        }
        if let Some(v) = self.warmth {
            params.nonlinear.warmth_drive = v;
        }
        if let Some(v) = self.asymmetry {
            params.nonlinear.warmth_asymmetry = v;
        }
        if let Some(v) = self.fracture {
            params.nonlinear.fracture_steps = v;
        }
        if let Some(v) = self.duck {
            params.nonlinear.transient_duck_tonal = v;
        }
        if let Some(v) = self.duck_release_ms {
            params.nonlinear.duck_release_ms = v;
        }
        if let Some(v) = self.shimmer {
            params.nonlinear.tonal_excite_dust = v;
        }
        if let Some(v) = self.tonal_nl {
            params.nonlinear.tonal_nonlinear = v;
        }
        if self.restore_body_fx_if_zero && params.nonlinear.tonal_nonlinear == 0.0 {
            params.nonlinear.tonal_nonlinear = 1.0;
        }
        if let Some(v) = self.transient_nl {
            params.nonlinear.transient_nonlinear = v;
        }
        if self.restore_hits_fx_if_zero && params.nonlinear.transient_nonlinear == 0.0 {
            params.nonlinear.transient_nonlinear = 1.0;
        }
        if let Some(v) = self.preserve_transient_crest {
            params.nonlinear.preserve_transient_crest = v;
        }
        if self.hits_squeeze.is_some_and(|v| v > 0.0)
            && !self.explicit_bypass_hits_squeeze
            && self.preserve_transient_crest.is_none()
        {
            params.nonlinear.preserve_transient_crest = false;
        }
        if let Some(v) = self.dust_nl {
            params.nonlinear.dust_nonlinear = v;
        }
        if self.restore_dust_fx_if_zero && params.nonlinear.dust_nonlinear == 0.0 {
            params.nonlinear.dust_nonlinear = 1.0;
        }
        if let Some(v) = self.duck_dust {
            params.nonlinear.duck_dust = v;
        }
        if let Some(v) = self.body_squeeze {
            params.nonlinear.body_squeeze = Some(v);
        }
        if let Some(v) = self.hits_squeeze {
            params.nonlinear.hits_squeeze = Some(v);
        }
        if let Some(v) = self.dust_squeeze {
            params.nonlinear.dust_squeeze = Some(v);
        }
        if let Some(v) = self.body_warmth {
            params.nonlinear.body_warmth = Some(v);
        }
        if let Some(v) = self.hits_warmth {
            params.nonlinear.hits_warmth = Some(v);
        }
        if let Some(v) = self.dust_warmth {
            params.nonlinear.dust_warmth = Some(v);
        }
        if self.explicit_bypass_body_fx {
            params.nonlinear.body_warmth = None;
            params.nonlinear.body_squeeze = None;
        }
        if self.explicit_bypass_hits_fx {
            params.nonlinear.hits_warmth = None;
            params.nonlinear.hits_squeeze = None;
        }
        if self.explicit_bypass_dust_fx {
            params.nonlinear.dust_warmth = None;
            params.nonlinear.dust_squeeze = None;
        }
        if let Some(v) = self.roughness {
            params.psycho.roughness_boost = v;
        }
        if let Some(v) = self.sub_clean_cutoff {
            params.psycho.sub_clean_cutoff_hz = v;
        }
        if let Some(v) = self.sub_mono_fold {
            params.psycho.sub_mono_fold = v;
        }
        if let Some(v) = self.missing_fund {
            params.psycho.missing_fundamental = v;
        }
        if let Some(v) = self.output_gain_db {
            params.output_gain_db = v;
        }
        if let Some(v) = self.bypass_ceiling {
            params.bypass_ceiling = v;
        }
        if self.extreme {
            params.extreme_physics = true;
        }
    }
}

fn export_selected_stems(
    synthesizer: &PhaseCoherentSynthesizer,
    anatomy: &SoundAnatomy,
    params: &SculptParams,
    out_dir: &Path,
    stem_base: &str,
    bit_depth: ExportBitDepth,
    selection: LayerMask,
) -> Result<Vec<StemRenderInfo>, CliError> {
    fs::create_dir_all(out_dir).map_err(|e| {
        CliError::runtime(
            format!("failed to create stems dir '{}': {e}", out_dir.display()),
            None,
        )
    })?;

    let specs: [(&str, bool, LayerMask); 3] = [
        (
            "body",
            selection.tonal,
            LayerMask {
                tonal: true,
                transients: false,
                dust: false,
            },
        ),
        (
            "hits",
            selection.transients,
            LayerMask {
                tonal: false,
                transients: true,
                dust: false,
            },
        ),
        (
            "dust",
            selection.dust,
            LayerMask {
                tonal: false,
                transients: false,
                dust: true,
            },
        ),
    ];

    let mut infos = Vec::with_capacity(3);
    for (layer, enabled, mask) in specs {
        if !enabled {
            continue;
        }
        let res = synthesizer
            .synthesize_with_stats_with_options(
                anatomy,
                params.macros.time_stretch,
                SynthesisOptions {
                    output_gain_db: params.output_gain_db,
                    bypass_ceiling: params.bypass_ceiling,
                    mask,
                    sub_clean: SubCleanLock {
                        cutoff_hz: params.psycho.sub_clean_cutoff_hz,
                        strength: params.effective_sub_lock(),
                    },
                },
                None,
            )
            .ok_or_else(|| CliError::runtime("stem synthesis cancelled unexpectedly", None))?;
        let out_wav = out_dir.join(format!("{stem_base}_{layer}.wav"));
        audio_io::save_wav(&out_wav, &res.audio, bit_depth).map_err(|e| {
            CliError::runtime(
                format!("failed to write stem '{}': {e}", out_wav.display()),
                None,
            )
        })?;
        let metrics = compute_audio_metrics_with_quantized(&res.audio, Some(bit_depth));
        infos.push(StemRenderInfo {
            layer,
            output_path: out_wav.to_string_lossy().to_string(),
            metrics,
            ceiling_samples: res.ceiling_samples,
            limited_samples: res.limited_samples,
            over_0dbfs_samples: res.over_0dbfs_samples,
            pre_ceiling_peak_dbfs: amp_to_dbfs(res.pre_ceiling_peak),
        });
    }
    Ok(infos)
}

fn format_ir_summary_json(anatomy: &SoundAnatomy, indent: &str) -> String {
    let mut ranked_tracks: Vec<(f64, &PartialTrack)> = anatomy
        .tonal
        .tracks
        .iter()
        .map(|tr| {
            let energy: f64 = tr
                .points
                .iter()
                .map(|p| {
                    let a = p.amp_smooth + p.amp_drift;
                    a * a
                })
                .sum();
            (energy, tr)
        })
        .collect();
    ranked_tracks.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));

    let mut tracks_arr = String::from("[");
    for (idx, (_, tr)) in ranked_tracks.into_iter().take(64).enumerate() {
        if idx > 0 {
            tracks_arr.push_str(", ");
        }
        let peak_amp = tr
            .points
            .iter()
            .map(|p| (p.amp_smooth + p.amp_drift).abs())
            .fold(0.0_f64, f64::max);
        let mean_erb = if tr.points.is_empty() {
            0.0
        } else {
            tr.points.iter().map(|p| p.erb_smooth).sum::<f64>() / tr.points.len() as f64
        };
        tracks_arr.push_str(&format!(
            "{{\"id\": {}, \"channel\": {}, \"onset_frame\": {}, \"points\": {}, \"mean_erb\": {}, \"peak_amp\": {}}}",
            tr.id,
            tr.channel,
            tr.onset_frame,
            tr.points.len(),
            fmt_json_f64(mean_erb),
            fmt_json_f64(peak_amp),
        ));
    }
    tracks_arr.push(']');

    let mut events_arr = String::from("[");
    for (idx, ev) in anatomy.transients.events.iter().take(64).enumerate() {
        if idx > 0 {
            events_arr.push_str(", ");
        }
        let peak = ev
            .local_waveform
            .iter()
            .map(|s| s.abs())
            .fold(0.0_f64, f64::max);
        events_arr.push_str(&format!(
            "{{\"id\": {}, \"channel\": {}, \"peak_sample\": {}, \"frame_index\": {}, \"duration_samples\": {}, \"peak_amp\": {}}}",
            ev.id,
            ev.channel,
            ev.peak_sample,
            ev.frame_index,
            ev.duration_samples,
            fmt_json_f64(peak),
        ));
    }
    events_arr.push(']');

    format!(
        "{{\n\
{indent}  \"format\": \"SWIR0001\",\n\
{indent}  \"tonal_track_count\": {},\n\
{indent}  \"tonal_tracks_sample_order\": \"descending_energy\",\n\
{indent}  \"tonal_tracks_sample\": {},\n\
{indent}  \"transient_event_count\": {},\n\
{indent}  \"transient_events_sample\": {},\n\
{indent}  \"dust\": {{\"num_frames\": {}, \"num_bands\": {}, \"residual_samples\": {}}}\n\
{indent}}}",
        anatomy.tonal.tracks.len(),
        tracks_arr,
        anatomy.transients.events.len(),
        events_arr,
        anatomy.dust.num_frames,
        anatomy.grid.num_bands,
        anatomy
            .dust
            .raw_residual
            .first()
            .map(|c| c.len())
            .unwrap_or(0)
    )
}

fn spread_label_for_erb(spread_erb: f64) -> &'static str {
    if spread_erb < 2.5 {
        "Focused"
    } else if spread_erb < 6.0 {
        "Balanced"
    } else {
        "Wide"
    }
}

fn approx_octaves_spread(centroid_erb: f64, spread_erb: f64) -> f64 {
    if !centroid_erb.is_finite() || !spread_erb.is_finite() || spread_erb <= 0.0 {
        return 0.0;
    }
    if centroid_erb > 0.5 {
        let lo =
            sacredwaves_core::ear_space::hz_from_erb((centroid_erb - 0.5 * spread_erb).max(0.0))
                .max(20.0);
        let hi = sacredwaves_core::ear_space::hz_from_erb(centroid_erb + 0.5 * spread_erb);
        if hi.is_finite() && lo.is_finite() && hi > lo {
            (hi / lo).log2().max(0.0)
        } else {
            0.0
        }
    } else {
        (spread_erb / 3.5).max(0.0)
    }
}

fn roughness_label_for_index(roughness_index: f64) -> &'static str {
    if roughness_index < 0.05 {
        "Smooth"
    } else if roughness_index < 0.15 {
        "Mild"
    } else if roughness_index < 0.30 {
        "Gritty"
    } else {
        "Harsh"
    }
}

fn drift_cents_at_centroid(centroid_erb: f64, drift_erb: f64) -> i64 {
    let base_hz = sacredwaves_core::ear_space::hz_from_erb(centroid_erb);
    let shifted_hz = sacredwaves_core::ear_space::hz_from_erb(centroid_erb + drift_erb);
    if base_hz > 1e-6 && shifted_hz > 1e-6 {
        (1200.0 * (shifted_hz / base_hz).log2()).round() as i64
    } else {
        0
    }
}

#[cfg(test)]
fn check_squeeze_ratio_warning(params: &SculptParams) -> Option<String> {
    let n = &params.nonlinear;
    let any_squeeze = n.squeeze_amount > 0.0
        || n.body_squeeze.is_some_and(|v| v > 0.0)
        || n.hits_squeeze.is_some_and(|v| v > 0.0)
        || n.dust_squeeze.is_some_and(|v| v > 0.0);
    if any_squeeze && n.squeeze_ratio <= 1.0 {
        Some(
            "warning: Per-Band Squeeze > 0 has no effect when Squeeze Ratio is 1.0:1 (pass --squeeze-ratio > 1.0, default 2.5)"
                .to_string(),
        )
    } else {
        None
    }
}

fn format_macro_profile_json(p: &ExtractedMacroProfile, indent: &str) -> String {
    format!(
        "{{\n{indent}  \"tonal_energy_ratio\": {},\n{indent}  \"transient_density_hz\": {},\n{indent}  \"transient_energy_ratio\": {},\n{indent}  \"dust_energy_ratio\": {},\n{indent}  \"mean_erb_centroid\": {},\n{indent}  \"mean_centroid_hz\": {},\n{indent}  \"drift_volatility\": {},\n{indent}  \"roughness_index\": {},\n{indent}  \"sub_bass_ratio\": {},\n{indent}  \"sub_cutoff_hz\": 100.0,\n{indent}  \"spectral_spread_erb\": {},\n{indent}  \"significant_partial_count\": {},\n{indent}  \"sub_lr_correlation\": {},\n{indent}  \"band_energy_histogram\": [{}],\n{indent}  \"band_loudness_histogram\": [{}]\n{indent}}}",
        fmt_json_f64(p.tonal_energy_ratio),
        fmt_json_f64(p.transient_density_hz),
        fmt_json_f64(p.transient_energy_ratio),
        fmt_json_f64(p.dust_energy_ratio),
        fmt_json_f64(p.mean_erb_centroid),
        fmt_json_f64(p.mean_centroid_hz),
        fmt_json_f64(p.drift_volatility),
        fmt_json_f64(p.roughness_index),
        fmt_json_f64(p.sub_bass_ratio),
        fmt_json_f64(p.spectral_spread_erb),
        p.significant_partial_count,
        fmt_json_f64(p.sub_lr_correlation),
        format_json_f64_array(&p.band_energy_histogram),
        format_json_f64_array(&p.band_loudness_histogram),
    )
}

fn cmd_inspect_ir(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &["-h", "--help", "--json", "-q", "--quiet"];
    let mut ir_path: Option<String> = None;
    let mut json_output = false;
    let mut quiet = false;
    let mut end_of_options = false;

    for arg in args {
        if !end_of_options && arg == "--" {
            end_of_options = true;
            continue;
        }
        if !end_of_options && arg.starts_with('-') && arg != "-" {
            match arg.as_str() {
                "-h" | "--help" => return print_subcommand_help("inspect-ir"),
                "--json" => json_output = true,
                "-q" | "--quiet" => quiet = true,
                flag => return Err(unknown_flag_error(flag, "inspect-ir", VALID_FLAGS)),
            }
        } else {
            if ir_path.is_some() {
                return Err(CliError::usage(
                    format!("unexpected extra positional argument '{arg}'"),
                    Some("usage: sacredwaves inspect-ir <file.swir> [--json]".to_string()),
                ));
            }
            ir_path = Some(arg.clone());
        }
    }

    let raw_ir = ir_path.ok_or_else(|| {
        CliError::usage(
            "inspect-ir requires <file.swir>",
            Some("run 'sacredwaves inspect-ir --help' for usage".to_string()),
        )
    })?;
    let path = expand_tilde(&raw_ir);
    let anatomy = load_anatomy_ir(&path)?;
    let duration_sec = if anatomy.sample_rate > 0 {
        anatomy.total_samples as f64 / anatomy.sample_rate as f64
    } else {
        0.0
    };
    let profile = DefaultMacroExtractor::new().extract_summary(&anatomy);
    let ir_layer_histograms =
        sacredwaves_core::macro_lenses::compute_ir_layer_histograms(&anatomy, LayerMask::default());
    let layer_energies = compute_anatomy_layer_energies(&anatomy);
    let layer_percentages = compute_layer_percentages(layer_energies);
    let partial_count = anatomy.tonal.tracks.len();
    let partial_point_count: usize = anatomy.tonal.tracks.iter().map(|t| t.points.len()).sum();
    let transient_count = anatomy.transients.events.len();
    let dust_rms = compute_dust_rms(&anatomy);

    if json_output {
        out_println!(
            "{{\n  \"schema_version\": 1,\n  \"tool_version\": {},\n  \"ir_path\": {},\n  \"sample_rate\": {},\n  \"channels\": {},\n  \"total_samples\": {},\n  \"duration_sec\": {},\n  \"energy_estimator\": \"parseval_ir_fast\",\n  \"significant_partial_count\": {},\n  \"layer_energies\": [{}],\n  \"layer_percentages\": [{}],\n  \"anatomy\": {{\n    \"fft_size\": {},\n    \"hop_size\": {},\n    \"num_bands\": {},\n    \"num_frames\": {},\n    \"partial_count\": {},\n    \"tonal_track_count\": {},\n    \"partial_point_count\": {},\n    \"significant_partial_count\": {},\n    \"transient_count\": {},\n    \"transient_event_count\": {},\n    \"dust_rms\": {},\n    \"band_center_hz\": [{}],\n    \"band_center_erb\": [{}],\n    \"band_bandwidth_hz\": [{}]\n  }},\n  \"layer_histograms\": {{\n    \"tonal\": [{}],\n    \"transients\": [{}],\n    \"dust\": [{}]\n  }},\n  \"profile\": {},\n  \"ir\": {}\n}}",
            json_str(TOOL_VERSION),
            json_str(&path.to_string_lossy()),
            anatomy.sample_rate,
            anatomy.num_channels,
            anatomy.total_samples,
            fmt_json_f64(duration_sec),
            profile.significant_partial_count,
            format_json_f64_array(&layer_energies),
            format_json_f64_array(&layer_percentages),
            anatomy.grid.fft_size,
            anatomy.grid.hop_size,
            anatomy.grid.num_bands,
            anatomy.dust.num_frames,
            partial_count,
            partial_count,
            partial_point_count,
            profile.significant_partial_count,
            transient_count,
            transient_count,
            fmt_json_f64(dust_rms),
            format_json_f64_array(&anatomy.grid.band_center_hz),
            format_json_f64_array(&anatomy.grid.band_center_erb),
            format_json_f64_array(&anatomy.grid.band_bandwidth_hz),
            format_json_f64_array(&ir_layer_histograms[0]),
            format_json_f64_array(&ir_layer_histograms[1]),
            format_json_f64_array(&ir_layer_histograms[2]),
            format_macro_profile_json(&profile, "  "),
            format_ir_summary_json(&anatomy, "  "),
        );
    } else {
        let spread_label = spread_label_for_erb(profile.spectral_spread_erb);
        let spread_oct =
            approx_octaves_spread(profile.mean_erb_centroid, profile.spectral_spread_erb);
        let drift_cents =
            drift_cents_at_centroid(profile.mean_erb_centroid, profile.drift_volatility);
        let roughness_label = roughness_label_for_index(profile.roughness_index);
        out_println!("IR Cache:             {}", path.display());
        out_println!(
            "Audio Format:         {} Hz, {} ch, {} samples ({:.3} s) [FFT {}, hop {}]",
            anatomy.sample_rate,
            anatomy.num_channels,
            anatomy.total_samples,
            duration_sec,
            anatomy.grid.fft_size,
            anatomy.grid.hop_size
        );
        out_println!(
            "Body / Hits / Dust:   {:.1}% / {:.1}% / {:.1}%",
            profile.tonal_energy_ratio * 100.0,
            profile.transient_energy_ratio * 100.0,
            profile.dust_energy_ratio * 100.0
        );
        out_println!(
            "Brightness Center:    ~{:.0} Hz ({:.2} ERB [inner-ear critical band], ~{:.1} oct · {} ({:.2} ERB))",
            profile.mean_centroid_hz,
            profile.mean_erb_centroid,
            spread_oct,
            spread_label,
            profile.spectral_spread_erb
        );
        out_println!(
            "Hits Rate:            {:.2} hits/s ({} hits)",
            profile.transient_density_hz,
            transient_count
        );
        out_println!(
            "Pitch Drift:          {:.4} ERB (~{}¢ wobble at Brightness Center)",
            profile.drift_volatility,
            drift_cents
        );
        if !quiet {
            out_println!(
                "Tone, Grit & Texture: {} main harmonic tones ({} total short segments, {} pts), Dust Level {:.2} dBFS (RMS {:.4}), Grit / Beating (Roughness): {:.4} ({}), Sub L/R corr {:.3} (L/R stereo match: +1 mono .. 0 wide)",
                profile.significant_partial_count,
                partial_count,
                partial_point_count,
                amp_to_dbfs(dust_rms),
                dust_rms,
                profile.roughness_index,
                roughness_label,
                profile.sub_lr_correlation
            );
        }
    }
    Ok(())
}

fn cmd_analyze(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &[
        "-h",
        "--help",
        "--fft-size",
        "--max-seconds",
        "--fast",
        "--export-ir",
        "--include-ir",
        "--json",
        "-q",
        "--quiet",
    ];
    let mut input_path: Option<String> = None;
    let mut fft_size: usize = 2048;
    let mut max_seconds: Option<f64> = None;
    let mut fast = false;
    let mut export_ir_path: Option<PathBuf> = None;
    let mut include_ir = false;
    let mut json_output = false;
    let mut quiet = false;
    let mut end_of_options = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if !end_of_options && arg == "--" {
            end_of_options = true;
            i += 1;
            continue;
        }
        if !end_of_options && arg.starts_with('-') && arg != "-" {
            match arg {
                "-h" | "--help" => return print_subcommand_help("analyze"),
                "--fft-size" => fft_size = parse_fft_size_arg(args, &mut i, arg)?,
                "--max-seconds" => {
                    max_seconds = Some(parse_nonnegative_f64_arg(args, &mut i, arg)?);
                }
                "--fast" => fast = true,
                "--export-ir" => {
                    let raw = next_value(args, &mut i, arg)?;
                    export_ir_path = Some(validate_output_path(&raw, arg)?);
                }
                "--include-ir" => include_ir = true,
                "--json" => json_output = true,
                "-q" | "--quiet" => quiet = true,
                flag => {
                    return Err(unknown_flag_error(flag, "analyze", VALID_FLAGS));
                }
            }
        } else {
            if input_path.is_some() {
                return Err(CliError::usage(
                    format!("unexpected extra positional argument '{arg}'"),
                    Some(
                        "usage: sacredwaves analyze <input_path|demo:corner*|-> [OPTIONS]"
                            .to_string(),
                    ),
                ));
            }
            input_path = Some(arg.to_string());
        }
        i += 1;
    }

    let raw_input = input_path.ok_or_else(|| {
        CliError::usage(
            "analyze requires <input_path>",
            Some("run 'sacredwaves analyze --help' for usage".to_string()),
        )
    })?;
    let input_label = display_input_label(&raw_input);

    let t_analyze_start = Instant::now();
    let raw_audio = load_audio_input(&raw_input)?;
    let original_samples = raw_audio.num_frames();
    let original_duration_sec = raw_audio.duration_sec();
    let audio = trim_audio(raw_audio, max_seconds)?;
    let was_trimmed = audio.num_frames() < original_samples;
    let metrics = compute_audio_metrics(&audio);

    let t_dec = Instant::now();
    let decomposer = DefaultMorphologyDecomposer::with_fft_size(fft_size);
    let anatomy = decomposer.decompose(&audio).map_err(|e| {
        CliError::runtime(
            format!("decomposition failed for '{input_label}': {e}"),
            None,
        )
    })?;
    let decompose_ms = t_dec.elapsed().as_millis();

    if let Some(ref ir_path) = export_ir_path {
        save_anatomy_ir(ir_path, &anatomy)?;
    }

    let extractor = DefaultMacroExtractor::new();
    let ir_profile = extractor.extract_summary(&anatomy);
    let ir_layer_histograms =
        sacredwaves_core::macro_lenses::compute_ir_layer_histograms(&anatomy, LayerMask::default());
    let (band_lr_correlation, band_lr_energy_weights) =
        sacredwaves_core::macro_lenses::compute_band_lr_correlation_and_weights(
            &anatomy,
            &ir_profile.band_energy_histogram,
        );

    let parseval_layer_energies = compute_anatomy_layer_energies(&anatomy);
    let parseval_layer_percentages = compute_layer_percentages(parseval_layer_energies);
    let (
        ceiling_samples,
        identity_null_db,
        tonal_plus_transient_capture_db,
        layer_energies,
        energy_estimator,
        layer_histograms,
        profile,
    ) = if fast {
        (
            0,
            None,
            None,
            parseval_layer_energies,
            "parseval_ir_fast",
            ir_layer_histograms.clone(),
            ir_profile.clone(),
        )
    } else {
        let synthesizer = PhaseCoherentSynthesizer::new();
        let rebuild: SynthesizeResult = synthesizer
            .synthesize_with_stats(&anatomy, 1.0, 0.0, true, LayerMask::default(), None)
            .ok_or_else(|| CliError::runtime("identity synthesis failed unexpectedly", None))?;
        let id_null = compute_identity_null_db(&audio, &rebuild.audio);

        let capture_res: SynthesizeResult = synthesizer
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
            .ok_or_else(|| {
                CliError::runtime("tonal+transient synthesis failed unexpectedly", None)
            })?;
        let capture_db = compute_identity_null_db(&audio, &capture_res.audio);
        let recon_limited;
        let tel_recon = if rebuild.pre_ceiling_peak <= 0.9999 {
            &rebuild
        } else {
            recon_limited = synthesizer
                .synthesize_with_stats(&anatomy, 1.0, 0.0, false, LayerMask::default(), None)
                .ok_or_else(|| {
                    CliError::runtime("limited identity synthesis failed unexpectedly", None)
                })?;
            &recon_limited
        };
        let telemetry = sacredwaves_core::macro_lenses::compute_pcm_macro_telemetry(
            &audio,
            &tel_recon.audio,
            &anatomy,
            &SculptParams::default(),
            LayerMask::default(),
            &tel_recon.layer_energies,
        );
        (
            rebuild.ceiling_samples,
            Some(id_null),
            Some(capture_db),
            tel_recon.layer_energies,
            "time_domain_pcm",
            telemetry.layer_histograms,
            telemetry.profile,
        )
    };
    let layer_percentages = compute_layer_percentages(layer_energies);
    let analyze_ms = t_analyze_start.elapsed().as_millis();

    let partial_count = anatomy.tonal.tracks.len();
    let partial_point_count: usize = anatomy.tonal.tracks.iter().map(|t| t.points.len()).sum();
    let transient_count = anatomy.transients.events.len();
    let dust_rms = compute_dust_rms(&anatomy);

    if json_output {
        let ir_json = export_ir_path
            .as_ref()
            .map(|p| json_str(&p.to_string_lossy()))
            .unwrap_or_else(|| "null".to_string());
        let id_null_json = identity_null_db
            .map(fmt_json_f64)
            .unwrap_or_else(|| "null".to_string());
        let capture_json = tonal_plus_transient_capture_db
            .map(fmt_json_f64)
            .unwrap_or_else(|| "null".to_string());
        let include_ir_json = if include_ir {
            format!(",\n  \"ir\": {}", format_ir_summary_json(&anatomy, "  "))
        } else {
            String::new()
        };
        out_println!(
            "{{\n  \"schema_version\": 1,\n  \"tool_version\": {},\n  \"input_path\": {},\n  \"export_ir\": {},\n  \"sample_rate\": {},\n  \"channels\": {},\n  \"total_samples\": {},\n  \"duration_sec\": {},\n  \"was_trimmed\": {},\n  \"original_duration_sec\": {},\n  \"decompose_ms\": {},\n  \"analyze_ms\": {},\n  \"rms\": {},\n  \"peak\": {},\n  \"rms_dbfs\": {},\n  \"peak_dbfs\": {},\n  \"crest_factor_db\": {},\n  \"ceiling_samples\": {},\n  \"identity_null_db\": {},\n  \"tonal_plus_transient_capture_db\": {},\n  \"energy_estimator\": {},\n  \"significant_partial_count\": {},\n  \"layer_energies\": [{}],\n  \"layer_percentages\": [{}],\n  \"parseval_layer_energies\": [{}],\n  \"parseval_layer_percentages\": [{}],\n  \"per_channel\": {},\n  \"anatomy\": {{\n    \"fft_size\": {},\n    \"hop_size\": {},\n    \"num_bands\": {},\n    \"num_frames\": {},\n    \"partial_count\": {},\n    \"tonal_track_count\": {},\n    \"partial_point_count\": {},\n    \"significant_partial_count\": {},\n    \"transient_count\": {},\n    \"transient_event_count\": {},\n    \"dust_rms\": {},\n    \"band_center_hz\": [{}],\n    \"band_center_erb\": [{}],\n    \"band_bandwidth_hz\": [{}]\n  }},\n  \"band_lr_correlation\": [{}],\n  \"band_lr_energy_weights\": [{}],\n  \"layer_histograms\": {{\n    \"tonal\": [{}],\n    \"transients\": [{}],\n    \"dust\": [{}]\n  }},\n  \"ir_band_energy_histogram\": [{}],\n  \"ir_layer_histograms\": {{\n    \"tonal\": [{}],\n    \"transients\": [{}],\n    \"dust\": [{}]\n  }},\n  \"ir_profile\": {},\n  \"profile\": {}{}\n}}",
            json_str(TOOL_VERSION),
            json_str(&input_label),
            ir_json,
            anatomy.sample_rate,
            anatomy.num_channels,
            anatomy.total_samples,
            fmt_json_f64(metrics.duration_sec),
            was_trimmed,
            fmt_json_f64(original_duration_sec),
            decompose_ms,
            analyze_ms,
            fmt_json_f64(metrics.rms),
            fmt_json_f64(metrics.peak),
            fmt_json_f64(metrics.rms_dbfs),
            fmt_json_f64(metrics.peak_dbfs),
            fmt_json_f64(metrics.crest_factor_db),
            ceiling_samples,
            id_null_json,
            capture_json,
            json_str(energy_estimator),
            profile.significant_partial_count,
            format_json_f64_array(&layer_energies),
            format_json_f64_array(&layer_percentages),
            format_json_f64_array(&parseval_layer_energies),
            format_json_f64_array(&parseval_layer_percentages),
            format_per_channel_json(&metrics.per_channel, "  "),
            anatomy.grid.fft_size,
            anatomy.grid.hop_size,
            anatomy.grid.num_bands,
            anatomy.dust.num_frames,
            partial_count,
            partial_count,
            partial_point_count,
            profile.significant_partial_count,
            transient_count,
            transient_count,
            fmt_json_f64(dust_rms),
            format_json_f64_array(&anatomy.grid.band_center_hz),
            format_json_f64_array(&anatomy.grid.band_center_erb),
            format_json_f64_array(&anatomy.grid.band_bandwidth_hz),
            format_json_f64_array(&band_lr_correlation),
            format_json_f64_array(&band_lr_energy_weights),
            format_json_f64_array(&layer_histograms[0]),
            format_json_f64_array(&layer_histograms[1]),
            format_json_f64_array(&layer_histograms[2]),
            format_json_f64_array(&ir_profile.band_energy_histogram),
            format_json_f64_array(&ir_layer_histograms[0]),
            format_json_f64_array(&ir_layer_histograms[1]),
            format_json_f64_array(&ir_layer_histograms[2]),
            format_macro_profile_json(&ir_profile, "  "),
            format_macro_profile_json(&profile, "  "),
            include_ir_json
        );
    } else {
        let spread_label = spread_label_for_erb(profile.spectral_spread_erb);
        let spread_oct =
            approx_octaves_spread(profile.mean_erb_centroid, profile.spectral_spread_erb);
        let drift_cents =
            drift_cents_at_centroid(profile.mean_erb_centroid, profile.drift_volatility);
        let roughness_label = roughness_label_for_index(profile.roughness_index);
        out_println!("Input:                {input_label}");
        out_println!(
            "Audio:                {} Hz, {} ch, {} samples ({:.3} s{}) [FFT {}, hop {}]",
            anatomy.sample_rate,
            anatomy.num_channels,
            anatomy.total_samples,
            metrics.duration_sec,
            if was_trimmed {
                format!(", trimmed from {:.3} s", original_duration_sec)
            } else {
                String::new()
            },
            anatomy.grid.fft_size,
            anatomy.grid.hop_size
        );
        out_println!(
            "Levels:               RMS {:.2} dBFS, Peak {:.2} dBFS, Punch (Crest): {:.2} dB (peak-to-average snap)",
            metrics.rms_dbfs,
            metrics.peak_dbfs,
            metrics.crest_factor_db
        );
        out_println!(
            "Body / Hits / Dust:   {:.1}% / {:.1}% / {:.1}%",
            profile.tonal_energy_ratio * 100.0,
            profile.transient_energy_ratio * 100.0,
            profile.dust_energy_ratio * 100.0
        );
        out_println!(
            "Brightness Center:    ~{:.0} Hz ({:.2} ERB [inner-ear critical band], ~{:.1} oct · {} ({:.2} ERB))",
            profile.mean_centroid_hz,
            profile.mean_erb_centroid,
            spread_oct,
            spread_label,
            profile.spectral_spread_erb
        );
        out_println!(
            "Hits Rate:            {:.2} hits/s ({} hits)",
            profile.transient_density_hz,
            transient_count
        );
        out_println!(
            "Pitch Drift:          {:.4} ERB (~{}¢ wobble at Brightness Center)",
            profile.drift_volatility,
            drift_cents
        );
        out_println!(
            "Sub-Bass (<100 Hz):   {:.1}% (L/R corr {:.3}; L/R stereo match: +1 mono .. 0 wide)",
            profile.sub_bass_ratio * 100.0,
            profile.sub_lr_correlation
        );
        if !quiet {
            out_println!(
                "Tone, Grit & Texture: {} main harmonic tones ({} total short segments, {} pts), Dust Level {:.2} dBFS (RMS {:.4}), Grit / Beating (Roughness): {:.4} ({})",
                profile.significant_partial_count,
                partial_count,
                partial_point_count,
                amp_to_dbfs(dust_rms),
                dust_rms,
                profile.roughness_index,
                roughness_label
            );
            if let (Some(id_null), Some(capture_db)) =
                (identity_null_db, tonal_plus_transient_capture_db)
            {
                let hold_pct = 100.0 * (1.0 - 10_f64.powf(capture_db / 10.0)).clamp(0.0, 100.0);
                out_println!(
                    "3-Layer Split Accuracy: {:.2} dB difference (bit-accurate lossless rebuild; Body+Hits hold {:.1}% ({:.2} dB leftover Dust; more negative dB = cleaner tonal/hit capture))",
                    id_null,
                    hold_pct,
                    capture_db
                );
            } else {
                out_println!("3-Layer Split Accuracy: skipped (--fast)");
            }
            out_println!(
                "Timing:               decompose {} ms, total {} ms",
                decompose_ms,
                analyze_ms
            );
            if let Some(ref ir_path) = export_ir_path {
                out_println!("Saved IR cache:       {}", ir_path.display());
            }
        }
    }

    Ok(())
}

fn stem_prefix_from_output(
    stem_prefix_opt: Option<&str>,
    out_target: Option<&OutputTarget>,
    fallback_stem: &str,
) -> String {
    if let Some(p) = stem_prefix_opt {
        let clean = sanitize_filename_stem(p);
        if !clean.is_empty() {
            return clean;
        }
    }
    if let Some(OutputTarget::File(path)) = out_target {
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            let clean = sanitize_filename_stem(stem);
            if !clean.is_empty() {
                return clean;
            }
        }
    }
    fallback_stem.to_string()
}

fn format_stems_json_field(stems_info: &[StemRenderInfo]) -> String {
    let mut s = String::from(",\n  \"stems\": [\n");
    for (idx, st) in stems_info.iter().enumerate() {
        let comma = if idx + 1 < stems_info.len() { "," } else { "" };
        s.push_str(&format!(
            "    {{\n      \"layer\": {},\n      \"output_path\": {},\n      \"duration_sec\": {},\n      \"rms\": {},\n      \"peak\": {},\n      \"rms_dbfs\": {},\n      \"peak_dbfs\": {},\n      \"pre_ceiling_peak_dbfs\": {},\n      \"crest_factor_db\": {},\n      \"clipped_samples\": {},\n      \"ceiling_samples\": {},\n      \"limited_samples\": {},\n      \"over_0dbfs_samples\": {}\n    }}{}\n",
            json_str(st.layer),
            json_str(&st.output_path),
            fmt_json_f64(st.metrics.duration_sec),
            fmt_json_f64(st.metrics.rms),
            fmt_json_f64(st.metrics.peak),
            fmt_json_f64(st.metrics.rms_dbfs),
            fmt_json_f64(st.metrics.peak_dbfs),
            fmt_json_f64(st.pre_ceiling_peak_dbfs),
            fmt_json_f64(st.metrics.crest_factor_db),
            st.metrics.clipped_samples,
            st.ceiling_samples,
            st.limited_samples,
            st.over_0dbfs_samples,
            comma
        ));
    }
    s.push_str("  ]");
    s
}

fn check_clipping_warning(
    bit_depth: ExportBitDepth,
    bit_depth_explicit: bool,
    clipped_samples: usize,
) -> Option<String> {
    if bit_depth_explicit && clipped_samples > 0 {
        let bits = match bit_depth {
            ExportBitDepth::Pcm16 => 16,
            ExportBitDepth::Pcm24 => 24,
            ExportBitDepth::Float32 => return None,
        };
        Some(format!(
            "{clipped_samples} samples clipped at 0 dBFS in {bits}-bit PCM; pass --bit-depth 32f to preserve >0 dBFS headroom"
        ))
    } else {
        None
    }
}

fn maybe_auto_promote_float32(
    bypass_ceiling: bool,
    bit_depth: &mut ExportBitDepth,
    bit_depth_explicit: bool,
    quiet: bool,
    json_output: bool,
    warnings: &mut Vec<String>,
) {
    if bypass_ceiling && !bit_depth_explicit {
        *bit_depth = ExportBitDepth::Float32;
        let msg = "--bypass-ceiling enabled without --bit-depth; auto-promoting WAV export to 32-bit Float to preserve >0 dBFS headroom";
        warnings.push(msg.to_string());
        if json_output {
            emit_cli_warning(msg, quiet, json_output);
        } else if !quiet {
            eprintln!("note: {msg}");
        }
    }
}

fn cmd_sculpt(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &[
        "-h",
        "--help",
        "-o",
        "--output",
        "--out-dir",
        "-r",
        "--recursive",
        "--prefix",
        "--suffix",
        "--continue-on-error",
        "--preset",
        "--params-json",
        "--write-patch",
        "--export-stems",
        "--stem-prefix",
        "--layers",
        "--only-body",
        "--only-hits",
        "--only-dust",
        "--solo",
        "--mute",
        "--fft-size",
        "--save-ir",
        "--load-ir",
        "--bit-depth",
        "--max-seconds",
        "--mutate",
        "--mutate-all",
        "--seed",
        "--pitch-erb",
        "--pitch-semitones",
        "--dispersion",
        "--time-stretch",
        "--tone-tilt",
        "--micro-drift",
        "--drift",
        "--punch",
        "--tonal-mix",
        "--dust-mix",
        "--sub-lock",
        "--blend-clash",
        "--squeeze",
        "--squeeze-ratio",
        "--warmth",
        "--asymmetry",
        "--warmth-bias",
        "--fracture",
        "--duck",
        "--duck-release-ms",
        "--shimmer",
        "--body-fx",
        "--tonal-nl",
        "--bypass-body-fx",
        "--no-bypass-body-fx",
        "--hits-fx",
        "--transient-nl",
        "--preserve-transients",
        "--bypass-hits-fx",
        "--no-bypass-hits-fx",
        "--preserve-transient-crest",
        "--bypass-hits-squeeze",
        "--no-bypass-hits-squeeze",
        "--no-preserve-transient-crest",
        "--no-preserve-transients",
        "--dust-fx",
        "--dust-nl",
        "--bypass-dust-fx",
        "--no-bypass-dust-fx",
        "--duck-dust",
        "--body-squeeze",
        "--hits-squeeze",
        "--dust-squeeze",
        "--body-warmth",
        "--hits-warmth",
        "--dust-warmth",
        "--dissonance",
        "--grit",
        "--roughness",
        "--sub-clean-cutoff",
        "--sub-clean",
        "--sub-mono",
        "--missing-fund",
        "--output-gain-db",
        "--bypass-ceiling",
        "--extreme",
        "-q",
        "--quiet",
        "--json",
    ];

    let mut inputs: Vec<String> = Vec::new();
    let mut output_target: Option<OutputTarget> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut recursive = false;
    let mut prefix = String::new();
    let mut suffix = String::new();
    let mut continue_on_error = false;
    let mut preset_name: Option<String> = None;
    let mut params_json_spec: Option<String> = None;
    let mut write_patch_target_opt: Option<OutputTarget> = None;
    let mut export_stems_dir: Option<PathBuf> = None;
    let mut stem_prefix: Option<String> = None;
    let mut solo_mute = SoloMuteSelection::default();
    let mut fft_size: usize = 2048;
    let mut save_ir_path: Option<PathBuf> = None;
    let mut load_ir_path: Option<PathBuf> = None;
    let mut bit_depth = ExportBitDepth::Pcm24;
    let mut bit_depth_explicit = false;
    let mut max_seconds: Option<f64> = None;
    let mut mutate_amount: Option<f64> = None;
    let mut mutate_all = false;
    let mut explicit_seed: Option<u64> = None;
    let mut quiet = false;
    let mut json_output = false;
    let mut overrides = SculptOverrides::default();
    let mut end_of_options = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if !end_of_options && arg == "--" {
            end_of_options = true;
            i += 1;
            continue;
        }
        if !end_of_options && overrides.try_parse_flag(arg, args, &mut i, true)? {
            i += 1;
            continue;
        }
        if !end_of_options && arg.starts_with('-') && arg != "-" {
            match arg {
                "-h" | "--help" => return print_subcommand_help("sculpt"),
                "-o" | "--output" => {
                    let raw = next_value(args, &mut i, arg)?;
                    output_target = Some(validate_wav_output(&raw, arg)?);
                }
                "--out-dir" => {
                    let raw = next_value(args, &mut i, arg)?;
                    out_dir = Some(validate_output_path(&raw, arg)?);
                }
                "-r" | "--recursive" => recursive = true,
                "--prefix" => {
                    let raw = next_value(args, &mut i, arg)?;
                    prefix = sanitize_affix(&raw, arg)?;
                }
                "--suffix" => {
                    let raw = next_value(args, &mut i, arg)?;
                    suffix = sanitize_affix(&raw, arg)?;
                }
                "--continue-on-error" => continue_on_error = true,
                "--preset" => preset_name = Some(next_value(args, &mut i, arg)?),
                "--params-json" => params_json_spec = Some(next_value(args, &mut i, arg)?),
                "--write-patch" => {
                    let raw = next_value(args, &mut i, arg)?;
                    write_patch_target_opt = if raw.trim() == "-" {
                        Some(OutputTarget::Stdout)
                    } else {
                        Some(OutputTarget::File(validate_output_path(&raw, arg)?))
                    };
                }
                "--export-stems" => {
                    let raw = next_value(args, &mut i, arg)?;
                    export_stems_dir = Some(validate_output_path(&raw, arg)?);
                }
                "--stem-prefix" => stem_prefix = Some(next_value(args, &mut i, arg)?),
                "--layers" => {
                    let val = next_value(args, &mut i, arg)?;
                    solo_mute.parse_layers(&val)?;
                }
                "--only-body" => solo_mute.solo_tonal = true,
                "--only-hits" => solo_mute.solo_transients = true,
                "--only-dust" => solo_mute.solo_dust = true,
                "--solo" => {
                    let val = next_value(args, &mut i, arg)?;
                    solo_mute.parse_solo(&val)?;
                }
                "--mute" => {
                    let val = next_value(args, &mut i, arg)?;
                    solo_mute.parse_mute(&val)?;
                }
                "--fft-size" => fft_size = parse_fft_size_arg(args, &mut i, arg)?,
                "--save-ir" => {
                    let raw = next_value(args, &mut i, arg)?;
                    save_ir_path = Some(validate_output_path(&raw, arg)?);
                }
                "--load-ir" => {
                    let raw = next_value(args, &mut i, arg)?;
                    load_ir_path = Some(validate_output_path(&raw, arg)?);
                }
                "--bit-depth" => {
                    let val = next_value(args, &mut i, arg)?;
                    bit_depth = parse_bit_depth(&val)?;
                    bit_depth_explicit = true;
                }
                "--max-seconds" => {
                    max_seconds = Some(parse_nonnegative_f64_arg(args, &mut i, arg)?);
                }
                "--mutate" => mutate_amount = Some(parse_unit_f64_arg(args, &mut i, arg)?),
                "--mutate-all" => mutate_all = true,
                "--seed" => explicit_seed = Some(parse_u64_arg(args, &mut i, arg)?),
                "-q" | "--quiet" => quiet = true,
                "--json" => json_output = true,
                flag => {
                    return Err(unknown_flag_error(flag, "sculpt", VALID_FLAGS));
                }
            }
        } else {
            inputs.push(arg.to_string());
        }
        i += 1;
    }

    if output_target.is_some() && out_dir.is_some() {
        return Err(CliError::usage(
            "cannot specify both -o/--output and --out-dir",
            Some(
                "use -o <file.wav> for a single output or --out-dir <dir> for batch output"
                    .to_string(),
            ),
        ));
    }
    if output_target.is_none() && out_dir.is_none() {
        return Err(CliError::usage(
            "sculpt requires -o <output.wav|-> or --out-dir <dir>",
            Some("example: sacredwaves sculpt demo:corner1 -o out.wav".to_string()),
        ));
    }
    let (expanded_inputs, batch_warnings) = if let Some(ref ir) = load_ir_path {
        if !inputs.is_empty() {
            return Err(CliError::usage(
                format!(
                    "cannot pass positional input(s) together with --load-ir '{}'",
                    ir.display()
                ),
                Some("omit <input_path> when reusing a cached IR via --load-ir".to_string()),
            ));
        }
        (Vec::new(), Vec::new())
    } else if inputs.is_empty() {
        return Err(CliError::usage(
            "sculpt requires <input_path> (or --load-ir <file>)",
            Some("run 'sacredwaves sculpt --help' for usage".to_string()),
        ));
    } else {
        if out_dir.is_none() {
            for raw in &inputs {
                if is_directory_input(raw) {
                    return Err(CliError::usage(
                        format!(
                            "directory input '{raw}' requires --out-dir <out_dir> ('{raw}' is a directory)"
                        ),
                        Some("example: sacredwaves sculpt ./audio_dir --out-dir out_dir/".to_string()),
                    ));
                }
            }
        }
        let batch = expand_batch_inputs(&inputs, recursive)?;
        (batch.items, batch.warnings)
    };
    if expanded_inputs.len() > 1 && output_target.is_some() {
        return Err(CliError::usage(
            "multiple positional inputs require --out-dir <dir> instead of -o",
            Some("example: sacredwaves sculpt a.wav b.wav --out-dir out_dir/".to_string()),
        ));
    }
    if expanded_inputs.len() > 1 && save_ir_path.is_some() {
        return Err(CliError::usage(
            "--save-ir is only supported for a single input",
            None,
        ));
    }
    if expanded_inputs.len() > 1 && stem_prefix.is_some() && export_stems_dir.is_some() {
        return Err(CliError::usage(
            "--stem-prefix is only supported for a single input",
            Some(
                "omit --stem-prefix or use --prefix / --suffix with --out-dir for multi-input stem naming"
                    .to_string(),
            ),
        ));
    }
    let stdin_audio_count = expanded_inputs
        .iter()
        .filter(|item| item.input.trim() == "-")
        .count();
    if stdin_audio_count > 1 {
        return Err(CliError::usage(
            "only one audio input can read from stdin ('-')",
            None,
        ));
    }
    if stdin_audio_count > 0 && params_json_spec.as_deref() == Some("-") {
        return Err(CliError::usage(
            "cannot read both audio input and --params-json from stdin ('-')",
            Some("pass a file path to either the audio input or --params-json".to_string()),
        ));
    }
    if matches!(output_target, Some(OutputTarget::Stdout)) && json_output {
        return Err(CliError::usage(
            "cannot combine stdout WAV output (-o -) with --json",
            Some("write WAV to a file (-o out.wav) when requesting --json".to_string()),
        ));
    }
    if matches!(output_target, Some(OutputTarget::Stdout))
        && matches!(write_patch_target_opt, Some(OutputTarget::Stdout))
    {
        return Err(CliError::usage(
            "cannot write both WAV (-o -) and JSON patch (--write-patch -) to stdout",
            None,
        ));
    }
    if json_output && matches!(write_patch_target_opt, Some(OutputTarget::Stdout)) {
        return Err(CliError::usage(
            "cannot combine --write-patch - with --json on stdout",
            None,
        ));
    }

    // Strict precedence: default -> --preset -> --params-json (merged) -> CLI flags -> --mutate
    let mut params = SculptParams::default();
    let mut resolved_preset_slug: Option<String> = None;
    if let Some(ref name) = preset_name {
        let spec = presets::find_preset(name).ok_or_else(|| unknown_preset_error(name))?;
        resolved_preset_slug = Some(spec.slug.to_string());
        params = spec.params;
    }
    let mut json_mask: Option<LayerMask> = None;
    let mut patch_warnings: Vec<String> = Vec::new();
    if let Some(ref json_spec) = params_json_spec {
        let raw = read_patch_json_raw(json_spec)?;
        if let Ok(Some(mode)) = presets::parse_patch_mode(&raw) {
            if mode.trim().eq_ignore_ascii_case("chimera") {
                return Err(CliError::usage(
                    "JSON patch specifies \"mode\": \"chimera\"",
                    Some("use 'sacredwaves chimera' for mode='chimera' patches".to_string()),
                ));
            }
        }
        let merged = merge_patch_json_str(&params, None, &raw, json_spec)?;
        params = merged.params;
        json_mask = merged.mask;
        patch_warnings = merged.warnings;
        let mut check_params = params.clone();
        check_params.extreme_physics |= overrides.extreme;
        patch_warnings.extend(presets::collect_json_range_clamp_warnings(
            &check_params,
            None,
        ));
    }
    overrides.apply_to(&mut params);
    let mask = solo_mute.resolve(json_mask);

    let mut warnings = batch_warnings;
    warnings.extend(patch_warnings);
    warnings.extend(overrides.collect_range_warnings(params.extreme_physics));
    warnings.extend(overrides.collect_bypass_conflict_warnings());
    for w in &warnings {
        emit_cli_warning(w, quiet, json_output);
    }

    presets::clamp_sculpt_params(&mut params);
    let active_mutation_seed = if let Some(amt) = mutate_amount {
        if amt > 0.0 {
            let effective_seed = explicit_seed.unwrap_or_else(generate_mutation_seed);
            apply_mutation(&mut params, None, amt, effective_seed, mutate_all);
            presets::clamp_sculpt_params(&mut params);
            emit_cli_note(
                &format!(
                    "Mutated (seed: {effective_seed} — pass --seed {effective_seed} to replay)"
                ),
                quiet,
            );
            Some(effective_seed)
        } else {
            None
        }
    } else {
        None
    };

    for w in sacredwaves_core::collect_sculpt_warnings(&params) {
        let msg = w.to_string();
        if !warnings.contains(&msg) {
            emit_cli_warning(&msg, quiet, json_output);
            warnings.push(msg);
        }
    }

    maybe_auto_promote_float32(
        params.bypass_ceiling,
        &mut bit_depth,
        bit_depth_explicit,
        quiet,
        json_output,
        &mut warnings,
    );

    if let Some(ref patch_target) = write_patch_target_opt {
        write_patch_target(
            patch_target,
            &params,
            None,
            None,
            resolved_preset_slug.as_deref(),
            mask,
        )?;
    }

    let decomposer = DefaultMorphologyDecomposer::with_fft_size(fft_size);
    let operator = UnifiedAnatomyOperator::new();
    let synthesizer = PhaseCoherentSynthesizer::new();

    struct SculptJobResult {
        input_label: String,
        output_label: String,
        elapsed_ms: u128,
        sample_rate: u32,
        channels: usize,
        metrics: AudioMetrics,
        pre_ceiling_peak_dbfs: f64,
        ceiling_samples: usize,
        limited_samples: usize,
        over_0dbfs_samples: usize,
        layer_energies: [f64; 3],
        layer_percentages: [f64; 3],
        stems_info: Option<Vec<StemRenderInfo>>,
    }

    let job_sources: Vec<(String, Option<PathBuf>, PathBuf, String)> =
        if let Some(ref ir_path) = load_ir_path {
            let stem = sanitize_filename_stem(&ir_path.to_string_lossy());
            vec![(
                ir_path.to_string_lossy().to_string(),
                Some(ir_path.clone()),
                PathBuf::new(),
                stem,
            )]
        } else {
            let mut seen_stems: std::collections::HashMap<(PathBuf, String), usize> =
                std::collections::HashMap::new();
            expanded_inputs
                .iter()
                .map(|item| {
                    let base = sanitize_filename_stem(&item.input);
                    let count = seen_stems
                        .entry((item.rel_dir.clone(), base.clone()))
                        .or_insert(0);
                    *count += 1;
                    let unique_stem = if *count == 1 {
                        base
                    } else {
                        format!("{base}_{}", *count)
                    };
                    (item.input.clone(), None, item.rel_dir.clone(), unique_stem)
                })
                .collect()
        };

    let mut results = Vec::with_capacity(job_sources.len());
    let mut batch_errors: Vec<(String, String)> = Vec::new();
    let show_progress = !quiet && !json_output && io::stderr().is_terminal();

    for (idx, (raw_in, ir_opt, rel_dir, unique_stem)) in job_sources.iter().enumerate() {
        let in_label = if let Some(ir_path) = ir_opt {
            ir_path.to_string_lossy().to_string()
        } else {
            display_input_label(raw_in)
        };
        if show_progress {
            eprintln!(
                "[{}/{}] Sculpting '{in_label}'...",
                idx + 1,
                job_sources.len()
            );
        }

        let job_res: Result<SculptJobResult, CliError> = (|| {
            let t0 = Instant::now();
            let anatomy = if let Some(ir_path) = ir_opt {
                load_anatomy_ir(ir_path)?
            } else {
                let audio = load_audio_input(raw_in)?;
                let audio = trim_audio(audio, max_seconds)?;
                let anat = decomposer
                    .decompose(&audio)
                    .map_err(|e| CliError::runtime(format!("decomposition failed: {e}"), None))?;
                if let Some(ref save_ir) = save_ir_path {
                    save_anatomy_ir(save_ir, &anat)?;
                }
                anat
            };

            let sculpted = operator.apply(&anatomy, &params);
            let res = synthesizer
                .synthesize_with_stats_with_options(
                    &sculpted,
                    params.macros.time_stretch,
                    SynthesisOptions {
                        output_gain_db: params.output_gain_db,
                        bypass_ceiling: params.bypass_ceiling,
                        mask,
                        sub_clean: SubCleanLock {
                            cutoff_hz: params.psycho.sub_clean_cutoff_hz,
                            strength: params.effective_sub_lock(),
                        },
                    },
                    None,
                )
                .ok_or_else(|| CliError::runtime("synthesis cancelled unexpectedly", None))?;
            let elapsed_ms = t0.elapsed().as_millis();

            let target = if let Some(ref ot) = output_target {
                ot.clone()
            } else {
                let dir = out_dir.as_ref().expect("validated out_dir");
                let scoped_dir = if rel_dir.as_os_str().is_empty() {
                    dir.clone()
                } else {
                    dir.join(rel_dir)
                };
                OutputTarget::File(scoped_dir.join(format!("{prefix}{unique_stem}{suffix}.wav")))
            };

            let output_label = match &target {
                OutputTarget::Stdout => {
                    let bytes = audio_io::encode_wav_bytes(&res.audio, bit_depth).map_err(|e| {
                        CliError::runtime(format!("failed to encode WAV for stdout: {e}"), None)
                    })?;
                    write_stdout_bytes(&bytes);
                    "-".to_string()
                }
                OutputTarget::File(out_path) => {
                    ensure_parent_dir(out_path)?;
                    audio_io::save_wav(out_path, &res.audio, bit_depth).map_err(|e| {
                        CliError::runtime(
                            format!("failed to write '{}': {e}", out_path.display()),
                            None,
                        )
                    })?;
                    out_path.to_string_lossy().to_string()
                }
            };

            let stems_info = if let Some(ref stems_dir) = export_stems_dir {
                let stem_base = stem_prefix_from_output(
                    if job_sources.len() == 1 {
                        stem_prefix.as_deref()
                    } else {
                        None
                    },
                    output_target.as_ref(),
                    &format!("{prefix}{unique_stem}{suffix}"),
                );
                let target_stems_dir = if rel_dir.as_os_str().is_empty() {
                    stems_dir.clone()
                } else {
                    stems_dir.join(rel_dir)
                };
                Some(export_selected_stems(
                    &synthesizer,
                    &sculpted,
                    &params,
                    &target_stems_dir,
                    &stem_base,
                    bit_depth,
                    mask,
                )?)
            } else {
                None
            };

            let metrics = compute_audio_metrics_with_quantized(&res.audio, Some(bit_depth));
            let layer_percentages = compute_layer_percentages(res.layer_energies);
            Ok(SculptJobResult {
                input_label: in_label.clone(),
                output_label,
                elapsed_ms,
                sample_rate: res.audio.sample_rate,
                channels: res.audio.channels.len(),
                metrics,
                pre_ceiling_peak_dbfs: amp_to_dbfs(res.pre_ceiling_peak),
                ceiling_samples: res.ceiling_samples,
                limited_samples: res.limited_samples,
                over_0dbfs_samples: res.over_0dbfs_samples,
                layer_energies: res.layer_energies,
                layer_percentages,
                stems_info,
            })
        })();

        match job_res {
            Ok(item) => {
                if let Some(clip_warn) = check_clipping_warning(
                    bit_depth,
                    bit_depth_explicit,
                    item.metrics.clipped_samples,
                ) {
                    emit_cli_warning(&clip_warn, quiet, json_output);
                    warnings.push(clip_warn);
                }
                results.push(item);
            }
            Err(err) if continue_on_error && out_dir.is_some() => {
                let msg = err.message;
                emit_cli_warning(&format!("skipping '{in_label}': {msg}"), quiet, json_output);
                warnings.push(format!("skipped '{in_label}': {msg}"));
                batch_errors.push((in_label, msg));
            }
            Err(err) => return Err(err),
        }
    }

    if results.is_empty() && !batch_errors.is_empty() {
        return Err(CliError::runtime(
            format!("all {} batch sculpt inputs failed", batch_errors.len()),
            None,
        ));
    }

    let wrote_stdout_wav = matches!(output_target, Some(OutputTarget::Stdout));
    let wrote_stdout_patch = matches!(write_patch_target_opt, Some(OutputTarget::Stdout));
    if wrote_stdout_wav || wrote_stdout_patch {
        return Ok(());
    }

    let preset_json = resolved_preset_slug
        .as_deref()
        .map(json_str)
        .unwrap_or_else(|| "null".to_string());
    if matches!(write_patch_target_opt, Some(OutputTarget::Stdout)) {
        return Ok(());
    }

    let warnings_refs: Vec<&str> = warnings.iter().map(|s| s.as_str()).collect();
    let warnings_json = format_json_str_array(&warnings_refs);
    let mutation_seed_json = active_mutation_seed
        .map(|s| format!("\n  \"mutation_seed\": {s},"))
        .unwrap_or_default();

    if json_output {
        if results.len() == 1 && out_dir.is_none() {
            let r = &results[0];
            let stems_json = r
                .stems_info
                .as_deref()
                .map(format_stems_json_field)
                .unwrap_or_default();
            out_println!(
                "{{\n  \"schema_version\": 1,\n  \"input_path\": {},\n  \"output_path\": {},\n  \"bit_depth\": {},\n  \"preset\": {},{}\n  \"render_ms\": {},\n  \"sample_rate\": {},\n  \"channels\": {},\n  \"total_samples\": {},\n  \"duration_sec\": {},\n  \"rms\": {},\n  \"peak\": {},\n  \"rms_dbfs\": {},\n  \"peak_dbfs\": {},\n  \"pre_ceiling_peak_dbfs\": {},\n  \"crest_factor_db\": {},\n  \"clipped_samples\": {},\n  \"ceiling_samples\": {},\n  \"limited_samples\": {},\n  \"over_0dbfs_samples\": {},\n  \"layer_energies\": [{}],\n  \"layer_percentages\": [{}],\n  \"layer_mask\": {},\n  \"warnings\": [{}],\n  \"params\": {},\n  \"per_channel\": {}{}\n}}",
                json_str(&r.input_label),
                json_str(&r.output_label),
                json_str(bit_depth_label(bit_depth)),
                preset_json,
                mutation_seed_json,
                r.elapsed_ms,
                r.sample_rate,
                r.channels,
                r.metrics.total_samples,
                fmt_json_f64(r.metrics.duration_sec),
                fmt_json_f64(r.metrics.rms),
                fmt_json_f64(r.metrics.peak),
                fmt_json_f64(r.metrics.rms_dbfs),
                fmt_json_f64(r.metrics.peak_dbfs),
                fmt_json_f64(r.pre_ceiling_peak_dbfs),
                fmt_json_f64(r.metrics.crest_factor_db),
                r.metrics.clipped_samples,
                r.ceiling_samples,
                r.limited_samples,
                r.over_0dbfs_samples,
                format_json_f64_array(&r.layer_energies),
                format_json_f64_array(&r.layer_percentages),
                format_layer_mask_json(mask),
                warnings_json,
                presets::format_canonical_sculpt_params_json(&params),
                format_per_channel_json(&r.metrics.per_channel, "  "),
                stems_json
            );
        } else {
            let dir_str = out_dir
                .as_ref()
                .map(|d| d.to_string_lossy().to_string())
                .unwrap_or_default();
            let mut arr = String::from("[\n");
            for (idx, r) in results.iter().enumerate() {
                let comma = if idx + 1 < results.len() { "," } else { "" };
                arr.push_str(&format!(
                    "    {{\n      \"input_path\": {},\n      \"output_path\": {},\n      \"render_ms\": {},\n      \"duration_sec\": {},\n      \"rms_dbfs\": {},\n      \"peak_dbfs\": {},\n      \"pre_ceiling_peak_dbfs\": {},\n      \"crest_factor_db\": {},\n      \"clipped_samples\": {},\n      \"ceiling_samples\": {},\n      \"limited_samples\": {},\n      \"over_0dbfs_samples\": {},\n      \"layer_percentages\": [{}]\n    }}{}\n",
                    json_str(&r.input_label),
                    json_str(&r.output_label),
                    r.elapsed_ms,
                    fmt_json_f64(r.metrics.duration_sec),
                    fmt_json_f64(r.metrics.rms_dbfs),
                    fmt_json_f64(r.metrics.peak_dbfs),
                    fmt_json_f64(r.pre_ceiling_peak_dbfs),
                    fmt_json_f64(r.metrics.crest_factor_db),
                    r.metrics.clipped_samples,
                    r.ceiling_samples,
                    r.limited_samples,
                    r.over_0dbfs_samples,
                    format_json_f64_array(&r.layer_percentages),
                    comma
                ));
            }
            arr.push_str("  ]");
            let mut err_arr = String::from("[");
            for (idx, (inp, msg)) in batch_errors.iter().enumerate() {
                if idx > 0 {
                    err_arr.push_str(", ");
                }
                err_arr.push_str(&format!(
                    "{{\"input_path\": {}, \"error\": {}}}",
                    json_str(inp),
                    json_str(msg)
                ));
            }
            err_arr.push(']');
            out_println!(
                "{{\n  \"schema_version\": 1,\n  \"out_dir\": {},\n  \"bit_depth\": {},\n  \"preset\": {},{}\n  \"count\": {},\n  \"failed_count\": {},\n  \"layer_mask\": {},\n  \"warnings\": [{}],\n  \"errors\": {},\n  \"params\": {},\n  \"renders\": {}\n}}",
                json_str(&dir_str),
                json_str(bit_depth_label(bit_depth)),
                preset_json,
                mutation_seed_json,
                results.len(),
                batch_errors.len(),
                format_layer_mask_json(mask),
                warnings_json,
                err_arr,
                presets::format_canonical_sculpt_params_json(&params),
                arr
            );
        }
    } else if !quiet {
        for r in &results {
            out_println!(
                "Sculpted '{}' -> '{}' ({}, {:.3} s · Peak {:.2} dBFS (before limiter {:.2} dBFS) · RMS {:.2} dBFS · Punch (Crest) {:.2} dB · Clipped: {} · Over 0 dBFS: {} · Limited: {} · Body {:.1}%/Hits {:.1}%/Dust {:.1}% · {} ms)",
                r.input_label,
                r.output_label,
                bit_depth_label(bit_depth),
                r.metrics.duration_sec,
                r.metrics.peak_dbfs,
                r.pre_ceiling_peak_dbfs,
                r.metrics.rms_dbfs,
                r.metrics.crest_factor_db,
                r.metrics.clipped_samples,
                r.over_0dbfs_samples,
                r.limited_samples,
                r.layer_percentages[0],
                r.layer_percentages[1],
                r.layer_percentages[2],
                r.elapsed_ms
            );
            if let Some(ref list) = r.stems_info {
                for st in list {
                    out_println!("  stem [{}] -> {}", st.layer, st.output_path);
                }
            }
        }
        if results.len() == 1 {
            #[cfg(target_os = "macos")]
            let player_hint = "afplay / your audio player";
            #[cfg(target_os = "linux")]
            let player_hint = "aplay / xdg-open / your audio player";
            #[cfg(target_os = "windows")]
            let player_hint = "start / your audio player";
            #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
            let player_hint = "your audio player";
            out_println!(
                "Tip: audition '{}' with {}, or drag it into your DAW.",
                results[0].output_label,
                player_hint
            );
        }
    }

    Ok(())
}

#[derive(Default)]
struct ChimeraOverrides {
    alignment: Option<AlignmentMode>,
    body: Option<f64>,
    drift: Option<f64>,
    transients: Option<f64>,
    dust: Option<f64>,
    extreme: bool,
}

impl ChimeraOverrides {
    fn apply_to(&self, graft: &mut ChimeraParams) {
        if let Some(a) = self.alignment {
            graft.alignment = a;
        }
        if let Some(v) = self.body {
            graft.body_from_donor = v;
        }
        if let Some(v) = self.drift {
            graft.drift_from_donor = v;
        }
        if let Some(v) = self.transients {
            graft.transients_from_donor = v;
        }
        if let Some(v) = self.dust {
            graft.dust_from_donor = v;
        }
        if self.extreme {
            graft.extreme_physics = true;
        }
    }
}

fn clamp_chimera_params(graft: &mut ChimeraParams) {
    for f in [
        &mut graft.body_from_donor,
        &mut graft.drift_from_donor,
        &mut graft.transients_from_donor,
        &mut graft.dust_from_donor,
    ] {
        if !f.is_finite() {
            *f = 0.0;
        }
        *f = f.clamp(0.0, 1.0);
    }
}

fn cmd_chimera(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &[
        "-h",
        "--help",
        "-o",
        "--output",
        "--out-dir",
        "-r",
        "--recursive",
        "--prefix",
        "--suffix",
        "--continue-on-error",
        "--recipe",
        "--preset",
        "--params-json",
        "--write-patch",
        "--export-stems",
        "--stem-prefix",
        "--layers",
        "--only-body",
        "--only-hits",
        "--only-dust",
        "--solo",
        "--mute",
        "--fft-size",
        "--save-ir",
        "--load-ir",
        "--align",
        "--body",
        "--drift",
        "--donor-drift",
        "--transients",
        "--dust",
        "--bit-depth",
        "--max-seconds",
        "--mutate",
        "--mutate-all",
        "--seed",
        "--pitch-erb",
        "--pitch-semitones",
        "--dispersion",
        "--time-stretch",
        "--tone-tilt",
        "--micro-drift",
        "--punch",
        "--tonal-mix",
        "--dust-mix",
        "--sub-lock",
        "--blend-clash",
        "--squeeze",
        "--squeeze-ratio",
        "--warmth",
        "--asymmetry",
        "--warmth-bias",
        "--fracture",
        "--duck",
        "--duck-release-ms",
        "--shimmer",
        "--body-fx",
        "--tonal-nl",
        "--bypass-body-fx",
        "--no-bypass-body-fx",
        "--hits-fx",
        "--transient-nl",
        "--preserve-transients",
        "--bypass-hits-fx",
        "--no-bypass-hits-fx",
        "--preserve-transient-crest",
        "--bypass-hits-squeeze",
        "--no-bypass-hits-squeeze",
        "--no-preserve-transient-crest",
        "--no-preserve-transients",
        "--dust-fx",
        "--dust-nl",
        "--bypass-dust-fx",
        "--no-bypass-dust-fx",
        "--duck-dust",
        "--body-squeeze",
        "--hits-squeeze",
        "--dust-squeeze",
        "--body-warmth",
        "--hits-warmth",
        "--dust-warmth",
        "--dissonance",
        "--grit",
        "--roughness",
        "--sub-clean-cutoff",
        "--sub-clean",
        "--sub-mono",
        "--missing-fund",
        "--output-gain-db",
        "--bypass-ceiling",
        "--extreme",
        "-q",
        "--quiet",
        "--json",
    ];

    let mut positionals: Vec<String> = Vec::new();
    let mut output_target: Option<OutputTarget> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut recursive = false;
    let mut prefix = String::new();
    let mut suffix = String::new();
    let mut continue_on_error = false;
    let mut recipe_name: Option<String> = None;
    let mut preset_name: Option<String> = None;
    let mut params_json_spec: Option<String> = None;
    let mut write_patch_target_opt: Option<OutputTarget> = None;
    let mut export_stems_dir: Option<PathBuf> = None;
    let mut stem_prefix: Option<String> = None;
    let mut solo_mute = SoloMuteSelection::default();
    let mut fft_size: usize = 2048;
    let mut save_ir_path: Option<PathBuf> = None;
    let mut load_ir_path: Option<PathBuf> = None;
    let mut bit_depth = ExportBitDepth::Pcm24;
    let mut bit_depth_explicit = false;
    let mut max_seconds: Option<f64> = None;
    let mut mutate_amount: Option<f64> = None;
    let mut mutate_all = false;
    let mut explicit_seed: Option<u64> = None;
    let mut quiet = false;
    let mut json_output = false;
    let mut chimera_ov = ChimeraOverrides::default();
    let mut sculpt_ov = SculptOverrides::default();
    let mut end_of_options = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if !end_of_options && arg == "--" {
            end_of_options = true;
            i += 1;
            continue;
        }
        // On chimera, --drift/--donor-drift is donor drift_from_donor and --micro-drift is micro_drift_scale.
        if !end_of_options && sculpt_ov.try_parse_flag(arg, args, &mut i, false)? {
            if arg == "--extreme" {
                chimera_ov.extreme = true;
            }
            i += 1;
            continue;
        }
        if !end_of_options && arg.starts_with('-') && arg != "-" {
            match arg {
                "-h" | "--help" => return print_subcommand_help("chimera"),
                "-o" | "--output" => {
                    let raw = next_value(args, &mut i, arg)?;
                    output_target = Some(validate_wav_output(&raw, arg)?);
                }
                "--out-dir" => {
                    let raw = next_value(args, &mut i, arg)?;
                    out_dir = Some(validate_output_path(&raw, arg)?);
                }
                "-r" | "--recursive" => recursive = true,
                "--prefix" => {
                    let raw = next_value(args, &mut i, arg)?;
                    prefix = sanitize_affix(&raw, arg)?;
                }
                "--suffix" => {
                    let raw = next_value(args, &mut i, arg)?;
                    suffix = sanitize_affix(&raw, arg)?;
                }
                "--continue-on-error" => continue_on_error = true,
                "--recipe" => recipe_name = Some(next_value(args, &mut i, arg)?),
                "--preset" => preset_name = Some(next_value(args, &mut i, arg)?),
                "--params-json" => params_json_spec = Some(next_value(args, &mut i, arg)?),
                "--write-patch" => {
                    let raw = next_value(args, &mut i, arg)?;
                    write_patch_target_opt = if raw.trim() == "-" {
                        Some(OutputTarget::Stdout)
                    } else {
                        Some(OutputTarget::File(validate_output_path(&raw, arg)?))
                    };
                }
                "--export-stems" => {
                    let raw = next_value(args, &mut i, arg)?;
                    export_stems_dir = Some(validate_output_path(&raw, arg)?);
                }
                "--stem-prefix" => stem_prefix = Some(next_value(args, &mut i, arg)?),
                "--layers" => {
                    let val = next_value(args, &mut i, arg)?;
                    solo_mute.parse_layers(&val)?;
                }
                "--only-body" => solo_mute.solo_tonal = true,
                "--only-hits" => solo_mute.solo_transients = true,
                "--only-dust" => solo_mute.solo_dust = true,
                "--solo" => {
                    let val = next_value(args, &mut i, arg)?;
                    solo_mute.parse_solo(&val)?;
                }
                "--mute" => {
                    let val = next_value(args, &mut i, arg)?;
                    solo_mute.parse_mute(&val)?;
                }
                "--fft-size" => fft_size = parse_fft_size_arg(args, &mut i, arg)?,
                "--save-ir" => {
                    let raw = next_value(args, &mut i, arg)?;
                    save_ir_path = Some(validate_output_path(&raw, arg)?);
                }
                "--load-ir" => {
                    let raw = next_value(args, &mut i, arg)?;
                    load_ir_path = Some(validate_output_path(&raw, arg)?);
                }
                "--align" => {
                    let raw = next_value(args, &mut i, arg)?;
                    chimera_ov.alignment = Some(parse_alignment(&raw)?);
                }
                "--body" => chimera_ov.body = Some(parse_unit_f64_arg(args, &mut i, arg)?),
                "--drift" | "--donor-drift" => {
                    chimera_ov.drift = Some(parse_unit_f64_arg(args, &mut i, arg)?);
                }
                "--transients" => {
                    chimera_ov.transients = Some(parse_unit_f64_arg(args, &mut i, arg)?);
                }
                "--dust" => chimera_ov.dust = Some(parse_unit_f64_arg(args, &mut i, arg)?),
                "--bit-depth" => {
                    let val = next_value(args, &mut i, arg)?;
                    bit_depth = parse_bit_depth(&val)?;
                    bit_depth_explicit = true;
                }
                "--max-seconds" => {
                    max_seconds = Some(parse_nonnegative_f64_arg(args, &mut i, arg)?);
                }
                "--mutate" => mutate_amount = Some(parse_unit_f64_arg(args, &mut i, arg)?),
                "--mutate-all" => mutate_all = true,
                "--seed" => explicit_seed = Some(parse_u64_arg(args, &mut i, arg)?),
                "-q" | "--quiet" => quiet = true,
                "--json" => json_output = true,
                flag => {
                    return Err(unknown_flag_error(flag, "chimera", VALID_FLAGS));
                }
            }
        } else {
            positionals.push(arg.to_string());
        }
        i += 1;
    }

    if output_target.is_some() && out_dir.is_some() {
        return Err(CliError::usage(
            "cannot specify both -o/--output and --out-dir",
            Some(
                "use -o <file.wav> for a single output or --out-dir <dir> for batch output"
                    .to_string(),
            ),
        ));
    }
    if output_target.is_none() && out_dir.is_none() {
        return Err(CliError::usage(
            "chimera requires -o <output.wav|-> or --out-dir <dir>",
            Some("example: sacredwaves chimera demo:corner2 demo:corner1 -o out.wav".to_string()),
        ));
    }

    enum ChimeraMode<'a> {
        ComposedIr {
            ir_path: &'a Path,
        },
        HostIrWithDonor {
            host_ir: &'a Path,
            donor: &'a str,
        },
        HostsWithDonor {
            hosts: Vec<BatchInputItem>,
            donor: &'a str,
        },
    }

    let (mode, batch_warnings) = if let Some(ref ir_path) = load_ir_path {
        match positionals.len() {
            0 => (ChimeraMode::ComposedIr { ir_path }, Vec::new()),
            1 => {
                let donor = positionals[0].as_str();
                if is_directory_input(donor) {
                    return Err(CliError::usage(
                        format!(
                            "donor '{donor}' is a directory; chimera requires a single donor audio file"
                        ),
                        Some("pass a single audio file or demo:corner* URI as the donor".to_string()),
                    ));
                }
                (
                    ChimeraMode::HostIrWithDonor {
                        host_ir: ir_path,
                        donor,
                    },
                    Vec::new(),
                )
            }
            _ => {
                return Err(CliError::usage(
                    "chimera --load-ir accepts 0 positionals (composed IR) or 1 positional (<donor_path>)",
                    Some("usage: sacredwaves chimera --load-ir <host.swir> <donor> -o <out.wav>".to_string()),
                ));
            }
        }
    } else if positionals.len() < 2 {
        return Err(CliError::usage(
            "chimera requires <host_path> <donor_path> (or --load-ir <file.swir>)",
            Some("run 'sacredwaves chimera --help' for usage".to_string()),
        ));
    } else if positionals.len() > 2 && output_target.is_some() {
        return Err(CliError::usage(
            "multiple host inputs require --out-dir <dir> instead of -o",
            Some(
                "usage: sacredwaves chimera <host1> <host2> ... <donor> --out-dir <dir>"
                    .to_string(),
            ),
        ));
    } else {
        let split = positionals.len() - 1;
        let raw_hosts = &positionals[..split];
        let donor = positionals[split].as_str();
        if is_directory_input(donor) {
            return Err(CliError::usage(
                format!(
                    "donor '{donor}' is a directory; chimera requires a single donor audio file"
                ),
                Some("pass a single audio file or demo:corner* URI as the donor".to_string()),
            ));
        }
        if out_dir.is_none() {
            for raw in raw_hosts {
                if is_directory_input(raw) {
                    return Err(CliError::usage(
                        format!(
                            "directory input '{raw}' requires --out-dir <out_dir> ('{raw}' is a directory)"
                        ),
                        Some(
                            "example: sacredwaves chimera ./hosts_dir donor.wav --out-dir out_dir/"
                                .to_string(),
                        ),
                    ));
                }
            }
        }
        let batch = expand_batch_inputs(raw_hosts, recursive)?;
        let expanded_hosts = batch.items;
        if expanded_hosts.len() > 1 && output_target.is_some() {
            return Err(CliError::usage(
                "multiple host inputs require --out-dir <dir> instead of -o",
                Some(
                    "usage: sacredwaves chimera <host1> <host2> ... <donor> --out-dir <dir>"
                        .to_string(),
                ),
            ));
        }
        if expanded_hosts.len() > 1 && save_ir_path.is_some() {
            return Err(CliError::usage(
                "--save-ir is only supported for a single host input",
                None,
            ));
        }
        if expanded_hosts.len() > 1 && stem_prefix.is_some() && export_stems_dir.is_some() {
            return Err(CliError::usage(
                "--stem-prefix is only supported for a single host input",
                Some(
                    "omit --stem-prefix or use --prefix / --suffix with --out-dir for multi-host stem naming"
                        .to_string(),
                ),
            ));
        }
        (
            ChimeraMode::HostsWithDonor {
                hosts: expanded_hosts,
                donor,
            },
            batch.warnings,
        )
    };

    let stdin_audio_count = positionals.iter().filter(|s| s.trim() == "-").count();
    if stdin_audio_count > 1 {
        return Err(CliError::usage(
            "host and donor cannot both read from stdin ('-')",
            None,
        ));
    }
    if stdin_audio_count > 0 && params_json_spec.as_deref() == Some("-") {
        return Err(CliError::usage(
            "cannot read both audio input and --params-json from stdin ('-')",
            None,
        ));
    }
    if matches!(output_target, Some(OutputTarget::Stdout)) && json_output {
        return Err(CliError::usage(
            "cannot combine stdout WAV output (-o -) with --json",
            None,
        ));
    }
    if matches!(output_target, Some(OutputTarget::Stdout))
        && matches!(write_patch_target_opt, Some(OutputTarget::Stdout))
    {
        return Err(CliError::usage(
            "cannot write both WAV (-o -) and JSON patch (--write-patch -) to stdout",
            None,
        ));
    }
    if json_output && matches!(write_patch_target_opt, Some(OutputTarget::Stdout)) {
        return Err(CliError::usage(
            "cannot combine --write-patch - with --json on stdout",
            None,
        ));
    }

    // Strict precedence: default -> --recipe -> --preset -> --params-json (merged) -> CLI flags -> --mutate
    let mut graft = ChimeraParams::default();
    let mut params = SculptParams::default();
    let mut resolved_recipe_slug: Option<String> = None;
    let mut resolved_preset_slug: Option<String> = None;

    if let Some(ref r_name) = recipe_name {
        let recipe =
            presets::find_chimera_recipe(r_name).ok_or_else(|| unknown_recipe_error(r_name))?;
        resolved_recipe_slug = Some(recipe.slug.to_string());
        graft = recipe.chimera;
        params = recipe.params;
    }
    if let Some(ref p_name) = preset_name {
        let spec = presets::find_preset(p_name).ok_or_else(|| unknown_preset_error(p_name))?;
        resolved_preset_slug = Some(spec.slug.to_string());
        params = spec.params;
    }
    let mut json_mask: Option<LayerMask> = None;
    let mut patch_warnings: Vec<String> = Vec::new();
    if let Some(ref json_spec) = params_json_spec {
        let raw = read_patch_json_raw(json_spec)?;
        let merged = merge_patch_json_str(&params, Some(&graft), &raw, json_spec)?;
        params = merged.params;
        if let Some(ch) = merged.chimera {
            graft = ch;
        }
        json_mask = merged.mask;
        patch_warnings = merged.warnings;
        let mut check_params = params.clone();
        check_params.extreme_physics |=
            sculpt_ov.extreme || graft.extreme_physics || chimera_ov.extreme;
        patch_warnings.extend(presets::collect_json_range_clamp_warnings(
            &check_params,
            Some(&graft),
        ));
    }

    chimera_ov.apply_to(&mut graft);
    sculpt_ov.apply_to(&mut params);
    let mask = solo_mute.resolve(json_mask);
    if params.extreme_physics || graft.extreme_physics {
        params.extreme_physics = true;
        graft.extreme_physics = true;
    }

    let mut warnings = batch_warnings;
    warnings.extend(patch_warnings);
    warnings.extend(sculpt_ov.collect_range_warnings(params.extreme_physics));
    warnings.extend(sculpt_ov.collect_bypass_conflict_warnings());
    for w in &warnings {
        emit_cli_warning(w, quiet, json_output);
    }

    presets::clamp_sculpt_params(&mut params);
    clamp_chimera_params(&mut graft);

    let active_mutation_seed = if let Some(amt) = mutate_amount {
        if amt > 0.0 {
            let effective_seed = explicit_seed.unwrap_or_else(generate_mutation_seed);
            apply_mutation(
                &mut params,
                Some(&mut graft),
                amt,
                effective_seed,
                mutate_all,
            );
            presets::clamp_sculpt_params(&mut params);
            clamp_chimera_params(&mut graft);
            emit_cli_note(
                &format!(
                    "Mutated (seed: {effective_seed} — pass --seed {effective_seed} to replay)"
                ),
                quiet,
            );
            Some(effective_seed)
        } else {
            None
        }
    } else {
        None
    };

    for w in sacredwaves_core::collect_sculpt_warnings(&params) {
        let msg = w.to_string();
        if !warnings.contains(&msg) {
            emit_cli_warning(&msg, quiet, json_output);
            warnings.push(msg);
        }
    }

    maybe_auto_promote_float32(
        params.bypass_ceiling,
        &mut bit_depth,
        bit_depth_explicit,
        quiet,
        json_output,
        &mut warnings,
    );

    if let Some(ref patch_target) = write_patch_target_opt {
        write_patch_target(
            patch_target,
            &params,
            Some(&graft),
            resolved_recipe_slug.as_deref(),
            resolved_preset_slug.as_deref(),
            mask,
        )?;
    }

    let decomposer = DefaultMorphologyDecomposer::with_fft_size(fft_size);
    let composer = DefaultChimeraComposer::new();
    let operator = UnifiedAnatomyOperator::new();
    let synthesizer = PhaseCoherentSynthesizer::new();

    struct ChimeraJobResult {
        host_label: String,
        donor_label: String,
        output_label: String,
        elapsed_ms: u128,
        sample_rate: u32,
        channels: usize,
        metrics: AudioMetrics,
        pre_ceiling_peak_dbfs: f64,
        ceiling_samples: usize,
        limited_samples: usize,
        over_0dbfs_samples: usize,
        layer_energies: [f64; 3],
        layer_percentages: [f64; 3],
        stems_info: Option<Vec<StemRenderInfo>>,
    }

    let show_progress = !quiet && !json_output && io::stderr().is_terminal();
    let mut results = Vec::new();
    let mut batch_errors: Vec<(String, String)> = Vec::new();

    let run_single_chimera = |host_label: String,
                              donor_label: String,
                              composed: SoundAnatomy,
                              rel_dir: &Path,
                              out_name_stem: &str,
                              t0: Instant|
     -> Result<ChimeraJobResult, CliError> {
        let sculpted = operator.apply(&composed, &params);
        let res = synthesizer
            .synthesize_with_stats_with_options(
                &sculpted,
                params.macros.time_stretch,
                SynthesisOptions {
                    output_gain_db: params.output_gain_db,
                    bypass_ceiling: params.bypass_ceiling,
                    mask,
                    sub_clean: SubCleanLock {
                        cutoff_hz: params.psycho.sub_clean_cutoff_hz,
                        strength: params.effective_sub_lock(),
                    },
                },
                None,
            )
            .ok_or_else(|| CliError::runtime("synthesis cancelled unexpectedly", None))?;
        let elapsed_ms = t0.elapsed().as_millis();

        let target = if let Some(ref ot) = output_target {
            ot.clone()
        } else {
            let dir = out_dir.as_ref().expect("validated out_dir");
            let scoped_dir = if rel_dir.as_os_str().is_empty() {
                dir.clone()
            } else {
                dir.join(rel_dir)
            };
            OutputTarget::File(scoped_dir.join(format!("{prefix}{out_name_stem}{suffix}.wav")))
        };

        let output_label = match &target {
            OutputTarget::Stdout => {
                let bytes = audio_io::encode_wav_bytes(&res.audio, bit_depth).map_err(|e| {
                    CliError::runtime(format!("failed to encode WAV for stdout: {e}"), None)
                })?;
                write_stdout_bytes(&bytes);
                "-".to_string()
            }
            OutputTarget::File(out_path) => {
                ensure_parent_dir(out_path)?;
                audio_io::save_wav(out_path, &res.audio, bit_depth).map_err(|e| {
                    CliError::runtime(
                        format!("failed to write '{}': {e}", out_path.display()),
                        None,
                    )
                })?;
                out_path.to_string_lossy().to_string()
            }
        };

        let stems_info = if let Some(ref stems_dir) = export_stems_dir {
            let fallback = format!("{prefix}{out_name_stem}{suffix}");
            let s_prefix =
                stem_prefix_from_output(stem_prefix.as_deref(), output_target.as_ref(), &fallback);
            let target_stems_dir = if rel_dir.as_os_str().is_empty() {
                stems_dir.clone()
            } else {
                stems_dir.join(rel_dir)
            };
            Some(export_selected_stems(
                &synthesizer,
                &sculpted,
                &params,
                &target_stems_dir,
                &s_prefix,
                bit_depth,
                mask,
            )?)
        } else {
            None
        };

        let metrics = compute_audio_metrics_with_quantized(&res.audio, Some(bit_depth));
        let pre_ceiling_peak_dbfs = amp_to_dbfs(res.pre_ceiling_peak);
        let layer_percentages = compute_layer_percentages(res.layer_energies);
        Ok(ChimeraJobResult {
            host_label,
            donor_label,
            output_label,
            elapsed_ms,
            sample_rate: res.audio.sample_rate,
            channels: res.audio.channels.len(),
            metrics,
            pre_ceiling_peak_dbfs,
            ceiling_samples: res.ceiling_samples,
            limited_samples: res.limited_samples,
            over_0dbfs_samples: res.over_0dbfs_samples,
            layer_energies: res.layer_energies,
            layer_percentages,
            stems_info,
        })
    };

    match mode {
        ChimeraMode::ComposedIr { ir_path } => {
            let t0 = Instant::now();
            let composed = load_anatomy_ir(ir_path)?;
            let stem = sanitize_filename_stem(&ir_path.to_string_lossy());
            let label = ir_path.to_string_lossy().to_string();
            let item = run_single_chimera(
                label.clone(),
                "(cached-ir)".to_string(),
                composed,
                Path::new(""),
                &stem,
                t0,
            )?;
            if let Some(clip_warn) =
                check_clipping_warning(bit_depth, bit_depth_explicit, item.metrics.clipped_samples)
            {
                emit_cli_warning(&clip_warn, quiet, json_output);
                warnings.push(clip_warn);
            }
            results.push(item);
        }
        ChimeraMode::HostIrWithDonor { host_ir, donor } => {
            let host_label = host_ir.to_string_lossy().to_string();
            let donor_label = display_input_label(donor);
            let donor_audio = load_audio_input(donor)?;
            let donor_audio = trim_audio(donor_audio, max_seconds)?;
            let t0 = Instant::now();
            let host_anatomy = load_anatomy_ir(host_ir)?;
            let donor_anatomy = decomposer
                .decompose(&donor_audio)
                .map_err(|e| CliError::runtime(format!("donor decomposition failed: {e}"), None))?;
            let composed = composer
                .compose(&host_anatomy, &donor_anatomy, &graft)
                .map_err(|e| CliError::runtime(format!("chimera compose failed: {e}"), None))?;
            if let Some(ref save_ir) = save_ir_path {
                save_anatomy_ir(save_ir, &composed)?;
            }
            let stem = format!(
                "{}_x_{}",
                sanitize_filename_stem(&host_label),
                sanitize_filename_stem(donor)
            );
            let item =
                run_single_chimera(host_label, donor_label, composed, Path::new(""), &stem, t0)?;
            if let Some(clip_warn) =
                check_clipping_warning(bit_depth, bit_depth_explicit, item.metrics.clipped_samples)
            {
                emit_cli_warning(&clip_warn, quiet, json_output);
                warnings.push(clip_warn);
            }
            results.push(item);
        }
        ChimeraMode::HostsWithDonor { hosts, donor } => {
            let donor_label = display_input_label(donor);
            let donor_stem = sanitize_filename_stem(donor);
            let donor_audio = load_audio_input(donor)?;
            let donor_audio = trim_audio(donor_audio, max_seconds)?;
            let donor_anatomy = decomposer
                .decompose(&donor_audio)
                .map_err(|e| CliError::runtime(format!("donor decomposition failed: {e}"), None))?;

            let mut seen_stems: std::collections::HashMap<(PathBuf, String), usize> =
                std::collections::HashMap::new();
            for (idx, host_item) in hosts.iter().enumerate() {
                let raw_host = host_item.input.as_str();
                let host_label = display_input_label(raw_host);
                let base_host_stem = sanitize_filename_stem(raw_host);
                let count = seen_stems
                    .entry((host_item.rel_dir.clone(), base_host_stem.clone()))
                    .or_insert(0);
                *count += 1;
                let unique_host_stem = if *count == 1 {
                    base_host_stem
                } else {
                    format!("{base_host_stem}_{}", *count)
                };
                let out_stem = format!("{unique_host_stem}_x_{donor_stem}");
                if show_progress {
                    eprintln!(
                        "[{}/{}] Grafting '{host_label}' x '{donor_label}'...",
                        idx + 1,
                        hosts.len()
                    );
                }

                let job_res: Result<ChimeraJobResult, CliError> = (|| {
                    let host_audio = load_audio_input(raw_host)?;
                    let host_audio = trim_audio(host_audio, max_seconds)?;
                    let t0 = Instant::now();
                    let host_anatomy = decomposer.decompose(&host_audio).map_err(|e| {
                        CliError::runtime(format!("host decomposition failed: {e}"), None)
                    })?;
                    let composed = composer
                        .compose(&host_anatomy, &donor_anatomy, &graft)
                        .map_err(|e| {
                            CliError::runtime(format!("chimera compose failed: {e}"), None)
                        })?;
                    if let Some(ref save_ir) = save_ir_path {
                        save_anatomy_ir(save_ir, &composed)?;
                    }
                    run_single_chimera(
                        host_label.clone(),
                        donor_label.clone(),
                        composed,
                        &host_item.rel_dir,
                        &out_stem,
                        t0,
                    )
                })();

                match job_res {
                    Ok(item) => {
                        if let Some(clip_warn) = check_clipping_warning(
                            bit_depth,
                            bit_depth_explicit,
                            item.metrics.clipped_samples,
                        ) {
                            emit_cli_warning(&clip_warn, quiet, json_output);
                            warnings.push(clip_warn);
                        }
                        results.push(item);
                    }
                    Err(err) if continue_on_error && out_dir.is_some() => {
                        let msg = err.message;
                        emit_cli_warning(
                            &format!("skipping '{host_label}': {msg}"),
                            quiet,
                            json_output,
                        );
                        warnings.push(format!("skipped '{host_label}': {msg}"));
                        batch_errors.push((host_label, msg));
                    }
                    Err(err) => return Err(err),
                }
            }
        }
    }

    if results.is_empty() && !batch_errors.is_empty() {
        return Err(CliError::runtime(
            format!("all {} batch chimera hosts failed", batch_errors.len()),
            None,
        ));
    }

    let wrote_stdout_wav = matches!(output_target, Some(OutputTarget::Stdout));
    let wrote_stdout_patch = matches!(write_patch_target_opt, Some(OutputTarget::Stdout));
    if wrote_stdout_wav || wrote_stdout_patch {
        return Ok(());
    }

    let recipe_json = resolved_recipe_slug
        .as_deref()
        .map(json_str)
        .unwrap_or_else(|| "null".to_string());
    let preset_json = resolved_preset_slug
        .as_deref()
        .map(json_str)
        .unwrap_or_else(|| "null".to_string());
    if matches!(write_patch_target_opt, Some(OutputTarget::Stdout)) {
        return Ok(());
    }

    let warnings_refs: Vec<&str> = warnings.iter().map(|s| s.as_str()).collect();
    let warnings_json = format_json_str_array(&warnings_refs);
    let mutation_seed_json = active_mutation_seed
        .map(|s| format!("\n  \"mutation_seed\": {s},"))
        .unwrap_or_default();

    if json_output {
        if results.len() == 1 && out_dir.is_none() {
            let r = &results[0];
            let stems_json = r
                .stems_info
                .as_deref()
                .map(format_stems_json_field)
                .unwrap_or_default();
            out_println!(
                "{{\n  \"schema_version\": 1,\n  \"host_path\": {},\n  \"donor_path\": {},\n  \"output_path\": {},\n  \"bit_depth\": {},\n  \"recipe\": {},\n  \"preset\": {},{}\n  \"render_ms\": {},\n  \"sample_rate\": {},\n  \"channels\": {},\n  \"total_samples\": {},\n  \"duration_sec\": {},\n  \"rms\": {},\n  \"peak\": {},\n  \"rms_dbfs\": {},\n  \"peak_dbfs\": {},\n  \"pre_ceiling_peak_dbfs\": {},\n  \"crest_factor_db\": {},\n  \"clipped_samples\": {},\n  \"ceiling_samples\": {},\n  \"limited_samples\": {},\n  \"over_0dbfs_samples\": {},\n  \"layer_energies\": [{}],\n  \"layer_percentages\": [{}],\n  \"layer_mask\": {},\n  \"warnings\": [{}],\n  \"chimera\": {},\n  \"params\": {},\n  \"per_channel\": {}{}\n}}",
                json_str(&r.host_label),
                json_str(&r.donor_label),
                json_str(&r.output_label),
                json_str(bit_depth_label(bit_depth)),
                recipe_json,
                preset_json,
                mutation_seed_json,
                r.elapsed_ms,
                r.sample_rate,
                r.channels,
                r.metrics.total_samples,
                fmt_json_f64(r.metrics.duration_sec),
                fmt_json_f64(r.metrics.rms),
                fmt_json_f64(r.metrics.peak),
                fmt_json_f64(r.metrics.rms_dbfs),
                fmt_json_f64(r.metrics.peak_dbfs),
                fmt_json_f64(r.pre_ceiling_peak_dbfs),
                fmt_json_f64(r.metrics.crest_factor_db),
                r.metrics.clipped_samples,
                r.ceiling_samples,
                r.limited_samples,
                r.over_0dbfs_samples,
                format_json_f64_array(&r.layer_energies),
                format_json_f64_array(&r.layer_percentages),
                format_layer_mask_json(mask),
                warnings_json,
                presets::format_chimera_params_json(&graft),
                presets::format_canonical_sculpt_params_json(&params),
                format_per_channel_json(&r.metrics.per_channel, "  "),
                stems_json
            );
        } else {
            let dir_str = out_dir
                .as_ref()
                .map(|d| d.to_string_lossy().to_string())
                .unwrap_or_default();
            let mut arr = String::from("[\n");
            for (idx, r) in results.iter().enumerate() {
                let comma = if idx + 1 < results.len() { "," } else { "" };
                arr.push_str(&format!(
                    "    {{\n      \"host_path\": {},\n      \"donor_path\": {},\n      \"output_path\": {},\n      \"render_ms\": {},\n      \"duration_sec\": {},\n      \"rms_dbfs\": {},\n      \"peak_dbfs\": {},\n      \"pre_ceiling_peak_dbfs\": {},\n      \"crest_factor_db\": {},\n      \"clipped_samples\": {},\n      \"ceiling_samples\": {},\n      \"limited_samples\": {},\n      \"over_0dbfs_samples\": {},\n      \"layer_percentages\": [{}]\n    }}{}\n",
                    json_str(&r.host_label),
                    json_str(&r.donor_label),
                    json_str(&r.output_label),
                    r.elapsed_ms,
                    fmt_json_f64(r.metrics.duration_sec),
                    fmt_json_f64(r.metrics.rms_dbfs),
                    fmt_json_f64(r.metrics.peak_dbfs),
                    fmt_json_f64(r.pre_ceiling_peak_dbfs),
                    fmt_json_f64(r.metrics.crest_factor_db),
                    r.metrics.clipped_samples,
                    r.ceiling_samples,
                    r.limited_samples,
                    r.over_0dbfs_samples,
                    format_json_f64_array(&r.layer_percentages),
                    comma
                ));
            }
            arr.push_str("  ]");
            let mut err_arr = String::from("[");
            for (idx, (inp, msg)) in batch_errors.iter().enumerate() {
                if idx > 0 {
                    err_arr.push_str(", ");
                }
                err_arr.push_str(&format!(
                    "{{\"host_path\": {}, \"error\": {}}}",
                    json_str(inp),
                    json_str(msg)
                ));
            }
            err_arr.push(']');
            out_println!(
                "{{\n  \"schema_version\": 1,\n  \"out_dir\": {},\n  \"bit_depth\": {},\n  \"recipe\": {},\n  \"preset\": {},{}\n  \"count\": {},\n  \"failed_count\": {},\n  \"layer_mask\": {},\n  \"warnings\": [{}],\n  \"errors\": {},\n  \"chimera\": {},\n  \"params\": {},\n  \"renders\": {}\n}}",
                json_str(&dir_str),
                json_str(bit_depth_label(bit_depth)),
                recipe_json,
                preset_json,
                mutation_seed_json,
                results.len(),
                batch_errors.len(),
                format_layer_mask_json(mask),
                warnings_json,
                err_arr,
                presets::format_chimera_params_json(&graft),
                presets::format_canonical_sculpt_params_json(&params),
                arr
            );
        }
    } else if !quiet {
        for r in &results {
            out_println!(
                "Chimera '{}' x '{}' -> '{}' ({}, {:.3} s · Peak {:.2} dBFS (before limiter {:.2} dBFS) · RMS {:.2} dBFS · Punch (Crest) {:.2} dB · Clipped: {} · Over 0 dBFS: {} · Limited: {} · Body {:.1}%/Hits {:.1}%/Dust {:.1}% · {} ms)",
                r.host_label,
                r.donor_label,
                r.output_label,
                bit_depth_label(bit_depth),
                r.metrics.duration_sec,
                r.metrics.peak_dbfs,
                r.pre_ceiling_peak_dbfs,
                r.metrics.rms_dbfs,
                r.metrics.crest_factor_db,
                r.metrics.clipped_samples,
                r.over_0dbfs_samples,
                r.limited_samples,
                r.layer_percentages[0],
                r.layer_percentages[1],
                r.layer_percentages[2],
                r.elapsed_ms
            );
            if let Some(list) = &r.stems_info {
                for st in list {
                    out_println!("  stem [{}] -> {}", st.layer, st.output_path);
                }
            }
        }
    }
    Ok(())
}

fn format_ranges_json_array(ranges: &[ParamRange], indent: &str) -> String {
    let mut out = String::from("[\n");
    for (idx, r) in ranges.iter().enumerate() {
        let comma = if idx + 1 < ranges.len() { "," } else { "" };
        out.push_str(&format!(
            "{indent}  {{\"name\": {}, \"min\": {}, \"max\": {}, \"step\": {}}}{}\n",
            json_str(r.name),
            fmt_json_f64(r.min),
            fmt_json_f64(r.max),
            fmt_json_f64(r.step),
            comma
        ));
    }
    out.push_str(&format!("{indent}]"));
    out
}

fn format_json_str_array(items: &[&str]) -> String {
    items
        .iter()
        .map(|s| json_str(s))
        .collect::<Vec<_>>()
        .join(", ")
}

fn build_presets_json() -> String {
    let all_presets = presets::builtin_presets();
    let all_recipes = presets::builtin_chimera_recipes();
    let normal_ranges = presets::parameter_ranges(false);
    let extreme_ranges = presets::parameter_ranges(true);

    let mut out = String::from("{\n  \"schema_version\": 1,\n  \"presets\": [\n");
    for (idx, p) in all_presets.iter().enumerate() {
        let comma = if idx + 1 < all_presets.len() { "," } else { "" };
        out.push_str(&format_preset_json_object(p, "    ", false));
        out.push_str(comma);
        out.push('\n');
    }
    out.push_str("  ],\n  \"chimera_recipes\": [\n");
    for (idx, r) in all_recipes.iter().enumerate() {
        let comma = if idx + 1 < all_recipes.len() { "," } else { "" };
        out.push_str(&format_recipe_json_object(r, "    ", false));
        out.push_str(comma);
        out.push('\n');
    }
    out.push_str("  ],\n  \"ranges\": {\n    \"normal\": ");
    out.push_str(&format_ranges_json_array(&normal_ranges, "    "));
    out.push_str(",\n    \"extreme\": ");
    out.push_str(&format_ranges_json_array(&extreme_ranges, "    "));
    out.push_str("\n  }\n}");
    out
}

fn format_non_default_params_json(entries: &[NonDefaultEntry]) -> String {
    let mut out = String::from("{");
    for (idx, e) in entries.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        let val_json = if e.value == "true" || e.value == "false" || e.value.parse::<f64>().is_ok()
        {
            e.value.clone()
        } else {
            json_str(&e.value)
        };
        out.push_str(&format!("{}: {}", json_str(e.field), val_json));
    }
    out.push('}');
    out
}

fn preset_equivalent_command(entries: &[NonDefaultEntry]) -> String {
    if entries.is_empty() {
        "sacredwaves sculpt <input.wav> -o <out.wav>".to_string()
    } else {
        let flags: Vec<&str> = entries.iter().map(|e| e.cli_flag.as_str()).collect();
        format!(
            "sacredwaves sculpt <input.wav> -o <out.wav> {}",
            flags.join(" ")
        )
    }
}

fn recipe_equivalent_command(
    recipe: &presets::ChimeraRecipeSpec,
    entries: &[NonDefaultEntry],
) -> String {
    if entries.is_empty() {
        format!(
            "sacredwaves chimera {} {} -o <out.wav>",
            recipe.recommended_host_demo, recipe.recommended_donor_demo
        )
    } else {
        let flags: Vec<&str> = entries.iter().map(|e| e.cli_flag.as_str()).collect();
        format!(
            "sacredwaves chimera {} {} -o <out.wav> {}",
            recipe.recommended_host_demo,
            recipe.recommended_donor_demo,
            flags.join(" ")
        )
    }
}

fn format_preset_json_object(
    spec: &presets::PresetSpec,
    indent: &str,
    include_schema_version: bool,
) -> String {
    let aliases = aliases_for_slug(spec.slug);
    let entries = collect_non_default_entries(&spec.params, None);
    let flags: Vec<&str> = entries.iter().map(|e| e.cli_flag.as_str()).collect();
    let equiv_cmd = preset_equivalent_command(&entries);
    let nd_pairs = format_non_default_params_json(&entries);
    let schema_line = if include_schema_version {
        format!("{indent}  \"schema_version\": 1,\n")
    } else {
        String::new()
    };
    format!(
        "{indent}{{\n{schema_line}{indent}  \"kind\": \"preset\",\n{indent}  \"slug\": {},\n{indent}  \"name\": {},\n{indent}  \"aliases\": [{}],\n{indent}  \"description\": {},\n{indent}  \"extreme_physics\": {},\n{indent}  \"non_default_params\": {},\n{indent}  \"cli_flags\": [{}],\n{indent}  \"equivalent_command\": {},\n{indent}  \"params\": {}\n{indent}}}",
        json_str(spec.slug),
        json_str(spec.name),
        format_json_str_array(aliases),
        json_str(spec.description),
        spec.params.extreme_physics,
        nd_pairs,
        format_json_str_array(&flags),
        json_str(&equiv_cmd),
        presets::format_canonical_sculpt_params_json(&spec.params)
    )
}

fn format_recipe_json_object(
    recipe: &presets::ChimeraRecipeSpec,
    indent: &str,
    include_schema_version: bool,
) -> String {
    let entries = collect_non_default_entries(&recipe.params, Some(&recipe.chimera));
    let flags: Vec<&str> = entries.iter().map(|e| e.cli_flag.as_str()).collect();
    let equiv_cmd = recipe_equivalent_command(recipe, &entries);
    let nd_pairs = format_non_default_params_json(&entries);
    let schema_line = if include_schema_version {
        format!("{indent}  \"schema_version\": 1,\n")
    } else {
        String::new()
    };
    format!(
        "{indent}{{\n{schema_line}{indent}  \"kind\": \"chimera_recipe\",\n{indent}  \"slug\": {},\n{indent}  \"name\": {},\n{indent}  \"aliases\": [],\n{indent}  \"description\": {},\n{indent}  \"recommended_host_demo\": {},\n{indent}  \"recommended_donor_demo\": {},\n{indent}  \"non_default_params\": {},\n{indent}  \"cli_flags\": [{}],\n{indent}  \"equivalent_command\": {},\n{indent}  \"chimera\": {},\n{indent}  \"params\": {}\n{indent}}}",
        json_str(recipe.slug),
        json_str(recipe.name),
        json_str(recipe.description),
        json_str(recipe.recommended_host_demo),
        json_str(recipe.recommended_donor_demo),
        nd_pairs,
        format_json_str_array(&flags),
        json_str(&equiv_cmd),
        presets::format_chimera_params_json(&recipe.chimera),
        presets::format_canonical_sculpt_params_json(&recipe.params)
    )
}

struct NonDefaultEntry {
    field: &'static str,
    value: String,
    cli_flag: String,
}

fn collect_non_default_entries(
    params: &SculptParams,
    chimera: Option<&ChimeraParams>,
) -> Vec<NonDefaultEntry> {
    let mut entries = Vec::new();
    let dp = SculptParams::default();

    let push_f64 = |entries: &mut Vec<NonDefaultEntry>,
                    field: &'static str,
                    flag: &'static str,
                    val: f64,
                    def: f64| {
        if (val - def).abs() > 1e-12 {
            let v_str = fmt_json_f64(val);
            entries.push(NonDefaultEntry {
                field,
                value: v_str.clone(),
                cli_flag: format!("{flag} {v_str}"),
            });
        }
    };

    if let Some(ch) = chimera {
        let dc = ChimeraParams::default();
        if ch.alignment != dc.alignment {
            let s = alignment_slug(ch.alignment).to_string();
            entries.push(NonDefaultEntry {
                field: "chimera.alignment",
                value: s.clone(),
                cli_flag: format!("--align {s}"),
            });
        }
        push_f64(
            &mut entries,
            "chimera.body_from_donor",
            "--body",
            ch.body_from_donor,
            dc.body_from_donor,
        );
        push_f64(
            &mut entries,
            "chimera.drift_from_donor",
            "--drift",
            ch.drift_from_donor,
            dc.drift_from_donor,
        );
        push_f64(
            &mut entries,
            "chimera.transients_from_donor",
            "--transients",
            ch.transients_from_donor,
            dc.transients_from_donor,
        );
        push_f64(
            &mut entries,
            "chimera.dust_from_donor",
            "--dust",
            ch.dust_from_donor,
            dc.dust_from_donor,
        );
    }

    if params.extreme_physics {
        entries.push(NonDefaultEntry {
            field: "extreme_physics",
            value: "true".to_string(),
            cli_flag: "--extreme".to_string(),
        });
    }
    push_f64(
        &mut entries,
        "output_gain_db",
        "--output-gain-db",
        params.output_gain_db,
        dp.output_gain_db,
    );
    if params.bypass_ceiling {
        entries.push(NonDefaultEntry {
            field: "bypass_ceiling",
            value: "true".to_string(),
            cli_flag: "--bypass-ceiling".to_string(),
        });
    }

    let m = &params.macros;
    let dm = &dp.macros;
    push_f64(
        &mut entries,
        "macros.pitch_shift_erb",
        "--pitch-erb",
        m.pitch_shift_erb,
        dm.pitch_shift_erb,
    );
    push_f64(
        &mut entries,
        "macros.pitch_shift_semitones",
        "--pitch-semitones",
        m.pitch_shift_semitones,
        dm.pitch_shift_semitones,
    );
    push_f64(
        &mut entries,
        "macros.dispersion_stretch",
        "--dispersion",
        m.dispersion_stretch,
        dm.dispersion_stretch,
    );
    push_f64(
        &mut entries,
        "macros.time_stretch",
        "--time-stretch",
        m.time_stretch,
        dm.time_stretch,
    );
    push_f64(
        &mut entries,
        "macros.tone_body_tilt",
        "--tone-tilt",
        m.tone_body_tilt,
        dm.tone_body_tilt,
    );
    push_f64(
        &mut entries,
        "macros.micro_drift_scale",
        "--micro-drift",
        m.micro_drift_scale,
        dm.micro_drift_scale,
    );
    push_f64(
        &mut entries,
        "macros.hit_punch",
        "--punch",
        m.hit_punch,
        dm.hit_punch,
    );
    push_f64(
        &mut entries,
        "macros.tonal_mix",
        "--tonal-mix",
        m.tonal_mix,
        dm.tonal_mix,
    );
    push_f64(
        &mut entries,
        "macros.dust_mix",
        "--dust-mix",
        m.dust_mix,
        dm.dust_mix,
    );

    let n = &params.nonlinear;
    let dn = &dp.nonlinear;
    push_f64(
        &mut entries,
        "nonlinear.squeeze_amount",
        "--squeeze",
        n.squeeze_amount,
        dn.squeeze_amount,
    );
    push_f64(
        &mut entries,
        "nonlinear.squeeze_ratio",
        "--squeeze-ratio",
        n.squeeze_ratio,
        dn.squeeze_ratio,
    );
    push_f64(
        &mut entries,
        "nonlinear.warmth_drive",
        "--warmth",
        n.warmth_drive,
        dn.warmth_drive,
    );
    push_f64(
        &mut entries,
        "nonlinear.warmth_asymmetry",
        "--warmth-bias",
        n.warmth_asymmetry,
        dn.warmth_asymmetry,
    );
    push_f64(
        &mut entries,
        "nonlinear.fracture_steps",
        "--fracture",
        n.fracture_steps,
        dn.fracture_steps,
    );
    push_f64(
        &mut entries,
        "nonlinear.transient_duck_tonal",
        "--duck",
        n.transient_duck_tonal,
        dn.transient_duck_tonal,
    );
    push_f64(
        &mut entries,
        "nonlinear.duck_release_ms",
        "--duck-release-ms",
        n.duck_release_ms,
        dn.duck_release_ms,
    );
    push_f64(
        &mut entries,
        "nonlinear.tonal_excite_dust",
        "--shimmer",
        n.tonal_excite_dust,
        dn.tonal_excite_dust,
    );
    push_f64(
        &mut entries,
        "nonlinear.tonal_nonlinear",
        "--body-fx",
        n.tonal_nonlinear,
        dn.tonal_nonlinear,
    );
    push_f64(
        &mut entries,
        "nonlinear.transient_nonlinear",
        "--hits-fx",
        n.transient_nonlinear,
        dn.transient_nonlinear,
    );
    if n.preserve_transient_crest {
        entries.push(NonDefaultEntry {
            field: "nonlinear.preserve_transient_crest",
            value: "true".to_string(),
            cli_flag: "--bypass-hits-squeeze".to_string(),
        });
    }
    push_f64(
        &mut entries,
        "nonlinear.dust_nonlinear",
        "--dust-fx",
        n.dust_nonlinear,
        dn.dust_nonlinear,
    );
    push_f64(
        &mut entries,
        "nonlinear.duck_dust",
        "--duck-dust",
        n.duck_dust,
        dn.duck_dust,
    );
    for (opt_val, field, flag) in [
        (n.body_squeeze, "nonlinear.body_squeeze", "--body-squeeze"),
        (n.hits_squeeze, "nonlinear.hits_squeeze", "--hits-squeeze"),
        (n.dust_squeeze, "nonlinear.dust_squeeze", "--dust-squeeze"),
        (n.body_warmth, "nonlinear.body_warmth", "--body-warmth"),
        (n.hits_warmth, "nonlinear.hits_warmth", "--hits-warmth"),
        (n.dust_warmth, "nonlinear.dust_warmth", "--dust-warmth"),
    ] {
        if let Some(v) = opt_val {
            let v_str = fmt_json_f64(v);
            entries.push(NonDefaultEntry {
                field,
                value: v_str.clone(),
                cli_flag: format!("{flag} {v_str}"),
            });
        }
    }

    let y = &params.psycho;
    let dy = &dp.psycho;
    push_f64(
        &mut entries,
        "psycho.dissonance_gravity",
        "--blend-clash",
        y.dissonance_gravity,
        dy.dissonance_gravity,
    );
    push_f64(
        &mut entries,
        "psycho.roughness_boost",
        "--grit",
        y.roughness_boost,
        dy.roughness_boost,
    );
    push_f64(
        &mut entries,
        "psycho.sub_clean_cutoff_hz",
        "--sub-clean-cutoff",
        y.sub_clean_cutoff_hz,
        dy.sub_clean_cutoff_hz,
    );
    push_f64(
        &mut entries,
        "psycho.sub_clean_strength",
        "--sub-lock",
        y.sub_clean_strength,
        dy.sub_clean_strength,
    );
    push_f64(
        &mut entries,
        "psycho.missing_fundamental",
        "--missing-fund",
        y.missing_fundamental,
        dy.missing_fundamental,
    );
    if y.sub_mono_fold {
        entries.push(NonDefaultEntry {
            field: "psycho.sub_mono_fold",
            value: "true".to_string(),
            cli_flag: "--sub-mono".to_string(),
        });
    }

    entries
}

fn print_full_sculpt_params(p: &SculptParams) {
    let fmt_opt =
        |v: Option<f64>| -> String { v.map(fmt_json_f64).unwrap_or_else(|| "none".to_string()) };
    out_println!("  extreme_physics                 = {}", p.extreme_physics);
    out_println!(
        "  output_gain_db                  = {}",
        fmt_json_f64(p.output_gain_db)
    );
    out_println!("  bypass_ceiling                  = {}", p.bypass_ceiling);
    out_println!(
        "  macros.pitch_shift_erb          = {}",
        fmt_json_f64(p.macros.pitch_shift_erb)
    );
    out_println!(
        "  macros.pitch_shift_semitones    = {}",
        fmt_json_f64(p.macros.pitch_shift_semitones)
    );
    out_println!(
        "  macros.dispersion_stretch       = {}",
        fmt_json_f64(p.macros.dispersion_stretch)
    );
    out_println!(
        "  macros.time_stretch             = {}",
        fmt_json_f64(p.macros.time_stretch)
    );
    out_println!(
        "  macros.tone_body_tilt           = {}",
        fmt_json_f64(p.macros.tone_body_tilt)
    );
    out_println!(
        "  macros.micro_drift_scale        = {}",
        fmt_json_f64(p.macros.micro_drift_scale)
    );
    out_println!(
        "  macros.hit_punch                = {}",
        fmt_json_f64(p.macros.hit_punch)
    );
    out_println!(
        "  macros.tonal_mix                = {}",
        fmt_json_f64(p.macros.tonal_mix)
    );
    out_println!(
        "  macros.dust_mix                 = {}",
        fmt_json_f64(p.macros.dust_mix)
    );
    out_println!(
        "  macros.sub_lock                 = {} (deprecated v0.1 struct/input mirror of psycho.sub_clean_strength; omitted from canonical JSON)",
        fmt_json_f64(p.macros.sub_lock)
    );
    out_println!(
        "  macros.blend_clash              = {} (deprecated v0.1 struct/input mirror of psycho.dissonance_gravity; omitted from canonical JSON)",
        fmt_json_f64(p.macros.blend_clash)
    );
    out_println!(
        "  nonlinear.squeeze_amount        = {}",
        fmt_json_f64(p.nonlinear.squeeze_amount)
    );
    out_println!(
        "  nonlinear.squeeze_ratio         = {}",
        fmt_json_f64(p.nonlinear.squeeze_ratio)
    );
    out_println!(
        "  nonlinear.warmth_drive          = {}",
        fmt_json_f64(p.nonlinear.warmth_drive)
    );
    out_println!(
        "  nonlinear.warmth_asymmetry      = {}",
        fmt_json_f64(p.nonlinear.warmth_asymmetry)
    );
    out_println!(
        "  nonlinear.fracture_steps        = {}",
        fmt_json_f64(p.nonlinear.fracture_steps)
    );
    out_println!(
        "  nonlinear.transient_duck_tonal  = {}",
        fmt_json_f64(p.nonlinear.transient_duck_tonal)
    );
    out_println!(
        "  nonlinear.duck_release_ms       = {}",
        fmt_json_f64(p.nonlinear.duck_release_ms)
    );
    out_println!(
        "  nonlinear.tonal_excite_dust     = {}",
        fmt_json_f64(p.nonlinear.tonal_excite_dust)
    );
    out_println!(
        "  nonlinear.tonal_nonlinear       = {}",
        fmt_json_f64(p.nonlinear.tonal_nonlinear)
    );
    out_println!(
        "  nonlinear.transient_nonlinear   = {}",
        fmt_json_f64(p.nonlinear.transient_nonlinear)
    );
    out_println!(
        "  nonlinear.dust_nonlinear        = {}",
        fmt_json_f64(p.nonlinear.dust_nonlinear)
    );
    out_println!(
        "  nonlinear.duck_dust             = {}",
        fmt_json_f64(p.nonlinear.duck_dust)
    );
    out_println!(
        "  nonlinear.preserve_transient_crest = {}",
        p.nonlinear.preserve_transient_crest
    );
    out_println!(
        "  nonlinear.body_squeeze          = {}",
        fmt_opt(p.nonlinear.body_squeeze)
    );
    out_println!(
        "  nonlinear.hits_squeeze          = {}",
        fmt_opt(p.nonlinear.hits_squeeze)
    );
    out_println!(
        "  nonlinear.dust_squeeze          = {}",
        fmt_opt(p.nonlinear.dust_squeeze)
    );
    out_println!(
        "  nonlinear.body_warmth           = {}",
        fmt_opt(p.nonlinear.body_warmth)
    );
    out_println!(
        "  nonlinear.hits_warmth           = {}",
        fmt_opt(p.nonlinear.hits_warmth)
    );
    out_println!(
        "  nonlinear.dust_warmth           = {}",
        fmt_opt(p.nonlinear.dust_warmth)
    );
    out_println!(
        "  psycho.dissonance_gravity       = {}",
        fmt_json_f64(p.psycho.dissonance_gravity)
    );
    out_println!(
        "  psycho.roughness_boost          = {}",
        fmt_json_f64(p.psycho.roughness_boost)
    );
    out_println!(
        "  psycho.sub_clean_cutoff_hz      = {}",
        fmt_json_f64(p.psycho.sub_clean_cutoff_hz)
    );
    out_println!(
        "  psycho.sub_clean_strength       = {}",
        fmt_json_f64(p.psycho.sub_clean_strength)
    );
    out_println!(
        "  psycho.missing_fundamental      = {}",
        fmt_json_f64(p.psycho.missing_fundamental)
    );
    out_println!(
        "  psycho.sub_mono_fold            = {}",
        p.psycho.sub_mono_fold
    );
}

fn build_recipes_json() -> String {
    let all_recipes = presets::builtin_chimera_recipes();
    let mut out = String::from("{\n  \"schema_version\": 1,\n  \"chimera_recipes\": [\n");
    for (idx, r) in all_recipes.iter().enumerate() {
        let comma = if idx + 1 < all_recipes.len() { "," } else { "" };
        out.push_str(&format_recipe_json_object(r, "    ", false));
        out.push_str(comma);
        out.push('\n');
    }
    out.push_str("  ]\n}");
    out
}

fn format_sculpt_extra_details(p: &SculptParams, include_recipe_extras: bool) -> Vec<String> {
    let d = SculptParams::default();
    let mut extras = Vec::new();
    if p.bypass_ceiling {
        extras.push("bypass_ceiling=true".to_string());
    }
    if p.macros.pitch_shift_erb.abs() > 1e-12 {
        extras.push(format!(
            "pitch_erb={}",
            fmt_json_f64(p.macros.pitch_shift_erb)
        ));
    }
    if p.macros.pitch_shift_semitones.abs() > 1e-12 {
        extras.push(format!(
            "pitch_st={}",
            fmt_json_f64(p.macros.pitch_shift_semitones)
        ));
    }
    if (p.nonlinear.tonal_nonlinear - d.nonlinear.tonal_nonlinear).abs() > 1e-12 {
        extras.push(format!(
            "tonal_nl={}",
            fmt_json_f64(p.nonlinear.tonal_nonlinear)
        ));
    }
    if (p.nonlinear.dust_nonlinear - d.nonlinear.dust_nonlinear).abs() > 1e-12 {
        extras.push(format!(
            "dust_nl={}",
            fmt_json_f64(p.nonlinear.dust_nonlinear)
        ));
    }
    if include_recipe_extras {
        if p.extreme_physics {
            extras.push("extreme_physics=true".to_string());
        }
        if (p.macros.time_stretch - d.macros.time_stretch).abs() > 1e-12 {
            extras.push(format!(
                "time_stretch={}",
                fmt_json_f64(p.macros.time_stretch)
            ));
        }
        if (p.macros.hit_punch - d.macros.hit_punch).abs() > 1e-12 {
            extras.push(format!("hit_punch={}", fmt_json_f64(p.macros.hit_punch)));
        }
        if (p.macros.tonal_mix - d.macros.tonal_mix).abs() > 1e-12 {
            extras.push(format!("tonal_mix={}", fmt_json_f64(p.macros.tonal_mix)));
        }
        if (p.macros.dust_mix - d.macros.dust_mix).abs() > 1e-12 {
            extras.push(format!("dust_mix={}", fmt_json_f64(p.macros.dust_mix)));
        }
        if (p.nonlinear.duck_dust - d.nonlinear.duck_dust).abs() > 1e-12 {
            extras.push(format!("duck_dust={}", fmt_json_f64(p.nonlinear.duck_dust)));
        }
        if (p.nonlinear.duck_release_ms - d.nonlinear.duck_release_ms).abs() > 1e-12 {
            extras.push(format!(
                "duck_release_ms={}",
                fmt_json_f64(p.nonlinear.duck_release_ms)
            ));
        }
        if p.nonlinear.preserve_transient_crest {
            extras.push("preserve_transient_crest=true".to_string());
        }
        if p.psycho.sub_mono_fold {
            extras.push("sub_mono_fold=true".to_string());
        }
    }
    for (label, val) in [
        ("body_squeeze", p.nonlinear.body_squeeze),
        ("hits_squeeze", p.nonlinear.hits_squeeze),
        ("dust_squeeze", p.nonlinear.dust_squeeze),
        ("body_warmth", p.nonlinear.body_warmth),
        ("hits_warmth", p.nonlinear.hits_warmth),
        ("dust_warmth", p.nonlinear.dust_warmth),
    ] {
        if let Some(v) = val {
            extras.push(format!("{label}={}", fmt_json_f64(v)));
        }
    }
    extras
}

fn print_presets_full_table(quiet: bool) {
    if !quiet {
        out_println!(
            "Columns (see plain-English Key below, or run 'sacredwaves presets --cards' for 80-column cards or 'sacredwaves presets <name>' for a single-preset card):"
        );
    }
    out_println!(
        "{:<28} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>6} {:>5} {:>5} {:>5} {:>5} {:>5} {:>9} {:>7} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>6} {:>4}",
        "SLUG",
        "DISP",
        "STRCH",
        "TILT",
        "DRIFT",
        "BODY",
        "HITS",
        "DUST",
        "SQZ",
        "RATIO",
        "WARM",
        "W_BIAS",
        "FRAC",
        "DUCKB",
        "DUCKD",
        "RELMS",
        "SHIM",
        "KEEP_SNAP",
        "HITS_FX",
        "BLEND",
        "GRIT",
        "MFND",
        "SUBLK",
        "SUBHZ",
        "SUBM",
        "GAIN",
        "EXT"
    );
    for p in presets::builtin_presets() {
        let m = &p.params.macros;
        let n = &p.params.nonlinear;
        let y = &p.params.psycho;
        out_println!(
            "{:<28} {:>5.2} {:>5.2} {:>5.2} {:>5.2} {:>5.2} {:>5.2} {:>5.2} {:>5.2} {:>5.1} {:>5.2} {:>6.2} {:>5.2} {:>5.2} {:>5.2} {:>5.0} {:>5.2} {:>9} {:>7.2} {:>5.2} {:>5.2} {:>5.2} {:>5.2} {:>5.0} {:>5} {:>6.1} {:>4}",
            p.slug,
            m.dispersion_stretch,
            m.time_stretch,
            m.tone_body_tilt,
            m.micro_drift_scale,
            m.tonal_mix,
            m.hit_punch,
            m.dust_mix,
            n.squeeze_amount,
            n.squeeze_ratio,
            n.warmth_drive,
            n.warmth_asymmetry,
            n.fracture_steps,
            n.transient_duck_tonal,
            n.duck_dust,
            n.duck_release_ms,
            n.tonal_excite_dust,
            if n.preserve_transient_crest { "yes" } else { "no" },
            n.transient_nonlinear,
            y.dissonance_gravity,
            y.roughness_boost,
            y.missing_fundamental,
            y.sub_clean_strength,
            y.sub_clean_cutoff_hz,
            if y.sub_mono_fold { "yes" } else { "no" },
            p.params.output_gain_db,
            if p.params.extreme_physics { "yes" } else { "no" }
        );
        let extras = format_sculpt_extra_details(&p.params, false);
        if !extras.is_empty() {
            out_println!("  -> {}: {}", p.slug, extras.join(", "));
        }
    }
    if !quiet {
        out_println!(
            "Key: SLUG = --preset · DISP = --dispersion (harmonic overtone stretch) · STRCH = --time-stretch (duration scale) · TILT = --tone-tilt (brightness tilt) · DRIFT = --micro-drift (vibrato & pitch-wobble depth) · BODY = --tonal-mix (Body level) · HITS = --punch (Hits level) · DUST = --dust-mix (Dust level) · SQZ = --squeeze (per-band compression) · RATIO = --squeeze-ratio (compression ratio) · WARM = --warmth (tape/tube saturation) · W_BIAS = --warmth-bias (dusty lo-fi <-> pure tape <-> tube bite) · FRAC = --fracture (digital stepping) · DUCKB = --duck (duck Body on Hits) · DUCKD = --duck-dust (duck Dust on Hits) · RELMS = --duck-release-ms (ducking release ms) · SHIM = --shimmer (excite Dust from Body) · KEEP_SNAP = --bypass-hits-squeeze (skip Hits squeeze) · HITS_FX = --hits-fx (Hits Stage 4 FX mix) · BLEND = --blend-clash / --dissonance (chord smooth <-> clash) · GRIT = --grit / --roughness (beating grit) · MFND = --missing-fund (bass upper harmonics) · SUBLK = --sub-lock / --sub-clean (sub-bass lock) · SUBHZ = --sub-clean-cutoff (sub cutoff Hz) · SUBM = --sub-mono (sub mono-fold) · GAIN = --output-gain-db (output trim dB) · EXT = --extreme (extreme bounds) · Extras: PITCH (pitch_erb/pitch_st) = --pitch-erb / --pitch-semitones · BODY_FX (tonal_nl) = --body-fx (Body Stage 4 FX mix) · DUST_FX (dust_nl) = --dust-fx (Dust Stage 4 FX mix) · bypass_ceiling = --bypass-ceiling · body_squeeze/hits_squeeze/dust_squeeze = --{{body,hits,dust}}-squeeze · body_warmth/hits_warmth/dust_warmth = --{{body,hits,dust}}-warmth"
        );
    }
}

fn print_recipes_full_table(quiet: bool) {
    if !quiet {
        out_println!(
            "Columns (see plain-English Key below, or run 'sacredwaves presets --cards' for 80-column cards or 'sacredwaves presets <name>' for a single-preset card):"
        );
    }
    out_println!(
        "{:<24} {:<8} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>6} {:>5} {:>5} {:>5} {:>7} {:>5} {:>5} {:>5} {:>5} {:>5} {:>6}",
        "RECIPE",
        "ALIGN",
        "BODY",
        "DRIFT",
        "HITS",
        "DUST",
        "DISP",
        "TILT",
        "MDRFT",
        "SQZ",
        "RATIO",
        "WARM",
        "W_BIAS",
        "FRAC",
        "DUCKB",
        "SHIM",
        "HITS_FX",
        "BLEND",
        "GRIT",
        "MFND",
        "SUBLK",
        "SUBHZ",
        "GAIN"
    );
    for r in presets::builtin_chimera_recipes() {
        let c = &r.chimera;
        let m = &r.params.macros;
        let n = &r.params.nonlinear;
        let y = &r.params.psycho;
        out_println!(
            "{:<24} {:<8} {:>5.2} {:>5.2} {:>5.2} {:>5.2} {:>5.2} {:>5.2} {:>5.2} {:>5.2} {:>5.1} {:>5.2} {:>6.2} {:>5.2} {:>5.2} {:>5.2} {:>7.2} {:>5.2} {:>5.2} {:>5.2} {:>5.2} {:>5.0} {:>6.1}",
            r.slug,
            alignment_slug(c.alignment),
            c.body_from_donor,
            c.drift_from_donor,
            c.transients_from_donor,
            c.dust_from_donor,
            m.dispersion_stretch,
            m.tone_body_tilt,
            m.micro_drift_scale,
            n.squeeze_amount,
            n.squeeze_ratio,
            n.warmth_drive,
            n.warmth_asymmetry,
            n.fracture_steps,
            n.transient_duck_tonal,
            n.tonal_excite_dust,
            n.transient_nonlinear,
            y.dissonance_gravity,
            y.roughness_boost,
            y.missing_fundamental,
            y.sub_clean_strength,
            y.sub_clean_cutoff_hz,
            r.params.output_gain_db
        );
        let extras = format_sculpt_extra_details(&r.params, true);
        if !extras.is_empty() {
            out_println!("  -> {}: {}", r.slug, extras.join(", "));
        }
    }
    if !quiet {
        out_println!(
            "Key: RECIPE = --recipe · ALIGN = --align (loop/stretch/trim) · BODY = Stage 1 --body (donor tone shape) · DRIFT = Stage 1 --drift (donor vibrato & pitch-wobble) · HITS = Stage 1 --transients (donor Hits crossfade) · DUST = Stage 1 --dust (donor Dust crossfade) · DISP = --dispersion (harmonic overtone stretch) · TILT = --tone-tilt (brightness tilt) · MDRFT = --micro-drift (vibrato & pitch-wobble depth) · SQZ = --squeeze (per-band compression) · RATIO = --squeeze-ratio (compression ratio) · WARM = --warmth (tape/tube saturation) · W_BIAS = --warmth-bias (dusty lo-fi <-> pure tape <-> tube bite) · FRAC = --fracture (digital stepping) · DUCKB = --duck (duck Body on Hits) · SHIM = --shimmer (excite Dust from Body) · HITS_FX = --hits-fx (Hits Stage 4 FX mix) · BLEND = --blend-clash / --dissonance (chord smooth <-> clash) · GRIT = --grit / --roughness (beating grit) · MFND = --missing-fund (bass upper harmonics) · SUBLK = --sub-lock / --sub-clean (sub-bass lock) · SUBHZ = --sub-clean-cutoff (sub cutoff Hz) · GAIN = --output-gain-db (output trim dB) · Extras: EXT (extreme_physics) = --extreme · STRCH (time_stretch) = --time-stretch · hit_punch = --punch · tonal_mix = --tonal-mix · dust_mix = --dust-mix · duck_dust = --duck-dust · duck_release_ms = --duck-release-ms · KEEP_SNAP (preserve_transient_crest) = --bypass-hits-squeeze · SUBM (sub_mono_fold) = --sub-mono · PITCH (pitch_erb/pitch_st) = --pitch-erb / --pitch-semitones · BODY_FX (tonal_nl) = --body-fx (Body Stage 4 FX mix) · DUST_FX (dust_nl) = --dust-fx (Dust Stage 4 FX mix)"
        );
    }
}

const PRESET_CARD_MAX_COLS: usize = 78;

fn wrap_tokens_to_width(
    tokens: &[&str],
    sep: &str,
    first_prefix: &str,
    cont_prefix: &str,
    max_width: usize,
) -> Vec<String> {
    if tokens.is_empty() {
        return vec![first_prefix.trim_end().to_string()];
    }
    let sep_len = sep.chars().count();
    let mut lines = Vec::new();
    let mut current = String::from(first_prefix);
    let mut cur_len = current.chars().count();
    let mut on_line = 0usize;

    for &tok in tokens {
        let tok_len = tok.chars().count();
        let needed = if on_line == 0 {
            tok_len
        } else {
            sep_len + tok_len
        };
        if on_line > 0 && cur_len + needed > max_width {
            lines.push(current);
            current = String::from(cont_prefix);
            cur_len = current.chars().count();
            current.push_str(tok);
            cur_len += tok_len;
            on_line = 1;
        } else {
            if on_line > 0 {
                current.push_str(sep);
                cur_len += sep_len;
            }
            current.push_str(tok);
            cur_len += tok_len;
            on_line += 1;
        }
    }
    lines.push(current);
    lines
}

fn print_wrapped_text(first_prefix: &str, cont_prefix: &str, text: &str) {
    let words: Vec<&str> = text.split_whitespace().collect();
    for line in wrap_tokens_to_width(&words, " ", first_prefix, cont_prefix, PRESET_CARD_MAX_COLS) {
        out_println!("{line}");
    }
}

fn print_preset_card(spec: &presets::PresetSpec) {
    let aliases = aliases_for_slug(spec.slug);
    let entries = collect_non_default_entries(&spec.params, None);
    out_println!("Slug:        {}", spec.slug);
    let name_line = if spec.params.extreme_physics {
        format!("{} [extreme]", spec.name)
    } else {
        spec.name.to_string()
    };
    print_wrapped_text("Name:        ", "             ", &name_line);
    if !aliases.is_empty() {
        let alias_tokens: Vec<String> = aliases
            .iter()
            .enumerate()
            .map(|(idx, a)| {
                if idx + 1 < aliases.len() {
                    format!("{a},")
                } else {
                    (*a).to_string()
                }
            })
            .collect();
        let alias_refs: Vec<&str> = alias_tokens.iter().map(String::as_str).collect();
        for line in wrap_tokens_to_width(
            &alias_refs,
            " ",
            "Aliases:     ",
            "             ",
            PRESET_CARD_MAX_COLS,
        ) {
            out_println!("{line}");
        }
    }
    print_wrapped_text("Description: ", "             ", spec.description);
    if entries.is_empty() {
        out_println!("CLI Flags:   (neutral defaults)");
    } else {
        let flag_refs: Vec<&str> = entries.iter().map(|e| e.cli_flag.as_str()).collect();
        for line in wrap_tokens_to_width(
            &flag_refs,
            " ",
            "CLI Flags:   ",
            "             ",
            PRESET_CARD_MAX_COLS,
        ) {
            out_println!("{line}");
        }
    }
}

fn print_recipe_card(recipe: &presets::ChimeraRecipeSpec) {
    let entries = collect_non_default_entries(&recipe.params, Some(&recipe.chimera));
    out_println!("Slug:        {}", recipe.slug);
    print_wrapped_text("Name:        ", "             ", recipe.name);
    let demo_pair = format!(
        "{} x {}",
        recipe.recommended_host_demo, recipe.recommended_donor_demo
    );
    print_wrapped_text("Demo Pair:   ", "             ", &demo_pair);
    print_wrapped_text("Description: ", "             ", recipe.description);
    if entries.is_empty() {
        out_println!("CLI Flags:   (neutral defaults)");
    } else {
        let flag_refs: Vec<&str> = entries.iter().map(|e| e.cli_flag.as_str()).collect();
        for line in wrap_tokens_to_width(
            &flag_refs,
            " ",
            "CLI Flags:   ",
            "             ",
            PRESET_CARD_MAX_COLS,
        ) {
            out_println!("{line}");
        }
    }
}

fn print_recipes_cards_inner() {
    let all_recipes = presets::builtin_chimera_recipes();
    out_println!("BUILT-IN CHIMERA RECIPES ({}):", all_recipes.len());
    for r in &all_recipes {
        out_println!();
        print_recipe_card(r);
    }
}

fn print_presets_cards(quiet: bool, include_recipes: bool) {
    let all_presets = presets::builtin_presets();
    out_println!("BUILT-IN PRESETS ({}):", all_presets.len());
    for p in &all_presets {
        out_println!();
        print_preset_card(p);
    }
    if include_recipes {
        out_println!();
        print_recipes_cards_inner();
        if !quiet {
            out_println!();
            out_println!(
                "Tip: run 'sacredwaves presets <slug> --json' for full JSON or\n'sacredwaves presets --full' for the wide parameter table."
            );
        }
    } else if !quiet {
        out_println!();
        out_println!(
            "Tip: run 'sacredwaves presets --recipes --cards' for Chimera recipes or\n'sacredwaves presets --all --cards' for both."
        );
    }
}

fn print_recipes_cards(quiet: bool) {
    print_recipes_cards_inner();
    if !quiet {
        out_println!();
        out_println!(
            "Tip: run 'sacredwaves presets --cards' for sculpt presets or\n'sacredwaves presets --all --cards' for both."
        );
    }
}

fn cmd_presets(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &[
        "-h",
        "--help",
        "--cards",
        "--full",
        "--json",
        "--recipes",
        "--all",
        "-q",
        "--quiet",
    ];
    let mut target_name: Option<String> = None;
    let mut cards = false;
    let mut full = false;
    let mut json_output = false;
    let mut recipes_only = false;
    let mut show_all = false;
    let mut quiet = false;
    let mut end_of_options = false;

    for arg in args {
        if !end_of_options && arg == "--" {
            end_of_options = true;
            continue;
        }
        if !end_of_options && arg.starts_with('-') && arg != "-" {
            match arg.as_str() {
                "-h" | "--help" => return print_subcommand_help("presets"),
                "--cards" => cards = true,
                "--full" => full = true,
                "--json" => json_output = true,
                "--recipes" => recipes_only = true,
                "--all" => show_all = true,
                "-q" | "--quiet" => quiet = true,
                flag => {
                    return Err(unknown_flag_error(flag, "presets", VALID_FLAGS));
                }
            }
        } else {
            if target_name.is_some() {
                return Err(CliError::usage(
                    format!("unexpected extra positional argument '{arg}' for 'presets'"),
                    Some(
                        "usage: sacredwaves presets [<slug_or_name>] [--cards|--full] [--recipes|--all] [--json]"
                            .to_string(),
                    ),
                ));
            }
            target_name = Some(arg.clone());
        }
    }

    if recipes_only && show_all {
        return Err(CliError::usage(
            "cannot combine --recipes and --all",
            Some(
                "use --recipes for Chimera recipes only, or --all for both presets and recipes"
                    .to_string(),
            ),
        ));
    }

    if cards && full {
        return Err(CliError::usage(
            "cannot combine --cards and --full",
            Some(
                "use --cards for 80-column cards, or --full for the wide parameter table"
                    .to_string(),
            ),
        ));
    }

    if let Some(ref query) = target_name {
        if !recipes_only {
            if let Some(spec) = presets::find_preset(query) {
                if json_output {
                    out_println!("{}", format_preset_json_object(&spec, "", true));
                } else if cards {
                    print_preset_card(&spec);
                } else {
                    let aliases = aliases_for_slug(spec.slug);
                    let entries = collect_non_default_entries(&spec.params, None);
                    let equiv_cmd = preset_equivalent_command(&entries);
                    out_println!("Preset:      {} ({})", spec.name, spec.slug);
                    if !quiet && !aliases.is_empty() {
                        out_println!("Aliases:     {}", aliases.join(", "));
                    }
                    if !quiet {
                        out_println!("Description: {}", spec.description);
                    }
                    if full {
                        out_println!("All parameters:");
                        print_full_sculpt_params(&spec.params);
                    } else {
                        if !quiet {
                            out_println!("Non-default parameters:");
                        }
                        if entries.is_empty() {
                            out_println!("  (none — exact unity identity rebuild)");
                        } else {
                            for e in &entries {
                                out_println!(
                                    "  {:<32} (JSON: {} = {})",
                                    e.cli_flag,
                                    e.field,
                                    e.value
                                );
                            }
                        }
                    }
                    if !quiet {
                        out_println!("CLI flags:   {equiv_cmd}");
                    }
                }
                return Ok(());
            }
        }
        if let Some(recipe) = presets::find_chimera_recipe(query) {
            if json_output {
                out_println!("{}", format_recipe_json_object(&recipe, "", true));
            } else if cards {
                print_recipe_card(&recipe);
            } else {
                let entries = collect_non_default_entries(&recipe.params, Some(&recipe.chimera));
                let equiv_cmd = recipe_equivalent_command(&recipe, &entries);
                out_println!("Chimera Recipe: {} ({})", recipe.name, recipe.slug);
                if !quiet {
                    out_println!(
                        "Demo pair:      {} x {}",
                        recipe.recommended_host_demo,
                        recipe.recommended_donor_demo
                    );
                    out_println!("Description:    {}", recipe.description);
                }
                if full {
                    out_println!("All parameters:");
                    out_println!(
                        "  chimera.alignment               = {}",
                        alignment_slug(recipe.chimera.alignment)
                    );
                    out_println!(
                        "  chimera.body_from_donor         = {}",
                        fmt_json_f64(recipe.chimera.body_from_donor)
                    );
                    out_println!(
                        "  chimera.drift_from_donor        = {}",
                        fmt_json_f64(recipe.chimera.drift_from_donor)
                    );
                    out_println!(
                        "  chimera.transients_from_donor   = {}",
                        fmt_json_f64(recipe.chimera.transients_from_donor)
                    );
                    out_println!(
                        "  chimera.dust_from_donor         = {}",
                        fmt_json_f64(recipe.chimera.dust_from_donor)
                    );
                    print_full_sculpt_params(&recipe.params);
                } else {
                    if !quiet {
                        out_println!("Non-default parameters:");
                    }
                    for e in &entries {
                        out_println!("  {:<32} (JSON: {} = {})", e.cli_flag, e.field, e.value);
                    }
                }
                if !quiet {
                    out_println!("CLI flags:      {equiv_cmd}");
                }
            }
            return Ok(());
        } else if recipes_only {
            return Err(unknown_recipe_error(query));
        } else {
            return Err(unknown_preset_or_recipe_error(query));
        }
    }

    if json_output {
        if recipes_only {
            out_println!("{}", build_recipes_json());
        } else {
            out_println!("{}", build_presets_json());
        }
    } else if cards {
        if recipes_only {
            print_recipes_cards(quiet);
        } else {
            print_presets_cards(quiet, show_all);
        }
    } else if full {
        if recipes_only {
            print_recipes_full_table(quiet);
        } else {
            print_presets_full_table(quiet);
            if show_all {
                out_println!();
                print_recipes_full_table(quiet);
            } else if !quiet {
                out_println!();
                out_print!("{}", format_recipes_summary());
            }
        }
    } else if quiet {
        if recipes_only {
            for r in presets::builtin_chimera_recipes() {
                out_println!("{}", r.slug);
            }
        } else if show_all {
            for p in presets::builtin_presets() {
                out_println!("preset\t{}", p.slug);
            }
            for r in presets::builtin_chimera_recipes() {
                out_println!("recipe\t{}", r.slug);
            }
        } else {
            for p in presets::builtin_presets() {
                out_println!("{}", p.slug);
            }
        }
    } else if recipes_only {
        out_print!("{}", format_recipes_summary());
    } else {
        out_print!("{}", format_presets_summary());
        out_println!();
        out_print!("{}", format_recipes_summary());
        out_println!();
        out_print!("{}", format_ranges_table());
    }
    Ok(())
}

fn cmd_stems(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &[
        "-h",
        "--help",
        "--out-dir",
        "-r",
        "--recursive",
        "--stem-prefix",
        "--prefix",
        "--suffix",
        "--continue-on-error",
        "--preset",
        "--params-json",
        "--write-patch",
        "--layers",
        "--only-body",
        "--only-hits",
        "--only-dust",
        "--solo",
        "--mute",
        "--fft-size",
        "--save-ir",
        "--load-ir",
        "--bit-depth",
        "--max-seconds",
        "--mutate",
        "--mutate-all",
        "--seed",
        "--pitch-erb",
        "--pitch-semitones",
        "--dispersion",
        "--time-stretch",
        "--tone-tilt",
        "--micro-drift",
        "--drift",
        "--punch",
        "--tonal-mix",
        "--dust-mix",
        "--sub-lock",
        "--blend-clash",
        "--squeeze",
        "--squeeze-ratio",
        "--warmth",
        "--asymmetry",
        "--warmth-bias",
        "--fracture",
        "--duck",
        "--duck-release-ms",
        "--shimmer",
        "--body-fx",
        "--tonal-nl",
        "--bypass-body-fx",
        "--no-bypass-body-fx",
        "--hits-fx",
        "--transient-nl",
        "--preserve-transients",
        "--bypass-hits-fx",
        "--no-bypass-hits-fx",
        "--preserve-transient-crest",
        "--bypass-hits-squeeze",
        "--no-bypass-hits-squeeze",
        "--no-preserve-transient-crest",
        "--no-preserve-transients",
        "--dust-fx",
        "--dust-nl",
        "--bypass-dust-fx",
        "--no-bypass-dust-fx",
        "--duck-dust",
        "--body-squeeze",
        "--hits-squeeze",
        "--dust-squeeze",
        "--body-warmth",
        "--hits-warmth",
        "--dust-warmth",
        "--dissonance",
        "--grit",
        "--roughness",
        "--sub-clean-cutoff",
        "--sub-clean",
        "--sub-mono",
        "--missing-fund",
        "--output-gain-db",
        "--bypass-ceiling",
        "--extreme",
        "--json",
        "-q",
        "--quiet",
    ];
    let mut inputs: Vec<String> = Vec::new();
    let mut out_dir: Option<PathBuf> = None;
    let mut recursive = false;
    let mut stem_prefix: Option<String> = None;
    let mut prefix = String::new();
    let mut suffix = String::new();
    let mut continue_on_error = false;
    let mut preset_name: Option<String> = None;
    let mut params_json_spec: Option<String> = None;
    let mut write_patch_target_opt: Option<OutputTarget> = None;
    let mut solo_mute = SoloMuteSelection::default();
    let mut fft_size: usize = 2048;
    let mut save_ir_path: Option<PathBuf> = None;
    let mut load_ir_path: Option<PathBuf> = None;
    let mut bit_depth = ExportBitDepth::Pcm24;
    let mut bit_depth_explicit = false;
    let mut max_seconds: Option<f64> = None;
    let mut mutate_amount: Option<f64> = None;
    let mut mutate_all = false;
    let mut explicit_seed: Option<u64> = None;
    let mut json_output = false;
    let mut quiet = false;
    let mut overrides = SculptOverrides::default();
    let mut end_of_options = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if !end_of_options && arg == "--" {
            end_of_options = true;
            i += 1;
            continue;
        }
        if !end_of_options && overrides.try_parse_flag(arg, args, &mut i, true)? {
            i += 1;
            continue;
        }
        if !end_of_options && arg.starts_with('-') && arg != "-" {
            match arg {
                "-h" | "--help" => return print_subcommand_help("stems"),
                "--out-dir" => {
                    let raw = next_value(args, &mut i, arg)?;
                    out_dir = Some(validate_output_path(&raw, arg)?);
                }
                "-r" | "--recursive" => recursive = true,
                "--stem-prefix" => stem_prefix = Some(next_value(args, &mut i, arg)?),
                "--prefix" => {
                    let raw = next_value(args, &mut i, arg)?;
                    prefix = sanitize_affix(&raw, arg)?;
                }
                "--suffix" => {
                    let raw = next_value(args, &mut i, arg)?;
                    suffix = sanitize_affix(&raw, arg)?;
                }
                "--continue-on-error" => continue_on_error = true,
                "--preset" => preset_name = Some(next_value(args, &mut i, arg)?),
                "--params-json" => params_json_spec = Some(next_value(args, &mut i, arg)?),
                "--write-patch" => {
                    let raw = next_value(args, &mut i, arg)?;
                    write_patch_target_opt = if raw.trim() == "-" {
                        Some(OutputTarget::Stdout)
                    } else {
                        Some(OutputTarget::File(validate_output_path(&raw, arg)?))
                    };
                }
                "--layers" => {
                    let val = next_value(args, &mut i, arg)?;
                    solo_mute.parse_layers(&val)?;
                }
                "--only-body" => solo_mute.solo_tonal = true,
                "--only-hits" => solo_mute.solo_transients = true,
                "--only-dust" => solo_mute.solo_dust = true,
                "--solo" => {
                    let val = next_value(args, &mut i, arg)?;
                    solo_mute.parse_solo(&val)?;
                }
                "--mute" => {
                    let val = next_value(args, &mut i, arg)?;
                    solo_mute.parse_mute(&val)?;
                }
                "--fft-size" => fft_size = parse_fft_size_arg(args, &mut i, arg)?,
                "--save-ir" => {
                    let raw = next_value(args, &mut i, arg)?;
                    save_ir_path = Some(validate_output_path(&raw, arg)?);
                }
                "--load-ir" => {
                    let raw = next_value(args, &mut i, arg)?;
                    load_ir_path = Some(validate_output_path(&raw, arg)?);
                }
                "--bit-depth" => {
                    let val = next_value(args, &mut i, arg)?;
                    bit_depth = parse_bit_depth(&val)?;
                    bit_depth_explicit = true;
                }
                "--max-seconds" => {
                    max_seconds = Some(parse_nonnegative_f64_arg(args, &mut i, arg)?);
                }
                "--mutate" => mutate_amount = Some(parse_unit_f64_arg(args, &mut i, arg)?),
                "--mutate-all" => mutate_all = true,
                "--seed" => explicit_seed = Some(parse_u64_arg(args, &mut i, arg)?),
                "--json" => json_output = true,
                "-q" | "--quiet" => quiet = true,
                flag => {
                    return Err(unknown_flag_error(flag, "stems", VALID_FLAGS));
                }
            }
        } else {
            inputs.push(arg.to_string());
        }
        i += 1;
    }

    let out_dir = out_dir.ok_or_else(|| {
        CliError::usage(
            "stems requires --out-dir <dir>",
            Some("example: sacredwaves stems demo:corner1 --out-dir exports/stems".to_string()),
        )
    })?;
    let (expanded_inputs, batch_warnings) = if let Some(ref ir) = load_ir_path {
        if !inputs.is_empty() {
            return Err(CliError::usage(
                format!(
                    "cannot pass positional input(s) together with --load-ir '{}'",
                    ir.display()
                ),
                None,
            ));
        }
        (Vec::new(), Vec::new())
    } else if inputs.is_empty() {
        return Err(CliError::usage(
            "stems requires <input_path> (or --load-ir <file>)",
            Some("run 'sacredwaves stems --help' for usage".to_string()),
        ));
    } else {
        let batch = expand_batch_inputs(&inputs, recursive)?;
        (batch.items, batch.warnings)
    };
    if expanded_inputs.len() > 1 && save_ir_path.is_some() {
        return Err(CliError::usage(
            "--save-ir is only supported for a single input",
            None,
        ));
    }
    if expanded_inputs.len() > 1 && stem_prefix.is_some() {
        return Err(CliError::usage(
            "--stem-prefix is only supported for a single input",
            None,
        ));
    }
    let stdin_audio_count = expanded_inputs
        .iter()
        .filter(|item| item.input.trim() == "-")
        .count();
    if stdin_audio_count > 1 {
        return Err(CliError::usage(
            "only one audio input can read from stdin ('-')",
            None,
        ));
    }
    if stdin_audio_count > 0 && params_json_spec.as_deref() == Some("-") {
        return Err(CliError::usage(
            "cannot read both audio input and --params-json from stdin ('-')",
            None,
        ));
    }
    if json_output && matches!(write_patch_target_opt, Some(OutputTarget::Stdout)) {
        return Err(CliError::usage(
            "cannot combine --write-patch - with --json on stdout",
            None,
        ));
    }

    let mut params = SculptParams::default();
    let mut resolved_preset_slug: Option<String> = None;
    if let Some(ref name) = preset_name {
        let spec = presets::find_preset(name).ok_or_else(|| unknown_preset_error(name))?;
        resolved_preset_slug = Some(spec.slug.to_string());
        params = spec.params;
    }
    let mut json_mask: Option<LayerMask> = None;
    let mut patch_warnings: Vec<String> = Vec::new();
    if let Some(ref json_spec) = params_json_spec {
        let raw = read_patch_json_raw(json_spec)?;
        if let Ok(Some(mode)) = presets::parse_patch_mode(&raw) {
            if mode.trim().eq_ignore_ascii_case("chimera") {
                return Err(CliError::usage(
                    "JSON patch specifies \"mode\": \"chimera\"",
                    Some(
                        "use 'sacredwaves chimera <host> <donor> --export-stems --params-json <patch.json>' for mode='chimera' patches"
                            .to_string(),
                    ),
                ));
            }
        }
        let merged = merge_patch_json_str(&params, None, &raw, json_spec)?;
        if merged.chimera.is_some() {
            return Err(CliError::usage(
                "JSON patch specifies Chimera graft/recipe settings",
                Some(
                    "use 'sacredwaves chimera <host> <donor> --export-stems --params-json <patch.json>' for Chimera patches"
                        .to_string(),
                ),
            ));
        }
        params = merged.params;
        json_mask = merged.mask;
        patch_warnings = merged.warnings;
        let mut check_params = params.clone();
        check_params.extreme_physics |= overrides.extreme;
        patch_warnings.extend(presets::collect_json_range_clamp_warnings(
            &check_params,
            None,
        ));
    }
    overrides.apply_to(&mut params);
    let selection = solo_mute.resolve(json_mask);

    let mut warnings = batch_warnings;
    warnings.extend(patch_warnings);
    warnings.extend(overrides.collect_range_warnings(params.extreme_physics));
    warnings.extend(overrides.collect_bypass_conflict_warnings());
    if selection.tonal && params.macros.tonal_mix <= 1e-12 {
        warnings.push(
            "active preset/mix zeroes out stem 'body' (tonal_mix=0); use --solo instead of an isolation preset to isolate stems without muting others"
                .to_string(),
        );
    }
    if selection.transients && params.macros.hit_punch <= 1e-12 {
        warnings.push(
            "active preset/mix zeroes out stem 'hits' (hit_punch=0); use --solo instead of an isolation preset to isolate stems without muting others"
                .to_string(),
        );
    }
    if selection.dust && params.macros.dust_mix <= 1e-12 {
        warnings.push(
            "active preset/mix zeroes out stem 'dust' (dust_mix=0); use --solo instead of an isolation preset to isolate stems without muting others"
                .to_string(),
        );
    }
    for w in &warnings {
        emit_cli_warning(w, quiet, json_output);
    }

    presets::clamp_sculpt_params(&mut params);
    let active_mutation_seed = if let Some(amt) = mutate_amount {
        if amt > 0.0 {
            let effective_seed = explicit_seed.unwrap_or_else(generate_mutation_seed);
            apply_mutation(&mut params, None, amt, effective_seed, mutate_all);
            presets::clamp_sculpt_params(&mut params);
            emit_cli_note(
                &format!(
                    "Mutated (seed: {effective_seed} — pass --seed {effective_seed} to replay)"
                ),
                quiet,
            );
            Some(effective_seed)
        } else {
            None
        }
    } else {
        None
    };

    for w in sacredwaves_core::collect_sculpt_warnings(&params) {
        let msg = w.to_string();
        if !warnings.contains(&msg) {
            emit_cli_warning(&msg, quiet, json_output);
            warnings.push(msg);
        }
    }

    maybe_auto_promote_float32(
        params.bypass_ceiling,
        &mut bit_depth,
        bit_depth_explicit,
        quiet,
        json_output,
        &mut warnings,
    );

    if let Some(ref patch_target) = write_patch_target_opt {
        write_patch_target(
            patch_target,
            &params,
            None,
            None,
            resolved_preset_slug.as_deref(),
            selection,
        )?;
    }

    let decomposer = DefaultMorphologyDecomposer::with_fft_size(fft_size);
    let operator = UnifiedAnatomyOperator::new();
    let synthesizer = PhaseCoherentSynthesizer::new();

    let job_sources: Vec<(String, Option<PathBuf>, PathBuf, String)> =
        if let Some(ref ir_path) = load_ir_path {
            let stem = sanitize_filename_stem(&ir_path.to_string_lossy());
            vec![(
                ir_path.to_string_lossy().to_string(),
                Some(ir_path.clone()),
                PathBuf::new(),
                stem,
            )]
        } else {
            let mut seen_stems: std::collections::HashMap<(PathBuf, String), usize> =
                std::collections::HashMap::new();
            expanded_inputs
                .iter()
                .map(|item| {
                    let base = sanitize_filename_stem(&item.input);
                    let count = seen_stems
                        .entry((item.rel_dir.clone(), base.clone()))
                        .or_insert(0);
                    *count += 1;
                    let unique_stem = if *count == 1 {
                        base
                    } else {
                        format!("{base}_{}", *count)
                    };
                    (item.input.clone(), None, item.rel_dir.clone(), unique_stem)
                })
                .collect()
        };

    struct StemsJobResult {
        input_label: String,
        elapsed_ms: u128,
        stems: Vec<StemRenderInfo>,
    }

    let mut all_jobs = Vec::with_capacity(job_sources.len());
    let mut batch_errors: Vec<(String, String)> = Vec::new();
    for (raw_in, ir_opt, rel_dir, unique_stem) in &job_sources {
        let in_label = if let Some(ir_path) = ir_opt {
            ir_path.to_string_lossy().to_string()
        } else {
            display_input_label(raw_in)
        };
        let job_res: Result<StemsJobResult, CliError> = (|| {
            let t0 = Instant::now();
            let anatomy = if let Some(ir_path) = ir_opt {
                load_anatomy_ir(ir_path)?
            } else {
                let audio = load_audio_input(raw_in)?;
                let audio = trim_audio(audio, max_seconds)?;
                let anat = decomposer
                    .decompose(&audio)
                    .map_err(|e| CliError::runtime(format!("decomposition failed: {e}"), None))?;
                if let Some(ref save_ir) = save_ir_path {
                    save_anatomy_ir(save_ir, &anat)?;
                }
                anat
            };

            let sculpted = operator.apply(&anatomy, &params);
            let stem_base = if job_sources.len() == 1 {
                let base = stem_prefix
                    .as_deref()
                    .map(sanitize_filename_stem)
                    .unwrap_or_else(|| unique_stem.clone());
                format!("{prefix}{base}{suffix}")
            } else {
                format!("{prefix}{unique_stem}{suffix}")
            };
            let target_out_dir = if rel_dir.as_os_str().is_empty() {
                out_dir.clone()
            } else {
                out_dir.join(rel_dir)
            };
            let stems = export_selected_stems(
                &synthesizer,
                &sculpted,
                &params,
                &target_out_dir,
                &stem_base,
                bit_depth,
                selection,
            )?;
            let elapsed_ms = t0.elapsed().as_millis();
            Ok(StemsJobResult {
                input_label: in_label.clone(),
                elapsed_ms,
                stems,
            })
        })();

        match job_res {
            Ok(job) => {
                for st in &job.stems {
                    if let Some(clip_warn) = check_clipping_warning(
                        bit_depth,
                        bit_depth_explicit,
                        st.metrics.clipped_samples,
                    ) {
                        emit_cli_warning(&clip_warn, quiet, json_output);
                        warnings.push(clip_warn);
                    }
                }
                all_jobs.push(job);
            }
            Err(err) if continue_on_error => {
                let msg = err.message;
                emit_cli_warning(&format!("skipping '{in_label}': {msg}"), quiet, json_output);
                warnings.push(format!("skipped '{in_label}': {msg}"));
                batch_errors.push((in_label, msg));
            }
            Err(err) => return Err(err),
        }
    }

    if all_jobs.is_empty() && !batch_errors.is_empty() {
        return Err(CliError::runtime(
            format!("all {} batch stems inputs failed", batch_errors.len()),
            None,
        ));
    }

    let format_stems_array = |stems: &[StemRenderInfo], indent: &str| -> String {
        let mut arr = String::from("[\n");
        for (idx, st) in stems.iter().enumerate() {
            let comma = if idx + 1 < stems.len() { "," } else { "" };
            arr.push_str(&format!(
                "{indent}  {{\n{indent}    \"layer\": {},\n{indent}    \"output_path\": {},\n{indent}    \"duration_sec\": {},\n{indent}    \"rms\": {},\n{indent}    \"peak\": {},\n{indent}    \"rms_dbfs\": {},\n{indent}    \"peak_dbfs\": {},\n{indent}    \"pre_ceiling_peak_dbfs\": {},\n{indent}    \"crest_factor_db\": {},\n{indent}    \"clipped_samples\": {},\n{indent}    \"ceiling_samples\": {},\n{indent}    \"limited_samples\": {},\n{indent}    \"over_0dbfs_samples\": {},\n{indent}    \"per_channel\": {}\n{indent}  }}{}\n",
                json_str(st.layer),
                json_str(&st.output_path),
                fmt_json_f64(st.metrics.duration_sec),
                fmt_json_f64(st.metrics.rms),
                fmt_json_f64(st.metrics.peak),
                fmt_json_f64(st.metrics.rms_dbfs),
                fmt_json_f64(st.metrics.peak_dbfs),
                fmt_json_f64(st.pre_ceiling_peak_dbfs),
                fmt_json_f64(st.metrics.crest_factor_db),
                st.metrics.clipped_samples,
                st.ceiling_samples,
                st.limited_samples,
                st.over_0dbfs_samples,
                format_per_channel_json(&st.metrics.per_channel, &format!("{indent}    ")),
                comma
            ));
        }
        arr.push_str(&format!("{indent}]"));
        arr
    };

    if matches!(write_patch_target_opt, Some(OutputTarget::Stdout)) {
        return Ok(());
    }

    let warnings_refs: Vec<&str> = warnings.iter().map(|s| s.as_str()).collect();
    let warnings_json = format_json_str_array(&warnings_refs);
    let mutation_seed_json = active_mutation_seed
        .map(|s| format!("\n  \"mutation_seed\": {s},"))
        .unwrap_or_default();

    if json_output {
        let preset_json = resolved_preset_slug
            .as_deref()
            .map(json_str)
            .unwrap_or_else(|| "null".to_string());
        if all_jobs.len() == 1 && batch_errors.is_empty() {
            let job = &all_jobs[0];
            out_println!(
                "{{\n  \"schema_version\": 1,\n  \"input_path\": {},\n  \"out_dir\": {},\n  \"bit_depth\": {},\n  \"preset\": {},{}\n  \"render_ms\": {},\n  \"layer_mask\": {},\n  \"warnings\": [{}],\n  \"params\": {},\n  \"stems\": {}\n}}",
                json_str(&job.input_label),
                json_str(&out_dir.to_string_lossy()),
                json_str(bit_depth_label(bit_depth)),
                preset_json,
                mutation_seed_json,
                job.elapsed_ms,
                format_layer_mask_json(selection),
                warnings_json,
                presets::format_canonical_sculpt_params_json(&params),
                format_stems_array(&job.stems, "  ")
            );
        } else {
            let mut items = String::from("[\n");
            for (idx, job) in all_jobs.iter().enumerate() {
                let comma = if idx + 1 < all_jobs.len() { "," } else { "" };
                items.push_str(&format!(
                    "    {{\n      \"input_path\": {},\n      \"render_ms\": {},\n      \"stems\": {}\n    }}{}\n",
                    json_str(&job.input_label),
                    job.elapsed_ms,
                    format_stems_array(&job.stems, "      "),
                    comma
                ));
            }
            items.push_str("  ]");
            let mut err_arr = String::from("[");
            for (idx, (inp, msg)) in batch_errors.iter().enumerate() {
                if idx > 0 {
                    err_arr.push_str(", ");
                }
                err_arr.push_str(&format!(
                    "{{\"input_path\": {}, \"error\": {}}}",
                    json_str(inp),
                    json_str(msg)
                ));
            }
            err_arr.push(']');
            out_println!(
                "{{\n  \"schema_version\": 1,\n  \"out_dir\": {},\n  \"bit_depth\": {},\n  \"preset\": {},{}\n  \"count\": {},\n  \"failed_count\": {},\n  \"layer_mask\": {},\n  \"warnings\": [{}],\n  \"errors\": {},\n  \"params\": {},\n  \"items\": {}\n}}",
                json_str(&out_dir.to_string_lossy()),
                json_str(bit_depth_label(bit_depth)),
                preset_json,
                mutation_seed_json,
                all_jobs.len(),
                batch_errors.len(),
                format_layer_mask_json(selection),
                warnings_json,
                err_arr,
                presets::format_canonical_sculpt_params_json(&params),
                items
            );
        }
    } else if !quiet {
        for job in all_jobs {
            out_println!(
                "Exported {} stem(s) for '{}' ({}, {} ms):",
                job.stems.len(),
                job.input_label,
                bit_depth_label(bit_depth),
                job.elapsed_ms
            );
            for st in job.stems {
                out_println!(
                    "  [{}] {} ({:.3} s, RMS {:.2} dBFS, Peak {:.2} dBFS, Crest {:.2} dB)",
                    st.layer,
                    st.output_path,
                    st.metrics.duration_sec,
                    st.metrics.rms_dbfs,
                    st.metrics.peak_dbfs,
                    st.metrics.crest_factor_db
                );
            }
        }
    }

    Ok(())
}

fn cmd_demo(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &[
        "-h",
        "--help",
        "--out",
        "--out-dir",
        "--bit-depth",
        "--json",
        "-q",
        "--quiet",
    ];
    let mut out_dir = PathBuf::from("exports/demo_showcase");
    let mut bit_depth = ExportBitDepth::Pcm24;
    let mut json_output = false;
    let mut quiet = false;
    let mut end_of_options = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if !end_of_options && arg == "--" {
            end_of_options = true;
            i += 1;
            continue;
        }
        if !end_of_options && arg.starts_with('-') && arg != "-" {
            match arg {
                "-h" | "--help" => return print_subcommand_help("demo"),
                "--out" | "--out-dir" => {
                    let raw = next_value(args, &mut i, arg)?;
                    out_dir = validate_output_path(&raw, arg)?;
                }
                "--bit-depth" => {
                    let val = next_value(args, &mut i, arg)?;
                    bit_depth = parse_bit_depth(&val)?;
                }
                "--json" => json_output = true,
                "-q" | "--quiet" => quiet = true,
                flag => {
                    return Err(unknown_flag_error(flag, "demo", VALID_FLAGS));
                }
            }
        } else {
            return Err(CliError::usage(
                format!("unexpected positional argument '{arg}' for 'demo'"),
                Some(
                    "usage: sacredwaves demo [--out <dir>] [--bit-depth 16|24|32|32f] [--json]"
                        .to_string(),
                ),
            ));
        }
        i += 1;
    }

    fs::create_dir_all(&out_dir).map_err(|e| {
        CliError::runtime(
            format!("failed to create demo dir '{}': {e}", out_dir.display()),
            None,
        )
    })?;

    if !quiet && !json_output && io::stderr().is_terminal() {
        eprintln!(
            "Rendering 5 built-in demo showcase files to '{}'...",
            out_dir.display()
        );
    }

    let t_total = Instant::now();
    let decomposer = DefaultMorphologyDecomposer::new();
    let operator = UnifiedAnatomyOperator::new();
    let composer = DefaultChimeraComposer::new();
    let synthesizer = PhaseCoherentSynthesizer::new();

    let (c1_res, c2_res) = thread::scope(|s| {
        let h1 = s.spawn(|| -> Result<SoundAnatomy, CliError> {
            let audio =
                demo_fixtures::load_demo_corner("demo:corner1_percussive").map_err(|e| {
                    CliError::runtime(format!("failed to load demo corner 1: {e}"), None)
                })?;
            decomposer.decompose(&audio).map_err(|e| {
                CliError::runtime(format!("demo corner 1 decompose failed: {e}"), None)
            })
        });
        let h2 = s.spawn(|| -> Result<SoundAnatomy, CliError> {
            let audio =
                demo_fixtures::load_demo_corner("demo:corner2_polyphonic").map_err(|e| {
                    CliError::runtime(format!("failed to load demo corner 2: {e}"), None)
                })?;
            decomposer.decompose(&audio).map_err(|e| {
                CliError::runtime(format!("demo corner 2 decompose failed: {e}"), None)
            })
        });
        (
            h1.join()
                .unwrap_or_else(|_| Err(CliError::runtime("demo corner 1 worker panicked", None))),
            h2.join()
                .unwrap_or_else(|_| Err(CliError::runtime("demo corner 2 worker panicked", None))),
        )
    });
    let c1_anat = c1_res?;
    let c2_anat = c2_res?;

    let single_jobs: [(&str, &str, &str, &SoundAnatomy, &str); 4] = [
        (
            "01_demo1_original.wav",
            "demo:corner1_percussive",
            "01_unedited_rebuild",
            &c1_anat,
            "01_unedited_rebuild",
        ),
        (
            "02_demo2_glass_bell.wav",
            "demo:corner2_polyphonic",
            "02_inharmonic_glass_bell",
            &c2_anat,
            "02_inharmonic_glass_bell",
        ),
        (
            "03_demo1_squeeze_warmth.wav",
            "demo:corner1_percussive",
            "03_per_layer_squeeze_warmth",
            &c1_anat,
            "03_per_layer_squeeze_warmth",
        ),
        (
            "04_demo2_lofi_cassette.wav",
            "demo:corner2_polyphonic",
            "09_dusty_lofi_cassette",
            &c2_anat,
            "09_dusty_lofi_cassette",
        ),
    ];

    let out_dir_ref = &out_dir;
    let c1_ref = &c1_anat;
    let c2_ref = &c2_anat;
    let op_ref = &operator;
    let comp_ref = &composer;
    let syn_ref = &synthesizer;

    let renders: Vec<DemoRenderInfo> = thread::scope(|s| {
        let mut handles = Vec::with_capacity(5);
        for &(filename, source, preset_label, anat, preset_slug) in &single_jobs {
            handles.push(s.spawn(move || -> Result<DemoRenderInfo, CliError> {
                let spec = presets::find_preset(preset_slug).ok_or_else(|| {
                    CliError::runtime(format!("missing built-in preset '{preset_slug}'"), None)
                })?;
                let t0 = Instant::now();
                let sculpted = op_ref.apply(anat, &spec.params);
                let res = syn_ref
                    .synthesize_with_stats_with_options(
                        &sculpted,
                        spec.params.macros.time_stretch,
                        SynthesisOptions {
                            output_gain_db: spec.params.output_gain_db,
                            bypass_ceiling: spec.params.bypass_ceiling,
                            mask: LayerMask::default(),
                            sub_clean: SubCleanLock {
                                cutoff_hz: spec.params.psycho.sub_clean_cutoff_hz,
                                strength: spec.params.effective_sub_lock(),
                            },
                        },
                        None,
                    )
                    .ok_or_else(|| CliError::runtime("demo synthesis failed unexpectedly", None))?;
                let render_ms = t0.elapsed().as_millis();

                let out_wav = out_dir_ref.join(filename);
                audio_io::save_wav(&out_wav, &res.audio, bit_depth).map_err(|e| {
                    CliError::runtime(
                        format!("failed to write '{}': {e}", out_wav.display()),
                        None,
                    )
                })?;
                let metrics = compute_audio_metrics(&res.audio);
                Ok(DemoRenderInfo {
                    name: filename,
                    source,
                    preset: preset_label,
                    output_path: out_wav.to_string_lossy().to_string(),
                    metrics,
                    ceiling_samples: res.ceiling_samples,
                    limited_samples: res.limited_samples,
                    over_0dbfs_samples: res.over_0dbfs_samples,
                    pre_ceiling_peak_dbfs: amp_to_dbfs(res.pre_ceiling_peak),
                    layer_percentages: compute_layer_percentages(res.layer_energies),
                    render_ms,
                })
            }));
        }

        handles.push(s.spawn(move || -> Result<DemoRenderInfo, CliError> {
            let recipe = presets::find_chimera_recipe("body_x_drum_hits").ok_or_else(|| {
                CliError::runtime("missing built-in chimera recipe 'body_x_drum_hits'", None)
            })?;
            let t0 = Instant::now();
            let composed = comp_ref
                .compose(c2_ref, c1_ref, &recipe.chimera)
                .map_err(|e| {
                    CliError::runtime(format!("demo chimera compose failed: {e}"), None)
                })?;
            let sculpted = op_ref.apply(&composed, &recipe.params);
            let res = syn_ref
                .synthesize_with_stats_with_options(
                    &sculpted,
                    recipe.params.macros.time_stretch,
                    SynthesisOptions {
                        output_gain_db: recipe.params.output_gain_db,
                        bypass_ceiling: recipe.params.bypass_ceiling,
                        mask: LayerMask::default(),
                        sub_clean: SubCleanLock {
                            cutoff_hz: recipe.params.psycho.sub_clean_cutoff_hz,
                            strength: recipe.params.effective_sub_lock(),
                        },
                    },
                    None,
                )
                .ok_or_else(|| {
                    CliError::runtime("demo chimera synthesis failed unexpectedly", None)
                })?;
            let render_ms = t0.elapsed().as_millis();

            let filename = "05_chimera_body_x_drum_hits.wav";
            let out_wav = out_dir_ref.join(filename);
            audio_io::save_wav(&out_wav, &res.audio, bit_depth).map_err(|e| {
                CliError::runtime(
                    format!("failed to write '{}': {e}", out_wav.display()),
                    None,
                )
            })?;
            let metrics = compute_audio_metrics(&res.audio);
            Ok(DemoRenderInfo {
                name: filename,
                source: "demo:corner2_polyphonic x demo:corner1_percussive",
                preset: "body_x_drum_hits",
                output_path: out_wav.to_string_lossy().to_string(),
                metrics,
                ceiling_samples: res.ceiling_samples,
                limited_samples: res.limited_samples,
                over_0dbfs_samples: res.over_0dbfs_samples,
                pre_ceiling_peak_dbfs: amp_to_dbfs(res.pre_ceiling_peak),
                layer_percentages: compute_layer_percentages(res.layer_energies),
                render_ms,
            })
        }));

        let mut out = Vec::with_capacity(5);
        for h in handles {
            let info = h
                .join()
                .unwrap_or_else(|_| Err(CliError::runtime("demo render worker panicked", None)))?;
            out.push(info);
        }
        Ok::<Vec<DemoRenderInfo>, CliError>(out)
    })?;

    let total_ms = t_total.elapsed().as_millis();
    if json_output {
        let mut renders_arr = String::from("[\n");
        for (idx, r) in renders.iter().enumerate() {
            let comma = if idx + 1 < renders.len() { "," } else { "" };
            renders_arr.push_str(&format!(
                "    {{\n      \"name\": {},\n      \"source\": {},\n      \"preset\": {},\n      \"output_path\": {},\n      \"duration_sec\": {},\n      \"rms\": {},\n      \"peak\": {},\n      \"rms_dbfs\": {},\n      \"peak_dbfs\": {},\n      \"pre_ceiling_peak_dbfs\": {},\n      \"crest_factor_db\": {},\n      \"ceiling_samples\": {},\n      \"limited_samples\": {},\n      \"over_0dbfs_samples\": {},\n      \"layer_percentages\": [{}],\n      \"render_ms\": {}\n    }}{}\n",
                json_str(r.name),
                json_str(r.source),
                json_str(r.preset),
                json_str(&r.output_path),
                fmt_json_f64(r.metrics.duration_sec),
                fmt_json_f64(r.metrics.rms),
                fmt_json_f64(r.metrics.peak),
                fmt_json_f64(r.metrics.rms_dbfs),
                fmt_json_f64(r.metrics.peak_dbfs),
                fmt_json_f64(r.pre_ceiling_peak_dbfs),
                fmt_json_f64(r.metrics.crest_factor_db),
                r.ceiling_samples,
                r.limited_samples,
                r.over_0dbfs_samples,
                format_json_f64_array(&r.layer_percentages),
                r.render_ms,
                comma
            ));
        }
        renders_arr.push_str("  ]");
        out_println!(
            "{{\n  \"schema_version\": 1,\n  \"out_dir\": {},\n  \"bit_depth\": {},\n  \"total_ms\": {},\n  \"render_count\": {},\n  \"renders\": {}\n}}",
            json_str(&out_dir.to_string_lossy()),
            json_str(bit_depth_label(bit_depth)),
            total_ms,
            renders.len(),
            renders_arr
        );
    } else if !quiet {
        out_println!(
            "Demo showcase complete ({} files in {} ms -> '{}', {}):",
            renders.len(),
            total_ms,
            out_dir.display(),
            bit_depth_label(bit_depth)
        );
        for r in renders {
            out_println!(
                "  {} ({:.2} s, RMS {:.2} dBFS, Peak {:.2} dBFS [pre-ceil {:.2} dBFS], Crest {:.2} dB, over0={}, layers Body {:.1}%/Hits {:.1}%/Dust {:.1}%, {} ms)",
                r.output_path,
                r.metrics.duration_sec,
                r.metrics.rms_dbfs,
                r.metrics.peak_dbfs,
                r.pre_ceiling_peak_dbfs,
                r.metrics.crest_factor_db,
                r.over_0dbfs_samples,
                r.layer_percentages[0],
                r.layer_percentages[1],
                r.layer_percentages[2],
                r.render_ms
            );
        }
        out_println!();
        out_println!(
            "Tip: listen to '{}' in your player or launch the live slider workbench with: sacredwaves serve --open",
            out_dir.display()
        );
    }

    Ok(())
}

fn is_audio_file(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "wav" | "m4a" | "mp4" | "flac" | "aif" | "aiff" | "mp3" | "caf" | "ogg" | "opus" | "aac"
    )
}

/// Resolves the 4-corner benchmark inputs deterministically:
/// 1. When `synthetic` is true, returns built-in `demo:corner1..4`.
/// 2. Otherwise scans `fixtures_dir` (or `$SACREDWAVES_FIXTURES_DIR`), erroring with exit 2 if an
///    explicit directory is missing or contains zero supported audio files, matching portable corner
///    keywords (`corner1`/`percussive`/`drum`, `corner2`/`polyphonic`/`chord`,
///    `corner3`/`microtexture`/`granular`, `corner4`/`subbass`/`sub`), then filling remaining
///    slots from sorted audio files in that folder, and falling back per-corner to `demo:*`.
fn resolve_torture_fixtures(
    synthetic: bool,
    fixtures_dir: Option<&Path>,
) -> Result<Vec<ResolvedCorner>, CliError> {
    const CORNERS: [(&str, &str, &[&str]); 4] = [
        (
            "corner1_percussive",
            "demo:corner1_percussive",
            &["corner1", "percussive", "drum"],
        ),
        (
            "corner2_polyphonic",
            "demo:corner2_polyphonic",
            &["corner2", "polyphonic", "chord"],
        ),
        (
            "corner3_microtexture",
            "demo:corner3_microtexture",
            &["corner3", "microtexture", "granular"],
        ),
        (
            "corner4_subbass",
            "demo:corner4_subbass",
            &["corner4", "subbass", "sub"],
        ),
    ];

    if synthetic {
        return Ok(CORNERS
            .iter()
            .map(|(slug, fallback, _)| ResolvedCorner {
                slug,
                input_spec: (*fallback).to_string(),
            })
            .collect());
    }

    let dir_candidate: Option<(PathBuf, &'static str)> = fixtures_dir
        .map(|p| (p.to_path_buf(), "--fixtures-dir"))
        .or_else(|| {
            env::var("SACREDWAVES_FIXTURES_DIR")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(|s| (expand_tilde(&s), "SACREDWAVES_FIXTURES_DIR"))
        });

    let mut disk_files: Vec<(String, PathBuf)> = Vec::new();
    if let Some((ref dir, source_label)) = dir_candidate {
        if !dir.is_dir() {
            return Err(CliError::usage(
                format!(
                    "{source_label} directory '{}' does not exist or is not a directory",
                    dir.display()
                ),
                Some(
                    "pass a valid directory containing audio files or run with --synthetic"
                        .to_string(),
                ),
            ));
        }
        let entries = fs::read_dir(dir).map_err(|e| {
            CliError::usage(
                format!(
                    "cannot read {source_label} directory '{}': {e}",
                    dir.display()
                ),
                None,
            )
        })?;
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && is_audio_file(&p) {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    disk_files.push((name.to_ascii_lowercase(), p));
                }
            }
        }
        if disk_files.is_empty() {
            return Err(CliError::usage(
                format!(
                    "{source_label} directory '{}' contains zero supported audio files (.wav, .m4a, .mp4, .flac, .aif, .aiff, .mp3, .caf, .ogg, .opus, .aac)",
                    dir.display()
                ),
                Some("add supported audio files or run with --synthetic".to_string()),
            ));
        }
        disk_files.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    }

    let mut used = vec![false; disk_files.len()];
    let mut assigned: [Option<String>; 4] = [None, None, None, None];

    // Pass 1: match corner keywords deterministically.
    for (c_idx, (_, _, keywords)) in CORNERS.iter().enumerate() {
        for (f_idx, (lower_name, path)) in disk_files.iter().enumerate() {
            if !used[f_idx] && keywords.iter().any(|kw| lower_name.contains(kw)) {
                used[f_idx] = true;
                assigned[c_idx] = Some(path.to_string_lossy().to_string());
                break;
            }
        }
    }

    // Pass 2: fill any remaining corners from sorted unassigned files in dir.
    for slot in &mut assigned {
        if slot.is_none() {
            if let Some(f_idx) = used.iter().position(|&u| !u) {
                used[f_idx] = true;
                *slot = Some(disk_files[f_idx].1.to_string_lossy().to_string());
            }
        }
    }

    // Pass 3: fall back per-corner to built-in deterministic demo corners.
    Ok(CORNERS
        .iter()
        .enumerate()
        .map(|(idx, (slug, fallback, _))| ResolvedCorner {
            slug,
            input_spec: assigned[idx]
                .clone()
                .unwrap_or_else(|| (*fallback).to_string()),
        })
        .collect())
}

fn fixture_provenance(input_spec: &str) -> &'static str {
    if demo_fixtures::is_demo_uri(input_spec) {
        "synthetic"
    } else {
        "disk"
    }
}

fn cmd_torture_suite(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &[
        "-h",
        "--help",
        "--out",
        "--out-dir",
        "--bit-depth",
        "--fft-size",
        "--max-seconds",
        "--synthetic",
        "--fixtures-dir",
        "--json",
        "-q",
        "--quiet",
    ];
    let mut out_dir = PathBuf::from("exports/torture_suite");
    let mut bit_depth = ExportBitDepth::Pcm24;
    let mut fft_size: usize = 2048;
    let mut max_seconds = Some(12.0_f64);
    let mut synthetic = false;
    let mut fixtures_dir: Option<PathBuf> = None;
    let mut json_output = false;
    let mut quiet = false;
    let mut end_of_options = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if !end_of_options && arg == "--" {
            end_of_options = true;
            i += 1;
            continue;
        }
        if !end_of_options && arg.starts_with('-') && arg != "-" {
            match arg {
                "-h" | "--help" => return print_subcommand_help("torture-suite"),
                "--out" | "--out-dir" => {
                    let raw = next_value(args, &mut i, arg)?;
                    out_dir = validate_output_path(&raw, arg)?;
                }
                "--bit-depth" => {
                    let val = next_value(args, &mut i, arg)?;
                    bit_depth = parse_bit_depth(&val)?;
                }
                "--fft-size" => fft_size = parse_fft_size_arg(args, &mut i, arg)?,
                "--max-seconds" => {
                    let secs = parse_nonnegative_f64_arg(args, &mut i, arg)?;
                    max_seconds = if secs == 0.0 { None } else { Some(secs) };
                }
                "--synthetic" => synthetic = true,
                "--fixtures-dir" => {
                    let raw = next_value(args, &mut i, arg)?;
                    fixtures_dir = Some(expand_tilde(&raw));
                }
                "--json" => json_output = true,
                "-q" | "--quiet" => quiet = true,
                flag => {
                    return Err(unknown_flag_error(flag, "torture-suite", VALID_FLAGS));
                }
            }
        } else {
            return Err(CliError::usage(
                format!("unexpected positional argument '{arg}' for 'torture-suite'"),
                Some("run 'sacredwaves torture-suite --help' for usage".to_string()),
            ));
        }
        i += 1;
    }

    let corners = resolve_torture_fixtures(synthetic, fixtures_dir.as_deref())?;
    fs::create_dir_all(&out_dir).map_err(|e| {
        CliError::runtime(
            format!("failed to create output dir '{}': {e}", out_dir.display()),
            None,
        )
    })?;

    let decomposer = DefaultMorphologyDecomposer::with_fft_size(fft_size);
    let operator = UnifiedAnatomyOperator::new();
    let composer = DefaultChimeraComposer::new();
    let synthesizer = PhaseCoherentSynthesizer::new();

    let mut single_presets = Vec::with_capacity(TORTURE_PRESET_SLUGS.len());
    for &slug in TORTURE_PRESET_SLUGS {
        let spec = presets::find_preset(slug).ok_or_else(|| {
            CliError::runtime(
                format!("required torture-suite preset '{slug}' missing"),
                None,
            )
        })?;
        single_presets.push(spec);
    }

    let mut fixture_anatomies: Vec<(&'static str, &'static str, SoundAnatomy)> =
        Vec::with_capacity(corners.len());
    let mut manifest_fixtures = Vec::with_capacity(corners.len());
    let mut manifest_renders = Vec::new();

    for corner in &corners {
        let provenance = fixture_provenance(&corner.input_spec);
        let audio = audio_io::load_audio(&corner.input_spec).map_err(|e| {
            CliError::runtime(
                format!(
                    "failed to load fixture '{}' ({}): {e}",
                    corner.slug, corner.input_spec
                ),
                None,
            )
        })?;
        let audio = trim_audio(audio, max_seconds)?;
        let t_dec = Instant::now();
        let anatomy = decomposer.decompose(&audio).map_err(|e| {
            CliError::runtime(
                format!("failed to decompose fixture '{}': {e}", corner.slug),
                None,
            )
        })?;
        let decompose_ms = t_dec.elapsed().as_millis();

        let id_res = synthesizer
            .synthesize_with_stats(&anatomy, 1.0, 0.0, true, LayerMask::default(), None)
            .ok_or_else(|| CliError::runtime("fixture identity synthesis failed", None))?;
        let identity_null_db = compute_identity_null_db(&audio, &id_res.audio);
        let cap_res = synthesizer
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
            .ok_or_else(|| CliError::runtime("fixture capture synthesis failed", None))?;
        let tonal_plus_transient_capture_db = compute_identity_null_db(&audio, &cap_res.audio);

        let duration_sec = if anatomy.sample_rate > 0 {
            anatomy.total_samples as f64 / anatomy.sample_rate as f64
        } else {
            0.0
        };
        manifest_fixtures.push(ManifestFixture {
            slug: corner.slug.to_string(),
            path: corner.input_spec.clone(),
            provenance,
            sample_rate: anatomy.sample_rate,
            channels: anatomy.num_channels,
            duration_sec,
            transient_count: anatomy.transients.events.len(),
            partial_count: anatomy.tonal.tracks.len(),
            identity_null_db,
            tonal_plus_transient_capture_db,
            decompose_ms,
        });

        let corner_dir = out_dir.join(corner.slug);
        fs::create_dir_all(&corner_dir).map_err(|e| {
            CliError::runtime(
                format!(
                    "failed to create corner dir '{}': {e}",
                    corner_dir.display()
                ),
                None,
            )
        })?;

        for preset in &single_presets {
            let t0 = Instant::now();
            let sculpted = operator.apply(&anatomy, &preset.params);
            let t_syn = Instant::now();
            let res = synthesizer
                .synthesize_with_stats_with_options(
                    &sculpted,
                    preset.params.macros.time_stretch,
                    SynthesisOptions {
                        output_gain_db: preset.params.output_gain_db,
                        bypass_ceiling: preset.params.bypass_ceiling,
                        mask: LayerMask::default(),
                        sub_clean: SubCleanLock {
                            cutoff_hz: preset.params.psycho.sub_clean_cutoff_hz,
                            strength: preset.params.effective_sub_lock(),
                        },
                    },
                    None,
                )
                .ok_or_else(|| CliError::runtime("synthesis failed unexpectedly", None))?;
            let synthesize_ms = t_syn.elapsed().as_millis();
            let render_ms = t0.elapsed().as_millis();

            let out_wav = corner_dir.join(format!("{}.wav", preset.slug));
            audio_io::save_wav(&out_wav, &res.audio, bit_depth).map_err(|e| {
                CliError::runtime(format!("failed to save '{}': {e}", out_wav.display()), None)
            })?;

            let metrics = compute_audio_metrics_with_quantized(&res.audio, Some(bit_depth));
            let pre_ceiling_peak_dbfs = amp_to_dbfs(res.pre_ceiling_peak);
            let layer_percentages = compute_layer_percentages(res.layer_energies);
            if !quiet && !json_output {
                out_println!(
                    "[{}] {} -> {} ({:.2}s, rms={:.4}, peak={:.4}, {}ms)",
                    corner.slug,
                    preset.slug,
                    out_wav.display(),
                    metrics.duration_sec,
                    metrics.rms,
                    metrics.peak,
                    render_ms
                );
            }

            manifest_renders.push(ManifestRender {
                category: "single_preset".to_string(),
                corner: corner.slug.to_string(),
                preset: preset.slug.to_string(),
                provenance,
                output_path: out_wav.to_string_lossy().to_string(),
                duration_sec: metrics.duration_sec,
                rms: metrics.rms,
                peak: metrics.peak,
                rms_dbfs: metrics.rms_dbfs,
                peak_dbfs: metrics.peak_dbfs,
                pre_ceiling_peak_dbfs,
                crest_factor_db: metrics.crest_factor_db,
                ceiling_samples: res.ceiling_samples,
                limited_samples: res.limited_samples,
                layer_percentages,
                transient_count: sculpted.transients.events.len(),
                synthesize_ms,
                render_ms,
            });
        }

        fixture_anatomies.push((corner.slug, provenance, anatomy));
    }

    let find_anatomy = |slug: &str| -> Result<(&'static str, &SoundAnatomy), CliError> {
        fixture_anatomies
            .iter()
            .find(|(s, _, _)| *s == slug)
            .map(|(_, prov, a)| (*prov, a))
            .ok_or_else(|| CliError::runtime(format!("missing decomposed fixture '{slug}'"), None))
    };

    let chimeras_dir = out_dir.join("chimeras");
    fs::create_dir_all(&chimeras_dir).map_err(|e| {
        CliError::runtime(
            format!(
                "failed to create chimeras dir '{}': {e}",
                chimeras_dir.display()
            ),
            None,
        )
    })?;

    // 1. chimera_corner2_body_x_corner1_hits_dust.wav
    {
        let (host_prov, host) = find_anatomy("corner2_polyphonic")?;
        let (donor_prov, donor) = find_anatomy("corner1_percussive")?;
        let provenance = if host_prov == "disk" || donor_prov == "disk" {
            "disk"
        } else {
            "synthetic"
        };
        let graft = ChimeraParams {
            alignment: AlignmentMode::LoopDonor,
            body_from_donor: 0.25,
            drift_from_donor: 0.0,
            transients_from_donor: 0.85,
            dust_from_donor: 0.75,
            extreme_physics: false,
        };
        let t0 = Instant::now();
        let composed = composer
            .compose(host, donor, &graft)
            .map_err(|e| CliError::runtime(format!("chimera 1 compose failed: {e}"), None))?;
        let t_syn = Instant::now();
        let res = synthesizer
            .synthesize_with_stats(&composed, 1.0, 0.0, false, LayerMask::default(), None)
            .ok_or_else(|| CliError::runtime("synthesis failed unexpectedly", None))?;
        let synthesize_ms = t_syn.elapsed().as_millis();
        let render_ms = t0.elapsed().as_millis();

        let out_wav = chimeras_dir.join("chimera_corner2_body_x_corner1_hits_dust.wav");
        audio_io::save_wav(&out_wav, &res.audio, bit_depth).map_err(|e| {
            CliError::runtime(format!("failed to save '{}': {e}", out_wav.display()), None)
        })?;
        let metrics = compute_audio_metrics_with_quantized(&res.audio, Some(bit_depth));
        let pre_ceiling_peak_dbfs = amp_to_dbfs(res.pre_ceiling_peak);
        let layer_percentages = compute_layer_percentages(res.layer_energies);
        if !quiet && !json_output {
            out_println!(
                "[chimera] corner2_x_corner1 -> {} ({:.2}s, rms={:.4}, peak={:.4}, {}ms)",
                out_wav.display(),
                metrics.duration_sec,
                metrics.rms,
                metrics.peak,
                render_ms
            );
        }
        manifest_renders.push(ManifestRender {
            category: "chimera".to_string(),
            corner: "corner2_polyphonic x corner1_percussive".to_string(),
            preset: "chimera_corner2_body_x_corner1_hits_dust".to_string(),
            provenance,
            output_path: out_wav.to_string_lossy().to_string(),
            duration_sec: metrics.duration_sec,
            rms: metrics.rms,
            peak: metrics.peak,
            rms_dbfs: metrics.rms_dbfs,
            peak_dbfs: metrics.peak_dbfs,
            pre_ceiling_peak_dbfs,
            crest_factor_db: metrics.crest_factor_db,
            ceiling_samples: res.ceiling_samples,
            limited_samples: res.limited_samples,
            layer_percentages,
            transient_count: composed.transients.events.len(),
            synthesize_ms,
            render_ms,
        });
    }

    // 2. chimera_corner4_sub_x_corner3_drift.wav (with sub_lock = 1.0)
    {
        let (host_prov, host) = find_anatomy("corner4_subbass")?;
        let (donor_prov, donor) = find_anatomy("corner3_microtexture")?;
        let provenance = if host_prov == "disk" || donor_prov == "disk" {
            "disk"
        } else {
            "synthetic"
        };
        let graft = ChimeraParams {
            alignment: AlignmentMode::StretchDonorToHost,
            body_from_donor: 0.0,
            drift_from_donor: 0.90,
            transients_from_donor: 0.0,
            dust_from_donor: 0.60,
            extreme_physics: false,
        };
        let t0 = Instant::now();
        let composed = composer
            .compose(host, donor, &graft)
            .map_err(|e| CliError::runtime(format!("chimera 2 compose failed: {e}"), None))?;
        let mut sub_lock_params = SculptParams::default();
        sub_lock_params.macros.sub_lock = 1.0;
        sub_lock_params.psycho.sub_clean_strength = 1.0;
        let locked = operator.apply(&composed, &sub_lock_params);
        let t_syn = Instant::now();
        let res = synthesizer
            .synthesize_with_stats_with_options(
                &locked,
                sub_lock_params.macros.time_stretch,
                SynthesisOptions {
                    output_gain_db: sub_lock_params.output_gain_db,
                    bypass_ceiling: sub_lock_params.bypass_ceiling,
                    mask: LayerMask::default(),
                    sub_clean: SubCleanLock {
                        cutoff_hz: sub_lock_params.psycho.sub_clean_cutoff_hz,
                        strength: sub_lock_params.effective_sub_lock(),
                    },
                },
                None,
            )
            .ok_or_else(|| CliError::runtime("synthesis failed unexpectedly", None))?;
        let synthesize_ms = t_syn.elapsed().as_millis();
        let render_ms = t0.elapsed().as_millis();

        let out_wav = chimeras_dir.join("chimera_corner4_sub_x_corner3_drift.wav");
        audio_io::save_wav(&out_wav, &res.audio, bit_depth).map_err(|e| {
            CliError::runtime(format!("failed to save '{}': {e}", out_wav.display()), None)
        })?;
        let metrics = compute_audio_metrics_with_quantized(&res.audio, Some(bit_depth));
        let pre_ceiling_peak_dbfs = amp_to_dbfs(res.pre_ceiling_peak);
        let layer_percentages = compute_layer_percentages(res.layer_energies);
        if !quiet && !json_output {
            out_println!(
                "[chimera] sub_x_microtexture -> {} ({:.2}s, rms={:.4}, peak={:.4}, {}ms)",
                out_wav.display(),
                metrics.duration_sec,
                metrics.rms,
                metrics.peak,
                render_ms
            );
        }
        manifest_renders.push(ManifestRender {
            category: "chimera".to_string(),
            corner: "corner4_subbass x corner3_microtexture".to_string(),
            preset: "chimera_corner4_sub_x_corner3_drift".to_string(),
            provenance,
            output_path: out_wav.to_string_lossy().to_string(),
            duration_sec: metrics.duration_sec,
            rms: metrics.rms,
            peak: metrics.peak,
            rms_dbfs: metrics.rms_dbfs,
            peak_dbfs: metrics.peak_dbfs,
            pre_ceiling_peak_dbfs,
            crest_factor_db: metrics.crest_factor_db,
            ceiling_samples: res.ceiling_samples,
            limited_samples: res.limited_samples,
            layer_percentages,
            transient_count: locked.transients.events.len(),
            synthesize_ms,
            render_ms,
        });
    }

    // 3. extreme_physics_glass_fracture_corner1.wav
    {
        let (provenance, host) = find_anatomy("corner1_percussive")?;
        let extreme_spec = presets::find_preset("08_extreme_glass_fracture").ok_or_else(|| {
            CliError::runtime("missing built-in preset '08_extreme_glass_fracture'", None)
        })?;

        let t0 = Instant::now();
        let sculpted = operator.apply(host, &extreme_spec.params);
        let t_syn = Instant::now();
        let res = synthesizer
            .synthesize_with_stats_with_options(
                &sculpted,
                extreme_spec.params.macros.time_stretch,
                SynthesisOptions {
                    output_gain_db: extreme_spec.params.output_gain_db,
                    bypass_ceiling: extreme_spec.params.bypass_ceiling,
                    mask: LayerMask::default(),
                    sub_clean: SubCleanLock {
                        cutoff_hz: extreme_spec.params.psycho.sub_clean_cutoff_hz,
                        strength: extreme_spec.params.effective_sub_lock(),
                    },
                },
                None,
            )
            .ok_or_else(|| CliError::runtime("synthesis failed unexpectedly", None))?;
        let synthesize_ms = t_syn.elapsed().as_millis();
        let render_ms = t0.elapsed().as_millis();

        let out_wav = chimeras_dir.join("extreme_physics_glass_fracture_corner1.wav");
        audio_io::save_wav(&out_wav, &res.audio, bit_depth).map_err(|e| {
            CliError::runtime(format!("failed to save '{}': {e}", out_wav.display()), None)
        })?;
        let metrics = compute_audio_metrics_with_quantized(&res.audio, Some(bit_depth));
        let pre_ceiling_peak_dbfs = amp_to_dbfs(res.pre_ceiling_peak);
        let layer_percentages = compute_layer_percentages(res.layer_energies);
        if !quiet && !json_output {
            out_println!(
                "[extreme] glass_fracture_corner1 -> {} ({:.2}s, rms={:.4}, peak={:.4}, {}ms)",
                out_wav.display(),
                metrics.duration_sec,
                metrics.rms,
                metrics.peak,
                render_ms
            );
        }
        manifest_renders.push(ManifestRender {
            category: "extreme_physics".to_string(),
            corner: "corner1_percussive".to_string(),
            preset: "extreme_physics_glass_fracture_corner1".to_string(),
            provenance,
            output_path: out_wav.to_string_lossy().to_string(),
            duration_sec: metrics.duration_sec,
            rms: metrics.rms,
            peak: metrics.peak,
            rms_dbfs: metrics.rms_dbfs,
            peak_dbfs: metrics.peak_dbfs,
            pre_ceiling_peak_dbfs,
            crest_factor_db: metrics.crest_factor_db,
            ceiling_samples: res.ceiling_samples,
            limited_samples: res.limited_samples,
            layer_percentages,
            transient_count: sculpted.transients.events.len(),
            synthesize_ms,
            render_ms,
        });
    }

    let manifest_path = out_dir.join("manifest.json");
    let manifest_json = format_manifest_json(
        bit_depth_label(bit_depth),
        max_seconds.unwrap_or(0.0),
        &manifest_fixtures,
        &manifest_renders,
    );
    fs::write(&manifest_path, &manifest_json).map_err(|e| {
        CliError::runtime(
            format!("failed to write '{}': {e}", manifest_path.display()),
            None,
        )
    })?;

    if json_output {
        out_println!("{manifest_json}");
    } else if !quiet {
        out_println!(
            "Torture suite complete: {} renders written, manifest -> {}",
            manifest_renders.len(),
            manifest_path.display()
        );
    }
    Ok(())
}

fn format_manifest_json(
    bit_depth: &str,
    max_seconds: f64,
    fixtures: &[ManifestFixture],
    renders: &[ManifestRender],
) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str("  \"schema_version\": 1,\n");
    out.push_str(&format!(
        "  \"tool_version\": {},\n",
        json_str(TOOL_VERSION)
    ));
    out.push_str(&format!("  \"bit_depth\": {},\n", json_str(bit_depth)));
    out.push_str(&format!(
        "  \"max_seconds\": {},\n",
        fmt_json_f64(max_seconds)
    ));
    out.push_str(&format!("  \"render_count\": {},\n", renders.len()));

    out.push_str("  \"fixtures\": [\n");
    for (idx, f) in fixtures.iter().enumerate() {
        let comma = if idx + 1 < fixtures.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\n      \"slug\": {},\n      \"path\": {},\n      \"provenance\": {},\n      \"sample_rate\": {},\n      \"channels\": {},\n      \"duration_sec\": {},\n      \"transient_count\": {},\n      \"partial_count\": {},\n      \"identity_null_db\": {},\n      \"tonal_plus_transient_capture_db\": {},\n      \"decompose_ms\": {}\n    }}{}\n",
            json_str(&f.slug),
            json_str(&f.path),
            json_str(f.provenance),
            f.sample_rate,
            f.channels,
            fmt_json_f64(f.duration_sec),
            f.transient_count,
            f.partial_count,
            fmt_json_f64(f.identity_null_db),
            fmt_json_f64(f.tonal_plus_transient_capture_db),
            f.decompose_ms,
            comma
        ));
    }
    out.push_str("  ],\n");

    out.push_str("  \"renders\": [\n");
    for (idx, r) in renders.iter().enumerate() {
        let comma = if idx + 1 < renders.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\n      \"category\": {},\n      \"corner\": {},\n      \"preset\": {},\n      \"provenance\": {},\n      \"output_path\": {},\n      \"duration_sec\": {},\n      \"rms\": {},\n      \"peak\": {},\n      \"rms_dbfs\": {},\n      \"peak_dbfs\": {},\n      \"pre_ceiling_peak_dbfs\": {},\n      \"crest_factor_db\": {},\n      \"ceiling_samples\": {},\n      \"limited_samples\": {},\n      \"layer_percentages\": [{}],\n      \"transient_count\": {},\n      \"synthesize_ms\": {},\n      \"render_ms\": {}\n    }}{}\n",
            json_str(&r.category),
            json_str(&r.corner),
            json_str(&r.preset),
            json_str(r.provenance),
            json_str(&r.output_path),
            fmt_json_f64(r.duration_sec),
            fmt_json_f64(r.rms),
            fmt_json_f64(r.peak),
            fmt_json_f64(r.rms_dbfs),
            fmt_json_f64(r.peak_dbfs),
            fmt_json_f64(r.pre_ceiling_peak_dbfs),
            fmt_json_f64(r.crest_factor_db),
            r.ceiling_samples,
            r.limited_samples,
            format_json_f64_array(&r.layer_percentages),
            r.transient_count,
            r.synthesize_ms,
            r.render_ms,
            comma
        ));
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

fn spawn_browser_when_ready(port: u16, quiet: bool) {
    let url = format!("http://127.0.0.1:{port}");
    thread::spawn(move || {
        for _ in 0..20 {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                if let Err(err) = open_url_in_browser(&url) {
                    if !quiet {
                        eprintln!("warning: could not open browser automatically: {err}");
                    }
                }
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
    });
}

fn open_url_in_browser(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let status = Command::new("open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    #[cfg(target_os = "linux")]
    let status = Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    #[cfg(target_os = "windows")]
    let status = Command::new("cmd")
        .args(["/c", "start", "", url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    let status: io::Result<process::ExitStatus> = Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "unsupported OS for --open",
    ));

    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("browser opener exited with {s}")),
        Err(e) => Err(e.to_string()),
    }
}

fn cmd_serve(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &[
        "-h",
        "--help",
        "--port",
        "--exports",
        "--open",
        "-q",
        "--quiet",
    ];
    let mut port: u16 = 7878;
    let mut exports = PathBuf::from("exports");
    let mut open_browser = false;
    let mut quiet = false;
    let mut end_of_options = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if !end_of_options && arg == "--" {
            end_of_options = true;
            i += 1;
            continue;
        }
        if !end_of_options && arg.starts_with('-') && arg != "-" {
            match arg {
                "-h" | "--help" => return print_subcommand_help("serve"),
                "--port" => port = parse_u16_arg(args, &mut i, arg)?,
                "--exports" => {
                    let raw = next_value(args, &mut i, arg)?;
                    exports = validate_output_path(&raw, arg)?;
                }
                "--open" => open_browser = true,
                "-q" | "--quiet" => quiet = true,
                flag => {
                    return Err(unknown_flag_error(flag, "serve", VALID_FLAGS));
                }
            }
        } else {
            return Err(CliError::usage(
                format!("unexpected positional argument '{arg}' for 'serve'"),
                Some(
                    "usage: sacredwaves serve [--port 7878] [--exports exports] [--open]"
                        .to_string(),
                ),
            ));
        }
        i += 1;
    }

    workbench_server::serve_workbench_with_hook(port, &exports, quiet, |actual_port| {
        if open_browser {
            spawn_browser_when_ready(actual_port, quiet);
        } else if !quiet {
            eprintln!("tip: pass --open to open http://127.0.0.1:{actual_port} in your browser automatically");
        }
    })
    .map_err(|e| CliError::runtime(format!("workbench server error: {e}"), None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sacredwaves_core::ear_space;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(tag: &str) -> Self {
            let seq = TEST_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = env::temp_dir().join(format!(
                "sacredwaves_cli_test_{}_{}_{}",
                std::process::id(),
                tag,
                seq
            ));
            fs::create_dir_all(&dir).expect("create temp dir");
            Self { path: dir }
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn s_vec(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn test_normalize_args_splits_long_and_short_eq_and_stops_at_double_dash() {
        let norm = normalize_args(&s_vec(&[
            "sculpt",
            "in=1.wav",
            "-o=out.wav",
            "--pitch-erb=-3.5",
            "--bit-depth=32",
            "--extreme",
            "--help=sculpt",
            "-h=sculpt",
            "--",
            "--weird=positional.wav",
            "-x=y",
        ]));
        assert_eq!(
            norm,
            vec![
                "sculpt",
                "in=1.wav",
                "-o",
                "out.wav",
                "--pitch-erb",
                "-3.5",
                "--bit-depth",
                "32",
                "--extreme",
                "--help=sculpt",
                "-h=sculpt",
                "--",
                "--weird=positional.wav",
                "-x=y",
            ]
        );
    }

    #[test]
    fn test_version_and_help_exit_cleanly() {
        assert!(run(&[]).is_ok());
        assert!(run(&s_vec(&["-v"])).is_ok());
        assert!(run(&s_vec(&["-V"])).is_ok());
        assert!(run(&s_vec(&["--version"])).is_ok());
        assert!(run(&s_vec(&["version"])).is_ok());
        assert!(run(&s_vec(&["version", "--help"])).is_ok());
        assert!(run(&s_vec(&["--help"])).is_ok());
        assert!(run(&s_vec(&["-h"])).is_ok());
        assert!(run(&s_vec(&["help"])).is_ok());
        assert!(run(&s_vec(&["help", "--help"])).is_ok());
        assert!(run(&s_vec(&["--help", "help"])).is_ok());
        assert!(run(&s_vec(&["-h", "version"])).is_ok());
        for sub in [
            "analyze",
            "sculpt",
            "chimera",
            "presets",
            "stems",
            "demo",
            "torture-suite",
            "inspect-ir",
            "serve",
        ] {
            assert!(run(&s_vec(&[sub, "--help"])).is_ok());
            assert!(run(&s_vec(&["help", sub])).is_ok());
            assert!(run(&s_vec(&["--help", sub])).is_ok());
            assert!(run(&s_vec(&["-h", sub])).is_ok());
        }

        // Top-level --help / -h edge cases exit with usage code 2
        for bad_help in [
            vec!["--help", "--help"],
            vec!["-h", "-h"],
            vec!["--help", "bogus"],
            vec!["--help", "sculpt", "extra"],
            vec!["-h", "sculpt", "extra"],
            vec!["--help=sculpt"],
            vec!["--help="],
            vec!["-h=sculpt"],
            vec!["-h="],
        ] {
            let norm = normalize_args(&s_vec(&bad_help));
            let err = run(&norm).unwrap_err();
            assert_eq!(
                err.kind,
                ExitKind::Usage,
                "expected exit 2 for {bad_help:?}"
            );
        }
    }

    #[test]
    fn test_exit_codes_and_levenshtein_hints() {
        // Bare invocation prints quickstart and exits 0.
        assert!(run(&[]).is_ok());

        // Top-level unknown -* flag runs closest_match against top-level flags (not subcommands).
        let err_top_flag = run(&s_vec(&["--versionn"])).unwrap_err();
        assert_eq!(err_top_flag.kind, ExitKind::Usage);
        assert!(
            err_top_flag
                .hint
                .as_deref()
                .unwrap_or("")
                .contains("--version"),
            "expected '--version' suggestion for '--versionn', got: {:?}",
            err_top_flag.hint
        );

        let err_top_far = run(&s_vec(&["--totally-unknown-flag"])).unwrap_err();
        assert_eq!(err_top_far.kind, ExitKind::Usage);
        assert!(!err_top_far
            .hint
            .as_deref()
            .unwrap_or("")
            .contains("did you mean"));

        let err_sub = run(&s_vec(&["scult"])).unwrap_err();
        assert_eq!(err_sub.kind, ExitKind::Usage);
        assert!(err_sub.hint.as_deref().unwrap().contains("sculpt"));

        let err_flag = run(&s_vec(&[
            "sculpt",
            "demo:corner1",
            "-o",
            "a.wav",
            "--pithc-erb",
            "1",
        ]))
        .unwrap_err();
        assert_eq!(err_flag.kind, ExitKind::Usage);
        assert!(err_flag.hint.as_deref().unwrap().contains("--pitch-erb"));

        let err_preset = run(&s_vec(&[
            "sculpt",
            "demo:corner1",
            "-o",
            "a.wav",
            "--preset",
            "02_inharmonic_glas_bell",
        ]))
        .unwrap_err();
        assert_eq!(err_preset.kind, ExitKind::Usage);
        assert!(err_preset
            .hint
            .as_deref()
            .unwrap()
            .contains("02_inharmonic_glass_bell"));

        let err_alias = unknown_preset_error("glass_bel");
        assert_eq!(err_alias.kind, ExitKind::Usage);
        assert!(
            err_alias.hint.as_deref().unwrap().contains("glass_bell"),
            "expected alias suggestion 'glass_bell', got: {:?}",
            err_alias.hint
        );
        assert_eq!(
            presets::find_preset("glass_bell").unwrap().slug,
            "02_inharmonic_glass_bell"
        );
        assert_eq!(
            presets::find_preset("lofi").unwrap().slug,
            "09_dusty_lofi_cassette"
        );
        assert_eq!(
            presets::find_preset("mpc12").unwrap().slug,
            "15_mpc12_crunch"
        );
        assert_eq!(
            presets::find_preset("industrial").unwrap().slug,
            "16_industrial_techno_punch"
        );

        let err_sub_preset = unknown_preset_error("lofi_casset");
        assert!(
            err_sub_preset
                .hint
                .as_deref()
                .unwrap()
                .contains("lofi_cassette"),
            "expected suggestion 'lofi_cassette', got: {:?}",
            err_sub_preset.hint
        );

        // Edit distance ranks before substring containment: "lofi_casete" -> "lofi_cassette", not "lofi".
        let err_casete = unknown_preset_error("lofi_casete");
        assert!(
            err_casete
                .hint
                .as_deref()
                .unwrap()
                .contains("lofi_cassette"),
            "expected edit-distance suggestion 'lofi_cassette', got: {:?}",
            err_casete.hint
        );

        let err_recipe = run(&s_vec(&[
            "chimera",
            "demo:corner1",
            "demo:corner2",
            "-o",
            "a.wav",
            "--recipe",
            "body_x_drum_hit",
        ]))
        .unwrap_err();
        assert_eq!(err_recipe.kind, ExitKind::Usage);
        assert!(err_recipe
            .hint
            .as_deref()
            .unwrap()
            .contains("body_x_drum_hits"));

        // Non-.wav -o rejected with usage exit 2.
        let err_ext = run(&s_vec(&["sculpt", "demo:corner1", "-o", "out.mp3"])).unwrap_err();
        assert_eq!(err_ext.kind, ExitKind::Usage);

        // -o - + --json rejected with usage exit 2.
        let err_stdout_json =
            run(&s_vec(&["sculpt", "demo:corner1", "-o", "-", "--json"])).unwrap_err();
        assert_eq!(err_stdout_json.kind, ExitKind::Usage);

        // -o + --out-dir together rejected with usage exit 2.
        let err_both_out = run(&s_vec(&[
            "sculpt",
            "demo:corner1",
            "-o",
            "a.wav",
            "--out-dir",
            "out_dir",
        ]))
        .unwrap_err();
        assert_eq!(err_both_out.kind, ExitKind::Usage);

        // stdin '-' audio + --params-json - rejected with usage exit 2.
        let err_double_stdin = run(&s_vec(&[
            "sculpt",
            "-",
            "-o",
            "a.wav",
            "--params-json",
            "-",
        ]))
        .unwrap_err();
        assert_eq!(err_double_stdin.kind, ExitKind::Usage);

        let err_neg_max = run(&s_vec(&[
            "analyze",
            "demo:corner1",
            "--max-seconds",
            "-0.5",
        ]))
        .unwrap_err();
        assert_eq!(err_neg_max.kind, ExitKind::Usage);

        let err_io = run(&s_vec(&[
            "analyze",
            "/nonexistent_sacredwaves_file_12345.wav",
        ]))
        .unwrap_err();
        assert_eq!(err_io.kind, ExitKind::Runtime);

        let err_json = format_cli_error_json(&err_io);
        assert!(err_json.contains("\"schema_version\":1"));
        assert!(err_json.contains("\"kind\":\"runtime\""));
        assert!(err_json.contains("\"exit_code\":1"));
    }

    #[test]
    fn test_trim_audio_zero_means_untrimmed_and_negative_errors() {
        let buf = AudioBuffer {
            sample_rate: 1000,
            channels: vec![vec![0.1; 2000], vec![-0.1; 2000]],
        };
        let untrimmed = trim_audio(buf.clone(), Some(0.0)).unwrap();
        assert_eq!(untrimmed.channels[0].len(), 2000);

        let trimmed = trim_audio(buf.clone(), Some(0.5)).unwrap();
        assert_eq!(trimmed.channels[0].len(), 500);

        assert_eq!(
            trim_audio(buf, Some(-1.0)).unwrap_err().kind,
            ExitKind::Usage
        );
    }

    #[test]
    fn test_dbfs_floor_and_sanitize_stem() {
        assert_eq!(amp_to_dbfs(0.0), -300.0);
        assert_eq!(amp_to_dbfs(1e-20), -300.0);
        assert_eq!(amp_to_dbfs(f64::NAN), -300.0);
        assert!((amp_to_dbfs(0.5) - (-6.020_599_913_279_624)).abs() < 1e-12);

        assert_eq!(
            sanitize_filename_stem("demo:corner1_percussive"),
            "corner1_percussive"
        );
        assert_eq!(sanitize_filename_stem("demo:corner2"), "corner2_polyphonic");
        assert!(!sanitize_filename_stem("weird:name/clip.wav").contains(':'));
    }

    #[test]
    fn test_presets_json_and_patch_roundtrip() {
        assert_eq!(presets::builtin_presets().len(), 17);
        let json = build_presets_json();
        assert!(json.contains("\"schema_version\": 1"));
        assert!(json.contains("\"06b_hits_only\""));
        assert!(json.contains("\"09_dusty_lofi_cassette\""));
        assert!(json.contains("\"10_clean_sub_phone_bass\""));
        assert!(json.contains("\"11_shimmer_chord_polish\""));
        assert!(json.contains("\"12_sp404_vinyl_glue\""));
        assert!(json.contains("\"13_vhs_wobble_pad\""));
        assert!(json.contains("\"14_glacial_ambient_drone\""));
        assert!(json.contains("\"15_mpc12_crunch\""));
        assert!(json.contains("\"16_industrial_techno_punch\""));
        assert!(json.contains("\"body_x_drum_hits\""));
        assert!(json.contains("\"recommended_host_demo\""));
        assert!(json.contains("\"output_gain_db\""));
        assert!(json.contains("\"duck_release_ms\""));
        assert!(json.contains("\"preserve_transient_crest\""));
        assert!(json.contains("\"pitch_shift_semitones\""));
        assert!(json.contains("\"body_squeeze\""));
        assert!(json.contains("\"sub_mono_fold\""));

        let mut p = SculptParams::default();
        p.macros.pitch_shift_erb = 2.123_456_789_012_3;
        p.macros.pitch_shift_semitones = 5.0;
        p.output_gain_db = -2.5;
        p.bypass_ceiling = true;
        p.nonlinear.transient_nonlinear = 0.0;
        p.nonlinear.duck_release_ms = 210.0;
        p.nonlinear.preserve_transient_crest = true;
        p.nonlinear.body_squeeze = Some(0.55);
        p.nonlinear.hits_warmth = Some(1.25);
        p.psycho.sub_mono_fold = true;
        let c = ChimeraParams {
            alignment: AlignmentMode::StretchDonorToHost,
            transients_from_donor: 0.85,
            ..ChimeraParams::default()
        };

        let patch_text = format_patch_json(&p, Some(&c), None, None, Some(LayerMask::default()));
        let (parsed_p, parsed_c) = presets::parse_sculpt_patch_json(&patch_text).unwrap();
        assert!((parsed_p.macros.pitch_shift_erb - p.macros.pitch_shift_erb).abs() < 1e-15);
        assert_eq!(parsed_p.macros.pitch_shift_semitones, 5.0);
        assert_eq!(parsed_p.output_gain_db, -2.5);
        assert!(parsed_p.bypass_ceiling);
        assert_eq!(parsed_p.nonlinear.transient_nonlinear, 0.0);
        assert_eq!(parsed_p.nonlinear.duck_release_ms, 210.0);
        assert!(parsed_p.nonlinear.preserve_transient_crest);
        assert_eq!(parsed_p.nonlinear.body_squeeze, Some(0.55));
        assert_eq!(parsed_p.nonlinear.hits_warmth, Some(1.25));
        assert!(parsed_p.psycho.sub_mono_fold);
        let parsed_c = parsed_c.unwrap();
        assert_eq!(parsed_c.alignment, AlignmentMode::StretchDonorToHost);
        assert_eq!(parsed_c.transients_from_donor, 0.85);
    }

    #[test]
    fn test_analyze_max_seconds_zero_and_demo_stems_chimera_commands() {
        let tmp = TempDirGuard::new("cmds");

        // analyze with --max-seconds 0, --fft-size 4096, --export-ir, and --include-ir
        let ir_file = tmp.path.join("corner1.ir");
        run(&s_vec(&[
            "analyze",
            "demo:corner1_percussive",
            "--fft-size",
            "4096",
            "--max-seconds",
            "0",
            "--export-ir",
            ir_file.to_str().unwrap(),
            "--include-ir",
            "--json",
        ]))
        .expect("analyze demo corner1");
        assert!(ir_file.is_file());

        // analyze --fast and inspect-ir
        run(&s_vec(&[
            "analyze",
            "demo:corner2",
            "--fast",
            "--max-seconds",
            "0.25",
            "-q",
        ]))
        .expect("analyze --fast -q");
        run(&s_vec(&["inspect-ir", ir_file.to_str().unwrap(), "--json"])).expect("inspect-ir");

        // stems with sanitized demo filename + sculpt flags
        let stems_dir = tmp.path.join("stems");
        run(&s_vec(&[
            "stems",
            "demo:corner1_percussive",
            "--out-dir",
            stems_dir.to_str().unwrap(),
            "--preset",
            "lofi_cassette",
            "--bit-depth",
            "16",
            "--max-seconds",
            "0.25",
            "--json",
        ]))
        .expect("stems demo corner1");
        assert!(stems_dir.join("corner1_percussive_body.wav").is_file());
        assert!(stems_dir.join("corner1_percussive_hits.wav").is_file());
        assert!(stems_dir.join("corner1_percussive_dust.wav").is_file());

        // sculpt with --write-patch, --export-stems, --output-gain-db, --bypass-ceiling (auto 32f), --mutate
        let sculpt_wav = tmp.path.join("sculpted_auto32f.wav");
        let patch_file = tmp.path.join("patch.json");
        let sculpt_stems = tmp.path.join("sculpt_stems");
        run(&s_vec(&[
            "sculpt",
            "demo:corner1",
            "-o",
            sculpt_wav.to_str().unwrap(),
            "--preset",
            "03_per_layer_squeeze_warmth",
            "--bypass-hits-fx",
            "--bypass-hits-squeeze",
            "--body-squeeze",
            "0.4",
            "--hits-warmth",
            "0.8",
            "--duck-release-ms",
            "180",
            "--sub-mono",
            "--duck-dust",
            "0.3",
            "--output-gain-db",
            "1.5",
            "--bypass-ceiling",
            "--max-seconds",
            "0.25",
            "--write-patch",
            patch_file.to_str().unwrap(),
            "--export-stems",
            sculpt_stems.to_str().unwrap(),
            "--mutate",
            "0.05",
            "--seed",
            "42",
            "--json",
        ]))
        .expect("sculpt full options");
        assert!(sculpt_wav.is_file());
        // Verify --bypass-ceiling without --bit-depth auto-promoted WAV to 32-bit float
        let wav_bytes = fs::read(&sculpt_wav).unwrap();
        assert_eq!(u16::from_le_bytes([wav_bytes[34], wav_bytes[35]]), 32);
        assert!(patch_file.is_file());
        assert!(sculpt_stems.join("sculpted_auto32f_body.wav").is_file());

        // sculpt --params-json rejects mode='chimera' with exit 2
        let chimera_patch = tmp.path.join("chimera_only.json");
        fs::write(
            &chimera_patch,
            r#"{"mode":"chimera","chimera":{"transients_from_donor":1.0}}"#,
        )
        .unwrap();
        let err_mode = run(&s_vec(&[
            "sculpt",
            "demo:corner1",
            "-o",
            tmp.path.join("nope.wav").to_str().unwrap(),
            "--params-json",
            chimera_patch.to_str().unwrap(),
        ]))
        .unwrap_err();
        assert_eq!(err_mode.kind, ExitKind::Usage);

        // sculpt --load-ir reusing IR cache
        let cached_wav = tmp.path.join("from_ir.wav");
        run(&s_vec(&[
            "sculpt",
            "--load-ir",
            ir_file.to_str().unwrap(),
            "-o",
            cached_wav.to_str().unwrap(),
            "--preset",
            "glass_bell",
            "-q",
        ]))
        .expect("sculpt from cached IR");
        assert!(cached_wav.is_file());

        // chimera with --recipe + --export-stems + --stem-prefix + --donor-drift + --save-ir
        let chimera_wav = tmp.path.join("chimera.wav");
        let chimera_ir = tmp.path.join("chimera.ir");
        let chimera_stems = tmp.path.join("chimera_stems");
        run(&s_vec(&[
            "chimera",
            "demo:corner2_polyphonic",
            "demo:corner1_percussive",
            "-o",
            chimera_wav.to_str().unwrap(),
            "--recipe",
            "body_x_drum_hits",
            "--donor-drift",
            "0.25",
            "--micro-drift",
            "1.2",
            "--sub-clean-cutoff",
            "90",
            "--save-ir",
            chimera_ir.to_str().unwrap(),
            "--export-stems",
            chimera_stems.to_str().unwrap(),
            "--stem-prefix",
            "grafted",
            "--max-seconds",
            "0.25",
            "--json",
        ]))
        .expect("chimera --recipe");
        assert!(chimera_wav.is_file());
        assert!(chimera_ir.is_file());
        assert!(chimera_stems.join("grafted_body.wav").is_file());

        // chimera multi-host batch with --out-dir and --load-ir
        let chimera_batch = tmp.path.join("chimera_batch");
        run(&s_vec(&[
            "chimera",
            "demo:corner2",
            "demo:corner4",
            "demo:corner1",
            "--out-dir",
            chimera_batch.to_str().unwrap(),
            "--suffix",
            "_graft",
            "--max-seconds",
            "0.2",
            "--json",
        ]))
        .expect("chimera multi-host batch");
        assert!(chimera_batch
            .join("corner2_polyphonic_x_corner1_percussive_graft.wav")
            .is_file());
        assert!(chimera_batch
            .join("corner4_subbass_x_corner1_percussive_graft.wav")
            .is_file());

        let chimera_from_ir = tmp.path.join("chimera_from_ir.wav");
        run(&s_vec(&[
            "chimera",
            "--load-ir",
            chimera_ir.to_str().unwrap(),
            "-o",
            chimera_from_ir.to_str().unwrap(),
            "-q",
        ]))
        .expect("chimera --load-ir");
        assert!(chimera_from_ir.is_file());

        // presets subcommand (listing, --full, --quiet, single preset inspection)
        run(&s_vec(&["presets", "--json"])).expect("presets --json");
        run(&s_vec(&["presets", "--full"])).expect("presets --full");
        run(&s_vec(&["presets", "02_inharmonic_glass_bell", "--full"]))
            .expect("presets slug --full");
        run(&s_vec(&["presets", "02_inharmonic_glass_bell", "--json"])).expect("presets inspect");

        // demo subcommand
        let demo_dir = tmp.path.join("demo_showcase");
        run(&s_vec(&[
            "demo",
            "--out",
            demo_dir.to_str().unwrap(),
            "--bit-depth",
            "float32",
            "--json",
        ]))
        .expect("demo showcase");
        for name in [
            "01_demo1_original.wav",
            "02_demo2_glass_bell.wav",
            "03_demo1_squeeze_warmth.wav",
            "04_demo2_lofi_cassette.wav",
            "05_chimera_body_x_drum_hits.wav",
        ] {
            assert!(demo_dir.join(name).is_file(), "missing demo output {name}");
        }

        // torture-suite --synthetic --fft-size 2048 --json
        let ts_dir = tmp.path.join("torture_out");
        run(&s_vec(&[
            "torture-suite",
            "--out",
            ts_dir.to_str().unwrap(),
            "--synthetic",
            "--fft-size",
            "2048",
            "--max-seconds",
            "0.2",
            "--bit-depth",
            "16",
            "--json",
        ]))
        .expect("torture-suite --synthetic --json");
        assert!(ts_dir
            .join("chimeras")
            .join("chimera_corner2_body_x_corner1_hits_dust.wav")
            .is_file());
        assert!(ts_dir
            .join("chimeras")
            .join("chimera_corner4_sub_x_corner3_drift.wav")
            .is_file());
        let manifest_text = fs::read_to_string(ts_dir.join("manifest.json")).unwrap();
        assert!(manifest_text.contains("\"06b_hits_only\""));
        assert!(manifest_text.contains("\"tool_version\""));
        assert!(manifest_text.contains("\"provenance\": \"synthetic\""));
        assert!(manifest_text.contains("\"identity_null_db\""));
        assert!(manifest_text.contains("\"tonal_plus_transient_capture_db\""));
        assert!(manifest_text.contains("\"pre_ceiling_peak_dbfs\""));
        assert!(manifest_text.contains("\"crest_factor_db\""));
        assert!(manifest_text.contains("\"limited_samples\""));
        assert!(manifest_text.contains("\"layer_percentages\""));
        assert!(manifest_text.contains("\"decompose_ms\""));
        assert!(manifest_text.contains("\"synthesize_ms\""));
    }

    #[test]
    fn test_clipping_guard_and_zero_stem_warnings() {
        let clip_msg = check_clipping_warning(ExportBitDepth::Pcm16, true, 42).unwrap();
        assert!(clip_msg.contains("42 samples clipped"));
        assert!(clip_msg.contains("16-bit PCM"));
        assert!(clip_msg.contains("--bit-depth 32f"));
        assert!(check_clipping_warning(ExportBitDepth::Pcm16, false, 42).is_none());
        assert!(check_clipping_warning(ExportBitDepth::Float32, true, 42).is_none());

        let mut auto_warnings = Vec::new();
        let mut auto_depth = ExportBitDepth::Pcm24;
        maybe_auto_promote_float32(
            true,
            &mut auto_depth,
            false,
            true,
            false,
            &mut auto_warnings,
        );
        assert_eq!(auto_depth, ExportBitDepth::Float32);
        assert_eq!(auto_warnings.len(), 1);
        assert!(auto_warnings[0].contains("--bypass-ceiling enabled without --bit-depth"));

        let mut explicit_warnings = Vec::new();
        let mut explicit_depth = ExportBitDepth::Pcm16;
        maybe_auto_promote_float32(
            true,
            &mut explicit_depth,
            true,
            true,
            false,
            &mut explicit_warnings,
        );
        assert_eq!(explicit_depth, ExportBitDepth::Pcm16);
        assert!(explicit_warnings.is_empty());

        // Verify stems with isolation preset (05_body_only) runs cleanly and emits zeroed-stem warning without crashing
        let tmp = TempDirGuard::new("zero_stems");
        run(&s_vec(&[
            "stems",
            "demo:corner1",
            "--out-dir",
            tmp.path.to_str().unwrap(),
            "--preset",
            "05_body_only",
            "--max-seconds",
            "0.2",
            "--json",
            "-q",
        ]))
        .expect("stems with isolation preset");
        assert!(tmp.path.join("corner1_percussive_body.wav").is_file());
        assert!(tmp.path.join("corner1_percussive_hits.wav").is_file());
        assert!(tmp.path.join("corner1_percussive_dust.wav").is_file());
    }

    #[test]
    fn test_torture_fixture_resolution_portable_fallback_and_errors() {
        let resolved = resolve_torture_fixtures(true, None).unwrap();
        assert_eq!(resolved.len(), 4);
        assert_eq!(resolved[0].input_spec, "demo:corner1_percussive");
        assert_eq!(resolved[3].input_spec, "demo:corner4_subbass");

        let tmp = TempDirGuard::new("fixtures");
        // Empty dir errors with ExitKind::Usage (exit 2)
        let err_empty = resolve_torture_fixtures(false, Some(&tmp.path)).unwrap_err();
        assert_eq!(err_empty.kind, ExitKind::Usage);

        // Missing dir errors with ExitKind::Usage (exit 2)
        let missing = tmp.path.join("does_not_exist");
        let err_missing = resolve_torture_fixtures(false, Some(&missing)).unwrap_err();
        assert_eq!(err_missing.kind, ExitKind::Usage);

        fs::write(tmp.path.join("01_my_percussive_loop.wav"), b"stub").unwrap();
        fs::write(tmp.path.join("extra_zebra.wav"), b"stub").unwrap();
        let resolved_dir = resolve_torture_fixtures(false, Some(&tmp.path)).unwrap();
        assert!(resolved_dir[0]
            .input_spec
            .ends_with("01_my_percussive_loop.wav"));
        assert!(resolved_dir[1].input_spec.ends_with("extra_zebra.wav"));
        assert_eq!(resolved_dir[2].input_spec, "demo:corner3_microtexture");
        assert_eq!(resolved_dir[3].input_spec, "demo:corner4_subbass");
    }

    #[test]
    fn test_sculpt_overrides_apply_all_fields() {
        let ov = SculptOverrides {
            pitch_erb: Some(1.5),
            pitch_semitones: Some(7.0),
            dispersion: Some(2.0),
            time_stretch: Some(1.25),
            tone_tilt: Some(-0.3),
            micro_drift: Some(0.5),
            punch: Some(1.8),
            tonal_mix: Some(0.9),
            dust_mix: Some(1.4),
            sub_clean_strength: Some(0.95),
            dissonance_gravity: Some(0.55),
            squeeze: Some(0.6),
            squeeze_ratio: Some(4.0),
            warmth: Some(2.5),
            asymmetry: Some(-0.2),
            fracture: Some(0.7),
            duck: Some(0.3),
            duck_release_ms: Some(240.0),
            shimmer: Some(0.25),
            tonal_nl: Some(0.85),
            explicit_bypass_body_fx: false,
            restore_body_fx_if_zero: false,
            transient_nl: Some(0.15),
            explicit_bypass_hits_fx: false,
            restore_hits_fx_if_zero: false,
            preserve_transient_crest: Some(true),
            explicit_bypass_hits_squeeze: true,
            dust_nl: Some(0.75),
            explicit_bypass_dust_fx: false,
            restore_dust_fx_if_zero: false,
            duck_dust: Some(0.5),
            body_squeeze: Some(0.2),
            hits_squeeze: Some(0.3),
            dust_squeeze: Some(0.4),
            body_warmth: Some(1.1),
            hits_warmth: Some(0.6),
            dust_warmth: Some(0.9),
            roughness: Some(1.1),
            sub_clean_cutoff: Some(85.0),
            sub_mono_fold: Some(true),
            missing_fund: Some(0.45),
            output_gain_db: Some(-3.0),
            bypass_ceiling: Some(true),
            extreme: true,
            used_flags: std::collections::HashMap::new(),
        };
        let mut params = SculptParams::default();
        ov.apply_to(&mut params);
        assert_eq!(params.macros.pitch_shift_erb, 1.5);
        assert_eq!(params.macros.pitch_shift_semitones, 7.0);
        assert_eq!(params.macros.dispersion_stretch, 2.0);
        assert_eq!(params.macros.time_stretch, 1.25);
        assert_eq!(params.macros.tone_body_tilt, -0.3);
        assert_eq!(params.macros.micro_drift_scale, 0.5);
        assert_eq!(params.macros.hit_punch, 1.8);
        assert_eq!(params.macros.tonal_mix, 0.9);
        assert_eq!(params.macros.dust_mix, 1.4);
        assert_eq!(params.macros.sub_lock, 0.95);
        assert_eq!(params.psycho.sub_clean_strength, 0.95);
        assert_eq!(params.macros.blend_clash, 0.55);
        assert_eq!(params.psycho.dissonance_gravity, 0.55);
        assert_eq!(params.nonlinear.squeeze_amount, 0.6);
        assert_eq!(params.nonlinear.squeeze_ratio, 4.0);
        assert_eq!(params.nonlinear.warmth_drive, 2.5);
        assert_eq!(params.nonlinear.warmth_asymmetry, -0.2);
        assert_eq!(params.nonlinear.fracture_steps, 0.7);
        assert_eq!(params.nonlinear.transient_duck_tonal, 0.3);
        assert_eq!(params.nonlinear.duck_release_ms, 240.0);
        assert_eq!(params.nonlinear.tonal_excite_dust, 0.25);
        assert_eq!(params.nonlinear.tonal_nonlinear, 0.85);
        assert_eq!(params.nonlinear.transient_nonlinear, 0.15);
        assert!(params.nonlinear.preserve_transient_crest);
        assert_eq!(params.nonlinear.dust_nonlinear, 0.75);
        assert_eq!(params.nonlinear.duck_dust, 0.5);
        assert_eq!(params.nonlinear.body_squeeze, Some(0.2));
        assert_eq!(params.nonlinear.hits_squeeze, Some(0.3));
        assert_eq!(params.nonlinear.dust_squeeze, Some(0.4));
        assert_eq!(params.nonlinear.body_warmth, Some(1.1));
        assert_eq!(params.nonlinear.hits_warmth, Some(0.6));
        assert_eq!(params.nonlinear.dust_warmth, Some(0.9));
        assert_eq!(params.psycho.roughness_boost, 1.1);
        assert_eq!(params.psycho.sub_clean_cutoff_hz, 85.0);
        assert!(params.psycho.sub_mono_fold);
        assert_eq!(params.psycho.missing_fundamental, 0.45);
        assert_eq!(params.output_gain_db, -3.0);
        assert!(params.bypass_ceiling);
        assert!(params.extreme_physics);
    }

    #[test]
    fn test_chimera_precedence_and_bounds_warning() {
        let tmp = TempDirGuard::new("precedence");
        let base_patch = tmp.path.join("base.json");
        let partial_json = r#"{"params":{"output_gain_db":-4.0},"layer_mask":{"tonal":true,"transients":false,"dust":true}}"#;
        fs::write(&base_patch, partial_json).unwrap();

        let out_wav = tmp.path.join("prec.wav");
        let out_patch = tmp.path.join("resolved.json");
        run(&s_vec(&[
            "chimera",
            "demo:corner2",
            "demo:corner1",
            "-o",
            out_wav.to_str().unwrap(),
            "--recipe",
            "body_x_drum_hits",
            "--preset",
            "02_inharmonic_glass_bell",
            "--params-json",
            base_patch.to_str().unwrap(),
            "--pitch-erb",
            "5.5",
            "--drift",
            "0.7",
            "--micro-drift",
            "1.8",
            "--max-seconds",
            "0.2",
            "--write-patch",
            out_patch.to_str().unwrap(),
            "-q",
        ]))
        .expect("chimera precedence");

        let resolved_raw = fs::read_to_string(&out_patch).unwrap();
        let (p, c) = presets::parse_sculpt_patch_json(&resolved_raw).unwrap();
        // Partial --params-json preserves glass_bell's dispersion_stretch (2.15) while overriding output_gain_db (-4.0)
        assert!((p.macros.dispersion_stretch - 2.15).abs() < 1e-12);
        assert!((p.macros.pitch_shift_erb - 5.5).abs() < 1e-12);
        assert!((p.output_gain_db - (-4.0)).abs() < 1e-12);
        assert!((p.macros.micro_drift_scale - 1.8).abs() < 1e-12);
        let mask = presets::parse_patch_layer_mask(&resolved_raw)
            .unwrap()
            .unwrap();
        assert!(mask.tonal && !mask.transients && mask.dust);

        let c = c.unwrap();
        // --drift 0.7 overrides --recipe body_x_drum_hits drift_from_donor (0.15)
        assert!((c.drift_from_donor - 0.7).abs() < 1e-12);
        assert!((c.transients_from_donor - 1.0).abs() < 1e-12);

        let ov = SculptOverrides {
            pitch_erb: Some(18.0),
            ..SculptOverrides::default()
        };
        assert_eq!(ov.collect_range_warnings(false).len(), 1);
        assert!(ov.collect_range_warnings(true).is_empty());
    }

    #[test]
    fn test_pitch_semitones_mutation_locks_batch_and_end_of_options() {
        // 1. UnifiedAnatomyOperator semitone scaling preserves < sub_clean_cutoff_hz when sub_clean == 1.0 and scales >= cutoff by exact 2^(st/12)
        let mut anat = DefaultMorphologyDecomposer::new()
            .decompose(&AudioBuffer::mono(44_100, vec![0.0; 2048]))
            .unwrap();
        anat.tonal.tracks = vec![
            PartialTrack {
                id: 1,
                channel: 0,
                onset_frame: 0,
                onset_phase: 0.0,
                points: vec![PartialPoint {
                    frame: 0,
                    erb_smooth: ear_space::erb_from_hz(55.0),
                    erb_drift: 0.0,
                    amp_smooth: 0.5,
                    amp_drift: 0.0,
                    inst_phase: 0.0,
                }],
            },
            PartialTrack {
                id: 2,
                channel: 0,
                onset_frame: 0,
                onset_phase: 0.0,
                points: vec![PartialPoint {
                    frame: 0,
                    erb_smooth: ear_space::erb_from_hz(440.0),
                    erb_drift: 0.0,
                    amp_smooth: 0.5,
                    amp_drift: 0.0,
                    inst_phase: 0.0,
                }],
            },
        ];
        let mut sub_p = SculptParams::default();
        sub_p.macros.pitch_shift_semitones = 12.0;
        sub_p.macros.sub_lock = 1.0;
        sub_p.psycho.sub_clean_strength = 1.0;
        sub_p.psycho.sub_clean_cutoff_hz = 100.0;
        let sculpted = UnifiedAnatomyOperator::new().apply(&anat, &sub_p);
        let sub_hz = ear_space::hz_from_erb(sculpted.tonal.tracks[0].points[0].erb_smooth);
        let hi_hz = ear_space::hz_from_erb(sculpted.tonal.tracks[1].points[0].erb_smooth);
        assert!((sub_hz - 55.0).abs() < 1e-6);
        assert!((hi_hz - 880.0).abs() < 1e-6);

        // 2. apply_mutation locks pitch, time_stretch, sub_clean_strength, sub_clean_cutoff_hz unless mutate_all == true
        //    and uses relative perturbation so --mutate 0.8 doesn't slam mix/stretch ratios to 0.
        let mut p_locked = SculptParams::default();
        p_locked.macros.pitch_shift_erb = 2.0;
        p_locked.macros.pitch_shift_semitones = 3.0;
        p_locked.macros.time_stretch = 1.5;
        p_locked.macros.sub_lock = 0.8;
        p_locked.psycho.sub_clean_strength = 0.8;
        p_locked.psycho.sub_clean_cutoff_hz = 90.0;
        apply_mutation(&mut p_locked, None, 0.8, 123, false);
        assert_eq!(p_locked.macros.pitch_shift_erb, 2.0);
        assert_eq!(p_locked.macros.pitch_shift_semitones, 3.0);
        assert_eq!(p_locked.macros.time_stretch, 1.5);
        assert_eq!(p_locked.psycho.sub_clean_strength, 0.8);
        assert_eq!(p_locked.macros.sub_lock, 0.8);
        assert_eq!(p_locked.psycho.sub_clean_cutoff_hz, 90.0);
        assert_eq!(
            p_locked.macros.blend_clash,
            p_locked.psycho.dissonance_gravity
        );
        assert!(p_locked.macros.tonal_mix > 0.25);
        assert!(p_locked.macros.dust_mix > 0.25);
        assert!(p_locked.macros.dispersion_stretch > 0.25);

        let mut p_all = SculptParams::default();
        apply_mutation(&mut p_all, None, 0.8, 123, true);
        assert!(
            (p_all.macros.pitch_shift_erb != 0.0) ^ (p_all.macros.pitch_shift_semitones != 0.0)
        );
        assert_eq!(p_all.macros.pitch_shift_erb, 0.0);
        assert_ne!(p_all.macros.pitch_shift_semitones, 0.0);
        assert_ne!(p_all.macros.time_stretch, 1.0);
        assert!(p_all.macros.time_stretch > 0.25);
        assert_eq!(p_all.macros.sub_lock, p_all.psycho.sub_clean_strength);
        assert_eq!(p_all.macros.blend_clash, p_all.psycho.dissonance_gravity);

        let mut p_all_erb = SculptParams::default();
        p_all_erb.macros.pitch_shift_erb = 2.0;
        apply_mutation(&mut p_all_erb, None, 0.8, 123, true);
        assert!(
            (p_all_erb.macros.pitch_shift_erb != 0.0)
                ^ (p_all_erb.macros.pitch_shift_semitones != 0.0)
        );
        assert_ne!(p_all_erb.macros.pitch_shift_erb, 2.0);
        assert_eq!(p_all_erb.macros.pitch_shift_semitones, 0.0);

        // 3. Batch --out-dir on sculpt + --prefix + --suffix + -- semaphore + --continue-on-error
        let tmp = TempDirGuard::new("batch_sep");
        let batch_dir = tmp.path.join("batch_out");
        run(&s_vec(&[
            "sculpt",
            "--out-dir",
            batch_dir.to_str().unwrap(),
            "--prefix",
            "pre_",
            "--suffix",
            "_v2",
            "--continue-on-error",
            "--max-seconds",
            "0.2",
            "--",
            "demo:corner1",
            "/nonexistent_sacredwaves_batch_input.wav",
            "demo:corner2",
        ]))
        .expect("batch sculpt with -- and --continue-on-error");
        assert!(batch_dir.join("pre_corner1_percussive_v2.wav").is_file());
        assert!(batch_dir.join("pre_corner2_polyphonic_v2.wav").is_file());
    }

    #[test]
    fn test_m3_cli_enhancements() {
        // 1. closest_match length-scaled threshold rejects unrelated short tokens
        assert_eq!(closest_match("bogus", SUBCOMMANDS, 4), None);
        assert_eq!(closest_match("--xyz", &["-h", "--help", "--json"], 4), None);
        assert_eq!(closest_match("-z", &["-h", "-v", "--help"], 4), None);
        assert_eq!(closest_match("scult", SUBCOMMANDS, 4), Some("sculpt"));
        assert_eq!(
            closest_match("--versionn", &["-h", "--help", "-v", "-V", "--version"], 4),
            Some("--version")
        );
        assert_eq!(
            closest_match("--pithc-erb", &["--pitch-erb", "--pitch-semitones"], 4),
            Some("--pitch-erb")
        );

        // 2. --layers and --only-* mapping & error code 2 on invalid names
        let mut sm = SoloMuteSelection::default();
        sm.parse_layers("body,hits").unwrap();
        assert_eq!(
            sm.resolve(None),
            LayerMask {
                tonal: true,
                transients: true,
                dust: false,
            }
        );
        sm.parse_layers("all").unwrap();
        assert_eq!(sm.resolve(None), LayerMask::default());

        let sm_only = SoloMuteSelection {
            solo_transients: true,
            ..Default::default()
        };
        assert_eq!(
            sm_only.resolve(None),
            LayerMask {
                tonal: false,
                transients: true,
                dust: false,
            }
        );
        assert_eq!(
            SoloMuteSelection::default()
                .parse_layers("bogus")
                .unwrap_err()
                .kind,
            ExitKind::Usage
        );
        assert_eq!(
            SoloMuteSelection::default()
                .parse_layers("")
                .unwrap_err()
                .kind,
            ExitKind::Usage
        );

        // 3. Squeeze ratio no-op warning
        let mut sqz_noop = SculptParams::default();
        sqz_noop.nonlinear.squeeze_amount = 0.5;
        sqz_noop.nonlinear.squeeze_ratio = 1.0;
        let warn = check_squeeze_ratio_warning(&sqz_noop).expect("squeeze no-op warning");
        assert!(warn.contains("Per-Band Squeeze > 0"));
        assert!(warn.contains("Squeeze Ratio is 1.0:1"));

        let mut sqz_layer_noop = SculptParams::default();
        sqz_layer_noop.nonlinear.body_squeeze = Some(0.4);
        sqz_layer_noop.nonlinear.squeeze_ratio = 1.0;
        assert!(check_squeeze_ratio_warning(&sqz_layer_noop).is_some());

        let mut sqz_ok = SculptParams::default();
        sqz_ok.nonlinear.squeeze_amount = 0.5;
        assert_eq!(sqz_ok.nonlinear.squeeze_ratio, 2.5);
        assert!(check_squeeze_ratio_warning(&sqz_ok).is_none());

        // 4. Chimera --write-patch emits mode="chimera" and recipe="<slug>"
        let tmp = TempDirGuard::new("m3_cli");
        let patch_out = tmp.path.join("chimera_patch.json");
        let wav_out = tmp.path.join("chimera_out.wav");
        run(&s_vec(&[
            "chimera",
            "demo:corner2",
            "demo:corner1",
            "-o",
            wav_out.to_str().unwrap(),
            "--recipe",
            "body_x_drum_hits",
            "--warmth-bias",
            "0.35",
            "--layers",
            "body,hits",
            "--max-seconds",
            "0.2",
            "--write-patch",
            patch_out.to_str().unwrap(),
            "--json",
            "-q",
        ]))
        .expect("chimera --write-patch");
        let patch_txt = fs::read_to_string(&patch_out).unwrap();
        assert!(patch_txt.contains("\"mode\": \"chimera\""));
        assert!(patch_txt.contains("\"recipe\": \"body_x_drum_hits\""));
        assert_eq!(
            presets::parse_patch_mode(&patch_txt).unwrap().as_deref(),
            Some("chimera")
        );
        let (parsed_p, parsed_c) = presets::parse_sculpt_patch_json(&patch_txt).unwrap();
        assert!((parsed_p.nonlinear.warmth_asymmetry - 0.35).abs() < 1e-12);
        assert!(parsed_c.is_some());

        // 5. format_ir_summary_json sorts tonal_tracks_sample by descending track energy
        let mut anat = DefaultMorphologyDecomposer::new()
            .decompose(&AudioBuffer::mono(44_100, vec![0.0; 2048]))
            .unwrap();
        anat.tonal.tracks = vec![
            PartialTrack {
                id: 10,
                channel: 0,
                onset_frame: 0,
                onset_phase: 0.0,
                points: vec![PartialPoint {
                    frame: 0,
                    erb_smooth: 5.0,
                    erb_drift: 0.0,
                    amp_smooth: 0.01,
                    amp_drift: 0.0,
                    inst_phase: 0.0,
                }],
            },
            PartialTrack {
                id: 20,
                channel: 0,
                onset_frame: 0,
                onset_phase: 0.0,
                points: vec![PartialPoint {
                    frame: 0,
                    erb_smooth: 5.0,
                    erb_drift: 0.0,
                    amp_smooth: 0.9,
                    amp_drift: 0.1,
                    inst_phase: 0.0,
                }],
            },
        ];
        let ir_json = format_ir_summary_json(&anat, "");
        assert!(ir_json.contains("\"tonal_tracks_sample_order\": \"descending_energy\""));
        let pos_20 = ir_json.find("\"id\": 20").unwrap();
        let pos_10 = ir_json.find("\"id\": 10").unwrap();
        assert!(pos_20 < pos_10, "higher energy track should come first");

        // 6. presets --recipes / --all / -q flags
        run(&s_vec(&["presets", "-q"])).unwrap();
        run(&s_vec(&["presets", "--recipes", "-q"])).unwrap();
        run(&s_vec(&["presets", "--all", "-q"])).unwrap();
        run(&s_vec(&["presets", "--recipes", "--json"])).unwrap();
        run(&s_vec(&["presets", "--recipes", "--full"])).unwrap();
        run(&s_vec(&["presets", "--all", "--full"])).unwrap();
        let err_both = run(&s_vec(&["presets", "--recipes", "--all"])).unwrap_err();
        assert_eq!(err_both.kind, ExitKind::Usage);

        // 7. sculpt --only-hits & --warmth-bias & --squeeze-ratio 1.0 warning
        let only_hits_wav = tmp.path.join("only_hits.wav");
        run(&s_vec(&[
            "sculpt",
            "demo:corner1",
            "-o",
            only_hits_wav.to_str().unwrap(),
            "--only-hits",
            "--warmth",
            "0.5",
            "--warmth-bias",
            "-0.25",
            "--squeeze",
            "0.5",
            "--squeeze-ratio",
            "1.0",
            "--max-seconds",
            "0.2",
            "--json",
            "-q",
        ]))
        .expect("sculpt --only-hits");
        assert!(only_hits_wav.is_file());
    }

    #[test]
    fn test_round6_cli_perfection_checks() {
        // 1. All 11 advertised audio extensions are recognized by is_audio_file
        for ext in [
            "wav", "m4a", "mp4", "flac", "aif", "aiff", "mp3", "caf", "ogg", "opus", "aac", "WAV",
            "OpUs",
        ] {
            let p = PathBuf::from(format!("fixture.{ext}"));
            assert!(is_audio_file(&p), "expected {ext} to be recognized");
        }
        assert!(!is_audio_file(Path::new("notes.txt")));
        assert!(!is_audio_file(Path::new("cache.ir")));

        // 2. Fixed-range parameters report "fixed bounds", expandable report "nominal bounds without --extreme"
        let ov_fixed = SculptOverrides {
            fracture: Some(1.5),
            ..SculptOverrides::default()
        };
        let fixed_warns = ov_fixed.collect_range_warnings(false);
        assert_eq!(fixed_warns.len(), 1);
        assert!(fixed_warns[0].contains("fixed bounds"));
        assert!(!fixed_warns[0].contains("without --extreme"));

        let ov_nom = SculptOverrides {
            pitch_erb: Some(18.0),
            ..SculptOverrides::default()
        };
        let nom_warns = ov_nom.collect_range_warnings(false);
        assert_eq!(nom_warns.len(), 1);
        assert!(nom_warns[0].contains("nominal bounds without --extreme"));

        // 3. presets <slug> --recipes restricts lookup to Chimera recipes (exit 2 on single-sound preset)
        let err_preset_as_recipe =
            run(&s_vec(&["presets", "01_unedited_rebuild", "--recipes"])).unwrap_err();
        assert_eq!(err_preset_as_recipe.kind, ExitKind::Usage);
        assert!(err_preset_as_recipe
            .message
            .contains("unknown chimera recipe"));
        run(&s_vec(&["presets", "body_x_drum_hits", "--recipes"]))
            .expect("valid recipe with --recipes");

        // 4. --warmth-bias canonical CLI flag in presets <slug> and cli_flag_for_param
        assert_eq!(cli_flag_for_param("warmth_asymmetry"), "--warmth-bias");
        let p3 = presets::find_preset("03_per_layer_squeeze_warmth").unwrap();
        let entries = collect_non_default_entries(&p3.params, None);
        assert!(entries
            .iter()
            .any(|e| e.cli_flag.starts_with("--warmth-bias ")));

        // 5. --write-patch - succeeds cleanly for sculpt, chimera, and stems
        let tmp = TempDirGuard::new("write_patch_stdout");
        run(&s_vec(&[
            "sculpt",
            "demo:corner1",
            "-o",
            tmp.path.join("s.wav").to_str().unwrap(),
            "--preset",
            "lofi",
            "--max-seconds",
            "0.2",
            "--write-patch",
            "-",
        ]))
        .expect("sculpt --write-patch -");
        run(&s_vec(&[
            "chimera",
            "demo:corner2",
            "demo:corner1",
            "-o",
            tmp.path.join("c.wav").to_str().unwrap(),
            "--recipe",
            "body_x_drum_hits",
            "--max-seconds",
            "0.2",
            "--write-patch",
            "-",
        ]))
        .expect("chimera --write-patch -");
        run(&s_vec(&[
            "stems",
            "demo:corner1",
            "--out-dir",
            tmp.path.join("stems").to_str().unwrap(),
            "--max-seconds",
            "0.2",
            "--write-patch",
            "-",
        ]))
        .expect("stems --write-patch -");
    }

    #[test]
    fn test_round8_milestone2_contracts() {
        // 1. Unified qualitative telemetry thresholds
        assert_eq!(roughness_label_for_index(0.0), "Smooth");
        assert_eq!(roughness_label_for_index(0.049), "Smooth");
        assert_eq!(roughness_label_for_index(0.05), "Mild");
        assert_eq!(roughness_label_for_index(0.149), "Mild");
        assert_eq!(roughness_label_for_index(0.15), "Gritty");
        assert_eq!(roughness_label_for_index(0.299), "Gritty");
        assert_eq!(roughness_label_for_index(0.30), "Harsh");
        assert_eq!(roughness_label_for_index(0.85), "Harsh");

        assert_eq!(spread_label_for_erb(0.5), "Focused");
        assert_eq!(spread_label_for_erb(2.49), "Focused");
        assert_eq!(spread_label_for_erb(2.5), "Balanced");
        assert_eq!(spread_label_for_erb(5.99), "Balanced");
        assert_eq!(spread_label_for_erb(6.0), "Wide");

        // 2. cli_flag_for_param & format_ranges_table & collect_non_default_entries
        assert_eq!(
            cli_flag_for_param("tonal_nonlinear"),
            "--body-fx / --tonal-nl"
        );
        assert_eq!(
            cli_flag_for_param("transient_nonlinear"),
            "--hits-fx / --transient-nl"
        );
        assert_eq!(
            cli_flag_for_param("dust_nonlinear"),
            "--dust-fx / --dust-nl"
        );
        assert_eq!(cli_flag_for_param("warmth_asymmetry"), "--warmth-bias");
        assert_eq!(cli_flag_for_param("dissonance_gravity"), "--blend-clash");
        assert_eq!(cli_flag_for_param("blend_clash"), "--blend-clash");
        assert_eq!(cli_flag_for_param("roughness_boost"), "--grit");
        assert_eq!(cli_flag_for_param("sub_clean_strength"), "--sub-lock");
        assert_eq!(cli_flag_for_param("sub_lock"), "--sub-lock");

        let ranges = format_ranges_table();
        assert!(ranges.contains(
            "PARAMETER RANGES (CLI flag | What it does | JSON key | nominal -> --extreme):"
        ));
        assert!(ranges.contains("--body-fx / --tonal-nl"));
        assert!(ranges.contains("Body Stage 4 FX mix"));
        assert!(ranges.contains("(JSON: nonlinear.tonal_nonlinear)"));
        assert!(ranges.contains("--hits-fx / --transient-nl"));
        assert!(ranges.contains("Hits Stage 4 FX mix"));
        assert!(ranges.contains("(JSON: nonlinear.transient_nonlinear)"));
        assert!(ranges.contains("--dust-fx / --dust-nl"));
        assert!(ranges.contains("Dust Stage 4 FX mix"));
        assert!(ranges.contains("(JSON: nonlinear.dust_nonlinear)"));
        assert!(ranges.contains("--blend-clash, --dissonance"));
        assert!(ranges.contains("Chord smooth <-> clash"));
        assert!(ranges.contains("(JSON: psycho.dissonance_gravity ↔ macros.blend_clash)"));
        assert!(ranges.contains("--grit, --roughness"));
        assert!(ranges.contains("--sub-lock, --sub-clean"));
        assert!(ranges.contains("(JSON: psycho.sub_clean_strength ↔ macros.sub_lock)"));

        let mut p = SculptParams::default();
        p.nonlinear.tonal_nonlinear = 0.6;
        p.nonlinear.transient_nonlinear = 0.4;
        p.nonlinear.dust_nonlinear = 0.2;
        p.nonlinear.preserve_transient_crest = true;
        p.nonlinear.warmth_asymmetry = -0.3;
        p.psycho.dissonance_gravity = 0.25;
        p.psycho.roughness_boost = 0.5;
        p.psycho.sub_clean_strength = 0.9;
        let entries = collect_non_default_entries(&p, None);
        let flags: Vec<&str> = entries.iter().map(|e| e.cli_flag.as_str()).collect();
        assert!(flags.contains(&"--body-fx 0.6"));
        assert!(flags.contains(&"--hits-fx 0.4"));
        assert!(flags.contains(&"--dust-fx 0.2"));
        assert!(flags.contains(&"--bypass-hits-squeeze"));
        assert!(flags.contains(&"--warmth-bias -0.3"));
        assert!(flags.contains(&"--blend-clash 0.25"));
        assert!(flags.contains(&"--grit 0.5"));
        assert!(flags.contains(&"--sub-lock 0.9"));

        // 3. Preset aliases and summary singular/plural alias rendering
        assert_eq!(
            aliases_for_slug("07_psycho_dissonance_sublock"),
            &["chord_sublock", "sublock"]
        );
        let summary = format_presets_summary();
        assert!(summary.contains("[alias: unedited]"));
        assert!(summary.contains("[aliases: chord_sublock, sublock]"));

        // 4. --body-fx, --hits-fx, --dust-fx work in sculpt, chimera, and stems
        let mut ov = SculptOverrides::default();
        let flag_args = s_vec(&["--body-fx", "0.7", "--hits-fx", "0.5", "--dust-fx", "0.3"]);
        let mut idx = 0;
        while idx < flag_args.len() {
            assert!(ov
                .try_parse_flag(&flag_args[idx], &flag_args, &mut idx, false)
                .unwrap());
            idx += 1;
        }
        assert_eq!(ov.tonal_nl, Some(0.7));
        assert_eq!(ov.transient_nl, Some(0.5));
        assert_eq!(ov.dust_nl, Some(0.3));

        let tmp = TempDirGuard::new("r8_m2_fx_aliases");
        let s_wav = tmp.path.join("s.wav");
        let s_patch = tmp.path.join("s.json");
        run(&s_vec(&[
            "sculpt",
            "demo:corner1",
            "-o",
            s_wav.to_str().unwrap(),
            "--body-fx",
            "0.8",
            "--hits-fx",
            "0.4",
            "--dust-fx",
            "0.2",
            "--max-seconds",
            "0.15",
            "--write-patch",
            s_patch.to_str().unwrap(),
            "-q",
        ]))
        .expect("sculpt with --body-fx/--hits-fx/--dust-fx");
        let (sp, _) =
            presets::parse_sculpt_patch_json(&fs::read_to_string(&s_patch).unwrap()).unwrap();
        assert!((sp.nonlinear.tonal_nonlinear - 0.8).abs() < 1e-12);
        assert!((sp.nonlinear.transient_nonlinear - 0.4).abs() < 1e-12);
        assert!((sp.nonlinear.dust_nonlinear - 0.2).abs() < 1e-12);

        let c_wav = tmp.path.join("c.wav");
        run(&s_vec(&[
            "chimera",
            "demo:corner2",
            "demo:corner1",
            "-o",
            c_wav.to_str().unwrap(),
            "--body-fx",
            "0.6",
            "--hits-fx",
            "0.3",
            "--dust-fx",
            "0.1",
            "--max-seconds",
            "0.15",
            "-q",
        ]))
        .expect("chimera with --body-fx/--hits-fx/--dust-fx");
        assert!(c_wav.is_file());

        let stems_dir = tmp.path.join("stems");
        run(&s_vec(&[
            "stems",
            "demo:corner1",
            "--out-dir",
            stems_dir.to_str().unwrap(),
            "--body-fx",
            "0.5",
            "--hits-fx",
            "0.5",
            "--dust-fx",
            "0.5",
            "--max-seconds",
            "0.15",
            "-q",
        ]))
        .expect("stems with --body-fx/--hits-fx/--dust-fx");
        assert!(stems_dir.join("corner1_percussive_body.wav").is_file());
    }

    #[test]
    fn test_round9_milestone2_contracts() {
        // 1. format_ranges_table documents mirrored JSON keys cleanly
        let ranges = format_ranges_table();
        assert!(ranges.contains("(JSON: psycho.dissonance_gravity ↔ macros.blend_clash)"));
        assert!(ranges.contains("(JSON: psycho.sub_clean_strength ↔ macros.sub_lock)"));

        // 2. --preserve-transients / --no-preserve-transients & --no-bypass-hits-fx symmetry
        let tmp = TempDirGuard::new("r9_m2_symmetry");

        // 2a. --preset 03_per_layer_squeeze_warmth --no-preserve-transients restores transient_nonlinear=1.0 & clears preserve_transient_crest
        let p_no_preserve = tmp.path.join("no_preserve.json");
        run(&s_vec(&[
            "sculpt",
            "demo:corner1",
            "-o",
            tmp.path.join("a.wav").to_str().unwrap(),
            "--preset",
            "03_per_layer_squeeze_warmth",
            "--no-preserve-transients",
            "--max-seconds",
            "0.1",
            "--write-patch",
            p_no_preserve.to_str().unwrap(),
            "-q",
        ]))
        .expect("sculpt --no-preserve-transients");
        let (sp, _) =
            presets::parse_sculpt_patch_json(&fs::read_to_string(&p_no_preserve).unwrap()).unwrap();
        assert!(!sp.nonlinear.preserve_transient_crest);
        assert!((sp.nonlinear.transient_nonlinear - 1.0).abs() < 1e-12);

        // 2b. --no-bypass-hits-fx behaves identically to --no-preserve-transients
        let p_no_bypass_fx = tmp.path.join("no_bypass_fx.json");
        run(&s_vec(&[
            "sculpt",
            "demo:corner1",
            "-o",
            tmp.path.join("b.wav").to_str().unwrap(),
            "--preset",
            "03_per_layer_squeeze_warmth",
            "--no-bypass-hits-fx",
            "--max-seconds",
            "0.1",
            "--write-patch",
            p_no_bypass_fx.to_str().unwrap(),
            "-q",
        ]))
        .expect("sculpt --no-bypass-hits-fx");
        let (sp_fx, _) =
            presets::parse_sculpt_patch_json(&fs::read_to_string(&p_no_bypass_fx).unwrap())
                .unwrap();
        assert!(!sp_fx.nonlinear.preserve_transient_crest);
        assert!((sp_fx.nonlinear.transient_nonlinear - 1.0).abs() < 1e-12);

        // 2c. --no-bypass-hits-squeeze toggles only preserve_transient_crest, leaving transient_nonlinear == 0.0
        let p_no_bypass_sqz = tmp.path.join("no_bypass_sqz.json");
        run(&s_vec(&[
            "sculpt",
            "demo:corner1",
            "-o",
            tmp.path.join("c.wav").to_str().unwrap(),
            "--preset",
            "03_per_layer_squeeze_warmth",
            "--no-bypass-hits-squeeze",
            "--max-seconds",
            "0.1",
            "--write-patch",
            p_no_bypass_sqz.to_str().unwrap(),
            "-q",
        ]))
        .expect("sculpt --no-bypass-hits-squeeze");
        let (sp_sqz, _) =
            presets::parse_sculpt_patch_json(&fs::read_to_string(&p_no_bypass_sqz).unwrap())
                .unwrap();
        assert!(!sp_sqz.nonlinear.preserve_transient_crest);
        assert!((sp_sqz.nonlinear.transient_nonlinear - 0.0).abs() < 1e-12);

        // 2d. --preserve-transients --no-preserve-transients cancels transient_nl=0.0 and restores 1.0 if preset was 0.0
        let mut ov = SculptOverrides::default();
        let args_pair = s_vec(&["--preserve-transients", "--no-preserve-transients"]);
        let mut idx = 0;
        while idx < args_pair.len() {
            assert!(ov
                .try_parse_flag(&args_pair[idx], &args_pair, &mut idx, false)
                .unwrap());
            idx += 1;
        }
        let mut p_pair = presets::find_preset("03_per_layer_squeeze_warmth")
            .unwrap()
            .params;
        ov.apply_to(&mut p_pair);
        assert!(!p_pair.nonlinear.preserve_transient_crest);
        assert!((p_pair.nonlinear.transient_nonlinear - 1.0).abs() < 1e-12);

        // 2e. --no-preserve-transients --hits-fx 0 keeps transient_nonlinear=0.0
        let mut ov_zero = SculptOverrides::default();
        let args_zero = s_vec(&["--no-preserve-transients", "--hits-fx", "0"]);
        let mut idx = 0;
        while idx < args_zero.len() {
            assert!(ov_zero
                .try_parse_flag(&args_zero[idx], &args_zero, &mut idx, false)
                .unwrap());
            idx += 1;
        }
        let mut p_zero = SculptParams::default();
        ov_zero.apply_to(&mut p_zero);
        assert!(!p_zero.nonlinear.preserve_transient_crest);
        assert!((p_zero.nonlinear.transient_nonlinear - 0.0).abs() < 1e-12);

        // 2f. --no-bypass-hits-fx accepted in chimera and stems too
        let c_wav = tmp.path.join("chimera.wav");
        run(&s_vec(&[
            "chimera",
            "demo:corner2",
            "demo:corner1",
            "-o",
            c_wav.to_str().unwrap(),
            "--no-bypass-hits-fx",
            "--max-seconds",
            "0.1",
            "-q",
        ]))
        .expect("chimera --no-bypass-hits-fx");
        assert!(c_wav.is_file());

        let stems_dir = tmp.path.join("stems_nb");
        run(&s_vec(&[
            "stems",
            "demo:corner1",
            "--out-dir",
            stems_dir.to_str().unwrap(),
            "--no-bypass-hits-fx",
            "--max-seconds",
            "0.1",
            "-q",
        ]))
        .expect("stems --no-bypass-hits-fx");
        assert!(stems_dir.join("corner1_percussive_hits.wav").is_file());
    }

    #[test]
    fn test_round13_milestone_b_contracts() {
        // 1. reflect_into_range reflects negative/overshoot deltas into [min, max]
        assert!((reflect_into_range(-0.25, 0.0, 1.0) - 0.25).abs() < 1e-12);
        assert!((reflect_into_range(1.3, 0.0, 1.0) - 0.7).abs() < 1e-12);
        assert!((reflect_into_range(0.4, 0.0, 1.0) - 0.4).abs() < 1e-12);

        // 2. apply_mutation on default SculptParams + ChimeraParams with seed 42 reflects 0.0-anchored fields
        let mut sp = SculptParams {
            extreme_physics: true,
            ..SculptParams::default()
        };
        let mut cp = ChimeraParams {
            extreme_physics: true,
            ..ChimeraParams::default()
        };
        apply_mutation(&mut sp, Some(&mut cp), 0.5, 42, true);
        assert!(cp.body_from_donor > 0.0, "body_from_donor should be > 0");
        assert!(cp.drift_from_donor > 0.0, "drift_from_donor should be > 0");
        assert!(
            cp.transients_from_donor > 0.0,
            "transients_from_donor should be > 0"
        );
        assert!(cp.dust_from_donor > 0.0, "dust_from_donor should be > 0");

        // 3. Proportional typo-suggestion cap rejects unrelated slugs while preserving real typos
        let err_unrelated = unknown_preset_error("unknown_slug");
        assert!(
            !err_unrelated
                .hint
                .as_deref()
                .unwrap_or("")
                .contains("did you mean"),
            "unrelated slug should not suggest a preset, got: {:?}",
            err_unrelated.hint
        );
        for (typo, expected) in [
            ("vhs_woble", "vhs_wobble"),
            ("glss_bell", "glass_bell"),
            ("cassete", "cassette"),
            ("lofi_casete", "lofi_cassette"),
            ("02_inharmonic_glas_bell", "02_inharmonic_glass_bell"),
        ] {
            let e = unknown_preset_error(typo);
            assert!(
                e.hint.as_deref().unwrap_or("").contains(expected),
                "typo '{typo}' should suggest '{expected}', got: {:?}",
                e.hint
            );
        }
        let rec_err = unknown_recipe_error("body_x_drum_hit");
        assert!(rec_err
            .hint
            .as_deref()
            .unwrap_or("")
            .contains("body_x_drum_hits"));

        // 4. format_cli_error_json_with_warnings preserves 1-arg schema when warnings empty, appends warnings otherwise
        let err = CliError::usage("bad arg", Some("try --help".to_string()));
        assert_eq!(
            format_cli_error_json_with_warnings(&err, &[]),
            format_cli_error_json(&err)
        );
        let with_warn = format_cli_error_json_with_warnings(&err, &["clamped value".to_string()]);
        assert!(with_warn.contains(r#""warnings":["clamped value"]"#));

        // 5. --grit alias parsed into roughness across SculptOverrides and accepted by sculpt/chimera/stems
        let mut ov = SculptOverrides::default();
        let grit_args = s_vec(&["--grit", "0.42"]);
        let mut idx = 0;
        assert!(ov
            .try_parse_flag(&grit_args[0], &grit_args, &mut idx, true)
            .unwrap());
        assert_eq!(ov.roughness, Some(0.42));

        let tmp = TempDirGuard::new("r13_grit");
        let grit_wav = tmp.path.join("grit.wav");
        let grit_patch = tmp.path.join("grit.json");
        run(&s_vec(&[
            "sculpt",
            "demo:corner1",
            "-o",
            grit_wav.to_str().unwrap(),
            "--grit",
            "0.35",
            "--max-seconds",
            "0.1",
            "--write-patch",
            grit_patch.to_str().unwrap(),
            "-q",
        ]))
        .expect("sculpt --grit");
        let (gp, _) =
            presets::parse_sculpt_patch_json(&fs::read_to_string(&grit_patch).unwrap()).unwrap();
        assert!((gp.psycho.roughness_boost - 0.35).abs() < 1e-12);

        // 6. format_macro_profile_json includes all 15 ExtractedMacroProfile fields (incl. sub_cutoff_hz: 100.0)
        let prof = ExtractedMacroProfile {
            tonal_energy_ratio: 0.5,
            transient_density_hz: 1.5,
            transient_energy_ratio: 0.3,
            dust_energy_ratio: 0.2,
            mean_erb_centroid: 8.0,
            mean_centroid_hz: 440.0,
            drift_volatility: 0.01,
            roughness_index: 0.05,
            sub_bass_ratio: 0.15,
            spectral_spread_erb: 3.0,
            band_energy_histogram: vec![0.25, 0.75],
            band_loudness_histogram: vec![0.5, 1.0],
            significant_partial_count: 4,
            sub_lr_correlation: 0.9,
        };
        let prof_json = format_macro_profile_json(&prof, "  ");
        for key in [
            "\"tonal_energy_ratio\":",
            "\"transient_density_hz\":",
            "\"transient_energy_ratio\":",
            "\"dust_energy_ratio\":",
            "\"mean_erb_centroid\":",
            "\"mean_centroid_hz\":",
            "\"drift_volatility\":",
            "\"roughness_index\":",
            "\"sub_bass_ratio\":",
            "\"sub_cutoff_hz\": 100.0",
            "\"spectral_spread_erb\":",
            "\"significant_partial_count\":",
            "\"sub_lr_correlation\":",
            "\"band_energy_histogram\":",
            "\"band_loudness_histogram\":",
        ] {
            assert!(prof_json.contains(key), "missing key {key} in {prof_json}");
        }
    }

    #[test]
    fn test_round20_cli_double_dash_and_solo_tips() {
        // 1. Solo tips appear in presets summary and help text
        let summary = format_presets_summary();
        assert!(summary.contains("--only-body (--solo body)"));
        assert!(summary.contains("--only-hits (--solo hits)"));
        assert!(summary.contains("--only-dust (--solo dust)"));
        assert!(summary.contains("at full natural level"));

        // 2. has_json_flag / has_quiet_flag stop at `--`
        assert!(!has_json_flag(&s_vec(&["analyze", "--", "--json"])));
        assert!(!has_quiet_flag(&s_vec(&["analyze", "--", "-q"])));
        assert!(!has_quiet_flag(&s_vec(&["analyze", "--", "--quiet"])));
        assert!(has_json_flag(&s_vec(&[
            "analyze",
            "--json",
            "--",
            "-leading.wav"
        ])));
        assert!(has_quiet_flag(&s_vec(&[
            "analyze",
            "-q",
            "--",
            "-leading.wav"
        ])));

        // 3. sanitize_filename_stem preserves leading-dash names without confusing them with stdin '-'
        assert_eq!(sanitize_filename_stem("-leading.wav"), "-leading");
        assert_eq!(sanitize_filename_stem("-cache.swir"), "-cache");
        assert_eq!(sanitize_filename_stem("-"), "stdin");

        // 4. Real leading-dash audio and .swir files work across analyze, sculpt, chimera, stems, and inspect-ir via `--`
        let tmp = TempDirGuard::new("r20_dash");
        let audio = demo_fixtures::load_demo_corner("demo:corner1_percussive").unwrap();
        let short_audio = trim_audio(audio, Some(0.15)).unwrap();
        let lead_host = tmp.path.join("-leading_host.wav");
        let lead_donor = tmp.path.join("-leading_donor.wav");
        audio_io::save_wav(&lead_host, &short_audio, ExportBitDepth::Pcm16).unwrap();
        audio_io::save_wav(&lead_donor, &short_audio, ExportBitDepth::Pcm16).unwrap();

        let prev_dir = env::current_dir().unwrap();
        struct DirGuard(PathBuf);
        impl Drop for DirGuard {
            fn drop(&mut self) {
                let _ = env::set_current_dir(&self.0);
            }
        }
        let _dir_guard = DirGuard(prev_dir);
        env::set_current_dir(&tmp.path).unwrap();

        // analyze -- -leading_host.wav --export-ir -cache.swir (export-ir flag before `--`)
        run(&s_vec(&[
            "analyze",
            "--export-ir",
            "-cache.swir",
            "-q",
            "--",
            "-leading_host.wav",
        ]))
        .expect("analyze -- -leading_host.wav");
        assert!(tmp.path.join("-cache.swir").is_file());

        // inspect-ir -- -cache.swir
        run(&s_vec(&["inspect-ir", "-q", "--", "-cache.swir"])).expect("inspect-ir -- -cache.swir");

        // sculpt -o -out.wav -- -leading_host.wav
        run(&s_vec(&[
            "sculpt",
            "-o",
            "-out.wav",
            "-q",
            "--",
            "-leading_host.wav",
        ]))
        .expect("sculpt -o -out.wav -- -leading_host.wav");
        assert!(tmp.path.join("-out.wav").is_file());

        // chimera -o -chimera.wav -- -leading_host.wav -leading_donor.wav
        run(&s_vec(&[
            "chimera",
            "-o",
            "-chimera.wav",
            "-q",
            "--",
            "-leading_host.wav",
            "-leading_donor.wav",
        ]))
        .expect("chimera -- -leading_host.wav -leading_donor.wav");
        assert!(tmp.path.join("-chimera.wav").is_file());

        // stems --out-dir -stems -- -leading_host.wav
        run(&s_vec(&[
            "stems",
            "--out-dir",
            "-stems",
            "-q",
            "--",
            "-leading_host.wav",
        ]))
        .expect("stems -- -leading_host.wav");
        assert!(tmp
            .path
            .join("-stems")
            .join("-leading_host_body.wav")
            .is_file());
    }

    #[test]
    fn test_round22_cli_boolean_eq_and_write_patch_preset() {
        // 1. normalize_args preserves --<bool_flag>=<val> and -<bool>=<val>, while splitting value flags
        let norm = normalize_args(&s_vec(&[
            "sculpt",
            "--extreme=true",
            "--bypass-ceiling=false",
            "--export-stems=out_stems",
            "--load-ir=cache.swir",
            "--bit-depth=16",
            "-q=true",
            "-o=out.wav",
            "--",
            "--fast=true",
        ]));
        assert_eq!(
            norm,
            vec![
                "sculpt",
                "--extreme=true",
                "--bypass-ceiling=false",
                "--export-stems",
                "out_stems",
                "--load-ir",
                "cache.swir",
                "--bit-depth",
                "16",
                "-q=true",
                "-o",
                "out.wav",
                "--",
                "--fast=true",
            ]
        );

        // 2. Boolean flags with =val fail with ExitKind::Usage and explicit message
        for args in [
            vec!["--version=1"],
            vec!["analyze", "--fast=true", "demo:corner1"],
            vec!["analyze", "--json=true", "demo:corner1"],
            vec!["analyze", "-q=true", "demo:corner1"],
            vec!["sculpt", "--extreme=true", "demo:corner1", "-o", "a.wav"],
            vec![
                "sculpt",
                "--bypass-ceiling=false",
                "demo:corner1",
                "-o",
                "a.wav",
            ],
            vec!["presets", "--recipes=foo"],
            vec!["presets", "--full=1"],
            vec!["torture-suite", "--synthetic=true"],
            vec!["serve", "--open=1"],
        ] {
            let n = normalize_args(&s_vec(&args));
            let err = run(&n).unwrap_err();
            assert_eq!(err.kind, ExitKind::Usage, "expected exit 2 for {args:?}");
            assert!(
                err.message.contains("does not take a value"),
                "expected 'does not take a value' for {args:?}, got: {}",
                err.message
            );
        }

        // 3. format_patch_json includes "preset" when provided and omits it when None
        let p = SculptParams::default();
        let with_preset = format_patch_json(
            &p,
            None,
            None,
            Some("07_psycho_dissonance_sublock"),
            Some(LayerMask::default()),
        );
        assert!(with_preset.contains("\"preset\": \"07_psycho_dissonance_sublock\""));
        let without_preset = format_patch_json(&p, None, None, None, Some(LayerMask::default()));
        assert!(!without_preset.contains("\"preset\""));
    }

    #[test]
    fn test_round29_cli_milestone_b_units() {
        // 1. Item 2: format_presets_summary appends Body -> Hits -> Dust Isolation note without "LayerMask solo"
        let summary = format_presets_summary();
        assert!(summary.contains(
            "Note (Body -> Hits -> Dust Isolation): 05_body_only, 06b_hits_only, and 06_dust_only"
        ));
        assert!(summary.contains("via LayerMask on top of any --preset"));
        assert!(!summary.contains("LayerMask solo"));

        // 2. Item 5: expand_batch_inputs recursive, multi-dir scoping, and skipped-subfolder warning
        let tmp = TempDirGuard::new("r29_batch");
        let pack = tmp.path.join("pack");
        let kicks = pack.join("kicks");
        let snares = pack.join("snares");
        fs::create_dir_all(&kicks).unwrap();
        fs::create_dir_all(&snares).unwrap();
        fs::write(pack.join("top.wav"), b"stub").unwrap();
        fs::write(kicks.join("01.wav"), b"stub").unwrap();
        fs::write(snares.join("01.wav"), b"stub").unwrap();

        let non_rec = expand_batch_inputs(&[pack.to_string_lossy().to_string()], false).unwrap();
        assert_eq!(non_rec.items.len(), 1);
        assert_eq!(non_rec.items[0].rel_dir, PathBuf::new());
        assert_eq!(non_rec.warnings.len(), 1);
        assert!(non_rec.warnings[0].contains("2 skipped subdirectories (kicks, snares)"));
        assert!(non_rec.warnings[0].contains("-r / --recursive"));

        let rec = expand_batch_inputs(&[pack.to_string_lossy().to_string()], true).unwrap();
        assert_eq!(rec.items.len(), 3);
        assert!(rec.warnings.is_empty());
        assert_eq!(rec.items[0].rel_dir, PathBuf::new());
        assert_eq!(rec.items[1].rel_dir, PathBuf::from("kicks"));
        assert_eq!(rec.items[2].rel_dir, PathBuf::from("snares"));

        // Multi-dir with duplicate directory basename disambiguation
        let a_kicks = tmp.path.join("a").join("kicks");
        let b_kicks = tmp.path.join("b").join("kicks");
        fs::create_dir_all(&a_kicks).unwrap();
        fs::create_dir_all(&b_kicks).unwrap();
        fs::write(a_kicks.join("01.wav"), b"stub").unwrap();
        fs::write(b_kicks.join("01.wav"), b"stub").unwrap();
        let multi = expand_batch_inputs(
            &[
                a_kicks.to_string_lossy().to_string(),
                b_kicks.to_string_lossy().to_string(),
            ],
            false,
        )
        .unwrap();
        assert_eq!(multi.items.len(), 2);
        assert_eq!(multi.items[0].rel_dir, PathBuf::from("kicks"));
        assert_eq!(multi.items[1].rel_dir, PathBuf::from("kicks_2"));

        // 3. Item 7: maybe_auto_promote_float32 routes into warnings under json_output
        let mut json_warns = Vec::new();
        let mut bd = ExportBitDepth::Pcm24;
        maybe_auto_promote_float32(true, &mut bd, false, true, true, &mut json_warns);
        assert_eq!(bd, ExportBitDepth::Float32);
        assert_eq!(json_warns.len(), 1);
        assert!(json_warns[0].contains("auto-promoting WAV export to 32-bit Float"));

        // 4. Item 11: SculptOverrides echoes exact flag alias passed
        for (flag, expected) in [
            ("--sub-lock", "--sub-lock value 2"),
            ("--sub-clean", "--sub-clean value 2"),
            ("--dissonance", "--dissonance value 2"),
            ("--blend-clash", "--blend-clash value 2"),
            ("--grit", "--grit value 9"),
            ("--roughness", "--roughness value 9"),
        ] {
            let mut ov = SculptOverrides::default();
            let val = if flag == "--grit" || flag == "--roughness" {
                "9"
            } else {
                "2"
            };
            let args = s_vec(&[flag, val]);
            let mut i = 0;
            assert!(ov.try_parse_flag(&args[0], &args, &mut i, true).unwrap());
            let warns = ov.collect_range_warnings(false);
            assert_eq!(warns.len(), 1);
            assert!(
                warns[0].contains(expected),
                "expected '{expected}' in '{}'",
                warns[0]
            );
        }
    }
}

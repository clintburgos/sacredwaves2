//! Command-line interface and local workbench launcher for SacredWaves deterministic audio sculpting.

use std::env;
use std::fs;
use std::io::{self, Read};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::thread;
use std::time::{Duration, Instant};

use sacredwaves_core::audio_io;
use sacredwaves_core::demo_fixtures;
use sacredwaves_core::presets::{self, ParamRange};
use sacredwaves_core::workbench_server;
use sacredwaves_core::{
    AlignmentMode, AnatomyOperator, AudioBuffer, ChimeraComposer, ChimeraParams,
    DefaultChimeraComposer, DefaultMacroExtractor, DefaultMorphologyDecomposer, ExportBitDepth,
    LayerMask, MacroExtractor, MorphologyDecomposer, PhaseCoherentSynthesizer, SculptParams,
    SoundAnatomy, SynthesizeResult, UnifiedAnatomyOperator,
};

const VERSION_STR: &str = concat!("sacredwaves ", env!("CARGO_PKG_VERSION"));
const DBFS_FLOOR: f64 = -300.0;

const SUBCOMMANDS: &[&str] = &[
    "analyze",
    "sculpt",
    "chimera",
    "presets",
    "stems",
    "demo",
    "torture-suite",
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
    per_channel: Vec<ChannelMetrics>,
}

struct ResolvedCorner {
    slug: &'static str,
    input_spec: String,
}

struct ManifestFixture {
    slug: String,
    path: String,
    sample_rate: u32,
    channels: usize,
    duration_sec: f64,
    transient_count: usize,
    partial_count: usize,
}

struct ManifestRender {
    category: String,
    corner: String,
    preset: String,
    output_path: String,
    duration_sec: f64,
    rms: f64,
    peak: f64,
    rms_dbfs: f64,
    peak_dbfs: f64,
    ceiling_samples: usize,
    transient_count: usize,
    render_ms: u128,
}

struct StemRenderInfo {
    layer: &'static str,
    output_path: String,
    metrics: AudioMetrics,
    ceiling_samples: usize,
}

struct DemoRenderInfo {
    name: &'static str,
    source: &'static str,
    preset: &'static str,
    output_path: String,
    metrics: AudioMetrics,
    ceiling_samples: usize,
    render_ms: u128,
}

const TORTURE_PRESET_SLUGS: &[&str] = &[
    "01_unedited_rebuild",
    "02_inharmonic_glass_bell",
    "03_per_layer_squeeze_warmth",
    "04_digital_fracture",
    "05_body_only",
    "06_dust_only",
    "07_psycho_dissonance_sublock",
];

fn main() {
    let raw_args: Vec<String> = env::args().collect();
    let args = normalize_args(&raw_args[1..]);
    if let Err(err) = run(&args) {
        eprintln!("error: {}", err.message);
        if let Some(hint) = err.hint {
            eprintln!("hint: {hint}");
        }
        process::exit(err.kind as i32);
    }
}

fn normalize_args(raw: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(raw.len());
    for arg in raw {
        if arg.starts_with("--") && arg != "--" {
            if let Some((flag, val)) = arg.split_once('=') {
                out.push(flag.to_string());
                out.push(val.to_string());
                continue;
            }
        } else if arg.starts_with('-') && !arg.starts_with("--") && arg.len() >= 3 {
            let bytes = arg.as_bytes();
            if bytes[1].is_ascii_alphabetic() && bytes[2] == b'=' {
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
    let mut best: Option<(&'a str, usize)> = None;
    for &cand in candidates {
        let d = levenshtein(&q, &cand.to_ascii_lowercase());
        if d <= max_dist {
            match best {
                Some((_, best_d)) if d >= best_d => {}
                _ => best = Some((cand, d)),
            }
        }
    }
    best.map(|(cand, _)| cand)
}

fn unknown_flag_error(flag: &str, subcmd: &str, valid_flags: &[&str]) -> CliError {
    let hint = match closest_match(flag, valid_flags, 4) {
        Some(sug) => format!("did you mean '{sug}'? run 'sacredwaves {subcmd} --help'"),
        None => format!("run 'sacredwaves {subcmd} --help' for valid options"),
    };
    CliError::usage(format!("unknown flag '{flag}' for '{subcmd}'"), Some(hint))
}

const PRESET_ALIASES: &[(&str, &str)] = &[
    ("unedited", "01_unedited_rebuild"),
    ("glass_bell", "02_inharmonic_glass_bell"),
    ("squeeze_warmth", "03_per_layer_squeeze_warmth"),
    ("fracture", "04_digital_fracture"),
    ("body_only", "05_body_only"),
    ("dust_only", "06_dust_only"),
    ("hits_only", "06b_hits_only"),
    ("transients_only", "06b_hits_only"),
    ("sublock", "07_psycho_dissonance_sublock"),
    ("extreme_glass", "08_extreme_glass_fracture"),
    ("lofi_cassette", "09_dusty_lofi_cassette"),
    ("clean_sub", "10_clean_sub_phone_bass"),
    ("shimmer_polish", "11_shimmer_chord_polish"),
];

fn resolve_cli_preset(name: &str) -> Option<presets::PresetSpec> {
    if let Some(spec) = presets::find_preset(name) {
        return Some(spec);
    }
    let normalized = name.trim().to_ascii_lowercase().replace('-', "_");
    for &(alias, target_slug) in PRESET_ALIASES {
        if alias == normalized {
            return presets::find_preset(target_slug);
        }
    }
    None
}

fn unknown_preset_error(name: &str) -> CliError {
    let all = presets::builtin_presets();
    let mut candidates: Vec<&str> = Vec::with_capacity(all.len() * 3 + PRESET_ALIASES.len());
    for p in &all {
        candidates.push(p.slug);
        if let Some((_, tail)) = p.slug.split_once('_') {
            candidates.push(tail);
        }
        candidates.push(p.name);
    }
    for &(alias, _) in PRESET_ALIASES {
        candidates.push(alias);
    }
    let hint = match closest_match(name, &candidates, 8) {
        Some(sug) => format!("did you mean '{sug}'? run 'sacredwaves presets' to list all presets"),
        None => "run 'sacredwaves presets' to list all built-in presets".to_string(),
    };
    CliError::usage(format!("unknown preset '{name}'"), Some(hint))
}

fn unknown_recipe_error(name: &str) -> CliError {
    let all = presets::builtin_chimera_recipes();
    let mut candidates: Vec<&str> = Vec::with_capacity(all.len() * 2);
    for r in &all {
        candidates.push(r.slug);
        candidates.push(r.name);
    }
    let hint = match closest_match(name, &candidates, 8) {
        Some(sug) => format!("did you mean '{sug}'? run 'sacredwaves presets' to list all recipes"),
        None => "run 'sacredwaves presets' to list all built-in chimera recipes".to_string(),
    };
    CliError::usage(format!("unknown chimera recipe '{name}'"), Some(hint))
}

fn run(args: &[String]) -> Result<(), CliError> {
    if args.is_empty() {
        return Err(CliError::usage(
            "missing subcommand",
            Some("run 'sacredwaves --help' to list available commands".to_string()),
        ));
    }

    match args[0].as_str() {
        "-V" | "--version" | "version" => {
            if args.len() > 1 {
                return Err(CliError::usage(
                    format!("unexpected argument '{}' after '{}'", args[1], args[0]),
                    Some("usage: sacredwaves --version".to_string()),
                ));
            }
            println!("{VERSION_STR}");
            Ok(())
        }
        "-h" | "--help" => {
            print_top_help();
            Ok(())
        }
        "help" => {
            if args.len() == 1 {
                print_top_help();
                Ok(())
            } else if args.len() == 2 {
                print_subcommand_help(&args[1])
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
        "serve" => cmd_serve(&args[1..]),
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
    println!(
        "\
{VERSION_STR} — deterministic zero-AI inner-ear audio decomposition & sculpting CLI

USAGE:
    sacredwaves <COMMAND> [OPTIONS]

COMMANDS:
    analyze         Decompose audio into 3-morphology IR and print macro telemetry
    sculpt          Apply preset, JSON patch, and macro/nonlinear/psychoacoustic sculpting
    chimera         Cross-graft donor morphology onto host audio with full sculpting
    presets         List built-in presets, chimera recipes, and parameter bounds
    stems           Decompose audio and export Body, Hits, and Dust WAV stems
    demo            Render the 5-file built-in demo showcase (< 3s, no files needed)
    torture-suite   Render the 4-corner benchmark suite + manifest.json
    serve           Start the local zero-framework HTTP workbench server
    help            Show top-level or per-subcommand help
    version         Print version information

OPTIONS:
    -h, --help      Print help (use 'sacredwaves help <command>' for details)
    -V, --version   Print version

BUILT-IN DEMO URIS:
    demo:corner1_percussive   demo:corner2_polyphonic
    demo:corner3_microtexture demo:corner4_subbass"
    );
}

fn format_ranges_table() -> String {
    let normal = presets::parameter_ranges(false);
    let extreme = presets::parameter_ranges(true);
    let mut out = String::from("PARAMETER RANGES (nominal -> --extreme):\n");
    for (n, e) in normal.iter().zip(extreme.iter()) {
        out.push_str(&format!(
            "    {:<22} [{:.2} .. {:.2}]  (extreme: [{:.2} .. {:.2}], step {:.2})\n",
            n.name, n.min, n.max, e.min, e.max, n.step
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
        out.push_str(&format!(
            "    {:<28} {}{} — {}\n",
            p.slug, p.name, ext, p.description
        ));
    }
    out
}

fn format_recipes_summary() -> String {
    let mut out = String::from("BUILT-IN CHIMERA RECIPES:\n");
    for r in presets::builtin_chimera_recipes() {
        out.push_str(&format!(
            "    {:<24} {} — {}\n",
            r.slug, r.name, r.description
        ));
    }
    out
}

fn print_subcommand_help(subcmd: &str) -> Result<(), CliError> {
    match subcmd {
        "analyze" => println!(
            "\
USAGE:
    sacredwaves analyze <input_path|demo:corner*> [OPTIONS]

OPTIONS:
    --max-seconds <f64>   Trim input clip before analysis (0 = full untrimmed clip)
    --json                Emit schema_version 1 JSON telemetry
    -q, --quiet           Suppress non-error informational lines
    -h, --help            Print help for analyze"
        ),
        "sculpt" => {
            println!(
                "\
USAGE:
    sacredwaves sculpt <input_path|demo:corner*> -o <output_wav> [OPTIONS]

OPTIONS:
    -o, --output <path>        Output WAV path (required; '-' is rejected)
    --preset <name>            Base built-in preset slug or name
    --params-json <file|->     Load JSON patch (or '-' for stdin)
    --write-patch <file>       Write resolved SculptParams JSON patch
    --export-stems <dir>       Also export *_body.wav, *_hits.wav, *_dust.wav stems
    --bit-depth 16|24|32       Output WAV format (default: 24)
    --max-seconds <f64>        Trim input audio (0 = full untrimmed clip)
    --mutate <0..1>            Apply deterministic random parameter perturbation
    --seed <u64>               Seed for --mutate
    --extreme                  Enable super-physical parameter bounds
    -q, --quiet                Suppress warnings and progress lines
    --json                     Emit schema_version 1 JSON summary
    -h, --help                 Print help for sculpt

PHASE 1 MACRO FLAGS:
    --pitch-erb <f64>          Pitch shift in ERB units (default: 0.0)
    --dispersion <f64>         Inharmonic dispersion stretch (default: 1.0)
    --time-stretch <f64>       Onset-locked time stretch >0 (default: 1.0)
    --tone-tilt <f64>          Spectral tilt in ERB space (default: 0.0)
    --micro-drift, --drift <f64>  Micro-drift volatility scale (default: 1.0)
    --punch <f64>              Transient hit punch (default: 1.0)
    --tonal-mix <f64>          Tonal body gain (default: 1.0)
    --dust-mix <f64>           Stochastic dust gain (default: 1.0)
    --sub-lock <f64>           Sub-bass lock strength [0..1] (default: 0.0)
    --blend-clash <f64>        Consonance/dissonance gravity (default: 0.0)

PHASE 2 NONLINEAR FLAGS:
    --squeeze <f64>            Per-bucket squeeze amount [0..1] (default: 0.0)
    --squeeze-ratio <f64>      Squeeze compression ratio >=1.0 (default: 1.0)
    --warmth <f64>             Harmonic saturation drive (default: 0.0)
    --asymmetry <f64>          Even/odd warmth asymmetry [-1..1] (default: 0.0)
    --fracture <f64>           Stepped ERB/amp fracture [0..1] (default: 0.0)
    --duck <f64>               Transient-to-tonal ducking [0..1] (default: 0.0)
    --shimmer <f64>            Tonal-to-dust shimmer [0..1] (default: 0.0)
    --tonal-nl <f64>           Tonal nonlinear scale [0..1] (default: 1.0)
    --transient-nl <f64>       Transient nonlinear scale [0..1] (default: 1.0)
    --preserve-transients      Alias for --transient-nl 0.0
    --dust-nl <f64>            Dust nonlinear scale [0..1] (default: 1.0)
    --duck-dust <f64>          Transient-to-dust ducking [0..1] (default: 0.0)

PHASE 3 PSYCHOACOUSTIC & OUTPUT FLAGS:
    --dissonance <f64>         Psychoacoustic dissonance gravity (default: 0.0)
    --roughness <f64>          Critical-band roughness boost (default: 0.0)
    --sub-clean-cutoff <hz>    Sub-bass protection cutoff Hz (default: 100.0)
    --sub-clean <f64>          Sub-clean strength [0..1] (default: 0.0)
    --missing-fund <f64>       Missing fundamental synthesis (default: 0.0)
    --output-gain-db <db>      Master trim dB before soft ceiling (default: 0.0)
    --bypass-ceiling           Bypass 0.9999 soft-ceiling limiter

PRECEDENCE:
    default -> --preset -> --params-json -> CLI flags -> --mutate

{}
{}",
                format_presets_summary(),
                format_ranges_table()
            );
        }
        "chimera" => {
            println!(
                "\
USAGE:
    sacredwaves chimera <host_path> <donor_path> -o <output_wav> [OPTIONS]

CHIMERA OPTIONS:
    -o, --output <path>        Output WAV path (required; '-' is rejected)
    --recipe <name>            Curated built-in chimera recipe
    --preset <name>            Built-in sculpt preset applied after grafting
    --params-json <file|->     Load JSON patch (or '-' for stdin)
    --write-patch <file>       Write resolved SculptParams + ChimeraParams JSON patch
    --align loop|stretch|trim  Clip length alignment (default: loop)
    --body <f64>               Body envelope transport [0..1] (default: 0.0)
    --drift <f64>              Donor micro-drift graft [0..1] (default: 0.0)
    --transients <f64>         Donor transient attack graft [0..1] (default: 0.0)
    --dust <f64>               Donor stochastic dust graft [0..1] (default: 0.0)
    --bit-depth 16|24|32       Output WAV format (default: 24)
    --max-seconds <f64>        Trim host/donor audio (0 = full untrimmed clip)
    --mutate <0..1>            Apply deterministic random perturbation
    --seed <u64>               Seed for --mutate
    --extreme                  Enable super-physical parameter bounds
    -q, --quiet                Suppress warnings and progress lines
    --json                     Emit schema_version 1 JSON summary
    -h, --help                 Print help for chimera

PHASE 1-3 SCULPT FLAGS (applied after chimera grafting):
    --pitch-erb <f64>, --dispersion <f64>, --time-stretch <f64>, --tone-tilt <f64>,
    --micro-drift <f64>, --punch <f64>, --tonal-mix <f64>, --dust-mix <f64>,
    --sub-lock <f64>, --blend-clash <f64>, --squeeze <f64>, --squeeze-ratio <f64>,
    --warmth <f64>, --asymmetry <f64>, --fracture <f64>, --duck <f64>, --shimmer <f64>,
    --tonal-nl <f64>, --transient-nl <f64>, --preserve-transients, --dust-nl <f64>,
    --duck-dust <f64>, --dissonance <f64>, --roughness <f64>, --sub-clean-cutoff <hz>,
    --sub-clean <f64>, --missing-fund <f64>, --output-gain-db <db>, --bypass-ceiling

PRECEDENCE:
    default -> --recipe -> --preset -> --params-json -> CLI flags -> --mutate

{}
{}
{}",
                format_recipes_summary(),
                format_presets_summary(),
                format_ranges_table()
            );
        }
        "presets" => {
            println!(
                "\
USAGE:
    sacredwaves presets [OPTIONS]

OPTIONS:
    --json        Emit schema_version 1 JSON listing all presets, recipes, and bounds
    -q, --quiet   Suppress auxiliary lines
    -h, --help    Print help for presets

{}
{}
{}",
                format_presets_summary(),
                format_recipes_summary(),
                format_ranges_table()
            );
        }
        "stems" => println!(
            "\
USAGE:
    sacredwaves stems <input_path|demo:corner*> --out-dir <dir> [OPTIONS]

OPTIONS:
    --out-dir <dir>       Output directory for *_body.wav, *_hits.wav, *_dust.wav (required)
    --bit-depth 16|24|32  Output WAV format (default: 24)
    --max-seconds <f64>   Trim input clip before analysis (0 = full untrimmed clip)
    --json                Emit schema_version 1 JSON summary
    -q, --quiet           Suppress progress lines
    -h, --help            Print help for stems"
        ),
        "demo" => println!(
            "\
USAGE:
    sacredwaves demo [OPTIONS]

Renders the 5-file built-in showcase (01_demo1_original, 02_demo2_glass_bell,
03_demo1_squeeze_warmth, 04_demo2_lofi_cassette, 05_chimera_body_x_drum_hits)
using zero external audio files.

OPTIONS:
    --out <dir>           Output directory (default: exports/demo_showcase)
    --bit-depth 16|24|32  Output WAV format (default: 24)
    --json                Emit schema_version 1 JSON summary
    -q, --quiet           Suppress progress lines
    -h, --help            Print help for demo"
        ),
        "torture-suite" => println!(
            "\
USAGE:
    sacredwaves torture-suite [OPTIONS]

Resolves 4 corner fixtures (via --fixtures-dir / SACREDWAVES_FIXTURES_DIR with
automatic per-corner fallback to built-in demo:corner1..4) and renders 7 presets +
3 Phase 4/extreme renders + manifest.json.

OPTIONS:
    --out <dir>            Output directory (default: exports/torture_suite)
    --bit-depth 16|24|32   Output WAV format (default: 24)
    --max-seconds <f64>    Max clip duration per fixture (default: 12.0; 0 = untrimmed)
    --synthetic            Force built-in deterministic demo:corner1..4 fixtures
    --fixtures-dir <dir>   Directory of local WAV/M4A/FLAC fixtures
    -q, --quiet            Suppress progress lines
    -h, --help             Print help for torture-suite"
        ),
        "serve" => println!(
            "\
USAGE:
    sacredwaves serve [OPTIONS]

OPTIONS:
    --port <u16>      TCP port to bind (default: 7878)
    --exports <dir>   Directory for exported WAVs and JSON patches (default: exports)
    --open            Open http://127.0.0.1:<port> in default web browser
    -q, --quiet       Suppress startup banner
    -h, --help        Print help for serve"
        ),
        "version" => println!("USAGE:\n    sacredwaves version"),
        "help" => println!("USAGE:\n    sacredwaves help [subcommand]"),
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

fn sanitize_filename_stem(raw_input: &str) -> String {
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

fn parse_bit_depth(raw: &str) -> Result<ExportBitDepth, CliError> {
    match raw {
        "16" => Ok(ExportBitDepth::Pcm16),
        "24" => Ok(ExportBitDepth::Pcm24),
        "32" => Ok(ExportBitDepth::Float32),
        _ => Err(CliError::usage(
            format!("invalid --bit-depth '{raw}'"),
            Some("expected 16, 24, or 32".to_string()),
        )),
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

fn compute_audio_metrics(audio: &AudioBuffer) -> AudioMetrics {
    let total_samples = audio.channels.first().map_or(0, |c| c.len());
    let duration_sec = if audio.sample_rate > 0 {
        total_samples as f64 / audio.sample_rate as f64
    } else {
        0.0
    };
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
        per_channel,
    }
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

fn format_sculpt_params_json(params: &SculptParams, indent: &str) -> String {
    let m = &params.macros;
    let n = &params.nonlinear;
    let p = &params.psycho;
    format!(
        "{{\n\
{indent}  \"extreme_physics\": {},\n\
{indent}  \"output_gain_db\": {},\n\
{indent}  \"bypass_ceiling\": {},\n\
{indent}  \"macros\": {{\n\
{indent}    \"pitch_shift_erb\": {},\n\
{indent}    \"dispersion_stretch\": {},\n\
{indent}    \"time_stretch\": {},\n\
{indent}    \"tone_body_tilt\": {},\n\
{indent}    \"micro_drift_scale\": {},\n\
{indent}    \"hit_punch\": {},\n\
{indent}    \"tonal_mix\": {},\n\
{indent}    \"dust_mix\": {},\n\
{indent}    \"sub_lock\": {},\n\
{indent}    \"blend_clash\": {}\n\
{indent}  }},\n\
{indent}  \"nonlinear\": {{\n\
{indent}    \"squeeze_amount\": {},\n\
{indent}    \"squeeze_ratio\": {},\n\
{indent}    \"warmth_drive\": {},\n\
{indent}    \"warmth_asymmetry\": {},\n\
{indent}    \"fracture_steps\": {},\n\
{indent}    \"transient_duck_tonal\": {},\n\
{indent}    \"tonal_excite_dust\": {},\n\
{indent}    \"tonal_nonlinear\": {},\n\
{indent}    \"transient_nonlinear\": {},\n\
{indent}    \"dust_nonlinear\": {},\n\
{indent}    \"duck_dust\": {}\n\
{indent}  }},\n\
{indent}  \"psycho\": {{\n\
{indent}    \"dissonance_gravity\": {},\n\
{indent}    \"roughness_boost\": {},\n\
{indent}    \"sub_clean_cutoff_hz\": {},\n\
{indent}    \"sub_clean_strength\": {},\n\
{indent}    \"missing_fundamental\": {}\n\
{indent}  }}\n\
{indent}}}",
        params.extreme_physics,
        fmt_json_f64(params.output_gain_db),
        params.bypass_ceiling,
        fmt_json_f64(m.pitch_shift_erb),
        fmt_json_f64(m.dispersion_stretch),
        fmt_json_f64(m.time_stretch),
        fmt_json_f64(m.tone_body_tilt),
        fmt_json_f64(m.micro_drift_scale),
        fmt_json_f64(m.hit_punch),
        fmt_json_f64(m.tonal_mix),
        fmt_json_f64(m.dust_mix),
        fmt_json_f64(m.sub_lock),
        fmt_json_f64(m.blend_clash),
        fmt_json_f64(n.squeeze_amount),
        fmt_json_f64(n.squeeze_ratio),
        fmt_json_f64(n.warmth_drive),
        fmt_json_f64(n.warmth_asymmetry),
        fmt_json_f64(n.fracture_steps),
        fmt_json_f64(n.transient_duck_tonal),
        fmt_json_f64(n.tonal_excite_dust),
        fmt_json_f64(n.tonal_nonlinear),
        fmt_json_f64(n.transient_nonlinear),
        fmt_json_f64(n.dust_nonlinear),
        fmt_json_f64(n.duck_dust),
        fmt_json_f64(p.dissonance_gravity),
        fmt_json_f64(p.roughness_boost),
        fmt_json_f64(p.sub_clean_cutoff_hz),
        fmt_json_f64(p.sub_clean_strength),
        fmt_json_f64(p.missing_fundamental),
    )
}

fn format_chimera_params_json(c: &ChimeraParams, indent: &str) -> String {
    format!(
        "{{\n\
{indent}  \"alignment\": {},\n\
{indent}  \"body_from_donor\": {},\n\
{indent}  \"drift_from_donor\": {},\n\
{indent}  \"transients_from_donor\": {},\n\
{indent}  \"dust_from_donor\": {},\n\
{indent}  \"extreme_physics\": {}\n\
{indent}}}",
        json_str(alignment_slug(c.alignment)),
        fmt_json_f64(c.body_from_donor),
        fmt_json_f64(c.drift_from_donor),
        fmt_json_f64(c.transients_from_donor),
        fmt_json_f64(c.dust_from_donor),
        c.extreme_physics,
    )
}

fn format_patch_json(params: &SculptParams, chimera: Option<&ChimeraParams>) -> String {
    let mut out = String::from("{\n  \"schema_version\": 1,\n  \"params\": ");
    out.push_str(&format_sculpt_params_json(params, "  "));
    if let Some(ch) = chimera {
        out.push_str(",\n  \"chimera\": ");
        out.push_str(&format_chimera_params_json(ch, "  "));
    }
    out.push_str("\n}\n");
    out
}

fn write_patch_file(
    path: &Path,
    params: &SculptParams,
    chimera: Option<&ChimeraParams>,
) -> Result<(), CliError> {
    ensure_parent_dir(path)?;
    let content = format_patch_json(params, chimera);
    fs::write(path, content).map_err(|e| {
        CliError::runtime(
            format!("failed to write patch '{}': {e}", path.display()),
            None,
        )
    })
}

fn load_patch_json_input(spec: &str) -> Result<(SculptParams, Option<ChimeraParams>), CliError> {
    let raw = if spec == "-" {
        let mut buf = String::new();
        io::stdin().read_to_string(&mut buf).map_err(|e| {
            CliError::runtime(format!("failed to read JSON patch from stdin: {e}"), None)
        })?;
        buf
    } else {
        let path = expand_tilde(spec);
        fs::read_to_string(&path).map_err(|e| {
            CliError::runtime(
                format!("failed to read JSON patch '{}': {e}", path.display()),
                None,
            )
        })?
    };

    presets::parse_sculpt_patch_json(&raw).map_err(|e| {
        CliError::usage(
            format!("invalid JSON patch '{spec}': {e}"),
            Some("expected wrapped {\"params\": {...}} or bare SculptParams JSON".to_string()),
        )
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

fn mutate_field(val: &mut f64, name: &str, amount: f64, extreme: bool, rng: &mut u64) {
    if let Some(r) = presets::find_param_range(name, extreme) {
        let span = (r.max - r.min).max(0.0);
        let delta = splitmix64_unit(rng) * amount * 0.5 * span;
        *val = (*val + delta).clamp(r.min, r.max);
    }
}

fn apply_mutation(
    params: &mut SculptParams,
    chimera: Option<&mut ChimeraParams>,
    amount: f64,
    seed: u64,
) {
    if amount <= 0.0 {
        return;
    }
    let mut rng = seed ^ 0x5AC2_ED01_9E37_79B9;
    let ext = params.extreme_physics;

    mutate_field(
        &mut params.macros.pitch_shift_erb,
        "pitch_shift_erb",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.macros.dispersion_stretch,
        "dispersion_stretch",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.macros.time_stretch,
        "time_stretch",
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
    mutate_field(
        &mut params.macros.micro_drift_scale,
        "micro_drift_scale",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.macros.hit_punch,
        "hit_punch",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.macros.tonal_mix,
        "tonal_mix",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.macros.dust_mix,
        "dust_mix",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.macros.sub_lock,
        "sub_lock",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.macros.blend_clash,
        "blend_clash",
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
    mutate_field(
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

    mutate_field(
        &mut params.psycho.dissonance_gravity,
        "dissonance_gravity",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
        &mut params.psycho.roughness_boost,
        "roughness_boost",
        amount,
        ext,
        &mut rng,
    );
    mutate_field(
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
            *field = (*field + delta).clamp(0.0, 1.0);
        }
    }
}

#[derive(Default)]
struct SculptOverrides {
    pitch_erb: Option<f64>,
    dispersion: Option<f64>,
    time_stretch: Option<f64>,
    tone_tilt: Option<f64>,
    micro_drift: Option<f64>,
    punch: Option<f64>,
    tonal_mix: Option<f64>,
    dust_mix: Option<f64>,
    sub_lock: Option<f64>,
    blend_clash: Option<f64>,
    squeeze: Option<f64>,
    squeeze_ratio: Option<f64>,
    warmth: Option<f64>,
    asymmetry: Option<f64>,
    fracture: Option<f64>,
    duck: Option<f64>,
    shimmer: Option<f64>,
    tonal_nl: Option<f64>,
    transient_nl: Option<f64>,
    dust_nl: Option<f64>,
    duck_dust: Option<f64>,
    dissonance: Option<f64>,
    roughness: Option<f64>,
    sub_clean_cutoff: Option<f64>,
    sub_clean: Option<f64>,
    missing_fund: Option<f64>,
    output_gain_db: Option<f64>,
    bypass_ceiling: Option<bool>,
    extreme: bool,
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
            "--pitch-erb" => self.pitch_erb = Some(parse_f64_arg(args, i, flag)?),
            "--dispersion" => self.dispersion = Some(parse_f64_arg(args, i, flag)?),
            "--time-stretch" => self.time_stretch = Some(parse_positive_f64_arg(args, i, flag)?),
            "--tone-tilt" => self.tone_tilt = Some(parse_f64_arg(args, i, flag)?),
            "--micro-drift" => self.micro_drift = Some(parse_f64_arg(args, i, flag)?),
            "--drift" if allow_drift_alias => {
                self.micro_drift = Some(parse_f64_arg(args, i, flag)?);
            }
            "--punch" => self.punch = Some(parse_f64_arg(args, i, flag)?),
            "--tonal-mix" => self.tonal_mix = Some(parse_f64_arg(args, i, flag)?),
            "--dust-mix" => self.dust_mix = Some(parse_f64_arg(args, i, flag)?),
            "--sub-lock" => self.sub_lock = Some(parse_f64_arg(args, i, flag)?),
            "--blend-clash" => self.blend_clash = Some(parse_f64_arg(args, i, flag)?),
            "--squeeze" => self.squeeze = Some(parse_f64_arg(args, i, flag)?),
            "--squeeze-ratio" => self.squeeze_ratio = Some(parse_f64_arg(args, i, flag)?),
            "--warmth" => self.warmth = Some(parse_f64_arg(args, i, flag)?),
            "--asymmetry" => self.asymmetry = Some(parse_f64_arg(args, i, flag)?),
            "--fracture" => self.fracture = Some(parse_f64_arg(args, i, flag)?),
            "--duck" => self.duck = Some(parse_f64_arg(args, i, flag)?),
            "--shimmer" => self.shimmer = Some(parse_f64_arg(args, i, flag)?),
            "--tonal-nl" => self.tonal_nl = Some(parse_f64_arg(args, i, flag)?),
            "--transient-nl" => self.transient_nl = Some(parse_f64_arg(args, i, flag)?),
            "--preserve-transients" => self.transient_nl = Some(0.0),
            "--dust-nl" => self.dust_nl = Some(parse_f64_arg(args, i, flag)?),
            "--duck-dust" => self.duck_dust = Some(parse_f64_arg(args, i, flag)?),
            "--dissonance" => self.dissonance = Some(parse_f64_arg(args, i, flag)?),
            "--roughness" => self.roughness = Some(parse_f64_arg(args, i, flag)?),
            "--sub-clean-cutoff" => {
                self.sub_clean_cutoff = Some(parse_f64_arg(args, i, flag)?);
            }
            "--sub-clean" => self.sub_clean = Some(parse_f64_arg(args, i, flag)?),
            "--missing-fund" => self.missing_fund = Some(parse_f64_arg(args, i, flag)?),
            "--output-gain-db" => self.output_gain_db = Some(parse_f64_arg(args, i, flag)?),
            "--bypass-ceiling" => self.bypass_ceiling = Some(true),
            "--extreme" => self.extreme = true,
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn collect_range_warnings(&self, extreme: bool) -> Vec<String> {
        let mut warnings = Vec::new();
        let checks: [(&str, &str, Option<f64>); 27] = [
            ("--pitch-erb", "pitch_shift_erb", self.pitch_erb),
            ("--dispersion", "dispersion_stretch", self.dispersion),
            ("--time-stretch", "time_stretch", self.time_stretch),
            ("--tone-tilt", "tone_body_tilt", self.tone_tilt),
            ("--micro-drift", "micro_drift_scale", self.micro_drift),
            ("--punch", "hit_punch", self.punch),
            ("--tonal-mix", "tonal_mix", self.tonal_mix),
            ("--dust-mix", "dust_mix", self.dust_mix),
            ("--sub-lock", "sub_lock", self.sub_lock),
            ("--blend-clash", "blend_clash", self.blend_clash),
            ("--squeeze", "squeeze_amount", self.squeeze),
            ("--squeeze-ratio", "squeeze_ratio", self.squeeze_ratio),
            ("--warmth", "warmth_drive", self.warmth),
            ("--asymmetry", "warmth_asymmetry", self.asymmetry),
            ("--fracture", "fracture_steps", self.fracture),
            ("--duck", "transient_duck_tonal", self.duck),
            ("--shimmer", "tonal_excite_dust", self.shimmer),
            ("--tonal-nl", "tonal_nonlinear", self.tonal_nl),
            ("--transient-nl", "transient_nonlinear", self.transient_nl),
            ("--dust-nl", "dust_nonlinear", self.dust_nl),
            ("--duck-dust", "duck_dust", self.duck_dust),
            ("--dissonance", "dissonance_gravity", self.dissonance),
            ("--roughness", "roughness_boost", self.roughness),
            (
                "--sub-clean-cutoff",
                "sub_clean_cutoff_hz",
                self.sub_clean_cutoff,
            ),
            ("--sub-clean", "sub_clean_strength", self.sub_clean),
            ("--missing-fund", "missing_fundamental", self.missing_fund),
            ("--output-gain-db", "output_gain_db", self.output_gain_db),
        ];

        for (flag, param_name, maybe_val) in checks {
            if let Some(val) = maybe_val {
                if let Some(r) = presets::find_param_range(param_name, extreme) {
                    if val < r.min || val > r.max {
                        let clamped = val.clamp(r.min, r.max);
                        let mode_hint = if extreme {
                            "extreme bounds"
                        } else {
                            "nominal bounds without --extreme"
                        };
                        warnings.push(format!(
                            "warning: {flag} value {val} exceeds {mode_hint} [{} .. {}]; clamping to {clamped}",
                            r.min, r.max
                        ));
                    }
                }
            }
        }
        warnings
    }

    fn apply_to(&self, params: &mut SculptParams) {
        if let Some(v) = self.pitch_erb {
            params.macros.pitch_shift_erb = v;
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
        if let Some(v) = self.sub_lock {
            params.macros.sub_lock = v;
        }
        if let Some(v) = self.blend_clash {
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
        if let Some(v) = self.shimmer {
            params.nonlinear.tonal_excite_dust = v;
        }
        if let Some(v) = self.tonal_nl {
            params.nonlinear.tonal_nonlinear = v;
        }
        if let Some(v) = self.transient_nl {
            params.nonlinear.transient_nonlinear = v;
        }
        if let Some(v) = self.dust_nl {
            params.nonlinear.dust_nonlinear = v;
        }
        if let Some(v) = self.duck_dust {
            params.nonlinear.duck_dust = v;
        }
        if let Some(v) = self.dissonance {
            params.psycho.dissonance_gravity = v;
        }
        if let Some(v) = self.roughness {
            params.psycho.roughness_boost = v;
        }
        if let Some(v) = self.sub_clean_cutoff {
            params.psycho.sub_clean_cutoff_hz = v;
        }
        if let Some(v) = self.sub_clean {
            params.psycho.sub_clean_strength = v;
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

fn export_three_stems(
    synthesizer: &PhaseCoherentSynthesizer,
    anatomy: &SoundAnatomy,
    params: &SculptParams,
    out_dir: &Path,
    stem_base: &str,
    bit_depth: ExportBitDepth,
) -> Result<Vec<StemRenderInfo>, CliError> {
    fs::create_dir_all(out_dir).map_err(|e| {
        CliError::runtime(
            format!("failed to create stems dir '{}': {e}", out_dir.display()),
            None,
        )
    })?;

    let specs: [(&str, LayerMask); 3] = [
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

    let mut infos = Vec::with_capacity(3);
    for (layer, mask) in specs {
        let res = synthesizer
            .synthesize_with_stats(
                anatomy,
                params.macros.time_stretch,
                params.output_gain_db,
                params.bypass_ceiling,
                mask,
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
        let metrics = compute_audio_metrics(&res.audio);
        infos.push(StemRenderInfo {
            layer,
            output_path: out_wav.to_string_lossy().to_string(),
            metrics,
            ceiling_samples: res.ceiling_samples,
        });
    }
    Ok(infos)
}

fn cmd_analyze(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &["-h", "--help", "--max-seconds", "--json", "-q", "--quiet"];
    let mut input_path: Option<String> = None;
    let mut max_seconds: Option<f64> = None;
    let mut json_output = false;
    let mut quiet = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => return print_subcommand_help("analyze"),
            "--max-seconds" => {
                max_seconds = Some(parse_nonnegative_f64_arg(args, &mut i, "--max-seconds")?);
            }
            "--json" => json_output = true,
            "-q" | "--quiet" => quiet = true,
            flag if flag.starts_with('-') => {
                return Err(unknown_flag_error(flag, "analyze", VALID_FLAGS));
            }
            pos => {
                if input_path.is_some() {
                    return Err(CliError::usage(
                        format!("unexpected extra positional argument '{pos}'"),
                        Some("usage: sacredwaves analyze <input_path> [OPTIONS]".to_string()),
                    ));
                }
                input_path = Some(pos.to_string());
            }
        }
        i += 1;
    }

    let raw_input = input_path.ok_or_else(|| {
        CliError::usage(
            "analyze requires <input_path>",
            Some("run 'sacredwaves analyze --help' for usage".to_string()),
        )
    })?;
    let path = resolve_input_path(&raw_input);

    let audio = audio_io::load_audio(&path).map_err(|e| {
        CliError::runtime(
            format!("failed to load '{}': {e}", path.display()),
            Some(
                "pass a valid WAV/M4A/FLAC path or built-in URI like demo:corner1_percussive"
                    .to_string(),
            ),
        )
    })?;
    let audio = trim_audio(audio, max_seconds)?;
    let metrics = compute_audio_metrics(&audio);

    let decomposer = DefaultMorphologyDecomposer::new();
    let anatomy = decomposer.decompose(&audio).map_err(|e| {
        CliError::runtime(
            format!("decomposition failed for '{}': {e}", path.display()),
            None,
        )
    })?;

    let extractor = DefaultMacroExtractor::new();
    let profile = extractor.extract_summary(&anatomy);

    let synthesizer = PhaseCoherentSynthesizer::new();
    let rebuild: SynthesizeResult = synthesizer
        .synthesize_with_stats(&anatomy, 1.0, 0.0, false, LayerMask::default(), None)
        .ok_or_else(|| CliError::runtime("identity synthesis failed unexpectedly", None))?;
    let identity_null_db = compute_identity_null_db(&audio, &rebuild.audio);

    let partial_count = anatomy.tonal.tracks.len();
    let partial_point_count: usize = anatomy.tonal.tracks.iter().map(|t| t.points.len()).sum();
    let transient_count = anatomy.transients.events.len();
    let dust_rms = compute_dust_rms(&anatomy);

    if json_output {
        let path_str = path.to_string_lossy();
        println!(
            "{{\n  \"schema_version\": 1,\n  \"input_path\": {},\n  \"sample_rate\": {},\n  \"channels\": {},\n  \"total_samples\": {},\n  \"duration_sec\": {},\n  \"rms\": {},\n  \"peak\": {},\n  \"rms_dbfs\": {},\n  \"peak_dbfs\": {},\n  \"crest_factor_db\": {},\n  \"ceiling_samples\": {},\n  \"identity_null_db\": {},\n  \"per_channel\": {},\n  \"anatomy\": {{\n    \"partial_count\": {},\n    \"partial_point_count\": {},\n    \"transient_count\": {},\n    \"dust_rms\": {},\n    \"num_frames\": {},\n    \"num_bands\": {},\n    \"band_center_hz\": [{}],\n    \"band_center_erb\": [{}]\n  }},\n  \"profile\": {{\n    \"tonal_energy_ratio\": {},\n    \"transient_density_hz\": {},\n    \"transient_energy_ratio\": {},\n    \"dust_energy_ratio\": {},\n    \"mean_erb_centroid\": {},\n    \"drift_volatility\": {},\n    \"roughness_index\": {},\n    \"sub_bass_ratio\": {},\n    \"spectral_spread_erb\": {},\n    \"band_energy_histogram\": [{}],\n    \"band_loudness_histogram\": [{}]\n  }}\n}}",
            json_str(&path_str),
            anatomy.sample_rate,
            anatomy.num_channels,
            anatomy.total_samples,
            fmt_json_f64(metrics.duration_sec),
            fmt_json_f64(metrics.rms),
            fmt_json_f64(metrics.peak),
            fmt_json_f64(metrics.rms_dbfs),
            fmt_json_f64(metrics.peak_dbfs),
            fmt_json_f64(metrics.crest_factor_db),
            rebuild.ceiling_samples,
            fmt_json_f64(identity_null_db),
            format_per_channel_json(&metrics.per_channel, "  "),
            partial_count,
            partial_point_count,
            transient_count,
            fmt_json_f64(dust_rms),
            anatomy.dust.num_frames,
            anatomy.grid.num_bands,
            format_json_f64_array(&anatomy.grid.band_center_hz),
            format_json_f64_array(&anatomy.grid.band_center_erb),
            fmt_json_f64(profile.tonal_energy_ratio),
            fmt_json_f64(profile.transient_density_hz),
            fmt_json_f64(profile.transient_energy_ratio),
            fmt_json_f64(profile.dust_energy_ratio),
            fmt_json_f64(profile.mean_erb_centroid),
            fmt_json_f64(profile.drift_volatility),
            fmt_json_f64(profile.roughness_index),
            fmt_json_f64(profile.sub_bass_ratio),
            fmt_json_f64(profile.spectral_spread_erb),
            format_json_f64_array(&profile.band_energy_histogram),
            format_json_f64_array(&profile.band_loudness_histogram),
        );
    } else if !quiet {
        println!("Input:                {}", path.display());
        println!(
            "Audio:                {} Hz, {} ch, {} samples ({:.3} s)",
            anatomy.sample_rate, anatomy.num_channels, anatomy.total_samples, metrics.duration_sec
        );
        println!(
            "Levels:               RMS {:.5} ({:.2} dBFS), Peak {:.5} ({:.2} dBFS), Crest {:.2} dB",
            metrics.rms, metrics.rms_dbfs, metrics.peak, metrics.peak_dbfs, metrics.crest_factor_db
        );
        println!(
            "Identity Null:        {:.2} dB (ceiling samples: {})",
            identity_null_db, rebuild.ceiling_samples
        );
        println!(
            "3-Morphology IR:      {} partials ({} pts), {} transients, Dust RMS {:.5}",
            partial_count, partial_point_count, transient_count, dust_rms
        );
        println!("Macro Profile:");
        println!(
            "  tonal_energy_ratio:     {:.4}",
            profile.tonal_energy_ratio
        );
        println!(
            "  transient_energy_ratio: {:.4}",
            profile.transient_energy_ratio
        );
        println!("  dust_energy_ratio:      {:.4}", profile.dust_energy_ratio);
        println!(
            "  transient_density:      {:.4} Hz",
            profile.transient_density_hz
        );
        println!(
            "  mean_erb_centroid:      {:.4} ERB",
            profile.mean_erb_centroid
        );
        println!(
            "  spectral_spread_erb:    {:.4} ERB",
            profile.spectral_spread_erb
        );
        println!("  drift_volatility:       {:.4}", profile.drift_volatility);
        println!("  roughness_index:        {:.4}", profile.roughness_index);
        println!("  sub_bass_ratio:         {:.4}", profile.sub_bass_ratio);
    }

    Ok(())
}

fn cmd_sculpt(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &[
        "-h",
        "--help",
        "-o",
        "--output",
        "--preset",
        "--params-json",
        "--write-patch",
        "--export-stems",
        "--bit-depth",
        "--max-seconds",
        "--mutate",
        "--seed",
        "--pitch-erb",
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
        "--fracture",
        "--duck",
        "--shimmer",
        "--tonal-nl",
        "--transient-nl",
        "--preserve-transients",
        "--dust-nl",
        "--duck-dust",
        "--dissonance",
        "--roughness",
        "--sub-clean-cutoff",
        "--sub-clean",
        "--missing-fund",
        "--output-gain-db",
        "--bypass-ceiling",
        "--extreme",
        "-q",
        "--quiet",
        "--json",
    ];

    let mut input_path: Option<String> = None;
    let mut output_path: Option<String> = None;
    let mut preset_name: Option<String> = None;
    let mut params_json_spec: Option<String> = None;
    let mut write_patch_path: Option<PathBuf> = None;
    let mut export_stems_dir: Option<PathBuf> = None;
    let mut bit_depth = ExportBitDepth::Pcm24;
    let mut max_seconds: Option<f64> = None;
    let mut mutate_amount: Option<f64> = None;
    let mut mutate_seed: u64 = 0x5AC2_ED01;
    let mut quiet = false;
    let mut json_output = false;
    let mut overrides = SculptOverrides::default();

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if overrides.try_parse_flag(arg, args, &mut i, true)? {
            i += 1;
            continue;
        }
        match arg {
            "-h" | "--help" => return print_subcommand_help("sculpt"),
            "-o" | "--output" => {
                let raw = next_value(args, &mut i, arg)?;
                output_path = Some(
                    validate_output_path(&raw, arg)?
                        .to_string_lossy()
                        .to_string(),
                );
            }
            "--preset" => preset_name = Some(next_value(args, &mut i, arg)?),
            "--params-json" => params_json_spec = Some(next_value(args, &mut i, arg)?),
            "--write-patch" => {
                let raw = next_value(args, &mut i, arg)?;
                write_patch_path = Some(validate_output_path(&raw, arg)?);
            }
            "--export-stems" => {
                let raw = next_value(args, &mut i, arg)?;
                export_stems_dir = Some(validate_output_path(&raw, arg)?);
            }
            "--bit-depth" => {
                let val = next_value(args, &mut i, arg)?;
                bit_depth = parse_bit_depth(&val)?;
            }
            "--max-seconds" => {
                max_seconds = Some(parse_nonnegative_f64_arg(args, &mut i, arg)?);
            }
            "--mutate" => mutate_amount = Some(parse_unit_f64_arg(args, &mut i, arg)?),
            "--seed" => mutate_seed = parse_u64_arg(args, &mut i, arg)?,
            "-q" | "--quiet" => quiet = true,
            "--json" => json_output = true,
            flag if flag.starts_with('-') => {
                return Err(unknown_flag_error(flag, "sculpt", VALID_FLAGS));
            }
            pos => {
                if input_path.is_some() {
                    return Err(CliError::usage(
                        format!("unexpected extra positional argument '{pos}'"),
                        Some(
                            "usage: sacredwaves sculpt <input_path> -o <output_wav> [OPTIONS]"
                                .to_string(),
                        ),
                    ));
                }
                input_path = Some(pos.to_string());
            }
        }
        i += 1;
    }

    let raw_input = input_path.ok_or_else(|| {
        CliError::usage(
            "sculpt requires <input_path>",
            Some("run 'sacredwaves sculpt --help' for usage".to_string()),
        )
    })?;
    let raw_output = output_path.ok_or_else(|| {
        CliError::usage(
            "sculpt requires -o <output_wav>",
            Some("example: sacredwaves sculpt demo:corner1 -o out.wav".to_string()),
        )
    })?;

    // Strict precedence: default -> --preset -> --params-json -> CLI flags -> --mutate
    let mut params = SculptParams::default();
    let mut resolved_preset_slug: Option<String> = None;
    if let Some(ref name) = preset_name {
        let spec = resolve_cli_preset(name).ok_or_else(|| unknown_preset_error(name))?;
        resolved_preset_slug = Some(spec.slug.to_string());
        params = spec.params;
    }
    if let Some(ref json_spec) = params_json_spec {
        let (parsed_params, _) = load_patch_json_input(json_spec)?;
        params = parsed_params;
    }
    overrides.apply_to(&mut params);

    let warnings = overrides.collect_range_warnings(params.extreme_physics);
    if !quiet {
        for w in warnings {
            eprintln!("{w}");
        }
    }

    presets::clamp_sculpt_params(&mut params);
    if let Some(amt) = mutate_amount {
        apply_mutation(&mut params, None, amt, mutate_seed);
        presets::clamp_sculpt_params(&mut params);
    }

    if let Some(ref patch_path) = write_patch_path {
        write_patch_file(patch_path, &params, None)?;
    }

    let in_path = resolve_input_path(&raw_input);
    let out_path = PathBuf::from(&raw_output);
    ensure_parent_dir(&out_path)?;

    let audio = audio_io::load_audio(&in_path).map_err(|e| {
        CliError::runtime(format!("failed to load '{}': {e}", in_path.display()), None)
    })?;
    let audio = trim_audio(audio, max_seconds)?;

    let t0 = Instant::now();
    let decomposer = DefaultMorphologyDecomposer::new();
    let anatomy = decomposer
        .decompose(&audio)
        .map_err(|e| CliError::runtime(format!("decomposition failed: {e}"), None))?;

    let operator = UnifiedAnatomyOperator::new();
    let sculpted = operator.apply(&anatomy, &params);

    let synthesizer = PhaseCoherentSynthesizer::new();
    let res = synthesizer
        .synthesize_with_stats(
            &sculpted,
            params.macros.time_stretch,
            params.output_gain_db,
            params.bypass_ceiling,
            LayerMask::default(),
            None,
        )
        .ok_or_else(|| CliError::runtime("synthesis cancelled unexpectedly", None))?;
    let elapsed_ms = t0.elapsed().as_millis();

    audio_io::save_wav(&out_path, &res.audio, bit_depth).map_err(|e| {
        CliError::runtime(
            format!("failed to write '{}': {e}", out_path.display()),
            None,
        )
    })?;

    let stems_info = if let Some(ref stems_dir) = export_stems_dir {
        let stem_base = sanitize_filename_stem(&raw_input);
        Some(export_three_stems(
            &synthesizer,
            &sculpted,
            &params,
            stems_dir,
            &stem_base,
            bit_depth,
        )?)
    } else {
        None
    };

    let metrics = compute_audio_metrics(&res.audio);
    if json_output {
        let preset_json = resolved_preset_slug
            .as_deref()
            .map(json_str)
            .unwrap_or_else(|| "null".to_string());
        let stems_json = match &stems_info {
            Some(list) => {
                let mut s = String::from(",\n  \"stems\": [\n");
                for (idx, st) in list.iter().enumerate() {
                    let comma = if idx + 1 < list.len() { "," } else { "" };
                    s.push_str(&format!(
                        "    {{\n      \"layer\": {},\n      \"output_path\": {},\n      \"duration_sec\": {},\n      \"rms\": {},\n      \"peak\": {},\n      \"rms_dbfs\": {},\n      \"peak_dbfs\": {},\n      \"crest_factor_db\": {},\n      \"ceiling_samples\": {}\n    }}{}\n",
                        json_str(st.layer),
                        json_str(&st.output_path),
                        fmt_json_f64(st.metrics.duration_sec),
                        fmt_json_f64(st.metrics.rms),
                        fmt_json_f64(st.metrics.peak),
                        fmt_json_f64(st.metrics.rms_dbfs),
                        fmt_json_f64(st.metrics.peak_dbfs),
                        fmt_json_f64(st.metrics.crest_factor_db),
                        st.ceiling_samples,
                        comma
                    ));
                }
                s.push_str("  ]");
                s
            }
            None => String::new(),
        };

        println!(
            "{{\n  \"schema_version\": 1,\n  \"input_path\": {},\n  \"output_path\": {},\n  \"bit_depth\": {},\n  \"preset\": {},\n  \"render_ms\": {},\n  \"sample_rate\": {},\n  \"channels\": {},\n  \"total_samples\": {},\n  \"duration_sec\": {},\n  \"rms\": {},\n  \"peak\": {},\n  \"rms_dbfs\": {},\n  \"peak_dbfs\": {},\n  \"crest_factor_db\": {},\n  \"ceiling_samples\": {},\n  \"layer_energies\": [{}],\n  \"per_channel\": {}{}\n}}",
            json_str(&in_path.to_string_lossy()),
            json_str(&out_path.to_string_lossy()),
            json_str(bit_depth_label(bit_depth)),
            preset_json,
            elapsed_ms,
            res.audio.sample_rate,
            res.audio.channels.len(),
            metrics.total_samples,
            fmt_json_f64(metrics.duration_sec),
            fmt_json_f64(metrics.rms),
            fmt_json_f64(metrics.peak),
            fmt_json_f64(metrics.rms_dbfs),
            fmt_json_f64(metrics.peak_dbfs),
            fmt_json_f64(metrics.crest_factor_db),
            res.ceiling_samples,
            format_json_f64_array(&res.layer_energies),
            format_per_channel_json(&metrics.per_channel, "  "),
            stems_json
        );
    } else if !quiet {
        println!(
            "Sculpted '{}' -> '{}' ({}, {:.3} s, RMS {:.5} [{:.2} dBFS], Peak {:.5} [{:.2} dBFS], ceiling={}, {} ms)",
            in_path.display(),
            out_path.display(),
            bit_depth_label(bit_depth),
            metrics.duration_sec,
            metrics.rms,
            metrics.rms_dbfs,
            metrics.peak,
            metrics.peak_dbfs,
            res.ceiling_samples,
            elapsed_ms
        );
        if let Some(list) = stems_info {
            for st in list {
                println!("  stem [{}] -> {}", st.layer, st.output_path);
            }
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
        "--recipe",
        "--preset",
        "--params-json",
        "--write-patch",
        "--align",
        "--body",
        "--drift",
        "--transients",
        "--dust",
        "--bit-depth",
        "--max-seconds",
        "--mutate",
        "--seed",
        "--pitch-erb",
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
        "--fracture",
        "--duck",
        "--shimmer",
        "--tonal-nl",
        "--transient-nl",
        "--preserve-transients",
        "--dust-nl",
        "--duck-dust",
        "--dissonance",
        "--roughness",
        "--sub-clean-cutoff",
        "--sub-clean",
        "--missing-fund",
        "--output-gain-db",
        "--bypass-ceiling",
        "--extreme",
        "-q",
        "--quiet",
        "--json",
    ];

    let mut host_path: Option<String> = None;
    let mut donor_path: Option<String> = None;
    let mut output_path: Option<String> = None;
    let mut recipe_name: Option<String> = None;
    let mut preset_name: Option<String> = None;
    let mut params_json_spec: Option<String> = None;
    let mut write_patch_path: Option<PathBuf> = None;
    let mut bit_depth = ExportBitDepth::Pcm24;
    let mut max_seconds: Option<f64> = None;
    let mut mutate_amount: Option<f64> = None;
    let mut mutate_seed: u64 = 0x5AC2_ED01;
    let mut quiet = false;
    let mut json_output = false;
    let mut chimera_ov = ChimeraOverrides::default();
    let mut sculpt_ov = SculptOverrides::default();

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        // On chimera, --drift is donor drift_from_donor and --micro-drift is micro_drift_scale.
        if sculpt_ov.try_parse_flag(arg, args, &mut i, false)? {
            if arg == "--extreme" {
                chimera_ov.extreme = true;
            }
            i += 1;
            continue;
        }
        match arg {
            "-h" | "--help" => return print_subcommand_help("chimera"),
            "-o" | "--output" => {
                let raw = next_value(args, &mut i, arg)?;
                output_path = Some(
                    validate_output_path(&raw, arg)?
                        .to_string_lossy()
                        .to_string(),
                );
            }
            "--recipe" => recipe_name = Some(next_value(args, &mut i, arg)?),
            "--preset" => preset_name = Some(next_value(args, &mut i, arg)?),
            "--params-json" => params_json_spec = Some(next_value(args, &mut i, arg)?),
            "--write-patch" => {
                let raw = next_value(args, &mut i, arg)?;
                write_patch_path = Some(validate_output_path(&raw, arg)?);
            }
            "--align" => {
                let raw = next_value(args, &mut i, arg)?;
                chimera_ov.alignment = Some(parse_alignment(&raw)?);
            }
            "--body" => chimera_ov.body = Some(parse_unit_f64_arg(args, &mut i, arg)?),
            "--drift" => chimera_ov.drift = Some(parse_unit_f64_arg(args, &mut i, arg)?),
            "--transients" => {
                chimera_ov.transients = Some(parse_unit_f64_arg(args, &mut i, arg)?);
            }
            "--dust" => chimera_ov.dust = Some(parse_unit_f64_arg(args, &mut i, arg)?),
            "--bit-depth" => {
                let val = next_value(args, &mut i, arg)?;
                bit_depth = parse_bit_depth(&val)?;
            }
            "--max-seconds" => {
                max_seconds = Some(parse_nonnegative_f64_arg(args, &mut i, arg)?);
            }
            "--mutate" => mutate_amount = Some(parse_unit_f64_arg(args, &mut i, arg)?),
            "--seed" => mutate_seed = parse_u64_arg(args, &mut i, arg)?,
            "-q" | "--quiet" => quiet = true,
            "--json" => json_output = true,
            flag if flag.starts_with('-') => {
                return Err(unknown_flag_error(flag, "chimera", VALID_FLAGS));
            }
            pos => {
                if host_path.is_none() {
                    host_path = Some(pos.to_string());
                } else if donor_path.is_none() {
                    donor_path = Some(pos.to_string());
                } else {
                    return Err(CliError::usage(
                        format!("unexpected extra positional argument '{pos}'"),
                        Some("usage: sacredwaves chimera <host_path> <donor_path> -o <output_wav> [OPTIONS]".to_string()),
                    ));
                }
            }
        }
        i += 1;
    }

    let raw_host = host_path.ok_or_else(|| {
        CliError::usage(
            "chimera requires <host_path> <donor_path>",
            Some("run 'sacredwaves chimera --help' for usage".to_string()),
        )
    })?;
    let raw_donor = donor_path.ok_or_else(|| {
        CliError::usage(
            "chimera requires <donor_path>",
            Some("run 'sacredwaves chimera --help' for usage".to_string()),
        )
    })?;
    let raw_output = output_path.ok_or_else(|| {
        CliError::usage(
            "chimera requires -o <output_wav>",
            Some("example: sacredwaves chimera demo:corner2 demo:corner1 -o out.wav".to_string()),
        )
    })?;

    // Strict precedence: default -> --recipe -> --preset -> --params-json -> CLI flags -> --mutate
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
        let spec = resolve_cli_preset(p_name).ok_or_else(|| unknown_preset_error(p_name))?;
        resolved_preset_slug = Some(spec.slug.to_string());
        params = spec.params;
    }
    if let Some(ref json_spec) = params_json_spec {
        let (parsed_params, parsed_chimera) = load_patch_json_input(json_spec)?;
        params = parsed_params;
        if let Some(ch) = parsed_chimera {
            graft = ch;
        }
    }

    chimera_ov.apply_to(&mut graft);
    sculpt_ov.apply_to(&mut params);
    if params.extreme_physics || graft.extreme_physics {
        params.extreme_physics = true;
        graft.extreme_physics = true;
    }

    let warnings = sculpt_ov.collect_range_warnings(params.extreme_physics);
    if !quiet {
        for w in warnings {
            eprintln!("{w}");
        }
    }

    presets::clamp_sculpt_params(&mut params);
    clamp_chimera_params(&mut graft);

    if let Some(amt) = mutate_amount {
        apply_mutation(&mut params, Some(&mut graft), amt, mutate_seed);
        presets::clamp_sculpt_params(&mut params);
        clamp_chimera_params(&mut graft);
    }

    if let Some(ref patch_path) = write_patch_path {
        write_patch_file(patch_path, &params, Some(&graft))?;
    }

    let host_in = resolve_input_path(&raw_host);
    let donor_in = resolve_input_path(&raw_donor);
    let out_path = PathBuf::from(&raw_output);
    ensure_parent_dir(&out_path)?;

    let host_audio = audio_io::load_audio(&host_in).map_err(|e| {
        CliError::runtime(
            format!("failed to load host '{}': {e}", host_in.display()),
            None,
        )
    })?;
    let host_audio = trim_audio(host_audio, max_seconds)?;

    let donor_audio = audio_io::load_audio(&donor_in).map_err(|e| {
        CliError::runtime(
            format!("failed to load donor '{}': {e}", donor_in.display()),
            None,
        )
    })?;
    let donor_audio = trim_audio(donor_audio, max_seconds)?;

    let t0 = Instant::now();
    let decomposer = DefaultMorphologyDecomposer::new();
    let host_anatomy = decomposer
        .decompose(&host_audio)
        .map_err(|e| CliError::runtime(format!("host decomposition failed: {e}"), None))?;
    let donor_anatomy = decomposer
        .decompose(&donor_audio)
        .map_err(|e| CliError::runtime(format!("donor decomposition failed: {e}"), None))?;

    let composer = DefaultChimeraComposer::new();
    let composed = composer
        .compose(&host_anatomy, &donor_anatomy, &graft)
        .map_err(|e| CliError::runtime(format!("chimera compose failed: {e}"), None))?;

    let operator = UnifiedAnatomyOperator::new();
    let sculpted = operator.apply(&composed, &params);

    let synthesizer = PhaseCoherentSynthesizer::new();
    let res = synthesizer
        .synthesize_with_stats(
            &sculpted,
            params.macros.time_stretch,
            params.output_gain_db,
            params.bypass_ceiling,
            LayerMask::default(),
            None,
        )
        .ok_or_else(|| CliError::runtime("synthesis cancelled unexpectedly", None))?;
    let elapsed_ms = t0.elapsed().as_millis();

    audio_io::save_wav(&out_path, &res.audio, bit_depth).map_err(|e| {
        CliError::runtime(
            format!("failed to write '{}': {e}", out_path.display()),
            None,
        )
    })?;

    let metrics = compute_audio_metrics(&res.audio);
    if json_output {
        let recipe_json = resolved_recipe_slug
            .as_deref()
            .map(json_str)
            .unwrap_or_else(|| "null".to_string());
        let preset_json = resolved_preset_slug
            .as_deref()
            .map(json_str)
            .unwrap_or_else(|| "null".to_string());
        println!(
            "{{\n  \"schema_version\": 1,\n  \"host_path\": {},\n  \"donor_path\": {},\n  \"output_path\": {},\n  \"bit_depth\": {},\n  \"recipe\": {},\n  \"preset\": {},\n  \"render_ms\": {},\n  \"sample_rate\": {},\n  \"channels\": {},\n  \"total_samples\": {},\n  \"duration_sec\": {},\n  \"rms\": {},\n  \"peak\": {},\n  \"rms_dbfs\": {},\n  \"peak_dbfs\": {},\n  \"crest_factor_db\": {},\n  \"ceiling_samples\": {},\n  \"layer_energies\": [{}],\n  \"per_channel\": {}\n}}",
            json_str(&host_in.to_string_lossy()),
            json_str(&donor_in.to_string_lossy()),
            json_str(&out_path.to_string_lossy()),
            json_str(bit_depth_label(bit_depth)),
            recipe_json,
            preset_json,
            elapsed_ms,
            res.audio.sample_rate,
            res.audio.channels.len(),
            metrics.total_samples,
            fmt_json_f64(metrics.duration_sec),
            fmt_json_f64(metrics.rms),
            fmt_json_f64(metrics.peak),
            fmt_json_f64(metrics.rms_dbfs),
            fmt_json_f64(metrics.peak_dbfs),
            fmt_json_f64(metrics.crest_factor_db),
            res.ceiling_samples,
            format_json_f64_array(&res.layer_energies),
            format_per_channel_json(&metrics.per_channel, "  "),
        );
    } else if !quiet {
        println!(
            "Chimera '{}' x '{}' -> '{}' ({}, {:.3} s, RMS {:.5} [{:.2} dBFS], Peak {:.5} [{:.2} dBFS], ceiling={}, {} ms)",
            host_in.display(),
            donor_in.display(),
            out_path.display(),
            bit_depth_label(bit_depth),
            metrics.duration_sec,
            metrics.rms,
            metrics.rms_dbfs,
            metrics.peak,
            metrics.peak_dbfs,
            res.ceiling_samples,
            elapsed_ms
        );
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

fn build_presets_json() -> String {
    let all_presets = presets::builtin_presets();
    let all_recipes = presets::builtin_chimera_recipes();
    let normal_ranges = presets::parameter_ranges(false);
    let extreme_ranges = presets::parameter_ranges(true);

    let mut out = String::from("{\n  \"schema_version\": 1,\n  \"presets\": [\n");
    for (idx, p) in all_presets.iter().enumerate() {
        let comma = if idx + 1 < all_presets.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\n      \"slug\": {},\n      \"name\": {},\n      \"description\": {},\n      \"extreme_physics\": {},\n      \"params\": {}\n    }}{}\n",
            json_str(p.slug),
            json_str(p.name),
            json_str(p.description),
            p.params.extreme_physics,
            format_sculpt_params_json(&p.params, "      "),
            comma
        ));
    }
    out.push_str("  ],\n  \"chimera_recipes\": [\n");
    for (idx, r) in all_recipes.iter().enumerate() {
        let comma = if idx + 1 < all_recipes.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\n      \"slug\": {},\n      \"name\": {},\n      \"description\": {},\n      \"chimera\": {},\n      \"params\": {}\n    }}{}\n",
            json_str(r.slug),
            json_str(r.name),
            json_str(r.description),
            format_chimera_params_json(&r.chimera, "      "),
            format_sculpt_params_json(&r.params, "      "),
            comma
        ));
    }
    out.push_str("  ],\n  \"ranges\": {\n    \"normal\": ");
    out.push_str(&format_ranges_json_array(&normal_ranges, "    "));
    out.push_str(",\n    \"extreme\": ");
    out.push_str(&format_ranges_json_array(&extreme_ranges, "    "));
    out.push_str("\n  }\n}");
    out
}

fn cmd_presets(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &["-h", "--help", "--json", "-q", "--quiet"];
    let mut json_output = false;
    let mut quiet = false;

    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return print_subcommand_help("presets"),
            "--json" => json_output = true,
            "-q" | "--quiet" => quiet = true,
            flag if flag.starts_with('-') => {
                return Err(unknown_flag_error(flag, "presets", VALID_FLAGS));
            }
            pos => {
                return Err(CliError::usage(
                    format!("unexpected positional argument '{pos}' for 'presets'"),
                    Some("usage: sacredwaves presets [--json]".to_string()),
                ));
            }
        }
    }

    if json_output {
        println!("{}", build_presets_json());
    } else if !quiet {
        print!("{}", format_presets_summary());
        println!();
        print!("{}", format_recipes_summary());
        println!();
        print!("{}", format_ranges_table());
    }
    Ok(())
}

fn cmd_stems(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &[
        "-h",
        "--help",
        "--out-dir",
        "--bit-depth",
        "--max-seconds",
        "--json",
        "-q",
        "--quiet",
    ];
    let mut input_path: Option<String> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut bit_depth = ExportBitDepth::Pcm24;
    let mut max_seconds: Option<f64> = None;
    let mut json_output = false;
    let mut quiet = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return print_subcommand_help("stems"),
            "--out-dir" => {
                let raw = next_value(args, &mut i, arg)?;
                out_dir = Some(validate_output_path(&raw, arg)?);
            }
            "--bit-depth" => {
                let val = next_value(args, &mut i, arg)?;
                bit_depth = parse_bit_depth(&val)?;
            }
            "--max-seconds" => {
                max_seconds = Some(parse_nonnegative_f64_arg(args, &mut i, arg)?);
            }
            "--json" => json_output = true,
            "-q" | "--quiet" => quiet = true,
            flag if flag.starts_with('-') => {
                return Err(unknown_flag_error(flag, "stems", VALID_FLAGS));
            }
            pos => {
                if input_path.is_some() {
                    return Err(CliError::usage(
                        format!("unexpected extra positional argument '{pos}'"),
                        Some("usage: sacredwaves stems <input_path> --out-dir <dir>".to_string()),
                    ));
                }
                input_path = Some(pos.to_string());
            }
        }
        i += 1;
    }

    let raw_input = input_path.ok_or_else(|| {
        CliError::usage(
            "stems requires <input_path>",
            Some("run 'sacredwaves stems --help' for usage".to_string()),
        )
    })?;
    let out_dir = out_dir.ok_or_else(|| {
        CliError::usage(
            "stems requires --out-dir <dir>",
            Some("example: sacredwaves stems demo:corner1 --out-dir exports/stems".to_string()),
        )
    })?;

    let in_path = resolve_input_path(&raw_input);
    let audio = audio_io::load_audio(&in_path).map_err(|e| {
        CliError::runtime(format!("failed to load '{}': {e}", in_path.display()), None)
    })?;
    let audio = trim_audio(audio, max_seconds)?;

    let t0 = Instant::now();
    let decomposer = DefaultMorphologyDecomposer::new();
    let anatomy = decomposer
        .decompose(&audio)
        .map_err(|e| CliError::runtime(format!("decomposition failed: {e}"), None))?;

    let synthesizer = PhaseCoherentSynthesizer::new();
    let stem_base = sanitize_filename_stem(&raw_input);
    let default_params = SculptParams::default();
    let stems = export_three_stems(
        &synthesizer,
        &anatomy,
        &default_params,
        &out_dir,
        &stem_base,
        bit_depth,
    )?;
    let elapsed_ms = t0.elapsed().as_millis();

    if json_output {
        let mut stems_arr = String::from("[\n");
        for (idx, st) in stems.iter().enumerate() {
            let comma = if idx + 1 < stems.len() { "," } else { "" };
            stems_arr.push_str(&format!(
                "    {{\n      \"layer\": {},\n      \"output_path\": {},\n      \"duration_sec\": {},\n      \"rms\": {},\n      \"peak\": {},\n      \"rms_dbfs\": {},\n      \"peak_dbfs\": {},\n      \"crest_factor_db\": {},\n      \"ceiling_samples\": {},\n      \"per_channel\": {}\n    }}{}\n",
                json_str(st.layer),
                json_str(&st.output_path),
                fmt_json_f64(st.metrics.duration_sec),
                fmt_json_f64(st.metrics.rms),
                fmt_json_f64(st.metrics.peak),
                fmt_json_f64(st.metrics.rms_dbfs),
                fmt_json_f64(st.metrics.peak_dbfs),
                fmt_json_f64(st.metrics.crest_factor_db),
                st.ceiling_samples,
                format_per_channel_json(&st.metrics.per_channel, "      "),
                comma
            ));
        }
        stems_arr.push_str("  ]");
        println!(
            "{{\n  \"schema_version\": 1,\n  \"input_path\": {},\n  \"out_dir\": {},\n  \"bit_depth\": {},\n  \"render_ms\": {},\n  \"stems\": {}\n}}",
            json_str(&in_path.to_string_lossy()),
            json_str(&out_dir.to_string_lossy()),
            json_str(bit_depth_label(bit_depth)),
            elapsed_ms,
            stems_arr
        );
    } else if !quiet {
        println!(
            "Exported 3 stems for '{}' ({}, {} ms):",
            in_path.display(),
            bit_depth_label(bit_depth),
            elapsed_ms
        );
        for st in stems {
            println!(
                "  [{}] {} ({:.3} s, RMS {:.2} dBFS, Peak {:.2} dBFS)",
                st.layer,
                st.output_path,
                st.metrics.duration_sec,
                st.metrics.rms_dbfs,
                st.metrics.peak_dbfs
            );
        }
    }

    Ok(())
}

fn cmd_demo(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &[
        "-h",
        "--help",
        "--out",
        "--bit-depth",
        "--json",
        "-q",
        "--quiet",
    ];
    let mut out_dir = PathBuf::from("exports/demo_showcase");
    let mut bit_depth = ExportBitDepth::Pcm24;
    let mut json_output = false;
    let mut quiet = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return print_subcommand_help("demo"),
            "--out" => {
                let raw = next_value(args, &mut i, arg)?;
                out_dir = validate_output_path(&raw, arg)?;
            }
            "--bit-depth" => {
                let val = next_value(args, &mut i, arg)?;
                bit_depth = parse_bit_depth(&val)?;
            }
            "--json" => json_output = true,
            "-q" | "--quiet" => quiet = true,
            flag if flag.starts_with('-') => {
                return Err(unknown_flag_error(flag, "demo", VALID_FLAGS));
            }
            pos => {
                return Err(CliError::usage(
                    format!("unexpected positional argument '{pos}' for 'demo'"),
                    Some(
                        "usage: sacredwaves demo [--out <dir>] [--bit-depth 16|24|32] [--json]"
                            .to_string(),
                    ),
                ));
            }
        }
        i += 1;
    }

    fs::create_dir_all(&out_dir).map_err(|e| {
        CliError::runtime(
            format!("failed to create demo dir '{}': {e}", out_dir.display()),
            None,
        )
    })?;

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
                    .synthesize_with_stats(
                        &sculpted,
                        spec.params.macros.time_stretch,
                        spec.params.output_gain_db,
                        spec.params.bypass_ceiling,
                        LayerMask::default(),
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
                .synthesize_with_stats(
                    &sculpted,
                    recipe.params.macros.time_stretch,
                    recipe.params.output_gain_db,
                    recipe.params.bypass_ceiling,
                    LayerMask::default(),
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
                "    {{\n      \"name\": {},\n      \"source\": {},\n      \"preset\": {},\n      \"output_path\": {},\n      \"duration_sec\": {},\n      \"rms\": {},\n      \"peak\": {},\n      \"rms_dbfs\": {},\n      \"peak_dbfs\": {},\n      \"crest_factor_db\": {},\n      \"ceiling_samples\": {},\n      \"render_ms\": {}\n    }}{}\n",
                json_str(r.name),
                json_str(r.source),
                json_str(r.preset),
                json_str(&r.output_path),
                fmt_json_f64(r.metrics.duration_sec),
                fmt_json_f64(r.metrics.rms),
                fmt_json_f64(r.metrics.peak),
                fmt_json_f64(r.metrics.rms_dbfs),
                fmt_json_f64(r.metrics.peak_dbfs),
                fmt_json_f64(r.metrics.crest_factor_db),
                r.ceiling_samples,
                r.render_ms,
                comma
            ));
        }
        renders_arr.push_str("  ]");
        println!(
            "{{\n  \"schema_version\": 1,\n  \"out_dir\": {},\n  \"bit_depth\": {},\n  \"total_ms\": {},\n  \"render_count\": {},\n  \"renders\": {}\n}}",
            json_str(&out_dir.to_string_lossy()),
            json_str(bit_depth_label(bit_depth)),
            total_ms,
            renders.len(),
            renders_arr
        );
    } else if !quiet {
        println!(
            "Demo showcase complete ({} files in {} ms -> '{}', {}):",
            renders.len(),
            total_ms,
            out_dir.display(),
            bit_depth_label(bit_depth)
        );
        for r in renders {
            println!(
                "  {} ({:.2} s, RMS {:.2} dBFS, Peak {:.2} dBFS, {} ms)",
                r.output_path,
                r.metrics.duration_sec,
                r.metrics.rms_dbfs,
                r.metrics.peak_dbfs,
                r.render_ms
            );
        }
    }

    Ok(())
}

fn is_audio_file(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "wav" | "m4a" | "flac" | "aif" | "aiff" | "mp3" | "ogg"
    )
}

fn resolve_torture_fixtures(synthetic: bool, fixtures_dir: Option<&Path>) -> Vec<ResolvedCorner> {
    const CORNERS: [(&str, &str, &[&str]); 4] = [
        (
            "corner1_percussive",
            "demo:corner1_percussive",
            &["corner1", "percussive", "hiphop"],
        ),
        (
            "corner2_polyphonic",
            "demo:corner2_polyphonic",
            &["corner2", "polyphonic", "cats"],
        ),
        (
            "corner3_microtexture",
            "demo:corner3_microtexture",
            &["corner3", "microtexture", "skittering"],
        ),
        (
            "corner4_subbass",
            "demo:corner4_subbass",
            &["corner4", "subbass", "depth"],
        ),
    ];

    if synthetic {
        return CORNERS
            .iter()
            .map(|(slug, fallback, _)| ResolvedCorner {
                slug,
                input_spec: (*fallback).to_string(),
            })
            .collect();
    }

    let dir_candidate: Option<PathBuf> = fixtures_dir.map(|p| p.to_path_buf()).or_else(|| {
        env::var("SACREDWAVES_FIXTURES_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|s| expand_tilde(&s))
    });

    let mut disk_files: Vec<(String, PathBuf)> = Vec::new();
    if let Some(ref dir) = dir_candidate {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() && is_audio_file(&p) {
                    if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                        disk_files.push((name.to_ascii_lowercase(), p));
                    }
                }
            }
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
    CORNERS
        .iter()
        .enumerate()
        .map(|(idx, (slug, fallback, _))| ResolvedCorner {
            slug,
            input_spec: assigned[idx]
                .clone()
                .unwrap_or_else(|| (*fallback).to_string()),
        })
        .collect()
}

fn cmd_torture_suite(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &[
        "-h",
        "--help",
        "--out",
        "--bit-depth",
        "--max-seconds",
        "--synthetic",
        "--fixtures-dir",
        "-q",
        "--quiet",
    ];
    let mut out_dir = PathBuf::from("exports/torture_suite");
    let mut bit_depth = ExportBitDepth::Pcm24;
    let mut max_seconds = Some(12.0_f64);
    let mut synthetic = false;
    let mut fixtures_dir: Option<PathBuf> = None;
    let mut quiet = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return print_subcommand_help("torture-suite"),
            "--out" => {
                let raw = next_value(args, &mut i, arg)?;
                out_dir = validate_output_path(&raw, arg)?;
            }
            "--bit-depth" => {
                let val = next_value(args, &mut i, arg)?;
                bit_depth = parse_bit_depth(&val)?;
            }
            "--max-seconds" => {
                let secs = parse_nonnegative_f64_arg(args, &mut i, arg)?;
                max_seconds = if secs == 0.0 { None } else { Some(secs) };
            }
            "--synthetic" => synthetic = true,
            "--fixtures-dir" => {
                let raw = next_value(args, &mut i, arg)?;
                fixtures_dir = Some(expand_tilde(&raw));
            }
            "-q" | "--quiet" => quiet = true,
            flag if flag.starts_with('-') => {
                return Err(unknown_flag_error(flag, "torture-suite", VALID_FLAGS));
            }
            pos => {
                return Err(CliError::usage(
                    format!("unexpected positional argument '{pos}' for 'torture-suite'"),
                    Some("run 'sacredwaves torture-suite --help' for usage".to_string()),
                ));
            }
        }
        i += 1;
    }

    fs::create_dir_all(&out_dir).map_err(|e| {
        CliError::runtime(
            format!("failed to create output dir '{}': {e}", out_dir.display()),
            None,
        )
    })?;

    let corners = resolve_torture_fixtures(synthetic, fixtures_dir.as_deref());
    let decomposer = DefaultMorphologyDecomposer::new();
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

    let mut fixture_anatomies: Vec<(&'static str, SoundAnatomy)> =
        Vec::with_capacity(corners.len());
    let mut manifest_fixtures = Vec::with_capacity(corners.len());
    let mut manifest_renders = Vec::new();

    for corner in &corners {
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
        let anatomy = decomposer.decompose(&audio).map_err(|e| {
            CliError::runtime(
                format!("failed to decompose fixture '{}': {e}", corner.slug),
                None,
            )
        })?;

        let duration_sec = if anatomy.sample_rate > 0 {
            anatomy.total_samples as f64 / anatomy.sample_rate as f64
        } else {
            0.0
        };
        manifest_fixtures.push(ManifestFixture {
            slug: corner.slug.to_string(),
            path: corner.input_spec.clone(),
            sample_rate: anatomy.sample_rate,
            channels: anatomy.num_channels,
            duration_sec,
            transient_count: anatomy.transients.events.len(),
            partial_count: anatomy.tonal.tracks.len(),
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
            let res = synthesizer
                .synthesize_with_stats(
                    &sculpted,
                    preset.params.macros.time_stretch,
                    preset.params.output_gain_db,
                    preset.params.bypass_ceiling,
                    LayerMask::default(),
                    None,
                )
                .ok_or_else(|| CliError::runtime("synthesis failed unexpectedly", None))?;
            let render_ms = t0.elapsed().as_millis();

            let out_wav = corner_dir.join(format!("{}.wav", preset.slug));
            audio_io::save_wav(&out_wav, &res.audio, bit_depth).map_err(|e| {
                CliError::runtime(format!("failed to save '{}': {e}", out_wav.display()), None)
            })?;

            let metrics = compute_audio_metrics(&res.audio);
            if !quiet {
                println!(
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
                output_path: out_wav.to_string_lossy().to_string(),
                duration_sec: metrics.duration_sec,
                rms: metrics.rms,
                peak: metrics.peak,
                rms_dbfs: metrics.rms_dbfs,
                peak_dbfs: metrics.peak_dbfs,
                ceiling_samples: res.ceiling_samples,
                transient_count: sculpted.transients.events.len(),
                render_ms,
            });
        }

        fixture_anatomies.push((corner.slug, anatomy));
    }

    let find_anatomy = |slug: &str| -> Result<&SoundAnatomy, CliError> {
        fixture_anatomies
            .iter()
            .find(|(s, _)| *s == slug)
            .map(|(_, a)| a)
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

    // 1. chimera_cats_body_x_hiphop_hits_dust.wav
    {
        let host = find_anatomy("corner2_polyphonic")?;
        let donor = find_anatomy("corner1_percussive")?;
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
        let res = synthesizer
            .synthesize_with_stats(&composed, 1.0, 0.0, false, LayerMask::default(), None)
            .ok_or_else(|| CliError::runtime("synthesis failed unexpectedly", None))?;
        let render_ms = t0.elapsed().as_millis();

        let out_wav = chimeras_dir.join("chimera_cats_body_x_hiphop_hits_dust.wav");
        audio_io::save_wav(&out_wav, &res.audio, bit_depth).map_err(|e| {
            CliError::runtime(format!("failed to save '{}': {e}", out_wav.display()), None)
        })?;
        let metrics = compute_audio_metrics(&res.audio);
        if !quiet {
            println!(
                "[chimera] cats_x_hiphop -> {} ({:.2}s, rms={:.4}, peak={:.4}, {}ms)",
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
            preset: "chimera_cats_body_x_hiphop_hits_dust".to_string(),
            output_path: out_wav.to_string_lossy().to_string(),
            duration_sec: metrics.duration_sec,
            rms: metrics.rms,
            peak: metrics.peak,
            rms_dbfs: metrics.rms_dbfs,
            peak_dbfs: metrics.peak_dbfs,
            ceiling_samples: res.ceiling_samples,
            transient_count: composed.transients.events.len(),
            render_ms,
        });
    }

    // 2. chimera_sub_body_x_skitter_drift.wav (with sub_lock = 1.0)
    {
        let host = find_anatomy("corner4_subbass")?;
        let donor = find_anatomy("corner3_microtexture")?;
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
        let res = synthesizer
            .synthesize_with_stats(&locked, 1.0, 0.0, false, LayerMask::default(), None)
            .ok_or_else(|| CliError::runtime("synthesis failed unexpectedly", None))?;
        let render_ms = t0.elapsed().as_millis();

        let out_wav = chimeras_dir.join("chimera_sub_body_x_skitter_drift.wav");
        audio_io::save_wav(&out_wav, &res.audio, bit_depth).map_err(|e| {
            CliError::runtime(format!("failed to save '{}': {e}", out_wav.display()), None)
        })?;
        let metrics = compute_audio_metrics(&res.audio);
        if !quiet {
            println!(
                "[chimera] sub_x_skitter -> {} ({:.2}s, rms={:.4}, peak={:.4}, {}ms)",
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
            preset: "chimera_sub_body_x_skitter_drift".to_string(),
            output_path: out_wav.to_string_lossy().to_string(),
            duration_sec: metrics.duration_sec,
            rms: metrics.rms,
            peak: metrics.peak,
            rms_dbfs: metrics.rms_dbfs,
            peak_dbfs: metrics.peak_dbfs,
            ceiling_samples: res.ceiling_samples,
            transient_count: locked.transients.events.len(),
            render_ms,
        });
    }

    // 3. extreme_physics_glass_fracture_corner1.wav
    {
        let host = find_anatomy("corner1_percussive")?;
        let extreme_spec = presets::find_preset("08_extreme_glass_fracture").ok_or_else(|| {
            CliError::runtime("missing built-in preset '08_extreme_glass_fracture'", None)
        })?;

        let t0 = Instant::now();
        let sculpted = operator.apply(host, &extreme_spec.params);
        let res = synthesizer
            .synthesize_with_stats(
                &sculpted,
                extreme_spec.params.macros.time_stretch,
                extreme_spec.params.output_gain_db,
                extreme_spec.params.bypass_ceiling,
                LayerMask::default(),
                None,
            )
            .ok_or_else(|| CliError::runtime("synthesis failed unexpectedly", None))?;
        let render_ms = t0.elapsed().as_millis();

        let out_wav = chimeras_dir.join("extreme_physics_glass_fracture_corner1.wav");
        audio_io::save_wav(&out_wav, &res.audio, bit_depth).map_err(|e| {
            CliError::runtime(format!("failed to save '{}': {e}", out_wav.display()), None)
        })?;
        let metrics = compute_audio_metrics(&res.audio);
        if !quiet {
            println!(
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
            output_path: out_wav.to_string_lossy().to_string(),
            duration_sec: metrics.duration_sec,
            rms: metrics.rms,
            peak: metrics.peak,
            rms_dbfs: metrics.rms_dbfs,
            peak_dbfs: metrics.peak_dbfs,
            ceiling_samples: res.ceiling_samples,
            transient_count: sculpted.transients.events.len(),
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
    fs::write(&manifest_path, manifest_json).map_err(|e| {
        CliError::runtime(
            format!("failed to write '{}': {e}", manifest_path.display()),
            None,
        )
    })?;

    if !quiet {
        println!(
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
            "    {{\n      \"slug\": {},\n      \"path\": {},\n      \"sample_rate\": {},\n      \"channels\": {},\n      \"duration_sec\": {},\n      \"transient_count\": {},\n      \"partial_count\": {}\n    }}{}\n",
            json_str(&f.slug),
            json_str(&f.path),
            f.sample_rate,
            f.channels,
            fmt_json_f64(f.duration_sec),
            f.transient_count,
            f.partial_count,
            comma
        ));
    }
    out.push_str("  ],\n");

    out.push_str("  \"renders\": [\n");
    for (idx, r) in renders.iter().enumerate() {
        let comma = if idx + 1 < renders.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\n      \"category\": {},\n      \"corner\": {},\n      \"preset\": {},\n      \"output_path\": {},\n      \"duration_sec\": {},\n      \"rms\": {},\n      \"peak\": {},\n      \"rms_dbfs\": {},\n      \"peak_dbfs\": {},\n      \"ceiling_samples\": {},\n      \"transient_count\": {},\n      \"render_ms\": {}\n    }}{}\n",
            json_str(&r.category),
            json_str(&r.corner),
            json_str(&r.preset),
            json_str(&r.output_path),
            fmt_json_f64(r.duration_sec),
            fmt_json_f64(r.rms),
            fmt_json_f64(r.peak),
            fmt_json_f64(r.rms_dbfs),
            fmt_json_f64(r.peak_dbfs),
            r.ceiling_samples,
            r.transient_count,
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
    let status = Command::new("open").arg(url).status();
    #[cfg(target_os = "linux")]
    let status = Command::new("xdg-open").arg(url).status();
    #[cfg(target_os = "windows")]
    let status = Command::new("cmd").args(["/c", "start", "", url]).status();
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

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return print_subcommand_help("serve"),
            "--port" => port = parse_u16_arg(args, &mut i, arg)?,
            "--exports" => {
                let raw = next_value(args, &mut i, arg)?;
                exports = validate_output_path(&raw, arg)?;
            }
            "--open" => open_browser = true,
            "-q" | "--quiet" => quiet = true,
            flag if flag.starts_with('-') => {
                return Err(unknown_flag_error(flag, "serve", VALID_FLAGS));
            }
            pos => {
                return Err(CliError::usage(
                    format!("unexpected positional argument '{pos}' for 'serve'"),
                    Some(
                        "usage: sacredwaves serve [--port 7878] [--exports exports] [--open]"
                            .to_string(),
                    ),
                ));
            }
        }
        i += 1;
    }

    fs::create_dir_all(&exports).map_err(|e| {
        CliError::runtime(
            format!("failed to prepare exports dir '{}': {e}", exports.display()),
            None,
        )
    })?;

    if !quiet {
        println!("SacredWaves Workbench: http://127.0.0.1:{port}");
        println!("Exports directory:     {}", exports.display());
        println!("Press Ctrl+C to stop");
    }

    if open_browser {
        spawn_browser_when_ready(port, quiet);
    }

    workbench_server::serve_workbench(port, &exports)
        .map_err(|e| CliError::runtime(format!("workbench server error: {e}"), None))
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn test_normalize_args_splits_long_and_short_eq() {
        let norm = normalize_args(&s_vec(&[
            "sculpt",
            "in=1.wav",
            "-o=out.wav",
            "--pitch-erb=-3.5",
            "--bit-depth=32",
            "--extreme",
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
            ]
        );
    }

    #[test]
    fn test_version_and_help_exit_cleanly() {
        assert!(run(&s_vec(&["-V"])).is_ok());
        assert!(run(&s_vec(&["--version"])).is_ok());
        assert!(run(&s_vec(&["version"])).is_ok());
        assert!(run(&s_vec(&["--help"])).is_ok());
        assert!(run(&s_vec(&["-h"])).is_ok());
        assert!(run(&s_vec(&["help"])).is_ok());
        for sub in [
            "analyze",
            "sculpt",
            "chimera",
            "presets",
            "stems",
            "demo",
            "torture-suite",
            "serve",
        ] {
            assert!(run(&s_vec(&[sub, "--help"])).is_ok());
            assert!(run(&s_vec(&["help", sub])).is_ok());
        }
    }

    #[test]
    fn test_exit_codes_and_levenshtein_hints() {
        let err_empty = run(&[]).unwrap_err();
        assert_eq!(err_empty.kind, ExitKind::Usage);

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
            resolve_cli_preset("glass_bell").unwrap().slug,
            "02_inharmonic_glass_bell"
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

        let err_dash = run(&s_vec(&["sculpt", "demo:corner1", "-o", "-"])).unwrap_err();
        assert_eq!(err_dash.kind, ExitKind::Usage);

        let err_dash_eq =
            run(&normalize_args(&s_vec(&["sculpt", "demo:corner1", "-o=-"]))).unwrap_err();
        assert_eq!(err_dash_eq.kind, ExitKind::Usage);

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
        let json = build_presets_json();
        assert!(json.contains("\"schema_version\": 1"));
        assert!(json.contains("\"06b_hits_only\""));
        assert!(json.contains("\"09_dusty_lofi_cassette\""));
        assert!(json.contains("\"10_clean_sub_phone_bass\""));
        assert!(json.contains("\"11_shimmer_chord_polish\""));
        assert!(json.contains("\"body_x_drum_hits\""));
        assert!(json.contains("\"output_gain_db\""));

        let mut p = SculptParams::default();
        p.macros.pitch_shift_erb = 2.123_456_789_012_3;
        p.output_gain_db = -2.5;
        p.bypass_ceiling = true;
        p.nonlinear.transient_nonlinear = 0.0;
        let c = ChimeraParams {
            alignment: AlignmentMode::StretchDonorToHost,
            transients_from_donor: 0.85,
            ..ChimeraParams::default()
        };

        let patch_text = format_patch_json(&p, Some(&c));
        let (parsed_p, parsed_c) = presets::parse_sculpt_patch_json(&patch_text).unwrap();
        assert!((parsed_p.macros.pitch_shift_erb - p.macros.pitch_shift_erb).abs() < 1e-15);
        assert_eq!(parsed_p.output_gain_db, -2.5);
        assert!(parsed_p.bypass_ceiling);
        assert_eq!(parsed_p.nonlinear.transient_nonlinear, 0.0);
        let parsed_c = parsed_c.unwrap();
        assert_eq!(parsed_c.alignment, AlignmentMode::StretchDonorToHost);
        assert_eq!(parsed_c.transients_from_donor, 0.85);
    }

    #[test]
    fn test_analyze_max_seconds_zero_and_demo_stems_chimera_commands() {
        let tmp = TempDirGuard::new("cmds");

        // analyze with --max-seconds 0
        run(&s_vec(&[
            "analyze",
            "demo:corner1_percussive",
            "--max-seconds",
            "0",
            "--json",
        ]))
        .expect("analyze demo corner1");

        // stems with sanitized demo filename
        let stems_dir = tmp.path.join("stems");
        run(&s_vec(&[
            "stems",
            "demo:corner1_percussive",
            "--out-dir",
            stems_dir.to_str().unwrap(),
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

        // sculpt with --write-patch, --export-stems, --output-gain-db, --bypass-ceiling, --mutate
        let sculpt_wav = tmp.path.join("sculpted.wav");
        let patch_file = tmp.path.join("patch.json");
        let sculpt_stems = tmp.path.join("sculpt_stems");
        run(&s_vec(&[
            "sculpt",
            "demo:corner1",
            "-o",
            sculpt_wav.to_str().unwrap(),
            "--preset",
            "03_per_layer_squeeze_warmth",
            "--preserve-transients",
            "--duck-dust",
            "0.3",
            "--output-gain-db",
            "1.5",
            "--bypass-ceiling",
            "--bit-depth",
            "32",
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
        assert!(patch_file.is_file());
        assert!(sculpt_stems.join("corner1_percussive_body.wav").is_file());

        // chimera with --recipe + Phase 1-3 overrides
        let chimera_wav = tmp.path.join("chimera.wav");
        run(&s_vec(&[
            "chimera",
            "demo:corner2_polyphonic",
            "demo:corner1_percussive",
            "-o",
            chimera_wav.to_str().unwrap(),
            "--recipe",
            "body_x_drum_hits",
            "--micro-drift",
            "1.2",
            "--sub-clean-cutoff",
            "90",
            "--max-seconds",
            "0.25",
            "--json",
        ]))
        .expect("chimera --recipe");
        assert!(chimera_wav.is_file());

        // presets subcommand
        run(&s_vec(&["presets", "--json"])).expect("presets --json");

        // demo subcommand
        let demo_dir = tmp.path.join("demo_showcase");
        run(&s_vec(&[
            "demo",
            "--out",
            demo_dir.to_str().unwrap(),
            "--bit-depth",
            "16",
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
    }

    #[test]
    fn test_torture_fixture_resolution_portable_fallback() {
        let resolved = resolve_torture_fixtures(true, None);
        assert_eq!(resolved.len(), 4);
        assert_eq!(resolved[0].input_spec, "demo:corner1_percussive");
        assert_eq!(resolved[3].input_spec, "demo:corner4_subbass");

        let tmp = TempDirGuard::new("fixtures");
        fs::write(tmp.path.join("01_my_hiphop_loop.wav"), b"stub").unwrap();
        fs::write(tmp.path.join("extra_zebra.wav"), b"stub").unwrap();
        let resolved_dir = resolve_torture_fixtures(false, Some(&tmp.path));
        assert!(resolved_dir[0]
            .input_spec
            .ends_with("01_my_hiphop_loop.wav"));
        assert!(resolved_dir[1].input_spec.ends_with("extra_zebra.wav"));
        assert_eq!(resolved_dir[2].input_spec, "demo:corner3_microtexture");
        assert_eq!(resolved_dir[3].input_spec, "demo:corner4_subbass");
    }

    #[test]
    fn test_sculpt_overrides_apply_all_fields() {
        let ov = SculptOverrides {
            pitch_erb: Some(1.5),
            dispersion: Some(2.0),
            time_stretch: Some(1.25),
            tone_tilt: Some(-0.3),
            micro_drift: Some(0.5),
            punch: Some(1.8),
            tonal_mix: Some(0.9),
            dust_mix: Some(1.4),
            sub_lock: Some(0.8),
            blend_clash: Some(0.4),
            squeeze: Some(0.6),
            squeeze_ratio: Some(4.0),
            warmth: Some(2.5),
            asymmetry: Some(-0.2),
            fracture: Some(0.7),
            duck: Some(0.3),
            shimmer: Some(0.25),
            tonal_nl: Some(0.85),
            transient_nl: Some(0.15),
            dust_nl: Some(0.75),
            duck_dust: Some(0.5),
            dissonance: Some(0.55),
            roughness: Some(1.1),
            sub_clean_cutoff: Some(85.0),
            sub_clean: Some(0.95),
            missing_fund: Some(0.45),
            output_gain_db: Some(-3.0),
            bypass_ceiling: Some(true),
            extreme: true,
        };
        let mut params = SculptParams::default();
        ov.apply_to(&mut params);
        assert_eq!(params.macros.pitch_shift_erb, 1.5);
        assert_eq!(params.macros.dispersion_stretch, 2.0);
        assert_eq!(params.macros.time_stretch, 1.25);
        assert_eq!(params.macros.tone_body_tilt, -0.3);
        assert_eq!(params.macros.micro_drift_scale, 0.5);
        assert_eq!(params.macros.hit_punch, 1.8);
        assert_eq!(params.macros.tonal_mix, 0.9);
        assert_eq!(params.macros.dust_mix, 1.4);
        assert_eq!(params.macros.sub_lock, 0.8);
        assert_eq!(params.macros.blend_clash, 0.4);
        assert_eq!(params.nonlinear.squeeze_amount, 0.6);
        assert_eq!(params.nonlinear.squeeze_ratio, 4.0);
        assert_eq!(params.nonlinear.warmth_drive, 2.5);
        assert_eq!(params.nonlinear.warmth_asymmetry, -0.2);
        assert_eq!(params.nonlinear.fracture_steps, 0.7);
        assert_eq!(params.nonlinear.transient_duck_tonal, 0.3);
        assert_eq!(params.nonlinear.tonal_excite_dust, 0.25);
        assert_eq!(params.nonlinear.tonal_nonlinear, 0.85);
        assert_eq!(params.nonlinear.transient_nonlinear, 0.15);
        assert_eq!(params.nonlinear.dust_nonlinear, 0.75);
        assert_eq!(params.nonlinear.duck_dust, 0.5);
        assert_eq!(params.psycho.dissonance_gravity, 0.55);
        assert_eq!(params.psycho.roughness_boost, 1.1);
        assert_eq!(params.psycho.sub_clean_cutoff_hz, 85.0);
        assert_eq!(params.psycho.sub_clean_strength, 0.95);
        assert_eq!(params.psycho.missing_fundamental, 0.45);
        assert_eq!(params.output_gain_db, -3.0);
        assert!(params.bypass_ceiling);
        assert!(params.extreme_physics);
    }

    #[test]
    fn test_chimera_precedence_and_bounds_warning() {
        let tmp = TempDirGuard::new("precedence");
        let base_patch = tmp.path.join("base.json");
        let mut patch_params = SculptParams::default();
        patch_params.macros.pitch_shift_erb = 3.0;
        patch_params.output_gain_db = -4.0;
        write_patch_file(&base_patch, &patch_params, None).unwrap();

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
        // CLI --pitch-erb 5.5 overrides --params-json 3.0; --params-json output_gain_db -4.0 overrides --preset
        assert!((p.macros.pitch_shift_erb - 5.5).abs() < 1e-12);
        assert!((p.output_gain_db - (-4.0)).abs() < 1e-12);
        assert!((p.macros.micro_drift_scale - 1.8).abs() < 1e-12);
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
}

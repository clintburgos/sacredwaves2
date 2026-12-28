//! Command-line interface and local workbench launcher for SacredWaves deterministic audio sculpting.

use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use sacredwaves_core::audio_io;
use sacredwaves_core::demo_fixtures;
use sacredwaves_core::ear_space;
use sacredwaves_core::presets::{self, ParamRange};
use sacredwaves_core::workbench_server;
use sacredwaves_core::{
    AlignmentMode, AnatomyOperator, AudioBuffer, ChimeraComposer, ChimeraParams,
    DefaultChimeraComposer, DefaultMacroExtractor, DefaultMorphologyDecomposer, DustLayer, EarGrid,
    ExportBitDepth, LayerMask, LayerWarmthState, MacroExtractor, MorphologyDecomposer,
    PartialPoint, PartialTrack, PhaseCoherentSynthesizer, SculptParams, SoundAnatomy,
    SynthesizeResult, TonalLayer, TransientEvent, TransientLayer, UnifiedAnatomyOperator,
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
    provenance: &'static str,
    sample_rate: u32,
    channels: usize,
    duration_sec: f64,
    transient_count: usize,
    partial_count: usize,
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
    ceiling_samples: usize,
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

fn main() {
    let raw_args: Vec<String> = env::args().collect();
    let args = normalize_args(&raw_args[1..]);
    let json_errors = has_json_flag(&args);
    if let Err(err) = run(&args) {
        if json_errors {
            eprintln!("{}", format_cli_error_json(&err));
        } else {
            eprintln!("error: {}", err.message);
            if let Some(hint) = err.hint {
                eprintln!("hint: {hint}");
            }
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
    ("lofi", "09_dusty_lofi_cassette"),
    ("lofi_cassette", "09_dusty_lofi_cassette"),
    ("cassette", "09_dusty_lofi_cassette"),
    ("clean_sub", "10_clean_sub_phone_bass"),
    ("shimmer_polish", "11_shimmer_chord_polish"),
    ("sp404", "12_sp404_vinyl_glue"),
    ("vinyl_glue", "12_sp404_vinyl_glue"),
    ("vhs_wobble", "13_vhs_wobble_pad"),
    ("vhs", "13_vhs_wobble_pad"),
    ("glacial_drone", "14_glacial_ambient_drone"),
    ("ambient_drone", "14_glacial_ambient_drone"),
];

fn aliases_for_slug(slug: &str) -> Vec<&'static str> {
    PRESET_ALIASES
        .iter()
        .filter_map(|&(alias, target)| (target == slug).then_some(alias))
        .collect()
}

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

fn closest_substring_or_edit<'a>(
    query: &str,
    candidates: &[&'a str],
    max_dist: usize,
) -> Option<&'a str> {
    let q_norm = query.trim().to_ascii_lowercase().replace('-', "_");
    if q_norm.len() >= 3 {
        let mut sub_best: Option<(&'a str, usize)> = None;
        for &cand in candidates {
            let c_norm = cand.to_ascii_lowercase().replace('-', "_");
            if c_norm.contains(&q_norm) || q_norm.contains(&c_norm) {
                let d = levenshtein(&q_norm, &c_norm);
                match sub_best {
                    Some((_, best_d)) if d >= best_d => {}
                    _ => sub_best = Some((cand, d)),
                }
            }
        }
        if let Some((cand, _)) = sub_best {
            return Some(cand);
        }
    }
    closest_match(query, candidates, max_dist)
}

fn unknown_preset_error(name: &str) -> CliError {
    let all = presets::builtin_presets();
    let mut candidates: Vec<&str> = Vec::with_capacity(all.len() * 3 + PRESET_ALIASES.len());
    for &(alias, _) in PRESET_ALIASES {
        candidates.push(alias);
    }
    for p in &all {
        candidates.push(p.slug);
        if let Some((_, tail)) = p.slug.split_once('_') {
            candidates.push(tail);
        }
        candidates.push(p.name);
    }
    let hint = match closest_substring_or_edit(name, &candidates, 8) {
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
    let hint = match closest_substring_or_edit(name, &candidates, 8) {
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
            print_top_help();
            Ok(())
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
        "serve" => cmd_serve(&args[1..]),
        other if other.starts_with('-') => Err(CliError::usage(
            format!("unknown top-level option '{other}'"),
            Some("run 'sacredwaves --help' for valid commands and options".to_string()),
        )),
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
    analyze         Decompose audio into 3-morphology IR and print macro telemetry
    sculpt          Apply preset, JSON patch, and macro/nonlinear/psychoacoustic sculpting
    chimera         Cross-graft donor morphology onto host audio with full sculpting
    presets         List built-in presets/recipes or inspect a specific preset
    stems           Decompose audio and export Body, Hits, and Dust WAV stems
    demo            Render the 5-file built-in demo showcase (< 3s, no files needed)
    torture-suite   Render the 4-corner benchmark suite + manifest.json
    serve           Start the local zero-framework HTTP workbench server
    help            Show top-level or per-subcommand help
    version         Print version information

OPTIONS:
    -h, --help      Print help (use 'sacredwaves help <command>' for details)
    -v, -V, --version  Print version

EXIT CODES:
    0   Success
    1   Runtime, I/O, audio decode, or synthesis failure
    2   Invalid CLI usage, unknown flag/preset, or out-of-range syntax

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
        let aliases = aliases_for_slug(p.slug);
        let alias_str = if aliases.is_empty() {
            String::new()
        } else {
            format!(" [aliases: {}]", aliases.join(", "))
        };
        out.push_str(&format!(
            "    {:<28} {}{}{} — {}\n",
            p.slug, p.name, ext, alias_str, p.description
        ));
    }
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
    --fft-size 2048|4096  STFT window size (default: 2048)
    --max-seconds <f64>   Trim input clip before analysis (0 = full untrimmed clip)
    --export-ir <file>    Save binary 3-morphology SoundAnatomy IR cache to file
    --json                Emit schema_version 1 JSON telemetry
    -q, --quiet           Suppress non-error informational lines
    -h, --help            Print help for analyze"
        ),
        "sculpt" => {
            out_println!(
                "\
USAGE:
    sacredwaves sculpt <input_path|demo:corner*|-> (-o <output.wav|-> | --out-dir <dir>) [OPTIONS]
    sacredwaves sculpt --load-ir <file.ir> (-o <output.wav|-> | --out-dir <dir>) [OPTIONS]

OPTIONS:
    -o, --output <path|->      Output .wav path (or '-' for stdout WAV; conflicts with --out-dir/--json)
    --out-dir <dir>            Batch output directory for 1+ inputs (conflicts with -o)
    --preset <name>            Base built-in preset slug, alias, or name
    --params-json <file|->     Load JSON patch (or '-' for stdin) and merge onto --preset
    --write-patch <file|->     Write resolved SculptParams JSON patch (or '-' for stdout)
    --export-stems <dir>       Also export *_body.wav, *_hits.wav, *_dust.wav stems
    --stem-prefix <prefix>     Override stem filename prefix (default: -o stem or input stem)
    --solo body|hits|dust      Non-destructively solo layer (repeatable)
    --mute body|hits|dust      Non-destructively mute layer (repeatable)
    --fft-size 2048|4096       STFT window size (default: 2048)
    --save-ir <file>           Save decomposed SoundAnatomy IR cache (single input only)
    --load-ir <file>           Skip audio load/decompose and reuse cached SoundAnatomy IR
    --bit-depth 16|24|32|32f|float32  Output WAV format (default: 24)
    --max-seconds <f64>        Trim input audio (0 = full untrimmed clip)
    --mutate <0..1>            Apply deterministic random parameter perturbation
    --mutate-all               Also mutate Pitch, Time Stretch, and Sub-Lock during --mutate
    --seed <u64>               Seed for --mutate
    --extreme                  Enable super-physical parameter bounds
    -q, --quiet                Suppress warnings and progress lines
    --json                     Emit schema_version 1 JSON summary
    -h, --help                 Print help for sculpt

PHASE 1 MACRO FLAGS:
    --pitch-erb <f64>          Pitch shift in ERB units (default: 0.0)
    --pitch-semitones <st>     Exact 2^(st/12) Hz pitch scaling on non-sub tonal partials
    --dispersion <f64>         Inharmonic dispersion stretch (default: 1.0)
    --time-stretch <f64>       Onset-locked time stretch >0 (default: 1.0)
    --tone-tilt <f64>          Spectral tilt in ERB space (default: 0.0)
    --micro-drift, --drift <f64>  Micro-drift volatility scale (default: 1.0)
    --punch <f64>              Transient hit punch (default: 1.0)
    --tonal-mix <f64>          Tonal body gain (default: 1.0)
    --dust-mix <f64>           Stochastic dust gain (default: 1.0)
    --sub-lock <f64>           Alias for --sub-clean (sets unified sub-clean & sub-lock [0..1])
    --blend-clash <f64>        Alias for --dissonance (sets unified dissonance gravity [-1..1])

PHASE 2 NONLINEAR FLAGS:
    --squeeze <f64>            Per-bucket squeeze amount [0..1] (default: 0.0)
    --squeeze-ratio <f64>      Squeeze compression ratio >=1.0 (default: 1.0)
    --warmth <f64>             Harmonic saturation drive (default: 0.0)
    --asymmetry <f64>          Even/odd warmth asymmetry [-1..1] (default: 0.0)
    --fracture <f64>           Stepped ERB/amp fracture [0..1] (default: 0.0)
    --duck <f64>               Transient-to-tonal ducking [0..1] (default: 0.0)
    --duck-release-ms <ms>     Transient ducking release time in ms (default: 120.0)
    --shimmer <f64>            Tonal-to-dust shimmer [0..1] (default: 0.0)
    --tonal-nl <f64>           Tonal nonlinear scale [0..1] (default: 1.0)
    --transient-nl <f64>       Transient nonlinear scale [0..1] (default: 1.0)
    --preserve-transients      Alias for --transient-nl 0.0
    --preserve-transient-crest Skip dynamic squeeze on transient hits while keeping warmth
    --dust-nl <f64>            Dust nonlinear scale [0..1] (default: 1.0)
    --duck-dust <f64>          Transient-to-dust ducking [0..1] (default: 0.0)

PHASE 3 PSYCHOACOUSTIC & OUTPUT FLAGS:
    --dissonance <f64>         Unified dissonance gravity (alias: --blend-clash, default: 0.0)
    --roughness <f64>          Critical-band roughness boost (default: 0.0)
    --sub-clean-cutoff <hz>    Sub-bass protection cutoff Hz (default: 100.0)
    --sub-clean <f64>          Unified sub-clean strength [0..1] (alias: --sub-lock, default: 0.0)
    --sub-mono                 Fold stereo < sub-clean-cutoff Hz sub energy to mono phase
    --missing-fund <f64>       Missing fundamental synthesis (default: 0.0)
    --output-gain-db <db>      Master trim dB before soft ceiling (default: 0.0)
    --bypass-ceiling           Bypass 0.9999 soft-ceiling limiter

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

CHIMERA OPTIONS:
    -o, --output <path|->      Output .wav path (or '-' for stdout WAV; required)
    --recipe <name>            Curated built-in chimera recipe
    --preset <name>            Built-in sculpt preset applied after grafting
    --params-json <file|->     Load JSON patch (or '-' for stdin) and merge onto recipe/preset
    --write-patch <file|->     Write resolved SculptParams + ChimeraParams JSON patch (or '-')
    --export-stems <dir>       Also export *_body.wav, *_hits.wav, *_dust.wav stems
    --stem-prefix <prefix>     Override stem filename prefix (default: -o stem or host_x_donor)
    --solo body|hits|dust      Non-destructively solo layer (repeatable)
    --mute body|hits|dust      Non-destructively mute layer (repeatable)
    --fft-size 2048|4096       STFT window size for host & donor (default: 2048)
    --align loop|stretch|trim  Clip length alignment (default: loop)
    --body <f64>               Body envelope transport [0..1] (default: 0.0)
    --drift <f64>              Donor micro-drift graft [0..1] (vs --micro-drift scale; default: 0.0)
    --transients <f64>         Donor transient attack graft [0..1] (default: 0.0)
    --dust <f64>               Donor stochastic dust graft [0..1] (default: 0.0)
    --bit-depth 16|24|32|32f|float32  Output WAV format (default: 24)
    --max-seconds <f64>        Trim host/donor audio (0 = full untrimmed clip)
    --mutate <0..1>            Apply deterministic random perturbation
    --mutate-all               Also mutate Pitch, Time Stretch, and Sub-Lock during --mutate
    --seed <u64>               Seed for --mutate
    --extreme                  Enable super-physical parameter bounds
    -q, --quiet                Suppress warnings and progress lines
    --json                     Emit schema_version 1 JSON summary
    -h, --help                 Print help for chimera

PHASE 1-3 SCULPT FLAGS (applied after chimera grafting):
    --pitch-erb <f64>, --pitch-semitones <st>, --dispersion <f64>, --time-stretch <f64>,
    --tone-tilt <f64>, --micro-drift <f64> (volatility multiplier vs --drift graft),
    --punch <f64>, --tonal-mix <f64>, --dust-mix <f64>,
    --sub-lock <f64> (alias for --sub-clean), --blend-clash <f64> (alias for --dissonance),
    --squeeze <f64>, --squeeze-ratio <f64>, --warmth <f64>, --asymmetry <f64>,
    --fracture <f64>, --duck <f64>, --duck-release-ms <ms>, --shimmer <f64>,
    --tonal-nl <f64>, --transient-nl <f64>, --preserve-transients,
    --preserve-transient-crest, --dust-nl <f64>, --duck-dust <f64>,
    --dissonance <f64>, --roughness <f64>, --sub-clean-cutoff <hz>, --sub-clean <f64>,
    --sub-mono, --missing-fund <f64>, --output-gain-db <db>, --bypass-ceiling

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
    --json        Emit schema_version 1 JSON listing all presets/recipes or inspecting one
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
        "stems" => out_println!(
            "\
USAGE:
    sacredwaves stems <input_path|demo:corner*|->... --out-dir <dir> [OPTIONS]
    sacredwaves stems --load-ir <file.ir> --out-dir <dir> [OPTIONS]

OPTIONS:
    --out-dir <dir>            Output directory for *_body.wav, *_hits.wav, *_dust.wav (required)
    --stem-prefix <prefix>     Override stem filename prefix (single input only)
    --preset <name>            Built-in preset applied before stem rendering
    --params-json <file|->     Load JSON patch (or '-' for stdin) and merge onto --preset
    --write-patch <file|->     Write resolved SculptParams JSON patch
    --solo body|hits|dust      Export only soloed stem layer(s) (repeatable)
    --mute body|hits|dust      Omit muted stem layer(s) (repeatable)
    --fft-size 2048|4096       STFT window size (default: 2048)
    --save-ir <file>           Save decomposed SoundAnatomy IR cache (single input only)
    --load-ir <file>           Skip audio load/decompose and reuse cached SoundAnatomy IR
    --bit-depth 16|24|32|32f|float32  Output WAV format (default: 24)
    --max-seconds <f64>        Trim input clip before analysis (0 = full untrimmed clip)
    --mutate <0..1>            Apply deterministic random parameter perturbation
    --mutate-all               Also mutate Pitch, Time Stretch, and Sub-Lock during --mutate
    --seed <u64>               Seed for --mutate
    --extreme                  Enable super-physical parameter bounds
    --json                     Emit schema_version 1 JSON summary
    -q, --quiet                Suppress progress lines
    -h, --help                 Print help for stems

PHASE 1-3 SCULPT FLAGS:
    Supports all sculpt Phase 1-3 flags including --pitch-erb, --pitch-semitones,
    --sub-clean / --sub-lock, --dissonance / --blend-clash, --duck-release-ms,
    --preserve-transient-crest, --sub-mono, --output-gain-db, --bypass-ceiling."
        ),
        "demo" => out_println!(
            "\
USAGE:
    sacredwaves demo [OPTIONS]

Renders the 5-file built-in showcase (01_demo1_original, 02_demo2_glass_bell,
03_demo1_squeeze_warmth, 04_demo2_lofi_cassette, 05_chimera_body_x_drum_hits)
using zero external audio files.

OPTIONS:
    --out <dir>                       Output directory (default: exports/demo_showcase)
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
automatic per-corner fallback to built-in demo:corner1..4) and renders 8 presets +
3 Phase 4/extreme renders + manifest.json.

OPTIONS:
    --out <dir>                       Output directory (default: exports/torture_suite)
    --bit-depth 16|24|32|32f|float32  Output WAV format (default: 24)
    --max-seconds <f64>               Max clip duration per fixture (default: 12.0; 0 = untrimmed)
    --synthetic                       Force built-in deterministic demo:corner1..4 fixtures
    --fixtures-dir <dir>              Directory of local WAV/M4A/FLAC fixtures
    --json                            Emit schema_version 1 JSON summary
    -q, --quiet                       Suppress progress lines
    -h, --help                        Print help for torture-suite"
        ),
        "serve" => out_println!(
            "\
USAGE:
    sacredwaves serve [OPTIONS]

OPTIONS:
    --port <u16>      TCP port to bind (default: 7878; 0 picks an ephemeral port)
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
    solo_tonal: bool,
    solo_transients: bool,
    solo_dust: bool,
    mute_tonal: bool,
    mute_transients: bool,
    mute_dust: bool,
}

impl SoloMuteSelection {
    fn any_set(self) -> bool {
        self.solo_tonal
            || self.solo_transients
            || self.solo_dust
            || self.mute_tonal
            || self.mute_transients
            || self.mute_dust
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
        if self.any_set() {
            LayerMask::from_solo_mute(
                self.solo_tonal,
                self.solo_transients,
                self.solo_dust,
                self.mute_tonal,
                self.mute_transients,
                self.mute_dust,
            )
        } else {
            json_mask.unwrap_or_default()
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
{indent}    \"duck_dust\": {},\n\
{indent}    \"duck_release_ms\": {},\n\
{indent}    \"preserve_transient_crest\": {}\n\
{indent}  }},\n\
{indent}  \"psycho\": {{\n\
{indent}    \"dissonance_gravity\": {},\n\
{indent}    \"roughness_boost\": {},\n\
{indent}    \"sub_clean_cutoff_hz\": {},\n\
{indent}    \"sub_clean_strength\": {},\n\
{indent}    \"missing_fundamental\": {},\n\
{indent}    \"sub_mono_fold\": {}\n\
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
        fmt_json_f64(n.duck_release_ms),
        n.preserve_transient_crest,
        fmt_json_f64(p.dissonance_gravity),
        fmt_json_f64(p.roughness_boost),
        fmt_json_f64(p.sub_clean_cutoff_hz),
        fmt_json_f64(p.sub_clean_strength),
        fmt_json_f64(p.missing_fundamental),
        p.sub_mono_fold,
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

fn format_patch_json(
    params: &SculptParams,
    chimera: Option<&ChimeraParams>,
    mask: Option<LayerMask>,
) -> String {
    let mut out = String::from("{\n  \"schema_version\": 1,\n");
    if let Some(m) = mask {
        out.push_str(&format!(
            "  \"layer_mask\": {},\n",
            format_layer_mask_json(m)
        ));
    }
    out.push_str("  \"params\": ");
    out.push_str(&format_sculpt_params_json(params, "  "));
    if let Some(ch) = chimera {
        out.push_str(",\n  \"chimera\": ");
        out.push_str(&format_chimera_params_json(ch, "  "));
    }
    out.push_str("\n}\n");
    out
}

fn write_patch_target(
    target: &OutputTarget,
    params: &SculptParams,
    chimera: Option<&ChimeraParams>,
    mask: LayerMask,
) -> Result<(), CliError> {
    let content = format_patch_json(params, chimera, Some(mask));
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

fn merge_patch_json_str(
    base_params: &SculptParams,
    base_chimera: Option<&ChimeraParams>,
    raw: &str,
    spec: &str,
) -> Result<(SculptParams, Option<ChimeraParams>, Option<LayerMask>), CliError> {
    let (params, chimera) = presets::merge_sculpt_patch_json(base_params, base_chimera, raw)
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
    Ok((params, chimera, mask))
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
    mutate_all: bool,
) {
    if amount <= 0.0 {
        return;
    }
    let mut rng = seed ^ 0x5AC2_ED01_9E37_79B9;
    let ext = params.extreme_physics;

    if mutate_all {
        mutate_field(
            &mut params.macros.pitch_shift_erb,
            "pitch_shift_erb",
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

    mutate_field(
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
        &mut params.nonlinear.duck_release_ms,
        "duck_release_ms",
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
    params.macros.blend_clash = 0.0;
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
            *field = (*field + delta).clamp(0.0, 1.0);
        }
    }
}

fn apply_semitone_pitch_shift(anatomy: &mut SoundAnatomy, params: &SculptParams, semitones: f64) {
    if !semitones.is_finite() || semitones.abs() <= 1e-12 {
        return;
    }
    let ratio = 2.0_f64.powf(semitones / 12.0);
    let eff_sub_clean = params
        .macros
        .sub_lock
        .max(params.psycho.sub_clean_strength)
        .clamp(0.0, 1.0);
    let cutoff = if params.psycho.sub_clean_cutoff_hz.is_finite() {
        params.psycho.sub_clean_cutoff_hz.max(0.0)
    } else {
        100.0
    };
    for track in &mut anatomy.tonal.tracks {
        for pt in &mut track.points {
            let orig_hz = ear_space::hz_from_erb(pt.erb_smooth.max(0.0));
            let sub_factor = if orig_hz < cutoff {
                1.0 - eff_sub_clean
            } else {
                1.0
            };
            let eff_ratio = ratio.powf(sub_factor);
            let new_hz = (orig_hz * eff_ratio).max(0.0);
            pt.erb_smooth = ear_space::erb_from_hz(new_hz).max(0.0);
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
    transient_nl: Option<f64>,
    preserve_transient_crest: Option<bool>,
    dust_nl: Option<f64>,
    duck_dust: Option<f64>,
    roughness: Option<f64>,
    sub_clean_cutoff: Option<f64>,
    sub_mono_fold: Option<bool>,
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
            "--pitch-semitones" => self.pitch_semitones = Some(parse_f64_arg(args, i, flag)?),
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
            "--sub-lock" | "--sub-clean" => {
                self.sub_clean_strength = Some(parse_f64_arg(args, i, flag)?);
            }
            "--blend-clash" | "--dissonance" => {
                self.dissonance_gravity = Some(parse_f64_arg(args, i, flag)?);
            }
            "--squeeze" => self.squeeze = Some(parse_f64_arg(args, i, flag)?),
            "--squeeze-ratio" => self.squeeze_ratio = Some(parse_f64_arg(args, i, flag)?),
            "--warmth" => self.warmth = Some(parse_f64_arg(args, i, flag)?),
            "--asymmetry" => self.asymmetry = Some(parse_f64_arg(args, i, flag)?),
            "--fracture" => self.fracture = Some(parse_f64_arg(args, i, flag)?),
            "--duck" => self.duck = Some(parse_f64_arg(args, i, flag)?),
            "--duck-release-ms" => self.duck_release_ms = Some(parse_f64_arg(args, i, flag)?),
            "--shimmer" => self.shimmer = Some(parse_f64_arg(args, i, flag)?),
            "--tonal-nl" => self.tonal_nl = Some(parse_f64_arg(args, i, flag)?),
            "--transient-nl" => self.transient_nl = Some(parse_f64_arg(args, i, flag)?),
            "--preserve-transients" => self.transient_nl = Some(0.0),
            "--preserve-transient-crest" => self.preserve_transient_crest = Some(true),
            "--dust-nl" => self.dust_nl = Some(parse_f64_arg(args, i, flag)?),
            "--duck-dust" => self.duck_dust = Some(parse_f64_arg(args, i, flag)?),
            "--roughness" => self.roughness = Some(parse_f64_arg(args, i, flag)?),
            "--sub-clean-cutoff" => {
                self.sub_clean_cutoff = Some(parse_f64_arg(args, i, flag)?);
            }
            "--sub-mono" => self.sub_mono_fold = Some(true),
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
        let checks: [(&str, &str, Option<f64>); 26] = [
            ("--pitch-erb", "pitch_shift_erb", self.pitch_erb),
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
            ("--roughness", "roughness_boost", self.roughness),
            (
                "--sub-clean-cutoff",
                "sub_clean_cutoff_hz",
                self.sub_clean_cutoff,
            ),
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
        if let Some(st) = self.pitch_semitones {
            let (min_st, max_st) = if extreme {
                (-48.0, 48.0)
            } else {
                (-24.0, 24.0)
            };
            if st < min_st || st > max_st {
                let clamped = st.clamp(min_st, max_st);
                let mode_hint = if extreme {
                    "extreme bounds"
                } else {
                    "nominal bounds without --extreme"
                };
                warnings.push(format!(
                    "warning: --pitch-semitones value {st} exceeds {mode_hint} [{min_st} .. {max_st}]; clamping to {clamped}"
                ));
            }
        }
        warnings
    }

    fn clamped_semitones(&self, extreme: bool) -> Option<f64> {
        self.pitch_semitones.map(|st| {
            let (min_st, max_st) = if extreme {
                (-48.0, 48.0)
            } else {
                (-24.0, 24.0)
            };
            st.clamp(min_st, max_st)
        })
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
        if let Some(v) = self.sub_clean_strength {
            params.macros.sub_lock = v;
            params.psycho.sub_clean_strength = v;
        }
        if let Some(v) = self.dissonance_gravity {
            params.psycho.dissonance_gravity = v;
            params.macros.blend_clash = 0.0;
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
        if let Some(v) = self.transient_nl {
            params.nonlinear.transient_nonlinear = v;
        }
        if let Some(v) = self.preserve_transient_crest {
            params.nonlinear.preserve_transient_crest = v;
        }
        if let Some(v) = self.dust_nl {
            params.nonlinear.dust_nonlinear = v;
        }
        if let Some(v) = self.duck_dust {
            params.nonlinear.duck_dust = v;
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
            limited_samples: res.limited_samples,
            over_0dbfs_samples: res.over_0dbfs_samples,
            pre_ceiling_peak_dbfs: amp_to_dbfs(res.pre_ceiling_peak),
        });
    }
    Ok(infos)
}

fn cmd_analyze(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &[
        "-h",
        "--help",
        "--fft-size",
        "--max-seconds",
        "--export-ir",
        "--json",
        "-q",
        "--quiet",
    ];
    let mut input_path: Option<String> = None;
    let mut fft_size: usize = 2048;
    let mut max_seconds: Option<f64> = None;
    let mut export_ir_path: Option<PathBuf> = None;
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
                "--export-ir" => {
                    let raw = next_value(args, &mut i, arg)?;
                    export_ir_path = Some(validate_output_path(&raw, arg)?);
                }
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

    let audio = load_audio_input(&raw_input)?;
    let audio = trim_audio(audio, max_seconds)?;
    let metrics = compute_audio_metrics(&audio);

    let decomposer = DefaultMorphologyDecomposer::with_fft_size(fft_size);
    let anatomy = decomposer.decompose(&audio).map_err(|e| {
        CliError::runtime(
            format!("decomposition failed for '{input_label}': {e}"),
            None,
        )
    })?;

    if let Some(ref ir_path) = export_ir_path {
        save_anatomy_ir(ir_path, &anatomy)?;
    }

    let extractor = DefaultMacroExtractor::new();
    let profile = extractor.extract_summary(&anatomy);

    let synthesizer = PhaseCoherentSynthesizer::new();
    let rebuild: SynthesizeResult = synthesizer
        .synthesize_with_stats(&anatomy, 1.0, 0.0, true, LayerMask::default(), None)
        .ok_or_else(|| CliError::runtime("identity synthesis failed unexpectedly", None))?;
    let identity_null_db = compute_identity_null_db(&audio, &rebuild.audio);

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
        .ok_or_else(|| CliError::runtime("tonal+transient synthesis failed unexpectedly", None))?;
    let tonal_plus_transient_capture_db = compute_identity_null_db(&audio, &capture_res.audio);

    let partial_count = anatomy.tonal.tracks.len();
    let partial_point_count: usize = anatomy.tonal.tracks.iter().map(|t| t.points.len()).sum();
    let transient_count = anatomy.transients.events.len();
    let dust_rms = compute_dust_rms(&anatomy);

    if json_output {
        let ir_json = export_ir_path
            .as_ref()
            .map(|p| json_str(&p.to_string_lossy()))
            .unwrap_or_else(|| "null".to_string());
        out_println!(
            "{{\n  \"schema_version\": 1,\n  \"input_path\": {},\n  \"export_ir\": {},\n  \"sample_rate\": {},\n  \"channels\": {},\n  \"total_samples\": {},\n  \"duration_sec\": {},\n  \"rms\": {},\n  \"peak\": {},\n  \"rms_dbfs\": {},\n  \"peak_dbfs\": {},\n  \"crest_factor_db\": {},\n  \"ceiling_samples\": {},\n  \"identity_null_db\": {},\n  \"tonal_plus_transient_capture_db\": {},\n  \"per_channel\": {},\n  \"anatomy\": {{\n    \"fft_size\": {},\n    \"hop_size\": {},\n    \"partial_count\": {},\n    \"significant_partial_count\": {},\n    \"partial_point_count\": {},\n    \"transient_count\": {},\n    \"dust_rms\": {},\n    \"sub_lr_correlation\": {},\n    \"num_frames\": {},\n    \"num_bands\": {},\n    \"band_center_hz\": [{}],\n    \"band_center_erb\": [{}],\n    \"band_bandwidth_hz\": [{}]\n  }},\n  \"profile\": {{\n    \"tonal_energy_ratio\": {},\n    \"transient_density_hz\": {},\n    \"transient_energy_ratio\": {},\n    \"dust_energy_ratio\": {},\n    \"mean_erb_centroid\": {},\n    \"drift_volatility\": {},\n    \"roughness_index\": {},\n    \"sub_bass_ratio\": {},\n    \"spectral_spread_erb\": {},\n    \"significant_partial_count\": {},\n    \"sub_lr_correlation\": {},\n    \"band_energy_histogram\": [{}],\n    \"band_loudness_histogram\": [{}]\n  }}\n}}",
            json_str(&input_label),
            ir_json,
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
            fmt_json_f64(tonal_plus_transient_capture_db),
            format_per_channel_json(&metrics.per_channel, "  "),
            anatomy.grid.fft_size,
            anatomy.grid.hop_size,
            partial_count,
            profile.significant_partial_count,
            partial_point_count,
            transient_count,
            fmt_json_f64(dust_rms),
            fmt_json_f64(profile.sub_lr_correlation),
            anatomy.dust.num_frames,
            anatomy.grid.num_bands,
            format_json_f64_array(&anatomy.grid.band_center_hz),
            format_json_f64_array(&anatomy.grid.band_center_erb),
            format_json_f64_array(&anatomy.grid.band_bandwidth_hz),
            fmt_json_f64(profile.tonal_energy_ratio),
            fmt_json_f64(profile.transient_density_hz),
            fmt_json_f64(profile.transient_energy_ratio),
            fmt_json_f64(profile.dust_energy_ratio),
            fmt_json_f64(profile.mean_erb_centroid),
            fmt_json_f64(profile.drift_volatility),
            fmt_json_f64(profile.roughness_index),
            fmt_json_f64(profile.sub_bass_ratio),
            fmt_json_f64(profile.spectral_spread_erb),
            profile.significant_partial_count,
            fmt_json_f64(profile.sub_lr_correlation),
            format_json_f64_array(&profile.band_energy_histogram),
            format_json_f64_array(&profile.band_loudness_histogram),
        );
    } else if !quiet {
        out_println!("Input:                {input_label}");
        out_println!(
            "Audio:                {} Hz, {} ch, {} samples ({:.3} s) [FFT {}, hop {}]",
            anatomy.sample_rate,
            anatomy.num_channels,
            anatomy.total_samples,
            metrics.duration_sec,
            anatomy.grid.fft_size,
            anatomy.grid.hop_size
        );
        out_println!(
            "Levels:               RMS {:.5} ({:.2} dBFS), Peak {:.5} ({:.2} dBFS), Crest {:.2} dB",
            metrics.rms,
            metrics.rms_dbfs,
            metrics.peak,
            metrics.peak_dbfs,
            metrics.crest_factor_db
        );
        out_println!(
            "Identity Null:        {:.2} dB (tonal+transient capture: {:.2} dB)",
            identity_null_db,
            tonal_plus_transient_capture_db
        );
        out_println!(
            "3-Morphology IR:      {} partials ({} significant, {} pts), {} transients, Dust RMS {:.5}, Sub L/R corr {:.3}",
            partial_count,
            profile.significant_partial_count,
            partial_point_count,
            transient_count,
            dust_rms,
            profile.sub_lr_correlation
        );
        out_println!("Macro Profile:");
        out_println!(
            "  tonal_energy_ratio:     {:.4}",
            profile.tonal_energy_ratio
        );
        out_println!(
            "  transient_energy_ratio: {:.4}",
            profile.transient_energy_ratio
        );
        out_println!("  dust_energy_ratio:      {:.4}", profile.dust_energy_ratio);
        out_println!(
            "  transient_density:      {:.4} Hz",
            profile.transient_density_hz
        );
        out_println!(
            "  mean_erb_centroid:      {:.4} ERB",
            profile.mean_erb_centroid
        );
        out_println!(
            "  spectral_spread_erb:    {:.4} ERB",
            profile.spectral_spread_erb
        );
        out_println!("  drift_volatility:       {:.4}", profile.drift_volatility);
        out_println!("  roughness_index:        {:.4}", profile.roughness_index);
        out_println!("  sub_bass_ratio:         {:.4}", profile.sub_bass_ratio);
        if let Some(ref ir_path) = export_ir_path {
            out_println!("Saved IR cache:       {}", ir_path.display());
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
            "    {{\n      \"layer\": {},\n      \"output_path\": {},\n      \"duration_sec\": {},\n      \"rms\": {},\n      \"peak\": {},\n      \"rms_dbfs\": {},\n      \"peak_dbfs\": {},\n      \"pre_ceiling_peak_dbfs\": {},\n      \"crest_factor_db\": {},\n      \"ceiling_samples\": {},\n      \"limited_samples\": {},\n      \"over_0dbfs_samples\": {}\n    }}{}\n",
            json_str(st.layer),
            json_str(&st.output_path),
            fmt_json_f64(st.metrics.duration_sec),
            fmt_json_f64(st.metrics.rms),
            fmt_json_f64(st.metrics.peak),
            fmt_json_f64(st.metrics.rms_dbfs),
            fmt_json_f64(st.metrics.peak_dbfs),
            fmt_json_f64(st.pre_ceiling_peak_dbfs),
            fmt_json_f64(st.metrics.crest_factor_db),
            st.ceiling_samples,
            st.limited_samples,
            st.over_0dbfs_samples,
            comma
        ));
    }
    s.push_str("  ]");
    s
}

fn cmd_sculpt(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &[
        "-h",
        "--help",
        "-o",
        "--output",
        "--out-dir",
        "--preset",
        "--params-json",
        "--write-patch",
        "--export-stems",
        "--stem-prefix",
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
        "--fracture",
        "--duck",
        "--duck-release-ms",
        "--shimmer",
        "--tonal-nl",
        "--transient-nl",
        "--preserve-transients",
        "--preserve-transient-crest",
        "--dust-nl",
        "--duck-dust",
        "--dissonance",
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
    let mut max_seconds: Option<f64> = None;
    let mut mutate_amount: Option<f64> = None;
    let mut mutate_all = false;
    let mut mutate_seed: u64 = 0x5AC2_ED01;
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
                }
                "--max-seconds" => {
                    max_seconds = Some(parse_nonnegative_f64_arg(args, &mut i, arg)?);
                }
                "--mutate" => mutate_amount = Some(parse_unit_f64_arg(args, &mut i, arg)?),
                "--mutate-all" => mutate_all = true,
                "--seed" => mutate_seed = parse_u64_arg(args, &mut i, arg)?,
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
    if let Some(ref ir) = load_ir_path {
        if !inputs.is_empty() {
            return Err(CliError::usage(
                format!(
                    "cannot pass positional input(s) together with --load-ir '{}'",
                    ir.display()
                ),
                Some("omit <input_path> when reusing a cached IR via --load-ir".to_string()),
            ));
        }
    } else if inputs.is_empty() {
        return Err(CliError::usage(
            "sculpt requires <input_path> (or --load-ir <file>)",
            Some("run 'sacredwaves sculpt --help' for usage".to_string()),
        ));
    }
    if inputs.len() > 1 && output_target.is_some() {
        return Err(CliError::usage(
            "multiple positional inputs require --out-dir <dir> instead of -o",
            Some("example: sacredwaves sculpt a.wav b.wav --out-dir out_dir/".to_string()),
        ));
    }
    if inputs.len() > 1 && save_ir_path.is_some() {
        return Err(CliError::usage(
            "--save-ir is only supported for a single input",
            None,
        ));
    }
    let stdin_audio_count = inputs.iter().filter(|s| s.trim() == "-").count();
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
        let spec = resolve_cli_preset(name).ok_or_else(|| unknown_preset_error(name))?;
        resolved_preset_slug = Some(spec.slug.to_string());
        params = spec.params;
    }
    let mut json_mask: Option<LayerMask> = None;
    if let Some(ref json_spec) = params_json_spec {
        let raw = read_patch_json_raw(json_spec)?;
        let (merged_params, _, parsed_mask) = merge_patch_json_str(&params, None, &raw, json_spec)?;
        params = merged_params;
        json_mask = parsed_mask;
    }
    overrides.apply_to(&mut params);
    let mask = solo_mute.resolve(json_mask);

    let warnings = overrides.collect_range_warnings(params.extreme_physics);
    if !quiet {
        for w in warnings {
            eprintln!("{w}");
        }
    }

    presets::clamp_sculpt_params(&mut params);
    let semitones = overrides.clamped_semitones(params.extreme_physics);
    if let Some(amt) = mutate_amount {
        apply_mutation(&mut params, None, amt, mutate_seed, mutate_all);
        presets::clamp_sculpt_params(&mut params);
    }

    if let Some(ref patch_target) = write_patch_target_opt {
        write_patch_target(patch_target, &params, None, mask)?;
    }

    if let Some(ref dir) = out_dir {
        fs::create_dir_all(dir).map_err(|e| {
            CliError::runtime(
                format!("failed to create output directory '{}': {e}", dir.display()),
                None,
            )
        })?;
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

    let job_sources: Vec<(String, Option<PathBuf>, String)> =
        if let Some(ref ir_path) = load_ir_path {
            let stem = sanitize_filename_stem(&ir_path.to_string_lossy());
            vec![(
                ir_path.to_string_lossy().to_string(),
                Some(ir_path.clone()),
                stem,
            )]
        } else {
            let mut seen_stems: std::collections::HashMap<String, usize> =
                std::collections::HashMap::new();
            inputs
                .iter()
                .map(|raw| {
                    let base = sanitize_filename_stem(raw);
                    let count = seen_stems.entry(base.clone()).or_insert(0);
                    *count += 1;
                    let unique_stem = if *count == 1 {
                        base
                    } else {
                        format!("{base}_{}", *count)
                    };
                    (raw.clone(), None, unique_stem)
                })
                .collect()
        };

    let mut results = Vec::with_capacity(job_sources.len());
    for (raw_in, ir_opt, unique_stem) in &job_sources {
        let t0 = Instant::now();
        let (in_label, mut anatomy) = if let Some(ir_path) = ir_opt {
            (
                ir_path.to_string_lossy().to_string(),
                load_anatomy_ir(ir_path)?,
            )
        } else {
            let label = display_input_label(raw_in);
            let audio = load_audio_input(raw_in)?;
            let audio = trim_audio(audio, max_seconds)?;
            let anat = decomposer
                .decompose(&audio)
                .map_err(|e| CliError::runtime(format!("decomposition failed: {e}"), None))?;
            if let Some(ref save_ir) = save_ir_path {
                save_anatomy_ir(save_ir, &anat)?;
            }
            (label, anat)
        };

        if let Some(st) = semitones {
            apply_semitone_pitch_shift(&mut anatomy, &params, st);
        }

        let sculpted = operator.apply(&anatomy, &params);
        let res = synthesizer
            .synthesize_with_stats(
                &sculpted,
                params.macros.time_stretch,
                params.output_gain_db,
                params.bypass_ceiling,
                mask,
                None,
            )
            .ok_or_else(|| CliError::runtime("synthesis cancelled unexpectedly", None))?;
        let elapsed_ms = t0.elapsed().as_millis();

        let target = if let Some(ref ot) = output_target {
            ot.clone()
        } else {
            let dir = out_dir.as_ref().expect("validated out_dir");
            OutputTarget::File(dir.join(format!("{unique_stem}.wav")))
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
            let prefix = stem_prefix_from_output(
                if job_sources.len() == 1 {
                    stem_prefix.as_deref()
                } else {
                    None
                },
                output_target.as_ref(),
                unique_stem,
            );
            Some(export_selected_stems(
                &synthesizer,
                &sculpted,
                &params,
                stems_dir,
                &prefix,
                bit_depth,
                mask,
            )?)
        } else {
            None
        };

        let metrics = compute_audio_metrics(&res.audio);
        let layer_percentages = compute_layer_percentages(res.layer_energies);
        results.push(SculptJobResult {
            input_label: in_label,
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
        });
    }

    let wrote_stdout_wav = matches!(output_target, Some(OutputTarget::Stdout));
    if wrote_stdout_wav {
        return Ok(());
    }

    let preset_json = resolved_preset_slug
        .as_deref()
        .map(json_str)
        .unwrap_or_else(|| "null".to_string());

    if json_output {
        if results.len() == 1 {
            let r = &results[0];
            let stems_json = r
                .stems_info
                .as_deref()
                .map(format_stems_json_field)
                .unwrap_or_default();
            let semitones_json = semitones
                .map(|st| format!(",\n  \"pitch_semitones\": {}", fmt_json_f64(st)))
                .unwrap_or_default();
            out_println!(
                "{{\n  \"schema_version\": 1,\n  \"input_path\": {},\n  \"output_path\": {},\n  \"bit_depth\": {},\n  \"preset\": {}{},\n  \"render_ms\": {},\n  \"sample_rate\": {},\n  \"channels\": {},\n  \"total_samples\": {},\n  \"duration_sec\": {},\n  \"rms\": {},\n  \"peak\": {},\n  \"rms_dbfs\": {},\n  \"peak_dbfs\": {},\n  \"pre_ceiling_peak_dbfs\": {},\n  \"crest_factor_db\": {},\n  \"ceiling_samples\": {},\n  \"limited_samples\": {},\n  \"over_0dbfs_samples\": {},\n  \"layer_energies\": [{}],\n  \"layer_percentages\": [{}],\n  \"layer_mask\": {},\n  \"params\": {},\n  \"per_channel\": {}{}\n}}",
                json_str(&r.input_label),
                json_str(&r.output_label),
                json_str(bit_depth_label(bit_depth)),
                preset_json,
                semitones_json,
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
                r.ceiling_samples,
                r.limited_samples,
                r.over_0dbfs_samples,
                format_json_f64_array(&r.layer_energies),
                format_json_f64_array(&r.layer_percentages),
                format_layer_mask_json(mask),
                format_sculpt_params_json(&params, "  "),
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
                    "    {{\n      \"input_path\": {},\n      \"output_path\": {},\n      \"render_ms\": {},\n      \"duration_sec\": {},\n      \"rms_dbfs\": {},\n      \"peak_dbfs\": {},\n      \"pre_ceiling_peak_dbfs\": {},\n      \"crest_factor_db\": {},\n      \"ceiling_samples\": {},\n      \"limited_samples\": {},\n      \"over_0dbfs_samples\": {},\n      \"layer_percentages\": [{}]\n    }}{}\n",
                    json_str(&r.input_label),
                    json_str(&r.output_label),
                    r.elapsed_ms,
                    fmt_json_f64(r.metrics.duration_sec),
                    fmt_json_f64(r.metrics.rms_dbfs),
                    fmt_json_f64(r.metrics.peak_dbfs),
                    fmt_json_f64(r.pre_ceiling_peak_dbfs),
                    fmt_json_f64(r.metrics.crest_factor_db),
                    r.ceiling_samples,
                    r.limited_samples,
                    r.over_0dbfs_samples,
                    format_json_f64_array(&r.layer_percentages),
                    comma
                ));
            }
            arr.push_str("  ]");
            out_println!(
                "{{\n  \"schema_version\": 1,\n  \"out_dir\": {},\n  \"bit_depth\": {},\n  \"preset\": {},\n  \"count\": {},\n  \"layer_mask\": {},\n  \"params\": {},\n  \"renders\": {}\n}}",
                json_str(&dir_str),
                json_str(bit_depth_label(bit_depth)),
                preset_json,
                results.len(),
                format_layer_mask_json(mask),
                format_sculpt_params_json(&params, "  "),
                arr
            );
        }
    } else if !quiet {
        for r in &results {
            out_println!(
                "Sculpted '{}' -> '{}' ({}, {:.3} s, RMS {:.2} dBFS, Peak {:.2} dBFS [pre-ceil {:.2} dBFS], Crest {:.2} dB, over0={}, limited={}, layers Body {:.1}%/Hits {:.1}%/Dust {:.1}%, {} ms)",
                r.input_label,
                r.output_label,
                bit_depth_label(bit_depth),
                r.metrics.duration_sec,
                r.metrics.rms_dbfs,
                r.metrics.peak_dbfs,
                r.pre_ceiling_peak_dbfs,
                r.metrics.crest_factor_db,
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
        "--export-stems",
        "--stem-prefix",
        "--solo",
        "--mute",
        "--fft-size",
        "--align",
        "--body",
        "--drift",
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
        "--fracture",
        "--duck",
        "--duck-release-ms",
        "--shimmer",
        "--tonal-nl",
        "--transient-nl",
        "--preserve-transients",
        "--preserve-transient-crest",
        "--dust-nl",
        "--duck-dust",
        "--dissonance",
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

    let mut host_path: Option<String> = None;
    let mut donor_path: Option<String> = None;
    let mut output_target: Option<OutputTarget> = None;
    let mut recipe_name: Option<String> = None;
    let mut preset_name: Option<String> = None;
    let mut params_json_spec: Option<String> = None;
    let mut write_patch_target_opt: Option<OutputTarget> = None;
    let mut export_stems_dir: Option<PathBuf> = None;
    let mut stem_prefix: Option<String> = None;
    let mut solo_mute = SoloMuteSelection::default();
    let mut fft_size: usize = 2048;
    let mut bit_depth = ExportBitDepth::Pcm24;
    let mut max_seconds: Option<f64> = None;
    let mut mutate_amount: Option<f64> = None;
    let mut mutate_all = false;
    let mut mutate_seed: u64 = 0x5AC2_ED01;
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
        // On chimera, --drift is donor drift_from_donor and --micro-drift is micro_drift_scale.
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
                "--solo" => {
                    let val = next_value(args, &mut i, arg)?;
                    solo_mute.parse_solo(&val)?;
                }
                "--mute" => {
                    let val = next_value(args, &mut i, arg)?;
                    solo_mute.parse_mute(&val)?;
                }
                "--fft-size" => fft_size = parse_fft_size_arg(args, &mut i, arg)?,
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
                "--mutate-all" => mutate_all = true,
                "--seed" => mutate_seed = parse_u64_arg(args, &mut i, arg)?,
                "-q" | "--quiet" => quiet = true,
                "--json" => json_output = true,
                flag => {
                    return Err(unknown_flag_error(flag, "chimera", VALID_FLAGS));
                }
            }
        } else if host_path.is_none() {
            host_path = Some(arg.to_string());
        } else if donor_path.is_none() {
            donor_path = Some(arg.to_string());
        } else {
            return Err(CliError::usage(
                format!("unexpected extra positional argument '{arg}'"),
                Some("usage: sacredwaves chimera <host_path|demo:corner*|-> <donor_path|demo:corner*|-> -o <output.wav|-> [OPTIONS]".to_string()),
            ));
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
    let out_target = output_target.ok_or_else(|| {
        CliError::usage(
            "chimera requires -o <output.wav|->",
            Some("example: sacredwaves chimera demo:corner2 demo:corner1 -o out.wav".to_string()),
        )
    })?;

    if raw_host.trim() == "-" && raw_donor.trim() == "-" {
        return Err(CliError::usage(
            "host and donor cannot both read from stdin ('-')",
            None,
        ));
    }
    if (raw_host.trim() == "-" || raw_donor.trim() == "-")
        && params_json_spec.as_deref() == Some("-")
    {
        return Err(CliError::usage(
            "cannot read both audio input and --params-json from stdin ('-')",
            None,
        ));
    }
    if out_target == OutputTarget::Stdout && json_output {
        return Err(CliError::usage(
            "cannot combine stdout WAV output (-o -) with --json",
            None,
        ));
    }
    if out_target == OutputTarget::Stdout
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
        let spec = resolve_cli_preset(p_name).ok_or_else(|| unknown_preset_error(p_name))?;
        resolved_preset_slug = Some(spec.slug.to_string());
        params = spec.params;
    }
    let mut json_mask: Option<LayerMask> = None;
    if let Some(ref json_spec) = params_json_spec {
        let raw = read_patch_json_raw(json_spec)?;
        let (merged_params, merged_chimera, parsed_mask) =
            merge_patch_json_str(&params, Some(&graft), &raw, json_spec)?;
        params = merged_params;
        if let Some(ch) = merged_chimera {
            graft = ch;
        }
        json_mask = parsed_mask;
    }

    chimera_ov.apply_to(&mut graft);
    sculpt_ov.apply_to(&mut params);
    let mask = solo_mute.resolve(json_mask);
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
    let semitones = sculpt_ov.clamped_semitones(params.extreme_physics);

    if let Some(amt) = mutate_amount {
        apply_mutation(&mut params, Some(&mut graft), amt, mutate_seed, mutate_all);
        presets::clamp_sculpt_params(&mut params);
        clamp_chimera_params(&mut graft);
    }

    if let Some(ref patch_target) = write_patch_target_opt {
        write_patch_target(patch_target, &params, Some(&graft), mask)?;
    }

    let host_label = display_input_label(&raw_host);
    let donor_label = display_input_label(&raw_donor);

    let host_audio = load_audio_input(&raw_host)?;
    let host_audio = trim_audio(host_audio, max_seconds)?;

    let donor_audio = load_audio_input(&raw_donor)?;
    let donor_audio = trim_audio(donor_audio, max_seconds)?;

    let t0 = Instant::now();
    let decomposer = DefaultMorphologyDecomposer::with_fft_size(fft_size);
    let host_anatomy = decomposer
        .decompose(&host_audio)
        .map_err(|e| CliError::runtime(format!("host decomposition failed: {e}"), None))?;
    let donor_anatomy = decomposer
        .decompose(&donor_audio)
        .map_err(|e| CliError::runtime(format!("donor decomposition failed: {e}"), None))?;

    let composer = DefaultChimeraComposer::new();
    let mut composed = composer
        .compose(&host_anatomy, &donor_anatomy, &graft)
        .map_err(|e| CliError::runtime(format!("chimera compose failed: {e}"), None))?;

    if let Some(st) = semitones {
        apply_semitone_pitch_shift(&mut composed, &params, st);
    }

    let operator = UnifiedAnatomyOperator::new();
    let sculpted = operator.apply(&composed, &params);

    let synthesizer = PhaseCoherentSynthesizer::new();
    let res = synthesizer
        .synthesize_with_stats(
            &sculpted,
            params.macros.time_stretch,
            params.output_gain_db,
            params.bypass_ceiling,
            mask,
            None,
        )
        .ok_or_else(|| CliError::runtime("synthesis cancelled unexpectedly", None))?;
    let elapsed_ms = t0.elapsed().as_millis();

    let output_label = match &out_target {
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
        let fallback = format!(
            "{}_x_{}",
            sanitize_filename_stem(&raw_host),
            sanitize_filename_stem(&raw_donor)
        );
        let prefix = stem_prefix_from_output(stem_prefix.as_deref(), Some(&out_target), &fallback);
        Some(export_selected_stems(
            &synthesizer,
            &sculpted,
            &params,
            stems_dir,
            &prefix,
            bit_depth,
            mask,
        )?)
    } else {
        None
    };

    if out_target == OutputTarget::Stdout {
        return Ok(());
    }

    let metrics = compute_audio_metrics(&res.audio);
    let pre_ceiling_peak_dbfs = amp_to_dbfs(res.pre_ceiling_peak);
    let layer_percentages = compute_layer_percentages(res.layer_energies);

    if json_output {
        let recipe_json = resolved_recipe_slug
            .as_deref()
            .map(json_str)
            .unwrap_or_else(|| "null".to_string());
        let preset_json = resolved_preset_slug
            .as_deref()
            .map(json_str)
            .unwrap_or_else(|| "null".to_string());
        let stems_json = stems_info
            .as_deref()
            .map(format_stems_json_field)
            .unwrap_or_default();
        let semitones_json = semitones
            .map(|st| format!(",\n  \"pitch_semitones\": {}", fmt_json_f64(st)))
            .unwrap_or_default();
        out_println!(
            "{{\n  \"schema_version\": 1,\n  \"host_path\": {},\n  \"donor_path\": {},\n  \"output_path\": {},\n  \"bit_depth\": {},\n  \"recipe\": {},\n  \"preset\": {}{},\n  \"render_ms\": {},\n  \"sample_rate\": {},\n  \"channels\": {},\n  \"total_samples\": {},\n  \"duration_sec\": {},\n  \"rms\": {},\n  \"peak\": {},\n  \"rms_dbfs\": {},\n  \"peak_dbfs\": {},\n  \"pre_ceiling_peak_dbfs\": {},\n  \"crest_factor_db\": {},\n  \"ceiling_samples\": {},\n  \"limited_samples\": {},\n  \"over_0dbfs_samples\": {},\n  \"layer_energies\": [{}],\n  \"layer_percentages\": [{}],\n  \"layer_mask\": {},\n  \"chimera\": {},\n  \"params\": {},\n  \"per_channel\": {}{}\n}}",
            json_str(&host_label),
            json_str(&donor_label),
            json_str(&output_label),
            json_str(bit_depth_label(bit_depth)),
            recipe_json,
            preset_json,
            semitones_json,
            elapsed_ms,
            res.audio.sample_rate,
            res.audio.channels.len(),
            metrics.total_samples,
            fmt_json_f64(metrics.duration_sec),
            fmt_json_f64(metrics.rms),
            fmt_json_f64(metrics.peak),
            fmt_json_f64(metrics.rms_dbfs),
            fmt_json_f64(metrics.peak_dbfs),
            fmt_json_f64(pre_ceiling_peak_dbfs),
            fmt_json_f64(metrics.crest_factor_db),
            res.ceiling_samples,
            res.limited_samples,
            res.over_0dbfs_samples,
            format_json_f64_array(&res.layer_energies),
            format_json_f64_array(&layer_percentages),
            format_layer_mask_json(mask),
            format_chimera_params_json(&graft, "  "),
            format_sculpt_params_json(&params, "  "),
            format_per_channel_json(&metrics.per_channel, "  "),
            stems_json
        );
    } else if !quiet {
        out_println!(
            "Chimera '{}' x '{}' -> '{}' ({}, {:.3} s, RMS {:.2} dBFS, Peak {:.2} dBFS [pre-ceil {:.2} dBFS], Crest {:.2} dB, over0={}, limited={}, layers Body {:.1}%/Hits {:.1}%/Dust {:.1}%, {} ms)",
            host_label,
            donor_label,
            output_label,
            bit_depth_label(bit_depth),
            metrics.duration_sec,
            metrics.rms_dbfs,
            metrics.peak_dbfs,
            pre_ceiling_peak_dbfs,
            metrics.crest_factor_db,
            res.over_0dbfs_samples,
            res.limited_samples,
            layer_percentages[0],
            layer_percentages[1],
            layer_percentages[2],
            elapsed_ms
        );
        if let Some(list) = stems_info {
            for st in list {
                out_println!("  stem [{}] -> {}", st.layer, st.output_path);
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
        let aliases = aliases_for_slug(p.slug);
        out.push_str(&format!(
            "    {{\n      \"slug\": {},\n      \"name\": {},\n      \"aliases\": [{}],\n      \"description\": {},\n      \"extreme_physics\": {},\n      \"params\": {}\n    }}{}\n",
            json_str(p.slug),
            json_str(p.name),
            format_json_str_array(&aliases),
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
            "    {{\n      \"slug\": {},\n      \"name\": {},\n      \"description\": {},\n      \"recommended_host_demo\": {},\n      \"recommended_donor_demo\": {},\n      \"chimera\": {},\n      \"params\": {}\n    }}{}\n",
            json_str(r.slug),
            json_str(r.name),
            json_str(r.description),
            json_str(r.recommended_host_demo),
            json_str(r.recommended_donor_demo),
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
        "--asymmetry",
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
        "--tonal-nl",
        n.tonal_nonlinear,
        dn.tonal_nonlinear,
    );
    push_f64(
        &mut entries,
        "nonlinear.transient_nonlinear",
        "--transient-nl",
        n.transient_nonlinear,
        dn.transient_nonlinear,
    );
    if n.preserve_transient_crest {
        entries.push(NonDefaultEntry {
            field: "nonlinear.preserve_transient_crest",
            value: "true".to_string(),
            cli_flag: "--preserve-transient-crest".to_string(),
        });
    }
    push_f64(
        &mut entries,
        "nonlinear.dust_nonlinear",
        "--dust-nl",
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

    let y = &params.psycho;
    let dy = &dp.psycho;
    push_f64(
        &mut entries,
        "psycho.dissonance_gravity",
        "--dissonance",
        y.dissonance_gravity,
        dy.dissonance_gravity,
    );
    push_f64(
        &mut entries,
        "psycho.roughness_boost",
        "--roughness",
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
        "--sub-clean",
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

fn cmd_presets(args: &[String]) -> Result<(), CliError> {
    const VALID_FLAGS: &[&str] = &["-h", "--help", "--json", "-q", "--quiet"];
    let mut target_name: Option<String> = None;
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
                if target_name.is_some() {
                    return Err(CliError::usage(
                        format!("unexpected extra positional argument '{pos}' for 'presets'"),
                        Some("usage: sacredwaves presets [<slug_or_name>] [--json]".to_string()),
                    ));
                }
                target_name = Some(pos.to_string());
            }
        }
    }

    if let Some(ref query) = target_name {
        if let Some(spec) = resolve_cli_preset(query) {
            let aliases = aliases_for_slug(spec.slug);
            let entries = collect_non_default_entries(&spec.params, None);
            let flags: Vec<&str> = entries.iter().map(|e| e.cli_flag.as_str()).collect();
            let equiv_cmd = if flags.is_empty() {
                "sacredwaves sculpt <input.wav> -o <out.wav>".to_string()
            } else {
                format!(
                    "sacredwaves sculpt <input.wav> -o <out.wav> {}",
                    flags.join(" ")
                )
            };
            if json_output {
                let mut nd_pairs = String::from("{");
                for (idx, e) in entries.iter().enumerate() {
                    if idx > 0 {
                        nd_pairs.push_str(", ");
                    }
                    let val_json = if e.value == "true"
                        || e.value == "false"
                        || e.value.parse::<f64>().is_ok()
                    {
                        e.value.clone()
                    } else {
                        json_str(&e.value)
                    };
                    nd_pairs.push_str(&format!("{}: {}", json_str(e.field), val_json));
                }
                nd_pairs.push('}');
                out_println!(
                    "{{\n  \"schema_version\": 1,\n  \"kind\": \"preset\",\n  \"slug\": {},\n  \"name\": {},\n  \"aliases\": [{}],\n  \"description\": {},\n  \"non_default_params\": {},\n  \"cli_flags\": [{}],\n  \"equivalent_command\": {},\n  \"params\": {}\n}}",
                    json_str(spec.slug),
                    json_str(spec.name),
                    format_json_str_array(&aliases),
                    json_str(spec.description),
                    nd_pairs,
                    format_json_str_array(&flags),
                    json_str(&equiv_cmd),
                    format_sculpt_params_json(&spec.params, "  ")
                );
            } else if !quiet {
                out_println!("Preset:      {} ({})", spec.name, spec.slug);
                if !aliases.is_empty() {
                    out_println!("Aliases:     {}", aliases.join(", "));
                }
                out_println!("Description: {}", spec.description);
                out_println!("Non-default parameters:");
                if entries.is_empty() {
                    out_println!("  (none — exact unity identity rebuild)");
                } else {
                    for e in &entries {
                        out_println!("  {:<34} = {:<10} ({})", e.field, e.value, e.cli_flag);
                    }
                }
                out_println!("CLI flags:   {equiv_cmd}");
            }
            return Ok(());
        } else if let Some(recipe) = presets::find_chimera_recipe(query) {
            let entries = collect_non_default_entries(&recipe.params, Some(&recipe.chimera));
            let flags: Vec<&str> = entries.iter().map(|e| e.cli_flag.as_str()).collect();
            let equiv_cmd = if flags.is_empty() {
                format!(
                    "sacredwaves chimera {} {} -o <out.wav>",
                    recipe.recommended_host_demo, recipe.recommended_donor_demo
                )
            } else {
                format!(
                    "sacredwaves chimera {} {} -o <out.wav> {}",
                    recipe.recommended_host_demo,
                    recipe.recommended_donor_demo,
                    flags.join(" ")
                )
            };
            if json_output {
                let mut nd_pairs = String::from("{");
                for (idx, e) in entries.iter().enumerate() {
                    if idx > 0 {
                        nd_pairs.push_str(", ");
                    }
                    let val_json = if e.value == "true"
                        || e.value == "false"
                        || e.value.parse::<f64>().is_ok()
                    {
                        e.value.clone()
                    } else {
                        json_str(&e.value)
                    };
                    nd_pairs.push_str(&format!("{}: {}", json_str(e.field), val_json));
                }
                nd_pairs.push('}');
                out_println!(
                    "{{\n  \"schema_version\": 1,\n  \"kind\": \"chimera_recipe\",\n  \"slug\": {},\n  \"name\": {},\n  \"description\": {},\n  \"recommended_host_demo\": {},\n  \"recommended_donor_demo\": {},\n  \"non_default_params\": {},\n  \"cli_flags\": [{}],\n  \"equivalent_command\": {},\n  \"chimera\": {},\n  \"params\": {}\n}}",
                    json_str(recipe.slug),
                    json_str(recipe.name),
                    json_str(recipe.description),
                    json_str(recipe.recommended_host_demo),
                    json_str(recipe.recommended_donor_demo),
                    nd_pairs,
                    format_json_str_array(&flags),
                    json_str(&equiv_cmd),
                    format_chimera_params_json(&recipe.chimera, "  "),
                    format_sculpt_params_json(&recipe.params, "  ")
                );
            } else if !quiet {
                out_println!("Chimera Recipe: {} ({})", recipe.name, recipe.slug);
                out_println!(
                    "Demo pair:      {} x {}",
                    recipe.recommended_host_demo,
                    recipe.recommended_donor_demo
                );
                out_println!("Description:    {}", recipe.description);
                out_println!("Non-default parameters:");
                for e in &entries {
                    out_println!("  {:<34} = {:<10} ({})", e.field, e.value, e.cli_flag);
                }
                out_println!("CLI flags:      {equiv_cmd}");
            }
            return Ok(());
        } else {
            return Err(unknown_preset_error(query));
        }
    }

    if json_output {
        out_println!("{}", build_presets_json());
    } else if !quiet {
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
        "--stem-prefix",
        "--preset",
        "--params-json",
        "--write-patch",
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
        "--fracture",
        "--duck",
        "--duck-release-ms",
        "--shimmer",
        "--tonal-nl",
        "--transient-nl",
        "--preserve-transients",
        "--preserve-transient-crest",
        "--dust-nl",
        "--duck-dust",
        "--dissonance",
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
    let mut stem_prefix: Option<String> = None;
    let mut preset_name: Option<String> = None;
    let mut params_json_spec: Option<String> = None;
    let mut write_patch_target_opt: Option<OutputTarget> = None;
    let mut solo_mute = SoloMuteSelection::default();
    let mut fft_size: usize = 2048;
    let mut save_ir_path: Option<PathBuf> = None;
    let mut load_ir_path: Option<PathBuf> = None;
    let mut bit_depth = ExportBitDepth::Pcm24;
    let mut max_seconds: Option<f64> = None;
    let mut mutate_amount: Option<f64> = None;
    let mut mutate_all = false;
    let mut mutate_seed: u64 = 0x5AC2_ED01;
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
                "--stem-prefix" => stem_prefix = Some(next_value(args, &mut i, arg)?),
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
                }
                "--max-seconds" => {
                    max_seconds = Some(parse_nonnegative_f64_arg(args, &mut i, arg)?);
                }
                "--mutate" => mutate_amount = Some(parse_unit_f64_arg(args, &mut i, arg)?),
                "--mutate-all" => mutate_all = true,
                "--seed" => mutate_seed = parse_u64_arg(args, &mut i, arg)?,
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
    if let Some(ref ir) = load_ir_path {
        if !inputs.is_empty() {
            return Err(CliError::usage(
                format!(
                    "cannot pass positional input(s) together with --load-ir '{}'",
                    ir.display()
                ),
                None,
            ));
        }
    } else if inputs.is_empty() {
        return Err(CliError::usage(
            "stems requires <input_path> (or --load-ir <file>)",
            Some("run 'sacredwaves stems --help' for usage".to_string()),
        ));
    }
    if inputs.len() > 1 && save_ir_path.is_some() {
        return Err(CliError::usage(
            "--save-ir is only supported for a single input",
            None,
        ));
    }
    if inputs.len() > 1 && stem_prefix.is_some() {
        return Err(CliError::usage(
            "--stem-prefix is only supported for a single input",
            None,
        ));
    }
    let stdin_audio_count = inputs.iter().filter(|s| s.trim() == "-").count();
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
        let spec = resolve_cli_preset(name).ok_or_else(|| unknown_preset_error(name))?;
        resolved_preset_slug = Some(spec.slug.to_string());
        params = spec.params;
    }
    let mut json_mask: Option<LayerMask> = None;
    if let Some(ref json_spec) = params_json_spec {
        let raw = read_patch_json_raw(json_spec)?;
        let (merged_params, _, parsed_mask) = merge_patch_json_str(&params, None, &raw, json_spec)?;
        params = merged_params;
        json_mask = parsed_mask;
    }
    overrides.apply_to(&mut params);
    let selection = solo_mute.resolve(json_mask);

    let warnings = overrides.collect_range_warnings(params.extreme_physics);
    if !quiet {
        for w in warnings {
            eprintln!("{w}");
        }
    }

    presets::clamp_sculpt_params(&mut params);
    let semitones = overrides.clamped_semitones(params.extreme_physics);
    if let Some(amt) = mutate_amount {
        apply_mutation(&mut params, None, amt, mutate_seed, mutate_all);
        presets::clamp_sculpt_params(&mut params);
    }

    if let Some(ref patch_target) = write_patch_target_opt {
        write_patch_target(patch_target, &params, None, selection)?;
    }

    let decomposer = DefaultMorphologyDecomposer::with_fft_size(fft_size);
    let operator = UnifiedAnatomyOperator::new();
    let synthesizer = PhaseCoherentSynthesizer::new();

    let job_sources: Vec<(String, Option<PathBuf>, String)> =
        if let Some(ref ir_path) = load_ir_path {
            let stem = sanitize_filename_stem(&ir_path.to_string_lossy());
            vec![(
                ir_path.to_string_lossy().to_string(),
                Some(ir_path.clone()),
                stem,
            )]
        } else {
            let mut seen_stems: std::collections::HashMap<String, usize> =
                std::collections::HashMap::new();
            inputs
                .iter()
                .map(|raw| {
                    let base = sanitize_filename_stem(raw);
                    let count = seen_stems.entry(base.clone()).or_insert(0);
                    *count += 1;
                    let unique_stem = if *count == 1 {
                        base
                    } else {
                        format!("{base}_{}", *count)
                    };
                    (raw.clone(), None, unique_stem)
                })
                .collect()
        };

    struct StemsJobResult {
        input_label: String,
        elapsed_ms: u128,
        stems: Vec<StemRenderInfo>,
    }

    let mut all_jobs = Vec::with_capacity(job_sources.len());
    for (raw_in, ir_opt, unique_stem) in &job_sources {
        let t0 = Instant::now();
        let (in_label, mut anatomy) = if let Some(ir_path) = ir_opt {
            (
                ir_path.to_string_lossy().to_string(),
                load_anatomy_ir(ir_path)?,
            )
        } else {
            let label = display_input_label(raw_in);
            let audio = load_audio_input(raw_in)?;
            let audio = trim_audio(audio, max_seconds)?;
            let anat = decomposer
                .decompose(&audio)
                .map_err(|e| CliError::runtime(format!("decomposition failed: {e}"), None))?;
            if let Some(ref save_ir) = save_ir_path {
                save_anatomy_ir(save_ir, &anat)?;
            }
            (label, anat)
        };

        if let Some(st) = semitones {
            apply_semitone_pitch_shift(&mut anatomy, &params, st);
        }
        let sculpted = operator.apply(&anatomy, &params);
        let stem_base = if job_sources.len() == 1 {
            stem_prefix
                .as_deref()
                .map(sanitize_filename_stem)
                .unwrap_or_else(|| unique_stem.clone())
        } else {
            unique_stem.clone()
        };
        let stems = export_selected_stems(
            &synthesizer,
            &sculpted,
            &params,
            &out_dir,
            &stem_base,
            bit_depth,
            selection,
        )?;
        let elapsed_ms = t0.elapsed().as_millis();
        all_jobs.push(StemsJobResult {
            input_label: in_label,
            elapsed_ms,
            stems,
        });
    }

    let format_stems_array = |stems: &[StemRenderInfo], indent: &str| -> String {
        let mut arr = String::from("[\n");
        for (idx, st) in stems.iter().enumerate() {
            let comma = if idx + 1 < stems.len() { "," } else { "" };
            arr.push_str(&format!(
                "{indent}  {{\n{indent}    \"layer\": {},\n{indent}    \"output_path\": {},\n{indent}    \"duration_sec\": {},\n{indent}    \"rms\": {},\n{indent}    \"peak\": {},\n{indent}    \"rms_dbfs\": {},\n{indent}    \"peak_dbfs\": {},\n{indent}    \"pre_ceiling_peak_dbfs\": {},\n{indent}    \"crest_factor_db\": {},\n{indent}    \"ceiling_samples\": {},\n{indent}    \"limited_samples\": {},\n{indent}    \"over_0dbfs_samples\": {},\n{indent}    \"per_channel\": {}\n{indent}  }}{}\n",
                json_str(st.layer),
                json_str(&st.output_path),
                fmt_json_f64(st.metrics.duration_sec),
                fmt_json_f64(st.metrics.rms),
                fmt_json_f64(st.metrics.peak),
                fmt_json_f64(st.metrics.rms_dbfs),
                fmt_json_f64(st.metrics.peak_dbfs),
                fmt_json_f64(st.pre_ceiling_peak_dbfs),
                fmt_json_f64(st.metrics.crest_factor_db),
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

    if json_output {
        let preset_json = resolved_preset_slug
            .as_deref()
            .map(json_str)
            .unwrap_or_else(|| "null".to_string());
        if all_jobs.len() == 1 {
            let job = &all_jobs[0];
            out_println!(
                "{{\n  \"schema_version\": 1,\n  \"input_path\": {},\n  \"out_dir\": {},\n  \"bit_depth\": {},\n  \"preset\": {},\n  \"render_ms\": {},\n  \"layer_mask\": {},\n  \"stems\": {}\n}}",
                json_str(&job.input_label),
                json_str(&out_dir.to_string_lossy()),
                json_str(bit_depth_label(bit_depth)),
                preset_json,
                job.elapsed_ms,
                format_layer_mask_json(selection),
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
            out_println!(
                "{{\n  \"schema_version\": 1,\n  \"out_dir\": {},\n  \"bit_depth\": {},\n  \"preset\": {},\n  \"count\": {},\n  \"layer_mask\": {},\n  \"items\": {}\n}}",
                json_str(&out_dir.to_string_lossy()),
                json_str(bit_depth_label(bit_depth)),
                preset_json,
                all_jobs.len(),
                format_layer_mask_json(selection),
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
                        "usage: sacredwaves demo [--out <dir>] [--bit-depth 16|24|32|32f] [--json]"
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
        "wav" | "m4a" | "flac" | "aif" | "aiff" | "mp3" | "ogg"
    )
}

/// Resolves the 4-corner benchmark inputs deterministically:
/// 1. When `synthetic` is true, returns built-in `demo:corner1..4`.
/// 2. Otherwise scans `fixtures_dir` (or `$SACREDWAVES_FIXTURES_DIR`), matching portable
///    corner keywords (`corner1`/`percussive`/`drum`, `corner2`/`polyphonic`/`chord`,
///    `corner3`/`microtexture`/`granular`, `corner4`/`subbass`/`sub`), then filling remaining
///    slots from sorted audio files in that folder, and falling back per-corner to `demo:*`.
fn resolve_torture_fixtures(synthetic: bool, fixtures_dir: Option<&Path>) -> Vec<ResolvedCorner> {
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
        "--bit-depth",
        "--max-seconds",
        "--synthetic",
        "--fixtures-dir",
        "--json",
        "-q",
        "--quiet",
    ];
    let mut out_dir = PathBuf::from("exports/torture_suite");
    let mut bit_depth = ExportBitDepth::Pcm24;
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
                .synthesize_with_stats(
                    &sculpted,
                    preset.params.macros.time_stretch,
                    preset.params.output_gain_db,
                    preset.params.bypass_ceiling,
                    LayerMask::default(),
                    None,
                )
                .ok_or_else(|| CliError::runtime("synthesis failed unexpectedly", None))?;
            let synthesize_ms = t_syn.elapsed().as_millis();
            let render_ms = t0.elapsed().as_millis();

            let out_wav = corner_dir.join(format!("{}.wav", preset.slug));
            audio_io::save_wav(&out_wav, &res.audio, bit_depth).map_err(|e| {
                CliError::runtime(format!("failed to save '{}': {e}", out_wav.display()), None)
            })?;

            let metrics = compute_audio_metrics(&res.audio);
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
                ceiling_samples: res.ceiling_samples,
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

    // 1. chimera_cats_body_x_hiphop_hits_dust.wav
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

        let out_wav = chimeras_dir.join("chimera_cats_body_x_hiphop_hits_dust.wav");
        audio_io::save_wav(&out_wav, &res.audio, bit_depth).map_err(|e| {
            CliError::runtime(format!("failed to save '{}': {e}", out_wav.display()), None)
        })?;
        let metrics = compute_audio_metrics(&res.audio);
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
            preset: "chimera_cats_body_x_hiphop_hits_dust".to_string(),
            provenance,
            output_path: out_wav.to_string_lossy().to_string(),
            duration_sec: metrics.duration_sec,
            rms: metrics.rms,
            peak: metrics.peak,
            rms_dbfs: metrics.rms_dbfs,
            peak_dbfs: metrics.peak_dbfs,
            ceiling_samples: res.ceiling_samples,
            transient_count: composed.transients.events.len(),
            synthesize_ms,
            render_ms,
        });
    }

    // 2. chimera_sub_body_x_skitter_drift.wav (with sub_lock = 1.0)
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
            .synthesize_with_stats(&locked, 1.0, 0.0, false, LayerMask::default(), None)
            .ok_or_else(|| CliError::runtime("synthesis failed unexpectedly", None))?;
        let synthesize_ms = t_syn.elapsed().as_millis();
        let render_ms = t0.elapsed().as_millis();

        let out_wav = chimeras_dir.join("chimera_sub_body_x_skitter_drift.wav");
        audio_io::save_wav(&out_wav, &res.audio, bit_depth).map_err(|e| {
            CliError::runtime(format!("failed to save '{}': {e}", out_wav.display()), None)
        })?;
        let metrics = compute_audio_metrics(&res.audio);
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
            preset: "chimera_sub_body_x_skitter_drift".to_string(),
            provenance,
            output_path: out_wav.to_string_lossy().to_string(),
            duration_sec: metrics.duration_sec,
            rms: metrics.rms,
            peak: metrics.peak,
            rms_dbfs: metrics.rms_dbfs,
            peak_dbfs: metrics.peak_dbfs,
            ceiling_samples: res.ceiling_samples,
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
            .synthesize_with_stats(
                &sculpted,
                extreme_spec.params.macros.time_stretch,
                extreme_spec.params.output_gain_db,
                extreme_spec.params.bypass_ceiling,
                LayerMask::default(),
                None,
            )
            .ok_or_else(|| CliError::runtime("synthesis failed unexpectedly", None))?;
        let synthesize_ms = t_syn.elapsed().as_millis();
        let render_ms = t0.elapsed().as_millis();

        let out_wav = chimeras_dir.join("extreme_physics_glass_fracture_corner1.wav");
        audio_io::save_wav(&out_wav, &res.audio, bit_depth).map_err(|e| {
            CliError::runtime(format!("failed to save '{}': {e}", out_wav.display()), None)
        })?;
        let metrics = compute_audio_metrics(&res.audio);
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
            ceiling_samples: res.ceiling_samples,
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
            "    {{\n      \"slug\": {},\n      \"path\": {},\n      \"provenance\": {},\n      \"sample_rate\": {},\n      \"channels\": {},\n      \"duration_sec\": {},\n      \"transient_count\": {},\n      \"partial_count\": {},\n      \"decompose_ms\": {}\n    }}{}\n",
            json_str(&f.slug),
            json_str(&f.path),
            json_str(f.provenance),
            f.sample_rate,
            f.channels,
            fmt_json_f64(f.duration_sec),
            f.transient_count,
            f.partial_count,
            f.decompose_ms,
            comma
        ));
    }
    out.push_str("  ],\n");

    out.push_str("  \"renders\": [\n");
    for (idx, r) in renders.iter().enumerate() {
        let comma = if idx + 1 < renders.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\n      \"category\": {},\n      \"corner\": {},\n      \"preset\": {},\n      \"provenance\": {},\n      \"output_path\": {},\n      \"duration_sec\": {},\n      \"rms\": {},\n      \"peak\": {},\n      \"rms_dbfs\": {},\n      \"peak_dbfs\": {},\n      \"ceiling_samples\": {},\n      \"transient_count\": {},\n      \"synthesize_ms\": {},\n      \"render_ms\": {}\n    }}{}\n",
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
            r.ceiling_samples,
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

    workbench_server::serve_workbench_with_hook(port, &exports, quiet, |actual_port| {
        if open_browser {
            spawn_browser_when_ready(actual_port, quiet);
        }
    })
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
        // Bare invocation prints quickstart and exits 0.
        assert!(run(&[]).is_ok());

        // Top-level unknown -* flag suppresses Levenshtein subcommand suggestions.
        let err_top_flag = run(&s_vec(&["--versionn"])).unwrap_err();
        assert_eq!(err_top_flag.kind, ExitKind::Usage);
        assert!(
            !err_top_flag
                .hint
                .as_deref()
                .unwrap_or("")
                .contains("did you mean"),
            "unexpected Levenshtein suggestion for top-level flag: {:?}",
            err_top_flag.hint
        );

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
        assert_eq!(
            resolve_cli_preset("lofi").unwrap().slug,
            "09_dusty_lofi_cassette"
        );
        let err_sub_preset = unknown_preset_error("lofi_casset");
        assert!(
            err_sub_preset
                .hint
                .as_deref()
                .unwrap()
                .contains("lofi_cassette"),
            "expected substring suggestion 'lofi_cassette', got: {:?}",
            err_sub_preset.hint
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
        let json = build_presets_json();
        assert!(json.contains("\"schema_version\": 1"));
        assert!(json.contains("\"06b_hits_only\""));
        assert!(json.contains("\"09_dusty_lofi_cassette\""));
        assert!(json.contains("\"10_clean_sub_phone_bass\""));
        assert!(json.contains("\"11_shimmer_chord_polish\""));
        assert!(json.contains("\"12_sp404_vinyl_glue\""));
        assert!(json.contains("\"13_vhs_wobble_pad\""));
        assert!(json.contains("\"14_glacial_ambient_drone\""));
        assert!(json.contains("\"body_x_drum_hits\""));
        assert!(json.contains("\"recommended_host_demo\""));
        assert!(json.contains("\"output_gain_db\""));
        assert!(json.contains("\"duck_release_ms\""));
        assert!(json.contains("\"preserve_transient_crest\""));
        assert!(json.contains("\"sub_mono_fold\""));

        let mut p = SculptParams::default();
        p.macros.pitch_shift_erb = 2.123_456_789_012_3;
        p.output_gain_db = -2.5;
        p.bypass_ceiling = true;
        p.nonlinear.transient_nonlinear = 0.0;
        p.nonlinear.duck_release_ms = 210.0;
        p.nonlinear.preserve_transient_crest = true;
        p.psycho.sub_mono_fold = true;
        let c = ChimeraParams {
            alignment: AlignmentMode::StretchDonorToHost,
            transients_from_donor: 0.85,
            ..ChimeraParams::default()
        };

        let patch_text = format_patch_json(&p, Some(&c), Some(LayerMask::default()));
        let (parsed_p, parsed_c) = presets::parse_sculpt_patch_json(&patch_text).unwrap();
        assert!((parsed_p.macros.pitch_shift_erb - p.macros.pitch_shift_erb).abs() < 1e-15);
        assert_eq!(parsed_p.output_gain_db, -2.5);
        assert!(parsed_p.bypass_ceiling);
        assert_eq!(parsed_p.nonlinear.transient_nonlinear, 0.0);
        assert_eq!(parsed_p.nonlinear.duck_release_ms, 210.0);
        assert!(parsed_p.nonlinear.preserve_transient_crest);
        assert!(parsed_p.psycho.sub_mono_fold);
        let parsed_c = parsed_c.unwrap();
        assert_eq!(parsed_c.alignment, AlignmentMode::StretchDonorToHost);
        assert_eq!(parsed_c.transients_from_donor, 0.85);
    }

    #[test]
    fn test_analyze_max_seconds_zero_and_demo_stems_chimera_commands() {
        let tmp = TempDirGuard::new("cmds");

        // analyze with --max-seconds 0, --fft-size 4096, and --export-ir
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
            "--json",
        ]))
        .expect("analyze demo corner1");
        assert!(ir_file.is_file());

        // stems with sanitized demo filename + sculpt flags + --solo body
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

        // sculpt with --write-patch, --export-stems, --output-gain-db, --bypass-ceiling, --mutate, 32f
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
            "--preserve-transient-crest",
            "--duck-release-ms",
            "180",
            "--sub-mono",
            "--duck-dust",
            "0.3",
            "--output-gain-db",
            "1.5",
            "--bypass-ceiling",
            "--bit-depth",
            "32f",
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
        assert!(sculpt_stems.join("sculpted_body.wav").is_file());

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

        // chimera with --recipe + --export-stems + --stem-prefix + Phase 1-3 overrides
        let chimera_wav = tmp.path.join("chimera.wav");
        let chimera_stems = tmp.path.join("chimera_stems");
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
        assert!(chimera_stems.join("grafted_body.wav").is_file());

        // presets subcommand (listing + single preset inspection)
        run(&s_vec(&["presets", "--json"])).expect("presets --json");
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

        // torture-suite --synthetic --json
        let ts_dir = tmp.path.join("torture_out");
        run(&s_vec(&[
            "torture-suite",
            "--out",
            ts_dir.to_str().unwrap(),
            "--synthetic",
            "--max-seconds",
            "0.2",
            "--bit-depth",
            "16",
            "--json",
        ]))
        .expect("torture-suite --synthetic --json");
        let manifest_text = fs::read_to_string(ts_dir.join("manifest.json")).unwrap();
        assert!(manifest_text.contains("\"06b_hits_only\""));
        assert!(manifest_text.contains("\"tool_version\""));
        assert!(manifest_text.contains("\"provenance\": \"synthetic\""));
        assert!(manifest_text.contains("\"decompose_ms\""));
        assert!(manifest_text.contains("\"synthesize_ms\""));
    }

    #[test]
    fn test_torture_fixture_resolution_portable_fallback() {
        let resolved = resolve_torture_fixtures(true, None);
        assert_eq!(resolved.len(), 4);
        assert_eq!(resolved[0].input_spec, "demo:corner1_percussive");
        assert_eq!(resolved[3].input_spec, "demo:corner4_subbass");

        let tmp = TempDirGuard::new("fixtures");
        fs::write(tmp.path.join("01_my_percussive_loop.wav"), b"stub").unwrap();
        fs::write(tmp.path.join("extra_zebra.wav"), b"stub").unwrap();
        let resolved_dir = resolve_torture_fixtures(false, Some(&tmp.path));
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
            transient_nl: Some(0.15),
            preserve_transient_crest: Some(true),
            dust_nl: Some(0.75),
            duck_dust: Some(0.5),
            roughness: Some(1.1),
            sub_clean_cutoff: Some(85.0),
            sub_mono_fold: Some(true),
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
        assert_eq!(params.macros.sub_lock, 0.95);
        assert_eq!(params.psycho.sub_clean_strength, 0.95);
        assert_eq!(params.macros.blend_clash, 0.0);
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
        // 1. Semitone scaling preserves < sub_clean_cutoff_hz when sub_clean == 1.0 and scales >= cutoff by exact 2^(st/12)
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
        sub_p.macros.sub_lock = 1.0;
        sub_p.psycho.sub_clean_strength = 1.0;
        sub_p.psycho.sub_clean_cutoff_hz = 100.0;
        apply_semitone_pitch_shift(&mut anat, &sub_p, 12.0);
        let sub_hz = ear_space::hz_from_erb(anat.tonal.tracks[0].points[0].erb_smooth);
        let hi_hz = ear_space::hz_from_erb(anat.tonal.tracks[1].points[0].erb_smooth);
        assert!((sub_hz - 55.0).abs() < 1e-6);
        assert!((hi_hz - 880.0).abs() < 1e-6);

        // 2. apply_mutation locks pitch, time_stretch, sub_clean_strength, sub_clean_cutoff_hz unless mutate_all == true
        let mut p_locked = SculptParams::default();
        p_locked.macros.pitch_shift_erb = 2.0;
        p_locked.macros.time_stretch = 1.5;
        p_locked.macros.sub_lock = 0.8;
        p_locked.psycho.sub_clean_strength = 0.8;
        p_locked.psycho.sub_clean_cutoff_hz = 90.0;
        apply_mutation(&mut p_locked, None, 0.5, 123, false);
        assert_eq!(p_locked.macros.pitch_shift_erb, 2.0);
        assert_eq!(p_locked.macros.time_stretch, 1.5);
        assert_eq!(p_locked.psycho.sub_clean_strength, 0.8);
        assert_eq!(p_locked.macros.sub_lock, 0.8);
        assert_eq!(p_locked.psycho.sub_clean_cutoff_hz, 90.0);
        assert_eq!(p_locked.macros.blend_clash, 0.0);

        let mut p_all = SculptParams::default();
        apply_mutation(&mut p_all, None, 0.5, 123, true);
        assert_ne!(p_all.macros.pitch_shift_erb, 0.0);
        assert_ne!(p_all.macros.time_stretch, 1.0);
        assert_eq!(p_all.macros.sub_lock, p_all.psycho.sub_clean_strength);

        // 3. Batch --out-dir on sculpt + -- separator
        let tmp = TempDirGuard::new("batch_sep");
        let batch_dir = tmp.path.join("batch_out");
        run(&s_vec(&[
            "sculpt",
            "--out-dir",
            batch_dir.to_str().unwrap(),
            "--max-seconds",
            "0.2",
            "--",
            "demo:corner1",
            "demo:corner2",
        ]))
        .expect("batch sculpt with --");
        assert!(batch_dir.join("corner1_percussive.wav").is_file());
        assert!(batch_dir.join("corner2_polyphonic.wav").is_file());
    }
}

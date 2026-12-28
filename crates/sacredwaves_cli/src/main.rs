//! Command-line interface and local workbench launcher for SacredWaves deterministic audio sculpting.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::time::Instant;

use sacredwaves_core::audio_io;
use sacredwaves_core::presets;
use sacredwaves_core::workbench_server;
use sacredwaves_core::{
    AlignmentMode, AnatomyOperator, AudioBuffer, ChimeraComposer, ChimeraParams,
    CoherentSynthesizer, DefaultChimeraComposer, DefaultMacroExtractor,
    DefaultMorphologyDecomposer, ExportBitDepth, MacroControls, MacroExtractor,
    MorphologyDecomposer, NonlinearParams, PhaseCoherentSynthesizer, PsychoParams, SculptParams,
    SoundAnatomy, UnifiedAnatomyOperator,
};

const HELP_TEXT: &str = "\
sacredwaves - deterministic zero-AI inner-ear audio decomposition & sculpting CLI

USAGE:
    sacredwaves <COMMAND> [OPTIONS]

COMMANDS:
    analyze <input_path> [--max-seconds <f64>] [--json]
        Decompose audio into 3-morphology IR and print macro/telemetry summary.

    sculpt <input_path> -o <output_wav> [OPTIONS]
        Apply preset and/or macro, nonlinear, and psychoacoustic sculpting.
        Options:
          --preset <name>          Base preset slug or name
          --bit-depth 16|24|32     Output WAV format (default: 24)
          --max-seconds <f64>      Trim input audio to max seconds before analysis
          --pitch-erb <f64>        Pitch shift in ERB units (default: 0.0)
          --dispersion <f64>       Inharmonic dispersion stretch (default: 1.0)
          --time-stretch <f64>     Onset-locked time stretch (default: 1.0)
          --tone-tilt <f64>        Spectral tilt in ERB space (default: 0.0)
          --drift <f64>            Micro-drift scale (default: 1.0)
          --punch <f64>            Transient hit punch (default: 1.0)
          --tonal-mix <f64>        Tonal layer gain (default: 1.0)
          --dust-mix <f64>         Stochastic dust layer gain (default: 1.0)
          --sub-lock <f64>         <100 Hz clean-sub lock [0..1] (default: 0.0)
          --blend-clash <f64>      Sensory dissonance gravity [-1..1] (default: 0.0)
          --squeeze <f64>          Per-bucket squeeze amount [0..1] (default: 0.0)
          --squeeze-ratio <f64>    Squeeze compression ratio >=1.0 (default: 1.0)
          --warmth <f64>           Harmonic saturation drive (default: 0.0)
          --asymmetry <f64>        Even/odd saturation asymmetry [-1..1] (default: 0.0)
          --fracture <f64>         Stepped digital fracture [0..1] (default: 0.0)
          --duck <f64>             Transient-to-tonal ducking [0..1] (default: 0.0)
          --shimmer <f64>          Tonal-to-dust shimmer excitation [0..1] (default: 0.0)
          --dissonance <f64>       Psychoacoustic dissonance gravity (default: 0.0)
          --roughness <f64>        Critical-band roughness boost (default: 0.0)
          --sub-clean <f64>        Sub-clean strength [0..1] (default: 0.0)
          --missing-fund <f64>     Missing fundamental synthesis [0..1] (default: 0.0)
          --extreme                Enable super-physical parameter ranges

    chimera <host_path> <donor_path> -o <output_wav> [OPTIONS]
        Cross-graft donor morphology onto host audio.
        Options:
          --align loop|stretch|trim  Clip length alignment (default: loop)
          --body <f64>               Body envelope transport [0..1] (default: 0.0)
          --drift <f64>              Micro-drift graft [0..1] (default: 0.0)
          --transients <f64>         Transient attack graft [0..1] (default: 0.0)
          --dust <f64>               Stochastic dust graft [0..1] (default: 0.0)
          --bit-depth 16|24|32       Output WAV format (default: 24)
          --max-seconds <f64>        Trim host/donor before analysis
          --extreme                  Enable extreme physics mode

    torture-suite [--out exports/torture_suite] [--bit-depth 24|32] [--max-seconds 12.0]
        Render all 4 real-audio fixtures x 7 presets + 3 Phase 4 chimeras + manifest.json.

    serve [--port 7878] [--exports exports]
        Start the local zero-framework HTTP workbench server.

    -h, --help
        Print this help message.
";

struct AudioMetrics {
    duration_sec: f64,
    rms: f64,
    peak: f64,
}

struct FixtureSpec {
    slug: &'static str,
    tilde_path: &'static str,
    fallback_abs_path: &'static str,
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
    transient_count: usize,
    render_ms: u128,
}

const TORTURE_FIXTURES: &[FixtureSpec] = &[
    FixtureSpec {
        slug: "corner1_percussive",
        tilde_path: "~/RustroverProjects/brut/samples/Loop HipHop.wav",
        fallback_abs_path: "~/RustroverProjects/brut/samples/Loop HipHop.wav",
    },
    FixtureSpec {
        slug: "corner2_polyphonic",
        tilde_path: "~/Music/unreleased/Vday 2023/2. Bubu - Music for Cats.wav",
        fallback_abs_path:
            "~/Music/unreleased/Vday 2023/2. Bubu - Music for Cats.wav",
    },
    FixtureSpec {
        slug: "corner3_microtexture",
        tilde_path:
            "~/Music/suno sounds/A Skittering Self-conscious Creature, Fluttering About At Varying Rates, From... (1).wav",
        fallback_abs_path:
            "~/Music/suno sounds/A Skittering Self-conscious Creature, Fluttering About At Varying Rates, From... (1).wav",
    },
    FixtureSpec {
        slug: "corner4_subbass",
        tilde_path:
            "~/Music/suno sounds/Undulating Dark Depth, Like A Sea Creature Thrashing Thousands Of Miles Away,... (1).wav",
        fallback_abs_path:
            "~/Music/suno sounds/Undulating Dark Depth, Like A Sea Creature Thrashing Thousands Of Miles Away,... (1).wav",
    },
];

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
        eprintln!("error: {err}");
        process::exit(1);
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
        }
        out.push(arg.clone());
    }
    out
}

fn run(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        eprintln!("{HELP_TEXT}");
        return Err("missing subcommand (see --help)".to_string());
    }

    match args[0].as_str() {
        "-h" | "--help" | "help" => {
            print!("{HELP_TEXT}");
            Ok(())
        }
        "analyze" => cmd_analyze(&args[1..]),
        "sculpt" => cmd_sculpt(&args[1..]),
        "chimera" => cmd_chimera(&args[1..]),
        "torture-suite" => cmd_torture_suite(&args[1..]),
        "serve" => cmd_serve(&args[1..]),
        other => {
            eprintln!("{HELP_TEXT}");
            Err(format!("unknown subcommand '{other}'"))
        }
    }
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

fn resolve_fixture_path(spec: &FixtureSpec) -> PathBuf {
    let expanded = expand_tilde(spec.tilde_path);
    if expanded.exists() {
        expanded
    } else {
        PathBuf::from(spec.fallback_abs_path)
    }
}

fn next_value(args: &[String], idx: &mut usize, flag: &str) -> Result<String, String> {
    *idx += 1;
    args.get(*idx)
        .cloned()
        .ok_or_else(|| format!("flag '{flag}' requires a value"))
}

fn parse_f64_arg(args: &[String], idx: &mut usize, flag: &str) -> Result<f64, String> {
    let raw = next_value(args, idx, flag)?;
    let val = raw
        .parse::<f64>()
        .map_err(|_| format!("invalid float for '{flag}': '{raw}'"))?;
    if !val.is_finite() {
        return Err(format!("non-finite float for '{flag}': '{raw}'"));
    }
    Ok(val)
}

fn parse_positive_f64_arg(args: &[String], idx: &mut usize, flag: &str) -> Result<f64, String> {
    let val = parse_f64_arg(args, idx, flag)?;
    if val <= 0.0 {
        return Err(format!("'{flag}' must be > 0.0 (got {val})"));
    }
    Ok(val)
}

fn parse_u16_arg(args: &[String], idx: &mut usize, flag: &str) -> Result<u16, String> {
    let raw = next_value(args, idx, flag)?;
    raw.parse::<u16>()
        .map_err(|_| format!("invalid integer for '{flag}': '{raw}'"))
}

fn parse_bit_depth(raw: &str) -> Result<ExportBitDepth, String> {
    match raw {
        "16" => Ok(ExportBitDepth::Pcm16),
        "24" => Ok(ExportBitDepth::Pcm24),
        "32" => Ok(ExportBitDepth::Float32),
        _ => Err(format!(
            "invalid --bit-depth '{raw}' (expected 16, 24, or 32)"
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

fn parse_alignment(raw: &str) -> Result<AlignmentMode, String> {
    match raw.to_ascii_lowercase().as_str() {
        "loop" | "loop_donor" | "loopdonor" => Ok(AlignmentMode::LoopDonor),
        "stretch" | "stretch_donor_to_host" | "stretchdonortohost" => {
            Ok(AlignmentMode::StretchDonorToHost)
        }
        "trim" | "pad" | "trim_or_pad" | "trim_or_pad_to_host" | "trimorpadtohost" => {
            Ok(AlignmentMode::TrimOrPadToHost)
        }
        _ => Err(format!(
            "invalid --align '{raw}' (expected loop, stretch, or trim)"
        )),
    }
}

fn trim_audio(mut audio: AudioBuffer, max_seconds: Option<f64>) -> Result<AudioBuffer, String> {
    if audio.sample_rate == 0 || audio.channels.is_empty() {
        return Err("loaded audio buffer is empty or has invalid sample rate".to_string());
    }
    if let Some(secs) = max_seconds {
        if !secs.is_finite() || secs <= 0.0 {
            return Err(format!("--max-seconds must be finite and > 0 (got {secs})"));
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

fn ensure_parent_dir(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "failed to create output directory '{}': {e}",
                    parent.display()
                )
            })?;
        }
    }
    Ok(())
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
    for ch in &audio.channels {
        for &s in ch {
            if s.is_finite() {
                sum_sq += s * s;
                let a = s.abs();
                if a > peak {
                    peak = a;
                }
                count += 1;
            }
        }
    }
    let rms = if count > 0 {
        (sum_sq / count as f64).sqrt()
    } else {
        0.0
    };
    AudioMetrics {
        duration_sec,
        rms,
        peak,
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
    if v.is_finite() {
        format!("{v:.6}")
    } else {
        "0.0".to_string()
    }
}

fn json_str(s: &str) -> String {
    format!("\"{}\"", presets::json_escape(s))
}

fn cmd_analyze(args: &[String]) -> Result<(), String> {
    let mut input_path: Option<String> = None;
    let mut max_seconds: Option<f64> = None;
    let mut json_output = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print!("{HELP_TEXT}");
                return Ok(());
            }
            "--max-seconds" => {
                max_seconds = Some(parse_positive_f64_arg(args, &mut i, "--max-seconds")?);
            }
            "--json" => {
                json_output = true;
            }
            flag if flag.starts_with('-') => {
                return Err(format!("unknown flag '{flag}' for 'analyze'"));
            }
            pos => {
                if input_path.is_some() {
                    return Err(format!("unexpected extra positional argument '{pos}'"));
                }
                input_path = Some(pos.to_string());
            }
        }
        i += 1;
    }

    let raw_input =
        input_path.ok_or_else(|| "analyze requires <input_path> (see --help)".to_string())?;
    let path = expand_tilde(&raw_input);

    let audio = audio_io::load_audio(&path)
        .map_err(|e| format!("failed to load '{}': {e}", path.display()))?;
    let audio = trim_audio(audio, max_seconds)?;
    let metrics = compute_audio_metrics(&audio);

    let decomposer = DefaultMorphologyDecomposer::new();
    let anatomy = decomposer
        .decompose(&audio)
        .map_err(|e| format!("decomposition failed for '{}': {e}", path.display()))?;

    let extractor = DefaultMacroExtractor::new();
    let profile = extractor.extract_summary(&anatomy);

    let partial_count = anatomy.tonal.tracks.len();
    let partial_point_count: usize = anatomy.tonal.tracks.iter().map(|t| t.points.len()).sum();
    let transient_count = anatomy.transients.events.len();
    let dust_rms = compute_dust_rms(&anatomy);

    if json_output {
        let hist: Vec<String> = profile
            .band_energy_histogram
            .iter()
            .map(|&v| fmt_json_f64(v))
            .collect();
        let path_str = path.to_string_lossy();
        println!(
            "{{\n  \"input_path\": {},\n  \"sample_rate\": {},\n  \"channels\": {},\n  \"total_samples\": {},\n  \"duration_sec\": {},\n  \"rms\": {},\n  \"peak\": {},\n  \"anatomy\": {{\n    \"partial_count\": {},\n    \"partial_point_count\": {},\n    \"transient_count\": {},\n    \"dust_rms\": {},\n    \"num_frames\": {},\n    \"num_bands\": {}\n  }},\n  \"profile\": {{\n    \"tonal_energy_ratio\": {},\n    \"transient_density_hz\": {},\n    \"dust_energy_ratio\": {},\n    \"mean_erb_centroid\": {},\n    \"drift_volatility\": {},\n    \"roughness_index\": {},\n    \"sub_bass_ratio\": {},\n    \"spectral_spread_erb\": {},\n    \"band_energy_histogram\": [{}]\n  }}\n}}",
            json_str(&path_str),
            anatomy.sample_rate,
            anatomy.num_channels,
            anatomy.total_samples,
            fmt_json_f64(metrics.duration_sec),
            fmt_json_f64(metrics.rms),
            fmt_json_f64(metrics.peak),
            partial_count,
            partial_point_count,
            transient_count,
            fmt_json_f64(dust_rms),
            anatomy.dust.num_frames,
            anatomy.grid.num_bands,
            fmt_json_f64(profile.tonal_energy_ratio),
            fmt_json_f64(profile.transient_density_hz),
            fmt_json_f64(profile.dust_energy_ratio),
            fmt_json_f64(profile.mean_erb_centroid),
            fmt_json_f64(profile.drift_volatility),
            fmt_json_f64(profile.roughness_index),
            fmt_json_f64(profile.sub_bass_ratio),
            fmt_json_f64(profile.spectral_spread_erb),
            hist.join(", ")
        );
    } else {
        println!("Input:                {}", path.display());
        println!(
            "Audio:                {} Hz, {} ch, {} samples ({:.3} s)",
            anatomy.sample_rate, anatomy.num_channels, anatomy.total_samples, metrics.duration_sec
        );
        println!(
            "Levels:               RMS {:.5}, Peak {:.5}",
            metrics.rms, metrics.peak
        );
        println!(
            "3-Morphology IR:      {} partials ({} pts), {} transients, Dust RMS {:.5}",
            partial_count, partial_point_count, transient_count, dust_rms
        );
        println!("Macro Profile:");
        println!("  tonal_energy_ratio:  {:.4}", profile.tonal_energy_ratio);
        println!(
            "  transient_density:   {:.4} Hz",
            profile.transient_density_hz
        );
        println!("  dust_energy_ratio:   {:.4}", profile.dust_energy_ratio);
        println!(
            "  mean_erb_centroid:   {:.4} ERB",
            profile.mean_erb_centroid
        );
        println!(
            "  spectral_spread_erb: {:.4} ERB",
            profile.spectral_spread_erb
        );
        println!("  drift_volatility:    {:.4}", profile.drift_volatility);
        println!("  roughness_index:     {:.4}", profile.roughness_index);
        println!("  sub_bass_ratio:      {:.4}", profile.sub_bass_ratio);
    }

    Ok(())
}

#[derive(Default)]
struct SculptOverrides {
    pitch_erb: Option<f64>,
    dispersion: Option<f64>,
    time_stretch: Option<f64>,
    tone_tilt: Option<f64>,
    drift: Option<f64>,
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
    dissonance: Option<f64>,
    roughness: Option<f64>,
    sub_clean: Option<f64>,
    missing_fund: Option<f64>,
    extreme: bool,
}

impl SculptOverrides {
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
        if let Some(v) = self.drift {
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
        if let Some(v) = self.dissonance {
            params.psycho.dissonance_gravity = v;
        }
        if let Some(v) = self.roughness {
            params.psycho.roughness_boost = v;
        }
        if let Some(v) = self.sub_clean {
            params.psycho.sub_clean_strength = v;
        }
        if let Some(v) = self.missing_fund {
            params.psycho.missing_fundamental = v;
        }
        if self.extreme {
            params.extreme_physics = true;
        }
    }
}

fn cmd_sculpt(args: &[String]) -> Result<(), String> {
    let mut input_path: Option<String> = None;
    let mut output_path: Option<String> = None;
    let mut preset_name: Option<String> = None;
    let mut bit_depth = ExportBitDepth::Pcm24;
    let mut max_seconds: Option<f64> = None;
    let mut overrides = SculptOverrides::default();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print!("{HELP_TEXT}");
                return Ok(());
            }
            "-o" | "--output" => {
                output_path = Some(next_value(args, &mut i, "-o")?);
            }
            "--preset" => {
                preset_name = Some(next_value(args, &mut i, "--preset")?);
            }
            "--bit-depth" => {
                let val = next_value(args, &mut i, "--bit-depth")?;
                bit_depth = parse_bit_depth(&val)?;
            }
            "--max-seconds" => {
                max_seconds = Some(parse_positive_f64_arg(args, &mut i, "--max-seconds")?);
            }
            "--pitch-erb" => {
                overrides.pitch_erb = Some(parse_f64_arg(args, &mut i, "--pitch-erb")?);
            }
            "--dispersion" => {
                overrides.dispersion = Some(parse_f64_arg(args, &mut i, "--dispersion")?);
            }
            "--time-stretch" => {
                overrides.time_stretch =
                    Some(parse_positive_f64_arg(args, &mut i, "--time-stretch")?);
            }
            "--tone-tilt" => {
                overrides.tone_tilt = Some(parse_f64_arg(args, &mut i, "--tone-tilt")?);
            }
            "--drift" => {
                overrides.drift = Some(parse_f64_arg(args, &mut i, "--drift")?);
            }
            "--punch" => {
                overrides.punch = Some(parse_f64_arg(args, &mut i, "--punch")?);
            }
            "--tonal-mix" => {
                overrides.tonal_mix = Some(parse_f64_arg(args, &mut i, "--tonal-mix")?);
            }
            "--dust-mix" => {
                overrides.dust_mix = Some(parse_f64_arg(args, &mut i, "--dust-mix")?);
            }
            "--sub-lock" => {
                overrides.sub_lock = Some(parse_f64_arg(args, &mut i, "--sub-lock")?);
            }
            "--blend-clash" => {
                overrides.blend_clash = Some(parse_f64_arg(args, &mut i, "--blend-clash")?);
            }
            "--squeeze" => {
                overrides.squeeze = Some(parse_f64_arg(args, &mut i, "--squeeze")?);
            }
            "--squeeze-ratio" => {
                overrides.squeeze_ratio = Some(parse_f64_arg(args, &mut i, "--squeeze-ratio")?);
            }
            "--warmth" => {
                overrides.warmth = Some(parse_f64_arg(args, &mut i, "--warmth")?);
            }
            "--asymmetry" => {
                overrides.asymmetry = Some(parse_f64_arg(args, &mut i, "--asymmetry")?);
            }
            "--fracture" => {
                overrides.fracture = Some(parse_f64_arg(args, &mut i, "--fracture")?);
            }
            "--duck" => {
                overrides.duck = Some(parse_f64_arg(args, &mut i, "--duck")?);
            }
            "--shimmer" => {
                overrides.shimmer = Some(parse_f64_arg(args, &mut i, "--shimmer")?);
            }
            "--dissonance" => {
                overrides.dissonance = Some(parse_f64_arg(args, &mut i, "--dissonance")?);
            }
            "--roughness" => {
                overrides.roughness = Some(parse_f64_arg(args, &mut i, "--roughness")?);
            }
            "--sub-clean" => {
                overrides.sub_clean = Some(parse_f64_arg(args, &mut i, "--sub-clean")?);
            }
            "--missing-fund" => {
                overrides.missing_fund = Some(parse_f64_arg(args, &mut i, "--missing-fund")?);
            }
            "--extreme" => {
                overrides.extreme = true;
            }
            flag if flag.starts_with('-') => {
                return Err(format!("unknown flag '{flag}' for 'sculpt'"));
            }
            pos => {
                if input_path.is_some() {
                    return Err(format!("unexpected extra positional argument '{pos}'"));
                }
                input_path = Some(pos.to_string());
            }
        }
        i += 1;
    }

    let raw_input =
        input_path.ok_or_else(|| "sculpt requires <input_path> (see --help)".to_string())?;
    let raw_output =
        output_path.ok_or_else(|| "sculpt requires -o <output_wav> (see --help)".to_string())?;

    let mut params = if let Some(ref name) = preset_name {
        presets::find_preset(name)
            .ok_or_else(|| format!("unknown preset '{name}'"))?
            .params
    } else {
        SculptParams::default()
    };
    overrides.apply_to(&mut params);

    let in_path = expand_tilde(&raw_input);
    let out_path = expand_tilde(&raw_output);
    ensure_parent_dir(&out_path)?;

    let audio = audio_io::load_audio(&in_path)
        .map_err(|e| format!("failed to load '{}': {e}", in_path.display()))?;
    let audio = trim_audio(audio, max_seconds)?;

    let t0 = Instant::now();
    let decomposer = DefaultMorphologyDecomposer::new();
    let anatomy = decomposer
        .decompose(&audio)
        .map_err(|e| format!("decomposition failed: {e}"))?;

    let operator = UnifiedAnatomyOperator::new();
    let sculpted = operator.apply(&anatomy, &params);

    let synthesizer = PhaseCoherentSynthesizer::new();
    let rendered = synthesizer.synthesize(&sculpted, params.macros.time_stretch);
    let elapsed_ms = t0.elapsed().as_millis();

    audio_io::save_wav(&out_path, &rendered, bit_depth)
        .map_err(|e| format!("failed to write '{}': {e}", out_path.display()))?;

    let metrics = compute_audio_metrics(&rendered);
    println!(
        "Sculpted '{}' -> '{}' ({}, {:.3} s, RMS {:.5}, Peak {:.5}, {} ms)",
        in_path.display(),
        out_path.display(),
        bit_depth_label(bit_depth),
        metrics.duration_sec,
        metrics.rms,
        metrics.peak,
        elapsed_ms
    );
    Ok(())
}

fn cmd_chimera(args: &[String]) -> Result<(), String> {
    let mut host_path: Option<String> = None;
    let mut donor_path: Option<String> = None;
    let mut output_path: Option<String> = None;
    let mut bit_depth = ExportBitDepth::Pcm24;
    let mut max_seconds: Option<f64> = None;
    let mut graft = ChimeraParams::default();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print!("{HELP_TEXT}");
                return Ok(());
            }
            "-o" | "--output" => {
                output_path = Some(next_value(args, &mut i, "-o")?);
            }
            "--align" => {
                let raw = next_value(args, &mut i, "--align")?;
                graft.alignment = parse_alignment(&raw)?;
            }
            "--body" => {
                graft.body_from_donor = parse_f64_arg(args, &mut i, "--body")?;
            }
            "--drift" => {
                graft.drift_from_donor = parse_f64_arg(args, &mut i, "--drift")?;
            }
            "--transients" => {
                graft.transients_from_donor = parse_f64_arg(args, &mut i, "--transients")?;
            }
            "--dust" => {
                graft.dust_from_donor = parse_f64_arg(args, &mut i, "--dust")?;
            }
            "--bit-depth" => {
                let val = next_value(args, &mut i, "--bit-depth")?;
                bit_depth = parse_bit_depth(&val)?;
            }
            "--max-seconds" => {
                max_seconds = Some(parse_positive_f64_arg(args, &mut i, "--max-seconds")?);
            }
            "--extreme" => {
                graft.extreme_physics = true;
            }
            flag if flag.starts_with('-') => {
                return Err(format!("unknown flag '{flag}' for 'chimera'"));
            }
            pos => {
                if host_path.is_none() {
                    host_path = Some(pos.to_string());
                } else if donor_path.is_none() {
                    donor_path = Some(pos.to_string());
                } else {
                    return Err(format!("unexpected extra positional argument '{pos}'"));
                }
            }
        }
        i += 1;
    }

    let raw_host = host_path
        .ok_or_else(|| "chimera requires <host_path> <donor_path> (see --help)".to_string())?;
    let raw_donor =
        donor_path.ok_or_else(|| "chimera requires <donor_path> (see --help)".to_string())?;
    let raw_output =
        output_path.ok_or_else(|| "chimera requires -o <output_wav> (see --help)".to_string())?;

    let host_in = expand_tilde(&raw_host);
    let donor_in = expand_tilde(&raw_donor);
    let out_path = expand_tilde(&raw_output);
    ensure_parent_dir(&out_path)?;

    let host_audio = audio_io::load_audio(&host_in)
        .map_err(|e| format!("failed to load host '{}': {e}", host_in.display()))?;
    let host_audio = trim_audio(host_audio, max_seconds)?;

    let donor_audio = audio_io::load_audio(&donor_in)
        .map_err(|e| format!("failed to load donor '{}': {e}", donor_in.display()))?;
    let donor_audio = trim_audio(donor_audio, max_seconds)?;

    let t0 = Instant::now();
    let decomposer = DefaultMorphologyDecomposer::new();
    let host_anatomy = decomposer
        .decompose(&host_audio)
        .map_err(|e| format!("host decomposition failed: {e}"))?;
    let donor_anatomy = decomposer
        .decompose(&donor_audio)
        .map_err(|e| format!("donor decomposition failed: {e}"))?;

    let composer = DefaultChimeraComposer::new();
    let composed = composer
        .compose(&host_anatomy, &donor_anatomy, &graft)
        .map_err(|e| format!("chimera compose failed: {e}"))?;

    let synthesizer = PhaseCoherentSynthesizer::new();
    let rendered = synthesizer.synthesize(&composed, 1.0);
    let elapsed_ms = t0.elapsed().as_millis();

    audio_io::save_wav(&out_path, &rendered, bit_depth)
        .map_err(|e| format!("failed to write '{}': {e}", out_path.display()))?;

    let metrics = compute_audio_metrics(&rendered);
    println!(
        "Chimera '{}' x '{}' -> '{}' ({}, {:.3} s, RMS {:.5}, Peak {:.5}, {} ms)",
        host_in.display(),
        donor_in.display(),
        out_path.display(),
        bit_depth_label(bit_depth),
        metrics.duration_sec,
        metrics.rms,
        metrics.peak,
        elapsed_ms
    );
    Ok(())
}

fn cmd_torture_suite(args: &[String]) -> Result<(), String> {
    let mut out_dir = PathBuf::from("exports/torture_suite");
    let mut bit_depth = ExportBitDepth::Pcm24;
    let mut max_seconds = 12.0_f64;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print!("{HELP_TEXT}");
                return Ok(());
            }
            "--out" => {
                let raw = next_value(args, &mut i, "--out")?;
                out_dir = expand_tilde(&raw);
            }
            "--bit-depth" => {
                let val = next_value(args, &mut i, "--bit-depth")?;
                bit_depth = parse_bit_depth(&val)?;
            }
            "--max-seconds" => {
                max_seconds = parse_positive_f64_arg(args, &mut i, "--max-seconds")?;
            }
            flag => {
                return Err(format!("unknown argument '{flag}' for 'torture-suite'"));
            }
        }
        i += 1;
    }

    fs::create_dir_all(&out_dir)
        .map_err(|e| format!("failed to create output dir '{}': {e}", out_dir.display()))?;

    let decomposer = DefaultMorphologyDecomposer::new();
    let operator = UnifiedAnatomyOperator::new();
    let composer = DefaultChimeraComposer::new();
    let synthesizer = PhaseCoherentSynthesizer::new();

    // Resolve all 7 required presets up front.
    let mut single_presets = Vec::with_capacity(TORTURE_PRESET_SLUGS.len());
    for &slug in TORTURE_PRESET_SLUGS {
        let spec = presets::find_preset(slug).ok_or_else(|| {
            format!(
                "required torture-suite preset '{slug}' missing from presets::builtin_presets()"
            )
        })?;
        single_presets.push(spec);
    }

    let mut fixture_anatomies: Vec<(&'static str, SoundAnatomy)> =
        Vec::with_capacity(TORTURE_FIXTURES.len());
    let mut manifest_fixtures = Vec::with_capacity(TORTURE_FIXTURES.len());
    let mut manifest_renders = Vec::new();

    for spec in TORTURE_FIXTURES {
        let path = resolve_fixture_path(spec);
        let audio = audio_io::load_audio(&path).map_err(|e| {
            format!(
                "failed to load fixture '{}' ({}): {e}",
                spec.slug,
                path.display()
            )
        })?;
        let audio = trim_audio(audio, Some(max_seconds))?;
        let anatomy = decomposer
            .decompose(&audio)
            .map_err(|e| format!("failed to decompose fixture '{}': {e}", spec.slug))?;

        let duration_sec = if anatomy.sample_rate > 0 {
            anatomy.total_samples as f64 / anatomy.sample_rate as f64
        } else {
            0.0
        };
        manifest_fixtures.push(ManifestFixture {
            slug: spec.slug.to_string(),
            path: path.to_string_lossy().to_string(),
            sample_rate: anatomy.sample_rate,
            channels: anatomy.num_channels,
            duration_sec,
            transient_count: anatomy.transients.events.len(),
            partial_count: anatomy.tonal.tracks.len(),
        });

        let corner_dir = out_dir.join(spec.slug);
        fs::create_dir_all(&corner_dir).map_err(|e| {
            format!(
                "failed to create corner dir '{}': {e}",
                corner_dir.display()
            )
        })?;

        for preset in &single_presets {
            let t0 = Instant::now();
            let sculpted = operator.apply(&anatomy, &preset.params);
            let rendered = synthesizer.synthesize(&sculpted, preset.params.macros.time_stretch);
            let render_ms = t0.elapsed().as_millis();

            let out_wav = corner_dir.join(format!("{}.wav", preset.slug));
            audio_io::save_wav(&out_wav, &rendered, bit_depth)
                .map_err(|e| format!("failed to save '{}': {e}", out_wav.display()))?;

            let metrics = compute_audio_metrics(&rendered);
            println!(
                "[{}] {} -> {} ({:.2}s, rms={:.4}, peak={:.4}, {}ms)",
                spec.slug,
                preset.slug,
                out_wav.display(),
                metrics.duration_sec,
                metrics.rms,
                metrics.peak,
                render_ms
            );

            manifest_renders.push(ManifestRender {
                category: "single_preset".to_string(),
                corner: spec.slug.to_string(),
                preset: preset.slug.to_string(),
                output_path: out_wav.to_string_lossy().to_string(),
                duration_sec: metrics.duration_sec,
                rms: metrics.rms,
                peak: metrics.peak,
                transient_count: sculpted.transients.events.len(),
                render_ms,
            });
        }

        fixture_anatomies.push((spec.slug, anatomy));
    }

    let find_anatomy = |slug: &str| -> Result<&SoundAnatomy, String> {
        fixture_anatomies
            .iter()
            .find(|(s, _)| *s == slug)
            .map(|(_, a)| a)
            .ok_or_else(|| format!("internal error: missing decomposed fixture '{slug}'"))
    };

    let chimeras_dir = out_dir.join("chimeras");
    fs::create_dir_all(&chimeras_dir).map_err(|e| {
        format!(
            "failed to create chimeras dir '{}': {e}",
            chimeras_dir.display()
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
            .map_err(|e| format!("chimera 1 compose failed: {e}"))?;
        let rendered = synthesizer.synthesize(&composed, 1.0);
        let render_ms = t0.elapsed().as_millis();

        let out_wav = chimeras_dir.join("chimera_cats_body_x_hiphop_hits_dust.wav");
        audio_io::save_wav(&out_wav, &rendered, bit_depth)
            .map_err(|e| format!("failed to save '{}': {e}", out_wav.display()))?;
        let metrics = compute_audio_metrics(&rendered);
        println!(
            "[chimera] cats_x_hiphop -> {} ({:.2}s, rms={:.4}, peak={:.4}, {}ms)",
            out_wav.display(),
            metrics.duration_sec,
            metrics.rms,
            metrics.peak,
            render_ms
        );
        manifest_renders.push(ManifestRender {
            category: "chimera".to_string(),
            corner: "corner2_polyphonic x corner1_percussive".to_string(),
            preset: "chimera_cats_body_x_hiphop_hits_dust".to_string(),
            output_path: out_wav.to_string_lossy().to_string(),
            duration_sec: metrics.duration_sec,
            rms: metrics.rms,
            peak: metrics.peak,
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
            .map_err(|e| format!("chimera 2 compose failed: {e}"))?;
        let sub_lock_params = SculptParams {
            macros: MacroControls {
                sub_lock: 1.0,
                ..MacroControls::default()
            },
            psycho: PsychoParams {
                sub_clean_strength: 1.0,
                ..PsychoParams::default()
            },
            ..SculptParams::default()
        };
        let locked = operator.apply(&composed, &sub_lock_params);
        let rendered = synthesizer.synthesize(&locked, 1.0);
        let render_ms = t0.elapsed().as_millis();

        let out_wav = chimeras_dir.join("chimera_sub_body_x_skitter_drift.wav");
        audio_io::save_wav(&out_wav, &rendered, bit_depth)
            .map_err(|e| format!("failed to save '{}': {e}", out_wav.display()))?;
        let metrics = compute_audio_metrics(&rendered);
        println!(
            "[chimera] sub_x_skitter -> {} ({:.2}s, rms={:.4}, peak={:.4}, {}ms)",
            out_wav.display(),
            metrics.duration_sec,
            metrics.rms,
            metrics.peak,
            render_ms
        );
        manifest_renders.push(ManifestRender {
            category: "chimera".to_string(),
            corner: "corner4_subbass x corner3_microtexture".to_string(),
            preset: "chimera_sub_body_x_skitter_drift".to_string(),
            output_path: out_wav.to_string_lossy().to_string(),
            duration_sec: metrics.duration_sec,
            rms: metrics.rms,
            peak: metrics.peak,
            transient_count: locked.transients.events.len(),
            render_ms,
        });
    }

    // 3. extreme_physics_glass_fracture_corner1.wav
    {
        let host = find_anatomy("corner1_percussive")?;
        let extreme_params = SculptParams {
            extreme_physics: true,
            macros: MacroControls {
                dispersion_stretch: 4.5,
                time_stretch: 2.5,
                ..MacroControls::default()
            },
            nonlinear: NonlinearParams {
                warmth_drive: 6.0,
                fracture_steps: 0.85,
                ..NonlinearParams::default()
            },
            ..SculptParams::default()
        };

        let t0 = Instant::now();
        let sculpted = operator.apply(host, &extreme_params);
        let rendered = synthesizer.synthesize(&sculpted, extreme_params.macros.time_stretch);
        let render_ms = t0.elapsed().as_millis();

        let out_wav = chimeras_dir.join("extreme_physics_glass_fracture_corner1.wav");
        audio_io::save_wav(&out_wav, &rendered, bit_depth)
            .map_err(|e| format!("failed to save '{}': {e}", out_wav.display()))?;
        let metrics = compute_audio_metrics(&rendered);
        println!(
            "[extreme] glass_fracture_corner1 -> {} ({:.2}s, rms={:.4}, peak={:.4}, {}ms)",
            out_wav.display(),
            metrics.duration_sec,
            metrics.rms,
            metrics.peak,
            render_ms
        );
        manifest_renders.push(ManifestRender {
            category: "extreme_physics".to_string(),
            corner: "corner1_percussive".to_string(),
            preset: "extreme_physics_glass_fracture_corner1".to_string(),
            output_path: out_wav.to_string_lossy().to_string(),
            duration_sec: metrics.duration_sec,
            rms: metrics.rms,
            peak: metrics.peak,
            transient_count: sculpted.transients.events.len(),
            render_ms,
        });
    }

    let manifest_path = out_dir.join("manifest.json");
    let manifest_json = format_manifest_json(
        bit_depth_label(bit_depth),
        max_seconds,
        &manifest_fixtures,
        &manifest_renders,
    );
    fs::write(&manifest_path, manifest_json)
        .map_err(|e| format!("failed to write '{}': {e}", manifest_path.display()))?;

    println!(
        "Torture suite complete: {} renders written, manifest -> {}",
        manifest_renders.len(),
        manifest_path.display()
    );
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
            "    {{\n      \"category\": {},\n      \"corner\": {},\n      \"preset\": {},\n      \"output_path\": {},\n      \"duration_sec\": {},\n      \"rms\": {},\n      \"peak\": {},\n      \"transient_count\": {},\n      \"render_ms\": {}\n    }}{}\n",
            json_str(&r.category),
            json_str(&r.corner),
            json_str(&r.preset),
            json_str(&r.output_path),
            fmt_json_f64(r.duration_sec),
            fmt_json_f64(r.rms),
            fmt_json_f64(r.peak),
            r.transient_count,
            r.render_ms,
            comma
        ));
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

fn cmd_serve(args: &[String]) -> Result<(), String> {
    let mut port: u16 = 7878;
    let mut exports = PathBuf::from("exports");

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print!("{HELP_TEXT}");
                return Ok(());
            }
            "--port" => {
                port = parse_u16_arg(args, &mut i, "--port")?;
            }
            "--exports" => {
                let raw = next_value(args, &mut i, "--exports")?;
                exports = expand_tilde(&raw);
            }
            flag => {
                return Err(format!("unknown argument '{flag}' for 'serve'"));
            }
        }
        i += 1;
    }

    fs::create_dir_all(&exports)
        .map_err(|e| format!("failed to prepare exports dir '{}': {e}", exports.display()))?;

    workbench_server::serve_workbench(port, &exports)
        .map_err(|e| format!("workbench server error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_args_splits_long_eq() {
        let raw = vec![
            "sculpt".to_string(),
            "in=1.wav".to_string(),
            "--pitch-erb=-3.5".to_string(),
            "--bit-depth=32".to_string(),
            "--extreme".to_string(),
        ];
        let norm = normalize_args(&raw);
        assert_eq!(
            norm,
            vec![
                "sculpt",
                "in=1.wav",
                "--pitch-erb",
                "-3.5",
                "--bit-depth",
                "32",
                "--extreme",
            ]
        );
    }

    #[test]
    fn test_parse_bit_depth() {
        assert_eq!(parse_bit_depth("16").unwrap(), ExportBitDepth::Pcm16);
        assert_eq!(parse_bit_depth("24").unwrap(), ExportBitDepth::Pcm24);
        assert_eq!(parse_bit_depth("32").unwrap(), ExportBitDepth::Float32);
        assert!(parse_bit_depth("8").is_err());
    }

    #[test]
    fn test_parse_alignment() {
        assert_eq!(parse_alignment("loop").unwrap(), AlignmentMode::LoopDonor);
        assert_eq!(
            parse_alignment("stretch").unwrap(),
            AlignmentMode::StretchDonorToHost
        );
        assert_eq!(
            parse_alignment("trim").unwrap(),
            AlignmentMode::TrimOrPadToHost
        );
        assert!(parse_alignment("warp").is_err());
    }

    #[test]
    fn test_trim_audio_limits_samples() {
        let buf = AudioBuffer {
            sample_rate: 1000,
            channels: vec![vec![0.1; 2000], vec![-0.1; 2000]],
        };
        let trimmed = trim_audio(buf, Some(0.5)).unwrap();
        assert_eq!(trimmed.channels[0].len(), 500);
        assert_eq!(trimmed.channels[1].len(), 500);
    }

    #[test]
    fn test_trim_audio_rejects_non_positive() {
        let buf = AudioBuffer {
            sample_rate: 48000,
            channels: vec![vec![0.0; 100]],
        };
        assert!(trim_audio(buf.clone(), Some(0.0)).is_err());
        assert!(trim_audio(buf, Some(-1.0)).is_err());
    }

    #[test]
    fn test_compute_audio_metrics() {
        let buf = AudioBuffer {
            sample_rate: 100,
            channels: vec![vec![0.5, -0.5, 0.5, -0.5]],
        };
        let m = compute_audio_metrics(&buf);
        assert!((m.duration_sec - 0.04).abs() < 1e-9);
        assert!((m.rms - 0.5).abs() < 1e-9);
        assert!((m.peak - 0.5).abs() < 1e-9);
    }

    #[test]
    fn test_help_and_invalid_cli_args() {
        assert!(run(&["--help".to_string()]).is_ok());
        assert!(run(&["-h".to_string()]).is_ok());
        assert!(run(&[]).is_err());
        assert!(run(&["bogus".to_string()]).is_err());
        assert!(run(&["analyze".to_string()]).is_err());
        assert!(run(&["sculpt".to_string(), "a.wav".to_string()]).is_err());
        assert!(run(&["chimera".to_string(), "a.wav".to_string()]).is_err());
    }

    #[test]
    fn test_expand_tilde_with_home() {
        let p = expand_tilde("~/foo/bar.wav");
        if let Ok(home) = env::var("HOME") {
            assert_eq!(p, PathBuf::from(home).join("foo/bar.wav"));
        }
        assert_eq!(
            expand_tilde("/abs/path.wav"),
            PathBuf::from("/abs/path.wav")
        );
    }

    #[test]
    fn test_sculpt_overrides_apply_all_fields() {
        let ov = SculptOverrides {
            pitch_erb: Some(1.5),
            dispersion: Some(2.0),
            time_stretch: Some(1.25),
            tone_tilt: Some(-0.3),
            drift: Some(0.5),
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
            dissonance: Some(0.55),
            roughness: Some(1.1),
            sub_clean: Some(0.95),
            missing_fund: Some(0.45),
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
        assert_eq!(params.psycho.dissonance_gravity, 0.55);
        assert_eq!(params.psycho.roughness_boost, 1.1);
        assert_eq!(params.psycho.sub_clean_strength, 0.95);
        assert_eq!(params.psycho.missing_fundamental, 0.45);
        assert!(params.extreme_physics);
    }
}

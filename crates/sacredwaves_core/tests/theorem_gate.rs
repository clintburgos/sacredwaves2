//! Property-based Lean-to-Rust 1-to-1 theorem coverage gate and runtime DSP invariant tests.

// ℝ -> f64 IEEE-754 floating-point tolerances:
// - Exact algebraic / transcendental roundtrips (ERB <-> Hz, phase telescope, W1 geodesic,
//   nearest/stepped fracture, duck envelope, partition-of-unity energy): `1e-12` to `1e-9` scaled
//   by `(1 + |x|)`.
// - STFT / cosine filterbank perfect reconstruction & morphology split null residual: `< -90 dB`.
// - Full decompose -> identity resynthesize pipeline: `< -35 dB` null residual, `<= ±0.5 dB` RMS drift.
// - Time-stretch invariants: transient crest factor within `±1.5 dB`, second-difference phase
//   continuity within `0.025` (unitary) or `0.03 * peak` (composite).

use std::f64::consts::PI;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use proptest::prelude::*;
use sacredwaves_core::chimera::{envelope_lerp, quantile_displace, transport_distribution};
use sacredwaves_core::ear_space::{erb_from_hz, hz_from_erb, loudness_map, CosineEarFilterbank};
use sacredwaves_core::nonlinear_chamber::{
    apply_audio_warmth, asymmetric_warmth, bucket_squeeze, nearest_fracture, stepped_fracture,
    transient_duck_gain,
};
use sacredwaves_core::psychoacoustics::{apply_sub_clean_lock, plomp_levelt_roughness};
use sacredwaves_core::resynth::{integrate_phase, synthesize_tonal_layer};
use sacredwaves_core::{
    AnatomyOperator, AudioBuffer, CoherentSynthesizer, DefaultMorphologyDecomposer, DustLayer,
    EarFilterbank, LayerWarmthState, MacroControls, MorphologyDecomposer, NonlinearParams,
    PartialPoint, PartialTrack, PhaseCoherentSynthesizer, PsychoParams, SculptParams, SoundAnatomy,
    TonalLayer, TransientLayer, UnifiedAnatomyOperator,
};

fn discover_lean_modules(proofs_root: &Path) -> Vec<String> {
    let index_path = proofs_root.join("SacredWaves.lean");
    let raw = fs::read_to_string(&index_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", index_path.display()));
    let stripped = strip_lean_comments_and_strings(&raw);
    let mut modules = Vec::new();
    for line in stripped.lines() {
        let mut parts = line.split_whitespace();
        if parts.next() == Some("import") {
            if let Some(target) = parts.next() {
                if let Some(mod_name) = target.strip_prefix("SacredWaves.") {
                    if !mod_name.is_empty()
                        && mod_name
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_')
                    {
                        modules.push(format!("{mod_name}.lean"));
                    }
                }
            }
        }
    }
    assert!(
        !modules.is_empty(),
        "no `import SacredWaves.<Mod>` lines discovered in {}",
        index_path.display()
    );
    modules
}

fn shared_filterbank() -> &'static CosineEarFilterbank {
    static FB: OnceLock<CosineEarFilterbank> = OnceLock::new();
    FB.get_or_init(|| CosineEarFilterbank::new(48_000, 2048, 512, 48))
}

fn strip_lean_comments_and_strings(src: &str) -> String {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0;
    let mut block_depth = 0usize;
    let mut in_line_comment = false;
    let mut in_string = false;

    while i < len {
        if in_line_comment {
            if bytes[i] == b'\n' {
                in_line_comment = false;
                out.push('\n');
            }
            i += 1;
            continue;
        }

        if block_depth > 0 {
            if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'-' {
                block_depth += 1;
                i += 2;
                continue;
            }
            if i + 1 < len && bytes[i] == b'-' && bytes[i + 1] == b'/' {
                block_depth -= 1;
                i += 2;
                if block_depth == 0 {
                    out.push(' ');
                }
                continue;
            }
            if bytes[i] == b'\n' {
                out.push('\n');
            }
            i += 1;
            continue;
        }

        if in_string {
            if bytes[i] == b'\\' && i + 1 < len {
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                in_string = false;
                out.push(' ');
            }
            i += 1;
            continue;
        }

        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'-' {
            block_depth = 1;
            i += 2;
            continue;
        }
        if i + 1 < len && bytes[i] == b'-' && bytes[i + 1] == b'-' {
            in_line_comment = true;
            i += 2;
            continue;
        }
        if bytes[i] == b'"' {
            in_string = true;
            i += 1;
            continue;
        }

        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn lean_ident_tokens(stripped: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in stripped.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '\'' {
            current.push(ch);
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn extract_lean_theorems(stripped: &str) -> Vec<String> {
    let tokens = lean_ident_tokens(stripped);
    let mut theorems = Vec::new();
    let mut i = 0;
    while i + 1 < tokens.len() {
        let is_exported_thm = tokens[i] == "theorem"
            || (tokens[i] == "lemma" && (i == 0 || tokens[i - 1] != "private"));
        if is_exported_thm {
            let name = &tokens[i + 1];
            if !name.is_empty()
                && (name.chars().next().unwrap().is_ascii_alphabetic() || name.starts_with('_'))
            {
                theorems.push(name.clone());
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    theorems
}

fn camel_to_snake(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 8);
    let chars: Vec<char> = name.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                let prev = chars[i - 1];
                if prev.is_ascii_lowercase() || prev.is_ascii_digit() {
                    out.push('_');
                }
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn strip_rust_comments(src: &str) -> String {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0;
    let mut block_depth = 0usize;
    let mut in_line_comment = false;
    let mut in_string = false;

    while i < len {
        if in_line_comment {
            if bytes[i] == b'\n' {
                in_line_comment = false;
                out.push('\n');
            }
            i += 1;
            continue;
        }
        if block_depth > 0 {
            if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                block_depth += 1;
                i += 2;
                continue;
            }
            if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                block_depth -= 1;
                i += 2;
                if block_depth == 0 {
                    out.push(' ');
                }
                continue;
            }
            if bytes[i] == b'\n' {
                out.push('\n');
            }
            i += 1;
            continue;
        }
        if in_string {
            if bytes[i] == b'\\' && i + 1 < len {
                out.push(' ');
                out.push(' ');
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                in_string = false;
                out.push('"');
            } else if bytes[i] == b'\n' {
                out.push('\n');
            } else {
                out.push(' ');
            }
            i += 1;
            continue;
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            in_line_comment = true;
            i += 2;
            continue;
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            block_depth = 1;
            i += 2;
            continue;
        }
        if bytes[i] == b'"' {
            in_string = true;
            out.push('"');
            i += 1;
            continue;
        }
        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

const BOUND_SYMBOLS: &[(&str, &[&str])] = &[
    ("erb_from_hz_zero", &["erb_from_hz"]),
    ("erb_from_hz_strict_mono", &["erb_from_hz"]),
    ("hz_from_erb_left_inverse", &["hz_from_erb", "erb_from_hz"]),
    ("erb_from_hz_right_inverse", &["erb_from_hz", "hz_from_erb"]),
    ("erb_scale_subadditive_nonneg", &["erb_from_hz"]),
    ("loudness_map_unit_bounds", &["loudness_map"]),
    (
        "filterbank_perfect_reconstruction",
        &["analyze_channel", "synthesize_channel", "shape_bands_time"],
    ),
    ("filterbank_energy_conservation", &["band_weights"]),
    (
        "filterbank_band_bounded",
        &["analyze_channel", "band_weights"],
    ),
    (
        "morphology_split_identity",
        &["analyze_channel", "synthesize_channel"],
    ),
    ("phase_step_bounded", &["integrate_phase"]),
    ("phase_accumulator_telescope", &["integrate_phase"]),
    (
        "phase_unit_circle_bounded",
        &["integrate_phase", "synthesize_tonal_layer"],
    ),
    (
        "onset_phase_alignment",
        &["integrate_phase", "synthesize_tonal_layer"],
    ),
    ("stretch_phase_continuity", &["synthesize_tonal_layer"]),
    ("warmth_zero_at_zero", &["asymmetric_warmth"]),
    ("warmth_strictly_bounded", &["asymmetric_warmth"]),
    ("warmth_strictly_mono", &["asymmetric_warmth"]),
    ("squeeze_bounded_gain", &["bucket_squeeze"]),
    ("fracture_passive_bound", &["stepped_fracture"]),
    ("coupled_layer_finite_bound", &["transient_duck_gain"]),
    ("transient_duck_envelope_bounded", &["transient_duck_gain"]),
    ("nearest_fracture_error_bound", &["nearest_fracture"]),
    ("audio_warmth_zero_at_zero", &["apply_audio_warmth"]),
    ("audio_warmth_bounded", &["apply_audio_warmth"]),
    ("envelope_lerp_mass_conserved", &["envelope_lerp"]),
    (
        "quantile_transport_mass_conserved",
        &["transport_distribution"],
    ),
    ("envelope_transport_constant_speed", &["quantile_displace"]),
    (
        "plomp_levelt_roughness_bounded",
        &["plomp_levelt_roughness"],
    ),
    ("sub_lock_preserves_fundamental", &["apply_sub_clean_lock"]),
];

fn extract_active_prop_fn_body<'a>(cleaned: &'a str, snake_name: &str) -> Option<&'a str> {
    let needle = format!("fn prop_{snake_name}");
    let mut search_from = 0usize;

    while let Some(rel_idx) = cleaned[search_from..].find(&needle) {
        let fn_start = search_from + rel_idx;
        let after_idx = fn_start + needle.len();
        search_from = after_idx;

        let boundary_before = fn_start == 0
            || !cleaned[..fn_start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        let boundary_after = cleaned[after_idx..]
            .chars()
            .next()
            .is_some_and(|c| c == '(' || c.is_ascii_whitespace());
        if !boundary_before || !boundary_after {
            continue;
        }

        // Walk backwards across consecutive `#[...]` attributes immediately preceding `fn`.
        let mut cursor = fn_start;
        let mut has_test_attr = false;
        let mut has_ignore_attr = false;

        loop {
            let trimmed = cleaned[..cursor].trim_end();
            if !trimmed.ends_with(']') {
                break;
            }
            let Some(open_bracket) = trimmed.rfind('[') else {
                break;
            };
            if !trimmed[..open_bracket].ends_with('#') {
                break;
            }
            let hash_idx = open_bracket - 1;
            let attr_inner: String = trimmed[open_bracket + 1..trimmed.len() - 1]
                .chars()
                .filter(|c| !c.is_ascii_whitespace())
                .collect();
            if attr_inner == "test" {
                has_test_attr = true;
            }
            if attr_inner == "ignore" || attr_inner.starts_with("ignore=") {
                has_ignore_attr = true;
            }
            cursor = hash_idx;
        }

        if has_test_attr && !has_ignore_attr {
            let mut paren_depth = 0usize;
            let mut body_open = None;
            for (rel_b, b) in cleaned[after_idx..].bytes().enumerate() {
                match b {
                    b'(' => paren_depth += 1,
                    b')' => paren_depth = paren_depth.saturating_sub(1),
                    b'{' if paren_depth == 0 => {
                        body_open = Some(after_idx + rel_b);
                        break;
                    }
                    _ => {}
                }
            }
            let open_idx = body_open?;
            let mut brace_depth = 0usize;
            for (rel_b, b) in cleaned[open_idx..].bytes().enumerate() {
                match b {
                    b'{' => brace_depth += 1,
                    b'}' => {
                        brace_depth -= 1;
                        if brace_depth == 0 {
                            return Some(&cleaned[open_idx..=open_idx + rel_b]);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    None
}

#[test]
fn lean_rust_1to1_theorem_coverage() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let proofs_root = repo_root.join("proofs");
    let in_workspace = repo_root.join("Cargo.toml").exists() || repo_root.join(".git").exists();
    if !proofs_root.join("SacredWaves.lean").exists() {
        if in_workspace {
            panic!(
                "Missing {} inside workspace; Lean-to-Rust theorem coverage gate failed",
                proofs_root.join("SacredWaves.lean").display()
            );
        }
        return;
    }
    let proofs_dir = proofs_root.join("SacredWaves");
    let modules = discover_lean_modules(&proofs_root);
    let gate_src = include_str!("theorem_gate.rs");
    let cleaned_gate = strip_rust_comments(gate_src);

    let mut total_theorems = 0usize;
    let mut missing_props = Vec::new();
    let mut missing_bindings = Vec::new();
    let mut forbidden_tokens = Vec::new();
    let mut empty_modules = Vec::new();

    for module in &modules {
        let path = proofs_dir.join(module);
        let raw = fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("failed to read Lean module {}: {e}", path.display()));
        let stripped = strip_lean_comments_and_strings(&raw);
        let tokens = lean_ident_tokens(&stripped);

        for tok in &tokens {
            if tok == "sorry" || tok == "sorryAx" || tok == "axiom" {
                forbidden_tokens.push(format!("{module}: found `{tok}`"));
            }
        }

        let theorems = extract_lean_theorems(&stripped);
        if theorems.is_empty() {
            empty_modules.push(module.clone());
        }

        for thm in theorems {
            total_theorems += 1;
            let snake = camel_to_snake(&thm);
            let Some(body) = extract_active_prop_fn_body(&cleaned_gate, &snake) else {
                missing_props.push(format!("{module}::{thm} -> prop_{snake}"));
                continue;
            };
            let Some((_, expected_syms)) = BOUND_SYMBOLS.iter().find(|&&(k, _)| k == snake) else {
                missing_bindings.push(format!(
                    "{module}::{thm} (prop_{snake}) missing from BOUND_SYMBOLS"
                ));
                continue;
            };
            for &sym in *expected_syms {
                if !body.contains(sym) {
                    missing_bindings
                        .push(format!("prop_{snake} does not invoke bound symbol `{sym}`"));
                }
            }
        }
    }

    assert!(
        forbidden_tokens.is_empty(),
        "Lean proofs contain sorry or custom axiom declarations:\n{}",
        forbidden_tokens.join("\n")
    );
    assert!(
        empty_modules.is_empty(),
        "Lean proof modules have zero theorems: {:?}",
        empty_modules
    );
    assert!(
        total_theorems >= 30,
        "Expected at least 30 Lean theorems across SacredWaves/*.lean, found {total_theorems}"
    );
    assert!(
        missing_props.is_empty(),
        "Lean theorems missing active 1-to-1 #[test] proptest in theorem_gate.rs:\n{}",
        missing_props.join("\n")
    );
    assert!(
        missing_bindings.is_empty(),
        "Lean-to-Rust BOUND_SYMBOLS verification failures:\n{}",
        missing_bindings.join("\n")
    );
}

fn make_synthetic_anatomy(
    sample_rate: u32,
    total_samples: usize,
    tracks: Vec<PartialTrack>,
) -> SoundAnatomy {
    let grid = CosineEarFilterbank::new(sample_rate, 2048, 512, 48)
        .grid()
        .clone();
    let num_frames = (total_samples / grid.hop_size).max(1);
    let orig_band_envelopes = vec![vec![vec![0.0; num_frames]; grid.num_bands]];
    let band_envelopes = orig_band_envelopes.clone();
    let raw_residual = vec![vec![0.0; total_samples]];
    SoundAnatomy {
        sample_rate,
        num_channels: 1,
        total_samples,
        grid,
        tonal: TonalLayer { tracks },
        transients: TransientLayer { events: Vec::new() },
        dust: DustLayer {
            num_frames,
            orig_band_envelopes,
            band_envelopes,
            raw_residual,
        },
        tonal_warmth: LayerWarmthState::default(),
        transient_warmth: LayerWarmthState::default(),
        dust_warmth: LayerWarmthState::default(),
    }
}

fn normalize_dist(raw: &[f64]) -> Vec<f64> {
    let sum: f64 = raw.iter().sum();
    if sum <= 0.0 {
        let val = 1.0 / raw.len() as f64;
        vec![val; raw.len()]
    } else {
        raw.iter().map(|&v| v / sum).collect()
    }
}

fn rms(samples: &[f64]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples.iter().map(|x| x * x).sum();
    (sum_sq / samples.len() as f64).sqrt()
}

fn db(ratio: f64) -> f64 {
    20.0 * ratio.max(1e-15).log10()
}

// ============================================================================
// 1-to-1 Proptest Bindings: PerceptualScale.lean (6 theorems)
// ============================================================================

proptest! {
    #[test]
    fn prop_erb_from_hz_zero(neg_hz in -5000.0_f64..=0.0_f64) {
        prop_assert_eq!(erb_from_hz(0.0), 0.0);
        prop_assert_eq!(erb_from_hz(neg_hz), 0.0);
    }

    #[test]
    fn prop_erb_from_hz_strict_mono(
        f1 in 0.0_f64..20_000.0_f64,
        delta in 1e-4_f64..5_000.0_f64,
    ) {
        let f2 = f1 + delta;
        prop_assert!(erb_from_hz(f1) < erb_from_hz(f2));
    }

    #[test]
    fn prop_hz_from_erb_left_inverse(f in 0.0_f64..24_000.0_f64) {
        let roundtrip = hz_from_erb(erb_from_hz(f));
        let tol = 1e-9 * (1.0 + f);
        prop_assert!((roundtrip - f).abs() < tol, "f={f}, roundtrip={roundtrip}");
    }

    #[test]
    fn prop_erb_from_hz_right_inverse(e in 0.0_f64..45.0_f64) {
        let roundtrip = erb_from_hz(hz_from_erb(e));
        let tol = 1e-11 * (1.0 + e);
        prop_assert!((roundtrip - e).abs() < tol, "e={e}, roundtrip={roundtrip}");
    }

    #[test]
    fn prop_erb_scale_subadditive_nonneg(
        f1 in 0.0_f64..15_000.0_f64,
        f2 in 0.0_f64..15_000.0_f64,
    ) {
        let lhs = erb_from_hz(f1 + f2);
        let rhs = erb_from_hz(f1) + erb_from_hz(f2);
        prop_assert!(lhs <= rhs + 1e-12, "lhs={lhs}, rhs={rhs}");
    }

    #[test]
    fn prop_loudness_map_unit_bounds(
        mu in 1e-3_f64..1000.0_f64,
        x1 in 0.0_f64..1.0_f64,
        x2 in 0.0_f64..1.0_f64,
    ) {
        let (a, b) = if x1 <= x2 { (x1, x2) } else { (x2, x1) };
        let la = loudness_map(mu, a);
        let lb = loudness_map(mu, b);
        prop_assert!((-1e-12..=1.0 + 1e-12).contains(&la), "la={la}");
        prop_assert!((-1e-12..=1.0 + 1e-12).contains(&lb), "lb={lb}");
        prop_assert!(la <= lb + 1e-12, "la={la} > lb={lb}");
    }
}

// ============================================================================
// 1-to-1 Proptest Bindings: Filterbank.lean (4 theorems)
// ============================================================================

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_filterbank_perfect_reconstruction(
        pcm in prop::collection::vec(-1.0_f64..1.0_f64, 4096),
    ) {
        let fb = shared_filterbank();
        let grid = fb.grid();
        prop_assert_eq!(grid.band_weights.len(), grid.num_bands);
        let num_bins = grid.band_weights[0].len();
        let mut w_sums = vec![0.0_f64; num_bins];
        for (b, band_w) in grid.band_weights.iter().enumerate() {
            for (k, (&w, sum)) in band_w.iter().zip(w_sums.iter_mut()).enumerate() {
                prop_assert!(w >= -1e-12, "negative weight {w} at ({b},{k})");
                *sum += w;
            }
        }
        for (k, &w_sum) in w_sums.iter().enumerate() {
            prop_assert!((w_sum - 1.0).abs() < 1e-9, "bin {k} weight sum = {w_sum}");
        }

        let subbands = fb.analyze_channel(&pcm);
        prop_assert_eq!(subbands.len(), grid.num_bands);
        let recon = fb.synthesize_channel(&subbands, pcm.len());
        prop_assert_eq!(recon.len(), pcm.len());

        let diff: Vec<f64> = pcm.iter().zip(&recon).map(|(a, b)| a - b).collect();
        let sig_rms = rms(&pcm);
        if sig_rms > 1e-6 {
            let null_db = db(rms(&diff) / sig_rms);
            prop_assert!(null_db < -90.0, "filterbank null residual {null_db:.2} dB >= -90 dB");
        }

        let num_frames = pcm.len() / grid.hop_size + 8;
        let unit_gains = vec![vec![1.0; num_frames]; grid.num_bands];
        let shaped = fb.shape_bands_time(&pcm, &unit_gains);
        prop_assert_eq!(shaped.len(), pcm.len());
        let shape_diff: Vec<f64> = pcm.iter().zip(&shaped).map(|(a, b)| a - b).collect();
        if sig_rms > 1e-6 {
            let null_db = db(rms(&shape_diff) / sig_rms);
            prop_assert!(null_db < -90.0, "shape_bands_time identity null {null_db:.2} dB >= -90 dB");
        }
    }

    #[test]
    fn prop_filterbank_energy_conservation(
        bin_energies in prop::collection::vec(0.0_f64..10.0_f64, 1025),
    ) {
        let fb = shared_filterbank();
        let weights = &fb.grid().band_weights;
        let num_bins = weights[0].len().min(bin_energies.len());
        let rhs: f64 = bin_energies[..num_bins].iter().sum();
        let mut lhs = 0.0;
        for band in weights {
            for (&w, &e) in band.iter().zip(&bin_energies[..num_bins]) {
                lhs += w * e;
            }
        }
        prop_assert!((lhs - rhs).abs() <= 1e-9 * (1.0 + rhs), "lhs={lhs}, rhs={rhs}");
    }

    #[test]
    fn prop_filterbank_band_bounded(
        pcm in prop::collection::vec(-1.0_f64..1.0_f64, 4096),
        bin_energies in prop::collection::vec(0.0_f64..10.0_f64, 1025),
    ) {
        let fb = shared_filterbank();
        let weights = &fb.grid().band_weights;
        let num_bins = weights[0].len().min(bin_energies.len());
        let total_e: f64 = bin_energies[..num_bins].iter().sum();
        for (b, band_w) in weights.iter().enumerate() {
            let band_e: f64 = band_w
                .iter()
                .zip(&bin_energies[..num_bins])
                .map(|(&w, &e)| w * w * e)
                .sum();
            prop_assert!(band_e <= total_e + 1e-9 * (1.0 + total_e), "band {b} exceeded total energy");
        }

        let subbands = fb.analyze_channel(&pcm);
        let pcm_e: f64 = pcm.iter().map(|x| x * x).sum();
        for (b, sub) in subbands.iter().enumerate() {
            let sub_e: f64 = sub.iter().map(|x| x * x).sum();
            prop_assert!(sub_e <= pcm_e + 1e-6 * (1.0 + pcm_e), "subband {b} energy {sub_e} > {pcm_e}");
        }
    }

    #[test]
    fn prop_morphology_split_identity(
        pcm in prop::collection::vec(-1.0_f64..1.0_f64, 4096),
        alpha_t in 0.0_f64..1.0_f64,
        alpha_h_raw in 0.0_f64..1.0_f64,
    ) {
        let alpha_h = (1.0 - alpha_t) * alpha_h_raw;
        let alpha_d = (1.0 - alpha_t - alpha_h).max(0.0);
        let fb = shared_filterbank();
        let subbands = fb.analyze_channel(&pcm);

        let t_sub: Vec<Vec<f64>> = subbands.iter().map(|b| b.iter().map(|x| alpha_t * x).collect()).collect();
        let h_sub: Vec<Vec<f64>> = subbands.iter().map(|b| b.iter().map(|x| alpha_h * x).collect()).collect();
        let d_sub: Vec<Vec<f64>> = subbands.iter().map(|b| b.iter().map(|x| alpha_d * x).collect()).collect();

        let y_t = fb.synthesize_channel(&t_sub, pcm.len());
        let y_h = fb.synthesize_channel(&h_sub, pcm.len());
        let y_d = fb.synthesize_channel(&d_sub, pcm.len());

        let sig_rms = rms(&pcm);
        let sum_diff: Vec<f64> = pcm
            .iter()
            .zip(&y_t)
            .zip(&y_h)
            .zip(&y_d)
            .map(|(((&p, &t), &h), &d)| p - (t + h + d))
            .collect();
        if sig_rms > 1e-6 {
            let null_db = db(rms(&sum_diff) / sig_rms);
            prop_assert!(null_db < -90.0, "morphology split rebuild null {null_db:.2} dB >= -90 dB");
        }
    }
}

// ============================================================================
// 1-to-1 Proptest Bindings: PhaseCoherence.lean (5 theorems)
// ============================================================================

proptest! {
    #[test]
    fn prop_phase_step_bounded(
        phase in -100.0_f64..100.0_f64,
        freq in 20.0_f64..20_000.0_f64,
        sr in prop_oneof![Just(44_100.0), Just(48_000.0), Just(96_000.0)],
    ) {
        let next = integrate_phase(phase, freq, sr);
        let dt = 1.0 / sr;
        let omega = 2.0 * PI * freq;
        prop_assert!((next - phase).abs() <= dt * omega.abs() + 1e-12);
    }

    #[test]
    fn prop_phase_accumulator_telescope(
        phi0 in -10.0_f64..10.0_f64,
        freqs in prop::collection::vec(20.0_f64..10_000.0_f64, 1..64),
        sr in prop_oneof![Just(44_100.0), Just(48_000.0)],
    ) {
        let mut phi = phi0;
        let mut expected_delta = 0.0;
        for &f in &freqs {
            phi = integrate_phase(phi, f, sr);
            expected_delta += (1.0 / sr) * (2.0 * PI * f);
        }
        let tol = 1e-10 * (1.0 + freqs.len() as f64);
        prop_assert!(((phi - phi0) - expected_delta).abs() < tol);
    }

    #[test]
    fn prop_phase_unit_circle_bounded(
        phi0 in -PI..PI,
        freq in 40.0_f64..8_000.0_f64,
        steps in 1usize..64,
    ) {
        let sr = 48_000.0;
        let mut phi = phi0;
        for _ in 0..steps {
            phi = integrate_phase(phi, freq, sr);
            let c = phi.cos();
            let s = phi.sin();
            prop_assert!(c.abs() <= 1.0 + 1e-15);
            prop_assert!((c * c + s * s - 1.0).abs() < 1e-12);
        }

        let grid = shared_filterbank().grid();
        let erb = erb_from_hz(freq);
        let points: Vec<PartialPoint> = (0..6)
            .map(|frame| PartialPoint {
                frame,
                erb_smooth: erb,
                erb_drift: 0.0,
                amp_smooth: 1.0,
                amp_drift: 0.0,
                inst_phase: integrate_phase(phi0, freq, sr / grid.hop_size as f64 * frame as f64),
            })
            .collect();
        let tonal = TonalLayer {
            tracks: vec![PartialTrack {
                id: 1,
                channel: 0,
                onset_frame: 0,
                onset_phase: phi0,
                points,
            }],
        };
        let out = synthesize_tonal_layer(&tonal, grid, 6 * grid.hop_size, 1, 1.0, LayerWarmthState::default());
        for &sample in &out[0] {
            prop_assert!(sample.is_finite() && sample.abs() <= 1.0 + 1e-5, "sample={sample}");
        }
    }

    #[test]
    fn prop_onset_phase_alignment(
        onset_phase in -PI..PI,
        freq in 120.0_f64..2_000.0_f64,
        onset_frame in 0usize..3,
    ) {
        // Zero frequency step preserves exact onset phase anchor.
        prop_assert_eq!(integrate_phase(onset_phase, 0.0, 48_000.0), onset_phase);

        let grid = shared_filterbank().grid();
        let erb = erb_from_hz(freq);
        let make_tonal = |phase: f64| TonalLayer {
            tracks: vec![PartialTrack {
                id: 1,
                channel: 0,
                onset_frame,
                onset_phase: phase,
                points: (onset_frame..onset_frame + 6)
                    .map(|frame| PartialPoint {
                        frame,
                        erb_smooth: erb,
                        erb_drift: 0.0,
                        amp_smooth: 0.8,
                        amp_drift: 0.0,
                        inst_phase: phase,
                    })
                    .collect(),
            }],
        };
        let total_samples = (onset_frame + 6) * grid.hop_size;
        let y_pos = synthesize_tonal_layer(&make_tonal(onset_phase), grid, total_samples, 1, 1.0, LayerWarmthState::default());
        let y_inv = synthesize_tonal_layer(&make_tonal(onset_phase + PI), grid, total_samples, 1, 1.0, LayerWarmthState::default());

        let onset_sample = onset_frame * grid.hop_size;
        for &s in &y_pos[0][..onset_sample] {
            prop_assert!(s.abs() < 1e-12, "non-zero sample {s} before onset_frame");
        }
        let max_sum: f64 = y_pos[0]
            .iter()
            .zip(&y_inv[0])
            .map(|(a, b)| (a + b).abs())
            .fold(0.0, f64::max);
        prop_assert!(max_sum < 1e-9, "onset phase inversion did not cancel: max_sum={max_sum}");
        let active_rms = rms(&y_pos[0][onset_sample..]);
        prop_assert!(active_rms > 0.1, "active tonal region unexpectedly silent: {active_rms}");

        // Verify phase continuity past the 5 ms Hann fade-in window (`fade_samples`).
        let sr = grid.sample_rate as f64;
        let track_len = total_samples - onset_sample;
        let fade_samples = ((0.005 * sr).round() as usize).min(track_len / 2);
        let inner_start = onset_sample + fade_samples + 1;
        let inner_end = total_samples.saturating_sub(fade_samples + 1);
        if inner_end > inner_start + 2 {
            let omega = 2.0 * PI * freq / sr;
            let analytic_d2 = 0.8 * (2.0 * (omega * 0.5).sin()).powi(2);
            let y = &y_pos[0];
            for (offset, w) in y[inner_start - 1..=inner_end].windows(3).enumerate() {
                let n = inner_start + offset;
                let d2 = (w[2] - 2.0 * w[1] + w[0]).abs();
                prop_assert!(
                    d2 <= analytic_d2 + 1e-3,
                    "phase discontinuity after fade_samples={fade_samples} at n={n}: d2={d2}, analytic={analytic_d2}"
                );
            }
        }
    }

    #[test]
    fn prop_stretch_phase_continuity(
        freq in 120.0_f64..1_800.0_f64,
        stretch in prop_oneof![0.55_f64..0.95_f64, 1.05_f64..2.4_f64],
    ) {
        let grid = shared_filterbank().grid();
        let erb = erb_from_hz(freq);
        let num_frames = 12usize;
        let tonal = TonalLayer {
            tracks: vec![PartialTrack {
                id: 1,
                channel: 0,
                onset_frame: 0,
                onset_phase: 0.3,
                points: (0..num_frames)
                    .map(|frame| PartialPoint {
                        frame,
                        erb_smooth: erb,
                        erb_drift: 0.0,
                        amp_smooth: 1.0,
                        amp_drift: 0.0,
                        inst_phase: 0.3,
                    })
                    .collect(),
            }],
        };
        let total_samples = ((num_frames * grid.hop_size) as f64 * stretch).round() as usize;
        let out = synthesize_tonal_layer(&tonal, grid, total_samples, 1, stretch, LayerWarmthState::default());
        let y = &out[0];
        let margin = grid.hop_size;
        prop_assume!(y.len() > 2 * margin + 4);

        let omega = 2.0 * PI * freq / grid.sample_rate as f64;
        let analytic_d2 = (2.0 * (omega * 0.5).sin()).powi(2);
        let mut max_d2 = 0.0_f64;
        for w in y[margin..y.len() - margin].windows(3) {
            let d2 = (w[2] - 2.0 * w[1] + w[0]).abs();
            max_d2 = max_d2.max(d2);
        }
        prop_assert!(
            max_d2 <= analytic_d2 + 0.025,
            "frame-boundary click detected under stretch={stretch}: max_d2={max_d2}, analytic={analytic_d2}"
        );
    }
}

// ============================================================================
// 1-to-1 Proptest Bindings: NonlinearBounds.lean (10 theorems)
// ============================================================================

proptest! {
    #[test]
    fn prop_warmth_zero_at_zero(
        drive in 0.0_f64..20.0_f64,
        asymmetry in -1.0_f64..1.0_f64,
    ) {
        prop_assert!(asymmetric_warmth(drive, asymmetry, 0.0).abs() < 1e-15);
    }

    #[test]
    fn prop_warmth_strictly_bounded(
        drive in 1e-3_f64..3.0_f64,
        asymmetry in -1.0_f64..1.0_f64,
        x in -4.0_f64..4.0_f64,
        high_drive in 1e-3_f64..20.0_f64,
        wide_x in -10.0_f64..10.0_f64,
    ) {
        let y_strict = asymmetric_warmth(drive, asymmetry, x);
        prop_assert!(y_strict.is_finite() && y_strict.abs() < 1.0, "y_strict={y_strict}");

        let y_wide = asymmetric_warmth(high_drive, asymmetry, wide_x);
        prop_assert!(y_wide.is_finite() && y_wide.abs() <= 1.0, "y_wide={y_wide}");
    }

    #[test]
    fn prop_warmth_strictly_mono(
        drive in 1e-3_f64..3.0_f64,
        asymmetry in -1.0_f64..1.0_f64,
        x1 in -3.0_f64..3.0_f64,
        delta in 1e-4_f64..2.0_f64,
    ) {
        let x2 = x1 + delta;
        prop_assert!(asymmetric_warmth(drive, asymmetry, x1) < asymmetric_warmth(drive, asymmetry, x2));
    }

    #[test]
    fn prop_squeeze_bounded_gain(
        threshold in 1e-4_f64..2.0_f64,
        ratio in 1.0_f64..16.0_f64,
        makeup in 0.0_f64..3.0_f64,
        x in -10.0_f64..10.0_f64,
    ) {
        let y = bucket_squeeze(threshold, ratio, makeup, x);
        prop_assert!(y.is_finite());
        prop_assert!(y.abs() <= makeup * x.abs() + 1e-12, "y={y}, bound={}", makeup * x.abs());
    }

    #[test]
    fn prop_fracture_passive_bound(
        step in 1e-4_f64..2.0_f64,
        x in -10.0_f64..10.0_f64,
    ) {
        let q = stepped_fracture(step, x);
        prop_assert!(q.is_finite());
        prop_assert!(q.abs() <= x.abs() + 1e-12, "q={q}, x={x}");
        prop_assert!((q - x).abs() <= step + 1e-12, "|q-x|={}, step={step}", (q - x).abs());
    }

    #[test]
    fn prop_coupled_layer_finite_bound(
        duck in 0.0_f64..1.0_f64,
        envelope in 0.0_f64..1.0_f64,
        x in -10.0_f64..10.0_f64,
    ) {
        let gain = transient_duck_gain(duck, envelope);
        prop_assert!(
            ((0.15 - 1e-12)..=(1.0 + 1e-12)).contains(&gain),
            "gain={gain}"
        );
        prop_assert!((gain * x).is_finite() && (gain * x).abs() <= x.abs() + 1e-12);
    }

    #[test]
    fn prop_transient_duck_envelope_bounded(
        d in 0.0_f64..=1.0_f64,
        e in 0.0_f64..=1.0_f64,
    ) {
        let env = transient_duck_gain(d, e);
        let expected = (1.0 - 0.85 * d * e).max(0.15);
        prop_assert!(env.is_finite());
        prop_assert!(
            ((0.15 - 1e-12)..=(1.0 + 1e-12)).contains(&env),
            "envelope {env} out of [0.15, 1.0]"
        );
        prop_assert!(
            (env - expected).abs() < 1e-12,
            "env={env}, expected={expected}"
        );
    }

    #[test]
    fn prop_nearest_fracture_error_bound(
        step in 1e-4_f64..2.0_f64,
        x in -10.0_f64..10.0_f64,
    ) {
        let q = nearest_fracture(step, x);
        prop_assert!(q.is_finite());
        let err = (q - x).abs();
        let bound = step * 0.5 + 1e-12;
        prop_assert!(
            err <= bound,
            "nearest_fracture({step}, {x}) = {q}: |q - x| = {err} > {bound}"
        );
    }

    #[test]
    fn prop_audio_warmth_zero_at_zero(
        drive in 0.0_f64..20.0_f64,
        asymmetry in -1.0_f64..1.0_f64,
    ) {
        prop_assert!(apply_audio_warmth(drive, asymmetry, 0.0).abs() < 1e-15);
    }

    #[test]
    fn prop_audio_warmth_bounded(
        drive in 1e-3_f64..3.0_f64,
        asymmetry in -1.0_f64..1.0_f64,
        x in -4.0_f64..4.0_f64,
        high_drive in 1e-3_f64..20.0_f64,
        wide_x in -10.0_f64..10.0_f64,
    ) {
        let y_strict = apply_audio_warmth(drive, asymmetry, x);
        prop_assert!(y_strict.is_finite() && y_strict.abs() < 1.0, "y_strict={y_strict}");

        let y_wide = apply_audio_warmth(high_drive, asymmetry, wide_x);
        prop_assert!(y_wide.is_finite() && y_wide.abs() <= 1.0, "y_wide={y_wide}");
    }
}

// ============================================================================
// 1-to-1 Proptest Bindings: EnvelopeTransport.lean (5 theorems)
// ============================================================================

proptest! {
    #[test]
    fn prop_envelope_lerp_mass_conserved(
        va in prop::collection::vec(0.01_f64..10.0_f64, 4..48),
        vb_raw in prop::collection::vec(0.01_f64..10.0_f64, 4..48),
        t in 0.0_f64..1.0_f64,
    ) {
        let n = va.len().min(vb_raw.len());
        let a = normalize_dist(&va[..n]);
        let b = normalize_dist(&vb_raw[..n]);
        let out = envelope_lerp(&a, &b, t);
        prop_assert_eq!(out.len(), n);
        for &v in &out {
            prop_assert!(v >= -1e-12 && v.is_finite(), "negative/non-finite mass {v}");
        }
        let sum: f64 = out.iter().sum();
        prop_assert!((sum - 1.0).abs() < 1e-9, "mass not conserved: sum={sum}");
    }

    #[test]
    fn prop_quantile_transport_mass_conserved(
        va in prop::collection::vec(0.01_f64..10.0_f64, 4..48),
        vb_raw in prop::collection::vec(0.01_f64..10.0_f64, 4..48),
        t in 0.0_f64..1.0_f64,
    ) {
        let n = va.len().min(vb_raw.len());
        let a = normalize_dist(&va[..n]);
        let b = normalize_dist(&vb_raw[..n]);
        let out = transport_distribution(&a, &b, t);
        prop_assert_eq!(out.len(), n);
        for &v in &out {
            prop_assert!(v >= -1e-12 && v.is_finite(), "negative/non-finite transported mass {v}");
        }
        let sum: f64 = out.iter().sum();
        prop_assert!((sum - 1.0).abs() < 1e-9, "transported mass not conserved: sum={sum}");
    }

    #[test]
    fn prop_envelope_transport_constant_speed(
        da in prop::collection::vec(0.0_f64..1.0_f64, 4..32),
        db_raw in prop::collection::vec(0.0_f64..1.0_f64, 4..32),
        t in 0.0_f64..1.0_f64,
    ) {
        let n = da.len().min(db_raw.len());
        let mut qa = Vec::with_capacity(n);
        let mut qb = Vec::with_capacity(n);
        let mut acc_a = 0.0;
        let mut acc_b = 0.0;
        for (&a_i, &b_i) in da.iter().zip(&db_raw).take(n) {
            acc_a += a_i;
            acc_b += b_i;
            qa.push(acc_a);
            qb.push(acc_b);
        }

        let qt = quantile_displace(&qa, &qb, t);
        prop_assert_eq!(qt.len(), n);
        let w1_full: f64 = qa.iter().zip(&qb).map(|(x, y)| (x - y).abs()).sum();
        let w1_t: f64 = qa.iter().zip(&qt).map(|(x, y)| (x - y).abs()).sum();
        let tol = 1e-9 * (1.0 + w1_full);
        prop_assert!(
            (w1_t - t * w1_full).abs() < tol,
            "w1_t={w1_t}, expected={}, w1_full={w1_full}",
            t * w1_full
        );
    }

    #[test]
    fn prop_plomp_levelt_roughness_bounded(delta_erb in -2.0_f64..10.0_f64) {
        prop_assert_eq!(plomp_levelt_roughness(0.0), 0.0);
        let r = plomp_levelt_roughness(delta_erb);
        prop_assert!((0.0..=1.0).contains(&r), "roughness {r} out of [0,1]");
        if delta_erb <= 0.0 {
            prop_assert_eq!(r, 0.0);
        }
    }

    #[test]
    fn prop_sub_lock_preserves_fundamental(
        f0 in 35.0_f64..90.0_f64,
        erb_drift in -0.25_f64..0.25_f64,
        amp_drift in -0.2_f64..0.2_f64,
        strength in 0.0_f64..1.0_f64,
    ) {
        let f0_erb = erb_from_hz(f0);
        let upper_erb = erb_from_hz(440.0);
        let points_sub: Vec<PartialPoint> = (0..8)
            .map(|frame| PartialPoint {
                frame,
                erb_smooth: f0_erb,
                erb_drift,
                amp_smooth: 0.9,
                amp_drift,
                inst_phase: 0.0,
            })
            .collect();
        let points_upper: Vec<PartialPoint> = (0..8)
            .map(|frame| PartialPoint {
                frame,
                erb_smooth: upper_erb,
                erb_drift: 0.08,
                amp_smooth: 0.5,
                amp_drift: 0.05,
                inst_phase: 0.0,
            })
            .collect();

        let mut anatomy = make_synthetic_anatomy(
            48_000,
            4096,
            vec![
                PartialTrack {
                    id: 1,
                    channel: 0,
                    onset_frame: 0,
                    onset_phase: 0.0,
                    points: points_sub,
                },
                PartialTrack {
                    id: 2,
                    channel: 0,
                    onset_frame: 0,
                    onset_phase: 0.0,
                    points: points_upper,
                },
            ],
        );

        apply_sub_clean_lock(&mut anatomy, 100.0, strength);

        for pt in &anatomy.tonal.tracks[0].points {
            prop_assert!(
                (pt.erb_smooth - f0_erb).abs() < 1e-12,
                "sub fundamental shifted: got {}, expected {}",
                pt.erb_smooth,
                f0_erb
            );
            prop_assert!(
                pt.erb_drift.abs() <= erb_drift.abs() * (1.0 - strength) + 1e-12,
                "sub erb_drift not attenuated: {} vs orig {} at strength {}",
                pt.erb_drift,
                erb_drift,
                strength
            );
            prop_assert!(
                pt.amp_drift.abs() <= amp_drift.abs() * (1.0 - strength) + 1e-12,
                "sub amp_drift not attenuated: {} vs orig {} at strength {}",
                pt.amp_drift,
                amp_drift,
                strength
            );
        }
    }
}

// ============================================================================
// Automated Runtime DSP Invariant Tests (DESIGN_SPEC.md)
// ============================================================================

fn build_composite_test_buffer(sample_rate: u32, duration_sec: f64) -> AudioBuffer {
    let n = (sample_rate as f64 * duration_sec) as usize;
    let mut ch0 = Vec::with_capacity(n);
    let mut seed: u64 = 0x5EED_CAFE_BABE_1234;
    for i in 0..n {
        let t = i as f64 / sample_rate as f64;
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let white = ((seed >> 33) as f64 / u32::MAX as f64) * 2.0 - 1.0;
        let tonal = 0.25 * (2.0 * PI * 220.0 * t).sin() + 0.15 * (2.0 * PI * 440.0 * t).sin();
        let dust = 0.03 * white;
        let mut s = tonal + dust;
        if i == n / 4 || i == (3 * n) / 4 {
            s += 0.55;
        } else if i + 1 == n / 4 || i == n / 4 + 1 || i + 1 == (3 * n) / 4 || i == (3 * n) / 4 + 1 {
            s += 0.25;
        }
        ch0.push(s.clamp(-0.98, 0.98));
    }
    AudioBuffer {
        sample_rate,
        channels: vec![ch0],
    }
}

#[test]
fn dsp_identity_rebuild_energy_and_null_bound() {
    let buf = build_composite_test_buffer(48_000, 1.0);
    let fb = shared_filterbank();
    let subbands = fb.analyze_channel(&buf.channels[0]);
    let fb_recon = fb.synthesize_channel(&subbands, buf.channels[0].len());
    let fb_diff: Vec<f64> = buf.channels[0]
        .iter()
        .zip(&fb_recon)
        .map(|(a, b)| a - b)
        .collect();
    let fb_null_db = db(rms(&fb_diff) / rms(&buf.channels[0]));
    assert!(
        fb_null_db < -90.0,
        "Filterbank-only null {fb_null_db:.2} dB >= -90 dB"
    );

    let decomposer = DefaultMorphologyDecomposer::new();
    let operator = UnifiedAnatomyOperator::new();
    let synth = PhaseCoherentSynthesizer::new();

    let anatomy = decomposer.decompose(&buf).expect("decompose composite");
    let out_anat = operator.apply(&anatomy, &SculptParams::default());
    let rebuilt = synth.synthesize(&out_anat, 1.0);

    assert_eq!(rebuilt.sample_rate, buf.sample_rate);
    assert_eq!(rebuilt.channels.len(), buf.channels.len());
    assert_eq!(rebuilt.channels[0].len(), buf.channels[0].len());

    let rms_in = rms(&buf.channels[0]);
    let rms_out = rms(&rebuilt.channels[0]);
    let energy_diff_db = db(rms_out / rms_in).abs();
    assert!(
        energy_diff_db <= 0.5,
        "Identity rebuild RMS drift {energy_diff_db:.3} dB exceeds ±0.5 dB"
    );

    let full_diff: Vec<f64> = buf.channels[0]
        .iter()
        .zip(&rebuilt.channels[0])
        .map(|(a, b)| a - b)
        .collect();
    let full_null_db = db(rms(&full_diff) / rms_in);
    assert!(
        full_null_db < -35.0,
        "Identity rebuild null {full_null_db:.2} dB >= -35 dB"
    );
}

#[test]
fn dsp_transient_crest_factor_preserved_under_stretch() {
    let sr = 48_000u32;
    let n = 48_000usize;
    let mut ch0: Vec<f64> = (0..n)
        .map(|i| 0.15 * (2.0 * PI * 220.0 * (i as f64 / sr as f64)).sin())
        .collect();
    let click_idx = 24_000usize;
    ch0[click_idx - 1] += 0.45;
    ch0[click_idx] += 0.90;
    ch0[click_idx + 1] += 0.45;

    let buf = AudioBuffer {
        sample_rate: sr,
        channels: vec![ch0],
    };
    let peak_in = buf.channels[0]
        .iter()
        .map(|x| x.abs())
        .fold(0.0_f64, f64::max);
    let crest_in_db = db(peak_in / rms(&buf.channels[0]));

    let anatomy = DefaultMorphologyDecomposer::new()
        .decompose(&buf)
        .expect("decompose transient+sine");
    let params = SculptParams {
        macros: MacroControls {
            time_stretch: 2.0,
            ..MacroControls::default()
        },
        ..SculptParams::default()
    };
    let sculpted = UnifiedAnatomyOperator::new().apply(&anatomy, &params);
    let out = PhaseCoherentSynthesizer::new().synthesize(&sculpted, 2.0);

    let peak_out = out.channels[0]
        .iter()
        .map(|x| x.abs())
        .fold(0.0_f64, f64::max);
    let crest_out_db = db(peak_out / rms(&out.channels[0]));

    assert!(
        (crest_out_db - crest_in_db).abs() <= 1.5,
        "Transient crest factor shifted beyond ±1.5 dB: in={crest_in_db:.2} dB, out={crest_out_db:.2} dB"
    );
}

#[test]
fn dsp_non_integer_stretch_phase_continuity() {
    let sr = 48_000u32;
    let n = 24_000usize;
    let freq = 440.0_f64;
    let ch0: Vec<f64> = (0..n)
        .map(|i| 0.6 * (2.0 * PI * freq * (i as f64 / sr as f64)).sin())
        .collect();
    let buf = AudioBuffer {
        sample_rate: sr,
        channels: vec![ch0],
    };
    let anatomy = DefaultMorphologyDecomposer::new()
        .decompose(&buf)
        .expect("decompose 440 Hz sine");
    let synth = PhaseCoherentSynthesizer::new();

    for &stretch in &[0.75_f64, 1.618_f64] {
        let out = synth.synthesize(&anatomy, stretch);
        let y = &out.channels[0];
        let margin = 2048usize;
        assert!(
            y.len() > 2 * margin + 4,
            "output too short for stretch {stretch}"
        );
        let interior = &y[margin..y.len() - margin];
        let peak = interior.iter().map(|x| x.abs()).fold(0.0_f64, f64::max);
        assert!(
            peak > 0.1,
            "stretched 440 Hz sine collapsed at stretch={stretch}"
        );

        let mut max_d2 = 0.0_f64;
        for w in interior.windows(3) {
            let d2 = (w[2] - 2.0 * w[1] + w[0]).abs();
            max_d2 = max_d2.max(d2);
        }
        assert!(
            max_d2 <= 0.03 * peak,
            "phase discontinuity click at stretch={stretch}: max_d2={max_d2:.5}, peak={peak:.5}"
        );
    }
}

#[test]
fn dsp_sub_clean_lock_preserves_sub_100hz() {
    let sr = 48_000u32;
    let n = 48_000usize;
    let ch0: Vec<f64> = (0..n)
        .map(|i| {
            let t = i as f64 / sr as f64;
            0.4 * (2.0 * PI * 55.0 * t).sin() + 0.4 * (2.0 * PI * 440.0 * t).sin()
        })
        .collect();
    let buf = AudioBuffer {
        sample_rate: sr,
        channels: vec![ch0],
    };

    let anatomy = DefaultMorphologyDecomposer::new()
        .decompose(&buf)
        .expect("decompose 55+440 Hz");
    let params = SculptParams {
        macros: MacroControls {
            sub_lock: 1.0,
            ..MacroControls::default()
        },
        psycho: PsychoParams {
            dissonance_gravity: 1.0,
            sub_clean_strength: 1.0,
            sub_clean_cutoff_hz: 100.0,
            ..PsychoParams::default()
        },
        ..SculptParams::default()
    };

    let sculpted = UnifiedAnatomyOperator::new().apply(&anatomy, &params);
    let out = PhaseCoherentSynthesizer::new().synthesize(&sculpted, 1.0);
    let y = &out.channels[0];
    let start = 4096usize;
    let end = y.len().saturating_sub(4096);
    let seg = &y[start..end];
    let m = seg.len();

    let mut best_freq = 55.0;
    let mut best_mag = -1.0_f64;
    let mut f = 45.0_f64;
    while f <= 65.0 {
        let mut re = 0.0;
        let mut im = 0.0;
        let omega = 2.0 * PI * f / sr as f64;
        for (i, &s) in seg.iter().enumerate() {
            let w = 0.5 * (1.0 - (2.0 * PI * i as f64 / (m - 1) as f64).cos());
            let phase = omega * i as f64;
            re += w * s * phase.cos();
            im -= w * s * phase.sin();
        }
        let mag = (re * re + im * im).sqrt() / m as f64;
        if mag > best_mag {
            best_mag = mag;
            best_freq = f;
        }
        f += 0.02;
    }

    assert!(
        best_mag > 0.02,
        "55 Hz sub energy unexpectedly missing: {best_mag}"
    );
    assert!(
        (best_freq - 55.0).abs() < 0.1,
        "55 Hz sub drifted under dissonance+sub_lock: peak={best_freq:.3} Hz"
    );
}

#[test]
fn dsp_extreme_physics_all_finite() {
    let buf = build_composite_test_buffer(48_000, 0.75);
    let anatomy = DefaultMorphologyDecomposer::new()
        .decompose(&buf)
        .expect("decompose for extreme physics");

    let params = SculptParams {
        extreme_physics: true,
        macros: MacroControls {
            pitch_shift_erb: 6.0,
            dispersion_stretch: 6.0,
            time_stretch: 2.5,
            tone_body_tilt: 1.0,
            micro_drift_scale: 3.0,
            hit_punch: 3.0,
            tonal_mix: 2.0,
            dust_mix: 2.5,
            blend_clash: 3.0,
            ..MacroControls::default()
        },
        nonlinear: NonlinearParams {
            squeeze_amount: 1.0,
            squeeze_ratio: 16.0,
            warmth_drive: 12.0,
            warmth_asymmetry: 1.0,
            fracture_steps: 1.0,
            transient_duck_tonal: 1.0,
            tonal_excite_dust: 1.0,
            ..NonlinearParams::default()
        },
        psycho: PsychoParams {
            dissonance_gravity: 3.0,
            roughness_boost: 2.0,
            missing_fundamental: 1.0,
            ..PsychoParams::default()
        },
        ..SculptParams::default()
    };

    let sculpted = UnifiedAnatomyOperator::new().apply(&anatomy, &params);
    let out = PhaseCoherentSynthesizer::new().synthesize(&sculpted, params.macros.time_stretch);

    assert!(!out.channels.is_empty());
    assert!(!out.channels[0].is_empty());
    for (ch_idx, ch) in out.channels.iter().enumerate() {
        for (i, &s) in ch.iter().enumerate() {
            assert!(
                s.is_finite(),
                "non-finite sample in extreme_physics at ch={ch_idx}, idx={i}: {s}"
            );
        }
    }
}

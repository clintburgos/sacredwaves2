# `sacredwaves2`

`sacredwaves2` decomposes isolated audio recordings (`.wav`/`.m4a`/`.flac` or built-in `demo:` stems) in human inner-ear ERB coordinates into a 3-morphology Intermediate Representation (`TonalLayer` + `TransientLayer` + `DustLayer`) and applies phase-coherent macro, nonlinear, psychoacoustic, and cross-grafting operators with zero neural weights, zero Griffin-Lim phase guessing, and zero deleted empirical residual grit.

## 30-Second Quickstart (Zero Audio Files or Lean Install Required)

Launch the local Web Workbench with 4 built-in stereo demo corners (`demo:corner1..4`):

```bash
cargo run --release -p sacredwaves_cli -- serve --open
```

Or install the CLI and render a 5-file instant showcase to `exports/demo_showcase/` in under 3 seconds:

```bash
cargo install --path crates/sacredwaves_cli
sacredwaves demo
```

Optional: set `SACREDWAVES_FIXTURES_DIR=/path/to/samples` to surface your own `.wav`/`.m4a`/`.flac` directory alongside the built-in `demo:corner1..4` fixtures in the Workbench and `torture-suite`.

## Plain-English Guide: 3 Morphologies & 4 Phases

Human hearing resolves pitch and loudness on a nonlinear **Equivalent Rectangular Bandwidth (ERB)** scale (tight Hz spacing in sub-bass, wide Hz spacing in treble) paired with logarithmic loudness perception. Operating directly in ERB space prevents linear-FFT bass smearing and keeps phase anchored to physical onsets.

### The 3 Physical Morphologies (`SoundAnatomy`)

1. **Body (`TonalLayer`)** — Time-varying inner-ear partial trajectories separating smooth pitch/amplitude contours from living micro-drift (`erb_drift`, `amp_drift`) with onset-locked instantaneous phase.
2. **Hits (`TransientLayer`)** — Localized impulse attacks anchored to exact peak sample timestamps so percussive snap stays sharp even under 8x tonal time stretching.
3. **Dust (`DustLayer`)** — All remaining non-tonal, non-impulsive micro-chaos factored into smooth ERB band envelopes multiplied by the preserved empirical residual excitation.

### Signal Flow & 4 Sculpting Phases

```text
PCM Audio ──▶ CosineEarFilterbank (48 ERB bands)
                  │
                  ├──▶ TransientSplit ──▶ TransientLayer (Hits)
                  ├──▶ TonalThreads   ──▶ TonalLayer (Body + Micro-Drift)
                  └──▶ DustBed        ──▶ DustLayer (Band Envelopes × Raw Grit)
                                                │
    ┌───────────────────────────────────────────┘
    ▼
[Phase 4: Chimera]   Optional Host × Donor optimal-transport body, drift, hits & dust graft
    │
    ▼
[Phase 1: Macros]    Pitch (ERB), Dispersion, Time Stretch, Tilt, Drift, Punch, Layer Mixes
    │
    ▼
[Phase 2: Nonlinear] Per-bucket Squeeze, Unity-Loudness Warmth, Fracture, Ducking & Shimmer
    │
    ▼
[Phase 3: Psycho]    Plomp–Levelt Roughness, Blend/Clash Gravity, Sub-Bass Lock, Missing Fund.
    │
    ▼
LayerMask + Output Trim / Soft Ceiling ──▶ PhaseCoherentSynthesizer ──▶ 16/24/32-bit WAV
```

## CLI Commands & Flags

All single-file and chimera commands accept disk audio paths or built-in virtual URIs (`demo:corner1_percussive`, `demo:corner2_polyphonic`, `demo:corner3_microtexture`, `demo:corner4_subbass`, or short aliases `demo:corner1`..`demo:corner4`).

```bash
# Built-in quickstart & discovery
sacredwaves --version
sacredwaves presets [--json]
sacredwaves demo [--out exports/demo_showcase] [--bit-depth 16|24|32] [--json]
sacredwaves help <subcommand>

# Inspect 3-morphology IR telemetry and macro profile
sacredwaves analyze <input> [--max-seconds <f64>] [--json]

# Sculpt a single sound (Phase 1-3 + patch I/O + stem export)
sacredwaves sculpt <input> -o <output.wav> \
  [--preset <slug_or_name>] [--params-json <file.json|->] [--write-patch <file.json>] \
  [--mutate <0..1> [--seed <u64>]] [--export-stems <dir>] \
  [--bit-depth 16|24|32] [--max-seconds <f64>] [--extreme] [--json] [-q|--quiet]

# Cross-graft Donor morphology onto Host audio (Phase 4 + Phase 1-3 overrides)
sacredwaves chimera <host> <donor> -o <output.wav> \
  [--recipe <slug_or_name>] [--preset <slug_or_name>] [--params-json <file.json|->] \
  [--align loop|stretch|trim] [--body <0..1>] [--drift <0..1>] [--transients <0..1>] [--dust <0..1>] \
  [--write-patch <file.json>] [--mutate <0..1> [--seed <u64>]] [--export-stems <dir>] \
  [--bit-depth 16|24|32] [--max-seconds <f64>] [--extreme] [--json] [-q|--quiet]

# Export isolated Body, Hits, and Dust WAV stems at unity
sacredwaves stems <input> --out-dir <dir> [--bit-depth 16|24|32] [--max-seconds <f64>] [--json]

# 4-corner verification suite (uses $SACREDWAVES_FIXTURES_DIR or built-in demo:corner1..4)
sacredwaves torture-suite [--out exports/torture_suite] [--fixtures-dir <dir>] [--synthetic] [--bit-depth 24|32] [--max-seconds 12.0]

# Local zero-framework Web Workbench (default http://127.0.0.1:7878)
sacredwaves serve [--port 7878] [--exports exports] [--open]
```

**Sculpting & Output Flags (`sculpt` and `chimera`):**

| Group | Flags |
| :--- | :--- |
| **Phase 1 Macros** | `--pitch-erb`, `--dispersion`, `--time-stretch`, `--tone-tilt`, `--drift` *(on `sculpt`; `--drift` is donor drift on `chimera`)*, `--micro-drift`, `--punch`, `--tonal-mix`, `--dust-mix`, `--sub-lock`, `--blend-clash` |
| **Phase 2 Nonlinear** | `--squeeze`, `--squeeze-ratio`, `--warmth`, `--asymmetry`, `--fracture`, `--duck`, `--shimmer`, `--tonal-nl`, `--transient-nl`, `--preserve-transients`, `--dust-nl`, `--duck-dust` |
| **Phase 3 Psycho** | `--dissonance`, `--roughness`, `--sub-clean`, `--sub-clean-cutoff`, `--missing-fund` |
| **Output & Trim** | `--output-gain-db`, `--bypass-ceiling`, `--max-seconds 0` *(untrimmed full clip)* |

Parameter precedence in `sculpt` and `chimera`: `SculptParams::default()` -> `--recipe` (`chimera`) -> `--preset` -> `--params-json` -> explicit CLI flags -> `--mutate`.

## HTTP Workbench API Endpoints

`sacredwaves serve` exposes a local HTTP/1.1 API (`127.0.0.1:<port>`, 50 MB upload cap, 120s socket timeout):

| Endpoint | Purpose |
| :--- | :--- |
| `HEAD /`, `GET /`, `GET /favicon.ico` | Serves the zero-framework workbench HTML/CSS/JS UI and embedded SVG icon. |
| `GET /api/fixtures` | Lists `demo:corner1..4`, optional `$SACREDWAVES_FIXTURES_DIR` files, and `exports/` WAVs sorted newest-first. |
| `GET /api/presets` | Returns all 12 built-in presets, 5 chimera recipes, defaults, and canonical `normal`/`extreme` ranges. |
| `GET /api/slots` | Lists all currently analyzed slots in server memory. |
| `GET /api/original?slot=<id>` | Streams dry 16-bit PCM WAV of a loaded slot for Dry/Wet A/B auditioning. |
| `GET /api/exports/<filename>` | Downloads an exported `.wav` or `.json` patch sidecar with `Content-Disposition: attachment`. |
| `POST /api/analyze` | Analyzes a disk path or `demo:corner*` URI into a named slot (`host`, `donor`, or custom `[A-Za-z0-9_-]`). |
| `POST /api/upload?slot=<id>&name=<file>` | Decodes raw uploaded audio bytes into a named slot and returns ERB telemetry. |
| `POST /api/swap` | Swaps `slot_a` (`host`) and `slot_b` (`donor`) slots and undo stacks in memory. |
| `POST /api/bounce` | Resamples sculpted/chimera audio in memory back into `host` or `donor` with a 3-deep undo stack. |
| `POST /api/undo-bounce` | Restores the prior slot decomposition from the bounce undo stack. |
| `POST /api/preview` | Renders sculpted WAV (`bit_depth`, solo/mute `LayerMask`, `output_gain_db`, `bypass_ceiling`) with live `X-Render-Ms`, `X-Output-Duration-Sec`, `X-Output-Peak-Dbfs`, `X-Output-Rms-Dbfs`, `X-Ceiling-Samples`, `X-Sculpted-Histogram`, `X-Sculpted-Ratios`, and `X-Waveform-Envelope` headers (returns `499` if superseded). |
| `POST /api/export` | Writes `16`/`24`/`32`-bit WAV + `.json` patch sidecar to `exports/` and returns `download_url`. |
| `POST /api/export-stems` | Exports isolated `body`, `hits`, and `dust` WAV stems and returns per-stem download URLs. |

## Rust Library Quickstart

Add `sacredwaves_core` to your workspace (`default` enables `workbench`; disable with `default-features = false` for headless DSP):

```rust
use sacredwaves_core::{
    load_audio, AnatomyOperator, CoherentSynthesizer, DefaultMorphologyDecomposer,
    MorphologyDecomposer, PhaseCoherentSynthesizer, SculptParams, UnifiedAnatomyOperator,
};

fn main() -> Result<(), sacredwaves_core::SculptError> {
    let audio = load_audio("demo:corner1_percussive")?;
    let anatomy = DefaultMorphologyDecomposer::new().decompose(&audio)?;
    let params = SculptParams::from_preset("02_inharmonic_glass_bell")?;
    let sculpted = UnifiedAnatomyOperator::new().apply(&anatomy, &params);
    let rendered = PhaseCoherentSynthesizer::new().synthesize(&sculpted, params.macros.time_stretch);
    println!("rendered {:.2}s at {} Hz", rendered.duration_sec(), rendered.sample_rate);
    Ok(())
}
```

Run the bundled example with `cargo run --release -p sacredwaves_core --example sculpt_demo`, or verify headless compilation via `cargo check -p sacredwaves_core --no-default-features`.

## Formal Verification (Lean 4 <-> `theorem_gate.rs`)

All 28 theorems across the 5 Lean 4 modules in `proofs/SacredWaves/` compile with zero `sorry`, `sorryAx`, or custom axioms, and map 1-to-1 to active `proptest` invariants in `crates/sacredwaves_core/tests/theorem_gate.rs` (parsed dynamically from `proofs/SacredWaves.lean`):

| Lean Module & Theorem | Rust `theorem_gate.rs` Test | Bound Rust Symbol(s) |
| :--- | :--- | :--- |
| `PerceptualScale::erbFromHz_zero` | `prop_erb_from_hz_zero` | `ear_space::erb_from_hz` |
| `PerceptualScale::erbFromHz_strictMono` | `prop_erb_from_hz_strict_mono` | `ear_space::erb_from_hz` |
| `PerceptualScale::hzFromErb_leftInverse` | `prop_hz_from_erb_left_inverse` | `ear_space::{hz_from_erb, erb_from_hz}` |
| `PerceptualScale::erbFromHz_rightInverse` | `prop_erb_from_hz_right_inverse` | `ear_space::{erb_from_hz, hz_from_erb}` |
| `PerceptualScale::erbScale_subadditive_nonneg` | `prop_erb_scale_subadditive_nonneg` | `ear_space::erb_from_hz` |
| `PerceptualScale::loudnessMap_unit_bounds` | `prop_loudness_map_unit_bounds` | `ear_space::loudness_map` |
| `Filterbank::filterbank_perfect_reconstruction` | `prop_filterbank_perfect_reconstruction` | `CosineEarFilterbank::{analyze_channel, synthesize_channel, shape_bands_time}` |
| `Filterbank::filterbank_energy_conservation` | `prop_filterbank_energy_conservation` | `EarGrid::band_weights` |
| `Filterbank::filterbank_band_bounded` | `prop_filterbank_band_bounded` | `CosineEarFilterbank::analyze_channel`, `EarGrid::band_weights` |
| `Filterbank::morphology_split_identity` | `prop_morphology_split_identity` | `CosineEarFilterbank::{analyze_channel, synthesize_channel}` |
| `PhaseCoherence::phase_step_bounded` | `prop_phase_step_bounded` | `resynth::integrate_phase` |
| `PhaseCoherence::phase_accumulator_telescope` | `prop_phase_accumulator_telescope` | `resynth::integrate_phase` |
| `PhaseCoherence::phase_unit_circle_bounded` | `prop_phase_unit_circle_bounded` | `resynth::{integrate_phase, synthesize_tonal_layer}` |
| `PhaseCoherence::onset_phase_alignment` | `prop_onset_phase_alignment` | `resynth::{integrate_phase, synthesize_tonal_layer}` |
| `PhaseCoherence::stretch_phase_continuity` | `prop_stretch_phase_continuity` | `resynth::synthesize_tonal_layer` |
| `NonlinearBounds::warmth_zero_at_zero` | `prop_warmth_zero_at_zero` | `nonlinear_chamber::asymmetric_warmth` |
| `NonlinearBounds::warmth_strictly_bounded` | `prop_warmth_strictly_bounded` | `nonlinear_chamber::asymmetric_warmth` |
| `NonlinearBounds::warmth_strictly_mono` | `prop_warmth_strictly_mono` | `nonlinear_chamber::asymmetric_warmth` |
| `NonlinearBounds::squeeze_bounded_gain` | `prop_squeeze_bounded_gain` | `nonlinear_chamber::bucket_squeeze` |
| `NonlinearBounds::fracture_passive_bound` | `prop_fracture_passive_bound` | `nonlinear_chamber::stepped_fracture` |
| `NonlinearBounds::coupled_layer_finite_bound` | `prop_coupled_layer_finite_bound` | `nonlinear_chamber::transient_duck_gain` |
| `NonlinearBounds::transientDuckEnvelope_bounded` | `prop_transient_duck_envelope_bounded` | `nonlinear_chamber::transient_duck_gain` |
| `NonlinearBounds::nearestFracture_error_bound` | `prop_nearest_fracture_error_bound` | `nonlinear_chamber::nearest_fracture` |
| `EnvelopeTransport::envelope_lerp_mass_conserved` | `prop_envelope_lerp_mass_conserved` | `chimera::envelope_lerp` |
| `EnvelopeTransport::quantile_transport_mass_conserved` | `prop_quantile_transport_mass_conserved` | `chimera::transport_distribution` |
| `EnvelopeTransport::envelope_transport_constant_speed` | `prop_envelope_transport_constant_speed` | `chimera::quantile_displace` |
| `EnvelopeTransport::plomp_levelt_roughness_bounded` | `prop_plomp_levelt_roughness_bounded` | `psychoacoustics::plomp_levelt_roughness` |
| `EnvelopeTransport::sub_lock_preserves_fundamental` | `prop_sub_lock_preserves_fundamental` | `psychoacoustics::apply_sub_clean_lock` |

**`ℝ -> f64` Tolerance Notes:** Lean theorems prove exact identities over `ℝ`; `theorem_gate.rs` verifies the live IEEE-754 `f64` implementations within explicit ULP-scaled bounds (`1e-12` to `1e-9 * (1 + |x|)` for algebraic/transcendental identities, `<-90 dB` STFT overlap-add reconstruction residual for filterbank identities, and discrete second-difference smoothness bounds on stretched sinusoidal synthesis).

**Optional Local Lean 4 Verification** (requires `elan` and toolchain `leanprover/lean4:v4.36.0`):

```bash
cd proofs
lake exe cache get
lake build
```

**Full Rust Verification:**

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p sacredwaves_core --no-default-features
cargo test --workspace --release
cargo run --release -p sacredwaves_core --example sculpt_demo
```

## Module Map

| Path | Single-Sentence Responsibility |
| :--- | :--- |
| `proofs/SacredWaves.lean` | Re-exports the five Lean 4 proof modules governing perceptual scale, filterbank conservation, phase coherence, nonlinear bounds, and envelope transport. |
| `proofs/SacredWaves/PerceptualScale.lean` | Formalizes the Glasberg–Moore ERB-rate coordinate transform, its exact inverse, non-negative subadditivity, and perceptual μ-law loudness bounds. |
| `proofs/SacredWaves/Filterbank.lean` | Formalizes partition-of-unity perceptual filterbank reconstruction, energy conservation, per-band energy bounds, and the 3-morphology split identity. |
| `proofs/SacredWaves/PhaseCoherence.lean` | Formalizes onset-locked instantaneous phase integration, telescoping phase accumulation, unit-circle boundedness, and Lipschitz phase continuity under positive time stretch. |
| `proofs/SacredWaves/NonlinearBounds.lean` | Formalizes per-layer nonlinear bounds covering zero-DC bounded monotone saturation, bounded-gain dynamic compression, passive stepped/nearest fracture, and bounded cross-layer ducking. |
| `proofs/SacredWaves/EnvelopeTransport.lean` | Formalizes mass-conserving envelope interpolation and quantile pushforward transport, constant-speed W1 geodesics, bounded Plomp–Levelt roughness, and sub-bass fundamental locking. |
| `crates/sacredwaves_core/src/lib.rs` | Exposes the `sacredwaves_core` DSP modules, ergonomic crate-root re-exports, 3-morphology IR traits, and runnable quickstart doctest. |
| `crates/sacredwaves_core/src/types.rs` | Defines `AudioBuffer`, `SoundAnatomy` (`TonalLayer`, `TransientLayer`, `DustLayer`), parameter structs, `LayerMask`, `SynthesizeResult`, and extensible DSP trait boundaries. |
| `crates/sacredwaves_core/src/demo_fixtures.rs` | Synthesizes four deterministic stereo `demo:corner1..4` fixtures in memory for zero-file onboarding and regression testing. |
| `crates/sacredwaves_core/src/audio_io.rs` | Resolves `demo:` URIs or decodes `.wav`/`.m4a`/`.flac` stems into normalized planar buffers and encodes 16-bit, 24-bit, or 32-bit float `.wav` exports. |
| `crates/sacredwaves_core/src/ear_space.rs` | Implements forward/inverse Glasberg–Moore ERB coordinates, μ-law loudness mapping, and the partition-of-unity `CosineEarFilterbank`. |
| `crates/sacredwaves_core/src/transient_split.rs` | Isolates time-localized percussive attacks across ERB bands prior to tonal tracking so transients never smear. |
| `crates/sacredwaves_core/src/tonal_threads.rs` | Tracks polyphonic and inharmonic inner-ear partial trajectories while separating smooth frequency contours from living micro-drift. |
| `crates/sacredwaves_core/src/dust_bed.rs` | Factors the non-tonal, non-impulsive residual into ERB band envelopes paired with the preserved empirical grit excitation seed. |
| `crates/sacredwaves_core/src/macro_lenses.rs` | Extracts macro telemetry profiles (including ERB loudness histograms) and applies Phase 1 macro warps to `SoundAnatomy`. |
| `crates/sacredwaves_core/src/nonlinear_chamber.rs` | Applies bounded per-bucket squeeze, unity-loudness asymmetric warmth, stepped/nearest fracture, and per-layer coupling to `SoundAnatomy`. |
| `crates/sacredwaves_core/src/psychoacoustics.rs` | Computes Plomp–Levelt roughness, continuous blend-vs-clash dissonance gravity, sub-bass fundamental protection, and missing-fundamental harmonics. |
| `crates/sacredwaves_core/src/presets.rs` | Defines the canonical `parameter_ranges` table, 12 built-in presets, 5 chimera recipes, JSON patch helpers, and `UnifiedAnatomyOperator`. |
| `crates/sacredwaves_core/src/chimera.rs` | Cross-grafts body envelopes, micro-drift, transient hits, and dust excitation between host and donor `SoundAnatomy` instances via optimal transport. |
| `crates/sacredwaves_core/src/resynth.rs` | Reconstructs PCM audio via onset-locked phase integration, localized transient injection, decorrelated stretched dust, master trim, and soft ceiling. |
| `crates/sacredwaves_core/src/workbench_server.rs` | Serves the zero-framework local HTTP workbench API, manages cached slots/bounce history, renders cancellable previews, and exports WAVs/stems. |
| `crates/sacredwaves_core/web/{index.html,style.css,app.js}` | Implements the accessible, zero-framework dark-studio Workbench UI with live ERB spectrum/waveform canvas, solo/mute bar, and keyboard shortcuts. |
| `crates/sacredwaves_core/examples/sculpt_demo.rs` | Demonstrates programmatic loading, decomposition, sculpting, and synthesis of `demo:corner1_percussive`. |
| `crates/sacredwaves_core/tests/theorem_gate.rs` | Verifies every Lean 4 theorem 1-to-1 against active `proptest` invariants and runtime DSP bounds. |
| `crates/sacredwaves_core/tests/challenger_regressions.rs` | Guards against DSP edge-case regressions including NaN/Inf propagation, stretched dust comb-filtering, warmth gain drop, and sub-bass drift. |
| `crates/sacredwaves_core/tests/torture_suite.rs` | Validates end-to-end 4-corner renders across presets, extreme physics, and Phase 4 chimeras. |
| `crates/sacredwaves_cli/src/main.rs` | Provides the `sacredwaves` CLI binary exposing `analyze`, `sculpt`, `chimera`, `presets`, `stems`, `demo`, `torture-suite`, and `serve`. |

## Troubleshooting

- **Missing external audio files:** You do not need local `.wav` files to test or audition—pass `demo:corner1_percussive`..`demo:corner4_subbass` directly to the CLI or click any built-in demo chip in the Web Workbench. Set `SACREDWAVES_FIXTURES_DIR` to index a custom folder.
- **Clip is automatically trimmed:** Both CLI and Workbench default to a preview trim window unless you pass `--max-seconds 0` (or set **Max Sec = 0** in the Workbench) to process the full clip.
- **Parameter clamped at nominal bound:** Nominal ranges protect musical gain staging. Pass `--extreme` on the CLI or toggle **Extreme Physics** in the Workbench to unlock extended bounds (up to `12.0x` time stretch, `8.0x` dispersion, and `12.0` warmth drive).
- **Soft-ceiling limiting on hot masters:** Integer 16/24-bit WAV exports pass linearly up to `0.9999` and smoothly limit above `0.9999` to prevent clipping; use `--bit-depth 32 --bypass-ceiling` (or enable **32-bit Ceiling Bypass** in the Workbench) to preserve full `> 0 dBFS` float headroom.
- **Port `7878` already in use:** Run `sacredwaves serve --port 7880 --open`.
- **Lean `lake build` is slow or fails locally:** Lean 4 is optional for Rust development. If you install `elan`, run `lake exe cache get` inside `proofs/` before `lake build` so Mathlib precompiled `.olean` artifacts download instead of compiling from scratch.

## Further Reading

- [DESIGN_SPEC.md](DESIGN_SPEC.md) — Architecture, signal contracts, phased roadmap, and explicit non-goals.
- [SPINOUT_PROMPTS.md](SPINOUT_PROMPTS.md) — Separated startup specs for `Oculta` / `Project Anomalous` and the sub-20 ms live voice transducer.
- [CONTRIBUTING.md](CONTRIBUTING.md) — Engineering invariants, PR rules, and verification gates.

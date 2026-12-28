# `sacredwaves2`

`sacredwaves2` decomposes an isolated `.wav`/`.m4a`/`.flac` recording in human inner-ear ERB perceptual coordinates into a 3-morphology Intermediate Representation (`TonalLayer` + `TransientLayer` + `DustLayer`) and exposes phase-coherent macro, per-layer nonlinear, psychoacoustic, and cross-grafting operators to sculpt and export new `.wav` stems using deterministic zero-AI math with zero Griffin-Lim phase guessing and zero deleted empirical residual grit.

## Modules

### Formal Proofs (`proofs/`)

| Module | Single-Sentence Responsibility |
| :--- | :--- |
| `SacredWaves.lean` | Re-exports the five Lean 4 proof modules governing perceptual scale, filterbank conservation, phase coherence, nonlinear bounds, and envelope transport. |
| `SacredWaves/PerceptualScale.lean` | Formalizes the Glasberg–Moore ERB-rate coordinate transform, its exact inverse, non-negative subadditivity, and perceptual μ-law loudness bounds. |
| `SacredWaves/Filterbank.lean` | Formalizes partition-of-unity perceptual filterbank reconstruction, energy conservation, per-band energy bounds, and the 3-morphology split identity. |
| `SacredWaves/PhaseCoherence.lean` | Formalizes onset-locked instantaneous phase integration, telescoping phase accumulation, unit-circle boundedness, and Lipschitz phase continuity under positive time stretch. |
| `SacredWaves/NonlinearBounds.lean` | Formalizes per-layer nonlinear bounds covering zero-DC bounded monotone saturation, bounded-gain dynamic compression, passive stepped fracture, and passive cross-layer ducking. |
| `SacredWaves/EnvelopeTransport.lean` | Formalizes mass-conserving envelope interpolation and quantile pushforward transport, constant-speed W1 geodesics, bounded Plomp–Levelt roughness, and sub-bass fundamental locking. |

### Rust Engine, CLI & Tests (`crates/`)

| Module | Single-Sentence Responsibility |
| :--- | :--- |
| `sacredwaves_core/src/lib.rs` | Exposes the `sacredwaves_core` DSP modules, 3-morphology IR traits, and default operator implementations. |
| `sacredwaves_core/src/types.rs` | Defines `AudioBuffer`, `SoundAnatomy` (`TonalLayer`, `TransientLayer`, `DustLayer`), parameter structs, and extensible DSP trait boundaries. |
| `sacredwaves_core/src/audio_io.rs` | Decodes `.wav`/`.m4a`/`.flac` stems into planar normalized buffers and writes 16-bit, 24-bit, or 32-bit float `.wav` exports. |
| `sacredwaves_core/src/ear_space.rs` | Implements forward/inverse Glasberg–Moore ERB perceptual coordinates, μ-law loudness mapping, and the partition-of-unity `CosineEarFilterbank`. |
| `sacredwaves_core/src/transient_split.rs` | Isolates time-localized percussive attacks across ERB bands prior to tonal tracking so transients never smear. |
| `sacredwaves_core/src/tonal_threads.rs` | Tracks polyphonic and inharmonic inner-ear partial trajectories while separating smooth frequency contours from living micro-drift. |
| `sacredwaves_core/src/dust_bed.rs` | Factors the non-tonal, non-impulsive residual into ERB band envelopes paired with the preserved empirical grit excitation seed. |
| `sacredwaves_core/src/macro_lenses.rs` | Extracts normalized macro profiles and applies musical macro controls (pitch, dispersion, time stretch, tilt, drift, punch, mixes, sub lock, blend/clash) to `SoundAnatomy`. |
| `sacredwaves_core/src/nonlinear_chamber.rs` | Applies bounded per-bucket dynamic squeeze, asymmetric harmonic warmth, stepped digital fracture, and cross-layer ducking/shimmer. |
| `sacredwaves_core/src/psychoacoustics.rs` | Computes Plomp–Levelt roughness, continuous blend-vs-clash dissonance gravity, `<100 Hz` sub cleanliness, and missing-fundamental harmonic reinforcement. |
| `sacredwaves_core/src/presets.rs` | Defines built-in factory presets and `UnifiedAnatomyOperator` chaining macro, nonlinear, and psychoacoustic transforms. |
| `sacredwaves_core/src/chimera.rs` | Cross-grafts body envelopes, micro-drift, transient hits, and dust excitation between host and donor `SoundAnatomy` instances via optimal transport. |
| `sacredwaves_core/src/resynth.rs` | Reconstructs PCM audio via onset-locked instantaneous phase integration, localized transient injection, and envelope-shaped empirical dust without Griffin-Lim. |
| `sacredwaves_core/src/workbench_server.rs` | Serves the zero-framework local HTTP slider workbench, caches loaded decompositions, renders fast previews, and exports `.wav` stems. |
| `sacredwaves_cli/src/main.rs` | Provides the `sacredwaves` CLI binary exposing `analyze`, `sculpt`, `chimera`, `torture-suite`, and `serve`. |
| `sacredwaves_core/tests/theorem_gate.rs` | Verifies every Lean 4 theorem 1-to-1 against randomized `proptest` invariants on the live Rust DSP functions. |
| `sacredwaves_core/tests/challenger_regressions.rs` | Guards against DSP edge-case regressions including non-finite outputs, NaN propagation, sub-bass drift, and buffer framing invariants. |
| `sacredwaves_core/tests/torture_suite.rs` | Validates end-to-end 4-corner real-audio renders across presets, extreme physics, and Phase 4 chimeras. |

## Build & Verification

```bash
cd proofs && lake build
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

## CLI & Local Web Workbench

```bash
# Inspect 3-morphology IR telemetry and macro profile
cargo run --release -p sacredwaves_cli -- analyze <input_path> [--max-seconds <f64>] [--json]

# Sculpt a single sound with a preset and/or macro, nonlinear, and psychoacoustic overrides
cargo run --release -p sacredwaves_cli -- sculpt <input_path> -o <output_wav> [--preset <name>] [--bit-depth 16|24|32] [--max-seconds <f64>] [--extreme]

# Cross-graft donor morphology onto host audio
cargo run --release -p sacredwaves_cli -- chimera <host_path> <donor_path> -o <output_wav> [--align loop|stretch|trim] [--body <f64>] [--drift <f64>] [--transients <f64>] [--dust <f64>] [--bit-depth 16|24|32] [--max-seconds <f64>] [--extreme]

# Render the 4-corner real-audio torture suite (fixtures x 7 presets + 3 chimeras + manifest.json)
cargo run --release -p sacredwaves_cli -- torture-suite [--out exports/torture_suite] [--bit-depth 24|32] [--max-seconds 12.0]

# Launch the local zero-framework HTTP workbench UI (default http://127.0.0.1:7878)
cargo run --release -p sacredwaves_cli -- serve [--port 7878] [--exports exports]
```

Run `cargo run --release -p sacredwaves_cli -- --help` for all sculpting flags (`--pitch-erb`, `--dispersion`, `--time-stretch`, `--tone-tilt`, `--drift`, `--punch`, `--tonal-mix`, `--dust-mix`, `--sub-lock`, `--blend-clash`, `--squeeze`, `--squeeze-ratio`, `--warmth`, `--asymmetry`, `--fracture`, `--duck`, `--shimmer`, `--dissonance`, `--roughness`, `--sub-clean`, `--missing-fund`).

## Further Reading

- [DESIGN_SPEC.md](DESIGN_SPEC.md) — Architecture, signal contracts, phased roadmap, and explicit non-goals.
- [SPINOUT_PROMPTS.md](SPINOUT_PROMPTS.md) — Separated startup specs for `Oculta` / `Project Anomalous` and the sub-20 ms live voice transducer.

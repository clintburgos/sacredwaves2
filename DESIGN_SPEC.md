# `sacredwaves2` — Design Specification

## Philosophy

A sound wave carries the living micro-motion, imperfection, and physical energy of the event that created it. Standard spectral tools either drown the musician in thousands of raw frequency threads (`SPEAR`), smear sharp attacks into phase mush (`Griffin-Lim`, global stationary sines), or flatten outlier character toward corpus averages (generative AI).

**One-Sentence Purpose:** `sacredwaves2` ingests an isolated real audio recording, decomposes it natively in human inner-ear perceptual coordinates into tones, sharp hits, and textured dust, and exposes unified phase-coherent parameters across 4 design phases mapped onto 5 execution/UI stages—covering Chimera grafting, macro warps, psychoacoustic polish, per-layer warmth/squeeze/fracture, and output trim—to sculpt and export genuinely new sounds.

---

## Scope & Explicit Non-Goals

### In-Scope Phased Roadmap (`2 → 3 → 4 → 1`) & Stage 1–5 Alignment
Every interface boundary in Phase 1 is designed so Phases 2–4 plug into the same core Intermediate Representation (IR) without rewriting data structures; the live CLI and Workbench (`web/index.html`) execute them in 5 signal-flow stages:

| Execution / UI Stage | Design Phase | Rust Struct / Module | Signal-Flow Rationale |
| :--- | :--- | :--- | :--- |
| **Stage 1** | Phase 4 | `ChimeraParams` / `chimera.rs` | Cross-sound Host × Donor morphology grafting executes before single-voice sculpting. |
| **Stage 2** | Phase 1 | `MacroControls` / `macro_lenses.rs` | Pitch, dispersion, time stretch, tilt, drift, and 3-layer mixes establish the core voice. |
| **Stage 3** | Phase 3 | `PsychoParams` / `psychoacoustics.rs` | Cross-stage sub-bass lock, blend/clash, roughness, and missing-fundamental polish upper tones cleanly. |
| **Stage 4** | Phase 2 | `NonlinearParams` / `nonlinear_chamber.rs` | Per-layer squeeze, warmth, fracture, and ducking saturate isolated morphologies without mud. |
| **Stage 5** | Output | `LayerMask` + `output_gain_db` / `resynth.rs` | Layer solo/mute masking, master trim, and soft-ceiling/32f headroom finalize the waveform. |

1. **Phase 1 (v0 Foundation — Goal 2 → Stage 2 · Macro Lenses):** **Single-sound macro re-voicing** — decompose one isolated recording into the 3-Morphology Inner-Ear IR, manipulate it via phase-coherent macro sliders (pitch in ERB or semitones, dispersion stretch, time stretch, tone tilt, micro-drift, hit punch, and Body/Dust mix) with near-instant local preview, and export `.wav` stems for DAW/`Simpler` use.
2. **Phase 2 (Goal 3 → Stage 4 · Nonlinear Chamber):** **Per-layer Warmth, Squeeze & Fracture** — apply provably bounded compression, smooth unity-loudness harmonic saturation, discrete stepped digital fracture, and transient ducking/shimmer inside individual inner-ear buckets and layers before summation, eliminating whole-mix intermodulation mud.
3. **Phase 3 (Goal 4 → Stage 3 · Psychoacoustics / Bass & Chord Polish):** **Psychoacoustic & Cochlear Illusion Layer** — expose continuous sensory-dissonance gravity (`blend/clash`), cross-stage `<100 Hz` clean-sub lock and mono-fold protection, critical-band roughness trajectories, and missing-fundamental bass illusions.
4. **Phase 4 (Goal 1 → Stage 1 · Chimera Graft):** **Multi-Sound Morphological Chimera Grafting** — combine two decomposed recordings (`Host` + `Donor`), grafting one recording's micro-drift, transient impact, resonant body envelope, or stochastic dust onto the other before Stage 2–5 sculpting (`Stage 5` applies layer solo/mute `LayerMask`, master gain trim, and `0.9999` soft-ceiling or 32-bit float headroom).

### Explicit Non-Goals (6-Month Kill List)
- **No multi-instrument mix unmixing:** Input `.wav` files are isolated single-source stems, chords, drum loops, or textures (full songs must be stem-split externally first).
- **No single-pitch (`f0`) assumption:** Polyphonic chords, inharmonic bells, and unpitched noise/percussion are first-class citizens alongside monophonic notes.
- **No machine learning or neural weights:** 100% transparent, deterministic math—zero training-set regression to averages and zero black-box hallucinations (the macro-slider extractor sits behind a clean trait boundary).
- **No Griffin-Lim phase guessing and no lossy deletion of background grit:** Masked micro-texture is never thrown away; it is preserved inside the dust layer.
- **No real-time DAW plugin wrapper (`VST3`/`AU`), web audio scraper, or live voice transducer in this repo:** Analysis gets a full `1–2 s` lookahead budget on loaded files; outlier scraping (`Oculta`) and `<20 ms` live voice transduction live in separate projects (see [SPINOUT_PROMPTS.md](SPINOUT_PROMPTS.md)).

---

## Core Architecture & Signal Contracts

### 1. Native Human-Ear Perceptual Coordinate Space
All internal frequency buckets, tone-color envelopes, loudness weights, and macro sliders live natively on a **human inner-ear perceptual scale** (octave/critical-band spacing and perceptual loudness rather than raw linear `Hz` or sample-by-sample oscilloscope `MSE`). Analysis uses a single-STFT `2048`-point window by default (or `4096`-point high-resolution mode for deeper sub-bass and bell partial separation) with a fixed `512`-sample hop and `48` ERB bands, rather than multi-resolution wavelets. Deep sub-bass (`<100 Hz`) enforces phase and fundamental cleanliness; upper overtones respond to a smooth blend-vs-clash gravity curve rather than rigid 12-TET piano-key snapping.

### 2. Three-Morphology Inner-Ear IR (`SoundAnatomy`)
Every analyzed recording `x(t)` separates into three physical morphologies in perceptual space:
1. **Tonal / Resonant Threads (`TonalLayer`):** Time-varying inner-ear partial trajectories storing perceptual pitch coordinate, loudness contour, continuous micro-drift/vibrato trace, and onset-locked instantaneous phase.
2. **Sharp Hits (`TransientLayer`):** Time-localized, scale-indexed impulse events anchored to exact attack timestamps and local phase profiles so percussive punch survives extreme tonal stretching.
3. **Textured Dust (`DustLayer`):** All remaining non-tonal, non-impulsive micro-chaos factored into `(Perceptual Band Envelope × Preserved Empirical Grit Excitation Seed)`, keeping 100% of the recording's organic air and dust malleable without watery holes.

### 3. Core Extensible Trait Boundaries (Rust)
- `EarFilterbank`: Maps raw PCM waveforms forward and backward across invertible inner-ear perceptual bands.
- `MorphologyDecomposer`: Splits perceptual bands into `SoundAnatomy` (`TonalLayer`, `TransientLayer`, `DustLayer`).
- `MacroExtractor`: Projects `SoundAnatomy` onto normalized human-readable macro descriptors and ERB histograms (modular boundary).
- `AnatomyOperator`: Pure transformation `(&SoundAnatomy, &Params) -> SoundAnatomy`—the single extension seam unifying Stage 2 macro warps (Phase 1), Stage 3 psychoacoustic dissonance/sub-lock/illusion operators (Phase 3), and Stage 4 per-bucket warmth/squeeze/fracture (Phase 2), executed after Stage 1 chimera grafting (Phase 4) and before Stage 5 output trim.
- `ChimeraComposer`: Binary operator `(&SoundAnatomy, &SoundAnatomy, &GraftMap) -> SoundAnatomy` reserved for Phase 4 cross-synthesis.
- `CoherentSynthesizer`: Reconstructs PCM audio via onset-locked instantaneous-phase integration, localized transient injection, and envelope-shaped empirical dust excitation.

---

## Single-Sentence Module Breakdown

### Formal Proofs (`proofs/SacredWaves/` — Lean 4 + Mathlib4)
| Module | Single-Sentence Responsibility |
| :--- | :--- |
| `PerceptualScale.lean` | Proves strict monotonicity, bijectivity, and bounded distortion of the continuous inner-ear pitch and loudness coordinate mappings. |
| `Filterbank.lean` | Proves perceptual energy bounds and synthesis consistency of the inner-ear analysis/synthesis band decomposition. |
| `PhaseCoherence.lean` | Proves continuity of integrated instantaneous phase and exact onset-phase alignment between tonal threads and transient events. |
| `NonlinearBounds.lean` | Proves passivity, bounded peak energy, and absence of runaway instability for per-bucket compression, smooth saturation, and stepped fracture operators. |
| `EnvelopeTransport.lean` | Proves perceptual mass conservation and geodesic monotonicity when morphing tone-color and dust envelopes across inner-ear bands. |

### Minimal-Crate Rust Engine & Workbench (`crates/`)
*(External crates permitted strictly for commodity plumbing: `hound`/`symphonia` for audio file I/O, `realfft`/`rustfft` for base FFT primitives, tiny local HTTP socket for the workbench, and `proptest` for 1-to-1 Lean theorem fuzzing.)*

| Module | Single-Sentence Responsibility |
| :--- | :--- |
| `audio_io.rs` | Decodes input `.wav`/`.m4a`/`.flac`/`.aif`/`.mp3` stems into normalized mono/stereo buffers and writes 16-bit/24-bit/32-bit float `.wav` exports into DAW/`Simpler` folders. |
| `ear_space.rs` | Implements the forward and inverse inner-ear frequency-bucket, critical-band width, and perceptual loudness coordinate transforms. |
| `transient_split.rs` | Isolates sharp percussive attacks in time and perceptual band before tonal tracking so transients never smear. |
| `tonal_threads.rs` | Tracks polyphonic and inharmonic inner-ear partial trajectories, separating smooth pitch/loudness contours from living micro-drift. |
| `dust_bed.rs` | Factors the remaining stochastic residual into smooth inner-ear band envelopes paired with the preserved empirical grit seed. |
| `macro_lenses.rs` | Maps Stage 2 (Phase 1) musical macro sliders (pitch in ERB/semitones, dispersion stretch, time stretch, tone tilt, micro-drift, hit punch, body/dust mix) and extracts perceptual telemetry from `SoundAnatomy`. |
| `nonlinear_chamber.rs` | Applies Stage 4 (Phase 2) provably bounded per-bucket dynamic squeeze, smooth harmonic warmth, stepped digital fracture, and transient ducking/shimmer inside isolated layers. |
| `psychoacoustics.rs` | Computes Stage 3 (Phase 3) critical-band roughness, continuous blend-vs-clash dissonance gravity, cross-stage `<100 Hz` sub-bass locking/mono-fold, and missing-fundamental harmonic boosts. |
| `chimera.rs` | Defines the Stage 1 (Phase 4) cross-grafting contract combining excitation, micro-drift, dust, and resonant body across Host and Donor `SoundAnatomy` instances. |
| `resynth.rs` | Synthesizes output waveforms via onset-locked phase integration, localized transient reconstruction, and reshaped empirical dust without Griffin-Lim. |
| `theorem_gate.rs` | Binds every Lean 4 theorem name 1-to-1 to a randomized `proptest` suite verifying the live Rust code obeys its formal proof. |
| `workbench_server.rs` | Serves the zero-framework plain HTML/JS local slider UI, caches loaded `.wav` decompositions, renders near-instant previews, and exports `.wav` stems. |

---

## Two-Gate Verification & 4-Corner Real-Audio Torture Suite

1. **Gate 1 — Non-Stale Lean 4 + Runtime Property Gate:** `lake build` passes with zero `sorry` and zero custom axioms, and `cargo test` executes `theorem_gate.rs`, failing CI if any Lean theorem lacks a passing randomized Rust property test or violates perceptual energy, phase-continuity, or transient crest-factor bounds.
2. **Gate 2 — Automatic 4-Corner Real-Audio Torture Renders (30-Second Human Ear Check):** Every milestone auto-renders an audition folder (`Unedited Perceptual Rebuild`, `Inharmonic Glass/Bell Stretch`, `Per-Layer Squeeze & Warmth`, `Digital Fracture`, `Body-Only / Dust-Only / Hits-Only`, plus Phase 4 Chimeras) across four corner fixtures resolved from `$SACREDWAVES_FIXTURES_DIR` (or the deterministic built-in `demo:corner1..4` fixtures when `--synthetic` or no external fixture directory is provided):
   - **Sharp Percussive Loop (`demo:corner1_percussive` / `corner1`):** Punchy drum loop with transient snap, 55/110 Hz bass groove, and subtle vinyl dust.
   - **Polyphonic Melodic / Chord Stem (`demo:corner2_polyphonic` / `corner2`):** Lush stereo polyphonic chord progression with vibrato drift and room air.
   - **Chaotic Micro-Texture (`demo:corner3_microtexture` / `corner3`):** Fluttering resonant click bursts, chirping formants, and stochastic grit.
   - **Deep Sub-Bass Pulse (`demo:corner4_subbass` / `corner4`):** Clean 42–55 Hz sub-bass pulse paired with upper harmonic shimmer.

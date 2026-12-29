# Changelog

All notable changes to `sacredwaves2` are documented in this file.

## [0.1.0] - 2026-12-28

### Added
- **3-Morphology Inner-Ear DSP Engine (`sacredwaves_core`):** Deterministic Glasberg–Moore ERB filterbank (`2048`/`4096`-pt STFT, `hop_size = 512`, `48` ERB bands), onset-locked `TonalLayer` partial tracking, localized `TransientLayer` hit splitting, empirical `DustLayer` residual modeling with energy-normalized OLA stretch, Phase 1–3 `UnifiedAnatomyOperator` (30 unified parameters across 4 stages + output trim), and Phase 4 `DefaultChimeraComposer`.
- **Presets & Recipes:** 17 built-in sculpting presets (plus 7 Chimera cross-synthesis recipes, including `06b_hits_only`, `12_sp404_vinyl_glue`, `13_vhs_wobble_pad`, `14_glacial_ambient_drone`, `15_mpc12_crunch`, `16_industrial_techno_punch`), canonical `parameter_ranges`, and validated partial JSON patch merging (`merge_sculpt_patch_json`).
- **Lean 4 Formal Verification & `theorem_gate`:** 30 sorry-free, custom-axiom-free theorems across 5 Lean 4 modules (`PerceptualScale`, `Filterbank`, `PhaseCoherence`, `NonlinearBounds`, `EnvelopeTransport`), `AxiomAudit.lean`, and 1-to-1 `proptest` bindings in `crates/sacredwaves_core/tests/theorem_gate.rs`.
- **Zero-Framework Local Web Workbench (`workbench_server.rs`, `web/`):** Loopback HTTP/1.1 server and accessible dark-studio HTML/CSS/JS UI with built-in `demo:corner1..4` fixtures, WebAudio `Float32` preview playback, Dry/Wet A/B with RMS matching, 3-layer Solo/Mute, Bounce + 3-deep Undo, live 48-band ERB spectrum/waveform/delta canvas, JSON patch import/export, and 16/24/32-bit WAV + stem downloads.
- **CLI (`sacredwaves_cli`):** Subcommands `analyze`, `sculpt`, `chimera`, `presets [<slug>]`, `inspect-ir`, `stems`, `demo`, `torture-suite`, and `serve`, with batch `--out-dir`, stdin/stdout (`-` / `-o -`) piping, `--save-ir`/`--load-ir` caching, `--solo`/`--mute`/`--layers`, `--pitch-semitones`, `--fft-size 2048|4096`, and structured `--json` outputs.
- **Installer & CI:** POSIX `scripts/install.sh` installer, `SECURITY.md`, MIT `LICENSE`, and GitHub Actions CI across Ubuntu, macOS (x86_64 + Apple Silicon aarch64-apple-darwin target), and Windows, MSRV `1.85`, Lean 4 `v4.36.0`, and CLI smoke tests.

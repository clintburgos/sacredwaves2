# `sacredwaves2`

[![CI](https://github.com/clintburgos/sacredwaves2/actions/workflows/ci.yml/badge.svg)](https://github.com/clintburgos/sacredwaves2/actions/workflows/ci.yml) [![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE) ![Rust 1.85+](https://img.shields.io/badge/Rust-1.85%2B-orange.svg) ![Lean 4 v4.36.0](https://img.shields.io/badge/Lean%204-v4.36.0-purple.svg)

Split any drum loop, chord, or texture into pitched **Body**, sharp **Hits**, and airy **Dust** in ear-tuned pitch bands [ERB — spaced how human ears hear low-to-high notes]—then reshape, warm, or cross-breed sounds deterministically with zero AI.

## Zero-Assumption Quickstart

### Step 0 — Install (`<5s` Prebuilt Binary or Source Build)

Fastest path (downloads a prebuilt release binary for Linux x86_64, macOS Intel/Apple Silicon, or Windows x86_64 in `<5s`, falling back to building from source if unavailable):

```sh
# macOS / Linux:
curl -fsSL https://raw.githubusercontent.com/clintburgos/sacredwaves2/main/scripts/install.sh | sh && export PATH="$HOME/.local/bin:$PATH"   # install.sh saves PATH to your shell profile for new terminals; the export covers this open tab
```

```powershell
# Windows PowerShell (prebuilt x86_64 binary):
irm https://github.com/clintburgos/sacredwaves2/releases/latest/download/sacredwaves-x86_64-pc-windows-msvc.zip -OutFile sw.zip; Expand-Archive sw.zip "$env:LOCALAPPDATA\sacredwaves" -Force; Remove-Item sw.zip; $env:PATH += ";$env:LOCALAPPDATA\sacredwaves"
# Persist to User Path across PowerShell restarts:
$p = "$env:LOCALAPPDATA\sacredwaves"; $u = [Environment]::GetEnvironmentVariable("Path", "User"); if (($u -split ";") -notcontains $p) { [Environment]::SetEnvironmentVariable("Path", (($u -split ";" | Where-Object { $_ }) + $p) -join ";", "User") }
```

Or clone locally and install the prebuilt binary in `<5s` (no Rust toolchain required):

```sh
git clone https://github.com/clintburgos/sacredwaves2.git
cd sacredwaves2
./scripts/install.sh && export PATH="$HOME/.local/bin:$PATH"   # downloads prebuilt binary (<5s); falls back to Cargo if needed
```

#### Build from Source (requires Rust `1.85+`)

```sh
rustc --version || { curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh && . "$HOME/.cargo/env"; }
./scripts/install.sh --from-source
# Or build directly with Cargo:
cargo install --path crates/sacredwaves_cli
```

### Sculpt, Launch the Workbench, or Render the Built-In Demo

No external audio files or Lean install are required. Four deterministic stereo demo fixtures (`demo:corner1`..`demo:corner4`) are built into the binary:

```sh
# 1. Sculpt a built-in drum & sub loop into a warm lo-fi cassette render
sacredwaves sculpt demo:corner1 -o first_sculpt.wav --preset 09_dusty_lofi_cassette

# 2. Render a 5-file showcase to exports/demo_showcase/ (~3s on an idle multi-core desktop)
sacredwaves demo

# 3. Launch the zero-framework local Web Workbench and open it in your browser (runs in foreground until Ctrl+C)
sacredwaves serve --open
```

**Bring your own audio file:**

```sh
sacredwaves sculpt path/to/your_sound.wav --preset 09_dusty_lofi_cassette -o your_sound_lofi.wav
```

**How to Listen:** Audition `first_sculpt.wav` or `exports/demo_showcase/*.wav` directly (`afplay first_sculpt.wav` on macOS, `aplay first_sculpt.wav` / `xdg-open first_sculpt.wav` on Linux, `start first_sculpt.wav` on Windows), drag into any DAW (Ableton/Logic/Reaper), or press `Space` inside `sacredwaves serve --open`.

Optional: export `SACREDWAVES_FIXTURES_DIR=/path/to/samples` to surface your own `.wav`/`.m4a`/`.mp4`/`.flac`/`.aif`/`.aiff`/`.mp3`/`.caf`/`.ogg`/`.opus`/`.aac` files alongside `demo:corner1..4` in the Workbench and `torture-suite`.

### Musician's Plain-English Parameter Cheat Sheet

| Concept / Control | What It Sounds Like | Stage / CLI Flag |
| :--- | :--- | :--- |
| **Body / Hits / Dust** | Sustaining pitched notes / drum snap / air & vinyl crackle | Stage 2: `--tonal-mix`, `--punch`, `--dust-mix` |
| **Chimera Graft** | Steal Donor's tone shape, vibrato, hits, or texture onto Host | Stage 1: `chimera --body`, `--drift`, `--transients`, `--dust` |
| **Pitch & Dispersion** | Transpose in semitones or ERB; stretch overtones into glass/bells | Stage 2: `--pitch-semitones`, `--pitch-erb`, `--dispersion` |
| **Time Stretch & Drift** | Slow/speed Body & Dust while keeping Hits sharp; scale vibrato | Stage 2: `--time-stretch`, `--micro-drift`, `--tone-tilt` |
| **Sub-Bass Lock & Mono** | Freeze pitch/phase/mono below cutoff (`100 Hz`) for tight PA bass | Stage 3: `--sub-lock` (`--sub-clean`), `--sub-clean-cutoff`, `--sub-mono` |
| **Blend / Clash & Missing Fund.** | Smooth beating chords or add gritty rub; fake sub on phone speakers | Stage 3: `--blend-clash` (`--dissonance`), `--grit` (`--roughness`), `--missing-fund` |
| **Squeeze, Warmth & Fracture** | Per-band glue, tape/tube saturation, lo-fi stepped grit, hit ducking | Stage 4: `--squeeze`, `--squeeze-ratio` (default `2.5`), `--warmth`, `--warmth-bias` (`--asymmetry`), `--fracture`, `--duck` |
| **Output Trim & Ceiling** | Clean gain before `0.9999` soft-ceiling or 32-bit float headroom | Stage 5: `--output-gain-db`, `--bypass-ceiling --bit-depth 32f` |

## Signal Flow & The 3 Physical Morphologies

Human hearing resolves frequency on a nonlinear **Equivalent Rectangular Bandwidth (ERB)** scale (tight Hz spacing in sub-bass, wide Hz spacing in treble) paired with logarithmic loudness perception. Operating in ERB coordinates avoids linear-FFT bass smearing and keeps phase anchored to physical onsets.

### The 3 Layers (`SoundAnatomy`)

1. **Body (`TonalLayer`)** — Sustained pitched partials and resonances, separated into smooth pitch/loudness contours and living vibrato micro-drift with onset-locked instantaneous phase.
2. **Hits (`TransientLayer`)** — Localized percussive attacks pinned to exact peak sample timestamps so drum snap stays crisp even under 8x tonal time stretch.
3. **Dust (`DustLayer`)** — All remaining unpitched air, breath, vinyl crackle, and room texture factored into 48 ERB band envelopes multiplied by the preserved empirical residual excitation (zero Griffin-Lim phase guessing, zero deleted grit).

### Pipeline Alignment (`UnifiedAnatomyOperator::apply` & UI Stage 1–5)

```text
PCM Audio (.wav, .m4a, .mp4, .flac, .aif, .aiff, .mp3, .caf, .ogg, .opus, .aac, or demo:corner1..4)
  │
  ▼  CosineEarFilterbank (single-STFT 2048/4096-pt, hop 512, 48 ERB bands)
  ├──▶ TransientSplit ──▶ TransientLayer (Hits)
  ├──▶ TonalThreads   ──▶ TonalLayer (Body + Micro-Drift)
  └──▶ DustBed        ──▶ DustLayer (Band Envelopes × Preserved Residual)
                              │
                              ▼
[Stage 1] Source / Chimera Graft   Optional Host × Donor optimal-transport graft (ChimeraComposer)
                              │
                              ▼
[Stage 2] Macro Lenses             Pitch (ERB/st), Dispersion, Time Stretch, Tilt, Drift, Punch, Layer Mixes
                              │
                              ▼
[Stage 3] Psychoacoustics          Sub-Bass Lock & Mono-Fold, Chord Smooth/Clash [Plomp–Levelt harmonic blend & tension], Roughness, Missing Fund.
                              │
                              ▼
[Stage 4] Nonlinear Chamber        Per-Layer Squeeze, Unity-Slope Warmth, Lattice Fracture, Ducking & Shimmer
                              │
                              ▼
[Stage 5] Output Trim              LayerMask Solo/Mute, Output Gain (dB), 0.9999 Soft-Ceiling or
                                   Bypass Soft-Ceiling Limiter (32-bit Float Headroom) ──▶ 16/24/32f WAV
```

**Design Phase -> Execution Stage Mapping (`DESIGN_SPEC.md`):** `Phase 4 (Chimera) -> Stage 1`, `Phase 1 (Macros) -> Stage 2`, `Phase 3 (Chord Clarity & Sub-Bass) -> Stage 3`, `Phase 2 (Dynamics & Warmth) -> Stage 4`, and `Output Trim & Ceiling -> Stage 5`.
Stage 2–4 transforms live inside `UnifiedAnatomyOperator::apply` behind `AnatomyOperator`, executed after `Stage 1` (`ChimeraComposer`) and before `Stage 5` (`LayerMask` + output trim).

**Resolution Disclosure:** `DefaultMorphologyDecomposer` uses a single-STFT `2048`-sample window (or `4096`-sample high-resolution mode via `--fft-size 4096` / Workbench slot selector for tighter sub-bass and bell partial separation) with a fixed `512`-sample hop and `48` ERB bands, rather than a multi-resolution wavelet transform.

## CLI Reference

Built-in demo URIs work everywhere an input path is accepted: `demo:corner1_percussive` (`demo:corner1`), `demo:corner2_polyphonic` (`demo:corner2`), `demo:corner3_microtexture` (`demo:corner3`), and `demo:corner4_subbass` (`demo:corner4`).

### Subcommands

```sh
sacredwaves                                       # Concise 3-line quickstart (exit 0)
sacredwaves --version | -V | -v | version         # Print version (exit 0)
sacredwaves help [<subcommand>]                   # Top-level or focused subcommand help

sacredwaves analyze <input|-> [--fft-size 2048|4096] [--max-seconds <sec>] [--fast] [--export-ir <file>] [--include-ir] [--json] [-q]
sacredwaves inspect-ir <path.swir> [--json] [-q]
sacredwaves sculpt <input|-> ... (-o <out.wav|-> | --out-dir <dir>) [-r] [OPTIONS]
sacredwaves chimera <host> [<host2> ...] <donor> (-o <out.wav|-> | --out-dir <dir>) [-r] [OPTIONS]
sacredwaves presets [<slug_or_name>] [--recipes] [--all] [--cards|--full] [--json] [-q]
sacredwaves stems <input|-> ... --out-dir <dir> [-r] [OPTIONS]
sacredwaves demo [--out exports/demo_showcase] [--bit-depth 16|24|32|32f] [--json] [-q]
sacredwaves torture-suite [--out exports/torture_suite] [--fixtures-dir <dir>] [--synthetic] [--max-seconds 12.0] [--json] [-q]
sacredwaves serve [--port 7878] [--exports exports] [--open] [-q]
```

**Clipping & Trimming Behavior:** Only `torture-suite` defaults to `--max-seconds 12.0`. `analyze`, `sculpt`, `chimera`, and `stems` default to **untrimmed full clips** (`--max-seconds 0` explicitly enforces untrimmed processing everywhere).

**Piping & Batching:** Pass `-` as input to read audio bytes from `stdin` (cannot combine with `--params-json -`), pass `-o -` to write WAV bytes to `stdout` (cannot combine with `--json`), use `--` to terminate flag parsing before positional filenames starting with `-`, and pass `--out-dir <dir>` with 1+ positional inputs on `sculpt` or `stems`—or with 1+ host inputs and 1 trailing donor on `chimera` (`sacredwaves chimera <host1> [<host2> ...] <donor> --out-dir <dir>`)—for batch processing (mutually exclusive with `-o`). Directory inputs scan top-level supported audio files in that folder sorted alphabetically (emitting a warning if subdirectories are skipped); pass `-r, --recursive` on `sculpt`, `chimera`, or `stems` to walk nested folders recursively while preserving subfolder structure under `--out-dir` (and `--export-stems`), or pass multiple directories directly (such as `pack/kicks pack/snares` or `pack/*/`) to scope outputs under each directory's basename (disambiguating duplicate basenames like `kicks_2`).

**Exit Codes:** `0` success (and `BrokenPipe` on closed stdout), `1` runtime/I/O/decode/DSP error, `2` CLI usage, unknown flag/preset/recipe, or JSON patch schema error (`--json` errors emit structured JSON on `stderr`).

### Complete Sculpt, Chimera & Stems Flags

| Group | Flags |
| :--- | :--- |
| **I/O, Analysis & Patching** | `-o, --output <path\|->`, `--out-dir <dir>`, `-r, --recursive`, `--prefix <str>`, `--suffix <str>`, `--continue-on-error`, `--bit-depth 16\|24\|32\|32f\|float32`, `--fft-size 2048\|4096`, `--max-seconds <sec>`, `--save-ir <file>`, `--load-ir <file>`, `--preset <slug>`, `--params-json <file\|->`, `--write-patch <file\|->`, `--export-stems <dir>`, `--stem-prefix <name>`, `--mutate <0..1>`, `--mutate-all`, `--seed <seed>`, `--extreme`, `--json`, `-q, --quiet` |
| **Layer Solo / Mute** | `--solo body\|hits\|dust` (repeatable), `--mute body\|hits\|dust` (repeatable), `--layers <body\|hits\|dust\|all>` (comma-separated), `--only-body`, `--only-hits`, `--only-dust` |
| **Stage 1 Chimera (`chimera`)** | `--recipe <slug>`, `--align loop\|stretch\|trim`, `--body <0..1>`, `--drift <0..1>`, `--transients <0..1>`, `--dust <0..1>` |
| **Stage 2 Macro Lenses** | `--pitch-erb <erb>`, `--pitch-semitones <st>`, `--dispersion <ratio>`, `--time-stretch <ratio>`, `--tone-tilt <-1..1>`, `--micro-drift <ratio>` *(and `--drift` on `sculpt`)*, `--punch <ratio>`, `--tonal-mix <ratio>`, `--dust-mix <ratio>` |
| **Stage 3 Psychoacoustics** | `--sub-lock <0..1>` *(alias `--sub-clean`)*, `--sub-clean-cutoff <hz>`, `--sub-mono`, `--blend-clash <-1..1>` *(alias `--dissonance`)*, `--grit <0..2>` *(alias `--roughness`)*, `--missing-fund <0..1>` |
| **Stage 4 Nonlinear Chamber** | `--squeeze <0..1>`, `--squeeze-ratio <ratio>` *(default `2.5`; `1.0` disables squeeze)*, `--warmth <drive>`, `--warmth-bias <-1..1>` *(alias `--asymmetry`)*, `--fracture <0..1>`, `--duck <0..1>`, `--duck-dust <0..1>`, `--duck-release-ms <ms>`, `--shimmer <0..1>`, `--body-fx <0..1>` *(alias `--tonal-nl`)*, `--hits-fx <0..1>` *(alias `--transient-nl`)*, `--dust-fx <0..1>` *(alias `--dust-nl`)*, `--bypass-{body,hits,dust}-fx` *(`--bypass-hits-fx` aliases `--preserve-transients`; clears per-layer warmth/squeeze overrides)*, `--no-bypass-{body,hits,dust}-fx`, `--bypass-hits-squeeze` *(alias `--preserve-transient-crest`)*, `--no-bypass-hits-squeeze` *(aliases `--no-preserve-transient-crest`, `--no-preserve-transients`)*, `--{body,hits,dust}-squeeze <0..1>`, `--{body,hits,dust}-warmth <drive>` |
| **Stage 5 Output Trim** | `--output-gain-db <db>`, `--bypass-ceiling` *(disables the 0.9999 soft-ceiling limiter; pair with `--bit-depth 32f` for float headroom)* |

Precedence: `SculptParams::default()` -> `--recipe` (`chimera`) -> `--preset` -> `--params-json` (partial merge on top of recipe/preset) -> explicit CLI flags -> `--mutate`.

**Synchronized JSON Mirror Pairs & Critical-Band Proximity (`P23`):**
- Two macro/psycho pairs are strictly synchronized across presets, CLI, HTTP API, and Workbench UI: `psycho.sub_clean_strength` <-> `macros.sub_lock` and `psycho.dissonance_gravity` <-> `macros.blend_clash`.
- **Canonical keys vs. v0.1 mirror:** `psycho.dissonance_gravity` and `psycho.sub_clean_strength` are canonical, so partial JSON patches and Rust callers only need to set one key (browser patch export emits only the canonical `psycho.*` keys, and `macros.*` exists solely as an auto-synced v0.1 mirror).
- **Symmetric patch-merge precedence:** When merging a JSON patch against a base patch, if only one key of a pair is present or differs from base, both siblings take that key's value; if both differ from base, canonical `psycho.*` wins.
- **Deprecated v0.1 compatibility mirrors:** All canonical JSON outputs (`GET /api/presets`, `GET /api/patch`, `POST /api/export` sidecars, Web UI patch export, and CLI `--write-patch` / `--json`) emit only canonical `psycho.sub_clean_strength` and `psycho.dissonance_gravity` (omitting `macros.sub_lock` and `macros.blend_clash`), while incoming JSON patch mergers (`--params-json`, `POST /api/patch`, `POST /api/preview`) and Rust `SculptParams` fields still accept `macros.sub_lock` and `macros.blend_clash` as deprecated auto-synced v0.1 compatibility mirrors (hand-authored JSON patches should edit `psycho.*` or omit the unused mirror; if both differ from base and disagree, canonical `psycho.*` wins and emits a conflict warning).
- **Critical-band proximity (`< 1 ERB`):** `dissonance_gravity` / `blend_clash` smooths beating chord clash or adds bell-like harmonic tension between upper partials (`>= sub_clean_cutoff_hz`) [Plomp–Levelt curve], which peaks near `0.25 ERB` and decays beyond `1 ERB`; wide dispersion (`--dispersion`) spreads partials farther apart in ERB, reducing pairwise critical-band shift.

Built-in presets (`17` total, inspect any via `sacredwaves presets <slug>`, plus short aliases like `unedited`, `glass_bell`, `hits_only`, `extreme_glass`, `lofi`, `lofi_cassette`, `sp404`, `vhs`, `mpc12`, `industrial`): `01_unedited_rebuild`, `02_inharmonic_glass_bell`, `03_per_layer_squeeze_warmth`, `04_digital_fracture`, `05_body_only`, `06b_hits_only`, `06_dust_only`, `07_psycho_dissonance_sublock`, `08_extreme_glass_fracture`, `09_dusty_lofi_cassette`, `10_clean_sub_phone_bass`, `11_shimmer_chord_polish`, `12_sp404_vinyl_glue`, `13_vhs_wobble_pad`, `14_glacial_ambient_drone`, `15_mpc12_crunch`, `16_industrial_techno_punch`.

**Non-Destructive CLI Solo Tip:** Whereas `05_body_only`, `06b_hits_only`, and `06_dust_only` zero the muted layers' mix macros (keeping `05 -> 06 -> 06b` numerical slug ordering for v0.1 stability while Web UI buttons and `--only-body` / `--only-hits` / `--only-dust` follow physical `Body -> Hits -> Dust` order), passing `--only-body`, `--only-hits`, or `--only-dust` (`--solo body|hits|dust`) applies a non-destructive layer solo on top of any `--preset` (matching the Web UI's `Body Only` / `Hits Only` / `Dust Only` buttons).

Built-in Chimera recipes (`7` total): `body_x_drum_hits`, `sub_x_creature_drift`, `vocal_formant_ghost`, `metallic_impact_swap`, `hyperpop_glitch_fusion`, `808_punch_graft`, `formant_choir_doubler`.

<details><summary><strong>analyze --json Normalization Formulas (math reference)</strong></summary>

### `analyze --json` Normalization Formulas

- `band_energy_histogram`: 48 ERB bins normalized to sum to `1.0` (`hist[b] / sum(hist)` when non-silent; each bin is its fraction of total perceptual energy).
- `band_loudness_histogram`: 48 ERB bins peak-normalized to `[0, 1]` and μ-law compressed (`ln(1 + 9 * (hist[b] / max(hist))) / ln(10)` via `ear_space::loudness_map(9.0, ...)`).
- `layer_histograms`: `{ "tonal": [...], "transients": [...], "dust": [...] }` 48-band ERB energy spectra scaled via `compute_pcm_macro_telemetry` (`scale_layer_histogram` to PCM `layer_energies`, normalized so `sum(tonal) + sum(transients) + sum(dust)` matches `sum(profile.band_energy_histogram)`) in default mode, or via Parseval IR (`compute_ir_layer_histograms`) under `--fast`.
- `transient_density_hz`: channel-averaged active transient attack rate in hits/sec (`active_events / num_channels / duration_sec`, counting only events with non-zero energy `> 1e-18`).
- `drift_volatility`: energy-weighted RMS pitch-drift deviation in ERB (`sqrt(sum(amp^2 * erb_drift^2) / sum(amp^2))`, or `0.0` when `sum(amp^2) <= 1e-18`).
- `sub_cutoff_hz`: sub-bass reference cutoff in Hz (`100.0`) emitted inside `profile`.
- `sub_bass_ratio`: fraction of normalized spectral energy below `sub_cutoff_hz` (`100.0` Hz): `sum(hist[b] for band_center_hz[b] < 100.0)` clamped to `[0.0, 1.0]` (falling back to `sub_tonal_energy / total_energy`).
- `sub_lr_correlation`: cosine similarity of stereo L/R sub-band (`< 100.0` Hz) tonal phasors (`dot(L, R) / sqrt(||L||^2 * ||R||^2)` over `(frame, band)` phasors `(amp * cos(inst_phase), amp * sin(inst_phase))` clamped to `[-1.0, 1.0]`, falling back to `< 100.0` Hz dust envelopes, or `1.0` for mono / silent sub).
- `roughness_index`: energy-weighted pairwise Plomp–Levelt roughness across simultaneous active partials per `(channel, frame)`: `sum(2 * a_i * a_j * plomp_levelt_roughness(|erb_i - erb_j|)) / sum((sum a_i)^2)` clamped to `[0.0, 1.0]` (`0.0` when `< 2` partials are active).
- `identity_null_db`: relative reconstruction error `max(-300.0, 10 * log10(sum((orig - recon)^2) / max(sum(orig^2), 1e-30)))` in dB; emits `-300.0` (`DBFS_FLOOR`) as the exact lossless sentinel when `err_sq <= 0.0`.
- `tonal_plus_transient_capture_db`: relative reconstruction residual of Body + Hits (`LayerMask { tonal: true, transients: true, dust: false }`) relative to the original input in dB, clamped at `-300.0` dB (`null` under `--fast`).
- `band_lr_correlation`: 48-band ERB stereo Left/Right phasor cosine similarity in `[-1.0, 1.0]` (`dot(L, R) / sqrt(||L||^2 * ||R||^2)`, falling back to dust envelopes when tonal band energy is silent, and `1.0` for mono/silent bands).
- `band_lr_energy_weights`: 48-band ERB non-negative stereo energy weights (`sqrt(||L||^2 * ||R||^2)` when stereo, `0.5 * (||L||^2 + ||R||^2)` when single-sided, `0.0` when silent; `ir_band_energy_histogram` clamped `>= 0` for mono) used to compute dynamic sub-bass L/R correlation across any `< cutoff Hz` window.
- `energy_estimator`, `parseval_layer_energies` & `parseval_layer_percentages`: `energy_estimator` reports `"time_domain_pcm"` in default mode (`layer_energies` / `layer_percentages` from synthesized PCM squared sums) or `"parseval_ir_fast"` under `--fast`, while `parseval_layer_energies` and `parseval_layer_percentages` in `analyze --json` are always Parseval IR metrics.
- `anatomy`: unified 14-key object (`fft_size`, `hop_size`, `num_bands`, `num_frames`, `partial_count`, `tonal_track_count`, `partial_point_count`, `significant_partial_count`, `transient_count`, `transient_event_count`, `dust_rms`, `band_center_hz`, `band_center_erb`, `band_bandwidth_hz`) emitted identically by CLI `analyze --json`, CLI `inspect-ir --json` (`.swir`), and HTTP `POST /api/analyze`.
- CLI `analyze --json` & `POST /api/analyze` unified schema (`"energy_estimator": "time_domain_pcm"`): both `sacredwaves analyze --json` (default non-`--fast` mode) and `POST /api/analyze` share `compute_pcm_macro_telemetry`, emitting unified time-domain PCM `profile.*` (including `band_energy_histogram`, `band_loudness_histogram`, `sub_cutoff_hz`: `100`, `sub_bass_ratio`, `mean_erb_centroid`, `spectral_spread_erb`, and `*_energy_ratio`) and `layer_histograms` matching `POST /api/preview` on identity rebuild (`0.0%` / `0.00 ERB` phantom diff), while preserving Parseval-IR baselines under `"ir_profile"`, `"ir_band_energy_histogram"`, and `"ir_layer_histograms"`. Under `analyze --fast --json` (`"energy_estimator": "parseval_ir_fast"`), `"profile"` and `"layer_histograms"` match the Parseval-IR baselines (`"ir_profile"` and `"ir_layer_histograms"`).

</details>

<details><summary><strong>HTTP Workbench API (endpoints &amp; JSON schemas)</strong></summary>

## HTTP Workbench API

`sacredwaves serve` binds a loopback HTTP/1.1 server (`127.0.0.1:<port>`, `--port 0` supported, 50 MB body cap, 120s socket timeout) with CORS headers (`Access-Control-Allow-Origin: *`).

| Endpoint | Method(s) | Purpose |
| :--- | :--- | :--- |
| `/` , `/index.html` | `GET`, `HEAD` | Serves the zero-framework HTML Workbench UI. |
| `/style.css` | `GET`, `HEAD` | Serves the Workbench stylesheet (`text/css; charset=utf-8`). |
| `/app.js` | `GET`, `HEAD` | Serves the vanilla JavaScript Workbench client (`application/javascript; charset=utf-8`). |
| `/favicon.ico` | `GET`, `HEAD` | Serves the embedded SVG icon (`image/svg+xml`). |
| `*` | `OPTIONS` | CORS preflight (`204 No Content`). |
| `/api/health` | `GET` | Server health probe (`status`, `version`, `slots_loaded`). |
| `/api/fixtures` | `GET` | Lists `demo:corner1..4`, optional `$SACREDWAVES_FIXTURES_DIR` files, and `exports/` WAVs. |
| `/api/presets` | `GET` | Returns `schema_version`, 17 presets (`presets`), 7 Chimera recipes (`chimera_recipes`), `defaults`, `chimera_defaults`, and canonical `normal`/`extreme` `ranges`. |
| `/api/slots` | `GET`, `DELETE` | Lists loaded slots, or deletes `?slot=<id>` (or all slots if `slot` is omitted). |
| `/api/original` | `GET`, `HEAD` | Streams dry WAV (`?slot=<id>`, optional `?bit_depth=16\|24\|32`; defaults to 24-bit, auto-uses 32f if `peak > 1.0`). |
| `/api/exports/<relpath>` | `GET`, `HEAD` | Downloads an exported `.wav`, `.json`, or `.zip` file (safe relative subpaths under `exports/`). |
| `/api/patch` | `GET`, `POST` | Reads or updates the server's active `SculptParams` (+ optional `chimera`) patch and returns `X-Active-Patch-Version`. |
| `/api/analyze` | `POST` | Analyzes a disk path, `demo:corner*`, `fixture:*`, or `export:*` into a named slot. |
| `/api/upload` | `POST` | Decodes raw audio bytes (`?slot=<id>&name=<file>&max_seconds=<sec>&fft_size=<2048\|4096>`). |
| `/api/swap` | `POST` | Swaps `slot_a` (`host`) and `slot_b` (`donor`) and their bounce undo stacks in memory. |
| `/api/bounce` | `POST` | Resamples sculpted/chimera audio (honoring solo/mute `LayerMask`) back into `target_slot` with 3-deep undo. |
| `/api/undo-bounce` | `POST` | Restores the prior slot decomposition from the bounce undo stack. |
| `/api/preview` | `POST` | Renders sculpted WAV (or JSON via `?telemetry=json`) with per-`host_id` cancellation (`499`) and telemetry headers (uses `/api/patch` when `params`/`preset`/`recipe`/`chimera` are omitted). |
| `/api/export` | `POST` | Writes `16`/`24`/`32`-bit WAV + `.json` patch sidecar to `exports/` and returns `download_url`. |
| `/api/export-stems` | `POST` | Exports isolated `body`, `hits`, and `dust` WAV stems and returns per-stem download URLs. |
| `/api/export-stems-zip` | `GET`, `POST` | Packages isolated `body`, `hits`, and `dust` WAV stems plus JSON sidecar into a `.zip` download in `exports/`. |

### Minimal JSON Schemas

- **`GET /api/health` (`200 OK`):**
  ```json
  { "status": "ok", "version": "0.1.0", "slots_loaded": 1 }
  ```
- **`DELETE /api/slots?slot=host` (`200 OK`):**
  ```json
  { "deleted": 1, "remaining": 0 }
  ```
- **`POST /api/analyze` Request (`200 OK` returns unified `schema_version: 1` CLI/HTTP slot telemetry incl. `schema_version`, `energy_estimator: "time_domain_pcm"`, `layer_energies`, `layer_percentages`, `parseval_layer_energies`, `parseval_layer_percentages`, `per_channel`, `anatomy`, unified PCM `profile` & `layer_histograms`, Parseval-IR `ir_profile`, `ir_band_energy_histogram`, `ir_layer_histograms`, `identity_null_db`, `tonal_plus_transient_capture_db`, `significant_partial_count`, `profile.sub_lr_correlation` / `ir_profile.sub_lr_correlation`, `band_lr_correlation`, `band_lr_energy_weights`, `fft_size`, `cli_path`):**
  ```json
  { "path": "demo:corner1", "slot": "host", "max_seconds": 12, "fft_size": 2048 }
  ```
- **`GET /api/patch` (`200 OK`, header `X-Active-Patch-Version`):**
  ```json
  {
    "extreme_physics": false,
    "output_gain_db": 0,
    "bypass_ceiling": false,
    "macros": { "pitch_shift_erb": 0, "...": "..." },
    "nonlinear": { "squeeze_amount": 0, "squeeze_ratio": 2.5, "...": "..." },
    "psycho": { "dissonance_gravity": 0, "sub_clean_strength": 0, "...": "..." },
    "layer_mask": { "tonal": true, "transients": true, "dust": true }
  }
  ```
- **`POST /api/patch` Request & Response (`200 OK`, increments `X-Active-Patch-Version`; accepts full or partial patches, `preset`/`recipe`, `layer_mask`, or `solo_*`/`mute_*`, and returns the merged patch shape of `GET /api/patch` + optional `"chimera"`):**
  ```json
  { "preset": "07_psycho_dissonance_sublock", "params": { "output_gain_db": -1.5 }, "layer_mask": { "tonal": true, "transients": false, "dust": true } }
  ```
- **`POST /api/export` Request & Response (`200 OK`, writes WAV + `.json` sidecar under `exports/`):**
  ```json
  { "mode": "single", "host_id": "host", "bit_depth": 24, "filename": "out.wav", "params": { "output_gain_db": -1.5 } }
  ```
  ```json
  {
    "exported_path": "exports/out.wav",
    "filename": "out.wav",
    "download_url": "/api/exports/out.wav",
    "sidecar_json_path": "exports/out.json",
    "sidecar_download_url": "/api/exports/out.json",
    "bytes": 123456,
    "bit_depth": "24",
    "duration_sec": 2.5,
    "rms_dbfs": -14.2,
    "peak_dbfs": -1.5,
    "pre_ceiling_peak_dbfs": -1.5,
    "crest_factor_db": 12.7,
    "channel_peaks_dbfs": [-1.5, -1.5],
    "channel_rms_dbfs": [-14.2, -14.2],
    "clipped_samples": 0,
    "ceiling_samples": 0,
    "limited_samples": 0,
    "over_0dbfs_samples": 0,
    "render_ms": 42
  }
  ```
- **`POST /api/preview` Request (`slot` aliases `host_id`; `preset` or `recipe` resolves base before merging `params`):**
  ```json
  {
    "mode": "single",
    "slot": "host",
    "preset": "09_dusty_lofi_cassette",
    "bit_depth": 16,
    "solo_tonal": false,
    "solo_transients": false,
    "solo_dust": false,
    "mute_tonal": false,
    "mute_transients": false,
    "mute_dust": false,
    "params": { "output_gain_db": -1.5, "bypass_ceiling": false }
  }
  ```
  - Without `?telemetry=json`: returns `audio/wav` (`Pcm16` by default, `Float32` when `bit_depth: 32`) plus headers `X-Render-Ms`, `X-Output-Duration-Sec`, `X-Output-Peak-Dbfs`, `X-Output-Rms-Dbfs`, `X-Pre-Ceiling-Peak-Dbfs`, `X-Output-Crest-Db`, `X-Output-Channel-Peaks`, `X-Output-Channel-Rms`, `X-Clipped-Samples`, `X-Ceiling-Samples`, `X-Limited-Samples`, `X-Over-0dbfs-Samples`, `X-Input-Sub-Lr-Corr`, `X-Output-Sub-Lr-Corr`, `X-Post-Render-Null-Db`, `X-Active-Patch-Version`, `X-Sculpted-Histogram`, `X-Layer-Histograms`, `X-Sculpted-Ratios`, `X-Sculpted-Profile`, `X-Waveform-Envelope`, and (when applicable) `X-Sculpt-Warnings`.
  - With `POST /api/preview?telemetry=json`: returns unified `schema_version: 1` CLI/HTTP telemetry JSON with `schema_version`, `render_ms`, `duration_sec`, `output_peak_dbfs`, `output_rms_dbfs`, `pre_ceiling_peak_dbfs`, `crest_factor_db`, `channel_peaks_dbfs`, `channel_rms_dbfs`, `clipped_samples`, `ceiling_samples`, `limited_samples`, `over_0dbfs_samples`, `post_render_null_db`, `layer_percentages`, `sculpted_histogram`, `layer_histograms`, `sculpted_ratios`, `sculpted_profile` (including `tonal_energy_ratio`, `transient_energy_ratio`, `dust_energy_ratio`, `band_energy_histogram`, `sub_lr_correlation`, and `input_sub_lr_correlation`), `waveform_envelope`, and optional `warnings`.

</details>

## Rust Library Quickstart

Add `sacredwaves_core` to `Cargo.toml` (`default` includes the HTTP `workbench` server; disable defaults for headless DSP):

```toml
[dependencies]
sacredwaves_core = { git = "https://github.com/clintburgos/sacredwaves2" }
# Or headless DSP only (zero HTTP server):
# sacredwaves_core = { git = "https://github.com/clintburgos/sacredwaves2", default-features = false }
```

```rust
use sacredwaves_core::{
    load_audio, AnatomyOperator, DefaultMorphologyDecomposer, MorphologyDecomposer,
    PhaseCoherentSynthesizer, SculptParams, UnifiedAnatomyOperator,
};

fn main() -> Result<(), sacredwaves_core::SculptError> {
    let audio = load_audio("demo:corner1_percussive")?;
    let anatomy = DefaultMorphologyDecomposer::new().decompose(&audio)?;
    let params = SculptParams::from_preset("02_inharmonic_glass_bell")?;
    let sculpted = UnifiedAnatomyOperator::new().apply(&anatomy, &params);
    let rendered = PhaseCoherentSynthesizer::new()
        .synthesize_params(&sculpted, &params)
        .audio;
    println!("rendered {:.2}s at {} Hz", rendered.duration_sec(), rendered.sample_rate);
    Ok(())
}
```

Examples: `cargo run --release -p sacredwaves_core --example sculpt_demo` and `cargo run --release -p sacredwaves_core --example chimera_demo`.

## Troubleshooting

- **Port `7878` already in use:** Pass `--port 7880` (or `--port 0` to bind an OS-assigned free port) to `sacredwaves serve`.
- **`sacredwaves` or `cargo` not on `PATH`:** Source `. "$HOME/.cargo/env"` for Rustup, and ensure `~/.cargo/bin` and `~/.local/bin` (default `./scripts/install.sh` target) are in your shell `PATH`.
- **Audio decoding errors (`.m4a`/`.mp4`/`.caf`/`.opus`/etc.):** `sacredwaves` decodes `.wav`, `.m4a`, `.mp4`, `.flac`, `.aif`, `.aiff`, `.mp3`, `.caf`, `.ogg`, `.opus`, and `.aac` (native `hound`/`symphonia` decoders plus `/usr/bin/afconvert` on macOS and `ffmpeg` fallback on `PATH`; install `ffmpeg` on Linux/Windows for exotic containers).
- **Lean `elan` fails to find toolchain:** Run `lake` commands from inside `cd proofs` so `elan` reads `proofs/lean-toolchain` (`leanprover/lean4:v4.36.0`).
- **Clipping on 16/24-bit export under `--extreme` or `--bypass-ceiling`:** Integer PCM hard-clips peaks above `0 dBFS`. Pass `--bit-depth 32f` (or `32`) to preserve float headroom, or lower `--output-gain-db`.

<details><summary><strong>Formal Verification (Lean 4 proofs &amp; Rust verification gate)</strong></summary>

## Formal Verification (Lean 4 <-> `theorem_gate.rs`)

All **30 theorems** across the 5 Lean 4 modules in [`proofs/SacredWaves.lean`](proofs/SacredWaves.lean) compile with zero `sorry`, zero `sorryAx`, and zero custom axioms (audited in [`proofs/SacredWaves/AxiomAudit.lean`](proofs/SacredWaves/AxiomAudit.lean)), and map 1-to-1 to active `#[test]` `proptest` invariants in [`crates/sacredwaves_core/tests/theorem_gate.rs`](crates/sacredwaves_core/tests/theorem_gate.rs).

**Lean-Free Rust Gate:** `theorem_gate.rs` parses `proofs/SacredWaves.lean` and `proofs/SacredWaves/*.lean` directly as text—no `lean` binary is required to run `cargo test`.

| Lean Theorem | Rust `theorem_gate.rs` Test | Bound Rust Symbol(s) | Proof Scope |
| :--- | :--- | :--- | :--- |
| [`PerceptualScale::erbFromHz_zero`](proofs/SacredWaves/PerceptualScale.lean#L31) | [`prop_erb_from_hz_zero`](crates/sacredwaves_core/tests/theorem_gate.rs#L571) | `ear_space::erb_from_hz` | Exact Formula Proof |
| [`PerceptualScale::erbFromHz_strictMono`](proofs/SacredWaves/PerceptualScale.lean#L35) | [`prop_erb_from_hz_strict_mono`](crates/sacredwaves_core/tests/theorem_gate.rs#L577) | `ear_space::erb_from_hz` | Exact Formula Proof |
| [`PerceptualScale::hzFromErb_leftInverse`](proofs/SacredWaves/PerceptualScale.lean#L46) | [`prop_hz_from_erb_left_inverse`](crates/sacredwaves_core/tests/theorem_gate.rs#L586) | `ear_space::{hz_from_erb, erb_from_hz}` | Exact Formula Proof |
| [`PerceptualScale::erbFromHz_rightInverse`](proofs/SacredWaves/PerceptualScale.lean#L60) | [`prop_erb_from_hz_right_inverse`](crates/sacredwaves_core/tests/theorem_gate.rs#L593) | `ear_space::{erb_from_hz, hz_from_erb}` | Exact Formula Proof |
| [`PerceptualScale::erbScale_subadditive_nonneg`](proofs/SacredWaves/PerceptualScale.lean#L69) | [`prop_erb_scale_subadditive_nonneg`](crates/sacredwaves_core/tests/theorem_gate.rs#L600) | `ear_space::erb_from_hz` | Exact Formula Proof |
| [`PerceptualScale::loudnessMap_unit_bounds`](proofs/SacredWaves/PerceptualScale.lean#L99) | [`prop_loudness_map_unit_bounds`](crates/sacredwaves_core/tests/theorem_gate.rs#L610) | `ear_space::loudness_map` | Idealized Specification Model |
| [`Filterbank::filterbank_perfect_reconstruction`](proofs/SacredWaves/Filterbank.lean#L20) | [`prop_filterbank_perfect_reconstruction`](crates/sacredwaves_core/tests/theorem_gate.rs#L632) | `CosineEarFilterbank::{analyze_channel, synthesize_channel, shape_bands_time}` | Exact Formula Proof |
| [`Filterbank::filterbank_energy_conservation`](proofs/SacredWaves/Filterbank.lean#L27) | [`prop_filterbank_energy_conservation`](crates/sacredwaves_core/tests/theorem_gate.rs#L674) | `EarGrid::band_weights` | Exact Formula Proof |
| [`Filterbank::filterbank_band_bounded`](proofs/SacredWaves/Filterbank.lean#L35) | [`prop_filterbank_band_bounded`](crates/sacredwaves_core/tests/theorem_gate.rs#L691) | `CosineEarFilterbank::analyze_channel`, `EarGrid::band_weights` | Exact Formula Proof |
| [`Filterbank::morphology_split_identity`](proofs/SacredWaves/Filterbank.lean#L52) | [`prop_morphology_split_identity`](crates/sacredwaves_core/tests/theorem_gate.rs#L717) | `CosineEarFilterbank::{analyze_channel, synthesize_channel}` | Idealized Specification Model |
| [`PhaseCoherence::phase_step_bounded`](proofs/SacredWaves/PhaseCoherence.lean#L28) | [`prop_phase_step_bounded`](crates/sacredwaves_core/tests/theorem_gate.rs#L756) | `resynth::integrate_phase` | Exact Formula Proof |
| [`PhaseCoherence::phase_accumulator_telescope`](proofs/SacredWaves/PhaseCoherence.lean#L33) | [`prop_phase_accumulator_telescope`](crates/sacredwaves_core/tests/theorem_gate.rs#L768) | `resynth::integrate_phase` | Exact Formula Proof |
| [`PhaseCoherence::phase_unit_circle_bounded`](proofs/SacredWaves/PhaseCoherence.lean#L42) | [`prop_phase_unit_circle_bounded`](crates/sacredwaves_core/tests/theorem_gate.rs#L784) | `resynth::{integrate_phase, synthesize_tonal_layer}` | Exact Formula Proof |
| [`PhaseCoherence::onset_phase_alignment`](proofs/SacredWaves/PhaseCoherence.lean#L46) | [`prop_onset_phase_alignment`](crates/sacredwaves_core/tests/theorem_gate.rs#L827) | `resynth::{integrate_phase, synthesize_tonal_layer}` | Exact Formula Proof |
| [`PhaseCoherence::stretch_phase_continuity`](proofs/SacredWaves/PhaseCoherence.lean#L81) | [`prop_stretch_phase_continuity`](crates/sacredwaves_core/tests/theorem_gate.rs#L894) | `resynth::synthesize_tonal_layer` | Idealized Specification Model |
| [`NonlinearBounds::warmth_zero_at_zero`](proofs/SacredWaves/NonlinearBounds.lean#L55) | [`prop_warmth_zero_at_zero`](crates/sacredwaves_core/tests/theorem_gate.rs#L945) | `nonlinear_chamber::asymmetric_warmth` | Exact Formula Proof |
| [`NonlinearBounds::warmth_strictly_bounded`](proofs/SacredWaves/NonlinearBounds.lean#L60) | [`prop_warmth_strictly_bounded`](crates/sacredwaves_core/tests/theorem_gate.rs#L953) | `nonlinear_chamber::asymmetric_warmth` | Exact Formula Proof |
| [`NonlinearBounds::warmth_strictly_mono`](proofs/SacredWaves/NonlinearBounds.lean#L72) | [`prop_warmth_strictly_mono`](crates/sacredwaves_core/tests/theorem_gate.rs#L968) | `nonlinear_chamber::asymmetric_warmth` | Exact Formula Proof |
| [`NonlinearBounds::squeeze_bounded_gain`](proofs/SacredWaves/NonlinearBounds.lean#L82) | [`prop_squeeze_bounded_gain`](crates/sacredwaves_core/tests/theorem_gate.rs#L979) | `nonlinear_chamber::bucket_squeeze` | Exact Formula Proof |
| [`NonlinearBounds::fracture_passive_bound`](proofs/SacredWaves/NonlinearBounds.lean#L99) | [`prop_fracture_passive_bound`](crates/sacredwaves_core/tests/theorem_gate.rs#L991) | `nonlinear_chamber::stepped_fracture` | Exact Formula Proof |
| [`NonlinearBounds::coupled_layer_finite_bound`](proofs/SacredWaves/NonlinearBounds.lean#L131) | [`prop_coupled_layer_finite_bound`](crates/sacredwaves_core/tests/theorem_gate.rs#L1002) | `nonlinear_chamber::transient_duck_gain` | Idealized Specification Model |
| [`NonlinearBounds::transientDuckEnvelope_bounded`](proofs/SacredWaves/NonlinearBounds.lean#L143) | [`prop_transient_duck_envelope_bounded`](crates/sacredwaves_core/tests/theorem_gate.rs#L1016) | `nonlinear_chamber::transient_duck_gain` | Exact Formula Proof |
| [`NonlinearBounds::nearestFracture_error_bound`](proofs/SacredWaves/NonlinearBounds.lean#L161) | [`prop_nearest_fracture_error_bound`](crates/sacredwaves_core/tests/theorem_gate.rs#L1034) | `nonlinear_chamber::nearest_fracture` | Exact Formula Proof |
| [`NonlinearBounds::audioWarmth_zero_at_zero`](proofs/SacredWaves/NonlinearBounds.lean#L187) | [`prop_audio_warmth_zero_at_zero`](crates/sacredwaves_core/tests/theorem_gate.rs#L1049) | `nonlinear_chamber::apply_audio_warmth` | Exact Formula Proof |
| [`NonlinearBounds::audioWarmth_bounded`](proofs/SacredWaves/NonlinearBounds.lean#L209) | [`prop_audio_warmth_bounded`](crates/sacredwaves_core/tests/theorem_gate.rs#L1057) | `nonlinear_chamber::apply_audio_warmth` | Exact Formula Proof |
| [`EnvelopeTransport::envelope_lerp_mass_conserved`](proofs/SacredWaves/EnvelopeTransport.lean#L50) | [`prop_envelope_lerp_mass_conserved`](crates/sacredwaves_core/tests/theorem_gate.rs#L1078) | `chimera::envelope_lerp` | Exact Formula Proof |
| [`EnvelopeTransport::quantile_transport_mass_conserved`](proofs/SacredWaves/EnvelopeTransport.lean#L66) | [`prop_quantile_transport_mass_conserved`](crates/sacredwaves_core/tests/theorem_gate.rs#L1096) | `chimera::transport_distribution` | Idealized Specification Model |
| [`EnvelopeTransport::envelope_transport_constant_speed`](proofs/SacredWaves/EnvelopeTransport.lean#L91) | [`prop_envelope_transport_constant_speed`](crates/sacredwaves_core/tests/theorem_gate.rs#L1114) | `chimera::quantile_displace` | Exact Formula Proof |
| [`EnvelopeTransport::plomp_levelt_roughness_bounded`](proofs/SacredWaves/EnvelopeTransport.lean#L152) | [`prop_plomp_levelt_roughness_bounded`](crates/sacredwaves_core/tests/theorem_gate.rs#L1144) | `psychoacoustics::plomp_levelt_roughness` | Exact Formula Proof |
| [`EnvelopeTransport::sub_lock_preserves_fundamental`](proofs/SacredWaves/EnvelopeTransport.lean#L227) | [`prop_sub_lock_preserves_fundamental`](crates/sacredwaves_core/tests/theorem_gate.rs#L1154) | `psychoacoustics::apply_sub_clean_lock` | Idealized Specification Model |

### Idealized Model vs. Rust Deltas

- **Unit-interval & signed clamping:** `loudnessMap_unit_bounds` proves `[0, 1]` behavior for `μ > 0`, whereas `ear_space::loudness_map` extends symmetrically to `[-1, 1]` via `x.signum()` and returns `x` unchanged when `mu <= 0`. `erb_from_hz` and `hz_from_erb` clamp negative inputs to `0.0`.
- **Discrete STFT & 3-layer decomposition:** `morphology_split_identity` assumes an exact partition-of-unity sum; live Rust operates over windowed `2048`/`4096`-pt Hann overlap-add (`< -90 dB` filterbank null; `< -35 dB` full decompose -> rebuild null).
- **Onset fades, ducking floor & sub-lock:** `synthesize_tonal_layer` applies a 5 ms Hann onset/offset fade and optional DC blocker + RMS compensation on warmed layers; `transient_duck_gain` uses the floor-clamped exponential release `max(0.15, 1 - 0.85 * d * e)` (also proved via `transientDuckEnvelope_bounded`); `apply_sub_clean_lock` additionally scales partial/dust drift and tames close beaters (`< 0.35 ERB`).
- **Quantile transport:** `quantile_transport_mass_conserved` models discrete pushforward mass conservation; `chimera::transport_distribution` computes piecewise-linear quantile CDF pushforward over the `48`-band ERB histogram.

### `ℝ -> f64` IEEE-754 Tolerances

- **`tanh` Saturation at Extreme Drive:** `warmth_strictly_bounded` and `audioWarmth_bounded` prove strict `< 1` over `ℝ`; in IEEE-754 `f64`, `f64::tanh` rounds to `1.0` when `|d*x + c| >= ~19.1`, so `theorem_gate.rs` verifies strict `< 1.0` for nominal drives (`<= 3.0`, `|x| <= 4.0`) and `<= 1.0` for extreme drives (`<= 20.0`, `|x| <= 10.0`).
- **Numerical Residuals:** Algebraic and transcendental identities hold within `1e-12` to `1e-9 * (1 + |x|)`; filterbank STFT overlap-add reconstruction holds within `< -90 dB`; full decompose -> identity resynthesize holds within `< -35 dB` null residual and `<= ±0.5 dB` RMS drift.

### Optional Local Lean 4 Verification & Axiom Audit

`proofs/lean-toolchain` pins `leanprover/lean4:v4.36.0`, so run all `lake` commands from inside `proofs/` (otherwise `elan` will not resolve the pinned toolchain). `lake exe cache get` downloads prebuilt Mathlib4 `.olean` binaries (required once so Lean does not recompile Mathlib from scratch), and `AxiomAudit.lean` takes ~30–40s to elaborate and verify all 30 theorems:

```sh
# Install elan (only needed to re-check Lean proofs locally) and load lake/lean into PATH
curl https://raw.githubusercontent.com/leanprover/elan/master/elan-init.sh -sSf | sh -s -- -y
. "$HOME/.elan/env"

cd proofs
lake exe cache get
lake build
lake env lean SacredWaves/AxiomAudit.lean
```

### Full Rust Verification Gate

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
cargo test -p sacredwaves_core --no-default-features
cargo test --workspace --release
cargo run --release -p sacredwaves_core --example sculpt_demo
cargo run --release -p sacredwaves_core --example chimera_demo
```

</details>

<details><summary><strong>Module Map (source file responsibilities)</strong></summary>

## Module Map

| Path | Single-Sentence Responsibility |
| :--- | :--- |
| `.github/workflows/ci.yml` | Runs Rust formatting, Clippy, rustdoc, MSRV `1.85`, JS syntax, installer lint, and tamper-proof Lean 4 axiom verification. |
| `.github/workflows/release.yml` | Cross-compiles `sacredwaves` release archives and SHA-256 checksums across Linux, macOS Intel/ARM, and Windows on `v*` tags. |
| `Cargo.toml`, `crates/*/{Cargo.toml}` | Defines workspace metadata (`rust-version = "1.85"`), `sacredwaves_core` features, and `sacredwaves_cli` binary targets. |
| `proofs/lean-toolchain` | Pins the repository Lean 4 toolchain (`leanprover/lean4:v4.36.0`) for `elan` and `lake`. |
| `proofs/lakefile.toml`, `proofs/lake-manifest.json` | Configures the `SacredWaves` Lake package and locks the `mathlib4` `v4.36.0` dependency graph. |
| `proofs/SacredWaves.lean` | Re-exports the five Lean 4 proof modules governing perceptual scale, filterbank conservation, phase coherence, nonlinear bounds, and envelope transport. |
| `proofs/SacredWaves/PerceptualScale.lean` | Formalizes the Glasberg–Moore ERB-rate coordinate transform, its exact inverse, non-negative subadditivity, and perceptual μ-law loudness bounds. |
| `proofs/SacredWaves/Filterbank.lean` | Formalizes partition-of-unity perceptual filterbank reconstruction, energy conservation, per-band energy bounds, and the 3-morphology split identity. |
| `proofs/SacredWaves/PhaseCoherence.lean` | Formalizes onset-locked instantaneous phase integration, telescoping phase accumulation, unit-circle boundedness, and Lipschitz phase continuity under positive time stretch. |
| `proofs/SacredWaves/NonlinearBounds.lean` | Formalizes per-layer nonlinear bounds covering zero-DC bounded monotone saturation, unity-slope audio warmth, bounded compression, passive fracture, and bounded ducking. |
| `proofs/SacredWaves/EnvelopeTransport.lean` | Formalizes mass-conserving envelope interpolation and quantile pushforward transport, constant-speed W1 geodesics, bounded Plomp–Levelt roughness, and sub-bass fundamental locking. |
| `proofs/SacredWaves/AxiomAudit.lean` | Audits all 30 exported theorems across the five proof modules to confirm exclusive reliance on standard Lean axioms. |
| `crates/sacredwaves_core/src/lib.rs` | Exposes the `sacredwaves_core` DSP modules, ergonomic crate-root re-exports, 3-morphology IR traits, and runnable quickstart doctest. |
| `crates/sacredwaves_core/src/types.rs` | Defines `AudioBuffer`, `SoundAnatomy`, parameter structs, `LayerMask`, `SynthesizeResult`, and extensible DSP trait boundaries. |
| `crates/sacredwaves_core/src/demo_fixtures.rs` | Synthesizes four deterministic stereo `demo:corner1..4` fixtures in memory for zero-file onboarding and regression testing. |
| `crates/sacredwaves_core/src/audio_io.rs` | Resolves `demo:` URIs or decodes `.wav`/`.m4a`/`.mp4`/`.flac`/`.aif`/`.aiff`/`.mp3`/`.caf`/`.ogg`/`.opus`/`.aac` stems into normalized buffers, computes quantized stats, and encodes 16/24/32f `.wav` exports. |
| `crates/sacredwaves_core/src/ear_space.rs` | Implements forward/inverse Glasberg–Moore ERB coordinates, μ-law loudness mapping, and the partition-of-unity `CosineEarFilterbank`. |
| `crates/sacredwaves_core/src/transient_split.rs` | Isolates time-localized percussive attacks across ERB bands prior to tonal tracking so transients never smear. |
| `crates/sacredwaves_core/src/tonal_threads.rs` | Tracks polyphonic and inharmonic inner-ear partial trajectories while separating smooth frequency contours from living micro-drift. |
| `crates/sacredwaves_core/src/dust_bed.rs` | Factors the non-tonal, non-impulsive residual into ERB band envelopes paired with the preserved empirical grit excitation seed. |
| `crates/sacredwaves_core/src/macro_lenses.rs` | Extracts macro telemetry profiles (including ERB loudness histograms and sub L/R correlation) and applies Stage 2 macro warps to `SoundAnatomy`. |
| `crates/sacredwaves_core/src/nonlinear_chamber.rs` | Applies bounded per-bucket squeeze, unity-loudness asymmetric warmth, stepped/nearest fracture, and per-layer coupling to `SoundAnatomy`. |
| `crates/sacredwaves_core/src/psychoacoustics.rs` | Computes Plomp–Levelt roughness, stereo-pooled dissonance gravity, sub-bass locking/mono-fold, and missing-fundamental harmonics. |
| `crates/sacredwaves_core/src/presets.rs` | Defines canonical `parameter_ranges`, 17 built-in presets, 7 chimera recipes, validated JSON patch merge/parse helpers, and `UnifiedAnatomyOperator`. |
| `crates/sacredwaves_core/src/chimera.rs` | Cross-grafts body envelopes, micro-drift, transient hits, and dust excitation between host and donor `SoundAnatomy` instances via optimal transport. |
| `crates/sacredwaves_core/src/resynth.rs` | Reconstructs PCM audio via onset-locked phase integration, localized transient injection, energy-normalized stretched dust, output trim, and soft ceiling. |
| `crates/sacredwaves_core/src/workbench_server.rs` | Serves the zero-framework local HTTP workbench API, manages cached slots/bounce history, renders cancellable previews, and exports WAVs/stems. |
| `crates/sacredwaves_core/web/{index.html,style.css,app.js}` | Implements the accessible dark-studio Workbench UI with live ERB spectrum/waveform/delta canvas, solo/mute bar, and keyboard shortcuts. |
| `crates/sacredwaves_core/examples/{sculpt_demo,chimera_demo}.rs` | Demonstrates programmatic loading, decomposition, sculpting, chimera grafting, and synthesis on `demo:corner*` fixtures. |
| `crates/sacredwaves_core/tests/{theorem_gate,challenger_regressions,torture_suite}.rs` | Verifies 1-to-1 Lean theorem coverage, edge-case DSP regressions, and 4-corner torture renders. |
| `crates/sacredwaves_cli/src/main.rs` | Provides the `sacredwaves` CLI binary exposing `analyze`, `sculpt`, `chimera`, `presets`, `inspect-ir`, `stems`, `demo`, `torture-suite`, and `serve`. |
| `scripts/install.sh` | Installs the prebuilt `sacredwaves` release binary (`<5s`) or falls back to Cargo (`--path` locally or `--git` when piped). |

</details>

## Further Reading

- [DESIGN_SPEC.md](DESIGN_SPEC.md) — Architecture, signal contracts, phased roadmap, and explicit non-goals.
- [SPINOUT_PROMPTS.md](SPINOUT_PROMPTS.md) — Separated startup specs for `Oculta` / `Project Anomalous` and the sub-20 ms live voice transducer.
- [CONTRIBUTING.md](CONTRIBUTING.md) — Engineering invariants, PR rules, and verification gates.
- [CHANGELOG.md](CHANGELOG.md) — Release history.
- [SECURITY.md](SECURITY.md) — Local-first threat model, upload limits, and `symphonia` decoding disclosure.

## License

Licensed under the [MIT License](LICENSE).

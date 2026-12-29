//! Deterministic perceptual-morphology audio engine decomposing, sculpting, and resynthesizing sound in ERB coordinates.
//!
//! # Quickstart
//!
//! ```rust
//! use sacredwaves_core::{
//!     load_audio, AnatomyOperator, DefaultMorphologyDecomposer, MorphologyDecomposer,
//!     PhaseCoherentSynthesizer, SculptParams, UnifiedAnatomyOperator,
//! };
//!
//! let audio = load_audio("demo:corner1_percussive")?;
//! let anatomy = DefaultMorphologyDecomposer::new().decompose(&audio)?;
//! let params = SculptParams::from_preset("02_inharmonic_glass_bell")?;
//! let sculpted = UnifiedAnatomyOperator::new().apply(&anatomy, &params);
//! let rendered = PhaseCoherentSynthesizer::new()
//!     .synthesize_params(&sculpted, &params)
//!     .audio;
//! assert!(rendered.duration_sec() > 2.5);
//! # Ok::<(), sacredwaves_core::SculptError>(())
//! ```

#![warn(missing_docs)]

pub mod audio_io;
pub mod chimera;
pub mod demo_fixtures;
pub mod dust_bed;
pub mod ear_space;
pub mod macro_lenses;
pub mod nonlinear_chamber;
pub mod presets;
pub mod psychoacoustics;
pub mod resynth;
pub mod tonal_threads;
pub mod transient_split;
pub mod types;
#[cfg(feature = "workbench")]
pub mod workbench_server;

pub use audio_io::{
    encode_wav_bytes, load_audio, load_audio_bytes, measure_quantized_wav_stats, save_wav,
    trim_audio_seconds, QuantizedStats,
};
pub use chimera::DefaultChimeraComposer;
pub use demo_fixtures::{demo_corners, load_demo_corner, DemoFixtureSpec};
pub use dust_bed::DefaultMorphologyDecomposer;
pub use ear_space::CosineEarFilterbank;
pub use macro_lenses::{compute_band_lr_correlation_and_weights, DefaultMacroExtractor};
pub use nonlinear_chamber::collect_sculpt_warnings;
pub use presets::{
    builtin_chimera_recipes, builtin_presets, clamp_sculpt_params, find_chimera_recipe,
    find_param_range, find_preset, format_canonical_sculpt_params_json, format_chimera_params_json,
    format_sculpt_params_json, merge_sculpt_patch_json, parameter_ranges,
    parse_chimera_params_json, parse_patch_layer_mask, parse_patch_mode, parse_sculpt_patch_json,
    ChimeraRecipeSpec, ParamRange, PresetSpec, UnifiedAnatomyOperator,
};
pub use resynth::PhaseCoherentSynthesizer;
pub use types::*;

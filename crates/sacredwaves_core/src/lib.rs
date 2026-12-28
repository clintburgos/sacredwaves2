//! Deterministic perceptual-morphology audio engine decomposing, sculpting, and resynthesizing sound in ERB coordinates.

pub mod audio_io;
pub mod chimera;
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
pub mod workbench_server;

pub use chimera::DefaultChimeraComposer;
pub use dust_bed::DefaultMorphologyDecomposer;
pub use ear_space::CosineEarFilterbank;
pub use macro_lenses::DefaultMacroExtractor;
pub use presets::UnifiedAnatomyOperator;
pub use resynth::PhaseCoherentSynthesizer;
pub use types::*;

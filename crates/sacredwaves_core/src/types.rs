//! Core data structures, parameter configurations, error types, and modular trait boundaries for SacredWaves.

use std::error::Error;
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub struct AudioBuffer {
    pub sample_rate: u32,
    /// Per-channel planar audio normalized to [-1.0, 1.0] nominal range.
    /// Planar `channels[ch][sample]` avoids stride bugs across mono (len=1) and stereo (len=2).
    pub channels: Vec<Vec<f64>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportBitDepth {
    Pcm16,
    Pcm24,
    Float32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SculptError {
    Io(String),
    Decode(String),
    InvalidAudio(String),
    InvalidParameter(String),
}

impl fmt::Display for SculptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SculptError::Io(msg) => write!(f, "I/O error: {msg}"),
            SculptError::Decode(msg) => write!(f, "Decode error: {msg}"),
            SculptError::InvalidAudio(msg) => write!(f, "Invalid audio: {msg}"),
            SculptError::InvalidParameter(msg) => write!(f, "Invalid parameter: {msg}"),
        }
    }
}

impl Error for SculptError {}

#[derive(Clone, Debug)]
pub struct EarGrid {
    pub sample_rate: u32,
    pub fft_size: usize,
    pub hop_size: usize,
    pub num_bands: usize,
    pub band_center_erb: Vec<f64>,
    pub band_center_hz: Vec<f64>,
    pub band_bandwidth_hz: Vec<f64>,
    /// Partition-of-unity filterbank weights `weights[band][bin]`, nonneg, sum_b weights[b][k] == 1.0
    pub band_weights: Vec<Vec<f64>>,
}

#[derive(Clone, Debug)]
pub struct PartialPoint {
    pub frame: usize,
    pub erb_smooth: f64,
    pub erb_drift: f64,
    pub amp_smooth: f64,
    pub amp_drift: f64,
    pub inst_phase: f64,
}

#[derive(Clone, Debug)]
pub struct PartialTrack {
    pub id: u64,
    pub channel: usize,
    pub onset_frame: usize,
    pub onset_phase: f64,
    pub points: Vec<PartialPoint>,
}

#[derive(Clone, Debug)]
pub struct TonalLayer {
    pub tracks: Vec<PartialTrack>,
}

#[derive(Clone, Debug)]
pub struct TransientEvent {
    pub id: u64,
    pub channel: usize,
    pub peak_sample: usize,
    pub frame_index: usize,
    pub duration_samples: usize,
    /// Per-band energy profile inside localized window
    pub band_energies: Vec<f64>,
    /// Localized time-domain impulse waveform (exact residual isolated around attack)
    pub local_waveform: Vec<f64>,
}

#[derive(Clone, Debug)]
pub struct TransientLayer {
    pub events: Vec<TransientEvent>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerWarmthState {
    pub drive: f64,
    pub asymmetry: f64,
}

impl Default for LayerWarmthState {
    fn default() -> Self {
        Self {
            drive: 0.0,
            asymmetry: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DustLayer {
    pub num_frames: usize,
    /// Original unedited smooth perceptual band envelope per channel:
    /// `orig_band_envelopes[ch][band][frame]` (>= 0.0).
    pub orig_band_envelopes: Vec<Vec<Vec<f64>>>,
    /// Target sculpted perceptual band envelope per channel:
    /// `band_envelopes[ch][band][frame]` (>= 0.0).
    pub band_envelopes: Vec<Vec<Vec<f64>>>,
    /// Single preserved time-domain stochastic residual per channel: `raw_residual[ch][sample]`.
    pub raw_residual: Vec<Vec<f64>>,
}

#[derive(Clone, Debug)]
pub struct SoundAnatomy {
    pub sample_rate: u32,
    pub num_channels: usize,
    pub total_samples: usize,
    pub grid: EarGrid,
    pub tonal: TonalLayer,
    pub transients: TransientLayer,
    pub dust: DustLayer,
    /// Per-layer Phase 2 saturation parameters applied inside CoherentSynthesizer before summation.
    pub tonal_warmth: LayerWarmthState,
    pub transient_warmth: LayerWarmthState,
    pub dust_warmth: LayerWarmthState,
}

/// 10 human-readable macro levers (normalized; nominal [0.0..1.0] or [-1.0..1.0],
/// with `extreme_physics` allowing excursions beyond physical bounds).
#[derive(Clone, Debug, PartialEq)]
pub struct MacroControls {
    pub pitch_shift_erb: f64,
    pub dispersion_stretch: f64,
    pub time_stretch: f64,
    pub tone_body_tilt: f64,
    pub micro_drift_scale: f64,
    pub hit_punch: f64,
    pub tonal_mix: f64,
    pub dust_mix: f64,
    pub sub_lock: f64,
    pub blend_clash: f64,
}

impl Default for MacroControls {
    fn default() -> Self {
        Self {
            pitch_shift_erb: 0.0,
            dispersion_stretch: 1.0,
            time_stretch: 1.0,
            tone_body_tilt: 0.0,
            micro_drift_scale: 1.0,
            hit_punch: 1.0,
            tonal_mix: 1.0,
            dust_mix: 1.0,
            sub_lock: 0.0,
            blend_clash: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NonlinearParams {
    pub squeeze_amount: f64,
    pub squeeze_ratio: f64,
    pub warmth_drive: f64,
    pub warmth_asymmetry: f64,
    pub fracture_steps: f64,
    pub transient_duck_tonal: f64,
    pub tonal_excite_dust: f64,
}

impl Default for NonlinearParams {
    fn default() -> Self {
        Self {
            squeeze_amount: 0.0,
            squeeze_ratio: 1.0,
            warmth_drive: 0.0,
            warmth_asymmetry: 0.0,
            fracture_steps: 0.0,
            transient_duck_tonal: 0.0,
            tonal_excite_dust: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PsychoParams {
    pub dissonance_gravity: f64,
    pub roughness_boost: f64,
    pub sub_clean_cutoff_hz: f64,
    pub sub_clean_strength: f64,
    pub missing_fundamental: f64,
}

impl Default for PsychoParams {
    fn default() -> Self {
        Self {
            dissonance_gravity: 0.0,
            roughness_boost: 0.0,
            sub_clean_cutoff_hz: 100.0,
            sub_clean_strength: 0.0,
            missing_fundamental: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AlignmentMode {
    #[default]
    LoopDonor,
    StretchDonorToHost,
    TrimOrPadToHost,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChimeraParams {
    pub alignment: AlignmentMode,
    pub body_from_donor: f64,
    pub drift_from_donor: f64,
    pub transients_from_donor: f64,
    pub dust_from_donor: f64,
    pub extreme_physics: bool,
}

impl Default for ChimeraParams {
    fn default() -> Self {
        Self {
            alignment: AlignmentMode::LoopDonor,
            body_from_donor: 0.0,
            drift_from_donor: 0.0,
            transients_from_donor: 0.0,
            dust_from_donor: 0.0,
            extreme_physics: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct SculptParams {
    pub macros: MacroControls,
    pub nonlinear: NonlinearParams,
    pub psycho: PsychoParams,
    pub extreme_physics: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExtractedMacroProfile {
    pub tonal_energy_ratio: f64,
    pub transient_density_hz: f64,
    pub dust_energy_ratio: f64,
    pub mean_erb_centroid: f64,
    pub drift_volatility: f64,
    pub roughness_index: f64,
    pub sub_bass_ratio: f64,
    pub spectral_spread_erb: f64,
    pub band_energy_histogram: Vec<f64>,
}

pub trait EarFilterbank {
    fn grid(&self) -> &EarGrid;
    /// Forward transform: single-channel PCM -> `band_subbands[band][sample]`
    fn analyze_channel(&self, pcm: &[f64]) -> Vec<Vec<f64>>;
    /// Inverse transform: `band_subbands[band][sample]` -> single-channel PCM
    fn synthesize_channel(&self, subbands: &[Vec<f64>], len: usize) -> Vec<f64>;
    /// Frame-domain band gain shaping (used by DustLayer resynthesis without 48x RAM expansion)
    fn shape_bands_time(&self, pcm: &[f64], gains_per_band_frame: &[Vec<f64>]) -> Vec<f64>;
}

pub trait MorphologyDecomposer {
    fn decompose(&self, audio: &AudioBuffer) -> Result<SoundAnatomy, SculptError>;
}

pub trait MacroExtractor {
    /// Extracts normalized summary macro curves/descriptors from an analyzed SoundAnatomy
    /// (clean modular trait boundary; zero neural weights).
    fn extract_summary(&self, anatomy: &SoundAnatomy) -> ExtractedMacroProfile;
}

pub trait AnatomyOperator {
    fn apply(&self, anatomy: &SoundAnatomy, params: &SculptParams) -> SoundAnatomy;
}

pub trait ChimeraComposer {
    fn compose(
        &self,
        host: &SoundAnatomy,
        donor: &SoundAnatomy,
        graft: &ChimeraParams,
    ) -> Result<SoundAnatomy, SculptError>;
}

pub trait CoherentSynthesizer {
    fn synthesize(&self, anatomy: &SoundAnatomy, time_stretch: f64) -> AudioBuffer;
}

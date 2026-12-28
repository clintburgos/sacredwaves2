//! Core data structures, parameter configurations, error types, and modular trait boundaries for SacredWaves.

use std::error::Error;
use std::fmt;

/// Planar multi-channel PCM audio buffer normalized to the nominal `[-1.0, 1.0]` range.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioBuffer {
    /// Sample rate in Hz (e.g., `44100` or `48000`).
    pub sample_rate: u32,
    /// Per-channel planar audio `channels[ch][sample]` normalized to `[-1.0, 1.0]` nominal range.
    pub channels: Vec<Vec<f64>>,
}

impl AudioBuffer {
    /// Constructs a mono `AudioBuffer` from `sample_rate` (Hz) and `samples`.
    pub fn mono(sample_rate: u32, samples: Vec<f64>) -> Self {
        Self {
            sample_rate,
            channels: vec![samples],
        }
    }

    /// Constructs a stereo `AudioBuffer` from `sample_rate` (Hz) and equal-length `left`/`right` channels.
    pub fn stereo(sample_rate: u32, left: Vec<f64>, right: Vec<f64>) -> Self {
        Self {
            sample_rate,
            channels: vec![left, right],
        }
    }

    /// Returns the buffer duration in seconds (`0.0` when empty or `sample_rate == 0`).
    pub fn duration_sec(&self) -> f64 {
        if self.sample_rate == 0 {
            return 0.0;
        }
        let samples = self.channels.first().map(|c| c.len()).unwrap_or(0);
        samples as f64 / self.sample_rate as f64
    }
}

/// Supported WAV export sample formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportBitDepth {
    /// 16-bit signed integer PCM (`[-1.0, 1.0]` clamped).
    Pcm16,
    /// 24-bit signed integer PCM (`[-1.0, 1.0]` clamped).
    Pcm24,
    /// 32-bit IEEE float PCM (preserves headroom above `1.0`).
    Float32,
}

/// Errors returned by audio I/O, analysis, grafting, and parameter validation.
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

/// Perceptual Equivalent Rectangular Bandwidth (ERB) analysis grid and partition-of-unity weights.
#[derive(Clone, Debug)]
pub struct EarGrid {
    pub sample_rate: u32,
    pub fft_size: usize,
    pub hop_size: usize,
    pub num_bands: usize,
    pub band_center_erb: Vec<f64>,
    pub band_center_hz: Vec<f64>,
    pub band_bandwidth_hz: Vec<f64>,
    /// Partition-of-unity filterbank weights `weights[band][bin]`, nonneg, `sum_b weights[b][k] == 1.0`.
    pub band_weights: Vec<Vec<f64>>,
}

/// Single analysis frame along a coherent tonal partial trajectory.
#[derive(Clone, Debug)]
pub struct PartialPoint {
    pub frame: usize,
    pub erb_smooth: f64,
    pub erb_drift: f64,
    pub amp_smooth: f64,
    pub amp_drift: f64,
    pub inst_phase: f64,
}

/// Time-continuous sinusoidal partial track with onset phase locking.
#[derive(Clone, Debug)]
pub struct PartialTrack {
    pub id: u64,
    pub channel: usize,
    pub onset_frame: usize,
    pub onset_phase: f64,
    pub points: Vec<PartialPoint>,
}

/// Collection of coherent tonal partial trajectories across all channels.
#[derive(Clone, Debug)]
pub struct TonalLayer {
    pub tracks: Vec<PartialTrack>,
}

/// Isolated time-domain transient attack event anchored by peak sample index.
#[derive(Clone, Debug)]
pub struct TransientEvent {
    pub id: u64,
    pub channel: usize,
    pub peak_sample: usize,
    pub frame_index: usize,
    pub duration_samples: usize,
    /// Per-band energy profile inside localized window.
    pub band_energies: Vec<f64>,
    /// Localized time-domain impulse waveform (exact residual isolated around attack).
    pub local_waveform: Vec<f64>,
}

/// Collection of localized transient attack events across all channels.
#[derive(Clone, Debug)]
pub struct TransientLayer {
    pub events: Vec<TransientEvent>,
}

/// Per-layer harmonic saturation drive and even/odd asymmetry applied during resynthesis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerWarmthState {
    /// Saturation drive (`0.0` = bypass, nominal `[0.0, 4.0]`, extreme `[0.0, 12.0]`).
    pub drive: f64,
    /// Even/odd harmonic asymmetry (`[-1.0, 1.0]`, default `0.0`).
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

/// Stochastic residual texture layer represented as ERB frame envelopes and raw residual PCM.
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

/// Complete three-morphology perceptual intermediate representation (tonal, transient, dust).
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

/// Phase 1 macro levers operating in ERB coordinates and layer gains.
#[derive(Clone, Debug, PartialEq)]
pub struct MacroControls {
    /// Tonal pitch shift in ERB units (default `0.0`, nominal `[-12.0, 12.0]`, extreme `[-24.0, 24.0]`).
    pub pitch_shift_erb: f64,
    /// Inharmonic dispersion stretch around lowest partial (default `1.0`, nominal `[0.25, 3.0]`, extreme `[0.05, 8.0]`).
    pub dispersion_stretch: f64,
    /// Onset-locked time stretch factor (default `1.0`, nominal `[0.25, 8.0]`, extreme `[0.1, 12.0]`).
    pub time_stretch: f64,
    /// Spectral tilt around 1 kHz in ERB space (default `0.0`, nominal `[-1.0, 1.0]`, extreme `[-3.0, 3.0]`).
    pub tone_body_tilt: f64,
    /// Micro-drift volatility multiplier (default `1.0`, nominal `[0.0, 3.0]`, extreme `[0.0, 10.0]`).
    pub micro_drift_scale: f64,
    /// Transient hit gain multiplier (default `1.0`, nominal `[0.0, 3.0]`, extreme `[0.0, 8.0]`).
    pub hit_punch: f64,
    /// Tonal body gain multiplier (default `1.0`, nominal `[0.0, 2.0]`, extreme `[0.0, 6.0]`).
    pub tonal_mix: f64,
    /// Stochastic dust gain multiplier (default `1.0`, nominal `[0.0, 2.5]`, extreme `[0.0, 6.0]`).
    pub dust_mix: f64,
    /// Clean sub-bass lock strength `[0.0, 1.0]` (default `0.0`).
    pub sub_lock: f64,
    /// Consonance/dissonance gravity (`-1.0` sweet blend .. `+1.0` gritty clash, default `0.0`).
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

/// Phase 2 nonlinear chamber parameters for per-layer squeeze, warmth, fracture, and coupling.
#[derive(Clone, Debug, PartialEq)]
pub struct NonlinearParams {
    /// Per-bucket dynamic squeeze amount `[0.0, 1.0]` (default `0.0`).
    pub squeeze_amount: f64,
    /// Squeeze compression ratio (default `1.0`, nominal `[1.0, 16.0]`, extreme `[1.0, 32.0]`).
    pub squeeze_ratio: f64,
    /// Harmonic warmth saturation drive (default `0.0`, nominal `[0.0, 4.0]`, extreme `[0.0, 12.0]`).
    pub warmth_drive: f64,
    /// Warmth even/odd asymmetry `[-1.0, 1.0]` (default `0.0`).
    pub warmth_asymmetry: f64,
    /// Stepped ERB & amplitude fracture quantization `[0.0, 1.0]` (default `0.0`).
    pub fracture_steps: f64,
    /// Transient-to-tonal ducking depth `[0.0, 1.0]` (default `0.0`).
    pub transient_duck_tonal: f64,
    /// Tonal-to-dust shimmer excitation `[0.0, 1.0]` (default `0.0`).
    pub tonal_excite_dust: f64,
    /// Tonal layer nonlinear scaling factor `[0.0, 1.0]` (default `1.0`).
    pub tonal_nonlinear: f64,
    /// Transient layer nonlinear scaling factor `[0.0, 1.0]` (default `1.0`, `0.0` preserves raw crest).
    pub transient_nonlinear: f64,
    /// Dust layer nonlinear scaling factor `[0.0, 1.0]` (default `1.0`).
    pub dust_nonlinear: f64,
    /// Transient-to-dust ducking depth `[0.0, 1.0]` (default `0.0`).
    pub duck_dust: f64,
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
            tonal_nonlinear: 1.0,
            transient_nonlinear: 1.0,
            dust_nonlinear: 1.0,
            duck_dust: 0.0,
        }
    }
}

/// Phase 3 psychoacoustic and cochlear illusion controls.
#[derive(Clone, Debug, PartialEq)]
pub struct PsychoParams {
    /// Sensory-dissonance gravity (default `0.0`, nominal `[-1.0, 1.0]`, extreme `[-3.0, 3.0]`).
    pub dissonance_gravity: f64,
    /// Critical-band roughness modulation boost (default `0.0`, nominal `[0.0, 2.0]`, extreme `[0.0, 4.0]`).
    pub roughness_boost: f64,
    /// Sub-bass protection cutoff in Hz (default `100.0`, nominal `[40.0, 160.0]`, extreme `[28.0, 220.0]`).
    pub sub_clean_cutoff_hz: f64,
    /// Sub-bass protection strength `[0.0, 1.0]` (default `0.0`).
    pub sub_clean_strength: f64,
    /// Missing-fundamental harmonic synthesis (default `0.0`, nominal `[0.0, 1.0]`, extreme `[0.0, 2.0]`).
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

/// Temporal alignment strategy for Phase 4 donor-to-host chimera grafting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AlignmentMode {
    #[default]
    LoopDonor,
    StretchDonorToHost,
    TrimOrPadToHost,
}

/// Phase 4 cross-sound chimera morphology grafting controls.
#[derive(Clone, Debug, PartialEq)]
pub struct ChimeraParams {
    pub alignment: AlignmentMode,
    /// Optimal-transport body envelope graft `[0.0, 1.0]` (default `0.0`).
    pub body_from_donor: f64,
    /// Micro-drift graft `[0.0, 1.0]` (default `0.0`).
    pub drift_from_donor: f64,
    /// Transient attack graft `[0.0, 1.0]` (default `0.0`).
    pub transients_from_donor: f64,
    /// Stochastic dust graft `[0.0, 1.0]` (default `0.0`).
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

/// Complete sculpting configuration across Phase 1 macros, Phase 2 nonlinearities, Phase 3 psychoacoustics, and output trim.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SculptParams {
    pub macros: MacroControls,
    pub nonlinear: NonlinearParams,
    pub psycho: PsychoParams,
    /// Enables super-physical parameter ranges.
    pub extreme_physics: bool,
    /// Master output trim in dB before soft ceiling (default `0.0`, nominal `[-24.0, 12.0]`, extreme `[-36.0, 24.0]`).
    pub output_gain_db: f64,
    /// Bypasses the output soft-ceiling limiter (recommended only for 32-bit float workflows; default `false`).
    pub bypass_ceiling: bool,
}

impl SculptParams {
    /// Looks up a built-in preset by slug or name and returns its `SculptParams`.
    pub fn from_preset(slug_or_name: &str) -> Result<Self, SculptError> {
        crate::presets::find_preset(slug_or_name)
            .map(|p| p.params)
            .ok_or_else(|| {
                SculptError::InvalidParameter(format!("Unknown preset '{slug_or_name}'"))
            })
    }
}

/// Non-destructive layer enable mask for solo/mute auditioning and stem export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerMask {
    pub tonal: bool,
    pub transients: bool,
    pub dust: bool,
}

impl Default for LayerMask {
    fn default() -> Self {
        Self {
            tonal: true,
            transients: true,
            dust: true,
        }
    }
}

impl LayerMask {
    /// Resolves non-destructive solo and mute flags into a final `LayerMask`.
    pub fn from_solo_mute(
        solo_tonal: bool,
        solo_transients: bool,
        solo_dust: bool,
        mute_tonal: bool,
        mute_transients: bool,
        mute_dust: bool,
    ) -> Self {
        let any_solo = solo_tonal || solo_transients || solo_dust;
        Self {
            tonal: if any_solo {
                solo_tonal && !mute_tonal
            } else {
                !mute_tonal
            },
            transients: if any_solo {
                solo_transients && !mute_transients
            } else {
                !mute_transients
            },
            dust: if any_solo {
                solo_dust && !mute_dust
            } else {
                !mute_dust
            },
        }
    }
}

/// Synthesized audio buffer paired with gain-staging and layer-energy telemetry.
#[derive(Clone, Debug)]
pub struct SynthesizeResult {
    pub audio: AudioBuffer,
    /// Number of samples exceeding the `0.9999` soft-ceiling threshold before limiting.
    pub ceiling_samples: usize,
    /// Sum-of-squares energy per layer `[tonal, transient, dust]` after masking and `output_gain_db`.
    pub layer_energies: [f64; 3],
}

/// Summary perceptual descriptors extracted from a `SoundAnatomy`.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtractedMacroProfile {
    pub tonal_energy_ratio: f64,
    pub transient_density_hz: f64,
    pub transient_energy_ratio: f64,
    pub dust_energy_ratio: f64,
    pub mean_erb_centroid: f64,
    pub drift_volatility: f64,
    pub roughness_index: f64,
    pub sub_bass_ratio: f64,
    pub spectral_spread_erb: f64,
    pub band_energy_histogram: Vec<f64>,
    pub band_loudness_histogram: Vec<f64>,
}

/// Perceptual ERB filterbank transform boundary.
pub trait EarFilterbank {
    fn grid(&self) -> &EarGrid;
    /// Forward transform: single-channel PCM -> `band_subbands[band][sample]`.
    fn analyze_channel(&self, pcm: &[f64]) -> Vec<Vec<f64>>;
    /// Inverse transform: `band_subbands[band][sample]` -> single-channel PCM.
    fn synthesize_channel(&self, subbands: &[Vec<f64>], len: usize) -> Vec<f64>;
    /// Frame-domain band gain shaping (used by DustLayer resynthesis without 48x RAM expansion).
    fn shape_bands_time(&self, pcm: &[f64], gains_per_band_frame: &[Vec<f64>]) -> Vec<f64>;
}

/// Three-morphology decomposition boundary (`AudioBuffer` -> `SoundAnatomy`).
pub trait MorphologyDecomposer {
    fn decompose(&self, audio: &AudioBuffer) -> Result<SoundAnatomy, SculptError>;
}

/// Perceptual telemetry extraction boundary (`SoundAnatomy` -> `ExtractedMacroProfile`).
pub trait MacroExtractor {
    /// Extracts normalized summary macro curves/descriptors from an analyzed `SoundAnatomy`.
    fn extract_summary(&self, anatomy: &SoundAnatomy) -> ExtractedMacroProfile;
}

/// Sculpting operator boundary (`SoundAnatomy` + `SculptParams` -> `SoundAnatomy`).
pub trait AnatomyOperator {
    fn apply(&self, anatomy: &SoundAnatomy, params: &SculptParams) -> SoundAnatomy;
}

/// Cross-sound morphology grafting boundary.
pub trait ChimeraComposer {
    fn compose(
        &self,
        host: &SoundAnatomy,
        donor: &SoundAnatomy,
        graft: &ChimeraParams,
    ) -> Result<SoundAnatomy, SculptError>;
}

/// Phase-coherent resynthesis boundary (`SoundAnatomy` -> `AudioBuffer`).
pub trait CoherentSynthesizer {
    fn synthesize(&self, anatomy: &SoundAnatomy, time_stretch: f64) -> AudioBuffer;
}

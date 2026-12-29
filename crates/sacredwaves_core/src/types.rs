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
        assert_eq!(
            left.len(),
            right.len(),
            "stereo channels must have equal length"
        );
        Self {
            sample_rate,
            channels: vec![left, right],
        }
    }

    /// Constructs an `AudioBuffer` from interleaved multi-channel PCM samples.
    pub fn from_interleaved(
        sample_rate: u32,
        channels: usize,
        data: &[f64],
    ) -> Result<Self, SculptError> {
        if sample_rate == 0 {
            return Err(SculptError::InvalidAudio(
                "sample_rate must be non-zero".to_string(),
            ));
        }
        if channels == 0 {
            return Err(SculptError::InvalidAudio(
                "channels must be non-zero".to_string(),
            ));
        }
        if data.len() % channels != 0 {
            return Err(SculptError::InvalidAudio(format!(
                "interleaved sample count {} is not divisible by {channels} channels",
                data.len()
            )));
        }
        let num_frames = data.len() / channels;
        let mut planar = vec![Vec::with_capacity(num_frames); channels];
        for frame in data.chunks_exact(channels) {
            for (ch, &sample) in frame.iter().enumerate() {
                planar[ch].push(sample);
            }
        }
        Ok(Self {
            sample_rate,
            channels: planar,
        })
    }

    /// Converts planar channels into an interleaved `Vec<f64>` (`frame * channels + ch`).
    pub fn to_interleaved(&self) -> Vec<f64> {
        let num_channels = self.channels.len();
        let num_frames = self.num_frames();
        let mut out = Vec::with_capacity(num_channels * num_frames);
        for f in 0..num_frames {
            for ch in &self.channels {
                out.push(ch.get(f).copied().unwrap_or(0.0));
            }
        }
        out
    }

    /// Returns the number of audio channels in the buffer.
    pub fn num_channels(&self) -> usize {
        self.channels.len()
    }

    /// Returns the number of sample frames per channel (`0` when empty).
    pub fn num_frames(&self) -> usize {
        self.channels.first().map(|c| c.len()).unwrap_or(0)
    }

    /// Returns the buffer duration in seconds (`0.0` when empty or `sample_rate == 0`).
    pub fn duration_sec(&self) -> f64 {
        if self.sample_rate == 0 {
            return 0.0;
        }
        self.num_frames() as f64 / self.sample_rate as f64
    }

    /// Computes the root-mean-square amplitude across all finite samples in all channels (`0.0` if empty).
    pub fn rms(&self) -> f64 {
        let mut sum_sq = 0.0;
        let mut count = 0usize;
        for ch in &self.channels {
            for &s in ch {
                if s.is_finite() {
                    sum_sq += s * s;
                    count += 1;
                }
            }
        }
        if count == 0 {
            0.0
        } else {
            (sum_sq / count as f64).sqrt()
        }
    }

    /// Computes the maximum absolute sample magnitude across all finite samples in all channels (`0.0` if empty).
    pub fn peak(&self) -> f64 {
        let mut max_abs = 0.0_f64;
        for ch in &self.channels {
            for &s in ch {
                if s.is_finite() {
                    max_abs = max_abs.max(s.abs());
                }
            }
        }
        max_abs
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
    /// Filesystem or stream I/O failure.
    Io(String),
    /// Audio container or codec decoding failure.
    Decode(String),
    /// Malformed, empty, or non-finite audio data.
    InvalidAudio(String),
    /// Invalid sculpting parameter, JSON patch key, or out-of-range configuration.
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
    /// Audio sample rate in Hz.
    pub sample_rate: u32,
    /// STFT analysis window size in samples (`2048` or `4096`).
    pub fft_size: usize,
    /// STFT analysis hop stride in samples (`512`).
    pub hop_size: usize,
    /// Number of ERB perceptual bands (`48`).
    pub num_bands: usize,
    /// Band center positions in ERB units.
    pub band_center_erb: Vec<f64>,
    /// Band center frequencies in Hz.
    pub band_center_hz: Vec<f64>,
    /// Glasberg & Moore equivalent rectangular bandwidth in Hz per band.
    pub band_bandwidth_hz: Vec<f64>,
    /// Partition-of-unity filterbank weights `weights[band][bin]`, nonneg, `sum_b weights[b][k] == 1.0`.
    pub band_weights: Vec<Vec<f64>>,
}

/// Single analysis frame along a coherent tonal partial trajectory.
#[derive(Clone, Debug)]
pub struct PartialPoint {
    /// Analysis STFT frame index.
    pub frame: usize,
    /// Smoothed ERB trajectory center frequency.
    pub erb_smooth: f64,
    /// High-rate micro-drift deviation in ERB around `erb_smooth`.
    pub erb_drift: f64,
    /// Smoothed amplitude envelope.
    pub amp_smooth: f64,
    /// High-rate micro-drift amplitude deviation around `amp_smooth`.
    pub amp_drift: f64,
    /// Unwrapped instantaneous phase in radians at this frame.
    pub inst_phase: f64,
}

/// Time-continuous sinusoidal partial track with onset phase locking.
#[derive(Clone, Debug)]
pub struct PartialTrack {
    /// Deterministic partial identifier.
    pub id: u64,
    /// Zero-based channel index (`0` = Left/Mono, `1` = Right).
    pub channel: usize,
    /// First analysis frame index where this track begins.
    pub onset_frame: usize,
    /// Wrapped onset phase in radians (`[-pi, pi]`).
    pub onset_phase: f64,
    /// Frame-by-frame trajectory points in chronological order.
    pub points: Vec<PartialPoint>,
}

/// Collection of coherent tonal partial trajectories across all channels.
#[derive(Clone, Debug)]
pub struct TonalLayer {
    /// Extracted sinusoidal partial tracks.
    pub tracks: Vec<PartialTrack>,
}

/// Isolated time-domain transient attack event anchored by peak sample index.
#[derive(Clone, Debug)]
pub struct TransientEvent {
    /// Deterministic event identifier.
    pub id: u64,
    /// Zero-based channel index.
    pub channel: usize,
    /// Sample index of the attack peak in the input buffer.
    pub peak_sample: usize,
    /// Analysis frame index nearest `peak_sample`.
    pub frame_index: usize,
    /// Length of `local_waveform` in samples.
    pub duration_samples: usize,
    /// Per-band energy profile inside localized window.
    pub band_energies: Vec<f64>,
    /// Localized time-domain impulse waveform (exact residual isolated around attack).
    pub local_waveform: Vec<f64>,
}

/// Collection of localized transient attack events across all channels.
#[derive(Clone, Debug)]
pub struct TransientLayer {
    /// Isolated transient attack events.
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
    /// Total number of analysis frames across the residual.
    pub num_frames: usize,
    /// Original unedited smooth perceptual band envelope per channel:
    /// `orig_band_envelopes[ch][band][frame]` (`>= 0.0`).
    pub orig_band_envelopes: Vec<Vec<Vec<f64>>>,
    /// Target sculpted perceptual band envelope per channel:
    /// `band_envelopes[ch][band][frame]` (`>= 0.0`).
    pub band_envelopes: Vec<Vec<Vec<f64>>>,
    /// Single preserved time-domain stochastic residual per channel: `raw_residual[ch][sample]`.
    pub raw_residual: Vec<Vec<f64>>,
}

/// Complete three-morphology perceptual intermediate representation (tonal, transient, dust).
#[derive(Clone, Debug)]
pub struct SoundAnatomy {
    /// Audio sample rate in Hz.
    pub sample_rate: u32,
    /// Number of channels (`1` or `2`).
    pub num_channels: usize,
    /// Total sample count per channel in the analyzed buffer.
    pub total_samples: usize,
    /// ERB analysis grid shared across all three morphology layers.
    pub grid: EarGrid,
    /// Coherent sinusoidal body partial trajectories.
    pub tonal: TonalLayer,
    /// Localized time-domain transient attack events.
    pub transients: TransientLayer,
    /// Preserved stochastic micro-texture residual and ERB envelopes.
    pub dust: DustLayer,
    /// Per-layer Phase 2 saturation parameters applied to the tonal layer before summation.
    pub tonal_warmth: LayerWarmthState,
    /// Per-layer Phase 2 saturation parameters applied to the transient layer before summation.
    pub transient_warmth: LayerWarmthState,
    /// Per-layer Phase 2 saturation parameters applied to the dust layer before summation.
    pub dust_warmth: LayerWarmthState,
}

/// Execution Stage 2 (Design Phase 1) macro levers operating in ERB coordinates and layer gains.
#[derive(Clone, Debug, PartialEq)]
pub struct MacroControls {
    /// Tonal pitch shift in ERB units (default `0.0`, nominal `[-12.0, 12.0]`, extreme `[-24.0, 24.0]`).
    pub pitch_shift_erb: f64,
    /// Musical semitone pitch shift (`2^(st/12)` Hz ratio on non-sub tonal partials; default `0.0`, nominal `[-24.0, 24.0]`, extreme `[-48.0, 48.0]`).
    pub pitch_shift_semitones: f64,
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
    /// Clean sub-bass lock strength `[0.0, 1.0]` (default `0.0`); exists solely as an auto-synced v0.1 mirror of canonical `psycho.sub_clean_strength`, so partial JSON patches and Rust callers only need to set one key (resolved symmetrically relative to `base_sub_lock` by `SculptParams::effective_sub_lock()` and kept in sync by `merge_sculpt_patch_json`); omitted from canonical CLI/HTTP/Web JSON outputs and retained solely for Rust v0.1 struct and incoming JSON patch compatibility.
    pub sub_lock: f64,
    /// Consonance/dissonance gravity (`-1.0` sweet blend .. `+1.0` gritty clash, default `0.0`); exists solely as an auto-synced v0.1 mirror of canonical `psycho.dissonance_gravity`, so partial JSON patches and Rust callers only need to set one key (resolved symmetrically relative to `base_dissonance` by `SculptParams::effective_dissonance_gravity()` and kept in sync by `merge_sculpt_patch_json`); omitted from canonical CLI/HTTP/Web JSON outputs and retained solely for Rust v0.1 struct and incoming JSON patch compatibility.
    pub blend_clash: f64,
}

impl Default for MacroControls {
    fn default() -> Self {
        Self {
            pitch_shift_erb: 0.0,
            pitch_shift_semitones: 0.0,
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

/// Execution Stage 4 (Design Phase 2) nonlinear chamber parameters for per-layer squeeze, warmth, fracture, and coupling.
#[derive(Clone, Debug, PartialEq)]
pub struct NonlinearParams {
    /// Per-bucket dynamic squeeze amount `[0.0, 1.0]` (default `0.0`).
    pub squeeze_amount: f64,
    /// Squeeze compression ratio (default `2.5`, nominal `[1.0, 16.0]`, extreme `[1.0, 32.0]`; `1.0` disables squeeze).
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
    /// Transient ducking release time constant in milliseconds (default `120.0`, nominal `[20.0, 500.0]`, extreme `[10.0, 1000.0]`).
    pub duck_release_ms: f64,
    /// Skips dynamic `bucket_squeeze` on transients while still allowing warmth when `transient_nonlinear > 0.0` (default `false`).
    pub preserve_transient_crest: bool,
    /// Optional per-layer tonal Body squeeze override `[0.0, 1.0]` (default `None` uses `squeeze_amount * tonal_nonlinear`).
    pub body_squeeze: Option<f64>,
    /// Optional per-layer transient Hits squeeze override `[0.0, 1.0]` (default `None` uses `squeeze_amount * transient_nonlinear`).
    pub hits_squeeze: Option<f64>,
    /// Optional per-layer stochastic Dust squeeze override `[0.0, 1.0]` (default `None` uses `squeeze_amount * dust_nonlinear`).
    pub dust_squeeze: Option<f64>,
    /// Optional per-layer tonal Body warmth drive override `[0.0, 4.0|12.0]` (default `None` uses `warmth_drive * tonal_nonlinear`).
    pub body_warmth: Option<f64>,
    /// Optional per-layer transient Hits warmth drive override `[0.0, 4.0|12.0]` (default `None` uses `warmth_drive * transient_nonlinear`).
    pub hits_warmth: Option<f64>,
    /// Optional per-layer stochastic Dust warmth drive override `[0.0, 4.0|12.0]` (default `None` uses `warmth_drive * dust_nonlinear`).
    pub dust_warmth: Option<f64>,
}

impl Default for NonlinearParams {
    fn default() -> Self {
        Self {
            squeeze_amount: 0.0,
            squeeze_ratio: 2.5,
            warmth_drive: 0.0,
            warmth_asymmetry: 0.0,
            fracture_steps: 0.0,
            transient_duck_tonal: 0.0,
            tonal_excite_dust: 0.0,
            tonal_nonlinear: 1.0,
            transient_nonlinear: 1.0,
            dust_nonlinear: 1.0,
            duck_dust: 0.0,
            duck_release_ms: 120.0,
            preserve_transient_crest: false,
            body_squeeze: None,
            hits_squeeze: None,
            dust_squeeze: None,
            body_warmth: None,
            hits_warmth: None,
            dust_warmth: None,
        }
    }
}

/// Execution Stage 3 (Design Phase 3) psychoacoustic and cochlear illusion controls.
#[derive(Clone, Debug, PartialEq)]
pub struct PsychoParams {
    /// Canonical sensory-dissonance gravity (default `0.0`, nominal `[-1.0, 1.0]`, extreme `[-3.0, 3.0]`); synchronized with legacy `macros.blend_clash` by `merge_sculpt_patch_json` and resolved symmetrically relative to `base_dissonance` by `SculptParams::effective_dissonance_gravity()`.
    pub dissonance_gravity: f64,
    /// Critical-band roughness modulation boost (default `0.0`, nominal `[0.0, 2.0]`, extreme `[0.0, 4.0]`).
    pub roughness_boost: f64,
    /// Sub-bass protection cutoff in Hz (default `100.0`, nominal `[40.0, 160.0]`, extreme `[28.0, 220.0]`).
    pub sub_clean_cutoff_hz: f64,
    /// Canonical sub-bass protection strength `[0.0, 1.0]` (default `0.0`); synchronized with legacy `macros.sub_lock` by `merge_sculpt_patch_json` and resolved symmetrically relative to `base_sub_lock` by `SculptParams::effective_sub_lock()`.
    pub sub_clean_strength: f64,
    /// Missing-fundamental harmonic synthesis (default `0.0`, nominal `[0.0, 1.0]`, extreme `[0.0, 2.0]`).
    pub missing_fundamental: f64,
    /// Folds stereo `< sub_clean_cutoff_hz` sub energy to mono phase alignment (default `false`).
    pub sub_mono_fold: bool,
}

impl Default for PsychoParams {
    fn default() -> Self {
        Self {
            dissonance_gravity: 0.0,
            roughness_boost: 0.0,
            sub_clean_cutoff_hz: 100.0,
            sub_clean_strength: 0.0,
            missing_fundamental: 0.0,
            sub_mono_fold: false,
        }
    }
}

/// Temporal alignment strategy for Phase 4 donor-to-host chimera grafting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AlignmentMode {
    /// Crossfade-loops shorter donor audio to match host length.
    #[default]
    LoopDonor,
    /// Time-stretches donor morphologies to match host duration.
    StretchDonorToHost,
    /// Trims longer donor audio or zero-pads shorter donor audio to match host length.
    TrimOrPadToHost,
}

/// Execution Stage 1 (Design Phase 4) cross-sound chimera morphology grafting controls.
#[derive(Clone, Debug, PartialEq)]
pub struct ChimeraParams {
    /// Temporal alignment strategy for mismatched host/donor clip lengths.
    pub alignment: AlignmentMode,
    /// Optimal-transport body envelope graft `[0.0, 1.0]` (default `0.0`).
    pub body_from_donor: f64,
    /// Micro-drift graft `[0.0, 1.0]` (default `0.0`).
    pub drift_from_donor: f64,
    /// Transient attack graft `[0.0, 1.0]` (default `0.0`).
    pub transients_from_donor: f64,
    /// Stochastic dust graft `[0.0, 1.0]` (default `0.0`).
    pub dust_from_donor: f64,
    /// Enables super-physical transport bounds during chimera composition.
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

impl ChimeraParams {
    /// Parses a bare `ChimeraParams` JSON object or a wrapped `{"chimera": ...}` patch into `ChimeraParams`.
    pub fn from_json(json: &str) -> Result<Self, SculptError> {
        crate::presets::parse_chimera_params_json(json)
    }

    /// Serializes `ChimeraParams` to a deterministic JSON object string.
    pub fn to_json(&self) -> String {
        crate::presets::format_chimera_params_json(self)
    }
}

#[inline]
fn sanitize_finite(val: f64, default: f64) -> f64 {
    if val.is_finite() {
        val
    } else {
        default
    }
}

/// Complete sculpting configuration across Phase 1 macros, Phase 2 nonlinearities, Phase 3 psychoacoustics, and output trim.
///
/// `psycho.dissonance_gravity` and `psycho.sub_clean_strength` are canonical, so partial JSON patches and Rust callers only need to set one key (their `macros.blend_clash` and `macros.sub_lock` siblings exist solely as auto-synced v0.1 mirrors).
#[derive(Clone, Debug, Default)]
pub struct SculptParams {
    /// Phase 1 ERB macro controls and layer mixes.
    pub macros: MacroControls,
    /// Phase 2 per-layer squeeze, warmth, fracture, and coupling controls.
    pub nonlinear: NonlinearParams,
    /// Phase 3 psychoacoustic dissonance, sub-lock, and missing-fundamental controls.
    pub psycho: PsychoParams,
    /// Enables super-physical parameter ranges.
    pub extreme_physics: bool,
    /// Master output trim in dB before soft ceiling (default `0.0`, nominal `[-24.0, 12.0]`, extreme `[-36.0, 24.0]`).
    pub output_gain_db: f64,
    /// Bypasses the output soft-ceiling limiter (recommended only for 32-bit float workflows; default `false`).
    pub bypass_ceiling: bool,
    /// Internal baseline `sub_clean_strength` recorded when loading a preset or merging a patch.
    #[doc(hidden)]
    pub base_sub_lock: f64,
    /// Internal baseline `dissonance_gravity` recorded when loading a preset or merging a patch.
    #[doc(hidden)]
    pub base_dissonance: f64,
}

impl PartialEq for SculptParams {
    fn eq(&self, other: &Self) -> bool {
        self.macros == other.macros
            && self.nonlinear == other.nonlinear
            && self.psycho == other.psycho
            && self.extreme_physics == other.extreme_physics
            && self.output_gain_db == other.output_gain_db
            && self.bypass_ceiling == other.bypass_ceiling
    }
}

impl SculptParams {
    /// Resolves the effective sub-bass lock strength `[0.0, 1.0]` symmetrically from
    /// `macros.sub_lock` and `psycho.sub_clean_strength` relative to `base_sub_lock`.
    pub fn effective_sub_lock(&self) -> f64 {
        let base = sanitize_finite(self.base_sub_lock, 0.0);
        let l = sanitize_finite(self.macros.sub_lock, 0.0);
        let c = sanitize_finite(self.psycho.sub_clean_strength, 0.0);
        let l_changed = (l - base).abs() > 1e-12;
        let c_changed = (c - base).abs() > 1e-12;
        let val = if l_changed && !c_changed { l } else { c };
        val.clamp(0.0, 1.0)
    }

    /// Resolves the effective dissonance gravity symmetrically from `macros.blend_clash`
    /// and `psycho.dissonance_gravity` relative to `base_dissonance`.
    pub fn effective_dissonance_gravity(&self) -> f64 {
        let base = sanitize_finite(self.base_dissonance, 0.0);
        let b = sanitize_finite(self.macros.blend_clash, 0.0);
        let d = sanitize_finite(self.psycho.dissonance_gravity, 0.0);
        let b_changed = (b - base).abs() > 1e-12;
        let d_changed = (d - base).abs() > 1e-12;
        let val = if b_changed && !d_changed { b } else { d };
        let max_diss = if self.extreme_physics { 3.0 } else { 1.0 };
        val.clamp(-max_diss, max_diss)
    }

    /// Looks up a built-in preset by slug or name and returns its `SculptParams`.
    pub fn from_preset(slug_or_name: &str) -> Result<Self, SculptError> {
        crate::presets::find_preset(slug_or_name)
            .map(|p| p.params)
            .ok_or_else(|| {
                SculptError::InvalidParameter(format!("Unknown preset '{slug_or_name}'"))
            })
    }

    /// Parses a bare `SculptParams` JSON object or a wrapped `{"params": ...}` patch into `SculptParams`.
    pub fn from_json(json: &str) -> Result<Self, SculptError> {
        let (params, _) = crate::presets::parse_sculpt_patch_json(json)?;
        Ok(params)
    }

    /// Serializes `SculptParams` to a deterministic JSON object string.
    pub fn to_json(&self) -> String {
        crate::presets::format_sculpt_params_json(self)
    }
}

/// Non-destructive layer enable mask for solo/mute auditioning and stem export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerMask {
    /// Enables tonal partial resynthesis.
    pub tonal: bool,
    /// Enables isolated transient attack resynthesis.
    pub transients: bool,
    /// Enables stochastic dust residual resynthesis.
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
    /// Rendered multi-channel PCM buffer.
    pub audio: AudioBuffer,
    /// Number of samples attenuated by the `0.9999` soft ceiling (`0` when `bypass_ceiling == true`).
    pub ceiling_samples: usize,
    /// Maximum pre-ceiling sample magnitude (`|sample|`) across all channels.
    pub pre_ceiling_peak: f64,
    /// Number of samples actually attenuated by `soft_ceiling` (`0` when `bypass_ceiling == true`).
    pub limited_samples: usize,
    /// Number of pre-ceiling samples strictly exceeding `1.0` (`> 0.0 dBFS`).
    pub over_0dbfs_samples: usize,
    /// Sum-of-squares energy per layer `[tonal, transient, dust]` after masking and `output_gain_db`.
    pub layer_energies: [f64; 3],
}

/// Summary perceptual descriptors extracted from a `SoundAnatomy`.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtractedMacroProfile {
    /// Fraction of total energy carried by coherent tonal partials (`[0.0, 1.0]`).
    pub tonal_energy_ratio: f64,
    /// Average detected transient attack rate in events per second.
    pub transient_density_hz: f64,
    /// Fraction of total energy carried by isolated transient attacks (`[0.0, 1.0]`).
    pub transient_energy_ratio: f64,
    /// Fraction of total energy carried by stochastic dust (`[0.0, 1.0]`).
    pub dust_energy_ratio: f64,
    /// Energy-weighted spectral centroid in ERB coordinates.
    pub mean_erb_centroid: f64,
    /// Energy-weighted spectral centroid in Hz (`hz_from_erb(mean_erb_centroid)`, `0.0` when silent).
    pub mean_centroid_hz: f64,
    /// Energy-weighted RMS ERB micro-drift volatility across tonal partials.
    pub drift_volatility: f64,
    /// Mean normalized Plomp-Levelt critical-band roughness index (`[0.0, 1.0]`).
    pub roughness_index: f64,
    /// Fraction of spectral energy below `100 Hz` (`[0.0, 1.0]`).
    pub sub_bass_ratio: f64,
    /// Energy-weighted spectral standard deviation around `mean_erb_centroid` in ERB units.
    pub spectral_spread_erb: f64,
    /// Normalized 48-band perceptual energy histogram summing to `1.0` when non-silent.
    pub band_energy_histogram: Vec<f64>,
    /// Mu-law perceptual loudness histogram (`[0.0, 1.0]` per band).
    pub band_loudness_histogram: Vec<f64>,
    /// Count of significant tonal partial tracks with peak amplitude `>= 0.01 * global_peak_amp`.
    pub significant_partial_count: usize,
    /// Normalized `< 100 Hz` L/R phase/energy correlation (`1.0` for mono, `[-1.0, 1.0]` for stereo).
    pub sub_lr_correlation: f64,
}

/// Perceptual ERB filterbank transform boundary.
pub trait EarFilterbank {
    /// Returns the ERB analysis grid used by this filterbank.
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
    /// Decomposes `audio` into coherent tonal tracks, isolated transients, and stochastic dust.
    fn decompose(&self, audio: &AudioBuffer) -> Result<SoundAnatomy, SculptError>;
}

/// Perceptual telemetry extraction boundary (`SoundAnatomy` -> `ExtractedMacroProfile`).
pub trait MacroExtractor {
    /// Extracts normalized summary macro curves/descriptors from an analyzed `SoundAnatomy`.
    fn extract_summary(&self, anatomy: &SoundAnatomy) -> ExtractedMacroProfile;
}

/// Sculpting operator boundary (`SoundAnatomy` + `SculptParams` -> `SoundAnatomy`).
pub trait AnatomyOperator {
    /// Applies Phase 1 macros, Phase 3 psychoacoustics, and Phase 2 nonlinearities to `anatomy`.
    fn apply(&self, anatomy: &SoundAnatomy, params: &SculptParams) -> SoundAnatomy;
}

/// Cross-sound morphology grafting boundary.
pub trait ChimeraComposer {
    /// Grafts donor morphologies onto `host` according to `graft`.
    fn compose(
        &self,
        host: &SoundAnatomy,
        donor: &SoundAnatomy,
        graft: &ChimeraParams,
    ) -> Result<SoundAnatomy, SculptError>;
}

/// Phase-coherent resynthesis boundary (`SoundAnatomy` -> `AudioBuffer`).
pub trait CoherentSynthesizer {
    /// Synthesizes `anatomy` back into PCM audio with onset-locked `time_stretch`.
    fn synthesize(&self, anatomy: &SoundAnatomy, time_stretch: f64) -> AudioBuffer;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interleaved_roundtrip_and_validation() {
        let interleaved = vec![0.1, -0.1, 0.25, -0.25, 0.5, -0.5];
        let buf = AudioBuffer::from_interleaved(48_000, 2, &interleaved).unwrap();
        assert_eq!(buf.num_channels(), 2);
        assert_eq!(buf.num_frames(), 3);
        assert_eq!(buf.to_interleaved(), interleaved);

        assert!(AudioBuffer::from_interleaved(0, 2, &interleaved).is_err());
        assert!(AudioBuffer::from_interleaved(48_000, 0, &interleaved).is_err());
        assert!(AudioBuffer::from_interleaved(48_000, 2, &[0.1, 0.2, 0.3]).is_err());
    }
}

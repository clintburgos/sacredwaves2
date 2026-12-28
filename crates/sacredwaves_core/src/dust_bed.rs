//! Smoothed stochastic residual envelope extraction and three-morphology SoundAnatomy orchestration.

use std::f64::consts::PI;

use num_complex::Complex;
use rustfft::FftPlanner;

use crate::ear_space::CosineEarFilterbank;
use crate::tonal_threads::track_tonal_layer;
use crate::transient_split::extract_transients;
use crate::types::{
    AudioBuffer, DustLayer, EarFilterbank, LayerWarmthState, MorphologyDecomposer, SculptError,
    SoundAnatomy,
};

/// Smooths a frame-rate curve over a 5-hop window (symmetric radius 2, clamped at boundaries).
fn smooth_5_hops(values: &[f64]) -> Vec<f64> {
    let n = values.len();
    let mut out = vec![0.0_f64; n];
    for (i, slot) in out.iter_mut().enumerate() {
        let start = i.saturating_sub(2);
        let end = (i + 2).min(n.saturating_sub(1));
        let count = (end - start + 1).max(1) as f64;
        let sum: f64 = values[start..=end].iter().sum();
        *slot = (sum / count).max(0.0);
    }
    out
}

/// Extracts smoothed 48-band ERB frame envelopes and raw residual PCM for the stochastic dust layer.
pub fn extract_dust_layer(residual: &AudioBuffer, filterbank: &CosineEarFilterbank) -> DustLayer {
    let num_channels = residual.channels.len();
    let total_samples = residual.channels.first().map_or(0, Vec::len);
    let grid = filterbank.grid();
    let fft_size = grid.fft_size.max(64);
    let hop_size = grid.hop_size.max(1);
    let num_bands = grid.num_bands.max(1);
    let half_fft = fft_size / 2;

    if num_channels == 0 || total_samples == 0 {
        return DustLayer {
            num_frames: 0,
            orig_band_envelopes: vec![vec![Vec::new(); num_bands]; num_channels],
            band_envelopes: vec![vec![Vec::new(); num_bands]; num_channels],
            raw_residual: residual.channels.clone(),
        };
    }

    let num_frames = total_samples.div_ceil(hop_size);
    let hann: Vec<f64> = (0..fft_size)
        .map(|j| 0.5 * (1.0 - (2.0 * PI * j as f64 / fft_size as f64).cos()))
        .collect();

    let mut planner = FftPlanner::<f64>::new();
    let fft = planner.plan_fft_forward(fft_size);
    let mut buf = vec![Complex::new(0.0, 0.0); fft_size];

    let mut orig_band_envelopes = Vec::with_capacity(num_channels);

    for ch in 0..num_channels {
        let pcm = &residual.channels[ch];
        let mut raw_rms = vec![vec![0.0_f64; num_frames]; num_bands];

        for f in 0..num_frames {
            let center = (f * hop_size) as isize;
            for slot in buf.iter_mut() {
                *slot = Complex::new(0.0, 0.0);
            }
            let mut active_win_sum = 0.0;
            for u in -(half_fft as isize)..(half_fft as isize) {
                let idx = center + u;
                if idx >= 0 && (idx as usize) < total_samples {
                    let w = hann[(u + half_fft as isize) as usize];
                    active_win_sum += w;
                    let slot = u.rem_euclid(fft_size as isize) as usize;
                    buf[slot] = Complex::new(w * pcm[idx as usize], 0.0);
                }
            }
            fft.process(&mut buf);

            let norm = 1.0 / active_win_sum.max(1.0);
            if grid.band_weights.len() == num_bands && !grid.band_weights.is_empty() {
                for (row, wb) in raw_rms.iter_mut().zip(grid.band_weights.iter()) {
                    let bins = wb.len().min(half_fft + 1);
                    let mut energy = 0.0;
                    for (&w, &c) in wb[..bins].iter().zip(buf[..bins].iter()) {
                        let mag = c.norm() * norm;
                        energy += w * mag * mag;
                    }
                    row[f] = energy.sqrt();
                }
            } else {
                let bins_per_band = ((half_fft + 1) / num_bands).max(1);
                for (b, row) in raw_rms.iter_mut().enumerate() {
                    let k_start = b * bins_per_band;
                    let k_end = ((b + 1) * bins_per_band).min(half_fft + 1);
                    let mut energy = 0.0;
                    for bin in &buf[k_start..k_end] {
                        let mag = bin.norm() * norm;
                        energy += mag * mag;
                    }
                    row[f] = energy.sqrt();
                }
            }
        }

        let smoothed_bands: Vec<Vec<f64>> =
            raw_rms.iter().map(|band| smooth_5_hops(band)).collect();
        orig_band_envelopes.push(smoothed_bands);
    }

    let band_envelopes = orig_band_envelopes.clone();
    let raw_residual = residual.channels.clone();

    DustLayer {
        num_frames,
        orig_band_envelopes,
        band_envelopes,
        raw_residual,
    }
}

/// Default three-morphology decomposer splitting audio into transient, tonal, and dust layers.
#[derive(Clone, Debug)]
pub struct DefaultMorphologyDecomposer {
    fft_size: usize,
}

impl Default for DefaultMorphologyDecomposer {
    fn default() -> Self {
        Self { fft_size: 2048 }
    }
}

impl DefaultMorphologyDecomposer {
    /// Creates a decomposer with the standard `2048`-sample STFT window (`hop = 512`, `48` ERB bands).
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a decomposer configured for `fft_size` (`2048` standard or `4096` hi-res bass/bell).
    pub fn with_fft_size(fft_size: usize) -> Self {
        Self { fft_size }
    }

    /// Decomposes `audio` using the specified `fft_size` (`2048` or `4096`) with `hop_size = 512` and `num_bands = 48`.
    pub fn decompose_with_fft_size(
        &self,
        audio: &AudioBuffer,
        fft_size: usize,
    ) -> Result<SoundAnatomy, SculptError> {
        if fft_size != 2048 && fft_size != 4096 {
            return Err(SculptError::InvalidParameter(format!(
                "Invalid fft_size {fft_size} (expected 2048 or 4096)"
            )));
        }
        if audio.sample_rate == 0 {
            return Err(SculptError::InvalidAudio(
                "Sample rate must be greater than zero".to_string(),
            ));
        }
        let num_channels = audio.channels.len();
        if num_channels != 1 && num_channels != 2 {
            return Err(SculptError::InvalidAudio(format!(
                "Expected 1 (mono) or 2 (stereo) channels, got {num_channels}"
            )));
        }
        let total_samples = audio.channels[0].len();
        if total_samples == 0 {
            return Err(SculptError::InvalidAudio(
                "Audio buffer contains zero samples".to_string(),
            ));
        }
        for (ch, samples) in audio.channels.iter().enumerate() {
            if samples.len() != total_samples {
                return Err(SculptError::InvalidAudio(format!(
                    "Channel {ch} length {} does not match channel 0 length {total_samples}",
                    samples.len()
                )));
            }
            if samples.iter().any(|s| !s.is_finite()) {
                return Err(SculptError::InvalidAudio(format!(
                    "Channel {ch} contains non-finite (NaN/Inf) samples"
                )));
            }
        }

        let filterbank = CosineEarFilterbank::new(audio.sample_rate, fft_size, 512, 48);
        let (transients, x_res) = extract_transients(audio, &filterbank);
        let (tonal, x_dust_raw) = track_tonal_layer(&x_res, filterbank.grid());
        let dust = extract_dust_layer(&x_dust_raw, &filterbank);

        Ok(SoundAnatomy {
            sample_rate: audio.sample_rate,
            num_channels,
            total_samples,
            grid: filterbank.grid().clone(),
            tonal,
            transients,
            dust,
            tonal_warmth: LayerWarmthState::default(),
            transient_warmth: LayerWarmthState::default(),
            dust_warmth: LayerWarmthState::default(),
        })
    }
}

impl MorphologyDecomposer for DefaultMorphologyDecomposer {
    fn decompose(&self, audio: &AudioBuffer) -> Result<SoundAnatomy, SculptError> {
        self.decompose_with_fft_size(audio, self.fft_size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_5_hops_preserves_constant() {
        let vals = vec![0.42; 16];
        let smoothed = smooth_5_hops(&vals);
        for v in smoothed {
            assert!((v - 0.42).abs() < 1e-12);
        }
    }

    #[test]
    fn decompose_validates_channels_and_samples() {
        let dec = DefaultMorphologyDecomposer::new();
        let empty = AudioBuffer {
            sample_rate: 44100,
            channels: vec![],
        };
        assert!(matches!(
            dec.decompose(&empty),
            Err(SculptError::InvalidAudio(_))
        ));

        let three_ch = AudioBuffer {
            sample_rate: 44100,
            channels: vec![vec![0.0; 100]; 3],
        };
        assert!(matches!(
            dec.decompose(&three_ch),
            Err(SculptError::InvalidAudio(_))
        ));

        let empty_samples = AudioBuffer {
            sample_rate: 44100,
            channels: vec![vec![]],
        };
        assert!(matches!(
            dec.decompose(&empty_samples),
            Err(SculptError::InvalidAudio(_))
        ));

        let non_finite = AudioBuffer {
            sample_rate: 44100,
            channels: vec![vec![0.0, f64::NAN]],
        };
        assert!(matches!(
            dec.decompose(&non_finite),
            Err(SculptError::InvalidAudio(_))
        ));
    }

    fn null_db(orig: &[f64], recon: &[f64]) -> f64 {
        let sig: f64 = orig.iter().map(|x| x * x).sum();
        let err: f64 = orig
            .iter()
            .zip(recon.iter())
            .map(|(a, b)| (a - b) * (a - b))
            .sum();
        if err <= 0.0 {
            -300.0
        } else {
            10.0 * (err / sig.max(1e-30)).log10()
        }
    }

    #[test]
    fn e2e_decompose_synthesize_identity_and_morphology_separation() {
        use crate::resynth::PhaseCoherentSynthesizer;
        use crate::types::CoherentSynthesizer;

        let sr = 44100u32;
        let len = 44100usize; // 1.0 s
        let dec = DefaultMorphologyDecomposer::new();
        let syn = PhaseCoherentSynthesizer::new();

        // 1. Pure 440 Hz sine
        let sine: Vec<f64> = (0..len)
            .map(|n| 0.6 * (2.0 * PI * 440.0 * n as f64 / sr as f64 + 0.37).sin())
            .collect();
        let buf_sine = AudioBuffer {
            sample_rate: sr,
            channels: vec![sine.clone()],
        };
        let anat_sine = dec.decompose(&buf_sine).expect("decompose sine");
        assert_eq!(
            anat_sine.transients.events.len(),
            0,
            "sine should not trigger transients"
        );
        assert!(
            !anat_sine.tonal.tracks.is_empty(),
            "sine should produce tonal track"
        );
        let max_dust = anat_sine.dust.raw_residual[0]
            .iter()
            .skip(500)
            .take(len - 1000)
            .map(|x| x.abs())
            .fold(0.0_f64, f64::max);
        assert!(
            max_dust < 0.05,
            "interior tonal subtraction residual too large: {max_dust}"
        );
        let recon_sine = syn.synthesize(&anat_sine, 1.0);
        let db_sine = null_db(&sine, &recon_sine.channels[0]);
        assert!(db_sine < -50.0, "sine rebuild null {db_sine} dB");

        // 2. Polyphonic chord (220 + 330 + 523.25 Hz)
        let chord: Vec<f64> = (0..len)
            .map(|n| {
                let t = n as f64 / sr as f64;
                0.25 * (2.0 * PI * 220.0 * t).sin()
                    + 0.25 * (2.0 * PI * 330.0 * t + 0.5).cos()
                    + 0.2 * (2.0 * PI * 523.25 * t + 1.1).sin()
            })
            .collect();
        let buf_chord = AudioBuffer {
            sample_rate: sr,
            channels: vec![chord.clone()],
        };
        let anat_chord = dec.decompose(&buf_chord).expect("decompose chord");
        assert!(
            anat_chord.tonal.tracks.len() >= 3,
            "expected >= 3 polyphonic tracks, got {}",
            anat_chord.tonal.tracks.len()
        );
        let recon_chord = syn.synthesize(&anat_chord, 1.0);
        let db_chord = null_db(&chord, &recon_chord.channels[0]);
        assert!(db_chord < -50.0, "chord rebuild null {db_chord} dB");

        // 3. Click + 440 Hz sine
        let mut click_sine = sine.clone();
        click_sine[20000] += 0.85;
        let buf_cs = AudioBuffer {
            sample_rate: sr,
            channels: vec![click_sine.clone()],
        };
        let anat_cs = dec.decompose(&buf_cs).expect("decompose click+sine");
        assert!(
            anat_cs
                .transients
                .events
                .iter()
                .any(|e| e.peak_sample.abs_diff(20000) <= 2),
            "expected transient anchored near sample 20000, got {:?}",
            anat_cs
                .transients
                .events
                .iter()
                .map(|e| e.peak_sample)
                .collect::<Vec<_>>()
        );
        let recon_cs = syn.synthesize(&anat_cs, 1.0);
        let db_cs = null_db(&click_sine, &recon_cs.channels[0]);
        assert!(db_cs < -50.0, "click+sine rebuild null {db_cs} dB");

        // 4. Stretched 2.0x preserves transient peak amplitude / crest
        let recon_cs_2x = syn.synthesize(&anat_cs, 2.0);
        let peak_near_40k = recon_cs_2x.channels[0][39990..40010]
            .iter()
            .map(|x| x.abs())
            .fold(0.0_f64, f64::max);
        assert!(
            peak_near_40k > 0.7,
            "expected stretched transient peak near 40000, got {peak_near_40k}"
        );
    }
}

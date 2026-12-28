use crate::types::{EarFilterbank, EarGrid};

pub fn erb_from_hz(hz: f64) -> f64 {
    21.4 * (0.00437 * hz.max(0.0) + 1.0).log10()
}

pub fn hz_from_erb(erb: f64) -> f64 {
    (10.0_f64.powf(erb.max(0.0) / 21.4) - 1.0) / 0.00437
}

pub fn erb_bandwidth_hz(hz: f64) -> f64 {
    24.7 * (0.00437 * hz.max(0.0) + 1.0)
}

pub fn loudness_map(mu: f64, x: f64) -> f64 {
    if mu <= 0.0 {
        return x;
    }
    x.signum() * (1.0 + mu * x.abs()).ln() / (1.0 + mu).ln()
}

#[derive(Clone, Debug)]
pub struct CosineEarFilterbank {
    grid: EarGrid,
}

impl CosineEarFilterbank {
    pub fn new(sample_rate: u32, fft_size: usize, hop_size: usize, num_bands: usize) -> Self {
        let grid = EarGrid {
            sample_rate,
            fft_size,
            hop_size,
            num_bands,
            band_center_erb: Vec::new(),
            band_center_hz: Vec::new(),
            band_bandwidth_hz: Vec::new(),
            band_weights: Vec::new(),
        };
        Self { grid }
    }
}

impl EarFilterbank for CosineEarFilterbank {
    fn grid(&self) -> &EarGrid {
        &self.grid
    }

    fn analyze_channel(&self, _pcm: &[f64]) -> Vec<Vec<f64>> {
        todo!("Implementer A: CosineEarFilterbank::analyze_channel")
    }

    fn synthesize_channel(&self, _subbands: &[Vec<f64>], _len: usize) -> Vec<f64> {
        todo!("Implementer A: CosineEarFilterbank::synthesize_channel")
    }

    fn shape_bands_time(&self, _pcm: &[f64], _gains_per_band_frame: &[Vec<f64>]) -> Vec<f64> {
        todo!("Implementer A: CosineEarFilterbank::shape_bands_time")
    }
}

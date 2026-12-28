use crate::ear_space::CosineEarFilterbank;
use crate::types::{AudioBuffer, DustLayer, MorphologyDecomposer, SculptError, SoundAnatomy};

pub fn extract_dust_layer(
    _residual: &AudioBuffer,
    _filterbank: &CosineEarFilterbank,
) -> DustLayer {
    todo!("Implementer A: stochastic residual envelope & raw grit preservation")
}

#[derive(Clone, Debug, Default)]
pub struct DefaultMorphologyDecomposer;

impl DefaultMorphologyDecomposer {
    pub fn new() -> Self {
        Self
    }
}

impl MorphologyDecomposer for DefaultMorphologyDecomposer {
    fn decompose(&self, _audio: &AudioBuffer) -> Result<SoundAnatomy, SculptError> {
        todo!("Implementer A: 3-morphology decomposition")
    }
}

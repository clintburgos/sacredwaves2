use crate::ear_space::CosineEarFilterbank;
use crate::types::{AudioBuffer, TransientLayer};

pub fn extract_transients(
    _audio: &AudioBuffer,
    _filterbank: &CosineEarFilterbank,
) -> (TransientLayer, AudioBuffer) {
    todo!("Implementer A: per-band onset detection & overlap-safe transient extraction")
}

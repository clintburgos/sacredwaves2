use crate::types::{AudioBuffer, EarGrid, TonalLayer};

pub fn track_tonal_layer(
    _residual: &AudioBuffer,
    _grid: &EarGrid,
) -> (TonalLayer, AudioBuffer) {
    todo!("Implementer A: polyphonic/inharmonic partial tracker + micro-drift split")
}

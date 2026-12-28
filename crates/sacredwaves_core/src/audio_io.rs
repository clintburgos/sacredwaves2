use std::path::Path;

use crate::types::{AudioBuffer, ExportBitDepth, SculptError};

pub fn load_audio<P: AsRef<Path>>(_path: P) -> Result<AudioBuffer, SculptError> {
    todo!("Implementer A: Symphonia/Hound audio decode")
}

pub fn load_audio_bytes(_bytes: &[u8], _hint_ext: Option<&str>) -> Result<AudioBuffer, SculptError> {
    todo!("Implementer A: in-memory Symphonia/Hound audio decode")
}

pub fn save_wav<P: AsRef<Path>>(
    _path: P,
    _audio: &AudioBuffer,
    _depth: ExportBitDepth,
) -> Result<(), SculptError> {
    todo!("Implementer A: Hound WAV export with clamping")
}

pub fn encode_wav_bytes(
    _audio: &AudioBuffer,
    _depth: ExportBitDepth,
) -> Result<Vec<u8>, SculptError> {
    todo!("Implementer A: in-memory Hound WAV encode")
}

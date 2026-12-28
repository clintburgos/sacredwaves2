use crate::types::{
    ExtractedMacroProfile, MacroControls, MacroExtractor, SoundAnatomy,
};

#[derive(Clone, Debug, Default)]
pub struct DefaultMacroExtractor;

impl DefaultMacroExtractor {
    pub fn new() -> Self {
        Self
    }
}

impl MacroExtractor for DefaultMacroExtractor {
    fn extract_summary(&self, _anatomy: &SoundAnatomy) -> ExtractedMacroProfile {
        todo!("Implementer A: DefaultMacroExtractor::extract_summary")
    }
}

pub fn apply_phase1_macros(
    _anatomy: &SoundAnatomy,
    _macros: &MacroControls,
    _sub_clean_cutoff_hz: f64,
    _effective_sub_clean: f64,
    _extreme_physics: bool,
) -> SoundAnatomy {
    todo!("Implementer A: Phase 1 macro warps inside SoundAnatomy")
}

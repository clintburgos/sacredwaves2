use crate::types::{PsychoParams, SoundAnatomy};

pub fn plomp_levelt_roughness(delta_erb: f64) -> f64 {
    if delta_erb <= 0.0 {
        return 0.0;
    }
    let s = 3.68;
    let r_max = 0.174_820_234_142_361_33;
    let val = ((-0.84 * s * delta_erb).exp() - (-1.38 * s * delta_erb).exp()) / r_max;
    val.clamp(0.0, 1.0)
}

pub fn apply_sub_clean_lock(_anatomy: &mut SoundAnatomy, _cutoff_hz: f64, _strength: f64) {
    todo!("Implementer B: <100 Hz sub clean lock")
}

pub fn apply_psychoacoustics(
    _anatomy: &SoundAnatomy,
    _psycho: &PsychoParams,
    _blend_clash: f64,
    _sub_lock: f64,
    _extreme_physics: bool,
) -> SoundAnatomy {
    todo!("Implementer B: dissonance gravity, roughness, sub lock, missing fundamental")
}

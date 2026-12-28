use crate::types::{NonlinearParams, SoundAnatomy};

pub fn asymmetric_warmth(drive: f64, asymmetry: f64, x: f64) -> f64 {
    if drive <= 0.0 {
        return x;
    }
    let c = 0.4 * asymmetry.clamp(-1.0, 1.0);
    let tc = c.tanh();
    ((drive * x + c).tanh() - tc) / (1.0 + tc.abs())
}

pub fn bucket_squeeze(threshold: f64, ratio: f64, makeup: f64, x: f64) -> f64 {
    let abs_x = x.abs();
    if abs_x <= threshold || ratio <= 1.0 {
        makeup * x
    } else {
        makeup * (threshold + (abs_x - threshold) / ratio) * x.signum()
    }
}

pub fn stepped_fracture(step: f64, x: f64) -> f64 {
    if step <= 0.0 {
        return x;
    }
    x.signum() * step * (x.abs() / step).floor()
}

pub fn transient_duck_gain(duck_amount: f64, envelope: f64) -> f64 {
    let d = duck_amount.clamp(0.0, 1.0);
    let e = envelope.clamp(0.0, 1.0);
    (1.0 - 0.85 * d * e).clamp(0.15, 1.0)
}

pub fn apply_nonlinear_chamber(
    _anatomy: &SoundAnatomy,
    _params: &NonlinearParams,
    _extreme_physics: bool,
) -> SoundAnatomy {
    todo!("Implementer B: per-layer squeeze, fracture, cross-layer coupling, and warmth state")
}

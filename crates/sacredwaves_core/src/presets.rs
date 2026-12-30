//! Built-in sculpting presets, chimera recipes, canonical parameter ranges, unified AnatomyOperator pipeline, and RFC 8259 JSON helpers.

use std::collections::BTreeMap;

use crate::types::{
    AlignmentMode, AnatomyOperator, ChimeraParams, LayerMask, MacroControls, NonlinearParams,
    PsychoParams, SculptError, SculptParams, SoundAnatomy,
};

/// Canonical slider/CLI range specification for a sculpting parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamRange {
    /// Canonical parameter name.
    pub name: &'static str,
    /// Minimum allowed value in this mode.
    pub min: f64,
    /// Maximum allowed value in this mode.
    pub max: f64,
    /// UI/CLI suggested step increment.
    pub step: f64,
}

/// Returns the canonical parameter range table shared across DSP clamps, CLI validation, and Web UI.
pub fn parameter_ranges(extreme: bool) -> Vec<ParamRange> {
    if extreme {
        vec![
            ParamRange {
                name: "pitch_shift_erb",
                min: -24.0,
                max: 24.0,
                step: 0.01,
            },
            ParamRange {
                name: "pitch_shift_semitones",
                min: -48.0,
                max: 48.0,
                step: 0.1,
            },
            ParamRange {
                name: "dispersion_stretch",
                min: 0.05,
                max: 8.0,
                step: 0.01,
            },
            ParamRange {
                name: "time_stretch",
                min: 0.1,
                max: 12.0,
                step: 0.01,
            },
            ParamRange {
                name: "tone_body_tilt",
                min: -3.0,
                max: 3.0,
                step: 0.01,
            },
            ParamRange {
                name: "micro_drift_scale",
                min: 0.0,
                max: 10.0,
                step: 0.01,
            },
            ParamRange {
                name: "hit_punch",
                min: 0.0,
                max: 8.0,
                step: 0.01,
            },
            ParamRange {
                name: "tonal_mix",
                min: 0.0,
                max: 6.0,
                step: 0.01,
            },
            ParamRange {
                name: "dust_mix",
                min: 0.0,
                max: 6.0,
                step: 0.01,
            },
            ParamRange {
                name: "squeeze_amount",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "squeeze_ratio",
                min: 1.0,
                max: 32.0,
                step: 0.1,
            },
            ParamRange {
                name: "warmth_drive",
                min: 0.0,
                max: 12.0,
                step: 0.01,
            },
            ParamRange {
                name: "warmth_asymmetry",
                min: -1.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "fracture_steps",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "transient_duck_tonal",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "tonal_excite_dust",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "tonal_nonlinear",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "transient_nonlinear",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "dust_nonlinear",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "duck_dust",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "duck_release_ms",
                min: 10.0,
                max: 1000.0,
                step: 1.0,
            },
            ParamRange {
                name: "body_squeeze",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "hits_squeeze",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "dust_squeeze",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "body_warmth",
                min: 0.0,
                max: 12.0,
                step: 0.01,
            },
            ParamRange {
                name: "hits_warmth",
                min: 0.0,
                max: 12.0,
                step: 0.01,
            },
            ParamRange {
                name: "dust_warmth",
                min: 0.0,
                max: 12.0,
                step: 0.01,
            },
            ParamRange {
                name: "dissonance_gravity",
                min: -3.0,
                max: 3.0,
                step: 0.01,
            },
            ParamRange {
                name: "roughness_boost",
                min: 0.0,
                max: 4.0,
                step: 0.01,
            },
            ParamRange {
                name: "sub_clean_cutoff_hz",
                min: 28.0,
                max: 220.0,
                step: 1.0,
            },
            ParamRange {
                name: "sub_clean_strength",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "missing_fundamental",
                min: 0.0,
                max: 2.0,
                step: 0.01,
            },
            ParamRange {
                name: "output_gain_db",
                min: -36.0,
                max: 24.0,
                step: 0.1,
            },
        ]
    } else {
        vec![
            ParamRange {
                name: "pitch_shift_erb",
                min: -12.0,
                max: 12.0,
                step: 0.01,
            },
            ParamRange {
                name: "pitch_shift_semitones",
                min: -24.0,
                max: 24.0,
                step: 0.1,
            },
            ParamRange {
                name: "dispersion_stretch",
                min: 0.25,
                max: 3.0,
                step: 0.01,
            },
            ParamRange {
                name: "time_stretch",
                min: 0.25,
                max: 8.0,
                step: 0.01,
            },
            ParamRange {
                name: "tone_body_tilt",
                min: -1.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "micro_drift_scale",
                min: 0.0,
                max: 3.0,
                step: 0.01,
            },
            ParamRange {
                name: "hit_punch",
                min: 0.0,
                max: 3.0,
                step: 0.01,
            },
            ParamRange {
                name: "tonal_mix",
                min: 0.0,
                max: 2.0,
                step: 0.01,
            },
            ParamRange {
                name: "dust_mix",
                min: 0.0,
                max: 2.5,
                step: 0.01,
            },
            ParamRange {
                name: "squeeze_amount",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "squeeze_ratio",
                min: 1.0,
                max: 16.0,
                step: 0.1,
            },
            ParamRange {
                name: "warmth_drive",
                min: 0.0,
                max: 4.0,
                step: 0.01,
            },
            ParamRange {
                name: "warmth_asymmetry",
                min: -1.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "fracture_steps",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "transient_duck_tonal",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "tonal_excite_dust",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "tonal_nonlinear",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "transient_nonlinear",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "dust_nonlinear",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "duck_dust",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "duck_release_ms",
                min: 20.0,
                max: 500.0,
                step: 1.0,
            },
            ParamRange {
                name: "body_squeeze",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "hits_squeeze",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "dust_squeeze",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "body_warmth",
                min: 0.0,
                max: 4.0,
                step: 0.01,
            },
            ParamRange {
                name: "hits_warmth",
                min: 0.0,
                max: 4.0,
                step: 0.01,
            },
            ParamRange {
                name: "dust_warmth",
                min: 0.0,
                max: 4.0,
                step: 0.01,
            },
            ParamRange {
                name: "dissonance_gravity",
                min: -1.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "roughness_boost",
                min: 0.0,
                max: 2.0,
                step: 0.01,
            },
            ParamRange {
                name: "sub_clean_cutoff_hz",
                min: 40.0,
                max: 160.0,
                step: 1.0,
            },
            ParamRange {
                name: "sub_clean_strength",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "missing_fundamental",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "output_gain_db",
                min: -24.0,
                max: 12.0,
                step: 0.1,
            },
        ]
    }
}

/// Looks up the canonical `ParamRange` for a named sculpting parameter.
pub fn find_param_range(name: &str, extreme: bool) -> Option<ParamRange> {
    let canonical = match name {
        "sub_lock" => "sub_clean_strength",
        "blend_clash" => "dissonance_gravity",
        other => other,
    };
    parameter_ranges(extreme)
        .into_iter()
        .find(|r| r.name == canonical)
}

#[inline]
fn clamp_to_range(val: &mut f64, name: &str, default: f64, extreme: bool) {
    if !val.is_finite() {
        *val = default;
    }
    if let Some(r) = find_param_range(name, extreme) {
        *val = val.clamp(r.min, r.max);
    }
}

#[inline]
fn clamp_opt_to_range(val: &mut Option<f64>, name: &str, extreme: bool) {
    if let Some(v) = val {
        if !v.is_finite() {
            *val = None;
        } else if let Some(r) = find_param_range(name, extreme) {
            *v = v.clamp(r.min, r.max);
        }
    }
}

/// Clamps all numeric fields of `params` to `parameter_ranges(params.extreme_physics)`.
pub fn clamp_sculpt_params(params: &mut SculptParams) {
    let ext = params.extreme_physics;
    let d = SculptParams::default();
    clamp_to_range(
        &mut params.macros.pitch_shift_erb,
        "pitch_shift_erb",
        d.macros.pitch_shift_erb,
        ext,
    );
    clamp_to_range(
        &mut params.macros.pitch_shift_semitones,
        "pitch_shift_semitones",
        d.macros.pitch_shift_semitones,
        ext,
    );
    clamp_to_range(
        &mut params.macros.dispersion_stretch,
        "dispersion_stretch",
        d.macros.dispersion_stretch,
        ext,
    );
    clamp_to_range(
        &mut params.macros.time_stretch,
        "time_stretch",
        d.macros.time_stretch,
        ext,
    );
    clamp_to_range(
        &mut params.macros.tone_body_tilt,
        "tone_body_tilt",
        d.macros.tone_body_tilt,
        ext,
    );
    clamp_to_range(
        &mut params.macros.micro_drift_scale,
        "micro_drift_scale",
        d.macros.micro_drift_scale,
        ext,
    );
    clamp_to_range(
        &mut params.macros.hit_punch,
        "hit_punch",
        d.macros.hit_punch,
        ext,
    );
    clamp_to_range(
        &mut params.macros.tonal_mix,
        "tonal_mix",
        d.macros.tonal_mix,
        ext,
    );
    clamp_to_range(
        &mut params.macros.dust_mix,
        "dust_mix",
        d.macros.dust_mix,
        ext,
    );
    clamp_to_range(
        &mut params.macros.sub_lock,
        "sub_lock",
        d.macros.sub_lock,
        ext,
    );
    clamp_to_range(
        &mut params.macros.blend_clash,
        "blend_clash",
        d.macros.blend_clash,
        ext,
    );

    clamp_to_range(
        &mut params.nonlinear.squeeze_amount,
        "squeeze_amount",
        d.nonlinear.squeeze_amount,
        ext,
    );
    clamp_to_range(
        &mut params.nonlinear.squeeze_ratio,
        "squeeze_ratio",
        d.nonlinear.squeeze_ratio,
        ext,
    );
    clamp_to_range(
        &mut params.nonlinear.warmth_drive,
        "warmth_drive",
        d.nonlinear.warmth_drive,
        ext,
    );
    clamp_to_range(
        &mut params.nonlinear.warmth_asymmetry,
        "warmth_asymmetry",
        d.nonlinear.warmth_asymmetry,
        ext,
    );
    clamp_to_range(
        &mut params.nonlinear.fracture_steps,
        "fracture_steps",
        d.nonlinear.fracture_steps,
        ext,
    );
    clamp_to_range(
        &mut params.nonlinear.transient_duck_tonal,
        "transient_duck_tonal",
        d.nonlinear.transient_duck_tonal,
        ext,
    );
    clamp_to_range(
        &mut params.nonlinear.tonal_excite_dust,
        "tonal_excite_dust",
        d.nonlinear.tonal_excite_dust,
        ext,
    );
    clamp_to_range(
        &mut params.nonlinear.tonal_nonlinear,
        "tonal_nonlinear",
        d.nonlinear.tonal_nonlinear,
        ext,
    );
    clamp_to_range(
        &mut params.nonlinear.transient_nonlinear,
        "transient_nonlinear",
        d.nonlinear.transient_nonlinear,
        ext,
    );
    clamp_to_range(
        &mut params.nonlinear.dust_nonlinear,
        "dust_nonlinear",
        d.nonlinear.dust_nonlinear,
        ext,
    );
    clamp_to_range(
        &mut params.nonlinear.duck_dust,
        "duck_dust",
        d.nonlinear.duck_dust,
        ext,
    );
    clamp_to_range(
        &mut params.nonlinear.duck_release_ms,
        "duck_release_ms",
        d.nonlinear.duck_release_ms,
        ext,
    );
    clamp_opt_to_range(&mut params.nonlinear.body_squeeze, "body_squeeze", ext);
    clamp_opt_to_range(&mut params.nonlinear.hits_squeeze, "hits_squeeze", ext);
    clamp_opt_to_range(&mut params.nonlinear.dust_squeeze, "dust_squeeze", ext);
    clamp_opt_to_range(&mut params.nonlinear.body_warmth, "body_warmth", ext);
    clamp_opt_to_range(&mut params.nonlinear.hits_warmth, "hits_warmth", ext);
    clamp_opt_to_range(&mut params.nonlinear.dust_warmth, "dust_warmth", ext);

    clamp_to_range(
        &mut params.psycho.dissonance_gravity,
        "dissonance_gravity",
        d.psycho.dissonance_gravity,
        ext,
    );
    clamp_to_range(
        &mut params.psycho.roughness_boost,
        "roughness_boost",
        d.psycho.roughness_boost,
        ext,
    );
    clamp_to_range(
        &mut params.psycho.sub_clean_cutoff_hz,
        "sub_clean_cutoff_hz",
        d.psycho.sub_clean_cutoff_hz,
        ext,
    );
    clamp_to_range(
        &mut params.psycho.sub_clean_strength,
        "sub_clean_strength",
        d.psycho.sub_clean_strength,
        ext,
    );
    clamp_to_range(
        &mut params.psycho.missing_fundamental,
        "missing_fundamental",
        d.psycho.missing_fundamental,
        ext,
    );

    clamp_to_range(
        &mut params.output_gain_db,
        "output_gain_db",
        d.output_gain_db,
        ext,
    );
}

#[inline]
fn lookup_range<'a>(ranges: &'a [ParamRange], name: &str) -> Option<&'a ParamRange> {
    ranges.iter().find(|r| r.name == name)
}

fn push_json_range_warning(
    json_path: &str,
    range_name: &str,
    val: f64,
    extreme: bool,
    ranges: &[ParamRange],
    ext_ranges: &[ParamRange],
    warnings: &mut Vec<String>,
) {
    let Some(r) = lookup_range(ranges, range_name) else {
        return;
    };
    if !val.is_finite() || val < r.min || val > r.max {
        let clamped = if val.is_finite() {
            val.clamp(r.min, r.max)
        } else {
            r.min
        };
        if extreme {
            warnings.push(format!(
                "JSON parameter '{json_path}' value {val} exceeds extreme bounds [{} .. {}]; clamping to {clamped}",
                r.min, r.max
            ));
        } else if let Some(r_ext) = lookup_range(ext_ranges, range_name) {
            if r_ext.min == r.min && r_ext.max == r.max {
                warnings.push(format!(
                    "JSON parameter '{json_path}' value {val} exceeds fixed bounds [{} .. {}]; clamping to {clamped}",
                    r.min, r.max
                ));
            } else {
                warnings.push(format!(
                    "JSON parameter '{json_path}' value {val} exceeds nominal bounds without extreme_physics [{} .. {}]; clamping to {clamped} (set \"extreme_physics\": true or pass --extreme for [{} .. {}])",
                    r.min, r.max, r_ext.min, r_ext.max
                ));
            }
        }
    }
}

fn push_json_opt_range_warning(
    json_path: &str,
    range_name: &str,
    maybe_val: Option<f64>,
    extreme: bool,
    ranges: &[ParamRange],
    ext_ranges: &[ParamRange],
    warnings: &mut Vec<String>,
) {
    let Some(val) = maybe_val else {
        return;
    };
    if !val.is_finite() {
        warnings.push(format!(
            "JSON parameter '{json_path}' value {val} is non-finite; clearing to null"
        ));
    } else {
        push_json_range_warning(
            json_path, range_name, val, extreme, ranges, ext_ranges, warnings,
        );
    }
}

/// Checks all numeric fields of `params` (and optional `chimera`) against canonical parameter
/// bounds prior to clamping and returns human-readable JSON clamping warnings.
pub fn collect_json_range_clamp_warnings(
    params: &SculptParams,
    chimera: Option<&ChimeraParams>,
) -> Vec<String> {
    let mut warnings = Vec::new();
    let ext = params.extreme_physics;
    let ranges = parameter_ranges(ext);
    let ext_ranges = if ext {
        Vec::new()
    } else {
        parameter_ranges(true)
    };
    let m = &params.macros;
    let n = &params.nonlinear;
    let y = &params.psycho;

    // Skip deprecated mirrors `macros.sub_lock` and `macros.blend_clash` because merge helpers
    // synchronize them into canonical `psycho.sub_clean_strength` and `psycho.dissonance_gravity`.
    let scalar_checks: [(&str, &str, f64); 27] = [
        ("output_gain_db", "output_gain_db", params.output_gain_db),
        (
            "macros.pitch_shift_erb",
            "pitch_shift_erb",
            m.pitch_shift_erb,
        ),
        (
            "macros.pitch_shift_semitones",
            "pitch_shift_semitones",
            m.pitch_shift_semitones,
        ),
        (
            "macros.dispersion_stretch",
            "dispersion_stretch",
            m.dispersion_stretch,
        ),
        ("macros.time_stretch", "time_stretch", m.time_stretch),
        ("macros.tone_body_tilt", "tone_body_tilt", m.tone_body_tilt),
        (
            "macros.micro_drift_scale",
            "micro_drift_scale",
            m.micro_drift_scale,
        ),
        ("macros.hit_punch", "hit_punch", m.hit_punch),
        ("macros.tonal_mix", "tonal_mix", m.tonal_mix),
        ("macros.dust_mix", "dust_mix", m.dust_mix),
        (
            "nonlinear.squeeze_amount",
            "squeeze_amount",
            n.squeeze_amount,
        ),
        ("nonlinear.squeeze_ratio", "squeeze_ratio", n.squeeze_ratio),
        ("nonlinear.warmth_drive", "warmth_drive", n.warmth_drive),
        (
            "nonlinear.warmth_asymmetry",
            "warmth_asymmetry",
            n.warmth_asymmetry,
        ),
        (
            "nonlinear.fracture_steps",
            "fracture_steps",
            n.fracture_steps,
        ),
        (
            "nonlinear.transient_duck_tonal",
            "transient_duck_tonal",
            n.transient_duck_tonal,
        ),
        (
            "nonlinear.tonal_excite_dust",
            "tonal_excite_dust",
            n.tonal_excite_dust,
        ),
        (
            "nonlinear.tonal_nonlinear",
            "tonal_nonlinear",
            n.tonal_nonlinear,
        ),
        (
            "nonlinear.transient_nonlinear",
            "transient_nonlinear",
            n.transient_nonlinear,
        ),
        (
            "nonlinear.dust_nonlinear",
            "dust_nonlinear",
            n.dust_nonlinear,
        ),
        ("nonlinear.duck_dust", "duck_dust", n.duck_dust),
        (
            "nonlinear.duck_release_ms",
            "duck_release_ms",
            n.duck_release_ms,
        ),
        (
            "psycho.dissonance_gravity",
            "dissonance_gravity",
            y.dissonance_gravity,
        ),
        (
            "psycho.roughness_boost",
            "roughness_boost",
            y.roughness_boost,
        ),
        (
            "psycho.sub_clean_cutoff_hz",
            "sub_clean_cutoff_hz",
            y.sub_clean_cutoff_hz,
        ),
        (
            "psycho.sub_clean_strength",
            "sub_clean_strength",
            y.sub_clean_strength,
        ),
        (
            "psycho.missing_fundamental",
            "missing_fundamental",
            y.missing_fundamental,
        ),
    ];
    for (json_path, range_name, val) in scalar_checks {
        push_json_range_warning(
            json_path,
            range_name,
            val,
            ext,
            &ranges,
            &ext_ranges,
            &mut warnings,
        );
    }

    let opt_checks: [(&str, &str, Option<f64>); 6] = [
        ("nonlinear.body_squeeze", "body_squeeze", n.body_squeeze),
        ("nonlinear.hits_squeeze", "hits_squeeze", n.hits_squeeze),
        ("nonlinear.dust_squeeze", "dust_squeeze", n.dust_squeeze),
        ("nonlinear.body_warmth", "body_warmth", n.body_warmth),
        ("nonlinear.hits_warmth", "hits_warmth", n.hits_warmth),
        ("nonlinear.dust_warmth", "dust_warmth", n.dust_warmth),
    ];
    for (json_path, range_name, maybe_val) in opt_checks {
        push_json_opt_range_warning(
            json_path,
            range_name,
            maybe_val,
            ext,
            &ranges,
            &ext_ranges,
            &mut warnings,
        );
    }

    if let Some(c) = chimera {
        for (json_path, val) in [
            ("chimera.body_from_donor", c.body_from_donor),
            ("chimera.drift_from_donor", c.drift_from_donor),
            ("chimera.transients_from_donor", c.transients_from_donor),
            ("chimera.dust_from_donor", c.dust_from_donor),
        ] {
            if !val.is_finite() || !(0.0..=1.0).contains(&val) {
                let clamped = if val.is_finite() {
                    val.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                warnings.push(format!(
                    "JSON parameter '{json_path}' value {val} exceeds fixed bounds [{} .. {}]; clamping to {clamped}",
                    0.0, 1.0
                ));
            }
        }
    }

    warnings
}

/// Built-in sculpting preset definition.
#[derive(Clone, Debug)]
pub struct PresetSpec {
    /// Machine-readable preset identifier slug.
    pub slug: &'static str,
    /// Human-readable display title.
    pub name: &'static str,
    /// Plain-English description of the preset's sonic effect.
    pub description: &'static str,
    /// Sculpting parameters associated with this preset.
    pub params: SculptParams,
}

/// Returns all 17 built-in sculpting presets.
///
/// Preset slugs intentionally remain in numerical order (`05_body_only`, `06_dust_only`, `06b_hits_only`),
/// while UI and layer controls always present `Body -> Hits -> Dust`.
pub fn builtin_presets() -> Vec<PresetSpec> {
    let mut presets = vec![
        PresetSpec {
            slug: "01_unedited_rebuild",
            name: "Unedited Rebuild",
            description: "Clean pass-through reference rebuild across Body, Hits, and Dust.",
            params: SculptParams::default(),
        },
        PresetSpec {
            slug: "02_inharmonic_glass_bell",
            name: "Shimmering Glass Bell",
            description: "Stretches harmonic spacing and sustain into shimmering glass and bell tones.",
            params: SculptParams {
                macros: MacroControls {
                    dispersion_stretch: 2.15,
                    time_stretch: 1.45,
                    tone_body_tilt: 0.25,
                    micro_drift_scale: 1.3,
                    ..MacroControls::default()
                },
                output_gain_db: -1.5,
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "03_per_layer_squeeze_warmth",
            name: "Per-Layer Squeeze & Warmth",
            description: "Punches up Body dynamics and warm tube drive while keeping drum Hits crisp.",
            params: SculptParams {
                nonlinear: NonlinearParams {
                    squeeze_amount: 0.75,
                    squeeze_ratio: 6.0,
                    warmth_drive: 2.2,
                    warmth_asymmetry: 0.65,
                    transient_duck_tonal: 0.45,
                    tonal_excite_dust: 0.35,
                    transient_nonlinear: 0.0,
                    duck_dust: 0.20,
                    ..NonlinearParams::default()
                },
                output_gain_db: -5.2,
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "04_digital_fracture",
            name: "Digital Fracture",
            description: "Steps note and overtone pitches and levels onto a crisp digital grid with extra air texture.",
            params: SculptParams {
                macros: MacroControls {
                    dust_mix: 1.25,
                    ..MacroControls::default()
                },
                nonlinear: NonlinearParams {
                    fracture_steps: 0.65,
                    warmth_drive: 0.8,
                    ..NonlinearParams::default()
                },
                output_gain_db: -3.0,
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "05_body_only",
            name: "Body Only",
            description: "Solos the tonal sustain Body while muting Hits and Dust. Tip: on the CLI, pass --only-body (--solo body) to apply a non-destructive layer solo on top of any --preset.",
            params: SculptParams {
                macros: MacroControls {
                    tonal_mix: 1.0,
                    hit_punch: 0.0,
                    dust_mix: 0.0,
                    ..MacroControls::default()
                },
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "06_dust_only",
            name: "Dust Only",
            description: "Solos the air, breath, and vinyl Dust layer at full natural level while muting Body and Hits. Tip: on the CLI, pass --only-dust (--solo dust) to apply a non-destructive layer solo on top of any --preset.",
            params: SculptParams {
                macros: MacroControls {
                    tonal_mix: 0.0,
                    hit_punch: 0.0,
                    dust_mix: 1.0,
                    ..MacroControls::default()
                },
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "06b_hits_only",
            name: "Hits Only",
            description: "Solos sharp transient Hits at full natural level while muting Body and Dust. Tip: on the CLI, pass --only-hits (--solo hits) to apply a non-destructive layer solo on top of any --preset.",
            params: SculptParams {
                macros: MacroControls {
                    tonal_mix: 0.0,
                    hit_punch: 1.0,
                    dust_mix: 0.0,
                    ..MacroControls::default()
                },
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "07_psycho_dissonance_sublock",
            name: "Chord Smooth/Grit + Sub-Bass Lock",
            description: "Adds gritty upper-chord tension and upper bass harmonics while locking <100 Hz sub solid.",
            params: SculptParams {
                macros: MacroControls {
                    sub_lock: 1.0,
                    blend_clash: 0.75,
                    ..MacroControls::default()
                },
                psycho: PsychoParams {
                    dissonance_gravity: 0.75,
                    roughness_boost: 0.6,
                    sub_clean_cutoff_hz: 100.0,
                    sub_clean_strength: 1.0,
                    missing_fundamental: 0.55,
                    ..PsychoParams::default()
                },
                output_gain_db: -2.5,
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "08_extreme_glass_fracture",
            name: "Extreme Glass Fracture",
            description: "Pushes dispersion, time stretch, drive, and digital stepping beyond physical bounds.",
            params: SculptParams {
                macros: MacroControls {
                    dispersion_stretch: 4.5,
                    time_stretch: 2.5,
                    ..MacroControls::default()
                },
                nonlinear: NonlinearParams {
                    warmth_drive: 6.0,
                    fracture_steps: 0.85,
                    ..NonlinearParams::default()
                },
                extreme_physics: true,
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "09_dusty_lofi_cassette",
            name: "Dusty Lo-Fi Cassette",
            description: "Rolls off bright highs with warm tape drive, gentle pitch wobble, and extra vinyl dust.",
            params: SculptParams {
                macros: MacroControls {
                    tone_body_tilt: -0.45,
                    micro_drift_scale: 1.45,
                    dust_mix: 1.25,
                    ..MacroControls::default()
                },
                nonlinear: NonlinearParams {
                    squeeze_amount: 0.35,
                    squeeze_ratio: 3.5,
                    warmth_drive: 1.15,
                    warmth_asymmetry: -0.45,
                    ..NonlinearParams::default()
                },
                output_gain_db: -2.5,
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "10_clean_sub_phone_bass",
            name: "Clean Sub & Phone Bass",
            description: "Locks <95 Hz sub bass clean while adding upper overtones so bass translates on small speakers.",
            params: SculptParams {
                macros: MacroControls {
                    sub_lock: 1.0,
                    blend_clash: 0.0,
                    ..MacroControls::default()
                },
                psycho: PsychoParams {
                    dissonance_gravity: 0.0,
                    roughness_boost: 0.0,
                    sub_clean_cutoff_hz: 95.0,
                    sub_clean_strength: 1.0,
                    missing_fundamental: 0.65,
                    ..PsychoParams::default()
                },
                output_gain_db: -3.0,
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "11_shimmer_chord_polish",
            name: "Shimmer Chord Polish",
            description: "Smooths chord intervals gently, lifts upper air, and adds warm tube shine.",
            params: SculptParams {
                macros: MacroControls {
                    tone_body_tilt: 0.30,
                    blend_clash: -0.35,
                    ..MacroControls::default()
                },
                nonlinear: NonlinearParams {
                    warmth_drive: 0.55,
                    warmth_asymmetry: 0.35,
                    tonal_excite_dust: 0.25,
                    ..NonlinearParams::default()
                },
                psycho: PsychoParams {
                    dissonance_gravity: -0.35,
                    ..PsychoParams::default()
                },
                output_gain_db: -2.0,
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "12_sp404_vinyl_glue",
            name: "SP-404 Vinyl Glue",
            description: "Classic sampler punch with warm tape squeeze, dark roll-off, vinyl air, and untouched drum hits.",
            params: SculptParams {
                macros: MacroControls {
                    tone_body_tilt: -0.35,
                    dust_mix: 1.35,
                    ..MacroControls::default()
                },
                nonlinear: NonlinearParams {
                    squeeze_amount: 0.45,
                    squeeze_ratio: 4.0,
                    warmth_drive: 1.15,
                    warmth_asymmetry: -0.6,
                    transient_nonlinear: 0.0,
                    ..NonlinearParams::default()
                },
                output_gain_db: -2.5,
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "13_vhs_wobble_pad",
            name: "VHS Wobble Pad",
            description: "Dreamy analog tape flutter with softened highs, extra room hiss, and warm worn-cassette saturation.",
            params: SculptParams {
                macros: MacroControls {
                    tone_body_tilt: -0.25,
                    micro_drift_scale: 1.85,
                    dust_mix: 1.20,
                    ..MacroControls::default()
                },
                nonlinear: NonlinearParams {
                    warmth_drive: 0.95,
                    warmth_asymmetry: -0.5,
                    ..NonlinearParams::default()
                },
                output_gain_db: -3.0,
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "14_glacial_ambient_drone",
            name: "Glacial Ambient Drone",
            description: "Slows time 6x into a calm, steady ambient wash with gentle tape warmth and airy texture.",
            params: SculptParams {
                macros: MacroControls {
                    time_stretch: 6.0,
                    micro_drift_scale: 0.45,
                    dust_mix: 1.15,
                    ..MacroControls::default()
                },
                nonlinear: NonlinearParams {
                    warmth_drive: 0.35,
                    ..NonlinearParams::default()
                },
                output_gain_db: -2.0,
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "15_mpc12_crunch",
            name: "MPC-12 Crunch",
            description: "Classic 12-bit sampler punch with thick dusty drum-sampler grit, stepped digital crunch, and boosted vinyl air.",
            params: SculptParams {
                macros: MacroControls {
                    tone_body_tilt: -0.20,
                    dust_mix: 1.15,
                    ..MacroControls::default()
                },
                nonlinear: NonlinearParams {
                    squeeze_amount: 0.40,
                    squeeze_ratio: 4.5,
                    warmth_drive: 1.35,
                    warmth_asymmetry: -0.35,
                    fracture_steps: 0.25,
                    transient_nonlinear: 0.5,
                    ..NonlinearParams::default()
                },
                output_gain_db: -2.5,
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "16_industrial_techno_punch",
            name: "Industrial Techno Punch",
            description: "Heavy distorted drum slam, tight kick ducking, mono-folded <90 Hz sub, and crisp drum snap.",
            params: SculptParams {
                macros: MacroControls {
                    sub_lock: 1.0,
                    ..MacroControls::default()
                },
                nonlinear: NonlinearParams {
                    squeeze_amount: 0.55,
                    squeeze_ratio: 6.0,
                    warmth_drive: 1.85,
                    warmth_asymmetry: -0.75,
                    transient_duck_tonal: 0.55,
                    duck_dust: 0.35,
                    duck_release_ms: 85.0,
                    preserve_transient_crest: true,
                    ..NonlinearParams::default()
                },
                psycho: PsychoParams {
                    sub_clean_cutoff_hz: 90.0,
                    sub_clean_strength: 1.0,
                    sub_mono_fold: true,
                    ..PsychoParams::default()
                },
                output_gain_db: -3.5,
                ..SculptParams::default()
            },
        },
    ];
    for p in &mut presets {
        p.params.base_sub_lock = p.params.psycho.sub_clean_strength;
        p.params.base_dissonance = p.params.psycho.dissonance_gravity;
    }
    presets
}

/// Resolves a built-in preset by slug, name, or short alias (e.g., `"hits_only"`, `"sp404"`, `"lofi"`).
pub fn find_preset(slug_or_name: &str) -> Option<PresetSpec> {
    let query = slug_or_name.trim();
    if query.is_empty() {
        return None;
    }
    let presets = builtin_presets();
    if let Some(found) = presets.iter().find(|p| {
        let stripped = p.name.split(" (").next().unwrap_or(p.name).trim();
        p.slug.eq_ignore_ascii_case(query)
            || p.name.eq_ignore_ascii_case(query)
            || stripped.eq_ignore_ascii_case(query)
    }) {
        return Some(found.clone());
    }
    if query.eq_ignore_ascii_case("Psycho Dissonance + Sub Lock")
        || query.eq_ignore_ascii_case("Psycho Dissonance + Sub Lock (Chord Grit & Clean Bass)")
    {
        return presets
            .into_iter()
            .find(|p| p.slug == "07_psycho_dissonance_sublock");
    }
    if query.eq_ignore_ascii_case("Inharmonic Glass Bell")
        || query.eq_ignore_ascii_case("Inharmonic Glass Bell (Stretched Overtones)")
    {
        return presets
            .into_iter()
            .find(|p| p.slug == "02_inharmonic_glass_bell");
    }
    let normalized = query.to_ascii_lowercase().replace('-', "_");
    let alias_slug = match normalized.as_str() {
        "unedited" | "01" => Some("01_unedited_rebuild"),
        "glass_bell" | "02" => Some("02_inharmonic_glass_bell"),
        "squeeze_warmth" | "03" => Some("03_per_layer_squeeze_warmth"),
        "fracture" | "04" => Some("04_digital_fracture"),
        "body_only" | "05" => Some("05_body_only"),
        "dust_only" | "06" => Some("06_dust_only"),
        "hits_only" | "transients_only" | "06b" => Some("06b_hits_only"),
        "chord_sublock" | "07_chord_sublock" | "sublock" | "07" => {
            Some("07_psycho_dissonance_sublock")
        }
        "extreme_glass" | "08" => Some("08_extreme_glass_fracture"),
        "lofi" | "lofi_cassette" | "cassette" | "09" => Some("09_dusty_lofi_cassette"),
        "clean_sub" | "10" => Some("10_clean_sub_phone_bass"),
        "shimmer_polish" | "11" => Some("11_shimmer_chord_polish"),
        "sp404" | "vinyl_glue" | "12" => Some("12_sp404_vinyl_glue"),
        "vhs_wobble" | "vhs" | "13" => Some("13_vhs_wobble_pad"),
        "glacial_drone" | "ambient_drone" | "14" => Some("14_glacial_ambient_drone"),
        "mpc12" | "mpc12_crunch" | "15" => Some("15_mpc12_crunch"),
        "industrial" | "industrial_punch" | "techno_punch" | "16" => {
            Some("16_industrial_techno_punch")
        }
        _ => None,
    };
    if let Some(target) = alias_slug {
        return presets.into_iter().find(|p| p.slug == target);
    }
    presets.into_iter().find(|p| {
        let slug_lower = p.slug.to_ascii_lowercase();
        slug_lower == normalized
            || slug_lower
                .split_once('_')
                .map(|(_, tail)| tail == normalized)
                .unwrap_or(false)
    })
}

/// Curated 1-click Phase 4 cross-sound Chimera recipe combining grafting and sculpting settings.
#[derive(Clone, Debug)]
pub struct ChimeraRecipeSpec {
    /// Machine-readable recipe identifier slug.
    pub slug: &'static str,
    /// Human-readable display title.
    pub name: &'static str,
    /// Plain-English description of the cross-sound blend.
    pub description: &'static str,
    /// Recommended built-in Host demo URI for trying this recipe.
    pub recommended_host_demo: &'static str,
    /// Recommended built-in Donor demo URI for trying this recipe.
    pub recommended_donor_demo: &'static str,
    /// Phase 4 chimera grafting controls.
    pub chimera: ChimeraParams,
    /// Paired Phase 1-3 sculpting settings.
    pub params: SculptParams,
}

/// Returns all 7 built-in curated Chimera recipes.
pub fn builtin_chimera_recipes() -> Vec<ChimeraRecipeSpec> {
    let mut recipes = vec![
        ChimeraRecipeSpec {
            slug: "body_x_drum_hits",
            name: "Body × Drum Hits",
            description: "Keeps Host sustained chords while grafting Donor drum hits, air dust, and subtle ducking.",
            recommended_host_demo: "demo:corner2_polyphonic",
            recommended_donor_demo: "demo:corner1_percussive",
            chimera: ChimeraParams {
                alignment: AlignmentMode::LoopDonor,
                body_from_donor: 0.0,
                drift_from_donor: 0.15,
                transients_from_donor: 1.0,
                dust_from_donor: 0.35,
                extreme_physics: false,
            },
            params: SculptParams {
                nonlinear: NonlinearParams {
                    transient_duck_tonal: 0.45,
                    transient_nonlinear: 0.0,
                    ..NonlinearParams::default()
                },
                ..SculptParams::default()
            },
        },
        ChimeraRecipeSpec {
            slug: "sub_x_creature_drift",
            name: "Sub × Creature Drift",
            description: "Grafts Donor living pitch drift and texture dust onto Host while locking <100 Hz sub solid.",
            recommended_host_demo: "demo:corner4_subbass",
            recommended_donor_demo: "demo:corner3_microtexture",
            chimera: ChimeraParams {
                alignment: AlignmentMode::LoopDonor,
                body_from_donor: 0.15,
                drift_from_donor: 0.85,
                transients_from_donor: 0.25,
                dust_from_donor: 0.65,
                extreme_physics: false,
            },
            params: SculptParams {
                macros: MacroControls {
                    sub_lock: 1.0,
                    ..MacroControls::default()
                },
                psycho: PsychoParams {
                    sub_clean_cutoff_hz: 100.0,
                    sub_clean_strength: 1.0,
                    ..PsychoParams::default()
                },
                ..SculptParams::default()
            },
        },
        ChimeraRecipeSpec {
            slug: "vocal_formant_ghost",
            name: "Vocal Formant Ghost",
            description: "Shapes Host chords through Donor's vowel-like tone curve (formant resonance) with airy top lift and shimmering dust.",
            recommended_host_demo: "demo:corner2_polyphonic",
            recommended_donor_demo: "demo:corner3_microtexture",
            chimera: ChimeraParams {
                alignment: AlignmentMode::StretchDonorToHost,
                body_from_donor: 0.75,
                drift_from_donor: 0.45,
                transients_from_donor: 0.10,
                dust_from_donor: 0.45,
                extreme_physics: false,
            },
            params: SculptParams {
                macros: MacroControls {
                    tone_body_tilt: 0.20,
                    ..MacroControls::default()
                },
                nonlinear: NonlinearParams {
                    tonal_excite_dust: 0.35,
                    ..NonlinearParams::default()
                },
                ..SculptParams::default()
            },
        },
        ChimeraRecipeSpec {
            slug: "metallic_impact_swap",
            name: "Metallic Impact Swap",
            description: "Combines Donor percussive strikes with stretched glass-bell body resonance.",
            recommended_host_demo: "demo:corner2_polyphonic",
            recommended_donor_demo: "demo:corner1_percussive",
            chimera: ChimeraParams {
                alignment: AlignmentMode::LoopDonor,
                body_from_donor: 0.35,
                drift_from_donor: 0.20,
                transients_from_donor: 0.90,
                dust_from_donor: 0.20,
                extreme_physics: false,
            },
            params: SculptParams {
                macros: MacroControls {
                    dispersion_stretch: 1.85,
                    ..MacroControls::default()
                },
                nonlinear: NonlinearParams {
                    warmth_drive: 0.60,
                    transient_nonlinear: 0.0,
                    ..NonlinearParams::default()
                },
                ..SculptParams::default()
            },
        },
        ChimeraRecipeSpec {
            slug: "hyperpop_glitch_fusion",
            name: "Hyperpop Glitch Fusion",
            description: "Bold cross-sound mashup with digital grid stepping, squeeze punch, and saturated drive.",
            recommended_host_demo: "demo:corner1_percussive",
            recommended_donor_demo: "demo:corner3_microtexture",
            chimera: ChimeraParams {
                alignment: AlignmentMode::StretchDonorToHost,
                body_from_donor: 0.65,
                drift_from_donor: 0.70,
                transients_from_donor: 0.85,
                dust_from_donor: 0.75,
                extreme_physics: false,
            },
            params: SculptParams {
                nonlinear: NonlinearParams {
                    squeeze_amount: 0.60,
                    squeeze_ratio: 6.0,
                    warmth_drive: 1.80,
                    warmth_asymmetry: 0.40,
                    fracture_steps: 0.55,
                    transient_duck_tonal: 0.35,
                    ..NonlinearParams::default()
                },
                ..SculptParams::default()
            },
        },
        ChimeraRecipeSpec {
            slug: "808_punch_graft",
            name: "808 Punch Graft",
            description: "Anchors Host sub-bass with <100 Hz lock while grafting Donor kick/snare transients and punchy warmth.",
            recommended_host_demo: "demo:corner4_subbass",
            recommended_donor_demo: "demo:corner1_percussive",
            chimera: ChimeraParams {
                alignment: AlignmentMode::LoopDonor,
                body_from_donor: 0.0,
                drift_from_donor: 0.10,
                transients_from_donor: 1.0,
                dust_from_donor: 0.25,
                extreme_physics: false,
            },
            params: SculptParams {
                macros: MacroControls {
                    sub_lock: 1.0,
                    ..MacroControls::default()
                },
                nonlinear: NonlinearParams {
                    warmth_drive: 0.55,
                    transient_duck_tonal: 0.35,
                    transient_nonlinear: 0.0,
                    ..NonlinearParams::default()
                },
                psycho: PsychoParams {
                    sub_clean_cutoff_hz: 100.0,
                    sub_clean_strength: 1.0,
                    missing_fundamental: 0.45,
                    ..PsychoParams::default()
                },
                output_gain_db: -2.5,
                ..SculptParams::default()
            },
        },
        ChimeraRecipeSpec {
            slug: "formant_choir_doubler",
            name: "Formant Choir Doubler",
            description: "Thickens Host chords with Donor's vowel-like tone shape (formant), smooth chord harmony (consonance), and lush micro-drift.",
            recommended_host_demo: "demo:corner2_polyphonic",
            recommended_donor_demo: "demo:corner3_microtexture",
            chimera: ChimeraParams {
                alignment: AlignmentMode::StretchDonorToHost,
                body_from_donor: 0.45,
                drift_from_donor: 0.65,
                transients_from_donor: 0.0,
                dust_from_donor: 0.35,
                extreme_physics: false,
            },
            params: SculptParams {
                macros: MacroControls {
                    micro_drift_scale: 1.35,
                    blend_clash: -0.25,
                    ..MacroControls::default()
                },
                nonlinear: NonlinearParams {
                    warmth_drive: 0.40,
                    ..NonlinearParams::default()
                },
                psycho: PsychoParams {
                    dissonance_gravity: -0.25,
                    ..PsychoParams::default()
                },
                output_gain_db: -1.5,
                ..SculptParams::default()
            },
        },
    ];
    for r in &mut recipes {
        r.params.base_sub_lock = r.params.psycho.sub_clean_strength;
        r.params.base_dissonance = r.params.psycho.dissonance_gravity;
    }
    recipes
}

/// Resolves a built-in Chimera recipe by slug or display name.
pub fn find_chimera_recipe(slug_or_name: &str) -> Option<ChimeraRecipeSpec> {
    let query = slug_or_name.trim();
    if query.is_empty() {
        return None;
    }
    let recipes = builtin_chimera_recipes();
    if let Some(found) = recipes.iter().find(|r| {
        let stripped = r.name.split(" (").next().unwrap_or(r.name).trim();
        r.slug.eq_ignore_ascii_case(query)
            || r.name.eq_ignore_ascii_case(query)
            || stripped.eq_ignore_ascii_case(query)
    }) {
        return Some(found.clone());
    }
    let normalized = query.to_ascii_lowercase().replace('-', "_");
    recipes
        .into_iter()
        .find(|r| r.slug.to_ascii_lowercase() == normalized)
}

/// Default unified sculpting operator chaining Phase 1 macros, Phase 3 psychoacoustics, and Phase 2 nonlinearities.
#[derive(Clone, Debug, Default)]
pub struct UnifiedAnatomyOperator;

impl UnifiedAnatomyOperator {
    /// Creates a new `UnifiedAnatomyOperator`.
    pub fn new() -> Self {
        Self
    }
}

impl AnatomyOperator for UnifiedAnatomyOperator {
    fn apply(&self, anatomy: &SoundAnatomy, params: &SculptParams) -> SoundAnatomy {
        if params == &SculptParams::default() {
            return anatomy.clone();
        }

        let effective_sub_clean = params.effective_sub_lock();
        let effective_diss = params.effective_dissonance_gravity();

        let step1 = crate::macro_lenses::apply_phase1_macros(
            anatomy,
            &params.macros,
            params.psycho.sub_clean_cutoff_hz,
            effective_sub_clean,
            params.extreme_physics,
        );

        let mut effective_psycho = params.psycho.clone();
        effective_psycho.sub_clean_strength = effective_sub_clean;
        effective_psycho.dissonance_gravity = effective_diss;

        let step2 = crate::psychoacoustics::apply_psychoacoustics(
            &step1,
            &effective_psycho,
            params.extreme_physics,
        );

        let dust_muted = params.macros.dust_mix <= 1e-12;
        crate::nonlinear_chamber::apply_nonlinear_chamber_full(
            &step2,
            &params.nonlinear,
            dust_muted,
            params.psycho.sub_clean_cutoff_hz,
            effective_sub_clean,
            params.macros.time_stretch,
            params.extreme_physics,
        )
    }
}

/// Escapes a Rust string into an RFC 8259 JSON string body (without surrounding quotes).
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0C' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

fn parse_hex4(chars: &mut std::str::Chars<'_>) -> Result<u16, SculptError> {
    let mut val = 0u16;
    for _ in 0..4 {
        let ch = chars
            .next()
            .ok_or_else(|| SculptError::InvalidParameter("Truncated \\uXXXX escape".into()))?;
        let digit = ch.to_digit(16).ok_or_else(|| {
            SculptError::InvalidParameter(format!("Invalid hex digit '{ch}' in \\uXXXX escape"))
        })? as u16;
        val = (val << 4) | digit;
    }
    Ok(val)
}

/// Unescapes an RFC 8259 JSON string body (without surrounding quotes).
pub fn json_unescape(s: &str) -> Result<String, SculptError> {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if (ch as u32) < 0x20 {
            return Err(SculptError::InvalidParameter(format!(
                "Unescaped control character U+{:04X} in JSON string",
                ch as u32
            )));
        }
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let esc = chars.next().ok_or_else(|| {
            SculptError::InvalidParameter("Trailing backslash in JSON string".into())
        })?;
        match esc {
            '"' => out.push('"'),
            '\\' => out.push('\\'),
            '/' => out.push('/'),
            'b' => out.push('\x08'),
            'f' => out.push('\x0C'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'u' => {
                let code = parse_hex4(&mut chars)?;
                if (0xD800..=0xDBFF).contains(&code) {
                    let slash = chars.next();
                    let u_ch = chars.next();
                    if slash != Some('\\') || u_ch != Some('u') {
                        return Err(SculptError::InvalidParameter(
                            "High UTF-16 surrogate missing low surrogate".into(),
                        ));
                    }
                    let low = parse_hex4(&mut chars)?;
                    if !(0xDC00..=0xDFFF).contains(&low) {
                        return Err(SculptError::InvalidParameter(format!(
                            "Invalid low UTF-16 surrogate 0x{low:04X}"
                        )));
                    }
                    let combined =
                        0x10000 + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                    let decoded = char::from_u32(combined).ok_or_else(|| {
                        SculptError::InvalidParameter("Invalid Unicode scalar value".into())
                    })?;
                    out.push(decoded);
                } else if (0xDC00..=0xDFFF).contains(&code) {
                    return Err(SculptError::InvalidParameter(format!(
                        "Unexpected lone low UTF-16 surrogate 0x{code:04X}"
                    )));
                } else {
                    let decoded = char::from_u32(code as u32).ok_or_else(|| {
                        SculptError::InvalidParameter("Invalid Unicode scalar value".into())
                    })?;
                    out.push(decoded);
                }
            }
            other => {
                return Err(SculptError::InvalidParameter(format!(
                    "Invalid JSON escape sequence '\\{other}'"
                )));
            }
        }
    }
    Ok(out)
}

#[derive(Clone, Debug)]
enum PatchJson {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr,
    Obj(BTreeMap<String, PatchJson>),
}

struct PatchJsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> PatchJsonParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_root(mut self) -> Result<PatchJson, SculptError> {
        let val = self.parse_value()?;
        self.skip_ws();
        if self.pos != self.bytes.len() {
            return Err(SculptError::InvalidParameter(
                "Trailing characters after JSON object".into(),
            ));
        }
        Ok(val)
    }

    fn parse_value(&mut self) -> Result<PatchJson, SculptError> {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_obj(),
            Some(b'[') => self.parse_arr(),
            Some(b'"') => self.parse_str().map(PatchJson::Str),
            Some(b't') => self.expect_lit(b"true", PatchJson::Bool(true)),
            Some(b'f') => self.expect_lit(b"false", PatchJson::Bool(false)),
            Some(b'n') => self.expect_lit(b"null", PatchJson::Null),
            Some(b'-') | Some(b'0'..=b'9') => self.parse_num(),
            _ => Err(SculptError::InvalidParameter(format!(
                "Invalid JSON token at byte {}",
                self.pos
            ))),
        }
    }

    fn expect_lit(&mut self, lit: &[u8], val: PatchJson) -> Result<PatchJson, SculptError> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err(SculptError::InvalidParameter(format!(
                "Invalid JSON literal at byte {}",
                self.pos
            )))
        }
    }

    fn parse_str(&mut self) -> Result<String, SculptError> {
        if self.peek() != Some(b'"') {
            return Err(SculptError::InvalidParameter("Expected '\"'".into()));
        }
        self.pos += 1;
        let start = self.pos;
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'\\' => {
                    self.pos += 2;
                }
                b'"' => {
                    let raw = std::str::from_utf8(&self.bytes[start..self.pos])
                        .map_err(|e| SculptError::InvalidParameter(e.to_string()))?;
                    self.pos += 1;
                    return json_unescape(raw);
                }
                _ => {
                    self.pos += 1;
                }
            }
        }
        Err(SculptError::InvalidParameter(
            "Unterminated JSON string".into(),
        ))
    }

    fn parse_num(&mut self) -> Result<PatchJson, SculptError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-') {
                self.pos += 1;
            } else {
                break;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|e| SculptError::InvalidParameter(e.to_string()))?;
        let num = s
            .parse::<f64>()
            .map_err(|_| SculptError::InvalidParameter(format!("Invalid JSON number '{s}'")))?;
        if !num.is_finite() {
            return Err(SculptError::InvalidParameter(format!(
                "Non-finite JSON number '{s}'"
            )));
        }
        Ok(PatchJson::Num(num))
    }

    fn parse_arr(&mut self) -> Result<PatchJson, SculptError> {
        self.pos += 1;
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(PatchJson::Arr);
        }
        loop {
            let _ = self.parse_value()?;
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(PatchJson::Arr);
                }
                _ => {
                    return Err(SculptError::InvalidParameter(format!(
                        "Expected ',' or ']' in JSON array at byte {}",
                        self.pos
                    )));
                }
            }
        }
    }

    fn parse_obj(&mut self) -> Result<PatchJson, SculptError> {
        self.pos += 1;
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(PatchJson::Obj(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_str()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(SculptError::InvalidParameter(format!(
                    "Expected ':' after key '{key}' at byte {}",
                    self.pos
                )));
            }
            self.pos += 1;
            let val = self.parse_value()?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(PatchJson::Obj(map));
                }
                _ => {
                    return Err(SculptError::InvalidParameter(format!(
                        "Expected ',' or '}}' in JSON object at byte {}",
                        self.pos
                    )));
                }
            }
        }
    }
}

const ROOT_READONLY_KEYS: &[&str] = &[
    "aliases",
    "kind",
    "slug",
    "name",
    "description",
    "extreme_physics",
    "non_default_params",
    "cli_flags",
    "equivalent_command",
    "tool_version",
    "input_path",
    "host_path",
    "donor_path",
    "output_path",
    "mutation_seed",
    "render_ms",
    "sample_rate",
    "channels",
    "total_samples",
    "duration_sec",
    "rms",
    "peak",
    "rms_dbfs",
    "peak_dbfs",
    "pre_ceiling_peak_dbfs",
    "crest_factor_db",
    "ceiling_samples",
    "limited_samples",
    "over_0dbfs_samples",
    "layer_energies",
    "layer_percentages",
    "per_channel",
    "warnings",
    "recommended_host_demo",
    "recommended_donor_demo",
    "clipped_samples",
    "quantized_peak_dbfs",
    "quantized_rms_dbfs",
    "effective_bit_depth",
    "parseval_layer_energies",
    "parseval_layer_percentages",
    "energy_estimator",
    "stems",
    "out_dir",
    "count",
    "failed_count",
    "errors",
    "renders",
    "items",
];

const ROOT_WRAPPED_KEYS: &[&str] = &[
    "schema_version",
    "mode",
    "preset",
    "recipe",
    "bit_depth",
    "layer_mask",
    "bypassed",
    "params",
    "chimera",
];

const ROOT_BARE_KEYS: &[&str] = &[
    "schema_version",
    "mode",
    "preset",
    "recipe",
    "bit_depth",
    "layer_mask",
    "bypassed",
    "params",
    "chimera",
    "extreme_physics",
    "output_gain_db",
    "bypass_ceiling",
    "macros",
    "nonlinear",
    "psycho",
];

/// Top-level JSON keys belonging to a bare `SculptParams` object.
pub const SCULPT_TOP_KEYS: &[&str] = PARAMS_KEYS;

const PARAMS_KEYS: &[&str] = &[
    "extreme_physics",
    "output_gain_db",
    "bypass_ceiling",
    "macros",
    "nonlinear",
    "psycho",
];

const MACROS_KEYS: &[&str] = &[
    "pitch_shift_erb",
    "pitch_shift_semitones",
    "dispersion_stretch",
    "time_stretch",
    "tone_body_tilt",
    "micro_drift_scale",
    "hit_punch",
    "tonal_mix",
    "dust_mix",
    "sub_lock",
    "blend_clash",
];

const NONLINEAR_KEYS: &[&str] = &[
    "squeeze_amount",
    "squeeze_ratio",
    "warmth_drive",
    "warmth_asymmetry",
    "fracture_steps",
    "transient_duck_tonal",
    "tonal_excite_dust",
    "tonal_nonlinear",
    "transient_nonlinear",
    "dust_nonlinear",
    "duck_dust",
    "duck_release_ms",
    "preserve_transient_crest",
    "body_squeeze",
    "hits_squeeze",
    "dust_squeeze",
    "body_warmth",
    "hits_warmth",
    "dust_warmth",
];

const PSYCHO_KEYS: &[&str] = &[
    "dissonance_gravity",
    "roughness_boost",
    "sub_clean_cutoff_hz",
    "sub_clean_strength",
    "missing_fundamental",
    "sub_mono_fold",
];

const CHIMERA_KEYS: &[&str] = &[
    "alignment",
    "body_from_donor",
    "drift_from_donor",
    "transients_from_donor",
    "dust_from_donor",
    "extreme_physics",
];

const LAYER_MASK_KEYS: &[&str] = &["tonal", "transients", "dust"];
const BYPASSED_KEYS: &[&str] = &["macros", "nonlinear", "psycho", "chimera", "output"];

fn levenshtein_distance(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let n = b_chars.len();
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];
    for (i, &ac) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in b_chars.iter().enumerate() {
            let cost = usize::from(ac != bc);
            curr[j + 1] = (curr[j] + 1).min(prev[j + 1] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
}

fn closest_key_hint(key: &str, candidates: &[&str]) -> Option<String> {
    let q = key.to_ascii_lowercase();
    let mut best: Option<(&str, usize)> = None;
    for &cand in candidates {
        let d = levenshtein_distance(&q, cand);
        if best.map(|(_, bd)| d < bd).unwrap_or(true) {
            best = Some((cand, d));
        }
    }
    let max_dist = (q.len() / 2 + 1).clamp(2, 5);
    best.and_then(|(cand, d)| (d <= max_dist).then(|| cand.to_string()))
}

fn validate_object_keys(
    map: &BTreeMap<String, PatchJson>,
    allowed: &[&str],
    context: &str,
    check_nested: bool,
) -> Result<(), SculptError> {
    for key in map.keys() {
        if allowed.contains(&key.as_str()) {
            continue;
        }
        if check_nested {
            let nested_groups: [(&str, &[&str]); 4] = [
                ("macros", MACROS_KEYS),
                ("nonlinear", NONLINEAR_KEYS),
                ("psycho", PSYCHO_KEYS),
                ("chimera", CHIMERA_KEYS),
            ];
            for (section, keys) in nested_groups {
                if keys.contains(&key.as_str()) {
                    return Err(SculptError::InvalidParameter(format!(
                        "Unknown JSON key '{key}' in {context}; '{key}' must be nested inside '{section}' (did you mean '{section}.{key}'?)"
                    )));
                }
            }
            let nested_qualified: Vec<String> = nested_groups
                .iter()
                .flat_map(|(sec, keys)| keys.iter().map(move |k| format!("{sec}.{k}")))
                .collect();
            let mut all_refs: Vec<&str> = allowed.to_vec();
            for s in &nested_qualified {
                all_refs.push(s.as_str());
            }
            if let Some(hint) = closest_key_hint(key, &all_refs) {
                return Err(SculptError::InvalidParameter(format!(
                    "Unknown JSON key '{key}' in {context} (did you mean '{hint}'?)"
                )));
            }
        } else if let Some(hint) = closest_key_hint(key, allowed) {
            return Err(SculptError::InvalidParameter(format!(
                "Unknown JSON key '{key}' in {context} (did you mean '{hint}'?)"
            )));
        }
        return Err(SculptError::InvalidParameter(format!(
            "Unknown JSON key '{key}' in {context}"
        )));
    }
    Ok(())
}

fn json_merge_f64(
    map: &BTreeMap<String, PatchJson>,
    key: &str,
    out: &mut f64,
    context: &str,
) -> Result<Option<f64>, SculptError> {
    match map.get(key) {
        None => Ok(None),
        Some(PatchJson::Num(v)) if v.is_finite() => {
            *out = *v;
            Ok(Some(*v))
        }
        Some(_) => Err(SculptError::InvalidParameter(format!(
            "JSON field '{context}.{key}' must be a finite number"
        ))),
    }
}

fn json_merge_opt_f64(
    map: &BTreeMap<String, PatchJson>,
    key: &str,
    out: &mut Option<f64>,
    context: &str,
) -> Result<(), SculptError> {
    match map.get(key) {
        None => Ok(()),
        Some(PatchJson::Null) => {
            *out = None;
            Ok(())
        }
        Some(PatchJson::Num(v)) if v.is_finite() => {
            *out = Some(*v);
            Ok(())
        }
        Some(_) => Err(SculptError::InvalidParameter(format!(
            "JSON field '{context}.{key}' must be a finite number or null"
        ))),
    }
}

fn json_merge_bool(
    map: &BTreeMap<String, PatchJson>,
    key: &str,
    out: &mut bool,
    context: &str,
) -> Result<(), SculptError> {
    match map.get(key) {
        None => Ok(()),
        Some(PatchJson::Bool(b)) => {
            *out = *b;
            Ok(())
        }
        Some(_) => Err(SculptError::InvalidParameter(format!(
            "JSON field '{context}.{key}' must be a boolean"
        ))),
    }
}

fn merge_sculpt_obj(
    base: &SculptParams,
    map: &BTreeMap<String, PatchJson>,
    context: &str,
    allowed: &[&str],
    ignore_readonly: bool,
    warnings: &mut Vec<String>,
) -> Result<SculptParams, SculptError> {
    if ignore_readonly {
        let mut all_allowed: Vec<&str> =
            Vec::with_capacity(allowed.len() + ROOT_READONLY_KEYS.len());
        all_allowed.extend_from_slice(allowed);
        all_allowed.extend_from_slice(ROOT_READONLY_KEYS);
        validate_object_keys(map, &all_allowed, context, true)?;
    } else {
        validate_object_keys(map, allowed, context, true)?;
    }
    let mut out = base.clone();

    json_merge_bool(map, "extreme_physics", &mut out.extreme_physics, context)?;
    json_merge_f64(map, "output_gain_db", &mut out.output_gain_db, context)?;
    json_merge_bool(map, "bypass_ceiling", &mut out.bypass_ceiling, context)?;

    let mut sub_lock_opt = None;
    let mut blend_clash_opt = None;
    match map.get("macros") {
        None | Some(PatchJson::Null) => {}
        Some(PatchJson::Obj(m)) => {
            validate_object_keys(m, MACROS_KEYS, "macros", false)?;
            let d = &mut out.macros;
            json_merge_f64(m, "pitch_shift_erb", &mut d.pitch_shift_erb, "macros")?;
            json_merge_f64(
                m,
                "pitch_shift_semitones",
                &mut d.pitch_shift_semitones,
                "macros",
            )?;
            json_merge_f64(m, "dispersion_stretch", &mut d.dispersion_stretch, "macros")?;
            json_merge_f64(m, "time_stretch", &mut d.time_stretch, "macros")?;
            json_merge_f64(m, "tone_body_tilt", &mut d.tone_body_tilt, "macros")?;
            json_merge_f64(m, "micro_drift_scale", &mut d.micro_drift_scale, "macros")?;
            json_merge_f64(m, "hit_punch", &mut d.hit_punch, "macros")?;
            json_merge_f64(m, "tonal_mix", &mut d.tonal_mix, "macros")?;
            json_merge_f64(m, "dust_mix", &mut d.dust_mix, "macros")?;
            sub_lock_opt = json_merge_f64(m, "sub_lock", &mut d.sub_lock, "macros")?;
            blend_clash_opt = json_merge_f64(m, "blend_clash", &mut d.blend_clash, "macros")?;
        }
        Some(_) => {
            return Err(SculptError::InvalidParameter(
                "JSON field 'macros' must be an object".into(),
            ));
        }
    }

    match map.get("nonlinear") {
        None | Some(PatchJson::Null) => {}
        Some(PatchJson::Obj(n)) => {
            validate_object_keys(n, NONLINEAR_KEYS, "nonlinear", false)?;
            let d = &mut out.nonlinear;
            json_merge_f64(n, "squeeze_amount", &mut d.squeeze_amount, "nonlinear")?;
            json_merge_f64(n, "squeeze_ratio", &mut d.squeeze_ratio, "nonlinear")?;
            json_merge_f64(n, "warmth_drive", &mut d.warmth_drive, "nonlinear")?;
            json_merge_f64(n, "warmth_asymmetry", &mut d.warmth_asymmetry, "nonlinear")?;
            json_merge_f64(n, "fracture_steps", &mut d.fracture_steps, "nonlinear")?;
            json_merge_f64(
                n,
                "transient_duck_tonal",
                &mut d.transient_duck_tonal,
                "nonlinear",
            )?;
            json_merge_f64(
                n,
                "tonal_excite_dust",
                &mut d.tonal_excite_dust,
                "nonlinear",
            )?;
            json_merge_f64(n, "tonal_nonlinear", &mut d.tonal_nonlinear, "nonlinear")?;
            json_merge_f64(
                n,
                "transient_nonlinear",
                &mut d.transient_nonlinear,
                "nonlinear",
            )?;
            json_merge_f64(n, "dust_nonlinear", &mut d.dust_nonlinear, "nonlinear")?;
            json_merge_f64(n, "duck_dust", &mut d.duck_dust, "nonlinear")?;
            json_merge_f64(n, "duck_release_ms", &mut d.duck_release_ms, "nonlinear")?;
            json_merge_bool(
                n,
                "preserve_transient_crest",
                &mut d.preserve_transient_crest,
                "nonlinear",
            )?;
            json_merge_opt_f64(n, "body_squeeze", &mut d.body_squeeze, "nonlinear")?;
            json_merge_opt_f64(n, "hits_squeeze", &mut d.hits_squeeze, "nonlinear")?;
            json_merge_opt_f64(n, "dust_squeeze", &mut d.dust_squeeze, "nonlinear")?;
            json_merge_opt_f64(n, "body_warmth", &mut d.body_warmth, "nonlinear")?;
            json_merge_opt_f64(n, "hits_warmth", &mut d.hits_warmth, "nonlinear")?;
            json_merge_opt_f64(n, "dust_warmth", &mut d.dust_warmth, "nonlinear")?;
        }
        Some(_) => {
            return Err(SculptError::InvalidParameter(
                "JSON field 'nonlinear' must be an object".into(),
            ));
        }
    }

    let mut sub_clean_opt = None;
    let mut dissonance_opt = None;
    match map.get("psycho") {
        None | Some(PatchJson::Null) => {}
        Some(PatchJson::Obj(p)) => {
            validate_object_keys(p, PSYCHO_KEYS, "psycho", false)?;
            let d = &mut out.psycho;
            dissonance_opt =
                json_merge_f64(p, "dissonance_gravity", &mut d.dissonance_gravity, "psycho")?;
            json_merge_f64(p, "roughness_boost", &mut d.roughness_boost, "psycho")?;
            json_merge_f64(
                p,
                "sub_clean_cutoff_hz",
                &mut d.sub_clean_cutoff_hz,
                "psycho",
            )?;
            sub_clean_opt =
                json_merge_f64(p, "sub_clean_strength", &mut d.sub_clean_strength, "psycho")?;
            json_merge_f64(
                p,
                "missing_fundamental",
                &mut d.missing_fundamental,
                "psycho",
            )?;
            json_merge_bool(p, "sub_mono_fold", &mut d.sub_mono_fold, "psycho")?;
        }
        Some(_) => {
            return Err(SculptError::InvalidParameter(
                "JSON field 'psycho' must be an object".into(),
            ));
        }
    }

    match (sub_lock_opt, sub_clean_opt) {
        (Some(l), Some(s)) => {
            let l_changed = (l - base.macros.sub_lock).abs() > 1e-12;
            let s_changed = (s - base.psycho.sub_clean_strength).abs() > 1e-12;
            let chosen = if l_changed && !s_changed {
                l
            } else if s_changed && !l_changed {
                s
            } else {
                // When both changed or neither changed, canonical psycho.* wins / matches base.
                if l_changed && s_changed && (l - s).abs() > 1e-6 {
                    warnings.push(format!(
                        "JSON patch has differing psycho.sub_clean_strength ({s}) and legacy mirror macros.sub_lock ({l}); using canonical psycho.sub_clean_strength (omit macros.sub_lock or set both equal)"
                    ));
                }
                s
            };
            out.macros.sub_lock = chosen;
            out.psycho.sub_clean_strength = chosen;
        }
        (Some(l), None) => {
            out.macros.sub_lock = l;
            out.psycho.sub_clean_strength = l;
        }
        (None, Some(s)) => {
            out.macros.sub_lock = s;
            out.psycho.sub_clean_strength = s;
        }
        (None, None) => {}
    }

    match (blend_clash_opt, dissonance_opt) {
        (Some(b), Some(d)) => {
            let b_changed = (b - base.macros.blend_clash).abs() > 1e-12;
            let d_changed = (d - base.psycho.dissonance_gravity).abs() > 1e-12;
            let chosen = if b_changed && !d_changed {
                b
            } else if d_changed && !b_changed {
                d
            } else {
                // When both changed or neither changed, canonical psycho.* wins / matches base.
                if b_changed && d_changed && (b - d).abs() > 1e-6 {
                    warnings.push(format!(
                        "JSON patch has differing psycho.dissonance_gravity ({d}) and legacy mirror macros.blend_clash ({b}); using canonical psycho.dissonance_gravity (omit macros.blend_clash or set both equal)"
                    ));
                }
                d
            };
            out.psycho.dissonance_gravity = chosen;
            out.macros.blend_clash = chosen;
        }
        (Some(b), None) => {
            out.psycho.dissonance_gravity = b;
            out.macros.blend_clash = b;
        }
        (None, Some(d)) => {
            out.psycho.dissonance_gravity = d;
            out.macros.blend_clash = d;
        }
        (None, None) => {}
    }

    Ok(out)
}

fn merge_chimera_obj(
    base: Option<&ChimeraParams>,
    map: &BTreeMap<String, PatchJson>,
    extreme_fallback: bool,
) -> Result<ChimeraParams, SculptError> {
    validate_object_keys(map, CHIMERA_KEYS, "chimera", false)?;
    let mut out = match base {
        Some(b) => b.clone(),
        None => ChimeraParams {
            extreme_physics: extreme_fallback,
            ..ChimeraParams::default()
        },
    };
    if let Some(val) = map.get("alignment") {
        let align = match val {
            PatchJson::Str(s) => s,
            _ => {
                return Err(SculptError::InvalidParameter(
                    "JSON field 'chimera.alignment' must be a string".into(),
                ));
            }
        };
        out.alignment = match align.to_ascii_lowercase().as_str() {
            "loop" | "loopdonor" | "loop_donor" => AlignmentMode::LoopDonor,
            "stretch" | "stretchdonortohost" | "stretch_donor_to_host" => {
                AlignmentMode::StretchDonorToHost
            }
            "trim" | "trimorpadtohost" | "trim_or_pad_to_host" => AlignmentMode::TrimOrPadToHost,
            other => {
                return Err(SculptError::InvalidParameter(format!(
                    "Invalid chimera.alignment '{other}' (expected loop, stretch, or trim)"
                )));
            }
        };
    }
    json_merge_f64(map, "body_from_donor", &mut out.body_from_donor, "chimera")?;
    json_merge_f64(
        map,
        "drift_from_donor",
        &mut out.drift_from_donor,
        "chimera",
    )?;
    json_merge_f64(
        map,
        "transients_from_donor",
        &mut out.transients_from_donor,
        "chimera",
    )?;
    json_merge_f64(map, "dust_from_donor", &mut out.dust_from_donor, "chimera")?;
    json_merge_bool(map, "extreme_physics", &mut out.extreme_physics, "chimera")?;
    Ok(out)
}

fn validate_optional_metadata(root_map: &BTreeMap<String, PatchJson>) -> Result<(), SculptError> {
    if let Some(val) = root_map.get("layer_mask") {
        match val {
            PatchJson::Null => {}
            PatchJson::Obj(lm) => {
                validate_object_keys(lm, LAYER_MASK_KEYS, "layer_mask", false)?;
                for k in LAYER_MASK_KEYS {
                    if let Some(v) = lm.get(*k) {
                        if !matches!(v, PatchJson::Bool(_)) {
                            return Err(SculptError::InvalidParameter(format!(
                                "JSON field 'layer_mask.{k}' must be a boolean"
                            )));
                        }
                    }
                }
            }
            _ => {
                return Err(SculptError::InvalidParameter(
                    "JSON patch 'layer_mask' field must be an object or null".into(),
                ));
            }
        }
    }
    if let Some(val) = root_map.get("bypassed") {
        match val {
            PatchJson::Null => {}
            PatchJson::Obj(bp) => {
                validate_object_keys(bp, BYPASSED_KEYS, "bypassed", false)?;
                for k in BYPASSED_KEYS {
                    if let Some(v) = bp.get(*k) {
                        if !matches!(v, PatchJson::Bool(_)) {
                            return Err(SculptError::InvalidParameter(format!(
                                "JSON field 'bypassed.{k}' must be a boolean"
                            )));
                        }
                    }
                }
            }
            _ => {
                return Err(SculptError::InvalidParameter(
                    "JSON patch 'bypassed' field must be an object or null".into(),
                ));
            }
        }
    }
    Ok(())
}

fn parse_bypassed_flags(
    root_map: &BTreeMap<String, PatchJson>,
) -> Result<(bool, bool, bool, bool, bool), SculptError> {
    let mut macros_bp = false;
    let mut nonlinear_bp = false;
    let mut psycho_bp = false;
    let mut chimera_bp = false;
    let mut output_bp = false;
    if let Some(PatchJson::Obj(bp)) = root_map.get("bypassed") {
        json_merge_bool(bp, "macros", &mut macros_bp, "bypassed")?;
        json_merge_bool(bp, "nonlinear", &mut nonlinear_bp, "bypassed")?;
        json_merge_bool(bp, "psycho", &mut psycho_bp, "bypassed")?;
        json_merge_bool(bp, "chimera", &mut chimera_bp, "bypassed")?;
        json_merge_bool(bp, "output", &mut output_bp, "bypassed")?;
    }
    Ok((macros_bp, nonlinear_bp, psycho_bp, chimera_bp, output_bp))
}

/// Merges a wrapped or bare JSON patch onto `base` (and optional `base_chimera`), preserving
/// unspecified base fields, synchronizing unified sub-lock/dissonance fields, applying `"bypassed"`
/// chamber resets, resolving `"preset"`/`"recipe"` base names, rejecting unknown keys, and returning
/// any mirror/canonical conflict warnings.
pub fn merge_sculpt_patch_json_with_warnings(
    base: &SculptParams,
    base_chimera: Option<&ChimeraParams>,
    json: &str,
) -> Result<(SculptParams, Option<ChimeraParams>, Vec<String>), SculptError> {
    let root = PatchJsonParser::new(json).parse_root()?;
    let PatchJson::Obj(root_map) = root else {
        return Err(SculptError::InvalidParameter(
            "JSON patch root must be an object".into(),
        ));
    };

    validate_optional_metadata(&root_map)?;
    let (bp_macros, bp_nonlinear, bp_psycho, bp_chimera, bp_output) =
        parse_bypassed_flags(&root_map)?;

    let mut warnings = Vec::new();
    let mut resolved_base = base.clone();
    let mut resolved_chimera_base = base_chimera.cloned();
    if base == &SculptParams::default() {
        let recipe_trimmed = match root_map.get("recipe") {
            Some(PatchJson::Str(s)) => {
                let t = s.trim();
                if !t.is_empty()
                    && !t.eq_ignore_ascii_case("single")
                    && !t.eq_ignore_ascii_case("chimera")
                {
                    Some(t)
                } else {
                    None
                }
            }
            _ => None,
        };
        let preset_trimmed = match root_map.get("preset") {
            Some(PatchJson::Str(s)) => {
                let t = s.trim();
                if !t.is_empty()
                    && !t.eq_ignore_ascii_case("single")
                    && !t.eq_ignore_ascii_case("chimera")
                {
                    Some(t)
                } else {
                    None
                }
            }
            _ => None,
        };

        if let Some(trimmed) = recipe_trimmed {
            if let Some(rec) = find_chimera_recipe(trimmed) {
                resolved_base = rec.params;
                if resolved_chimera_base.is_none() {
                    resolved_chimera_base = Some(rec.chimera);
                }
            } else {
                warnings.push(format!(
                    "Unknown recipe '{trimmed}' in JSON patch; falling back to default base parameters"
                ));
            }
        } else if let Some(trimmed) = preset_trimmed {
            if let Some(spec) = find_preset(trimmed) {
                resolved_base = spec.params;
            } else if let Some(rec) = find_chimera_recipe(trimmed) {
                resolved_base = rec.params;
                if resolved_chimera_base.is_none() {
                    resolved_chimera_base = Some(rec.chimera);
                }
            } else {
                warnings.push(format!(
                    "Unknown preset '{trimmed}' in JSON patch; falling back to default base parameters"
                ));
            }
        }
    }

    let mut params = match root_map.get("params") {
        Some(PatchJson::Obj(p_map)) => {
            let mut root_allowed: Vec<&str> =
                Vec::with_capacity(ROOT_WRAPPED_KEYS.len() + ROOT_READONLY_KEYS.len());
            root_allowed.extend_from_slice(ROOT_WRAPPED_KEYS);
            root_allowed.extend_from_slice(ROOT_READONLY_KEYS);
            validate_object_keys(&root_map, &root_allowed, "root", true)?;
            merge_sculpt_obj(
                &resolved_base,
                p_map,
                "params",
                PARAMS_KEYS,
                false,
                &mut warnings,
            )?
        }
        None | Some(PatchJson::Null) => merge_sculpt_obj(
            &resolved_base,
            &root_map,
            "root",
            ROOT_BARE_KEYS,
            true,
            &mut warnings,
        )?,
        Some(_) => {
            return Err(SculptError::InvalidParameter(
                "JSON patch 'params' field must be an object or null".into(),
            ));
        }
    };

    let mut chimera = match root_map.get("chimera") {
        Some(PatchJson::Obj(c_map)) => Some(merge_chimera_obj(
            resolved_chimera_base.as_ref(),
            c_map,
            params.extreme_physics,
        )?),
        Some(PatchJson::Null) => None,
        None => resolved_chimera_base,
        Some(_) => {
            return Err(SculptError::InvalidParameter(
                "JSON patch 'chimera' field must be an object or null".into(),
            ));
        }
    };

    // Apply Web UI "bypassed" chamber resets (matching `app.js` `collectEffectiveState`).
    if bp_macros {
        let keep_sub_lock = params.macros.sub_lock;
        let keep_blend_clash = params.macros.blend_clash;
        params.macros = MacroControls {
            sub_lock: keep_sub_lock,
            blend_clash: keep_blend_clash,
            ..MacroControls::default()
        };
    }
    if bp_nonlinear {
        params.nonlinear = NonlinearParams::default();
    }
    if bp_psycho {
        params.psycho.dissonance_gravity = 0.0;
        params.psycho.roughness_boost = 0.0;
        params.psycho.missing_fundamental = 0.0;
        params.macros.blend_clash = 0.0;
    }
    if bp_chimera && chimera.is_some() {
        chimera = Some(ChimeraParams {
            extreme_physics: params.extreme_physics,
            ..ChimeraParams::default()
        });
    }
    if bp_output {
        params.output_gain_db = 0.0;
        params.bypass_ceiling = false;
    }

    params.base_sub_lock = params.psycho.sub_clean_strength;
    params.base_dissonance = params.psycho.dissonance_gravity;

    Ok((params, chimera, warnings))
}

/// Merges a wrapped or bare JSON patch onto `base` (and optional `base_chimera`), preserving
/// unspecified base fields, synchronizing unified sub-lock/dissonance fields, applying `"bypassed"`
/// chamber resets, resolving `"preset"`/`"recipe"` base names, and rejecting unknown keys.
pub fn merge_sculpt_patch_json(
    base: &SculptParams,
    base_chimera: Option<&ChimeraParams>,
    json: &str,
) -> Result<(SculptParams, Option<ChimeraParams>), SculptError> {
    let (params, chimera, _) = merge_sculpt_patch_json_with_warnings(base, base_chimera, json)?;
    Ok((params, chimera))
}

/// Parses optional `"mode"` from a JSON patch (`Ok(None)` if absent or `null`).
pub fn parse_patch_mode(json: &str) -> Result<Option<String>, SculptError> {
    let root = PatchJsonParser::new(json).parse_root()?;
    let PatchJson::Obj(root_map) = root else {
        return Err(SculptError::InvalidParameter(
            "JSON patch root must be an object".into(),
        ));
    };
    match root_map.get("mode") {
        None | Some(PatchJson::Null) => Ok(None),
        Some(PatchJson::Str(s)) => Ok(Some(s.clone())),
        Some(_) => Err(SculptError::InvalidParameter(
            "JSON patch 'mode' field must be a string or null".into(),
        )),
    }
}

/// Parses optional `"layer_mask"` from a JSON patch (`Ok(None)` if absent or `null`).
pub fn parse_patch_layer_mask(json: &str) -> Result<Option<LayerMask>, SculptError> {
    let root = PatchJsonParser::new(json).parse_root()?;
    let PatchJson::Obj(root_map) = root else {
        return Err(SculptError::InvalidParameter(
            "JSON patch root must be an object".into(),
        ));
    };
    match root_map.get("layer_mask") {
        None | Some(PatchJson::Null) => Ok(None),
        Some(PatchJson::Obj(lm)) => {
            validate_object_keys(lm, LAYER_MASK_KEYS, "layer_mask", false)?;
            let mut mask = LayerMask::default();
            json_merge_bool(lm, "tonal", &mut mask.tonal, "layer_mask")?;
            json_merge_bool(lm, "transients", &mut mask.transients, "layer_mask")?;
            json_merge_bool(lm, "dust", &mut mask.dust, "layer_mask")?;
            Ok(Some(mask))
        }
        Some(_) => Err(SculptError::InvalidParameter(
            "JSON patch 'layer_mask' field must be an object or null".into(),
        )),
    }
}

#[inline]
fn fmt_opt_f64(v: Option<f64>) -> String {
    match v {
        Some(x) if x.is_finite() => x.to_string(),
        _ => "null".to_string(),
    }
}

/// Formats `SculptParams` as a deterministic JSON object string including all Phase 1–3 fields
/// (including legacy `macros.sub_lock` and `macros.blend_clash` compatibility mirrors).
pub fn format_sculpt_params_json(p: &SculptParams) -> String {
    let m = &p.macros;
    let n = &p.nonlinear;
    let y = &p.psycho;
    let eff_sub = p.effective_sub_lock();
    let eff_clash = p.effective_dissonance_gravity();
    format!(
        "{{\"extreme_physics\":{},\"output_gain_db\":{},\"bypass_ceiling\":{},\"macros\":{{\"pitch_shift_erb\":{},\"pitch_shift_semitones\":{},\"dispersion_stretch\":{},\"time_stretch\":{},\"tone_body_tilt\":{},\"micro_drift_scale\":{},\"hit_punch\":{},\"tonal_mix\":{},\"dust_mix\":{},\"sub_lock\":{},\"blend_clash\":{}}},\"nonlinear\":{{\"squeeze_amount\":{},\"squeeze_ratio\":{},\"warmth_drive\":{},\"warmth_asymmetry\":{},\"fracture_steps\":{},\"transient_duck_tonal\":{},\"tonal_excite_dust\":{},\"tonal_nonlinear\":{},\"transient_nonlinear\":{},\"dust_nonlinear\":{},\"duck_dust\":{},\"duck_release_ms\":{},\"preserve_transient_crest\":{},\"body_squeeze\":{},\"hits_squeeze\":{},\"dust_squeeze\":{},\"body_warmth\":{},\"hits_warmth\":{},\"dust_warmth\":{}}},\"psycho\":{{\"dissonance_gravity\":{},\"roughness_boost\":{},\"sub_clean_cutoff_hz\":{},\"sub_clean_strength\":{},\"missing_fundamental\":{},\"sub_mono_fold\":{}}}}}",
        p.extreme_physics,
        p.output_gain_db,
        p.bypass_ceiling,
        m.pitch_shift_erb,
        m.pitch_shift_semitones,
        m.dispersion_stretch,
        m.time_stretch,
        m.tone_body_tilt,
        m.micro_drift_scale,
        m.hit_punch,
        m.tonal_mix,
        m.dust_mix,
        eff_sub,
        eff_clash,
        n.squeeze_amount,
        n.squeeze_ratio,
        n.warmth_drive,
        n.warmth_asymmetry,
        n.fracture_steps,
        n.transient_duck_tonal,
        n.tonal_excite_dust,
        n.tonal_nonlinear,
        n.transient_nonlinear,
        n.dust_nonlinear,
        n.duck_dust,
        n.duck_release_ms,
        n.preserve_transient_crest,
        fmt_opt_f64(n.body_squeeze),
        fmt_opt_f64(n.hits_squeeze),
        fmt_opt_f64(n.dust_squeeze),
        fmt_opt_f64(n.body_warmth),
        fmt_opt_f64(n.hits_warmth),
        fmt_opt_f64(n.dust_warmth),
        eff_clash,
        y.roughness_boost,
        y.sub_clean_cutoff_hz,
        eff_sub,
        y.missing_fundamental,
        y.sub_mono_fold,
    )
}

/// Formats `SculptParams` as a canonical deterministic JSON object string omitting deprecated
/// `macros.sub_lock` and `macros.blend_clash` mirrors while emitting canonical
/// `psycho.dissonance_gravity` and `psycho.sub_clean_strength`.
pub fn format_canonical_sculpt_params_json(p: &SculptParams) -> String {
    let m = &p.macros;
    let n = &p.nonlinear;
    let y = &p.psycho;
    let eff_sub = p.effective_sub_lock();
    let eff_clash = p.effective_dissonance_gravity();
    format!(
        "{{\"extreme_physics\":{},\"output_gain_db\":{},\"bypass_ceiling\":{},\"macros\":{{\"pitch_shift_erb\":{},\"pitch_shift_semitones\":{},\"dispersion_stretch\":{},\"time_stretch\":{},\"tone_body_tilt\":{},\"micro_drift_scale\":{},\"hit_punch\":{},\"tonal_mix\":{},\"dust_mix\":{}}},\"nonlinear\":{{\"squeeze_amount\":{},\"squeeze_ratio\":{},\"warmth_drive\":{},\"warmth_asymmetry\":{},\"fracture_steps\":{},\"transient_duck_tonal\":{},\"tonal_excite_dust\":{},\"tonal_nonlinear\":{},\"transient_nonlinear\":{},\"dust_nonlinear\":{},\"duck_dust\":{},\"duck_release_ms\":{},\"preserve_transient_crest\":{},\"body_squeeze\":{},\"hits_squeeze\":{},\"dust_squeeze\":{},\"body_warmth\":{},\"hits_warmth\":{},\"dust_warmth\":{}}},\"psycho\":{{\"dissonance_gravity\":{},\"roughness_boost\":{},\"sub_clean_cutoff_hz\":{},\"sub_clean_strength\":{},\"missing_fundamental\":{},\"sub_mono_fold\":{}}}}}",
        p.extreme_physics,
        p.output_gain_db,
        p.bypass_ceiling,
        m.pitch_shift_erb,
        m.pitch_shift_semitones,
        m.dispersion_stretch,
        m.time_stretch,
        m.tone_body_tilt,
        m.micro_drift_scale,
        m.hit_punch,
        m.tonal_mix,
        m.dust_mix,
        n.squeeze_amount,
        n.squeeze_ratio,
        n.warmth_drive,
        n.warmth_asymmetry,
        n.fracture_steps,
        n.transient_duck_tonal,
        n.tonal_excite_dust,
        n.tonal_nonlinear,
        n.transient_nonlinear,
        n.dust_nonlinear,
        n.duck_dust,
        n.duck_release_ms,
        n.preserve_transient_crest,
        fmt_opt_f64(n.body_squeeze),
        fmt_opt_f64(n.hits_squeeze),
        fmt_opt_f64(n.dust_squeeze),
        fmt_opt_f64(n.body_warmth),
        fmt_opt_f64(n.hits_warmth),
        fmt_opt_f64(n.dust_warmth),
        eff_clash,
        y.roughness_boost,
        y.sub_clean_cutoff_hz,
        eff_sub,
        y.missing_fundamental,
        y.sub_mono_fold,
    )
}

/// Formats `ChimeraParams` as a deterministic JSON object string.
pub fn format_chimera_params_json(c: &ChimeraParams) -> String {
    let alignment = match c.alignment {
        AlignmentMode::LoopDonor => "loop",
        AlignmentMode::StretchDonorToHost => "stretch",
        AlignmentMode::TrimOrPadToHost => "trim",
    };
    format!(
        "{{\"alignment\":\"{}\",\"body_from_donor\":{},\"drift_from_donor\":{},\"transients_from_donor\":{},\"dust_from_donor\":{},\"extreme_physics\":{}}}",
        alignment,
        c.body_from_donor,
        c.drift_from_donor,
        c.transients_from_donor,
        c.dust_from_donor,
        c.extreme_physics,
    )
}

/// Parses either a bare `ChimeraParams` JSON object or a wrapped `{"chimera": ...}` patch into `ChimeraParams`.
pub fn parse_chimera_params_json(json: &str) -> Result<ChimeraParams, SculptError> {
    let root = PatchJsonParser::new(json).parse_root()?;
    let PatchJson::Obj(root_map) = root else {
        return Err(SculptError::InvalidParameter(
            "Chimera JSON root must be an object".into(),
        ));
    };
    match root_map.get("chimera") {
        Some(PatchJson::Obj(c_map)) => merge_chimera_obj(None, c_map, false),
        Some(_) => Err(SculptError::InvalidParameter(
            "JSON field 'chimera' must be an object".into(),
        )),
        None => merge_chimera_obj(None, &root_map, false),
    }
}

/// Parses either a wrapped patch `{"params": {...}, "chimera": {...}}` (produced by `--write-patch`
/// and Workbench JSON sidecars) or a bare `SculptParams` JSON object.
pub fn parse_sculpt_patch_json(
    json: &str,
) -> Result<(SculptParams, Option<ChimeraParams>), SculptError> {
    merge_sculpt_patch_json(&SculptParams::default(), None, json)
}

/// Validates a bare `SculptParams` JSON object against `PARAMS_KEYS`, merges it onto `base`,
/// and returns any mirror/canonical conflict warnings.
pub fn validate_and_merge_sculpt_params_json_with_warnings(
    base: &SculptParams,
    json: &str,
) -> Result<(SculptParams, Vec<String>), SculptError> {
    let root = PatchJsonParser::new(json).parse_root()?;
    let PatchJson::Obj(map) = root else {
        return Err(SculptError::InvalidParameter(
            "JSON 'params' field must be an object".into(),
        ));
    };
    let mut warnings = Vec::new();
    let mut out = merge_sculpt_obj(base, &map, "params", PARAMS_KEYS, false, &mut warnings)?;
    out.base_sub_lock = out.psycho.sub_clean_strength;
    out.base_dissonance = out.psycho.dissonance_gravity;
    Ok((out, warnings))
}

/// Validates a bare `SculptParams` JSON object against `PARAMS_KEYS` and merges it onto `base`.
pub fn validate_and_merge_sculpt_params_json(
    base: &SculptParams,
    json: &str,
) -> Result<SculptParams, SculptError> {
    let (out, _) = validate_and_merge_sculpt_params_json_with_warnings(base, json)?;
    Ok(out)
}

/// Validates a bare `ChimeraParams` JSON object against `CHIMERA_KEYS` and merges it onto `base`.
pub fn validate_and_merge_chimera_json(
    base: Option<&ChimeraParams>,
    extreme_fallback: bool,
    json: &str,
) -> Result<ChimeraParams, SculptError> {
    let root = PatchJsonParser::new(json).parse_root()?;
    let PatchJson::Obj(map) = root else {
        return Err(SculptError::InvalidParameter(
            "JSON 'chimera' field must be an object".into(),
        ));
    };
    merge_chimera_obj(base, &map, extreme_fallback)
}

/// Validates top-level keys, optional root `SCULPT_TOP_KEYS` objects/fields, and nested
/// `layer_mask`/`bypassed` objects on an HTTP JSON patch against `ROOT_WRAPPED_KEYS`,
/// `SCULPT_TOP_KEYS`, `ROOT_READONLY_KEYS`, and `extra_allowed` while allowing JSON `null` on
/// optional top-level HTTP keys.
pub fn validate_http_patch_root_keys(
    json: &str,
    extra_allowed: &[&str],
) -> Result<(), SculptError> {
    let root = PatchJsonParser::new(json).parse_root()?;
    let PatchJson::Obj(root_map) = root else {
        return Err(SculptError::InvalidParameter(
            "HTTP JSON body root must be an object".into(),
        ));
    };
    let mut allowed: Vec<&str> = Vec::with_capacity(
        ROOT_WRAPPED_KEYS.len()
            + SCULPT_TOP_KEYS.len()
            + ROOT_READONLY_KEYS.len()
            + extra_allowed.len(),
    );
    allowed.extend_from_slice(ROOT_WRAPPED_KEYS);
    allowed.extend_from_slice(SCULPT_TOP_KEYS);
    allowed.extend_from_slice(ROOT_READONLY_KEYS);
    allowed.extend_from_slice(extra_allowed);
    validate_object_keys(&root_map, &allowed, "root", true)?;
    validate_optional_metadata(&root_map)?;

    let flat_root_map: BTreeMap<String, PatchJson> = root_map
        .iter()
        .filter(|(k, v)| SCULPT_TOP_KEYS.contains(&k.as_str()) && !matches!(v, PatchJson::Null))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if !flat_root_map.is_empty() {
        merge_sculpt_obj(
            &SculptParams::default(),
            &flat_root_map,
            "root",
            PARAMS_KEYS,
            false,
            &mut Vec::new(),
        )?;
    }

    for obj_key in ["params", "chimera"] {
        if let Some(val) = root_map.get(obj_key) {
            if !matches!(val, PatchJson::Null | PatchJson::Obj(_)) {
                return Err(SculptError::InvalidParameter(format!(
                    "JSON field '{obj_key}' must be an object or null"
                )));
            }
        }
    }
    for str_key in ["preset", "recipe", "mode", "filename", "base_name", "label"] {
        if let Some(val) = root_map.get(str_key) {
            if !matches!(val, PatchJson::Null | PatchJson::Str(_)) {
                return Err(SculptError::InvalidParameter(format!(
                    "JSON field '{str_key}' must be a string or null"
                )));
            }
        }
    }
    if let Some(val) = root_map.get("bit_depth") {
        if !matches!(val, PatchJson::Null | PatchJson::Num(_) | PatchJson::Str(_)) {
            return Err(SculptError::InvalidParameter(
                "JSON field 'bit_depth' must be a number, string, or null".into(),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_cover_all_17_required_specs_and_recipes() {
        let presets = builtin_presets();
        assert_eq!(presets.len(), 17);
        for slug in [
            "01_unedited_rebuild",
            "02_inharmonic_glass_bell",
            "03_per_layer_squeeze_warmth",
            "04_digital_fracture",
            "05_body_only",
            "06b_hits_only",
            "06_dust_only",
            "07_psycho_dissonance_sublock",
            "08_extreme_glass_fracture",
            "09_dusty_lofi_cassette",
            "10_clean_sub_phone_bass",
            "11_shimmer_chord_polish",
            "12_sp404_vinyl_glue",
            "13_vhs_wobble_pad",
            "14_glacial_ambient_drone",
            "15_mpc12_crunch",
            "16_industrial_techno_punch",
        ] {
            let spec = find_preset(slug).unwrap_or_else(|| panic!("missing preset {slug}"));
            // Synchronized sub_lock <-> sub_clean_strength & blend_clash <-> dissonance_gravity
            assert_eq!(
                spec.params.macros.sub_lock,
                spec.params.psycho.sub_clean_strength
            );
            assert_eq!(
                spec.params.macros.blend_clash,
                spec.params.psycho.dissonance_gravity
            );
        }
        let p7 = find_preset("07_psycho_dissonance_sublock").unwrap();
        assert_eq!(p7.name, "Chord Smooth/Grit + Sub-Bass Lock");
        assert!((p7.params.macros.blend_clash - 0.75).abs() < 1e-12);
        assert!((p7.params.psycho.dissonance_gravity - 0.75).abs() < 1e-12);
        assert!((p7.params.macros.sub_lock - 1.0).abs() < 1e-12);
        assert!((p7.params.psycho.sub_clean_strength - 1.0).abs() < 1e-12);

        let slugs: Vec<&str> = presets.iter().map(|p| p.slug).collect();
        let idx05 = slugs.iter().position(|&s| s == "05_body_only").unwrap();
        assert_eq!(
            &slugs[idx05..idx05 + 4],
            &[
                "05_body_only",
                "06_dust_only",
                "06b_hits_only",
                "07_psycho_dissonance_sublock"
            ]
        );
        assert_eq!(
            find_preset("chord_sublock").unwrap().slug,
            "07_psycho_dissonance_sublock"
        );
        assert_eq!(
            find_preset("07_chord_sublock").unwrap().slug,
            "07_psycho_dissonance_sublock"
        );
        assert!(find_preset("04_digital_fracture")
            .unwrap()
            .description
            .contains("Steps note and overtone pitches"));

        let p11 = find_preset("11_shimmer_chord_polish").unwrap();
        assert!((p11.params.macros.blend_clash - (-0.35)).abs() < 1e-12);
        assert!((p11.params.psycho.dissonance_gravity - (-0.35)).abs() < 1e-12);

        assert_eq!(
            find_preset("01_unedited_rebuild").unwrap().params,
            SculptParams::default()
        );
        assert_eq!(find_preset("unedited").unwrap().slug, "01_unedited_rebuild");
        assert_eq!(
            find_preset("extreme_glass").unwrap().slug,
            "08_extreme_glass_fracture"
        );
        assert_eq!(find_preset("mpc12").unwrap().slug, "15_mpc12_crunch");
        assert_eq!(find_preset("mpc12_crunch").unwrap().slug, "15_mpc12_crunch");
        assert_eq!(
            find_preset("industrial").unwrap().slug,
            "16_industrial_techno_punch"
        );
        assert_eq!(
            find_preset("industrial_punch").unwrap().slug,
            "16_industrial_techno_punch"
        );
        assert_eq!(
            find_preset("techno_punch").unwrap().slug,
            "16_industrial_techno_punch"
        );
        assert_eq!(
            find_preset("06_dust_only").unwrap().params.macros.dust_mix,
            1.0
        );
        assert_eq!(find_preset("hits_only").unwrap().slug, "06b_hits_only");
        assert_eq!(
            find_preset("transients_only").unwrap().slug,
            "06b_hits_only"
        );
        assert_eq!(
            find_preset("Shimmering Glass Bell").unwrap().slug,
            "02_inharmonic_glass_bell"
        );
        assert_eq!(
            find_preset("02_inharmonic_glass_bell").unwrap().name,
            "Shimmering Glass Bell"
        );
        assert_eq!(
            find_preset("Inharmonic Glass Bell").unwrap().slug,
            "02_inharmonic_glass_bell"
        );
        assert_eq!(
            find_preset("Inharmonic Glass Bell (Stretched Overtones)")
                .unwrap()
                .slug,
            "02_inharmonic_glass_bell"
        );
        assert_eq!(
            find_preset("Chord Smooth/Grit + Sub-Bass Lock")
                .unwrap()
                .slug,
            "07_psycho_dissonance_sublock"
        );
        assert_eq!(
            find_preset("Psycho Dissonance + Sub Lock").unwrap().slug,
            "07_psycho_dissonance_sublock"
        );
        assert_eq!(
            find_preset("Psycho Dissonance + Sub Lock (Chord Grit & Clean Bass)")
                .unwrap()
                .slug,
            "07_psycho_dissonance_sublock"
        );
        assert_eq!(find_preset("sp404").unwrap().slug, "12_sp404_vinyl_glue");
        assert_eq!(find_preset("vhs_wobble").unwrap().slug, "13_vhs_wobble_pad");
        assert_eq!(
            find_preset("glacial_drone").unwrap().slug,
            "14_glacial_ambient_drone"
        );

        let p8 = find_preset("08_extreme_glass_fracture").unwrap();
        assert!(p8.params.extreme_physics);
        assert!((p8.params.macros.dispersion_stretch - 4.5).abs() < 1e-12);
        assert!((p8.params.macros.time_stretch - 2.5).abs() < 1e-12);
        assert!((p8.params.nonlinear.warmth_drive - 6.0).abs() < 1e-12);
        assert!((p8.params.nonlinear.fracture_steps - 0.85).abs() < 1e-12);

        let recipes = builtin_chimera_recipes();
        assert_eq!(recipes.len(), 7);
        for slug in [
            "body_x_drum_hits",
            "sub_x_creature_drift",
            "vocal_formant_ghost",
            "metallic_impact_swap",
            "hyperpop_glitch_fusion",
            "808_punch_graft",
            "formant_choir_doubler",
        ] {
            let rec = find_chimera_recipe(slug)
                .unwrap_or_else(|| panic!("missing chimera recipe {slug}"));
            assert!(rec.recommended_host_demo.starts_with("demo:"));
            assert!(rec.recommended_donor_demo.starts_with("demo:"));
            assert_eq!(
                rec.params.macros.sub_lock,
                rec.params.psycho.sub_clean_strength
            );
            assert_eq!(
                rec.params.macros.blend_clash,
                rec.params.psycho.dissonance_gravity
            );
        }
        let choir = find_chimera_recipe("formant_choir_doubler").unwrap();
        assert!((choir.params.macros.blend_clash - (-0.25)).abs() < 1e-12);
        assert!((choir.params.psycho.dissonance_gravity - (-0.25)).abs() < 1e-12);
    }

    #[test]
    fn parameter_ranges_cover_normal_and_extreme() {
        let normal = parameter_ranges(false);
        let extreme = parameter_ranges(true);
        assert_eq!(normal.len(), extreme.len());
        assert_eq!(
            find_param_range("pitch_shift_semitones", false)
                .unwrap()
                .step,
            0.1
        );
        assert_eq!(
            find_param_range("pitch_shift_semitones", true)
                .unwrap()
                .step,
            0.1
        );
        assert_eq!(find_param_range("time_stretch", false).unwrap().max, 8.0);
        assert_eq!(find_param_range("time_stretch", true).unwrap().max, 12.0);
        assert_eq!(
            find_param_range("duck_release_ms", false).unwrap().min,
            20.0
        );
        assert_eq!(
            find_param_range("duck_release_ms", true).unwrap().max,
            1000.0
        );
        assert_eq!(
            find_param_range("output_gain_db", false).unwrap().min,
            -24.0
        );
        assert_eq!(find_param_range("output_gain_db", true).unwrap().max, 24.0);
    }

    #[test]
    fn patch_json_parses_merges_synchronizes_and_rejects_typos() {
        let wrapped = r#"{
            "schema_version": 1,
            "mode": "chimera",
            "preset": "02_inharmonic_glass_bell",
            "layer_mask": { "tonal": true, "transients": true, "dust": false },
            "bypassed": { "macros": false, "nonlinear": false, "psycho": false, "chimera": false },
            "params": {
                "extreme_physics": false,
                "output_gain_db": -3.5,
                "bypass_ceiling": true,
                "macros": { "pitch_shift_erb": 1.5, "time_stretch": 2.0 },
                "nonlinear": {
                    "warmth_drive": 0.75,
                    "transient_nonlinear": 0.0,
                    "duck_dust": 0.4,
                    "duck_release_ms": 220.0,
                    "preserve_transient_crest": true
                },
                "psycho": { "missing_fundamental": 0.6, "sub_mono_fold": true }
            },
            "chimera": {
                "alignment": "stretch",
                "body_from_donor": 0.5,
                "transients_from_donor": 0.9
            }
        }"#;
        let (p, c) = parse_sculpt_patch_json(wrapped).unwrap();
        assert!((p.output_gain_db - (-3.5)).abs() < 1e-12);
        assert!(p.bypass_ceiling);
        assert!((p.macros.pitch_shift_erb - 1.5).abs() < 1e-12);
        assert!((p.nonlinear.transient_nonlinear - 0.0).abs() < 1e-12);
        assert!((p.nonlinear.duck_dust - 0.4).abs() < 1e-12);
        assert!((p.nonlinear.duck_release_ms - 220.0).abs() < 1e-12);
        assert!(p.nonlinear.preserve_transient_crest);
        assert!((p.psycho.missing_fundamental - 0.6).abs() < 1e-12);
        assert!(p.psycho.sub_mono_fold);
        let c = c.unwrap();
        assert_eq!(c.alignment, AlignmentMode::StretchDonorToHost);
        assert!((c.body_from_donor - 0.5).abs() < 1e-12);

        let mask = parse_patch_layer_mask(wrapped).unwrap().unwrap();
        assert!(mask.tonal && mask.transients && !mask.dust);

        // Roundtrip SculptParams::to_json -> SculptParams::from_json
        let roundtrip = SculptParams::from_json(&p.to_json()).unwrap();
        assert_eq!(roundtrip, p);

        // Partial merge preserves base preset fields
        let glass = SculptParams::from_preset("02_inharmonic_glass_bell").unwrap();
        let (merged, _) =
            merge_sculpt_patch_json(&glass, None, r#"{"output_gain_db":-3.0}"#).unwrap();
        assert!((merged.macros.dispersion_stretch - 2.15).abs() < 1e-12);
        assert!((merged.output_gain_db - (-3.0)).abs() < 1e-12);

        // Canonical sync when sub_lock / blend_clash overrides or legacy patch is loaded
        let sub_p = find_preset("10_clean_sub_phone_bass").unwrap().params;
        let (unlocked, _) =
            merge_sculpt_patch_json(&sub_p, None, r#"{"psycho":{"sub_clean_strength":0.0}}"#)
                .unwrap();
        assert_eq!(unlocked.macros.sub_lock, 0.0);
        assert_eq!(unlocked.psycho.sub_clean_strength, 0.0);

        let diss_p = find_preset("07_psycho_dissonance_sublock").unwrap().params;
        let (sweet, _) =
            merge_sculpt_patch_json(&diss_p, None, r#"{"macros":{"blend_clash":-0.5}}"#).unwrap();
        assert!((sweet.psycho.dissonance_gravity - (-0.5)).abs() < 1e-12);
        assert!((sweet.macros.blend_clash - (-0.5)).abs() < 1e-12);

        // Editing macros.blend_clash or macros.sub_lock in an exported full patch (with preset/base)
        // overrides unchanged psycho.* siblings and syncs both cleanly.
        let full_edited = r#"{
            "preset": "07_psycho_dissonance_sublock",
            "params": {
                "macros": { "sub_lock": 0.25, "blend_clash": -0.4 },
                "psycho": { "sub_clean_strength": 1.0, "dissonance_gravity": 0.75 }
            }
        }"#;
        let (edited_p, _) = parse_sculpt_patch_json(full_edited).unwrap();
        assert!((edited_p.macros.sub_lock - 0.25).abs() < 1e-12);
        assert!((edited_p.psycho.sub_clean_strength - 0.25).abs() < 1e-12);
        assert!((edited_p.psycho.dissonance_gravity - (-0.4)).abs() < 1e-12);
        assert!((edited_p.macros.blend_clash - (-0.4)).abs() < 1e-12);

        // Unknown / mistyped keys fail with Levenshtein or nesting hints
        let err_typo =
            merge_sculpt_patch_json(&glass, None, r#"{"macros":{"pitch_shft_erb":1.0}}"#)
                .unwrap_err()
                .to_string();
        assert!(err_typo.contains("pitch_shift_erb"), "got: {err_typo}");

        let err_nest = merge_sculpt_patch_json(&glass, None, r#"{"pitch_shift_erb":1.0}"#)
            .unwrap_err()
            .to_string();
        assert!(err_nest.contains("macros"), "got: {err_nest}");

        // Semitones, per-layer Option<f64> overrides, bypassed resets, and read-only telemetry tolerance
        let rich = r#"{
            "mode": "single",
            "preset": "09_dusty_lofi_cassette",
            "aliases": ["lofi"],
            "tool_version": "0.1.0",
            "rms_dbfs": -14.2,
            "bypassed": { "macros": false, "nonlinear": false, "psycho": true, "chimera": true },
            "params": {
                "macros": { "pitch_shift_semitones": 5.0, "sub_lock": 0.8 },
                "nonlinear": { "body_squeeze": 0.55, "hits_warmth": 1.25 },
                "psycho": { "dissonance_gravity": 0.9, "missing_fundamental": 0.7, "sub_clean_cutoff_hz": 90.0 }
            }
        }"#;
        let (p_rich, c_rich) = parse_sculpt_patch_json(rich).unwrap();
        assert!(c_rich.is_none());
        assert_eq!(parse_patch_mode(rich).unwrap().as_deref(), Some("single"));
        assert!((p_rich.macros.pitch_shift_semitones - 5.0).abs() < 1e-12);
        assert!((p_rich.macros.tone_body_tilt - (-0.45)).abs() < 1e-12);
        assert_eq!(p_rich.nonlinear.body_squeeze, Some(0.55));
        assert_eq!(p_rich.nonlinear.hits_warmth, Some(1.25));
        // bypassed.psycho resets dissonance/roughness/missing_fundamental while keeping sub_lock + cutoff
        assert_eq!(p_rich.psycho.dissonance_gravity, 0.0);
        assert_eq!(p_rich.psycho.missing_fundamental, 0.0);
        assert!((p_rich.macros.sub_lock - 0.8).abs() < 1e-12);
        assert!((p_rich.psycho.sub_clean_cutoff_hz - 90.0).abs() < 1e-12);

        let c_roundtrip = ChimeraParams::from_json(
            &ChimeraParams {
                alignment: AlignmentMode::StretchDonorToHost,
                body_from_donor: 0.4,
                drift_from_donor: 0.2,
                transients_from_donor: 0.9,
                dust_from_donor: 0.3,
                extreme_physics: true,
            }
            .to_json(),
        )
        .unwrap();
        assert_eq!(c_roundtrip.alignment, AlignmentMode::StretchDonorToHost);
        assert!((c_roundtrip.transients_from_donor - 0.9).abs() < 1e-12);
        assert!(c_roundtrip.extreme_physics);

        let bp_out_patch = r#"{
            "bypassed": { "output": true, "macros": true },
            "params": {
                "output_gain_db": -6.5,
                "bypass_ceiling": true,
                "macros": { "pitch_shift_semitones": 7.0, "sub_lock": 0.9, "blend_clash": 0.6 },
                "psycho": { "dissonance_gravity": 0.6 }
            }
        }"#;
        let (bp_out_p, _) = parse_sculpt_patch_json(bp_out_patch).unwrap();
        assert_eq!(bp_out_p.output_gain_db, 0.0);
        assert!(!bp_out_p.bypass_ceiling);
        assert_eq!(bp_out_p.macros.pitch_shift_semitones, 0.0);
        assert!((bp_out_p.macros.sub_lock - 0.9).abs() < 1e-12);
        assert!((bp_out_p.macros.blend_clash - 0.6).abs() < 1e-12);
        assert!((bp_out_p.psycho.dissonance_gravity - 0.6).abs() < 1e-12);
    }

    #[test]
    fn symmetric_four_case_merge_for_both_synchronized_pairs() {
        let base = find_preset("07_psycho_dissonance_sublock").unwrap().params;
        assert!((base.macros.sub_lock - 1.0).abs() < 1e-12);
        assert!((base.psycho.sub_clean_strength - 1.0).abs() < 1e-12);
        assert!((base.macros.blend_clash - 0.75).abs() < 1e-12);
        assert!((base.psycho.dissonance_gravity - 0.75).abs() < 1e-12);

        // Case 1a: (Some, Some) with only macros.* changed -> macros.* wins and syncs both
        let (c1a, _) = merge_sculpt_patch_json(
            &base,
            None,
            r#"{"macros":{"sub_lock":0.2,"blend_clash":-0.3},"psycho":{"sub_clean_strength":1.0,"dissonance_gravity":0.75}}"#,
        )
        .unwrap();
        assert!((c1a.macros.sub_lock - 0.2).abs() < 1e-12);
        assert!((c1a.psycho.sub_clean_strength - 0.2).abs() < 1e-12);
        assert!((c1a.macros.blend_clash - (-0.3)).abs() < 1e-12);
        assert!((c1a.psycho.dissonance_gravity - (-0.3)).abs() < 1e-12);

        // Case 1b: (Some, Some) with only psycho.* changed -> psycho.* wins and syncs both
        let (c1b, _) = merge_sculpt_patch_json(
            &base,
            None,
            r#"{"macros":{"sub_lock":1.0,"blend_clash":0.75},"psycho":{"sub_clean_strength":0.0,"dissonance_gravity":-0.6}}"#,
        )
        .unwrap();
        assert_eq!(c1b.macros.sub_lock, 0.0);
        assert_eq!(c1b.psycho.sub_clean_strength, 0.0);
        assert!((c1b.macros.blend_clash - (-0.6)).abs() < 1e-12);
        assert!((c1b.psycho.dissonance_gravity - (-0.6)).abs() < 1e-12);

        // Case 1c: (Some, Some) with BOTH changed -> canonical psycho.* wins (even when 0.0)
        let (c1c, _) = merge_sculpt_patch_json(
            &base,
            None,
            r#"{"macros":{"sub_lock":0.4,"blend_clash":0.9},"psycho":{"sub_clean_strength":0.0,"dissonance_gravity":0.0}}"#,
        )
        .unwrap();
        assert_eq!(c1c.macros.sub_lock, 0.0);
        assert_eq!(c1c.psycho.sub_clean_strength, 0.0);
        assert_eq!(c1c.macros.blend_clash, 0.0);
        assert_eq!(c1c.psycho.dissonance_gravity, 0.0);

        // Case 1d: (Some, Some) with NEITHER changed -> matches base
        let (c1d, _) = merge_sculpt_patch_json(
            &base,
            None,
            r#"{"macros":{"sub_lock":1.0,"blend_clash":0.75},"psycho":{"sub_clean_strength":1.0,"dissonance_gravity":0.75}}"#,
        )
        .unwrap();
        assert!((c1d.macros.sub_lock - 1.0).abs() < 1e-12);
        assert!((c1d.psycho.sub_clean_strength - 1.0).abs() < 1e-12);
        assert!((c1d.macros.blend_clash - 0.75).abs() < 1e-12);
        assert!((c1d.psycho.dissonance_gravity - 0.75).abs() < 1e-12);

        // Case 2: (Some, None) -> macros.* sets both
        let (c2, _) = merge_sculpt_patch_json(
            &base,
            None,
            r#"{"macros":{"sub_lock":0.35,"blend_clash":-0.25}}"#,
        )
        .unwrap();
        assert!((c2.macros.sub_lock - 0.35).abs() < 1e-12);
        assert!((c2.psycho.sub_clean_strength - 0.35).abs() < 1e-12);
        assert!((c2.macros.blend_clash - (-0.25)).abs() < 1e-12);
        assert!((c2.psycho.dissonance_gravity - (-0.25)).abs() < 1e-12);

        // Case 3: (None, Some) -> psycho.* sets both
        let (c3, _) = merge_sculpt_patch_json(
            &base,
            None,
            r#"{"psycho":{"sub_clean_strength":0.0,"dissonance_gravity":0.15}}"#,
        )
        .unwrap();
        assert_eq!(c3.macros.sub_lock, 0.0);
        assert_eq!(c3.psycho.sub_clean_strength, 0.0);
        assert!((c3.macros.blend_clash - 0.15).abs() < 1e-12);
        assert!((c3.psycho.dissonance_gravity - 0.15).abs() < 1e-12);

        // Case 4: (None, None) -> leaves both at base
        let (c4, _) = merge_sculpt_patch_json(&base, None, r#"{"output_gain_db":-1.0}"#).unwrap();
        assert!((c4.macros.sub_lock - 1.0).abs() < 1e-12);
        assert!((c4.psycho.sub_clean_strength - 1.0).abs() < 1e-12);
        assert!((c4.macros.blend_clash - 0.75).abs() < 1e-12);
        assert!((c4.psycho.dissonance_gravity - 0.75).abs() < 1e-12);
    }

    #[test]
    fn root_readonly_keys_and_http_validation_helpers() {
        // P10: sculpt --json / stems --json output fields are accepted when piped into --params-json
        let sculpt_json_output = r#"{
            "tool_version": "0.1.0",
            "input_path": "demo:corner1",
            "output_path": "/tmp/a.wav",
            "clipped_samples": 0,
            "quantized_peak_dbfs": -1.2,
            "quantized_rms_dbfs": -14.5,
            "effective_bit_depth": 16,
            "parseval_layer_energies": [0.5, 0.3, 0.2],
            "parseval_layer_percentages": [50.0, 30.0, 20.0],
            "energy_estimator": "parseval_ir",
            "stems": [],
            "out_dir": "/tmp/stems",
            "count": 3,
            "failed_count": 0,
            "errors": [],
            "renders": [],
            "params": {
                "macros": { "pitch_shift_semitones": 2.0 }
            }
        }"#;
        let (piped_p, _) = parse_sculpt_patch_json(sculpt_json_output).unwrap();
        assert!((piped_p.macros.pitch_shift_semitones - 2.0).abs() < 1e-12);

        // validate_and_merge_sculpt_params_json
        let base_p = find_preset("07_psycho_dissonance_sublock").unwrap().params;
        let merged_p = validate_and_merge_sculpt_params_json(
            &base_p,
            r#"{"output_gain_db":-4.0,"macros":{"blend_clash":0.25},"psycho":{"dissonance_gravity":0.75}}"#,
        )
        .unwrap();
        assert!((merged_p.output_gain_db - (-4.0)).abs() < 1e-12);
        assert!((merged_p.macros.blend_clash - 0.25).abs() < 1e-12);
        assert!((merged_p.psycho.dissonance_gravity - 0.25).abs() < 1e-12);
        assert!(
            validate_and_merge_sculpt_params_json(&base_p, r#"{"output_gain_db":"loud"}"#).is_err()
        );
        assert!(validate_and_merge_sculpt_params_json(&base_p, r#"{"unknown_key":1}"#).is_err());
        assert!(validate_and_merge_sculpt_params_json(&base_p, r#"[1,2]"#).is_err());

        // validate_and_merge_chimera_json
        let merged_c = validate_and_merge_chimera_json(
            None,
            true,
            r#"{"alignment":"stretch","body_from_donor":0.6}"#,
        )
        .unwrap();
        assert_eq!(merged_c.alignment, AlignmentMode::StretchDonorToHost);
        assert!((merged_c.body_from_donor - 0.6).abs() < 1e-12);
        assert!(merged_c.extreme_physics);
        assert!(validate_and_merge_chimera_json(None, false, r#"{"bogus":1}"#).is_err());
        assert!(validate_and_merge_chimera_json(None, false, r#"{"alignment":"warp"}"#).is_err());

        // validate_http_patch_root_keys
        let http_nulls = r#"{
            "host_id": "host",
            "donor_id": "donor",
            "params": null,
            "preset": null,
            "recipe": null,
            "chimera": null,
            "bypassed": null,
            "layer_mask": null,
            "filename": null,
            "base_name": null,
            "label": null,
            "bit_depth": null
        }"#;
        validate_http_patch_root_keys(
            http_nulls,
            &["host_id", "donor_id", "filename", "base_name", "label"],
        )
        .unwrap();

        validate_http_patch_root_keys(
            r#"{"host_id":"host","layer_mask":{"tonal":true,"transients":false,"dust":true},"bypassed":{"macros":true},"bit_depth":"32f"}"#,
            &["host_id"],
        )
        .unwrap();

        assert!(validate_http_patch_root_keys(r#"{"unknown_root":1}"#, &["host_id"]).is_err());
        assert!(validate_http_patch_root_keys(r#"{"layer_mask":{"bogus":true}}"#, &[]).is_err());
        assert!(validate_http_patch_root_keys(r#"{"layer_mask":{"tonal":"yes"}}"#, &[]).is_err());
        assert!(validate_http_patch_root_keys(r#"{"bypassed":{"unknown":true}}"#, &[]).is_err());
        assert!(validate_http_patch_root_keys(r#"{"bypassed":{"macros":1}}"#, &[]).is_err());
        assert!(validate_http_patch_root_keys(r#"{"params":"bad"}"#, &[]).is_err());
        assert!(validate_http_patch_root_keys(r#"{"preset":123}"#, &[]).is_err());
    }

    #[test]
    fn json_roundtrip_and_rfc8259_escapes() {
        let raw = "C:\\Music\\A Skittering (1) \"quoted\" / \n\r\t\x08\x0C \u{1F3B5}";
        let escaped = json_escape(raw);
        let unescaped = json_unescape(&escaped).unwrap();
        assert_eq!(unescaped, raw);

        // Escaped forward slash and surrogate pair
        assert_eq!(
            json_unescape("a\\/b \\uD834\\uDD1E \\u0041").unwrap(),
            "a/b \u{1D11E} A"
        );
        assert!(json_unescape("\\x").is_err());
        assert!(json_unescape("bad\\").is_err());
        assert!(json_unescape("\\u12").is_err());
        assert!(json_unescape("raw\nnewline").is_err());
    }

    #[test]
    fn json_range_clamp_warnings_cover_nominal_extreme_fixed_mirrors_nonfinite_and_chimera() {
        // Default params + None chimera produce zero warnings.
        assert!(collect_json_range_clamp_warnings(&SculptParams::default(), None).is_empty());

        // Nominal mode: expandable field, fixed field, optional field, and mirror deduplication.
        let (merged_nom, _, _) = merge_sculpt_patch_json_with_warnings(
            &SculptParams::default(),
            None,
            r#"{
                "macros": { "sub_lock": 2.0, "blend_clash": 5.0 },
                "nonlinear": {
                    "warmth_drive": 8.5,
                    "squeeze_amount": 1.5,
                    "body_warmth": 8.0,
                    "hits_squeeze": -0.25
                }
            }"#,
        )
        .unwrap();
        let w_nom = collect_json_range_clamp_warnings(&merged_nom, None);
        assert_eq!(w_nom.len(), 6, "got warnings: {w_nom:?}");
        assert!(w_nom.iter().any(|w| {
            w == "JSON parameter 'nonlinear.warmth_drive' value 8.5 exceeds nominal bounds without extreme_physics [0 .. 4]; clamping to 4 (set \"extreme_physics\": true or pass --extreme for [0 .. 12])"
        }));
        assert!(w_nom.iter().any(|w| {
            w == "JSON parameter 'nonlinear.squeeze_amount' value 1.5 exceeds fixed bounds [0 .. 1]; clamping to 1"
        }));
        assert!(w_nom.iter().any(|w| {
            w == "JSON parameter 'nonlinear.body_warmth' value 8 exceeds nominal bounds without extreme_physics [0 .. 4]; clamping to 4 (set \"extreme_physics\": true or pass --extreme for [0 .. 12])"
        }));
        assert!(w_nom.iter().any(|w| {
            w == "JSON parameter 'nonlinear.hits_squeeze' value -0.25 exceeds fixed bounds [0 .. 1]; clamping to 0"
        }));
        // Mirror deduplication: only canonical psycho.* fields emit warnings, never macros.sub_lock / macros.blend_clash.
        assert!(!w_nom.iter().any(|w| w.contains("macros.sub_lock")));
        assert!(!w_nom.iter().any(|w| w.contains("macros.blend_clash")));
        assert_eq!(
            w_nom
                .iter()
                .filter(|w| w.contains("psycho.sub_clean_strength"))
                .count(),
            1
        );
        assert_eq!(
            w_nom
                .iter()
                .filter(|w| w.contains("psycho.dissonance_gravity"))
                .count(),
            1
        );

        // Extreme mode + Chimera bounds + non-finite Option<f64> clearing.
        let mut p_ext = SculptParams {
            extreme_physics: true,
            ..SculptParams::default()
        };
        p_ext.nonlinear.warmth_drive = 15.0;
        p_ext.nonlinear.body_squeeze = Some(f64::NAN);
        p_ext.nonlinear.dust_warmth = Some(f64::INFINITY);
        let c_bad = ChimeraParams {
            body_from_donor: 1.5,
            drift_from_donor: -0.2,
            transients_from_donor: f64::NAN,
            dust_from_donor: 0.5,
            ..ChimeraParams::default()
        };
        let w_ext = collect_json_range_clamp_warnings(&p_ext, Some(&c_bad));
        assert_eq!(w_ext.len(), 6, "got ext warnings: {w_ext:?}");
        assert!(w_ext.iter().any(|w| {
            w == "JSON parameter 'nonlinear.warmth_drive' value 15 exceeds extreme bounds [0 .. 12]; clamping to 12"
        }));
        assert!(w_ext.iter().any(|w| {
            w == "JSON parameter 'nonlinear.body_squeeze' value NaN is non-finite; clearing to null"
        }));
        assert!(w_ext.iter().any(|w| {
            w == "JSON parameter 'nonlinear.dust_warmth' value inf is non-finite; clearing to null"
        }));
        assert!(w_ext.iter().any(|w| {
            w == "JSON parameter 'chimera.body_from_donor' value 1.5 exceeds fixed bounds [0 .. 1]; clamping to 1"
        }));
        assert!(w_ext.iter().any(|w| {
            w == "JSON parameter 'chimera.drift_from_donor' value -0.2 exceeds fixed bounds [0 .. 1]; clamping to 0"
        }));
        assert!(w_ext.iter().any(|w| {
            w == "JSON parameter 'chimera.transients_from_donor' value NaN exceeds fixed bounds [0 .. 1]; clamping to 0"
        }));
    }
}

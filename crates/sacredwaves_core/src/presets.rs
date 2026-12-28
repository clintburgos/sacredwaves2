//! Built-in sculpting presets, chimera recipes, canonical parameter ranges, unified AnatomyOperator pipeline, and RFC 8259 JSON helpers.

use std::collections::BTreeMap;

use crate::types::{
    AlignmentMode, AnatomyOperator, ChimeraParams, MacroControls, NonlinearParams, PsychoParams,
    SculptError, SculptParams, SoundAnatomy,
};

/// Canonical slider/CLI range specification for a sculpting parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamRange {
    pub name: &'static str,
    pub min: f64,
    pub max: f64,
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
                name: "sub_lock",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "blend_clash",
                min: -3.0,
                max: 3.0,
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
                name: "sub_lock",
                min: 0.0,
                max: 1.0,
                step: 0.01,
            },
            ParamRange {
                name: "blend_clash",
                min: -1.0,
                max: 1.0,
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
    parameter_ranges(extreme)
        .into_iter()
        .find(|r| r.name == name)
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

/// Built-in sculpting preset definition.
#[derive(Clone, Debug)]
pub struct PresetSpec {
    pub slug: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub params: SculptParams,
}

/// Returns all 12 built-in sculpting presets.
pub fn builtin_presets() -> Vec<PresetSpec> {
    vec![
        PresetSpec {
            slug: "01_unedited_rebuild",
            name: "Unedited Rebuild",
            description: "Exact mathematical identity rebuild across all three morphologies.",
            params: SculptParams::default(),
        },
        PresetSpec {
            slug: "02_inharmonic_glass_bell",
            name: "Inharmonic Glass Bell",
            description: "Stretched partial dispersion and living shimmer into resonant glass/bell acoustics.",
            params: SculptParams {
                macros: MacroControls {
                    dispersion_stretch: 2.15,
                    time_stretch: 1.45,
                    tone_body_tilt: 0.25,
                    micro_drift_scale: 1.3,
                    ..MacroControls::default()
                },
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "03_per_layer_squeeze_warmth",
            name: "Per-Layer Squeeze & Warmth",
            description: "Per-bucket dynamic squeeze, asymmetric harmonic warmth, and bounded cross-layer coupling.",
            params: SculptParams {
                nonlinear: NonlinearParams {
                    squeeze_amount: 0.75,
                    squeeze_ratio: 6.0,
                    warmth_drive: 2.2,
                    warmth_asymmetry: 0.65,
                    transient_duck_tonal: 0.45,
                    tonal_excite_dust: 0.35,
                    ..NonlinearParams::default()
                },
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "04_digital_fracture",
            name: "Digital Fracture",
            description: "Stepped perceptual ERB & amplitude lattice quantization with boosted stochastic dust.",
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
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "05_body_only",
            name: "Body Only",
            description: "Isolates coherent tonal partial threads while muting transients and dust.",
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
            description: "Isolates stochastic micro-texture residual at unity gain while muting tones and hits.",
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
            description: "Isolates localized transient impact attacks at unity gain while muting tones and dust.",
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
            name: "Psycho Dissonance + Sub Lock",
            description: "Gritty critical-band dissonance rub and virtual bass harmonics while locking <100 Hz sub.",
            params: SculptParams {
                macros: MacroControls {
                    sub_lock: 1.0,
                    blend_clash: 0.75,
                    ..MacroControls::default()
                },
                psycho: PsychoParams {
                    dissonance_gravity: 0.0,
                    roughness_boost: 0.6,
                    sub_clean_cutoff_hz: 100.0,
                    sub_clean_strength: 1.0,
                    missing_fundamental: 0.55,
                },
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "08_extreme_glass_fracture",
            name: "Extreme Glass Fracture",
            description: "Extreme physics regime pushing dispersion, stretch, drive, and fracture past nominal bounds.",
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
            description: "Warm top-end tilt roll-off, tape saturation, wow/flutter drift wobble, and soft dust air.",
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
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "10_clean_sub_phone_bass",
            name: "Clean Sub & Phone Bass",
            description: "Locks <95 Hz sub purity while synthesizing missing-fundamental harmonics for small speakers.",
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
                    missing_fundamental: 0.75,
                },
                ..SculptParams::default()
            },
        },
        PresetSpec {
            slug: "11_shimmer_chord_polish",
            name: "Shimmer Chord Polish",
            description: "Gentle consonance smoothing, airy spectral tilt, tube warmth, and subtle upper dust shimmer.",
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
                ..SculptParams::default()
            },
        },
    ]
}

/// Resolves a built-in preset by slug, name, or short alias (e.g., `"hits_only"`, `"transients_only"`).
pub fn find_preset(slug_or_name: &str) -> Option<PresetSpec> {
    let query = slug_or_name.trim();
    if query.is_empty() {
        return None;
    }
    let presets = builtin_presets();
    if let Some(found) = presets
        .iter()
        .find(|p| p.slug.eq_ignore_ascii_case(query) || p.name.eq_ignore_ascii_case(query))
    {
        return Some(found.clone());
    }
    let normalized = query.to_ascii_lowercase().replace('-', "_");
    if normalized == "hits_only" || normalized == "transients_only" || normalized == "06b" {
        return presets.into_iter().find(|p| p.slug == "06b_hits_only");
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
    pub slug: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub chimera: ChimeraParams,
    pub params: SculptParams,
}

/// Returns all 5 built-in curated Chimera recipes.
pub fn builtin_chimera_recipes() -> Vec<ChimeraRecipeSpec> {
    vec![
        ChimeraRecipeSpec {
            slug: "body_x_drum_hits",
            name: "Body × Drum Hits",
            description: "Keeps Host harmonic body while grafting Donor drum transients, air dust, and subtle ducking.",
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
            description: "Grafts Donor micro-drift and granular dust onto Host while locking <100 Hz sub stability.",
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
            description: "Transports Donor spectral body envelope onto Host with airy tilt and shimmering dust.",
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
            description: "Grafts Donor hits and modest body profile through glassy inharmonic dispersion.",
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
            description: "Aggressive cross-morphology fusion with digital ERB fracture, squeeze, and punchy warmth.",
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
    ]
}

/// Resolves a built-in Chimera recipe by slug or display name.
pub fn find_chimera_recipe(slug_or_name: &str) -> Option<ChimeraRecipeSpec> {
    let query = slug_or_name.trim();
    if query.is_empty() {
        return None;
    }
    let recipes = builtin_chimera_recipes();
    if let Some(found) = recipes
        .iter()
        .find(|r| r.slug.eq_ignore_ascii_case(query) || r.name.eq_ignore_ascii_case(query))
    {
        return Some(found.clone());
    }
    let normalized = query.to_ascii_lowercase().replace('-', "_");
    recipes
        .into_iter()
        .find(|r| r.slug.to_ascii_lowercase() == normalized)
}

#[derive(Clone, Debug, Default)]
pub struct UnifiedAnatomyOperator;

impl UnifiedAnatomyOperator {
    pub fn new() -> Self {
        Self
    }
}

impl AnatomyOperator for UnifiedAnatomyOperator {
    fn apply(&self, anatomy: &SoundAnatomy, params: &SculptParams) -> SoundAnatomy {
        if params == &SculptParams::default() {
            return anatomy.clone();
        }

        let effective_sub_clean = params
            .macros
            .sub_lock
            .max(params.psycho.sub_clean_strength)
            .clamp(0.0, 1.0);

        let step1 = crate::macro_lenses::apply_phase1_macros(
            anatomy,
            &params.macros,
            params.psycho.sub_clean_cutoff_hz,
            effective_sub_clean,
            params.extreme_physics,
        );

        let step2 = crate::psychoacoustics::apply_psychoacoustics(
            &step1,
            &params.psycho,
            params.macros.blend_clash,
            params.macros.sub_lock,
            params.extreme_physics,
        );

        let dust_muted = params.macros.dust_mix <= 1e-12;
        crate::nonlinear_chamber::apply_nonlinear_chamber_with_context(
            &step2,
            &params.nonlinear,
            dust_muted,
            params.psycho.sub_clean_cutoff_hz,
            effective_sub_clean,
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

fn json_get_f64(map: &BTreeMap<String, PatchJson>, key: &str, out: &mut f64) {
    if let Some(PatchJson::Num(v)) = map.get(key) {
        if v.is_finite() {
            *out = *v;
        }
    }
}

fn parse_sculpt_obj(map: &BTreeMap<String, PatchJson>) -> SculptParams {
    let mut out = SculptParams::default();
    if let Some(PatchJson::Bool(ext)) = map.get("extreme_physics") {
        out.extreme_physics = *ext;
    }
    json_get_f64(map, "output_gain_db", &mut out.output_gain_db);
    if let Some(PatchJson::Bool(bc)) = map.get("bypass_ceiling") {
        out.bypass_ceiling = *bc;
    }

    if let Some(PatchJson::Obj(m)) = map.get("macros") {
        let d = &mut out.macros;
        json_get_f64(m, "pitch_shift_erb", &mut d.pitch_shift_erb);
        json_get_f64(m, "dispersion_stretch", &mut d.dispersion_stretch);
        json_get_f64(m, "time_stretch", &mut d.time_stretch);
        json_get_f64(m, "tone_body_tilt", &mut d.tone_body_tilt);
        json_get_f64(m, "micro_drift_scale", &mut d.micro_drift_scale);
        json_get_f64(m, "hit_punch", &mut d.hit_punch);
        json_get_f64(m, "tonal_mix", &mut d.tonal_mix);
        json_get_f64(m, "dust_mix", &mut d.dust_mix);
        json_get_f64(m, "sub_lock", &mut d.sub_lock);
        json_get_f64(m, "blend_clash", &mut d.blend_clash);
    }

    if let Some(PatchJson::Obj(n)) = map.get("nonlinear") {
        let d = &mut out.nonlinear;
        json_get_f64(n, "squeeze_amount", &mut d.squeeze_amount);
        json_get_f64(n, "squeeze_ratio", &mut d.squeeze_ratio);
        json_get_f64(n, "warmth_drive", &mut d.warmth_drive);
        json_get_f64(n, "warmth_asymmetry", &mut d.warmth_asymmetry);
        json_get_f64(n, "fracture_steps", &mut d.fracture_steps);
        json_get_f64(n, "transient_duck_tonal", &mut d.transient_duck_tonal);
        json_get_f64(n, "tonal_excite_dust", &mut d.tonal_excite_dust);
        json_get_f64(n, "tonal_nonlinear", &mut d.tonal_nonlinear);
        json_get_f64(n, "transient_nonlinear", &mut d.transient_nonlinear);
        json_get_f64(n, "dust_nonlinear", &mut d.dust_nonlinear);
        json_get_f64(n, "duck_dust", &mut d.duck_dust);
    }

    if let Some(PatchJson::Obj(p)) = map.get("psycho") {
        let d = &mut out.psycho;
        json_get_f64(p, "dissonance_gravity", &mut d.dissonance_gravity);
        json_get_f64(p, "roughness_boost", &mut d.roughness_boost);
        json_get_f64(p, "sub_clean_cutoff_hz", &mut d.sub_clean_cutoff_hz);
        json_get_f64(p, "sub_clean_strength", &mut d.sub_clean_strength);
        json_get_f64(p, "missing_fundamental", &mut d.missing_fundamental);
    }

    out
}

fn parse_chimera_obj(map: &BTreeMap<String, PatchJson>, extreme_fallback: bool) -> ChimeraParams {
    let mut out = ChimeraParams {
        extreme_physics: extreme_fallback,
        ..ChimeraParams::default()
    };
    if let Some(PatchJson::Str(align)) = map.get("alignment") {
        out.alignment = match align.to_ascii_lowercase().as_str() {
            "stretch" | "stretchdonortohost" | "stretch_donor_to_host" => {
                AlignmentMode::StretchDonorToHost
            }
            "trim" | "trimorpadtohost" | "trim_or_pad_to_host" => AlignmentMode::TrimOrPadToHost,
            _ => AlignmentMode::LoopDonor,
        };
    }
    json_get_f64(map, "body_from_donor", &mut out.body_from_donor);
    json_get_f64(map, "drift_from_donor", &mut out.drift_from_donor);
    json_get_f64(map, "transients_from_donor", &mut out.transients_from_donor);
    json_get_f64(map, "dust_from_donor", &mut out.dust_from_donor);
    if let Some(PatchJson::Bool(ext)) = map.get("extreme_physics") {
        out.extreme_physics = *ext;
    }
    out
}

/// Parses either a wrapped patch `{"params": {...}, "chimera": {...}}` (produced by `--write-patch`
/// and Workbench JSON sidecars) or a bare `SculptParams` JSON object.
pub fn parse_sculpt_patch_json(
    json: &str,
) -> Result<(SculptParams, Option<ChimeraParams>), SculptError> {
    let root = PatchJsonParser::new(json).parse_root()?;
    let PatchJson::Obj(root_map) = root else {
        return Err(SculptError::InvalidParameter(
            "JSON patch root must be an object".into(),
        ));
    };

    let params = match root_map.get("params") {
        Some(PatchJson::Obj(p_map)) => parse_sculpt_obj(p_map),
        Some(_) => {
            return Err(SculptError::InvalidParameter(
                "JSON patch 'params' field must be an object".into(),
            ));
        }
        None => parse_sculpt_obj(&root_map),
    };

    let chimera = match root_map.get("chimera") {
        Some(PatchJson::Obj(c_map)) => Some(parse_chimera_obj(c_map, params.extreme_physics)),
        Some(PatchJson::Null) | None => None,
        Some(_) => {
            return Err(SculptError::InvalidParameter(
                "JSON patch 'chimera' field must be an object or null".into(),
            ));
        }
    };

    Ok((params, chimera))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_cover_all_12_required_specs_and_recipes() {
        let presets = builtin_presets();
        assert_eq!(presets.len(), 12);
        for slug in [
            "01_unedited_rebuild",
            "02_inharmonic_glass_bell",
            "03_per_layer_squeeze_warmth",
            "04_digital_fracture",
            "05_body_only",
            "06_dust_only",
            "06b_hits_only",
            "07_psycho_dissonance_sublock",
            "08_extreme_glass_fracture",
            "09_dusty_lofi_cassette",
            "10_clean_sub_phone_bass",
            "11_shimmer_chord_polish",
        ] {
            assert!(find_preset(slug).is_some(), "missing preset {slug}");
        }
        assert_eq!(
            find_preset("01_unedited_rebuild").unwrap().params,
            SculptParams::default()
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

        let p8 = find_preset("08_extreme_glass_fracture").unwrap();
        assert!(p8.params.extreme_physics);
        assert!((p8.params.macros.dispersion_stretch - 4.5).abs() < 1e-12);
        assert!((p8.params.macros.time_stretch - 2.5).abs() < 1e-12);
        assert!((p8.params.nonlinear.warmth_drive - 6.0).abs() < 1e-12);
        assert!((p8.params.nonlinear.fracture_steps - 0.85).abs() < 1e-12);

        let recipes = builtin_chimera_recipes();
        assert_eq!(recipes.len(), 5);
        for slug in [
            "body_x_drum_hits",
            "sub_x_creature_drift",
            "vocal_formant_ghost",
            "metallic_impact_swap",
            "hyperpop_glitch_fusion",
        ] {
            assert!(
                find_chimera_recipe(slug).is_some(),
                "missing chimera recipe {slug}"
            );
        }
    }

    #[test]
    fn parameter_ranges_cover_normal_and_extreme() {
        let normal = parameter_ranges(false);
        let extreme = parameter_ranges(true);
        assert_eq!(normal.len(), extreme.len());
        assert_eq!(find_param_range("time_stretch", false).unwrap().max, 8.0);
        assert_eq!(find_param_range("time_stretch", true).unwrap().max, 12.0);
        assert_eq!(
            find_param_range("output_gain_db", false).unwrap().min,
            -24.0
        );
        assert_eq!(find_param_range("output_gain_db", true).unwrap().max, 24.0);
    }

    #[test]
    fn patch_json_parses_wrapped_and_bare_formats() {
        let wrapped = r#"{
            "schema_version": 1,
            "params": {
                "extreme_physics": false,
                "output_gain_db": -3.5,
                "bypass_ceiling": true,
                "macros": { "pitch_shift_erb": 1.5, "time_stretch": 2.0 },
                "nonlinear": { "warmth_drive": 0.75, "transient_nonlinear": 0.0, "duck_dust": 0.4 },
                "psycho": { "missing_fundamental": 0.6 }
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
        assert!((p.psycho.missing_fundamental - 0.6).abs() < 1e-12);
        let c = c.unwrap();
        assert_eq!(c.alignment, AlignmentMode::StretchDonorToHost);
        assert!((c.body_from_donor - 0.5).abs() < 1e-12);

        let bare = r#"{"macros":{"dust_mix":0.0},"nonlinear":{"tonal_excite_dust":0.5}}"#;
        let (p2, c2) = parse_sculpt_patch_json(bare).unwrap();
        assert_eq!(p2.macros.dust_mix, 0.0);
        assert!((p2.nonlinear.tonal_excite_dust - 0.5).abs() < 1e-12);
        assert!(c2.is_none());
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
}

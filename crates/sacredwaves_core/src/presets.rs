//! Built-in sculpting presets, unified three-phase AnatomyOperator pipeline, and RFC 8259 JSON string escaping.

use crate::types::{
    AnatomyOperator, MacroControls, NonlinearParams, PsychoParams, SculptError, SculptParams,
    SoundAnatomy,
};

#[derive(Clone, Debug)]
pub struct PresetSpec {
    pub slug: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub params: SculptParams,
}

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
            description: "Isolates and boosts stochastic micro-texture residual while muting tones and hits.",
            params: SculptParams {
                macros: MacroControls {
                    tonal_mix: 0.0,
                    hit_punch: 0.0,
                    dust_mix: 1.35,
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
    ]
}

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
    presets.into_iter().find(|p| {
        let slug_lower = p.slug.to_ascii_lowercase();
        slug_lower == normalized
            || slug_lower
                .split_once('_')
                .map(|(_, tail)| tail == normalized)
                .unwrap_or(false)
    })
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

        crate::nonlinear_chamber::apply_nonlinear_chamber(
            &step2,
            &params.nonlinear,
            params.extreme_physics,
        )
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_cover_all_8_required_specs() {
        let presets = builtin_presets();
        assert_eq!(presets.len(), 8);
        for slug in [
            "01_unedited_rebuild",
            "02_inharmonic_glass_bell",
            "03_per_layer_squeeze_warmth",
            "04_digital_fracture",
            "05_body_only",
            "06_dust_only",
            "07_psycho_dissonance_sublock",
            "08_extreme_glass_fracture",
        ] {
            assert!(find_preset(slug).is_some(), "missing preset {slug}");
        }
        assert_eq!(
            find_preset("01_unedited_rebuild").unwrap().params,
            SculptParams::default()
        );
        let p8 = find_preset("08_extreme_glass_fracture").unwrap();
        assert!(p8.params.extreme_physics);
        assert!((p8.params.macros.dispersion_stretch - 4.5).abs() < 1e-12);
        assert!((p8.params.macros.time_stretch - 2.5).abs() < 1e-12);
        assert!((p8.params.nonlinear.warmth_drive - 6.0).abs() < 1e-12);
        assert!((p8.params.nonlinear.fracture_steps - 0.85).abs() < 1e-12);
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

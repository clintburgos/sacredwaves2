//! Minimal end-to-end example loading a built-in demo fixture, sculpting in ERB space, and synthesizing output metrics.

use sacredwaves_core::{
    load_audio, AnatomyOperator, DefaultMacroExtractor, DefaultMorphologyDecomposer, LayerMask,
    MacroExtractor, MorphologyDecomposer, PhaseCoherentSynthesizer, SculptError, SculptParams,
    UnifiedAnatomyOperator,
};

fn main() -> Result<(), SculptError> {
    let input = load_audio("demo:corner1_percussive")?;
    let anatomy = DefaultMorphologyDecomposer::new().decompose(&input)?;
    let profile = DefaultMacroExtractor::new().extract_summary(&anatomy);

    let params = SculptParams::from_preset("02_inharmonic_glass_bell")?;
    let sculpted = UnifiedAnatomyOperator::new().apply(&anatomy, &params);
    let result = PhaseCoherentSynthesizer::new()
        .synthesize_with_stats(
            &sculpted,
            params.macros.time_stretch,
            params.output_gain_db,
            params.bypass_ceiling,
            LayerMask::default(),
            None,
        )
        .expect("uncancelled synthesis");

    let mut sum_sq = 0.0_f64;
    let mut peak = 0.0_f64;
    let mut count = 0usize;
    for ch in &result.audio.channels {
        for &s in ch {
            sum_sq += s * s;
            peak = peak.max(s.abs());
            count += 1;
        }
    }
    let rms = if count > 0 {
        (sum_sq / count as f64).sqrt()
    } else {
        0.0
    };

    println!(
        "input={:.2}s sr={}Hz tracks={} transients={} ratios=[tonal={:.2}, hit={:.2}, dust={:.2}]",
        input.duration_sec(),
        input.sample_rate,
        anatomy.tonal.tracks.len(),
        anatomy.transients.events.len(),
        profile.tonal_energy_ratio,
        profile.transient_energy_ratio,
        profile.dust_energy_ratio
    );
    println!(
        "sculpted(02_inharmonic_glass_bell)={:.2}s rms={:.4} peak={:.4} ceiling_samples={}",
        result.audio.duration_sec(),
        rms,
        peak,
        result.ceiling_samples
    );
    Ok(())
}

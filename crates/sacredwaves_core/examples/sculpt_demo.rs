//! Minimal end-to-end example loading a built-in demo fixture, sculpting in ERB space, and synthesizing output metrics.

use sacredwaves_core::{
    load_audio, save_wav, AnatomyOperator, DefaultMacroExtractor, DefaultMorphologyDecomposer,
    ExportBitDepth, MacroExtractor, MorphologyDecomposer, PhaseCoherentSynthesizer, SculptError,
    SculptParams, UnifiedAnatomyOperator,
};

fn main() -> Result<(), SculptError> {
    let input = load_audio("demo:corner1_percussive")?;
    let anatomy = DefaultMorphologyDecomposer::new().decompose(&input)?;
    let profile = DefaultMacroExtractor::new().extract_summary(&anatomy);

    let params = SculptParams::from_preset("02_inharmonic_glass_bell")?;
    let sculpted = UnifiedAnatomyOperator::new().apply(&anatomy, &params);
    let result = PhaseCoherentSynthesizer::new().synthesize_params(&sculpted, &params);
    let out_path = std::env::temp_dir().join("sacredwaves_sculpt_demo.wav");
    save_wav(&out_path, &result.audio, ExportBitDepth::Pcm24)?;

    println!(
        "input={:.2}s sr={}Hz tracks={} significant={} transients={} sub_lr_corr={:.3} ratios=[tonal={:.2}, hit={:.2}, dust={:.2}]",
        input.duration_sec(),
        input.sample_rate,
        anatomy.tonal.tracks.len(),
        profile.significant_partial_count,
        anatomy.transients.events.len(),
        profile.sub_lr_correlation,
        profile.tonal_energy_ratio,
        profile.transient_energy_ratio,
        profile.dust_energy_ratio
    );
    println!(
        "sculpted(02_inharmonic_glass_bell)={:.2}s rms={:.4} peak={:.4} pre_peak={:.4} limited_samples={} wav={}",
        result.audio.duration_sec(),
        result.audio.rms(),
        result.audio.peak(),
        result.pre_ceiling_peak,
        result.limited_samples,
        out_path.display()
    );
    Ok(())
}

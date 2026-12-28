//! End-to-end Phase 4 chimera example grafting percussive drum hits onto a polyphonic chord host.

use sacredwaves_core::{
    find_chimera_recipe, load_audio, AnatomyOperator, ChimeraComposer, DefaultChimeraComposer,
    DefaultMacroExtractor, DefaultMorphologyDecomposer, MacroExtractor, MorphologyDecomposer,
    PhaseCoherentSynthesizer, SculptError, UnifiedAnatomyOperator,
};

fn main() -> Result<(), SculptError> {
    let recipe = find_chimera_recipe("body_x_drum_hits")
        .ok_or_else(|| SculptError::InvalidParameter("Missing body_x_drum_hits recipe".into()))?;
    let host_audio = load_audio(recipe.recommended_host_demo)?;
    let donor_audio = load_audio(recipe.recommended_donor_demo)?;

    let decomposer = DefaultMorphologyDecomposer::new();
    let host_anatomy = decomposer.decompose(&host_audio)?;
    let donor_anatomy = decomposer.decompose(&donor_audio)?;

    let grafted =
        DefaultChimeraComposer::new().compose(&host_anatomy, &donor_anatomy, &recipe.chimera)?;
    let sculpted = UnifiedAnatomyOperator::new().apply(&grafted, &recipe.params);
    let profile = DefaultMacroExtractor::new().extract_summary(&sculpted);
    let result = PhaseCoherentSynthesizer::new().synthesize_params(&sculpted, &recipe.params);

    println!(
        "recipe={} host={} ({:.2}s) donor={} ({:.2}s)",
        recipe.slug,
        recipe.recommended_host_demo,
        host_audio.duration_sec(),
        recipe.recommended_donor_demo,
        donor_audio.duration_sec(),
    );
    println!(
        "output={:.2}s rms={:.4} peak={:.4} pre_peak={:.4} limited={} over_0dbfs={} ratios=[tonal={:.2}, hit={:.2}, dust={:.2}]",
        result.audio.duration_sec(),
        result.audio.rms(),
        result.audio.peak(),
        result.pre_ceiling_peak,
        result.limited_samples,
        result.over_0dbfs_samples,
        profile.tonal_energy_ratio,
        profile.transient_energy_ratio,
        profile.dust_energy_ratio,
    );
    Ok(())
}

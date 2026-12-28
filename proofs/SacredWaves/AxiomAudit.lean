import SacredWaves

/-!
Audits every exported theorem across all five SacredWaves Lean 4 proof modules to verify exclusive reliance on standard foundational rules.
-/

-- PerceptualScale.lean
#print axioms SacredWaves.erbFromHz_zero
#print axioms SacredWaves.erbFromHz_strictMono
#print axioms SacredWaves.hzFromErb_leftInverse
#print axioms SacredWaves.erbFromHz_rightInverse
#print axioms SacredWaves.erbScale_subadditive_nonneg
#print axioms SacredWaves.loudnessMap_unit_bounds

-- Filterbank.lean
#print axioms SacredWaves.filterbank_perfect_reconstruction
#print axioms SacredWaves.filterbank_energy_conservation
#print axioms SacredWaves.filterbank_band_bounded
#print axioms SacredWaves.morphology_split_identity

-- PhaseCoherence.lean
#print axioms SacredWaves.phase_step_bounded
#print axioms SacredWaves.phase_accumulator_telescope
#print axioms SacredWaves.phase_unit_circle_bounded
#print axioms SacredWaves.onset_phase_alignment
#print axioms SacredWaves.stretch_phase_continuity

-- NonlinearBounds.lean
#print axioms SacredWaves.warmth_zero_at_zero
#print axioms SacredWaves.warmth_strictly_bounded
#print axioms SacredWaves.warmth_strictly_mono
#print axioms SacredWaves.squeeze_bounded_gain
#print axioms SacredWaves.fracture_passive_bound
#print axioms SacredWaves.coupled_layer_finite_bound
#print axioms SacredWaves.transientDuckEnvelope_bounded
#print axioms SacredWaves.nearestFracture_error_bound
#print axioms SacredWaves.audioWarmth_zero_at_zero
#print axioms SacredWaves.audioWarmth_bounded

-- EnvelopeTransport.lean
#print axioms SacredWaves.envelope_lerp_mass_conserved
#print axioms SacredWaves.quantile_transport_mass_conserved
#print axioms SacredWaves.envelope_transport_constant_speed
#print axioms SacredWaves.plomp_levelt_roughness_bounded
#print axioms SacredWaves.sub_lock_preserves_fundamental

#eval show Lean.Core.CoreM Unit from do
  let env ← Lean.getEnv
  let allowed : List Lean.Name := [`propext, `Classical.choice, `Quot.sound]
  let expected : List Lean.Name := [
    `SacredWaves.erbFromHz_zero,
    `SacredWaves.erbFromHz_strictMono,
    `SacredWaves.hzFromErb_leftInverse,
    `SacredWaves.erbFromHz_rightInverse,
    `SacredWaves.erbScale_subadditive_nonneg,
    `SacredWaves.loudnessMap_unit_bounds,
    `SacredWaves.filterbank_perfect_reconstruction,
    `SacredWaves.filterbank_energy_conservation,
    `SacredWaves.filterbank_band_bounded,
    `SacredWaves.morphology_split_identity,
    `SacredWaves.phase_step_bounded,
    `SacredWaves.phase_accumulator_telescope,
    `SacredWaves.phase_unit_circle_bounded,
    `SacredWaves.onset_phase_alignment,
    `SacredWaves.stretch_phase_continuity,
    `SacredWaves.warmth_zero_at_zero,
    `SacredWaves.warmth_strictly_bounded,
    `SacredWaves.warmth_strictly_mono,
    `SacredWaves.squeeze_bounded_gain,
    `SacredWaves.fracture_passive_bound,
    `SacredWaves.coupled_layer_finite_bound,
    `SacredWaves.transientDuckEnvelope_bounded,
    `SacredWaves.nearestFracture_error_bound,
    `SacredWaves.audioWarmth_zero_at_zero,
    `SacredWaves.audioWarmth_bounded,
    `SacredWaves.envelope_lerp_mass_conserved,
    `SacredWaves.quantile_transport_mass_conserved,
    `SacredWaves.envelope_transport_constant_speed,
    `SacredWaves.plomp_levelt_roughness_bounded,
    `SacredWaves.sub_lock_preserves_fundamental
  ]
  for nm in expected do
    if !env.contains nm then
      throwError "missing expected theorem: {nm}"
    let deps ← Lean.collectAxioms nm
    for dep in deps do
      if !allowed.contains dep then
        throwError "unexpected foundational dependency {dep} in {nm}"
  for (nm, info) in env.constants do
    if nm.getRoot == `SacredWaves then
      match info with
      | .thmInfo _ =>
        let deps ← Lean.collectAxioms nm
        for dep in deps do
          if !allowed.contains dep then
            throwError "unexpected foundational dependency {dep} in {nm}"
      | _ => pure ()

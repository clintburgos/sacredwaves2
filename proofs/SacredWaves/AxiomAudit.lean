import SacredWaves

/-!
Audits every exported theorem across all five SacredWaves Lean 4 proof modules to verify exclusive reliance on standard axioms without sorry or custom axioms.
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

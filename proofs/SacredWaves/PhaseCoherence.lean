import Mathlib.Analysis.SpecialFunctions.Trigonometric.Basic
import Mathlib.Algebra.BigOperators.Group.Finset.Basic
import Mathlib.Tactic.Linarith
import Mathlib.Tactic.Positivity
import Mathlib.Tactic.Ring

/-!
# PhaseCoherence
Formalizes onset-locked instantaneous phase integration, telescoping phase accumulation,
unit-circle boundedness, and Lipschitz phase continuity under arbitrary stretch `α > 0`.
-/

namespace SacredWaves

open BigOperators

/-- Discrete instantaneous phase evolution `φ(n+1) = φ(n) + Δt * ω(n)`. -/
def phaseAt (φ₀ Δt : ℝ) (ω : ℕ → ℝ) : ℕ → ℝ
  | 0 => φ₀
  | n + 1 => phaseAt φ₀ Δt ω n + Δt * ω n

/-- Onset-anchored instantaneous phase evolution starting at onset frame `t₀`. -/
def trackPhase (t₀ : ℕ) (φ_onset Δt : ℝ) (ω : ℕ → ℝ) (n : ℕ) : ℝ :=
  if n ≤ t₀ then φ_onset else φ_onset + ∑ j ∈ Finset.range (n - t₀), Δt * ω (t₀ + j)

/-- Time-stretched instantaneous phase evolution under stretch factor `α > 0`. -/
noncomputable def stretchedPhase (φ₀ Δt α : ℝ) (ω : ℕ → ℝ) (n : ℕ) : ℝ :=
  phaseAt φ₀ (Δt / α) ω n

theorem phase_step_bounded (φ₀ Δt : ℝ) (ω : ℕ → ℝ) (n : ℕ) (hΔt : 0 ≤ Δt) :
    |phaseAt φ₀ Δt ω (n + 1) - phaseAt φ₀ Δt ω n| ≤ Δt * |ω n| := by
  simp only [phaseAt, add_sub_cancel_left]
  rw [abs_mul, abs_of_nonneg hΔt]

theorem phase_accumulator_telescope (φ₀ Δt : ℝ) (ω : ℕ → ℝ) (n : ℕ) :
    phaseAt φ₀ Δt ω n - φ₀ = ∑ j ∈ Finset.range n, Δt * ω j := by
  induction n with
  | zero => simp [phaseAt]
  | succ n ih =>
    rw [Finset.sum_range_succ, ← ih]
    simp [phaseAt]
    ring

theorem phase_unit_circle_bounded (φ : ℝ) :
    |Real.cos φ| ≤ 1 ∧ (Real.cos φ) ^ 2 + (Real.sin φ) ^ 2 = 1 :=
  ⟨Real.abs_cos_le_one φ, Real.cos_sq_add_sin_sq φ⟩

theorem onset_phase_alignment (t₀ : ℕ) (φ_onset Δt : ℝ) (ω : ℕ → ℝ) :
    trackPhase t₀ φ_onset Δt ω t₀ = φ_onset := by
  simp [trackPhase]

private lemma phaseAt_sub_eq_sum_range (φ₀ Δt : ℝ) (ω : ℕ → ℝ) {n m : ℕ} (hnm : n ≤ m) :
    phaseAt φ₀ Δt ω m - phaseAt φ₀ Δt ω n =
      ∑ j ∈ Finset.range (m - n), Δt * ω (n + j) := by
  obtain ⟨k, rfl⟩ := Nat.exists_eq_add_of_le hnm
  rw [Nat.add_sub_cancel_left]
  clear hnm
  induction k with
  | zero => simp
  | succ k ih =>
    rw [← Nat.add_assoc, Finset.sum_range_succ]
    have hstep : phaseAt φ₀ Δt ω (n + k + 1) - phaseAt φ₀ Δt ω n =
        (phaseAt φ₀ Δt ω (n + k) - phaseAt φ₀ Δt ω n) + Δt * ω (n + k) := by
      simp [phaseAt]
      ring
    rw [hstep, ih]

private lemma phaseAt_lipschitz_le (φ₀ Δt M : ℝ) (ω : ℕ → ℝ)
    (hΔt : 0 ≤ Δt) (hM : ∀ t, |ω t| ≤ M) {n m : ℕ} (hnm : n ≤ m) :
    |phaseAt φ₀ Δt ω m - phaseAt φ₀ Δt ω n| ≤ ((m : ℝ) - (n : ℝ)) * (Δt * M) := by
  rw [phaseAt_sub_eq_sum_range φ₀ Δt ω hnm]
  calc |∑ j ∈ Finset.range (m - n), Δt * ω (n + j)|
      ≤ ∑ j ∈ Finset.range (m - n), |Δt * ω (n + j)| := Finset.abs_sum_le_sum_abs _ _
    _ ≤ ∑ _j ∈ Finset.range (m - n), Δt * M := by
        refine Finset.sum_le_sum (fun j _ => ?_)
        rw [abs_mul, abs_of_nonneg hΔt]
        exact mul_le_mul_of_nonneg_left (hM (n + j)) hΔt
    _ = ((m - n : ℕ) : ℝ) * (Δt * M) := by
        rw [Finset.sum_const, Finset.card_range, nsmul_eq_mul]
    _ = ((m : ℝ) - (n : ℝ)) * (Δt * M) := by
        rw [Nat.cast_sub hnm]

theorem stretch_phase_continuity (φ₀ Δt α M : ℝ) (ω : ℕ → ℝ)
    (hΔt : 0 ≤ Δt) (hα : 0 < α) (hM : ∀ t, |ω t| ≤ M) (n m : ℕ) :
    |stretchedPhase φ₀ Δt α ω n - stretchedPhase φ₀ Δt α ω m| ≤
      (Δt / α) * M * |(n : ℝ) - (m : ℝ)| := by
  unfold stretchedPhase
  have hstep_pos : 0 ≤ Δt / α := div_nonneg hΔt (le_of_lt hα)
  rcases le_total n m with hnm | hmn
  · rw [abs_sub_comm (phaseAt φ₀ (Δt / α) ω n) (phaseAt φ₀ (Δt / α) ω m),
      abs_sub_comm (n : ℝ) (m : ℝ),
      abs_of_nonneg (sub_nonneg.mpr (Nat.cast_le.mpr hnm))]
    have h := phaseAt_lipschitz_le φ₀ (Δt / α) M ω hstep_pos hM hnm
    nlinarith
  · rw [abs_of_nonneg (sub_nonneg.mpr (Nat.cast_le.mpr hmn))]
    have h := phaseAt_lipschitz_le φ₀ (Δt / α) M ω hstep_pos hM hmn
    nlinarith

end SacredWaves

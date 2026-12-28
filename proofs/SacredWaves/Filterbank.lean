import Mathlib.Data.Fin.Basic
import Mathlib.Basic.Real.Basic
import Mathlib.Algebra.BigOperators.Group.Finset.Basic
import Mathlib.Algebra.BigOperators.Ring.Finset
import Mathlib.Algebra.Order.BigOperators.Group.Finset
import Mathlib.Tactic.Linarith
import Mathlib.Tactic.Ring

/-!
# Filterbank
Formalizes partition-of-unity perceptual filterbank reconstruction, energy conservation,
per-band energy bounds, and exact 3-morphology split identity.
-/

namespace SacredWaves

open BigOperators

section
variable {B K : ℕ}

theorem filterbank_perfect_reconstruction
    (w : Fin B → Fin K → ℝ) (x : Fin K → ℝ)
    (hpart : ∀ k : Fin K, ∑ b : Fin B, w b k = 1) :
    ∀ k : Fin K, ∑ b : Fin B, w b k * x k = x k := by
  intro k
  rw [← Finset.sum_mul, hpart k, one_mul]

theorem filterbank_energy_conservation
    (w : Fin B → Fin K → ℝ) (x : Fin K → ℝ)
    (hpart : ∀ k : Fin K, ∑ b : Fin B, w b k = 1) :
    ∑ b : Fin B, ∑ k : Fin K, w b k * (x k) ^ 2 = ∑ k : Fin K, (x k) ^ 2 := by
  rw [Finset.sum_comm]
  refine Finset.sum_congr rfl (fun k _ => ?_)
  rw [← Finset.sum_mul, hpart k, one_mul]

theorem filterbank_band_bounded
    (w : Fin B → Fin K → ℝ) (x : Fin K → ℝ)
    (hnonneg : ∀ b : Fin B, ∀ k : Fin K, 0 ≤ w b k)
    (hpart : ∀ k : Fin K, ∑ b : Fin B, w b k = 1) :
    ∀ b : Fin B, ∑ k : Fin K, (w b k) ^ 2 * (x k) ^ 2 ≤ ∑ k : Fin K, (x k) ^ 2 := by
  intro b
  refine Finset.sum_le_sum (fun k _ => ?_)
  have hle1 : w b k ≤ 1 := by
    calc w b k = ∑ b' ∈ ({b} : Finset (Fin B)), w b' k := by simp
      _ ≤ ∑ b' : Fin B, w b' k :=
          Finset.sum_le_sum_of_subset_of_nonneg (Finset.subset_univ _)
            (fun b' _ _ => hnonneg b' k)
      _ = 1 := hpart k
  have hsq : (w b k) ^ 2 ≤ 1 := by
    nlinarith [hnonneg b k]
  exact mul_le_of_le_one_left (sq_nonneg (x k)) hsq

theorem morphology_split_identity
    (t h d w : Fin B → Fin K → ℝ) (x : Fin K → ℝ)
    (hsplit : ∀ b : Fin B, ∀ k : Fin K, t b k + h b k + d b k = w b k * x k)
    (hpart : ∀ k : Fin K, ∑ b : Fin B, w b k = 1) :
    ∀ k : Fin K, ∑ b : Fin B, (t b k + h b k + d b k) = x k := by
  intro k
  simp_rw [hsplit _ k]
  exact filterbank_perfect_reconstruction w x hpart k

end

end SacredWaves

import Mathlib.Analysis.SpecialFunctions.Log.Base
import Mathlib.Analysis.SpecialFunctions.Pow.Real
import Mathlib.Tactic.Linarith
import Mathlib.Tactic.Positivity
import Mathlib.Tactic.Ring

/-!
# PerceptualScale
Formalizes the Glasberg–Moore ERB-rate coordinate transform, its exact inverse,
subadditivity on non-negative frequencies, and perceptual μ-law loudness bounds.
-/

namespace SacredWaves

/-- Glasberg–Moore ERB-rate scale `E(f) = 21.4 * log₁₀(0.00437 * f + 1)`. -/
noncomputable def erbFromHz (f : ℝ) : ℝ :=
  21.4 * Real.log (0.00437 * f + 1) / Real.log 10

/-- Inverse ERB-rate transform `f(E) = (10^(E / 21.4) - 1) / 0.00437`. -/
noncomputable def hzFromErb (e : ℝ) : ℝ :=
  ((10 : ℝ) ^ (e / 21.4) - 1) / 0.00437

/-- Perceptual μ-law loudness compression `L(μ, x) = log(1 + μ * x) / log(1 + μ)`. -/
noncomputable def loudnessMap (μ x : ℝ) : ℝ :=
  Real.log (1 + μ * x) / Real.log (1 + μ)

private lemma log_ten_pos : 0 < Real.log 10 :=
  Real.log_pos (by norm_num)

private lemma erb_arg_pos {f : ℝ} (hf : 0 ≤ f) : 0 < 0.00437 * f + 1 := by
  linarith

theorem erbFromHz_zero : erbFromHz 0 = 0 := by
  unfold erbFromHz
  simp

theorem erbFromHz_strictMono {f₁ f₂ : ℝ} (hf₁ : 0 ≤ f₁) (h : f₁ < f₂) :
    erbFromHz f₁ < erbFromHz f₂ := by
  unfold erbFromHz
  have harg₁ : 0 < 0.00437 * f₁ + 1 := erb_arg_pos hf₁
  have hlt : 0.00437 * f₁ + 1 < 0.00437 * f₂ + 1 := by linarith
  have hlog : Real.log (0.00437 * f₁ + 1) < Real.log (0.00437 * f₂ + 1) :=
    Real.log_lt_log harg₁ hlt
  have hmul : 21.4 * Real.log (0.00437 * f₁ + 1) < 21.4 * Real.log (0.00437 * f₂ + 1) :=
    mul_lt_mul_of_pos_left hlog (by norm_num)
  exact div_lt_div_of_pos_right hmul log_ten_pos

theorem hzFromErb_leftInverse {f : ℝ} (hf : 0 ≤ f) : hzFromErb (erbFromHz f) = f := by
  unfold hzFromErb erbFromHz
  have harg : 0 < 0.00437 * f + 1 := erb_arg_pos hf
  have hexp_arg : 21.4 * Real.log (0.00437 * f + 1) / Real.log 10 / 21.4 =
      Real.log (0.00437 * f + 1) / Real.log 10 := by
    ring
  rw [hexp_arg, Real.rpow_def_of_pos (by norm_num : (0 : ℝ) < 10)]
  have hlog_ne : Real.log 10 ≠ 0 := ne_of_gt log_ten_pos
  have hmul : Real.log 10 * (Real.log (0.00437 * f + 1) / Real.log 10) =
      Real.log (0.00437 * f + 1) := by
    field_simp [hlog_ne]
  rw [hmul, Real.exp_log harg]
  ring

theorem erbFromHz_rightInverse {e : ℝ} (_he : 0 ≤ e) : erbFromHz (hzFromErb e) = e := by
  unfold erbFromHz hzFromErb
  have harg : 0.00437 * (((10 : ℝ) ^ (e / 21.4) - 1) / 0.00437) + 1 =
      (10 : ℝ) ^ (e / 21.4) := by
    ring
  rw [harg, Real.rpow_def_of_pos (by norm_num : (0 : ℝ) < 10), Real.log_exp]
  have hlog_ne : Real.log 10 ≠ 0 := ne_of_gt log_ten_pos
  field_simp [hlog_ne]

theorem erbScale_subadditive_nonneg {f₁ f₂ : ℝ} (hf₁ : 0 ≤ f₁) (hf₂ : 0 ≤ f₂) :
    erbFromHz (f₁ + f₂) ≤ erbFromHz f₁ + erbFromHz f₂ := by
  unfold erbFromHz
  have ha : 0 < 0.00437 * f₁ + 1 := erb_arg_pos hf₁
  have hb : 0 < 0.00437 * f₂ + 1 := erb_arg_pos hf₂
  have hab : 0 < 0.00437 * (f₁ + f₂) + 1 := erb_arg_pos (add_nonneg hf₁ hf₂)
  have hprod : 0.00437 * (f₁ + f₂) + 1 ≤ (0.00437 * f₁ + 1) * (0.00437 * f₂ + 1) := by
    nlinarith
  have hlog : Real.log (0.00437 * (f₁ + f₂) + 1) ≤
      Real.log (0.00437 * f₁ + 1) + Real.log (0.00437 * f₂ + 1) := by
    rw [← Real.log_mul (ne_of_gt ha) (ne_of_gt hb)]
    exact Real.log_le_log hab hprod
  have hmul : 21.4 * Real.log (0.00437 * (f₁ + f₂) + 1) ≤
      21.4 * Real.log (0.00437 * f₁ + 1) + 21.4 * Real.log (0.00437 * f₂ + 1) := by
    linarith
  have hdiv : 21.4 * Real.log (0.00437 * (f₁ + f₂) + 1) / Real.log 10 ≤
      (21.4 * Real.log (0.00437 * f₁ + 1) + 21.4 * Real.log (0.00437 * f₂ + 1)) / Real.log 10 :=
    div_le_div_of_nonneg_right hmul (le_of_lt log_ten_pos)
  linarith [add_div (21.4 * Real.log (0.00437 * f₁ + 1))
    (21.4 * Real.log (0.00437 * f₂ + 1)) (Real.log 10)]

private lemma loudnessMap_mono_aux {μ x₁ x₂ : ℝ} (hμ : 0 < μ) (hx₁ : 0 ≤ x₁) (hx : x₁ ≤ x₂) :
    loudnessMap μ x₁ ≤ loudnessMap μ x₂ := by
  unfold loudnessMap
  have hden : 0 < Real.log (1 + μ) := Real.log_pos (by linarith)
  have harg₁ : 0 < 1 + μ * x₁ := by nlinarith
  have hle : 1 + μ * x₁ ≤ 1 + μ * x₂ := by nlinarith
  have hlog : Real.log (1 + μ * x₁) ≤ Real.log (1 + μ * x₂) := Real.log_le_log harg₁ hle
  exact div_le_div_of_nonneg_right hlog (le_of_lt hden)

theorem loudnessMap_unit_bounds {μ : ℝ} (hμ : 0 < μ) :
    (∀ {x : ℝ}, 0 ≤ x → x ≤ 1 → 0 ≤ loudnessMap μ x ∧ loudnessMap μ x ≤ 1) ∧
    (∀ {x₁ x₂ : ℝ}, 0 ≤ x₁ → x₁ ≤ x₂ → loudnessMap μ x₁ ≤ loudnessMap μ x₂) := by
  refine ⟨fun {x} hx0 hx1 => ?_, fun {x₁ x₂} hx₁ hx => loudnessMap_mono_aux hμ hx₁ hx⟩
  have hden_ne : Real.log (1 + μ) ≠ 0 := ne_of_gt (Real.log_pos (by linarith))
  have h0 : loudnessMap μ 0 = 0 := by
    unfold loudnessMap
    simp
  have h1 : loudnessMap μ 1 = 1 := by
    unfold loudnessMap
    simp [hden_ne]
  exact ⟨h0 ▸ loudnessMap_mono_aux hμ (le_refl 0) hx0,
    h1 ▸ loudnessMap_mono_aux hμ hx0 hx1⟩

end SacredWaves

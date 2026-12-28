import Mathlib.Analysis.SpecialFunctions.Trigonometric.Deriv
import Mathlib.Analysis.SpecialFunctions.Pow.Real
import Mathlib.Algebra.Order.Floor.Defs
import Mathlib.Tactic.Linarith
import Mathlib.Tactic.Positivity

/-!
Formalizes per-layer nonlinear bounds covering zero-DC bounded monotone saturation, bounded-gain dynamic compression, passive stepped fracture, and passive cross-layer ducking.
-/

namespace SacredWaves

/-- Smooth shifted hyperbolic tangent saturator (`c = 0.4 * asymmetry`). -/
noncomputable def asymmetricWarmth (d c x : ℝ) : ℝ :=
  if d ≤ 0 then x else (Real.tanh (d * x + c) - Real.tanh c) / (1 + |Real.tanh c|)

/-- Per-bucket dynamic compression with threshold `T`, ratio `R`, and makeup gain `M`. -/
noncomputable def bucketSqueeze (T R M x : ℝ) : ℝ :=
  if |x| ≤ T then M * x else M * (T + (|x| - T) / R) * (if 0 ≤ x then 1 else -1)

/-- Stepped digital lattice quantization toward zero with step size `Δ`. -/
noncomputable def steppedFracture (Δ x : ℝ) : ℝ :=
  if Δ ≤ 0 then x else (if 0 ≤ x then 1 else -1) * Δ * ↑(Int.floor (|x| / Δ))

/-- Passive transient-to-tonal ducking gain. -/
def transientDuckGain (duck x : ℝ) : ℝ :=
  (1 - duck) * x

private lemma abs_tanh_lt_one (y : ℝ) : |Real.tanh y| < 1 := by
  rw [Real.tanh_eq_sinh_div_cosh, abs_div]
  have hcosh_pos : 0 < Real.cosh y := Real.cosh_pos y
  rw [abs_of_pos hcosh_pos, div_lt_one hcosh_pos]
  rw [abs_lt]
  have hsq : Real.cosh y ^ 2 - Real.sinh y ^ 2 = 1 := Real.cosh_sq_sub_sinh_sq y
  constructor
  · nlinarith [Real.cosh_pos y]
  · nlinarith [Real.cosh_pos y]

private lemma strictMono_tanh : StrictMono Real.tanh := by
  intro a b hab
  rw [Real.tanh_eq_sinh_div_cosh, Real.tanh_eq_sinh_div_cosh]
  have ha : 0 < Real.cosh a := Real.cosh_pos a
  have hb : 0 < Real.cosh b := Real.cosh_pos b
  rw [div_lt_div_iff₀ ha hb]
  have hsub : Real.sinh b * Real.cosh a - Real.sinh a * Real.cosh b = Real.sinh (b - a) := by
    rw [Real.sinh_sub]; ring
  have hpos : 0 < Real.sinh (b - a) := by
    rw [Real.sinh_eq]
    have h1 : 1 < Real.exp (b - a) := Real.one_lt_exp_iff.mpr (sub_pos.mpr hab)
    have h2 : Real.exp (-(b - a)) < 1 := Real.exp_lt_one_iff.mpr (by linarith)
    linarith
  linarith

/-- Zero-DC guarantee: `asymmetricWarmth d c 0 = 0` for all drive `d` and bias `c`. -/
theorem warmth_zero_at_zero (d c : ℝ) : asymmetricWarmth d c 0 = 0 := by
  unfold asymmetricWarmth
  split_ifs <;> simp

/-- Strict unit-bound guarantee: for `0 < d`, `|asymmetricWarmth d c x| < 1`. -/
theorem warmth_strictly_bounded (d c x : ℝ) (hd : 0 < d) :
    |asymmetricWarmth d c x| < 1 := by
  unfold asymmetricWarmth
  simp only [not_le.mpr hd, ↓reduceIte]
  have hden : 0 < 1 + |Real.tanh c| := by positivity
  rw [abs_div, abs_of_pos hden, div_lt_one hden]
  have h1 : |Real.tanh (d * x + c)| < 1 := abs_tanh_lt_one (d * x + c)
  have htri : |Real.tanh (d * x + c) - Real.tanh c| ≤ |Real.tanh (d * x + c)| + |Real.tanh c| :=
    abs_sub _ _
  linarith

/-- Strict monotonicity of the saturator for positive drive `0 < d`. -/
theorem warmth_strictly_mono (d c x₁ x₂ : ℝ) (hd : 0 < d) (hx : x₁ < x₂) :
    asymmetricWarmth d c x₁ < asymmetricWarmth d c x₂ := by
  unfold asymmetricWarmth
  simp only [not_le.mpr hd, ↓reduceIte]
  have hden : 0 < 1 + |Real.tanh c| := by positivity
  rw [div_lt_div_iff_of_pos_right hden]
  have harg : d * x₁ + c < d * x₂ + c := by nlinarith
  linarith [strictMono_tanh harg]

/-- Bounded gain of per-bucket dynamic compression. -/
theorem squeeze_bounded_gain (T R M x : ℝ) (hT : 0 < T) (hR : 1 ≤ R) (hM : 0 ≤ M) :
    |bucketSqueeze T R M x| ≤ M * |x| := by
  unfold bucketSqueeze
  by_cases hle : |x| ≤ T
  · simp only [hle, ↓reduceIte, abs_mul, abs_of_nonneg hM, le_rfl]
  · rw [ite_eq_right_iff.mpr (fun h => absurd h hle)]
    have hxT : T < |x| := lt_of_not_ge hle
    have hRpos : 0 < R := by linarith
    have hsub_nonneg : 0 ≤ |x| - T := by linarith
    have hdiv_le : (|x| - T) / R ≤ |x| - T := div_le_self hsub_nonneg hR
    have hinner_nonneg : 0 ≤ T + (|x| - T) / R := by positivity
    have hsgn : |if 0 ≤ x then (1 : ℝ) else -1| = 1 := by
      split_ifs <;> norm_num
    rw [abs_mul, abs_mul, hsgn, mul_one, abs_of_nonneg hM, abs_of_nonneg hinner_nonneg]
    exact mul_le_mul_of_nonneg_left (by linarith) hM

/-- Stepped digital fracture is passive (`|Q(x)| ≤ |x|`) with step error at most `Δ`. -/
theorem fracture_passive_bound (Δ x : ℝ) (hΔ : 0 < Δ) :
    |steppedFracture Δ x| ≤ |x| ∧ |steppedFracture Δ x - x| ≤ Δ := by
  unfold steppedFracture
  simp only [not_le.mpr hΔ, ↓reduceIte]
  set n : ℤ := Int.floor (|x| / Δ)
  have hdiv_nonneg : 0 ≤ |x| / Δ := div_nonneg (abs_nonneg x) hΔ.le
  have hn_nonneg : (0 : ℝ) ≤ (n : ℝ) := by
    exact_mod_cast Int.floor_nonneg.mpr hdiv_nonneg
  have hn_le : (n : ℝ) ≤ |x| / Δ := Int.floor_le (|x| / Δ)
  have hlt_n1 : |x| / Δ < (n : ℝ) + 1 := Int.lt_floor_add_one (|x| / Δ)
  have hΔn_nonneg : 0 ≤ Δ * (n : ℝ) := mul_nonneg hΔ.le hn_nonneg
  have hΔn_le : Δ * (n : ℝ) ≤ |x| := by
    have := mul_le_mul_of_nonneg_left hn_le hΔ.le
    rwa [mul_div_cancel₀ _ hΔ.ne'] at this
  have hdiff_lt : |x| - Δ * (n : ℝ) < Δ := by
    have := mul_lt_mul_of_pos_left hlt_n1 hΔ
    rw [mul_div_cancel₀ _ hΔ.ne'] at this
    linarith
  have hsgn_abs : |if 0 ≤ x then (1 : ℝ) else -1| = 1 := by
    split_ifs <;> norm_num
  constructor
  · rw [mul_assoc, abs_mul, hsgn_abs, one_mul, abs_of_nonneg hΔn_nonneg]
    exact hΔn_le
  · have hfactor : (if 0 ≤ x then (1 : ℝ) else -1) * Δ * (n : ℝ) - x =
        (if 0 ≤ x then (1 : ℝ) else -1) * (Δ * (n : ℝ) - |x|) := by
      split_ifs with hx
      · rw [abs_of_nonneg hx]; ring
      · rw [abs_of_neg (not_le.mp hx)]; ring
    rw [hfactor, abs_mul, hsgn_abs, one_mul, abs_sub_comm, abs_of_nonneg (by linarith)]
    exact hdiff_lt.le

/-- Passive cross-layer ducking keeps signal magnitude bounded by `|x|`. -/
theorem coupled_layer_finite_bound (duck x : ℝ) (h0 : 0 ≤ duck) (h1 : duck ≤ 1) :
    |transientDuckGain duck x| ≤ |x| := by
  unfold transientDuckGain
  have h1d_nonneg : 0 ≤ 1 - duck := by linarith
  rw [abs_mul, abs_of_nonneg h1d_nonneg]
  nlinarith [abs_nonneg x]

/-- Floor-clamped transient-to-layer ducking envelope `max 0.15 (1 - 0.85 * d * e)`. -/
noncomputable def transientDuckEnvelope (d e : ℝ) : ℝ :=
  max 0.15 (1 - 0.85 * d * e)

/-- Floor-clamped ducking envelope stays bounded within `[0.15, 1]`. -/
theorem transientDuckEnvelope_bounded (d e : ℝ)
    (hd0 : 0 ≤ d) (hd1 : d ≤ 1) (he0 : 0 ≤ e) (he1 : e ≤ 1) :
    (0.15 : ℝ) ≤ transientDuckEnvelope d e ∧ transientDuckEnvelope d e ≤ 1 := by
  unfold transientDuckEnvelope
  have hde_nonneg : 0 ≤ d * e := mul_nonneg hd0 he0
  have hde_le_one : d * e ≤ 1 :=
    calc
      d * e ≤ 1 * e := mul_le_mul_of_nonneg_right hd1 he0
      _ ≤ 1 := by linarith
  constructor
  · exact le_max_left 0.15 (1 - 0.85 * d * e)
  · exact max_le (by norm_num) (by linarith)

/-- Nearest-lattice digital quantization with step size `Δ`. -/
noncomputable def nearestFracture (Δ x : ℝ) : ℝ :=
  if Δ ≤ 0 then x else Δ * ↑(Int.floor (x / Δ + 1 / 2))

/-- Nearest-lattice quantization incurs error at most `Δ / 2` for `0 < Δ`. -/
theorem nearestFracture_error_bound (Δ x : ℝ) (hΔ : 0 < Δ) :
    |nearestFracture Δ x - x| ≤ Δ / 2 := by
  unfold nearestFracture
  simp only [not_le.mpr hΔ, ↓reduceIte]
  set n : ℤ := Int.floor (x / Δ + 1 / 2)
  have hn_le : (n : ℝ) ≤ x / Δ + 1 / 2 := Int.floor_le (x / Δ + 1 / 2)
  have hlt_n1 : x / Δ + 1 / 2 < (n : ℝ) + 1 := Int.lt_floor_add_one (x / Δ + 1 / 2)
  have hdiff_abs : |(n : ℝ) - x / Δ| ≤ 1 / 2 := abs_sub_le_iff.mpr ⟨by linarith, by linarith⟩
  have hrewrite : Δ * (n : ℝ) - x = Δ * ((n : ℝ) - x / Δ) := by
    field_simp [hΔ.ne']
  rw [hrewrite, abs_mul, abs_of_pos hΔ]
  nlinarith

/-- Smooth algebraic soft-clipper `x / (1 + |x| ^ p) ^ (1 / p)` used in unity-slope audio warmth. -/
noncomputable def algebraicClip (p x : ℝ) : ℝ :=
  x / (1 + |x| ^ p) ^ (1 / p)

/-- Unity-slope audio-layer saturator matching `nonlinear_chamber::apply_audio_warmth`. -/
noncomputable def audioWarmth (d c x : ℝ) : ℝ :=
  if d ≤ 0 then x
  else
    let p := 2 + 2 / min (max d (1 / 1000)) 1
    let beta := d / (d + 1 / 4)
    (1 - beta) * algebraicClip p x + beta * asymmetricWarmth (1 + d) c x

/-- Zero-DC guarantee: `audioWarmth d c 0 = 0` for all drive `d` and asymmetry bias `c`. -/
theorem audioWarmth_zero_at_zero (d c : ℝ) : audioWarmth d c 0 = 0 := by
  unfold audioWarmth
  split_ifs
  · rfl
  · simp only [algebraicClip, zero_div, mul_zero, zero_add]
    rw [warmth_zero_at_zero, mul_zero]

private lemma abs_algebraicClip_lt_one {p x : ℝ} (hp : 0 < p) :
    |algebraicClip p x| < 1 := by
  unfold algebraicClip
  have hpow_nonneg : 0 ≤ |x| ^ p := Real.rpow_nonneg (abs_nonneg x) p
  have hbase_pos : 0 < 1 + |x| ^ p := by linarith
  have hden_pos : 0 < (1 + |x| ^ p) ^ (1 / p) := Real.rpow_pos_of_pos hbase_pos (1 / p)
  rw [abs_div, abs_of_pos hden_pos, div_lt_one hden_pos]
  have hexp_pos : 0 < 1 / p := div_pos zero_lt_one hp
  have hlt_pow : (|x| ^ p) ^ (1 / p) < (1 + |x| ^ p) ^ (1 / p) :=
    Real.rpow_lt_rpow hpow_nonneg (by linarith) hexp_pos
  have hcancel : (|x| ^ p) ^ (1 / p) = |x| := by
    rw [← Real.rpow_mul (abs_nonneg x), mul_one_div_cancel hp.ne', Real.rpow_one]
  rwa [hcancel] at hlt_pow

/-- Strict unit-bound guarantee: for `0 < d`, `|audioWarmth d c x| < 1`. -/
theorem audioWarmth_bounded (d c x : ℝ) (hd : 0 < d) : |audioWarmth d c x| < 1 := by
  unfold audioWarmth
  simp only [not_le.mpr hd, ↓reduceIte]
  set m : ℝ := min (max d (1 / 1000)) 1
  have hm_pos : 0 < m := lt_min (lt_of_lt_of_le (by norm_num) (le_max_right d (1 / 1000))) zero_lt_one
  have hp_pos : 0 < 2 + 2 / m := by positivity
  set beta : ℝ := d / (d + 1 / 4)
  have hden_pos : 0 < d + 1 / 4 := by linarith
  have hbeta_pos : 0 < beta := div_pos hd hden_pos
  have hbeta_lt_one : beta < 1 := (div_lt_one hden_pos).mpr (by linarith)
  have h1mb_pos : 0 < 1 - beta := by linarith
  have hclip : |algebraicClip (2 + 2 / m) x| < 1 := abs_algebraicClip_lt_one hp_pos
  have hwarm : |asymmetricWarmth (1 + d) c x| < 1 := warmth_strictly_bounded (1 + d) c x (by linarith)
  have htri :
      |(1 - beta) * algebraicClip (2 + 2 / m) x + beta * asymmetricWarmth (1 + d) c x| ≤
        |(1 - beta) * algebraicClip (2 + 2 / m) x| + |beta * asymmetricWarmth (1 + d) c x| :=
    abs_add_le _ _
  rw [abs_mul, abs_mul, abs_of_pos h1mb_pos, abs_of_pos hbeta_pos] at htri
  have hterm1 : (1 - beta) * |algebraicClip (2 + 2 / m) x| < (1 - beta) * 1 :=
    mul_lt_mul_of_pos_left hclip h1mb_pos
  have hterm2 : beta * |asymmetricWarmth (1 + d) c x| < beta * 1 :=
    mul_lt_mul_of_pos_left hwarm hbeta_pos
  linarith

end SacredWaves

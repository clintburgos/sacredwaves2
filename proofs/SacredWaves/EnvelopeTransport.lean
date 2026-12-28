import Mathlib.Analysis.SpecialFunctions.Log.Basic
import Mathlib.Algebra.BigOperators.Group.Finset.Basic
import Mathlib.Algebra.Order.BigOperators.Group.Finset
import Mathlib.Data.Fin.Basic
import Mathlib.Tactic.FieldSimp
import Mathlib.Tactic.Linarith
import Mathlib.Tactic.Positivity
import Mathlib.Tactic.Ring

/-!
# EnvelopeTransport

Formalizes Phase 3 & Phase 4 envelope transport and psychoacoustic invariants:
- `envelopeLerp`: linear blend of discrete probability envelopes conserving mass `1` and nonnegativity.
- `quantilePushforward`: McCann quantile-displacement pushforward conserving mass `1` and nonnegativity.
- `displaceQuant` / `W1Quant`: constant-speed `W1` transport in quantile space.
- `plompLeveltRoughness`: normalized critical-band Plomp-Levelt roughness kernel bounded in `[0, 1]`.
- `subLockFrequency`: `<100 Hz` sub-bass zero-drift fundamental preservation.
-/

namespace SacredWaves

open BigOperators

/-- Linear interpolation between discrete spectral envelopes on `B` perceptual bands. -/
def envelopeLerp {B : ℕ} (p q : Fin B → ℝ) (t : ℝ) (b : Fin B) : ℝ :=
  (1 - t) * p b + t * q b

/-- McCann quantile displacement interpolation on `M` sorted quantile coordinates. -/
def displaceQuant {M : ℕ} (t : ℝ) (a b : Fin M → ℝ) (i : Fin M) : ℝ :=
  (1 - t) * a i + t * b i

/-- 1-Wasserstein distance between `M`-point quantile vectors. -/
def W1Quant {M : ℕ} (a b : Fin M → ℝ) : ℝ :=
  ∑ i : Fin M, |a i - b i|

/-- Discrete pushforward histogram of quantile-interpolated atoms onto `N` perceptual bands. -/
noncomputable def quantilePushforward {M N : ℕ} (bin : ℝ → Fin N)
    (a b : Fin M → ℝ) (t : ℝ) (k : Fin N) : ℝ :=
  (M : ℝ)⁻¹ * ((Finset.univ.filter (fun i : Fin M => bin (displaceQuant t a b i) = k)).card : ℝ)

/-- Exact peak of the unnormalized Plomp-Levelt difference `exp(-0.84*u) - exp(-1.38*u)`. -/
noncomputable def roughnessMax : ℝ :=
  Real.exp (-0.84 * (Real.log (1.38 / 0.84) / 0.54)) -
    Real.exp (-1.38 * (Real.log (1.38 / 0.84) / 0.54))

/-- Normalized Plomp-Levelt sensory roughness kernel (`s = 3.68`) in ERB difference `dE`. -/
noncomputable def plompLeveltRoughness (dE : ℝ) : ℝ :=
  if dE ≤ 0 then 0
  else (Real.exp (-0.84 * 3.68 * dE) - Real.exp (-1.38 * 3.68 * dE)) / roughnessMax

/-- Sub-bass lock frequency update below `cutoff` Hz. -/
noncomputable def subLockFrequency (cutoff strength f0 drift : ℝ) : ℝ :=
  if f0 < cutoff then f0 + (1 - strength) * drift else f0 + drift

/-- Linear envelope interpolation preserves nonnegativity and unit total mass for `t ∈ [0, 1]`. -/
theorem envelope_lerp_mass_conserved {B : ℕ} (p q : Fin B → ℝ) (t : ℝ)
    (hp0 : ∀ b, 0 ≤ p b) (hq0 : ∀ b, 0 ≤ q b)
    (hp1 : ∑ b, p b = 1) (hq1 : ∑ b, q b = 1)
    (ht0 : 0 ≤ t) (ht1 : t ≤ 1) :
    (∀ b, 0 ≤ envelopeLerp p q t b) ∧ ∑ b, envelopeLerp p q t b = 1 := by
  constructor
  · intro b
    unfold envelopeLerp
    have h1t : 0 ≤ 1 - t := by linarith
    exact add_nonneg (mul_nonneg h1t (hp0 b)) (mul_nonneg ht0 (hq0 b))
  · unfold envelopeLerp
    simp_rw [Finset.sum_add_distrib, ← Finset.mul_sum]
    rw [hp1, hq1]
    ring

/-- Quantile-displacement pushforward distribution is nonnegative and sums to `1`. -/
theorem quantile_transport_mass_conserved {M N : ℕ} (hM : 0 < M)
    (bin : ℝ → Fin N) (a b : Fin M → ℝ) (t : ℝ) :
    (∀ k, 0 ≤ quantilePushforward bin a b t k) ∧
      ∑ k : Fin N, quantilePushforward bin a b t k = 1 := by
  constructor
  · intro k
    unfold quantilePushforward
    positivity
  · unfold quantilePushforward
    rw [← Finset.mul_sum]
    have hpart : (∑ k : Fin N,
        ((Finset.univ.filter (fun i : Fin M => bin (displaceQuant t a b i) = k)).card : ℝ)) =
        (M : ℝ) := by
      norm_cast
      have hcard := Finset.card_eq_sum_card_fiberwise
        (f := fun i : Fin M => bin (displaceQuant t a b i))
        (s := (Finset.univ : Finset (Fin M))) (t := (Finset.univ : Finset (Fin N)))
        (fun i _ => Finset.mem_univ _)
      simp only [Finset.card_univ, Fintype.card_fin] at hcard
      exact hcard.symm
    rw [hpart]
    have hMne : (M : ℝ) ≠ 0 := Nat.cast_ne_zero.mpr (by omega)
    field_simp [hMne]

/-- Constant-speed `W1` geodesic property along quantile displacement interpolation. -/
theorem envelope_transport_constant_speed {M : ℕ} (t : ℝ) (a b : Fin M → ℝ)
    (ht0 : 0 ≤ t) (_ht1 : t ≤ 1) :
    W1Quant a (displaceQuant t a b) = t * W1Quant a b := by
  unfold W1Quant displaceQuant
  have hterm : ∀ i : Fin M, |a i - ((1 - t) * a i + t * b i)| = t * |a i - b i| := by
    intro i
    have heq : a i - ((1 - t) * a i + t * b i) = t * (a i - b i) := by ring
    rw [heq, abs_mul, abs_of_nonneg ht0]
  simp_rw [hterm, ← Finset.mul_sum]

private lemma mul_geom_sum_eq (u : ℝ) : ∀ n : ℕ,
    (u - 1) * ∑ k ∈ Finset.range n, u ^ k = u ^ n - 1
  | 0 => by simp
  | n + 1 => by
    rw [Finset.sum_range_succ, mul_add, mul_geom_sum_eq u n]
    ring

private lemma young_14_23 {u : ℝ} (hu : 0 ≤ u) :
    23 * u ^ 14 ≤ 14 * u ^ 23 + 9 := by
  have hterm : ∀ i ∈ Finset.range 9, ∀ j ∈ Finset.range 14,
      0 ≤ (u - 1) * (u ^ (14 + i) - u ^ j) := by
    intro i _ j hj
    have hjlt : j ≤ 14 + i := by
      have := Finset.mem_range.mp hj
      omega
    rcases le_total 1 u with h1u | hu1
    · exact mul_nonneg (by linarith) (sub_nonneg.mpr (pow_le_pow_right₀ h1u hjlt))
    · exact mul_nonneg_of_nonpos_of_nonpos (by linarith)
        (sub_nonpos.mpr (pow_le_pow_of_le_one hu hu1 hjlt))
  have hsum_nonneg : 0 ≤ (u - 1) *
      ∑ i ∈ Finset.range 9, ∑ j ∈ Finset.range 14, (u ^ (14 + i) - u ^ j) := by
    rw [Finset.mul_sum]
    refine Finset.sum_nonneg (fun i hi => ?_)
    rw [Finset.mul_sum]
    exact Finset.sum_nonneg (fun j hj => hterm i hi j hj)
  have hid : (u - 1) * ∑ i ∈ Finset.range 9, ∑ j ∈ Finset.range 14, (u ^ (14 + i) - u ^ j) =
      14 * u ^ 23 - 23 * u ^ 14 + 9 := by
    have hinner : ∑ i ∈ Finset.range 9, ∑ j ∈ Finset.range 14, (u ^ (14 + i) - u ^ j) =
        14 * u ^ 14 * ∑ i ∈ Finset.range 9, u ^ i - 9 * ∑ j ∈ Finset.range 14, u ^ j := by
      simp_rw [Finset.sum_sub_distrib, Finset.sum_const, Finset.card_range, nsmul_eq_mul]
      have hpow : ∑ i ∈ Finset.range 9, (14 : ℝ) * u ^ (14 + i) =
          14 * u ^ 14 * ∑ i ∈ Finset.range 9, u ^ i := by
        rw [Finset.mul_sum]
        refine Finset.sum_congr rfl (fun i _ => ?_)
        rw [pow_add]; ring
      norm_cast at hpow ⊢
      rw [hpow]
    rw [hinner, mul_sub]
    have hg9 : (u - 1) * ∑ i ∈ Finset.range 9, u ^ i = u ^ 9 - 1 :=
      mul_geom_sum_eq u 9
    have hg14 : (u - 1) * ∑ j ∈ Finset.range 14, u ^ j = u ^ 14 - 1 :=
      mul_geom_sum_eq u 14
    calc (u - 1) * (14 * u ^ 14 * ∑ i ∈ Finset.range 9, u ^ i) -
          (u - 1) * (9 * ∑ j ∈ Finset.range 14, u ^ j)
        = 14 * u ^ 14 * ((u - 1) * ∑ i ∈ Finset.range 9, u ^ i) -
          9 * ((u - 1) * ∑ j ∈ Finset.range 14, u ^ j) := by ring
      _ = 14 * u ^ 14 * (u ^ 9 - 1) - 9 * (u ^ 14 - 1) := by rw [hg9, hg14]
      _ = 14 * u ^ 23 - 23 * u ^ 14 + 9 := by ring
  linarith

/-- Normalized Plomp-Levelt roughness vanishes at `0` and stays in `[0, 1]` for `dE ≥ 0`. -/
theorem plomp_levelt_roughness_bounded :
    plompLeveltRoughness 0 = 0 ∧
      ∀ dE : ℝ, 0 ≤ dE → 0 ≤ plompLeveltRoughness dE ∧ plompLeveltRoughness dE ≤ 1 := by
  set uStar : ℝ := Real.log (1.38 / 0.84) / 0.54
  set w0 : ℝ := Real.exp (-0.06 * uStar)
  have hw0_pos : 0 < w0 := Real.exp_pos _
  have hw0_14 : Real.exp (-0.84 * uStar) = w0 ^ 14 := by
    have harg : (-0.84 : ℝ) * uStar = ((14 : ℕ) : ℝ) * (-0.06 * uStar) := by norm_num; ring
    rw [harg, Real.exp_nat_mul]
  have hw0_23 : Real.exp (-1.38 * uStar) = w0 ^ 23 := by
    have harg : (-1.38 : ℝ) * uStar = ((23 : ℕ) : ℝ) * (-0.06 * uStar) := by norm_num; ring
    rw [harg, Real.exp_nat_mul]
  have hw0_9 : w0 ^ 9 = 14 / 23 := by
    have harg : ((9 : ℕ) : ℝ) * (-0.06 * uStar) = -Real.log (1.38 / 0.84) := by
      dsimp [uStar]
      norm_num
      ring
    rw [← Real.exp_nat_mul, harg, Real.exp_neg, Real.exp_log (by norm_num)]
    norm_num
  have hrmax_eq : roughnessMax = w0 ^ 14 - w0 ^ 23 := by
    unfold roughnessMax
    rw [hw0_14, hw0_23]
  have hrmax_pos : 0 < roughnessMax := by
    rw [hrmax_eq]
    have hpow23 : w0 ^ 23 = w0 ^ 14 * w0 ^ 9 := by ring
    rw [hpow23, hw0_9]
    have hw0_14_pos : 0 < w0 ^ 14 := pow_pos hw0_pos 14
    nlinarith
  refine ⟨by unfold plompLeveltRoughness; simp, fun dE hdE => ?_⟩
  unfold plompLeveltRoughness
  split_ifs with hle
  · exact ⟨le_rfl, zero_le_one⟩
  · have hdE_pos : 0 < dE := lt_of_not_ge hle
    set w : ℝ := Real.exp (-0.06 * 3.68 * dE)
    have hw_pos : 0 < w := Real.exp_pos _
    have hw_le1 : w ≤ 1 := by
      rw [Real.exp_le_one_iff]
      nlinarith
    have hw_14 : Real.exp (-0.84 * 3.68 * dE) = w ^ 14 := by
      have harg : (-0.84 : ℝ) * 3.68 * dE = ((14 : ℕ) : ℝ) * (-0.06 * 3.68 * dE) := by
        norm_num; ring
      rw [harg, Real.exp_nat_mul]
    have hw_23 : Real.exp (-1.38 * 3.68 * dE) = w ^ 23 := by
      have harg : (-1.38 : ℝ) * 3.68 * dE = ((23 : ℕ) : ℝ) * (-0.06 * 3.68 * dE) := by
        norm_num; ring
      rw [harg, Real.exp_nat_mul]
    rw [hw_14, hw_23]
    constructor
    · refine div_nonneg ?_ hrmax_pos.le
      have hle23 : w ^ 23 ≤ w ^ 14 := pow_le_pow_of_le_one hw_pos.le hw_le1 (by omega)
      linarith
    · rw [div_le_one hrmax_pos, hrmax_eq]
      have hu : 0 ≤ w / w0 := div_nonneg hw_pos.le hw0_pos.le
      have hy := young_14_23 hu
      have hw_eq : w = w0 * (w / w0) := (mul_div_cancel₀ w hw0_pos.ne').symm
      have hw14_eq : w ^ 14 = w0 ^ 14 * (w / w0) ^ 14 := by
        calc w ^ 14 = (w0 * (w / w0)) ^ 14 := by rw [← hw_eq]
          _ = w0 ^ 14 * (w / w0) ^ 14 := by ring
      have hw23_eq : w ^ 23 = w0 ^ 23 * (w / w0) ^ 23 := by
        calc w ^ 23 = (w0 * (w / w0)) ^ 23 := by rw [← hw_eq]
          _ = w0 ^ 23 * (w / w0) ^ 23 := by ring
      have hpow23_0 : w0 ^ 23 = w0 ^ 14 * (14 / 23) := by
        calc w0 ^ 23 = w0 ^ 14 * w0 ^ 9 := by ring
          _ = w0 ^ 14 * (14 / 23) := by rw [hw0_9]
      have hw0_14_pos : 0 < w0 ^ 14 := pow_pos hw0_pos 14
      have hscaled : w0 ^ 14 * (23 * (w / w0) ^ 14) ≤ w0 ^ 14 * (14 * (w / w0) ^ 23 + 9) :=
        mul_le_mul_of_nonneg_left hy hw0_14_pos.le
      have h1 : 23 * w ^ 14 = w0 ^ 14 * (23 * (w / w0) ^ 14) := by rw [hw14_eq]; ring
      have h2 : 23 * w ^ 23 + 9 * w0 ^ 14 = w0 ^ 14 * (14 * (w / w0) ^ 23 + 9) := by
        rw [hw23_eq, hpow23_0]; ring
      have h3 : 23 * (w0 ^ 14 - w0 ^ 23) = 9 * w0 ^ 14 := by
        rw [hpow23_0]; ring
      linarith

/-- Sub-bass lock below `cutoff` Hz with unit strength eliminates drift and preserves `f0`. -/
theorem sub_lock_preserves_fundamental (cutoff strength f0 drift : ℝ)
    (hf : f0 < cutoff) (hs : strength = 1) :
    subLockFrequency cutoff strength f0 drift = f0 := by
  unfold subLockFrequency
  simp only [hf, ↓reduceIte, hs]
  ring

end SacredWaves

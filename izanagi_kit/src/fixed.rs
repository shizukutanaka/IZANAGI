//! Q16.16 fixed-point scalar.
//!
//! Gameplay/simulation math that must replay bit-identically across CPUs,
//! compilers and OSes cannot use `f32`/`f64`: IEEE results are deterministic
//! per-binary but not reproducible across targets (arxiv/Gaffer/lockstep
//! literature). Fixed-point integer math sidesteps this entirely. Use this for
//! positions, velocities, and anything that feeds the world hash / replay.
//!
//! Range: ±32767.99998, resolution 1/65536. Arithmetic uses i64 intermediates
//! to avoid overflow on multiply/divide.
//!
//! # Why `i64` intermediates are exactly enough
//!
//! A wider intermediate (`i128`) is sometimes proposed for fixed-point
//! multiply. Here it would be pure overhead, because the value is a Q16.16
//! stored in an `i32` and the bound is provable by counting bits:
//!
//! - **Multiply** widens both raw operands to `i64` before multiplying. With
//!   `|raw| ≤ 2³¹`, the exact product satisfies `|a·b| ≤ 2⁶²`, which is inside
//!   `i64::MAX = 2⁶³ − 1`. The extreme case `i32::MIN · i32::MIN = 2⁶²` is the
//!   worst input that exists, and it still fits with a bit to spare.
//! - **Divide** shifts the widened numerator left by 16 first: `|raw << 16| ≤
//!   2⁴⁷`, sixteen orders of magnitude below the `i64` ceiling. The one way an
//!   `i64` division can overflow — `i64::MIN / -1` — is unreachable, since the
//!   numerator never approaches `i64::MIN`.
//!
//! So the `i64` intermediate cannot overflow for **any** pair of `Fixed`
//! values, and saturation is decided solely by the internal `from_wide` clamp
//! applied to the *result*. Widening to `i128` would change no output and
//! only cost speed. `test_mul_i64_intermediate_cannot_overflow` and
//! `test_div_i64_intermediate_cannot_overflow` machine-check the bound with
//! `checked_mul`/`checked_shl` at the sign extremes.
//!
//! # Rounding
//!
//! The unsuffixed operations have no configurable rounding mode; each has
//! one fixed, deterministic behaviour, documented here so callers can
//! reason about the last bit. (An opt-in per-call mode exists — see the end
//! of this section — but the unsuffixed behaviour itself never changes:
//! the pinned-hash simulation depends on it.) The behaviours differ
//! between multiply and divide because each uses the cheapest correct
//! integer primitive, and the two primitives round negatives differently:
//!
//! - [`mul`](Fixed::mul) shifts the 64-bit product right by 16
//!   (`product >> 16`). An **arithmetic** right shift **floors toward −∞**, so
//!   a fractional negative product rounds *down* (e.g. raw `1 × -1` yields raw
//!   `-1`, not `0`).
//! - [`div`](Fixed::div) and [`from_ratio`](Fixed::from_ratio) use integer
//!   division (`(a << 16) / b`), which in Rust **truncates toward zero**, so a
//!   fractional negative quotient rounds *up* toward zero (e.g. `-1 / 3`
//!   yields raw `-21845`, i.e. `-0.33332`, not the floored `-21846`).
//! - [`to_int_trunc`](Fixed::to_int_trunc) truncates toward −∞ (it is a bare
//!   `>> 16`); [`round`](Fixed::round) rounds to nearest with ties going toward
//!   +∞ (`0.5 → 1`, `-0.5 → 0`); [`floor`](Fixed::floor) and
//!   [`mid`](Fixed::mid) also floor toward −∞.
//!
//! For non-negative operands every operation above coincides (floor,
//! truncate-toward-zero, and round-down are all the same), so the distinction
//! only matters for negative values. The exact behaviours are pinned by the
//! `test_mul_rounds_toward_negative_infinity`, `test_div_truncates_toward_zero`,
//! and `test_from_ratio_truncates_toward_zero_like_div` regression tests below.
//!
//! Callers who need a different last bit can opt in per call with
//! [`RoundingMode`] via [`mul_with_rounding`](Fixed::mul_with_rounding) and
//! [`div_with_rounding`](Fixed::div_with_rounding):
//! [`RoundingMode::Truncate`] reproduces the unsuffixed behaviour above
//! bit-for-bit, and [`RoundingMode::RoundHalfToEven`] rounds the exact
//! result to the nearest representable value, exact halves going to the
//! even neighbour.

const FRAC_BITS: u32 = 16;
const ONE: i32 = 1 << FRAC_BITS;

// --- Transcendental constants (Q16.16), all integer literals so the bit pattern
// is identical on every target. Deriving them from `f64` at runtime would
// reintroduce the cross-platform variance this module exists to avoid.
/// π in Q16.16 (3.14159265 · 2¹⁶ ≈ 205887).
const PI: i32 = 205887;
/// 2π in Q16.16.
const TWO_PI: i32 = 411774;
/// π/2 in Q16.16.
const HALF_PI: i32 = 102944;
/// The CORDIC scaling constant K = 1/A ≈ 0.60725293, where A ≈ 1.64676 is the
/// pseudo-rotation gain (A = Π√(1+2⁻²ⁱ)). Seeding the rotation-mode x with K
/// cancels the gain so the final (x, y) read out as (cos, sin) directly.
const CORDIC_K: i32 = 39797;
/// atan(2⁻ⁱ) in Q16.16 for i = 0..16. Σ ≈ 114246 (≈1.7433 rad) bounds the
/// rotation/vectoring convergence range, which comfortably covers ±π/2.
const CORDIC_ATAN: [i32; 16] = [
    51472, 30386, 16055, 8149, 4091, 2047, 1024, 512, 256, 128, 64, 32, 16, 8, 4, 2,
];

/// `2^(2⁻ⁱ)` in Q16.16 for i = 1..=16 — the factors [`Fixed::exp2`] multiplies
/// in for each set fraction bit (bit 15 ↔ `2^0.5` … bit 0 ↔ `2^(1/65536)`).
/// Integer literals so the bit pattern is identical on every target; deriving
/// them from `f64` would reintroduce the cross-platform variance this module
/// exists to avoid.
const EXP2_FRAC: [u32; 16] = [
    92682, 77936, 71468, 68438, 66971, 66250, 65892, 65714, 65625, 65580, 65558, 65547, 65542,
    65539, 65537, 65537,
];

/// ln 2 in Q16.16 (0.6931472 · 2¹⁶ ≈ 45426) — converts [`Fixed::log2`] to
/// [`Fixed::ln`].
const LN2_RAW: i32 = 45426;

/// log₂ e in Q16.16 (1.4426950 · 2¹⁶ ≈ 94548) — converts [`Fixed::exp`] to
/// [`Fixed::exp2`].
const LOG2E_RAW: i32 = 94548;

// Index directly by the top 12 bits (normalization leaves 0..1024 unused).
// At each bucket's midpoint c = (2*prefix + 1) * 2^19, store
// ceil(2^46 / sqrt(c)): the smallest s with s² * (2*prefix + 1) >= 2^73.
const ROOT_SLOPES: [u32; 4096] = {
    let mut slopes = [0; 4096];
    let mut prefix = 1024;
    while prefix < slopes.len() {
        let mut lo = 1_u128 << 30;
        let mut hi = 1_u128 << 31;
        while lo < hi {
            let mid = (lo + hi) / 2;
            if mid * mid * ((2 * prefix + 1) as u128) < 1_u128 << 73 {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        slopes[prefix] = lo as u32;
        prefix += 1;
    }
    slopes
};

/// Floor of the square root of `n` using an integer tangent estimate.
/// (`u64::isqrt` stabilised in 1.84, past this crate's 1.75 MSRV.)
///
/// Shared by `geometry::isqrt` — keep this the crate's single integer-square-
/// root implementation.
#[inline(always)]
pub(crate) fn isqrt_u64(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    // Normalize x = (n << shift) / 2^32, with 2^30 <= x < 2^32.
    let shift = n.leading_zeros() & !1;
    let floor_x = (n << shift) >> 32;
    let prefix = floor_x >> 20;
    let c = (2 * prefix + 1) << 19;
    // The tangent (x+c)/(2 sqrt(c)) bounds sqrt(x) from above.
    // Round x and the slope up; floor_x+1+c <= 2^33 and slope < 2^31.
    let slope = u64::from(ROOT_SLOPES[prefix as usize]);
    // The product scales the tangent by 2^47; sqrt(n) = sqrt(x) * 2^(16-shift/2).
    let seed = ((floor_x + 1 + c) * slope) >> (31 + shift / 2);
    // |sqrt(c)-sqrt(x)| <= 2^19 / 2^16 = 8. The tangent overshoots
    // by at most 8²/(2 sqrt(c)) <= 2^-10. Rounding x and the slope
    // adds at most 2^-16 + 2^33 / 2^47 before scaling.
    // For n < 2^48 the scale is at most 256, so the error is below one.
    if n < 1 << 48 {
        return seed - u64::from(seed * seed > n);
    }
    // For wider inputs the relative error is below 2^-24. One Newton
    // step squares and halves that bound, leaving < 1 unit of error.
    // Truncating the seed can at worst start at floor(sqrt(n)), in
    // which case Newton can only return that value or its successor.
    let root = (seed + n / seed) >> 1;
    // The candidate can be 2^32 for u64::MAX.
    root - u64::from(u128::from(root) * u128::from(root) > u128::from(n))
}

/// Round the exact rational `n / d` (with `d > 0`) to the nearest integer,
/// breaking exact halves toward the even neighbour ("banker's rounding").
///
/// Floor-based — quotient and remainder come from `div_euclid`/`rem_euclid`,
/// so the remainder always lies in `[0, d)` and the two candidates are `q`
/// and `q + 1` regardless of sign. That makes the rule sign-symmetric:
/// `round(-x) == -round(x)`, halves included (`-0.5 → 0`, `-1.5 → -2`,
/// `-2.5 → -2`). Shared by the `RoundHalfToEven` paths of
/// [`Fixed::mul_with_rounding`] and [`Fixed::div_with_rounding`]; both call
/// sites keep `d ≤ 2³¹`, so `2 * r` (with `r < d`) cannot overflow `i64`,
/// and `q + 1` stays far inside `i64` because the numerators are bounded by
/// the argument in the module docs (`|n| ≤ 2⁶²`, divided by `d ≥ 2¹⁶` for
/// multiply and `|n| ≤ 2⁴⁷` for divide).
fn round_quotient_half_even(n: i64, d: i64) -> i64 {
    // No debug_assert on `d > 0` (G7 freezes panicking macros): both call
    // sites establish it structurally — multiply passes the positive
    // constant `ONE`, divide normalises the divisor's sign first.
    let q = n.div_euclid(d);
    let r = n.rem_euclid(d);
    if 2 * r > d || (2 * r == d && q & 1 != 0) {
        q + 1
    } else {
        q
    }
}

/// Fixed-point number stored as a scaled `i32`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct Fixed(i32);

/// Rounding mode for [`Fixed::mul_with_rounding`] and
/// [`Fixed::div_with_rounding`].
///
/// Strictly opt-in: the unsuffixed [`Fixed::mul`]/[`Fixed::div`] keep the
/// rounding they have always had — the pinned-hash simulation depends on
/// it — so selecting a mode here changes the last bit only at call sites
/// that ask for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundingMode {
    /// The rounding the corresponding unsuffixed operation has always
    /// used, so `mul_with_rounding(rhs, RoundingMode::Truncate)` equals
    /// [`Fixed::mul`] and `div_with_rounding(rhs, RoundingMode::Truncate)`
    /// equals [`Fixed::div`], bit-for-bit.
    ///
    /// **Name caveat**: the two operations inherited different primitives
    /// (see the module-level "Rounding" section), so this variant is
    /// truncation toward zero for division but floor toward −∞ for
    /// multiplication. What the variant guarantees is not one direction
    /// but *identity with the unsuffixed operation* — passing it is a
    /// no-op, which is what makes the mode safe to thread through generic
    /// code that must not disturb existing results.
    Truncate,
    /// Round the exact result to the nearest representable value; when
    /// the discarded fraction is exactly one half, round to the neighbour
    /// whose raw value is even ("banker's rounding"). Sign-symmetric: the
    /// rule rounds the value, not the magnitude's direction, so
    /// `-0.5 → 0`, `-1.5 → -2` and `-2.5 → -2` in raw units.
    ///
    /// Prefer this where long multiply/divide chains would otherwise
    /// accumulate the one-directional bias of the legacy modes (a floored
    /// product loses on average half a raw unit per step, always in the
    /// same direction); ties-to-even is the standard bias-free choice
    /// (substrate-fixed exposes the same mode).
    RoundHalfToEven,
}

impl Fixed {
    /// The value `0`.
    pub const ZERO: Fixed = Fixed(0);
    /// The value `1`.
    pub const ONE: Fixed = Fixed(ONE);
    /// The largest representable value, `raw() == i32::MAX`.
    pub const MAX: Fixed = Fixed(i32::MAX);
    /// The smallest (most negative) representable value, `raw() == i32::MIN`.
    pub const MIN: Fixed = Fixed(i32::MIN);
    /// π in Q16.16 (`raw() == 205887`) — the nearest representable value,
    /// and the same constant CORDIC uses to range-reduce [`Fixed::sin_cos`].
    /// Call sites that approximated π (`from_ratio(355, 113)`) get the
    /// identical raw value.
    pub const PI: Fixed = Fixed(PI);
    /// `2·π` — a full turn in radians (`raw() == 411774`).
    pub const TWO_PI: Fixed = Fixed(TWO_PI);
    /// `π/2` — a quarter turn (`raw() == 102944`).
    pub const HALF_PI: Fixed = Fixed(HALF_PI);

    /// Saturates rather than wrapping: `from_int(32768)` exceeds the Q16.16
    /// integer range and clamps to the maximum instead of silently flipping
    /// sign (the bare `value << 16` did the latter, breaking the module's
    /// "never wrap to the opposite extreme" invariant at construction time).
    #[inline]
    pub fn from_int(value: i32) -> Self {
        Fixed(value.saturating_mul(ONE))
    }

    /// Constructs from a ratio `num/den` without touching floats. A zero
    /// denominator saturates toward `num`'s sign (consistent with [`Fixed::div`])
    /// instead of panicking, and an out-of-range quotient clamps via
    /// `from_wide` (a private helper) instead of a wrapping `as i32` cast.
    #[inline]
    pub fn from_ratio(num: i32, den: i32) -> Self {
        if den == 0 {
            return if num >= 0 {
                Fixed(i32::MAX)
            } else {
                Fixed(i32::MIN)
            };
        }
        Fixed::from_wide(((num as i64) << FRAC_BITS) / den as i64)
    }

    /// The raw Q16.16 integer representation (value × 65536, truncated toward
    /// −∞ at construction time by the operation that produced it).
    #[inline]
    pub fn raw(self) -> i32 {
        self.0
    }

    /// The inverse of [`Fixed::raw`]: wraps an already-scaled Q16.16 integer.
    /// Construction is the whole story — `raw` is what arithmetic operations
    /// produce, so `from_raw(x.raw()) == x` for every `x`. Prefer
    /// [`Fixed::from_int`]/[`Fixed::from_ratio`] at call sites that think in
    /// values rather than wire encoding; this constructor exists for code
    /// that already holds raw fixed-point data (hash folds, packed fields).
    #[inline]
    pub const fn from_raw(raw: i32) -> Self {
        Fixed(raw)
    }

    /// Convert to the integer part via a bare arithmetic `>> 16`.
    ///
    /// **Name caveat**: this floors toward −∞, it does *not* truncate toward
    /// zero. For non-negative values the two are identical (the common case,
    /// hence the historical name), but for negatives it rounds *down*:
    /// `to_int_trunc(-1.5) == -2`, not `-1`. If you need round-half-to-nearest
    /// use [`round`](Self::round) / [`to_int_round`](Self::to_int_round); the
    /// behaviour here is deliberately kept (renaming or changing it would be a
    /// breaking API/semantics change touching the pinned-hash simulation) and
    /// is pinned by `test_to_int_trunc_floors_negatives`.
    #[inline]
    pub fn to_int_trunc(self) -> i32 {
        self.0 >> FRAC_BITS
    }

    /// Add, saturating at [`Fixed::MAX`]/[`Fixed::MIN`] instead of wrapping on overflow.
    #[inline]
    pub fn saturating_add(self, rhs: Fixed) -> Fixed {
        Fixed(self.0.saturating_add(rhs.0))
    }

    /// Named-method mirror of the [`Sub`](core::ops::Sub) operator (which
    /// already saturates), added for API-matrix completeness and for generic
    /// code that can't spell `-` — exactly like [`Fixed::saturating_add`]
    /// mirrors [`Add`](core::ops::Add).
    #[inline]
    pub fn saturating_sub(self, rhs: Fixed) -> Fixed {
        Fixed(self.0.saturating_sub(rhs.0))
    }

    /// Checked addition on the raw `i32`. Returns `None` iff the addition
    /// would overflow `i32`, instead of the saturating behaviour of `+`.
    #[inline]
    pub fn checked_add(self, rhs: Fixed) -> Option<Fixed> {
        self.0.checked_add(rhs.0).map(Fixed)
    }

    /// Checked subtraction on the raw `i32`. Returns `None` iff the
    /// subtraction would overflow `i32`, instead of the saturating behaviour
    /// of `-`.
    #[inline]
    pub fn checked_sub(self, rhs: Fixed) -> Option<Fixed> {
        self.0.checked_sub(rhs.0).map(Fixed)
    }

    /// Wrapping addition on the raw `i32`: overflow silently wraps around
    /// instead of saturating or panicking. Prefer `+` or
    /// [`Fixed::saturating_add`] unless wraparound is explicitly wanted.
    #[inline]
    pub fn wrapping_add(self, rhs: Fixed) -> Fixed {
        Fixed(self.0.wrapping_add(rhs.0))
    }

    /// Wrapping subtraction on the raw `i32`: overflow silently wraps around
    /// instead of saturating or panicking. Prefer `-` or
    /// [`Fixed::saturating_sub`] unless wraparound is explicitly wanted.
    #[inline]
    pub fn wrapping_sub(self, rhs: Fixed) -> Fixed {
        Fixed(self.0.wrapping_sub(rhs.0))
    }

    /// Overflowing addition on the raw `i32`. Returns the wrapped result
    /// alongside a `bool` that is `true` iff overflow occurred.
    #[inline]
    pub fn overflowing_add(self, rhs: Fixed) -> (Fixed, bool) {
        let (v, o) = self.0.overflowing_add(rhs.0);
        (Fixed(v), o)
    }

    /// Overflowing subtraction on the raw `i32`. Returns the wrapped result
    /// alongside a `bool` that is `true` iff overflow occurred.
    #[inline]
    pub fn overflowing_sub(self, rhs: Fixed) -> (Fixed, bool) {
        let (v, o) = self.0.overflowing_sub(rhs.0);
        (Fixed(v), o)
    }

    /// Clamps an i64 intermediate into the i32 fixed range instead of a silent
    /// truncating `as i32` (which can flip sign on overflow).
    #[inline]
    fn from_wide(wide: i64) -> Fixed {
        if wide > i32::MAX as i64 {
            Fixed(i32::MAX)
        } else if wide < i32::MIN as i64 {
            Fixed(i32::MIN)
        } else {
            Fixed(wide as i32)
        }
    }

    // Named methods (not the `Mul`/`Div` operators) on purpose: these have
    // saturating, divide-by-zero-safe Q16.16 semantics that differ from the
    // plain integer operators, so we keep them explicit rather than overloading
    // `*` / `/` with surprising behaviour.
    /// Multiply. See the module-level "Rounding" section: floors toward −∞ on
    /// a fractional negative product.
    #[allow(clippy::should_implement_trait)]
    #[inline]
    pub fn mul(self, rhs: Fixed) -> Fixed {
        Fixed::from_wide(((self.0 as i64) * rhs.0 as i64) >> FRAC_BITS)
    }

    /// Checked multiplication. Same rounding as [`Fixed::mul`] (the i64
    /// intermediate is shifted right, i.e. floors toward -infinity), but
    /// returns `None` instead of saturating when the exact product falls
    /// outside the representable `i32` range.
    #[inline]
    pub fn checked_mul(self, rhs: Fixed) -> Option<Fixed> {
        let wide = ((self.0 as i64) * (rhs.0 as i64)) >> FRAC_BITS;
        if wide > i32::MAX as i64 || wide < i32::MIN as i64 {
            None
        } else {
            Some(Fixed(wide as i32))
        }
    }

    /// Division. A zero divisor saturates toward the dividend's sign rather than
    /// panicking, so a stray 0 in content never crashes the sim.
    #[allow(clippy::should_implement_trait)]
    #[inline]
    pub fn div(self, rhs: Fixed) -> Fixed {
        if rhs.0 == 0 {
            return if self.0 >= 0 {
                Fixed(i32::MAX)
            } else {
                Fixed(i32::MIN)
            };
        }
        Fixed::from_wide(((self.0 as i64) << FRAC_BITS) / rhs.0 as i64)
    }

    /// Checked division. Same rounding as [`Fixed::div`] (the i64
    /// intermediate is truncated toward zero by integer division), but
    /// returns `None` instead of saturating: on a zero divisor, and on a
    /// quotient whose exact value falls outside the representable `i32`
    /// range.
    #[inline]
    pub fn checked_div(self, rhs: Fixed) -> Option<Fixed> {
        if rhs.0 == 0 {
            return None;
        }
        let wide = ((self.0 as i64) << FRAC_BITS) / rhs.0 as i64;
        if wide > i32::MAX as i64 || wide < i32::MIN as i64 {
            None
        } else {
            Some(Fixed(wide as i32))
        }
    }

    /// Multiply with an explicit [`RoundingMode`].
    ///
    /// [`RoundingMode::Truncate`] is bit-identical to [`Fixed::mul`];
    /// [`RoundingMode::RoundHalfToEven`] rounds the exact product to the
    /// nearest representable value, exact halves going to the even
    /// neighbour. Saturates at [`Fixed::MAX`]/[`Fixed::MIN`] like `mul`,
    /// in both modes.
    #[inline]
    pub fn mul_with_rounding(self, rhs: Fixed, mode: RoundingMode) -> Fixed {
        let product = (self.0 as i64) * (rhs.0 as i64);
        match mode {
            RoundingMode::Truncate => Fixed::from_wide(product >> FRAC_BITS),
            RoundingMode::RoundHalfToEven => {
                Fixed::from_wide(round_quotient_half_even(product, ONE as i64))
            }
        }
    }

    /// Division with an explicit [`RoundingMode`].
    ///
    /// [`RoundingMode::Truncate`] is bit-identical to [`Fixed::div`],
    /// including the divide-by-zero saturation toward the dividend's sign;
    /// [`RoundingMode::RoundHalfToEven`] rounds the exact quotient to the
    /// nearest representable value, exact halves going to the even
    /// neighbour. Saturates like `div`, in both modes.
    #[inline]
    pub fn div_with_rounding(self, rhs: Fixed, mode: RoundingMode) -> Fixed {
        if rhs.0 == 0 {
            return if self.0 >= 0 {
                Fixed(i32::MAX)
            } else {
                Fixed(i32::MIN)
            };
        }
        let numerator = (self.0 as i64) << FRAC_BITS;
        match mode {
            RoundingMode::Truncate => Fixed::from_wide(numerator / rhs.0 as i64),
            RoundingMode::RoundHalfToEven => {
                // Normalise to a positive divisor so the shared helper can
                // apply its floor-based rule; `|numerator| ≤ 2⁴⁷`, so the
                // negation cannot overflow.
                let divisor = rhs.0 as i64;
                let (n, d) = if divisor < 0 {
                    (-numerator, -divisor)
                } else {
                    (numerator, divisor)
                };
                Fixed::from_wide(round_quotient_half_even(n, d))
            }
        }
    }

    /// Absolute value. `Fixed::MIN.abs()` saturates to `Fixed::MAX` (no panic).
    #[inline]
    pub fn abs(self) -> Fixed {
        if self.0 == i32::MIN {
            Fixed::MAX
        } else {
            Fixed(self.0.abs())
        }
    }

    /// Absolute difference `|self − other|`. Saturating — never wraps.
    ///
    /// Equivalent to `(self - other).abs()` but without the intermediate
    /// saturated subtraction losing sign information. The correct primitive
    /// for "how far apart are two fixed-point values?" range checks.
    #[inline]
    pub fn abs_diff(self, other: Fixed) -> Fixed {
        if self.0 >= other.0 {
            Fixed(self.0.saturating_sub(other.0))
        } else {
            Fixed(other.0.saturating_sub(self.0))
        }
    }

    /// Square: equivalent to `self.mul(self)`. Saturates at `Fixed::MAX`/`MIN`
    /// like `mul`. Useful for squared-distance checks and quadratic formulas
    /// without writing `x.mul(x)` at every call site.
    #[inline]
    pub fn pow2(self) -> Fixed {
        self.mul(self)
    }

    /// Sign: returns `Fixed::ONE` for positive, `Fixed::ZERO` for zero, and
    /// `Fixed::ONE.neg()` (i.e. `-1`) for negative. Deterministic.
    #[inline]
    pub fn sign(self) -> Fixed {
        match self.0.cmp(&0) {
            core::cmp::Ordering::Greater => Fixed::ONE,
            core::cmp::Ordering::Less => Fixed(-(ONE)),
            core::cmp::Ordering::Equal => Fixed::ZERO,
        }
    }

    /// Clamp to `[lo, hi]`. If `lo > hi` the result is `lo` (no panic).
    #[inline]
    pub fn clamp(self, lo: Fixed, hi: Fixed) -> Fixed {
        if self.0 < lo.0 {
            lo
        } else if self.0 > hi.0 {
            hi
        } else {
            self
        }
    }

    /// Clamp to `[0, 1]` — shorthand for `clamp(Fixed::ZERO, Fixed::ONE)`.
    /// Used so frequently in easing and animation code that the common case
    /// deserves a dedicated name.
    #[inline]
    pub fn clamp01(self) -> Fixed {
        self.clamp(Fixed::ZERO, Fixed::ONE)
    }

    /// Advance `self` toward `target` by at most `|step|`. If already at
    /// `target` (or `step == 0`) returns `self` unchanged. Saturates, never
    /// overshoots. Useful for velocity ramps, health-bar drains, and AI
    /// approach logic without manual clamp branches at call sites.
    #[inline]
    pub fn step_toward(self, target: Fixed, step: Fixed) -> Fixed {
        let step = step.abs();
        if self.0 < target.0 {
            Fixed(self.0.saturating_add(step.0).min(target.0))
        } else if self.0 > target.0 {
            Fixed(self.0.saturating_sub(step.0).max(target.0))
        } else {
            self
        }
    }

    /// True when `self` lies in the closed interval `[lo, hi]`. Equivalent to
    /// `self >= lo && self <= hi` but reads more clearly at complex call sites.
    #[inline]
    pub fn in_range(self, lo: Fixed, hi: Fixed) -> bool {
        self.0 >= lo.0 && self.0 <= hi.0
    }

    /// Midpoint of `self` and `other`: `(self + other) / 2`, **rounding toward
    /// negative infinity** (floor) on an odd raw sum — consistent with
    /// [`floor`](Self::floor) and [`fract`](Self::fract), not C-style
    /// truncation. For example, the midpoint of raw `-1` and `0` is raw `-1`,
    /// not `0`. Avoids the manual `(a + b) / 2` overflow hazard — intermediate
    /// addition uses `i64`. Useful for bisection and centering.
    #[inline]
    pub fn mid(self, other: Fixed) -> Fixed {
        Fixed(((self.0 as i64 + other.0 as i64) >> 1) as i32)
    }

    /// Linear interpolation: `a + (b - a) * t`, where `t` is in `[0, 1]`.
    /// `t` outside `[0, 1]` extrapolates (no clamping). Uses saturating
    /// arithmetic so overflow is pinned rather than wrapping.
    #[inline]
    pub fn lerp(a: Fixed, b: Fixed, t: Fixed) -> Fixed {
        a + (b - a).mul(t)
    }

    /// Square root. Negative inputs saturate to zero (√ of a negative is
    /// undefined; clamping is the safe deterministic choice rather than panicking
    /// or producing garbage). Computed with an integer-only `isqrt_u64` helper so the
    /// result is bit-identical across targets and feeds the world hash safely.
    ///
    /// Identity: `√(raw/2¹⁶)·2¹⁶ = √(raw·2¹⁶)`, so we isqrt `raw << 16`.
    #[inline]
    pub fn sqrt(self) -> Fixed {
        if self.0 <= 0 {
            return Fixed::ZERO;
        }
        let widened = (self.0 as u64) << FRAC_BITS;
        Fixed(isqrt_u64(widened) as i32)
    }

    /// Sine and cosine of an angle in radians, via rotation-mode CORDIC (only
    /// shifts/adds — no float, no lookup of `f32::sin`). 16 iterations give
    /// ~Q16.16 precision. Returns `(sin, cos)`; [`Fixed::sin`]/[`Fixed::cos`]
    /// wrap this.
    pub fn sin_cos(self) -> (Fixed, Fixed) {
        // Range-reduce into [-π/2, π/2], the CORDIC convergence window, tracking
        // a sign flip for the second/third quadrants (sin/cos negate across ±π).
        let mut angle = self.0 as i64 % TWO_PI as i64;
        if angle > PI as i64 {
            angle -= TWO_PI as i64;
        } else if angle < -(PI as i64) {
            angle += TWO_PI as i64;
        }
        let mut negate = false;
        if angle > HALF_PI as i64 {
            angle -= PI as i64;
            negate = true;
        } else if angle < -(HALF_PI as i64) {
            angle += PI as i64;
            negate = true;
        }

        let mut x: i32 = CORDIC_K;
        let mut y: i32 = 0;
        let mut z: i32 = angle as i32;
        for (i, &atan) in CORDIC_ATAN.iter().enumerate() {
            let xs = x >> i;
            let ys = y >> i;
            if z >= 0 {
                x -= ys;
                y += xs;
                z -= atan;
            } else {
                x += ys;
                y -= xs;
                z += atan;
            }
        }
        if negate {
            x = -x;
            y = -y;
        }
        (Fixed(y), Fixed(x))
    }

    /// Sine of an angle in radians. See [`Fixed::sin_cos`].
    #[inline]
    pub fn sin(self) -> Fixed {
        self.sin_cos().0
    }

    /// Cosine of an angle in radians. See [`Fixed::sin_cos`].
    #[inline]
    pub fn cos(self) -> Fixed {
        self.sin_cos().1
    }

    /// Round toward negative infinity (largest integer ≤ self).
    ///
    /// Implemented as arithmetic-shift-right then shift-left, which propagates
    /// the sign bit and never overflows for any in-range value.
    #[inline]
    pub fn floor(self) -> Fixed {
        Fixed((self.0 >> FRAC_BITS) << FRAC_BITS)
    }

    /// Round toward positive infinity (smallest integer ≥ self).
    #[inline]
    pub fn ceil(self) -> Fixed {
        let frac = self.0 & (ONE - 1);
        if frac == 0 {
            self
        } else {
            Fixed(self.floor().0.saturating_add(ONE))
        }
    }

    /// Round to the nearest integer. Ties round away from negative infinity
    /// (i.e. `round(0.5) == 1`, `round(-0.5) == 0`).
    #[inline]
    pub fn round(self) -> Fixed {
        Fixed(self.0.saturating_add(ONE / 2)).floor()
    }

    /// Fractional part: `self - self.floor()`. Always in `[0, 1)`.
    ///
    /// Note: this follows the floor convention, not IEEE 754 (where `fract` of a
    /// negative number is negative). `fract(-1.5)` returns `0.5`, not `-0.5`.
    #[inline]
    pub fn fract(self) -> Fixed {
        Fixed(self.0.wrapping_sub(self.floor().0))
    }

    /// Round to the nearest integer and return it as `i32`.
    /// Ties round away from negative infinity (`0.5 → 1`, `-0.5 → 0`), matching
    /// `self.round().to_int_trunc()`. More ergonomic than chaining both calls when
    /// only the integer result is needed (e.g., UI pixel coordinates, grid snapping).
    #[inline]
    pub fn to_int_round(self) -> i32 {
        self.round().to_int_trunc()
    }

    /// Component-wise minimum: `self` if `self <= other`, otherwise `other`.
    /// Saturates rather than panicking on extremes. Useful for bounding
    /// fixed-point positions to map extents without branching at call sites.
    #[inline]
    pub fn min(self, other: Fixed) -> Fixed {
        if self.0 <= other.0 {
            self
        } else {
            other
        }
    }

    /// Component-wise maximum: `self` if `self >= other`, otherwise `other`.
    #[inline]
    pub fn max(self, other: Fixed) -> Fixed {
        if self.0 >= other.0 {
            self
        } else {
            other
        }
    }

    /// Reciprocal: `1 / self`. Saturates to `Fixed::MAX` for `self = 0`.
    /// Equivalent to `Fixed::ONE.div(self)` — provided as a named method for
    /// readability at call sites where division by a variable is the intent
    /// (e.g., normalising a vector component: `v.mul(magnitude.recip())`).
    #[inline]
    pub fn recip(self) -> Fixed {
        Fixed::ONE.div(self)
    }

    /// Returns `true` when this value is exactly zero.
    #[inline]
    pub fn is_zero(self) -> bool {
        self.0 == 0
    }

    /// Returns `true` when this value is strictly greater than zero.
    #[inline]
    pub fn is_positive(self) -> bool {
        self.0 > 0
    }

    /// Returns `true` when this value is strictly less than zero.
    #[inline]
    pub fn is_negative(self) -> bool {
        self.0 < 0
    }

    /// Returns `true` when the fractional part is exactly zero (i.e. the value
    /// represents a whole number). Equivalent to `self.fract().is_zero()`.
    /// Useful for grid-snapping guards ("only move if the position is on a cell
    /// boundary") and animation completion checks.
    #[inline]
    pub fn is_integer(self) -> bool {
        self.fract().is_zero()
    }

    /// Integer exponentiation: `self` raised to `exp`, via repeated saturating
    /// multiplication. `pow(0)` is `Fixed::ONE` for any base; `pow(1)` is `self`
    /// exactly. Each multiply saturates (overflow pins to `Fixed::MAX`/`MIN`
    /// rather than wrapping). Cost is `exp` multiplies — keep `exp` small.
    #[inline]
    pub fn pow(self, exp: u32) -> Fixed {
        let mut result = Fixed::ONE;
        for _ in 0..exp {
            result = result.mul(self);
        }
        result
    }

    /// Euclidean distance `sqrt(a² + b²)`, rounded down. Useful for 2-D range
    /// checks and normalisation without a separate manual `sqrt`. Saturates for
    /// very large inputs the same way `mul` and `sqrt` do — safe for typical
    /// roguelike coordinate ranges.
    #[inline]
    pub fn hypot(a: Fixed, b: Fixed) -> Fixed {
        a.mul(a).saturating_add(b.mul(b)).sqrt()
    }

    /// `2^self`. The exponential family lives on base-2 because binary
    /// exponents decompose cleanly in fixed point: the integer part is a
    /// shift, and the 16 fraction bits each pick a factor from `EXP2_FRAC`
    /// (`2^(2⁻ⁱ)` in Q16.16), so `2^f` is a ≤16-term product — exact powers
    /// of two come out exact.
    ///
    /// Saturating: `x ≥ 15` exceeds `Fixed::MAX`'s value (2¹⁵ = 32768 >
    /// 32767.99998) and returns `MAX`; `x ≤ -18` underflows the last ulp and
    /// returns `ZERO`. Error is a few ulps worst-case: every factor multiply
    /// can drop one bit of tail, plus each table entry's half-ulp rounding.
    pub fn exp2(self) -> Fixed {
        let n = self.0 >> FRAC_BITS; // floor(self): arithmetic shift
        if n >= 15 {
            return Fixed::MAX;
        }
        if n <= -18 {
            return Fixed::ZERO;
        }
        let f = (self.0 & (ONE - 1)) as u32; // fraction ∈ [0, 1), MSB-first
        let mut frac: u64 = 1 << FRAC_BITS; // running product 2^(f/2¹⁶), Q16.16
        let mut bits = f;
        // Truncating multiplies keep `frac` non-decreasing in `f` — rounding
        // each step creates a sawtooth (verified: 14k monotone violations).
        for &t in &EXP2_FRAC {
            if bits & 0x8000 != 0 {
                frac = (frac * t as u64) >> FRAC_BITS;
            }
            bits <<= 1;
        }
        // frac ∈ [2¹⁶, 2¹⁷); fold in the integer part as a shift.
        if n >= 0 {
            let wide = frac << n;
            if wide >= i32::MAX as u64 {
                return Fixed::MAX;
            }
            Fixed(wide as i32)
        } else {
            let sh = (-n) as u32; // 1..=17; round-half-up the discarded tail
            Fixed(((frac + (1u64 << (sh - 1))) >> sh) as i32)
        }
    }

    /// Binary logarithm `log₂(self)`. `self ≤ 0` saturates to `Fixed::MIN` —
    /// log is undefined there, and pinning the extreme keeps the contract
    /// total like `sqrt`'s clamp-to-zero.
    ///
    /// Normalises the raw value into a mantissa `m ∈ [1, 2)` tracked in Q16.16,
    /// then recovers the 16 fraction bits one per squaring: `log₂(m)` gains a
    /// binary digit each time `m²` crosses 2. Exact for powers of two; a few
    /// ulps elsewhere.
    pub fn log2(self) -> Fixed {
        if self.0 <= 0 {
            return Fixed::MIN;
        }
        let v = self.0 as u64; // ∈ [1, 2³¹)
        let e = 63 - v.leading_zeros() as i32; // v ∈ [2^e, 2^(e+1))
                                               // m = v normalised into [2¹⁶, 2¹⁷): log₂(x) = (e − 16) + log₂(m/2¹⁶).
        let mut m = if e >= FRAC_BITS as i32 {
            v >> (e - FRAC_BITS as i32)
        } else {
            v << (FRAC_BITS as i32 - e)
        };
        let mut frac_bits: u32 = 0;
        for _ in 0..FRAC_BITS {
            // m ∈ [2¹⁶,2¹⁸) ⇒ m² ≤ 2³⁶, fits u64; round-half-up the tail.
            m = (m * m + (1 << 15)) >> FRAC_BITS;
            frac_bits <<= 1;
            if m >= (2 << FRAC_BITS) {
                frac_bits |= 1;
                m >>= 1;
            }
        }
        Fixed(((e - FRAC_BITS as i32) << FRAC_BITS) + frac_bits as i32)
    }

    /// Natural logarithm `ln(self) = log₂(self) · ln 2`. `self ≤ 0` saturates
    /// to `Fixed::MIN`, matching [`log2`](Self::log2).
    #[inline]
    pub fn ln(self) -> Fixed {
        self.log2().mul(Fixed(LN2_RAW))
    }

    /// `e^self`, as `exp2(self · log₂ e)`; see [`exp2`](Self::exp2) for the
    /// algorithm and saturation contract. `self ≳ 11.09` returns `MAX`;
    /// `self ≲ −25.5` returns `ZERO`.
    #[inline]
    pub fn exp(self) -> Fixed {
        self.mul(Fixed(LOG2E_RAW)).exp2()
    }

    /// `self^exp` for `self > 0`: `exp2(exp · log₂ self)`. `self ≤ 0` returns
    /// `ZERO` — the continuous power is undefined for a non-positive base
    /// (for integer exponents of any base, use [`pow`](Self::pow)).
    #[inline]
    pub fn powf(self, exp: Fixed) -> Fixed {
        if self.0 <= 0 {
            return Fixed::ZERO;
        }
        self.log2().mul(exp).exp2()
    }

    /// Four-quadrant arctangent of `y/x` in radians, via vectoring-mode CORDIC.
    /// Result is in (-π, π]. The rotation runs in `i64` because the CORDIC gain
    /// grows the working vector ~1.6× and `y`/`x` may already be near the `i32`
    /// extremes. The angle accumulator is gain-independent, so no `1/K` seed is
    /// needed here.
    pub fn atan2(y: Fixed, x: Fixed) -> Fixed {
        let (xr, yr) = (x.0, y.0);
        if xr == 0 {
            return if yr > 0 {
                Fixed(HALF_PI)
            } else if yr < 0 {
                Fixed(-HALF_PI)
            } else {
                Fixed::ZERO
            };
        }
        // CORDIC vectoring converges for x > 0; for x < 0 rotate the input by π
        // (negate both components) and add ±π back afterwards.
        let negate = xr < 0;
        let mut vx = xr as i64;
        let mut vy = yr as i64;
        if negate {
            vx = -vx;
            vy = -vy;
        }
        let mut z: i64 = 0;
        for (i, &atan) in CORDIC_ATAN.iter().enumerate() {
            let xs = vx >> i;
            let ys = vy >> i;
            if vy < 0 {
                vx -= ys;
                vy += xs;
                z -= atan as i64;
            } else {
                vx += ys;
                vy -= xs;
                z += atan as i64;
            }
        }
        if negate {
            if yr >= 0 {
                z += PI as i64;
            } else {
                z -= PI as i64;
            }
        }
        Fixed::from_wide(z)
    }

    /// Arctangent of `self` in radians, in `[-π/2, π/2]`: `atan2(self, 1)`,
    /// so it shares [`atan2`](Self::atan2)'s CORDIC path and error bound.
    #[inline]
    pub fn atan(self) -> Fixed {
        Fixed::atan2(self, Fixed::ONE)
    }

    /// Arcsine of `self` in radians, in `[-π/2, π/2]`, as
    /// `atan2(x, √((1 − x)(1 + x)))`. The factored radicand keeps precision
    /// near `|x| = 1`, where `1 − x²` would cancel. Inputs outside `[-1, 1]`
    /// clamp to the nearest endpoint (total, like [`sqrt`](Self::sqrt)'s
    /// clamp-to-zero); `±1` map exactly to `±π/2`.
    pub fn asin(self) -> Fixed {
        let x = self.clamp(-Fixed::ONE, Fixed::ONE);
        if x == Fixed::ONE {
            return Fixed(HALF_PI);
        }
        if x == -Fixed::ONE {
            return Fixed(-HALF_PI);
        }
        Fixed::atan2(x, Self::unit_cofactor(x))
    }

    /// Arccosine of `self` in radians, in `[0, π]`, as
    /// `atan2(√((1 − x)(1 + x)), x)`. Inputs outside `[-1, 1]` clamp to the
    /// nearest endpoint; `1`, `0` and `−1` map exactly to `0`, `π/2` and `π`.
    pub fn acos(self) -> Fixed {
        let x = self.clamp(-Fixed::ONE, Fixed::ONE);
        if x == Fixed::ONE {
            return Fixed::ZERO;
        }
        if x == -Fixed::ONE {
            return Fixed(PI);
        }
        Fixed::atan2(Self::unit_cofactor(x), x)
    }

    /// `√(1 − x²)` for `x ∈ (-1, 1)`, computed as `√((1 − x)(1 + x))`.
    #[inline]
    fn unit_cofactor(x: Fixed) -> Fixed {
        (Fixed::ONE - x).mul(Fixed::ONE + x).sqrt()
    }

    /// Tangent of an angle in radians: `sin / cos` from one
    /// [`sin_cos`](Self::sin_cos) evaluation. Near the poles `±π/2` the
    /// quotient grows past the Q16.16 range and saturates to `MAX`/`MIN`
    /// (a zero cosine follows [`div`](Self::div)'s sign-of-dividend rule) —
    /// never a panic.
    pub fn tan(self) -> Fixed {
        let (s, c) = self.sin_cos();
        s.div(c)
    }

    /// Sign of `self`: returns `1` if positive, `-1` if negative, `0` if zero.
    /// Deterministic integer-only signum (no branching on sign bits, all paths
    /// identical cost).
    #[inline]
    pub fn signum(self) -> i32 {
        if self.0 > 0 {
            1
        } else if self.0 < 0 {
            -1
        } else {
            0
        }
    }
}

// Add/Sub saturate (not wrap). Per the SMT fixed-point literature, saturation
// keeps an overflowed result at the nearest representable extreme; wrap-around
// would flip a position to the opposite extreme — a silent gameplay bug. For a
// deterministic engine, saturation is both safer and still bit-exact.
impl core::ops::Add for Fixed {
    type Output = Fixed;
    #[inline]
    fn add(self, rhs: Fixed) -> Fixed {
        Fixed(self.0.saturating_add(rhs.0))
    }
}

impl core::ops::Sub for Fixed {
    type Output = Fixed;
    #[inline]
    fn sub(self, rhs: Fixed) -> Fixed {
        Fixed(self.0.saturating_sub(rhs.0))
    }
}

impl core::ops::Neg for Fixed {
    type Output = Fixed;
    /// Saturating negation: `Fixed::MIN.neg()` returns `Fixed::MAX` (no panic).
    #[inline]
    fn neg(self) -> Fixed {
        if self.0 == i32::MIN {
            Fixed::MAX
        } else {
            Fixed(-self.0)
        }
    }
}

impl crate::world_hash::DetHash for Fixed {
    #[inline]
    fn det_hash(&self, hasher: &mut crate::world_hash::Fnv1a) {
        hasher.write_i32(self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_from_int_roundtrips_through_trunc() {
        assert_eq!(Fixed::from_int(7).to_int_trunc(), 7);
        assert_eq!(Fixed::from_int(-3).to_int_trunc(), -3);
    }

    #[test]
    fn test_mul_half_by_half_is_quarter() {
        let half = Fixed::from_ratio(1, 2);
        let quarter = half.mul(half);
        assert_eq!(quarter, Fixed::from_ratio(1, 4));
    }

    #[test]
    fn test_div_inverse_of_mul() {
        let a = Fixed::from_int(6);
        let b = Fixed::from_int(3);
        assert_eq!(a.div(b), Fixed::from_int(2));
    }

    #[test]
    fn test_raw_bits_are_stable_for_known_value() {
        // 1.5 == 0x00018000 — a fixed bit pattern, identical on every target.
        assert_eq!(Fixed::from_ratio(3, 2).raw(), 0x0001_8000);
    }

    #[test]
    fn test_add_saturates_instead_of_wrapping() {
        let big = Fixed(i32::MAX);
        // Adding one unit must NOT flip to a large negative (the old wrap bug).
        let r = big + Fixed::from_int(1);
        assert_eq!(r.raw(), i32::MAX);
        assert!(r.raw() > 0, "must not wrap to negative");
    }

    #[test]
    fn test_sub_saturates_at_min() {
        let small = Fixed(i32::MIN);
        let r = small - Fixed::from_int(1);
        assert_eq!(r.raw(), i32::MIN);
    }

    #[test]
    fn test_mul_overflow_saturates() {
        let big = Fixed::from_int(30000);
        // 30000 * 30000 far exceeds the Q16.16 integer range.
        let r = big.mul(big);
        assert_eq!(
            r.raw(),
            i32::MAX,
            "overflowing mul must saturate, not flip sign"
        );
    }

    #[test]
    fn test_div_by_zero_saturates_by_sign() {
        assert_eq!(Fixed::from_int(5).div(Fixed::ZERO).raw(), i32::MAX);
        assert_eq!(Fixed::from_int(-5).div(Fixed::ZERO).raw(), i32::MIN);
    }

    #[test]
    fn test_from_int_saturates_out_of_range() {
        // Above the Q16.16 integer ceiling: must clamp positive, never flip sign.
        assert_eq!(Fixed::from_int(32768).raw(), i32::MAX);
        assert!(
            Fixed::from_int(40_000).raw() > 0,
            "must not wrap to negative"
        );
        // Below the floor clamps to the minimum.
        assert_eq!(Fixed::from_int(-40_000).raw(), i32::MIN);
        // In-range values are still exact (regression guard for the common path).
        assert_eq!(Fixed::from_int(1000).to_int_trunc(), 1000);
    }

    #[test]
    fn test_from_ratio_div_by_zero_saturates_by_sign() {
        // Zero denominator must saturate, not panic (matches Fixed::div).
        assert_eq!(Fixed::from_ratio(1, 0).raw(), i32::MAX);
        assert_eq!(Fixed::from_ratio(-1, 0).raw(), i32::MIN);
        // An out-of-range quotient clamps instead of wrapping via `as i32`.
        assert_eq!(Fixed::from_ratio(i32::MAX, 1).raw(), i32::MAX);
    }

    /// Asserts `a` and `b` are within `tol` raw units (Q16.16 LSBs).
    fn approx(a: Fixed, b: Fixed, tol: i32) {
        let diff = (a.raw() - b.raw()).abs();
        assert!(
            diff <= tol,
            "expected {:?} ≈ {:?} (within {} raw), diff = {}",
            a,
            b,
            tol,
            diff
        );
    }

    #[test]
    fn square_root_slopes_round_up_without_overflow() {
        for (prefix, &slope) in ROOT_SLOPES.iter().enumerate().skip(1024) {
            let c = (2 * prefix as u128 + 1) << 19;
            let s = u128::from(slope);
            assert!((1 << 30..1 << 31).contains(&s));
            assert!((s - 1) * (s - 1) * c < 1 << 92);
            assert!(s * s * c >= 1 << 92);
        }
    }

    #[test]
    fn integer_sqrt_floors_across_bit_widths_and_square_boundaries() {
        fn check(n: u64) {
            let root = u128::from(isqrt_u64(n));
            let wide = u128::from(n);
            assert!(
                root * root <= wide && wide < (root + 1) * (root + 1),
                "n={n}"
            );
        }
        for n in 0..=u16::MAX {
            check(u64::from(n));
        }
        // Both ends and both sides of the midpoint of each normalized bucket.
        for shift in (0..=52).step_by(2) {
            let mask = (1_u64 << shift) - 1;
            for prefix in 1024_u64..4096 {
                check(prefix << shift);
                check((prefix << shift) | (mask >> 1));
                check((prefix << shift) | mask.div_ceil(2));
                check((prefix << shift) | mask);
            }
        }
        for bit in 0..64 {
            let power = 1_u64 << bit;
            check(power - 1);
            check(power);
            check(power + 1);
        }
        for root in [
            65535_u64,
            65536,
            1234567,
            1 << 24,
            1 << 31,
            u64::from(u32::MAX),
        ] {
            let square = root * root;
            check(square - 1);
            check(square);
            check(square + 1);
        }
        check(u64::MAX);
    }

    #[test]
    fn test_sqrt_perfect_squares_are_exact() {
        assert_eq!(Fixed::from_int(4).sqrt(), Fixed::from_int(2));
        assert_eq!(Fixed::from_int(9).sqrt(), Fixed::from_int(3));
        assert_eq!(Fixed::from_int(144).sqrt(), Fixed::from_int(12));
        assert_eq!(Fixed::ZERO.sqrt(), Fixed::ZERO);
    }

    #[test]
    fn test_sqrt_of_two_is_close() {
        // √2 ≈ 1.41421; integer-isqrt floors, so allow a couple of LSBs.
        let root2 = Fixed::from_int(2).sqrt();
        approx(root2, Fixed::from_ratio(141_421, 100_000), 4);
    }

    #[test]
    fn test_sqrt_negative_saturates_to_zero() {
        // √ of a negative is undefined: clamp to zero, never panic or wrap.
        assert_eq!(Fixed::from_int(-4).sqrt(), Fixed::ZERO);
        assert_eq!(Fixed(i32::MIN).sqrt(), Fixed::ZERO);
    }

    #[test]
    fn test_sqrt_is_inverse_of_squaring() {
        for n in [1, 5, 7, 16, 100, 1000, 10_000] {
            let v = Fixed::from_int(n);
            let r = v.sqrt();
            // r*r should recover v within rounding (floor isqrt undershoots).
            approx(r.mul(r), v, 1 << 9);
        }
    }

    #[test]
    fn test_sin_cos_cardinal_angles() {
        let tol = 64; // ≈0.001 in Q16.16
                      // sin(0)=0, cos(0)=1
        approx(Fixed::ZERO.sin(), Fixed::ZERO, tol);
        approx(Fixed::ZERO.cos(), Fixed::ONE, tol);
        // sin(π/2)=1, cos(π/2)=0
        let half_pi = Fixed(HALF_PI);
        approx(half_pi.sin(), Fixed::ONE, tol);
        approx(half_pi.cos(), Fixed::ZERO, tol);
        // sin(π)=0, cos(π)=-1
        let pi = Fixed(PI);
        approx(pi.sin(), Fixed::ZERO, tol);
        approx(pi.cos(), Fixed::ZERO - Fixed::ONE, tol);
        // sin(-π/2)=-1, cos(-π/2)=0
        let neg_half_pi = Fixed(-HALF_PI);
        approx(neg_half_pi.sin(), Fixed::ZERO - Fixed::ONE, tol);
        approx(neg_half_pi.cos(), Fixed::ZERO, tol);
    }

    #[test]
    fn test_sin_cos_pythagorean_identity() {
        // sin²θ + cos²θ = 1 for a spread of angles, incl. out-of-range ones that
        // exercise range reduction.
        for raw in [-500_000i32, -123_456, -1, 0, 12_345, 205_887, 800_000] {
            let (s, c) = Fixed(raw).sin_cos();
            let sum = s.mul(s) + c.mul(c);
            approx(sum, Fixed::ONE, 96);
        }
    }

    #[test]
    fn test_atan2_cardinals_and_quadrants() {
        let tol = 64;
        let one = Fixed::ONE;
        let neg_one = Fixed::ZERO - Fixed::ONE;
        // Axes.
        approx(Fixed::atan2(Fixed::ZERO, one), Fixed::ZERO, tol); // +x
        approx(Fixed::atan2(one, Fixed::ZERO), Fixed(HALF_PI), tol); // +y
        approx(Fixed::atan2(Fixed::ZERO, neg_one), Fixed(PI), tol); // -x
        approx(Fixed::atan2(neg_one, Fixed::ZERO), Fixed(-HALF_PI), tol); // -y
        approx(Fixed::atan2(Fixed::ZERO, Fixed::ZERO), Fixed::ZERO, tol); // origin
                                                                          // Diagonals: ±π/4, ±3π/4.
        let quarter_pi = Fixed(HALF_PI / 2);
        approx(Fixed::atan2(one, one), quarter_pi, tol);
        approx(Fixed::atan2(neg_one, one), Fixed::ZERO - quarter_pi, tol);
        approx(Fixed::atan2(one, neg_one), Fixed(PI) - quarter_pi, tol);
    }

    #[test]
    fn test_atan2_inverts_sin_cos() {
        // For an angle in (-π, π], atan2(sin, cos) recovers it.
        for raw in [-200_000i32, -100_000, -1000, 0, 50_000, 150_000, 205_000] {
            let a = Fixed(raw);
            let (s, c) = a.sin_cos();
            approx(Fixed::atan2(s, c), a, 128);
        }
    }

    #[test]
    fn test_trig_is_deterministic() {
        // Same input → byte-identical output (no float, no global state).
        let a = Fixed(123_456);
        assert_eq!(a.sin_cos(), a.sin_cos());
        assert_eq!(
            Fixed::atan2(a, Fixed::from_int(2)),
            Fixed::atan2(a, Fixed::from_int(2))
        );
        assert_eq!(Fixed::from_int(50).sqrt(), Fixed::from_int(50).sqrt());
    }

    #[test]
    fn test_abs_positive_unchanged() {
        assert_eq!(Fixed::from_int(3).abs(), Fixed::from_int(3));
    }

    #[test]
    fn test_abs_negative_negated() {
        assert_eq!(Fixed::from_int(-5).abs(), Fixed::from_int(5));
    }

    #[test]
    fn test_abs_min_saturates_not_wraps() {
        assert_eq!(Fixed::MIN.abs(), Fixed::MAX);
    }

    #[test]
    fn test_sign_positive_negative_zero() {
        let neg_one = Fixed::ZERO - Fixed::ONE;
        assert_eq!(Fixed::from_int(7).sign(), Fixed::ONE);
        assert_eq!(Fixed::ZERO.sign(), Fixed::ZERO);
        assert_eq!(Fixed::from_int(-3).sign(), neg_one);
    }

    #[test]
    fn test_clamp_within_range_unchanged() {
        let v = Fixed::from_int(5);
        assert_eq!(v.clamp(Fixed::from_int(1), Fixed::from_int(10)), v);
    }

    #[test]
    fn test_clamp_below_lo_returns_lo() {
        let lo = Fixed::from_int(2);
        assert_eq!(Fixed::from_int(-1).clamp(lo, Fixed::from_int(10)), lo);
    }

    #[test]
    fn test_clamp_above_hi_returns_hi() {
        let hi = Fixed::from_int(8);
        assert_eq!(Fixed::from_int(100).clamp(Fixed::from_int(1), hi), hi);
    }

    #[test]
    fn test_neg_positive() {
        assert_eq!((-Fixed::from_int(3)).to_int_trunc(), -3);
    }

    #[test]
    fn test_neg_negative() {
        assert_eq!((-Fixed::from_int(-5)).to_int_trunc(), 5);
    }

    #[test]
    fn test_neg_zero() {
        assert_eq!(-Fixed::ZERO, Fixed::ZERO);
    }

    #[test]
    fn test_neg_min_saturates_to_max() {
        assert_eq!(-Fixed::MIN, Fixed::MAX);
    }

    #[test]
    fn test_neg_double_is_identity() {
        let v = Fixed::from_int(7);
        assert_eq!(-(-v), v);
    }

    #[test]
    fn test_lerp_endpoints() {
        let a = Fixed::from_int(0);
        let b = Fixed::from_int(10);
        assert_eq!(Fixed::lerp(a, b, Fixed::ZERO), a);
        assert_eq!(Fixed::lerp(a, b, Fixed::ONE), b);
    }

    #[test]
    fn test_lerp_midpoint() {
        let a = Fixed::from_int(0);
        let b = Fixed::from_int(10);
        let half = Fixed::from_ratio(1, 2);
        approx(Fixed::lerp(a, b, half), Fixed::from_int(5), 4);
    }

    #[test]
    fn test_floor_positive() {
        assert_eq!(Fixed::from_ratio(3, 2).floor(), Fixed::from_int(1)); // 1.5 → 1
        assert_eq!(Fixed::from_int(3).floor(), Fixed::from_int(3)); // integer exact
    }

    #[test]
    fn test_floor_negative() {
        let neg15 = -(Fixed::from_ratio(3, 2)); // -1.5
        assert_eq!(neg15.floor(), Fixed::from_int(-2)); // -1.5 → -2
        assert_eq!(Fixed::from_int(-2).floor(), Fixed::from_int(-2)); // exact
    }

    #[test]
    fn test_ceil_positive() {
        assert_eq!(Fixed::from_ratio(3, 2).ceil(), Fixed::from_int(2)); // 1.5 → 2
        assert_eq!(Fixed::from_int(2).ceil(), Fixed::from_int(2)); // exact
    }

    #[test]
    fn test_ceil_negative() {
        let neg15 = -(Fixed::from_ratio(3, 2)); // -1.5
        assert_eq!(neg15.ceil(), Fixed::from_int(-1)); // -1.5 → -1
    }

    #[test]
    fn test_round_half_rounds_up() {
        assert_eq!(Fixed::from_ratio(1, 2).round(), Fixed::from_int(1)); // 0.5 → 1
        assert_eq!(Fixed::from_ratio(3, 2).round(), Fixed::from_int(2)); // 1.5 → 2
    }

    // --- rounding-mode pins (see the "Rounding" section of the module docs) ---

    #[test]
    fn test_mul_rounds_toward_negative_infinity() {
        // mul uses an arithmetic `>>`, which floors (rounds toward -inf) for
        // negatives. raw 1 (= 2^-16) times raw -1: the true product's raw is
        // -1, and -1 >> 16 == -1. Truncation toward zero would give 0.
        assert_eq!(
            Fixed(1).mul(Fixed(-1)).raw(),
            -1,
            "mul floors negatives toward -inf"
        );
        // Positive operands: floor and truncation agree, so no surprise there.
        assert_eq!(
            Fixed(1).mul(Fixed(1)).raw(),
            0,
            "tiny positive product floors to 0"
        );
    }

    #[test]
    fn test_div_truncates_toward_zero() {
        // div uses integer `/`, which truncates toward zero. -1 / 3 in Q16.16
        // is -0.3333…; its exact raw is -21845.33…, and integer division
        // truncates the magnitude to 21845 → raw -21845. Flooring toward -inf
        // would instead give -21846.
        assert_eq!(
            Fixed::from_int(-1).div(Fixed::from_int(3)).raw(),
            -21845,
            "div truncates negatives toward zero (not floor)"
        );
        // The positive counterpart truncates to the same magnitude.
        assert_eq!(
            Fixed::from_int(1).div(Fixed::from_int(3)).raw(),
            21845,
            "div truncates positives toward zero"
        );
    }

    #[test]
    fn test_from_ratio_truncates_toward_zero_like_div() {
        // from_ratio shares div's integer-division path, so it truncates too.
        assert_eq!(Fixed::from_ratio(-1, 3).raw(), -21845);
        assert_eq!(Fixed::from_ratio(1, 3).raw(), 21845);
    }

    // --- explicit rounding modes (opt-in; the unsuffixed ops above are
    // unchanged, and Truncate must track them bit-for-bit) ---

    /// Independent oracle for round-half-to-even of the exact rational
    /// `n / d` (`d != 0`): rounds the *magnitude* with `i128` arithmetic, so
    /// it shares neither code nor the floor formulation with the
    /// implementation under test.
    fn half_even_oracle(n: i128, d: i128) -> i128 {
        let negative = (n < 0) != (d < 0);
        let an = if n < 0 { -n } else { n };
        let ad = if d < 0 { -d } else { d };
        let q = an / ad;
        let r = an % ad;
        let rounded = if 2 * r > ad || (2 * r == ad && q % 2 != 0) {
            q + 1
        } else {
            q
        };
        if negative {
            -rounded
        } else {
            rounded
        }
    }

    /// The oracle's results are exact rationals; the API saturates, so the
    /// expected raw value is the oracle clamped to the `i32` raw range.
    fn clamp_raw(wide: i128) -> i32 {
        if wide > i32::MAX as i128 {
            i32::MAX
        } else if wide < i32::MIN as i128 {
            i32::MIN
        } else {
            wide as i32
        }
    }

    #[test]
    fn test_mul_with_rounding_truncate_matches_mul() {
        // Truncate must be a no-op relative to mul, across signs, zeros and
        // the saturation extremes — that identity is the mode's contract.
        let operands = [
            0,
            1,
            -1,
            3,
            -3,
            65536,
            -65536,
            123_456,
            -987_654,
            i32::MAX,
            i32::MIN,
        ];
        for &a in &operands {
            for &b in &operands {
                assert_eq!(
                    Fixed(a).mul_with_rounding(Fixed(b), RoundingMode::Truncate),
                    Fixed(a).mul(Fixed(b)),
                    "truncate mul must equal mul for {a} * {b}"
                );
            }
        }
    }

    #[test]
    fn test_div_with_rounding_truncate_matches_div() {
        // Same identity for division — including the zero divisor, whose
        // sign saturation Truncate must inherit from div.
        let operands = [
            0,
            1,
            -1,
            3,
            -3,
            65536,
            -65536,
            123_456,
            -987_654,
            i32::MAX,
            i32::MIN,
        ];
        for &a in &operands {
            for &b in &operands {
                assert_eq!(
                    Fixed(a).div_with_rounding(Fixed(b), RoundingMode::Truncate),
                    Fixed(a).div(Fixed(b)),
                    "truncate div must equal div for {a} / {b}"
                );
            }
        }
    }

    #[test]
    fn test_div_with_rounding_truncate_matches_from_ratio() {
        // from_ratio shares div's integer-division path, so Truncate must
        // reproduce it from integer operands too.
        for (num, den) in [(1, 3), (-1, 3), (1, -3), (7, 2), (-7, 2), (100, 7)] {
            assert_eq!(
                Fixed::from_int(num)
                    .div_with_rounding(Fixed::from_int(den), RoundingMode::Truncate),
                Fixed::from_ratio(num, den),
                "from_ratio({num}, {den})"
            );
        }
    }

    #[test]
    fn test_mul_round_half_to_even_ties_go_to_even() {
        // raw a × raw 32768 has the exact raw result a/2, so odd `a` lands
        // exactly on a half: 0.5 → 0, 1.5 → 2, 2.5 → 2, 3.5 → 4.
        let half = Fixed(32768);
        let mode = RoundingMode::RoundHalfToEven;
        assert_eq!(Fixed(1).mul_with_rounding(half, mode).raw(), 0);
        assert_eq!(Fixed(3).mul_with_rounding(half, mode).raw(), 2);
        assert_eq!(Fixed(5).mul_with_rounding(half, mode).raw(), 2);
        assert_eq!(Fixed(7).mul_with_rounding(half, mode).raw(), 4);
        // Sign-symmetric: the same ties on negative products.
        assert_eq!(Fixed(-1).mul_with_rounding(half, mode).raw(), 0);
        assert_eq!(Fixed(-3).mul_with_rounding(half, mode).raw(), -2);
        assert_eq!(Fixed(-5).mul_with_rounding(half, mode).raw(), -2);
        assert_eq!(Fixed(-7).mul_with_rounding(half, mode).raw(), -4);
        // A negative multiplier must not change the rule either.
        assert_eq!(Fixed(3).mul_with_rounding(Fixed(-32768), mode).raw(), -2);
    }

    #[test]
    fn test_div_round_half_to_even_ties_go_to_even() {
        // raw a / 2.0 has the exact raw result a/2 — the same tie ladder as
        // the multiply case, through the division path.
        let two = Fixed::from_int(2);
        let mode = RoundingMode::RoundHalfToEven;
        assert_eq!(Fixed(1).div_with_rounding(two, mode).raw(), 0);
        assert_eq!(Fixed(3).div_with_rounding(two, mode).raw(), 2);
        assert_eq!(Fixed(5).div_with_rounding(two, mode).raw(), 2);
        assert_eq!(Fixed(7).div_with_rounding(two, mode).raw(), 4);
        assert_eq!(Fixed(-1).div_with_rounding(two, mode).raw(), 0);
        assert_eq!(Fixed(-3).div_with_rounding(two, mode).raw(), -2);
        assert_eq!(Fixed(-5).div_with_rounding(two, mode).raw(), -2);
        assert_eq!(Fixed(-7).div_with_rounding(two, mode).raw(), -4);
        // A negative divisor flips the sign, not the tie rule.
        assert_eq!(
            Fixed(3).div_with_rounding(Fixed::from_int(-2), mode).raw(),
            -2
        );
        assert_eq!(
            Fixed(-3).div_with_rounding(Fixed::from_int(-2), mode).raw(),
            2
        );
    }

    #[test]
    fn test_mul_round_half_to_even_rounds_to_nearest_off_tie() {
        // raw a × raw 16384 has the exact raw result a/4: quarters sit
        // strictly inside a unit, so nearest decides — 0.25 → 0, 0.75 → 1.
        let quarter = Fixed(16384);
        let mode = RoundingMode::RoundHalfToEven;
        assert_eq!(Fixed(1).mul_with_rounding(quarter, mode).raw(), 0);
        assert_eq!(Fixed(3).mul_with_rounding(quarter, mode).raw(), 1);
        assert_eq!(Fixed(-1).mul_with_rounding(quarter, mode).raw(), 0);
        assert_eq!(Fixed(-3).mul_with_rounding(quarter, mode).raw(), -1);
    }

    #[test]
    fn test_div_round_half_to_even_rounds_to_nearest_off_tie() {
        // 2/3 and 1/6 are the classic cases where nearest and truncation
        // part ways: raw 43690.67 rounds up to 43691, where div's
        // truncation keeps 43690.
        let mode = RoundingMode::RoundHalfToEven;
        assert_eq!(
            Fixed::from_int(2)
                .div_with_rounding(Fixed::from_int(3), mode)
                .raw(),
            43691
        );
        assert_eq!(
            Fixed::from_int(-2)
                .div_with_rounding(Fixed::from_int(3), mode)
                .raw(),
            -43691
        );
        assert_eq!(
            Fixed::from_int(1)
                .div_with_rounding(Fixed::from_int(6), mode)
                .raw(),
            10923
        );
        // Below the half, nearest still rounds down, agreeing with div.
        assert_eq!(
            Fixed::from_int(1).div_with_rounding(Fixed::from_int(3), mode),
            Fixed::from_int(1).div(Fixed::from_int(3))
        );
    }

    #[test]
    fn test_mul_round_half_to_even_matches_i128_oracle() {
        // A deterministic grid — small values (dense in exact halves),
        // power-of-two edges and the i32 extremes — checked against the
        // independent magnitude-based oracle.
        let mode = RoundingMode::RoundHalfToEven;
        let mut values: Vec<i32> = (-64..=64).collect();
        values.extend([
            32767,
            32768,
            32769,
            -32768,
            -32769,
            65535,
            65536,
            1 << 20,
            -(1 << 20),
            1 << 30,
            -(1 << 30),
            i32::MAX,
            i32::MIN,
        ]);
        for &a in &values {
            for &b in &values {
                let exact = (a as i128) * (b as i128);
                let expected = clamp_raw(half_even_oracle(exact, 65536));
                assert_eq!(
                    Fixed(a).mul_with_rounding(Fixed(b), mode).raw(),
                    expected,
                    "mul {a} * {b}"
                );
            }
        }
    }

    #[test]
    fn test_div_round_half_to_even_matches_i128_oracle() {
        // Same grid through the division path (zero divisors are pinned
        // separately in test_with_rounding_saturates_and_handles_zero_divisor).
        let mode = RoundingMode::RoundHalfToEven;
        let mut values: Vec<i32> = (-64..=64).collect();
        values.extend([
            32768,
            -32768,
            65536,
            -65536,
            1 << 20,
            -(1 << 20),
            i32::MAX,
            i32::MIN,
        ]);
        for &a in &values {
            for &b in &values {
                if b == 0 {
                    continue;
                }
                let exact_num = (a as i128) << 16;
                let expected = clamp_raw(half_even_oracle(exact_num, b as i128));
                assert_eq!(
                    Fixed(a).div_with_rounding(Fixed(b), mode).raw(),
                    expected,
                    "div {a} / {b}"
                );
            }
        }
    }

    #[test]
    fn test_with_rounding_saturates_and_handles_zero_divisor() {
        for mode in [RoundingMode::Truncate, RoundingMode::RoundHalfToEven] {
            // Saturation keeps the sign in both modes (never flips).
            assert_eq!(
                Fixed::MAX.mul_with_rounding(Fixed::from_int(2), mode),
                Fixed::MAX
            );
            assert_eq!(
                Fixed::MIN.mul_with_rounding(Fixed::from_int(2), mode),
                Fixed::MIN
            );
            assert_eq!(Fixed::MAX.div_with_rounding(Fixed(1), mode), Fixed::MAX);
            assert_eq!(Fixed::MIN.div_with_rounding(Fixed(1), mode), Fixed::MIN);
            // Zero divisor saturates by the dividend's sign, exactly like div.
            assert_eq!(
                Fixed::from_int(5)
                    .div_with_rounding(Fixed::ZERO, mode)
                    .raw(),
                i32::MAX
            );
            assert_eq!(
                Fixed::from_int(-5)
                    .div_with_rounding(Fixed::ZERO, mode)
                    .raw(),
                i32::MIN
            );
        }
    }

    #[test]
    fn test_with_rounding_exact_results_agree_in_both_modes() {
        // Where the exact result is representable, rounding has nothing to
        // discard and both modes — and the unsuffixed ops — must agree.
        let three = Fixed::from_int(3);
        let two = Fixed::from_int(2);
        for mode in [RoundingMode::Truncate, RoundingMode::RoundHalfToEven] {
            assert_eq!(three.mul_with_rounding(two, mode), Fixed::from_int(6));
            assert_eq!(Fixed::from_int(6).div_with_rounding(two, mode), three);
        }
        assert_eq!(three.mul(two), Fixed::from_int(6));
        assert_eq!(Fixed::from_int(6).div(two), three);
    }

    #[test]
    fn test_with_rounding_is_deterministic() {
        // Same inputs, same mode, twice: bit-identical outputs. Pure
        // integer code should make this trivial — the pin exists so a
        // future "optimisation" through floats fails loudly.
        let cases = [
            (Fixed(3), Fixed(32768)),
            (Fixed(-5), Fixed(123_457)),
            (Fixed::from_int(2), Fixed::from_int(3)),
            (Fixed::from_int(-7), Fixed::from_int(6)),
        ];
        for mode in [RoundingMode::Truncate, RoundingMode::RoundHalfToEven] {
            for (a, b) in cases {
                let first_mul = a.mul_with_rounding(b, mode);
                let second_mul = a.mul_with_rounding(b, mode);
                assert_eq!(first_mul, second_mul);
                let first_div = a.div_with_rounding(b, mode);
                let second_div = a.div_with_rounding(b, mode);
                assert_eq!(first_div, second_div);
            }
        }
    }

    #[test]
    fn test_to_int_trunc_floors_negatives() {
        // Despite its name, to_int_trunc is a bare arithmetic `>> 16`, so it
        // floors toward -inf rather than truncating toward zero. This pins
        // that documented behaviour (and its divergence from the name) so a
        // well-meaning "fix" toward true truncation can't silently shift the
        // pinned-hash simulation.
        assert_eq!(
            (-Fixed::from_ratio(3, 2)).to_int_trunc(),
            -2,
            "-1.5 floors to -2"
        );
        assert_eq!(
            Fixed::from_ratio(3, 2).to_int_trunc(),
            1,
            "1.5 truncates to 1"
        );
        assert_eq!(
            Fixed::from_int(-2).to_int_trunc(),
            -2,
            "exact negatives are unchanged"
        );
    }

    #[test]
    fn test_round_negative_half() {
        // -0.5 rounds to 0 (half-up convention: -0.5 + 0.5 = 0, then floor = 0)
        let neg_half = -Fixed::from_ratio(1, 2);
        assert_eq!(neg_half.round(), Fixed::ZERO);
    }

    #[test]
    fn test_fract_positive() {
        let f = Fixed::from_ratio(3, 2).fract(); // fract(1.5) = 0.5
        assert_eq!(f, Fixed::from_ratio(1, 2));
    }

    #[test]
    fn test_fract_negative() {
        let f = (-(Fixed::from_ratio(3, 2))).fract(); // fract(-1.5) = 0.5 (floor convention)
        assert_eq!(f, Fixed::from_ratio(1, 2));
    }

    #[test]
    fn test_fract_integer_is_zero() {
        assert_eq!(Fixed::from_int(3).fract(), Fixed::ZERO);
        assert_eq!(Fixed::from_int(-2).fract(), Fixed::ZERO);
    }

    #[test]
    fn test_to_int_round_half_rounds_up() {
        // 0.5 → 1, -0.5 → 0 (floor-convention ties).
        assert_eq!(Fixed::from_ratio(1, 2).to_int_round(), 1);
        assert_eq!((-Fixed::from_ratio(1, 2)).to_int_round(), 0);
    }

    #[test]
    fn test_to_int_round_integer_unchanged() {
        assert_eq!(Fixed::from_int(3).to_int_round(), 3);
        assert_eq!(Fixed::from_int(-2).to_int_round(), -2);
    }

    #[test]
    fn test_to_int_round_fraction_truncated() {
        assert_eq!(Fixed::from_ratio(7, 4).to_int_round(), 2); // 1.75 → 2
        assert_eq!(Fixed::from_ratio(5, 4).to_int_round(), 1); // 1.25 → 1
    }

    #[test]
    fn test_min_max_return_extremes() {
        let a = Fixed::from_int(3);
        let b = Fixed::from_int(7);
        assert_eq!(a.min(b), a);
        assert_eq!(a.max(b), b);
        assert_eq!(b.min(a), a);
        assert_eq!(b.max(a), b);
    }

    #[test]
    fn test_min_max_equal_returns_self() {
        let v = Fixed::from_ratio(3, 4);
        assert_eq!(v.min(v), v);
        assert_eq!(v.max(v), v);
    }

    #[test]
    fn test_recip_of_two() {
        // 1 / 2.0 = 0.5
        let result = Fixed::from_int(2).recip();
        let expected = Fixed::from_ratio(1, 2);
        let diff = (result.raw() - expected.raw()).abs();
        assert!(diff <= 2, "recip(2) off by {diff} LSBs");
    }

    #[test]
    fn test_recip_of_zero_saturates() {
        // 1 / 0 → Fixed::MAX (saturating divide)
        assert_eq!(Fixed::ZERO.recip(), Fixed::MAX);
    }

    #[test]
    fn test_hypot_3_4_gives_5() {
        let a = Fixed::from_int(3);
        let b = Fixed::from_int(4);
        let h = Fixed::hypot(a, b);
        // sqrt(9 + 16) = 5.0 exactly in Q16.16
        assert_eq!(h, Fixed::from_int(5));
    }

    #[test]
    fn test_hypot_zero_gives_zero() {
        assert_eq!(Fixed::hypot(Fixed::ZERO, Fixed::ZERO), Fixed::ZERO);
    }

    #[test]
    fn test_hypot_symmetric() {
        let a = Fixed::from_int(6);
        let b = Fixed::from_int(8);
        assert_eq!(Fixed::hypot(a, b), Fixed::hypot(b, a));
    }

    #[test]
    fn test_pow_zero_is_one() {
        assert_eq!(Fixed::from_int(7).pow(0), Fixed::ONE);
        assert_eq!(Fixed::ZERO.pow(0), Fixed::ONE);
    }

    #[test]
    fn test_pow_one_is_self() {
        let v = Fixed::from_ratio(3, 2);
        assert_eq!(v.pow(1), v);
    }

    #[test]
    fn test_pow_squares_and_cubes() {
        assert_eq!(Fixed::from_int(3).pow(2), Fixed::from_int(9));
        assert_eq!(Fixed::from_int(2).pow(3), Fixed::from_int(8));
        // (1/2)^2 = 1/4
        assert_eq!(Fixed::from_ratio(1, 2).pow(2), Fixed::from_ratio(1, 4));
    }

    #[test]
    fn test_pow_saturates_not_wraps() {
        // 30000^2 far exceeds the Q16.16 range → pins to MAX, never flips sign.
        let r = Fixed::from_int(30000).pow(2);
        assert_eq!(r.raw(), i32::MAX);
    }

    #[test]
    fn test_is_zero_only_for_zero() {
        assert!(Fixed::ZERO.is_zero());
        assert!(!Fixed::ONE.is_zero());
        assert!(!Fixed::from_int(-1).is_zero());
    }

    #[test]
    fn test_is_positive_for_positive_values() {
        assert!(Fixed::ONE.is_positive());
        assert!(!Fixed::ZERO.is_positive());
        assert!(!Fixed::from_int(-1).is_positive());
    }

    #[test]
    fn test_is_negative_for_negative_values() {
        assert!(Fixed::from_int(-1).is_negative());
        assert!(!Fixed::ZERO.is_negative());
        assert!(!Fixed::ONE.is_negative());
    }

    #[test]
    fn test_is_integer_whole_numbers() {
        assert!(Fixed::from_int(0).is_integer());
        assert!(Fixed::from_int(5).is_integer());
        assert!(Fixed::from_int(-3).is_integer());
    }

    #[test]
    fn test_is_integer_fractional_returns_false() {
        assert!(!Fixed::from_ratio(1, 2).is_integer());
        assert!(!Fixed::from_ratio(3, 4).is_integer());
        assert!(!Fixed::from_ratio(-1, 3).is_integer());
    }

    #[test]
    fn test_is_integer_floor_and_ceil() {
        let v = Fixed::from_ratio(7, 2);
        assert!(!v.is_integer());
        assert!(v.floor().is_integer());
        assert!(v.ceil().is_integer());
    }

    #[test]
    fn test_clamp01_clamps_below_zero() {
        assert_eq!(Fixed::from_int(-5).clamp01(), Fixed::ZERO);
    }

    #[test]
    fn test_clamp01_clamps_above_one() {
        assert_eq!(Fixed::from_int(3).clamp01(), Fixed::ONE);
    }

    #[test]
    fn test_clamp01_interior_unchanged() {
        let half = Fixed::from_ratio(1, 2);
        assert_eq!(half.clamp01(), half);
    }

    #[test]
    fn test_abs_diff_positive_operands() {
        let a = Fixed::from_int(5);
        let b = Fixed::from_int(3);
        assert_eq!(a.abs_diff(b), Fixed::from_int(2));
        assert_eq!(b.abs_diff(a), Fixed::from_int(2));
    }

    #[test]
    fn test_abs_diff_across_zero() {
        let a = Fixed::from_int(-2);
        let b = Fixed::from_int(3);
        assert_eq!(a.abs_diff(b), Fixed::from_int(5));
    }

    #[test]
    fn test_abs_diff_equal_is_zero() {
        let a = Fixed::from_ratio(7, 4);
        assert_eq!(a.abs_diff(a), Fixed::ZERO);
    }

    // --- pow2 ---

    #[test]
    fn test_pow2_integer_two() {
        assert_eq!(Fixed::from_int(2).pow2(), Fixed::from_int(4));
    }

    #[test]
    fn test_pow2_negative_same_as_positive() {
        let pos = Fixed::from_int(3).pow2();
        let neg = Fixed::from_int(-3).pow2();
        assert_eq!(pos, neg);
    }

    #[test]
    fn test_pow2_zero_is_zero() {
        assert_eq!(Fixed::ZERO.pow2(), Fixed::ZERO);
    }

    // --- step_toward ---

    #[test]
    fn test_step_toward_advances_by_step() {
        let v = Fixed::from_int(0).step_toward(Fixed::from_int(10), Fixed::from_int(3));
        assert_eq!(v, Fixed::from_int(3));
    }

    #[test]
    fn test_step_toward_does_not_overshoot() {
        let v = Fixed::from_int(8).step_toward(Fixed::from_int(10), Fixed::from_int(5));
        assert_eq!(v, Fixed::from_int(10));
    }

    #[test]
    fn test_step_toward_already_at_target() {
        let v = Fixed::from_int(7).step_toward(Fixed::from_int(7), Fixed::from_int(3));
        assert_eq!(v, Fixed::from_int(7));
    }

    #[test]
    fn test_step_toward_decreasing() {
        let v = Fixed::from_int(10).step_toward(Fixed::from_int(0), Fixed::from_int(4));
        assert_eq!(v, Fixed::from_int(6));
    }

    // --- in_range ---

    #[test]
    fn test_in_range_inclusive_bounds() {
        let lo = Fixed::from_int(1);
        let hi = Fixed::from_int(5);
        assert!(Fixed::from_int(1).in_range(lo, hi));
        assert!(Fixed::from_int(5).in_range(lo, hi));
        assert!(Fixed::from_int(3).in_range(lo, hi));
    }

    #[test]
    fn test_in_range_outside_returns_false() {
        let lo = Fixed::from_int(1);
        let hi = Fixed::from_int(5);
        assert!(!Fixed::from_int(0).in_range(lo, hi));
        assert!(!Fixed::from_int(6).in_range(lo, hi));
    }

    #[test]
    fn test_in_range_inverted_bounds_always_false() {
        assert!(!Fixed::from_int(3).in_range(Fixed::from_int(5), Fixed::from_int(1)));
    }

    // --- mid ---

    #[test]
    fn test_mid_integers() {
        let a = Fixed::from_int(2);
        let b = Fixed::from_int(8);
        assert_eq!(a.mid(b), Fixed::from_int(5));
    }

    #[test]
    fn test_mid_symmetric() {
        let a = Fixed::from_int(3);
        let b = Fixed::from_int(9);
        assert_eq!(a.mid(b), b.mid(a));
    }

    #[test]
    fn test_mid_self_is_identity() {
        let v = Fixed::from_int(7);
        assert_eq!(v.mid(v), v);
    }

    #[test]
    fn test_mid_odd_sum_floors_toward_neg_infinity() {
        // An odd raw sum must floor toward -inf (matching `floor`/`fract`),
        // NOT truncate toward zero. mid(raw -1, raw 0) == raw -1, not 0.
        assert_eq!(Fixed(-1).mid(Fixed(0)).raw(), -1, "negative odd sum floors");
        assert_eq!(Fixed(-3).mid(Fixed(0)).raw(), -2, "(-3+0)>>1 == -2");
        // Positive odd sum: floor and truncate agree.
        assert_eq!(Fixed(1).mid(Fixed(0)).raw(), 0, "(1+0)>>1 == 0");
        assert_eq!(Fixed(3).mid(Fixed(0)).raw(), 1, "(3+0)>>1 == 1");
    }

    #[test]
    fn test_mid_extremes_no_overflow() {
        // The i64 intermediate must prevent overflow at the extremes.
        assert_eq!(Fixed::MAX.mid(Fixed::MAX), Fixed::MAX);
        assert_eq!(Fixed::MIN.mid(Fixed::MIN), Fixed::MIN);
        // Midpoint of the full span floors to raw -1 ((MAX+MIN)>>1 = -1>>1 = -1).
        assert_eq!(Fixed::MAX.mid(Fixed::MIN).raw(), -1);
    }

    #[test]
    fn test_signum_positive() {
        assert_eq!(Fixed::from_int(5).signum(), 1);
        assert_eq!(Fixed(0x0001).signum(), 1);
    }

    #[test]
    fn test_signum_negative() {
        assert_eq!(Fixed::from_int(-5).signum(), -1);
        assert_eq!(Fixed(-0x0001).signum(), -1);
    }

    #[test]
    fn test_signum_zero() {
        assert_eq!(Fixed::ZERO.signum(), 0);
    }

    #[test]
    fn test_signum_extremes() {
        assert_eq!(Fixed::MAX.signum(), 1);
        assert_eq!(Fixed::MIN.signum(), -1);
    }

    // --- checked/wrapping/overflowing arithmetic matrix ---

    #[test]
    fn test_checked_add_normal_and_overflow() {
        assert_eq!(
            Fixed::from_int(2).checked_add(Fixed::from_int(3)),
            Some(Fixed::from_int(5))
        );
        // i32::MAX + 1 overflows the raw i32: must be None, not a saturated Some.
        assert_eq!(Fixed(i32::MAX).checked_add(Fixed::from_int(1)), None);
    }

    #[test]
    fn test_checked_sub_normal_and_overflow() {
        assert_eq!(
            Fixed::from_int(5).checked_sub(Fixed::from_int(3)),
            Some(Fixed::from_int(2))
        );
        // i32::MIN - 1 overflows the raw i32: must be None, not a saturated Some.
        assert_eq!(Fixed(i32::MIN).checked_sub(Fixed::from_int(1)), None);
    }

    #[test]
    fn test_saturating_sub_matches_operator_and_normal_case() {
        assert_eq!(
            Fixed::from_int(5).saturating_sub(Fixed::from_int(3)),
            Fixed::from_int(2)
        );
        // Named method must agree exactly with the `-` operator, including at
        // the saturating boundary.
        let small = Fixed(i32::MIN);
        assert_eq!(
            small.saturating_sub(Fixed::from_int(1)),
            small - Fixed::from_int(1)
        );
        assert_eq!(small.saturating_sub(Fixed::from_int(1)).raw(), i32::MIN);
    }

    #[test]
    fn test_wrapping_add_normal_and_wraps() {
        assert_eq!(
            Fixed::from_int(2).wrapping_add(Fixed::from_int(3)),
            Fixed::from_int(5)
        );
        // i32::MAX + 1 wraps around to i32::MIN, unlike the saturating `+`.
        assert_eq!(Fixed(i32::MAX).wrapping_add(Fixed(1)), Fixed(i32::MIN));
    }

    #[test]
    fn test_wrapping_sub_normal_and_wraps() {
        assert_eq!(
            Fixed::from_int(5).wrapping_sub(Fixed::from_int(3)),
            Fixed::from_int(2)
        );
        // i32::MIN - 1 wraps around to i32::MAX, unlike the saturating `-`.
        assert_eq!(Fixed(i32::MIN).wrapping_sub(Fixed(1)), Fixed(i32::MAX));
    }

    #[test]
    fn test_overflowing_add_normal_and_overflow() {
        assert_eq!(
            Fixed::from_int(2).overflowing_add(Fixed::from_int(3)),
            (Fixed::from_int(5), false)
        );
        assert_eq!(
            Fixed(i32::MAX).overflowing_add(Fixed(1)),
            (Fixed(i32::MIN), true)
        );
    }

    #[test]
    fn test_overflowing_sub_normal_and_overflow() {
        assert_eq!(
            Fixed::from_int(5).overflowing_sub(Fixed::from_int(3)),
            (Fixed::from_int(2), false)
        );
        assert_eq!(
            Fixed(i32::MIN).overflowing_sub(Fixed(1)),
            (Fixed(i32::MAX), true)
        );
    }

    #[test]
    fn test_checked_mul_normal_and_overflow() {
        let half = Fixed::from_ratio(1, 2);
        assert_eq!(half.checked_mul(half), Some(Fixed::from_ratio(1, 4)));
        let big = Fixed::from_int(30000);
        assert_eq!(big.checked_mul(big), None);
    }

    #[test]
    fn test_checked_div_normal_zero_and_overflow() {
        let a = Fixed::from_int(6);
        let b = Fixed::from_int(3);
        assert_eq!(a.checked_div(b), Some(Fixed::from_int(2)));
        // Zero divisor: `div` saturates by sign, `checked_div` must be None.
        assert_eq!(Fixed::from_int(5).checked_div(Fixed::ZERO), None);
        // MAX / 0.5 doubles the raw value past i32::MAX: `div` would saturate,
        // `checked_div` must return None instead.
        let half = Fixed::from_ratio(1, 2);
        assert_eq!(Fixed(i32::MAX).checked_div(half), None);
    }

    // --- i64 intermediate width is provably sufficient (see module docs) ---

    /// Every raw value that can sit at a sign/magnitude extreme, plus a few
    /// ordinary ones. If the `i64` product bound holds here it holds
    /// everywhere, since `|a·b|` is maximised at the extremes.
    const EXTREME_RAWS: [i32; 9] = [
        i32::MIN,
        i32::MIN + 1,
        -ONE,
        -1,
        0,
        1,
        ONE,
        i32::MAX - 1,
        i32::MAX,
    ];

    #[test]
    fn test_mul_i64_intermediate_cannot_overflow() {
        // The claim: widening both raws to i64 and multiplying never overflows.
        // checked_mul returning Some for every extreme pair is the machine
        // proof of |a·b| <= 2^62 < i64::MAX.
        for &a in &EXTREME_RAWS {
            for &b in &EXTREME_RAWS {
                assert!(
                    (a as i64).checked_mul(b as i64).is_some(),
                    "i64 product overflowed for raws {a} * {b}"
                );
            }
        }
        // The worst case is exactly i32::MIN squared = 2^62.
        let worst = (i32::MIN as i64) * (i32::MIN as i64);
        assert_eq!(worst, 1i64 << 62);
        assert!(worst < i64::MAX, "2^62 fits in i64 with a bit to spare");
    }

    #[test]
    fn test_div_i64_intermediate_cannot_overflow() {
        // The numerator is the raw widened then shifted left by FRAC_BITS.
        for &a in &EXTREME_RAWS {
            let shifted = (a as i64)
                .checked_shl(FRAC_BITS)
                .expect("raw << 16 must fit in i64");
            assert!(
                shifted.abs() <= 1i64 << 47,
                "|raw << 16| must stay within 2^47, got {shifted}"
            );
            // i64::MIN / -1 is the only overflowing division; the numerator
            // never reaches i64::MIN, so it is unreachable.
            assert_ne!(shifted, i64::MIN);
            for &b in &EXTREME_RAWS {
                if b != 0 {
                    assert!(
                        shifted.checked_div(b as i64).is_some(),
                        "i64 division overflowed for raws {a} / {b}"
                    );
                }
            }
        }
    }

    #[test]
    fn test_mul_at_extremes_matches_widened_reference() {
        // Behavioural counterpart: at every extreme the public op agrees with
        // the exact i64 computation it claims to perform. Running to completion
        // is itself the evidence that no intermediate overflowed.
        for &a in &EXTREME_RAWS {
            for &b in &EXTREME_RAWS {
                let reference = Fixed::from_wide(((a as i64) * (b as i64)) >> FRAC_BITS);
                assert_eq!(
                    Fixed(a).mul(Fixed(b)),
                    reference,
                    "mul disagreed with the widened reference at raws {a} * {b}"
                );
            }
        }
        // A product far outside the representable range clamps to MAX/MIN.
        assert_eq!(Fixed::MAX.mul(Fixed::MAX), Fixed::MAX);
        assert_eq!(Fixed::MAX.mul(Fixed::MIN), Fixed::MIN);
    }

    #[test]
    fn test_div_at_extremes_matches_widened_reference() {
        for &a in &EXTREME_RAWS {
            for &b in &EXTREME_RAWS {
                let out = Fixed(a).div(Fixed(b));
                if b == 0 {
                    // Documented divide-by-zero-safe: saturates by the
                    // numerator's sign rather than panicking, with a
                    // non-negative numerator (including zero) giving MAX.
                    let expect = if a >= 0 { Fixed::MAX } else { Fixed::MIN };
                    assert_eq!(out, expect, "div by zero at raw {a}");
                } else {
                    let reference = Fixed::from_wide(((a as i64) << FRAC_BITS) / (b as i64));
                    assert_eq!(
                        out, reference,
                        "div disagreed with the widened reference at raws {a} / {b}"
                    );
                }
            }
        }
    }

    #[test]
    fn test_mul_i64_bound_holds_over_a_wide_sweep() {
        // Beyond the extremes: sweep a large spread of raw magnitudes and
        // confirm the bound never comes close to the i64 ceiling.
        let mut rng = crate::rng::SplitMix64::new(0xF1_7ED);
        for _ in 0..20_000 {
            let a = rng.next_u64() as i32;
            let b = rng.next_u64() as i32;
            let product = (a as i64)
                .checked_mul(b as i64)
                .expect("i64 product must never overflow");
            assert!(product.abs() <= 1i64 << 62);
            // And the public op agrees with the widened reference computation.
            let expect = Fixed::from_wide(product >> FRAC_BITS);
            assert_eq!(Fixed(a).mul(Fixed(b)), expect);
        }
    }

    // ── exp / log family ───────────────────────────────────────────────────

    #[test]
    fn test_exp2_integer_exponents_exact() {
        // Powers of two are the identity the whole table exists to preserve:
        // 2^k must come out bit-exact.
        for k in 0..=14 {
            assert_eq!(
                Fixed::from_int(k).exp2(),
                Fixed::from_int(1 << k),
                "exp2({k})"
            );
        }
        for k in 1..=16 {
            assert_eq!(
                Fixed::from_int(-k).exp2(),
                Fixed::from_ratio(1, 1 << k),
                "exp2(-{k})"
            );
        }
        assert_eq!(Fixed::ZERO.exp2(), Fixed::ONE);
    }

    #[test]
    fn test_exp2_half_is_sqrt2() {
        // 2^0.5 = √2 ≈ 1.41421356 → raw ≈ 92682.
        let half = Fixed::from_ratio(1, 2);
        approx(half.exp2(), Fixed::from_ratio(1_414_214, 1_000_000), 4);
        // And it squares back to 2 within mul rounding.
        approx(half.exp2().pow2(), Fixed::from_int(2), 4);
    }

    #[test]
    fn test_exp2_saturates() {
        assert_eq!(Fixed::from_int(15).exp2(), Fixed::MAX);
        assert_eq!(Fixed::from_int(100).exp2(), Fixed::MAX);
        assert_eq!(Fixed::MAX.exp2(), Fixed::MAX);
        assert_eq!(Fixed::from_int(-20).exp2(), Fixed::ZERO);
        assert_eq!(Fixed::MIN.exp2(), Fixed::ZERO);
        // exp2(-17) rounds to the last ulp; exp2(-18) underflows to zero.
        assert_eq!(Fixed::from_int(-17).exp2().raw(), 1);
        assert_eq!(Fixed::from_int(-18).exp2(), Fixed::ZERO);
    }

    #[test]
    fn test_exp2_monotone_and_oracle() {
        // Sweep the interior range against the f64 oracle (tests may use
        // floats — only library code is integer-pure). The frac-product error
        // (≤ ~8 ulps of the [1,2) mantissa) is amplified by 2^floor(x) in the
        // output, so the tolerance is relative, not absolute.
        let mut rng = crate::rng::SplitMix64::new(0xE9_02);
        for _ in 0..20_000 {
            let raw = -(12 << FRAC_BITS) + (rng.below(27u32 << 16) as i32);
            let got = Fixed(raw).exp2();
            let want = 2f64.powf(raw as f64 / 65536.0) * 65536.0;
            let diff = (got.raw() as f64 - want).abs();
            assert!(
                diff <= 8.0 + want * 2.5e-4,
                "exp2({raw}) = {} vs {want} (diff {diff})",
                got.raw()
            );
        }
        let mut last = Fixed::ZERO;
        for raw in (-12 << FRAC_BITS)..(15 << FRAC_BITS) {
            let got = Fixed(raw).exp2();
            assert!(got >= last, "exp2 must be non-decreasing at raw {raw}");
            last = got;
        }
    }

    #[test]
    fn test_log2_powers_exact() {
        assert_eq!(Fixed::ONE.log2(), Fixed::ZERO);
        for k in 1..=14 {
            assert_eq!(
                Fixed::from_int(1 << k).log2(),
                Fixed::from_int(k),
                "log2(2^{k})"
            );
        }
        for k in 1..=16 {
            assert_eq!(
                Fixed::from_ratio(1, 1 << k).log2(),
                Fixed::from_int(-k),
                "log2(2^-{k})"
            );
        }
    }

    #[test]
    fn test_log2_nonpositive_saturates() {
        assert_eq!(Fixed::ZERO.log2(), Fixed::MIN);
        assert_eq!(Fixed::from_int(-3).log2(), Fixed::MIN);
        assert_eq!(Fixed::MIN.log2(), Fixed::MIN);
    }

    #[test]
    fn test_log2_oracle() {
        // |got − log2(x)| ≤ 4 ulps across the positive range.
        let mut rng = crate::rng::SplitMix64::new(0x10_62);
        for _ in 0..20_000 {
            let raw = 1 + (rng.next_u64() % (i32::MAX as u64 - 1)) as i32;
            let got = Fixed(raw).log2();
            let want = (raw as f64 / 65536.0).log2() * 65536.0;
            assert!(
                (got.raw() as f64 - want).abs() <= 4.0,
                "log2({raw}) = {} vs {want}",
                got.raw()
            );
        }
    }

    #[test]
    fn test_exp2_log2_roundtrip() {
        // log2∘exp2 ≈ id, with a scale-aware tolerance: the exp2 output has
        // granularity 1 raw unit, so |log2(r) − x| can reach ~1/(2r·ln2) in
        // value — i.e. ~2¹⁶/(2r·ln2) raw — larger for tinier outputs.
        for raw in (-15 << FRAC_BITS)..(15 << FRAC_BITS) {
            let mid = Fixed(raw).exp2();
            if mid == Fixed::ZERO || mid == Fixed::MAX {
                continue;
            }
            let back = mid.log2();
            let diff = (back.raw() as i64 - raw as i64).abs();
            // |log2(r) − x| ≤ ~2¹⁶/(2r·ln2) (bucket width) + log2/exp2 ulps
            // and the round-half-up tail; +8 covers the slack at mid scale.
            let bound = (131072i64 / mid.raw() as i64).max(2) + 8;
            assert!(
                diff <= bound,
                "log2(exp2({raw})) = {}, off by {diff} (bound {bound})",
                back.raw()
            );
        }
        let mut rng = crate::rng::SplitMix64::new(0x7E_57);
        for _ in 0..20_000 {
            let raw = 1 + (rng.next_u64() % (i32::MAX as u64 - 1)) as i32;
            let back = Fixed(raw).log2().exp2();
            let rel = (back.raw() as i64 - raw as i64).unsigned_abs() as f64 / raw as f64;
            assert!(
                rel <= 2.0e-4,
                "exp2(log2({raw})) = {}, rel {rel}",
                back.raw()
            );
        }
    }

    #[test]
    fn test_exp_ln_roundtrip_and_values() {
        // exp(0) = 1; exp(1) ≈ e; ln(e) ≈ 1 through the identity.
        assert_eq!(Fixed::ZERO.exp(), Fixed::ONE);
        approx(Fixed::ONE.exp(), Fixed::from_ratio(2_718_282, 1_000_000), 8);
        approx(Fixed::ONE.ln(), Fixed::ZERO, 4);
        // ln(2) = 0.6931 ≈ LN2_RAW.
        approx(Fixed::from_int(2).ln(), Fixed(LN2_RAW), 4);
        let mut rng = crate::rng::SplitMix64::new(0xAB_E1);
        for _ in 0..10_000 {
            let raw = 1 + (rng.next_u64() % (300u64 << 16)) as i32; // x ≤ ~300
            let back = Fixed(raw).ln().exp();
            let rel = (back.raw() as i64 - raw as i64).unsigned_abs() as f64 / raw as f64;
            assert!(rel <= 1.0e-3, "exp(ln({raw})) = {}, rel {rel}", back.raw());
        }
    }

    #[test]
    fn test_exp_extremes_saturate() {
        // e^11.1 > 32767 ⇒ MAX; e^-18 < ulp ⇒ 0.
        assert_eq!(Fixed::from_int(12).exp(), Fixed::MAX);
        assert_eq!(Fixed::from_int(-18).exp(), Fixed::ZERO);
        assert_eq!(Fixed::MAX.exp(), Fixed::MAX);
        assert_eq!(Fixed::MIN.exp(), Fixed::ZERO);
    }

    #[test]
    fn test_powf_cases() {
        let two = Fixed::from_int(2);
        let three = Fixed::from_int(3);
        // Integer exponents agree with `pow` (±table error for non-power bases).
        approx(three.powf(two), Fixed::from_int(9), 64);
        assert_eq!(two.powf(Fixed::from_int(10)), Fixed::from_int(1024));
        approx(
            two.powf(Fixed::from_ratio(1, 2)),
            Fixed::from_int(2).sqrt(),
            4,
        );
        assert_eq!(two.powf(Fixed::ZERO), Fixed::ONE);
        approx(
            Fixed::from_int(10).powf(Fixed::ZERO - Fixed::ONE),
            Fixed::from_ratio(1, 10),
            4,
        );
        // Non-positive base: documented zero, never a panic or a NaN-like.
        assert_eq!(Fixed::ZERO.powf(two), Fixed::ZERO);
        assert_eq!((Fixed::ZERO - two).powf(two), Fixed::ZERO);
        // Overflow saturates through exp2.
        assert_eq!(Fixed::from_int(5).powf(Fixed::from_int(20)), Fixed::MAX);
    }

    #[test]
    fn test_exp_log_deterministic() {
        // Same input → byte-identical output (integer-only, no global state).
        let x = Fixed(123_456);
        assert_eq!(x.exp2(), x.exp2());
        assert_eq!(x.log2(), x.log2());
        assert_eq!(x.ln(), x.ln());
        assert_eq!(x.exp(), x.exp());
        assert_eq!(
            x.powf(Fixed::from_ratio(3, 2)),
            x.powf(Fixed::from_ratio(3, 2))
        );
    }

    #[test]
    fn test_inverse_trig_exact_endpoints_and_clamping() {
        let one = Fixed::ONE;
        assert_eq!(one.asin(), Fixed(HALF_PI));
        assert_eq!((-one).asin(), Fixed(-HALF_PI));
        assert_eq!(one.acos(), Fixed::ZERO);
        assert_eq!((-one).acos(), Fixed(PI));
        assert_eq!(Fixed::ZERO.acos(), Fixed(HALF_PI));
        // Out-of-domain inputs clamp to the nearest endpoint, never panic.
        assert_eq!(Fixed::from_int(2).asin(), Fixed(HALF_PI));
        assert_eq!(Fixed::MIN.asin(), Fixed(-HALF_PI));
        assert_eq!(Fixed::MAX.acos(), Fixed::ZERO);
        assert_eq!(Fixed::MIN.acos(), Fixed(PI));
        approx(Fixed::ZERO.asin(), Fixed::ZERO, 4);
        approx(Fixed::ZERO.atan(), Fixed::ZERO, 4);
        approx(one.atan(), Fixed(HALF_PI / 2), 64);
        approx((-one).atan(), Fixed(-HALF_PI / 2), 64);
    }

    #[test]
    fn test_inverse_trig_inverts_the_forward_functions() {
        // Oracle: the forward CORDIC functions. sin(asin x) = x, cos(acos x) = x,
        // tan(atan x) = x, and asin x + acos x = π/2 over the whole domain.
        for raw in (-ONE..=ONE).step_by(997) {
            let x = Fixed(raw);
            let s = x.asin();
            let c = x.acos();
            assert!(s >= Fixed(-HALF_PI) && s <= Fixed(HALF_PI), "asin {raw}");
            assert!(c >= Fixed::ZERO && c <= Fixed(PI), "acos {raw}");
            approx(s.sin(), x, 96);
            approx(c.cos(), x, 96);
            approx(s + c, Fixed(HALF_PI), 96);
            // Odd / reflection symmetry.
            approx((-x).asin(), -s, 8);
            approx((-x).acos(), Fixed(PI) - c, 8);
        }
        for raw in (-8 * ONE..=8 * ONE).step_by(4099) {
            let x = Fixed(raw);
            let a = x.atan();
            assert!(a > Fixed(-HALF_PI) - Fixed(64) && a < Fixed(HALF_PI) + Fixed(64));
            // tan's slope 1/cos² amplifies the angle error ~ (1 + x²)-fold.
            let tol = 64 * (1 + (raw / ONE) * (raw / ONE));
            approx(a.tan(), x, tol);
        }
    }

    #[test]
    fn test_inverse_trig_is_monotone() {
        // asin and atan increase, acos decreases — sampled densely enough to
        // catch a CORDIC direction-flip artefact between neighbouring inputs.
        let mut prev = (Fixed::MIN, Fixed::MAX, Fixed::MIN);
        for raw in (-ONE..=ONE).step_by(61) {
            let x = Fixed(raw);
            let now = (x.asin(), x.acos(), x.atan());
            assert!(now.0 >= prev.0 - Fixed(2), "asin dipped at {raw}");
            assert!(now.1 <= prev.1 + Fixed(2), "acos rose at {raw}");
            assert!(now.2 >= prev.2 - Fixed(2), "atan dipped at {raw}");
            prev = now;
        }
    }

    #[test]
    fn test_tan_cardinals_and_pole_saturation() {
        approx(Fixed::ZERO.tan(), Fixed::ZERO, 8);
        approx(Fixed(HALF_PI / 2).tan(), Fixed::ONE, 96);
        approx(Fixed(-HALF_PI / 2).tan(), -Fixed::ONE, 96);
        // π-periodic.
        approx(
            (Fixed(PI) + Fixed::from_ratio(1, 3)).tan(),
            Fixed::from_ratio(1, 3).tan(),
            96,
        );
        // Approaching the pole the value grows large; it never panics or wraps sign.
        let near_pole = Fixed(HALF_PI - 64).tan();
        assert!(near_pole > Fixed::from_int(100), "{near_pole:?}");
        let near_neg_pole = Fixed(-HALF_PI + 64).tan();
        assert!(near_neg_pole < Fixed::from_int(-100), "{near_neg_pole:?}");
        let _ = Fixed(HALF_PI).tan();
        let _ = Fixed::MAX.tan();
        let _ = Fixed::MIN.tan();
    }

    #[test]
    fn test_inverse_trig_deterministic() {
        let x = Fixed(-23_456);
        assert_eq!(x.asin(), x.asin());
        assert_eq!(x.acos(), x.acos());
        assert_eq!(x.atan(), x.atan());
        assert_eq!(x.tan(), x.tan());
    }
}

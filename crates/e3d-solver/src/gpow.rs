//! Gambas arithmetic helpers, so results can be bit-identical.
//!
//! Gambas `x ^ n` (gbx_subr_math.c, SUBR_pow): for an *integer* exponent in
//! -4..=4 it multiplies; otherwise it calls C `pow()`.

/// `x ^ 2` -> `x * x`
#[inline]
pub fn p2(x: f64) -> f64 {
    x * x
}

/// `x ^ 3` -> `x *= x * x`, i.e. `x * (x * x)`
#[inline]
pub fn p3(x: f64) -> f64 {
    x * (x * x)
}

/// `x ^ 4` -> `x * x * x * x` (left to right)
#[inline]
pub fn p4(x: f64) -> f64 {
    x * x * x * x
}

/// `x ^ y` for a Float exponent (or an integer outside -4..4): C `pow()`.
#[inline]
pub fn pw(x: f64, y: f64) -> f64 {
    x.powf(y)
}

/// `Single` storage: round through f32 (bar loads are `Single` in Gambas).
#[inline]
pub fn single(x: f64) -> f64 {
    x as f32 as f64
}

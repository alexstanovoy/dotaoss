//! Deterministic binary64 math for Lua host geometry.

#![allow(
    clippy::float_arithmetic,
    reason = "the Workshop API exposes binary64 vectors and distances"
)]

pub(crate) use crate::engine::number::det::sin_cos;

const NAN: f64 = f64::from_bits(0x7ff8_0000_0000_0000);

const fn power_of_two(exponent: i32) -> f64 {
    f64::from_bits(((1023 + exponent) as u64) << 52)
}

/// Exact rounding error `x * x - square` for `square = x * x` using Dekker splitting
/// (pure IEEE-754 binary64 without platform FMA or `libm::fma`), valid for `2^-477 <= |x| < 2^451`.
fn square_error(x: f64, square: f64) -> f64 {
    const SPLIT: f64 = ((1_u64 << 27) + 1) as f64;
    let scaled = SPLIT * x;
    let high = scaled - (scaled - x);
    let low = x - high;
    ((high * high - square) + 2.0 * high * low) + low * low
}

pub(crate) fn hypot(a: f64, b: f64) -> f64 {
    let (a, b) = (a.abs(), b.abs());
    if a.is_infinite() || b.is_infinite() {
        return f64::INFINITY;
    }
    if a.is_nan() || b.is_nan() {
        return NAN;
    }
    let (large, small) = if a < b { (b, a) } else { (a, b) };
    if small == 0.0 {
        return large;
    }
    if large < f64::MIN_POSITIVE {
        // Subnormals are integers in units of the smallest subnormal.
        // Round the square root in those units to avoid double rounding.
        let large = u128::from(large.to_bits());
        let small = u128::from(small.to_bits());
        let square = large * large + small * small;
        let root = square.isqrt();
        return f64::from_bits((root + u128::from(square - root * root > root)) as u64);
    }
    if small <= large * power_of_two(-27) {
        return large;
    }

    // Keep both squares and their rounding errors away from the exponent limits.
    let (scale, restore) = if large >= power_of_two(450) {
        (power_of_two(-600), power_of_two(600))
    } else if large < power_of_two(-450) {
        (power_of_two(600), power_of_two(-600))
    } else {
        (1.0, 1.0)
    };
    let (large, small) = (large * scale, small * scale);
    let (large_square, small_square) = (large * large, small * small);
    let sum = large_square + small_square;
    let sum_error = (large_square - sum) + small_square;
    let sq_error = square_error(large, large_square) + square_error(small, small_square);
    let root = sum.sqrt();
    let root_square = root * root;
    let residual = ((sum - root_square) - square_error(root, root_square)) + (sum_error + sq_error);
    (root + residual / (2.0 * root)) * restore
}

#[cfg(test)]
mod tests;

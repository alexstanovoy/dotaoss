//! Deterministic binary64 math for Lua host geometry.

#![allow(
    clippy::float_arithmetic,
    reason = "the Workshop API exposes binary64 vectors and distances"
)]

use std::f64::consts::{FRAC_2_PI, FRAC_PI_2, FRAC_PI_4};

const NAN: f64 = f64::from_bits(0x7ff8_0000_0000_0000);
const FRACTION_MASK: u64 = (1 << 52) - 1;
const HALF_PI_HIGH: f64 = f64::from_bits(0x3ff9_21fb_5440_0000);
const HALF_PI_MIDDLE: f64 = f64::from_bits(0x3dd0_b461_1a60_0000);
const HALF_PI_LOW: f64 = f64::from_bits(0x3ba3_198a_2e03_7073);

// floor((2/pi) * 2^1280), least significant word first. Even at f64::MAX
// the omitted bits affect the reduced fraction by less than 2^-256.
const TWO_OVER_PI: [u64; 20] = [
    0xf0cf_bc20_9af4_361d,
    0x5603_3046_fc7b_6bab,
    0x6bfb_5fb1_1f8d_5d08,
    0x3d07_39f7_8a52_92ea,
    0x7527_bac7_ebe5_f17b,
    0x4f46_3f66_9e5f_ea2d,
    0x6d36_7ecf_27cb_09b7,
    0xef2f_118b_5a0a_6d1f,
    0x1ff8_97ff_de05_980f,
    0x9c84_5f8b_bdf9_283b,
    0x3991_d639_8353_39f4,
    0xe99c_7026_b45f_7e41,
    0xe882_35f5_2ebb_4484,
    0xfe1d_eb1c_b129_a73e,
    0x0649_2eea_09d1_921c,
    0xb724_6e3a_424d_d2e0,
    0xfe51_63ab_debb_c561,
    0xdb62_9599_3c43_9041,
    0xfc27_57d1_f534_ddc0,
    0xa2f9_836e_4e44_1529,
];

const fn power_of_two(exponent: i32) -> f64 {
    f64::from_bits(((1023 + exponent) as u64) << 52)
}

fn word_at(words: &[u64], bit: usize) -> u64 {
    let (index, offset) = (bit / 64, bit % 64);
    let low = words[index] >> offset;
    if offset == 0 {
        return low;
    }
    low | (words.get(index + 1).copied().unwrap_or(0) << (64 - offset))
}

fn reduce_large(angle: f64) -> (u64, f64) {
    let bits = angle.to_bits();
    let significand = (bits & FRACTION_MASK) | (1 << 52);
    let mut product = [0; TWO_OVER_PI.len() + 1];
    let mut carry = 0;
    for (index, word) in TWO_OVER_PI.into_iter().enumerate() {
        let partial = u128::from(word) * u128::from(significand) + carry;
        product[index] = partial as u64;
        carry = partial >> 64;
    }
    product[TWO_OVER_PI.len()] = carry as u64;

    // angle * (2/pi) is product divided by 2^shift. Keep the low two
    // integer bits and round to the nearest quadrant from the first fractional bit.
    let shift = TWO_OVER_PI.len() * 64 + 52 + 1023 - (bits >> 52) as usize;
    let high = word_at(&product, shift - 64);
    let low = word_at(&product, shift - 128);
    let round_up = high >> 63;
    let quadrant = (word_at(&product, shift) & 3) + round_up;

    // Complement before converting to binary64 to retain small remainders
    // on either side of an axis without subtracting nearly equal floats.
    let complement = 0_u64.wrapping_sub(round_up);
    let fraction = ((high ^ complement) as f64) * power_of_two(-64)
        + ((low ^ complement) as f64) * power_of_two(-128);
    let remainder = fraction * FRAC_PI_2;
    (
        quadrant & 3,
        if round_up == 0 { remainder } else { -remainder },
    )
}

fn reduce(angle: f64) -> (u64, f64) {
    if angle <= FRAC_PI_4 {
        return (0, angle);
    }
    if angle >= power_of_two(19) {
        return reduce_large(angle);
    }
    // Cody-Waite reduction. The first two parts each use at most 33 significant
    // bits, so their products with the quadrant index are exact here.
    let turns = (angle * FRAC_2_PI).round_ties_even();
    let remainder = ((angle - turns * HALF_PI_HIGH) - turns * HALF_PI_MIDDLE) - turns * HALF_PI_LOW;
    (turns as u64 & 3, remainder)
}

// Taylor polynomials on [-pi/4, pi/4]. The first omitted terms bound
// truncation error below 5e-17 for sine and 3e-18 for cosine.
fn reduced_sin_cos(angle: f64) -> (f64, f64) {
    let square = angle * angle;
    let sine = [
        -1.0 / 1307674368000.0,
        1.0 / 6227020800.0,
        -1.0 / 39916800.0,
        1.0 / 362880.0,
        -1.0 / 5040.0,
        1.0 / 120.0,
        -1.0 / 6.0,
    ];
    let cosine = [
        1.0 / 20922789888000.0,
        -1.0 / 87178291200.0,
        1.0 / 479001600.0,
        -1.0 / 3628800.0,
        1.0 / 40320.0,
        -1.0 / 720.0,
        1.0 / 24.0,
        -1.0 / 2.0,
    ];
    let sine = polynomial(square, sine);
    let cosine = polynomial(square, cosine);
    (angle + (angle * square) * sine, 1.0 + square * cosine)
}

fn polynomial<const N: usize>(x: f64, coefficients: [f64; N]) -> f64 {
    coefficients
        .into_iter()
        .fold(0.0, |value, coefficient| value * x + coefficient)
}

pub(crate) fn sin_cos(angle: f64) -> (f64, f64) {
    if !angle.is_finite() {
        return (NAN, NAN);
    }
    if angle.abs() < power_of_two(-27) {
        return (angle, 1.0);
    }
    let (quadrant, remainder) = reduce(angle.abs());
    let (sine, cosine) = reduced_sin_cos(remainder);
    let (sine, cosine) = match quadrant {
        0 => (sine, cosine),
        1 => (cosine, -sine),
        2 => (-sine, -cosine),
        _ => (-cosine, sine),
    };
    (
        if angle.is_sign_negative() {
            -sine
        } else {
            sine
        },
        cosine,
    )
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

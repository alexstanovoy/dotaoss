//! Compile-time decimal literals (`fixed!`) and shortest exact round-trip formatting for [`Fixed`].
//!
//! Pure integer arithmetic (zero floats, zero unsafe code, zero runtime cost).

use core::fmt;

use crate::Fixed;

/// Constructs a compile-time Q16.16 [`Fixed`] value from an exact decimal literal.
///
/// Rounds to the nearest representable `1/65536` step (ties to even) using exact integer
/// arithmetic at compile time. Usable in `const`/`static` items and expressions. Malformed or out-of-range literals fail compilation.
///
/// ```
/// use dotaoss_proto::{Fixed, fixed};
///
/// const SPEED: Fixed = fixed!(175.5);
/// assert_eq!(SPEED, Fixed { raw: 11_501_568 });
/// assert_eq!(fixed!(11.89998), Fixed { raw: 779_877 });
/// assert_eq!(fixed!(-3.25), Fixed::from_ratio(-13, 4));
/// assert_eq!(fixed!(1_000.25), Fixed::from_ratio(4001, 4));
/// ```
#[macro_export]
macro_rules! fixed {
    (- $lit:literal) => {
        const { $crate::Fixed::__from_decimal_literal(true, ::core::stringify!($lit)) }
    };
    (+ $lit:literal) => {
        const { $crate::Fixed::__from_decimal_literal(false, ::core::stringify!($lit)) }
    };
    ($lit:literal) => {
        const { $crate::Fixed::__from_decimal_literal(false, ::core::stringify!($lit)) }
    };
}

/// Exact integer Q16.16 round-ties-to-even for `whole + frac_num / frac_den`, with `sticky`
/// indicating non-zero truncated decimal digits beyond `frac_den`.
const fn round_mag_to_q16(whole: u128, frac_num: u128, frac_den: u128, sticky: bool) -> u128 {
    let scaled = frac_num << Fixed::FRAC_BITS;
    let q = match scaled.checked_div(frac_den) {
        Some(q) => q,
        None => 0,
    };
    let rem = match scaled.checked_rem(frac_den) {
        Some(rem) => rem,
        None => 0,
    };
    let twice_rem = rem << 1;
    let base = (whole << Fixed::FRAC_BITS).saturating_add(q);
    let round_up = if twice_rem > frac_den {
        true
    } else if twice_rem < frac_den {
        false
    } else {
        sticky || ((base & 1) == 1)
    };
    base.saturating_add(if round_up { 1 } else { 0 })
}

impl Fixed {
    /// Parses a decimal literal string into Q16.16 [`Fixed`] at compile time.
    ///
    /// Called exclusively by [`fixed!`].
    #[doc(hidden)]
    #[must_use]
    #[expect(
        clippy::panic,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        clippy::cast_possible_truncation,
        reason = "compile-time only via fixed! macro const block; out-of-range literals fail compilation"
    )]
    pub const fn __from_decimal_literal(neg: bool, literal: &str) -> Fixed {
        // 10^24 is divisible by 2^17 = 131_072 (exact Q16.16 midpoint denominator), and
        // 10^24 * 65536 * 2 = 1.31e29 << u128::MAX (~3.4e38), so rounding is exact for
        // decimal literals of arbitrary length.
        const MAX_FRAC_DIGITS: u32 = 24;

        let bytes = literal.as_bytes();
        assert!(!bytes.is_empty(), "fixed!: empty literal");

        let mut i = 0;
        let mut seen_dot = false;
        let mut has_int_digit = false;
        let mut has_frac_digit = false;
        let mut whole: u128 = 0;
        let mut frac_num: u128 = 0;
        let mut frac_den: u128 = 1;
        let mut frac_digits: u32 = 0;
        let mut sticky = false;

        while i < bytes.len() {
            let b = bytes[i];
            match b {
                b'0'..=b'9' => {
                    let digit = (b - b'0') as u128;
                    if !seen_dot {
                        has_int_digit = true;
                        whole = whole * 10 + digit;
                        assert!(
                            whole <= 32_768,
                            "fixed!: literal out of Q16.16 range [-32768, 32767.99998]"
                        );
                    } else {
                        has_frac_digit = true;
                        if frac_digits < MAX_FRAC_DIGITS {
                            frac_num = frac_num * 10 + digit;
                            frac_den *= 10;
                            frac_digits += 1;
                        } else if digit != 0 {
                            sticky = true;
                        }
                    }
                }
                b'.' => {
                    assert!(
                        !seen_dot && has_int_digit,
                        "fixed!: malformed decimal literal (expected digits before a single '.')"
                    );
                    seen_dot = true;
                }
                b'_' => {
                    assert!(
                        has_int_digit,
                        "fixed!: malformed decimal literal (leading underscore)"
                    );
                }
                _ => {
                    panic!(
                        "fixed!: expected an unsuffixed decimal numeric literal (no type suffix, exponent, or string)"
                    );
                }
            }
            i += 1;
        }

        assert!(has_int_digit, "fixed!: missing integer digits");
        assert!(
            !seen_dot || has_frac_digit,
            "fixed!: expected at least one digit after '.'"
        );

        let mag = round_mag_to_q16(whole, frac_num, frac_den, sticky);
        let max_pos = i32::MAX as u128;
        let max_neg = max_pos + 1;
        if neg {
            assert!(
                mag <= max_neg,
                "fixed!: literal out of Q16.16 range [-32768, 32767.99998]"
            );
            if mag == max_neg {
                Fixed::MIN
            } else {
                Fixed { raw: -(mag as i32) }
            }
        } else {
            assert!(
                mag <= max_pos,
                "fixed!: literal out of Q16.16 range [-32768, 32767.99998]"
            );
            Fixed { raw: mag as i32 }
        }
    }

    /// Formats this value as the shortest decimal literal `d` such that `fixed!(d) == self`
    /// bit-for-bit identically.
    ///
    /// Whole numbers omit the decimal point (`1`, `-32768`); fractional values use 1 to 5
    /// fractional digits (`175.5`, `11.89998`).
    #[must_use]
    pub const fn shortest_decimal(self) -> ShortestFixed {
        ShortestFixed(self)
    }
}

/// Zero-allocation [`fmt::Display`] wrapper producing the shortest exact [`fixed!`] decimal.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ShortestFixed(Fixed);

impl ShortestFixed {
    /// Returns `(sign_negative, whole, frac_digits_opt: Option<(value, width)>)`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "local static bound: cand < scale <= 100_000 guarantees cand fits u32"
    )]
    const fn parts(self) -> (bool, u64, Option<(u32, usize)>) {
        const FRAC_MASK: u64 = (1u64 << Fixed::FRAC_BITS) - 1;
        const HALF_UNIT: u64 = 1u64 << (Fixed::FRAC_BITS - 1);

        let neg = self.0.raw < 0;
        let mag = self.0.raw.unsigned_abs() as u64;
        let whole = mag >> Fixed::FRAC_BITS;
        let frac = mag & FRAC_MASK;
        if frac == 0 {
            return (neg, whole, None);
        }

        // Since 1/65536 > 10^-5, at most 5 decimal digits are ever needed for exact round-trip.
        let mut scale: u64 = 10;
        let mut width: usize = 1;
        let mut last_cand: u32 = 0;
        while width <= 5 {
            let scaled = frac.saturating_mul(scale);
            let cand = scaled.saturating_add(HALF_UNIT) >> Fixed::FRAC_BITS;
            if cand > 0
                && cand < scale
                && round_mag_to_q16(whole as u128, cand as u128, scale as u128, false)
                    == mag as u128
            {
                return (neg, whole, Some((cand as u32, width)));
            }
            let prev = cand.saturating_sub(1);
            if cand > 1
                && prev < scale
                && round_mag_to_q16(whole as u128, prev as u128, scale as u128, false)
                    == mag as u128
            {
                return (neg, whole, Some((prev as u32, width)));
            }
            let max_digit = scale.saturating_sub(1);
            last_cand = (if cand < max_digit { cand } else { max_digit }) as u32;
            scale = scale.saturating_mul(10);
            width = width.saturating_add(1);
        }
        (neg, whole, Some((last_cand, 5)))
    }
}

impl fmt::Display for ShortestFixed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (neg, whole, frac) = self.parts();
        if neg {
            f.write_str("-")?;
        }
        match frac {
            None => write!(f, "{whole}"),
            Some((digits, width)) => write!(f, "{whole}.{digits:0width$}"),
        }
    }
}

impl fmt::Debug for ShortestFixed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

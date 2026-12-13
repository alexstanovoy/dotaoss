//! Deterministic scalar and geometry types.
//!
//! Every non-integral quantity on the wire is fixed-point. Rendering code is
//! free to convert to `f32`.

use core::fmt;
use core::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

use serde::{Deserialize, Serialize};

/// Why a numeric or timing value could not be represented.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NumberError {
    ZeroDenominator,
    Overflow,
}

impl fmt::Display for NumberError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ZeroDenominator => "fixed-point ratio over zero",
            Self::Overflow => "value exceeds the representable range",
        })
    }
}

impl core::error::Error for NumberError {}

/// A fixed-point scalar in Q16.16 format.
///
/// The integral range is `-32768..=32767` and the resolution is `1/65536`.
/// Operators saturate on overflow in every profile. Checked operations report failure.
#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Fixed {
    /// Raw Q16.16 representation. Multiply by `2^-16` to get world units.
    pub raw: i32,
}

impl Fixed {
    /// Number of fractional bits in the raw representation.
    pub const FRAC_BITS: u32 = 16;

    /// One whole world unit.
    pub const ONE: Fixed = Fixed {
        raw: 1 << Self::FRAC_BITS,
    };

    pub const ZERO: Fixed = Fixed { raw: 0 };

    /// Smallest representable value.
    pub const MIN: Fixed = Fixed { raw: i32::MIN };

    /// Largest representable value.
    pub const MAX: Fixed = Fixed { raw: i32::MAX };

    /// Smallest step between two distinct values.
    pub const EPSILON: Fixed = Fixed { raw: 1 };

    pub const fn from_raw(raw: i32) -> Self {
        Self { raw }
    }

    pub const fn to_raw(self) -> i32 {
        self.raw
    }

    /// Whole units, rejecting values outside the integral range.
    pub const fn try_from_int(units: i32) -> Result<Self, NumberError> {
        Self::try_from_ratio(units, 1)
    }

    /// An integer ratio truncated toward zero.
    pub const fn try_from_ratio(num: i32, den: i32) -> Result<Self, NumberError> {
        Self::ONE.try_mul_ratio(num, den)
    }

    /// Keep the product wide until after division. Only the quotient has to fit.
    pub const fn try_mul_ratio(self, num: i32, den: i32) -> Result<Self, NumberError> {
        match self.wide_ratio(num, den) {
            None => Err(NumberError::ZeroDenominator),
            Some(wide) => match Self::checked_from_i64(wide) {
                Some(value) => Ok(value),
                None => Err(NumberError::Overflow),
            },
        }
    }

    pub const fn try_scale_pct(self, pct: i32) -> Result<Self, NumberError> {
        self.try_mul_ratio(pct, 100)
    }

    const fn wide_ratio(self, num: i32, den: i32) -> Option<i64> {
        // Two i32 factors cannot produce i64::MIN, so only a zero divisor fails.
        (self.raw as i64 * num as i64).checked_div(den as i64)
    }

    /// A whole number of world units.
    pub const fn from_int(units: i32) -> Fixed {
        Fixed::from_i64((units as i64) << Self::FRAC_BITS)
    }

    /// A ratio of two integers, such as `Fixed::from_ratio(3, 10)` for `0.3`.
    ///
    /// Panics when `den` is zero.
    pub const fn from_ratio(num: i32, den: i32) -> Fixed {
        Self::ONE.mul_ratio(num, den)
    }

    /// The value times `num / den` in one step, rounded towards zero as [`Div`] rounds.
    ///
    /// The product is taken whole before the division, so only the result has to fit: a
    /// 2000 hit point pool's 20% is 400, where `pool * Fixed::from_int(20)` would already have
    /// overflowed on its way there.
    pub const fn mul_ratio(self, num: i32, den: i32) -> Fixed {
        Self::from_i64(
            self.wide_ratio(num, den)
                .expect("fixed-point ratio over zero"),
        )
    }

    /// `pct` percent of the value, rounded towards zero: [`Fixed::mul_ratio`] over 100.
    pub const fn scale_pct(self, pct: i32) -> Fixed {
        self.mul_ratio(pct, 100)
    }

    /// Whole world units, rounded towards negative infinity.
    pub const fn to_int(self) -> i32 {
        self.raw >> Self::FRAC_BITS
    }

    /// Distance from zero; the largest value for the smallest, whose
    /// opposite does not fit.
    pub const fn abs(self) -> Fixed {
        Fixed {
            raw: self.raw.saturating_abs(),
        }
    }

    /// The value squared, as a raw Q32.32 integer: the units of
    /// [`Vec2::distance_squared`].
    pub const fn squared_raw(self) -> i64 {
        (self.raw as i64) * (self.raw as i64)
    }

    /// Inclusive squared-distance limit of a disk, or `None` for an empty disk.
    pub const fn squared_radius_raw(self) -> Option<i64> {
        if self.raw < 0 {
            None
        } else {
            Some(self.squared_raw())
        }
    }

    /// The sum, or `None` when it does not fit.
    pub const fn checked_add(self, rhs: Fixed) -> Option<Fixed> {
        Fixed::checked_from_i64(self.raw as i64 + rhs.raw as i64)
    }

    /// The difference, or `None` when it does not fit.
    pub const fn checked_sub(self, rhs: Fixed) -> Option<Fixed> {
        Fixed::checked_from_i64(self.raw as i64 - rhs.raw as i64)
    }

    /// The product, or `None` when it does not fit.
    pub const fn checked_mul(self, rhs: Fixed) -> Option<Fixed> {
        let wide = (self.raw as i64) * (rhs.raw as i64);
        Fixed::checked_from_i64(wide >> Self::FRAC_BITS)
    }

    /// The quotient, or `None` when it does not fit or `rhs` is zero.
    pub const fn checked_div(self, rhs: Fixed) -> Option<Fixed> {
        match self.wide_ratio(Self::ONE.raw, rhs.raw) {
            Some(wide) => Self::checked_from_i64(wide),
            None => None,
        }
    }

    /// The value as an `f32`, for rendering.
    ///
    /// Nothing that feeds the simulation may go through this.
    #[expect(
        clippy::float_arithmetic,
        reason = "converts a wire value for rendering, never for simulation"
    )]
    pub fn to_f32(self) -> f32 {
        self.raw as f32 / (1u32 << Self::FRAC_BITS) as f32
    }

    /// Narrows a wide intermediate, saturating past the ends of the range.
    const fn from_i64(wide: i64) -> Fixed {
        if wide < i32::MIN as i64 {
            Fixed::MIN
        } else if wide > i32::MAX as i64 {
            Fixed::MAX
        } else {
            Fixed { raw: wide as i32 }
        }
    }

    /// Narrows a wide intermediate, or `None` past the ends of the range.
    const fn checked_from_i64(wide: i64) -> Option<Fixed> {
        if wide < i32::MIN as i64 || wide > i32::MAX as i64 {
            None
        } else {
            Some(Fixed { raw: wide as i32 })
        }
    }
}

impl Add for Fixed {
    type Output = Fixed;
    fn add(self, rhs: Fixed) -> Fixed {
        Fixed::from_i64(self.raw as i64 + rhs.raw as i64)
    }
}

impl Sub for Fixed {
    type Output = Fixed;
    fn sub(self, rhs: Fixed) -> Fixed {
        Fixed::from_i64(self.raw as i64 - rhs.raw as i64)
    }
}

impl Neg for Fixed {
    type Output = Fixed;
    fn neg(self) -> Fixed {
        Fixed::from_i64(-(self.raw as i64))
    }
}

/// Rounds towards negative infinity.
impl Mul for Fixed {
    type Output = Fixed;
    fn mul(self, rhs: Fixed) -> Fixed {
        let wide = (self.raw as i64) * (rhs.raw as i64);
        Fixed::from_i64(wide >> Fixed::FRAC_BITS)
    }
}

/// Rounds towards zero, as integer division does (`-0.5 / 1` is zero, not
/// minus one), unlike the product. Panics when `rhs` is zero.
impl Div for Fixed {
    type Output = Fixed;
    fn div(self, rhs: Fixed) -> Fixed {
        self.mul_ratio(Self::ONE.raw, rhs.raw)
    }
}

impl AddAssign for Fixed {
    fn add_assign(&mut self, rhs: Fixed) {
        *self = *self + rhs;
    }
}

impl SubAssign for Fixed {
    fn sub_assign(&mut self, rhs: Fixed) {
        *self = *self - rhs;
    }
}

impl fmt::Display for Fixed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let wide = self.raw as i64;
        let sign = if wide < 0 { "-" } else { "" };
        let magnitude = wide.unsigned_abs();
        let whole = magnitude >> Fixed::FRAC_BITS;
        let frac = magnitude & ((1 << Fixed::FRAC_BITS) - 1);
        // Five digits resolve 1/65536 without inventing precision.
        let decimals = (frac * 100_000) >> Fixed::FRAC_BITS;
        write!(f, "{sign}{whole}.{decimals:05}")
    }
}

impl fmt::Debug for Fixed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

/// A rotation stored in binary radians, or "brads".
///
/// Used for unit facing and projectile heading.
#[derive(
    Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct Angle {
    /// Rotation where a full turn is 65536.
    ///
    /// Zero points along the positive X axis and the value grows
    /// counter-clockwise. Overflow wraps.
    pub brads: u16,
}

impl Angle {
    pub const fn from_brads(brads: u16) -> Self {
        Self { brads }
    }
    pub const fn brads(self) -> u16 {
        self.brads
    }
}

/// A position or offset on the map, in world units.
///
/// The map spans `0..=18432` on both axes, with the Radiant fountain in the
/// lower left corner and the Dire fountain in the upper right.
#[derive(
    Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct Vec2 {
    /// Horizontal coordinate, growing towards the Dire side of the map.
    pub x: Fixed,
    /// Vertical coordinate, growing towards the Dire side of the map.
    pub y: Fixed,
}

impl Vec2 {
    /// The origin, in the Radiant corner of the map.
    pub const ZERO: Vec2 = Vec2 {
        x: Fixed::ZERO,
        y: Fixed::ZERO,
    };

    /// A position from whole world units.
    pub const fn from_ints(x: i32, y: i32) -> Vec2 {
        Vec2 {
            x: Fixed::from_int(x),
            y: Fixed::from_int(y),
        }
    }

    /// The squared length, as a raw Q32.32 integer: the units of
    /// [`Fixed::squared_raw`]. Total: past `i64::MAX`, which only spots far
    /// off the map reach, it saturates, and a squared length is compared and
    /// never stored, so it still reads as farther than any radius.
    pub const fn length_squared(self) -> i64 {
        let (x, y) = (self.x.raw as i128, self.y.raw as i128);
        saturate(x * x + y * y)
    }

    /// The squared distance to another position, in the units of
    /// [`length_squared`](Vec2::length_squared), and total in the same way.
    pub const fn distance_squared(self, other: Vec2) -> i64 {
        let dx = (self.x.raw as i128) - (other.x.raw as i128);
        let dy = (self.y.raw as i128) - (other.y.raw as i128);
        saturate(dx * dx + dy * dy)
    }

    /// A closed disk includes its boundary. A negative radius denotes an empty disk.
    pub const fn within(self, other: Vec2, radius: Fixed) -> bool {
        match radius.squared_radius_raw() {
            Some(limit) => self.distance_squared(other) <= limit,
            None => false,
        }
    }
}

/// A wide sum of squares as the `i64` the distance functions answer, saturating.
const fn saturate(wide: i128) -> i64 {
    if wide > i64::MAX as i128 {
        i64::MAX
    } else {
        wide as i64
    }
}

impl Add for Vec2 {
    type Output = Vec2;
    fn add(self, rhs: Vec2) -> Vec2 {
        Vec2 {
            x: self.x + rhs.x,
            y: self.y + rhs.y,
        }
    }
}

impl Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, rhs: Vec2) -> Vec2 {
        Vec2 {
            x: self.x - rhs.x,
            y: self.y - rhs.y,
        }
    }
}

impl Neg for Vec2 {
    type Output = Vec2;
    fn neg(self) -> Vec2 {
        Vec2 {
            x: -self.x,
            y: -self.y,
        }
    }
}

impl Mul<Fixed> for Vec2 {
    type Output = Vec2;
    fn mul(self, rhs: Fixed) -> Vec2 {
        Vec2 {
            x: self.x * rhs,
            y: self.y * rhs,
        }
    }
}

impl AddAssign for Vec2 {
    fn add_assign(&mut self, rhs: Vec2) {
        *self = *self + rhs;
    }
}

impl SubAssign for Vec2 {
    fn sub_assign(&mut self, rhs: Vec2) {
        *self = *self - rhs;
    }
}

#[cfg(test)]
mod contracts {
    use super::*;

    #[test]
    fn negative_radii_never_match_even_at_the_origin() {
        for radius in [Fixed::MIN, -Fixed::ONE, -Fixed::EPSILON] {
            assert!(!Vec2::ZERO.within(Vec2::ZERO, radius));
        }
        assert!(Vec2::ZERO.within(Vec2::ZERO, Fixed::ZERO));
    }

    #[test]
    fn invalid_divisors_and_overflow_are_distinct() {
        assert_eq!(
            Fixed::try_from_ratio(1, 0),
            Err(NumberError::ZeroDenominator)
        );
        assert_eq!(
            Fixed::ONE.try_mul_ratio(0, 0),
            Err(NumberError::ZeroDenominator)
        );
        assert_eq!(
            Fixed::try_from_ratio(i32::MIN, -1),
            Err(NumberError::Overflow)
        );
        assert_eq!(Fixed::try_from_int(32768), Err(NumberError::Overflow));
        assert_eq!(Fixed::MAX.try_scale_pct(101), Err(NumberError::Overflow));
        assert_eq!(Fixed::MIN.try_mul_ratio(i32::MIN, i32::MIN), Ok(Fixed::MIN));
        assert_eq!(Fixed::try_from_ratio(1, -3).unwrap().to_raw(), -21845);
    }

    #[test]
    fn raw_units_and_brads_round_trip_all_bits() {
        for raw in [i32::MIN, -1, 0, 1, i32::MAX] {
            assert_eq!(Fixed::from_raw(raw).to_raw(), raw);
        }
        assert_eq!(Angle::from_brads(u16::MAX).brads(), u16::MAX);
    }
}

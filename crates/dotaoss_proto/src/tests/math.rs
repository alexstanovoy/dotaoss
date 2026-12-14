//! Fixed-point arithmetic.

use crate::*;

const HALF: Fixed = Fixed::from_ratio(1, 2);
const QUARTER: Fixed = Fixed::from_ratio(1, 4);

#[test]
fn whole_units_survive_a_round_trip() {
    for units in [-32768, -1000, -1, 0, 1, 1000, 8192, 32767] {
        assert_eq!(Fixed::from_int(units).to_int(), units);
    }
}

#[test]
fn ratios_are_exact_when_the_denominator_is_a_power_of_two() {
    assert_eq!(HALF.raw, 32768);
    assert_eq!(QUARTER.raw, 16384);
    assert_eq!(HALF + HALF, Fixed::ONE);
    assert_eq!(QUARTER * Fixed::from_int(4), Fixed::ONE);
}

#[test]
fn addition_and_subtraction_are_inverses() {
    let a = Fixed::from_int(1234);
    let b = Fixed::from_ratio(7, 8);
    assert_eq!(a + b - b, a);
    assert_eq!(a - a, Fixed::ZERO);
    assert_eq!(-(-a), a);

    let mut b = a;
    b += HALF;
    assert_eq!(b, a + HALF);
    b -= HALF;
    assert_eq!(b, a);
}

#[test]
fn multiplication_keeps_the_scale() {
    assert_eq!(Fixed::from_int(7) * Fixed::ONE, Fixed::from_int(7));
    assert_eq!(Fixed::from_int(7) * Fixed::ZERO, Fixed::ZERO);
    assert_eq!(HALF * HALF, QUARTER);
    assert_eq!(Fixed::from_int(200) * HALF, Fixed::from_int(100));
    assert_eq!(Fixed::from_int(-200) * HALF, Fixed::from_int(-100));
    // The raw product needs 44 bits; the i64 intermediate keeps it exact.
    assert_eq!(Fixed::from_int(8000) * HALF, Fixed::from_int(4000));
}

#[test]
fn division_inverts_multiplication() {
    let a = Fixed::from_int(360);
    assert_eq!(a / Fixed::ONE, a);
    assert_eq!(a / Fixed::from_int(2), Fixed::from_int(180));
    assert_eq!(Fixed::ONE / Fixed::from_int(4), QUARTER);
    assert_eq!((a / Fixed::from_int(8)) * Fixed::from_int(8), a);
}

#[test]
fn rounding_goes_towards_negative_infinity() {
    // An arithmetic shift floors rather than truncating towards zero.
    assert_eq!(Fixed { raw: -1 }.to_int(), -1);
    assert_eq!(Fixed { raw: 1 }.to_int(), 0);
    assert_eq!(Fixed::from_ratio(-1, 2).to_int(), -1);

    let tiny = Fixed { raw: 1 };
    assert_eq!(tiny * HALF, Fixed::ZERO);
    assert_eq!(-tiny * HALF, Fixed { raw: -1 });
}

/// Division truncates towards zero, as integer division does: its doc once claimed the floor.
#[test]
fn division_rounds_towards_zero_not_negative_infinity() {
    let tiny = Fixed { raw: 1 };
    assert_eq!(tiny / Fixed::from_int(2), Fixed::ZERO);
    assert_eq!(-tiny / Fixed::from_int(2), Fixed::ZERO);
    assert_eq!(
        Fixed::from_int(-1) / Fixed::from_int(3),
        Fixed { raw: -21845 }
    );
    assert_eq!(
        Fixed::from_int(1) / Fixed::from_int(3),
        Fixed { raw: 21845 }
    );
}

/// 20% of a 2000 hit point pool is 400: the two-step `pool * 20 / 100` overflows on its first
/// step past 1638.
#[test]
fn a_percentage_of_a_large_value_is_exact() {
    assert_eq!(Fixed::from_int(2000).scale_pct(20), Fixed::from_int(400));
    assert_eq!(
        Fixed::from_int(32767).scale_pct(100),
        Fixed::from_int(32767)
    );
    assert_eq!(Fixed::from_int(1000).scale_pct(60), Fixed::from_int(600));
    assert_eq!(Fixed::from_int(-2000).scale_pct(20), Fixed::from_int(-400));
    assert_eq!(Fixed::MAX.mul_ratio(i32::MAX, i32::MAX), Fixed::MAX);
    assert_eq!(Fixed::MIN.mul_ratio(i32::MIN, i32::MIN), Fixed::MIN);
}

/// Where the two-step form fits it, the one-step scaling is bit-identical to it, so moving a
/// formula to it changes no match.
#[test]
fn scaling_agrees_with_the_two_step_form_wherever_that_fits() {
    let values = [
        Fixed { raw: -1 },
        Fixed { raw: 1 },
        Fixed::from_ratio(-7, 3),
        Fixed::from_ratio(123_456, 1000),
        // The largest whole values whose two-step form fits at 100%.
        Fixed::from_int(327),
        Fixed::from_int(-327),
    ];
    for value in values {
        for pct in [-100, -33, 0, 1, 7, 20, 60, 99, 100] {
            let two_step = value * Fixed::from_int(pct) / Fixed::from_int(100);
            assert_eq!(value.scale_pct(pct), two_step, "{value} at {pct}%");
        }
        assert_eq!(value.mul_ratio(5, 1), value * Fixed::from_int(5));
    }
}

/// Like [`Div`](core::ops::Div), the scaling truncates towards zero.
#[test]
fn scaling_rounds_towards_zero() {
    assert_eq!(Fixed { raw: 99 }.scale_pct(1), Fixed::ZERO);
    assert_eq!(Fixed { raw: -99 }.scale_pct(1), Fixed::ZERO);
    assert_eq!(Fixed { raw: 7 }.mul_ratio(1, -2), Fixed { raw: -3 });
}

#[test]
fn scaling_saturates_and_fallible_scaling_reports_overflow() {
    let pool = Fixed::from_int(20_000);
    assert_eq!(pool.scale_pct(200), Fixed::MAX);
    assert_eq!((-pool).scale_pct(200), Fixed::MIN);
    assert_eq!(pool.try_scale_pct(200), Err(NumberError::Overflow));
}

#[test]
#[should_panic(expected = "fixed-point ratio over zero")]
fn a_ratio_over_zero_is_refused() {
    let _ = Fixed::ONE.mul_ratio(1, 0);
}

#[test]
fn abs_of_the_smallest_value_is_the_largest() {
    assert_eq!(Fixed::MIN.abs(), Fixed::MAX);
    assert_eq!(Fixed::MAX.abs(), Fixed::MAX);
}

/// A spot far off the map, such as a hostile order names, is farther than any radius and never
/// overflows: the squares of two raw values 2^32 apart do not fit an `i64`.
#[test]
fn squared_distances_are_total_over_every_pair_of_spots() {
    let far = Vec2 {
        x: Fixed::MAX,
        y: Fixed::MAX,
    };
    let farther = Vec2 {
        x: Fixed::MIN,
        y: Fixed::MIN,
    };
    assert_eq!(far.distance_squared(farther), i64::MAX);
    assert_eq!(farther.distance_squared(far), i64::MAX);
    assert_eq!(far.length_squared(), 2 * i64::from(i32::MAX).pow(2));
    assert_eq!(farther.length_squared(), i64::MAX);
    assert!(!far.within(farther, Fixed::MAX));
    let x_only = Vec2 {
        x: Fixed::MIN,
        y: Fixed::ZERO,
    };
    assert_eq!(
        x_only.distance_squared(Vec2 {
            x: Fixed::MAX,
            y: Fixed::ZERO
        }),
        i64::MAX
    );
    assert_eq!(Vec2::ZERO.distance_squared(Vec2::ZERO), 0);
}

#[test]
fn abs_removes_the_sign() {
    assert_eq!(Fixed::from_int(-5).abs(), Fixed::from_int(5));
    assert_eq!(Fixed::from_int(5).abs(), Fixed::from_int(5));
    assert_eq!(Fixed::ZERO.abs(), Fixed::ZERO);
}

#[test]
fn checked_operations_refuse_to_overflow() {
    assert_eq!(Fixed::MAX.checked_add(Fixed::EPSILON), None);
    assert_eq!(Fixed::MIN.checked_sub(Fixed::EPSILON), None);
    assert_eq!(Fixed::MAX.checked_mul(Fixed::from_int(2)), None);
    assert_eq!(Fixed::from_int(1).checked_div(Fixed::ZERO), None);

    assert_eq!(
        Fixed::from_int(2).checked_add(Fixed::from_int(3)),
        Some(Fixed::from_int(5))
    );
    assert_eq!(
        Fixed::from_int(6).checked_div(Fixed::from_int(3)),
        Some(Fixed::from_int(2))
    );
}

#[test]
fn overflow_saturates_in_every_profile() {
    assert_eq!(-Fixed::MIN, Fixed::MAX);
    assert_eq!(Fixed::MIN / -Fixed::ONE, Fixed::MAX);
    assert_eq!(Fixed::MAX / Fixed::EPSILON, Fixed::MAX);
    assert_eq!(Fixed::MIN / Fixed::EPSILON, Fixed::MIN);
    assert_eq!(Fixed::from_ratio(i32::MAX, 1), Fixed::MAX);
    assert_eq!(Fixed::MAX + Fixed::EPSILON, Fixed::MAX);
    assert_eq!(Fixed::MIN - Fixed::EPSILON, Fixed::MIN);
    assert_eq!(Fixed::MAX * Fixed::from_int(2), Fixed::MAX);
    assert_eq!(Fixed::from_int(40_000), Fixed::MAX);
    assert_eq!(Fixed::from_int(-40_000), Fixed::MIN);
}

#[test]
fn display_reads_as_a_decimal() {
    assert_eq!(Fixed::ZERO.to_string(), "0.00000");
    assert_eq!(Fixed::ONE.to_string(), "1.00000");
    assert_eq!(HALF.to_string(), "0.50000");
    assert_eq!(Fixed::from_int(-1).to_string(), "-1.00000");
    assert_eq!((-HALF).to_string(), "-0.50000");
    assert_eq!(Fixed::from_int(4096).to_string(), "4096.00000");
    assert_eq!(Fixed::EPSILON.to_string(), "0.00001");
}

#[test]
fn debug_matches_display() {
    let v = -HALF;
    assert_eq!(format!("{v:?}"), v.to_string());
}

#[test]
fn to_f32_matches_the_scale() {
    assert_eq!(Fixed::ONE.to_f32(), 1.0);
    assert_eq!(HALF.to_f32(), 0.5);
    assert_eq!(Fixed::from_int(-3).to_f32(), -3.0);
}

#[test]
fn vec2_arithmetic_is_componentwise() {
    let a = Vec2::from_ints(10, 20);
    let b = Vec2::from_ints(3, 4);

    assert_eq!(a + b, Vec2::from_ints(13, 24));
    assert_eq!(a - b, Vec2::from_ints(7, 16));
    assert_eq!(-b, Vec2::from_ints(-3, -4));
    assert_eq!(b * Fixed::from_int(2), Vec2::from_ints(6, 8));
    assert_eq!(
        b * HALF,
        Vec2 {
            x: Fixed::from_ratio(3, 2),
            y: Fixed::from_int(2)
        }
    );

    let mut c = a;
    c += b;
    assert_eq!(c, a + b);
    c -= b;
    assert_eq!(c, a);
}

#[test]
fn length_squared_is_the_pythagorean_sum() {
    let v = Vec2::from_ints(3, 4);
    assert_eq!(v.length_squared(), Fixed::from_int(5).squared_raw());
    assert_eq!(Vec2::ZERO.length_squared(), 0);
}

#[test]
fn distance_squared_spans_the_whole_map_without_overflow() {
    // Opposite corners of the map: the squared distance overflows a Fixed.
    let a = Vec2::ZERO;
    let b = Vec2::from_ints(18432, 18432);

    let expected = 2 * Fixed::from_int(18432).squared_raw();
    assert_eq!(a.distance_squared(b), expected);
    assert_eq!(b.distance_squared(a), expected);
    assert!(expected > i32::MAX as i64, "the point of keeping this raw");
    assert!(expected < i64::MAX / 2, "and it still has room to spare");
}

#[test]
fn within_compares_against_a_radius() {
    let origin = Vec2::ZERO;
    let target = Vec2::from_ints(300, 400);
    let exact = Fixed::from_int(500);

    assert!(
        origin.within(target, exact),
        "on the boundary counts as within"
    );
    assert!(origin.within(target, exact + Fixed::EPSILON));
    assert!(!origin.within(target, exact - Fixed::EPSILON));
    assert!(origin.within(origin, Fixed::ZERO));
}

const CONST_FIXED_POS: Fixed = fixed!(175.5);
const CONST_FIXED_NEG: Fixed = fixed!(-3.25);
const CONST_FIXED_ZERO: Fixed = fixed!(0);
const CONST_FIXED_UNDER: Fixed = fixed!(1_000.25);
const CONST_FIXED_MIN: Fixed = fixed!(-32_768);
const CONST_FIXED_MAX: Fixed = fixed!(32_767.99998);

#[test]
fn fixed_macro_evaluates_at_compile_time_for_const_and_match_patterns() {
    assert_eq!(CONST_FIXED_POS, Fixed { raw: 11_501_568 });
    assert_eq!(CONST_FIXED_NEG, Fixed::from_ratio(-13, 4));
    assert_eq!(CONST_FIXED_ZERO, Fixed::ZERO);
    assert_eq!(CONST_FIXED_UNDER, Fixed::from_ratio(4001, 4));
    assert_eq!(CONST_FIXED_MIN, Fixed::MIN);
    assert_eq!(CONST_FIXED_MAX, Fixed::MAX);
    assert_eq!(fixed!(+1.5), Fixed::from_ratio(3, 2));
    assert_eq!(fixed!(-0), Fixed::ZERO);
    assert_eq!(fixed!(-0.0), Fixed::ZERO);
    assert_eq!(fixed!(1), Fixed::ONE);
    assert_eq!(fixed!(11.89998), Fixed { raw: 779_877 });
    assert_eq!(fixed!(0.0000152587890625), Fixed::EPSILON);
    assert_eq!(fixed!(-0.0000152587890625), -Fixed::EPSILON);

    // Exact midpoint tie-breaking (round ties to even) and long sticky decimals.
    assert_eq!(fixed!(0.00000762939453125), Fixed::ZERO);
    assert_eq!(fixed!(0.00000762939453125000000000000001), Fixed::EPSILON);
    assert_eq!(fixed!(0.00002288818359375), Fixed { raw: 2 });
    assert_eq!(fixed!(-32768.00000762939453125), Fixed::MIN);

    // Usable via named const in match patterns and directly in match guards.
    let hit = matches!(Fixed { raw: 11_501_568 }, CONST_FIXED_POS);
    assert!(hit);
}

#[test]
fn shortest_decimal_round_trips_bit_for_bit_across_all_fractions_and_edges() {
    assert_eq!(
        Fixed { raw: 11_501_568 }.shortest_decimal().to_string(),
        "175.5"
    );
    assert_eq!(
        Fixed { raw: 779_877 }.shortest_decimal().to_string(),
        "11.89998"
    );
    assert_eq!(Fixed { raw: 65_536 }.shortest_decimal().to_string(), "1");
    assert_eq!(Fixed::ZERO.shortest_decimal().to_string(), "0");
    assert_eq!(Fixed::MIN.shortest_decimal().to_string(), "-32768");
    assert_eq!(Fixed::MAX.shortest_decimal().to_string(), "32767.99998");
    assert_eq!(
        Fixed {
            raw: -2_147_483_647
        }
        .shortest_decimal()
        .to_string(),
        "-32767.99998"
    );
    assert_eq!(
        Fixed::from_ratio(-13, 4).shortest_decimal().to_string(),
        "-3.25"
    );

    let parse = |s: &str| -> Fixed {
        if let Some(rest) = s.strip_prefix('-') {
            Fixed::__from_decimal_literal(true, rest)
        } else {
            Fixed::__from_decimal_literal(false, s)
        }
    };

    // Exhaustive over all 65,536 fractional values (both positive and negative).
    for frac in 0i32..65_536 {
        for base in [0i32, 1, 175, 32_767] {
            let pos = Fixed {
                raw: (base << 16) + frac,
            };
            let s = pos.shortest_decimal().to_string();
            assert_eq!(
                parse(&s),
                pos,
                "positive round-trip failed for raw={} -> {s}",
                pos.raw
            );
            if let Some((_, fpart)) = s.split_once('.') {
                assert!(
                    !fpart.ends_with('0'),
                    "non-minimal trailing zero in {s} for raw={}",
                    pos.raw
                );
            }
            if pos.raw != 0 {
                let neg = Fixed { raw: -pos.raw };
                let ns = neg.shortest_decimal().to_string();
                assert_eq!(
                    parse(&ns),
                    neg,
                    "negative round-trip failed for raw={} -> {ns}",
                    neg.raw
                );
            }
        }
    }

    // Deterministic sweep across full i32 space.
    let mut state: u64 = 0x517c_c1b7_2722_0a95;
    for _ in 0..100_000 {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let raw = (state >> 32) as i32;
        let x = Fixed { raw };
        let s = x.shortest_decimal().to_string();
        assert_eq!(parse(&s), x, "sweep round-trip failed for raw={raw} -> {s}");
    }
}

#[test]
#[should_panic(expected = "out of Q16.16 range")]
fn fixed_literal_rejects_positive_overflow() {
    panic!(
        "unexpected value: {:?}",
        Fixed::__from_decimal_literal(false, "32768")
    );
}

#[test]
#[should_panic(expected = "out of Q16.16 range")]
fn fixed_literal_rejects_rounding_overflow() {
    panic!(
        "unexpected value: {:?}",
        Fixed::__from_decimal_literal(false, "32767.999995")
    );
}

#[test]
#[should_panic(expected = "out of Q16.16 range")]
fn fixed_literal_rejects_negative_overflow() {
    panic!(
        "unexpected value: {:?}",
        Fixed::__from_decimal_literal(true, "32768.0001")
    );
}

#[test]
#[should_panic(expected = "unsuffixed decimal numeric literal")]
fn fixed_literal_rejects_string_or_suffix() {
    panic!(
        "unexpected value: {:?}",
        Fixed::__from_decimal_literal(false, "1.5f64")
    );
}

#[test]
#[should_panic(expected = "malformed decimal literal")]
fn fixed_literal_rejects_multiple_dots() {
    panic!(
        "unexpected value: {:?}",
        Fixed::__from_decimal_literal(false, "1.2.3")
    );
}

#[test]
#[should_panic(expected = "expected at least one digit after '.'")]
fn fixed_literal_rejects_trailing_dot() {
    panic!(
        "unexpected value: {:?}",
        Fixed::__from_decimal_literal(false, "1.")
    );
}

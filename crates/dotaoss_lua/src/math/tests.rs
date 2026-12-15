use super::*;
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

#[test]
fn trigonometry_matches_high_precision_references_in_every_quadrant() {
    // Binary64 inputs evaluated at 420 decimal digits, then rounded to binary64.
    let vectors = [
        (0.7, 0.644217687237691, 0.7648421872844885),
        (
            FRAC_PI_4,
            std::f64::consts::FRAC_1_SQRT_2.next_down(),
            std::f64::consts::FRAC_1_SQRT_2,
        ),
        (FRAC_PI_2, 1.0, 6.123233995736766e-17),
        (PI, 1.2246467991473532e-16, -1.0),
        (2.1, 0.8632093666488737, -0.5048461045998576),
        (3.75, -0.5715613187423437, -0.8205593573395608),
        (5.3, -0.8322674422239013, 0.5543743361791608),
        (7.2, 0.7936678638491531, 0.6083513145322546),
        (
            524288.0_f64.next_down(),
            0.16761802716327018,
            0.9858520157558605,
        ),
        (524288.0, 0.1676180272206543, 0.9858520157461037),
        (
            524288.0_f64.next_up(),
            0.16761802733542258,
            0.9858520157265904,
        ),
        (1e20, -0.6452512852657808, 0.7639704044417283),
        (1e100, -0.3806377310050287, 0.9247242387519338),
        (1e300, -0.8178819121159085, -0.5753861119575491),
        (f64::MAX, 0.004961954789184062, -0.9999876894265599),
    ];
    for (angle, expected_sine, expected_cosine) in vectors {
        for sign in [1.0, -1.0] {
            let (sine, cosine) = sin_cos(sign * angle);
            assert!(
                (sine - sign * expected_sine).abs() < 1e-14,
                "sin({angle:e})"
            );
            assert!((cosine - expected_cosine).abs() < 1e-14, "cos({angle:e})");
        }
    }
}

#[test]
fn trigonometry_pins_binary64_results() {
    let subnormal = f64::from_bits(1);
    let vectors = [
        (0.0, 0, 0x3ff0_0000_0000_0000),
        (-0.0, 0x8000_0000_0000_0000, 0x3ff0_0000_0000_0000),
        (subnormal, 1, 0x3ff0_0000_0000_0000),
        (-subnormal, 0x8000_0000_0000_0001, 0x3ff0_0000_0000_0000),
        (0.7, 0x3fe4_9d6e_6946_19b8, 0x3fe8_7996_529f_9d93),
        (FRAC_PI_2, 0x3ff0_0000_0000_0000, 0x3c91_a626_3314_5c07),
        (-FRAC_PI_2, 0xbff0_0000_0000_0000, 0x3c91_a626_3314_5c07),
        (PI, 0x3ca1_a626_3314_5c07, 0xbff0_0000_0000_0000),
        (-PI, 0xbca1_a626_3314_5c07, 0xbff0_0000_0000_0000),
        (2.1, 0x3feb_9f69_3feb_72fb, 0xbfe0_27b3_0498_9eca),
        (3.75, 0xbfe2_4a3a_f675_0621, 0xbfea_4205_b286_67f7),
        (5.3, 0xbfea_a1ef_54bc_123b, 0x3fe1_bd6f_3f74_32d5),
        (
            524288.0_f64.next_down(),
            0x3fc5_7481_ec71_71ca,
            0x3fef_8c19_86cb_bf43,
        ),
        (524288.0, 0x3fc5_7481_ec90_fde3, 0x3fef_8c19_86ca_67fa),
        (
            524288.0_f64.next_up(),
            0x3fc5_7481_ecd0_1616,
            0x3fef_8c19_86c7_b96a,
        ),
        (1e20, 0xbfe4_a5e6_05fd_6450, 0x3fe8_7272_0fc6_0d3d),
        (-1e100, 0x3fd8_5c5e_5b92_9359, 0x3fed_9757_4968_41f5),
        (1e300, 0xbfea_2c16_b010_e385, 0xbfe2_6990_22ad_c4c1),
        (f64::MAX, 0x3f74_52fc_98b3_4e97, 0xbfef_ffe6_2ecf_ab75),
    ];
    for (angle, sine_bits, cosine_bits) in vectors {
        let (sine, cosine) = sin_cos(angle);
        assert_eq!(sine.to_bits(), sine_bits, "sin({angle:e})");
        assert_eq!(cosine.to_bits(), cosine_bits, "cos({angle:e})");
    }
}

#[test]
fn hypot_matches_high_precision_references_without_spurious_overflow_or_underflow() {
    let least_normal = f64::MIN_POSITIVE;
    let vectors = [
        (3.0, 4.0, 5.0_f64),
        (0.7, 1.3, 1.47648230602334),
        (1e-300, 1e-300, 1.414213562373095e-300),
        (1e300, 1e300, 1.4142135623730952e300),
        (8e307, 9e307, 1.2041594578792295e308),
        (1e300, 1e-300, 1e300),
        (least_normal, least_normal, 3.1467296279827175e-308),
        (1.23456e150, 9.87654e150, 9.953400462414843e150),
    ];
    for (a, b, expected) in vectors {
        for length in [hypot(a, -b), hypot(-b, a)] {
            assert!(
                length.to_bits().abs_diff(expected.to_bits()) <= 1,
                "hypot({a:e}, {b:e})"
            );
        }
    }
}

#[test]
fn hypot_pins_binary64_results_including_rounded_subnormals() {
    let subnormal = f64::from_bits(1);
    let subnormal_pair = f64::from_bits(2);
    let largest_subnormal = f64::MIN_POSITIVE.next_down();
    let vectors = [
        (0.0, -0.0, 0),
        (3.0, 4.0, 0x4014_0000_0000_0000),
        (1.0, 1.0, 0x3ff6_a09e_667f_3bcd),
        (0.7, -1.3, 0x3ff7_9fab_e917_e2f5),
        (1e300, -1e300, 0x7e40_e4d5_0f99_b211),
        (f64::MAX, f64::MAX, 0x7ff0_0000_0000_0000),
        (f64::MAX, 1.0, 0x7fef_ffff_ffff_ffff),
        (subnormal, subnormal, 1),
        (subnormal_pair, subnormal_pair, 3),
        (largest_subnormal, largest_subnormal, 0x0016_a09e_667f_3bcb),
    ];
    for (a, b, expected) in vectors {
        assert_eq!(hypot(a, b).to_bits(), expected, "hypot({a:e}, {b:e})");
    }
}

#[test]
fn nonfinite_inputs_have_pinned_nan_and_infinity_behavior() {
    let nan = f64::from_bits(0xfff8_0000_0000_1234);
    for angle in [nan, f64::INFINITY, f64::NEG_INFINITY] {
        let (sine, cosine) = sin_cos(angle);
        assert_eq!(sine.to_bits(), 0x7ff8_0000_0000_0000);
        assert_eq!(cosine.to_bits(), 0x7ff8_0000_0000_0000);
    }
    assert_eq!(hypot(nan, 1.0).to_bits(), 0x7ff8_0000_0000_0000);
    assert_eq!(hypot(1.0, nan).to_bits(), 0x7ff8_0000_0000_0000);
    assert_eq!(hypot(f64::INFINITY, nan).to_bits(), 0x7ff0_0000_0000_0000);
    assert_eq!(
        hypot(nan, f64::NEG_INFINITY).to_bits(),
        0x7ff0_0000_0000_0000
    );
}

#[test]
fn dekker_hypot_matches_fma_reference_bit_for_bit() {
    #[expect(
        clippy::disallowed_methods,
        reason = "test-only FMA reference oracle verifying portable Dekker hypot"
    )]
    fn fma_hypot(a: f64, b: f64) -> f64 {
        let (a, b) = (a.abs(), b.abs());
        let (large, small) = if a < b { (b, a) } else { (a, b) };
        if small == 0.0 || small <= large * power_of_two(-27) {
            return large;
        }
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
        let sq_error = large.mul_add(large, -large_square) + small.mul_add(small, -small_square);
        let root = sum.sqrt();
        let residual = root.mul_add(-root, sum) + (sum_error + sq_error);
        (root + residual / (2.0 * root)) * restore
    }

    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next_u64 = || {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        state.wrapping_mul(0x2545_f491_4f6c_dd1d)
    };
    let mut samples = vec![
        (1.0_f64, 1.0_f64),
        (1.0_f64.next_down(), 1.0_f64.next_up()),
        (power_of_two(-450), power_of_two(-477).next_up()),
        (power_of_two(-450).next_down(), power_of_two(-477)),
        (power_of_two(450), power_of_two(423).next_up()),
        (power_of_two(450).next_down(), power_of_two(423)),
        (f64::MIN_POSITIVE, f64::MIN_POSITIVE),
        (f64::MIN_POSITIVE, f64::MIN_POSITIVE.next_up()),
        (f64::MAX, f64::MAX * power_of_two(-26)),
        (0.7, -1.3),
        (1.23456e150, 9.87654e150),
    ];
    for exp in [
        -1020_i32, -451, -450, -449, -100, -1, 0, 1, 100, 449, 450, 451, 1020,
    ] {
        for _ in 0..64 {
            let frac_a = next_u64() & ((1_u64 << 52) - 1);
            let frac_b = next_u64() & ((1_u64 << 52) - 1);
            let delta = (next_u64() % 28) as i32;
            let exp_a = (1023 + exp) as u64;
            let exp_b = (1023 + (exp - delta).max(-1022)) as u64;
            let a = f64::from_bits((exp_a << 52) | frac_a);
            let b = f64::from_bits((exp_b << 52) | frac_b);
            samples.push((a, b));
        }
    }
    for (a, b) in samples {
        assert_eq!(
            hypot(a, b).to_bits(),
            fma_hypot(a, b).to_bits(),
            "hypot({a:e}, {b:e}) bits diverged from FMA"
        );
    }
}

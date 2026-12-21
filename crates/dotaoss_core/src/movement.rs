//! Deterministic integer geometry: stepping, turning, distances.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::get_unwrap,
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::cast_possible_truncation,
    clippy::unchecked_time_subtraction,
    clippy::panic_in_result_fn,
    clippy::allow_attributes_without_reason,
    clippy::disallowed_methods
)]
#![cfg_attr(
    test,
    allow(
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::cast_possible_truncation,
        clippy::unchecked_time_subtraction,
        clippy::panic_in_result_fn,
        clippy::disallowed_methods,
        reason = "tests assert by panicking",
    )
)]

use dotaoss_proto::{Angle, Fixed, TickRate, Vec2};

use crate::rules;

/// Integer square root, rounded down.
#[inline]
pub fn isqrt64(n: i64) -> i64 {
    debug_assert!(n >= 0, "no square root of a negative");
    n.max(0).isqrt()
}

/// The distance covered in one tick at a per-second speed.
#[inline]
pub fn per_tick(speed: Fixed) -> Fixed {
    per_tick_at(speed, TickRate::DOTA)
}

#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    reason = "TickRate::per_second() is strictly positive (>= 30) so division cannot divide by zero or overflow i32"
)]
pub const fn per_tick_at(speed: Fixed, rate: TickRate) -> Fixed {
    Fixed {
        raw: speed.raw / rate.per_second() as i32,
    }
}

/// One movement step from `pos` towards `target`, no further than `step`.
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    reason = "i32 deltas promoted to i128: dx*dx + dy*dy <= 2^65, well below i128::MAX"
)]
pub fn move_towards(pos: Vec2, target: Vec2, step: Fixed) -> Vec2 {
    let dx = i128::from(target.x.raw) - i128::from(pos.x.raw);
    let dy = i128::from(target.y.raw) - i128::from(pos.y.raw);
    let dist = (dx * dx + dy * dy).isqrt();
    if dist <= i128::from(step.raw) {
        return target;
    }
    offset_along(pos, dx, dy, dist, i128::from(step.raw))
}

/// The point `distance` away from `from` along the line towards `towards`.
///
/// `from` itself when the two stand on the same spot.
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    reason = "i32 deltas promoted to i128: dx*dx + dy*dy <= 2^65, well below i128::MAX"
)]
pub fn point_along(from: Vec2, towards: Vec2, distance: Fixed) -> Vec2 {
    let dx = i128::from(towards.x.raw) - i128::from(from.x.raw);
    let dy = i128::from(towards.y.raw) - i128::from(from.y.raw);
    offset_along(
        from,
        dx,
        dy,
        (dx * dx + dy * dy).isqrt(),
        i128::from(distance.raw),
    )
}

#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::cast_possible_truncation,
    reason = "early return handles span == 0; i32 operands promoted to i128 cannot overflow, and result is clamped to i32::MIN..=i32::MAX before cast"
)]
pub(crate) fn offset_along(from: Vec2, dx: i128, dy: i128, span: i128, distance: i128) -> Vec2 {
    if span == 0 {
        return from;
    }
    let coordinate = |origin: Fixed, delta: i128| {
        let raw = i128::from(origin.raw) + delta * distance / span;
        Fixed {
            raw: raw.clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32,
        }
    };
    Vec2 {
        x: coordinate(from.x, dx),
        y: coordinate(from.y, dy),
    }
}

/// Fixed-point `atan(i / 256)` in brads (`0..=8192`, where `8192 = pi/4`).
const ATAN_OCTANT: [u16; 257] = [
    0, 41, 81, 122, 163, 204, 244, 285, 326, 367, 407, 448, 489, 529, 570, 610, 651, 692, 732, 773,
    813, 854, 894, 935, 975, 1015, 1056, 1096, 1136, 1177, 1217, 1257, 1297, 1337, 1377, 1417,
    1457, 1497, 1537, 1577, 1617, 1656, 1696, 1736, 1775, 1815, 1854, 1894, 1933, 1973, 2012, 2051,
    2090, 2129, 2168, 2207, 2246, 2285, 2324, 2363, 2401, 2440, 2478, 2517, 2555, 2594, 2632, 2670,
    2708, 2746, 2784, 2822, 2860, 2897, 2935, 2973, 3010, 3047, 3085, 3122, 3159, 3196, 3233, 3270,
    3307, 3344, 3380, 3417, 3453, 3490, 3526, 3562, 3599, 3635, 3670, 3706, 3742, 3778, 3813, 3849,
    3884, 3920, 3955, 3990, 4025, 4060, 4095, 4129, 4164, 4199, 4233, 4267, 4302, 4336, 4370, 4404,
    4438, 4471, 4505, 4539, 4572, 4605, 4639, 4672, 4705, 4738, 4771, 4803, 4836, 4869, 4901, 4933,
    4966, 4998, 5030, 5062, 5094, 5125, 5157, 5188, 5220, 5251, 5282, 5313, 5344, 5375, 5406, 5437,
    5467, 5498, 5528, 5559, 5589, 5619, 5649, 5679, 5708, 5738, 5768, 5797, 5826, 5856, 5885, 5914,
    5943, 5972, 6000, 6029, 6058, 6086, 6114, 6142, 6171, 6199, 6227, 6254, 6282, 6310, 6337, 6365,
    6392, 6419, 6446, 6473, 6500, 6527, 6554, 6580, 6607, 6633, 6660, 6686, 6712, 6738, 6764, 6790,
    6815, 6841, 6867, 6892, 6917, 6943, 6968, 6993, 7018, 7043, 7068, 7092, 7117, 7141, 7166, 7190,
    7214, 7238, 7262, 7286, 7310, 7334, 7358, 7381, 7405, 7428, 7451, 7475, 7498, 7521, 7544, 7566,
    7589, 7612, 7635, 7657, 7679, 7702, 7724, 7746, 7768, 7790, 7812, 7834, 7856, 7877, 7899, 7920,
    7942, 7963, 7984, 8005, 8026, 8047, 8068, 8089, 8110, 8131, 8151, 8172, 8192,
];

/// Fixed-point `round(tan(i * (pi/4) / 256) * 8192)` for `i in 0..=256`.
const TAN_OCTANT: [u16; 257] = [
    0, 25, 50, 75, 101, 126, 151, 176, 201, 226, 251, 277, 302, 327, 352, 377, 402, 428, 453, 478,
    503, 529, 554, 579, 604, 630, 655, 680, 705, 731, 756, 781, 807, 832, 858, 883, 908, 934, 959,
    985, 1010, 1036, 1061, 1087, 1113, 1138, 1164, 1189, 1215, 1241, 1267, 1292, 1318, 1344, 1370,
    1396, 1421, 1447, 1473, 1499, 1525, 1551, 1577, 1603, 1629, 1656, 1682, 1708, 1734, 1761, 1787,
    1813, 1840, 1866, 1892, 1919, 1945, 1972, 1999, 2025, 2052, 2079, 2105, 2132, 2159, 2186, 2213,
    2240, 2267, 2294, 2321, 2348, 2376, 2403, 2430, 2458, 2485, 2512, 2540, 2568, 2595, 2623, 2651,
    2678, 2706, 2734, 2762, 2790, 2818, 2846, 2875, 2903, 2931, 2960, 2988, 3016, 3045, 3074, 3102,
    3131, 3160, 3189, 3218, 3247, 3276, 3305, 3334, 3364, 3393, 3423, 3452, 3482, 3512, 3541, 3571,
    3601, 3631, 3661, 3692, 3722, 3752, 3783, 3813, 3844, 3875, 3905, 3936, 3967, 3998, 4029, 4061,
    4092, 4124, 4155, 4187, 4218, 4250, 4282, 4314, 4346, 4379, 4411, 4444, 4476, 4509, 4542, 4575,
    4608, 4641, 4674, 4707, 4741, 4774, 4808, 4842, 4876, 4910, 4944, 4979, 5013, 5048, 5083, 5117,
    5152, 5188, 5223, 5258, 5294, 5329, 5365, 5401, 5437, 5474, 5510, 5547, 5583, 5620, 5657, 5695,
    5732, 5769, 5807, 5845, 5883, 5921, 5960, 5998, 6037, 6076, 6115, 6154, 6193, 6233, 6273, 6313,
    6353, 6393, 6434, 6474, 6515, 6556, 6598, 6639, 6681, 6723, 6765, 6808, 6850, 6893, 6936, 6979,
    7023, 7066, 7110, 7155, 7199, 7244, 7289, 7334, 7379, 7425, 7471, 7517, 7563, 7610, 7657, 7704,
    7752, 7799, 7847, 7896, 7944, 7993, 8043, 8092, 8142, 8192,
];

/// Deterministic fixed-point `atan(num / den)` in brads (`0..=8192`) for `0 <= num <= den`, `den > 0`.
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::indexing_slicing,
    reason = "caller enforces 0 <= num <= den and den > 0; idx < 256 guarantees idx and idx + 1 are inside ATAN_OCTANT[257]"
)]
const fn atan_octant(num: i64, den: i64) -> i64 {
    let u = (num << 16) / den;
    let idx = (u >> 8) as usize;
    if idx >= 256 {
        return 8192;
    }
    let frac = u & 0xFF;
    let a = ATAN_OCTANT[idx] as i64;
    let b = ATAN_OCTANT[idx + 1] as i64;
    a + (((b - a) * frac + 128) >> 8)
}

/// Converts a non-negative angle in whole degrees (`0..=360`) to rounded brads (`65536 = 360°`).
/// Saturates at `u16::MAX` for `deg >= 360` instead of wrapping to `0`.
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::cast_possible_truncation,
    reason = "guarded to 0 < deg < 360; numerator fits i64 and quotient is strictly below u16::MAX"
)]
pub const fn degrees_to_brads(deg: i32) -> u16 {
    if deg <= 0 {
        return 0;
    }
    if deg >= 360 {
        return u16::MAX;
    }
    ((deg as i64 * 65_536 + 180) / 360) as u16
}

/// Converts half of a full cone angle in whole degrees (`full_deg / 2`) directly to rounded
/// brads without truncating odd angles before conversion.
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::cast_possible_truncation,
    reason = "guarded to 0 < full_deg < 720; numerator fits i64 and quotient is strictly below u16::MAX"
)]
pub const fn half_degrees_to_brads(full_deg: i32) -> u16 {
    if full_deg <= 0 {
        return 0;
    }
    if full_deg >= 720 {
        return u16::MAX;
    }
    ((full_deg as i64 * 65_536 + 360) / 720) as u16
}

/// Parses a decimal cosine threshold string (`-1.0..=1.0`, up to 6 fractional digits such as
/// `"0.08715"`) directly into the corresponding half-angle `arccos(cos)` in brads (`0..=32768`),
/// avoiding premature milli truncation.
#[inline]
#[expect(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "const parser for compile-time decimal cosine literals; loop guards i < bytes.len() and places < 6"
)]
pub const fn cos_str_to_brads(raw: &str) -> u16 {
    let bytes = raw.as_bytes();
    assert!(!bytes.is_empty(), "empty cosine string");
    let mut i = 0;
    let neg = if bytes[0] == b'-' {
        i = 1;
        true
    } else {
        false
    };
    let mut whole: i64 = 0;
    while i < bytes.len() && bytes[i] != b'.' {
        assert!(bytes[i].is_ascii_digit(), "invalid digit in cosine string");
        whole = whole * 10 + (bytes[i] - b'0') as i64;
        i += 1;
    }
    let mut frac: i64 = 0;
    let mut places = 0;
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && places < 6 {
            assert!(bytes[i].is_ascii_digit(), "invalid digit in cosine string");
            frac = frac * 10 + (bytes[i] - b'0') as i64;
            places += 1;
            i += 1;
        }
        while places < 6 {
            frac *= 10;
            places += 1;
        }
    }
    let micro = whole * 1_000_000 + frac;
    let signed = if neg { -micro } else { micro };
    cos_micro_to_brads(signed)
}

/// Converts a cosine threshold in millionths (`-1_000_000..=1_000_000`) into `arccos` brads
/// (`0..=32768`).
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "guarded to 0 <= c < 1_000_000 so 1e12 - c*c > 0 and resulting brads <= 32768 fits u16"
)]
pub const fn cos_micro_to_brads(cos_micro: i64) -> u16 {
    if cos_micro >= 1_000_000 {
        return 0;
    }
    if cos_micro <= -1_000_000 {
        return 32_768;
    }
    if cos_micro < 0 {
        return 32_768 - cos_micro_to_brads(-cos_micro);
    }
    let c = cos_micro;
    let s = (1_000_000_000_000i64 - c * c).isqrt();
    let brads = if s >= c {
        16_384 - atan_octant(c, s)
    } else {
        atan_octant(s, c)
    };
    brads as u16
}

/// Deterministic fixed-point `round(tan(brads * pi / 32768) * 8192)` for `brads in 0..=8192`.
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "brads in 0..=8192; idx < 256 guarantees idx and idx + 1 are inside TAN_OCTANT[257]"
)]
fn tan_octant(brads: i32) -> i32 {
    let idx = (brads >> 5) as usize;
    if idx >= 256 {
        return 8192;
    }
    let frac = brads & 31;
    let a = i32::from(TAN_OCTANT[idx]);
    let b = i32::from(TAN_OCTANT[idx + 1]);
    a + (((b - a) * frac + 16) >> 5)
}

/// The facing from one position towards another, in brads.
///
/// Deterministic fixed-point `atan2` via a 256-interval octant LUT with linear
/// interpolation: exact on the axes and diagonals, `< 0.006°` max error across
/// all 360°. [`heading_of`] is its inverse.
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    reason = "i32 deltas widened to i64 cannot overflow; octant & 0xFFFF fits u16"
)]
pub fn facing_towards(from: Vec2, to: Vec2) -> Angle {
    let dx = i64::from(to.x.raw) - i64::from(from.x.raw);
    let dy = i64::from(to.y.raw) - i64::from(from.y.raw);
    if dx == 0 && dy == 0 {
        return Angle { brads: 0 };
    }
    let (adx, ady) = (dx.abs(), dy.abs());
    let slope = if adx >= ady {
        atan_octant(ady, adx)
    } else {
        atan_octant(adx, ady)
    };
    let octant = match (dx >= 0, dy >= 0, adx >= ady) {
        (true, true, true) => slope,
        (true, true, false) => 16384 - slope,
        (false, true, false) => 16384 + slope,
        (false, true, true) => 32768 - slope,
        (false, false, true) => 32768 + slope,
        (false, false, false) => 49152 - slope,
        (true, false, false) => 49152 + slope,
        (true, false, true) => 65536 - slope,
    };
    Angle {
        brads: (octant & 0xFFFF) as u16,
    }
}

/// An offset pointing where a facing looks, matching [`facing_towards`].
///
/// The inverse of [`facing_towards`]: the facing from any point towards that
/// point plus this offset matches the angle handed in within `<= 1` brad.
/// Its larger component is 8192 world units.
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    reason = "brads is u16 widened to i32 and divisor 8192 is non-zero; rem is in 0..8192"
)]
pub fn heading_of(facing: Angle) -> Vec2 {
    let brads = i32::from(facing.brads);
    let rem = brads % 8192;
    let (dx, dy) = match brads / 8192 {
        0 => (8192, tan_octant(rem)),
        1 => (tan_octant(8192 - rem), 8192),
        2 => (-tan_octant(rem), 8192),
        3 => (-8192, tan_octant(8192 - rem)),
        4 => (-8192, -tan_octant(rem)),
        5 => (-tan_octant(8192 - rem), -8192),
        6 => (tan_octant(rem), -8192),
        _ => (8192, -tan_octant(8192 - rem)),
    };
    Vec2::from_ints(dx, dy)
}

/// The point `distance` from `from` along the heading `facing`.
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    reason = "heading components are <= 8192 in Fixed raw i128; dx*dx + dy*dy cannot overflow"
)]
pub fn point_ahead(from: Vec2, facing: Angle, distance: Fixed) -> Vec2 {
    let heading = heading_of(facing);
    let dx = i128::from(heading.x.raw);
    let dy = i128::from(heading.y.raw);
    offset_along(
        from,
        dx,
        dy,
        (dx * dx + dy * dy).isqrt(),
        i128::from(distance.raw),
    )
}

const _: () = assert!(dotaoss_proto::MAP_EXTENT == rules::MAP_SIZE);

/// Keeps a position on the map.
#[inline]
pub fn clamp_to_map(pos: Vec2) -> Vec2 {
    let max = Fixed::from_int(rules::MAP_SIZE);
    Vec2 {
        x: Fixed {
            raw: pos.x.raw.clamp(0, max.raw),
        },
        y: Fixed {
            raw: pos.y.raw.clamp(0, max.raw),
        },
    }
}

/// The shortest signed rotation from one facing to another, in brads.
///
/// An exactly opposite facing turns clockwise, as Dota's yaw difference lands in [-180, 180)
/// (measured: units told to walk straight behind them turned the negative way every time).
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    reason = "u16 angles widened to i32; modular difference in -32768..32768 cannot overflow i32"
)]
pub fn angle_delta(from: Angle, to: Angle) -> i32 {
    let d = (i32::from(to.brads) - i32::from(from.brads)) & 0xFFFF;
    if d >= 32768 { d - 65536 } else { d }
}

/// One tick of turning from a facing towards another, clamped by the rate.
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "modular brad addition wraps intentionally to u16 via low 16 bits"
)]
pub fn turn_towards(from: Angle, to: Angle, rate: u16) -> Angle {
    let clamped = angle_delta(from, to).clamp(-i32::from(rate), i32::from(rate));
    Angle {
        brads: (i32::from(from.brads) + clamped) as u16,
    }
}

/// Brads a body's yaw moves in the first tick of a turn, whatever its rate (it is the rate itself
/// for a slower body): 14.81 degrees, measured on Dota's server for every `MovementTurnRate`
/// from 0.5 up, in wards, creeps and heroes alike.
pub const FIRST_TURN_STEP_BRADS: u16 = 2696;

/// The rate the measured closing tables are for: 19.2 degrees a tick, a `MovementTurnRate` of 0.5.
const TABLE_RATE_BRADS: i32 = 3495;

/// What a closing step is, by what remains of a turn at full pace, in `(remaining, step)` brads of
/// a body turning at [`TABLE_RATE_BRADS`]; between two points the step is on the straight line
/// between them, and no step is taken up to the first. A body of another rate takes the same shape
/// with remaining and step both scaled by its rate (measured on heroes of rates 0.6 to 1 and units
/// of 0.9, 1.4 and 2.5, to 0.1 degree). Measured per frame on Dota 7.42a build 6997's server.
const CLOSING_STEPS: [(i32, i32); 25] = [
    (1738, 0),
    (1791, 87),
    (1819, 137),
    (1848, 189),
    (1964, 384),
    (1995, 435),
    (2044, 508),
    (2110, 599),
    (2215, 737),
    (2454, 1007),
    (2476, 1029),
    (2576, 1123),
    (2620, 1163),
    (2632, 1174),
    (3144, 1553),
    (3202, 1587),
    (3275, 1629),
    (3481, 1740),
    (3603, 1799),
    (3639, 1817),
    (4140, 2019),
    (4731, 2205),
    (4877, 2243),
    (5023, 2279),
    (5097, 2297),
];

/// The same, for the tick after a turn's first step, for a body of [`TABLE_RATE_BRADS`]: it has
/// not reached its pace, and brakes later and less.
const AFTER_FIRST_STEPS: [(i32, i32); 5] = [
    (1092, 0),
    (1673, 522),
    (2401, 1183),
    (2989, 1482),
    (3058, 1511),
];

/// How far the closing of a body of another rate moves along the remaining angle than a body of
/// [`TABLE_RATE_BRADS`] does after its first step, per brad of rate, in thousandths.
const AFTER_FIRST_SHIFT_PER_BRAD: i32 = 133;

/// Remaining angle, in brads, from which a body of [`TABLE_RATE_BRADS`] lands in one tick after its
/// first step, instead of closing in over two: 16.8 degrees. A faster body lands from less of it,
/// [`LANDING_FALL_PER_BRAD`] thousandths of a brad per brad of rate.
const AFTER_FIRST_LANDING_BRADS: i32 = 3058;
const LANDING_FALL_PER_BRAD: i32 = 1200;

/// How far past a full step a body at its pace still takes full steps before closing in, in
/// `(rate, brads)` points: a body of [`TABLE_RATE_BRADS`] closes in once what remains is within 9.19
/// degrees of its step, a body of rate 0.6 within 7.41 and of rate 1 or more within 0.29 (measured
/// on Dota's server where a turn is seen to close in and where to go on, per rate); a slower body's
/// is in proportion to the square of its rate.
const BRAKING_MARGINS: [(i32, i32); 3] = [(3495, 1673), (3932, 1349), (4588, 53)];

#[cfg(test)]
const _: () = {
    const fn assert_strictly_ascending(table: &[(i32, i32)]) {
        let mut i = 1;
        while i < table.len() {
            assert!(
                table[i].0 > table[i - 1].0,
                "interpolation knot table must be strictly ascending"
            );
            i += 1;
        }
    }
    assert_strictly_ascending(&CLOSING_STEPS);
    assert_strictly_ascending(&AFTER_FIRST_STEPS);
    assert_strictly_ascending(&BRAKING_MARGINS);
};

/// Where a turn stands between two ticks, kept with the signed step in a body's angular velocity:
/// `step + (phase << PHASE_SHIFT)`, negative for a turn to the right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TurnPhase {
    /// Not turning (or the last tick turned the other way): the next step is a first one.
    Rest = 0,
    /// The first step was taken: the pace is not yet reached.
    First = 1,
    /// Whole steps at the body's rate.
    Cruise = 2,
    /// The closing step was taken: the next tick lands.
    Closed = 3,
}

const PHASE_SHIFT: u32 = 16;

impl TurnPhase {
    fn of(vel: i32) -> Self {
        match vel.unsigned_abs() >> PHASE_SHIFT {
            1 => Self::First,
            2 => Self::Cruise,
            3 => Self::Closed,
            _ => Self::Rest,
        }
    }
}

/// `table` read at `at`: the line between the two points about it, its first step before the
/// first point and its last after the last.
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    reason = "called only with strictly ascending small static knot tables where to > from and products fit i32"
)]
fn read_table(table: &[(i32, i32)], at: i32) -> i32 {
    let Some(&(first_at, first_step)) = table.first() else {
        return 0;
    };
    if at <= first_at {
        return first_step;
    }
    for pair in table.windows(2) {
        let [(from, low), (to, high)] = *pair else {
            continue;
        };
        if at <= to {
            return low + (high - low) * (at - from) / (to - from);
        }
    }
    table.last().map_or(0, |&(_, step)| step)
}

/// The closing step of a body at full pace, with `remaining` brads to go, by [`CLOSING_STEPS`]
/// scaled to its rate.
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::cast_possible_truncation,
    reason = "called only when rate > 0 and remaining is bounded by u16 angle space; scaled values fit i32"
)]
fn closing_step(remaining: i32, rate: i32) -> i32 {
    let scaled = i64::from(remaining) * i64::from(TABLE_RATE_BRADS) / i64::from(rate);
    let step = i64::from(read_table(&CLOSING_STEPS, scaled as i32));
    (step * i64::from(rate) / i64::from(TABLE_RATE_BRADS)) as i32
}

/// How much past its rate a body at full pace still takes whole steps: what remains must be above
/// its rate by this to go on at pace.
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::cast_possible_truncation,
    reason = "BRAKING_MARGINS has strictly ascending positive knots; intermediate products fit i64 and interpolated margins fit i32"
)]
fn braking_margin(rate: i32) -> i32 {
    let [(slow_rate, slow_margin), ..] = BRAKING_MARGINS;
    if rate < slow_rate {
        let ratio = i64::from(rate);
        return (i64::from(slow_margin) * ratio * ratio
            / (i64::from(slow_rate) * i64::from(slow_rate))) as i32;
    }
    for pair in BRAKING_MARGINS.windows(2) {
        let [(from, near), (to, far)] = *pair else {
            continue;
        };
        if rate <= to {
            return near + (far - near) * (rate - from) / (to - from);
        }
    }
    BRAKING_MARGINS.last().map_or(0, |&(_, margin)| margin)
}

/// The step after a first one, with `remaining` brads to go for a body of `rate`, and the phase it
/// leaves the turn in: a whole step while more than a step remains; one landing step for a
/// turn nearly done; otherwise the first of two closing steps, nothing at all for a short one.
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    reason = "rate is u16 widened to i32 and divisor 1000 is non-zero; intermediate products fit i32"
)]
fn step_after_first(remaining: i32, rate: i32) -> (i32, TurnPhase) {
    if remaining > rate {
        return (rate, TurnPhase::Cruise);
    }
    if rate <= i32::from(FIRST_TURN_STEP_BRADS) {
        return (remaining, TurnPhase::Rest);
    }
    let faster = rate - TABLE_RATE_BRADS;
    let landing = (AFTER_FIRST_LANDING_BRADS - faster * LANDING_FALL_PER_BRAD / 1000).max(0);
    if remaining >= landing {
        return (remaining, TurnPhase::Rest);
    }
    let shift = faster * AFTER_FIRST_SHIFT_PER_BRAD / 1000;
    let step = read_table(&AFTER_FIRST_STEPS, remaining - shift);
    (step.min(remaining), TurnPhase::Closed)
}

/// One tick of Dota's turning, measured on its server at 30 Hz: the yaw moves
/// [`FIRST_TURN_STEP_BRADS`] (or the rate, when that is less) from rest; then `rate` brads a tick
/// while the angle left is more than the rate and its braking margin; then a closing step by
/// what is left ([`closing_step`]) and the rest in the tick after. A turn the other way starts
/// afresh. `vel` is the signed value the last tick returned: `step + (phase << 16)`, or 0 for
/// a body at rest. Returns `(next_facing, next_vel)`.
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "rate and remaining are bounded by u16 angles; modular brad update wraps intentionally to u16"
)]
pub fn turn_step_curve(from: Angle, to: Angle, rate: u16, vel: i32) -> (Angle, i32) {
    if rate == 0 {
        return (from, 0);
    }
    let delta = angle_delta(from, to);
    if delta == 0 {
        return (to, 0);
    }
    let direction = delta.signum();
    let remaining = delta.abs();
    let rate = i32::from(rate);
    let phase = if vel.signum() == direction {
        TurnPhase::of(vel)
    } else {
        TurnPhase::Rest
    };
    let (step, next) = match phase {
        TurnPhase::Rest => {
            let first = rate.min(i32::from(FIRST_TURN_STEP_BRADS));
            if remaining <= first {
                (remaining, TurnPhase::Rest)
            } else {
                (first, TurnPhase::First)
            }
        }
        TurnPhase::First => step_after_first(remaining, rate),
        TurnPhase::Cruise => {
            if remaining > rate + braking_margin(rate) {
                (rate, TurnPhase::Cruise)
            } else {
                (
                    closing_step(remaining, rate).min(remaining),
                    TurnPhase::Closed,
                )
            }
        }
        TurnPhase::Closed => {
            if remaining <= rate {
                (remaining, TurnPhase::Rest)
            } else {
                (rate, TurnPhase::Cruise)
            }
        }
    };
    let facing = Angle {
        brads: (i32::from(from.brads) + direction * step) as u16,
    };
    let next_vel = if next == TurnPhase::Rest {
        0
    } else {
        direction * (step + ((next as i32) << PHASE_SHIFT))
    };
    (facing, next_vel)
}

/// How far a facing is from another, in brads, ignoring direction.
#[inline]
#[expect(
    clippy::cast_possible_truncation,
    reason = "angle_delta lies in -32768..32768 so unsigned_abs() <= 32768 fits u16"
)]
pub fn facing_gap(a: Angle, b: Angle) -> u16 {
    angle_delta(a, b).unsigned_abs() as u16
}

/// Ticks a body at rest takes, turning at a rate, to face within the angle an attack allows
/// ([`rules::ATTACK_ANGLE_BRADS`]) of a wanted facing.
#[inline]
pub fn aim_ticks(facing: Angle, wanted: Angle, rate: u16) -> u32 {
    turn_ticks(facing, wanted, rate, rules::ATTACK_ANGLE_BRADS)
}

/// Ticks a body at rest, turning at a rate, stands before it may walk off in a new direction: it
/// walks once within [`rules::MOVE_ANGLE_BRADS`] of it.
#[inline]
pub fn stall_ticks(facing: Angle, wanted: Angle, rate: u16) -> u32 {
    turn_ticks(facing, wanted, rate, rules::MOVE_ANGLE_BRADS)
}

/// Angles off a cast's aim, in degrees, that [`CAST_TOLERANCE_ROWS`] give a tolerance for.
const CAST_TOLERANCE_ANGLES: [i32; 5] = [11, 45, 90, 135, 180];

/// How far off its aim a caster may still be, in tenths of a degree, when it begins a cast, for a
/// caster that turns at the first rate and at the second (`MovementTurnRate` 0.6 and 1.0, the
/// slowest and the fastest hero), by how far off its aim it was when the cast was first in reach
/// ([`CAST_TOLERANCE_ANGLES`]; the line between two of them in between, the first value below
/// the first and the last above the last).
///
/// Measured on Dota's server: a caster is let begin while it is still coming round, by this much
/// the more the further it had to come round and the faster it turns. Held short of its point by
/// a set gap every tick, a Juggernaut (0.6), Pudge (0.7), Mars (0.8), Shadow Fiend (0.9) and Kez
/// (1.0) begin at the gaps these rows give to within a tenth of a degree, at each of ten angles
/// (Dota 7.42a build 6997); a rate between the two rows is on the line between them.
/// Casters that turn slower than 0.6 (neutral creeps) were not measured and take the first row.
const CAST_TOLERANCE_ROWS: [(i32, [i32; 5]); 2] = [
    (
        crate::turn_rate_brads(crate::item_data::Dec::of("0.6")) as i32,
        [132, 324, 588, 840, 1104],
    ),
    (
        crate::turn_rate_brads(crate::item_data::Dec::of("1.0")) as i32,
        [132, 384, 732, 1080, 1416],
    ),
];

/// How far off its aim a caster may be, in brads, when it begins a cast, given how far off it
/// stood, in brads, the first tick the cast was in reach, and how fast it turns, in brads a tick.
#[must_use]
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    reason = "from_fn index is in 0..5 matching static array lengths; far_rate > near_rate and divisors 360/3600 are non-zero; output clamped to u16"
)]
pub fn cast_tolerance(gap: u16, rate: u16) -> u16 {
    let rate = i64::from(rate);
    let [(near_rate, near), (far_rate, far)] = CAST_TOLERANCE_ROWS;
    let (near_rate, far_rate) = (i64::from(near_rate), i64::from(far_rate));
    let at_rate = |index: usize| {
        let (near, far) = (i64::from(near[index]), i64::from(far[index]));
        near + (far - near) * (rate.clamp(near_rate, far_rate) - near_rate) / (far_rate - near_rate)
    };
    let brads_of = |tenths: i64| (tenths * 65_536 + 1_800) / 3_600;
    let line: [(i32, i32); 5] = std::array::from_fn(|index| {
        (
            (i64::from(CAST_TOLERANCE_ANGLES[index]) * 65_536 / 360) as i32,
            brads_of(at_rate(index)) as i32,
        )
    });
    let tolerance = read_table(&line, i32::from(gap));
    tolerance.clamp(0, i32::from(u16::MAX)) as u16
}

/// Most ticks any turn takes: half a turn at the least rate a unit has, with room to spare.
const TURN_TICKS_LIMIT: u32 = 256;

/// Ticks a body at rest, turning at a rate, takes to bring a facing within `tolerance` of a wanted
/// one, by [`turn_step_curve`] itself. A body that cannot turn never does, and takes the limit.
fn turn_ticks(facing: Angle, wanted: Angle, rate: u16, tolerance: u16) -> u32 {
    let (mut at, mut vel) = (facing, 0);
    for ticks in 0..TURN_TICKS_LIMIT {
        if facing_gap(at, wanted) <= tolerance {
            return ticks;
        }
        (at, vel) = turn_step_curve(at, wanted, rate, vel);
    }
    TURN_TICKS_LIMIT
}

/// Squared distance from a point to a segment, in the raw units of
/// [`Vec2::distance_squared`], saturated at `i64::MAX` for out-of-map inputs.
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::cast_possible_truncation,
    reason = "i32 deltas promoted to i128/u128: cross <= (2^32 - 1)^2 so cross^2 fits u128, len2 > 0 in the interior branch, and result is capped at i64::MAX"
)]
pub fn segment_distance_squared(p: Vec2, a: Vec2, b: Vec2) -> i64 {
    let apx = i128::from(p.x.raw) - i128::from(a.x.raw);
    let apy = i128::from(p.y.raw) - i128::from(a.y.raw);
    let abx = i128::from(b.x.raw) - i128::from(a.x.raw);
    let aby = i128::from(b.y.raw) - i128::from(a.y.raw);
    let dot = apx * abx + apy * aby;
    let len2 = abx * abx + aby * aby;
    let distance = if dot <= 0 {
        (apx * apx + apy * apy) as u128
    } else if dot >= len2 {
        let bpx = apx - abx;
        let bpy = apy - aby;
        (bpx * bpx + bpy * bpy) as u128
    } else {
        // Three i32 points span at most a (2^32 - 1)^2 area. Its square
        // fits u128, including when a wire position lies outside the map.
        let cross = (apx * aby - apy * abx).unsigned_abs();
        cross * cross / len2 as u128
    };
    distance.min(i64::MAX as u128) as i64
}

/// Whether the floored squared distance to a segment is strictly below `limit`.
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    reason = "i32 deltas promoted to i128/u128: cross <= (2^32 - 1)^2, len2 <= 2^65, limit <= 2^63 - 1 so both sides fit u128"
)]
pub fn segment_distance_below(p: Vec2, a: Vec2, b: Vec2, limit: i64) -> bool {
    if limit <= 0 {
        return false;
    }
    let apx = i128::from(p.x.raw) - i128::from(a.x.raw);
    let apy = i128::from(p.y.raw) - i128::from(a.y.raw);
    let abx = i128::from(b.x.raw) - i128::from(a.x.raw);
    let aby = i128::from(b.y.raw) - i128::from(a.y.raw);
    let dot = apx * abx + apy * aby;
    if dot <= 0 {
        return a.distance_squared(p) < limit;
    }
    let len2 = abx * abx + aby * aby;
    if dot >= len2 {
        return b.distance_squared(p) < limit;
    }
    let cross = (apx * aby - apy * abx).unsigned_abs();
    // The cross product is bounded by the area spanned by three i32 points.
    // The length squared uses at most 65 bits, and the limit at most 63.
    cross * cross < len2 as u128 * limit as u128
}

/// Squared distance from a point to an axis-aligned box given by its low
/// and high corners, in the raw units of [`Vec2::distance_squared`]. Zero
/// inside the box, saturated at `i64::MAX` for out-of-map inputs.
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "i32 deltas promoted to i128 cannot overflow and result is capped at i64::MAX before casting"
)]
pub fn point_box_distance_squared(p: Vec2, lo: Vec2, hi: Vec2) -> i64 {
    let axis = |p: Fixed, lo: Fixed, hi: Fixed| {
        let p = i128::from(p.raw);
        (i128::from(lo.raw) - p).max(p - i128::from(hi.raw)).max(0)
    };
    let dx = axis(p.x, lo.x, hi.x);
    let dy = axis(p.y, lo.y, hi.y);
    (dx * dx + dy * dy).min(i128::from(i64::MAX)) as i64
}

/// Whether a segment touches an axis-aligned box.
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    reason = "i32 deltas promoted to i64/i128: products of two 33-bit values fit easily in i128"
)]
pub fn segment_hits_box(a: Vec2, b: Vec2, lo: Vec2, hi: Vec2) -> bool {
    if a.x.max(b.x) < lo.x || a.x.min(b.x) > hi.x || a.y.max(b.y) < lo.y || a.y.min(b.y) > hi.y {
        return false;
    }
    let dx = i64::from(b.x.raw) - i64::from(a.x.raw);
    let dy = i64::from(b.y.raw) - i64::from(a.y.raw);
    if dx == 0 && dy == 0 {
        return true;
    }
    // Along the segment's normal the segment is one point; the box
    // straddles it or misses it.
    let (mut least, mut most) = (i128::MAX, i128::MIN);
    for (cx, cy) in [(lo.x, lo.y), (hi.x, lo.y), (hi.x, hi.y), (lo.x, hi.y)] {
        let rx = i128::from(cx.raw) - i128::from(a.x.raw);
        let ry = i128::from(cy.raw) - i128::from(a.y.raw);
        let side = -i128::from(dy) * rx + i128::from(dx) * ry;
        least = least.min(side);
        most = most.max(side);
    }
    least <= 0 && most >= 0
}

/// Squared distance from a segment to an axis-aligned box, in the raw units
/// of [`Vec2::distance_squared`]. Zero where they touch.
#[inline]
pub fn segment_box_distance_squared(a: Vec2, b: Vec2, lo: Vec2, hi: Vec2) -> i64 {
    if segment_hits_box(a, b, lo, hi) {
        return 0;
    }
    let mut best = point_box_distance_squared(a, lo, hi).min(point_box_distance_squared(b, lo, hi));
    for corner in [lo, Vec2 { x: hi.x, y: lo.y }, hi, Vec2 { x: lo.x, y: hi.y }] {
        best = best.min(segment_distance_squared(corner, a, b));
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facing_towards_matches_atan2_within_0_05_degrees_all_360() {
        let origin = Vec2::from_ints(5000, 5000);
        let radius = 4000.0_f64;
        let mut max_err_deg = 0.0_f64;
        for tenth_deg in 0..3600 {
            let deg = f64::from(tenth_deg) / 10.0;
            let rad = deg.to_radians();
            let to = Vec2 {
                x: Fixed {
                    raw: origin.x.raw + (rad.cos() * radius * 65536.0).round() as i32,
                },
                y: Fixed {
                    raw: origin.y.raw + (rad.sin() * radius * 65536.0).round() as i32,
                },
            };
            let got = facing_towards(origin, to);
            let got_deg = f64::from(got.brads) * 360.0 / 65536.0;
            let mut diff = (got_deg - deg).abs();
            if diff > 180.0 {
                diff = 360.0 - diff;
            }
            max_err_deg = max_err_deg.max(diff);
            assert!(
                diff < 0.05,
                "angle {deg} deg: got {got_deg:.4} deg (err {diff:.4} deg)"
            );
        }
        assert!(
            max_err_deg < 0.02,
            "max facing_towards error {max_err_deg:.5} deg exceeded 0.02 deg"
        );
    }

    /// The tolerances Dota's server was measured to give at the knots, for its slowest and its
    /// fastest hero, in tenths of a degree.
    #[test]
    fn a_cast_tolerance_is_the_measured_one_at_each_knot_for_the_slowest_and_the_fastest_hero() {
        let brads = |degrees: i64| (degrees * 65_536 / 360) as u16;
        let tenths = |tolerance: u16| (i64::from(tolerance) * 3_600 + 32_768) / 65_536;
        let slowest = crate::turn_rate_brads(crate::item_data::Dec::of("0.6"));
        let fastest = crate::turn_rate_brads(crate::item_data::Dec::of("1.0"));
        for (degrees, slow, fast) in [
            (45, 324, 384),
            (90, 588, 732),
            (135, 840, 1080),
            (180, 1104, 1416),
        ] {
            assert_eq!(
                tenths(cast_tolerance(brads(degrees), slowest)),
                slow,
                "{degrees} degrees round, turning at the slowest hero's rate"
            );
            assert_eq!(
                tenths(cast_tolerance(brads(degrees), fastest)),
                fast,
                "{degrees} degrees round, turning at the fastest hero's rate"
            );
        }
    }

    #[test]
    fn a_cast_tolerance_is_the_first_rows_below_the_slowest_rate_and_the_last_rows_above_the_fastest()
     {
        let gap = (90 * 65_536 / 360) as u16;
        let slowest = crate::turn_rate_brads(crate::item_data::Dec::of("0.6"));
        let fastest = crate::turn_rate_brads(crate::item_data::Dec::of("1.0"));
        assert_eq!(
            cast_tolerance(gap, slowest / 2),
            cast_tolerance(gap, slowest)
        );
        assert_eq!(
            cast_tolerance(gap, fastest * 2),
            cast_tolerance(gap, fastest)
        );
    }

    #[test]
    fn heading_of_roundtrips_with_facing_towards_for_all_65536_brads() {
        let origin = Vec2::from_ints(5000, 5000);
        for brads in 0..=u16::MAX {
            let angle = Angle { brads };
            let got = facing_towards(origin, origin + heading_of(angle));
            let gap = facing_gap(angle, got);
            assert!(
                gap <= 2,
                "brads {brads}: heading_of round-tripped to {} (gap {gap})",
                got.brads
            );
        }
    }

    #[test]
    fn degrees_and_cos_str_convert_to_exact_brads() {
        assert_eq!(degrees_to_brads(0), 0);
        assert_eq!(degrees_to_brads(45), 8_192);
        assert_eq!(degrees_to_brads(70), 12_743);
        assert_eq!(degrees_to_brads(90), 16_384);
        assert_eq!(degrees_to_brads(110), 20_025);
        assert_eq!(degrees_to_brads(120), 21_845);
        assert_eq!(degrees_to_brads(180), 32_768);
        assert_eq!(degrees_to_brads(360), u16::MAX);
        assert_eq!(half_degrees_to_brads(140), 12_743);
        assert_eq!(half_degrees_to_brads(240), 21_845);
        assert_eq!(half_degrees_to_brads(141), 12_834);
        assert_eq!(cos_str_to_brads("1"), 0);
        assert_eq!(cos_str_to_brads("0"), 16_384);
        assert_eq!(cos_str_to_brads("-1"), 32_768);
        // arccos(0.08715) = 85.0003° -> 15474 brads (exact Medusa Stone Gaze vision_cone)
        assert_eq!(cos_str_to_brads("0.08715"), 15_474);
    }
}

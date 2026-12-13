//! Shop queries can receive signed Q16.16 unit positions from an untrusted snapshot.

use dotaoss_core::{segment_distance_below, segment_distance_squared};
use dotaoss_proto::{Fixed, Vec2};

#[test]
fn shop_segment_projection_handles_extreme_wire_coordinates_without_overflow() {
    let point = |x, y| Vec2 {
        x: Fixed { raw: x },
        y: Fixed { raw: y },
    };
    let low = i32::MIN;
    let high = i32::MAX;
    // The projection lies halfway along the diagonal. The cross-product square
    // exceeds i128::MAX, although its quotient is a representable squared distance.
    let expected = (u128::from(u32::MAX).pow(2) / 2) as i64;
    assert_eq!(
        segment_distance_squared(point(low, high), point(low, low), point(high, high)),
        expected
    );
}

#[test]
fn strict_segment_threshold_matches_floored_distance_at_wire_extremes() {
    let point = |x, y| Vec2 {
        x: Fixed { raw: x },
        y: Fixed { raw: y },
    };
    let points = [
        point(i32::MIN, i32::MIN),
        point(i32::MIN, i32::MAX),
        point(i32::MAX, i32::MIN),
        point(i32::MAX, i32::MAX),
        point(0, 0),
        point(1, 2),
        point(4, -1),
    ];
    for a in points {
        for b in points {
            for p in points {
                let distance = segment_distance_squared(p, a, b);
                for limit in [0, distance, distance.saturating_add(1), i64::MAX] {
                    assert_eq!(segment_distance_below(p, a, b, limit), distance < limit);
                }
            }
        }
    }
}

//! Clips tether geometry to the viewer's sight over the map cells.

use dotaoss_proto::{Fixed, TetherSpan, Vec2, game_limits::MAX_TETHER_SPANS};

/// Interpolate by distance along the line, using enough precision for the entire map.
fn along(from: Vec2, to: Vec2, numerator: i64, denominator: i64) -> Vec2 {
    let axis = |start: Fixed, end: Fixed| {
        let delta = i128::from(end.raw) - i128::from(start.raw);
        Fixed {
            raw: (i128::from(start.raw) + delta * i128::from(numerator) / i128::from(denominator))
                as i32,
        }
    };
    Vec2 {
        x: axis(from.x, to.x),
        y: axis(from.y, to.y),
    }
}

fn cell_crossings(from: Vec2, to: Vec2) -> Vec<(i64, i64)> {
    const CELL: i64 = (dotaoss_core::rules::GRID_CELL_SIZE as i64) << Fixed::FRAC_BITS;
    let mut fractions = vec![(0, 1), (1, 1)];
    for (from, to) in [(from.x, to.x), (from.y, to.y)] {
        let (from, to) = (i64::from(from.raw), i64::from(to.raw));
        let distance = (to - from).abs();
        let first = from.min(to).div_euclid(CELL) + 1;
        let last = (from.max(to) - 1).div_euclid(CELL);
        fractions.extend((first..=last).map(|cell| ((cell * CELL - from).abs(), distance)));
    }
    let compare = |a: &(i64, i64), b: &(i64, i64)| {
        (i128::from(a.0) * i128::from(b.1)).cmp(&(i128::from(b.0) * i128::from(a.1)))
    };
    fractions.sort_unstable_by(compare);
    fractions.dedup_by(|a, b| compare(a, b).is_eq());
    fractions
}

fn sight_edge(mut visible: Vec2, mut hidden: Vec2, sees: &impl Fn(Vec2) -> bool) -> Vec2 {
    for _ in 0..i32::BITS {
        let center = along(visible, hidden, 1, 2);
        if center == visible || center == hidden {
            break;
        }
        if sees(center) {
            visible = center;
        } else {
            hidden = center;
        }
    }
    visible
}

pub(super) fn visible_spans(
    source: Vec2,
    head: Vec2,
    sees_source: bool,
    sees_head: bool,
    sees: impl Fn(Vec2) -> bool,
) -> Vec<TetherSpan> {
    let crossings = cell_crossings(source, head);
    let mut spans: Vec<TetherSpan> = Vec::new();
    for (index, interval) in crossings.windows(2).enumerate() {
        let [(a, b), (c, d)] = [interval[0], interval[1]];
        let start = along(source, head, a, b);
        let end = along(source, head, c, d);
        let (start_seen, end_seen) = (sees(start), sees(end));
        // Detection may hide a unit even when the viewer can see its ground cell.
        // Omit that cell so an endpoint cannot disclose the unit's exact location.
        if (index == 0 && !sees_source && start_seen)
            || (index == crossings.len() - 2 && !sees_head && end_seen)
        {
            continue;
        }
        let sample = |step| {
            let point = along(start, end, step, 1024);
            (point, sees(point))
        };
        let points = [
            (start, start_seen),
            sample(1),
            sample(512),
            sample(1023),
            (end, end_seen),
        ];
        for bounds in points.windows(2) {
            let (start, end) = match (bounds[0], bounds[1]) {
                ((a, true), (b, true)) => (a, b),
                ((a, true), (b, false)) => (a, sight_edge(a, b, &sees)),
                ((a, false), (b, true)) => (sight_edge(b, a, &sees), b),
                _ => continue,
            };
            let reaches_head = sees_head && end == head;
            if let Some(last) = spans.last_mut().filter(|span| span.end == start) {
                last.end = end;
                last.reaches_head = reaches_head;
            } else if spans.len() < MAX_TETHER_SPANS {
                spans.push(TetherSpan {
                    start,
                    end,
                    reaches_source: sees_source && start == source,
                    reaches_head,
                });
            } else {
                return spans;
            }
        }
    }
    spans
}

//! Where every body stands, by bucket, for asking who is near a spot.

use bota_core::rules;
use bota_proto::{Fixed, Vec2};

use crate::game::Entity;

const BUCKETS: usize = rules::BUCKETS;

/// One body as the index has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Body {
    pub entity: Entity,
    /// Where it stood when the index was laid.
    pub at: Vec2,
    /// Its collision size.
    pub radius: Fixed,
    /// Its bound radius (used for hero-vs-creep separation in Dota 7.42).
    pub bound: Fixed,
    /// Whether this body is a hero.
    pub is_hero: bool,
    /// Whether this body is a lane or neutral creep.
    pub is_creep: bool,
    /// Whether it never moves at all.
    pub fixed: bool,
    /// Whether it is not walking this tick ([`crate::game::World::walking`]):
    /// a stationary unit, which every walker's short pather lays its way
    /// round.
    pub stationary: bool,
}

impl Body {
    /// Pairwise collision separation distance between `self` and `other`.
    ///
    /// Dota 7.42 separates Hero–Creep pairs by their bound-radius sum
    /// (`24+16=40u` melee/flagbearer/siege, `24+8=32u` ranged, `24+24=48u`
    /// neutral), while keeping collision-radius sums for Hero–Hero (`54u`),
    /// Creep–Creep (`72u`/`36u`), and Unit–Building (`171u`/`180u`/`187u`).
    #[inline]
    pub fn separation_distance(&self, other: &Body) -> Fixed {
        if (self.is_hero && other.is_creep) || (self.is_creep && other.is_hero) {
            self.bound + other.bound
        } else {
            self.radius + other.radius
        }
    }
}

/// Every body of the world by the bucket it stands in, laid once a tick.
/// A bucket holds its bodies in entity order, and buckets are read in row
/// order.
#[derive(Clone, Debug, Default)]
pub struct BodyIndex {
    /// Where each bucket's bodies begin in `items`, one more entry than
    /// there are buckets.
    start: Vec<u32>,
    /// Every body, grouped by bucket.
    items: Vec<Body>,
    max_bound: u32,
    /// Positioned entities omitted from the walking index.
    pub(super) area_extras: Vec<Entity>,
}

impl BodyIndex {
    pub fn empty() -> BodyIndex {
        BodyIndex {
            start: vec![0; BUCKETS * BUCKETS + 1],
            items: Vec::new(),
            max_bound: 0,
            area_extras: Vec::with_capacity(crate::engine::INITIAL_SLOT_CAPACITY),
        }
    }

    /// Lays the index out afresh from bodies given in entity order.
    pub fn lay(&mut self, bodies: &[Body]) {
        self.max_bound = 0;
        self.items.clear();
        self.items.extend_from_slice(bodies);
        self.items.sort_by_key(|body| bucket_of(body.at));
        self.start.clear();
        self.start.resize(BUCKETS * BUCKETS + 1, 0);
        for body in &self.items {
            self.max_bound = self.max_bound.max(body.bound.raw.unsigned_abs());
            self.start[bucket_of(body.at) + 1] += 1;
        }
        for b in 1..self.start.len() {
            self.start[b] += self.start[b - 1];
        }
    }

    /// Whether a stationary body stood on `at` when the index was laid.
    pub fn stands_still(&self, at: Vec2, _radius: Fixed) -> bool {
        let mut found = false;
        self.near(at, Fixed::ZERO, |body| {
            found |= (body.fixed || body.stationary) && body.at == at;
        });
        found
    }

    /// Every body that stood within a reach of a spot when the index was
    /// laid, plus [`rules::BODY_INDEX_SLACK`] for what has moved since.
    pub fn near(&self, at: Vec2, reach: Fixed, mut each: impl FnMut(&Body)) {
        let pad = reach + rules::units(rules::BODY_INDEX_SLACK);
        self.visit_buckets(at, i64::from(pad.raw), |body| {
            if body.at.within(at, pad + body.radius) {
                each(body);
            }
        });
    }

    /// Broad phase for exact spell reach. The world checks current geometry afterwards.
    pub(super) fn near_area(&self, at: Vec2, reach: Fixed, each: impl FnMut(&Body)) {
        let pad = i64::from(reach.raw).abs() + i64::from(self.max_bound);
        self.visit_buckets(at, pad, each);
    }

    fn visit_buckets(&self, at: Vec2, pad: i64, mut each: impl FnMut(&Body)) {
        if self.items.is_empty() {
            return;
        }
        let corner = |delta| Vec2 {
            x: offset_for_bucket(at.x, delta),
            y: offset_for_bucket(at.y, delta),
        };
        let (bx0, by0) = bucket_coords(corner(-pad));
        let (bx1, by1) = bucket_coords(corner(pad));
        for by in by0..=by1 {
            for bx in bx0..=bx1 {
                let b = by * BUCKETS + bx;
                let (from, to) = (self.start[b] as usize, self.start[b + 1] as usize);
                for body in &self.items[from..to] {
                    each(body);
                }
            }
        }
    }
}

fn offset_for_bucket(at: Fixed, delta: i64) -> Fixed {
    Fixed {
        raw: (i64::from(at.raw) + delta).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    }
}

/// The bucket a position falls in, row-major.
pub(crate) fn bucket_of(at: Vec2) -> usize {
    let (bx, by) = bucket_coords(at);
    by * BUCKETS + bx
}

/// The bucket coordinates of a position, clamped to the map.
pub(crate) fn bucket_coords(at: Vec2) -> (usize, usize) {
    let last = BUCKETS as i32 - 1;
    let bx = (at.x.to_int() / rules::BUCKET_SIZE).clamp(0, last);
    let by = (at.y.to_int() / rules::BUCKET_SIZE).clamp(0, last);
    (bx as usize, by as usize)
}

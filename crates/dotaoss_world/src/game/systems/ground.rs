//! Walking with other bodies in the way: who stands where, whether a step
//! runs into anybody, and easing apart what overlaps.

use dotaoss_core::{clamp_to_map, isqrt64, kind_def, rules};
use dotaoss_proto::{Fixed, UnitKind, Vec2};

use crate::game::{Body, Entity, World};

use crate::profile::Phase;

impl World {
    /// Lays the body index out from where everything with a hull stands.
    pub fn lay_bodies(&mut self) {
        let _profile = self.scope(Phase::BodyIndex);
        let mut extras = std::mem::take(&mut self.bodies.area_extras);
        extras.clear();
        self.gather_bodies(Some(&mut extras));
        self.bodies.lay(&self.body_scratch);
        self.bodies.area_extras = extras;
        self.transform.clear_changes();
        self.hull.clear_changes();
    }

    /// Every entity with a hull as a body where it stands now, in entity
    /// order, in the reused body buffer, but what is walked through
    /// ([`World::walked_through`]: a Shrine of Wisdom).
    fn gather_bodies(&mut self, mut area_extras: Option<&mut Vec<Entity>>) {
        self.body_scratch.clear();
        for entity in self.entities.iter() {
            let Some(at) = self.transform.get(entity) else {
                continue;
            };
            let stats = self.stats.get(entity);
            let banished = stats.is_some_and(|stats| stats.out_of_world);
            let Some(hull) = self.hull.get(entity).filter(|_| {
                !self.walked_through(entity)
                    && (!banished || stats.is_some_and(|stats| stats.banished_hull))
                    && self.health.get(entity).is_none_or(|h| h.hp > Fixed::ZERO)
            }) else {
                if let Some(extras) = &mut area_extras {
                    extras.push(entity);
                }
                continue;
            };
            let fixed = banished || stats.is_none_or(|stats| stats.move_speed == Fixed::ZERO);
            let kind = self.kind.get(entity).copied();
            let is_hero = kind == Some(UnitKind::Hero);
            let is_creep = kind.is_some_and(|k| kind_def(k).creep);
            let body = Body {
                entity,
                at: at.pos,
                radius: hull.collision,
                bound: hull.bound,
                is_hero,
                is_creep,
                fixed,
                stationary: !fixed && !self.walking(entity),
            };
            self.body_scratch.push(body);
        }
    }

    /// Pairwise separation distance between `mover` and indexed `body`.
    ///
    /// Uses bound-radius sum for Hero–Creep pairs (`40u` melee/flagbearer/siege,
    /// `32u` ranged, `48u` neutral) and collision-radius sum for all other pairs.
    #[inline]
    pub(crate) fn pair_separation(&self, mover: Entity, body: &Body) -> Fixed {
        if body.radius == Fixed::ZERO || self.owns_power_cog(mover, body.entity) {
            return Fixed::ZERO;
        }
        let Some(hull) = self.hull.get(mover) else {
            return body.radius;
        };
        if hull.collision == Fixed::ZERO {
            return Fixed::ZERO;
        }
        let kind = self.kind.get(mover).copied();
        let is_hero = kind == Some(UnitKind::Hero);
        let is_creep = kind.is_some_and(|k| kind_def(k).creep);
        if (is_hero && body.is_creep) || (is_creep && body.is_hero) {
            hull.bound + body.bound
        } else {
            hull.collision + body.radius
        }
    }

    /// The body a step from one spot to another would walk into, the
    /// nearest to where the step begins when there are several.
    ///
    /// Only a step that ends inside a hull and nearer its centre counts; a
    /// step out of an overlap does not.
    pub fn body_in_the_way(&self, mover: Entity, from: Vec2, next: Vec2) -> Option<Entity> {
        let hull = self.hull.get(mover)?;
        let mine = hull.collision.max(hull.bound);
        let mut best: Option<(i64, Entity)> = None;
        self.bodies.near(next, mine, |body| {
            if body.entity == mover {
                return;
            }
            let Some(at) = self.pos(body.entity) else {
                return;
            };
            let least = self.pair_separation(mover, body).squared_raw();
            let ahead = next.distance_squared(at);
            if ahead >= least || ahead >= from.distance_squared(at) {
                return;
            }
            let near = from.distance_squared(at);
            if best.is_none_or(|(had, _)| near < had) {
                best = Some((near, body.entity));
            }
        });
        best.map(|(_, body)| body)
    }

    /// Whether no body may ease `entity` apart this tick: it is phased, or a forced motion moved it
    /// and has the last word on where it stands.
    fn held_where_it_is(&self, entity: Entity) -> bool {
        self.phased(entity)
            || self.forced_steps.binary_search(&entity).is_ok()
            || self.is_pulverized(entity)
    }

    pub fn phased(&self, entity: Entity) -> bool {
        self.stats.get(entity).is_some_and(|stats| stats.phased)
            || self
                .motion_states(entity)
                .union(self.cast_windup_states(entity))
                .contains(dotaoss_core::State::PHASED)
            || self.landing_hold.binary_search(&entity).is_ok()
    }

    /// Eases apart every pair of bodies whose hulls overlap.
    ///
    /// A body moves at most [`rules::SEPARATION_STEP`] in a tick and never
    /// from open ground onto closed. A body with no move speed never moves:
    /// the whole correction falls on whatever overlaps it.
    pub fn push_apart(&mut self) {
        let _profile = self.scope(Phase::Separation);
        self.gather_bodies(None);
        self.push_gathered_bodies();
    }

    /// Separates the body roster laid this tick by [`World::walk_bodies`].
    /// Walking must leave the entity set and its hulls unchanged.
    pub(crate) fn push_apart_after_walk(&mut self) {
        let _profile = self.scope(Phase::Separation);
        debug_assert_eq!(self.body_scratch.len(), self.bodies.body_count());
        let transform = &self.transform;
        self.body_scratch.retain_mut(|body| {
            let at = transform.get(body.entity);
            debug_assert!(at.is_some(), "walking retains the body");
            let Some(at) = at else {
                return false;
            };
            body.at = at.pos;
            true
        });
        self.push_gathered_bodies();
    }

    fn push_gathered_bodies(&mut self) {
        let bodies = std::mem::take(&mut self.body_scratch);
        let mut push = std::mem::take(&mut self.separation_scratch);
        let cap = i64::from(rules::units(rules::SEPARATION_STEP).raw);
        self.overlaps(&bodies, cap, &mut push);
        for (index, body) in bodies.iter().enumerate() {
            let (mut dx, mut dy) = push[index];
            if body.fixed || (dx == 0 && dy == 0) {
                continue;
            }
            let len = isqrt64(dx * dx + dy * dy);
            if len > cap {
                dx = dx * cap / len;
                dy = dy * cap / len;
            }
            let next = clamp_to_map(Vec2 {
                x: Fixed {
                    raw: body.at.x.raw.saturating_add(dx as i32),
                },
                y: Fixed {
                    raw: body.at.y.raw.saturating_add(dy as i32),
                },
            });
            if !self.clearance.walkable(next) && self.clearance.walkable(body.at) {
                continue;
            }
            if !self.pathing_flight(body.entity)
                && !self
                    .walking_obstacles(body.entity, &[])
                    .map_clear(body.at, next, body.radius)
            {
                continue;
            }
            if let Some(transform) = self.transform.get_mut(body.entity) {
                transform.step_to(next);
            }
        }
        self.body_scratch = bodies;
        self.separation_scratch = push;
    }

    /// How far each body is pushed out of the bodies it overlaps, each push
    /// at most a cap: a fixed body takes none of it, two that walk share
    /// it, and two on one spot part along the x axis, the earlier entity
    /// westward. A phased body neither pushes nor is pushed.
    fn overlaps(&self, bodies: &[Body], cap: i64, push: &mut Vec<(i64, i64)>) {
        push.clear();
        push.resize(bodies.len(), (0, 0));
        for (offset, one) in push.iter_mut().zip(bodies) {
            if one.fixed
                || one.radius == Fixed::ZERO
                || self.held_where_it_is(one.entity)
                || self.is_cart_passenger(one.entity)
            {
                continue;
            }
            let reach = one.radius.max(one.bound);
            self.bodies.near(one.at, reach, |other| {
                if other.entity == one.entity
                    || self.held_where_it_is(other.entity)
                    || self.is_cart_passenger(other.entity)
                    || self.owns_power_cog(one.entity, other.entity)
                {
                    return;
                }
                let Some(there) = self.pos(other.entity) else {
                    return;
                };
                let dx = i64::from(there.x.raw) - i64::from(one.at.x.raw);
                let dy = i64::from(there.y.raw) - i64::from(one.at.y.raw);
                let least = i64::from(one.separation_distance(other).raw);
                let apart = dx * dx + dy * dy;
                if apart >= least * least {
                    return;
                }
                let far = isqrt64(apart);
                let (ux, uy, len) = if far == 0 {
                    (if one.entity < other.entity { 1 } else { -1 }, 0, 1)
                } else {
                    (dx, dy, far)
                };
                let gap = least - far;
                let mine = if other.fixed { gap } else { gap / 2 };
                offset.0 -= ux * mine.min(cap) / len;
                offset.1 -= uy * mine.min(cap) / len;
            });
        }
    }
}

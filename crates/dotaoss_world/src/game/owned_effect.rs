//! Bounded movers, periodic zones and delayed hits attached to world entities.

use std::collections::VecDeque;

use dotaoss_core::{facing_towards, move_towards, per_tick, point_ahead, segment_distance_squared};
use dotaoss_proto::{Angle, Fixed, Team, Vec2};

use super::owned_effect_records::OwnedEffectRecords;
use crate::engine::{Fnv, OwnerBoundedVec, Specimen, StateHash, TeardownPolicy, TeardownReason};
use crate::game::{AreaQuery, Entity, Hit, Transform, World};

pub(super) const MAX_CONTACTS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub enum OwnedMoverKind {
    #[state_hash(tag = 0)]
    Linear,
    #[state_hash(tag = 1)]
    Curved { turn_per_tick: i16 },
    #[state_hash(tag = 2)]
    Homing { target: Entity },
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct OwnedMover {
    pub entity: Entity,
    pub pos: Vec2,
    pub dir: Angle,
    /// World units per second.
    pub speed: Fixed,
    pub distance_left: Fixed,
    /// Contact radius from the swept line.
    pub width: Fixed,
    pub hit: Vec<Entity>,
    pub kind: OwnedMoverKind,
    /// Template for a blow on each new contact. The runtime supplies the target.
    pub on_hit: Option<Hit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct OwnedZone {
    pub entity: Entity,
    pub center: Vec2,
    pub radius: Fixed,
    /// A pulse reaches targets whose hull overlaps the ring. Zero makes a disk.
    pub inner_radius: Fixed,
    pub remaining_ticks: u32,
    pub interval_ticks: u32,
    pub next_tick_in: u32,
    pub vision_radius: i32,
    /// Template for a blow on each enemy reached by a pulse.
    pub pulse: Option<Hit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct OwnedLifetime {
    pub entity: Entity,
    pub fires_at: u32,
    pub on_fire: Option<Hit>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnedEffect {
    Mover(OwnedMover),
    Zone(OwnedZone),
    Lifetime(OwnedLifetime),
}

impl OwnedEffect {
    fn entity(&self) -> Entity {
        match self {
            Self::Mover(mover) => mover.entity,
            Self::Zone(zone) => zone.entity,
            Self::Lifetime(lifetime) => lifetime.entity,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct OwnedEffectRuntime {
    pub(super) records: OwnedEffectRecords,
    movers: OwnerBoundedVec<OwnedMover, 16, 128>,
    zones: OwnerBoundedVec<OwnedZone, 16, 128>,
    lifetimes: OwnerBoundedVec<OwnedLifetime, 16, 128>,
}

impl StateHash for OwnedEffectRuntime {
    fn state_hash(&self, fnv: &mut Fnv) {
        let Self {
            movers,
            zones,
            lifetimes,
            ..
        } = self;
        if !self.entities_are_idle() {
            fnv.u8(0xff);
            movers.state_hash(fnv);
            zones.state_hash(fnv);
            lifetimes.state_hash(fnv);
        }
        if !self.records.is_idle() {
            fnv.u8(0xfe);
            self.records.state_hash(fnv);
        }
    }
}

impl OwnedMover {
    /// The unit it hangs on: whom it chases.
    fn anchor(&self) -> Option<Entity> {
        match self.kind {
            OwnedMoverKind::Homing { target } => Some(target),
            OwnedMoverKind::Linear | OwnedMoverKind::Curved { .. } => None,
        }
    }
}

impl OwnedEffectRuntime {
    pub fn is_idle(&self) -> bool {
        self.entities_are_idle() && self.records.is_idle()
    }

    fn entities_are_idle(&self) -> bool {
        let Self {
            movers,
            zones,
            lifetimes,
            ..
        } = self;
        movers.is_idle() && zones.is_idle() && lifetimes.is_idle()
    }

    fn parent_of(&self, entity: Entity) -> Option<Entity> {
        self.movers
            .iter()
            .map(|entry| (entry.data.entity, entry.owner))
            .chain(
                self.zones
                    .iter()
                    .map(|entry| (entry.data.entity, entry.owner)),
            )
            .chain(
                self.lifetimes
                    .iter()
                    .map(|entry| (entry.data.entity, entry.owner)),
            )
            .find_map(|(child, parent)| (child == entity).then_some(parent))
    }

    fn remove_link(&mut self, entity: Entity) {
        self.movers
            .extract_if(|_, data| data.entity == entity, drop);
        self.zones.extract_if(|_, data| data.entity == entity, drop);
        self.lifetimes
            .extract_if(|_, data| data.entity == entity, drop);
    }

    fn take_children(&mut self, owner: Entity, reason: TeardownReason, children: &mut Vec<Entity>) {
        self.movers
            .teardown_owner(owner, reason, |entry| children.push(entry.data.entity));
        self.zones
            .teardown_owner(owner, reason, |entry| children.push(entry.data.entity));
        self.lifetimes
            .teardown_owner(owner, reason, |entry| children.push(entry.data.entity));
    }
}

impl World {
    /// Registers a live entity under a live owner. The team must match a teamed owner.
    /// Returns false when the eviction policy finds only protected entries.
    /// The caller keeps the live, unlinked entity in that case.
    #[must_use]
    pub fn register_owned_effect(
        &mut self,
        owner: Entity,
        team: Team,
        policy: TeardownPolicy,
        effect: OwnedEffect,
    ) -> bool {
        let entity = effect.entity();
        assert!(self.entities.contains(owner), "effect owner must be live");
        assert!(self.entities.contains(entity), "effect entity must be live");
        if let Some(owner_team) = self.team.get(owner) {
            assert_eq!(team, *owner_team, "effect team must match its owner");
        }
        let runtime = &mut self.owned_effects;
        assert!(
            runtime.parent_of(entity).is_none(),
            "effect entity is already owned"
        );
        assert_ne!(owner, entity, "effect ownership must be acyclic");
        let mut ancestors = Vec::new();
        let mut ancestor = runtime.parent_of(owner);
        while let Some(parent) = ancestor {
            assert_ne!(parent, entity, "effect ownership must be acyclic");
            ancestors.push(parent);
            ancestor = runtime.parent_of(parent);
        }
        let protected = |entity| entity == owner || ancestors.contains(&entity);
        let evicted = match effect {
            OwnedEffect::Mover(mover) => {
                assert!(mover.hit.len() <= MAX_CONTACTS, "too many mover contacts");
                runtime
                    .movers
                    .push_owned_excluding(owner, team, policy, mover, |mover| {
                        protected(mover.entity)
                    })
                    .map(|entry| entry.map(|entry| entry.data.entity))
            }
            OwnedEffect::Zone(zone) => runtime
                .zones
                .push_owned_excluding(owner, team, policy, zone, |zone| protected(zone.entity))
                .map(|entry| entry.map(|entry| entry.data.entity)),
            OwnedEffect::Lifetime(lifetime) => runtime
                .lifetimes
                .push_owned_excluding(owner, team, policy, lifetime, |timer| {
                    protected(timer.entity)
                })
                .map(|entry| entry.map(|entry| entry.data.entity)),
        };
        let Ok(evicted) = evicted else {
            return false;
        };
        if let Some(entity) = evicted {
            self.despawn(entity);
        }
        true
    }

    #[inline(never)]
    pub fn teardown_owned_effects(&mut self, entity: Entity, reason: TeardownReason) {
        if matches!(reason, TeardownReason::Reset | TeardownReason::Despawn) {
            let arrows = self
                .owned_effects
                .records
                .powershot_arrows
                .extract(|arrow| arrow.caster == entity);
            for arrow in arrows {
                self.end_powershot_flight(&arrow);
            }
            let shots = self
                .owned_effects
                .records
                .nethertoxin_shots
                .extract(|shot| shot.pool.owner == entity);
            for shot in shots {
                self.end_nethertoxin_flight(&shot, dotaoss_proto::FlightEnd::Expired);
            }
        }
        self.owned_effects.records.teardown(entity, reason);
        if self.owned_effects.entities_are_idle() {
            return;
        }
        if reason == TeardownReason::Despawn {
            self.owned_effects.remove_link(entity);
        }
        let mut children = Vec::new();
        self.owned_effects
            .take_children(entity, reason, &mut children);
        self.despawn_with_descendants(children);
    }

    /// Ends what hangs on a unit that fell, where its policy says so.
    pub(super) fn end_effects_anchored_on(&mut self, fallen: Entity) {
        if self.owned_effects.movers.is_idle() {
            return;
        }
        let mut ended = Vec::new();
        self.owned_effects
            .movers
            .teardown_anchor(fallen, OwnedMover::anchor, |entry| {
                ended.push(entry.data.entity);
            });
        self.despawn_with_descendants(ended);
    }

    fn despawn_with_descendants(&mut self, mut children: Vec<Entity>) {
        // Unlink descendants before despawning so a chain never nests World::despawn calls.
        let mut index = 0;
        while let Some(&child) = children.get(index) {
            self.owned_effects
                .take_children(child, TeardownReason::Despawn, &mut children);
            index += 1;
        }
        for child in children {
            self.despawn(child);
        }
    }

    /// Movers, zones, then timers, each in insertion order. Queue their hits before
    /// processing expiry, so despawn cannot invalidate the iteration.
    pub fn tick_owned_effects(&mut self) {
        if self.owned_effects.entities_are_idle() {
            return;
        }
        let mut movers = std::mem::take(&mut self.owned_effects.movers);
        let mut zones = std::mem::take(&mut self.owned_effects.zones);
        let mut lifetimes = std::mem::take(&mut self.owned_effects.lifetimes);
        let mut expired = Vec::new();
        movers.extract_if(
            |entry, data| {
                !self.entities.contains(entry.owner)
                    || !self.entities.contains(data.entity)
                    || data.advance(self, entry.team)
            },
            |entry| expired.push(entry.data.entity),
        );
        zones.extract_if(
            |entry, data| {
                !self.entities.contains(entry.owner)
                    || !self.entities.contains(data.entity)
                    || data.advance(self, entry.team)
            },
            |entry| expired.push(entry.data.entity),
        );
        lifetimes.extract_if(
            |entry, timer| {
                if !self.entities.contains(entry.owner) || !self.entities.contains(timer.entity) {
                    return true;
                }
                if self.tick < timer.fires_at {
                    return false;
                }
                self.hits.extend(timer.on_fire);
                true
            },
            |entry| expired.push(entry.data.entity),
        );
        self.owned_effects.movers = movers;
        self.owned_effects.zones = zones;
        self.owned_effects.lifetimes = lifetimes;
        for entity in expired {
            self.despawn(entity);
        }
    }

    pub(super) fn owned_zone_sights(&self) -> impl Iterator<Item = (Team, Vec2, i32, bool)> + '_ {
        self.owned_effects.zones.iter().filter_map(|entry| {
            let zone = &entry.data;
            (zone.vision_radius > 0 && zone.remaining_ticks > 0).then_some((
                entry.team,
                zone.center,
                zone.vision_radius,
                false,
            ))
        })
    }
}

impl OwnedMover {
    /// Advances one step, then reports whether the mover is finished.
    fn advance(&mut self, world: &mut World, team: Team) -> bool {
        let distance = per_tick(self.speed).min(self.distance_left);
        if distance <= Fixed::ZERO {
            return true;
        }
        let from = self.pos;
        let mut arrived = false;
        self.pos = match self.kind {
            OwnedMoverKind::Linear => point_ahead(from, self.dir, distance),
            OwnedMoverKind::Curved { turn_per_tick } => {
                self.dir.brads = self.dir.brads.wrapping_add_signed(turn_per_tick);
                point_ahead(from, self.dir, distance)
            }
            OwnedMoverKind::Homing { target } => {
                let Some(to) = world
                    .entities
                    .contains(target)
                    .then(|| world.pos(target))
                    .flatten()
                else {
                    return true;
                };
                self.dir = facing_towards(from, to);
                let next = move_towards(from, to, distance);
                arrived = next == to;
                next
            }
        };
        self.distance_left -= distance;
        world.transform.insert(
            self.entity,
            Transform {
                pos: self.pos,
                facing: self.dir,
            },
        );
        self.hit_along(world, team, from, distance);
        arrived || self.distance_left == Fixed::ZERO
    }

    fn hit_along(&mut self, world: &mut World, team: Team, from: Vec2, distance: Fixed) {
        let Some(hit) = self.on_hit else {
            return;
        };
        let query = AreaQuery::enemies(
            team,
            from,
            distance + self.width,
            hit.pierces_immunity.into(),
        );
        let mut targets = Vec::new();
        world.for_each_in_area(query, |target| {
            if self.hit.len() == MAX_CONTACTS || self.hit.contains(&target) {
                return;
            }
            if let Some(at) = world.pos(target)
                && segment_distance_squared(at, from, self.pos)
                    <= (self.width
                        + world
                            .hull
                            .get(target)
                            .map_or(Fixed::ZERO, |hull| hull.bound))
                    .squared_raw()
            {
                self.hit.push(target);
                targets.push(Hit { target, ..hit });
            }
        });
        world.hits.extend(targets);
    }
}

impl OwnedZone {
    fn advance(&mut self, world: &mut World, team: Team) -> bool {
        if self.remaining_ticks == 0 {
            return true;
        }
        self.remaining_ticks -= 1;
        self.next_tick_in = self.next_tick_in.saturating_sub(1);
        if self.next_tick_in == 0 {
            self.next_tick_in = self.interval_ticks.max(1);
            if let Some(hit) = self.pulse {
                self.pulse(world, team, hit);
            }
        }
        self.remaining_ticks == 0
    }

    fn pulse(self, world: &mut World, team: Team, hit: Hit) {
        let query = AreaQuery::enemies(team, self.center, self.radius, hit.pierces_immunity.into());
        let mut hits = VecDeque::new();
        world.for_each_in_area(query, |target| {
            let hull = world
                .hull
                .get(target)
                .map_or(Fixed::ZERO, |hull| hull.bound);
            let inner_reach = (self.inner_radius - hull).max(Fixed::ZERO);
            if world
                .pos(target)
                .is_some_and(|at| at.distance_squared(self.center) >= inner_reach.squared_raw())
            {
                hits.push_back(Hit { target, ..hit });
            }
        });
        world.hits.append(&mut hits);
    }
}

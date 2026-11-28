//! Spell-radius queries over the body buckets and bodies moved since the buckets were laid.

use bota_core::{UnitTargets, kind_def};
use bota_proto::{Fixed, Team, UnitKind, Vec2};

use crate::game::{Entity, World, area_scratch::AreaTargets};

const AREA_KINDS: UnitTargets = UnitTargets::HERO
    .and(UnitTargets::BASIC)
    .and(UnitTargets::BUILDING)
    .and(UnitTargets::OTHER);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pierce {
    NoBkb,
    Bkb,
}

impl From<bool> for Pierce {
    fn from(pierces: bool) -> Self {
        if pierces { Self::Bkb } else { Self::NoBkb }
    }
}

/// A spell radius in world units, and whether the caster's AoE bonus has widened it yet, so that
/// an area query widens a radius exactly once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Radius {
    /// As the script has it: the area query widens it by the caster's AoE bonus.
    Raw(i32),
    /// Final: widened already where its script marks it `affected_by_aoe_increase`
    /// ([`World::lv_radius`], [`World::invoked_radius`]), or one it does not mark, which no AoE
    /// bonus widens. The area query takes it as is.
    Widened(i32),
}

impl From<i32> for Radius {
    fn from(radius: i32) -> Self {
        Self::Raw(radius)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sight {
    Ignore,
    Require(Team),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prefer {
    Nearest,
    HeroThenNearest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AreaQuery {
    /// Only enemies of this side are eligible.
    pub side: Team,
    pub center: Vec2,
    /// Edge reach, including any bonus from the source. Each target adds its hull bound.
    pub reach: Fixed,
    pub pierce: Pierce,
    pub sight: Sight,
    /// Restricts which normally eligible unit kinds can be picked.
    pub kinds: UnitTargets,
}

impl AreaQuery {
    pub fn enemies(side: Team, center: Vec2, reach: Fixed, pierce: Pierce) -> Self {
        Self {
            side,
            center,
            reach,
            pierce,
            sight: Sight::Ignore,
            kinds: AREA_KINDS,
        }
    }

    fn admits_kind(self, kind: UnitKind) -> bool {
        let flag = match kind {
            UnitKind::Hero => UnitTargets::HERO,
            UnitKind::Courier => UnitTargets::COURIER,
            _ if kind_def(kind).creep => UnitTargets::CREEP,
            _ if kind_def(kind).structure => UnitTargets::BUILDING,
            _ => UnitTargets::OTHER,
        };
        self.kinds.has(flag)
    }
}

impl World {
    /// Visits a snapshot of the eligible units in ascending entity slot order.
    pub fn for_each_in_area(&self, query: AreaQuery, mut each: impl FnMut(Entity)) {
        if let Some(targets) = self.area_scratch.try_take() {
            self.fill_area_targets(query, targets)
                .into_iter()
                .for_each(each);
            return;
        }
        // A caller can nest arbitrary read-only queries inside the visitor.
        for entity in self.entities.iter() {
            if self.matches_area(query, entity, self.area_bound(entity)) {
                each(entity);
            }
        }
    }

    /// Acquires a visible enemy. Equal preferences resolve in ascending entity slot order.
    pub fn acquire(&self, seeker: Entity, query: AreaQuery, prefer: Prefer) -> Option<Entity> {
        self.acquire_where(seeker, query, prefer, |_| true)
    }

    pub(super) fn acquire_where(
        &self,
        seeker: Entity,
        mut query: AreaQuery,
        prefer: Prefer,
        allowed: impl Fn(Entity) -> bool,
    ) -> Option<Entity> {
        query.sight = Sight::Require(*self.team.get(seeker)?);
        let restricted = self.is_reflection(seeker);
        let mut best = None;
        self.for_each_in_area(query, |entity| {
            if (restricted && !self.can_see_of(seeker, entity)) || !allowed(entity) {
                return;
            }
            let score = (
                prefer == Prefer::HeroThenNearest && !self.is_hero(entity),
                self.pos(entity)
                    .map_or(i64::MAX, |at| at.distance_squared(query.center)),
            );
            if best.is_none_or(|(previous, _)| score < previous) {
                best = Some((score, entity));
            }
        });
        best.map(|(_, entity)| entity)
    }

    pub(super) fn enemy_area_query(
        &self,
        caster: Entity,
        center: Vec2,
        radius: impl Into<Radius>,
        pierces_bkb: bool,
    ) -> Option<AreaQuery> {
        let reach = match radius.into() {
            Radius::Raw(raw) => self.widened_of(caster, raw),
            Radius::Widened(widened) => bota_core::rules::units(widened),
        };
        Some(AreaQuery::enemies(
            *self.team.get(caster)?,
            center,
            reach,
            pierces_bkb.into(),
        ))
    }

    /// A reusable snapshot for callers that edit the world while visiting area targets.
    pub(super) fn enemy_area_targets(
        &self,
        caster: Entity,
        center: Vec2,
        radius: impl Into<Radius>,
        pierces_bkb: bool,
    ) -> AreaTargets {
        self.enemy_area_query(caster, center, radius, pierces_bkb)
            .map_or_else(
                || self.area_scratch.take(),
                |query| self.area_targets(query),
            )
    }

    pub(super) fn area_targets_from(
        &self,
        entities: impl IntoIterator<Item = Entity>,
    ) -> AreaTargets {
        let mut targets = self.area_scratch.take();
        for entity in entities {
            targets.push(entity);
        }
        targets
    }

    pub(super) fn area_targets(&self, query: AreaQuery) -> AreaTargets {
        self.fill_area_targets(query, self.area_scratch.take())
    }

    fn area_bound(&self, entity: Entity) -> Fixed {
        self.hull.get(entity).map_or(Fixed::ZERO, |hull| hull.bound)
    }

    fn fill_area_targets(&self, query: AreaQuery, mut targets: AreaTargets) -> AreaTargets {
        let mut consider = |entity| {
            if self.matches_area(query, entity, self.area_bound(entity)) {
                targets.push_unique(entity);
            }
        };
        self.bodies
            .near_area(query.center, query.reach, |body| consider(body.entity));
        for &entity in &self.bodies.area_extras {
            consider(entity);
        }
        for slot in self
            .transform
            .changed_slots()
            .chain(self.hull.changed_slots())
        {
            if let Some(entity) = self.entities.at_slot(slot) {
                consider(entity);
            }
        }
        targets.sort_unstable();
        targets
    }

    /// These spells use the walking snapshot's candidate set and bound radii.
    pub(super) fn walking_area_targets(&self, query: AreaQuery) -> AreaTargets {
        let mut targets = self.area_scratch.take();
        self.bodies.near(query.center, query.reach, |body| {
            if self.matches_area(query, body.entity, body.bound) {
                targets.push_unique(body.entity);
            }
        });
        targets.sort_unstable();
        targets
    }

    fn matches_area(&self, query: AreaQuery, entity: Entity, bound: Fixed) -> bool {
        let reach = Fixed {
            raw: query.reach.raw.saturating_add(bound.raw),
        };
        self.pos(entity)
            .is_some_and(|at| at.within(query.center, reach))
            && self.valid_spell_hit_enemy(query.side, entity, query.pierce == Pierce::Bkb)
            && (query.kinds == AREA_KINDS
                || self
                    .kind
                    .get(entity)
                    .is_some_and(|&kind| query.admits_kind(kind)))
            && match query.sight {
                Sight::Ignore => true,
                Sight::Require(team) => self.can_see(team, entity),
            }
    }
}

//! Spell-radius queries over the body buckets and bodies moved since the buckets were laid.

use dotaoss_core::{Pierces, TargetFlags, TargetTeam, UnitTargets, ability_def, kind_def};
use dotaoss_proto::{AbilityId, Fixed, Team, UnitKind, Vec2};

use crate::game::{Entity, World, area_scratch::AreaTargets};

const AREA_KINDS: UnitTargets = UnitTargets::HERO
    .and(UnitTargets::BASIC)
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

impl Radius {
    /// Geometry its script does not mark `affected_by_aoe_increase`, such as a bot's touch or a
    /// knockback: no AoE bonus widens it.
    pub const fn fixed(radius: i32) -> Self {
        Self::Widened(radius)
    }

    /// A radius its script marks `affected_by_aoe_increase`, as written: the area query widens
    /// it by the caster's AoE bonus.
    pub const fn aoe(radius: i32) -> Self {
        Self::Raw(radius)
    }
}

/// Whose units an area query takes, as seen from its [`AreaQuery::side`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Allegiance {
    /// Those hostile to the side, as an enemy area spell strikes them.
    Enemies,
    /// The side's own, as an allied area effect lands on them.
    Allies,
    /// Anybody's.
    Both,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnitFilter(u8);

impl UnitFilter {
    pub const NONE: Self = Self(0);
    pub const EXCLUDE_ROSHAN: Self = Self(1 << 0);
    pub const EXCLUDE_ILLUSIONS: Self = Self(1 << 1);
    pub const INCLUDE_CREEP_HEROES: Self = Self(1 << 2);
    pub const EXCLUDE_BUILDINGS: Self = Self(1 << 3);
    pub const PLAYER_UNITS_ONLY: Self = Self(1 << 4);

    pub const fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn has(self, flag: Self) -> bool {
        (self.0 & flag.0) == flag.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AreaQuery {
    /// The side whose friends and foes [`AreaQuery::allegiance`] tells apart.
    pub side: Team,
    pub allegiance: Allegiance,
    pub center: Vec2,
    /// Edge reach, including any bonus from the source. Each target adds its hull bound.
    pub reach: Fixed,
    pub pierce: Pierce,
    pub sight: Sight,
    /// Restricts which normally eligible unit kinds can be picked.
    pub kinds: UnitTargets,
    /// Additional unit-classification filters applied alongside [`AreaQuery::kinds`].
    pub filter: UnitFilter,
    /// Whether invulnerable (non-banished) units are admitted.
    pub admits_invulnerable: bool,
    prefer: Option<Prefer>,
    /// Whose seeded [`World::tie_key`] orders units equally preferred, in place of their slots.
    seeker: Option<Entity>,
}

impl AreaQuery {
    pub fn enemies(side: Team, center: Vec2, reach: Fixed, pierce: Pierce) -> Self {
        Self::of(Allegiance::Enemies, side, center, reach, pierce)
    }

    pub fn allies(side: Team, center: Vec2, reach: Fixed, pierce: Pierce) -> Self {
        Self::of(Allegiance::Allies, side, center, reach, pierce)
    }

    pub fn both(side: Team, center: Vec2, reach: Fixed, pierce: Pierce) -> Self {
        Self::of(Allegiance::Both, side, center, reach, pierce)
    }

    pub const fn of(
        allegiance: Allegiance,
        side: Team,
        center: Vec2,
        reach: Fixed,
        pierce: Pierce,
    ) -> Self {
        Self {
            side,
            allegiance,
            center,
            reach,
            pierce,
            sight: Sight::Ignore,
            kinds: AREA_KINDS,
            filter: UnitFilter::NONE,
            admits_invulnerable: false,
            prefer: None,
            seeker: None,
        }
    }

    /// Takes only units of these kinds among those it takes at all.
    pub const fn of_kinds(self, kinds: UnitTargets) -> Self {
        Self { kinds, ..self }
    }

    /// Restricts or widens admission with canonical [`UnitFilter`] flags.
    pub const fn with_filter(self, filter: UnitFilter) -> Self {
        Self { filter, ..self }
    }

    pub const fn including_buildings(self) -> Self {
        self.of_kinds(self.kinds.and(UnitTargets::BUILDING))
    }

    /// Takes only units `team` sees.
    pub const fn seen_by(self, team: Team) -> Self {
        Self {
            sight: Sight::Require(team),
            ..self
        }
    }

    /// Also admits invulnerable (non-banished) units.
    pub const fn including_invulnerable(self) -> Self {
        Self {
            admits_invulnerable: true,
            ..self
        }
    }

    /// Breaks the tie between equally preferred units as `seeker` would, by the match's seed,
    /// instead of by the side whose units sit in the lower slots.
    pub const fn seeking(self, seeker: Entity) -> Self {
        Self {
            seeker: Some(seeker),
            ..self
        }
    }

    pub const fn nearest(self) -> Self {
        Self {
            prefer: Some(Prefer::Nearest),
            ..self
        }
    }

    pub const fn prefer_heroes(self) -> Self {
        Self {
            prefer: Some(Prefer::HeroThenNearest),
            ..self
        }
    }

    fn admits_kind(self, kind: UnitKind) -> bool {
        let def = kind_def(kind);
        let flag = match kind {
            UnitKind::Hero => UnitTargets::HERO,
            UnitKind::Courier => UnitTargets::COURIER,
            _ if def.creep => UnitTargets::CREEP,
            _ if def.structure => UnitTargets::BUILDING,
            _ => UnitTargets::OTHER,
        };
        def.selectable && (def.struck_by_area_spells || def.structure) && self.kinds.has(flag)
    }
}

impl World {
    /// Visits a snapshot of the eligible units in the query's order.
    pub fn for_each_in_area(&self, query: AreaQuery, mut each: impl FnMut(Entity)) {
        if let Some(targets) = self.area_scratch.try_take() {
            self.fill_area_targets(query, targets)
                .into_iter()
                .for_each(each);
            return;
        }
        // A caller can nest arbitrary read-only queries inside the visitor.
        if query.prefer.is_some() {
            self.area_targets(query).into_iter().for_each(each);
            return;
        }
        for entity in self.entities.iter() {
            if self.matches_area(query, entity, self.area_bound(entity)) {
                each(entity);
            }
        }
    }

    /// Acquires a unit the query takes that the seeker's side sees. Equal preferences resolve by
    /// the seeker's [`World::tie_key`].
    pub fn acquire(&self, seeker: Entity, query: AreaQuery, prefer: Prefer) -> Option<Entity> {
        self.acquire_where(seeker, query, prefer, |_| true)
    }

    pub fn acquire_where(
        &self,
        seeker: Entity,
        mut query: AreaQuery,
        prefer: Prefer,
        allowed: impl Fn(Entity) -> bool,
    ) -> Option<Entity> {
        query.sight = Sight::Require(*self.team.get(seeker)?);
        let restricted = self.is_reflection(seeker);
        query.prefer = Some(prefer);
        query.seeker = Some(seeker);
        self.area_targets(query)
            .into_iter()
            .find(|&entity| (!restricted || self.can_see_of(seeker, entity)) && allowed(entity))
    }

    pub fn enemy_area_query(
        &self,
        caster: Entity,
        center: Vec2,
        radius: Radius,
        pierces_bkb: bool,
    ) -> Option<AreaQuery> {
        self.area_query(
            caster,
            Allegiance::Enemies,
            center,
            radius,
            pierces_bkb.into(),
        )
    }

    /// The area `ability` may be aimed into, as its definition has it: whose units, of what
    /// kinds, and whether spell immunity and invulnerability shield them.
    pub fn ability_area(
        &self,
        caster: Entity,
        ability: AbilityId,
        center: Vec2,
        radius: Radius,
    ) -> Option<AreaQuery> {
        let def = ability_def(ability)?;
        let allegiance = match def.target_team {
            Some(TargetTeam::Enemy) => Allegiance::Enemies,
            Some(TargetTeam::Friendly) => Allegiance::Allies,
            Some(TargetTeam::Both | TargetTeam::Custom) | None => Allegiance::Both,
        };
        let pierce = Pierce::from(def.pierces != Pierces::No);
        let query = self.area_query(caster, allegiance, center, radius, pierce)?;
        let query = if def.target_types == UnitTargets::NONE {
            query
        } else {
            query.of_kinds(def.target_types)
        };
        Some(if def.target_flags.has(TargetFlags::INVULNERABLE) {
            query.including_invulnerable()
        } else {
            query
        })
    }

    pub fn resolve_radius(&self, caster: Entity, radius: Radius) -> Fixed {
        match radius {
            Radius::Raw(raw) => self.aoe_bonus(caster).widen(raw),
            Radius::Widened(widened) => dotaoss_core::rules::units(widened),
        }
    }

    /// An area of `caster`'s side, its radius widened by the caster's AoE bonus if [`Radius`]
    /// says it is still to be.
    pub fn area_query(
        &self,
        caster: Entity,
        allegiance: Allegiance,
        center: Vec2,
        radius: Radius,
        pierce: Pierce,
    ) -> Option<AreaQuery> {
        let reach = self.resolve_radius(caster, radius);
        let side = *self.team.get(caster)?;
        Some(AreaQuery::of(allegiance, side, center, reach, pierce))
    }

    /// A reusable snapshot for callers that edit the world while visiting area targets.
    pub fn enemy_area_targets(
        &self,
        caster: Entity,
        center: Vec2,
        radius: Radius,
        pierces_bkb: bool,
    ) -> AreaTargets {
        self.enemy_area_query(caster, center, radius, pierces_bkb)
            .map_or_else(
                || self.area_scratch.take(),
                |query| self.area_targets(query),
            )
    }

    pub fn area_targets_from(&self, entities: impl IntoIterator<Item = Entity>) -> AreaTargets {
        let mut targets = self.area_scratch.take();
        for entity in entities {
            targets.push(entity);
        }
        targets
    }

    pub fn area_targets(&self, query: AreaQuery) -> AreaTargets {
        self.fill_area_targets(query, self.area_scratch.take())
    }

    /// Tests the segment from the query's center to `end`, with its reach as half-width.
    pub fn area_targets_along(&self, query: AreaQuery, end: Vec2) -> AreaTargets {
        let from = query.center;
        let center = Vec2 {
            x: Fixed {
                raw: from.x.raw / 2 + end.x.raw / 2,
            },
            y: Fixed {
                raw: from.y.raw / 2 + end.y.raw / 2,
            },
        };
        let half = dotaoss_core::isqrt64(from.distance_squared(end)) / 2;
        let reach = Fixed {
            raw: query
                .reach
                .raw
                .saturating_add(half as i32)
                .saturating_add(2),
        };
        let mut targets = self.area_targets(AreaQuery {
            center,
            reach,
            ..query
        });
        targets.retain(|&unit| {
            let edge = query.reach + self.area_bound(unit);
            self.pos(unit).is_some_and(|at| {
                dotaoss_core::segment_distance_squared(at, from, end) <= edge.squared_raw()
            })
        });
        targets
    }

    /// Whether the area holds any unit it takes: what [`World::area_targets`] would find, with
    /// no snapshot taken and nothing more checked once one is found.
    pub fn any_in_area(&self, query: AreaQuery) -> bool {
        let mut found = false;
        self.for_each_area_candidate(query.center, query.reach, |entity| {
            found = found || self.matches_area(query, entity, self.area_bound(entity));
        });
        found
    }

    /// Every entity standing within `reach` of `center` edge to edge now, living or not, in
    /// ascending slot order: the broad phase of [`World::area_targets`] for callers whose
    /// admission, or narrower geometry, no [`AreaQuery`] expresses.
    pub fn positioned_within(&self, center: Vec2, reach: Fixed) -> AreaTargets {
        let mut targets = self.area_scratch.take();
        self.for_each_area_candidate(center, reach, |entity| {
            let edge = Fixed {
                raw: reach.raw.saturating_add(self.area_bound(entity).raw),
            };
            // A dead handle has no position, so it never marks a slot seen in place of the
            // slot's present tenant.
            if self.pos(entity).is_some_and(|at| at.within(center, edge)) {
                targets.push_unique(entity);
            }
        });
        targets.sort_unstable();
        targets
    }

    fn order_area_targets(&self, query: AreaQuery, targets: &mut AreaTargets) {
        if let Some(prefer) = query.prefer {
            targets.sort_unstable_by_key(|&unit| {
                (
                    prefer == Prefer::HeroThenNearest && !self.is_hero(unit),
                    self.pos(unit)
                        .map_or(i64::MAX, |at| at.distance_squared(query.center)),
                    query
                        .seeker
                        .map_or((0, unit), |seeker| self.tie_key(seeker, unit)),
                )
            });
        } else {
            targets.sort_unstable();
        }
    }

    pub fn area_bound(&self, entity: Entity) -> Fixed {
        self.hull.get(entity).map_or(Fixed::ZERO, |hull| hull.bound)
    }

    fn fill_area_targets(&self, query: AreaQuery, mut targets: AreaTargets) -> AreaTargets {
        self.for_each_area_candidate(query.center, query.reach, |entity| {
            if self.matches_area(query, entity, self.area_bound(entity)) {
                targets.push_unique(entity);
            }
        });
        self.order_area_targets(query, &mut targets);
        targets
    }

    /// Visits, in no set order and maybe more than once, every entity that may stand within
    /// `reach` of `center` edge to edge: the bodies bucketed near it, the positioned entities
    /// left out of the buckets, and whatever moved, appeared or changed its hull since they were
    /// laid. Handles of dead entities may come up too.
    pub fn for_each_area_candidate(
        &self,
        center: Vec2,
        reach: Fixed,
        mut each: impl FnMut(Entity),
    ) {
        self.bodies
            .near_area(center, reach, |body| each(body.entity));
        for &entity in &self.bodies.area_extras {
            each(entity);
        }
        for slot in self
            .transform
            .changed_slots()
            .chain(self.hull.changed_slots())
        {
            if let Some(entity) = self.entities.at_slot(slot) {
                each(entity);
            }
        }
    }

    /// These spells use the walking snapshot's candidate set and bound radii.
    pub fn walking_area_targets(&self, query: AreaQuery) -> AreaTargets {
        let mut targets = self.area_scratch.take();
        self.bodies.near(query.center, query.reach, |body| {
            if self.matches_area(query, body.entity, body.bound) {
                targets.push_unique(body.entity);
            }
        });
        self.order_area_targets(query, &mut targets);
        targets
    }

    fn matches_area(&self, query: AreaQuery, entity: Entity, bound: Fixed) -> bool {
        let reach = Fixed {
            raw: query.reach.raw.saturating_add(bound.raw),
        };
        self.pos(entity)
            .is_some_and(|at| at.within(query.center, reach))
            && self.admits_allegiance(query, entity)
            && self
                .kind
                .get(entity)
                .is_some_and(|&kind| self.admits_kind_and_filter(query, entity, kind))
            && match query.sight {
                Sight::Ignore => true,
                Sight::Require(team) => self.target_visible_to_side(entity, team),
            }
    }

    fn admits_kind_and_filter(&self, query: AreaQuery, entity: Entity, kind: UnitKind) -> bool {
        let kind = if self.is_spirit_bear(entity) {
            UnitKind::Hero
        } else {
            kind
        };
        let filter = query.filter;
        if filter.has(UnitFilter::EXCLUDE_ROSHAN) && kind == UnitKind::Roshan {
            return false;
        }
        if filter.has(UnitFilter::EXCLUDE_ILLUSIONS) && self.wears_illusion(entity) {
            return false;
        }
        if filter.has(UnitFilter::EXCLUDE_BUILDINGS) && kind_def(kind).structure {
            return false;
        }
        if filter.has(UnitFilter::PLAYER_UNITS_ONLY) && !self.is_player_owned_unit(entity) {
            return false;
        }
        if query.admits_kind(kind) {
            return true;
        }
        filter.has(UnitFilter::INCLUDE_CREEP_HEROES)
            && query.kinds.has(UnitTargets::HERO)
            && self.is_creep_hero(entity)
    }

    fn admits_allegiance(&self, query: AreaQuery, entity: Entity) -> bool {
        let Some(&unit_side) = self.team.get(entity) else {
            return false;
        };
        let side_ok = match query.allegiance {
            Allegiance::Enemies => unit_side != query.side,
            Allegiance::Allies => unit_side == query.side,
            Allegiance::Both => true,
        };
        if !side_ok {
            return false;
        }
        let pierces = query.pierce == Pierce::Bkb;
        if !query.admits_invulnerable {
            return !self.is_spell_blocked(entity, pierces);
        }
        self.alive(entity)
            && self.stats.get(entity).is_some_and(|s| {
                !s.out_of_world
                    && (pierces
                        || !s.spell_immune
                        || self.kind.get(entity) != Some(&UnitKind::Courier))
            })
    }
}

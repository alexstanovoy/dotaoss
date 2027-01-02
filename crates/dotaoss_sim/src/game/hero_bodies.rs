//! Whose hero each body is: the one place that tells a seat's primary hero from the other bodies
//! it fields (Tempest Double, Meepo clones, the Spirit Bear, Brewlings, illusions) and from the
//! creeps its player controls.
//!
//! Three questions stay apart here because Dota answers them apart:
//! - [`World::is_primary_hero`]: the seat's own hero, the one body that dies for the scoreboard,
//!   feeds permanent kill stacks and steals, and is announced;
//! - [`World::is_non_illusion_hero`]: any hero body that is no illusion, which combat hero rules
//!   (Decay, Duel, Track, Magic Stick, ...) treat as a hero;
//! - [`World::upgrade_holder`]: the seat whose consumed Aghanim's and Moon Shard a body carries.

use dotaoss_core::{Body, HeroTest, kind_def};
use dotaoss_proto::{SlotId, UnitKind};

use crate::game::{Def, Entity, HeroBodyRole, Seat, World};

/// Which of a seat's bodies [`World::seat_bodies`] yields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BodyFilter {
    pub main: bool,
    pub doubles: bool,
    pub clones: bool,
    pub bear: bool,
    pub brewlings: bool,
    pub illusions: bool,
}

impl BodyFilter {
    /// Every hero-kind body: the main hero, Tempest Doubles, Meepo clones and illusions.
    pub const HEROES: BodyFilter = BodyFilter {
        main: true,
        doubles: true,
        clones: true,
        bear: false,
        brewlings: false,
        illusions: true,
    };

    /// The hero bodies that carry a kit of their own: the main hero, Tempest Doubles and Meepo
    /// clones, no illusion.
    pub const KIT_CARRIERS: BodyFilter = BodyFilter {
        illusions: false,
        ..BodyFilter::HEROES
    };

    fn admits(self, role: Option<HeroBodyRole>) -> bool {
        match role {
            None | Some(HeroBodyRole::MainHero) => self.main,
            Some(HeroBodyRole::TempestDouble { .. }) => self.doubles,
            Some(HeroBodyRole::MeepoClone { .. }) => self.clones,
            Some(HeroBodyRole::SpiritBear { .. }) => self.bear,
            Some(HeroBodyRole::PrimalSplitSpirit { .. }) => self.brewlings,
            Some(HeroBodyRole::Illusion { .. }) => self.illusions,
        }
    }
}

impl World {
    /// Whether `entity` is a seat's own hero: never a Tempest Double, a Meepo clone or an
    /// illusion. Permanent kill stacks, steals, the scoreboard and Wraith Delay ask this.
    pub fn is_primary_hero(&self, entity: Entity) -> bool {
        self.seats.iter().any(|seat| seat.unit == Some(entity))
    }

    /// Whether `entity` is a hero body and no illusion: the main hero, a Tempest Double, a Meepo
    /// clone, or Lone Druid's Spirit Bear. What wears Dota's `modifier_illusion` is a hero to
    /// look at alone.
    pub fn is_non_illusion_hero(&self, entity: Entity) -> bool {
        self.is_hero(entity) && !self.wears_illusion(entity)
    }

    /// Whether `entity` is Lone Druid's Spirit Bear.
    #[inline]
    pub fn is_spirit_bear(&self, entity: Entity) -> bool {
        role_is_spirit_bear(self.hero_body_role.get(entity))
    }

    /// Projects `entity` into the pure [`Body`] facts consumed by [`dotaoss_core::is_hero`].
    #[inline]
    pub fn body_of(&self, entity: Entity) -> Option<Body> {
        let raw_kind = *self.kind.get(entity)?;
        let kind = if raw_kind != UnitKind::Hero && self.is_creep_hero(entity) {
            UnitKind::CreepHero
        } else {
            raw_kind
        };
        Some(Body {
            kind,
            illusion: self.wears_illusion(entity),
            real_hero_creep: self.is_spirit_bear(entity),
        })
    }

    /// Evaluates [`dotaoss_core::is_hero`] (`Real`, `Considered`, or `Shaped`) for `entity`.
    ///
    /// Important distinction on illusions:
    /// - `matches_hero(entity, HeroTest::Considered)` **excludes** illusions (non-illusion heroes
    ///   and creep-heroes only).
    /// - [`Self::is_considered_hero`] / [`Self::is_hero_or_creep_hero`] **includes** illusions
    ///   (and `TargetDummy`, via [`Self::is_hero`]).
    ///
    /// Never swap `is_considered_hero` for `matches_hero(..., HeroTest::Considered)` without
    /// verifying illusion behavior for that rule.
    #[inline]
    pub fn matches_hero(&self, entity: Entity, test: HeroTest) -> bool {
        self.body_of(entity)
            .is_some_and(|body| dotaoss_core::is_hero(body, test))
    }

    /// Dota's `IsRealHero`: non-illusion hero bodies plus Lone Druid's Spirit Bear.
    #[inline]
    pub fn is_real_hero(&self, entity: Entity) -> bool {
        self.matches_hero(entity, HeroTest::Real)
    }

    /// Hero bodies (**including** illusions and `TargetDummy`, via [`Self::is_hero`]) plus
    /// creep-heroes. Unlike [`HeroTest::Considered`], this returns `true` for illusions.
    #[inline]
    pub fn is_hero_or_creep_hero(&self, entity: Entity) -> bool {
        self.is_hero(entity) || self.is_creep_hero(entity)
    }

    /// Legacy alias for [`Self::is_hero_or_creep_hero`]: **includes** illusions (unlike
    /// [`HeroTest::Considered`], which excludes illusions). Check illusion semantics before
    /// migrating a caller to `matches_hero(entity, HeroTest::Considered)`.
    #[inline]
    pub fn is_considered_hero(&self, entity: Entity) -> bool {
        self.is_hero_or_creep_hero(entity)
    }

    /// Whether `entity` is a living combat unit that is not a structure, fixed ward/banner, or
    /// courier (includes heroes, creeps, Roshan, and Tormentor).
    #[inline]
    pub fn is_combat_unit_non_building(&self, entity: Entity) -> bool {
        self.alive(entity)
            && self.kind.get(entity).is_some_and(|&kind| {
                let def = kind_def(kind);
                !def.structure && !def.fixed && kind != UnitKind::Courier
            })
    }

    /// The unit kind used when checking ability target filters: Lone Druid's Spirit Bear is
    /// treated as a hero for targeting (Patch 7.41+), so hero-only spells like Disruption can
    /// target it despite `NOT_CREEP_HERO`.
    #[inline]
    pub fn effective_target_kind(&self, entity: Entity) -> Option<UnitKind> {
        if self.is_spirit_bear(entity) {
            Some(UnitKind::Hero)
        } else {
            self.kind.get(entity).copied()
        }
    }

    /// Whether `entity` is controlled by a player seat (hero, illusion, Spirit Bear, Tempest
    /// Double, Meepo clone, player summons, dominated/persuaded creeps).
    #[inline]
    pub fn is_player_owned_unit(&self, entity: Entity) -> bool {
        self.owner.contains(entity)
    }

    /// Whether `entity` carries the `IsAncient` unit flag (Ancient neutrals, Roshan, Couriers).
    #[inline]
    pub fn is_ancient(&self, entity: Entity) -> bool {
        self.def.get(entity).is_some_and(|Def(def, _)| def.ancient)
    }

    /// Whether `entity` carries the `IsSummoned` unit flag (summoned creeps that take summon bonus
    /// damage, excluding the Spirit Bear).
    #[inline]
    pub fn is_summoned(&self, entity: Entity) -> bool {
        self.def
            .get(entity)
            .is_some_and(|Def(def, _)| def.is_summoned)
    }

    pub fn is_ancient_or_creep_hero(&self, entity: Entity) -> bool {
        self.is_ancient(entity) || self.is_creep_hero(entity)
    }

    /// Whether `entity` is a hero/basic unit struck by area spells (not a building, ward, banner,
    /// or courier).
    #[inline]
    pub fn struck_by_area_spells(&self, entity: Entity) -> bool {
        self.kind
            .get(entity)
            .is_some_and(|&kind| kind_def(kind).struck_by_area_spells)
    }

    /// The seat whose consumed upgrades `body` carries: its own for the main hero, its main's for
    /// a Tempest Double or a Meepo clone, and its caster's for a Scepter Vengeance illusion.
    pub fn upgrade_holder(&self, body: Entity) -> Option<SlotId> {
        if let Some(seat) = body_upgrade_seat(&self.seats, self.hero_body_role.get(body), body) {
            return Some(seat.slot);
        }
        let owner = self.illusion.get(body)?.owner();
        if !self.is_vengeance_illusion(body) {
            return None;
        }
        body_upgrade_seat(&self.seats, None, owner).map(|seat| seat.slot)
    }

    /// The bodies `seat` fields that `filter` admits, in entity order: its main hero, Tempest
    /// Doubles, Meepo clones, Spirit Bear, Brewlings and the illusions it controls.
    /// This can include a dead `seat.unit`. Check liveness when needed.
    pub fn seat_bodies(&self, seat: SlotId, filter: BodyFilter) -> Vec<Entity> {
        let mut bodies = Vec::new();
        self.push_seat_bodies(
            seat,
            self.seat(seat).and_then(|s| s.unit),
            filter,
            &mut bodies,
        );
        bodies
    }

    fn push_seat_bodies(
        &self,
        seat: SlotId,
        main: Option<Entity>,
        filter: BodyFilter,
        out: &mut Vec<Entity>,
    ) {
        let start = out.len();
        if filter.main
            && let Some(main) = main
        {
            out.push(main);
        }
        if !self.hero_body_role.is_empty() {
            for (body, role) in self.hero_body_role.iter() {
                if Some(body) != main
                    && !matches!(role, HeroBodyRole::MainHero | HeroBodyRole::Illusion { .. })
                    && filter.admits(Some(*role))
                    && self.owner_seat_of(body) == Some(seat)
                {
                    out.push(body);
                }
            }
        }
        if filter.illusions {
            for (body, illusion) in self.illusion.iter() {
                if self.owner_seat_of(illusion.owner()) == Some(seat) {
                    out.push(body);
                }
            }
        }
        if out.len() - start > 1 {
            let slice = &mut out[start..];
            slice.sort_unstable_by_key(|body| body.index().0);
            let mut write = 1;
            for read in 1..slice.len() {
                if slice[read] != slice[write - 1] {
                    slice[write] = slice[read];
                    write += 1;
                }
            }
            out.truncate(start + write);
        }
    }

    /// Visits the bodies `seat` fields that `filter` admits in entity order without allocating
    /// in the common case (up to 32 bodies per seat).
    pub fn visit_seat_bodies(
        &self,
        seat: SlotId,
        main: Option<Entity>,
        filter: BodyFilter,
        mut visit: impl FnMut(Entity) -> core::ops::ControlFlow<()>,
    ) -> core::ops::ControlFlow<()> {
        let mut stack: [Option<Entity>; 32] = [None; 32];
        let mut len = 0usize;
        let mut spill: Vec<Entity> = Vec::new();
        let mut push = |body: Entity| {
            if !spill.is_empty() {
                spill.push(body);
            } else if len < stack.len() {
                stack[len] = Some(body);
                len += 1;
            } else {
                spill.reserve(stack.len() * 2);
                spill.extend(stack.into_iter().flatten());
                spill.push(body);
            }
        };
        if filter.main
            && let Some(main) = main
        {
            push(main);
        }
        if !self.hero_body_role.is_empty() {
            for (body, role) in self.hero_body_role.iter() {
                if Some(body) != main
                    && !matches!(role, HeroBodyRole::MainHero | HeroBodyRole::Illusion { .. })
                    && filter.admits(Some(*role))
                    && self.owner_seat_of(body) == Some(seat)
                {
                    push(body);
                }
            }
        }
        if filter.illusions {
            for (body, illusion) in self.illusion.iter() {
                if self.owner_seat_of(illusion.owner()) == Some(seat) {
                    push(body);
                }
            }
        }
        if !spill.is_empty() {
            spill.sort_unstable_by_key(|body| body.index().0);
            spill.dedup();
            for body in spill {
                visit(body)?;
            }
            return core::ops::ControlFlow::Continue(());
        }
        let slice = &mut stack[..len];
        if slice.len() > 1 {
            slice.sort_unstable_by_key(|body| body.map_or(u32::MAX, |e| e.index().0));
            let mut write = 1;
            for read in 1..slice.len() {
                if slice[read] != slice[write - 1] {
                    slice[write] = slice[read];
                    write += 1;
                }
            }
            len = write;
        }
        for body in stack[..len].iter().flatten().copied() {
            visit(body)?;
        }
        core::ops::ControlFlow::Continue(())
    }

    /// Visits every body `seat` fields that `filter` admits in entity order without allocating
    /// in the common case (up to 32 bodies per seat).
    pub fn for_each_seat_body(
        &self,
        seat: SlotId,
        main: Option<Entity>,
        filter: BodyFilter,
        mut visit: impl FnMut(Entity),
    ) {
        let _flow = self.visit_seat_bodies(seat, main, filter, |body| {
            visit(body);
            core::ops::ControlFlow::Continue(())
        });
        debug_assert!(_flow.is_continue());
    }

    /// Visits every seat's kit-carrying hero bodies ([`BodyFilter::KIT_CARRIERS`]), seat by seat,
    /// without heap allocations.
    pub fn for_each_kit_carrying_hero(&self, mut visit: impl FnMut(Entity)) {
        for seat in &self.seats {
            self.for_each_seat_body(seat.slot, seat.unit, BodyFilter::KIT_CARRIERS, &mut visit);
        }
    }

    /// Returns whether any seat's kit-carrying hero body satisfies `predicate`, without allocating.
    pub fn any_kit_carrying_hero(&self, mut predicate: impl FnMut(Entity) -> bool) -> bool {
        for seat in &self.seats {
            let flow =
                self.visit_seat_bodies(seat.slot, seat.unit, BodyFilter::KIT_CARRIERS, |hero| {
                    if predicate(hero) {
                        core::ops::ControlFlow::Break(())
                    } else {
                        core::ops::ControlFlow::Continue(())
                    }
                });
            if flow.is_break() {
                return true;
            }
        }
        false
    }

    /// Every seat's kit-carrying hero bodies ([`BodyFilter::KIT_CARRIERS`]), seat by seat: what
    /// a passive any hero body may carry (a drafted one too) is looked for on.
    pub fn kit_carrying_heroes(&self) -> Vec<Entity> {
        let mut out = Vec::with_capacity(self.seats.len());
        self.kit_carrying_heroes_into(&mut out);
        out
    }

    /// Appends every seat's kit-carrying hero bodies into `out` in seat order without per-seat
    /// heap allocations.
    pub fn kit_carrying_heroes_into(&self, out: &mut Vec<Entity>) {
        out.clear();
        for seat in &self.seats {
            self.push_seat_bodies(seat.slot, seat.unit, BodyFilter::KIT_CARRIERS, out);
        }
    }

    /// The living creeps `seat`'s player controls: persuaded ones oldest first, then the
    /// dominated creeps and the creep summons it owns, in entity order. No hero body, courier,
    /// ward or building is among them.
    pub fn controlled_units(&self, seat: SlotId) -> Vec<Entity> {
        let mut units: Vec<Entity> = self.persuaded_by(seat).collect();
        let owned = self.entities.iter().filter(|&unit| {
            self.owner.get(unit) == Some(&seat)
                && !self.hero_body_role.contains(unit)
                && self.kind.get(unit).is_some_and(|&kind| is_creep_kind(kind))
        });
        for unit in owned {
            if !units.contains(&unit) {
                units.push(unit);
            }
        }
        units.retain(|&unit| self.alive(unit));
        units
    }

    /// Checks that the bodies which inherit a seat's upgrades see exactly its main hero's.
    pub fn debug_assert_inherited_upgrades(&self) {
        if !cfg!(debug_assertions) {
            return;
        }
        for (body, role) in self.hero_body_role.iter() {
            if !matches!(
                role,
                HeroBodyRole::TempestDouble { .. } | HeroBodyRole::MeepoClone { .. }
            ) {
                continue;
            }
            let Some(main) = self.main_hero_of(body) else {
                continue;
            };
            debug_assert_eq!(
                self.upgrades_of(body),
                self.upgrades_of(main),
                "a Tempest Double or Meepo clone carries its main hero's consumed upgrades"
            );
        }
    }
}

fn is_creep_kind(kind: UnitKind) -> bool {
    kind_def(kind).lane_creep || kind == UnitKind::CreepNeutral
}

/// Whether a unit's hero-body role is Lone Druid's Spirit Bear.
#[inline]
pub(crate) fn role_is_spirit_bear(role: Option<&HeroBodyRole>) -> bool {
    matches!(role, Some(HeroBodyRole::SpiritBear { .. }))
}

/// Whether split body tables identify Dota's `IsRealHero`: a non-illusion hero body or Spirit Bear.
#[inline]
pub(crate) fn is_real_hero_body(
    kind: Option<&UnitKind>,
    illusion: bool,
    role: Option<&HeroBodyRole>,
) -> bool {
    (kind == Some(&UnitKind::Hero) && !illusion) || role_is_spirit_bear(role)
}

/// The seat whose consumed upgrades a hero body carries by its role alone: its own seat for a
/// seat's hero, its main's for a Tempest Double or a Meepo clone, none for a bear or a Brewling.
/// The stat pipeline, which has no world to ask, reads this as [`World::upgrade_holder`] does.
pub fn body_upgrade_seat<'a>(
    seats: &'a [Seat],
    role: Option<&HeroBodyRole>,
    body: Entity,
) -> Option<&'a Seat> {
    let hero = match role {
        Some(HeroBodyRole::TempestDouble { main, .. } | HeroBodyRole::MeepoClone { main, .. }) => {
            *main
        }
        Some(HeroBodyRole::SpiritBear { .. } | HeroBodyRole::PrimalSplitSpirit { .. }) => {
            return None;
        }
        None | Some(HeroBodyRole::MainHero | HeroBodyRole::Illusion { .. }) => body,
    };
    seats.iter().find(|seat| seat.unit == Some(hero))
}

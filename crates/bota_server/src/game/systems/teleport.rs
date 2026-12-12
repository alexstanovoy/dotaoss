//! Teleporting by Town Portal Scroll: where a scroll may carry, the channel
//! both sides see, how it ends, and carrying.

use bota_core::{Scroll, clamp_to_map, fountain_pos, kind_def, point_along, rules};
use bota_proto::{EventKind, Fixed, Target, Team, UnitKind, Vec2};

use crate::game::{
    Entity, Event, EventVisibility, LandingBody, LandingResolution, Obstacles, RecentTeleport,
    RelocateSpec, Seat, Teleport, UnitOrder, World, wire_id,
};

/// Raw [`Fixed`] of one over the square root of two, for the diagonal spots
/// of a landing ring.
const DIAGONAL_RAW: i64 = 46_341;
/// The small clearance beyond a grounded unit's hull when placed.
const LANDING_MARGIN: Fixed = Fixed::from_ratio(1, 5);
/// Outposts use the short scroll reach. Wisdom Shrines cannot receive a scroll.
const OUTPOST_SCROLL_MAX_DISTANCE: i32 = 250;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TeleportKind {
    Spell,
    Unleashed,
    TwinGate,
    FiendsGate,
}

impl World {
    /// Where `scroll` read by `user` at `target` carries: the building and
    /// the spot it lands on. Nothing when it carries nowhere.
    ///
    /// The nearest allied building receives a ground-targeted scroll. An omitted
    /// target carries to the fountain when the caster is far enough away.
    /// A blocked landing searches nearby ground.
    pub fn scroll_destination(
        &self,
        user: Entity,
        target: Target,
        scroll: Scroll,
    ) -> Option<(Entity, Vec2)> {
        let (building, aim) = self.scroll_building_and_aim(user, target, scroll)?;
        Some((building, self.open_landing_for(user, aim)?))
    }

    /// FoW-safe scroll destination check for synchronous order admission:
    /// evaluates landing clearance against static terrain, standing structures,
    /// static team base blockers, and team-known trees without reading fogged trees.
    pub(crate) fn scroll_destination_known(
        &self,
        team: Team,
        user: Entity,
        target: Target,
        scroll: Scroll,
    ) -> Option<(Entity, Vec2)> {
        let (building, aim) = self.scroll_building_and_aim(user, target, scroll)?;
        Some((building, self.open_landing_known(team, user, aim)?))
    }

    pub(crate) fn open_landing_known(&self, team: Team, unit: Entity, aim: Vec2) -> Option<Vec2> {
        let known = self.known_world(team);
        let body = self.landing_body(unit);
        self.search_landing(aim, |at| known.landing_clear_known(body, at))
    }

    fn scroll_building_and_aim(
        &self,
        user: Entity,
        target: Target,
        scroll: Scroll,
    ) -> Option<(Entity, Vec2)> {
        let side = self.team.get(user).copied()?;
        let fountain = fountain_pos(self.map, side);
        let (building, clicked) = if target == Target::None {
            let from = self.pos(user)?;
            if !bota_core::may_scroll_to_fountain(from, fountain) {
                return None;
            }
            let building = self.entities.iter().find(|entity| {
                self.kind.get(*entity) == Some(&UnitKind::Fountain)
                    && self.takes_scrolls_of(*entity, side)
            })?;
            (building, self.pos(building)?)
        } else {
            self.teleport_anchor(target, |entity| self.takes_scroll_from(user, entity, side))?
        };
        let aim = self.scroll_aim(user, building, clicked, scroll)?;
        Some((building, aim))
    }

    /// Whether an entity is a standing building of `side` a scroll carries to.
    fn takes_scrolls_of(&self, entity: Entity, side: Team) -> bool {
        self.kind
            .get(entity)
            .copied()
            .is_some_and(|kind| kind_def(kind).takes_scrolls)
            && self.team.get(entity) == Some(&side)
            && self.alive(entity)
    }

    /// Whether `entity` is a valid TP target for `user` on `side` (buildings always;
    /// allied creeps with Boots of Travel 1+; allied heroes with Boots of Travel 2).
    fn takes_scroll_from(&self, user: Entity, entity: Entity, side: Team) -> bool {
        if self.takes_scrolls_of(entity, side) {
            return true;
        }
        entity != user
            && self.team.get(entity) == Some(&side)
            && self.alive(entity)
            && !self.is_out_of_world(entity)
            && self.bear_accepts_scroll_tier(entity, self.travel_boots_tier(user))
            && self.kind.get(entity).is_some_and(|&kind| {
                bota_core::travel_boots_target_kind(self.travel_boots_tier(user), kind)
            })
    }

    pub(super) fn teleport_anchor(
        &self,
        target: Target,
        eligible: impl Fn(Entity) -> bool,
    ) -> Option<(Entity, Vec2)> {
        match target {
            Target::Pos(clicked) => self
                .entities
                .iter()
                .filter(|&entity| eligible(entity))
                .filter_map(|entity| Some((self.pos(entity)?.distance_squared(clicked), entity)))
                .min_by_key(|&(distance, entity)| (distance, entity.index().0))
                .map(|(_, entity)| (entity, clicked)),
            Target::Unit(id) => {
                let entity = self.of_wire(id).filter(|&entity| eligible(entity))?;
                Some((entity, self.pos(entity)?))
            }
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => None,
        }
    }

    /// A click inside minimum reach lands beyond the building's hull. A click
    /// at its centre uses the caster's direction.
    fn scroll_aim(
        &self,
        caster: Entity,
        building: Entity,
        clicked: Vec2,
        scroll: Scroll,
    ) -> Option<Vec2> {
        let maximum = if self.kind.get(building) == Some(&UnitKind::Outpost) {
            scroll.max_distance.min(OUTPOST_SCROLL_MAX_DISTANCE)
        } else {
            scroll.max_distance
        };
        self.teleport_aim(caster, building, clicked, scroll.min_distance, maximum)
    }

    pub(super) fn teleport_aim(
        &self,
        caster: Entity,
        building: Entity,
        clicked: Vec2,
        minimum: i32,
        maximum: i32,
    ) -> Option<Vec2> {
        let centre = self.pos(building)?;
        let near = rules::units(minimum);
        let far = rules::units(maximum);
        let span = centre.distance_squared(clicked);
        let toward = if clicked == centre {
            if self.kind.get(building) != Some(&UnitKind::Fountain)
                && let Some(side) = self.team.get(building).copied()
                && let Some(ancient) = self
                    .entities
                    .iter()
                    .find(|&e| {
                        e != building
                            && self.kind.get(e) == Some(&UnitKind::Ancient)
                            && self.team.get(e) == Some(&side)
                    })
                    .and_then(|e| self.pos(e))
                    .filter(|&pos| pos != centre)
            {
                ancient
            } else {
                self.pos(caster)?
            }
        } else {
            clicked
        };
        let aim = if span.min(far.squared_raw()) < near.squared_raw() {
            let hull = self
                .hull
                .get(building)
                .map_or(Fixed::ZERO, |hull| hull.collision);
            point_along(centre, toward, near + hull)
        } else if span > far.squared_raw() {
            point_along(centre, toward, far)
        } else {
            clicked
        };
        Some(clamp_to_map(aim))
    }

    /// Open ground sought around a spot: the spot itself, else the first open
    /// candidate on rings of eight around it, [`rules::SCROLL_LANDING_STEP`]
    /// apart, out to [`rules::SCROLL_LANDING_RINGS`] of them.
    pub fn open_landing(&self, aim: Vec2) -> Option<Vec2> {
        self.search_landing(aim, |at| self.clearance.stands_clear(at))
    }

    pub(crate) fn landing_body(&self, unit: Entity) -> LandingBody {
        let radius = self
            .hull
            .get(unit)
            .map(|hull| hull.collision)
            .or_else(|| {
                self.def
                    .get(unit)
                    .map(|def| Fixed::from_int(def.0.collision))
            })
            .unwrap_or(Fixed::ZERO);
        LandingBody {
            team: self.team.get(unit).copied().unwrap_or(Team::Neutral),
            radius,
            pathing_flight: self.pathing_flight(unit),
        }
    }

    /// Whether the body's team and movement capability permit this field.
    pub(crate) fn field_placement_clear(&self, body: LandingBody, at: Vec2) -> bool {
        self.map_placement_clear(body, at)
    }

    /// Checks static team base blockers via [`Obstacles::map_fits`] without
    /// consulting live trees or fissures (`map_fits` inspects `base_blockers` only).
    pub(crate) fn map_placement_clear(&self, body: LandingBody, at: Vec2) -> bool {
        body.pathing_flight
            || Obstacles {
                field: &self.tree_clearance,
                extra: &[],
                base_blockers: self.active_base_blockers(),
                team: body.team,
                fissures: &[],
                skip_fissure_of: None,
            }
            .map_fits(at, body.radius + LANDING_MARGIN)
    }

    pub(crate) fn landing_clear(&self, unit: Entity, at: Vec2) -> bool {
        self.landing_clear_as(self.landing_body(unit), at)
    }

    fn landing_clear_as(&self, body: LandingBody, at: Vec2) -> bool {
        self.clearance.stands_clear(at) && self.field_placement_clear(body, at)
    }

    /// Whether a motion may set the body down at `at`: [`World::landing_clear`] and, unless it
    /// flies over the ground, its whole hull clear of every closed cell, tree and structure.
    fn hull_clear_as(&self, body: LandingBody, at: Vec2) -> bool {
        self.landing_clear_as(body, at)
            && (body.pathing_flight
                || body.radius <= Fixed::ZERO
                || self.clearance.point_clear(at, body.radius))
    }

    /// Dota's `FindClearSpaceForUnit`, where a motion sets a body down: `aim` when the hull fits
    /// there, else the first of [`bota_core::clear_space_candidates`] it fits on, and `None` when
    /// none is clear.
    pub(crate) fn find_clear_space(
        &self,
        body: LandingBody,
        aim: Vec2,
        clear: impl Fn(Vec2) -> bool,
    ) -> Option<Vec2> {
        let fits = |at: Vec2| self.hull_clear_as(body, at) && clear(at);
        std::iter::once(aim)
            .chain(bota_core::clear_space_candidates(aim))
            .map(clamp_to_map)
            .find(|&at| fits(at))
    }

    /// Where a motion sets `unit` down when aimed at `aim`: [`World::find_clear_space`], and once
    /// its candidates are spent, [`World::resolve_landing_for`].
    pub(crate) fn settle_landing_for(&self, unit: Entity, aim: Vec2) -> LandingResolution {
        match self.find_clear_space(self.landing_body(unit), aim, |_| true) {
            Some(at) => LandingResolution { at, cleared: true },
            None => self.resolve_landing_for(unit, aim),
        }
    }

    /// Whether `unit` can stand at `at` while retaining tree-walking (ignoring trees, but still
    /// rejecting cliffs, walls, structures, and kinetic barriers).
    pub(crate) fn tree_walk_landing_clear(&self, unit: Entity, at: Vec2) -> bool {
        let body = self.landing_body(unit);
        self.tree_clearance.stands_clear(at) && self.field_placement_clear(body, at)
    }

    /// Relocates a stranded unit to a guaranteed valid point for its remaining terrain
    /// permissions, expanding deterministically past the tight scroll ring before falling back to
    /// its team fountain. Returns `None` if every candidate, including the fountain search, is
    /// blocked.
    pub(crate) fn resolve_safe_landing_for(
        &self,
        unit: Entity,
        aim: Vec2,
        tree_walk: bool,
    ) -> Option<Vec2> {
        let body = self.landing_body(unit);
        let clear = |at: Vec2| {
            if tree_walk {
                self.tree_clearance.stands_clear(at) && self.field_placement_clear(body, at)
            } else {
                self.landing_clear_as(body, at)
            }
        };
        if let Some(at) = self.search_landing(aim, clear) {
            return Some(at);
        }
        if let Some(at) = search_rings(aim, 3..=32, 128, clear) {
            return Some(at);
        }
        let side = self.team.get(unit).copied().unwrap_or(Team::Radiant);
        let home = bota_core::fountain_landing_aim(self.map, side);
        self.search_landing(home, clear)
    }

    /// Resolve near the desired point in a bounded deterministic order.
    /// Both sides of a field are eligible; incoming travel does not restrict it.
    pub(crate) fn open_landing_for(&self, unit: Entity, aim: Vec2) -> Option<Vec2> {
        self.open_landing_as(self.landing_body(unit), aim)
    }

    pub(crate) fn open_landing_as(&self, body: LandingBody, aim: Vec2) -> Option<Vec2> {
        let resolved = self.resolve_landing_as(body, aim);
        resolved.cleared.then_some(resolved.at)
    }

    /// [`World::open_landing_as`] kept clear of the bodies already standing as well: where a
    /// hero rising among others is put, as the game's clear-space search keeps off the units
    /// there.
    pub(crate) fn open_landing_among_bodies(&self, body: LandingBody, aim: Vec2) -> Option<Vec2> {
        let standing: Vec<(Vec2, Fixed)> = self
            .entities
            .iter()
            .filter_map(|unit| Some((self.pos(unit)?, self.hull.get(unit)?.collision)))
            .filter(|(_, collision)| collision.raw > 0)
            .collect();
        self.search_landing(aim, |at| {
            self.landing_clear_as(body, at)
                && standing
                    .iter()
                    .all(|&(centre, theirs)| !at.within(centre, theirs + body.radius))
        })
    }

    pub(crate) fn resolve_landing_for(&self, unit: Entity, aim: Vec2) -> LandingResolution {
        self.resolve_landing_as(self.landing_body(unit), aim)
    }

    /// Exhausted clear-space search returns a hull-inset map clamp without
    /// certifying obstacle clearance.
    pub(crate) fn resolve_landing_as(&self, body: LandingBody, aim: Vec2) -> LandingResolution {
        if let Some(at) = self.search_landing(aim, |at| self.landing_clear_as(body, at)) {
            return LandingResolution { at, cleared: true };
        }
        let bound = rules::units(rules::MAP_SIZE);
        let inset = body.radius.raw.clamp(0, bound.raw / 2);
        let coordinate = |value: Fixed| Fixed {
            raw: value.raw.clamp(inset, bound.raw - inset),
        };
        LandingResolution {
            at: Vec2 {
                x: coordinate(aim.x),
                y: coordinate(aim.y),
            },
            cleared: false,
        }
    }

    /// Correct a new field overlap without changing unrelated placement rules.
    pub(crate) fn place_body(&self, body: LandingBody, aim: Vec2) -> Option<Vec2> {
        if self.field_placement_clear(body, aim) {
            Some(aim)
        } else {
            self.open_landing_as(body, aim)
        }
    }

    fn search_landing(&self, aim: Vec2, clear: impl Fn(Vec2) -> bool) -> Option<Vec2> {
        if clear(aim) {
            return Some(aim);
        }
        search_rings(
            aim,
            1..=rules::SCROLL_LANDING_RINGS,
            rules::SCROLL_LANDING_STEP,
            clear,
        )
    }

    fn is_outpost_tp_spot(&self, at: Vec2) -> bool {
        let r = rules::units(rules::TELEPORT_MULTI_OUTPOST_RADIUS);
        self.map.outposts.iter().any(|o| at.within(o.at, r))
    }

    fn exempt_from_multi_tp(&self, building: Entity, side: Team, landing: Vec2) -> bool {
        self.kind.get(building) == Some(&UnitKind::Fountain)
            || landing.within(
                fountain_pos(self.map, side),
                rules::units(rules::TELEPORT_FOUNTAIN_EXEMPT_RADIUS),
            )
    }

    /// Computes the Dota 7.42 channel duration (in ticks) for `user` teleporting
    /// to `building` at `landing` with `base` ticks (usually `3.0s` = `90t`).
    pub(crate) fn teleport_channel_ticks_for(
        &self,
        user: Entity,
        building: Entity,
        landing: Vec2,
        base: u32,
    ) -> u32 {
        let is_outpost = self.kind.get(building) == Some(&UnitKind::Outpost);
        if let Some(bot_ticks) = self.travel_boots_channel_ticks(user) {
            return if is_outpost {
                bot_ticks + rules::TICKS_PER_SECOND
            } else {
                bot_ticks
            };
        }
        let base_ticks = if is_outpost {
            rules::TELEPORT_OUTPOST_TICKS
        } else {
            base
        };
        let Some(side) = self.team.get(user).copied() else {
            return base_ticks;
        };
        if self.exempt_from_multi_tp(building, side, landing) {
            return base_ticks;
        }
        let caster_slot = self.teleport_seat(user).map(|i| self.seats[i].slot);
        let radius = rules::units(if is_outpost {
            rules::TELEPORT_MULTI_OUTPOST_RADIUS
        } else {
            rules::TELEPORT_MULTI_RADIUS
        });
        let recent = self
            .recent_teleports
            .0
            .iter()
            .filter(|entry| {
                entry.team == side
                    && caster_slot != Some(entry.seat)
                    && self.tick.saturating_sub(entry.started) < rules::TELEPORT_MULTI_WINDOW_TICKS
                    && self.is_outpost_tp_spot(entry.at) == is_outpost
                    && entry.at.within(landing, radius)
            })
            .count() as u32;
        if recent == 0 {
            base_ticks
        } else {
            base_ticks
                + rules::TELEPORT_MULTI_FIRST_PENALTY_TICKS
                + (recent - 1) * rules::TELEPORT_MULTI_EXTRA_PENALTY_TICKS
        }
    }

    /// Channel duration for a Town Portal Scroll cast. If `user` already has a
    /// live teleport underway, returns its locked-in duration so in-flight ticks
    /// do not re-count the hero's own teleport.
    pub(crate) fn teleport_channel_ticks(
        &self,
        user: Entity,
        target: Target,
        scroll: Scroll,
        base: u32,
    ) -> u32 {
        if let Some(tp) = self.teleport_of(user).filter(|t| t.live) {
            return tp.lands.saturating_sub(tp.started);
        }
        if let Some((building, landing)) = self.scroll_destination(user, target, scroll) {
            self.teleport_channel_ticks_for(user, building, landing, base)
        } else {
            self.travel_boots_channel_ticks(user).unwrap_or(base)
        }
    }

    /// Begins reading `scroll`, channelled for the computed duration (base
    /// `channel` ticks adjusted for Outpost, multi-TP penalty, and Boots of
    /// Travel): works out where it carries and shows both sides the channel.
    /// `false`, with nothing begun, when it carries nowhere.
    pub fn begin_teleport(
        &mut self,
        user: Entity,
        target: Target,
        scroll: Scroll,
        channel: u32,
    ) -> bool {
        let Some((building, landing)) = self.scroll_destination(user, target, scroll) else {
            return false;
        };
        let Some(seat) = self.teleport_seat(user) else {
            return false;
        };
        let actual_channel = self.teleport_channel_ticks_for(user, building, landing, channel);
        let slot = self.seats[seat].slot;
        let side = self.seats[seat].team;
        let now = self.tick;
        self.recent_teleports
            .0
            .retain(|entry| now.saturating_sub(entry.started) < rules::TELEPORT_MULTI_WINDOW_TICKS);
        if self.travel_boots_tier(user) == 0 && !self.exempt_from_multi_tp(building, side, landing)
        {
            self.recent_teleports.0.retain(|entry| entry.seat != slot);
            while self.recent_teleports.0.len() >= crate::game::MAX_RECENT_TELEPORTS {
                self.recent_teleports.0.remove(0);
            }
            self.recent_teleports.0.push(RecentTeleport {
                seat: slot,
                team: side,
                at: landing,
                started: now,
            });
        }
        self.begin_teleport_at(user, building, landing, actual_channel, scroll.sight_radius)
    }

    pub(super) fn begin_teleport_at(
        &mut self,
        user: Entity,
        building: Entity,
        landing: Vec2,
        duration: u32,
        sight_radius: i32,
    ) -> bool {
        let lands = self.tick + duration;
        let teleport = Teleport {
            building,
            landing,
            started: self.tick,
            lands,
            live: true,
            sight_until: lands + rules::SCROLL_SIGHT_LINGER_TICKS,
            sight_radius,
        };
        if let Some(seat) = self.seat_of(user) {
            self.seats[seat].teleport = Some(teleport);
        } else if self.is_seatless_body(user) && self.teleport_seat(user).is_some() {
            self.body_teleport.insert(user, teleport);
        } else {
            return false;
        }
        true
    }

    /// Whether the channel still has somewhere to carry to: the building it
    /// was aimed at stands and the caster is neither dead, banished, nor rooted
    /// (leash prevents starting a TP but does not interrupt a running TP).
    pub fn teleport_holds(&self, user: Entity) -> bool {
        self.teleport_of(user).is_some_and(|teleport| {
            teleport.live
                && self.alive(teleport.building)
                && self.action_allows_running_teleport(user)
        })
    }

    pub(crate) fn can_teleport(&self, user: Entity) -> bool {
        !self.is_out_of_world(user) && self.action_control(user).allows_teleport()
    }

    pub(crate) fn teleport_landing(&self, user: Entity, aim: Vec2) -> Option<Vec2> {
        if self.can_teleport(user) {
            self.open_landing_for(user, aim)
        } else {
            None
        }
    }

    pub(super) fn land_teleport(
        &mut self,
        user: Entity,
        aim: Vec2,
        kind: TeleportKind,
    ) -> Option<Vec2> {
        if self.is_out_of_world(user) {
            return None;
        }
        let spec = RelocateSpec {
            disjoint: !matches!(kind, TeleportKind::TwinGate | TeleportKind::FiendsGate),
            blocked_by_root_or_leash: kind != TeleportKind::Unleashed,
            cause: bota_proto::RelocationCause::Teleport,
            ..RelocateSpec::default()
        };
        let at = self.relocate_unit(user, aim, spec).landing()?;
        self.on_ally_teleport_raid_boss(user, kind == TeleportKind::FiendsGate);
        Some(at)
    }

    /// Ends a channel without carrying: the sight where it would have landed
    /// lingers its second, and both sides are told it was broken off.
    pub fn break_teleport(&mut self, user: Entity) {
        self.end_teleport(user, false);
    }

    /// Carries a hero to where its scroll lands, leaves it standing idle
    /// there, and spends the scroll. Open ground is looked for again around
    /// the landing spot, since something may have come to stand on it; where
    /// there is none the hero stays, with its scroll, and the channel is told
    /// as one that did not land.
    pub fn teleport_to(&mut self, user: Entity, slot: usize) {
        let Some(teleport) = self.teleport_of(user).filter(|teleport| teleport.live) else {
            return;
        };
        let aim = if self
            .kind
            .get(teleport.building)
            .is_some_and(|&k| !kind_def(k).structure)
        {
            self.pos(teleport.building).unwrap_or(teleport.landing)
        } else {
            teleport.landing
        };
        match self.item_def_in(user, slot).map(|def| def.id) {
            Some(item) => self.acting_as(bota_proto::Inflictor::Item(item), |world| {
                world.finish_teleport_at(user, aim);
            }),
            None => {
                self.finish_teleport_at(user, aim);
            }
        }
    }

    pub(super) fn finish_teleport_at(&mut self, user: Entity, aim: Vec2) -> bool {
        let landed = self.action_allows_running_teleport(user)
            && self
                .land_teleport(user, aim, TeleportKind::Unleashed)
                .is_some();
        self.end_teleport(user, landed);
        if landed {
            self.set_order(user, UnitOrder::Idle);
        }
        landed
    }

    /// Ends a channel under way, telling both sides on this tick whether the
    /// hero `landed`, as the [`bota_proto::TeleportView`] they were shown
    /// disappears. The sight where it lands lingers its second.
    fn end_teleport(&mut self, user: Entity, landed: bool) {
        let tick = self.tick;
        let Some(seat) = self.teleport_seat(user) else {
            return;
        };
        let Some(teleport) = self.teleport_mut(user).filter(|t| t.live) else {
            return;
        };
        teleport.live = false;
        teleport.sight_until = tick + rules::SCROLL_SIGHT_LINGER_TICKS;
        let teleport = *teleport;
        let side = self.seats[seat].team;
        let slot = self.seats[seat].slot;
        let told = |team: Team| {
            bota_core::visibility::teleport_visible_to(team, side, || {
                self.can_see_point(team, teleport.landing)
            })
        };
        let visible_to = EventVisibility::of(told(Team::Radiant), told(Team::Dire));
        self.events.push(Event::Fact {
            kind: EventKind::Teleported { slot, landed },
            visible_to,
            gold_hidden_from: None,
            source_told_to: visible_to,
        });
    }

    /// Forgets every teleport whose sight has run out and prunes expired
    /// multi-TP penalty entries older than 25 seconds.
    pub fn tick_teleports(&mut self) {
        let tick = self.tick;
        let over = |teleport: &Teleport| !teleport.live && tick > teleport.sight_until;
        for seat in self.seats.iter_mut() {
            if seat.teleport.as_ref().is_some_and(over) {
                seat.teleport = None;
            }
        }
        if !self.body_teleport.is_empty() {
            let bodies: Vec<Entity> = self
                .body_teleport
                .iter()
                .filter(|(_, teleport)| over(teleport))
                .map(|(body, _)| body)
                .collect();
            for body in bodies {
                self.body_teleport.remove(body);
            }
        }
        self.recent_teleports.0.retain(|entry| {
            tick.saturating_sub(entry.started) < rules::TELEPORT_MULTI_WINDOW_TICKS
        });
    }

    /// Every spot a scroll shows its side right now, and which side.
    pub fn teleport_sights(&self) -> impl Iterator<Item = (Team, Vec2, i32)> + '_ {
        self.teleports().filter_map(|(seat, _, teleport)| {
            (teleport.live || self.tick <= teleport.sight_until).then_some((
                seat.team,
                teleport.landing,
                teleport.sight_radius,
            ))
        })
    }

    /// Every channel whose landing the viewer knows, by seat.
    pub fn teleport_views(&self, viewer: Option<Team>) -> Vec<bota_proto::TeleportView> {
        self.teleport_view_rows(viewer).collect()
    }

    pub(crate) fn teleport_view_rows(
        &self,
        viewer: Option<Team>,
    ) -> impl Iterator<Item = bota_proto::TeleportView> {
        self.teleports().filter_map(move |(seat, _, teleport)| {
            if !teleport.live
                || viewer.is_some_and(|team| {
                    !bota_core::visibility::teleport_visible_to(team, seat.team, || {
                        self.sees_now(team, teleport.building)
                            && self.can_see_point(team, teleport.landing)
                    })
                })
            {
                return None;
            }
            assert!(teleport.lands > teleport.started);
            Some(bota_proto::TeleportView {
                slot: seat.slot,
                team: seat.team,
                building: wire_id(teleport.building),
                destination: teleport.landing,
                ticks_left: teleport.lands.saturating_sub(self.tick).max(1),
                ticks_total: teleport.lands - teleport.started,
            })
        })
    }

    pub(super) fn teleport_of(&self, user: Entity) -> Option<Teleport> {
        match self.seat_of(user) {
            Some(seat) => self.seats[seat].teleport,
            None => self.body_teleport.get(user).copied(),
        }
    }

    /// The teleport `user` is reading or last read, to change.
    pub(super) fn teleport_mut(&mut self, user: Entity) -> Option<&mut Teleport> {
        match self.seat_of(user) {
            Some(seat) => self.seats[seat].teleport.as_mut(),
            None => self.body_teleport.get_mut(user),
        }
    }

    /// The seat a teleport of `user` is told by and counts against: its own for a seat's hero,
    /// its owner's for a specialist body without a seat, none for anything else.
    fn teleport_seat(&self, user: Entity) -> Option<usize> {
        if let Some(seat) = self.seat_of(user) {
            return Some(seat);
        }
        if !self.is_seatless_body(user) {
            return None;
        }
        let slot = self.owner_seat_of(user)?;
        self.seats.iter().position(|seat| seat.slot == slot)
    }

    /// Every teleport there is, with the seat it is told by and the body reading it: the seats'
    /// heroes' first, then the specialist bodies'.
    fn teleports(&self) -> impl Iterator<Item = (&Seat, Option<Entity>, Teleport)> + '_ {
        let heroes = self
            .seats
            .iter()
            .filter_map(|seat| Some((seat, seat.unit, seat.teleport?)));
        let bodies = self.body_teleport.iter().filter_map(|(body, &teleport)| {
            let seat = &self.seats[self.teleport_seat(body)?];
            Some((seat, Some(body), teleport))
        });
        heroes.chain(bodies)
    }
}

pub(super) fn search_rings(
    aim: Vec2,
    rings: std::ops::RangeInclusive<i32>,
    step: i32,
    clear: impl Fn(Vec2) -> bool,
) -> Option<Vec2> {
    for ring in rings {
        let out = i64::from(rules::units(ring * step).raw);
        let slant = (out * DIAGONAL_RAW) >> 16;
        for (dx, dy) in [
            (out, 0),
            (slant, slant),
            (0, out),
            (-slant, slant),
            (-out, 0),
            (-slant, -slant),
            (0, -out),
            (slant, -slant),
        ] {
            let spot = clamp_to_map(Vec2 {
                x: Fixed {
                    raw: (i64::from(aim.x.raw) + dx).clamp(i64::from(i32::MIN), i64::from(i32::MAX))
                        as i32,
                },
                y: Fixed {
                    raw: (i64::from(aim.y.raw) + dy).clamp(i64::from(i32::MIN), i64::from(i32::MAX))
                        as i32,
                },
            });
            if clear(spot) {
                return Some(spot);
            }
        }
    }
    None
}

//! What a snapshot or an event batch must satisfy before a session folds it.

use dotaoss_core::rules;
use dotaoss_proto::{
    EntityId, EventKind, HeroId, LobbySlot, ProjectileModel, SlotId, StatusFlags, StockView, Team,
    Tick, Ticks, UnitKind, Vec2, WorldView,
};

use crate::limits::{
    COURIER_ITEM_SLOTS, HERO_ITEM_SLOTS, MAX_ABILITY_SLOTS, MAX_EFFECTS_PER_UNIT,
    MAX_EVENTS_PER_BATCH, MAX_LOTUS_POOLS, MAX_PLANTED_TREES, MAX_PROJECTILES,
    MAX_RESTORATION_REPORT, MAX_SEATS, MAX_SHOP_ITEMS, MAX_SKIPPED_TICKS, MAX_SNAPSHOT_LOOT,
    MAX_SNAPSHOT_RUNES, MAX_STATIC_TREES, MAX_TRACKED_ENTITIES, OWN_ITEM_SLOTS,
    PROJECTILE_MAP_MARGIN, STASH_ITEM_SLOTS,
};
use crate::match_static::{MatchStatic, RawExtent, check_limit};
use crate::session::{Owner, SessionError};
use dotaoss_core::match_info::validate_positions;

/// What a snapshot is checked against.
pub(crate) struct Expect<'a> {
    pub statics: &'a MatchStatic,
    /// The seat the stream is for; absent for a spectator.
    pub owner: Option<Owner>,
    /// The hero the seat must play, when one is required.
    pub hero: Option<HeroId>,
    pub current_tick: Option<Tick>,
    pub last_event_tick: Option<Tick>,
}

impl<'a> Expect<'a> {
    fn in_demo_view(&self, view: &WorldView) -> Self {
        let changed = self
            .owner
            .and_then(|owner| view.player(owner.slot))
            .filter(|row| {
                self.statics.metadata().cheats
                    && matches!(row.team, Team::Radiant | Team::Dire)
                    && dotaoss_core::hero_def(row.hero).is_some()
            });
        Self {
            statics: self.statics,
            owner: self.owner.map(|owner| Owner {
                team: changed.map_or(owner.team, |row| row.team),
                ..owner
            }),
            hero: changed.map(|row| row.hero).or(self.hero),
            current_tick: self.current_tick,
            last_event_tick: self.last_event_tick,
        }
    }
}

/// What the fold of a snapshot relies on, checked again after an observer
/// reshaped the snapshot: its bounds, its skipped ticks, its units sorted
/// and within their bounds, and the units its aggro names. The fold reads
/// nothing else of the view that it does not check itself, so whatever the
/// observer did, it holds by construction.
pub(crate) fn reshaped(expect: &Expect<'_>, view: &WorldView) -> Result<(), SessionError> {
    snapshot_limits(view)?;
    scans(view)?;
    ground_zones_and_pause(expect.statics, view)?;
    lairs(expect, view)?;
    skipped_ticks(expect, view)?;
    units(expect.statics, view)?;
    aggro(view)
}

pub(crate) fn snapshot(expect: &Expect<'_>, view: &WorldView) -> Result<(), SessionError> {
    let expect = &expect.in_demo_view(view);
    snapshot_header(expect, view)?;
    snapshot_limits(view)?;
    scans(view)?;
    ground_zones_and_pause(expect.statics, view)?;
    lairs(expect, view)?;
    player_order(view)?;
    seen_by(view)?;
    withheld(
        view,
        |slot| expect.statics.is_created_seat(view, slot),
        expect.statics.metadata().cheats,
    )?;
    skipped_ticks(expect, view)?;
    snapshot_positions(expect.statics.metadata().terrain_cells, view)?;
    units(expect.statics, view)?;
    aggro(view)?;
    effects(view)?;
    projectiles(view)?;
    dynamic_handles(view)?;
    players(expect.statics, view)?;
    felled_trees(expect.statics.trees().len(), view)?;
    match expect.owner {
        Some(owner) => own_state(owner, expect.hero, view),
        None => Ok(()),
    }
}

pub(super) fn shared_seat(expect: &Expect<'_>, view: &WorldView) -> Result<(), SessionError> {
    let expect = &expect.in_demo_view(view);
    let Some(owner) = expect.owner else {
        return Err(SessionError::Stream("a shared team view requires a seat"));
    };
    snapshot_header(expect, view)?;
    skipped_after(expect, view)?;
    own_state(owner, expect.hero, view)
}

fn snapshot_header(expect: &Expect<'_>, view: &WorldView) -> Result<(), SessionError> {
    if let Some(owner) = expect.owner
        && view.viewer != Some(owner.team)
    {
        return Err(SessionError::WrongViewer(view.viewer, owner.team));
    }
    if let Some(current) = expect.current_tick
        && view.tick <= current
    {
        return Err(SessionError::SnapshotTick {
            incoming: view.tick,
            current,
        });
    }
    Ok(())
}

/// Which sides see what is told in a view of the whole map alone: a side's
/// view that says it breaks the contract (it would tell what the other side
/// sees).
fn seen_by(view: &WorldView) -> Result<(), SessionError> {
    let told = view.units.iter().any(|unit| unit.seen_by.is_some())
        || view.projectiles.iter().any(|shot| shot.seen_by.is_some())
        || view.loot.iter().any(|item| item.seen_by.is_some())
        || view.runes.iter().any(|rune| rune.seen_by.is_some());
    match view.viewer {
        Some(_) if told => Err(SessionError::Stream(
            "a side's view says which sides see what",
        )),
        _ => Ok(()),
    }
}

fn enemy_player_leaks(player: &dotaoss_proto::PlayerView) -> bool {
    player.own.is_some()
}

fn is_public_enemy_illusion(unit: &dotaoss_proto::UnitView) -> bool {
    unit.effects
        .iter()
        .any(|effect| dotaoss_core::disclosure::public_illusion_effect(effect.id, effect.inflictor))
}

fn enemy_unit_leaks(unit: &dotaoss_proto::UnitView) -> bool {
    let public_illusion = is_public_enemy_illusion(unit);
    unit.own.is_some()
        || dotaoss_core::enemy_action_leaks(unit.team, unit.action)
        || (unit.is_illusion && !public_illusion)
        || (public_illusion
            && unit.effects.iter().any(|effect| {
                effect.id == dotaoss_proto::EffectId::TIMED_LIFE
                    || (effect.id == dotaoss_proto::EffectId::ILLUSION && effect.time.is_some())
            }))
        || unit.statuses.bits & StatusFlags::PRIVATE != 0
        || unit.neutral.is_some_and(|slot| slot.own.is_some())
        || unit.abilities.iter().any(|ability| {
            ability.own.is_some()
                || ability.level != dotaoss_core::public_ability_level(unit.look, ability.id)
                || (ability.on && !dotaoss_core::is_public_ability_toggle(ability.id))
        })
        || unit
            .items
            .iter()
            .flatten()
            .chain(&unit.town_portal)
            .any(|item| item.own.is_some())
        || unit.effects.iter().any(|effect| {
            dotaoss_core::effect_def(effect.id)
                .is_some_and(|def| def.audience == dotaoss_core::EffectAudience::WearerSide)
                && !(effect.id == dotaoss_proto::EffectId::ILLUSION && public_illusion)
        })
}

/// What a side's view withholds from it is absent there, not a default: the
/// other side's private player economy, xp, stash, kit, upgrades, courier bag
/// and courier respawn wait, its order delays and shop stock, its Glyph's cooldown, its seats' open
/// talents, its units' queued orders, unspent points and private item metadata,
/// wrong-side vision grants, its heroes' draw waits, opposing tethers,
/// unauthorized Prognosticate predictions, and a hold on a unit the
/// view does not carry. A seat that `driven` names (a hero a cheat created, which every
/// player of a cheat match orders) is the viewer's to be told of in full, on either side.
fn withheld(
    view: &WorldView,
    driven: impl Fn(SlotId) -> bool,
    cheats: bool,
) -> Result<(), SessionError> {
    for entry in &view.aggro {
        if entry.target.is_none() && entry.held_for.is_some() {
            return Err(SessionError::Stream("a hold on nobody in view is told"));
        }
        if entry.target.is_none() && entry.engaged {
            return Err(SessionError::Stream("an attack on nobody in view is told"));
        }
    }
    let Some(team) = view.viewer else {
        return Ok(());
    };
    let has_prognosticate = dotaoss_core::visibility::team_knows_prognosticate(view, team);
    let told_of_theirs = view
        .players
        .iter()
        .filter(|player| player.team != team && !driven(player.slot))
        .any(enemy_player_leaks)
        || view.order_delays.iter().any(|delay| {
            view.player(delay.slot)
                .is_some_and(|player| player.team != team)
        })
        || view.stock.iter().any(|stock| stock.team != team)
        || view.scans.iter().any(|scan| scan.team != team)
        || view.sights.iter().any(|sight| sight.team != team)
        || view.later.iter().any(|fact| match fact.audience() {
            dotaoss_proto::LaterFactAudience::Drop
            | dotaoss_proto::LaterFactAudience::SpectatorOnly => true,
            dotaoss_proto::LaterFactAudience::Public
            | dotaoss_proto::LaterFactAudience::Point(_) => false,
            dotaoss_proto::LaterFactAudience::Team(fact_team) => fact_team != team,
            dotaoss_proto::LaterFactAudience::Units(id, also) => {
                view.unit(id).is_none() || also.is_some_and(|other| view.unit(other).is_none())
            }
        })
        || view.glyphs.iter().any(|glyph| {
            glyph.team != team && (glyph.ready_after.is_some() || glyph.charges.is_some())
        })
        || view.talents.iter().any(|talents| {
            view.player(talents.slot).is_none_or(|player| {
                player.team != team
                    && !driven(talents.slot)
                    && (player.unit.is_none()
                        || talents.may_learn.is_some()
                        || talents.may_learn_attribute_bonus.is_some())
            })
        })
        || view
            .units
            .iter()
            .any(|unit| unit.vision_grant.is_some_and(|(side, _)| side != team))
        || view
            .units
            .iter()
            .filter(|unit| {
                unit.team != team
                    && !unit.owner.is_some_and(&driven)
                    && !(cheats && unit.controllable_by().is_some())
            })
            .any(enemy_unit_leaks)
        || view.tethers.iter().any(|tether| tether.viewer != team)
        || (!has_prognosticate
            && (view.predicted_power_rune.is_some()
                || view
                    .lairs
                    .iter()
                    .any(|lair| lair.predicted_respawn_at.is_some())))
        || view.aggro.iter().any(|entry| {
            entry.draw_wait.is_some()
                && view.unit(entry.unit).is_some_and(|unit| {
                    unit.team != team
                        && unit.kind == UnitKind::Hero
                        && !unit.owner.is_some_and(&driven)
                })
        });
    match told_of_theirs {
        true => Err(SessionError::Stream(
            "a side's view tells what the other side keeps to itself",
        )),
        false => Ok(()),
    }
}

/// A lobby as a server tells it: a row per seat at most, each slot in bounds
/// and unique, each name within what a server shows, a pool of heroes no
/// longer than the heroes there are, and bounded Captains Mode state when active.
pub(crate) fn lobby(
    slots: &[LobbySlot],
    heroes: &[HeroId],
    pick: &dotaoss_proto::PickPhase,
) -> Result<(), SessionError> {
    check_limit("LobbyState.slots", slots.len(), MAX_SEATS)?;
    check_limit(
        "LobbyState.heroes",
        heroes.len(),
        dotaoss_core::HEROES.len(),
    )?;
    for (index, slot) in slots.iter().enumerate() {
        if usize::from(slot.slot.index()) >= MAX_SEATS {
            return Err(SessionError::Stream(
                "lobby slot is outside the supported seat range",
            ));
        }
        if slots[..index].iter().any(|other| other.slot == slot.slot) {
            return Err(SessionError::Stream("lobby repeats a slot"));
        }
        check_limit(
            "LobbySlot.name",
            slot.name.len(),
            rules::MAX_SHOWN_NAME_BYTES,
        )?;
    }
    if let dotaoss_proto::PickPhase::CaptainsMode(cm) = pick {
        check_limit(
            "CaptainsModeState.bans",
            cm.bans.len(),
            dotaoss_proto::limits::MAX_CM_BANS,
        )?;
        check_limit(
            "CaptainsModeState.radiant_picks",
            cm.radiant_picks.len(),
            dotaoss_proto::limits::MAX_CM_TEAM_PICKS,
        )?;
        check_limit(
            "CaptainsModeState.dire_picks",
            cm.dire_picks.len(),
            dotaoss_proto::limits::MAX_CM_TEAM_PICKS,
        )?;
        if !matches!(cm.first_pick, Team::Radiant | Team::Dire) {
            return Err(SessionError::Stream(
                "captains mode first_pick must be Radiant or Dire",
            ));
        }
        if let dotaoss_proto::CaptainsModePhase::Ban { team, .. }
        | dotaoss_proto::CaptainsModePhase::Pick { team, .. } = cm.phase
            && !matches!(team, Team::Radiant | Team::Dire)
        {
            return Err(SessionError::Stream(
                "captains mode active team must be Radiant or Dire",
            ));
        }
        for captain in [cm.radiant_captain, cm.dire_captain].into_iter().flatten() {
            slot_in_bounds(captain)?;
        }
    }
    if let dotaoss_proto::PickPhase::AbilityDraft(ad) = pick {
        check_limit(
            "AbilityDraftPool.heroes",
            ad.pool.heroes.len(),
            dotaoss_proto::MAX_AD_POOL_HEROES,
        )?;
        check_limit(
            "AbilityDraftPool.abilities",
            ad.pool.abilities.len(),
            dotaoss_proto::MAX_AD_POOL_ABILITIES,
        )?;
        check_limit("AbilityDraftSnapshot.seats", ad.seats.len(), MAX_SEATS)?;
        for hero in &ad.pool.heroes {
            if let Some(slot) = hero.taken_by {
                slot_in_bounds(slot)?;
            }
        }
        for ability in &ad.pool.abilities {
            if let Some(slot) = ability.taken_by {
                slot_in_bounds(slot)?;
            }
        }
        for seat in &ad.seats {
            slot_in_bounds(seat.slot)?;
            check_limit(
                "SeatDraftState.basics",
                seat.basics.len(),
                usize::from(dotaoss_proto::AD_BASIC_QUOTA),
            )?;
        }
        if let Some(active) = ad.active_slot {
            slot_in_bounds(active)?;
        }
    }
    Ok(())
}

/// Validates that `slot` lies within [`MAX_SEATS`].
pub(crate) fn slot_in_bounds(slot: dotaoss_proto::SlotId) -> Result<(), SessionError> {
    if usize::from(slot.index()) >= MAX_SEATS {
        return Err(SessionError::Stream(
            "slot is outside the supported seat range",
        ));
    }
    Ok(())
}

/// Validates that `slot` is within [`MAX_SEATS`] and present in the match roster.
pub(crate) fn roster_slot(
    statics: &MatchStatic,
    slot: dotaoss_proto::SlotId,
) -> Result<(), SessionError> {
    if usize::from(slot.index()) >= MAX_SEATS || statics.pick(slot).is_none() {
        return Err(SessionError::Stream("slot is outside the match roster"));
    }
    Ok(())
}

/// Validates a seat identity before `MatchStart`: its slot is within [`MAX_SEATS`]
/// and, once a lobby snapshot has been seen, matches a known lobby slot.
pub(crate) fn seat_identity_before_start(
    lobby_seats: &[(dotaoss_proto::SlotId, Team)],
    identity: &dotaoss_proto::SeatIdentity,
) -> Result<(), SessionError> {
    if usize::from(identity.slot.index()) >= MAX_SEATS
        || (!lobby_seats.is_empty() && !lobby_seats.iter().any(|(slot, _)| *slot == identity.slot))
    {
        return Err(SessionError::Stream("seat identity names an unknown slot"));
    }
    Ok(())
}

/// Validates that a seat identity names a seat of this match's roster.
pub(crate) fn seat_identity(
    statics: &MatchStatic,
    identity: &dotaoss_proto::SeatIdentity,
) -> Result<(), SessionError> {
    if usize::from(identity.slot.index()) >= MAX_SEATS || statics.pick(identity.slot).is_none() {
        return Err(SessionError::Stream("seat identity names an unknown slot"));
    }
    Ok(())
}

/// Validates final match stats without a match roster: every slot and leave is within
/// [`MAX_SEATS`], slots are unique and strictly ascending, and leaves are unique.
pub(crate) fn match_stats_bounds(stats: &dotaoss_proto::MatchStats) -> Result<(), SessionError> {
    if stats.slots.len() > MAX_SEATS {
        return Err(SessionError::Stream("match stats exceed the seat limit"));
    }
    if stats.leaves.len() > MAX_SEATS {
        return Err(SessionError::Stream("match leaves exceed the seat limit"));
    }
    let mut previous = None;
    for entry in &stats.slots {
        if usize::from(entry.slot.index()) >= MAX_SEATS {
            return Err(SessionError::Stream("match stats name an unknown slot"));
        }
        if let Some(prev) = previous {
            if prev == entry.slot {
                return Err(SessionError::Stream("match stats repeat a slot"));
            }
            if prev > entry.slot {
                return Err(SessionError::Stream(
                    "match stats are not sorted strictly by slot",
                ));
            }
        }
        previous = Some(entry.slot);
    }
    for (index, leave) in stats.leaves.iter().enumerate() {
        if usize::from(leave.slot.index()) >= MAX_SEATS {
            return Err(SessionError::Stream("match leave names an unknown slot"));
        }
        if stats.leaves[..index]
            .iter()
            .any(|other| other.slot == leave.slot)
        {
            return Err(SessionError::Stream("match leaves repeat a slot"));
        }
    }
    Ok(())
}

/// Validates final match stats against the match roster: slots within [`MAX_SEATS`] and the
/// roster (or created cheat seats), unique and strictly ascending by [`SlotId`]; leaves within
/// the roster and unique.
pub(crate) fn match_stats(
    statics: &MatchStatic,
    stats: &dotaoss_proto::MatchStats,
) -> Result<(), SessionError> {
    match_stats_bounds(stats)?;
    if !statics.metadata().cheats
        && stats
            .slots
            .iter()
            .any(|entry| statics.pick(entry.slot).is_none())
    {
        return Err(SessionError::Stream("match stats name an unknown slot"));
    }
    if stats
        .leaves
        .iter()
        .any(|leave| statics.pick(leave.slot).is_none())
    {
        return Err(SessionError::Stream("match leave names an unknown slot"));
    }
    Ok(())
}

/// An event batch: bounded, its restoration reports in range and its tick
/// above the last batch's.
pub(crate) fn events(
    tick: Tick,
    events: &[EventKind],
    last_event_tick: Option<Tick>,
) -> Result<(), SessionError> {
    check_limit("event batch", events.len(), MAX_EVENTS_PER_BATCH)?;
    restoration_reports(events)?;
    if let Some(previous) = last_event_tick
        && tick <= previous
    {
        return Err(SessionError::EventTickNotIncreasing {
            incoming: tick,
            previous,
        });
    }
    Ok(())
}

/// Skipped ticks strictly increasing, after the last snapshot and the last events and before
/// the snapshot; their events bounded. A gap need not be told.
fn skipped_ticks(expect: &Expect<'_>, view: &WorldView) -> Result<(), SessionError> {
    let skipped = &view.skipped_ticks;
    if !skipped.windows(2).all(|pair| pair[0].tick < pair[1].tick)
        || skipped.last().is_some_and(|last| last.tick >= view.tick)
    {
        return Err(SessionError::SkippedTicks {
            incoming: view.tick,
        });
    }
    skipped_after(expect, view)?;
    for skipped in skipped {
        check_limit(
            "skipped tick events",
            skipped.events.len(),
            MAX_EVENTS_PER_BATCH,
        )?;
        restoration_reports(&skipped.events)?;
    }
    Ok(())
}

fn skipped_after(expect: &Expect<'_>, view: &WorldView) -> Result<(), SessionError> {
    if let Some(after) = expect.current_tick.max(expect.last_event_tick)
        && view
            .skipped_ticks
            .first()
            .is_some_and(|first| first.tick <= after)
    {
        return Err(SessionError::SkippedTicks {
            incoming: view.tick,
        });
    }
    Ok(())
}

/// Projectiles and loot sorted strictly by handle, as the contract says: one
/// pass, which also rules out a handle told twice. Felled trees and the
/// shop's stock keep their promised order the same way.
fn dynamic_handles(view: &WorldView) -> Result<(), SessionError> {
    ascending(
        &view.projectiles,
        |shot| shot.id,
        SessionError::DuplicateProjectile,
        SessionError::UnsortedProjectiles,
    )?;
    ascending(
        &view.loot,
        |item| item.id,
        SessionError::DuplicateLoot,
        SessionError::UnsortedLoot,
    )?;
    ascending(
        &view.runes,
        |rune| rune.id,
        SessionError::DuplicateRune,
        SessionError::UnsortedRunes,
    )?;
    ascending(
        &view.pools,
        |pool| pool.id,
        SessionError::DuplicatePool,
        SessionError::UnsortedPools,
    )?;
    if !view.felled_trees.windows(2).all(|pair| pair[0] < pair[1]) {
        return Err(SessionError::UnsortedFelledTrees);
    }
    let stock_key = |stock: &StockView| (stock.team, stock.item);
    if !view
        .stock
        .windows(2)
        .all(|pair| stock_key(&pair[0]) < stock_key(&pair[1]))
    {
        return Err(SessionError::UnsortedStock);
    }
    Ok(())
}

/// Handles ascending strictly: `repeated` names the first that repeats its
/// predecessor, `unsorted` stands for a list that falls.
fn ascending<T, K: Ord>(
    items: &[T],
    id: impl Fn(&T) -> K,
    repeated: impl Fn(K) -> SessionError,
    unsorted: SessionError,
) -> Result<(), SessionError> {
    for pair in items.windows(2) {
        let (before, after) = (id(&pair[0]), id(&pair[1]));
        if before == after {
            return Err(repeated(after));
        }
        if before > after {
            return Err(unsorted);
        }
    }
    Ok(())
}

fn snapshot_limits(view: &WorldView) -> Result<(), SessionError> {
    check_limit("WorldView.units", view.units.len(), MAX_TRACKED_ENTITIES)?;
    check_limit(
        "WorldView.projectiles",
        view.projectiles.len(),
        MAX_PROJECTILES,
    )?;
    check_limit("WorldView.players", view.players.len(), MAX_SEATS)?;
    check_limit("WorldView.aggro", view.aggro.len(), view.units.len())?;
    check_limit("WorldView.order_delays", view.order_delays.len(), MAX_SEATS)?;
    check_limit("WorldView.talents", view.talents.len(), MAX_SEATS)?;
    check_limit("WorldView.teleports", view.teleports.len(), MAX_SEATS)?;
    check_limit(
        "WorldView.relocate_warnings",
        view.relocate_warnings.len(),
        dotaoss_proto::game_limits::MAX_RELOCATE_WARNINGS,
    )?;
    check_limit(
        "WorldView.skipped_ticks",
        view.skipped_ticks.len(),
        MAX_SKIPPED_TICKS,
    )?;
    check_limit("WorldView.loot", view.loot.len(), MAX_SNAPSHOT_LOOT)?;
    check_limit("WorldView.runes", view.runes.len(), MAX_SNAPSHOT_RUNES)?;
    check_limit("WorldView.pools", view.pools.len(), MAX_LOTUS_POOLS)?;
    check_limit(
        "WorldView.lairs",
        view.lairs.len(),
        dotaoss_proto::limits::MAX_LAIRS,
    )?;
    // Two sides' shelves for every item of the shop at most.
    check_limit("WorldView.stock", view.stock.len(), 2 * MAX_SHOP_ITEMS)?;
    check_limit(
        "WorldView.felled_trees",
        view.felled_trees.len(),
        MAX_STATIC_TREES,
    )?;
    check_limit(
        "WorldView.planted_trees",
        view.planted_trees.len(),
        MAX_PLANTED_TREES,
    )?;
    check_limit(
        "WorldView.portals",
        view.portals.len(),
        dotaoss_proto::limits::MAX_PORTALS,
    )?;
    check_limit(
        "WorldView.sights",
        view.sights.len(),
        dotaoss_proto::limits::MAX_SIGHTS,
    )?;
    check_limit(
        "WorldView.later",
        view.later.len(),
        dotaoss_proto::limits::MAX_LATER_FACTS,
    )?;
    check_limit("WorldView.scans", view.scans.len(), 2)?;
    Ok(())
}

pub(crate) fn scans_for_team(
    scans: &[dotaoss_proto::ScanView],
    team: Option<Team>,
) -> Result<(), SessionError> {
    check_limit("WorldView.scans", scans.len(), 2)?;
    let mut previous = None;
    for scan in scans {
        if !matches!(scan.team, Team::Radiant | Team::Dire) {
            return Err(SessionError::Stream(
                "scan row belongs to a non-playable team",
            ));
        }
        if team.is_some_and(|viewer| scan.team != viewer) {
            return Err(SessionError::Stream(
                "a side's view tells what the other side keeps to itself",
            ));
        }
        if previous.is_some_and(|prev| prev >= scan.team) {
            return Err(SessionError::Stream(
                "scan rows are not strictly sorted by team",
            ));
        }
        previous = Some(scan.team);
        check_limit(
            "ScanView.radars",
            scan.radars.len(),
            dotaoss_proto::limits::MAX_SCAN_RADARS,
        )?;
    }
    Ok(())
}

fn scans(view: &WorldView) -> Result<(), SessionError> {
    scans_for_team(&view.scans, None)
}

fn ground_zones_and_pause(statics: &MatchStatic, view: &WorldView) -> Result<(), SessionError> {
    check_limit(
        "WorldView.ground_zones",
        view.ground_zones.len(),
        dotaoss_proto::MAX_GROUND_ZONES_VIEW,
    )?;
    let bad_shape = |shape: dotaoss_proto::ZoneShape| match shape {
        dotaoss_proto::ZoneShape::Circle { radius } => radius < 0,
        dotaoss_proto::ZoneShape::Ring { inner, outer } => inner < 0 || outer < inner,
        dotaoss_proto::ZoneShape::Wall { half_width, .. } => half_width < 0,
    };
    if view.ground_zones.iter().any(|zone| bad_shape(zone.shape)) {
        return Err(SessionError::Stream("a ground zone has invalid bounds"));
    }
    if let Some(pause) = view.pause {
        validate_pause(statics, pause)?;
    }
    Ok(())
}

pub(crate) fn validate_pause(
    statics: &MatchStatic,
    pause: dotaoss_proto::PauseView,
) -> Result<(), SessionError> {
    if pause.resume_countdown.count() > u32::from(dotaoss_proto::PAUSE_RESUME_TICKS)
        || pause.unpause_lock.count() > u32::from(dotaoss_proto::PAUSE_UNPAUSE_LOCK_TICKS)
        || (!pause.resume_countdown.is_zero() && !pause.unpause_lock.is_zero())
        || pause
            .paused_by
            .is_some_and(|slot| statics.pick(slot).is_none())
    {
        return Err(SessionError::Stream("the match pause has invalid bounds"));
    }
    Ok(())
}

/// Units sorted strictly by id, bounded, and owned by nobody or a seat of
/// the roster: what a client remembers is kept per seat.
fn units(statics: &MatchStatic, view: &WorldView) -> Result<(), SessionError> {
    for (index, unit) in view.units.iter().enumerate() {
        if unit.statuses.bits & !StatusFlags::KNOWN != 0 {
            return Err(SessionError::Stream("unit has an unassigned status bit"));
        }
        if let Some(mask) = unit.controllable_by() {
            let slots_of = |side| {
                view.players
                    .iter()
                    .filter(|player| player.team == side)
                    .fold(0u16, |mask, player| {
                        mask | 1u16
                            .checked_shl(u32::from(player.slot.index()))
                            .unwrap_or(0)
                    })
            };
            let mut team_slots = slots_of(unit.team);
            // A hero a cheat created is every player's to order, so the viewer's own seats
            // may drive it from the other side.
            if let Some((viewer, owner)) = view.viewer.zip(unit.owner)
                && statics.is_created_seat(view, owner)
            {
                team_slots |= slots_of(viewer);
            }
            if statics.metadata().cheats {
                team_slots = view.players.iter().fold(0u16, |mask, player| {
                    mask | 1u16
                        .checked_shl(u32::from(player.slot.index()))
                        .unwrap_or(0)
                });
            }
            if mask & !team_slots != 0 {
                return Err(SessionError::Stream(
                    "unit control includes a seat on another side",
                ));
            }
        }
        if unit
            .active_item()
            .is_some_and(|slot| !dotaoss_core::valid_item_slot(usize::from(slot.index())))
        {
            return Err(SessionError::Stream("an active item has an invalid slot"));
        }
        if index > 0 {
            if view.units[index - 1].id == unit.id {
                return Err(SessionError::DuplicateUnit(unit.id));
            }
            if view.units[index - 1].id > unit.id {
                return Err(SessionError::UnsortedUnits);
            }
        }
        unit_limits(unit)?;
        if let Some(host) = unit.host
            && view.unit(host).is_none()
        {
            return Err(SessionError::Stream("unit host is not a visible unit"));
        }
        if let Some(action) = unit.action {
            if action.began > view.tick {
                return Err(SessionError::ActionPhaseOutOfRange(unit.id));
            }
            if action.phase == dotaoss_proto::ActionPhase::Channel {
                let elapsed = action.phase_zero.until(view.tick) / dotaoss_proto::Beat::PER_TICK;
                let over = matches!(
                    action.inflictor,
                    Some(dotaoss_proto::Inflictor::Ability(ab))
                        if elapsed > u64::from(dotaoss_core::max_channel_ticks(ab))
                );
                if unit.statuses.bits & StatusFlags::CHANNELLING == 0 || over {
                    return Err(SessionError::ChannelOutOfRange(unit.id));
                }
            }
        }
        forced_movement(unit)?;
        if let Some(slot) = unit.owner
            && statics.pick(slot).is_none()
            && !statics.is_created_seat(view, slot)
        {
            return Err(SessionError::UnknownUnitOwner {
                unit: unit.id,
                slot: slot.index(),
            });
        }
    }
    Ok(())
}

fn unit_limits(unit: &dotaoss_proto::UnitView) -> Result<(), SessionError> {
    check_limit(
        "UnitView.abilities",
        unit.abilities.len(),
        MAX_ABILITY_SLOTS,
    )?;
    check_limit(
        "UnitView.hidden_abilities",
        unit.hidden_abilities().len(),
        dotaoss_proto::limits::MAX_HIDDEN_ABILITIES,
    )?;
    check_limit("UnitView.items", unit.items.len(), HERO_ITEM_SLOTS)?;
    check_limit("UnitView.effects", unit.effects.len(), MAX_EFFECTS_PER_UNIT)?;
    check_limit(
        "UnitView.queue",
        unit.queue().len(),
        rules::MAX_QUEUED_ORDERS,
    )
}

fn forced_movement(unit: &dotaoss_proto::UnitView) -> Result<(), SessionError> {
    let Some(forced) = unit.forced else {
        return Ok(());
    };
    let has_cyclone = unit
        .effects
        .iter()
        .any(|e| dotaoss_core::lifts_as_cyclone(e.id));
    let Some(bounds) =
        dotaoss_core::forced_movement_bounds_for(forced.inflictor, forced.phase, has_cyclone)
            .or_else(|| {
                has_cyclone
                    .then(|| {
                        dotaoss_core::forced_movement_bounds(
                            dotaoss_proto::AbilityId(0),
                            forced.phase,
                            true,
                        )
                    })
                    .flatten()
            })
    else {
        return Err(SessionError::ForcedOutOfRange(unit.id));
    };
    if forced.height < dotaoss_proto::Fixed::ZERO
        || forced.height > dotaoss_proto::Fixed::from_int(bounds.max_height)
        || (bounds.needs_stun && unit.statuses.bits & StatusFlags::STUNNED == 0)
    {
        return Err(SessionError::ForcedOutOfRange(unit.id));
    }
    Ok(())
}

/// Effects naming visible units only as their casters, each running down from its full length.
fn effects(view: &WorldView) -> Result<(), SessionError> {
    for unit in &view.units {
        for effect in &unit.effects {
            if let Some(caster) = effect.caster {
                view.unit(caster)
                    .ok_or(SessionError::UnknownEffectCaster(caster))?;
            }
            if effect.time.is_some_and(|time| time.left > time.total) {
                return Err(SessionError::EffectOutOfRange(unit.id));
            }
        }
    }
    Ok(())
}

/// Combat targets are visible units or ground items; sources remain units.
fn attack_target_visible(view: &WorldView, target: EntityId) -> bool {
    view.unit(target).is_some()
        || view
            .loot
            .binary_search_by_key(&target, |loot| loot.id)
            .is_ok()
}

/// Projectiles name visible source units and target units; attack missiles can target loot.
/// each looking as no more than it shows: an attack's missile as its
/// thrower's kind of unit throws, of its side, and a spell's as its
/// inflictor alone.
fn projectiles(view: &WorldView) -> Result<(), SessionError> {
    for shot in &view.projectiles {
        if let Some(source) = shot.source {
            view.unit(source)
                .ok_or(SessionError::UnknownProjectileUnit(source))?;
        }
        if let Some(target) = shot.target
            && view.unit(target).is_none()
            && !(shot.inflictor.is_none() && attack_target_visible(view, target))
        {
            return Err(SessionError::UnknownProjectileUnit(target));
        }
        let Some(model) = shot.model else {
            continue;
        };
        let of_neutrals = matches!(model, ProjectileModel::Neutral(_));
        let source = shot.source.and_then(|id| view.unit(id));
        // A Team::Neutral unit can only throw a neutral missile, whereas a dominated ranged
        // neutral creep (Chen / Enchantress / Helm of the Dominator) fights on Radiant/Dire
        // while keeping its CreepNeutral missile model (verified by `thrown_by` when visible).
        if shot.inflictor.is_some()
            || (shot.team == Team::Neutral && !of_neutrals)
            || source.is_some_and(|unit| thrown_by(unit) != Some(model))
        {
            return Err(SessionError::Stream(
                "a missile looks as something other than what let it go",
            ));
        }
    }
    Ok(())
}

/// How a unit's attack missile looks, as the server throws it.
fn thrown_by(unit: &dotaoss_proto::UnitView) -> Option<ProjectileModel> {
    if unit.summoned_by
        == Some(dotaoss_proto::Inflictor::Ability(
            dotaoss_proto::AbilityId::SUMMON_THUNDERHIDE,
        ))
    {
        return Some(ProjectileModel::Neutral(
            dotaoss_core::NeutralKind::BigThunderLizard.id(),
        ));
    }
    dotaoss_core::projectile_model(unit.kind, unit.hero, unit.neutral_creep)
}

/// Aggro entries sorted by attacker, naming visible unit or loot targets, with timers within the
/// rules' bounds and a swing striking within its attacker's attack point.
fn aggro(view: &WorldView) -> Result<(), SessionError> {
    let unit_of = |id: EntityId| view.unit(id).ok_or(SessionError::UnknownAggroUnit(id));
    for (index, entry) in view.aggro.iter().enumerate() {
        if index > 0 && view.aggro[index - 1].unit >= entry.unit {
            return Err(SessionError::UnsortedAggro);
        }
        let unit = unit_of(entry.unit)?;
        if let Some(target) = entry.target
            && !attack_target_visible(view, target)
        {
            return Err(SessionError::UnknownAggroUnit(target));
        }
        let strike_bound = dotaoss_core::swing_ticks_bound(
            unit.attack_point,
            unit.attack_speed,
            dotaoss_proto::TickRate::DOTA,
        );
        let strikes_in_bounds = entry
            .swing
            .is_none_or(|swing| (1..=strike_bound).contains(&u64::from(swing.strike_in.count())));
        if let Some(swing) = entry.swing
            && !attack_target_visible(view, swing.target)
        {
            return Err(SessionError::UnknownAggroUnit(swing.target));
        }
        if !strikes_in_bounds
            || entry.held_for > Some(Ticks::new(rules::ORDER_AGGRO_HOLD_TICKS))
            || entry.draw_wait > Some(Ticks::new(rules::ORDER_AGGRO_COOLDOWN_TICKS))
        {
            return Err(SessionError::AggroOutOfRange(entry.unit));
        }
    }
    Ok(())
}

/// Players sorted by slot, each once: what every [`WorldView::player`] lookup relies on, so
/// it is checked before any check that looks a player up.
fn player_order(view: &WorldView) -> Result<(), SessionError> {
    ascending(
        &view.players,
        |player| player.slot.index(),
        SessionError::DuplicatePlayer,
        SessionError::UnsortedPlayers,
    )
}

fn players(statics: &MatchStatic, view: &WorldView) -> Result<(), SessionError> {
    for player in &view.players {
        if let Some(stash) = player.stash() {
            check_limit("PlayerView.stash", stash.len(), STASH_ITEM_SLOTS)?;
        }
        if let Some(kit) = player.kit() {
            check_limit("Kit.abilities", kit.abilities.len(), MAX_ABILITY_SLOTS)?;
            check_limit("Kit.items", kit.items.len(), HERO_ITEM_SLOTS)?;
            if kit.max_hp < 0 || kit.max_mana < 0 {
                return Err(SessionError::Stream("a fallen hero has a negative maximum"));
            }
            if let Some(recap) = &kit.recap {
                death_recap(player.respawn_left, recap)?;
            }
        }
        check_limit(
            "OwnPlayerView.neutral_offers",
            player.neutral_offers().len(),
            dotaoss_proto::limits::MAX_NEUTRAL_TIERS,
        )?;
        for offer in player.neutral_offers() {
            check_limit(
                "NeutralOfferView.artifacts",
                offer.artifacts.len(),
                dotaoss_proto::limits::MAX_NEUTRAL_ARTIFACTS,
            )?;
            check_limit(
                "NeutralOfferView.enchantments",
                offer.enchantments.len(),
                dotaoss_proto::limits::MAX_NEUTRAL_ENCHANTMENTS,
            )?;
        }
    }
    let known = |slot| view.player(slot).is_some();
    let sorted = view
        .talents
        .windows(2)
        .all(|pair| pair[0].slot < pair[1].slot);
    if !sorted || !view.talents.iter().all(|told| known(told.slot)) {
        return Err(SessionError::UnsortedTalents);
    }
    // A seat channels one scroll at a time on `view.teleports`; fogless extra rows must also
    // reference known seats.
    let one_each = view.teleports.iter().enumerate().all(|(at, told)| {
        known(told.slot) && view.teleports[..at].iter().all(|o| o.slot != told.slot)
    });
    let extra_known = view.later.iter().all(|fact| match fact {
        dotaoss_proto::LaterFact::ExtraTeleport(told) => known(told.slot),
        _ => true,
    });
    if !one_each || !extra_known {
        return Err(SessionError::InvalidTeleports);
    }
    roster_rows(statics, view)
}

/// A death recap that adds up the way the server's kill cam makes it: told only while its hero
/// lies dead, no negative damage, the types adding to the total, the rows most damaging first
/// each holding what its parts sum to and all together within the total, the entries most
/// damaging first.
fn death_recap(respawn_left: Ticks, recap: &dotaoss_proto::DeathRecap) -> Result<(), SessionError> {
    let refuse = |why| Err(SessionError::Stream(why));
    if respawn_left.is_zero() {
        return refuse("a death recap is told of a hero that stands");
    }
    check_limit(
        "DeathRecap.rows",
        recap.rows.len(),
        dotaoss_proto::MAX_RECAP_ROWS,
    )?;
    if recap.physical < 0 || recap.magical < 0 || recap.pure < 0 {
        return refuse("a death recap has negative damage");
    }
    let by_type = [recap.physical, recap.magical, recap.pure]
        .into_iter()
        .try_fold(0i32, i32::checked_add);
    if by_type != Some(recap.total) {
        return refuse("a death recap's damage by type does not add up to its total");
    }
    let mut shown = 0i32;
    for pair in recap.rows.windows(2) {
        if pair[0].total < pair[1].total {
            return refuse("a death recap lists its sources out of order");
        }
    }
    for row in &recap.rows {
        check_limit(
            "RecapRow.entries",
            row.entries.len(),
            dotaoss_proto::MAX_RECAP_ENTRIES,
        )?;
        let listed = row
            .entries
            .iter()
            .try_fold(row.attack, |sum, entry| sum.checked_add(entry.damage));
        let ordered = row
            .entries
            .windows(2)
            .all(|pair| pair[0].damage >= pair[1].damage);
        let positive = row.attack >= 0 && row.entries.iter().all(|entry| entry.damage > 0);
        if row
            .entries
            .iter()
            .any(|entry| matches!(entry.source, dotaoss_proto::Inflictor::MapRule(_)))
        {
            return refuse("a death recap entry names a map rule rather than an ability or item");
        }
        if !positive || listed.is_none_or(|listed| listed > row.total) || !ordered {
            return refuse("a death recap row does not add up");
        }
        shown = shown.saturating_add(row.total);
    }
    if shown > recap.total {
        return refuse("a death recap lists more damage than it took");
    }
    Ok(())
}

/// Every pick of the roster has its row, as picked; a row of a seat the
/// roster lacks only in a match with cheats on, where `-createhero` gives a
/// created hero a seat of its own.
fn roster_rows(statics: &MatchStatic, view: &WorldView) -> Result<(), SessionError> {
    for player in &view.players {
        let Some(pick) = statics.pick(player.slot) else {
            if statics.is_created_seat(view, player.slot) {
                continue;
            }
            return Err(SessionError::UnknownRosterPlayer(player.slot.index()));
        };
        let mutable = statics.metadata().cheats
            && matches!(player.team, Team::Radiant | Team::Dire)
            && dotaoss_core::hero_def(player.hero).is_some();
        if player.team != pick.team && !mutable {
            return Err(SessionError::WrongRosterTeam {
                slot: player.slot.index(),
                actual: player.team,
                expected: pick.team,
            });
        }
        if player.hero != pick.hero && !mutable {
            return Err(SessionError::WrongRosterHero {
                slot: player.slot.index(),
                actual: player.hero,
                expected: pick.hero,
            });
        }
    }
    for pick in statics.roster() {
        if view.player(pick.slot).is_none() {
            return Err(SessionError::MissingRosterPlayer(pick.slot.index()));
        }
    }
    Ok(())
}

fn felled_trees(static_tree_count: usize, view: &WorldView) -> Result<(), SessionError> {
    for index in &view.felled_trees {
        if usize::try_from(*index).map_or(true, |index| index >= static_tree_count) {
            return Err(SessionError::InvalidFelledTree(*index));
        }
    }
    Ok(())
}

fn own_state(owner: Owner, hero: Option<HeroId>, view: &WorldView) -> Result<(), SessionError> {
    let player = view
        .player(owner.slot)
        .ok_or(SessionError::MissingOwnPlayer(owner.slot.index()))?;
    if player.gold().is_none() {
        return Err(SessionError::MissingOwnGold);
    }
    let stash_items = player.stash().ok_or(SessionError::MissingOwnStash)?.len();
    // A dead hero stands nowhere: its handle stays, its kit tells what it
    // carries.
    let dead = !player.respawn_left.is_zero();
    let body_items = if let Some(id) = player.unit.filter(|_| !dead) {
        match view.unit(id) {
            Some(unit) => {
                if unit.kind != UnitKind::Hero
                    || unit.team != owner.team
                    || unit.owner != Some(owner.slot)
                    || hero.is_some_and(|hero| unit.hero != Some(hero))
                {
                    return Err(SessionError::InvalidOwnHero(id));
                }
                unit.items.len()
            }
            // Primal Split leaves a live hero's handle on the scoreboard while its spirits
            // carry its controls. A spirit's kill timer witnesses the substitution.
            None if view.units.iter().any(|body| {
                body.team == owner.team
                    && body.owner == Some(owner.slot)
                    && body.effects.iter().any(|effect| {
                        effect.id == dotaoss_proto::EffectId::TIMED_LIFE
                            && effect.inflictor
                                == Some(dotaoss_proto::Inflictor::Ability(
                                    dotaoss_proto::AbilityId::PRIMAL_SPLIT,
                                ))
                    })
            }) =>
            {
                0
            }
            None => return Err(SessionError::MissingOwnHero(id)),
        }
    } else {
        if let Some(id) = player.unit
            && view.unit(id).is_some()
        {
            return Err(SessionError::InvalidOwnHero(id));
        }
        player.kit().map_or(0, |kit| kit.items.len())
    };
    own_hero_claims(owner, view, player.unit, player.hero)?;
    let mut courier_items = 0;
    if let Some(courier) = own_courier(owner, view, player.courier_respawn_left())? {
        courier_items = courier.items.len();
        check_limit("own courier items", courier_items, COURIER_ITEM_SLOTS)?;
    }
    check_limit(
        "own hero, stash, and courier item slots",
        body_items
            .saturating_add(stash_items)
            .saturating_add(courier_items),
        OWN_ITEM_SLOTS,
    )
}

fn own_hero_claims(
    owner: Owner,
    view: &WorldView,
    scoreboard: Option<EntityId>,
    hero: HeroId,
) -> Result<(), SessionError> {
    for unit in &view.units {
        if unit.kind == UnitKind::Hero
            && unit.owner == Some(owner.slot)
            && Some(unit.id) != scoreboard
            && !(unit.team == owner.team
                && (is_illusion(unit)
                    || (unit.hero == Some(hero)
                        && dotaoss_core::admission::clone_body(view, unit))))
        {
            return Err(SessionError::AmbiguousOwnHero {
                scoreboard,
                visible: unit.id,
            });
        }
    }
    Ok(())
}

fn is_illusion(unit: &dotaoss_proto::UnitView) -> bool {
    unit.effects
        .iter()
        .any(|effect| effect.id == dotaoss_proto::EffectId::ILLUSION)
}

fn own_courier(
    owner: Owner,
    view: &WorldView,
    respawn_left: Option<Ticks>,
) -> Result<Option<&dotaoss_proto::UnitView>, SessionError> {
    if respawn_left == Some(Ticks::ZERO) {
        return Err(SessionError::Stream(
            "dead courier respawn wait must be positive",
        ));
    }
    let mut courier: Option<&dotaoss_proto::UnitView> = None;
    for unit in &view.units {
        if !owner.owns_courier(unit) {
            continue;
        }
        if respawn_left.is_some() {
            return Err(SessionError::Stream(
                "own courier stands while its respawn wait is running",
            ));
        }
        if let Some(first) = courier {
            return Err(SessionError::AmbiguousOwnCourier {
                first: first.id,
                second: unit.id,
            });
        }
        courier = Some(unit);
    }
    Ok(courier)
}

/// Every position difference to a previously visible unit (sorted by `EntityId`) must fit the wire
/// vector type.
pub fn position_deltas(
    previous: impl IntoIterator<Item = (EntityId, Vec2)>,
    view: &WorldView,
) -> Result<(), SessionError> {
    let mut prev = previous.into_iter().peekable();
    for unit in &view.units {
        while prev.peek().is_some_and(|&(id, _)| id < unit.id) {
            prev.next();
        }
        if let Some(&(id, old)) = prev.peek()
            && id == unit.id
        {
            if unit.pos.x.checked_sub(old.x).is_none() || unit.pos.y.checked_sub(old.y).is_none() {
                return Err(SessionError::PositionDeltaOverflow(unit.id));
            }
            prev.next();
        }
    }
    Ok(())
}

fn snapshot_positions(cells: u32, view: &WorldView) -> Result<(), SessionError> {
    let map = RawExtent::map(cells);
    let flight = map.widened(PROJECTILE_MAP_MARGIN);
    validate_positions("WorldView.units", view.units.iter().map(|u| u.pos), map)?;
    validate_positions(
        "WorldView.projectiles",
        view.projectiles.iter().map(|p| p.pos),
        flight,
    )?;
    validate_positions(
        "WorldView.planted_trees",
        view.planted_trees.iter().map(|t| t.pos),
        map,
    )?;
    validate_positions("WorldView.loot", view.loot.iter().map(|l| l.pos), map)?;
    validate_positions("WorldView.runes", view.runes.iter().map(|r| r.pos), map)?;
    validate_positions(
        "WorldView.portals",
        view.portals.iter().flat_map(|p| [p.entry, p.exit]),
        map,
    )?;
    validate_positions("WorldView.sights", view.sights.iter().map(|s| s.at), map)?;
    validate_positions(
        "WorldView.teleports",
        view.teleports.iter().map(|t| t.destination),
        map,
    )?;
    validate_positions(
        "WorldView.later.ExtraTeleport",
        view.later.iter().filter_map(|fact| match fact {
            dotaoss_proto::LaterFact::ExtraTeleport(t) => Some(t.destination),
            _ => None,
        }),
        map,
    )?;
    validate_positions(
        "WorldView.predicted_power_rune",
        view.predicted_power_rune,
        map,
    )?;
    validate_positions(
        "WorldView.relocate_warnings",
        view.relocate_warnings.iter().map(|r| r.destination),
        map,
    )?;
    validate_positions(
        "WorldView.scans",
        view.scans
            .iter()
            .flat_map(|scan| scan.radars.iter().map(|radar| radar.at)),
        map,
    )?;
    Ok(())
}

fn restoration_reports(events: &[EventKind]) -> Result<(), SessionError> {
    assert!(events.len() <= MAX_EVENTS_PER_BATCH);
    for event in events {
        if let EventKind::Healed { amount, mana, .. } = *event {
            for (channel, amount) in [("health", amount), ("mana", mana)] {
                if !(0..=MAX_RESTORATION_REPORT).contains(&amount) {
                    return Err(SessionError::RestorationReport { channel, amount });
                }
            }
        }
    }
    Ok(())
}

/// Validates a standalone [`WorldView`] snapshot against structural bounds,
/// handle ordering, reference integrity, and fog-of-war privacy withholding.
pub fn validate_snapshot(view: &WorldView) -> Result<(), SessionError> {
    snapshot_limits(view)?;
    scans(view)?;
    ascending(
        &view.units,
        |unit| unit.id,
        SessionError::DuplicateUnit,
        SessionError::UnsortedUnits,
    )?;
    for unit in &view.units {
        unit_limits(unit)?;
    }
    for player in &view.players {
        check_limit(
            "OwnPlayerView.neutral_offers",
            player.neutral_offers().len(),
            dotaoss_proto::limits::MAX_NEUTRAL_TIERS,
        )?;
        for offer in player.neutral_offers() {
            check_limit(
                "NeutralOfferView.artifacts",
                offer.artifacts.len(),
                dotaoss_proto::limits::MAX_NEUTRAL_ARTIFACTS,
            )?;
            check_limit(
                "NeutralOfferView.enchantments",
                offer.enchantments.len(),
                dotaoss_proto::limits::MAX_NEUTRAL_ENCHANTMENTS,
            )?;
        }
    }
    player_order(view)?;
    seen_by(view)?;
    withheld(view, |_| false, false)?;
    aggro(view)?;
    effects(view)?;
    projectiles(view)?;
    dynamic_handles(view)
}

fn lairs(expect: &Expect<'_>, view: &WorldView) -> Result<(), SessionError> {
    let metadata = expect.statics.metadata();
    let map = dotaoss_core::map_of(metadata.map);
    let mut previous_map_lair = None;
    let mut seen_tormentor = false;
    for lair in &view.lairs {
        if lair.objective == dotaoss_proto::ObjectiveKind::Tormentor {
            if seen_tormentor
                || lair.lair != 0
                || !metadata
                    .objectives
                    .has(dotaoss_proto::ObjectiveKind::Tormentor)
            {
                return Err(SessionError::LairOutOfRange(lair.lair));
            }
            seen_tormentor = true;
        } else {
            if seen_tormentor
                || !map.lairs.get(usize::from(lair.lair)).is_some_and(|def| {
                    def.objective == lair.objective && metadata.objectives.has(def.objective)
                })
            {
                return Err(SessionError::LairOutOfRange(lair.lair));
            }
            if previous_map_lair.is_some_and(|p| p >= lair.lair) {
                return Err(SessionError::Stream(
                    "lair records are not strictly sorted by map index",
                ));
            }
            previous_map_lair = Some(lair.lair);
        }
        if lair
            .fell_at
            .is_some_and(|tick| tick > view.game_tick(metadata.pregame_ticks))
        {
            return Err(SessionError::LairTimeOutOfRange(lair.lair));
        }
        if lair.fell_at.is_some() != (lair.falls != 0) {
            return Err(SessionError::Stream("lair fall count and time disagree"));
        }
        if view.viewer.is_some_and(|team| match team {
            Team::Radiant => lair.alive_known_by.dire,
            Team::Dire => lair.alive_known_by.radiant,
            Team::Neutral | Team::Demo => lair.alive_known_by.radiant || lair.alive_known_by.dire,
        }) {
            return Err(SessionError::LairAudience(lair.lair));
        }
    }
    Ok(())
}

#[cfg(test)]
mod leak_tests {
    use super::*;
    use dotaoss_proto::{
        AbilityId, AbilityView, Aim, Angle, Attributes, BackpackView, CastRates, CooldownView,
        CourierView, CreepScore, DenyEligibility, Disassembly, Fixed, GlyphView, HeroUpgrades,
        ItemId, ItemSlot, ItemView, Kit, MatchClock, NeutralEquipmentView, NeutralOfferView,
        ObjectiveKind, Order, OrderDelayView, OwnAbilityView, OwnItemView, OwnNeutralView,
        OwnPlayerView, OwnUnitView, PlayerView, RuneKind, SightView, SlotId, StatPanelView,
        StockView, TalentView, Talents, UnitUpgrades, UnitView, Vec2,
    };

    fn sample_bottle(own: bool, slot: SlotId) -> ItemView {
        ItemView {
            id: ItemId::BOTTLE,
            level: 1,
            charges: Some(3),
            mode: None,
            aim: None,
            owner: slot,
            dispenser: None,
            rune: None,
            expires_in: None,
            on: None,
            own: own.then(OwnItemView::default),
        }
    }

    fn sample_ability(own: bool) -> AbilityView {
        AbilityView {
            id: AbilityId::MEAT_HOOK,
            level: own.then_some(1),
            max_level: 4,
            aim: Aim::Point,
            passive: false,
            on: false,
            own: own.then(|| OwnAbilityView {
                mana_cost: 110,
                range: Some(1300),
                enabled: true,
                ..OwnAbilityView::default()
            }),
        }
    }

    fn base_unit(idx: u32, team: Team, slot: SlotId) -> UnitView {
        let own = team == Team::Radiant;
        UnitView {
            activity: Default::default(),
            objective_ready: None,
            barriers: Vec::new(),
            id: EntityId::new(idx, 1),
            kind: UnitKind::Hero,
            team,
            pos: Vec2::from_ints(500, 500),
            facing: Angle::default(),
            hp: 600,
            max_hp: 600,
            mana: 300,
            max_mana: 300,
            move_speed: Fixed::from_int(300),
            attack_damage: 50,
            attack_damage_min: 50,
            attack_damage_max: 50,
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            attack_range: Fixed::from_int(150),
            attack_time: dotaoss_proto::GameSpan::from_millis(1700),
            attack_point: dotaoss_proto::GameSpan::from_millis(300),
            attack_speed: Fixed::from_int(100),
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            collision: Fixed::from_int(24),
            bound: Fixed::from_int(24),
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: Some(HeroId::PUDGE),
            owner: Some(slot),
            level: 1,
            look: 0,
            upgrades: UnitUpgrades::default(),
            abilities: vec![sample_ability(own)],
            items: vec![Some(sample_bottle(own, slot))],
            effects: Vec::new(),
            town_portal: None,
            neutral_creep: None,
            action: None,
            seen_by: None,
            hit_health: None,
            vision_grant: None,
            gathering: None,
            lit_for: None,
            forced: None,
            creep_tier: None,
            is_illusion: false,
            neutral: None,
            host: None,
            template: None,
            summoned_by: None,
            own: own.then(|| OwnUnitView {
                vision_radius: Fixed::from_int(1800),
                true_sight_radius: Fixed::ZERO,
                ..OwnUnitView::default()
            }),
        }
    }

    fn base_player(slot: SlotId, team: Team, unit: EntityId) -> PlayerView {
        let own = team == Team::Radiant;
        PlayerView {
            slot,
            team,
            hero: HeroId::PUDGE,
            unit: Some(unit),
            level: 1,
            kills: 0,
            deaths: 0,
            assists: 0,
            respawn_left: Ticks::ZERO,
            seen_at: Some(Tick::new(1)),
            bought_back_at: None,
            abandoned: false,
            connected: true,
            own: own.then(|| OwnPlayerView {
                gold: 600,
                net_worth: 600,
                stash: Some(vec![None; 6]),
                ..OwnPlayerView::default()
            }),
        }
    }

    fn clean_view() -> WorldView {
        let r_unit = base_unit(1, Team::Radiant, SlotId::of::<0>());
        let d_unit = base_unit(2, Team::Dire, SlotId::of::<1>());
        WorldView {
            tick: Tick::new(10),
            viewer: Some(Team::Radiant),
            clock: MatchClock {
                game: 10,
                paused: false,
                day: Ticks::new(10),
                light: None,
            },
            players: vec![
                base_player(SlotId::of::<0>(), Team::Radiant, r_unit.id),
                base_player(SlotId::of::<1>(), Team::Dire, d_unit.id),
            ],
            units: vec![r_unit, d_unit],
            ..Default::default()
        }
    }

    fn empty_kit() -> Kit {
        Kit {
            abilities: Vec::new(),
            items: Vec::new(),
            town_portal: None,
            sellable_slots: 0,
            reincarnating: false,
            neutral: None,
            max_hp: 0,
            max_mana: 0,
            recap: None,
        }
    }

    fn sound_recap() -> dotaoss_proto::DeathRecap {
        use dotaoss_proto::{
            AbilityId, DeathRecap, Inflictor, RecapAttacker, RecapEntry, RecapKiller, RecapRow,
        };
        let hero = RecapAttacker::Hero(HeroId::PUDGE);
        DeathRecap {
            fell_at: Tick::new(9),
            killer: RecapKiller {
                attacker: hero,
                player: Some(SlotId::of::<1>()),
                level: 7,
            },
            rows: vec![
                RecapRow {
                    attacker: hero,
                    attack: 100,
                    entries: vec![
                        RecapEntry {
                            source: Inflictor::Ability(AbilityId::DRAGON_SLAVE),
                            damage: 80,
                        },
                        RecapEntry {
                            source: Inflictor::Ability(AbilityId::LIGHT_STRIKE_ARRAY),
                            damage: 20,
                        },
                    ],
                    total: 200,
                },
                RecapRow {
                    attacker: RecapAttacker::Unit {
                        kind: UnitKind::Tower,
                        neutral: None,
                        tier: None,
                    },
                    attack: 50,
                    entries: Vec::new(),
                    total: 50,
                },
            ],
            physical: 150,
            magical: 100,
            pure: 0,
            total: 250,
        }
    }

    fn refused_recap(
        respawn_left: u32,
        edit: impl FnOnce(&mut dotaoss_proto::DeathRecap),
    ) -> String {
        let mut recap = sound_recap();
        edit(&mut recap);
        match death_recap(Ticks::new(respawn_left), &recap) {
            Err(SessionError::Stream(why)) => why.to_owned(),
            other => panic!("the recap was meant to be refused, got {other:?}"),
        }
    }

    #[test]
    fn death_recap_accepts_one_that_adds_up_for_a_hero_that_lies_dead() {
        assert_eq!(death_recap(Ticks::new(30), &sound_recap()), Ok(()));
    }

    #[test]
    fn death_recap_is_refused_for_a_hero_that_stands() {
        assert_eq!(
            refused_recap(0, |_| {}),
            "a death recap is told of a hero that stands"
        );
    }

    #[test]
    fn death_recap_is_refused_when_damage_by_type_misses_the_total() {
        assert_eq!(
            refused_recap(30, |recap| recap.pure = 1),
            "a death recap's damage by type does not add up to its total"
        );
    }

    #[test]
    fn death_recap_is_refused_with_negative_damage() {
        assert_eq!(
            refused_recap(30, |recap| {
                recap.physical = 260;
                recap.magical = -10;
            }),
            "a death recap has negative damage"
        );
    }

    #[test]
    fn death_recap_is_refused_with_its_sources_out_of_order() {
        assert_eq!(
            refused_recap(30, |recap| recap.rows.reverse()),
            "a death recap lists its sources out of order"
        );
    }

    #[test]
    fn death_recap_is_refused_for_a_row_that_lists_more_than_it_dealt() {
        assert_eq!(
            refused_recap(30, |recap| recap.rows[0].total = 150),
            "a death recap row does not add up"
        );
    }

    #[test]
    fn death_recap_is_refused_with_its_entries_out_of_order() {
        assert_eq!(
            refused_recap(30, |recap| recap.rows[0].entries.reverse()),
            "a death recap row does not add up"
        );
    }

    #[test]
    fn death_recap_is_refused_when_its_rows_list_more_than_it_took() {
        assert_eq!(
            refused_recap(30, |recap| {
                recap.physical = 100;
                recap.total = 200;
            }),
            "a death recap lists more damage than it took"
        );
    }

    #[test]
    fn death_recap_is_refused_when_an_entry_names_a_map_rule() {
        assert_eq!(
            refused_recap(30, |recap| {
                recap.rows[0].entries[0].source =
                    dotaoss_proto::Inflictor::MapRule(dotaoss_proto::MapRuleSource::FountainAura);
            }),
            "a death recap entry names a map rule rather than an ability or item"
        );
    }

    type LeakCase = (&'static str, fn(&mut WorldView));

    #[test]
    fn validate_snapshot_rejects_unsorted_players_before_privacy_lookups() {
        let mut bad = clean_view();
        bad.players.swap(0, 1);
        bad.players[0].set_gold(Some(600));
        assert_eq!(validate_snapshot(&bad), Err(SessionError::UnsortedPlayers));
    }

    #[test]
    fn validate_snapshot_rejects_a_repeated_player() {
        let mut bad = clean_view();
        bad.players[1].slot = SlotId::of::<0>();
        assert_eq!(
            validate_snapshot(&bad),
            Err(SessionError::DuplicatePlayer(0))
        );
    }

    #[test]
    fn validate_snapshot_rejects_enemy_player_leaks_with_exact_message() {
        let clean = clean_view();
        assert_eq!(validate_snapshot(&clean), Ok(()));
        let expected = Err(SessionError::Stream(
            "a side's view tells what the other side keeps to itself",
        ));
        let cases: [LeakCase; 15] = [
            ("enemy.own.default", |v| {
                v.players[1].own = Some(OwnPlayerView::default());
            }),
            ("enemy.own.xp", |v| {
                v.players[1].own = Some(OwnPlayerView {
                    xp: 120,
                    ..OwnPlayerView::default()
                });
            }),
            ("enemy.own.gold", |v| {
                v.players[1].own = Some(OwnPlayerView {
                    gold: 600,
                    ..OwnPlayerView::default()
                });
            }),
            ("enemy.own.reliable_gold", |v| {
                v.players[1].own = Some(OwnPlayerView {
                    reliable_gold: 100,
                    ..OwnPlayerView::default()
                });
            }),
            ("enemy.own.net_worth", |v| {
                v.players[1].own = Some(OwnPlayerView {
                    net_worth: 600,
                    ..OwnPlayerView::default()
                });
            }),
            ("enemy.own.creep_score", |v| {
                v.players[1].own = Some(OwnPlayerView {
                    creep_score: CreepScore {
                        last_hits: 1,
                        denies: 0,
                    },
                    ..OwnPlayerView::default()
                });
            }),
            ("enemy.own.buyback", |v| {
                v.players[1].own = Some(OwnPlayerView {
                    buyback: dotaoss_proto::BuybackView::default(),
                    ..OwnPlayerView::default()
                });
            }),
            ("enemy.own.backpack", |v| {
                v.players[1].own = Some(OwnPlayerView {
                    backpack: BackpackView::default(),
                    ..OwnPlayerView::default()
                });
            }),
            ("enemy.own.upgrades", |v| {
                v.players[1].own = Some(OwnPlayerView {
                    upgrades: HeroUpgrades::default(),
                    ..OwnPlayerView::default()
                });
            }),
            ("enemy.own.stash", |v| {
                v.players[1].own = Some(OwnPlayerView {
                    stash: Some(vec![None; 6]),
                    ..OwnPlayerView::default()
                });
            }),
            ("enemy.own.kit", |v| {
                v.players[1].own = Some(OwnPlayerView {
                    kit: Some(empty_kit()),
                    ..OwnPlayerView::default()
                });
            }),
            ("enemy.own.kit_mana", |v| {
                v.players[1].own = Some(OwnPlayerView {
                    kit_mana: Some(150),
                    ..OwnPlayerView::default()
                });
            }),
            ("enemy.own.courier_bag", |v| {
                v.players[1].own = Some(OwnPlayerView {
                    courier_bag: Some(vec![None; 6]),
                    ..OwnPlayerView::default()
                });
            }),
            ("enemy.own.courier_respawn_left", |v| {
                v.players[1].own = Some(OwnPlayerView {
                    courier_respawn_left: Some(Ticks::new(30)),
                    ..OwnPlayerView::default()
                });
            }),
            ("enemy.own.neutral_offers", |v| {
                v.players[1].own = Some(OwnPlayerView {
                    neutral_offers: vec![NeutralOfferView::default()],
                    ..OwnPlayerView::default()
                });
            }),
        ];
        for (label, mutate) in cases {
            let mut bad = clean.clone();
            mutate(&mut bad);
            assert_eq!(validate_snapshot(&bad), expected, "case {label}");
        }
    }

    fn enemy_talent(
        may_learn: Option<Talents>,
        may_learn_attribute_bonus: Option<bool>,
    ) -> TalentView {
        TalentView {
            slot: SlotId::of::<1>(),
            learned: Talents { bits: 0 },
            attribute_bonus: 0,
            may_learn,
            may_learn_attribute_bonus,
        }
    }

    #[test]
    fn an_enemy_buyback_tick_and_glyph_activity_are_public_but_charge_and_cooldown_are_private() {
        for (ready_after, charges, allowed) in [
            (None, None, true),
            (Some(Ticks::ZERO), None, false),
            (None, Some(2), false),
        ] {
            let mut view = clean_view();
            view.tick = Tick::new(20);
            view.players[1].bought_back_at = Some(Tick::new(7));
            view.glyphs.push(GlyphView {
                team: Team::Dire,
                active_for: Ticks::ZERO,
                ready_after,
                charges,
            });
            let expected = if allowed {
                Ok(())
            } else {
                Err(SessionError::Stream(
                    "a side's view tells what the other side keeps to itself",
                ))
            };
            assert_eq!(validate_snapshot(&view), expected);
        }
    }

    #[test]
    fn a_missile_that_looks_as_something_other_than_what_let_it_go_is_refused() {
        use dotaoss_proto::{AbilityId, Angle, Inflictor, ProjectileModel, ProjectileView, Vec2};
        let shot = |team, inflictor, model| ProjectileView {
            id: EntityId::new(40, 0),
            pos: Vec2::from_ints(5000, 5000),
            facing: Angle::default(),
            team,
            source: None,
            target: None,
            inflictor,
            seen_by: None,
            model,
            disjointable: false,
            homing: false,
        };
        let creep = Some(ProjectileModel::RangedCreep);
        let spell = Some(Inflictor::Ability(AbilityId::REQUIEM));
        for (missile, lost) in [
            (shot(Team::Dire, None, creep), false),
            (shot(Team::Dire, spell, None), false),
            (shot(Team::Dire, spell, creep), true),
            (shot(Team::Neutral, None, creep), true),
        ] {
            let mut view = clean_view();
            view.projectiles.push(missile);
            let expected = if lost {
                Err(SessionError::Stream(
                    "a missile looks as something other than what let it go",
                ))
            } else {
                Ok(())
            };
            assert_eq!(validate_snapshot(&view), expected, "{missile:?}");
        }
    }

    #[test]
    fn validate_snapshot_rejects_enemy_world_leaks_with_exact_message() {
        let clean = clean_view();
        let expected = Err(SessionError::Stream(
            "a side's view tells what the other side keeps to itself",
        ));
        let cases: [LeakCase; 13] = [
            ("enemy.order_delays", |v| {
                v.order_delays.push(OrderDelayView {
                    slot: SlotId::of::<1>(),
                    ticks: Ticks::new(1),
                    settled: None,
                })
            }),
            ("enemy.stock", |v| {
                v.stock.push(StockView {
                    team: Team::Dire,
                    item: ItemId::OBSERVER_WARD,
                    left: 2,
                    restock_left: Ticks::ZERO,
                })
            }),
            ("enemy.scans", |v| {
                v.scans.push(dotaoss_proto::ScanView {
                    team: Team::Dire,
                    charges: 1,
                    next_charge_in: None,
                    radars: Vec::new(),
                })
            }),
            ("enemy.sights", |v| {
                v.sights.push(SightView {
                    team: Team::Dire,
                    at: Vec2::from_ints(500, 500),
                    radius: 400,
                    until: Tick::new(100),
                    flying: true,
                    true_sight: Fixed::ZERO,
                })
            }),
            ("enemy.later.reserved", |v| {
                v.later.push(dotaoss_proto::LaterFact::Reserved);
            }),
            ("enemy.later.extra_teleport", |v| {
                v.later.push(dotaoss_proto::LaterFact::ExtraTeleport(
                    dotaoss_proto::TeleportView {
                        slot: SlotId::of::<1>(),
                        team: Team::Dire,
                        building: EntityId::new(9, 1),
                        destination: Vec2::from_ints(500, 500),
                        ticks_left: Ticks::new(30),
                        ticks_total: Ticks::new(90),
                    },
                ));
            }),
            ("enemy.later.aoe_bonus", |v| {
                v.later.push(dotaoss_proto::LaterFact::AoeBonus {
                    unit: EntityId::new(2, 1),
                    team: Team::Dire,
                    units: Fixed::from_int(75),
                    pct: 0,
                });
            }),
            ("enemy.later.hidden_channel", |v| {
                v.later.push(dotaoss_proto::LaterFact::ChannelTotal {
                    unit: EntityId::new(999, 1),
                    total: Ticks::new(90),
                    resisted_by: None,
                });
            }),
            ("enemy.later.hidden_resisted_channel_target", |v| {
                let visible_unit = v.units[0].id;
                v.later.push(dotaoss_proto::LaterFact::ChannelTotal {
                    unit: visible_unit,
                    total: Ticks::new(83),
                    resisted_by: Some(EntityId::new(999, 1)),
                });
            }),
            ("enemy.glyph.ready_after", |v| {
                v.glyphs.push(GlyphView {
                    team: Team::Dire,
                    active_for: Ticks::ZERO,
                    ready_after: Some(Ticks::new(100)),
                    charges: None,
                })
            }),
            ("enemy.talents.fogged", |v| {
                v.players[1].unit = None;
                v.talents.push(enemy_talent(None, None));
            }),
            ("enemy.talents.may_learn", |v| {
                v.talents
                    .push(enemy_talent(Some(Talents { bits: 1 }), None))
            }),
            ("enemy.talents.may_learn_attr", |v| {
                v.talents.push(enemy_talent(None, Some(true)))
            }),
        ];
        // Control: visible opposing hero's learned talents without `may_learn*` are valid.
        let mut with_enemy_learned = clean.clone();
        with_enemy_learned.talents.push(TalentView {
            learned: Talents { bits: 0b101 },
            attribute_bonus: 2,
            ..enemy_talent(None, None)
        });
        assert_eq!(validate_snapshot(&with_enemy_learned), Ok(()));
        for (label, mutate) in cases {
            let mut bad = clean.clone();
            mutate(&mut bad);
            assert_eq!(validate_snapshot(&bad), expected, "case {label}");
        }
    }

    #[test]
    fn validate_snapshot_rejects_every_own_field_on_enemy_unit_ability_item_and_neutral() {
        let clean = clean_view();
        let expected = Err(SessionError::Stream(
            "a side's view tells what the other side keeps to itself",
        ));
        let cd = Some(CooldownView {
            left: Ticks::new(30),
            total: Ticks::new(60),
        });
        let cases: [LeakCase; 36] = [
            // OwnUnitView (every field)
            ("enemy.unit.own.vision_radius", |v| {
                v.units[1].own = Some(OwnUnitView {
                    vision_radius: Fixed::from_int(1800),
                    ..OwnUnitView::default()
                });
            }),
            ("enemy.unit.own.true_sight_radius", |v| {
                v.units[1].own = Some(OwnUnitView {
                    true_sight_radius: Fixed::from_int(900),
                    ..OwnUnitView::default()
                });
            }),
            ("enemy.unit.own.queue", |v| {
                v.units[1].own = Some(OwnUnitView {
                    queue: vec![Order::Move {
                        target: dotaoss_proto::NavTarget::None,
                    }],
                    ..OwnUnitView::default()
                });
            }),
            ("enemy.unit.own.hidden_abilities", |v| {
                v.units[1].own = Some(OwnUnitView {
                    hidden_abilities: vec![sample_ability(false)],
                    ..OwnUnitView::default()
                });
            }),
            ("enemy.unit.own.ability_layout_epoch", |v| {
                v.units[1].own = Some(OwnUnitView {
                    ability_layout_epoch: 1,
                    ..OwnUnitView::default()
                });
            }),
            ("enemy.unit.own.active_item", |v| {
                v.units[1].own = Some(OwnUnitView {
                    active_item: Some(ItemSlot::of::<0>()),
                    ..OwnUnitView::default()
                });
            }),
            ("enemy.unit.own.controllable_by", |v| {
                v.units[1].own = Some(OwnUnitView {
                    controllable_by: Some(1),
                    ..OwnUnitView::default()
                });
            }),
            ("enemy.unit.own.deny", |v| {
                v.units[1].own = Some(OwnUnitView {
                    deny: Some(DenyEligibility::AnyAlly),
                    ..OwnUnitView::default()
                });
            }),
            ("enemy.unit.own.rates", |v| {
                v.units[1].own = Some(OwnUnitView {
                    rates: CastRates {
                        cooldown_bp: 9000,
                        item_cooldown_bp: 10000,
                        mana_cost_bp: 10000,
                    },
                    ..OwnUnitView::default()
                });
            }),
            ("enemy.unit.own.panel", |v| {
                v.units[1].own = Some(OwnUnitView {
                    panel: Some(StatPanelView::default()),
                    ..OwnUnitView::default()
                });
            }),
            ("enemy.unit.own.courier", |v| {
                v.units[1].own = Some(OwnUnitView {
                    courier: Some(CourierView::default()),
                    ..OwnUnitView::default()
                });
            }),
            // OwnAbilityView (every field, including range!) + AbilityView.level
            ("enemy.ability.level", |v| {
                v.units[1].abilities[0].level = Some(1);
            }),
            ("enemy.ability.own.cooldown", |v| {
                v.units[1].abilities[0].own = Some(OwnAbilityView {
                    cooldown: Some(CooldownView {
                        left: Ticks::new(30),
                        total: Ticks::new(60),
                    }),
                    ..OwnAbilityView::default()
                });
            }),
            ("enemy.ability.own.mana_cost", |v| {
                v.units[1].abilities[0].own = Some(OwnAbilityView {
                    mana_cost: 110,
                    ..OwnAbilityView::default()
                });
            }),
            ("enemy.ability.own.range", |v| {
                v.units[1].abilities[0].own = Some(OwnAbilityView {
                    range: Some(1300),
                    ..OwnAbilityView::default()
                });
            }),
            ("enemy.ability.own.learnable", |v| {
                v.units[1].abilities[0].own = Some(OwnAbilityView {
                    learnable: true,
                    ..OwnAbilityView::default()
                });
            }),
            ("enemy.ability.own.enabled", |v| {
                v.units[1].abilities[0].own = Some(OwnAbilityView {
                    enabled: true,
                    ..OwnAbilityView::default()
                });
            }),
            ("enemy.ability.own.charges", |v| {
                v.units[1].abilities[0].own = Some(OwnAbilityView {
                    charges: 2,
                    ..OwnAbilityView::default()
                });
            }),
            ("enemy.ability.own.charge_restore", |v| {
                v.units[1].abilities[0].own = Some(OwnAbilityView {
                    charge_restore: Some(CooldownView {
                        left: Ticks::new(10),
                        total: Ticks::new(30),
                    }),
                    ..OwnAbilityView::default()
                });
            }),
            // OwnItemView (every field, including range and recharge_left!)
            ("enemy.item.own.cooldown", |v| {
                v.units[1].items[0].as_mut().unwrap().own = Some(OwnItemView {
                    cooldown: Some(CooldownView {
                        left: Ticks::new(60),
                        total: Ticks::new(60),
                    }),
                    ..OwnItemView::default()
                });
            }),
            ("enemy.item.own.mute_left", |v| {
                v.units[1].items[0].as_mut().unwrap().own = Some(OwnItemView {
                    mute_left: Ticks::new(180),
                    ..OwnItemView::default()
                });
            }),
            ("enemy.item.own.mana_cost", |v| {
                v.units[1].items[0].as_mut().unwrap().own = Some(OwnItemView {
                    mana_cost: 50,
                    ..OwnItemView::default()
                });
            }),
            ("enemy.item.own.range", |v| {
                v.units[1].items[0].as_mut().unwrap().own = Some(OwnItemView {
                    range: Some(1200),
                    ..OwnItemView::default()
                });
            }),
            ("enemy.item.own.recharge_left", |v| {
                v.units[1].items[0].as_mut().unwrap().own = Some(OwnItemView {
                    recharge_left: Ticks::new(150),
                    ..OwnItemView::default()
                });
            }),
            ("enemy.item.own.selling", |v| {
                v.units[1].items[0].as_mut().unwrap().own = Some(OwnItemView {
                    selling: true,
                    ..OwnItemView::default()
                });
            }),
            ("enemy.item.own.locked", |v| {
                v.units[1].items[0].as_mut().unwrap().own = Some(OwnItemView {
                    locked: true,
                    ..OwnItemView::default()
                });
            }),
            ("enemy.item.own.disassembly", |v| {
                v.units[1].items[0].as_mut().unwrap().own = Some(OwnItemView {
                    disassembly: Some(Disassembly::Always),
                    ..OwnItemView::default()
                });
            }),
            ("enemy.item.own.sell_price", |v| {
                v.units[1].items[0].as_mut().unwrap().own = Some(OwnItemView {
                    sell_price: Some(1),
                    ..OwnItemView::default()
                });
            }),
            ("enemy.item.own.rune_left", |v| {
                let item = v.units[1].items[0].as_mut().unwrap();
                item.rune = Some(RuneKind::Haste);
                item.own = Some(OwnItemView {
                    rune_left: Some(Ticks::new(90)),
                    ..OwnItemView::default()
                });
            }),
            // OwnNeutralView (every field)
            ("enemy.neutral.own.cooldown", |v| {
                v.units[1].neutral = Some(NeutralEquipmentView {
                    artifact: Some(ItemId::BLINK_DAGGER),
                    enchantment: None,
                    own: Some(OwnNeutralView {
                        cooldown: Some(CooldownView {
                            left: Ticks::new(30),
                            total: Ticks::new(60),
                        }),
                        ..OwnNeutralView::default()
                    }),
                });
            }),
            ("enemy.neutral.own.mana_cost", |v| {
                v.units[1].neutral = Some(NeutralEquipmentView {
                    artifact: Some(ItemId::BLINK_DAGGER),
                    enchantment: None,
                    own: Some(OwnNeutralView {
                        mana_cost: 25,
                        ..OwnNeutralView::default()
                    }),
                });
            }),
            ("enemy.neutral.own.range", |v| {
                v.units[1].neutral = Some(NeutralEquipmentView {
                    artifact: Some(ItemId::BLINK_DAGGER),
                    enchantment: None,
                    own: Some(OwnNeutralView {
                        range: Some(600),
                        ..OwnNeutralView::default()
                    }),
                });
            }),
            ("enemy.neutral.own.on", |v| {
                v.units[1].neutral = Some(NeutralEquipmentView {
                    artifact: Some(ItemId::BLINK_DAGGER),
                    enchantment: None,
                    own: Some(OwnNeutralView {
                        on: Some(true),
                        ..OwnNeutralView::default()
                    }),
                });
            }),
            ("enemy.neutral.own.crafted_tier", |v| {
                v.units[1].neutral = Some(NeutralEquipmentView {
                    artifact: Some(ItemId::BLINK_DAGGER),
                    enchantment: None,
                    own: Some(OwnNeutralView {
                        crafted_tier: Some(2),
                        ..OwnNeutralView::default()
                    }),
                });
            }),
            // Vision grant leaks
            ("enemy.unit.vision_grant", |v| {
                v.units[1].vision_grant = Some((Team::Dire, Fixed::from_int(300)));
            }),
            ("own.unit.enemy_vision_grant", |v| {
                v.units[0].vision_grant = Some((Team::Dire, Fixed::from_int(300)));
            }),
        ];
        let _ = cd;
        for (label, mutate) in cases {
            let mut bad = clean.clone();
            mutate(&mut bad);
            assert_eq!(validate_snapshot(&bad), expected, "case {label}");
        }
    }

    fn two_seat_session() -> crate::session::ClientSession {
        use dotaoss_proto::{MapId, MatchInfo, ObjectiveSet, Pick, RuneSet, TickMode};
        let info = MatchInfo {
            match_id: 1,
            map: MapId(0),
            tick_rate: 30,
            mode: TickMode::Lockstep,
            picks: vec![
                Pick {
                    slot: SlotId::of::<0>(),
                    team: Team::Radiant,
                    hero: HeroId::PUDGE,
                },
                Pick {
                    slot: SlotId::of::<1>(),
                    team: Team::Dire,
                    hero: HeroId::SHADOW_FIEND,
                },
            ],
            neutral_items: false,
            cheats: false,
            catalogue: dotaoss_core::Catalogue::FULL.items(),
            rules: dotaoss_proto::MatchRules {
                pregame_ticks: Ticks::ZERO,
                shop_range: 0,
                objectives: ObjectiveSet::NONE,
                runes: RuneSet::NONE,
                universal_shop: false,
                ..dotaoss_core::rules_for(MapId(0), dotaoss_proto::RulePreset::SoloMid)
            },
        };
        let statics = MatchStatic::new(&info).expect("valid match");
        crate::session::ClientSession::seat(
            statics,
            SlotId::of::<0>(),
            Some(HeroId::PUDGE),
            crate::session::SessionOptions::default(),
        )
        .expect("valid session")
    }

    fn slot_stats(slot: SlotId) -> dotaoss_proto::SlotStats {
        dotaoss_proto::SlotStats {
            slot,
            kills: 0,
            deaths: 0,
            assists: 0,
            last_hits: 0,
            denies: 0,
            net_worth: 0,
            hero_damage: 0,
            structure_damage: 0,
            current_net_worth: 0,
        }
    }

    #[test]
    fn seat_identity_rejects_out_of_range_and_out_of_roster_slots() {
        use crate::session::IngestError;
        use dotaoss_proto::{SeatIdentity, ServerMsg};

        for bad_slot in [SlotId::UNOWNED, SlotId::of::<5>()] {
            let mut session = two_seat_session();
            let err = session
                .ingest(
                    ServerMsg::SeatIdentity(SeatIdentity {
                        slot: bad_slot,
                        name: "rogue".into(),
                        bot: false,
                        version: None,
                    }),
                    &mut (),
                )
                .unwrap_err();
            assert!(
                matches!(err, IngestError::Session(SessionError::Stream(_))),
                "expected Stream error for {bad_slot:?}, got {err:?}"
            );
        }
        let mut session = two_seat_session();
        assert!(
            session
                .ingest(
                    ServerMsg::SeatIdentity(SeatIdentity {
                        slot: SlotId::of::<0>(),
                        name: "pudge".into(),
                        bot: false,
                        version: None,
                    }),
                    &mut (),
                )
                .is_ok()
        );
    }

    fn assert_bad_stats(label: &str, stats: dotaoss_proto::MatchStats) {
        use crate::session::IngestError;
        use dotaoss_proto::{AbortReason, ServerMsg};

        let mut over = two_seat_session();
        let err = over
            .ingest(
                ServerMsg::MatchOver {
                    winner: Team::Radiant,
                    stats: stats.clone(),
                },
                &mut (),
            )
            .unwrap_err();
        assert!(
            matches!(err, IngestError::Session(SessionError::Stream(_))),
            "MatchOver {label}: expected Stream error, got {err:?}"
        );
        let mut aborted = two_seat_session();
        let err = aborted
            .ingest(
                ServerMsg::MatchAborted {
                    reason: AbortReason::Stopped,
                    stats: Some(stats),
                },
                &mut (),
            )
            .unwrap_err();
        assert!(
            matches!(err, IngestError::Session(SessionError::Stream(_))),
            "MatchAborted {label}: expected Stream error, got {err:?}"
        );
    }

    #[test]
    fn match_stats_rejects_invalid_duplicate_and_out_of_order_slots() {
        use dotaoss_proto::{MatchLeave, MatchStats, ServerMsg};

        let bad_cases = [
            ("slot 255", vec![slot_stats(SlotId::UNOWNED)]),
            ("out-of-roster slot", vec![slot_stats(SlotId::of::<5>())]),
            (
                "duplicate slot",
                vec![slot_stats(SlotId::of::<0>()), slot_stats(SlotId::of::<0>())],
            ),
            (
                "out-of-order slots",
                vec![slot_stats(SlotId::of::<1>()), slot_stats(SlotId::of::<0>())],
            ),
        ];
        for (label, slots) in bad_cases {
            assert_bad_stats(
                label,
                MatchStats {
                    duration: Ticks::new(10),
                    slots,
                    leaves: Vec::new(),
                },
            );
        }
        let mut ok_session = two_seat_session();
        assert!(
            ok_session
                .ingest(
                    ServerMsg::MatchOver {
                        winner: Team::Radiant,
                        stats: MatchStats {
                            duration: Ticks::new(10),
                            slots: vec![
                                slot_stats(SlotId::of::<0>()),
                                slot_stats(SlotId::of::<1>())
                            ],
                            leaves: vec![
                                MatchLeave {
                                    slot: SlotId::of::<1>(),
                                    tick: Tick::new(3)
                                },
                                MatchLeave {
                                    slot: SlotId::of::<0>(),
                                    tick: Tick::new(8)
                                },
                            ],
                        },
                    },
                    &mut (),
                )
                .is_ok()
        );
    }

    #[test]
    fn match_leaves_rejects_invalid_and_duplicate_slots() {
        use dotaoss_proto::{MatchLeave, MatchStats};

        let valid_slots = vec![slot_stats(SlotId::of::<0>()), slot_stats(SlotId::of::<1>())];
        let bad_cases = [
            (
                "slot 255 in leaves",
                vec![MatchLeave {
                    slot: SlotId::UNOWNED,
                    tick: Tick::new(5),
                }],
            ),
            (
                "out-of-roster leave",
                vec![MatchLeave {
                    slot: SlotId::of::<5>(),
                    tick: Tick::new(5),
                }],
            ),
            (
                "duplicate leave",
                vec![
                    MatchLeave {
                        slot: SlotId::of::<0>(),
                        tick: Tick::new(5),
                    },
                    MatchLeave {
                        slot: SlotId::of::<0>(),
                        tick: Tick::new(6),
                    },
                ],
            ),
        ];
        for (label, leaves) in bad_cases {
            assert_bad_stats(
                label,
                MatchStats {
                    duration: Ticks::new(10),
                    slots: valid_slots.clone(),
                    leaves,
                },
            );
        }
    }

    #[test]
    fn participant_left_rejects_out_of_roster_slot() {
        use crate::session::IngestError;
        use dotaoss_proto::{PlayerId, ServerMsg};

        let mut session = two_seat_session();
        let err = session
            .ingest(
                ServerMsg::ParticipantLeft {
                    player_id: PlayerId(1),
                    slot: Some(SlotId::UNOWNED),
                },
                &mut (),
            )
            .unwrap_err();
        assert!(matches!(err, IngestError::Session(SessionError::Stream(_))));
        assert!(
            session
                .ingest(
                    ServerMsg::ParticipantLeft {
                        player_id: PlayerId(1),
                        slot: Some(SlotId::of::<0>()),
                    },
                    &mut (),
                )
                .is_ok()
        );
    }

    #[test]
    fn own_state_rejects_courier_respawn_left_when_zero_or_courier_stands() {
        let owner = Owner {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
        };
        let mut courier = base_unit(3, Team::Radiant, SlotId::of::<0>());
        courier.kind = UnitKind::Courier;
        courier.hero = None;
        courier.abilities.clear();
        courier.items.clear();

        let mut standing = clean_view();
        standing.units.push(courier);
        assert_eq!(own_state(owner, Some(HeroId::PUDGE), &standing), Ok(()));

        let mut standing_with_wait = standing;
        standing_with_wait.players[0].set_courier_respawn_left(Some(Ticks::new(30)));
        assert_eq!(
            own_state(owner, Some(HeroId::PUDGE), &standing_with_wait),
            Err(SessionError::Stream(
                "own courier stands while its respawn wait is running"
            ))
        );

        let mut dead_zero = clean_view();
        dead_zero.players[0].set_courier_respawn_left(Some(Ticks::ZERO));
        assert_eq!(
            own_state(owner, Some(HeroId::PUDGE), &dead_zero),
            Err(SessionError::Stream(
                "dead courier respawn wait must be positive"
            ))
        );

        let mut dead_valid = clean_view();
        dead_valid.players[0].set_courier_respawn_left(Some(Ticks::new(30)));
        assert_eq!(own_state(owner, Some(HeroId::PUDGE), &dead_valid), Ok(()));
    }

    #[test]
    fn projectiles_allow_dominated_ranged_neutral_while_rejecting_mismatched_models() {
        let harpy_kind = dotaoss_core::NeutralKind::HarpyScout.id();
        let harpy_model = ProjectileModel::Neutral(harpy_kind);

        // 1. Dominated ranged neutral on Radiant with visible CreepNeutral source is valid.
        let mut dominated_visible = clean_view();
        let mut harpy = base_unit(3, Team::Radiant, SlotId::of::<0>());
        harpy.kind = UnitKind::CreepNeutral;
        harpy.hero = None;
        harpy.neutral_creep = Some(harpy_kind);
        harpy.abilities.clear();
        harpy.items.clear();
        dominated_visible.units.push(harpy);
        dominated_visible
            .projectiles
            .push(dotaoss_proto::ProjectileView {
                id: EntityId::new(50, 1),
                pos: Vec2::from_ints(520, 500),
                facing: Angle::default(),
                team: Team::Radiant,
                source: Some(EntityId::new(3, 1)),
                target: Some(EntityId::new(2, 1)),
                inflictor: None,
                seen_by: None,
                model: Some(harpy_model),
                disjointable: true,
                homing: true,
            });
        assert_eq!(projectiles(&dominated_visible), Ok(()));

        // 2. Dominated ranged neutral missile whose source stepped into FoW (`source: None`) is also valid.
        let mut dominated_fow = clean_view();
        dominated_fow
            .projectiles
            .push(dotaoss_proto::ProjectileView {
                source: None,
                ..dominated_visible.projectiles[0]
            });
        assert_eq!(projectiles(&dominated_fow), Ok(()));

        // 3. A Team::Neutral projectile claiming a non-neutral model is still rejected.
        let mut neutral_mismatch = clean_view();
        neutral_mismatch
            .projectiles
            .push(dotaoss_proto::ProjectileView {
                team: Team::Neutral,
                source: None,
                model: Some(ProjectileModel::RangedCreep),
                ..dominated_visible.projectiles[0]
            });
        assert_eq!(
            projectiles(&neutral_mismatch),
            Err(SessionError::Stream(
                "a missile looks as something other than what let it go"
            ))
        );

        // 4. A visible hero claiming to throw a neutral attack missile is still rejected.
        let mut hero_mismatch = clean_view();
        hero_mismatch
            .projectiles
            .push(dotaoss_proto::ProjectileView {
                source: Some(EntityId::new(1, 1)),
                model: Some(harpy_model),
                ..dominated_visible.projectiles[0]
            });
        assert_eq!(
            projectiles(&hero_mismatch),
            Err(SessionError::Stream(
                "a missile looks as something other than what let it go"
            ))
        );
    }

    #[test]
    fn own_hero_claims_accepts_own_team_cross_hero_illusion_and_rejects_non_illusion() {
        let mut view = clean_view();
        // Seat 0 is Radiant Dark Seer with primary body idx=1.
        view.players[0].hero = HeroId::DARK_SEER;
        view.units[0].hero = Some(HeroId::DARK_SEER);
        let owner = Owner {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
        };
        let scoreboard = Some(EntityId::new(1, 1));

        // 1. Cross-hero illusion of enemy hero (Pudge) owned by Dark Seer on Radiant -> valid!
        let mut wall_illusion = base_unit(10, Team::Radiant, SlotId::of::<0>());
        wall_illusion.hero = Some(HeroId::PUDGE);
        wall_illusion.effects.push(dotaoss_proto::EffectView {
            effective_controls: 0,
            id: dotaoss_proto::EffectId::ILLUSION,
            key: 1,
            time: Some(CooldownView {
                left: Ticks::new(300),
                total: Ticks::new(300),
            }),
            stacks: None,
            caster: scoreboard,
            inflictor: None,
        });
        view.units.push(wall_illusion.clone());
        assert_eq!(
            own_hero_claims(owner, &view, scoreboard, HeroId::DARK_SEER),
            Ok(()),
            "own-team cross-hero illusion (Dark Seer / Shadow Demon / Grimstroke) must be allowed"
        );

        // 2. Non-illusion cross-hero body claiming the same seat -> still AmbiguousOwnHero.
        let mut bad_non_illusion = view.clone();
        bad_non_illusion.units.last_mut().unwrap().effects.clear();
        assert!(matches!(
            own_hero_claims(owner, &bad_non_illusion, scoreboard, HeroId::DARK_SEER),
            Err(SessionError::AmbiguousOwnHero { .. })
        ));

        // 3. Enemy-team illusion claiming seat 0 -> still AmbiguousOwnHero.
        let mut bad_enemy_team = view.clone();
        bad_enemy_team.units.last_mut().unwrap().team = Team::Dire;
        assert!(matches!(
            own_hero_claims(owner, &bad_enemy_team, scoreboard, HeroId::DARK_SEER),
            Err(SessionError::AmbiguousOwnHero { .. })
        ));
    }

    #[test]
    fn validate_withheld_rejects_enemy_own_side_effects_tethers_and_prognosticate() {
        let clean = clean_view();
        let expected = Err(SessionError::Stream(
            "a side's view tells what the other side keeps to itself",
        ));
        let cases: [LeakCase; 4] = [
            ("enemy.own_side_only_smoke", |v| {
                v.units[1].effects.push(dotaoss_proto::EffectView {
                    effective_controls: 0,
                    id: dotaoss_proto::EffectId::RUNE_DISGUISE,
                    key: 1,
                    time: Some(CooldownView {
                        left: Ticks::new(60),
                        total: Ticks::new(60),
                    }),
                    stacks: None,
                    caster: None,
                    inflictor: None,
                });
            }),
            ("opposing.tether", |v| {
                v.tethers.push(dotaoss_proto::TetherView {
                    id: EntityId::new(90, 1),
                    inflictor: dotaoss_proto::Inflictor::Ability(AbilityId::MEAT_HOOK),
                    viewer: Team::Dire,
                    source: None,
                    head: None,
                    spans: Vec::new(),
                });
            }),
            ("unauthorized.predicted_power_rune", |v| {
                v.predicted_power_rune = Some(Vec2::from_ints(1000, 1000));
            }),
            ("unauthorized.lair.predicted_respawn_at", |v| {
                v.lairs.push(dotaoss_proto::LairView {
                    objective: ObjectiveKind::Roshan,
                    lair: 0,
                    fell_at: Some(Tick::new(5)),
                    alive_known_by: dotaoss_proto::SeenBy {
                        radiant: true,
                        dire: false,
                    },
                    falls: 1,
                    predicted_respawn_at: Some(Tick::new(9000)),
                });
            }),
        ];
        for (label, mutate) in cases {
            let mut bad = clean.clone();
            mutate(&mut bad);
            assert_eq!(validate_snapshot(&bad), expected, "case {label}");
        }
    }

    #[test]
    fn forced_movement_accepts_unstunned_flamebreak_and_sproink_while_rejecting_stunned_motions() {
        use dotaoss_proto::{ForcedPhase, ForcedView, Inflictor};

        for (ability, height) in [
            (
                AbilityId::FLAMEBREAK,
                dotaoss_core::FLAMEBREAK_KNOCKBACK_HEIGHT,
            ),
            (AbilityId::BUNNY_HOP, dotaoss_core::SPROINK_FORCED_HEIGHT),
        ] {
            let mut ok = base_unit(1, Team::Radiant, SlotId::of::<0>());
            ok.forced = Some(ForcedView {
                phase: ForcedPhase::Airborne,
                height: Fixed::from_int(height),
                inflictor: Some(Inflictor::Ability(ability)),
            });
            assert_eq!(forced_movement(&ok), Ok(()), "{ability:?} unstunned");

            let mut too_high = ok.clone();
            too_high.forced.as_mut().unwrap().height = Fixed::from_int(height + 1);
            assert_eq!(
                forced_movement(&too_high),
                Err(SessionError::ForcedOutOfRange(too_high.id)),
                "{ability:?} above max height"
            );

            let mut held = ok;
            held.forced.as_mut().unwrap().phase = ForcedPhase::Held;
            assert_eq!(
                forced_movement(&held),
                Err(SessionError::ForcedOutOfRange(held.id)),
                "{ability:?} Held phase"
            );
        }

        let mut stunned_required = base_unit(1, Team::Radiant, SlotId::of::<0>());
        stunned_required.forced = Some(ForcedView {
            phase: ForcedPhase::Airborne,
            height: Fixed::from_int(dotaoss_core::MARCI_FORCED_HEIGHT),
            inflictor: Some(Inflictor::Ability(AbilityId::MARCI_DISPOSE)),
        });
        assert_eq!(
            forced_movement(&stunned_required),
            Err(SessionError::ForcedOutOfRange(stunned_required.id))
        );
        stunned_required.statuses.bits |= StatusFlags::STUNNED;
        assert_eq!(forced_movement(&stunned_required), Ok(()));
    }
}

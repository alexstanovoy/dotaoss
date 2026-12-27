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
use crate::match_static::{MatchStatic, RawExtent, check_limit, validate_positions};
use crate::session::{Owner, SessionError};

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
    casts(view)?;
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
    player.xp() != 0
        || player.creep_score().is_some()
        || player.gold().is_some()
        || player.reliable_gold().is_some()
        || player.death_time().is_some()
        || player.backpack().is_some()
        || player.buyback().is_some()
        || player.stash().is_some()
        || player.kit().is_some()
        || player.upgrades().is_some()
        || player.scepter_active().is_some()
        || player.current_net_worth().is_some()
        || player.courier_bag().is_some()
        || player.courier_respawn_left().is_some()
        || player.neutral_offer().is_some()
}

fn is_public_enemy_illusion(unit: &dotaoss_proto::UnitView) -> bool {
    unit.effects
        .iter()
        .any(|effect| dotaoss_core::disclosure::public_illusion_effect(effect.id, effect.inflictor))
}

fn enemy_unit_leaks(unit: &dotaoss_proto::UnitView) -> bool {
    let public_illusion = is_public_enemy_illusion(unit);
    (unit.is_illusion && !public_illusion)
        || (public_illusion
            && unit.effects.iter().any(|effect| {
                effect.id == dotaoss_proto::EffectId::TIMED_LIFE
                    || (effect.id == dotaoss_proto::EffectId::ILLUSION
                        && effect.ticks_left.is_some())
            }))
        || !unit.queue().is_empty()
        || !unit.hidden_abilities().is_empty()
        || unit.ability_layout_epoch() != 0
        || unit.active_item().is_some()
        || unit.cast_rates().is_some()
        || unit.vision_radius().is_some()
        || unit.true_sight_radius().is_some()
        || unit.controllable_by().is_some()
        || unit.control_host().is_some()
        || unit.statuses.bits & StatusFlags::PRIVATE != 0
        || unit.neutral.is_some_and(|slot| {
            !slot.cooldown_left().is_zero() || slot.mana_cost().is_some() || slot.active()
        })
        || unit.abilities.iter().any(|ability| {
            !ability.cooldown_left().is_zero()
                || ability.learnable().is_some()
                || ability.level.is_some()
                || ability.mana_cost().is_some()
                || ability.range().is_some()
                || (ability.on && !dotaoss_core::is_public_ability_toggle(ability.id))
                || ability.charges() != 0
                || !ability.charge_restore_left().is_zero()
        })
        || unit
            .items
            .iter()
            .flatten()
            .chain(&unit.town_portal)
            .any(|item| {
                !item.cooldown_left().is_zero()
                    || !item.mute_left().is_zero()
                    || item.selling().is_some()
                    || item.locked().is_some()
                    || item.disassembly().is_some()
                    || item.sell_price().is_some()
                    || item.rune.is_some_and(|rune| rune.ticks_left.is_some())
            })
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
        || view.glyphs.iter().any(|glyph| {
            glyph.team != team && (glyph.ready_after.is_some() || glyph.charges.is_some())
        })
        || view.talents.iter().any(|talents| {
            view.player(talents.slot)
                .is_none_or(|player| player.team != team && !driven(talents.slot))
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
    check_limit("WorldView.scans", view.scans.len(), 2)?;
    Ok(())
}

fn scans(view: &WorldView) -> Result<(), SessionError> {
    let mut previous = None;
    for scan in &view.scans {
        if !matches!(scan.team, Team::Radiant | Team::Dire) {
            return Err(SessionError::Stream(
                "scan row belongs to a non-playable team",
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

fn ground_zones_and_pause(statics: &MatchStatic, view: &WorldView) -> Result<(), SessionError> {
    check_limit(
        "WorldView.ground_zones",
        view.ground_zones.len(),
        dotaoss_proto::MAX_GROUND_ZONES_VIEW,
    )?;
    if view.ground_zones.iter().any(|zone| zone.radius < 0) {
        return Err(SessionError::Stream("a ground zone has a negative radius"));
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
        if unit.action_phase().is_some_and(|phase| {
            phase.phase == dotaoss_proto::UnitActionPhase::IdleMove && !phase.elapsed.is_zero()
        }) {
            return Err(SessionError::ActionPhaseOutOfRange(unit.id));
        }
        if let Some(channel) = unit.channel() {
            let max_ticks = dotaoss_core::max_channel_ticks(channel.ability);
            if max_ticks == 0
                || channel.elapsed.count() > max_ticks
                || unit.statuses.bits & StatusFlags::CHANNELLING == 0
            {
                return Err(SessionError::ChannelOutOfRange(unit.id));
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
        dotaoss_core::forced_movement_bounds(forced.ability, forced.phase, has_cyclone)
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

/// Casts shown exactly while their units cast, going off within the cast point of their ability,
/// or of the slowest item for the use of an item.
fn casts(view: &WorldView) -> Result<(), SessionError> {
    for unit in &view.units {
        let casting = unit.statuses.bits & StatusFlags::CASTING != 0;
        let own = view.viewer.is_none_or(|team| team == unit.team);
        if (own && unit.cast().is_some() != casting) || (!own && unit.cast().is_some() && !casting)
        {
            return Err(SessionError::CastOutOfRange(unit.id));
        }
        let Some(cast) = unit.cast() else {
            continue;
        };
        let point = match cast.ability {
            Some(ability) => {
                let ordinary = u64::from(dotaoss_core::ability_cast_view_ticks(ability));
                let uses_attack_point = dotaoss_core::ability_def(ability)
                    .and_then(|def| dotaoss_core::ability_data(def.key))
                    .is_some_and(|data| data.behavior.has(dotaoss_core::Behavior::ATTACK));
                if uses_attack_point {
                    let attack_windup = (u64::from(unit.attack_point.millis())
                        * u64::from(rules::TICKS_PER_SECOND))
                    .div_ceil(1000)
                        + 1;
                    ordinary.max(attack_windup)
                } else {
                    ordinary
                }
            }
            None => {
                let ms = dotaoss_core::ITEMS
                    .iter()
                    .map(|d| d.point)
                    .max()
                    .unwrap_or(0);
                (u64::from(ms) * u64::from(rules::TICKS_PER_SECOND)).div_ceil(1000)
            }
        };
        if !(1..=point.max(1)).contains(&u64::from(cast.goes_off_in.count())) {
            return Err(SessionError::CastOutOfRange(unit.id));
        }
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
            let runs_down = match (effect.ticks_left, effect.ticks_total) {
                (None, None) => true,
                (Some(left), Some(total)) => left <= total,
                _ => false,
            };
            if !runs_down {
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
        // Widened: the attack point is the view's word, and `ms_to_ticks_ceil` is u32.
        let point = u64::from(unit.attack_point.millis()) * u64::from(rules::TICKS_PER_SECOND);
        let strike_bound = point.div_ceil(1000) + 1;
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
        if let Some(offer) = player.neutral_offer() {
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
    // A seat channels one scroll at a time.
    let one_each = view.teleports.iter().enumerate().all(|(at, told)| {
        known(told.slot) && view.teleports[..at].iter().all(|o| o.slot != told.slot)
    });
    if !one_each {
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
        view.planted_trees.iter().copied(),
        map,
    )?;
    validate_positions("WorldView.loot", view.loot.iter().map(|l| l.pos), map)?;
    validate_positions("WorldView.runes", view.runes.iter().map(|r| r.pos), map)?;
    validate_positions(
        "WorldView.teleports",
        view.teleports.iter().map(|t| t.destination),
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
    )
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
        if let Some(offer) = player.neutral_offer() {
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
    casts(view)?;
    effects(view)?;
    projectiles(view)?;
    dynamic_handles(view)
}

fn lairs(expect: &Expect<'_>, view: &WorldView) -> Result<(), SessionError> {
    let metadata = expect.statics.metadata();
    let map = dotaoss_core::map_of(metadata.map);
    let mut previous = None;
    for lair in &view.lairs {
        if !map
            .lairs
            .get(usize::from(lair.lair))
            .is_some_and(|def| metadata.objectives.has(def.objective))
        {
            return Err(SessionError::LairOutOfRange(lair.lair));
        }
        if previous.is_some_and(|p| p >= lair.lair) {
            return Err(SessionError::Stream(
                "lair records are not strictly sorted by map index",
            ));
        }
        previous = Some(lair.lair);
        if lair.fell_at.is_some_and(|tick| tick > view.game_tick()) {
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
        AbilityId, AbilityView, Aim, Angle, Attributes, BackpackView, CreepScore, Disassembly,
        Fixed, GlyphView, HeroUpgrades, ItemId, ItemView, Kit, Order, OrderDelayView, PlayerView,
        RuneKind, SlotId, StockView, StoredRune, TalentView, Talents, UnitView, Vec2,
    };

    fn sample_bottle(own: bool, slot: SlotId) -> ItemView {
        ItemView {
            id: ItemId::BOTTLE,
            charges: Some(3),
            cooldown_left: Ticks::ZERO,
            mute_left: Ticks::ZERO,
            mode: None,
            mana_cost: 0,
            range: 0,
            aim: None,
            owner: slot,
            selling: own.then_some(false),
            dispenser: None,
            locked: own.then_some(false),
            disassembly: None,
            rune: None,
            expires_in: None,
            level: 1,
            sell_price: None,
        }
    }

    fn sample_ability() -> AbilityView {
        AbilityView {
            enabled: None,
            visible: true,
            id: AbilityId::MEAT_HOOK,
            level: Some(1),
            max_level: 4,
            cooldown_left: Ticks::ZERO,
            mana_cost: Some(110),
            range: Some(1300),
            aim: Aim::Point,
            passive: false,
            on: false,
            learnable: None,
            charges: 0,
            charge_restore_left: Ticks::ZERO,
        }
    }

    fn base_unit(idx: u32, team: Team, slot: SlotId) -> UnitView {
        let own = team == Team::Radiant;
        UnitView {
            activity: Default::default(),
            objective_ready: None,
            deny: None,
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
            attack_speed: 100,
            attack_speed_fraction: 0,
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            collision: Fixed::from_int(24),
            bound: Fixed::from_int(24),
            vision_radius: Some(Fixed::from_int(1800)),
            true_sight_radius: Some(Fixed::ZERO),
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: Some(HeroId::PUDGE),
            owner: Some(slot),
            level: 1,
            abilities: vec![sample_ability()],
            items: vec![Some(sample_bottle(own, slot))],
            effects: Vec::new(),
            town_portal: None,
            neutral_creep: None,
            cast: None,
            queue: Vec::new(),
            seen_by: None,
            hit_health: None,
            vision_grant: None,
            cast_rates: None,
            gathering: None,
            lit_for: None,
            forced: None,
            channel: None,
            creep_tier: None,
            action_phase: None,
            ability_layout_epoch: 0,
            active_item: None,
            controllable_by: None,
            is_illusion: false,
            model_team_override: None,
            neutral: None,
            control_host: None,
            template: None,
            summoned_by: None,
            hidden_abilities: Vec::new(),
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
            xp: 0,
            gold: own.then_some(600),
            stash: own.then(|| vec![None; 6]),
            kit: None,
            kills: 0,
            deaths: 0,
            assists: 0,
            respawn_left: Ticks::ZERO,
            creep_score: None,
            seen_at: Some(Tick::new(1)),
            backpack: None,
            bought_back_at: None,
            buyback: None,
            upgrades: own.then(HeroUpgrades::default),
            scepter_active: own.then_some(false),
            current_net_worth: own.then_some(600),
            courier_bag: None,
            courier_respawn_left: None,
            reliable_gold: None,
            abandoned: false,
            death_time: None,
            neutral_offer: None,
        }
    }

    fn clean_view() -> WorldView {
        let r_unit = base_unit(1, Team::Radiant, SlotId::of::<0>());
        let mut d_unit = base_unit(2, Team::Dire, SlotId::of::<1>());
        d_unit.set_vision_radius(None);
        d_unit.set_true_sight_radius(None);
        for ability in &mut d_unit.abilities {
            ability.level = None;
            ability.set_mana_cost(None);
            ability.set_range(None);
        }
        WorldView {
            tick: Tick::new(10),
            viewer: Some(Team::Radiant),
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
        let cases: [LeakCase; 16] = [
            ("enemy.buyback", |v| {
                v.players[1].set_buyback(Some(dotaoss_proto::BuybackView::default()))
            }),
            ("enemy.zero_creep_score", |v| {
                v.players[1].set_creep_score(Some(CreepScore {
                    last_hits: 0,
                    denies: 0,
                }))
            }),
            ("enemy.xp", |v| v.players[1].set_xp(120)),
            ("enemy.neutral_offer", |v| {
                v.players[1].set_neutral_offer(Some(dotaoss_proto::NeutralOfferView::default()))
            }),
            ("enemy.death_time", |v| {
                v.players[1].set_death_time(Some(Ticks::new(300)))
            }),
            ("enemy.gold", |v| v.players[1].set_gold(Some(600))),
            ("enemy.reliable_gold", |v| {
                v.players[1].set_reliable_gold(Some(100))
            }),
            ("enemy.creep_score", |v| {
                v.players[1].set_creep_score(Some(CreepScore {
                    last_hits: 1,
                    denies: 0,
                }))
            }),
            ("enemy.stash", |v| {
                v.players[1].set_stash(Some(vec![None; 6]))
            }),
            ("enemy.kit", |v| v.players[1].set_kit(Some(empty_kit()))),
            ("enemy.upgrades", |v| {
                v.players[1].set_upgrades(Some(HeroUpgrades::default()))
            }),
            ("enemy.scepter_active", |v| {
                v.players[1].set_scepter_active(Some(false))
            }),
            ("enemy.current_net_worth", |v| {
                v.players[1].set_current_net_worth(Some(600))
            }),
            ("enemy.courier_bag", |v| {
                v.players[1].set_courier_bag(Some(vec![None; 6]))
            }),
            ("enemy.courier_respawn_left", |v| {
                v.players[1].set_courier_respawn_left(Some(Ticks::new(30)))
            }),
            ("enemy.backpack", |v| {
                v.players[1].set_backpack(Some(BackpackView::default()))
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
        let cases: [LeakCase; 6] = [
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
                    max: 4,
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
            ("enemy.glyph.ready_after", |v| {
                v.glyphs.push(GlyphView {
                    team: Team::Dire,
                    active_for: Ticks::ZERO,
                    ready_after: Some(Ticks::new(100)),
                    charges: None,
                })
            }),
            ("enemy.talents.may_learn", |v| {
                v.talents
                    .push(enemy_talent(Some(Talents { bits: 1 }), None))
            }),
            ("enemy.talents.may_learn_attr", |v| {
                v.talents.push(enemy_talent(None, Some(true)))
            }),
        ];
        for (label, mutate) in cases {
            let mut bad = clean.clone();
            mutate(&mut bad);
            assert_eq!(validate_snapshot(&bad), expected, "case {label}");
        }
    }

    #[test]
    fn validate_snapshot_rejects_enemy_unit_and_vision_grant_leaks_with_exact_message() {
        let clean = clean_view();
        let expected = Err(SessionError::Stream(
            "a side's view tells what the other side keeps to itself",
        ));
        let cases: [LeakCase; 9] = [
            ("enemy.ability.learnable", |v| {
                v.units[1].abilities[0].set_learnable(Some(false))
            }),
            ("enemy.item.sell_price", |v| {
                v.units[1].items[0]
                    .as_mut()
                    .unwrap()
                    .set_sell_price(Some(1))
            }),
            ("enemy.item.selling", |v| {
                v.units[1].items[0]
                    .as_mut()
                    .unwrap()
                    .set_selling(Some(false))
            }),
            ("enemy.item.locked", |v| {
                v.units[1].items[0]
                    .as_mut()
                    .unwrap()
                    .set_locked(Some(false))
            }),
            ("enemy.item.disassembly", |v| {
                v.units[1].items[0]
                    .as_mut()
                    .unwrap()
                    .set_disassembly(Some(Disassembly::Always))
            }),
            ("enemy.item.rune", |v| {
                v.units[1].items[0].as_mut().unwrap().rune = Some(StoredRune {
                    kind: RuneKind::Haste,
                    ticks_left: Some(Ticks::new(90)),
                })
            }),
            ("enemy.unit.queue", |v| {
                v.units[1].open_queue_mut().push(Order::Move {
                    target: dotaoss_proto::NavTarget::None,
                })
            }),
            ("enemy.unit.vision_grant", |v| {
                v.units[1].vision_grant = Some((Team::Dire, Fixed::from_int(300)))
            }),
            ("own.unit.enemy_vision_grant", |v| {
                v.units[0].vision_grant = Some((Team::Dire, Fixed::from_int(300)))
            }),
        ];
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
            trees: Vec::new(),
            terrain_cells: 128,
            terrain_rle: vec![(16_384, 0x80)],
            opaque_cells: Vec::new(),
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
            shop: Vec::new(),
            fountains: [Vec2::ZERO; 2],
            secret_shops: Vec::new(),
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
            ticks_left: Some(Ticks::new(300)),
            stacks: None,
            caster: scoreboard,
            inflictor: None,
            ticks_total: Some(Ticks::new(300)),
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
    fn validate_casts_accepts_attack_point_windup_for_orb_attack_casts() {
        for ability in [AbilityId::GLAIVES_OF_WISDOM, AbilityId::ARCANE_ORB] {
            let mut view = clean_view();
            view.units[0].attack_point = dotaoss_proto::GameSpan::from_millis(500);
            view.units[0].statuses.bits |= StatusFlags::CASTING;
            view.units[0].set_cast(Some(dotaoss_proto::CastView {
                ability: Some(ability),
                goes_off_in: Ticks::new(12),
            }));
            assert_eq!(
                validate_snapshot(&view),
                Ok(()),
                "manual orb cast {ability:?} uses attack_point windup"
            );
        }
    }

    #[test]
    fn validate_withheld_rejects_enemy_cast_rates_cds_mute_own_side_effects_tethers_and_prognosticate()
     {
        let clean = clean_view();
        let expected = Err(SessionError::Stream(
            "a side's view tells what the other side keeps to itself",
        ));
        let cases: [LeakCase; 8] = [
            ("enemy.cast_rates", |v| {
                v.units[1].set_cast_rates(Some((9000, 10000)));
            }),
            ("enemy.ability.cooldown_left", |v| {
                v.units[1].abilities[0].set_cooldown_left(Ticks::new(90));
            }),
            ("enemy.item.cooldown_left", |v| {
                v.units[1].items[0]
                    .as_mut()
                    .unwrap()
                    .set_cooldown_left(Ticks::new(60));
            }),
            ("enemy.item.mute_left", |v| {
                v.units[1].items[0]
                    .as_mut()
                    .unwrap()
                    .set_mute_left(Ticks::new(180));
            }),
            ("enemy.own_side_only_smoke", |v| {
                v.units[1].effects.push(dotaoss_proto::EffectView {
                    effective_controls: 0,
                    id: dotaoss_proto::EffectId::RUNE_DISGUISE,
                    ticks_left: Some(Ticks::new(60)),
                    stacks: None,
                    caster: None,
                    inflictor: None,
                    ticks_total: Some(Ticks::new(60)),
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
            (AbilityId::BUNNY_HOP, 0),
        ] {
            let mut ok = base_unit(1, Team::Radiant, SlotId::of::<0>());
            ok.forced = Some(ForcedView {
                ability,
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
            ability: AbilityId::MARCI_DISPOSE,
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

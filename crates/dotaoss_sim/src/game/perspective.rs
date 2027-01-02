//! The facts each side may learn, shared by served and local matches.

use dotaoss_core::disclosure::{attack_target, objective_actor};
use dotaoss_proto::{EventKind, SlotId, SlotOrder, Team, Tick, WorkshopCastabilityView, WorldView};

use crate::game::project::ProjectScratch;
use crate::game::{DelayLine, Event, Handles, World};

/// Reusable scratch buffers for zero-allocation side event projection.
#[derive(Clone, Default)]
pub struct SideEventsScratch {
    raw: Vec<EventKind>,
    runs: Vec<core::ops::Range<usize>>,
}

/// What one side sees of the world, in its own names, with the order delays it is told,
/// written over an earlier view's storage. `handles` must have learned the world's
/// disguises ([`Handles::learn_disguises`]), once a tick for every side told of it.
pub fn write_side_view_into(
    world: &World,
    line: &DelayLine,
    handles: &mut Handles,
    team: Team,
    view: &mut WorldView,
    scratch: &mut ProjectScratch,
    mut workshop: Option<&mut WorkshopCastabilityView>,
) {
    if let Some(ref mut ws) = workshop {
        ws.tick = Tick::new(world.tick);
        ws.team = team;
        ws.units.clear();
    }
    world.project_into(Some(team), view, scratch, workshop);
    view.order_delays.extend(line.delay_views(Some(team)));
    handles.tell_view_as_learned(world, view);
}

/// The orders of one seat taken on a tick, written into `out` in the names of the side shown them.
pub fn seat_orders_into(
    taken: &[SlotOrder],
    seat: SlotId,
    (handles, team): (&mut Handles, Team),
    tick: u32,
    out: &mut Vec<SlotOrder>,
) {
    out.clear();
    out.extend(taken.iter().filter(|given| given.slot == seat).cloned());
    handles.tell_orders(team, tick, out);
}

/// All orders of a side's seats taken on a tick, written into `out` in that side's names.
pub fn side_orders_into(
    taken: &[SlotOrder],
    team_of: impl Fn(SlotId) -> Option<Team>,
    (handles, team): (&mut Handles, Team),
    tick: u32,
    out: &mut Vec<SlotOrder>,
) {
    out.clear();
    out.extend(
        taken
            .iter()
            .filter(|given| team_of(given.slot) == Some(team))
            .cloned(),
    );
    handles.tell_orders(team, tick, out);
}

/// The events one side is told of on a tick, written into `out` using recycled `scratch`.
pub fn side_events_into(
    events: &[Event],
    handles: &mut Handles,
    team: Team,
    tick: u32,
    scratch: &mut SideEventsScratch,
    out: &mut Vec<EventKind>,
) {
    visible_events_raw_into(events, Some(team), &mut scratch.raw);
    mask_disguised_events(&mut scratch.raw, handles, team);
    disguise_level_ups_into(&mut scratch.raw, handles, team, out, &mut scratch.runs);
    clamp_events_with_runs(out, &mut scratch.runs);
    handles.tell_events(team, tick, out);
    // In the side's own names, a hero's level up cannot be told from its
    // illusions' by where it stands among them.
    for run in scratch.runs.drain(..) {
        out[run].sort_unstable_by_key(|event| match event {
            EventKind::LevelUp { unit, .. } => *unit,
            _ => unreachable!("a run holds level ups alone"),
        });
    }
}

/// Clears physical handles on combat, economy, proc, and relocation events for any body in an
/// opposing hero's seen disguise group (both the real hero and its disguising illusions), without
/// letting unseen fogged illusions alter what a side is told.
fn mask_disguised_events(events: &mut Vec<EventKind>, handles: &Handles, team: Team) {
    events.retain_mut(|event| match event {
        EventKind::BossFell { killer, .. } => {
            *killer = killer.filter(|&id| !handles.is_exposed_disguise_body(team, id));
            true
        }
        EventKind::Died {
            killer,
            credited_hero,
            ..
        } => {
            if killer.is_some_and(|id| handles.is_exposed_disguise_body(team, id)) {
                *killer = None;
            }
            if credited_hero
                .as_deref()
                .is_some_and(|id| handles.is_exposed_disguised_hero(team, *id))
            {
                *credited_hero = None;
            }
            true
        }
        EventKind::Paid { from, .. } => {
            if from.is_some_and(|id| handles.is_exposed_disguise_body(team, id)) {
                *from = None;
            }
            true
        }
        EventKind::Landed { caster, .. } => {
            if caster.is_some_and(|id| handles.is_exposed_disguise_body(team, id)) {
                *caster = None;
            }
            true
        }
        EventKind::ProjectileLaunched { source, .. } | EventKind::UnitSpawned { source, .. } => {
            if source
                .as_deref()
                .is_some_and(|&id| handles.is_exposed_disguise_body(team, id))
            {
                *source = None;
            }
            true
        }
        EventKind::Damaged { source, .. }
        | EventKind::Healed { source, .. }
        | EventKind::Missed { source, .. } => {
            if source.is_some_and(|id| handles.is_exposed_disguise_body(team, id)) {
                *source = None;
            }
            true
        }
        EventKind::PositionDiscontinuity {
            entity, from, to, ..
        } => {
            if handles.was_exposed_disguise_body(team, *entity)
                || (!handles.is_own_unit(team, *entity) && !handles.was_visible(team, *entity))
            {
                *from = None;
            }
            if handles.is_exposed_disguise_body(team, *entity) {
                *to = None;
            }
            from.is_some() || to.is_some()
        }
        EventKind::Proc {
            carrier, target, ..
        } => {
            let show_carrier =
                carrier.is_some_and(|id| !handles.is_exposed_disguise_body(team, id));
            let show_target = target.is_some_and(|id| !handles.is_exposed_disguise_body(team, id));
            dotaoss_core::visibility::redact_item_proc(carrier, target, show_carrier, show_target)
        }
        EventKind::ItemUsed {
            caster,
            item,
            at,
            target,
        } => {
            if target.is_some_and(|id| handles.is_exposed_disguise_body(team, id)) {
                *target = None;
                if !caster.is_some_and(|id| handles.is_own_unit(team, id)) {
                    *at = None;
                }
            }
            let Some(body) = caster.filter(|&id| handles.is_exposed_disguise_body(team, id)) else {
                return true;
            };
            *caster = None;
            let seen_before =
                handles.was_visible(team, body) && !handles.was_exposed_disguise_body(team, body);
            dotaoss_core::visibility::item_used_visibility(
                *item,
                false,
                seen_before,
                false,
                true,
                None,
            )
            .deliver
        }
        EventKind::TreeFelled { by, .. } => {
            if by.is_some_and(|id| handles.is_exposed_disguise_body(team, id)) {
                *by = None;
            }
            true
        }
        EventKind::LotusPlucked { unit, .. } | EventKind::GateWarped { unit, .. } => {
            if unit.is_some_and(|id| handles.is_exposed_disguise_body(team, id)) {
                *unit = None;
            }
            true
        }
        _ => true,
    });
}

/// The events a side is told with every level up of the other side's hero
/// told once more for each visible disguising illusion of it (and suppressed
/// while disguised by Mischief), and where each such run of level ups stands.
fn disguise_level_ups_into(
    events: &mut Vec<EventKind>,
    handles: &Handles,
    team: Team,
    told: &mut Vec<EventKind>,
    runs: &mut Vec<core::ops::Range<usize>>,
) {
    told.clear();
    runs.clear();
    for event in events.drain(..) {
        let EventKind::LevelUp { unit, level } = event else {
            told.push(event);
            continue;
        };
        if handles.is_exposed_mischief(team, unit) {
            continue;
        }
        let start = told.len();
        told.push(event);
        let illusions = handles.illusions_of(team, unit);
        told.extend(
            illusions
                .iter()
                .map(|&unit| EventKind::LevelUp { unit, level }),
        );
        if !illusions.is_empty() {
            runs.push(start..told.len());
        }
    }
}

/// The kinds of the events a side may see, clamped to [`dotaoss_proto::limits::MAX_EVENTS_PER_BATCH`],
/// written into `out` reusing its capacity.
pub fn visible_events_into(events: &[Event], viewing: Option<Team>, out: &mut Vec<EventKind>) {
    visible_events_raw_into(events, viewing, out);
    clamp_event_batch(out);
}

/// The kinds of the events a side may see, clamped to [`dotaoss_proto::limits::MAX_EVENTS_PER_BATCH`].
/// No side sees all of them; a dealer the side does not see is told as nobody (or drops an unseen
/// `AbilityCast`), and a death's gold is told only to the side that earned it unless a hero fell.
#[cfg(any(test, feature = "testing"))]
pub fn visible_events(events: &[Event], viewing: Option<Team>) -> Vec<EventKind> {
    let mut told = Vec::new();
    visible_events_into(events, viewing, &mut told);
    told
}

fn visible_events_raw_into(events: &[Event], viewing: Option<Team>, out: &mut Vec<EventKind>) {
    out.clear();
    for event in events {
        let visible = viewing.is_none_or(|mine| event.visible_to().tells(mine));
        if !visible {
            continue;
        }
        let mut kind = event.kind();
        if let Some(mine) = viewing
            && !told_as(&mut kind, event, mine)
        {
            continue;
        }
        out.push(kind);
    }
}

const fn event_priority(event: &EventKind) -> u8 {
    match event {
        EventKind::StructureDestroyed { .. }
        | EventKind::BossFell { .. }
        | EventKind::MegaCreeps { .. }
        | EventKind::BoughtBack { .. }
        | EventKind::Died { .. } => 0,
        EventKind::Paid { .. }
        | EventKind::ItemBought { .. }
        | EventKind::LevelUp { .. }
        | EventKind::Captured { .. }
        | EventKind::ShrineActivated { .. }
        | EventKind::Teleported { .. }
        | EventKind::RuneActivated { .. }
        | EventKind::RuneBottled { .. }
        | EventKind::RuneDenied { .. }
        | EventKind::LotusPlucked { .. }
        | EventKind::BossRoared { .. } => 1,
        EventKind::AbilityCast { .. }
        | EventKind::ItemUsed { .. }
        | EventKind::ItemDestroyed { .. }
        | EventKind::ItemPlaced { .. }
        | EventKind::ItemTaken { .. }
        | EventKind::Landed { .. }
        | EventKind::TreeFelled { .. }
        | EventKind::TreeGrew { .. }
        | EventKind::PositionDiscontinuity { .. }
        | EventKind::Proc { .. }
        | EventKind::GateWarped { .. } => 2,
        EventKind::Damaged { .. }
        | EventKind::Healed { .. }
        | EventKind::AttackLaunched { .. }
        | EventKind::Missed { .. } => 3,
        EventKind::ProjectileLaunched { .. }
        | EventKind::ProjectileEnded { .. }
        | EventKind::UnitSpawned { .. }
        | EventKind::UnitRespawned { .. } => 4,
    }
}

/// Caps `events` at [`dotaoss_proto::limits::MAX_EVENTS_PER_BATCH`], keeping higher-priority facts
/// first while preserving chronological order among kept events.
pub fn clamp_event_batch(events: &mut Vec<EventKind>) {
    clamp_event_batch_to(events, dotaoss_proto::limits::MAX_EVENTS_PER_BATCH);
}

pub fn clamp_event_batch_to(events: &mut Vec<EventKind>, cap: usize) {
    clamp_events_with_runs_to(events, &mut Vec::new(), cap);
}

fn clamp_events_with_runs(events: &mut Vec<EventKind>, runs: &mut Vec<core::ops::Range<usize>>) {
    clamp_events_with_runs_to(events, runs, dotaoss_proto::limits::MAX_EVENTS_PER_BATCH);
}

fn clamp_events_with_runs_to(
    events: &mut Vec<EventKind>,
    runs: &mut Vec<core::ops::Range<usize>>,
    cap: usize,
) {
    if events.len() <= cap {
        return;
    }
    let dropped = events.len() - cap;
    tracing::warn!(dropped, cap, "event batch clamped");
    if cap == 0 {
        events.clear();
        runs.clear();
        return;
    }
    let mut ranked: Vec<(u8, usize)> = events
        .iter()
        .enumerate()
        .map(|(idx, event)| (event_priority(event), idx))
        .collect();
    ranked.select_nth_unstable(cap - 1);
    let mut keep = vec![false; events.len()];
    for &(_, idx) in &ranked[..cap] {
        keep[idx] = true;
    }
    if !runs.is_empty() {
        let mut prefix = Vec::with_capacity(keep.len() + 1);
        prefix.push(0usize);
        for &kept in &keep {
            prefix.push(prefix.last().expect("seeded with 0") + usize::from(kept));
        }
        runs.retain_mut(|run| {
            *run = prefix[run.start]..prefix[run.end];
            run.len() > 1
        });
    }
    let mut at = 0;
    events.retain(|_| {
        let kept = keep[at];
        at += 1;
        kept
    });
}

/// Blanks what an event tells that one side may not learn from it; returns `false` when the
/// event itself must be dropped (an unseen enemy `AbilityCast`).
///
/// Exhaustively destructures every `EventKind` variant and field across `told_as`,
/// `redact_actor_event`, and `assert_no_dealer_redaction` without wildcards so any new
/// entity-handle field forces a compile-time redaction decision.
fn told_as(kind: &mut EventKind, event: &Event, mine: Team) -> bool {
    let hide_dealer = !event.source_told_to().tells(mine);
    match kind {
        EventKind::ProjectileLaunched { .. }
        | EventKind::ProjectileEnded { .. }
        | EventKind::UnitSpawned { .. }
        | EventKind::UnitRespawned { .. } => {
            return dotaoss_core::visibility::project_scene_event(kind, mine);
        }
        EventKind::AbilityCast { .. } => {
            return !hide_dealer && dotaoss_core::visibility::project_scene_event(kind, mine);
        }
        EventKind::ItemUsed {
            caster,
            item: _,
            at,
            target,
        } => {
            let (show_destination, show_target) = match event {
                Event::ItemUsed {
                    point_told_to,
                    target_told_to,
                    ..
                } => (point_told_to.tells(mine), target_told_to.tells(mine)),
                _ => (true, true),
            };
            dotaoss_core::visibility::redact_item_used(
                caster,
                at,
                target,
                !hide_dealer,
                show_destination,
                show_target,
            );
        }
        EventKind::PositionDiscontinuity {
            entity: _,
            from,
            to,
            cause: _,
            inflictor: _,
        } => {
            if let Event::Jump {
                from_told_to,
                to_told_to,
                ..
            } = event
            {
                dotaoss_core::visibility::redact_jump(
                    from,
                    to,
                    dotaoss_core::visibility::JumpVisibility {
                        deliver: true,
                        from: from_told_to.tells(mine),
                        to: to_told_to.tells(mine),
                    },
                );
            }
        }
        EventKind::Proc {
            inflictor: _,
            carrier,
            target,
        } => {
            let (show_carrier, show_target) = match event {
                Event::Proc {
                    carrier_told_to,
                    target_told_to,
                    ..
                } => (carrier_told_to.tells(mine), target_told_to.tells(mine)),
                _ => (!hide_dealer, true),
            };
            return dotaoss_core::visibility::redact_item_proc(
                carrier,
                target,
                show_carrier,
                show_target,
            );
        }
        EventKind::AttackLaunched {
            attacker: _,
            target,
        } => {
            attack_target(
                target,
                |_| !matches!(event, Event::AttackLaunched { target_told_to, .. } if !target_told_to.tells(mine)),
            );
        }
        // A visible hit or heal still discloses its inflictor even when the dealer is unseen.
        EventKind::Damaged {
            source,
            inflictor: _,
            target: _,
            amount: _,
            kind: _,
            removal: _,
            critical: _,
        }
        | EventKind::Healed {
            source,
            inflictor: _,
            target: _,
            amount: _,
            mana: _,
        } => {
            if hide_dealer {
                *source = None;
            }
        }
        EventKind::Missed { source, target: _ } => {
            if hide_dealer {
                *source = None;
            }
        }
        EventKind::Died {
            unit: _,
            killer,
            denied: _,
            assists,
            credited_hero,
            pose,
            audience,
        } => {
            let seen_pose = audience.take();
            if !seen_pose.as_deref().is_some_and(|seen| seen.event.by(mine)) {
                *pose = None;
            }
            if hide_dealer {
                *killer = None;
                *assists = 0;
                if event.gold_hidden_from().is_some() {
                    *credited_hero = None;
                }
            }
        }
        EventKind::Paid {
            to: _,
            team,
            payment: _,
            from,
        } => {
            if *team != mine {
                return false;
            }
            if hide_dealer {
                *from = None;
            }
        }
        other => redact_actor_event(other, mine, hide_dealer),
    }
    true
}

fn redact_actor_event(kind: &mut EventKind, viewer: Team, hide_dealer: bool) {
    match kind {
        EventKind::Landed {
            caster,
            inflictor: _,
            at: _,
            missile: _,
        }
        | EventKind::TreeFelled { by: caster, at: _ } => {
            if hide_dealer {
                *caster = None;
            }
        }
        EventKind::Captured { by, unit: _, team }
        | EventKind::ShrineActivated {
            by,
            unit: _,
            team,
            xp: _,
        } => {
            *by = objective_actor(viewer, *team, *by);
        }
        EventKind::LotusPlucked {
            unit,
            pool: _,
            tier: _,
        }
        | EventKind::GateWarped {
            unit,
            from: _,
            to: _,
        } => {
            if hide_dealer {
                *unit = None;
            }
        }
        EventKind::BossFell {
            objective: _,
            team: _,
            killer,
        } => {
            if hide_dealer {
                *killer = None;
            }
        }
        other => assert_passthrough_world_event(other),
    }
}

fn assert_passthrough_world_event(kind: &EventKind) {
    match kind {
        EventKind::LevelUp { unit: _, level: _ }
        | EventKind::ItemBought { slot: _, item: _ }
        | EventKind::StructureDestroyed {
            unit: _,
            team: _,
            kind: _,
            lane: _,
            tier: _,
            ranged: _,
        }
        | EventKind::Teleported { slot: _, landed: _ }
        | EventKind::TreeGrew { at: _ }
        | EventKind::RuneActivated {
            unit: _,
            kind: _,
            bottled: _,
            gold: _,
        }
        | EventKind::RuneBottled { unit: _, kind: _ }
        | EventKind::RuneDenied {
            unit: _,
            kind: _,
            at: _,
            team: _,
        }
        | EventKind::ItemDestroyed {
            item: _,
            by: _,
            team: _,
        }
        | EventKind::ItemTaken {
            item: _,
            by: _,
            team: _,
        }
        | EventKind::ItemPlaced {
            item: _,
            team: _,
            at: _,
        } => {}
        other => assert_passthrough_meta_event(other),
    }
}

fn assert_passthrough_meta_event(kind: &EventKind) {
    match kind {
        EventKind::BossRoared {
            objective: _,
            team: _,
        }
        | EventKind::MegaCreeps { team: _ }
        | EventKind::BoughtBack { slot: _ } => {}
        EventKind::AbilityCast { .. }
        | EventKind::ProjectileLaunched { .. }
        | EventKind::ProjectileEnded { .. }
        | EventKind::UnitSpawned { .. }
        | EventKind::UnitRespawned { .. }
        | EventKind::Damaged { .. }
        | EventKind::Healed { .. }
        | EventKind::Missed { .. }
        | EventKind::Died { .. }
        | EventKind::Paid { .. }
        | EventKind::Landed { .. }
        | EventKind::TreeFelled { .. }
        | EventKind::ItemUsed { .. }
        | EventKind::PositionDiscontinuity { .. }
        | EventKind::Proc { .. }
        | EventKind::AttackLaunched { .. }
        | EventKind::Captured { .. }
        | EventKind::ShrineActivated { .. }
        | EventKind::LotusPlucked { .. }
        | EventKind::GateWarped { .. }
        | EventKind::LevelUp { .. }
        | EventKind::ItemBought { .. }
        | EventKind::StructureDestroyed { .. }
        | EventKind::Teleported { .. }
        | EventKind::TreeGrew { .. }
        | EventKind::RuneActivated { .. }
        | EventKind::RuneBottled { .. }
        | EventKind::RuneDenied { .. }
        | EventKind::BossFell { .. }
        | EventKind::ItemDestroyed { .. }
        | EventKind::ItemTaken { .. }
        | EventKind::ItemPlaced { .. } => unreachable!("handled above"),
    }
}

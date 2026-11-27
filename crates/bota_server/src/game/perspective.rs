//! The facts each side may learn, shared by served and local matches.

use bota_proto::{EffectId, EventKind, SlotId, SlotOrder, StatusFlags, Team, WorldView};

use crate::game::project::ProjectScratch;
use crate::game::{DelayLine, Event, Handles, World};

/// What one side sees of the world, in its own names, with the order delays
/// it is told.
pub(crate) fn side_view(
    world: &World,
    line: &DelayLine,
    handles: &mut Handles,
    team: Team,
) -> WorldView {
    let mut view = WorldView::default();
    write_side_view(
        world,
        line,
        handles,
        team,
        &mut view,
        &mut ProjectScratch::default(),
    );
    view
}

pub(crate) fn write_side_view(
    world: &World,
    line: &DelayLine,
    handles: &mut Handles,
    team: Team,
    view: &mut WorldView,
    scratch: &mut ProjectScratch,
) {
    world.project_into(Some(team), view, scratch);
    view.order_delays.extend(line.delay_views(Some(team)));
    // Live seats need the self-stun for admission. The canonical replay projection
    // omits the hidden modifier.
    for unit in view.units.iter_mut().filter(|unit| unit.team == team) {
        if world
            .of_wire(unit.id)
            .is_some_and(|entity| world.wears_effect(entity, EffectId::HOOK_FOLLOWTHROUGH))
        {
            unit.statuses.bits |= StatusFlags::STUNNED;
        }
    }
    handles.tell_view(world, view);
}

/// The orders of one seat taken on a tick, in the names of the side shown
/// them.
pub(crate) fn seat_orders(
    taken: &[SlotOrder],
    seat: SlotId,
    (handles, team): (&mut Handles, Team),
    tick: u32,
) -> Vec<SlotOrder> {
    let mut told: Vec<SlotOrder> = taken
        .iter()
        .filter(|given| given.slot == seat)
        .copied()
        .collect();
    handles.tell_orders(team, tick, &mut told);
    told
}

/// The events one side is told of on a tick, in its own names.
pub(crate) fn side_events(
    events: &[Event],
    handles: &mut Handles,
    team: Team,
    tick: u32,
) -> Vec<EventKind> {
    let told = visible_events_raw(events, Some(team));
    let (mut told, mut runs) = disguise_level_ups(told, handles, team);
    clamp_events_with_runs(&mut told, &mut runs);
    handles.tell_events(team, tick, &mut told);
    // In the side's own names, a hero's level up cannot be told from its
    // illusions' by where it stands among them.
    for run in runs {
        told[run].sort_unstable_by_key(|event| match event {
            EventKind::LevelUp { unit, .. } => *unit,
            _ => unreachable!("a run holds level ups alone"),
        });
    }
    told
}

/// The events a side is told with every level up of the other side's hero
/// told once more for each illusion of it, and where each such run of level
/// ups stands.
fn disguise_level_ups(
    events: Vec<EventKind>,
    handles: &Handles,
    team: Team,
) -> (Vec<EventKind>, Vec<core::ops::Range<usize>>) {
    let mut told = Vec::with_capacity(events.len());
    let mut runs = Vec::new();
    for event in events {
        let EventKind::LevelUp { unit, level } = event else {
            told.push(event);
            continue;
        };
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
    (told, runs)
}

/// The kinds of the events a side may see, clamped to [`bota_proto::limits::MAX_EVENTS_PER_BATCH`].
/// No side sees all of them; a dealer the side does not see is told as nobody (or drops an unseen
/// `AbilityCast`), and a death's gold is told only to the side that earned it unless a hero fell.
pub(crate) fn visible_events(events: &[Event], viewing: Option<Team>) -> Vec<EventKind> {
    let mut told = visible_events_raw(events, viewing);
    clamp_event_batch(&mut told);
    told
}

fn visible_events_raw(events: &[Event], viewing: Option<Team>) -> Vec<EventKind> {
    events
        .iter()
        .filter(|event| {
            viewing.is_none_or(|mine| {
                event.visible_to().tells(mine)
                    || matches!(event,
                        Event::Fact { kind: EventKind::Died { awards: Some(awards), .. }, .. }
                            if awards.iter().any(|award| award.team == mine))
            })
        })
        .filter_map(|e| {
            let mut kind = e.kind();
            if let Some(mine) = viewing
                && !told_as(&mut kind, e, mine)
            {
                return None;
            }
            Some(kind)
        })
        .collect()
}

const fn event_priority(event: &EventKind) -> u8 {
    match event {
        EventKind::NeutralCrafting(_)
        | EventKind::NeutralEquipped { .. }
        | EventKind::NeutralSlotState { .. }
        | EventKind::RetiredItemState { .. }
        | EventKind::Scan { .. }
        | EventKind::StructureDestroyed { .. }
        | EventKind::BossFell { .. }
        | EventKind::MegaCreeps { .. }
        | EventKind::BoughtBack { .. }
        | EventKind::Died { .. } => 0,
        EventKind::ItemBought { .. }
        | EventKind::LevelUp { .. }
        | EventKind::Captured { .. }
        | EventKind::ShrineActivated { .. }
        | EventKind::Teleported { .. }
        | EventKind::RuneSpawned { .. }
        | EventKind::RuneActivated { .. }
        | EventKind::RuneBottled { .. }
        | EventKind::RuneDenied { .. }
        | EventKind::LotusGrown { .. }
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
        | EventKind::GateWarped { .. } => 2,
        EventKind::Damaged { .. }
        | EventKind::Healed { .. }
        | EventKind::AttackLaunched { .. }
        | EventKind::Missed { .. } => 3,
    }
}

/// Caps `events` at [`bota_proto::limits::MAX_EVENTS_PER_BATCH`], keeping higher-priority facts
/// first while preserving chronological order among kept events.
pub(crate) fn clamp_event_batch(events: &mut Vec<EventKind>) {
    clamp_event_batch_to(events, bota_proto::limits::MAX_EVENTS_PER_BATCH);
}

pub(crate) fn clamp_event_batch_to(events: &mut Vec<EventKind>, cap: usize) {
    clamp_events_with_runs_to(events, &mut Vec::new(), cap);
}

fn clamp_events_with_runs(events: &mut Vec<EventKind>, runs: &mut Vec<core::ops::Range<usize>>) {
    clamp_events_with_runs_to(events, runs, bota_proto::limits::MAX_EVENTS_PER_BATCH);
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
    eprintln!("bota_server: WARN event batch clamped, dropped {dropped} events above {cap}");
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

fn redact_side_private(kind: &mut EventKind, event: &Event, mine: Team) {
    match (event, kind) {
        (
            Event::AttackLaunched { target_told_to, .. },
            EventKind::AttackLaunched { target, .. },
        ) if !target_told_to.tells(mine) => {
            *target = None;
        }
        (Event::ItemUsed { point_told_to, .. }, EventKind::ItemUsed { at, target, .. })
            if !point_told_to.tells(mine) =>
        {
            *at = None;
            *target = None;
        }
        (
            Event::NeutralEquipped { team, enemy, .. },
            EventKind::NeutralEquipped {
                artifact,
                enchantment,
                enchantment_level,
                tier,
                ..
            },
        ) if *team != mine => match enemy {
            Some(key) => {
                *artifact = key.artifact;
                *enchantment = key.enchantment;
                *enchantment_level = key.enchantment_level;
                *tier = key.tier;
            }
            None => {
                *artifact = bota_proto::ItemId(0);
                *enchantment = bota_proto::ItemId(0);
                *enchantment_level = 0;
                *tier = 0;
            }
        },
        (
            Event::NeutralSlotState {
                team,
                enemy_active,
                enemy_nominal_mana_cost,
                ..
            },
            EventKind::NeutralSlotState {
                ready_at,
                active,
                mana_cost,
                ..
            },
        ) if *team != mine => {
            *ready_at = 0;
            *active = *enemy_active;
            *mana_cost = *enemy_nominal_mana_cost;
        }
        _ => {}
    }
}

/// Blanks what an event tells that one side may not learn from it; returns `false` when the
/// event itself must be dropped (an unseen enemy `AbilityCast`).
fn told_as(kind: &mut EventKind, event: &Event, mine: Team) -> bool {
    redact_side_private(kind, event, mine);
    let hide_dealer = !event.source_told_to().tells(mine);
    match kind {
        EventKind::AbilityCast { .. } if hide_dealer => return false,
        // What it was dealt with would name what an unseen dealer carries.
        EventKind::Damaged {
            source, inflictor, ..
        }
        | EventKind::Healed {
            source, inflictor, ..
        } if hide_dealer => {
            *source = None;
            *inflictor = None;
        }
        EventKind::Missed { source, .. } if hide_dealer => *source = None,
        EventKind::Landed { caster, .. }
        | EventKind::TreeFelled { by: caster, .. }
        | EventKind::ItemUsed { caster, .. }
            if hide_dealer =>
        {
            *caster = None
        }
        EventKind::Captured { by, .. } | EventKind::ShrineActivated { by, .. } if hide_dealer => {
            *by = None
        }
        EventKind::LotusPlucked { unit, .. } | EventKind::GateWarped { unit, .. }
            if hide_dealer =>
        {
            *unit = None
        }
        EventKind::Died {
            killer,
            bounty,
            assists,
            awards,
            ..
        } => {
            if hide_dealer {
                *killer = None;
                *assists = 0;
            }
            if event.gold_hidden_from() == Some(mine) {
                *bounty = None;
            }
            if let Some(disclosed) = awards {
                disclosed.retain(|award| award.team == mine);
                if disclosed.is_empty() {
                    *awards = None;
                }
            }
        }
        _ => {}
    }
    true
}

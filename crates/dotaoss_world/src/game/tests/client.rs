//! The client library's session folds what a server sends and nothing else.

use std::time::{Duration, Instant};

use dotaoss_bot_sdk::BotSession;
use dotaoss_client::{AckPolicy, MAX_TRACKED_ENTITIES, MatchStatic, SessionError, SessionOptions};
use dotaoss_core::{ModifierKind, NeutralAbility, rules};
use dotaoss_proto::{EntityId, HeroId, MatchInfo, ServerMsg, SlotId, Team, WorldView};

use super::local::mid_config;
use crate::game::{Modifier, OrderDelay};
use crate::local::LocalMatch;

fn session_for(info: &MatchInfo, slot: u8) -> BotSession {
    let options = SessionOptions {
        ack: AckPolicy::Never,
        ..SessionOptions::default()
    };
    session_with(info, slot, options)
}

fn session_with(info: &MatchInfo, slot: u8, options: SessionOptions) -> BotSession {
    let statics = MatchStatic::new(info).expect("valid terms");
    BotSession::seat(
        statics,
        SlotId::new(slot).expect("slot fits"),
        Some(HeroId::SHADOW_FIEND),
        options,
    )
    .expect("a seat")
}

fn info_of(stream: &[ServerMsg]) -> &MatchInfo {
    match &stream[0] {
        ServerMsg::MatchStart { info } => info,
        other => panic!("a stream starts with MatchStart, not {other:?}"),
    }
}

/// A map-2 match and a session of seat 0 holding everything it was first sent.
fn seated() -> (LocalMatch, BotSession) {
    seated_with(SessionOptions {
        ack: AckPolicy::Never,
        ..SessionOptions::default()
    })
}

fn seated_with(options: SessionOptions) -> (LocalMatch, BotSession) {
    let cfg = mid_config();
    let (local, mut seats) = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("a match");
    let mut session = session_with(info_of(&seats[0]), 0, options);
    for message in seats[0].drain(1..) {
        session.ingest(message, &mut ()).expect("folds");
    }
    (local, session)
}

/// The session's last view, `ticks` later: what a server sends next.
fn later(base: &WorldView, ticks: u32) -> WorldView {
    let mut view = base.clone();
    view.tick = dotaoss_proto::Tick::new(view.tick.index() + ticks);
    view
}

/// Folds a hostile `view` and the events that complete its tick.
fn fold_view(session: &mut BotSession, view: WorldView) -> Result<(), SessionError> {
    let tick = view.tick;
    let team = view.viewer.unwrap_or(Team::Radiant);
    session.ingest(
        ServerMsg::Tick(Box::new(dotaoss_proto::SideRecord::new(
            tick,
            team,
            view,
            Vec::new(),
            Vec::new(),
        ))),
        &mut (),
    )?;
    Ok(())
}

fn entity(idx: u32) -> EntityId {
    EntityId::new(idx, 1)
}

/// `view` with a copy of one of its plain units at each handle of `idxs`.
fn crowded(mut view: WorldView, idxs: impl IntoIterator<Item = u32>) -> WorldView {
    let mut template = view
        .units
        .iter()
        .find(|unit| unit.owner.is_none() && unit.cast.is_none())
        .expect("a unit nobody owns")
        .clone();
    template.effects.clear();
    for idx in idxs {
        template.id = entity(idx);
        view.units.push(template.clone());
    }
    view.units.sort_by_key(|unit| unit.id);
    view
}

/// Half of the tracked units keep their place and as many new ones appear
/// between them, the most each snapshot may add: folded in a merge, in a time
/// that does not grow with every unit shifting the ones behind it. The same
/// number of new units arriving behind all the tracked ones shifts nothing, so
/// a fold that costs about what that one does is linear.
#[test]
fn a_crowd_appearing_between_tracked_units_folds_in_linear_time() {
    let (_, mut session) = seated();
    let base = session.current().expect("a view").clone();
    let crowd = (MAX_TRACKED_ENTITIES - base.units.len()) as u32 / 2;
    let first = crowded(later(&base, 1), (0..crowd).map(|n| 10_000 + 2 * n));
    fold_view(&mut session, first).expect("a crowd folds");
    let between = crowded(later(&base, 2), (0..2 * crowd).map(|n| 10_000 + n));
    let behind = crowded(later(&base, 2), (0..2 * crowd).map(|n| 100_000 + n));
    let (between_cost, behind_cost) = costs(&session, between.clone(), behind);
    assert_linear(between_cost, behind_cost);
    fold_view(&mut session, between).expect("a crowd folds");
    assert_eq!(
        session.entities().len(),
        base.units.len() + 2 * crowd as usize
    );
}

/// Room for a crowd made by forgetting, one tick's cohort at a time, the
/// thousands of units seen once each: as dear as the same crowd arriving where
/// nothing needs forgetting, give or take the sort of the cohorts.
#[test]
fn a_crowd_evicting_thousands_of_cohorts_folds_in_time_linear_in_them() {
    const SEEN_ONCE: u32 = 2_000;
    let (_, mut session) = seated_with(SessionOptions {
        ack: AckPolicy::Never,
        forget_after_ticks: u32::MAX,
    });
    let base = session.current().expect("a view").clone();
    let roomy = session.clone();
    for n in 0..SEEN_ONCE {
        let view = crowded(later(&base, 1 + n), [10_000 + n]);
        fold_view(&mut session, view).expect("a unit passes");
    }
    let room = (MAX_TRACKED_ENTITIES - base.units.len()) as u32;
    let crowd = crowded(later(&base, 1 + SEEN_ONCE), 20_000..20_000 + room);
    // The same crowd, folded where the tracks have the room already.
    let (evicting_cost, roomy_cost) = {
        let (mut evicting, mut roomy_cost) = (Duration::MAX, Duration::MAX);
        for _ in 0..FOLD_REPEATS {
            evicting = evicting.min(cost(&session, crowd.clone()));
            roomy_cost = roomy_cost.min(cost(&roomy, crowd.clone()));
        }
        (evicting, roomy_cost)
    };
    assert_linear(evicting_cost, roomy_cost);
    fold_view(&mut session, crowd).expect("a crowd folds");
    assert_eq!(session.entities().len(), MAX_TRACKED_ENTITIES);
}

/// How often a fold is timed: the dearest runs are a preempted thread's, so
/// the cheapest stands for what the fold costs.
const FOLD_REPEATS: usize = 15;

/// How many times a fold may cost what its linear yardstick does. The
/// quadratic folds this guards against cost over ten times as much (shifting
/// the tracks behind each new one, rescanning them for each cohort), a linear one
/// about as much. Both sides of a ratio are timed in turns on the same thread,
/// so the machine's load is on both.
const LINEAR_RATIO: u32 = 5;

/// What folding `view` into a copy of `session` costs.
#[allow(clippy::disallowed_types)]
fn cost(session: &BotSession, view: WorldView) -> Duration {
    let mut copy = session.clone();
    let started = Instant::now();
    fold_view(&mut copy, view).expect("a crowd folds");
    started.elapsed()
}

/// The cheapest of several folds of each of two views into copies of `session`,
/// taken in turns.
fn costs(session: &BotSession, one: WorldView, other: WorldView) -> (Duration, Duration) {
    let (mut one_cost, mut other_cost) = (Duration::MAX, Duration::MAX);
    for _ in 0..FOLD_REPEATS {
        one_cost = one_cost.min(cost(session, one.clone()));
        other_cost = other_cost.min(cost(session, other.clone()));
    }
    (one_cost, other_cost)
}

#[track_caller]
fn assert_linear(fold: Duration, yardstick: Duration) {
    assert!(
        fold < yardstick * LINEAR_RATIO,
        "a fold of {fold:?} against {yardstick:?} for the same crowd with no shifting or forgetting"
    );
}

/// What a socket does to a message: framed, taken out of the stream and
/// decoded, as a server sends it and a client reads it.
fn over_the_wire(message: &ServerMsg) -> ServerMsg {
    let mut reader = dotaoss_proto::FrameReader::new();
    reader
        .push(&dotaoss_proto::encode_frame_to_vec(message).expect("a frame"))
        .expect("push");
    reader
        .next_message()
        .expect("a frame that decodes")
        .expect("a whole frame")
}

/// Lays the stacking Dragonhide Aura of `sources` other units on seat 0's hero
/// and plays a tick on, folding it: the hero's effects as the client then
/// holds them, and as many as the server holds on it.
fn crowded_hero(sources: usize) -> (Result<(), SessionError>, usize, usize) {
    let (mut local, mut session) = seated();
    let world = local.world_mut();
    let hero = world.seats[0].unit.expect("a hero");
    let carriers: Vec<_> = (0..sources).map(|_| world.spawn()).collect();
    let aura = ModifierKind::Spell {
        ability: NeutralAbility::DragonhideAura,
        level: 1,
        amount: 0,
    };
    assert!(NeutralAbility::DragonhideAura.per_source());
    for carrier in carriers {
        let modifier = Modifier::new(aura, Some(carrier), None, Some(600));
        world
            .modifiers
            .get_mut(hero)
            .expect("a hero wears")
            .put(modifier);
    }
    let step = local.step(&[&[], &[]]).expect("a step");
    let folded = step[0].iter().try_for_each(|message| {
        session
            .ingest(over_the_wire(message), &mut ())
            .map(drop)
            .map_err(SessionError::from)
    });
    let held = local.world().modifiers.get(hero).expect("worn").len();
    let told = session.own_hero().map_or(0, |hero| hero.effects.len());
    (folded, held, told)
}

/// A unit never wears more than the bound the contract states, however many
/// units lay an aura on it, and the client takes what is told.
#[test]
fn a_unit_wears_no_more_effects_than_the_contract_bounds_and_the_client_folds_them() {
    let (folded, held, told) = crowded_hero(rules::MAX_MODIFIERS_PER_UNIT + 40);
    assert_eq!(folded, Ok(()));
    assert_eq!(held, rules::MAX_MODIFIERS_PER_UNIT);
    assert_eq!(told, rules::MAX_MODIFIERS_PER_UNIT);
}

#[test]
fn public_lair_timer_uses_death_relative_game_time_and_only_public_team_evidence() {
    use crate::game::World;
    use dotaoss_bot_sdk::LairState;
    use dotaoss_proto::{DamageKind, MapId, ObjectiveKind, ObjectiveSet};
    let ticks = |seconds| seconds * rules::TICKS_PER_SECOND;
    for (falls, seconds, expected) in [
        (
            1,
            0,
            LairState::Dead {
                remaining: ticks(480),
            },
        ),
        (
            1,
            479,
            LairState::Dead {
                remaining: ticks(1),
            },
        ),
        (
            1,
            480,
            LairState::Possible {
                remaining: ticks(180),
            },
        ),
        (
            1,
            659,
            LairState::Possible {
                remaining: ticks(1),
            },
        ),
        (1, 660, LairState::Alive),
        (
            2,
            0,
            LairState::Dead {
                remaining: ticks(420),
            },
        ),
        (
            7,
            299,
            LairState::Dead {
                remaining: ticks(1),
            },
        ),
        (7, 300, LairState::Alive),
        (
            8,
            239,
            LairState::Dead {
                remaining: ticks(1),
            },
        ),
        (
            8,
            240,
            LairState::Possible {
                remaining: ticks(60),
            },
        ),
        (
            9,
            0,
            LairState::Dead {
                remaining: ticks(180),
            },
        ),
    ] {
        let mut cfg = mid_config();
        cfg.map = MapId(0);
        cfg.rules = dotaoss_core::default_rules(dotaoss_core::map_of(MapId(0)));
        cfg.rules.objectives = ObjectiveSet::of(ObjectiveKind::Roshan);
        let mut world = World::for_match(&cfg, cfg.rng());
        world.creeps_halted = true;
        world.lairs[0].falls = falls - 1;
        let boss = world.lairs[0].unit.expect("boss");
        world.push_hit(world.seats[0].unit, boss, 100000, DamageKind::Pure, None);
        world.step();
        let fall = world.clock();
        if seconds > 0 {
            world.clock_shift.game = dotaoss_proto::Ticks::new(
                fall + seconds * rules::TICKS_PER_SECOND - world.tick - 1,
            );
            world.step();
        }
        let mut session = session_for(&cfg.info(), 0);
        let view = world.view(Team::Radiant);
        session
            .ingest_tick(
                dotaoss_proto::SideRecord::new(
                    view.tick,
                    Team::Radiant,
                    view,
                    Vec::new(),
                    Vec::new(),
                ),
                &mut (),
            )
            .expect("fresh reconnect snapshot");
        let status = session
            .lair_status(0, Some(Team::Radiant))
            .expect("lair status");
        assert_eq!(
            status.state, expected,
            "{seconds}s after pregame fall {falls}"
        );
        assert_eq!(status.home, dotaoss_core::ROSHAN_DAY_PIT);
    }
}

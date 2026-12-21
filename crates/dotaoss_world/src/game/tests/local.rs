//! An in-process match tells each seat exactly what a server would.

use dotaoss_core::{DOTA_ID, map_of, solo_mid_rules};
use dotaoss_proto::{
    DamageKind, EventKind, Order, OutgoingOrder, ReplayRecord, ServerMsg, Team, Vec2,
};

use crate::game::{MatchConfig, OrderDelay};
use crate::local::LocalMatch;

use super::support::{config, fiend_against_fiend};

pub(super) fn mid_config() -> MatchConfig {
    MatchConfig {
        starting_gold_lost: Vec::new(),
        economy_events: Vec::new(),
        match_id: 5,
        stream: 5,
        master_key: [9; 32],
        picks: fiend_against_fiend(),
        map: DOTA_ID,
        rules: solo_mid_rules(map_of(DOTA_ID)),
        ack_timeout_ticks: 150,
        ..config()
    }
}

#[test]
fn a_non_hero_kills_gold_is_hidden_from_the_other_side() {
    let cfg = mid_config();
    let (mut local, _) = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("a match");
    let killer = local.hero_of(0).expect("Radiant hero");
    let witness = local.hero_of(1).expect("Dire hero");
    let world = local.world_mut();
    let at = world.pos(witness).expect("witness position");
    world.transform.get_mut(killer).unwrap().pos = at + Vec2::from_ints(150, 0);
    let creep = world.spawn_unit(
        &dotaoss_core::MELEE_CREEP,
        Team::Dire,
        at + Vec2::from_ints(75, 0),
    );
    world.settle();
    local.restate();
    let named = [0, 1].map(|seat| {
        (
            local.handle_of(seat, killer).expect("visible killer"),
            local.handle_of(seat, creep).expect("visible creep"),
        )
    });

    local
        .world_mut()
        .push_hit(Some(killer), creep, 99_999, DamageKind::Pure, None);
    let streams = local.step(&[&[], &[]]).expect("a step");
    for (seat, (&(killer, creep), stream)) in named.iter().zip(&streams).enumerate() {
        let bounty = stream
            .iter()
            .filter_map(|msg| match msg {
                ServerMsg::Tick(record) => Some(&record.events),
                _ => None,
            })
            .flatten()
            .find_map(|event| match event {
                EventKind::Died {
                    unit,
                    killer: Some(by),
                    bounty,
                    ..
                } if *unit == creep && *by == killer => Some(*bounty),
                _ => None,
            })
            .expect("both sides see the hero kill the creep");
        if seat == 0 {
            assert!(bounty.is_some_and(|gold| gold > 0));
        } else {
            assert_eq!(bounty, None, "Dire must not see Radiant's creep gold");
        }
    }
}

/// What `examples/local_match.rs --replay` writes: a viewer reads the records as a server's replay.
#[test]
fn a_recorded_match_keeps_the_records_of_a_servers_replay() {
    let cfg = mid_config();
    let (mut local, _) = LocalMatch::new_recorded(&cfg, &[OrderDelay::NONE]).expect("a match");
    let attack = OutgoingOrder::unit(
        1,
        None,
        Order::Attack {
            target: dotaoss_proto::AttackTarget::Pos(map_of(cfg.map).fountains[1]),
        },
        dotaoss_proto::Tick::new(1),
        dotaoss_proto::QueueMode::Now,
    );
    local.step(&[&[attack], &[]]).expect("a step");
    local.step(&[&[], &[]]).expect("a step");
    let records = local.take_records();
    let ticks: Vec<u32> = records
        .iter()
        .filter_map(|record| match record {
            ReplayRecord::Orders { tick, .. } => Some(tick.index()),
            _ => None,
        })
        .collect();
    assert_eq!(
        ticks,
        [1, 2, 3],
        "one Orders record per tick, from the first"
    );
    let snapshots = records
        .iter()
        .filter(|record| matches!(record, ReplayRecord::Msg(ServerMsg::Spectate(rec)) if rec.view.viewer.is_none()))
        .count();
    assert_eq!(snapshots, 3, "the whole map's snapshot every tick");
    assert!(
        records.iter().any(|record| matches!(
            record,
            ReplayRecord::Orders { tick, orders } if *tick == dotaoss_proto::Tick::new(2) && orders.len() == 1
        )),
        "the order is kept on the tick it was applied"
    );
    assert!(
        local.take_records().is_empty(),
        "the records are handed out once"
    );
}

#[test]
fn calls_use_team_handles_on_the_stream_and_world_handles_on_the_tape() {
    use dotaoss_proto::{
        AbilitySlot, Audience, Body, EntityId, Heard, Line, ReplayRecord, SayRefusal, SlotId,
        Speaker, TeamCall,
    };
    let cfg = crate::game::tests::support::config();
    let (mut game, _) = LocalMatch::new_recorded(&cfg, &[]).expect("recorded match");
    game.take_records();
    let hero = game.hero_of(0).expect("hero");
    let handle = game.handle_of(0, hero).expect("hero is named");
    let call = |unit| Line {
        to: Audience::Team,
        body: Body::Call(TeamCall::AbilityStatus {
            unit,
            slot: AbilitySlot::of::<0>(),
        }),
    };
    let forged = call(EntityId::new(u32::MAX, 0));
    let valid = call(handle);
    let step = game
        .step_with_lines(&[&[]], &[&[forged, valid.clone()]])
        .unwrap();
    assert_eq!(
        step.streams[0][0],
        ServerMsg::SayRefused {
            reason: SayRefusal::NotAllowed
        },
    );
    let expected = Heard {
        tick: Some(dotaoss_proto::Tick::new(1)),
        from: Speaker::Seat(SlotId::of::<0>()),
        line: valid,
    };
    assert_eq!(step.streams[0][1], ServerMsg::Heard(expected.clone()));
    let record = game.take_records().remove(0);
    assert_eq!(
        record,
        ReplayRecord::Heard(Heard {
            line: call(crate::game::wire_id(hero)),
            ..expected
        }),
    );
}

/// A caller's order that says it was given on a view of a tick still to come
/// is answered as a network seat's would be, in any build: refused as
/// `NotReady`, the match going on.
#[test]
fn a_local_order_from_a_view_still_to_come_is_refused_and_the_match_goes_on() {
    use dotaoss_proto::RejectReason;
    let cfg = mid_config();
    let (mut local, _) = LocalMatch::new(&cfg, &[OrderDelay::NONE]).expect("a match");
    let hero = local.hero_of(0).expect("standing");
    let from = local.world().pos(hero).expect("standing");
    let walk = Order::Move {
        target: dotaoss_proto::NavTarget::Pos(from + Vec2::from_ints(300, 0)),
    };
    let refusals = |stream: &[ServerMsg]| -> Vec<(u32, RejectReason)> {
        stream
            .iter()
            .filter_map(|msg| match msg {
                ServerMsg::OrderRejected { seq, reason } => Some((*seq, *reason)),
                _ => None,
            })
            .collect()
    };
    for (seq, seen) in [(1, local.tick() + 50), (2, u32::MAX)] {
        let order = OutgoingOrder::unit(
            seq,
            None,
            walk,
            dotaoss_proto::Tick::new(seen),
            dotaoss_proto::QueueMode::Now,
        );
        let tick = local.tick();
        let streams = local.step(&[&[order], &[]]).expect("a step");
        assert_eq!(refusals(&streams[0]), [(seq, RejectReason::NotReady)]);
        assert_eq!(local.tick(), tick + 1, "the match went on");
    }
    assert_eq!(local.world().pos(hero), Some(from), "nothing walked it");
    let order = OutgoingOrder::unit(
        3,
        None,
        walk,
        dotaoss_proto::Tick::new(local.tick()),
        dotaoss_proto::QueueMode::Now,
    );
    let streams = local.step(&[&[order], &[]]).expect("a step");
    assert_eq!(refusals(&streams[0]), []);
    for _ in 0..5 {
        local.step(&[&[], &[]]).expect("a step");
    }
    assert_ne!(
        local.world().pos(hero),
        Some(from),
        "an order of now walks it"
    );
}

#[test]
fn neutral_items_enabled_by_default_in_standard_dota_match() {
    let mut lobby = crate::local::LocalLobby::new(
        dotaoss_core::DOTA_ID,
        dotaoss_proto::RulePreset::Default,
        1,
        true,
    )
    .expect("local lobby");
    for s in 0..10u8 {
        assert!(lobby.pick_and_ready(
            dotaoss_proto::SlotId::new(s).expect("slot fits"),
            dotaoss_proto::HeroId::AXE
        ));
    }
    let (local, _) = lobby.start().expect("standard dota match starts");
    assert!(
        local.world().neutral_crafting.enabled,
        "standard Dota 7.42a match must enable neutral item crafting (Madstone) by default"
    );
}

#[test]
fn local_lobby_state_steps_underlying_match_into_late_phase() {
    let mut lobby = crate::local::LocalLobby::new(
        dotaoss_core::DOTA_ID,
        dotaoss_proto::RulePreset::Default,
        71,
        true,
    )
    .expect("local lobby");
    // Advance 90s (15s into Late window: 75s select + 15s late => 15s left, 30 gold penalty).
    let msg = lobby.state(90_000);
    assert!(matches!(
        msg,
        dotaoss_proto::ServerMsg::LobbyState { pick, .. }
            if matches!(
                pick.as_ref(),
                dotaoss_proto::PickPhase::Late { left }
                    if *left == dotaoss_proto::GameSpan::from_millis(15_000)
            )
    ));
    for s in 0..10u8 {
        assert!(lobby.pick_and_ready(
            dotaoss_proto::SlotId::new(s).expect("slot fits"),
            dotaoss_proto::HeroId::AXE
        ));
    }
    let (local, _) = lobby.start().expect("match starts");
    assert_eq!(
        local.world().seats[0].unreliable_gold(),
        dotaoss_core::rules::STARTING_GOLD - 30,
        "LocalLobby must advance Match's own draft clock so late picks incur the 2g/s penalty"
    );
}

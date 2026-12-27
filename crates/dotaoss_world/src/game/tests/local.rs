//! An in-process match tells each seat exactly what a server would.

use dotaoss_core::{DOTA_ID, map_of, solo_mid_rules};
use dotaoss_proto::{
    DamageKind, EventKind, Order, OutgoingOrder, ReplayRecord, ServerMsg, Team, Vec2,
};

use crate::game::{MatchConfig, OrderDelay};
use crate::local::LocalMatch;

use super::support::{config, fiend_against_fiend};

pub fn mid_config() -> MatchConfig {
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
    let (mut local, _) =
        LocalMatch::new_with(&crate::KITS, &cfg, &[OrderDelay::NONE]).expect("a match");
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
        let events: Vec<&EventKind> = stream
            .iter()
            .filter_map(|msg| match msg {
                ServerMsg::Tick(record) => Some(&record.events),
                _ => None,
            })
            .flatten()
            .collect();
        assert!(
            events.iter().any(|event| matches!(
                event,
                EventKind::Died {
                    unit,
                    killer: Some(by),
                    ..
                } if *unit == creep && *by == killer
            )),
            "both sides see the hero kill the creep"
        );
        let paid = events.iter().find_map(|event| match event {
            EventKind::Paid {
                payment: dotaoss_proto::Payment::Gold { amount, .. },
                ..
            } => Some(*amount),
            _ => None,
        });
        if seat == 0 {
            assert!(paid.is_some_and(|gold| gold > 0));
        } else {
            assert_eq!(paid, None, "Dire must not see Radiant's creep gold");
        }
    }
}

/// What `examples/local_match.rs --replay` writes: a viewer reads the records as a server's replay.
#[test]
fn a_recorded_match_keeps_the_records_of_a_servers_replay() {
    let cfg = mid_config();
    let (mut local, _) =
        LocalMatch::new_recorded_with(&crate::KITS, &cfg, &[OrderDelay::NONE]).expect("a match");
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
    let (mut game, _) =
        LocalMatch::new_recorded_with(&crate::KITS, &cfg, &[]).expect("recorded match");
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
    let (mut local, _) =
        LocalMatch::new_with(&crate::KITS, &cfg, &[OrderDelay::NONE]).expect("a match");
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
    let mut lobby = crate::local::LocalLobby::new_with(
        &crate::KITS,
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
    let mut lobby = crate::local::LocalLobby::new_with(
        &crate::KITS,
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

#[test]
fn apply_setup_cheats_is_atomic_respects_bounds_and_records_contiguous_ticks() {
    use crate::LocalMatchKits as _;
    use crate::local::{LocalMatch, SetupCheatError};
    use dotaoss_proto::{
        Cheat, CheatGold, EntityId, RejectReason, ReplayRecord, ServerMsg, UnitKind,
    };
    let mut cfg = crate::game::tests::support::config();
    cfg.cheats = false;
    let (mut game, _) = LocalMatch::new_recorded(&cfg, &[]).expect("recorded local match");
    let slot0 = game.seat_slot(0).expect("slot 0");
    let recorded_ticks = |game: &mut LocalMatch| -> Vec<u32> {
        game.take_records()
            .into_iter()
            .filter_map(|rec| match rec {
                ReplayRecord::Msg(ServerMsg::Spectate(full)) => Some(full.tick.index()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(recorded_ticks(&mut game), vec![1]);

    // 1. Rejected batch leaves gold, tick, hash, and recording tape completely untouched.
    let gold_before = game.world().seats[0].gold;
    let hash_before = game.hash();
    let tick_before = game.tick();
    let bad_target = EntityId::new(u32::MAX, 1);
    let err = game.apply_setup_cheats(&[
        (
            slot0,
            Cheat::Gold {
                amount: CheatGold::of::<5000>(),
            },
        ),
        (
            slot0,
            Cheat::Destroy {
                target: dotaoss_proto::Target::Unit(bad_target),
            },
        ),
    ]);
    assert!(matches!(
        err,
        Err(SetupCheatError::Rejected { index: 1, .. })
    ));
    assert_eq!(game.world().seats[0].gold, gold_before);
    assert_eq!(game.hash(), hash_before);
    assert_eq!(game.tick(), tick_before);
    assert!(!game.world().cheats);
    assert!(recorded_ticks(&mut game).is_empty());

    // 2. Duplicate Destroy inside one batch rolls back cleanly on index 1.
    let tower = game
        .full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tower)
        .expect("a tower")
        .id;
    let dup_err = game.apply_setup_cheats(&[
        (
            slot0,
            Cheat::Destroy {
                target: dotaoss_proto::Target::Unit(tower),
            },
        ),
        (
            slot0,
            Cheat::Destroy {
                target: dotaoss_proto::Target::Unit(tower),
            },
        ),
    ]);
    assert!(matches!(
        dup_err,
        Err(SetupCheatError::Rejected { index: 1, .. })
    ));
    assert!(
        game.unit_alive(tower),
        "tower stays alive on rejected batch"
    );
    assert_eq!(game.hash(), hash_before);

    // 3. Persistent switches are rejected on a cheat-free match.
    for switch in [
        Cheat::Wtf { on: true },
        Cheat::AllVision { on: true },
        Cheat::CreepSpawning { on: false },
        Cheat::Invulnerable { on: true },
        Cheat::DemoTowers { on: false },
        Cheat::DemoCreeps { on: false },
    ] {
        assert_eq!(
            game.apply_setup_cheats(&[(slot0, switch)]),
            Err(SetupCheatError::Rejected {
                index: 0,
                reason: RejectReason::NoCheats,
            })
        );
        assert!(!game.apply_privileged_cheat(0, switch));
    }
    assert!(!game.world().wtf);
    assert!(!game.world().all_vision);
    assert!(!game.world().creeps_halted);
    assert!(!game.world().seats[0].invulnerable);

    // 4. Paused match refuses apply_setup_cheats without advancing.
    game.match_action(slot0, dotaoss_proto::MatchAction::DebugPause)
        .expect("debug pause");
    assert_eq!(
        game.apply_setup_cheats(&[(
            slot0,
            Cheat::Gold {
                amount: CheatGold::of::<100>(),
            },
        )]),
        Err(SetupCheatError::Paused)
    );
    assert_eq!(game.tick(), tick_before);
    game.resume_debug_pause();

    // 5. Stepping + valid apply_setup_cheats + stepping yields contiguous recorded ticks [1, 2, 3, 4].
    let _ = game.step(&[&[]]).expect("tick 2");
    let t2 = recorded_ticks(&mut game);
    assert_eq!(t2, vec![2]);
    game.apply_setup_cheats(&[(
        slot0,
        Cheat::Gold {
            amount: CheatGold::of::<250>(),
        },
    )])
    .expect("setup tick 3");
    let t3 = recorded_ticks(&mut game);
    assert_eq!(t3, vec![3]);
    assert_eq!(game.world().seats[0].gold, gold_before + 250);
    let _ = game.step(&[&[]]).expect("tick 4");
    let t4 = recorded_ticks(&mut game);
    assert_eq!(t4, vec![4]);

    // 6. Tick limit refuses further apply_setup_cheats.
    let mut limited = game.with_tick_limit(Some(4));
    assert_eq!(
        limited.apply_setup_cheats(&[(
            slot0,
            Cheat::Gold {
                amount: CheatGold::of::<100>(),
            },
        )]),
        Err(SetupCheatError::TickLimit { tick: 4, limit: 4 })
    );
    assert_eq!(limited.tick(), 4);
}

#[test]
fn ability_layout_check_does_not_leak_fogged_enemy_epoch_and_enforces_local_match() {
    use dotaoss_proto::{AbilitySlot, QueueMode, RecordedOrder, RejectReason, Target, Tick};

    let cfg = mid_config();
    let (mut game, _) =
        LocalMatch::new_with(&crate::KITS, &cfg, &[OrderDelay::NONE, OrderDelay::NONE])
            .expect("local match");
    let slot0 = game.seat_slot(0).expect("slot 0");
    let rad_e = game.hero_of(0).expect("rad hero");
    let dire_e = game.hero_of(1).expect("dire hero");

    // Place both heroes next to each other so seat 0 sees seat 1 once and receives its handle.
    let meet = Vec2::from_ints(7500, 7500);
    let far_fog = Vec2::from_ints(2000, 14000);
    game.world_mut().transform.get_mut(rad_e).unwrap().pos = meet;
    game.world_mut().transform.get_mut(dire_e).unwrap().pos = Vec2::from_ints(7700, 7500);
    game.world_mut().settle();
    game.restate();
    let enemy_id = game.handle_of(0, dire_e).expect("seat 0 sees enemy once");

    // Move enemy hero deep into fog and confirm seat 0 no longer sees it.
    game.world_mut().transform.get_mut(dire_e).unwrap().pos = far_fog;
    for _ in 0..10 {
        let _ = game.step(&[&[], &[]]).expect("step into fog");
    }
    let cast0 = Order::Cast {
        slot: AbilitySlot::of::<0>(),
        target: Target::None,
    };

    // Probe all guesses 0..64 via Match::check_ability_layout before the enemy's layout changes.
    let probe_machine = |game: &LocalMatch| -> Vec<Result<(), RejectReason>> {
        (0u32..64)
            .map(|g| {
                game.test_machine()
                    .check_ability_layout(slot0, Some(enemy_id), &cast0, Some(g))
            })
            .collect()
    };
    let before = probe_machine(&game);
    assert!(
        before.iter().all(|r| *r == Err(RejectReason::NotYourUnit)),
        "every foreign layout guess must return NotYourUnit uniformly"
    );

    // Advance enemy's private ability layout epoch while in fog.
    game.world_mut()
        .abilities
        .get_mut(dire_e)
        .unwrap()
        .advance_layout_epoch();
    let after = probe_machine(&game);
    assert_eq!(
        before, after,
        "foreign layout probes must be invariant to fogged enemy layout epoch changes"
    );

    // LocalMatch::step must reject foreign unit with NotYourUnit regardless of layout guess,
    // and reject stale layout on own hero with EmptySlot.
    let seen = Tick::new(game.tick());
    let probe_orders = [
        OutgoingOrder {
            seq: 1,
            seen,
            layout: Some(0),
            order: RecordedOrder::Unit {
                unit: Some(enemy_id),
                order: cast0,
                queue: QueueMode::Now,
            },
        },
        OutgoingOrder {
            seq: 2,
            seen,
            layout: Some(99),
            order: RecordedOrder::Unit {
                unit: Some(enemy_id),
                order: cast0,
                queue: QueueMode::Now,
            },
        },
        OutgoingOrder {
            seq: 3,
            seen,
            layout: Some(99),
            order: RecordedOrder::Unit {
                unit: None,
                order: cast0,
                queue: QueueMode::Now,
            },
        },
    ];
    let streams = game.step(&[&probe_orders, &[]]).expect("probe step");
    let rejections: Vec<(u32, RejectReason)> = streams[0]
        .iter()
        .filter_map(|m| match m {
            ServerMsg::OrderRejected { seq, reason } => Some((*seq, *reason)),
            _ => None,
        })
        .collect();
    assert_eq!(
        rejections,
        vec![
            (1, RejectReason::NotYourUnit),
            (2, RejectReason::NotYourUnit),
            (3, RejectReason::EmptySlot),
        ],
        "LocalMatch must check ownership before layout and enforce stale layout on own unit"
    );
}

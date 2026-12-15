//! Contract tests for the unified `dotaoss_bot` SDK (`StockBot`, `BotSession`, `Memory`,
//! `estimate`, admission legality, order limits, replay corpus survival, and pinned digests).

use std::io::Cursor;
use std::sync::Arc;

use dotaoss_bot::{
    AbilityEvalContext, AbilityObservation, Bot, BotRng, BotSession, CommandError, Commands,
    DraftTurn, Turn,
    estimate::{magic_reaches, mitigated, spell_damage, spell_reaches},
    memory::Memory,
    orders::{Delivery, delivery},
    stock::StockBot,
};
use dotaoss_client::{Ingested, IssuedOrder, Lobby, MatchStatic, SessionOptions};
use dotaoss_core::admission::Verdict;
use dotaoss_core::{Catalogue, DOTA_ID, ITEM_DEBUFF_IMMUNITY_EFFECT, rules, rules_for};
use dotaoss_proto::{
    AbilityId, DamageKind, Fixed, HeroId, MapId, Order, OutgoingOrder, Pick, ReplayRecord,
    RulePreset, ServerMsg, SlotId, StatusFlags, Target, Team, Tick, TickMode, UnitKind,
    limits::MAX_ORDERS_PER_TICK,
};
use dotaoss_replay::{reader::ReplayPlayer, writer::ReplayWriter};
use dotaoss_world::{MatchConfig, OrderDelay, local::LocalMatch};

fn open_match(
    heroes: &[(Team, HeroId)],
    map: MapId,
    preset: RulePreset,
) -> (LocalMatch, Vec<BotSession>, Vec<ServerMsg>) {
    let config = MatchConfig {
        match_id: 7,
        master_key: [7; 32],
        stream: 1,
        picks: heroes
            .iter()
            .enumerate()
            .map(|(slot, &(team, hero))| Pick {
                slot: SlotId(slot as u8),
                team,
                hero,
            })
            .collect(),
        map,
        rules: rules_for(map, preset),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats: false,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        starting_gold_lost: Vec::new(),
        catalogue: Catalogue::FULL,
        economy_events: Vec::new(),
    };
    let (game, opening) = LocalMatch::new(&config, &[OrderDelay::NONE]).expect("valid local match");
    let seat0_opening = opening[0].clone();
    let info = match &opening[0][0] {
        ServerMsg::MatchStart { info } => info.clone(),
        other => panic!("expected MatchStart, got {other:?}"),
    };
    let statics = MatchStatic::new(&info).expect("valid match statics");
    let mut sessions = Vec::with_capacity(heroes.len());
    for (index, messages) in opening.into_iter().enumerate() {
        let mut session = BotSession::seat(
            Arc::clone(&statics),
            SlotId(index as u8),
            Some(heroes[index].1),
            SessionOptions::default(),
        )
        .expect("seat session");
        for message in messages {
            if !matches!(message, ServerMsg::MatchStart { .. }) {
                session.ingest(message, &mut ()).expect("opening message");
            }
        }
        sessions.push(session);
    }
    (game, sessions, seat0_opening)
}

fn fold_stream(session: &mut BotSession, stream: Vec<ServerMsg>) {
    for msg in stream {
        assert!(
            !matches!(msg, ServerMsg::OrderRejected { .. }),
            "server rejected an emitted bot order: {msg:?}"
        );
        session.ingest(msg, &mut ()).expect("fold message");
    }
}

fn hash_bytes(hash: &mut u64, bytes: &[u8]) {
    for &byte in bytes {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
}

struct RunSummary {
    commands: Vec<(u32, SlotId, IssuedOrder)>,
    max_per_seat_tick: usize,
    world_hash: u64,
    digest: u64,
}

fn run_stock_match(
    heroes: &[(Team, HeroId)],
    preset: RulePreset,
    ticks: usize,
    seeds: [u64; 2],
    verify_admission: bool,
) -> RunSummary {
    let (mut game, mut sessions, _) = open_match(heroes, DOTA_ID, preset);
    let radiant_slots: Vec<SlotId> = heroes
        .iter()
        .enumerate()
        .filter(|(_, (team, _))| *team == Team::Radiant)
        .map(|(idx, _)| SlotId(idx as u8))
        .collect();
    let dire_slots: Vec<SlotId> = heroes
        .iter()
        .enumerate()
        .filter(|(_, (team, _))| *team == Team::Dire)
        .map(|(idx, _)| SlotId(idx as u8))
        .collect();
    let mut radiant = StockBot::new(radiant_slots.clone()).expect("radiant StockBot");
    let mut dire = StockBot::new(dire_slots.clone()).expect("dire StockBot");
    let mut radiant_rng = BotRng::new(seeds[0]);
    let mut dire_rng = BotRng::new(seeds[1]);
    let mut radiant_out = Commands::for_seats(&radiant_slots).expect("radiant commands");
    let mut dire_out = Commands::for_seats(&dire_slots).expect("dire commands");

    let mut commands = Vec::new();
    let mut max_per_seat_tick = 0usize;
    let mut digest = 0xcbf2_9ce4_8422_2325_u64;

    for _ in 0..ticks {
        let tick = sessions[0].current().expect("current view").tick();
        radiant_out.clear();
        dire_out.clear();

        let rad_refs: Vec<&BotSession> = radiant_slots
            .iter()
            .map(|slot| &sessions[usize::from(slot.0)])
            .collect();
        radiant
            .think(
                Turn {
                    tick,
                    sessions: &rad_refs,
                    rng: &mut radiant_rng,
                },
                &mut radiant_out,
            )
            .expect("radiant think");

        let dire_refs: Vec<&BotSession> = dire_slots
            .iter()
            .map(|slot| &sessions[usize::from(slot.0)])
            .collect();
        dire.think(
            Turn {
                tick,
                sessions: &dire_refs,
                rng: &mut dire_rng,
            },
            &mut dire_out,
        )
        .expect("dire think");

        let mut per_seat_emitted = vec![0usize; sessions.len()];
        let mut outgoing: Vec<Vec<OutgoingOrder>> = vec![Vec::new(); sessions.len()];

        for (slot, &order) in radiant_out.iter().chain(dire_out.iter()) {
            let idx = usize::from(slot.0);
            per_seat_emitted[idx] += 1;
            commands.push((tick.index(), slot, order));
            hash_bytes(&mut digest, &tick.index().to_le_bytes());
            hash_bytes(&mut digest, &[slot.0]);
            let encoded = dotaoss_proto::encode_frame_to_vec(&order.order).expect("encode order");
            hash_bytes(&mut digest, &encoded);

            let session = &mut sessions[idx];
            if verify_admission {
                let verdict = session
                    .seated()
                    .expect("seated session")
                    .check(&order)
                    .expect("check admission");
                assert!(
                    !matches!(verdict, Verdict::Illegal(_)),
                    "StockBot emitted illegal command at tick {} slot {}: {:?} -> {:?}",
                    tick.index(),
                    slot.0,
                    order,
                    verdict
                );
            }
            if delivery(session, order) == Delivery::Send {
                let mut seat = session.seated().expect("seated session");
                let seen = seat.latest();
                seat.issue(order, seen, |wire| {
                    outgoing[idx].push(*wire);
                    Ok::<(), std::convert::Infallible>(())
                })
                .expect("admitted StockBot order must issue cleanly");
            }
        }
        for count in per_seat_emitted {
            max_per_seat_tick = max_per_seat_tick.max(count);
        }

        let slices: Vec<&[OutgoingOrder]> = outgoing.iter().map(Vec::as_slice).collect();
        let replies = game.step(&slices).expect("step match");
        for (session, stream) in sessions.iter_mut().zip(replies) {
            fold_stream(session, stream);
        }
    }

    let world_hash = game.hash();
    hash_bytes(&mut digest, &world_hash.to_le_bytes());
    RunSummary {
        commands,
        max_per_seat_tick,
        world_hash,
        digest,
    }
}

fn solo_mid_roster() -> Vec<(Team, HeroId)> {
    vec![
        (Team::Radiant, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::SHADOW_FIEND),
    ]
}

fn full_5v5_roster() -> Vec<(Team, HeroId)> {
    vec![
        (Team::Radiant, HeroId::SVEN),
        (Team::Radiant, HeroId::LINA),
        (Team::Radiant, HeroId::AXE),
        (Team::Radiant, HeroId::LION),
        (Team::Radiant, HeroId::CRYSTAL_MAIDEN),
        (Team::Dire, HeroId::JUGGERNAUT),
        (Team::Dire, HeroId::SHADOW_FIEND),
        (Team::Dire, HeroId::TIDEHUNTER),
        (Team::Dire, HeroId::EARTHSHAKER),
        (Team::Dire, HeroId::WITCH_DOCTOR),
    ]
}

#[test]
fn same_seed_same_commands() {
    let roster = solo_mid_roster();
    let first = run_stock_match(&roster, RulePreset::SoloMid, 90, [11, 29], false);
    let second = run_stock_match(&roster, RulePreset::SoloMid, 90, [11, 29], false);
    assert!(!first.commands.is_empty(), "StockBot must emit commands");
    assert_eq!(first.commands, second.commands);
    assert_eq!(first.world_hash, second.world_hash);
    assert_eq!(first.digest, second.digest);
}

#[test]
fn no_emitted_command_illegal() {
    let solo = run_stock_match(
        &solo_mid_roster(),
        RulePreset::SoloMid,
        120,
        [101, 202],
        true,
    );
    assert!(!solo.commands.is_empty());
    let five = run_stock_match(
        &full_5v5_roster(),
        RulePreset::Default,
        60,
        [303, 404],
        true,
    );
    assert!(!five.commands.is_empty());
}

#[test]
fn never_exceeds_order_limit() {
    let solo = run_stock_match(&solo_mid_roster(), RulePreset::SoloMid, 90, [1, 2], false);
    assert!(solo.max_per_seat_tick <= MAX_ORDERS_PER_TICK);
    let five = run_stock_match(&full_5v5_roster(), RulePreset::Default, 60, [3, 4], false);
    assert!(five.max_per_seat_tick <= MAX_ORDERS_PER_TICK);

    let mut commands = Commands::for_seats(&[SlotId(0)]).unwrap();
    let stop = IssuedOrder::hero(Order::Move {
        target: Target::None,
    });
    for _ in 0..MAX_ORDERS_PER_TICK {
        commands.push(SlotId(0), stop).unwrap();
    }
    assert_eq!(commands.push(SlotId(0), stop), Err(CommandError::Full));
}

#[test]
fn survives_recorded_corpus() {
    let roster = solo_mid_roster();
    let (mut game, mut sessions, opening) = open_match(&roster, DOTA_ID, RulePreset::SoloMid);
    let mut writer = ReplayWriter::buffered_with_keyframes(None, false, false).expect("writer");
    for msg in &opening {
        writer.record(&ReplayRecord::Msg(msg.clone()));
    }

    let mut live_bot = StockBot::new(vec![SlotId(0)]).unwrap();
    let mut live_rng = BotRng::new(77);
    let mut live_out = Commands::for_seats(&[SlotId(0)]).unwrap();
    let mut live_log = Vec::new();

    for _ in 0..60 {
        let tick = sessions[0].current().unwrap().tick();
        live_out.clear();
        live_bot
            .think(
                Turn {
                    tick,
                    sessions: &[&sessions[0]],
                    rng: &mut live_rng,
                },
                &mut live_out,
            )
            .unwrap();
        let mut outgoing = Vec::new();
        for (slot, &order) in live_out.iter() {
            live_log.push((tick.index(), slot, order));
            if delivery(&sessions[0], order) == Delivery::Send {
                let mut seat = sessions[0].seated().unwrap();
                let seen = seat.latest();
                seat.issue(order, seen, |wire| {
                    outgoing.push(*wire);
                    Ok::<(), std::convert::Infallible>(())
                })
                .unwrap();
            }
        }
        let replies = game.step(&[&outgoing, &[]]).unwrap();
        for msg in &replies[0] {
            writer.record(&ReplayRecord::Msg(msg.clone()));
        }
        for (session, stream) in sessions.iter_mut().zip(replies) {
            for msg in stream {
                session.ingest(msg, &mut ()).unwrap();
            }
        }
    }

    let (stats, buffers) = writer.finish_buffered();
    assert!(!stats.truncated);
    let replay_bytes = buffers.expect("buffered replay").replay;

    let mut player = ReplayPlayer::from_reader(Cursor::new(replay_bytes));
    let mut replay_session: Option<BotSession> = None;
    let mut replay_bot = StockBot::new(vec![SlotId(0)]).unwrap();
    let mut replay_rng = BotRng::new(77);
    let mut replay_out = Commands::for_seats(&[SlotId(0)]).unwrap();
    let mut replay_log = Vec::new();

    let mut replay_ticks = 0usize;
    while !player.finished() {
        let batch = player.read_messages_through(u32::MAX);
        if batch.is_empty() {
            break;
        }
        for msg in batch {
            if let ServerMsg::MatchStart { info } = msg {
                let statics = MatchStatic::new(&info).unwrap();
                replay_session = Some(
                    BotSession::seat(
                        statics,
                        SlotId(0),
                        Some(HeroId::SHADOW_FIEND),
                        SessionOptions::default(),
                    )
                    .unwrap(),
                );
                continue;
            }
            let session = replay_session.as_mut().expect("MatchStart preceded frames");
            if matches!(
                session.ingest(msg, &mut ()).unwrap(),
                Ingested::TickComplete { .. }
            ) {
                let tick = session.current().unwrap().tick();
                if replay_ticks >= 60 {
                    break;
                }
                replay_ticks += 1;
                replay_out.clear();
                replay_bot
                    .think(
                        Turn {
                            tick,
                            sessions: &[session],
                            rng: &mut replay_rng,
                        },
                        &mut replay_out,
                    )
                    .unwrap();
                for (slot, &order) in replay_out.iter() {
                    replay_log.push((tick.index(), slot, order));
                }
            }
        }
    }
    assert!(
        player.error().is_none(),
        "replay error: {:?}",
        player.error()
    );
    assert_eq!(replay_ticks, 60);
    assert!(!live_log.is_empty());
    assert_eq!(replay_log, live_log);
}

#[test]
fn stock_bot_solo_mid_and_5v5_digests_are_pinned() {
    let solo = run_stock_match(&solo_mid_roster(), RulePreset::SoloMid, 120, [7, 13], false);
    let five = run_stock_match(&full_5v5_roster(), RulePreset::Default, 60, [19, 23], false);
    // Pinned deterministic digests for StockBot Solo Mid (120 ticks) and 5v5 (60 ticks).
    assert_eq!(
        (solo.digest, solo.world_hash),
        (0xdaba_91b6_c63a_00f4, 0xbd73_e00a_21f6_b099),
        "solo digest=0x{:016x} world_hash=0x{:016x}",
        solo.digest,
        solo.world_hash
    );
    assert_eq!(
        (five.digest, five.world_hash),
        (0x850b_2b5a_7aef_86dd, 0x5e53_82d6_c9cc_79c6),
        "5v5 digest=0x{:016x} world_hash=0x{:016x}",
        five.digest,
        five.world_hash
    );
}

#[test]
fn draft_default_is_a_noop() {
    let mut bot = StockBot::new(vec![SlotId(0)]).unwrap();
    let mut out = Commands::for_seats(&[SlotId(0)]).unwrap();
    let mut rng = BotRng::new(9);
    let lobby = Lobby::default();
    bot.draft(
        DraftTurn {
            tick: Tick::ZERO,
            lobby: &lobby,
            rng: &mut rng,
        },
        &mut out,
    )
    .expect("default Bot::draft succeeds");
    assert_eq!(out.iter().count(), 0);
}

#[test]
fn memory_refuses_repeated_missing_and_foreign_observations() {
    let (mut game, mut sessions, _) = open_match(&solo_mid_roster(), DOTA_ID, RulePreset::SoloMid);
    let mut memory = Memory::new();
    let hero = sessions[0].own_hero().unwrap();
    let seen = (sessions[0].current().unwrap().tick, hero.pos);
    memory.observe(&sessions[0]).unwrap();
    assert_eq!(memory.last_seen(hero.id), Some(seen));
    let repeated = "repeated or missing bot turn";
    assert_eq!(memory.observe(&sessions[0]).err().unwrap().0, repeated);
    assert_eq!(
        memory.observe(&sessions[1]).err().unwrap().0,
        "bot seat or match changed"
    );
    for _ in 0..2 {
        let replies = game.step(&[&[], &[]]).unwrap();
        for (session, stream) in sessions.iter_mut().zip(replies) {
            for msg in stream {
                session.ingest(msg, &mut ()).unwrap();
            }
        }
    }
    assert_eq!(memory.observe(&sessions[0]).err().unwrap().0, repeated);
}

fn project_spell(id: AbilityId, kind: UnitKind, immune: bool) -> f64 {
    let (_, sessions, _) = open_match(&solo_mid_roster(), DOTA_ID, RulePreset::SoloMid);
    let mut actor = sessions[0].own_hero().expect("hero").clone();
    let mut ability = actor.abilities[0];
    ability.id = id;
    ability.level = Some(1);
    ability.cooldown_left = 0;
    actor.abilities = vec![ability];
    let mut target = actor.clone();
    target.kind = kind;
    target.statuses.bits = if immune { StatusFlags::MAGIC_IMMUNE } else { 0 };
    spell_damage(
        AbilityObservation {
            actor: &actor,
            target: &target,
            clock: 0,
            schedule: rules::Schedule::of(0),
        },
        &AbilityEvalContext::from_unit(&actor),
        3.0,
        7,
        false,
    )
    .0
}

#[test]
fn nonpiercing_magic_estimates_use_avatar_resistance_without_applying_it_twice() {
    let (_, sessions, _) = open_match(&solo_mid_roster(), DOTA_ID, RulePreset::SoloMid);
    let mut target = sessions[0].own_hero().unwrap().clone();
    let definition = dotaoss_core::ability_def(AbilityId::RAZE_NEAR).unwrap();
    target.statuses.bits = StatusFlags::MAGIC_IMMUNE;
    target.effects.push(dotaoss_proto::EffectView {
        effective_controls: 0,
        id: ITEM_DEBUFF_IMMUNITY_EFFECT,
        ticks_left: None,
        stacks: None,
        caster: None,
        inflictor: None,
        ticks_total: None,
    });
    assert!(spell_reaches(
        definition,
        &target,
        DamageKind::Magical,
        magic_reaches(&target)
    ));
    target.magic_resist = Fixed::from_ratio(6000, rules::NOMINAL_BP);
    assert!((mitigated(100.0, DamageKind::Magical, &target) - 40.0).abs() < 1e-3);
}

#[test]
fn observed_debuff_immunity_without_an_effect_still_allows_magic_damage() {
    let (_, sessions, _) = open_match(&solo_mid_roster(), DOTA_ID, RulePreset::SoloMid);
    let mut target = sessions[0].own_hero().unwrap().clone();
    let definition = dotaoss_core::ability_def(AbilityId::RAZE_NEAR).unwrap();
    target.statuses.bits = StatusFlags::MAGIC_IMMUNE;
    target.effects.clear();
    target.magic_resist = Fixed::from_ratio(6000, rules::NOMINAL_BP);
    assert!(spell_reaches(
        definition,
        &target,
        DamageKind::Magical,
        magic_reaches(&target)
    ));
    assert!(!spell_reaches(
        definition,
        &target,
        DamageKind::Pure,
        magic_reaches(&target)
    ));
    assert!((mitigated(100.0, DamageKind::Magical, &target) - 40.0).abs() < 1e-3);
}

#[test]
fn dismember_estimates_piercing_damage_through_magic_immunity() {
    let through_immunity = project_spell(AbilityId::DISMEMBER, UnitKind::Hero, true);
    assert!(through_immunity > 0.0);
    assert_eq!(
        through_immunity,
        project_spell(AbilityId::DISMEMBER, UnitKind::Hero, false),
        "Dismember pierces debuff immunity"
    );
}

#[test]
fn hook_estimates_exclude_couriers() {
    assert_eq!(
        project_spell(AbilityId::MEAT_HOOK, UnitKind::Courier, true),
        0.0
    );
    // 7.42a COUR-14: Couriers are ancient and excluded from area/hook spell hits.
    assert_eq!(
        project_spell(AbilityId::MEAT_HOOK, UnitKind::Courier, false),
        0.0
    );
}

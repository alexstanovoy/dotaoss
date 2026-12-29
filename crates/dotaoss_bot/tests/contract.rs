//! Contract tests for `dotaoss_bot` (`StockBot` admission legality, replay corpus determinism,
//! and pinned Solo Mid / 5v5 deterministic digests).

use dotaoss_world::LocalMatchKits as _;
use std::io::Cursor;

use dotaoss_bot::StockBot;
use dotaoss_bot_sdk::{
    Bot, BotRng, BotSession, Commands, Turn,
    orders::{Delivery, delivery},
    test_support::{
        CONTRACT_PREGAME_TICKS, POST_HORN_TICKS, RunSummary, full_5v5_roster, open_sessions,
        run_match_with_bots, solo_mid_roster,
    },
};
use dotaoss_client_sdk::{Ingested, MatchStatic, SessionOptions};
use dotaoss_core::{Catalogue, DOTA_ID, rules_for};
use dotaoss_proto::{
    HeroId, MapId, Pick, ReplayRecord, RulePreset, ServerMsg, SlotId, Team, TickMode, Ticks,
};
use dotaoss_replay::{reader::ReplayPlayer, writer::ReplayWriter};
use dotaoss_world::{MatchConfig, OrderDelay, local::LocalMatch};

fn open_match(
    heroes: &[(Team, HeroId)],
    map: MapId,
    preset: RulePreset,
) -> (LocalMatch, Vec<BotSession>, Vec<ServerMsg>) {
    let mut match_rules = rules_for(map, preset);
    match_rules.pregame_ticks = Ticks::new(CONTRACT_PREGAME_TICKS);
    let config = MatchConfig {
        match_id: 7,
        master_key: [7; 32],
        stream: 1,
        picks: heroes
            .iter()
            .enumerate()
            .map(|(slot, &(team, hero))| Pick {
                slot: SlotId::new(slot as u8).expect("slot"),
                team,
                hero,
            })
            .collect(),
        map,
        rules: match_rules,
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
    let (sessions, seat0_opening) = open_sessions(heroes, opening);
    (game, sessions, seat0_opening)
}

fn run_stock_match(
    heroes: &[(Team, HeroId)],
    preset: RulePreset,
    ticks: usize,
    seeds: [u64; 2],
    verify_admission: bool,
) -> RunSummary {
    let radiant_slots: Vec<SlotId> = heroes
        .iter()
        .enumerate()
        .filter(|(_, (team, _))| *team == Team::Radiant)
        .map(|(idx, _)| SlotId::new(idx as u8).expect("slot"))
        .collect();
    let dire_slots: Vec<SlotId> = heroes
        .iter()
        .enumerate()
        .filter(|(_, (team, _))| *team == Team::Dire)
        .map(|(idx, _)| SlotId::new(idx as u8).expect("slot"))
        .collect();
    let mut radiant = StockBot::new(radiant_slots).expect("radiant StockBot");
    let mut dire = StockBot::new(dire_slots).expect("dire StockBot");
    let (mut game, sessions, _) = open_match(heroes, DOTA_ID, preset);
    run_match_with_bots(
        &mut game,
        sessions,
        ticks,
        seeds,
        verify_admission,
        &mut radiant,
        &mut dire,
        |game, slices| game.step(slices).expect("step match"),
        LocalMatch::hash,
    )
}

#[test]
fn no_emitted_command_illegal() {
    let solo = run_stock_match(
        &solo_mid_roster(),
        RulePreset::SoloMid,
        POST_HORN_TICKS,
        [101, 202],
        true,
    );
    assert!(!solo.commands.is_empty());
    assert!(
        solo.lane_creeps_seen > 0 && solo.combat_orders > 0 && solo.damage_events > 0,
        "solo run must reach post-horn lane fighting: creeps={} combat={} damage={}",
        solo.lane_creeps_seen,
        solo.combat_orders,
        solo.damage_events
    );
    let five = run_stock_match(
        &full_5v5_roster(),
        RulePreset::Default,
        POST_HORN_TICKS,
        [303, 404],
        true,
    );
    assert!(!five.commands.is_empty());
    assert!(
        five.lane_creeps_seen > 0 && five.combat_orders > 0 && five.damage_events > 0,
        "5v5 run must reach post-horn lane fighting: creeps={} combat={} damage={}",
        five.lane_creeps_seen,
        five.combat_orders,
        five.damage_events
    );
}

#[test]
fn survives_recorded_corpus() {
    let roster = solo_mid_roster();
    let (mut game, mut sessions, opening) = open_match(&roster, DOTA_ID, RulePreset::SoloMid);
    let mut writer = ReplayWriter::buffered_with_keyframes(None, false, false).expect("writer");
    for msg in &opening {
        writer.record(&ReplayRecord::Msg(msg.clone()));
    }

    let mut radiant_bot = StockBot::new(vec![SlotId::of::<0>()]).unwrap();
    let mut dire_bot = StockBot::new(vec![SlotId::of::<1>()]).unwrap();
    let mut radiant_rng = BotRng::new(77);
    let mut dire_rng = BotRng::new(88);
    let mut radiant_out = Commands::for_seats(&[SlotId::of::<0>()]).unwrap();
    let mut dire_out = Commands::for_seats(&[SlotId::of::<1>()]).unwrap();
    let mut live_log = Vec::new();
    let mut lane_creeps_seen = 0usize;

    for _ in 0..POST_HORN_TICKS {
        let tick = sessions[0].current().unwrap().tick;
        lane_creeps_seen += sessions[0]
            .current()
            .unwrap()
            .units
            .iter()
            .filter(|unit| dotaoss_core::kind_def(unit.kind).lane_creep)
            .count();
        radiant_out.clear();
        dire_out.clear();
        radiant_bot
            .think(
                Turn {
                    tick,
                    sessions: &[&sessions[0]],
                    rng: &mut radiant_rng,
                },
                &mut radiant_out,
            )
            .unwrap();
        dire_bot
            .think(
                Turn {
                    tick,
                    sessions: &[&sessions[1]],
                    rng: &mut dire_rng,
                },
                &mut dire_out,
            )
            .unwrap();
        let mut outgoing = [Vec::new(), Vec::new()];
        for (slot, order) in radiant_out.iter() {
            live_log.push((tick.index(), slot, order.clone()));
            if delivery(&sessions[0], order.clone()) == Delivery::Send {
                let mut seat = sessions[0].seated().unwrap();
                let seen = seat.latest();
                seat.issue(order.clone(), seen, |wire| {
                    outgoing[0].push(wire.clone());
                    Ok::<(), std::convert::Infallible>(())
                })
                .unwrap();
            }
        }
        for (_, order) in dire_out.iter() {
            if delivery(&sessions[1], order.clone()) == Delivery::Send {
                let mut seat = sessions[1].seated().unwrap();
                let seen = seat.latest();
                seat.issue(order.clone(), seen, |wire| {
                    outgoing[1].push(wire.clone());
                    Ok::<(), std::convert::Infallible>(())
                })
                .unwrap();
            }
        }
        let replies = game.step(&[&outgoing[0], &outgoing[1]]).unwrap();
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
    assert!(
        lane_creeps_seen > 0,
        "recorded match must enter post-horn play"
    );
    let replay_bytes = buffers.expect("buffered replay").replay;

    let mut player = ReplayPlayer::from_reader(Cursor::new(replay_bytes));
    let mut replay_session: Option<BotSession> = None;
    let mut replay_bot = StockBot::new(vec![SlotId::of::<0>()]).unwrap();
    let mut replay_rng = BotRng::new(77);
    let mut replay_out = Commands::for_seats(&[SlotId::of::<0>()]).unwrap();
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
                        SlotId::of::<0>(),
                        Some(HeroId::SHADOW_FIEND),
                        SessionOptions::default(),
                    )
                    .unwrap(),
                );
                continue;
            }
            let session = replay_session.as_mut().expect("MatchStart preceded frames");
            if matches!(session.ingest(msg, &mut ()).unwrap(), Ingested::Tick { .. }) {
                let tick = session.current().unwrap().tick;
                if replay_ticks >= POST_HORN_TICKS {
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
                for (slot, order) in replay_out.iter() {
                    replay_log.push((tick.index(), slot, order.clone()));
                }
            }
        }
    }
    assert!(
        player.error().is_none(),
        "replay error: {:?}",
        player.error()
    );
    assert_eq!(replay_ticks, POST_HORN_TICKS);
    assert!(!live_log.is_empty());
    assert_eq!(replay_log, live_log);
}

#[test]
fn stock_bot_solo_mid_and_5v5_digests_are_pinned() {
    let solo = run_stock_match(
        &solo_mid_roster(),
        RulePreset::SoloMid,
        POST_HORN_TICKS,
        [7, 13],
        false,
    );
    let five = run_stock_match(
        &full_5v5_roster(),
        RulePreset::Default,
        POST_HORN_TICKS,
        [19, 23],
        false,
    );
    assert!(solo.lane_creeps_seen > 0 && solo.combat_orders > 0 && solo.damage_events > 0);
    assert!(five.lane_creeps_seen > 0 && five.combat_orders > 0 && five.damage_events > 0);
    // Pinned deterministic digests for StockBot Solo Mid and 5v5 over 1,200 post-horn ticks
    // (hashing every IssuedOrder's unit, queue, and order plus final world hash).
    assert_eq!(
        (solo.digest, solo.world_hash),
        (0x492d_8878_c67a_e56a, 0x58d7_fff7_7660_8ac9),
        "solo digest=0x{:016x} world_hash=0x{:016x}",
        solo.digest,
        solo.world_hash
    );
    assert_eq!(
        (five.digest, five.world_hash),
        (0x0afa_4537_5e36_43a3, 0x88a4_8af3_0c7a_3fc0),
        "5v5 digest=0x{:016x} world_hash=0x{:016x}",
        five.digest,
        five.world_hash
    );
}

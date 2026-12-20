//! Contract tests for the unified `dotaoss_bot_sdk` SDK (`StockBot`, `BotSession`, `Memory`,
//! `estimate`, admission legality, order limits, replay corpus survival, and pinned digests).

use std::io::Cursor;
use std::num::NonZeroU64;
use std::sync::Arc;

use dotaoss_bot_sdk::{
    AbilityEvalContext, AbilityObservation, Bot, BotError, BotRng, BotSession, Commands, Turn,
    estimate::{magic_reaches, mitigated, spell_damage, spell_reaches},
    memory::Memory,
    orders::{Delivery, delivery},
    stock::StockBot,
};
use dotaoss_client::{Ingested, IssuedOrder, MatchStatic, SessionOptions};
use dotaoss_core::admission::Verdict;
use dotaoss_core::{Catalogue, DOTA_ID, ITEM_DEBUFF_IMMUNITY_EFFECT, rules, rules_for};
use dotaoss_proto::{
    AbilityId, DamageKind, Fixed, HeroId, MapId, Order, OutgoingOrder, Pick, ReplayRecord,
    RulePreset, ServerMsg, SlotId, StatusFlags, Target, Team, TickMode, Ticks, UnitKind, Vec2,
};
use dotaoss_replay::{reader::ReplayPlayer, writer::ReplayWriter};
use dotaoss_world::{MatchConfig, OrderDelay, local::LocalMatch};

/// Shortened pregame (1 second) so 1,200-tick contract runs enter real post-horn creep waves and
/// lane fighting rather than stopping inside pregame walk-to-lane.
const CONTRACT_PREGAME_TICKS: u32 = 30;
const POST_HORN_TICKS: usize = 1_200;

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
                slot: SlotId(slot as u8),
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

fn hash_issued_order(hash: &mut u64, tick: u32, slot: SlotId, order: IssuedOrder) {
    hash_bytes(hash, &tick.to_le_bytes());
    hash_bytes(hash, &[slot.0]);
    match order.unit {
        Some(id) => {
            hash_bytes(hash, &[1]);
            hash_bytes(hash, &id.index().to_le_bytes());
            hash_bytes(hash, &id.generation().to_le_bytes());
        }
        None => hash_bytes(hash, &[0]),
    }
    hash_bytes(hash, &[u8::from(order.queue)]);
    let encoded = dotaoss_proto::encode_frame_to_vec(&order.order).expect("encode order");
    hash_bytes(hash, &encoded);
}

struct RunSummary {
    commands: Vec<(u32, SlotId, IssuedOrder)>,
    world_hash: u64,
    digest: u64,
    lane_creeps_seen: usize,
    combat_orders: usize,
    damage_events: usize,
}

fn run_match_with_bots<R: Bot, D: Bot>(
    heroes: &[(Team, HeroId)],
    preset: RulePreset,
    ticks: usize,
    seeds: [u64; 2],
    verify_admission: bool,
    radiant: &mut R,
    dire: &mut D,
) -> RunSummary {
    let (mut game, mut sessions, _) = open_match(heroes, DOTA_ID, preset);
    let radiant_slots = radiant.seats().to_vec();
    let dire_slots = dire.seats().to_vec();
    let mut radiant_rng = BotRng::new(seeds[0]);
    let mut dire_rng = BotRng::new(seeds[1]);
    let mut radiant_out = Commands::for_seats(&radiant_slots).expect("radiant commands");
    let mut dire_out = Commands::for_seats(&dire_slots).expect("dire commands");

    let mut commands = Vec::new();
    let mut digest = 0xcbf2_9ce4_8422_2325_u64;
    let mut lane_creeps_seen = 0usize;
    let mut combat_orders = 0usize;
    let mut damage_events = 0usize;

    for _ in 0..ticks {
        let tick = sessions[0].current().expect("current view").tick;
        for session in &sessions {
            if let Some(view) = session.current() {
                lane_creeps_seen += view
                    .units
                    .iter()
                    .filter(|unit| dotaoss_core::kind_def(unit.kind).lane_creep)
                    .count();
            }
        }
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

        let mut outgoing: Vec<Vec<OutgoingOrder>> = vec![Vec::new(); sessions.len()];

        for (slot, order) in radiant_out.iter().chain(dire_out.iter()) {
            let idx = usize::from(slot.0);
            commands.push((tick.index(), slot, order.clone()));
            if matches!(
                order.order,
                Order::Attack { .. } | Order::Cast { .. } | Order::Use { .. }
            ) {
                combat_orders += 1;
            }
            hash_issued_order(&mut digest, tick.index(), slot, order.clone());

            let session = &mut sessions[idx];
            if verify_admission {
                let verdict = session
                    .seated()
                    .expect("seated session")
                    .check(order)
                    .expect("check admission");
                assert!(
                    !matches!(verdict, Verdict::Illegal(_)),
                    "bot emitted illegal command at tick {} slot {}: {:?} -> {:?}",
                    tick.index(),
                    slot.0,
                    order,
                    verdict
                );
            }
            if delivery(session, order.clone()) == Delivery::Send {
                let mut seat = session.seated().expect("seated session");
                let seen = seat.latest();
                seat.issue(order.clone(), seen, |wire| {
                    outgoing[idx].push(wire.clone());
                    Ok::<(), std::convert::Infallible>(())
                })
                .expect("admitted bot order must issue cleanly");
            }
        }

        let slices: Vec<&[OutgoingOrder]> = outgoing.iter().map(Vec::as_slice).collect();
        let replies = game.step(&slices).expect("step match");
        for (session, stream) in sessions.iter_mut().zip(replies) {
            for msg in &stream {
                if let ServerMsg::Tick(record) = msg {
                    damage_events += record
                        .events
                        .iter()
                        .filter(|ev| {
                            matches!(
                                ev,
                                dotaoss_proto::EventKind::Damaged { .. }
                                    | dotaoss_proto::EventKind::Died { .. }
                            )
                        })
                        .count();
                }
            }
            fold_stream(session, stream);
        }
    }

    let world_hash = game.hash();
    hash_bytes(&mut digest, &world_hash.to_le_bytes());
    RunSummary {
        commands,
        world_hash,
        digest,
        lane_creeps_seen,
        combat_orders,
        damage_events,
    }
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
        .map(|(idx, _)| SlotId(idx as u8))
        .collect();
    let dire_slots: Vec<SlotId> = heroes
        .iter()
        .enumerate()
        .filter(|(_, (team, _))| *team == Team::Dire)
        .map(|(idx, _)| SlotId(idx as u8))
        .collect();
    let mut radiant = StockBot::new(radiant_slots).expect("radiant StockBot");
    let mut dire = StockBot::new(dire_slots).expect("dire StockBot");
    run_match_with_bots(
        heroes,
        preset,
        ticks,
        seeds,
        verify_admission,
        &mut radiant,
        &mut dire,
    )
}

struct RngStepBot {
    seats: Vec<SlotId>,
}

impl Bot for RngStepBot {
    fn seats(&self) -> &[SlotId] {
        &self.seats
    }

    fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
        let session = turn.validate(&self.seats, out)?;
        if !turn.tick.index().is_multiple_of(10) {
            return Ok(());
        }
        let Some(hero) = session.own_hero() else {
            return Ok(());
        };
        let bound = NonZeroU64::new(401).expect("nonzero");
        let dx = turn.rng.below(bound) as i32 - 200;
        let dy = turn.rng.below(bound) as i32 - 200;
        let target = Vec2 {
            x: Fixed {
                raw: hero.pos.x.raw.saturating_add(Fixed::from_int(dx).raw),
            },
            y: Fixed {
                raw: hero.pos.y.raw.saturating_add(Fixed::from_int(dy).raw),
            },
        };
        out.push(
            self.seats[0],
            IssuedOrder::hero(Order::Move {
                target: Target::Pos(target),
            }),
        )
        .map_err(BotError::new)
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
    let run = |seeds| {
        let mut rad = RngStepBot {
            seats: vec![SlotId(0)],
        };
        let mut dire = RngStepBot {
            seats: vec![SlotId(1)],
        };
        run_match_with_bots(
            &roster,
            RulePreset::SoloMid,
            180,
            seeds,
            true,
            &mut rad,
            &mut dire,
        )
    };
    let first = run([11, 29]);
    let second = run([11, 29]);
    let other = run([12, 29]);
    assert!(!first.commands.is_empty(), "RngStepBot must emit commands");
    assert_eq!(first.commands, second.commands);
    assert_eq!(first.world_hash, second.world_hash);
    assert_eq!(first.digest, second.digest);
    assert_ne!(
        first.commands, other.commands,
        "different BotRng seeds must produce different command sequences"
    );
    assert_ne!(first.digest, other.digest);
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

    let mut radiant_bot = StockBot::new(vec![SlotId(0)]).unwrap();
    let mut dire_bot = StockBot::new(vec![SlotId(1)]).unwrap();
    let mut radiant_rng = BotRng::new(77);
    let mut dire_rng = BotRng::new(88);
    let mut radiant_out = Commands::for_seats(&[SlotId(0)]).unwrap();
    let mut dire_out = Commands::for_seats(&[SlotId(1)]).unwrap();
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
        (0x8854_dd1a_c917_c050, 0xc3aa_1c43_a0e8_5b8f),
        "solo digest=0x{:016x} world_hash=0x{:016x}",
        solo.digest,
        solo.world_hash
    );
    assert_eq!(
        (five.digest, five.world_hash),
        (0x4fd6_b74e_6136_39d3, 0x3048_f69f_7307_f2e2),
        "5v5 digest=0x{:016x} world_hash=0x{:016x}",
        five.digest,
        five.world_hash
    );
}

#[test]
fn memory_refuses_repeated_missing_and_foreign_observations() {
    let (mut game, mut sessions, _) = open_match(&solo_mid_roster(), DOTA_ID, RulePreset::SoloMid);
    let mut memory = Memory::new();
    let hero = sessions[0].own_hero().unwrap();
    let seen = (sessions[0].current().unwrap().tick.index(), hero.pos);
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
    ability.cooldown_left = Ticks::ZERO;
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

//! Contract tests for the `dotaoss_bot_sdk` crate (`Bot`, `BotSession`, `Memory`,
//! `estimate`, admission legality, deterministic seeding, and replay parity).

use dotaoss_world::LocalMatchKits as _;
use std::io::Cursor;
use std::num::NonZeroU64;

use dotaoss_bot_sdk::{
    AbilityEvalContext, AbilityObservation, Bot, BotError, BotRng, BotSession, Commands, Turn,
    estimate::{magic_reaches, mitigated, spell_damage, spell_reaches},
    memory::Memory,
    orders::{Delivery, delivery},
    test_support::{CONTRACT_PREGAME_TICKS, open_sessions, run_match_with_bots, solo_mid_roster},
};
use dotaoss_client::{Ingested, IssuedOrder, MatchStatic, SessionOptions};
use dotaoss_core::{Catalogue, DOTA_ID, ITEM_DEBUFF_IMMUNITY_EFFECT, rules, rules_for};
use dotaoss_proto::{
    AbilityId, DamageKind, Fixed, HeroId, MapId, Order, Pick, ReplayRecord, RulePreset, ServerMsg,
    SlotId, StatusFlags, Team, TickMode, Ticks, UnitKind, Vec2,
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
                slot: SlotId::new(slot as u8).expect("slot fits"),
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
                target: dotaoss_proto::NavTarget::Pos(target),
            }),
        )
        .map_err(BotError::new)
    }
}

#[test]
fn same_seed_same_commands() {
    let roster = solo_mid_roster();
    let run = |seeds| {
        let (mut game, sessions, _) = open_match(&roster, DOTA_ID, RulePreset::SoloMid);
        let mut rad = RngStepBot {
            seats: vec![SlotId::of::<0>()],
        };
        let mut dire = RngStepBot {
            seats: vec![SlotId::of::<1>()],
        };
        run_match_with_bots(
            &mut game,
            sessions,
            180,
            seeds,
            true,
            &mut rad,
            &mut dire,
            |game, slices| game.step(slices).expect("step match"),
            LocalMatch::hash,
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
fn replay_stream_reproduces_sdk_bot_commands() {
    let roster = solo_mid_roster();
    let (mut game, mut sessions, opening) = open_match(&roster, DOTA_ID, RulePreset::SoloMid);
    let mut writer = ReplayWriter::buffered_with_keyframes(None, false, false).expect("writer");
    for msg in &opening {
        writer.record(&ReplayRecord::Msg(msg.clone()));
    }

    let mut radiant_bot = RngStepBot {
        seats: vec![SlotId::of::<0>()],
    };
    let mut dire_bot = RngStepBot {
        seats: vec![SlotId::of::<1>()],
    };
    let mut radiant_rng = BotRng::new(77);
    let mut dire_rng = BotRng::new(88);
    let mut radiant_out = Commands::for_seats(&[SlotId::of::<0>()]).unwrap();
    let mut dire_out = Commands::for_seats(&[SlotId::of::<1>()]).unwrap();
    let mut live_log = Vec::new();
    const TICKS: usize = 180;

    for _ in 0..TICKS {
        let tick = sessions[0].current().unwrap().tick;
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
    let replay_bytes = buffers.expect("buffered replay").replay;

    let mut player = ReplayPlayer::from_reader(Cursor::new(replay_bytes));
    let mut replay_session: Option<BotSession> = None;
    let mut replay_bot = RngStepBot {
        seats: vec![SlotId::of::<0>()],
    };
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
                if replay_ticks >= TICKS {
                    break;
                }
                let tick = session.current().unwrap().tick;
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
    assert_eq!(replay_ticks, TICKS);
    assert!(!live_log.is_empty());
    assert_eq!(replay_log, live_log);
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
    ability.set_cooldown_left(Ticks::ZERO);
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

/// Unit contract: `AbilityEvalContext::from_unit` (`dotaoss_bot_sdk/src/ability_read.rs:46`) hardcodes
/// stale innate AoE rules: it omits Dragon Knight's Wyrm's Wrath (+100 AoE at L4), ignores Broken
/// status on Leshrac Defilement, and ignores `EffectId::CURIOSITY` stacks on Rubick.
#[test]
#[ignore = "pv3 RED: R4-044 AbilityEvalContext::from_unit hardcodes stale innate AoE table omitting Dragon Knight Wyrm's Wrath and Break on Leshrac (dotaoss_bot_sdk/src/ability_read.rs:46)"]
fn ability_eval_context_reads_innate_aoe_bonuses_accurately() {
    use dotaoss_bot_sdk::{AbilityEvalContext, ability_value_with};

    let (_, sessions, _) = open_match(&solo_mid_roster(), DOTA_ID, RulePreset::SoloMid);
    let mut lesh = sessions[0].own_hero().unwrap().clone();
    lesh.hero = Some(dotaoss_proto::HeroId::LESHRAC);
    lesh.attributes.intelligence = Fixed::from_int(50);
    // Control: unbroken Leshrac Defilement adds +30 AoE (+0.6 * 50 INT).
    lesh.statuses.bits = 0;
    let unbroken_ctx = AbilityEvalContext::from_unit(&lesh);
    assert_eq!(unbroken_ctx.aoe_bonus_milli, 30_000);

    // Subject 1: when Leshrac is Broken, Defilement AoE bonus must drop to 0!
    lesh.statuses.bits = StatusFlags::BROKEN;
    let broken_ctx = AbilityEvalContext::from_unit(&lesh);
    assert_eq!(
        broken_ctx.aoe_bonus_milli, 0,
        "Broken Leshrac Defilement must grant 0 AoE bonus, got {}",
        broken_ctx.aoe_bonus_milli
    );

    // Subject 2: Dragon Knight with Wyrm's Wrath L4 must grant +100 AoE bonus to Breathe Fire.
    let mut dk = sessions[0].own_hero().unwrap().clone();
    dk.hero = Some(dotaoss_proto::HeroId::DRAGON_KNIGHT);
    dk.level = 18;
    let mut ww = dk.abilities[0];
    ww.id = AbilityId::WYRMS_WRATH;
    ww.level = Some(4);
    dk.abilities.push(ww);
    let dk_ctx = AbilityEvalContext::from_unit(&dk);
    let bf_start = ability_value_with(AbilityId::BREATHE_FIRE, 4, "start_radius", &dk_ctx)
        .expect("Breathe Fire start_radius");
    assert!(
        bf_start.0 >= 240_000,
        "Dragon Knight L4 Wyrm's Wrath must widen Breathe Fire start_radius from 150 to 250 (got {bf_start:?})"
    );

    // Subject 3: Rubick Curiosity AoE bonus reads `EffectId::CURIOSITY` stacks (+2 AoE per stack),
    // not `hero.level * 2` (15 stacks at level 10 = 30_000 milli-units, not 20_000).
    let mut rubick = sessions[0].own_hero().unwrap().clone();
    rubick.hero = Some(dotaoss_proto::HeroId::RUBICK);
    rubick.level = 10;
    rubick.effects.push(dotaoss_proto::EffectView {
        id: dotaoss_proto::EffectId::CURIOSITY,
        ticks_left: None,
        stacks: Some(15),
        caster: Some(rubick.id),
        inflictor: Some(dotaoss_proto::Inflictor::Ability(AbilityId::CURIOSITY)),
        ticks_total: None,
        effective_controls: 0,
    });
    let rubick_ctx = AbilityEvalContext::from_unit(&rubick);
    assert_eq!(
        rubick_ctx.aoe_bonus_milli, 30_000,
        "Rubick Curiosity with 15 stacks at L10 must grant +30 AoE (30_000 milli-units), got {}",
        rubick_ctx.aoe_bonus_milli
    );
}

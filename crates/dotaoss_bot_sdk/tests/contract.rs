//! Contract tests for the `dotaoss_bot_sdk` crate (`Bot`, `BotSession`, `Memory`,
//! `estimate`, admission legality, deterministic seeding, and replay parity).

use dotaoss_world::LocalMatchKits as _;
use std::io::Cursor;
use std::num::NonZeroU64;

use dotaoss_bot_sdk::{
    AbilityEvalContext, AbilityObservation, Bot, BotError, BotRng, BotSession, Commands, Turn,
    estimate::{mitigated, spell_damage, spell_reaches},
    memory::Memory,
    orders::{Delivery, delivery},
    test_support::{CONTRACT_PREGAME_TICKS, open_sessions, run_match_with_bots, solo_mid_roster},
};
use dotaoss_client_sdk::{Ingested, IssuedOrder, MatchStatic, SessionOptions};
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
fn memory_refuses_repeated_and_foreign_observations_but_accepts_skipped_ticks() {
    let (mut game, mut sessions, _) = open_match(&solo_mid_roster(), DOTA_ID, RulePreset::SoloMid);
    let mut memory = Memory::new();
    let hero = sessions[0].own_hero().unwrap();
    let seen = (sessions[0].current().unwrap().tick.index(), hero.pos);
    memory.observe(&sessions[0]).unwrap();
    assert_eq!(memory.last_seen(hero.id), Some(seen));
    let repeated = "repeated or non-increasing bot turn";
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
    let after_gap = memory.observe(&sessions[0]).expect("skipped tick accepted");
    assert_eq!(after_gap.tick, seen.0 + 2);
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
        key: 0,
        time: None,
        stacks: None,
        caster: None,
        inflictor: None,
    });
    assert!(spell_reaches(definition, &target, DamageKind::Magical));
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
    assert!(spell_reaches(definition, &target, DamageKind::Magical));
    assert!(!spell_reaches(definition, &target, DamageKind::Pure));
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

#[test]
fn physical_spells_reach_debuff_immune_heroes_while_nonpiercing_pure_does_not() {
    let mut checked = 0usize;
    for def in dotaoss_core::ABILITIES {
        if def.damage != Some(DamageKind::Physical) {
            continue;
        }
        let plain = project_spell(def.id, UnitKind::Hero, false);
        if plain <= 0.0 {
            continue;
        }
        let immune = project_spell(def.id, UnitKind::Hero, true);
        assert!(
            immune > 0.0,
            "physical spell {} must estimate nonzero damage through debuff immunity (plain={plain}, immune={immune})",
            def.key
        );
        assert!(
            (immune - plain).abs() < 1e-3,
            "physical spell {} must match plain damage against debuff-immune hero (plain={plain}, immune={immune})",
            def.key
        );
        checked += 1;
    }
    assert!(
        checked >= 20,
        "expected broad sweep of physical spells, checked only {checked}"
    );
}

/// Unit contract: `AbilityEvalContext::from_unit` (`dotaoss_bot_sdk/src/ability_read.rs:46`) hardcodes
/// stale innate AoE rules: it omits Dragon Knight's Wyrm's Wrath (+100 AoE at L4), ignores Broken
/// status on Leshrac Defilement, and ignores `EffectId::CURIOSITY` stacks on Rubick.
#[test]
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
        key: 0,
        time: None,
        stacks: Some(15),
        caster: Some(rubick.id),
        inflictor: Some(dotaoss_proto::Inflictor::Ability(AbilityId::CURIOSITY)),
        effective_controls: 0,
    });
    let rubick_ctx = AbilityEvalContext::from_unit(&rubick);
    assert_eq!(
        rubick_ctx.aoe_bonus_milli, 30_000,
        "Rubick Curiosity with 15 stacks at L10 must grant +30 AoE (30_000 milli-units), got {}",
        rubick_ctx.aoe_bonus_milli
    );
}

#[test]
fn ability_eval_context_matches_simulator_aoe_with_talents_and_break() {
    use dotaoss_bot_sdk::OwnerUpgrades;
    use dotaoss_proto::{AbilitySlot, Cheat, LaterFact, OutgoingOrder, TalentSlot, Target};

    let open_cheat = |subject: HeroId| {
        let heroes = [(Team::Radiant, subject), (Team::Dire, HeroId::VIPER)];
        let mut match_rules = rules_for(DOTA_ID, RulePreset::SoloMid);
        match_rules.pregame_ticks = Ticks::new(CONTRACT_PREGAME_TICKS);
        let config = MatchConfig {
            match_id: 19,
            master_key: [19; 32],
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
            map: DOTA_ID,
            rules: match_rules,
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 150,
            cheats: true,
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
        let (game, opening) = LocalMatch::new(&config, &[OrderDelay::NONE]).expect("cheat match");
        let (sessions, _) = open_sessions(&heroes, opening);
        (game, sessions)
    };

    let step_orders = |game: &mut LocalMatch,
                       sessions: &mut [BotSession],
                       rad_orders: Vec<IssuedOrder>,
                       dire_orders: Vec<IssuedOrder>| {
        let mut per_seat = [Vec::<OutgoingOrder>::new(), Vec::<OutgoingOrder>::new()];
        for (seat, orders) in [rad_orders, dire_orders].into_iter().enumerate() {
            let tick = sessions[seat].tick().expect("tick");
            let mut ready = sessions[seat].seated().expect("seat");
            for order in orders {
                ready
                    .issue_unchecked(order, tick, |out| {
                        per_seat[seat].push(out.clone());
                        Ok::<(), ()>(())
                    })
                    .expect("issue");
            }
        }
        let sent = [per_seat[0].as_slice(), per_seat[1].as_slice()];
        let told = game.step(&sent).expect("step");
        for (session, stream) in sessions.iter_mut().zip(told) {
            for msg in stream {
                session.ingest(msg, &mut ()).expect("ingest");
            }
        }
    };

    let sim_aoe = |session: &BotSession| -> (i32, i32) {
        let view = session.current().expect("view");
        let hero = session.own_hero().expect("own hero");
        view.later
            .iter()
            .find_map(|fact| match *fact {
                LaterFact::AoeBonus {
                    unit, units, pct, ..
                } if unit == hero.id => {
                    let whole = units.to_int();
                    let frac_raw = i64::from(units.raw) - i64::from(Fixed::from_int(whole).raw);
                    let frac_milli = (frac_raw * 1_000 + 32_768) / 65_536;
                    Some((whole * 1_000 + frac_milli as i32, pct * 10))
                }
                _ => None,
            })
            .unwrap_or((0, 0))
    };

    let assert_sdk_matches_sim = |label: &str, session: &BotSession| -> (i32, i32) {
        let view = session.current().expect("view");
        let hero = session.own_hero().expect("own hero");
        let owner = OwnerUpgrades::of(hero, &view.players, &view.talents);
        let via_owner = AbilityEvalContext::from_unit(hero).with_owner(owner);
        let via_observed = AbilityEvalContext::observed(hero, view);
        let (sim_milli, sim_pct_permille) = sim_aoe(session);

        assert_eq!(
            via_owner.aoe_bonus * 1_000 + via_owner.aoe_bonus_milli,
            sim_milli,
            "{label}: from_unit().with_owner() flat AoE mismatch"
        );
        assert_eq!(
            via_owner.aoe_pct_permille, sim_pct_permille,
            "{label}: from_unit().with_owner() pct AoE mismatch"
        );
        assert_eq!(
            via_observed.aoe_bonus * 1_000 + via_observed.aoe_bonus_milli,
            sim_milli,
            "{label}: observed() flat AoE mismatch"
        );
        assert_eq!(
            via_observed.aoe_pct_permille, sim_pct_permille,
            "{label}: observed() pct AoE mismatch"
        );
        (sim_milli, sim_pct_permille)
    };

    let mid = Vec2::from_ints(9_216, 9_216);
    let viper_spot = Vec2::from_ints(9_366, 9_216);

    let apply_break = |game: &mut LocalMatch, sessions: &mut [BotSession]| {
        let viper_view = sessions[1].current().expect("viper view");
        let target_id = viper_view
            .units
            .iter()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Hero)
            .expect("viper sees Radiant hero")
            .id;
        let strike_slot = sessions[1]
            .own_hero()
            .expect("viper")
            .abilities
            .iter()
            .position(|ab| ab.id == AbilityId::VIPER_STRIKE)
            .expect("viper strike slot") as u8;
        step_orders(
            game,
            sessions,
            vec![],
            vec![IssuedOrder::hero(Order::Cast {
                slot: AbilitySlot::new(strike_slot).expect("slot"),
                target: Target::Unit(target_id),
            })],
        );
        for _ in 0..60 {
            step_orders(game, sessions, vec![], vec![]);
            if sessions[0].own_hero().expect("subject").statuses.bits & StatusFlags::BROKEN != 0 {
                return;
            }
        }
        let subj = sessions[0].own_hero().expect("subject");
        let viper = sessions[1].own_hero().expect("viper");
        panic!(
            "Viper Strike did not apply Break: subj.pos={:?} subj.statuses={:#x} subj.effects={:?} viper.pos={:?} viper.mana={} strike={:?}",
            subj.pos,
            subj.statuses.bits,
            subj.effects.iter().map(|e| e.id).collect::<Vec<_>>(),
            viper.pos,
            viper.mana,
            viper.abilities.get(usize::from(strike_slot))
        );
    };

    let setup_pair = |subject: HeroId, extra_rad: Vec<IssuedOrder>| {
        let (mut game, mut sessions) = open_cheat(subject);
        let viper_strike_slot = sessions[1]
            .own_hero()
            .expect("viper")
            .abilities
            .iter()
            .position(|ab| ab.id == AbilityId::VIPER_STRIKE)
            .expect("viper strike") as u8;
        let rad_setup = vec![
            IssuedOrder::cheat(Cheat::StartGame),
            IssuedOrder::cheat(Cheat::Levels { count: 26 }),
            IssuedOrder::cheat(Cheat::Teleport { at: mid }),
        ];
        let dire_setup = vec![
            IssuedOrder::cheat(Cheat::Levels { count: 26 }),
            IssuedOrder::cheat(Cheat::Teleport { at: viper_spot }),
        ];
        step_orders(&mut game, &mut sessions, rad_setup, dire_setup);
        step_orders(
            &mut game,
            &mut sessions,
            vec![],
            vec![IssuedOrder::hero(Order::Learn {
                slot: AbilitySlot::new(viper_strike_slot).expect("slot"),
            })],
        );
        for chunk in extra_rad.chunks(4) {
            step_orders(&mut game, &mut sessions, chunk.to_vec(), vec![]);
        }
        for _ in 0..3 {
            step_orders(&mut game, &mut sessions, vec![], vec![]);
        }
        (game, sessions)
    };

    let learn_tier25 = |slot: TalentSlot| {
        vec![
            IssuedOrder::hero(Order::LearnTalent {
                talent: TalentSlot::of::<0>(),
            }),
            IssuedOrder::hero(Order::LearnTalent {
                talent: TalentSlot::of::<2>(),
            }),
            IssuedOrder::hero(Order::LearnTalent {
                talent: TalentSlot::of::<4>(),
            }),
            IssuedOrder::hero(Order::LearnTalent { talent: slot }),
        ]
    };

    // 1. Dragon Knight L27 with Wyrm's Wrath L4 + Wyrm's Wrath talent -> +150 AoE unbroken & broken.
    {
        let (_, probe) = open_cheat(HeroId::DRAGON_KNIGHT);
        let ww_slot = probe[0]
            .own_hero()
            .expect("dk")
            .abilities
            .iter()
            .position(|ab| ab.id == AbilityId::WYRMS_WRATH)
            .expect("wyrms wrath slot") as u8;
        let mut learn = vec![
            IssuedOrder::hero(Order::Learn {
                slot: AbilitySlot::new(ww_slot).expect("slot"),
            });
            4
        ];
        learn.extend(learn_tier25(TalentSlot::of::<6>()));
        let (mut game, mut sessions) = setup_pair(HeroId::DRAGON_KNIGHT, learn);
        let (flat, pct) = assert_sdk_matches_sim("DK unbroken", &sessions[0]);
        assert_eq!((flat, pct), (150_000, 0));
        apply_break(&mut game, &mut sessions);
        let (flat_broken, pct_broken) = assert_sdk_matches_sim("DK broken", &sessions[0]);
        assert_eq!((flat_broken, pct_broken), (150_000, 0));
    }

    // 2. Rubick L27 with Curiosity + Curiosity factor talent -> +81 unbroken, retains (+87) under Break.
    {
        let learn = learn_tier25(TalentSlot::of::<7>());
        let (mut game, mut sessions) = setup_pair(HeroId::RUBICK, learn);
        let (flat, pct) = assert_sdk_matches_sim("Rubick unbroken", &sessions[0]);
        assert_eq!((flat, pct), (81_000, 0));
        apply_break(&mut game, &mut sessions);
        let (flat_broken, pct_broken) = assert_sdk_matches_sim("Rubick broken", &sessions[0]);
        assert_eq!(pct_broken, 0);
        assert!(
            flat_broken >= 81_000,
            "Rubick Curiosity must persist under Break (got {flat_broken})"
        );
    }

    // 3. Primal Beast L27 with Colossal:
    //    - `observed()` matches the simulator's `LaterFact::AoeBonus` verbatim (whole-percent
    //      `stacks / 2`, e.g. 29 stacks -> 14% / 140 per-mille) both unbroken and under Break.
    //    - `from_unit().with_owner()` preserves live Dota 7.42a's exact 0.5%/stack (`stacks * 5`
    //      per-mille, matching Workshop `r10_4`) and persists under Break instead of dropping to 0.
    {
        let (mut game, mut sessions) = setup_pair(HeroId::PRIMAL_BEAST, vec![]);
        let check_pb = |label: &str, session: &BotSession| -> (i32, i32) {
            let view = session.current().expect("view");
            let hero = session.own_hero().expect("pb");
            let stacks = hero
                .effects
                .iter()
                .find(|e| e.id == dotaoss_proto::EffectId::COLOSSAL)
                .and_then(|e| e.stacks)
                .expect("colossal stacks") as i32;
            let owner = OwnerUpgrades::of(hero, &view.players, &view.talents);
            let via_owner = AbilityEvalContext::from_unit(hero).with_owner(owner);
            let via_observed = AbilityEvalContext::observed(hero, view);
            let (sim_milli, sim_pct_permille) = sim_aoe(session);

            assert_eq!(sim_milli, 0, "{label}: sim flat AoE");
            assert_eq!(
                sim_pct_permille,
                (stacks / 2) * 10,
                "{label}: sim whole-percent Colossal"
            );
            assert_eq!(
                via_observed.aoe_pct_permille, sim_pct_permille,
                "{label}: observed() must read LaterFact::AoeBonus verbatim"
            );
            assert_eq!(
                via_owner.aoe_pct_permille,
                stacks * 5,
                "{label}: from_unit().with_owner() must keep live 0.5%/stack Colossal"
            );
            (stacks, sim_pct_permille)
        };

        let (stacks_before, pct_before) = check_pb("Primal Beast unbroken", &sessions[0]);
        assert!(stacks_before > 0 && pct_before > 0);
        apply_break(&mut game, &mut sessions);
        let (stacks_broken, pct_broken) = check_pb("Primal Beast broken", &sessions[0]);
        assert_eq!((stacks_broken, pct_broken), (stacks_before, pct_before));

        // Explicit odd-stack check (29 stacks): observed reads exact simulator 14% (140 per-mille)
        // from `LaterFact::AoeBonus`, while `from_unit` keeps live 14.5% (145 per-mille) under Break.
        let mut odd_view = sessions[0].current().expect("view").clone();
        let mut odd_pb = sessions[0].own_hero().expect("pb").clone();
        odd_pb.statuses.bits = StatusFlags::BROKEN;
        if let Some(colossal) = odd_pb
            .effects
            .iter_mut()
            .find(|e| e.id == dotaoss_proto::EffectId::COLOSSAL)
        {
            colossal.stacks = Some(29);
        }
        odd_view
            .later
            .retain(|f| !matches!(f, LaterFact::AoeBonus { unit, .. } if *unit == odd_pb.id));
        odd_view.later.push(LaterFact::AoeBonus {
            unit: odd_pb.id,
            team: Team::Radiant,
            units: Fixed::ZERO,
            pct: 14,
        });
        assert_eq!(
            AbilityEvalContext::observed(&odd_pb, &odd_view).aoe_pct_permille,
            140
        );
        assert_eq!(AbilityEvalContext::from_unit(&odd_pb).aoe_pct_permille, 145);
    }

    // 4. Leshrac L27 with Defilement -> positive before Break, 0 under Break.
    {
        let (mut game, mut sessions) = setup_pair(HeroId::LESHRAC, vec![]);
        let (flat, pct) = assert_sdk_matches_sim("Leshrac unbroken", &sessions[0]);
        assert!(flat > 0 && pct == 0);
        apply_break(&mut game, &mut sessions);
        let (flat_broken, pct_broken) = assert_sdk_matches_sim("Leshrac broken", &sessions[0]);
        assert_eq!((flat_broken, pct_broken), (0, 0));
    }

    // 5. Dezun Bloodrite: both `from_unit` (neutral artifact) and `observed` (`LaterFact::AoeBonus`)
    //    report the exact percentage bonus.
    {
        let (_, sessions) = open_cheat(HeroId::AXE);
        let mut view = sessions[0].current().expect("view").clone();
        let mut hero = sessions[0].own_hero().expect("axe").clone();
        let dezun = dotaoss_core::item_by_key("item_dezun_bloodrite").expect("dezun bloodrite");
        hero.neutral = Some(dotaoss_proto::NeutralEquipmentView {
            artifact: Some(dezun),
            enchantment: None,
            own: None,
        });
        let expected_dezun_permille = dotaoss_core::item_def(dezun)
            .expect("dezun def")
            .carried
            .aoe_pct
            * 10;
        assert!(expected_dezun_permille > 0);
        let from_unit_ctx = AbilityEvalContext::from_unit(&hero);
        assert_eq!(from_unit_ctx.aoe_pct_permille, expected_dezun_permille);

        view.later.push(LaterFact::AoeBonus {
            unit: hero.id,
            team: Team::Radiant,
            units: Fixed::from_int(75),
            pct: 18,
        });
        let observed_ctx = AbilityEvalContext::observed(&hero, &view);
        assert_eq!(observed_ctx.aoe_bonus, 75);
        assert_eq!(observed_ctx.aoe_bonus_milli, 0);
        assert_eq!(observed_ctx.aoe_pct_permille, 180);
    }
}

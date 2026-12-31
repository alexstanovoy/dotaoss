//! Dota chat and setup cheat commands, refusal when cheats are disabled, and modifier cheats.

use CheatAsk::AtCreated;
use CheatAsk::Button;
use CheatAsk::Typed;
use dotaoss_client_sdk::CommandContext;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_client_sdk::Plain;
use dotaoss_client_sdk::is_chat_command;
use dotaoss_client_sdk::parse_command;
use dotaoss_core::DEMO_ID;
use dotaoss_core::DOTA_ID;
use dotaoss_core::ITEMS;
use dotaoss_core::ability_mana_cost;
use dotaoss_core::assist_gold;
use dotaoss_core::fountain_landing_aim;
use dotaoss_core::hero_bounty;
use dotaoss_core::hero_start_pos;
use dotaoss_core::map_of;
use dotaoss_core::rules;
use dotaoss_proto::AbilityId as Ab;
use dotaoss_proto::Cheat;
use dotaoss_proto::CreepSide;
use dotaoss_proto::DamageKind;
use dotaoss_proto::EntityId;
use dotaoss_proto::EventKind;
use dotaoss_proto::Fixed;
use dotaoss_proto::HeroId;
use dotaoss_proto::ItemId;
use dotaoss_proto::MAX_MODIFIER_TICKS;
use dotaoss_proto::MapId;
use dotaoss_proto::ModifierSpec;
use dotaoss_proto::Order;
use dotaoss_proto::PlayerView;
use dotaoss_proto::RejectReason as Rj;
use dotaoss_proto::RejectReason;
use dotaoss_proto::ReplayRecord;
use dotaoss_proto::ServerMsg;
use dotaoss_proto::SlotId;
use dotaoss_proto::StatusFlags;
use dotaoss_proto::Target;
use dotaoss_proto::Team;
use dotaoss_proto::UnitKind as Uk;
use dotaoss_proto::UnitView;
use dotaoss_proto::Vec2;
use dotaoss_proto::WorldView;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::is_lane_creep;
use dotaoss_scenarios::helpers::pt;
use dotaoss_testkit::ARENA_EAST;
use dotaoss_testkit::ARENA_WEST;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Seat;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::TestServer;
use dotaoss_testkit::offset;

fn mod_spec(edit: fn(&mut ModifierSpec)) -> ModifierSpec {
    let mut m = ModifierSpec::NOMINAL;
    edit(&mut m);
    m
}

fn sample_spec() -> ModifierSpec {
    mod_spec(|m| {
        m.magic_resist = 1000;
        m.status_resist = 500;
        m.physical_damage = 11_000;
    })
}

fn apply_mod(target: Target, spec: ModifierSpec, ticks: u32) -> Cheat {
    Cheat::ApplyModifier {
        target,
        spec: dotaoss_proto::BoundedModifierSpec::new(spec).expect("bounded modifier spec"),
        ticks: dotaoss_proto::ModifierTicks::new(ticks).expect("bounded modifier ticks"),
    }
}

fn expect_cheat_rejected(s: &mut TestServer, seat: SeatHandle, cheat: Cheat, want: Rj) {
    s.hero(seat).try_cheat(cheat).expect_rejected(want);
}

#[test]
fn cheats_refusal_without_flag_and_dead_hero_gate_across_all_commands() {
    let at = rules::DEMO_LANE_CORNERS[1];
    let cmds = [
        Cheat::Gold {
            amount: dotaoss_proto::CheatGold::of::<1>(),
        },
        Cheat::Levels { count: 1 },
        Cheat::Refresh,
        Cheat::Item {
            item: ItemId::BUTTERFLY,
        },
        Cheat::ApplyModifier {
            target: Target::None,
            spec: dotaoss_proto::BoundedModifierSpec::NOMINAL,
            ticks: dotaoss_proto::ModifierTicks::of::<10>(),
        },
        Cheat::ClearModifiers {
            target: Target::None,
        },
        Cheat::LevelBots { count: 1 },
        Cheat::Wtf { on: true },
        Cheat::Respawn,
        Cheat::CreateHero {
            hero: HeroId::PUDGE,
            enemy: true,
            at,
        },
        Cheat::SpawnCreeps,
        Cheat::CreepSpawning { on: false },
        Cheat::SpawnNeutrals,
        Cheat::KillCreeps {
            which: CreepSide::All,
        },
        Cheat::StartGame,
        Cheat::AllVision { on: true },
        Cheat::Invulnerable { on: true },
        Cheat::Teleport { at },
        Cheat::ResetHero,
        Cheat::TimeOfDay { night: false },
        Cheat::CreateCreeps { enemy: true, at },
        Cheat::Destroy {
            target: Target::None,
        },
        Cheat::LearnAbility {
            slot: dotaoss_proto::AbilityListIndex::of::<0>(),
        },
        Cheat::ToggleUpgrade { scepter: false },
        Cheat::RefreshHero {
            what: dotaoss_proto::RefreshWhat::Both,
        },
    ];

    let (mut plain, [p_hero]) = TestServer::builder()
        .map(DEMO_ID)
        .cheats(false)
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();
    assert!(!plain.session(p_hero).statics().metadata().cheats);
    for c in cmds {
        expect_cheat_rejected(&mut plain, p_hero, c, Rj::NoCheats);
    }

    let (mut s, [hero]) = TestServer::builder()
        .map(DEMO_ID)
        .cheats(true)
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();
    assert!(s.session(hero).statics().metadata().cheats);
    for c in cmds {
        assert!(s.server_cheat_admission(hero, None, c).is_ok());
    }

    s.hero(hero).suicide();
    assert!(!s.is_alive(hero));
    for c in cmds {
        let want_dead = matches!(
            c,
            Cheat::Teleport { .. }
                | Cheat::Destroy { .. }
                | Cheat::LearnAbility { .. }
                | Cheat::ToggleUpgrade { .. }
                | Cheat::RefreshHero { .. }
                | Cheat::ApplyModifier { .. }
                | Cheat::ClearModifiers { .. }
        );
        let res = s.server_cheat_admission(hero, None, c);
        assert_eq!(
            res,
            if want_dead { Err(Rj::HeroDead) } else { Ok(()) },
            "{c:?}"
        );
    }
}

#[test]
fn cheat_gold_levels_item_wtf_refresh_and_reset_hero() {
    let demo_mid = rules::DEMO_LANE_CORNERS[1];
    let (mut s, [hero]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .seats([Seat::rad(HeroId::SHADOW_FIEND).at(demo_mid)])
        .build();

    let g0 = s.player(hero).gold();
    s.hero(hero).add_gold(500);
    assert_eq!(s.player(hero).gold(), g0 + 500);
    s.hero(hero).add_gold(-dotaoss_proto::MAX_CHEAT_GOLD);
    assert_eq!(s.player(hero).gold(), 0);

    let mark = s.checkpoint();
    s.hero(hero).cheat(Cheat::Levels { count: 3 });
    assert_eq!((s.player(hero).level, s.view(hero).level), (4, 4));
    assert_eq!(
        s.events_for(hero)
            .since(mark)
            .all()
            .filter(|e| matches!(e.kind, EventKind::LevelUp { .. }))
            .count(),
        3
    );
    s.hero(hero).cheat(Cheat::Levels { count: 100 });
    assert_eq!(s.player(hero).level, rules::HERO_MAX_LEVEL);

    let g_before = s.player(hero).gold();
    let mark_it = s.checkpoint();
    s.hero(hero).item(ItemId::BUTTERFLY);
    assert!(s.view(hero).has_item(ItemId::BUTTERFLY) && s.player(hero).gold() == g_before);
    assert!(
        s.events_for(hero)
            .since(mark_it)
            .find(|ev| matches!(
                ev,
                EventKind::ItemBought {
                    item: ItemId::BUTTERFLY,
                    ..
                }
            ))
            .is_some()
    );

    s.hero(hero).learn(Ab::RAZE_NEAR, 1);
    let full_cost = ability_mana_cost(Ab::RAZE_NEAR, 1);
    s.hero(hero).cast(Ab::RAZE_NEAR).until_cast();
    s.expect_cooldown(hero, Ab::RAZE_NEAR);
    s.wtf(true);
    assert!(s.view(hero).ability_ready(Ab::RAZE_NEAR));
    assert_eq!(s.view(hero).ability(Ab::RAZE_NEAR).mana_cost(), Some(0));
    s.wtf(false);
    assert_eq!(
        s.view(hero).ability(Ab::RAZE_NEAR).mana_cost(),
        Some(full_cost)
    );

    s.hero(hero)
        .set_pools(10, 50)
        .cast(Ab::RAZE_NEAR)
        .until_cast();
    s.hero(hero).refresh();
    assert_eq!(
        (s.view(hero).hp, s.view(hero).mana),
        (s.view(hero).max_hp, s.view(hero).max_mana)
    );
    assert!(s.view(hero).ability_ready(Ab::RAZE_NEAR));
    let g_state = s.glyph_state(hero, Team::Radiant).unwrap();
    assert!(g_state.charges.unwrap() >= 1 && g_state.ready_after == Some(0.s()));

    s.hero(hero).reset_hero();
    assert_eq!(
        (
            s.player(hero).level,
            s.player(hero).xp(),
            s.player(hero).gold()
        ),
        (1, 0, rules::STARTING_GOLD)
    );
    assert!(!s.view(hero).has_item(ItemId::BUTTERFLY));
    assert_eq!(s.view(hero).pos, demo_mid);
}

#[test]
fn cheat_respawn_invulnerable_all_vision_create_hero_and_level_bots() {
    let map = map_of(DOTA_ID);
    let (home, spawn_spot, far) = (
        fountain_landing_aim(map, Team::Radiant),
        hero_start_pos(map, Team::Radiant),
        fountain_landing_aim(map, Team::Dire),
    );
    let (mut s, [hero, dire_seat]) = TestServer::builder()
        .with_fog()
        .no_creeps()
        .seats([Seat::rad(HeroId::SHADOW_FIEND), Seat::dire(HeroId::AXE)])
        .build();

    s.hero(hero).at(ARENA_WEST).stop().suicide().respawn();
    assert!(s.is_alive(hero) && s.view(hero).pos.within(spawn_spot, rules::units(500)));

    let id_before = s.view(hero).id;
    s.hero(hero).at(ARENA_WEST).set_pools(10, 50).respawn();
    assert_eq!(
        (s.view(hero).id, s.view(hero).hp),
        (id_before, s.view(hero).max_hp)
    );
    assert!(s.view(hero).pos.within(home, rules::units(400)));

    // Invulnerable (`ABSOLUTE_NO_DAMAGE_*`) blocks damage without setting INVULNERABLE and
    // persists across death/respawn; respawn still grants fountain invuln until command.
    s.hero(hero).invulnerable(true);
    let hp_invuln = s.view(hero).hp;
    assert!(!s.view(hero).is_invulnerable());
    s.hero(hero).hit(hero, 500, DamageKind::Pure);
    s.advance(100.ms());
    assert_eq!(s.view(hero).hp, hp_invuln);
    s.hero(hero).suicide().respawn();
    assert!(s.view(hero).is_invulnerable());
    s.hero(hero).stop();
    assert!(!s.view(hero).is_invulnerable());
    let hp_after_respawn = s.view(hero).hp;
    s.hero(hero).hit(hero, 500, DamageKind::Pure);
    s.advance(100.ms());
    assert_eq!(s.view(hero).hp, hp_after_respawn);
    s.hero(hero).invulnerable(false);
    s.hero(hero).hit(hero, 100, DamageKind::Pure);
    s.advance(100.ms());
    assert!(s.view(hero).hp < hp_after_respawn);

    // AllVision reveals fogged enemy; CreateHero + LevelBots levels only bots.
    assert!(!s.can_see(hero, dire_seat));
    s.hero(hero).create_hero(HeroId::PUDGE, true, far);
    s.all_vision(true);
    assert!(s.can_see(hero, dire_seat));
    let bot = s.require_unit(hero, |u| u.hero == Some(HeroId::PUDGE));
    assert_eq!(s.unit_view(bot).team, Team::Dire);
    assert!(s.unit_view(bot).pos.within(far, rules::units(400)));
    s.level_bots(4);
    assert_eq!(
        (
            s.unit_view(bot).level,
            s.player(hero).level,
            s.player(dire_seat).level
        ),
        (5, 1, 1)
    );
    s.all_vision(false);
    assert!(!s.can_see(hero, dire_seat));

    // Created hero stands idle without auto-attacking, even after teleport.
    s.all_vision(true);
    s.hero(hero).at(ARENA_WEST).stop();
    let enemy_bot =
        s.spawn_created_hero(hero, HeroId::SHADOW_FIEND, true, offset(ARENA_WEST, 120, 0));
    let mark = s.checkpoint();
    let bot_pos = s.unit_view(enemy_bot).pos;
    s.advance(2.s());
    assert!(
        s.events_for(hero)
            .since(mark)
            .find(|ev| matches!(ev, EventKind::Damaged { source: Some(src), .. } if *src == enemy_bot.id()))
            .is_none()
    );
    assert_eq!(s.unit_view(enemy_bot).pos, bot_pos);
    s.unit(enemy_bot).at(offset(ARENA_WEST, 180, 0));
    s.advance(1.s());
    assert!(
        s.events_for(hero)
            .since(mark)
            .find(|ev| matches!(ev, EventKind::Damaged { source: Some(src), .. } if *src == enemy_bot.id()))
            .is_none()
    );
}

#[test]
fn cheat_creeps_start_game_time_of_day_and_neutrals() {
    let demo_mid = rules::DEMO_LANE_CORNERS[1];
    let (mut s, [hero]) = TestServer::builder()
        .map(DEMO_ID)
        .all_vision(true)
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();
    s.spawn_creeps();
    assert_eq!(
        (
            s.lane_creeps(hero, Team::Radiant).len(),
            s.lane_creeps(hero, Team::Dire).len()
        ),
        (4, 4)
    );
    s.kill_creeps(CreepSide::Radiant);
    assert_eq!(
        (
            s.lane_creeps(hero, Team::Radiant).len(),
            s.lane_creeps(hero, Team::Dire).len()
        ),
        (0, 4)
    );
    s.kill_creeps(CreepSide::All);

    s.create_creeps(hero, true, demo_mid);
    assert_eq!(s.lane_creeps(hero, Team::Dire).len(), 4);
    s.kill_creeps(CreepSide::All);

    s.start_game();
    assert!(!s.is_night() && s.clock_secs() == 0);
    assert_eq!(
        s.lane_creeps(hero, Team::Radiant).len() + s.lane_creeps(hero, Team::Dire).len(),
        8
    );
    s.time_of_day(true);
    assert!(s.is_night());
    s.time_of_day(true);
    assert!(s.is_night());
    s.advance(300.s());
    assert!(!s.is_night());

    let (mut sf, [_]) = TestServer::arena([Seat::rad(HeroId::SHADOW_FIEND)])
        .with_spectator()
        .build();
    let count_n = |s: &TestServer| {
        s.full_view()
            .units()
            .filter(|u| u.kind == Uk::CreepNeutral)
            .count()
    };
    assert_eq!(count_n(&sf), 0);
    sf.spawn_neutrals();
    assert!(count_n(&sf) > 0);
    sf.kill_creeps(CreepSide::Neutral);
    assert_eq!(count_n(&sf), 0);
}

#[test]
fn modifier_cheat_validation_targeting_expiry_replace_and_mana_scaling() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .learn(Ab::RAZE_NEAR, 1)
            .item(ItemId::BUTTERFLY),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ])
    .fixed_respawn(0.5.s())
    .build();

    let bad_edits: [fn(&mut ModifierSpec); 14] = [
        |m| m.magic_resist = ModifierSpec::MAX_RESIST + 1,
        |m| m.status_resist = -1,
        |m| m.status_resist = ModifierSpec::MAX_STATUS_RESIST + 1,
        |m| m.physical_damage = ModifierSpec::MIN_SCALE - 1,
        |m| m.magic_damage = ModifierSpec::MAX_SCALE + 1,
        |m| m.pure_damage = 0,
        |m| m.cooldown_rate = ModifierSpec::MIN_SCALE - 1,
        |m| m.mana_cost_rate = ModifierSpec::MAX_SCALE + 1,
        |m| m.move_speed = ModifierSpec::MIN_SCALE - 1,
        |m| m.max_hp = ModifierSpec::MAX_SCALE + 1,
        |m| m.max_mana = ModifierSpec::MIN_SCALE - 1,
        |m| m.gold_income = ModifierSpec::MAX_SCALE + 1,
        |m| m.attack_speed = ModifierSpec::MAX_ATTACK_SPEED + 1,
        |m| m.attack_speed = -ModifierSpec::MAX_ATTACK_SPEED - 1,
    ];
    for edit in bad_edits {
        let mut spec = sample_spec();
        edit(&mut spec);
        assert!(dotaoss_proto::BoundedModifierSpec::new(spec).is_none());
        let raw = dotaoss_proto::encode_frame_to_vec(&(
            4u8,
            Target::None,
            spec,
            dotaoss_proto::Ticks::new(10),
        ))
        .expect("encode bad spec");
        assert_eq!(
            dotaoss_proto::decode_payload::<Cheat>(&raw[dotaoss_proto::LEN_PREFIX..]),
            Err(dotaoss_proto::CodecError::Malformed)
        );
    }
    for ticks in [0, MAX_MODIFIER_TICKS + 1] {
        assert!(dotaoss_proto::ModifierTicks::new(ticks).is_none());
        let raw_mod = dotaoss_proto::encode_frame_to_vec(&(
            4u8,
            Target::None,
            sample_spec(),
            dotaoss_proto::Ticks::new(ticks),
        ))
        .expect("encode bad mod ticks");
        assert_eq!(
            dotaoss_proto::decode_payload::<Cheat>(&raw_mod[dotaoss_proto::LEN_PREFIX..]),
            Err(dotaoss_proto::CodecError::Malformed)
        );
        let raw_stun = dotaoss_proto::encode_frame_to_vec(&(
            30u8,
            Target::None,
            dotaoss_proto::Ticks::new(ticks),
        ))
        .expect("encode bad stun ticks");
        assert_eq!(
            dotaoss_proto::decode_payload::<Cheat>(&raw_stun[dotaoss_proto::LEN_PREFIX..]),
            Err(dotaoss_proto::CodecError::Malformed)
        );
    }
    let max_mod = apply_mod(Target::None, sample_spec(), MAX_MODIFIER_TICKS);
    let max_stun = Cheat::Stun {
        target: Target::None,
        ticks: dotaoss_proto::ModifierTicks::of::<MAX_MODIFIER_TICKS>(),
    };
    assert!(s.server_cheat_admission(rad, None, max_mod).is_ok());
    assert!(s.server_cheat_admission(rad, None, max_stun).is_ok());

    let pos_mod = apply_mod(Target::Pos(ARENA_WEST), sample_spec(), 10);
    expect_cheat_rejected(&mut s, rad, pos_mod, Rj::WrongTargetKind);
    let bogus_unit = Target::Unit(EntityId::new(999, 3));
    expect_cheat_rejected(
        &mut s,
        rad,
        apply_mod(bogus_unit, sample_spec(), 10),
        Rj::UnknownTarget,
    );

    // Targeted modifier lands only on target, lifts on expiry, replaces prior, clears idempotently.
    let (dire_hp0, rad_hp0) = (s.view(dire).max_hp, s.view(rad).max_hp);
    s.hero(rad)
        .apply_modifier(dire, mod_spec(|m| m.max_hp = 15_000), 0.2.s());
    assert!(s.view(dire).max_hp > dire_hp0 && s.view(rad).max_hp == rad_hp0);
    s.wait_until(0.5.s(), "modifier expires", |s| {
        s.view(dire).max_hp == dire_hp0
    });

    let base_as = s.view(rad).attack_speed;
    s.hero(rad)
        .apply_modifier(Target::None, mod_spec(|m| m.attack_speed = 600), 5.s());
    assert_eq!(s.view(rad).attack_speed - base_as, Fixed::from_int(600));
    s.hero(rad)
        .apply_modifier(Target::None, mod_spec(|m| m.max_hp = 12_000), 5.s());
    assert_eq!(s.view(rad).attack_speed, base_as);
    s.hero(rad)
        .clear_modifiers(Target::None)
        .clear_modifiers(Target::None);
    assert_eq!(s.view(rad).max_hp, rad_hp0);

    // Scaled mana cost shown, spent on cast, cleared on death (kept kit nominal & respawn clean).
    let full_mana = ability_mana_cost(Ab::RAZE_NEAR, 1);
    s.hero(rad)
        .apply_modifier(Target::None, mod_spec(|m| m.mana_cost_rate = 5_000), 30.s());
    assert_eq!(
        s.view(rad).ability(Ab::RAZE_NEAR).mana_cost(),
        Some(full_mana / 2)
    );
    let m0 = s.view(rad).mana;
    s.hero(rad).cast(Ab::RAZE_NEAR).until_cast();
    // Half the cost is spent; the cast point's regeneration gives back under one mana.
    assert!((full_mana / 2 - 1..=full_mana / 2).contains(&(m0 - s.view(rad).mana)));

    s.hero(rad).suicide();
    assert_eq!(
        s.player(rad).kit().unwrap().abilities[0].mana_cost(),
        Some(full_mana)
    );
    s.wait_for_respawn(rad, 2.s());
    assert_eq!(
        s.view(rad).ability(Ab::RAZE_NEAR).mana_cost(),
        Some(full_mana)
    );
}

#[test]
fn modifier_cheat_gold_income_scales_kill_and_assist_only() {
    let (mut s, [killer, victim]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item(ItemId::BUTTERFLY),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ])
    .at_game_time(1)
    .build();

    let g0 = s.player(killer).gold();
    s.hero(killer)
        .apply_modifier(Target::None, mod_spec(|m| m.gold_income = 15_000), 30.s());
    assert_eq!(s.player(killer).gold(), g0);

    // Passive gold unscaled.
    let g_p0 = s.player(killer).gold();
    s.advance(0.75.s());
    assert!(s.player(killer).gold() - g_p0 <= 1);

    // Sell refund unscaled 50%.
    s.hero(killer)
        .at(fountain_landing_aim(map_of(DOTA_ID), Team::Radiant));
    s.advance(11.s());
    let g_sell0 = s.player(killer).gold();
    s.hero(killer).sell(ItemId::BUTTERFLY);
    let bfly_cost = ITEMS[usize::from(ItemId::BUTTERFLY.0)].cost;
    // Half the price back; passive income pays a gold every 20 ticks, at most one in the tick
    // the sale takes.
    assert!(
        (0..=1).contains(&(s.player(killer).gold() - g_sell0 - bfly_cost * rules::SELL_PCT / 100))
    );

    // Kill bounty + assist share scaled 1.5x.
    s.hero(killer).at(ARENA_WEST);
    s.hero(victim)
        .at(offset(ARENA_WEST, 150, 0))
        .set_pools(1, 0);
    let (g_kill0, t_kill0) = (s.player(killer).gold(), s.game_time());
    let k_nw = s.player(killer).current_net_worth().unwrap();
    let v_nw = s.player(victim).current_net_worth().unwrap();
    let loss = (v_nw / rules::DEATH_GOLD_LOSS_SHARE).min(s.player(victim).gold());
    let fallen_nw = v_nw - loss;
    let kb = hero_bounty(1, 0, true) * 15_000 / 10_000;
    let ag = assist_gold(fallen_nw, 1, i64::from(k_nw + kb), i64::from(fallen_nw));
    let expected = kb + ag * 15_000 / 10_000;
    let killer_slot = s.player(killer).slot;
    let victim_id = s.seen_hero(killer, victim).id;
    let mark = s.checkpoint();
    s.hero(killer).attack(victim).until_hit();
    s.wait_death(victim);
    // On top of the bounty, the unscaled passive gold of the ticks the kill took at
    // `PASSIVE_GOLD_PER_MINUTE` (phase-shifted by at most one gold).
    let rate = u64::from(s.tick_rate().per_second());
    let ticks =
        ((s.game_time() - t_kill0).as_nanos() * u128::from(rate) + 500_000_000) / 1_000_000_000;
    let denom = 60 * rate;
    let scaled =
        u64::try_from(ticks).expect("elapsed ticks fit u64") * rules::PASSIVE_GOLD_PER_MINUTE;
    let passive = (scaled / denom) as i32..=scaled.div_ceil(denom) as i32;
    assert!(passive.contains(&(s.player(killer).gold() - g_kill0 - expected)));
    let paid_gold: i32 = s
        .events_for(killer)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Paid {
                to,
                payment:
                    dotaoss_proto::Payment::Gold {
                        amount,
                        why: dotaoss_proto::GoldWhy::KillBounty | dotaoss_proto::GoldWhy::Assist,
                        ..
                    },
                from: Some(u),
                ..
            } if to == killer_slot && u == victim_id => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(paid_gold, expected);
}

fn map1_solo(cheats: bool) -> (TestServer, SeatHandle) {
    let mut b = TestServer::builder().map(MapId(1)).cheats(cheats);
    if cheats {
        b = b.no_creeps();
    }
    let (s, [rad]) = b.seats([Seat::rad(HeroId::SHADOW_FIEND)]).build();
    (s, rad)
}

struct CursorAt(Vec2);

impl CommandContext for CursorAt {
    fn item(&self, word: &str) -> Option<ItemId> {
        Plain.item(word)
    }
    fn hero(&self, word: &str) -> Option<HeroId> {
        Plain.hero(word)
    }
    fn cursor(&self) -> Option<Vec2> {
        Some(self.0)
    }
}

enum CheatAsk {
    Typed(&'static str),
    Button(Cheat),
    AtCreated(Cheat),
}

type CheatStep = (CheatAsk, fn(&WorldView, dotaoss_proto::Tick) -> bool);

fn demo_spot() -> Vec2 {
    dotaoss_core::fountain_landing_aim(map_of(MapId(1)), Team::Radiant) + pt(1200, 1200)
}

fn cheat_from_ask(asked: &CheatAsk) -> Cheat {
    match asked {
        Typed(line) => {
            assert!(!line.starts_with('-') || is_chat_command(line));
            parse_command(line, &CursorAt(demo_spot())).expect("valid cheat")
        }
        Button(c) | AtCreated(c) => *c,
    }
}

fn p0(v: &WorldView) -> &PlayerView {
    v.player(SlotId::of::<0>()).unwrap()
}

fn h0(v: &WorldView) -> Option<&UnitView> {
    v.unit(p0(v).unit?)
}

fn h1(v: &WorldView) -> Option<&UnitView> {
    v.unit(v.player(SlotId::of::<1>())?.unit?)
}

fn created_ability_levels(v: &WorldView) -> Option<Vec<(Option<u8>, u8)>> {
    Some(
        h1(v)?
            .abilities
            .iter()
            .filter(|a| a.max_level > 1)
            .map(|a| (a.level, a.max_level))
            .collect(),
    )
}

fn count_lane_creeps(v: &WorldView) -> usize {
    v.units.iter().filter(|u| is_lane_creep(u.kind)).count()
}

fn count_neutrals(v: &WorldView) -> usize {
    v.units
        .iter()
        .filter(|u| u.team == Team::Neutral && dotaoss_core::kind_def(u.kind).creep)
        .count()
}

fn has_item(u: Option<&UnitView>, item: ItemId) -> bool {
    u.is_some_and(|h| h.items.iter().flatten().any(|i| i.id == item))
}

fn all_cheat_steps() -> Vec<CheatStep> {
    vec![
        (Typed("-gold 5000"), |v, _| {
            p0(v).gold().is_some_and(|g| g >= 5000)
        }),
        (Typed("dota_dev hero_level 3"), |v, _| p0(v).level == 4),
        (
            Button(Cheat::Experience {
                amount: dotaoss_proto::CheatExperience::of::<1_000>(),
            }),
            |v, _| p0(v).xp() == rules::XP_THRESHOLDS[3] + 1_000,
        ),
        (Typed("-item item_blink"), |v, _| {
            has_item(h0(v), ItemId::BLINK_DAGGER)
        }),
        (Typed("dota_create_item item_flask"), |v, _| {
            has_item(h0(v), ItemId::HEALING_SALVE)
        }),
        (Typed("-startgame"), |v, _| {
            let pregame = dotaoss_core::default_rules(map_of(MapId(1))).pregame_ticks;
            v.game_tick(pregame).index() >= pregame.count()
        }),
        (Typed("-createhero pudge enemy"), |v, _| {
            v.player(SlotId::of::<1>())
                .is_some_and(|p| p.hero == HeroId::PUDGE && p.team == Team::Dire)
        }),
        (Typed("-levelbots 2"), |v, _| {
            v.player(SlotId::of::<1>()).is_some_and(|p| p.level == 3)
        }),
        (Typed("-allvision"), |v, _| h1(v).is_some()),
        (AtCreated(Cheat::Levels { count: 30 }), |v, _| {
            v.player(SlotId::of::<1>()).is_some_and(|p| p.level == 30)
        }),
        (AtCreated(Cheat::MaxAbilities), |v, _| {
            created_ability_levels(v).is_some_and(|ls| ls.iter().all(|(l, cap)| *l == Some(*cap)))
        }),
        (AtCreated(Cheat::UnlearnAbilities), |v, _| {
            created_ability_levels(v).is_some_and(|ls| ls.iter().all(|(l, _)| *l == Some(0)))
        }),
        (
            AtCreated(Cheat::Item {
                item: ItemId::BLINK_DAGGER,
            }),
            |v, _| has_item(h1(v), ItemId::BLINK_DAGGER),
        ),
        (AtCreated(Cheat::RemoveHero), |v, _| {
            v.player(SlotId::of::<1>()).is_none()
        }),
        (Typed("-spawncreeps"), |v, _| count_lane_creeps(v) > 0),
        (Typed("-killcreeps"), |v, _| count_lane_creeps(v) == 0),
        (Typed("-disablecreepspawn"), |v, sent| {
            assert_eq!(count_lane_creeps(v), 0);
            let pregame = dotaoss_core::default_rules(map_of(MapId(1))).pregame_ticks;
            v.game_tick(pregame).index() >= sent.index() + rules::WAVE_PERIOD_TICKS + 5
        }),
        (Typed("-enablecreepspawn"), |v, _| count_lane_creeps(v) > 0),
        (Typed("-killcreeps"), |v, _| {
            count_lane_creeps(v) == 0 && count_neutrals(v) == 0
        }),
        (Typed("-spawnneutrals"), |v, _| count_neutrals(v) > 0),
        (Typed("-wtf"), |v, _| {
            h0(v).is_some_and(|h| h.abilities.iter().all(|a| a.mana_cost() == Some(0)))
        }),
        (Typed("-unwtf"), |v, _| {
            h0(v).is_some_and(|h| {
                h.abilities
                    .iter()
                    .any(|a| a.mana_cost().is_some_and(|c| c > 0))
            })
        }),
        (
            Button(Cheat::SetPools {
                health: dotaoss_proto::CheatHealthPct::of::<40>(),
                mana: dotaoss_proto::CheatManaPct::of::<40>(),
            }),
            |v, _| h0(v).is_some_and(|h| h.hp * 100 <= h.max_hp * 41),
        ),
        (
            Button(Cheat::Restore {
                amounts: dotaoss_proto::CheatRestore::from_bps(3_500, 3_500).unwrap(),
                ticks: dotaoss_proto::ModifierTicks::of::<30>(),
            }),
            |v, _| {
                h0(v)
                    .is_some_and(|h| h.hp * 100 >= h.max_hp * 74 && h.mana * 100 >= h.max_mana * 74)
            },
        ),
        (Typed("-refresh"), |v, _| {
            h0(v).is_some_and(|h| h.hp == h.max_hp)
        }),
        (Typed("-teleport"), |v, _| {
            h0(v).is_some_and(|h| h.pos.within(demo_spot(), Fixed::from_int(400)))
        }),
        (Typed("-invulnerable"), |v, _| {
            h0(v).is_some_and(|h| h.hp == h.max_hp)
        }),
        (
            Button(Cheat::Damage {
                target: Target::None,
                amount: dotaoss_proto::CheatDamage::of::<200>(),
                kind: DamageKind::Pure,
            }),
            |v, _| {
                let h = h0(v).expect("hero alive");
                assert_eq!(h.hp, h.max_hp, "-invulnerable must prevent HP loss on hit");
                true
            },
        ),
        (Typed("-respawn"), |v, _| {
            let home = dotaoss_core::fountain_landing_aim(map_of(MapId(1)), Team::Radiant);
            h0(v).is_some_and(|h| h.pos.within(home, Fixed::from_int(400)))
        }),
        (
            Button(Cheat::Stun {
                target: Target::None,
                ticks: dotaoss_proto::ModifierTicks::of::<60>(),
            }),
            |v, _| h0(v).is_some_and(|h| h.statuses.bits & StatusFlags::STUNNED != 0),
        ),
        (Button(Cheat::TimeOfDay { night: true }), |v, _| {
            !v.clock.day.is_zero()
        }),
        (
            Button(Cheat::CreateCreeps {
                enemy: true,
                at: demo_spot(),
            }),
            |v, _| count_lane_creeps(v) > 0,
        ),
        (Typed("-suicide"), |v, _| {
            !p0(v).respawn_left.is_zero() && p0(v).deaths == 1
        }),
        (Typed("-resetbuyback"), |v, _| {
            p0(v)
                .buyback()
                .is_some_and(|b| b.ready_at > dotaoss_proto::Tick::ZERO)
        }),
        (Button(Cheat::ResetHero), |v, _| {
            p0(v).level == 1
                && p0(v)
                    .gold()
                    .is_some_and(|g| (rules::STARTING_GOLD..=rules::STARTING_GOLD + 1).contains(&g))
        }),
        (
            Button(Cheat::Destroy {
                target: Target::None,
            }),
            |v, _| !p0(v).respawn_left.is_zero(),
        ),
    ]
}

fn map_midpoint(map: MapId) -> Vec2 {
    let f = map_of(map).fountains;
    Vec2 {
        x: Fixed {
            raw: (f[0].x.raw + f[1].x.raw) / 2,
        },
        y: Fixed {
            raw: (f[0].y.raw + f[1].y.raw) / 2,
        },
    }
}

#[test]
fn every_command_does_what_dotas_does_and_the_replay_keeps_them() {
    let (mut s, [rad]) = TestServer::builder()
        .map(MapId(1))
        .with_replay_parity()
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();

    let steps = all_cheat_steps();
    for (idx, (asked, holds)) in steps.iter().enumerate() {
        let cheat = cheat_from_ask(asked);
        let aimed = matches!(asked, AtCreated(_))
            .then(|| {
                s.view_of(rad)
                    .player(SlotId::of::<1>())
                    .and_then(|p| p.unit)
            })
            .flatten();
        let pregame = dotaoss_core::default_rules(map_of(MapId(1))).pregame_ticks;
        let sent_tick = s.view_of(rad).game_tick(pregame);
        s.step_seat_orders(&[(rad, IssuedOrder::cheat_on(aimed, cheat))]);
        s.wait_until(45.s(), &format!("cheat step #{idx} holds"), |s| {
            holds(s.session(rad).current().unwrap(), sent_tick)
        });
    }

    let records = s.replay_records();
    let started = records.iter().find_map(|r| match r {
        ReplayRecord::Msg(ServerMsg::MatchStart { info }) => Some(info.cheats),
        _ => None,
    });
    assert_eq!(started, Some(true));

    let recorded: Vec<Cheat> = records
        .iter()
        .flat_map(|r| match r {
            ReplayRecord::Orders { orders, .. } => orders.clone(),
            _ => Vec::new(),
        })
        .filter_map(|o| match o.order {
            dotaoss_proto::RecordedOrder::Cheat { cheat, .. } => Some(*cheat),
            _ => None,
        })
        .collect();
    let expected: Vec<Cheat> = steps.iter().map(|(ask, _)| cheat_from_ask(ask)).collect();
    assert_eq!(recorded, expected);

    let seen_levels: Vec<_> = records
        .iter()
        .filter_map(|r| match r {
            ReplayRecord::Msg(ServerMsg::Spectate(full)) => created_ability_levels(&full.view),
            _ => None,
        })
        .collect();
    assert!(
        seen_levels
            .iter()
            .any(|book| book.iter().all(|(l, cap)| *l == Some(*cap)))
    );
    assert!(
        seen_levels
            .iter()
            .any(|book| book.iter().all(|(l, _)| *l == Some(0)))
    );
}

#[test]
fn a_match_without_cheats_refuses_every_command() {
    let (mut s, rad) = map1_solo(false);
    for (idx, (asked, _)) in all_cheat_steps().iter().enumerate() {
        let cheat = cheat_from_ask(asked);
        assert_eq!(
            s.step_seat_orders_raw(&[(rad, IssuedOrder::cheat(cheat))])[0],
            [RejectReason::NoCheats],
            "step #{idx}"
        );
    }
}

#[test]
fn a_player_cannot_order_or_cheat_another_players_hero_with_cheats_off_or_on() {
    let mid = map_midpoint(MapId(1));
    for cheats in [false, true] {
        let (mut s, [rad, dire]) = TestServer::builder()
            .map(MapId(1))
            .cheats(cheats)
            .seats([
                Seat::rad(HeroId::SHADOW_FIEND),
                Seat::dire(HeroId::SHADOW_FIEND),
            ])
            .build();
        s.hero(rad).move_to(mid);
        s.hero(dire).move_to(mid);
        s.wait_until(30.s(), "Radiant sees Dire at mid", |s| {
            s.entity_of(rad, dire).is_some()
        });
        let dire_id = s.entity_of(rad, dire).unwrap();
        let orders = [
            IssuedOrder::unit(
                Some(dire_id),
                Order::Move {
                    target: dotaoss_proto::NavTarget::None,
                },
            ),
            IssuedOrder::cheat_on(Some(dire_id), Cheat::RemoveHero),
            IssuedOrder::cheat_on(Some(dire_id), Cheat::Suicide),
        ];
        for order in &orders {
            assert_eq!(
                s.step_seat_orders_raw(&[(rad, order.clone())])[0],
                [RejectReason::NotYourUnit],
                "cheats={cheats}, {order:?}"
            );
        }
    }
}

#[test]
fn setup_cheats_reject_out_of_range_values() {
    for (health, mana) in [(0u8, 50u8), (101, 50), (50, 101), (255, 255)] {
        let raw = dotaoss_proto::encode_frame_to_vec(&(24u8, health, mana)).expect("encode");
        assert_eq!(
            dotaoss_proto::decode_payload::<Cheat>(&raw[dotaoss_proto::LEN_PREFIX..]),
            Err(dotaoss_proto::CodecError::Malformed)
        );
    }
    for amount in [0u16, 1001, u16::MAX] {
        let raw =
            dotaoss_proto::encode_frame_to_vec(&(25u8, Target::None, amount, DamageKind::Pure))
                .expect("encode");
        assert_eq!(
            dotaoss_proto::decode_payload::<Cheat>(&raw[dotaoss_proto::LEN_PREFIX..]),
            Err(dotaoss_proto::CodecError::Malformed)
        );
    }
    for ticks in [0u32, u32::MAX] {
        let raw = dotaoss_proto::encode_frame_to_vec(&(
            26u8,
            Target::None,
            dotaoss_proto::Ticks::new(ticks),
        ))
        .expect("encode");
        assert_eq!(
            dotaoss_proto::decode_payload::<Cheat>(&raw[dotaoss_proto::LEN_PREFIX..]),
            Err(dotaoss_proto::CodecError::Malformed)
        );
    }
}

#[test]
fn setup_cheats_rejected_when_cheats_disabled() {
    let valid_cheats = [
        Cheat::SetPools {
            health: dotaoss_proto::CheatHealthPct::of::<25>(),
            mana: dotaoss_proto::CheatManaPct::of::<10>(),
        },
        Cheat::Damage {
            target: Target::None,
            amount: dotaoss_proto::CheatDamage::of::<100>(),
            kind: DamageKind::Pure,
        },
        Cheat::SpellImmunity {
            target: Target::None,
            ticks: dotaoss_proto::ModifierTicks::of::<1>(),
        },
    ];
    let (mut s, rad) = map1_solo(false);
    let (init_effects, init_statuses) = (s.view(rad).effects.clone(), s.view(rad).statuses);
    for cheat in valid_cheats {
        assert_eq!(
            s.step_seat_orders_raw(&[(rad, IssuedOrder::cheat(cheat))])[0],
            [RejectReason::NoCheats],
            "{cheat:?}"
        );
    }
    let hero = s.view(rad);
    assert_eq!((hero.hp, hero.mana), (hero.max_hp, hero.max_mana));
    assert_eq!(
        (&hero.effects, hero.statuses),
        (&init_effects, init_statuses)
    );
}

/// Under Free Spells (`wtf` / `dota_ability_debug 1`), all item cooldowns including Blink Dagger's
/// 3s damage lockout are suppressed cleanly; live Dota 7029 forgets to bypass Blink's damage mute.
#[test]
fn free_spells_suppresses_blink_dagger_damage_lockout() {
    use dotaoss_testkit::{ARENA_WEST, item};

    let refresher = item("item_refresher");
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(ARENA_WEST)
            .level(10)
            .items([ItemId::BLINK_DAGGER, refresher]),
        Seat::dire(HeroId::SVEN)
            .at(offset(ARENA_WEST, 200, 0))
            .level(10),
    ])
    .wtf(true)
    .passive()
    .expect_dota_bug(
        "dota-742a-7029-free-spells-blink-damage-lockout",
        "Free Spells suppresses Blink Dagger 3s damage lockout uniformly (live 7029 keeps 2.9s lockout)",
    )
    .build();
    s.start_game();

    // Control: under Free Spells (dota_ability_debug 1), casting Refresher Orb incurs 0.0 s CD.
    s.hero(rad).use_item(refresher).until_cast();
    assert_eq!(
        s.view(rad).item_cooldown(refresher),
        std::time::Duration::ZERO
    );

    // Under Free Spells, taking hero damage leaves Blink Dagger at 0.0s cooldown.
    s.hero(dire).hit(rad, 50, DamageKind::Pure);
    s.advance(100.ms());
    let cd = s.view(rad).item_cooldown(ItemId::BLINK_DAGGER);
    assert_eq!(
        cd,
        std::time::Duration::ZERO,
        "expected Free Spells to keep Blink Dagger off cooldown, got {cd:?}"
    );
}

#[test]
fn typed_invulnerable_command_blocks_damage_while_off_takes_full_damage() {
    let (mut s, rad) = map1_solo(true);
    let spot = demo_spot();
    s.hero(rad).at(spot).refresh_hero(true, true);
    s.advance(100.ms());
    let max_hp = s.view(rad).max_hp;

    // Positive control: before `-invulnerable`, 200 Pure damage reduces HP.
    s.hero(rad).hit(rad, 200, DamageKind::Pure);
    s.advance(100.ms());
    assert!(
        s.view(rad).hp <= max_hp - 180,
        "control: hero must lose HP before -invulnerable (got {} / {max_hp})",
        s.view(rad).hp
    );

    // Typed `-invulnerable` parsed through the chat cheat command must block 200 Pure damage.
    s.hero(rad).refresh_hero(true, true);
    s.advance(100.ms());
    let invuln_cheat = cheat_from_ask(&Typed("-invulnerable"));
    s.step_seat_orders(&[(rad, IssuedOrder::cheat(invuln_cheat))]);
    s.advance(100.ms());
    let before = s.view(rad).hp;
    s.hero(rad).hit(rad, 200, DamageKind::Pure);
    s.advance(100.ms());
    assert_eq!(
        s.view(rad).hp,
        before,
        "typed -invulnerable command must prevent all HP loss"
    );
}

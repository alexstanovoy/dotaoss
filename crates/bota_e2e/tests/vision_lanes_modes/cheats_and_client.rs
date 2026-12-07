//! Cheats, Cheat Commands, and ClientSession folding/validation E2E tests
//! (verified against Dota 2 7.42a).

use core::convert::Infallible;

use bota_client_core::{
    AckPolicy, ClientSession, IngestError, IssuedOrder, Observer, SessionError, SessionOptions,
};
use bota_core::{
    ITEMS, ability_mana_cost, assist_gold, fountain_landing_aim, hero_bounty, map_of, rules,
};
use bota_proto::{
    AbilityId, AggroView, Angle, Cheat, CreepSide, EffectId, EffectView, EntityId, EventKind,
    HeroId, ItemId, LootView, MAX_MODIFIER_TICKS, MapId, ModifierSpec, Order, ProjectileView,
    RejectReason, RulePreset, ServerMsg, SkippedTick, SlotId, StockView, Target, Team, UnitKind,
    Vec2, WorldView,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};

fn sample_spec() -> ModifierSpec {
    ModifierSpec {
        magic_resist: 1000,
        status_resist: 500,
        physical_damage: 11_000,
        ..ModifierSpec::NOMINAL
    }
}

#[test]
fn cheats_refusal_without_flag_and_dead_hero_gate_across_all_commands() {
    let at = rules::DEMO_LANE_CORNERS[1];
    let cmds = vec![
        Cheat::Gold { amount: 1 },
        Cheat::Levels { count: 1 },
        Cheat::Refresh,
        Cheat::Item {
            item: ItemId::BUTTERFLY,
        },
        Cheat::ApplyModifier {
            target: Target::None,
            spec: ModifierSpec::NOMINAL,
            ticks: 10,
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
        Cheat::LearnAbility { slot: 0 },
        Cheat::ToggleUpgrade { scepter: false },
        Cheat::RefreshHero {
            spells: true,
            health: true,
        },
    ];

    // 1. Cheats disabled: MatchInfo reports cheats=false and EVERY cheat is refused with NoCheats.
    let (mut plain, [p_hero]) = TestServer::builder()
        .map(MapId(1))
        .cheats(false)
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
        .build();
    assert!(!plain.session(p_hero).statics().metadata().cheats);
    for c in &cmds {
        plain
            .hero(p_hero)
            .try_order(Order::Cheat { cheat: *c })
            .expect_rejected(RejectReason::NoCheats);
    }

    // 2. Cheats enabled: MatchInfo reports cheats=true; living hero accepted for every command;
    //    dead hero accepted except where a living body is required (`HeroDead`).
    let (mut s, [hero]) = TestServer::builder()
        .map(MapId(1))
        .cheats(true)
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
        .build();
    assert!(s.session(hero).statics().metadata().cheats);
    for c in &cmds {
        assert!(
            s.server_admission(hero, None, Order::Cheat { cheat: *c }, false)
                .is_ok(),
            "living hero admits {c:?}"
        );
    }

    s.hero(hero).suicide();
    assert!(!s.is_alive(hero));
    for c in &cmds {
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
        let res = s.server_admission(hero, None, Order::Cheat { cheat: *c }, false);
        if want_dead {
            assert_eq!(res, Err(RejectReason::HeroDead), "dead hero refuses {c:?}");
        } else {
            assert_eq!(res, Ok(()), "dead hero admits {c:?}");
        }
    }
}

#[test]
fn cheat_gold_levels_refresh_item_wtf_creeps_neutrals_start_game_night_vision_invuln_reset_and_bots()
 {
    let demo_mid = rules::DEMO_LANE_CORNERS[1];
    // 1. Gold (clamps at 0), Levels (emits LevelUp per level, caps at HERO_MAX_LEVEL),
    //    Item (free, emits ItemBought), Refresh (fills pools, clears spell/item CD & Glyph lock),
    //    WTF mode (0 mana / 0 CD while on, restores when off), ResetHero (L1, 0 XP, starting gold, fountain).
    {
        let (mut s, [hero]) = TestServer::builder()
            .map(MapId(1))
            .no_creeps()
            .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND).at(demo_mid)])
            .build();
        let g0 = s.player(hero).gold();
        s.hero(hero).add_gold(500);
        assert_eq!(s.player(hero).gold(), g0 + 500);
        s.hero(hero).add_gold(-100_000);
        assert_eq!(s.player(hero).gold(), 0, "gold never drops below 0");

        let mark = s.checkpoint();
        s.hero(hero).cheat(Cheat::Levels { count: 3 });
        assert_eq!((s.player(hero).level, s.view(hero).level), (4, 4));
        let lvlups = s
            .events_for(hero)
            .since(mark)
            .all()
            .filter(|e| matches!(e.kind, EventKind::LevelUp { .. }))
            .count();
        assert_eq!(lvlups, 3);
        s.hero(hero).cheat(Cheat::Levels { count: 100 });
        assert_eq!(s.player(hero).level, rules::HERO_MAX_LEVEL);

        let g_before = s.player(hero).gold();
        let mark_it = s.checkpoint();
        s.hero(hero).item(ItemId::BUTTERFLY);
        assert!(s.view(hero).has_item(ItemId::BUTTERFLY));
        assert_eq!(s.player(hero).gold(), g_before);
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

        // WTF mode + Refresh: cast Raze -> cooldown set -> WTF clears CD & mana cost -> off restores.
        s.hero(hero).learn(AbilityId::RAZE_NEAR, 1);
        let full_cost = ability_mana_cost(AbilityId::RAZE_NEAR, 1);
        s.hero(hero).cast(AbilityId::RAZE_NEAR).until_cast();
        assert!(!s.view(hero).ability_ready(AbilityId::RAZE_NEAR));
        s.wtf(true);
        assert!(s.view(hero).ability_ready(AbilityId::RAZE_NEAR));
        assert_eq!(
            s.view(hero).ability(AbilityId::RAZE_NEAR).mana_cost,
            Some(0)
        );
        s.wtf(false);
        assert_eq!(
            s.view(hero).ability(AbilityId::RAZE_NEAR).mana_cost,
            Some(full_cost)
        );

        // Refresh fills HP/mana, clears ability/item cooldowns, grants Glyph charge & ends lock!
        s.hero(hero)
            .set_pools(10, 50)
            .cast(AbilityId::RAZE_NEAR)
            .until_cast();
        s.hero(hero).refresh();
        assert_eq!(s.view(hero).hp, s.view(hero).max_hp);
        assert_eq!(s.view(hero).mana, s.view(hero).max_mana);
        assert!(s.view(hero).ability_ready(AbilityId::RAZE_NEAR));
        assert!(s.glyph_state(hero, Team::Radiant).unwrap().charges.unwrap() >= 1);
        assert_eq!(
            s.glyph_state(hero, Team::Radiant).unwrap().ready_after,
            Some(secs(0.0))
        );

        // ResetHero restores L1, 0 XP, starting gold, clears items, moves to fountain!
        s.hero(hero).reset_hero();
        assert_eq!(
            (
                s.player(hero).level,
                s.player(hero).xp,
                s.player(hero).gold()
            ),
            (1, 0, rules::STARTING_GOLD)
        );
        assert!(!s.view(hero).has_item(ItemId::BUTTERFLY));
        let home = fountain_landing_aim(map_of(MapId(1)), Team::Radiant);
        assert!(s.view(hero).pos.within(home, rules::units(400)));
    }

    // 2. Respawn (revives dead hero & moves living damaged hero home at full HP), Invulnerable
    //    (persists through death/respawn, fountain invuln remains until command), CreateHero +
    //    LevelBots + default Stand order (no auto-attack, kept after teleport) + AllVision!
    {
        let mid = ARENA_WEST;
        let (mut s, [hero, dire_seat]) = TestServer::builder()
            .map(MapId(0))
            .with_fog()
            .no_creeps()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND),
                SeatSpec::dire(HeroId::AXE),
            ])
            .build();
        let home = fountain_landing_aim(map_of(MapId(0)), Team::Radiant);
        let spawn_spot = bota_core::hero_start_pos(map_of(MapId(0)), Team::Radiant);
        s.hero(hero).at(mid).stop();
        s.hero(hero).suicide().respawn();
        assert!(s.is_alive(hero) && s.view(hero).pos.within(spawn_spot, rules::units(500)));

        let id_before = s.view(hero).id;
        s.hero(hero).at(mid).set_pools(10, 50).respawn();
        assert_eq!(
            s.view(hero).id,
            id_before,
            "living respawn moves same body home"
        );
        assert!(s.view(hero).pos.within(home, rules::units(400)));
        assert_eq!(s.view(hero).hp, s.view(hero).max_hp);

        // Invulnerable persists across death/respawn; disabling leaves fountain invuln until command.
        s.hero(hero).invulnerable(true);
        assert!(s.view(hero).is_invulnerable());
        s.hero(hero).suicide().respawn();
        assert!(s.view(hero).is_invulnerable());
        s.hero(hero).invulnerable(false);
        assert!(
            s.view(hero).is_invulnerable(),
            "fountain invuln holds until command"
        );
        s.hero(hero).stop();
        assert!(
            !s.view(hero).is_invulnerable(),
            "command breaks fountain invuln"
        );

        // AllVision reveals fogged enemy hero and hides it again when turned off;
        // CreateHero spawns a Dire bot that LevelBots levels without leveling seated players!
        assert!(
            !s.can_see_seat(hero, dire_seat),
            "seated enemy hero hidden in fog"
        );
        let far = fountain_landing_aim(map_of(MapId(0)), Team::Dire);
        s.hero(hero).create_hero(HeroId::PUDGE, true, far);
        s.all_vision(true);
        assert!(
            s.can_see_seat(hero, dire_seat),
            "AllVision reveals fogged enemy hero"
        );
        let bot = s.require_unit(hero, |u| u.hero == Some(HeroId::PUDGE));
        assert_eq!(s.unit_view(bot).team, Team::Dire);
        assert!(s.unit_view(bot).pos.within(far, rules::units(400)));
        s.level_bots(4);
        assert_eq!(s.unit_view(bot).level, 5);
        assert_eq!(
            s.player(hero).level,
            1,
            "LevelBots does not level Radiant player"
        );
        assert_eq!(
            s.player(dire_seat).level,
            1,
            "LevelBots does not level seated Dire player"
        );
        s.all_vision(false);
        assert!(
            !s.can_see_seat(hero, dire_seat),
            "turning AllVision off restores fog over enemy hero"
        );

        // Created hero beside player stands idle without auto-attacking, even after teleport!
        s.all_vision(true);
        s.hero(hero).at(mid).stop();
        let enemy_bot = s.spawn_created_hero(
            hero,
            HeroId::SHADOW_FIEND,
            true,
            mid + Vec2::from_ints(120, 0),
        );
        let mark = s.checkpoint();
        let bot_pos = s.unit_view(enemy_bot).pos;
        s.advance(secs(2.0));
        assert!(
            s.events_for(hero)
                .since(mark)
                .find(|ev| matches!(ev, EventKind::Damaged { source: Some(src), .. } if *src == enemy_bot.id()))
                .is_none()
        );
        assert_eq!(s.unit_view(enemy_bot).pos, bot_pos);
        s.unit(enemy_bot).at(mid + Vec2::from_ints(180, 0));
        s.advance(secs(1.0));
        assert!(
            s.events_for(hero)
                .since(mark)
                .find(|ev| matches!(ev, EventKind::Damaged { source: Some(src), .. } if *src == enemy_bot.id()))
                .is_none()
        );
    }

    // 3. Creeps (SpawnCreeps, KillCreeps by side, CreepSpawning toggle, CreateCreeps),
    //    Neutrals (SpawnNeutrals, KillCreeps::Neutral), StartGame, and TimeOfDay 5-min cycle!
    {
        let (mut s, [hero]) = TestServer::builder()
            .map(MapId(1))
            .all_vision(true)
            .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
            .build();
        s.spawn_creeps();
        assert_eq!(s.lane_creeps(hero, Team::Radiant).len(), 4);
        assert_eq!(s.lane_creeps(hero, Team::Dire).len(), 4);
        s.kill_creeps(CreepSide::Radiant);
        assert_eq!(s.lane_creeps(hero, Team::Radiant).len(), 0);
        assert_eq!(s.lane_creeps(hero, Team::Dire).len(), 4);
        s.kill_creeps(CreepSide::All);

        s.create_creeps(hero, true, demo_mid);
        assert_eq!(s.lane_creeps(hero, Team::Dire).len(), 4);
        s.kill_creeps(CreepSide::All);

        // StartGame jumps clock to horn (day breaks, first wave spawns); repeat is no-op.
        s.start_game();
        assert!(!s.is_night(), "day breaks at horn");
        assert_eq!(s.clock_secs(), 0);
        assert_eq!(
            s.lane_creeps(hero, Team::Radiant).len() + s.lane_creeps(hero, Team::Dire).len(),
            8
        );
        // TimeOfDay(night=true) starts 5-minute night; repeats are no-op; day returns after 300s.
        s.time_of_day(true);
        assert!(s.is_night());
        s.time_of_day(true);
        assert!(s.is_night());
        s.advance(secs(300.0));
        assert!(!s.is_night(), "day breaks after 5-minute night");

        // Neutrals on full map: SpawnNeutrals populates camps, KillCreeps::Neutral clears them.
        let (mut sf, [_fh]) = TestServer::builder()
            .no_creeps()
            .all_vision(true)
            .with_spectator()
            .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
            .build();
        let count_neutrals = |srv: &TestServer| {
            srv.full_view()
                .units()
                .filter(|u| u.kind == UnitKind::CreepNeutral)
                .count()
        };
        assert_eq!(count_neutrals(&sf), 0);
        sf.spawn_neutrals();
        assert!(count_neutrals(&sf) > 0, "SpawnNeutrals populates camps");
        sf.kill_creeps(CreepSide::Neutral);
        assert_eq!(count_neutrals(&sf), 0, "KillCreeps::Neutral clears camps");
    }
}

#[test]
fn modifier_cheat_validation_targeting_expiry_replace_death_gold_income_and_mana_scaling() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .learn(AbilityId::RAZE_NEAR, 1)
                .item(ItemId::BUTTERFLY),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();

    // 1. Out-of-bounds ModifierSpec fields & durations rejected with BadCheat; MAX_MODIFIER_TICKS ok.
    type SpecEdit = fn(&mut ModifierSpec);
    let bad_specs: Vec<(&str, SpecEdit)> = vec![
        ("magic_resist", |m| {
            m.magic_resist = ModifierSpec::MAX_RESIST + 1
        }),
        ("status_resist low", |m| m.status_resist = -1),
        ("status_resist high", |m| {
            m.status_resist = ModifierSpec::MAX_STATUS_RESIST + 1
        }),
        ("physical_damage", |m| {
            m.physical_damage = ModifierSpec::MIN_SCALE - 1
        }),
        ("magic_damage", |m| {
            m.magic_damage = ModifierSpec::MAX_SCALE + 1
        }),
        ("pure_damage", |m| m.pure_damage = 0),
        ("cooldown_rate", |m| {
            m.cooldown_rate = ModifierSpec::MIN_SCALE - 1
        }),
        ("mana_cost_rate", |m| {
            m.mana_cost_rate = ModifierSpec::MAX_SCALE + 1
        }),
        ("move_speed", |m| m.move_speed = ModifierSpec::MIN_SCALE - 1),
        ("max_hp", |m| m.max_hp = ModifierSpec::MAX_SCALE + 1),
        ("max_mana", |m| m.max_mana = ModifierSpec::MIN_SCALE - 1),
        ("gold_income", |m| {
            m.gold_income = ModifierSpec::MAX_SCALE + 1
        }),
        ("attack_speed high", |m| {
            m.attack_speed = ModifierSpec::MAX_ATTACK_SPEED + 1
        }),
        ("attack_speed low", |m| {
            m.attack_speed = -ModifierSpec::MAX_ATTACK_SPEED - 1
        }),
    ];
    for (name, edit) in bad_specs {
        let mut spec = sample_spec();
        edit(&mut spec);
        s.hero(rad)
            .try_order(Order::Cheat {
                cheat: Cheat::ApplyModifier {
                    target: Target::None,
                    spec,
                    ticks: 10,
                },
            })
            .expect_rejected(RejectReason::BadCheat);
        let _ = name;
    }
    for ticks in [0, MAX_MODIFIER_TICKS + 1] {
        s.hero(rad)
            .try_order(Order::Cheat {
                cheat: Cheat::ApplyModifier {
                    target: Target::None,
                    spec: sample_spec(),
                    ticks,
                },
            })
            .expect_rejected(RejectReason::BadCheat);
        s.hero(rad)
            .try_order(Order::Cheat {
                cheat: Cheat::Stun {
                    target: Target::None,
                    ticks,
                },
            })
            .expect_rejected(RejectReason::BadCheat);
    }
    assert!(
        s.server_admission(
            rad,
            None,
            Order::Cheat {
                cheat: Cheat::ApplyModifier {
                    target: Target::None,
                    spec: sample_spec(),
                    ticks: MAX_MODIFIER_TICKS,
                },
            },
            false,
        )
        .is_ok()
    );
    assert!(
        s.server_admission(
            rad,
            None,
            Order::Cheat {
                cheat: Cheat::Stun {
                    target: Target::None,
                    ticks: MAX_MODIFIER_TICKS,
                },
            },
            false,
        )
        .is_ok()
    );

    // Invalid targets (ground -> WrongTargetKind; nonexistent entity -> UnknownTarget).
    s.hero(rad)
        .try_order(Order::Cheat {
            cheat: Cheat::ApplyModifier {
                target: Target::Pos(ARENA_WEST),
                spec: sample_spec(),
                ticks: 10,
            },
        })
        .expect_rejected(RejectReason::WrongTargetKind);
    s.hero(rad)
        .try_order(Order::Cheat {
            cheat: Cheat::ApplyModifier {
                target: Target::Unit(EntityId {
                    idx: 999,
                    generation: 3,
                }),
                spec: sample_spec(),
                ticks: 10,
            },
        })
        .expect_rejected(RejectReason::UnknownTarget);

    // 2. Targeted modifier lands ONLY on target unit, lifts after duration, replaces prior, ClearModifiers is idempotent.
    let dire_hp0 = s.view(dire).max_hp;
    let rad_hp0 = s.view(rad).max_hp;
    s.hero(rad).apply_modifier(
        dire,
        ModifierSpec {
            max_hp: 15_000,
            ..ModifierSpec::NOMINAL
        },
        secs(0.2),
    );
    assert!(s.view(dire).max_hp > dire_hp0);
    assert_eq!(
        s.view(rad).max_hp,
        rad_hp0,
        "modifier lands only on named unit"
    );
    s.advance(secs(0.25));
    assert_eq!(
        s.view(dire).max_hp,
        dire_hp0,
        "modifier lifts cleanly after duration"
    );

    // Flat attack speed bonus reaches attack-speed cap; replace & clear work cleanly.
    let base_as = s.view(rad).attack_speed;
    s.hero(rad).apply_modifier(
        Target::None,
        ModifierSpec {
            attack_speed: 600,
            ..ModifierSpec::NOMINAL
        },
        secs(5.0),
    );
    assert_eq!(s.view(rad).attack_speed - base_as, 600);
    s.hero(rad).apply_modifier(
        Target::None,
        ModifierSpec {
            max_hp: 12_000,
            ..ModifierSpec::NOMINAL
        },
        secs(5.0),
    );
    assert_eq!(
        s.view(rad).attack_speed,
        base_as,
        "second ApplyModifier replaces first"
    );
    s.hero(rad)
        .clear_modifiers(Target::None)
        .clear_modifiers(Target::None);
    assert_eq!(s.view(rad).max_hp, rad_hp0);

    // 3. Scaled mana cost is reflected in view, checked/spent on cast, and clears when hero dies (kept kit nominal, respawns clean!).
    let full_mana = ability_mana_cost(AbilityId::RAZE_NEAR, 1);
    s.hero(rad).apply_modifier(
        Target::None,
        ModifierSpec {
            mana_cost_rate: 5_000,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );
    assert_eq!(
        s.view(rad).ability(AbilityId::RAZE_NEAR).mana_cost,
        Some(full_mana / 2)
    );
    let m0 = s.view(rad).mana;
    s.hero(rad).cast(AbilityId::RAZE_NEAR).until_cast();
    assert!(
        (m0 - s.view(rad).mana - full_mana / 2).abs() <= 2,
        "cast spends halved mana cost"
    );

    // Kill hero -> kept kit projected with nominal mana cost; respawned hero is clean!
    s.hero(rad).suicide();
    let kit_mana = s
        .player(rad)
        .kit
        .as_ref()
        .expect("kept kit while dead")
        .abilities[0]
        .mana_cost;
    assert_eq!(
        kit_mana,
        Some(full_mana),
        "modifier fell with body, kept kit is nominal"
    );
    s.wait_for_respawn(rad, secs(2.0));
    assert_eq!(
        s.view(rad).ability(AbilityId::RAZE_NEAR).mana_cost,
        Some(full_mana),
        "respawned hero starts clean"
    );

    // 4. gold_income scales kill bounty & assist gold, leaves starting, passive & sell refunds untouched!
    let (mut s2, [killer, victim]) = TestServer::builder()
        .arena_defaults()
        .at_game_time(1)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item(ItemId::BUTTERFLY),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    let g_before_mod = s2.player(killer).gold();
    s2.hero(killer).apply_modifier(
        Target::None,
        ModifierSpec {
            gold_income: 15_000,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );
    assert_eq!(
        s2.player(killer).gold(),
        g_before_mod,
        "no gold arrives with modifier"
    );
    // Passive gold still ticks at +1 per interval regardless of 1.5x gold_income!
    let g_p0 = s2.player(killer).gold();
    s2.advance(secs(0.75));
    let passive_gain = s2.player(killer).gold() - g_p0;
    assert!(passive_gain <= 1, "passive gold unscaled: +{passive_gain}");
    // Sell refund is unscaled 50%.
    s2.hero(killer)
        .at(fountain_landing_aim(map_of(MapId(0)), Team::Radiant));
    s2.advance(secs(11.0)); // past sell grace
    let g_sell0 = s2.player(killer).gold();
    s2.hero(killer).sell(ItemId::BUTTERFLY);
    let bfly_cost = ITEMS[usize::from(ItemId::BUTTERFLY.0)].cost;
    let sell_delta = s2.player(killer).gold() - g_sell0;
    assert!(
        (sell_delta - bfly_cost * rules::SELL_PCT / 100).abs() <= 2,
        "sell refund unscaled: got {sell_delta}"
    );
    // Kill bounty + assist share ARE scaled 1.5x! (Move away from Radiant fountain so fountain doesn't steal the kill!)
    s2.hero(killer).at(ARENA_WEST);
    s2.hero(victim)
        .at(ARENA_WEST + Vec2::from_ints(150, 0))
        .set_pools(1, 0);
    let g_kill0 = s2.player(killer).gold();
    let k_nw = s2.player(killer).current_net_worth.expect("killer NW");
    let v_nw = s2.player(victim).current_net_worth.expect("victim NW");
    let composed = hero_bounty(1, 0, true);
    let loss = (v_nw / rules::DEATH_GOLD_LOSS_SHARE).min(s2.player(victim).gold());
    let fallen_nw = v_nw - loss;
    let kb = composed * 15_000 / 10_000;
    let ag = assist_gold(fallen_nw, 1, i64::from(k_nw + kb), i64::from(fallen_nw));
    let expected = kb + ag * 15_000 / 10_000;
    let mark = s2.checkpoint();
    s2.hero(killer).attack(victim).until_hit();
    s2.wait_for_death(victim, secs(2.0));
    let earned = s2.player(killer).gold() - g_kill0;
    assert!(
        (earned - expected).abs() <= 2,
        "kill bounty scaled 1.5x: earned={earned} expected={expected}"
    );
    assert!(
        s2.events_for(killer)
            .since(mark)
            .find(|ev| matches!(ev, EventKind::Died { bounty: Some(b), .. } if (*b - expected).abs() <= 2))
            .is_some()
    );
}

struct Reshape(fn(&mut WorldView));
impl Observer for Reshape {
    type Error = Infallible;
    fn prepare(&mut self, view: &mut WorldView) -> Result<(), Infallible> {
        (self.0)(view);
        Ok(())
    }
}

fn later(base: &WorldView, dt: u32) -> WorldView {
    let mut v = base.clone();
    v.tick += dt;
    v
}

fn fold_view(session: &mut ClientSession, view: WorldView) -> Result<(), SessionError> {
    let t = view.tick;
    session.ingest(ServerMsg::Snapshot { view }, &mut ())?;
    session.ingest(
        ServerMsg::Events {
            tick: t,
            events: Vec::new(),
        },
        &mut (),
    )?;
    Ok(())
}

#[test]
fn client_session_determinism_skipped_ticks_ledger_tp_events_attack_launch_and_hostile_validation()
{
    // 1. Live match stream: two sessions fold identically; skipped ticks preserve every death/damage;
    //    refused order rolls back ledger; standing walk survives Salve & Raze, replaced by
    //    MoveDirection, cleared by TP landing; Teleported(landed=true/false) emitted.
    let (mut s, [rad, _dire]) = TestServer::builder()
        .preset(RulePreset::SoloMid)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .item(ItemId::HEALING_SALVE)
                .learn(AbilityId::RAZE_NEAR, 1),
            SeatSpec::dire(HeroId::SHADOW_FIEND),
        ])
        .build();

    // Refused order rolls back ledger cleanly.
    let bogus = IssuedOrder::hero(Order::Attack {
        target: Target::Unit(EntityId {
            idx: 9_000,
            generation: 1,
        }),
    });
    s.hero(rad).try_order(bogus.order).expect_any_rejected();
    assert!(
        !s.session(rad).ledger().repeats(bogus),
        "refused order rolled back"
    );

    // Standing walk survives Salve & Raze, replaced by MoveDirection, cleared on TP land.
    let home = s.view(rad).pos;
    let goal = home + Vec2::from_ints(1_500, 1_500);
    let walk = Order::Move {
        target: Target::Pos(goal),
    };
    s.hero(rad).order(walk);
    s.advance(ms(150));
    assert_eq!(
        s.session(rad).ledger().standing(None).map(|(_, i)| i.order),
        Some(walk)
    );
    s.hero(rad)
        .set_pools(50, 100)
        .use_item_on(ItemId::HEALING_SALVE, rad)
        .until_cast();
    assert_eq!(
        s.session(rad).ledger().standing(None).map(|(_, i)| i.order),
        Some(walk)
    );
    s.hero(rad).cast(AbilityId::RAZE_NEAR).until_completed();
    assert_eq!(
        s.session(rad).ledger().standing(None).map(|(_, i)| i.order),
        Some(walk)
    );
    let dir_move = Order::MoveDirection {
        toward: home + Vec2::from_ints(0, 700),
    };
    s.hero(rad).order(dir_move);
    assert_eq!(
        s.session(rad).ledger().standing(None).map(|(_, i)| i.order),
        Some(dir_move)
    );
    assert!(!s.session(rad).ledger().repeats(IssuedOrder::hero(walk)));

    // TP scroll broken off emits Teleported { landed: false }; completed TP emits Teleported { landed: true } & clears ledger!
    let t1 = s.tower(rad, Team::Radiant, rules::LANE_MID, 1);
    s.hero(rad).refresh();
    let mark_tp = s.checkpoint();
    s.hero(rad).use_item_on(ItemId::TOWN_PORTAL_SCROLL, t1);
    s.advance(secs(0.4));
    s.hero(rad).stop();
    assert!(
        s.events_for(rad)
            .since(mark_tp)
            .find(|ev| matches!(
                ev,
                EventKind::Teleported {
                    slot: SlotId(0),
                    landed: false
                }
            ))
            .is_some(),
        "cancelled TP emits Teleported(landed=false)"
    );
    s.hero(rad)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh()
        .order(walk);
    let mark_tp2 = s.checkpoint();
    s.hero(rad).use_item_on(ItemId::TOWN_PORTAL_SCROLL, t1);
    s.wait_until(secs(6.0), "TP scroll lands", |srv| {
        srv.events_for(rad)
            .since(mark_tp2)
            .find(|ev| {
                matches!(
                    ev,
                    EventKind::Teleported {
                        slot: SlotId(0),
                        landed: true
                    }
                )
            })
            .is_some()
    });
    assert_eq!(
        s.session(rad).ledger().standing(None),
        None,
        "TP landing clears standing ledger"
    );

    // 2. Session equality, skipped-tick folding, attack-launch durability, and hostile snapshot validation.
    let statics = s.session(rad).statics().clone();
    let base_view = s.view_of(rad).as_view().clone();
    let make_session = || {
        let mut cs = ClientSession::seat(
            statics.clone(),
            SlotId(0),
            Some(HeroId::SHADOW_FIEND),
            SessionOptions {
                ack: AckPolicy::Never,
                ..SessionOptions::default()
            },
        )
        .expect("seat session");
        cs.ingest(
            ServerMsg::Snapshot {
                view: base_view.clone(),
            },
            &mut (),
        )
        .unwrap();
        cs.ingest(
            ServerMsg::Events {
                tick: base_view.tick,
                events: Vec::new(),
            },
            &mut (),
        )
        .unwrap();
        cs
    };

    // Attack launch bursts do not enter/evict recent_events, survive overflow across skipped ticks,
    // and replace prior target with concealed None target.
    for skipped in [false, true] {
        let mut cs = make_session();
        let attacker = cs.own_hero().unwrap().id;
        let v1 = later(&base_view, 1);
        let t1 = v1.tick;
        cs.ingest(ServerMsg::Snapshot { view: v1 }, &mut ())
            .unwrap();
        cs.ingest(
            ServerMsg::Events {
                tick: t1,
                events: vec![EventKind::AbilityCast {
                    caster: attacker,
                    ability: AbilityId::RAZE_NEAR,
                    point: None,
                    target: None,
                    facing: None,
                    level: None,
                    audience: None,
                }],
            },
            &mut (),
        )
        .unwrap();
        let before = cs.recent_events().clone();
        let mut v2 = later(cs.current().unwrap(), if skipped { 2 } else { 1 });
        let t2 = v2.tick;
        let launch_t = if skipped { t2 - 1 } else { t2 };
        let burst = vec![
            EventKind::AttackLaunched {
                attacker,
                target: None
            };
            bota_client_core::MAX_RECENT_EVENTS
        ];
        if skipped {
            v2.skipped_ticks = vec![SkippedTick {
                tick: launch_t,
                events: burst,
            }];
            fold_view(&mut cs, v2).unwrap();
        } else {
            cs.ingest(ServerMsg::Snapshot { view: v2 }, &mut ())
                .unwrap();
            cs.ingest(
                ServerMsg::Events {
                    tick: t2,
                    events: burst,
                },
                &mut (),
            )
            .unwrap();
        }
        assert_eq!(cs.recent_events(), &before);
        assert_eq!(
            cs.entity(attacker).unwrap().last_attack_launched,
            Some(bota_client_core::AttackLaunchObservation {
                tick: launch_t,
                target: None,
            })
        );
    }

    // Hostile snapshot checks: unsorted projectiles/loot/felled_trees/stock, effects > MAX, observer tamper!
    let eid = |idx| EntityId { idx, generation: 1 };
    let missile = |idx| ProjectileView {
        id: eid(idx),
        pos: Vec2::ZERO,
        facing: Angle::default(),
        team: Team::Radiant,
        source: None,
        target: None,
        inflictor: None,
        seen_by: None,
        model: None,
        disjointable: false,
        homing: false,
    };
    let loot = |idx| LootView {
        level: 1,
        id: eid(idx),
        pos: Vec2::ZERO,
        item: ItemId::HEALING_SALVE,
        charges: None,
        seen_by: None,
    };
    for ids in [[1, 2, 3], [1, 3, 2], [3, 2, 1], [1, 2, 2]] {
        let mut cs = make_session();
        let mut v = later(&base_view, 1);
        v.projectiles = ids.map(missile).to_vec();
        assert_eq!(fold_view(&mut cs, v).is_ok(), ids == [1, 2, 3]);
        let mut cs = make_session();
        let mut v = later(&base_view, 1);
        v.loot = ids.map(loot).to_vec();
        assert_eq!(fold_view(&mut cs, v).is_ok(), ids == [1, 2, 3]);
    }
    {
        let mut cs = make_session();
        let mut v = later(&base_view, 1);
        v.felled_trees = vec![3, 1];
        assert!(fold_view(&mut cs, v).is_err());

        let mut cs = make_session();
        let mut v = later(&base_view, 1);
        let shelf = |team| StockView {
            team,
            item: ItemId::HEALING_SALVE,
            left: 1,
            max: 1,
            restock_left: 0,
        };
        v.stock = vec![shelf(Team::Dire), shelf(Team::Radiant)];
        assert!(fold_view(&mut cs, v).is_err());
    }

    // Effects count limit: MAX_EFFECTS_PER_UNIT accepted, MAX + 1 refused with LimitExceeded.
    {
        let mut cs = make_session();
        let mut v = later(&base_view, 1);
        let eff = EffectView {
            effective_controls: 0,
            id: EffectId(0),
            ticks_left: None,
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: None,
        };
        v.units
            .iter_mut()
            .find(|u| u.kind == UnitKind::Hero)
            .unwrap()
            .effects = vec![eff; rules::MAX_EFFECTS_PER_UNIT];
        assert_eq!(fold_view(&mut cs, v.clone()), Ok(()));
        let mut v2 = later(&v, 1);
        v2.units
            .iter_mut()
            .find(|u| u.kind == UnitKind::Hero)
            .unwrap()
            .effects
            .push(eff);
        assert!(matches!(
            fold_view(&mut cs, v2),
            Err(SessionError::LimitExceeded { .. })
        ));
    }

    // Observer tampering on validated snapshot returns SessionError, never panics.
    let edits: [fn(&mut WorldView); 3] = [
        |v| v.units.reverse(),
        |v| v.tick = 0,
        |v| {
            v.aggro.push(AggroView {
                unit: EntityId {
                    idx: 99_999,
                    generation: 1,
                },
                target: Some(EntityId {
                    idx: 99_998,
                    generation: 1,
                }),
                swing: None,
                returning: false,
                held_for: None,
                draw_wait: None,
                engaged: false,
                aggressive: false,
                chasing: false,
            });
        },
    ];
    for edit in edits {
        let mut cs = make_session();
        let res = cs.ingest(
            ServerMsg::Snapshot {
                view: later(&base_view, 1),
            },
            &mut Reshape(edit),
        );
        assert!(matches!(res, Err(IngestError::Session(_))));
    }

    // Untagged extra own-hero copy (missing ILLUSION effect) rejected with AmbiguousOwnHero,
    // while genuine Manta illusions fold cleanly.
    s.hero(rad)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA)
        .until_cast();
    s.wait_until(secs(1.0), "Manta illusions spawn", |srv| {
        !srv.find_units(rad, |u| u.is_illusion).is_empty()
    });
    let mut bad = s.view_of(rad).as_view().clone();
    bad.units
        .iter_mut()
        .find(|u| u.is_illusion)
        .unwrap()
        .effects
        .retain(|e| e.id != EffectId::ILLUSION);
    let mut cs = ClientSession::seat(
        statics.clone(),
        SlotId(0),
        Some(HeroId::SHADOW_FIEND),
        SessionOptions {
            ack: AckPolicy::Never,
            ..SessionOptions::default()
        },
    )
    .unwrap();
    assert!(matches!(
        cs.ingest_snapshot(bad, &mut ()),
        Err(IngestError::Session(SessionError::AmbiguousOwnHero { .. }))
    ));

    // Lair snapshot validation (bad falls/time, out-of-range lair, future fell_at, private audience, unsorted).
    let (sl, [lrad]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.objectives = bota_proto::ObjectiveSet::of(bota_proto::ObjectiveKind::Roshan))
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
        .build();
    let lstat = sl.session(lrad).statics().clone();
    let lview = sl.view_of(lrad).as_view().clone();
    type ViewEdit = fn(&mut WorldView);
    let lair_cases: [(ViewEdit, SessionError); 5] = [
        (
            |v| v.lairs[0].falls = 1,
            SessionError::Stream("lair fall count and time disagree"),
        ),
        (|v| v.lairs[0].lair = 255, SessionError::LairOutOfRange(255)),
        (
            |v| v.lairs[0].fell_at = Some(v.game_tick() + 1),
            SessionError::LairTimeOutOfRange(0),
        ),
        (
            |v| v.lairs[0].alive_known_by.dire = true,
            SessionError::LairAudience(0),
        ),
        (
            |v| v.lairs.push(v.lairs[0]),
            SessionError::Stream("lair records are not strictly sorted by map index"),
        ),
    ];
    for (edit, want) in lair_cases {
        let mut cs = ClientSession::seat(
            lstat.clone(),
            SlotId(0),
            Some(HeroId::SHADOW_FIEND),
            SessionOptions::default(),
        )
        .unwrap();
        let mut v = lview.clone();
        edit(&mut v);
        assert!(
            matches!(cs.ingest_snapshot(v, &mut ()), Err(IngestError::Session(ref e)) if *e == want)
        );
        let mut cs2 = ClientSession::seat(
            lstat.clone(),
            SlotId(0),
            Some(HeroId::SHADOW_FIEND),
            SessionOptions::default(),
        )
        .unwrap();
        assert!(matches!(
            cs2.ingest_snapshot(lview.clone(), &mut Reshape(edit)),
            Err(IngestError::Session(ref e)) if *e == want
        ));
    }
}

/// S09-43: `Inbox::fold_previous_into` does not fold events across a spectator `ViewAs` viewer switch.
#[test]
fn client_inbox_does_not_fold_events_across_spectator_viewer_switch() {
    use bota_client_core::ClientSession;
    use bota_client_core::Inbox;
    use bota_client_core::Observer;
    use bota_client_core::SessionOptions;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::ServerMsg;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;

    struct Idle;
    impl Observer for Idle {
        type Error = std::convert::Infallible;
    }

    let (s, [axe, lion]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    let mut session =
        ClientSession::spectator(s.session(axe).statics().clone(), SessionOptions::default());

    let mut inbox = Inbox::default();
    let base_rad = (*s.view_of(axe)).clone();
    let base_dire = (*s.view_of(lion)).clone();
    let rad_hero = s.view(axe).id;

    // Push 34 Radiant Snapshot+Events pairs (>= FOLD_FROM = 64 messages), with a Radiant-only
    // LevelUp event on step 34 right before switching ViewAs to Dire.
    for step in 1u32..=34 {
        let mut rad = base_rad.clone();
        rad.tick = base_rad.tick + step;
        rad.viewer = Some(Team::Radiant);
        inbox
            .push(ServerMsg::Snapshot { view: rad.clone() })
            .expect("push radiant snapshot");
        let events = if step == 34 {
            vec![EventKind::LevelUp {
                unit: rad_hero,
                level: 2,
            }]
        } else {
            Vec::new()
        };
        inbox
            .push(ServerMsg::Events {
                tick: rad.tick,
                events,
            })
            .expect("push radiant events");
    }

    let mut dire = base_dire;
    dire.tick = base_rad.tick + 35;
    dire.viewer = Some(Team::Dire);
    inbox
        .push(ServerMsg::Snapshot { view: dire })
        .expect("push dire snapshot");
    inbox
        .push(ServerMsg::Events {
            tick: base_rad.tick + 35,
            events: Vec::new(),
        })
        .expect("push dire events");

    let mut obs = Idle;
    for msg in inbox.take_all() {
        session
            .ingest(msg, &mut obs)
            .expect("inbox messages ingest");
    }
    assert!(
        !session.recent_events().iter().any(|ev| {
            matches!(ev.kind, EventKind::LevelUp { unit, level: 2 } if unit == rad_hero)
        }),
        "Inbox must not fold Radiant-only events across a ViewAs switch into Dire's skipped_ticks"
    );
}

#[test]
fn client_ui_chat_dead_flag_and_passive_slot_press() {
    use bota_client_core::ui::Intent;
    use bota_client_core::ui::Slot;
    use bota_proto::AbilityId as Ab;
    use bota_proto::Audience;
    use bota_proto::Body;
    use bota_proto::ClientMsg;
    use bota_proto::Heard;
    use bota_proto::HeroId;
    use bota_proto::Line;
    use bota_proto::ServerMsg;
    use bota_proto::SlotId;
    use bota_proto::Speaker;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 25: dead flag matches respawn_left, not unit visibility.
    let (mut s, [rad, _dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(arena_east(4000)),
        ])
        .build();
    s.hero(rad).suicide();
    s.advance(ms(150));
    let snap = s.view_of(rad).as_view().clone();
    assert!(snap.players[0].respawn_left > 0 && snap.players[0].unit.is_some());
    assert!(snap.players[1].respawn_left == 0 && snap.players[1].unit.is_none());

    let (mut app, _) = s.ui_app(rad);
    app.handle(ServerMsg::Heard(Heard {
        tick: Some(snap.tick),
        from: Speaker::Seat(SlotId(0)),
        line: Line {
            to: Audience::Team,
            body: Body::Text("dead ally".to_string()),
        },
    }));
    app.handle(ServerMsg::Heard(Heard {
        tick: Some(snap.tick),
        from: Speaker::Seat(SlotId(1)),
        line: Line {
            to: Audience::All,
            body: Body::Text("alive fogged enemy".to_string()),
        },
    }));
    let lines: Vec<_> = app.chat.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].dead, "dead teammate marked dead=true");
    assert!(!lines[1].dead, "alive fogged enemy marked dead=false");

    // 26: pressing passive Great Cleave does not emit Cast or clear Storm Hammer aim.
    let (s2, [sven, _axe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA)
                .level(2)
                .learn(Ab::STORM_BOLT, 1)
                .learn(Ab::GREAT_CLEAVE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(300)),
        ])
        .build();
    let storm_slot = s2.view(sven).ability_slot(Ab::STORM_BOLT).0;
    let cleave_slot = s2.view(sven).ability_slot(Ab::GREAT_CLEAVE).0;
    assert!(s2.view(sven).ability(Ab::GREAT_CLEAVE).passive);
    let (mut app2, sent) = s2.ui_app(sven);
    app2.act(Intent::Press {
        slot: Slot::Ability(storm_slot),
        ctrl: false,
    });
    assert_eq!(app2.aiming, Some(Slot::Ability(storm_slot)));
    sent.borrow_mut().clear();
    app2.act(Intent::Press {
        slot: Slot::Ability(cleave_slot),
        ctrl: false,
    });
    assert!(
        !sent
            .borrow()
            .iter()
            .any(|m| matches!(m, ClientMsg::Order { .. })),
        "pressing passive slot emits no Order"
    );
    assert_eq!(app2.aiming, Some(Slot::Ability(storm_slot)));
}

//! Hero Demo mode, shared created-hero control, easybuy/every-shop-in-range, removal cleanup,
//! and Demo Panel command E2E tests (verified against Dota 2 7.42a).

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::admission::Verdict;
use dotaoss_core::{
    DEMO_ID, DOTA_ID, NeutralKind, attackable_from, fountain_landing_aim, hero_starts, map_of,
    rules,
};
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, Cheat, CreepTier, DamageKind, DemoUnit, EffectId as Ef, Fixed,
    HeroId, ItemId, Order, RejectReason, RulePreset, RuneKind, ServerMsg, StatusFlags, TalentSlot,
    Target, Team, UnitKind, Vec2, WorkshopCastabilityView,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, SeatedBuilder, TestServer};

fn offset(p: Vec2, dx: i32, dy: i32) -> Vec2 {
    p + Vec2::from_ints(dx, dy)
}

fn hero_demo<const N: usize>(seats: [Seat; N]) -> SeatedBuilder<N> {
    TestServer::builder()
        .map(DEMO_ID)
        .preset(RulePreset::HeroDemo)
        .seats(seats)
}

fn mv_pos(pos: Vec2) -> Order {
    Order::Move {
        target: dotaoss_proto::NavTarget::Pos(pos),
    }
}

#[test]
fn hero_demo_layout_waves_roshan_pit_four_second_respawn_and_never_ends() {
    let map = map_of(DEMO_ID);
    let (mut s, [hero]) = hero_demo([Seat::rad(HeroId::SHADOW_FIEND)])
        .immortal_structures(false)
        .with_spectator()
        .with_replay_parity()
        .build();

    // 1. Starts near demo start; Roshan attackable only from inside pit.
    assert!(
        s.view(hero)
            .pos
            .within(hero_starts(map, Team::Radiant)[0].at, rules::units(200))
    );
    let rpos = s
        .full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .unwrap()
        .pos;
    assert!(!attackable_from(
        map,
        UnitKind::Roshan,
        rules::DEMO_LANE_CORNERS[1]
    ));
    assert!(attackable_from(map, UnitKind::Roshan, offset(rpos, 50, 0)));

    // 2. With the panel's Spawn Creeps on, waves march at once and spawn every 30s.
    s.demo_creeps(true);
    s.wait_for_wave(hero, Team::Radiant, 2.s());
    let wave1_cnt = s.lane_creeps(hero, Team::Radiant).len();
    assert!(wave1_cnt >= 4);
    s.advance(30.5.s());
    assert!(
        s.lane_creeps(hero, Team::Radiant).len() > wave1_cnt
            || s.lane_creeps(hero, Team::Dire).len() >= 4
    );

    // 3. Respawns 4s later at L1 & L30, and so does a created enemy hero. Where they rise is
    // `hero_demo_heroes_rise_at_their_sides_start`.
    let spot = rules::DEMO_LANE_CORNERS[1];
    for lvl in [1u8, 30] {
        s.hero(hero).level(lvl).at(spot).suicide();
        assert!(!s.is_alive(hero));
        s.advance(3.5.s());
        assert!(!s.is_alive(hero));
        s.wait_for_respawn(hero, 1.s());
    }
    let bot = s.spawn_created_hero(hero, HeroId::PUDGE, true, offset(spot, 120, 0));
    s.unit(bot).suicide();
    s.advance(3.5.s());
    assert!(s.try_unit_view(bot).is_none());
    s.wait_until(1.5.s(), "created hero respawns", |s| {
        s.try_unit_view(bot).is_some()
    });

    // 4. Nothing ends Hero Demo.
    let dire_t1 = s.tower(hero, Team::Dire, rules::LANE_MID, 1);
    s.hero(hero).destroy(dire_t1).suicide();
    s.wait_for_respawn(hero, 5.s());
    assert!(!s.is_match_over());

    // 5. Sandbox (Default preset on DEMO_ID) respawns at fountain after normal wait.
    let (mut sb, [sh]) = TestServer::builder()
        .map(DEMO_ID)
        .preset(RulePreset::Default)
        .no_creeps()
        .seats([Seat::rad(HeroId::SHADOW_FIEND).at(spot)])
        .build();
    sb.hero(sh).suicide();
    sb.advance(5.s());
    assert!(!sb.is_alive(sh));
    sb.wait_for_respawn(sh, 15.s());
    assert!(
        sb.view(sh)
            .pos
            .within(fountain_landing_aim(map, Team::Radiant), rules::units(400))
    );
}

#[test]
fn hero_demo_free_everywhere_shops_on_demo_and_dota_maps() {
    for (map_id, pos, check_free) in [
        (DEMO_ID, rules::DEMO_LANE_CORNERS[1], true),
        (DOTA_ID, ARENA_WEST, false),
    ] {
        let (mut s, [h]) = TestServer::builder()
            .map(map_id)
            .preset(RulePreset::HeroDemo)
            .seats([Seat::rad(HeroId::SHADOW_FIEND).at(pos)])
            .build();
        let g0 = s.player(h).gold();
        assert_eq!(
            s.assert_exact_parity(
                h,
                None,
                Order::Buy {
                    item: ItemId::DEMON_EDGE
                },
                dotaoss_proto::QueueMode::Now
            ),
            Verdict::Legal
        );
        s.hero(h).buy(ItemId::DEMON_EDGE).buy(ItemId::BOOTS);
        if check_free {
            assert_eq!(s.player(h).gold(), g0);
        }
        assert!(s.view(h).has_item(ItemId::DEMON_EDGE) && s.view(h).has_item(ItemId::BOOTS));
        assert!(s.player(h).stash().unwrap().iter().all(Option::is_none));
    }
}

#[test]
fn standard_map_away_from_shop_stashes_home_and_rejects_secret() {
    let (mut s, [h]) = TestServer::builder()
        .no_creeps()
        .seats([Seat::rad(HeroId::SHADOW_FIEND).at(ARENA_WEST).gold(5000)])
        .build();
    s.hero(h).buy(ItemId::BOOTS);
    assert!(!s.view(h).has_item(ItemId::BOOTS));
    assert!(
        s.player(h)
            .stash()
            .unwrap()
            .iter()
            .flatten()
            .any(|i| i.id == ItemId::BOOTS)
    );
    s.hero(h)
        .try_order(Order::Buy {
            item: ItemId::DEMON_EDGE,
        })
        .expect_any_rejected();
}

#[test]
fn hero_demo_created_hero_shared_control_unlearn_and_removal_cleanup() {
    let spot = rules::DEMO_LANE_CORNERS[1];
    let (mut s, [p1, p2]) = hero_demo([
        Seat::rad(HeroId::SHADOW_FIEND).at(offset(spot, -180, 0)),
        Seat::dire(HeroId::AXE).at(fountain_landing_aim(map_of(DEMO_ID), Team::Dire)),
    ])
    .with_fog()
    .build();
    assert!(s.view_of(p1).cheats.is_some() && !s.can_see(p1, p2));

    // Created enemy hero is shared & fully inspectable; orders don't touch giver's gold.
    s.all_vision(true);
    let pudge = s.spawn_created_hero(p1, HeroId::PUDGE, true, spot);
    let pudge_slot = s.unit_view(pudge).owner.expect("created hero seat slot");
    assert!(s.can_see(p1, pudge));
    assert!(
        s.view_of(p1)
            .player(pudge_slot)
            .unwrap()
            .as_view()
            .gold()
            .is_some()
    );
    assert!(s.view_of(p1).talents.iter().any(|t| t.slot == pudge_slot));

    let (unrel0, gold0) = (s.player(p1).unreliable_gold(), s.player(p1).gold());
    s.unit(pudge)
        .buy(ItemId::BOOTS)
        .level(10)
        .learn(Ab::ROT, 1)
        .talent(TalentSlot::of::<0>())
        .level_attribute();
    assert_eq!(s.player(p1).unreliable_gold(), unrel0);
    assert!((gold0..=gold0 + 2).contains(&s.player(p1).gold()));
    assert!(s.unit_view(pudge).has_item(ItemId::BOOTS));

    // Dead created hero: body cheats refuse HeroDead, respawn works.
    // (`SeatOrder::Buyback` has no unit selector, so targeting a created hero is unrepresentable.)
    let pudge_id = pudge.id();
    s.unit(pudge).suicide();
    assert_eq!(
        s.server_cheat_admission(p1, Some(pudge_id), Cheat::Teleport { at: spot }),
        Err(RejectReason::HeroDead)
    );
    let resp_ord = IssuedOrder::cheat_on(Some(pudge_id), Cheat::Respawn);
    s.step_seat_orders_raw(&[(p1, resp_ord)]);
    s.wait_until(0.5.s(), "created Pudge respawns", |s| {
        s.try_unit_view(pudge).is_some()
    });
    s.unit(pudge).at(spot);

    // SeatOrder::Glyph spends giver's (Radiant's) Glyph only.
    s.hero(p1).refresh();
    s.hero(p1).seat_order(dotaoss_proto::SeatOrder::Glyph);
    assert!(s.glyph_state(p1, Team::Radiant).unwrap().active);
    assert!(!s.glyph_state(p2, Team::Dire).unwrap().active);

    // UnlearnAbilities stops active Rot; RemoveHero ends Dismember channel & invalidates handle.
    s.unit(pudge)
        .level(6)
        .max_abilities()
        .refresh()
        .cast(Ab::ROT)
        .until_effect(pudge, Ef::ROT);
    s.unit(pudge).unlearn_abilities();
    s.wait_effect_end(pudge, Ef::ROT);

    let victim = s.spawn_created_hero(p1, HeroId::AXE, false, offset(spot, 120, 0));
    s.unit(pudge)
        .learn(Ab::DISMEMBER, 1)
        .refresh()
        .cast_on(Ab::DISMEMBER, victim)
        .until_cast();
    s.expect_status(victim, StatusFlags::STUNNED);
    let old_id = pudge.id();
    s.unit(pudge).remove_hero();
    s.wait_until(0.5.s(), "removed channeler clears Dismember stun", |s| {
        s.try_unit_view(pudge).is_none() && !s.unit_view(victim).is_stunned()
    });
    s.hero(p1)
        .try_order(Order::Move {
            target: dotaoss_proto::NavTarget::None,
        })
        .expect_accepted();
    assert!(
        s.server_admission(
            p1,
            Some(old_id),
            mv_pos(spot),
            dotaoss_proto::QueueMode::Now
        )
        .is_err()
    );
    s.hero(p1)
        .try_cheat(Cheat::RemoveHero)
        .expect_any_rejected();

    // Removing a created hero deletes its ground loot, preserves items transferred to another hero.
    let dropper = s.spawn_created_hero(p1, HeroId::LINA, false, spot);
    s.unit(dropper)
        .items(&[ItemId::CLARITY, ItemId::MANGO])
        .drop_item(ItemId::CLARITY, Target::None)
        .put_item(ItemId::MANGO, p1);
    s.wait_until(1.s(), "clarity dropped and mango handed to p1", |s| {
        !s.view_of(p1).loot.is_empty() && s.view(p1).has_item(ItemId::MANGO)
    });
    s.unit(dropper).remove_hero();
    assert!(s.view_of(p1).loot.is_empty() && s.view(p1).has_item(ItemId::MANGO));
}

#[test]
fn hero_demo_permissions_refresh_toggle_upgrades_and_non_cheat_hiding() {
    let spot = rules::DEMO_LANE_CORNERS[1];
    let (mut s, [p1, p2]) = hero_demo([
        Seat::rad(HeroId::SHADOW_FIEND)
            .at(offset(spot, -180, 0))
            .item(ItemId::MANTA),
        Seat::dire(HeroId::AXE).at(spot),
    ])
    .all_vision(true)
    .build();

    // Hero-scoped cheats aimed at an illusion refuse NotAHero and never hit giver.
    let illu = s.spawn_manta_illusions(p1)[0];
    let lvl0 = s.player(p1).level;
    s.unit(illu)
        .try_cheat(Cheat::Levels { count: 5 })
        .expect_rejected(RejectReason::NotAHero);
    assert_eq!(s.player(p1).level, lvl0);

    // Real player p1 cannot control, buy, learn, or cheat real player p2.
    let p2_id = s.entity_of(p1, p2).expect("p1 sees p2");
    let (s0, cl) = (AbilitySlot::of::<0>(), ItemId::CLARITY);
    for ord in [
        mv_pos(spot),
        Order::Buy { item: cl },
        Order::Learn { slot: s0 },
    ] {
        assert!(
            s.server_admission(p1, Some(p2_id), ord, dotaoss_proto::QueueMode::Now)
                .is_err()
        );
    }
    assert!(
        s.server_cheat_admission(p1, Some(p2_id), Cheat::Levels { count: 1 })
            .is_err()
    );

    // Selective RefreshHero (cooldowns vs vitals), Shard/Scepter toggles, MaxAbilities.
    s.hero(p1).level(30).max_abilities();
    assert_eq!(s.view(p1).ability(Ab::RAZE_NEAR).learnable(), Some(false));
    s.hero(p1)
        .set_pools(20, 50)
        .cast(Ab::RAZE_NEAR)
        .until_cast();
    let hp_low = s.view(p1).hp;
    s.hero(p1).refresh_hero(true, false);
    assert!(s.view(p1).ability_ready(Ab::RAZE_NEAR));
    // Only the tick the refresh takes passes: under one health of regeneration.
    assert!(s.view(p1).hp < s.view(p1).max_hp && (hp_low..=hp_low + 1).contains(&s.view(p1).hp));
    s.hero(p1).refresh_hero(false, true);
    assert_eq!(s.view(p1).hp, s.view(p1).max_hp);
    s.hero(p1).shard().scepter();
    assert!(s.player(p1).has_shard() && s.player(p1).has_scepter_blessing());
    s.hero(p1).shard().scepter();
    assert!(!s.player(p1).has_shard() && !s.player(p1).has_scepter_blessing());

    // Non-cheat match hides WorldView.cheats.
    let (plain, [ph]) = TestServer::builder()
        .map(DEMO_ID)
        .cheats(false)
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();
    assert_eq!(plain.view_of(ph).cheats, None);
}

#[test]
fn hero_demo_panel_towers_swap_dummy_change_hero_creeps_runes_neutrals_and_meepo_clones() {
    let spot = rules::DEMO_LANE_CORNERS[1];
    let (mut s, [hero]) = hero_demo([Seat::rad(HeroId::SHADOW_FIEND).at(spot)])
        .immortal_structures(false)
        .build();

    // 1. DemoTowers: toggle off hides & disarms own tower, toggle on restores & respawns destroyed towers.
    let rad_t1 = s.tower(hero, Team::Radiant, rules::LANE_MID, 1);
    let dire_t1 = s.tower(hero, Team::Dire, rules::LANE_MID, 1);
    assert!(s.unit_view(rad_t1).has_world_body() && s.unit_view(dire_t1).has_world_body());
    s.demo_towers(false);
    assert!(!s.view_of(hero).cheats.unwrap().towers);
    assert!(
        !s.view_of(hero)
            .units
            .iter()
            .any(|u| u.kind == UnitKind::Tower && u.has_world_body())
    );
    s.expect_no_status(rad_t1, StatusFlags::OUT_OF_GAME);
    s.expect_status(rad_t1, StatusFlags::DISARMED);
    assert_eq!(s.unit_view(rad_t1).vision_radius(), Some(Fixed::ZERO));
    s.demo_towers(true);
    assert!(s.unit_view(rad_t1).has_world_body() && s.unit_view(dire_t1).has_world_body());
    s.hero(hero).destroy(dire_t1);
    assert!(s.try_tower(hero, Team::Dire, rules::LANE_MID, 1).is_none());
    s.demo_towers(true);
    assert!(s.try_tower(hero, Team::Dire, rules::LANE_MID, 1).is_some());

    // 2. DemoDummy: 5620 HP, 0 armor, 50% HP floor.
    let dummy = s.spawn_demo_dummy(hero);
    let dv_max_hp = s.unit_view(dummy).max_hp;
    assert_eq!(
        (s.unit_view(dummy).kind, dv_max_hp, s.unit_view(dummy).armor),
        (UnitKind::TargetDummy, 5620, Fixed::ZERO)
    );
    for _ in 0..5 {
        s.hero(hero).damage_on(dummy, 1000, DamageKind::Pure);
    }
    assert!(s.unit_view(dummy).hp >= dv_max_hp / 2);
    s.unit(dummy).remove_hero();

    // 3. DemoCreeps + DemoSpawnUnit (lane creep & neutral creep with abilities).
    s.demo_creeps(false);
    assert!(s.lane_creeps(hero, Team::Radiant).is_empty());
    s.hero(hero).demo_spawn_unit(DemoUnit::LaneCreep {
        kind: dotaoss_proto::LaneCreepKind::MELEE,
        tier: CreepTier::Normal,
    });
    let shared_creep = s.require_unit(hero, |u| u.kind == UnitKind::CreepMelee);
    s.demo_creeps(true);
    assert!(s.lane_creeps(hero, Team::Radiant).len() >= 4);
    s.demo_creeps(false);
    assert!(s.try_unit_view(shared_creep).is_some());
    s.unit(shared_creep).remove_hero();

    s.hero(hero).demo_spawn_unit(DemoUnit::Neutral {
        id: NeutralKind::CentaurKhan.id(),
    });
    let centaur = s.require_unit(hero, |u| {
        u.neutral_creep == Some(NeutralKind::CentaurKhan.id())
    });
    assert!(!s.unit_view(centaur).abilities.is_empty());
    s.unit(centaur).remove_hero();

    // 4. DemoRune separates duplicate runes.
    s.hero(hero)
        .demo_rune(RuneKind::AmplifyDamage)
        .demo_rune(RuneKind::AmplifyDamage);
    let runes: Vec<_> = s
        .view_of(hero)
        .runes
        .iter()
        .copied()
        .filter(|r| r.kind == RuneKind::AmplifyDamage)
        .collect();
    assert_eq!(runes.len(), 2);
    assert_ne!(runes[0].pos, runes[1].pos);

    // 5. DemoChangeHero & DemoSwapTeam.
    s.hero(hero).demo_change_hero(HeroId::PUDGE);
    assert_eq!(s.view(hero).hero, Some(HeroId::PUDGE));
    assert!(s.view(hero).try_ability(Ab::MEAT_HOOK).is_some());
    let team0 = s.view(hero).team;
    s.hero(hero).demo_swap_team();
    assert_eq!(s.view(hero).team, team0.enemy());
    s.hero(hero).demo_swap_team();

    // 6. Allied created Meepo's clones are ALL controllable by the player.
    let meepo = s.spawn_created_hero(hero, HeroId::MEEPO, false, spot);
    s.unit(meepo).level(6).learn(Ab::DIVIDED_WE_STAND, 1);
    s.wait_until(1.s(), "Meepo clone spawns", |s| {
        s.find_units(hero, |u| u.hero == Some(HeroId::MEEPO)).len() >= 2
    });
    for clone in s.find_units(hero, |u| u.hero == Some(HeroId::MEEPO)) {
        assert!(
            s.server_admission(
                hero,
                Some(clone.id()),
                mv_pos(spot),
                dotaoss_proto::QueueMode::Now
            )
            .is_ok()
        );
    }
}

/// A Hero Demo button as the addon's scripts word it: the event, and what its handler calls,
/// passes and names (`events.lua`, 7.42a).
fn addon<'a>(
    event: &'a str,
    calls: &'a [String],
    strings: &'a [String],
    constants: &'a [String],
    argument: Option<&'a str>,
) -> dotaoss_client_sdk::hero_demo::AddonEffect<'a> {
    dotaoss_client_sdk::hero_demo::AddonEffect {
        event,
        calls,
        strings,
        constants,
        other_team: None,
        argument,
    }
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| (*word).to_owned()).collect()
}

#[test]
fn hero_demo_addon_buttons_in_the_addons_own_words_drive_the_demo_rules() {
    use dotaoss_client_sdk::hero_demo::{
        DemoState, HostCommand, hero_demo_acts_on_entity, hero_demo_cheats, hero_demo_host_command,
        hero_demo_switch,
    };
    let spot = rules::DEMO_LANE_CORNERS[1];
    let (mut s, [hero]) = hero_demo([Seat::rad(HeroId::SHADOW_FIEND).at(spot)])
        .immortal_structures(false)
        .build();
    let state = |s: &TestServer| DemoState {
        cheats: s.view_of(hero).cheats.expect("a demo reports its switches"),
        night: false,
        invulnerable: false,
        hero_at: spot,
    };
    let none: Vec<String> = Vec::new();

    // OnSpawnRuneHastePressed: SpawnRuneInFrontOfUnit( hPlayerHero, DOTA_RUNE_HASTE ).
    let (calls, constants) = (
        words(&["GetSelectedHeroEntity", "SpawnRuneInFrontOfUnit"]),
        words(&["DOTA_RUNE_HASTE"]),
    );
    let rune = addon("SpawnRuneHastePressed", &calls, &none, &constants, None);
    assert_eq!(
        hero_demo_cheats(&rune, &state(&s)),
        [Cheat::DemoRune {
            kind: RuneKind::Haste
        }]
    );
    s.hero(hero).cheat(Cheat::DemoRune {
        kind: RuneKind::Haste,
    });
    assert!(
        s.view_of(hero)
            .runes
            .iter()
            .any(|r| r.kind == RuneKind::Haste)
    );

    // OnTowersEnabledButtonPressed: a switch of `dota_hero_demo_towers_enabled`, shown as the
    // match reports it and flipped from there.
    let (calls, strings) = (
        words(&["GetInt", "SetInt", "SetTowersEnabled"]),
        words(&["dota_hero_demo_towers_enabled"]),
    );
    let towers = addon("TowersEnabledButtonPressed", &calls, &strings, &none, None);
    assert_eq!(hero_demo_switch(&towers, &state(&s)), Some(true));
    for cheat in hero_demo_cheats(&towers, &state(&s)) {
        s.hero(hero).cheat(cheat);
    }
    assert_eq!(hero_demo_switch(&towers, &state(&s)), Some(false));

    // OnAllVisionButtonPressed: Convars:SetBool( "dota_all_vision", not bAllVision ).
    let (calls, strings) = (words(&["GetBool", "SetBool"]), words(&["dota_all_vision"]));
    let vision = addon("AllVisionButtonPressed", &calls, &strings, &none, None);
    let before = hero_demo_switch(&vision, &state(&s)).expect("a switch the match reports");
    for cheat in hero_demo_cheats(&vision, &state(&s)) {
        s.hero(hero).cheat(cheat);
    }
    assert_eq!(hero_demo_switch(&vision, &state(&s)), Some(!before));

    // OnSpawnUnitButtonPressed: CreateUnitByName( the unit the button sends ).
    let calls = words(&["CreateUnitByName", "FindClearSpaceForUnit", "Hold"]);
    for (name, unit) in [
        (
            "npc_dota_creep_goodguys_melee_upgraded",
            DemoUnit::LaneCreep {
                kind: dotaoss_proto::LaneCreepKind::MELEE,
                tier: CreepTier::Super,
            },
        ),
        (
            "npc_dota_neutral_centaur_khan",
            DemoUnit::Neutral {
                id: NeutralKind::CentaurKhan.id(),
            },
        ),
    ] {
        let spawn = addon("SpawnUnitButtonPressed", &calls, &none, &none, Some(name));
        assert_eq!(
            hero_demo_cheats(&spawn, &state(&s)),
            [Cheat::DemoSpawnUnit { unit }]
        );
    }
    let khan = addon(
        "SpawnUnitButtonPressed",
        &calls,
        &none,
        &none,
        Some("npc_dota_neutral_centaur_khan"),
    );
    for cheat in hero_demo_cheats(&khan, &state(&s)) {
        s.hero(hero).cheat(cheat);
    }
    let _khan = s.require_unit(hero, |u| {
        u.neutral_creep == Some(NeutralKind::CentaurKhan.id())
    });

    // OnSpawnSingleCreepWaveButtonPressed: SendToServerConsole( "dota_spawn_creeps" ), the
    // game's own command, which spawns a wave now.
    let (calls, strings) = (
        words(&["SendToServerConsole"]),
        words(&["dota_spawn_creeps"]),
    );
    let wave = addon(
        "SpawnSingleCreepWaveButtonPressed",
        &calls,
        &strings,
        &none,
        None,
    );
    assert_eq!(hero_demo_cheats(&wave, &state(&s)), [Cheat::SpawnCreeps]);
    s.demo_creeps(false);
    assert!(s.lane_creeps(hero, Team::Radiant).is_empty());
    for cheat in hero_demo_cheats(&wave, &state(&s)) {
        s.hero(hero).cheat(cheat);
    }
    assert!(!s.lane_creeps(hero, Team::Radiant).is_empty());

    // A handler's console line stands only for the demo panel's own rules, never any cheat.
    let calls = words(&["SendToServerConsole"]);
    let level = words(&["dota_dev hero_level 1"]);
    let level_up = addon("LevelUpButtonPressed", &calls, &level, &none, None);
    assert_eq!(
        hero_demo_cheats(&level_up, &state(&s)),
        [Cheat::Levels { count: 1 }]
    );
    let gold = words(&[
        "dota_dev player_givegold 99999",
        "dota_create_item item_rapier",
    ]);
    let foreign = addon("Unknown", &calls, &gold, &none, None);
    assert_eq!(hero_demo_cheats(&foreign, &state(&s)), []);
    // OnMaxLevelUpHero levels the hero to the game's highest level and learns every ability.
    let calls = words(&["EntIndexToHScript", "HeroLevelUp", "UpgradeAbility"]);
    let max = addon("MaxLevelUpHero", &calls, &none, &none, Some("0"));
    assert_eq!(
        hero_demo_cheats(&max, &state(&s)),
        [
            Cheat::Levels {
                count: rules::HERO_MAX_LEVEL
            },
            Cheat::MaxAbilities
        ]
    );

    // dota_enable_xp_gain toggles the demo XP freeze rule.
    let xp_calls = words(&["SendToServerConsole", "SetBool"]);
    let xp_strings = words(&["dota_enable_xp_gain"]);
    let xp_toggle = addon("Unknown", &xp_calls, &xp_strings, &none, None);
    assert_eq!(
        hero_demo_cheats(&xp_toggle, &state(&s)),
        [Cheat::DemoXp { on: false }]
    );

    // Settings and commands the demo rules have nothing for answer nothing.
    for strings in [
        words(&["host_timescale 1", "host_timescale_inc"]),
        words(&["dota_save_scenario demo_mode"]),
    ] {
        let calls = words(&["SendToServerConsole", "SetBool"]);
        let unknown = addon("Unknown", &calls, &strings, &none, None);
        assert_eq!(hero_demo_cheats(&unknown, &state(&s)), []);
        assert_eq!(hero_demo_switch(&unknown, &state(&s)), None);
    }
    let (calls, strings) = (
        words(&["AddItemByName", "GetSelectedHeroEntity"]),
        words(&["item_madstone_bundle"]),
    );
    let madstone = addon("GiveMadstoneButtonPressed", &calls, &strings, &none, None);
    assert_eq!(
        hero_demo_cheats(&madstone, &state(&s)),
        [Cheat::Madstone {
            amount: dotaoss_proto::CheatMadstone::of::<2>()
        }]
    );

    // SpawnEnemy() sends the picker's hero id and facet; the handler creates it on the other side.
    let calls = words(&["DebugCreateHeroWithVariant", "GetHeroUnitNameByID"]);
    let pudge_facet = format!("{}:0", HeroId::PUDGE.0);
    let mut enemy = addon(
        "SpawnEnemyButtonPressed",
        &calls,
        &none,
        &none,
        Some(&pudge_facet),
    );
    // Without the team the handler computes, there is no side to create the hero on; its event
    // name says nothing.
    assert_eq!(hero_demo_cheats(&enemy, &state(&s)), []);
    enemy.other_team = Some(true);
    assert_eq!(
        hero_demo_cheats(&enemy, &state(&s)),
        [Cheat::CreateHero {
            hero: HeroId::PUDGE,
            enemy: true,
            at: spot,
        }]
    );
    // The same handler computing the player's own team creates an ally.
    enemy.other_team = Some(false);
    assert_eq!(
        hero_demo_cheats(&enemy, &state(&s)),
        [Cheat::CreateHero {
            hero: HeroId::PUDGE,
            enemy: false,
            at: spot,
        }]
    );
    // SpawnSelf() hands the game itself the hero's key, with no handler of the addon's.
    let change = addon(
        "DOTADemoHeroEquippedItems",
        &none,
        &none,
        &none,
        Some("npc_dota_hero_pudge"),
    );
    assert_eq!(
        hero_demo_cheats(&change, &state(&s)),
        [Cheat::DemoChangeHero {
            hero: HeroId::PUDGE
        }]
    );
    // ChangeTeam() sends each selected entity, which the handler looks up and moves.
    let calls = words(&["EntIndexToHScript", "DebugChangeTeam", "ModifyGold"]);
    let swap = addon("ChangeTeamButtonPressed", &calls, &none, &none, Some("7"));
    assert!(hero_demo_acts_on_entity(&swap));
    assert_eq!(hero_demo_cheats(&swap, &state(&s)), [Cheat::DemoSwapTeam]);
    // OnSetInvulnerabilityHero puts on and takes off the addon's own modifier, which declares
    // it takes no damage of any kind.
    let (calls, strings, constants) = (
        words(&[
            "EntIndexToHScript",
            "AddNewModifier",
            "RemoveModifierByName",
        ]),
        words(&["lm_take_no_damage"]),
        words(&[
            "MODIFIER_PROPERTY_ABSOLUTE_NO_DAMAGE_MAGICAL",
            "MODIFIER_PROPERTY_ABSOLUTE_NO_DAMAGE_PHYSICAL",
            "MODIFIER_PROPERTY_ABSOLUTE_NO_DAMAGE_PURE",
        ]),
    );
    let invuln = addon(
        "ToggleInvulnerabilityHero",
        &calls,
        &strings,
        &constants,
        Some("0"),
    );
    assert_eq!(
        hero_demo_cheats(&invuln, &state(&s)),
        [Cheat::Invulnerable { on: true }]
    );
    // OnPauseButtonPressed and OnLeaveButtonPressed send console commands the host answers.
    let calls = words(&["SendToServerConsole"]);
    for (line, command) in [
        ("dota_pause", HostCommand::Pause),
        ("disconnect", HostCommand::Disconnect),
    ] {
        let strings = words(&[line]);
        let effect = addon("Unknown", &calls, &strings, &none, None);
        assert_eq!(hero_demo_host_command(&effect), Some(command));
        assert_eq!(hero_demo_cheats(&effect, &state(&s)), []);
    }
}

// What Dota's own Hero Demo does, read off its unmodified `events.lua` handlers and its map on a
// dedicated server of build 7029.

/// The player's Sven on the demo map, `(dx, dy)` from the middle, with nothing learned.
fn demo_sven(dx: i32, dy: i32) -> (TestServer, dotaoss_testkit::SeatHandle, Vec2) {
    let at = offset(rules::DEMO_LANE_CORNERS[1], dx, dy);
    let (mut s, [hero]) = hero_demo([Seat::rad(HeroId::SVEN).at(at)]).build();
    s.demo_creeps(false);
    (s, hero, at)
}

/// The same Sven where neutral items are on, as they are in Dota's demo.
fn demo_sven_with_neutral_items() -> (TestServer, dotaoss_testkit::SeatHandle) {
    let at = offset(rules::DEMO_LANE_CORNERS[1], 300, 0);
    let (mut s, [hero]) = hero_demo([Seat::rad(HeroId::SVEN).at(at)])
        .neutral_items(true)
        .build();
    s.demo_creeps(false);
    (s, hero)
}

#[test]
fn hero_demo_heroes_rise_at_their_sides_start() {
    // Dota 7029, whichever way a hero was made and wherever it fell: 4.1 s later the player's own
    // stood at `info_player_start_goodguys`, an ally beside it, an enemy at
    // `info_player_start_badguys`.
    let map = map_of(DEMO_ID);
    let (mut s, hero, at) = demo_sven(300, 0);
    let ally = s.spawn_created_hero(hero, HeroId::AXE, false, at);
    let enemy = s.spawn_created_hero(hero, HeroId::PUDGE, true, at);
    s.advance(1.s());
    s.unit(ally).suicide();
    s.unit(enemy).suicide();
    s.hero(hero).suicide();
    s.advance(200.ms());
    // Control: all three are dead, and back within five seconds.
    assert!(!s.is_alive(hero));
    assert!(
        [ally, enemy]
            .iter()
            .all(|&unit| s.try_unit_view(unit).is_none())
    );
    s.wait_for_respawn(hero, 5.s());
    s.wait_until(1.s(), "the created heroes rise", |s| {
        [ally, enemy]
            .iter()
            .all(|&unit| s.try_unit_view(unit).is_some())
    });
    let start = |team| hero_starts(map, team)[0].at;
    let rose = [
        (s.view(hero).pos, start(Team::Radiant)),
        (s.unit_view(ally).pos, start(Team::Radiant)),
        (s.unit_view(enemy).pos, start(Team::Dire)),
    ];
    assert_eq!(
        rose.map(|(pos, start)| pos.within(start, rules::units(200))),
        [true; 3],
        "{rose:?}"
    );
}

#[test]
fn hero_demo_makes_heroes_clear_of_the_players() {
    // Dota 7029, `FindClearSpaceForUnit( hEnemy, hPlayerHero:GetAbsOrigin(), false )`: two enemies
    // and an ally made one after another stood 58 units from the player's hero, each in its own
    // place.
    let (mut s, hero, at) = demo_sven(300, 0);
    let made = [(HeroId::PUDGE, true), (HeroId::AXE, false)]
        .map(|(id, enemy)| s.spawn_created_hero(hero, id, enemy, at));
    // Control: both are there.
    assert_eq!(
        made.map(|unit| s.unit_view(unit).hero),
        [Some(HeroId::PUDGE), Some(HeroId::AXE)]
    );
    // Two heroes' hulls of 24 units touch at 48, and the next clear place is no farther than one
    // step of the search, 64.
    let stands = s.view(hero).pos;
    let gaps = made.map(|unit| s.unit_view(unit).dist_to(stands));
    assert!(
        gaps.iter().all(|gap| (48.0..=64.0).contains(gap)),
        "{gaps:?}"
    );
}

#[test]
fn hero_demo_swap_team_readies_the_heros_spells() {
    // Dota 7029: a cooldown of 30 s before `DebugChangeTeam`, 0 after it.
    let (mut s, hero, at) = demo_sven(300, 0);
    s.hero(hero)
        .level(6)
        .item(ItemId::BLINK_DAGGER)
        .learn(Ab::WARCRY, 1)
        .cast(Ab::WARCRY)
        .until_cast();
    s.hero(hero).set_pools(20, 20);
    s.hero(hero).demo_swap_team();
    let view = s.view(hero);
    // Controls, as in Dota: the same place, level, item and rank, and full health and mana.
    assert_eq!((view.team, view.pos, view.level), (Team::Dire, at, 6));
    assert!(view.has_item(ItemId::BLINK_DAGGER));
    assert_eq!(view.ability_level(Ab::WARCRY), Some(1));
    assert_eq!((view.hp, view.mana), (view.max_hp, view.max_mana));
    assert_eq!(view.ability_cooldown_remaining(Ab::WARCRY), 0.s());
}

#[test]
fn hero_demo_reset_hero_starts_over_where_it_stands() {
    // Dota 7029, `ReplaceHeroWithNoTransfer( ..., -1, 0 )`: level 1 with nothing but its scroll, at
    // (700, -300) as before.
    let (mut s, hero, at) = demo_sven(300, 0);
    s.hero(hero)
        .level(6)
        .item(ItemId::BLINK_DAGGER)
        .reset_hero();
    let view = s.view(hero);
    // Control: it starts over.
    assert_eq!(view.level, 1);
    assert!(!view.has_item(ItemId::BLINK_DAGGER));
    assert_eq!(view.pos, at);
}

#[test]
fn hero_demo_target_dummy_is_whole_again_on_the_next_tick() {
    // Dota 7029: 5620 -> 4620 under 1000 pure damage and 5620 a tick later; five blows of 1500 in
    // one tick leave it at 2810, half its health, and a tick later it is whole as well.
    let (mut s, hero, _) = demo_sven(300, 0);
    let dummy = s.spawn_demo_dummy(hero);
    s.advance(100.ms());
    let start = s.checkpoint();
    s.hero(hero).damage_on(dummy, 1000, DamageKind::Pure);
    // Control: the blow lands.
    assert_eq!(
        s.events_for(hero).since(start).damaged(dummy).amounts(),
        [1000]
    );
    s.advance(100.ms());
    assert_eq!(s.unit_view(dummy).hp, 5620);
}

#[test]
fn hero_demo_starts_without_lane_creeps() {
    // Dota 7029: not one `npc_dota_creep_lane` from the start to 24 s into the demo.
    let spot = rules::DEMO_LANE_CORNERS[1];
    let (mut s, [hero]) = hero_demo([Seat::rad(HeroId::SVEN).at(offset(spot, 300, 0))])
        .all_vision(true)
        .build();
    let lane =
        |s: &TestServer| [Team::Radiant, Team::Dire].map(|team| s.lane_creeps(hero, team).len());
    let start = lane(&s);
    s.advance(24.s());
    let later = lane(&s);
    // Control: the panel's switch brings them.
    s.demo_creeps(true);
    assert!(lane(&s).iter().all(|&creeps| creeps > 0));
    assert_eq!([start, later], [[0, 0]; 2]);
}

#[test]
fn hero_demo_stops_the_day() {
    // Dota 7029, `SetDaynightCycleDisabled( true )`: `GetTimeOfDay` read 0.251 at the start and
    // 0.251 ten seconds later, where a running day reads 0.268. Here night falls after 5 minutes.
    let (mut s, hero, _) = demo_sven(300, 0);
    let by_day = s.view(hero).vision_radius();
    // Control: day begins with the demo.
    assert_eq!(by_day, Some(Fixed::from_int(1800)));
    s.advance(305.s());
    assert_eq!(s.view(hero).vision_radius(), by_day);
}

/// Presses a button of the addon, as the client maps it.
fn press(
    s: &mut TestServer,
    hero: dotaoss_testkit::SeatHandle,
    button: &dotaoss_client_sdk::hero_demo::AddonEffect<'_>,
) {
    let state = dotaoss_client_sdk::hero_demo::DemoState {
        cheats: s.view_of(hero).cheats.expect("a demo reports its switches"),
        night: false,
        invulnerable: false,
        hero_at: s.view(hero).pos,
    };
    for cheat in dotaoss_client_sdk::hero_demo::hero_demo_cheats(button, &state) {
        s.hero(hero).cheat(cheat);
    }
}

#[test]
fn hero_demo_aghanim_buttons_only_give() {
    // Dota 7029: `OnScepterHero` and `OnShardHero` add their item once the hero lacks its
    // modifier; `HasScepter()` and the shard's modifier stayed true after a second press.
    let (mut s, hero, _) = demo_sven(300, 0);
    let calls = words(&["EntIndexToHScript", "FindModifierByName", "AddItemByName"]);
    let scepter = words(&[
        "modifier_item_ultimate_scepter_consumed",
        "item_ultimate_scepter_2",
    ]);
    let shard = words(&["modifier_item_aghanims_shard", "item_aghanims_shard"]);
    let none = Vec::new();
    let mut worn = Vec::new();
    for _ in 0..2 {
        press(
            &mut s,
            hero,
            &addon("ScepterHero", &calls, &scepter, &none, None),
        );
        press(
            &mut s,
            hero,
            &addon("ShardHero", &calls, &shard, &none, None),
        );
        worn.push([
            s.player(hero).has_scepter_blessing(),
            s.player(hero).has_shard(),
        ]);
    }
    assert_eq!(worn, [[true, true], [true, true]]);
}

#[test]
fn hero_demo_ultra_max_gives_both_aghanim_upgrades() {
    // Dota 7029, `OnUltraMaxLevelButtonPressed`: `HeroMaxLevel`, then the Shard and Aghanim's
    // Blessing unless the hero has them.
    let (mut s, hero, _) = demo_sven(300, 0);
    let calls = words(&[
        "GetSelectedHeroEntity",
        "HeroLevelUp",
        "UpgradeAbility",
        "FindModifierByName",
        "AddItemByName",
    ]);
    let strings = words(&[
        "modifier_item_aghanims_shard",
        "item_aghanims_shard",
        "modifier_item_ultimate_scepter_consumed",
        "item_ultimate_scepter_2",
    ]);
    let none = Vec::new();
    let button = addon("UltraMaxLevelButtonPressed", &calls, &strings, &none, None);
    press(&mut s, hero, &button);
    // Control: it raises the hero to its last level.
    assert_eq!(s.view(hero).level, 30);
    assert_eq!(
        [
            s.player(hero).has_shard(),
            s.player(hero).has_scepter_blessing(),
        ],
        [true, true]
    );
}

#[test]
fn hero_demo_regeneration_button_stops_regeneration() {
    // Dota 7029, `OnEnableRegenButtonPressed`: `dota_enable_regeneration` goes to 0, and a hero who
    // gained 9 health in three seconds gains nothing in the next three.
    let (mut s, hero, _) = demo_sven(300, 0);
    s.hero(hero).set_pools(20, 100);
    let gained = |s: &mut TestServer| {
        let before = s.view(hero).hp;
        s.advance(3.s());
        s.view(hero).hp - before
    };
    // Control: he regenerates before it is pressed.
    assert_ne!(gained(&mut s), 0);
    let calls = words(&["GetBool", "SetBool", "BroadcastGlobalSettings"]);
    let strings = words(&["dota_enable_regeneration"]);
    let none = Vec::new();
    let button = addon("EnableRegenButtonPressed", &calls, &strings, &none, None);
    press(&mut s, hero, &button);
    s.advance(100.ms());
    assert_eq!(gained(&mut s), 0);
}

#[test]
fn hero_demo_xp_gain_button_stops_experience() {
    // Dota 7029, `OnEnableXPGainButtonPressed`: `dota_enable_xp_gain` goes to 0, and a creep whose
    // like gave 57 gives nothing.
    let (mut s, hero, at) = demo_sven(300, 0);
    let gained = |s: &mut TestServer| {
        let before = s.player(hero).xp();
        let creep = s.spawn_demo_melee_creep(hero, Team::Dire, offset(at, 150, 0));
        s.hero(hero).hit(creep, 5000, DamageKind::Pure);
        s.advance(200.ms());
        s.player(hero).xp() - before
    };
    // Control: it does before it is pressed.
    assert_ne!(gained(&mut s), 0);
    let calls = words(&["GetBool", "SetBool", "BroadcastGlobalSettings"]);
    let strings = words(&["dota_enable_xp_gain"]);
    let none = Vec::new();
    let button = addon("EnableXPButtonPressed", &calls, &strings, &none, None);
    press(&mut s, hero, &button);
    assert_eq!(gained(&mut s), 0);
}

#[test]
fn hero_demo_madstone_button_gives_a_bundle() {
    // Dota 7029, `OnGiveMadstoneButtonPressed`: an `item_madstone_bundle`, which is not in the bag
    // afterwards but opened as it is picked up, for its `madstone_primary` of 2.
    let (mut s, hero) = demo_sven_with_neutral_items();
    let held = |s: &TestServer| {
        let player = s.player(hero);
        player.neutral_offer().map_or(0, |offer| offer.madstone)
    };
    let before = held(&s);
    let calls = words(&["GetSelectedHeroEntity", "AddItemByName", "EmitGlobalSound"]);
    let strings = words(&["item_madstone_bundle", "UI.Button.Pressed"]);
    let none = Vec::new();
    let button = addon("GiveMadstoneButtonPressed", &calls, &strings, &none, None);
    press(&mut s, hero, &button);
    s.advance(100.ms());
    assert_eq!(held(&s) - before, 2);
}

#[test]
fn hero_demo_swap_team_goes_on_when_the_new_sides_castability_comes_first() {
    // What a side's visible enemies can cast is told ahead of the tick it belongs to, so the first
    // word after Swap Team speaks of the new side while the session still knows the old one. Dota
    // 7029: `DebugChangeTeam` beside an enemy changes the side and nothing else.
    let (s, hero, _) = demo_sven(300, 0);
    let next = s.view_of(hero).tick.next().expect("the match goes on");
    let told = |team| {
        let observation = WorkshopCastabilityView {
            tick: next,
            team,
            units: Vec::new(),
        };
        let mut session = s.session(hero).clone();
        session
            .ingest(ServerMsg::WorkshopCastability(observation), &mut ())
            .map(|_| ())
            .map_err(|refused| refused.to_string())
    };
    // Control: the same word about the hero's own side is taken.
    assert_eq!(told(Team::Radiant), Ok(()));
    assert_eq!(told(Team::Dire), Ok(()));
}

#[test]
fn hero_demo_target_dummy_tells_what_unit_it_is() {
    // Dota 7029: `npc_dota_hero_target_dummy`, whose script names the model, the scale and the hull.
    let (mut s, hero, at) = demo_sven(300, 0);
    let creep = s.spawn_demo_melee_creep(hero, Team::Dire, offset(at, 400, 0));
    let dummy = s.spawn_demo_dummy(hero);
    s.advance(100.ms());
    // Control: a creep of the same panel tells.
    assert!(s.unit_view(creep).template.is_some());
    assert!(s.unit_view(dummy).template.is_some());
}

#[test]
fn hero_demo_neutral_item_from_the_shop_is_not_a_craft() {
    let (mut s, hero) = demo_sven_with_neutral_items();
    s.hero(hero).madstone(2);
    s.advance(100.ms());
    let counter = |s: &TestServer| {
        let player = s.player(hero);
        let offer = player.neutral_offer().expect("a hero has a counter");
        (offer.madstone, offer.crafted_tier, offer.offer_tier)
    };
    let before = counter(&s);
    s.hero(hero)
        .equip_neutral(1, "item_kobold_cup", None, false);
    s.advance(100.ms());
    // Control: the item is there.
    assert!(s.view(hero).has_item("item_kobold_cup"));
    assert_eq!(counter(&s), before);
}

#[test]
fn hero_demo_invulnerable_takes_zero_damage_while_remaining_targetable_and_stunnable() {
    // Stock Dota 7.42a (build 7029) `hero_demo/scripts/vscripts/lm_take_no_damage.lua` grants
    // ABSOLUTE_NO_DAMAGE_* without MODIFIER_STATE_INVULNERABLE: the hero takes 0 damage while
    // remaining targetable by enemy spells and stunnable.
    let at = offset(fountain_landing_aim(map_of(DEMO_ID), Team::Radiant), 300, 0);
    let (mut s, [hero, foe]) = TestServer::builder()
        .map(DEMO_ID)
        .preset(RulePreset::HeroDemo)
        .no_creeps()
        .seats([
            Seat::rad(HeroId::SVEN).at(at).level(10),
            Seat::dire(HeroId::LION)
                .at(offset(at, 300, 0))
                .level(10)
                .learn(Ab::EARTH_SPIKE, 4),
        ])
        .build();
    s.start_game();
    s.hero(hero).invulnerable(true);
    let hp0 = s.view(hero).hp;

    // Control: pure damage deals 0 HP loss under Demo Invulnerability.
    s.hero(foe).hit(hero, 500, DamageKind::Pure);
    s.advance(100.ms());
    assert_eq!(s.view(hero).hp, hp0);

    // Targeted stun must still be accepted and stun the invulnerable Demo hero (while dealing 0 dmg).
    s.hero(foe)
        .try_cast_on(Ab::EARTH_SPIKE, hero)
        .expect_accepted();
    s.wait_until(
        2.s(),
        "Demo invulnerable hero stunned by Earth Spike",
        |s| s.view(hero).has_status(StatusFlags::STUNNED),
    );
    assert_eq!(s.view(hero).hp, hp0);
}

fn demo_invuln_duel(
    foe_hero: HeroId,
    spell: Ab,
    rank: u8,
    dx: i32,
) -> (TestServer, [dotaoss_testkit::SeatHandle; 2]) {
    let at = offset(fountain_landing_aim(map_of(DEMO_ID), Team::Radiant), 300, 0);
    let (mut s, seats) = TestServer::builder()
        .map(DEMO_ID)
        .preset(RulePreset::HeroDemo)
        .no_creeps()
        .seats([
            Seat::rad(HeroId::SVEN).at(at).level(20),
            Seat::dire(foe_hero)
                .at(offset(at, dx, 0))
                .level(20)
                .learn(spell, rank),
        ])
        .passive()
        .build();
    s.start_game();
    s.hero(seats[0]).invulnerable(true).refresh_hero(true, true);
    s.advance(100.ms());
    (s, seats)
}

#[test]
fn hero_demo_invulnerable_survives_mid_tick_stat_rebuilds() {
    // Spells that apply a stat-changing debuff trigger mid-tick `ensure_stats` before the hit
    // lands in the same tick. Demo `invulnerable(true)` (`take_no_damage`) must survive those
    // rebuilds so Primal Roar, Whirling Death, Fiend's Grip, and Cold Feet deal 0 damage.
    // 1. Primal Roar: stuns & pushes without damaging.
    {
        let (mut s, [hero, bm]) = demo_invuln_duel(HeroId::BEASTMASTER, Ab::PRIMAL_ROAR, 3, 350);
        let before = s.view(hero).hp;
        let mark = s.checkpoint();
        s.hero(bm).cast_on(Ab::PRIMAL_ROAR, hero).until_cast();
        s.advance(200.ms());
        assert!(s.view(hero).has_status(StatusFlags::STUNNED));
        assert_eq!(s.view(hero).hp, before, "Primal Roar must deal 0 damage");
        assert_eq!(s.events_for(hero).since(mark).damaged(hero).total(), 0);
    }
    // 2. Whirling Death: primary-attribute loss lowers max_hp via mid-tick stat rebuild, yet
    //    the damage itself must be blocked (hero stays at 100% of current max_hp).
    {
        let (mut s, [hero, timber]) =
            demo_invuln_duel(HeroId::SHREDDER, Ab::WHIRLING_DEATH, 4, 120);
        let max_before = s.view(hero).max_hp;
        let mark = s.checkpoint();
        s.hero(timber).cast(Ab::WHIRLING_DEATH).until_cast();
        s.advance(200.ms());
        assert!(
            s.view(hero).max_hp < max_before,
            "control: Whirling Death must reduce Sven's max_hp"
        );
        assert_eq!(
            s.view(hero).hp,
            s.view(hero).max_hp,
            "Whirling Death must deal 0 damage under Demo invulnerability"
        );
        assert_eq!(s.events_for(hero).since(mark).damaged(hero).total(), 0);
    }
    // 3. Fiend's Grip & Cold Feet: periodic damage + stat modifiers must deal 0 damage.
    for (foe_hero, spell, rank) in [
        (HeroId::BANE, Ab::FIENDS_GRIP, 3),
        (HeroId::ANCIENT_APPARITION, Ab::COLD_FEET, 4),
    ] {
        let (mut s, [hero, foe]) = demo_invuln_duel(foe_hero, spell, rank, 320);
        let mark = s.checkpoint();
        s.hero(foe).cast_on(spell, hero).until_cast();
        s.advance(1.5.s());
        assert_eq!(
            s.view(hero).hp,
            s.view(hero).max_hp,
            "{spell:?} must deal 0 damage under Demo invulnerability"
        );
        assert_eq!(s.events_for(hero).since(mark).damaged(hero).total(), 0);
    }
}

#[test]
fn hero_demo_spawns_six_enemy_heroes_without_error() {
    let spot = rules::DEMO_LANE_CORNERS[1];
    let (mut s, [p1]) = hero_demo([Seat::rad(HeroId::SVEN).at(offset(spot, -200, 0))]).build();
    let roster = [
        HeroId::AXE,
        HeroId::PUDGE,
        HeroId::LINA,
        HeroId::LION,
        HeroId::SNIPER,
        HeroId::WARLOCK,
    ];
    let mut spawned = Vec::with_capacity(roster.len());
    for (idx, hero) in roster.into_iter().enumerate() {
        let pos = offset(spot, (idx as i32) * 120, 0);
        spawned.push(s.spawn_created_hero(p1, hero, true, pos));
    }
    s.advance(100.ms());
    for (unit, hero) in spawned.into_iter().zip(roster) {
        let v = s.unit_view(unit);
        assert_eq!(v.team, Team::Dire);
        assert_eq!(v.hero, Some(hero));
    }
}

#[test]
fn full_map_hero_demo_spawns_all_map_objectives_while_demo_map_spawns_only_roshan() {
    let count_alive = |s: &TestServer, kind: UnitKind| {
        s.full_view()
            .units
            .iter()
            .filter(|u| u.kind == kind && u.hp > 0)
            .count()
    };

    let dota = map_of(DOTA_ID);
    let (mut full, [_hero]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::HeroDemo)
        .with_spectator()
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();
    full.advance(100.ms());

    assert_eq!(count_alive(&full, UnitKind::Watcher), dota.watchers.len());
    assert_eq!(count_alive(&full, UnitKind::Outpost), dota.outposts.len());
    assert_eq!(count_alive(&full, UnitKind::Shrine), dota.shrines.len());
    assert_eq!(
        count_alive(&full, UnitKind::LotusPool),
        dota.lotus_pools.len()
    );
    assert_eq!(
        count_alive(&full, UnitKind::TwinGate),
        dota.twin_gates.len()
    );
    assert_eq!(count_alive(&full, UnitKind::Roshan), dota.lairs.len());
    assert!(
        !dota.watchers.is_empty()
            && !dota.outposts.is_empty()
            && !dota.shrines.is_empty()
            && !dota.lotus_pools.is_empty()
            && !dota.twin_gates.is_empty()
            && !dota.lairs.is_empty()
    );
    assert_eq!(count_alive(&full, UnitKind::Tormentor), 0);

    full.set_game_time(15 * 60 - 1);
    full.wait_until(
        2.s(),
        "Tormentor spawns at 15:00 in full-map Hero Demo",
        |s| count_alive(s, UnitKind::Tormentor) == 1,
    );

    let (mut small, [_demo_hero]) = hero_demo([Seat::rad(HeroId::SHADOW_FIEND)])
        .with_spectator()
        .build();
    small.advance(100.ms());
    assert_eq!(count_alive(&small, UnitKind::Roshan), 1);
    for kind in [
        UnitKind::Watcher,
        UnitKind::Outpost,
        UnitKind::Shrine,
        UnitKind::LotusPool,
        UnitKind::TwinGate,
        UnitKind::Tormentor,
    ] {
        assert_eq!(
            count_alive(&small, kind),
            0,
            "small demo map must not spawn {kind:?}"
        );
    }
    small.set_game_time(15 * 60 - 1);
    small.advance(2.s());
    assert_eq!(count_alive(&small, UnitKind::Tormentor), 0);
}

#[test]
fn hero_demo_dawnbreaker_keeps_daytime_damage_under_frozen_day() {
    let at = offset(rules::DEMO_LANE_CORNERS[1], 300, 0);
    let (mut s, [hero]) = hero_demo([Seat::rad(HeroId::DAWNBREAKER).at(at)]).build();
    s.hero(hero).level(20);
    s.advance(100.ms());

    let opening = s.view(hero).attack_damage_min;
    assert_eq!(
        opening, 152,
        "Dawnbreaker opens with full Break of Dawn bonus"
    );
    for _ in 0..6 {
        s.advance(60.s());
        assert_eq!(
            s.view(hero).attack_damage_min,
            opening,
            "frozen Hero Demo day must keep Break of Dawn bonus constant"
        );
    }
}

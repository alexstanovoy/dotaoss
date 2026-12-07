//! Hero Demo mode, shared created-hero control, easybuy/every-shop-in-range, removal cleanup,
//! and Demo Panel command E2E tests (verified against Dota 2 7.42a).

use bota_client_core::IssuedOrder;
use bota_client_core::order_legality::Verdict;
use bota_core::{
    DEMO_ID, DOTA_ID, NeutralKind, attackable_from, fountain_landing_aim, hero_starts, map_of,
    rules,
};
use bota_proto::{
    AbilityId as Ab, AbilitySlot, Cheat, CreepTier, DamageKind, DemoUnit, EffectId as Ef, Fixed,
    HeroId, ItemId, Order, RejectReason, RulePreset, RuneKind, StatusFlags, TalentSlot, Target,
    Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, Seat, SeatedBuilder, TestServer, secs};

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
        target: Target::Pos(pos),
    }
}

#[test]
fn hero_demo_layout_waves_roshan_pit_four_second_in_place_respawn_and_never_ends() {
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

    // 2. Demo waves march immediately and spawn every 30s.
    s.wait_for_wave(hero, Team::Radiant, secs(2.0));
    let wave1_cnt = s.lane_creeps(hero, Team::Radiant).len();
    assert!(wave1_cnt >= 4);
    s.advance(secs(30.5));
    assert!(
        s.lane_creeps(hero, Team::Radiant).len() > wave1_cnt
            || s.lane_creeps(hero, Team::Dire).len() >= 4
    );

    // 3. Respawns at exact death spot 4s later at L1 & L30; created enemy heroes respawn in place too.
    let spot = rules::DEMO_LANE_CORNERS[1];
    for lvl in [1u8, 30] {
        s.hero(hero).level(lvl).at(spot).suicide();
        assert!(!s.is_alive(hero));
        s.advance(secs(3.5));
        assert!(!s.is_alive(hero));
        s.wait_for_respawn(hero, secs(1.0));
        assert!(s.view(hero).pos.within(spot, rules::units(120)));
    }
    let bot = s.spawn_created_hero(hero, HeroId::PUDGE, true, offset(spot, 120, 0));
    let bot_spot = s.unit_view(bot).pos;
    s.unit(bot).suicide();
    s.advance(secs(3.5));
    assert!(s.try_unit_view(bot).is_none());
    s.wait_until(secs(1.5), "created hero respawns in place", |s| {
        s.try_unit_view(bot)
            .is_some_and(|u| u.pos.within(bot_spot, rules::units(160)))
    });

    // 4. Nothing ends Hero Demo.
    let dire_t1 = s.tower(hero, Team::Dire, rules::LANE_MID, 1);
    s.hero(hero).destroy(dire_t1).suicide();
    s.wait_for_respawn(hero, secs(5.0));
    assert!(!s.is_match_over());

    // 5. Sandbox (Default preset on DEMO_ID) respawns at fountain after normal wait.
    let (mut sb, [sh]) = TestServer::builder()
        .map(DEMO_ID)
        .preset(RulePreset::Default)
        .no_creeps()
        .seats([Seat::rad(HeroId::SHADOW_FIEND).at(spot)])
        .build();
    sb.hero(sh).suicide();
    sb.advance(secs(5.0));
    assert!(!sb.is_alive(sh));
    sb.wait_for_respawn(sh, secs(15.0));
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
                false
            ),
            Verdict::Legal
        );
        s.hero(h).buy(ItemId::DEMON_EDGE).buy(ItemId::BOOTS);
        if check_free {
            assert_eq!(s.player(h).gold(), g0);
        }
        assert!(s.view(h).has_item(ItemId::DEMON_EDGE) && s.view(h).has_item(ItemId::BOOTS));
        assert!(
            s.player(h)
                .stash
                .as_ref()
                .unwrap()
                .iter()
                .all(Option::is_none)
        );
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
            .stash
            .as_ref()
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
    assert!(s.view_of(p1).player(pudge_slot).unwrap().gold.is_some());
    assert!(s.view_of(p1).talents.iter().any(|t| t.slot == pudge_slot));

    let (unrel0, gold0) = (s.player(p1).unreliable_gold(), s.player(p1).gold());
    s.unit(pudge)
        .buy(ItemId::BOOTS)
        .level(10)
        .learn(Ab::ROT, 1)
        .talent(TalentSlot(0))
        .level_attribute();
    assert_eq!(s.player(p1).unreliable_gold(), unrel0);
    assert!((gold0..=gold0 + 2).contains(&s.player(p1).gold()));
    assert!(s.unit_view(pudge).has_item(ItemId::BOOTS));

    // Dead created hero: cannot buyback, body cheats refuse HeroDead, respawn works.
    let pudge_id = pudge.id();
    s.unit(pudge).suicide();
    assert!(
        s.server_admission(p1, Some(pudge_id), Order::Buyback, false)
            .is_err()
    );
    let tp_ord = Order::Cheat {
        cheat: Cheat::Teleport { at: spot },
    };
    assert_eq!(
        s.server_admission(p1, Some(pudge_id), tp_ord, false),
        Err(RejectReason::HeroDead)
    );
    let resp_ord = IssuedOrder {
        unit: Some(pudge_id),
        order: Order::Cheat {
            cheat: Cheat::Respawn,
        },
        queue: false,
    };
    s.step_seat_orders_raw(&[(p1, resp_ord)]);
    s.wait_until(secs(0.5), "created Pudge respawns", |s| {
        s.try_unit_view(pudge).is_some()
    });
    s.unit(pudge).at(spot);

    // Glyph via created Dire hero spends giver's (Radiant's) Glyph only.
    s.hero(p1).refresh();
    s.unit(pudge).order(Order::Glyph);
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
    s.wait_until(secs(0.5), "removed channeler clears Dismember stun", |s| {
        s.try_unit_view(pudge).is_none() && !s.unit_view(victim).is_stunned()
    });
    s.hero(p1)
        .try_order(Order::Move {
            target: Target::None,
        })
        .expect_accepted();
    assert!(
        s.server_admission(p1, Some(old_id), mv_pos(spot), false)
            .is_err()
    );
    s.hero(p1)
        .try_order(Order::Cheat {
            cheat: Cheat::RemoveHero,
        })
        .expect_any_rejected();

    // Removing a created hero deletes its ground loot, preserves items transferred to another hero.
    let dropper = s.spawn_created_hero(p1, HeroId::LINA, false, spot);
    s.unit(dropper)
        .items(&[ItemId::CLARITY, ItemId::MANGO])
        .drop_item(ItemId::CLARITY, Target::None)
        .put_item(ItemId::MANGO, p1);
    s.wait_until(secs(1.0), "clarity dropped and mango handed to p1", |s| {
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
        .try_order(Order::Cheat {
            cheat: Cheat::Levels { count: 5 },
        })
        .expect_rejected(RejectReason::NotAHero);
    assert_eq!(s.player(p1).level, lvl0);

    // Real player p1 cannot control, buy, learn, or cheat real player p2.
    let p2_id = s.entity_of(p1, p2).expect("p1 sees p2");
    let (s0, cl) = (AbilitySlot(0), ItemId::CLARITY);
    for ord in [
        mv_pos(spot),
        Order::Buy { item: cl },
        Order::Learn { slot: s0 },
        Order::Cheat {
            cheat: Cheat::Levels { count: 1 },
        },
    ] {
        assert!(s.server_admission(p1, Some(p2_id), ord, false).is_err());
    }

    // Selective RefreshHero (cooldowns vs vitals), Shard/Scepter toggles, MaxAbilities.
    s.hero(p1).level(30).max_abilities();
    assert_eq!(s.view(p1).ability(Ab::RAZE_NEAR).learnable, Some(false));
    s.hero(p1)
        .set_pools(20, 50)
        .cast(Ab::RAZE_NEAR)
        .until_cast();
    let hp_low = s.view(p1).hp;
    s.hero(p1).refresh_hero(true, false);
    assert!(s.view(p1).ability_ready(Ab::RAZE_NEAR));
    assert!(s.view(p1).hp < s.view(p1).max_hp && (s.view(p1).hp - hp_low).abs() < 20);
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
    assert_eq!(s.unit_view(rad_t1).vision_radius, Some(Fixed::ZERO));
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
        kind: UnitKind::CreepMelee,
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
    s.wait_until(secs(1.0), "Meepo clone spawns", |s| {
        s.find_units(hero, |u| u.hero == Some(HeroId::MEEPO)).len() >= 2
    });
    for clone in s.find_units(hero, |u| u.hero == Some(HeroId::MEEPO)) {
        assert!(
            s.server_admission(hero, Some(clone.id()), mv_pos(spot), false)
                .is_ok()
        );
    }
}

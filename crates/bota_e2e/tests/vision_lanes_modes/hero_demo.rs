//! Hero Demo mode, shared created-hero control, easybuy/every-shop-in-range, removal cleanup,
//! and Demo Panel command E2E tests (verified against Dota 2 7.42a).

use bota_client_core::order_legality::Verdict;
use bota_core::{
    DEMO_ID, DOTA_ID, NeutralKind, attackable_from, fountain_landing_aim, hero_starts, map_of,
    rules,
};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, CreepTier, DamageKind, DemoUnit, EffectId, Fixed, HeroId,
    ItemId, Order, RejectReason, RulePreset, RuneKind, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};

#[test]
fn hero_demo_layout_waves_roshan_pit_four_second_in_place_respawn_and_never_ends() {
    let (mut s, [hero]) = TestServer::builder()
        .map(DEMO_ID)
        .preset(RulePreset::HeroDemo)
        .immortal_structures(false)
        .with_spectator()
        .with_replay_parity()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
        .build();
    let map = map_of(DEMO_ID);

    // 1. Starts near demo player start; Roshan stands in demo pit (attackable only from inside pit).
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
        .expect("Roshan in demo pit")
        .pos;
    assert!(!attackable_from(
        map,
        UnitKind::Roshan,
        rules::DEMO_LANE_CORNERS[1]
    ));
    assert!(attackable_from(
        map,
        UnitKind::Roshan,
        rpos + Vec2::from_ints(50, 0)
    ));

    // 2. Demo waves march out immediately, meet between towers, and spawn every 30s.
    s.wait_for_wave(hero, Team::Radiant, secs(2.0));
    let wave1_cnt = s.lane_creeps(hero, Team::Radiant).len();
    assert!(wave1_cnt >= 4);
    s.advance(secs(30.5));
    assert!(
        s.lane_creeps(hero, Team::Radiant).len() > wave1_cnt
            || s.lane_creeps(hero, Team::Dire).len() >= 4,
        "subsequent waves spawn every 30s"
    );

    // 3. Hero Demo respawns at exact death spot 4 seconds later at ANY level (L1 and L30),
    //    and created enemy heroes ALSO die and rise where they fell!
    let spot = rules::DEMO_LANE_CORNERS[1];
    for lvl in [1u8, 30] {
        s.hero(hero).level(lvl).at(spot).suicide();
        assert!(!s.is_alive(hero));
        s.advance(secs(3.5));
        assert!(!s.is_alive(hero), "lvl {lvl}: still dead before 4s");
        s.wait_for_respawn(hero, secs(1.0));
        assert!(
            s.view(hero).pos.within(spot, rules::units(120)),
            "lvl {lvl}: respawns at death spot {:?}, got {:?}",
            spot,
            s.view(hero).pos
        );
    }
    let bot = s.spawn_created_hero(hero, HeroId::PUDGE, true, spot + Vec2::from_ints(120, 0));
    let bot_spot = s.unit_view(bot).pos;
    s.unit(bot).suicide();
    s.advance(secs(3.5));
    assert!(s.try_unit_view(bot).is_none());
    s.wait_until(secs(1.5), "created hero respawns in place", |srv| {
        srv.try_unit_view(bot)
            .is_some_and(|u| u.pos.within(bot_spot, rules::units(160)))
    });

    // 4. Nothing ends Hero Demo (destroying towers & repeated deaths never trigger MatchOver).
    let dire_t1 = s.tower(hero, Team::Dire, rules::LANE_MID, 1);
    s.hero(hero).destroy(dire_t1);
    s.hero(hero).suicide();
    s.wait_for_respawn(hero, secs(5.0));
    assert!(!s.is_match_over(), "Hero Demo never ends");

    // 5. Sandbox (Default preset on DEMO_ID) respawns at fountain after normal wait (not 4s in-place).
    let (mut sb, [sh]) = TestServer::builder()
        .map(DEMO_ID)
        .preset(RulePreset::Default)
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND).at(spot)])
        .build();
    sb.hero(sh).suicide();
    sb.advance(secs(5.0));
    assert!(!sb.is_alive(sh), "Sandbox uses normal >4s respawn timer");
    sb.wait_for_respawn(sh, secs(15.0));
    let home = fountain_landing_aim(map, Team::Radiant);
    assert!(
        sb.view(sh).pos.within(home, rules::units(400)),
        "Sandbox respawns at fountain"
    );
}

#[test]
fn hero_demo_free_everywhere_shops_vs_standard_map_shop_rules_and_legality_parity() {
    // 1. Hero Demo: purchases cost 0 gold; home & secret shop items go straight to bag anywhere!
    let (mut demo, [dh]) = TestServer::builder()
        .map(DEMO_ID)
        .preset(RulePreset::HeroDemo)
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND).at(rules::DEMO_LANE_CORNERS[1])])
        .build();
    let g0 = demo.player(dh).gold();
    assert_eq!(
        demo.assert_exact_parity(
            dh,
            None,
            Order::Buy {
                item: ItemId::DEMON_EDGE
            },
            false
        ),
        Verdict::Legal
    );
    demo.hero(dh).buy(ItemId::DEMON_EDGE).buy(ItemId::BOOTS);
    assert_eq!(demo.player(dh).gold(), g0, "Hero Demo purchases are free");
    assert!(
        demo.view(dh).has_item(ItemId::DEMON_EDGE),
        "secret shop item lands in bag"
    );
    assert!(
        demo.view(dh).has_item(ItemId::BOOTS),
        "home shop item lands in bag"
    );

    // 2. Full map with HeroDemo preset (every_shop_in_range): home & secret items go straight to bag
    //    from the middle of the Dota map (never waiting in stash)!
    let (mut dota_demo, [ddh]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::HeroDemo)
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST)])
        .build();
    assert_eq!(
        dota_demo.assert_exact_parity(
            ddh,
            None,
            Order::Buy {
                item: ItemId::DEMON_EDGE
            },
            false
        ),
        Verdict::Legal
    );
    dota_demo
        .hero(ddh)
        .buy(ItemId::DEMON_EDGE)
        .buy(ItemId::BOOTS);
    assert!(dota_demo.view(ddh).has_item(ItemId::DEMON_EDGE));
    assert!(dota_demo.view(ddh).has_item(ItemId::BOOTS));
    assert!(
        dota_demo
            .player(ddh)
            .stash
            .as_ref()
            .unwrap()
            .iter()
            .all(Option::is_none)
    );

    // 3. Standard full map (without every_shop_in_range): away from shops, home items go to stash
    //    and secret shop items are refused!
    let (mut std_map, [sh]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)
            .at(ARENA_WEST)
            .gold(5000)])
        .build();
    std_map.hero(sh).buy(ItemId::BOOTS);
    assert!(!std_map.view(sh).has_item(ItemId::BOOTS));
    assert!(
        std_map
            .player(sh)
            .stash
            .as_ref()
            .unwrap()
            .iter()
            .flatten()
            .any(|i| i.id == ItemId::BOOTS),
        "away from shop on standard map, home item lands in stash"
    );
    std_map
        .hero(sh)
        .try_order(Order::Buy {
            item: ItemId::DEMON_EDGE,
        })
        .expect_any_rejected();
}

#[test]
fn hero_demo_created_hero_shared_control_abilities_unlearn_removal_cleanup_and_permissions() {
    // 1. Two real players + created enemy hero: both players control & see created enemy hero in full
    //    (even in fog!), while real players NEVER control/cheat/see-private-state of each other's hero!
    let spot = rules::DEMO_LANE_CORNERS[1];
    let (mut s, [p1, p2]) = TestServer::builder()
        .map(DEMO_ID)
        .preset(RulePreset::HeroDemo)
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(spot + Vec2::from_ints(-180, 0)),
            SeatSpec::dire(HeroId::AXE).at(fountain_landing_aim(map_of(DEMO_ID), Team::Dire)),
        ])
        .build();
    assert!(
        s.view_of(p1).cheats.is_some(),
        "cheat match reports switches"
    );
    assert!(
        !s.can_see_seat(p1, p2),
        "real enemy hero p2 is hidden in fog"
    );

    // Spawn enemy Pudge via p1; p1 & p2 can both control it, inspect full stats/cooldowns/gold/talents!
    // Enable all-vision after verifying real enemy fog privacy so created-hero respawn at Dire
    // fountain remains directly inspectable across the whole demo arena.
    s.all_vision(true);
    let pudge = s.spawn_created_hero(p1, HeroId::PUDGE, true, spot);
    let pudge_slot = s.unit_view(pudge).owner.expect("created hero seat slot");
    assert!(s.can_see_unit(p1, pudge), "Radiant sees created Dire hero");
    assert!(s.view_of(p1).player(pudge_slot).unwrap().gold.is_some());
    assert!(s.view_of(p1).talents.iter().any(|t| t.slot == pudge_slot));

    // Ordering created hero: buy lands in Pudge's bag (p1 gold unchanged), learn/talent/attr/max/unlearn,
    // LearnAbility adds rank without spending skill point (and raises whole linked group on SF!).
    let p1_unrel0 = s.player(p1).unreliable_gold();
    let p1_gold0 = s.player(p1).gold();
    s.unit(pudge).buy(ItemId::BOOTS);
    assert_eq!(
        s.player(p1).unreliable_gold(),
        p1_unrel0,
        "created hero purchase does not touch giver's unreliable gold"
    );
    assert!(
        s.player(p1).gold() >= p1_gold0 && s.player(p1).gold() <= p1_gold0 + 2,
        "created hero purchase does not spend giver's gold ({} vs {})",
        s.player(p1).gold(),
        p1_gold0
    );
    s.unit(pudge)
        .level(10)
        .learn(AbilityId::ROT, 1)
        .talent(bota_proto::TalentSlot(0))
        .level_attribute();
    assert!(s.unit_view(pudge).has_item(ItemId::BOOTS));
    // Cannot buyback a controlled created hero!
    let pudge_id = pudge.id();
    s.unit(pudge).suicide();
    assert!(
        s.server_admission(p1, Some(pudge_id), Order::Buyback, false)
            .is_err(),
        "cannot buyback a created hero"
    );
    // Aimed body cheats on dead created hero refuse with HeroDead!
    assert_eq!(
        s.server_admission(
            p1,
            Some(pudge_id),
            Order::Cheat {
                cheat: Cheat::Teleport { at: spot },
            },
            false,
        ),
        Err(RejectReason::HeroDead)
    );
    s.step_seat_orders_raw(&[(
        p1,
        bota_client_core::IssuedOrder {
            unit: Some(pudge_id),
            order: Order::Cheat {
                cheat: Cheat::Respawn,
            },
            queue: false,
        },
    )]);
    s.wait_until(secs(0.5), "created Pudge respawns", |srv| {
        srv.try_unit_view(pudge).is_some()
    });
    s.unit(pudge).at(spot);

    // Glyph & Scan issued via created Dire hero spend ONLY giver's (Radiant's) own Glyph/Scan!
    s.hero(p1).refresh();
    s.unit(pudge).order(Order::Glyph);
    assert!(s.glyph_state(p1, Team::Radiant).unwrap().active);
    assert!(!s.glyph_state(p2, Team::Dire).unwrap().active);

    // UnlearnAbilities stops active Rot & cancels active Dismember & walk-to-cast!
    s.unit(pudge).level(6).max_abilities().refresh();
    s.unit(pudge).cast(AbilityId::ROT).until_cast();
    assert!(s.unit_view(pudge).has_effect(EffectId::ROT));
    s.unit(pudge).unlearn_abilities();
    s.advance(ms(100));
    assert!(
        !s.unit_view(pudge).has_effect(EffectId::ROT),
        "UnlearnAbilities turns off Rot"
    );

    // Dismember channel on an enemy target -> RemoveHero clears stun/channel cleanly!
    let victim = s.spawn_created_hero(p1, HeroId::AXE, false, spot + Vec2::from_ints(120, 0));
    s.unit(pudge).learn(AbilityId::DISMEMBER, 1).refresh();
    s.unit(pudge)
        .cast_on(AbilityId::DISMEMBER, victim)
        .until_cast();
    assert!(s.unit_view(victim).is_stunned());
    let pudge_id_old = pudge.id();
    s.unit(pudge).remove_hero();
    s.advance(ms(100));
    assert!(s.try_unit_view(pudge).is_none());
    assert!(
        !s.unit_view(victim).is_stunned(),
        "removing channelling hero ends Dismember stun"
    );
    // Order targeting removed hero's handle is refused!
    s.hero(p1)
        .try_order(Order::Move {
            target: Target::None,
        })
        .expect_accepted();
    assert!(
        s.server_admission(
            p1,
            Some(pudge_id_old),
            Order::Move {
                target: Target::Pos(spot)
            },
            false
        )
        .is_err()
    );

    // Cannot remove player's own hero!
    s.hero(p1)
        .try_order(Order::Cheat {
            cheat: Cheat::RemoveHero,
        })
        .expect_any_rejected();

    // Removing a created hero removes ground items it owned, while items held by another unit stay!
    let dropper = s.spawn_created_hero(p1, HeroId::LINA, false, spot);
    s.unit(dropper).item(ItemId::CLARITY).item(ItemId::MANGO);
    s.unit(dropper).drop_item(ItemId::CLARITY, Target::None);
    s.unit(dropper).put_item(ItemId::MANGO, p1);
    s.wait_until(secs(1.0), "clarity dropped and mango handed to p1", |srv| {
        !srv.view_of(p1).loot.is_empty() && srv.view(p1).has_item(ItemId::MANGO)
    });
    s.unit(dropper).remove_hero();
    assert!(
        s.view_of(p1).loot.is_empty(),
        "removed hero's ground items disappear"
    );
    assert!(
        s.view(p1).has_item(ItemId::MANGO),
        "items held by another unit survive removal"
    );

    // Hero-scoped cheats aimed at an illusion are refused as NotAHero and never affect giver!
    s.hero(p1)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA)
        .until_cast();
    s.wait_until(secs(0.5), "Manta illusions spawn", |srv| {
        !srv.controlled_units(p1, |u| u.is_illusion).is_empty()
    });
    let illu = s.controlled_units(p1, |u| u.is_illusion)[0];
    let p1_lvl0 = s.player(p1).level;
    s.unit(illu)
        .try_order(Order::Cheat {
            cheat: Cheat::Levels { count: 5 },
        })
        .expect_rejected(RejectReason::NotAHero);
    assert_eq!(
        s.player(p1).level,
        p1_lvl0,
        "refused illusion cheat never hits giver"
    );

    // Real player p1 CANNOT control, buy, learn, or cheat real player p2's hero!
    s.hero(p2).at(spot);
    let p2_id = s.entity_of(p1, p2).expect("p1 sees p2");
    for ord in [
        Order::Move {
            target: Target::Pos(spot),
        },
        Order::Buy {
            item: ItemId::CLARITY,
        },
        Order::Learn {
            slot: AbilitySlot(0),
        },
        Order::Cheat {
            cheat: Cheat::Levels { count: 1 },
        },
    ] {
        assert!(
            s.server_admission(p1, Some(p2_id), ord, false).is_err(),
            "p1 cannot issue {ord:?} to real player p2"
        );
    }

    // 2. RefreshHero selectively refreshes spells vs health; ToggleUpgrade toggles Shard & Scepter;
    //    MaxAbilities maxes Attribute Bonus too; non-cheat match hides `WorldView.cheats`.
    s.hero(p1).level(30).max_abilities();
    assert_eq!(
        s.view(p1).ability(AbilityId::RAZE_NEAR).learnable,
        Some(false)
    );
    s.hero(p1)
        .set_pools(20, 50)
        .cast(AbilityId::RAZE_NEAR)
        .until_cast();
    let hp_low = s.view(p1).hp;
    s.hero(p1).refresh_hero(true, false);
    assert!(s.view(p1).ability_ready(AbilityId::RAZE_NEAR));
    assert!(s.view(p1).hp < s.view(p1).max_hp && (s.view(p1).hp - hp_low).abs() < 20);
    s.hero(p1).refresh_hero(false, true);
    assert_eq!(s.view(p1).hp, s.view(p1).max_hp);
    s.hero(p1).shard().scepter();
    assert!(s.player(p1).has_shard() && s.player(p1).has_scepter_blessing());
    s.hero(p1).shard().scepter();
    assert!(!s.player(p1).has_shard() && !s.player(p1).has_scepter_blessing());

    let (plain, [ph]) = TestServer::builder()
        .map(DEMO_ID)
        .cheats(false)
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
        .build();
    assert_eq!(plain.view_of(ph).cheats, None);
}

#[test]
fn hero_demo_panel_towers_swap_dummy_change_hero_creeps_runes_neutrals_and_meepo_clones() {
    let (mut s, [hero]) = TestServer::builder()
        .map(DEMO_ID)
        .preset(RulePreset::HeroDemo)
        .immortal_structures(false)
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND).at(rules::DEMO_LANE_CORNERS[1])])
        .build();

    // 1. DemoTowers: toggle off hides mid T1 pair (own tower loses world body/vision & is disarmed,
    //    enemy tower disappears from view), toggle on restores & respawns destroyed towers!
    let rad_t1 = s.tower(hero, Team::Radiant, rules::LANE_MID, 1);
    let dire_t1 = s.tower(hero, Team::Dire, rules::LANE_MID, 1);
    assert!(s.unit_view(rad_t1).has_world_body());
    assert!(s.unit_view(dire_t1).has_world_body());
    s.demo_towers(false);
    assert!(!s.view_of(hero).cheats.unwrap().towers);
    assert!(
        !s.view_of(hero)
            .units
            .iter()
            .any(|u| u.kind == UnitKind::Tower && u.has_world_body()),
        "DemoTowers(false) removes world bodies from all demo towers"
    );
    let hidden_own = s.unit_view(rad_t1);
    assert_eq!(
        hidden_own.statuses.bits & bota_proto::StatusFlags::OUT_OF_GAME,
        0
    );
    assert_ne!(
        hidden_own.statuses.bits & bota_proto::StatusFlags::DISARMED,
        0
    );
    assert_eq!(hidden_own.vision_radius, Some(Fixed::ZERO));
    s.demo_towers(true);
    assert!(s.unit_view(rad_t1).has_world_body());
    assert!(s.unit_view(dire_t1).has_world_body());
    s.hero(hero).destroy(dire_t1);
    assert!(s.try_tower(hero, Team::Dire, rules::LANE_MID, 1).is_none());
    s.demo_towers(true);
    assert!(
        s.try_tower(hero, Team::Dire, rules::LANE_MID, 1).is_some(),
        "DemoTowers(true) respawns a destroyed demo tower"
    );

    // 2. DemoDummy: shared stationary target with 5620 HP, 0 armor, 50% HP floor!
    let dummy = s.spawn_demo_dummy(hero);
    let dv_max_hp = s.unit_view(dummy).max_hp;
    assert_eq!(
        (s.unit_view(dummy).kind, dv_max_hp, s.unit_view(dummy).armor),
        (UnitKind::TargetDummy, 5620, Fixed::ZERO)
    );
    for _ in 0..5 {
        s.hero(hero).damage_on(dummy, 1000, DamageKind::Pure);
    }
    assert!(
        s.unit_view(dummy).hp >= dv_max_hp / 2,
        "Target Dummy respects 50% HP floor"
    );
    s.unit(dummy).remove_hero();

    // 3. DemoCreeps + DemoSpawnUnit (lane creep & neutral creep with abilities):
    //    DemoCreeps(false) removes ONLY uncontrolled lane creeps, preserving shared spawned creeps!
    s.demo_creeps(false);
    assert!(s.lane_creeps(hero, Team::Radiant).is_empty());
    s.hero(hero).demo_spawn_unit(DemoUnit::LaneCreep {
        kind: UnitKind::CreepMelee,
        tier: CreepTier::Normal,
    });
    let shared_creep = s.controlled_unit(hero, |u| u.kind == UnitKind::CreepMelee);
    s.demo_creeps(true);
    assert!(s.lane_creeps(hero, Team::Radiant).len() >= 4);
    s.demo_creeps(false);
    assert!(
        s.try_unit_view(shared_creep).is_some(),
        "DemoCreeps(false) keeps player-spawned shared demo creeps"
    );
    s.unit(shared_creep).remove_hero();

    // Demo neutral flyout spawns controllable neutral with its abilities!
    s.hero(hero).demo_spawn_unit(DemoUnit::Neutral {
        id: NeutralKind::CentaurKhan.id(),
    });
    let centaur = s.controlled_unit(hero, |u| {
        u.neutral_creep == Some(NeutralKind::CentaurKhan.id())
    });
    assert!(!s.unit_view(centaur).abilities.is_empty());
    s.unit(centaur).remove_hero();

    // 4. DemoRune places each rune ahead and separates duplicates!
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
    assert_ne!(
        runes[0].pos, runes[1].pos,
        "duplicate demo runes are separated"
    );

    // 5. DemoChangeHero replaces player body with picked hero kit; DemoSwapTeam swaps team!
    s.hero(hero).demo_change_hero(HeroId::PUDGE);
    assert_eq!(s.view(hero).hero, Some(HeroId::PUDGE));
    assert!(s.view(hero).try_ability(AbilityId::MEAT_HOOK).is_some());
    let team_before = s.view(hero).team;
    s.hero(hero).demo_swap_team();
    assert_eq!(s.view(hero).team, team_before.enemy());
    s.hero(hero).demo_swap_team();

    // 6. Allied created Meepo's clones are ALL controllable by the player!
    let meepo = s.spawn_created_hero(hero, HeroId::MEEPO, false, rules::DEMO_LANE_CORNERS[1]);
    s.unit(meepo).level(6).learn(AbilityId::DIVIDED_WE_STAND, 1);
    s.wait_until(secs(1.0), "Meepo clone spawns", |srv| {
        srv.controlled_units(hero, |u| u.hero == Some(HeroId::MEEPO))
            .len()
            >= 2
    });
    for clone in s.controlled_units(hero, |u| u.hero == Some(HeroId::MEEPO)) {
        assert!(
            s.server_admission(
                hero,
                Some(clone.id()),
                Order::Move {
                    target: Target::Pos(rules::DEMO_LANE_CORNERS[1]),
                },
                false,
            )
            .is_ok(),
            "every created allied Meepo clone is player-controllable"
        );
    }
}

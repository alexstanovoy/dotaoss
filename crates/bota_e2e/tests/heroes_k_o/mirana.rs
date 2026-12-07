//! Mirana (`npc_dota_hero_mirana`) Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId, ControlKind, EffectId, Fixed, HeroId, Inflictor, ItemId, StatusFlags, TalentSlot,
    Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, ms, secs};

#[test]
fn mirana_starstorm_primary_secondary_bkb_and_talents() {
    let (mut s, [mirana, foe]) =
        TestServer::arena_duel_held(HeroId::MIRANA, bota_proto::HeroId::PUDGE, 300);
    s.hero(mirana).level(20).learn(AbilityId::STARFALL, 4);
    s.hold_and_disarm_all(&[mirana, foe], secs(20.0));

    let mark = s.checkpoint();
    s.hero(mirana).cast(AbilityId::STARFALL).until_cast();
    s.wait_until(secs(2.0), "Starstorm primary and secondary hit foe", |s| {
        s.events_for(mirana)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::STARFALL))
            .count()
            >= 2
    });
    let cast_t = s
        .events_for(mirana)
        .since(mark)
        .casts()
        .ability(AbilityId::STARFALL)
        .first_time()
        .unwrap();
    let hits = s
        .events_for(mirana)
        .since(mark)
        .damaged(foe)
        .by_ability(AbilityId::STARFALL);
    let times = hits.times();
    assert_eq!(times.len(), 2);
    assert!(times[0] > cast_t && times[1] > times[0]);
    let dealt: i32 = hits.total();
    assert!(
        (360..=440).contains(&dealt),
        "expected ~405 Starstorm primary+secondary damage, got {dealt}"
    );

    // L10R (-2s CD -> 10s) & L20R (+150 damage) + 7.42a BKB magical damage check.
    s.hero(mirana)
        .talent(TalentSlot(1))
        .talent(TalentSlot(5))
        .refresh_hero(true, true);
    s.hero(foe)
        .item("item_black_king_bar")
        .refresh_hero(true, true);
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    let bkb_mark = s.checkpoint();
    s.hero(mirana).cast(AbilityId::STARFALL).until_cast();
    assert_duration_approx(
        s.view(mirana)
            .ability_cooldown_remaining(AbilityId::STARFALL),
        secs(10.0),
        ms(150),
        "L10R -2s CD reduces Starstorm CD to 10s",
    );
    s.wait_until(
        secs(2.0),
        "Starstorm hits BKB'd enemy for magical damage",
        |s| {
            s.events_for(mirana)
                .since(bkb_mark)
                .damaged(foe)
                .by(Inflictor::Ability(AbilityId::STARFALL))
                .count()
                >= 1
        },
    );
}

#[test]
fn mirana_sacred_arrow_distance_scaling_creep_instakill_bkb_scepter_and_l25() {
    let (mut s, [mirana, foe]) =
        TestServer::arena_duel_held(HeroId::MIRANA, bota_proto::HeroId::PUDGE, 1200);
    s.hero(mirana)
        .level(25)
        .learn(AbilityId::STARFALL, 4)
        .learn(AbilityId::SACRED_ARROW, 4);
    s.hold_and_disarm_all(&[mirana, foe], secs(30.0));

    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(mirana)
        .cast_on(AbilityId::SACRED_ARROW, foe_pos)
        .until_hit();
    let dealt: i32 = s
        .events_for(mirana)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::SACRED_ARROW))
        .amounts()
        .into_iter()
        .sum();
    assert!(
        dealt >= 320,
        "expected long-range Sacred Arrow damage >= 320, got {dealt}"
    );
    assert!(
        s.view(foe).is_stunned(),
        "Sacred Arrow must stun enemy hero on hit"
    );

    // Non-ancient creep is instantly killed by Sacred Arrow.
    let creep_pos = ARENA_WEST + Vec2::from_ints(350, 0);
    let creep = s.spawn_demo_melee_creep(mirana, Team::Dire, creep_pos);
    s.hero(mirana).refresh_hero(true, true);
    s.hero(mirana)
        .cast_on(AbilityId::SACRED_ARROW, creep_pos)
        .until_cast();
    s.wait_for_unit_gone(creep, secs(2.0));

    // 7.42a BKB: arrow deals Magical damage without stunning; Scepter adds Starstorm; L25R fires 3 arrows.
    s.hero(mirana)
        .scepter()
        .talent(TalentSlot(7))
        .refresh_hero(true, true);
    s.hero(foe)
        .item("item_black_king_bar")
        .refresh_hero(true, true);
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(5.0));
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();

    let bkb_mark = s.checkpoint();
    s.hero(mirana)
        .cast_on(AbilityId::SACRED_ARROW, foe_pos)
        .until_cast();
    let arrows_in_flight = s
        .view_of(mirana)
        .projectiles
        .iter()
        .filter(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::SACRED_ARROW)))
        .count();
    assert_eq!(arrows_in_flight, 3, "L25R must spawn 3 Sacred Arrows");
    s.wait_until(secs(2.5), "Sacred Arrow hits BKB'd enemy", |s| {
        s.events_for(mirana)
            .since(bkb_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SACRED_ARROW))
            .count()
            >= 1
    });
    assert!(
        !s.view(foe).is_stunned(),
        "Sacred Arrow stun must NOT pierce Debuff Immunity"
    );
}

#[test]
fn mirana_leap_respects_root_and_applies_distance_and_attack_speed_talents() {
    let (mut s, [mirana, foe]) =
        TestServer::arena_duel_held(HeroId::MIRANA, bota_proto::HeroId::PUDGE, 500);
    s.hero(mirana).level(20).learn(AbilityId::LEAP, 4);
    s.hold_and_disarm_all(&[mirana, foe], secs(15.0));

    // Root disables Leap at cast validation.
    s.hero(foe).control(mirana, ControlKind::Root, secs(1.2));
    s.hero(mirana)
        .try_cast(AbilityId::LEAP)
        .expect_any_rejected();
    s.wait_for_status_end(mirana, StatusFlags::ROOTED, secs(2.0));

    // L10L (+150 distance) + L15L (+100 AS): leaps ~800u forward and grants MS + AS buff.
    s.hero(mirana)
        .talent(TalentSlot(0))
        .talent(TalentSlot(2))
        .refresh_hero(true, true);
    let start_pos = s.view(mirana).pos;
    let as_before = s.view(mirana).attack_speed;
    let ms_before = s.view(mirana).move_speed.to_int();

    s.hero(mirana).cast(AbilityId::LEAP).until_cast();
    s.advance(secs(0.8));
    let end_pos = s.view(mirana).pos;
    let dist = (end_pos.x - start_pos.x).to_int().abs() + (end_pos.y - start_pos.y).to_int().abs();
    assert!(
        dist >= 650,
        "L10L Leap must move Mirana forward (~800u), moved {dist}u"
    );
    assert!(
        s.view(mirana).attack_speed >= as_before + 180,
        "L15L Leap buff must grant +200 AS (100 base + 100 talent)"
    );
    assert!(
        s.view(mirana).move_speed.to_int() > ms_before,
        "Leap buff must grant bonus MS"
    );
}

#[test]
fn mirana_shard_leaps_stack_three_temporary_quiver_charges_until_buff_expires() {
    let (mut s, [mirana, foe]) =
        TestServer::arena_duel_held(HeroId::MIRANA, bota_proto::HeroId::PUDGE, 2000);
    s.hero(mirana)
        .level(7)
        .learn(AbilityId::LEAP, 1)
        .shard()
        .refresh_hero(true, true);
    s.hold_and_disarm_all(&[mirana, foe], secs(15.0));

    assert_eq!(
        s.view(mirana).ability_charges(AbilityId::CELESTIAL_QUIVER),
        3
    );
    s.hero(mirana).cast(AbilityId::LEAP).until_cast();
    s.wait_until(secs(1.0), "first Leap lands", |s| {
        s.view(mirana).forced.is_none()
            && s.view(mirana).ability_charges(AbilityId::CELESTIAL_QUIVER) == 6
    });
    s.hero(mirana).cast(AbilityId::LEAP).until_cast();
    s.wait_until(secs(1.0), "second Leap stacks 6 temporary charges", |s| {
        s.view(mirana).forced.is_none()
            && s.view(mirana).ability_charges(AbilityId::CELESTIAL_QUIVER) == 9
    });
    s.wait_until(
        secs(6.0),
        "temporary quiver charges expire back to 3",
        |s| s.view(mirana).ability_charges(AbilityId::CELESTIAL_QUIVER) == 3,
    );
}

#[test]
fn mirana_celestial_quiver_innate_charges_level_scaling_break_and_l20() {
    let (mut s, [mirana, foe]) =
        TestServer::arena_duel_held(HeroId::MIRANA, bota_proto::HeroId::PUDGE, 350);
    s.hero(mirana)
        .level(20)
        .talent(TalentSlot(4))
        .toggle_auto(AbilityId::CELESTIAL_QUIVER);
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));

    let mark = s.checkpoint();
    s.hero(mirana).attack(foe);
    s.wait_until(
        secs(2.0),
        "Celestial Quiver bonus magical damage lands",
        |s| {
            s.events_for(mirana)
                .since(mark)
                .damaged(foe)
                .by(Inflictor::Ability(AbilityId::CELESTIAL_QUIVER))
                .count()
                >= 1
        },
    );
    s.hero(mirana).hold();
    let magic = s
        .events_for(mirana)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::CELESTIAL_QUIVER))
        .amounts()[0];
    // 5 + 3*20 + 50 (L20L) = 115 raw Magical -> ~84 through Pudge's 27% MR.
    assert!(
        magic >= 75,
        "Celestial Quiver must deal L20 + talent bonus Magical damage, got {magic}"
    );

    // While Broken, Celestial Quiver must NOT proc. Move foe away during apply_break so Mirana
    // does not fire an in-flight attack projectile before Break lands.
    let foe_spot = s.view(foe).pos;
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(1200, 0)).hold();
    s.apply_silver_edge_break(mirana);
    s.hero(foe).at(foe_spot).hold();
    let broken_mark = s.checkpoint();
    s.hero(mirana).attack(foe);
    s.wait_until(secs(2.0), "Broken Mirana lands physical attack", |s| {
        s.events_for(mirana)
            .since(broken_mark)
            .damaged(foe)
            .by_attack()
            .count()
            >= 1
    });
    assert_eq!(
        s.events_for(mirana)
            .since(broken_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::CELESTIAL_QUIVER))
            .count(),
        0,
        "Broken Mirana must not proc Celestial Quiver"
    );
}

#[test]
fn mirana_moonlight_shadow_global_invis_fade_refade_talents_and_reset() {
    let (mut s, [mirana, foe]) =
        TestServer::arena_duel_held(HeroId::MIRANA, bota_proto::HeroId::PUDGE, 500);
    s.hero(mirana)
        .level(25)
        .learn(AbilityId::MOONLIGHT_SHADOW, 3)
        .talent(TalentSlot(3)) // L15R: +20% Moonlight Shadow evasion
        .talent(TalentSlot(6)); // L25L: -30s Moonlight Shadow CD
    s.hold_and_disarm_all(&[mirana, foe], secs(25.0));

    let ev_before = s.view(mirana).evasion;
    let ms_before = s.view(mirana).move_speed.to_int();
    s.hero(mirana)
        .cast(AbilityId::MOONLIGHT_SHADOW)
        .until_cast();

    assert!(
        s.view(mirana).move_speed.to_int() > ms_before,
        "Moonlight Shadow must grant bonus MS immediately"
    );
    assert!(
        s.view(mirana).evasion > ev_before,
        "L15R must grant +20% evasion during Moonlight Shadow"
    );
    assert!(
        !s.view(mirana).is_invisible(),
        "Hero must not be invisible before 1.5s fade delay finishes"
    );
    assert_duration_approx(
        s.view(mirana)
            .ability_cooldown_remaining(AbilityId::MOONLIGHT_SHADOW),
        secs(70.0),
        ms(200),
        "L25L -30s CD reduces 100s CD to 70s",
    );

    // Wait for 1.5s fade delay to complete -> invisible!
    s.wait_for_status(mirana, StatusFlags::INVISIBLE, secs(2.0));

    // Casting Starstorm breaks invisibility, then re-fades while duration remains.
    s.hero(mirana).learn(AbilityId::STARFALL, 1);
    s.hero(mirana).cast(AbilityId::STARFALL).until_cast();
    assert!(
        !s.view(mirana).is_invisible(),
        "Casting must break Moonlight Shadow invisibility"
    );
    s.wait_for_status(mirana, StatusFlags::INVISIBLE, secs(2.5));

    // ResetHero cleanly tears down Moonlight Shadow.
    s.hero(mirana).reset_hero();
    assert!(!s.view(mirana).has_effect(EffectId::MOONLIGHT_SHADOW));
    assert!(!s.view(mirana).is_invisible());
}

#[test]
fn mirana_celestial_quiver_empowers_items_only_on_its_own_attack() {
    // Desolator reduces armor by 6 normally, and by 7.2 (120% potency) on Celestial Quiver attacks.
    for (auto_cast, manual, empowered) in [
        (false, false, false),
        (true, false, true),
        (false, true, true),
    ] {
        let (mut s, [mirana, foe]) =
            TestServer::arena_duel_held(HeroId::MIRANA, bota_proto::HeroId::PUDGE, 350);
        s.hero(mirana).item(ItemId::DESOLATOR);
        s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
        if auto_cast {
            s.hero(mirana).toggle_auto(AbilityId::CELESTIAL_QUIVER);
        }
        let base_armor = s.view(foe).armor;
        let mark = s.checkpoint();
        if manual {
            s.hero(mirana)
                .cast_on(AbilityId::CELESTIAL_QUIVER, foe)
                .until_cast();
        } else {
            s.hero(mirana).attack(foe);
        }
        s.wait_until(secs(2.0), "Desolator attack lands", |s| {
            s.events_for(mirana).since(mark).damaged(foe).count() >= 1
        });
        let drop = base_armor - s.view(foe).armor;
        let expected = if empowered {
            Fixed::from_ratio(72, 10)
        } else {
            Fixed::from_int(6)
        };
        assert!(
            (drop - expected).abs() <= Fixed::from_ratio(1, 50),
            "auto={auto_cast} manual={manual}: expected armor drop {expected:?}, got {drop:?}"
        );
    }
}

#[test]
fn mirana_celestial_quiver_autocast_leaves_tower_attacks_unempowered() {
    let (mut s, [mirana, foe]) =
        TestServer::arena_duel_held(HeroId::MIRANA, bota_proto::HeroId::PUDGE, 1500);
    let tower = s.nearest_tower(mirana, Team::Dire, ARENA_WEST);
    let t_pos = s.unit_view(tower).pos;
    s.hero(mirana)
        .at(t_pos - Vec2::from_ints(350, 0))
        .hold()
        .item(ItemId::DESOLATOR)
        .toggle_auto(AbilityId::CELESTIAL_QUIVER);
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));

    let base_armor = s.unit_view(tower).armor;
    let charges_before = s.view(mirana).ability_charges(AbilityId::CELESTIAL_QUIVER);
    let mark = s.checkpoint();
    s.hero(mirana).attack(tower);
    s.wait_until(secs(2.0), "tower hit by Mirana", |s| {
        s.events_for(mirana)
            .since(mark)
            .damaged_unit(tower.id())
            .count()
            >= 1
    });
    assert_eq!(
        s.view(mirana).ability_charges(AbilityId::CELESTIAL_QUIVER),
        charges_before,
        "Tower attack must not consume Celestial Quiver charges"
    );
    let drop = base_armor - s.unit_view(tower).armor;
    assert!(
        (drop - Fixed::from_int(6)).abs() <= Fixed::from_ratio(1, 50),
        "Tower Desolator debuff must stay at normal -6 armor, got drop {drop:?}"
    );
}

#[test]
fn mirana_moonlight_shadow_amplifies_only_the_casters_attacks_and_spells() {
    let (mut s, [mirana, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MIRANA)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::MOONLIGHT_SHADOW, 3)
                .item("item_dagon"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 150))
                .item("item_dagon"),
        ])
        .build();
    s.hold_and_disarm_all(&[mirana, foe, ally], secs(25.0));

    // Baseline Dagon damage before Moonlight Shadow.
    let m0 = s.checkpoint();
    s.hero(mirana).use_item_on("item_dagon", foe).until_hit();
    let mirana_base = s
        .events_for(mirana)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::DAGON))
        .amounts()[0];
    s.hero(foe).refresh_hero(false, true);
    let a0 = s.checkpoint();
    s.hero(ally).use_item_on("item_dagon", foe).until_hit();
    let ally_base = s
        .events_for(ally)
        .since(a0)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::DAGON))
        .amounts()[0];

    // During Moonlight Shadow, only Mirana gets +15% spell & attack damage amp.
    s.hero(mirana).refresh_hero(true, true);
    s.hero(ally).refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.hero(mirana)
        .cast(AbilityId::MOONLIGHT_SHADOW)
        .until_cast();
    assert!(s.view(mirana).has_effect(EffectId::MOONLIGHT_SHADOW));
    assert!(s.view(ally).has_effect(EffectId::MOONLIGHT_SHADOW));

    let m1 = s.checkpoint();
    s.hero(mirana).use_item_on("item_dagon", foe).until_hit();
    let mirana_amp = s
        .events_for(mirana)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::DAGON))
        .amounts()[0];
    s.hero(foe).refresh_hero(false, true);
    let a1 = s.checkpoint();
    s.hero(ally).use_item_on("item_dagon", foe).until_hit();
    let ally_amp = s
        .events_for(ally)
        .since(a1)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::DAGON))
        .amounts()[0];

    assert!(
        mirana_amp > mirana_base + 30,
        "Mirana spell damage must gain +15% amp ({mirana_base} -> {mirana_amp})"
    );
    assert_eq!(
        ally_amp, ally_base,
        "Ally must NOT receive Mirana's Moonlight Shadow damage amp"
    );
}

#[test]
fn mirana_scepter_arrow_only_storms_visible_enemies_along_the_primary_path() {
    let (mut s, [mirana, foe, hidden]) = TestServer::builder()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::MIRANA)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::STARFALL, 4)
                .learn(AbilityId::SACRED_ARROW, 4)
                .scepter()
                .talent(TalentSlot(7)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            // Place hidden enemy 350u north of primary path: well inside Scepter Starstorm's 500u
            // path radius, yet completely clear of the L25R +30-degree side arrow's collision cone.
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 350))
                .item("item_invis_sword"),
        ])
        .build();
    s.hold_and_disarm_all(&[mirana, foe, hidden], secs(15.0));

    s.hero(hidden)
        .use_item("item_invis_sword")
        .until_completed();
    s.wait_for_status(hidden, StatusFlags::INVISIBLE, secs(1.0));
    assert!(s.entity_of(mirana, foe).is_some());
    assert!(s.entity_of(mirana, hidden).is_none());

    let mark = s.checkpoint();
    let foe_pos = s.view(foe).pos;
    s.hero(mirana)
        .cast_on(AbilityId::SACRED_ARROW, foe_pos)
        .until_hit();
    s.advance(secs(0.3));
    assert!(
        s.events_for(foe)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::STARFALL))
            .count()
            >= 1,
        "Scepter Arrow Starstorm must hit visible enemy along primary path"
    );
    assert_eq!(
        s.events_for(hidden)
            .since(mark)
            .damaged(hidden)
            .by(Inflictor::Ability(AbilityId::STARFALL))
            .count(),
        0,
        "Scepter Arrow Starstorm must NOT hit invisible enemy"
    );
}

#[test]
fn mirana_sacred_arrow_impact_leaves_vision_for_3110_ms() {
    let origin = Vec2::from_ints(8500, 8500);
    let (mut s, [mirana, foe]) = TestServer::builder()
        .arena_defaults()
        .all_vision(false)
        .day()
        .seats([
            SeatSpec::radiant(HeroId::MIRANA)
                .at(origin)
                .level(4)
                .learn(AbilityId::SACRED_ARROW, 1),
            // Park foe 2000u east in Dire territory (beyond Mirana's 1800u day vision, within 3000u arrow range).
            SeatSpec::dire(HeroId::PUDGE).at(origin + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[mirana, foe], secs(15.0));
    assert!(
        s.entity_of(mirana, foe).is_none(),
        "precondition: foe starts in fog beyond 1800u day vision"
    );

    let impact = s.view(foe).pos;
    s.hero(mirana)
        .cast_on(AbilityId::SACRED_ARROW, impact)
        .until_cast();
    s.wait_for_status(foe, StatusFlags::STUNNED, secs(3.0));
    let impact_at = s.game_time();
    assert!(
        s.entity_of(mirana, foe).is_some(),
        "Sacred Arrow impact reveals foe in fog"
    );
    s.advance(secs(2.9));
    assert!(
        s.entity_of(mirana, foe).is_some(),
        "Impact vision must still reveal the spot before 3.11s"
    );
    s.wait_until(secs(0.6), "Impact vision expires at 3.11s", |s| {
        s.entity_of(mirana, foe).is_none()
    });
    assert_duration_approx(
        s.game_time() - impact_at,
        ms(3110),
        ms(150),
        "Sacred Arrow impact vision lasts 3.11s",
    );
}

#[test]
fn starstorm_retargets_its_second_meteor_when_the_first_target_dies() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [mirana, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MIRANA)
                .at(ARENA_WEST)
                .learn(AbilityId::STARFALL, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(100, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(240, 0)),
        ])
        .build();
    s.hero(axe).set_pools(1, 100);
    let mark = s.checkpoint();
    s.hero(mirana)
        .cast(AbilityId::STARFALL)
        .until_cast_within(secs(1.0));
    s.advance(secs(2.2));
    s.events_for(mirana)
        .since(mark)
        .deaths()
        .of_seat(axe)
        .assert_any();
    assert_eq!(
        s.events_for(mirana)
            .since(mark)
            .damaged(sven)
            .by_ability(AbilityId::STARFALL)
            .count(),
        2
    );
}

#[test]
fn mirana_sacred_arrow_creep_kill_does_not_deal_overkill_pure_damage_to_fatal_bonds() {
    use bota_proto::AbilityId;
    use bota_proto::CreepTier;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::offset;
    use bota_testkit::secs;

    let (mut s, [mirana, warlock, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MIRANA)
                .at(ARENA_WEST)
                .learn(AbilityId::SACRED_ARROW, 1),
            SeatSpec::radiant(HeroId::WARLOCK)
                .at(offset(ARENA_WEST, 0, 200))
                .learn(AbilityId::FATAL_BONDS, 4),
            SeatSpec::dire(HeroId::AXE).at(offset(ARENA_WEST, 300, 150)),
        ])
        .build();
    let creep = s.spawn_demo_lane_creep(
        mirana,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 300),
    );
    s.hero(warlock)
        .cast_on(AbilityId::FATAL_BONDS, creep)
        .until_effect(axe, EffectId::FATAL_BONDS);
    s.hero(warlock).at(east(ARENA_WEST, -1500));
    let axe_hp0 = s.view(axe).hp;
    let creep_pos = s.unit_view(creep).pos;
    s.hero(mirana).cast_on(AbilityId::SACRED_ARROW, creep_pos);
    s.wait_until(secs(1.5), "Sacred Arrow kills creep", |s| {
        s.try_unit_view(creep).is_none()
    });
    s.advance(ms(70));
    assert_eq!((axe_hp0 - s.view(axe).hp).max(0), 0);
}

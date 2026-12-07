//! End-to-end causal tests for Dawnbreaker.

use bota_proto::{
    AbilityId as Ab, CreepTier, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId,
    StatusFlags, TalentSlot, Team, UnitKind,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, dist_units, east, ms, secs};

#[test]
fn break_of_dawn_daytime_decay_solar_day_and_break() {
    let (mut s, [db, foe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::PUDGE, 400);
    s.hero(db).level(10).hold();
    s.hero(foe).hold();

    // Pregame starts at night -> Break of Dawn inactive.
    s.advance(ms(100));
    assert!(!s.view(db).has_effect(Ef::BREAK_OF_DAWN));

    // Post-horn sunrise (game time 0s): full +18% damage (85 -> 100 min) and +15% vision (1800 -> 2070)!
    s.start_game();
    s.advance(ms(150));
    assert!(s.view(db).has_effect(Ef::BREAK_OF_DAWN));
    assert_eq!(s.view(db).vision_radius.map(|v| v.to_int()), Some(2070));
    assert_eq!(s.view(db).attack_damage_min, 100);

    // Noon (150s): half bonus (+9% dmg, +7.5% vision -> 1935).
    s.set_game_time(150);
    s.advance(ms(150));
    assert_eq!(s.view(db).vision_radius.map(|v| v.to_int()), Some(1935));
    let noon_dmg = s.view(db).attack_damage_min;
    assert!(noon_dmg < 100 && noon_dmg > 85);

    // Dusk (298s): decays toward base 1800 vision and 85 damage.
    s.set_game_time(298);
    s.advance(ms(150));
    let dusk_vis = s.view(db).vision_radius.unwrap().to_int();
    assert!((1800..1935).contains(&dusk_vis));

    // Break suppresses Break of Dawn completely (drops min damage to 85).
    // SetGameTime is monotonic forward-only, so advance to the next sunrise (601s).
    s.set_game_time(601);
    s.advance(ms(150));
    assert_eq!(s.view(db).attack_damage_min, 100);
    s.apply_silver_edge_break(db);
    s.advance(ms(150));
    assert!(!s.view(db).has_effect(Ef::BREAK_OF_DAWN));
    assert_eq!(s.view(db).attack_damage_min, 85);
}

#[test]
fn starbreaker_three_stage_combo_smash_stun_blocks_walk_and_shard_immunity() {
    let (mut s, [db, foe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::PUDGE, 140);
    s.hero(db)
        .level(10)
        .learn(Ab::STARBREAKER, 4)
        .learn(Ab::CELESTIAL_HAMMER, 2)
        .learn(Ab::SOLAR_GUARDIAN, 1)
        .hold();
    s.hero(foe).hold();

    // Linked sub-abilities Converge & Land are hidden until their parent activates and are never point-learnable.
    assert!(
        s.view(db)
            .try_ability(Ab::CONVERGE)
            .is_none_or(|a| a.learnable == Some(false))
    );
    assert!(
        s.view(db)
            .try_ability(Ab::DAWNBREAKER_LAND)
            .is_none_or(|a| a.learnable == Some(false))
    );

    // Three-stage physical combo + smash stun + non-Shard blocks Order::Move walk stacking!
    let start = s.view(db).pos;
    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(db).cast_on(Ab::STARBREAKER, foe_pos);
    s.advance(ms(100));
    s.hero(db).move_to(east(start, 1500));
    s.wait_for_effect(foe, Ef::STARBREAKER_SMASH_STUN, secs(2.0));
    assert!(s.view(foe).is_stunned());
    let hits = s
        .events_for(db)
        .since(mark)
        .damaged(foe)
        .by_source_seat(db)
        .kind(DamageKind::Physical)
        .amounts();
    assert_eq!(
        hits.len(),
        3,
        "Starbreaker lands 3 physical blows: {hits:?}"
    );
    let dx = (s.view(db).pos.x - start.x).to_int();
    assert!(
        dx < 320,
        "non-Shard Starbreaker blocks walk stacking (dx={dx})"
    );

    // Shard grants Debuff Immunity during Starbreaker!
    s.wait_for_status_end(db, StatusFlags::STUNNED, secs(1.5));
    let __v1 = s.view(foe).pos;
    s.hero(db)
        .shard()
        .refresh_hero(true, true)
        .cast_on(Ab::STARBREAKER, __v1);
    s.wait_for_status(db, StatusFlags::DEBUFF_IMMUNE, secs(0.8));
}

#[test]
fn celestial_hammer_outbound_converge_fire_trail_and_bkb_damage() {
    let (mut s, [db, foe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::PUDGE, 500);
    s.hero(db).level(12).learn(Ab::CELESTIAL_HAMMER, 4).hold();
    s.hero(foe).hold();

    let (start, foe_pos) = (s.view(db).pos, s.view(foe).pos);
    let m1 = s.checkpoint();
    s.hero(db)
        .cast_on(Ab::CELESTIAL_HAMMER, east(foe_pos, 300))
        .until_cast();
    s.wait_until(secs(1.5), "outbound hammer strikes foe for 103", |s| {
        s.events_for(db)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::CELESTIAL_HAMMER))
            .total()
            > 0
    });
    assert_eq!(
        s.events_for(db)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::CELESTIAL_HAMMER))
            .amounts(),
        [103]
    );

    // Converge pulls Dawnbreaker forward and fire trail damages foe.
    let m2 = s.checkpoint();
    s.hero(db).cast(Ab::CONVERGE).until_cast();
    s.advance(secs(1.0));
    assert!(s.view(db).pos.x > start.x + Fixed::from_int(100));
    assert!(s.events_for(db).since(m2).damaged(foe).total() > 0);

    // 7.42 BKB: Magical hammer damage (41) still hits BKB'd enemy!
    let (mut s2, [db2, foe2]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::PUDGE, 400);
    s2.hero(db2).level(12).learn(Ab::CELESTIAL_HAMMER, 4).hold();
    s2.hero(foe2)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_completed()
        .hold();
    let m3 = s2.checkpoint();
    let __v1 = s2.view(foe2).pos;
    s2.hero(db2)
        .cast_on(Ab::CELESTIAL_HAMMER, __v1)
        .until_cast();
    s2.wait_until(secs(1.5), "hammer hits BKB'd enemy", |s| {
        s.events_for(db2)
            .since(m3)
            .damaged(foe2)
            .by(Inflictor::Ability(Ab::CELESTIAL_HAMMER))
            .total()
            > 0
    });
    assert_eq!(
        s2.events_for(db2)
            .since(m3)
            .damaged(foe2)
            .by(Inflictor::Ability(Ab::CELESTIAL_HAMMER))
            .amounts(),
        [41]
    );
}

#[test]
fn luminosity_crits_and_heals_self_and_allies_and_l20_talent() {
    let (mut s, [db, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAWNBREAKER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 120)),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 100)),
        ])
        .build();
    s.hero(db)
        .level(20)
        .learn(Ab::LUMINOSITY, 4)
        .item("item_hyperstone")
        .hold();
    s.hero(foe).level(20).item(ItemId::HEART).hold();
    s.hero(ally).hold();
    s.set_hp(db, 300);
    s.set_hp(ally, 300);

    let m1 = s.checkpoint();
    s.hero(db).attack(foe);
    s.wait_until(
        secs(8.0),
        "Luminosity heals nearby ally on 4th attack",
        |s| s.healed_on_by(db, ally, Inflictor::Ability(Ab::LUMINOSITY), m1) > 0,
    );
    s.hero(db).hold();

    // L20L (-1 attack count) triggers Luminosity crit & heal on 3rd attack (after 2 builds)!
    s.hero(db).talent(TalentSlot(4));
    s.set_hp(ally, 300);
    let m2 = s.checkpoint();
    s.hero(db).attack(foe);
    s.wait_until(
        secs(6.0),
        "L20 Luminosity procs after 2 builds + 1 hit",
        |s| s.healed_on_by(db, ally, Inflictor::Ability(Ab::LUMINOSITY), m2) > 0,
    );
    assert!(
        s.events_for(db)
            .since(m2)
            .damaged(foe)
            .by_source_seat(db)
            .by_attack()
            .amounts()
            .len()
            <= 3,
        "L20 talent procs Luminosity on 3rd attack"
    );
}

#[test]
fn solar_guardian_global_channel_pulses_scepter_land_forced_day_and_reset() {
    let (mut s, [db, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAWNBREAKER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 2000)),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 2080)),
        ])
        .build();
    s.hero(db)
        .level(18)
        .learn(Ab::SOLAR_GUARDIAN, 3)
        .scepter()
        .hold();
    s.hero(foe).item(ItemId::HEART).hold();
    s.hero(ally).hold();
    s.set_hp(ally, 250);

    // Pregame starts at night; Solar Guardian forces daytime (Break of Dawn activates!), heals ally,
    // deals 4 pulses of 52 damage to Pudge, goes airborne, and Scepter Land teleports + stuns!
    assert!(!s.view(db).has_effect(Ef::BREAK_OF_DAWN));
    let foe_pos = s.view(foe).pos;
    let m1 = s.checkpoint();
    s.hero(db).cast_on(Ab::SOLAR_GUARDIAN, foe_pos).until_cast();
    s.wait_for_effect(db, Ef::SOLAR_GUARDIAN_AIR, secs(2.5));
    assert!(s.view(db).is_out_of_game());
    assert!(
        s.view(db).has_effect(Ef::BREAK_OF_DAWN),
        "Solar Guardian forces daytime"
    );
    assert!(s.healed_on_by(db, ally, Inflictor::Ability(Ab::SOLAR_GUARDIAN), m1) > 0);
    let pulses = s
        .events_for(db)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::SOLAR_GUARDIAN))
        .amounts();
    assert!(
        pulses.len() >= 3 && pulses.iter().all(|&p| p == 52),
        "{pulses:?}"
    );

    // Cast Land early (Scepter) -> arrives near foe & stuns!
    s.hero(db).cast(Ab::DAWNBREAKER_LAND).until_cast();
    assert!(!s.view(db).has_effect(Ef::SOLAR_GUARDIAN_AIR));
    assert!(dist_units(s.view(db).pos, foe_pos) <= 400);
    assert!(s.view(foe).has_effect(Ef::SOLAR_GUARDIAN_STUN));

    // Unrelated creep death preserves forced day; Dawnbreaker's ResetHero ends it!
    let creep = s.spawn_demo_lane_creep(
        db,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 900),
    );
    s.hero(db).destroy(creep);
    s.advance(ms(100));
    assert!(
        s.view(db).has_effect(Ef::BREAK_OF_DAWN),
        "unrelated death keeps forced day"
    );

    s.hero(db).reset_hero();
    s.advance(ms(100));
    assert!(
        !s.view(db).has_effect(Ef::BREAK_OF_DAWN),
        "own reset ends forced day"
    );
}

#[test]
fn dawnbreaker_celestial_hammer_leaves_a_fire_trail_on_automatic_return() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [db, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAWNBREAKER)
                .at(ARENA_WEST)
                .learn(AbilityId::CELESTIAL_HAMMER, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(750, 500)),
        ])
        .build();
    s.hold_and_disarm_all(&[db, axe], secs(15.0));

    s.hero(db)
        .cast_on(
            AbilityId::CELESTIAL_HAMMER,
            ARENA_WEST + Vec2::from_ints(650, 0),
        )
        .until_cast();
    s.wait_until(
        secs(5.5),
        "Celestial Hammer automatic return leaves fire trail",
        |s| {
            s.view_of(db)
                .ground_zones
                .iter()
                .any(|z| z.ability == AbilityId::CELESTIAL_HAMMER)
        },
    );
}

#[test]
fn solar_guardian_recalls_celestial_hammer_before_takeoff() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [db, axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAWNBREAKER)
                .at(ARENA_WEST)
                .learn(AbilityId::CELESTIAL_HAMMER, 1)
                .learn(AbilityId::SOLAR_GUARDIAN, 1),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(-1600, 0)),
        ])
        .build();
    s.hero(db)
        .cast_on(
            AbilityId::CELESTIAL_HAMMER,
            ARENA_WEST + Vec2::from_ints(650, 0),
        )
        .until_cast_within(secs(1.0));
    assert!(
        s.view(db)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::CONVERGE)
    );
    let axe_pos = s.view(axe).pos;
    s.hero(db).cast_on(AbilityId::SOLAR_GUARDIAN, axe_pos);
    s.wait_until(secs(1.0), "Solar Guardian channeling", |srv| {
        srv.view(db)
            .channel
            .is_some_and(|c| c.ability == AbilityId::SOLAR_GUARDIAN)
    });
    s.hero(db).stop();
    assert!(s.view(db).channel.is_none());
    // Solar Guardian recalled the Celestial Hammer before takeoff, so Converge is gone.
    assert!(
        !s.view(db)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::CONVERGE)
    );
    assert!(
        s.view(db)
            .abilities
            .iter()
            .any(|a| a.id == AbilityId::CELESTIAL_HAMMER)
    );
}

#[test]
fn dawnbreaker_l10_celestial_hammer_ally_trail_grants_movespeed_not_heal() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [db, axe, _lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAWNBREAKER)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::CELESTIAL_HAMMER, 1)
                .talent("special_bonus_unique_dawnbreaker_celestial_hammer_targets_allies"),
            SeatSpec::radiant(HeroId::AXE).at(east(ARENA_WEST, 250)),
            SeatSpec::dire(HeroId::LION).at(east(ARENA_WEST, 1500)),
        ])
        .build();
    s.hero(axe).damage(250, DamageKind::Pure);
    let base_ms = s.view(axe).move_speed;
    let mark = s.checkpoint();
    s.hero(db)
        .cast_on(AbilityId::CELESTIAL_HAMMER, east(ARENA_WEST, 600))
        .until_cast();
    s.advance(secs(0.5));
    s.hero(db).cast(AbilityId::CONVERGE);
    let mut max_ms = base_ms;
    for _ in 0..30 {
        s.advance(ms(50));
        max_ms = max_ms.max(s.view(axe).move_speed);
    }
    let heals = s.healed_on_by(
        axe,
        axe,
        Inflictor::Ability(AbilityId::CELESTIAL_HAMMER),
        mark,
    );
    let expected = Fixed::from_ratio(base_ms.to_int() * 124, 100);
    assert!(
        (max_ms.raw - expected.raw).abs() <= 1 && heals == 0,
        "base={base_ms}, max={max_ms}, expected={expected}, heals={heals}"
    );
}

#[test]
fn dawnbreaker_starbreaker_cannot_be_cast_while_hammer_is_out() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [db, _axe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::AXE, 800);
    s.hero(db)
        .learn(AbilityId::STARBREAKER, 1)
        .learn(AbilityId::CELESTIAL_HAMMER, 1)
        .cast_on(AbilityId::CELESTIAL_HAMMER, east(ARENA_WEST, 950))
        .until_cast();
    let _ = s
        .hero(db)
        .try_cast_on(AbilityId::STARBREAKER, east(ARENA_WEST, 200));
    s.advance(secs(0.4));
    assert!(!s.view(db).has_effect(EffectId::STARBREAKER_CASTER));
    assert_eq!(
        s.view(db)
            .ability_cooldown_remaining(AbilityId::STARBREAKER),
        secs(0.0)
    );
}

#[test]
fn dawnbreaker_shard_starbreaker_blocks_celestial_hammer_during_combo() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [db, _axe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::AXE, 500);
    s.hero(db)
        .shard()
        .learn(AbilityId::STARBREAKER, 1)
        .learn(AbilityId::CELESTIAL_HAMMER, 1)
        .cast_on(AbilityId::STARBREAKER, east(ARENA_WEST, 200))
        .until_effect(db, EffectId::STARBREAKER_CASTER);
    let _ = s
        .hero(db)
        .try_cast_on(AbilityId::CELESTIAL_HAMMER, east(ARENA_WEST, 500));
    s.advance(secs(0.3));
    assert_eq!(
        s.view(db)
            .ability_cooldown_remaining(AbilityId::CELESTIAL_HAMMER),
        secs(0.0)
    );
}

#[test]
fn dawnbreaker_shard_starbreaker_respects_215_movespeed_floor() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;

    let (mut s, [db, _axe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::AXE, 500);
    s.hero(db).shard().learn(AbilityId::STARBREAKER, 1);
    assert_eq!(s.view(db).move_speed, Fixed::from_int(300));
    s.hero(db)
        .cast_on(AbilityId::STARBREAKER, east(ARENA_WEST, 200))
        .until_effect(db, EffectId::STARBREAKER_CASTER);
    assert_eq!(s.view(db).move_speed, Fixed::from_int(215));
}

#[test]
fn dawnbreaker_break_of_dawn_vision_bonus_decays_through_day() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::ms;

    let (mut s, [db, _axe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::AXE, 400);
    s.set_game_time(5);
    s.advance(ms(70));
    let early = s.view(db).vision_radius.expect("vision radius");
    assert!(early > Fixed::from_int(1800));
    s.set_game_time(270);
    s.advance(ms(70));
    let late = s.view(db).vision_radius.expect("vision radius");
    assert!(late < early - Fixed::from_int(150));
}

#[test]
fn dawnbreaker_solar_guardian_scepter_aura_follows_dawnbreaker_after_landing() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::dist_units;
    use bota_testkit::east;
    use bota_testkit::secs;

    let land_spot = east(ARENA_WEST, 1000);
    let blink_spot = east(ARENA_WEST, 1900);
    let lion_spot = east(ARENA_WEST, 2050);
    let (mut s, [db, _axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAWNBREAKER)
                .at(ARENA_WEST)
                .scepter()
                .learn(AbilityId::SOLAR_GUARDIAN, 1)
                .item(ItemId::BLINK_DAGGER),
            SeatSpec::radiant(HeroId::AXE).at(land_spot),
            SeatSpec::dire(HeroId::LION).at(lion_spot),
        ])
        .build();
    s.hero(db).cast_on(AbilityId::SOLAR_GUARDIAN, land_spot);
    s.wait_until(secs(6.5), "Dawnbreaker lands from Solar Guardian", |s| {
        let v = s.view(db);
        dist_units(v.pos, land_spot) < 120 && !v.has_effect(EffectId::SOLAR_GUARDIAN_AIR)
    });
    let mark = s.checkpoint();
    s.hero(db)
        .use_item_on(ItemId::BLINK_DAGGER, blink_spot)
        .until_cast();
    assert!(dist_units(s.view(db).pos, lion_spot) < 300);
    s.advance(secs(2.0));
    s.events_for(lion)
        .since(mark)
        .damaged(lion)
        .by(Inflictor::Ability(AbilityId::SOLAR_GUARDIAN))
        .assert_any();
}

#[test]
fn dawnbreaker_celestial_hammer_fire_trail_does_not_stack_overlapping_burn() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [db, axe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::AXE, 100);
    s.hero(db)
        .learn(AbilityId::CELESTIAL_HAMMER, 1)
        .cast_on(AbilityId::CELESTIAL_HAMMER, east(ARENA_WEST, 700))
        .until_cast();
    s.advance(secs(0.6));
    let mark = s.checkpoint();
    s.hero(db).cast(AbilityId::CONVERGE);
    s.advance(secs(3.0));
    let q = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::CELESTIAL_HAMMER));
    let total = q.total();
    let times = q.times();
    assert!(!times.is_empty());
    let spacing_ok = times
        .windows(2)
        .all(|w| w[1].saturating_sub(w[0]) >= ms(460) && w[1].saturating_sub(w[0]) <= ms(540));
    assert!(total <= 45 && spacing_ok, "total={total}, times={times:?}");
}

#[test]
fn dawnbreaker_converge_movement_capped_at_celestial_hammer_cast_range() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::dist_units;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [db, _axe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::AXE, 1500);
    s.hero(db)
        .learn(AbilityId::CELESTIAL_HAMMER, 1)
        .cast_on(AbilityId::CELESTIAL_HAMMER, east(ARENA_WEST, 700))
        .until_cast();
    s.advance(secs(0.7));
    let far_west = east(ARENA_WEST, -2400);
    s.hero(db).at(far_west);
    let before = s.view(db).pos;
    s.hero(db).cast(AbilityId::CONVERGE);
    s.advance(secs(3.0));
    let traveled = dist_units(before, s.view(db).pos);
    assert!((699..=701).contains(&traveled), "traveled={traveled}");
}

#[test]
fn dawnbreaker_starbreaker_applies_self_stun_recovery_after_final_smash() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::dist_units;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [db, _axe]) = TestServer::arena_duel_at(HeroId::DAWNBREAKER, HeroId::AXE, 500);
    s.hero(db)
        .learn(AbilityId::STARBREAKER, 1)
        .cast_on(AbilityId::STARBREAKER, east(ARENA_WEST, 200))
        .until_effect(db, EffectId::STARBREAKER_CASTER);
    s.wait_for_effect_end(db, EffectId::STARBREAKER_CASTER, secs(2.0));
    let pos_at_smash = s.view(db).pos;
    s.hero(db).move_to(east(pos_at_smash, 600));
    s.advance(ms(130));
    assert_eq!(dist_units(pos_at_smash, s.view(db).pos), 0);
    s.advance(ms(200));
    s.hero(db).move_to(east(pos_at_smash, 600));
    s.advance(ms(200));
    assert!(dist_units(pos_at_smash, s.view(db).pos) > 20);
}

/// M3 / heroes-01 H01-140: Dawnbreaker's Starbreaker final smash stun must NOT pierce Debuff Immunity (BKB).
#[test]
fn dawnbreaker_starbreaker_smash_stun_does_not_pierce_debuff_immunity() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [db, axe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER).level(11).max_abilities(),
        Seat::dire(HeroId::AXE)
            .east(150)
            .level(11)
            .max_abilities()
            .item("item_black_king_bar"),
    ])
    .build();

    s.hero(axe).use_item("item_black_king_bar").until_cast();
    let target_pos = s.view(axe).pos;
    s.hero(db)
        .cast_on(AbilityId::STARBREAKER, target_pos)
        .until_cast();
    let stop_at = s.game_time() + secs(2.0);
    let stunned_during_bkb = s.observe_until(
        "Starbreaker completes while Axe is Debuff Immune",
        |s| s.view(axe).is_debuff_immune() && s.view(axe).is_stunned(),
        |s| s.game_time() >= stop_at,
    );
    assert!(
        !stunned_during_bkb,
        "Dota 7.42a: Starbreaker final smash stun must NOT pierce BKB Debuff Immunity"
    );
}

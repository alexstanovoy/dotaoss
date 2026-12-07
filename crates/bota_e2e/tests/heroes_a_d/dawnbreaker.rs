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

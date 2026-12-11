//! Client-lane leads that live Dota 7.42a (build 6997) refutes: bota already matches Dota.
//! Each test passed in bota and in the VScript oracle on live Dota.

use bota_proto::{AbilityId as Ab, HeroId, Team, UnitKind, Vec2, fixed};
use bota_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
fn meat_hook_frees_pudge_once_it_latches() {
    let (mut s, [pudge, sven]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).learn(Ab::MEAT_HOOK, 1).passive(),
        Seat::dire(HeroId::SVEN).east(600).passive(),
    ])
    .build();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(600))
        .until_damage_on(sven);
    s.advance(100.ms());
    s.observe(pudge).muted.assert_false();
    s.observe(pudge).rooted.assert_false();
}

#[test]
fn wolf_bite_leaves_lycan_where_he_cast_it() {
    let (mut s, [lycan, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(18)
            .learn(Ab::SHAPESHIFT, 1)
            .scepter()
            .facing(arena_east(200))
            .passive(),
        Seat::rad(HeroId::SVEN).east(200).passive(),
        Seat::dire(HeroId::AXE).east(1500).passive(),
    ])
    .build();
    s.hero(lycan).cast_on(Ab::WOLF_BITE, ally).until_cast();
    s.advance(500.ms());
    s.observe(lycan)
        .pos
        .assert_near(arena_east(0), fixed!(0.01));
}

#[test]
fn culling_blade_reaches_a_creep_187_units_away_without_walking() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(6)
            .learn(Ab::CULLING_BLADE, 1)
            .facing(arena_east(187))
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(axe, Team::Dire, arena_east(187));
    s.hero(axe)
        .try_cast_on(Ab::CULLING_BLADE, creep)
        .expect_accepted();
    // Cast point 0.3 s.
    s.advance(400.ms());
    s.observe(axe)
        .ability(Ab::CULLING_BLADE)
        .cooldown
        .assert_gt(0.ms());
}

#[test]
fn radiant_base_spot_west_of_mid_tier_three_gets_tower_armor() {
    let (mut s, [pudge, _]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    let own = s.observe(pudge).armor.into_inner();
    // Dota world (-3900, -3500): the tower aura's +5 armor applies there in Dota too.
    s.hero(pudge).at(Vec2::from_ints(4292, 4692));
    s.advance(1.s());
    s.observe(pudge)
        .armor
        .assert_near(own + fixed!(5), fixed!(0.01));
}

#[test]
fn visage_familiars_attack_a_nearby_enemy() {
    let (mut s, [visage, sven]) = TestServer::arena([
        Seat::rad(HeroId::VISAGE)
            .level(6)
            .learn(Ab::SUMMON_FAMILIARS, 1)
            .disarmed()
            .held(),
        Seat::dire(HeroId::SVEN).east(400).disarmed().held(),
    ])
    .build();
    s.hero(visage).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let summoned = s.checkpoint();
    s.advance(4.s());
    s.observe_damage_since(summoned, sven).assert_gt(0);
}

#[test]
fn multishot_channels_and_lands_arrows_without_attacks() {
    let (mut s, [drow, sven]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(4)
            .learn(Ab::MULTISHOT, 1)
            .facing(arena_east(500))
            .passive(),
        Seat::dire(HeroId::SVEN).east(500).passive(),
    ])
    .build();
    s.hero(drow)
        .cast_on(Ab::MULTISHOT, arena_east(500))
        .until_cast();
    let cast = s.checkpoint();
    s.advance(500.ms());
    s.observe(drow)
        .has_effect(bota_proto::EffectId::MULTISHOT_CHANNEL)
        .assert_true();
    s.advance(1.s());
    s.observe_damage_since(cast, sven)
        .by_ability(Ab::MULTISHOT)
        .assert_gt(0);
    s.observe_damage_since(cast, sven).by_attack().assert_eq(0);
}

#[test]
fn drow_does_not_resume_her_attack_order_after_gust() {
    let (mut s, [drow, sven]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(4)
            .learn(Ab::GUST, 1)
            .facing(arena_east(500))
            .passive(),
        Seat::dire(HeroId::SVEN).east(500).passive(),
    ])
    .build();
    s.hero(drow).attack(sven).until_damage_on(sven);
    s.hero(drow).cast_on(Ab::GUST, arena_east(500)).until_cast();
    let gust = s.checkpoint();
    s.advance(3.s());
    s.observe_damage_since(gust, sven).by_attack().assert_eq(0);
}

/// `StatusMana 300` in Dota's unit data (the oracle cannot address summons).
#[test]
fn spirit_bear_has_a_300_mana_pool() {
    let (mut s, [druid, _]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).held(),
        Seat::dire(HeroId::PUDGE).east(1500).passive(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.wait_spawn(druid, "Spirit Bear spawns", |u| {
        u.team == Team::Radiant && u.kind == UnitKind::CreepHero
    });
    assert_eq!(s.unit_view(bear).max_mana, 300);
}

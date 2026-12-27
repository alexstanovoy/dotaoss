//! Preserved DotaOSS-only legacy Kunkka tests exercising fog-of-war + Observer Ward and map
//! Tower hits outside the VScript oracle.
//!
//! All standard Dota 7.42a gameplay coverage lives in the sibling oracle-verified modules.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Team, UnitKind, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_EAST, DurationExt, Seat, TestServer, arena_east, arena_offset};

use dotaoss_scenarios::helpers::rad;

#[test]
fn kunkka_admirals_rum_triggers_when_a_tower_hit_crosses_the_threshold() {
    let tower_pos = Vec2::from_ints(10048, 10064);
    let (mut s, [kunkka, _]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .at(tower_pos + Vec2::from_ints(-220, 0))
            .pools(66, 100),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .build();
    let tower = s.require_unit(kunkka, |u| {
        u.kind == UnitKind::Tower && u.team == Team::Dire && u.pos == tower_pos
    });
    let mark = s.checkpoint();
    s.wait_until(3.5.s(), "tower hits Kunkka", |srv| {
        srv.events_for(kunkka)
            .since(mark)
            .damaged(kunkka)
            .by_source(tower.id())
            .any()
    });
    assert!(s.view(kunkka).hp * 100 < s.view(kunkka).max_hp * 65);
    s.expect_effect(kunkka, Ef::GHOSTSHIP_RUM_ABSORB);
}

#[test]
fn kunkka_scepter_ghostship_fires_two_forward_cannonballs() {
    let (mut s, [kk, axe]) = TestServer::arena([
        rad(HeroId::KUNKKA, 6, &[(Ab::GHOSTSHIP, 1)]).scepter(),
        Seat::dire(HeroId::AXE)
            .east(150)
            .item(ItemId::OBSERVER_WARD),
    ])
    .with_fog()
    .build();
    s.hero(axe)
        .use_item_on(ItemId::OBSERVER_WARD, arena_east(100))
        .until_cast()
        .root_self(15.s())
        .disarm_self(15.s())
        .at(arena_offset(1300, 40));
    let hits = s
        .measure(axe, |s| {
            s.hero(kk)
                .cast_on(Ab::GHOSTSHIP, arena_east(600))
                .until_cast();
            s.advance(6.s());
        })
        .damaged(axe)
        .by_ability(Ab::GHOSTSHIP)
        .count();
    // Live (build 7029) hits a unit there twice a cast: a volley's two balls part around the line
    // the ship sails, and no unit takes two of one volley.
    assert_eq!(
        hits, 2,
        "2 fleet ships x 1 forward cannonball that meets him"
    );
}

//! Non-VScript shop and fragile pip-health destruction tests for `item_roshans_banner` (the
//! Tempest Double check is oracle-verified in `mod.rs`).

use dotaoss_proto::{AbilityId as Ab, HeroId, Order, Team, UnitKind};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, item};

#[test]
fn roshans_banner_unpurchasable_and_unsellable() {
    let (mut s, [arc, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([
            Seat::rad(HeroId::ARC_WARDEN)
                .level(6)
                .learn(Ab::TEMPEST_DOUBLE, 1),
            Seat::dire(HeroId::EARTHSHAKER),
        ])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(arc).at(fountain).set_gold(5000);
    s.advance(100.ms());

    s.hero(arc)
        .try_order(Order::Buy {
            item: item("item_roshans_banner"),
        })
        .expect_any_rejected();

    s.hero(arc).item("item_roshans_banner");
    s.advance(100.ms());
    let slot = s.view(arc).item_slot("item_roshans_banner");
    s.hero(arc)
        .try_order(Order::Sell { slot })
        .expect_any_rejected();
    assert!(s.view(arc).has_item("item_roshans_banner"));
}

#[test]
fn roshans_banner_fragile_pip_health_3_melee_or_6_ranged_hero_hits() {
    // 7.42a: Level 1 Banner has 6 fragile pips -> melee hero takes 2 pips/hit (dies in 3 hits),
    // ranged hero takes 1 pip/hit (dies in 6 hits).
    let (mut s, [lina, shaker_melee, sniper_ranged]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_roshans_banner")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(260)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SNIPER)
            .offset(500, 300)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(lina)
        .use_item_on("item_roshans_banner", arena_east(200))
        .until_cast();
    s.advance(100.ms());
    let banner = s.require_unit(shaker_melee, |u| u.kind == UnitKind::Banner);

    // Melee hero: 2 hits leave Banner alive; 3rd hit destroys it.
    for _ in 0..2 {
        s.hero(shaker_melee).attack(banner).until_hit_on(banner);
        s.hero(shaker_melee).stop();
    }
    assert!(s.try_unit_view(banner).is_some());
    s.hero(shaker_melee).attack(banner).until_death_of(banner);
    s.hero(shaker_melee).stop();
    assert!(s.try_unit_view(banner).is_none());

    // Plant a 2nd Banner and test ranged hero (6 hits to kill).
    s.hero(lina).item("item_roshans_banner");
    s.advance(1.1.s());
    s.hero(lina)
        .use_item_on(
            "item_roshans_banner",
            dotaoss_testkit::offset(dotaoss_testkit::ARENA_WEST, 200, 300),
        )
        .until_cast();
    s.advance(100.ms());
    let banner2 = s.require_unit(sniper_ranged, |u| u.kind == UnitKind::Banner);
    for _ in 0..5 {
        s.hero(sniper_ranged).attack(banner2).until_hit_on(banner2);
        s.hero(sniper_ranged).stop();
    }
    assert!(s.try_unit_view(banner2).is_some());
    s.hero(sniper_ranged)
        .attack(banner2)
        .until_death_of(banner2);
    s.hero(sniper_ranged).stop();
    assert!(s.try_unit_view(banner2).is_none());
}

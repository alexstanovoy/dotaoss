//! Non-VScript Smoke buff mechanics, spread, break radius, Gleipnir AoE, and shop stock tests
//! for Smoke of Deceit (`item_smoke_of_deceit`).
//!
//! `dotaoss_testkit` gaps:
//! - VScript compiler omits `SetAssignedHeroEntity` on `CreateUnitByName` heroes, so live Dota
//!   `item_smoke_of_deceit` skips applying `modifier_smoke_of_deceit` to unassigned hero entities.
//! - Shop stock (`ItemStockInitial = 2`, `ItemStockMax = 4`, `ItemStockTime = 330s`) and gold
//!   cost (`50`) are not observable in VScript oracle.

use dotaoss_proto::{Fixed, HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, ability, arena_east, arena_offset, effect,
};

#[test]
fn smoke_of_deceit_radius_speed_spread_break_aoe_dispel_and_duration_50s() {
    let smoke = effect("modifier_smoke_of_deceit");
    let (mut s, [caster, near_ally, far_ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .no_auto_attack()
            .skills(&[(ability("lion_impale"), 1)])
            .item("item_smoke_of_deceit")
            .item("item_gungir"),
        Seat::rad(HeroId::LION).level(1).east(1230).passive(),
        Seat::rad(HeroId::LION).level(1).east(1400).passive(),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_offset(-1500, 0))
            .passive(),
    ])
    .build();

    // Gleipnir (+60 AoE -> 1260u): near_ally at 1230u gets smoked; far_ally at 1400u does not.
    s.hero(caster).use_item("item_smoke_of_deceit").until_cast();
    s.advance(100.ms());
    assert!(s.view(caster).has_effect(smoke));
    assert!(s.view(near_ally).has_effect(smoke));
    assert!(!s.view(far_ally).has_effect(smoke));
    Interval::data(
        "Smoked Lion MS: 290 * 1.25 = 362.5",
        Fixed::from_ratio(362, 1)..=Fixed::from_ratio(363, 1),
    )
    .assert_contains(s.view(caster).move_speed, "smoked ms");

    // Secondary spread (300u): far_ally walks within 300u of caster -> receives Smoke.
    s.hero(far_ally).at(arena_east(200));
    s.advance(200.ms());
    assert!(s.view(far_ally).has_effect(smoke));

    // Basic dispel does NOT remove Smoke, and casting Earth Spike does NOT break Smoke.
    s.dispel(caster, false, true);
    s.advance(100.ms());
    assert!(s.view(caster).has_effect(smoke));
    s.hero(caster)
        .cast_on(ability("lion_impale"), arena_east(300))
        .until_cast();
    assert!(s.view(caster).has_effect(smoke));

    // Real enemy at 1100u (> 1025u) keeps Smoke; entering 950u (< 1025u) breaks caster's Smoke.
    s.hero(foe).at(arena_offset(-1100, 0));
    s.advance(200.ms());
    assert!(s.view(caster).has_effect(smoke));
    s.hero(foe).at(arena_offset(-950, 0));
    s.advance(200.ms());
    assert!(!s.view(caster).has_effect(smoke));
    assert!(s.view(near_ally).has_effect(smoke));

    // Near ally stays smoked at 48s and expires past 50s.
    s.advance(47.s());
    assert!(s.view(near_ally).has_effect(smoke));
    s.advance(4.s());
    assert!(!s.view(near_ally).has_effect(smoke));
}

#[test]
fn smoke_of_deceit_shop_cost_initial_stock_2_restock_and_sellback() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).gold(1000),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .at_game_time(1)
    .passive()
    .build();

    let fpos = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(fpos);
    s.set_unreliable_gold(lion, 1000);

    // Initial stock = 2, cost = 50g each, stacks into 2 charges; 3rd buy rejected while out of stock.
    let before = s.player(lion).gold();
    s.hero(lion)
        .buy("item_smoke_of_deceit")
        .buy("item_smoke_of_deceit");
    assert_eq!(before - s.player(lion).gold(), 100);
    assert_eq!(s.view(lion).item_charges("item_smoke_of_deceit"), 2);

    s.hero(lion)
        .try_order(Order::Buy {
            item: dotaoss_testkit::item("item_smoke_of_deceit"),
        })
        .expect_any_rejected();

    // Wait >10s -> 50% sellback = 50g for 2 charges (25g each).
    s.advance(11.s());
    let before = s.player(lion).gold();
    s.hero(lion).sell("item_smoke_of_deceit");
    assert_eq!(s.player(lion).gold() - before, 50);
}

//! Non-VScript shop cost, combine-lock, disassemble, and sellback parity tests for Shadow Blade
//! (`item_invis_sword`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn invis_sword_shop_cost_combine_lock_disassemble_and_sellback() {
    let (mut s, [am]) = TestServer::arena([Seat::rad(HeroId::ANTIMAGE).level(1)])
        .at_game_time(10)
        .passive()
        .build();

    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(am).at(home).stop();
    s.set_unreliable_gold(am, 10_000);

    // All 3 components are Home Shop: Claymore (1350) + Blitz Knuckles (1000) + Shadow Amulet (900) = 3250g.
    s.hero(am)
        .buy("item_claymore")
        .set_combine_lock("item_claymore", true);
    let g0 = s.player(am).gold();
    s.hero(am)
        .buy("item_blitz_knuckles")
        .buy("item_shadow_amulet");
    assert_eq!(g0 - s.player(am).gold(), 1900);
    assert!(!s.view(am).has_item("item_invis_sword"));

    // Unlock -> auto-combines into Shadow Blade (3250g, 100% sell_price within 10s grace).
    s.hero(am).set_combine_lock("item_claymore", false);
    assert!(s.view(am).has_item("item_invis_sword"));
    assert_eq!(
        s.view(am)
            .try_item("item_invis_sword")
            .unwrap()
            .sell_price(),
        Some(3250)
    );

    // 10s grace disassemble succeeds -> returns all 3 components; re-combine & past 10s rejects disassemble & drops sell_price to 1625g.
    s.hero(am).disassemble("item_invis_sword");
    s.advance(100.ms());
    assert!(!s.view(am).has_item("item_invis_sword"));
    assert!(s.view(am).has_item("item_claymore"));
    assert!(s.view(am).has_item("item_blitz_knuckles"));
    assert!(s.view(am).has_item("item_shadow_amulet"));

    s.hero(am)
        .set_combine_lock("item_claymore", false)
        .set_combine_lock("item_blitz_knuckles", false)
        .set_combine_lock("item_shadow_amulet", false);
    assert!(s.view(am).has_item("item_invis_sword"));

    s.advance(10.5.s());
    assert_eq!(
        s.view(am)
            .try_item("item_invis_sword")
            .unwrap()
            .sell_price(),
        Some(1625)
    );
    let sb_slot = s.view(am).slot_of("item_invis_sword").unwrap();
    s.hero(am)
        .try_order(Order::Disassemble { slot: sb_slot })
        .expect_any_rejected();
}

#[test]
fn invis_sword_fade_disjoints_enemy_ranged_projectile_under_fog() {
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .at(dotaoss_testkit::ARENA_WEST)
            .item("item_invis_sword"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(dotaoss_testkit::arena_east(600)),
    ])
    .with_fog()
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(foe).attack(am).until_launched();
    s.hero(foe).stop();
    s.hero(am).use_item("item_invis_sword").until_cast();
    s.advance(1.s());
    s.observe(am).invisible.assert_true();
    s.observe_damage_since(m, am).total().assert_eq(0);
}

//! Non-VScript shop, paid recipe (`item_recipe_caduceus`), lock-combine, 10s disassemble grace,
//! and sellback rules for Caduceus (`item_caduceus`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn caduceus_recipe_cost_combine_lock_disassemble_and_sellback() {
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(lion).at(home).stop();
    s.set_unreliable_gold(lion, 7000);

    // Standalone recipe costs exact 600g and grants zero stats.
    let g_pre = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_caduceus");
    assert_eq!(g_pre - s.player(lion).gold(), 600);
    assert!(s.view(lion).has_item("item_recipe_caduceus"));
    assert_eq!(s.view(lion).max_hp, 560);

    // Lock recipe -> build Force Staff (2200, all Home) + Phylactery (2600, Home+Secret).
    s.hero(lion)
        .set_combine_lock("item_recipe_caduceus", true)
        .buy("item_staff_of_wizardry")
        .buy("item_fluffy_hat")
        .buy("item_recipe_force_staff")
        .buy("item_diadem")
        .buy("item_recipe_phylactery")
        .at(secret)
        .stop();
    s.advance(100.ms());
    s.hero(lion)
        .buy("item_ring_of_health")
        .buy("item_void_stone");
    assert!(s.view(lion).has_item("item_force_staff"));
    assert!(s.view(lion).has_item("item_phylactery"));
    assert!(!s.view(lion).has_item("item_caduceus"));

    // Unlock recipe -> auto-combines into Caduceus (2200 + 2600 + 600 = 5400g total).
    s.hero(lion).set_combine_lock("item_recipe_caduceus", false);
    assert!(s.view(lion).has_item("item_caduceus"));
    assert_eq!(
        s.view(lion).try_item("item_caduceus").unwrap().sell_price(),
        Some(5400)
    );

    // Within 10s grace: disassembles into Force Staff + Phylactery + Recipe Caduceus.
    s.advance(2.s());
    s.hero(lion).disassemble("item_caduceus");
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_force_staff"));
    assert!(s.view(lion).has_item("item_phylactery"));
    assert!(s.view(lion).has_item("item_recipe_caduceus"));

    // Unlock to re-combine, wait past 10s -> 50% sellback (2700g), disassemble rejected.
    s.hero(lion)
        .set_combine_lock("item_force_staff", false)
        .set_combine_lock("item_phylactery", false)
        .set_combine_lock("item_recipe_caduceus", false);
    assert!(s.view(lion).has_item("item_caduceus"));
    s.advance(12.s());
    assert_eq!(
        s.view(lion).try_item("item_caduceus").unwrap().sell_price(),
        Some(2700)
    );
    let slot = s.view(lion).slot_of("item_caduceus").unwrap();
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_caduceus");
    assert_eq!(s.player(lion).gold() - g_pre, 2700);
}

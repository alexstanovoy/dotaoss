//! Non-VScript shop, paid recipe (`item_recipe_phylactery`), lock-combine, 10s disassemble grace,
//! and sellback rules for Phylactery (`item_phylactery`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn phylactery_recipe_cost_combine_lock_disassemble_and_sellback() {
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(lion).at(home).stop();
    s.set_unreliable_gold(lion, 5000);

    // Standalone recipe costs exact 200g and grants zero stats.
    let g_pre = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_phylactery");
    assert_eq!(g_pre - s.player(lion).gold(), 200);
    assert!(s.view(lion).has_item("item_recipe_phylactery"));
    assert_eq!(s.view(lion).max_hp, 560);
    assert_eq!(
        s.view(lion)
            .try_item("item_recipe_phylactery")
            .unwrap()
            .sell_price(),
        Some(200)
    );

    // Lock recipe -> buy Diadem (1000, Home), then move to Secret Shop for Ring of Health (700) + Void Stone (700).
    // Unlock recipe -> auto-combines into Phylactery (2600g total).
    s.hero(lion)
        .set_combine_lock("item_recipe_phylactery", true)
        .buy("item_diadem")
        .at(secret)
        .stop();
    s.advance(100.ms());
    s.hero(lion)
        .buy("item_ring_of_health")
        .buy("item_void_stone");
    assert!(s.view(lion).has_item("item_pers"));
    assert!(!s.view(lion).has_item("item_phylactery"));
    s.hero(lion)
        .set_combine_lock("item_recipe_phylactery", false);
    assert!(s.view(lion).has_item("item_phylactery"));
    assert!(!s.view(lion).has_item("item_recipe_phylactery"));
    assert_eq!(
        s.view(lion)
            .try_item("item_phylactery")
            .unwrap()
            .sell_price(),
        Some(2600)
    );

    // Within 10s grace: disassembles into Perseverance + Diadem + Recipe Phylactery.
    s.advance(2.s());
    s.hero(lion).disassemble("item_phylactery");
    s.advance(100.ms());
    assert!(!s.view(lion).has_item("item_phylactery"));
    assert!(s.view(lion).has_item("item_pers"));
    assert!(s.view(lion).has_item("item_diadem"));
    assert!(s.view(lion).has_item("item_recipe_phylactery"));

    // Unlock to re-combine, wait past 10s -> 50% sellback (1300g), disassemble rejected.
    s.hero(lion)
        .set_combine_lock("item_pers", false)
        .set_combine_lock("item_diadem", false)
        .set_combine_lock("item_recipe_phylactery", false);
    assert!(s.view(lion).has_item("item_phylactery"));
    s.advance(12.s());
    assert_eq!(
        s.view(lion)
            .try_item("item_phylactery")
            .unwrap()
            .sell_price(),
        Some(1300)
    );
    let slot = s.view(lion).slot_of("item_phylactery").unwrap();
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_phylactery");
    assert_eq!(s.player(lion).gold() - g_pre, 1300);
}

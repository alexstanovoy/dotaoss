//! Non-VScript shop, paid recipe (`item_recipe_blade_mail`), lock-combine, 10s disassemble grace,
//! and sellback rules for Blade Mail (`item_blade_mail`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn blade_mail_recipe_cost_combine_lock_disassemble_and_sellback() {
    let (mut s, [axe]) = TestServer::arena([Seat::rad(HeroId::AXE).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(axe).at(home).stop();
    s.set_unreliable_gold(axe, 5000);

    // Standalone recipe costs 400g and grants zero stats.
    let g_pre = s.player(axe).gold();
    s.hero(axe).buy("item_recipe_blade_mail");
    assert_eq!(g_pre - s.player(axe).gold(), 400);
    assert!(s.view(axe).has_item("item_recipe_blade_mail"));
    assert_eq!(s.view(axe).armor, dotaoss_proto::Fixed::from_int(3));

    // Lock recipe -> buy Broadsword (1000) + Splintmail (950) -> unlock -> Blade Mail (2350g total).
    s.hero(axe)
        .set_combine_lock("item_recipe_blade_mail", true)
        .buy("item_broadsword")
        .buy("item_splintmail");
    assert!(!s.view(axe).has_item("item_blade_mail"));
    s.hero(axe)
        .set_combine_lock("item_recipe_blade_mail", false);
    assert!(s.view(axe).has_item("item_blade_mail"));
    assert_eq!(
        s.view(axe)
            .try_item("item_blade_mail")
            .unwrap()
            .sell_price(),
        Some(2350)
    );

    // Within 10s grace: disassembles into Broadsword + Splintmail + Recipe.
    s.advance(2.s());
    s.hero(axe).disassemble("item_blade_mail");
    s.advance(100.ms());
    assert!(s.view(axe).has_item("item_broadsword"));
    assert!(s.view(axe).has_item("item_splintmail"));
    assert!(s.view(axe).has_item("item_recipe_blade_mail"));

    // Unlock, wait past 10s -> 50% sellback (1175g), disassemble rejected.
    s.hero(axe)
        .set_combine_lock("item_broadsword", false)
        .set_combine_lock("item_splintmail", false)
        .set_combine_lock("item_recipe_blade_mail", false);
    assert!(s.view(axe).has_item("item_blade_mail"));
    s.advance(12.s());
    assert_eq!(
        s.view(axe)
            .try_item("item_blade_mail")
            .unwrap()
            .sell_price(),
        Some(1175)
    );
    let slot = s.view(axe).slot_of("item_blade_mail").unwrap();
    s.hero(axe)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();
    let g_pre = s.player(axe).gold();
    s.hero(axe).sell("item_blade_mail");
    assert_eq!(s.player(axe).gold() - g_pre, 1175);
}

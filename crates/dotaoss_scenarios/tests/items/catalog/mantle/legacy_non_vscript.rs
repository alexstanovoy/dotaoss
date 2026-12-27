//! Non-VScript shop, gold refund, and Null Talisman combine rules for Mantle of Intelligence.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn mantle_shop_cost_refund_and_null_talisman_combine() {
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(home).stop();
    s.set_unreliable_gold(lion, 1000);

    // Exact cost: 140g.
    let g_pre = s.player(lion).gold();
    s.hero(lion).buy("item_mantle");
    assert_eq!(g_pre - s.player(lion).gold(), 140);
    assert!(s.view(lion).has_item("item_mantle"));

    // Within 10s: full 140g refund.
    s.advance(4.s());
    assert_eq!(
        s.view(lion).try_item("item_mantle").unwrap().sell_price(),
        Some(140)
    );
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_mantle");
    assert_eq!(s.player(lion).gold() - g_pre, 140);

    // After 10s: 50% sellback (70g).
    s.hero(lion).buy("item_mantle");
    s.advance(11.s());
    assert_eq!(
        s.view(lion).try_item("item_mantle").unwrap().sell_price(),
        Some(70)
    );
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_mantle");
    assert_eq!(s.player(lion).gold() - g_pre, 70);

    // Combines with Circlet (155) + Null Talisman recipe (210) into Null Talisman (505 total).
    s.set_unreliable_gold(lion, 1000);
    let g_pre = s.player(lion).gold();
    s.hero(lion)
        .buy("item_mantle")
        .buy("item_circlet")
        .buy("item_recipe_null_talisman");
    assert!(s.view(lion).has_item("item_null_talisman"));
    assert!(!s.view(lion).has_item("item_mantle"));
    assert_eq!(g_pre - s.player(lion).gold(), 505);
}

//! Non-VScript Secret Shop enforcement, refund, and Soul Booster combine rules for Point Booster.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn point_booster_secret_shop_refund_and_soul_booster_combine() {
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(lion).at(home).stop();
    s.set_unreliable_gold(lion, 3000);

    // Secret Shop only: rejected at home fountain.
    let g0 = s.player(lion).gold();
    s.hero(lion)
        .try_order(Order::Buy {
            item: item("item_point_booster"),
        })
        .expect_any_rejected();
    assert_eq!(s.player(lion).gold(), g0);

    // Succeeds at Secret Shop for exact 1200g.
    s.hero(lion).at(secret).stop();
    s.advance(100.ms());
    let g_pre = s.player(lion).gold();
    s.hero(lion).buy("item_point_booster");
    assert_eq!(g_pre - s.player(lion).gold(), 1200);
    assert!(s.view(lion).has_item("item_point_booster"));

    // Within 10s: full 1200g refund.
    s.advance(4.s());
    assert_eq!(
        s.view(lion)
            .try_item("item_point_booster")
            .unwrap()
            .sell_price(),
        Some(1200)
    );
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_point_booster");
    assert_eq!(s.player(lion).gold() - g_pre, 1200);

    // After 10s: 50% sellback (600g).
    s.hero(lion).buy("item_point_booster");
    s.advance(11.s());
    assert_eq!(
        s.view(lion)
            .try_item("item_point_booster")
            .unwrap()
            .sell_price(),
        Some(600)
    );
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_point_booster");
    assert_eq!(s.player(lion).gold() - g_pre, 600);

    // Combines with Vitality Booster (1000) + Energy Booster (800) into Soul Booster (3000 total).
    s.set_unreliable_gold(lion, 3500);
    let g_pre = s.player(lion).gold();
    s.hero(lion)
        .buy("item_point_booster")
        .buy("item_vitality_booster")
        .buy("item_energy_booster");
    assert!(s.view(lion).has_item("item_soul_booster"));
    assert_eq!(g_pre - s.player(lion).gold(), 3000);
}

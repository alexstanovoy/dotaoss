//! Non-VScript Secret Shop enforcement, refund, courier purchase, and Soul Booster combine rules
//! for Energy Booster (`item_energy_booster`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn energy_booster_secret_shop_refund_and_soul_booster_combine() {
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
            item: item("item_energy_booster"),
        })
        .expect_any_rejected();
    assert_eq!(s.player(lion).gold(), g0);

    // Succeeds at Secret Shop for exact 800g.
    s.hero(lion).at(secret).stop();
    s.advance(100.ms());
    let g_pre = s.player(lion).gold();
    s.hero(lion).buy("item_energy_booster");
    assert_eq!(g_pre - s.player(lion).gold(), 800);
    assert!(s.view(lion).has_item("item_energy_booster"));

    // Full 800g refund within 10s at Secret Shop.
    s.advance(5.s());
    assert_eq!(
        s.view(lion)
            .try_item("item_energy_booster")
            .unwrap()
            .sell_price(),
        Some(800)
    );
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_energy_booster");
    assert_eq!(s.player(lion).gold() - g_pre, 800);

    // 50% sellback (400g) after 10s.
    s.hero(lion).buy("item_energy_booster");
    s.advance(11.s());
    assert_eq!(
        s.view(lion)
            .try_item("item_energy_booster")
            .unwrap()
            .sell_price(),
        Some(400)
    );
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_energy_booster");
    assert_eq!(s.player(lion).gold() - g_pre, 400);

    // Combines with Point Booster (1200) + Vitality Booster (1000) into Soul Booster (3000 total).
    s.set_unreliable_gold(lion, 3500);
    s.hero(lion).buy("item_energy_booster");
    assert_eq!(
        s.view(lion)
            .try_item("item_energy_booster")
            .unwrap()
            .sell_price(),
        Some(800)
    );
    s.hero(lion).buy("item_point_booster");
    s.hero(lion).buy("item_vitality_booster");
    assert!(s.view(lion).has_item("item_soul_booster"));
    assert_eq!(
        s.view(lion)
            .try_item("item_soul_booster")
            .unwrap()
            .sell_price(),
        Some(3000)
    );
}

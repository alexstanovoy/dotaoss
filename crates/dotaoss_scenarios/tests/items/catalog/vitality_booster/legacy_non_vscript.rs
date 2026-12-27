//! Non-VScript Secret Shop, cost, refund, sellback, courier buy, and disassembly tests for
//! Vitality Booster (`item_vitality_booster`).
//!
//! `dotaoss_testkit` VScript gaps: Secret Shop admission (`NotAtShop`), gold/refund
//! accounting, and `Order::Disassemble`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer, item};

#[test]
fn vitality_booster_secret_shop_cost_refund_sellback_and_courier_purchase() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    let cour = s.courier_unit(lion);
    s.hero(lion).at(home).set_gold(5000);

    s.hero(lion)
        .try_order(Order::Buy {
            item: item("item_vitality_booster"),
        })
        .expect_rejected(RejectReason::NotAtShop);

    let g0 = s.player(lion).gold();
    s.hero(lion).at(secret).buy("item_vitality_booster");
    assert_eq!(g0 - s.player(lion).gold(), 1000);
    assert!(s.view(lion).has_item("item_vitality_booster"));

    let slot = s.view(lion).item_slot("item_vitality_booster");
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // 10 s full refund = 1000 gold.
    s.advance(2.s());
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_vitality_booster");
    assert_eq!(s.player(lion).gold() - g_pre, 1000);

    // Post-10 s sellback = 50% (500 gold).
    s.hero(lion).buy("item_vitality_booster");
    s.advance(11.s());
    let g_pre2 = s.player(lion).gold();
    s.hero(lion).sell("item_vitality_booster");
    assert_eq!(s.player(lion).gold() - g_pre2, 500);

    // Courier at Secret Shop buys Vitality Booster while hero stands at fountain.
    s.hero(lion).at(home);
    s.unit(cour).at(secret);
    s.advance(100.ms());
    let g1 = s.player(lion).gold();
    s.hero(lion).buy("item_vitality_booster");
    assert_eq!(g1 - s.player(lion).gold(), 1000);
    assert!(s.unit_view(cour).has_item("item_vitality_booster"));
}

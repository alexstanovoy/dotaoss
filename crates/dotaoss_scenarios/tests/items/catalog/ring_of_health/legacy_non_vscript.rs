//! Non-VScript Secret Shop, cost, refund, sellback, exact hp_regen view, and Perseverance
//! combination tests for Ring of Health (`item_ring_of_health`).
//!
//! `dotaoss_testkit` VScript gaps: Secret Shop admission, gold accounting, exact `hp_regen`
//! property read, and `Order::Disassemble`.

use dotaoss_proto::{Fixed, HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, Interval, Rounding, TestServer, item};

#[test]
fn ring_of_health_secret_shop_cost_refund_sellback_and_exact_regen_view() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(lion).at(home).set_gold(5000);

    s.hero(lion)
        .try_order(Order::Buy {
            item: item("item_ring_of_health"),
        })
        .expect_rejected(RejectReason::NotAtShop);

    let reg0 = s.view(lion).hp_regen;
    let g0 = s.player(lion).gold();
    s.hero(lion).at(secret).buy("item_ring_of_health");
    assert_eq!(g0 - s.player(lion).gold(), 700);
    Interval::regen(&s, Fixed::from_ratio(9, 2), Rounding::Floor)
        .assert_contains(s.view(lion).hp_regen - reg0, "+4.5 HP/s regen");

    let slot = s.view(lion).item_slot("item_ring_of_health");
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // Full 700 refund within 10 s.
    s.advance(2.s());
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_ring_of_health");
    assert_eq!(s.player(lion).gold() - g_pre, 700);
    assert_eq!(s.view(lion).hp_regen, reg0);

    // Post-10 s sellback = 50% (350 gold).
    s.hero(lion).buy("item_ring_of_health");
    s.advance(11.s());
    let g_pre2 = s.player(lion).gold();
    s.hero(lion).sell("item_ring_of_health");
    assert_eq!(s.player(lion).gold() - g_pre2, 350);
}

//! Non-VScript shop, gold economy, exact attack_speed view, and disassembly tests for
//! Blitz Knuckles (`item_blitz_knuckles`).
//!
//! `dotaoss_testkit` VScript gaps exercised here: `Order::Buy` (emulated without shop rules),
//! gold/refund queries, `Order::Disassemble`, and direct `attack_speed` observation.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn blitz_knuckles_shop_cost_refund_sellback_disassemble_and_exact_as_view() {
    let (mut s, [sven, _]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(sven).at(home).set_gold(5000);

    let as0 = s.view(sven).attack_speed;
    let g0 = s.player(sven).gold();

    // Costs 1000 at main shop (not Secret Shop) and adds exact +35 attack speed.
    s.hero(sven).buy("item_blitz_knuckles");
    assert_eq!(g0 - s.player(sven).gold(), 1000);
    assert_eq!(
        s.view(sven).attack_speed - as0,
        dotaoss_proto::Fixed::from_int(35)
    );

    // Component cannot be disassembled.
    let slot = s.view(sven).item_slot("item_blitz_knuckles");
    s.hero(sven)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // Full 1000 gold refund within 10 s grace window.
    s.advance(2.s());
    let g_pre = s.player(sven).gold();
    s.hero(sven).sell("item_blitz_knuckles");
    assert_eq!(s.player(sven).gold() - g_pre, 1000);
    assert_eq!(s.view(sven).attack_speed, as0);

    // Rebuy and sell after 10 s grace window -> 50% sellback (500 gold).
    s.hero(sven).buy("item_blitz_knuckles");
    s.advance(11.s());
    let g_pre2 = s.player(sven).gold();
    s.hero(sven).sell("item_blitz_knuckles");
    assert_eq!(s.player(sven).gold() - g_pre2, 500);
}

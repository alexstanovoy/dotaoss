//! Non-VScript shop, cost, refund, sellback, and disassembly tests for Splintmail
//! (`item_splintmail`).
//!
//! `dotaoss_testkit` VScript gaps: main-shop purchase validation, gold/refund accounting, and
//! `Order::Disassemble`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn splintmail_shop_cost_refund_sellback_and_non_disassemblable() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(lion).at(home).set_gold(5000);

    let g0 = s.player(lion).gold();
    s.hero(lion).buy("item_splintmail");
    assert_eq!(g0 - s.player(lion).gold(), 950);
    assert!(s.view(lion).has_item("item_splintmail"));

    let slot = s.view(lion).item_slot("item_splintmail");
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // 10 s full refund = 950 gold.
    s.advance(2.s());
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_splintmail");
    assert_eq!(s.player(lion).gold() - g_pre, 950);

    // Post-10 s sellback = 50% (475 gold).
    s.hero(lion).buy("item_splintmail");
    s.advance(11.s());
    let g_pre2 = s.player(lion).gold();
    s.hero(lion).sell("item_splintmail");
    assert_eq!(s.player(lion).gold() - g_pre2, 475);
}

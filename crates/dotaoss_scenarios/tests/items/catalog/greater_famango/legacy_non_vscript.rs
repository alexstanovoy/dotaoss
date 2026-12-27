//! Non-VScript shop unpurchasability, lock-combine, and zero sellback checks for
//! Greater Healing Lotus (`item_greater_famango`).
//!
//! `dotaoss_testkit` VScript gaps: `Order::Buy` rejection assertions, `Order::LockCombine`,
//! and shop gold accounting.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer, item};

#[test]
fn greater_famango_unpurchasable_lock_combine_and_zero_sellback() {
    let (mut s, [tide, _]) = TestServer::fountain_duel(HeroId::TIDEHUNTER, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(tide).at(home).set_gold(5_000);

    // Unpurchasable from shop (`ItemPurchasable = 0`).
    s.hero(tide)
        .try_order(Order::Buy {
            item: item("item_greater_famango"),
        })
        .expect_rejected(RejectReason::UnknownItem);

    // Lock-combining prevents 2x Great Healing Lotus from auto-combining into Greater Healing Lotus.
    s.hero(tide).item("item_great_famango");
    s.hero(tide).set_combine_lock("item_great_famango", true);
    s.hero(tide).item("item_great_famango");
    s.advance(100.ms());
    assert!(!s.view(tide).has_item("item_greater_famango"));
    assert_eq!(s.view(tide).item_charges("item_great_famango"), 2);

    // Unlocking triggers the charge-consuming recipe into Greater Healing Lotus.
    s.hero(tide).set_combine_lock("item_great_famango", false);
    s.advance(100.ms());
    assert!(s.view(tide).has_item("item_greater_famango"));
    assert_eq!(s.view(tide).item_charges("item_greater_famango"), 1);

    // Greater Healing Lotus has 0 gold value (cannot be sold for gold).
    let g0 = s.player(tide).gold();
    s.hero(tide).sell("item_greater_famango");
    assert_eq!(s.player(tide).gold() - g0, 0);
}

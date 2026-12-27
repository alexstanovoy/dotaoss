//! Non-purchasable shop rejection for `item_royale_with_cheese` (the exporter has no shop-rejection
//! reason check; the 3x Greater Healing Lotus + Cheese combine moved to the oracle suite in `mod.rs`).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{TestServer, item};

#[test]
fn royale_with_cheese_is_not_purchasable() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::EARTHSHAKER, HeroId::LION);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(10_000);

    // Block of Cheese cannot be purchased from shop (`ItemPurchasable: 0`).
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_royale_with_cheese"),
        })
        .expect_rejected(RejectReason::UnknownItem);
}

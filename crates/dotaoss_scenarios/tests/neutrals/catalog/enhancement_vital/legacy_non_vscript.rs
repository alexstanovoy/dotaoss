//! Non-VScript shop-rejection tests for Vital Enchantment (`item_enhancement_vital`).

use dotaoss_proto::{HeroId, Order, RejectReason};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{TestServer, item};

#[test]
fn enhancement_vital_unpurchasable_in_shop() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::ANTIMAGE, HeroId::PUDGE);
    s.start_game();
    s.hero(hero).set_gold(10_000);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_enhancement_vital"),
        })
        .expect_rejected(RejectReason::UnknownItem);
}

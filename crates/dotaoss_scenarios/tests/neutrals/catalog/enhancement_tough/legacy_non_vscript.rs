//! Non-VScript shop-rejection and tier-pool tests for Tough Enchantment (`item_enhancement_tough`).

use dotaoss_proto::{HeroId, Order, RejectReason};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{TestServer, item};

#[test]
fn enhancement_tough_unpurchasable_in_shop() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::PUDGE);
    s.start_game();
    s.hero(hero).set_gold(10_000);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_enhancement_tough"),
        })
        .expect_rejected(RejectReason::UnknownItem);
}

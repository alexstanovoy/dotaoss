//! Non-VScript shop stock schedule (16:30 / 990 s unlock), cost (1400), immediate consumption,
//! duplicate-purchase rejection, and dead-hero purchase tests for Aghanim's Shard
//! (`item_aghanims_shard`).
//!
//! `dotaoss_testkit` VScript gaps: shop stock/restock clock, gold accounting, and purchase
//! rejection checks (`OutOfStock`, already-owned upgrade).

use dotaoss_proto::{AbilityId as Ab, HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer, item};

#[test]
fn aghanims_shard_shop_stock_opens_at_990s_costs_1400_and_rejects_second_purchase() {
    let (mut s, [cm, _]) = TestServer::fountain_duel(HeroId::CRYSTAL_MAIDEN, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(cm).at(home).set_gold(5000);

    // Before 15:00 match clock (ItemInitialStockTime = 990 s from -1:30 pre-horn = 15:00):
    // stock is 0, purchase is rejected OutOfStock.
    s.set_game_time(880);
    s.advance(100.ms());
    s.hero(cm)
        .try_order(Order::Buy {
            item: item("item_aghanims_shard"),
        })
        .expect_rejected(RejectReason::OutOfStock);
    assert_eq!(s.view(cm).ability_level(Ab::CRYSTAL_CLONE), None);

    // At 905 s (15:05, past 15:00 unlock): stock opens, costs exact 1400 gold, consumed immediately.
    s.set_game_time(905);
    s.advance(100.ms());
    let g0 = s.player(cm).gold();
    s.hero(cm).buy("item_aghanims_shard");
    assert_eq!(g0 - s.player(cm).gold(), 1400);
    assert!(!s.view(cm).has_item("item_aghanims_shard"));
    assert_eq!(s.view(cm).ability_level(Ab::CRYSTAL_CLONE), Some(1));

    // Buying a second Shard once already upgraded is refused even after restock time (1 s).
    s.advance(3.s());
    s.hero(cm)
        .try_order(Order::Buy {
            item: item("item_aghanims_shard"),
        })
        .expect_any_rejected();
}

#[test]
fn aghanims_shard_can_be_purchased_while_dead_and_persists_on_respawn() {
    let (mut s, [cm, foe]) = TestServer::fountain_duel(HeroId::CRYSTAL_MAIDEN, HeroId::PUDGE);
    s.start_game();
    s.set_game_time(1000);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(cm).at(home).set_gold(5000);
    s.hero(foe).destroy(cm);
    s.wait_death(cm);

    let g0 = s.player(cm).gold();
    s.hero(cm).buy("item_aghanims_shard");
    assert_eq!(g0 - s.player(cm).gold(), 1400);

    s.hero(cm).respawn();
    s.advance(200.ms());
    assert_eq!(s.view(cm).ability_level(Ab::CRYSTAL_CLONE), Some(1));
}

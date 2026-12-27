//! Non-VScript shop-restriction and stack-cap tests for Forager's Health (`item_foragers_health`).
//!
//! Kept separate because `Order::Buy`, `RejectReason` assertions, and unsellable checks are
//! outside VScript oracle export.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{TestServer, item};

#[test]
fn foragers_health_unbuyable_unsellable_and_stack_cap_five() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::AXE);
    s.start_game();
    s.hero(hero).set_gold(5_000);

    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_foragers_health"),
        })
        .expect_rejected(RejectReason::UnknownItem);

    // Grant 6 -> first slot caps at 5 charges, 6th overflows into second slot with 1 charge.
    for _ in 0..6 {
        s.hero(hero).item("item_foragers_health");
    }
    assert_eq!(
        s.view(hero).item_in(ItemSlot::of::<0>()).unwrap().charges,
        Some(5)
    );
    assert_eq!(
        s.view(hero).item_in(ItemSlot::of::<1>()).unwrap().charges,
        Some(1)
    );

    // Unsellable even in fountain.
    s.hero(hero)
        .try_order(Order::Sell {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::Unsellable);
}

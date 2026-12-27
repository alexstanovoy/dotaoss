//! Shop stock, stack cap, and sellback tests for `item_enchanted_mango` (uses `Order::Buy` / gold reads).

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer, item};

#[test]
fn enchanted_mango_shop_cost_stock_4_restock_120s_stack_cap_3_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::LION, HeroId::EARTHSHAKER);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(1000);

    // Initial stock is 4; each costs 65 gold; stack limit is 3 (4th overflows into second slot).
    for _ in 0..3 {
        let g0 = s.player(hero).gold();
        s.hero(hero).buy("item_enchanted_mango");
        assert_eq!(g0 - s.player(hero).gold(), 65);
    }
    assert_eq!(s.view(hero).item_charges("item_enchanted_mango"), 3);
    assert_eq!(
        s.view(hero)
            .try_item("item_enchanted_mango")
            .unwrap()
            .sell_price(),
        Some(195)
    );

    // 4th Mango buys into a separate slot (stack max 3) and exhausts stock (initial=4, max=4).
    s.hero(hero).buy("item_enchanted_mango");
    assert_eq!(
        s.view(hero).item_in(ItemSlot::of::<0>()).unwrap().charges,
        Some(3)
    );
    assert_eq!(
        s.view(hero).item_in(ItemSlot::of::<1>()).unwrap().charges,
        Some(1)
    );
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_enchanted_mango"),
        })
        .expect_rejected(RejectReason::OutOfStock);

    // After 11s, 3-stack sells at 50% (floor(195/2) = 97).
    s.advance(11.s());
    assert_eq!(
        s.view(hero)
            .item_in(ItemSlot::of::<0>())
            .unwrap()
            .sell_price(),
        Some(97)
    );
    s.hero(hero).sell_slot(ItemSlot::of::<0>());

    // After 120s total from first buy, 1 stock restocks so buying succeeds again!
    s.advance(110.s());
    s.hero(hero).buy("item_enchanted_mango");
    assert_eq!(
        s.view(hero).item_in(ItemSlot::of::<1>()).unwrap().charges,
        Some(2)
    );
}

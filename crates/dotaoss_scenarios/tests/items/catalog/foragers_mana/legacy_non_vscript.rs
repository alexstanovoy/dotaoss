//! Non-VScript shop-rejection, unsellable, and `5`-charge stack-cap coverage for Forager's Mana
//! (`item_foragers_mana`).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

#[test]
fn foragers_mana_unpurchasable_unsellable_and_stack_cap_five() {
    let (mut s, [pudge, _foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(home).set_gold(3000);

    // Unpurchasable from shop.
    s.hero(pudge)
        .try_order(Order::Buy {
            item: item("item_foragers_mana"),
        })
        .expect_rejected(RejectReason::UnknownItem);

    // Stacks up to 5 charges (ItemStackableMax = 5); 6th spawns a second stack; unsellable.
    for _ in 0..5 {
        s.hero(pudge).item("item_foragers_mana");
    }
    assert_eq!(s.view(pudge).item_charges("item_foragers_mana"), 5);
    assert_eq!(
        s.view(pudge)
            .try_item("item_foragers_mana")
            .unwrap()
            .sell_price(),
        None
    );

    s.hero(pudge).item("item_foragers_mana");
    let view = s.view(pudge);
    let stacks: Vec<_> = (0..6u8)
        .filter_map(|i| view.item_in(dotaoss_proto::ItemSlot::new(i).expect("slot")))
        .filter(|it| it.id == item("item_foragers_mana"))
        .map(|it| it.charges)
        .collect();
    assert_eq!(stacks, vec![Some(5), Some(1)]);
}

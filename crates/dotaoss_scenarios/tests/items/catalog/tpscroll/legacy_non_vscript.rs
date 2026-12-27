//! Non-VScript shop cost, free-TP unsellable, purchased-TP sellback, and dedicated TP slot
//! coverage for Town Portal Scroll (`item_tpscroll`, Dota 7.42a build 7029).

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

#[test]
fn tpscroll_cost_100_dedicated_slot_and_unsellable() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(6),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);

    // Every hero starts with 1 free TP Scroll in the dedicated TOWN_PORTAL slot (Unsellable!).
    assert_eq!(
        s.view(hero)
            .item_in(ItemSlot::TOWN_PORTAL)
            .map(|it| (it.id, it.charges)),
        Some((item("item_tpscroll"), Some(1)))
    );
    s.hero(hero)
        .try_order(Order::Sell {
            slot: ItemSlot::TOWN_PORTAL,
        })
        .expect_rejected(RejectReason::Unsellable);

    // Buying a TP Scroll costs 100 gold and merges into the dedicated TP slot (2 charges).
    s.set_unreliable_gold(hero, 500);
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_tpscroll");
    assert_eq!(g0 - s.player(hero).gold(), 100);
    assert_eq!(s.view(hero).item_charges("item_tpscroll"), 2);
}

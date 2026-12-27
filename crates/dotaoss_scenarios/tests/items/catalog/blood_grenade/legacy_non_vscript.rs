//! Non-VScript shop stock, restock, stack cap, and sellback coverage for Blood Grenade
//! (`item_blood_grenade`, Dota 7.42a build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn blood_grenade_shop_cost_50_stock_2_of_3_restock_150s_stack_max_2_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 500);

    // Initial stock is 2, max stock is 3.
    let st0 = s
        .view_of(hero)
        .stock_of(Team::Radiant, item("item_blood_grenade"))
        .unwrap();
    assert_eq!((st0.left, dotaoss_core::stock_max(st0.item)), (2, Some(3)));

    // Buy both stocked grenades (50 gold each = 100 total) -> 1 stack of 2 charges!
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_blood_grenade")
        .buy("item_blood_grenade");
    assert_eq!(g0 - s.player(hero).gold(), 100);
    assert_eq!(s.view(hero).item_charges("item_blood_grenade"), 2);

    // 3rd purchase rejected OutOfStock until 150s restock timer elapses.
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_blood_grenade"),
        })
        .expect_rejected(RejectReason::OutOfStock);

    // Advance 151s -> stock restocks to 1; buying 3rd grenade opens a 2nd slot (ItemStackableMax = 2).
    s.advance(151.s());
    let st1 = s
        .view_of(hero)
        .stock_of(Team::Radiant, item("item_blood_grenade"))
        .unwrap();
    assert_eq!(st1.left, 1);
    s.hero(hero).buy("item_blood_grenade");
    let grenade_slots = s
        .view(hero)
        .items
        .iter()
        .flatten()
        .filter(|it| it.id == item("item_blood_grenade"))
        .count();
    assert_eq!(grenade_slots, 2);

    // Sellback after 10s on 2-stack (cost 100) pays 50% = 50 gold.
    s.advance(11.s());
    let before_sell = s.player(hero).gold();
    s.hero(hero).sell("item_blood_grenade");
    assert_eq!(s.player(hero).gold() - before_sell, 50);
}

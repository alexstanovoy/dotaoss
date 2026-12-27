//! Non-VScript shop, Tier 1 Madstone crafting, and Dormant Curio leap-distance scaling coverage
//! for Tumbler's Toy (`item_pogo_stick`, Tier 1 neutral).

use dotaoss_core::{NEUTRAL_CRAFTING, neutral_artifact_tier};
use dotaoss_proto::{Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

#[test]
fn pogo_stick_unpurchasable_tier1_craft_and_curio_leap_distance() {
    let pogo = item("item_pogo_stick");
    assert_eq!(neutral_artifact_tier(pogo), Some(1));
    assert_eq!(NEUTRAL_CRAFTING.tiers[0].start_seconds, 0);
    assert_eq!(NEUTRAL_CRAFTING.tiers[0].craft_cost, 6);

    // 1. Unpurchasable from shop.
    let (mut s, [pudge, _foe]) = TestServer::arena([
        Seat::rad(Hero::PUDGE).neutral(1, "item_pogo_stick", None),
        Seat::dire(Hero::SVEN).east(1500),
    ])
    .neutral_items(true)
    .passive()
    .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(home).set_gold(5000);
    s.hero(pudge)
        .try_order(Order::Buy { item: pogo })
        .expect_rejected(RejectReason::UnknownItem);

    // 2. Dormant Curio (+30%) scales leap_distance from 350u -> 455u.
    let measure_leap = |curio: bool| -> i32 {
        let seat = if curio {
            Seat::rad(Hero::PUDGE).neutral_curio(1, "item_pogo_stick", None)
        } else {
            Seat::rad(Hero::PUDGE).neutral(1, "item_pogo_stick", None)
        };
        let (mut sc, [p, _]) = TestServer::arena([seat, Seat::dire(Hero::SVEN).east(1500)])
            .facing_each_other()
            .neutral_items(true)
            .passive()
            .build();
        let x0 = sc.view(p).pos.x.to_int();
        sc.hero(p).use_neutral().until_cast();
        sc.wait_forced_move_end(p);
        sc.view(p).pos.x.to_int() - x0
    };
    let (bare, curio) = (measure_leap(false), measure_leap(true));
    assert!((340..=360).contains(&bare), "bare 350u leap: {bare}");
    assert!((445..=465).contains(&curio), "curio 455u leap: {curio}");
}

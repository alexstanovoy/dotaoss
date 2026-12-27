//! Non-VScript shop, Madstone crafting, and Dormant Curio scaling coverage for Ceremonial Robe
//! (`item_ceremonial_robe`, Tier 3 neutral). The creep-aura half moved to
//! `ceremonial_robe_aura_lowers_enemy_lane_creep_magic_resistance`. Testkit gaps: shop orders and
//! gold do not export, and `Seat::neutral_curio` exports without its Curio (live reads `322`).

use dotaoss_core::{NEUTRAL_CRAFTING, neutral_artifact_tier};
use dotaoss_proto::{DamageKind, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

#[test]
fn ceremonial_robe_unpurchasable_tier3_craft_and_curio_scaling() {
    let robe = item("item_ceremonial_robe");
    assert_eq!(neutral_artifact_tier(robe), Some(3));
    assert_eq!(NEUTRAL_CRAFTING.tiers[2].start_seconds, 1800);
    assert_eq!(NEUTRAL_CRAFTING.tiers[2].craft_cost, 10);

    // 1. Cannot be bought from shop.
    let (mut s, [bearer, _foe]) = TestServer::arena([
        Seat::rad(Hero::PUDGE).neutral(3, "item_ceremonial_robe", None),
        Seat::dire(Hero::PUDGE).east(1500),
    ])
    .neutral_items(true)
    .passive()
    .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(bearer).at(home).set_gold(5000);
    s.hero(bearer)
        .try_order(Order::Buy { item: robe })
        .expect_rejected(RejectReason::UnknownItem);

    // 2. Dormant Curio (+30%) scales Ceremonial Robe MR cut from -10% to -13%
    //    (400 * 0.73 * 1.13 = 329.96 -> 330 vs 321..=322 bare).
    let (mut sc, [cb, cfoe]) = TestServer::arena([
        Seat::rad(Hero::PUDGE).neutral_curio(3, "item_ceremonial_robe", None),
        Seat::dire(Hero::PUDGE).east(200).item("item_heart"),
    ])
    .neutral_items(true)
    .passive()
    .build();
    sc.advance(0.3.s());
    let ev = sc.measure(cfoe, |s| {
        s.hero(cb).hit(cfoe, 400, DamageKind::Magical);
        s.advance(0.1.s());
    });
    assert_eq!(ev.damaged(cfoe).total(), 330);
}

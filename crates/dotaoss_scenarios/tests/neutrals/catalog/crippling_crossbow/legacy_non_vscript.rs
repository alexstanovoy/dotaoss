//! Non-VScript shop, Tier 2 Madstone crafting, and Dormant Curio scaling coverage for Crippling
//! Crossbow (`item_crippling_crossbow`, Tier 2 neutral). The creep-target half moved to
//! `crippling_crossbow_can_target_enemy_lane_creep`. Testkit gaps: shop orders and the Curio
//! (`Seat::neutral_curio` exports without it) do not reach live Dota.

use dotaoss_core::{NEUTRAL_CRAFTING, neutral_artifact_tier};
use dotaoss_proto::{Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

#[test]
fn crippling_crossbow_unpurchasable_tier2_craft_and_curio_heal_cut() {
    let xbow = item("item_crippling_crossbow");
    assert_eq!(neutral_artifact_tier(xbow), Some(2));
    assert_eq!(NEUTRAL_CRAFTING.tiers[1].start_seconds, 900);
    assert_eq!(NEUTRAL_CRAFTING.tiers[1].craft_cost, 10);

    // 1. Unpurchasable (the creep-target half moved to `crippling_crossbow_can_target_enemy_lane_creep`).
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(Hero::LINA).neutral(2, "item_crippling_crossbow", None),
        Seat::dire(Hero::PUDGE).east(1500),
    ])
    .neutral_items(true)
    .passive()
    .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(lina).at(home).set_gold(5000);
    s.hero(lina)
        .try_order(Order::Buy { item: xbow })
        .expect_rejected(RejectReason::UnknownItem);

    // 2. Dormant Curio (+30%) scales heal_reduce from 40% -> 52% (Mekansm 250 -> 120 vs 150 bare).
    let heal_with = |curio: bool| -> i32 {
        let seat = if curio {
            Seat::rad(Hero::LINA).neutral_curio(2, "item_crippling_crossbow", None)
        } else {
            Seat::rad(Hero::LINA).neutral(2, "item_crippling_crossbow", None)
        };
        let (mut sc, [r, d]) = TestServer::arena([
            seat,
            Seat::dire(Hero::PUDGE)
                .east(300)
                .pools(40, 100)
                .item("item_mekansm")
                .passive(),
        ])
        .neutral_items(true)
        .passive()
        .build();
        sc.hero(r)
            .use_neutral_on(d)
            .until_effect(d, Ef::CRIPPLING_CROSSBOW);
        sc.measure(d, |s| {
            s.hero(d).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(d)
        .total()
    };
    assert_eq!((heal_with(false), heal_with(true)), (150, 120));
}

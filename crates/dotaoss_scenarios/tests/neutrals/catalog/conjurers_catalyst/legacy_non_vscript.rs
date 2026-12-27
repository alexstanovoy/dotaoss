//! Non-VScript shop, Tier 4 Madstone crafting, and Dormant Curio scaling coverage for Conjurer's
//! Catalyst (`item_conjurers_catalyst`, Tier 4 neutral). The creep-overload half moved to
//! `conjurers_catalyst_creep_overload_uses_creep_tier_blast_damage`. Testkit gaps: shop orders do
//! not export, and `Seat::neutral_curio` exports without its Curio (live reads `59`, not `76`).

use dotaoss_core::{NEUTRAL_CRAFTING, neutral_artifact_tier};
use dotaoss_proto::{Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

#[test]
fn conjurers_catalyst_unpurchasable_tier4_craft_and_curio_scaling() {
    let cat = item("item_conjurers_catalyst");
    assert_eq!(neutral_artifact_tier(cat), Some(4));
    assert_eq!(NEUTRAL_CRAFTING.tiers[3].start_seconds, 3000);
    assert_eq!(NEUTRAL_CRAFTING.tiers[3].craft_cost, 14);
    assert_eq!(NEUTRAL_CRAFTING.tiers[3].recraft_increment, Some(6));

    // 1. Unpurchasable.
    let (mut s, [lina, _foe]) = TestServer::arena([
        Seat::rad(Hero::LINA)
            .item("item_dagon")
            .neutral(4, "item_conjurers_catalyst", None),
        Seat::dire(Hero::PUDGE).east(250).item("item_heart"),
    ])
    .neutral_items(true)
    .passive()
    .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(lina).at(home).set_gold(5000);
    s.hero(lina)
        .try_order(Order::Buy { item: cat })
        .expect_rejected(RejectReason::UnknownItem);

    // 2. Dormant Curio (+30%) scales the hero-tier blast by 1.3 (2 blasts: 59 bare -> 76 with Curio).
    let run = |curio: bool| -> i32 {
        let seat = if curio {
            Seat::rad(Hero::LINA).item("item_dagon").neutral_curio(
                4,
                "item_conjurers_catalyst",
                None,
            )
        } else {
            Seat::rad(Hero::LINA)
                .item("item_dagon")
                .neutral(4, "item_conjurers_catalyst", None)
        };
        let (mut sc, [c, f1, f2]) = TestServer::arena([
            seat,
            Seat::dire(Hero::PUDGE).east(200).item("item_heart"),
            Seat::dire(Hero::PUDGE).east(350).item("item_heart"),
        ])
        .neutral_items(true)
        .passive()
        .build();
        sc.measure(f2, |s| {
            s.hero(c).use_item_on("item_dagon", f1).until_cast();
            s.advance(0.4.s());
        })
        .damaged(f2)
        .by_item("item_conjurers_catalyst")
        .total()
    };
    let (bare, curio) = (run(false), run(true));
    assert_eq!((bare, curio), (59, 76));
}

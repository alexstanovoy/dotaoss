//! Non-VScript shop, Tier 2 Madstone crafting, and Dormant Curio scaling coverage for Defiant
//! Shell (`item_defiant_shell`, Tier 2 neutral).

use dotaoss_core::{NEUTRAL_CRAFTING, neutral_artifact_tier};
use dotaoss_proto::{Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

#[test]
fn defiant_shell_unpurchasable_tier2_craft_and_curio_counter_scaling() {
    let shell = item("item_defiant_shell");
    assert_eq!(neutral_artifact_tier(shell), Some(2));
    assert_eq!(NEUTRAL_CRAFTING.tiers[1].start_seconds, 900);
    assert_eq!(NEUTRAL_CRAFTING.tiers[1].craft_cost, 10);

    // 1. Unpurchasable from shop.
    let (mut s, [defender, _foe]) = TestServer::arena([
        Seat::rad(Hero::PUDGE).neutral(2, "item_defiant_shell", None),
        Seat::dire(Hero::SVEN).east(1500),
    ])
    .neutral_items(true)
    .passive()
    .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(defender).at(home).set_gold(5000);
    s.hero(defender)
        .try_order(Order::Buy { item: shell })
        .expect_rejected(RejectReason::UnknownItem);

    // 2. Dormant Curio (+30%) scales counter_damage from 80% -> 104% (strictly higher counter dmg).
    let measure = |curio: bool| -> i32 {
        let seat = if curio {
            Seat::rad(Hero::PUDGE)
                .neutral_curio(2, "item_defiant_shell", None)
                .item("item_broadsword")
        } else {
            Seat::rad(Hero::PUDGE)
                .neutral(2, "item_defiant_shell", None)
                .item("item_broadsword")
        };
        let (mut sc, [def, atk]) = TestServer::arena([seat, Seat::dire(Hero::LINA).east(120)])
            .seed(1)
            .neutral_items(true)
            .passive()
            .build();
        sc.measure(atk, |s| {
            s.hero(atk).attack(def).until_hit_on(def);
            s.hero(atk).stop();
            s.advance(0.15.s());
        })
        .damaged(atk)
        .total()
    };
    let (bare, curio) = (measure(false), measure(true));
    // Pudge (70..=76 + 15 Broadsword = 85..=91) vs ranged Lina (3.5 armor -> 0.8264, no melee block):
    // bare 80% -> 56..=61; curio 104% -> 73..=79.
    assert!((55..=62).contains(&bare), "bare 80% counter: {bare}");
    assert!((72..=80).contains(&curio), "curio 104% counter: {curio}");
}

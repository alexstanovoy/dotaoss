//! Non-VScript shop and Tier 4 neutral enchantment pool coverage for Timeless Enchantment
//! (`item_enhancement_timeless`).

use dotaoss_core::{NEUTRAL_CRAFTING, neutral_enchantment_level};
use dotaoss_proto::{Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::item;

#[test]
fn timeless_unpurchasable_tier4_enchantment_pool_and_swap_removal() {
    let tl = item("item_enhancement_timeless");
    assert_eq!(neutral_enchantment_level(1, tl), None);
    assert_eq!(neutral_enchantment_level(2, tl), None);
    assert_eq!(neutral_enchantment_level(3, tl), None);
    assert_eq!(neutral_enchantment_level(4, tl), Some(1));
    assert_eq!(NEUTRAL_CRAFTING.tiers[3].start_seconds, 3000);
    assert_eq!(NEUTRAL_CRAFTING.tiers[3].craft_cost, 14);

    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(Hero::LINA)
            .item("item_dagon")
            .neutral(4, "item_fallen_sky", Some(tl)),
        Seat::dire(Hero::PUDGE).east(300).item("item_heart"),
    ])
    .neutral_items(true)
    .passive()
    .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(lina).at(home).set_gold(5000);
    s.hero(lina)
        .try_order(Order::Buy { item: tl })
        .expect_rejected(RejectReason::UnknownItem);
    s.hero(lina).at(ARENA_WEST).stop();

    // Verify spell amp active (322), then swap neutral enchantment to Fleetfooted -> drops to 292.
    let dmg_tl = s
        .measure(foe, |s| {
            s.hero(lina).use_item_on("item_dagon", foe).until_cast();
            s.advance(0.1.s());
        })
        .damaged(foe)
        .by_item("item_dagon")
        .total();
    assert!((321..=322).contains(&dmg_tl), "Timeless Dagon: {dmg_tl}");

    s.hero(lina).refresh_hero(true, true).equip_neutral(
        4,
        "item_fallen_sky",
        Some(item("item_enhancement_fleetfooted")),
        false,
    );
    let dmg_plain = s
        .measure(foe, |s| {
            s.hero(lina).use_item_on("item_dagon", foe).until_cast();
            s.advance(0.1.s());
        })
        .damaged(foe)
        .by_item("item_dagon")
        .total();
    assert_eq!(dmg_plain, 292);
}

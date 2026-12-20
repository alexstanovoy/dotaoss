//! Non-VScript Madstone Global tier availability checks for Quickened
//! (`item_enhancement_quickened`).

use dotaoss_core::{NEUTRAL_CRAFTING, neutral_enchantment_level};
use dotaoss_testkit::item;

#[test]
fn enhancement_quickened_is_global_at_tiers_1_2_and_3() {
    let quickened = item("item_enhancement_quickened");
    assert_eq!(neutral_enchantment_level(1, quickened), Some(1));
    assert_eq!(neutral_enchantment_level(2, quickened), Some(2));
    assert_eq!(neutral_enchantment_level(3, quickened), Some(3));
    assert_eq!(neutral_enchantment_level(4, quickened), None);

    for tier in NEUTRAL_CRAFTING.tiers.iter().take(3) {
        assert!(tier.enchantments.global.iter().any(|e| e.item == quickened));
    }
    assert!(
        !NEUTRAL_CRAFTING.tiers[3]
            .enchantments
            .global
            .iter()
            .any(|e| e.item == quickened)
    );
}

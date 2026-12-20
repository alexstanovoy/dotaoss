//! Non-VScript Madstone tier & attribute-pool checks for Nimble (`item_enhancement_nimble`).

use dotaoss_core::{NEUTRAL_CRAFTING, neutral_enchantment_level};
use dotaoss_testkit::item;

#[test]
fn enhancement_nimble_is_agility_only_at_tiers_2_and_3() {
    let nimble = item("item_enhancement_nimble");
    assert_eq!(neutral_enchantment_level(1, nimble), None);
    assert_eq!(neutral_enchantment_level(2, nimble), Some(1));
    assert_eq!(neutral_enchantment_level(3, nimble), Some(2));
    assert_eq!(neutral_enchantment_level(4, nimble), None);

    for tier_idx in [1usize, 2usize] {
        let ench = &NEUTRAL_CRAFTING.tiers[tier_idx].enchantments;
        assert!(ench.agility.iter().any(|e| e.item == nimble));
        assert!(!ench.strength.iter().any(|e| e.item == nimble));
        assert!(!ench.intelligence.iter().any(|e| e.item == nimble));
        assert!(!ench.universal.iter().any(|e| e.item == nimble));
        assert!(!ench.global.iter().any(|e| e.item == nimble));
    }
}

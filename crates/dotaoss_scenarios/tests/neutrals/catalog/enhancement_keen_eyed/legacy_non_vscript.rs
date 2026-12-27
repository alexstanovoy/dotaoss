//! Non-VScript Tier 2 L1 & Tier 3 L2 enchantment metadata and recraft removal tests for
//! Keen-Eyed (`item_enhancement_keen_eyed`).
//!
//! `dotaoss_testkit` VScript gaps: neutral enchantment tier-level catalog lookup and
//! `Order::CraftNeutral` recrafting.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn enhancement_keen_eyed_tier2_l1_tier3_l2_metadata_and_recraft_restores_max_mana() {
    let keen = item("item_enhancement_keen_eyed");
    assert_eq!(dotaoss_core::neutral_enchantment_level(1, keen), None);
    assert_eq!(dotaoss_core::neutral_enchantment_level(2, keen), Some(1));
    assert_eq!(dotaoss_core::neutral_enchantment_level(3, keen), Some(2));
    assert_eq!(dotaoss_core::neutral_enchantment_level(4, keen), None);

    let (mut s, [rad, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(3, "item_idol_of_screeauk", Some(keen)),
        Seat::dire(HeroId::TIDEHUNTER).east(1500),
    ])
    .seed(1)
    .passive()
    .build();

    assert_eq!(s.view(rad).max_mana, 260);

    // Recrafting at Tier 4 replaces Keen-Eyed and restores full max mana!
    s.set_game_time(3000);
    s.hero(rad).madstone(14);
    let (_, _, enchs) = s.session(rad).my_neutral_offer().expect("T4 offer");
    let pick = enchs
        .iter()
        .position(|e| e.item != item("item_enhancement_feverish"))
        .unwrap();
    s.hero(rad).craft_neutral(0, pick as u8);
    s.advance(100.ms());
    assert!(s.view(rad).max_mana >= 303);
}

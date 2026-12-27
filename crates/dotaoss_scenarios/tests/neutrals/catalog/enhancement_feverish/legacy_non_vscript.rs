//! Non-VScript Tier 4 enchantment metadata and recraft removal tests for Feverish
//! (`item_enhancement_feverish`).
//!
//! `dotaoss_testkit` VScript gaps: neutral enchantment tier-level catalog lookup and
//! `Order::CraftNeutral` recrafting.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn enhancement_feverish_tier4_level1_and_recraft_restores_full_max_mana() {
    let fav = item("item_enhancement_feverish");
    assert_eq!(dotaoss_core::neutral_enchantment_level(3, fav), None);
    assert_eq!(dotaoss_core::neutral_enchantment_level(4, fav), Some(1));

    let (mut s, [rad, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(4, "item_flicker", Some(fav)),
        Seat::dire(HeroId::TIDEHUNTER).east(1500),
    ])
    .seed(1)
    .passive()
    .build();

    assert_eq!(s.view(rad).max_mana, 242);

    // Recrafting Tier 4 with a non-Feverish enchantment restores 100% max mana (303).
    s.set_game_time(3900);
    s.hero(rad).madstone(100);
    let (_, _, enchs) = s.session(rad).my_neutral_offer().expect("T4 offer");
    let pick = enchs.iter().position(|e| e.item != fav).unwrap();
    s.hero(rad).craft_neutral(0, pick as u8);
    s.advance(100.ms());
    assert!(s.view(rad).max_mana >= 303);
}

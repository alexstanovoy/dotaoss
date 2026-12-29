//! Non-VScript Tier 4 enchantment metadata and recraft removal tests for Fleetfooted
//! (`item_enhancement_fleetfooted`).
//!
//! `dotaoss_testkit` VScript gaps: neutral enchantment tier-level catalog lookup and
//! `Order::CraftNeutral` recrafting.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

use dotaoss_scenarios::helpers::fx;

#[test]
fn enhancement_fleetfooted_tier4_level1_and_recraft_falls_back_to_boots_ms() {
    let fleet = item("item_enhancement_fleetfooted");
    assert_eq!(dotaoss_core::neutral_enchantment_level(3, fleet), None);
    assert_eq!(dotaoss_core::neutral_enchantment_level(4, fleet), Some(1));

    let (mut s, [rad, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item("item_boots")
            .neutral(4, "item_flicker", Some(fleet)),
        Seat::dire(HeroId::TIDEHUNTER).east(1500),
    ])
    .seed(1)
    .passive()
    .build();

    // Advance through Tier 1-4 crafts before equipping Fleetfooted so the next offer is a Tier 4 recraft.
    s.set_game_time(3900);
    s.hero(rad).madstone(100);
    for _ in 0..4 {
        s.hero(rad).craft_neutral(0, 0);
    }
    s.hero(rad)
        .equip_neutral(4, "item_flicker", Some(fleet), false);
    assert_eq!(s.view(rad).move_speed, fx(405));

    // Recrafting away from Fleetfooted drops MS to base 290 + Boots 45 = 335!
    s.hero(rad).madstone(100);
    let (_, _, enchs) = s.session(rad).my_neutral_offer().expect("T4 offer");
    let pick = enchs.iter().position(|e| e.item != fleet).unwrap();
    s.hero(rad).craft_neutral(0, pick as u8);
    s.advance(100.ms());
    assert_eq!(s.view(rad).move_speed, fx(335));
}

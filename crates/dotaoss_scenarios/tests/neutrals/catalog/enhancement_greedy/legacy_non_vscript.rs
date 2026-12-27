//! Non-VScript Tier 3 enchantment metadata, `+80` GPM economy verification, death persistence,
//! and recraft removal tests for Greedy (`item_enhancement_greedy`).
//!
//! `dotaoss_testkit` VScript gaps: player gold observation property, neutral enchantment
//! tier-level catalog lookup, and `Order::CraftNeutral` recrafting.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn enhancement_greedy_tier3_80_gpm_persists_while_dead_and_stops_on_recraft() {
    let greedy = item("item_enhancement_greedy");
    assert_eq!(dotaoss_core::neutral_enchantment_level(2, greedy), None);
    assert_eq!(dotaoss_core::neutral_enchantment_level(3, greedy), Some(1));

    let (mut s, [rad, control]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(3, "item_idol_of_screeauk", Some(greedy)),
        Seat::dire(HeroId::LION).east(1800).neutral(
            3,
            "item_idol_of_screeauk",
            Some(item("item_enhancement_alert")),
        ),
    ])
    .at_game_time(1800)
    .seed(1)
    .passive()
    .build();

    let bonus_gold_over = |s: &mut TestServer, dur: std::time::Duration| -> i32 {
        let (r0, c0) = (s.player(rad).gold(), s.player(control).gold());
        s.advance(dur);
        (s.player(rad).gold() - r0) - (s.player(control).gold() - c0)
    };

    // Exact +80 GPM over 60 s!
    assert_eq!(bonus_gold_over(&mut s, 60.s()), 80);

    // Continues granting +80 GPM while dead!
    s.hero(rad).suicide();
    assert_eq!(bonus_gold_over(&mut s, 60.s()), 80);
    s.hero(rad).respawn();

    // Replacing Greedy at Tier 4 stops bonus GPM and removes +200 mana / -70 dmg!
    s.set_game_time(3000);
    s.hero(rad).madstone(14);
    let (_, _, enchs) = s.session(rad).my_neutral_offer().expect("T4 offer");
    let pick = enchs.iter().position(|e| e.item != greedy).unwrap();
    s.hero(rad).craft_neutral(0, pick as u8);
    s.advance(100.ms());
    assert_eq!(bonus_gold_over(&mut s, 60.s()), 0);
}

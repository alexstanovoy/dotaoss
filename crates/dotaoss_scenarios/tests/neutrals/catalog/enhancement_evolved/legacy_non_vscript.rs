//! Tier 4 global Madstone offer-pool tests for Evolved (`item_enhancement_evolved`):
//! offered to ALL four primary attribute types in Tier 4 (`50:00`).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

#[test]
fn enhancement_evolved_offered_globally_to_all_primary_attributes_in_tier4() {
    for hero in [
        HeroId::PUDGE,
        HeroId::SNIPER,
        HeroId::LION,
        HeroId::DEATH_PROPHET,
    ] {
        let (mut s, [rad, _dire]) = TestServer::arena([Seat::rad(hero), Seat::dire(HeroId::LION)])
            .at_game_time(51 * 60)
            .seed(42)
            .build();
        s.hero(rad).madstone(40);
        for _ in 0..3 {
            let _ = s.session(rad).my_neutral_offer().expect("neutral offer");
            s.hero(rad).craft_neutral(0, 0);
        }
        let (_, _, enchs) = s.session(rad).my_neutral_offer().expect("T4 offer");
        assert!(
            enchs
                .iter()
                .any(|e| e.item == item("item_enhancement_evolved")),
            "{hero:?} must be offered global T4 Evolved enchantment"
        );
    }
}

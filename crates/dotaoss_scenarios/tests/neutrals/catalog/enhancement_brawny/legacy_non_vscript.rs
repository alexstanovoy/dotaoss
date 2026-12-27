//! Madstone Tier 1–3 offer-pool membership tests for Brawny (`item_enhancement_brawny`):
//! offered to Strength & Agility heroes, NOT offered to Intelligence or Universal heroes.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

#[test]
fn enhancement_brawny_offered_to_str_and_agi_only_in_tiers_1_to_3() {
    let offer_has_brawny = |hero: HeroId| -> bool {
        let (mut s, [rad, _dire]) = TestServer::arena([Seat::rad(hero), Seat::dire(HeroId::LION)])
            .seed(42)
            .build();
        s.start_game();
        s.hero(rad).madstone(6);
        let (_, _, enchs) = s.session(rad).my_neutral_offer().expect("T1 offer");
        enchs
            .iter()
            .any(|e| e.item == item("item_enhancement_brawny"))
    };

    assert!(offer_has_brawny(HeroId::PUDGE), "STR hero offered Brawny");
    assert!(offer_has_brawny(HeroId::SNIPER), "AGI hero offered Brawny");
    assert!(
        !offer_has_brawny(HeroId::LION),
        "INT hero NOT offered Brawny"
    );
    assert!(
        !offer_has_brawny(HeroId::DEATH_PROPHET),
        "Universal hero NOT offered Brawny"
    );
}

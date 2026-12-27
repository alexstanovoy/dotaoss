//! Tier 4 Madstone offer-pool tests for Audacious (`item_enhancement_audacious`):
//! offered ONLY to Agility heroes in Tier 4 (`50:00`).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

#[test]
fn enhancement_audacious_offered_only_to_agility_heroes_in_tier4() {
    let offer_has_audacious = |hero: HeroId| -> bool {
        let (mut s, [rad, _dire]) = TestServer::arena([Seat::rad(hero), Seat::dire(HeroId::LION)])
            .at_game_time(51 * 60)
            .seed(42)
            .build();
        s.hero(rad).madstone(40);
        // Craft T1 -> T2 -> T3 -> check T4 offer!
        for _ in 0..3 {
            let _ = s.session(rad).my_neutral_offer().expect("neutral offer");
            s.hero(rad).craft_neutral(0, 0);
        }
        let (_, _, enchs) = s.session(rad).my_neutral_offer().expect("T4 offer");
        enchs
            .iter()
            .any(|e| e.item == item("item_enhancement_audacious"))
    };

    assert!(
        offer_has_audacious(HeroId::SNIPER),
        "AGI hero offered Audacious in T4"
    );
    assert!(
        !offer_has_audacious(HeroId::PUDGE),
        "STR hero NOT offered Audacious"
    );
    assert!(
        !offer_has_audacious(HeroId::LION),
        "INT hero NOT offered Audacious"
    );
    assert!(
        !offer_has_audacious(HeroId::DEATH_PROPHET),
        "Universal hero NOT offered Audacious"
    );
}

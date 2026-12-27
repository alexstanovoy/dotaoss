//! Madstone crafting pool verification for `item_enhancement_mystical` (INT & Universal heroes
//! at T1 L1 / T2 L2 / T3 L3; excluded from STR & AGI pools).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

#[test]
fn enhancement_mystical_offered_only_to_int_and_universal_heroes_at_t1() {
    let offer_t1 = |hero: HeroId| {
        let (mut s, [rad, _dire]) = TestServer::arena([Seat::rad(hero), Seat::dire(HeroId::LION)])
            .seed(42)
            .build();
        s.start_game();
        s.hero(rad).madstone(6);
        s.session(rad)
            .my_neutral_offer()
            .expect("T1 offer")
            .2
            .iter()
            .map(|e| (e.item, e.level))
            .collect::<Vec<_>>()
    };

    assert!(offer_t1(HeroId::LION).contains(&(item("item_enhancement_mystical"), 1)));
    assert!(offer_t1(HeroId::ABADDON).contains(&(item("item_enhancement_mystical"), 1)));
    assert!(!offer_t1(HeroId::EARTHSHAKER).contains(&(item("item_enhancement_mystical"), 1)));
    assert!(!offer_t1(HeroId::SNIPER).contains(&(item("item_enhancement_mystical"), 1)));
}

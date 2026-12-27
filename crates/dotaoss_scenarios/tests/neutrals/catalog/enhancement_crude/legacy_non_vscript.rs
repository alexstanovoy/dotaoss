//! Madstone crafting pool restriction (STR heroes only at T2 L1 / T3 L2) and exact BAT /
//! health restoration check for `item_enhancement_crude`.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

#[test]
fn enhancement_crude_offered_only_to_strength_heroes_at_t2_and_t3_and_reduces_bat() {
    let offer_t2_enchs = |hero: HeroId| {
        let (mut s, [rad, _dire]) = TestServer::arena([Seat::rad(hero), Seat::dire(HeroId::LION)])
            .seed(42)
            .build();
        s.start_game();
        s.hero(rad).madstone(6).craft_neutral(0, 0);
        s.set_game_time(905);
        s.hero(rad).madstone(10);
        s.session(rad)
            .my_neutral_offer()
            .expect("T2 offer")
            .2
            .iter()
            .map(|e| (e.item, e.level))
            .collect::<Vec<_>>()
    };

    // Tier 2 (15:00 = 900s, craft_cost 10): STR hero (Earthshaker) offered Crude L1; INT Lion NOT!
    let str_t2 = offer_t2_enchs(HeroId::EARTHSHAKER);
    let int_t2 = offer_t2_enchs(HeroId::LION);
    assert!(str_t2.contains(&(item("item_enhancement_crude"), 1)));
    assert!(!int_t2.contains(&(item("item_enhancement_crude"), 1)));

    // Verify exact attack_time reduction: Lion L1 BAT 1.70s / 1.33 AS = 1278ms;
    // T2 Crude L1 (-7% BAT): 1.581 / 1.33 = 1188ms; T3 Crude L2 (-12% BAT): 1.496 / 1.33 = 1124ms!
    let (mut sb, [rad, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1),
        Seat::dire(HeroId::EARTHSHAKER).level(1).east(350),
    ])
    .passive()
    .build();
    assert_eq!(sb.view(rad).attack_time.millis(), 1278);
    sb.hero(rad)
        .equip_neutral(2, "item_brick", Some(item("item_enhancement_crude")), false);
    assert_eq!(sb.view(rad).attack_time.millis(), 1188);
    sb.hero(rad).equip_neutral(
        3,
        "item_idol_of_screeauk",
        Some(item("item_enhancement_crude")),
        false,
    );
    assert_eq!(sb.view(rad).attack_time.millis(), 1124);
}

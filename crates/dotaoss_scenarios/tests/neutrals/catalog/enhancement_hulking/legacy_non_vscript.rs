//! Exact -30% attack speed reduction and Tier 4 STR-only crafting pool check for
//! `item_enhancement_hulking`.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

#[test]
fn enhancement_hulking_cuts_attack_speed_by_30_percent_and_is_str_only_at_t4() {
    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).items(["item_moon_shard"; 3]),
        Seat::dire(HeroId::LION),
    ])
    .passive()
    .build();
    let as_plain = s.view(es).attack_speed;
    s.hero(es).equip_neutral(
        4,
        "item_flicker",
        Some(item("item_enhancement_hulking")),
        false,
    );
    assert_eq!(
        s.view(es).attack_speed.to_int(),
        as_plain.to_int() * 70 / 100
    );

    // Tier 4 crafting pool (50:00 = 3000s, craft_cost 14): STR hero gets Hulking, INT Lion does NOT!
    let offer_t4 = |hero: HeroId| {
        let (mut srv, [rad, _]) = TestServer::arena([Seat::rad(hero), Seat::dire(HeroId::LION)])
            .seed(42)
            .build();
        srv.start_game();
        srv.hero(rad).madstone(6).craft_neutral(0, 0);
        srv.set_game_time(905);
        srv.hero(rad).madstone(10).craft_neutral(0, 0);
        srv.set_game_time(1805);
        srv.hero(rad).madstone(10).craft_neutral(0, 0);
        srv.set_game_time(3005);
        srv.hero(rad).madstone(14);
        srv.session(rad)
            .my_neutral_offer()
            .expect("T4 offer")
            .2
            .iter()
            .map(|e| e.item)
            .collect::<Vec<_>>()
    };
    assert!(offer_t4(HeroId::EARTHSHAKER).contains(&item("item_enhancement_hulking")));
    assert!(!offer_t4(HeroId::LION).contains(&item("item_enhancement_hulking")));
}

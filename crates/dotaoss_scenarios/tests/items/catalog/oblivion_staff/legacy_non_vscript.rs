//! Non-VScript shop, 0g auto-combine, lock-combine, and disassemble tests for Oblivion Staff
//! (`item_oblivion_staff`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn oblivion_staff_shop_combine_lock_disassemble_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::LINA), Seat::dire(HeroId::EARTHSHAKER)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(3000);
    s.advance(100.ms());

    // Blitz Knuckles (1000) + Robe (450) + Sage's Mask (175) = 1625g (0g recipe).
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_blitz_knuckles");
    s.hero(hero).buy("item_robe");
    s.hero(hero).set_combine_lock("item_robe", true);
    s.hero(hero).buy("item_sobi_mask");
    assert_eq!(s.player(hero).gold(), g0 - 1625);
    assert!(!s.view(hero).has_item("item_oblivion_staff"));

    // Unlocking Robe auto-combines immediately.
    s.hero(hero).set_combine_lock("item_robe", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_oblivion_staff"));

    // Within 10s grace: disassemble returns all 3 parts.
    s.advance(2.s());
    s.hero(hero).disassemble("item_oblivion_staff");
    s.advance(100.ms());
    assert!(!s.view(hero).has_item("item_oblivion_staff"));
    assert!(s.view(hero).has_item("item_blitz_knuckles"));
    assert!(s.view(hero).has_item("item_robe"));
    assert!(s.view(hero).has_item("item_sobi_mask"));

    // Recombine and wait past 10s grace: disassemble refused, 50% sellback = 812g.
    s.hero(hero).set_combine_lock("item_blitz_knuckles", false);
    s.hero(hero).set_combine_lock("item_robe", false);
    s.hero(hero).set_combine_lock("item_sobi_mask", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_oblivion_staff"));

    s.advance(10.5.s());
    let slot = s.view(hero).item_slot("item_oblivion_staff");
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();

    let g = s.player(hero).gold();
    s.hero(hero).sell("item_oblivion_staff");
    assert_eq!(s.player(hero).gold(), g + 812);
}

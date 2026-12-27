//! Non-VScript shop, 0g recipe combine, lock-combine, and disassemble tests for Boots of Bearing
//! (`item_boots_of_bearing`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn boots_of_bearing_shop_cost_4225_combine_lock_disassemble_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::LINA), Seat::dire(HeroId::EARTHSHAKER)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(5000);
    s.advance(100.ms());

    // Tranquil Boots (900) + Drum of Endurance (Headdress 425 + Belt 450 + Wind Lace 225 + Recipe 525 = 1625)
    // + Ring of Tarrasque (1700, Secret Shop) = 4225g.
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_boots")
        .buy("item_wind_lace")
        .buy("item_ring_of_regen");
    let spent_tranquil = g0 - s.player(hero).gold();
    assert_eq!(spent_tranquil, 900);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_tranquil_boots"));
    s.hero(hero).set_combine_lock("item_tranquil_boots", true);

    let g_drum = s.player(hero).gold();
    s.hero(hero)
        .buy("item_ring_of_regen")
        .buy("item_recipe_headdress")
        .buy("item_belt_of_strength")
        .buy("item_wind_lace")
        .buy("item_recipe_ancient_janggo");
    let spent_drum = g_drum - s.player(hero).gold();
    assert_eq!(spent_drum, 1625);
    assert!(s.view(hero).has_item("item_ancient_janggo"));

    s.hero(hero).at(secret);
    s.advance(100.ms());
    let g_secret = s.player(hero).gold();
    s.hero(hero).buy("item_ring_of_tarrasque");
    let spent_ring = g_secret - s.player(hero).gold();
    assert_eq!(spent_ring, 1700);
    assert_eq!(spent_tranquil + spent_drum + spent_ring, 4225);
    assert!(!s.view(hero).has_item("item_boots_of_bearing"));

    // Unlocking Tranquil Boots auto-combines immediately into Boots of Bearing.
    s.hero(hero).set_combine_lock("item_tranquil_boots", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_boots_of_bearing"));

    // Within 10s grace: disassemble succeeds; past 10s grace: refused, 50% sellback = 2112g.
    s.advance(2.s());
    s.hero(hero).disassemble("item_boots_of_bearing");
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_tranquil_boots"));
    assert!(s.view(hero).has_item("item_ancient_janggo"));
    assert!(s.view(hero).has_item("item_ring_of_tarrasque"));

    s.hero(hero).set_combine_lock("item_tranquil_boots", false);
    s.hero(hero).set_combine_lock("item_ancient_janggo", false);
    s.hero(hero)
        .set_combine_lock("item_ring_of_tarrasque", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_boots_of_bearing"));

    s.advance(10.5.s());
    let slot = s.view(hero).item_slot("item_boots_of_bearing");
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();

    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_boots_of_bearing");
    assert_eq!(s.player(hero).gold(), g1 + 2112);
}

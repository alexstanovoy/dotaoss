//! Non-VScript shop cost (2200 g), lock-combine, and `DisassembleRule::Always` tests for
//! Vladmir's Offering (`item_vladmir`).

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn vladmir_shop_cost_2200_always_disassemblable_after_10s_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::EARTHSHAKER), Seat::dire(HeroId::LINA)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(3000);
    s.advance(100.ms());

    // Buckler (425) + Ring of Basilius (425) + Morbid Mask (900) + Blades of Attack (450) = 2200g (0g recipe).
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_ring_of_protection")
        .buy("item_recipe_buckler")
        .buy("item_sobi_mask")
        .buy("item_recipe_ring_of_basilius");
    s.advance(100.ms());
    s.hero(hero).set_combine_lock("item_buckler", true);
    s.hero(hero)
        .buy("item_lifesteal")
        .buy("item_blades_of_attack");
    assert_eq!(s.player(hero).gold(), g0 - 2200);
    assert!(!s.view(hero).has_item("item_vladmir"));

    s.hero(hero).set_combine_lock("item_buckler", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_vladmir"));

    // ItemDisassembleRule = ALWAYS: even AFTER 15s (past 10s grace), Vladmir CAN still be disassembled!
    s.advance(15.s());
    s.hero(hero).disassemble("item_vladmir");
    s.advance(100.ms());
    assert!(!s.view(hero).has_item("item_vladmir"));
    assert!(s.view(hero).has_item("item_buckler"));
    assert!(s.view(hero).has_item("item_ring_of_basilius"));
    assert!(s.view(hero).has_item("item_lifesteal"));
    assert!(s.view(hero).has_item("item_blades_of_attack"));

    // Recombine and check 50% sellback = 1100g.
    s.hero(hero).set_combine_lock("item_buckler", false);
    s.hero(hero)
        .set_combine_lock("item_ring_of_basilius", false);
    s.hero(hero).set_combine_lock("item_lifesteal", false);
    s.hero(hero)
        .set_combine_lock("item_blades_of_attack", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_vladmir"));

    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_vladmir");
    assert_eq!(s.player(hero).gold(), g1 + 1100);
}

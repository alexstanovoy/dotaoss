//! Non-VScript shop cost (4000 g), lock-combine, and `DisassembleRule::Always` (past 10 s) tests
//! for Kaya and Sange (`item_kaya_and_sange`).

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn kaya_and_sange_shop_cost_4000_always_disassemblable_after_10s_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::LINA), Seat::dire(HeroId::EARTHSHAKER)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(5000);
    s.advance(100.ms());

    // Kaya (Staff of Wizardry 1000 + Robe 450 + Recipe 550 = 2000)
    // + Sange (Ogre Axe 1000 + Belt of Strength 450 + Recipe 550 = 2000) = 4000g (0g combine).
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_staff_of_wizardry")
        .buy("item_robe")
        .buy("item_recipe_kaya");
    let spent_kaya = g0 - s.player(hero).gold();
    assert_eq!(spent_kaya, 2000);
    assert!(s.view(hero).has_item("item_kaya"));
    s.hero(hero).set_combine_lock("item_kaya", true);

    let g1 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_ogre_axe")
        .buy("item_belt_of_strength")
        .buy("item_recipe_sange");
    let spent_sange = g1 - s.player(hero).gold();
    assert_eq!(spent_sange, 2000);
    assert_eq!(spent_kaya + spent_sange, 4000);
    assert!(s.view(hero).has_item("item_sange"));
    assert!(!s.view(hero).has_item("item_kaya_and_sange"));

    // Unlock Kaya -> auto-combines into Kaya and Sange.
    s.hero(hero).set_combine_lock("item_kaya", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_kaya_and_sange"));

    // DisassembleRule::Always: still disassemblable past 10 s grace!
    s.advance(12.s());
    s.hero(hero).disassemble("item_kaya_and_sange");
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_kaya"));
    assert!(s.view(hero).has_item("item_sange"));
    assert!(!s.view(hero).has_item("item_kaya_and_sange"));

    // Re-combine and verify 50% sellback = 2000g.
    s.hero(hero).set_combine_lock("item_kaya", false);
    s.hero(hero).set_combine_lock("item_sange", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_kaya_and_sange"));

    s.advance(10.3.s());
    let g_sell = s.player(hero).gold();
    s.hero(hero).sell("item_kaya_and_sange");
    assert_eq!(s.player(hero).gold(), g_sell + 2000);
}

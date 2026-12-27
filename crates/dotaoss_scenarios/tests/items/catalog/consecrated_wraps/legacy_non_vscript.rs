//! Non-VScript shop cost (2600 g), lock-combine, and `DisassembleRule::Never` tests for
//! Consecrated Wraps (`item_consecrated_wraps`) + `item_recipe_consecrated_wraps`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn consecrated_wraps_cost_2600_lock_combine_and_never_disassemblable() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::LINA), Seat::dire(HeroId::EARTHSHAKER)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(4000);
    s.advance(100.ms());

    // Vitality Booster (1000, Secret Shop) + Shawl (450) + Crown (450) + Recipe (700) = 2600g.
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_shawl")
        .buy("item_crown")
        .buy("item_recipe_consecrated_wraps");
    s.hero(hero).set_combine_lock("item_crown", true);
    s.hero(hero).at(secret);
    s.advance(100.ms());
    s.hero(hero).buy("item_vitality_booster");
    assert_eq!(s.player(hero).gold(), g0 - 2600);
    assert!(!s.view(hero).has_item("item_consecrated_wraps"));

    // Unlocking Crown combines immediately into Consecrated Wraps.
    s.hero(hero).set_combine_lock("item_crown", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_consecrated_wraps"));

    // ItemDisassembleRule = NEVER: disassemble is rejected even IMMEDIATELY (within 10s grace)!
    let slot = s.view(hero).item_slot("item_consecrated_wraps");
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();
    assert!(s.view(hero).has_item("item_consecrated_wraps"));

    // 50% sellback past 10s grace = 1300g; standalone recipe 50% = 350g.
    s.advance(10.5.s());
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_consecrated_wraps");
    assert_eq!(s.player(hero).gold(), g1 + 1300);

    s.hero(hero).at(fountain);
    s.advance(100.ms());
    s.hero(hero).buy("item_recipe_consecrated_wraps");
    s.advance(10.3.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_consecrated_wraps");
    assert_eq!(s.player(hero).gold(), g2 + 350);
}

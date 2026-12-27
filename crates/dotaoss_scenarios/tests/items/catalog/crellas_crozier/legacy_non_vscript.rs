//! Non-VScript shop cost (4800 g), lock-combine, and disassemble tests for Crella's Crozier
//! (`item_crellas_crozier`) + `item_recipe_crellas_crozier`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn crellas_crozier_shop_cost_4800_lock_combine_disassemble_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::LINA), Seat::dire(HeroId::EARTHSHAKER)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(6000);
    s.advance(100.ms());

    // Ghost Scepter (1500) + Soul Booster (Vitality 1000 + Energy 800 + Point 1200 = 3000, all Secret Shop) + Recipe (300) = 4800g.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_ghost");
    s.hero(hero).set_combine_lock("item_ghost", true);
    s.hero(hero).buy("item_recipe_crellas_crozier");
    let spent_base = g0 - s.player(hero).gold();
    assert_eq!(spent_base, 1800);

    s.hero(hero).at(secret);
    s.advance(100.ms());
    let g_secret = s.player(hero).gold();
    s.hero(hero)
        .buy("item_vitality_booster")
        .buy("item_energy_booster")
        .buy("item_point_booster");
    let spent_secret = g_secret - s.player(hero).gold();
    assert_eq!(spent_secret, 3000);
    assert_eq!(spent_base + spent_secret, 4800);
    assert!(s.view(hero).has_item("item_soul_booster"));
    assert!(!s.view(hero).has_item("item_crellas_crozier"));

    // Unlock Ghost Scepter -> auto-combines into Crella's Crozier.
    s.hero(hero).set_combine_lock("item_ghost", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_crellas_crozier"));

    // Disassemble within 10s grace succeeds; past 10s refused; 50% sellback = 2400g.
    s.advance(2.s());
    s.hero(hero).disassemble("item_crellas_crozier");
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_ghost"));
    assert!(s.view(hero).has_item("item_soul_booster"));
    assert!(s.view(hero).has_item("item_recipe_crellas_crozier"));

    s.hero(hero).set_combine_lock("item_ghost", false);
    s.hero(hero).set_combine_lock("item_soul_booster", false);
    s.hero(hero)
        .set_combine_lock("item_recipe_crellas_crozier", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_crellas_crozier"));

    s.advance(10.5.s());
    let slot = s.view(hero).item_slot("item_crellas_crozier");
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();

    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_crellas_crozier");
    assert_eq!(s.player(hero).gold(), g1 + 2400);

    s.hero(hero).at(fountain);
    s.advance(100.ms());
    s.hero(hero).buy("item_recipe_crellas_crozier");
    s.advance(10.5.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_crellas_crozier");
    assert_eq!(s.player(hero).gold(), g2 + 150);
}

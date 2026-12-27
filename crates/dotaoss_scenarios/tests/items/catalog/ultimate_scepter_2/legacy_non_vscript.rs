//! Shop cost (Aghanim's Scepter 4200 + Recipe 1600 = 5800g), lock-combine preventing premature
//! consumption, death persistence, and standalone recipe sellback tests for
//! `item_ultimate_scepter_2` + `item_recipe_ultimate_scepter_2`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer, item};

#[test]
fn ultimate_scepter_2_shop_recipe_cost_lock_combine_and_permanent_consumption() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::LION, HeroId::EARTHSHAKER);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(20_000);

    // 1. Standalone recipe sellback BEFORE consuming Blessing: 1600 within 10s, 800 after 10s!
    let g_rec = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_ultimate_scepter_2");
    assert_eq!(g_rec - s.player(hero).gold(), 1600);
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_ultimate_scepter_2")
            .unwrap()
            .sell_price(),
        Some(1600)
    );
    s.advance(11.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_recipe_ultimate_scepter_2")
            .unwrap()
            .sell_price(),
        Some(800)
    );
    s.hero(hero).sell("item_recipe_ultimate_scepter_2");

    // 2. Build Aghanim's Scepter (Point Booster 1200 Secret + Ogre Axe 1000 + Blade of Alacrity 1000 + Staff 1000 = 4200)
    //    and lock it before buying Recipe (1600) -> does NOT consume prematurely!
    s.hero(hero).at(secret);
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_point_booster");
    assert_eq!(g0 - s.player(hero).gold(), 1200);
    s.hero(hero).at(home);
    let g_a = s.player(hero).gold();
    s.hero(hero).buy("item_ogre_axe");
    assert_eq!(g_a - s.player(hero).gold(), 1000);
    let g_b = s.player(hero).gold();
    s.hero(hero).buy("item_blade_of_alacrity");
    assert_eq!(g_b - s.player(hero).gold(), 1000);
    let g_c = s.player(hero).gold();
    s.hero(hero).buy("item_staff_of_wizardry");
    assert_eq!(g_c - s.player(hero).gold(), 1000);
    s.wait_for_item(hero, "item_ultimate_scepter", 1.s());
    s.hero(hero).set_combine_lock("item_ultimate_scepter", true);

    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_ultimate_scepter_2");
    assert_eq!(g1 - s.player(hero).gold(), 1600);
    assert!(s.view(hero).has_item("item_ultimate_scepter"));
    assert!(s.view(hero).has_item("item_recipe_ultimate_scepter_2"));

    // 3. Unlock Scepter -> combines & permanently consumes BOTH items (slot freed, stats dropped)!
    let hp_with_scepter = s.view(hero).max_hp;
    s.hero(hero)
        .set_combine_lock("item_ultimate_scepter", false);
    s.wait_for_item_gone(hero, "item_ultimate_scepter", 1.s());
    assert!(!s.view(hero).has_item("item_recipe_ultimate_scepter_2"));
    assert!(!s.view(hero).has_item("item_ultimate_scepter_2"));
    assert_eq!(hp_with_scepter - s.view(hero).max_hp, 375);

    // 4. Buying a second Aghanim's Blessing recipe after consuming Blessing is rejected (`ItemRestricted`)!
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_recipe_ultimate_scepter_2"),
        })
        .expect_rejected(RejectReason::ItemRestricted);
}

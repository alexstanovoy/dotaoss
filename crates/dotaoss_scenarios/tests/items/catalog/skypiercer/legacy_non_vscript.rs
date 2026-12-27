//! Non-VScript shop cost (6000 g), Secret Shop Talisman of Evasion, lock-combine, disassemble,
//! invisible-enemy fog Riposte pause, and sellback tests for Skypiercer (`item_skypiercer`) +
//! `item_recipe_skypiercer`.

use dotaoss_proto::{HeroId, ItemId, Order, StatusFlags, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn skypiercer_shop_cost_6000_lock_combine_disassemble_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::EARTHSHAKER), Seat::dire(HeroId::LINA)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(8000);
    s.advance(100.ms());

    // Heaven's Halberd (Ogre Axe 1000 + Helm of Iron Will 975 + Recipe 425 = 2400)
    // + Sange (Ogre Axe 1000 + Belt of Strength 450 + Recipe 550 = 2000)
    // + Talisman of Evasion (1300, Secret Shop) + Recipe Skypiercer (300) = 6000g!
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_ogre_axe")
        .buy("item_helm_of_iron_will")
        .buy("item_recipe_heavens_halberd");
    let spent_halb = g0 - s.player(hero).gold();
    assert_eq!(spent_halb, 2400);
    assert!(s.view(hero).has_item("item_heavens_halberd"));
    s.hero(hero).set_combine_lock("item_heavens_halberd", true);

    let g1 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_ogre_axe")
        .buy("item_belt_of_strength")
        .buy("item_recipe_sange")
        .buy("item_recipe_skypiercer");
    let spent_mid = g1 - s.player(hero).gold();
    assert_eq!(spent_mid, 2300);
    assert!(s.view(hero).has_item("item_sange"));

    s.hero(hero).at(secret);
    s.advance(100.ms());
    let g_sec = s.player(hero).gold();
    s.hero(hero).buy("item_talisman_of_evasion");
    let spent_ev = g_sec - s.player(hero).gold();
    assert_eq!(spent_ev, 1300);
    assert_eq!(spent_halb + spent_mid + spent_ev, 6000);
    assert!(!s.view(hero).has_item("item_skypiercer"));

    // Unlock Halberd -> auto-combines into Skypiercer.
    s.hero(hero).set_combine_lock("item_heavens_halberd", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_skypiercer"));

    // Disassemble within 10s succeeds; past 10s refused; 50% sellback = 3000g + 150g recipe.
    s.advance(2.s());
    s.hero(hero).disassemble("item_skypiercer");
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_heavens_halberd"));
    assert!(s.view(hero).has_item("item_sange"));
    assert!(s.view(hero).has_item("item_talisman_of_evasion"));
    assert!(s.view(hero).has_item("item_recipe_skypiercer"));

    s.hero(hero).set_combine_lock("item_heavens_halberd", false);
    s.hero(hero).set_combine_lock("item_sange", false);
    s.hero(hero)
        .set_combine_lock("item_talisman_of_evasion", false);
    s.hero(hero)
        .set_combine_lock("item_recipe_skypiercer", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_skypiercer"));

    s.advance(10.1.s());
    let slot = s.view(hero).item_slot("item_skypiercer");
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();

    let g_sell = s.player(hero).gold();
    s.hero(hero).sell("item_skypiercer");
    assert_eq!(s.player(hero).gold(), g_sell + 3000);

    s.hero(hero).at(fountain);
    s.advance(100.ms());
    s.hero(hero).buy("item_recipe_skypiercer");
    s.advance(10.1.s());
    let g_rec = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_skypiercer");
    assert_eq!(s.player(hero).gold(), g_rec + 150);
}

#[test]
fn skypiercer_riposte_pauses_acceleration_when_enemy_goes_invisible() {
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_skypiercer"),
        Seat::dire(HeroId::LINA)
            .east(250)
            .item(ItemId::SHADOW_BLADE),
    ])
    .with_fog()
    .passive()
    .build();

    s.hero(es).use_item_on("item_skypiercer", foe).until_cast();
    let cd0 = s.view(es).item_cooldown("item_skypiercer");
    s.advance(1.0.s());
    let fast_drop = cd0.saturating_sub(s.view(es).item_cooldown("item_skypiercer"));
    assert!(
        (2.1.s()..=2.4.s()).contains(&fast_drop),
        "expected ~2.25s drop near visible enemy, got {fast_drop:?}"
    );

    // Enemy uses Shadow Blade -> invisible & undetected -> Riposte drops to 1.0x rate!
    s.hero(foe).use_item(ItemId::SHADOW_BLADE);
    s.wait_until(1.s(), "enemy invisible & undetected", |s| {
        s.view(foe).has_status(StatusFlags::INVISIBLE) && !s.can_see(es, foe)
    });
    let cd1 = s.view(es).item_cooldown("item_skypiercer");
    s.advance(1.0.s());
    let normal_drop = cd1.saturating_sub(s.view(es).item_cooldown("item_skypiercer"));
    assert!(
        (950.ms()..=1100.ms()).contains(&normal_drop),
        "expected ~1.0s drop near invisible enemy, got {normal_drop:?}"
    );
}

//! Non-VScript shop, Secret Shop Point Booster, combine-lock, 10s disassemble grace, sellback,
//! and Aghanim's Blessing (`item_recipe_ultimate_scepter_2` 1600g) parity tests for Aghanim's Scepter
//! (`item_ultimate_scepter`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn ultimate_scepter_shop_secret_component_combine_lock_disassemble_blessing_and_sellback() {
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(6)])
        .at_game_time(10)
        .passive()
        .build();

    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(home).stop();
    s.set_unreliable_gold(lion, 15_000);

    // 1. Point Booster (1200g) is Secret Shop (rejected at home shop).
    s.hero(lion)
        .try_order(Order::Buy {
            item: dotaoss_core::item_by_key("item_point_booster").unwrap(),
        })
        .expect_any_rejected();

    // 2. Lock Point Booster -> buy Staff (1000) + Ogre Axe (1000) + Blade of Alacrity (1000) = 3000g -> unlock -> Scepter (4200g).
    s.hero(lion)
        .item("item_point_booster")
        .set_combine_lock("item_point_booster", true);
    let g0 = s.player(lion).gold();
    s.hero(lion)
        .buy("item_staff_of_wizardry")
        .buy("item_ogre_axe")
        .buy("item_blade_of_alacrity");
    assert_eq!(g0 - s.player(lion).gold(), 3000);
    assert!(!s.view(lion).has_item("item_ultimate_scepter"));

    s.hero(lion).set_combine_lock("item_point_booster", false);
    assert!(s.view(lion).has_item("item_ultimate_scepter"));
    assert_eq!(
        s.view(lion)
            .try_item("item_ultimate_scepter")
            .unwrap()
            .sell_price(),
        Some(4200)
    );

    // 3. Within 10s grace: disassembles into all 4 components (0 recipe!).
    s.hero(lion).disassemble("item_ultimate_scepter");
    s.advance(100.ms());
    assert!(!s.view(lion).has_item("item_ultimate_scepter"));
    for comp in [
        "item_point_booster",
        "item_staff_of_wizardry",
        "item_ogre_axe",
        "item_blade_of_alacrity",
    ] {
        assert!(s.view(lion).has_item(comp));
        s.hero(lion).set_combine_lock(comp, false);
    }
    assert!(s.view(lion).has_item("item_ultimate_scepter"));

    // 4. Past 10s grace: disassemble rejected and sell_price drops to 2100g (50% of 4200g).
    s.advance(10.5.s());
    assert_eq!(
        s.view(lion)
            .try_item("item_ultimate_scepter")
            .unwrap()
            .sell_price(),
        Some(2100)
    );
    let slot = s.view(lion).slot_of("item_ultimate_scepter").unwrap();
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();

    // 5. Buying `item_recipe_ultimate_scepter_2` (1600g) consumes Scepter into permanent Aghanim's Blessing!
    let g_bl = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_ultimate_scepter_2");
    assert_eq!(g_bl - s.player(lion).gold(), 1600);
    assert!(!s.view(lion).has_item("item_ultimate_scepter"));
    assert!(!s.view(lion).has_item("item_recipe_ultimate_scepter_2"));
}

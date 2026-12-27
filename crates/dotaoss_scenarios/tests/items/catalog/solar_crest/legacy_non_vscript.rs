//! Non-VScript shop, paid recipe (`item_recipe_solar_crest`), lock-combine, 10s disassemble grace,
//! and sellback rules for Solar Crest (`item_solar_crest`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn solar_crest_recipe_cost_combine_lock_disassemble_and_sellback() {
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(home).stop();
    s.set_unreliable_gold(lion, 5000);

    // Standalone recipe costs exact 600g and grants zero stats.
    let g_pre = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_solar_crest");
    assert_eq!(g_pre - s.player(lion).gold(), 600);
    assert!(s.view(lion).has_item("item_recipe_solar_crest"));
    assert_eq!(s.view(lion).max_hp, 560);

    // Lock recipe -> build Pavise (1250 = Wizard Hat + Fluffy Hat + Ring of Protection + Recipe 575, all Home)
    // + Chainmail (500) + Wind Lace (225) -> unlock -> Solar Crest (2575g total).
    s.hero(lion)
        .set_combine_lock("item_recipe_solar_crest", true)
        .buy("item_wizard_hat")
        .buy("item_fluffy_hat")
        .buy("item_ring_of_protection")
        .buy("item_recipe_pavise")
        .buy("item_chainmail")
        .buy("item_wind_lace");
    assert!(s.view(lion).has_item("item_pavise"));
    assert!(!s.view(lion).has_item("item_solar_crest"));
    s.hero(lion)
        .set_combine_lock("item_recipe_solar_crest", false);
    assert!(s.view(lion).has_item("item_solar_crest"));
    assert_eq!(
        s.view(lion)
            .try_item("item_solar_crest")
            .unwrap()
            .sell_price(),
        Some(2575)
    );

    // Within 10s grace: disassembles into Pavise + Chainmail + Wind Lace + Recipe.
    s.advance(2.s());
    s.hero(lion).disassemble("item_solar_crest");
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_pavise"));
    assert!(s.view(lion).has_item("item_chainmail"));
    assert!(s.view(lion).has_item("item_wind_lace"));
    assert!(s.view(lion).has_item("item_recipe_solar_crest"));

    // Unlock to re-combine, wait past 10s -> 50% sellback (1287g), disassemble rejected.
    s.hero(lion)
        .set_combine_lock("item_pavise", false)
        .set_combine_lock("item_chainmail", false)
        .set_combine_lock("item_wind_lace", false)
        .set_combine_lock("item_recipe_solar_crest", false);
    assert!(s.view(lion).has_item("item_solar_crest"));
    s.advance(12.s());
    assert_eq!(
        s.view(lion)
            .try_item("item_solar_crest")
            .unwrap()
            .sell_price(),
        Some(1287)
    );
    let slot = s.view(lion).slot_of("item_solar_crest").unwrap();
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_solar_crest");
    assert_eq!(s.player(lion).gold() - g_pre, 1287);
}

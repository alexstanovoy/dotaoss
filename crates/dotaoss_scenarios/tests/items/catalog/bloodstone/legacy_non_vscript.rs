//! Non-VScript shop, combine, lock-combine, 10s disassemble grace, and sellback rules for Bloodstone.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn bloodstone_shop_combine_lock_disassemble_and_sellback() {
    let (mut s, [lina]) = TestServer::arena([Seat::rad(HeroId::LINA).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(lina).at(home).stop();
    s.set_unreliable_gold(lina, 6000);

    // Build Veil of Discord (1700, all Home) + Soul Booster (3000, all Secret) -> Bloodstone (4700g, 0 recipe).
    s.hero(lina)
        .buy("item_voodoo_mask")
        .buy("item_robe")
        .buy("item_fluffy_hat")
        .buy("item_recipe_veil_of_discord")
        .at(secret)
        .stop();
    s.advance(100.ms());
    s.hero(lina)
        .buy("item_point_booster")
        .buy("item_vitality_booster")
        .buy("item_energy_booster");
    assert!(s.view(lina).has_item("item_bloodstone"));
    assert_eq!(
        s.view(lina)
            .try_item("item_bloodstone")
            .unwrap()
            .sell_price(),
        Some(4700)
    );

    // Within 10s grace: disassembles into Veil of Discord + Soul Booster.
    s.advance(2.s());
    s.hero(lina).disassemble("item_bloodstone");
    s.advance(100.ms());
    assert!(s.view(lina).has_item("item_veil_of_discord"));
    assert!(s.view(lina).has_item("item_soul_booster"));

    // Unlock to re-combine, wait past 10s -> 50% sellback (2350g), disassemble rejected.
    s.hero(lina)
        .set_combine_lock("item_veil_of_discord", false)
        .set_combine_lock("item_soul_booster", false);
    assert!(s.view(lina).has_item("item_bloodstone"));
    s.advance(12.s());
    assert_eq!(
        s.view(lina)
            .try_item("item_bloodstone")
            .unwrap()
            .sell_price(),
        Some(2350)
    );
    let slot = s.view(lina).slot_of("item_bloodstone").unwrap();
    s.hero(lina)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();
    let g_pre = s.player(lina).gold();
    s.hero(lina).sell("item_bloodstone");
    assert_eq!(s.player(lina).gold() - g_pre, 2350);
}

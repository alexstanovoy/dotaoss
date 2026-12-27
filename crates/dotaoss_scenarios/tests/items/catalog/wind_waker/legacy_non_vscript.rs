//! Non-VScript shop cost (6800 g), Secret Shop Mystic Staff, lock-combine, disassemble, and
//! sellback tests for Wind Waker (`item_wind_waker`) + `item_recipe_wind_waker`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn wind_waker_shop_cost_6800_lock_combine_disassemble_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::LINA), Seat::dire(HeroId::EARTHSHAKER)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(9000);
    s.advance(100.ms());

    // Eul's Scepter (Staff of Wizardry 1000 + Wind Lace 225 + Recipe 675 at base, Void Stone 700 at Secret Shop = 2600)
    // + Mystic Staff (2800, Secret Shop) + Recipe Wind Waker (1400) = 6800g!
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_staff_of_wizardry")
        .buy("item_wind_lace")
        .buy("item_recipe_cyclone")
        .buy("item_recipe_wind_waker");
    let spent_base = g0 - s.player(hero).gold();
    assert_eq!(spent_base, 3300);

    s.hero(hero).at(secret);
    s.advance(100.ms());
    let g_sec1 = s.player(hero).gold();
    s.hero(hero).buy("item_void_stone");
    let spent_void = g_sec1 - s.player(hero).gold();
    assert_eq!(spent_void, 700);
    assert!(s.view(hero).has_item("item_cyclone"));
    s.hero(hero).set_combine_lock("item_cyclone", true);

    let g_sec2 = s.player(hero).gold();
    s.hero(hero).buy("item_mystic_staff");
    let spent_mystic = g_sec2 - s.player(hero).gold();
    assert_eq!(spent_mystic, 2800);
    assert_eq!(spent_base + spent_void + spent_mystic, 6800);
    assert!(!s.view(hero).has_item("item_wind_waker"));

    // Unlock Eul's -> auto-combines into Wind Waker.
    s.hero(hero).set_combine_lock("item_cyclone", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_wind_waker"));

    // Disassemble within 10s succeeds; past 10s refused; 50% sellback = 3400g + 700g recipe.
    s.advance(2.s());
    s.hero(hero).disassemble("item_wind_waker");
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_cyclone"));
    assert!(s.view(hero).has_item("item_mystic_staff"));
    assert!(s.view(hero).has_item("item_recipe_wind_waker"));

    s.hero(hero).set_combine_lock("item_cyclone", false);
    s.hero(hero).set_combine_lock("item_mystic_staff", false);
    s.hero(hero)
        .set_combine_lock("item_recipe_wind_waker", false);
    s.advance(100.ms());
    assert!(s.view(hero).has_item("item_wind_waker"));

    s.advance(10.1.s());
    let slot = s.view(hero).item_slot("item_wind_waker");
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_any_rejected();

    let g_sell = s.player(hero).gold();
    s.hero(hero).sell("item_wind_waker");
    assert_eq!(s.player(hero).gold(), g_sell + 3400);

    s.hero(hero).at(fountain);
    s.advance(100.ms());
    s.hero(hero).buy("item_recipe_wind_waker");
    s.advance(10.1.s());
    let g_rec = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_wind_waker");
    assert_eq!(s.player(hero).gold(), g_rec + 700);
}

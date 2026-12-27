//! Non-VScript Secret Shop & economy tests for Mystic Staff (`item_mystic_staff`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn mystic_staff_requires_secret_shop_costs_2800_and_sellback_rules() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([Seat::rad(HeroId::LINA), Seat::dire(HeroId::EARTHSHAKER)])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(3000);
    s.advance(100.ms());

    // Main fountain shop rejects Secret Shop item.
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_mystic_staff"),
        })
        .expect_any_rejected();
    assert_eq!(s.player(hero).gold(), g0);
    assert!(!s.view(hero).has_item("item_mystic_staff"));

    // Secret Shop sells Mystic Staff for exact 2800g.
    s.hero(hero).at(secret);
    s.advance(100.ms());
    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_mystic_staff");
    assert_eq!(s.player(hero).gold(), g1 - 2800);
    assert!(s.view(hero).has_item("item_mystic_staff"));

    // Full 100% refund within 10s grace (+2800g).
    s.advance(4.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_mystic_staff");
    assert_eq!(s.player(hero).gold(), g2 + 2800);

    // Past 10s grace -> 50% refund (+1400g).
    s.hero(hero).buy("item_mystic_staff");
    s.advance(10.5.s());
    let g3 = s.player(hero).gold();
    s.hero(hero).sell("item_mystic_staff");
    assert_eq!(s.player(hero).gold(), g3 + 1400);
}

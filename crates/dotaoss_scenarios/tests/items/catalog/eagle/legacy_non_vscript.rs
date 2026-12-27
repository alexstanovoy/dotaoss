//! Secret Shop, economy & sellback tests for `item_eagle` (uses `Order::Buy` / gold reads).

use dotaoss_proto::{Fixed, HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer, item};

#[test]
fn eagle_secret_shop_only_cost_full_refund_and_half_sellback() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::SNIPER, HeroId::LION);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(5000);

    // Eaglesong is Secret Shop only: buying at home fountain is rejected.
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_eagle"),
        })
        .expect_rejected(RejectReason::NotAtShop);

    // Buying at Secret Shop costs exact 2800 gold and adds +25 AGI (+25/6 armor).
    s.hero(hero).at(secret);
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_eagle");
    assert_eq!(g0 - s.player(hero).gold(), 2800);
    assert_eq!(s.view(hero).armor, Fixed::from_ratio(52, 6));
    assert_eq!(
        s.view(hero).try_item("item_eagle").unwrap().sell_price(),
        Some(2800)
    );

    // Sell within 10s grace window at Secret Shop refunds 100% (2800 gold).
    s.advance(2.s());
    assert_eq!(
        s.view(hero).try_item("item_eagle").unwrap().sell_price(),
        Some(2800)
    );
    s.hero(hero).sell("item_eagle");
    assert!(!s.view(hero).has_item("item_eagle"));
    assert_eq!(s.view(hero).armor, Fixed::from_ratio(9, 2));

    // Sell after 10s grace window refunds 50% (1400 gold).
    s.hero(hero).buy("item_eagle");
    s.advance(11.s());
    assert_eq!(
        s.view(hero).try_item("item_eagle").unwrap().sell_price(),
        Some(1400)
    );
    s.hero(hero).sell("item_eagle");
    assert!(!s.view(hero).has_item("item_eagle"));
    assert_eq!(s.view(hero).armor, Fixed::from_ratio(9, 2));
}

//! Secret Shop, economy & sellback tests for `item_tiara_of_selemene` (uses `Order::Buy` / gold reads).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer, item};

#[test]
fn tiara_of_selemene_secret_shop_only_cost_refund_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::LION, HeroId::EARTHSHAKER);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(3000);

    // Tiara of Selemene is Secret Shop only.
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_tiara_of_selemene"),
        })
        .expect_rejected(RejectReason::NotAtShop);

    // Purchase at Secret Shop costs exact 1700 gold.
    s.hero(hero).at(secret);
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_tiara_of_selemene");
    assert_eq!(g0 - s.player(hero).gold(), 1700);
    assert_eq!(
        s.view(hero)
            .try_item("item_tiara_of_selemene")
            .unwrap()
            .sell_price(),
        Some(1700)
    );

    // Sell within 10s refunds 100% (1700).
    s.advance(2.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_tiara_of_selemene")
            .unwrap()
            .sell_price(),
        Some(1700)
    );
    s.hero(hero).sell("item_tiara_of_selemene");
    assert!(!s.view(hero).has_item("item_tiara_of_selemene"));

    // Sell after 10s refunds 50% (850).
    s.hero(hero).buy("item_tiara_of_selemene");
    s.advance(11.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_tiara_of_selemene")
            .unwrap()
            .sell_price(),
        Some(850)
    );
    s.hero(hero).sell("item_tiara_of_selemene");
    assert!(!s.view(hero).has_item("item_tiara_of_selemene"));
}

//! Shop economy & sellback tests for `item_gloves` (uses `Order::Buy` / gold reads).

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn gloves_shop_cost_full_refund_and_half_sellback() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::ANTIMAGE, HeroId::LION);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(1000);

    // Purchase costs exact 450 gold and adds +20 attack speed.
    let as0 = s.view(hero).attack_speed;
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_gloves");
    assert_eq!(g0 - s.player(hero).gold(), 450);
    assert_eq!(
        s.view(hero).attack_speed,
        as0 + dotaoss_proto::Fixed::from_int(20)
    );

    // Sell within 10s refunds 100% (450 gold).
    s.advance(2.s());
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_gloves");
    assert_eq!(s.player(hero).gold() - g1, 450);
    assert_eq!(s.view(hero).attack_speed, as0);

    // Sell after 10s refunds 50% (225 gold).
    s.hero(hero).buy("item_gloves");
    s.advance(11.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell("item_gloves");
    assert_eq!(s.player(hero).gold() - g2, 225);
    assert_eq!(s.view(hero).attack_speed, as0);
}

//! Non-VScript shop stock timing (opens at 3:00 game clock / `ItemInitialStockTime = 270s` from
//! `-1:30`), restock, and proportional sellback coverage for Infused Raindrops
//! (`item_infused_raindrop`).

use dotaoss_proto::{HeroId, ItemId, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn infused_raindrop_stock_opening_and_proportional_sellback() {
    let (mut s, [pudge, foe]) = TestServer::fountain_duel(HeroId::PUDGE, HeroId::SVEN);
    s.hero(pudge).set_gold(2000);

    // Initial stock is 0 before 3:00 game time.
    assert_eq!(
        s.view_of(pudge)
            .stock_of(Team::Radiant, ItemId::INFUSED_RAINDROP)
            .unwrap()
            .left,
        0
    );

    s.start_game();
    s.set_game_time(179);
    assert_eq!(
        s.view_of(pudge)
            .stock_of(Team::Radiant, ItemId::INFUSED_RAINDROP)
            .unwrap()
            .left,
        0
    );

    // At 3:00 (180s game clock = 270s after -1:30), stock opens to 1.
    s.set_game_time(180);
    assert_eq!(
        s.view_of(pudge)
            .stock_of(Team::Radiant, ItemId::INFUSED_RAINDROP)
            .unwrap()
            .left,
        1
    );

    // Buy for 225g; spend 3 of 6 charges; after 10s sellback is proportional (50% of half = 56g).
    let g_pre = s.player(pudge).gold();
    s.hero(pudge).buy("item_infused_raindrop");
    assert!((224..=225).contains(&(g_pre - s.player(pudge).gold())));
    assert_eq!(s.view(pudge).item_charges(ItemId::INFUSED_RAINDROP), 6);

    for _ in 0..3 {
        s.hero(foe)
            .hit(pudge, 200, dotaoss_proto::DamageKind::Magical);
        s.advance(7.2.s());
    }
    assert_eq!(s.view(pudge).item_charges(ItemId::INFUSED_RAINDROP), 3);

    let g_sell = s.player(pudge).gold();
    s.hero(pudge).sell("item_infused_raindrop");
    // Proportional 50% sellback of 3/6 charges of 225g = floor(225 * 0.5 * 3 / 6) = 56g.
    assert!((56..=57).contains(&(s.player(pudge).gold() - g_sell)));
}

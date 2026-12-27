//! Non-VScript shop, combine, ALWAYS-disassemble, lock-combine, and sellback rules for Vanguard.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn vanguard_shop_combine_always_disassemble_lock_and_sellback() {
    let (mut s, [axe]) = TestServer::arena([Seat::rad(HeroId::AXE).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(axe).at(secret).stop();
    s.set_unreliable_gold(axe, 4000);

    // Vitality Booster (1000, Secret) + Ring of Health (700, Secret) -> Vanguard (1700 total, 0 recipe).
    s.hero(axe)
        .buy("item_vitality_booster")
        .buy("item_ring_of_health");
    assert!(s.view(axe).has_item("item_vanguard"));
    assert_eq!(
        s.view(axe).try_item("item_vanguard").unwrap().sell_price(),
        Some(1700)
    );

    // Past 10s grace: sellback drops to 50% (850g), yet DOTA_ITEM_DISASSEMBLE_ALWAYS still disassembles!
    s.advance(12.s());
    assert_eq!(
        s.view(axe).try_item("item_vanguard").unwrap().sell_price(),
        Some(850)
    );
    s.hero(axe).disassemble("item_vanguard");
    s.advance(100.ms());
    assert!(!s.view(axe).has_item("item_vanguard"));
    assert!(s.view(axe).has_item("item_vitality_booster"));
    assert!(s.view(axe).has_item("item_ring_of_health"));

    // Components stay combine-locked until unlocked.
    s.advance(200.ms());
    assert!(!s.view(axe).has_item("item_vanguard"));
    s.hero(axe)
        .set_combine_lock("item_vitality_booster", false)
        .set_combine_lock("item_ring_of_health", false);
    assert!(s.view(axe).has_item("item_vanguard"));

    // Sell returns 850g (verified via sell_price and gold delta on a non-passive-gold tick).
    s.advance(100.ms());
    let g_pre = s.player(axe).gold();
    s.hero(axe).sell("item_vanguard");
    assert!(!s.view(axe).has_item("item_vanguard"));
    assert_eq!(s.player(axe).gold() - g_pre, 850);
}

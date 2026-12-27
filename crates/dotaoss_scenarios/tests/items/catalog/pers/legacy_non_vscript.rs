//! Non-VScript shop, combine, lock-combine, ALWAYS-disassemble, and sellback rules for Perseverance.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn pers_shop_combine_always_disassemble_lock_and_sellback() {
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(lion).at(secret).stop();
    s.set_unreliable_gold(lion, 4000);

    // Ring of Health (700, Secret Shop) + Void Stone (700, Secret Shop) -> Perseverance (1400 total, 0 recipe).
    s.hero(lion)
        .buy("item_ring_of_health")
        .buy("item_void_stone");
    assert!(s.view(lion).has_item("item_pers"));
    assert_eq!(
        s.view(lion).try_item("item_pers").unwrap().sell_price(),
        Some(1400)
    );

    // Wait past 10s grace -> sellback drops to 50% (700g), yet DOTA_ITEM_DISASSEMBLE_ALWAYS still works!
    s.advance(12.s());
    assert_eq!(
        s.view(lion).try_item("item_pers").unwrap().sell_price(),
        Some(700)
    );
    s.hero(lion).disassemble("item_pers");
    s.advance(100.ms());
    assert!(!s.view(lion).has_item("item_pers"));
    assert!(s.view(lion).has_item("item_ring_of_health"));
    assert!(s.view(lion).has_item("item_void_stone"));

    // Disassembled components are combine-locked (do not immediately re-combine).
    s.advance(200.ms());
    assert!(!s.view(lion).has_item("item_pers"));

    // Unlocking both re-combines into Perseverance!
    s.hero(lion)
        .set_combine_lock("item_ring_of_health", false)
        .set_combine_lock("item_void_stone", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_pers"));

    // Sell after 10s returns 50% (700g).
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_pers");
    assert_eq!(s.player(lion).gold() - g_pre, 700);
}

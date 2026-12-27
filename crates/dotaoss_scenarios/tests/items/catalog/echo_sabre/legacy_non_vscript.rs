//! Non-VScript shop, combine, ALWAYS-disassemble, lock-combine, and sellback rules for Echo Sabre.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn echo_sabre_shop_combine_always_disassemble_and_sellback() {
    let (mut s, [axe]) = TestServer::arena([Seat::rad(HeroId::AXE).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(axe).at(home).stop();
    s.set_unreliable_gold(axe, 5000);

    // Ogre Axe (1000, Home) + Broadsword (1000, Home) + Void Stone (700, Secret) = 2700g (0 recipe).
    s.hero(axe).buy("item_ogre_axe").buy("item_broadsword");
    s.hero(axe).at(secret).stop();
    s.advance(100.ms());
    s.hero(axe).buy("item_void_stone");
    assert!(s.view(axe).has_item("item_echo_sabre"));
    assert_eq!(
        s.view(axe)
            .try_item("item_echo_sabre")
            .unwrap()
            .sell_price(),
        Some(2700)
    );

    // Past 10s grace: sellback = 50% (1350g), yet DOTA_ITEM_DISASSEMBLE_ALWAYS still works!
    s.advance(12.s());
    assert_eq!(
        s.view(axe)
            .try_item("item_echo_sabre")
            .unwrap()
            .sell_price(),
        Some(1350)
    );
    s.hero(axe).disassemble("item_echo_sabre");
    s.advance(100.ms());
    assert!(!s.view(axe).has_item("item_echo_sabre"));
    assert!(s.view(axe).has_item("item_ogre_axe"));
    assert!(s.view(axe).has_item("item_broadsword"));
    assert!(s.view(axe).has_item("item_void_stone"));

    // Unlock all 3 -> re-combines into Echo Sabre; sell returns 1350g.
    s.hero(axe)
        .set_combine_lock("item_ogre_axe", false)
        .set_combine_lock("item_broadsword", false)
        .set_combine_lock("item_void_stone", false);
    assert!(s.view(axe).has_item("item_echo_sabre"));
    let g_pre = s.player(axe).gold();
    s.hero(axe).sell("item_echo_sabre");
    assert_eq!(s.player(axe).gold() - g_pre, 1350);
}

//! Non-VScript shop, gold refund, disassembly, and Phase Boots combine rules for Blades of Attack.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn blades_of_attack_shop_cost_refund_non_disassemblable_and_phase_boots_combine() {
    let (mut s, [axe]) = TestServer::arena([Seat::rad(HeroId::AXE).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(axe).at(home).stop();
    s.set_unreliable_gold(axe, 2000);

    // Exact cost: 450 gold at home shop.
    let g0 = s.player(axe).gold();
    s.hero(axe).buy("item_blades_of_attack");
    assert_eq!(g0 - s.player(axe).gold(), 450);
    assert!(s.view(axe).has_item("item_blades_of_attack"));
    assert_eq!(
        s.view(axe)
            .try_item("item_blades_of_attack")
            .unwrap()
            .sell_price(),
        Some(450)
    );

    // Backpack swap inside fountain grace has zero 6s mute (solo Axe: 59 + 9 = 68).
    s.hero(axe).backpack("item_blades_of_attack", 0);
    s.advance(100.ms());
    s.hero(axe).unbackpack("item_blades_of_attack", 0);
    s.advance(100.ms());
    assert_eq!(s.view(axe).attack_damage, 68);

    // Within 10s grace: full 450g refund.
    s.advance(5.s());
    assert_eq!(
        s.view(axe)
            .try_item("item_blades_of_attack")
            .unwrap()
            .sell_price(),
        Some(450)
    );
    let g_pre = s.player(axe).gold();
    s.hero(axe).sell("item_blades_of_attack");
    assert_eq!(s.player(axe).gold() - g_pre, 450);

    // After 10s: 50% sellback (225g).
    s.hero(axe).buy("item_blades_of_attack");
    s.advance(11.s());
    assert_eq!(
        s.view(axe)
            .try_item("item_blades_of_attack")
            .unwrap()
            .sell_price(),
        Some(225)
    );
    let g_pre = s.player(axe).gold();
    s.hero(axe).sell("item_blades_of_attack");
    assert_eq!(s.player(axe).gold() - g_pre, 225);

    // Auto-combines with Boots of Speed (500) + Chainmail (500) into Phase Boots (1450 total, 0 recipe).
    s.set_unreliable_gold(axe, 2000);
    s.hero(axe)
        .buy("item_boots")
        .buy("item_chainmail")
        .buy("item_blades_of_attack");
    assert!(s.view(axe).has_item("item_phase_boots"));
    assert!(!s.view(axe).has_item("item_blades_of_attack"));
    assert_eq!(
        s.view(axe)
            .try_item("item_phase_boots")
            .unwrap()
            .sell_price(),
        Some(1450)
    );
}

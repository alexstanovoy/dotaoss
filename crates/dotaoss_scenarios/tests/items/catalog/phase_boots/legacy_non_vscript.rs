//! Shop cost (1450g, 0g recipe), lock-combine, and 10s disassemble grace tests for
//! `item_phase_boots` + `item_recipe_phase_boots`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn phase_boots_shop_cost_combine_lock_and_disassemble_grace() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::EARTHSHAKER, HeroId::LION);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(5000);

    // Boots (500) + Chainmail (500) + Blades of Attack (450) = 1450 (0g recipe).
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_boots");
    assert_eq!(g0 - s.player(hero).gold(), 500);
    s.hero(hero).set_combine_lock("item_boots", true);
    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_chainmail");
    assert_eq!(g1 - s.player(hero).gold(), 500);
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_blades_of_attack");
    assert_eq!(g2 - s.player(hero).gold(), 450);
    assert!(!s.view(hero).has_item("item_phase_boots"));

    // Unlock -> combines into Phase Boots (sell price 1450 within 10s).
    s.hero(hero).set_combine_lock("item_boots", false);
    s.wait_for_item(hero, "item_phase_boots", 1.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_phase_boots")
            .unwrap()
            .sell_price(),
        Some(1450)
    );

    // Disassemble within 10s returns Boots + Chainmail + Blades of Attack (no recipe item).
    s.advance(2.s());
    s.hero(hero).disassemble("item_phase_boots");
    s.wait_for_item_gone(hero, "item_phase_boots", 1.s());
    assert!(s.view(hero).has_item("item_boots"));
    assert!(s.view(hero).has_item("item_chainmail"));
    assert!(s.view(hero).has_item("item_blades_of_attack"));

    // Re-combine, wait >10s -> disassemble rejected, sell price = 725 (50% of 1450).
    s.hero(hero)
        .set_combine_lock("item_boots", false)
        .set_combine_lock("item_chainmail", false)
        .set_combine_lock("item_blades_of_attack", false);
    s.wait_for_item(hero, "item_phase_boots", 1.s());
    s.advance(11.s());
    let slot = s.view(hero).item_slot("item_phase_boots");
    assert!(
        !s.hero(hero)
            .try_order(Order::Disassemble { slot })
            .is_accepted()
    );
    assert_eq!(
        s.view(hero)
            .try_item("item_phase_boots")
            .unwrap()
            .sell_price(),
        Some(725)
    );
}

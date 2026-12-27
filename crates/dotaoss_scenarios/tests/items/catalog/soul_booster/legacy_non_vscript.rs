//! Non-VScript shop, lock-combine, and disassembly tests for Soul Booster (`item_soul_booster`).
//!
//! Kept separate because `Order::Buy`, `Order::Disassemble`, `Order::SetCombineLock`,
//! `player().gold()`, and Secret Shop zone checks are outside VScript oracle export.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn soul_booster_secret_shop_combine_lock_and_grace_disassemble() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::AXE);
    s.start_game();
    s.hero(hero).set_gold(20_000);

    // All three components are Secret Shop (1200 + 1000 + 800 = 3000g).
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(secret);
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_point_booster")
        .buy("item_vitality_booster")
        .buy("item_energy_booster");
    assert_eq!(g0 - s.player(hero).gold(), 3000);
    assert!(s.view(hero).has_item("item_soul_booster"));

    // Within 10s grace window, Soul Booster can be disassembled into its 3 locked components.
    s.hero(hero).disassemble("item_soul_booster");
    assert!(!s.view(hero).has_item("item_soul_booster"));
    assert!(s.view(hero).has_item("item_point_booster"));
    assert!(s.view(hero).has_item("item_vitality_booster"));
    assert!(s.view(hero).has_item("item_energy_booster"));

    // Unlocking the locked components re-combines them into Soul Booster.
    s.hero(hero)
        .set_combine_lock("item_point_booster", false)
        .set_combine_lock("item_vitality_booster", false)
        .set_combine_lock("item_energy_booster", false);
    assert!(s.view(hero).has_item("item_soul_booster"));

    // After the 10s grace window, DisassembleRule::Default forbids disassembly, and sellback is 50% (1500g).
    s.advance(11.s());
    s.hero(hero)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_soul_booster");
    assert_eq!(s.player(hero).gold() - g1, 1500);
}

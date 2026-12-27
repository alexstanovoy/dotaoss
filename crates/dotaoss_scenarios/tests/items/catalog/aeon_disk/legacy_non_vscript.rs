//! Non-VScript shop, Secret Shop, paid recipe cost, lock-combine, 10 s grace disassemble,
//! and sellback tests for Aeon Disk (`item_aeon_disk` + `item_recipe_aeon_disk`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, Secret Shop restriction,
//! `Order::LockCombine`, `Order::Disassemble`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn aeon_disk_shop_secret_components_recipe_cost_lock_disassemble_and_sellback() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(lion).at(secret).set_gold(10_000);

    // Pre-horn (0 passive GPM): Vitality Booster (1000 secret) + Energy Booster (800 secret)
    // + Recipe (1200) = 3000 exact gold.
    let mut spent = 0i32;
    for part in ["item_vitality_booster", "item_energy_booster"] {
        let g = s.player(lion).gold();
        s.hero(lion).buy(part);
        spent += g - s.player(lion).gold();
    }
    s.hero(lion)
        .at(home)
        .set_combine_lock("item_vitality_booster", true);
    let gr = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_aeon_disk");
    spent += gr - s.player(lion).gold();
    assert_eq!(spent, 3000);
    assert!(!s.view(lion).has_item("item_aeon_disk"));

    // Unlocking auto-combines into Aeon Disk with 6 s initial CD.
    s.hero(lion)
        .set_combine_lock("item_vitality_booster", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_aeon_disk"));

    // Start match clock so 10 s refund/disassemble grace timer runs.
    s.start_game();
    s.advance(2.s());
    s.hero(lion).disassemble("item_aeon_disk");
    assert!(!s.view(lion).has_item("item_aeon_disk"));
    for part in [
        "item_vitality_booster",
        "item_energy_booster",
        "item_recipe_aeon_disk",
    ] {
        assert!(s.view(lion).has_item(part), "missing {part}");
        s.hero(lion).set_combine_lock(part, false);
    }
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_aeon_disk"));

    // Past 10 s grace window, disassemble is refused and sellback is 50% (1500 gold).
    s.advance(11.s());
    let slot = s.view(lion).item_slot("item_aeon_disk");
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_aeon_disk");
    assert!((1500..=1501).contains(&(s.player(lion).gold() - g_pre)));

    // Paid recipe alone costs 1200 gold, 100% refund within 10 s, 50% (600) after 10 s.
    let g0 = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_aeon_disk");
    assert!((1199..=1200).contains(&(g0 - s.player(lion).gold())));
    s.advance(11.s());
    let g1 = s.player(lion).gold();
    s.hero(lion).sell("item_recipe_aeon_disk");
    assert!((600..=601).contains(&(s.player(lion).gold() - g1)));
}

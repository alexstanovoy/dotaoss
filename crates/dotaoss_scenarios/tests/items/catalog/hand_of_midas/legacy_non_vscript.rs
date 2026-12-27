//! Non-VScript shop, paid recipe cost, lock-combine, DisassembleRule::Never, exact unreliable
//! Transmute gold, and sellback tests for Hand of Midas (`item_hand_of_midas` +
//! `item_recipe_hand_of_midas`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, unreliable gold queries,
//! `Order::LockCombine`, `Order::Disassemble`.

use dotaoss_core::NeutralKind;
use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn hand_of_midas_shop_recipe_cost_never_disassemble_unreliable_gold_and_sellback() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(lion).at(home).set_gold(10_000);

    // Pre-horn (0 passive GPM): assemble Gloves of Haste (450) + Recipe (1750) = 2200 exact gold.
    let mut spent = 0i32;
    let g_gloves = s.player(lion).gold();
    s.hero(lion).buy("item_gloves");
    spent += g_gloves - s.player(lion).gold();
    s.hero(lion).set_combine_lock("item_gloves", true);
    let g_rec = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_hand_of_midas");
    spent += g_rec - s.player(lion).gold();
    assert_eq!(spent, 2200);
    assert!(!s.view(lion).has_item("item_hand_of_midas"));

    // Unlocking auto-combines into Hand of Midas.
    s.hero(lion).set_combine_lock("item_gloves", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_hand_of_midas"));

    // ItemDisassembleRule = NEVER: cannot disassemble even inside the 10 s window!
    let slot = s.view(lion).item_slot("item_hand_of_midas");
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // Transmute grants exactly +160 unreliable gold (move to arena away from fountain tower!).
    s.hero(lion).at(dotaoss_testkit::ARENA_WEST);
    let kobold =
        s.spawn_demo_neutral_at(lion, NeutralKind::Kobold, dotaoss_testkit::arena_east(200));
    s.advance(100.ms());
    let unrel0 = s.player(lion).unreliable_gold().unwrap();
    let rel0 = s.player(lion).reliable_gold();
    s.hero(lion)
        .use_item_on("item_hand_of_midas", kobold)
        .until_cast();
    assert_eq!(s.player(lion).unreliable_gold().unwrap() - unrel0, 160);
    assert_eq!(s.player(lion).reliable_gold() - rel0, 0);
    s.hero(lion).at(home);

    // Start match clock so 10 s refund grace timer runs; sellback after 10 s = 50% (1100 gold).
    s.start_game();
    s.advance(11.s());
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_hand_of_midas");
    assert!((1100..=1101).contains(&(s.player(lion).gold() - g_pre)));

    // Paid recipe alone costs 1750 gold, 100% refund within 10 s, 50% (875) after 10 s.
    let g0 = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_hand_of_midas");
    assert!((1749..=1750).contains(&(g0 - s.player(lion).gold())));
    s.advance(2.s());
    let g1 = s.player(lion).gold();
    s.hero(lion).sell("item_recipe_hand_of_midas");
    assert!((1750..=1751).contains(&(s.player(lion).gold() - g1)));

    s.hero(lion).buy("item_recipe_hand_of_midas");
    s.advance(11.s());
    let g2 = s.player(lion).gold();
    s.hero(lion).sell("item_recipe_hand_of_midas");
    assert!((875..=876).contains(&(s.player(lion).gold() - g2)));
}

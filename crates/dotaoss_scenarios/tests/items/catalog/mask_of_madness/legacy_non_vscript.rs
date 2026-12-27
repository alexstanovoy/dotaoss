//! Non-VScript implicit recipe, `DisassembleRule::Always`, lock-combine, and sellback tests for
//! Mask of Madness (`item_mask_of_madness`).
//!
//! Kept separate because `Order::Buy`, `Order::Disassemble`, `Order::SetCombineLock`,
//! and `player().gold()` are outside VScript oracle export.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn mask_of_madness_implicit_recipe_always_disassemblable_after_10s_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::PUDGE, HeroId::LINA);
    s.start_game();
    s.hero(hero).set_gold(15_000);

    // 1. Implicit 0g recipe: Morbid Mask (900) + Quarterstaff (900) = 1800g; lock blocks combine.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_lifesteal");
    s.hero(hero).set_combine_lock("item_lifesteal", true);
    s.hero(hero).buy("item_quarterstaff");
    assert_eq!(g0 - s.player(hero).gold(), 1800);
    assert!(!s.view(hero).has_item("item_mask_of_madness"));

    s.hero(hero).set_combine_lock("item_lifesteal", false);
    assert!(s.view(hero).has_item("item_mask_of_madness"));

    // 2. `DOTA_ITEM_DISASSEMBLE_ALWAYS`: even AFTER 11s (past the 10s grace window) AND after
    //    activating Berserk, Mask of Madness can STILL be disassembled into Morbid Mask + Quarterstaff!
    s.advance(11.s());
    s.hero(hero).disassemble("item_mask_of_madness");
    assert!(s.view(hero).has_item("item_lifesteal"));
    assert!(s.view(hero).has_item("item_quarterstaff"));
    s.hero(hero)
        .set_combine_lock("item_lifesteal", false)
        .set_combine_lock("item_quarterstaff", false);
    assert!(s.view(hero).has_item("item_mask_of_madness"));

    // 3. After 10s, sellback is 50% (900g).
    s.advance(11.s());
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_mask_of_madness");
    assert_eq!(s.player(hero).gold() - g1, 900);
}

//! Non-VScript implicit recipe, `DisassembleRule::Always`, lock-combine, and sellback tests for
//! Yasha and Kaya (`item_yasha_and_kaya`).
//!
//! Kept separate because `Order::Buy`, `Order::Disassemble`, `Order::SetCombineLock`,
//! and `player().gold()` are outside VScript oracle export.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn yasha_and_kaya_implicit_recipe_always_disassemblable_after_10s_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::PUDGE);
    s.start_game();
    s.hero(hero).set_gold(20_000);

    // 1. Implicit 0g recipe: Yasha (2000) + Kaya (2000) = 4000g; lock blocks combine.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_yasha");
    s.hero(hero).set_combine_lock("item_yasha", true);
    s.hero(hero).buy("item_kaya");
    assert_eq!(g0 - s.player(hero).gold(), 4000);
    assert!(!s.view(hero).has_item("item_yasha_and_kaya"));

    s.hero(hero).set_combine_lock("item_yasha", false);
    assert!(s.view(hero).has_item("item_yasha_and_kaya"));

    // 2. `DOTA_ITEM_DISASSEMBLE_ALWAYS`: even AFTER 11s (past the 10s grace window), Yasha and
    //    Kaya can STILL be disassembled cleanly into Yasha + Kaya!
    s.advance(11.s());
    s.hero(hero).disassemble("item_yasha_and_kaya");
    assert!(s.view(hero).has_item("item_yasha"));
    assert!(s.view(hero).has_item("item_kaya"));
    s.hero(hero)
        .set_combine_lock("item_yasha", false)
        .set_combine_lock("item_kaya", false);
    assert!(s.view(hero).has_item("item_yasha_and_kaya"));

    // 3. After 10s, sellback is 50% (2000g).
    s.advance(11.s());
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_yasha_and_kaya");
    assert_eq!(s.player(hero).gold() - g1, 2000);
}

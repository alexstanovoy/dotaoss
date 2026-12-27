//! Non-VScript shop recipe (`item_recipe_shivas_guard` 1250 + Platemail 1400 [Secret] +
//! Splintmail 950 + Chasm Stone 900 = 4500), combine-lock, non-disassemblable rule, and 50%
//! sellback coverage for Shiva's Guard (`item_shivas_guard`, Dota 7.42a build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn shivas_guard_recipe_secret_shop_combine_sellback_and_disassemble() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(6),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 20_000);

    // Recipe standalone costs 1250 gold and cannot be activated.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_shivas_guard");
    assert_eq!(g0 - s.player(hero).gold(), 1250);
    s.hero(hero)
        .try_use_item("item_recipe_shivas_guard")
        .expect_any_rejected();

    // Base shop components (Splintmail 950 + Chasm Stone 900), lock Chasm Stone.
    let g1 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_splintmail")
        .buy("item_chasm_stone")
        .set_combine_lock("item_chasm_stone", true);
    assert_eq!(g1 - s.player(hero).gold(), 950 + 900);

    // Platemail (1400) is Secret Shop only; locked Chasm Stone blocks combine until unlocked.
    s.hero(hero).at(secret);
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_platemail");
    assert_eq!(g2 - s.player(hero).gold(), 1400);
    assert!(!s.view(hero).has_item("item_shivas_guard"));

    // Unlock auto-combines into Shiva's Guard (total cost 4500 = 1400+950+900+1250).
    s.hero(hero).set_combine_lock("item_chasm_stone", false);
    assert!(s.view(hero).has_item("item_shivas_guard"));
    assert!(!s.view(hero).has_item("item_recipe_shivas_guard"));

    // Cannot disassemble after 10s grace.
    s.advance(11.s());
    let slot = s.view(hero).slot_of(item("item_shivas_guard")).unwrap();
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // 50% sellback = 2250 gold.
    s.hero(hero).at(home);
    let g_sell = s.player(hero).gold();
    s.hero(hero).sell("item_shivas_guard");
    assert_eq!(s.player(hero).gold() - g_sell, 2250);
}

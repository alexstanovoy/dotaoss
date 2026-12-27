//! Non-VScript shop recipe (`item_recipe_helm_of_the_dominator` 1125 + Helm of Iron Will 975 +
//! Crown 450 = 2550), combine-lock, non-disassemblable rule, and 10s refund vs 50% sellback
//! coverage for Helm of the Dominator (`item_helm_of_the_dominator`, Dota 7.42a build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn helm_of_the_dominator_recipe_combine_sellback_and_disassemble() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(6),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 15_000);

    // Recipe standalone costs 1125 gold and cannot be activated.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_helm_of_the_dominator");
    assert_eq!(g0 - s.player(hero).gold(), 1125);
    s.hero(hero)
        .try_use_item("item_recipe_helm_of_the_dominator")
        .expect_any_rejected();

    // Combine-lock on Crown blocks auto-combine until unlocked.
    let g1 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_crown")
        .set_combine_lock("item_crown", true)
        .buy("item_helm_of_iron_will");
    assert_eq!(g1 - s.player(hero).gold(), 450 + 975);
    assert!(!s.view(hero).has_item("item_helm_of_the_dominator"));

    // Unlock auto-combines into Helm of the Dominator (total cost 2550 = 975+450+1125).
    s.hero(hero).set_combine_lock("item_crown", false);
    assert!(s.view(hero).has_item("item_helm_of_the_dominator"));
    assert!(!s.view(hero).has_item("item_recipe_helm_of_the_dominator"));

    // Cannot disassemble after 10s grace.
    s.advance(11.s());
    let slot = s
        .view(hero)
        .slot_of(item("item_helm_of_the_dominator"))
        .unwrap();
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // 50% sellback = 1275 gold; 10s full refund on fresh purchase = 2550 gold.
    s.hero(hero).at(home);
    let g_sell = s.player(hero).gold();
    s.hero(hero).sell("item_helm_of_the_dominator");
    assert_eq!(s.player(hero).gold() - g_sell, 1275);

    let g_buy = s.player(hero).gold();
    s.hero(hero).buy("item_helm_of_the_dominator");
    assert_eq!(g_buy - s.player(hero).gold(), 2550);
    let g_ref = s.player(hero).gold();
    s.hero(hero).sell("item_helm_of_the_dominator");
    assert_eq!(s.player(hero).gold() - g_ref, 2550);
}

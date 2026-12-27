//! Non-VScript shop recipe (`item_recipe_armlet` 625 + Helm 975 + Gloves 450 + Blades 450 = 2500),
//! combine-lock, non-disassemblable rule, and 10s refund vs 50% sellback coverage for Armlet of
//! Mordiggian (`item_armlet`, Dota 7.42a build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn armlet_recipe_combine_sellback_and_disassemble() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(6),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 10_000);

    // Recipe standalone costs 625 gold and cannot be activated.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_armlet");
    assert_eq!(g0 - s.player(hero).gold(), 625);
    assert!(s.view(hero).has_item("item_recipe_armlet"));
    s.hero(hero)
        .try_use_item("item_recipe_armlet")
        .expect_any_rejected();

    // Combine-lock on Helm of Iron Will blocks auto-combine until unlocked.
    let g1 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_helm_of_iron_will")
        .set_combine_lock("item_helm_of_iron_will", true)
        .buy("item_gloves")
        .buy("item_blades_of_attack");
    assert_eq!(g1 - s.player(hero).gold(), 975 + 450 + 450);
    assert!(!s.view(hero).has_item("item_armlet"));

    // Unlocking Helm auto-combines into Armlet (total cost 2500 = 975+450+450+625).
    s.hero(hero)
        .set_combine_lock("item_helm_of_iron_will", false);
    assert!(s.view(hero).has_item("item_armlet"));
    assert!(!s.view(hero).has_item("item_recipe_armlet"));

    // Disassemble within 10s grace returns components + recipe (or after 10s is rejected).
    s.advance(11.s());
    let slot = s.view(hero).slot_of(item("item_armlet")).unwrap();
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // 50% sellback after 10s grace = 1250 gold.
    s.hero(hero).at(home);
    let g_sell = s.player(hero).gold();
    s.hero(hero).sell("item_armlet");
    assert_eq!(s.player(hero).gold() - g_sell, 1250);

    // 10s full refund on fresh direct purchase = 2500 gold.
    let g_buy = s.player(hero).gold();
    s.hero(hero).buy("item_armlet");
    assert_eq!(g_buy - s.player(hero).gold(), 2500);
    let g_ref = s.player(hero).gold();
    s.hero(hero).sell("item_armlet");
    assert_eq!(s.player(hero).gold() - g_ref, 2500);
}

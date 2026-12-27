//! Non-VScript shop recipe (`item_recipe_hydras_breath` 1000 + Specialist's Array 2550 +
//! Dragon Lance 2000 + Orb of Venom 350 = 5900), combine-lock, non-disassemblable rule, and 10s
//! refund vs 50% sellback coverage for Hydra's Breath (`item_hydras_breath`, Dota 7.42a build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn hydras_breath_recipe_combine_sellback_and_disassemble() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(6),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 20_000);

    // Recipe standalone costs 1000 gold and cannot be activated.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_hydras_breath");
    assert_eq!(g0 - s.player(hero).gold(), 1000);
    s.hero(hero)
        .try_use_item("item_recipe_hydras_breath")
        .expect_any_rejected();

    // Combine-lock on Orb of Venom blocks auto-combine until unlocked.
    let g1 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_orb_of_venom")
        .set_combine_lock("item_orb_of_venom", true)
        .buy("item_dragon_lance")
        .buy("item_specialists_array");
    assert_eq!(g1 - s.player(hero).gold(), 350 + 2000 + 2550);
    assert!(!s.view(hero).has_item("item_hydras_breath"));

    // Unlock auto-combines into Hydra's Breath (total cost 5900 = 2550+2000+350+1000).
    s.hero(hero).set_combine_lock("item_orb_of_venom", false);
    assert!(s.view(hero).has_item("item_hydras_breath"));
    assert!(!s.view(hero).has_item("item_recipe_hydras_breath"));

    // Cannot disassemble after 10s grace.
    s.advance(11.s());
    let slot = s.view(hero).slot_of(item("item_hydras_breath")).unwrap();
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // 50% sellback = 2950 gold; 10s full refund on fresh purchase = 5900 gold.
    s.hero(hero).at(home);
    let g_sell = s.player(hero).gold();
    s.hero(hero).sell("item_hydras_breath");
    assert_eq!(s.player(hero).gold() - g_sell, 2950);

    let g_buy = s.player(hero).gold();
    s.hero(hero).buy("item_hydras_breath");
    assert_eq!(g_buy - s.player(hero).gold(), 5900);
    let g_ref = s.player(hero).gold();
    s.hero(hero).sell("item_hydras_breath");
    assert_eq!(s.player(hero).gold() - g_ref, 5900);
}

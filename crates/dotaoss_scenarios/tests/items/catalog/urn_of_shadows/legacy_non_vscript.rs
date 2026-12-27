//! Non-VScript shop recipe (`item_recipe_urn_of_shadows` 370 + Sobi Mask 175 + Ring of Protection
//! 175 + Circlet 155 = 875), combine-lock, non-disassemblable rule, 10s refund vs 50% sellback,
//! and Spirit Vessel charge inheritance on upgrade coverage for Urn of Shadows
//! (`item_urn_of_shadows`, Dota 7.42a build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, item};

#[test]
fn urn_of_shadows_recipe_combine_vessel_charge_inherit_and_sellback() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(6),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 15_000);

    // Recipe standalone costs 370 gold and cannot be activated.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_urn_of_shadows");
    assert_eq!(g0 - s.player(hero).gold(), 370);
    s.hero(hero)
        .try_use_item("item_recipe_urn_of_shadows")
        .expect_any_rejected();

    // Combine-lock on Sobi Mask blocks auto-combine until unlocked.
    let g1 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_sobi_mask")
        .set_combine_lock("item_sobi_mask", true)
        .buy("item_ring_of_protection")
        .buy("item_circlet");
    assert_eq!(g1 - s.player(hero).gold(), 175 + 175 + 155);
    assert!(!s.view(hero).has_item("item_urn_of_shadows"));

    // Unlock auto-combines into Urn of Shadows (total cost 875 = 175+175+155+370).
    s.hero(hero).set_combine_lock("item_sobi_mask", false);
    assert!(s.view(hero).has_item("item_urn_of_shadows"));
    assert!(!s.view(hero).has_item("item_recipe_urn_of_shadows"));

    // Cannot disassemble after 10s grace.
    s.advance(11.s());
    let slot = s.view(hero).slot_of(item("item_urn_of_shadows")).unwrap();
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // Back in the arena, gain 2 charges on Urn, then upgrade to Spirit Vessel -> inherits the 2
    // charges!
    s.hero(hero).at(ARENA_WEST);
    s.hero(foe).at(arena_east(400)).suicide();
    s.advance(200.ms());
    assert_eq!(s.view(hero).item_charges("item_urn_of_shadows"), 2);
    s.hero(hero)
        .at(home)
        .buy("item_diadem")
        .buy("item_recipe_spirit_vessel");
    assert!(s.view(hero).has_item("item_spirit_vessel"));
    assert_eq!(s.view(hero).item_charges("item_spirit_vessel"), 2);

    // Fresh Urn: 10s full refund = 875, after 11s 50% sellback = 437.
    let g_buy = s.player(hero).gold();
    s.hero(hero).buy("item_urn_of_shadows");
    assert_eq!(g_buy - s.player(hero).gold(), 875);
    let g_ref = s.player(hero).gold();
    s.hero(hero).sell("item_urn_of_shadows");
    assert_eq!(s.player(hero).gold() - g_ref, 875);

    s.hero(hero).buy("item_urn_of_shadows");
    s.advance(11.s());
    let g_sell = s.player(hero).gold();
    s.hero(hero).sell("item_urn_of_shadows");
    assert_eq!(s.player(hero).gold() - g_sell, 437);
}

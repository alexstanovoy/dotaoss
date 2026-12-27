//! Non-VScript shop recipe (`item_recipe_essence_distiller` 150 + Urn 875 + Chainmail 500 +
//! Wizard Hat 250 = 1775), Urn charge inheritance on upgrade, True Sight over Shadow Blade in fog,
//! combine-lock, non-disassemblable rule, and 50% sellback coverage for Essence Distiller
//! (`item_essence_distiller`, Dota 7.42a build 7029).

use dotaoss_proto::{EffectId, HeroId, ItemId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, item};

#[test]
fn essence_distiller_recipe_combine_charge_inherit_true_sight_and_sellback() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(6),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .item(ItemId::SHADOW_BLADE),
    ])
    .with_fog()
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 15_000);

    // Recipe standalone costs 150 gold and cannot be activated.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_essence_distiller");
    assert_eq!(g0 - s.player(hero).gold(), 150);
    s.hero(hero)
        .try_use_item("item_recipe_essence_distiller")
        .expect_any_rejected();

    // Buy Urn (875) + earn 2 charges, then buy Chainmail (500, locked) + Wizard Hat (250).
    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_urn_of_shadows");
    assert_eq!(g1 - s.player(hero).gold(), 875);
    s.hero(hero).at(ARENA_WEST);
    s.hero(foe).suicide();
    s.advance(200.ms());
    assert_eq!(s.view(hero).item_charges("item_urn_of_shadows"), 2);
    s.hero(foe).respawn();
    s.advance(100.ms());

    s.hero(hero).at(home);
    let g2 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_chainmail")
        .set_combine_lock("item_chainmail", true)
        .buy("item_wizard_hat");
    assert_eq!(g2 - s.player(hero).gold(), 500 + 250);
    assert!(!s.view(hero).has_item("item_essence_distiller"));

    // Unlocking Chainmail auto-combines into Essence Distiller (total 1775) AND inherits 2 charges!
    s.hero(hero).set_combine_lock("item_chainmail", false);
    assert!(s.view(hero).has_item("item_essence_distiller"));
    assert_eq!(s.view(hero).item_charges("item_essence_distiller"), 2);

    // Cannot disassemble after 10s grace.
    s.advance(11.s());
    let slot = s
        .view(hero)
        .slot_of(item("item_essence_distiller"))
        .unwrap();
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // True Sight over Shadow Blade invisibility while debuffed in fog.
    s.hero(hero).at(ARENA_WEST);
    s.hero(foe).at(arena_east(400));
    s.advance(200.ms());
    s.hero(hero)
        .use_item_on("item_essence_distiller", foe)
        .until_cast();
    s.hero(foe).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.advance(500.ms());
    s.expect_effect(foe, EffectId::SHADOW_BLADE_INVIS);
    assert!(
        s.can_see(hero, foe),
        "Essence Distiller debuff grants True Sight over Shadow Blade"
    );

    // 50% sellback = 887 gold.
    s.hero(hero).at(home);
    let g_sell = s.player(hero).gold();
    s.hero(hero).sell("item_essence_distiller");
    assert_eq!(s.player(hero).gold() - g_sell, 887);
}

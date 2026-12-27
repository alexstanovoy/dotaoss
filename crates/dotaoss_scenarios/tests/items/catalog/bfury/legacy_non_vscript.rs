//! Non-VScript recipe, shop economy, lock-combine, disassembly, Chop Tree, and Observer Ward
//! rejection tests for Battle Fury (`item_bfury` + `item_recipe_bfury`).
//!
//! Kept separate because:
//! - `Order::Buy`, `Order::Disassemble`, `Order::SetCombineLock`, `player().gold()`, and
//!   `s.observer_wards(...)` are outside VScript oracle export.
//! - `dotaoss_testkit` currently exports `UseItemPoint` for `item_bfury` as
//!   `DOTA_UNIT_ORDER_CAST_POSITION` instead of `DOTA_UNIT_ORDER_CAST_TARGET_TREE`.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{DurationExt, Interval, TestServer, offset};

#[test]
fn bfury_recipe_cost_standalone_recipe_lock_disassemble_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::PUDGE, HeroId::LINA);
    s.start_game();
    s.hero(hero).set_gold(20_000);

    // 1. Standalone paid recipe: 400g, non-activatable, 10s full refund.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_bfury");
    assert_eq!(g0 - s.player(hero).gold(), 400);
    s.hero(hero)
        .try_use_item("item_recipe_bfury")
        .expect_any_rejected();
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_recipe_bfury");
    assert_eq!(s.player(hero).gold() - g1, 400);

    // 2. Full build: Perseverance (Ring of Health 700 + Void Stone 700 = 1400, Secret Shop) +
    //    2x Broadsword (2000) + Quelling Blade (100) + Recipe (400) = 3900g.
    let secret = s.secret_shop_pos(Team::Radiant);
    let g2 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_broadsword")
        .buy("item_broadsword")
        .buy("item_quelling_blade");
    s.hero(hero).set_combine_lock("item_quelling_blade", true);
    s.hero(hero).buy("item_recipe_bfury");
    s.hero(hero)
        .at(secret)
        .buy("item_ring_of_health")
        .buy("item_void_stone");
    assert_eq!(g2 - s.player(hero).gold(), 3900);
    assert!(!s.view(hero).has_item("item_bfury"));

    s.hero(hero).set_combine_lock("item_quelling_blade", false);
    assert!(s.view(hero).has_item("item_bfury"));

    // 3. Disassemble within 10s grace window returns components + recipe.
    s.hero(hero).disassemble("item_bfury");
    assert!(s.view(hero).has_item("item_pers"));
    assert!(s.view(hero).has_item("item_broadsword"));
    assert!(s.view(hero).has_item("item_quelling_blade"));
    assert!(s.view(hero).has_item("item_recipe_bfury"));
    for idx in 0..6 {
        let slot = ItemSlot::new(idx).expect("slot");
        if s.view(hero)
            .item_in(slot)
            .is_some_and(|it| it.locked() == Some(true))
        {
            s.hero(hero)
                .try_order(Order::SetCombineLock {
                    slot,
                    locked: false,
                })
                .expect_accepted();
        }
    }
    assert!(s.view(hero).has_item("item_bfury"));

    // 4. After 10s grace window: not disassemblable, 50% sellback (1950g).
    s.advance(11.s());
    s.hero(hero)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g3 = s.player(hero).gold();
    s.hero(hero).sell("item_bfury");
    assert_eq!(s.player(hero).gold() - g3, 1950);
}

/// Battle Fury Chop Tree (`3.0s` CD) works under Silence, is blocked by Mute, and rejects enemy
/// Observer Wards (verified on live Dota 7029: `item_bfury` no longer chops wards).
#[test]
fn bfury_chop_tree_silence_mute_and_rejects_enemy_observer_ward() {
    let (mut s, [melee, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).items(["item_bfury", "item_ward_sentry"]),
        Seat::dire(Hero::LINA).east(220).item("item_ward_observer"),
    ]);

    // 1. Chop planted tree works under Silence (`3.0s` CD) and is blocked by Mute.
    let tree1 = offset(ARENA_WEST, 0, 150);
    let tree2 = offset(ARENA_WEST, 0, -150);
    s.plant_tree(melee, tree1);
    s.plant_tree(melee, tree2);
    s.hero(foe).control(melee, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(melee).use_item_on("item_bfury", tree1).until_cast();
    s.observe(melee)
        .item("item_bfury")
        .cooldown
        .assert_in(Interval::data(
            "Battle Fury Chop Tree 3s CD",
            2.s()..=3.1.s(),
        ));

    s.advance(3.2.s());
    s.hero(foe).control(melee, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.hero(melee)
        .try_use_item_on("item_bfury", tree2)
        .expect_any_rejected();
    s.advance(2.1.s());

    // 2. Enemy Observer Ward (even revealed by Sentry) cannot be chopped by Battle Fury (verified
    //    live on Dota 7029: `alive=true, hp=8, cd=0`).
    s.hero(melee)
        .use_item_on("item_ward_sentry", arena_east(60))
        .until_cast();
    s.hero(foe)
        .use_item_on("item_ward_observer", arena_east(160))
        .until_cast();
    s.advance(200.ms());
    let ward = s.observer_wards(melee, Team::Dire)[0];
    s.hero(melee)
        .try_use_item_on("item_bfury", ward)
        .expect_any_rejected();
    s.observe(ward).alive.assert_true();
}

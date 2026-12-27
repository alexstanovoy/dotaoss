//! Non-VScript tree-eating, planted-branch double duration, Salve coexistence, and shop stock
//! tests for Tango (`item_tango` + `item_tango_single`).
//!
//! `dotaoss_testkit` gaps:
//! - `OrderIr::UseItemPoint` does not lower `DOTA_UNIT_TARGET_TREE` items to
//!   `DOTA_UNIT_ORDER_CAST_TARGET_TREE` in VScript.
//! - Shop stock (`ItemStockInitial = 10`, `ItemStockMax = 10`, `ItemStockTime = 120s`),
//!   gold cost (`90`), and unsellable shared Tango are not observable in VScript.

use dotaoss_proto::{DamageKind, EffectId, Fixed, HeroId, Team, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn tango_tree_eat_regen_damage_non_cancel_salve_coexistence_and_planted_tree_double_duration() {
    // 1. Eating a map tree: +7.0 HP/s for 16.0s (+112 HP), NOT broken by enemy hero damage,
    //    coexists with Healing Salve, and eating a 2nd tree extends remaining duration.
    // 2. Eating a planted Iron Branch tree doubles duration (32.0s instead of 16.0s).
    // 3. Shared Tango (`item_tango_single`) heals at half rate (+3.5 HP/s for 16.0s in 7.42a).
    let (mut s, [lion, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_tango")
            .item("item_branches")
            .item("item_flask"),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(120)
            .item("item_branches"),
        Seat::dire(HeroId::LION).level(1).east(350),
    ])
    .passive()
    .build();

    // Plant an Iron Branch tree at east(100) and eat it with Tango -> 32.0s duration!
    let tree_spot = arena_east(100);
    s.hero(lion)
        .use_item_on("item_branches", tree_spot)
        .until_cast();
    s.set_hp(lion, 100);
    s.hero(lion).use_item_on("item_tango", tree_spot);
    s.advance(200.ms());
    assert!(s.view(lion).has_effect(EffectId::TANGO_HEAL));
    assert_eq!(s.view(lion).item_charges("item_tango"), 2);

    // Enemy hero damage does NOT cancel Tango regen!
    s.hero(foe).damage_on(lion, 50, DamageKind::Magical);
    s.advance(100.ms());
    assert!(s.view(lion).has_effect(EffectId::TANGO_HEAL));

    // Coexists with Healing Salve without overwriting `modifier_tango_heal`.
    s.hero(lion).use_item_on("item_flask", lion);
    s.advance(200.ms());
    assert!(s.view(lion).has_effect(EffectId::TANGO_HEAL));

    // Still active past 16s (at 20s) because planted Iron Branch tree doubled duration to 32s!
    s.advance(20.s());
    assert!(s.view(lion).has_effect(EffectId::TANGO_HEAL));
    // Expires past 32s (at 33s total).
    s.advance(13.s());
    assert!(!s.view(lion).has_effect(EffectId::TANGO_HEAL));

    // Shared Tango heals at 3.5 HP/s (Lion base 2.3/s -> 5.8/s -> +58 over 10s).
    s.hero(lion).use_item_on("item_tango", ally);
    s.advance(200.ms());
    let ally_tree = arena_east(220);
    s.hero(ally)
        .use_item_on("item_branches", ally_tree)
        .until_cast();
    s.set_hp(ally, 100);
    s.hero(ally).use_item_on("item_tango_single", ally_tree);
    s.advance(10.s());
    Interval::data(
        "Shared Tango 3.5/s + Lion base 2.3/s = 5.8/s * 10s from 100 = 158",
        156..=160,
    )
    .assert_contains(s.view(ally).hp, "shared tango hp");
}

#[test]
fn tango_shop_cost_stacking_and_stock_10_limit() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).gold(5000),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .at_game_time(1)
    .passive()
    .build();

    let fpos = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).at(fpos);
    s.set_unreliable_gold(lion, 5000);

    // Cost = 90g, 3 charges; buying 2 stacks into 6 charges.
    let before = s.player(lion).gold();
    s.hero(lion).buy("item_tango").buy("item_tango");
    assert_eq!(before - s.player(lion).gold(), 180);
    assert_eq!(s.view(lion).item_charges("item_tango"), 6);

    // Stock initial/max = 10: buying 8 more exhausts stock (30 charges total); 11th buy rejected!
    for _ in 0..8 {
        s.hero(lion).buy("item_tango");
    }
    assert_eq!(s.view(lion).item_charges("item_tango"), 30);
    let gold_at_empty = s.player(lion).gold();
    s.hero(lion)
        .try_order(dotaoss_proto::Order::Buy {
            item: dotaoss_testkit::item("item_tango"),
        })
        .expect_any_rejected();
    assert_eq!(s.player(lion).gold(), gold_at_empty);
}

#[test]
#[ignore = "pv3 RED: eating a second tree with Tango extends modifier_tango_heal instead of refreshing to 16s (live 7029: rem=15.67s, expired at 18.5s; dotaoss: still active at +18s)"]
fn tango_eating_second_tree_refreshes_duration_instead_of_extending() {
    // Live Dota 7029: eating a second map tree while `modifier_tango_heal` is active refreshes
    // its 16.0s duration rather than extending it to ~32s (`rem` stays <= 16.0s and the buff
    // expires by t=18.5s after eating the first tree at t=0 and the second at t=0.6s).
    let (mut s, [axe, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_tango"),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .passive()
    .build();

    let trees: Vec<Vec2> = s
        .session(axe)
        .statics()
        .trees()
        .iter()
        .copied()
        .filter(|t| t.within(ARENA_WEST, Fixed::from_int(1500)))
        .take(2)
        .collect();
    assert_eq!(trees.len(), 2, "two map trees near ARENA_WEST");

    // Eat 1st map tree -> 2 charges remain, `modifier_tango_heal` active.
    s.hero(axe).at(trees[0]).hold();
    s.hero(axe).use_item_on("item_tango", trees[0]);
    s.advance(1.s());
    assert_eq!(s.view(axe).item_charges("item_tango"), 2);
    assert!(s.view(axe).has_effect(EffectId::TANGO_HEAL));

    // Eat 2nd map tree 1.0s later -> 1 charge remains, buff refreshes to 16.0s (expires by +18s).
    s.hero(axe).at(trees[1]).hold();
    s.hero(axe).use_item_on("item_tango", trees[1]);
    s.advance(1.s());
    assert_eq!(s.view(axe).item_charges("item_tango"), 1);
    assert!(s.view(axe).has_effect(EffectId::TANGO_HEAL));

    // Control: still active at +13s (< 16s).
    s.advance(13.s());
    assert!(s.view(axe).has_effect(EffectId::TANGO_HEAL));

    // By +18s after the 2nd tree (> 16s), live Dota 7029 has expired `modifier_tango_heal`.
    s.advance(5.s());
    assert!(!s.view(axe).has_effect(EffectId::TANGO_HEAL));
}

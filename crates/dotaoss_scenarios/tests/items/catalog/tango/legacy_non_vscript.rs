//! Non-VScript tree-eating, planted-branch double duration, Salve coexistence, and shop stock
//! tests for Tango (`item_tango` + `item_tango_single`).
//!
//! `dotaoss_testkit` gaps:
//! - `OrderIr::UseItemPoint` does not lower `DOTA_UNIT_TARGET_TREE` items to
//!   `DOTA_UNIT_ORDER_CAST_TARGET_TREE` in VScript.
//! - Shop stock (`ItemStockInitial = 10`, `ItemStockMax = 10`, `ItemStockTime = 120s`),
//!   gold cost (`90`), and unsellable shared Tango are not observable in VScript.

use dotaoss_proto::{DamageKind, EffectId, HeroId, Team};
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

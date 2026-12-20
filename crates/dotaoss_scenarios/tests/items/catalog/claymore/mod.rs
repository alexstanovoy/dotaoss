//! Comprehensive parity tests for Claymore (`item_claymore`).
//!
//! Verified against live Dota 7.42a (`build 7029`): `+20` bonus attack damage, exact physical
//! hit increase vs ranged target, duplicate stacking, backpack/drop/break/mute lifecycle,
//! non-inheritance of bonus damage by Manta illusions on landed hits, and Crystalys
//! auto-combine.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Build 7029 `item_claymore`: `+20` bonus attack damage (`73 -> 93` on Pudge L1), stacks
/// additively (`2x -> 113`), and increases landed hit damage on Lina L1 (`3.5` armor).
#[test]
fn claymore_bonus_damage_duplicate_stacking_and_hit_damage() {
    let (mut s, [pudge, lina]) = arena_facing([
        Seat::rad(Hero::PUDGE).held().no_auto_attack(),
        Seat::dire(Hero::LINA).east(140).passive(),
    ]);
    s.observe(pudge).attack_damage.assert_eq(73);

    // Control hit bare Pudge (70..=76) vs Lina 3.5 armor -> 57..=63.
    let mark0 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe_damage_since(mark0, lina)
        .by_attack()
        .assert_in(Interval::data(
            "bare Pudge 70..76 vs Lina 3.5 armor",
            57..=63,
        ));

    // Equip 1x Claymore (+20 bonus damage -> 93; roll 90..=96 * 100/121 = 74.38..=79.34).
    s.hero(pudge).item("item_claymore");
    s.observe(pudge).attack_damage.assert_eq(93);

    let mark1 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe_damage_since(mark1, lina)
        .by_attack()
        .assert_in(Interval::data(
            "Pudge + Claymore 90..96 vs Lina 3.5 armor",
            74..=80,
        ));

    // 2nd Claymore stacks additively (+40 -> 113).
    s.hero(pudge).item("item_claymore");
    s.observe(pudge).attack_damage.assert_eq(113);
}

/// Backpack / unbackpack 6s mute (past 5s grace) / drop / Break & Mute lifecycle for Claymore.
#[test]
fn claymore_backpack_drop_break_and_mute_lifecycle() {
    let (mut s, [pudge, _foe]) = duel(Seat::rad(Hero::PUDGE).item("item_claymore"), sven_at(500));
    s.observe(pudge).attack_damage.assert_eq(93);

    s.hero(pudge).break_passives(3.s()).mute(3.s());
    s.advance(0.5.s());
    s.observe(pudge).broken.assert_true();
    s.observe(pudge).muted.assert_true();
    s.observe(pudge).attack_damage.assert_eq(93);
    s.advance(3.s());

    s.hero(pudge).backpack("item_claymore", 0);
    s.advance(0.2.s());
    s.observe(pudge).attack_damage.assert_eq(73);
    s.advance(5.5.s());

    s.hero(pudge).unbackpack("item_claymore", 0);
    s.advance(5.s());
    s.observe(pudge).attack_damage.assert_eq(73);
    s.advance(1.5.s());
    s.observe(pudge).attack_damage.assert_eq(93);

    s.hero(pudge).drop_item("item_claymore", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(pudge).item("item_claymore").has.assert_false();
    s.observe(pudge).attack_damage.assert_eq(73);
}

/// Manta illusions do NOT deal raw `+20` bonus damage from Claymore on landed hits: a single
/// melee Manta illusion of Pudge + 5x Claymore (`+100` bonus damage) deals the same 33%
/// base-only damage (`21..=24`) as a bare Manta control illusion.
#[test]
fn claymore_manta_illusion_deals_no_bonus_damage_on_hit() {
    let (mut s, [with_claymores, control, lina]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .item("item_manta")
            .item("item_claymore")
            .item("item_claymore")
            .item("item_claymore")
            .item("item_claymore")
            .item("item_claymore"),
        Seat::rad(Hero::PUDGE).east(-400).item("item_manta"),
        Seat::dire(Hero::LINA).east(800),
    ]);

    s.observe(with_claymores).attack_damage.assert_eq(183);
    s.observe(control).attack_damage.assert_eq(83);

    s.hero(with_claymores)
        .use_item("item_manta")
        .until_completed();
    s.hero(control).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let ill_clay0 = s.illusion(with_claymores, 0);
    let ill_clay1 = s.illusion(with_claymores, 1);
    let ill_ctrl0 = s.illusion(control, 0);
    let ill_ctrl1 = s.illusion(control, 1);
    s.unit(ill_clay1).disarm_self(10.s());
    s.unit(ill_ctrl1).disarm_self(10.s());
    s.unit(ill_ctrl0).at(arena_east(660)).hold();
    s.unit(ill_clay0).at(arena_east(940)).hold();
    s.advance(0.1.s());

    let m_ctrl = s.checkpoint();
    s.unit(ill_ctrl0).attack(lina).until_hit_on(lina);
    s.unit(ill_ctrl0).stop();
    s.observe_damage_since(m_ctrl, lina)
        .by_attack()
        .assert_in(Interval::data("bare Manta illusion single hit", 21..=24));

    let m_clay = s.checkpoint();
    s.unit(ill_clay0).attack(lina).until_hit_on(lina);
    s.unit(ill_clay0).stop();
    s.observe_damage_since(m_clay, lina)
        .by_attack()
        .assert_in(Interval::data(
            "5x Claymore Manta illusion single hit (no +100 bonus)",
            21..=24,
        ));
}

/// Claymore auto-combines with Blades of Attack + Crystalys recipe into `item_lesser_crit`.
#[test]
fn claymore_auto_combines_into_lesser_crit() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE)
            .item("item_blades_of_attack")
            .item("item_recipe_lesser_crit"),
        sven_at(500),
    );
    s.observe(pudge).item("item_lesser_crit").has.assert_false();

    s.hero(pudge).item("item_claymore");
    s.advance(0.1.s());
    s.observe(pudge).item("item_lesser_crit").has.assert_true();
    s.observe(pudge).item("item_claymore").has.assert_false();
    // Crystalys grants +32 bonus damage (73 + 32 = 105).
    s.observe(pudge).attack_damage.assert_eq(105);
}

//! Comprehensive parity tests for Blight Stone (`item_blight_stone`).
//!
//! Verified against live Dota 7.42a (`build 7029`): `-2` armor debuff (`modifier_blight_stone_buff`)
//! for `3.0s`, applied BEFORE first-hit damage calculation, duration & refresh timeline,
//! duplicate and Desolator non-stacking (Desolator `-6` overrides `-2`), BKB pierce, basic
//! dispel, missed attack non-application, Manta illusion `apply_effectiveness` scaling (`-0.7`),
//! backpack/drop/Break/Mute lifecycle, and lane creep application.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Build 7029 `item_blight_stone`: `-2` armor applies BEFORE the first hit's physical damage is
/// computed (Pudge L1 `70..=76` vs Lina L1 `3.5 -> 1.5` armor: factor rises from `100/121`
/// `57..=63` to `100/109` `64..=70`), lasts `3.0s`, and refreshes cleanly on a follow-up hit.
#[test]
fn blight_stone_first_hit_shred_order_duration_and_refresh_timeline() {
    let (mut s, [pudge, lina]) = arena_facing([
        Seat::rad(Hero::PUDGE).held().no_auto_attack(),
        Seat::dire(Hero::LINA).east(140).passive(),
    ]);
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(7, 2));

    // Bare control hit vs 3.5 armor (57..=63).
    let m0 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe_damage_since(m0, lina)
        .by_attack()
        .assert_in(Interval::data(
            "bare Pudge 70..76 vs Lina 3.5 armor",
            57..=63,
        ));

    // Equip Blight Stone: first hit ALREADY uses 1.5 armor (70..=76 * 100/109 = 64.22..=69.72 -> 64..=70).
    s.hero(pudge).item("item_blight_stone");
    let m1 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe(lina).has_effect(Ef::CORRUPTION).assert_true();
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(3, 2));
    s.observe_damage_since(m1, lina)
        .by_attack()
        .assert_in(Interval::data(
            "first Blight Stone hit at 1.5 armor",
            64..=70,
        ));

    // Mid-beat timeline: active at 1.5s, re-hit at 2.0s refreshes 3.0s window -> still active
    // at 4.5s (+2.5s post-refresh), expired at 5.3s (+3.3s post-refresh).
    s.advance(1.5.s());
    s.observe(lina).has_effect(Ef::CORRUPTION).assert_true();
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(3, 2));

    s.advance(0.5.s());
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();

    s.advance(2.5.s());
    s.observe(lina).has_effect(Ef::CORRUPTION).assert_true();
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(3, 2));

    s.advance(0.8.s());
    s.observe(lina).has_effect(Ef::CORRUPTION).assert_false();
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(7, 2));
}

/// Duplicate Blight Stones do NOT double-stack (`-2` only), and Desolator (`-6`) overrides
/// Blight Stone (`-2`) rather than stacking to `-8` (`3.5 - 6 = -2.5` on Lina L1).
#[test]
fn blight_stone_duplicate_and_desolator_non_stacking() {
    let (mut s, [pudge, lina]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_blight_stone")
            .item("item_blight_stone")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA).east(140).passive(),
    ]);

    // 2x Blight Stone still reduces Lina's 3.5 armor by only -2 -> 1.5.
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(3, 2));

    // Adding Desolator (-6) overrides Blight Stone (-2) -> 3.5 - 6 = -2.5 armor (not -4.5).
    s.hero(pudge).item("item_desolator");
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(-5, 2));
}

/// Blight Stone pierces Black King Bar debuff immunity (`SpellImmunityType = YES`) and is
/// removed by a basic dispel (`SpellDispellableType = YES`).
#[test]
fn blight_stone_pierces_bkb_and_clears_on_basic_dispel() {
    let (mut s, [pudge, lina]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_blight_stone")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(140)
            .item("item_black_king_bar")
            .passive(),
    ]);

    s.hero(lina).use_item("item_black_king_bar").until_cast();
    s.observe(lina).debuff_immune.assert_true();

    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe(lina).has_effect(Ef::CORRUPTION).assert_true();
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(3, 2));

    s.hero(lina).dispel(false, false);
    s.advance(0.1.s());
    s.observe(lina).has_effect(Ef::CORRUPTION).assert_false();
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(7, 2));
}

/// A missed attack (100% Tinker Laser blind) does NOT apply Blight Stone armor reduction, and
/// Manta illusions apply Blight Stone scaled by `apply_effectiveness = 1` (`-2 * 0.35 = -0.7`,
/// so Lina `3.5 -> 2.8`).
#[test]
fn blight_stone_missed_attack_no_proc_and_manta_illusion_applies() {
    let (mut s, [pudge, tinker, lina]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_blight_stone")
            .item("item_manta")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::TINKER)
            .east(350)
            .level(1)
            .learn(Ab::LASER, 1)
            .passive(),
        Seat::dire(Hero::LINA).east(140).passive(),
    ]);

    // Blind Pudge with Tinker Laser (100% miss for 3s): swinging at Lina does NOT apply Blight Stone.
    s.hero(tinker).cast_on(Ab::LASER, pudge).until_cast();
    s.advance(0.1.s());
    s.hero(pudge).attack(lina);
    s.advance(1.2.s());
    s.hero(pudge).stop();
    s.observe(lina).has_effect(Ef::CORRUPTION).assert_false();
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(7, 2));

    // Wait out blind, spawn Manta illusions, and hit Lina with a single illusion.
    s.advance(2.5.s());
    s.hero(pudge).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let ill0 = s.illusion(pudge, 0);
    let ill1 = s.illusion(pudge, 1);
    s.unit(ill1).disarm_self(10.s());
    s.unit(ill0).stop();
    s.advance(0.1.s());
    s.unit(ill0).attack(lina).until_hit_on(lina);
    s.unit(ill0).stop();

    s.observe(lina).has_effect(Ef::CORRUPTION).assert_true();
    s.observe(lina).armor.assert_in(Interval::data(
        "Lina 3.5 - 0.7 (35% illusion effectiveness) Q16.16/f32 rounding",
        Fixed::from_ratio(27_999, 10_000)..=Fixed::from_ratio(28_001, 10_000),
    ));
}

/// Break and Mute do NOT disable Blight Stone passive, while backpacking or dropping stops new
/// applications (existing debuff finishes its 3s duration).
#[test]
fn blight_stone_break_mute_backpack_and_drop_lifecycle() {
    let (mut s, [pudge, lina]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_blight_stone")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA).east(140).passive(),
    ]);

    s.hero(pudge).break_passives(3.s()).mute(3.s());
    s.advance(0.2.s());
    s.observe(pudge).broken.assert_true();
    s.observe(pudge).muted.assert_true();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe(lina).has_effect(Ef::CORRUPTION).assert_true();
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(3, 2));

    s.advance(3.5.s());
    s.observe(lina).has_effect(Ef::CORRUPTION).assert_false();
    s.hero(pudge).backpack("item_blight_stone", 0);
    s.advance(0.2.s());
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe(lina).has_effect(Ef::CORRUPTION).assert_false();
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(7, 2));

    s.hero(pudge).unbackpack("item_blight_stone", 0);
    s.advance(0.2.s());
    s.hero(pudge).drop_item("item_blight_stone", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(pudge)
        .item("item_blight_stone")
        .has
        .assert_false();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe(lina).has_effect(Ef::CORRUPTION).assert_false();
}

/// Blight Stone applies `-2` armor to enemy lane creeps as well as heroes.
#[test]
fn blight_stone_applies_to_enemy_lane_creep() {
    let (mut s, [pudge, _foe]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_blight_stone")
            .held()
            .no_auto_attack(),
        sven_at(800).passive(),
    ]);
    let creep = s.spawn_demo_lane_creep(
        pudge,
        Team::Dire,
        UnitKind::CreepMelee,
        dotaoss_proto::CreepTier::Normal,
        arena_east(130),
    );
    s.unit(creep).hold().disarm_self(10.s());
    s.advance(0.1.s());
    s.observe(creep).armor.assert_eq(fixed!(2));
    s.hero(pudge).attack(creep).until_hit_on(creep);
    s.hero(pudge).stop();
    s.observe(creep).has_effect(Ef::CORRUPTION).assert_true();
    s.observe(creep).armor.assert_eq(fixed!(0));
}

/// Live Dota 7029: Blight Stone (`-2` armor) and Orb of Corrosion (`-2` armor) do NOT stack their
/// armor reduction (`3.5 -> 1.5`, not `-0.5`).
#[test]
fn blight_stone_does_not_stack_armor_reduction_with_orb_of_corrosion() {
    let (mut s, [pudge, lina]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_blight_stone")
            .item("item_orb_of_corrosion")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA).east(140).passive(),
    ]);

    // Control: L1 Lina starts at 3.5 armor in both engines.
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(7, 2));
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe(lina).has_effect(Ef::CORRUPTION).assert_true();
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(3, 2));
}

/// Live Dota 7029: attacking a deniable allied lane creep while holding Blight Stone does NOT
/// apply `modifier_blight_stone_buff` or reduce the allied creep's armor.
#[test]
#[ignore = "pv3 RED: Blight Stone sets Affects::Everything, applying -2 armor to allied creeps on deny attacks (live act modifier=false armor=2; dotaoss SOFT modifier=true armor=0)"]
fn blight_stone_does_not_reduce_allied_creep_armor_on_deny_attack() {
    let (mut s, [pudge, _foe]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_blight_stone")
            .held()
            .no_auto_attack(),
        sven_at(800).passive(),
    ]);
    let enemy_creep = s.spawn_demo_lane_creep(
        pudge,
        Team::Dire,
        UnitKind::CreepMelee,
        dotaoss_proto::CreepTier::Normal,
        arena_east(130),
    );
    let ally_creep = s.spawn_demo_lane_creep(
        pudge,
        Team::Radiant,
        UnitKind::CreepMelee,
        dotaoss_proto::CreepTier::Normal,
        arena_east(-130),
    );
    s.unit(enemy_creep).hold().disarm_self(10.s());
    s.unit(ally_creep)
        .hold()
        .disarm_self(10.s())
        .set_vitals(Some(200), None);
    s.advance(100.ms());

    // Control: Blight Stone reduces the enemy creep's armor from 2 to 0 in both engines.
    s.hero(pudge).attack(enemy_creep).until_hit_on(enemy_creep);
    s.hero(pudge).stop();
    s.observe(enemy_creep).armor.assert_eq(fixed!(0));

    // Attacking a <50% HP allied creep does NOT apply Blight Stone armor reduction (stays 2).
    s.observe(ally_creep).armor.assert_eq(fixed!(2));
    s.hero(pudge).attack(ally_creep).until_hit_on(ally_creep);
    s.hero(pudge).stop();
    s.observe(ally_creep)
        .has_effect(Ef::CORRUPTION)
        .assert_false();
    s.observe(ally_creep).armor.assert_eq(fixed!(2));
}

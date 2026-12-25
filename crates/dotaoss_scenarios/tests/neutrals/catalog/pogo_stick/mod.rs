//! Comprehensive parity tests for Tumbler's Toy (`item_pogo_stick`, Tier 1 neutral).
//!
//! Verified against live Dota 7.42a (`build 7029`): `15.0s` CD (`12.0s` Octarine), `0` bonus mana,
//! `350u` forward leap (`1300` speed, `apply_curio_bonus = 1`), user remains phased and unstunned
//! mid-hop, `ROOT_DISABLES` (Root/Mute/Stun block), hero-damage `3.0s` lockout behavior vs
//! self/HP-removal damage, Tier 1 Madstone crafting, and REDs for the lockout's visible cooldown and
//! the hop ordered mid-TP Scroll.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::DamageKind;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Casting Tumbler's Toy enters `15.0s` CD (`12.0s` with Octarine Core), grants `0` bonus mana,
/// keeps the user phased and unstunned mid-hop (`+0.13s`), and lands `350u` forward along facing
/// (`+0.45s`).
#[test]
fn pogo_stick_leap_distance_timeline_phased_unstunned_and_octarine_cd() {
    let (mut s, [pudge, _foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).neutral(1, "item_pogo_stick", None),
        sven_at(800),
    ]);
    // Clear live Dota's 1.5s initial neutral-equip cooldown.
    s.advance(1.6.s());
    // Zero bonus mana (Pudge L1 base = 267; Quickened L1 adds +14 MS, +0 mana).
    s.observe(pudge).max_mana.assert_eq(267);

    // 1. Cast Pogo Stick -> 15.0s CD, mid-hop phased & unstunned, lands 350u east.
    s.hero(pudge).use_item("item_pogo_stick").until_cast();
    s.observe(pudge)
        .item("item_pogo_stick")
        .cooldown
        .assert_in(Interval::data("Pogo Stick 15.0s CD", 14.7.s()..=15.0.s()));
    s.advance(0.13.s());
    s.observe(pudge).phased.assert_true();
    s.observe(pudge).stunned.assert_false();
    s.advance(0.45.s());
    s.observe(pudge).phased.assert_false();
    s.observe(pudge).pos.assert_within(
        arena_east(350),
        Interval::data("350u forward leap", fixed!(0)..=fixed!(25)),
    );

    // 2. Octarine Core (20% CDR) cuts Pogo Stick CD from 15.0s to 12.0s.
    s.hero(pudge)
        .refresh_hero(true, true)
        .item("item_octarine_core");
    s.advance(0.1.s());
    s.hero(pudge).use_item("item_pogo_stick").until_cast();
    s.observe(pudge)
        .item("item_pogo_stick")
        .cooldown
        .assert_in(Interval::data(
            "15.0s * 0.8 Octarine CDR = 12.0s",
            11.7.s()..=12.05.s(),
        ));
}

/// Root (`ROOT_DISABLES`), Mute, and Stun block Tumbler's Toy (`CD == 0`, position unchanged);
/// also probe Silence behavior on neutral active `item_pogo_stick`.
#[test]
fn pogo_stick_controls_root_mute_stun_and_silence() {
    let (mut s, [pudge, _foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).neutral(1, "item_pogo_stick", None),
        sven_at(800),
    ]);
    // Clear live Dota's 1.5s initial neutral-equip cooldown.
    s.advance(1.6.s());

    // 1. Root blocks Pogo Stick (ROOT_DISABLES).
    s.hero(pudge).root_self(2.s());
    s.advance(0.1.s());
    s.hero(pudge)
        .try_use_item("item_pogo_stick")
        .allow_rejected();
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_pogo_stick")
        .cooldown
        .assert_eq(0.s());
    s.observe(pudge).pos.assert_within(
        ARENA_WEST,
        Interval::data("unmoved under Root", fixed!(0)..=fixed!(5)),
    );
    s.advance(2.1.s());

    // 2. Mute blocks Pogo Stick.
    s.hero(pudge).mute(2.s());
    s.advance(0.1.s());
    s.hero(pudge)
        .try_use_item("item_pogo_stick")
        .allow_rejected();
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_pogo_stick")
        .cooldown
        .assert_eq(0.s());
    s.advance(2.1.s());

    // 3. Stun blocks Pogo Stick.
    s.hero(pudge).stun_self(2.s());
    s.advance(0.1.s());
    s.hero(pudge)
        .try_use_item("item_pogo_stick")
        .allow_rejected();
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_pogo_stick")
        .cooldown
        .assert_eq(0.s());
    s.advance(2.1.s());

    // 4. Probe Silence with try_use_item to observe live Dota 7029 without waiting 300 ticks.
    s.hero(pudge)
        .control(pudge, dotaoss_proto::ControlKind::Silence, 2.s());
    s.advance(0.1.s());
    s.hero(pudge)
        .try_use_item("item_pogo_stick")
        .allow_rejected();
    s.advance(0.55.s());
    s.observe(pudge).pos.assert_within(
        arena_east(350),
        Interval::data("leaps 350u under Silence", fixed!(0)..=fixed!(25)),
    );
}

/// Hostile hero damage locks Tumbler's Toy out for `3.0s` (cast attempt during lockout fails and
/// leaves hero unmoved, whereas past `3.2s` casting leaps `350u`), while self-HP-removal (Soul
/// Ring) does NOT lock Tumbler's Toy out.
#[test]
fn pogo_stick_hero_damage_blocks_casting_for_three_seconds_and_self_hp_removal_ignored() {
    let (mut s, [pudge, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .item("item_soul_ring")
            .neutral(1, "item_pogo_stick", None),
        Seat::dire(Hero::LINA).east(500),
    ]);
    s.advance(1.6.s());

    // 1. Self HP removal (Soul Ring) does NOT lock out Pogo Stick.
    s.hero(pudge).use_item("item_soul_ring").until_cast();
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_pogo_stick")
        .cooldown
        .assert_eq(0.s());

    // 2. Hostile hero damage blocks casting Pogo Stick for 3.0s (position stays at ARENA_WEST).
    s.hero(foe).hit(pudge, 50, DamageKind::Magical);
    s.advance(0.1.s());
    s.hero(pudge)
        .try_use_item("item_pogo_stick")
        .allow_rejected();
    s.advance(0.5.s());
    s.observe(pudge).pos.assert_within(
        ARENA_WEST,
        Interval::data("blocked during 3.0s damage lockout", fixed!(0)..=fixed!(5)),
    );

    // 3. Past 3.0s lockout (+2.7s more = 3.3s total): casting succeeds and leaps 350u!
    s.advance(2.7.s());
    s.hero(pudge).use_item("item_pogo_stick").until_cast();
    s.advance(0.55.s());
    s.observe(pudge).pos.assert_within(
        arena_east(350),
        Interval::data("leaps 350u after lockout expires", fixed!(0)..=fixed!(25)),
    );
}

/// Taking hostile hero damage puts Tumbler's Toy on a visible `3.0s` cooldown in live Dota 7.42a
/// (`build 7029`: `act = 3.0s` read `0.1s` after the hit). Control: Soul Ring's self HP
/// removal leaves the cooldown at `0`.
#[test]
fn pogo_stick_hero_damage_exposes_three_second_cooldown() {
    let (mut s, [pudge, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .item("item_soul_ring")
            .neutral(1, "item_pogo_stick", None),
        Seat::dire(Hero::LINA).east(500),
    ]);
    s.advance(1.6.s());

    // Control: self HP removal is no hero damage, so no lockout cooldown in either engine.
    s.hero(pudge).use_item("item_soul_ring").until_cast();
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_pogo_stick")
        .cooldown
        .assert_eq(0.s());

    s.hero(foe).hit(pudge, 50, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_pogo_stick")
        .cooldown
        .assert_in(Interval::data(
            "3.0s hero-damage lockout read 0.1s after the hit (live 3.0s)",
            2.85.s()..=3.05.s(),
        ));
}

/// Tumbler's Toy (`NO_TARGET | ROOT_DISABLES`, not `IMMEDIATE`) ordered mid-TP Scroll channel: live
/// Dota 7.42a (`build 7029`) holds the order while the TP channels (`item_cd == 0` mid-TP) and the
/// TP lands. Control: Phase Boots (`IGNORE_CHANNEL`) ordered mid-TP keep the channel in both
/// engines.
#[test]
fn pogo_stick_mid_tp_scroll_order_is_held_and_tp_completes() {
    let (mut s, [pudge, _foe]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .item("item_tpscroll")
            .neutral(1, "item_pogo_stick", None),
        sven_at(400),
    ]);
    super::phase_boots_keep_tp_channel(&mut s, pudge);

    let home = s.fountain_pos(Team::Radiant);
    s.hero(pudge).use_item_on("item_tpscroll", home);
    s.advance(0.6.s());
    s.hero(pudge)
        .try_use_item("item_pogo_stick")
        .allow_rejected();
    s.advance(0.3.s());
    s.observe(pudge)
        .item("item_pogo_stick")
        .cooldown
        .assert_eq(0.s());
    s.advance(3.2.s());
    s.observe(pudge)
        .pos
        .assert_outside(ARENA_WEST, fixed!(1000));
}

/// Tumbler's Toy under Leash (Slark Pounce), barrier-absorbed hero damage (Aphotic Shield), and
/// non-disjointing against a homing Magic Missile projectile.
#[test]
fn pogo_stick_leash_barrier_lockout_and_does_not_disjoint_missile() {
    let (mut s, [pudge, aba, slark, venge]) = arena_passive([
        Seat::rad(Hero::PUDGE).neutral(1, "item_pogo_stick", None),
        Seat::rad(Hero::ABADDON)
            .east(-150)
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4),
        Seat::dire(Hero::SLARK)
            .east(120)
            .level(7)
            .learn(Ab::POUNCE, 4),
        Seat::dire(Hero::VENGEFUL_SPIRIT)
            .east(450)
            .level(7)
            .learn(Ab::MAGIC_MISSILE, 1),
    ]);

    // 1. Aphotic Shield barrier absorbs 100 Pure enemy hero damage -> Tumbler's Toy NOT locked!
    s.hero(aba)
        .cast_on(Ab::APHOTIC_SHIELD, pudge)
        .until_effect(pudge, Ef::APHOTIC_SHIELD);
    s.hero(slark)
        .hit(pudge, 100, dotaoss_proto::DamageKind::Pure);
    s.advance(100.ms());
    s.observe(pudge)
        .has_effect(Ef::APHOTIC_SHIELD)
        .assert_true();
    s.observe(pudge)
        .item("item_pogo_stick")
        .cooldown
        .assert_eq(0.s());

    // 2. Tumbler's Toy does NOT disjoint Vengeful Spirit Magic Missile!
    s.hero(pudge).dispel(false, true);
    let m = s.checkpoint();
    s.hero(venge).cast_on(Ab::MAGIC_MISSILE, pudge).until_cast();
    s.advance(100.ms());
    s.hero(pudge).use_item("item_pogo_stick").until_cast();
    s.advance(800.ms());
    s.observe_damage_since(m, pudge)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "Magic Missile still hits after Vault",
            60..=85,
        ));

    // 3. Under Slark Pounce Leash, Tumbler's Toy is disabled (keep reject last!).
    s.advance(1.5.s());
    s.hero(pudge).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(slark)
        .at(arena_east(120))
        .face_toward(ARENA_WEST)
        .cast(Ab::POUNCE)
        .until_effect(pudge, Ef::POUNCE_LEASH);
    s.hero(pudge)
        .try_use_item("item_pogo_stick")
        .expect_any_rejected();
}

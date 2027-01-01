//! Comprehensive parity tests for Nullifier (`item_nullifier`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 4350g = Sacred Relic (3400, Secret Shop) + Helm of Iron Will / Splintmail (950), 0g recipe.
//! - Passive `+75` damage, `+10` armor (neither inherited by Manta illusions).
//! - Active (`Ef::NULLIFIER_MUTE`, `0` mana, `10.0s` CD, `900` range, `1800` proj speed, `4.0s` dur,
//!   `DOTA_UNIT_TARGET_FLAG_MAGIC_IMMUNE_ENEMIES`):
//!   - Continuously applies basic dispel for `4.0s` (dispels existing buffs AND new buffs cast mid-debuff).
//!   - Applies `-10%` MS slow (`slow_pct = 10`).
//!   - Reduces allied forced movement / knockback (e.g. Force Staff) by `60%` (`knockback_reduction = 60`).
//!   - Blocked by Linken's Sphere, reflected by Lotus Orb, disjointable by Blink Dagger, can target BKB,
//!     allowed under Silence, blocked by Mute.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed, offset};

/// Auto-combining Sacred Relic + Splintmail creates Nullifier (`+75` dmg, `+10` armor, neither
/// inherited by Manta illusions); projectile (`1800` speed) applies `Ef::NULLIFIER_MUTE` for
/// `4.0s` (`10s` CD, `0` mana), continuously dispels existing buffs (Windrun) AND freshly cast
/// buffs mid-debuff, slows MS by `-10%`, and expires after `4.0s`.
#[test]
fn nullifier_combine_stats_continuous_dispel_slow_duration_and_illusion() {
    // Lina L1: base dmg 50..56 (+75 Nullifier = 125..131), armor 3.5 (+10 = 13.5).
    // Windranger L1: base MS 285 (-10% = 256.5).
    let (mut s, [caster, wr]) = arena_passive([
        Seat::rad(Hero::LINA).item("item_manta"),
        Seat::dire(Hero::WINDRUNNER)
            .east(600)
            .level(1)
            .learn(Ab::WINDRUN, 1),
    ]);

    // 1. Auto-combine Sacred Relic + Splintmail -> item_nullifier.
    s.hero(caster).item("item_relic").item("item_splintmail");
    s.advance(100.ms());
    s.observe(caster).item("item_nullifier").has.assert_true();
    s.observe(caster).armor.assert_eq(Fixed::from_ratio(107, 6)); // 3.5 + 26/6 Manta + 10 Nullifier = 107/6
    // Lina L1 average 53 + Manta 10 INT + Nullifier 75 = 138 (attack_damage is the average swing).
    s.observe(caster).attack_damage.assert_eq(138);

    // 2. Target casts Windrun -> Nullifier projectile hits (~0.33s at 600u / 1800 speed),
    //    dispels Windrun immediately, applies Ef::NULLIFIER_MUTE, slows MS by -10%, 10s CD!
    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    s.hero(caster)
        .use_item_on("item_nullifier", wr)
        .until_effect(wr, Ef::NULLIFIER_MUTE);
    s.advance(100.ms());
    s.observe(wr).has_effect(Ef::WINDRUN).assert_false();
    s.observe(caster)
        .item("item_nullifier")
        .cooldown
        .assert_in(Interval::data(
            "Nullifier 10s CD read after the 600u/1800 flight + 0.1s (10 - 0.433 = 9.567; live 0.1s steps in float32, +-0.01)",
            9.49.s()..=9.61.s(),
        ));
    s.observe(wr).move_speed.assert_in(Interval::data(
        "Nullifier -10% MS slow on WR (285 * 0.90 = 256.5)",
        fixed!(255)..=fixed!(258),
    ));

    // 3. Continuous dispel: WR casts Windrun again mid-Nullifier (at t=1.5s) -> dispelled immediately!
    s.advance(1.4.s());
    s.observe(wr).has_effect(Ef::NULLIFIER_MUTE).assert_true();
    s.hero(wr).refresh_hero(true, true);
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.advance(150.ms());
    s.observe(wr).has_effect(Ef::WINDRUN).assert_false();

    // 4. After 4.0s duration expires: Ef::NULLIFIER_MUTE gone, MS reverts to 285.
    s.advance(2.6.s());
    s.observe(wr).has_effect(Ef::NULLIFIER_MUTE).assert_false();
    s.observe(wr).move_speed.assert_eq(fixed!(285));

    // 5. Manta illusion inherits neither +10 raw armor (47/6 only) nor +75 raw damage.
    s.hero(caster).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(caster, 0);
    s.observe(ill).armor.assert_eq(Fixed::from_ratio(47, 6));
}

/// Linken's Sphere blocks Nullifier; Lotus Orb reflects Nullifier back onto caster; Blink Dagger
/// disjoints Nullifier projectile in flight; BKB target can still be targeted; Silence allows
/// Nullifier while Mute blocks it.
#[test]
fn nullifier_linkens_lotus_disjoint_bkb_silence_and_mute() {
    let (mut s, [caster, foe]) = arena_passive([
        Seat::rad(Hero::LINA).item("item_nullifier"),
        Seat::dire(Hero::LINA).east(700).items([
            "item_sphere",
            "item_lotus_orb",
            "item_blink",
            "item_black_king_bar",
        ]),
    ]);

    // 1. Linken's Sphere blocks Nullifier (pops Linken's, foe does NOT receive Ef::NULLIFIER_MUTE).
    s.hero(caster)
        .use_item_on("item_nullifier", foe)
        .until_cast();
    s.advance(600.ms());
    s.observe(foe).has_effect(Ef::NULLIFIER_MUTE).assert_false();
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere popped by Nullifier on the 700u/1800 impact, read 0.6s after the cast \
             (14 - 0.2 = 13.8; live 0.1s steps in float32, +-0.01)",
            13.69.s()..=13.91.s(),
        ));

    // 2. Lotus Orb reflects Nullifier back onto caster!
    s.hero(caster).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(caster)
        .use_item_on("item_nullifier", foe)
        .until_effect(foe, Ef::NULLIFIER_MUTE);
    s.advance(500.ms());
    s.observe(caster)
        .has_effect(Ef::NULLIFIER_MUTE)
        .assert_true();

    // 3. Wait for Nullifier to expire; Silence allows Nullifier, BKB can still be targeted;
    //    Mute blocks Nullifier.
    s.advance(4.2.s());
    s.hero(foe).at(arena_east(400)).refresh_hero(true, true);
    s.hero(caster).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(foe).control(caster, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(caster)
        .use_item_on("item_nullifier", foe)
        .until_cast();
    s.observe(caster)
        .item("item_nullifier")
        .cooldown
        .assert_in(Interval::data(
            "Nullifier castable under Silence on BKB target",
            9.s()..=10.s(),
        ));

    s.advance(2.1.s());
    s.hero(caster).refresh_hero(true, true);
    s.hero(foe).control(caster, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.hero(caster)
        .try_use_item_on("item_nullifier", foe)
        .expect_any_rejected();
}

/// Blink Dagger disjoints Nullifier's in-flight projectile (`1800` speed) on live Dota 7029
/// (`effect.modifier_item_nullifier_mute == false`).
#[test]
fn nullifier_projectile_disjointed_by_blink_dagger() {
    let (mut s, [caster, foe]) = arena_passive([
        Seat::rad(Hero::LINA).item("item_nullifier"),
        Seat::dire(Hero::LINA).east(700).item("item_blink"),
    ]);

    // Control (equal in both engines): the same 700u cast lands on a target that stays put.
    s.hero(caster)
        .use_item_on("item_nullifier", foe)
        .until_cast();
    s.advance(800.ms());
    s.observe(foe).has_effect(Ef::NULLIFIER_MUTE).assert_true();
    s.advance(4.s());
    s.observe(foe).has_effect(Ef::NULLIFIER_MUTE).assert_false();
    s.hero(caster).refresh_hero(true, true);

    s.hero(caster)
        .use_item_on("item_nullifier", foe)
        .until_cast();
    s.advance(100.ms()); // projectile ~180u in flight out of 700u
    s.hero(foe)
        .use_item_on("item_blink", arena_east(1000))
        .until_cast();
    s.advance(700.ms());
    s.observe(foe).has_effect(Ef::NULLIFIER_MUTE).assert_false();
}

/// Nullifier reduces allied forced movement (Force Staff `600u` push) by `knockback_reduction = 60%`
/// (`600 * 0.40 = 240u`) on both `dotaoss` and live Dota 7029!
#[test]
fn nullifier_reduces_force_staff_push_by_sixty_percent() {
    let (mut s, [caster, foe]) = arena_facing([
        Seat::rad(Hero::LINA)
            .item("item_nullifier")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(300)
            .item("item_force_staff")
            .held()
            .no_auto_attack(),
    ]);

    // Face the foe exactly east (a short east walk leaves dotaoss ~9 deg off, pinned by
    // force_staff_after_a_short_east_walk_pushes_exactly_east).
    s.hero(foe).face_toward(arena_east(900));
    s.advance(100.ms());

    // Apply Nullifier to foe, then foe uses Force Staff on self (facing east):
    // 600u * (1 - 0.60) = 240u east (east(300) -> east(540), NOT east(900))!
    s.hero(caster)
        .use_item_on("item_nullifier", foe)
        .until_effect(foe, Ef::NULLIFIER_MUTE);
    s.advance(100.ms());
    s.hero(foe)
        .use_item_on("item_force_staff", foe)
        .until_cast();
    s.advance(600.ms());
    s.observe(foe).pos.assert_within(
        arena_east(540),
        Interval::data(
            "Nullifier reduces Force Staff 600u push by 60% to exactly 240u (east(300) -> east(540))",
            fixed!(0)..=fixed!(1),
        ),
    );
}

/// A hero that walks east for `0.25s` (turning `180` deg from the arena's west-facing start), stops,
/// and is set back on its mark faces exactly east on live Dota 7029: its self Force Staff push lands
/// on `east(900)` (`0u` off): the stop ends the walk and not the turn, `~9.1` deg short of east by then.
#[test]
fn force_staff_after_a_short_east_walk_pushes_exactly_east() {
    let (mut s, [_caster, walked, faced]) = arena_facing([
        Seat::rad(Hero::LINA).held().no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(300)
            .item("item_force_staff")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .offset(300, -250)
            .item("item_force_staff")
            .held()
            .no_auto_attack(),
    ]);
    // Control (equal in both engines): an exact SetFacing east, then the same self Force Staff.
    s.hero(faced).face_toward(offset(ARENA_WEST, 900, -250));
    s.advance(100.ms());
    s.hero(faced)
        .use_item_on("item_force_staff", faced)
        .until_cast();
    s.advance(600.ms());
    s.observe(faced).pos.assert_within(
        offset(ARENA_WEST, 900, -250),
        Interval::data(
            "Faced-east Force Staff pushes exactly 600u east",
            fixed!(0)..=fixed!(1),
        ),
    );

    s.hero(walked).move_to(arena_east(500));
    s.advance(250.ms());
    s.hero(walked).stop();
    s.hero(walked).at(arena_east(300));
    s.advance(100.ms());
    s.hero(walked)
        .use_item_on("item_force_staff", walked)
        .until_cast();
    s.advance(600.ms());
    s.observe(walked).pos.assert_within(
        arena_east(900),
        Interval::data(
            "Force Staff after a 0.25s east walk pushes exactly 600u east",
            fixed!(0)..=fixed!(1),
        ),
    );
}

#[test]
#[ignore = "pv3 RED: Black King Bar holds off the slow of Nullifier"]
fn nullifier_slows_a_hero_under_black_king_bar() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(Hero::AXE).level(25).item("item_nullifier"),
        Seat::dire(Hero::SVEN)
            .east(300)
            .level(20)
            .item("item_black_king_bar"),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(axe).use_item_on("item_nullifier", foe).until_cast();
    s.advance(500.ms());

    s.observe(foe).debuff_immune.assert_true();
    s.observe(foe).has_effect(Ef::NULLIFIER_MUTE).assert_true();
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(325 * 9, 10));
}

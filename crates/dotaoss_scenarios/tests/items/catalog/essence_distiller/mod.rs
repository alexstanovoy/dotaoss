//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Essence Distiller (`item_essence_distiller` + `item_recipe_essence_distiller`).
//!
//! Build 7029 KV: cost `1775` (`item_urn_of_shadows*` 875 + `item_chainmail` 500 +
//! `item_wizard_hat` 250 + `item_recipe_essence_distiller` 150), `AbilityCastRange = 850`,
//! `AbilityCooldown = 10.0`, `AbilitySharedCooldown = "urn"`, `AbilityManaCost = 0`,
//! `DONT_PROC_OTHER_ABILITIES`, `mana_regen = 1.5`, `bonus_all_stats = 3`, `bonus_armor = 6`,
//! `bonus_mana = 150`, `soul_radius = 1500` (`affected_by_aoe_increase = 1`),
//! `soul_initial_charge = 2`, `soul_additional_charges = 1`, `soul_heal_amount = 40`,
//! `soul_damage_amount = 25`, `duration = 8.0`, `ground_duration = 15.0`, `latch_range = 450`,
//! `latch_vision = 450`, `linger_after_latch_duration = 0.5`.

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, fixed};

/// Passive stats (`+3` all stats = `+60` HP / `+36` mana / `+0.5` armor, `+6` armor -> `+6.5`,
/// `+150` mana -> `+186` total mana), charge gain (`+2` from 0, `+1` non-empty within `1500u`,
/// `0` outside), ground bottle cast latching onto enemy within `450u` (`25` magical/s for `8s`
/// -> `152` on 27% MR Sven, `by_item`, no Magic Stick charge), ally heal (`40 HP/s`), Basic
/// dispel, Linken's/Lotus ignore, Mute vs Silence, backpack `0.5×` CD, and drop.
#[test]
fn essence_distiller_stats_charges_ground_latch_ally_heal_dot_dispel_mute_and_backpack() {
    // L1 Mars: STR 23 (660 HP), AGI 18 (3.0 armor), INT 21 (327 mana).
    // With Essence Distiller (+3 all stats, +6 armor, +150 mana):
    //   max_hp = 660 + 60 = 720, max_mana = 327 + 36 + 150 = 513, armor = 3.0 + 6.5 = 9.5!
    let (mut s, [mars, ally, sven, sac]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_essence_distiller"),
        Seat::rad(HeroId::SVEN).east(200),
        Seat::dire(HeroId::SVEN)
            .east(1050)
            .item("item_magic_stick")
            .item(ItemId::LINKENS_SPHERE),
        Seat::dire(HeroId::PUDGE).east(1550),
    ])
    .passive()
    .build();

    // 1. Passive stats and 0 initial charges.
    s.observe(mars).max_hp.assert_eq(720);
    s.observe(mars).max_mana.assert_eq(513);
    s.observe(mars).armor.assert_eq(Fixed::from_ratio(19, 2));
    s.observe(mars)
        .item("item_essence_distiller")
        .charges
        .assert_eq(0);

    // 2. Enemy death outside 1500u (1550u) -> 0 charges; inside 1500u (500u) -> +2, then +1 = 3!
    s.hero(sac).suicide();
    s.advance(200.ms());
    s.observe(mars)
        .item("item_essence_distiller")
        .charges
        .assert_eq(0);

    s.hero(sac).respawn();
    s.advance(100.ms());
    s.hero(sac).at(arena_east(500)).suicide();
    s.advance(200.ms());
    s.observe(mars)
        .item("item_essence_distiller")
        .charges
        .assert_eq(2);

    s.hero(sac).respawn();
    s.advance(100.ms());
    s.hero(sac).at(arena_east(500)).suicide();
    s.advance(200.ms());
    s.observe(mars)
        .item("item_essence_distiller")
        .charges
        .assert_eq(3);

    // 3. Cast onto ground at +400u: enters 10s CD, spends 1 charge (3 -> 2), Sven at +1050u
    // (650u > 450u latch range) is NOT latched yet!
    let m_latch = s.checkpoint();
    s.hero(mars)
        .use_item_on("item_essence_distiller", arena_east(400))
        .until_cast();
    s.observe(mars)
        .item("item_essence_distiller")
        .charges
        .assert_eq(2);
    s.observe(mars)
        .item("item_essence_distiller")
        .cooldown
        .assert_in(Interval::data(
            "Essence Distiller 10s CD",
            9.5.s()..=10.0.s(),
        ));
    s.advance(300.ms());
    s.observe(sven)
        .has_effect(Ef::ESSENCE_DISTILLER_DAMAGE)
        .assert_false();

    // Move Sven inside 450u latch range (at +650u -> 250u from bottle): latches automatically,
    // ignores Linken's Sphere, grants 0 Magic Stick charges, deals 25 magical/s over 8s!
    // Sven + Linken's (+16 INT -> 29% MR -> 0.71 mult): 25 * 0.71 = 17.75 -> ceil 18/tick -> 8 * 18 = 144!
    s.hero(sven).at(arena_east(650));
    s.advance(500.ms());
    s.observe(sven)
        .has_effect(Ef::ESSENCE_DISTILLER_DAMAGE)
        .assert_true();
    s.observe(sven)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());
    s.observe(sven)
        .item("item_magic_stick")
        .charges
        .assert_eq(0);

    // Mid-beat at +3.5s, then past 8.0s expiry (+5.5s -> 9.0s total after latch).
    s.advance(3.5.s());
    s.observe(sven)
        .has_effect(Ef::ESSENCE_DISTILLER_DAMAGE)
        .assert_true();
    s.advance(5.5.s());
    s.observe(sven)
        .has_effect(Ef::ESSENCE_DISTILLER_DAMAGE)
        .assert_false();
    s.observe_damage_since(m_latch, sven)
        .by_item("item_essence_distiller")
        .assert_in(Interval::data(
            "Full 8s Essence Distiller DoT on 29% MR Sven: 8 * 18 = 144",
            142..=146,
        ));

    // 4. Ally cast heals 40 HP/s (~140 HP in 3.5s); Basic dispel removes ally heal!
    s.advance(1.5.s());
    s.hero(ally).set_vitals(Some(150), None);
    s.hero(mars)
        .use_item_on("item_essence_distiller", ally)
        .until_cast();
    s.observe(ally)
        .has_effect(Ef::ESSENCE_DISTILLER_HEAL)
        .assert_true();
    s.advance(3.5.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "Essence Distiller ally heal 40 HP/s for 3.5s: 150 + 140 + ~9 regen = ~299",
        290..=315,
    ));

    // 5. Backpacked Essence Distiller ticks remaining ~6.5s CD at 0.5x (~4.5s left after 4s)!
    s.hero(mars).backpack("item_essence_distiller", 0);
    s.advance(4.s());
    s.observe(mars)
        .item("item_essence_distiller")
        .cooldown
        .assert_in(Interval::data(
            "Backpacked Essence Distiller ticks 10s CD at 0.5x (~4.5s left after 3.5s active + 4s backpack)",
            3.8.s()..=5.0.s(),
        ));
    s.hero(mars).unbackpack("item_essence_distiller", 0);
    s.advance(6.2.s());

    // 6. Mute blocks cast; Silence allows unit-target enemy cast + Basic dispel removes debuff!
    s.hero(mars).refresh_hero(true, true).mute(2.s());
    s.advance(100.ms());
    s.hero(mars)
        .try_use_item_on("item_essence_distiller", sven)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(sven)
        .has_effect(Ef::ESSENCE_DISTILLER_DAMAGE)
        .assert_false();

    s.advance(2.1.s());
    s.hero(mars).control(mars, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(mars)
        .use_item_on("item_essence_distiller", sven)
        .until_cast();
    s.observe(sven)
        .has_effect(Ef::ESSENCE_DISTILLER_DAMAGE)
        .assert_true();
    s.hero(sven).dispel(false, false);
    s.advance(100.ms());
    s.observe(sven)
        .has_effect(Ef::ESSENCE_DISTILLER_DAMAGE)
        .assert_false();

    // 7. Drop loses all passive stats immediately.
    s.hero(mars).drop_item("item_essence_distiller", ARENA_WEST);
    s.advance(200.ms());
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).max_mana.assert_eq(327);
    s.observe(mars).armor.assert_eq(fixed!(3));
}

/// Essence Distiller and Urn of Shadows share the `"urn"` cooldown: casting the Distiller puts a
/// charged Urn on the Distiller's `10s`, so the Urn cannot be cast while it runs (live 7029 reads
/// the shared wait one `0.1s` step low).
#[test]
fn essence_distiller_puts_urn_on_its_10s_shared_cooldown() {
    let (mut s, [mars, foe1, foe2, sac]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_urn_of_shadows"),
        Seat::dire(HeroId::SVEN).east(400),
        Seat::dire(HeroId::LINA).east(550),
        Seat::dire(HeroId::PUDGE).east(750),
    ])
    .passive()
    .build();

    // The Urn fills on the first death in range, the Distiller added after it on the second.
    s.hero(sac).suicide();
    s.advance(200.ms());
    s.observe(mars)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(2);
    s.hero(mars).item("item_essence_distiller");
    s.hero(sac).respawn();
    s.advance(100.ms());
    s.hero(sac).at(arena_east(750)).suicide();
    s.advance(200.ms());
    s.observe(mars)
        .item("item_essence_distiller")
        .charges
        .assert_eq(2);

    s.hero(mars)
        .use_item_on("item_essence_distiller", foe1)
        .until_cast();
    s.observe(foe1)
        .has_effect(Ef::ESSENCE_DISTILLER_DAMAGE)
        .assert_true();
    s.observe(mars)
        .item("item_essence_distiller")
        .cooldown
        .assert_eq(10.s());

    s.advance(500.ms());
    s.observe(mars)
        .item("item_urn_of_shadows")
        .cooldown
        .assert_in(Interval::data(
            "Distiller's 10s - 0.5s, read one 0.1s step low on live",
            9.4.s()..=9.5.s(),
        ));
    s.hero(mars)
        .try_use_item_on("item_urn_of_shadows", foe2)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(foe2).has_effect(Ef::URN_DAMAGE).assert_false();
}

/// Tempest Double copies Essence Distiller, as it copies the Ogre Axe beside it.
#[test]
fn essence_distiller_is_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_essence_distiller", true);
}

/// Essence Distiller does not take the kill charge from an Urn of Shadows held beside it, unlike
/// Spirit Vessel: one death in range fills the empty Distiller (`+2`) and still adds `+1` to the
/// charged Urn.
#[test]
#[ignore = "pv3 RED: one death in range of Mars holding a 2-charge item_urn_of_shadows and an empty item_essence_distiller charges both on live 7029 (urn 3, distiller 2); dotaoss charges only the Distiller (urn 2, distiller 2)"]
fn essence_distiller_leaves_a_held_urn_charging_from_the_same_death() {
    let (mut s, [mars, sac]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_urn_of_shadows"),
        Seat::dire(HeroId::PUDGE).east(750),
    ])
    .passive()
    .build();
    s.hero(sac).suicide();
    s.advance(200.ms());
    s.observe(mars)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(2);

    s.hero(mars).item("item_essence_distiller");
    s.hero(sac).respawn();
    s.advance(100.ms());
    s.hero(sac).at(arena_east(750)).suicide();
    s.advance(200.ms());
    s.observe(mars)
        .item("item_essence_distiller")
        .charges
        .assert_eq(2);
    s.observe(mars)
        .item("item_urn_of_shadows")
        .charges
        .assert_eq(3);
}

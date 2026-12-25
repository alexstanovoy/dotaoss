//! Comprehensive parity tests for Guardian Greaves
//! (`item_guardian_greaves` + `item_recipe_guardian_greaves`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 4350g = Arcane Boots (1500g) + Mekansm (1775g) + Recipe (1075g).
//! - Passive `+55` MS (boots max), `+5` armor, `+150` max mana, `+1.0` self mana regen,
//!   aura `+2.5` HP/s + `+1.5` mana/s within `1200u` (`modifier_item_guardian_greaves_aura`,
//!   no low-HP bonus regen in 7.42a).
//! - Active: `0` mana, `45s` CD, restores `+325` HP and `+200` mana within `1200u`, Basic Dispels
//!   caster ONLY (works while Silenced to self-dispel Silence!), applies `modifier_item_mekansm_noheal`.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Auto-combining Arcane Boots + Mekansm + Recipe builds Guardian Greaves with exact passive
/// stats (`+55` MS non-stacking with Boots, `+5` armor, `+150` mana), aura (`+2.5` HP/s, `+1.5`
/// mana/s), NO low-HP Guardian Aura bonus in 7.42a, and `+325` HP / `+200` mana active restore.
#[test]
fn guardian_greaves_combine_stats_aura_no_low_hp_bonus_and_mend_restore() {
    // Lina L1: 620 HP (base regen 2.35/s), 411 mana (base regen 1.4/s), 3.5 armor, 290 MS.
    // With Greaves: 561 mana, 8.5 armor, 345 MS; self regen = 4.85 HP/s, 3.9 mana/s.
    let (mut s, [carrier, ally_near, ally_far, foe]) = arena_passive([
        Seat::rad(Hero::LINA).hp(100), // < 25% HP to verify NO low-HP +14.5 HP/s bonus in 7.42a!
        Seat::rad(Hero::LINA).east(1100).pools(15, 0),
        Seat::rad(Hero::LINA).east(1240).pools(15, 0),
        Seat::dire(Hero::LINA).east(200).pools(15, 0),
    ]);

    s.hero(carrier)
        .item("item_arcane_boots")
        .item("item_mekansm")
        .item("item_recipe_guardian_greaves");
    s.advance(200.ms());
    s.observe(carrier)
        .item("item_guardian_greaves")
        .has
        .assert_true();
    s.observe(carrier).max_mana.assert_eq(561);
    s.observe(carrier)
        .armor
        .assert_eq(fixed!(5) + Fixed::from_ratio(21, 6));
    s.observe(carrier).move_speed.assert_eq(fixed!(345));

    // Boots MS does NOT stack with Boots of Speed (+45 -> still 345 MS).
    s.hero(carrier).item("item_boots");
    s.advance(100.ms());
    s.observe(carrier).move_speed.assert_eq(fixed!(345));

    // Aura presence: ally_near has it, ally_far (1240u) and enemy do not.
    s.observe(ally_near)
        .has_effect(Ef::GUARDIAN_GREAVES_AURA)
        .assert_true();
    s.observe(ally_far)
        .has_effect(Ef::GUARDIAN_GREAVES_AURA)
        .assert_false();
    s.observe(foe)
        .has_effect(Ef::GUARDIAN_GREAVES_AURA)
        .assert_false();

    // Low-HP (<25%) check: over 4s at 100/620 HP, carrier heals only 4 * 4.85 = 19.4 HP
    // (NOT 4 * 16.85 = 67 HP from pre-7.42 Guardian Aura!).
    s.hero(carrier).set_vitals(Some(100), Some(0));
    s.advance(4.s());
    s.observe(carrier).hp.assert_in(Interval::data(
        "No low-HP Guardian Aura bonus in 7.42a (100 + 4 * 4.85 = 119.4)",
        117..=123,
    ));
    s.observe(carrier).mana.assert_in(Interval::data(
        "Greaves self+aura mana regen (4 * (1.4 + 1.0 + 1.5) = 15.6)",
        14..=17,
    ));

    // Active Mend: 0 mana cost, 45s CD, +325 HP and +200 mana to carrier & ally_near, 0 to ally_far/foe.
    for u in [carrier, ally_near, ally_far, foe] {
        s.hero(u).set_vitals(Some(100), Some(0));
    }
    s.hero(carrier)
        .use_item("item_guardian_greaves")
        .until_cast();
    s.observe(carrier).hp.assert_in(Interval::data(
        "Greaves self heal +325 (100 -> 425)",
        424..=428,
    ));
    s.observe(carrier).mana.assert_in(Interval::data(
        "Greaves self mana +200 (0 mana cost!)",
        199..=202,
    ));
    s.observe(ally_near)
        .hp
        .assert_in(Interval::data("Greaves ally heal +325 at 1100u", 424..=428));
    s.observe(ally_near)
        .mana
        .assert_in(Interval::data("Greaves ally mana +200 at 1100u", 199..=202));
    s.observe(ally_far)
        .hp
        .assert_in(Interval::data("Greaves misses ally at 1240u", 99..=103));
    s.observe(foe)
        .hp
        .assert_in(Interval::data("Greaves ignores enemy", 99..=103));
    s.observe(carrier)
        .item("item_guardian_greaves")
        .cooldown
        .assert_in(Interval::data(
            "Greaves 45s CD read on the cast tick (live 0.1s steps in float32, +-0.01)",
            44.89.s()..=45.01.s(),
        ));
    s.observe(ally_near)
        .has_effect(Ef::MEKANSM_NOHEAL)
        .assert_true();
}

/// Mekansm lockout (`MEKANSM_NOHEAL`) blocks Guardian Greaves' `+325` HP heal while STILL
/// restoring `+200` mana AND self-dispelling Silence off the caster (without dispelling allies);
/// Mute blocks Guardian Greaves; Manta illusions inherit `+55` MS and `+150` mana, not `+5` armor.
#[test]
fn guardian_greaves_mek_lockout_self_dispel_only_mute_and_illusion() {
    let (mut s, [greaves, mek_ally, foe]) = arena_passive([
        Seat::rad(Hero::LINA)
            .items(["item_guardian_greaves", "item_manta"])
            .hp(100),
        Seat::rad(Hero::LINA).east(200).item("item_mekansm").hp(100),
        Seat::dire(Hero::LINA).east(350),
    ]);

    // 1. Ally casts Mekansm -> applies MEKANSM_NOHEAL to greaves carrier.
    s.hero(mek_ally).use_item("item_mekansm").until_cast();
    s.observe(greaves)
        .has_effect(Ef::MEKANSM_NOHEAL)
        .assert_true();

    // 2. Enemy silences both allies; greaves carrier casts Greaves while Silenced ->
    //    self-dispels Silence (ally stays Silenced!), restores +200 mana, heals 0 HP (locked out)!
    s.hero(foe).control(greaves, ControlKind::Silence, 4.s());
    s.hero(foe).control(mek_ally, ControlKind::Silence, 4.s());
    s.hero(greaves).set_vitals(Some(100), Some(0));
    s.advance(100.ms());
    s.observe(greaves).silenced.assert_true();
    s.observe(mek_ally).silenced.assert_true();

    s.hero(greaves)
        .use_item("item_guardian_greaves")
        .until_cast();
    s.observe(greaves).silenced.assert_false();
    s.observe(mek_ally).silenced.assert_true();
    s.observe(greaves).hp.assert_in(Interval::data(
        "Greaves HP heal blocked by MEKANSM_NOHEAL (0 heal)",
        99..=103,
    ));
    s.observe(greaves).mana.assert_in(Interval::data(
        "Greaves still restores +200 mana during MEKANSM_NOHEAL",
        199..=203,
    ));

    // 3. Mute blocks Guardian Greaves (after refreshing CD; test before Manta illusions disguise caster).
    s.hero(greaves).refresh_hero(true, true);
    s.hero(foe).control(greaves, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.hero(greaves)
        .try_use_item("item_guardian_greaves")
        .expect_any_rejected();
    s.advance(2.1.s());

    // 4. Manta illusion inherits +55 MS and +150 max mana (411 + 120 Manta + 150 Greaves = 681),
    //    NOT +5 raw armor (47/6 only).
    s.hero(greaves).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(greaves, 0);
    s.observe(ill).max_mana.assert_eq(681);
    s.observe(ill).armor.assert_eq(Fixed::from_ratio(47, 6));
}

/// Ordering Guardian Greaves (`IMMEDIATE | NO_TARGET`, no `IGNORE_CHANNEL`) while channeling a Town
/// Portal Scroll: live Dota 7029 keeps the TP channel and defers the order until the TP lands
/// (Guardian Greaves stays off cooldown at `+0.1s`, the hero lands beside the Radiant fountain,
/// then Guardian Greaves casts Mend right after landing).
#[test]
fn guardian_greaves_ordered_mid_tp_scroll_is_deferred_until_the_tp_lands() {
    let (mut s, [axe, _foe]) = duel(
        Seat::rad(Hero::AXE).items(["item_guardian_greaves", "item_tpscroll"]),
        Seat::dire(Hero::LINA).east(800),
    );
    // Control (equal in both engines): Mend ordered outside a channel starts its 45s cooldown.
    s.hero(axe).use_item("item_guardian_greaves").until_cast();
    s.observe(axe)
        .item("item_guardian_greaves")
        .cooldown
        .assert_in(Interval::data(
            "Guardian Greaves 45s CD read on the cast tick (live 0.1s steps in float32, +-0.01)",
            44.89.s()..=45.01.s(),
        ));

    s.hero(axe).refresh_hero(true, true);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(axe).use_item_on("item_tpscroll", home);
    s.advance(1.s());
    s.hero(axe).use_item("item_guardian_greaves");
    s.advance(100.ms());
    s.observe(axe)
        .item("item_guardian_greaves")
        .cooldown
        .assert_eq(std::time::Duration::ZERO);
    s.advance(2.5.s());
    s.observe(axe).pos.assert_within(
        home,
        Interval::data(
            "TP Scroll landed beside the Radiant fountain (not at the arena 11806u away)",
            fixed!(0)..=fixed!(1200),
        ),
    );
    s.observe(axe)
        .item("item_guardian_greaves")
        .cooldown
        .assert_in(Interval::data(
            "Deferred Mend cast right after the TP lands, 3.1-3.2s after the TP order: 45s CD read at +2.6s \
             (live 44.5 or 44.6 in 0.1s float32 steps, +-0.01)",
            44.49.s()..=44.61.s(),
        ));
}

/// Live Dota 7029: Gleipnir (+75 AoE, carried before equipping Guardian Greaves) widens Guardian
/// Greaves's `aura_radius` and `replenish_radius` from 1200u to 1275u (reaching an ally at 1240u),
/// and Mend heals allied lane creeps for the full +325 HP.
#[test]
fn guardian_greaves_gleipnir_widens_aura_and_mend_radius_and_heals_lane_creeps() {
    let (mut s, [carrier, ally_far, _foe]) = arena_passive([
        Seat::rad(Hero::LINA).item("item_gungir"),
        Seat::rad(Hero::LINA).east(1240).pools(15, 0),
        Seat::dire(Hero::LINA).east(2000),
    ]);

    // Control: before equipping Guardian Greaves, ally at 1240u has no Guardian Aura.
    s.advance(200.ms());
    s.observe(ally_far)
        .has_effect(Ef::GUARDIAN_GREAVES_AURA)
        .assert_false();

    // Probe: equip Guardian Greaves while carrying Gleipnir (+75 AoE -> 1275u) -> ally at 1240u
    // receives Guardian Aura AND +325 HP / +200 mana from Mend, and allied lane creep heals +325.
    s.hero(carrier).item("item_guardian_greaves");
    let creep = s.spawn_demo_melee_creep(carrier, Team::Radiant, arena_east(200));
    s.unit(creep).hold();
    s.advance(600.ms());
    s.observe(ally_far)
        .has_effect(Ef::GUARDIAN_GREAVES_AURA)
        .assert_true();
    s.hero(ally_far).set_vitals(Some(100), Some(0));
    s.unit(creep).set_vitals(Some(100), None);
    s.hero(carrier)
        .use_item("item_guardian_greaves")
        .until_cast();
    s.observe(ally_far).hp.assert_in(Interval::data(
        "Gleipnir widens Greaves Mend to 1240u (+325 HP: 100 -> 425)",
        423..=429,
    ));
    s.observe(ally_far).mana.assert_in(Interval::data(
        "Gleipnir widens Greaves Mend mana to 1240u (+200 mana)",
        198..=204,
    ));
    s.observe(creep).hp.assert_in(Interval::data(
        "Greaves Mend heals allied lane creep (+325 HP: 100 -> 425)",
        423..=429,
    ));
}

/// Live Dota 7029: Octarine Core (20% CDR) reduces Guardian Greaves's cooldown (45s -> 36s) AND
/// shortens `modifier_item_mekansm_noheal` to 35s (45 * 0.8 - 1 = 35s), so a second Mend at +36s
/// heals again while a second Mend at +30s is still locked out.
#[test]
fn guardian_greaves_octarine_core_shortens_mekansm_noheal_to_35s() {
    let (mut s, [carrier, ally, _foe]) = arena_passive([
        Seat::rad(Hero::LINA).items(["item_guardian_greaves", "item_octarine_core"]),
        Seat::rad(Hero::LINA).east(200),
        Seat::dire(Hero::LINA).east(2000),
    ]);

    s.hero(carrier)
        .use_item("item_guardian_greaves")
        .until_cast();
    s.observe(carrier)
        .item("item_guardian_greaves")
        .cooldown
        .assert_in(Interval::data(
            "Greaves + Octarine 36s CD",
            35.7.s()..=36.05.s(),
        ));
    s.observe(ally).has_effect(Ef::MEKANSM_NOHEAL).assert_true();

    // At 34.0s: lockout still active; at 35.5s: lockout expired!
    s.advance(34.0.s());
    s.observe(ally).has_effect(Ef::MEKANSM_NOHEAL).assert_true();
    s.advance(1.6.s());
    s.observe(ally)
        .has_effect(Ef::MEKANSM_NOHEAL)
        .assert_false();
}

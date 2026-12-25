//! Comprehensive parity tests for Divine Regalia (`item_divine_regalia`, Tier 4 Neutral Artifact).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Tier 4 Neutral Artifact (unpurchasable, unsellable, 14 Madstone at 50:00+).
//! - Passive `+25%` outgoing damage across Physical, Magical, and Pure damage (`+32.5%` with
//!   Dormant Curio, tested in `legacy_non_vscript.rs`); ignores Break & Mute.
//! - Breaks permanently on carrier death (reverts outgoing damage to `1.0x`), while Aegis
//!   reincarnation preserves Divine Regalia intact.
//! - Manta illusions DO inherit Divine Regalia's `+25%` outgoing damage on live Dota 7029.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, offset};

/// Divine Regalia amplifies Physical, Magical, and Pure outgoing damage by `+25%`, ignores Break &
/// Mute, and permanently breaks upon real death (`suicide` + `respawn`).
#[test]
fn divine_regalia_outgoing_phys_magic_pure_break_mute_and_death() {
    // Lina L1:
    // - Attack dmg 50..56 vs Lina L1 (armor 3.5 -> 0.82645):
    //   bare = 41..46, Regalia (+25%) = 51.7..57.9 (51..=59).
    // - Dragon Slave L1 (65 raw) vs Lina L1 (MR 28.5% -> 0.715):
    //   bare = 46..47, Regalia (+25%) = 58.1 (56..=61).
    // Omniknight L1 Purification (90 Pure dmg to adjacent enemy):
    //   Regalia (+25%) = 112.5 (111..=114).
    let (mut s, [lina_reg, omni_reg, foe]) = arena_facing([
        Seat::rad(Hero::LINA)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1)
            .neutral(4, "item_divine_regalia", None)
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::OMNIKNIGHT)
            .offset(0, -180)
            .level(1)
            .learn(Ab::PURIFICATION, 1)
            .neutral(4, "item_divine_regalia", None)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA).east(200).held().no_auto_attack(),
    ]);

    // 1. Magical spell (+25% Regalia).
    let m1 = s.checkpoint();
    s.hero(lina_reg)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(200))
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Divine Regalia +25% magic Dragon Slave (65 * 1.25 * 0.715 = 58.1)",
            56..=61,
        ));

    // 2. Pure damage (+25% Omniknight Purification 90 * 1.25 = 112.5).
    s.hero(omni_reg).at(arena_east(100));
    s.hero(foe).set_vitals(Some(620), None);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(omni_reg)
        .cast_on(Ab::PURIFICATION, omni_reg)
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::PURIFICATION)
        .assert_in(Interval::data(
            "Divine Regalia +25% Pure Purification (90 * 1.25 = 112.5)",
            111..=114,
        ));

    // 3. Physical attack + Break/Mute do not disable Divine Regalia (+25% on Lina 50..56 ->
    //    50..56 * 1.25 * 0.82645 = 51.7..57.9).
    s.hero(foe).set_vitals(Some(620), None);
    s.hero(foe).control(lina_reg, ControlKind::Break, 3.s());
    s.hero(foe).control(lina_reg, ControlKind::Mute, 3.s());
    s.advance(100.ms());
    let m3 = s.checkpoint();
    s.hero(lina_reg).attack(foe).until_hit_on(foe);
    s.hero(lina_reg).stop();
    s.advance(100.ms());
    s.observe_damage_since(m3, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Divine Regalia +25% physical attack under Break+Mute (50..56 * 1.25 * 0.82645 = 52..58)",
            50..=60,
        ));

    // 4. Real death permanently breaks Divine Regalia -> Dragon Slave drops back to bare 46..48!
    s.hero(lina_reg).suicide();
    s.advance(200.ms());
    s.hero(lina_reg).respawn();
    s.hero(lina_reg).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(foe).set_vitals(Some(620), None);
    s.advance(100.ms());
    let m4 = s.checkpoint();
    s.hero(lina_reg)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(200))
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe_damage_since(m4, foe)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Broken Divine Regalia after death deals bare 1.0x Dragon Slave (46..48)",
            45..=49,
        ));
}

/// Aegis of the Immortal reincarnation preserves Divine Regalia intact (verified live 7029).
#[test]
fn divine_regalia_with_aegis_reincarnation_does_not_break() {
    let (mut s, [lina, foe]) = arena_facing([
        Seat::rad(Hero::LINA)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1)
            .item("item_aegis")
            .neutral(4, "item_divine_regalia", None)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(200)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1)
            .held()
            .no_auto_attack(),
    ]);

    s.hero(lina).set_vitals(Some(10), None);
    s.hero(foe)
        .cast_on(Ab::DRAGON_SLAVE, ARENA_WEST)
        .until_cast();
    s.advance(6.2.s()); // 5.0s Aegis reincarnation + margin
    s.observe(lina).alive.assert_true();

    s.hero(lina).refresh_hero(true, true);
    s.hero(foe).set_vitals(Some(620), None);
    let m = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(200))
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Divine Regalia intact after Aegis reincarnation (+25% Dragon Slave = 58)",
            56..=61,
        ));
}

/// On live Dota 7029, Manta illusions inherit Divine Regalia's `+25%` outgoing damage.
#[test]
fn divine_regalia_manta_illusion_inherits_outgoing_damage() {
    // Lina L1 + Manta (+10 INT) + 3x Mystic Staff (+75 INT) -> base dmg 134..142.
    // Ranged Manta illusion deals 25% (`images_do_damage_percent_ranged = -75`) = 33.5..35.5
    // vs Lina L1 (armor 3.5 -> 0.82645):
    // - Bare: 33.5..35.5 * 0.82645 = 27.7..29.3 (28).
    // - Regalia (+25%): 33.5..35.5 * 1.25 * 0.82645 = 34.6..36.7 (34..=38, live 36).
    let (mut s, [lina, foe]) = arena_facing([
        Seat::rad(Hero::LINA)
            .items([
                "item_manta",
                "item_mystic_staff",
                "item_mystic_staff",
                "item_mystic_staff",
            ])
            .neutral(4, "item_divine_regalia", None)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA).east(200).held().no_auto_attack(),
    ]);

    s.hero(lina).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(lina, 0);
    let ill1 = s.illusion(lina, 1);
    s.hero(lina).at(offset(ARENA_WEST, -200, 0));
    s.unit(ill1).at(offset(ARENA_WEST, 0, -300)).stop();
    s.advance(100.ms());
    s.unit(ill).at(ARENA_WEST).stop();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.unit(ill).attack(foe).until_hit_on(foe);
    s.unit(ill).stop();
    s.advance(100.ms());
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Manta illusion inherits Divine Regalia +25% outgoing damage (25% of 134..142 * 1.25 * 0.826 = 35..37)",
            34..=38,
        ));
}

/// On carrier death, breaking Divine Regalia ALSO disables its paired Tier 4 enchantment
/// (`item_enhancement_fleetfooted`, `+115` MS), whereas a control hero with another Tier 4
/// artifact (`item_heavy_blade`) keeps its enchantment after death.
#[test]
fn divine_regalia_death_also_disables_paired_enchantment() {
    // Anti-Mage L1: bare MS = 315; with Fleetfooted (+115) = 430.
    let (mut s, [am_reg, am_ctrl, _foe]) = arena_passive([
        Seat::rad(Hero::ANTIMAGE).neutral(
            4,
            "item_divine_regalia",
            Some(dotaoss_testkit::item("item_enhancement_fleetfooted")),
        ),
        Seat::rad(Hero::ANTIMAGE).offset(0, 180).neutral(
            4,
            "item_heavy_blade",
            Some(dotaoss_testkit::item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(Hero::LINA).east(600),
    ]);

    // Control before death: both heroes have 430 MS (315 + 115 Fleetfooted).
    s.observe(am_reg).move_speed.assert_eq(Fixed::from_int(430));
    s.observe(am_ctrl)
        .move_speed
        .assert_eq(Fixed::from_int(430));

    // Real death & respawn for both: Heavy Blade keeps Fleetfooted (430), broken Regalia loses it (315).
    s.hero(am_reg).suicide();
    s.hero(am_ctrl).suicide();
    s.advance(200.ms());
    s.hero(am_reg).respawn();
    s.hero(am_ctrl).respawn();
    s.advance(100.ms());
    s.observe(am_ctrl)
        .move_speed
        .assert_eq(Fixed::from_int(430));
    s.observe(am_reg).move_speed.assert_eq(Fixed::from_int(315));
}

/// Wraith King Reincarnation preserves Divine Regalia intact (+25% outgoing damage after rising).
#[test]
fn divine_regalia_survives_wraith_king_reincarnation() {
    let (mut s, [wk, foe]) = arena_facing([
        Seat::rad(Hero::WRAITH_KING)
            .level(18)
            .skills(&[(Ab::WRAITHFIRE_BLAST, 4), (Ab::REINCARNATION, 3)])
            .neutral(4, "item_divine_regalia", None)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(250)
            .level(1)
            .items(["item_heart", "item_heart"])
            .item("item_dagon_5")
            .held()
            .no_auto_attack(),
    ]);

    // Control before Reincarnation: R4 Wraithfire Blast impact with +25% Regalia = 123 (bare would be ~98).
    let m_pre = s.checkpoint();
    s.hero(wk)
        .cast_on(Ab::WRAITHFIRE_BLAST, foe)
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe_damage_since(m_pre, foe)
        .by_ability(Ab::WRAITHFIRE_BLAST)
        .assert_in(Interval::data(
            "Control: pre-Reincarnation Wraithfire Blast impact with Regalia (+25% -> 123)",
            120..=126,
        ));

    // Trigger Wraith King Reincarnation via enemy Dagon 5 kill.
    s.hero(wk).set_vitals(Some(10), None);
    s.hero(foe).use_item_on("item_dagon_5", wk).until_cast();
    s.advance(4.2.s()); // 3.0s reincarnation + margin
    s.observe(wk).alive.assert_true();

    // After Reincarnation, Divine Regalia remains intact (still 123, not bare 98).
    s.hero(wk).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m = s.checkpoint();
    s.hero(wk)
        .cast_on(Ab::WRAITHFIRE_BLAST, foe)
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::WRAITHFIRE_BLAST)
        .assert_in(Interval::data(
            "Divine Regalia intact after Wraith King Reincarnation (+25% Wraithfire Blast impact = 123)",
            120..=126,
        ));
}

/// Killing Arc Warden's Tempest Double does NOT break the main hero's Divine Regalia.
#[test]
fn divine_regalia_tempest_double_death_does_not_break_main_regalia() {
    let (mut s, [arc, foe]) = arena_facing([
        Seat::rad(Hero::ARC_WARDEN)
            .level(6)
            .skills(&[(Ab::FLUX, 1), (Ab::TEMPEST_DOUBLE, 1)])
            .item("item_dagon")
            .neutral(4, "item_divine_regalia", None)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(300)
            .level(1)
            .items(["item_heart", "item_heart"])
            .item("item_dagon_5")
            .held()
            .no_auto_attack(),
    ]);

    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(120))
        .until_cast();
    s.advance(200.ms());
    let dbl = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.unit(dbl).set_vitals(Some(10), None);
    s.hero(foe).use_item_on("item_dagon_5", dbl).until_cast();
    s.advance(200.ms());
    // Control: Tempest Double died.
    s.observe(dbl).alive.assert_false();
    s.observe(arc).alive.assert_true();

    // Main Arc Warden's Dagon 1 (400 raw * 0.715 MR = 286 bare; +25% Regalia = 357.5) keeps +25%!
    let m = s.checkpoint();
    s.hero(arc).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m, foe)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Main Arc Warden keeps Divine Regalia +25% after Tempest Double dies (358)",
            352..=364,
        ));
}

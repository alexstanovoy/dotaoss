//! Comprehensive parity tests for Divine Regalia (`item_divine_regalia`, Tier 4 Neutral Artifact).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Tier 4 Neutral Artifact (unpurchasable, unsellable, 14 Madstone at 50:00+).
//! - Passive `+25%` outgoing damage across Physical, Magical, and Pure damage (`+32.5%` with
//!   Dormant Curio, tested in `legacy_non_vscript.rs`); ignores Break & Mute.
//! - Breaks permanently on carrier death (reverts outgoing damage to `1.0x`), while Aegis
//!   reincarnation preserves Divine Regalia intact.
//! - Manta illusions DO inherit Divine Regalia's `+25%` outgoing damage on live Dota 7029
//!   (pinned as `pv3 RED` below).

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

/// On live Dota 7029, Manta illusions inherit Divine Regalia's `+25%` outgoing damage; `dotaoss`
/// strips `outgoing_damage_pct` from illusions via `kept(illusion, carried.outgoing_damage_pct)`
/// in `stats/mod.rs:3518`.
#[test]
#[ignore = "pv3 RED: live Dota 7029 Manta illusions inherit Divine Regalia +25% outgoing damage (act 37 solo, 36 batch), while dotaoss zeroes outgoing_damage_pct on illusions via kept(illusion, ...) in stats/mod.rs:3518 (SOFT 28)"]
fn divine_regalia_manta_illusion_inherits_outgoing_damage() {
    // Lina L1 + Manta (+10 INT) + 3x Mystic Staff (+75 INT) -> base dmg 134..142.
    // Ranged Manta illusion deals 25% (`images_do_damage_percent_ranged = -75`) = 33.5..35.5
    // vs Lina L1 (armor 3.5 -> 0.82645):
    // - Bare (no Regalia, dotaoss): 33.5..35.5 * 0.82645 = 27.7..29.3 (28).
    // - Live Regalia (+25%):        33.5..35.5 * 1.25 * 0.82645 = 34.6..36.7 (34..=38, live 36).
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

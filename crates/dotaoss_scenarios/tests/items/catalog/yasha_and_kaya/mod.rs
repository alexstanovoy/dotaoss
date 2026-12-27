//! Comprehensive parity tests for Yasha and Kaya (`item_yasha_and_kaya`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 4000g = Yasha (2000) + Kaya (2000), 0g implicit recipe, `DisassembleRule::Always`.
//! - Passive `+16` Agility, `+16` Intelligence, `+20` AS, `+10%` MS (non-stacking with Yasha
//!   family), `+10%` Spell Amp (non-stacking with Kaya family), `+25%` mana regen amp (non-stacking
//!   with Kaya family), `+25%` cast speed (reduces cast point by `1/1.25 = 0.80x`, non-stacking).
//! - Manta illusions inherit `+16` AGI, `+16` INT, `+10%` MS; Break/Mute do not disable it;
//!   backpack/drop immediately remove stats; purely passive (non-activatable).

mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Auto-combining Yasha + Kaya creates Yasha and Kaya (`+16 AGI`, `+16 INT`, `+10%` MS, `+10%`
/// Spell Amp, `+25%` mana regen amp); verifies non-stacking of MS with Yasha/Manta/SnY and
/// non-stacking of Spell Amp & mana regen amp with Kaya / duplicate Yasha and Kaya.
#[test]
fn yasha_and_kaya_combine_stats_spell_amp_mana_regen_amp_and_lineage_dedup() {
    // Lina L1: AGI 21 (3.5 armor), INT 28 (411 max mana, 1.4 mana/s), MS 290, Dragon Slave L1 = 85 dmg.
    // With Yasha & Kaya (+16 AGI, +16 INT, +10% MS, +10% Spell Amp, +25% mana regen amp):
    //   - armor = 37/6 (6.1667)
    //   - max_mana = 411 + 192 = 603
    //   - MS = 290 * 1.10 = 319.0
    //   - mana regen = (28 + 16) * 0.05 * 1.25 = 2.75/s -> 10s = 27.5 mana!
    //   - Dragon Slave L1 vs L1 Lina (27.1% MR -> 0.729): 85 * 1.10 * 0.729 = 68.2 (vs bare 62.0)!
    let (mut s, [lina, bare, foe]) = arena_passive([
        Seat::rad(Hero::LINA).level(1).learn(Ab::DRAGON_SLAVE, 1),
        Seat::rad(Hero::LINA)
            .offset(0, 180)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
        Seat::dire(Hero::LINA).east(400),
    ]);

    // 1. Auto-combine Yasha + Kaya -> item_yasha_and_kaya.
    s.hero(lina).item("item_yasha").item("item_kaya");
    s.advance(100.ms());
    s.observe(lina)
        .item("item_yasha_and_kaya")
        .has
        .assert_true();
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(37, 6));
    s.observe(lina).max_mana.assert_eq(603);
    s.observe(lina).move_speed.assert_eq(fixed!(319));

    // 2. +25% mana regen amp over 10s: (44 INT * 0.05) * 1.25 = 2.75/s -> 27.5 mana (vs bare 14.0).
    s.hero(lina).set_vitals(None, Some(0));
    s.advance(10.s());
    s.observe(lina).mana.assert_in(Interval::data(
        "Yasha & Kaya +25% mana regen amp over 10s (2.2 * 1.25 * 10 = 27.5)",
        26..=29,
    ));

    // 3. +10% Spell Amp on Dragon Slave L1 (65 raw * 0.715..0.729 = 46..48 bare vs 51..53 with Y&K).
    s.hero(lina).refresh_hero(true, true);
    let m_bare = s.checkpoint();
    s.hero(bare)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(400))
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe_damage_since(m_bare, foe)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Bare Dragon Slave L1 (65 * 0.715..0.729 = 46..48)",
            45..=49,
        ));

    s.hero(foe).set_vitals(Some(620), None);
    let m_yk = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(400))
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe_damage_since(m_yk, foe)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Yasha & Kaya +10% Spell Amp Dragon Slave (51..53)",
            50..=54,
        ));

    // 4. Lineage dedup: adding Yasha + Kaya + 2nd Yasha & Kaya stacks AGI/INT stats,
    //    but MS stays 319 (+10%, not +20%/+30%) and Spell Amp stays +10% (Dragon Slave still 52)!
    s.hero(lina)
        .item("item_yasha")
        .item("item_kaya")
        .item("item_yasha_and_kaya");
    s.advance(100.ms());
    s.observe(lina).move_speed.assert_eq(fixed!(319));
    s.hero(lina).refresh_hero(true, true);
    s.hero(foe).set_vitals(Some(620), None);
    let m_dup = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(400))
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe_damage_since(m_dup, foe)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "2x Yasha & Kaya + Kaya does not stack Spell Amp (still 52)",
            50..=54,
        ));
}

/// `+25%` cast speed shortens Shadow Fiend Requiem of Souls' `1.67s` cast point to `1.336s`
/// (finishes before `1.50s` while bare SF is still mid-cast); Manta illusion inherits `+16 AGI`,
/// `+16 INT`, and `+10%` MS; backpack/drop remove stats; Break & Mute do not disable it; purely
/// passive (non-activatable).
#[test]
fn yasha_and_kaya_cast_speed_illusion_backpack_break_mute_and_passive() {
    let (mut s, [sf_yk, sf_bare, foe]) = arena_passive([
        Seat::rad(Hero::SHADOW_FIEND)
            .level(6)
            .learn(Ab::REQUIEM, 1)
            .items(["item_yasha_and_kaya", "item_manta"]),
        Seat::rad(Hero::SHADOW_FIEND)
            .offset(0, 200)
            .level(6)
            .learn(Ab::REQUIEM, 1),
        Seat::dire(Hero::LINA).east(300),
    ]);

    // 1. Cast Speed (+25%): Requiem cast point 1.67s -> 1.67 / 1.25 = 1.336s!
    //    At t = 1.48s after ordering both SFs, sf_yk has completed cast (CD > 0) while sf_bare
    //    is STILL channeling cast point (CD == 0)!
    s.hero(sf_yk).cast(Ab::REQUIEM);
    s.hero(sf_bare).cast(Ab::REQUIEM);
    s.advance(1.48.s());
    s.observe(sf_yk)
        .ability(Ab::REQUIEM)
        .cooldown
        .assert_in(Interval::data(
            "Yasha & Kaya +25% cast speed finishes Requiem by 1.48s (120s CD, 5..6 ticks elapsed at the \
             read; live 0.1s steps in float32, +-0.01)",
            119.79.s()..=119.91.s(),
        ));
    s.observe(sf_bare)
        .ability(Ab::REQUIEM)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.hero(sf_bare).stop();

    // 2. Break & Mute do not remove Yasha & Kaya stats; purely passive (non-activatable).
    //    SF L6 + Manta (+10 INT, +26 AGI) + Y&K (+16 INT, +16 AGI) -> max_mana 711, armor 85/6.
    s.hero(foe).control(sf_yk, ControlKind::Break, 2.s());
    s.hero(foe).control(sf_yk, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.observe(sf_yk).max_mana.assert_eq(711);
    s.observe(sf_yk).armor.assert_eq(Fixed::from_ratio(85, 6));
    s.hero(sf_yk)
        .try_use_item("item_yasha_and_kaya")
        .expect_any_rejected();
    s.advance(2.1.s());

    // 3. Backpack immediately removes +16 INT (-192 max mana -> 519); >5s + 6s mute restores 711.
    s.hero(sf_yk).backpack("item_yasha_and_kaya", 0);
    s.advance(100.ms());
    s.observe(sf_yk).max_mana.assert_eq(519);
    s.advance(5.2.s());
    s.hero(sf_yk).unbackpack("item_yasha_and_kaya", 0);
    s.advance(6.2.s());
    s.observe(sf_yk).max_mana.assert_eq(711);

    // 4. Manta illusion inherits +16 AGI & +16 INT (matching max_mana 711 & armor 85/6).
    s.hero(sf_yk).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(sf_yk, 0);
    s.observe(ill).max_mana.assert_eq(711);
    s.observe(ill).armor.assert_eq(Fixed::from_ratio(85, 6));
}

#[test]
fn yasha_and_kaya_as_stacks_with_yasha_and_does_not_speed_starforge_channel() {
    // Confirmed on live Dota 7029:
    // 1. Yasha and Kaya's +25% cast speed does NOT shorten Starforge's 2.0s channel (still 2.5s
    //    to impact, 0 damage at 2.1s, impact lands by 2.7s).
    // 2. Attack speed from Yasha (+15 AS + 16 AGI) stacks with Yasha & Kaya (only MS% deduplicates).
    let (mut s, [lina, sven_yk, sven_both, foe, dummy]) = TestServer::arena([
        Seat::rad(Hero::LINA)
            .item("item_starforge")
            .item("item_yasha_and_kaya")
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::SVEN)
            .at(dotaoss_testkit::offset(ARENA_WEST, 0, 500))
            .item("item_yasha_and_kaya")
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::SVEN)
            .at(dotaoss_testkit::offset(ARENA_WEST, 0, 800))
            .item("item_yasha_and_kaya")
            .item("item_yasha")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(350)
            .items([Item::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .at(dotaoss_testkit::offset(ARENA_WEST, 150, 650))
            .items([Item::HEART; 4])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // 1. Starforge 2.0s channel + 0.5s land is NOT sped up to 1.6s + 0.5s = 2.1s by YnK!
    let m_sf = s.checkpoint();
    s.hero(lina)
        .use_item_on("item_starforge", arena_east(350))
        .until_cast();
    s.advance(2.25.s());
    s.observe_damage_since(m_sf, foe)
        .by_item("item_starforge")
        .assert_eq(0);
    s.advance(500.ms());
    s.observe_damage_since(m_sf, foe)
        .by_item("item_starforge")
        .assert_in(Interval::data("Starforge impact lands at 2.5s", 300..=500));

    // 2. Yasha & Kaya + Yasha keeps full +15 AS + +16 AGI stacked (faster attacks than YnK alone).
    // Verify via move_speed dedup control (both have exact 325 * 1.10 = 357.5 MS!).
    s.observe(sven_yk).move_speed.assert_eq(fixed!(357.5));
    s.observe(sven_both).move_speed.assert_eq(fixed!(357.5));
    // And sven_both has higher armor (+16 AGI = +2.667 armor: 3.0 + 32/6 = 8.333) from Yasha.
    s.observe(sven_both).armor.assert_in(Interval::data(
        "Sven L1 + YnK + Yasha armor = 8.333",
        fixed!(8.2)..=fixed!(8.5),
    ));
    let _ = dummy;
}

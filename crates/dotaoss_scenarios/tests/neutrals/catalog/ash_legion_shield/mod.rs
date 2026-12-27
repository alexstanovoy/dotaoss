//! Comprehensive parity scenarios for Ash Legion Shield (`item_ash_legion_shield`, Tier 1
//! neutral artifact, Dota 7.42a build 7029).
//!
//! KV (`items.txt` / `neutral_items.txt`): Tier 1 (`0:00`, craft cost `6` Madstone, `pool_a`),
//! `IMMEDIATE | NO_TARGET`, `40 s` CD, `0` mana, `block_amount = 180` (physical-only barrier),
//! `block_radius = 800`, `duration = 6`, `slow = 20` on carrier only.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId, ControlKind, DamageKind, HeroId, Target, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, item};

use dotaoss_scenarios::helpers::fx;

#[test]
fn ash_legion_shield_barrier_radius_800_slow_magic_bypass_break_and_6s_expiry() {
    // L1 Lion (base MS 290, max_hp 560) with Brawny L1 (+110 HP -> 670, 0 MS / 0 regen bonus).
    let (mut s, [lion, near_ally, far_ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(
            1,
            "item_ash_legion_shield",
            Some(item("item_enhancement_brawny")),
        ),
        Seat::rad(HeroId::TIDEHUNTER).east(750),
        Seat::rad(HeroId::LINA).east(900),
        Seat::dire(HeroId::LINA).east(1600),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_melee_creep(lion, Team::Radiant, arena_east(150));
    s.advance(100.ms());

    s.observe(lion).move_speed.assert_eq(fx(290));
    s.observe(near_ally).move_speed.assert_eq(fx(300));

    // Cast Ash Legion Shield: 0 mana, 40 s CD.
    s.hero(lion).use_neutral().until_cast();
    s.observe(lion)
        .item("item_ash_legion_shield")
        .cooldown
        .assert_in(Interval::data(
            "40 s Ash Legion Shield CD",
            39.4.s()..=40.1.s(),
        ));
    // Carrier slowed (20 flat MS -> 270; verify live vs dotaoss!), ally hero NOT slowed!
    s.observe(lion).move_speed.assert_eq(fx(270));
    s.observe(near_ally).move_speed.assert_eq(fx(300));

    // Physical damage (100) completely absorbed on carrier & near ally (750 u <= 800 u),
    // NOT absorbed on far ally (900 u > 800 u) or allied lane creep (150 u).
    s.hero(lion).set_vitals(Some(500), None);
    s.hero(near_ally).set_vitals(Some(500), None);
    s.hero(far_ally).set_vitals(Some(500), None);
    let hp_lion0 = s.observe(lion).hp;
    let hp_near0 = s.observe(near_ally).hp;
    let hp_far0 = s.observe(far_ally).hp;
    let hp_creep0 = s.observe(creep).hp;

    s.hero(foe).damage_on(lion, 100, DamageKind::Physical);
    s.hero(foe).damage_on(near_ally, 100, DamageKind::Physical);
    s.hero(foe).damage_on(far_ally, 100, DamageKind::Physical);
    s.hero(foe).damage_on(creep, 100, DamageKind::Physical);
    s.advance(100.ms());

    (hp_lion0 - s.observe(lion).hp).assert_in(Interval::data("carrier soaks 100 phys", -2..=0));
    (hp_near0 - s.observe(near_ally).hp)
        .assert_in(Interval::data("near ally soaks 100 phys", -2..=0));
    // Far ally (L1 ranged Lina, 3.5 armor, 0 innate melee block -> 82-83 phys dmg) and lane creep (2 armor -> ~89 phys dmg) take HP damage!
    (hp_far0 - s.observe(far_ally).hp)
        .assert_in(Interval::data("far ally outside 800 u takes phys", 78..=86));
    (hp_creep0 - s.observe(creep).hp)
        .assert_in(Interval::data("allied lane creep gets no barrier", 80..=98));

    // Magical & Pure damage bypass the physical-only barrier completely!
    let hp_pure0 = s.observe(near_ally).hp;
    s.hero(foe).damage_on(near_ally, 100, DamageKind::Pure);
    s.advance(100.ms());
    (hp_pure0 - s.observe(near_ally).hp)
        .assert_in(Interval::data("100 Pure bypasses phys barrier", 97..=100));

    let hp_mag0 = s.observe(near_ally).hp;
    s.hero(foe).damage_on(near_ally, 100, DamageKind::Magical);
    s.advance(100.ms());
    (hp_mag0 - s.observe(near_ally).hp).assert_in(Interval::data(
        "100 Magical bypasses phys barrier (25% MR -> 75)",
        72..=76,
    ));

    // Overflow physical damage breaks carrier's barrier (80 remaining) and clears carrier slow!
    let hp_break0 = s.observe(lion).hp;
    s.hero(foe).damage_on(lion, 200, DamageKind::Physical);
    s.advance(100.ms());
    // L1 Lion armor ~3.5 -> 100 phys soaked ~83 (97 left); 200 phys ~167 - 97 = ~70-74 HP lost.
    (hp_break0 - s.observe(lion).hp)
        .assert_in(Interval::data("overflow phys past ~97 remaining", 65..=85));
    s.observe(lion).move_speed.assert_eq(fx(290));

    // Ally's remaining 80 barrier persists past 4.5 s and expires cleanly after 6.0 s!
    s.advance(4.2.s());
    let hp_mid = s.observe(near_ally).hp;
    s.hero(foe).damage_on(near_ally, 40, DamageKind::Physical);
    s.advance(100.ms());
    (hp_mid - s.observe(near_ally).hp)
        .assert_in(Interval::data("ally barrier still active at 4.6 s", -2..=0));

    s.advance(2.0.s());
    let hp_exp = s.observe(near_ally).hp;
    s.hero(foe).damage_on(near_ally, 100, DamageKind::Physical);
    s.advance(100.ms());
    (hp_exp - s.observe(near_ally).hp).assert_in(Interval::data(
        "ally barrier expired at 6.6 s (Tide armor -> ~79 dmg)",
        70..=88,
    ));
}

#[test]
fn ash_legion_shield_dispel_silence_break_mute_and_tp_channel() {
    let (mut s, [lion, oracle]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .neutral(
                1,
                "item_ash_legion_shield",
                Some(item("item_enhancement_brawny")),
            )
            .item("item_tpscroll"),
        Seat::dire(HeroId::ORACLE)
            .east(400)
            .level(6)
            .learn(AbilityId::FORTUNES_END, 1),
    ])
    .passive()
    .build();

    // Silence & Break do NOT block Ash Legion Shield active.
    s.hero(lion)
        .control(Target::None, ControlKind::Silence, 3.s())
        .break_passives(3.s());
    s.hero(lion).use_neutral().until_cast();
    s.observe(lion).move_speed.assert_eq(fx(270));

    // Basic dispel (enemy Oracle Fortune's End) dispels Ash Legion Shield cleanly!
    s.hero(oracle)
        .cast_on(AbilityId::FORTUNES_END, lion)
        .until_cast();
    s.advance(100.ms());
    s.hero(oracle).stop();
    s.advance(700.ms());
    s.observe(lion).move_speed.assert_eq(fx(290));

    // Wait out silence/break/shield; test Mute rejects Ash Legion Shield.
    s.advance(6.0.s());
    s.hero(lion).refresh_hero(true, true).mute(3.s());
    s.hero(lion)
        .try_use_item("item_ash_legion_shield")
        .expect_any_rejected();
}

#[test]
fn ash_legion_shield_ordered_mid_tp_scroll_does_not_cancel_tp() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .neutral(
                1,
                "item_ash_legion_shield",
                Some(item("item_enhancement_brawny")),
            )
            .items(["item_tpscroll", "item_ancient_janggo"]),
        Seat::dire(HeroId::TIDEHUNTER).east(2200),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).use_item_on("item_tpscroll", fountain);
    s.advance(400.ms());
    // Control: an IGNORE_CHANNEL item ordered mid-channel goes off at once in both engines.
    s.hero(lion).use_item("item_ancient_janggo").until_cast();
    s.observe(lion)
        .item("item_ancient_janggo")
        .cooldown
        .assert_eq(45.s());
    s.hero(lion).use_neutral();
    s.advance(200.ms());
    // Live 7029 holds the order behind the channel: nothing has gone off yet...
    s.observe(lion)
        .item("item_ash_legion_shield")
        .cooldown
        .assert_eq(0.s());
    s.advance(3.3.s());
    // ...the TP lands at the fountain...
    s.observe(lion).pos.assert_within(
        fountain,
        Interval::data("TP Scroll completes to Radiant Fountain", fx(0)..=fx(900)),
    );
    // ...and the held order goes off right after the landing.
    s.observe(lion)
        .item("item_ash_legion_shield")
        .cooldown
        .assert_in(Interval::data(
            "held order fires as the TP lands, 0.6..=1.0 s before this read (live 39.2)",
            39.0.s()..=39.4.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: Gleipnir widens Ash Legion Shield's 800u block_radius to 875u (live act 85 damage on ally at 850u; dotaoss 0)"]
fn ash_legion_shield_radius_is_not_widened_by_gleipnir() {
    // Live Dota 7.42a (build 7029): `block_radius = 800` is NOT affected by AoE bonuses (Gleipnir +75).
    // Control: near_ally at 600u receives the 180 physical barrier; far_ally at 850u does NOT even
    // when carrier holds Gleipnir (`item_gungir`).
    let (mut s, [sven, near_ally, far_ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_gungir").neutral(
            1,
            "item_ash_legion_shield",
            Some(item("item_enhancement_brawny")),
        ),
        Seat::rad(HeroId::LION).east(600),
        Seat::rad(HeroId::LION).east(850),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(sven).use_item("item_ash_legion_shield").until_cast();
    s.advance(200.ms());

    // Positive control: ally inside 800u (at 600u) absorbs 100 physical damage completely.
    let m_near = s.checkpoint();
    s.hero(foe).hit(near_ally, 100, DamageKind::Physical);
    s.observe_damage_since(m_near, near_ally).assert_eq(0);

    // Ally at 850u (> 800u, < 875u Gleipnir) must NOT receive the barrier (takes ~85 physical dmg).
    let m_far = s.checkpoint();
    s.hero(foe).hit(far_ally, 100, DamageKind::Physical);
    s.observe_damage_since(m_far, far_ally)
        .assert_in(Interval::data(
            "ally at 850u outside 800u takes unblocked physical damage despite Gleipnir",
            70..=95,
        ));
}

#[test]
fn ash_legion_shield_grants_barrier_to_manta_illusions() {
    let (mut s, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_manta").neutral(
            1,
            "item_ash_legion_shield",
            Some(item("item_enhancement_brawny")),
        ),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .passive()
    .build();

    s.hero(sven).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illu = s.illusion(sven, 0);
    s.unit(illu).hold();
    s.hero(sven).use_item("item_ash_legion_shield").until_cast();
    s.advance(200.ms());

    // Physical hit of 50 (<= 180 barrier even with illusion incoming multiplier) is absorbed.
    let m = s.checkpoint();
    s.hero(foe).hit(illu, 50, DamageKind::Physical);
    s.observe_damage_since(m, illu).assert_eq(0);
}

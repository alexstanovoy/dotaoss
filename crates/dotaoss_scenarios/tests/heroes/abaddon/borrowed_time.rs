//! Borrowed Time (R) and cross-mechanic tests for Abaddon: all ranks, talents, Octarine,
//! active cast controls/dispel, passive auto-trigger threshold/lethal/Break/Silence,
//! pre-mitigation heal, priority (Aphotic Shield, Aeon Disk, Culling Blade), anti-heal,
//! IMMEDIATE mid-TP Scroll, backpack swap, and Aegis.

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, ItemId, ItemSlot, TalentSlot,
    Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_offset};

use super::abaddon_passive_vs;

#[test]
fn borrowed_time_ranks_1_to_3_duration_cd_talents_and_octarine() {
    let (mut s, [a, _]) = abaddon_passive_vs(HeroId::PUDGE, 1000, 18, &[]);

    // Ranks 1/2/3: duration 4/5/6s, CD 85/75/65s, 0 mana.
    let ranks: [(u8, u64, u64); 3] = [(1, 4000, 85), (2, 5000, 75), (3, 6000, 65)];
    for (_, dur_ms, cd_secs) in ranks {
        s.hero(a)
            .learn(Ab::BORROWED_TIME, 1)
            .refresh_hero(true, true);
        s.hero(a)
            .cast(Ab::BORROWED_TIME)
            .until_effect(a, Ef::BORROWED_TIME);
        // L18 Abaddon INT = 19 + 17*2 = 53 -> max_mana = 75 + 53*12 = 711 (0 mana cost).
        s.observe(a).mana.assert_eq(711);
        s.observe(a)
            .ability(Ab::BORROWED_TIME)
            .cooldown
            .assert_in(Interval::data(
                "Borrowed Time rank CD",
                (cd_secs * 1000 - 200).ms()..=(cd_secs * 1000).ms(),
            ));
        s.advance((dur_ms - 300).ms());
        s.observe(a).has_effect(Ef::BORROWED_TIME).assert_true();
        s.advance(600.ms());
        s.observe(a).has_effect(Ef::BORROWED_TIME).assert_false();
    }

    // L15L (-10s CD -> 55s) + L20L (+2s duration -> 8s) + Octarine (20% CDR in 7.42a -> 44.0s).
    s.hero(a)
        .level(20)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    s.hero(a)
        .cast(Ab::BORROWED_TIME)
        .until_effect(a, Ef::BORROWED_TIME);
    s.observe(a)
        .ability(Ab::BORROWED_TIME)
        .cooldown
        .assert_in(Interval::data(
            "L15L Borrowed Time R3 CD 55s",
            54.8.s()..=55.s(),
        ));
    s.advance(7.7.s());
    s.observe(a).has_effect(Ef::BORROWED_TIME).assert_true();
    s.advance(600.ms());
    s.observe(a).has_effect(Ef::BORROWED_TIME).assert_false();

    s.hero(a)
        .item(ItemId::OCTARINE_CORE)
        .refresh_hero(true, true)
        .cast(Ab::BORROWED_TIME)
        .until_effect(a, Ef::BORROWED_TIME);
    s.observe(a)
        .ability(Ab::BORROWED_TIME)
        .cooldown
        .assert_in(Interval::data(
            "Octarine 20% CDR on 55s CD = 44.0s",
            43.8.s()..=44.s(),
        ));
}

#[test]
fn borrowed_time_active_cast_controls_strong_dispel_and_undispellable() {
    let (mut s, [a, foe]) = abaddon_passive_vs(HeroId::PUDGE, 800, 18, &[(Ab::BORROWED_TIME, 3)]);

    // 1. Castable while stunned -> strong dispels stun and survives strong buff dispel.
    s.hero(foe).stun(a, 3.s());
    s.observe(a).stunned.assert_true();
    s.hero(a)
        .cast(Ab::BORROWED_TIME)
        .until_effect(a, Ef::BORROWED_TIME);
    s.observe(a).stunned.assert_false();
    s.dispel(a, true, true);
    s.observe(a).has_effect(Ef::BORROWED_TIME).assert_true();
    s.wait_effect_end(a, Ef::BORROWED_TIME);

    // 2. Manual cast STILL works while Broken.
    s.hero(a).refresh_hero(true, true);
    s.apply_silver_edge_break(a);
    s.observe(a).broken.assert_true();
    s.hero(a)
        .cast(Ab::BORROWED_TIME)
        .until_effect(a, Ef::BORROWED_TIME);
    s.observe(a).has_effect(Ef::BORROWED_TIME).assert_true();
    s.wait_effect_end(a, Ef::BORROWED_TIME);
    s.advance(1.s());
    s.observe(a).broken.assert_false();

    // 3. Manual cast BLOCKED while Silenced and while Hexed.
    s.hero(a).refresh_hero(true, true);
    s.hero(foe).control(a, ControlKind::Silence, 1.s());
    s.observe(a).silenced.assert_true();
    s.hero(a).try_cast(Ab::BORROWED_TIME).expect_any_rejected();
    s.advance(200.ms());
    s.observe(a).has_effect(Ef::BORROWED_TIME).assert_false();
    s.observe(a)
        .ability(Ab::BORROWED_TIME)
        .cooldown
        .assert_eq(0.s());
    s.advance(1.s());
    s.observe(a).silenced.assert_false();

    s.hero(foe).control(a, ControlKind::Hex, 1.s());
    s.observe(a).hexed.assert_true();
    s.hero(a).try_cast(Ab::BORROWED_TIME).expect_any_rejected();
    s.advance(200.ms());
    s.observe(a).has_effect(Ef::BORROWED_TIME).assert_false();
    s.observe(a)
        .ability(Ab::BORROWED_TIME)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn borrowed_time_passive_trigger_takes_hit_first_threshold_lethal_break_and_silence() {
    let (mut s, [a, lina]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .learn(Ab::BORROWED_TIME, 3)
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(350)
            .level(18)
            .learn(Ab::LAGUNA_BLADE, 3)
            .passive(),
    ])
    .build();

    // 1. Triggering non-lethal hit (Laguna 690 magical from 500 HP -> 37..38 HP) lands FIRST,
    // then Borrowed Time activates.
    s.hero(a).set_vitals(Some(500), None);
    s.advance(200.ms());
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, a);
    s.advance(1.s());
    s.observe(a).alive.assert_true();
    s.observe(a).has_effect(Ef::BORROWED_TIME).assert_true();
    s.observe(a).hp.assert_in(Interval::data(
        "690 magical damage and setup/cast regen",
        37..=38,
    ));

    // 2. Threshold boundary: hit dropping to 410 HP (>400) does NOT trigger; next 20 Pure (390 < 400) triggers!
    s.wait_effect_end(a, Ef::BORROWED_TIME);
    s.hero(a).refresh_hero(true, true);
    s.set_hp(a, 500);
    s.hero(lina).damage_on(a, 90, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(a).has_effect(Ef::BORROWED_TIME).assert_false();
    s.hero(lina).damage_on(a, 20, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(a).has_effect(Ef::BORROWED_TIME).assert_true();

    // 3. Passive auto-trigger STILL fires while Silenced and strong dispels silence.
    s.wait_effect_end(a, Ef::BORROWED_TIME);
    s.hero(a).refresh_hero(true, true);
    s.set_hp(a, 450);
    s.hero(lina).control(a, ControlKind::Silence, 3.s());
    s.observe(a).silenced.assert_true();
    s.hero(lina).damage_on(a, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(a).has_effect(Ef::BORROWED_TIME).assert_true();
    s.observe(a).silenced.assert_false();

    // 4. Break prevents passive auto-trigger.
    s.wait_effect_end(a, Ef::BORROWED_TIME);
    s.hero(a).refresh_hero(true, true);
    s.set_hp(a, 450);
    s.apply_silver_edge_break(a);
    s.observe(a).broken.assert_true();
    s.hero(lina).damage_on(a, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(a).has_effect(Ef::BORROWED_TIME).assert_false();
    s.advance(4.2.s());
    s.observe(a).broken.assert_false();

    // 5. Single lethal hit from above 400 HP (600 Pure from 450 HP) kills without triggering Borrowed Time.
    s.hero(a).refresh_hero(true, true);
    s.set_hp(a, 450);
    s.hero(lina).damage_on(a, 600, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(a).alive.assert_false();
    s.observe(a)
        .ability(Ab::BORROWED_TIME)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn borrowed_time_pre_mitigation_heal_priority_and_massive_blow() {
    let (mut s, [a, lina, slardar]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .skills(&[(Ab::APHOTIC_SHIELD, 4), (Ab::BORROWED_TIME, 3)])
            .item("item_platemail")
            .item("item_platemail")
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(350)
            .level(18)
            .learn(Ab::LAGUNA_BLADE, 3)
            .passive(),
        Seat::dire(HeroId::SLARDAR)
            .east(150)
            .level(18)
            .learn(Ab::SLITHEREEN_CRUSH, 4)
            .passive(),
    ])
    .build();

    // 1. Pre-mitigation heal for Physical (300 Crush vs ~27 armor) and Magical (690 Laguna),
    // without breaking Aphotic Shield!
    s.hero(a)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    s.hero(a).set_vitals(Some(300), None);
    s.advance(200.ms());
    s.hero(a)
        .cast(Ab::BORROWED_TIME)
        .until_effect(a, Ef::BORROWED_TIME);
    s.advance(200.ms());
    s.hero(slardar).cast(Ab::SLITHEREEN_CRUSH);
    s.advance(600.ms());
    s.observe(a).has_effect(Ef::APHOTIC_SHIELD).assert_true();
    s.observe(a).hp.assert_in(Interval::data(
        "300 initial + 300 pre-mitigation Crush + ~1.1s regen (~8..9)",
        607..=610,
    ));

    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, a);
    s.advance(900.ms());
    s.observe(a).has_effect(Ef::APHOTIC_SHIELD).assert_true();
    s.observe(a).hp.assert_in(Interval::data(
        "+ 690 pre-mitigation Laguna + ~0.9s regen (~7)",
        1303..=1308,
    ));

    // 2. Massive 4000 Pure blow heals cleanly to exact max_hp (1500 at L18).
    s.set_hp(a, 200);
    s.deal_damage(lina, a, 4000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(a).alive.assert_true();
    s.observe(a).hp.assert_eq(1500);
}

/// Live Dota 7029: when Abaddon has Aeon Disk ready below 70% HP and takes an enemy hit during
/// Borrowed Time, Aeon Disk procs (105s CD) while Borrowed Time still heals the hit.
#[test]
fn borrowed_time_enemy_hit_below_70pct_triggers_aeon_disk() {
    let (mut s, [a, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .learn(Ab::BORROWED_TIME, 3)
            .item(ItemId::AEON_DISK)
            .passive(),
        Seat::dire(HeroId::SLARDAR)
            .east(150)
            .level(18)
            .learn(Ab::SLITHEREEN_CRUSH, 4)
            .passive(),
    ])
    .build();
    // Clear Aeon Disk's 6s initial equip cooldown so both engines start at 0s CD.
    s.hero(a).refresh_hero(true, true);
    s.observe(a)
        .item(ItemId::AEON_DISK)
        .cooldown
        .assert_eq(0.s());

    // In-test control passing in both engines: Borrowed Time heals the 300 Crush pre-mitigation.
    s.set_hp(a, 300);
    s.hero(a)
        .cast(Ab::BORROWED_TIME)
        .until_effect(a, Ef::BORROWED_TIME);
    s.hero(foe).cast(Ab::SLITHEREEN_CRUSH);
    s.advance(600.ms());
    s.observe(a).hp.assert_in(Interval::data(
        "300 initial + 300 Crush + ~0.6s regen",
        603..=608,
    ));
    // Live Dota 7029 puts Aeon Disk on 105s CD (~104.7s remaining).
    s.observe(a)
        .item(ItemId::AEON_DISK)
        .cooldown
        .assert_in(Interval::data(
            "Aeon Disk triggered (105s CD)",
            103.s()..=105.s(),
        ));
}

#[test]
fn borrowed_time_culling_blade_kills_through_borrowed_time() {
    let (mut s, [a, axe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .learn(Ab::BORROWED_TIME, 3)
            .passive(),
        Seat::dire(HeroId::AXE)
            .at(arena_offset(140, 0))
            .level(18)
            .learn(Ab::CULLING_BLADE, 3)
            .passive(),
    ])
    .build();

    // In-test control passing in both engines: Borrowed Time heals normal Pure damage.
    s.set_hp(a, 350);
    s.hero(a)
        .cast(Ab::BORROWED_TIME)
        .until_effect(a, Ef::BORROWED_TIME);
    s.hero(axe).damage_on(a, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(a).alive.assert_true();

    // Axe Culling Blade R3 kill threshold = 450 HP; Abaddon at 350 HP under Borrowed Time dies!
    s.set_hp(a, 350);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, a).until_cast();
    s.advance(100.ms());
    s.observe(a).alive.assert_false();
}

#[test]
fn borrowed_time_antiheal_and_manta_illusion_no_auto_trigger() {
    let (mut s, [a, aa]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .learn(Ab::BORROWED_TIME, 3)
            .item(ItemId::MANTA)
            .passive(),
        Seat::dire(HeroId::ANCIENT_APPARITION)
            .east(350)
            .level(18)
            .item("item_skadi")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Cast Borrowed Time first (so Strong Dispel doesn't clear Skadi), then AA lands one attack
    // (cannot use until_hit_on since Borrowed Time turns attack into heal -> 0 damage!).
    // Eye of Skadi (-50% health restoration in 7.42a) cuts 400 Pure heal to 200!
    s.set_hp(a, 500);
    s.hero(a)
        .cast(Ab::BORROWED_TIME)
        .until_effect(a, Ef::BORROWED_TIME);
    s.hero(aa).attack(a);
    s.advance(1.s());
    s.hero(aa).stop();
    let hp0 = s.observe(a).hp;
    s.hero(aa).damage_on(a, 400, DamageKind::Pure);
    s.advance(100.ms());
    (s.observe(a).hp - hp0).assert_in(Interval::data(
        "400 Pure under Skadi -50% restoration = 200 heal + regen",
        199..=204,
    ));

    // Manta cast during Borrowed Time does NOT copy Borrowed Time to illusions,
    // and hitting an illusion below 400 HP does NOT auto-trigger Borrowed Time on it.
    s.hero(a).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    let ill = s.illusion(a, 0);
    s.unit(ill).hold();
    s.observe(ill).has_effect(Ef::BORROWED_TIME).assert_false();
    s.wait_effect_end(a, Ef::BORROWED_TIME);
    s.hero(a).refresh_hero(true, true);
    s.set_hp(ill, 450);
    s.hero(aa).damage_on(ill, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(ill).has_effect(Ef::BORROWED_TIME).assert_false();
}

#[test]
fn borrowed_time_immediate_cast_mid_tp_scroll_and_backpack_and_aegis() {
    let (mut s, [a, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .learn(Ab::BORROWED_TIME, 3)
            .item("item_tpscroll")
            .item(ItemId::OCTARINE_CORE)
            .passive(),
        Seat::dire(HeroId::LINA).east(350).level(18).passive(),
    ])
    .build();

    // 1. IMMEDIATE without IGNORE_CHANNEL mid-TP Scroll: ordering Borrowed Time cancels TP
    // and immediately activates Borrowed Time (both live Dota 7029 and DotaOSS).
    s.hero(a).refresh_hero(true, true);
    let fnt = s.fountain_pos(Team::Radiant);
    s.hero(a).use_item_on("item_tpscroll", fnt);
    s.advance(500.ms());
    s.hero(a).cast(Ab::BORROWED_TIME);
    s.advance(3.2.s());
    s.observe(a).pos.assert_eq(ARENA_WEST);
    // Octarine 20% CDR on 65s CD = 52.0s; after 3.2s elapsed -> 48.8s remaining.
    s.observe(a)
        .ability(Ab::BORROWED_TIME)
        .cooldown
        .assert_in(Interval::data(
            "52s CD - 3.2s elapsed = 48.8s",
            48.6.s()..=49.s(),
        ));

    // 2. Backpack swap: move Octarine Core to backpack (slot 6) -> Borrowed Time uses full 65s CD (not 52s).
    s.wait_effect_end(a, Ef::BORROWED_TIME);
    s.hero(a).at(ARENA_WEST).refresh_hero(true, true).hold();
    s.hero(a)
        .move_item_to(ItemId::OCTARINE_CORE, ItemSlot::of::<6>());
    s.advance(100.ms());
    s.hero(a)
        .cast(Ab::BORROWED_TIME)
        .until_effect(a, Ef::BORROWED_TIME);
    s.observe(a)
        .ability(Ab::BORROWED_TIME)
        .cooldown
        .assert_in(Interval::data(
            "Octarine in backpack -> full 65s CD",
            64.7.s()..=65.s(),
        ));

    // 3. Aegis reincarnation: lethal hit (600 Pure from 450 HP) triggers Aegis without spending Borrowed Time.
    s.wait_effect_end(a, Ef::BORROWED_TIME);
    s.hero(a).item("item_aegis").refresh_hero(true, true);
    s.set_hp(a, 450);
    s.hero(foe).damage_on(a, 600, DamageKind::Pure);
    s.advance(5.5.s());
    s.observe(a).alive.assert_true();
    s.observe(a).item("item_aegis").has.assert_false();
    s.observe(a)
        .ability(Ab::BORROWED_TIME)
        .cooldown
        .assert_eq(0.s());
}

/// Live Dota 7029: Mist Coil's own self-damage (128 Pure at R4) auto-triggers passive Borrowed
/// Time when it drops Abaddon below 400 HP (450 -> 322).
#[test]
fn borrowed_time_auto_triggers_on_mist_coil_self_damage_below_400_hp() {
    let (mut s, [a, foe]) = abaddon_passive_vs(
        HeroId::PUDGE,
        350,
        18,
        &[(Ab::MIST_COIL, 4), (Ab::BORROWED_TIME, 3)],
    );
    s.set_hp(a, 450);
    s.advance(100.ms());
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_cast();
    s.advance(200.ms());
    s.observe(a).has_effect(Ef::BORROWED_TIME).assert_true();
    s.observe(a)
        .ability(Ab::BORROWED_TIME)
        .cooldown
        .assert_in(Interval::data("R3 Borrowed Time 65s CD", 64.s()..=65.s()));
}

#[test]
#[ignore = "pv3 RED: Heartstopper Aura hurts through Borrowed Time"]
fn borrowed_time_heals_from_heartstopper_aura() {
    let (mut s, [abaddon, _]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(20)
            .learn(Ab::BORROWED_TIME, 3),
        Seat::dire(HeroId::NECROPHOS)
            .level(20)
            .east(300)
            .learn(Ab::HEARTSTOPPER_AURA, 4),
    ])
    .passive()
    .build();
    s.set_hp(abaddon, 1000);
    s.hero(abaddon)
        .cast(Ab::BORROWED_TIME)
        .until_effect(abaddon, Ef::BORROWED_TIME);
    let before = s.observe(abaddon).hp;
    s.advance(1.s());
    // His own regeneration alone is worth less than ten a second.
    (s.observe(abaddon).hp - before).assert_gt(30);
}

#[test]
#[ignore = "pv3 RED: a health cost hurts through Borrowed Time"]
fn borrowed_time_heals_by_the_cost_of_soul_ring() {
    let (mut s, [abaddon, _]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(20)
            .learn(Ab::BORROWED_TIME, 3)
            .item("item_soul_ring"),
        Seat::dire(HeroId::SVEN).level(20).east(900),
    ])
    .passive()
    .build();
    s.set_hp(abaddon, 1000);
    s.hero(abaddon)
        .cast(Ab::BORROWED_TIME)
        .until_effect(abaddon, Ef::BORROWED_TIME);
    s.hero(abaddon).use_item("item_soul_ring").until_cast();
    s.advance(100.ms());
    s.observe(abaddon).hp.assert_in(Interval::data(
        "1000 and the 170 of Soul Ring, with a tick or more of regeneration",
        1170..=1175,
    ));
}

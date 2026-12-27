//! Ion Shell (W) tests for Dark Seer: all ranks, 0.2s tick timeline, bearer immune, enemy bearer,
//! two allied Ion Shells stacking, AoE + Gleipnir, L20L DPS, L25R 2 charges + Octarine,
//! Kaya snapshot vs dynamic, dispel allegiance, Linken's, Lotus, BKB, and summon bearer.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::ds_passive_vs;

#[test]
fn ion_shell_ranks_1_to_4_tick_timeline_mana_cd_and_duration() {
    let (mut s, [d, _]) = ds_passive_vs(HeroId::PUDGE, 1000, 7, &[]);
    // L7 Dark Seer INT = 23 + 6*2.7 = 39.2 -> 39 INT -> max_mana = 75 + 39*12 = 543.
    // DPS 30/50/70/90 at 0.2s interval -> 6/10/14/18 per beat on 0% MR creep.
    let ranks: [(u8, i32, i32); 4] = [
        // (rank, beat_dmg, mana)
        (1, 6, 100),
        (2, 10, 110),
        (3, 14, 120),
        (4, 18, 130),
    ];

    for (_, beat_dmg, mana) in ranks {
        s.hero(d).learn(Ab::ION_SHELL, 1).refresh_hero(true, true);
        s.dispel(d, true, true);
        let creep = s.spawn_demo_melee_creep(d, Team::Dire, arena_east(150));
        s.unit(creep).hold();

        let m = s.checkpoint();
        s.hero(d)
            .cast_on(Ab::ION_SHELL, d)
            .until_effect(d, Ef::DARK_SEER_ION_SHELL);
        s.observe(d).mana.assert_in(Interval::data(
            "543 max_mana - Ion Shell mana cost (+ up to 0.3s regen)",
            (543 - mana)..=(543 - mana + 2),
        ));
        s.observe(d)
            .ability(Ab::ION_SHELL)
            .cooldown
            .assert_in(Interval::data("Ion Shell 9s CD", 8.7.s()..=9.s()));
        // Mid-beat timeline: 0.1s (0 ticks), 0.5s (2 ticks), 1.1s (5 ticks).
        s.advance(100.ms());
        s.observe_damage_since(m, creep)
            .by_ability(Ab::ION_SHELL)
            .assert_eq(0);
        s.advance(400.ms());
        s.observe_damage_since(m, creep)
            .by_ability(Ab::ION_SHELL)
            .assert_eq(beat_dmg * 2);
        s.advance(600.ms());
        s.observe_damage_since(m, creep)
            .by_ability(Ab::ION_SHELL)
            .assert_eq(beat_dmg * 5);
        // Bearer takes 0 damage from own Ion Shell.
        s.observe_damage_since(m, d)
            .by_ability(Ab::ION_SHELL)
            .assert_eq(0);
        s.hero(d).destroy(creep);
    }

    // R4 full duration = 26.0s: active at 25.5s, expired at 26.3s.
    s.dispel(d, true, true);
    s.hero(d)
        .refresh_hero(true, true)
        .cast_on(Ab::ION_SHELL, d)
        .until_effect(d, Ef::DARK_SEER_ION_SHELL);
    s.advance(25.5.s());
    s.observe(d)
        .has_effect(Ef::DARK_SEER_ION_SHELL)
        .assert_true();
    s.advance(800.ms());
    s.observe(d)
        .has_effect(Ef::DARK_SEER_ION_SHELL)
        .assert_false();
}

#[test]
fn ion_shell_enemy_bearer_two_shells_stack_and_summon_bearer() {
    let (mut s, [d, ally, foe, bm]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(10)
            .learn(Ab::ION_SHELL, 4)
            .passive(),
        Seat::rad(HeroId::LION).east(120).level(10).passive(),
        Seat::dire(HeroId::PUDGE).east(300).level(10).passive(),
        Seat::rad(HeroId::BEASTMASTER)
            .offset(0, 220)
            .level(7)
            .learn(Ab::SUMMON_RAZORBACK, 1)
            .passive(),
    ])
    .build();

    // 1. Ion Shell cast on enemy Pudge damages adjacent Dire creep (18/beat), NOT Pudge himself.
    let creep = s.spawn_demo_melee_creep(d, Team::Dire, arena_offset(300, 100));
    s.unit(creep).hold();
    let m1 = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::ION_SHELL, foe)
        .until_effect(foe, Ef::DARK_SEER_ION_SHELL);
    s.advance(1.1.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::ION_SHELL)
        .assert_eq(0);
    s.observe_damage_since(m1, creep)
        .by_ability(Ab::ION_SHELL)
        .assert_eq(90);
    s.basic_dispel_debuffs(foe);
    s.observe(foe)
        .has_effect(Ef::DARK_SEER_ION_SHELL)
        .assert_false();
    s.hero(d).destroy(creep);

    // 2. Two Ion Shells on two adjacent allies (Dark Seer + Lion) next to one Dire creep:
    // check whether two Ion Shells stack on live Dota 7029 (10 ticks = 180 dmg in 1.1s vs 90 single)!
    let creep2 = s.spawn_demo_melee_creep(d, Team::Dire, arena_offset(60, -100));
    s.unit(creep2).hold();
    s.hero(d)
        .refresh_hero(true, true)
        .cast_on(Ab::ION_SHELL, d)
        .until_effect(d, Ef::DARK_SEER_ION_SHELL);
    s.hero(d)
        .refresh_hero(true, true)
        .cast_on(Ab::ION_SHELL, ally)
        .until_effect(ally, Ef::DARK_SEER_ION_SHELL);
    let m2 = s.checkpoint();
    s.advance(1.1.s());
    s.observe_damage_since(m2, creep2)
        .by_ability(Ab::ION_SHELL)
        .assert_in(Interval::data(
            "Two Ion Shells stacking: ~10 beats * 18 = 180",
            180..=180,
        ));
    s.hero(d).destroy(creep2);

    // 3. Allied summon (Beastmaster Boar) gets full 26s Ion Shell.
    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    s.unit(boar).hold();
    s.hero(d)
        .refresh_hero(true, true)
        .cast_on(Ab::ION_SHELL, boar)
        .until_effect(boar, Ef::DARK_SEER_ION_SHELL);
    s.advance(25.5.s());
    s.observe(boar)
        .has_effect(Ef::DARK_SEER_ION_SHELL)
        .assert_true();
}

#[test]
fn ion_shell_l20l_dps_l25r_charges_octarine_radius_gleipnir_and_kaya_drop() {
    let (mut s, [d, _]) = ds_passive_vs(HeroId::PUDGE, 1200, 25, &[(Ab::ION_SHELL, 4)]);

    // 1. Bare radius 275u (+24 creep hull = 299u): c_in at (+240, +100 -> 260u) hit, c_out at (+310, -100 -> 326u) missed.
    let c_in = s.spawn_demo_melee_creep(d, Team::Dire, arena_offset(240, 100));
    let c_out = s.spawn_demo_melee_creep(d, Team::Dire, arena_offset(310, -100));
    s.unit(c_in).hold();
    s.unit(c_out).hold();

    // L20L (TalentSlot::of::<4>()): +50 DPS -> 90 + 50 = 140 DPS = 28/beat!
    s.hero(d).talent(TalentSlot::of::<4>());
    let m1 = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::ION_SHELL, d)
        .until_effect(d, Ef::DARK_SEER_ION_SHELL);
    s.advance(1.1.s());
    s.observe_damage_since(m1, c_in)
        .by_ability(Ab::ION_SHELL)
        .assert_eq(140);
    s.observe_damage_since(m1, c_out)
        .by_ability(Ab::ION_SHELL)
        .assert_eq(0);

    // 2. Gleipnir (+75 AoE -> 350u + 24 hull = 374u): c_out at 326u IS now hit; c_far at (+380, +120 -> 398u) missed.
    s.hero(d).destroy(c_in);
    let c_far = s.spawn_demo_melee_creep(d, Team::Dire, arena_offset(380, 120));
    s.unit(c_far).hold();
    s.dispel(d, true, true);
    s.hero(d).item("item_gungir").refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::ION_SHELL, d)
        .until_effect(d, Ef::DARK_SEER_ION_SHELL);
    s.advance(1.1.s());
    s.observe_damage_since(m2, c_out)
        .by_ability(Ab::ION_SHELL)
        .assert_eq(140);
    s.observe_damage_since(m2, c_far)
        .by_ability(Ab::ION_SHELL)
        .assert_eq(0);
    s.hero(d).destroy(c_out);
    s.hero(d).destroy(c_far);

    // 3. L25R (TalentSlot::of::<7>()): 2 charges (9s restore time; with Octarine 20% CDR = 7.2s).
    s.hero(d)
        .talent(TalentSlot::of::<7>())
        .item(ItemId::OCTARINE_CORE);
    s.advance(9.2.s());
    s.observe(d).ability(Ab::ION_SHELL).charges.assert_eq(2);
    s.hero(d).cast_on(Ab::ION_SHELL, d).until_cast();
    s.hero(d).cast_on(Ab::ION_SHELL, d).until_cast();
    s.observe(d).ability(Ab::ION_SHELL).charges.assert_eq(0);
    // 2nd cast has 0.2s cast point; at 6.5s (6.7s elapsed < 7.2s) -> 0; at 7.5s (7.7s > 7.2s) -> 1.
    s.advance(6.5.s());
    s.observe(d).ability(Ab::ION_SHELL).charges.assert_eq(0);
    s.advance(1.0.s());
    s.observe(d).ability(Ab::ION_SHELL).charges.assert_eq(1);

    // 4. Kaya (+6% spell amp -> 28 * 1.06 = 29.68 -> 30/beat * 5 = 150) & dropping Kaya mid-Ion Shell!
    s.dispel(d, true, true);
    let creep_k = s.spawn_demo_melee_creep(d, Team::Dire, arena_east(150));
    s.unit(creep_k).hold();
    s.hero(d).item("item_kaya");
    s.advance(100.ms());
    let mk = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::ION_SHELL, d)
        .until_effect(d, Ef::DARK_SEER_ION_SHELL);
    s.advance(1.1.s());
    s.observe_damage_since(mk, creep_k)
        .by_ability(Ab::ION_SHELL)
        .assert_eq(150);
    // Drop Kaya while Ion Shell is still active -> subsequent ticks immediately drop to 28/beat (140 in 1.0s)!
    s.hero(d).drop_item("item_kaya", ARENA_WEST);
    s.advance(100.ms());
    let md = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(md, creep_k)
        .by_ability(Ab::ION_SHELL)
        .assert_in(Interval::data(
            "Dynamic spell amp after Kaya drop: 5 beats * 28 = 140",
            136..=144,
        ));
}

#[test]
fn ion_shell_dispel_allegiance_linkens_and_lotus() {
    let (mut s, [d, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(25)
            .learn(Ab::ION_SHELL, 4)
            .passive(),
        Seat::rad(HeroId::AXE)
            .east(-180)
            .level(11)
            .item(ItemId::MANTA)
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(250)
            .level(11)
            .item(ItemId::MANTA)
            .item("item_nullifier")
            .passive(),
    ])
    .build();

    // 1. Friendly Ion Shell on ally Axe survives Axe's own Manta basic dispel, removed by enemy Nullifier.
    s.hero(d)
        .cast_on(Ab::ION_SHELL, ally)
        .until_effect(ally, Ef::DARK_SEER_ION_SHELL);
    s.hero(ally).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(ally)
        .has_effect(Ef::DARK_SEER_ION_SHELL)
        .assert_true();
    let a_ill0 = s.illusion(ally, 0);
    let a_ill1 = s.illusion(ally, 1);
    s.hero(ally).destroy(a_ill0);
    s.hero(ally).destroy(a_ill1);
    s.hero(foe).use_item_on("item_nullifier", ally).until_cast();
    s.wait_effect_end(ally, Ef::DARK_SEER_ION_SHELL);
    s.observe(ally)
        .has_effect(Ef::DARK_SEER_ION_SHELL)
        .assert_false();

    // 2. Hostile Ion Shell on enemy Lina IS dispelled by Lina's own Manta!
    s.hero(d)
        .refresh_hero(true, true)
        .cast_on(Ab::ION_SHELL, foe)
        .until_effect(foe, Ef::DARK_SEER_ION_SHELL);
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(foe)
        .has_effect(Ef::DARK_SEER_ION_SHELL)
        .assert_false();
    let f_ill0 = s.illusion(foe, 0);
    let f_ill1 = s.illusion(foe, 1);
    s.hero(foe).destroy(f_ill0);
    s.hero(foe).destroy(f_ill1);

    // 3. Linken's Sphere on enemy Lina blocks Ion Shell and spends 1 of 2 charges (L25R talent).
    s.hero(d).talent(TalentSlot::of::<7>());
    s.advance(9.2.s());
    s.observe(d).ability(Ab::ION_SHELL).charges.assert_eq(2);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(d).cast_on(Ab::ION_SHELL, foe).until_cast();
    s.observe(foe)
        .has_effect(Ef::DARK_SEER_ION_SHELL)
        .assert_false();
    s.observe(d).ability(Ab::ION_SHELL).charges.assert_eq(1);
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's triggered (14s CD)",
            12.5.s()..=14.s(),
        ));

    // 4. Lotus Orb on enemy Lina reflects Ion Shell onto Dark Seer!
    // Manta displaced Lina: put her back so the drop lands on her own spot at once.
    s.hero(foe)
        .at(arena_east(250))
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(250))
        .item(ItemId::LOTUS_ORB);
    s.advance(100.ms());
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(d).cast_on(Ab::ION_SHELL, foe).until_cast();
    s.observe(foe)
        .has_effect(Ef::DARK_SEER_ION_SHELL)
        .assert_true();
    s.observe(d)
        .has_effect(Ef::DARK_SEER_ION_SHELL)
        .assert_true();
}

#[test]
fn ion_shell_bkb_ally_and_bkb_enemy_behavior() {
    let (mut s, [d, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(10)
            .learn(Ab::ION_SHELL, 4)
            .passive(),
        Seat::rad(HeroId::LION)
            .east(-150)
            .level(10)
            .item("item_black_king_bar")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(150)
            .level(10)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // BKB ally CAN be targeted by Ion Shell (SPELL_IMMUNITY_ALLIES_YES).
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.observe(ally).debuff_immune.assert_true();
    s.hero(d)
        .cast_on(Ab::ION_SHELL, ally)
        .until_effect(ally, Ef::DARK_SEER_ION_SHELL);

    // Ion Shell on Dark Seer deals reduced Magical damage to BKB'd enemy Pudge.
    s.hero(d).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    let m = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::ION_SHELL, d)
        .until_effect(d, Ef::DARK_SEER_ION_SHELL);
    s.advance(1.1.s());
    // 5 beats * 18 = 90 raw * 0.4 BKB * ~0.72 Pudge MR = ~25..27 total!
    s.observe_damage_since(m, foe)
        .by_ability(Ab::ION_SHELL)
        .assert_in(Interval::data(
            "5 Ion Shell beats vs BKB L10 Pudge (~5/beat)",
            30..=30,
        ));

    // Casting Ion Shell directly on BKB'd enemy Pudge IS accepted in 7.42a: verify whether the
    // modifier attaches to BKB'd Pudge!
    s.hero(d).refresh_hero(true, true);
    s.hero(d).cast_on(Ab::ION_SHELL, foe).until_cast();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::DARK_SEER_ION_SHELL)
        .assert_true();
}

#[test]
fn ion_shell_l25r_charges_granted_on_learn() {
    let (mut s, [d, _]) = ds_passive_vs(HeroId::PUDGE, 1000, 25, &[(Ab::ION_SHELL, 4)]);
    // In-test control: before learning L25R, Ion Shell is rank 4 and ready.
    s.observe(d).ability(Ab::ION_SHELL).level.assert_eq(4);
    s.observe(d)
        .ability(Ab::ION_SHELL)
        .cooldown
        .assert_eq(0.s());
    // When Ion Shell is off cooldown, learning L25R (+2 charges) immediately grants 2 charges in both engines.
    s.hero(d).talent(TalentSlot::of::<7>());
    s.advance(100.ms());
    s.observe(d).ability(Ab::ION_SHELL).charges.assert_eq(2);
}

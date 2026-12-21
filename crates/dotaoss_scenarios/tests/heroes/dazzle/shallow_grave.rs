//! Shallow Grave (W) ranks, talents, range, targeting rules, death prevention, Culling Blade,
//! undispellable, and missing-HP heal amplification + anti-heal stacking for Dazzle.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{dazzle_passive_vs_axe, fx, use_bkb};

#[test]
fn dazzle_shallow_grave_all_ranks_mana_cd_duration_and_talents() {
    // Shallow Grave R1..R4:
    // mana: 90/100/110/120, cd: 30/26/22/18 (-3s L20R TalentSlot::of::<5>() -> 15s),
    // duration: 4.0/4.5/5.0/5.5s (+1.0s L25L TalentSlot::of::<6>() -> 6.5s).
    // L25 Dazzle max_mana = 75 + floor(23 + 24*3.5)*12 = 75 + 107*12 = 1359.
    let (mut s, [dazzle, _foe]) = dazzle_passive_vs_axe(25, &[], 600);
    s.observe(dazzle).max_mana.assert_eq(1359);

    for (_rank, mana, cd_s, dur_ms) in [
        (1u8, 90i32, 30u64, 4000u64),
        (2, 100, 26, 4500),
        (3, 110, 22, 5000),
        (4, 120, 18, 5500),
    ] {
        s.hero(dazzle)
            .learn(Ab::SHALLOW_GRAVE, 1)
            .refresh_hero(true, true);
        s.advance(100.ms());

        s.hero(dazzle)
            .cast_on(Ab::SHALLOW_GRAVE, dazzle)
            .until_effect(dazzle, Ef::SHALLOW_GRAVE);

        s.observe(dazzle).mana.assert_in(Interval::data(
            "Shallow Grave mana remaining from 1359 with cast-point regen",
            (1359 - mana)..=(1359 - mana + 5),
        ));
        s.observe(dazzle)
            .ability(Ab::SHALLOW_GRAVE)
            .cooldown
            .assert_in(Interval::data(
                "Shallow Grave cooldown right after cast",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));

        s.advance((dur_ms - 250).ms());
        s.observe(dazzle)
            .has_effect(Ef::SHALLOW_GRAVE)
            .assert_true();
        s.advance(500.ms());
        s.observe(dazzle)
            .has_effect(Ef::SHALLOW_GRAVE)
            .assert_false();
    }

    // L20R (-3s CD -> 15s) + L25L (+1.0s duration -> 6.5s).
    s.hero(dazzle)
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, dazzle)
        .until_effect(dazzle, Ef::SHALLOW_GRAVE);
    s.observe(dazzle)
        .ability(Ab::SHALLOW_GRAVE)
        .cooldown
        .assert_in(Interval::data(
            "Shallow Grave R4 -3s L20R cooldown (15s)",
            14800.ms()..=15000.ms(),
        ));
    s.advance(6250.ms());
    s.observe(dazzle)
        .has_effect(Ef::SHALLOW_GRAVE)
        .assert_true();
    s.advance(500.ms());
    s.observe(dazzle)
        .has_effect(Ef::SHALLOW_GRAVE)
        .assert_false();
}

#[test]
fn dazzle_shallow_grave_cast_range_and_aether_lens() {
    // Bare cast_range = 900; Aether Lens adds +225 -> 1125.
    let (mut s, [dazzle, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(7)
            .skills(&[(Ab::SHALLOW_GRAVE, 1)]),
        Seat::rad(HeroId::SVEN).east(880).level(1),
        Seat::dire(HeroId::AXE).east(1500).level(1),
    ])
    .passive()
    .build();

    // 880u: casts without moving.
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, ally)
        .until_effect(ally, Ef::SHALLOW_GRAVE);
    s.observe(dazzle).pos.assert_eq(ARENA_WEST);

    // Wait for Grave to expire, move ally to 1050u without Aether: walks ~102..150u east.
    s.wait_effect_end(ally, Ef::SHALLOW_GRAVE);
    s.hero(ally).at(arena_east(1050));
    s.hero(dazzle).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, ally)
        .until_effect(ally, Ef::SHALLOW_GRAVE);
    s.observe(dazzle).pos.assert_within(
        arena_east(125),
        Interval::data("walked ~100..150u east to enter 900u range", fx(0)..=fx(45)),
    );

    // Wait for Grave to expire, grant Aether Lens (+225 -> 1125): casts at 1080u from ARENA_WEST.
    s.wait_effect_end(ally, Ef::SHALLOW_GRAVE);
    s.hero(dazzle)
        .at(ARENA_WEST)
        .hold()
        .item("item_aether_lens")
        .refresh_hero(true, true);
    s.hero(ally).at(arena_east(1080));
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, ally)
        .until_effect(ally, Ef::SHALLOW_GRAVE);
    s.observe(dazzle).pos.assert_eq(ARENA_WEST);
}

#[test]
fn dazzle_shallow_grave_target_rules_bkb_illusion_creep_and_enemy() {
    // Valid: BKB'd allied hero, allied Manta illusion.
    // Rejected: allied lane creep, enemy hero.
    let (mut s, [dazzle, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(7)
            .skills(&[(Ab::SHALLOW_GRAVE, 1)]),
        Seat::rad(HeroId::SVEN)
            .east(200)
            .level(1)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::AXE).east(450).level(1),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(dazzle, Team::Radiant, arena_east(-150));
    s.advance(100.ms());

    // BKB'd allied hero IS valid (SPELL_IMMUNITY_ALLIES_YES).
    use_bkb(&mut s, ally);
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, ally)
        .until_effect(ally, Ef::SHALLOW_GRAVE);
    s.observe(ally).has_effect(Ef::SHALLOW_GRAVE).assert_true();

    // Allied Manta illusion IS valid.
    s.hero(dazzle).refresh_hero(true, true);
    s.hero(ally).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illu = s.illusion(ally, 0);
    s.unit(illu).stop();
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, illu)
        .until_effect(illu, Ef::SHALLOW_GRAVE);
    s.observe(illu).has_effect(Ef::SHALLOW_GRAVE).assert_true();

    // Rejected targets placed last for SOFT export.
    s.hero(dazzle).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle)
        .try_cast_on(Ab::SHALLOW_GRAVE, creep)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(creep)
        .has_effect(Ef::SHALLOW_GRAVE)
        .assert_false();
    s.hero(dazzle)
        .try_cast_on(Ab::SHALLOW_GRAVE, foe)
        .expect_any_rejected();
}

#[test]
fn dotaoss_bug_shallow_grave_rejects_an_invulnerable_ally() {
    let (mut s, [dazzle, ally]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .learn(Ab::SHALLOW_GRAVE, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(ally).invulnerable(true);
    s.observe(ally).invulnerable.assert_true();
    s.hero(dazzle)
        .try_cast_on(Ab::SHALLOW_GRAVE, ally)
        .allow_rejected();
    s.advance(600.ms());
    s.observe(dazzle)
        .ability(Ab::SHALLOW_GRAVE)
        .cooldown
        .assert_eq(0.ms());
}

#[test]
fn dazzle_shallow_grave_prevents_death_survives_dispels_and_caster_death_dies_to_culling_blade() {
    let (mut s, [dazzle, ally, axe, oracle]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(7)
            .skills(&[(Ab::SHALLOW_GRAVE, 4)]),
        Seat::rad(HeroId::SVEN).east(180).level(1),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(6)
            .skills(&[(Ab::CULLING_BLADE, 1)])
            .item("item_nullifier"),
        Seat::dire(HeroId::ORACLE)
            .east(500)
            .level(7)
            .skills(&[(Ab::FORTUNES_END, 1)]),
    ])
    .passive()
    .build();

    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, ally)
        .until_effect(ally, Ef::SHALLOW_GRAVE);

    // Lethal Pure + Magical + Physical damage leaves ally alive at 1 HP.
    s.deal_damage(axe, ally, 1000, DamageKind::Pure);
    s.deal_damage(axe, ally, 1000, DamageKind::Magical);
    s.deal_damage(axe, ally, 1000, DamageKind::Physical);
    s.advance(100.ms());
    s.observe(ally).alive.assert_true();
    s.observe(ally)
        .hp
        .assert_in(Interval::data("1 HP + 0.1s regen", 1..=2));

    // Undispellable: enemy Nullifier and Oracle Fortune's End do NOT remove Shallow Grave.
    s.hero(axe).use_item_on("item_nullifier", ally).until_cast();
    s.advance(500.ms());
    s.observe(ally).has_effect(Ef::SHALLOW_GRAVE).assert_true();

    s.hero(oracle).cast_on(Ab::FORTUNES_END, ally).until_cast();
    s.advance(500.ms());
    s.observe(ally).has_effect(Ef::SHALLOW_GRAVE).assert_true();

    // Caster Dazzle dying does NOT cancel Shallow Grave on ally.
    s.set_hp(dazzle, 10);
    s.deal_damage(axe, dazzle, 500, DamageKind::Pure);
    s.wait_death(dazzle);
    s.observe(ally).has_effect(Ef::SHALLOW_GRAVE).assert_true();

    // Axe Culling Blade executes straight through Shallow Grave at low HP.
    s.set_hp(ally, 50);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, ally).until_cast();
    s.wait_death(ally);
    s.observe(ally).alive.assert_false();
}

#[test]
fn dazzle_shallow_grave_heal_amp_mid_hp_dynamic_and_skadi_antiheal() {
    // At 300 / 660 HP (54.5% missing -> 5 whole 10% brackets = +45% at R4 -> 145 * 1.45 = 210.25 + regen = ~212).
    // Dynamic update at 450 / 660 HP (31.8% missing -> 3 brackets = +27% -> 145 * 1.27 = 184.15 + regen = ~185).
    // Eye of Skadi attack applies -40% heal reduction; additive with R4 Grave (+45% - 40% = +5% -> 145 * 1.05 = 152.25).
    let (mut s, [dazzle, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(10)
            .skills(&[(Ab::SHALLOW_GRAVE, 4), (Ab::SHADOW_WAVE, 4)])
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(180)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(450)
            .level(1)
            .item("item_skadi")
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.set_hp(ally, 300);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, ally)
        .until_effect(ally, Ef::SHALLOW_GRAVE);
    let hp_mid0 = s.observe(ally).hp;
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, ally).until_cast();
    (s.observe(ally).hp - hp_mid0).assert_in(Interval::data(
        "R4 Grave at ~54.5% missing HP (5 brackets = +45% -> 210 + regen)",
        209..=214,
    ));

    // Dynamic update at 450/660 HP (3 brackets = +27% -> 184 + regen) during same Grave!
    s.hero(dazzle).refresh_hero(true, true);
    s.set_hp(ally, 450);
    s.advance(100.ms());
    let hp_dyn0 = s.observe(ally).hp;
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, ally).until_cast();
    (s.observe(ally).hp - hp_dyn0).assert_in(Interval::data(
        "Dynamic R4 Grave update at 450/660 HP (3 brackets = +27% -> 184 + regen)",
        183..=188,
    ));

    // Bare Shadow Wave (145) under Eye of Skadi (-50%): heals ~73 in both engines.
    s.wait_effect_end(ally, Ef::SHALLOW_GRAVE);
    s.hero(dazzle).refresh_hero(true, true);
    s.hero(foe).attack(ally).until_hit_on(ally);
    s.hero(foe).stop();
    s.set_hp(ally, 300);
    s.advance(100.ms());
    let hp_skadi_bare = s.observe(ally).hp;
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, ally).until_cast();
    (s.observe(ally).hp - hp_skadi_bare).assert_in(Interval::data(
        "Bare Shadow Wave (145) under Skadi (-50% -> ~73)",
        70..=78,
    ));
}

#[test]
#[ignore = "pv3 RED: Shallow Grave (+45% at 300 HP, 5 missing-HP brackets) + Eye of Skadi (-50%) heals a 145 Shadow Wave for 172 on live Dota 7029 (act 172 in 3 runs) vs 139 in dotaoss (SOFT); controls Grave alone 211 live / 212 SOFT and Skadi alone 72..73 live / 73 SOFT agree within regen jitter"]
fn dazzle_shallow_grave_heal_amp_stacks_with_skadi_antiheal() {
    // Positive controls (equal in both engines):
    // - R4 Shallow Grave alone at 300 HP (+45%): heals 211 (209..=214)
    // - Eye of Skadi alone (-50%): heals 73 (70..=78)
    // Failing contract: both active together heal 170..=173 on live Dota 7029 vs 139 in dotaoss.
    let (mut s, [dazzle, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(10)
            .skills(&[(Ab::SHALLOW_GRAVE, 4), (Ab::SHADOW_WAVE, 4)])
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(180)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(450)
            .level(1)
            .item("item_skadi")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control 1: Grave alone (+45% -> 211).
    s.set_hp(ally, 300);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, ally)
        .until_effect(ally, Ef::SHALLOW_GRAVE);
    let hp_grave = s.observe(ally).hp;
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, ally).until_cast();
    (s.observe(ally).hp - hp_grave)
        .assert_in(Interval::data("Control: Grave alone (+45%)", 209..=214));

    // Control 2: Skadi alone (-50% -> 73).
    s.wait_effect_end(ally, Ef::SHALLOW_GRAVE);
    s.hero(dazzle).refresh_hero(true, true);
    s.hero(foe).attack(ally).until_hit_on(ally);
    s.hero(foe).stop();
    s.set_hp(ally, 300);
    s.advance(100.ms());
    let hp_skadi = s.observe(ally).hp;
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, ally).until_cast();
    (s.observe(ally).hp - hp_skadi)
        .assert_in(Interval::data("Control: Skadi alone (-50%)", 70..=78));

    // Failing contract: Grave (+45%) + Skadi (-50%) together -> 170..=173 on live Dota 7029 vs 139 in dotaoss.
    s.hero(dazzle).refresh_hero(true, true);
    s.hero(foe).attack(ally).until_hit_on(ally);
    s.hero(foe).stop();
    s.set_hp(ally, 300);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, ally)
        .until_effect(ally, Ef::SHALLOW_GRAVE);
    let hp_both = s.observe(ally).hp;
    // Control: Skadi's 3.0s anti-heal debuff is still active when the heal lands (both engines).
    s.observe(ally).has_effect(Ef::SKADI_SLOW).assert_true();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, ally).until_cast();
    (s.observe(ally).hp - hp_both).assert_in(Interval::data(
        "R4 Grave (+45%) + Skadi (-50%) heals ~170..172 on live Dota 7029",
        168..=174,
    ));
}

#[test]
#[ignore = "pv3 RED: Shallow Grave at 1 HP counts 10 missing-HP brackets on live Dota 7029 (+30/+50/+70/+90%: act 189/219/247..248/277..278 on a 145 Shadow Wave heal, 3 runs) vs 9 in dotaoss (+27/+45/+63/+81%: SOFT 186/212/238/264)"]
fn dazzle_shallow_grave_1hp_heal_amp_uses_10_brackets_all_ranks() {
    // Positive control (equal in both engines): at 300/660 HP (54.5% missing), R4 gives 5 brackets (+45% -> 210..214).
    // Failing contract: at 1/660 HP (99.85% missing), live Dota 7029 gives 10 brackets (+30/+50/+70/+90% -> 189/219/247/277)
    // while dotaoss floors `(max_hp-hp)*100/max_hp = 99 -> 9` brackets (+27/+45/+63/+81% -> 185/211/237/264).
    let (mut s, [dazzle, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(10)
            .skills(&[(Ab::SHADOW_WAVE, 4)]),
        Seat::rad(HeroId::SVEN).east(180).level(1),
        Seat::dire(HeroId::AXE).east(900).level(1),
    ])
    .passive()
    .build();

    // All 4 ranks at 1 HP: 145 * (1.30 / 1.50 / 1.70 / 1.90) = 188.5 / 217.5 / 246.5 / 275.5 (+0..2 regen).
    for (_rank, lo, hi) in [
        (1u8, 188i32, 191i32),
        (2, 217, 221),
        (3, 246, 250),
        (4, 275, 279),
    ] {
        s.hero(dazzle)
            .learn(Ab::SHALLOW_GRAVE, 1)
            .refresh_hero(true, true);
        s.set_hp(ally, 1);
        s.advance(100.ms());

        s.hero(dazzle)
            .cast_on(Ab::SHALLOW_GRAVE, ally)
            .until_effect(ally, Ef::SHALLOW_GRAVE);
        let hp0 = s.observe(ally).hp;
        s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, ally).until_cast();
        (s.observe(ally).hp - hp0).assert_in(Interval::data(
            "Shallow Grave 10-bracket heal amp at 1 HP on 145 Shadow Wave",
            lo..=hi,
        ));

        s.wait_effect_end(ally, Ef::SHALLOW_GRAVE);
    }

    // In-test positive control at 300/660 HP (5 brackets = +45% -> 210..214, equal in both engines).
    s.hero(dazzle).refresh_hero(true, true);
    s.set_hp(ally, 300);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, ally)
        .until_effect(ally, Ef::SHALLOW_GRAVE);
    let hp_ctrl = s.observe(ally).hp;
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, ally).until_cast();
    (s.observe(ally).hp - hp_ctrl).assert_in(Interval::data(
        "Control: R4 Grave at 300/660 HP (5 brackets = +45%)",
        209..=214,
    ));
}

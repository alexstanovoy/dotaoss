//! Shadow Wave (E) ranks, talents, max targets, overlapping damage, BKB/invis, Gleipnir AoE,
//! Kaya amp, and Aghanim's Scepter enemy cast / CD / instant-attack / Linken's / Lotus scenarios.

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, TalentSlot,
    Team,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{dazzle_passive_vs_axe, dazzle_vs_axe, fx, use_bkb};

#[test]
fn dazzle_shadow_wave_all_ranks_mana_cd_heal_damage_and_l15l_talent() {
    // Shadow Wave R1..R4:
    // mana: 90, cd: 10/9/8/7s, heal/damage: 85/105/125/145 (+45 L15L TalentSlot::of::<2>() -> 190).
    // L15 Dazzle max_mana = 939; Weave = -2.5 armor on L1 Axe (3.0 -> 0.5 armor -> mult 1/1.03 = 0.97087).
    // Exact Physical damage after L15 Weave: 85->83, 105->102, 125->121..122, 145->141, 190->184..185.
    let (mut s, [dazzle, foe]) = dazzle_passive_vs_axe(15, &[], 120);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(dazzle).max_mana.assert_eq(939);

    for (_rank, cd_s, base_amt, exp_dmg) in [
        (1u8, 10u64, 85i32, 83i32),
        (2, 9, 105, 102),
        (3, 8, 125, 122),
        (4, 7, 145, 141),
    ] {
        s.hero(dazzle)
            .learn(Ab::SHADOW_WAVE, 1)
            .refresh_hero(true, true);
        s.set_hp(dazzle, 200);
        s.advance(100.ms());

        let hp0 = s.observe(dazzle).hp;
        let m = s.checkpoint();
        s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();

        s.observe(dazzle).mana.assert_in(Interval::data(
            "Shadow Wave 90 mana remaining from 939 with cast-point regen",
            (939 - 90)..=(939 - 90 + 4),
        ));
        s.observe(dazzle)
            .ability(Ab::SHADOW_WAVE)
            .cooldown
            .assert_in(Interval::data(
                "Shadow Wave rank cooldown",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));
        (s.observe(dazzle).hp - hp0).assert_in(Interval::data(
            "Shadow Wave self heal + cast regen",
            base_amt..=(base_amt + 3),
        ));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::SHADOW_WAVE)
            .assert_in(Interval::data(
                "Shadow Wave Physical damage at 0.5 armor after L15 Weave",
                (exp_dmg - 1)..=(exp_dmg + 1),
            ));

        s.advance(8.8.s());
        s.observe(foe)
            .has_effect(Ef::INNATE_WEAVE_ARMOR)
            .assert_false();
    }

    // L15L TalentSlot::of::<2>(): +45 Shadow Wave heal/damage (145 -> 190).
    s.hero(dazzle)
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true);
    s.set_hp(dazzle, 200);
    s.advance(100.ms());
    let hp0 = s.observe(dazzle).hp;
    let m = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    (s.observe(dazzle).hp - hp0).assert_in(Interval::data("R4 + L15L 190 heal", 190..=193));
    s.observe_damage_since(m, foe)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_in(Interval::data(
            "R4 + L15L 190 Physical damage at 0.5 armor (~185)",
            183..=187,
        ));
}

#[test]
fn dazzle_shadow_wave_cast_range_and_l10l_talent() {
    // Bare cast_range = 800; L10L TalentSlot::of::<0>() adds +100 -> 900.
    let (mut s, [dazzle, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(10)
            .skills(&[(Ab::SHADOW_WAVE, 1)]),
        Seat::rad(HeroId::SVEN).east(860).level(1),
        Seat::dire(HeroId::AXE).east(1500).level(1),
    ])
    .passive()
    .build();

    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, ally).until_cast();
    s.observe(dazzle).pos.assert_within(
        arena_east(60),
        Interval::data("walked ~60u east to enter 800u range", fx(0)..=fx(45)),
    );

    s.hero(dazzle)
        .at(ARENA_WEST)
        .hold()
        .talent(TalentSlot::of::<0>())
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, ally).until_cast();
    s.observe(dazzle).pos.assert_eq(ARENA_WEST);
}

#[test]
fn dazzle_shadow_wave_max_targets_and_overlapping_damage() {
    // R1 max_targets = 3 other allies (+ Dazzle = 4 total).
    // R2 max_targets = 4 other allies (+ Dazzle = 5 total).
    // Space creeps >= 90u from Axe and each other inside ARENA_WEST clear ground, all within 185u of Axe.
    let (mut s, [dazzle, foe]) = dazzle_passive_vs_axe(7, &[(Ab::SHADOW_WAVE, 1)], 110);
    s.hero(foe).item(ItemId::HEART);
    let c1 = s.spawn_demo_melee_creep(dazzle, Team::Radiant, offset(ARENA_WEST, 110, 110));
    let c2 = s.spawn_demo_melee_creep(dazzle, Team::Radiant, offset(ARENA_WEST, 110, -110));
    let c3 = s.spawn_demo_melee_creep(dazzle, Team::Radiant, offset(ARENA_WEST, 220, 70));
    let c4 = s.spawn_demo_melee_creep(dazzle, Team::Radiant, offset(ARENA_WEST, 220, -70));
    for c in [c1, c2, c3, c4] {
        s.set_hp(c, 200);
    }
    s.advance(100.ms());

    let m1 = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, c1).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_in(Interval::data(
            "4 overlapping R1 Shadow Wave hits, spans [live 362, dotaoss 404]: overlap gap pinned by RED dazzle_shadow_wave_four_overlapping_r1_hits_on_one_enemy",
            360..=404,
        ));

    s.advance(8.5.s());
    s.hero(dazzle)
        .learn(Ab::SHADOW_WAVE, 1)
        .refresh_hero(true, true);
    for c in [c1, c2, c3, c4] {
        s.set_hp(c, 200);
    }
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, c1).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_in(Interval::data(
            "5 overlapping R2 Shadow Wave hits, spans [live 580, dotaoss 660]: overlap gap pinned by RED dazzle_shadow_wave_four_overlapping_r1_hits_on_one_enemy",
            578..=660,
        ));
}

#[test]
fn dazzle_shadow_wave_pierces_bkb_hits_invisible_and_amps_with_kaya() {
    let (mut s, [dazzle, foe]) = dazzle_passive_vs_axe(10, &[(Ab::SHADOW_WAVE, 4)], 120);
    s.hero(foe).item(ItemId::HEART).item(ItemId::SHADOW_BLADE);
    s.advance(100.ms());

    use_bkb(&mut s, foe);
    let m_bkb = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_in(Interval::data("R4 Shadow Wave pierces BKB", 118..=138));

    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.advance(8.5.s());
    s.hero(dazzle).item(ItemId::KAYA).refresh_hero(true, true);
    s.hero(foe).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.advance(400.ms());
    s.observe(foe).status(StatusFlags::INVISIBLE).assert_true();

    let m_invis = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_invis, foe)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_in(Interval::data(
            "R4 Shadow Wave + Kaya vs invis Axe",
            140..=152,
        ));
}

#[test]
fn dazzle_shadow_wave_bounce_radius_and_gleipnir_aoe() {
    // bounce_radius = 475 (affected_by_aoe_increase = 1).
    let (mut s, [dazzle, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(7)
            .skills(&[(Ab::SHADOW_WAVE, 4)]),
        Seat::rad(HeroId::SVEN).east(515).level(1),
        Seat::dire(HeroId::AXE).east(1500).level(1),
    ])
    .passive()
    .build();
    s.set_hp(ally, 200);
    s.advance(100.ms());

    let hp0 = s.observe(ally).hp;
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    s.advance(100.ms());
    (s.observe(ally).hp - hp0).assert_in(Interval::data("no bounce heal (regen only)", 0..=2));

    s.hero(dazzle).item("item_gungir").refresh_hero(true, true);
    s.set_hp(ally, 200);
    s.advance(100.ms());
    let hp1 = s.observe(ally).hp;
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    s.advance(100.ms());
    (s.observe(ally).hp - hp1).assert_in(Interval::data("Gleipnir bounce heals 145", 144..=148));
}

#[test]
fn dazzle_shadow_wave_damage_radius_and_gleipnir_aoe() {
    // damage_radius = 185 (affected_by_aoe_increase = 1, Gleipnir +60 -> 245u).
    let (mut s, [dazzle, foe]) = dazzle_passive_vs_axe(7, &[(Ab::SHADOW_WAVE, 4)], 220);

    let m_bare = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_bare, foe)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_eq(0);

    s.hero(dazzle).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m_gleip = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_gleip, foe)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_in(Interval::data(
            "Gleipnir 245u damage_radius hits Axe at 220u",
            132..=138,
        ));
}

#[test]
fn dazzle_shadow_wave_scepter_enemy_cast_bounces_instant_attack_and_drop() {
    // Scepter allows targeting enemy hero directly:
    // - Without Scepter: targeting enemy hero is rejected.
    // - With Scepter: targets enemy hero, heals Dazzle, bounces to nearby enemy Pudge,
    //   and fires instant attack on Axe (refreshing Poison Touch -16% -> -19% = 255.15 MS!).
    // - Dropping Scepter reverts enemy targeting back to rejected!
    let (mut s, [dazzle, foe, foe2]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(10)
            .skills(&[(Ab::POISON_TOUCH, 2), (Ab::SHADOW_WAVE, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(260)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(dazzle)
        .try_cast_on(Ab::SHADOW_WAVE, foe)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(dazzle)
        .ability(Ab::SHADOW_WAVE)
        .cooldown
        .assert_eq(0.ms());

    s.hero(dazzle).item("item_ultimate_scepter");
    s.set_hp(dazzle, 300);
    s.advance(100.ms());

    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 84, 100));
    let d_hp0 = s.observe(dazzle).hp;
    let m = s.checkpoint();

    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, foe).until_cast();
    s.advance(450.ms());

    (s.observe(dazzle).hp - d_hp0).assert_in(Interval::data("Dazzle Scepter wave heal", 144..=150));
    s.observe_damage_since(m, foe)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_in(Interval::data(
            "Shadow Wave hit on Axe, spans [dotaoss 154, live 250/252 + attack roll]: instant-attack attribution gap pinned by RED dazzle_shadow_wave_scepter_instant_attack_damage_counts_as_shadow_wave",
            154..=256,
        ));
    s.observe_damage_since(m, foe2)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_in(Interval::data(
            "Shadow Wave bounce hit on Pudge (live act 160, dotaoss 160)",
            158..=162,
        ));
    // Scepter instant attack refreshed Poison Touch & added -3% slow (-16% -> -19% = 255.15)!
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 81, 100));

    // Drop Scepter adjacent and verify enemy targeting is rejected again (placed last for SOFT).
    s.hero(dazzle)
        .refresh_hero(true, true)
        .drop_item("item_ultimate_scepter", arena_east(-60));
    s.advance(300.ms());
    s.hero(dazzle)
        .try_cast_on(Ab::SHADOW_WAVE, foe)
        .expect_any_rejected();
}

#[test]
#[ignore = "pv3 RED: Scepter Shadow Wave overlapping ally heals from chain + enemy bounces stack on live Dota 7029 (Sven healed 437 = 3x145) vs deduplicated to single heal in dotaoss (147)"]
fn dazzle_shadow_wave_scepter_overlapping_ally_heals_stack() {
    // Positive control (equal in both engines): Dazzle (outside Axe/Pudge 185u AoE) is healed once (145..150).
    // Failing contract: Sven at east(350) is bounced by chain AND within 185u of both Axe (260) and Pudge (450) ->
    // live Dota 7029 heals Sven 3x145 = 435 (+regen = 437), while dotaoss deduplicates healed_allies to 1x145 (147).
    let (mut s, [dazzle, ally, foe, foe2]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(10)
            .skills(&[(Ab::SHADOW_WAVE, 4)])
            .item("item_ultimate_scepter")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(350)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(260)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.set_hp(dazzle, 300);
    s.set_hp(ally, 100);
    s.advance(100.ms());

    let d_hp0 = s.observe(dazzle).hp;
    let a_hp0 = s.observe(ally).hp;
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, foe).until_cast();
    s.advance(400.ms());

    (s.observe(dazzle).hp - d_hp0).assert_in(Interval::data(
        "Control: Dazzle healed once (145)",
        144..=151,
    ));
    (s.observe(ally).hp - a_hp0).assert_in(Interval::data(
        "Sven healed 3x145 (chain + Axe + Pudge enemy bounces)",
        432..=442,
    ));
    let _ = foe2;
}

#[test]
fn dazzle_shadow_wave_scepter_cd_remains_7s() {
    // Verified on live Dota 7029: despite `scepter_cd_increase = 2` in KV, Scepter R4 Shadow Wave CD stays 7.0s.
    let (mut s, [dazzle, foe]) = dazzle_passive_vs_axe(10, &[(Ab::SHADOW_WAVE, 4)], 250);
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    s.observe(dazzle)
        .ability(Ab::SHADOW_WAVE)
        .cooldown
        .assert_in(Interval::data(
            "bare R4 Shadow Wave CD (7.0s)",
            6800.ms()..=7000.ms(),
        ));

    s.hero(dazzle)
        .item("item_ultimate_scepter")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, foe).until_cast();
    s.observe(dazzle)
        .ability(Ab::SHADOW_WAVE)
        .cooldown
        .assert_in(Interval::data(
            "Scepter R4 Shadow Wave CD stays 7.0s on live Dota 7029",
            6800.ms()..=7000.ms(),
        ));
}

#[test]
fn dazzle_shadow_wave_scepter_disarmed_no_instant_attack() {
    let (mut s, [dazzle, foe]) = dazzle_vs_axe(18, &[(Ab::SHADOW_WAVE, 4)], 150);
    s.hero(dazzle)
        .item("item_ultimate_scepter")
        .control(dazzle, ControlKind::Disarm, 4.s());
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, foe).until_cast();
    s.advance(500.ms());
    s.observe(dazzle)
        .status(StatusFlags::DISARMED)
        .assert_true();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_in(Interval::data(
            "Shadow Wave hits while disarmed, spans [live 309, dotaoss 330]: gap pinned by RED dazzle_shadow_wave_scepter_enemy_cast_damage_while_disarmed",
            308..=330,
        ));
    s.observe_damage_since(m, foe).by_attack().assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Scepter Shadow Wave cast on enemy ignores Linken's Sphere in dotaoss (damage=118, Linken's cd=0s) vs live Dota 7029 (damage=0, Linken's procced cd=13.7s)"]
fn dazzle_shadow_wave_scepter_blocked_by_linkens_sphere() {
    let (mut s, [dazzle, foe]) = dazzle_vs_axe(10, &[(Ab::SHADOW_WAVE, 4)], 280);
    s.hero(dazzle).item("item_ultimate_scepter");
    s.hero(foe).item(ItemId::LINKENS_SPHERE).item(ItemId::HEART);
    s.advance(100.ms());

    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.ms());

    let m_link = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, foe).until_cast();
    s.advance(300.ms());
    s.observe_damage_since(m_link, foe)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_eq(0);
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("Linken's procced", 10.s()..=14.s()));
}

#[test]
#[ignore = "pv3 RED: Lotus Orb on Axe reflects Scepter Shadow Wave back onto Dazzle on live Dota 7029 (act: Dazzle takes 161/160 Shadow Wave dmg in 2 runs) while dotaoss never reflects it (SOFT: 0)"]
fn dazzle_shadow_wave_scepter_reflected_by_lotus_orb() {
    // Failing contract: Lotus reflects Scepter Shadow Wave cast on Axe, hitting Dazzle on live Dota 7029.
    // Positive control (same Lotus trigger, Dazzle unit-target spell, checked last): Lotus reflects Poison Touch onto Dazzle.
    let (mut s, [dazzle, foe]) =
        dazzle_vs_axe(10, &[(Ab::POISON_TOUCH, 1), (Ab::SHADOW_WAVE, 4)], 280);
    s.hero(dazzle).item("item_ultimate_scepter");
    s.hero(foe).item(ItemId::LOTUS_ORB).item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let m_lotus = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, foe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_lotus, dazzle)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_in(Interval::data(
            "Lotus-reflected Scepter Shadow Wave on Dazzle (live act 161/160 in 2 runs, +-1 jitter)",
            159..=162,
        ));

    // Control (after the measurement, so no Weave armor shred confounds it): the same still-active
    // Lotus Orb reflects Dazzle's unit-target Poison Touch onto Dazzle in BOTH engines.
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.advance(400.ms());
    s.observe(dazzle).has_effect(Ef::POISON_TOUCH).assert_true();
}

#[test]
#[ignore = "pv3 RED: 4 overlapping R1 Shadow Wave hits (Dazzle + 3 bounced creeps within 185u) deal 362 to Axe on live Dota 7029 (act) vs 404 in dotaoss (SOFT), while a single R1 hit matches (79 in both)"]
fn dazzle_shadow_wave_four_overlapping_r1_hits_on_one_enemy() {
    // Positive control (same ability): a lone self-cast R1 Shadow Wave hits Axe (110u) once, equal in BOTH engines.
    // Failing contract: Dazzle + 3 bounced creeps all within 185u of Axe -> 4 overlapping hits on Axe.
    let (mut s, [dazzle, foe]) = dazzle_passive_vs_axe(7, &[(Ab::SHADOW_WAVE, 1)], 110);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());

    let m0 = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_eq(79);

    // Wait out the Weave armor stack the control applied, then bounce through 3 creeps around Axe.
    s.advance(8.5.s());
    s.observe(foe)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_false();
    let c1 = s.spawn_demo_melee_creep(dazzle, Team::Radiant, offset(ARENA_WEST, 110, 110));
    let c2 = s.spawn_demo_melee_creep(dazzle, Team::Radiant, offset(ARENA_WEST, 110, -110));
    let c3 = s.spawn_demo_melee_creep(dazzle, Team::Radiant, offset(ARENA_WEST, 220, 70));
    for c in [c1, c2, c3] {
        s.set_hp(c, 200);
    }
    s.hero(dazzle).refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, c1).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_in(Interval::data(
            "4 overlapping R1 hits on Axe (live act 362; dotaoss 404)",
            360..=364,
        ));
}

#[test]
#[ignore = "pv3 RED: Scepter Shadow Wave cast directly on Axe (150u, Dazzle disarmed: no instant attack) deals 309 on live Dota 7029 (act, 2 runs) vs 330 in dotaoss (SOFT), while a self-cast R4 hit matches (144 in both)"]
fn dazzle_shadow_wave_scepter_enemy_cast_damage_while_disarmed() {
    // Positive control (same ability, no Scepter enemy cast): self-cast R4 Shadow Wave hits Axe (150u) once, equal in BOTH engines.
    // Failing contract: Scepter cast directly on Axe while Dazzle is Disarmed (no instant attack in either engine).
    let (mut s, [dazzle, foe]) = dazzle_vs_axe(18, &[(Ab::SHADOW_WAVE, 4)], 150);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    let m0 = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_eq(144);

    s.advance(8.5.s());
    s.observe(foe)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_false();
    s.hero(dazzle)
        .item("item_ultimate_scepter")
        .refresh_hero(true, true)
        .control(dazzle, ControlKind::Disarm, 4.s());
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, foe).until_cast();
    s.advance(500.ms());
    s.observe(dazzle)
        .status(StatusFlags::DISARMED)
        .assert_true();
    s.observe_damage_since(m, foe).by_attack().assert_eq(0);
    s.observe_damage_since(m, foe)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_in(Interval::data(
            "Scepter enemy-cast Shadow Wave on Axe while disarmed (live act 309 in 2 runs; dotaoss 330)",
            308..=310,
        ));
}

#[test]
#[ignore = "pv3 RED: the Scepter Shadow Wave instant attack's damage is credited to Shadow Wave on live Dota 7029 (act on Axe: Shadow Wave 254 incl. the attack, plain attack 0) while dotaoss books it as a plain attack (SOFT: Shadow Wave 154, attack 100); the wave + attack total is equal in both (254)"]
fn dazzle_shadow_wave_scepter_instant_attack_damage_counts_as_shadow_wave() {
    // Scepter Shadow Wave cast on Axe at 260u (outside Dazzle's own 185u wave radius: one wave hit) fires an instant attack.
    // Positive controls (same cast, BOTH engines): the instant attack lands - it refreshes R2 Poison Touch and adds the
    // per-attack slow (-16% -> -19% = 255.15 MS) - and wave + attack deal the same total to Axe at -1 armor after Weave:
    // wave 154 + L10 Dazzle 90..=96 attack x 1.0566 = 95..=102 -> 249..=256.
    // Failing contract: live Dota 7029 credits the instant attack's damage to Shadow Wave, not to a plain attack.
    let (mut s, [dazzle, foe]) =
        dazzle_vs_axe(10, &[(Ab::POISON_TOUCH, 2), (Ab::SHADOW_WAVE, 4)], 260);
    s.hero(dazzle).item("item_ultimate_scepter");
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 84, 100));

    let m = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, foe).until_cast();
    s.advance(450.ms());
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 81, 100));
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "Control: wave 154 + instant attack 95..=102 at -1 armor, equal in both engines (live act 254, dotaoss 254)",
        249..=256,
    ));
    s.observe_damage_since(m, foe).by_attack().assert_eq(0);
    s.observe_damage_since(m, foe)
        .by_ability(Ab::SHADOW_WAVE)
        .assert_in(Interval::data(
            "Shadow Wave damage incl. the instant attack: 154 + 95..=102 (live act 254; dotaoss 154 wave only)",
            249..=256,
        ));
}

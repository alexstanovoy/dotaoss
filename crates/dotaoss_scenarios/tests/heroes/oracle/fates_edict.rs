//! Oracle W (`oracle_fates_edict`) tests: rank sweep, Disarm + 100% MR on enemy & ally,
//! modifier parity, BKB ally & enemy, Basic Dispel, Linken's/Lotus, and Status Resistance.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{duel, lina_foe, oracle_base, sven_ally, trio};

#[test]
fn fates_edict_rank_sweep_duration_cooldown_mana_and_range() {
    // Ranks 1..4: duration 3.5/4.0/4.5/5.0s, CD 14/12/10/8s, mana 70, cast range 700, cast point 0.3s.
    let expected: [(u8, u64, u64); 4] = [
        (1, 3_500, 14_000),
        (2, 4_000, 12_000),
        (3, 4_500, 10_000),
        (4, 5_000, 8_000),
    ];
    for (rank, dur_ms, cd_ms) in expected {
        let (mut s, [oracle, foe]) =
            duel(oracle_base(10).learn(Ab::FATES_EDICT, rank), lina_foe(300));
        s.hero(oracle).set_vitals(None, Some(300));
        s.hero(oracle).cast_on(Ab::FATES_EDICT, foe).until_cast();
        s.observe(oracle)
            .mana
            .assert_in(Interval::data("70 mana spent", 229..=233));
        s.observe(oracle)
            .ability(Ab::FATES_EDICT)
            .cooldown
            .assert_in(Interval::data(
                "Fate's Edict rank CD",
                (cd_ms - 150).ms()..=cd_ms.ms(),
            ));
        s.observe(foe).disarmed.assert_true();
        s.advance((dur_ms - 250).ms());
        s.observe(foe).disarmed.assert_true();
        s.advance(450.ms());
        s.observe(foe).disarmed.assert_false();
    }

    // Cast range 700: out of range at 800 while rooted, succeeds at 650.
    let (mut s, [oracle, foe]) = duel(oracle_base(10).learn(Ab::FATES_EDICT, 4), lina_foe(800));
    s.hero(oracle).root_self(2.s());
    s.hero(oracle)
        .try_cast_on(Ab::FATES_EDICT, foe)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(oracle)
        .ability(Ab::FATES_EDICT)
        .cooldown
        .assert_eq(0.s());
    s.hero(oracle).stop();
    s.advance(1700.ms());

    s.hero(foe).at(arena_east(650));
    s.hero(oracle).cast_on(Ab::FATES_EDICT, foe).until_cast();
    s.observe(foe).disarmed.assert_true();
}

#[test]
fn fates_edict_disarms_and_grants_100_mr_to_enemy_and_ally() {
    // Build 7029: Fate's Edict BOTH disarms AND grants 100% magic resistance to both enemies and allies.
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(10).skills(&[(Ab::FATES_EDICT, 4), (Ab::PURIFYING_FLAMES, 4)]),
        sven_ally(250),
        lina_foe(400),
    );

    // Enemy: disarmed + 0 magical damage from Purifying Flames.
    s.hero(oracle).cast_on(Ab::FATES_EDICT, foe).until_cast();
    s.observe(foe)
        .has_effect(Ef::ORACLE_FATES_EDICT)
        .assert_true();
    s.observe(foe).disarmed.assert_true();
    let foe_mark = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, foe)
        .until_cast();
    s.observe_damage_since(foe_mark, foe)
        .by_ability(Ab::PURIFYING_FLAMES)
        .assert_eq(0);

    // Ally: disarmed + 0 magical damage from Purifying Flames (still receives full HoT).
    s.hero(oracle).refresh();
    s.hero(ally).set_vitals(Some(200), None);
    s.hero(oracle).cast_on(Ab::FATES_EDICT, ally).until_cast();
    s.observe(ally).disarmed.assert_true();
    let ally_mark = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, ally)
        .until_cast();
    s.observe_damage_since(ally_mark, ally)
        .by_ability(Ab::PURIFYING_FLAMES)
        .assert_eq(0);
    s.observe(ally)
        .has_effect(Ef::ORACLE_PURIFYING_FLAMES)
        .assert_true();
}

/// Live Dota 7.42a (build 7029): casting Fate's Edict on an ally applies
/// `modifier_oracle_fates_edict` (same modifier name as enemy).
#[test]
fn fates_edict_ally_applies_same_modifier_as_enemy() {
    let (mut s, [oracle, ally, _]) = trio(
        oracle_base(10).learn(Ab::FATES_EDICT, 4),
        sven_ally(250),
        lina_foe(600),
    );
    s.hero(oracle).cast_on(Ab::FATES_EDICT, ally).until_cast();
    s.observe(ally)
        .has_effect(Ef::ORACLE_FATES_EDICT)
        .assert_true();
}

/// Live Dota 7.42a (build 7029): Oracle CAN cast Fate's Edict directly on an already-BKB'd allied
/// hero (casts normally, goes on 8s CD, applies `modifier_oracle_fates_edict` dormantly while BKB
/// is active so the ally is not disarmed and takes normal BKB-reduced magic damage).
#[test]
fn fates_edict_bkb_ally_succeeds() {
    let (mut s, [oracle, ally, _]) = trio(
        oracle_base(10).skills(&[(Ab::FATES_EDICT, 4), (Ab::PURIFYING_FLAMES, 4)]),
        sven_ally(250).item("item_black_king_bar"),
        lina_foe(600),
    );
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.hero(oracle)
        .try_cast_on(Ab::FATES_EDICT, ally)
        .allow_rejected();
    s.advance(500.ms());
    s.observe(oracle)
        .ability(Ab::FATES_EDICT)
        .cooldown
        .assert_in(Interval::data("8 s at rank 4", 7.8.s()..=8.s()));
    s.observe(ally)
        .has_effect(Ef::ORACLE_FATES_EDICT)
        .assert_true();
    // Dormant under BKB: ally is not disarmed and takes BKB-reduced Purifying Flames damage (360*0.73*0.4=105.12).
    s.observe(ally).disarmed.assert_false();
    let ally_mark = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, ally)
        .until_cast();
    s.observe_damage_since(ally_mark, ally)
        .by_ability(Ab::PURIFYING_FLAMES)
        .assert_in(Interval::data(
            "dormant under BKB: 360*0.73*0.40 = 105.12",
            104..=106,
        ));
}

#[test]
fn fates_edict_bkb_enemy_is_dormant() {
    // Build 7029: Already-BKB'd enemy receives modifier_oracle_fates_edict DORMANTLY
    // (not disarmed, takes 40% magic damage instead of 0% from 100% MR).
    let (mut s, [oracle, foe]) = duel(
        oracle_base(10).skills(&[(Ab::FATES_EDICT, 4), (Ab::PURIFYING_FLAMES, 4)]),
        lina_foe(400).item("item_black_king_bar"),
    );

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(oracle).cast_on(Ab::FATES_EDICT, foe).until_cast();
    s.observe(foe)
        .has_effect(Ef::ORACLE_FATES_EDICT)
        .assert_true();
    s.observe(foe).disarmed.assert_false();
    // Dormant under BKB -> enemy still takes 360 * 0.715 * 0.40 = 102.96 magic dmg, NOT 0!
    let foe_mark = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, foe)
        .until_cast();
    s.observe_damage_since(foe_mark, foe)
        .by_ability(Ab::PURIFYING_FLAMES)
        .assert_in(Interval::data("360 * 0.715 * 0.40 = 102.96", 102..=104));
}

#[test]
fn fates_edict_basic_dispel_linkens_and_lotus() {
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(10).skills(&[(Ab::FATES_EDICT, 4), (Ab::FORTUNES_END, 4)]),
        sven_ally(250),
        lina_foe(400)
            .items([ItemId::LINKENS_SPHERE, ItemId::LOTUS_ORB])
            .item("item_nullifier"),
    );

    // Linken's blocks Fate's Edict on cast.
    s.hero(oracle).cast_on(Ab::FATES_EDICT, foe).until_cast();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(14.s());
    s.observe(foe).disarmed.assert_false();

    // Lotus reflects Fate's Edict onto Oracle AND applies it to foe.
    s.hero(oracle).refresh_hero(true, true);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(oracle).cast_on(Ab::FATES_EDICT, foe).until_cast();
    s.observe(foe).disarmed.assert_true();
    s.observe(oracle).disarmed.assert_true();

    // Basic Dispel (Lotus) strips enemy Fate's Edict.
    s.advance(5500.ms());
    s.hero(oracle).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    // Re-pop Linken's or use a fresh target; easier: pop Linken's via Fortune's End or separate server.
    s.hero(oracle).cast_on(Ab::FATES_EDICT, foe).until_cast();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(14.s());
    s.hero(oracle).refresh_hero(true, true);
    s.hero(oracle).cast_on(Ab::FATES_EDICT, foe).until_cast();
    s.observe(foe).disarmed.assert_true();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe).disarmed.assert_false();

    // Basic Dispel (Nullifier) strips allied Fate's Edict.
    s.hero(oracle).refresh_hero(true, true);
    s.hero(oracle).cast_on(Ab::FATES_EDICT, ally).until_cast();
    s.observe(ally).disarmed.assert_true();
    s.hero(foe)
        .use_item_on("item_nullifier", ally)
        .until_effect(ally, Ef::NULLIFIER_MUTE);
    s.advance(100.ms());
    s.observe(ally).disarmed.assert_false();
}

#[test]
fn fates_edict_status_resist_shortens_enemy_duration_not_ally() {
    // Sange & Yasha = 20% status resistance -> L4 5.0s enemy debuff shortens to 4.0s,
    // while L4 5.0s ally buff stays full 5.0s.
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(10).learn(Ab::FATES_EDICT, 4),
        sven_ally(250).item("item_sange_and_yasha"),
        lina_foe(400).item("item_sange_and_yasha"),
    );

    s.hero(oracle).cast_on(Ab::FATES_EDICT, foe).until_cast();
    s.advance(3700.ms());
    s.observe(foe).disarmed.assert_true();
    s.advance(550.ms());
    s.observe(foe).disarmed.assert_false();

    s.hero(oracle).refresh();
    s.hero(oracle).cast_on(Ab::FATES_EDICT, ally).until_cast();
    s.advance(4700.ms());
    s.observe(ally).disarmed.assert_true();
    s.advance(550.ms());
    s.observe(ally).disarmed.assert_false();
}

#[test]
fn fates_edict_negative_controls_recast_refresh_and_creeps() {
    let (mut s, [oracle, foe]) = duel(
        oracle_base(10).learn(Ab::FATES_EDICT, 4),
        lina_foe(300).item("item_orchid"),
    );
    // Insufficient mana (< 70) fails.
    s.hero(oracle).set_vitals(None, Some(40));
    s.hero(oracle)
        .try_cast_on(Ab::FATES_EDICT, foe)
        .expect_any_rejected();
    s.observe(foe).disarmed.assert_false();

    // Silenced fails.
    s.hero(oracle).set_vitals(None, Some(500));
    s.hero(foe).use_item_on("item_orchid", oracle).until_cast();
    s.hero(oracle)
        .try_cast_on(Ab::FATES_EDICT, foe)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(foe).disarmed.assert_false();
    s.basic_dispel_debuffs(oracle);

    // Recasting refreshes full 5.0s duration.
    s.hero(oracle).cast_on(Ab::FATES_EDICT, foe).until_cast();
    s.advance(3.s());
    s.hero(oracle).refresh();
    s.hero(oracle).cast_on(Ab::FATES_EDICT, foe).until_cast();
    s.advance(4500.ms());
    s.observe(foe).disarmed.assert_true();
    s.advance(700.ms());
    s.observe(foe).disarmed.assert_false();

    // Targets creeps.
    s.hero(oracle).refresh();
    let creep = s.spawn_demo_melee_creep(oracle, Team::Dire, arena_east(400));
    s.advance(100.ms());
    s.hero(oracle).cast_on(Ab::FATES_EDICT, creep).until_cast();
    s.observe_unit(creep).disarmed.assert_true();
}

/// On an ally Fate's Edict is a debuff as well: he rids himself of the disarm with a dispel of his own.
#[test]
#[ignore = "pv3 RED: an ally's own dispel leaves Fate's Edict on him"]
fn fates_edict_on_an_ally_is_cleared_by_his_own_manta_style() {
    let (mut s, [oracle, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .level(20)
            .learn(Ab::FATES_EDICT, 4),
        Seat::rad(HeroId::SVEN)
            .east(250)
            .level(20)
            .item("item_manta"),
        Seat::dire(HeroId::LINA).east(1200).level(20),
    ])
    .passive()
    .build();
    s.hero(oracle).cast_on(Ab::FATES_EDICT, ally).until_cast();
    s.advance(100.ms());
    s.observe(ally).disarmed.assert_true();
    s.hero(ally).use_item("item_manta").until_cast();
    s.advance(300.ms());
    s.observe(ally)
        .has_effect(Ef::ORACLE_FATES_EDICT)
        .assert_false();
    s.observe(ally).disarmed.assert_false();
}

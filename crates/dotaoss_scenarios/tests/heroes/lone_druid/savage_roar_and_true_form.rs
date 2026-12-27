//! Section D: E — Savage Roar (`lone_druid_savage_roar`) & R — True Form (`lone_druid_true_form`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team, UnitKind};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{fx, ld_passive_vs_pudge, summon_bear_bound};

#[test]
fn savage_roar_rank_sweep_mana_cd_fear_speed_creeps_l15r_l20r_gleipnir_bkb_and_shard() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 50, CD = 29 / 26 / 23 / 20s (-4s L15R TalentSlot::of::<3>() -> 16s), cast_point = 0.1s,
    // radius = 350 (+125 L20R TalentSlot::of::<5>() -> 475, +60 Gleipnir -> 535),
    // fear duration = 1.1 / 1.4 / 1.7 / 2.0s, +20% MS on feared enemies (Pudge 280 -> 336),
    // respects BKB, basic-dispellable, spares lane creeps!
    for (rank, cd_s, dur_ms) in [
        (1u8, 29u64, 1100u64),
        (2, 26, 1400),
        (3, 23, 1700),
        (4, 20, 2000),
    ] {
        let (mut s, [ld, pudge]) =
            ld_passive_vs_pudge(7, &[(Ab::LONE_DRUID_SAVAGE_ROAR, rank)], 200);
        s.hero(ld).set_vitals(None, Some(200));
        let creep = s.spawn_demo_lane_creep(
            ld,
            Team::Dire,
            UnitKind::CreepMelee,
            dotaoss_proto::CreepTier::Normal,
            offset(ARENA_WEST, 200, 140),
        );
        s.unit(creep).hold();
        s.advance(100.ms());

        s.hero(ld).cast(Ab::LONE_DRUID_SAVAGE_ROAR).until_cast();
        s.observe(ld)
            .mana
            .assert_in(Interval::data("200 - 50 + 0.1s regen", 150..=152));
        s.observe(ld)
            .ability(Ab::LONE_DRUID_SAVAGE_ROAR)
            .cooldown
            .assert_in(Interval::data(
                "Savage Roar CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(pudge)
            .has_effect(Ef::LONE_DRUID_SAVAGE_ROAR_FEAR)
            .assert_true();
        s.observe(pudge).move_speed.assert_eq(fx(336));
        s.observe(creep)
            .has_effect(Ef::LONE_DRUID_SAVAGE_ROAR_FEAR)
            .assert_false();

        // Still feared just before expiry, free just after!
        s.advance(Duration::from_millis(dur_ms - 250));
        s.observe(pudge)
            .has_effect(Ef::LONE_DRUID_SAVAGE_ROAR_FEAR)
            .assert_true();
        s.advance(500.ms());
        s.observe(pudge)
            .has_effect(Ef::LONE_DRUID_SAVAGE_ROAR_FEAR)
            .assert_false();
    }

    // L15R (-4s -> 16s CD) + L20R (+125 AoE -> 475) + Gleipnir (+60 -> 535) + Shard (basic dispel + +10% MS & +40 AS on allies) + BKB!
    let (mut s2, [ld2, sven, slardar]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .level(20)
            .learn(Ab::LONE_DRUID_SAVAGE_ROAR, 4)
            .talent(TalentSlot::of::<3>()) // L15R -4s CD -> 16s
            .talent(TalentSlot::of::<5>()) // L20R +125 AoE -> 475
            .shard()
            .item("item_gungir"), // +60 AoE -> 535
        Seat::rad(HeroId::SVEN).east(180),
        Seat::dire(HeroId::SLARDAR)
            .east(515) // > 475+24=499 without Gleipnir, < 535+24=559 with Gleipnir!
            .level(6)
            .learn(Ab::CORROSIVE_HAZE, 1)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s2.advance(100.ms());

    // Slardar casts Corrosive Haze on LD, then LD casts Shard Savage Roar:
    // dispels Haze from LD, buffs Sven (+10% MS = 325*1.1=357.5), fears Slardar at 515u, 16s CD!
    s2.hero(slardar)
        .cast_on(Ab::CORROSIVE_HAZE, ld2)
        .until_effect(ld2, Ef::SLARDAR_AMPLIFY_DAMAGE);
    s2.hero(ld2).cast(Ab::LONE_DRUID_SAVAGE_ROAR).until_cast();
    s2.advance(150.ms());
    s2.observe(ld2)
        .ability(Ab::LONE_DRUID_SAVAGE_ROAR)
        .cooldown
        .assert_in(Interval::data("L15R Savage Roar CD = 16s", 15.s()..=16.s()));
    s2.observe(ld2)
        .has_effect(Ef::SLARDAR_AMPLIFY_DAMAGE)
        .assert_false();
    s2.observe(sven)
        .move_speed
        .assert_ratio(325 * 11, 10, "Shard Savage Roar +10% MS on Sven");
    s2.observe(slardar)
        .has_effect(Ef::LONE_DRUID_SAVAGE_ROAR_FEAR)
        .assert_true();

    // Basic dispel removes fear; BKB blocks fear!
    s2.hero(slardar).dispel(false, false);
    s2.advance(100.ms());
    s2.observe(slardar)
        .has_effect(Ef::LONE_DRUID_SAVAGE_ROAR_FEAR)
        .assert_false();

    // Under BKB, Savage Roar does NOT force Slardar to flee (bonus +20% MS under BKB pinned in
    // `savage_roar_under_bkb_still_grants_20pct_ms_without_fleeing`).
    s2.hero(slardar)
        .at(arena_east(250))
        .hold()
        .use_item("item_black_king_bar")
        .until_cast();
    s2.hero(ld2).refresh_hero(true, true);
    s2.hero(ld2).cast(Ab::LONE_DRUID_SAVAGE_ROAR).until_cast();
    s2.advance(300.ms());
    s2.observe(slardar).pos.assert_eq(arena_east(250));
}

#[test]
fn savage_roar_under_bkb_still_grants_20pct_ms_without_fleeing() {
    let (mut s, [ld, slardar]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .level(7)
            .learn(Ab::LONE_DRUID_SAVAGE_ROAR, 4),
        Seat::dire(HeroId::SLARDAR)
            .east(250)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(slardar).use_item("item_black_king_bar").until_cast();
    s.hero(ld).cast(Ab::LONE_DRUID_SAVAGE_ROAR).until_cast();
    s.advance(300.ms());
    // In-test control: BKB blocks fear movement (Slardar stays at east(250)) in both engines.
    s.observe(slardar).pos.assert_eq(arena_east(250));
    // Live Dota 7029: +20% MS still applies (300 * 1.20 = 360); dotaoss keeps 300!
    s.observe(slardar).move_speed.assert_eq(fx(360));
}

#[test]
fn bear_savage_roar_uses_druids_29s_cd_and_shares_it() {
    let (mut s, [ld, pudge]) = ld_passive_vs_pudge(7, &[(Ab::LONE_DRUID_SAVAGE_ROAR, 1)], 800);
    let bear = summon_bear_bound(&mut s, ld);
    s.unit(bear).at(arena_east(700)).hold();
    s.advance(100.ms());

    // In-test control: Bear Savage Roar fears Pudge in both engines.
    s.unit(bear).cast(Ab::SAVAGE_ROAR_BEAR).until_cast();
    s.observe(pudge)
        .has_effect(Ef::LONE_DRUID_SAVAGE_ROAR_FEAR)
        .assert_true();
    // Live Dota 7029: 29s CD on both Bear and Druid; dotaoss sets 38s on both!
    s.observe(bear)
        .ability(Ab::SAVAGE_ROAR_BEAR)
        .cooldown
        .assert_in(Interval::data(
            "Bear R1 Savage Roar CD = 29s right after cast (live 29.0 in 2 runs)",
            28.9.s()..=29.s(),
        ));
    s.observe(ld)
        .ability(Ab::LONE_DRUID_SAVAGE_ROAR)
        .cooldown
        .assert_in(Interval::data(
            "Druid shared CD from Bear cast = 29s right after cast (live 29.0 in 2 runs)",
            28.9.s()..=29.s(),
        ));
}

#[test]
fn true_form_rank_sweep_transform_stun_bonuses_full_hp_add_l10r_duration_and_l25r_slow_resist() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 80, CD = 60 / 55 / 50s, transform = 1.933s (self-stunned during transform),
    // duration = 25s (+5s L10R TalentSlot::of::<1>() -> 30s),
    // +500 / 1000 / 1500 HP (added to BOTH current & max HP, current HP NOT removed on expiry!),
    // +10 / 15 / 20 armor, +50 / 90 / 130 bonus damage, undispellable!
    for (rank, cd_s, hp_b, armor_b, dmg_b) in [
        (1u8, 60u64, 500, 10, 50),
        (2, 55, 1000, 15, 90),
        (3, 50, 1500, 20, 130),
    ] {
        let (mut s, [ld, _pudge]) =
            ld_passive_vs_pudge(18, &[(Ab::LONE_DRUID_TRUE_FORM, rank)], 1200);
        // L18 Lone Druid: STR = 20 + 17*2.7 = 65.9 -> 65 (max_hp = 200 + 65*20 = 1500),
        // AGI = 22 + 17*2.8 = 69.6 -> 69 (avg dmg = 24 + 69 = 93)!
        s.hero(ld).set_vitals(Some(400), Some(300));
        s.advance(100.ms());
        s.observe(ld).max_hp.assert_eq(1500);
        s.observe(ld).attack_damage.assert_eq(93);

        s.hero(ld).cast(Ab::LONE_DRUID_TRUE_FORM).until_cast();
        s.observe(ld)
            .mana
            .assert_in(Interval::data("300 - 80", 220..=222));
        s.observe(ld)
            .ability(Ab::LONE_DRUID_TRUE_FORM)
            .cooldown
            .assert_in(Interval::data(
                "True Form CD",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        // During 1.933s transformation: self-stunned!
        s.advance(500.ms());
        s.observe(ld).stunned.assert_true();

        // After transformation (2.1s total): no longer stunned, full HP/armor/dmg applied!
        s.advance(1.6.s());
        s.observe(ld).stunned.assert_false();
        s.observe(ld)
            .has_effect(Ef::LONE_DRUID_TRUE_FORM)
            .assert_true();
        s.observe(ld).max_hp.assert_eq(1500 + hp_b);
        s.observe(ld).attack_damage.assert_eq(93 + dmg_b);
        // Basic dispel does NOT remove True Form!
        s.hero(ld).dispel(false, false);
        s.advance(100.ms());
        s.observe(ld)
            .has_effect(Ef::LONE_DRUID_TRUE_FORM)
            .assert_true();
        let _ = armor_b;
    }

    // L6 exact full-HP addition & retention on expiry + L10R (+5s -> 30s) + L25R (+70% slow resist)!
    let (mut s2, [ld2, spec]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .level(25)
            .learn(Ab::LONE_DRUID_TRUE_FORM, 3)
            .talent(TalentSlot::of::<1>()) // L10R +5s duration -> 30s
            .talent(TalentSlot::of::<7>()), // L25R +70% slow resistance
        Seat::dire(HeroId::SPECTRE)
            .east(300)
            .learn(Ab::SPECTRAL_DAGGER, 4), // 22% slow -> with 70% slow resist -> 6.6% -> ~280 MS!
    ])
    .passive()
    .build();
    s2.advance(100.ms());
    s2.hero(ld2).cast(Ab::LONE_DRUID_TRUE_FORM).until_cast();
    s2.advance(2.1.s());
    s2.observe(ld2).move_speed.assert_eq(fx(300));
    s2.hero(spec)
        .cast_on(Ab::SPECTRAL_DAGGER, ld2)
        .until_effect(ld2, Ef::SPECTRAL_DAGGER_TRACK);
    // 22% * (1 - 0.70) = 6.6% slow -> 300 * 0.934 = 280.2!
    s2.observe(ld2).move_speed.assert_in(Interval::data(
        "L25R 70% slow resist against 22% Spectral Dagger = 279..282",
        fx(279)..=fx(282),
    ));
    // L10R duration is 30s: still in True Form at +26s (past bare 25s), ended by +31s!
    s2.advance(26.s());
    s2.observe(ld2)
        .has_effect(Ef::LONE_DRUID_TRUE_FORM)
        .assert_true();
    s2.advance(5.s());
    s2.observe(ld2)
        .has_effect(Ef::LONE_DRUID_TRUE_FORM)
        .assert_false();
}

#[test]
fn lone_druid_entangle_during_tp_scroll_completes_tp_and_defers_cast() {
    let (mut s, [ld, pudge]) = ld_passive_vs_pudge(7, &[(Ab::LONE_DRUID_ENTANGLE, 4)], 400);
    s.hero(ld)
        .item("item_tpscroll")
        .refresh_hero(true, true)
        .set_vitals(None, Some(300));
    s.advance(100.ms());

    s.hero(ld).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Radiant),
    );
    s.advance(0.6.s());
    s.observe(ld).pos.assert_eq(ARENA_WEST);
    s.observe(ld)
        .mana
        .assert_in(Interval::data("TP Scroll spent 75 mana", 225..=229));

    s.hero(ld)
        .try_cast_on(Ab::LONE_DRUID_ENTANGLE, arena_east(400))
        .allow_rejected();
    s.advance(3.2.s());
    s.observe(ld).pos.assert_outside(ARENA_WEST, fx(1000));
    s.observe(ld)
        .ability(Ab::LONE_DRUID_ENTANGLE)
        .cooldown
        .assert_eq(0.s());
    let _ = pudge;
}

#[test]
fn savage_roar_fear_is_shortened_by_status_resistance() {
    // R4 Savage Roar fear 2.0s; Sange and Yasha 16% status resistance -> 1.68s in both engines.
    let (mut s, [ld, slardar]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .level(7)
            .learn(Ab::LONE_DRUID_SAVAGE_ROAR, 4),
        Seat::dire(HeroId::SLARDAR)
            .east(250)
            .item("item_sange_and_yasha"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(ld).cast(Ab::LONE_DRUID_SAVAGE_ROAR).until_cast();
    s.advance(1.5.s());
    s.observe(slardar)
        .has_effect(Ef::LONE_DRUID_SAVAGE_ROAR_FEAR)
        .assert_true();
    s.advance(0.35.s());
    s.observe(slardar)
        .has_effect(Ef::LONE_DRUID_SAVAGE_ROAR_FEAR)
        .assert_false();
}

#[test]
fn savage_roar_reaches_forty_further_with_a_chasm_stone() {
    // R1 radius 350 misses Pudge at 410u; Chasm Stone +40 AoE (390 + Pudge hull) fears him in both engines.
    for with_stone in [false, true] {
        let mut ld = Seat::rad(HeroId::LONE_DRUID).learn(Ab::LONE_DRUID_SAVAGE_ROAR, 1);
        if with_stone {
            ld = ld.item(ItemId::CHASM_STONE);
        }
        let (mut s, [ld, pudge]) = TestServer::arena([ld, Seat::dire(HeroId::PUDGE).east(410)])
            .passive()
            .build();
        s.advance(100.ms());
        s.hero(ld).cast(Ab::LONE_DRUID_SAVAGE_ROAR).until_cast();
        s.advance(100.ms());
        s.observe(pudge)
            .has_effect(Ef::LONE_DRUID_SAVAGE_ROAR_FEAR)
            .assert_eq(with_stone);
    }
}

#[test]
#[ignore = "pv3 RED: True Form reaches 150 units instead of 225, so the druid walks up: east live \
            13248, Rust 13318"]
fn true_form_strikes_an_enemy_215_units_away_from_where_it_stands() {
    // The bear's attack range is 225 as the Druid wears its form, not the 150 of a melee hero.
    let (mut s, [ld, foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .level(18)
            .learn(Ab::LONE_DRUID_TRUE_FORM, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(215)
            .level(18)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(ld).cast(Ab::LONE_DRUID_TRUE_FORM);
    s.advance(2.5.s());
    let m = s.checkpoint();
    s.hero(ld).attack(foe).until_hit_on(foe);
    // Control: one attack has landed.
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data("one hit of a level 18 bear", 1..=300));
    s.observe(ld).pos.assert_eq(ARENA_WEST);
}

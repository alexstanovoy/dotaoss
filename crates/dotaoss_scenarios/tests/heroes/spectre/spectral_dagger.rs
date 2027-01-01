//! Spectre Spectral Dagger (Q) ranks, talents, haste/slow, BKB, Linken's/Lotus, dispel,
//! and Blink disjoint scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::fx;

#[test]
fn spectre_spectral_dagger_ranks_damage_cd_talents_haste_slow_bkb_linkens_lotus_and_dispel() {
    // Build 7029 Spectral Dagger:
    //   damage = 80 / 120 / 160 / 200 (+80 L15L -> 280) Magical,
    //   bonus_movespeed = ±14 / 16 / 18 / 20% (+12% L20L -> ±32%),
    //   CD = 22 / 20 / 18 / 16s (-3s L10R -> 13s), mana = 100 / 110 / 120 / 130, speed = 800.
    //   Basic dispel removes enemy track; BKB takes reduced magic dmg with dormant track & NO slow;
    //   unit-target pops Linken's on impact & does NOT reflect off Lotus Orb; ground-cast bypasses Linken's.
    let (mut s, [spec, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE).level(20).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(1)
            .items(["item_heart", "item_heart", "item_lotus_orb"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(400, 220)
            .level(1)
            .items([
                "item_black_king_bar",
                "item_sphere",
                "item_heart",
                "item_heart",
            ])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Rank sweep R1..R4: exact damage (58/87/116/146 vs L1 Lion) & CD (22/20/18/16s).
    for (exp_dmg, cd_s) in [(58, 22), (87, 20), (116, 18), (146, 16)] {
        s.hero(spec)
            .learn(Ab::SPECTRAL_DAGGER, 1)
            .refresh_hero(true, true);
        s.hero(foe).dispel(false, false);
        let m = s.checkpoint();
        s.hero(spec)
            .cast_on(Ab::SPECTRAL_DAGGER, foe)
            .until_effect(foe, Ef::SPECTRAL_DAGGER_TRACK);
        s.observe(spec)
            .ability(Ab::SPECTRAL_DAGGER)
            .cooldown
            .assert_in(Interval::data(
                "Spectral Dagger CD",
                ((cd_s - 2) as u64).s()..=(cd_s as u64).s(),
            ));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::SPECTRAL_DAGGER)
            .assert_in(Interval::data(
                "Spectral Dagger Magical dmg vs L1 Lion",
                (exp_dmg - 3)..=(exp_dmg + 3),
            ));
    }

    // Basic dispel removes enemy track debuff; wait 13s for earlier R1..R4 trails (12s) to expire.
    s.hero(foe).dispel(false, false);
    s.observe(foe)
        .has_effect(Ef::SPECTRAL_DAGGER_TRACK)
        .assert_false();
    s.advance(13.s());

    // 2. Learn L10R (-3s CD -> 13s), L15L (+80 dmg -> 280 -> ~204), L20L (+12% MS -> ±32%).
    //    Cast on Lotus'd foe: foe takes ~204 dmg + slowed 32% (290 * 0.68 = 197.2), Spectre gets
    //    +32% haste (295 * 1.32 = 389.4) + phased, and Lotus does NOT reflect onto Spectre!
    s.hero(spec)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    let m_t = s.checkpoint();
    s.hero(spec)
        .cast_on(Ab::SPECTRAL_DAGGER, foe)
        .until_effect(foe, Ef::SPECTRAL_DAGGER_TRACK);
    s.advance(100.ms());
    s.observe(spec)
        .ability(Ab::SPECTRAL_DAGGER)
        .cooldown
        .assert_in(Interval::data(
            "L10R Spectral Dagger 13s CD",
            11.5.s()..=13.0.s(),
        ));
    s.observe_damage_since(m_t, foe)
        .by_ability(Ab::SPECTRAL_DAGGER)
        .assert_in(Interval::data(
            "R4 + L15L 280 Magical dmg vs L1 Lion (~204)",
            198..=210,
        ));
    s.observe_damage_since(m_t, spec)
        .by_ability(Ab::SPECTRAL_DAGGER)
        .assert_eq(0);
    s.observe(spec)
        .has_effect(Ef::SPECTRAL_DAGGER_TRACK)
        .assert_false();
    s.observe(spec).phased.assert_true();
    s.observe(spec).move_speed.assert_in(Interval::data(
        "L20L +32% Spectral Dagger haste (295 * 1.32 = 389.4)",
        fx(388)..=fx(391),
    ));
    s.observe(foe).move_speed.assert_in(Interval::data(
        "L20L -32% Spectral Dagger slow (290 * 0.68 = 197.2)",
        fx(196)..=fx(199),
    ));

    // 3. Unit-target dagger pops Linken's Sphere on impact (0 dmg, no track); ground-cast on BKB'd
    //    bkb_foe bypasses Linken's, deals reduced Magic dmg (~82 = 280 * 0.2912), dormant track, NO slow!
    s.hero(spec).refresh_hero(true, true);
    let m_lk = s.checkpoint();
    s.hero(spec)
        .cast_on(Ab::SPECTRAL_DAGGER, bkb_foe)
        .until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m_lk, bkb_foe)
        .by_ability(Ab::SPECTRAL_DAGGER)
        .assert_eq(0);
    s.observe(bkb_foe)
        .has_effect(Ef::SPECTRAL_DAGGER_TRACK)
        .assert_false();

    s.hero(spec).refresh_hero(true, true);
    s.hero(bkb_foe).refresh_hero(true, true);
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(spec)
        .cast_on(
            Ab::SPECTRAL_DAGGER,
            arena_east(400) + dotaoss_proto::Vec2::from_ints(0, 220),
        )
        .until_effect(bkb_foe, Ef::SPECTRAL_DAGGER_TRACK);
    s.advance(100.ms());
    s.observe_damage_since(m_bkb, bkb_foe)
        .by_ability(Ab::SPECTRAL_DAGGER)
        .assert_in(Interval::data(
            "Ground-cast L15L Dagger reduced Magic through BKB (~82)",
            74..=90,
        ));
    s.observe(bkb_foe).move_speed.assert_eq(fx(290));
}

#[test]
fn spectre_spectral_dagger_haste_is_basic_dispellable_off_path() {
    // Live Dota 7029: Spectral Dagger's haste modifier (`modifier_spectre_spectral_dagger_in_path`)
    // is Basic-dispellable: stepping off the trail during its 4s persistence and Basic-dispelling
    // immediately removes the +20% MS haste (354 -> 295 MS).
    let (mut s, [spec, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE)
            .level(10)
            .learn(Ab::SPECTRAL_DAGGER, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(spec)
        .cast_on(Ab::SPECTRAL_DAGGER, foe)
        .until_effect(foe, Ef::SPECTRAL_DAGGER_TRACK);
    // Move off the trail (west of ARENA_WEST, > 175u away); haste lingers for 4s persistence.
    s.hero(spec).at(arena_east(-350)).stop();
    s.advance(200.ms());
    // Positive control: haste is active off-path before dispel (295 * 1.20 = 354 MS).
    s.observe(spec).move_speed.assert_eq(fx(354));

    // Basic dispel on Spectre removes haste immediately (295 MS on live Dota 7029).
    s.hero(spec).dispel(false, true);
    s.observe(spec).move_speed.assert_eq(fx(295));
}

#[test]
fn spectre_spectral_dagger_unit_target_is_undisjointable_by_blink() {
    // Live Dota 7029: unit-target Spectral Dagger is UNDISJOINTABLE — Blinking away mid-flight
    // does NOT disjoint it; the dagger keeps homing and hits for full damage (~146) + track!
    let (mut s, [spec, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE)
            .level(10)
            .learn(Ab::SPECTRAL_DAGGER, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(600)
            .level(1)
            .items([ItemId::BLINK_DAGGER, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let m_blink = s.checkpoint();
    s.hero(spec).cast_on(Ab::SPECTRAL_DAGGER, foe).until_cast();
    s.advance(200.ms());
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(-350))
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m_blink, foe)
        .by_ability(Ab::SPECTRAL_DAGGER)
        .assert_in(Interval::data(
            "Undisjointable R4 Spectral Dagger hits after Blink (~146)",
            142..=150,
        ));
    s.observe(foe)
        .has_effect(Ef::SPECTRAL_DAGGER_TRACK)
        .assert_true();
    let _ = ARENA_WEST;
}

#[test]
#[ignore = "pv3 RED: a shadow path slows an enemy for 4 s after they leave it (live 232 for 4 s; dotaoss 0.5)"]
fn shadow_path_slows_an_enemy_for_4s_after_they_leave_it() {
    // Live: the slow is laid anew for its `buff_persistence` of 4 s for as long as Lion stands on
    // the path, and runs out where he goes afterwards.
    let (mut s, [spectre, lion]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE)
            .level(18)
            .learn(Ab::SPECTRAL_DAGGER, 4),
        Seat::dire(HeroId::LION).offset(600, 500).level(10),
    ])
    .passive()
    .build();
    s.hero(spectre)
        .cast_on(Ab::SPECTRAL_DAGGER, arena_east(1500))
        .until_cast();
    s.advance(1200.ms());
    s.hero(lion).at(arena_east(600)).stop();
    s.advance(300.ms());
    s.observe(lion).move_speed.assert_eq(fx(232));
    s.hero(lion).at(arena_offset(600, 500)).stop();
    s.advance(3.s());
    s.observe(lion).move_speed.assert_eq(fx(232));
}

#[test]
#[ignore = "pv3 RED: the shadow path behind a marked hero lasts 7 s (live; dotaoss 12)"]
fn shadow_path_behind_a_marked_hero_lasts_7s() {
    // Live: Lion, marked, walks east and is past Lina's spot within 3 s. The path he left there
    // slows her 5 s after the mark and is gone, `hero_path_duration` after he passed, at 11 s.
    let (mut s, [spectre, lion, lina]) = TestServer::arena([
        Seat::rad(HeroId::SPECTRE)
            .level(18)
            .learn(Ab::SPECTRAL_DAGGER, 4),
        Seat::dire(HeroId::LION)
            .east(600)
            .level(10)
            .item("item_heart"),
        Seat::dire(HeroId::LINA).offset(1000, -500).level(10),
    ])
    .passive()
    .build();
    s.hero(spectre)
        .cast_on(Ab::SPECTRAL_DAGGER, lion)
        .until_effect(lion, Ef::SPECTRAL_DAGGER_TRACK);
    s.hero(lion).move_to(arena_east(1600));
    s.advance(5.s());
    s.hero(lina).at(arena_east(1000)).stop();
    s.advance(300.ms());
    s.observe(lina).move_speed.assert_eq(fx(232));
    s.hero(lina).at(arena_offset(1000, -500)).stop();
    s.advance(5500.ms());
    s.hero(lina).at(arena_east(1000)).stop();
    s.advance(300.ms());
    s.observe(lina).move_speed.assert_eq(fx(290));
}

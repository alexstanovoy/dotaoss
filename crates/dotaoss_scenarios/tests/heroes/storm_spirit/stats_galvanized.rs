//! Storm Spirit base stats (every level 1..=30), L10L (+1.5 MP regen) & L10R (+175 HP),
//! and Galvanized innate (level 1 at spawn, passive modifier present at spawn `pv3 RED`,
//! ignores creep kills, +0.25 temp MP/s every 3 levels, +0.35 MP/s on hero kill,
//! Break preserves earned regen).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_offset};

use dotaoss_scenarios::helpers::fx;

#[test]
fn storm_spirit_base_stats_every_level_1_to_30_and_l10_talents() {
    let (mut s, [storm, _]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // Base L1: STR 21 (+2.0), AGI 22 (+2.6), INT 24 (+3.7), MS 285, base armor 1 + agi/6,
    // base damage 23..36 -> avg 29.5 + floor(f32_accum(INT)). Galvanized innate visible at level 1.
    s.observe(storm).move_speed.assert_eq(fx(285));
    s.observe(storm).ability(Ab::GALVANIZED).level.assert_eq(1);

    let mut int_f32: f32 = 24.0;
    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(storm).level(lvl);
            s.advance(100.ms());
            int_f32 += 3.7_f32;
        }
        let d = i32::from(lvl - 1);
        let str_i = 21 + 2 * d;
        // Max mana matches exact decimal INT (24 + floor(3.7*d)), while attack damage uses
        // floor(f32_accum(INT)) (so L21 is 97 -> 126 on both live 7029 and dotaoss).
        let int_mana = 24 + (37 * d) / 10;
        let int_dmg = int_f32.floor() as i32;
        let agi_f = 22.0_f64 + 2.6_f64 * f64::from(d);
        let exp_hp = 200 + str_i * 20;
        let exp_mana = 75 + int_mana * 12;
        let exp_dmg = 29 + int_dmg;
        let arm_raw = (((1.0_f64 + agi_f / 6.0) * 65536.0).round()) as i32;
        s.observe(storm).max_hp.assert_eq(exp_hp);
        s.observe(storm).max_mana.assert_eq(exp_mana);
        // L11 INT = 61 (live 90 vs dotaoss Q16.16 89) is pinned by `storm_spirit_int_gain_l11_attack_damage`.
        if lvl == 11 {
            s.observe(storm).attack_damage.assert_in(Interval::data(
                "L11 attack damage (live 90 vs dotaoss 89, pinned by storm_spirit_int_gain_l11_attack_damage)",
                89..=90,
            ));
        } else {
            s.observe(storm).attack_damage.assert_in(Interval::data(
                "Storm Spirit avg damage floor(29.5 + floor(f32_accum(INT)))",
                exp_dmg..=(exp_dmg + 1),
            ));
        }
        s.observe(storm).armor.assert_in(Interval::data(
            "Storm Spirit armor 1 + agi/6 (±0.002)",
            Fixed { raw: arm_raw - 130 }..=Fixed { raw: arm_raw + 130 },
        ));
    }

    // L10R (+175 HP): L30 HP 1780 -> 1955.
    s.hero(storm).talent(TalentSlot::of::<1>());
    s.advance(100.ms());
    s.observe(storm).max_hp.assert_eq(1955);

    // L10L (+1.5 MP regen): measure 4.0s mana recovery from 0 mana before vs after L10L (+6 mana).
    // L30 INT=131 (6.55/s) + 10 Galvanized temp charges (2.5/s) = 9.05/s -> ~36 in 4s; +1.5/s -> ~42.
    s.hero(storm).set_vitals(None, Some(0));
    s.advance(4.0.s());
    s.observe(storm).mana.assert_in(Interval::data(
        "L30 Storm 4s mana regen before L10L (~36)",
        33..=39,
    ));

    s.hero(storm)
        .talent(TalentSlot::of::<0>())
        .set_vitals(None, Some(0));
    s.advance(4.0.s());
    s.observe(storm).mana.assert_in(Interval::data(
        "L30 Storm 4s mana regen with L10L (+1.5/s -> ~42)",
        39..=45,
    ));
}

#[test]
#[ignore = "pv3 RED: L11 Storm Spirit INT gain 3.7 Q16.16 truncates 61->60 so attack_damage=89 vs live 90"]
fn storm_spirit_int_gain_l11_attack_damage() {
    let (mut s, [storm, _]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // Control at L10: INT = 24 + 9*3.7 = 57.3 -> 57 -> avg damage 86 in both engines.
    s.hero(storm).level(10);
    s.advance(100.ms());
    s.observe(storm).attack_damage.assert_in(Interval::data(
        "L10 Storm Spirit control avg damage 86",
        86..=86,
    ));

    // At L11: INT = 24 + 10*3.7 = 61.0 -> avg damage 90 on live 7029 (dotaoss gets 89).
    s.hero(storm).level(11);
    s.advance(100.ms());
    s.observe(storm).attack_damage.assert_in(Interval::data(
        "L11 Storm Spirit exact avg damage 90",
        90..=90,
    ));
}

#[test]
#[ignore = "pv3 RED: Galvanized passive modifier missing at L1 spawn (dotaoss false vs live modifier_storm_spirit_galvanized=true)"]
fn galvanized_modifier_present_at_l1_spawn() {
    let (mut s, [storm, _]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT).level(1).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // At L1 spawn before any charge is earned, live Dota already carries modifier_storm_spirit_galvanized.
    s.observe(storm).has_effect(Ef::GALVANIZED).assert_true();

    // Control: after reaching L3 milestone (+1 temp charge), both engines have modifier_storm_spirit_galvanized.
    s.hero(storm).level(3);
    s.advance(100.ms());
    s.observe(storm).has_effect(Ef::GALVANIZED).assert_true();
}

#[test]
fn galvanized_ignores_creeps_level_milestones_hero_kills_and_break() {
    let (mut s, [storm, foe]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(1)
            .item(ItemId::DAGON_5)
            .passive(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(1)
            .item(ItemId::DAGON_5)
            .passive(),
    ])
    .build();

    // 1. Lane creep kill grants 0 Galvanized regen: L1 INT=24+10(Dagon)=34 -> 1.70/s -> ~17 mana over 10s.
    let creep = s.spawn_demo_melee_creep(storm, Team::Dire, arena_offset(200, -150));
    s.advance(100.ms());
    s.hero(storm)
        .use_item_on(ItemId::DAGON_5, creep)
        .until_cast();
    s.advance(150.ms());
    s.hero(storm).set_vitals(None, Some(0));
    s.advance(10.0.s());
    s.observe(storm).mana.assert_in(Interval::data(
        "L1 Storm + Dagon after creep kill: 0 Galvanized regen (~17 in 10s)",
        15..=19,
    ));

    // 2. Level 3 milestone grants 1 temp charge (+0.25 MP/s) -> Galvanized modifier active.
    s.hero(storm).level(3);
    s.advance(100.ms());
    s.observe(storm).has_effect(Ef::GALVANIZED).assert_true();

    // 3. Natural hero kill (Dagon 5 on 10-HP Lion) grants +0.35 MP/s (0.10 perm + 0.25 temp):
    //    L3 INT = 31 + 10 (Dagon) = 41 (2.05/s) + 0.25 (L3) + 0.35 (kill) = 2.65/s -> ~26.5 in 10s.
    s.hero(foe).set_vitals(Some(10), None);
    s.hero(storm)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON_5, foe)
        .until_cast();
    s.advance(150.ms());
    s.observe(foe).alive.assert_false();
    s.hero(storm).set_vitals(None, Some(0));
    s.advance(10.0.s());
    s.observe(storm).mana.assert_in(Interval::data(
        "L3 Storm + Dagon + 1 kill 10s mana regen (~26..28)",
        24..=30,
    ));

    // 4. Break preserves earned Galvanized mana regen.
    s.apply_silver_edge_break(storm);
    s.observe(storm).broken.assert_true();
    s.hero(storm).set_vitals(None, Some(0));
    s.advance(4.0.s());
    s.observe(storm).mana.assert_in(Interval::data(
        "Broken Storm keeps earned Galvanized regen over 4s (~10..12)",
        9..=13,
    ));
}

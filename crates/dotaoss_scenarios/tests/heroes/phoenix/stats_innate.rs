//! Phoenix base stats (every level 1..=30), L21 STR gain Q16.16 truncation RED, L15L +25 HP regen,
//! and Dying Light innate (missing-HP burn timeline, full-HP debuff RED, L10L +1% DPS, Break, BKB,
//! Gleipnir radius, and hidden innate wire level 1 at spawn RED).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn phoenix_base_stats_every_level_1_to_30_and_l15l_hp_regen() {
    let (mut s, [phoenix, _]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // Base L1 stats: STR 23 (+3.3), AGI 12 (+1.5), INT 16 (+1.8), MS 280, armor -1 + agi/6,
    // base damage 21..31 -> avg 26 + floor(STR).
    s.observe(phoenix).move_speed.assert_eq(fx(280));

    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(phoenix).level(lvl);
            s.advance(100.ms());
        }
        let d = i32::from(lvl - 1);
        // Exact decimal attributes (matches Dota 7029 base + (lvl-1)*gain).
        let str_i = 23 + (33 * d) / 10;
        let int_i = 16 + (18 * d) / 10;
        let agi_f = 12.0_f64 + 1.5_f64 * f64::from(d);
        let exp_hp = 200 + str_i * 20;
        let exp_mana = 75 + int_i * 12;
        // L11 f32 STR (23 + 10*3.3 = 55.999996 -> floor 55 -> 81) matches both engines;
        // L21 attack_damage (live 115 vs dotaoss 114) is pinned by `phoenix_str_gain_l21_attack_damage`.
        let exp_dmg = if lvl == 11 { 81 } else { 26 + str_i };
        let arm_raw = (((-1.0_f64 + agi_f / 6.0) * 65536.0).round()) as i32;
        s.observe(phoenix).max_hp.assert_eq(exp_hp);
        s.observe(phoenix).max_mana.assert_eq(exp_mana);
        if lvl != 21 {
            s.observe(phoenix).attack_damage.assert_eq(exp_dmg);
        }
        s.observe(phoenix).armor.assert_in(Interval::data(
            "Phoenix armor -1 + agi/6 (±0.002)",
            Fixed { raw: arm_raw - 130 }..=Fixed { raw: arm_raw + 130 },
        ));
    }

    // L15L (+25 HP regen): at L30 (base regen = 2 + 118.7*0.1 = 13.87/s -> +25 = 38.87/s).
    s.hero(phoenix).set_vitals(Some(1000), None);
    s.advance(3.0.s());
    s.observe(phoenix).hp.assert_in(Interval::data(
        "L30 Phoenix base HP regen over 3s (~1042)",
        1036..=1048,
    ));

    s.hero(phoenix)
        .talent(TalentSlot::of::<2>())
        .set_vitals(Some(1000), None);
    s.advance(3.0.s());
    s.observe(phoenix).hp.assert_in(Interval::data(
        "L30 Phoenix + L15L (+25 HP regen) over 3s (~1117)",
        1110..=1124,
    ));
}

#[test]
#[ignore = "pv3 RED: Phoenix L21 STR gain 3.3 Q16.16 truncation gives attack_damage=114 in dotaoss vs live 7029 act=115"]
fn phoenix_str_gain_l21_attack_damage() {
    let (mut s, [phoenix, _]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX).level(20).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // Control at L20: STR = 23 + 19*3.3 = 85.7 -> floor 85 -> avg dmg = 26 + 85 = 111 (matches both).
    s.observe(phoenix).attack_damage.assert_eq(111);

    // L21: STR = 23 + 20*3.3 = 89.0 -> avg dmg = 26 + 89 = 115 on live vs 114 in dotaoss.
    s.hero(phoenix).level(21);
    s.advance(100.ms());
    s.observe(phoenix)
        .attack_damage
        .assert_in(Interval::data("L21 exact STR 89 -> 115 avg dmg", 115..=115));
}

#[test]
fn dying_light_missing_hp_timeline_l10l_break_bkb_and_gleipnir() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX).level(15).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(15)
            .items([ItemId::HEART; 2])
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // L15 Phoenix max_hp=1580. Set HP=580 (~1000 missing HP -> 35 raw DPS -> ~25/s on L15 Pudge).
    let m_base = s.checkpoint();
    s.hero(phoenix).set_vitals(Some(580), None);
    s.advance(1.0.s());
    s.observe(foe)
        .has_effect(Ef::DYING_LIGHT_DEBUFF)
        .assert_true();
    s.observe_damage_since(m_base, foe)
        .by_ability(Ab::DYING_LIGHT)
        .assert_in(Interval::data(
            "Dying Light 4-5 beats of 5 by 1s (live 20: its first beat is one 0.2s beat later)",
            20..=25,
        ));
    s.advance(1.0.s());
    s.observe_damage_since(m_base, foe)
        .by_ability(Ab::DYING_LIGHT)
        .assert_in(Interval::data(
            "Dying Light 9-10 beats by 2s (live 45)",
            45..=50,
        ));
    s.advance(1.0.s());
    s.observe_damage_since(m_base, foe)
        .by_ability(Ab::DYING_LIGHT)
        .assert_in(Interval::data(
            "Dying Light 14-15 beats by 3s (live 70)",
            70..=75,
        ));

    // L10L (+1% missing HP -> 4.5%): ~1000 missing HP -> 45 raw DPS -> 6.37 -> ~64..70 over 2s (10 ticks).
    s.hero(phoenix).talent(TalentSlot::of::<0>());
    s.hero(phoenix).set_vitals(Some(580), None);
    let m_tal = s.checkpoint();
    s.advance(2.0.s());
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::DYING_LIGHT)
        .assert_in(Interval::data(
            "Dying Light L10L 4.5% 2s burn (10 ticks ~64..70)",
            60..=78,
        ));

    // BKB enemy: Dying Light Magical damage reduced by +60% MR (~2.55 -> 3/tick -> ~26..33 over 2s).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(phoenix).set_vitals(Some(580), None);
    let m_bkb = s.checkpoint();
    s.advance(2.0.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::DYING_LIGHT)
        .assert_in(Interval::data(
            "Dying Light L10L vs BKB 2s (~26..33)",
            22..=36,
        ));
    s.wait_status_end(foe, dotaoss_proto::StatusFlags::DEBUFF_IMMUNE);

    // Break suppresses Dying Light completely (debuff expires, 0 damage).
    s.apply_silver_edge_break(phoenix);
    s.observe(phoenix).broken.assert_true();
    // The last debuff refresh can linger up to ~0.5s on live 7029.
    s.advance(700.ms());
    s.observe(foe)
        .has_effect(Ef::DYING_LIGHT_DEBUFF)
        .assert_false();
    s.hero(phoenix).set_vitals(Some(580), None);
    let m_brk = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m_brk, foe)
        .by_ability(Ab::DYING_LIGHT)
        .assert_eq(0);
    s.wait_status_end(phoenix, dotaoss_proto::StatusFlags::BROKEN);

    // Radius boundary: 440u is outside bare 400u radius -> 0 debuff; Gleipnir (+75 -> 475u) reaches 440u!
    s.hero(foe).at(arena_east(440)).hold();
    s.advance(700.ms());
    s.observe(foe)
        .has_effect(Ef::DYING_LIGHT_DEBUFF)
        .assert_false();

    s.hero(phoenix).item("item_gungir");
    s.hero(phoenix).set_vitals(Some(580), None);
    s.advance(700.ms());
    s.observe(foe)
        .has_effect(Ef::DYING_LIGHT_DEBUFF)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Dying Light applies modifier_phoenix_dying_light_debuff at 100% HP in dotaoss (true) vs live 7029 (false)"]
fn dying_light_no_debuff_at_full_hp() {
    let (mut s, [phoenix, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX).level(15).passive(),
        Seat::dire(HeroId::PUDGE).east(300).level(15).passive(),
    ])
    .build();

    // At 100% HP (0 missing HP), live Dota 7029 does NOT apply modifier_phoenix_dying_light_debuff.
    s.advance(500.ms());
    s.observe(foe)
        .has_effect(Ef::DYING_LIGHT_DEBUFF)
        .assert_false();

    // Control: once Phoenix is missing HP (580/1580), both engines apply modifier_phoenix_dying_light_debuff.
    s.hero(phoenix).set_vitals(Some(580), None);
    s.advance(500.ms());
    s.observe(foe)
        .has_effect(Ef::DYING_LIGHT_DEBUFF)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: hidden innate phoenix_dying_light reports wire ability_level=0 in dotaoss vs live 7029 ability_level=1"]
fn phoenix_dying_light_innate_level_1_at_spawn() {
    let (s, [phoenix, _]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    s.observe(phoenix).max_hp.assert_eq(660);
    s.observe(phoenix)
        .ability(Ab::DYING_LIGHT)
        .level
        .assert_eq(1);
}

//! Shadow Fiend base stats (every level 1..=30), AGI gain Q16.16 truncation RED, and Necromastery innate:
//! - L1..=30 HP/mana/armor/attack_damage (STR 19+2.7, AGI 25+3.6, INT 16+2.2, MS 305),
//! - Necromastery active at L1, natural creep (+1) & hero (+4) kills, level scaling (1 + 0.8/6 lvls),
//!   cap 20 & L20R (+5 -> 25), Break keeps existing dmg & blocks new souls, death loses 30% rounded down,
//!   Manta illusion excludes Necromastery bonus damage, and hidden innate wire level 1 at spawn RED.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn shadow_fiend_base_stats_every_level_1_to_30() {
    let (mut s, [sf, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // Base L1: STR 19 (+2.7), AGI 25 (+3.6), INT 16 (+2.2), MS 305, base armor 0 + agi/6,
    // base damage 16..22 -> avg 19 + floor(f32_agi).
    s.observe(sf).move_speed.assert_eq(fx(305));

    let mut agi_f32 = 25.0_f32;
    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(sf).level(lvl);
            s.advance(100.ms());
            agi_f32 += 3.6_f32;
        }
        let d = i32::from(lvl - 1);
        let str_i = 19 + (27 * d) / 10;
        let int_i = 16 + (22 * d) / 10;
        let agi_f = 25.0_f64 + 3.6_f64 * f64::from(d);
        let exp_hp = 200 + str_i * 20;
        let exp_mana = 75 + int_i * 12;
        // Both live 7029 (f32 accumulation) and dotaoss (Q16.16) floor 25+5*3.6 = 42.99999 -> 42 at L6/11/16/21/26!
        let exp_dmg = 19 + agi_f32.floor() as i32;
        let arm_raw = (((agi_f / 6.0) * 65536.0).round()) as i32;
        s.observe(sf).max_hp.assert_eq(exp_hp);
        s.observe(sf).max_mana.assert_eq(exp_mana);
        s.observe(sf)
            .attack_damage
            .assert_in(Interval::data("SF exact avg damage", exp_dmg..=exp_dmg));
        s.observe(sf).armor.assert_in(Interval::data(
            "SF armor agi/6 (±0.002)",
            Fixed { raw: arm_raw - 130 }..=Fixed { raw: arm_raw + 130 },
        ));
    }
}

#[test]
fn necromastery_natural_kills_scaling_cap_l20r_and_break() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(1)
            .item(ItemId::DAGON_5)
            .passive(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(1)
            .learn(Ab::FINGER_OF_DEATH, 1)
            .passive(),
    ])
    .build();

    // L1 SF + Dagon 5 (+10 all stats -> +10 AGI): base avg dmg = 19 + 25 + 10 = 54 (0 souls).
    s.observe(sf).attack_damage.assert_eq(54);

    // 1. Natural creep kill (Dagon 5) grants +1 soul -> +1 dmg (55) and permanent SOULS effect.
    let c1 = s.spawn_demo_melee_creep(sf, Team::Dire, arena_east(250));
    s.advance(100.ms());
    s.hero(sf).use_item_on(ItemId::DAGON_5, c1).until_cast();
    s.advance(150.ms());
    s.observe(sf).has_effect(Ef::SOULS).assert_true();
    s.observe(sf).attack_damage.assert_eq(55);

    // 2. Natural hero kill (Dagon 5 on 10-HP Lion) grants +4 souls -> 5 souls -> +5 dmg (59).
    s.hero(foe).set_vitals(Some(10), None);
    s.hero(sf)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON_5, foe)
        .until_cast();
    s.advance(150.ms());
    s.observe(foe).alive.assert_false();
    s.observe(sf).attack_damage.assert_eq(59);

    // 3. Level scaling (+10 AGI from Dagon 5):
    //    L12 (AGI=64+10=74 -> base 93, 5*2.6=+13 -> 106),
    //    L18 (AGI=86+10=96 -> base 115, 5*3.4=+17 -> 132),
    //    L30 (AGI=129+10=139 -> base 158, 5*5.0=+25 -> 183).
    s.hero(sf).level(12);
    s.advance(100.ms());
    s.observe(sf).attack_damage.assert_eq(106);
    s.hero(sf).level(18);
    s.advance(100.ms());
    s.observe(sf).attack_damage.assert_eq(132);
    s.hero(sf).level(30);
    s.advance(100.ms());
    s.observe(sf).attack_damage.assert_eq(183);

    // 4. Break keeps existing soul damage (+25 -> 183), yet blocks gathering new souls from kills!
    s.apply_silver_edge_break(sf);
    s.observe(sf).broken.assert_true();
    s.observe(sf).attack_damage.assert_eq(183);
    let c_brk = s.spawn_demo_melee_creep(sf, Team::Dire, arena_east(250));
    s.advance(100.ms());
    s.hero(sf)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON_5, c_brk)
        .until_cast();
    s.advance(150.ms());
    s.observe(sf).attack_damage.assert_eq(183);
    s.wait_status_end(sf, dotaoss_proto::StatusFlags::BROKEN);

    // 5. Gather 16 more creeps (5 + 16 = 21 -> capped at 20 souls -> 158 + 100 = 258),
    //    then L20R (+5 max souls -> 25 -> 1 more creep -> 21 souls -> 158 + 105 = 263).
    for _ in 0..16 {
        let c = s.spawn_demo_melee_creep(sf, Team::Dire, arena_east(250));
        s.advance(100.ms());
        s.hero(sf)
            .refresh_hero(true, true)
            .use_item_on(ItemId::DAGON_5, c)
            .until_cast();
        s.advance(100.ms());
    }
    s.observe(sf).attack_damage.assert_eq(258);

    s.hero(sf).talent(TalentSlot::of::<5>());
    let c_over = s.spawn_demo_melee_creep(sf, Team::Dire, arena_east(250));
    s.advance(100.ms());
    s.hero(sf)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON_5, c_over)
        .until_cast();
    s.advance(100.ms());
    s.observe(sf).attack_damage.assert_eq(263);
}

#[test]
fn necromastery_manta_illusion_does_not_deal_soul_bonus_damage() {
    let (mut s, [sf, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(30)
            .item(ItemId::DAGON_5)
            .item(ItemId::MANTA)
            .passive(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(900)
            .level(1)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();

    // Gather 4 souls by killing 4 creeps naturally (+20 green bonus damage at L30).
    for _ in 0..4 {
        let c = s.spawn_demo_melee_creep(sf, Team::Dire, arena_east(250));
        s.advance(100.ms());
        s.hero(sf)
            .refresh_hero(true, true)
            .use_item_on(ItemId::DAGON_5, c)
            .until_cast();
        s.advance(150.ms());
    }
    // L30 SF + Dagon 5 (+10 AGI) + Manta (+26 AGI): AGI = 129+36 = 165 -> white avg 184 + 20 souls = 204.
    s.observe(sf).attack_damage.assert_eq(204);
    s.hero(sf)
        .refresh_hero(true, true)
        .use_item(ItemId::MANTA)
        .until_cast();
    s.advance(200.ms());
    let illu0 = s.illusion(sf, 0);
    let illu1 = s.illusion(sf, 1);
    s.unit(illu0).at(arena_east(90)).hold();
    s.unit(illu1).at(arena_east(-400)).hold();
    s.hero(foe).at(arena_east(320)).hold();

    // Ranged Manta illusion deals 25% of WHITE base damage (184 * 0.25 * 0.862 vs L1 CM = ~40;
    // excludes Necromastery green bonus damage).
    let m = s.checkpoint();
    s.unit(illu0).attack(foe).until_hit_on(foe);
    s.unit(illu0).stop();
    s.observe_damage_since(m, foe)
        .total()
        .assert_in(Interval::data(
            "SF Manta illusion ranged hit (~40)",
            35..=45,
        ));
}

#[test]
#[ignore = "pv3 RED: hidden innate nevermore_necromastery reports wire ability_level=0 in dotaoss vs live 7029 ability_level=1"]
fn shadow_fiend_necromastery_innate_level_1_at_spawn() {
    let (s, [sf, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    s.observe(sf).attack_damage.assert_eq(44);
    s.observe(sf).ability(Ab::NECROMASTERY).level.assert_eq(1);
}

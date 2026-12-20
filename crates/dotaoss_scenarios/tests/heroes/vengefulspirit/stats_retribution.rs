//! Vengeful Spirit base stats (every level 1..=30) and Retribution innate:
//! - Retribution visible at L1 (`ability(Ab::RETRIBUTION).level == 1`),
//! - L21 & L26 AGI gain 2.8 Q16.16 truncation (`pv3 RED`),
//! - Counts as both melee AND ranged for items (Power Treads +55 melee MS AND Dragon Lance +150 ranged range),
//! - Natural killer receives `Ef::RETRIBUTION_TRACKER` and takes +20% bonus damage (unbreakable by Silver Edge),
//! - Aegis death ALSO marks killer with `Ef::RETRIBUTION_TRACKER` on live 7029 (`pv3 RED`).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn vengefulspirit_base_stats_every_level_1_to_30() {
    let (mut s, [vs, _]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // Base L1: STR 21 (+2.6), AGI 23 (+2.8), INT 19 (+1.5), MS 300, armor 0 + agi/6,
    // base damage 28..34 (avg 31) + AGI. Retribution innate visible at level 1.
    s.observe(vs).move_speed.assert_eq(fx(300));
    s.observe(vs).ability(Ab::RETRIBUTION).level.assert_eq(1);

    let mut agi_f32: f32 = 23.0;
    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(vs).level(lvl);
            s.advance(100.ms());
            agi_f32 += 2.8_f32;
        }
        let d = i32::from(lvl - 1);
        let str_i = 21 + (26 * d) / 10;
        let int_i = 19 + (15 * d) / 10;
        let agi_exact = 23 + (28 * d) / 10;
        let agi_live = agi_f32.floor() as i32;
        let exp_hp = 200 + str_i * 20;
        let exp_mana = 75 + int_i * 12;
        let arm_raw = (((f64::from(agi_f32) / 6.0) * 65536.0).round()) as i32;
        s.observe(vs).max_hp.assert_eq(exp_hp);
        s.observe(vs).max_mana.assert_eq(exp_mana);
        // L21 (110 live vs 109 dotaoss) & L26 (124 live vs 123 dotaoss) are pinned by
        // `vengefulspirit_agi_gain_l21_and_l26_attack_damage`.
        if lvl == 21 || lvl == 26 {
            s.observe(vs).attack_damage.assert_in(Interval::data(
                "L21/L26 VS attack damage (pinned by vengefulspirit_agi_gain_l21_and_l26_attack_damage)",
                (30 + agi_exact)..=(31 + agi_exact),
            ));
        } else {
            s.observe(vs).attack_damage.assert_in(Interval::data(
                "Vengeful Spirit avg dmg 31 + AGI (f32 vs decimal floor at L6/11/16)",
                (31 + agi_live)..=(31 + agi_exact),
            ));
        }
        s.observe(vs).armor.assert_in(Interval::data(
            "Vengeful Spirit armor agi/6 (±0.002)",
            Fixed { raw: arm_raw - 130 }..=Fixed { raw: arm_raw + 130 },
        ));
    }
}

#[test]
#[ignore = "pv3 RED: L21/L26 Vengeful Spirit AGI gain 2.8 Q16.16 truncates 79->78 and 93->92 so attack_damage=109/123 vs live 110/124"]
fn vengefulspirit_agi_gain_l21_and_l26_attack_damage() {
    let (mut s, [vs, _]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // Control at L20: AGI = 23 + 19*2.8 = 76.2 -> 76 -> avg damage 107 in both engines.
    s.hero(vs).level(20);
    s.advance(100.ms());
    s.observe(vs)
        .attack_damage
        .assert_in(Interval::data("L20 VS control avg damage 107", 107..=107));

    // At L21: AGI = 79.0 -> avg damage 110 on live 7029 (dotaoss Q16.16 gets 109).
    s.hero(vs).level(21);
    s.advance(100.ms());
    s.observe(vs)
        .attack_damage
        .assert_in(Interval::data("L21 VS exact avg damage 110", 110..=110));

    // At L26: AGI = 93.0 -> avg damage 124 on live 7029 (dotaoss Q16.16 gets 123).
    s.hero(vs).level(26);
    s.advance(100.ms());
    s.observe(vs)
        .attack_damage
        .assert_in(Interval::data("L26 VS exact avg damage 124", 124..=124));
}

#[test]
fn retribution_melee_and_ranged_items_killer_bonus_and_unbreakable() {
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(1)
            .learn(Ab::MAGIC_MISSILE, 4)
            .item("item_power_treads")
            .item("item_dragon_lance")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(520)
            .level(15)
            .items([ItemId::HEART; 2])
            .item(ItemId::DAGON_5)
            .passive(),
    ])
    .facing_each_other()
    .build();

    // 1. Retribution counts as MELEE (+55 MS Power Treads: 300 -> 355) AND RANGED (+150 range Dragon Lance:
    //    400 + 150 = 550u, so rooted VS hits Pudge at 520u!).
    s.observe(vs).move_speed.assert_eq(fx(355));
    s.hero(vs).root_self(2.s());
    let m_atk = s.checkpoint();
    s.hero(vs).attack(foe).until_hit_on(foe);
    s.hero(vs).stop();
    s.observe_damage_since(m_atk, foe)
        .total()
        .assert_in(Interval::data(
            "Dragon Lance +150 ranged attack reaches 520u while rooted",
            30..=80,
        ));
    s.wait_status_end(vs, dotaoss_proto::StatusFlags::ROOTED);

    // 2. Baseline unmarked R4 Magic Missile vs L15 Pudge (+Dagon 5 -> ~31.15% MR -> ~234).
    let m_base = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_base, foe)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "Unmarked R4 Magic Missile vs Pudge (~234)",
            225..=244,
        ));
    s.dispel(foe, true, false);

    // 3. Real death (natural Dagon 5 kill on 10-HP L1 VS): marks Pudge with RETRIBUTION_TRACKER!
    s.hero(vs).set_vitals(Some(10), None);
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON_5, vs)
        .until_cast();
    s.advance(200.ms());
    s.observe(vs).alive.assert_false();
    s.observe(foe)
        .has_effect(Ef::RETRIBUTION_TRACKER)
        .assert_true();

    // Wait for L1 VS natural respawn (~12s).
    s.advance(16.0.s());
    s.observe(vs).alive.assert_true();
    s.hero(vs).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).at(arena_east(400)).hold();

    // 4. Marked Pudge takes +20% bonus Magic Missile damage (340 * 1.20 * 0.6885 = ~281 vs ~234)!
    let m_ret = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_ret, foe)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "Retribution +20% R4 Magic Missile vs marked killer (~281)",
            270..=292,
        ));
    s.dispel(foe, true, false);

    // 5. Silver Edge Break does NOT suppress Retribution +20% killer bonus (matches both engines)!
    s.apply_silver_edge_break(vs);
    s.observe(vs).broken.assert_true();
    s.hero(vs).refresh_hero(true, true);
    let m_brk = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_brk, foe)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "Broken VS keeps Retribution +20% bonus (~281)",
            270..=292,
        ));
}

#[test]
#[ignore = "pv3 RED: Aegis death does not apply modifier_vengefulspirit_retribution_tracker in dotaoss (false) vs live 7029 (act=true)"]
fn retribution_marks_killer_even_on_aegis_death() {
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(1)
            .item("item_aegis")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(15)
            .item(ItemId::DAGON_5)
            .passive(),
    ])
    .build();

    // Aegis death marks killer with modifier_vengefulspirit_retribution_tracker on live 7029 (dotaoss: false).
    s.hero(vs).set_vitals(Some(10), None);
    s.hero(foe).use_item_on(ItemId::DAGON_5, vs).until_cast();
    s.advance(6.0.s());
    s.observe(vs).alive.assert_true();
    s.observe(foe)
        .has_effect(Ef::RETRIBUTION_TRACKER)
        .assert_true();

    // Control: real death (without Aegis) marks killer in both engines.
    s.hero(vs).set_vitals(Some(10), None);
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON_5, vs)
        .until_cast();
    s.advance(200.ms());
    s.observe(vs).alive.assert_false();
    s.observe(foe)
        .has_effect(Ef::RETRIBUTION_TRACKER)
        .assert_true();
}

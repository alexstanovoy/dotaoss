//! Base stats (L1–30) and Celestial Quiver (innate) scenarios for Mirana.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{fx, mirana_passive_vs_axe};

#[test]
fn mirana_base_stats_levels_1_to_30() {
    // Mirana 7.42a build 7029 (Agility):
    // STR 20 (+2.2), AGI 26 (+3.1), INT 22 (+1.9), base armor -2, base dmg 22..28 (avg 25),
    // base HP 200 (20/STR), base mana 75 (12/INT), MS 285, attack_range 630.
    // Both live Dota 7029 and dotaoss accumulate attributes in float32 (AGI floors to 56 at L11 and 87 at L21).
    let (mut s, [mirana, _foe]) = mirana_passive_vs_axe(1, &[], 500);
    s.observe(mirana).move_speed.assert_eq(fx(285));

    let (mut str_f, mut agi_f, mut int_f) = (20.0f32, 26.0f32, 22.0f32);
    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(mirana).level(lvl);
            s.advance(100.ms());
            str_f += 2.2f32;
            agi_f += 3.1f32;
            int_f += 1.9f32;
        }
        let n = i32::from(lvl - 1);
        let sf = str_f.floor() as i32;
        let af = agi_f.floor() as i32;
        let inf = int_f.floor() as i32;
        let exp_hp = 200 + sf * 20;
        let exp_mana = 75 + inf * 12;
        let exp_avg_dmg = 25 + af;
        // Armor = -2 + (26 + 3.1*n) / 6 = (140 + 31*n) / 60
        let armor_num = 140 + 31 * n;
        let exp_armor_raw = (i64::from(armor_num) * 65536 / 60) as i32;
        let lo_armor = Fixed {
            raw: exp_armor_raw - 4,
        };
        let hi_armor = Fixed {
            raw: exp_armor_raw + 4,
        };
        s.observe(mirana)
            .max_hp
            .assert_in(Interval::data("L1-30 STR max_hp", exp_hp..=exp_hp));
        s.observe(mirana)
            .max_mana
            .assert_in(Interval::data("L1-30 INT max_mana", exp_mana..=exp_mana));
        s.observe(mirana).attack_damage.assert_in(Interval::data(
            "L1-30 AGI avg attack_damage",
            exp_avg_dmg..=exp_avg_dmg,
        ));
        s.observe(mirana)
            .armor
            .assert_in(Interval::data("L1-30 AGI armor", lo_armor..=hi_armor));
    }
}

#[test]
fn mirana_celestial_quiver_innate_level_is_1_at_spawn() {
    let (s, [mirana, _foe]) = mirana_passive_vs_axe(1, &[], 500);
    s.observe(mirana).max_hp.assert_eq(600);
    s.observe(mirana)
        .ability(Ab::CELESTIAL_QUIVER)
        .level
        .assert_eq(1);
}

#[test]
#[ignore = "pv3 RED: Celestial Quiver spawns with autocast OFF in dotaoss (plain Desolator hit gives -3.0 armor; live Dota 7029 spawns with autocast ON giving -4.2 armor)"]
fn mirana_celestial_quiver_spawns_with_autocast_on_by_default() {
    // Positive control: manual cast of Celestial Quiver applies +20% Desolator (-7.2 armor -> -4.2) in both engines.
    // On live Dota 7029, Celestial Quiver spawns with autocast ON by default, so Mirana's first plain attack
    // ALSO applies -7.2 Desolator armor (-4.2), whereas dotaoss spawns with autocast OFF (-3.0)!
    let (mut s, [mirana, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA).level(10).item(ItemId::DESOLATOR),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(350, 200)
            .level(1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let exp_raw = (i64::from(-42) * 65536 / 10) as i32;
    // Control: manual cast on foe2 -> -4.2 armor in both engines!
    s.hero(mirana)
        .cast_on(Ab::CELESTIAL_QUIVER, foe2)
        .until_hit_on(foe2);
    s.hero(mirana).stop();
    s.observe(foe2).armor.assert_in(Interval::data(
        "Control: Manual Celestial Quiver Desolator -7.2 armor (3.0 -> -4.2)",
        Fixed { raw: exp_raw - 4 }..=Fixed { raw: exp_raw + 4 },
    ));

    // Plain attack on foe1 without ever toggling autocast -> live autocasts Quiver (-4.2), dotaoss does not (-3.0)!
    s.advance(1.5.s());
    s.hero(mirana).attack(foe1).until_hit_on(foe1);
    s.hero(mirana).stop();
    s.observe(foe1).armor.assert_in(Interval::data(
        "Spawn-default autocast Celestial Quiver Desolator -7.2 armor (live -4.2 vs dotaoss -3.0)",
        Fixed { raw: exp_raw - 4 }..=Fixed { raw: exp_raw + 4 },
    ));
}

#[test]
fn mirana_celestial_quiver_empowers_desolator_potency_only_on_quiver_attacks() {
    // Desolator reduces armor by 6.0 on normal attacks (when 0 Quiver charges remain),
    // and by 7.2 (+20% item potency) on Celestial Quiver attacks!
    // L1 Mirana starts with 2 Quiver charges: spend both via manual cast on foe2 (-4.2 armor),
    // then plain attack on foe1 with 0 charges left -> normal -6.0 Desolator (-3.0 armor)!
    let (mut s, [mirana, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA).level(1).item(ItemId::DESOLATOR),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(350, 200)
            .level(1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.observe(foe1).armor.assert_eq(fx(3));
    s.observe(foe2).armor.assert_eq(fx(3));
    let exp_raw = (i64::from(-42) * 65536 / 10) as i32;

    // 1. Spend both L1 Quiver charges via manual cast on foe2 -> -4.2 armor!
    s.hero(mirana)
        .cast_on(Ab::CELESTIAL_QUIVER, foe2)
        .until_hit_on(foe2);
    s.hero(mirana).stop();
    s.observe(foe2).armor.assert_in(Interval::data(
        "Manual Celestial Quiver Desolator -7.2 armor (3.0 -> -4.2)",
        Fixed { raw: exp_raw - 4 }..=Fixed { raw: exp_raw + 4 },
    ));
    s.advance(1.6.s());
    s.hero(mirana)
        .cast_on(Ab::CELESTIAL_QUIVER, foe2)
        .until_hit_on(foe2);
    s.hero(mirana).stop();
    s.observe(mirana)
        .ability(Ab::CELESTIAL_QUIVER)
        .charges
        .assert_eq(0);

    // 2. With 0 charges left, plain attack on foe1 applies unempowered -6.0 Desolator (3.0 -> -3.0)!
    s.advance(1.6.s());
    s.hero(mirana).attack(foe1).until_hit_on(foe1);
    s.hero(mirana).stop();
    s.observe(foe1).armor.assert_eq(fx(-3));
}

#[test]
fn mirana_celestial_quiver_damage_l20l_manta_and_break() {
    // Tests L20 Celestial Quiver Magical damage (5 + 3*20 = 65 -> ~48), L20L (+50 -> 115 -> ~84),
    // Silver Edge Break suppression, and Manta illusion 0 Quiver proc!
    let (mut s, [mirana, foe]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA).level(20).item(ItemId::MANTA),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::SILVER_EDGE),
    ])
    .passive()
    .build();

    // 1. L20 Celestial Quiver base damage (5 + 3*20 = 65 raw Magical -> ~47..48 on L1 Axe)!
    let m1 = s.checkpoint();
    s.hero(mirana)
        .cast_on(Ab::CELESTIAL_QUIVER, foe)
        .until_hit_on(foe);
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::CELESTIAL_QUIVER)
        .assert_in(Interval::data(
            "L20 Celestial Quiver Magical dmg (~47..48)",
            45..=50,
        ));

    // 2. Learn L20L TalentSlot::of::<4>() (+50 bonus_damage -> 115 raw -> ~84 on L1 Axe)!
    s.advance(1.5.s());
    s.hero(mirana).talent(TalentSlot::of::<4>());
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m_l20 = s.checkpoint();
    s.hero(mirana)
        .cast_on(Ab::CELESTIAL_QUIVER, foe)
        .until_hit_on(foe);
    s.observe_damage_since(m_l20, foe)
        .by_ability(Ab::CELESTIAL_QUIVER)
        .assert_in(Interval::data(
            "L20L +50 Celestial Quiver dmg (~84)",
            80..=86,
        ));

    // Wait 7.5s for 1 charge to restore so Quiver is ready before testing Silver Edge Break!
    s.advance(7.5.s());

    // 3. Silver Edge Break suppresses Celestial Quiver (test BEFORE Manta so illusions don't disguise real Mirana)!
    s.hero(foe).at(arena_east(140)).hold().set_pools(100, 100);
    s.advance(100.ms());
    s.hero(foe).use_item(ItemId::SILVER_EDGE).until_cast();
    s.wait_for_effect(foe, Ef::SILVER_EDGE_INVIS, 0.8.s());
    s.hero(foe).attack(mirana).until_hit_on(mirana);
    s.hero(foe).stop();
    s.observe(mirana).broken.assert_true();

    let m_brk = s.checkpoint();
    s.hero(mirana).attack(foe).until_hit_on(foe);
    s.hero(mirana).stop();
    s.observe_damage_since(m_brk, foe)
        .by_ability(Ab::CELESTIAL_QUIVER)
        .assert_eq(0);

    // 4. Manta illusion attacks do NOT proc Celestial Quiver!
    s.advance(5.2.s());
    s.observe(mirana).broken.assert_false();
    s.hero(foe).at(arena_east(350)).hold().set_pools(100, 100);
    s.hero(mirana).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illu0 = s.illusion(mirana, 0);
    let illu1 = s.illusion(mirana, 1);
    s.unit(illu0).stop();
    s.unit(illu1).stop();
    s.advance(100.ms());
    let m_illu = s.checkpoint();
    s.unit(illu0).attack(foe).until_hit_on(foe);
    s.unit(illu0).stop();
    s.observe_damage_since(m_illu, foe)
        .by_ability(Ab::CELESTIAL_QUIVER)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Celestial Quiver snapshots Kaya spell amp at attack launch (dotaoss: 89; live Dota 7029: 84 dynamic at impact)"]
fn mirana_celestial_quiver_kaya_drop_mid_flight_is_dynamic() {
    // L20 Mirana + L20L (+50): 115 raw Magical on L1 Axe (0.7275) -> bare ~84, with Kaya (+6%) ~89!
    // L20 Mirana INT = 58 -> max_mana = 75 + 58*12 = 771 (+192 Kaya = 963).
    let (mut s, [mirana, foe]) = mirana_passive_vs_axe(20, &[], 600);
    s.hero(mirana)
        .talent(TalentSlot::of::<4>())
        .item(ItemId::KAYA);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(mirana).max_mana.assert_eq(963);

    // Positive control: keeping Kaya -> 89 in both engines!
    let m_ctrl = s.checkpoint();
    s.hero(mirana)
        .cast_on(Ab::CELESTIAL_QUIVER, foe)
        .until_hit_on(foe);
    s.hero(mirana).stop();
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::CELESTIAL_QUIVER)
        .assert_in(Interval::data(
            "Control: Celestial Quiver with Kaya (+6% -> 89)",
            87..=91,
        ));

    // Launch Celestial Quiver at 600u (900 speed = 0.67s flight), immediately drop Kaya!
    s.advance(1.5.s());
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(mirana).cast_on(Ab::CELESTIAL_QUIVER, foe);
    s.advance(0.45.s());
    s.hero(mirana)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.advance(0.75.s());
    s.observe(mirana).max_mana.assert_eq(771);
    s.observe_damage_since(m, foe)
        .by_ability(Ab::CELESTIAL_QUIVER)
        .assert_in(Interval::data(
            "Celestial Quiver after dropping Kaya mid-flight (live 84 vs dotaoss 89)",
            82..=86,
        ));
}

#[test]
fn mirana_celestial_quiver_missed_blind_attack_consumes_charge() {
    // L1 Mirana starts with 2 charges in both engines. Tinker Laser applies 100% blind:
    // a missed Celestial Quiver attack still consumes a charge (2 -> 1) while dealing 0 Quiver Magical damage!
    let (mut s, [mirana, tinker]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA).level(1),
        Seat::dire(HeroId::TINKER)
            .east(400)
            .level(7)
            .learn(Ab::LASER, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.observe(mirana)
        .ability(Ab::CELESTIAL_QUIVER)
        .charges
        .assert_eq(2);
    s.hero(tinker).cast_on(Ab::LASER, mirana).until_cast();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(mirana).cast_on(Ab::CELESTIAL_QUIVER, tinker);
    s.advance(1.0.s());
    s.hero(mirana).stop();
    s.observe_damage_since(m, tinker)
        .by_ability(Ab::CELESTIAL_QUIVER)
        .assert_eq(0);
    s.observe(mirana)
        .ability(Ab::CELESTIAL_QUIVER)
        .charges
        .assert_eq(1);
}

#[test]
fn mirana_celestial_quiver_l12_charge_scaling_after_spend() {
    // Celestial Quiver gains +1 max charge every 6 hero levels (L1: 2 -> L12: 4).
    // Spending 1 charge after leveling triggers regeneration up to all 4 charges (3 * 7s = 21s).
    let (mut s, [mirana, foe]) = mirana_passive_vs_axe(1, &[], 400);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(mirana)
        .ability(Ab::CELESTIAL_QUIVER)
        .charges
        .assert_eq(2);
    s.hero(mirana).level(12);
    s.advance(100.ms());
    s.hero(mirana)
        .cast_on(Ab::CELESTIAL_QUIVER, foe)
        .until_hit_on(foe);
    s.advance(22.0.s());
    s.observe(mirana)
        .ability(Ab::CELESTIAL_QUIVER)
        .charges
        .assert_eq(4);
}

//! Base stats (every level 1..=30) and Withering Mist innate tests for Abaddon.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::{abaddon_passive_vs, abaddon_vs};
use dotaoss_scenarios::helpers::fx;

/// Abaddon build 7029: Universal (0.45x floor(str+agi+int)), STR 21 (+2.6), AGI 22 (+1.5),
/// INT 19 (+2.0), base armor -1, base dmg 22..32 (avg 27), MS 325, HP 200, Mana 75.
/// Sweeps all 30 levels for max_hp, max_mana, armor, move_speed, and the 23 levels where
/// DotaOSS and live Dota 7029 agree on universal attack_damage (the 7 +1 damage levels are
/// pinned in `abaddon_universal_attack_damage_floors_attribute_sum`).
#[test]
fn abaddon_base_stats_every_level_1_to_30() {
    let (mut s, [a, _]) = abaddon_passive_vs(HeroId::AXE, 600, 1, &[]);
    let diverged = [8u8, 11, 16, 19, 20, 24, 28];

    for lvl in 1..=30u8 {
        if lvl > 1 {
            s.hero(a).level(lvl);
            s.advance(100.ms());
        }
        let n = i32::from(lvl - 1);
        let str_10 = 210 + 26 * n;
        let agi_10 = 220 + 15 * n;
        let int_10 = 190 + 20 * n;
        let max_hp = 200 + (str_10 / 10) * 20;
        let max_mana = 75 + (int_10 / 10) * 12;
        let sum_floor = (str_10 + agi_10 + int_10) / 10;
        let dmg = 27 + (sum_floor * 9) / 20;
        let arm_num = 32 + 3 * n;

        s.observe(a).max_hp.assert_eq(max_hp);
        s.observe(a).max_mana.assert_eq(max_mana);
        if !diverged.contains(&lvl) {
            s.observe(a).attack_damage.assert_eq(dmg);
        }
        s.observe(a)
            .armor
            .assert_ratio(arm_num, 12, "Abaddon armor -1 + (22 + 1.5*(lvl-1))/6");
        s.observe(a).move_speed.assert_eq(fx(325));
    }
}

/// Live Dota 7029 computes Universal damage as `27 + floor(0.45 * floor(str + agi + int))`
/// (with `f32` attribute sum), while DotaOSS multiplies the unfloored sum by `9/20`, producing
/// +1 attack damage at L8 (74 vs 73), L11 (82 vs 81), L16 (96 vs 95), L19 (104 vs 103),
/// L20 (107 vs 106), L24 (118 vs 117), and L28 (129 vs 128).
#[test]
#[ignore = "pv3 RED: universal attack damage multiplies unfloored attribute sum by 9/20 instead of flooring sum first (live 7029 L8=73 L11=81 L16=95 L19=103 L20=106 L24=117 L28=128 vs dotaoss 74/82/96/104/107/118/129)"]
fn abaddon_universal_attack_damage_floors_attribute_sum() {
    let (mut s, [a, _]) = abaddon_passive_vs(HeroId::AXE, 600, 1, &[]);
    // In-test controls passing identically in both engines (L1 = 54, L7 = 71).
    s.observe(a).attack_damage.assert_in(Interval::data(
        "L1 Universal avg damage: 27 + floor(0.45 * 62) = 54",
        54..=54,
    ));
    s.hero(a).level(7);
    s.advance(100.ms());
    s.observe(a).attack_damage.assert_in(Interval::data(
        "L7 Universal avg damage: 27 + floor(0.45 * 98) = 71",
        71..=71,
    ));

    // Exact 1-point bracket checks where live Dota 7029 floors the attribute sum before 0.45x.
    for (lvl, expected) in [
        (8u8, 73),
        (11, 81),
        (16, 95),
        (19, 103),
        (20, 106),
        (24, 117),
        (28, 128),
    ] {
        s.hero(a).level(lvl);
        s.advance(100.ms());
        s.observe(a).attack_damage.assert_in(Interval::data(
            "Universal avg damage 27 + floor(0.45 * floor(str+agi+int))",
            expected..=expected,
        ));
    }
}

#[test]
#[ignore = "pv3 RED: hidden innate abaddon_withering_mist is dropped on the wire ability bar (live 7029 level=1 vs dotaoss 0)"]
fn abaddon_withering_mist_innate_level_1_at_spawn() {
    let (s, [a, _]) = abaddon_passive_vs(HeroId::AXE, 600, 1, &[]);
    // In-test controls passing in both engines.
    s.observe(a).max_hp.assert_eq(620);
    s.observe(a).ability(Ab::MIST_COIL).level.assert_eq(0);
    s.observe(a).ability(Ab::WITHERING_MIST).level.assert_eq(1);
}

#[test]
fn abaddon_withering_mist_heal_reduction_scaling_hp_curve_l15r_and_duration() {
    // Target: L1 Lina (560 max HP, low regen ~1.8/s). Faerie Fire heals 85 base.
    // Withering Mist cut = lerp(min, max, missing_hp_frac), min=10% (+10% L15R),
    // max=35% + 1%/hero_level (+10% L15R), duration=5.0s.
    let (mut s, [a, lina]) = abaddon_vs(HeroId::LINA, 130, 1, &[]);
    s.hero(lina)
        .item("item_faerie_fire")
        .item("item_faerie_fire")
        .item("item_faerie_fire")
        .item("item_faerie_fire")
        .item("item_faerie_fire");

    // 1. L1 Abaddon, Lina at 50% HP (280/560): cut = (10 + 36) / 2 = 23% -> 85 * 0.77 = 65.45.
    s.hero(a)
        .attack(lina)
        .until_effect(lina, Ef::WITHERING_MIST)
        .stop();
    s.hero(lina).set_pools(50, 100);
    let hp_l1_50 = s.observe(lina).hp;
    s.hero(lina).use_item("item_faerie_fire").until_cast();
    (s.observe(lina).hp - hp_l1_50).assert_in(Interval::data(
        "L1 Withering Mist 50% HP cut (23%) on 85 Faerie Fire",
        64..=67,
    ));

    // 2. Dynamic HP curve: same debuff at 80% HP cuts less (~15.2% -> ~72) than at 20% HP (~30.8% -> ~59).
    s.hero(lina).refresh_hero(true, false).set_pools(80, 100);
    let hp_l1_80 = s.observe(lina).hp;
    s.hero(lina).use_item("item_faerie_fire").until_cast();
    (s.observe(lina).hp - hp_l1_80).assert_in(Interval::data(
        "L1 Withering Mist 80% HP cut (~15.2%) on 85 Faerie Fire",
        71..=74,
    ));

    s.hero(lina).refresh_hero(true, false).set_pools(20, 100);
    let hp_l1_20 = s.observe(lina).hp;
    s.hero(lina).use_item("item_faerie_fire").until_cast();
    (s.observe(lina).hp - hp_l1_20).assert_in(Interval::data(
        "L1 Withering Mist 20% HP cut (~30.8%) on 85 Faerie Fire",
        57..=60,
    ));

    // 3. Duration timeline (5.0s): active at 4.6s, gone at 5.3s.
    s.hero(a).attack(lina).until_hit_on(lina);
    s.hero(a).stop();
    s.advance(4.6.s());
    s.observe(lina).has_effect(Ef::WITHERING_MIST).assert_true();
    s.advance(700.ms());
    s.observe(lina)
        .has_effect(Ef::WITHERING_MIST)
        .assert_false();

    // 4. L15 Abaddon: max=35+15=50%, 50% HP cut = (10+50)/2 = 30% -> 85 * 0.70 = 59.5.
    s.hero(a).level(15);
    s.advance(100.ms());
    s.hero(a)
        .attack(lina)
        .until_effect(lina, Ef::WITHERING_MIST)
        .stop();
    s.hero(lina).refresh_hero(true, false).set_pools(50, 100);
    let hp_l15 = s.observe(lina).hp;
    s.hero(lina).use_item("item_faerie_fire").until_cast();
    (s.observe(lina).hp - hp_l15).assert_in(Interval::data(
        "L15 Withering Mist 50% HP cut (30%) on 85 Faerie Fire",
        58..=61,
    ));

    // 5. L15R (+10% min/max -> min=20%, max=60%): dispel old debuff so fresh application reads L15R.
    // 50% HP cut = 40% -> 85 * 0.60 = 51.
    s.dispel(lina, false, false);
    s.observe(lina)
        .has_effect(Ef::WITHERING_MIST)
        .assert_false();
    s.hero(a).talent(TalentSlot::of::<3>());
    s.advance(100.ms());
    s.hero(a)
        .attack(lina)
        .until_effect(lina, Ef::WITHERING_MIST)
        .stop();
    s.hero(lina).refresh_hero(true, false).set_pools(50, 100);
    let hp_tal = s.observe(lina).hp;
    s.hero(lina).use_item("item_faerie_fire").until_cast();
    (s.observe(lina).hp - hp_tal).assert_in(Interval::data(
        "L15 + L15R Withering Mist 50% HP cut (40%) on 85 Faerie Fire",
        50..=53,
    ));
}

#[test]
fn abaddon_withering_mist_triggers_break_dispel_and_bkb() {
    let (mut s, [a, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .skills(&[
                (Ab::MIST_COIL, 1),
                (Ab::APHOTIC_SHIELD, 1),
                (Ab::CURSE_OF_AVERNUS, 1),
            ])
            .item(ItemId::DAGON)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(10)
            .item(ItemId::MANTA)
            .item("item_black_king_bar")
            .item("item_faerie_fire")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Mist Coil applies Withering Mist; basic dispel (Manta) removes it.
    s.hero(a)
        .cast_on(Ab::MIST_COIL, foe)
        .until_effect(foe, Ef::WITHERING_MIST);
    s.observe(foe).has_effect(Ef::WITHERING_MIST).assert_true();
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(foe).has_effect(Ef::WITHERING_MIST).assert_false();

    let ill0 = s.illusion(foe, 0);
    let ill1 = s.illusion(foe, 1);
    s.hero(foe).destroy(ill0);
    s.hero(foe).destroy(ill1);
    s.advance(100.ms());

    // 2. Aphotic Shield explosion applies Withering Mist.
    s.hero(a)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    s.hero(foe).damage_on(a, 200, DamageKind::Pure);
    s.wait_effect_end(a, Ef::APHOTIC_SHIELD);
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::WITHERING_MIST).assert_true();

    // 3. Item damage (Dagon) does NOT apply Withering Mist.
    s.dispel(foe, false, false);
    s.observe(foe).has_effect(Ef::WITHERING_MIST).assert_false();
    s.hero(a).use_item_on(ItemId::DAGON, foe).until_hit_on(foe);
    s.observe(foe).has_effect(Ef::WITHERING_MIST).assert_false();

    // 4. Break prevents Withering Mist from applying on Mist Coil.
    s.hero(a).refresh_hero(true, true);
    s.apply_silver_edge_break(a);
    s.observe(a).broken.assert_true();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_hit_on(foe);
    s.observe(foe).has_effect(Ef::WITHERING_MIST).assert_false();
    s.advance(4.2.s());
    s.observe(a).broken.assert_false();

    // 5. Enemy BKB (9.0s first use): Withering Mist attaches dormant while heal cut is suppressed.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    s.hero(a)
        .refresh_hero(true, true)
        .cast_on(Ab::MIST_COIL, foe)
        .until_hit_on(foe);
    s.observe(foe).has_effect(Ef::WITHERING_MIST).assert_true();
    s.hero(foe).set_pools(50, 100);
    let hp_bkb = s.observe(foe).hp;
    s.hero(foe).use_item("item_faerie_fire").until_cast();
    (s.observe(foe).hp - hp_bkb).assert_in(Interval::data(
        "Withering Mist suppressed under BKB: full 85 Faerie Fire",
        84..=88,
    ));
    s.advance(9.2.s());
    s.observe(foe).debuff_immune.assert_false();
}

/// Live Dota 7029: Abaddon's Manta illusions DO apply Withering Mist on attack.
#[test]
#[ignore = "pv3 RED: systems/abaddon.rs skips wears_illusion for Withering Mist (live 7029 Manta illusion applies modifier_abaddon_withering_mist_debuff=true vs dotaoss false)"]
fn abaddon_withering_mist_manta_illusion_applies_debuff() {
    let (mut s, [a, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(140)
            .level(10)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // In-test control passing in both engines: real Abaddon's attack applies Withering Mist.
    s.hero(a)
        .attack(foe)
        .until_effect(foe, Ef::WITHERING_MIST)
        .stop();
    s.observe(foe).has_effect(Ef::WITHERING_MIST).assert_true();
    s.dispel(foe, false, false);
    s.observe(foe).has_effect(Ef::WITHERING_MIST).assert_false();

    // Manta illusion attack also applies Withering Mist on live Dota 7029 (no teleport needed).
    s.hero(a).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    let ill = s.illusion(a, 0);
    s.unit(ill).hold();
    s.unit(ill).attack(foe).until_hit_on(foe);
    s.unit(ill).stop();
    s.observe(foe).has_effect(Ef::WITHERING_MIST).assert_true();
}

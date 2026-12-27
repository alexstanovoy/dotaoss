//! Base stats (L1–L30), Insurmountable innate, and Grow passive for Tiny.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::fx;

fn tiny() -> Seat {
    Seat::rad(HeroId::TINY)
}

fn lina_at(x: i32) -> Seat {
    Seat::dire(HeroId::LINA).east(x)
}

#[test]
fn tiny_base_stats_l1_l15_l30_and_l15r_strength_talent() {
    // L1: STR 30, AGI 0, INT 19 -> HP 800, Mana 303, armor 0, MS 275, dmg 61..67 (avg 64).
    // L15 (+14 levels: STR 30+58.8=88.8->88, INT 19+33.6=52.6->52): HP 1960, Mana 699, dmg 122.
    // L30 (+29 levels: STR 30+121.8=151.8->151, INT 19+69.6=88.6->88): HP 3220, Mana 1131, dmg 185.
    // L15R (+10 STR, TalentSlot::of::<3>()): HP +200 -> 3420, dmg +10 -> 195.
    let (mut s, [hero, _foe]) = TestServer::arena([tiny(), lina_at(900)]).passive().build();
    s.advance(100.ms());

    s.observe(hero).max_hp.assert_eq(800);
    s.observe(hero).max_mana.assert_eq(303);
    s.observe(hero).armor.assert_eq(Fixed::ZERO);
    s.observe(hero).move_speed.assert_eq(fx(275));
    s.observe(hero).attack_damage.assert_eq(64);
    s.observe(hero)
        .ability(Ab::TINY_INSURMOUNTABLE)
        .level
        .assert_eq(1);

    s.hero(hero).level(15);
    s.advance(100.ms());
    s.observe(hero).max_hp.assert_eq(1960);
    s.observe(hero).max_mana.assert_eq(699);
    s.observe(hero).armor.assert_eq(Fixed::ZERO);
    s.observe(hero).attack_damage.assert_eq(122);

    s.hero(hero).level(30);
    s.advance(100.ms());
    s.observe(hero).max_hp.assert_eq(3220);
    s.observe(hero).max_mana.assert_eq(1131);
    s.observe(hero).armor.assert_eq(Fixed::ZERO);
    s.observe(hero).attack_damage.assert_eq(185);

    s.hero(hero).talent(TalentSlot::of::<3>());
    s.advance(100.ms());
    s.observe(hero).max_hp.assert_eq(3420);
    s.observe(hero).attack_damage.assert_eq(195);
}

#[test]
fn tiny_l11_exact_str_and_int_growth_stats() {
    // Control at L1: HP 800, Mana 303, dmg 64.
    // At L11 (+10 levels): STR = 30 + 10*4.2 = 72.0 -> HP 1640, dmg 34+72 = 106;
    // INT = 19 + 10*2.4 = 43.0 -> Mana 75 + 12*43 = 591.
    let (mut s, [hero, _foe]) = TestServer::arena([tiny(), lina_at(900)]).passive().build();
    s.advance(100.ms());
    s.observe(hero).max_hp.assert_eq(800);
    s.observe(hero).max_mana.assert_eq(303);
    s.observe(hero).attack_damage.assert_eq(64);

    s.hero(hero).level(11);
    s.advance(100.ms());
    s.observe(hero).max_hp.assert_eq(1640);
    s.observe(hero).max_mana.assert_eq(591);
    // One whole point apart: `assert_eq` lowers to `+-1` on Dota, so the exact interval keeps the
    // live check able to fail (logged `act` 106).
    s.observe(hero).attack_damage.assert_in(Interval::data(
        "L11 avg dmg 34 + STR (30 + 10 * 4.2 = 72) = 106, exact",
        106..=106,
    ));
}

#[test]
fn insurmountable_slow_resist_scales_with_bonus_str_and_breaks() {
    // L1 Tiny (30 STR) has 4.5% slow resist -> R4 Gush (40% slow) leaves 275 * 0.618 = 169.95 MS.
    // Equipping Reaver (+25 STR -> 55 STR) gives 8.25% slow resist -> 275 * 0.633 = 174.075 MS.
    // Under Silver Edge Break (200 MS cap, below which Gush 165 MS wins), Insurmountable is disabled -> 165 MS.
    let (mut s, [hero, tide, viper]) = TestServer::arena([
        tiny(),
        Seat::dire(HeroId::TIDEHUNTER)
            .east(320)
            .level(7)
            .learn(Ab::GUSH, 4),
        Seat::dire(HeroId::VIPER)
            .at(arena_offset(260, 180))
            .item("item_silver_edge"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(tide)
        .cast_on(Ab::GUSH, hero)
        .until_effect(hero, Ef::TIDEHUNTER_GUSH);
    s.advance(100.ms());
    s.observe(hero).move_speed.assert_in(Interval::data(
        "L1 Insurmountable 4.5% slow resist vs 40% Gush (169.95 MS)",
        fx(169)..=fx(171),
    ));

    // Reaver (+25 STR -> 55 STR -> 8.25% slow resist -> 174.075 MS).
    s.hero(hero).item("item_reaver");
    s.advance(100.ms());
    s.observe(hero).move_speed.assert_in(Interval::data(
        "55 STR Insurmountable 8.25% slow resist vs 40% Gush (174.075 MS)",
        fx(173)..=fx(175),
    ));

    // Break via Silver Edge (wait past 0.3s fade so attack breaks Tiny).
    s.hero(viper).use_item("item_silver_edge").until_cast();
    s.advance(400.ms());
    s.hero(viper).attack(hero).until_hit().stop();
    s.advance(100.ms());
    s.observe(hero).broken.assert_true();
    s.hero(tide)
        .refresh_hero(true, true)
        .cast_on(Ab::GUSH, hero)
        .until_cast();
    s.advance(300.ms());
    s.observe(hero).move_speed.assert_in(Interval::data(
        "Broken Tiny takes full 40% Gush slow (165 MS)",
        fx(164)..=fx(166),
    ));
}

#[test]
fn insurmountable_status_resist_shortens_hex_and_breaks() {
    // L30 Tiny (151 STR) + 2x Reaver (+50 STR = 201 STR) -> 20.1% status resistance.
    // Real Scythe of Vyse Hex base duration = 2.8s -> 2.8 * (1 - 0.201) = 2.237s.
    // Still hexed at t=1.9s, un-hexed at t=2.45s.
    // Under Silver Edge Break (0% status resist): still hexed at t=2.5s, un-hexed at t=3.0s.
    let (mut s, [hero, foe]) = TestServer::arena([
        tiny().level(30).items(["item_reaver", "item_reaver"]),
        lina_at(320).items(["item_sheepstick", "item_silver_edge"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(foe)
        .use_item_on("item_sheepstick", hero)
        .until_cast();
    s.advance(1.9.s());
    s.observe(hero).hexed.assert_true();
    s.advance(550.ms());
    s.observe(hero).hexed.assert_false();

    // Break Tiny first, then Hex again -> full 2.8s duration.
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item("item_silver_edge").until_cast();
    s.advance(400.ms());
    s.hero(foe).attack(hero).until_hit().stop();
    s.advance(100.ms());
    s.observe(hero).broken.assert_true();

    s.hero(foe)
        .use_item_on("item_sheepstick", hero)
        .until_cast();
    s.advance(2.5.s());
    s.observe(hero).hexed.assert_true();
    s.advance(500.ms());
    s.observe(hero).hexed.assert_false();
}

#[test]
fn grow_rank_sweep_stats_and_break_persistence() {
    // L18 Tiny (+17 levels: STR 30+71.4=101.4->101): base dmg 34+101=135, armor 0, MS 275.
    // R1 Grow: +5 armor, +60 dmg (195), +10 MS (285).
    // R2 Grow: +10 armor, +120 dmg (255), +20 MS (295).
    // R3 Grow: +15 armor, +180 dmg (315), +30 MS (305).
    // Break via Silver Edge (note Silver Edge 7.42a caps victim MS to 200) does NOT disable Grow
    // armor (15) or damage (315); Viper Nethertoxin (no MS cap) proves MS (305) also persists!
    let (mut s, [hero, viper]) = TestServer::arena([
        tiny().level(18),
        Seat::dire(HeroId::VIPER)
            .east(300)
            .level(18)
            .learn(Ab::VIPER_STRIKE, 3)
            .item("item_silver_edge"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.observe(hero).armor.assert_eq(Fixed::ZERO);
    s.observe(hero).move_speed.assert_eq(fx(275));
    s.observe(hero).attack_damage.assert_eq(135);

    for (armor, dmg, ms) in [(5, 195, 285), (10, 255, 295), (15, 315, 305)] {
        s.hero(hero).learn(Ab::TINY_GROW, 1);
        s.advance(100.ms());
        s.observe(hero).armor.assert_eq(fx(armor));
        s.observe(hero).attack_damage.assert_eq(dmg);
        s.observe(hero).move_speed.assert_eq(fx(ms));
    }

    s.hero(viper).use_item("item_silver_edge").until_cast();
    s.advance(400.ms());
    s.hero(viper).attack(hero).until_hit().stop();
    s.advance(100.ms());
    s.observe(hero).broken.assert_true();
    s.observe(hero).armor.assert_eq(fx(15));
    s.observe(hero).attack_damage.assert_eq(315);
    // Silver Edge debuff sets max_movement_speed = 200 in 7.42a; after 5s Break ends, MS returns to 305.
    s.observe(hero).move_speed.assert_eq(fx(200));
    s.advance(5.2.s());
    s.observe(hero).broken.assert_false();
    s.observe(hero).move_speed.assert_eq(fx(305));
}

#[test]
fn grow_toss_bonus_damage_persists_under_break() {
    // R1 Toss (90) + R3 Grow (+350) = 440 Magical -> on L1 Lina (0.715 MR) = 314.6 dmg.
    // Control (not Broken): Toss deals ~315 dmg in both engines.
    // Test (Broken by Viper Strike): Grow is NOT breakable -> live Dota 7029 still deals 315 dmg;
    // dotaoss checks `!self.broken(caster)` and drops to 65 dmg!
    let (mut s, [hero, lina, viper]) = TestServer::arena([
        tiny()
            .level(18)
            .skills(&[(Ab::TINY_TOSS, 1), (Ab::TINY_GROW, 3)]),
        lina_at(120).item("item_vitality_booster"),
        Seat::dire(HeroId::VIPER)
            .east(420)
            .level(18)
            .learn(Ab::VIPER_STRIKE, 3),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let mk_ctrl = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, viper)
        .until_effect(lina, Ef::TINY_TOSS);
    s.advance(1.5.s());
    s.observe_damage_since(mk_ctrl, lina)
        .assert_in(Interval::data(
            "unbroken R1 Toss + R3 Grow (440 * 0.715 = 314.6)",
            315..=315,
        ));

    s.hero(lina).at(arena_east(120)).refresh_hero(true, true);
    s.hero(hero).refresh_hero(true, true);
    s.hero(viper).cast_on(Ab::VIPER_STRIKE, hero).until_cast();
    s.advance(800.ms());
    s.observe(hero).broken.assert_true();

    let mk_brk = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::TINY_TOSS, viper)
        .until_effect(lina, Ef::TINY_TOSS);
    s.advance(1.5.s());
    s.observe(hero).broken.assert_true();
    s.observe_damage_since(mk_brk, lina)
        .assert_in(Interval::data(
            "broken R1 Toss + R3 Grow still deals 314.6 (not 65)",
            315..=315,
        ));
}

#[test]
fn grow_damage_is_base_damage_inherited_by_manta_illusion_and_vladmirs() {
    // Live Dota 7029: Grow's +60/120/180 damage is BASE (white) damage!
    // L18 Tiny + R3 Grow + Manta (+10 STR): 145 + 180 = 325 base damage.
    // Control (passing in both engines): hero attack_damage == 325.
    // 1. Manta illusion deals 33% of 325 = 107.25 * 0.82645 = 88.6 dmg (89 live).
    // 2. Vladmir's Offering (+18% base dmg aura): 325 * 1.18 = 383.5 (383 live).
    let (mut s, [hero, lina]) = TestServer::arena([
        tiny().level(18).learn(Ab::TINY_GROW, 3).item("item_manta"),
        lina_at(260).item("item_vitality_booster"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(hero).attack_damage.assert_eq(325);

    s.hero(hero).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illu = s.illusion(hero, 0);
    let ill1 = s.illusion(hero, 1);
    s.unit(ill1).at(arena_offset(-300, 0)).stop();
    s.unit(illu).at(arena_east(180)).stop();
    s.advance(100.ms());
    let mk = s.checkpoint();
    s.unit(illu).attack(lina).until_hit().stop();
    s.advance(200.ms());
    s.observe_damage_since(mk, lina).assert_in(Interval::data(
        "Manta illusion inherits Grow +180 base dmg: 325 * 0.33 * 0.82645 = 88.6",
        84..=94,
    ));

    // Vladmir's Offering (+18% base dmg aura) amplifies Grow's +180 base damage too: 325 * 1.18 = 383.5!
    s.hero(hero).item("item_vladmir");
    s.advance(200.ms());
    s.observe(hero).attack_damage.assert_in(Interval::data(
        "Vladmir's +18% base dmg amplifies Grow +180: 325 * 1.18 = 383.5 (vs 350 if bonus dmg)",
        383..=383,
    ));
}

#[test]
fn grow_armor_is_bonus_armor_not_inherited_by_manta_illusion() {
    // Live Dota 7029: Grow's +15 armor is BONUS (green) armor, which illusions do NOT inherit!
    // Control: hero Tiny L18 + R3 Grow + Manta (+26 AGI = 4.33 armor) has 19.33 armor in both engines.
    // Test: Manta illusion has only 4.33 armor live!
    let (mut s, [hero, _lina]) = TestServer::arena([
        tiny().level(18).learn(Ab::TINY_GROW, 3).item("item_manta"),
        lina_at(500),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(hero).armor.assert_in(Interval::data(
        "Hero Tiny has Grow +15 + Manta AGI 4.33 = 19.33 armor",
        Fixed::from_ratio(190, 10)..=Fixed::from_ratio(196, 10),
    ));

    s.hero(hero).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illu = s.illusion(hero, 0);
    s.observe(illu).armor.assert_in(Interval::data(
        "Manta illusion has only Manta AGI 4.33 armor (no Grow +15 bonus armor)",
        Fixed::from_ratio(40, 10)..=Fixed::from_ratio(47, 10),
    ));
}

/// Parity contract (code audit): Tiny's Manta illusions inherit Insurmountable slow resistance
/// (`stats/mod.rs:1189` gates it on `!self.illusion`).
#[test]
#[ignore = "pv3 RED: R4-046 Tiny Manta illusion loses Insurmountable slow resistance (stats/mod.rs:1189)"]
fn tiny_manta_illusion_inherits_insurmountable_slow_resistance() {
    use dotaoss_proto::ItemId;

    let (mut s, [tiny, cm]) = TestServer::arena([
        Seat::rad(HeroId::TINY).level(20).item(ItemId::MANTA),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(400)
            .level(10)
            .learn(Ab::CRYSTAL_NOVA, 4),
    ])
    .passive()
    .build();
    s.hero(tiny).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(tiny, 0);
    s.unit(ill).at(arena_east(40)).hold();
    s.advance(100.ms());

    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, arena_east(20))
        .until_cast();
    s.advance(200.ms());
    let real_ms = s.view(tiny).move_speed;
    let ill_ms = s.unit_view(ill).move_speed;
    assert!(
        ill_ms >= real_ms - Fixed::from_int(3) && ill_ms <= real_ms + Fixed::from_int(3),
        "Tiny Manta illusion must inherit Insurmountable slow resist (real_ms={real_ms}, ill_ms={ill_ms})"
    );
}

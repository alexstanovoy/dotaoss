//! Base stats, per-level growth, Q16.16 precision, Manta illusion, and Predator innate
//! (`viper_predator`, Dota 7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn viper_base_stats_level_1_per_level_growth_and_manta_illusion() {
    // Base: Agility, STR 21 + 2.4, AGI 21 + 2.9, INT 17 + 2.0, base armor -2, dmg 27..29 (mid 28),
    // MS 275, attack range 575.
    // L1: HP 200+21*20=620, MP 75+17*12=279, DMG 28+21=49, ARM -2+21/6=1.5.
    // L10: STR 42.6, AGI 47.1, INT 35.0 -> HP 1040, MP 495, DMG 75.
    // L20: STR 66.6, AGI 76.1, INT 55.0 -> HP 1520, MP 735, DMG 104.
    // L30: STR 90.6, AGI 105.1, INT 75.0 -> HP 2000, MP 975, DMG 133.
    let (mut s, [viper, _]) =
        TestServer::arena([Seat::rad(HeroId::VIPER), Seat::dire(HeroId::LION).east(600)])
            .passive()
            .build();

    s.observe(viper).max_hp.assert_eq(620);
    s.observe(viper).max_mana.assert_eq(279);
    s.observe(viper).move_speed.assert_eq(fx(275));
    s.observe(viper).attack_damage.assert_eq(49);
    s.observe(viper).armor.assert_eq(Fixed::from_ratio(3, 2));
    s.observe(viper)
        .ability(Ab::POISON_ATTACK)
        .level
        .assert_eq(0);

    s.hero(viper).level(10);
    s.advance(100.ms());
    s.observe(viper).max_hp.assert_eq(1040);
    s.observe(viper).max_mana.assert_eq(495);
    s.observe(viper).attack_damage.assert_eq(75);

    s.hero(viper).level(20);
    s.advance(100.ms());
    s.observe(viper).max_hp.assert_eq(1520);
    s.observe(viper).max_mana.assert_eq(735);
    s.observe(viper).attack_damage.assert_eq(104);

    s.hero(viper).level(30);
    s.advance(100.ms());
    s.observe(viper).max_hp.assert_eq(2000);
    s.observe(viper).max_mana.assert_eq(975);
    s.observe(viper).attack_damage.assert_eq(133);

    // Manta Style (+10 STR/INT, +26 AGI, +6% MS): illusion inherits base AGI dmg + MS.
    s.hero(viper).item("item_manta").refresh();
    s.advance(100.ms());
    s.hero(viper).use_item("item_manta").until_cast();
    s.advance(250.ms());
    s.observe(s.illusion(viper, 0))
        .move_speed
        .assert_eq(Fixed::from_ratio(275 * 106, 100));
    // L30 base dmg 28 + AGI 105 + Manta 26 AGI = 159.
    s.observe(s.illusion(viper, 0)).attack_damage.assert_eq(159);
}

#[test]
#[ignore = "pv3 RED: innate viper_predator wire level is 0 in dotaoss vs 1 on live Dota 7029 (control viper_poison_attack=0)"]
fn viper_predator_innate_reports_level_1_at_spawn() {
    let (s, [viper, _]) =
        TestServer::arena([Seat::rad(HeroId::VIPER), Seat::dire(HeroId::LION).east(600)])
            .passive()
            .build();

    // Control: unlearned Poison Attack is level 0 in both engines.
    s.observe(viper)
        .ability(Ab::POISON_ATTACK)
        .level
        .assert_eq(0);
    // Innate Predator is level 1 at spawn on live Dota 7029 (dotaoss reports 0).
    s.observe(viper).ability(Ab::PREDATOR).level.assert_eq(1);
}

#[test]
#[ignore = "pv3 RED: Q16.16 2.9 AGI gain truncates L11 attack_damage to 77 and L20/L30 armor to 10.68330 / 15.51663 in dotaoss vs live Dota 7029 78 / 10.683333 / 15.516667 (L1 controls match)"]
fn viper_exact_l11_l20_l30_q16_precision() {
    // Q16.16 truncation of 2.9 AGI/lvl:
    // L11: AGI = 21 + 10*2.9 = 50.0 exact -> DMG 28+50 = 78 on live Dota 7029 vs 77 in dotaoss!
    // L20: armor = -2 + 76.1/6 = 10.683333 (live 10.683333 vs dotaoss 10.68330).
    // L30: armor = -2 + 105.1/6 = 15.516667 (live 15.516667 vs dotaoss 15.51663).
    let (mut s, [viper, _]) =
        TestServer::arena([Seat::rad(HeroId::VIPER), Seat::dire(HeroId::LION).east(600)])
            .passive()
            .build();

    // L1 controls match in both engines.
    s.observe(viper).max_hp.assert_eq(620);
    s.observe(viper).attack_damage.assert_eq(49);
    s.observe(viper).armor.assert_eq(Fixed::from_ratio(3, 2));

    s.hero(viper).level(11);
    s.advance(100.ms());
    s.observe(viper).max_hp.assert_eq(1100);
    s.observe(viper).attack_damage.assert_in(Interval::data(
        "L11 Viper exact attack_damage 28+50 = 78 (live 78 vs dotaoss Q16 77)",
        78..=78,
    ));

    s.hero(viper).level(20);
    s.advance(100.ms());
    // 10.683333 in Q16.16 = 700143.0 -> bracket [700142, 700144] excludes dotaoss 700141.
    s.observe(viper).armor.assert_in(Interval::data(
        "L20 Viper exact armor -2+76.1/6 = 10.683333 (live f32 within ±1 Q16 step)",
        Fixed::from_raw(700_142)..=Fixed::from_raw(700_144),
    ));

    s.hero(viper).level(30);
    s.advance(100.ms());
    // 15.516667 in Q16.16 = 1016900.3 -> bracket [1016899, 1016901] excludes dotaoss 1016898.
    s.observe(viper).armor.assert_in(Interval::data(
        "L30 Viper exact armor -2+105.1/6 = 15.516667 (live f32 within ±1 Q16 step)",
        Fixed::from_raw(1_016_899)..=Fixed::from_raw(1_016_901),
    ));
}

#[test]
fn predator_innate_missing_hp_scaling_l20l_bkb_pierce_break_and_manta_illusion() {
    // Predator innate: (0.24 + 0.06 * hero_level + 0.35 L20L) Physical dmg per % missing HP.
    // Pierces BKB, disabled by Silver Edge Break, ranged Manta illusion deals 25% scaled once.
    let (mut s, [viper, foe]) = TestServer::arena([
        Seat::rad(HeroId::VIPER).level(10).item("item_manta"),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(15)
            .item("item_black_king_bar")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. At 100% HP: Predator adds 0 damage.
    let m_full = s.checkpoint();
    s.hero(viper).attack(foe).until_damage_on(foe);
    s.hero(viper).stop();
    s.observe_damage_since(m_full, foe)
        .by_ability(Ab::PREDATOR)
        .assert_eq(0);

    // 2. At 40% HP (60% missing): L10 Predator = (0.24 + 0.60) * 60 = 50.4 raw Physical
    //    vs L15 Lion (armor 6.9667 -> ~0.705 mult -> ~35..36 dmg).
    s.hero(foe).set_pools(40, 100);
    s.advance(100.ms());
    let m_l10 = s.checkpoint();
    s.hero(viper).attack(foe).until_damage_on(foe);
    s.hero(viper).stop();
    s.observe_damage_since(m_l10, foe)
        .by_ability(Ab::PREDATOR)
        .assert_in(Interval::data(
            "L10 Predator at 60% missing HP vs L15 Lion armor",
            34..=39,
        ));

    // 3. L20 + L20L (+0.35 -> 0.24 + 1.20 + 0.35 = 1.79 per missing % -> at 50% missing = 89.5 raw -> 61 post-armor),
    //    AND pierces BKB (same 60..61 Physical damage)!
    s.hero(viper)
        .level(20)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>());
    s.hero(foe).set_pools(50, 100);
    s.advance(100.ms());
    let m_l20 = s.checkpoint();
    s.hero(viper).attack(foe).until_damage_on(foe);
    s.hero(viper).stop();
    s.observe_damage_since(m_l20, foe)
        .by_ability(Ab::PREDATOR)
        .assert_in(Interval::data(
            "L20 + L20L Predator at 50% missing HP vs L15 Lion 6.97 armor (61 in both engines)",
            59..=63,
        ));

    s.hero(foe).set_pools(50, 100);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(viper).attack(foe).until_damage_on(foe);
    s.hero(viper).stop();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::PREDATOR)
        .assert_in(Interval::data(
            "Predator Physical bonus damage pierces BKB (60..61 in both engines)",
            59..=63,
        ));

    // 4. Silver Edge Break disables Predator (0 damage).
    s.advance(10.s());
    s.hero(foe).set_pools(50, 100);
    s.apply_silver_edge_break(viper);
    s.observe(viper).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(viper).attack(foe).until_damage_on(foe);
    s.hero(viper).stop();
    s.observe_damage_since(m_brk, foe)
        .by_ability(Ab::PREDATOR)
        .assert_eq(0);

    // 5. Manta illusion scales Predator damage once (25% ranged illusion damage: ~15..16 at L20+L20L 50% missing).
    // Place Viper 900u from Lion (>800u acquisition range) so spawned illusions start idle before attack order!
    s.advance(4.5.s());
    s.hero(viper).at(arena_east(-350));
    s.hero(foe).at(arena_east(550)).set_pools(50, 100);
    s.advance(100.ms());
    s.hero(viper).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let illu = s.illusion(viper, 0);
    let m_illu = s.checkpoint();
    s.unit(illu).attack(foe).until_damage_on(foe);
    s.observe_damage_since(m_illu, foe)
        .by_ability(Ab::PREDATOR)
        .assert_in(Interval::data(
            "L20+L20L Manta illusion Predator scales once by 25% (~14..18)",
            13..=19,
        ));
}

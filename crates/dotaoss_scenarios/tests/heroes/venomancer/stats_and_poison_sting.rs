//! Base stats (L1–30) and Poison Sting (Innate) scenarios for Venomancer.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn venomancer_base_stats_levels_1_to_30() {
    // Venomancer base stats (7.42a build 7029):
    // Primary: Universal. STR 19 (+2.1), AGI 25 (+2.8), INT 19 (+1.9),
    // Armor 0, Damage 18..21 (live avg 19 + floor(0.45*(floor(STR)+floor(AGI)+floor(INT)))),
    // MS 280, HP 200 (20/STR), Mana 75 (12/INT).
    let (mut s, [v, _axe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER).level(1),
        Seat::dire(HeroId::AXE).east(800).level(1),
    ])
    .passive()
    .build();

    s.observe(v).move_speed.assert_eq(fx(280));
    let live_stats: [(i32, i32, i32); 30] = [
        (580, 303, 47),
        (620, 315, 50),
        (660, 339, 53),
        (700, 363, 56),
        (740, 387, 59),
        (780, 411, 62),
        (820, 435, 65),
        (860, 459, 68),
        (900, 483, 71),
        (940, 507, 74),
        (1000, 531, 77),
        (1040, 543, 80),
        (1080, 567, 83),
        (1120, 591, 86),
        (1160, 615, 90),
        (1200, 639, 93),
        (1240, 663, 95),
        (1280, 687, 99),
        (1320, 711, 102),
        (1360, 735, 105),
        (1420, 759, 108),
        (1460, 771, 111),
        (1500, 795, 114),
        (1540, 819, 117),
        (1580, 843, 120),
        (1620, 867, 123),
        (1660, 891, 126),
        (1700, 915, 129),
        (1740, 939, 132),
        (1780, 963, 136),
    ];
    for (idx, &(exp_hp, exp_mana, exp_dmg)) in live_stats.iter().enumerate() {
        let lvl = (idx + 1) as u8;
        if lvl > 1 {
            s.hero(v).level(lvl);
            s.advance(100.ms());
        }
        s.observe(v)
            .max_hp
            .assert_in(Interval::data("L1-30 STR max_hp", exp_hp..=exp_hp));
        s.observe(v)
            .max_mana
            .assert_in(Interval::data("L1-30 INT max_mana", exp_mana..=exp_mana));
        if !matches!(lvl, 12 | 13 | 14 | 17 | 29) {
            s.observe(v).attack_damage.assert_in(Interval::data(
                "L1-30 Universal avg attack_damage",
                exp_dmg..=exp_dmg,
            ));
        }
    }
}

#[test]
fn venomancer_universal_attack_damage_floors_attributes_at_l12_l13_l14_l17_l29() {
    // Positive controls (equal in both engines): L11=77, L15=90.
    // Live Dota 7029: L12=80, L13=83, L14=86, L17=95, L29=132.
    let (mut s, [v, _axe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER).level(11),
        Seat::dire(HeroId::AXE).east(800).level(1),
    ])
    .passive()
    .build();

    s.observe(v)
        .attack_damage
        .assert_in(Interval::data("Control L11 Universal avg dmg", 77..=77));

    for (lvl, exp) in [(12u8, 80i32), (13, 83), (14, 86)] {
        s.hero(v).level(lvl);
        s.advance(100.ms());
        s.observe(v)
            .attack_damage
            .assert_in(Interval::data("L12/L13/L14 Universal avg dmg", exp..=exp));
    }

    s.hero(v).level(15);
    s.advance(100.ms());
    s.observe(v)
        .attack_damage
        .assert_in(Interval::data("Control L15 Universal avg dmg", 90..=90));

    for (lvl, exp) in [(17u8, 95i32), (29, 132)] {
        s.hero(v).level(lvl);
        s.advance(100.ms());
        s.observe(v)
            .attack_damage
            .assert_in(Interval::data("L17/L29 Universal avg dmg", exp..=exp));
    }
}

#[test]
fn venomancer_poison_sting_innate_level_is_1_at_spawn() {
    let (s, [v, _axe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER).level(1),
        Seat::dire(HeroId::AXE).east(800).level(1),
    ])
    .passive()
    .build();
    s.observe(v).ability(Ab::POISON_STING).level.assert_eq(1);
}

#[test]
fn venomancer_poison_sting_slow_no_cancel_dispel_break_talents_and_lethal() {
    // Poison Sting (Innate):
    // 1. Active at L1: -8% slow (Axe 315 * 0.92 = 289.8), HP-Removal DoT (9 + lvl DPS for 4.5 + 0.5*lvl s),
    //    NO_CANCEL (does NOT mute Blink Dagger or dispel Healing Salve!), Basic-dispellable!
    // 2. Break (Silver Edge) suppresses hero Poison Sting application!
    // 3. L15L TalentSlot::of::<2>() (+10% slow -> -18%, Axe 315 * 0.82 = 258.3) + lethal DoT kills low-HP Axe!
    let (mut s, [v, axe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER).level(1),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(1)
            .item("item_blink")
            .item("item_flask")
            .item(ItemId::SILVER_EDGE)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. L1 Venomancer attack applies Poison Sting (-8% slow -> 289.8 MS)!
    s.hero(v).attack(axe).until_hit_on(axe);
    s.hero(v).stop();
    s.observe(axe)
        .has_effect(Ef::VENOMANCER_POISON_STING)
        .assert_true();
    s.observe(axe).move_speed.assert_in(Interval::data(
        "L1 Poison Sting -8% slow (315 * 0.92 = 289.8)",
        fx(289)..=fx(290),
    ));

    // Wait > 3s for Blink's attack-damage mute to expire, apply Healing Salve, verify Poison Sting
    // stays active and ticks WITHOUT muting Blink Dagger or canceling Healing Salve!
    s.advance(3.2.s());
    s.hero(axe).set_pools(50, 100);
    s.hero(axe).use_item_on("item_flask", axe).until_cast();
    s.advance(1.3.s());
    s.observe(axe)
        .has_effect(Ef::VENOMANCER_POISON_STING)
        .assert_true();
    s.observe(axe).item("item_blink").cooldown.assert_eq(0.ms());
    s.observe(axe).has_effect(Ef::MENDING).assert_true();

    // 2. Basic Dispel removes Poison Sting!
    s.hero(axe).dispel(false, false);
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::VENOMANCER_POISON_STING)
        .assert_false();

    // 3. Silver Edge Break suppresses Venomancer's Poison Sting!
    s.hero(axe).at(arena_east(140)).hold();
    s.advance(100.ms());
    s.hero(axe).use_item(ItemId::SILVER_EDGE).until_cast();
    s.wait_for_effect(axe, Ef::SILVER_EDGE_INVIS, 0.8.s());
    s.hero(axe).attack(v).until_hit_on(v);
    s.hero(axe).stop();
    s.observe(v).broken.assert_true();
    s.hero(v).attack(axe).until_hit_on(axe);
    s.hero(v).stop();
    s.observe(axe)
        .has_effect(Ef::VENOMANCER_POISON_STING)
        .assert_false();
    s.advance(5.2.s());

    // 4. L15 + L15L (+10% slow -> -18% -> 258.3 MS) + lethal DoT kills 5-HP Axe after Veno stops attacking!
    s.hero(v)
        .level(15)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>());
    s.advance(100.ms());
    s.hero(v).attack(axe).until_hit_on(axe);
    s.hero(v).stop();
    s.observe(axe)
        .has_effect(Ef::VENOMANCER_POISON_STING)
        .assert_true();
    s.observe(axe).move_speed.assert_in(Interval::data(
        "L15L Poison Sting -18% slow (315 * 0.82 = 258.3)",
        fx(258)..=fx(259),
    ));
    s.hero(axe).drop_item(ItemId::HEART, arena_east(220));
    s.advance(0.4.s());
    s.set_hp(axe, 5);
    s.wait_death(axe);
    s.observe(axe).alive.assert_false();
}

#[test]
fn venomancer_manta_illusion_applies_poison_sting() {
    // Control: real Venomancer attack applies VENOMANCER_POISON_STING and slows Axe 315 -> 289.8 in both engines.
    // Dispel Axe back to 315 MS, spawn Manta illusions, and have ill0 attack Axe:
    //   live Dota 7029 applies VENOMANCER_POISON_STING (true, ms 289.8),
    //   whereas dotaoss blocks illusions (`wears_illusion(by)`) -> effect=false, ms=315!
    let (mut s, [v, axe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER).level(1).item(ItemId::MANTA),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: real Venomancer applies Poison Sting!
    s.hero(v).attack(axe).until_hit_on(axe);
    s.hero(v).stop();
    s.observe(axe)
        .has_effect(Ef::VENOMANCER_POISON_STING)
        .assert_true();
    s.observe(axe).move_speed.assert_in(Interval::data(
        "Control: real Venomancer Poison Sting slow (289.8)",
        fx(289)..=fx(290),
    ));

    // Dispel Axe, spawn Manta illusions, order ill0 to attack Axe!
    s.hero(axe).dispel(false, false);
    s.advance(100.ms());
    s.observe(axe).move_speed.assert_eq(fx(315));
    s.hero(v).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(v, 0);
    let ill1 = s.illusion(v, 1);
    s.unit(ill0).stop();
    s.unit(ill1).stop();
    s.advance(100.ms());
    s.unit(ill0).attack(axe).until_hit_on(axe);
    s.unit(ill0).stop();
    s.observe(axe)
        .has_effect(Ef::VENOMANCER_POISON_STING)
        .assert_true();
    s.observe(axe).move_speed.assert_in(Interval::data(
        "Manta illusion applies Poison Sting -8% slow (live 289.8 vs dotaoss 315)",
        fx(289)..=fx(290),
    ));
}

#[test]
#[ignore = "pv3 RED: L10L Poison Sting puts hp_regen_reduction into heal_amp_pct, reducing Omniknight Purification heal (live: hp_delta=302; dotaoss: 256)"]
fn venomancer_l10l_poison_sting_reduces_hp_regen_without_reducing_purification_heal() {
    // Live Dota 7029: L10L `special_bonus_unique_venomancer_poisonsting_regen_reduction` (-15%)
    // reduces enemy HP regeneration by 15% (4.5 -> 3.825 on bare Axe) without reducing direct heals
    // such as Omniknight's R4 Purification (full 300 HP, NOT 255 HP).
    // Control (same trigger): without Poison Sting, Omniknight R4 Purification heals 300 HP.
    let (mut s, [v, axe, omni]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(10)
            .talent(TalentSlot::of::<0>()),
        Seat::dire(HeroId::AXE)
            .east(220)
            .level(1)
            .item(ItemId::VITALITY_BOOSTER),
        Seat::dire(HeroId::OMNIKNIGHT)
            .east(360)
            .level(10)
            .learn(Ab::PURIFICATION, 4),
    ])
    .passive()
    .build();

    // Control: bare R4 Purification heals 300 HP (+ ~1..2 regen during 0.2s cast point).
    s.set_hp(axe, 300);
    let hp_ctrl = s.observe(axe).hp;
    s.hero(omni).cast_on(Ab::PURIFICATION, axe).until_cast();
    s.advance(100.ms());
    (s.observe(axe).hp - hp_ctrl).assert_in(Interval::data(
        "Control: R4 Purification without Poison Sting heals 300 HP",
        299..=305,
    ));

    // Apply L10L Poison Sting (-15% HP regen reduction) and cast R4 Purification again.
    s.hero(omni).refresh_hero(true, true);
    s.hero(v).attack(axe).until_hit_on(axe);
    s.hero(v).stop();
    s.observe(axe)
        .has_effect(Ef::VENOMANCER_POISON_STING)
        .assert_true();
    s.set_hp(axe, 300);
    let hp_sting = s.observe(axe).hp;
    s.hero(omni).cast_on(Ab::PURIFICATION, axe).until_cast();
    s.advance(100.ms());
    (s.observe(axe).hp - hp_sting).assert_in(Interval::data(
        "L10L Poison Sting does not reduce Purification's 300 HP heal (255 if heal_amp)",
        290..=305,
    ));
}

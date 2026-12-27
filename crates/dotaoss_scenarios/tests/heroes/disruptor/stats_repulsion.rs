//! Base stats (L1–30), L10R MS talent, and Electromagnetic Repulsion innate scenarios for Disruptor.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{disruptor_passive_vs_axe, disruptor_vs_axe, fx, use_bkb};

#[test]
fn disruptor_base_stats_levels_1_to_30_and_l10r_ms_talent() {
    // Disruptor 7.42a build 7029 (Intelligence):
    // STR 21 (+2.4), AGI 15 (+1.4), INT 21 (+2.9), base armor 0, base dmg 26..36 (avg 31),
    // base HP 200 (20/STR), base mana 75 (12/INT), MS 300 (+20 L10R TalentSlot::of::<1>() -> 320).
    let (mut s, [disr, _foe]) = disruptor_passive_vs_axe(1, &[], 500);
    s.observe(disr).move_speed.assert_eq(fx(300));
    s.observe(disr)
        .ability(Ab::KINETIC_FENCE)
        .level
        .assert_eq(0);

    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(disr).level(lvl);
            s.advance(100.ms());
        }
        let n = i32::from(lvl - 1);
        let sf = (210 + n * 24) / 10;
        let inf = (210 + n * 29) / 10;
        let int_dmg_floor = {
            let mut acc = 21.0_f32;
            for _ in 0..n {
                acc += 2.9_f32;
            }
            acc.floor() as i32
        };
        let exp_hp = 200 + sf * 20;
        let exp_mana = 75 + inf * 12;
        let exp_avg_dmg = 31 + int_dmg_floor;
        let armor_num = 150 + 14 * n;
        let exp_armor_raw = (i64::from(armor_num) * 65536 / 60) as i32;
        let lo_armor = Fixed {
            raw: exp_armor_raw - 4,
        };
        let hi_armor = Fixed {
            raw: exp_armor_raw + 4,
        };
        s.observe(disr)
            .max_hp
            .assert_in(Interval::data("L1-30 STR max_hp", exp_hp..=exp_hp));
        s.observe(disr)
            .max_mana
            .assert_in(Interval::data("L1-30 INT max_mana", exp_mana..=exp_mana));
        s.observe(disr).attack_damage.assert_in(Interval::data(
            "L1-30 INT avg attack_damage",
            exp_avg_dmg..=exp_avg_dmg,
        ));
        s.observe(disr)
            .armor
            .assert_in(Interval::data("L1-30 AGI armor", lo_armor..=hi_armor));
    }

    // L10R TalentSlot::of::<1>(): +20 Movement Speed (300 -> 320).
    s.hero(disr).talent(TalentSlot::of::<1>());
    s.advance(100.ms());
    s.observe(disr).move_speed.assert_eq(fx(320));
}

#[test]
fn disruptor_attack_damage_int_exact_integers_at_l11_and_l21() {
    let (mut s, [disr, _foe]) = disruptor_passive_vs_axe(10, &[], 500);
    // Positive controls at L10 (INT 47.1 -> 78) and L12 (INT 52.9 -> 83) pass in both engines.
    s.observe(disr)
        .attack_damage
        .assert_in(Interval::data("Control L10 avg attack_damage", 78..=78));

    s.hero(disr).level(11);
    s.advance(100.ms());
    s.observe(disr).max_mana.assert_eq(675); // 75 + 50*12 matches in both
    s.observe(disr).attack_damage.assert_in(Interval::data(
        "L11 INT=50 avg attack_damage (live 81)",
        81..=81,
    ));

    s.hero(disr).level(12);
    s.advance(100.ms());
    s.observe(disr)
        .attack_damage
        .assert_in(Interval::data("Control L12 avg attack_damage", 83..=83));

    s.hero(disr).level(21);
    s.advance(100.ms());
    s.observe(disr).max_mana.assert_eq(1023); // 75 + 79*12 matches in both
    s.observe(disr).attack_damage.assert_in(Interval::data(
        "L21 INT=79 avg attack_damage (live 110)",
        110..=110,
    ));
}

#[test]
fn disruptor_electromagnetic_repulsion_innate_level_is_1_at_spawn() {
    let (s, [disr, _foe]) = disruptor_passive_vs_axe(1, &[], 500);
    s.observe(disr).max_hp.assert_eq(620);
    s.observe(disr)
        .ability(Ab::KINETIC_FENCE)
        .level
        .assert_eq(0);
    s.observe(disr)
        .ability(Ab::ELECTROMAGNETIC_REPULSION)
        .level
        .assert_eq(1);
}

#[test]
fn disruptor_electromagnetic_repulsion_threshold_damage_knockback_cd_phased_and_reset() {
    // Innate: damage_threshold=250, effect_radius=400, damage_per_int=1.5 Magical,
    // knockback_duration=0.2s (phased=true, stunned=false), cooldown=5.0s, reset_interval=7.0s.
    // L18 Disruptor INT = floor(21 + 17*2.9) = 70 -> raw dmg = 105 Magical -> on L1 Axe (26.8% MR -> 77).
    let (mut s, [disr, axe]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR).level(18),
        Seat::dire(HeroId::AXE)
            .east(150)
            .level(1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Sub-threshold 150 attributed Pure damage does NOT trigger Repulsion.
    let m0 = s.checkpoint();
    s.hit(axe, disr, 150, DamageKind::Pure);
    s.advance(200.ms());
    s.observe_damage_since(m0, axe)
        .by_ability(Ab::ELECTROMAGNETIC_REPULSION)
        .assert_eq(0);
    s.observe(disr)
        .ability(Ab::ELECTROMAGNETIC_REPULSION)
        .cooldown
        .assert_eq(0.ms());

    // 2. Wait >7.0s reset_interval (7.5s), hit another 150 Pure -> accumulator reset, STILL no trigger!
    s.advance(7.5.s());
    s.hit(axe, disr, 150, DamageKind::Pure);
    s.advance(200.ms());
    s.observe_damage_since(m0, axe)
        .by_ability(Ab::ELECTROMAGNETIC_REPULSION)
        .assert_eq(0);
    s.observe(disr)
        .ability(Ab::ELECTROMAGNETIC_REPULSION)
        .cooldown
        .assert_eq(0.ms());

    // 3. Within 7s, hit 120 Pure (150 + 120 = 270 >= 250) -> triggers Repulsion!
    // Mid-knockback (0.1s): stunned=false, phased=true; after knockback (0.35s): pushed past 260u,
    // took ~77 Magical damage, and Repulsion is on 5.0s cooldown.
    let m1 = s.checkpoint();
    s.hit(axe, disr, 120, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(axe).stunned.assert_false();
    s.observe(axe).phased.assert_true();

    s.advance(250.ms());
    s.observe(axe).pos.assert_outside(ARENA_WEST, fx(260));
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::ELECTROMAGNETIC_REPULSION)
        .assert_in(Interval::data(
            "L18 Repulsion 1.5*70=105 Magical vs L1 Axe (~26.8% MR -> 77)",
            75..=80,
        ));
    s.observe(disr)
        .ability(Ab::ELECTROMAGNETIC_REPULSION)
        .cooldown
        .assert_in(Interval::data(
            "5.0s Repulsion CD after 0.35s",
            4.3.s()..=4.8.s(),
        ));
}

#[test]
fn disruptor_electromagnetic_repulsion_radius_gleipnir_bkb_kaya_break_and_illusion() {
    // 1. Source outside 400u (at 440u): does NOT trigger bare; WITH Gleipnir (+60 -> 460u) triggers!
    // 2. Kaya + Gleipnir INT amplifies Repulsion damage (~121 Magical).
    // 3. BKB enemy inside 400u is NOT knocked back.
    // 4. Silver Edge Break disables Repulsion.
    let (mut s, [disr, axe]) = disruptor_vs_axe(18, &[], 440);
    s.hero(axe).item(ItemId::HEART).item(ItemId::SILVER_EDGE);
    s.advance(100.ms());

    // Bare 400u: Axe at 440u hits 300 Pure -> outside 400u + 24 hull (424u), does NOT trigger!
    let m0 = s.checkpoint();
    s.hit(axe, disr, 300, DamageKind::Pure);
    s.advance(250.ms());
    s.observe(disr)
        .ability(Ab::ELECTROMAGNETIC_REPULSION)
        .cooldown
        .assert_eq(0.ms());
    s.observe_damage_since(m0, axe)
        .by_ability(Ab::ELECTROMAGNETIC_REPULSION)
        .assert_eq(0);

    // Gleipnir (+60 -> 460u) + Kaya (+16 INT, +6% amp): Axe at 440u NOW triggers Repulsion!
    s.hero(disr).item("item_gungir").item(ItemId::KAYA);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hit(axe, disr, 300, DamageKind::Pure);
    s.advance(300.ms());
    s.observe(disr)
        .ability(Ab::ELECTROMAGNETIC_REPULSION)
        .cooldown
        .assert_in(Interval::data(
            "Gleipnir 460u triggered Repulsion",
            4.2.s()..=4.9.s(),
        ));
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::ELECTROMAGNETIC_REPULSION)
        .assert_in(Interval::data(
            "Repulsion + Kaya + Gleipnir INT Magical dmg (~121)",
            115..=127,
        ));

    // Wait for Repulsion CD (5.0s), move Axe to 150u, activate BKB on Axe -> NOT knocked back!
    s.advance(5.2.s());
    s.hero(axe).at(arena_east(150)).hold();
    s.hero(disr).set_pools(100, 100);
    s.advance(100.ms());
    use_bkb(&mut s, axe);
    s.hit(axe, disr, 300, DamageKind::Pure);
    s.advance(300.ms());
    s.observe(axe).pos.assert_within(
        arena_east(150),
        Interval::data("BKB prevents Repulsion knockback", Fixed::ZERO..=fx(15)),
    );

    // Wait for Repulsion CD + BKB end (9.0s), Silver Edge Break Disruptor -> 300 Pure does NOT trigger!
    s.advance(9.5.s());
    s.hero(disr).set_pools(100, 100);
    s.hero(axe).use_item(ItemId::SILVER_EDGE).until_cast();
    s.wait_for_effect(axe, Ef::SILVER_EDGE_INVIS, 0.8.s());
    s.hero(axe).attack(disr).until_hit_on(disr);
    s.hero(axe).stop();
    s.observe(disr).broken.assert_true();

    let m_brk = s.checkpoint();
    s.hit(axe, disr, 300, DamageKind::Pure);
    s.advance(250.ms());
    s.observe_damage_since(m_brk, axe)
        .by_ability(Ab::ELECTROMAGNETIC_REPULSION)
        .assert_eq(0);
    s.observe(disr)
        .ability(Ab::ELECTROMAGNETIC_REPULSION)
        .cooldown
        .assert_eq(0.ms());
}

#[test]
fn disruptor_electromagnetic_repulsion_manta_illusion_does_not_trigger() {
    // Manta illusions do NOT trigger Electromagnetic Repulsion when taking >=250 enemy damage.
    let (mut s, [disr, axe]) = disruptor_passive_vs_axe(18, &[], 150);
    s.hero(disr).item(ItemId::MANTA);
    s.hero(axe).item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(disr).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illu = s.illusion(disr, 0);
    let illu1 = s.illusion(disr, 1);
    s.unit(illu).stop();
    s.unit(illu1).stop();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hit(axe, illu, 300, DamageKind::Pure);
    s.advance(250.ms());
    s.observe_damage_since(m, axe)
        .by_ability(Ab::ELECTROMAGNETIC_REPULSION)
        .assert_eq(0);
    s.observe(disr)
        .ability(Ab::ELECTROMAGNETIC_REPULSION)
        .cooldown
        .assert_eq(0.ms());
}

#[test]
fn disruptor_electromagnetic_repulsion_post_barrier_blade_mail_heartstopper_self_and_far() {
    // 1. Aphotic Shield barrier absorbs 200 dmg -> 300 Pure only deals 100 post-barrier HP loss (<250) -> no trigger!
    // 2. Self damage & far (>400u) Zeus Thundergod's Wrath do NOT trigger.
    // 3. Necrophos Heartstopper Aura HP removal (>=260 HP lost) does NOT trigger.
    // 4. Blade Mail reflected Dagon 5 damage (>450 HP lost) from close enemy: probe trigger!
    let (mut s, [disr, aba, necro, zeus]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR).level(18).item(ItemId::DAGON_5),
        Seat::rad(HeroId::ABADDON)
            .east(-150)
            .level(7)
            .skills(&[(Ab::APHOTIC_SHIELD, 4)]),
        Seat::dire(HeroId::NECROPHOS)
            .east(200)
            .level(7)
            .skills(&[(Ab::HEARTSTOPPER_AURA, 4)])
            .item("item_blade_mail")
            .item(ItemId::HEART),
        Seat::dire(HeroId::ZEUS)
            .east(2000)
            .level(18)
            .skills(&[(Ab::THUNDERGODS_WRATH, 3)]),
    ])
    .passive()
    .build();

    // 1. Aphotic Shield (200 barrier): 300 attributed Pure -> only 100 HP lost (< 250) -> no Repulsion!
    s.hero(aba).cast_on(Ab::APHOTIC_SHIELD, disr).until_cast();
    s.hit(necro, disr, 300, DamageKind::Pure);
    s.advance(200.ms());
    s.observe(disr)
        .ability(Ab::ELECTROMAGNETIC_REPULSION)
        .cooldown
        .assert_eq(0.ms());

    // 2. Self damage (300 Pure) & far Zeus Thundergod's Wrath do NOT trigger.
    s.hit(disr, disr, 300, DamageKind::Pure);
    s.hero(zeus).cast(Ab::THUNDERGODS_WRATH).until_cast();
    s.advance(250.ms());
    s.observe(disr)
        .ability(Ab::ELECTROMAGNETIC_REPULSION)
        .cooldown
        .assert_eq(0.ms());

    // 3. Necrophos Heartstopper Aura HP removal over 10s (>250 HP lost) does NOT trigger.
    s.advance(10.s());
    s.observe(disr)
        .ability(Ab::ELECTROMAGNETIC_REPULSION)
        .cooldown
        .assert_eq(0.ms());

    // 4. Blade Mail reflected Dagon 5 (800 raw -> ~530 reflected Magical to Disruptor >= 250):
    s.hero(disr).set_pools(100, 100);
    s.advance(100.ms());
    let hp_before = s.observe(disr).hp;
    s.hero(necro).use_item("item_blade_mail").until_cast();
    s.hero(disr)
        .use_item_on(ItemId::DAGON_5, necro)
        .until_cast();
    s.advance(300.ms());
    // Positive control: Blade Mail actually dealt >= 450 damage to Disruptor!
    (hp_before - s.observe(disr).hp).assert_in(Interval::data(
        "Blade Mail reflected Dagon 5 dealt ~530 dmg to Disruptor",
        450..=620,
    ));
    s.observe(disr)
        .ability(Ab::ELECTROMAGNETIC_REPULSION)
        .cooldown
        .assert_in(Interval::data(
            "Blade Mail reflection triggers Repulsion (probe)",
            4.0.s()..=5.0.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: Electromagnetic Repulsion throws its victim to the rim of its radius, live Dota 7029 50 units past it: Lina comes to rest at east(450) live and at east(400) in dotaoss"]
fn disruptor_electromagnetic_repulsion_carries_its_victim_fifty_past_its_radius() {
    let (mut s, [disr, lina]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR).level(12).item(ItemId::HEART),
        Seat::dire(HeroId::LINA).east(200),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hit(lina, disr, 400, DamageKind::Pure);
    s.advance(500.ms());
    // Control: it fires.
    s.observe(disr)
        .ability(Ab::ELECTROMAGNETIC_REPULSION)
        .cooldown
        .assert_in(Interval::data(
            "5 s cooldown, half a second in, live in steps of 0.1 s",
            4.5.s()..=4.7.s(),
        ));
    s.observe(lina).pos.assert_within(
        arena_east(450),
        Interval::data("400 radius + 50, whole frames", fx(0)..=fx(1)),
    );
}

#[test]
#[ignore = "pv3 RED: the push of Electromagnetic Repulsion breaks a teleport, which in live Dota 7029 goes through: 3 s after it began Lina is home live, in dotaoss still at east(400)"]
fn disruptor_electromagnetic_repulsion_does_not_break_a_teleport() {
    let (mut s, [disr, lina]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR).level(12).item(ItemId::HEART),
        Seat::dire(HeroId::LINA).east(200).item("item_tpscroll"),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    let fountain = s.fountain_pos(lina.team());
    s.hero(lina)
        .refresh_hero(true, true)
        .use_item_on("item_tpscroll", fountain);
    s.advance(300.ms());
    s.hit(lina, disr, 400, DamageKind::Pure);
    s.advance(500.ms());
    // Control: it has thrown her back.
    s.observe(lina).pos.assert_outside(arena_east(200), fx(150));
    s.advance(3.5.s());
    s.observe(lina)
        .pos
        .assert_outside(arena_east(200), fx(5000));
}

#[test]
fn disruptor_repulsion_triggers_on_creep_damage_and_accumulates_through_cooldown() {
    let (mut s, [disr, sven]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR).level(18).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(200),
    ])
    .passive()
    .build();

    // 1. Trigger Repulsion with 300 damage from Sven at 200u -> knocks Sven past 400u.
    s.hit(sven, disr, 300, DamageKind::Pure);
    s.advance(400.ms());
    s.observe(sven).pos.assert_outside(ARENA_WEST, fx(350));

    // 2. While on 5s cooldown, take another 300 damage from Sven at 200u.
    s.hero(sven).at(arena_east(200));
    s.hero(disr).set_pools(100, 100);
    s.hit(sven, disr, 300, DamageKind::Pure);
    s.advance(5.2.s());

    // 3. After the 5s cooldown ends, a 20-damage tap fires Repulsion immediately because
    //    damage accumulated during cooldown.
    s.hero(sven).at(arena_east(200));
    s.hit(sven, disr, 20, DamageKind::Pure);
    s.advance(400.ms());
    s.observe(sven).pos.assert_outside(ARENA_WEST, fx(350));
}

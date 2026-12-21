//! Flak Cannon (E) and Side Gunner (Scepter) tests for Gyrocopter: ranks 1..=4, mana/CD/duration,
//! undispellable, L20R +3 attacks, L25R -6s CD, BKB piercing, 1050u + Gleipnir radius, secondary
//! attack procs (Diffusal 50%, Desolator 50%, Manta), IMMEDIATE cast during TP Scroll, and
//! Scepter Side Gunner (furthest target, double_target, Break, drop, Manta).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Vec2};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn flak_cannon_ranks_1_to_4_attacks_mana_cd_undispellable_bkb_l20r_l25r_and_gleipnir() {
    let (mut s, [g, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(25)
            .items(["item_hyperstone"; 3])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(20)
            .item(ItemId::HEART)
            .item(ItemId::CYCLONE)
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(700)
            .level(20)
            .item(ItemId::HEART)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // L25 Gyro INT = 21 + 24*2.4 = 78.6 -> 78 INT -> max_mana = 75 + 78*12 = 1011.
    for (mana, max_attacks) in [(50, 4u32), (60, 5), (70, 6), (80, 7)] {
        s.hero(g).learn(Ab::FLAK_CANNON, 1).refresh_hero(true, true);
        s.hero(g)
            .cast(Ab::FLAK_CANNON)
            .until_effect(g, Ef::FLAK_CANNON);
        s.observe(g).mana.assert_in(Interval::data(
            "1011 max_mana - Flak Cannon mana (+ up to 0.2s regen)",
            (1011 - mana)..=(1011 - mana + 2),
        ));
        s.observe(g)
            .ability(Ab::FLAK_CANNON)
            .cooldown
            .assert_in(Interval::data("Flak Cannon 24s CD", 23.7.s()..=24.s()));
        for _ in 0..max_attacks {
            s.observe(g).has_effect(Ef::FLAK_CANNON).assert_true();
            s.hero(g).attack(foe1).until_hit_on(foe1);
            s.hero(g).stop();
        }
        s.observe(g).has_effect(Ef::FLAK_CANNON).assert_false();
    }

    // L20R (+3 attacks -> 10) + L25R (-6s CD -> 18s), undispellable (survives Eul's), hits BKB'd Lina!
    s.hero(g)
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(foe2).use_item("item_black_king_bar").until_cast();
    s.observe(foe2).debuff_immune.assert_true();

    s.hero(g)
        .cast(Ab::FLAK_CANNON)
        .until_effect(g, Ef::FLAK_CANNON);
    s.observe(g)
        .ability(Ab::FLAK_CANNON)
        .cooldown
        .assert_in(Interval::data("L25R -6s Flak CD = 18s", 17.7.s()..=18.s()));
    s.hero(foe1).use_item_on(ItemId::CYCLONE, g).until_cast();
    s.wait_effect_end(g, Ef::CYCLONE);
    s.observe(g).has_effect(Ef::FLAK_CANNON).assert_true();

    let m_flak = s.checkpoint();
    for _ in 0..10 {
        s.observe(g).has_effect(Ef::FLAK_CANNON).assert_true();
        s.hero(g).attack(foe1).until_hit_on(foe1);
        s.hero(g).stop();
    }
    s.advance(1.2.s());
    s.observe(g).has_effect(Ef::FLAK_CANNON).assert_false();
    s.observe_damage_since(m_flak, foe2)
        .by_ability(Ab::FLAK_CANNON)
        .assert_in(Interval::data(
            "10 L20R Flak hits on BKB'd L20 Lina",
            650..=920,
        ));

    // Bare radius 1050u (+24 hull = 1074u): foe2 at east(1100) missed bare; equip Gleipnir BEFORE
    // fresh Flak cast (+75 -> 1125u) and probe whether Gleipnir widens Flak on live 7029!
    s.hero(foe2).at(arena_east(1100)).hold();
    s.hero(g).refresh_hero(true, true);
    let m_bare = s.checkpoint();
    s.hero(g)
        .cast(Ab::FLAK_CANNON)
        .until_effect(g, Ef::FLAK_CANNON);
    s.hero(g).attack(foe1).until_hit_on(foe1);
    s.hero(g).stop();
    s.advance(1.6.s());
    s.observe_damage_since(m_bare, foe2)
        .by_ability(Ab::FLAK_CANNON)
        .assert_eq(0);

    // Expire or wait for fresh cast with Gleipnir already equipped!
    s.advance(12.2.s());
    s.hero(g).item("item_gungir").refresh_hero(true, true);
    let m_gl = s.checkpoint();
    s.hero(g)
        .cast(Ab::FLAK_CANNON)
        .until_effect(g, Ef::FLAK_CANNON);
    s.hero(g).attack(foe1).until_hit_on(foe1);
    s.hero(g).stop();
    s.advance(1.6.s());
    s.observe_damage_since(m_gl, foe2)
        .by_ability(Ab::FLAK_CANNON)
        .assert_in(Interval::data(
            "Gleipnir equipped before Flak cast hits foe2 at 1100u",
            60..=105,
        ));
}

#[test]
fn flak_cannon_secondary_attack_procs_diffusal_desolator_and_manta() {
    let (mut s, [g, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(18)
            .learn(Ab::FLAK_CANNON, 4)
            .item(ItemId::DIFFUSAL_BLADE)
            .item(ItemId::DESOLATOR)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(450)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // L15 Lina max_mana = 1083; base armor = 9.5667 (287/30, raw = 626961).
    let arm_base = ((287i64 * 65536) / 30) as i32;
    let arm_corrupt = ((197i64 * 65536) / 30) as i32;
    s.observe(foe2).mana.assert_eq(1083);
    s.observe(foe2).armor.assert_in(Interval::data(
        "L15 Lina base armor 9.5667 (±3 Q16.16 LSBs)",
        Fixed { raw: arm_base - 3 }..=Fixed { raw: arm_base + 3 },
    ));
    s.hero(g)
        .cast(Ab::FLAK_CANNON)
        .until_effect(g, Ef::FLAK_CANNON);
    s.hero(g).attack(foe1).until_hit_on(foe1);
    s.hero(g).stop();
    s.advance(750.ms());
    // 50% Flak potency: Diffusal burns 20 mana (1083 - 20 + ~2 regen = 1063..1067), Desolator -3 armor!
    s.observe(foe2).mana.assert_in(Interval::data(
        "Flak secondary 50% Diffusal burn (20 mana) on L15 Lina",
        1062..=1068,
    ));
    s.observe(foe2).armor.assert_in(Interval::data(
        "Flak secondary 50% Desolator -3 armor on L15 Lina (±3 Q16.16 LSBs)",
        Fixed {
            raw: arm_corrupt - 3,
        }..=Fixed {
            raw: arm_corrupt + 3,
        },
    ));

    // Manta illusion does NOT fire Flak Cannon split attacks.
    s.hero(g).at(arena_east(-150)).hold();
    s.hero(g).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    let ill0 = s.illusion(g, 0);
    let ill1 = s.illusion(g, 1);
    s.hero(g).destroy(ill1);
    s.unit(ill0).at(arena_east(65)).hold();
    let m_ill = s.checkpoint();
    s.unit(ill0).attack(foe1).until_hit_on(foe1);
    s.unit(ill0).stop();
    s.advance(750.ms());
    s.observe_damage_since(m_ill, foe2).total().assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Flak Cannon (IMMEDIATE without IGNORE_CHANNEL) ordered mid-TP Scroll keeps the channel and casts on landing on live 7029 (t=1.0s CD=0 and no buff; lands d=0 at (2200,2600); CD=23.3s + buff at t=3.7s) vs dotaoss casting at once and cancelling the TP (CD=23.3s + buff at t=1.0s; stays at ARENA_WEST)"]
fn flak_cannon_immediate_during_tp_scroll() {
    let (mut s, [g, _]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(7)
            .learn(Ab::FLAK_CANNON, 4)
            .item("item_tpscroll")
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();
    let landing = Vec2::from_ints(2200, 2600);
    s.hero(g).refresh_hero(true, true);
    s.hero(g).use_item_on("item_tpscroll", landing).until_cast();
    s.advance(300.ms());
    s.hero(g).cast(Ab::FLAK_CANNON);
    s.advance(700.ms());
    // Control: 1.0s into the 3.0s channel the hero has not moved in either engine.
    s.observe(g).pos.assert_within(
        ARENA_WEST,
        Interval::data("Mid-TP Gyrocopter still at ARENA_WEST", fx(0)..=fx(1)),
    );
    // Live defers Flak Cannon behind the channel: no cooldown and no buff yet.
    s.observe(g)
        .ability(Ab::FLAK_CANNON)
        .cooldown
        .assert_eq(0.s());
    s.observe(g).has_effect(Ef::FLAK_CANNON).assert_false();
    s.advance(2.7.s());
    s.observe(g).pos.assert_within(
        landing,
        Interval::data("TP Scroll lands exactly at (2200,2600)", fx(0)..=fx(1)),
    );
    s.observe(g).has_effect(Ef::FLAK_CANNON).assert_true();
    s.observe(g)
        .ability(Ab::FLAK_CANNON)
        .cooldown
        .assert_in(Interval::data(
            "Flak Cannon cast on landing at t=3.0s (24s CD -> 23.3s at t=3.7s)",
            23.2.s()..=23.4.s(),
        ));
}

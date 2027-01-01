//! Corrosive Skin (`viper_corrosive_skin`), Scepter Nose Dive (`viper_nose_dive`),
//! and Viper Strike (`viper_viper_strike`, Dota 7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use super::fx;

#[test]
fn corrosive_skin_passive_mr_retaliation_range_blade_mail_break_l10l_and_scepter() {
    // Corrosive Skin ranks 1-4:
    //   passive +10/15/20/25% multiplicative MR (disabled by Break)
    //   retaliates within 1200u with 10/15/20/25 (+15 L10L) Magical DPS for 4s (basic dispellable)
    //   no reflection loop with Blade Mail; Scepter boosts MR/DPS in Nethertoxin up to +50%.
    let (mut s, [viper, sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .level(10)
            .learn(Ab::CORROSIVE_SKIN, 4)
            .learn(Ab::NETHERTOXIN, 4)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .level(7)
            .learn(Ab::STORM_BOLT, 1)
            .item("item_blade_mail")
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .east(500)
            .level(18)
            .item("item_dagon_2"),
    ])
    .passive()
    .build();

    // 1. Passive +25% multiplicative MR on Viper vs Lion Dagon 2 (500 Magical, cast at 500u):
    //    L10 Viper INT = 35 -> base MR 28.5%, with +25% Corrosive Skin = 46.375% MR -> ~268 dmg;
    //    under Break (28.5% MR) -> ~357 dmg!
    let m_cs_mr = s.checkpoint();
    s.hero(lion)
        .use_item_on(ItemId::DAGON_2, viper)
        .until_damage_on(viper);
    s.observe_damage_since(m_cs_mr, viper)
        .by_item(ItemId::DAGON_2)
        .assert_in(Interval::data(
            "R4 Corrosive Skin +25% multiplicative MR reduces Dagon 2 (~262..274)",
            260..=276,
        ));
    s.observe(lion)
        .has_effect(Ef::VIPER_CORROSIVE_SKIN_SLOW)
        .assert_true();

    // 2. Break removes passive Corrosive Skin MR (Dagon 2 jumps to ~352..362) AND stops retaliation!
    s.advance(4.5.s());
    s.hero(viper).refresh();
    s.hero(lion).refresh();
    s.apply_silver_edge_break(viper);
    s.observe(viper).broken.assert_true();
    let m_brk_mr = s.checkpoint();
    s.hero(lion)
        .use_item_on(ItemId::DAGON_2, viper)
        .until_damage_on(viper);
    s.observe_damage_since(m_brk_mr, viper)
        .by_item(ItemId::DAGON_2)
        .assert_in(Interval::data(
            "Broken Viper loses Corrosive Skin MR (Dagon 2 jumps to ~350..364)",
            348..=366,
        ));
    s.observe(lion)
        .has_effect(Ef::VIPER_CORROSIVE_SKIN_SLOW)
        .assert_false();

    // 3. L10L (+15 DPS -> 40 DPS) + Blade Mail non-loop: Sven pops Blade Mail + casts R1 Storm Bolt,
    //    takes Corrosive Skin damage over 2s without reflecting Corrosive Skin back onto Viper!
    s.advance(4.5.s());
    s.hero(viper).talent(TalentSlot::of::<0>()).refresh();
    s.hero(sven).refresh();
    s.advance(100.ms());
    s.hero(sven).use_item("item_blade_mail").until_cast();
    s.hero(sven)
        .cast_on(Ab::STORM_BOLT, viper)
        .until_effect(sven, Ef::VIPER_CORROSIVE_SKIN_SLOW);
    s.hero(sven).stop();
    let m_bm_sven = s.checkpoint();
    let m_bm_viper = s.checkpoint();
    s.advance(2.2.s());
    s.observe_damage_since(m_bm_sven, sven)
        .by_ability(Ab::CORROSIVE_SKIN)
        .assert_in(Interval::data(
            "L10L R4 Corrosive Skin (40 DPS) damages Sven over 2s (~50..65)",
            45..=70,
        ));
    s.observe_damage_since(m_bm_viper, viper)
        .total()
        .assert_eq(0);

    // 4. Scepter standing inside own Nethertoxin boosts Corrosive Skin MR up to +50% (total ~55% MR -> Dagon 2 ~224).
    s.advance(3.5.s());
    s.hero(viper).scepter().refresh();
    s.hero(lion).refresh().at(arena_east(500));
    s.advance(100.ms());
    s.hero(viper)
        .cast_on(Ab::NETHERTOXIN, arena_east(0))
        .until_cast();
    s.advance(4.2.s());
    let m_scep_mr = s.checkpoint();
    s.hero(lion)
        .use_item_on(ItemId::DAGON_2, viper)
        .until_damage_on(viper);
    s.observe_damage_since(m_scep_mr, viper)
        .by_item(ItemId::DAGON_2)
        .assert_in(Interval::data(
            "Scepter Viper in own Nethertoxin boosts Corrosive Skin MR (Dagon 2 drops to ~215..238)",
            210..=242,
        ));
}

#[test]
fn corrosive_skin_kaya_and_sange_backpack_mid_dot_spell_amp() {
    // R4 Corrosive Skin (4 ticks * 25 DPS) with Kaya & Sange (+10% spell amp):
    // Carried control = 80 in both engines; backpacked right after proc = 72 on live Dota 7029.
    let (mut s, [viper, foe]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .level(15)
            .learn(Ab::CORROSIVE_SKIN, 4)
            .item("item_kaya_and_sange")
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item("item_dagon_2")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: Kaya & Sange carried for full 4s (80 in both engines).
    let m_carried = s.checkpoint();
    s.hero(foe)
        .use_item_on(ItemId::DAGON_2, viper)
        .until_effect(foe, Ef::VIPER_CORROSIVE_SKIN_SLOW);
    s.advance(4.5.s());
    s.observe_damage_since(m_carried, foe)
        .by_ability(Ab::CORROSIVE_SKIN)
        .assert_eq(80);

    // Backpacked right after Corrosive Skin applies -> dynamic 72 on live Dota 7029.
    s.hero(viper).refresh();
    s.hero(foe).refresh();
    s.advance(100.ms());
    let m_bp = s.checkpoint();
    s.hero(foe)
        .use_item_on(ItemId::DAGON_2, viper)
        .until_effect(foe, Ef::VIPER_CORROSIVE_SKIN_SLOW);
    s.hero(viper).backpack(ItemId::KAYA_AND_SANGE, 0);
    s.advance(4.5.s());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::CORROSIVE_SKIN)
        .assert_eq(72);
}

#[test]
fn nose_dive_scepter_stuns_phases_lands_nethertoxin_and_corrosive_through_break_cyclone_and_root() {
    // Scepter Nose Dive: 75 mana, 25s CD, 700 range, stuns & phases Viper during flight,
    // lands Nethertoxin & splashes Corrosive Skin (500u) even while Broken;
    // Eul's Cyclone interrupts flight; ROOT_DISABLES prevents cast.
    let (mut s, [viper, foe, cm]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .level(12)
            .learn(Ab::NETHERTOXIN, 4)
            .learn(Ab::CORROSIVE_SKIN, 4),
        Seat::dire(HeroId::AXE)
            .east(500)
            .level(15)
            .item("item_cyclone"),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .offset(0, 300)
            .level(7)
            .learn(Ab::FROSTBITE, 4),
    ])
    .passive()
    .build();

    // Without Scepter: Nose Dive level == 0; with Scepter: level == 1.
    s.observe(viper).ability(Ab::NOSE_DIVE).level.assert_eq(0);
    s.hero(viper).scepter();
    s.advance(100.ms());
    s.observe(viper).ability(Ab::NOSE_DIVE).level.assert_eq(1);

    // 1. Flight stuns & phases Viper, lands Nethertoxin & splashes Corrosive Skin even while Broken!
    s.apply_silver_edge_break(viper);
    s.observe(viper).broken.assert_true();
    let landing = arena_east(450);
    s.hero(viper)
        .cast_on(Ab::NOSE_DIVE, landing)
        .until_effect(viper, Ef::VIPER_NOSE_DIVE);
    s.advance(100.ms());
    s.observe(viper).stunned.assert_true();
    s.observe(viper).phased.assert_true();
    s.wait_effect_end(viper, Ef::VIPER_NOSE_DIVE);
    s.advance(100.ms());
    s.observe(viper).pos.assert_within(
        landing,
        Interval::data("Nose Dive lands at target point", fx(0)..=fx(48)),
    );
    s.observe(foe)
        .has_effect(Ef::VIPER_NETHERTOXIN)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::VIPER_CORROSIVE_SKIN_SLOW)
        .assert_true();

    // 2. Eul's Cyclone interrupts Nose Dive mid-flight (Viper stops short of landing!).
    s.advance(8.5.s());
    s.hero(viper).refresh().at(arena_east(0));
    s.hero(foe).refresh().at(arena_east(350));
    s.advance(100.ms());
    s.hero(viper)
        .cast_on(Ab::NOSE_DIVE, arena_east(650))
        .until_effect(viper, Ef::VIPER_NOSE_DIVE);
    s.hero(foe).use_item_on("item_cyclone", viper).until_cast();
    s.advance(1.s());
    s.observe(viper).invulnerable.assert_true();
    s.observe(viper).pos.assert_within(
        arena_east(120),
        Interval::data(
            "Eul's Cyclone interrupts Nose Dive mid-flight far short of 650u",
            fx(0)..=fx(200),
        ),
    );

    // 3. ROOT_DISABLES (LAST): Frostbite root prevents casting Nose Dive.
    s.advance(2.5.s());
    s.hero(viper).refresh().at(arena_east(0));
    s.hero(cm).refresh().at(arena_offset(0, 250));
    s.advance(100.ms());
    s.hero(cm).cast_on(Ab::FROSTBITE, viper).until_cast();
    s.observe(viper).rooted.assert_true();
    s.hero(viper)
        .try_cast_on(Ab::NOSE_DIVE, arena_east(400))
        .expect_any_rejected();
}

#[test]
fn viper_strike_ranks_ticks_decaying_slow_bkb_break_undispellable_talents_linkens_lotus_and_disjoint()
 {
    // Viper Strike ranks 1-3:
    //   DPS: 70 / 110 / 150 (+70 L20R -> 220), 6 ticks base / 7 ticks L10R (+1s)
    //   decaying MS slow: 60 / 70 / 80%, CD: 50 / 40 / 30s (L25L -50% -> 15s), mana: 100 / 150 / 200 (L25L -> 100)
    //   pierces BKB + applies Break (`does_break = 1`), undispellable by Strong Dispel (LC Press The Attack),
    //   blocked by Linken's Sphere on impact, reflected by Lotus Orb, disjointable by Blink Dagger.
    let (mut s, [viper, foe, lc]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .level(10)
            .learn(Ab::VIPER_STRIKE, 1),
        Seat::dire(HeroId::AXE)
            .east(400)
            .level(15)
            .item("item_black_king_bar")
            .item("item_sphere")
            .item("item_lotus_orb")
            .item("item_blink")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LEGION_COMMANDER)
            .offset(400, 200)
            .level(7)
            .learn(Ab::PRESS_THE_ATTACK, 4),
    ])
    .passive()
    .build();

    s.hero(foe).backpack(ItemId::LINKENS_SPHERE, 0);
    s.advance(100.ms());

    // 1. Rank 1: 100 mana (L10 Viper max mana 495 -> 395), 50s CD, 6 ticks * 70 = 420 raw Magical
    //    vs L15 Axe (~30.05% MR -> ~294 total), decaying 60% slow (early < late!), undispellable by Strong Dispel!
    let m_r1 = s.checkpoint();
    s.hero(viper).cast_on(Ab::VIPER_STRIKE, foe).until_cast();
    s.observe(viper).mana.assert_eq(395);
    s.observe(viper)
        .ability(Ab::VIPER_STRIKE)
        .cooldown
        .assert_in(Interval::data("R1 Viper Strike 50s CD", 49.4.s()..=50.s()));
    s.wait_effect(foe, Ef::VIPER_STRIKE_SLOW);
    s.observe(foe).broken.assert_true();
    // Strong Dispel (LC Press The Attack, no barrier!) must NOT dispel Viper Strike!
    s.hero(lc).cast_on(Ab::PRESS_THE_ATTACK, foe).until_cast();
    s.advance(300.ms());
    s.observe(foe)
        .has_effect(Ef::VIPER_STRIKE_SLOW)
        .assert_true();
    // Early slow with LC PTA (+22% MS - ~54% Viper Strike slow -> ~214..215 MS).
    s.observe(foe).move_speed.assert_in(Interval::data(
        "R1 Viper Strike early decaying slow under LC PTA (+22% - ~54% -> ~214 MS)",
        fx(205)..=fx(225),
    ));
    // Late slow at ~4.5s (+22% MS - ~12% Viper Strike slow -> ~346..348 MS, proves slow decayed!).
    s.advance(4.2.s());
    s.observe(foe).move_speed.assert_in(Interval::data(
        "R1 Viper Strike late decaying slow under LC PTA (+22% - ~12% -> ~347 MS)",
        fx(335)..=fx(355),
    ));
    s.wait_effect_end(foe, Ef::VIPER_STRIKE_SLOW);
    s.observe_damage_since(m_r1, foe)
        .by_ability(Ab::VIPER_STRIKE)
        .assert_in(Interval::data(
            "R1 Viper Strike 6 ticks total Magical damage (~288..300)",
            282..=304,
        ));

    // 2. L25 + R3 + L10R (+1s -> 7 ticks) + L20R (+70 DPS -> 220 DPS) + L25L (-50% CD 15s & mana 100):
    //    Pierces BKB (applies Break + deals BKB-reduced Magical DoT through BKB!).
    s.hero(viper)
        .level(25)
        .learn(Ab::VIPER_STRIKE, 2)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<6>())
        .refresh();
    s.hero(foe).refresh();
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(viper).cast_on(Ab::VIPER_STRIKE, foe).until_cast();
    // L25 Viper max mana = 855; L25L -50% mana cost = 100 -> 755!
    s.observe(viper).mana.assert_eq(755);
    s.observe(viper)
        .ability(Ab::VIPER_STRIKE)
        .cooldown
        .assert_in(Interval::data(
            "L25L -50% R3 Viper Strike CD = 15s",
            14.4.s()..=15.s(),
        ));
    s.wait_effect(foe, Ef::VIPER_STRIKE_SLOW);
    s.observe(foe).broken.assert_true();
    s.wait_effect_end(foe, Ef::VIPER_STRIKE_SLOW);
    // 7 ticks * 220 = 1540 raw * 0.70 * 0.40 ≈ 431 BKB-reduced Magical damage!
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::VIPER_STRIKE)
        .assert_in(Interval::data(
            "L10R+L20R R3 Viper Strike 7 ticks through BKB (~415..450)",
            410..=460,
        ));

    // 3. Wait out BKB, test Lotus Orb reflection onto Viper!
    s.advance(3.5.s());
    s.hero(viper).refresh();
    s.hero(foe).refresh();
    s.advance(100.ms());
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(viper)
        .cast_on(Ab::VIPER_STRIKE, foe)
        .until_effect(viper, Ef::VIPER_STRIKE_SLOW);
    s.observe(viper)
        .has_effect(Ef::VIPER_STRIKE_SLOW)
        .assert_true();
    s.wait_effect_end(foe, Ef::VIPER_STRIKE_SLOW);

    // 4. Blink Dagger disjoints Viper Strike projectile mid-flight (wait 3.5s past last DoT tick for Blink mute!).
    s.advance(3.5.s());
    s.hero(viper).refresh();
    s.hero(foe).refresh().at(arena_east(650));
    s.advance(100.ms());
    s.hero(viper).cast_on(Ab::VIPER_STRIKE, foe).until_cast();
    s.advance(100.ms());
    s.hero(foe)
        .use_item_on("item_blink", arena_east(1200))
        .until_cast();
    s.advance(1.s());
    s.observe(foe)
        .has_effect(Ef::VIPER_STRIKE_SLOW)
        .assert_false();

    // 5. Linken's Sphere blocks Viper Strike on impact.
    s.hero(viper).refresh();
    s.hero(foe)
        .unbackpack(ItemId::LINKENS_SPHERE, 1)
        .refresh()
        .at(arena_east(400));
    s.advance(6.5.s());
    s.hero(viper).cast_on(Ab::VIPER_STRIKE, foe).until_cast();
    s.advance(600.ms());
    s.observe(foe)
        .has_effect(Ef::VIPER_STRIKE_SLOW)
        .assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's triggers 14s CD on Viper Strike impact",
            13.s()..=14.s(),
        ));
}

#[test]
fn viper_strike_kaya_and_sange_backpack_mid_flight_spell_amp() {
    // R3 Viper Strike (150 DPS, 6 ticks) with Kaya & Sange (+10% spell amp):
    // Carried control = 726 in both engines; backpacked mid-flight = 660 on live Dota 7029.
    let (mut s, [viper, foe]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .level(18)
            .learn(Ab::VIPER_STRIKE, 3)
            .item("item_kaya_and_sange"),
        Seat::dire(HeroId::AXE)
            .east(650)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: Kaya & Sange carried for full 6 ticks (726 in both engines).
    let m_carried = s.checkpoint();
    s.hero(viper)
        .cast_on(Ab::VIPER_STRIKE, foe)
        .until_effect(foe, Ef::VIPER_STRIKE_SLOW);
    s.wait_effect_end(foe, Ef::VIPER_STRIKE_SLOW);
    s.observe_damage_since(m_carried, foe)
        .by_ability(Ab::VIPER_STRIKE)
        .assert_eq(726);

    // Backpacked mid-flight (0.1s into ~0.43s flight over 650u): dynamic 660 on live Dota 7029.
    s.hero(viper).refresh();
    s.hero(foe).refresh();
    s.advance(100.ms());
    let m_bp = s.checkpoint();
    s.hero(viper).cast_on(Ab::VIPER_STRIKE, foe).until_cast();
    s.advance(100.ms());
    s.hero(viper).backpack(ItemId::KAYA_AND_SANGE, 0);
    s.wait_effect(foe, Ef::VIPER_STRIKE_SLOW);
    s.wait_effect_end(foe, Ef::VIPER_STRIKE_SLOW);
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::VIPER_STRIKE)
        .assert_eq(660);
}

#[test]
fn nose_dive_landing_leaves_its_victim_where_he_stands() {
    let (mut s, [viper, lion]) = TestServer::arena([
        Seat::rad(HeroId::VIPER).level(7).scepter(),
        Seat::dire(HeroId::LION).east(500).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(viper).cast_on(Ab::NOSE_DIVE, arena_east(500));
    s.advance(2.s());
    // Control: the dive has carried him there. Live sets him down 63 to 72 units off.
    s.observe(viper).pos.assert_outside(ARENA_WEST, fx(400));
    s.observe(lion).pos.assert_eq(arena_east(500));
}

/// Parity contract (code audit): Viper's Manta illusions inherit Corrosive Skin's `+25%` passive
/// Magic Resistance.
#[test]
fn viper_manta_illusion_inherits_corrosive_skin_magic_resistance() {
    use dotaoss_proto::Fixed;

    let (mut s, [viper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .level(18)
            .learn(Ab::CORROSIVE_SKIN, 4)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    let real_mr = s.view(viper).magic_resist;
    assert!(
        real_mr >= Fixed::from_ratio(44, 100),
        "control: real Viper with R4 Corrosive Skin has >= 44% MR (got {real_mr})"
    );
    s.hero(viper).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(viper, 0);
    let ill_mr = s.unit_view(ill).magic_resist;
    assert!(
        ill_mr >= real_mr - Fixed::from_ratio(1, 100)
            && ill_mr <= real_mr + Fixed::from_ratio(1, 100),
        "Viper Manta illusion must inherit Corrosive Skin passive MR (real={real_mr}, ill={ill_mr})"
    );
}

#[test]
#[ignore = "pv3 RED: Corrosive Skin lets an attack a barrier soaked up go unanswered"]
fn corrosive_skin_answers_an_attack_a_barrier_soaks_up() {
    let (mut s, [viper, axe]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .level(10)
            .learn(Ab::CORROSIVE_SKIN, 4)
            .item("item_pavise")
            .passive(),
        Seat::dire(HeroId::AXE).level(1).east(150).passive(),
    ])
    .build();
    s.hero(viper).use_item_on("item_pavise", viper).until_cast();
    let mark = s.checkpoint();
    s.hero(axe).attack(viper).until_hit_on(viper);
    s.hero(axe).hold();
    s.advance(100.ms());
    s.observe_damage_since(mark, viper).total().assert_eq(0);
    s.observe(axe)
        .has_effect(Ef::VIPER_CORROSIVE_SKIN_SLOW)
        .assert_true();
}

/// Viper with his Corrosive Skin, and two enemies of his: an Axe and a Venomancer.
fn corrosive_viper() -> (TestServer, [SeatHandle; 3]) {
    TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .level(10)
            .learn(Ab::CORROSIVE_SKIN, 4)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::AXE)
            .level(10)
            .item(ItemId::HEART)
            .item("item_blade_mail")
            .east(300)
            .passive(),
        Seat::dire(HeroId::VENOMANCER)
            .level(10)
            .offset(450, 200)
            .passive(),
    ])
    .build()
}

#[test]
#[ignore = "pv3 RED: Corrosive Skin answers the damage Blade Mail returns"]
fn corrosive_skin_lets_returned_damage_go_unanswered() {
    let (mut s, [viper, axe, _]) = corrosive_viper();
    s.hero(axe).use_item("item_blade_mail").until_cast();
    let mark = s.checkpoint();
    s.hero(viper).attack(axe).until_hit_on(axe);
    s.hero(viper).hold();
    s.advance(100.ms());
    s.observe_damage_since(mark, viper).total().assert_ge(1);
    s.observe(axe)
        .has_effect(Ef::VIPER_CORROSIVE_SKIN_SLOW)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: every beat of Poison Sting starts Corrosive Skin anew"]
fn corrosive_skin_runs_out_while_poison_sting_burns_on() {
    let (mut s, [viper, _, venomancer]) = corrosive_viper();
    s.hero(venomancer).attack(viper).until_hit_on(viper);
    s.hero(venomancer).hold();
    s.advance(100.ms());
    s.observe(venomancer)
        .has_effect(Ef::VIPER_CORROSIVE_SKIN_SLOW)
        .assert_true();
    // The attack's own four seconds are over, and the sting has beaten four times.
    s.advance(4.4.s());
    s.observe(viper)
        .has_effect(Ef::VENOMANCER_POISON_STING)
        .assert_true();
    s.observe(venomancer)
        .has_effect(Ef::VIPER_CORROSIVE_SKIN_SLOW)
        .assert_false();
}

//! Base stats, Q16.16 precision, L25L +40 INT talent, and Mana Shield innate
//! (`medusa_mana_shield`, Dota 7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer};

use super::fx;

#[test]
fn medusa_base_stats_level_1_per_level_growth_and_l25l_int() {
    // Base: AGI hero, STR 0 + 0, AGI 22 + 3.6, INT 26 + 3.6, armor -1, dmg 26..32 (mid 29), MS 275.
    // L1: HP 200, MP 75+26*12=387, ARM -1+22/6=2.666667, DMG 29+22=51.
    // L10: AGI 54.4 (54), INT 58.4 (58) -> HP 200, MP 771, DMG 83.
    // L20: AGI 90.4 (90), INT 94.4 (94) -> HP 200, MP 1203, DMG 119.
    // L30: AGI 126.4 (126), INT 130.4 (130) -> HP 200, MP 1635, DMG 155.
    // L25L (TalentSlot::of::<6>() +40 INT): +480 max mana (1635 -> 2115).
    let (mut s, [medusa, _]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    s.observe(medusa).max_hp.assert_eq(200);
    s.observe(medusa).max_mana.assert_eq(387);
    s.observe(medusa).move_speed.assert_eq(fx(275));
    s.observe(medusa).attack_damage.assert_eq(51);
    s.observe(medusa).armor.assert_eq(Fixed::from_ratio(16, 6));

    s.hero(medusa).level(10);
    s.advance(100.ms());
    s.observe(medusa).max_hp.assert_eq(200);
    s.observe(medusa).max_mana.assert_eq(771);
    s.observe(medusa).attack_damage.assert_eq(83);

    s.hero(medusa).level(20);
    s.advance(100.ms());
    s.observe(medusa).max_hp.assert_eq(200);
    s.observe(medusa).max_mana.assert_eq(1203);
    s.observe(medusa).attack_damage.assert_eq(119);

    s.hero(medusa).level(30);
    s.advance(100.ms());
    s.observe(medusa).max_hp.assert_eq(200);
    s.observe(medusa).max_mana.assert_eq(1635);
    s.observe(medusa).attack_damage.assert_eq(155);

    // L25L (+40 INT -> +480 mana): train L10 -> L15 -> L20 -> L25L.
    s.hero(medusa)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<6>());
    s.advance(100.ms());
    s.observe(medusa).max_mana.assert_eq(2115);
}

#[test]
fn medusa_exact_l6_l20_l30_q16_precision() {
    // AGI/INT gain = 3.6/lvl:
    // - L1 control: armor -1 + 22/6 = 2.666667 (exact in both).
    // - L6 control: 22+5*3.6 = 40 AGI (dmg midpoint 69), 26+5*3.6 = 44 INT (MP 603 in both).
    // - L20: -1 + 90.4/6 = 14.066667 (live 14.066664).
    // - L30: -1 + 126.4/6 = 20.066667 (live 20.066662).
    let (mut s, [medusa, _]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    s.observe(medusa).armor.assert_in(Interval::data(
        "L1 Medusa control armor -1+22/6 = 2.666667",
        Fixed::from_raw(174_761)..=Fixed::from_raw(174_764),
    ));

    s.hero(medusa).level(6);
    s.advance(100.ms());
    s.observe(medusa).max_mana.assert_in(Interval::data(
        "L6 Medusa control max_mana = 603",
        603..=603,
    ));
    // Dota is wrong here: it adds the gain in float32 level by level, ends at 39.9999962 and loses the
    // point (live 68). The exact decimal is whole: 69.
    s.observe(medusa).attack_damage.assert_eq(69);

    s.hero(medusa).level(20);
    s.advance(100.ms());
    s.observe(medusa).armor.assert_in(Interval::data(
        "L20 Medusa exact armor -1+90.4/6 = 14.066667 (live f32 within ±1 Q16 step)",
        Fixed::from_raw(921_872)..=Fixed::from_raw(921_874),
    ));

    s.hero(medusa).level(30);
    s.advance(100.ms());
    s.observe(medusa).armor.assert_in(Interval::data(
        "L30 Medusa exact armor -1+126.4/6 = 20.066667 (live f32 within ±1 Q16 step)",
        Fixed::from_raw(1_315_088)..=Fixed::from_raw(1_315_090),
    ));
}

#[test]
fn medusa_mana_shield_innate_reports_level_1_at_spawn() {
    // Mana Shield (`medusa_mana_shield`) is an innate active at level 1 from spawn.
    let (mut s, [medusa, _]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: unlearned Split Shot is level 0 in both engines.
    s.observe(medusa).ability(Ab::SPLIT_SHOT).level.assert_eq(0);
    // Innate Mana Shield reports level 1 at spawn on live Dota 7029.
    s.observe(medusa)
        .ability(Ab::MANA_SHIELD)
        .level
        .assert_eq(1);
}

#[test]
fn mana_shield_absorption_level_scaling_unbreakable_and_zero_mana() {
    // Mana Shield (`medusa_mana_shield`):
    // - Absorbs 98% of incoming damage at (2.0 + 0.1 * hero_level) damage per mana.
    // - L1 (2.1 dmg/mana): Bane R4 Brain Sap (300 Pure) -> 6 HP dmg, 294/2.1 = 140 mana spent (387 -> 247).
    // - Unbreakable: under Silver Edge Break, still absorbs 98% (6 HP dmg, 140 mana spent).
    // - L20 (4.0 dmg/mana): Bane R4 Brain Sap (300 Pure) -> 6 HP dmg, 294/4.0 = 73.5 mana spent (1203 -> 1129).
    // - At 0 mana: Tinker R1 Laser (80 Pure) hits HP directly (~78..80 dmg)!
    let (mut s, [medusa, bane, tinker]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA),
        Seat::dire(HeroId::BANE)
            .east(350)
            .level(7)
            .learn(Ab::BRAIN_SAP, 4),
        Seat::dire(HeroId::TINKER)
            .offset(350, 200)
            .level(1)
            .learn(Ab::LASER, 1),
    ])
    .passive()
    .build();

    // 1. L1 Mana Shield (2.1 dmg/mana): 300 Pure Brain Sap -> 6 HP dmg, ~140 mana spent (387 -> ~247).
    let m1 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, medusa).until_cast();
    s.observe_damage_since(m1, medusa)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(6);
    s.observe(medusa).mana.assert_in(Interval::data(
        "L1 Medusa mana after 300 Pure (387 - 140 = 247)",
        245..=250,
    ));

    // 2. Unbreakable under Silver Edge Break: still absorbs 98% (6 HP dmg, ~140 mana spent)!
    s.hero(medusa).refresh();
    s.hero(bane).refresh();
    s.apply_silver_edge_break(medusa);
    s.observe(medusa).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, medusa).until_cast();
    s.observe_damage_since(m_brk, medusa)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(6);
    s.observe(medusa).mana.assert_in(Interval::data(
        "Broken L1 Medusa still absorbs 98% (387 - 140 = 247)",
        245..=250,
    ));

    // 3. At L1 with 0 mana: Tinker R1 Laser (80 Pure) hits HP directly (~77..80 HP dmg, minimal L1 regen)!
    s.advance(4.5.s());
    s.hero(medusa).set_pools(100, 0);
    let m0 = s.checkpoint();
    s.hero(tinker)
        .cast_on(Ab::LASER, medusa)
        .until_damage_on(medusa);
    s.observe_damage_since(m0, medusa)
        .by_ability(Ab::LASER)
        .assert_in(Interval::data(
            "L1 0-mana Medusa takes ~full 80 Pure Laser to HP (live 73, dotaoss 74)",
            71..=78,
        ));

    // 4. L20 Mana Shield (4.0 dmg/mana): 300 Pure Brain Sap -> 6 HP dmg, 73.5 mana spent (1203 -> ~1130)!
    s.hero(medusa).level(20).refresh();
    s.hero(bane).refresh();
    let m20 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, medusa).until_cast();
    s.observe_damage_since(m20, medusa)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(6);
    s.observe(medusa).mana.assert_in(Interval::data(
        "L20 Medusa mana after 300 Pure (1203 - 73.5 = ~1130)",
        1127..=1134,
    ));
}

#[test]
#[ignore = "pv3 RED: Medusa Manta illusion Mana Shield absorbs damage before the 250% ranged illusion incoming multiplier instead of after it (live act mana=232.41; dotaoss 334)"]
fn mana_shield_manta_illusion_absorbs_post_illusion_multiplier_damage() {
    // Live Dota 7029: Manta Style ranged illusions take 250% incoming damage BEFORE Mana Shield
    // (which absorbs 98% at 50% efficiency = 1.05 dmg/mana at L1).
    // Point-cast Lina R1 Dragon Slave (65 Magical, aimed at ARENA_WEST):
    // - Control (real L1 Medusa, 2.1 dmg/mana): 65 * 0.98 / 2.1 = 30.33 mana spent (400 -> ~371)!
    // - Manta illusion (spawns at 507 - 125 = ~382 mana; 65 * 2.50 = 162.5 -> 162.5 * 0.98 / 1.05
    //   = 151.67 mana spent -> ~232 mana left on live vs ~334 on dotaoss, which absorbs pre-250%!).
    let (mut s, [medusa, lina]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).level(1).item("item_manta"),
        Seat::dire(HeroId::LINA)
            .east(400)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
    ])
    .passive()
    .build();

    // Control: real L1 Medusa takes R1 Dragon Slave (65 Magical) -> spends 30.33 mana (400 -> ~371).
    s.hero(medusa).set_vitals(None, Some(400));
    s.advance(100.ms());
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, ARENA_WEST)
        .until_cast();
    s.advance(600.ms());
    s.observe(medusa).mana.assert_in(Interval::data(
        "Real Medusa control: 400 - 30.33 = 369.67 (+ ~1.5 regen -> ~371)",
        369..=375,
    ));

    // Refresh both, cast Manta (costs 125 from 507 -> ~382 mana), move real Medusa & illu1 north
    // out of Dragon Slave's path, place illu0 at ARENA_WEST, and point-cast R1 Dragon Slave!
    s.hero(medusa).refresh();
    s.hero(lina).refresh();
    s.advance(100.ms());
    s.hero(medusa).use_item("item_manta").until_cast();
    s.advance(250.ms());
    let illu0 = s.illusion(medusa, 0);
    let illu1 = s.illusion(medusa, 1);
    s.hero(medusa)
        .at(dotaoss_testkit::arena_offset(900, 0))
        .hold();
    s.unit(illu1)
        .at(dotaoss_testkit::arena_offset(1050, 0))
        .hold();
    s.unit(illu0).at(ARENA_WEST).hold();
    s.advance(150.ms());
    s.observe(illu0).mana.assert_in(Interval::data(
        "Manta illusion starting mana after 125 Manta cost (~382)",
        376..=388,
    ));
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, ARENA_WEST)
        .until_cast();
    s.advance(600.ms());
    // Live: 382 - 151.67 + ~1.5 regen = ~232 mana left! (dotaoss: ~334 mana left!)
    s.observe(illu0).mana.assert_in(Interval::data(
        "Manta illusion after 65 * 2.50 = 162.5 Dragon Slave: 382 - 151.67 = ~232",
        222..=245,
    ));
}

#[test]
fn mana_shield_absorbs_before_raindrop_pipe_and_aphotic_shield() {
    // Live Dota 7029: Mana Shield absorbs 98% of incoming 400 Magical damage (186.67 mana spent at L1)
    // BEFORE Infused Raindrops (charges stay 6), Pipe Barrier (remains intact), and Aphotic Shield (remains intact)!
    let (mut s, [medusa, aba, lina]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(1)
            .item("item_infused_raindrop")
            .item("item_pipe"),
        Seat::rad(HeroId::ABADDON)
            .offset(0, 150)
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4),
        Seat::dire(HeroId::LINA).east(400).item("item_dagon"),
    ])
    .passive()
    .build();

    s.hero(medusa).use_item("item_pipe").until_cast();
    s.hero(aba)
        .cast_on(Ab::APHOTIC_SHIELD, medusa)
        .until_effect(medusa, dotaoss_proto::EffectId::APHOTIC_SHIELD);
    s.hero(medusa).set_vitals(None, Some(380));
    s.advance(100.ms());

    s.hero(lina).use_item_on("item_dagon", medusa).until_cast();
    s.advance(100.ms());

    // 400 * 0.98 / 2.1 = 186.67 mana spent -> 380 - 186.67 = ~193 mana left!
    s.observe(medusa).mana.assert_in(Interval::data(
        "Mana Shield soaked 98% of 400 Dagon before Raindrop/Pipe/Aphotic (380 - 186.7 = ~193)",
        190..=198,
    ));
    s.observe(medusa)
        .item("item_infused_raindrop")
        .charges
        .assert_eq(6);
    s.observe(medusa)
        .has_effect(dotaoss_proto::EffectId::APHOTIC_SHIELD)
        .assert_true();
}

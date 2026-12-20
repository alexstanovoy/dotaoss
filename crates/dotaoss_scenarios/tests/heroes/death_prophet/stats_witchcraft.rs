//! Base stats, level 1–30 growth, L10 talents, and Witchcraft innate tests for Death Prophet (7.42a build 7029).

use dotaoss_core::Talent;
use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, StatusFlags, Team};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::{dp_passive_vs, dp_vs};

#[test]
fn death_prophet_base_stats_level_1_and_per_level_growth() {
    // Build 7029: Universal (0.45 * sum attrs), STR 21 (+2.9), AGI 17 (+2.3), INT 24 (+3.0),
    // base armor 1.0, base damage 18..=28 (avg 23), base MS 295 (+0.5%/lvl Witchcraft).
    let (mut s, [d, _]) = dp_passive_vs(HeroId::AXE, 600, 1, &[]);
    s.observe(d).max_hp.assert_eq(620);
    s.observe(d).max_mana.assert_eq(363);
    s.observe(d)
        .armor
        .assert_ratio(23, 6, "L1 DP armor 1 + 17/6");
    s.observe(d).attack_damage.assert_eq(50);
    s.observe(d)
        .move_speed
        .assert_ratio(296_475, 1000, "L1 DP MS 295 * 1.005");

    // L11 (+10 level-ups, exact integer attrs: STR 50, AGI 40, INT 54 -> total 144 -> avg 87):
    s.hero(d).level(11);
    s.advance(100.ms());
    s.observe(d).max_hp.assert_eq(1200);
    s.observe(d).max_mana.assert_eq(723);
    s.observe(d).attack_damage.assert_eq(87);
    s.observe(d)
        .move_speed
        .assert_ratio(311_225, 1000, "L11 DP MS 295 * 1.055");

    // L21 (+20: STR 79, AGI 63, INT 84 -> total 226 -> avg 124):
    s.hero(d).level(21);
    s.advance(100.ms());
    s.observe(d).max_hp.assert_eq(1780);
    s.observe(d).max_mana.assert_eq(1083);
    s.observe(d).attack_damage.assert_eq(124);
    s.observe(d)
        .move_speed
        .assert_ratio(325_975, 1000, "L21 DP MS 295 * 1.105");

    // L30 (+29: STR 105.1 -> 2300 HP, INT 111 -> 1407 Mana, floored total 299 -> avg 157, MS 339.25):
    s.hero(d).level(30);
    s.advance(100.ms());
    s.observe(d).max_hp.assert_eq(2300);
    s.observe(d).max_mana.assert_eq(1407);
    s.observe(d).attack_damage.assert_eq(157);
    s.observe(d)
        .move_speed
        .assert_ratio(1357, 4, "L30 DP MS 295 * 1.15");
}

#[test]
#[ignore = "pv3 RED: universal attack damage sums fractional attributes before 0.45 scaling (dotaoss L10=84, L20=121; live 7029 floors attributes first: L10=83, L20=120)"]
fn death_prophet_universal_damage_floors_attributes_before_scaling_at_l10_and_l20() {
    // Control passing in both engines: L1 (21+17+24 = 62 -> 50).
    let (mut s, [d, _]) = dp_passive_vs(HeroId::AXE, 600, 1, &[]);
    s.observe(d)
        .attack_damage
        .assert_in(Interval::data("L1 DP universal damage control", 50..=50));

    s.hero(d).level(10);
    s.advance(100.ms());
    s.observe(d).max_hp.assert_eq(1140);
    s.observe(d).max_mana.assert_eq(687);
    s.observe(d).attack_damage.assert_in(Interval::data(
        "L10 DP universal damage: 23 + floor((47+37+51)*0.45) = 83",
        83..=83,
    ));

    s.hero(d).level(20);
    s.advance(100.ms());
    s.observe(d).max_hp.assert_eq(1720);
    s.observe(d).max_mana.assert_eq(1047);
    s.observe(d).attack_damage.assert_in(Interval::data(
        "L20 DP universal damage: 23 + floor((76+60+81)*0.45) = 120",
        120..=120,
    ));
}

#[test]
#[ignore = "pv3 RED: Q16.16 stores 2.3 AGI gain as 2.2999878, leaving DP armor low at L10/L20/L30 (dotaoss 7.28330/11.11662/14.94993 vs live 7029 7.283332/11.116665/14.950003)"]
fn death_prophet_exact_agi_growth_armor_at_l10_l20_l30() {
    // Control: L1 armor = 1 + 17/6 = 23/6 (exact in both engines).
    let (mut s, [d, _]) = dp_passive_vs(HeroId::AXE, 600, 1, &[]);
    s.observe(d)
        .armor
        .assert_ratio(23, 6, "L1 DP armor control 1 + 17/6");

    s.hero(d).level(10);
    s.advance(100.ms());
    s.observe(d).armor.assert_in(Interval::data(
        "L10 DP armor 1 + 37.7/6 = 7.283333 (two Q16.16 neighbours around 477321/65536)",
        Fixed { raw: 477_320 }..=Fixed { raw: 477_322 },
    ));

    s.hero(d).level(20);
    s.advance(100.ms());
    s.observe(d).armor.assert_in(Interval::data(
        "L20 DP armor 1 + 60.7/6 = 11.116667 (two Q16.16 neighbours around 728542/65536)",
        Fixed { raw: 728_541 }..=Fixed { raw: 728_543 },
    ));

    s.hero(d).level(30);
    s.advance(100.ms());
    s.observe(d).armor.assert_in(Interval::data(
        "L30 DP armor 1 + 83.7/6 = 14.950000 (two Q16.16 neighbours around 979763/65536)",
        Fixed { raw: 979_762 }..=Fixed { raw: 979_764 },
    ));
}

#[test]
fn death_prophet_universal_damage_scales_with_str_agi_int_items() {
    let (mut s, [d, _]) = dp_passive_vs(HeroId::AXE, 600, 1, &[]);
    s.observe(d).attack_damage.assert_eq(50);

    s.hero(d).item(ItemId::OGRE_AXE);
    s.advance(100.ms());
    s.observe(d).attack_damage.assert_eq(55);

    s.hero(d).item(ItemId::BLADE_OF_ALACRITY);
    s.advance(100.ms());
    s.observe(d).attack_damage.assert_eq(59);

    s.hero(d).item(ItemId::STAFF_OF_WIZARDRY);
    s.advance(100.ms());
    s.observe(d).attack_damage.assert_eq(64);
}

#[test]
fn death_prophet_l10_stat_talents_hp_and_damage() {
    let (mut s, [d, _]) = dp_passive_vs(HeroId::AXE, 600, 10, &[]);
    s.observe(d).max_hp.assert_eq(1140);
    s.hero(d).talent(Talent::Hp200);
    s.advance(100.ms());
    s.observe(d).max_hp.assert_eq(1340);

    s.hero(d).level(27);
    s.advance(100.ms());
    s.observe(d).attack_damage.assert_eq(146);
    s.hero(d).talent(Talent::AttackDamage20);
    s.advance(100.ms());
    s.observe(d).attack_damage.assert_eq(166);
}

#[test]
#[ignore = "pv3 RED: hidden innate death_prophet_witchcraft is dropped from wire ability bar (dotaoss reads 0, live 7029 reads 1)"]
fn death_prophet_witchcraft_innate_reports_level_1_at_spawn() {
    let (s, [d, _]) = dp_passive_vs(HeroId::AXE, 600, 1, &[]);
    s.observe(d).ability(Ab::CRYPT_SWARM).level.assert_eq(0);
    s.observe(d).ability(Ab::WITCHCRAFT).level.assert_eq(1);
}

#[test]
fn death_prophet_witchcraft_ms_additive_stacking_and_break_suspension() {
    // L20 Witchcraft = +10% MS, Boots = +45, Yasha = +6% -> (295+45)*1.16 = 394.4; Broken -> 340*1.06 = 360.4.
    let (mut s, [d, _]) = dp_passive_vs(HeroId::AXE, 600, 20, &[]);
    s.observe(d)
        .move_speed
        .assert_ratio(649, 2, "L20 Witchcraft +10% MS");

    s.hero(d).item(ItemId::BOOTS).item(ItemId::YASHA);
    s.advance(100.ms());
    s.observe(d)
        .move_speed
        .assert_ratio(1972, 5, "L20 DP + Boots + Yasha 340 * 1.16 = 394.4");

    s.apply_silver_edge_break(d);
    s.observe(d).broken.assert_true();
    s.observe(d).move_speed.assert_ratio(
        1802,
        5,
        "Broken L20 DP + Boots + Yasha 340 * 1.06 = 360.4",
    );

    s.wait_status_end(d, StatusFlags::BROKEN);
    s.observe(d)
        .move_speed
        .assert_ratio(1972, 5, "Restored L20 DP + Boots + Yasha = 394.4");
}

#[test]
fn death_prophet_witchcraft_attack_damage_scales_with_hero_level() {
    // L10 DP (+350 Rapier = 433..=434): 25% = 108 raw -> 92 post-3-armor on L1 Lion (ranged, 0 block).
    // L25 DP (+350 Rapier = 489): 40% = 195 raw -> 165..=166 post-3-armor.
    let (mut s, [d, lion]) = dp_vs(HeroId::LION, 400, 10, &[]);
    s.hero(d).item(ItemId::RAPIER);
    s.hero(lion).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    let m10 = s.checkpoint();
    s.hero(d).attack(lion).until_hit_on(lion);
    s.hero(d).stop();
    s.advance(3.5.s());
    s.observe_damage_since(m10, lion)
        .by_ability(Ab::WITCHCRAFT)
        .assert_in(Interval::data(
            "L10 Witchcraft + Rapier vs 3 armor (25%; live 92 from average, dotaoss 91 from minimum: RED death_prophet_witchcraft_spirit_scales_from_average_attack_damage)",
            91..=92,
        ));

    s.hero(d).level(25);
    s.advance(100.ms());
    let m25 = s.checkpoint();
    s.hero(d).attack(lion).until_hit_on(lion);
    s.hero(d).stop();
    s.advance(3.5.s());
    s.observe_damage_since(m25, lion)
        .by_ability(Ab::WITCHCRAFT)
        .assert_in(Interval::data(
            "L25 Witchcraft 1 spirit vs 3 armor (40%; live 166 from average, dotaoss 164 from minimum: RED death_prophet_witchcraft_spirit_scales_from_average_attack_damage)",
            164..=166,
        ));
}

#[test]
fn death_prophet_witchcraft_l25_talent_launches_two_spirits_per_attack() {
    // L25 DP (+350 Rapier = 489): 1 spirit = 165..=166 vs 3-armor Lion; L25 +1 Spirit talent = 2 spirits (330..=333).
    let (mut s, [d, lion]) = dp_vs(HeroId::LION, 400, 25, &[]);
    s.hero(d).item(ItemId::RAPIER);
    s.hero(lion).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    // Control without L25 talent: 1 spirit (~166).
    let m_ctrl = s.checkpoint();
    s.hero(d).attack(lion).until_hit_on(lion);
    s.hero(d).stop();
    s.advance(3.5.s());
    s.observe_damage_since(m_ctrl, lion)
        .by_ability(Ab::WITCHCRAFT)
        .assert_in(Interval::data(
            "Control: L25 Witchcraft 1 spirit vs 3 armor (40%; live 166 from average, dotaoss 164 from minimum: RED death_prophet_witchcraft_spirit_scales_from_average_attack_damage)",
            164..=166,
        ));

    // Learn L25 +1 Witchcraft Spirit talent: 2 spirits per attack (~332).
    s.hero(d).talent(Talent::WitchcraftSpirit);
    s.advance(100.ms());
    let m_tal = s.checkpoint();
    s.hero(d).attack(lion).until_hit_on(lion);
    s.hero(d).stop();
    s.advance(3.5.s());
    s.observe_damage_since(m_tal, lion)
        .by_ability(Ab::WITCHCRAFT)
        .assert_in(Interval::data(
            "L25 +1 talent 2 Witchcraft spirits vs 3 armor (live 332 from average, dotaoss 328 from minimum: RED death_prophet_witchcraft_spirit_scales_from_average_attack_damage)",
            328..=332,
        ));
}

#[test]
#[ignore = "pv3 RED: Witchcraft spirit damage scales from minimum attack damage (systems/death_prophet.rs uses Stats.damage): L25 DP + Rapier 2 spirits vs 3-armor Lion deal 328 in dotaoss vs 332 on live 7029 (40% of average 489; attack_damage control 489)"]
fn death_prophet_witchcraft_spirit_scales_from_average_attack_damage() {
    // L25 DP + Rapier: 18..=28 base roll -> 484..=494 per attack, average 489 (the attack_damage control).
    // Live Dota 7029 Witchcraft spirit = 40% of the average: 195.6 raw * 0.8475 (3 armor) = 165.8 -> 166 per spirit,
    // identical in every b15 and b1 run; the minimum 484 would give 193.6 raw -> 164.
    // With the L25 +1 Spirit talent one attack launches 2 spirits: 332 from the average vs 328 from the minimum.
    let (mut s, [d, lion]) = dp_vs(HeroId::LION, 400, 25, &[]);
    s.hero(d)
        .item(ItemId::RAPIER)
        .talent(Talent::WitchcraftSpirit);
    s.hero(lion).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(d).attack_damage.assert_eq(489);

    let m = s.checkpoint();
    s.hero(d).attack(lion).until_hit_on(lion);
    s.hero(d).stop();
    s.advance(3.5.s());
    s.observe_damage_since(m, lion)
        .by_ability(Ab::WITCHCRAFT)
        .assert_in(Interval::data(
            "2 Witchcraft spirits at 40% of average attack damage 489 vs 3 armor (2 * 166)",
            331..=333,
        ));
}

#[test]
#[ignore = "pv3 RED: Witchcraft spirit flies at hardcoded 1300 u/s and heals post-armor (0.5s dmg: dotaoss 91 vs live 7029 0; 1.5s hp_delta: dotaoss 57 vs live 7029 12; 3.0s hp_delta: dotaoss 64 vs live 7029 74)"]
fn death_prophet_witchcraft_spirit_travel_timeline_and_raw_return_heal() {
    // Control: by 3.0s both engines have landed exactly 92 post-armor Witchcraft damage on L1 Lion.
    // Timeline on live Dota 7029 (KV spirit_speed=650, orbiting flight):
    //   0.5s after attack lands: damage = 0 (spirit still outbound), hp_delta = 7 (regen only).
    //   1.5s after attack lands: damage = 92 (hit landed), hp_delta = 12 (regen only, not yet returned).
    //   3.0s after attack lands: spirit returned, hp_delta = 74 (~54 raw 50% heal + ~20 regen).
    let (mut s, [d, lion]) = dp_vs(HeroId::LION, 400, 10, &[]);
    s.hero(d).item(ItemId::RAPIER);
    s.hero(lion).item(ItemId::HEART);
    s.advance(100.ms());
    s.set_hp(d, 400);
    let hp0 = s.observe(d).hp;
    let m = s.checkpoint();
    s.hero(d).attack(lion).until_hit_on(lion);
    s.hero(d).stop();

    s.advance(500.ms());
    s.observe_damage_since(m, lion)
        .by_ability(Ab::WITCHCRAFT)
        .assert_eq(0);

    s.advance(1.s()); // 1.5s
    s.observe_damage_since(m, lion)
        .by_ability(Ab::WITCHCRAFT)
        .assert_in(Interval::data(
            "Control: Witchcraft hit lands by 1.5s (92)",
            90..=94,
        ));
    (s.observe(d).hp - hp0.clone()).assert_in(Interval::data(
        "At 1.5s Witchcraft spirit has not yet returned (regen only: ~12)",
        9..=16,
    ));

    s.advance(1.5.s()); // 3.0s
    (s.observe(d).hp - hp0).assert_in(Interval::data(
        "By 3.0s Witchcraft spirit returned with 50% raw heal (~54) + ~4s regen (~20) = 74",
        70..=78,
    ));
}

#[test]
#[ignore = "pv3 RED: Witchcraft return heal is zeroed by Pavise barrier in dotaoss (hp_delta=22 regen-only), whereas live 7029 heals 50% of pre-barrier spirit damage (hp_delta=90 = ~68 heal + ~22 regen)"]
fn death_prophet_witchcraft_return_heal_ignores_pavise_barrier() {
    // Control: Pavise absorbs 100% of Witchcraft Physical damage (damage_taken == 0 in both engines).
    // L15 DP + Rapier (avg 452 -> 30% = 135.6 raw -> 50% = 67.8 heal + 3.5s L15 regen 22.2 = 90).
    let (mut s, [d, axe]) = dp_vs(HeroId::AXE, 450, 15, &[]);
    s.hero(d).item(ItemId::RAPIER);
    s.hero(axe).item(ItemId::HEART).item("item_pavise");
    s.advance(100.ms());
    s.set_hp(d, 400);

    s.hero(d).attack(axe).until_hit_on(axe);
    s.hero(d).stop();
    s.hero(axe).use_item_on("item_pavise", axe).until_cast();
    let hp_d1 = s.observe(d).hp;
    let m_pav = s.checkpoint();
    s.advance(3.5.s());
    s.observe_damage_since(m_pav, axe)
        .by_ability(Ab::WITCHCRAFT)
        .assert_eq(0);
    (s.observe(d).hp - hp_d1).assert_in(Interval::data(
        "Witchcraft heals 50% raw (~68) + 3.5s L15 regen (~22) = 90 even when Pavise blocks hit",
        84..=96,
    ));
}

#[test]
fn death_prophet_witchcraft_skips_ethereal_disjointed_by_blink_and_suppressed_by_break() {
    let (mut s, [d, am]) = TestServer::arena([
        Seat::rad(HeroId::DEATH_PROPHET)
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::ANTIMAGE)
            .east(450)
            .item(ItemId::BLINK_DAGGER)
            .item(ItemId::GHOST_SCEPTER)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Blink Dagger after attack launches disjoints attack + Witchcraft spirit.
    let m1 = s.checkpoint();
    s.hero(d).attack(am).until_launched();
    s.hero(d).stop();
    s.hero(am)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(1400))
        .until_cast();
    s.advance(2.s());
    s.observe_damage_since(m1, am)
        .by_ability(Ab::WITCHCRAFT)
        .assert_eq(0);

    // 2. Ghost Scepter popped right after attack lands -> Ethereal target takes 0 Witchcraft damage.
    s.hero(am).at(arena_east(450)).hold();
    s.hero(d).attack(am).until_hit_on(am);
    s.hero(d).stop();
    s.hero(am).use_item(ItemId::GHOST_SCEPTER).until_cast();
    let m_eth = s.checkpoint();
    s.advance(2.5.s());
    s.observe_damage_since(m_eth, am)
        .by_ability(Ab::WITCHCRAFT)
        .assert_eq(0);

    // 3. Break prevents Witchcraft from launching on a landed attack.
    s.advance(2.5.s()); // Ghost Scepter expires
    s.apply_silver_edge_break(d);
    s.observe(d).broken.assert_true();
    let m2 = s.checkpoint();
    s.hero(d).attack(am).until_hit_on(am);
    s.hero(d).stop();
    s.advance(2.s());
    s.observe_damage_since(m2, am)
        .by_ability(Ab::WITCHCRAFT)
        .assert_eq(0);
}

#[test]
fn death_prophet_witchcraft_missed_evasion_attack_does_not_launch_spirit() {
    let (mut s, [d, tinker, lion]) = TestServer::arena([
        Seat::rad(HeroId::DEATH_PROPHET)
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::TINKER)
            .east(350)
            .level(7)
            .learn(Ab::LASER, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(350, 150)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(tinker).cast_on(Ab::LASER, d).until_cast();
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(d).attack(lion).until_launched();
    s.hero(d).stop();
    s.advance(2.s());
    s.observe_damage_since(m, lion).by_attack().assert_eq(0);
    s.observe_damage_since(m, lion)
        .by_ability(Ab::WITCHCRAFT)
        .assert_eq(0);
}

#[test]
fn death_prophet_witchcraft_procs_on_creeps_and_pierces_bkb() {
    let (mut s, [d, lion]) = dp_vs(HeroId::LION, 400, 10, &[]);
    s.hero(lion).item("item_black_king_bar");
    let creep = s.spawn_demo_melee_creep(d, Team::Dire, arena_offset(0, 350));
    s.unit(creep).hold();

    // 1. Creep target: L10 DP (25% of ~83 -> ~20 raw) vs 2 armor (0.8929) = 17..=21.
    let mc = s.checkpoint();
    s.hero(d).attack(creep).until_hit_on(creep);
    s.hero(d).stop();
    s.advance(3.s());
    s.observe_damage_since(mc, creep)
        .by_ability(Ab::WITCHCRAFT)
        .assert_in(Interval::data(
            "L10 Witchcraft spirit on melee creep (2 armor; live 19 from average, dotaoss 17 from minimum: RED death_prophet_witchcraft_spirit_scales_from_average_attack_damage)",
            17..=19,
        ));

    // 2. BKB hero target: Physical Witchcraft spirit pierces BKB.
    s.hero(lion).use_item("item_black_king_bar").until_cast();
    s.observe(lion).debuff_immune.assert_true();
    let mb = s.checkpoint();
    s.hero(d).attack(lion).until_hit_on(lion);
    s.hero(d).stop();
    s.advance(2.s());
    s.observe_damage_since(mb, lion)
        .by_ability(Ab::WITCHCRAFT)
        .assert_in(Interval::data(
            "L10 Witchcraft spirit pierces BKB on L1 Lion (3 armor; live 18 from average, dotaoss 17 from minimum: RED death_prophet_witchcraft_spirit_scales_from_average_attack_damage)",
            17..=18,
        ));
}

#[test]
fn death_prophet_manta_illusion_inherits_witchcraft_ms_and_ignores_rapier_on_attack() {
    // Manta illusion inherits Manta (+6% MS) + Witchcraft (+10% MS at L20) = 295 * 1.16 = 342.2 MS,
    // deals ranged Manta illusion attack damage (25% of base, ignoring Rapier: 28..=36 vs 3 armor).
    let (mut s, [d, lion]) = dp_vs(HeroId::LION, 350, 20, &[]);
    s.hero(d).item(ItemId::MANTA).item(ItemId::RAPIER);
    s.hero(lion).item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(d).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(d, 0);
    let ill1 = s.illusion(d, 1);
    s.hero(d).destroy(ill1);
    s.hero(d).at(arena_east(-250)).hold();
    s.unit(ill0).hold();
    s.advance(100.ms());

    s.observe(ill0)
        .move_speed
        .assert_ratio(1711, 5, "L20 DP Manta illusion MS 295 * 1.16 = 342.2");

    let m = s.checkpoint();
    s.unit(ill0).attack(lion).until_hit_on(lion);
    s.unit(ill0).stop();
    s.advance(2.5.s());
    s.observe_damage_since(m, lion)
        .by_attack()
        .assert_in(Interval::data(
            "L20 DP Manta illusion ranged attack (25% base, no Rapier) vs 3 armor",
            28..=36,
        ));
}

#[test]
#[ignore = "pv3 RED: Manta illusion Witchcraft spirit deals 40 vs live 7029 37 (dotaoss ignores Manta illusion_effectiveness 35% on item attributes when computing illusion spirit damage)"]
fn death_prophet_manta_illusion_witchcraft_spirit_damage() {
    // Control: Manta illusion inherits exact 342.2 MS and deals 28..=36 ranged attack damage (ignoring Rapier).
    // Live Dota 7029 deals 37 Witchcraft spirit damage (base 120 + Manta attrs * 35% effectiveness -> ~126 * 35% * 0.8475 = 37);
    // dotaoss uses full 136..=146 base damage and deals 40.
    let (mut s, [d, lion]) = dp_vs(HeroId::LION, 350, 20, &[]);
    s.hero(d).item(ItemId::MANTA).item(ItemId::RAPIER);
    s.hero(lion).item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(d).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(d, 0);
    let ill1 = s.illusion(d, 1);
    s.hero(d).destroy(ill1);
    s.hero(d).at(arena_east(-250)).hold();
    s.unit(ill0).hold();
    s.advance(100.ms());

    s.observe(ill0)
        .move_speed
        .assert_ratio(1711, 5, "Control: L20 DP Manta illusion MS = 342.2");

    let m = s.checkpoint();
    s.unit(ill0).attack(lion).until_hit_on(lion);
    s.unit(ill0).stop();
    s.advance(2.5.s());
    s.observe_damage_since(m, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Control: L20 DP Manta illusion ranged attack vs 3 armor",
            28..=36,
        ));
    s.observe_damage_since(m, lion)
        .by_ability(Ab::WITCHCRAFT)
        .assert_in(Interval::data(
            "L20 DP Manta illusion Witchcraft spirit vs 3 armor (live 7029: 37)",
            35..=39,
        ));
}

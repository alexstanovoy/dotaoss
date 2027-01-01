//! Comprehensive Dota 7.42a (`build 7029`) black-box E2E tests for Lifestealer
//! (`npc_dota_hero_life_stealer`):
//! - Base stats, level growth, Innate Ghoul Frenzy (+4 AS/level, 0% passive MS, Break), L10 talents
//! - Q — Rage (ranks 1..4 mana/CD/MS/duration/+80% MR/Debuff Immunity, basic dispel, L25L, Root/Silence/Nullifier)
//! - W — Open Wounds (ranks 1..4 range/CD/lifesteal, 7s slow decay timeline, L15L/L20L, dispel/BKB/Linken's/Lotus/Blade Mail/status resist)
//! - E — Feast (ranks 1..4 + L25R max-HP physical damage & pre-mitigation heal, BKB pierce, Break, permanent HP, allied creep deny)
//! - R — Infest + Consume (allied hero ranks 1..3, regen, L15R/L20R, Gleipnir, basic dispel, creep/neutral/ancient/golem takeover & drain, Shard exit Open Wounds + Infest DoT, Scepter enemy hero)

mod dotaoss_only;

use dotaoss_core::NeutralKind;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, HeroId as Hero, StatusFlags as Sf,
    Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east, fixed,
};

use dotaoss_scenarios::helpers::{arena_passive, dire, rad};

// =============================================================================
// 1. Base Stats, Level Growth, Ghoul Frenzy Innate, and L10 Talents
// =============================================================================

#[test]
fn lifestealer_base_stats_level_growth_ghoul_frenzy_and_l10_talents() {
    let (mut s, [ls, ls_l10r, foe]) = arena_passive([
        Seat::rad(Hero::LIFE_STEALER).level(1),
        Seat::rad(Hero::LIFE_STEALER).east(-200).level(10),
        Seat::dire(Hero::LINA).east(350).level(1),
    ]);

    // L1 exact build 7029 numbers: STR 23 (660 HP), AGI 15 (3.5 armor),
    // INT 15 (255 mana), MS 320, base damage 46..52.
    s.observe(ls).max_hp.assert_eq(660);
    s.observe(ls).max_mana.assert_eq(255);
    s.observe(ls).move_speed.assert_eq(fixed!(320));
    s.observe(ls).armor.assert_in(Interval::data(
        "L1 armor 1 + 15/6 = 3.5",
        Fixed::from_ratio(345, 100)..=Fixed::from_ratio(355, 100),
    ));
    s.observe(ls)
        .attack_damage
        .assert_in(Interval::data("L1 base attack damage 46..52", 46..=52));

    // L10 growth: STR 44.6 (floor 44 -> 1080 HP), AGI 32.1 (6.35 armor),
    // INT 31.2 (floor 31 -> 447 mana), MS stays 320 (0% passive MS from Ghoul Frenzy).
    s.hero(ls).level(10);
    s.observe(ls).max_hp.assert_eq(1080);
    s.observe(ls).max_mana.assert_eq(447);
    s.observe(ls).move_speed.assert_eq(fixed!(320));
    s.observe(ls).armor.assert_in(Interval::data(
        "L10 armor 1 + 32.1/6 = 6.35",
        Fixed::from_ratio(630, 100)..=Fixed::from_ratio(640, 100),
    ));

    // L20: Ghoul Frenzy grants +80 AS (20*4) and 0% passive MS; Break disables the +80 AS.
    // L20 LS (without attribute bonus): STR 68.6 (1560 HP), INT 49.2 (663 mana).
    s.hero(ls).level(20).at(arena_east(250));
    s.hero(foe)
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    s.observe(ls).max_hp.assert_eq(1560);
    s.observe(ls).max_mana.assert_eq(663);
    s.observe(ls).move_speed.assert_eq(fixed!(320));

    let m_unbroken = s.checkpoint();
    s.hero(ls).attack(foe);
    s.advance(2500.ms());
    s.hero(ls).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_unbroken, foe)
        .assert_in(Interval::data("L20 unbroken 4 hits in 2.5s", 275..=400));

    // Apply Break with Silver Edge -> drops +80 Ghoul Frenzy AS (and applies 37.5% slow -> 200 MS).
    s.hero(foe)
        .item("item_silver_edge")
        .use_item("item_silver_edge")
        .until_effect(foe, Ef::SILVER_EDGE_INVIS);
    s.hero(foe).attack(ls);
    s.wait_status(ls, Sf::BROKEN);
    s.hero(foe).stop();
    s.observe(ls).move_speed.assert_eq(fixed!(200));

    let m_broken = s.checkpoint();
    s.hero(ls).attack(foe);
    s.advance(2500.ms());
    s.hero(ls).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_broken, foe)
        .assert_in(Interval::data("L20 broken 2-3 hits in 2.5s", 145..=270));
    s.wait_status_end(ls, Sf::BROKEN);
    s.observe(ls).move_speed.assert_eq(fixed!(320));

    // L10L (+15 MS -> 335) on ls, and L10R (+4 all stats -> +80 HP, +48 mana) on ls_l10r.
    s.hero(ls).talent("special_bonus_movement_speed_15");
    s.hero(ls_l10r).talent("special_bonus_all_stats_4");
    s.advance(100.ms());
    s.observe(ls).move_speed.assert_eq(fixed!(335));
    s.observe(ls_l10r).max_hp.assert_eq(1160);
    s.observe(ls_l10r).max_mana.assert_eq(495);
}

// =============================================================================
// 2. Q — Rage
// =============================================================================

#[test]
fn lifestealer_rage_rank_sweep_dispel_mr_ms_l25l_and_interactions() {
    let (mut s, [ls, lich, cm, lina]) = arena_passive([
        Seat::rad(Hero::LIFE_STEALER).level(25),
        dire(Hero::LICH, 250, 7, &[(Ab::FROST_BLAST, 4)]),
        dire(Hero::CRYSTAL_MAIDEN, 400, 7, &[(Ab::FROSTBITE, 4)]),
        dire(Hero::LINA, 550, 7, &[(Ab::DRAGON_SLAVE, 4)]),
    ]);

    // Control: R4 Dragon Slave (245 magical) vs un-Raged L25 LS (INT 58.2 -> 32.275% MR -> ~166 dmg).
    let m_ctrl = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(0))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_ctrl, ls).assert_in(Interval::data(
        "Dragon Slave R4 vs L25 base MR (~166)",
        160..=174,
    ));

    // R1..R4: mana (80/100/120/140 from 771 max), CD (21/20/19/18s), MS (+6/9/12/15%),
    // +80% multiplicative MR (86.45% total -> Dragon Slave deals ~33 dmg), Debuff Immunity, duration (3/4/5/6s).
    let ranks: [(i32, u64, i32, u64); 4] = [
        (80, 21, 339, 3000),
        (100, 20, 349, 4000),
        (120, 19, 358, 5000),
        (140, 18, 368, 6000),
    ];
    for (mana_cost, cd_s, ms_approx, dur_ms) in ranks {
        s.hero(ls).learn_ability_order(Ab::RAGE);
        s.hero(ls).refresh_hero(true, true);
        s.hero(ls).cast(Ab::RAGE).until_effect(ls, Ef::RAGE);

        s.observe(ls).mana.assert_in(Interval::data(
            "Rage mana cost",
            (771 - mana_cost - 3)..=(771 - mana_cost + 6),
        ));
        s.observe(ls).debuff_immune.assert_true();
        s.observe(ls).move_speed.assert_in(Interval::data(
            "Rage bonus MS",
            Fixed::from_int(ms_approx - 1)..=Fixed::from_int(ms_approx + 1),
        ));
        s.observe(ls)
            .ability(Ab::RAGE)
            .cooldown
            .assert_in(Interval::data(
                "Rage CD",
                ((cd_s - 1) * 1000).ms()..=(cd_s * 1000).ms(),
            ));

        if mana_cost == 140 {
            s.hero(lina).refresh_hero(true, true);
            let m_mr = s.checkpoint();
            s.hero(lina)
                .cast_on(Ab::DRAGON_SLAVE, arena_east(0))
                .until_cast();
            s.advance(600.ms());
            s.observe_damage_since(m_mr, ls).assert_in(Interval::data(
                "Rage +80% multiplicative MR vs Dragon Slave (~33)",
                30..=38,
            ));
            s.advance(4400.ms());
            s.observe(ls).has_effect(Ef::RAGE).assert_true();
            s.advance(1100.ms());
        } else {
            s.advance((dur_ms - 350).ms());
            s.observe(ls).has_effect(Ef::RAGE).assert_true();
            s.advance(650.ms());
        }
        s.observe(ls).has_effect(Ef::RAGE).assert_false();
        s.observe(ls).move_speed.assert_eq(fixed!(320));
    }

    // Basic dispel on cast (clears Lich Frost Blast & CM Frostbite root — castable while Rooted).
    s.hero(ls).refresh_hero(true, true);
    s.hero(lich)
        .cast_on(Ab::FROST_BLAST, ls)
        .until_effect(ls, Ef::LICH_FROSTNOVA_SLOW);
    s.hero(cm)
        .cast_on(Ab::FROSTBITE, ls)
        .until_effect(ls, Ef::FROSTBITE);
    s.observe(ls).rooted.assert_true();

    s.hero(ls).cast(Ab::RAGE).until_effect(ls, Ef::RAGE);
    s.observe(ls)
        .has_effect(Ef::LICH_FROSTNOVA_SLOW)
        .assert_false();
    s.observe(ls).has_effect(Ef::FROSTBITE).assert_false();
    s.observe(ls).rooted.assert_false();

    // Undispellable by enemy Nullifier.
    s.hero(lich)
        .item("item_nullifier")
        .use_item_on("item_nullifier", ls);
    s.advance(500.ms());
    s.observe(ls).has_effect(Ef::RAGE).assert_true();
    s.wait_effect_end(ls, Ef::RAGE);

    // L25L (+1s Rage duration -> 7.0s).
    s.hero(ls)
        .talent("special_bonus_unique_lifestealer")
        .refresh_hero(true, true)
        .cast(Ab::RAGE)
        .until_effect(ls, Ef::RAGE);
    s.advance(6400.ms());
    s.observe(ls).has_effect(Ef::RAGE).assert_true();
    s.advance(950.ms());
    s.observe(ls).has_effect(Ef::RAGE).assert_false();

    // Silence (Orchid) blocks Rage.
    s.hero(lich)
        .item("item_orchid")
        .use_item_on("item_orchid", ls);
    s.wait_status(ls, Sf::SILENCED);
    s.hero(ls).refresh_hero(true, true);
    s.hero(ls).try_cast(Ab::RAGE).allow_rejected();
    s.advance(200.ms());
    s.observe(ls).has_effect(Ef::RAGE).assert_false();
}

// =============================================================================
// 3. W — Open Wounds
// =============================================================================

#[test]
fn lifestealer_open_wounds_rank_sweep_decay_timeline_and_talents() {
    let (mut s, [ls, ally, foe]) = arena_passive([
        Seat::rad(Hero::LIFE_STEALER).level(20),
        Seat::rad(Hero::LINA)
            .east(180)
            .level(7)
            .skills(&[(Ab::DRAGON_SLAVE, 4)]),
        Seat::dire(Hero::LINA).east(300).level(1),
    ]);
    s.hero(foe)
        .item("item_vitality_booster")
        .item("item_vitality_booster");

    // R1..R4: cast range (300/400/500/600), mana (90 from 663 max -> 573), CD (30/25/20/15s),
    // and allied spell lifesteal (20/30/40/50% of R4 Dragon Slave = 245 * 0.715 = 175 dmg).
    // Ally L7 Lina max HP = 900 -> set_pools(40, 100) = 360 HP.
    let ranks: [(i32, u64, i32); 4] = [
        (300, 30, 35), // 20% of 176 = 35
        (400, 25, 53), // 30% of 176 = 53
        (500, 20, 70), // 40% of 176 = 70
        (600, 15, 88), // 50% of 176 = 88
    ];
    for (range, cd_s, want_heal) in ranks {
        s.hero(ls).learn_ability_order(Ab::OPEN_WOUNDS);
        s.hero(ls).refresh_hero(true, true);
        s.hero(foe).at(arena_east(range - 20)).set_pools(100, 100);
        s.hero(ls)
            .cast_on(Ab::OPEN_WOUNDS, foe)
            .until_effect(foe, Ef::OPEN_WOUNDS);
        s.observe(ls)
            .mana
            .assert_in(Interval::data("Open Wounds 90 mana", 570..=578));
        s.observe(ls)
            .ability(Ab::OPEN_WOUNDS)
            .cooldown
            .assert_in(Interval::data(
                "Open Wounds CD",
                ((cd_s - 1) * 1000).ms()..=(cd_s * 1000).ms(),
            ));

        s.hero(ally).refresh_hero(true, true).set_pools(40, 100);
        let m = s.checkpoint();
        s.hero(ally)
            .cast_on(Ab::DRAGON_SLAVE, arena_east(range - 20))
            .until_cast();
        s.advance(550.ms());
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Dragon Slave R4 on L1 Lina (~176)",
            172..=182,
        ));
        s.observe(ally).hp.assert_in(Interval::data(
            "Open Wounds allied spell lifesteal",
            (360 + want_heal - 4)..=(360 + want_heal + 8),
        ));
        s.wait_effect_end(foe, Ef::OPEN_WOUNDS);
    }

    // Exact 7s decaying slow timeline on L1 Lina (base MS 290):
    // Steps: -50, -50, -40, -30, -20, -10, -10 -> 145, 145, 174, 203, 232, 261, 261 -> 290.
    s.hero(ls).refresh_hero(true, true);
    s.hero(foe).at(arena_east(300)).set_pools(100, 100);
    s.hero(ls)
        .cast_on(Ab::OPEN_WOUNDS, foe)
        .until_effect(foe, Ef::OPEN_WOUNDS);
    let expected_ms = [145, 145, 174, 203, 232, 261, 261];
    s.advance(400.ms());
    for (sec, &want) in expected_ms.iter().enumerate() {
        s.observe(foe).move_speed.assert_in(Interval::data(
            "Open Wounds slow decay step",
            Fixed::from_int(want - 2)..=Fixed::from_int(want + 2),
        ));
        if sec + 1 < expected_ms.len() {
            s.advance(1000.ms());
        }
    }
    s.advance(900.ms());
    s.observe(foe).has_effect(Ef::OPEN_WOUNDS).assert_false();
    s.observe(foe).move_speed.assert_eq(fixed!(290));

    // L20L (+25% heal -> 75% spell lifesteal = +132 HP on 176 Dragon Slave)
    // and L15L (+50 AS on target for allied attackers).
    s.hero(ls)
        .talent("special_bonus_unique_lifestealer_4")
        .talent("special_bonus_unique_lifestealer_6")
        .refresh_hero(true, true);
    s.hero(foe)
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .set_pools(100, 100);
    s.hero(ally).at(arena_east(150)).refresh_hero(true, true);

    // Control: L7 Lina attacks over 3.8s without Open Wounds (~3 hits = ~150..220 dmg).
    let m_ctrl = s.checkpoint();
    s.hero(ally).attack(foe);
    s.advance(3800.ms());
    s.hero(ally).stop();
    s.advance(250.ms());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "L7 Lina without L15L Open Wounds",
            140..=230,
        ));

    // Apply Open Wounds -> check 75% spell lifesteal + higher attack damage from L15L +50 AS.
    s.hero(foe).set_pools(100, 100);
    s.hero(ls)
        .cast_on(Ab::OPEN_WOUNDS, foe)
        .until_effect(foe, Ef::OPEN_WOUNDS);
    s.hero(ally).set_pools(40, 100);
    let m_sp = s.checkpoint();
    s.hero(ally)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(300))
        .until_cast();
    s.advance(550.ms());
    s.observe_damage_since(m_sp, foe)
        .assert_in(Interval::data("Dragon Slave R4", 172..=182));
    s.observe(ally).hp.assert_in(Interval::data(
        "L20L 75% Open Wounds spell lifesteal (+132)",
        (360 + 128)..=(360 + 142),
    ));

    let m_ow = s.checkpoint();
    s.hero(ally).attack(foe);
    s.advance(3800.ms());
    s.hero(ally).stop();
    s.advance(250.ms());
    s.observe_damage_since(m_ow, foe).assert_in(Interval::data(
        "L7 Lina with L15L +50 AS Open Wounds",
        310..=460,
    ));
}

#[test]
fn lifestealer_open_wounds_dispels_bkb_linkens_lotus_status_resist_and_blade_mail() {
    let (mut s, [ls, foe]) = arena_passive([
        rad(Hero::LIFE_STEALER, 10, &[(Ab::OPEN_WOUNDS, 4)]),
        Seat::dire(Hero::LINA).east(300).level(1),
    ]);

    // Linken's Sphere blocks Open Wounds.
    s.hero(foe).item("item_sphere");
    s.hero(ls).cast_on(Ab::OPEN_WOUNDS, foe).until_cast();
    s.advance(150.ms());
    s.observe(foe).has_effect(Ef::OPEN_WOUNDS).assert_false();

    // Lotus Orb basic-dispels existing Open Wounds AND reflects new cast onto Lifestealer.
    s.hero(ls).refresh_hero(true, true);
    s.hero(ls)
        .cast_on(Ab::OPEN_WOUNDS, foe)
        .until_effect(foe, Ef::OPEN_WOUNDS);
    s.activate_lotus(foe);
    s.observe(foe).has_effect(Ef::OPEN_WOUNDS).assert_false();

    s.hero(ls).refresh_hero(true, true);
    s.hero(ls)
        .cast_on(Ab::OPEN_WOUNDS, foe)
        .until_effect(foe, Ef::OPEN_WOUNDS);
    s.observe(ls).has_effect(Ef::OPEN_WOUNDS).assert_true();
    s.wait_effect_end(foe, Ef::OPEN_WOUNDS);
    s.wait_effect_end(ls, Ef::OPEN_WOUNDS);

    // Status resistance (Sange and Yasha: 20% SR -> 7s * 0.8 = 5.6s; +25% slow resist + +10% MS):
    // First step is still the full -50% base step -> 217.5 MS after SnY slow resist & MS bonus.
    s.hero(ls).refresh_hero(true, true);
    s.hero(foe).item("item_sange_and_yasha").set_pools(100, 100);
    s.hero(ls)
        .cast_on(Ab::OPEN_WOUNDS, foe)
        .until_effect(foe, Ef::OPEN_WOUNDS);
    s.advance(200.ms());
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Open Wounds starts at -50% step through SnY status+slow resist (217.5)",
        Fixed::from_ratio(2165, 10)..=Fixed::from_ratio(2185, 10),
    ));
    s.advance(5100.ms());
    s.observe(foe).has_effect(Ef::OPEN_WOUNDS).assert_true();
    s.advance(900.ms());
    s.observe(foe).has_effect(Ef::OPEN_WOUNDS).assert_false();

    // BKB blocks Open Wounds cast.
    s.hero(ls).refresh_hero(true, true);
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    s.wait_status(foe, Sf::DEBUFF_IMMUNE);
    s.hero(ls)
        .try_cast_on(Ab::OPEN_WOUNDS, foe)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(foe).has_effect(Ef::OPEN_WOUNDS).assert_false();
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);

    // Blade Mail reflected damage does NOT heal via Open Wounds.
    s.hero(ls).at(arena_east(220)).refresh_hero(true, true);
    s.hero(foe)
        .item("item_blade_mail")
        .item("item_vitality_booster")
        .refresh_hero(true, true);
    s.activate_lotus(foe);
    s.hero(ls)
        .cast_on(Ab::OPEN_WOUNDS, foe)
        .until_effect(ls, Ef::OPEN_WOUNDS);
    s.hero(foe).set_pools(60, 100);
    s.hero(foe)
        .use_item("item_blade_mail")
        .until_effect(foe, Ef::BLADE_MAIL_REFLECT);
    let m_bm = s.checkpoint();
    s.hero(ls).attack(foe).until_hit_on(foe);
    s.hero(ls).stop();
    s.advance(150.ms());
    s.observe_damage_since(m_bm, ls)
        .assert_in(Interval::data("Blade Mail reflected hit to LS", 25..=110));
    s.observe_damage_since(m_bm, foe)
        .assert_in(Interval::data("LS attack on armored foe", 24..=36));
}

// =============================================================================
// 4. E — Feast
// =============================================================================

#[test]
fn lifestealer_feast_rank_sweep_l25r_and_permanent_hp() {
    let (mut s, [ls, foe]) = arena_passive([
        Seat::rad(Hero::LIFE_STEALER).level(25),
        Seat::dire(Hero::LINA).east(120).level(1),
    ]);
    // 2x Platemail (+20 armor -> 23.5 armor, phys mult 0.4149) + 4x Vitality Booster (1620 max HP):
    // L25 LS: 1800 max HP (set_pools(50, 100) = 900 HP), base dmg 103..109 (avg 106).
    // R1..R4 (1.45/2.05/2.65/3.25%) + L25R (4.25%):
    //   Pre-mitigation heal: 23.5 / 33.2 / 42.9 / 52.6 / 68.8 HP -> 924..930 / 934..941 / 944..951 / 953..961 / 969..977
    //   Post-armor dmg:      54 / 58 / 61 / 66 / 72
    s.hero(foe)
        .item("item_platemail")
        .item("item_platemail")
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    s.observe(foe).max_hp.assert_eq(1620);

    let ranks: [(i32, i32); 4] = [(54, 24), (58, 33), (62, 43), (66, 53)];
    for (want_dmg, want_heal) in ranks {
        s.hero(ls).learn_ability_order(Ab::FEAST);
        s.hero(foe).set_pools(100, 100);
        s.hero(ls).set_pools(50, 100);
        let m = s.checkpoint();
        s.hero(ls).attack(foe).until_hit_on(foe);
        s.hero(ls).stop();
        s.advance(100.ms());
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Feast physical attack + max-HP bonus dmg through 23.5 armor",
            (want_dmg - 5)..=(want_dmg + 5),
        ));
        s.observe(ls).hp.assert_in(Interval::data(
            "Feast pre-mitigation max-HP heal",
            (900 + want_heal - 2)..=(900 + want_heal + 7),
        ));
    }

    // L25R (+1% Feast -> 4.25% of 1620 = 68.85 heal -> ~973 HP, ~72 dmg).
    s.hero(ls).talent("special_bonus_unique_lifestealer_3");
    s.hero(foe).set_pools(100, 100);
    s.hero(ls).set_pools(50, 100);
    let m_tal = s.checkpoint();
    s.hero(ls).attack(foe).until_hit_on(foe);
    s.hero(ls).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_tal, foe)
        .assert_in(Interval::data("Feast L25R dmg (~72)", 67..=78));
    s.observe(ls).hp.assert_in(Interval::data(
        "Feast L25R pre-mitigation heal (~973)",
        968..=978,
    ));

    // Permanent max HP: +1 per enemy creep kill (1800 -> 1801), +10 per enemy hero kill (1801 -> 1811).
    let creep = s.spawn_demo_melee_creep(ls, Team::Dire, arena_east(-100));
    s.advance(100.ms());
    s.hero(ls).damage_on(creep, 500, Dk::Pure);
    s.hero(ls).attack(creep).until_death_of(creep);
    s.advance(100.ms());
    s.observe(ls).max_hp.assert_eq(1801);

    s.hero(foe).set_pools(1, 100);
    s.hero(ls).attack(foe).until_death_of(foe);
    s.advance(100.ms());
    s.observe(ls).max_hp.assert_eq(1811);
}

#[test]
fn lifestealer_feast_bkb_pierce_break_and_allied_creep_deny_threshold() {
    let (mut s, [ls, foe]) = arena_passive([
        rad(Hero::LIFE_STEALER, 10, &[(Ab::FEAST, 4)]),
        Seat::dire(Hero::LINA).east(120).level(1),
    ]);
    // 2x Platemail (23.5 armor, mult 0.4149) + 2x Vitality Booster (1120 max HP).
    // L10 LS: 1080 max HP (set_pools(50, 100) = 540 HP), base dmg 67..73 (avg 70).
    s.hero(foe)
        .item("item_platemail")
        .item("item_platemail")
        .item("item_vitality_booster")
        .item("item_vitality_booster");

    // 1. Pierces BKB: with BKB foe max HP = 1320; Feast 3.25% = 42.9 heal, dmg = (70+42.9)*0.4149 = 47.
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    s.wait_status(foe, Sf::DEBUFF_IMMUNE);
    s.hero(foe).set_pools(100, 100);
    s.hero(ls).set_pools(50, 100);
    let m_bkb = s.checkpoint();
    s.hero(ls).attack(foe).until_hit_on(foe);
    s.hero(ls).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_bkb, foe)
        .assert_in(Interval::data("Feast pierces BKB dmg", 42..=52));
    s.observe(ls)
        .hp
        .assert_in(Interval::data("Feast pierces BKB heal (+43)", 580..=588));
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);

    // 2. Break (Silver Edge) disables Feast bonus damage & heal (base 70*0.4149 = 29 dmg, 0 heal).
    s.hero(foe)
        .item("item_silver_edge")
        .use_item("item_silver_edge")
        .until_effect(foe, Ef::SILVER_EDGE_INVIS);
    s.hero(foe).attack(ls);
    s.wait_status(ls, Sf::BROKEN);
    s.hero(foe).stop();
    s.advance(300.ms()); // let any ranged attack clear before resetting HP!
    s.hero(foe).set_pools(100, 100);
    s.hero(ls).set_pools(50, 100);
    let m_brk = s.checkpoint();
    s.hero(ls).attack(foe).until_hit_on(foe);
    s.hero(ls).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_brk, foe)
        .assert_in(Interval::data("Broken LS deals base dmg only", 25..=34));
    s.observe(ls)
        .hp
        .assert_in(Interval::data("Broken LS gets 0 Feast heal", 540..=545));
    s.wait_status_end(ls, Sf::BROKEN);

    // 3. Allied lane melee creep (550 max HP): above 50% HP cannot be denied; below 50% HP deniable & +1 permanent HP.
    let creep = s.spawn_demo_melee_creep(ls, Team::Radiant, arena_east(-100));
    s.advance(100.ms());
    s.hero(ls).damage_on(creep, 220, Dk::Pure); // 330 HP > 50%
    let m_hi = s.checkpoint();
    s.hero(ls).attack(creep);
    s.advance(800.ms());
    s.hero(ls).stop();
    s.observe_damage_since(m_hi, creep).assert_eq(0);

    s.hero(ls).damage_on(creep, 120, Dk::Pure); // 210 HP < 50%
    s.hero(ls).attack(creep).until_death_of(creep);
    s.advance(100.ms());
    s.observe(ls).max_hp.assert_eq(1081);
}

#[test]
fn lifestealer_feast_allied_creep_deny_heals_full_feast_strength() {
    let (mut s, [ls, _foe]) = arena_passive([
        rad(Hero::LIFE_STEALER, 10, &[(Ab::FEAST, 4)]),
        Seat::dire(Hero::LINA).east(1200).level(1),
    ]);
    // Control (PASS in both): enemy lane melee creep (550 HP) heals full 3.25% = 17.875 HP (540 -> ~560 HP).
    let enemy_creep = s.spawn_demo_melee_creep(ls, Team::Dire, arena_east(100));
    let ally_creep = s.spawn_demo_melee_creep(ls, Team::Radiant, arena_east(-100));
    s.advance(100.ms());

    s.hero(ls).set_pools(50, 100); // 540 HP
    s.hero(ls).attack(enemy_creep).until_hit_on(enemy_creep);
    s.hero(ls).stop();
    s.advance(100.ms());
    s.observe(ls).hp.assert_in(Interval::data(
        "Control: enemy creep Feast heals full 3.25% (~18 HP -> 556..564)",
        556..=564,
    ));

    // Allied lane creep below 50% HP: live Dota 7029 heals FULL 3.25% Feast strength (~18 HP -> 556..564),
    // while dotaoss halves the heal by creep_deny_percent (50% -> ~9 HP -> ~549 HP).
    s.hero(ls).damage_on(ally_creep, 340, Dk::Pure); // 210 HP < 50%
    s.hero(ls).set_pools(50, 100); // 540 HP
    s.hero(ls).attack(ally_creep).until_hit_on(ally_creep);
    s.hero(ls).stop();
    s.advance(100.ms());
    s.observe(ls).hp.assert_in(Interval::data(
        "Allied creep deny heals full Feast 3.25% (~18 HP -> 556..564) in Dota 7029",
        556..=564,
    ));
}

// =============================================================================
// 5. R — Infest + Consume (Allied Hero, Creeps, Ancients, Shard, Scepter)
// =============================================================================

#[test]
fn lifestealer_infest_ally_hero_rank_sweep_regen_talents_gleipnir_and_dispel() {
    let (mut s, [ls, ally, foe_near, foe_gleip, lich]) = arena_passive([
        Seat::rad(Hero::LIFE_STEALER).level(20),
        Seat::rad(Hero::SVEN).east(80).level(1), // L1 Sven: 680 HP, 325 MS
        Seat::dire(Hero::LINA).east(300).level(1),
        Seat::dire(Hero::LINA).east(720).level(1), // 640u from creep at east(80): outside 600u, inside 675u Gleipnir!
        dire(Hero::LICH, -350, 7, &[(Ab::FROST_BLAST, 4)]),
    ]);
    s.hero(foe_near).item("item_vitality_booster");
    s.hero(foe_gleip).item("item_vitality_booster");
    s.hero(lich)
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster");

    // R1..R3 sweep: mana (100/125/150 from 663 max -> 563/538/513), CD (80/65/50s),
    // ally bonus HP (+400/800/1200 -> 1080/1480/1880), ally bonus MS (+15/20/25% on 325 = 374/390/406),
    // Consume burst (150/275/400 * 0.715 = 107/197/286).
    let ranks: [(i32, u64, i32, i32, i32); 3] = [
        (100, 80, 1080, 374, 107),
        (125, 65, 1480, 390, 197),
        (150, 50, 1880, 406, 286),
    ];
    for (mana_cost, cd_s, ally_hp, ally_ms, burst_dmg) in ranks {
        s.hero(ls).learn_ability_order(Ab::INFEST);
        s.hero(ls).refresh_hero(true, true).at(arena_east(0));
        s.hero(ally).at(arena_east(80));
        s.hero(foe_near).set_pools(100, 100);
        s.hero(foe_gleip).set_pools(100, 100);

        s.hero(ls)
            .cast_on(Ab::INFEST, ally)
            .until_effect(ls, Ef::INFEST);
        s.observe(ls).invulnerable.assert_true();
        s.observe(ls).mana.assert_in(Interval::data(
            "Infest mana cost",
            (663 - mana_cost - 3)..=(663 - mana_cost + 6),
        ));
        s.observe(ls)
            .ability(Ab::INFEST)
            .cooldown
            .assert_in(Interval::data(
                "Infest CD",
                ((cd_s - 2) * 1000).ms()..=(cd_s * 1000).ms(),
            ));
        s.observe(ally).max_hp.assert_eq(ally_hp);
        s.observe(ally).move_speed.assert_in(Interval::data(
            "Infest ally bonus MS",
            Fixed::from_int(ally_ms - 2)..=Fixed::from_int(ally_ms + 2),
        ));

        let m = s.checkpoint();
        s.hero(ls).cast(Ab::CONSUME);
        s.wait_effect_end(ls, Ef::INFEST);
        s.advance(100.ms());
        s.observe_damage_since(m, foe_near)
            .assert_in(Interval::data(
                "Consume AoE magical burst",
                (burst_dmg - 4)..=(burst_dmg + 4),
            ));
        s.observe(ally).max_hp.assert_eq(680);
    }

    // Basic dispel on Infest cast (clears Lich Frost Blast; move LS west so AoE does not splash ally).
    s.hero(ls).refresh_hero(true, true).at(arena_east(-250));
    s.hero(ally).at(arena_east(120));
    s.hero(lich)
        .cast_on(Ab::FROST_BLAST, ls)
        .until_effect(ls, Ef::LICH_FROSTNOVA_SLOW);
    s.hero(ls).at(arena_east(40));
    s.hero(ls)
        .cast_on(Ab::INFEST, ally)
        .until_effect(ls, Ef::INFEST);
    s.observe(ls)
        .has_effect(Ef::LICH_FROSTNOVA_SLOW)
        .assert_false();
    s.hero(ls).cast(Ab::CONSUME);
    s.wait_effect_end(ls, Ef::INFEST);

    // Self-regen inside host at R3 (4%/s of 1560 HP = 62.4/s; in 2.0s from 624 -> ~764 HP).
    s.hero(ls)
        .refresh_hero(true, true)
        .at(arena_east(0))
        .set_pools(40, 100);
    s.hero(ally).at(arena_east(80));
    s.hero(ls)
        .cast_on(Ab::INFEST, ally)
        .until_effect(ls, Ef::INFEST);
    s.advance(2000.ms());
    s.observe(ls).hp.assert_in(Interval::data(
        "Infest R3 4%/s self-regen over 2s (624 -> ~764)",
        750..=780,
    ));
    s.hero(ls).cast(Ab::CONSUME);
    s.wait_effect_end(ls, Ef::INFEST);

    // L15R (+175 Consume dmg -> 575 * 0.715 = 411), L20R (+12% MS -> +37% = 445.25, +15% bonus HP -> 1380 -> 2060).
    s.hero(ls)
        .talent("special_bonus_unique_lifestealer_infest_damage")
        .talent("special_bonus_unique_lifestealer_infest_target_bonus")
        .refresh_hero(true, true)
        .at(arena_east(0));
    s.hero(ally).at(arena_east(80));
    s.hero(foe_near).set_pools(100, 100);
    s.hero(foe_gleip).set_pools(100, 100);

    s.hero(ls)
        .cast_on(Ab::INFEST, ally)
        .until_effect(ls, Ef::INFEST);
    s.observe(ally).max_hp.assert_eq(2060);
    s.observe(ally).move_speed.assert_in(Interval::data(
        "Infest L20R +37% ally MS",
        Fixed::from_int(443)..=Fixed::from_int(448),
    ));

    let m_tal = s.checkpoint();
    s.hero(ls).cast(Ab::CONSUME);
    s.wait_effect_end(ls, Ef::INFEST);
    s.advance(100.ms());
    s.observe_damage_since(m_tal, foe_near)
        .assert_in(Interval::data("Consume R3 + L15R 575 magical", 407..=417));

    // Gleipnir AoE radius test (600u base vs 675u Gleipnir) using a consumed creep at east(80)
    // so Lifestealer exits at exact east(80) (640u from foe_gleip at east(720)).
    s.hero(ally).at(arena_east(-200));
    s.hero(ls).refresh_hero(true, true).at(arena_east(0));
    s.hero(foe_gleip).set_pools(100, 100);
    let c_no_gleip = s.spawn_demo_melee_creep(ls, Team::Dire, arena_east(80));
    s.advance(100.ms());
    s.hero(ls)
        .cast_on(Ab::INFEST, c_no_gleip)
        .until_effect(ls, Ef::INFEST);
    let m_no_g = s.checkpoint();
    s.hero(ls).cast(Ab::CONSUME);
    s.wait_effect_end(ls, Ef::INFEST);
    s.advance(100.ms());
    s.observe_damage_since(m_no_g, foe_gleip).assert_eq(0);

    s.hero(ls)
        .item("item_gungir")
        .refresh_hero(true, true)
        .at(arena_east(0));
    let c_gleip = s.spawn_demo_melee_creep(ls, Team::Dire, arena_east(80));
    s.advance(100.ms());
    s.hero(ls)
        .cast_on(Ab::INFEST, c_gleip)
        .until_effect(ls, Ef::INFEST);
    let m_g = s.checkpoint();
    s.hero(ls).cast(Ab::CONSUME);
    s.wait_effect_end(ls, Ef::INFEST);
    s.advance(100.ms());
    s.observe_damage_since(m_g, foe_gleip)
        .assert_in(Interval::data(
            "Consume Gleipnir 675u reaches 640u",
            407..=417,
        ));
}

#[test]
fn lifestealer_infest_creep_takeover_drain_and_ancient_creep() {
    let (mut s, [ls, foe]) = arena_passive([
        rad(Hero::LIFE_STEALER, 18, &[(Ab::INFEST, 1)]),
        Seat::dire(Hero::LINA).east(350).level(1),
    ]);

    // R1 enemy lane creep takeover: +400 HP (550 -> 950), MS = LS 320 * 1.15 = 368,
    // drains 1.5%/s Pure HP (~14.25 HP/s -> ~28 HP in 2.2s).
    let creep_r1 = s.spawn_demo_melee_creep(ls, Team::Dire, arena_east(80));
    s.advance(100.ms());
    s.hero(ls)
        .cast_on(Ab::INFEST, creep_r1)
        .until_effect(ls, Ef::INFEST);
    s.observe(creep_r1).max_hp.assert_eq(950);
    s.observe(creep_r1).move_speed.assert_in(Interval::data(
        "Infested creep inherits LS MS * 1.15",
        Fixed::from_int(366)..=Fixed::from_int(370),
    ));
    s.advance(2200.ms());
    s.observe(creep_r1).hp.assert_in(Interval::data(
        "R1 creep 1.5%/s drain reduces HP over 2.2s",
        895..=930,
    ));

    let m_c1 = s.checkpoint();
    s.hero(ls).cast(Ab::CONSUME);
    s.wait_effect_end(ls, Ef::INFEST);
    s.advance(100.ms());
    s.observe_damage_since(m_c1, foe)
        .assert_in(Interval::data("R1 creep Consume burst", 104..=111));

    // R3: 0%/s creep HP drain + Ancient neutral creep (Black Dragon, 2000 HP) takeover (`can_target_ancients = 1`).
    s.hero(ls)
        .learn_ability_order(Ab::INFEST)
        .learn_ability_order(Ab::INFEST)
        .refresh_hero(true, true)
        .at(arena_east(0));
    s.hero(foe).set_pools(100, 100);
    let dragon = s.spawn_demo_neutral_at(ls, NeutralKind::BlackDragon, arena_east(90));
    s.advance(100.ms());
    s.hero(ls)
        .cast_on(Ab::INFEST, dragon)
        .until_effect(ls, Ef::INFEST);
    s.observe(dragon).max_hp.assert_eq(3200);
    let m_drain3 = s.checkpoint();
    s.advance(2200.ms());
    s.observe(dragon).hp.assert_eq(3200);
    s.observe_damage_since(m_drain3, dragon).assert_eq(0);

    let m_c3 = s.checkpoint();
    s.hero(ls).cast(Ab::CONSUME);
    s.wait_effect_end(ls, Ef::INFEST);
    s.advance(100.ms());
    s.observe_damage_since(m_c3, foe)
        .assert_in(Interval::data("R3 Ancient Consume burst", 282..=290));
}

#[test]
fn lifestealer_infest_creep_drain_is_hp_loss_not_spell_damage() {
    let (mut s, [ls, _foe]) = arena_passive([
        rad(Hero::LIFE_STEALER, 6, &[(Ab::INFEST, 1)]),
        Seat::dire(Hero::LINA).east(1200).level(1),
    ]);
    let creep = s.spawn_demo_melee_creep(ls, Team::Dire, arena_east(80));
    s.advance(100.ms());
    s.hero(ls)
        .cast_on(Ab::INFEST, creep)
        .until_effect(ls, Ef::INFEST);
    s.observe(creep).max_hp.assert_eq(950);

    // Control (PASS in both): the infested creep is still alive and draining.
    let m = s.checkpoint();
    s.advance(2200.ms());
    s.observe(creep).alive.assert_true();

    // RED: Live Dota 7029 drains creep HP silently (damage_taken == 0, HP loss); dotaoss pushes regular Pure spell damage (30).
    s.observe_damage_since(m, creep).assert_eq(0);
}

/// R1 Infest creep drain cadence (`creep_max_hp_drain_pct_per_second = 1.5` of the 950 max HP):
/// live Dota 7029 starts draining on the frame the host is taken, 2 HP every 0.1s (938 / 928 / 905
/// at 0.5s / 1.0s / 2.2s: ~20 HP/s, as if each 1.425 HP tick were rounded up on integer health).
/// `dotaoss` keeps the same beats and the exact share: 942 / 934 / 917, pinned by
/// [`infest_drains_a_creep_by_whole_health`]. The intervals hold both, and neither a drain once a
/// second nor one that starts late.
#[test]
fn lifestealer_infest_creep_drain_timeline() {
    let (mut s, [ls, _foe]) = arena_passive([
        rad(Hero::LIFE_STEALER, 6, &[(Ab::INFEST, 1)]),
        Seat::dire(Hero::LINA).east(1200).level(1),
    ]);
    let creep = s.spawn_demo_melee_creep(ls, Team::Dire, arena_east(80));
    s.advance(100.ms());
    s.hero(ls)
        .cast_on(Ab::INFEST, creep)
        .until_effect(ls, Ef::INFEST);
    // Control (passes in both engines): the host takes Infest's +400 HP.
    s.observe(creep).max_hp.assert_eq(950);
    s.advance(500.ms());
    s.observe(creep)
        .hp
        .assert_in(Interval::data("0.5 s of the drain", 938..=943));
    s.advance(500.ms());
    s.observe(creep)
        .hp
        .assert_in(Interval::data("1.0 s of the drain", 928..=936));
    s.advance(1200.ms());
    s.observe(creep)
        .hp
        .assert_in(Interval::data("2.2 s of the drain", 905..=919));
}

#[test]
fn lifestealer_shard_infest_open_wounds_and_consumed_creep_dot() {
    let (mut s, [ls, ally, foe]) = arena_passive([
        Seat::rad(Hero::LIFE_STEALER)
            .level(18)
            .skills(&[(Ab::INFEST, 3), (Ab::OPEN_WOUNDS, 4)])
            .shard(),
        Seat::rad(Hero::SVEN).east(80).level(1),
        Seat::dire(Hero::LINA).east(220).level(1),
    ]);
    s.hero(foe)
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster");

    // 1. Shard exit from allied hero: applies 3s Open Wounds, NO Infest DoT.
    s.hero(ls)
        .cast_on(Ab::INFEST, ally)
        .until_effect(ls, Ef::INFEST);
    s.hero(ls).cast(Ab::CONSUME);
    s.wait_effect_end(ls, Ef::INFEST);
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::OPEN_WOUNDS).assert_true();
    s.observe(foe).has_effect(Ef::INFEST_DOT).assert_false();
    s.wait_effect_end(foe, Ef::OPEN_WOUNDS);

    // 2. Shard exit from consumed neutral Wildkin (350 + 1200 = 1550 HP):
    // Applies Open Wounds AND undispellable 3s Infest DoT dealing 30% of 1550 = 465 magical
    // (465 * 0.715 = 332.5 post-MR DoT across 3 ticks).
    s.hero(ls).refresh_hero(true, true).at(arena_east(0));
    s.hero(ally).at(arena_east(-200));
    s.hero(foe).set_pools(100, 100);
    let wildkin = s.spawn_demo_neutral_at(ls, NeutralKind::Wildkin, arena_east(80));
    s.advance(100.ms());
    s.hero(ls)
        .cast_on(Ab::INFEST, wildkin)
        .until_effect(ls, Ef::INFEST);
    let m_burst = s.checkpoint();
    s.hero(ls).cast(Ab::CONSUME);
    s.wait_effect_end(ls, Ef::INFEST);
    s.advance(150.ms());
    s.observe(foe).has_effect(Ef::OPEN_WOUNDS).assert_true();
    s.observe(foe).has_effect(Ef::INFEST_DOT).assert_true();
    s.observe_damage_since(m_burst, foe)
        .assert_in(Interval::data(
            "Shard Wildkin Consume initial burst",
            282..=292,
        ));

    // Lotus Orb basic dispel clears Open Wounds, does NOT dispel Infest DoT.
    s.activate_lotus(foe);
    s.observe(foe).has_effect(Ef::OPEN_WOUNDS).assert_false();
    s.observe(foe).has_effect(Ef::INFEST_DOT).assert_true();

    let m_dot = s.checkpoint();
    s.wait_effect_end(foe, Ef::INFEST_DOT);
    s.observe_damage_since(m_dot, foe).assert_in(Interval::data(
        "Shard Wildkin 30% of 1550 HP = 465 magical DoT on L1 Lina (~333)",
        322..=344,
    ));
}

#[test]
fn lifestealer_scepter_infest_enemy_hero_range_attacks_auto_exit_and_linkens() {
    let (mut s, [ls, ally, foe]) = arena_passive([
        rad(Hero::LIFE_STEALER, 18, &[(Ab::INFEST, 3)]).scepter(),
        Seat::rad(Hero::SVEN).east(450).level(1),
        Seat::dire(Hero::AXE).east(350).level(18),
    ]);
    s.hero(ally).item("item_vitality_booster");
    s.hero(foe).item("item_vitality_booster");

    // Linken's Sphere blocks Scepter Infest.
    s.hero(foe).item("item_sphere");
    s.hero(ls).cast_on(Ab::INFEST, foe).until_cast();
    s.advance(150.ms());
    s.observe(ls).has_effect(Ef::INFEST).assert_false();

    // Scepter cast range 400u (350u succeeds), CD 20s, duration 4s, attacks enemy from inside
    // without disarming host, auto-exits with burst.
    s.hero(ls).refresh_hero(true, true);
    let m_enemy = s.checkpoint();
    s.hero(ls)
        .cast_on(Ab::INFEST, foe)
        .until_effect(ls, Ef::INFEST);
    let m_host_atk = s.checkpoint();
    s.hero(foe).attack(ally).until_hit_on(ally);
    s.hero(foe).stop();
    s.observe_damage_since(m_host_atk, ally)
        .assert_in(Interval::data(
            "Scepter Infest host is not disarmed",
            50..=140,
        ));

    s.wait_effect_end(ls, Ef::INFEST);
    s.advance(150.ms());
    s.observe(ls).has_effect(Ef::INFEST).assert_false();
    s.observe_damage_since(m_enemy, foe)
        .assert_in(Interval::data(
            "Scepter Infest 4s attacks + exit burst (fifth blow: scepter_infest_lands_a_fifth_blow_as_lifestealer_comes_out)",
            450..=950,
        ));
}

#[test]
fn lifestealer_scepter_infest_blocked_by_debuff_immunity() {
    let (mut s, [ls, foe_ctrl, foe_bkb]) = arena_passive([
        rad(Hero::LIFE_STEALER, 18, &[(Ab::INFEST, 3)]).scepter(),
        Seat::dire(Hero::AXE).east(180).level(18),
        Seat::dire(Hero::LINA).east(320).level(18),
    ]);

    // Control: Scepter Infest enters non-BKB enemy hero cleanly in both engines.
    s.hero(ls)
        .cast_on(Ab::INFEST, foe_ctrl)
        .until_effect(ls, Ef::INFEST);
    s.observe(ls).has_effect(Ef::INFEST).assert_true();
    s.hero(ls).cast(Ab::CONSUME);
    s.wait_effect_end(ls, Ef::INFEST);

    // Debuff Immunity (BKB) blocks Scepter Infest cast on enemy hero in both engines.
    s.hero(ls).refresh_hero(true, true).at(arena_east(0));
    s.hero(foe_bkb)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    s.wait_status(foe_bkb, Sf::DEBUFF_IMMUNE);
    s.hero(ls).try_cast_on(Ab::INFEST, foe_bkb).allow_rejected();
    s.advance(500.ms());
    s.observe(ls).has_effect(Ef::INFEST).assert_false();
}

#[test]
fn lifestealer_infest_warlock_golem_hero_eligibility_and_host_death_pop() {
    let (mut s, [ls, warlock, foe]) = arena_passive([
        rad(Hero::LIFE_STEALER, 6, &[(Ab::INFEST, 1)]),
        Seat::rad(Hero::WARLOCK)
            .east(-250)
            .level(6)
            .skills(&[(Ab::CHAOTIC_OFFERING, 1)]),
        Seat::dire(Hero::LINA).east(300).level(1),
    ]);

    // Allied Warlock Golem (creep-hero, 1500 HP, 320 MS): gets hero bonus (+400 HP -> 1900, +15% MS -> 368),
    // does NOT die when Lifestealer Consumes.
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(100))
        .until_cast();
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.advance(100.ms());
    s.hero(ls)
        .cast_on(Ab::INFEST, golem)
        .until_effect(ls, Ef::INFEST);
    s.observe(golem).max_hp.assert_eq(1900);
    s.observe(golem).move_speed.assert_eq(fixed!(368));
    s.hero(ls).cast(Ab::CONSUME);
    s.wait_effect_end(ls, Ef::INFEST);
    s.observe(golem).alive.assert_true();
    s.observe(golem).max_hp.assert_eq(1500);

    // Host death automatically pops Lifestealer out with Consume burst.
    s.hero(ls).refresh_hero(true, true).at(arena_east(0));
    let creep = s.spawn_demo_melee_creep(ls, Team::Radiant, arena_east(-80));
    s.advance(100.ms());
    s.hero(ls)
        .cast_on(Ab::INFEST, creep)
        .until_effect(ls, Ef::INFEST);
    let m_pop = s.checkpoint();
    s.hero(foe).damage_on(creep, 1000, Dk::Pure);
    s.wait_effect_end(ls, Ef::INFEST);
    s.advance(100.ms());
    s.observe(ls).alive.assert_true();
    s.observe_damage_since(m_pop, foe).assert_in(Interval::data(
        "Host death pop deals R1 Consume burst",
        104..=111,
    ));
}

/// Scepter Infest on an enemy hero attacks it from inside starting on the frame Lifestealer
/// enters: live Dota 7029 lands the first inside attack at once, then about every
/// `attack_rate_enemy = 1.0s` (4 attacks before the 4s auto-exit). Its per-hit damage on this Axe
/// varies 49..65 across live runs, and Dota does not report it as attack damage, so the read is
/// "the host has taken damage", not a value. `dotaoss` waits a full interval first (no damage one
/// frame in, 3 attacks in all). Control: Lifestealer is inside the host in both engines.
#[test]
fn lifestealer_scepter_infest_enemy_first_inside_attack_lands_on_entry() {
    let (mut s, [ls, foe]) = arena_passive([
        rad(Hero::LIFE_STEALER, 18, &[(Ab::INFEST, 3)]).scepter(),
        Seat::dire(Hero::AXE).east(350).level(18),
    ]);
    s.hero(foe).item("item_vitality_booster");
    let mark = s.checkpoint();
    s.hero(ls)
        .cast_on(Ab::INFEST, foe)
        .until_effect(ls, Ef::INFEST);
    s.advance(33.ms());
    s.observe(ls).has_effect(Ef::INFEST).assert_true();
    s.observe_damage_since(mark, foe).assert_in(Interval::data(
        "one hit of 86..=92 through 7.25 armor",
        59..=65,
    ));
}

/// Rank-one burst is 150; blood adds 30% of the consumed creep's 400 HP in total.
/// Sven has 27% magic resistance. Reported damage is ceil(150*0.73) +
/// 3*ceil(40*0.73) = 200. Capture host health before removing its Infest bonus.
#[test]
fn skills_dotaoss_bug_shard_infest_uses_the_hosts_health_before_exiting() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [naix, sven]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(6)
            .learn(Ab::INFEST, 1)
            .shard()
            .passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
    ])
    .build();
    let host = s.spawn_demo_neutral_at(naix, dotaoss_core::NeutralKind::Kobold, arena_east(100));
    // Dota lets an order target a unit a cheat spawned only from the next tick on.
    s.advance(33.ms());
    s.hero(naix).cast_on(Ab::INFEST, host).until_cast();
    s.unit(host).hold();
    s.set_hp(host, 400);
    s.observe(host).hp.assert_eq(400);
    let before = s.checkpoint();
    // Consume has no cast point, cost or cooldown the oracle could see it take: the order is
    // checked in DotaOSS, and in Dota by the release that follows.
    let _ = s.hero(naix).cast(Ab::CONSUME);
    s.wait_status_end(naix, dotaoss_proto::StatusFlags::INVULNERABLE);
    s.hero(naix).stop();
    s.observe(sven).has_effect(Ef::INFEST_DOT).assert_true();
    s.wait_effect_end(sven, Ef::INFEST_DOT);
    s.observe_damage_since(before, sven)
        .by_ability(Ab::INFEST)
        .assert_eq(200);
}

/// Infest cannot select an invulnerable host, including an allied hero.
#[test]
fn skills_dotaoss_bug_infest_refuses_an_invulnerable_allied_host() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [naix, ally]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(6)
            .learn(Ab::INFEST, 1)
            .passive(),
        Seat::rad(HeroId::SVEN)
            .east(100)
            .item("item_cyclone")
            .passive(),
    ])
    .build();
    s.hero(ally).use_item_on("item_cyclone", ally).until_cast();
    s.observe(ally).invulnerable.assert_true();
    s.hero(naix).try_cast_on(Ab::INFEST, ally).allow_rejected();
    s.advance(1.s());
    s.observe(naix)
        .ability(Ab::INFEST)
        .cooldown
        .assert_eq(0.ms());
}

#[test]
fn skills_infest_boosts_allied_movement_until_consume() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [naix, ally]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(6)
            .learn(Ab::INFEST, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).east(100).passive(),
    ])
    .build();
    s.hero(naix).cast_on(Ab::INFEST, ally).until_cast();
    s.advance(166.ms());
    s.observe(naix).invulnerable.assert_true();
    s.observe(ally).move_speed.assert_eq(fixed!(373.75));
    s.hero(naix).cast(Ab::CONSUME);
    s.wait_status_end(naix, dotaoss_proto::StatusFlags::INVULNERABLE);
    s.advance(166.ms());
    s.observe(naix).invulnerable.assert_false();
    s.observe(ally).move_speed.assert_eq(fixed!(325));
}

#[test]
fn skills_extra_infest_survives_a_strong_buff_dispel() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [naix, ally]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(6)
            .learn(Ab::INFEST, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).east(100).passive(),
    ])
    .build();
    s.hero(naix).cast_on(Ab::INFEST, ally).until_cast();
    s.dispel(naix, true, true);
    s.observe(naix).invulnerable.assert_true();
    s.observe(ally).move_speed.assert_eq(fixed!(373.75));
}

#[test]
fn skills_rules_scepter_infest_uses_a_four_second_enemy_host() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [naix, sven]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(6)
            .learn(Ab::INFEST, 1)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
    ])
    .build();
    s.hero(naix).cast_on(Ab::INFEST, sven).until_cast();
    s.advance(166.ms());
    s.observe(naix).invulnerable.assert_true();
    s.observe(sven).disarmed.assert_false();
    s.advance(5.s());
    s.observe(naix).invulnerable.assert_false();
}

#[test]
fn skills_edges_infest_refuses_an_enemy_hero_without_scepter() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [naix, sven]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(6)
            .learn(Ab::INFEST, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(100).passive(),
    ])
    .build();
    s.hero(naix).try_cast_on(Ab::INFEST, sven).allow_rejected();
    s.advance(1.s());
    s.observe(naix).invulnerable.assert_false();
    s.observe(naix)
        .ability(Ab::INFEST)
        .cooldown
        .assert_eq(0.ms());
}

#[test]
fn skills_edges_infest_releases_lifestealer_when_the_host_dies() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::DamageKind;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [naix, sven]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(6)
            .learn(Ab::INFEST, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    let host = s.spawn_demo_neutral_at(naix, dotaoss_core::NeutralKind::Kobold, arena_east(100));
    // Dota lets an order target a unit a cheat spawned only from the next tick on.
    s.advance(33.ms());
    s.hero(naix).cast_on(Ab::INFEST, host).until_cast();
    s.observe(naix).invulnerable.assert_true();
    s.deal_damage(sven, host, 1000, DamageKind::Pure);
    s.advance(166.ms());
    s.observe(host).alive.assert_false();
    s.observe(naix).alive.assert_true();
    s.observe(naix).invulnerable.assert_false();
}

/// Lifestealer Scepter Infest on an enemy hero must set `rooted` and `ethereal` on Lifestealer.
///
/// - Dota `7.42a`: While Infesting an enemy hero via Scepter, Lifestealer has `rooted=true`,
///   `ethereal=true`, `invulnerable=true` (and deals higher attack/infest damage: Axe ~1589/1680).
/// - `DotaOSS`: `stats.rs:4509` returns early after `banish_out_of_world`, omitting `rooted` and
///   `ethereal` (and Axe ends at ~1622/1680).
/// - Root cause: `crates/dotaoss_server/src/game/systems/life_stealer.rs:475-485` and
///   `crates/dotaoss_server/src/game/systems/stats.rs:4508-4511`.
/// - Bug class: Hero ability ModFlags omission & early stats return.
#[test]
fn dotaoss_bug_lifestealer_scepter_infest_enemy_missing_rooted_and_ethereal() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [ls, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_life_stealer"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("life_stealer_infest"), 3)
            .scepter()
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(ls).cast_on(ab("life_stealer_infest"), axe);
    s.advance(1.5.s());

    let obs = s.observe(ls);
    obs.invulnerable.assert_true();
    obs.rooted.assert_true();
    obs.ethereal.assert_true();
}

#[test]
fn infest_cooldown_starts_over_when_lifestealer_comes_out() {
    let (mut s, [ls, host]) = arena_passive([
        rad(Hero::LIFE_STEALER, 25, &[(Ab::INFEST, 3)]),
        Seat::rad(Hero::SVEN).east(120),
    ]);
    s.advance(300.ms());
    s.hero(ls).cast_on(Ab::INFEST, host).until_cast();
    s.advance(3.s());
    // Control: inside, the 50 s of the cast run on.
    s.observe(ls)
        .ability(Ab::INFEST)
        .cooldown
        .assert_in_10hz(Interval::data("50 s less 3 s", 46.9.s()..=47.1.s()));
    s.hero(ls).cast(Ab::CONSUME);
    s.advance(500.ms());
    s.observe(ls).invulnerable.assert_false();
    s.observe(ls)
        .ability(Ab::INFEST)
        .cooldown
        .assert_in_10hz(Interval::data(
            "50 s less the half second since",
            49.4.s()..=49.8.s(),
        ));
}

/// The health Infest lends its host comes full: +1200 at rank 3 is 1200 more to lose, not the share
/// of it the host had left.
#[test]
fn infest_adds_its_bonus_health_whole_to_a_hurt_ally() {
    let (mut s, [ls, sven, _]) = arena_passive([
        rad(Hero::LIFE_STEALER, 18, &[(Ab::INFEST, 3)]),
        Seat::rad(Hero::SVEN).east(80).level(1),
        Seat::dire(Hero::LINA).east(1500),
    ]);
    s.hero(sven).set_pools(30, 100);
    s.observe(sven).hp.assert_eq(204);
    s.hero(ls)
        .cast_on(Ab::INFEST, sven)
        .until_effect(ls, Ef::INFEST);
    s.advance(200.ms());
    // Control: the bonus itself is the same.
    s.observe(sven).max_hp.assert_eq(1880);
    s.observe(sven).hp.assert_in(Interval::data(
        "204 + 1200 and 0.2 s of regeneration",
        1404..=1406,
    ));
}

/// Lifestealer comes out beside his host, 58 units off, and the host stays where he stood.
#[test]
fn lifestealer_does_not_shove_his_host_when_he_comes_out() {
    let (mut s, [ls, axe]) = arena_passive([
        rad(Hero::LIFE_STEALER, 18, &[(Ab::INFEST, 3)]).scepter(),
        Seat::dire(Hero::AXE).east(300).level(18).item("item_heart"),
    ]);
    s.advance(100.ms());
    s.hero(ls)
        .cast_on(Ab::INFEST, axe)
        .until_effect(ls, Ef::INFEST);
    // Control: nor does he move him going in.
    s.advance(1.s());
    s.observe(axe).pos.assert_eq(arena_east(300));
    s.wait_effect_end(ls, Ef::INFEST);
    s.advance(1.s());
    s.observe(axe).pos.assert_eq(arena_east(300));
}

/// Inside an enemy he strikes as he goes in and once a second after, so a fifth blow falls with the
/// burst he comes out with.
#[test]
fn scepter_infest_lands_a_fifth_blow_as_lifestealer_comes_out() {
    let (mut s, [ls, axe]) = arena_passive([
        rad(Hero::LIFE_STEALER, 18, &[(Ab::INFEST, 3)]).scepter(),
        Seat::dire(Hero::AXE).east(300).level(18).item("item_heart"),
    ]);
    s.advance(100.ms());
    let inside = s.checkpoint();
    s.hero(ls)
        .cast_on(Ab::INFEST, axe)
        .until_effect(ls, Ef::INFEST);
    s.advance(3.6.s());
    // Control: four blows by now.
    s.observe_damage_since(inside, axe)
        .assert_in(Interval::data("4 blows of 48..=64", 192..=256));
    let last = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(last, axe).assert_in(Interval::data(
        "the burst of 278 and a blow of 47..=72",
        325..=350,
    ));
}

/// The host loses a whole 2 health every 0.1 s, its 1.425 rounded up: 20 a second, not 14.
#[test]
fn infest_drains_a_creep_by_whole_health() {
    let (mut s, [ls, _]) = arena_passive([
        rad(Hero::LIFE_STEALER, 6, &[(Ab::INFEST, 1)]),
        Seat::dire(Hero::LINA).east(1200).level(1),
    ]);
    let creep = s.spawn_demo_melee_creep(ls, Team::Dire, arena_east(80));
    s.advance(100.ms());
    s.hero(ls)
        .cast_on(Ab::INFEST, creep)
        .until_effect(ls, Ef::INFEST);
    // Control: the host takes Infest's +400.
    s.observe(creep).max_hp.assert_eq(950);
    s.advance(2.2.s());
    s.observe(creep)
        .hp
        .assert_in(Interval::data("23 beats of 2, one either way", 903..=907));
}

/// Aghanim's Shard Infest exit applies Open Wounds only when Open Wounds is learned (`level >= 1`).
#[test]
fn shard_infest_exit_does_not_apply_unlearned_open_wounds() {
    let (mut s, [ls, foe]) = arena_passive([
        rad(Hero::LIFE_STEALER, 18, &[(Ab::INFEST, 3)]).shard(),
        Seat::dire(Hero::LINA).east(180).item("item_heart"),
    ]);
    let creep = s.spawn_demo_melee_creep(ls, Team::Dire, arena_east(80));
    s.advance(100.ms());

    s.hero(ls)
        .cast_on(Ab::INFEST, creep)
        .until_effect(ls, Ef::INFEST);
    s.advance(100.ms());

    let burst = s.checkpoint();
    s.hero(ls).cast(Ab::CONSUME);
    s.advance(200.ms());

    // Control: Infest exit still deals R3 burst damage (~286 on L1 Lina 28.5% MR).
    s.observe_damage_since(burst, foe)
        .by_ability(Ab::INFEST)
        .assert_in(Interval::data("Infest R3 burst on Lina", 275..=305));
    // With Open Wounds at level 0, Shard exit must NOT apply Open Wounds or slow the enemy.
    s.observe(foe).has_effect(Ef::OPEN_WOUNDS).assert_false();
    s.observe(foe).move_speed.assert_eq(fixed!(290));
}

/// Infest Consume AoE deals 40% BKB-mitigated magical burst (`115`) to Debuff Immune (BKB)
/// enemies and attaches dormant Shard Open Wounds (no MS slow while BKB active) and Infest DoT.
#[test]
fn infest_consume_burst_and_shard_debuffs_interact_with_bkb_enemies() {
    let (mut s, [ls, foe_ctrl, foe_bkb]) = arena_passive([
        rad(
            Hero::LIFE_STEALER,
            18,
            &[(Ab::INFEST, 3), (Ab::OPEN_WOUNDS, 4)],
        )
        .shard(),
        Seat::dire(Hero::LINA)
            .east(220)
            .items(["item_vitality_booster", "item_vitality_booster"]),
        Seat::dire(Hero::LINA).offset(220, 120).items([
            "item_black_king_bar",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ]);
    let creep = s.spawn_demo_melee_creep(ls, Team::Dire, arena_east(80));
    s.advance(100.ms());

    s.hero(ls)
        .cast_on(Ab::INFEST, creep)
        .until_effect(ls, Ef::INFEST);
    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());

    let exit = s.checkpoint();
    s.hero(ls).cast(Ab::CONSUME);
    s.advance(300.ms());

    // Control: non-BKB enemy takes full R3 burst (~286) and is slowed by Open Wounds.
    s.observe_damage_since(exit, foe_ctrl)
        .by_ability(Ab::INFEST)
        .assert_in(Interval::data("non-BKB R3 Infest burst", 275..=320));
    s.observe(foe_ctrl)
        .has_effect(Ef::OPEN_WOUNDS)
        .assert_true();

    // BKB enemy takes 40% BKB-mitigated magical burst (115), keeps full 290 MS while debuff
    // immune, and carries dormant Open Wounds and Infest DoT modifiers.
    s.observe_damage_since(exit, foe_bkb)
        .by_ability(Ab::INFEST)
        .assert_in(Interval::data(
            "BKB 40% mitigated R3 Infest burst (115)",
            110..=120,
        ));
    s.observe(foe_bkb).move_speed.assert_eq(fixed!(290));
    s.observe(foe_bkb).has_effect(Ef::OPEN_WOUNDS).assert_true();
    s.observe(foe_bkb).has_effect(Ef::INFEST_DOT).assert_true();
}

/// Lotus Orb reflected Open Wounds heals the reflecting hero for the original caster's rank
/// (`50%` at R4), not rank 1 (`20%`).
#[test]
fn lotus_reflected_open_wounds_heals_at_original_casters_rank() {
    let (mut s, [ls, lina]) = arena_passive([
        rad(Hero::LIFE_STEALER, 18, &[(Ab::OPEN_WOUNDS, 4)])
            .items(["item_vitality_booster", "item_vitality_booster"]),
        Seat::dire(Hero::LINA)
            .east(260)
            .level(10)
            .learn(Ab::DRAGON_SLAVE, 4)
            .items([
                "item_lotus_orb",
                "item_vitality_booster",
                "item_vitality_booster",
            ]),
    ]);
    s.advance(100.ms());
    s.hero(lina)
        .use_item_on("item_lotus_orb", lina)
        .until_cast();
    s.advance(100.ms());

    s.hero(ls).cast_on(Ab::OPEN_WOUNDS, lina).until_cast();
    s.advance(100.ms());
    // Control: reflection placed Open Wounds on Lifestealer.
    s.observe(ls).has_effect(Ef::OPEN_WOUNDS).assert_true();

    // Hurt Lina (no Heart) so heal delta is unmistakable, then cast Dragon Slave R4 on Lifestealer.
    s.hero(lina).set_vitals(Some(400), None);
    s.advance(50.ms());
    let lina_hp0 = s.observe(lina).hp;
    let nuke = s.checkpoint();
    s.hero(lina).cast_on(Ab::DRAGON_SLAVE, ls).until_cast();
    s.advance(500.ms());

    // Control: Dragon Slave R4 instant hit (Slow Burn splits DoT) lands for 170 in both engines.
    s.observe_damage_since(nuke, ls)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Dragon Slave R4 instant hit on L18 LS",
            165..=175,
        ));
    // 50% R4 spell lifesteal heals ~95 HP (+ base regen); rank 1 (20%) heals only ~43 HP.
    (s.observe(lina).hp - lina_hp0).assert_in(Interval::data(
        "R4 reflected Open Wounds 50% spell lifesteal (~95 HP, not ~43 HP)",
        85..=110,
    ));
}

/// Consuming a Dire lane creep with Infest grants Feast's +1 permanent max HP bonus just like
/// killing a creep with an attack.
#[test]
fn feast_permanent_max_hp_increases_on_infest_consume() {
    let (mut s, [ls, _foe]) = arena_passive([
        rad(Hero::LIFE_STEALER, 18, &[(Ab::FEAST, 4), (Ab::INFEST, 3)]),
        Seat::dire(Hero::LINA).east(1200),
    ]);
    let creep_kill = s.spawn_demo_melee_creep(ls, Team::Dire, arena_east(90));
    let creep_infest =
        s.spawn_demo_melee_creep(ls, Team::Dire, dotaoss_testkit::arena_offset(0, -140));
    s.advance(100.ms());
    s.unit(creep_kill).root_self(15.s()).disarm_self(15.s());
    s.unit(creep_infest).root_self(15.s()).disarm_self(15.s());

    // Control: L18 Lifestealer starts at 1460 max HP; killing a melee creep by attack raises it to 1461.
    s.observe(ls).max_hp.assert_eq(1460);
    s.hero(ls).damage_on(creep_kill, 500, Dk::Pure);
    s.advance(100.ms());
    s.hero(ls).attack(creep_kill).until_death_of(creep_kill);
    s.hero(ls).stop();
    s.advance(100.ms());
    s.observe(ls).max_hp.assert_eq(1461);

    // Consuming a Dire melee creep via Infest also grants +1 Feast permanent max HP (1462).
    s.hero(ls)
        .cast_on(Ab::INFEST, creep_infest)
        .until_effect(ls, Ef::INFEST);
    s.advance(100.ms());
    s.hero(ls).cast(Ab::CONSUME);
    s.advance(300.ms());
    s.observe(creep_infest).alive.assert_false();
    s.observe(ls).max_hp.assert_eq(1462);
}

/// Moving Aghanim's Scepter to the backpack while inside an enemy hero keeps the normal `1.25s`
/// attack cadence rather than clamping the interval to 1 tick (30 attacks/s).
#[test]
fn scepter_infest_backpacking_scepter_inside_enemy_keeps_normal_attack_cadence() {
    let (mut s, [ls, pudge]) = arena_passive([
        rad(Hero::LIFE_STEALER, 18, &[(Ab::INFEST, 3)]).item("item_ultimate_scepter"),
        Seat::dire(Hero::PUDGE)
            .east(120)
            .level(18)
            .items(["item_heart", "item_heart"]),
    ]);
    s.advance(100.ms());
    s.hero(ls)
        .cast_on(Ab::INFEST, pudge)
        .until_effect(ls, Ef::INFEST);

    // Move Scepter to backpack slot 6 while inside enemy Pudge.
    s.hero(ls).backpack("item_ultimate_scepter", 0);
    let inside = s.checkpoint();
    s.advance(2.5.s());

    // Control: Lifestealer is still inside Pudge and Pudge is alive.
    s.observe(ls).has_effect(Ef::INFEST).assert_true();
    s.observe(pudge).alive.assert_true();
    // Normal 1.25s cadence deals 2-3 hits (~106..193 total dmg with melee block) over 2.5s;
    // dotaoss attacks every tick (3508 dmg, killing Pudge).
    s.observe_damage_since(inside, pudge)
        .total()
        .assert_in(Interval::data(
            "normal Scepter Infest cadence over 2.5s (2-3 hits)",
            90..=210,
        ));
}

/// Live Dota 7.42a (`build 7029`): Infest adds its `+1200` bonus health whole on entry, and
/// Consume clamps the host's current health to its restored max HP on exit without subtracting
/// the bonus (so `1100/1880 -> 680/680`, `1300/1880 -> 680/680`, and `300/1880 -> 300/680`).
#[test]
fn lifestealer_infest_consume_clamps_instead_of_subtracting_hurt_ally_hp() {
    let (mut s, [ls, ally, _foe]) = arena_passive([
        rad(Hero::LIFE_STEALER, 20, &[(Ab::INFEST, 3)]),
        Seat::rad(Hero::SVEN).east(80).level(1), // L1 Sven: 680 max HP
        Seat::dire(Hero::LINA).east(1200),
    ]);
    s.observe(ally).max_hp.assert_eq(680);

    // 1. Gain on hurt ally (340/680 -> 1540/1880), then Consume at 1100/1880 -> 680/680!
    s.set_hp(ally, 340);
    s.hero(ls)
        .cast_on(Ab::INFEST, ally)
        .until_effect(ls, Ef::INFEST);
    s.observe(ally).max_hp.assert_eq(1880);
    s.observe(ally).hp.assert_in(Interval::data(
        "Infest adds full +1200 HP to hurt ally (340 -> ~1540)",
        1538..=1550,
    ));
    s.set_hp(ally, 1100);
    s.hero(ls).cast(Ab::CONSUME);
    s.wait_effect_end(ls, Ef::INFEST);
    s.observe(ally).max_hp.assert_eq(680);
    s.observe(ally).hp.assert_eq(680);

    // 2. Consume at 1300/1880 -> 680/680!
    s.hero(ls).refresh_hero(true, true).at(arena_east(0));
    s.hero(ally).at(arena_east(80));
    s.hero(ls)
        .cast_on(Ab::INFEST, ally)
        .until_effect(ls, Ef::INFEST);
    s.set_hp(ally, 1300);
    s.hero(ls).cast(Ab::CONSUME);
    s.wait_effect_end(ls, Ef::INFEST);
    s.observe(ally).max_hp.assert_eq(680);
    s.observe(ally).hp.assert_eq(680);

    // 3. Consume at 300/1880 (below base max HP) -> keeps ~300/680 unchanged!
    s.hero(ls).refresh_hero(true, true).at(arena_east(0));
    s.hero(ally).at(arena_east(80));
    s.hero(ls)
        .cast_on(Ab::INFEST, ally)
        .until_effect(ls, Ef::INFEST);
    s.set_hp(ally, 300);
    s.hero(ls).cast(Ab::CONSUME);
    s.wait_effect_end(ls, Ef::INFEST);
    s.observe(ally).max_hp.assert_eq(680);
    s.observe(ally).hp.assert_in(Interval::data(
        "Consume keeps hurt ally below base max at ~300/680",
        300..=305,
    ));
}

fn summon_bear(s: &mut TestServer, druid: SeatHandle, at: i32) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(at)).hold();
    bear
}

/// A Spirit Bear's life is a hero's to Feast: ten health, not a creep's one.
#[test]
#[ignore = "pv3 RED: Feast counts a fallen Spirit Bear as a creep"]
fn feast_gains_a_heros_health_from_a_spirit_bear() {
    let (mut s, [naix, druid]) = arena_passive([
        rad(Hero::LIFE_STEALER, 18, &[(Ab::FEAST, 4)]),
        Seat::dire(Hero::LONE_DRUID).east(900).level(18),
    ]);
    let bear = summon_bear(&mut s, druid, 120);
    s.set_hp(bear, 5);
    s.observe(naix).max_hp.assert_eq(1460);
    s.hero(naix).attack(bear).until_death_of(bear);
    s.advance(200.ms());
    s.observe(naix).max_hp.assert_eq(1470);
}

/// The blood of a consumed creep deals its total over the time it really lasts: with 16% status
/// resistance the 3 s are 2.52, and a beat a second takes that much more.
#[test]
#[ignore = "pv3 RED: status resistance shortens the Shard's blood without making its beats heavier"]
fn shard_blood_spreads_its_total_over_the_resisted_duration() {
    let (mut s, [naix, axe]) = arena_passive([
        rad(Hero::LIFE_STEALER, 18, &[(Ab::INFEST, 3)]).shard(),
        Seat::dire(Hero::AXE).east(300).level(18).items([
            "item_heart",
            "item_heart",
            "item_sange_and_yasha",
        ]),
    ]);
    let dragon = s.spawn_demo_neutral_at(naix, NeutralKind::BlackDragon, arena_east(100));
    s.advance(100.ms());
    s.hero(naix)
        .cast_on(Ab::INFEST, dragon)
        .until_effect(naix, Ef::INFEST);
    let exit = s.checkpoint();
    s.hero(naix).cast(Ab::CONSUME);
    s.advance(500.ms());
    // Control: the burst alone so far.
    s.observe_damage_since(exit, axe).assert_eq(278);
    s.advance(1.s());
    s.observe_damage_since(exit, axe).assert_in(Interval::data(
        "278 and a beat of 222 * 3 / 2.52 = 264",
        540..=544,
    ));
}

/// "The amount healed is amplified by Lifestealer's Health Restoration Amplification": 170 dealt,
/// half of it healed, and Kaya and Sange's 20% on top.
#[test]
#[ignore = "pv3 RED: Lifestealer's restoration amplification adds nothing to what Open Wounds heals an ally"]
fn open_wounds_heal_is_amplified_by_lifestealers_restoration() {
    let (mut s, [naix, lina, axe]) = arena_passive([
        rad(Hero::LIFE_STEALER, 18, &[(Ab::OPEN_WOUNDS, 4)]).item("item_kaya_and_sange"),
        Seat::rad(Hero::LINA)
            .east(100)
            .level(18)
            .skills(&[(Ab::DRAGON_SLAVE, 4)]),
        Seat::dire(Hero::AXE)
            .east(400)
            .level(18)
            .items(["item_heart"; 2]),
    ]);
    s.hero(naix)
        .cast_on(Ab::OPEN_WOUNDS, axe)
        .until_effect(axe, Ef::OPEN_WOUNDS);
    s.set_hp(lina, 400);
    let nuke = s.checkpoint();
    s.hero(lina).cast_on(Ab::DRAGON_SLAVE, axe).until_cast();
    s.advance(500.ms());
    // Control: the wave takes 170 off Axe, whoever holds the Sange.
    s.observe_damage_since(nuke, axe).assert_eq(170);
    s.observe(lina).hp.assert_in(Interval::data(
        "400, 170 * 0.5 * 1.2 = 102, and up to 8 of regeneration",
        502..=510,
    ));
}

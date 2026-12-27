//! Base stats, level growth, Big Game Hunter innate (`bounty_hunter_big_game_hunter`),
//! and Jinada (`bounty_hunter_jinada`) tests for Bounty Hunter.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, ControlKind, HeroId, StatusFlags, TalentSlot};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::{bh_vs_lina, fx};

#[test]
fn bounty_hunter_base_stats_l1_to_l30_and_l10l_damage_talent() {
    // Dota 7.42a build 7029 (Agility primary):
    // STR 19 (+2.5), AGI 21 (+2.6), INT 20 (+1.9), base armor 5, dmg 33..41 (avg 37 + AGI), MS 325.
    // L1:  STR 19 -> 580 HP,  AGI 21 -> armor 8.5 (17/2), INT 20 -> 315 Mana, avg dmg 58.
    // L10: STR 41.5 -> 1020 HP, AGI 44.4 -> avg dmg 81, INT 37.1 -> 519 Mana.
    //      L10L TalentSlot::of::<0>() (+30 attack damage) -> avg dmg 111.
    // L30: STR 91.5 -> 2020 HP, AGI 96.4 -> avg dmg 133, INT 75.1 -> 975 Mana.
    let (mut s, [bh, _]) = bh_vs_lina(1, &[], 500);
    s.advance(100.ms());

    s.observe(bh).max_hp.assert_eq(580);
    s.observe(bh).max_mana.assert_eq(315);
    s.observe(bh).move_speed.assert_eq(fx(325));
    s.observe(bh)
        .armor
        .assert_ratio(17, 2, "L1 Bounty Hunter armor = 5 + 21/6");
    s.observe(bh).attack_damage.assert_eq(58);

    s.hero(bh).level(10);
    s.advance(100.ms());
    s.observe(bh).max_hp.assert_eq(1020);
    s.observe(bh).max_mana.assert_eq(519);
    s.observe(bh).attack_damage.assert_eq(81);

    s.hero(bh).talent(TalentSlot::of::<0>());
    s.advance(100.ms());
    s.observe(bh).attack_damage.assert_eq(111);

    s.hero(bh).level(30);
    s.advance(100.ms());
    s.observe(bh).max_hp.assert_eq(2020);
    s.observe(bh).max_mana.assert_eq(975);
    s.observe(bh).attack_damage.assert_eq(163);
}

#[test]
fn bounty_hunter_big_game_hunter_innate_level_is_1_at_spawn() {
    let (s, [bh, _]) = bh_vs_lina(1, &[], 500);
    s.observe(bh).max_hp.assert_eq(580);
    s.observe(bh).ability(Ab::SHURIKEN_TOSS).level.assert_eq(0);
    s.observe(bh)
        .ability(Ab::BIG_GAME_HUNTER)
        .level
        .assert_eq(1);
}

#[test]
fn jinada_ranks_1_to_4_bonus_damage_cooldown_and_l25l_zero_cd() {
    // Jinada: bonus Physical damage 70/105/140/175, CD 9/7/5/3s, L25L TalentSlot::of::<6>() -> 0s CD!
    // Ranged target: L1 Lina (3.5 armor -> 0.82645 phys mult, 0 innate melee damage block).
    // L25 BH: AGI = 21 + 24*2.6 = 83.4 -> 83 -> base dmg 116..124 (avg 120) * 0.82645 = 95.9..102.5 (avg 99.2).
    // With Jinada bonus Physical damage (* 0.82645):
    //   R0 (control):           ~99  (94..=105)
    //   R1 (+70  -> +57.9):    ~157  (151..=164), CD 9s
    //   R2 (+105 -> +86.8):    ~186  (179..=193), CD 7s
    //   R3 (+140 -> +115.7):   ~215  (208..=222), CD 5s
    //   R4 (+175 -> +144.6):   ~244  (237..=251), CD 3s
    //   R4 + L25L:             ~244, CD 0s (two consecutive hits both deal ~244!).
    let (mut s, [bh, foe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER).level(25),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(120)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control without Jinada.
    let m0 = s.checkpoint();
    s.hero(bh).attack(foe).until_hit_on(foe);
    s.hero(bh).stop();
    s.observe_damage_since(m0, foe)
        .assert_in(Interval::data("R0 Jinada base attack dmg ~99", 94..=105));

    let cases = [
        (1, 151..=164, 8.5.s()..=9.1.s()),
        (2, 179..=193, 6.5.s()..=7.1.s()),
        (3, 208..=222, 4.5.s()..=5.1.s()),
        (4, 237..=251, 2.5.s()..=3.1.s()),
    ];
    for (rank, exp_dmg, exp_cd) in cases {
        s.hero(bh).learn(Ab::JINADA, 1).refresh_hero(true, true);
        s.hero(foe).refresh_hero(false, true);
        s.advance(100.ms());
        let mk = s.checkpoint();
        s.hero(bh).attack(foe).until_hit_on(foe);
        s.hero(bh).stop();
        s.observe_damage_since(mk, foe).assert_in(Interval::data(
            &format!("R{rank} Jinada total physical dmg"),
            exp_dmg,
        ));
        s.observe(bh)
            .ability(Ab::JINADA)
            .cooldown
            .assert_in(Interval::data(&format!("R{rank} Jinada CD"), exp_cd));
    }

    // Learn L25L (0s Jinada CD) — wait: learn talents in natural order (pick non-damage L10R, L15L, L20L, L25L).
    s.hero(bh)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.advance(100.ms());
    let m_z1 = s.checkpoint();
    s.hero(bh).attack(foe).until_hit_on(foe);
    s.hero(bh).stop();
    s.observe(bh)
        .ability(Ab::JINADA)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe_damage_since(m_z1, foe)
        .assert_in(Interval::data("L25L 1st Jinada hit ~244", 237..=251));

    s.advance(1.0.s());
    let m_z2 = s.checkpoint();
    s.hero(bh).attack(foe).until_hit_on(foe);
    s.hero(bh).stop();
    s.observe(bh)
        .ability(Ab::JINADA)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe_damage_since(m_z2, foe).assert_in(Interval::data(
        "L25L 2nd consecutive Jinada hit ~244",
        237..=251,
    ));
}

#[test]
fn jinada_bkb_pierce_break_silence_autocast_off_and_manta_illusion() {
    // 1. Jinada pierces BKB (full bonus physical damage + triggers CD).
    // 2. Break suppresses Jinada bonus damage (no CD spent, base attack dmg only).
    // 3. Silence does NOT prevent autocast Jinada from proccing.
    // 4. Turning Jinada autocast OFF prevents Jinada from proccing on normal attacks.
    // 5. Manta illusions do NOT proc Jinada bonus damage.
    let (mut s, [bh, foe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(10)
            .learn(Ab::JINADA, 4)
            .item("item_manta"),
        Seat::dire(HeroId::LINA).level(1).east(260).items([
            "item_black_king_bar",
            "item_heart",
            "item_heart",
        ]),
    ])
    .passive()
    .build();
    s.hero(bh).at(arena_east(160)).hold();
    s.advance(100.ms());
    // L10 BH + Manta (+26 AGI -> dmg 103..111, avg 107) * 0.82645 = 88.4 base attack dmg.
    // With R4 Jinada (+175 * 0.82645 = +144.6): ~233 total!

    // 1. Pierces BKB.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(bh).attack(foe).until_hit_on(foe);
    s.hero(bh).stop();
    s.observe_damage_since(m_bkb, foe)
        .assert_in(Interval::data("Jinada pierces BKB (~233 total)", 225..=242));
    s.observe(bh)
        .ability(Ab::JINADA)
        .cooldown
        .assert_in(Interval::data(
            "Jinada CD started through BKB",
            2.4.s()..=3.1.s(),
        ));
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);

    // 2. Break suppresses Jinada bonus damage and CD.
    s.hero(bh).refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.hero(foe).control(bh, ControlKind::Break, 3.s());
    s.advance(100.ms());
    let m_brk = s.checkpoint();
    s.hero(bh).attack(foe).until_hit_on(foe);
    s.hero(bh).stop();
    s.observe_damage_since(m_brk, foe).assert_in(Interval::data(
        "Broken BH deals base dmg only (~88)",
        82..=95,
    ));
    s.observe(bh)
        .ability(Ab::JINADA)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.wait_status_end(bh, StatusFlags::BROKEN);

    // 3. Silence does NOT prevent autocast Jinada.
    s.hero(bh).refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.hero(foe).control(bh, ControlKind::Silence, 3.s());
    s.advance(100.ms());
    let m_sil = s.checkpoint();
    s.hero(bh).attack(foe).until_hit_on(foe);
    s.hero(bh).stop();
    s.observe_damage_since(m_sil, foe).assert_in(Interval::data(
        "Silenced BH still procs autocast Jinada (~233)",
        225..=242,
    ));
    s.wait_status_end(bh, StatusFlags::SILENCED);

    // 4. Autocast OFF prevents Jinada on normal attack.
    s.hero(bh).refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.hero(bh).toggle_auto(Ab::JINADA);
    s.advance(100.ms());
    let m_off = s.checkpoint();
    s.hero(bh).attack(foe).until_hit_on(foe);
    s.hero(bh).stop();
    s.observe_damage_since(m_off, foe).assert_in(Interval::data(
        "Autocast OFF deals base dmg only (~88)",
        82..=95,
    ));
    s.observe(bh)
        .ability(Ab::JINADA)
        .cooldown
        .assert_eq(Duration::ZERO);

    // Re-enable autocast before Manta illusion test.
    s.hero(bh).toggle_auto(Ab::JINADA);
    s.hero(bh).at(ARENA_WEST).hold();
    s.advance(100.ms());
    s.hero(bh).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(bh, 0);
    let ill1 = s.illusion(bh, 1);
    s.unit(ill1).at(arena_offset(0, 240)).hold();
    s.unit(ill0).at(arena_east(160)).hold();
    s.advance(100.ms());
    s.hero(foe).refresh_hero(false, true);
    let m_ill = s.checkpoint();
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).at(arena_offset(0, -240)).hold();
    // 33% illusion attack dmg (~29), ZERO Jinada bonus damage!
    s.observe_damage_since(m_ill, foe).assert_in(Interval::data(
        "Manta illusion deals 33% attack only (~29, no Jinada)",
        25..=34,
    ));
}

#[test]
fn jinada_preserves_cooldown_on_missed_attack_under_tinker_laser_blind() {
    // Control: a landed hit from idle consumes R4 Jinada, whose
    // 3s cooldown reads exactly 3s on the hit tick. Then, under Tinker Laser (100% blind), the
    // melee attack misses (0 dmg) and keeps Jinada ready (0s).
    let (mut s, [bh, tinker]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(10)
            .skills(&[(Ab::JINADA, 4)]),
        Seat::dire(HeroId::TINKER)
            .level(6)
            .east(120)
            .learn(Ab::LASER, 4)
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(bh).attack(tinker).until_hit_on(tinker);
    s.observe(bh)
        .ability(Ab::JINADA)
        .cooldown
        .assert_eq(Duration::from_secs(3));
    s.hero(bh).stop();
    s.hero(bh).refresh_hero(true, true);
    s.hero(tinker).refresh_hero(true, true);
    s.advance(100.ms());

    // Blind BH with Tinker Laser (R4 4.5s 100% miss) and attack: every swing misses.
    s.hero(tinker).cast_on(Ab::LASER, bh).until_cast();
    s.advance(100.ms());
    let m_miss = s.checkpoint();
    s.hero(bh).attack(tinker);
    s.advance(1.0.s());
    s.hero(bh).stop();
    s.observe_damage_since(m_miss, tinker).assert_eq(0);
    s.observe(bh)
        .ability(Ab::JINADA)
        .cooldown
        .assert_eq(Duration::ZERO);
}

#[test]
#[ignore = "pv3 RED: Jinada bonus physical damage is pushed as a separate attack_bonus Hit instead of added to the attack strike, so it does not lifesteal or cleave: live 58..59 HP lifesteal / 159..161 cleave, dotaoss 31 HP / 73 cleave"]
fn jinada_bonus_damage_lifesteals_and_cleaves() {
    // Live Dota 7029: Jinada's bonus physical attack damage (+175 at R4) is part of the attack
    // strike, so Morbid Mask (18% lifesteal) heals off the full attack+Jinada hit and Battle Fury
    // (70% cleave) cleaves the full attack+Jinada hit onto an enemy behind the primary target.
    // L15 BH + Battle Fury (+55 dmg) + Morbid Mask:
    //   AGI = 21 + 14*2.6 = 57 -> base dmg 90..98 (avg 94) + 55 BFury = 149 (145..153).
    //   Target L1 Lina (3.5 armor -> 0.82645):
    //   - Control (Jinada autocast OFF):
    //       primary dmg ~123, 18% lifesteal ~22 HP, 70% cleave vs 3.5 armor ~86 dmg.
    //   - With R4 Jinada (+175 -> 324 total raw):
    //       primary dmg ~268, 18% lifesteal ~48 HP, 70% cleave vs 3.5 armor ~187 dmg!
    let (mut s, [bh, primary, behind]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(15)
            .learn(Ab::JINADA, 4)
            .items(["item_bfury", "item_lifesteal"]),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(120)
            .items(["item_heart", "item_heart"]),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(260)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: Jinada autocast OFF -> base attack lifesteal (~22 HP) and cleave (~86 dmg).
    s.hero(bh).toggle_auto(Ab::JINADA);
    s.set_hp(bh, 300);
    let hp_ctrl = s.observe(bh).hp;
    let m_ctrl = s.checkpoint();
    s.hero(bh).attack(primary).until_hit_on(primary);
    s.hero(bh).stop();
    (s.observe(bh).hp - hp_ctrl).assert_in(Interval::data(
        "Control without Jinada: Morbid Mask 18% lifesteal (~30 HP incl. windup regen)",
        24..=36,
    ));
    s.observe_damage_since(m_ctrl, behind)
        .assert_in(Interval::data(
            "Control without Jinada: Battle Fury cleave (~71 dmg)",
            65..=78,
        ));

    // With Jinada autocast ON (+175 physical): lifesteal jumps to ~58 HP and cleave to ~159 dmg!
    s.hero(bh).toggle_auto(Ab::JINADA).refresh_hero(true, true);
    s.hero(primary).refresh_hero(false, true);
    s.hero(behind).refresh_hero(false, true);
    s.advance(100.ms());
    s.set_hp(bh, 300);
    let hp_jin = s.observe(bh).hp;
    let m_jin = s.checkpoint();
    s.hero(bh).attack(primary).until_hit_on(primary);
    s.hero(bh).stop();
    (s.observe(bh).hp - hp_jin).assert_in(Interval::data(
        "With R4 Jinada: Morbid Mask 18% lifesteal includes Jinada (~58 HP)",
        43..=62,
    ));
    s.observe_damage_since(m_jin, behind)
        .assert_in(Interval::data(
            "With R4 Jinada: Battle Fury cleave includes Jinada (~159 dmg)",
            145..=172,
        ));
}

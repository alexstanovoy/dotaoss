//! Oracle E (`oracle_purifying_flames`) tests: rank sweep, non-lethal ally / lethal enemy,
//! L15L enemy-only amp, L20L cooldown, stackable HoTs, Fate's Edict combo, BKB, dispel,
//! Linken's/Lotus, and spell/heal amp algebra.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, ItemId, Team};
use dotaoss_testkit::{DurationExt, Interval, arena_east, arena_offset};

use super::{duel, lina_foe, oracle_base, sven_ally, trio};

#[test]
fn purifying_flames_rank_sweep_damage_mana_cooldown_and_heal() {
    // Ranks 1..4: damage 90/180/270/360, heal_per_sec 15/25/35/45 over 10s (150/250/350/450),
    // mana 60/65/70/75, CD 2.5s, cast point 0.1s.
    // On L1 Lina (28.5% MR -> 0.715): 64.35, 128.7, 193.05, 257.4.
    let expected: [(u8, std::ops::RangeInclusive<i32>, i32); 4] = [
        (1, 64..=65, 60),
        (2, 128..=129, 65),
        (3, 193..=194, 70),
        (4, 257..=258, 75),
    ];
    for (rank, dmg_range, mana_cost) in expected {
        let (mut s, [oracle, foe]) = duel(
            oracle_base(10).learn(Ab::PURIFYING_FLAMES, rank),
            lina_foe(300),
        );
        s.hero(oracle).set_vitals(None, Some(300));
        let mark = s.checkpoint();
        s.hero(oracle)
            .cast_on(Ab::PURIFYING_FLAMES, foe)
            .until_cast();
        s.observe(oracle).mana.assert_in(Interval::data(
            "Flames rank mana",
            (300 - mana_cost - 1)..=(300 - mana_cost + 2),
        ));
        s.observe(oracle)
            .ability(Ab::PURIFYING_FLAMES)
            .cooldown
            .assert_in(Interval::data("2.5s CD", 2350.ms()..=2500.ms()));
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::PURIFYING_FLAMES)
            .assert_in(Interval::data("Flames rank dmg", dmg_range));
    }

    // Verify full 10s HoT heals 450 HP at rank 4 (shielded by Fate's Edict so 0 initial damage).
    let (mut s, [oracle, ally, _]) = trio(
        oracle_base(10).skills(&[(Ab::FATES_EDICT, 4), (Ab::PURIFYING_FLAMES, 4)]),
        sven_ally(250).item("item_vitality_booster"), // 680 + 250 = 930 HP, L1 Sven regen ~2.45/s
        lina_foe(600),
    );
    s.hero(ally).set_vitals(Some(100), None);
    s.hero(oracle).cast_on(Ab::FATES_EDICT, ally).until_cast();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, ally)
        .until_cast();
    s.wait_for_effect_end(ally, Ef::ORACLE_PURIFYING_FLAMES, 12.s());
    // 100 + 450 HoT + ~24.5 regen over 10s = ~574.5 -> 565..=585.
    s.observe(ally)
        .hp
        .assert_in(Interval::data("100 + 450 HoT + ~25 regen", 565..=585));
}

#[test]
fn purifying_flames_hot_heals_4_5_every_tenth_of_a_second() {
    // R4 HoT: 45 HP/s in 0.1s ticks of 4.5 on a Fate's Edict'd allied creep (0 damage, 0.5 HP/s
    // regen). Dota's tick phase against the observed cast frame shifts by up to a frame between
    // runs (1 tick by frame 2 in one run, none by frame 3 in another), so each read admits the
    // one tick that may or may not have landed. A once-a-second lump of 45 would read 100 at 0.17s.
    let (mut s, [oracle, _foe]) = duel(
        oracle_base(10).skills(&[(Ab::FATES_EDICT, 4), (Ab::PURIFYING_FLAMES, 4)]),
        lina_foe(1200),
    );
    let creep = s.spawn_demo_melee_creep(oracle, Team::Radiant, arena_east(200));
    s.advance(100.ms());
    s.hero(oracle).cast_on(Ab::FATES_EDICT, creep).until_cast();
    s.set_hp(creep, 100);
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, creep)
        .until_cast();
    s.observe_unit(creep).hp.assert_eq(100);
    s.advance(150.ms());
    s.observe_unit(creep)
        .hp
        .assert_in(Interval::data("1-2 ticks of 4.5 by 0.17s", 104..=109));
    s.advance(900.ms());
    s.observe_unit(creep)
        .hp
        .assert_in(Interval::data("10-11 ticks by 1.07s", 145..=150));
    s.advance(2.s());
    s.observe_unit(creep)
        .hp
        .assert_in(Interval::data("30-31 ticks by 3.07s", 236..=241));
}

#[test]
fn purifying_flames_hot_continues_after_oracle_dies() {
    // Same creep schedule as `purifying_flames_hot_heals_4_5_every_tenth_of_a_second`, with Oracle
    // dead right after the cast: 10-11 ticks by frame 32. (The `suicide` cheat costs dotaoss a
    // tick the VScript export does not, so dotaoss reads frame 33, on its 11th tick: 150.)
    let (mut s, [oracle, _foe]) = duel(
        oracle_base(10).skills(&[(Ab::FATES_EDICT, 4), (Ab::PURIFYING_FLAMES, 4)]),
        lina_foe(1200),
    );
    let creep = s.spawn_demo_melee_creep(oracle, Team::Radiant, arena_east(200));
    s.advance(100.ms());
    s.hero(oracle).cast_on(Ab::FATES_EDICT, creep).until_cast();
    s.set_hp(creep, 100);
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, creep)
        .until_cast();
    s.hero(oracle).suicide();
    s.advance(1050.ms());
    s.observe_unit(creep)
        .has_effect(Ef::ORACLE_PURIFYING_FLAMES)
        .assert_true();
    s.observe_unit(creep)
        .hp
        .assert_in(Interval::data("10-11 HoT ticks", 145..=150));
}

#[test]
fn purifying_flames_non_lethal_on_ally_and_lethal_on_enemy() {
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(10).learn(Ab::PURIFYING_FLAMES, 4),
        sven_ally(250),
        lina_foe(400),
    );
    // Low-HP ally survives at >= 1 HP and heals well above starting 50 HP.
    s.hero(ally).set_vitals(Some(50), None);
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, ally)
        .until_cast();
    s.observe(ally).alive.assert_true();
    s.observe(ally).hp.assert_eq(1);
    s.observe(ally)
        .has_effect(Ef::ORACLE_PURIFYING_FLAMES)
        .assert_true();
    s.advance(4.s());
    // 1 + 4.5 per HoT tick + ~12 regen; Dota's tick phase admits tick 40 or not (189 / 194).
    s.observe(ally)
        .hp
        .assert_in(Interval::data("1 + 39-40 HoT ticks + regen", 188..=194));

    // Low-HP enemy dies immediately to Purifying Flames.
    s.hero(oracle).refresh();
    s.hero(foe).set_vitals(Some(100), None);
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, foe)
        .until_cast();
    s.observe(foe).alive.assert_false();
}

#[test]
fn purifying_flames_l15l_enemy_only_damage_and_l20l_cooldown() {
    // Build 7029: L15L (special_bonus_unique_oracle_8) gives +25% damage ONLY against enemies:
    // - L1 Sven ally (27% MR): 360 * 0.73 = 262.8 -> 262..=263 both before and after L15L.
    // - L1 Lina foe (28.5% MR): 360 * 0.715 = 257.4 -> 257..=258 before, 450 * 0.715 = 321.75 -> 321..=322 after.
    // L20L (special_bonus_unique_oracle_5): CD 2.5s -> 1.5s.
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(20).learn(Ab::PURIFYING_FLAMES, 4),
        sven_ally(250),
        lina_foe(400),
    );

    let m_ally0 = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, ally)
        .until_cast();
    s.observe_damage_since(m_ally0, ally)
        .by_ability(Ab::PURIFYING_FLAMES)
        .assert_in(Interval::data("ally base 360 * 0.73 = 262.8", 262..=263));

    s.hero(oracle).refresh();
    let m_foe0 = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, foe)
        .until_cast();
    s.observe_damage_since(m_foe0, foe)
        .by_ability(Ab::PURIFYING_FLAMES)
        .assert_in(Interval::data("foe base 360 * 0.715 = 257.4", 257..=258));

    // Learn L15L and L20L in test body (UpgradeAbility in live Dota).
    s.hero(oracle)
        .talent("special_bonus_unique_oracle_8")
        .talent("special_bonus_unique_oracle_5")
        .refresh();
    s.hero(ally).set_vitals(Some(680), None);
    s.hero(foe).set_vitals(Some(620), None);

    let m_ally1 = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, ally)
        .until_cast();
    s.observe(oracle)
        .ability(Ab::PURIFYING_FLAMES)
        .cooldown
        .assert_in(Interval::data("L20L 1.5s CD", 1350.ms()..=1500.ms()));
    s.observe_damage_since(m_ally1, ally)
        .by_ability(Ab::PURIFYING_FLAMES)
        .assert_in(Interval::data("ally unchanged by L15L", 262..=263));

    s.hero(oracle).refresh();
    let m_foe1 = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, foe)
        .until_cast();
    s.observe_damage_since(m_foe1, foe)
        .by_ability(Ab::PURIFYING_FLAMES)
        .assert_in(Interval::data("foe +25% 450 * 0.715 = 321.75", 321..=322));
}

#[test]
fn purifying_flames_stacks_hots_and_fortunes_end_dispels_enemy_hot() {
    // Two casts on Fate's Edict'd ally stack HoT independently (90 HP/s -> ~180 HP in 2.0s).
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(10)
            .skills(&[
                (Ab::FORTUNES_END, 4),
                (Ab::FATES_EDICT, 4),
                (Ab::PURIFYING_FLAMES, 4),
            ])
            .item("item_refresher"),
        sven_ally(250).item("item_vitality_booster"),
        lina_foe(400),
    );
    s.hero(ally).set_vitals(Some(100), None);
    s.hero(oracle).cast_on(Ab::FATES_EDICT, ally).until_cast();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, ally)
        .until_cast();
    s.hero(oracle).use_item("item_refresher").until_cast();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, ally)
        .until_cast();
    s.advance(2.s());
    // 100 + ~180 (2 stacks * 45/s * 2s) + ~5 regen = ~285 (1 stack would only reach ~195).
    s.observe(ally).hp.assert_in(Interval::data(
        "2 stacked Purifying Flames HoTs over 2s",
        270..=310,
    ));

    // Classic E -> Q combo on enemy: Fortune's End Basic Dispels enemy's Purifying Flames HoT.
    s.hero(oracle).refresh();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, foe)
        .until_cast();
    s.observe(foe)
        .has_effect(Ef::ORACLE_PURIFYING_FLAMES)
        .assert_true();
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
    s.hero(oracle).stop();
    s.wait_effect(foe, Ef::ORACLE_FORTUNES_END);
    s.observe(foe)
        .has_effect(Ef::ORACLE_PURIFYING_FLAMES)
        .assert_false();
}

#[test]
fn purifying_flames_bkb_ally_and_bkb_enemy() {
    // Build 7029:
    // - Already-BKB'd ally CAN be targeted by Purifying Flames (applies HoT, 40% damage).
    // - Already-BKB'd enemy takes 40% damage (360 * 0.715 * 0.40 = 102.96) and gets HoT.
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(10).learn(Ab::PURIFYING_FLAMES, 4),
        sven_ally(250).item("item_black_king_bar"),
        lina_foe(400).item("item_black_king_bar"),
    );

    s.hero(ally).use_item("item_black_king_bar").until_cast();
    let m_ally = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, ally)
        .until_cast();
    s.observe(ally)
        .has_effect(Ef::ORACLE_PURIFYING_FLAMES)
        .assert_true();
    // L1 Sven (27% MR) + BKB (60% MR): 360 * 0.73 * 0.40 = 105.12.
    s.observe_damage_since(m_ally, ally)
        .by_ability(Ab::PURIFYING_FLAMES)
        .assert_in(Interval::data(
            "BKB ally 360 * 0.73 * 0.40 = 105.12",
            104..=106,
        ));

    s.hero(oracle).refresh();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_foe = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, foe)
        .until_cast();
    s.observe(foe)
        .has_effect(Ef::ORACLE_PURIFYING_FLAMES)
        .assert_true();
    s.observe_damage_since(m_foe, foe)
        .by_ability(Ab::PURIFYING_FLAMES)
        .assert_in(Interval::data(
            "BKB foe 360 * 0.715 * 0.40 = 102.96",
            102..=104,
        ));
}

#[test]
fn purifying_flames_spell_amp_mr_and_holy_locket_heal_amp() {
    // Kaya (+6% spell amp) + Cloak (18% multiplicative MR) on L1 Lina (28.5% MR):
    // 360 * 1.06 * 0.715 * 0.82 = 223.70 -> 223..=225.
    let (mut s, [oracle, foe]) = duel(
        oracle_base(10)
            .learn(Ab::PURIFYING_FLAMES, 4)
            .item("item_kaya"),
        lina_foe(300).item("item_cloak"),
    );
    let mark = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, foe)
        .until_cast();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::PURIFYING_FLAMES)
        .assert_in(Interval::data(
            "360 * 1.06 * 0.715 * 0.82 = 223.7",
            223..=225,
        ));

    // Holy Locket (+10% outgoing heal amp) amplifies Purifying Flames HoT: 450 * 1.10 = 495 over 10s.
    let (mut s2, [oracle2, ally2, _]) = trio(
        oracle_base(10)
            .skills(&[(Ab::FATES_EDICT, 4), (Ab::PURIFYING_FLAMES, 4)])
            .item("item_holy_locket"),
        sven_ally(250).item("item_vitality_booster"),
        lina_foe(600),
    );
    s2.hero(ally2).set_vitals(Some(100), None);
    s2.hero(oracle2)
        .cast_on(Ab::FATES_EDICT, ally2)
        .until_cast();
    s2.hero(oracle2)
        .cast_on(Ab::PURIFYING_FLAMES, ally2)
        .until_cast();
    s2.wait_for_effect_end(ally2, Ef::ORACLE_PURIFYING_FLAMES, 12.s());
    // 100 + 495 HoT + ~25 regen = ~620 (without Holy Locket was ~575).
    s2.observe(ally2).hp.assert_in(Interval::data(
        "100 + 495 Locket HoT + ~25 regen",
        610..=635,
    ));
}

#[test]
fn purifying_flames_linkens_lotus_range_and_negative_controls() {
    let (mut s, [oracle, foe]) = duel(
        oracle_base(10).learn(Ab::PURIFYING_FLAMES, 4),
        lina_foe(950).items([ItemId::LINKENS_SPHERE, ItemId::LOTUS_ORB]),
    );
    // Out of range (950 > 850) while rooted.
    s.hero(oracle).root_self(2.s());
    s.hero(oracle)
        .try_cast_on(Ab::PURIFYING_FLAMES, foe)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(oracle)
        .ability(Ab::PURIFYING_FLAMES)
        .cooldown
        .assert_eq(0.s());
    s.hero(oracle).stop();
    s.advance(1800.ms());

    // In range (400 <= 850): Linken's blocks.
    s.hero(foe).at(arena_east(400));
    let m_link = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, foe)
        .until_cast();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(14.s());
    s.observe_damage_since(m_link, foe)
        .by_ability(Ab::PURIFYING_FLAMES)
        .assert_eq(0);

    // Lotus reflects Purifying Flames back onto Oracle.
    s.hero(oracle).refresh();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let m_ref = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, foe)
        .until_cast();
    s.observe_damage_since(m_ref, oracle)
        .by_ability(Ab::PURIFYING_FLAMES)
        .assert_eq(244);
    s.observe(oracle)
        .has_effect(Ef::ORACLE_PURIFYING_FLAMES)
        .assert_true();

    // Insufficient mana (< 75) rejected.
    s.hero(oracle).refresh().set_vitals(None, Some(50));
    s.hero(oracle)
        .try_cast_on(Ab::PURIFYING_FLAMES, foe)
        .expect_any_rejected();

    // Targets creeps.
    s.hero(oracle).set_vitals(None, Some(500));
    let creep = s.spawn_demo_melee_creep(oracle, Team::Dire, arena_offset(0, 150));
    s.advance(100.ms());
    let m_creep = s.checkpoint();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, creep)
        .until_cast();
    s.observe_damage_since(m_creep, creep)
        .by_ability(Ab::PURIFYING_FLAMES)
        .assert_eq(360);
}

#[test]
fn purifying_flames_skadi_anti_heal_reduces_hot() {
    // Eye of Skadi applies 50% restoration reduction for 3.0s on attack hit.
    // Over 2.0s of Purifying Flames HoT (90 base heal): 90 * 0.50 = 45 (+ ~2.5 reduced regen).
    let (mut s, [oracle, ally, foe]) = trio(
        oracle_base(10).skills(&[(Ab::FATES_EDICT, 4), (Ab::PURIFYING_FLAMES, 4)]),
        sven_ally(250).item("item_vitality_booster"),
        lina_foe(400).item("item_skadi"),
    );
    s.hero(foe).attack(ally).until_hit();
    s.hero(foe).stop();
    s.hero(ally).set_vitals(Some(100), None);
    s.hero(oracle).cast_on(Ab::FATES_EDICT, ally).until_cast();
    s.hero(oracle)
        .cast_on(Ab::PURIFYING_FLAMES, ally)
        .until_cast();
    s.advance(2.s());
    // 100 + 45 reduced HoT + ~3 reduced regen = ~148 (unreduced would be ~195).
    s.observe(ally).hp.assert_in(Interval::data(
        "100 + 90*0.50 Skadi HoT + ~3 regen",
        138..=162,
    ));
}

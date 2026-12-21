//! Section F: R — Rupture (`bloodseeker_rupture`).

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, arena_east, offset};

use super::bs_passive_vs_axe;

#[test]
fn rupture_rank_sweep_mana_cd_duration_initial_and_movement_damage() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 125 / 175 / 225, CD = 75 / 70 / 65s, cast_point = 0.4s, cast_range = 800.
    // duration = 7 / 9 / 11s, hp_pct = 10% current HP, movement_damage_pct = 45 / 50 / 55%.
    for (rank, mana_cost, cd_s, dur_s, move_pct) in [
        (1u8, 125, 75u64, 7u64, 45),
        (2, 175, 70, 9, 50),
        (3, 225, 65, 11, 55),
    ] {
        let (mut s, [bs, axe]) = bs_passive_vs_axe(18, &[(Ab::RUPTURE, rank)], 500);
        s.hero(bs).set_vitals(None, Some(400));
        s.hero(axe)
            .item(ItemId::HEART)
            .item("item_cloak")
            .item("item_platemail");
        s.advance(100.ms());
        // L1 Axe (25 STR = 700) + Heart (+40 STR = 800) + One Man Army (+6 STR from base+Platemail armor = 120) = 1620 HP!
        s.observe(axe).max_hp.assert_eq(1620);

        let m_cast = s.checkpoint();
        s.hero(bs).cast_on(Ab::RUPTURE, axe).until_cast();
        s.observe(bs).mana.assert_in(Interval::data(
            "400 - mana_cost + 0.4s cast-point regen",
            (400 - mana_cost)..=(400 - mana_cost + 2),
        ));
        s.observe(bs)
            .ability(Ab::RUPTURE)
            .cooldown
            .assert_in(Interval::data(
                "Rupture CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(axe)
            .has_effect(Ef::BLOODSEEKER_RUPTURE)
            .assert_true();
        // Initial damage = 10% of 1620 = 162 Pure (ignores Cloak & Platemail)!
        s.observe_damage_since(m_cast, axe)
            .by_ability(Ab::RUPTURE)
            .assert_eq(162);

        // Move 200u -> exact 200 * move_pct / 100 Pure damage (90 / 100 / 110)!
        let m_move = s.checkpoint();
        s.hero(axe).at(arena_east(700));
        s.advance(0.4.s());
        s.observe_damage_since(m_move, axe)
            .by_ability(Ab::RUPTURE)
            .assert_eq(200 * move_pct / 100);

        // Duration check: active at dur_s - 0.8s, expired by dur_s + 0.3s.
        s.advance(Duration::from_millis(dur_s * 1000 - 1100));
        s.observe(axe)
            .has_effect(Ef::BLOODSEEKER_RUPTURE)
            .assert_true();
        s.advance(1.0.s());
        s.observe(axe)
            .has_effect(Ef::BLOODSEEKER_RUPTURE)
            .assert_false();
    }
}

#[test]
fn rupture_force_staff_long_blink_cap_lethality_and_caster_death() {
    // 1. Force Staff (600u) deals 600 * 55% = 330 Pure damage!
    //    Jump > 1300u (2000u) deals 0 damage!
    //    Also check 1000u Blink (< 1300u): deals 550 Pure vs damage_cap_amount = 200!
    let (mut s, [bs, axe]) = bs_passive_vs_axe(18, &[(Ab::RUPTURE, 3)], 500);
    s.hero(axe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::FORCE_STAFF)
        .item("item_blink");
    s.hero(axe).face_toward(arena_east(1200));
    s.advance(100.ms());

    s.hero(bs).cast_on(Ab::RUPTURE, axe).until_cast();
    let m_fs = s.checkpoint();
    s.hero(axe)
        .use_item_on(ItemId::FORCE_STAFF, axe)
        .until_cast();
    s.advance(0.8.s());
    s.observe_damage_since(m_fs, axe)
        .by_ability(Ab::RUPTURE)
        .assert_eq(330);

    // Jump > 1300u (1100 -> -300 = 1400u on flat arena line): 0 damage!
    let m_tp = s.checkpoint();
    s.hero(axe).at(arena_east(-300));
    s.advance(0.4.s());
    s.observe_damage_since(m_tp, axe)
        .by_ability(Ab::RUPTURE)
        .assert_eq(0);

    // 1000u jump (< 1300u cap: -300 -> 700 = 1000u): deals full 1000 * 55% = 550 Pure (not capped at 200)!
    let m_blk = s.checkpoint();
    s.hero(axe).at(arena_east(700));
    s.advance(0.4.s());
    s.observe_damage_since(m_blk, axe)
        .by_ability(Ab::RUPTURE)
        .assert_eq(550);

    // Caster death does NOT cancel Rupture — moving still deals Pure damage and CAN kill Axe!
    s.hero(axe).at(arena_east(500));
    s.advance(0.4.s());
    s.hero(bs).suicide();
    s.wait_death(bs);
    s.hero(axe).set_vitals(Some(50), None);
    s.advance(100.ms());
    s.hero(axe).at(arena_east(700)); // 200u * 55% = 110 Pure > 50 HP -> lethal!
    s.wait_for_death(axe, 1.s());
    s.observe(axe).alive.assert_false();
}

#[test]
fn rupture_scepter_charges_hp_pct_cd_and_l20r_cast_range() {
    // 1. Without L20R (cast_range = 800): casting at east(1100) makes Bloodseeker walk east!
    let (mut s, [bs, axe]) = bs_passive_vs_axe(20, &[(Ab::RUPTURE, 3)], 1100);
    s.hero(axe).item(ItemId::HEART);
    s.hero(bs).cast_on(Ab::RUPTURE, axe).until_cast();
    s.observe(bs)
        .pos
        .assert_outside(ARENA_WEST, dotaoss_proto::Fixed::from_int(200));

    // 2. With L20R TalentSlot::of::<5>() (+400 cast range -> 1200) + Aghanim's Scepter
    //    (2 charges, -10s CD -> 55s at R3, +5% initial HP% -> 15%):
    //    casts from ARENA_WEST onto east(1100) without moving, deals 15% of 1520 = 228 Pure,
    //    drops to 1 charge, and can cast 2nd charge after 0.25s interval (then 0 charges, ~55s restore)!
    let (mut s2, [bs2, axe2]) = bs_passive_vs_axe(20, &[(Ab::RUPTURE, 3)], 1100);
    s2.hero(bs2).talent(TalentSlot::of::<5>()).scepter();
    s2.hero(axe2).item(ItemId::HEART);
    s2.advance(100.ms());

    let m1 = s2.checkpoint();
    s2.hero(bs2).cast_on(Ab::RUPTURE, axe2).until_cast();
    s2.observe(bs2).pos.assert_eq(ARENA_WEST);
    s2.observe(bs2).ability(Ab::RUPTURE).charges.assert_eq(1);
    s2.observe_damage_since(m1, axe2)
        .by_ability(Ab::RUPTURE)
        .assert_eq(228);

    // 2nd charge castable after the 0.25s cast interval!
    s2.advance(0.4.s());
    s2.hero(bs2).cast_on(Ab::RUPTURE, axe2).until_cast();
    s2.observe(bs2).ability(Ab::RUPTURE).charges.assert_eq(0);

    // At 0 charges, a 3rd cast is rejected (0 damage) and charge restores at 55s (not base 65s)!
    s2.advance(0.4.s());
    let m3 = s2.checkpoint();
    s2.hero(bs2).try_cast_on(Ab::RUPTURE, axe2).allow_rejected();
    s2.advance(0.5.s());
    s2.observe_damage_since(m3, axe2)
        .by_ability(Ab::RUPTURE)
        .assert_eq(0);
    // Advance 52.5s (total ~54s since 1st cast < 55s restore): still 0 charges; +3s (> 55s, < base 65s): 1 charge!
    s2.advance(52.5.s());
    s2.observe(bs2).ability(Ab::RUPTURE).charges.assert_eq(0);
    s2.advance(3.s());
    s2.observe(bs2).ability(Ab::RUPTURE).charges.assert_eq(1);
}

/// Live Dota 7029 verified (probe P-07): acquiring Aghanim's Scepter creates Rupture's 2-charge
/// pool at full capacity once live's 3-tick pool initialization think settles (`settle_charge_pool`),
/// allowing two back-to-back Rupture casts immediately without waiting 55 s for a recharge.
#[test]
fn rupture_scepter_starts_with_two_charges_after_pool_settles() {
    let (mut s, [bs, axe]) = bs_passive_vs_axe(18, &[(Ab::RUPTURE, 3)], 500);
    // In-test control: before Scepter, Rupture has 0 charges and is level 3.
    s.observe(bs).ability(Ab::RUPTURE).level.assert_eq(3);
    s.observe(bs).ability(Ab::RUPTURE).charges.assert_eq(0);

    // Acquire Scepter without refreshing and wait past live's 3-tick charge-pool init think.
    s.hero(bs).scepter();
    s.settle_charge_pool();
    s.observe(bs).ability(Ab::RUPTURE).charges.assert_eq(2);

    // Both charges cast immediately back-to-back.
    s.hero(bs).cast_on(Ab::RUPTURE, axe).until_cast();
    s.observe(bs).ability(Ab::RUPTURE).charges.assert_eq(1);
    s.advance(0.6.s());
    s.hero(bs).cast_on(Ab::RUPTURE, axe).until_cast();
    s.observe(bs).ability(Ab::RUPTURE).charges.assert_eq(0);
}

#[test]
fn rupture_bkb_undispellable_linkens_lotus_status_resist_and_creep() {
    // 1. Pierces BKB (initial 10% + movement Pure) and is undispellable even by Strong Dispel!
    //    Axe + Heart (+40 STR) + BKB (+10 STR) + One Man Army (+1 STR) = 1720 max HP -> 10% = 172 Pure!
    let (mut s, [bs, axe]) = bs_passive_vs_axe(18, &[(Ab::RUPTURE, 3)], 500);
    s.hero(axe).item(ItemId::HEART).item("item_black_king_bar");
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    let m_init = s.checkpoint();
    s.hero(bs).cast_on(Ab::RUPTURE, axe).until_cast();
    s.observe(axe)
        .has_effect(Ef::BLOODSEEKER_RUPTURE)
        .assert_true();
    s.observe_damage_since(m_init, axe)
        .by_ability(Ab::RUPTURE)
        .assert_eq(172);
    let m_mov = s.checkpoint();
    s.hero(axe).at(arena_east(700));
    s.advance(0.4.s());
    s.observe_damage_since(m_mov, axe)
        .by_ability(Ab::RUPTURE)
        .assert_eq(110);

    // Strong dispel does NOT remove Rupture!
    s.hero(axe).dispel(true, false);
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::BLOODSEEKER_RUPTURE)
        .assert_true();

    // 2. Linken's blocks 1st Scepter charge, 2nd charge lands!
    let (mut s2, [bs2, axe2]) = bs_passive_vs_axe(18, &[(Ab::RUPTURE, 3)], 500);
    s2.hero(bs2).scepter().refresh_hero(true, true);
    s2.hero(axe2)
        .item(ItemId::HEART)
        .item(ItemId::LINKENS_SPHERE);
    s2.advance(100.ms());
    s2.hero(bs2).cast_on(Ab::RUPTURE, axe2).until_cast();
    s2.observe(axe2)
        .has_effect(Ef::BLOODSEEKER_RUPTURE)
        .assert_false();
    s2.observe(bs2).ability(Ab::RUPTURE).charges.assert_eq(1);
    s2.advance(0.4.s());
    s2.hero(bs2).cast_on(Ab::RUPTURE, axe2).until_cast();
    s2.observe(axe2)
        .has_effect(Ef::BLOODSEEKER_RUPTURE)
        .assert_true();

    // 3. Lotus Orb reflects Rupture onto Bloodseeker (and Linken's on Bloodseeker blocks reflection).
    let (mut s3, [bs3, axe3]) = bs_passive_vs_axe(18, &[(Ab::RUPTURE, 3)], 500);
    s3.hero(bs3).item(ItemId::HEART);
    s3.hero(axe3).item(ItemId::HEART).item("item_lotus_orb");
    s3.hero(axe3)
        .use_item_on("item_lotus_orb", axe3)
        .until_cast();
    s3.hero(bs3).cast_on(Ab::RUPTURE, axe3).until_cast();
    s3.advance(100.ms());
    s3.observe(axe3)
        .has_effect(Ef::BLOODSEEKER_RUPTURE)
        .assert_true();
    s3.observe(bs3)
        .has_effect(Ef::BLOODSEEKER_RUPTURE)
        .assert_true();

    // 4. Status Resistance (SnY 16%): R1 7.0s -> 5.88s; AND can target enemy lane creep!
    let (mut s4, [bs4, axe4]) = bs_passive_vs_axe(6, &[(Ab::RUPTURE, 1)], 500);
    s4.hero(axe4)
        .item(ItemId::HEART)
        .item("item_sange_and_yasha");
    let creep = s4.spawn_demo_melee_creep(bs4, Team::Dire, offset(ARENA_WEST, 0, 300));
    s4.hero(bs4).cast_on(Ab::RUPTURE, axe4).until_cast();
    s4.advance(5.4.s());
    s4.observe(axe4)
        .has_effect(Ef::BLOODSEEKER_RUPTURE)
        .assert_true();
    s4.advance(0.8.s()); // 6.2s > 5.88s (< base 7.0s)
    s4.observe(axe4)
        .has_effect(Ef::BLOODSEEKER_RUPTURE)
        .assert_false();

    s4.hero(bs4)
        .refresh_hero(true, true)
        .cast_on(Ab::RUPTURE, creep)
        .until_cast();
    s4.observe(creep)
        .has_effect(Ef::BLOODSEEKER_RUPTURE)
        .assert_true();
}

#[test]
fn rupture_bloodrage_spell_amp_and_lotus_scepter_probe() {
    // 1. Check whether Bloodrage (+24% spell amp) amplifies Rupture initial 10% HP damage & movement damage!
    //    Axe max HP = 1520 -> 10% = 152; with +24% spell amp = 188.48 -> 189.
    //    200u move * 55% = 110; with +24% spell amp = 136.4 -> 137.
    let (mut s, [bs, axe]) = bs_passive_vs_axe(18, &[(Ab::BLOODRAGE, 4), (Ab::RUPTURE, 3)], 500);
    s.hero(axe).item(ItemId::HEART);
    s.hero(bs).cast(Ab::BLOODRAGE).until_cast();
    let m_init = s.checkpoint();
    s.hero(bs).cast_on(Ab::RUPTURE, axe).until_cast();
    s.observe_damage_since(m_init, axe)
        .by_ability(Ab::RUPTURE)
        .assert_eq(189);
    let m_mov = s.checkpoint();
    s.hero(axe).at(arena_east(700));
    s.advance(0.4.s());
    s.observe_damage_since(m_mov, axe)
        .by_ability(Ab::RUPTURE)
        .assert_eq(137);

    // 2. Lotus Orb target carrying Scepter reflecting non-Scepter Bloodseeker's Rupture:
    //    does reflected Rupture deal 15% (reflector's Scepter!) or 10% (caster's non-Scepter)?
    //    L18 BS max HP = 200 + floor(24 + 17*2.7)*20 = 200 + 69*20 = 1580.
    //    10% = 158, 15% = 237!
    let (mut s2, [bs2, axe2]) = bs_passive_vs_axe(18, &[(Ab::RUPTURE, 3)], 500);
    s2.hero(axe2)
        .item(ItemId::HEART)
        .item("item_lotus_orb")
        .scepter();
    s2.advance(100.ms());
    s2.observe(bs2).max_hp.assert_eq(1580);
    s2.hero(axe2)
        .use_item_on("item_lotus_orb", axe2)
        .until_cast();
    let m_ref = s2.checkpoint();
    s2.hero(bs2).cast_on(Ab::RUPTURE, axe2).until_cast();
    s2.advance(100.ms());
    s2.observe_damage_since(m_ref, bs2)
        .by_ability(Ab::RUPTURE)
        .assert_eq(158);
}

#[test]
#[ignore = "pv3 RED: Rupture snapshots Spell Amp at cast instead of per movement tick (live Dota 7029: 137, dotaoss: 110)"]
fn rupture_mid_debuff_bloodrage_spell_amp() {
    // Control: casting Bloodrage BEFORE Rupture amplifies 200u movement Pure damage to 137 in both engines.
    let (mut s, [bs, axe]) = bs_passive_vs_axe(18, &[(Ab::BLOODRAGE, 4), (Ab::RUPTURE, 3)], 500);
    s.hero(axe).item(ItemId::HEART);
    s.hero(bs).cast(Ab::BLOODRAGE).until_cast();
    s.hero(bs).cast_on(Ab::RUPTURE, axe).until_cast();
    let mc = s.checkpoint();
    s.hero(axe).at(arena_east(700));
    s.advance(0.4.s());
    s.observe_damage_since(mc, axe)
        .by_ability(Ab::RUPTURE)
        .assert_eq(137);

    // Wait for Bloodrage & Rupture to end, then cast Rupture FIRST and Bloodrage AFTER.
    // Live Dota 7029 evaluates movement damage spell amp dynamically -> 137; dotaoss snapshots -> 110.
    s.wait_for_effect_end(axe, Ef::BLOODSEEKER_RUPTURE, 12.s());
    s.hero(bs).refresh_hero(true, true);
    s.hero(axe).at(arena_east(500)).set_pools(100, 100);
    s.hero(bs).cast_on(Ab::RUPTURE, axe).until_cast();
    s.hero(bs).cast(Ab::BLOODRAGE).until_cast();
    let m_mov = s.checkpoint();
    s.hero(axe).at(arena_east(700));
    s.advance(0.4.s());
    s.observe_damage_since(m_mov, axe)
        .by_ability(Ab::RUPTURE)
        .assert_eq(137);
}

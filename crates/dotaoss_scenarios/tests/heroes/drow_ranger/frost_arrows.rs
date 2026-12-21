//! Section B: Q — Frost Arrows (`drow_ranger_frost_arrows`) + Aghanim's Scepter (Hypothermia).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::fx;

/// Active-attack 1v1 arena vs ranged L1 Lina (zero melee damage block, MS 290, armor 23/6 = 3.833 -> keep 0.813).
fn drow_vs_lina(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [dotaoss_testkit::SeatHandle; 2]) {
    let mut d = Seat::rad(HeroId::DROW_RANGER).held().no_auto_attack();
    if lvl > 1 {
        d = d.level(lvl);
    }
    if !skills.is_empty() {
        d = d.skills(skills);
    }
    TestServer::arena([d, Seat::dire(HeroId::LINA).east(dx).held().no_auto_attack()])
        .facing_each_other()
        .build()
}

#[test]
fn frost_arrows_rank_sweep_mana_slow_bonus_damage_duration_and_l10r_mana_talent() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 9 / 10 / 11 / 12, bonus Physical dmg = 12 / 18 / 24 / 30, slow = -15 / -25 / -35 / -45%, dur = 1.5s.
    // Use ranged L1 Lina (base MS 290, armor 23/6 = 3.833 -> phys keep 0.813, zero melee block!).
    // Note: manual `cast_on(Ab::FROST_ARROWS, tgt)` waits causally via `wait_health_decrease` because
    // Dota attributes orb bonus physical damage to the attack rather than a separate ability inflictor.
    for (rank, mana_cost, slow_pct, bonus_dmg) in [
        (1u8, 9, 15, 12),
        (2, 10, 25, 18),
        (3, 11, 35, 24),
        (4, 12, 45, 30),
    ] {
        let (mut s, [drow, lina]) = drow_vs_lina(7, &[(Ab::FROST_ARROWS, rank)], 450);
        s.hero(drow).set_vitals(None, Some(200));
        s.hero(lina).item(ItemId::HEART);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(drow).cast_on(Ab::FROST_ARROWS, lina);
        // 0.5s attack point + 450/1250 = 0.36s flight = ~0.86s impact; at 1.05s arrow has landed (~0.2s into 1.5s slow).
        s.advance(1.05.s());
        s.hero(drow).hold();

        s.observe(drow).mana.assert_in(Interval::data(
            "Frost Arrows mana cost + regen",
            (200 - mana_cost - 1)..=(200 - mana_cost + 3),
        ));
        s.observe(lina)
            .has_effect(Ef::FROST_ARROWS_SLOW)
            .assert_true();
        let expected_ms = 290 * (100 - slow_pct) / 100;
        s.observe(lina).move_speed.assert_in(Interval::data(
            "Frost Arrows slowed MS on Lina (290 base)",
            fx(expected_ms - 2)..=fx(expected_ms + 2),
        ));
        // L7 Drow base dmg = 27..34 + 46 AGI = 73..80 attack + bonus_dmg; Lina phys keep ~0.813!
        let lo = (72 + bonus_dmg) * 79 / 100;
        let hi = (82 + bonus_dmg) * 84 / 100;
        s.observe_damage_since(m, lina).assert_in(Interval::data(
            "Frost Arrows total physical hit on Lina",
            lo..=hi,
        ));

        // 1.5s duration (~0.2s elapsed at 1.05s -> 1.3s remaining): active at +0.7s, expired at +1.7s!
        s.advance(0.7.s());
        s.observe(lina)
            .has_effect(Ef::FROST_ARROWS_SLOW)
            .assert_true();
        s.advance(1.0.s());
        s.observe(lina)
            .has_effect(Ef::FROST_ARROWS_SLOW)
            .assert_false();
        s.observe(lina).move_speed.assert_eq(fx(290));
    }

    // L10R TalentSlot::of::<1>() (`special_bonus_unique_drow_ranger_7`, -18% mana cost -> 12 * 0.82 = 9.84 -> ~10 mana)!
    let (mut s2, [drow2, lina2]) = drow_vs_lina(10, &[(Ab::FROST_ARROWS, 4)], 450);
    s2.hero(drow2).talent(TalentSlot::of::<1>());
    s2.hero(lina2).item(ItemId::HEART);
    s2.hero(drow2).set_vitals(None, Some(200));
    s2.advance(100.ms());
    s2.hero(drow2).cast_on(Ab::FROST_ARROWS, lina2);
    s2.advance(1.05.s());
    s2.hero(drow2).hold();
    s2.observe(drow2).mana.assert_in(Interval::data(
        "L10R -18% Frost Arrows mana cost (~10 mana)",
        189..=193,
    ));
}

#[test]
fn frost_arrows_autocast_bkb_ethereal_basic_dispel_and_status_resist() {
    // 1. Autocast Frost Arrows spends mana & applies slow on normal attack!
    let (mut s, [drow, lina]) = drow_vs_lina(7, &[(Ab::FROST_ARROWS, 4)], 450);
    s.hero(lina).item(ItemId::HEART).item("item_ghost");
    s.hero(drow)
        .toggle_auto(Ab::FROST_ARROWS)
        .set_vitals(None, Some(200));
    s.advance(100.ms());
    s.hero(drow).attack(lina).until_hit_on(lina);
    s.hero(drow).hold();
    s.advance(100.ms());
    s.observe(lina)
        .has_effect(Ef::FROST_ARROWS_SLOW)
        .assert_true();
    s.observe(drow).mana.assert_in(Interval::data(
        "Autocast R4 Frost Arrows spends 12 mana",
        187..=192,
    ));

    // Basic dispel removes Frost Arrows slow!
    s.hero(lina).dispel(false, false);
    s.advance(100.ms());
    s.observe(lina)
        .has_effect(Ef::FROST_ARROWS_SLOW)
        .assert_false();

    // Ethereal (`item_ghost`): manual Frost Arrows is rejected safely (0 damage, no slow)!
    s.hero(drow).toggle_auto(Ab::FROST_ARROWS);
    s.hero(lina).use_item("item_ghost").until_cast();
    s.observe(lina).ethereal.assert_true();
    let m_eth = s.checkpoint();
    s.hero(drow)
        .try_cast_on(Ab::FROST_ARROWS, lina)
        .allow_rejected();
    s.advance(0.6.s());
    s.observe_damage_since(m_eth, lina).assert_eq(0);
    s.observe(lina)
        .has_effect(Ef::FROST_ARROWS_SLOW)
        .assert_false();

    // 2. BKB suppresses Frost Arrows slow (`move_speed` stays 290; debuff stays dormant)!
    let (mut s2, [drow2, lina2]) = drow_vs_lina(7, &[(Ab::FROST_ARROWS, 4)], 450);
    s2.hero(lina2)
        .item(ItemId::HEART)
        .item("item_black_king_bar");
    s2.hero(lina2).use_item("item_black_king_bar").until_cast();
    s2.advance(100.ms());
    s2.hero(drow2).cast_on(Ab::FROST_ARROWS, lina2);
    s2.advance(1.05.s());
    s2.hero(drow2).hold();
    s2.observe(lina2).move_speed.assert_eq(fx(290));

    // 3. SnY (16% Status Resistance) shortens 1.5s slow to 1.26s!
    let (mut s3, [drow3, lina3]) = drow_vs_lina(7, &[(Ab::FROST_ARROWS, 4)], 450);
    s3.hero(lina3)
        .item("item_sange_and_yasha")
        .item(ItemId::HEART);
    s3.hero(drow3).toggle_auto(Ab::FROST_ARROWS);
    s3.advance(100.ms());
    s3.hero(drow3).attack(lina3).until_hit_on(lina3);
    s3.hero(drow3).hold();
    s3.advance(0.9.s());
    s3.observe(lina3)
        .has_effect(Ef::FROST_ARROWS_SLOW)
        .assert_true();
    s3.advance(0.45.s()); // 1.35s > 1.26s (< base 1.5s)
    s3.observe(lina3)
        .has_effect(Ef::FROST_ARROWS_SLOW)
        .assert_false();
}

#[test]
fn frost_arrows_scepter_hypothermia_stacks_anti_heal_death_burst_and_lapse_no_burst() {
    // Aghanim's Scepter Hypothermia (Dota 7.42a build 7029):
    // - Max 7 stacks, 7.0s duration, +22 Physical bonus dmg per stack, -13% health restoration per stack.
    // - Death bursts 70 Magical dmg / stack + 40% slow (2.0s) in 650u.
    // - Lapsing on a survivor does NOT burst!
    let (mut s, [drow, victim, bystander]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(18)
            .learn(Ab::FROST_ARROWS, 4)
            .scepter()
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::HEART)
            .item("item_mekansm")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(600) // 200u east of Pudge (< 650u burst radius)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(drow).toggle_auto(Ab::FROST_ARROWS);
    s.advance(100.ms());

    // Land 3 autocast Frost Arrows hits -> 3 stacks of Hypothermia (-39% restoration)!
    for _ in 0..3 {
        s.hero(drow).attack(victim).until_hit_on(victim);
        s.hero(drow).hold();
    }
    s.advance(100.ms());
    s.observe(victim)
        .has_effect(Ef::FROST_ARROWS_HYPOTHERMIA)
        .assert_true();

    // Mekansm heals 250 base; with 3 Hypothermia stacks (-39%) heals ~153 HP (not 250)!
    s.hero(victim).set_vitals(Some(500), None);
    s.advance(100.ms());
    let hp_pre = s.observe(victim).hp;
    s.hero(victim).use_item("item_mekansm").until_cast();
    s.advance(100.ms());
    (s.observe(victim).hp - hp_pre).assert_in(Interval::data(
        "Mekansm 250 heal reduced by 3x13% Hypothermia (~153)",
        138..=172,
    ));

    // Kill victim with a 4th Frost Arrow while 3 Hypothermia stacks are active -> bursts 3..4 * 70 = 210..280 Magical
    // onto Sven at 200u (27% MR -> 153..204) and slows Sven by 40% (325 * 0.6 = 195 MS) for 2.0s!
    // The burst's stack count is pinned by
    // `frost_arrows_hypothermia_death_burst_counts_the_killing_arrows_stack` (pv3 RED).
    s.hero(victim).set_vitals(Some(10), None);
    s.hero(drow).attack(victim);
    s.wait_death(victim);
    s.hero(drow).hold();
    s.advance(400.ms());
    s.observe(bystander)
        .has_effect(Ef::FROST_ARROWS_HYPOTHERMIA_SLOW)
        .assert_true();
    s.observe(bystander).move_speed.assert_in(Interval::data(
        "40% Hypothermia burst slow on Sven (~195)",
        fx(193)..=fx(197),
    ));
    s.advance(2.1.s());
    s.observe(bystander)
        .has_effect(Ef::FROST_ARROWS_HYPOTHERMIA_SLOW)
        .assert_false();

    // 2. Hypothermia stacks that lapse on a survivor after 7.0s do NOT burst!
    let (mut s2, [drow2, victim2, bystander2]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(18)
            .learn(Ab::FROST_ARROWS, 4)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN).east(700).held().no_auto_attack(),
    ])
    .build();
    s2.hero(drow2).toggle_auto(Ab::FROST_ARROWS);
    s2.hero(drow2).attack(victim2).until_hit_on(victim2);
    s2.hero(drow2).hold();
    s2.advance(100.ms());
    s2.observe(victim2)
        .has_effect(Ef::FROST_ARROWS_HYPOTHERMIA)
        .assert_true();
    let m_lapse = s2.checkpoint();
    s2.advance(7.5.s());
    s2.observe(victim2)
        .has_effect(Ef::FROST_ARROWS_HYPOTHERMIA)
        .assert_false();
    s2.observe_damage_since(m_lapse, bystander2).assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Hypothermia death burst ignores the killing arrow's stack (live Dota 7029: 4 stacks = 205 on Sven, dotaoss: 3 stacks = 154)"]
fn frost_arrows_hypothermia_death_burst_counts_the_killing_arrows_stack() {
    // Live Dota 7029: the Frost Arrow that kills a 3-stack victim adds its 4th stack before the
    // death burst -> 4 * 70 Magical on Sven (L1 MR 26.6%) = 205.5 -> 205.
    // dotaoss bursts with the 3 stacks present before the kill -> 3 * 70 * 0.734 = 154.
    let (mut s, [drow, victim, bystander]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(18)
            .learn(Ab::FROST_ARROWS, 4)
            .scepter()
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(600) // 200u east of Pudge (< 650u burst radius)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(drow).toggle_auto(Ab::FROST_ARROWS);
    s.advance(100.ms());
    for _ in 0..3 {
        s.hero(drow).attack(victim).until_hit_on(victim);
        s.hero(drow).hold();
    }
    s.advance(100.ms());
    // Control: 3 Hypothermia stacks sit on Pudge and nothing has burst onto Sven yet (both engines).
    s.observe(victim)
        .has_effect(Ef::FROST_ARROWS_HYPOTHERMIA)
        .assert_true();
    let m_burst = s.checkpoint();
    s.advance(100.ms());
    s.observe_damage_since(m_burst, bystander).assert_eq(0);

    s.hero(victim).set_vitals(Some(10), None);
    s.hero(drow).attack(victim);
    s.wait_death(victim);
    s.hero(drow).hold();
    s.advance(400.ms());
    s.observe_damage_since(m_burst, bystander).assert_eq(205);
}

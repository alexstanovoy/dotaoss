//! Lycan Summon Wolves tests: all 4 ranks (HP/dmg/MS/MR/BAT/mana/CD), R3 invisibility + fade delay,
//! R4 Cripple (slow, 8 Magical vs 8 Physical DoT, dispel, Maledict), talents (L10L/L15R/L25L),
//! Shard (+1 wolf + Hightail evasion/MS/phased/MKB True Strike, non-retroactive), recast replacement,
//! and owner death persistence (build 7029).

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{WOLF_KEYS, fx, lycan_passive_vs};

#[test]
fn lycan_summon_wolves_all_ranks_mana_cd_hp_ms_mr_and_replacement() {
    // Summon Wolves: mana 115/120/125/130, CD 30s all ranks, count 2, duration 50s.
    //   R1: HP 325, MS 400, MR 45%
    //   R2: HP 375, MS 420, MR 50%
    //   R3: HP 425, MS 440, MR 55%
    //   R4: HP 475, MS 460, MR 60%
    // Recasting replaces previous wolves!
    // Give foe Gem of True Sight so foe can always target R3/R4 invisible wolves cleanly.
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN).level(8),
        Seat::dire(HeroId::LION).east(500).item("item_gem"),
    ])
    .passive()
    .build();

    let ranks: [(usize, i32, i32, i32, i32); 4] = [
        // (idx, mana, hp, ms, mr_pct)
        (0, 115, 325, 400, 45),
        (1, 120, 375, 420, 50),
        (2, 125, 425, 440, 55),
        (3, 130, 475, 460, 60),
    ];

    let mut prev_wolf = None;
    for (idx, mana_cost, exp_hp, exp_ms, mr_pct) in ranks {
        s.hero(lycan)
            .learn(Ab::SUMMON_WOLVES, 1)
            .refresh_hero(true, true)
            .set_vitals(None, Some(300));
        s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();

        s.observe(lycan).mana.assert_in(Interval::data(
            "Summon Wolves mana cost",
            (300 - mana_cost)..=(300 - mana_cost + 3),
        ));
        s.observe(lycan)
            .ability(Ab::SUMMON_WOLVES)
            .cooldown
            .assert_in(Interval::data("Summon Wolves 30s CD", 29.6.s()..=30.0.s()));

        // Previous rank's wolves were replaced on recast!
        if let Some(old_w) = prev_wolf {
            s.observe(old_w).alive.assert_false();
        }

        let w0 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[idx], 0);
        let w1 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[idx], 1);
        s.unit(w0).hold();
        s.unit(w1).hold();
        s.observe(w0).max_hp.assert_eq(exp_hp);
        s.observe(w0).move_speed.assert_eq(fx(exp_ms));
        s.observe(w1).alive.assert_true();

        // Hit BOTH wolves with 100 Magical so ordinal swap between dotaoss/Dota never confounds w0!
        let m_mr = s.checkpoint();
        s.hero(foe).hit(w0, 100, DamageKind::Magical);
        s.hero(foe).hit(w1, 100, DamageKind::Magical);
        let exp_mag = 100 - mr_pct;
        s.observe_damage_since(m_mr, w0).assert_in(Interval::data(
            "Wolf magic resistance check",
            (exp_mag - 1)..=(exp_mag + 1),
        ));

        prev_wolf = Some(w0);
    }
}

#[test]
#[ignore = "pv3 RED: dotaoss adds KV wolf_damage minus the unit's minimum damage as bonus damage, so R1-R4 wolves average 23/33/43/53 (+L10L 67) instead of live unit 22/28/34/40 (+L10L 54)"]
fn lycan_summon_wolves_exact_base_damage_all_ranks_and_l10l() {
    // Live Dota 7029 wolves keep their npc_dota_lycan_wolf1..4 unit damage
    // (21-23 / 27-29 / 33-35 / 39-41): R1..R4 average 22 / 28 / 34 / 40, R4 + L10L (+14) = 54.
    // dotaoss grants `wolf_damage` 22/32/42/52 minus the unit minimum 21/27/33/39 as bonus damage:
    // 23 / 33 / 43 / 53, and 67 with L10L.
    let (mut s, [lycan, _]) = lycan_passive_vs(HeroId::LION, 900, 12, &[]);

    for (idx, exp_hp, exp_dmg) in [(0, 325, 22), (1, 375, 28), (2, 425, 34), (3, 475, 40)] {
        s.hero(lycan)
            .learn(Ab::SUMMON_WOLVES, 1)
            .refresh_hero(true, true)
            .cast(Ab::SUMMON_WOLVES)
            .until_cast();
        let w = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[idx], 0);
        s.unit(w).hold();
        // Control: the rank's wolf unit spawned with its exact max HP in both engines.
        s.observe(w).max_hp.assert_eq(exp_hp);
        s.observe(w).attack_damage.assert_in(Interval::data(
            "Live Dota 7029 wolf unit average damage",
            exp_dmg..=exp_dmg,
        ));
    }

    // L10L (+14 wolf dmg): R4 wolf = 40 + 14 = 54 (dotaoss 67)!
    s.hero(lycan)
        .talent(TalentSlot(0))
        .refresh_hero(true, true)
        .cast(Ab::SUMMON_WOLVES)
        .until_cast();
    let w_l10 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 0);
    s.unit(w_l10).hold();
    s.observe(w_l10).attack_damage.assert_in(Interval::data(
        "Live Dota 7029 R4 + L10L wolf damage (40 + 14 = 54)",
        54..=54,
    ));
}

#[test]
fn lycan_summon_wolves_r3_invisibility_fade_delay_after_attack() {
    // R4 wolf fades invisible after 2.0s, breaks invis on attack, stays visible at 1.6s,
    // and re-fades invisible by 2.3s!
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(8)
            .learn(Ab::SUMMON_WOLVES, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let w0 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 0);
    let w1 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 1);
    s.unit(w0).hold();
    s.unit(w1).hold();
    s.advance(2.3.s());
    s.observe(w0).invisible.assert_true();

    // Attacking breaks wolf invisibility; stop & step away -> still visible at 1.6s, invisible at 2.3s!
    s.unit(w0).attack(foe).until_hit_on(foe);
    s.unit(w0).stop().at(arena_east(-200)).hold();
    s.observe(w0).invisible.assert_false();
    s.advance(1.6.s());
    s.observe(w0).invisible.assert_false();
    s.advance(700.ms());
    s.observe(w0).invisible.assert_true();
}

#[test]
#[ignore = "pv3 RED: R3/R4 Summon Wolves spawn immediately invisible in dotaoss instead of fading after 2.0s"]
fn lycan_summon_wolves_r4_spawn_visible_and_fade_after_2s() {
    // Live Dota 7029: R4 wolves spawn VISIBLE (invisible=false at t=0.1s) and fade invisible at 2.0s.
    // dotaoss (configure_lycan_wolf) applies LYCAN_WOLF_INVIS immediately on spawn (invisible=true at t=0.1s).
    let (mut s, [lycan, _]) = lycan_passive_vs(HeroId::LION, 900, 8, &[(Ab::SUMMON_WOLVES, 4)]);
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let w0 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 0);
    s.unit(w0).hold();

    // Immediately after spawn (0.1s < 2.0s fade_delay): MUST be visible!
    s.advance(100.ms());
    s.observe(w0).invisible.assert_false();

    // Positive control: after 2.3s fade, invisible=true in BOTH engines!
    s.advance(2.2.s());
    s.observe(w0).invisible.assert_true();
}

#[test]
fn lycan_summon_wolves_l15r_hp_shard_count_hightail_evasion_and_mkb_true_strike() {
    // L15R (+375 wolf HP: 475 -> 850), Shard (+1 wolf -> 3 wolves + Hightail: 50s CD, 6s dur,
    // 100% evasion, 550 min MS, +20 AS, phased, undispellable), and MKB True Strike piercing Hightail!
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(25)
            .learn(Ab::SUMMON_WOLVES, 4)
            .talent(TalentSlot(3))
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .items([ItemId::HEART, ItemId::HEART])
            .item("item_gem")
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let w0 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 0);
    let w1 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 1);
    let w2 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 2);
    s.unit(w0).hold();
    s.unit(w1).hold();
    s.unit(w2).hold();

    s.observe(w0).max_hp.assert_eq(475 + 375);
    s.observe(w2).alive.assert_true();
    s.observe(w0).phased.assert_false();

    // Activate Hightail on w0: 550 MS, phased, 50s CD, undispellable by basic dispel, 100% evasion!
    s.unit(w0)
        .cast(Ab::LYCAN_WOLF_HIGHTAIL)
        .until_effect(w0, Ef::LYCAN_WOLF_HIGHTAIL);
    s.observe(w0).move_speed.assert_eq(fx(550));
    s.observe(w0).phased.assert_true();
    s.observe(w0).invisible.assert_false();
    s.observe(w0)
        .ability(Ab::LYCAN_WOLF_HIGHTAIL)
        .cooldown
        .assert_in(Interval::data("Hightail 50s CD", 49.5.s()..=50.0.s()));

    // Basic dispel does NOT remove Hightail.
    s.unit(w0).dispel(false, true);
    s.advance(100.ms());
    s.observe(w0)
        .has_effect(Ef::LYCAN_WOLF_HIGHTAIL)
        .assert_true();

    // Lion without MKB misses 100% of attacks on Hightailed wolf (0 damage over 2.5s)!
    let m_evade = s.checkpoint();
    s.hero(foe).attack(w0);
    s.advance(2.5.s());
    s.hero(foe).stop();
    s.observe_damage_since(m_evade, w0).by_attack().assert_eq(0);

    // Give Lion MKB + Hyperstone: True Strike (80% pierce) lands hits through Hightail 100% evasion!
    s.hero(foe)
        .item(ItemId::MONKEY_KING_BAR)
        .item("item_hyperstone");
    let m_mkb = s.checkpoint();
    s.hero(foe).attack(w0).until_hit_on(w0);
    s.hero(foe).stop();
    s.observe_damage_since(m_mkb, w0).by_attack().assert_ge(1);

    // Hightail expires at 6.0s total -> phased=false, MS returns to 460.
    s.wait_effect_end(w0, Ef::LYCAN_WOLF_HIGHTAIL);
    s.observe(w0).phased.assert_false();
    s.observe(w0).move_speed.assert_eq(fx(460));
}

#[test]
fn lycan_summon_wolves_l25l_reduces_wolf_bat_without_changing_lycan_cadence() {
    // L25L (`special_bonus_unique_lycan_2`): -25% wolf BAT (R1 wolf 1.2s -> 0.9s, +33% faster attacks).
    // Use R1 wolf (22 dmg in BOTH engines -> 18.6 dmg/hit vs L1 Lion):
    //   6.0s at 1.2s BAT -> 5 hits (~93 dmg);
    //   6.0s at 0.9s BAT -> 6..=7 hits (~120..=135 dmg, strictly > 105!).
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(25)
            .learn(Ab::SUMMON_WOLVES, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let w0 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[0], 0);
    let w1 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[0], 1);
    s.unit(w1).at(arena_east(-300)).hold();
    s.unit(w0).at(arena_east(40)).hold();

    // Base 1.2s BAT over 6.0s -> 5 attacks (~93 dmg, strictly <= 104).
    let m_base = s.checkpoint();
    s.unit(w0).attack(foe);
    s.advance(6.0.s());
    s.unit(w0).stop();
    s.observe_damage_since(m_base, foe)
        .by_attack()
        .assert_in(Interval::data(
            "R1 wolf 1.2s BAT 5 hits over 6.0s (~93 dmg)",
            78..=104,
        ));

    // Learn L25L (-25% wolf BAT -> 0.9s BAT) and summon a fresh R1 wolf (talents apply at summon):
    // 6..=7 attacks over 6.0s = ~112..=145 dmg!
    s.hero(lycan)
        .talent(TalentSlot(6))
        .refresh_hero(true, true)
        .cast(Ab::SUMMON_WOLVES)
        .until_cast();
    let w_fast = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[0], 0);
    let w_fast2 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[0], 1);
    s.unit(w_fast2).at(arena_east(-300)).hold();
    s.unit(w_fast).at(arena_east(40)).hold();
    let m_fast = s.checkpoint();
    s.unit(w_fast).attack(foe);
    s.advance(6.0.s());
    s.unit(w_fast).stop();
    s.observe_damage_since(m_fast, foe)
        .by_attack()
        .assert_in(Interval::data(
            "R1 wolf L25L 0.9s BAT 6..=7 hits over 6.0s (~125 dmg)",
            108..=145,
        ));
}

#[test]
#[ignore = "pv3 RED: dotaoss sync_wolf_hightail retroactively grants Shard Hightail to already-living wolves"]
fn lycan_summon_wolves_shard_hightail_does_not_apply_retroactively_to_living_wolves() {
    // Live Dota 7029: acquiring Shard while wolves are already alive does NOT unlock Hightail on
    // those living wolves (only newly summoned wolves get Hightail).
    // dotaoss (sync_wolf_hightail) retroactively adds LYCAN_WOLF_HIGHTAIL to living wolves.
    let (mut s, [lycan, _]) = lycan_passive_vs(HeroId::LION, 900, 15, &[(Ab::SUMMON_WOLVES, 4)]);
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let old_w = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 0);
    s.unit(old_w).hold();

    // Acquire Shard AFTER old_w was spawned -> old_w must NOT be able to cast Hightail!
    s.hero(lycan).shard();
    s.advance(200.ms());
    s.unit(old_w)
        .try_cast(Ab::LYCAN_WOLF_HIGHTAIL)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(old_w)
        .has_effect(Ef::LYCAN_WOLF_HIGHTAIL)
        .assert_false();

    // Positive control: freshly summoned wolf AFTER Shard CAN cast Hightail (passes in both engines!).
    s.hero(lycan)
        .refresh_hero(true, true)
        .cast(Ab::SUMMON_WOLVES)
        .until_cast();
    let new_w = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 0);
    s.unit(new_w).hold();
    s.unit(new_w)
        .cast(Ab::LYCAN_WOLF_HIGHTAIL)
        .until_effect(new_w, Ef::LYCAN_WOLF_HIGHTAIL);
    s.observe(new_w).move_speed.assert_eq(fx(550));
}

#[test]
fn lycan_summon_wolves_r4_maledict_and_cripple_proc_slow_and_dispel() {
    // 1. Enemy Witch Doctor Maledict curses and damages player-controlled Lycan wolves!
    // 2. R4 wolf Cripple (20% proc, 4.0s dur, -15% MS, Basic dispellable): with L25L + Assault Cuirass
    //    aura, 2 wolves attack ~22 times in 6.0s (guaranteed PRD proc!), verify WD slowed (300 -> 255)
    //    and took Cripple DoT, and Basic dispel restores MS to 300!
    // NOTE: EffectId::LYCAN_WOLF_CRIPPLE maps to `modifier_lycan_summon_wolves_critical_strike` (wolf
    // passive) in ids.txt instead of live Dota's `modifier_lycan_summon_wolves_crit_maim`, so we
    // assert Cripple DoT + WD move_speed directly.
    let (mut s, [lycan, wd]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(25)
            .learn(Ab::SUMMON_WOLVES, 4)
            .talent(TalentSlot(6)) // L25L -25% wolf BAT (0.675s) for rapid deterministic PRD procs
            .item("item_assault")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WITCH_DOCTOR)
            .east(200)
            .level(12)
            .learn(Ab::MALEDICT, 4)
            .items([ItemId::HEART, ItemId::HEART, ItemId::HEART])
            .item("item_gem")
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let w0 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 0);
    let w1 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 1);
    s.unit(w1).hold();
    s.unit(w0).at(arena_east(120)).hold();

    // Witch Doctor casts Maledict on wolf w0 -> curses & damages wolf!
    let m_mal = s.checkpoint();
    s.hero(wd)
        .cast_on(Ab::MALEDICT, arena_east(120))
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m_mal, w0)
        .by_ability(Ab::MALEDICT)
        .assert_ge(1);

    // Let single wolf w0 attack WD for 9.0s (~17 hits -> guaranteed Cripple proc!),
    // verify WD slowed (1..=4 concurrent -15% Cripple stacks -> 120..=255 MS) and Cripple DoT > 0,
    // and Basic dispel removes all Cripple stacks (MS returns to 300)!
    let m_crip = s.checkpoint();
    s.unit(w0).attack(wd);
    s.advance(9.0.s());
    s.unit(w0).stop();
    s.observe_damage_since(m_crip, wd)
        .by_ability(Ab::LYCAN_WOLF_CRIPPLE)
        .assert_ge(1);
    s.observe(wd).move_speed.assert_in(Interval::data(
        "1..=4 concurrent -15% Cripple stacks on 300 MS WD",
        fx(120)..=fx(255),
    ));

    // Basic dispel removes Cripple immediately -> MS returns to 300.
    s.hero(wd).dispel(false, false);
    s.advance(100.ms());
    s.observe(wd).move_speed.assert_eq(fx(300));
}

#[test]
#[ignore = "pv3 RED: R4 Wolf Cripple stacks independently per proc on live Dota 7029 (<=210 MS vs dotaoss 255 MS)"]
fn lycan_summon_wolves_r4_cripple_stacks_independently_across_procs() {
    // Live Dota 7029 ground truth: every Cripple proc adds an independent 4.0s -15% MS debuff
    // instance! With 3 Shard wolves + L25L + AC attacking for 3.6s (< 4.0s duration, ~21 hits -> ~4 procs),
    // >= 2 procs overlap on WD (MS <= 210)!
    // dotaoss (StackPolicy::Replace) caps Cripple at 1 stack (always 255 MS).
    let (mut s, [lycan, wd]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(25)
            .learn(Ab::SUMMON_WOLVES, 4)
            .talent(TalentSlot(6))
            .shard()
            .item("item_assault")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WITCH_DOCTOR)
            .east(220)
            .items([ItemId::HEART, ItemId::HEART, ItemId::HEART])
            .item("item_gem")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Positive control: WD starts at 300 MS in both engines.
    s.observe(wd).move_speed.assert_eq(fx(300));

    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let w0 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 0);
    let w1 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 1);
    let w2 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 2);
    s.unit(w0).hold();
    s.unit(w1).hold();
    s.unit(w2).hold();
    s.unit(w0).attack(wd);
    s.unit(w1).attack(wd);
    s.unit(w2).attack(wd);
    // 3.8s < 4.0s Cripple duration so every proc overlaps (~20 hits -> 2..=6 procs -> MS in 100..=210)!
    s.advance(3.8.s());
    s.unit(w0).stop();
    s.unit(w1).stop();
    s.unit(w2).stop();
    s.observe(wd).move_speed.assert_in(Interval::data(
        "2..=6 overlapping -15% Cripple procs within 3.6s (MS <= 210, dotaoss caps at 255)",
        fx(100)..=fx(210),
    ));
}

#[test]
#[ignore = "pv3 RED: R4 Wolf Cripple DoT deals 8 Magical per second on live Dota 7029 (24 per proc vs a 35-armor Lion; 48/72 for 2/3 procs), while dotaoss deals 8 Physical (~2.6 per tick, at most ~36 in total)"]
fn lycan_summon_wolves_r4_cripple_dot_is_magical_not_physical() {
    // Live Dota 7029 ground truth: every Cripple proc is an independent 4-tick 8 Magical DoT.
    //   vs L1 Lion + 2x Platemail + Shiva (35 armor, phys mult 0.323, MR 27.375% -> mag mult 0.72625):
    //     live: 8 * 0.72625 = 5.81 -> reads 6 per tick, 24 per proc; ~19 wolf hits at 20% PRD give
    //     >= 2 procs (live 7029 runs read 48 and 72).
    //     dotaoss (8 Physical vs 35 armor, one refreshed instance): 2.58 per tick, <= 14 ticks <= ~36.
    let (mut s, [lycan, foe_armor]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(25)
            .learn(Ab::SUMMON_WOLVES, 4)
            .talent(TalentSlot(6)) // L25L -25% wolf BAT for high hit rate
            .item("item_assault")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .items([ItemId::HEART, ItemId::HEART])
            .item("item_platemail")
            .item("item_platemail")
            .item("item_shivas_guard")
            .item("item_gem")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Positive control: Lion has 3 + 10 + 10 + 17 (Shiva) - 5 (AC aura) = 35 armor in BOTH engines!
    s.observe(foe_armor).armor.assert_eq(fx(35));

    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let w0 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 0);
    let w1 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 1);
    s.unit(w0).hold();
    s.unit(w1).hold();

    // Single R4 wolf attacks foe_armor for 10.0s (~19 hits), then stop and let Cripple expire (4.5s).
    let m_crip = s.checkpoint();
    s.unit(w0).attack(foe_armor);
    s.advance(10.0.s());
    s.unit(w0).stop();
    s.advance(4.5.s());
    s.observe_damage_since(m_crip, foe_armor)
        .by_ability(Ab::LYCAN_WOLF_CRIPPLE)
        .assert_in(Interval::data(
            "Live Dota 7029 Cripple 8 Magical DoT: 24 per proc vs 35-armor Lion, >= 2 procs",
            40..=200,
        ));
}

#[test]
#[ignore = "pv3 RED: dotaoss wolf UnitDef sets hp_regen = 0.5/tick (15 HP/s, 30x too high) instead of live 0.5 HP/s"]
fn lycan_summon_wolves_have_0_5_base_hp_regen_not_15_per_second() {
    // Live Dota 7029: Summon Wolves have 0.5 HP/s base health regen (wounded to 100 HP -> 101..=103 HP after 3.0s).
    // dotaoss (lycan/definition.rs:19) sets UnitDef::hp_regen = Fixed::from_ratio(1, 2) per-tick = 15.0 HP/s
    // (30x too high: wounded to 100 HP -> 145 HP after 3.0s!).
    let (mut s, [lycan, _]) = lycan_passive_vs(HeroId::LION, 900, 8, &[(Ab::SUMMON_WOLVES, 1)]);
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let w0 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[0], 0);
    s.unit(w0).hold();

    // Positive control: R1 wolf max HP = 325 and MS = 400 in both engines.
    s.observe(w0).max_hp.assert_eq(325);
    s.observe(w0).move_speed.assert_eq(fx(400));

    // Wound wolf to 100 HP and wait 3.0s: 0.5 HP/s * 3.0s = +1.5 HP -> 101..=103 HP (dotaoss gets 145!).
    s.unit(w0).set_vitals(Some(100), None);
    s.advance(3.0.s());
    s.observe(w0).hp.assert_in(Interval::data(
        "Live Dota 7029 wolf 0.5 HP/s base regen over 3.0s (+1.5 HP)",
        100..=104,
    ));
}

#[test]
#[ignore = "pv3 RED: dotaoss despawns Summon Wolves immediately when Lycan dies instead of letting them live 50s"]
fn lycan_summon_wolves_persist_after_lycan_death_and_expire_at_50s() {
    // Live Dota 7029: Wolves persist when Lycan dies and expire naturally at 50s wolf_duration.
    // dotaoss (clear_lycan_state) despawns all wolves immediately on Lycan death.
    let (mut s, [lycan, _]) = lycan_passive_vs(HeroId::LION, 900, 8, &[(Ab::SUMMON_WOLVES, 4)]);
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let w0 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 0);
    s.unit(w0).hold();

    // Positive control: wolf is alive while Lycan is alive.
    s.observe(w0).alive.assert_true();

    s.hero(lycan).suicide();
    s.wait_death(lycan);
    s.advance(1.s());
    s.observe(w0).alive.assert_true();

    // Still alive at 48.5s total, expired by 51.0s total.
    s.advance(47.5.s());
    s.observe(w0).alive.assert_true();
    s.advance(2.5.s());
    s.observe(w0).alive.assert_false();
}

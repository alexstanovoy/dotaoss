//! Comprehensive protocol-only causal E2E tests for Sniper (`npc_dota_hero_sniper`).
//!
//! Verified against live Dota 7.42a (`build 7029`).

mod dotaoss_only;

use dotaoss_proto::ItemSlot;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_scenarios::helpers::{quiet, sturdy};
use dotaoss_testkit::{Interval, SeatSpec, fixed, item};

fn me() -> Seat {
    Seat::rad(Hero::SNIPER)
}

fn lina_at(dx: i32) -> Seat {
    Seat::dire(Hero::LINA).east(dx)
}

// =============================================================================
// 1. Base Stats, Level Growth, and Innate (Keen Scope)
// =============================================================================

/// Build 7029 `npc_dota_hero_sniper`:
/// L1: STR 19 (HP 200 + 380 = 580), AGI 27 (armor 27/6 = 4.5, dmg 13..19 + 27 = 40..46 avg 43),
/// INT 15 (mana 75 + 180 = 255), MS 285.
/// L10 (+9 levels): STR 19 + 18 = 37 (HP 940), AGI 27 + 28.8 = 55.8 (armor 55.8/6 = 9.3,
/// avg dmg 16 + 55 = 71), INT 15 + 23.4 = 38.4 (floor 38 -> mana 75 + 456 = 531).
#[test]
fn sniper_base_stats_and_level_growth() {
    let (mut s, [hero, _foe]) = duel(me(), lina_at(600));
    s.observe(hero).max_hp.assert_eq(580);
    s.observe(hero).max_mana.assert_eq(255);
    s.observe(hero).armor.assert_eq(Fixed::from_ratio(27, 6));
    s.observe(hero).move_speed.assert_eq(fixed!(285));
    s.observe(hero).attack_damage.assert_eq(43);

    s.hero(hero).level(10);
    s.observe(hero).max_hp.assert_eq(940);
    s.observe(hero).max_mana.assert_eq(531);
    s.observe(hero).armor.assert_in(Interval::data(
        "L10 armor 55.8/6 = 9.3 Q16.16 rounding",
        Fixed::from_ratio(92_995, 10_000)..=Fixed::from_ratio(93_005, 10_000),
    ));
    s.observe(hero).attack_damage.assert_eq(71);
}

/// Innate Keen Scope (`1.50% + 0.05% * level` per `100u` distance):
/// - Attacking at 900u deals significantly more physical damage than at 200u.
/// - Scaling grows with hero level and bonus attack damage (Rapier), and is disabled by Break.
#[test]
fn sniper_keen_scope_distance_scaling_and_break() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(20)
            .learn(Ab::TAKE_AIM, 4)
            .item(Item::RAPIER)
            .held()
            .no_auto_attack(),
        lina_at(200).item("item_heart").passive(),
    ]);
    // L20 Sniper: AGI 27 + 19*3.2 = 87.8 (floor 87) -> base dmg 100..106 + 350 Rapier = 450..456.
    // Keen Scope at L20: 1.50 + 20*0.05 = 2.50% per 100u.
    // On Lina armor 3.5 (/1.21):
    // - At 200u (+5%): ~475 / 1.21 = 392.
    // - At 900u (+22.5%): ~554 / 1.21 = 458.
    // - Broken at 900u (+0%): ~453 / 1.21 = 374.
    let m_close = s.checkpoint();
    s.hero(hero).attack(foe).until_hit_on(foe);
    s.hero(hero).stop();
    s.observe_damage_since(m_close, foe)
        .assert_in(Interval::data("L20 Rapier Keen Scope at 200u", 380..=406));

    s.hero(foe).at(arena_east(900)).refresh_hero(true, true);
    s.advance(100.ms());
    let m_far = s.checkpoint();
    s.hero(hero).attack(foe).until_hit_on(foe);
    s.hero(hero).stop();
    s.observe_damage_since(m_far, foe)
        .assert_in(Interval::data("L20 Rapier Keen Scope at 900u", 448..=472));

    // Break disables Keen Scope at 900u.
    s.hero(foe).refresh_hero(true, true);
    s.break_passives(hero, 3.s());
    s.advance(100.ms());
    let m_brk = s.checkpoint();
    s.hero(hero).attack(foe).until_hit_on(foe);
    s.hero(hero).stop();
    s.observe_damage_since(m_brk, foe).assert_in(Interval::data(
        "L20 Rapier Broken at 900u (no Keen Scope)",
        365..=384,
    ));
}

// =============================================================================
// 2. Shrapnel (Q)
// =============================================================================

/// Shrapnel rank sweep (ranks 1..4):
/// - Mana 75, 3 charges (`AbilityCharges = 3`), cast range 1800, 1.2s delay (`0` damage at 0.7s).
/// - Slow: -10% / -15% / -20% / -25% on Lina (290 MS -> 261 / 246.5 / 232 / 217.5).
/// - Magical DoT: 30 / 45 / 60 / 75 dps (on Lina 28.5% MR: 21 / 32 / 43 / 54 per 1s tick).
/// - Timeline verified across delay, 1st tick, and 2nd tick.
#[test]
fn sniper_shrapnel_rank_sweep_mana_charges_delay_slow_and_dot() {
    let cases: [(u8, i32, i32, i32, i32, u8); 4] = [
        // (rank, target_dx, expected_ms_pct_left, tick_lo, tick_hi, charges_after)
        (1, 1400, 90, 21, 22, 2),
        (2, -350, 85, 32, 33, 1),
        (3, 1400, 80, 42, 44, 0),
        (4, -350, 75, 53, 55, 2),
    ];
    let (mut s, [hero, foe]) = duel(me().level(7).item("item_refresher"), lina_at(1400));
    // L7 Sniper: INT 15 + 6*2.6 = 30.6 (floor 30) -> max_mana = 75 + 360 = 435.
    let max_mana = 435;

    for (rank, dx, ms_pct, tick_lo, tick_hi, charges_after) in cases {
        if rank == 2 {
            // Move foe outside R1 zone and wait for any slow linger before R2.
            s.hero(foe).at(arena_east(dx));
            s.advance(2.3.s());
        } else if rank == 3 {
            // Move foe outside R2 zone and let R1 zone at east(1400) expire (10s total).
            s.hero(foe).at(arena_east(500));
            s.advance(8.0.s());
        } else if rank == 4 {
            // Refresher restores all 3 charges; let R2 zone at east(-350) expire before reusing.
            s.hero(foe).at(arena_east(500));
            s.hero(hero).use_item("item_refresher").until_cast();
            s.advance(8.0.s());
        }
        s.hero(foe).at(arena_east(dx)).refresh_hero(true, true);
        s.hero(hero).learn(Ab::SHRAPNEL, 1).set_pools(100, 100);
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(hero)
            .cast_on(Ab::SHRAPNEL, arena_east(dx))
            .until_cast();
        s.observe(hero).mana.assert_eq(max_mana - 75);
        s.observe(hero)
            .ability(Ab::SHRAPNEL)
            .charges
            .assert_eq(charges_after);

        // During 1.2s delay (at 0.7s): zero damage, no slow yet.
        s.advance(0.7.s());
        s.observe(foe).has_effect(Ef::SHRAPNEL_SLOW).assert_false();
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::SHRAPNEL)
            .assert_eq(0);

        // After 1.2s delay (at 1.5s): slow active + 1st tick landed.
        s.advance(0.8.s());
        s.observe(foe).has_effect(Ef::SHRAPNEL_SLOW).assert_true();
        s.observe(foe)
            .move_speed
            .assert_eq(Fixed::from_ratio(290 * ms_pct, 100));
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::SHRAPNEL)
            .assert_in(Interval::data(
                &format!("Shrapnel R{rank} 1st tick"),
                tick_lo..=tick_hi,
            ));

        // 1s later: 2nd tick landed (2x single tick).
        s.advance(1.0.s());
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::SHRAPNEL)
            .assert_in(Interval::data(
                &format!("Shrapnel R{rank} 2 ticks"),
                (tick_lo * 2)..=(tick_hi * 2),
            ));
    }
}

/// Live Dota 7029: `modifier_sniper_shrapnel_slow` is refreshed every tick inside the Shrapnel
/// aura (`0.05s` sticky) and clears immediately upon leaving the zone (already gone by `0.5s`,
/// MS back to `290`), despite legacy KV key `slow_duration = 2`.
#[test]
fn sniper_shrapnel_slow_clears_immediately_on_leaving_zone() {
    let (mut s, [hero, foe]) = duel(me().level(7).learn(Ab::SHRAPNEL, 4), lina_at(500));

    // Control (passes in both engines): R4 Shrapnel activates after 1.2s and slows Lina to 217.5.
    s.hero(hero)
        .cast_on(Ab::SHRAPNEL, arena_east(500))
        .until_cast();
    s.advance(1.5.s());
    s.observe(foe).has_effect(Ef::SHRAPNEL_SLOW).assert_true();
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(290 * 75, 100));

    // Move Lina outside the 475u radius to east(1400); live Dota 7029 clears slow within 0.1s.
    // Read at 0.2s too: a default 0.5s aura linger would still slow there, so "gone at 0.5s" alone
    // could not tell a 0.05s stickiness from Dota's default aura duration.
    s.hero(foe).at(arena_east(1400));
    s.advance(0.2.s());
    s.observe(foe).has_effect(Ef::SHRAPNEL_SLOW).assert_false();
    s.observe(foe).move_speed.assert_eq(fixed!(290));
    s.advance(0.3.s());
    s.observe(foe).has_effect(Ef::SHRAPNEL_SLOW).assert_false();
    s.observe(foe).move_speed.assert_eq(fixed!(290));
}

/// Shrapnel radius scaling (R1 400u vs R4 475u) and Gleipnir (+60 AoE -> 535u at R4).
#[test]
fn sniper_shrapnel_radius_scaling_and_gleipnir_aoe() {
    let (mut s, [hero, foe]) = duel(me().level(7).learn(Ab::SHRAPNEL, 1), lina_at(940));
    // Cast at east(500): foe at east(940) is 440u from center (> 400u R1 radius -> miss).
    s.hero(hero)
        .cast_on(Ab::SHRAPNEL, arena_east(500))
        .until_cast();
    s.advance(1.5.s());
    s.observe(foe).has_effect(Ef::SHRAPNEL_SLOW).assert_false();

    // Level to R4 (radius 475u > 440u): now hits foe at 440u from center.
    s.hero(hero).learn(Ab::SHRAPNEL, 3);
    s.hero(hero)
        .cast_on(Ab::SHRAPNEL, arena_east(500))
        .until_cast();
    s.advance(1.5.s());
    s.observe(foe).has_effect(Ef::SHRAPNEL_SLOW).assert_true();

    // Move foe to east(1010) (510u from center > 475u R4 radius): wait for linger to expire -> no slow.
    s.hero(foe).at(arena_east(1010));
    s.advance(2.5.s());
    s.observe(foe).has_effect(Ef::SHRAPNEL_SLOW).assert_false();

    // Equip Gleipnir (+60 AoE -> 535u > 510u): recast at east(500) now reaches 510u!
    s.hero(hero).item("item_gungir").refresh_hero(true, true);
    s.hero(hero)
        .cast_on(Ab::SHRAPNEL, arena_east(500))
        .until_cast();
    s.advance(1.5.s());
    s.observe(foe).has_effect(Ef::SHRAPNEL_SLOW).assert_true();
}

/// Shrapnel interactions:
/// - Two overlapping Shrapnel zones do NOT stack damage.
/// - Kaya (+6% spell amp) amplifies Shrapnel ticks.
/// - BKB reduces Shrapnel magical damage by 60% and suppresses slow; slow is undispellable.
/// - Refresher Orb restores all 3 Shrapnel charges.
#[test]
fn sniper_shrapnel_non_stacking_kaya_bkb_undispellable_and_refresher() {
    let (mut s, [hero, foe]) = duel(
        me().level(18)
            .learn(Ab::SHRAPNEL, 4)
            .items(["item_kaya", "item_refresher"]),
        lina_at(500).item("item_black_king_bar"),
    );

    // Cast two overlapping Shrapnel zones on foe.
    s.hero(hero)
        .cast_on(Ab::SHRAPNEL, arena_east(500))
        .until_cast();
    s.hero(hero)
        .cast_on(Ab::SHRAPNEL, arena_east(500))
        .until_cast();
    s.advance(1.5.s());
    s.observe(foe).has_effect(Ef::SHRAPNEL_SLOW).assert_true();

    // Strong dispel does NOT remove Shrapnel slow.
    s.dispel(foe, true, false);
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::SHRAPNEL_SLOW).assert_true();

    // Over 1.0s with two overlapping zones + Kaya (+6%): single tick 75 * 1.06 * 0.715 = 56.8 -> 56..58.
    let m1 = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::SHRAPNEL)
        .assert_in(Interval::data(
            "single non-stacking R4 Shrapnel + Kaya tick",
            55..=59,
        ));

    // Under BKB: 60% MR reduces 56.8 * 0.40 = 22.7 -> 22..24 damage per tick.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m2 = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::SHRAPNEL)
        .assert_in(Interval::data(
            "R4 Shrapnel + Kaya through BKB 60% MR",
            21..=24,
        ));

    // Spend 3rd charge -> 0 charges; Refresher restores all 3 charges.
    s.hero(hero)
        .cast_on(Ab::SHRAPNEL, arena_east(500))
        .until_cast();
    s.observe(hero).ability(Ab::SHRAPNEL).charges.assert_eq(0);
    s.hero(hero).use_item("item_refresher").until_cast();
    s.observe(hero).ability(Ab::SHRAPNEL).charges.assert_eq(3);
}

/// Shrapnel persists after Sniper dies and expires cleanly after its full 10.0s duration + 2.0s linger.
#[test]
fn sniper_shrapnel_persists_after_owner_death_and_expires_after_ten_seconds() {
    let (mut s, [hero, foe]) = duel(
        me().level(7).learn(Ab::SHRAPNEL, 4),
        lina_at(500).item("item_heart"),
    );
    s.hero(hero)
        .cast_on(Ab::SHRAPNEL, arena_east(500))
        .until_cast();
    // Kill Sniper during the 1.2s delay; zone still activates and deals full ticks.
    s.hero(hero).suicide();
    s.advance(1.5.s());
    s.observe(foe).has_effect(Ef::SHRAPNEL_SLOW).assert_true();

    let m_mid = s.checkpoint();
    s.advance(2.0.s());
    s.observe_damage_since(m_mid, foe)
        .by_ability(Ab::SHRAPNEL)
        .assert_in(Interval::data(
            "2 R4 Shrapnel ticks while owner dead",
            104..=112,
        ));

    // Zone lasts 10.0s from activation (t=1.2s..11.2s): at t=11.6s no more ticks; linger gone by t=13.6s.
    s.advance(8.2.s());
    let m_after = s.checkpoint();
    s.advance(2.2.s());
    s.observe_damage_since(m_after, foe)
        .by_ability(Ab::SHRAPNEL)
        .assert_eq(0);
    s.observe(foe).has_effect(Ef::SHRAPNEL_SLOW).assert_false();
}

/// Shrapnel talents:
/// - L20R (`special_bonus_unique_sniper_shrapnel_damage`): +30% Shrapnel damage (75 -> 97.5 -> 70 on Lina).
/// - L25L (`special_bonus_unique_sniper_2`): -30s charge restore time (35s -> 5s).
#[test]
fn sniper_shrapnel_talents_damage_and_charge_restore() {
    let (mut s, [hero, foe]) = duel(
        me().level(25)
            .learn(Ab::SHRAPNEL, 4)
            .talent("special_bonus_unique_sniper_shrapnel_damage")
            .talent("special_bonus_unique_sniper_2"),
        lina_at(500),
    );
    let mark = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::SHRAPNEL, arena_east(500))
        .until_cast();
    s.hero(hero)
        .cast_on(Ab::SHRAPNEL, arena_east(500))
        .until_cast();
    s.hero(hero)
        .cast_on(Ab::SHRAPNEL, arena_east(500))
        .until_cast();
    s.observe(hero).ability(Ab::SHRAPNEL).charges.assert_eq(0);

    // After 1.4s: 1st tick with L20R (+30%: 97.5 * 0.715 = 69.7 -> 69..71).
    s.advance(1.4.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SHRAPNEL)
        .assert_in(Interval::data("R4 Shrapnel +30% L20R single tick", 68..=72));

    // Charge restore time is 5s (35 - 30): still 0 at 3.8s total, restored to 1 by 5.6s total.
    s.advance(2.4.s());
    s.observe(hero).ability(Ab::SHRAPNEL).charges.assert_eq(0);
    s.advance(1.8.s());
    s.observe(hero).ability(Ab::SHRAPNEL).charges.assert_eq(1);
}

// =============================================================================
// 3. Headshot (W) & Take Aim (E)
// =============================================================================

/// Headshot rank sweep (ranks 1..4) via Take Aim 100% proc:
/// - Physical bonus damage: 20 / 50 / 80 / 110 (on Lina armor 3.5 -> /1.21: 16 / 41 / 66 / 91).
/// - Slow (-100% MS -> 100 min MS) duration: 0.2 / 0.3 / 0.4 / 0.5s.
/// - Knockback pushes enemy east by ~39u (past 330u after 0.1s push finishes).
#[test]
fn sniper_headshot_rank_sweep_damage_slow_duration_and_knockback() {
    let cases: [(u8, i32, u64); 4] = [(1, 20, 200), (2, 50, 300), (3, 80, 400), (4, 110, 500)];
    let (mut s, [hero, foe]) = arena_facing([
        me().level(7).learn(Ab::TAKE_AIM, 4).held().no_auto_attack(),
        lina_at(300).passive(),
    ]);
    // L7 Sniper: AGI 27 + 6*3.2 = 46.2 (floor 46) -> base dmg 59..65; Keen Scope at 300u = ~5%.
    // Base hit on Lina (/1.21) = 51..57; Headshot bonus = raw / 1.21.
    for (rank, hs_dmg, slow_ms) in cases {
        s.hero(foe).at(arena_east(300)).refresh_hero(true, true);
        s.hero(hero).learn(Ab::HEADSHOT, 1).refresh_hero(true, true);
        s.advance(100.ms());

        s.hero(hero).cast(Ab::TAKE_AIM).until_cast();
        let mark = s.checkpoint();
        s.hero(hero).attack(foe).until_hit_on(foe);
        s.hero(hero).stop();

        // Headshot slow active immediately (-100% -> 100 min MS).
        s.observe(foe).has_effect(Ef::HEADSHOT_SLOW).assert_true();
        s.observe(foe).move_speed.assert_eq(fixed!(100));

        // Total damage = base attack + Keen Scope + Headshot bonus.
        let hs_post = hs_dmg * 100 / 121;
        s.observe_damage_since(mark, foe).assert_in(Interval::data(
            &format!("R{rank} Headshot + base attack on Lina"),
            (50 + hs_post - 3)..=(59 + hs_post + 3),
        ));

        // After 100ms knockback finishes (~39u push from 300u -> ~339u) and slow is still active.
        s.advance(100.ms());
        s.observe(foe).pos.assert_outside(ARENA_WEST, fixed!(330));
        s.observe(foe).has_effect(Ef::HEADSHOT_SLOW).assert_true();

        // Slow expires after slow_duration (gone at slow_ms + 150ms total).
        s.advance((slow_ms + 50).ms());
        s.observe(foe).has_effect(Ef::HEADSHOT_SLOW).assert_false();
    }
}

/// Headshot talents trained via talent order (so passive modifier refreshes in Dota 2):
/// - L10R (`special_bonus_unique_sniper_headshot_damage`): +30 Headshot damage (110 -> 140).
/// - L25R (`special_bonus_unique_sniper_3`): +50 Headshot knockback (50 -> 100 max).
#[test]
fn sniper_headshot_talents_damage_and_knockback() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(25)
            .skills(&[(Ab::HEADSHOT, 4), (Ab::TAKE_AIM, 4)])
            .held()
            .no_auto_attack(),
        lina_at(200).item("item_heart").passive(),
    ]);
    s.hero(hero)
        .talent("special_bonus_unique_sniper_headshot_damage")
        .talent("special_bonus_unique_sniper_3");
    s.advance(100.ms());

    s.hero(hero).cast(Ab::TAKE_AIM).until_cast();
    let mark = s.checkpoint();
    s.hero(hero).attack(foe).until_hit_on(foe);
    s.hero(hero).stop();
    s.advance(150.ms());

    // Knockback at 200u out of 1250u active range: max 100 * (1 - 200/1250) ~ 84u -> past 265u (> 250u max untalented).
    s.observe(foe).pos.assert_outside(ARENA_WEST, fixed!(265));
    // L25 Sniper (AGI 103 -> base dmg 116..122, Keen Scope 200u ~+5.5% -> 122..129) + 140 Headshot = 262..269 / 1.21 = 216..223.
    s.observe_damage_since(mark, foe).assert_in(Interval::data(
        "L25 base + L10R 140 Headshot on Lina",
        212..=228,
    ));
}

/// Headshot interactions:
/// - Disabled by Break (`IsBreakable = 1`) even while Take Aim is active.
/// - Basic dispel removes Headshot slow.
/// - Manta illusions do NOT proc Headshot (no slow, no knockback).
#[test]
fn sniper_headshot_break_dispel_and_manta_illusions() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(10)
            .skills(&[(Ab::HEADSHOT, 4), (Ab::TAKE_AIM, 4)])
            .item("item_manta")
            .held()
            .no_auto_attack(),
        lina_at(300).item("item_heart").passive(),
    ]);

    // 1. Break disables Headshot even during Take Aim (no slow, no knockback, base dmg only).
    s.hero(hero).cast(Ab::TAKE_AIM).until_cast();
    s.break_passives(hero, 2.s());
    let m_brk = s.checkpoint();
    s.hero(hero).attack(foe).until_hit_on(foe);
    s.hero(hero).stop();
    s.advance(150.ms());
    s.observe(foe).has_effect(Ef::HEADSHOT_SLOW).assert_false();
    s.observe(foe).pos.assert_eq(arena_east(300));
    // Base dmg only (L10 + Manta AGI 26 -> ~97 / 1.21 = 76..86, well below 170 with Headshot).
    s.observe_damage_since(m_brk, foe).assert_in(Interval::data(
        "Broken Sniper attack (no Headshot)",
        72..=90,
    ));
    s.wait_status_end(hero, Sf::BROKEN);

    // 2. Basic dispel removes Headshot slow.
    s.hero(hero).refresh_hero(true, true);
    s.hero(hero).cast(Ab::TAKE_AIM).until_cast();
    s.hero(hero).attack(foe).until_hit_on(foe);
    s.hero(hero).stop();
    s.observe(foe).has_effect(Ef::HEADSHOT_SLOW).assert_true();
    s.dispel(foe, false, false);
    s.advance(50.ms());
    s.observe(foe).has_effect(Ef::HEADSHOT_SLOW).assert_false();

    // 3. Manta illusions do NOT proc Headshot (test 3 hits -> zero slow, zero knockback).
    s.hero(foe).at(arena_east(300)).refresh_hero(true, true);
    s.hero(hero).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(hero, 0);
    s.unit(ill).stop();
    s.advance(100.ms());
    let m_ill = s.checkpoint();
    s.unit(ill).attack(foe).until_hit_on(foe);
    s.unit(ill).stop();
    s.advance(150.ms());
    s.observe(foe).has_effect(Ef::HEADSHOT_SLOW).assert_false();
    s.observe(foe).pos.assert_eq(arena_east(300));
    // Ranged Manta illusion deals 28% base attack (~27 / 1.21 = 20..26, zero Headshot/Keen Scope).
    s.observe_damage_since(m_ill, foe).assert_in(Interval::data(
        "Manta illusion single hit (no Headshot/Keen Scope)",
        18..=28,
    ));
}

/// Live Dota 7029: Under BKB (Debuff Immunity), Headshot's physical bonus damage still lands and
/// BKB suppresses the slow (MS stays 290) AND blocks the Headshot knockback (`pos` stays at 300u).
#[test]
fn sniper_headshot_bkb_blocks_knockback_while_dealing_bonus_damage() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(10)
            .skills(&[(Ab::HEADSHOT, 4), (Ab::TAKE_AIM, 4)])
            .held()
            .no_auto_attack(),
        lina_at(300).item("item_black_king_bar").passive(),
    ]);

    // Control (passes in both engines): BKB activates, Take Aim guarantees Headshot proc,
    // physical Headshot bonus damage (~150) lands, and BKB suppresses slow (MS stays 290).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(hero).cast(Ab::TAKE_AIM).until_cast();
    let mark = s.checkpoint();
    s.hero(hero).attack(foe).until_hit_on(foe);
    s.hero(hero).stop();
    s.advance(150.ms());
    s.observe(foe).move_speed.assert_eq(fixed!(290));
    s.observe_damage_since(mark, foe).assert_in(Interval::data(
        "Headshot physical bonus damage lands through BKB",
        142..=164,
    ));

    // Live Dota 7029: BKB blocks Headshot knockback (foe stays at east(300)).
    s.observe(foe).pos.assert_eq(arena_east(300));
}

/// Take Aim rank sweep (ranks 1..4) + talents + dispel + slow resist:
/// - Mana 50, CD 22 / 20 / 18 / 16s, duration 3.0s (+2s L20L -> 5.0s).
/// - Self-slow -65% (285 * 0.35 -> 100 min MS); reduced by Sange & Yasha 30% slow resist.
/// - Passive attack range: 550 + 160 / 240 / 320 / 400 (+50 L10L -> 1000); active +300 at R4 (-> 1300).
/// - Enemy Basic dispel removes active Take Aim buff.
#[test]
fn sniper_take_aim_rank_sweep_range_self_slow_talents_and_dispel() {
    let cases: [(u8, u64); 4] = [(1, 22), (2, 20), (3, 18), (4, 16)];
    let (mut s, [hero, foe]) = arena_facing([
        me().level(20).held().no_auto_attack(),
        lina_at(1250).passive(),
    ]);
    // L20 Sniper: INT 15 + 19*2.6 = 64.4 (floor 64) -> max_mana = 75 + 768 = 843.
    let max_mana = 843;

    for (rank, cd_s) in cases {
        s.hero(hero).learn(Ab::TAKE_AIM, 1).refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(hero).cast(Ab::TAKE_AIM).until_cast();
        s.observe(hero).mana.assert_eq(max_mana - 50);
        s.observe(hero)
            .ability(Ab::TAKE_AIM)
            .cooldown
            .assert_in(Interval::data(
                &format!("Take Aim R{rank} CD"),
                (cd_s.s() - 0.25.s())..=cd_s.s(),
            ));
        s.observe(hero).has_effect(Ef::TAKE_AIM_BONUS).assert_true();
        s.observe(hero).move_speed.assert_eq(fixed!(100));
        // Enemy dispel removes Take Aim buff immediately (`SpellDispellableType = YES`).
        s.dispel(hero, false, true);
        s.advance(50.ms());
        s.observe(hero)
            .has_effect(Ef::TAKE_AIM_BONUS)
            .assert_false();
        s.observe(hero).move_speed.assert_eq(fixed!(285));
    }

    // At R4 + L10L (+50 range -> 1000 passive, 1300 active) + L20L (+2s -> 5.0s duration):
    // Attacking foe at 1250u during active Take Aim hits WITHOUT Sniper walking forward.
    s.hero(hero)
        .talent("special_bonus_unique_sniper_5")
        .talent("special_bonus_unique_sniper_4")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(hero).cast(Ab::TAKE_AIM).until_cast();
    s.hero(hero).attack(foe).until_hit_on(foe);
    s.hero(hero).stop();
    s.observe(hero).pos.assert_eq(ARENA_WEST);

    // 5.0s duration (3 + 2 L20L): ~0.5..1.0s elapsed during attack; active +3.0s later, expired +1.7s later.
    s.advance(3.0.s());
    s.observe(hero).has_effect(Ef::TAKE_AIM_BONUS).assert_true();
    s.advance(1.7.s());
    s.observe(hero)
        .has_effect(Ef::TAKE_AIM_BONUS)
        .assert_false();

    // Sange & Yasha (+10% MS, +30% slow resist) reduces Take Aim's -65% self slow to -45.5%:
    // 285 * (1 + 0.10 - 0.65 * 0.70) = 285 * 0.645 = 183.825.
    s.hero(hero)
        .item("item_sange_and_yasha")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(hero).cast(Ab::TAKE_AIM).until_cast();
    s.observe(hero).move_speed.assert_in(Interval::data(
        "SnY +10% MS and 30% slow resist on -65% Take Aim self slow",
        Fixed::from_ratio(175, 1)..=Fixed::from_ratio(186, 1),
    ));
}

/// Take Aim L15L (`special_bonus_unique_sniper_6`, +45 attack speed during Take Aim),
/// Octarine Core (-20% CDR: 16s -> 12.8s), and Silence preventing cast.
#[test]
fn sniper_take_aim_l15l_attack_speed_octarine_cdr_and_silence() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(15)
            .learn(Ab::TAKE_AIM, 4)
            .item("item_octarine_core")
            .held()
            .no_auto_attack(),
        lina_at(400).items(["item_heart", "item_heart"]).passive(),
    ]);

    // Silence prevents casting Take Aim.
    s.hero(foe).control(hero, ControlKind::Silence, 1.5.s());
    s.hero(hero).try_cast(Ab::TAKE_AIM).allow_rejected();
    s.advance(200.ms());
    s.observe(hero)
        .has_effect(Ef::TAKE_AIM_BONUS)
        .assert_false();
    s.observe(hero)
        .ability(Ab::TAKE_AIM)
        .cooldown
        .assert_eq(0.s());
    s.wait_status_end(hero, Sf::SILENCED);

    // Control without L15L: Octarine Core reduces R4 CD 16s -> 12.8s; measure hits in 2.6s window.
    s.hero(hero).cast(Ab::TAKE_AIM).until_cast();
    s.observe(hero)
        .ability(Ab::TAKE_AIM)
        .cooldown
        .assert_in(Interval::data(
            "R4 Take Aim + Octarine 20% CDR = 12.8s",
            12.5.s()..=12.9.s(),
        ));
    let m_base = s.checkpoint();
    s.hero(hero).attack(foe);
    s.advance(2.9.s());
    s.hero(hero).stop();
    // L15 Sniper AGI 71 -> AS 171 -> 1.7 / 1.71 = 0.994s/hit -> 3 hits in 2.9s (~3*76 = 228 dmg).
    s.observe_damage_since(m_base, foe)
        .assert_in(Interval::data(
            "3 attacks in 2.9s without L15L +45 AS",
            200..=270,
        ));

    // Learn L15L (+45 AS during Take Aim -> AS 216 -> 1.7 / 2.16 = 0.787s/hit -> 4 hits in 2.9s!).
    s.hero(hero)
        .talent("special_bonus_unique_sniper_6")
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(hero).cast(Ab::TAKE_AIM).until_cast();
    let m_tal = s.checkpoint();
    s.hero(hero).attack(foe);
    s.advance(2.9.s());
    s.hero(hero).stop();
    // 4 hits in 2.9s (~4*76 = 304 dmg, strictly above the 3-hit ceiling of 270!).
    s.observe_damage_since(m_tal, foe).assert_in(Interval::data(
        "4 attacks in 2.9s with L15L +45 Take Aim AS",
        280..=355,
    ));
}

// =============================================================================
// 4. Concussive Grenade (Shard)
// =============================================================================

/// Concussive Grenade (Shard):
/// - Granted by Shard (`600` range, `0.1s` cast point, `10s` CD, `50` mana).
/// - Deals 200 magical damage (143 on Lina 28.5% MR), slows 50% (290 -> 145) & disarms for 3.0s,
///   knocks enemy 475u away and self-pushes Sniper 475u away without damaging or disarming Sniper.
#[test]
fn sniper_concussive_grenade_damage_slow_disarm_knockback_and_self_push() {
    let (mut s, [hero, foe]) = arena_passive([me().at(arena_east(300)).level(10), lina_at(500)]);
    s.observe(hero)
        .ability(Ab::CONCUSSIVE_GRENADE)
        .level
        .assert_eq(0);
    s.hero(hero).shard();
    s.observe(hero)
        .ability(Ab::CONCUSSIVE_GRENADE)
        .level
        .assert_eq(1);

    let mark = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::CONCUSSIVE_GRENADE, arena_east(400))
        .until_effect(foe, Ef::CONCUSSIVE_GRENADE_SLOW);
    s.observe(hero)
        .ability(Ab::CONCUSSIVE_GRENADE)
        .cooldown
        .assert_in(Interval::data(
            "Concussive Grenade 10s CD",
            9.6.s()..=10.s(),
        ));
    s.observe(foe).disarmed.assert_true();
    s.observe(foe).move_speed.assert_eq(fixed!(145));
    s.observe(hero).disarmed.assert_false();

    // Wait for 0.4s knockback arc to finish.
    s.advance(0.6.s());
    // 200 * (1 - 0.285) = 143 on Lina; 0 on Sniper.
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::CONCUSSIVE_GRENADE)
        .assert_eq(143);
    s.observe_damage_since(mark, hero).assert_eq(0);
    // Enemy knocked +475 east (500 -> 975), Sniper knocked -475 west (300 -> -175).
    s.observe(foe).pos.assert_within(
        arena_east(975),
        Interval::data("Concussive Grenade 475u knockback", fixed!(0)..=fixed!(5)),
    );
    s.observe(hero).pos.assert_within(
        arena_east(-175),
        Interval::data("Concussive Grenade 475u self-push", fixed!(0)..=fixed!(5)),
    );

    // Debuff lasts 3.0s: still disarmed at 2.4s, cleared by 3.3s.
    s.advance(1.8.s());
    s.observe(foe).disarmed.assert_true();
    s.advance(0.9.s());
    s.observe(foe).disarmed.assert_false();
    s.observe(foe)
        .has_effect(Ef::CONCUSSIVE_GRENADE_SLOW)
        .assert_false();
}

/// Concussive Grenade interactions:
/// - Gleipnir (+60 AoE) widens BOTH radius (375 -> 435) and knockback distance (475 -> 535).
/// - Aether Lens (+200 cast range: 600 -> 800) allows casting at 750u without walking.
/// - Basic dispel removes slow and disarm (`SpellDispellableType = YES`).
/// - Rod of Atos Root prevents Sniper self-push (`0` movement).
#[test]
fn sniper_concussive_grenade_gleipnir_aether_dispel_and_root() {
    let (mut s, [hero, foe]) = arena_passive([
        me().at(arena_east(300))
            .level(10)
            .shard()
            .items(["item_gungir", "item_aether_lens"]),
        lina_at(600).item("item_rod_of_atos"),
    ]);

    // 1. Gleipnir widens knockback distance from 475 to 535 for both Sniper and enemy.
    s.hero(hero)
        .cast_on(Ab::CONCUSSIVE_GRENADE, arena_east(450))
        .until_effect(foe, Ef::CONCUSSIVE_GRENADE_SLOW);
    s.advance(0.6.s());
    s.observe(foe).pos.assert_within(
        arena_east(1135),
        Interval::data(
            "Gleipnir +60 AoE widens knockback 475 -> 535",
            fixed!(0)..=fixed!(5),
        ),
    );
    s.observe(hero).pos.assert_within(
        arena_east(-235),
        Interval::data(
            "Gleipnir +60 AoE widens self-push 475 -> 535",
            fixed!(0)..=fixed!(5),
        ),
    );

    // 2. Basic dispel removes slow and disarm.
    s.dispel(foe, false, false);
    s.advance(50.ms());
    s.observe(foe).disarmed.assert_false();
    s.observe(foe)
        .has_effect(Ef::CONCUSSIVE_GRENADE_SLOW)
        .assert_false();

    // 3. Aether Lens (+200 cast range -> 800u): cast from east(0) to east(750) hits foe within 0.8s
    // without Sniper walking east first (would take >0.5s walking 150u at 285 MS before casting).
    s.hero(hero).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(foe).at(arena_east(750)).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(hero)
        .cast_on(Ab::CONCUSSIVE_GRENADE, arena_east(750))
        .until_cast();
    s.advance(0.8.s());
    s.observe(foe).disarmed.assert_true();

    // 4. Rod of Atos Root prevents Sniper self-push (`0` movement).
    s.dispel(foe, false, false);
    s.hero(hero).at(arena_east(300)).refresh_hero(true, true);
    s.hero(foe).at(arena_east(700)).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe)
        .use_item_on("item_rod_of_atos", hero)
        .until_effect(hero, Ef::ROD_OF_ATOS_DEBUFF);
    s.hero(hero)
        .cast_on(Ab::CONCUSSIVE_GRENADE, arena_east(450))
        .until_cast();
    s.advance(0.8.s());
    s.observe(hero).pos.assert_eq(arena_east(300));
    s.wait_status_end(hero, Sf::ROOTED);
}

/// Live Dota 7029: Concussive Grenade's `self_push = 1` recoils Sniper backward by
/// `knockback_distance` (475u) on cast EVEN WHEN Sniper casts outside the 375u blast radius
/// (e.g., 550u away).
#[test]
fn sniper_concussive_grenade_self_push_recoils_even_outside_blast_radius() {
    let (mut s, [hero, foe]) =
        arena_passive([me().at(arena_east(300)).level(10).shard(), lina_at(850)]);

    // Control (passes in both engines): Concussive Grenade casts at east(850) (550u away, inside
    // 600u cast range but outside 375u blast radius), hits Lina for 143 damage, and disarms her.
    let mark = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::CONCUSSIVE_GRENADE, arena_east(850))
        .until_effect(foe, Ef::CONCUSSIVE_GRENADE_SLOW);
    s.advance(0.8.s());
    s.observe(foe).disarmed.assert_true();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::CONCUSSIVE_GRENADE)
        .assert_eq(143);

    // Live Dota 7029: Sniper is recoiled -475u west (300 -> -175) even though cast point is 550u away.
    s.observe(hero).pos.assert_within(
        arena_east(-175),
        Interval::data(
            "Concussive Grenade 475u recoil even when cast 550u away",
            fixed!(0)..=fixed!(5),
        ),
    );
}

/// Live Dota 7029: BKB blocks Concussive Grenade's slow, disarm, AND knockback while letting 40%
/// of the magical damage (56..58) pass through.
#[test]
fn sniper_concussive_grenade_bkb_blocks_knockback_and_disarm() {
    let (mut s, [hero, foe]) = arena_passive([
        me().at(arena_east(300)).level(10).shard(),
        lina_at(500).item("item_black_king_bar"),
    ]);

    // Control (passes in both engines): BKB activates, blocks disarm, and lets 40% magical dmg pass (200 * 0.715 * 0.40 = 57).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    let m_bkb = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::CONCUSSIVE_GRENADE, arena_east(450))
        .until_cast();
    s.advance(0.8.s());
    s.observe(foe).disarmed.assert_false();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::CONCUSSIVE_GRENADE)
        .assert_in(Interval::data(
            "Concussive Grenade 40% magical dmg through BKB",
            55..=59,
        ));

    // Live Dota 7029: BKB blocks knockback (foe stays at east(500)).
    s.observe(foe).pos.assert_eq(arena_east(500));
}

// =============================================================================
// 5. Assassinate (R)
// =============================================================================

/// Assassinate rank sweep (ranks 1..3):
/// - Mana 175, CD 20 / 15 / 10s, cast point 2.0s.
/// - Attaches `ASSASSINATE_TARGET` during windup, clears it on impact.
/// - Deals magical damage (300 / 400 / 500) + instant 100% attack with Keen Scope.
#[test]
fn sniper_assassinate_rank_sweep_mana_cd_windup_mark_and_damage() {
    let cases: [(u8, u64, i32); 3] = [
        // (rank, cd_s, raw_magical_dmg)
        (1, 20, 300),
        (2, 15, 400),
        (3, 10, 500),
    ];
    let (mut s, [hero, foe]) = duel(me().level(18), lina_at(600).item("item_heart"));
    // L18 Sniper: INT 15 + 17*2.6 = 59.2 (floor 59) -> max_mana = 75 + 708 = 783;
    // AGI 81 -> base dmg 94..100, Keen Scope at 600u (+14.4%) -> ~111 / 1.21 = 91..95 physical.
    let max_mana = 783;

    for (rank, cd_s, mag_raw) in cases {
        s.hero(hero)
            .learn(Ab::ASSASSINATE, 1)
            .refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(hero).cast_on(Ab::ASSASSINATE, foe);
        s.wait_until(2.s(), "Sniper sees Assassinate mark on foe", |s| {
            s.seen_hero(hero, foe).has_effect(Ef::ASSASSINATE_TARGET)
        });
        // Victim's own side must not see the caster-side Assassinate mark.
        assert!(!s.view(foe).has_effect(Ef::ASSASSINATE_TARGET));
        // Mid-windup (at 1.0s < 2.0s cast point): still marked for Sniper, CD not started yet.
        s.advance(1.0.s());
        assert!(s.seen_hero(hero, foe).has_effect(Ef::ASSASSINATE_TARGET));
        assert!(!s.view(foe).has_effect(Ef::ASSASSINATE_TARGET));
        s.observe(hero)
            .ability(Ab::ASSASSINATE)
            .cooldown
            .assert_eq(0.s());

        // Complete cast (at +1.1s) + 600u / 2500 = 0.24s flight (~0.5s mana regen -> 608..611).
        s.advance(1.5.s());
        s.observe(hero).mana.assert_in(Interval::data(
            "Assassinate 175 mana cost + brief regen during flight",
            (max_mana - 175)..=(max_mana - 171),
        ));
        s.observe(hero)
            .ability(Ab::ASSASSINATE)
            .cooldown
            .assert_in(Interval::data(
                &format!("Assassinate R{rank} CD"),
                (cd_s.s() - 0.8.s())..=cd_s.s(),
            ));
        assert!(!s.seen_hero(hero, foe).has_effect(Ef::ASSASSINATE_TARGET));

        // Magical (mag_raw * 0.715) + physical (~88..98).
        let mag_post = mag_raw * 715 / 1000;
        s.observe_damage_since(mark, foe).assert_in(Interval::data(
            &format!("Assassinate R{rank} magical + instant attack"),
            (mag_post + 82)..=(mag_post + 106),
        ));
    }
}

/// Assassinate L15R (+150 damage -> 650 at R3), Scepter (0.5s cast point + 0.8/1.0/1.2s stun),
/// and `bonus_potency` (20% / 35% / 50%) amplifying Desolator (-6 -> -7.2 / -8.1 / -9.0 armor).
#[test]
fn sniper_assassinate_scepter_stun_l15r_damage_and_desolator_potency() {
    let cases: [(u8, u64, Fixed); 3] = [
        (1, 800, Fixed::from_ratio(72, 10)),
        (2, 1000, Fixed::from_ratio(81, 10)),
        (3, 1200, fixed!(9)),
    ];
    let (mut s, [hero, foe]) = duel(
        me().level(18)
            .scepter()
            .talent("special_bonus_unique_sniper_1")
            .item("item_desolator"),
        lina_at(600).items(["item_heart", "item_heart"]),
    );
    let base_armor = Fixed::from_ratio(7, 2); // Lina L1 armor 3.5

    for (rank, stun_ms, expected_drop) in cases {
        s.hero(hero)
            .learn(Ab::ASSASSINATE, 1)
            .refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.dispel(foe, true, false);
        s.advance(100.ms());

        // Scepter cast point is 0.5s (vs 2.0s base) + 0.24s flight = ~0.74s total!
        let mark = s.checkpoint();
        s.hero(hero)
            .cast_on(Ab::ASSASSINATE, foe)
            .until_effect(foe, Ef::STUNNED);

        // Desolator Corruption scaled by Assassinate bonus_potency (120% / 135% / 150%).
        s.observe(foe).armor.assert_eq(base_armor - expected_drop);

        // Scepter stun duration: still stunned at (stun_ms - 150ms), unstunned at (stun_ms + 150ms).
        s.advance((stun_ms - 150).ms());
        s.observe(foe).stunned.assert_true();
        s.advance(300.ms());
        s.observe(foe).stunned.assert_false();

        // At R3 + L15R (+150 -> 650 magical = 465) + attack with Desolator (~210) = ~675.
        if rank == 3 {
            s.observe_damage_since(mark, foe).assert_in(Interval::data(
                "R3 + L15R +150 Assassinate + Desolator instant attack",
                640..=720,
            ));
        }
    }
}

/// Assassinate resets cooldown to 0 on hero kill at all ranks (R1, R2, R3),
/// AND resets cooldown when Sniper kills a DIFFERENT enemy hero with Dagon.
#[test]
fn sniper_assassinate_kill_refresh_all_ranks_and_dagon_kill() {
    let (mut s, [hero, foe1, foe2, foe3, foe4]) = arena_passive([
        me().level(18).scepter().item("item_dagon"),
        lina_at(600),
        Seat::dire(Hero::LINA).east(700),
        Seat::dire(Hero::LINA).east(800),
        Seat::dire(Hero::LINA).east(400),
    ]);

    for (rank, victim) in [(1u8, foe1), (2, foe2), (3, foe3)] {
        s.hero(hero)
            .learn(Ab::ASSASSINATE, 1)
            .refresh_hero(true, true);
        s.hero(victim).set_pools(10, 100);
        s.advance(100.ms());

        s.hero(hero)
            .cast_on(Ab::ASSASSINATE, victim)
            .until_death_of(victim);
        s.advance(100.ms());
        s.observe(hero)
            .ability(Ab::ASSASSINATE)
            .cooldown
            .assert_eq(0.s());

        // On R3, also verify Dagon killing foe4 resets Assassinate while it is on cooldown.
        if rank == 3 {
            s.hero(foe4).item("item_heart").refresh_hero(true, true);
            s.hero(hero)
                .cast_on(Ab::ASSASSINATE, foe4)
                .until_damage_on(foe4);
            s.observe(hero)
                .ability(Ab::ASSASSINATE)
                .cooldown
                .assert_in(Interval::data(
                    "R3 Assassinate on 10s CD after non-kill",
                    8.5.s()..=10.s(),
                ));
            s.hero(foe4).set_pools(10, 100);
            s.hero(hero)
                .use_item_on("item_dagon", foe4)
                .until_death_of(foe4);
            s.advance(100.ms());
            s.observe(hero)
                .ability(Ab::ASSASSINATE)
                .cooldown
                .assert_eq(0.s());
        }
    }
}

/// Assassinate interactions:
/// - Stun during 2.0s windup cancels cast and clears `ASSASSINATE_TARGET`.
/// - Linken's Sphere blocks Assassinate on impact (0 damage).
/// - Blink Dagger disjoints Assassinate projectile mid-flight (`disjointable = true`).
/// - Lotus Orb reflects Assassinate back onto Sniper (both take damage).
#[test]
fn sniper_assassinate_linkens_lotus_disjoint_and_windup_interrupt() {
    let (mut s, [hero, foe_link, foe_lotus]) = arena_passive([
        me().level(18).learn(Ab::ASSASSINATE, 3).item("item_heart"),
        lina_at(1000).items(["item_sphere", "item_blink"]),
        Seat::dire(Hero::LINA)
            .east(600)
            .items(["item_lotus_orb", "item_heart"]),
    ]);

    // 1. Stun Sniper during 2.0s windup -> cancels cast and clears ASSASSINATE_TARGET mark.
    s.hero(hero).cast_on(Ab::ASSASSINATE, foe_lotus);
    s.wait_until(2.s(), "Sniper sees Assassinate mark on foe_lotus", |s| {
        s.seen_hero(hero, foe_lotus)
            .has_effect(Ef::ASSASSINATE_TARGET)
    });
    assert!(!s.view(foe_lotus).has_effect(Ef::ASSASSINATE_TARGET));
    s.advance(100.ms());
    s.hero(hero).stun_self(0.5.s());
    s.advance(200.ms());
    assert!(
        !s.seen_hero(hero, foe_lotus)
            .has_effect(Ef::ASSASSINATE_TARGET)
    );
    s.wait_status_end(hero, Sf::STUNNED);
    s.hero(hero).stop();
    s.advance(100.ms());

    // 2. Linken's Sphere blocks Assassinate on impact (0 damage).
    let m_link = s.checkpoint();
    s.hero(hero).cast_on(Ab::ASSASSINATE, foe_link).until_cast();
    s.advance(0.8.s());
    s.observe_damage_since(m_link, foe_link).assert_eq(0);

    // 3. Blink Dagger disjoints Assassinate projectile mid-flight (0 damage).
    s.hero(hero).stop().refresh_hero(true, true);
    s.advance(100.ms());
    let m_disj = s.checkpoint();
    s.hero(hero).cast_on(Ab::ASSASSINATE, foe_link).until_cast();
    s.advance(150.ms());
    s.hero(foe_link)
        .use_item_on("item_blink", arena_east(1400))
        .until_cast();
    s.advance(0.8.s());
    s.observe_damage_since(m_disj, foe_link).assert_eq(0);

    // 4. Lotus Orb reflects Assassinate back onto Sniper (both take damage; Lotus adds +10 armor to foe_lotus).
    s.hero(hero).stop().refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe_lotus)
        .use_item_on("item_lotus_orb", foe_lotus)
        .until_cast();
    let m_lotus = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::ASSASSINATE, foe_lotus)
        .until_damage_on(hero);
    s.advance(0.4.s());
    // 500 * 0.715 (=358) + ~62 physical (through 13.5 armor) = ~420.
    s.observe_damage_since(m_lotus, foe_lotus)
        .assert_in(Interval::data(
            "Assassinate hits Lotus target (+10 armor)",
            412..=432,
        ));
    s.observe_damage_since(m_lotus, hero)
        .assert_in(Interval::data(
            "Reflected Assassinate hits Sniper",
            350..=420,
        ));
}

/// Assassinate vs BKB (Debuff Immunity) and caster death during 2.0s windup:
/// - BKB blocks Scepter stun while letting both the instant physical attack and 40% of magical
///   damage pass through (500 * 0.715 * 0.40 = 143 magical + ~88 physical = ~231 damage).
/// - Caster dying during windup clears `ASSASSINATE_TARGET`, deals 0 damage, and consumes 0 CD.
#[test]
fn sniper_assassinate_bkb_and_caster_death_during_windup() {
    let (mut s, [hero, foe]) = duel(
        me().level(18).learn(Ab::ASSASSINATE, 3).scepter(),
        lina_at(400).item("item_black_king_bar"),
    );

    // 1. Through BKB: stun blocked, instant attack + 40% magical damage (~231) lands.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();

    let mark = s.checkpoint();
    s.hero(hero).cast_on(Ab::ASSASSINATE, foe).until_cast();
    s.advance(0.6.s());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(mark, foe).assert_in(Interval::data(
        "R3 Assassinate instant attack + 40% magical damage through BKB",
        222..=240,
    ));

    // 2. Caster death during windup clears mark, deals 0 damage, and does not start cooldown.
    s.hero(hero).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m_die = s.checkpoint();
    s.hero(hero).cast_on(Ab::ASSASSINATE, foe);
    s.wait_until(2.s(), "Sniper sees Assassinate mark on foe", |s| {
        s.seen_hero(hero, foe).has_effect(Ef::ASSASSINATE_TARGET)
    });
    assert!(!s.view(foe).has_effect(Ef::ASSASSINATE_TARGET));
    s.hero(hero).suicide();
    s.advance(0.5.s());
    assert!(!s.seen_hero(hero, foe).has_effect(Ef::ASSASSINATE_TARGET));
    s.observe_damage_since(m_die, foe).assert_eq(0);
    s.observe(hero)
        .ability(Ab::ASSASSINATE)
        .cooldown
        .assert_eq(0.s());
}

// =============================================================================
// Meta-review probes
// =============================================================================

/// Headshot knockback falls off with distance ("knockback distance increases based on how close
/// the enemy is to Sniper"). With R4 Take Aim active (attack range 550 + 400 + 300 = 1250), live
/// Dota 7029 pushes 42.8u from 200u and 21.2u from 800u, which fits `50 * (1 - 0.9 * d / 1250)`.
#[test]
fn sniper_headshot_knockback_distance_falls_off_with_range() {
    let pushed_to = |tenths: i32| Vec2 {
        x: ARENA_WEST.x + Fixed::from_ratio(tenths, 10),
        y: ARENA_WEST.y,
    };
    let (mut s, [hero, near, far]) = arena_facing([
        me().level(7)
            .skills(&[(Ab::HEADSHOT, 4), (Ab::TAKE_AIM, 4)])
            .held()
            .no_auto_attack(),
        lina_at(200).item("item_heart").passive(),
        Seat::dire(Hero::LINA)
            .east(800)
            .item("item_heart")
            .passive(),
    ]);
    // Control (both engines): Take Aim's guaranteed Headshot lands and slows to 100 MS.
    s.hero(hero).cast(Ab::TAKE_AIM).until_cast();
    s.hero(hero).attack(near).until_hit_on(near);
    s.hero(hero).stop();
    s.observe(near).move_speed.assert_eq(fixed!(100));
    s.advance(300.ms());
    s.observe(near).pos.assert_eq(pushed_to(2428));

    s.hero(hero).refresh_hero(true, true);
    s.hero(hero).cast(Ab::TAKE_AIM).until_cast();
    s.hero(hero).attack(far).until_hit_on(far);
    s.hero(hero).stop();
    s.observe(far).move_speed.assert_eq(fixed!(100));
    s.advance(300.ms());
    s.observe(far).pos.assert_eq(pushed_to(8212));
}

/// Live Dota 7.42a (`build 7029`): `sniper_take_aim` is not breakable (`Script_GetAttackRange`
/// remains 950 under Silver Edge Break). Broken Sniper must attack an enemy 850u away without
/// walking closer.
#[test]
fn sniper_take_aim_passive_attack_range_survives_break() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(7)
            .skills(&[(Ab::TAKE_AIM, 4)])
            .held()
            .no_auto_attack(),
        lina_at(850).item("item_heart").passive(),
    ]);

    // Control: unbroken R4 Take Aim (550 + 400 = 950 range) strikes Lina at 850u without walking.
    let m0 = s.checkpoint();
    s.hero(hero).attack(foe).until_hit_on(foe);
    s.hero(hero).stop();
    s.observe_damage_since(m0, foe)
        .by_attack()
        .assert_in(Interval::data("unbroken attack at 850u lands", 1..=200));
    s.observe(hero).pos.assert_eq(ARENA_WEST);

    // Probe: Silver Edge Break does not remove Take Aim's passive +400 attack range.
    s.apply_silver_edge_break(hero);
    s.observe(hero).broken.assert_true();
    let m1 = s.checkpoint();
    s.hero(hero).attack(foe).until_hit_on(foe);
    s.hero(hero).stop();
    s.observe_damage_since(m1, foe)
        .by_attack()
        .assert_in(Interval::data("broken attack at 850u lands", 1..=200));
    s.observe(hero).pos.assert_eq(ARENA_WEST);
}

/// Live Dota 7.42a (`build 7029`): L20L `+30%` Shrapnel damage turns R4's 75 DPS into 97.5 DPS
/// (`71` per tick x 11 ticks = `781` on L1 Axe with 27.25% MR). Truncating 97.5 to 97 before MR
/// drops damage on every tick.
#[test]
fn sniper_shrapnel_l20l_damage_does_not_truncate_half_point() {
    let (mut s, [hero, foe]) = duel(
        me().level(20).learn(Ab::SHRAPNEL, 4),
        Seat::dire(Hero::AXE)
            .east(400)
            .items(["item_heart", "item_heart"]),
    );

    // Control: bare R4 Shrapnel (75 DPS, exact whole integer) deals the same 11-tick total.
    let m0 = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::SHRAPNEL, arena_east(400))
        .until_cast();
    s.advance(12.s());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::SHRAPNEL)
        .assert_in(Interval::data(
            "bare R4 Shrapnel 11 ticks on L1 Axe (75 * 0.7275 * 11)",
            595..=605,
        ));

    // Probe: learn L20L (+30% -> 97.5 DPS) -> 11 ticks = 781 on live Dota 7029.
    s.hero(hero)
        .talent("special_bonus_unique_sniper_shrapnel_damage")
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::SHRAPNEL, arena_east(400))
        .until_cast();
    s.advance(12.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::SHRAPNEL)
        .assert_in(Interval::data(
            "L20L R4 Shrapnel 11 ticks = 781 (97.5 * 0.7275 = 70.93 -> 71/tick)",
            780..=782,
        ));
}

/// Live Dota 7.42a (`build 7029`): Take Aim (`NO_TARGET`, 0 cast point) ordered mid-TP Scroll
/// activates immediately without cancelling the teleport, so Sniper lands at Radiant fountain
/// with Take Aim already ticking down its 16s cooldown.
#[test]
fn sniper_take_aim_ordered_mid_tp_scroll_fires_without_cancelling_teleport() {
    let (mut s, [hero, _foe]) = duel(
        me().level(7).learn(Ab::TAKE_AIM, 4).item("item_tpscroll"),
        lina_at(1400),
    );
    let fountain = s.fountain_pos(dotaoss_proto::Team::Radiant);
    s.hero(hero).refresh_hero(true, true);

    // Control: uninterrupted TP Scroll completes to Radiant fountain.
    s.hero(hero).use_item_on("item_tpscroll", fountain);
    s.advance(3.6.s());
    s.observe(hero).pos.assert_within(
        dotaoss_proto::Vec2::from_ints(1960, 2332),
        Interval::data(
            "Control TP Scroll completes to fountain (pinned by RED invis_sword::tp_scroll_to_radiant_fountain_lands_at_live_spot)",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );

    // Probe: cast Take Aim 0.5s into TP Scroll -> Take Aim fires immediately and TP still completes.
    s.hero(hero)
        .at(ARENA_WEST)
        .stop()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(hero).use_item_on("item_tpscroll", fountain);
    s.advance(500.ms());
    s.hero(hero).cast(Ab::TAKE_AIM).until_cast();
    s.advance(3.2.s());
    s.observe(hero).pos.assert_within(
        dotaoss_proto::Vec2::from_ints(1960, 2332),
        Interval::data(
            "Take Aim does not cancel TP Scroll; Sniper completes to fountain",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );
    s.observe(hero)
        .ability(Ab::TAKE_AIM)
        .cooldown
        .assert_in(Interval::data(
            "Take Aim R4 16s CD - 3.2s = 12.8s",
            12.5.s()..=13.0.s(),
        ));
}

/// Level 20 Sniper, whose attack is 100..=106 without items, and Lina `east` of him, whose 3.5
/// armor lets 1 / 1.21 of an attack through.
fn sniper_and_lina(sniper: SeatSpec, east: i32) -> (TestServer, [SeatHandle; 2]) {
    let lina = Seat::dire(Hero::LINA).east(east);
    TestServer::arena([quiet(sniper.level(20)), quiet(lina.items([Item::HEART; 3]))])
        .facing_each_other()
        .build()
}

#[test]
#[ignore = "pv3 RED: Keen Scope counts the distance at which the shot lands (live 393 at 200; dotaoss 459 as from 900)"]
fn keen_scope_counts_the_distance_at_which_the_shot_lands() {
    // Live: a shot fired from 900 away that lands on a target now 200 away has the bonus of 200,
    // and the other way round.
    let sniper = Seat::rad(Hero::SNIPER)
        .learn(Ab::TAKE_AIM, 4)
        .item(item("item_rapier"));
    let (mut s, [sniper, lina]) = sniper_and_lina(sniper, 900);
    let shot = s.checkpoint();
    s.hero(sniper).attack(lina).until_launched();
    s.hero(sniper).hold();
    s.hero(lina).at(arena_east(200)).hold();
    s.advance(500.ms());
    s.observe_damage_since(shot, lina)
        .total()
        .assert_in(Interval::data(
            "450..=456 raised by 2.5% for each of two hundreds, over 1.21",
            390..=396,
        ));
}

#[test]
#[ignore = "pv3 RED: Keen Scope raises the attacks of an illusion of Sniper (live 128 to 135 in four hits; dotaoss 108)"]
fn keen_scope_raises_the_attacks_of_an_illusion_of_sniper() {
    // Live: a Manta illusion hits for 37.0 to 38.5 before armor from 700 away and for 32.9 to 34.2
    // from 150 away.
    let sniper = Seat::rad(Hero::SNIPER)
        .learn(Ab::TAKE_AIM, 4)
        .item(Item::MANTA);
    let (mut s, [sniper, lina]) = sniper_and_lina(sniper, 900);
    s.hero(sniper).use_item(Item::MANTA).until_completed();
    s.advance(300.ms());
    let (illusion, spare) = (s.illusion(sniper, 0), s.illusion(sniper, 1));
    s.hero(sniper).destroy(spare);
    s.unit(illusion).at(ARENA_WEST).hold();
    s.hero(sniper).at(arena_east(-390)).hold();
    s.advance(100.ms());
    let shots = s.checkpoint();
    for _ in 0..4 {
        s.unit(illusion).attack(lina).until_hit_on(lina);
    }
    s.observe_damage_since(shots, lina)
        .total()
        .assert_in(Interval::data(
            "four hits of 113..=119 at 28%, raised by 22.5% at 900, over 1.21",
            128..=135,
        ));
}

#[test]
#[ignore = "pv3 RED: Assassinate strikes with the attack damage Sniper has at the impact (live 113 to 121 with his relics put away; dotaoss 242)"]
fn assassinate_strikes_with_the_attack_damage_sniper_has_at_the_impact() {
    // Live: four Demon Edges dropped with the bullet in the air take their damage off the strike
    // (391.5 before armor with them, 159 without), and the distance for Keen Scope is that of the
    // impact too.
    let relic = item("item_relic");
    let sniper = Seat::rad(Hero::SNIPER)
        .learn(Ab::ASSASSINATE, 3)
        .items([relic, relic]);
    let (mut s, [sniper, lina]) = sniper_and_lina(sniper, 1500);
    let shot = s.checkpoint();
    s.hero(sniper).cast_on(Ab::ASSASSINATE, lina).until_cast();
    s.hero(sniper)
        .move_item_to(relic, ItemSlot::of::<6>())
        .move_item_to(relic, ItemSlot::of::<7>());
    s.advance(1.s());
    s.observe_damage_since(shot, lina)
        .kind(Dk::Physical)
        .total()
        .assert_in(Interval::data(
            "100..=106 raised by 2.5% for each of fifteen hundreds, over 1.21",
            113..=121,
        ));
}

#[test]
#[ignore = "pv3 RED: Shrapnel hurts an enemy as soon as he steps in (live 52 on the next tick; dotaoss on the beat of the zone)"]
fn shrapnel_hurts_an_enemy_as_soon_as_he_steps_in() {
    // Live: the first damage comes on the tick after the step, wherever the zone is in its second,
    // and the next a second later.
    let (mut s, [sniper, axe]) = TestServer::arena([
        quiet(Seat::rad(Hero::SNIPER).level(20).learn(Ab::SHRAPNEL, 4)),
        sturdy(Hero::AXE, 1500),
    ])
    .facing_each_other()
    .build();
    s.hero(sniper)
        .cast_on(Ab::SHRAPNEL, arena_east(700))
        .until_cast();
    // 1.2 s until it falls, and half a second into its second.
    s.advance(1.7.s());
    let outside = s.checkpoint();
    s.observe_damage(axe).assert_eq(0);
    s.hero(axe).at(arena_east(700)).hold();
    s.advance(100.ms());
    s.observe_damage_since(outside, axe)
        .by(Ab::SHRAPNEL)
        .assert_eq(52);
}

#[test]
#[ignore = "pv3 RED: Headshot knocks a channelling enemy back without ending the channel (live 35.6 and the channel goes on; dotaoss ends it)"]
fn headshot_knocks_a_channelling_enemy_back_without_ending_the_channel() {
    // Live: Crystal Maiden is pushed 35.6 and goes on with Freezing Field.
    let (mut s, [sniper, maiden]) = TestServer::arena([
        quiet(
            Seat::rad(Hero::SNIPER)
                .level(20)
                .skills(&[(Ab::HEADSHOT, 4), (Ab::TAKE_AIM, 4)]),
        ),
        quiet(
            Seat::dire(Hero::CRYSTAL_MAIDEN)
                .east(900)
                .level(25)
                .learn(Ab::FREEZING_FIELD, 3)
                .items([Item::HEART; 2]),
        ),
    ])
    .facing_each_other()
    .build();
    s.hero(maiden).cast(Ab::FREEZING_FIELD);
    s.advance(500.ms());
    s.observe(maiden)
        .has_effect(Ef::FREEZING_FIELD)
        .assert_true();
    s.hero(sniper).cast(Ab::TAKE_AIM).until_cast();
    s.hero(sniper).attack(maiden).until_hit_on(maiden);
    s.hero(sniper).hold();
    s.advance(300.ms());
    // Control: the shot was a Headshot.
    s.observe(maiden)
        .pos
        .assert_outside(arena_east(900), Fixed::from_int(10));
    s.observe(maiden)
        .has_effect(Ef::FREEZING_FIELD)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Concussive Grenade throws Sniper back as he launches it (live from the next tick; dotaoss as it bursts)"]
fn concussive_grenade_throws_sniper_back_as_he_launches_it() {
    // Live: he flies from the tick after the cast, and who the grenade hits from its burst on, 0.17 s
    // later for one thrown 400 away.
    let (mut s, [sniper, _]) = TestServer::arena([
        quiet(Seat::rad(Hero::SNIPER).level(20).shard()),
        sturdy(Hero::AXE, 1500),
    ])
    .facing_each_other()
    .build();
    s.hero(sniper)
        .cast_on(Ab::CONCUSSIVE_GRENADE, arena_east(600))
        .until_cast();
    s.advance(100.ms());
    // 475 in 0.4 s is 39.6 a tick.
    s.observe(sniper)
        .pos
        .assert_outside(arena_east(0), Fixed::from_int(39));
}

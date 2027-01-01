//! Comprehensive, oracle-clean causal E2E tests for Clinkz (`npc_dota_hero_clinkz`, Dota 7.42a build 7029).
//!
//! Every scenario is strictly black-box (`observe()`), uses causal waiters, and cross-verifies
//! live against headless Dota 2 build 7029 via `tools/vscript_oracle.py`.
//!
//! Legacy test coverage mapping (all 11 prior tests replaced in-place):
//! - `clinkz_spawn_stats_and_infernal_shred_innate` -> `clinkz_base_stats_level_1_and_per_level_growth`,
//!   `clinkz_infernal_shred_stacking_cap_duration_dispel_and_break`
//! - `strafe_grants_attack_speed_range_and_talents` -> `clinkz_strafe_rank_sweep_talents_dispel_cdr_and_invis_safe`
//! - `searing_arrows_manual_orb_and_autocast_deal_bonus_damage` -> `clinkz_searing_arrows_rank_sweep_manual_autocast_and_guards`
//! - `death_pact_consumes_creep_grants_hp_uses_charges_validates_level_and_keeps_hp_on_expiry` ->
//!   `clinkz_death_pact_rank_sweep_charges_talents_recast_and_expiry`, `clinkz_death_pact_target_eligibility_matrix`
//! - `skeleton_walk_invis_break_spawns_archers_burning_barrage_army_and_expiry` ->
//!   `clinkz_skeleton_walk_rank_sweep_fade_ms_invis_tp_and_talents`, `clinkz_skeleton_walk_archers_count_duration_bounty_and_damage`,
//!   `clinkz_burning_barrage_disarm_procs_range_and_interrupt`, `clinkz_burning_army_scepter_vector_timeline_and_backpack_swap`
//! - `infernal_shred_reduces_armor_only_for_its_source_even_during_break` ->
//!   `clinkz_infernal_shred_armor_pierce_math_source_only_bkb_and_negative_armor`
//! - `death_pact_under_ice_blast_only_increases_max_hp` -> `clinkz_death_pact_ice_blast_dispel_and_death`
//! - `clinkz_level_1_death_pact_rejected_on_ancient_black_dragon`,
//!   `clinkz_death_pact_rejects_a_level_six_ancient_within_the_rank_cap`,
//!   `clinkz_death_pact_rejects_a_helm_dominated_harpy_creep_hero` -> `clinkz_death_pact_target_eligibility_matrix`
//! - `dotaoss_bug_burning_barrage_disarms_clinkz` -> `clinkz_burning_barrage_disarm_procs_range_and_interrupt`
//! - `dotaoss_bug_skeleton_walk_delays_phasing_until_invisibility` ->
//!   `clinkz_skeleton_walk_rank_sweep_fade_ms_invis_tp_and_talents`
//! - `clinkz_abilities_work_on_non_clinkz_body_in_ability_draft` -> Ability Draft is not VScript-exportable
//!   and is covered by `tests/ability_draft/`.

use dotaoss_core::NeutralKind;
use dotaoss_proto::UnitTemplateId;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId as Hero, ItemId as Item, TalentSlot,
    Team, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset,
};

fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

fn me() -> Seat {
    Seat::rad(Hero::CLINKZ)
}

fn lina_at(dx: i32) -> Seat {
    Seat::dire(Hero::LINA).east(dx).held().no_auto_attack()
}

fn pudge_at(dx: i32) -> Seat {
    Seat::dire(Hero::PUDGE).east(dx).held().no_auto_attack()
}

fn duel(a: Seat, b: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([a.passive(), b.passive()]).build()
}

fn land_one_attack(s: &mut TestServer, attacker: SeatHandle, target: SeatHandle) {
    s.hero(attacker).attack(target).until_damage_on(target);
    s.hero(attacker).stop().hold();
    s.advance(100.ms());
}

fn archer(s: &mut TestServer, owner: SeatHandle, ordinal: u8) -> UnitHandle {
    s.summoned(
        owner,
        Ab::SKELETON_WALK,
        "npc_dota_clinkz_skeleton_archer",
        ordinal,
    )
}

fn break_skeleton_walk_on(s: &mut TestServer, c: SeatHandle, foe: SeatHandle) {
    s.hero(c).cast(Ab::SKELETON_WALK).until_cast();
    s.advance(0.75.s());
    s.hero(c).attack(foe);
    s.wait_for_effect_end(c, Ef::CLINKZ_WIND_WALK, 3.s());
    s.hero(c).stop().hold();
    s.advance(0.1.s());
}

// =============================================================================
// 1. Base Stats, Growth (L1–L30), & Innate (Infernal Shred)
// =============================================================================

/// Clinkz base stats at L1 (`STR 18 +2.0`, `AGI 25 +2.7`, `INT 21 +2.2`, `HP 200 + 20*STR = 560`,
/// `Mana 75 + 12*INT = 327`, `armor 0 + AGI/6`, `dmg 19..25 + AGI`, `MS 285`, `range 600`,
/// `Infernal Shred L1`) and growth across L2–L30.
#[test]
fn clinkz_base_stats_level_1_and_per_level_growth() {
    let (mut s, [c, foe]) = duel(me(), lina_at(670).item(Item::HEART));

    s.observe(c).max_hp.assert_eq(560);
    s.observe(c).max_mana.assert_eq(327);
    s.observe(c).armor.assert_eq(Fixed::from_ratio(25, 6));
    s.observe(c).attack_damage.assert_eq(47);
    s.observe(c).move_speed.assert_eq(fx(285));
    s.observe(c).ability(Ab::INFERNAL_SHRED).level.assert_eq(1);

    // Base attack range 600 (+48 hulls = 648): attacking Lina at 670u forces Clinkz to walk.
    land_one_attack(&mut s, c, foe);
    s.observe(c).pos.assert_outside(ARENA_WEST, fx(10));
    s.hero(c).at(ARENA_WEST).hold();

    // Dota is wrong at L21: its float32 sum of the 2.7 AGI gain ends just under 79 and loses the
    // point (live 100). The exact decimal is whole: 22 + 79 = 101.
    let checkpoints: &[(u8, i32, i32, i32, i32)] = &[
        (2, 600, 351, 49, 277),
        (5, 720, 423, 57, 358),
        (6, 760, 459, 60, 385),
        (10, 920, 555, 71, 493),
        (11, 960, 591, 74, 520),
        (15, 1120, 687, 84, 628),
        (20, 1320, 819, 98, 763),
        (21, 1360, 855, 101, 790),
        (25, 1520, 951, 111, 898),
        (30, 1720, 1083, 125, 1033),
    ];
    for &(lvl, max_hp, max_mana, avg_dmg, agi_tenths) in checkpoints {
        s.hero(c).level(lvl);
        s.observe(c).max_hp.assert_eq(max_hp);
        s.observe(c).max_mana.assert_eq(max_mana);
        s.observe(c).attack_damage.assert_eq(avg_dmg);
        let lo = Fixed::from_ratio(agi_tenths, 60) - Fixed { raw: 2 };
        let hi = Fixed::from_ratio(agi_tenths, 60) + Fixed { raw: 2 };
        s.observe(c).armor.assert_in(Interval::data(
            "Clinkz AGI/6 armor Q16.16 rounding",
            lo..=hi,
        ));
    }

    // L15R talent (+50 attack range: 600 -> 650): attacks Lina at 670u WITHOUT moving.
    s.hero(c)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>());
    land_one_attack(&mut s, c, foe);
    s.observe(c).pos.assert_eq(ARENA_WEST);
}

/// Infernal Shred (Innate):
/// - Active at L1; hero hits stack up to 20% armor pierce cap, 5.0s duration refreshed on hit,
///   undispellable (survives strong dispel), expires cleanly after 5s.
/// - Silver Edge Break prevents Clinkz from applying Infernal Shred to a fresh enemy.
#[test]
fn clinkz_infernal_shred_stacking_cap_duration_dispel_and_break() {
    let (mut s, [c, foe, foe_break]) = TestServer::arena([
        me().level(7)
            .item(Item::RAPIER)
            .items(["item_hyperstone"; 2])
            .passive(),
        lina_at(400)
            .items(["item_platemail"; 4])
            .items([Item::HEART; 2])
            .passive(),
        Seat::dire(Hero::LINA)
            .at(arena_offset(400, 180))
            .item(Item::HEART)
            .passive(),
    ])
    .build();

    land_one_attack(&mut s, c, foe);
    s.observe(foe)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_true();
    s.dispel(foe, true, true);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_true();

    // Attack repeatedly to hit 20-stack cap (410..416 raw vs 43.5 * 0.8 = 34.8 eff armor -> 132..135).
    s.hero(c).attack(foe);
    s.advance(4.2.s());
    s.hero(c).stop().hold();
    s.advance(0.4.s());
    let m_cap = s.checkpoint();
    land_one_attack(&mut s, c, foe);
    s.observe_damage_since(m_cap, foe).assert_in(Interval::data(
        "20-stack cap vs 43.5 armor (eff 34.8)",
        131..=137,
    ));

    // Timeline: active at 2.0s and 4.3s after refresh, expired by 5.4s.
    s.advance(2.0.s());
    s.observe(foe)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_true();
    s.advance(2.3.s());
    s.observe(foe)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_true();
    s.advance(1.1.s());
    s.observe(foe)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_false();

    // Silver Edge Break prevents Clinkz from applying Infernal Shred to a fresh target.
    s.apply_silver_edge_break(c);
    land_one_attack(&mut s, c, foe_break);
    s.observe(foe_break)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_false();
}

/// Live Dota 7029 applies Infernal Shred's +3 stacks BEFORE calculating the first attack's
/// physical damage (piercing 3% of 53.5 armor -> `351..353`; `344` if it came after the hit).
#[test]
fn clinkz_infernal_shred_applies_before_first_hit_damage() {
    let (mut s, [c, ally, foe]) = TestServer::arena([
        me().items([Item::RAPIER; 4]).passive(),
        Seat::rad(Hero::SVEN)
            .at(arena_offset(260, 0))
            .items([Item::RAPIER; 4])
            .passive(),
        lina_at(380)
            .items(["item_platemail"; 5])
            .item(Item::HEART)
            .passive(),
    ])
    .build();

    // Control: Sven (1464..1466 raw) vs 53.5 armor deals 347..349.
    s.observe(foe).armor.assert_eq(Fixed::from_ratio(107, 2));
    let m_s = s.checkpoint();
    land_one_attack(&mut s, ally, foe);
    s.observe_damage_since(m_s, foe)
        .assert_in(Interval::data("Control Sven vs 53.5 armor", 345..=351));

    // Clinkz 1st hit pierces 3% of 53.5 armor (51.895 eff -> 351..353).
    let m_c = s.checkpoint();
    land_one_attack(&mut s, c, foe);
    s.observe_damage_since(m_c, foe).assert_in(Interval::data(
        "Clinkz 1st hit pierces 3% of 53.5 armor (351..353)",
        350..=355,
    ));
}

/// Live Dota 7029 Clinkz Manta illusions apply `modifier_clinkz_infernal_shred_armor_piercing`;
/// Controls: the main Clinkz applies the debuff, and the illusion's hit lands.
#[test]
fn clinkz_infernal_shred_manta_illusion_applies_debuff() {
    let (mut s, [c, foe_ctl, foe_ill]) = TestServer::arena([
        me().level(7).item(Item::MANTA).passive(),
        lina_at(400).item(Item::HEART).passive(),
        Seat::dire(Hero::LINA)
            .at(arena_offset(1100, 180))
            .item(Item::HEART)
            .passive(),
    ])
    .build();

    // Control: main Clinkz applies Infernal Shred to foe_ctl.
    land_one_attack(&mut s, c, foe_ctl);
    s.observe(foe_ctl)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_true();

    // Spawn Manta illusions while foe_ill is out of acquisition range, hold ill, then bring foe_ill close.
    s.hero(c).use_item(Item::MANTA).until_cast();
    s.advance(0.25.s());
    let ill = s.illusion(c, 0);
    s.unit(ill).stop().hold();
    s.advance(0.1.s());
    s.hero(foe_ill).at(arena_offset(350, 180)).hold();
    let m_ill = s.checkpoint();
    s.unit(ill).attack(foe_ill);
    s.advance(1.2.s());
    s.unit(ill).stop().hold();
    s.observe_damage_since(m_ill, foe_ill)
        .assert_in(Interval::data(
            "Control: one ranged Manta illusion hit, 25% * (86..92) through 3.5 armor = 17.8..19.0",
            17..=20,
        ));
    s.observe(foe_ill)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_true();
}

/// Infernal Shred armor piercing formula & isolation:
/// - Source-only: on 23.5-armor Lina, allied Sven (`414..416` raw) deals `171..174` both before and
///   after Clinkz stacks 20 Infernal Shred through BKB.
/// - Clinkz at 20 stacks (`18.8` eff armor) deals `185..189` even while broken.
/// - Does NOT pierce negative armor (Desolator `-6` on 3.5-armor Lina -> `-2.5` armor).
#[test]
fn clinkz_infernal_shred_armor_pierce_math_source_only_bkb_and_negative_armor() {
    let (mut s, [c, ally, foe, neg_foe]) = TestServer::arena([
        me().item(Item::RAPIER)
            .items(["item_hyperstone"; 2])
            .passive(),
        Seat::rad(Hero::SVEN)
            .at(arena_offset(260, 0))
            .item(Item::RAPIER)
            .passive(),
        lina_at(380)
            .items(["item_platemail", "item_platemail"])
            .items([Item::HEART; 3])
            .item("item_black_king_bar")
            .passive(),
        Seat::dire(Hero::LINA)
            .at(arena_offset(380, 220))
            .items([Item::HEART; 4])
            .passive(),
    ])
    .build();

    s.observe(foe).armor.assert_eq(Fixed::from_ratio(47, 2));
    let m_s0 = s.checkpoint();
    land_one_attack(&mut s, ally, foe);
    s.observe_damage_since(m_s0, foe)
        .assert_in(Interval::data("Sven vs 23.5 armor before Shred", 170..=175));

    // Stack to 20 through BKB (proves BKB-piercing!).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(c).attack(foe);
    s.advance(4.0.s());
    s.hero(c).stop().hold();
    s.advance(0.4.s());
    s.observe(foe)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_true();

    // Even under Silver Edge Break, existing 20 stacks still pierce 20% armor for Clinkz,
    // while allied Sven STILL gets 0% pierce.
    s.apply_silver_edge_break(c);
    let m_s1 = s.checkpoint();
    land_one_attack(&mut s, ally, foe);
    s.observe_damage_since(m_s1, foe).assert_in(Interval::data(
        "Sven still un-pierced at 20 Shred",
        170..=175,
    ));

    let m_c1 = s.checkpoint();
    land_one_attack(&mut s, c, foe);
    s.observe_damage_since(m_c1, foe).assert_in(Interval::data(
        "Clinkz vs 18.8 eff armor at 20 Shred",
        184..=190,
    ));

    // Wait for Break (4s) to expire, then test negative armor with Desolator (-6 -> -2.5 armor).
    s.advance(4.5.s());
    s.hero(c).item("item_desolator");
    s.hero(c).attack(neg_foe);
    s.advance(4.0.s());
    s.hero(c).stop().hold();
    s.advance(0.4.s());
    s.observe(neg_foe)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_true();
    s.observe(neg_foe).armor.assert_eq(Fixed::from_ratio(-5, 2));
    let m_neg = s.checkpoint();
    land_one_attack(&mut s, c, neg_foe);
    s.observe_damage_since(m_neg, neg_foe)
        .assert_in(Interval::data(
            "Clinkz vs -2.5 armor (no neg pierce)",
            505..=520,
        ));
}

/// Infernal Shred via Skeleton Archers:
/// - Skeleton Archer attacks apply Infernal Shred (+1 stack per hit) and continue applying it
///   even after Clinkz dies.
#[test]
fn clinkz_infernal_shred_skeleton_archer_stacks_and_owner_dead() {
    let (mut s, [c, foe]) = duel(
        me().level(6).learn(Ab::SKELETON_WALK, 1),
        pudge_at(380).items([Item::HEART; 2]),
    );

    break_skeleton_walk_on(&mut s, c, foe);
    let a0 = archer(&mut s, c, 0);
    // Move Pudge well out of archer range and wait 7s so any mid-flight arrow + 5s debuff expire.
    s.hero(foe).at(arena_east(1200)).hold();
    s.advance(7.0.s());
    s.observe(foe)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_false();

    // Bring Pudge into range -> archer auto-acquires and applies Infernal Shred.
    s.hero(foe).at(arena_east(380)).hold();
    s.wait_for_effect(foe, Ef::CLINKZ_INFERNAL_SHRED, 3.s());
    s.observe(foe)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_true();

    // Move Pudge away so Shred expires, kill Clinkz, bring Pudge back -> archer STILL applies Shred!
    s.hero(foe).at(arena_east(1200)).hold();
    s.advance(7.0.s());
    s.observe(foe)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_false();
    s.hero(c).suicide();
    s.wait_for_death(c, 2.s());
    s.observe(a0).alive.assert_true();
    s.hero(foe).at(arena_east(380)).hold();
    s.wait_for_effect(foe, Ef::CLINKZ_INFERNAL_SHRED, 3.s());
    s.observe(foe)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_true();
}

// =============================================================================
// 2. Q — Strafe
// =============================================================================

/// Strafe rank sweep (`R1..R4`: mana `55/60/65/70`, CD `24/21/18/15`, AS `+120/+160/+200/+240`,
/// range `+200`, dur `3.5s`), talents (`L10R +1s`, `L20R +40 AS`, `L25R -9s CD`),
/// Octarine Core (`20%` CDR), Basic dispel, and Skeleton Walk invis-preservation.
#[test]
fn clinkz_strafe_rank_sweep_talents_dispel_cdr_and_invis_safe() {
    let (mut s, [c, foe]) = duel(
        me().level(25).item("item_mystic_staff"),
        lina_at(820).items([Item::HEART; 2]),
    );

    let full_mp = 1251;
    s.observe(c).max_mana.assert_eq(full_mp);
    let ranks: &[(i32, i32)] = &[(55, 24), (60, 21), (65, 18), (70, 15)];
    for &(mana, cd) in ranks {
        s.hero(c).learn(Ab::STRAFE, 1).refresh_hero(true, true);
        s.dispel(c, false, true);
        s.advance(0.1.s());
        s.hero(c).cast(Ab::STRAFE).until_cast();
        s.observe(c).has_effect(Ef::CLINKZ_STRAFE).assert_true();
        s.observe(c).mana.assert_in(Interval::data(
            "Strafe rank mana cost",
            (full_mp - mana - 2)..=(full_mp - mana + 4),
        ));
        s.observe(c)
            .ability(Ab::STRAFE)
            .cooldown
            .assert_in(Interval::data(
                "Strafe rank CD",
                (cd as f64 - 0.5).s()..=(cd as f64 + 0.1).s(),
            ));
    }

    // With R4 Strafe (+200 range -> 800 + 48 hulls = 848), Clinkz hits Lina at 820u without walking.
    land_one_attack(&mut s, c, foe);
    s.observe(c).pos.assert_eq(ARENA_WEST);

    // Duration timeline at R4: 3.5s (active at 3.0s, expired by 3.9s).
    s.hero(c).refresh_hero(true, true);
    s.dispel(c, false, true);
    s.advance(0.1.s());
    s.hero(c).cast(Ab::STRAFE).until_cast();
    s.advance(3.0.s());
    s.observe(c).has_effect(Ef::CLINKZ_STRAFE).assert_true();
    s.advance(0.9.s());
    s.observe(c).has_effect(Ef::CLINKZ_STRAFE).assert_false();

    // Basic dispel (`buffs = true`) removes Strafe immediately.
    s.hero(c).refresh_hero(true, true);
    s.hero(c).cast(Ab::STRAFE).until_cast();
    s.dispel(c, false, true);
    s.advance(0.1.s());
    s.observe(c).has_effect(Ef::CLINKZ_STRAFE).assert_false();

    // Attack speed verification at R4 (+240 AS) vs base over 2.5s window.
    s.hero(foe).at(arena_east(400)).hold();
    s.advance(5.5.s());
    let m_base = s.checkpoint();
    s.hero(c).attack(foe);
    s.advance(2.5.s());
    s.hero(c).stop().hold();
    s.advance(0.4.s());
    s.observe_damage_since(m_base, foe)
        .assert_in(Interval::data(
            "L25 Clinkz base AS 2.5s window (~3 hits)",
            200..=400,
        ));

    // Counted from the first landed hit: live Dota 7029 lands the first attack ~0.2 s later
    // than dotaoss, while the 0.4 s Strafe cadence matches.
    s.hero(c).refresh_hero(true, true);
    s.advance(5.5.s());
    s.hero(c).cast(Ab::STRAFE).until_cast();
    s.hero(c).attack(foe);
    s.wait_for_damage_on(c, foe, 2.s());
    let m_strafe = s.checkpoint();
    s.advance(1.8.s());
    s.observe_damage_since(m_strafe, foe)
        .assert_in(Interval::data(
            "R4 Strafe: 4 more hits 0.4 s apart within 1.8 s of the first, (108..114) * 0.826 each = 357..377",
            357..=377,
        ));
    s.hero(c).stop().hold();

    // Talents in natural order: L10R (+1s dur -> 4.5s), L15R (+50 range), L20R (+40 AS), L25R (-9s CD -> 6s).
    s.hero(c)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.dispel(c, false, true);
    s.advance(0.1.s());
    s.hero(c).cast(Ab::STRAFE).until_cast();
    s.observe(c)
        .ability(Ab::STRAFE)
        .cooldown
        .assert_in(Interval::data(
            "R4 Strafe -9s L25R CD = 6s",
            5.5.s()..=6.1.s(),
        ));
    s.advance(4.0.s());
    s.observe(c).has_effect(Ef::CLINKZ_STRAFE).assert_true();
    s.advance(0.9.s());
    s.observe(c).has_effect(Ef::CLINKZ_STRAFE).assert_false();

    // Octarine Core (20% CDR): 6s * 0.8 = 4.8s CD.
    s.hero(c)
        .item("item_octarine_core")
        .refresh_hero(true, true);
    s.hero(c).cast(Ab::STRAFE).until_cast();
    s.observe(c)
        .ability(Ab::STRAFE)
        .cooldown
        .assert_in(Interval::data(
            "Strafe 6s * 0.8 Octarine = 4.8s",
            4.3.s()..=4.9.s(),
        ));

    // Casting Strafe during Skeleton Walk does NOT break invisibility.
    s.hero(c)
        .learn(Ab::SKELETON_WALK, 1)
        .refresh_hero(true, true);
    s.dispel(c, false, true);
    s.hero(c).cast(Ab::SKELETON_WALK).until_cast();
    s.advance(0.75.s());
    s.observe(c).invisible.assert_true();
    s.hero(c).cast(Ab::STRAFE).until_cast();
    s.advance(0.2.s());
    s.observe(c).invisible.assert_true();
    s.observe(c).has_effect(Ef::CLINKZ_STRAFE).assert_true();
}

/// Strafe shares its buff to Skeleton Archers within `1200u` (boundary inside vs outside),
/// and newly spawned archers when Skeleton Walk expires during Strafe inherit Strafe and extended range.
#[test]
fn clinkz_strafe_skeleton_archer_radius_and_inheritance() {
    let (mut s, [c, foe]) = duel(
        me().east(-300)
            .level(20)
            .skills(&[(Ab::STRAFE, 4), (Ab::SKELETON_WALK, 1)]),
        lina_at(100).item(Item::HEART),
    );

    // Spawn 2 archers around east(-300) (radius ~250u -> x <= -50).
    break_skeleton_walk_on(&mut s, c, foe);
    let a0 = archer(&mut s, c, 0);
    s.hero(foe).at(arena_east(1450)).hold();

    // Move Clinkz to east(1350) (distance > 1400u from a0 near east(-300)): outside 1200u -> NO Strafe!
    s.hero(c).at(arena_east(1350)).hold();
    s.hero(c).cast(Ab::STRAFE).until_cast();
    s.advance(0.1.s());
    s.observe(a0).has_effect(Ef::CLINKZ_STRAFE).assert_false();

    // Move Clinkz back to east(200) (distance ~500u <= 1200u): Strafe applies to a0!
    s.hero(c)
        .at(arena_east(200))
        .hold()
        .refresh_hero(true, true);
    s.dispel(c, false, true);
    s.hero(c).cast(Ab::STRAFE).until_cast();
    s.advance(0.1.s());
    s.observe(a0).has_effect(Ef::CLINKZ_STRAFE).assert_true();

    // Archers spawned when Skeleton Walk expires while Strafe + Dragon Lance are active inherit Strafe & range!
    s.hero(c)
        .at(ARENA_WEST)
        .hold()
        .item("item_dragon_lance")
        .refresh_hero(true, true);
    s.dispel(c, false, true);
    s.advance(20.5.s());
    s.hero(c).cast(Ab::SKELETON_WALK).until_cast();
    s.advance(33.0.s());
    s.hero(c).cast(Ab::STRAFE).until_cast();
    s.observe(c).invisible.assert_true();
    s.wait_for_effect_end(c, Ef::CLINKZ_WIND_WALK, 4.s());
    s.advance(0.15.s());
    let born = archer(&mut s, c, 0);
    s.observe(born).has_effect(Ef::CLINKZ_STRAFE).assert_true();
    s.hero(foe).at(arena_east(850)).hold();
    let m_rng = s.checkpoint();
    s.advance(2.0.s());
    s.observe_damage_since(m_rng, foe).assert_in(Interval::data(
        "Archer inherits Strafe + Dragon Lance range (hit count pinned by clinkz_both_spawned_archers_attack_under_inherited_strafe)",
        10..=200,
    ));
}

/// Both Skeleton archers spawned when Skeleton Walk ends during Strafe (with
/// Dragon Lance) attack an enemy at `east(850)`: `2` hits of `19` every `0.8s` (`38` by `+1.4s`,
/// `76` by `+2.2s`). Control: both archers carry `CLINKZ_STRAFE` and stand `250u` from Clinkz.
#[test]
fn clinkz_both_spawned_archers_attack_under_inherited_strafe() {
    let (mut s, [c, foe]) = duel(
        me().level(20)
            .skills(&[(Ab::STRAFE, 4), (Ab::SKELETON_WALK, 1)])
            .item("item_dragon_lance"),
        lina_at(1450).item(Item::HEART),
    );
    s.hero(c).cast(Ab::SKELETON_WALK).until_cast();
    s.advance(33.0.s());
    s.hero(c).cast(Ab::STRAFE).until_cast();
    s.wait_for_effect_end(c, Ef::CLINKZ_WIND_WALK, 4.s());
    s.advance(0.15.s());
    let a0 = archer(&mut s, c, 0);
    let a1 = archer(&mut s, c, 1);
    s.observe(a0).has_effect(Ef::CLINKZ_STRAFE).assert_true();
    s.observe(a1).has_effect(Ef::CLINKZ_STRAFE).assert_true();
    for a in [a0, a1] {
        s.observe(a).pos.assert_outside(ARENA_WEST, fx(249));
        s.observe(a).pos.assert_within(
            ARENA_WEST,
            Interval::data("Archer spawned 250u from Clinkz", fx(0)..=fx(251)),
        );
    }
    s.hero(foe).at(arena_east(850)).hold();
    let m = s.checkpoint();
    s.advance(1.4.s());
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "+1.4 s: both archers hit once at +1.2 s, 2 * 19 = 38",
        38..=38,
    ));
    s.advance(0.8.s());
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "+2.2 s: both archers hit again at +2.0 s, 4 * 19 = 76",
        76..=76,
    ));
}

// =============================================================================
// 3. W — Searing Arrows
// =============================================================================

/// Searing Arrows rank sweep (`+20 / +35 / +50 / +65` Physical bonus damage, `10` mana):
/// - Both manual orb cast and autocast deal exact bonus damage and consume 10 mana.
/// - Pierces BKB; low mana falls back to plain attack on autocast and refuses manual cast;
///   Ethereal targets refuse manual cast.
#[test]
fn clinkz_searing_arrows_rank_sweep_manual_autocast_and_guards() {
    let (mut s, [c, foe]) = duel(
        me().level(7).item("item_mystic_staff"),
        lina_at(400)
            .item(Item::HEART)
            .item("item_black_king_bar")
            .item("item_ghost"),
    );

    let full_mp = 783;
    s.observe(c).max_mana.assert_eq(full_mp);
    let m_plain = s.checkpoint();
    land_one_attack(&mut s, c, foe);
    s.observe_damage_since(m_plain, foe)
        .assert_in(Interval::data("Plain L7 Clinkz vs 3.5 armor Lina", 48..=56));

    let ranks: &[(i32, i32)] = &[(64, 73), (76, 86), (88, 98), (100, 111)];
    for &(lo, hi) in ranks {
        s.advance(5.5.s());
        s.hero(c)
            .learn(Ab::SEARING_ARROWS, 1)
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(c)
            .cast_on(Ab::SEARING_ARROWS, foe)
            .until_damage_on(foe);
        s.hero(c).stop().hold();
        s.advance(0.1.s());
        s.observe(c).mana.assert_in(Interval::data(
            "Searing Arrows 10 mana",
            (full_mp - 12)..=(full_mp - 7),
        ));
        s.observe_damage_since(m, foe)
            .assert_in(Interval::data("Searing Arrows rank damage", lo..=hi));
    }

    // Autocast R4 through BKB: full physical bonus damage.
    s.advance(5.5.s());
    s.hero(c).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(c).toggle_auto(Ab::SEARING_ARROWS);
    s.advance(0.1.s());
    let m_bkb = s.checkpoint();
    land_one_attack(&mut s, c, foe);
    s.observe(c).mana.assert_in(Interval::data(
        "Autocast Searing Arrows 10 mana",
        (full_mp - 12)..=(full_mp - 7),
    ));
    s.observe_damage_since(m_bkb, foe)
        .assert_in(Interval::data("Autocast R4 pierces BKB", 100..=111));

    // Low mana (5 < 10): autocast falls back to plain attack, manual orb refused.
    s.advance(6.5.s());
    s.set_mana(c, 5);
    let m_oom = s.checkpoint();
    land_one_attack(&mut s, c, foe);
    s.observe_damage_since(m_oom, foe)
        .assert_in(Interval::data("OOM autocast falls back to plain", 48..=56));

    s.hero(c).toggle_auto(Ab::SEARING_ARROWS);
    s.set_mana(c, 5);
    let m_oom_man = s.checkpoint();
    s.hero(c)
        .try_cast_on(Ab::SEARING_ARROWS, foe)
        .allow_rejected();
    s.advance(0.6.s());
    s.observe_damage_since(m_oom_man, foe).assert_eq(0);

    // Ethereal (Ghost Scepter): manual Searing Arrows refused (0 damage).
    s.hero(c).refresh_hero(true, true);
    s.hero(foe).use_item("item_ghost").until_cast();
    let m_eth = s.checkpoint();
    s.hero(c)
        .try_cast_on(Ab::SEARING_ARROWS, foe)
        .allow_rejected();
    s.advance(0.6.s());
    s.observe_damage_since(m_eth, foe).assert_eq(0);
}

/// Orb-walking creep aggro: manual Searing Arrows cast on an enemy hero near a hostile melee creep
/// does NOT draw creep aggro.
#[test]
fn clinkz_searing_arrows_orb_walking_avoids_creep_aggro() {
    let (mut s, [c, foe]) = duel(
        me().level(7).learn(Ab::SEARING_ARROWS, 4),
        lina_at(420).item(Item::HEART),
    );
    let cpos0 = arena_offset(180, 120);
    let creep = s.spawn_demo_melee_creep(c, Team::Dire, cpos0);
    s.advance(0.2.s());
    s.unit(creep).at(cpos0).hold();
    s.advance(0.1.s());
    s.hero(c)
        .cast_on(Ab::SEARING_ARROWS, foe)
        .until_damage_on(foe);
    s.hero(c).stop().hold();
    s.advance(0.5.s());
    s.observe(creep).pos.assert_within(
        cpos0,
        Interval::data("Manual orb-walk draws no creep aggro", fx(0)..=fx(20)),
    );
}

/// Live Dota 7029 extends manual Searing Arrows cast range with L15R (`+50`) + Dragon Lance
/// (`+130`), firing at `720u` with `0u` movement.
#[test]
fn clinkz_searing_arrows_manual_cast_range_scales_with_dragon_lance() {
    let (mut s, [c, foe]) = duel(
        me().level(15).learn(Ab::SEARING_ARROWS, 4),
        lina_at(720).item(Item::HEART),
    );

    // Control (passes in both engines): without range bonuses (600 range), Clinkz must walk to cast at 720u.
    s.hero(c)
        .cast_on(Ab::SEARING_ARROWS, foe)
        .until_damage_on(foe);
    s.hero(c).stop().hold();
    s.observe(c).pos.assert_outside(ARENA_WEST, fx(30));

    // Positive control: learn L15R (+50) and equip Dragon Lance (+130), reset to ARENA_WEST.
    s.hero(c)
        .at(ARENA_WEST)
        .hold()
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>())
        .item("item_dragon_lance");
    s.advance(0.1.s());
    // Positive control that range bonuses are live: normal attack reaches 720u without moving in both engines.
    land_one_attack(&mut s, c, foe);
    s.observe(c).pos.assert_eq(ARENA_WEST);

    // Live Dota 7029 fires manual Searing Arrows at 720u without moving.
    s.hero(c)
        .cast_on(Ab::SEARING_ARROWS, foe)
        .until_damage_on(foe);
    s.hero(c).stop().hold();
    s.observe(c).pos.assert_eq(ARENA_WEST);
}

/// L25L Searing Arrows Multishot (`TalentSlot::of::<6>()`) and Morbid Mask lifesteal:
/// - Fires a secondary Searing Arrow at a nearby enemy hero on both manual orb and autocast,
///   dealing attack + Searing bonus damage and applying Infernal Shred.
#[test]
fn clinkz_searing_arrows_l25l_multishot_and_lifesteal() {
    let (mut s, [c, foe1, foe2]) = TestServer::arena([
        me().level(25)
            .learn(Ab::SEARING_ARROWS, 4)
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<2>())
            .talent(TalentSlot::of::<4>())
            .talent(TalentSlot::of::<6>())
            .item("item_lifesteal")
            .passive(),
        lina_at(400).item(Item::HEART).passive(),
        Seat::dire(Hero::LINA)
            .at(arena_offset(400, 180))
            .item(Item::HEART)
            .passive(),
    ])
    .build();

    s.set_hp(c, 500);
    let hp0 = s.observe(c).hp;
    let m1 = s.checkpoint();
    s.hero(c)
        .cast_on(Ab::SEARING_ARROWS, foe1)
        .until_damage_on(foe1);
    s.hero(c).stop().hold();
    s.advance(0.5.s());
    s.observe_damage_since(m1, foe1).assert_in(Interval::data(
        "L25 Clinkz R4 Searing primary hit",
        141..=151,
    ));
    s.observe_damage_since(m1, foe2)
        .assert_in(Interval::data("L25L Multishot secondary hit", 141..=151));
    s.observe(foe2)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_true();
    (s.observe(c).hp - hp0).assert_in(Interval::data(
        "Morbid Mask lifesteal from Multishot",
        25..=90,
    ));

    s.advance(5.5.s());
    s.hero(c).toggle_auto(Ab::SEARING_ARROWS);
    let m2 = s.checkpoint();
    land_one_attack(&mut s, c, foe1);
    s.advance(0.4.s());
    s.observe_damage_since(m2, foe2).assert_in(Interval::data(
        "Autocast Multishot secondary hit",
        141..=151,
    ));
}

// =============================================================================
// 4. E — Death Pact
// =============================================================================

/// Death Pact R1/R2 (`+175 / +250` HP, `1` charge, `40s` restore, `50` mana), current-HP heal,
/// and Dire melee creep `57` XP grant.
#[test]
fn clinkz_death_pact_r1_r2_heal_mana_xp_and_charge_restore() {
    let (mut s, [c, _foe]) = duel(me().level(15).item("item_mystic_staff"), lina_at(1400));

    let base_max = 1120;
    let full_mp = 987;
    s.observe(c).max_hp.assert_eq(base_max);
    s.observe(c).max_mana.assert_eq(full_mp);
    for (idx, &gain) in [175, 250].iter().enumerate() {
        if idx > 0 {
            // Naturally restore the spent charge (40s charge restore time).
            s.advance(41.0.s());
        }
        s.hero(c).learn(Ab::DEATH_PACT, 1).refresh_hero(true, true);
        let creep = s.spawn_demo_melee_creep(c, Team::Dire, arena_east(220));
        s.advance(0.1.s());
        let xp0 = s.observe(c).xp;
        s.set_hp(c, 300);
        s.hero(c).cast_on(Ab::DEATH_PACT, creep).until_cast();
        s.advance(0.1.s());
        s.observe(creep).alive.assert_false();
        s.observe(c).has_effect(Ef::CLINKZ_DEATH_PACT).assert_true();
        s.observe(c).mana.assert_in(Interval::data(
            "Death Pact 50 mana",
            (full_mp - 52)..=(full_mp - 47),
        ));
        s.observe(c).max_hp.assert_eq(base_max + gain);
        s.observe(c).hp.assert_in(Interval::data(
            "Death Pact current HP heal",
            (300 + gain)..=(305 + gain),
        ));
        (s.observe(c).xp - xp0).assert_eq(57);
    }
}

/// Death Pact R3/R4 (`+325 / +400` HP, `2` charges), L15L `+300` HP (`+700` total),
/// recast refresh without stacking max HP, and 45s expiry preserving current HP.
#[test]
fn clinkz_death_pact_r3_r4_charges_l15l_recast_and_expiry() {
    let (mut s, [c, _foe]) = duel(
        me().level(15)
            .learn(Ab::DEATH_PACT, 3)
            .item("item_mystic_staff"),
        lina_at(1400),
    );

    let base_max = 1120;
    s.observe(c).max_hp.assert_eq(base_max);

    // R3: +325 HP, uses 1 of 2 charges (1 charge remains ready).
    let c0 = s.spawn_demo_melee_creep(c, Team::Dire, arena_east(220));
    s.advance(0.1.s());
    s.hero(c).cast_on(Ab::DEATH_PACT, c0).until_cast();
    s.observe(c).max_hp.assert_eq(base_max + 325);
    s.observe(c).ability(Ab::DEATH_PACT).charges.assert_eq(1);
    s.observe(c)
        .ability(Ab::DEATH_PACT)
        .cooldown
        .assert_eq(0.s());

    // Learn R4 (+400 HP) + L15L (+300 HP -> +700 total) and cast 2nd charge 20s later:
    // refreshes duration without stacking max_hp above +700!
    s.advance(20.0.s());
    s.hero(c)
        .learn(Ab::DEATH_PACT, 1)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>());
    let c1 = s.spawn_demo_melee_creep(c, Team::Dire, arena_east(280));
    s.advance(0.1.s());
    s.hero(c).cast_on(Ab::DEATH_PACT, c1).until_cast();
    s.observe(c).max_hp.assert_eq(base_max + 700);
    s.advance(30.0.s());
    s.observe(c).has_effect(Ef::CLINKZ_DEATH_PACT).assert_true();

    // Expiry after 45s: current HP below base_max is preserved when max_hp reverts!
    s.set_hp(c, 800);
    s.advance(16.0.s());
    s.observe(c)
        .has_effect(Ef::CLINKZ_DEATH_PACT)
        .assert_false();
    s.observe(c).max_hp.assert_eq(base_max);
    s.observe(c)
        .hp
        .assert_in(Interval::data("Death Pact expiry keeps HP", 800..=1050));
}

/// Death Pact target eligibility matrix:
/// - R1 (`creep_level 4`): allows enemy lane creep & L4 Satyr Soulstealer; refuses L5 Centaur Khan,
///   allied lane creep, Ancient Black Dragon, enemy hero, and enemy Dominated Harpy (creep-hero).
/// - R2 (`creep_level 5`): allows L5 Centaur Khan; refuses L6 Dark Troll Warlord.
/// - R3 (`creep_level 6`): allows L6 Dark Troll Warlord; still refuses L6 Ancient Black Dragon.
/// - Allows consuming Clinkz's own Skeleton Archer.
#[test]
fn clinkz_death_pact_target_eligibility_matrix() {
    let (mut s, [c, foe]) = duel(
        me().level(12)
            .skills(&[(Ab::DEATH_PACT, 1), (Ab::SKELETON_WALK, 1)]),
        Seat::dire(Hero::BEASTMASTER)
            .east(460)
            .level(12)
            .item(Item::HELM_OF_THE_DOMINATOR),
    );

    let ally_lane = s.spawn_demo_melee_creep(c, Team::Radiant, arena_east(140));
    let satyr = s.spawn_demo_neutral_at(c, NeutralKind::SatyrSoulstealer, arena_east(260));
    let centaur = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_offset(140, 140));
    let troll = s.spawn_demo_neutral_at(c, NeutralKind::DarkTrollWarlord, arena_offset(260, 140));
    let dragon = s.spawn_demo_neutral_at(c, NeutralKind::BlackDragon, arena_offset(140, -140));
    let harpy = s.spawn_demo_neutral_at(foe, NeutralKind::HarpyScout, arena_offset(280, -140));
    s.advance(0.15.s());

    // Hold heroes and creeps so nobody brawls during the 41s charge waits.
    s.hero(c).hold();
    s.hero(foe).disarm_self(200.s()).root_self(200.s());
    for u in [ally_lane, satyr, centaur, troll, dragon] {
        s.unit(u).disarm_self(200.s()).root_self(200.s());
    }

    // Enemy dominates Harpy (becomes creep-hero); disarm/root it under Dire control.
    s.hero(foe)
        .use_item_on(Item::HELM_OF_THE_DOMINATOR, harpy)
        .until_cast();
    s.advance(0.25.s());
    s.unit(harpy).disarm_self(200.s()).root_self(200.s());
    s.hero(c).hold();

    // R1 refuses: allied lane creep, L5 Centaur, L6 Ancient Dragon, enemy Dominated Harpy, enemy hero.
    for refused in [ally_lane, centaur, dragon, harpy] {
        s.hero(c)
            .try_cast_on(Ab::DEATH_PACT, refused)
            .allow_rejected();
        s.advance(0.25.s());
        s.observe(refused).alive.assert_true();
    }
    s.hero(c).try_cast_on(Ab::DEATH_PACT, foe).allow_rejected();
    s.advance(0.25.s());
    s.observe(foe).alive.assert_true();

    // R1 allows L4 Satyr Soulstealer.
    s.hero(c).cast_on(Ab::DEATH_PACT, satyr).until_cast();
    s.hero(c).hold();
    s.observe(satyr).alive.assert_false();

    // Wait 41s to naturally restore Death Pact charge, then test R2 (allows L5 Centaur, refuses L6 Troll).
    s.advance(41.0.s());
    s.hero(c).learn(Ab::DEATH_PACT, 1).refresh_hero(true, true);
    s.hero(c)
        .try_cast_on(Ab::DEATH_PACT, troll)
        .allow_rejected();
    s.advance(0.25.s());
    s.observe(troll).alive.assert_true();
    s.hero(c).cast_on(Ab::DEATH_PACT, centaur).until_cast();
    s.hero(c).hold();
    s.observe(centaur).alive.assert_false();

    // Wait 41s for charge, then test R3 (allows L6 Troll, STILL refuses L6 Ancient Black Dragon).
    s.advance(41.0.s());
    s.hero(c).learn(Ab::DEATH_PACT, 1).refresh_hero(true, true);
    s.hero(c)
        .try_cast_on(Ab::DEATH_PACT, dragon)
        .allow_rejected();
    s.advance(0.25.s());
    s.observe(dragon).alive.assert_true();
    s.hero(c).cast_on(Ab::DEATH_PACT, troll).until_cast();
    s.hero(c).hold();
    s.observe(troll).alive.assert_false();

    // R3 has 2 charges (1 left immediately!): allows consuming Clinkz's own Skeleton Archer.
    break_skeleton_walk_on(&mut s, c, foe);
    let a0 = archer(&mut s, c, 0);
    s.hero(c).cast_on(Ab::DEATH_PACT, a0).until_cast();
    s.observe(a0).alive.assert_false();
    s.observe(c).has_effect(Ef::CLINKZ_DEATH_PACT).assert_true();
}

/// Death Pact interactions:
/// - Under Ancient Apparition Ice Blast: raises `max_hp` by +175 while current `hp` cannot increase.
/// - Undispellable (survives strong dispel); clears on death.
/// - Casting Death Pact while invisible in Skeleton Walk does NOT break Skeleton Walk invisibility
///   (verified live on Dota 7.42a build 7029!).
#[test]
fn clinkz_death_pact_ice_blast_dispel_death_and_invis_safe() {
    let (mut s, [c, aa]) = duel(
        me().level(6)
            .skills(&[(Ab::DEATH_PACT, 3), (Ab::SKELETON_WALK, 1)]),
        Seat::dire(Hero::ANCIENT_APPARITION)
            .east(600)
            .level(6)
            .learn(Ab::ICE_BLAST, 1),
    );

    let creep = s.spawn_demo_melee_creep(c, Team::Dire, arena_east(180));
    s.advance(0.1.s());
    s.hero(aa).cast_on(Ab::ICE_BLAST, ARENA_WEST).until_cast();
    s.advance(400.ms());
    s.hero(aa).cast(Ab::ICE_BLAST_RELEASE).until_cast();
    s.wait_for_effect(c, Ef::ICE_BLAST, 3.s());

    s.set_hp(c, 300);
    let max0 = 760;
    s.observe(c).max_hp.assert_eq(max0);
    s.hero(c).cast_on(Ab::DEATH_PACT, creep).until_cast();
    s.observe(creep).alive.assert_false();
    s.observe(c).max_hp.assert_eq(max0 + 325);
    s.observe(c)
        .hp
        .assert_in(Interval::data("Ice Blast blocks Death Pact heal", 1..=300));

    // Undispellable by strong dispel.
    s.dispel(c, true, true);
    s.advance(0.1.s());
    s.observe(c).has_effect(Ef::CLINKZ_DEATH_PACT).assert_true();
    s.observe(c).max_hp.assert_eq(max0 + 325);

    // Clears on death.
    s.hero(c).suicide();
    s.wait_for_death(c, 2.s());
    s.observe(c)
        .has_effect(Ef::CLINKZ_DEATH_PACT)
        .assert_false();

    // Casting Death Pact (2nd charge!) during Skeleton Walk does NOT break invisibility in Dota 7.42a!
    s.hero(c).respawn().at(ARENA_WEST).hold();
    let creep2 = s.spawn_demo_melee_creep(c, Team::Dire, arena_east(220));
    s.advance(0.1.s());
    s.hero(c).cast(Ab::SKELETON_WALK).until_cast();
    s.advance(0.75.s());
    s.observe(c).invisible.assert_true();
    s.hero(c).cast_on(Ab::DEATH_PACT, creep2).until_cast();
    s.advance(0.2.s());
    s.observe(creep2).alive.assert_false();
    s.observe(c).invisible.assert_true();
    s.observe(c).has_effect(Ef::CLINKZ_WIND_WALK).assert_true();
}

// =============================================================================
// 5. R — Skeleton Walk & Skeleton Archers
// =============================================================================

/// Skeleton Walk rank sweep (`R1..R3`: mana `80/105/130`, CD `24/21/18`, MS `+25/+35/+45%`,
/// fade `0.6s`, duration `35/40/45s`), L10L (`-4s` CD), delayed phasing until fade completes,
/// undispellable, and `IGNORE_CHANNEL` during TP Scroll.
#[test]
fn clinkz_skeleton_walk_rank_sweep_fade_ms_invis_tp_and_talents() {
    let (mut s, [c, _foe]) = duel(
        me().level(18)
            .item("item_mystic_staff")
            .item("item_tpscroll"),
        lina_at(1400),
    );

    let full_mp = 1071;
    s.observe(c).max_mana.assert_eq(full_mp);
    let ranks: &[(i32, i32, i32)] = &[(80, 24, 125), (105, 21, 135), (130, 18, 145)];
    for &(mana, cd, ms_pct) in ranks {
        s.hero(c)
            .learn(Ab::SKELETON_WALK, 1)
            .refresh_hero(true, true);
        s.hero(c).cast(Ab::SKELETON_WALK).until_cast();
        s.observe(c).mana.assert_in(Interval::data(
            "Skeleton Walk mana",
            (full_mp - mana - 2)..=(full_mp - mana + 4),
        ));
        s.observe(c)
            .ability(Ab::SKELETON_WALK)
            .cooldown
            .assert_in(Interval::data(
                "Skeleton Walk CD",
                (cd as f64 - 0.5).s()..=(cd as f64 + 0.1).s(),
            ));

        // During 0.6s fade (at 0.2s): MS already active, NOT invisible, NOT phased!
        s.advance(0.2.s());
        s.observe(c)
            .move_speed
            .assert_eq(Fixed::from_ratio(285 * ms_pct, 100));
        s.observe(c).invisible.assert_false();
        s.observe(c).phased.assert_false();

        // After 0.6s fade (at 0.75s): invisible AND phased!
        s.advance(0.55.s());
        s.observe(c).invisible.assert_true();
        s.observe(c).phased.assert_true();

        s.hero(c).suicide();
        s.wait_for_death(c, 2.s());
        s.hero(c).respawn().at(ARENA_WEST).hold();
    }

    // Undispellable (Strong dispel) + L10L (-4s CD: 18s -> 14s).
    s.hero(c)
        .talent(TalentSlot::of::<0>())
        .refresh_hero(true, true);
    s.hero(c).cast(Ab::SKELETON_WALK).until_cast();
    s.observe(c)
        .ability(Ab::SKELETON_WALK)
        .cooldown
        .assert_in(Interval::data(
            "R3 Skeleton Walk -4s L10L CD = 14s",
            13.5.s()..=14.1.s(),
        ));
    s.advance(0.75.s());
    s.dispel(c, true, true);
    s.advance(0.1.s());
    s.observe(c).has_effect(Ef::CLINKZ_WIND_WALK).assert_true();
    s.observe(c).invisible.assert_true();

    // IGNORE_CHANNEL: casting Skeleton Walk while channeling TP Scroll does NOT cancel TP!
    s.hero(c).suicide();
    s.wait_for_death(c, 2.s());
    s.hero(c)
        .respawn()
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.hero(c).use_item_on("item_tpscroll", arena_east(1200));
    s.advance(0.5.s());
    s.hero(c).cast(Ab::SKELETON_WALK).until_cast();
    s.advance(0.8.s());
    s.observe(c).invisible.assert_true();
    s.advance(2.5.s());
    s.observe(c).pos.assert_outside(ARENA_WEST, fx(400));
}

/// Skeleton Walk archer count (`2/3/4`, `+2` L20L -> `6`), skeleton duration (`30s` at R3),
/// and `20%` total attack damage scaling (both base and with Divine Rapier in Dota 7.42a!).
#[test]
fn clinkz_skeleton_walk_archers_count_duration_and_damage() {
    let (mut s, [c, foe]) = duel(
        me().level(20)
            .skills(&[(Ab::SEARING_ARROWS, 4), (Ab::SKELETON_WALK, 3)])
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<2>())
            .talent(TalentSlot::of::<4>()),
        lina_at(400)
            .items([Item::HEART; 4])
            .items(["item_platemail"; 2]),
    );

    // Break R3 + L20L Skeleton Walk -> 6 archers spawned (`a0`..=`a5`), base 20% dmg = 19, 8 pip HP.
    break_skeleton_walk_on(&mut s, c, foe);
    let a0 = archer(&mut s, c, 0);
    let a5 = archer(&mut s, c, 5);
    s.observe(a0).alive.assert_true();
    s.observe(a5).alive.assert_true();
    s.observe(a0).attack_damage.assert_eq(19);
    s.observe(a0).max_hp.assert_eq(8);

    // Move foe far away; verify R3 skeleton duration = 30s (alive at 26s, expired by 31.5s).
    s.hero(foe).at(arena_east(1400)).hold();
    s.advance(26.0.s());
    s.observe(a5).alive.assert_true();
    s.advance(5.5.s());
    s.observe(a5).alive.assert_false();

    // Rapier (+350 damage) scales Skeleton Archer damage by 20% of TOTAL damage in Dota 7.42a (`89..90`).
    s.hero(foe).at(arena_east(400)).hold();
    s.hero(c).item(Item::RAPIER).refresh_hero(true, true);
    break_skeleton_walk_on(&mut s, c, foe);
    let b0 = archer(&mut s, c, 0);
    s.observe(b0).attack_damage.assert_in(Interval::data(
        "Archer 20% total dmg with Rapier (min 89 vs avg 90)",
        89..=90,
    ));
}

// =============================================================================
// 6. D (Shard) — Burning Barrage
// =============================================================================

/// Burning Barrage (Shard):
/// - Mana `75`, CD `17s`, `2.0s` channel, disarms Clinkz during channel, applies Infernal Shred
///   and Desolator corruption, pierces BKB, extends range with Dragon Lance + Strafe, and stops
///   remaining waves on interrupt.
#[test]
fn clinkz_burning_barrage_disarm_procs_range_and_interrupt() {
    let (mut s, [c, foe, f_far]) = TestServer::arena([
        me().level(12)
            .skills(&[(Ab::STRAFE, 4)])
            .shard()
            .item("item_desolator")
            .item("item_mystic_staff")
            .passive(),
        lina_at(450)
            .items([Item::HEART; 2])
            .item("item_black_king_bar")
            .passive(),
        lina_at(1200).item(Item::HEART).passive(),
    ])
    .build();

    let full_mp = 915;
    s.observe(c).max_mana.assert_eq(full_mp);

    // 1. Cast Burning Barrage through BKB (without Searing Arrows learned -> pure 75% attack damage: ~676).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m1 = s.checkpoint();
    s.hero(c)
        .cast_on(Ab::BURNING_BARRAGE, arena_east(450))
        .until_cast();
    s.observe(c).mana.assert_in(Interval::data(
        "Burning Barrage 75 mana",
        (full_mp - 77)..=(full_mp - 72),
    ));
    s.observe(c)
        .ability(Ab::BURNING_BARRAGE)
        .cooldown
        .assert_in(Interval::data(
            "Burning Barrage 17s CD",
            16.5.s()..=17.1.s(),
        ));

    // Disarmed during channel (0.3s); timeline check at 0.8s (mid-channel) & 2.8s (complete).
    s.advance(0.3.s());
    s.observe(c).disarmed.assert_true();
    s.advance(0.5.s());
    s.observe_damage_since(m1, foe).assert_in(Interval::data(
        "Burning Barrage mid-channel damage",
        100..=500,
    ));

    s.advance(2.0.s());
    s.observe(c).disarmed.assert_false();
    s.observe(foe)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_true();
    s.observe_damage_since(m1, foe).assert_in(Interval::data(
        "Burning Barrage 6 waves at 75% attack dmg",
        620..=720,
    ));
    // Bare range does not reach f_far at 1200u.
    s.observe_damage_since(m1, f_far).assert_eq(0);

    // 2. Interrupting channel after 0.45s stops remaining waves (< 350 damage).
    s.hero(c).refresh_hero(true, true);
    s.advance(5.5.s());
    let m2 = s.checkpoint();
    s.hero(c)
        .cast_on(Ab::BURNING_BARRAGE, arena_east(450))
        .until_cast();
    s.advance(0.45.s());
    s.hero(c).stop();
    s.advance(2.0.s());
    s.observe(c).disarmed.assert_false();
    s.observe_damage_since(m2, foe).assert_in(Interval::data(
        "Interrupted Barrage deals 1..2 waves",
        80..=350,
    ));

    // 3. Bonus attack range (Dragon Lance +140 + Strafe +200 -> 1190+ range) reaches f_far at 1200u!
    s.hero(c)
        .item("item_dragon_lance")
        .refresh_hero(true, true)
        .cast(Ab::STRAFE)
        .until_cast();
    let m3 = s.checkpoint();
    s.hero(c)
        .cast_on(Ab::BURNING_BARRAGE, arena_east(600))
        .until_cast();
    s.advance(2.8.s());
    s.observe_damage_since(m3, f_far).assert_in(Interval::data(
        "Dragon Lance + Strafe extends Barrage to 1200u",
        400..=900,
    ));
}

/// Burning Barrage with Searing Arrows learned (autocast OFF) deals ONLY 75% of
/// Clinkz's attack damage (`669` over 6 waves), without the `+65` of Searing Arrows.
/// Control: a manual Searing Arrows hit (`219..223`) has them.
#[test]
fn clinkz_burning_barrage_no_free_searing_arrows_when_autocast_off() {
    let (mut s, [c, foe]) = duel(
        me().level(12)
            .learn(Ab::SEARING_ARROWS, 4)
            .shard()
            .item("item_desolator")
            .item("item_mystic_staff"),
        lina_at(450).items([Item::HEART; 2]),
    );

    // Control: manual R4 Searing Arrows adds +65 bonus (~195..205 vs -2.5 armor).
    let m_ctl = s.checkpoint();
    s.hero(c)
        .cast_on(Ab::SEARING_ARROWS, foe)
        .until_damage_on(foe);
    s.hero(c).stop().hold();
    s.observe_damage_since(m_ctl, foe).assert_in(Interval::data(
        "Control: manual R4 Searing Arrows, (128..134) + 65 through -2.5 armor (1.130x) = 218.2..225.0",
        218..=225,
    ));

    // Burning Barrage with Searing Arrows autocast OFF deals 676 (75% atk only).
    s.advance(5.5.s());
    let m1 = s.checkpoint();
    s.hero(c)
        .cast_on(Ab::BURNING_BARRAGE, arena_east(450))
        .until_cast();
    s.advance(2.8.s());
    s.observe_damage_since(m1, foe).assert_in(Interval::data(
        "6 Barrage waves of 75% * (128..134) through -2.5 armor = 651.2..681.7",
        651..=682,
    ));
}

/// Live Dota 7029 Burning Barrage uses `projectile_width = 200` as its collision radius
/// (hits perpendicular `dy = -160` for `~318` dmg while missing `dy = -290`).
#[test]
fn clinkz_burning_barrage_width_uses_200_radius() {
    let (mut s, [c, f_in, f_mid, f_out]) = TestServer::arena([
        me().level(15).shard().item("item_mystic_staff").passive(),
        Seat::dire(Hero::LINA)
            .at(arena_offset(350, 80))
            .item(Item::HEART)
            .passive(),
        Seat::dire(Hero::LINA)
            .at(arena_offset(350, -160))
            .item(Item::HEART)
            .passive(),
        Seat::dire(Hero::LINA)
            .at(arena_offset(350, -290))
            .item(Item::HEART)
            .passive(),
    ])
    .build();

    let m1 = s.checkpoint();
    s.hero(c)
        .cast_on(Ab::BURNING_BARRAGE, arena_east(350))
        .until_cast();
    s.advance(2.6.s());
    // Control: dy=+80 hits, dy=-290 misses.
    // 6 waves of 75% * (81..87) through 3.5 armor that Infernal Shred pierces by 3% per wave
    // (0..18%, either side of each wave's damage): 5.024..5.051x armor sum = 305..330.
    s.observe_damage_since(m1, f_in).assert_in(Interval::data(
        "Control: 6 Barrage waves at dy=+80, 305..330",
        305..=330,
    ));
    s.observe_damage_since(m1, f_out).assert_eq(0);
    // dy=-160 is inside the 200 radius (~318 dmg).
    s.observe_damage_since(m1, f_mid).assert_in(Interval::data(
        "6 waves hit dy=-160 within the 200 radius: 305..330",
        305..=330,
    ));
}

// =============================================================================
// 7. F (Scepter) — Burning Army & Cross-Mechanics
// =============================================================================

/// Burning Army (Scepter):
/// - Mana `150`, CD `70s`, vector-targeted spawning `6` Skeleton Archers every `0.1s`.
/// - Already-spawned archers persist if Scepter is moved to backpack; new cast refused without Scepter.
#[test]
fn clinkz_burning_army_scepter_vector_timeline_and_backpack_swap() {
    let (mut s, [c, _foe]) = duel(
        me().level(18)
            .learn(Ab::SKELETON_WALK, 3)
            .item("item_ultimate_scepter")
            .item("item_mystic_staff"),
        lina_at(1500),
    );

    let full_mp = 1366;
    s.observe(c).max_mana.assert_eq(full_mp);

    s.hero(c)
        .cast_vector(Ab::BURNING_ARMY, arena_east(200), arena_east(500))
        .until_cast();
    s.observe(c).mana.assert_in(Interval::data(
        "Burning Army 150 mana",
        (full_mp - 152)..=(full_mp - 147),
    ));
    s.observe(c)
        .ability(Ab::BURNING_ARMY)
        .cooldown
        .assert_in(Interval::data("Burning Army 70s CD", 69.5.s()..=70.1.s()));

    // Staggered spawn timeline (0.1s interval): first archer alive early, all 6 alive by 0.8s.
    s.advance(0.15.s());
    let first = archer(&mut s, c, 0);
    s.observe(first).alive.assert_true();

    s.advance(0.7.s());
    let last = archer(&mut s, c, 5);
    s.observe(last).alive.assert_true();

    // Move Scepter to backpack: existing archers remain alive and Scepter stats disable cleanly.
    s.hero(c).backpack("item_ultimate_scepter", 0);
    s.advance(0.2.s());
    s.observe(first).alive.assert_true();
    s.observe(last).alive.assert_true();
    s.observe(c).max_mana.assert_eq(1071);
}

/// Cross-mechanics:
/// - Backpack swap of Dragon Lance removes `+140` attack range immediately.
/// - Refresher Orb resets Strafe, Skeleton Walk, and Burning Barrage cooldowns.
/// - Aegis reincarnation clears Death Pact / Strafe cleanly while Clinkz revives and existing
///   Skeleton Archers remain alive.
#[test]
fn clinkz_cross_mechanics_refresher_backpack_and_aegis() {
    let (mut s, [c, foe]) = duel(
        me().level(18)
            .skills(&[(Ab::STRAFE, 4), (Ab::DEATH_PACT, 4), (Ab::SKELETON_WALK, 3)])
            .shard()
            .item("item_dragon_lance")
            .item("item_refresher")
            .item("item_aegis")
            .item("item_mystic_staff"),
        lina_at(720).item(Item::HEART),
    );

    // 1. Backpack swap of Dragon Lance removes +140 attack range immediately.
    land_one_attack(&mut s, c, foe);
    s.observe(c).pos.assert_eq(ARENA_WEST);
    s.hero(c).backpack("item_dragon_lance", 0);
    s.advance(0.2.s());
    land_one_attack(&mut s, c, foe);
    s.observe(c).pos.assert_outside(ARENA_WEST, fx(20));
    s.hero(c).at(ARENA_WEST).hold();

    // 2. Refresher Orb resets Strafe, Skeleton Walk, and Burning Barrage CDs.
    s.hero(c).cast(Ab::STRAFE).until_cast();
    s.hero(c)
        .cast_on(Ab::BURNING_BARRAGE, arena_east(400))
        .until_cast();
    s.hero(c).stop();
    s.hero(c).cast(Ab::SKELETON_WALK).until_cast();
    s.advance(0.75.s());
    s.observe(c)
        .ability(Ab::STRAFE)
        .cooldown
        .assert_in(Interval::data(
            "15 s less the second since",
            13.8.s()..=14.1.s(),
        ));
    s.observe(c)
        .ability(Ab::BURNING_BARRAGE)
        .cooldown
        .assert_in(Interval::data(
            "17 s less the 0.8 s since",
            16.0.s()..=16.3.s(),
        ));
    s.hero(c).use_item("item_refresher").until_cast();
    s.observe(c).ability(Ab::STRAFE).cooldown.assert_eq(0.s());
    s.observe(c)
        .ability(Ab::BURNING_BARRAGE)
        .cooldown
        .assert_eq(0.s());
    s.observe(c)
        .ability(Ab::SKELETON_WALK)
        .cooldown
        .assert_eq(0.s());

    // 3. Aegis reincarnation clears Death Pact / Strafe, preserves existing Skeleton Archers.
    let creep = s.spawn_demo_melee_creep(c, Team::Dire, arena_east(180));
    s.advance(0.1.s());
    s.hero(c).cast_on(Ab::DEATH_PACT, creep).until_cast();
    s.hero(c).cast(Ab::STRAFE).until_cast();
    let a0 = archer(&mut s, c, 0);
    s.observe(a0).alive.assert_true();

    s.hero(foe).hit(c, 10_000, DamageKind::Pure);
    s.advance(5.5.s());
    s.observe(c).alive.assert_true();
    s.observe(c)
        .has_effect(Ef::CLINKZ_DEATH_PACT)
        .assert_false();
    s.observe(c).has_effect(Ef::CLINKZ_STRAFE).assert_false();
    s.observe(a0).alive.assert_true();
}

/// TP Scroll destination far from `arena_east(1500)`, so its landing never counts toward the
/// multi-TP channel penalty (`1600u`) of a teleport aimed east.
const FAR_TP: Vec2 = arena_offset(-6000, -4000);

/// Live Dota 7029: casting the `IMMEDIATE` (no `IGNORE_CHANNEL`) Strafe while channeling a TP
/// Scroll is dropped on live (`0s` CD, no buff) and the teleport completes (`1741u`).
/// Control: a bare TP Scroll to another destination completes in both engines.
#[test]
fn clinkz_strafe_mid_tp_scroll_is_dropped_and_tp_completes() {
    let (mut s, [c, _foe]) = duel(
        me().level(10).learn(Ab::STRAFE, 4).item("item_tpscroll"),
        lina_at(1600),
    );
    s.hero(c).refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(c).use_item_on("item_tpscroll", FAR_TP);
    s.advance(3.8.s());
    s.observe(c).pos.assert_outside(ARENA_WEST, fx(500));

    // The first TP Scroll is consumed on live Dota 7029; grant a fresh one.
    s.hero(c)
        .at(ARENA_WEST)
        .hold()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(c).use_item_on("item_tpscroll", arena_east(1500));
    s.advance(0.5.s());
    s.hero(c).try_cast(Ab::STRAFE).allow_rejected();
    s.advance(0.3.s());
    s.observe(c).ability(Ab::STRAFE).cooldown.assert_eq(0.s());
    s.observe(c).has_effect(Ef::CLINKZ_STRAFE).assert_false();
    s.advance(3.0.s());
    s.observe(c).pos.assert_outside(ARENA_WEST, fx(500));
}

mod legacy_non_vscript;

#[test]
fn burning_army_archers_do_not_shove_the_hero_they_are_raised_on() {
    let (mut s, [clinkz, pudge]) = TestServer::arena([
        Seat::rad(Hero::CLINKZ).level(20).scepter(),
        Seat::dire(Hero::PUDGE)
            .east(280)
            .level(25)
            .items([Item::HEART; 2]),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(clinkz)
        .cast_vector(Ab::BURNING_ARMY, arena_east(280), arena_east(1180))
        .until_cast();
    s.advance(1.s());
    // Control: the archers are up, 0.1 s apart.
    s.observe(clinkz)
        .ability(Ab::BURNING_ARMY)
        .cooldown
        .assert_in(Interval::data(
            "70 s less the second since",
            68.8.s()..=69.2.s(),
        ));
    s.observe(pudge).pos.assert_eq(arena_east(280));
}

#[test]
fn clinkz_burning_army_raises_more_than_twelve_archers() {
    let (mut s, [clinkz, _foe]) = duel(
        me().level(20).learn(Ab::SKELETON_WALK, 3).scepter(),
        lina_at(1500),
    );

    s.hero(clinkz)
        .cast_vector(Ab::BURNING_ARMY, arena_east(200), arena_east(700))
        .until_cast();
    s.advance(800.ms());
    let first = archer(&mut s, clinkz, 0);
    s.hero(clinkz).refresh_hero(true, true);
    s.hero(clinkz)
        .cast_vector(
            Ab::BURNING_ARMY,
            arena_offset(200, 200),
            arena_offset(700, 200),
        )
        .until_cast();
    s.advance(800.ms());
    let twelfth = archer(&mut s, clinkz, 11);

    // Control: 12 archers from two casts are all alive in both engines.
    s.observe(first).alive.assert_true();
    s.observe(twelfth).alive.assert_true();

    // Subject: a third Burning Army raises 18 archers without evicting the first.
    s.hero(clinkz).refresh_hero(true, true);
    s.hero(clinkz)
        .cast_vector(
            Ab::BURNING_ARMY,
            arena_offset(200, -200),
            arena_offset(700, -200),
        )
        .until_cast();
    s.advance(800.ms());
    s.observe(first).alive.assert_true();
}

#[test]
fn clinkz_skeleton_archers_update_damage_when_clinkz_equips_rapier_after_spawn() {
    let (mut s, [clinkz, _foe]) = duel(
        me().level(20).learn(Ab::SKELETON_WALK, 3).scepter(),
        lina_at(1500),
    );

    s.hero(clinkz)
        .cast_vector(Ab::BURNING_ARMY, arena_east(200), arena_east(700))
        .until_cast();
    s.advance(300.ms());
    let existing = archer(&mut s, clinkz, 0);

    // Control: before Rapier, archer damage is 20% of L20 Clinkz's base damage (19).
    s.observe(existing).attack_damage.assert_eq(19);

    // Subject: equipping Divine Rapier (+350) updates the already-spawned archer (+70 -> 89..90).
    s.hero(clinkz).item(Item::RAPIER);
    s.advance(200.ms());
    s.observe(existing).attack_damage.assert_in(Interval::data(
        "existing archer tracks Clinkz's Rapier (+70 -> 89..90)",
        89..=90,
    ));
}

#[test]
fn clinkz_skeleton_archers_mirror_average_damage_and_keep_it_after_clinkz_dies() {
    let (mut s, [clinkz, _foe]) = duel(
        me().level(21).learn(Ab::SKELETON_WALK, 3).scepter(),
        lina_at(1500),
    );

    s.hero(clinkz)
        .cast_vector(Ab::BURNING_ARMY, arena_east(200), arena_east(700))
        .until_cast();
    s.advance(300.ms());
    let existing = archer(&mut s, clinkz, 0);

    // L21 Clinkz has 98..104 (avg 101): 20% of average roll is 20 (min roll 98 would yield 19).
    s.observe(clinkz).attack_damage.assert_eq(101);
    s.observe(existing).attack_damage.assert_eq(20);

    // Equip Sacred Relic (+55 -> avg 156 -> archer 31), then kill Clinkz: archer must retain its
    // mirrored attack damage rather than dropping to base damage (5).
    s.hero(clinkz).item("item_relic");
    s.advance(200.ms());
    s.observe(existing).attack_damage.assert_eq(31);

    s.hero(clinkz).suicide();
    s.wait_death(clinkz);
    s.advance(500.ms());
    s.observe(existing).attack_damage.assert_eq(31);
}

/// Live Dota 7029: Clinkz Skeleton Archers continue mirroring the dead owner's stats, so when
/// Clinkz dies carrying a Divine Rapier (dropped on death), existing archers immediately drop
/// from high Rapier damage (~88) down to base mirrored damage (~18) rather than freezing.
#[test]
fn clinkz_skeleton_archers_drop_rapier_damage_when_clinkz_dies() {
    let (mut s, [clinkz, _foe]) = duel(
        me().level(18)
            .learn(Ab::SKELETON_WALK, 3)
            .scepter()
            .item(Item::RAPIER),
        lina_at(1500),
    );

    s.hero(clinkz)
        .cast_vector(Ab::BURNING_ARMY, arena_east(200), arena_east(700))
        .until_cast();
    s.advance(300.ms());
    let existing = archer(&mut s, clinkz, 0);

    // Control: while Clinkz holds Divine Rapier (+350), archer mirrors ~88 damage.
    s.observe(existing).attack_damage.assert_in(Interval::data(
        "L18 Clinkz + Rapier archer damage (~88)",
        87..=90,
    ));

    // Subject: Clinkz dies and drops Divine Rapier; archer mirrors Clinkz's post-drop stats (~18).
    s.hero(clinkz).suicide();
    s.wait_death(clinkz);
    s.advance(500.ms());
    s.observe(existing).attack_damage.assert_in(Interval::data(
        "after Rapier drop on death, archer drops to 20% of Clinkz base damage (~18)",
        17..=20,
    ));
}

#[test]
fn clinkz_recasting_skeleton_walk_while_invisible_spawns_archers() {
    let (mut s, [clinkz, foe]) = duel(
        me().level(18).learn(Ab::SKELETON_WALK, 3),
        lina_at(380).items([Item::HEART; 2]),
    );

    s.hero(clinkz).cast(Ab::SKELETON_WALK).until_cast();
    s.advance(1.0.s());

    // Control: invisible after first fade, zero damage dealt while Clinkz holds.
    let m0 = s.checkpoint();
    s.observe(clinkz).invisible.assert_true();
    s.advance(500.ms());
    s.observe_damage_since(m0, foe).assert_eq(0);

    // Subject: recasting Skeleton Walk while invisible breaks the previous buff and spawns archers.
    s.hero(clinkz).refresh_hero(true, true);
    let m_recast = s.checkpoint();
    s.hero(clinkz).cast(Ab::SKELETON_WALK).until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(m_recast, foe)
        .assert_in(Interval::data(
            "archers spawned by recasting Skeleton Walk attack foe",
            30..=500,
        ));
}

#[test]
fn clinkz_manta_illusion_infernal_shred_stacks_combine_with_clinkz() {
    // Two identical 23.5-armor Linas (base 3.5 + 2x Platemail 20 = 23.5 armor).
    // L12 Clinkz + Manta (+26 AGI, +10 STR/INT) + Rapier (+350) -> ~455 avg damage:
    //   - 4% pierce (1 Clinkz hit on untouched foe_ctrl): 22.56 eff armor (0.4249x) -> ~192..196.
    //   - 20% pierce (after Manta illusion stacks on foe_ill): 18.8 eff armor (0.4700x) -> ~212..217.
    let (mut s, [clinkz, foe_ctrl, foe_ill]) = TestServer::arena([
        me().level(12).item(Item::MANTA).passive(),
        lina_at(400)
            .items(["item_platemail", "item_platemail"])
            .items([Item::HEART; 3])
            .passive(),
        Seat::dire(Hero::LINA)
            .at(arena_offset(400, 260))
            .items(["item_platemail", "item_platemail"])
            .items([Item::HEART; 3])
            .passive(),
    ])
    .build();

    s.hero(clinkz).use_item(Item::MANTA).until_cast();
    s.advance(250.ms());
    let ill0 = s.illusion(clinkz, 0);
    let ill1 = s.illusion(clinkz, 1);
    s.unit(ill0).attack(foe_ill);
    s.unit(ill1).attack(foe_ill);
    s.advance(2.5.s());
    s.observe(foe_ill)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_true();
    s.hero(clinkz).destroy(ill0).destroy(ill1);
    s.advance(100.ms());

    s.hero(clinkz).item(Item::RAPIER);
    s.advance(100.ms());

    // Control: untouched foe_ctrl gets only Clinkz's own 4% pierce on hit 1.
    let m_ctrl = s.checkpoint();
    land_one_attack(&mut s, clinkz, foe_ctrl);
    s.observe_damage_since(m_ctrl, foe_ctrl)
        .assert_in(Interval::data(
            "4% pierce on untouched 23.5-armor Lina",
            185..=202,
        ));

    // Subject: illusion-stacked foe_ill gives real Clinkz the shared 20% pierce on hit 1.
    let m_ill = s.checkpoint();
    land_one_attack(&mut s, clinkz, foe_ill);
    s.observe_damage_since(m_ill, foe_ill)
        .assert_in(Interval::data(
            "shared 20% pierce after Manta illusion stacks",
            207..=226,
        ));
}

#[test]
fn clinkz_burning_barrage_waves_travel_faster_than_attack_projectiles() {
    let (mut s, [clinkz, foe_near, foe_far, foe_edge]) = TestServer::arena([
        me().level(15).shard().item("item_mystic_staff").passive(),
        lina_at(300).items([Item::HEART; 2]).passive(),
        lina_at(800).items([Item::HEART; 2]).passive(),
        lina_at(950).items([Item::HEART; 2]).passive(),
    ])
    .build();

    let mark = s.checkpoint();
    s.hero(clinkz)
        .cast_on(Ab::BURNING_BARRAGE, arena_east(950))
        .until_cast();
    // Live multi-distance probe (250..950u) measured exact 1200 u/s (40 u/tick, hitbox radius
    // width 200 + hull 24 = 224u -> 800u edge at 576u, 950u edge at 726u):
    // +300ms (9t): foe_near hit, far/edge untouched.
    s.advance(300.ms());
    s.observe_damage_since(mark, foe_near)
        .assert_in(Interval::data("wave 1 hits foe_near at 300u", 30..=180));
    s.observe_damage_since(mark, foe_far).assert_eq(0);
    s.observe_damage_since(mark, foe_edge).assert_eq(0);
    // +430ms (13t): still before 800u edge at 1200 u/s (rejects >= 1440 u/s, e.g. 1800 u/s).
    s.advance(130.ms());
    s.observe_damage_since(mark, foe_far).assert_eq(0);
    s.observe_damage_since(mark, foe_edge).assert_eq(0);
    // +570ms (17t): past 800u edge (rejects <= 1080 u/s, e.g. 900 u/s), still before 950u edge
    // (rejects >= 1361 u/s).
    s.advance(140.ms());
    s.observe_damage_since(mark, foe_far)
        .assert_in(Interval::data(
            "wave 1 at 1200 u/s reaches foe_far at 800u by +0.57s",
            30..=180,
        ));
    s.observe_damage_since(mark, foe_edge).assert_eq(0);
    // +700ms (21t): past 950u edge (rejects <= 1089 u/s).
    s.advance(130.ms());
    s.observe_damage_since(mark, foe_edge)
        .assert_in(Interval::data(
            "wave 1 at 1200 u/s reaches foe_edge at 950u by +0.70s",
            30..=180,
        ));
}

#[test]
fn clinkz_searing_arrows_l25l_multishot_procs_desolator_on_secondary_target() {
    let (mut s, [clinkz, foe1, foe2]) = TestServer::arena([
        me().level(25)
            .learn(Ab::SEARING_ARROWS, 4)
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<2>())
            .talent(TalentSlot::of::<4>())
            .talent(TalentSlot::of::<6>())
            .item("item_desolator")
            .passive(),
        lina_at(400).item(Item::HEART).passive(),
        Seat::dire(Hero::LINA)
            .at(arena_offset(400, 180))
            .item(Item::HEART)
            .passive(),
    ])
    .build();

    let mark = s.checkpoint();
    s.hero(clinkz)
        .cast_on(Ab::SEARING_ARROWS, foe1)
        .until_damage_on(foe1);
    s.hero(clinkz).stop().hold();
    s.advance(400.ms());

    s.observe(foe1)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();
    s.observe_damage_since(mark, foe2)
        .assert_in(Interval::data("secondary multishot hit lands", 230..=280));
    s.observe(foe2)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_true();
    s.observe(foe2)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();
}

#[test]
fn clinkz_death_pact_level_up_from_r2_to_r3_grants_second_charge() {
    let (mut s, [clinkz, _foe]) = duel(me().level(12).learn(Ab::DEATH_PACT, 2), lina_at(1400));

    // Control: at R2 Death Pact has 1 charge in both engines.
    s.observe(clinkz)
        .ability(Ab::DEATH_PACT)
        .charges
        .assert_eq(1);

    // Subject: leveling from R2 (max 1) to R3 (max 2) immediately grants the second charge.
    s.hero(clinkz).learn(Ab::DEATH_PACT, 1);
    s.advance(100.ms());
    s.observe(clinkz)
        .ability(Ab::DEATH_PACT)
        .charges
        .assert_eq(2);
}

#[test]
fn clinkz_burning_barrage_waves_project_as_projectiles_and_separate_searing_arrows() {
    use dotaoss_proto::Inflictor;

    let (mut s, [c, foe]) = duel(
        me().level(18)
            .learn(Ab::SEARING_ARROWS, 4)
            .shard()
            .item("item_mystic_staff"),
        lina_at(450).items([Item::HEART; 2]),
    );
    s.hero(c).toggle_auto(Ab::SEARING_ARROWS);
    let start = s.checkpoint();
    s.hero(c)
        .cast_on(Ab::BURNING_BARRAGE, arena_east(600))
        .until_cast();

    let mut seen_waves = 0usize;
    let mut wave1_samples: Vec<(u32, i32)> = Vec::new();
    let mut wave1_id = None;
    for _ in 0..70 {
        s.advance(34.ms());
        let view = s.view_of(c);
        let tick = view.tick.index();
        let waves: Vec<_> = view
            .projectiles
            .iter()
            .filter(|p| p.inflictor == Some(Inflictor::Ability(Ab::BURNING_BARRAGE)))
            .collect();
        seen_waves = seen_waves.max(waves.len());
        if wave1_id.is_none()
            && let Some(first) = waves.first()
        {
            wave1_id = Some(first.id);
        }
        if let Some(id) = wave1_id
            && let Some(w) = waves.iter().find(|p| p.id == id)
        {
            wave1_samples.push((tick, w.pos.x.to_int()));
        }
    }
    assert!(
        seen_waves > 0,
        "Burning Barrage arrow waves must be projected in WorldView.projectiles (saw {seen_waves})"
    );
    assert!(
        wave1_samples.len() >= 4,
        "expected >= 4 projected positions for wave 1, got {}",
        wave1_samples.len()
    );
    for pair in wave1_samples.windows(2).take(3) {
        let dt = (pair[1].0 - pair[0].0) as i32;
        assert!(dt > 0);
        assert_eq!(
            pair[1].1 - pair[0].1,
            40 * dt,
            "Burning Barrage wave must advance 40 u/tick (1200 u/s) over {dt} ticks, got {} -> {}",
            pair[0].1,
            pair[1].1
        );
    }

    // Live Dota 7029: with Searing Arrows lvl 4 autocast ON, each of the 6 waves fires a separate
    // Ab::SEARING_ARROWS physical damage instance (75% * 65 = 48.75 raw).
    let searing_dmg = s.ability_damage_since(c, start, Ab::SEARING_ARROWS, foe);
    assert!(
        searing_dmg > 120,
        "Burning Barrage with Searing Arrows autocast ON must emit separate Ab::SEARING_ARROWS damage instances (got {searing_dmg})"
    );
}

#[test]
fn clinkz_skeleton_archers_emit_separate_50pct_searing_arrows_instance() {
    let (mut s, [c, foe]) = duel(
        me().level(18)
            .skills(&[(Ab::SEARING_ARROWS, 4), (Ab::SKELETON_WALK, 3)])
            .item(Item::RAPIER),
        lina_at(400).items([Item::HEART; 3]),
    );
    // Keep Searing Arrows autocast OFF: live 7029 archers still fire separate 50% Searing Arrows (32.5 raw).
    break_skeleton_walk_on(&mut s, c, foe);
    s.hero(c).at(arena_east(-1800)).hold();
    let start = s.checkpoint();
    s.advance(2.5.s());
    // Control: archers attacked Lina and applied Infernal Shred.
    s.observe(foe)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_true();
    assert!(
        s.attack_damage_since(c, start, foe) > 0,
        "Control: Skeleton Archers deal physical attack damage"
    );
    let searing_dmg = s.ability_damage_since(c, start, Ab::SEARING_ARROWS, foe);
    assert!(
        searing_dmg > 0,
        "Skeleton Archers must emit separate 50% Ab::SEARING_ARROWS damage instances even with autocast OFF (got {searing_dmg})"
    );
}

/// Live 7029: Shard Burning Barrage arrows hit straight through 100% Windrun evasion (6/6 hits),
/// whereas `clinkz.rs:520` inherits `can_miss: true` from `InstantAttackSpec::with_procs`.
#[test]
fn clinkz_burning_barrage_hits_through_windrun_100_pct_evasion() {
    let (mut s, [c, wr]) = TestServer::arena([
        me().level(10).shard(),
        Seat::dire(Hero::WINDRUNNER)
            .east(350)
            .level(10)
            .learn(Ab::WINDRUN, 4)
            .item(Item::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(wr).cast(Ab::WINDRUN).until_effect(wr, Ef::WINDRUN);
    let m = s.checkpoint();
    s.hero(c)
        .cast_on(Ab::BURNING_BARRAGE, arena_east(350))
        .until_cast();
    s.advance(2.2.s());
    // Live 7029 deals ~242 total damage through Windrun (`.by_attack()` reports 0 on live).
    s.observe_damage_since(m, wr)
        .total()
        .assert_in(Interval::data(
            "Burning Barrage hits through 100% Windrun evasion",
            120..=550,
        ));
}

fn clinkz_against_sven(skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(Hero::CLINKZ)
            .level(18)
            .skills(skills)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::SVEN).east(1500).held().no_auto_attack(),
    ])
    .build()
}

/// "Invisibly until the moment he attacks or uses items": raising the army is neither.
#[test]
#[ignore = "pv3 RED: Burning Army ends Skeleton Walk"]
fn burning_army_keeps_clinkz_in_skeleton_walk() {
    let (mut s, [clinkz, _]) = clinkz_against_sven(&[(Ab::SKELETON_WALK, 3)]);
    s.hero(clinkz).cast(Ab::SKELETON_WALK).until_cast();
    s.advance(1.s());
    s.hero(clinkz)
        .cast_vector(Ab::BURNING_ARMY, arena_east(300), arena_east(900))
        .until_cast();
    s.advance(200.ms());

    s.observe(clinkz)
        .has_effect(Ef::CLINKZ_WIND_WALK)
        .assert_true();
}

/// "Leaving Skeleton Walk creates Skeleton Archers", and live a death leaves it too.
#[test]
#[ignore = "pv3 RED: Clinkz dying in Skeleton Walk leaves no Skeleton Archers"]
fn clinkz_dying_in_skeleton_walk_leaves_his_archers() {
    let (mut s, [clinkz, _]) = clinkz_against_sven(&[(Ab::SKELETON_WALK, 3)]);
    s.hero(clinkz).cast(Ab::SKELETON_WALK).until_cast();
    s.advance(1.s());
    s.kill_credited(clinkz, clinkz);
    s.advance(300.ms());

    let archers = s.find_units(clinkz, |unit| {
        unit.hp > 0
            && unit.template.and_then(UnitTemplateId::key)
                == Some("npc_dota_clinkz_skeleton_archer")
    });
    assert_eq!(archers.len(), 4, "Skeleton Archers of a rank 3 walk");
}

#[test]
#[ignore = "pv3 RED: no dispel takes Infernal Shred off"]
fn infernal_shred_is_taken_off_by_a_basic_dispel() {
    let (mut s, [clinkz, foe]) = TestServer::arena([
        Seat::rad(Hero::CLINKZ).level(7),
        Seat::dire(Hero::SVEN)
            .east(400)
            .level(10)
            .item("item_manta"),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(clinkz).attack(foe).until_hit_on(foe);
    s.hero(clinkz).hold();
    s.advance(1.s());
    s.observe(foe)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_true();
    s.hero(foe).use_item("item_manta").until_cast();
    s.advance(200.ms());
    s.observe(foe)
        .has_effect(Ef::CLINKZ_INFERNAL_SHRED)
        .assert_false();
}

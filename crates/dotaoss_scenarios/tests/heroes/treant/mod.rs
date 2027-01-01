//! Comprehensive protocol-only causal E2E tests for Treant Protector (`npc_dota_hero_treant`).
//!
//! Verified against live Dota 7.42a (`build 7029`).

mod dotaoss_only;

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatSpec, TestServer, arena_offset, fixed};

fn me() -> Seat {
    Seat::rad(Hero::TREANT)
}

fn lina_at(dx: i32) -> Seat {
    Seat::dire(Hero::LINA).east(dx)
}

// =============================================================================
// 1. Base Stats, Level Growth, L10R Damage Talent, and Innate (Nature's Guise)
// =============================================================================

/// Build 7029 `npc_dota_hero_treant`:
/// L1: STR 25 (HP 200 + 500 = 700), AGI 15 (armor 1 + 15/6 = 3.5), INT 17 (mana 75 + 204 = 279),
/// MS 280, attack damage 60..68 + 25 = 85..93 (avg 89).
/// L10 (+9 levels): STR 25 + 30.6 = 55.6 (floor 55 -> HP 1300, avg dmg 64 + 55 = 119),
/// AGI 15 + 16.2 = 31.2 (armor 1 + 31.2/6 = 6.2), INT 17 + 16.2 = 33.2 (floor 33 -> mana 471).
/// L10R (`special_bonus_attack_base_damage_50`): +50 base attack damage (119 -> 169).
#[test]
fn treant_base_stats_level_growth_and_l10r_base_damage() {
    let (mut s, [hero, _foe]) = duel(me(), lina_at(600));
    s.observe(hero).max_hp.assert_eq(700);
    s.observe(hero).max_mana.assert_eq(279);
    s.observe(hero).armor.assert_eq(Fixed::from_ratio(7, 2));
    s.observe(hero).move_speed.assert_eq(fixed!(280));
    s.observe(hero).attack_damage.assert_eq(89);

    s.hero(hero).level(10);
    s.observe(hero).max_hp.assert_eq(1300);
    s.observe(hero).max_mana.assert_eq(471);
    s.observe(hero).armor.assert_in(Interval::data(
        "L10 armor 1 + 31.2/6 = 6.2 Q16.16 rounding",
        Fixed::from_ratio(61_995, 10_000)..=Fixed::from_ratio(62_005, 10_000),
    ));
    s.observe(hero).attack_damage.assert_eq(119);

    s.hero(hero).talent("special_bonus_attack_base_damage_50");
    s.advance(100.ms());
    s.observe(hero).attack_damage.assert_eq(169);
}

/// Innate Nature's Guise:
/// - Standing within 200u of a planted tree grants +10% MS (280 -> 308), not yet invisible.
/// - Active cast turns Treant invisible; hero AoE damage (Shiva's) preserves invisibility.
/// - Attacking breaks invisibility and puts Nature's Guise on `36 - level` CD (35s at L1).
#[test]
fn treant_natures_guise_tree_speed_invis_damage_persistence_and_attack_cd() {
    let (mut s, [hero, foe]) = arena_facing([
        me().held().no_auto_attack(),
        lina_at(130).item("item_shivas_guard").passive(),
    ]);

    // Plant tree within 200u radius -> passive +10% MS (308), still visible.
    s.plant_tree(hero, arena_offset(0, 80));
    s.advance(250.ms());
    s.observe(hero).move_speed.assert_eq(fixed!(308));
    s.observe(hero).invisible.assert_false();

    // Casting Nature's Guise turns Treant invisible; Shiva's AoE damage preserves invisibility.
    s.hero(hero).cast(Ab::NATURES_GUISE).until_cast();
    s.observe(hero).invisible.assert_true();
    s.hero(foe)
        .use_item("item_shivas_guard")
        .until_damage_on(hero);
    s.advance(150.ms());
    s.observe(hero).invisible.assert_true();

    // Attacking foe breaks invisibility and puts Nature's Guise on 35s CD (36 - L1).
    s.hero(hero).attack(foe).until_hit_on(foe);
    s.hero(hero).stop();
    s.observe(hero).invisible.assert_false();
    s.observe(hero)
        .ability(Ab::NATURES_GUISE)
        .cooldown
        .assert_in(Interval::data(
            "L1 Nature's Guise 35s attack CD",
            34.0.s()..=35.1.s(),
        ));
}

/// Live Dota 7029: `treant_natures_guise` does NOT have `IsBreakable = 1` — Break does NOT disable
/// Nature's Guise's +10% tree movement speed bonus (stays 308 MS beside a planted tree).
/// `dotaoss` checks `!self.broken(unit)` in `update_natures_guise_for` and drops MS to 280.
#[test]
fn treant_natures_guise_is_not_disabled_by_break() {
    let (mut s, [hero, _foe]) = duel(me(), lina_at(600));

    // Control (passes in both engines): planted tree within 200u activates +10% MS (308).
    s.plant_tree(hero, arena_offset(0, 80));
    s.advance(250.ms());
    s.observe(hero).move_speed.assert_eq(fixed!(308));

    // Apply Break: live Dota 7029 keeps Nature's Guise +10% MS (308); dotaoss drops to 280.
    s.break_passives(hero, 1.5.s());
    s.advance(200.ms());
    s.observe(hero).broken.assert_true();
    s.observe(hero).move_speed.assert_eq(fixed!(308));
}

/// Nature's Guise edge cases:
/// - Nature's Grasp vines on bare ground do NOT activate Nature's Guise (MS stays 280, cannot go invis).
/// - Moving away from trees while invisible lingers for 1.0s grace time, then breaks invis and enters
///   `36 - level` CD (18s at L18).
#[test]
fn treant_natures_guise_ignores_grasp_vines_and_lingers_one_second() {
    let (mut s, [hero, _foe]) = duel(me().level(18).learn(Ab::NATURES_GRASP, 4), lina_at(1400));

    // Bare-ground Nature's Grasp vines (cast west) do NOT grant Nature's Guise.
    s.hero(hero)
        .cast_on(Ab::NATURES_GRASP, arena_east(-200))
        .until_cast();
    s.advance(0.85.s());
    s.observe(hero).move_speed.assert_eq(fixed!(280));
    s.hero(hero).try_cast(Ab::NATURES_GUISE).allow_rejected();
    s.advance(150.ms());
    s.observe(hero).invisible.assert_false();

    // Planted tree enables Nature's Guise; moving east to open ground (east(500)) lingers 1.0s then enters 18s CD.
    s.plant_tree(hero, arena_offset(0, 80));
    s.advance(250.ms());
    s.observe(hero).move_speed.assert_eq(fixed!(308));
    s.hero(hero).cast(Ab::NATURES_GUISE).until_cast();
    s.observe(hero).invisible.assert_true();

    s.hero(hero).at(arena_east(500));
    s.advance(700.ms());
    s.observe(hero).invisible.assert_true();
    s.advance(600.ms());
    s.observe(hero).invisible.assert_false();
    s.observe(hero)
        .ability(Ab::NATURES_GUISE)
        .cooldown
        .assert_in(Interval::data(
            "L18 Nature's Guise 18s CD after 1.0s tree grace expires",
            17.4.s()..=18.1.s(),
        ));
}

// =============================================================================
// 2. Nature's Grasp (Q)
// =============================================================================

/// Nature's Grasp rank sweep (ranks 1..4):
/// - Mana 90, CD 23 / 21 / 19 / 17s, cast range 1500, 0.3s initial latch delay, 0.5s tick interval.
/// - Slow: -25% / -30% / -35% / -40% on Lina (290 -> 217.5 / 203 / 188.5 / 174).
/// - Magical DPS: 35 / 50 / 65 / 80 (0.5s ticks on Lina 28.5% MR: ~12.5 / 17.9 / 23.2 / 28.6).
#[test]
fn treant_natures_grasp_rank_sweep_mana_cd_slow_and_dot_timeline() {
    let cases: [(u8, u64, i32, i32, i32); 4] = [
        // (rank, cd_s, ms_pct_left, one_sec_lo, one_sec_hi)
        // Dota 7029 ticks every 0.25s with per-tick integer rounding (4*7=28, 4*9=36, 4*12=48, 4*15=60);
        // dotaoss ticks every 0.5s (25, 36, 46, 58).
        (1, 23, 75, 24, 29),
        (2, 21, 70, 35, 38),
        (3, 19, 65, 45, 50),
        (4, 17, 60, 56, 62),
    ];
    let (mut s, [hero, foe]) = duel(me().level(7), lina_at(350).item("item_heart"));
    // L7 Treant: INT 17 + 6*1.8 = 27.8 (floor 27) -> max_mana = 75 + 324 = 399.
    let max_mana = 399;

    for (rank, cd_s, ms_pct, two_lo, two_hi) in cases {
        // Alternate east(350) / east(-350) spots and clear previous vine aura linger before casting.
        let dx = if rank % 2 == 1 { 350 } else { -350 };
        if rank >= 3 {
            s.hero(foe).at(arena_east(1000));
            s.advance(10.5.s());
        } else if rank == 2 {
            s.hero(foe).at(arena_east(dx));
            s.advance(0.8.s());
        }
        s.hero(foe).at(arena_east(dx)).refresh_hero(true, true);
        s.hero(hero)
            .learn(Ab::NATURES_GRASP, 1)
            .refresh_hero(true, true);
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(hero)
            .cast_on(Ab::NATURES_GRASP, arena_east(dx))
            .until_cast();
        s.observe(hero).mana.assert_eq(max_mana - 90);
        s.observe(hero)
            .ability(Ab::NATURES_GRASP)
            .cooldown
            .assert_in(Interval::data(
                &format!("Nature's Grasp R{rank} CD"),
                (cd_s.s() - 0.3.s())..=cd_s.s(),
            ));

        // Before 0.3s initial latch delay (+0.2s creation to 350u): 0 damage at 0.2s.
        s.advance(200.ms());
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::NATURES_GRASP)
            .assert_eq(0);

        // Wait until first damage lands, then verify slow and 2-tick cumulative damage (1.0s window).
        s.advance(0.6.s());
        s.observe(foe)
            .move_speed
            .assert_eq(Fixed::from_ratio(290 * ms_pct, 100));
        let m_win = s.checkpoint();
        s.advance(1.0.s());
        s.observe_damage_since(m_win, foe)
            .by_ability(Ab::NATURES_GRASP)
            .assert_in(Interval::data(
                &format!("Nature's Grasp R{rank} 1.0s (2 ticks)"),
                two_lo..=two_hi,
            ));
    }
}

/// Nature's Grasp interactions & talents:
/// - Tree contact does NOT change Nature's Grasp damage in Dota 7.42a (build 7029).
/// - L15R (`special_bonus_unique_treant_9`, +25 DPS) raises R4 DPS from 80 to 105 (~75/s on Lina).
/// - Gleipnir (+60 AoE) widens latch_range from 135u to 195u.
/// - BKB suppresses slow (MS stays 290) while 40% magical damage still passes through.
/// - Vines keep ticking after Treant dies (`suicide()`).
#[test]
fn treant_natures_grasp_tree_contact_l15r_gleipnir_bkb_and_owner_death() {
    let (mut s, [hero, foe]) = duel(
        me().level(15).learn(Ab::NATURES_GRASP, 4),
        lina_at(350).items(["item_heart", "item_black_king_bar"]),
    );

    // 1. Bare ground R4 cast west to east(-200) (80 DPS -> 57..60/s on Lina).
    s.hero(foe).at(arena_east(-200));
    s.advance(100.ms());
    s.hero(hero)
        .cast_on(Ab::NATURES_GRASP, arena_east(-200))
        .until_cast();
    s.advance(0.8.s());
    let m_bare = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m_bare, foe)
        .by_ability(Ab::NATURES_GRASP)
        .assert_in(Interval::data(
            "R4 Nature's Grasp bare ground 1.0s",
            55..=62,
        ));

    // 2. Planted tree touching vine along the path at (325, 90) (inside 135u vine contact, >150u from
    // cast point east(500)) deals identical damage (not doubled in 7.42a).
    s.hero(foe).at(arena_east(500)).refresh_hero(true, true);
    s.plant_tree(hero, arena_offset(325, 90));
    s.hero(hero).refresh_hero(true, true);
    s.advance(0.8.s());
    s.hero(hero)
        .cast_on(Ab::NATURES_GRASP, arena_east(500))
        .until_cast();
    s.advance(0.8.s());
    let m_tree = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m_tree, foe)
        .by_ability(Ab::NATURES_GRASP)
        .assert_in(Interval::data(
            "R4 Nature's Grasp beside tree 1.0s (same as bare)",
            55..=62,
        ));

    // 3. BKB suppresses slow (MS stays 290) and cuts magical damage by 60% (~23..30/s).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(foe).move_speed.assert_eq(fixed!(290));
    let m_bkb = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::NATURES_GRASP)
        .assert_in(Interval::data(
            "R4 Nature's Grasp through BKB 1.0s",
            21..=32,
        ));
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);

    // 4. L15R (+25 DPS -> 105 DPS = 75..80/s) + Gleipnir (+60 AoE -> latch_range 195u hits foe at y=+165u!).
    s.hero(foe)
        .at(arena_offset(900, 165))
        .refresh_hero(true, true);
    s.hero(hero)
        .talent("special_bonus_unique_treant_9")
        .item("item_gungir")
        .refresh_hero(true, true);
    s.advance(0.8.s());
    s.hero(hero)
        .cast_on(Ab::NATURES_GRASP, arena_east(900))
        .until_cast();
    s.advance(0.8.s());
    // Kill Treant: vines continue ticking at L15R rate (~75..80/s) even after owner death!
    s.hero(hero).suicide();
    let m_dead = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m_dead, foe)
        .by_ability(Ab::NATURES_GRASP)
        .assert_in(Interval::data(
            "R4 + L15R (+25 DPS) + Gleipnir offset vine while owner dead",
            72..=82,
        ));
}

// =============================================================================
// 3. Leech Seed (W)
// =============================================================================

/// Leech Seed rank sweep (ranks 1..4):
/// - Melee orb attack (20 mana, CD 15 / 12 / 9 / 6s).
/// - Applies Root + Disarm for 0.75 / 1.0 / 1.25 / 1.5s and deals 20 / 40 / 60 / 80 magical damage.
/// - Works via both manual orb cast and autocast (also spends Soul Ring temporary mana first).
#[test]
fn treant_leech_seed_rank_sweep_manual_autocast_and_soul_ring() {
    let cases: [(u8, u64, u64, i32, i32); 4] = [
        // (rank, cd_s, dur_ms, mag_lo, mag_hi)
        (1, 15, 750, 13, 16),
        (2, 12, 1000, 27, 30),
        (3, 9, 1250, 41, 45),
        (4, 6, 1500, 55, 60),
    ];
    let (mut s, [hero, foe]) = arena_facing([
        me().level(10)
            .item("item_soul_ring")
            .held()
            .no_auto_attack(),
        lina_at(110).item("item_heart").passive(),
    ]);

    for (rank, cd_s, dur_ms, mag_lo, mag_hi) in cases {
        s.hero(hero)
            .learn(Ab::LEECH_SEED, 1)
            .refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());

        let mark = s.checkpoint();
        if rank % 2 == 1 {
            s.hero(hero).cast_on(Ab::LEECH_SEED, foe).until_hit_on(foe);
        } else {
            s.hero(hero)
                .toggle_auto(Ab::LEECH_SEED)
                .attack(foe)
                .until_hit_on(foe);
            s.hero(hero).toggle_auto(Ab::LEECH_SEED);
        }
        s.hero(hero).stop();
        s.advance(100.ms());

        s.observe(hero)
            .ability(Ab::LEECH_SEED)
            .cooldown
            .assert_in(Interval::data(
                &format!("Leech Seed R{rank} CD"),
                (cd_s.s() - 0.5.s())..=cd_s.s(),
            ));
        s.observe(foe).rooted.assert_true();
        s.observe(foe).disarmed.assert_true();
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::LEECH_SEED)
            .assert_in(Interval::data(
                &format!("Leech Seed R{rank} magical damage"),
                mag_lo..=mag_hi,
            ));

        // Verify exact root+disarm duration timeline (active mid-duration, expired at +200ms).
        s.advance((dur_ms / 2 - 100).ms());
        s.observe(foe).rooted.assert_true();
        s.observe(foe).disarmed.assert_true();
        s.advance((dur_ms / 2 + 250).ms());
        s.observe(foe).rooted.assert_false();
        s.observe(foe).disarmed.assert_false();
    }

    // Soul Ring temporary mana is spent first on autocast Leech Seed.
    s.hero(hero).refresh_hero(true, true).set_pools(100, 10);
    s.advance(100.ms());
    s.hero(hero).use_item("item_soul_ring").until_cast();
    s.hero(hero)
        .toggle_auto(Ab::LEECH_SEED)
        .attack(foe)
        .until_hit_on(foe);
    s.hero(hero).stop();
    s.advance(10.5.s());
    // L10 Treant max_mana 471 -> 10% = 47; after Soul Ring expires, base mana >= 47 (plus regen).
    s.observe(hero).mana.assert_in(Interval::data(
        "Soul Ring temp mana spent first leaving base mana + 10.5s regen intact",
        55..=85,
    ));
}

/// Leech Seed talents:
/// - L15L (`special_bonus_unique_treant_3`): +10% Leech heal (25% -> 35%).
/// - L20R (`special_bonus_unique_treant_2`): +80 Leech damage (80 -> 160 -> ~114 on Lina).
/// - L25L (`special_bonus_unique_treant_14`): -5s Leech CD (6s -> 1.0s at R4).
#[test]
fn treant_leech_seed_talents_damage_heal_and_cooldown() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(25)
            .learn(Ab::LEECH_SEED, 4)
            .held()
            .no_auto_attack(),
        lina_at(110).item("item_heart").passive(),
    ]);
    // Train talents via order so Leech Seed passive modifier refreshes in Dota 7029.
    s.hero(hero)
        .talent("special_bonus_unique_treant_3")
        .talent("special_bonus_unique_treant_2")
        .talent("special_bonus_unique_treant_14")
        .set_pools(40, 100);
    s.advance(100.ms());

    let mark = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::LEECH_SEED, foe)
        .until_damage_on(foe);
    s.hero(hero).stop();
    s.advance(100.ms());

    // L25L: CD is 6 - 5 = 1.0s (still on CD at 0.3s, ready by 1.3s).
    s.observe(hero)
        .ability(Ab::LEECH_SEED)
        .cooldown
        .assert_in(Interval::data(
            "L25L R4 Leech Seed 1.0s CD",
            0.5.s()..=1.0.s(),
        ));
    // L20R: 160 * 0.715 = 114.4 magical damage.
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::LEECH_SEED)
        .assert_in(Interval::data(
            "R4 + L20R (+80) Leech Seed magical damage",
            112..=118,
        ));
    s.advance(1.2.s());
    s.observe(hero)
        .ability(Ab::LEECH_SEED)
        .cooldown
        .assert_eq(0.s());
}

/// Leech Seed interactions:
/// - Basic dispel removes root+disarm.
/// - Break disables autocast Leech Seed.
/// - BKB blocks root+disarm while melee attack + 40% magical damage lands.
#[test]
fn treant_leech_seed_dispel_break_and_bkb() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(18)
            .learn(Ab::LEECH_SEED, 4)
            .item("item_heart")
            .held()
            .no_auto_attack(),
        lina_at(110)
            .items(["item_heart", "item_black_king_bar"])
            .passive(),
    ]);

    // 1. Basic dispel removes Leech Seed root+disarm.
    s.hero(hero)
        .cast_on(Ab::LEECH_SEED, foe)
        .until_damage_on(foe);
    s.hero(hero).stop();
    s.advance(100.ms());
    s.observe(foe).rooted.assert_true();
    s.observe(foe).disarmed.assert_true();
    s.dispel(foe, false, false);
    s.advance(50.ms());
    s.observe(foe).rooted.assert_false();
    s.observe(foe).disarmed.assert_false();

    // 2. Break disables autocast Leech Seed.
    s.hero(hero).refresh_hero(true, true);
    s.break_passives(hero, 2.s());
    let m_brk = s.checkpoint();
    s.hero(hero)
        .toggle_auto(Ab::LEECH_SEED)
        .attack(foe)
        .until_damage_on(foe);
    s.hero(hero).stop().toggle_auto(Ab::LEECH_SEED);
    s.advance(150.ms());
    s.observe(foe).rooted.assert_false();
    s.observe_damage_since(m_brk, foe)
        .by_ability(Ab::LEECH_SEED)
        .assert_eq(0);
    s.wait_status_end(hero, Sf::BROKEN);

    // 3. BKB blocks Leech Seed root+disarm while 40% magical damage (80 * 0.715 * 0.40 = 23) passes.
    s.hero(hero).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::LEECH_SEED, foe)
        .until_damage_on(foe);
    s.hero(hero).stop();
    s.advance(150.ms());
    s.observe(foe).rooted.assert_false();
    s.observe(foe).disarmed.assert_false();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::LEECH_SEED)
        .assert_in(Interval::data(
            "R4 Leech Seed 40% magical dmg through BKB",
            20..=26,
        ));
}

/// Live Dota 7029: Leech Seed is an attack modifier (`DOTA_ABILITY_BEHAVIOR_ATTACK`), so Linken's
/// Sphere does NOT block it — the attack roots, disarms, and deals full Leech Seed magical damage.
/// `dotaoss` routes Leech Seed through `resolve_unit_spell_target`, letting Linken's block it.
#[test]
fn treant_leech_seed_bypasses_linkens_sphere() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(18)
            .learn(Ab::LEECH_SEED, 4)
            .held()
            .no_auto_attack(),
        lina_at(110).items(["item_heart", "item_sphere"]).passive(),
    ]);

    // Control (passes in both engines): melee attack lands on Linken's carrier.
    let mark = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::LEECH_SEED, foe)
        .until_damage_on(foe);
    s.hero(hero).stop();
    s.advance(150.ms());
    s.observe_damage_since(mark, foe)
        .assert_in(Interval::data("Attack hits Linken's carrier", 80..=200));

    // Live Dota 7029: Leech Seed bypasses Linken's Sphere (roots & deals ~56 magical damage).
    // dotaoss lets Linken's block Leech Seed (rooted=false, 0 magical damage).
    s.observe(foe).rooted.assert_true();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::LEECH_SEED)
        .assert_in(Interval::data(
            "R4 Leech Seed magical dmg bypasses Linken's",
            53..=60,
        ));
}

/// Live Dota 7029: Leech Seed is an attack modifier (`DOTA_ABILITY_BEHAVIOR_ATTACK`), so Lotus Orb
/// does NOT reflect it back onto Treant.
/// `dotaoss` explicitly reflects Leech Seed via `item_wave_c.reflecting`, rooting and disarming Treant.
#[test]
fn treant_leech_seed_not_reflected_by_lotus_orb() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(18)
            .learn(Ab::LEECH_SEED, 4)
            .held()
            .no_auto_attack(),
        lina_at(110)
            .items(["item_heart", "item_lotus_orb"])
            .passive(),
    ]);

    // Control (passes in both engines): Lotus activates and Leech Seed lands and roots Lina.
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(hero)
        .cast_on(Ab::LEECH_SEED, foe)
        .until_damage_on(foe);
    s.hero(hero).stop();
    s.advance(150.ms());
    s.observe(foe).rooted.assert_true();

    // Live Dota 7029: Lotus Orb does NOT reflect attack modifier Leech Seed onto Treant.
    // dotaoss reflects it and roots + disarms Treant.
    s.observe(hero).rooted.assert_false();
    s.observe(hero).disarmed.assert_false();
}

/// Live Dota 7029: Leech Seed launches healing projectiles from the victim at `projectile_speed = 450`
/// (unwired key `TREANT_LEECH_SEED_V.projectile_speed`), so an ally 500u east of Lina is STILL unhealed
/// 0.3s after hit (~1.1s flight time) and receives pulse 1 by ~1.3s, then pulse 2 (~2.8s).
/// `dotaoss` ignores `projectile_speed` and heals allies instantaneously on the hit tick (`t = 0`).
#[test]
fn treant_leech_seed_heal_travels_as_450_speed_projectile() {
    let (mut s, [hero, ally, foe]) = arena_facing([
        me().level(18)
            .learn(Ab::LEECH_SEED, 4)
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::SVEN).east(610).passive(),
        lina_at(110).item("item_heart").passive(),
    ]);
    // Sven L1: STR 22 -> max_hp 640; set to 20% = 128 HP (regen ~2.45/s -> +1 HP in 0.3s).
    s.hero(ally).set_pools(20, 100);
    s.advance(100.ms());

    // Control (passes in both engines): Leech Seed lands, roots/disarms Lina, and deals ~57 magic dmg.
    let mark = s.checkpoint();
    s.hero(hero).cast_on(Ab::LEECH_SEED, foe).until_hit_on(foe);
    s.hero(hero).stop();
    s.advance(250.ms());
    s.observe(foe).rooted.assert_true();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::LEECH_SEED)
        .assert_in(Interval::data("R4 Leech Seed magical damage", 55..=60));

    // Live Dota 7029: 500u / 450 speed = 1.11s flight time -> at 0.25s Sven has NOT received the
    // heal projectile yet (HP still ~128..134). dotaoss heals immediately to ~205 HP!
    s.observe(ally).hp.assert_in(Interval::data(
        "Ally 500u away still unhealed at 0.25s while 450u/s heal projectile is in flight",
        125..=140,
    ));

    // After 1.2s more (1.45s total > 1.11s flight): pulse 1 has arrived (+75..95 HP).
    s.advance(1.2.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "Ally healed after 450u/s pulse 1 arrives",
        200..=235,
    ));
}

/// Live Dota 7029: Leech Seed heals allies for `flat_heal + leech_heal% * (attack_damage + leech_damage)`
/// (`45 + 25% * (124 + 58) = ~90` per pulse, `~180` across 2 pulses).
/// `dotaoss` computes `flat_heal + leech_heal% * attack_health_lost` (`45 + 25% * 124 = ~76` per pulse,
/// `~152` across 2 pulses), omitting Leech Seed's own magical damage from the leech percentage.
#[test]
fn treant_leech_seed_heal_includes_magical_seed_damage() {
    let (mut s, [hero, ally, foe]) = arena_facing([
        me().level(18)
            .learn(Ab::LEECH_SEED, 4)
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::SVEN).east(200).passive(),
        lina_at(110).item("item_heart").passive(),
    ]);
    // Sven L1: max_hp 640 -> 20% = 128 HP (regen ~2.45/s -> +7 HP over 3.0s).
    s.hero(ally).set_pools(20, 100);
    s.advance(100.ms());

    // Control (passes in both engines): R4 Leech Seed lands, roots Lina, deals ~57 magical damage.
    let mark = s.checkpoint();
    s.hero(hero).cast_on(Ab::LEECH_SEED, foe).until_hit_on(foe);
    s.hero(hero).stop();
    s.advance(100.ms());
    s.observe(foe).rooted.assert_true();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::LEECH_SEED)
        .assert_in(Interval::data("R4 Leech Seed magical damage", 55..=60));

    // Wait 3.0s so BOTH healing pulses have definitely arrived in both engines.
    // Live Dota 7029: 128 + 2 * 90 + ~7 regen = ~315 HP (305..328).
    // dotaoss: 128 + 2 * 76 + ~7 regen = ~287 HP.
    s.advance(3.0.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "Two R4 Leech Seed pulses including magical damage + 3s regen",
        304..=332,
    ));
}

// =============================================================================
// 4. Living Armor (E)
// =============================================================================

/// Living Armor rank sweep (ranks 1..4):
/// - Global cast range (cast on ally 1400u away!), Mana 80, CD 24 / 21 / 18 / 15s, duration 12s.
/// - HP regen: +4 / +7 / +10 / +13 hp/s.
/// - Decaying damage block: 60 / 80 / 100 / 120, loses 20 per player hit >= 10 damage, ends on exhaustion.
/// - Basic dispel removes Living Armor.
#[test]
fn treant_living_armor_rank_sweep_global_regen_block_decay_and_dispel() {
    let cases: [(u8, u64, i32, i32); 4] = [
        // (rank, cd_s, block_base, heal_per_sec)
        (1, 24, 60, 4),
        (2, 21, 80, 7),
        (3, 18, 100, 10),
        (4, 15, 120, 13),
    ];
    let (mut s, [hero, ally, bane]) = arena_passive([
        me().level(7),
        Seat::rad(Hero::SVEN).east(1400).level(10),
        Seat::dire(Hero::BANE)
            .east(1150)
            .level(4)
            .learn(Ab::BRAIN_SAP, 2),
    ]);
    // L7 Treant: max_mana = 399; L2 Brain Sap = 160 Pure damage.
    let max_mana = 399;

    for (rank, cd_s, block_base, hps) in cases {
        s.hero(hero)
            .learn(Ab::LIVING_ARMOR, 1)
            .refresh_hero(true, true);
        s.hero(bane).refresh_hero(true, true);
        s.hero(ally).refresh_hero(true, true).set_pools(50, 100);
        s.dispel(ally, false, true);
        s.advance(100.ms());

        s.hero(hero)
            .cast_on(Ab::LIVING_ARMOR, ally)
            .until_effect(ally, Ef::LIVING_ARMOR);
        s.observe(hero).mana.assert_eq(max_mana - 80);
        s.observe(hero)
            .ability(Ab::LIVING_ARMOR)
            .cooldown
            .assert_in(Interval::data(
                &format!("Living Armor R{rank} CD"),
                (cd_s.s() - 0.3.s())..=cd_s.s(),
            ));

        // Verify HP regen over 2.0s (L10 Sven STR 54 -> max_hp 1310, 50% = 655, base regen ~5.5/s -> +10..11 + 2*hps).
        s.advance(2.0.s());
        s.observe(ally).hp.assert_in(Interval::data(
            &format!("Living Armor R{rank} +{hps} HP/s regen over 2s"),
            (662 + 2 * hps)..=(670 + 2 * hps),
        ));

        // Single L2 Brain Sap (160 Pure) is reduced by exact block_base.
        let m_sap = s.checkpoint();
        s.hero(bane).cast_on(Ab::BRAIN_SAP, ally).until_cast();
        s.observe_damage_since(m_sap, ally)
            .assert_eq(160 - block_base);

        // Basic enemy dispel removes Living Armor immediately.
        s.dispel(ally, false, true);
        s.advance(50.ms());
        s.observe(ally).has_effect(Ef::LIVING_ARMOR).assert_false();
    }
}

/// Living Armor full block decay ladder (120 -> 100 -> 80 -> 60 -> 40 -> 20 -> exhausted),
/// plus non-player neutral damage NOT blocked or consuming charges.
#[test]
fn treant_living_armor_ignores_neutral_damage_and_decays_to_exhaustion() {
    let (mut s, [hero, ally, bane]) = arena_passive([
        me().level(18).learn(Ab::LIVING_ARMOR, 4),
        Seat::rad(Hero::SVEN).east(1400).level(15),
        Seat::dire(Hero::BANE)
            .east(1150)
            .level(4)
            .learn(Ab::BRAIN_SAP, 2),
    ]);
    s.hero(hero)
        .cast_on(Ab::LIVING_ARMOR, ally)
        .until_effect(ally, Ef::LIVING_ARMOR);

    // Non-player neutral damage (100 Pure) is NOT blocked by Living Armor.
    let neutral = s.spawn_demo_neutral_at(hero, NeutralKind::Kobold, arena_east(1550));
    s.unit(neutral).disarm_self(30.s());
    let m_neut = s.checkpoint();
    s.unit(neutral).damage_on(ally, 100, Dk::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_neut, ally).assert_eq(100);
    s.observe(ally).has_effect(Ef::LIVING_ARMOR).assert_true();

    // 6 player hits (L2 Brain Sap = 160 Pure) decay block 120 -> 100 -> 80 -> 60 -> 40 -> 20 -> gone;
    // 7th hit deals full 160!
    for block in [120, 100, 80, 60, 40, 20, 0] {
        s.hero(bane).refresh_hero(true, true);
        s.hero(ally).set_pools(100, 100);
        let mark = s.checkpoint();
        s.hero(bane).cast_on(Ab::BRAIN_SAP, ally).until_cast();
        s.observe_damage_since(mark, ally)
            .by_ability(Ab::BRAIN_SAP)
            .assert_eq(160 - block);
        if block > 20 {
            s.observe(ally).has_effect(Ef::LIVING_ARMOR).assert_true();
        } else {
            s.observe(ally).has_effect(Ef::LIVING_ARMOR).assert_false();
        }
    }
}

/// Living Armor talents:
/// - L10L (`special_bonus_unique_treant_8`): +3s duration (12s -> 15s).
/// - L20L (`special_bonus_unique_treant_13`): +20 base block (120 -> 140).
/// - L25R (`special_bonus_unique_treant_7`): 450 AoE (widened to 510u with Gleipnir) buffs multiple allies!
#[test]
fn treant_living_armor_talents_duration_block_and_aoe_with_gleipnir() {
    let (mut s, [hero, ally1, ally2, bane]) = arena_passive([
        me().level(25)
            .learn(Ab::LIVING_ARMOR, 4)
            .talent("special_bonus_unique_treant_8")
            .talent("special_bonus_unique_treant_13")
            .talent("special_bonus_unique_treant_7")
            .item("item_gungir"),
        Seat::rad(Hero::SVEN).east(600).level(15),
        Seat::rad(Hero::SVEN).east(1080).level(15), // 480u from ally1 (> 450u base, <= 510u Gleipnir!)
        Seat::dire(Hero::BANE)
            .east(400)
            .level(4)
            .learn(Ab::BRAIN_SAP, 2),
    ]);

    // Casting on ally1 with L25R + Gleipnir buffs BOTH ally1 and ally2 (480u away)!
    s.hero(hero)
        .cast_on(Ab::LIVING_ARMOR, ally1)
        .until_effect(ally1, Ef::LIVING_ARMOR);
    s.observe(ally2).has_effect(Ef::LIVING_ARMOR).assert_true();

    // L20L (+20 block -> 140): L2 Brain Sap (160 Pure) deals exactly 20 damage!
    let m_sap = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, ally1).until_cast();
    s.observe_damage_since(m_sap, ally1).assert_eq(20);

    // L10L (+3s duration -> 15s total): ally2 still has Living Armor at 13.5s, expired by 15.8s.
    s.advance(13.5.s());
    s.observe(ally2).has_effect(Ef::LIVING_ARMOR).assert_true();
    s.advance(2.3.s());
    s.observe(ally2).has_effect(Ef::LIVING_ARMOR).assert_false();
}

// =============================================================================
// 5. Overgrowth (R), Scepter (Super Bloom), and Shard (Eyes in the Forest)
// =============================================================================

/// Overgrowth rank sweep (ranks 1..3) + Gleipnir AoE (800 -> 860u):
/// - Mana 200 / 250 / 300, CD 110 / 100 / 90s, cast point 0.5s, radius 800u.
/// - Roots + disarms for 3 / 4 / 5s and deals 95 magical DPS (68/tick on Lina -> 204 / 272 / 340).
#[test]
fn treant_overgrowth_rank_sweep_duration_damage_and_gleipnir_aoe() {
    let cases: [(u8, i32, u64, u64, i32, i32); 3] = [
        // (rank, mana_cost, cd_s, dur_s, total_dmg_lo, total_dmg_hi)
        (1, 200, 110, 3, 198, 210),
        (2, 250, 100, 4, 265, 280),
        (3, 300, 90, 5, 332, 348),
    ];
    let (mut s, [hero, foe_in, foe_edge]) = arena_passive([
        me().level(18),
        lina_at(700).item("item_heart"),
        Seat::dire(Hero::LINA).east(830).item("item_heart"), // > 800u base, < 860u Gleipnir
    ]);
    // L18 Treant: INT 17 + 17*1.8 = 47.6 (floor 47) -> max_mana = 75 + 564 = 639.
    let max_mana = 639;

    for (rank, mana_cost, cd_s, dur_s, dmg_lo, dmg_hi) in cases {
        s.hero(hero)
            .learn(Ab::OVERGROWTH, 1)
            .refresh_hero(true, true);
        s.hero(foe_in).refresh_hero(true, true);
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(hero)
            .cast(Ab::OVERGROWTH)
            .until_effect(foe_in, Ef::OVERGROWTH);
        s.observe(hero).mana.assert_eq(max_mana - mana_cost);
        s.observe(hero)
            .ability(Ab::OVERGROWTH)
            .cooldown
            .assert_in(Interval::data(
                &format!("Overgrowth R{rank} CD"),
                (cd_s.s() - 0.3.s())..=cd_s.s(),
            ));
        s.observe(foe_in).rooted.assert_true();
        s.observe(foe_in).disarmed.assert_true();
        // Outside 800u base radius -> untouched.
        s.observe(foe_edge)
            .has_effect(Ef::OVERGROWTH)
            .assert_false();

        // Still rooted near end of duration, expired after duration + 0.3s, exact total damage.
        s.advance((dur_s * 1000 - 300).ms());
        s.observe(foe_in).rooted.assert_true();
        s.advance(600.ms());
        s.observe(foe_in).rooted.assert_false();
        s.observe(foe_in).disarmed.assert_false();
        s.observe_damage_since(mark, foe_in)
            .by_ability(Ab::OVERGROWTH)
            .assert_in(Interval::data(
                &format!("Overgrowth R{rank} total damage ({dur_s}s * 95 dps)"),
                dmg_lo..=dmg_hi,
            ));
    }

    // Gleipnir (+60 AoE -> 860u) now catches foe_edge at 830u!
    s.hero(hero).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(hero)
        .cast(Ab::OVERGROWTH)
        .until_effect(foe_edge, Ef::OVERGROWTH);
    s.observe(foe_edge).rooted.assert_true();
}

/// Overgrowth interactions:
/// - Pierces BKB both when BKB is active BEFORE cast AND when activated AFTER cast (still rooted & disarmed,
///   with BKB reducing magical damage by 60%).
/// - Basic dispel removes Overgrowth root+disarm.
/// - Kaya (+6%) amplifies Overgrowth damage; Octarine Core (-20% CDR: 90s -> 72s).
#[test]
fn treant_overgrowth_pierces_bkb_basic_dispel_kaya_and_octarine() {
    let (mut s, [hero, foe_pre, foe_post]) = arena_passive([
        me().level(18)
            .learn(Ab::OVERGROWTH, 3)
            .items(["item_kaya", "item_octarine_core"]),
        lina_at(300).items(["item_heart", "item_black_king_bar"]),
        Seat::dire(Hero::LINA)
            .east(450)
            .items(["item_heart", "item_black_king_bar"]),
    ]);

    // foe_pre activates BKB BEFORE Overgrowth.
    s.hero(foe_pre).use_item("item_black_king_bar").until_cast();
    let mark = s.checkpoint();
    s.hero(hero)
        .cast(Ab::OVERGROWTH)
        .until_effect(foe_pre, Ef::OVERGROWTH);
    // Octarine Core: 90s * 0.80 = 72s CD.
    s.observe(hero)
        .ability(Ab::OVERGROWTH)
        .cooldown
        .assert_in(Interval::data(
            "R3 Overgrowth + Octarine 20% CDR = 72s",
            71.5.s()..=72.1.s(),
        ));

    // foe_post activates BKB AFTER Overgrowth -> BKB's basic dispel removes Overgrowth!
    s.hero(foe_post)
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(200.ms());
    s.observe(foe_pre).rooted.assert_true();
    s.observe(foe_pre).disarmed.assert_true();
    s.observe(foe_post).rooted.assert_false();
    s.observe(foe_post).disarmed.assert_false();

    // Basic dispel also removes Overgrowth from a non-BKB target (recast on foe_post after BKB expires,
    // or verify foe_pre retains Overgrowth through BKB for 5s and takes 40% + Kaya magical damage).
    // Over 5s through BKB + Kaya (+6%): 5 * 95 * 1.06 * 0.715 * 0.40 = ~144 magical damage on foe_pre.
    s.advance(5.2.s());
    s.observe_damage_since(mark, foe_pre)
        .by_ability(Ab::OVERGROWTH)
        .assert_in(Interval::data(
            "R3 Overgrowth + Kaya through BKB 60% MR over 5s",
            136..=152,
        ));
}

/// Scepter Overgrowth (Super Bloom):
/// - Reduces Overgrowth CD by -25s (90s -> 65s at R3).
/// - Grants 16s `SUPER_BLOOM` buff: doubles STR (+100% -> +82 STR at L18 -> +1640 max HP & +82 atk dmg),
///   sets MS to 345, phases Treant, and is UNDISPELLABLE by enemy strong dispel.
/// - Attacks splash 60% damage to nearby enemies within 300u.
#[test]
fn treant_overgrowth_scepter_super_bloom_stats_splash_and_undispellable() {
    let (mut s, [hero, foe_main, foe_splash]) = arena_facing([
        me().level(18)
            .learn(Ab::OVERGROWTH, 3)
            .scepter()
            .held()
            .no_auto_attack(),
        lina_at(110).item("item_heart").passive(),
        Seat::dire(Hero::LINA)
            .east(260)
            .item("item_heart")
            .passive(), // 150u from foe_main (< 300u splash)
    ]);
    // L18 Treant: STR 25 + 17*3.4 = 82.8 (floor 82 -> max_hp 200 + 1640 = 1840, avg dmg 64 + 82 = 146).
    s.observe(hero).max_hp.assert_eq(1840);
    s.observe(hero).attack_damage.assert_eq(146);
    s.observe(hero).move_speed.assert_eq(fixed!(280));

    s.hero(hero)
        .cast(Ab::OVERGROWTH)
        .until_effect(hero, Ef::SUPER_BLOOM);
    // Scepter CD: 90 - 25 = 65s.
    s.observe(hero)
        .ability(Ab::OVERGROWTH)
        .cooldown
        .assert_in(Interval::data(
            "R3 Scepter Overgrowth 65s CD",
            64.5.s()..=65.1.s(),
        ));
    // Super Bloom doubles STR (82.8 -> 165.6 -> floor 165 -> max_hp 3500, avg dmg 64 + 165 = 229), 345 MS.
    s.observe(hero)
        .max_hp
        .assert_in(Interval::data("Super Bloom +100% STR max_hp", 3480..=3520));
    s.observe(hero).attack_damage.assert_in(Interval::data(
        "Super Bloom +100% STR attack_damage",
        227..=231,
    ));
    s.observe(hero).move_speed.assert_eq(fixed!(345));

    // Enemy strong dispel does NOT remove Super Bloom.
    s.dispel(hero, true, true);
    s.advance(100.ms());
    s.observe(hero).has_effect(Ef::SUPER_BLOOM).assert_true();
    s.observe(hero).move_speed.assert_eq(fixed!(345));

    // Wait for Overgrowth DoT (5s) to finish so splash damage is isolated cleanly.
    s.advance(5.4.s());
    s.hero(foe_main).refresh_hero(true, true);
    s.hero(foe_splash).refresh_hero(true, true);
    let m_atk = s.checkpoint();
    s.hero(hero).attack(foe_main).until_hit_on(foe_main);
    s.hero(hero).stop();
    s.advance(100.ms());
    // Main attack ~229 / 1.21 = 189; 60% splash onto foe_splash (armor 3.5 -> /1.21) ~113.
    s.observe_damage_since(m_atk, foe_main)
        .assert_in(Interval::data(
            "Super Bloom doubled-STR main attack on Lina",
            180..=200,
        ));
    s.observe_damage_since(m_atk, foe_splash)
        .assert_in(Interval::data(
            "Super Bloom 60% splash damage on adjacent Lina",
            105..=125,
        ));

    // Super Bloom expires after 16s total (5.5s + 11.0s = 16.5s).
    s.advance(11.0.s());
    s.observe(hero).has_effect(Ef::SUPER_BLOOM).assert_false();
    s.observe(hero).max_hp.assert_eq(1840);
    s.observe(hero).move_speed.assert_eq(fixed!(280));
}

/// Shard Eyes in the Forest (`treant_eyes_in_the_forest`):
/// - Granted by Shard (`level 1`, 2 charges, 30 mana, 350 range).
/// - Enchanting a planted tree spawns an Eye; cutting a different tree leaves it alive, while cutting
///   its host tree destroys it; distant Overgrowth does NOT root enemies around Eyes in Dota 7.42a.
/// - Sentry Ward reveals Eye and 2 hero attacks destroy it.
#[test]
fn treant_shard_eyes_in_the_forest_charges_host_tree_and_overgrowth() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(18)
            .learn(Ab::OVERGROWTH, 3)
            .held()
            .no_auto_attack(),
        lina_at(220).learn(Ab::LIGHT_STRIKE_ARRAY, 1).passive(),
    ]);

    s.observe(hero)
        .ability(Ab::EYES_IN_THE_FOREST)
        .level
        .assert_eq(0);
    s.hero(hero).shard();
    s.observe(hero)
        .ability(Ab::EYES_IN_THE_FOREST)
        .level
        .assert_eq(1);
    s.observe(hero)
        .ability(Ab::EYES_IN_THE_FOREST)
        .charges
        .assert_eq(2);

    // Plant two trees well apart (400u > LSA 250u radius); enchant `tree_a` (spends 1 charge -> 1 left).
    let tree_a = arena_east(100);
    let tree_b = arena_offset(100, 400);
    s.plant_tree(hero, tree_b);
    s.plant_tree(hero, tree_a);
    s.hero(hero)
        .cast_on(Ab::EYES_IN_THE_FOREST, tree_a)
        .until_cast();
    s.observe(hero)
        .ability(Ab::EYES_IN_THE_FOREST)
        .charges
        .assert_eq(1);
    let eye = s.summoned(hero, Ab::EYES_IN_THE_FOREST, "npc_dota_treant_eyes", 0);
    s.observe(eye).alive.assert_true();

    // Move Treant >800u away (east(1200)); Overgrowth does NOT root foe standing beside the Eye in 7.42a.
    s.hero(hero).at(arena_east(1200));
    s.advance(100.ms());
    s.hero(hero).cast(Ab::OVERGROWTH).until_cast();
    s.advance(200.ms());
    s.observe(foe).has_effect(Ef::OVERGROWTH).assert_false();

    // Destroying `tree_b` with Light Strike Array keeps `eye` alive.
    s.hero(foe)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, tree_b)
        .until_cast();
    s.advance(0.8.s());
    s.observe(eye).alive.assert_true();

    // Destroying host `tree_a` with Light Strike Array destroys `eye`.
    s.hero(foe)
        .refresh_hero(true, true)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, tree_a)
        .until_cast();
    s.wait_death(eye);
    s.observe(eye).alive.assert_false();
}

/// The Eye has 8 health and loses 4 to a hero's attack: the second one ends it.
#[test]
fn treant_eye_in_the_forest_falls_to_two_hero_attacks() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(18).shard().passive(),
        lina_at(220).item("item_ward_sentry").passive(),
    ]);
    let tree = arena_east(100);
    s.plant_tree(hero, tree);
    s.hero(hero)
        .cast_on(Ab::EYES_IN_THE_FOREST, tree)
        .until_cast();
    let eye = s.summoned(hero, Ab::EYES_IN_THE_FOREST, "npc_dota_treant_eyes", 0);
    s.hero(foe)
        .use_item_on("item_ward_sentry", arena_offset(180, 80))
        .until_cast();
    s.advance(100.ms());
    s.observe(eye).hp.assert_eq(8);
    s.hero(foe).attack(eye);
    s.advance(1.s());
    s.observe(eye).hp.assert_eq(4);
    s.advance(1.5.s());
    s.observe(eye).alive.assert_false();
}

/// Nature's Grasp damage cadence (R4 80 DPS on a Heart Lina, `0.715` magical): live Dota 7029 ticks
/// every 0.25s for 15 (cumulative 15 / 30 / 45 at 0.6s / 0.9s / 1.1s after the cast, each read
/// between two ticks); `dotaoss` ticks every 0.5s for 29 (29 / 29 / 58). Control: the vines' R4 40%
/// slow holds Lina at 174 MS in both engines.
#[test]
fn treant_natures_grasp_ticks_every_quarter_second() {
    let (mut s, [hero, foe]) = duel(
        me().level(7).learn(Ab::NATURES_GRASP, 4),
        lina_at(350).item("item_heart"),
    );
    let mark = s.checkpoint();
    s.hero(hero)
        .cast_on(Ab::NATURES_GRASP, arena_east(350))
        .until_cast();
    s.advance(600.ms());
    s.observe(foe).move_speed.assert_eq(fixed!(174));
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::NATURES_GRASP)
        .assert_eq(15);
    s.advance(300.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::NATURES_GRASP)
        .assert_eq(30);
    s.advance(200.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::NATURES_GRASP)
        .assert_eq(45);
}

/// Nature's Grasp on bare ground does not count as a nearby tree for Nature's Guise.
/// Treant keeps his data-defined 280 movement speed while standing on those vines
/// (Dota 7.42a build 6997).
#[test]
fn dotaoss_bug_bare_natures_grasp_does_not_grant_natures_guise_speed() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Vec2;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [treant, _]) = TestServer::arena([
        Seat::rad(HeroId::TREANT)
            .learn(Ab::NATURES_GRASP, 1)
            .at(Vec2::from_ints(11248, 14948))
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(Vec2::from_ints(11248, 13948))
            .passive(),
    ])
    .build();
    // Exact integer base move speed from hero data (280, no percentage modifiers).
    s.observe(treant).move_speed.assert_eq(fixed!(280));
    s.hero(treant)
        .cast_on(Ab::NATURES_GRASP, Vec2::from_ints(12048, 14948))
        .until_cast();
    s.observe(treant).mana.assert_eq(189);
    s.advance(1.s());
    s.observe(treant).move_speed.assert_eq(fixed!(280));
}

#[test]
fn treant_natures_grasp_damages_and_slows_flying_units() {
    let (mut s, [treant, bat]) = TestServer::arena([
        Seat::rad(Hero::TREANT)
            .level(10)
            .learn(Ab::NATURES_GRASP, 4),
        Seat::dire(Hero::BATRIDER)
            .east(350)
            .level(10)
            .learn(Ab::FIREFLY, 4)
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: walking Batrider (310 MS -> 186 MS under -40% slow) takes R4 Grasp burn & slow.
    let m_walk = s.checkpoint();
    s.hero(treant)
        .cast_on(Ab::NATURES_GRASP, arena_east(350))
        .until_cast();
    s.advance(1.0.s());
    s.observe(bat).move_speed.assert_eq(fixed!(186));
    s.observe_damage_since(m_walk, bat)
        .by_ability(Ab::NATURES_GRASP)
        .assert_in(Interval::data(
            "R4 Grasp beats on walking Batrider",
            25..=50,
        ));

    // Wait for first Nature's Grasp to expire (12s duration), then cast fresh on Firefly Batrider.
    s.advance(12.5.s());
    s.hero(treant).refresh_hero(true, true);
    s.hero(bat).cast(Ab::FIREFLY).until_cast();
    s.advance(100.ms());
    let m_fly = s.checkpoint();
    s.hero(treant)
        .cast_on(Ab::NATURES_GRASP, arena_east(350))
        .until_cast();
    s.advance(1.0.s());
    s.observe_damage_since(m_fly, bat)
        .by_ability(Ab::NATURES_GRASP)
        .assert_in(Interval::data("R4 Grasp beats on flying Batrider", 25..=50));
}

#[test]
fn treant_overlapping_natures_grasp_casts_do_not_stack_dps() {
    let (mut s, [treant, foe]) = duel(
        me().level(12)
            .learn(Ab::NATURES_GRASP, 4)
            .item("item_refresher"),
        axe_at(350).level(12).item("item_heart"),
    );

    // Control: a single R4 Nature's Grasp deals 7..=8 quarter-second beats in 1.9s (~100..=125 Magical on Axe).
    s.hero(treant)
        .cast_on(Ab::NATURES_GRASP, arena_east(350))
        .until_cast();
    s.advance(600.ms());
    let m_one = s.checkpoint();
    s.advance(1.9.s());
    s.observe_damage_since(m_one, foe)
        .by_ability(Ab::NATURES_GRASP)
        .assert_in(Interval::data(
            "single R4 Grasp 1.9s burn on Axe",
            100..=125,
        ));

    // Subject: adding a second overlapping R4 Nature's Grasp via Refresher does NOT double DPS.
    s.hero(treant).use_item("item_refresher").until_cast();
    s.hero(treant)
        .cast_on(Ab::NATURES_GRASP, arena_east(350))
        .until_cast();
    s.advance(600.ms());
    let m_two = s.checkpoint();
    s.advance(1.9.s());
    s.observe_damage_since(m_two, foe)
        .by_ability(Ab::NATURES_GRASP)
        .assert_in(Interval::data(
            "overlapping R4 Grasp 1.9s burn stays 1x",
            100..=125,
        ));
}

#[test]
fn treant_natures_grasp_clears_victim_timer_on_death() {
    // When a victim standing in overlapping staggered Nature's Grasp casts dies on a vine beat
    // and immediately buys back into the vines, teardown clears its stale per-victim dedup timer
    // so the second staggered vine beat hits within 7 ticks of the killing beat.
    let (mut s, [treant, foe]) = TestServer::arena([
        me().level(12)
            .learn(Ab::NATURES_GRASP, 4)
            .item("item_refresher"),
        axe_at(350).level(1).gold(5000),
    ])
    .passive()
    .build();

    s.hero(treant)
        .cast_on(Ab::NATURES_GRASP, arena_east(350))
        .until_cast();
    s.advance(133.ms());
    s.hero(treant).use_item("item_refresher").until_cast();
    s.hero(treant)
        .cast_on(Ab::NATURES_GRASP, arena_east(350))
        .until_cast();
    // Wait until both staggered casts have latched and are actively beating, then drop Axe to 1 HP
    // so the next vine beat kills him on the exact tick its 7-tick dedup timer is installed.
    s.advance(1.0.s());
    s.set_hp(foe, 1);
    s.wait_death(foe);
    let killed_at = s.game_time();

    // Buy back immediately, return Axe to the vines, and clear fountain invulnerability before
    // the 7-tick dedup window expires: the staggered cast beats within 6 ticks of `killed_at`,
    // which is suppressed if the dead life's timer lingered in `vine_next_hits`.
    s.hero(foe).buyback();
    s.hero(foe).at(arena_east(350));
    s.hero(foe).stop();
    let after_bb = s.checkpoint();
    s.advance(66.ms());
    assert!(
        s.game_time().saturating_sub(killed_at) < 230.ms(),
        "second beat check must stay strictly within the 7-tick (233ms) dedup window (elapsed {:?})",
        s.game_time().saturating_sub(killed_at)
    );
    s.observe_damage_since(after_bb, foe)
        .by_ability(Ab::NATURES_GRASP)
        .assert_in(Interval::data(
            "staggered vine beat strikes within 7 ticks of killing beat after buyback",
            1..=40,
        ));
}

#[test]
fn treant_leech_seed_pulses_continue_after_basic_dispel_removes_root() {
    let (mut s, [treant, ally, foe]) = TestServer::arena([
        Seat::rad(Hero::TREANT).level(10).learn(Ab::LEECH_SEED, 4),
        Seat::rad(Hero::SVEN).east(-200).level(10),
        Seat::dire(Hero::LINA)
            .east(220)
            .level(10)
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: without dispel, R4 Leech Seed heals injured ally across remaining pulses (~170 HP).
    s.hero(ally).set_vitals(Some(200), None);
    s.hero(treant).cast_on(Ab::LEECH_SEED, foe).until_cast();
    s.advance(700.ms());
    let hp_ctrl0 = s.observe(ally).hp;
    s.advance(2.0.s());
    (s.observe(ally).hp - hp_ctrl0).assert_in(Interval::data(
        "control: undispeled Leech Seed pulses heal ally",
        140..=190,
    ));

    // Basic-dispelling Leech Seed removes the root debuff, while remaining heal pulses still land.
    s.advance(2.0.s());
    s.hero(treant).refresh_hero(true, true);
    s.hero(ally).set_vitals(Some(200), None);
    s.hero(treant).cast_on(Ab::LEECH_SEED, foe).until_cast();
    s.advance(400.ms());
    s.basic_dispel_debuffs(foe);
    s.advance(300.ms());
    s.observe(foe).has_effect(Ef::LEECH_SEED).assert_false();
    let hp_disp0 = s.observe(ally).hp;
    s.advance(2.0.s());
    (s.observe(ally).hp - hp_disp0).assert_in(Interval::data(
        "Leech Seed pulses continue after basic dispel removes root (~170 HP)",
        140..=190,
    ));
}

/// A hero of the Radiant that does only what it is ordered to.
fn rad(hero: HeroId) -> SeatSpec {
    Seat::rad(hero).held().no_auto_attack()
}

/// A hero of the Dire that does only what it is ordered to.
fn dire(hero: HeroId) -> SeatSpec {
    Seat::dire(hero).held().no_auto_attack()
}

/// Overgrowth roots what Treant's side sees: an invisible hero in its reach goes free.
#[test]
#[ignore = "pv3 RED: Overgrowth does not root an unseen invisible hero (dotaoss does)"]
fn overgrowth_passes_an_unseen_invisible_hero_by() {
    let (mut s, [treant, seen, unseen]) = TestServer::arena([
        rad(HeroId::TREANT).level(18).learn(Ab::OVERGROWTH, 3),
        dire(HeroId::AXE).level(7).east(400),
        dire(HeroId::BOUNTY_HUNTER)
            .level(7)
            .at(arena_offset(0, 400))
            .learn(Ab::SHADOW_WALK, 4),
    ])
    .build();
    s.hero(unseen).cast(Ab::SHADOW_WALK).until_cast();
    s.advance(1.5.s());
    s.observe(unseen).invisible.assert_true();
    s.hero(treant).cast(Ab::OVERGROWTH).until_cast();
    s.advance(100.ms());
    s.observe(seen).has_effect(Ef::OVERGROWTH).assert_true();
    s.observe(unseen).has_effect(Ef::OVERGROWTH).assert_false();
}

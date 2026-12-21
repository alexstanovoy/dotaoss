//! Exhaustive per-property causal E2E tests for Ember Spirit (`npc_dota_hero_ember_spirit`,
//! Dota 7.42a build 7029).
//!
//! Every scenario runs strictly through protocol orders + `dotaoss_proto::Cheat` via `dotaoss_testkit`
//! and uses `s.observe(...)` / `s.observe_damage_since(...)` so every assertion exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT=...`) and is cross-verified against live Dota 2 build 7029.

mod fire_remnant;
mod flame_guard;
mod searing_chains;
mod sleight_of_fist;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive 1v1 arena: Radiant Ember Spirit at `ARENA_WEST` vs Dire Sven at `east(dx)`.
/// L1 Sven has 27% MR (keep 0.73), 3.0 exact armor, 680 HP, 325 MS.
pub(super) fn ember_passive_vs_sven(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut e = Seat::rad(HeroId::EMBER_SPIRIT);
    if lvl > 1 {
        e = e.level(lvl);
    }
    if !skills.is_empty() {
        e = e.skills(skills);
    }
    TestServer::arena([e, Seat::dire(HeroId::SVEN).east(dx)])
        .passive()
        .build()
}

/// Exact Magical damage taken by L1 Sven (`27%` MR, keep `73/100`), rounded.
pub(super) const fn sven_l1_magic(raw: i32) -> i32 {
    (raw * 73 + 50) / 100
}

// =============================================================================
// Section A: Base Stats, Level Growth, L10R +12 Damage, & Immolation Innate
// =============================================================================

#[test]
fn ember_spirit_base_stats_level_growth_and_l10r_damage_talent() {
    // L1 Ember Spirit (Dota 7.42a build 7029):
    // AGI primary: STR 21 (+2.5), AGI 21 (+3.2), INT 20 (+2.2), base armor 0, MS 295.
    // HP = 200 + 21*20 = 620, Mana = 75 + 20*12 = 315, Armor = 21/6 = 7/2 (3.5 exact!).
    // Attack damage = 30..34 + 21 = 51..55 -> avg 53.
    let (mut s, [ember, _sven]) = ember_passive_vs_sven(1, &[], 500);
    s.observe(ember).max_hp.assert_eq(620);
    s.observe(ember).max_mana.assert_eq(315);
    s.observe(ember)
        .armor
        .assert_ratio(7, 2, "L1 Ember exact 3.5 armor");
    s.observe(ember).move_speed.assert_eq(fx(295));
    s.observe(ember).attack_damage.assert_eq(53);

    // L10 (+9 levels): STR = floor(21 + 22.5) = 43 -> HP 1060,
    // AGI = floor(21 + 28.8) = 49 -> avg dmg = 32 + 49 = 81, INT = floor(20 + 19.8) = 39 -> Mana 543.
    s.hero(ember).level(10);
    s.advance(100.ms());
    s.observe(ember).max_hp.assert_eq(1060);
    s.observe(ember).max_mana.assert_eq(543);
    s.observe(ember).attack_damage.assert_eq(81);

    // L10R TalentSlot::of::<1>() (`special_bonus_attack_damage_12`, +12 damage -> 93)!
    s.hero(ember).talent(TalentSlot::of::<1>());
    s.advance(100.ms());
    s.observe(ember).attack_damage.assert_eq(93);
}

#[test]
fn ember_spirit_immolation_innate_level_probe() {
    // Check whether innate Immolation reports ability level == 1 on live Dota 7029 vs dotaoss!
    let (mut s, [ember, sven]) = ember_passive_vs_sven(1, &[], 150);
    let m = s.checkpoint();
    s.advance(1.2.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::IMMOLATION)
        .assert_in(Interval::data(
            "L1 Immolation active control (~8 Magical over 1s)",
            5..=14,
        ));
    s.observe(ember).ability(Ab::IMMOLATION).level.assert_eq(1);
}

#[test]
#[ignore = "pv3 RED: Q16.16 truncates the 3.2 AGI gain below float32 3.2000000477 (live Dota 7029 L11: 85, dotaoss: 84)"]
fn ember_spirit_l11_exact_agility_growth_attack_damage() {
    // Control: L10 (21 + 9*3.2 = 49.8 -> 49 AGI -> 81 dmg) matches in both engines.
    // L11 (+10 levels): AGI = 21 + 32.0 = 53.0 exact -> avg dmg = 32 + 53 = 85.
    // Live Dota 7029 accumulates f32(3.2) = 3.2000000477 (above 3.2) per level -> 53.0000005 AGI -> 85
    // (captured 83..87); dotaoss's truncated Q16.16 gain gives 52.9999 -> 52 AGI -> 84.
    // NOTE: the oracle reads `attack_damage` with +-1 slack, so only the logged `act` separates
    // 85 from 84 on Dota.
    let (mut s, [ember, _sven]) = ember_passive_vs_sven(1, &[], 500);
    s.hero(ember).level(10);
    s.advance(100.ms());
    s.observe(ember).attack_damage.assert_eq(81);

    s.hero(ember).level(11);
    s.advance(100.ms());
    s.observe(ember).attack_damage.assert_eq(85);
}

#[test]
fn immolation_innate_timeline_range_break_gleipnir_and_shard_remnant() {
    // 1. Immolation innate: `10 + hero_level` DPS (L10 = 20 DPS -> 14.6 post-MR DPS on L1 Sven),
    //    200u radius, 0.2s tick interval, Break disables Ember's burn, out-of-range takes 0!
    let (mut s, [ember, sven]) = ember_passive_vs_sven(10, &[], 150);
    s.hero(sven).item(ItemId::HEART);
    s.advance(100.ms());

    // Timeline (3 reads: 1s, 2s, 3s): ~15, ~29, ~44 Magical damage!
    let m = s.checkpoint();
    s.advance(1.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::IMMOLATION)
        .assert_in(Interval::data("L10 Immolation 1.0s (~15 Magical)", 11..=19));
    s.advance(1.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::IMMOLATION)
        .assert_in(Interval::data("L10 Immolation 2.0s (~29 Magical)", 24..=35));
    s.advance(1.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::IMMOLATION)
        .assert_in(Interval::data("L10 Immolation 3.0s (~44 Magical)", 38..=50));

    // Move Sven outside 200u (east(280)): 0 damage!
    s.hero(sven).at(arena_east(280));
    s.advance(200.ms());
    let m_out = s.checkpoint();
    s.advance(1.s());
    s.observe_damage_since(m_out, sven)
        .by_ability(Ab::IMMOLATION)
        .assert_eq(0);

    // Move Sven back to east(150), Break Ember -> 0 Immolation damage while Broken!
    s.hero(sven).at(arena_east(150));
    s.hero(ember).break_passives(3.s());
    s.advance(250.ms());
    let m_brk = s.checkpoint();
    s.advance(1.2.s());
    s.observe_damage_since(m_brk, sven)
        .by_ability(Ab::IMMOLATION)
        .assert_eq(0);

    // 2. Aghanim's Shard: +10 DPS (`10 + 12 + 10 = 32` DPS at L12 -> 23.4 post-MR DPS) & +150 radius (350u);
    //    Fire Remnant does NOT burn while traveling in flight, DOES burn once arrived (even while Ember is Broken)!
    let (mut s2, [ember2, sven2]) = ember_passive_vs_sven(12, &[(Ab::FIRE_REMNANT, 1)], 700);
    s2.hero(ember2).shard();
    s2.hero(sven2).item(ItemId::HEART);
    s2.advance(100.ms());

    // Send remnant past Sven at east(700) to east(1350): remnant travels at 2.5 * 295 = 737.5 u/s (~1.83s flight);
    // at 1.2s remnant has passed east(700) without burning Sven in flight!
    let m_fly = s2.checkpoint();
    s2.hero(ember2)
        .cast_on(Ab::FIRE_REMNANT, arena_east(1350))
        .until_cast();
    s2.advance(1.2.s());
    s2.observe_damage_since(m_fly, sven2)
        .by_ability(Ab::IMMOLATION)
        .assert_eq(0);

    // Now send remnant directly to east(1000) (300u from Sven at east(700), inside 350u Shard radius!)
    // while Ember is Broken -> once arrived (~1.4s), remnant burns Sven with Immolation (~23/s -> ~47 over 2s)!
    s2.hero(ember2)
        .break_passives(6.s())
        .cast_on(Ab::FIRE_REMNANT, arena_east(1000))
        .until_cast();
    s2.advance(1.5.s());
    let m_arr = s2.checkpoint();
    s2.advance(2.s());
    s2.observe_damage_since(m_arr, sven2)
        .by_ability(Ab::IMMOLATION)
        .assert_in(Interval::data(
            "Shard arrived remnant Immolation 32 DPS at 300u (~47 over 2s)",
            36..=58,
        ));
}

#[test]
fn immolation_burns_invisible_enemy_within_aura_radius() {
    // Verify Immolation innate aura (175u) burns an invisible enemy hero standing within 175u!
    let (mut s, [_ember, nyx]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT).level(7),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(100)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.advance(100.ms());
    let m = s.checkpoint();
    s.advance(1.9.s());
    // L7 Ember Immolation = 15 + 6 = 21 DPS -> ~30 Magical over 1.9s on Nyx in both engines!
    s.observe_damage_since(m, nyx)
        .by_ability(Ab::IMMOLATION)
        .assert_in(Interval::data(
            "Immolation burns invisible Nyx within 200u (~30)",
            26..=34,
        ));
}

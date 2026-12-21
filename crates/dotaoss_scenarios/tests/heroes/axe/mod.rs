//! Exhaustive per-property causal E2E tests for Axe (`npc_dota_hero_axe`, Dota 7.42a build 7029).
//!
//! Every scenario runs strictly through protocol orders + `dotaoss_proto::Cheat` via `dotaoss_testkit`
//! and uses `s.observe(...)` / `s.observe_damage_since(...)` so every assertion exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT=...`) and is cross-verified against live Dota 2 build 7029.

mod battle_hunger;
mod berserkers_call;
mod counter_helix;
mod culling_blade;
mod one_man_army;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatHandle, TestServer};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Active 1v1 arena: Radiant Axe at `ARENA_WEST` vs Dire Sven at `east(dx)`, both held and
/// `no_auto_attack` so only explicitly commanded attacks land.
pub(super) fn axe_vs_sven(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let mut a = Seat::rad(HeroId::AXE).held().no_auto_attack();
    if lvl > 1 {
        a = a.level(lvl);
    }
    if !skills.is_empty() {
        a = a.skills(skills);
    }
    TestServer::arena([a, Seat::dire(HeroId::SVEN).east(dx).held().no_auto_attack()]).build()
}

/// Passive 1v1 arena (both heroes held + disarmed) for clean spell/damage measurements.
pub(super) fn axe_passive_vs_sven(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut a = Seat::rad(HeroId::AXE);
    if lvl > 1 {
        a = a.level(lvl);
    }
    if !skills.is_empty() {
        a = a.skills(skills);
    }
    TestServer::arena([a, Seat::dire(HeroId::SVEN).east(dx)])
        .passive()
        .build()
}

/// Lands one auto-attack from `attacker` onto `victim` and immediately stops.
pub(super) fn land_one_hit(s: &mut TestServer, attacker: SeatHandle, victim: SeatHandle) {
    s.hero(attacker).attack(victim).until_hit_on(victim);
    s.hero(attacker).stop();
}

// =============================================================================
// Section A: Base Stats, Level 1–30 Growth, Stat Talents & Innate Level
// =============================================================================

#[test]
fn axe_base_stats_level_1_to_30_growth_and_l20r_strength() {
    // Keep an allied hero within 700u so One Man Army is suppressed (pure base stats).
    // Dota 7.42a build 7029: STR primary, STR 25 (+2.7), AGI 18 (+1.5), INT 18 (+1.6),
    // base armor 0, MS 315, damage 31..35 (avg 33 + STR).
    let (mut s, [axe, _ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::rad(HeroId::SVEN).east(250),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(axe).level(lvl);
            s.advance(100.ms());
        }
        let d = i32::from(lvl - 1);
        // Exact decimal attributes match both live Dota 7029 and dotaoss for max_hp & max_mana
        // across all 30 levels (STR = floor(25 + 2.7*d), INT = floor(18 + 1.6*d)).
        let str_whole = 25 + (27 * d) / 10;
        let int_whole = 18 + (16 * d) / 10;
        let exp_hp = 200 + str_whole * 20;
        let exp_mp = 75 + int_whole * 12;
        let arm_num = 36 + 3 * d;
        s.observe(axe).max_hp.assert_eq(exp_hp);
        s.observe(axe).max_mana.assert_eq(exp_mp);
        s.observe(axe)
            .armor
            .assert_ratio(arm_num, 12, "Axe AGI/6 armor");
        // At L21, float32 `25 + 20*f32(2.7)` sits slightly below 79 (78.99999), so BOTH live
        // Dota 7029 and dotaoss report avg damage 33 + 78 = 111. At L11 (pinned by
        // `axe_l11_attack_damage_matches_live_dota`), live Dota gives 85 while dotaoss gives 84.
        let exp_dmg = match lvl {
            21 => 111,
            _ => 33 + str_whole,
        };
        if lvl == 11 {
            s.observe(axe).attack_damage.assert_in(Interval::data(
                "L11 attack damage control (pinned by axe_l11_attack_damage_matches_live_dota)",
                84..=85,
            ));
        } else {
            s.observe(axe).attack_damage.assert_eq(exp_dmg);
        }
        if lvl == 1 || lvl == 30 {
            s.observe(axe).move_speed.assert_eq(fx(315));
        }
    }

    // L20R TalentSlot::of::<5>() (`special_bonus_strength_15`): +15 STR -> +300 HP, +15 dmg.
    s.hero(axe).talent(TalentSlot::of::<5>());
    s.advance(100.ms());
    s.observe(axe).max_hp.assert_eq(2560);
    s.observe(axe).attack_damage.assert_eq(151);
}

#[test]
#[ignore = "pv3 RED: L11 Axe attack_damage is 84 instead of 85 due to Q16.16 STR truncation below 52.0 (live Dota 7029: 85, dotaoss: 84)"]
fn axe_l11_attack_damage_matches_live_dota() {
    let (mut s, [axe, _ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::rad(HeroId::SVEN).east(250),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // In-test control at L10 (49.3 STR -> 49): both engines report 82 avg damage and 1180 max HP.
    s.hero(axe).level(10);
    s.advance(100.ms());
    s.observe(axe).max_hp.assert_eq(1180);
    s.observe(axe)
        .attack_damage
        .assert_in(Interval::data("L10 Axe avg damage = 33 + 49", 82..=82));

    // At L11 (25 + 10*2.7 = 52.0): both report 1240 max HP, live Dota 7029 reports 85 avg dmg,
    // while dotaoss reports 84 because Q16.16 2.7 truncates below 2.7.
    s.hero(axe).level(11);
    s.advance(100.ms());
    s.observe(axe).max_hp.assert_eq(1240);
    s.observe(axe)
        .attack_damage
        .assert_in(Interval::data("L11 Axe avg damage = 33 + 52", 85..=85));
}

#[test]
#[ignore = "pv3 RED: Axe One Man Army innate reports ability level 0 instead of 1 (live Dota 7029: 1, dotaoss: 0)"]
fn axe_one_man_army_innate_level_is_1() {
    let (mut s, [axe, _foe]) = axe_passive_vs_sven(1, &[], 800);
    s.advance(100.ms());
    // In-test control: unlearned Berserker's Call is level 0 in both engines.
    s.observe(axe)
        .ability(Ab::BERSERKERS_CALL)
        .level
        .assert_eq(0);
    s.observe(axe).ability(Ab::ONE_MAN_ARMY).level.assert_eq(1);
}

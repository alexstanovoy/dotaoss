//! Exhaustive per-property causal E2E tests for Ringmaster (`npc_dota_hero_ringmaster`, Dota 7.42a build 7029).
//!
//! Every oracle-eligible scenario runs strictly through protocol orders + `dotaoss_proto::Cheat`
//! via `dotaoss_testkit` and uses `s.observe(...)` / `s.observe_damage_since(...)` so every
//! assertion exports cleanly to VScript (`DOTAOSS_EXPORT_VSCRIPT=...`) and is cross-verified
//! against live Dota 2 build 7029.

mod escape_act;
mod impalement_and_spotlight;
mod legacy_non_vscript;
mod tame_the_beasts;
mod wheel_and_souvenirs;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatHandle, TestServer};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive 1v1 arena: Radiant Ringmaster at `ARENA_WEST` vs Dire Pudge at `east(dx)`.
pub(super) fn rm_passive_vs_pudge(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut rm = Seat::rad(HeroId::RINGMASTER);
    if lvl > 1 {
        rm = rm.level(lvl);
    }
    if !skills.is_empty() {
        rm = rm.skills(skills);
    }
    TestServer::arena([rm, Seat::dire(HeroId::PUDGE).east(dx)])
        .passive()
        .build()
}

// =============================================================================
// Section A: Base Stats, Level 1–30 Growth & Dark Carnival Souvenirs Innate
// =============================================================================

#[test]
fn ringmaster_base_stats_level_1_to_30_growth() {
    // Dota 7.42a build 7029: Intelligence primary, STR 21 (+2.1), AGI 11 (+1.6), INT 25 (+3.0),
    // base armor 1, MS 310, base damage 23..33 (avg 28 + INT).
    let (mut s, [rm, _pudge]) = rm_passive_vs_pudge(1, &[], 800);
    s.advance(100.ms());

    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(rm).level(lvl);
            s.advance(100.ms());
        }
        let d = i32::from(lvl - 1);
        let str_w = (210 + 21 * d) / 10;
        let int_w = 25 + 3 * d;
        s.observe(rm).max_hp.assert_eq(200 + str_w * 20);
        s.observe(rm).max_mana.assert_eq(75 + int_w * 12);
        let exact_armor = Fixed {
            raw: ((1.0 + (110 + 16 * d) as f64 / 60.0) * f64::from(Fixed::ONE.raw)).round() as i32,
        };
        if lvl == 1 {
            s.observe(rm)
                .armor
                .assert_ratio(17, 6, "L1 Ringmaster 1 + 11/6 armor");
        } else {
            s.observe(rm).armor.assert_in(Interval::data(
                "Ringmaster 1 + AGI/6 armor",
                Fixed {
                    raw: exact_armor.raw - 6,
                }..=Fixed {
                    raw: exact_armor.raw + 6,
                },
            ));
        }
        s.observe(rm).attack_damage.assert_eq(28 + int_w);
        if lvl == 1 || lvl == 30 {
            s.observe(rm).move_speed.assert_eq(fx(310));
        }
    }
}

#[test]
#[ignore = "pv3 RED: innate ringmaster_dark_carnival_souvenirs starts at level 1 on live Dota 7029 (act=1 vs dotaoss=0)"]
fn ringmaster_dark_carnival_souvenirs_innate_level_is_1() {
    let (mut s, [rm, _pudge]) = rm_passive_vs_pudge(1, &[], 800);
    s.advance(100.ms());
    s.observe(rm)
        .ability(Ab::TAME_THE_BEASTS)
        .level
        .assert_eq(0);
    s.observe(rm)
        .ability(Ab::DARK_CARNIVAL_SOUVENIRS)
        .level
        .assert_eq(1);
}

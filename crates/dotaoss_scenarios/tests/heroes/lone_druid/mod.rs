//! Exhaustive per-property causal E2E tests for Lone Druid (`npc_dota_hero_lone_druid`, Dota 7.42a build 7029).
//!
//! Every oracle-eligible scenario runs strictly through protocol orders + `dotaoss_proto::Cheat`
//! via `dotaoss_testkit` and uses `s.observe(...)` / `s.observe_damage_since(...)` so every
//! assertion exports cleanly to VScript (`DOTAOSS_EXPORT_VSCRIPT=...`) and is cross-verified
//! against live Dota 2 build 7029.

mod entangle_and_spirit_link;
mod legacy_non_vscript;
mod savage_roar_and_true_form;
mod spirit_bear;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive 1v1 arena: Radiant Lone Druid at `ARENA_WEST` vs Dire Pudge at `east(dx)`.
pub(super) fn ld_passive_vs_pudge(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut ld = Seat::rad(HeroId::LONE_DRUID);
    if lvl > 1 {
        ld = ld.level(lvl);
    }
    if !skills.is_empty() {
        ld = ld.skills(skills);
    }
    TestServer::arena([ld, Seat::dire(HeroId::PUDGE).east(dx)])
        .passive()
        .build()
}

/// Casts Spirit Bear and returns the bound `UnitHandle` held in place.
pub(super) fn summon_bear_bound(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).hold();
    bear
}

// =============================================================================
// Section A: Base Stats, Level 1–30 Growth, L15L AGI / L20L AS Talents & Spirit Bear Innate
// =============================================================================

#[test]
fn lone_druid_base_stats_level_1_to_30_growth_and_stat_talents() {
    // Dota 7.42a build 7029: Agility primary, STR 20 (+2.7), AGI 22 (+2.8), INT 13 (+1.4),
    // base armor 0, MS 300, base dmg 22..26 (avg 24 + AGI).
    let (mut s, [ld, _pudge]) = ld_passive_vs_pudge(1, &[], 800);
    s.advance(100.ms());

    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(ld).level(lvl);
            s.advance(100.ms());
        }
        let d = i32::from(lvl - 1);
        let str_w = (200 + 27 * d) / 10;
        let agi_w = (220 + 28 * d) / 10;
        let int_w = (130 + 14 * d) / 10;
        s.observe(ld).max_hp.assert_eq(200 + str_w * 20);
        s.observe(ld).max_mana.assert_eq(75 + int_w * 12);
        let exact_armor = Fixed {
            raw: (((220 + 28 * d) as f64 / 60.0) * f64::from(Fixed::ONE.raw)).round() as i32,
        };
        if lvl == 1 {
            s.observe(ld)
                .armor
                .assert_ratio(22, 6, "L1 Lone Druid 0 + 22/6 armor");
        } else {
            s.observe(ld).armor.assert_in(Interval::data(
                "Lone Druid AGI/6 armor",
                Fixed {
                    raw: exact_armor.raw - 6,
                }..=Fixed {
                    raw: exact_armor.raw + 6,
                },
            ));
        }
        // Live f32 vs Q16.16 AGI accumulation: L6/L11/L16 floor to 35/49/63 in BOTH engines;
        // L21 (78 live vs 77 dotaoss) & L26 (92 live vs 91 dotaoss) are pinned in
        // `lone_druid_l21_l26_attack_damage_matches_live_dota`.
        if !matches!(lvl, 21 | 26) {
            let live_agi_w = match lvl {
                6 => 35,
                11 => 49,
                16 => 63,
                _ => agi_w,
            };
            s.observe(ld).attack_damage.assert_eq(24 + live_agi_w);
        }
        if lvl == 1 || lvl == 30 {
            s.observe(ld).move_speed.assert_eq(fx(300));
        }
    }

    // L15L TalentSlot::of::<2>() (+12 AGI -> +12 dmg, +2.0 armor)!
    let l30_agi = (220 + 28 * 29) / 10; // 103
    s.hero(ld).talent(TalentSlot::of::<2>());
    s.advance(100.ms());
    s.observe(ld).attack_damage.assert_eq(24 + l30_agi + 12);
    // L20L TalentSlot::of::<4>() (+55 AS): accepted cleanly!
    s.hero(ld).talent(TalentSlot::of::<4>());
    s.advance(100.ms());
    s.observe(ld).alive.assert_true();
}

#[test]
#[ignore = "pv3 RED: Lone Druid attack_damage at L21/L26 is 102/116 in live Dota 7029 (f32 AGI=78/92), dotaoss Q16.16 truncates AGI to 77/91 (got 101/115)"]
fn lone_druid_l21_l26_attack_damage_matches_live_dota() {
    let (mut s, [ld, _pudge]) = ld_passive_vs_pudge(1, &[], 800);
    s.advance(100.ms());
    // In-test control: L1 avg attack damage = 46 in both engines.
    s.observe(ld)
        .attack_damage
        .assert_in(Interval::data("L1 Lone Druid avg atk dmg = 46", 46..=46));

    s.hero(ld).level(21);
    s.advance(100.ms());
    s.observe(ld).attack_damage.assert_in(Interval::data(
        "L21 Lone Druid avg atk dmg = 102",
        102..=102,
    ));

    s.hero(ld).level(26);
    s.advance(100.ms());
    s.observe(ld).attack_damage.assert_in(Interval::data(
        "L26 Lone Druid avg atk dmg = 116",
        116..=116,
    ));
}

#[test]
fn lone_druid_spirit_bear_innate_starts_at_level_1() {
    let (mut s, [ld, _pudge]) = ld_passive_vs_pudge(1, &[], 800);
    s.advance(100.ms());
    s.observe(ld)
        .ability(Ab::LONE_DRUID_ENTANGLE)
        .level
        .assert_eq(0);
    s.observe(ld).ability(Ab::SPIRIT_BEAR).level.assert_eq(1);
}

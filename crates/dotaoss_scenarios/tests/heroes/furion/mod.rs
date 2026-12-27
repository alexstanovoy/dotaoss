//! Exhaustive per-property causal E2E tests for Nature's Prophet (`npc_dota_hero_furion`, Dota 7.42a build 7029).
//!
//! Every oracle-eligible scenario runs strictly through protocol orders + `dotaoss_proto::Cheat`
//! via `dotaoss_testkit` and uses `s.observe(...)` / `s.observe_damage_since(...)` so every
//! assertion exports cleanly to VScript (`DOTAOSS_EXPORT_VSCRIPT=...`) and is cross-verified
//! against live Dota 2 build 7029.

mod dotaoss_only;
mod legacy_non_vscript;
mod sprout;
mod teleportation_and_force_of_nature;
mod wrath_of_nature;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east,
};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive 1v1 arena: Radiant Furion at `ARENA_WEST` vs Dire Pudge at `east(dx)`.
pub(super) fn furion_passive_vs_pudge(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut f = Seat::rad(HeroId::FURION);
    if lvl > 1 {
        f = f.level(lvl);
    }
    if !skills.is_empty() {
        f = f.skills(skills);
    }
    TestServer::arena([f, Seat::dire(HeroId::PUDGE).east(dx)])
        .passive()
        .build()
}

// =============================================================================
// Section A: Base Stats, Level 1–30 Growth, L15L HP Talent & Spirit of the Forest Innate
// =============================================================================

#[test]
fn furion_base_stats_level_1_to_30_growth_and_l15l_hp_talent() {
    // Dota 7.42a build 7029: Universal (+0.45 dmg/attr), STR 19 (+2.6), AGI 14 (+2.6),
    // INT 22 (+3.5), base armor 0, MS 295, base damage 20..26 (avg 23), attack_range 600.
    let (mut s, [np, _pudge]) = furion_passive_vs_pudge(1, &[], 800);
    s.advance(100.ms());

    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(np).level(lvl);
            s.advance(100.ms());
        }
        let d = i32::from(lvl - 1);
        // Exact tenths: STR = 190 + 26*d, AGI = 140 + 26*d, INT = 220 + 35*d.
        let str_w = (190 + 26 * d) / 10;
        let int_w = (220 + 35 * d) / 10;
        s.observe(np).max_hp.assert_eq(200 + str_w * 20);
        s.observe(np).max_mana.assert_eq(75 + int_w * 12);
        let exact_armor = Fixed {
            raw: (((140 + 26 * d) as f64 / 60.0) * f64::from(Fixed::ONE.raw)).round() as i32,
        };
        if lvl == 1 {
            s.observe(np)
                .armor
                .assert_ratio(14, 6, "L1 Furion 0 + 14/6 armor");
        } else {
            s.observe(np).armor.assert_in(Interval::data(
                "Furion AGI/6 armor",
                Fixed {
                    raw: exact_armor.raw - 6,
                }..=Fixed {
                    raw: exact_armor.raw + 6,
                },
            ));
        }
        // Dota is wrong at L21: its 32-bit sum of the gains falls just short of 229 whole points.
        let bonus = (550 + 87 * d) / 10 * 45 / 100;
        s.observe(np).attack_damage.assert_eq(23 + bonus);
        if lvl == 1 || lvl == 30 {
            s.observe(np).move_speed.assert_eq(fx(295));
        }
    }

    // L15L TalentSlot::of::<2>() (`special_bonus_hp_300`): +300 max HP (L30 STR 94 -> 2080 + 300 = 2380).
    s.hero(np).talent(TalentSlot::of::<2>());
    s.advance(100.ms());
    s.observe(np).max_hp.assert_eq(2080 + 300);
}

#[test]
fn furion_universal_attack_damage_matches_live_dota() {
    let (mut s, [np, _pudge]) = furion_passive_vs_pudge(1, &[], 800);
    s.advance(100.ms());
    // In-test control: L1 avg attack damage = 47 in both engines.
    s.observe(np)
        .attack_damage
        .assert_in(Interval::data("L1 Furion avg atk dmg = 47", 47..=47));

    for (lvl, expected) in [(8u8, 74), (9, 78), (18, 113), (19, 117), (21, 126)] {
        s.hero(np).level(lvl);
        s.advance(100.ms());
        // The exact sum at L21 is 229: 23 + floor(0.45 * 229) = 126.
        let mut damage = s.observe(np).attack_damage;
        if lvl == 21 {
            damage = damage.expect_dota_bug(
                "dota-742a-7029-float32-attribute-growth",
                "Dota is wrong: its float32 strength and agility end at 70.9999771 and 65.9999847 and leave the sum a point short (live 125)",
            );
        }
        damage.assert_in(Interval::data(
            "Furion live universal avg atk dmg",
            expected..=expected,
        ));
    }
}

#[test]
fn furion_spirit_of_the_forest_innate_level_is_1() {
    let (mut s, [np, _pudge]) = furion_passive_vs_pudge(1, &[], 800);
    s.advance(100.ms());
    // In-test control: unlearned active skill Sprout is level 0 in both engines.
    s.observe(np).ability(Ab::SPROUT).level.assert_eq(0);
    s.observe(np)
        .ability(Ab::SPIRIT_OF_THE_FOREST)
        .level
        .assert_eq(1);
}

#[test]
fn spirit_of_the_forest_counts_trees_around_target_and_respects_break() {
    // L10 Furion base dmg 79..85 vs RANGED L1 Lion (armor 3, zero melee block) = 67..=72 with no trees.
    // The east(550) spot is not tree-free: map trees within Spirit of the Forest's 400 radius already
    // bonus the "bare" hit in both engines (live 74 at batch 1 and 71..=77 over 5 batch-15 runs;
    // dotaoss 74). With 8 Sprout trees around the target (+16% base dmg) -> vs Lion = 79..89!
    let (mut s, [np, lion]) = TestServer::arena([
        Seat::rad(HeroId::FURION).level(10).learn(Ab::SPROUT, 1),
        Seat::dire(HeroId::LION)
            .east(550)
            .item(dotaoss_proto::ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Bare control (0 trees near either hero):
    let m_bare = s.checkpoint();
    s.hero(np).attack(lion).until_hit().hold();
    s.observe_damage_since(m_bare, lion)
        .by_attack()
        .assert_in(Interval::data("Bare hit on Lion (0 trees)", 67..=76));

    // 2. 8 Sprout trees around Furion (caster, 550u from Lion): 0% bonus!
    s.hero(np).cast_on(Ab::SPROUT, ARENA_WEST).until_cast();
    s.advance(500.ms());
    let m_self = s.checkpoint();
    s.hero(np).attack(lion).until_hit().hold();
    s.observe_damage_since(m_self, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Hit with 8 Sprout trees around Furion (no bonus)",
            67..=76,
        ));
    s.advance(2.5.s());

    // 3. 8 Sprout trees around Lion (target): +16% base dmg; Break suppresses it!
    s.hero(np).refresh_hero(true, true);
    s.hero(np).cast_on(Ab::SPROUT, arena_east(550)).until_cast();
    s.advance(300.ms());
    let m_tgt = s.checkpoint();
    s.hero(np).attack(lion).until_hit().hold();
    s.observe_damage_since(m_tgt, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Hit with 8 Sprout trees around Lion (+16%)",
            78..=89,
        ));

    s.hero(np).break_passives(3.s());
    s.advance(100.ms());
    s.observe(np).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(np).attack(lion).until_hit().hold();
    s.observe_damage_since(m_brk, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Broken Furion loses Spirit of the Forest bonus",
            67..=76,
        ));
    // Wait for Sprout temp trees to expire (assertion after advance prevents exporter trimming!).
    s.advance(2.6.s());
    s.observe(np).alive.assert_true();
}

/// Live 7029 (`P28`–`P39`): Nature's Prophet Curse of the Oldgrowth (`5.0s` DoT) ignores Status
/// Resistance (`furion/definition.rs` omits `.with_fixed_duration()`).
#[test]
#[ignore = "pv3 RED: R4-069 Nature's Prophet Curse of the Oldgrowth duration is shortened by Status Resistance (furion/definition.rs)"]
fn curse_of_the_forest_ignores_status_resistance() {
    use dotaoss_proto::{EffectId as Ef, ItemId};

    let (mut s, [np, foe]) = TestServer::arena([
        Seat::rad(HeroId::FURION).level(10).shard(),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(10)
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(np).attack(foe).until_hit_on(foe);
    s.hero(np).stop();
    s.observe(foe)
        .has_effect(Ef::CURSE_OF_THE_FOREST)
        .assert_true();
    // 5.0s fixed duration: at +4.55s (> 4.20s SR-cut), Curse must still be active!
    s.advance(4.55.s());
    s.observe(foe)
        .has_effect(Ef::CURSE_OF_THE_FOREST)
        .assert_true();
}

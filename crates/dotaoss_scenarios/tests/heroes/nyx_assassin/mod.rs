//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Nyx Assassin (`npc_dota_hero_nyx_assassin`).
//!
//! Covers:
//! - Base stats (Universal 0.45x all-stats scaling), L1/L11/L25 growth, L25L (+80 AGI),
//!   Innate Scarab Metabolism (`nyx_assassin_scarab_metabolism`: OOC regen & `5+lvl` MS,
//!   3s combat break on hero & lane creep damage, Break suppression, L25R no-break + 2x, Burrow 3x).
//! - Q — Impale (`nyx_assassin_impale`): ranks 1..4 mana/CD/dmg/stun, L10L/L20L talents, Kaya,
//!   BKB reduced dmg + dormant stun wakeup, Strong vs Basic dispel, SnY SR, Gleipnir width, line multi-hit & invis.
//! - W — Mind Flare (`nyx_assassin_jolt`): ranks 1..4 mana/CD/max-mana dmg/mana burn, L15L -2s CD,
//!   0-current-mana target, Linken's Sphere, Lotus Orb reflection, BKB interaction.
//! - E — Spiked Carapace (`nyx_assassin_spiked_carapace`) & Scepter Burrow / Unburrow (`nyx_assassin_burrow`):
//!   ranks 1..4 mana/CD/stun/140% reflect, L10R +25% reflect, L20R +0.6s stun, negates 1st hit per hero only,
//!   keeps Vendetta, preserves barrier, ignores lane creep, Burrow invis/40% DR/+400 range/25% CDR/350 AoE Carapace.
//! - R — Vendetta (`nyx_assassin_vendetta`): ranks 1..3 mana/CD/MS/Pure dmg/4s Break/+75 attack range,
//!   L15R +50 dmg, pierces BKB, Shard -10s CD & 550 MS under slow/Hex, spell/item cast breaks without proc.

mod carapace_burrow;
mod impale;
mod mind_flare;
mod vendetta;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east,
};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn nyx_passive_vs(
    lvl: u8,
    skills: &[(Ab, u8)],
    foe: HeroId,
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN).level(lvl).skills(skills),
        Seat::dire(foe).east(dx).item(ItemId::HEART),
    ])
    .passive()
    .build()
}

#[test]
fn nyx_base_stats_universal_growth_and_l25l_agility_talent() {
    // Base stats (Dota 7.42a build 7029, Universal 0.45 * (STR+AGI+INT)):
    // STR 17 (+2.7), AGI 18 (+2.9), INT 21 (+2.6) -> sum 56, 0.45*56 = 25.2, base 26..30 (avg 28) -> avg 53!
    // Armor = 1 + 18/6 = 4.0, HP = 200 + 17*20? (540), Mana = 75 + 21*12 = 327, MS = 310 + 6 (L1 Scarab) = 316!
    let (mut s, [nyx, _sven]) = nyx_passive_vs(1, &[], HeroId::SVEN, 1200);
    s.advance(100.ms());
    s.observe(nyx).max_hp.assert_eq(540);
    s.observe(nyx).max_mana.assert_eq(327);
    s.observe(nyx).armor.assert_eq(fx(4));
    s.observe(nyx).move_speed.assert_eq(fx(316));
    s.observe(nyx).attack_damage.assert_eq(53);

    // Level 25 + L25L TalentSlot::of::<6>() (+80 AGI -> +36 universal dmg, +13.33 armor)!
    // L25 attrs: STR 17+24*2.7=81.8, AGI 18+24*2.9=87.6, INT 21+24*2.6=83.4 -> sum ~252.8 -> 0.45*252.8 = 113.76 -> avg ~141!
    // +80 AGI -> sum ~332.8 -> 0.45*332.8 = 149.76 -> avg ~177 (+36)!
    s.hero(nyx).level(25);
    s.advance(100.ms());
    s.observe(nyx).attack_damage.assert_in(Interval::data(
        "L25 Universal Nyx avg attack damage (~141)",
        140..=142,
    ));
    s.hero(nyx).talent(TalentSlot::of::<6>());
    s.advance(100.ms());
    s.observe(nyx).attack_damage.assert_in(Interval::data(
        "L25 + L25L (+80 AGI) Universal Nyx avg attack damage (~177)",
        176..=178,
    ));
}

#[test]
fn nyx_l11_universal_growth_probe() {
    // L11: STR 17+10*2.7=44, AGI 18+10*2.9=47, INT 21+10*2.6=47 -> exact integer sum = 138!
    // 0.45 * 138 = 62.1, avg base 28 -> 90!
    let (mut s, [nyx, _sven]) = nyx_passive_vs(1, &[], HeroId::SVEN, 1200);
    s.observe(nyx).attack_damage.assert_eq(53);
    s.hero(nyx).level(11);
    s.advance(100.ms());
    s.observe(nyx).attack_damage.assert_eq(90);
}

#[test]
#[ignore = "pv3 RED: Scarab Metabolism innate reports level 0 instead of 1 (live Dota 7029: 1, dotaoss: 0)"]
fn nyx_scarab_metabolism_innate_level_is_1() {
    // Control: L1 Nyx max_hp == 540 and Scarab MS == 316 pass in both engines;
    // ability level for innate Scarab Metabolism is 1 in live Dota 7029 vs 0 in dotaoss.
    let (mut s, [nyx, _sven]) = nyx_passive_vs(1, &[], HeroId::SVEN, 1200);
    s.advance(100.ms());
    s.observe(nyx).move_speed.assert_eq(fx(316));
    s.observe(nyx)
        .ability(Ab::SCARAB_METABOLISM)
        .level
        .assert_eq(1);
}

#[test]
fn scarab_metabolism_dynamic_ms_combat_break_creep_hit_break_l25r_and_burrow_3x() {
    // 1. Dynamic MS by level (L1: 316, L10: 325, L25: 340), breaks for 3.0s on enemy hero Dagon,
    //    suppressed by Break, L25R TalentSlot::of::<7>() doubles MS (370) and never breaks on damage!
    let (mut s, [nyx, foe]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(10)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(500).item(ItemId::DAGON),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(nyx)
        .has_effect(Ef::NYX_SCARAB_METABOLISM)
        .assert_true();
    s.observe(nyx).move_speed.assert_eq(fx(325)); // 310 + (5 + 10) = 325

    // Enemy hero damage pauses Scarab Metabolism for 3.0s -> MS drops to 310, restores after 3.0s!
    s.hero(foe).use_item_on(ItemId::DAGON, nyx).until_cast();
    s.advance(150.ms());
    s.observe(nyx)
        .has_effect(Ef::NYX_SCARAB_METABOLISM)
        .assert_false();
    s.observe(nyx).move_speed.assert_eq(fx(310));
    s.advance(2.5.s()); // 2.65s < 3.0s -> still paused
    s.observe(nyx).move_speed.assert_eq(fx(310));
    s.advance(0.6.s()); // 3.25s > 3.0s -> restored!
    s.observe(nyx)
        .has_effect(Ef::NYX_SCARAB_METABOLISM)
        .assert_true();
    s.observe(nyx).move_speed.assert_eq(fx(325));

    // Break suppresses Scarab Metabolism!
    s.hero(nyx).break_passives(1.5.s());
    s.advance(150.ms());
    s.observe(nyx).move_speed.assert_eq(fx(310));
    s.advance(1.6.s());
    s.observe(nyx).move_speed.assert_eq(fx(325));

    // Level 25 -> 340 MS; L25R TalentSlot::of::<7>() -> 370 MS (2x) and NEVER breaks on enemy Dagon!
    s.hero(nyx).level(25);
    s.advance(100.ms());
    s.observe(nyx).move_speed.assert_eq(fx(340));
    s.hero(nyx).talent(TalentSlot::of::<7>());
    s.advance(100.ms());
    s.observe(nyx).move_speed.assert_eq(fx(370));
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON, nyx)
        .until_cast();
    s.advance(150.ms());
    s.observe(nyx)
        .has_effect(Ef::NYX_SCARAB_METABOLISM)
        .assert_true();
    s.observe(nyx).move_speed.assert_eq(fx(370));

    // 2. Enemy lane creep attack breaks Scarab Metabolism at L1! (2.5s = 3 swings beats 50% melee block.)
    let (mut s2, [nyx2, _axe]) = nyx_passive_vs(1, &[], HeroId::SVEN, 1200);
    s2.advance(100.ms());
    s2.observe(nyx2).move_speed.assert_eq(fx(316));
    let creep = s2.spawn_demo_melee_creep(nyx2, Team::Dire, arena_east(100));
    s2.unit(creep).attack(nyx2);
    s2.advance(2.5.s());
    s2.observe(nyx2).move_speed.assert_eq(fx(310));

    // 3. Burrow Scepter gives 3x Scarab Metabolism HP regen (measure actual HP recovered over 4s from 500 HP):
    //    L25 Nyx max_hp = ~1836; base regen ~10.2/s; 3x Scarab (1.05%/s) = +19.3/s -> ~29.5/s (~118 HP over 4s);
    //    taking L25R while Burrowed stays 3x (NOT 6x, which would be ~195 HP over 4s)!
    let (mut s3, [nyx3, _sven3]) = nyx_passive_vs(25, &[], HeroId::SVEN, 1200);
    s3.hero(nyx3).scepter().cast(Ab::BURROW).until_cast();
    s3.hero(nyx3).set_vitals(Some(500), None);
    s3.advance(4.s());
    s3.observe(nyx3).hp.assert_in(Interval::data(
        "Burrowed L25 Nyx 3x Scarab HP regen over 4s (~618 HP)",
        600..=645,
    ));
    s3.hero(nyx3)
        .talent(TalentSlot::of::<7>())
        .set_vitals(Some(500), None);
    s3.advance(4.s());
    s3.observe(nyx3).hp.assert_in(Interval::data(
        "Burrowed L25 + L25R stays 3x Scarab HP regen (~618 HP, not 6x ~695)",
        600..=645,
    ));
    let _ = ARENA_WEST;
}

#[test]
#[ignore = "pv3 RED: universal attack damage sums fractional attributes (live Dota 7029: L8 78 / L14 100, dotaoss: 79 / 101)"]
fn nyx_universal_attack_damage_matches_live_dota_per_level() {
    // Live Dota 7029 captured GetBaseDamageMin/Max: L1 51..55, L8 76..80, L14 98..102; dotaoss's
    // `0.45 * (STR + AGI + INT)` over Q16.16 fractions lands one point high at L8/L14/L20/L24/L30
    // and one low at L21. NOTE: the oracle reads `attack_damage` with +-1 whole-point slack, so only
    // the logged `act` (not the verdict) separates 78 from 79 on Dota.
    let (mut s, [nyx, _sven]) = nyx_passive_vs(1, &[], HeroId::SVEN, 1200);
    // Control: L1 (all attributes integral) is 53 in both engines.
    s.observe(nyx).attack_damage.assert_eq(53);
    s.hero(nyx).level(8);
    s.advance(100.ms());
    s.observe(nyx).attack_damage.assert_eq(78);
    s.hero(nyx).level(14);
    s.advance(100.ms());
    s.observe(nyx).attack_damage.assert_eq(100);
}

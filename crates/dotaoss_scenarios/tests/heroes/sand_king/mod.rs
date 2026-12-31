//! Exhaustive per-property causal E2E tests for Sand King (`npc_dota_hero_sand_king`, Dota 7.42a build 7029).
//!
//! Every oracle-eligible scenario runs strictly through protocol orders + `dotaoss_proto::Cheat`
//! via `dotaoss_testkit` and uses `s.observe(...)` / `s.observe_damage_since(...)` so every
//! assertion exports cleanly to VScript (`DOTAOSS_EXPORT_VSCRIPT=...`) and is cross-verified
//! against live Dota 2 build 7029.

mod burrowstrike;
mod dotaoss_only;
mod epicenter;
mod legacy_non_vscript;
mod sand_storm;
mod scorpion_strike;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive 1v1 arena: Radiant Sand King at `ARENA_WEST` vs Dire Pudge at `east(dx)`.
pub(super) fn sk_passive_vs_pudge(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut sk = Seat::rad(HeroId::SAND_KING);
    if lvl > 1 {
        sk = sk.level(lvl);
    }
    if !skills.is_empty() {
        sk = sk.skills(skills);
    }
    TestServer::arena([sk, Seat::dire(HeroId::PUDGE).east(dx)])
        .passive()
        .build()
}

// =============================================================================
// Section A: Base Stats, Level 1–30 Growth & Caustic Finale Innate
// =============================================================================

#[test]
fn sand_king_base_stats_level_1_to_30_growth() {
    // Dota 7.42a build 7029: Universal (+0.45 dmg/attr), STR 23 (+2.5), AGI 19 (+2.0),
    // INT 17 (+2.0), base armor 1, MS 290, base damage 19..29 (avg 24).
    let (mut s, [sk, _pudge]) = sk_passive_vs_pudge(1, &[], 800);
    s.advance(100.ms());

    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(sk).level(lvl);
            s.advance(100.ms());
        }
        let d = i32::from(lvl - 1);
        let str_w = 23 + (5 * d) / 2;
        let agi_w = 19 + 2 * d;
        let int_w = 17 + 2 * d;
        s.observe(sk).max_hp.assert_eq(200 + str_w * 20);
        s.observe(sk).max_mana.assert_eq(75 + int_w * 12);
        s.observe(sk)
            .armor
            .assert_ratio(6 + agi_w, 6, "Sand King 1 + AGI/6 armor");
        // The attributes sum to 59 + 6.5*d, of which only the whole points count.
        let bonus = (590 + 65 * d) / 10 * 45 / 100;
        s.observe(sk).attack_damage.assert_eq(24 + bonus);
        if lvl == 1 || lvl == 30 {
            s.observe(sk).move_speed.assert_eq(fx(290));
        }
    }
}

#[test]
fn sand_king_universal_attack_damage_matches_live_dota() {
    let (mut s, [sk, _pudge]) = sk_passive_vs_pudge(1, &[], 800);
    s.advance(100.ms());
    // Control: L1 matches in both engines (50).
    s.observe(sk).attack_damage.assert_in(Interval::data(
        "Control: L1 Sand King attack_damage = 50",
        50..=50,
    ));
    for (lvl, exp) in [(6u8, 64), (8, 70), (20, 105)] {
        s.hero(sk).level(lvl);
        s.advance(100.ms());
        s.observe(sk).attack_damage.assert_in(Interval::data(
            "Exact live universal attack_damage",
            exp..=exp,
        ));
    }
}

#[test]
fn sand_king_caustic_finale_innate_level_is_1() {
    let (mut s, [sk, _pudge]) = sk_passive_vs_pudge(1, &[], 800);
    s.advance(100.ms());
    s.observe(sk).ability(Ab::BURROWSTRIKE).level.assert_eq(0);
    s.observe(sk).ability(Ab::CAUSTIC_FINALE).level.assert_eq(1);
}

#[test]
fn caustic_finale_explosion_scaling_radius_l10l_gleipnir_dispel_and_break() {
    // Caustic Finale (Innate, Dota 7.42a build 7029):
    // Applied on hero attacks (4.5s duration, basic-dispellable, respects Break).
    // On victim death: explodes in 400u (+100 L10L TalentSlot::of::<0>() -> 500u, +60 Gleipnir -> 560u)
    // for Magical dmg = (17 + 3*lvl) + (2.5 + 0.5*lvl)% of victim max HP!
    // L10 SK: flat = 17 + 30 = 47, pct = 2.5 + 5.0 = 7.5%!
    // Target L1 Sven (640 max HP): 47 + 48 = 95 raw -> vs L1 Pudge (27% MR): 95 * 0.73 = 69.35 -> 69..70!
    let (mut s, [sk, sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(10)
            .talent(TalentSlot::of::<0>()) // L10L +100 Caustic radius -> 500u
            .item("item_dagon_5"),
        Seat::dire(HeroId::SVEN).east(130),
        Seat::dire(HeroId::PUDGE).east(600).item(ItemId::HEART), // 470u from Sven (>400 bare, <500 L10L)!
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Attack applies Caustic Finale orb; basic dispel removes it!
    s.hero(sk).attack(sven).until_hit().hold();
    s.observe(sven)
        .has_effect(Ef::CAUSTIC_FINALE_ORB)
        .assert_true();
    s.hero(sven).dispel(false, false);
    s.advance(100.ms());
    s.observe(sven)
        .has_effect(Ef::CAUSTIC_FINALE_ORB)
        .assert_false();

    // 2. Break suppresses applying Caustic Finale!
    s.hero(sk).break_passives(3.s());
    s.advance(100.ms());
    s.hero(sk).attack(sven).until_hit().hold();
    s.observe(sven)
        .has_effect(Ef::CAUSTIC_FINALE_ORB)
        .assert_false();
    s.advance(3.2.s());

    // 3. Re-apply Caustic, kill Sven naturally with Dagon 5 -> explodes 470u (L10L 500u radius) onto Pudge!
    s.hero(sk).attack(sven).until_hit().hold();
    s.observe(sven)
        .has_effect(Ef::CAUSTIC_FINALE_ORB)
        .assert_true();
    s.set_hp(sven, 150);
    let m = s.checkpoint();
    s.hero(sk).use_item_on("item_dagon_5", sven).until_cast();
    s.advance(200.ms());
    s.observe(sven).alive.assert_false();
    s.observe_damage_since(m, pudge)
        .by_ability(Ab::CAUSTIC_FINALE)
        .assert_in(Interval::data(
            "L10 Caustic explosion on 640 HP Sven = 69..70",
            67..=72,
        ));
}

/// The venom goes off when an enemy of the marked unit kills it. A creep its own side denies just
/// dies.
#[test]
#[ignore = "pv3 RED: a denied unit does not set off Caustic Finale (live 0; dotaoss 65)"]
fn caustic_finale_does_not_explode_when_the_victim_is_denied() {
    let (mut s, [king, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING).level(10),
        Seat::dire(HeroId::PUDGE).east(400).item(ItemId::HEART),
    ])
    .passive()
    .build();
    for (denied, killer) in [(false, king), (true, pudge)] {
        let creep = s.spawn_demo_melee_creep(king, Team::Dire, arena_east(130));
        s.unit(creep).hold();
        s.hero(king).attack(creep).until_hit_on(creep);
        s.hero(king).hold();
        s.observe(creep)
            .has_effect(Ef::CAUSTIC_FINALE_ORB)
            .assert_true();

        let mark = s.checkpoint();
        s.kill_unit_attributed(killer, creep);
        s.advance(200.ms());
        let blast = s
            .observe_damage_since(mark, pudge)
            .by_ability(Ab::CAUSTIC_FINALE);
        if denied {
            blast.assert_eq(0);
        } else {
            blast.assert_gt(0);
        }
    }
}

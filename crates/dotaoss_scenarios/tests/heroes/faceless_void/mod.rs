//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Faceless Void (`npc_dota_hero_faceless_void`).
//!
//! Covers:
//! - Base stats, L1/L11/L25 growth, Innate Distortion Field (`faceless_void_distortion_field`:
//!   40% enemy ranged attack projectile slow within 500u for FV & friendly heroes within 1200u,
//!   non-heroes excluded, Break, Gleipnir AoE probe).
//! - Q — Time Walk (`faceless_void_time_walk`) & D — Reverse Time Walk (`faceless_void_time_walk_reverse`):
//!   ranks 1..4 mana/CD/range/backtrack, disjoint, AA Ice Blast, Root, L10L/L15L/L20L talents,
//!   Scepter 325 AoE Time Lock + Gleipnir + Reverse window.
//! - W — Time Dilation (`faceless_void_time_dilation`): ranks 1..4 mana/CD/duration/slow/CD-slow/DoT,
//!   live CD tracking, charge-based abilities, L10R damage talent, Shard slow + fading self-buff,
//!   Chronosphere pause, Basic dispel, recast stacking, creep/BKB probes, Gleipnir AoE.
//! - E — Time Lock (`faceless_void_time_lock`): ranks 1..4 damage + L15R +35, BKB-piercing 0.5s stun,
//!   0.4s delayed 2nd True Strike attack, Break, Skull Basher exclusion, lane creep `duration_creep`.
//! - R — Chronosphere (`faceless_void_chronosphere`) & L25R Backtrack (`TalentSlot::of::<7>()`):
//!   ranks 1..3 mana/CD/duration, radius 500 + L25L +125 + Gleipnir, L20R +80 AS, caster haste,
//!   freezes allies & BKB enemies, spares enemy Void, preserves Windrun evasion, Force Staff block,
//!   True Sight reveal, Void Manta illusions move freely, L25R 20% Backtrack + Linken's + Break.

mod chronosphere;
mod time_dilation;
mod time_lock;
mod time_walk;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, offset};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn fv_passive_vs(
    lvl: u8,
    skills: &[(Ab, u8)],
    foe: HeroId,
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID).level(lvl).skills(skills),
        Seat::dire(foe).east(dx).item(ItemId::HEART),
    ])
    .passive()
    .build()
}

#[test]
fn faceless_void_base_stats_level_growth_and_distortion_field_innate() {
    // Base stats (Dota 7.42a build 7029):
    // STR 20 (+2.6), AGI 24 (+3.3), INT 15 (+1.5), base dmg 34..40 + 24 AGI = 58..64 (avg 61),
    // armor 0 + 24/6 = 4.0, HP 120 + 20*22 = 560? Wait: health=200 + 20*20? Check L1 exact!
    // MS 300, MR 25% + 0.1%*15 = 26.5%.
    let (mut s, [fv, _sven]) = fv_passive_vs(1, &[], HeroId::SVEN, 1200);
    s.observe(fv).max_hp.assert_eq(600);
    s.observe(fv).max_mana.assert_eq(255);
    s.observe(fv).move_speed.assert_eq(fx(300));
    s.observe(fv).attack_damage.assert_eq(61);
    s.observe(fv).armor.assert_eq(fx(4));

    // Level 25: AGI 24 + 24*3.3 = 103.2 -> floor 103 -> avg dmg 37 + 103 = 140!
    s.hero(fv).level(25);
    s.advance(100.ms());
    s.observe(fv).attack_damage.assert_eq(140);
}

#[test]
fn faceless_void_l11_float_agility_growth_floors_attack_damage_like_live_dota() {
    // Live Dota 7029 accumulates AGI gain as float32 per level (x += f32(3.3) = 3.2999999):
    // L11 AGI = 56.99999 floors to 56 -> 37 + 56 = 93 (captured 90..96), same as dotaoss's Q16.16.
    let (mut s, [fv, _sven]) = fv_passive_vs(1, &[], HeroId::SVEN, 1200);
    // L1: 24 AGI + 37 avg base = 61.
    s.observe(fv).attack_damage.assert_eq(61);
    s.hero(fv).level(11);
    s.advance(100.ms());
    s.observe(fv).attack_damage.assert_eq(93);
}

#[test]
#[ignore = "pv3 RED: Q16.16 AGI gain truncates below Dota's float32 accumulation (live Dota 7029 L21: 127, dotaoss: 126)"]
fn faceless_void_l21_float_agility_accumulation_reaches_90_agi() {
    // Live Dota 7029 adds f32(3.3) twenty times in float32 and lands on exactly 90.0 AGI at L21
    // (captured damage 124..130 -> 127); dotaoss's truncated Q16.16 gain (3.29998779) gives
    // 89.9998 -> 89 AGI -> 126. NOTE: the oracle reads `attack_damage` with +-1 slack, so only the
    // logged `act` separates 127 from 126 on Dota.
    let (mut s, [fv, _sven]) = fv_passive_vs(1, &[], HeroId::SVEN, 1200);
    // Control: L20 AGI = 24 + 19 * 3.3 = 86.7 -> 86 -> 123 in both engines (captured 120..126).
    s.hero(fv).level(20);
    s.advance(100.ms());
    s.observe(fv).attack_damage.assert_eq(123);
    s.hero(fv).level(21);
    s.advance(100.ms());
    s.observe(fv).attack_damage.assert_eq(127);
}

#[test]
fn faceless_void_distortion_field_innate_level_probe() {
    let (s, [fv, _sven]) = fv_passive_vs(1, &[], HeroId::SVEN, 1200);
    s.observe(fv)
        .ability(Ab::DISTORTION_FIELD)
        .level
        .assert_eq(1);
}

#[test]
fn distortion_field_slows_ranged_projectiles_for_fv_and_near_ally_excludes_far_creep_and_break() {
    // Distortion Field (Innate): slows enemy ranged attack projectiles within 500u by 40%.
    // Crystal Maiden + Hyperstone (+60 AS -> ~176 AS): attack_point = 0.45 / 1.76 = ~0.26s,
    // attack interval = 1.7 / 1.76 = ~0.97s, projectile_speed = 900 u/s (slowed 40% -> 540 u/s).
    // Every target is placed strictly WEST of CM (Dire spawns facing 225 deg, tiny ~45 deg turn).
    // Holding at 0.65s guarantees the 1st projectile always launches (even with initial turn) without firing a 2nd:
    //   - Normal flight (500u): ~0.30s + 452/900 = ~0.80s -> LANDS BEFORE 0.98s!
    //   - Slowed 40% (500u):    ~0.30s + 452/540 = ~1.14s -> STILL IN FLIGHT AT 0.98s, LANDS BY 1.80s!
    // 1. Slows attack aimed at Faceless Void; Break disables the slow so it lands before 0.98s!
    let (mut s, [fv, cm]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID).item(ItemId::HEART),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(500)
            .item("item_hyperstone")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(cm).root_self(20.s());
    s.advance(100.ms());

    // Normal (Distortion Field active): 0 damage at 0.98s, lands by 1.80s!
    let m1 = s.checkpoint();
    s.hero(cm).attack(fv);
    s.advance(0.65.s());
    s.hero(cm).hold();
    s.advance(0.33.s()); // total 0.98s
    s.observe_damage_since(m1, fv).assert_eq(0);
    s.advance(0.82.s()); // total 1.80s
    s.observe_damage_since(m1, fv).assert_in(Interval::data(
        "Slowed CM projectile lands on FV by 1.80s (~35)",
        20..=60,
    ));

    // Break suppresses Distortion Field: identical 500u CM projectile lands BEFORE 0.98s!
    s.advance(1.2.s());
    s.hero(fv).break_passives(5.s());
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(cm).attack(fv);
    s.advance(0.65.s());
    s.hero(cm).hold();
    s.advance(0.33.s()); // total 0.98s
    s.observe_damage_since(m2, fv).assert_in(Interval::data(
        "Un-slowed CM projectile under Break lands by 0.98s (~35)",
        20..=60,
    ));

    // 2. Protects friendly hero within 1200u (near_ally at -250, 100u from FV at -350),
    //    does NOT protect far friendly hero > 1200u (far_ally at +950, 1300u from FV),
    //    and does NOT protect non-hero friendly creep within 1200u!
    //    Every target stands 500u strictly WEST of CM so CM never has to make a 180-deg turn!
    let (mut s2, [fv2, near_ally, far_ally, cm2]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID).at(offset(ARENA_WEST, -350, 0)),
        Seat::rad(HeroId::SVEN)
            .at(offset(ARENA_WEST, -250, 0))
            .item(ItemId::HEART),
        Seat::rad(HeroId::PUDGE)
            .at(dotaoss_proto::Vec2::from_ints(8150, 8150))
            .item(ItemId::HEART),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(offset(ARENA_WEST, 250, 0))
            .item("item_hyperstone"),
    ])
    .passive()
    .build();
    let creep = s2.spawn_demo_melee_creep(fv2, Team::Radiant, offset(ARENA_WEST, -250, -140));
    s2.unit(creep).hold();
    s2.advance(100.ms());

    // Near ally (100u from FV, 500u west of CM): SLOWED -> 0 damage at 0.98s, lands by 1.80s!
    let mn = s2.checkpoint();
    s2.hero(cm2).attack(near_ally);
    s2.advance(0.65.s());
    s2.hero(cm2).hold();
    s2.advance(0.33.s());
    s2.observe_damage_since(mn, near_ally).assert_eq(0);
    s2.advance(0.82.s());
    s2.observe_damage_since(mn, near_ally)
        .assert_in(Interval::data(
            "Slowed projectile lands on near ally by 1.80s",
            20..=60,
        ));

    // Far ally (6000u >> 1200u from FV, ~495u SW of CM along flat open mid lane): NOT slowed -> lands BEFORE 0.98s!
    s2.hero(cm2)
        .at(dotaoss_proto::Vec2::from_ints(8500, 8500))
        .hold();
    s2.advance(1.2.s());
    let mf = s2.checkpoint();
    s2.hero(cm2).attack(far_ally);
    s2.advance(0.65.s());
    s2.hero(cm2).hold();
    s2.advance(0.33.s());
    s2.observe_damage_since(mf, far_ally)
        .assert_in(Interval::data(
            "Un-slowed projectile hits far ally (>1200u) by 0.98s",
            20..=65,
        ));

    // Friendly lane creep (172u from FV, 500u west of CM): NOT slowed -> lands BEFORE 0.98s!
    s2.hero(cm2).at(offset(ARENA_WEST, 250, -140)).hold();
    s2.advance(1.2.s());
    let mc = s2.checkpoint();
    s2.hero(cm2).attack(creep);
    s2.advance(0.65.s());
    s2.hero(cm2).hold();
    s2.advance(0.33.s());
    s2.observe_damage_since(mc, creep).assert_in(Interval::data(
        "Un-slowed projectile hits friendly lane creep by 0.98s",
        25..=70,
    ));
}

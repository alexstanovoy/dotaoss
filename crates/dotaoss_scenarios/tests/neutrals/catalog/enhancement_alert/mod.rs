//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Alert enchantment
//! (`item_enhancement_alert`, Tier 1/2/3).

mod legacy_non_vscript;

use dotaoss_proto::{Fixed, HeroId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Alert enchantment (`item_enhancement_alert`, T1 vs T3):
/// - `bonus_attack_speed`: `+8` (T1) vs `+28` (T3).
/// - `bonus_attack_range_melee`: `+0` (T1) vs `+40` (T3, `150 -> 190`, +48 hulls = 238u).
///
/// Target at `228u`: T3 Alert AM attacks WITHOUT moving from `ARENA_WEST`; T1 Alert AM MUST walk east!
#[test]
fn enhancement_alert_t1_vs_t3_attack_speed_and_melee_attack_range() {
    let (mut s, [am_t3, am_t1, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).level(1).at(ARENA_WEST).neutral(
            3,
            "item_harmonizer",
            Some(dotaoss_core::item_by_key("item_enhancement_alert").unwrap()),
        ),
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .at(arena_east(600))
            .neutral(
                1,
                "item_chipped_vest",
                Some(dotaoss_core::item_by_key("item_enhancement_alert").unwrap()),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(228))
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // T3 Alert AM hits foe at 228u WITHOUT walking!
    // T3 Alert +28 AS -> 125 + 28 = 153 AS, BAT 1.4 -> period 0.9150s -> 5 hits in 4.10s!
    let m_t3 = s.checkpoint();
    s.hero(am_t3).attack(foe).until_hit_on(foe);
    s.observe(am_t3).pos.assert_eq(ARENA_WEST);
    s.advance(4.1.s());
    s.hero(am_t3).stop();
    s.observe_damage_since(m_t3, foe)
        .total()
        .assert_in(Interval::data(
            "T3 Alert (+28 AS -> 153 AS) lands 5 hits in 4.1s (228..246)",
            224..=250,
        ));

    // T1 Alert AM (+0 range, +8 AS -> 133 AS, period 1.0526s) at ARENA_WEST MUST walk east (> 20u) to hit foe at 228u!
    s.hero(am_t3).at(arena_east(800)).stop();
    s.hero(am_t1).at(ARENA_WEST).stop();
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let m_t1 = s.checkpoint();
    s.hero(am_t1).attack(foe).until_hit_on(foe);
    // Walks 3 steps of 315 / 30 = 10.5u = 31.5u into 150 + 2 x 24 hull reach of the 228u foe; live
    // keeps walking 5 more steps (84u) before its first swing starts.
    s.observe(am_t1).pos.assert_within(
        arena_east(58),
        Interval::data(
            "Walk-in before the first swing: dotaoss 3 x 10.5u = 31.5u, live 8 x 10.5u = 84u; spans both, first-swing latency pinned by RED silver_edge::silver_edge_attack_stopped_before_the_swing_lands_keeps_shadow_walk",
            Fixed::ZERO..=Fixed::from_int(27),
        ),
    );
    s.advance(3.6.s()); // 1st at 0s, 4th at 3.158s, 5th at 4.211s -> exactly 4 hits!
    s.hero(am_t1).stop();
    s.observe_damage_since(m_t1, foe)
        .total()
        .assert_in(Interval::data(
            "T1 Alert (+8 AS -> 133 AS) lands 4 hits in 3.6s (183..197)",
            180..=200,
        ));
}

/// Alert enchantment (`item_enhancement_alert`, T2 vs T3 ranged):
/// - `bonus_attack_range`: `+0` (T2) vs `+80` (T3, `600 -> 680`, +48 hulls = 728u).
///
/// Target at `700u`: T3 Alert Lion attacks WITHOUT moving from `ARENA_WEST`; T2 Alert Lion MUST walk east!
#[test]
fn enhancement_alert_t2_vs_t3_ranged_attack_range() {
    let (mut s, [lion_t3, lion_t2, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            3,
            "item_harmonizer",
            Some(dotaoss_core::item_by_key("item_enhancement_alert").unwrap()),
        ),
        Seat::rad(HeroId::LION)
            .level(1)
            .at(arena_east(1000))
            .neutral(
                2,
                "item_partisans_brand",
                Some(dotaoss_core::item_by_key("item_enhancement_alert").unwrap()),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(700))
            .item("item_heart"),
    ])
    .passive()
    .build();

    s.hero(lion_t3).attack(foe).until_hit_on(foe);
    s.hero(lion_t3).stop();
    s.observe(lion_t3).pos.assert_eq(ARENA_WEST);

    s.hero(lion_t3).at(arena_east(1100)).stop();
    s.hero(lion_t2).at(ARENA_WEST).stop();
    s.advance(100.ms());
    s.hero(lion_t2).attack(foe).until_hit_on(foe);
    s.hero(lion_t2).stop();
    // Walks 6 steps of 290 / 30 = 9.67u = 58.0u into its smaller T2 reach of the foe; live keeps
    // walking 5 more steps (106.3u) before its first swing starts.
    s.observe(lion_t2).pos.assert_within(
        arena_east(82),
        Interval::data(
            "Walk-in before the first swing: dotaoss 6 x 9.67u = 58.0u, live 11 x 9.67u = 106.3u; spans both, first-swing latency pinned by RED silver_edge::silver_edge_attack_stopped_before_the_swing_lands_keeps_shadow_walk",
            Fixed::ZERO..=Fixed::from_int(25),
        ),
    );
}

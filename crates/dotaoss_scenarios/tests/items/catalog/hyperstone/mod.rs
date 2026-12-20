//! Comprehensive parity tests for Hyperstone (`item_hyperstone`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 2000g (Secret Shop), passive `+60` Attack Speed.
//! - Two Hyperstones auto-combine into Moon Shard (`item_moon_shard`, `+140` AS).

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Passive `+60` Attack Speed accelerates attack cadence vs a ranged target (zero melee damage
/// block); dropping reverts cadence; equipping two Hyperstones auto-combines into Moon Shard
/// (`+140` AS).
#[test]
fn hyperstone_attack_speed_cadence_drop_and_moon_shard_combine() {
    // Pudge L1: BAT 1.7, base AS 100, AGI 13 -> AS 113 (1.5044s/hit), dmg 70..76.
    // +1 Hyperstone -> AS 173 (0.9827s/hit).
    // +2 Hyperstones -> auto-combines into Moon Shard (+140 AS) -> AS 253 (0.6719s/hit).
    // Over 3.2s after first hit:
    //   bare (1.504s): 3 hits (t=0, 1.50, 3.01; next 4.51s).
    //   1x Hyperstone (0.983s): 4 hits (t=0, 0.98, 1.97, 2.95; next 3.93s).
    //   Moon Shard (0.672s): 5 hits (t=0, 0.67, 1.34, 2.02, 2.69; next 3.36s).
    // Pudge 70..76 vs Lina L1 armor 3.5 (factor 1/1.21 = 0.82645) -> 57.85..62.81/hit.
    // 3 hits = 173..=189; 4 hits = 231..=252; 5 hits = 289..=315 (disjoint, zero melee block!).
    let (mut s, [pudge, lina]) = arena_facing([
        Seat::rad(Hero::PUDGE).held().no_auto_attack(),
        Seat::dire(Hero::LINA).east(130).passive(),
    ]);

    // Bare: 3 hits -> 173..=189.
    let m0 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.advance(3.2.s());
    s.hero(pudge).stop();
    s.observe_damage_since(m0, lina)
        .by_attack()
        .assert_in(Interval::data("3 Pudge hits vs Lina at 113 AS", 173..=189));

    // 1x Hyperstone: 4 hits -> 231..=252.
    s.hero(lina).set_pools(100, 100);
    s.hero(pudge).item("item_hyperstone");
    s.advance(1.6.s());
    let m1 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.advance(3.2.s());
    s.hero(pudge).stop();
    s.observe_damage_since(m1, lina)
        .by_attack()
        .assert_in(Interval::data(
            "4 Pudge hits vs Lina at 173 AS (+60)",
            231..=252,
        ));

    // Drop Hyperstone -> reverts to 3 hits in 3.2s.
    s.hero(lina).set_pools(100, 100);
    s.hero(pudge).drop_item("item_hyperstone", arena_east(-40));
    s.advance(1.6.s());
    s.observe(pudge).item("item_hyperstone").has.assert_false();
    let m2 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.advance(3.2.s());
    s.hero(pudge).stop();
    s.observe_damage_since(m2, lina)
        .by_attack()
        .assert_in(Interval::data(
            "3 Pudge hits vs Lina after dropping Hyperstone",
            173..=189,
        ));

    // Two Hyperstones auto-combine into Moon Shard (+140 AS -> 5 hits in 3.2s).
    s.hero(lina).set_pools(100, 100);
    s.hero(pudge)
        .item("item_hyperstone")
        .item("item_hyperstone");
    s.advance(1.6.s());
    s.observe(pudge).item("item_moon_shard").has.assert_true();
    s.observe(pudge).item("item_hyperstone").has.assert_false();
    let m3 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.advance(3.2.s());
    s.hero(pudge).stop();
    s.observe_damage_since(m3, lina)
        .by_attack()
        .assert_in(Interval::data(
            "5 Pudge hits vs Lina with Moon Shard (253 AS)",
            289..=315,
        ));
}

/// Backpack removes `+60` AS immediately and enforces 6s mute after >5s in backpack; Break and
/// Mute do not disable passive AS; Manta illusions inherit flat `+60` Attack Speed; non-activatable.
#[test]
fn hyperstone_backpack_break_mute_illusion_and_non_activatable() {
    let (mut s, [pudge, lina]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .items(["item_hyperstone", "item_manta"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA).east(130).passive(),
    ]);

    // Pudge + Manta (+10 STR, +26 AGI, +15 AS) + Hyperstone (+60 AS): AS = 214 (0.7944s/hit).
    // Without Hyperstone (in backpack): AS = 154 (1.1039s/hit).
    // Over 2.65s after first hit:
    //   active (0.794s): 4 hits (0, 0.79, 1.59, 2.38; next 3.18s).
    //   backpacked (1.104s): 3 hits (0, 1.10, 2.21; next 3.31s).
    // Pudge dmg with Manta (+10 STR): 80..86 vs Lina 3.5 armor (1/1.21) -> 66.12..71.07/hit.
    // 3 hits = 198..=214; 4 hits = 264..=285 (disjoint, zero melee block or innate bias!).

    // Active under Break + Mute still hits 4 times in 2.65s.
    s.hero(lina).control(pudge, ControlKind::Break, 4.s());
    s.hero(lina).control(pudge, ControlKind::Mute, 4.s());
    let m_act = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.advance(2.65.s());
    s.hero(pudge).stop();
    s.observe_damage_since(m_act, lina)
        .by_attack()
        .assert_in(Interval::data(
            "4 Pudge hits vs Lina with Hyperstone+Manta under Break+Mute",
            264..=285,
        ));
    s.advance(1.6.s());

    // Backpack Hyperstone -> drops immediately to 3 hits in 2.65s.
    s.hero(lina).set_pools(100, 100);
    s.hero(pudge).backpack("item_hyperstone", 0);
    s.advance(1.3.s());
    let m_bp = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.advance(2.65.s());
    s.hero(pudge).stop();
    s.observe_damage_since(m_bp, lina)
        .by_attack()
        .assert_in(Interval::data(
            "3 Pudge hits vs Lina with Hyperstone backpacked",
            198..=214,
        ));

    // Wait past 5s backpack residence, then unbackpack: muted for 6s (3 hits), then active (4 hits).
    s.advance(2.s());
    s.hero(pudge).unbackpack("item_hyperstone", 0);
    s.advance(1.2.s());
    s.hero(lina).set_pools(100, 100);
    let m_mute = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.advance(2.65.s());
    s.hero(pudge).stop();
    s.observe_damage_since(m_mute, lina)
        .by_attack()
        .assert_in(Interval::data(
            "3 Pudge hits vs Lina during 6s unbackpack mute",
            198..=214,
        ));
    s.advance(3.5.s());
    s.hero(lina).set_pools(100, 100);
    let m_back = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.advance(2.65.s());
    s.hero(pudge).stop();
    s.observe_damage_since(m_back, lina)
        .by_attack()
        .assert_in(Interval::data(
            "4 Pudge hits vs Lina after 6s unbackpack mute expires",
            264..=285,
        ));

    // Manta melee illusion (33% of 80..86 = 26.4..28.38 -> 21.82..23.45/hit vs Lina 3.5 armor)
    // inherits flat +60 AS (214 AS -> 4 hits in 2.65s = 86..=95; 3 hits would be 65..=71).
    s.hero(lina).set_pools(100, 100);
    s.hero(pudge).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(pudge, 0);
    let ill1 = s.illusion(pudge, 1);
    s.unit(ill0).stop();
    s.unit(ill1).stop();
    s.advance(1.3.s());
    let m_ill = s.checkpoint();
    s.unit(ill0).attack(lina).until_hit_on(lina);
    s.advance(2.65.s());
    s.unit(ill0).stop();
    s.observe_damage_since(m_ill, lina)
        .by_attack()
        .assert_in(Interval::data(
            "Manta melee illusion inherits +60 AS (4 hits vs Lina in 2.65s)",
            86..=95,
        ));

    s.hero(pudge)
        .try_use_item("item_hyperstone")
        .expect_any_rejected();
}

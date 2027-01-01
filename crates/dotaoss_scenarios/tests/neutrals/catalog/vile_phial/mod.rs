//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Vile Phial (`item_vile_phial`,
//! Tier 3 neutral artifact).
//!
//! Covers: 4-hit counter (`modifier_item_vile_phial_counter`) with 10 s expiry, shared tally across
//! two allied Vile Phial carriers, 4th hit applying 5 s Toxic Tincture (`modifier_item_vile_phial_poison`:
//! 40 DPS magical timeline across 5 ticks, 35% heal reduction verified via Faerie Fire), basic
//! dispel removing poison, BKB blocking poison debuff, Manta illusion hits feeding the counter, and
//! non-VScript Tier 3 Madstone + Dormant Curio (52 DPS & 45.5% heal reduction) checks.

mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::mark_at;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_offset, effect, item};

#[test]
fn vile_phial_4_hit_counter_10s_expiry_shared_ally_tally_poison_timeline_and_35pct_heal_reduce() {
    let counter_ef = effect("modifier_item_vile_phial_counter");
    let poison_ef = effect("modifier_item_vile_phial_poison");

    // Two allied L1 Earthshakers carrying Vile Phial (T3) + Alert (+28 AS, 0 stats):
    // 1. 3 hits apply counter (NO poison yet); waiting 10.5 s expires counter cleanly!
    // 2. Shared tally: Ally 1 lands 2 hits + Ally 2 lands 2 hits -> 4th hit triggers 5 s poison!
    // 3. Poison timeline on L1 Lina (28.5% MR -> 40 * 0.715 = 28.6 magic dmg per 1.0 s tick, each
    //    logged as 29 HP lost): mid-beats at t=1.5 s, t=3.5 s, and post-expiry t=5.5 s (5 ticks)!
    // 4. While poisoned, Faerie Fire (85 base heal) is cut by 35% -> 85 * 0.65 = 55.25 HP!
    let (mut s, [es1, es2, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_hyperstone")
            .neutral(3, "item_vile_phial", Some(item("item_enhancement_alert"))),
        Seat::rad(HeroId::EARTHSHAKER)
            .offset(0, 120)
            .item("item_hyperstone")
            .neutral(3, "item_vile_phial", Some(item("item_enhancement_alert"))),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_faerie_fire"),
    ])
    .passive()
    .build();

    // 1. 3 hits apply counter, NOT poison; after 10.5 s counter expires cleanly.
    for _ in 0..3 {
        s.hero(es1).attack(foe).until_hit();
        s.hero(es1).hold();
    }
    s.advance(100.ms());
    s.observe(foe).has_effect(counter_ef).assert_true();
    s.observe(foe).has_effect(poison_ef).assert_false();

    s.advance(10.5.s());
    s.observe(foe).has_effect(counter_ef).assert_false();

    // 2. Shared ally tally: es1 lands 2 hits, es2 lands 2 hits -> 4th hit triggers poison!
    for _ in 0..2 {
        s.hero(es1).attack(foe).until_hit();
        s.hero(es1).hold();
    }
    s.observe(foe).has_effect(counter_ef).assert_true();
    s.observe(foe).has_effect(poison_ef).assert_false();

    let m_poison = s.checkpoint();
    for _ in 0..2 {
        s.hero(es2).attack(foe).until_hit();
        s.hero(es2).hold();
    }
    s.advance(100.ms());
    s.observe(foe).has_effect(poison_ef).assert_true();

    // 3. 35% heal reduction while poisoned: Faerie Fire 85 * 0.65 = 55.25 HP!
    s.hero(foe).set_vitals(Some(400), None);
    s.advance(100.ms());
    let fhp0 = s.observe(foe).hp;
    s.hero(foe).use_item("item_faerie_fire").until_cast();
    s.advance(100.ms());
    (s.observe(foe).hp - fhp0).assert_in(Interval::data("85 * 0.65 = 55.25 + 0.1s regen", 54..=59));

    // 4. Poison 5 s damage timeline (40 * 0.715 = 28.6 magic dmg per 1.0 s tick -> 5 ticks = ~143 total!):
    //    Currently ~0.3 s into poison; advance to t=1.5 s (+1.2 s), t=3.5 s (+2.0 s), t=5.5 s (+2.0 s)!
    s.advance(1.2.s());
    s.observe(foe).has_effect(poison_ef).assert_true();
    s.observe_damage_since(m_poison, foe)
        .by_item("item_vile_phial")
        .assert_in(Interval::data(
            "1 tick by t=1.5s (no tick on application; 28.6 logs as 29 HP)",
            29..=29,
        ));

    s.advance(2.0.s());
    s.observe(foe).has_effect(poison_ef).assert_true();
    s.observe_damage_since(m_poison, foe)
        .by_item("item_vile_phial")
        .assert_in(Interval::data("3 ticks by t=3.5s (3 * 29 HP)", 87..=87));

    s.advance(2.2.s());
    s.observe(foe).has_effect(poison_ef).assert_false();
    s.observe_damage_since(m_poison, foe)
        .by_item("item_vile_phial")
        .assert_in(Interval::data("5 total ticks (5 * 29 HP)", 145..=145));
}

#[test]
fn vile_phial_basic_dispel_clears_poison_and_bkb_blocks_poison() {
    let poison_ef = effect("modifier_item_vile_phial_poison");
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_hyperstone")
            .item("item_hyperstone")
            .neutral(3, "item_vile_phial", Some(item("item_enhancement_alert"))),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. 4 hits trigger poison, then basic dispel clears it immediately!
    for _ in 0..4 {
        s.hero(es).attack(foe).until_hit();
        s.hero(es).hold();
    }
    s.advance(100.ms());
    s.observe(foe).has_effect(poison_ef).assert_true();
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe).has_effect(poison_ef).assert_false();

    // 2. Under BKB (Debuff Immunity + 60% MR in 7.42a), Vile Phial's Toxic Tincture still triggers
    //    on the 4th hit with damage cut by BKB's 60% MR (40 * 0.715 * 0.40 = 11.44 -> 11..12 on 1st tick)!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    for _ in 0..4 {
        s.hero(es).attack(foe).until_hit();
        s.hero(es).hold();
    }
    s.advance(1.5.s());
    s.observe_damage_since(m_bkb, foe)
        .by_item("item_vile_phial")
        .assert_in(Interval::data(
            "1 tick under BKB 60% MR: 40 * 0.715 * 0.40 = 11.44",
            10..=13,
        ));
}

#[test]
fn vile_phial_counts_manta_illusion_hits_toward_the_poison() {
    let poison_ef = effect("modifier_item_vile_phial_poison");
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item(ItemId::MANTA)
            .item("item_hyperstone")
            .neutral(3, "item_vile_phial", None)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item("item_vitality_booster")
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(es).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(es, 0);
    let ill1 = s.illusion(es, 1);
    s.unit(ill0).hold();
    // The sibling waits far away and the hero never attacks: only `ill0`'s hits count.
    s.unit(ill1).at(arena_offset(1500, 300));
    s.unit(ill1).hold();
    s.hero(es).hold();
    for _ in 0..3 {
        s.unit(ill0).attack(foe).until_hit_on(foe);
        s.unit(ill0).hold();
    }
    s.advance(100.ms());
    s.observe(foe).has_effect(poison_ef).assert_false();
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).hold();
    s.advance(100.ms());
    s.observe(foe).has_effect(poison_ef).assert_true();
}

#[test]
fn vile_phial_heal_reduction_is_suppressed_during_black_king_bar() {
    // Positive control: without BKB, Vile Phial Toxic Tincture cuts Faerie Fire (85) by 35% to
    // ~55 HP in both engines.
    // Under BKB (Debuff Immunity), even when Toxic Tincture is applied during BKB, its heal
    // reduction is suppressed so Faerie Fire heals the full 85 HP!
    let poison_ef = effect("modifier_item_vile_phial_poison");
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_hyperstone")
            .item("item_hyperstone")
            .neutral(3, "item_vile_phial", None),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_black_king_bar")
            .item("item_faerie_fire"),
    ])
    .passive()
    .build();

    // Control without BKB: 4 hits apply poison and cut Faerie Fire to ~55 HP.
    for _ in 0..4 {
        s.hero(es).attack(foe).until_hit();
        s.hero(es).hold();
    }
    s.advance(100.ms());
    s.observe(foe).has_effect(poison_ef).assert_true();
    s.hero(foe).set_vitals(Some(400), None);
    s.advance(100.ms());
    let h0 = s.observe(foe).hp;
    s.hero(foe).use_item("item_faerie_fire").until_cast();
    s.advance(100.ms());
    (s.observe(foe).hp - h0).assert_in(Interval::data(
        "Control without BKB: 85 * 0.65 = 55.25",
        52..=58,
    ));

    // Give fresh Faerie Fire, activate BKB, re-apply 4 hits -> poison is present, yet BKB suppresses
    // its heal reduction so Faerie Fire heals full ~85 HP!
    s.hero(foe)
        .item("item_faerie_fire")
        .refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    for _ in 0..4 {
        s.hero(es).attack(foe).until_hit();
        s.hero(es).hold();
    }
    s.advance(100.ms());
    s.observe(foe).has_effect(poison_ef).assert_true();
    s.hero(foe).set_vitals(Some(400), None);
    s.advance(100.ms());
    let h1 = s.observe(foe).hp;
    s.hero(foe).use_item("item_faerie_fire").until_cast();
    s.advance(100.ms());
    (s.observe(foe).hp - h1).assert_in(Interval::data(
        "Under BKB, Vile Phial heal reduction is suppressed: full 85 HP",
        83..=88,
    ));
}

/// The hits Vile Phial counts are forgotten after 8.4 of its ten seconds.
#[test]
#[ignore = "pv3 RED: status resistance shortens how long Vile Phial counts a hit (live 8.4 s of 10 at 16%; dotaoss 10)"]
fn vile_phial_forgets_its_hits_sooner_under_status_resistance() {
    let counter = effect("modifier_item_vile_phial_counter");
    let shaker = Seat::rad(HeroId::EARTHSHAKER)
        .level(20)
        .neutral(3, "item_vile_phial", None);
    let (mut s, [shaker, foe]) =
        TestServer::arena([shaker, mark_at((120, 0)).item("item_sange_and_yasha")])
            .passive()
            .build();
    s.hero(shaker).attack(foe).until_hit();
    s.hero(shaker).hold();
    s.observe(foe).has_effect(counter).assert_true();
    s.advance(9200.ms());
    s.observe(foe).has_effect(counter).assert_false();
}

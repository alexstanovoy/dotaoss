//! Section B: Q — Enfeeble (`bane_enfeeble`).

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{bane_passive_vs_sven, fx};

#[test]
fn enfeeble_rank_sweep_mana_cd_range_base_damage_reduction_and_pure_dot() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 100 / 110 / 120 / 130, CD = 22 / 17 / 12 / 7s, cast_point = 0.2s,
    // cast_range = 700 / 800 / 900 / 1000, duration = 9s,
    // damage_reduction = 55 / 60 / 65 / 70% of base damage, Pure tick_damage = 12 / 18 / 24 / 30 every 1.0s.
    // Use L1 Pudge (pure white base damage 45..51 + 25 STR = 70..76, avg 73; no bonus-damage innate).
    for (rank, mana_cost, cd_s, range, dmg_red_pct, tick_dmg) in [
        (1u8, 100, 22u64, 700, 55, 12),
        (2, 110, 17, 800, 60, 18),
        (3, 120, 12, 900, 65, 24),
        (4, 130, 7, 1000, 70, 30),
    ] {
        let (mut s, [bane, pudge]) = TestServer::arena([
            Seat::rad(HeroId::BANE).level(7).learn(Ab::ENFEEBLE, rank),
            Seat::dire(HeroId::PUDGE).east(range),
        ])
        .passive()
        .build();
        s.hero(bane).set_vitals(None, Some(300));
        s.advance(100.ms());
        s.observe(pudge).attack_damage.assert_eq(73);

        let m = s.checkpoint();
        s.hero(bane).cast_on(Ab::ENFEEBLE, pudge).until_cast();
        s.observe(bane).pos.assert_eq(ARENA_WEST);
        s.observe(bane).mana.assert_in(Interval::data(
            "300 - mana_cost + 0.2s regen",
            (300 - mana_cost)..=(300 - mana_cost + 2),
        ));
        s.observe(bane)
            .ability(Ab::ENFEEBLE)
            .cooldown
            .assert_in(Interval::data(
                "Enfeeble CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(pudge).has_effect(Ef::BANE_ENFEEBLE).assert_true();

        let exp_dmg = 73 - (73 * dmg_red_pct) / 100;
        s.observe(pudge).attack_damage.assert_in(Interval::data(
            "Enfeeble base dmg reduction",
            exp_dmg..=exp_dmg,
        ));

        // Wait 1.3s -> t=0 + t=1.0s = 2 * tick_dmg Pure damage.
        s.advance(1.3.s());
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::ENFEEBLE)
            .assert_eq(2 * tick_dmg);
    }
}

#[test]
#[ignore = "pv3 RED: Enfeeble base-damage reduction floors min/max separately instead of subtracting floor(base*pct) (live Dota 7029: 22 on L1 Pudge at R4 -70%, dotaoss: 21)"]
fn enfeeble_base_damage_reduction_rounds_like_live_dota() {
    // L1 Pudge: base damage 70..76 (avg 73).
    let (mut s, [bane, pudge]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(7).learn(Ab::ENFEEBLE, 4),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // In-test control before Enfeeble: 73 in both engines.
    s.observe(pudge)
        .attack_damage
        .assert_in(Interval::data("L1 Pudge base avg dmg = 73", 73..=73));

    // R4 Enfeeble (-70%): live Dota 7029 computes 73 - floor(73 * 0.70) = 22.
    s.hero(bane).cast_on(Ab::ENFEEBLE, pudge).until_cast();
    s.observe(pudge)
        .attack_damage
        .assert_in(Interval::data("Enfeebled L1 Pudge R4 = 22", 22..=22));
}

#[test]
#[ignore = "pv3 RED: Enfeeble reduces green bonus attack damage (Sacred Relic +55) in dotaoss instead of base damage only (live Dota 7029: 77 with Relic, dotaoss: 37)"]
fn enfeeble_reduces_only_base_damage_not_bonus_damage() {
    // L1 Pudge: base damage 70..76 (avg 73); Sacred Relic = +55 green bonus damage in 7.42a.
    let (mut s, [bane, pudge]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(7).learn(Ab::ENFEEBLE, 4),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // In-test control before Enfeeble: 73 base, 128 with Sacred Relic (+55) in both engines.
    s.observe(pudge)
        .attack_damage
        .assert_in(Interval::data("L1 Pudge base avg dmg = 73", 73..=73));
    s.hero(pudge).item("item_relic");
    s.advance(100.ms());
    s.observe(pudge).attack_damage.assert_in(Interval::data(
        "L1 Pudge + Relic = 73 + 55 = 128",
        128..=128,
    ));

    // Apply R4 Enfeeble (-70%): the number live Dota 7029 shows keeps all +55 Relic damage
    // (22 + 55 = 77).
    s.hero(bane).cast_on(Ab::ENFEEBLE, pudge).until_cast();
    s.observe(pudge).attack_damage.assert_in(Interval::data(
        "Enfeebled Pudge + Relic = 22 + 55 = 77",
        77..=77,
    ));
}

#[test]
fn enfeeble_deals_10_ticks_including_expiry_tick_and_dynamic_kaya() {
    // R4 Enfeeble (30) + L15R TalentSlot::of::<3>() (+13 -> 43 Pure/tick) over full 9.0s.
    let (mut s, [bane, sven]) = bane_passive_vs_sven(15, &[(Ab::ENFEEBLE, 4)], 400);
    s.hero(bane).talent(TalentSlot::of::<3>()).item("item_kaya");
    s.hero(sven).item(ItemId::HEART);
    s.advance(100.ms());

    // In-test control: first 2 ticks with Kaya (+6% -> 45.58 -> 46/tick) = 92 Pure in both engines!
    let m = s.checkpoint();
    s.hero(bane).cast_on(Ab::ENFEEBLE, sven).until_cast();
    s.advance(0.25.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::ENFEEBLE)
        .assert_in(Interval::data(
            "Enfeeble L15R + Kaya t=0 tick = round(43 * 1.06) = 46",
            46..=46,
        ));
    s.advance(1.0.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::ENFEEBLE)
        .assert_in(Interval::data(
            "Enfeeble L15R + Kaya 2 ticks = 2 * 46 = 92",
            92..=92,
        ));

    // Drop Kaya adjacent: 8 unamped ticks remain, the one at expiry included (t=2..9 -> 8 * 43 = 344).
    s.hero(bane)
        .drop_item("item_kaya", offset(ARENA_WEST, 40, 0));
    s.advance(0.5.s());
    let m_after_drop = s.checkpoint();
    s.advance(7.75.s());
    s.observe(sven).has_effect(Ef::BANE_ENFEEBLE).assert_false();
    s.observe_damage_since(m_after_drop, sven)
        .by_ability(Ab::ENFEEBLE)
        .assert_in(Interval::data(
            "Enfeeble remaining 8 unamped ticks (t=2..9) = 8 * 43 = 344",
            344..=344,
        ));
}

#[test]
fn enfeeble_cast_range_reduction_base_l10l_and_bkb_dormancy() {
    // Enfeeble reduces cast range by 30% (Pudge Meat Hook 1300 -> 910) and with L10L TalentSlot::of::<0>()
    // by 50% (1300 -> 650).
    let (mut s, [bane, pudge]) = TestServer::arena([
        Seat::rad(HeroId::BANE).level(10).learn(Ab::ENFEEBLE, 4),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(7)
            .learn(Ab::MEAT_HOOK, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    // Control: un-enfeebled Pudge casts Hook at east(1400) (1000u away < 1300) without walking!
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(1400))
        .until_cast();
    s.observe(pudge).pos.assert_eq(arena_east(400));
    s.advance(1.2.s());

    // Bare Enfeeble (-30% -> 910): Hook at 1000u away forces Pudge to walk east!
    s.hero(pudge).refresh_hero(true, true);
    s.hero(bane).cast_on(Ab::ENFEEBLE, pudge).until_cast();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(1400))
        .until_cast();
    s.observe(pudge).pos.assert_outside(arena_east(400), fx(40));
    s.advance(1.2.s());

    // L10L TalentSlot::of::<0>() (-50% -> 650): Hook at 750u away (east(1150)) forces Pudge to walk east!
    s.hero(pudge)
        .at(arena_east(400))
        .refresh_hero(true, true)
        .hold();
    s.hero(bane)
        .talent(TalentSlot::of::<0>())
        .refresh_hero(true, true)
        .cast_on(Ab::ENFEEBLE, pudge)
        .until_cast();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(1150))
        .until_cast();
    s.observe(pudge).pos.assert_outside(arena_east(400), fx(40));
    s.advance(1.2.s());

    // BKB dispels existing Enfeeble; recasting onto BKB Pudge (9.0s duration on first use) applies
    // dormant (0 dmg, full 1300 range), then resumes dealing Pure DoT once BKB expires!
    s.hero(pudge)
        .at(arena_east(400))
        .item("item_black_king_bar")
        .refresh_hero(true, true)
        .hold();
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(pudge)
        .has_effect(Ef::BANE_ENFEEBLE)
        .assert_false();

    // Advance to T=3.5s of BKB before applying Enfeeble (0.2s cast point -> lands at T=3.7s;
    // ticks at T=3.7, 4.7, ..., 8.7 during BKB, then T=9.7 after BKB expires at T=9.0s).
    s.advance(3.4.s());
    s.hero(bane).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(bane).cast_on(Ab::ENFEEBLE, pudge).until_cast();
    s.advance(1.3.s());
    s.observe(pudge).has_effect(Ef::BANE_ENFEEBLE).assert_true();
    s.observe_damage_since(m_bkb, pudge)
        .by_ability(Ab::ENFEEBLE)
        .assert_eq(0);
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(1400))
        .until_cast();
    s.observe(pudge).pos.assert_eq(arena_east(400));

    // Wait past BKB expiry (T=10.2s > 9.0s): exactly 1 tick (T=9.7s) has fired = 30 Pure dmg!
    s.advance(4.9.s());
    s.observe(pudge).debuff_immune.assert_false();
    s.observe(pudge).has_effect(Ef::BANE_ENFEEBLE).assert_true();
    s.observe_damage_since(m_bkb, pudge)
        .by_ability(Ab::ENFEEBLE)
        .assert_eq(30);
}

#[test]
fn enfeeble_dispel_linkens_lotus_and_status_resistance() {
    let (mut s, [bane, sven]) = bane_passive_vs_sven(7, &[(Ab::ENFEEBLE, 4)], 500);
    s.hero(bane).item(ItemId::HEART);
    s.hero(sven)
        .item(ItemId::HEART)
        .item(ItemId::LINKENS_SPHERE)
        .item("item_lotus_orb")
        .item("item_sange_and_yasha");
    s.advance(100.ms());

    // Linken's blocks Enfeeble.
    s.hero(bane).cast_on(Ab::ENFEEBLE, sven).until_cast();
    s.observe(sven).has_effect(Ef::BANE_ENFEEBLE).assert_false();
    s.observe(sven)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("Linken's blocked Enfeeble", 12.s()..=14.s()));

    // Lotus reflects Enfeeble onto Bane!
    s.hero(bane).refresh_hero(true, true);
    s.hero(sven)
        .use_item_on("item_lotus_orb", sven)
        .until_cast();
    s.hero(bane).cast_on(Ab::ENFEEBLE, sven).until_cast();
    s.advance(100.ms());
    s.observe(sven).has_effect(Ef::BANE_ENFEEBLE).assert_true();
    s.observe(bane).has_effect(Ef::BANE_ENFEEBLE).assert_true();

    // Basic dispel removes Enfeeble cleanly from Bane.
    s.hero(bane).dispel(false, false);
    s.advance(100.ms());
    s.observe(bane).has_effect(Ef::BANE_ENFEEBLE).assert_false();

    // Status resistance (SnY 16% on Sven): 9.0 * 0.84 = 7.56s -> active at 7.1s, gone at 7.9s!
    s.advance(7.0.s());
    s.observe(sven).has_effect(Ef::BANE_ENFEEBLE).assert_true();
    s.advance(0.8.s());
    s.observe(sven).has_effect(Ef::BANE_ENFEEBLE).assert_false();
}

/// Only the number shown keeps the damage of items whole: a hit loses the share of all of it.
#[test]
fn enfeeble_cuts_the_item_damage_of_a_hit_too() {
    let (mut s, [bane, pudge, lina]) = TestServer::arena([
        Seat::rad(HeroId::BANE)
            .level(7)
            .learn(Ab::ENFEEBLE, 4)
            .east(-300),
        Seat::dire(HeroId::PUDGE).item("item_relic"),
        Seat::rad(HeroId::LINA).east(130).item("item_heart"),
    ])
    .passive()
    .build();
    s.hero(bane).cast_on(Ab::ENFEEBLE, pudge).until_cast();
    s.observe(pudge).attack_damage.assert_eq(77);

    // Pudge 70..=76 and Relic 55, against Lina's 3.5 armor (x0.82645).
    let before = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit().stop();
    s.observe_damage_since(before, lina)
        .assert_in(Interval::data(
            "(125..=131) * 0.3 * 0.82645 = 31.0..=32.5; a cut of the base alone leaves 63",
            30..=33,
        ));
}

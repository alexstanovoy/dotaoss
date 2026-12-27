//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Spellslinger (`item_spellslinger`,
//! Tier 2 neutral artifact).
//!
//! Covers: restoring 20% of hero-ability mana spent over 8 s in 4 pulses every 2 s
//! (`restore_tickrate = 2`) with >=3 mid-beat timeline reads at t=1.0 s, 2.5 s, 4.5 s, 6.5 s,
//! 8.5 s, and post-expiry t=10.5 s vs a control hero, stacking across multiple ability casts,
//! restoring 20% of the Kaya & Sange-reduced cost, Break invariance, ignoring active-item mana
//! (`item_dagon`), and non-VScript Tier 2 Madstone + Dormant Curio (26% restore) checks.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, item};

#[test]
fn spellslinger_restores_20pct_ability_mana_over_8s_in_2s_pulses_and_stacks_casts() {
    // L2 Lina (STR 23.4, AGI 23.4, INT 31.8 -> base mana ~456; learn R1 Dragon Slave (90 mana)
    // + R1 Light Strike Array (100 mana) = 190 mana spent -> 20% = 38 mana over 8 s = +9.5/pulse!).
    // Compare ctrl vs slinger (with Break active to confirm Break invariance!).
    let (mut s, [ctrl, slinger, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(2)
            .learn(Ab::DRAGON_SLAVE, 1)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 1),
        Seat::rad(HeroId::LINA)
            .offset(0, 150)
            .level(2)
            .learn(Ab::DRAGON_SLAVE, 1)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 1)
            .neutral(2, "item_spellslinger", Some(item("item_enhancement_alert"))),
        Seat::dire(HeroId::EARTHSHAKER).east(1000),
    ])
    .passive()
    .build();

    // L2 Lina INT = 28 + 3.8 = 31.8 (max_mana = 459, mana_regen ~1.59/s).
    // Cast Dragon Slave (90) + Light Strike Array (100) = 190 mana simultaneously on ctrl & slinger
    // so pulse #1 is well past t = 0.5 s and all 4 pulses complete cleanly by t = 8.5 s (+38.0 mana!).
    s.hero(slinger).break_passives(10.s());
    s.hero(ctrl).cast_on(Ab::DRAGON_SLAVE, arena_east(600));
    s.hero(slinger)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(600))
        .until_cast();
    s.hero(ctrl)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(500));
    s.hero(slinger)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(500))
        .until_cast();

    // Mid-beat #1: t = 0.5 s after LSA (~1.0 s after Dragon Slave — cleanly before pulse #1 at 2.0 s!).
    s.advance(500.ms());
    s.observe(ctrl)
        .mana
        .assert_in(Interval::data("ctrl at t=0.5s: ~271", 268..=275));
    s.observe(slinger).mana.assert_in(Interval::data(
        "slinger at t=0.5s before pulse #1: ~271",
        268..=275,
    ));

    // Mid-beat #2: t = 2.5 s (pulse #1 landed for both spells -> +9.5 vs ctrl ~274).
    s.advance(2.0.s());
    s.observe(ctrl)
        .mana
        .assert_in(Interval::data("ctrl at t=2.5s: ~274", 270..=278));
    s.observe(slinger)
        .mana
        .assert_in(Interval::data("slinger at t=2.5s (+9.5): ~283", 279..=288));

    // Mid-beat #3: t = 4.5 s (pulse #2 landed -> +19.0).
    s.advance(2.0.s());
    s.observe(slinger)
        .mana
        .assert_in(Interval::data("slinger at t=4.5s (+19.0): ~295", 291..=300));

    // Mid-beat #4: t = 6.5 s (pulse #3 landed -> +28.5).
    s.advance(2.0.s());
    s.observe(slinger)
        .mana
        .assert_in(Interval::data("slinger at t=6.5s (+28.5): ~308", 303..=313));

    // Post-expiry beat #5: t = 8.5 s (all 4 pulses landed: +38.0 total -> ~321 vs ctrl ~283!).
    s.advance(2.0.s());
    s.observe(ctrl)
        .mana
        .assert_in(Interval::data("ctrl at t=8.5s: ~283", 279..=288));
    s.observe(slinger)
        .mana
        .assert_in(Interval::data("slinger at t=8.5s (+38.0): ~321", 316..=326));

    // Confirm no 5th pulse after 8.0 s expiry (+2.0 s gives only ~3.2 regen -> ~324).
    s.advance(2.0.s());
    s.observe(slinger).mana.assert_in(Interval::data(
        "slinger at t=10.5s (no 5th pulse, +3.2 regen only)",
        319..=329,
    ));
}

#[test]
fn spellslinger_ignores_active_item_mana_spent() {
    // `slinger_ab` proves Spellslinger works in this scenario: Dragon Slave (90 mana) restores
    // 18 over 8 s. `ctrl` and `slinger` cast Dagon 1 (120 mana) from 833 max mana at 1.7/s regen:
    // 833 - 120 + 8.5 s * 1.7 = 727.45 without any restore (751.45 if Spellslinger took the item).
    let (mut s, [ctrl, slinger, slinger_ab, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item(ItemId::DAGON),
        Seat::rad(HeroId::LINA)
            .offset(0, 150)
            .item(ItemId::DAGON)
            .neutral(2, "item_spellslinger", Some(item("item_enhancement_alert"))),
        Seat::rad(HeroId::LINA)
            .offset(0, -150)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1)
            .neutral(2, "item_spellslinger", Some(item("item_enhancement_alert"))),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(slinger_ab)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(600))
        .until_cast();
    s.hero(ctrl).use_item_on(ItemId::DAGON, foe).until_cast();
    s.hero(slinger).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(8.5.s());
    s.observe(slinger_ab).mana.assert_in(Interval::data(
        "control: 411 - 90 + 18 restore + ~8.6 s * 1.4 regen = ~351",
        350..=352,
    ));
    s.observe(ctrl).mana.assert_in(Interval::data(
        "control: 833 - 120 + 8.5 s * 1.7 = 727.45",
        727..=728,
    ));
    s.observe(slinger).mana.assert_in(Interval::data(
        "Spellslinger restores 0 on an item cast: 727.45",
        727..=728,
    ));
}

#[test]
fn spellslinger_restores_20pct_of_the_kaya_and_sange_reduced_mana_cost() {
    // Kaya & Sange cuts Dragon Slave's 90 mana by 25% to 67.5; Spellslinger restores 20% of the
    // mana actually spent: 13.5 (live 7029: 572 vs control 559 after 8.5 s).
    let (mut s, [ctrl, slinger, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1)
            .item("item_kaya_and_sange"),
        Seat::rad(HeroId::LINA)
            .offset(0, 150)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1)
            .item("item_kaya_and_sange")
            .neutral(2, "item_spellslinger", Some(item("item_enhancement_alert"))),
        Seat::dire(HeroId::EARTHSHAKER).east(1500),
    ])
    .passive()
    .build();

    s.hero(ctrl).cast_on(Ab::DRAGON_SLAVE, arena_east(600));
    s.hero(slinger)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(600))
        .until_cast();
    s.advance(8.5.s());
    s.observe(ctrl)
        .mana
        .assert_in(Interval::data("control after 8.5 s (live 559)", 559..=559));
    s.observe(slinger).mana.assert_in(Interval::data(
        "control + 20% of 67.5 = 13.5 (live 572)",
        572..=572,
    ));
}

#[test]
#[ignore = "pv3 RED: Basic Dispel does not halt Spellslinger pending mana restoration (live Dota 7029 act dispelled mana=522 matching ctrl 523, dotaoss SOFT 552 matching undispelled 552)"]
fn spellslinger_mana_restoration_stops_after_basic_dispel() {
    // L6 Lina with R1 Laguna Blade (200 mana -> 20% = 40 mana restore over 8s).
    let (mut s, [ctrl, undispelled, dispelled, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).level(6).learn(Ab::LAGUNA_BLADE, 1),
        Seat::rad(HeroId::LINA)
            .offset(0, 150)
            .level(6)
            .learn(Ab::LAGUNA_BLADE, 1)
            .neutral(2, "item_spellslinger", Some(item("item_enhancement_alert"))),
        Seat::rad(HeroId::LINA)
            .offset(0, 300)
            .level(6)
            .learn(Ab::LAGUNA_BLADE, 1)
            .neutral(2, "item_spellslinger", Some(item("item_enhancement_alert"))),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(14)
            .items([ItemId::HEART; 3]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(ctrl).cast_on(Ab::LAGUNA_BLADE, foe);
    s.hero(undispelled).cast_on(Ab::LAGUNA_BLADE, foe);
    s.hero(dispelled)
        .cast_on(Ab::LAGUNA_BLADE, foe)
        .until_cast();
    s.advance(500.ms());

    // Enemy Basic Dispel on `dispelled` removes modifier_spellslinger_restore before pulse 1.
    s.basic_dispel_buffs_on(foe, dispelled);
    s.advance(8.5.s());

    // L6 Lina (INT 47 -> max_mana 639, mana_regen ~3.55/s): R1 Laguna Blade costs 150 mana
    // (639 - 150 = 489), + ~9.0s * 3.55 ~= +32 regen -> ~522..524 bare, ~552..553 with Spellslinger (+30).
    // Control: bare ctrl ends at ~522..524 mana; undispelled Spellslinger ends at ~552..553 (+30).
    s.observe(ctrl).mana.assert_in(Interval::data(
        "control: bare Lina mana after 9.0s (~522..524)",
        520..=526,
    ));
    s.observe(undispelled).mana.assert_in(Interval::data(
        "control: undispelled Spellslinger restores 20% of 150 = +30 (~552..553)",
        550..=556,
    ));
    // Subject: basic-dispelled Spellslinger restores 0 mana (matches bare ctrl ~522..524).
    s.observe(dispelled).mana.assert_in(Interval::data(
        "basic-dispelled Spellslinger restores 0 mana (~522..524)",
        520..=526,
    ));
}

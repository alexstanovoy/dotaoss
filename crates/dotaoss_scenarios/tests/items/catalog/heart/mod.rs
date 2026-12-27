//! Comprehensive parity scenarios for Heart of Tarrasque (`item_heart` +
//! `item_recipe_heart`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 5300 (`item_reaver` 2800 + `item_ring_of_tarrasque` 1700 +
//! `item_recipe_heart` 800).
//! Carried: `+40` STR (`+800` HP, `+4.0` STR HP/s), `+1.0%` max HP/s regen,
//! `+1.5%` missing HP/s regen (does NOT disable on hero damage in 7.42a).

mod legacy_non_vscript;

use dotaoss_proto::{DamageKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn heart_recipe_combine_40_str_missing_hp_regen_timeline_and_no_damage_disable() {
    // L1 Lion: STR 18 (max_hp 560, hp_regen 2.3/s).
    // With Heart: +40 STR -> max_hp = 1360, flat regen = 2.3 + 4.0 = 6.3/s,
    // +1% max HP = 13.6/s (subtotal 19.9/s) + 1.5% missing HP/s.
    // From HP = 200 (missing 1160): initial rate = 19.9 + 17.4 = 37.3 HP/s;
    // integrating dy/dt = 19.9 + 0.015*(1360 - y) over t = 2s, 4s, 6s:
    // y(t) = (1360 + 19.9/0.015) - (1160 + 1326.67) * e^(-0.015*t)
    // t=2s: +73.5 -> ~273.5; t=4s: +144.8 -> ~344.8; t=6s: +214.0 -> ~414.0.
    let (mut s, [lion, foe]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::SVEN).east(400)])
            .passive()
            .build();

    s.hero(lion).item("item_recipe_heart");
    s.advance(100.ms());
    s.observe(lion).item("item_recipe_heart").has.assert_true();
    s.observe(lion).max_hp.assert_eq(560);

    s.hero(lion)
        .item("item_reaver")
        .item("item_ring_of_tarrasque");
    s.advance(200.ms());
    s.observe(lion).item("item_heart").has.assert_true();
    s.observe(lion).item("item_recipe_heart").has.assert_false();
    s.observe(lion).max_hp.assert_eq(1360);

    // 3 mid-beat timeline reads verifying 1% max HP + 1.5% missing HP regen curve.
    s.hero(lion).set_vitals(Some(200), None);
    let hp0 = s.observe(lion).hp;
    s.advance(2.s());
    (s.observe(lion).hp - hp0.clone())
        .assert_in(Interval::data("t=2 s Heart regen ~73.5 HP", 70..=77));
    s.advance(2.s());
    (s.observe(lion).hp - hp0.clone())
        .assert_in(Interval::data("t=4 s Heart regen ~144.8 HP", 141..=149));
    s.advance(2.s());
    (s.observe(lion).hp - hp0).assert_in(Interval::data("t=6 s Heart regen ~214.0 HP", 209..=219));

    // Hero damage does NOT disable Heart regen in Dota 7.42a!
    s.hero(lion).set_vitals(Some(500), None);
    s.hero(foe).hit(lion, 100, DamageKind::Pure);
    s.advance(100.ms());
    let hp_hit = s.observe(lion).hp; // ~403
    s.advance(3.s());
    // At ~403 HP (missing 957): rate ~ 19.9 + 14.35 = 34.25/s -> ~100 HP over 3 s!
    (s.observe(lion).hp - hp_hit).assert_in(Interval::data(
        "uninterrupted Heart regen after hero hit (~100 HP in 3 s)",
        96..=105,
    ));
}

#[test]
fn heart_duplicate_stacking_break_mute_backpack_drop_and_manta_illusions() {
    // Two Hearts on L1 Lion: +80 STR -> max_hp = 2160.
    // Verify whether 1% max + 1.5% missing HP regen stacks across 2 Hearts, plus Break/Mute/Backpack/Illusions.
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).items(["item_heart", "item_heart"]),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();

    s.observe(lion).max_hp.assert_eq(2160);
    // Two Hearts: +80 STR (2160 max_hp, 10.3/s flat regen), 2% max HP (43.2/s, stacks) + 1.5% missing HP
    // (non-stacking) = ~82.9/s initial -> exact ~243 HP over 3 s in both live Dota 7029 and dotaoss!
    s.hero(lion).set_vitals(Some(200), None);
    let hp0 = s.observe(lion).hp;
    s.advance(3.s());
    (s.observe(lion).hp - hp0).assert_in(Interval::data(
        "2x Heart 3 s regen from 200/2160 HP (~243 HP)",
        238..=248,
    ));

    // Drop one Heart -> back to 1360 max_hp; Break and Mute do NOT disable Heart regen.
    s.hero(lion).drop_item("item_heart", arena_east(-40));
    s.advance(200.ms());
    s.observe(lion).max_hp.assert_eq(1360);
    s.hero(lion)
        .set_vitals(Some(200), None)
        .break_passives(4.s())
        .mute(4.s());
    let hp_bm = s.observe(lion).hp;
    s.advance(3.s());
    (s.observe(lion).hp - hp_bm).assert_in(Interval::data(
        "Heart regen unaffected by Break + Mute (~109 HP in 3 s)",
        105..=114,
    ));

    // Backpack removes +40 STR (max_hp -> 560) and % regen; unbackpack restores after 6 s mute.
    s.advance(1.2.s());
    s.hero(lion).backpack("item_heart", 0);
    s.advance(200.ms());
    s.observe(lion).max_hp.assert_eq(560);
    s.hero(lion).set_vitals(Some(200), None);
    let hp_bp = s.observe(lion).hp;
    s.advance(4.s());
    (s.observe(lion).hp - hp_bp).assert_in(Interval::data(
        "backpacked Lion base 2.3/s * 4 s = 9.2 HP",
        8..=11,
    ));
    s.hero(lion).unbackpack("item_heart", 0);
    s.advance(6.5.s());
    s.observe(lion).max_hp.assert_eq(1360);

    // Manta illusions inherit +40 STR (+800 max_hp: 560 + 200 Manta + 800 Heart = 1560).
    s.hero(lion).item("item_manta");
    s.advance(100.ms());
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illu0 = s.illusion(lion, 0);
    s.observe(illu0).max_hp.assert_eq(1560);
}

/// Live Dota 7029: Manta illusions inherit Heart of Tarrasque's `1.0%` max HP + `1.5%` missing HP
/// regeneration alongside its `+40` STR (L1 Axe + Heart + Manta: `1700` max HP, ~`49` HP/s from
/// `200` HP -> ~`96` HP gained over 2s vs ~`20` HP without Heart regen).
#[test]
fn heart_manta_illusion_inherits_percent_max_and_missing_hp_regen() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).items(["item_heart", "item_manta"]),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();

    s.hero(axe).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(axe, 0);
    s.observe(ill).max_hp.assert_eq(1700);

    s.unit(ill).set_vitals(Some(200), None);
    let hp0 = s.observe(ill).hp;
    s.advance(2.s());
    (s.observe(ill).hp - hp0).assert_in(Interval::data(
        "Axe Manta illusion inherits Heart 1% max + 1.5% missing HP regen (~96 HP in 2s)",
        90..=104,
    ));
}

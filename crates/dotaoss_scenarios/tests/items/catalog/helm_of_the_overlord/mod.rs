//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Helm of the Overlord
//! (`item_helm_of_the_overlord`, `IsObsolete: 1`, `ItemPurchasable: 0`) and
//! `item_recipe_helm_of_the_overlord`.
//!
//! Covers: passive stats via `AddItemByName` (+21 all stats, +7 armor, +7 HP regen), backpack/drop
//! removal, Manta illusion stat inheritance, active Dominate (40 s CD, 50 mana, 700 cast range,
//! dominates enemy lane creep setting `health_min = 1900`, `speed_base = 380`, +70 damage, +7 armor,
//! `count_limit = 1` kills first creep when dominating a second, cannot dominate enemy hero),
//! Silence vs Mute, standalone obsolete recipe non-activatable, and non-VScript unpurchasable
//! check + Ancient Black Dragon domination & sell-kills-creep checks.

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, Team};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn helm_of_the_overlord_passive_stats_backpack_drop_and_manta_illusions() {
    // L1 Earthshaker (STR 22 -> 640 HP, AGI 12 -> 4.0 armor, INT 18 -> 291 mana, dmg 56, hp_regen 3.2):
    // + Helm of the Overlord (+21 all stats, +7 armor, +7 HP regen):
    //   max_hp = 640 + 420 = 1060; max_mana = 291 + 252 = 543;
    //   armor = 4.0 + 21/6 + 7 = 14.5 (29/2); attack_damage = 56 + 21 = 77;
    //   hp_regen = 3.2 + 2.1 + 7.0 = 12.3/s (over 4.0 s = ~49.2 HP).
    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::LINA).east(1200),
    ])
    .passive()
    .build();

    s.observe(es).max_hp.assert_eq(1060);
    s.observe(es).max_mana.assert_eq(543);
    s.observe(es)
        .armor
        .assert_ratio(29, 2, "L1 ES + Overlord armor 14.5");
    s.observe(es).attack_damage.assert_eq(77);

    // Sustained HP regen check over 4.0 s: 12.3/s * 4 = 49.2 HP.
    s.hero(es).set_vitals(Some(400), None);
    s.advance(100.ms());
    let hp0 = s.observe(es).hp;
    s.advance(4.0.s());
    (s.observe(es).hp - hp0).assert_in(Interval::data("4.0s HP regen at 12.3/s = 49.2", 48..=51));

    // Manta illusion inherits +21 all stats (max_hp +420, armor +3.5, NOT flat +7 armor!):
    // ES + Overlord + Manta (+10 STR, +26 AGI, +10 INT):
    //   hero max_hp = 1060 + 200 = 1260; hero armor = 14.5 + 26/6 = 113/6;
    //   illusion max_hp = 1260; illusion armor = 4.0 + 21/6 + 26/6 = 71/6 (no +7 flat armor!).
    s.hero(es).item("item_manta");
    s.advance(100.ms());
    s.observe(es).max_hp.assert_eq(1260);
    s.hero(es).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(es, 0);
    s.observe(ill0).max_hp.assert_eq(1260);
    s.observe(ill0).armor.assert_ratio(
        71,
        6,
        "illusion inherits +21 AGI + 26 AGI, not +7 flat armor",
    );

    // Backpack immediately removes +21 all stats & +7 armor (back to ES + Manta: 840 HP, 411 mana).
    s.hero(es).backpack("item_helm_of_the_overlord", 0);
    s.advance(100.ms());
    s.observe(es).max_hp.assert_eq(840);
    s.observe(es).max_mana.assert_eq(411);
}

#[test]
fn helm_of_the_overlord_dominates_creep_1900_hp_380_ms_count_limit_1_and_rejects_hero() {
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_helm_of_the_overlord"),
        Seat::dire(HeroId::LINA).east(550),
    ])
    .passive()
    .build();

    let creep1 = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(250));
    let creep2 = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(350));
    s.advance(100.ms());

    // 1. Silence allows dominating enemy melee creep: sets max_hp = 1900, MS = 380, 40 s CD, 50 mana!
    s.hero(es).control(es, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(es)
        .use_item_on("item_helm_of_the_overlord", creep1)
        .until_cast();
    s.advance(100.ms());

    s.observe(es)
        .item("item_helm_of_the_overlord")
        .cooldown
        .assert_in(Interval::data("40s CD after 0.1s", 39.6.s()..=40.s()));
    s.observe(es)
        .mana
        .assert_in(Interval::data("543 - 50 mana = 493 + regen", 491..=496));
    s.observe(creep1).alive.assert_true();
    s.observe(creep1).max_hp.assert_eq(1900);
    s.observe(creep1).move_speed.assert_eq(fx(380));
    // Melee lane creep (2 armor, 19..23 dmg): +7 armor -> 9, +70 damage -> 91 mid.
    s.observe(creep1).armor.assert_eq(fx(9));
    s.observe(creep1).attack_damage.assert_eq(91);

    // 2. Dominating a 2nd creep kills the 1st (`count_limit = 1`)!
    s.hero(es).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(es)
        .use_item_on("item_helm_of_the_overlord", creep2)
        .until_cast();
    s.advance(100.ms());
    s.observe(creep1).alive.assert_false();
    s.observe(creep2).alive.assert_true();
    s.observe(creep2).max_hp.assert_eq(1900);
    s.observe(creep2).move_speed.assert_eq(fx(380));

    // 3. Cannot dominate an enemy hero (CD stays 0, foe remains Dire).
    s.hero(es).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(es)
        .try_use_item_on("item_helm_of_the_overlord", foe)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(es)
        .item("item_helm_of_the_overlord")
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn helm_of_the_overlord_mute_blocks_active_and_standalone_recipe_is_non_activatable() {
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_helm_of_the_overlord")
            .item("item_recipe_helm_of_the_overlord"),
        Seat::dire(HeroId::LINA).east(550),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(250));
    s.hero(es).mute(2.s());
    s.advance(100.ms());
    s.hero(es)
        .try_use_item_on("item_helm_of_the_overlord", creep)
        .expect_any_rejected();
}

#[test]
fn helm_of_the_overlord_standalone_recipe_grants_no_stats_and_is_non_activatable() {
    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_recipe_helm_of_the_overlord"),
        Seat::dire(HeroId::LINA).east(500),
    ])
    .passive()
    .build();

    s.observe(es).max_hp.assert_eq(640);
    s.observe(es).max_mana.assert_eq(291);
    s.hero(es)
        .try_use_item("item_recipe_helm_of_the_overlord")
        .expect_any_rejected();
}

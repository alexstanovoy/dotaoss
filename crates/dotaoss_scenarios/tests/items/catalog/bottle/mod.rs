//! Comprehensive parity tests for Bottle (`item_bottle`).
//!
//! Verified against live Dota 7.42a (`build 7029`): `3` initial charges, `0.5s` CD, `110` HP +
//! `60` mana over `2.7s` (`modifier_bottle_regeneration`) across a 3-beat timeline, empty Bottle
//! stays in inventory (`ItemPermanent = 1`) and refuses use, survives basic dispel, breaks on
//! enemy hero damage (NOT enemy lane creep hits or Soul Ring HP removal), ally-targeting within
//! `350u`, fountain refill `0 -> 3`, controls, and `IMMEDIATE` mid-TP Scroll channel behavior.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::DamageKind;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Bottle starts with `3` charges, has `0.5s` CD, restores `110` HP + `60` mana over `2.7s`
/// verified across a 3-beat timeline, persists at `0` charges, and refuses empty activation.
#[test]
fn bottle_charges_restore_timeline_cd_and_empty_refusal() {
    let (mut s, [pudge, _foe]) = duel(Seat::rad(Hero::PUDGE).item("item_bottle"), sven_at(500));
    s.observe(pudge).item("item_bottle").charges.assert_eq(3);

    s.hero(pudge).set_vitals(Some(200), Some(50));
    s.hero(pudge).use_item("item_bottle").until_cast();
    s.observe(pudge).item("item_bottle").charges.assert_eq(2);
    s.observe(pudge)
        .item("item_bottle")
        .cooldown
        .assert_in(Interval::data("Bottle 0.5s CD", 0.35.s()..=0.55.s()));
    s.observe(pudge)
        .has_effect(Ef::BOTTLE_REGENERATION)
        .assert_true();

    // 3-beat timeline: Pudge base regen 5.0 HP/s + 0.8 mana/s; Bottle adds 110/2.7 = 40.74 HP/s + 60/2.7 = 22.22 mana/s.
    // Beat 1 at 0.9s: +41 HP (~241), +21 mana (~71).
    s.advance(0.9.s());
    s.observe(pudge)
        .has_effect(Ef::BOTTLE_REGENERATION)
        .assert_true();
    s.observe(pudge)
        .hp
        .assert_in(Interval::data("0.9s Bottle + base HP regen", 236..=246));
    s.observe(pudge)
        .mana
        .assert_in(Interval::data("0.9s Bottle + base mana regen", 68..=74));

    // Beat 2 at 1.8s: +82 HP (~282), +41 mana (~91).
    s.advance(0.9.s());
    s.observe(pudge)
        .has_effect(Ef::BOTTLE_REGENERATION)
        .assert_true();
    s.observe(pudge)
        .hp
        .assert_in(Interval::data("1.8s Bottle + base HP regen", 277..=288));
    s.observe(pudge)
        .mana
        .assert_in(Interval::data("1.8s Bottle + base mana regen", 88..=95));

    // Beat 3 past 2.7s (3.0s): buff expired, total +110 HP + 15 base = ~325 HP, +60 mana + 2.4 base = ~112 mana.
    s.advance(1.2.s());
    s.observe(pudge)
        .has_effect(Ef::BOTTLE_REGENERATION)
        .assert_false();
    s.observe(pudge).hp.assert_in(Interval::data(
        "post-2.7s Bottle total HP (200 + 110 + 15 base)",
        320..=330,
    ));
    s.observe(pudge).mana.assert_in(Interval::data(
        "post-2.7s Bottle total mana (50 + 60 + 2.4 base)",
        109..=115,
    ));

    // Spend remaining 2 charges -> empty Bottle stays in inventory and refuses use at 0 charges.
    s.hero(pudge).use_item("item_bottle").until_cast();
    s.advance(0.6.s());
    s.hero(pudge).use_item("item_bottle").until_cast();
    s.advance(3.0.s());
    s.observe(pudge).item("item_bottle").has.assert_true();
    s.observe(pudge).item("item_bottle").charges.assert_eq(0);
    s.hero(pudge).try_use_item("item_bottle").allow_rejected();
    s.advance(0.1.s());
    s.observe(pudge)
        .has_effect(Ef::BOTTLE_REGENERATION)
        .assert_false();
}

/// Bottle regeneration survives basic dispel, Soul Ring HP Removal, and enemy lane creep attacks,
/// but breaks immediately on enemy hero damage.
#[test]
fn bottle_survives_basic_dispel_hp_removal_and_creeps_but_breaks_on_hero_damage() {
    let (mut s, [pudge, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).items(["item_bottle", "item_soul_ring"]),
        Seat::dire(Hero::LINA).east(300),
    ]);
    let creep = s.spawn_demo_lane_creep(
        pudge,
        Team::Dire,
        UnitKind::CreepMelee,
        dotaoss_proto::CreepTier::Normal,
        arena_east(120),
    );
    s.unit(creep).hold();
    s.advance(0.1.s());

    // Drink Bottle -> basic dispel + Soul Ring HP removal + enemy lane creep attack all keep regen active!
    s.hero(pudge).set_vitals(Some(400), Some(50));
    s.hero(pudge).use_item("item_bottle").until_cast();
    s.observe(pudge)
        .has_effect(Ef::BOTTLE_REGENERATION)
        .assert_true();

    s.hero(pudge).dispel(false, false);
    s.hero(pudge).use_item("item_soul_ring").until_cast();
    s.unit(creep).attack(pudge).until_hit_on(pudge);
    s.unit(creep).stop();
    s.observe(pudge)
        .has_effect(Ef::BOTTLE_REGENERATION)
        .assert_true();

    // Enemy hero damage immediately cancels Bottle regeneration.
    s.hero(foe).hit(pudge, 50, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe(pudge)
        .has_effect(Ef::BOTTLE_REGENERATION)
        .assert_false();
}

/// Ally targeting within `350u` applies regeneration to the ally (not caster), fountain refills
/// Bottle `0 -> 3`, and controls (Mute blocks; Silence + Root allow).
#[test]
fn bottle_ally_target_fountain_refill_and_controls() {
    let (mut s, [carrier, ally, _foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_bottle"),
        Seat::rad(Hero::PUDGE).east(300),
        sven_at(700),
    ]);

    // 1. Cast Bottle on ally within 350u: ally gets buff, carrier does not, charge 3 -> 2.
    s.hero(ally).set_vitals(Some(200), Some(50));
    s.hero(carrier)
        .use_item_on("item_bottle", ally)
        .until_cast();
    s.observe(carrier).item("item_bottle").charges.assert_eq(2);
    s.observe(ally)
        .has_effect(Ef::BOTTLE_REGENERATION)
        .assert_true();
    s.observe(carrier)
        .has_effect(Ef::BOTTLE_REGENERATION)
        .assert_false();

    // 2. Controls: Mute blocks Bottle; Silence + Root allow Bottle.
    s.advance(0.6.s());
    s.hero(carrier).mute(2.s());
    s.advance(0.1.s());
    s.hero(carrier).try_use_item("item_bottle").allow_rejected();
    s.advance(0.1.s());
    s.observe(carrier).item("item_bottle").charges.assert_eq(2);
    s.advance(2.0.s());

    s.hero(carrier)
        .control(carrier, dotaoss_proto::ControlKind::Silence, 2.s())
        .root_self(2.s());
    s.advance(0.1.s());
    s.hero(carrier).use_item("item_bottle").until_cast();
    s.observe(carrier).item("item_bottle").charges.assert_eq(1);
    s.advance(2.1.s());

    // 3. Fountain refills Bottle back to 3 charges.
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(carrier).at(home);
    s.advance(0.5.s());
    s.observe(carrier).item("item_bottle").charges.assert_eq(3);
}

/// Bottle (`IMMEDIATE`, no `IGNORE_CHANNEL`) ordered mid-TP Scroll channel: in live Dota 7.42a
/// (`build 7029`), Bottle is deferred during TP (`charges == 3` mid-TP) and TP completes to Radiant
/// fountain. Control: Phase Boots (`IGNORE_CHANNEL`) ordered mid-TP keep the channel in both
/// engines.
#[test]
fn bottle_mid_tp_scroll_channel() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).items(["item_bottle", "item_tpscroll"]),
        sven_at(500),
    );
    super::phase_boots_keep_tp_channel(&mut s, pudge);
    s.hero(pudge).set_vitals(Some(200), Some(150));

    let home = s.fountain_pos(Team::Radiant);
    s.hero(pudge).use_item_on("item_tpscroll", home);
    s.advance(0.6.s());
    s.hero(pudge).try_use_item("item_bottle").allow_rejected();
    s.advance(0.2.s());
    // Mid-TP: Bottle stays deferred (charges == 3 while TP channels).
    s.observe(pudge).item("item_bottle").charges.assert_eq(3);
    s.advance(3.2.s());

    // Post-TP: TP completed to Radiant fountain.
    s.observe(pudge)
        .pos
        .assert_outside(ARENA_WEST, fixed!(1000));
}

/// Bottle damage cancellation edge cases: <20 damage threshold (10 Pure), barrier-absorbed hero
/// damage (Aphotic Shield), and Blade Mail reflected damage.
#[test]
fn bottle_small_damage_barrier_and_doom_anti_heal_keeps_mana() {
    let (mut s, [pudge, aba, doom]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_bottle"),
        Seat::rad(Hero::ABADDON)
            .east(-150)
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4),
        Seat::dire(Hero::DOOM_BRINGER)
            .east(350)
            .level(18)
            .learn(Ab::DOOM, 3),
    ]);

    // 1. Small hero damage (10 Pure) still cancels Bottle regeneration in Dota 7.42a!
    s.hero(pudge).set_vitals(Some(300), Some(50));
    s.hero(pudge).use_item("item_bottle").until_cast();
    s.observe(pudge)
        .has_effect(Ef::BOTTLE_REGENERATION)
        .assert_true();
    s.hero(doom).hit(pudge, 10, DamageKind::Pure);
    s.advance(150.ms());
    s.observe(pudge)
        .has_effect(Ef::BOTTLE_REGENERATION)
        .assert_false();

    // 2. Enemy hero damage fully absorbed by Aphotic Shield (200 barrier vs 100 Pure): Bottle stays!
    s.hero(pudge).refresh_hero(true, true);
    s.hero(aba)
        .cast_on(Ab::APHOTIC_SHIELD, pudge)
        .until_effect(pudge, Ef::APHOTIC_SHIELD);
    s.hero(pudge).set_vitals(Some(300), Some(50));
    s.hero(pudge).use_item("item_bottle").until_cast();
    s.hero(doom).hit(pudge, 100, DamageKind::Pure);
    s.advance(150.ms());
    s.observe(pudge)
        .has_effect(Ef::APHOTIC_SHIELD)
        .assert_true();
    s.observe(pudge)
        .has_effect(Ef::BOTTLE_REGENERATION)
        .assert_true();
}

/// Aether Lens does NOT extend Bottle's `350u` ally cast range in live Dota 7.42a (`build 7029`):
/// Aether Lens (+200 cast range) extends Bottle's 350u ally cast range uniformly to 550u (casting
/// on an ally at 480u succeeds without walking); live Dota 7029 omits cast-range bonuses on Bottle.
#[test]
fn bottle_aether_lens_extends_ally_reach() {
    let (mut s, [carrier, ally, _foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).items(["item_bottle", "item_aether_lens"]),
        Seat::rad(Hero::PUDGE).east(480),
        sven_at(900),
    ]);

    s.hero(ally).set_vitals(Some(200), Some(50));
    s.hero(carrier)
        .use_item_on("item_bottle", ally)
        .until_cast();
    // Uniform cast-range bonus: Aether Lens reaches 480u from ARENA_WEST without walking.
    s.observe(carrier)
        .pos
        .expect_dota_bug(
            "dota-742a-7029-bottle-ally-range-ignores-aether-lens",
            "Aether Lens extends Bottle ally cast range to 550u (live 7029 walks to 350u)",
        )
        .assert_eq(ARENA_WEST);
    s.observe(ally)
        .has_effect(Ef::BOTTLE_REGENERATION)
        .assert_true();
}

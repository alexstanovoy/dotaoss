//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Pavise (`item_pavise`)
//! and its paid recipe (`item_recipe_pavise`).

mod legacy_non_vscript;

use std::time::Duration;

use dotaoss_proto::{DamageKind, EffectId, Fixed, HeroId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn pavise_recipe_combine_passive_stats_and_physical_only_barrier() {
    // Pavise (`item_pavise`, cost 1250):
    //   Recipe: item_wizard_hat (250) + item_fluffy_hat (250) + item_ring_of_protection (175) +
    //           item_recipe_pavise (575) = 1250.
    //   Passive: +3 armor, +175 max HP, +175 max mana.
    //   Active (`CD 16s`, `mana 60`, `cast_range 1000`, `duration 7.0s`, `absorb_amount 250`):
    //     Physical-only 250 barrier (after armor!), ignores Magical & Pure, basic-dispellable.
    // Lion L1: base HP 560, Mana 303, Armor 3.0.
    //   + Pavise: HP 735 (+175), Mana 478 (+175), Armor 6.0 (+3).
    //   At 6.0 armor: phys mult = 1 - 0.36/1.36 = 100/136 = 0.73529.
    //   500 raw physical -> 500 * 0.73529 = 367.65 post-armor; minus 250 Pavise barrier = 117.65 -> 117..119!
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION).level(1).east(400),
    ])
    .passive()
    .build();

    // Standalone recipe grants zero stats.
    s.hero(lion).item("item_recipe_pavise");
    s.advance(100.ms());
    s.observe(lion).item("item_recipe_pavise").has.assert_true();
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).armor.assert_eq(fx(3));

    // Combine components -> Pavise.
    s.hero(lion)
        .item("item_wizard_hat")
        .item("item_fluffy_hat")
        .item("item_ring_of_protection");
    s.advance(200.ms());
    s.observe(lion).item("item_pavise").has.assert_true();
    s.observe(lion)
        .item("item_recipe_pavise")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(735);
    s.observe(lion).max_mana.assert_eq(478);
    s.observe(lion).armor.assert_eq(fx(6));

    // Cast Pavise on self -> 60 mana cost, 16s CD, `modifier_item_pavise_shield` applied.
    s.hero(lion).use_item_on("item_pavise", lion).until_cast();
    s.observe(lion).mana.assert_in(Interval::data(
        "Pavise 60 mana cost: 478 - 60 = 418",
        417..=420,
    ));
    s.observe(lion)
        .item("item_pavise")
        .cooldown
        .assert_in(Interval::data("Pavise 16s CD", 15.5.s()..=16.0.s()));
    s.observe(lion)
        .has_effect(EffectId::PAVISE_SHIELD)
        .assert_true();

    // Pure (100) and Magical (200 * 0.72625 = 145) bypass the physical-only barrier completely!
    let mp = s.checkpoint();
    s.hero(foe).damage_on(lion, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(mp, lion).assert_eq(100);

    let mm = s.checkpoint();
    s.hero(foe).damage_on(lion, 200, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(mm, lion).assert_in(Interval::data(
        "200 magical bypasses Pavise barrier: 200 * 0.72625 = 145.25",
        145..=146,
    ));

    // Physical (500 raw * 0.73529 = 367.65 post-armor) absorbs full 250 -> 117..119 HP damage!
    s.set_hp(lion, 735);
    let mph = s.checkpoint();
    s.hero(foe).damage_on(lion, 500, DamageKind::Physical);
    s.advance(100.ms());
    s.observe_damage_since(mph, lion).assert_in(Interval::data(
        "500 phys at 6 armor = 367.65 minus 250 Pavise barrier = 117.65",
        117..=119,
    ));
}

#[test]
fn pavise_duration_dispel_ally_cast_shared_cd_and_illusion_stats() {
    // 1. Cast on ally within 1000u: lasts 7.0s (active at 5s, gone at 7.4s).
    // 2. Basic dispel removes `modifier_item_pavise_shield` and its barrier.
    // 3. Shares cooldown (`pavise`) with Solar Crest (blocks casting Solar Crest right after Pavise).
    // 4. Manta illusion inherits +175 HP and +175 mana, excludes raw +3 armor!
    let (mut s, [lion, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_pavise")
            .item("item_solar_crest"),
        Seat::rad(HeroId::LION).level(1).east(900),
        Seat::dire(HeroId::LION).level(1).east(1300),
    ])
    .passive()
    .build();

    // Cast Pavise on ally 900u away (< 1000u cast range): no walking, buff lasts 7s.
    s.hero(lion).use_item_on("item_pavise", ally).until_cast();
    s.observe(lion).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Pavise 1000u cast range reaches 900u without walking",
            fx(0)..=fx(1),
        ),
    );
    s.observe(ally)
        .has_effect(EffectId::PAVISE_SHIELD)
        .assert_true();

    // Basic dispel removes barrier on ally.
    s.dispel(ally, false, true);
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(EffectId::PAVISE_SHIELD)
        .assert_false();

    // Refresh & cast on ally again -> verify exact 7.0s duration (active at 5s, gone at 7.5s).
    s.hero(lion).refresh();
    s.advance(100.ms());
    s.hero(lion).use_item_on("item_pavise", ally).until_cast();
    s.advance(5.s());
    s.observe(ally)
        .has_effect(EffectId::PAVISE_SHIELD)
        .assert_true();
    s.advance(2.5.s());
    s.observe(ally)
        .has_effect(EffectId::PAVISE_SHIELD)
        .assert_false();

    // Manta illusion inherits +175 HP and +175 mana from Pavise, excludes raw +3 armor (and Solar Crest's raw +6 armor):
    // Lion L1 + Manta (+10 STR=200 HP, +26 AGI -> 44/6=7.333 armor, +10 INT=120 mana) + Pavise (+175 HP, +175 mana) + Solar Crest (+200 HP, +200 mana? Drop Solar Crest first for clean check).
    s.hero(lion)
        .backpack("item_solar_crest", 0)
        .item("item_manta");
    s.advance(100.ms());
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    // Lion L1 (560 HP, 303 mana) + Manta (200 HP, 120 mana, 44/6=7.333 armor) + Pavise (+175 HP, +175 mana, excludes +3 armor).
    s.observe(ill).max_hp.assert_eq(935);
    s.observe(ill).max_mana.assert_eq(598);
    s.observe(ill).armor.assert_in(Interval::data(
        "Manta illusion excludes Pavise raw +3 armor (44/6 = 7.333)",
        Fixed::from_ratio(731, 100)..=Fixed::from_ratio(736, 100),
    ));

    // Shared cooldown (`pavise`): casting Pavise blocks immediately casting Solar Crest (placed last!).
    // Unbackpack Solar Crest into an empty active slot (slot 3) so Pavise stays in slot 0.
    s.hero(lion).unbackpack("item_solar_crest", 3);
    s.advance(6.5.s());
    s.hero(lion).refresh();
    s.advance(100.ms());
    s.hero(lion).use_item_on("item_pavise", ally).until_cast();
    // Wait +200ms (6 ticks) past live's 4-tick shared-CD getter propagation so `order_taken()`
    // observes Solar Crest's pre-order cooldown > 0 rather than mistaking the propagation step
    // for order acceptance.
    s.advance(200.ms());
    s.hero(lion)
        .try_use_item_on("item_solar_crest", ally)
        .expect_any_rejected();
}

#[test]
fn pavise_recipe_non_activatable() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_recipe_pavise"),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    s.observe(lion).item("item_recipe_pavise").has.assert_true();
    s.hero(lion)
        .try_use_item("item_recipe_pavise")
        .expect_any_rejected();
}

#[test]
#[ignore = "pv3 RED: Pavise ordered mid-TP Scroll waits for the teleport to land on live Dota 7.42a (item_cd.item_pavise 0 at +1s, then the TP lands >1000u away), while dotaoss uses it at once and cancels the TP (item_cd.item_pavise 15.2s at +1s, caster still at the start)"]
fn pavise_ordered_mid_tp_scroll_waits_for_the_teleport_to_land() {
    // Live Dota 7.42a (`7029`): an item order given while a TP Scroll channels is queued until the
    // teleport lands (`IMMEDIATE | UNIT_TARGET` without `IGNORE_CHANNEL`): the item stays unused
    // mid-channel and the caster teleports, then the order runs. `dotaoss` (`match_world.rs`
    // immediate cast -> `cancel_action`) uses the item at once and cancels the TP.
    // Control: the same order outside a channel uses the item at once in both engines.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_pavise")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).east(900),
    ])
    .passive()
    .build();

    s.hero(lion).use_item_on("item_pavise", lion).until_cast();
    s.observe(lion)
        .item("item_pavise")
        .cooldown
        .assert_in(Interval::data(
            "Pavise 16s cooldown starts at once outside a channel",
            15.9.s()..=16.s(),
        ));
    s.hero(lion).stop();
    s.advance(100.ms());
    s.hero(lion).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_tpscroll", arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    s.hero(lion).use_item_on("item_pavise", lion);
    s.advance(800.ms());
    s.observe(lion)
        .item("item_pavise")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.advance(2.3.s());
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(1000));
}

#[test]
fn pavise_barrier_persists_after_backpacking_the_pavise() {
    // The Pavise barrier lives on its target: with the Pavise moved to the backpack 0.1s after
    // the self-cast, 400 physical at 3 armor (Pavise's +3 gone) = 339 still loses 250 to the
    // barrier -> 89 (equal in both engines).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_pavise")
            .item("item_heart"),
        Seat::dire(HeroId::LION).level(1).east(600),
    ])
    .passive()
    .build();

    s.hero(lion).use_item_on("item_pavise", lion).until_cast();
    s.advance(100.ms());
    s.hero(lion).backpack("item_pavise", 0);
    s.advance(800.ms());
    s.observe(lion).armor.assert_eq(fx(3));
    let m = s.checkpoint();
    s.hero(foe).damage_on(lion, 400, DamageKind::Physical);
    s.advance(100.ms());
    s.observe_damage_since(m, lion).assert_in(Interval::data(
        "400 physical at 3 armor = 338.98 minus the 250 barrier = 88.98, rounded up",
        89..=89,
    ));
}

//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Healing Lotus (`item_famango`).
//!
//! Build 7029 KV: unpurchasable (`ItemPurchasable = 0`), `ItemStackableMax = 3`,
//! `AbilityCooldown = 5`, `AbilitySharedCooldown = "famango"`, `AbilityCastRange = 400`,
//! `AbilityBehavior = IMMEDIATE | NO_TARGET | OPTIONAL_UNIT_TARGET`, `replenish_amount = 125`,
//! `ItemShareability = ITEM_FULLY_SHAREABLE`, `IsTempestDoubleClonable = 0`.
//! 3x `item_famango` auto-combines into `item_great_famango` (`ItemRecipeConsumesCharges = 1`).

mod legacy_non_vscript;

use dotaoss_proto::AbilityId as Ab;
use dotaoss_proto::{ControlKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::UnitHandle;
use dotaoss_testkit::arena_offset;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Healing Lotus restores `+125` HP and `+125` mana on self or ally within `400u`, enters a `5s`
/// self-cooldown, stacks up to 2 before 3 auto-combines into Great Healing Lotus, is blocked by
/// Mute (not Silence), and is fully shareable to allies.
#[test]
fn famango_restore_125_self_ally_auto_combine_mute_silence_and_share() {
    let (mut s, [hero, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_famango"),
        Seat::rad(HeroId::SVEN).east(250),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    // Grant 2nd stack charge after build so VScript exporter emits both AddItemByName calls.
    s.hero(hero).item("item_famango");
    s.advance(100.ms());

    // 2x Healing Lotus stack to 2 charges without combining yet.
    s.observe(hero).item("item_famango").charges.assert_eq(2);

    // Self-use restores +125 HP & +125 mana, drops to 1 charge, enters 5s CD.
    s.hero(hero).set_vitals(Some(200), Some(50));
    s.hero(hero).use_item("item_famango").until_cast();
    s.observe(hero).hp.assert_in(Interval::data(
        "Healing Lotus self +125 HP from 200 (+ ~0.1 regen)",
        325..=326,
    ));
    s.observe(hero).mana.assert_in(Interval::data(
        "Healing Lotus self +125 mana from 50 (+ ~0.05 regen)",
        175..=176,
    ));
    s.observe(hero).item("item_famango").charges.assert_eq(1);
    s.observe(hero)
        .item("item_famango")
        .cooldown
        .assert_in(Interval::data("Healing Lotus 5s CD", 4.6.s()..=5.0.s()));

    // Wait out 5s CD; Mute blocks use, Silence does NOT block ally-use (+125 HP & +125 mana on ally)!
    s.advance(5.2.s());
    s.hero(hero).mute(2.s());
    s.advance(100.ms());
    s.hero(hero).try_use_item("item_famango").allow_rejected();
    s.advance(100.ms());
    s.observe(hero).item("item_famango").has.assert_true();

    s.advance(2.1.s());
    s.hero(ally).set_vitals(Some(200), Some(50));
    s.hero(hero).control(hero, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(hero).silenced.assert_true();
    s.hero(hero).use_item_on("item_famango", ally).until_cast();
    s.observe(hero).item("item_famango").has.assert_false();
    s.observe(ally).hp.assert_in(Interval::data(
        "Healing Lotus ally +125 HP from 200 (+ ~0.1 regen)",
        325..=326,
    ));
    s.observe(ally).mana.assert_in(Interval::data(
        "Healing Lotus ally +125 mana from 50 (+ ~0.05 regen)",
        175..=176,
    ));

    // 3x Healing Lotus auto-combines into Great Healing Lotus (`ItemRecipeConsumesCharges = 1`).
    s.advance(5.2.s());
    s.hero(hero)
        .item("item_famango")
        .item("item_famango")
        .item("item_famango");
    s.advance(100.ms());
    s.observe(hero).item("item_great_famango").has.assert_true();
    s.observe(hero).item("item_famango").has.assert_false();
}

/// Healing Lotus HP restoration is amplified by Holy Locket (`+10%` passive heal amp in 7.42a ->
/// `+137.5` HP, mana stays `+125`) and reduced by Eye of Skadi (`-50%` restoration reduction ->
/// `+62.5` HP).
#[test]
fn famango_holy_locket_heal_amp_and_skadi_restoration_reduction() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_holy_locket")
            .item("item_famango"),
        Seat::dire(HeroId::LINA).east(2000).item("item_skadi"),
    ])
    .passive()
    .build();
    s.hero(hero).item("item_famango");
    s.advance(100.ms());

    // With Holy Locket (+10% passive heal amp): 125 * 1.10 = 137.5 HP from 200 -> 337..=339;
    // mana is unamplified (+125 -> 175..=176).
    s.hero(hero).set_vitals(Some(200), Some(50));
    s.hero(hero).use_item("item_famango").until_cast();
    s.observe(hero).hp.assert_in(Interval::data(
        "Healing Lotus + Holy Locket (+10% heal amp): 200 + 137.5 = 337.5",
        337..=339,
    ));
    s.observe(hero).mana.assert_in(Interval::data(
        "Healing Lotus mana not amplified by Holy Locket: 50 + 125 = 175",
        175..=176,
    ));

    // Drop Holy Locket, wait out 5s CD, take 1 Eye of Skadi attack (-50% restoration reduction),
    // then eat Healing Lotus -> 125 * 0.50 = 62.5 HP (200 -> 262..=265).
    s.hero(hero).drop_item("item_holy_locket", ARENA_WEST);
    s.advance(5.5.s());
    s.hero(foe).at(arena_east(400));
    s.advance(100.ms());
    s.hero(foe).attack(hero).until_hit();
    s.hero(foe).hold();
    s.hero(hero).set_vitals(Some(200), Some(50));
    s.hero(hero).use_item("item_famango").until_cast();
    s.observe(hero).hp.assert_in(Interval::data(
        "Healing Lotus under Skadi -50% restoration reduction: 200 + 62.5 = 262.5",
        262..=265,
    ));
}

/// A Healing Lotus eaten `0.5s` into a TP Scroll channel does not break it: live 7029 holds the
/// order until the channel ends (the Lotus is still carried at `+0.3s`), lands the TP, and eats
/// the Lotus on landing.
#[test]
fn famango_ordered_mid_tp_scroll_waits_for_the_channel() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_tpscroll")
            .item("item_famango"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();
    let fountain = super::begin_second_fountain_tp(&mut s, hero);

    s.hero(hero).try_use_item("item_famango").allow_rejected();
    s.advance(300.ms());
    s.observe(hero).item("item_famango").has.assert_true();

    s.advance(2.7.s());
    super::assert_landed_at_fountain(&mut s, hero, fountain);
    s.observe(hero).item("item_famango").has.assert_false();
}

/// Moving a Healing Lotus on its `5s` cooldown into the backpack halves its cooldown tick rate
/// (`0.5×`, leaving `~3.0s` remaining after `4s`) on live Dota 7029.
#[test]
fn famango_backpacked_cooldown_ticks_at_half_rate() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_famango"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();
    s.hero(hero).item("item_famango");
    s.advance(100.ms());

    // Control: in active slot, 5s CD enters immediately after cast.
    s.hero(hero).set_vitals(Some(200), Some(50));
    s.hero(hero).use_item("item_famango").until_cast();
    s.observe(hero)
        .item("item_famango")
        .cooldown
        .assert_in(Interval::data(
            "Control: Healing Lotus starts 5s CD",
            4.6.s()..=5.0.s(),
        ));

    // Move remaining Healing Lotus to backpack -> after 4s elapsed, 0.5x rate leaves ~3.0s!
    s.hero(hero).backpack("item_famango", 0);
    s.advance(4.s());
    s.observe(hero)
        .item("item_famango")
        .cooldown
        .assert_in(Interval::data(
            "5s CD read at the use (4.9 on live, one 0.1s read step) - 4s * 0.5 in the backpack",
            2.8.s()..=3.0.s(),
        ));
}

/// Healing Lotus and Great Healing Lotus share the `"famango"` cooldown: eating a Healing Lotus
/// puts the carried Great Healing Lotus on the same `5s`, so it cannot be used while that runs.
/// Healing Lotus and Great Healing Lotus share the `"famango"` 5 s cooldown: at `+0.5 s`, `dotaoss`
/// reads exact `4.50 s` and live 7029 reads `4.51 s` on its 10 Hz cooldown clock.
#[test]
fn famango_puts_great_famango_on_its_5s_shared_cooldown() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(5)
            .item("item_energy_booster")
            .item("item_famango")
            .item("item_great_famango"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();

    s.hero(hero).set_vitals(Some(100), Some(50));
    s.hero(hero).use_item("item_famango").until_cast();
    s.observe(hero).hp.assert_eq(225);

    s.advance(500.ms());
    s.observe(hero)
        .item("item_great_famango")
        .cooldown
        .assert_eq_10hz(4_500.ms());
    s.hero(hero)
        .try_use_item("item_great_famango")
        .allow_rejected();
    s.advance(300.ms());
    s.observe(hero).item("item_great_famango").has.assert_true();
}

/// Tempest Double does not copy Healing Lotus (`IsTempestDoubleClonable = 0`), though it copies the
/// Ogre Axe beside it.
#[test]
fn famango_is_not_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_famango", false);
}

/// Calls Lone Druid's bear, disarmed, to `at`.
fn bear_at(s: &mut TestServer, druid: SeatHandle, at: dotaoss_proto::Vec2) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).disarm_self(60.s());
    s.unit(bear).at(at).hold();
    bear
}

/// Dota's Healing Lotus can be fed to an allied Spirit Bear, whom its script takes for a hero.
#[test]
#[ignore = "pv3 RED: a Healing Lotus cannot be fed to a Spirit Bear"]
fn healing_lotus_can_be_fed_to_a_spirit_bear() {
    let (mut s, [feeder, druid]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT).level(10).item("item_famango"),
        Seat::rad(HeroId::LONE_DRUID).east(200).level(10),
    ])
    .passive()
    .build();
    let bear = bear_at(&mut s, druid, arena_offset(0, 150));
    s.set_hp(bear, 100);
    s.hero(feeder)
        .try_use_item_on("item_famango", bear)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(bear)
        .hp
        .assert_in(Interval::data("100 + 125 and its regen", 225..=228));
    s.observe(feeder).item("item_famango").has.assert_false();
}

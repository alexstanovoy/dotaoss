//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Observer Ward (`item_ward_observer`).
//!
//! Build 7029 KV: cost `0`, `ItemStockInitial = 2`, `ItemStockMax = 4`, `ItemStockTime = 135.0`,
//! `AbilityCastRange = 500`, `AbilityCooldown = 1.0`, `ItemStackable = 1`,
//! `ItemShareability = ITEM_FULLY_SHAREABLE`, `IsTempestDoubleClonable = 0`,
//! `lifetime = 360`, `vision_range_tooltip = 1600`, `health = 200`.

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Observer Ward stacks charges, spends 1 charge on plant with `1.0s` CD (deleting item at 0
/// charges), transfers 1 charge to an allied hero on unit-target cast, rejects enemy unit-target,
/// is blocked by Mute (not Silence), and auto-combines with Sentry Ward into Ward Dispenser.
#[test]
fn ward_observer_plant_cd_ally_transfer_mute_silence_and_dispenser_combine() {
    let (mut s, [hero, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_ward_observer"),
        Seat::rad(HeroId::SVEN).east(250),
        Seat::dire(HeroId::PUDGE).east(450),
    ])
    .passive()
    .build();
    // Grant 2nd Observer Ward charge after build so VScript exporter emits both AddItemByName calls.
    s.hero(hero).item("item_ward_observer");
    s.advance(100.ms());

    // 2 Observer Wards stack to 2 charges.
    s.observe(hero)
        .item("item_ward_observer")
        .charges
        .assert_eq(2);

    // Mute blocks planting Observer Ward.
    s.hero(hero).mute(2.s());
    s.advance(100.ms());
    s.hero(hero)
        .try_use_item_on("item_ward_observer", arena_east(150))
        .allow_rejected();
    s.advance(100.ms());
    s.observe(hero)
        .item("item_ward_observer")
        .charges
        .assert_eq(2);

    // Silence does NOT block planting: spends 1 charge (2 -> 1).
    s.advance(2.1.s());
    s.hero(hero).control(hero, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(hero).silenced.assert_true();
    s.hero(hero)
        .use_item_on("item_ward_observer", arena_east(150))
        .until_cast();
    s.observe(hero)
        .item("item_ward_observer")
        .charges
        .assert_eq(1);

    // Wait out 1.0s CD; unit-target enemy rejected; unit-target ally transfers the Observer Ward!
    s.advance(1.2.s());
    s.hero(hero)
        .try_use_item_on("item_ward_observer", foe)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(hero)
        .item("item_ward_observer")
        .charges
        .assert_eq(1);

    s.hero(hero).use_item_on("item_ward_observer", ally);
    s.advance(400.ms());
    s.observe(hero)
        .item("item_ward_observer")
        .has
        .assert_false();
    s.observe(ally).item("item_ward_observer").has.assert_true();
    s.observe(ally)
        .item("item_ward_observer")
        .charges
        .assert_eq(1);

    // Ally planting the transferred ward deletes it at 0 charges.
    s.hero(ally)
        .use_item_on("item_ward_observer", arena_east(350))
        .until_cast();
    s.observe(ally)
        .item("item_ward_observer")
        .has
        .assert_false();

    // Observer Ward + Sentry Ward auto-combines into Ward Dispenser; drop works at ARENA_WEST.
    s.hero(hero)
        .item("item_ward_observer")
        .item("item_ward_sentry");
    s.advance(100.ms());
    s.observe(hero)
        .item("item_ward_dispenser")
        .has
        .assert_true();
    s.observe(hero)
        .item("item_ward_observer")
        .has
        .assert_false();
    s.hero(hero).drop_item("item_ward_dispenser", ARENA_WEST);
    s.advance(200.ms());
    s.observe(hero)
        .item("item_ward_dispenser")
        .has
        .assert_false();
}

/// Planting an Observer Ward enters a `1.0s` cooldown (`0.85s..=1.0s` at cast commit) and
/// decrements charges `2 -> 1`.
#[test]
fn ward_observer_plant_cooldown_is_one_second() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_ward_observer"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();
    s.hero(hero).item("item_ward_observer");
    s.advance(100.ms());

    s.hero(hero)
        .use_item_on("item_ward_observer", arena_east(150))
        .until_cast();
    s.observe(hero)
        .item("item_ward_observer")
        .charges
        .assert_eq(1);
    s.observe(hero)
        .item("item_ward_observer")
        .cooldown
        .assert_in(Interval::data(
            "Observer Ward 1.0s plant CD",
            0.85.s()..=1.0.s(),
        ));
}

/// Tempest Double does not copy Observer Ward (`IsTempestDoubleClonable = 0`), though it copies the
/// Ogre Axe beside it.
#[test]
fn ward_observer_is_not_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_ward_observer", false);
}

/// Live Dota 7029: Aether Lens (`+200` cast range) does NOT extend Observer Ward's `500` placement
/// range (`GetEffectiveCastRange == 500`; planting at `650u` forces Lion to walk `~155u` east).
#[test]
fn ward_observer_cast_range_is_not_extended_by_aether_lens() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(ARENA_WEST)
            .items(["item_ward_observer", "item_aether_lens"]),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(lion)
        .use_item_on("item_ward_observer", arena_east(650))
        .until_cast();
    s.observe(lion)
        .item("item_ward_observer")
        .has
        .assert_false();
    // Must walk ~150u east from ARENA_WEST (NOT plant in place at 0u movement!).
    s.observe(lion)
        .pos
        .assert_outside(ARENA_WEST, dotaoss_proto::Fixed::from_int(100));
}

//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Aghanim's Shard (Roshan drop,
//! `item_aghanims_shard_roshan`).
//!
//! Covers: active consumption permanently grants Aghanim's Shard (verified via Sniper's Shard ability
//! `sniper_concussive_grenade` unlocking at level 1 and casting), full shareability (`put_item` to
//! ally who activates it), Silence allows use while Mute blocks use, already-has-Shard rejection
//! (item not wasted), backpack / drop lifecycle, Tempest Double does not clone it, and
//! non-VScript unpurchasable / unsellable restrictions.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

#[test]
fn aghanims_shard_roshan_consumes_and_permanently_grants_shard_ability() {
    let (mut s, [sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(6)
            .item("item_aghanims_shard_roshan"),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    // Before activating Roshan's Shard: Concussive Grenade is level 0 (locked).
    s.observe(sniper)
        .item("item_aghanims_shard_roshan")
        .has
        .assert_true();
    s.observe(sniper)
        .ability(Ab::CONCUSSIVE_GRENADE)
        .level
        .assert_eq(0);

    // Activate Roshan's Shard: item is consumed and Concussive Grenade unlocks at level 1.
    s.hero(sniper)
        .use_item("item_aghanims_shard_roshan")
        .until_cast();
    s.advance(100.ms());
    s.observe(sniper)
        .item("item_aghanims_shard_roshan")
        .has
        .assert_false();
    s.observe(sniper)
        .ability(Ab::CONCUSSIVE_GRENADE)
        .level
        .assert_eq(1);

    // Concussive Grenade can now actually be cast and enters cooldown (10s CD).
    s.hero(sniper)
        .cast_on(Ab::CONCUSSIVE_GRENADE, arena_east(300))
        .until_cast();
    s.advance(100.ms());
    s.observe(sniper)
        .ability(Ab::CONCUSSIVE_GRENADE)
        .cooldown
        .assert_in(Interval::data(
            "Concussive Grenade 10s CD after 0.1s",
            9.7.s()..=10.s(),
        ));
}

#[test]
fn aghanims_shard_roshan_is_fully_shareable_with_allied_hero() {
    let (mut s, [lina, sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_aghanims_shard_roshan"),
        Seat::rad(HeroId::SNIPER).offset(0, 120).level(6),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    // Lina transfers Roshan's Shard to allied Sniper; Sniper uses it and gains Concussive Grenade.
    s.hero(lina).put_item("item_aghanims_shard_roshan", sniper);
    s.advance(600.ms());
    s.observe(lina)
        .item("item_aghanims_shard_roshan")
        .has
        .assert_false();
    s.observe(sniper)
        .item("item_aghanims_shard_roshan")
        .has
        .assert_true();
    s.observe(sniper)
        .ability(Ab::CONCUSSIVE_GRENADE)
        .level
        .assert_eq(0);

    s.hero(sniper)
        .use_item("item_aghanims_shard_roshan")
        .until_cast();
    s.advance(100.ms());
    s.observe(sniper)
        .item("item_aghanims_shard_roshan")
        .has
        .assert_false();
    s.observe(sniper)
        .ability(Ab::CONCUSSIVE_GRENADE)
        .level
        .assert_eq(1);
}

#[test]
fn aghanims_shard_roshan_allowed_while_silenced_blocked_while_muted() {
    let (mut s, [sniper_sil, sniper_mut, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(6)
            .item("item_aghanims_shard_roshan"),
        Seat::rad(HeroId::SNIPER)
            .offset(0, 150)
            .level(6)
            .item("item_aghanims_shard_roshan"),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    s.hero(sniper_sil)
        .control(sniper_sil, ControlKind::Silence, 3.s());
    s.hero(sniper_mut).mute(3.s());
    s.advance(100.ms());
    s.observe(sniper_sil).silenced.assert_true();
    s.observe(sniper_mut).muted.assert_true();

    // Silenced hero CAN consume Roshan's Shard.
    s.hero(sniper_sil)
        .use_item("item_aghanims_shard_roshan")
        .until_cast();
    s.advance(100.ms());
    s.observe(sniper_sil)
        .item("item_aghanims_shard_roshan")
        .has
        .assert_false();
    s.observe(sniper_sil)
        .ability(Ab::CONCUSSIVE_GRENADE)
        .level
        .assert_eq(1);

    // Muted hero CANNOT consume Roshan's Shard (keep reject last).
    s.hero(sniper_mut)
        .try_use_item("item_aghanims_shard_roshan")
        .expect_any_rejected();
    s.observe(sniper_mut)
        .item("item_aghanims_shard_roshan")
        .has
        .assert_true();
    s.observe(sniper_mut)
        .ability(Ab::CONCUSSIVE_GRENADE)
        .level
        .assert_eq(0);
}

#[test]
fn aghanims_shard_roshan_cannot_be_consumed_if_hero_already_has_shard() {
    let (mut s, [sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(6)
            .shard()
            .item("item_aghanims_shard_roshan"),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    s.observe(sniper)
        .ability(Ab::CONCUSSIVE_GRENADE)
        .level
        .assert_eq(1);
    s.observe(sniper)
        .item("item_aghanims_shard_roshan")
        .has
        .assert_true();

    // Already upgraded hero cannot waste Roshan's Shard.
    s.hero(sniper)
        .try_use_item("item_aghanims_shard_roshan")
        .expect_any_rejected();
    s.observe(sniper)
        .item("item_aghanims_shard_roshan")
        .has
        .assert_true();
}

#[test]
fn aghanims_shard_roshan_can_be_backpacked_and_dropped() {
    let (mut s, [sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).item("item_aghanims_shard_roshan"),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    s.hero(sniper)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(100.ms());
    s.observe(sniper)
        .item("item_aghanims_shard_roshan")
        .has
        .assert_true();
    s.hero(sniper)
        .drop_item("item_aghanims_shard_roshan", offset(ARENA_WEST, 40, 0));
    s.advance(600.ms());
    s.observe(sniper)
        .item("item_aghanims_shard_roshan")
        .has
        .assert_false();
}

#[test]
fn aghanims_shard_roshan_is_not_cloned_onto_tempest_double() {
    let (mut s, [arc, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(Ab::TEMPEST_DOUBLE, 1)
            .item("item_quarterstaff")
            .item("item_aghanims_shard_roshan"),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(120))
        .until_cast();
    s.advance(200.ms());
    let dbl = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    // Control: the double clones an ordinary item (Quarterstaff) but not the Roshan Shard.
    s.observe(dbl).item("item_quarterstaff").has.assert_true();
    s.observe(dbl)
        .item("item_aghanims_shard_roshan")
        .has
        .assert_false();
}

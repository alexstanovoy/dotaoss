//! Comprehensive parity scenarios for Ring of Health (`item_ring_of_health`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 700, SecretShop = 1, passive `+4.5` health regeneration.

mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

/// L1 Lion base HP regen = 0.5 + 18 * 0.1 = 2.3 HP/s (max HP 560).
/// Over 10.0 s:
/// - Base: 23 HP (`22..=24` across whole-HP truncation).
/// - 1x Ring of Health (+4.5/s -> 6.8/s): 68 HP (`67..=69`).
/// - 2x Ring of Health (+9.0/s -> 11.3/s): 113 HP (`112..=114`).

#[test]
fn ring_of_health_grants_4_5_hp_regen_and_no_other_stats() {
    let (mut s, [lion, _]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::SVEN).east(500)])
            .passive()
            .build();

    s.hero(lion).set_vitals(Some(100), None);
    let hp0 = s.observe(lion).hp;
    s.advance(10.s());
    (s.observe(lion).hp - hp0).assert_in(Interval::data(
        "L1 Lion base 2.3 HP/s over 10 s = 23 HP (±1 whole-HP truncation)",
        22..=24,
    ));

    s.hero(lion).item("item_ring_of_health");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_ring_of_health")
        .has
        .assert_true();
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).armor.assert_eq(fx(3));
    s.observe(lion).move_speed.assert_eq(fx(290));
    s.observe(lion).attack_damage.assert_eq(51);

    s.hero(lion).set_vitals(Some(100), None);
    let hp1 = s.observe(lion).hp;
    s.advance(10.s());
    (s.observe(lion).hp - hp1).assert_in(Interval::data(
        "L1 Lion + Ring of Health (2.3 + 4.5 = 6.8 HP/s) over 10 s = 68 HP (±1 truncation)",
        67..=69,
    ));
}

#[test]
fn ring_of_health_stacks_additively_with_second_copy() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item("item_ring_of_health")
            .item("item_ring_of_health"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    s.hero(lion).set_vitals(Some(100), None);
    let hp0 = s.observe(lion).hp;
    s.advance(10.s());
    (s.observe(lion).hp - hp0).assert_in(Interval::data(
        "L1 Lion + 2x Ring of Health (2.3 + 9.0 = 11.3 HP/s) over 10 s = 113 HP (±1 truncation)",
        112..=114,
    ));
}

#[test]
fn ring_of_health_backpack_six_second_mute_and_drop_lifecycle() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_ring_of_health"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    // In backpack (10 s also clears 5 s grace) -> reverts to base 2.3/s (23 HP over 10 s).
    s.hero(lion).backpack("item_ring_of_health", 0);
    s.advance(100.ms());
    s.hero(lion).set_vitals(Some(100), None);
    let hp_bp = s.observe(lion).hp;
    s.advance(10.s());
    (s.observe(lion).hp - hp_bp).assert_in(Interval::data(
        "base 2.3 HP/s over 10 s while Ring of Health is in backpack",
        22..=24,
    ));

    // Return to active slot -> 6 s mute outside shop, then +4.5/s active again.
    s.hero(lion).unbackpack("item_ring_of_health", 0);
    s.hero(lion).set_vitals(Some(100), None);
    let hp_mute = s.observe(lion).hp;
    s.advance(5.s());
    (s.observe(lion).hp - hp_mute).assert_in(Interval::data(
        "base 2.3 HP/s during 5 s of backpack mute = 11.5 HP (11..=12)",
        11..=12,
    ));
    s.advance(1.5.s());
    s.hero(lion).set_vitals(Some(100), None);
    let hp_unmuted = s.observe(lion).hp;
    s.advance(10.s());
    (s.observe(lion).hp - hp_unmuted).assert_in(Interval::data(
        "6.8 HP/s over 10 s after backpack mute expires = 68 HP",
        67..=69,
    ));

    // Drop adjacent -> leaves inventory and reverts to base 2.3/s.
    s.hero(lion)
        .drop_item("item_ring_of_health", arena_east(30));
    s.advance(0.4.s());
    s.observe(lion)
        .item("item_ring_of_health")
        .has
        .assert_false();
    s.hero(lion).set_vitals(Some(100), None);
    let hp_drop = s.observe(lion).hp;
    s.advance(10.s());
    (s.observe(lion).hp - hp_drop).assert_in(Interval::data(
        "base 2.3 HP/s over 10 s after Ring of Health is dropped",
        22..=24,
    ));
}

#[test]
fn ring_of_health_persists_through_break_mute_and_ignored_when_borrowed() {
    let (mut s, [lion, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_ring_of_health"),
        Seat::rad(HeroId::LION).east(80),
    ])
    .passive()
    .build();

    s.hero(lion).break_passives(11.s()).mute(11.s());
    s.hero(lion).set_vitals(Some(100), None);
    let hp_bm = s.observe(lion).hp;
    s.advance(10.s());
    (s.observe(lion).hp - hp_bm).assert_in(Interval::data(
        "6.8 HP/s over 10 s under Break + Mute",
        67..=69,
    ));

    // Give Ring of Health to ally: non-shareable in 7.42a -> muted foreign item grants 0 regen.
    s.hero(lion).put_item("item_ring_of_health", ally);
    s.advance(0.4.s());
    s.observe(ally)
        .item("item_ring_of_health")
        .has
        .assert_true();
    s.hero(ally).set_vitals(Some(100), None);
    let hp_ally = s.observe(ally).hp;
    s.advance(10.s());
    (s.observe(ally).hp - hp_ally).assert_in(Interval::data(
        "ally with borrowed Ring of Health gets base 2.3 HP/s = 23 HP (non-shareable in 7.42a)",
        22..=24,
    ));
}

#[test]
fn ring_of_health_flat_regen_inherited_by_manta_illusions() {
    // Verified on live Dota 7029: Manta illusions inherit Ring of Health's +4.5 HP/s regen.
    // L1 Lion + Manta (+10 STR -> STR 28 -> base 3.3/s) + Ring of Health (+4.5/s) = 7.8 HP/s -> 78 HP in 10 s.
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item(ItemId::MANTA)
            .item("item_ring_of_health"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(0.3.s());
    let illu = s.illusion(lion, 0);
    s.unit(illu).set_vitals(Some(100), None);
    let hp0 = s.observe(illu).hp;
    s.advance(10.s());
    (s.observe(illu).hp - hp0).assert_in(Interval::data(
        "Manta illusion inherits Ring of Health +4.5 HP/s (3.3 + 4.5 = 7.8 HP/s * 10 s = 78 HP)",
        77..=79,
    ));
}

#[test]
fn ring_of_health_tempest_double_inherits_regen() {
    let (mut s, [aw, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(dotaoss_proto::AbilityId::TEMPEST_DOUBLE, 1)
            .item("item_ring_of_health"),
        Seat::dire(HeroId::SVEN).east(1200),
    ])
    .passive()
    .build();

    s.hero(aw)
        .cast_on(dotaoss_proto::AbilityId::TEMPEST_DOUBLE, arena_east(200))
        .until_cast();
    s.advance(300.ms());
    let clone = s.summoned(
        aw,
        dotaoss_proto::AbilityId::TEMPEST_DOUBLE,
        "npc_dota_hero_arc_warden",
        0,
    );
    s.observe(clone)
        .item("item_ring_of_health")
        .has
        .assert_true();
    s.unit(clone).set_vitals(Some(100), None);
    let hp0 = s.observe(clone).hp;
    s.advance(6.s());
    // L6 Arc Warden STR 34 -> 3.65/s base + 4.5/s Ring of Health = 8.15/s -> ~49 HP over 6s (vs ~22 bare).
    (s.observe(clone).hp - hp0).assert_in(Interval::data(
        "Tempest Double inherits Ring of Health +4.5 HP/s over 6s (~49 HP)",
        46..=53,
    ));
}

//! Legacy Marci tests exercising non-VScript arena modes:
//! - Arena courier mechanics (Special Delivery +3 courier levels, +1 pip HP, teleport & stash delivery,
//!   level-scaled CD `200 - 5*lvl`) where VScript arenas do not spawn team couriers.
//! - Rebound Alt-cast carry (`toggle_auto` emits `CAST_TOGGLE_AUTO` instead of `CAST_TOGGLE_ALT` in
//!   the current VScript exporter).

use dotaoss_proto::{AbilityId as Ab, ControlKind, Fixed, HeroId, ItemId, StatusFlags as Sf, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::rad;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer};

#[test]
fn marci_special_delivery_innate_courier_levels_hp_teleport_and_stash_delivery() {
    let (mut s, [marci, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::MARCI).held(),
        Seat::dire(HeroId::PUDGE).east(500).held(),
        Seat::rad(HeroId::SVEN).east(100).held(),
    ])
    .build();

    let (own_c, ally_c, foe_c) = (
        s.courier(marci).unwrap(),
        s.courier(ally).unwrap(),
        s.courier(foe).unwrap(),
    );
    assert_eq!(
        (
            s.unit_view(ally_c).level,
            s.unit_view(foe_c).level,
            s.unit_view(own_c).level
        ),
        (4, 1, 4)
    );
    s.expect_status(own_c, Sf::FLYING_MOVEMENT);

    s.hero(foe).level(4);
    assert_eq!(
        s.unit_view(ally_c).hit_health.unwrap() - s.unit_view(foe_c).hit_health.unwrap(),
        Fixed::from_int(dotaoss_core::QUARTERS_A_PIP)
    );

    let (marci_pos, home) = (s.view(marci).pos, s.unit_view(own_c).pos);
    s.hero(marci).cast(Ab::MARCI_SPECIAL_DELIVERY).until_cast();
    s.wait_until(2.s(), "courier teleports to Marci", |s| {
        s.unit_view(own_c)
            .pos
            .within(marci_pos, Fixed::from_int(200))
    });

    s.unit(own_c).at(home);
    s.hero(marci).add_gold(1000).buy(ItemId::MAGIC_STICK);
    assert!(!s.view(marci).has_item(ItemId::MAGIC_STICK));
    s.hero(marci)
        .refresh_hero(true, true)
        .cast(Ab::MARCI_SPECIAL_DELIVERY)
        .until_cast();
    s.wait_until(2.s(), "Special Delivery delivers stash item", |s| {
        s.view(marci).has_item(ItemId::MAGIC_STICK)
    });
    let pos_at_delivery = s.unit_view(own_c).pos;
    s.advance(0.6.s());
    assert!(
        (s.unit_view(own_c).pos - home).length_squared()
            < (pos_at_delivery - home).length_squared()
    );
}

#[test]
fn marci_special_delivery_cooldown_scales_with_hero_level() {
    let (mut s, [marci, _]) = TestServer::arena([
        Seat::rad(HeroId::MARCI).level(20),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let courier = s.courier(marci).unwrap();
    let courier_pos = s.unit_view(courier).pos;
    s.hero(marci).at(courier_pos);
    assert!(
        s.hero(marci)
            .try_cast(Ab::MARCI_SPECIAL_DELIVERY)
            .is_accepted()
            || s.hero(marci)
                .try_cast_on(Ab::MARCI_SPECIAL_DELIVERY, courier)
                .is_accepted()
    );
    s.wait_until(2.s(), "Special Delivery enters cooldown", |s| {
        !s.view(marci).ability_ready(Ab::MARCI_SPECIAL_DELIVERY)
    });
    assert_eq!(
        s.view(marci)
            .ability_cooldown_remaining(Ab::MARCI_SPECIAL_DELIVERY),
        100.s()
    );
}

#[test]
fn marci_rebound_alt_cast_carries_only_unrooted_allies() {
    let (mut s, [marci, foe, ally]) = TestServer::arena([
        rad(HeroId::MARCI, 7, &[(Ab::MARCI_REBOUND, 4)]),
        Seat::dire(HeroId::PUDGE).east(1000),
        Seat::rad(HeroId::SVEN).east(300),
    ])
    .passive()
    .build();

    let start = s.view(ally).pos;
    let aim = start + Vec2::from_ints(0, 350);
    s.hero(marci)
        .toggle_auto(Ab::MARCI_REBOUND)
        .cast_vector(Ab::MARCI_REBOUND, ally, aim)
        .until_cast();
    s.wait_until(1.5.s(), "Rebound carries ally", |s| {
        s.view(marci).forced.is_none() && s.view(ally).pos.within(aim, Fixed::from_int(70))
    });

    // Rooted ally is NOT carried, while Marci still leaps to aim.
    s.hero(marci).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(ally).at(start).hold();
    s.hero(foe).control(ally, ControlKind::Root, 4.s());
    s.hero(marci)
        .cast_vector(Ab::MARCI_REBOUND, ally, aim)
        .until_cast();
    s.wait_until(1.5.s(), "Marci lands without rooted ally", |s| {
        s.view(marci).forced.is_none() && s.view(marci).pos.within(aim, Fixed::from_int(70))
    });
    assert_eq!(s.view(ally).pos, start);
}

#[test]
fn marci_rebound_vector_landing_all_ranks_shard_l10l_l20r_gleipnir_and_abort() {
    // Directional vector-landing impact tests preserved here because dotaoss_testkit's CastVectorUnit
    // VScript exporter omits vector-target binding for marci_companion_run (Dota aims at world (0,0)).
    // Landing damage/stun/Shard+20% (218 / 262) were separately cross-verified on live Dota 7029.
    use dotaoss_proto::{EffectId as Ef, TalentSlot};
    use dotaoss_testkit::{Interval, arena_east};

    let (mut s, [marci, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI).level(20),
        Seat::rad(HeroId::SVEN).east(250),
        Seat::dire(HeroId::LION)
            .east(600)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    // R1..R4: 75/150/225/300 Magical vs L1 Lion (27.375% MR -> 54/109/163/218)!
    for exp_dmg in [54, 109, 163, 218] {
        s.hero(marci)
            .at(arena_east(0))
            .learn(Ab::MARCI_REBOUND, 1)
            .refresh_hero(true, true);
        s.hero(foe).at(arena_east(600)).dispel(true, false);
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(marci)
            .cast_vector(Ab::MARCI_REBOUND, ally, arena_east(600))
            .until_effect(foe, Ef::STUNNED);
        s.observe_damage_since(m, foe)
            .by_ability(Ab::MARCI_REBOUND)
            .assert_in(Interval::data(
                "Rebound R1..R4 damage",
                (exp_dmg - 1)..=(exp_dmg + 1),
            ));
        s.advance(500.ms());
    }

    // Shard (+20% -> 360 * 0.72625 = 261), L10L (+50 radius -> 350), L20R (+0.75s stun -> 2.45s),
    // Gleipnir (+60 -> 410 radius hitting foe at +995 = 395u from +600)!
    s.hero(marci)
        .at(arena_east(0))
        .shard()
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<5>())
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(995)).dispel(true, false);
    let m_sh = s.checkpoint();
    s.hero(marci)
        .cast_vector(Ab::MARCI_REBOUND, ally, arena_east(600))
        .until_effect(foe, Ef::STUNNED);
    s.observe_damage_since(m_sh, foe)
        .by_ability(Ab::MARCI_REBOUND)
        .assert_in(Interval::data("Shard Rebound +20% damage (261)", 259..=264));
    s.advance(2.0.s());
    s.observe(foe).stunned.assert_true();
    s.advance(800.ms());
    s.observe(foe).stunned.assert_false();

    // Moving anchor > 700u mid-dash aborts Rebound before reaching anchor.
    s.hero(ally).at(arena_east(500));
    s.hero(marci)
        .at(arena_east(0))
        .refresh_hero(true, true)
        .cast_vector(Ab::MARCI_REBOUND, ally, arena_east(850));
    s.advance(200.ms());
    s.hero(ally).at(arena_east(1300));
    s.advance(500.ms());
    s.observe(marci).pos.assert_within(
        arena_east(250),
        Interval::data(
            "Rebound aborted when anchor moved >700u",
            Fixed::ZERO..=Fixed::from_int(300),
        ),
    );
}

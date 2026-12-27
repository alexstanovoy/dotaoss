//! Night Stalker checks that read what the VScript export has no word for: vision radius, the
//! night flag, Ability Draft, the inflictor of a heal and the Shard of a player.

use dotaoss_core::rules;
use dotaoss_proto::{
    AbilityId as Ab, DraftedKit, EffectId as Ef, Fixed, HeroId, Inflictor, SlotId,
    StatusFlags as Sf, Team, UnitKind,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_EAST, ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::{cast_dmg, pudge_kit, rad};

#[test]
fn dark_ascension_forces_night_vision_through_death_until_reset_hero() {
    let (mut s, [ns, _]) = TestServer::arena([
        rad(HeroId::NIGHT_STALKER, 12, &[(Ab::DARK_ASCENSION, 2)]),
        Seat::dire(HeroId::PUDGE).east(250),
    ])
    .day()
    .passive()
    .build();

    assert!(!s.is_night());
    assert_eq!(s.view(ns).vision_radius(), Some(Fixed::from_int(800)));
    s.time_of_day(true);
    assert_eq!(s.view(ns).vision_radius(), Some(Fixed::from_int(1800)));

    // Dark Ascension forces night from Day, night survives death, and reset_hero clears night.
    s.time_of_day(false);
    assert!(!s.is_night());
    s.hero(ns).cast(Ab::DARK_ASCENSION).until_cast();
    assert!(s.is_night());
    s.expect_status(ns, Sf::FLYING_MOVEMENT);
    s.hero(ns).suicide();
    s.wait_death(ns);
    s.advance(200.ms());
    assert!(s.is_night());
    s.hero(ns).respawn().reset_hero();
    assert!(!s.is_night());
}

#[test]
fn drafted_axe_has_hunter_in_the_night_speed_and_the_night_void() {
    let kits = vec![
        DraftedKit::new(
            SlotId::of::<0>(),
            vec![
                Ab::VOID,
                Ab::HUNTER_IN_THE_NIGHT,
                Ab::CRIPPLING_FEAR,
                Ab::DARK_ASCENSION,
            ],
        ),
        pudge_kit(1),
    ];
    let (mut s, [axe, pudge]) = TestServer::builder()
        .arena_defaults()
        .day()
        .ability_draft(kits)
        .facing_each_other()
        .seats([
            rad(HeroId::AXE, 7, &[(Ab::VOID, 4)]).at(ARENA_WEST),
            Seat::dire(HeroId::PUDGE).east(250),
        ])
        .passive()
        .build();
    assert_eq!(s.view(axe).move_speed, Fixed::from_int(315));
    s.time_of_day(true);
    assert_eq!(s.view(axe).move_speed, Fixed::from_ratio(4032, 10));
    assert_eq!(cast_dmg(&mut s, axe, Ab::VOID, pudge, pudge), [234]);
    s.expect_effect(pudge, Ef::STUNNED);
}

#[test]
fn midnight_feast_heals_by_its_own_name_and_less_from_a_creep() {
    let (mut s, [ns, axe]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER).learn(Ab::MIDNIGHT_FEAST, 1),
        Seat::dire(HeroId::AXE).east(130),
    ])
    .night()
    .build();
    let inf = Inflictor::Ability(Ab::MIDNIGHT_FEAST);
    s.hero(ns).set_pools(60, 100);
    let hero_heal = s
        .measure(ns, |s| {
            s.hero(ns).attack(axe).until_hit_within(2.s());
            s.hero(ns).stop();
        })
        .heals()
        .by(inf)
        .amounts()[0];
    s.hero(ns).at(ARENA_WEST).set_pools(60, 100);
    s.hero(axe).at(ARENA_EAST);
    s.create_creeps(ns, true, arena_east(130));
    let ns_pos = s.view(ns).pos;
    let creep = s
        .find_units(ns, |u| {
            u.team == Team::Dire && u.kind == UnitKind::CreepMelee
        })
        .into_iter()
        .min_by_key(|&u| s.unit_view(u).pos.distance_squared(ns_pos))
        .expect("Dire melee creep");
    let creep_heal = s
        .measure(ns, |s| {
            s.hero(ns).attack(creep).until_hit_within(2.s());
        })
        .heals()
        .by(inf)
        .amounts()[0];
    assert_eq!(
        (hero_heal, creep_heal),
        (
            12,
            Fixed::from_int(12)
                .scale_pct(rules::LIFESTEAL_CREEP_PCT)
                .to_int()
        )
    );
}

#[test]
fn roshans_aghanims_shard_grants_the_shard() {
    let (mut s, [ns, _]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER)
            .level(18)
            .max_abilities()
            .item("item_aghanims_shard_roshan")
            .refresh(),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .passive()
    .build();
    s.hero(ns)
        .use_item("item_aghanims_shard_roshan")
        .until_cast_within(1.s());
    assert!(s.player(ns).has_shard());
}

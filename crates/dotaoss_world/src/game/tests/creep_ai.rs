//! What creeps and towers choose to fight, and what pulls them.

use dotaoss_core::{CAMPS, MELEE_CREEP, NeutralKind, SIEGE_CREEP, tower_def};

use crate::game::{CampHome, Entity, UnitOrder, World};
use dotaoss_proto::{HeroId, SlotId, Team, Vec2};

use super::support::*;

#[test]
fn a_siege_creep_uses_seeded_rank_for_exactly_equal_targets() {
    let mut world = World::new(&crate::KITS);
    let at = Vec2::from_ints(5000, 5000);
    let siege = world.spawn_unit(&SIEGE_CREEP, Team::Radiant, at);
    let candidates: Vec<_> = (0..12)
        .map(|_| world.spawn_unit(&MELEE_CREEP, Team::Dire, at + Vec2::from_ints(300, 0)))
        .collect();
    world.settle();
    let winner = *candidates
        .iter()
        .min_by_key(|&&creep| (world.tie_rank(siege, creep), creep))
        .unwrap();
    assert_ne!(
        winner, candidates[0],
        "the fixture distinguishes spawn order from the seeded draw"
    );
    assert_eq!(
        world.select_target(siege, &world.candidates()),
        Some(winner)
    );
}

#[test]
fn a_building_never_shoots_the_jungle_and_a_creep_only_at_a_pull_camp() {
    let mut world = World::new(&crate::KITS);
    let tower = world.spawn_unit(tower_def(1), Team::Radiant, Vec2::from_ints(1000, 1000));
    let creep = world.spawn_unit(&MELEE_CREEP, Team::Radiant, Vec2::from_ints(1000, 1000));
    let hero = hero_at(&mut world, Vec2::from_ints(1000, 1000));
    let beast = world.spawn_unit(
        NeutralKind::Kobold.def(),
        Team::Neutral,
        Vec2::from_ints(1100, 1000),
    );
    world.settle();
    assert!(!world.hostile(tower, beast), "a tower leaves the jungle be");
    assert!(world.hostile(hero, beast), "a hero may hit it");
    assert!(
        world.hostile(creep, beast),
        "a lane creep engages neutral creeps in range regardless of camp flag"
    );
    let camp_of = |pullable: bool| {
        let index = CAMPS.iter().position(|c| c.pullable == pullable);
        let index = index.expect("the map has camps of both kinds");
        let home = CAMPS[index].pos + Vec2::from_ints(90, 0);
        let camp = u8::try_from(index).expect("few camps");
        CampHome {
            camp: Some(camp),
            home,
            stacked: false,
            stacked_by: None,
        }
    };
    world.camp_home.insert(beast, camp_of(false));
    assert!(
        world.hostile(creep, beast),
        "a lane creep attacks neutrals even from non-pullable camps"
    );
    world.camp_home.insert(beast, camp_of(true));
    assert!(
        world.hostile(creep, beast),
        "at a pull camp it fights as well"
    );
}

/// A Radiant thinking creep set on a Dire one beside it, and that one.
fn a_creep_on_its_prey() -> (World, Entity, Entity) {
    let mut world = World::new(&crate::KITS);
    let creep = thinking_creep(&mut world, Vec2::from_ints(5000, 5000));
    let prey = world.spawn_unit(&MELEE_CREEP, Team::Dire, Vec2::from_ints(5100, 5000));
    world.settle();
    world.step();
    assert_eq!(world.target_of(creep), Some(prey), "it takes it");
    (world, creep, prey)
}

/// Steps the world with the prey kept at a spot and the creep held where it
/// stood.
fn prey_held_at(world: &mut World, creep: Entity, prey: Entity, at: Vec2, ticks: u32) {
    for _ in 0..ticks {
        world.transform.get_mut(prey).expect("standing").pos = at;
        world.transform.get_mut(creep).expect("standing").pos = Vec2::from_ints(5000, 5000);
        world.step();
    }
}

/// What a creep may act on of what it is set on: where it stands while it is seen, the spot it was
/// last seen at once it is not, and nothing when it never was.
#[test]
fn a_sighting_is_the_prey_while_seen_and_the_last_seen_spot_once_in_the_fog() {
    use crate::game::Whereabouts;

    let (mut world, creep, prey) = a_creep_on_its_prey();
    let seen = Vec2::from_ints(5400, 5000);
    prey_held_at(&mut world, creep, prey, seen, 1);
    assert_eq!(
        world.sighting(creep, prey, None),
        Whereabouts::Seen(seen),
        "in sight it is where it stands"
    );
    let gone = Vec2::from_ints(5900, 5000);
    prey_held_at(&mut world, creep, prey, gone, 1);
    assert_eq!(
        world.sighting(creep, prey, Some(seen)),
        Whereabouts::LastSeen(seen),
        "in the fog it is where it was last seen, not where it stands"
    );
    assert_eq!(
        world.sighting(creep, prey, None),
        Whereabouts::Lost,
        "with no spot remembered the fog gives nothing"
    );
}

/// A target carried off since the last sight pass is seen where it lands only if the sight shows it
/// there: carried into the fog it gives its side nothing but the spot the pass showed it at.
#[test]
fn a_target_carried_since_the_last_pass_is_seen_only_where_the_sight_judges_it() {
    use crate::game::Whereabouts;

    let (mut world, creep, prey) = a_creep_on_its_prey();
    let shown = Vec2::from_ints(5100, 5000);
    let lit = Vec2::from_ints(5400, 5000);
    world.transform.get_mut(prey).expect("standing").pos = lit;
    assert_eq!(
        world.sighting(creep, prey, None),
        Whereabouts::Seen(lit),
        "carried to a spot its side sees"
    );
    world.transform.get_mut(prey).expect("standing").pos = Vec2::from_ints(5900, 5000);
    assert_eq!(
        world.sighting(creep, prey, None),
        Whereabouts::LastSeen(shown),
        "carried into the fog it is where the pass showed it"
    );
    assert_eq!(
        world.sighting(creep, prey, Some(lit)),
        Whereabouts::LastSeen(lit),
        "and a spot the side remembered is kept"
    );
}

#[test]
fn an_attack_order_a_hero_aims_at_itself_moves_nobody() {
    let mut world = World::new(&crate::KITS);
    let at = Vec2::from_ints(5000, 5000);
    let creep = thinking_creep(&mut world, at);
    let hero = world.spawn_hero(
        Team::Dire,
        Vec2::from_ints(5040, 5000),
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
    );
    // Somebody else for the creep to fall back on, so that a hero put last
    // would show.
    world.spawn_unit(&MELEE_CREEP, Team::Dire, Vec2::from_ints(5300, 5000));
    world.settle();
    // Swinging at the creep's own is what makes the creep look at a hero at
    // all; left alone it would take the creep and there would be nothing to
    // let go of.
    world.set_order(
        hero,
        UnitOrder::Attack {
            target: creep,
            last_seen: at,
        },
    );
    world.step();
    assert_eq!(
        world.target_of(creep),
        Some(hero),
        "the creep answers the hero swinging at its own"
    );
    world.rouse_bystanders(hero, hero);
    world.step();
    assert_eq!(
        world.target_of(creep),
        Some(hero),
        "pointing at itself is not the way a hero lets creeps go"
    );
}

#[test]
fn siege_creeps_do_not_switch_aggro_to_towers_attacking_allied_heroes() {
    let mut world = World::new(&crate::KITS);
    world.all_vision = true;
    let siege_pos = Vec2::from_ints(8000, 5000);
    let axe = super::support::seated_hero(
        &mut world,
        siege_pos + Vec2::from_ints(550, 820),
        dotaoss_proto::HeroId::AXE,
    );
    let t_far = world.spawn_building(
        &dotaoss_core::TOWERS[0],
        Team::Dire,
        siege_pos + Vec2::from_ints(550, 350),
        crate::game::Place::Tower { lane: 0, tier: 1 },
    );
    super::support::run(&mut world, 5);
    assert_eq!(
        world.target_of(t_far),
        Some(axe),
        "precondition: t_far is attacking Radiant Axe"
    );

    let siege = world.spawn_creep(&dotaoss_core::SIEGE_CREEP, Team::Radiant, siege_pos, 0, 0);
    let t_near = world.spawn_building(
        &dotaoss_core::TOWERS[0],
        Team::Dire,
        siege_pos + Vec2::from_ints(500, -350),
        crate::game::Place::Tower { lane: 0, tier: 1 },
    );
    super::support::run(&mut world, 2);
    assert_ne!(world.target_of(t_near), Some(axe));
    assert_eq!(
        world.target_of(siege),
        Some(t_near),
        "Siege creep must keep targeting closer tower rather than switching to tower hitting allied hero"
    );
}

/// A Radiant melee creep with a lane mind of its own.
fn thinking_creep(world: &mut crate::game::World, at: dotaoss_proto::Vec2) -> crate::game::Entity {
    super::support::thinking_creep_of(world, Team::Radiant, at)
}

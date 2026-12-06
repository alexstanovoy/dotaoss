//! What a fall of a seat's hero would cost it, as the views tell its own side: the unreliable
//! gold it takes and the time the hero lies dead, both exactly what a fall then takes.

use bota_core::rules;
use bota_proto::{HeroId, SlotId, Team, Vec2};

use super::support::*;
use crate::game::{Entity, GoldPool, World};

const HOME: Vec2 = Vec2::from_ints(5000, 5000);

/// A Radiant hero in seat 0, a Dire hero in seat 1 to bring it down, nothing in either bag.
fn duel() -> (World, Entity, Entity) {
    let mut world = World::new();
    let hero = seated_hero(&mut world, HOME, HeroId::SHADOW_FIEND);
    let killer = seat_hero(&mut world, 1, Team::Dire, HOME + Vec2::from_ints(300, 0));
    world.seats[0].gold = 0;
    world.seats[0].net_worth = 0;
    world.settle();
    (world, hero, killer)
}

/// What seat 0's own side is told of its purse and fall.
fn told(world: &World) -> (Option<i32>, Option<u32>) {
    let view = world.view(Team::Radiant);
    let player = view.player(SlotId(0)).expect("its own seat");
    (player.death_cost, player.death_time)
}

fn fall(world: &mut World, hero: Entity, killer: Entity) {
    world.bury(vec![(hero, Some(killer))], &mut Vec::new());
    assert!(world.seats[0].dead(), "the hero fell");
}

#[test]
fn a_fortieth_of_the_net_worth_is_told_as_the_death_cost_and_the_fall_takes_it() {
    let (mut world, hero, killer) = duel();
    world.seats[0].earn_gold(6_000, GoldPool::Unreliable);
    assert_eq!(told(&world).0, Some(150), "a fortieth of 6000");
    fall(&mut world, hero, killer);
    assert_eq!(world.seats[0].gold, 5_850, "the fall took what it told");
}

#[test]
fn the_death_cost_never_passes_the_unreliable_gold() {
    let (mut world, hero, killer) = duel();
    world.seats[0].earn_gold(4_000, GoldPool::Reliable);
    world.seats[0].earn_gold(100, GoldPool::Unreliable);
    assert_eq!(
        told(&world).0,
        Some(100),
        "a fortieth of 4100 is 102, of which 100 is unreliable"
    );
    fall(&mut world, hero, killer);
    assert_eq!(world.seats[0].gold, 4_000, "the reliable gold stays");
}

#[test]
fn a_purse_of_reliable_gold_alone_has_no_death_cost() {
    let (mut world, _, _) = duel();
    world.seats[0].earn_gold(4_000, GoldPool::Reliable);
    assert_eq!(told(&world).0, Some(0));
}

#[test]
fn the_death_time_is_the_wait_of_the_heros_level() {
    for (level, seconds) in [(1, 12), (10, 34), (25, 100), (30, 100)] {
        let (mut world, hero, killer) = duel();
        world.seats[0].level = level;
        let ticks = seconds * rules::TICKS_PER_SECOND;
        assert_eq!(told(&world).1, Some(ticks), "level {level}");
        fall(&mut world, hero, killer);
        assert_eq!(world.seats[0].respawn_left, ticks, "level {level}");
    }
}

#[test]
fn the_death_time_counts_the_penalty_a_buyback_left_and_the_fall_pays_it() {
    let (mut world, hero, killer) = duel();
    let penalty = 25 * rules::TICKS_PER_SECOND;
    world.seats[0].buyback.respawn_penalty = penalty;
    let base = 12 * rules::TICKS_PER_SECOND;
    assert_eq!(told(&world).1, Some(base + penalty));
    fall(&mut world, hero, killer);
    assert_eq!(world.seats[0].respawn_left, base + penalty);
    assert_eq!(
        told(&world).1,
        Some(base),
        "the penalty was paid with that death"
    );
}

#[test]
fn a_match_with_a_fixed_respawn_time_tells_it() {
    let (mut world, hero, killer) = duel();
    world.rules.fixed_respawn_ticks = Some(150);
    world.seats[0].buyback.respawn_penalty = 750;
    assert_eq!(told(&world).1, Some(150));
    fall(&mut world, hero, killer);
    assert_eq!(world.seats[0].respawn_left, 150);
}

#[test]
fn a_fallen_hero_is_told_what_its_next_fall_would_cost() {
    let (mut world, hero, killer) = duel();
    world.seats[0].earn_gold(4_000, GoldPool::Unreliable);
    fall(&mut world, hero, killer);
    let gold = world.seats[0].gold;
    assert_eq!(told(&world).0, Some(gold / 40));
}

#[test]
fn the_other_side_is_told_neither() {
    let (mut world, _, _) = duel();
    world.seats[0].earn_gold(4_000, GoldPool::Unreliable);
    let view = world.view(Team::Dire);
    let player = view.player(SlotId(0)).expect("the roster");
    assert_eq!((player.death_cost, player.death_time), (None, None));
    let full = world.view_full();
    let player = full.player(SlotId(0)).expect("the roster");
    assert_eq!(player.death_cost, Some(100), "a full view tells it");
}

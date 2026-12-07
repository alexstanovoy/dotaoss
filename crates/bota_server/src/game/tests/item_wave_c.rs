//! Internal `backwards` tie-break & attack-proc wait-group helper tests for Item Wave C.
//! Behavioral Item Wave C tests live in `crates/bota_e2e/tests/items_shop/item_wave_c.rs`.

use bota_core::item_def;
use bota_proto::{HeroId, ItemId, Target, Team, Vec2};

use crate::game::{Entity, World};

use super::support::spawn_seated;
use super::support::{hand_item, run as step_ticks};

fn spawn_hero(world: &mut World, team: Team, hero: HeroId, at: Vec2) -> Entity {
    let e = spawn_seated(world, world.seats.len() as u8, team, hero, at);
    world.settle();
    e
}

fn two_heroes(h1: HeroId, team2: Team, h2: HeroId, dx: i32) -> (World, Entity, Entity) {
    let mut world = World::new();
    let a = spawn_hero(&mut world, Team::Radiant, h1, Vec2::from_ints(5000, 5000));
    let b = spawn_hero(&mut world, team2, h2, Vec2::from_ints(5000 + dx, 5000));
    (world, a, b)
}

#[test]
fn smoke_spread_takes_newcomers_in_tick_order() {
    let (mut world, user, ally) = two_heroes(HeroId::LION, Team::Radiant, HeroId::SVEN, 200);
    let first = spawn_hero(
        &mut world,
        Team::Radiant,
        HeroId::PUDGE,
        Vec2::from_ints(7000, 5000),
    );
    let second = spawn_hero(
        &mut world,
        Team::Radiant,
        HeroId::AXE,
        Vec2::from_ints(7100, 5000),
    );
    hand_item(&mut world, user, ItemId::SMOKE_OF_DECEIT, 1);
    world.settle();
    assert!(world.use_item(user, 0, Target::None, &mut Vec::new()));
    assert_eq!(world.item_wave_c.smoke_spreads[0].affected, [user, ally]);
    world.transform.get_mut(first).unwrap().pos = Vec2::from_ints(5250, 5000);
    world.transform.get_mut(second).unwrap().pos = Vec2::from_ints(5000, 5250);

    for (backwards, newcomers) in [(true, [second, first]), (false, [first, second])] {
        let mut spread = world.clone();
        spread.backwards = backwards;
        spread.tick_smoke_disguise();
        assert_eq!(
            spread.item_wave_c.smoke_spreads[0].affected,
            [user, ally, newcomers[0], newcomers[1]],
            "backwards = {backwards}",
        );
    }
}

#[test]
fn item_proc_wait_follows_the_carrier_across_related_item_copies() {
    let (mut world, carrier, other) = two_heroes(HeroId::LION, Team::Dire, HeroId::SVEN, 300);
    let chain = |id| {
        let def = item_def(id).unwrap();
        def.carried
            .strikes
            .iter()
            .find_map(|&strike| def.attack_proc_wait_group(strike))
    };
    let group = chain(ItemId::MAELSTROM).expect("Maelstrom group");
    assert_eq!(chain(ItemId::MJOLLNIR), Some(group));
    world.start_item_attack_proc_wait(carrier, group, 6);
    assert!(world.item_attack_proc_waiting(carrier, group));
    assert!(!world.item_attack_proc_waiting(other, group));
    step_ticks(&mut world, 5);
    assert!(world.item_attack_proc_waiting(carrier, group));
    world.step();
    assert!(!world.item_attack_proc_waiting(carrier, group));
}

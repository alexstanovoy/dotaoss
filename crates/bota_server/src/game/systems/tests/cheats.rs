//! Internal cheat unit tests covering `i32::MAX` saturation and direct `World::cheat`
//! defense-in-depth bypassing wire admission.
//! All protocol-observable cheat E2E tests live in `crates/bota_e2e/tests/vision_lanes_modes/cheats_and_client.rs`.

use bota_core::rules;
use bota_proto::{Cheat, ModifierSpec, Order, SlotId, Target};

use super::support::{a_spec, spec};
use crate::game::tests::support::{self, seat_order};
use crate::game::{Entity, Event, MatchConfig, World};

fn config(cheats: bool) -> MatchConfig {
    MatchConfig {
        starting_gold_lost: Vec::new(),
        economy_events: Vec::new(),
        cheats,
        ..support::config()
    }
}

fn world_with(cheats: bool) -> (World, Entity) {
    let cfg = config(cheats);
    let world = World::for_match(&cfg, cfg.rng());
    let hero = world.seats[0].unit.expect("stood up");
    (world, hero)
}

fn cheat(world: &mut World, cheat: Cheat) -> Vec<Event> {
    seat_order(world, Order::Cheat { cheat })
}

#[test]
fn repeated_experience_grants_cannot_overflow_the_seat_total() {
    let (mut world, _) = world_with(true);
    world.seats[0].xp = i32::MAX - 5;
    world.seats[0].level = rules::HERO_MAX_LEVEL;
    cheat(&mut world, Cheat::Experience { amount: 10 });
    assert_eq!(world.seats[0].xp, i32::MAX);
}

#[test]
fn an_unbounded_cheat_is_turned_away_even_when_it_skips_the_gate() {
    let (mut world, hero) = world_with(true);
    let unbounded = spec(|s| s.max_hp = ModifierSpec::MAX_SCALE + 1);
    for (spec, ticks, case) in [
        (unbounded, 10, "the spec was refused"),
        (a_spec(), 0, "the duration was refused"),
    ] {
        let target = Target::None;
        let apply = Cheat::ApplyModifier {
            target,
            spec,
            ticks,
        };
        world.cheat(SlotId(0), Some(hero), apply, &mut Vec::new());
        assert!(!world.applied.contains(hero), "{case}");
    }
}

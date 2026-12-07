//! Internal unit test for retired 7.41f Glyph refresh-on-building-fall hook.
//! All protocol-observable 7.42a Glyph E2E tests live in `crates/bota_e2e/tests/vision_lanes_modes/glyph_and_scan.rs`.

use bota_core::{map_of, rules};
use bota_proto::{MapId, Order, RejectReason, SlotId, Team, Vec2};

use crate::game::World;

use super::support::*;

fn run_to(world: &mut World, tick: u32) {
    while world.tick < tick {
        world.step();
    }
}

/// 7.41f's refresh stays in the rules, out of 7.42's play: where it is attached (as a test
/// attaches retired content), the first tier one tower, tier two tower and melee barracks of a
/// side to fall bring its next charge within a second, and a later fall nothing.
#[test]
fn the_kept_refresh_brings_the_charge_when_the_first_buildings_fall() {
    let mut world = World::on_map(map_of(MapId(0)));
    seat_hero(&mut world, 0, Team::Radiant, Vec2::from_ints(3000, 3000));
    let ready = world.schedule().glyph_first_use();
    run_to(&mut world, ready);
    let order = Order::Glyph;
    let fall = |world: &mut World, at: Vec2| {
        let it = structure_at(world, at);
        world.refresh_glyph_after_fall(it);
        world.bury(vec![(it, None)], &mut Vec::new());
    };
    let spend = |world: &mut World| {
        seat_order(world, order);
        assert_eq!(
            world.validate_order(SlotId(0), None, &order),
            Err(RejectReason::OnCooldown)
        );
    };
    let steps = [
        rules::RADIANT_TOWERS[0].2,
        rules::RADIANT_TOWERS[1].2,
        rules::RADIANT_BARRACKS[0].2,
    ];
    for (n, at) in steps.into_iter().enumerate() {
        spend(&mut world);
        // Past the seven seconds between uses, so only the charge waits.
        let past = world.tick + (7 * rules::TICKS_PER_SECOND);
        run_to(&mut world, past);
        fall(&mut world, at);
        let after = world.tick + rules::TICKS_PER_SECOND + 1;
        run_to(&mut world, after);
        assert_eq!(
            world.validate_order(SlotId(0), None, &order),
            Ok(()),
            "fall {n}"
        );
    }
    // A second tier one tower, and every later one, refreshes nothing.
    spend(&mut world);
    let past = world.tick + (7 * rules::TICKS_PER_SECOND);
    run_to(&mut world, past);
    fall(&mut world, rules::RADIANT_TOWERS[3].2);
    let after = world.tick + rules::TICKS_PER_SECOND + 1;
    run_to(&mut world, after);
    assert_eq!(
        world.validate_order(SlotId(0), None, &order),
        Err(RejectReason::OnCooldown)
    );
}

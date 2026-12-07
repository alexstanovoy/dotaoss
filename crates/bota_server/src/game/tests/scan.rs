//! Internal unit test for unseated-slot Scan validation.
//! All protocol-observable Scan E2E tests live in `crates/bota_e2e/tests/vision_lanes_modes/glyph_and_scan.rs`.

use bota_core::DOTA_ID;
use bota_proto::{Order, RejectReason, SlotId, Vec2};

use super::local::mid_config;
use super::support::run;
use crate::game::World;

fn duel() -> World {
    let mut cfg = mid_config();
    cfg.cheats = true;
    assert_eq!(cfg.map, DOTA_ID);
    let mut world = World::for_match(&cfg, cfg.rng());
    world.settle();
    world
}

fn run_to(world: &mut World, tick: u32) {
    assert!(world.tick <= tick, "the clock is past {tick}");
    run(world, tick - world.tick);
}

#[test]
fn an_unseated_slot_may_not_scan_for_either_side() {
    let mut world = duel();
    let ready = world.schedule().scan_first_charge();
    run_to(&mut world, ready);
    assert_eq!(
        world.validate_order(
            SlotId(9),
            None,
            &Order::Scan {
                at: Vec2::from_ints(1, 1)
            }
        ),
        Err(RejectReason::HeroDead)
    );
    assert_eq!(world.scan_ledger(0).charges, 1, "nothing was spent");
}

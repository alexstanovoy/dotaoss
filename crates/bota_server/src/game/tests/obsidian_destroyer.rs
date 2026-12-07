//! Outworld Destroyer (`npc_dota_hero_obsidian_destroyer`) internal RNG-stream invariant.
//!
//! Gameplay tests live in `crates/bota_e2e/tests/heroes_k_o/obsidian_destroyer.rs`.

use bota_proto::HeroId;

use super::support::HeroTestFixture;
use crate::game::wire_id;

/// Whether Essence Flux (30%) procs on a cast by `caster` at `tick`.
fn essence_flux_procs(
    world: &crate::game::World,
    caster: crate::engine::Entity,
    tick: u32,
) -> bool {
    world
        .rng
        .for_unit_at_tick(crate::game::Purpose::EssenceFlux, wire_id(caster), tick)
        .below(100)
        < 30
}

#[test]
fn essence_flux_procs_do_not_repeat_every_256_ticks() {
    let f = HeroTestFixture::new(HeroId::OBSIDIAN_DESTROYER, 400);
    let procs: Vec<bool> = (0..2048)
        .map(|tick| essence_flux_procs(&f.world, f.hero, tick))
        .collect();
    let rate = procs.iter().filter(|&&proc| proc).count();
    assert!(
        (480..750).contains(&rate),
        "about 30% of 2048 casts proc, got {rate}"
    );
    let repeated = (0..1792).filter(|&t| procs[t] == procs[t + 256]).count();
    assert!(
        repeated < 1600,
        "casts 256 ticks apart must roll independently ({repeated} of 1792 agree)"
    );
}

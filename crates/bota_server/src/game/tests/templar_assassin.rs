//! Internal simulation tests for Templar Assassin (`npc_dota_hero_templar_assassin`).
//!
//! Behavioral gameplay coverage lives in `crates/bota_e2e/tests/heroes_s_z/templar_assassin.rs`.
//! This file keeps only tests that assert internal stat-dirty/caching invariants unreachable over
//! the network protocol.

use bota_proto::{EffectId as Ef, HeroId};

use super::support::HeroTestFixture;

#[test]
fn ramped_inner_peace_does_not_rederive_a_meditating_templar_each_tick() {
    let mut f = HeroTestFixture::new(HeroId::TEMPLAR_ASSASSIN, 2000);
    f.step(80);
    assert!(f.has_effect(f.hero, Ef::INNER_PEACE));
    let ramped = f.world.stats.get(f.hero).copied().unwrap().hp_regen;
    f.step(1);
    assert!(
        !f.world.stats_were_flushed(f.hero),
        "a fully ramped Inner Peace changes no stat input"
    );
    assert_eq!(f.world.stats.get(f.hero).unwrap().hp_regen, ramped);
}

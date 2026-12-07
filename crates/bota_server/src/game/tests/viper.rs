//! Internal simulation tests for Viper (`npc_dota_hero_viper`).
//!
//! Behavioral gameplay coverage lives in `crates/bota_e2e/tests/heroes_s_z/viper.rs`.
//! This file keeps only tests that assert internal `World::hash()` state-fingerprint inclusion
//! unreachable over the network protocol.

use bota_proto::HeroId;

use super::support::HeroTestFixture;

#[test]
fn viper_state_contributes_to_world_hash() {
    use crate::engine::Specimen;
    let f = HeroTestFixture::new(HeroId::VIPER, 400);
    let h0 = f.world.hash();
    assert_eq!(f.world.viper, crate::game::ViperState::default());

    let mut cloned = f.world.clone();
    cloned.viper = crate::game::ViperState::high();
    assert_ne!(
        h0,
        cloned.hash(),
        "non-empty ViperState changes world state hash"
    );
}

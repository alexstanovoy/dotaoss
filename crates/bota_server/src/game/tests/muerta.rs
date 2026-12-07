//! Muerta (`npc_dota_hero_muerta`) internal world-hash invariant.
//!
//! Gameplay tests live in `crates/bota_e2e/tests/heroes_k_o/muerta.rs`.

use bota_proto::HeroId;

use super::support::HeroTestFixture;

#[test]
fn world_hash_includes_the_gunslinger_recursion_guard() {
    let mut f = HeroTestFixture::new(HeroId::MUERTA, 300);
    let clear = f.world.hash();
    f.world.muerta.in_gunslinger = true;
    assert_ne!(f.world.hash(), clear);
    f.world.muerta.in_gunslinger = false;
    assert_eq!(f.world.hash(), clear);
}

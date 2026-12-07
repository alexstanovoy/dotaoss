//! Lycan (`npc_dota_hero_lycan`) internal invariants.
//!
//! Gameplay tests live in `crates/bota_e2e/tests/heroes_k_o/lycan.rs`.

use bota_proto::{AbilityId, HeroId};

use crate::game::MAX_LYCAN_WOLVES_PER_OWNER;

use super::support::HeroTestFixture;

#[test]
fn lycan_timed_wolf_cap_evicts_oldest_independently_of_replacement() {
    let mut fx = HeroTestFixture::new(HeroId::LYCAN, 500);
    let mut wolves = Vec::new();
    for _ in 0..=MAX_LYCAN_WOLVES_PER_OWNER {
        wolves.push(fx.world.spawn_timed_summon(
            fx.hero,
            AbilityId::SUMMON_WOLVES,
            &bota_core::heroes::LYCAN_WOLF_UNITS[0],
            fx.mid,
            1500,
            None,
            MAX_LYCAN_WOLVES_PER_OWNER,
        ));
    }
    assert!(!fx.world.entities.contains(wolves[0]));
    assert!(
        wolves[1..]
            .iter()
            .all(|&wolf| fx.world.entities.contains(wolf))
    );
    assert!(fx.world.despawn(fx.hero));
    assert!(wolves.iter().all(|&wolf| !fx.world.entities.contains(wolf)));
}

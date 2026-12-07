//! Internal Ability Draft innate-decoupling unit test for Huskar (`KEPT_INTERNAL`).
//! All behavioral Huskar tests live in `crates/bota_e2e/tests/heroes_d_k/huskar.rs`.

use bota_proto::{AbilityId, Fixed, HeroId};

use super::support::{HeroTestFixture, stats_of};

#[test]
fn huskar_blood_magic_ad_decoupling() {
    let mut ad = HeroTestFixture::new(HeroId::DARK_SEER, 500);
    assert!(stats_of(&ad.world, ad.hero).max_mana > Fixed::ZERO);
    ad.world
        .abilities
        .get_mut(ad.hero)
        .unwrap()
        .slots
        .push(crate::game::AbilityState {
            id: AbilityId::BLOOD_MAGIC,
            level: 1,
            cooldown: 0,
            auto_cast: false,
        });
    ad.world.refresh_stats();
    assert_eq!(
        stats_of(&ad.world, ad.hero).max_mana,
        Fixed::ZERO,
        "Blood Magic must key on AbilityId::BLOOD_MAGIC, not HeroId::HUSKAR"
    );
}

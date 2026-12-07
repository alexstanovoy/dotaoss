//! Internal Ability Draft multishot unit test for Gyrocopter (`KEPT_INTERNAL`).
//! All behavioral Gyrocopter tests live in `crates/bota_e2e/tests/heroes_d_k/gyrocopter.rs`.

use bota_proto::{AbilityId, HeroId, Order, Target, Team};

use super::support::HeroTestFixture;
use crate::game::wire_id;

#[test]
fn melee_hero_with_drafted_multishot_abilities_fires_secondary_targets() {
    for ability in [
        AbilityId::FLAK_CANNON,
        AbilityId::SPLIT_SHOT,
        AbilityId::LIL_SHREDDER,
    ] {
        let mut fx = HeroTestFixture::new(HeroId::SVEN, 140);
        fx.world.drafted_kits.enabled = true;
        let extra = fx.spawn_seated(2, Team::Dire, HeroId::PUDGE, (360, 0));
        let slot_idx = {
            let book = fx.world.abilities.get_mut(fx.hero).expect("book");
            let idx = book.slots.len();
            book.slots.push(crate::game::AbilityState {
                id: ability,
                level: 4,
                cooldown: 0,
                auto_cast: false,
            });
            idx
        };
        assert!(fx.world.begin_ability(
            fx.hero,
            bota_proto::AbilitySlot(slot_idx as u8),
            Target::None
        ));
        if ability == AbilityId::LIL_SHREDDER {
            fx.world.snapfire.shredders[0].extra_targets = 2;
        }
        fx.world.refresh_stats();
        let extra_hp = fx.hp(extra);
        fx.order(
            0,
            Order::Attack {
                target: Target::Unit(wire_id(fx.foe)),
            },
        );
        fx.step(35);
        assert!(
            fx.hp(extra) < extra_hp,
            "melee hero carrying {ability:?} must damage secondary enemy"
        );
    }
}

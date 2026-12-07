//! Internal despawn teardown and whip math unit tests for Ringmaster.
//! Behavioral hero tests live in `crates/bota_e2e/tests/heroes_o_s/ringmaster.rs`.

use bota_proto::{Cheat, HeroId, SlotId, Target, Team};

use super::support::HeroTestFixture;
use crate::game::wire_id;

const ESCAPE_ACT: u8 = 1;

#[test]
fn escape_box_recipient_is_released_when_caster_resets_or_despawns() {
    for despawn in [false, true] {
        let mut fx = HeroTestFixture::new(HeroId::RINGMASTER, 350);
        let ally = fx.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (140, 0));
        fx.world.cheats = true;
        fx.set_level_and_skills(fx.hero, 25, [0, 4, 0, 0, 0, 0]);
        fx.cast(0, ESCAPE_ACT, Target::Unit(wire_id(ally)));
        fx.step(15);
        assert!(fx.world.is_escape_boxed(ally));
        if despawn {
            assert!(fx.world.despawn(fx.hero));
        } else {
            fx.world
                .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut Vec::new());
        }
        assert!(!fx.world.is_escape_boxed(ally));
    }
}

#[test]
fn tame_the_beasts_damage_reaches_four_times_its_minimum_at_full_channel() {
    use crate::game::systems::ringmaster::whip_damage;
    assert_eq!(whip_damage(125, 0), 125);
    assert_eq!(whip_damage(125, 500), 250);
    assert_eq!(whip_damage(125, 1000), 500);
    // The L20 talent adds 75 to the minimum.
    assert_eq!(whip_damage(200, 1000), 800);
    assert_eq!(whip_damage(200, 500), 400);
}

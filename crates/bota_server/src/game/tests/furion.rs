//! Internal sight/ground forest-rebuild consistency test for Nature's Prophet (`KEPT_INTERNAL`).
//! All behavioral Nature's Prophet tests live in `crates/bota_e2e/tests/heroes_d_k/furion.rs`.

use bota_proto::{AbilityId as Ab, HeroId, Target};

use super::support::HeroTestFixture;
use crate::game::wire_id;

fn set_furion_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r_lvl: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::SPROUT => q,
                    Ab::TELEPORTATION => w,
                    Ab::FORCE_OF_NATURE => e,
                    Ab::WRATH_OF_NATURE => r_lvl,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

#[test]
fn sprout_planting_and_expiry_lay_sight_and_ground_as_from_scratch() {
    let mut f = HeroTestFixture::new(HeroId::FURION, 400);
    set_furion_skills(&mut f, 7, 4, 0, 0, 0);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert_eq!(f.world.trees.planted().len(), 8);
    super::shredder::assert_forest_laid_as_from_scratch(&mut f.world);
    f.step(125);
    assert!(f.world.trees.planted().is_empty(), "the ring has gone");
    super::shredder::assert_forest_laid_as_from_scratch(&mut f.world);
}

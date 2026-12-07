//! Lone Druid (`npc_dota_hero_lone_druid`) internal invariants.
//!
//! Gameplay tests live in `crates/bota_e2e/tests/heroes_k_o/lone_druid.rs`.

use bota_core::ModifierKind;
use bota_proto::HeroId;

use crate::game::Modifier;

use super::support::{HeroTestFixture, full_mana};

fn druid(enemy_offset: i32) -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(HeroId::LONE_DRUID, enemy_offset);
    fx.set_level_and_skills(fx.hero, 1, [0, 0, 0, 1, 0]);
    fx.world.put_modifier(
        fx.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(100_000)),
    );
    fx.world.refresh_stats();
    fx
}

#[test]
fn summoning_a_bear_without_a_seated_druid_fails_and_leaves_no_bear_behind() {
    let mut fx = druid(2000);
    let bodies = fx.world.entities.len();
    fx.world.seats[0].unit = None;
    full_mana(&mut fx.world, fx.hero);
    assert!(!fx.world.cast_spirit_bear(fx.hero, 0));
    assert_eq!(fx.world.entities.len(), bodies);
    assert!(fx.world.lone_druid.bears.is_empty());
}

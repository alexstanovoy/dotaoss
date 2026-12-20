//! Fixtures the systems unit tests share.

use dotaoss_core::{MELEE_CREEP, UnitDef};
use dotaoss_proto::{Fixed, ModifierSpec};

use crate::game::{Def, Entity, World};

/// What takes a strike and never falls: no armor, no mending, no swing back.
pub(super) const ANVIL: UnitDef = UnitDef {
    max_hp: 30_000,
    armor: 0,
    damage: 0,
    hp_regen: Fixed::ZERO,
    ..MELEE_CREEP
};

/// Sets how fast a body swings, at `speed` where [`rules::BASE_ATTACK_SPEED`]
/// is its plain pace, by giving it a body of its own kind at that pace. The
/// body is leaked: tests make a handful.
pub(super) fn swing_at(world: &mut World, entity: Entity, speed: i32) {
    let plain = world.def.get(entity).expect("has a body").0;
    let quick: &'static UnitDef = Box::leak(Box::new(UnitDef {
        attack_speed: speed,
        ..*plain
    }));
    world.def.insert(entity, Def::new(quick));
}

pub(super) fn spec(change: impl FnOnce(&mut ModifierSpec)) -> ModifierSpec {
    let mut spec = ModifierSpec::NOMINAL;
    change(&mut spec);
    spec
}

/// A spec with a non-neutral value in every field, inside the bounds.
pub(super) fn a_spec() -> ModifierSpec {
    ModifierSpec {
        magic_resist: 1_000,
        status_resist: 2_000,
        physical_damage: 11_000,
        magic_damage: 12_000,
        pure_damage: 13_000,
        cooldown_rate: 9_000,
        mana_cost_rate: 8_000,
        move_speed: 8_500,
        max_hp: 11_000,
        max_mana: 12_000,
        gold_income: 7_500,
        attack_speed: 600,
    }
}

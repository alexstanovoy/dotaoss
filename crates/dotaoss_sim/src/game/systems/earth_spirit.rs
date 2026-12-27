//! Earth Spirit (`npc_dota_hero_earth_spirit`) abilities: Boulder Smash, Rolling Boulder,
//! Geomagnetic Grip, Stone Remnant (innate), Enchant Remnant (Scepter), and Magnetize.

use dotaoss_core::clamp_to_map;
use dotaoss_proto::{AbilityId, EffectId, Fixed, Target, Vec2};

use crate::engine::Entity;
use crate::game::World;

pub const PETRIFY_EFFECTS: [EffectId; 2] = [
    EffectId::EARTH_SPIRIT_PETRIFIED,
    EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY,
];

#[derive(Clone, Copy)]
pub struct EarthSpiritUnit {
    pub entity: Entity,
    pub allied: bool,
    pub petrified: bool,
}

impl EarthSpiritUnit {
    pub fn shieldable(self) -> bool {
        !self.allied && !self.petrified
    }
}

pub fn step_in_dir(pos: Vec2, dir_x: i32, dir_y: i32, dist: Fixed) -> Vec2 {
    let dx = Fixed {
        raw: ((i64::from(dist.raw) * i64::from(dir_x)) / 1000) as i32,
    };
    let dy = Fixed {
        raw: ((i64::from(dist.raw) * i64::from(dir_y)) / 1000) as i32,
    };
    clamp_to_map(Vec2 {
        x: pos.x + dx,
        y: pos.y + dy,
    })
}

pub struct KickParams {
    pub radius: i32,
    pub damage: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
    pub speed: i32,
    pub rock_dist: i32,
    pub unit_dist: i32,
}

impl World {
    pub fn can_smash_while_petrified(&self, caster: Entity, ability: AbilityId) -> bool {
        ability == AbilityId::BOULDER_SMASH
            && self.earth_spirit.petrifies.iter().any(|p| {
                p.caster == caster && p.target == caster && self.earth_spirit_petrified(caster)
            })
    }
    pub fn earth_spirit_target_allowed(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
    ) -> bool {
        match target {
            Target::Unit(id) => self
                .of_wire(id)
                .and_then(|unit| self.earth_spirit_unit(caster, ability, unit))
                .is_some(),
            Target::Pos(at) if ability == AbilityId::PETRIFY => {
                self.nearby_enchant_stone(caster, at).is_some()
            }
            Target::Pos(_) => true,
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => false,
        }
    }
    pub fn earth_spirit_spell_block(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
    ) -> Option<Option<Entity>> {
        match target {
            Target::Unit(id) => {
                let level = usize::from(self.carried_level(caster, ability).saturating_sub(1));
                let target =
                    self.earth_spirit_unit_in_reach(caster, ability, level, self.of_wire(id)?)?;
                Some(target.shieldable().then_some(target.entity))
            }
            Target::Pos(_) => self
                .earth_spirit_target_allowed(caster, ability, target)
                .then_some(None),
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => None,
        }
    }
    pub fn enchant_stone_pos(&self, caster: Entity, aim: Vec2) -> Option<Vec2> {
        let index = self.nearby_enchant_stone(caster, aim)?;
        Some(self.earth_spirit.stones[index].pos)
    }
}

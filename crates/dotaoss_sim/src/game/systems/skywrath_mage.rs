//! Skywrath Mage (`npc_dota_hero_skywrath_mage`) abilities: Arcane Bolt, Concussive Shot,
//! Ancient Seal, Shield of the Scion (innate), and Mystic Flare.

use dotaoss_core::Damage;
use dotaoss_core::heroes::skywrath_mage::data::{
    SKYWRATH_MAGE_ARCANE_BOLT_V, SKYWRATH_MAGE_CONCUSSIVE_SHOT_V,
};
use dotaoss_proto::{AbilityId, Fixed};

use crate::engine::Entity;
use crate::game::World;

impl World {
    pub fn skywrath_projectile_vision(&self, owner: Entity, ability: AbilityId) -> i32 {
        match ability {
            AbilityId::ARCANE_BOLT => {
                self.lv_int(owner, &SKYWRATH_MAGE_ARCANE_BOLT_V.bolt_vision, 0)
            }
            AbilityId::CONCUSSIVE_SHOT => {
                self.lv_aoe(owner, &SKYWRATH_MAGE_CONCUSSIVE_SHOT_V.shot_vision, 0)
            }
            _ => 0,
        }
    }
    /// Arcane Bolt's damage as `caster` learned it, with the intelligence of whoever's bolt it is,
    /// in whole points and the fraction left over.
    pub fn arcane_bolt_damage(&self, caster: Entity, level: usize, thrower: Entity) -> (i32, u16) {
        let base = self.lv_int(caster, &SKYWRATH_MAGE_ARCANE_BOLT_V.bolt_damage, level);
        let multiplier = self
            .lv(caster, &SKYWRATH_MAGE_ARCANE_BOLT_V.int_multiplier, level)
            .0;
        let intelligence = self
            .stats
            .get(thrower)
            .map_or(Fixed::ZERO, |s| s.attributes.intelligence);
        Damage::whole(base)
            .saturating_add(Damage::fixed(intelligence).ratio(i64::from(multiplier), 1_000))
            .parts()
    }
}

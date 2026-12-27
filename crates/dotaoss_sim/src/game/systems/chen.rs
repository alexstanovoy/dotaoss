//! Chen (`npc_dota_hero_chen`): Penitence, Holy Persuasion and the Anoint of its converts,
//! Divine Favor, the innate Zealot, and Hand of God.

use dotaoss_core::UnitDef;
use dotaoss_core::heroes::chen::data::CHEN_HOLY_PERSUASION;
use dotaoss_proto::{AbilityId, Target};

use crate::engine::Entity;
use crate::game::World;

/// Where Zealot raises the Anointed Zealot, beside Chen.
pub const ZEALOT_OFFSET: (i32, i32) = (120, 0);

/// The lane creeps an Anointed Zealot can be, by the index its template names.
pub const LANE_ZEALOTS: [&UnitDef; 12] = [
    &dotaoss_core::MELEE_CREEP,
    &dotaoss_core::RANGED_CREEP,
    &dotaoss_core::SIEGE_CREEP,
    &dotaoss_core::FLAGBEARER_CREEP,
    &dotaoss_core::SUPER_MELEE_CREEP,
    &dotaoss_core::SUPER_RANGED_CREEP,
    &dotaoss_core::SUPER_SIEGE_CREEP,
    &dotaoss_core::SUPER_FLAGBEARER_CREEP,
    &dotaoss_core::MEGA_MELEE_CREEP,
    &dotaoss_core::MEGA_RANGED_CREEP,
    &dotaoss_core::MEGA_SIEGE_CREEP,
    &dotaoss_core::MEGA_FLAGBEARER_CREEP,
];

impl World {
    pub fn persuasion_dismissal_target(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
    ) -> Option<Entity> {
        if ability != AbilityId::HOLY_PERSUASION {
            return None;
        }
        let unit = self.unit_aimed_at(target)?;
        let record = self.persuasion_record(unit)?;
        (self.owner.get(caster) == Some(&record.seat)
            && self.owner.get(unit) == Some(&record.seat)
            && matches!(
                record.family,
                AbilityId::HOLY_PERSUASION | AbilityId::HAND_OF_GOD | AbilityId::ZEALOT
            ))
        .then_some(unit)
    }
    pub fn persuasion_dismissal_locked(&self, caster: Entity, convert: Entity) -> bool {
        let window = self
            .talented(caster, CHEN_HOLY_PERSUASION.value("unsummon_time"), 0)
            .secs()
            .ticks();
        self.persuasion_record(convert)
            .and_then(|record| record.last_damage_tick)
            .is_some_and(|last| self.tick.saturating_sub(last) < window)
    }
    /// Whether `unit` is its persuader's living Anointed Zealot.
    pub fn is_anointed_zealot(&self, unit: Entity) -> bool {
        self.chen
            .zealots
            .iter()
            .any(|zealot| zealot.unit == Some(unit))
    }
}

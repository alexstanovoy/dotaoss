//! The razes, the souls gathered from what falls, and the requiem the souls
//! feed. His presence is an aura ([`World::tick_auras`]).

use dotaoss_core::{Laying, ModFlags, ModifierKind, Talent};
use dotaoss_proto::{AbilityId, EffectId};

use crate::game::World;

use crate::engine::Entity;

impl World {
    /// What a line of Requiem of `level` lays on whoever it burns: the slow of its table, with
    /// the resistance the line tears (`tear`), and the fear.
    pub fn requiem_holds(level: usize, tear: i32) -> [dotaoss_core::DeltaModifier; 2] {
        let torn = [tear];
        let slow = Self::effect_stat(
            EffectId::REQUIEM_SLOW,
            &Laying::unbonused(level).with_kept(&torn),
        );
        [
            ModifierKind::stat_mod(EffectId::REQUIEM_SLOW, slow.delta, ModFlags::NONE),
            ModifierKind::Feared.into(),
        ]
    }
    /// Whether a raze or a requiem line of one side, from what and with
    /// which ability, lands on another entity: anything hostile to it that
    /// area spells strike, seen or not, and the ability reaches for spell
    /// immunity. As in Dota, an area hits whatever stands in it, in the fog or
    /// invisible, but never a building or a ward.
    pub fn burns(&self, (from, with): (Entity, AbilityId), other: Entity) -> bool {
        self.hostile_unseen(from, other)
            && self.spell_reaches(with, other)
            && self.struck_by_area_spells(other)
    }
    /// Whether an entity has learned a talent. A fallen hero's book is on
    /// its seat and answers nothing here.
    pub fn has_talent(&self, entity: Entity, talent: Talent) -> bool {
        self.abilities
            .get(entity)
            .is_some_and(|book| book.has_talent(talent))
    }
    /// The active rank of a carried ability. A retained grant rank has no effect without its upgrade.
    pub fn carried_level(&self, entity: Entity, id: AbilityId) -> u8 {
        if !self.ability_upgrade_enabled(entity, id) {
            return 0;
        }
        self.abilities.get(entity).map_or(0, |book| {
            book.active_entries()
                .find(|(_, slot)| slot.id == id)
                .map_or(0, |(_, slot)| {
                    slot.level + self.scepter_ability_levels(entity, slot.id)
                })
        })
    }
    /// The learned rank as an index into the ability's per-rank values.
    pub fn learned_rank(&self, entity: Entity, id: AbilityId) -> Option<usize> {
        self.carried_level(entity, id)
            .checked_sub(1)
            .map(usize::from)
    }
}

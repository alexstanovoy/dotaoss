//! Huskar (`npc_dota_hero_huskar`) abilities: Inner Fire, Burning Spear,
//! Berserker's Blood, Blood Magic (innate), and Life Break.

use dotaoss_proto::AbilityId as Ab;

use crate::engine::Entity;
use crate::game::World;

/// Maximum distance a Life Break target may move away before the leap aborts.
pub const LIFE_BREAK_BREAK_DISTANCE: i32 = 1400;

/// Arrival distance in world units for Life Break impact.
pub const LIFE_BREAK_IMPACT_DISTANCE: i32 = 128;

/// Maximum ticks a Life Break leap may last before timing out (bounded safety cap).
pub const LIFE_BREAK_MAX_TICKS: u16 = 120;

impl World {
    /// Whether `unit` holds the `Blood Magic` innate (AD-ready: keyed on `AbilityId::BLOOD_MAGIC`,
    /// never on `HeroId::HUSKAR`).
    pub fn has_blood_magic(&self, unit: Entity) -> bool {
        self.has_ability_or_innate(unit, Ab::BLOOD_MAGIC)
    }
    /// Whether Huskar is leaping at a Life Break target: the leap owns his movement and swings.
    pub fn is_life_breaking(&self, caster: Entity) -> bool {
        self.huskar.leaps.iter().any(|leap| leap.caster == caster)
    }
}

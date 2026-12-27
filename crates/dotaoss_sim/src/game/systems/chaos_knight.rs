//! Chaos Knight (`npc_dota_hero_chaos_knight`): Chaos Bolt, Reality Rift, Chaos Strike,
//! Armageddon (innate + cancel sub-ability), and Phantasm.

use dotaoss_core::ModifierKind as Mk;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Inflictor};

use crate::engine::Entity;
use crate::game::World;

/// Hard cap on active Phantasm / Shard Chaos Bolt illusions per owner.
pub const MAX_PHANTASM_ILLUSIONS: usize = 12;

/// Search radius for owned illusions pulled by Reality Rift.
pub const REALITY_RIFT_ILLUSION_RADIUS: i32 = 1375;

impl World {
    pub fn armageddon_available(&self, caster: Entity) -> bool {
        self.wave5a.armageddon_ready.contains(&caster)
            && self.entities.iter().any(|illusion| {
                self.illusion
                    .get(illusion)
                    .is_some_and(|i| i.owner() == caster)
                    && self.alive(illusion)
                    && self.modifiers.get(illusion).is_some_and(|mods| {
                        mods.active().any(|m| {
                            m.kind == Mk::Illusion
                                && m.inflictor == Some(Inflictor::Ability(Ab::PHANTASM))
                        })
                    })
            })
    }
    pub fn armageddon_owns_movement(&self, unit: Entity) -> bool {
        self.has_effect(unit, Ef::ARMAGEDDON_WINDUP) || self.has_effect(unit, Ef::ARMAGEDDON_CHARGE)
    }
}

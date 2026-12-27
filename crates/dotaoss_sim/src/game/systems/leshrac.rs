//! Leshrac (`npc_dota_hero_leshrac`) abilities: Split Earth, Diabolic Edict, Lightning Storm,
//! Nihilism (Scepter), Defilement (innate), and Pulse Nova.

use dotaoss_proto::EffectId as Ef;

use crate::engine::Entity;
use crate::game::World;

impl World {
    /// Whether `unit` currently has Pulse Nova toggled on.
    pub fn is_pulse_nova_on(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == Ef::LESHRAC_PULSE_NOVA)
        })
    }
}

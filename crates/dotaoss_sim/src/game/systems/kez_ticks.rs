//! What Kez's casts leave running, the cooldowns each discipline pair shares, and what his
//! attacks do: Kazurai Katana's bleed, Falcon Rush's echo, Shodo Sai's mark and parry.

use dotaoss_core::{ModFlags, ModifierKind, StatDelta};
use dotaoss_proto::EffectId as Ef;

use crate::engine::Entity;
use crate::game::World;

/// A debuff of Kez's that a basic dispel removes.
pub fn kez_debuff(effect: Ef, delta: StatDelta, flags: ModFlags) -> dotaoss_core::DeltaModifier {
    ModifierKind::stat_mod(effect, delta, flags)
}

impl World {
    /// Whether `unit` does not walk for a Kez's sake: he lunges, and his attack order does not
    /// walk him on top of it, or his katana is stuck in it.
    pub fn kez_owns_movement(&self, unit: Entity) -> bool {
        let lunges = self.kez.rushes.iter().any(|rush| rush.owner == unit)
            && !self.held(unit)
            && !self.rooted(unit);
        lunges
            || self
                .kez
                .impales
                .iter()
                .any(|impale| impale.target == unit && !impale.out)
    }
}

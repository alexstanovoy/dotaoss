//! Outworld Destroyer (`npc_dota_hero_obsidian_destroyer`) — Arcane Orb, Astral Imprisonment,
//! Objurgation (active + passive max mana + Scepter auto-barrier), Essence Flux (innate),
//! and Sanity's Eclipse.

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};

pub const MAX_OD_SCEPTER_CDS: usize = 32;
pub const MAX_ASTRAL_STEALS: usize = 64;
pub const MAX_ASTRAL_PRISONS: usize = 32;

/// One side of Astral Imprisonment's steal of max mana: what its caster gained, or what its victim
/// lost. Each goes with the death of the one who has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AstralManaSteal {
    pub wearer: Entity,
    pub caster: Entity,
    pub amount: i32,
    pub expires_tick: u32,
}

/// Snapshot of an active Astral Imprisonment banishment so expiry deals exact damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AstralPrison {
    pub victim: Entity,
    pub caster: Entity,
    pub damage: i32,
    pub damage_radius: i32,
    pub is_enemy: bool,
}

/// Match-scoped Outworld Destroyer runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x66)]
pub struct ObsidianDestroyerState {
    /// `(unit, ready_tick)` for Objurgation Scepter automatic barrier cooldown.
    pub scepter_cd: Vec<(Entity, u32)>,
    /// Active Astral Imprisonment max-mana steals.
    pub mana_steals: Vec<AstralManaSteal>,
    /// Active Astral Imprisonment banishment snapshots.
    pub prisons: Vec<AstralPrison>,
}

impl World {
    pub fn remove_astral_mana_steals(&mut self, mut remove: impl FnMut(&AstralManaSteal) -> bool) {
        let mut expired = Vec::new();
        self.obsidian_destroyer.mana_steals.retain(|steal| {
            if remove(steal) {
                expired.push((steal.wearer, steal.amount > 0));
                false
            } else {
                true
            }
        });
        for (wearer, gained) in expired {
            self.sync_astral_mana_steal(wearer, gained);
        }
    }
}

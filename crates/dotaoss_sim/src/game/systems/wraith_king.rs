//! Wraith King's abilities: Wraithfire Blast, Bone Guard, Mortal Strike, Vampiric Spirit, and Reincarnation.

use dotaoss_proto::{AbilityId as Ab, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};

/// A Bone Guard whose skeletons are still rising.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RisingGuard {
    pub wk: Entity,
    pub level: u8,
    pub center: Vec2,
    pub count: u16,
    pub risen: u16,
    /// Ticks to the next one.
    pub wait: u16,
}

/// Bounded cap on allied heroes tracked for Wraith King's lingering Scepter Wraith Delay aura.
pub const MAX_WRAITH_AURA_ENTRIES: usize = dotaoss_proto::game_limits::MAX_DRAFT_HEROES;

/// One allied hero's lingering Scepter Wraith Delay aura record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct WraithAuraLinger {
    pub ally: Entity,
    pub wk: Entity,
    pub ticks_left: u16,
}

/// Match-scoped Wraith King runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0xcb)]
pub struct WraithKingState {
    pub rising: Vec<RisingGuard>,
    pub wraith_aura: Vec<WraithAuraLinger>,
}

impl World {
    /// Whether `ability` is not cast on `unit` for its Wraith Delay: Culling Blade alone (Dota
    /// 7.42a, build 7029).
    pub fn wraith_delay_refuses(&self, unit: Entity, ability: Ab) -> bool {
        ability == Ab::CULLING_BLADE && self.has_wraith_delay(unit)
    }
    /// Which reincarnation source (`Rebirth::Spell` or `Rebirth::Aegis`) is ready for `unit`.
    pub fn rebirth_of(&self, unit: Entity) -> Option<dotaoss_core::Rebirth> {
        if self.wk_reincarnation_ready(unit).is_some() {
            Some(dotaoss_core::Rebirth::Spell)
        } else if self.reincarnation_item(unit).is_some() {
            Some(dotaoss_core::Rebirth::Aegis)
        } else {
            None
        }
    }

    /// Whether a lethal blow on `unit` would be undone: Reincarnation or a reincarnating item.
    pub fn reincarnation_ready(&self, unit: Entity) -> bool {
        self.rebirth_of(unit).is_some()
    }
}

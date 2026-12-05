//! World-level deterministic state for Lone Druid: the persistent Spirit Bear's identity and
//! bag, Entangle stack counters, the bear's recent-damage marks, and True Form runs.
//! Contributes zero bytes to `World`'s state hash while idle.

use bota_proto::Talents;

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, Inventory};

/// One bear identity per seat's druid.
pub const MAX_BEAR_SLOTS: usize = bota_proto::limits::MAX_SEATS;

/// Targets carrying Entangle stacks at once, across the match.
pub const MAX_ENTANGLE_COUNTERS: usize = 128;

/// Concurrent True Form runs: one per druid.
pub const MAX_TRUE_FORMS: usize = bota_proto::limits::MAX_SEATS;

/// The Spirit Bear of one druid. The bear body comes and goes; its bag stays here while it is
/// dead, so what it carried is waiting for the next summon, and so do the talents it learned.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BearSlot {
    pub druid: Entity,
    /// The living body, absent while the bear is dead.
    pub bear: Option<Entity>,
    /// What the dead bear carried.
    pub bag: Option<Inventory>,
    /// The tick the bag was put away, to catch item cooldowns up on the next summon.
    pub stashed_at: u32,
    /// The slots of [`bota_core::heroes::lone_druid::SPIRIT_BEAR_TALENTS`] the bear learned:
    /// the one record of them, which every body of the bear's wears.
    #[state_hash(ext = 0x01)]
    pub talents: Talents,
    /// Spirit Bear's own Black King Bar duration-tier counter, independent of the druid's.
    #[state_hash(ext = 0x02)]
    pub bkb_uses: u8,
    /// The tick the bear took in its druid's spirit, if it is still holding it.
    #[state_hash(ext = 0x03)]
    pub stored_since: Option<u32>,
}

impl BearSlot {
    /// Whether the slot still stands for anything: a body, a bag or a learned talent.
    pub fn holds_anything(&self) -> bool {
        self.bear.is_some()
            || self.bag.is_some()
            || self.talents != Talents::default()
            || self.bkb_uses > 0
    }
}

/// Entangle stacks on one enemy, shared by the druid and the bear.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EntangleCounter {
    pub target: Entity,
    pub stacks: u8,
    pub expires_at: u32,
}

/// The bear took damage from an enemy hero until `until`: Return cannot be channelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BearHurt {
    pub bear: Entity,
    pub until: u32,
}

/// One True Form: transforming until `changes_at`, then melee until `ends_at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TrueFormRun {
    pub druid: Entity,
    pub level: u8,
    pub changes_at: u32,
    pub ends_at: u32,
    pub changed: bool,
    /// The maximum health the change added, which its end takes back to the point, whatever
    /// the druid learned or lost meanwhile.
    pub added_hp: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[state_hash(ext = 0xd9)]
pub struct LoneDruidState {
    pub bears: Vec<BearSlot>,
    pub counters: Vec<EntangleCounter>,
    pub hurt: Vec<BearHurt>,
    pub forms: Vec<TrueFormRun>,
}

impl LoneDruidState {
    pub fn is_idle(&self) -> bool {
        let Self {
            bears,
            counters,
            hurt,
            forms,
        } = self;
        bears.is_empty() && counters.is_empty() && hurt.is_empty() && forms.is_empty()
    }
}

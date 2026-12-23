//! Match-scoped runtime state for Hero Wave 5A (Chaos Knight & Ogre Magi).
//! Emits zero bytes to `StateHash` when empty so matches without these heroes preserve digests.

use dotaoss_proto::{AbilityId, ItemId, Vec2};

use crate::engine::{Entity, Fnv, Specimen, StateHash};

pub const MAX_PHANTASM_SPLITS: usize = 16;
pub const MAX_ARMAGEDDON_UNITS: usize = 16;
pub const MAX_ARMAGEDDON_HITS: usize = 32;
pub const MAX_MULTICAST_PENDING: usize = 32;

/// Pending Chaos Knight Phantasm invulnerability split awaiting illusion spawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct PhantasmSplit {
    pub caster: Entity,
    pub level: u8,
    pub ticks_left: u16,
}

/// Passive Armageddon movement speed build-up tracker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct ArmageddonSpeed {
    pub unit: Entity,
    /// Bonus speed in units of one thirtieth of a world unit per second.
    pub bonus_steps: i32,
}

/// Active Armageddon directional charge state.
#[derive(Clone, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct ArmageddonCharge {
    pub caster: Entity,
    pub dir: Vec2,
    pub ticks_left: u16,
    pub illusions: Vec<Entity>,
    pub hit_targets: Vec<Entity>,
    #[state_hash(ext = 1)]
    pub windup_started: Option<u32>,
    #[state_hash(ext = 2)]
    pub speed_bonus: dotaoss_proto::Fixed,
    /// The ticks its whole run takes, once it runs.
    #[state_hash(ext = 3)]
    pub run_ticks: u16,
}

/// What a delayed Ogre Magi Multicast wave repeats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub enum MulticastKind {
    Ability { id: AbilityId, level: u8 },
    Item { id: ItemId },
}

impl StateHash for MulticastKind {
    fn state_hash(&self, fnv: &mut Fnv) {
        match *self {
            Self::Ability { id, level } => {
                fnv.u8(1);
                id.state_hash(fnv);
                level.state_hash(fnv);
            }
            Self::Item { id } => {
                fnv.u8(2);
                id.state_hash(fnv);
            }
        }
    }
}

/// One queued Ogre Magi Multicast repeat chain.
#[derive(Clone, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct PendingMulticast {
    pub caster: Entity,
    pub kind: MulticastKind,
    pub target: Entity,
    pub used_targets: Vec<Entity>,
    pub ticks_left: u16,
    pub delay_ticks: u16,
    pub waves_left: u8,
}

/// Combined match-scoped runtime state for Chaos Knight and Ogre Magi.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct Wave5aState {
    pub phantasm_splits: Vec<PhantasmSplit>,
    pub armageddon_speeds: Vec<ArmageddonSpeed>,
    pub armageddon_ready: Vec<Entity>,
    pub armageddon_charges: Vec<ArmageddonCharge>,
    pub multicasts: Vec<PendingMulticast>,
}

impl Wave5aState {
    pub fn is_idle(&self) -> bool {
        let Self {
            phantasm_splits,
            armageddon_speeds,
            armageddon_ready,
            armageddon_charges,
            multicasts,
        } = self;
        phantasm_splits.is_empty()
            && armageddon_speeds.is_empty()
            && armageddon_ready.is_empty()
            && armageddon_charges.is_empty()
            && multicasts.is_empty()
    }

    pub fn clear_for(&mut self, unit: Entity) {
        self.phantasm_splits.retain(|s| s.caster != unit);
        self.armageddon_speeds.retain(|s| s.unit != unit);
        self.armageddon_ready.retain(|&caster| caster != unit);
        self.armageddon_charges.retain(|c| c.caster != unit);
        self.multicasts.retain(|m| m.caster != unit);
    }
}

impl StateHash for Wave5aState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.phantasm_splits.is_empty() {
            fnv.u8(0xac);
            self.phantasm_splits.state_hash(fnv);
        }
        if !self.armageddon_speeds.is_empty() {
            fnv.u8(0xED);
            self.armageddon_speeds.state_hash(fnv);
        }
        if !self.armageddon_ready.is_empty() {
            fnv.u8(0xF0);
            self.armageddon_ready.state_hash(fnv);
        }
        if !self.armageddon_charges.is_empty() {
            fnv.u8(0xEE);
            self.armageddon_charges.state_hash(fnv);
        }
        if !self.multicasts.is_empty() {
            fnv.u8(0xEF);
            self.multicasts.state_hash(fnv);
        }
    }
}

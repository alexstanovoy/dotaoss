//! Match-scoped runtime state for Hero Wave 5A (Chaos Knight & Ogre Magi).
//! Emits zero bytes to `StateHash` when empty so matches without these heroes preserve digests.

use bota_proto::{AbilityId, ItemId, Vec2};

use crate::engine::{Entity, Fnv, StateHash};

pub const MAX_PHANTASM_SPLITS: usize = 16;
pub const MAX_ARMAGEDDON_UNITS: usize = 16;
pub const MAX_ARMAGEDDON_HITS: usize = 32;
pub const MAX_MULTICAST_PENDING: usize = 32;

/// Pending Chaos Knight Phantasm invulnerability split awaiting illusion spawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhantasmSplit {
    pub caster: Entity,
    pub level: u8,
    pub ticks_left: u16,
}

impl StateHash for PhantasmSplit {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        self.level.state_hash(fnv);
        self.ticks_left.state_hash(fnv);
    }
}

/// Passive Armageddon movement speed build-up tracker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArmageddonSpeed {
    pub unit: Entity,
    pub last_pos: Vec2,
    pub bonus_milli: i32,
}

impl StateHash for ArmageddonSpeed {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.unit.state_hash(fnv);
        self.last_pos.state_hash(fnv);
        self.bonus_milli.state_hash(fnv);
    }
}

/// Active Armageddon directional charge state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArmageddonCharge {
    pub caster: Entity,
    pub dir: Vec2,
    pub ticks_left: u16,
    pub illusions: Vec<Entity>,
    pub hit_targets: Vec<Entity>,
}

impl StateHash for ArmageddonCharge {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        self.dir.state_hash(fnv);
        self.ticks_left.state_hash(fnv);
        self.illusions.state_hash(fnv);
        self.hit_targets.state_hash(fnv);
    }
}

/// What a delayed Ogre Magi Multicast wave repeats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingMulticast {
    pub caster: Entity,
    pub kind: MulticastKind,
    pub target: Entity,
    pub used_targets: Vec<Entity>,
    pub ticks_left: u16,
    pub delay_ticks: u16,
    pub waves_left: u8,
}

impl StateHash for PendingMulticast {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        self.kind.state_hash(fnv);
        self.target.state_hash(fnv);
        self.used_targets.state_hash(fnv);
        self.ticks_left.state_hash(fnv);
        self.delay_ticks.state_hash(fnv);
        self.waves_left.state_hash(fnv);
    }
}

/// Combined match-scoped runtime state for Chaos Knight and Ogre Magi.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wave5aState {
    pub phantasm_splits: Vec<PhantasmSplit>,
    pub armageddon_speeds: Vec<ArmageddonSpeed>,
    pub armageddon_ready: Vec<Entity>,
    pub armageddon_charges: Vec<ArmageddonCharge>,
    pub multicasts: Vec<PendingMulticast>,
}

impl Wave5aState {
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

#[cfg(test)]
impl crate::engine::Specimen for Wave5aState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            phantasm_splits: vec![PhantasmSplit {
                caster: crate::engine::Specimen::high(),
                level: 3,
                ticks_left: 15,
            }],
            armageddon_speeds: vec![ArmageddonSpeed {
                unit: crate::engine::Specimen::high(),
                last_pos: crate::engine::Specimen::high(),
                bonus_milli: 20_000,
            }],
            armageddon_ready: vec![crate::engine::Specimen::high()],
            armageddon_charges: vec![ArmageddonCharge {
                caster: crate::engine::Specimen::high(),
                dir: crate::engine::Specimen::high(),
                ticks_left: 30,
                illusions: vec![crate::engine::Specimen::high()],
                hit_targets: vec![crate::engine::Specimen::high()],
            }],
            multicasts: vec![PendingMulticast {
                caster: crate::engine::Specimen::high(),
                kind: MulticastKind::Ability {
                    id: AbilityId::FIREBLAST,
                    level: 4,
                },
                target: crate::engine::Specimen::high(),
                used_targets: vec![crate::engine::Specimen::high()],
                ticks_left: 18,
                delay_ticks: 18,
                waves_left: 3,
            }],
        }
    }
}

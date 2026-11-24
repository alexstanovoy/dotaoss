//! World-level deterministic state for Item Wave E (Manta Style splits, Meteor Hammer /
//! Starforge channels & impacts, Hand of Midas charge recharges, Aeon Disk escalating proc
//! counts). Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{ItemId, SlotId, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum pending Meteor Hammer / Starforge drops across a match (bounded DoS cap).
pub const MAX_PENDING_METEORS: usize = 64;

/// A pending Manta Style split waiting its `0.1s` (`3` tick) invulnerability window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MantaSplit {
    pub hero: Entity,
    pub land_tick: u32,
}

state_hash!(MantaSplit { hero, land_tick });

/// Tracks an illusion spawned by Manta Style so recasting Manta replaces only Manta illusions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MantaIllusion {
    pub owner: Entity,
    pub illusion: Entity,
}

state_hash!(MantaIllusion { owner, illusion });

/// An active Meteor Hammer or Starforge channel storing the aimed ground point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelingMeteor {
    pub caster: Entity,
    pub item: ItemId,
    pub at: Vec2,
    pub radius: i32,
    pub impact_hp_pct: i32,
}

state_hash!(ChannelingMeteor {
    caster,
    item,
    at,
    radius,
    impact_hp_pct
});

/// A falling Meteor Hammer / Starforge meteor waiting `land_time` (`0.5s` = 15 ticks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingMeteor {
    pub caster: Entity,
    pub team: Team,
    pub item: ItemId,
    pub at: Vec2,
    pub radius: i32,
    pub impact_hp_pct: i32,
    pub land_tick: u32,
    pub damage_amp_bp: i32,
}

state_hash!(PendingMeteor {
    caster,
    team,
    item,
    at,
    radius,
    impact_hp_pct,
    land_tick,
    damage_amp_bp
});

/// Per-unit Hand of Midas charge recharge timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MidasRecharge {
    pub owner: Entity,
    pub ticks_left: u32,
}

state_hash!(MidasRecharge { owner, ticks_left });

/// Per-seat Aeon Disk Combo Breaker proc count (`0..=3`, indexing escalating cooldowns).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AeonProcCount {
    pub slot: SlotId,
    pub procs: u8,
}

state_hash!(AeonProcCount { slot, procs });

/// Match-scoped Item Wave E runtime state. Emits zero bytes to `StateHash` when empty so
/// matches without Wave E items preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemWaveEState {
    pub manta_splits: Vec<MantaSplit>,
    pub manta_illusions: Vec<MantaIllusion>,
    pub channeling_meteors: Vec<ChannelingMeteor>,
    pub pending_meteors: Vec<PendingMeteor>,
    pub midas_recharges: Vec<MidasRecharge>,
    pub aeon_procs: Vec<AeonProcCount>,
}

impl StateHash for ItemWaveEState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.manta_splits.is_empty() {
            fnv.u8(0xbe);
            self.manta_splits.state_hash(fnv);
        }
        if !self.manta_illusions.is_empty() {
            fnv.u8(0xbf);
            self.manta_illusions.state_hash(fnv);
        }
        if !self.channeling_meteors.is_empty() {
            fnv.u8(0xc0);
            self.channeling_meteors.state_hash(fnv);
        }
        if !self.pending_meteors.is_empty() {
            fnv.u8(0xc1);
            self.pending_meteors.state_hash(fnv);
        }
        if !self.midas_recharges.is_empty() {
            fnv.u8(0xc2);
            self.midas_recharges.state_hash(fnv);
        }
        if !self.aeon_procs.is_empty() {
            fnv.u8(0xc3);
            self.aeon_procs.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for ItemWaveEState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            manta_splits: vec![MantaSplit {
                hero: crate::engine::Specimen::high(),
                land_tick: 10,
            }],
            manta_illusions: vec![MantaIllusion {
                owner: crate::engine::Specimen::high(),
                illusion: crate::engine::Specimen::low(),
            }],
            channeling_meteors: vec![ChannelingMeteor {
                caster: crate::engine::Specimen::high(),
                item: ItemId::METEOR_HAMMER,
                at: Vec2::from_ints(100, 200),
                radius: 400,
                impact_hp_pct: 0,
            }],
            pending_meteors: vec![PendingMeteor {
                caster: crate::engine::Specimen::high(),
                team: Team::Radiant,
                item: ItemId::STARFORGE,
                at: Vec2::from_ints(100, 200),
                radius: 400,
                impact_hp_pct: 15,
                land_tick: 45,
                damage_amp_bp: 10_000,
            }],
            midas_recharges: vec![MidasRecharge {
                owner: crate::engine::Specimen::high(),
                ticks_left: 900,
            }],
            aeon_procs: vec![AeonProcCount {
                slot: SlotId(0),
                procs: 2,
            }],
        }
    }
}

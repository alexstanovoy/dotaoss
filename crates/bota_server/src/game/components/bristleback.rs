//! World-level deterministic state for Bristleback's passive rear-damage counter,
//! Aghanim's Scepter directional Quill Spray barrage, and Aghanim's Shard Hairball projectiles.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Fixed, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

pub const MAX_BB_COUNTERS: usize = 32;
pub const MAX_BB_BARRAGES: usize = 16;
pub const MAX_HAIRBALLS: usize = 16;

/// Tracks accumulated rear damage toward the next automatic Bristleback Quill Spray release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BristlebackCounter {
    pub owner: Entity,
    pub rear_damage: i32,
    pub next_quill_tick: u32,
}

state_hash!(BristlebackCounter {
    owner,
    rear_damage,
    next_quill_tick
});

/// Active Aghanim's Scepter Bristleback directional Quill Spray barrage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BristlebackBarrage {
    pub owner: Entity,
    pub level: u8,
    pub sprays_left: u8,
    pub interval: u16,
    pub wait: u16,
    pub half_angle_brads: u16,
}

state_hash!(BristlebackBarrage {
    owner,
    level,
    sprays_left,
    interval,
    wait,
    half_angle_brads
});

/// In-flight Aghanim's Shard Hairball point-targeted projectile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BristlebackHairball {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub target: Vec2,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub goo_stacks: u8,
    pub quill_stacks: u8,
}

state_hash!(BristlebackHairball {
    owner,
    team,
    pos,
    target,
    speed_per_tick,
    radius,
    goo_stacks,
    quill_stacks
});

/// Per-world Bristleback runtime state. Empty by default, contributing zero bytes to `StateHash`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BristlebackState {
    pub counters: Vec<BristlebackCounter>,
    pub barrages: Vec<BristlebackBarrage>,
    pub hairballs: Vec<BristlebackHairball>,
}

impl BristlebackState {
    pub fn is_empty(&self) -> bool {
        self.counters.is_empty() && self.barrages.is_empty() && self.hairballs.is_empty()
    }
}

impl StateHash for BristlebackState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.is_empty() {
            return;
        }
        fnv.u8(0xfd);
        self.counters.state_hash(fnv);
        self.barrages.state_hash(fnv);
        self.hairballs.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for BristlebackState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            counters: vec![BristlebackCounter {
                owner: Entity::low(),
                rear_damage: 150,
                next_quill_tick: 30,
            }],
            barrages: vec![BristlebackBarrage {
                owner: Entity::low(),
                level: 3,
                sprays_left: 5,
                interval: 12,
                wait: 15,
                half_angle_brads: 8_192,
            }],
            hairballs: vec![BristlebackHairball {
                owner: Entity::low(),
                team: Team::Radiant,
                pos: Vec2::ZERO,
                target: Vec2 {
                    x: Fixed::from_int(500),
                    y: Fixed::ZERO,
                },
                speed_per_tick: Fixed::from_int(40),
                radius: 700,
                goo_stacks: 2,
                quill_stacks: 1,
            }],
        }
    }
}

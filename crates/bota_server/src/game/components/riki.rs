//! World-level deterministic state for Riki's Smoke Screen clouds and active
//! Tricks of the Trade channels. Emits zero bytes to `StateHash` when empty.

use bota_proto::{Fixed, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent Smoke Screen clouds across a match (bounded DoS cap).
pub const MAX_SMOKE_CLOUDS: usize = 64;

/// An active Smoke Screen ground cloud (`riki_smoke_screen`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SmokeCloud {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub radius: Fixed,
    pub miss_pct: u8,
    pub armor_reduction: u8,
    pub block_targeting: bool,
    pub ticks_left: u16,
}

state_hash!(SmokeCloud {
    owner,
    team,
    pos,
    radius,
    miss_pct,
    armor_reduction,
    block_targeting,
    ticks_left
});

/// An active Tricks of the Trade channel (`riki_tricks_of_the_trade`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TricksChannel {
    pub caster: Entity,
    pub team: Team,
    pub center: Vec2,
    pub ally: Option<Entity>,
    pub radius: Fixed,
    pub attacks_left: u8,
    pub interval_ticks: u16,
    pub next_attack_tick: u32,
    pub fixed_damage: i32,
    pub base_dmg_pct: i32,
}

state_hash!(TricksChannel {
    caster,
    team,
    center,
    ally,
    radius,
    attacks_left,
    interval_ticks,
    next_attack_tick,
    fixed_damage,
    base_dmg_pct
});

/// Match-scoped Riki runtime state. Emits zero bytes to `StateHash` when empty so
/// matches without Riki preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RikiState {
    pub smoke_clouds: Vec<SmokeCloud>,
    pub tricks: Vec<TricksChannel>,
}

impl StateHash for RikiState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.smoke_clouds.is_empty() {
            fnv.u8(0xd9);
            self.smoke_clouds.state_hash(fnv);
        }
        if !self.tricks.is_empty() {
            fnv.u8(0xda);
            self.tricks.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for RikiState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            smoke_clouds: vec![SmokeCloud {
                owner: crate::engine::Specimen::high(),
                team: Team::Radiant,
                pos: Vec2::ZERO,
                radius: Fixed::from_int(400),
                miss_pct: 70,
                armor_reduction: 5,
                block_targeting: true,
                ticks_left: 180,
            }],
            tricks: vec![TricksChannel {
                caster: crate::engine::Specimen::high(),
                team: Team::Radiant,
                center: Vec2::ZERO,
                ally: None,
                radius: Fixed::from_int(425),
                attacks_left: 4,
                interval_ticks: 15,
                next_attack_tick: 15,
                fixed_damage: 100,
                base_dmg_pct: 15,
            }],
        }
    }
}

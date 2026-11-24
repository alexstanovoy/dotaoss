//! World-level deterministic state for Shadow Shaman's Shackles channels and Urnaconda flights.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Fixed, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent Shackles channels across a match (bounded DoS cap).
pub const MAX_SHACKLES: usize = 16;

/// Maximum concurrent Urnaconda projectiles in flight (bounded DoS cap).
pub const MAX_URNACONDAS: usize = 16;

/// Maximum active Serpent Wards per owner (bounded DoS cap).
pub const MAX_SERPENT_WARDS_PER_OWNER: usize = 24;

/// Active channeled Shackles tether between `caster` and `victim`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShacklesLink {
    pub caster: Entity,
    pub victim: Entity,
    pub level: u8,
    pub tick_interval: u16,
    pub next_tick_in: u16,
    pub tick_damage: i32,
    pub heal_pct: u16,
    pub scepter_shock_interval: u16,
    pub next_shock_in: u16,
    pub scepter_shock_radius: i32,
    pub scepter_shock_pct: u16,
    pub damage_amp_bp: i32,
}

state_hash!(ShacklesLink {
    caster,
    victim,
    level,
    tick_interval,
    next_tick_in,
    tick_damage,
    heal_pct,
    scepter_shock_interval,
    next_shock_in,
    scepter_shock_radius,
    scepter_shock_pct,
    damage_amp_bp
});

/// In-flight Aghanim's Shard Urnaconda projectile travelling toward `target_pos`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UrnacondaFlight {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub target_pos: Vec2,
    pub speed_per_tick: Fixed,
    pub impact_radius: i32,
    pub impact_damage: i32,
    pub ward_duration: u32,
    pub damage_amp_bp: i32,
    pub ward_level: u8,
}

state_hash!(UrnacondaFlight {
    owner,
    team,
    pos,
    target_pos,
    speed_per_tick,
    impact_radius,
    impact_damage,
    ward_duration,
    damage_amp_bp,
    ward_level
});

/// Match-scoped Shadow Shaman runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShadowShamanState {
    pub shackles: Vec<ShacklesLink>,
    pub urnacondas: Vec<UrnacondaFlight>,
}

impl StateHash for ShadowShamanState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.shackles.is_empty() && self.urnacondas.is_empty() {
            return;
        }
        fnv.u8(0xc4);
        self.shackles.state_hash(fnv);
        self.urnacondas.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for ShadowShamanState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            shackles: vec![ShacklesLink {
                caster: Entity::low(),
                victim: Entity::high(),
                level: 3,
                tick_interval: 3,
                next_tick_in: 3,
                tick_damage: 10,
                heal_pct: 100,
                scepter_shock_interval: 27,
                next_shock_in: 27,
                scepter_shock_radius: 600,
                scepter_shock_pct: 100,
                damage_amp_bp: 10_000,
            }],
            urnacondas: vec![UrnacondaFlight {
                owner: Entity::low(),
                team: Team::Radiant,
                pos: Vec2::ZERO,
                target_pos: Vec2 {
                    x: Fixed::from_int(300),
                    y: Fixed::ZERO,
                },
                speed_per_tick: Fixed::from_int(33),
                impact_radius: 225,
                impact_damage: 275,
                ward_duration: 450,
                damage_amp_bp: 10_000,
                ward_level: 1,
            }],
        }
    }
}

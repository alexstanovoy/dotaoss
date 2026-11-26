//! World-level deterministic state for Jakiro's delayed Dual Breath fire waves,
//! active Ice Paths, Macropyre zones, and Double Trouble second-attack shots.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{DamageKind, Fixed, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent pending Dual Breath fire waves (bounded DoS cap).
pub const MAX_DUAL_BREATH_FIRES: usize = 16;

/// Maximum concurrent active Ice Path walls (bounded DoS cap).
pub const MAX_ICE_PATHS: usize = 16;

/// Maximum units recorded as hit per Ice Path (bounded DoS cap).
pub const MAX_ICE_PATH_HITS: usize = 64;

/// Maximum concurrent active Macropyre zones (bounded DoS cap).
pub const MAX_MACROPYRES: usize = 16;

/// Maximum concurrent pending Double Trouble second attacks (bounded DoS cap).
pub const MAX_DOUBLE_TROUBLE_SHOTS: usize = 32;

/// Delayed Dual Breath fire wave queued to launch after `fire_delay`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingDualBreathFire {
    pub owner: Entity,
    pub team: Team,
    pub origin: Vec2,
    pub dir: Vec2,
    pub total_distance: Fixed,
    pub speed_per_tick: Fixed,
    pub start_radius: i32,
    pub end_radius: i32,
    pub ticks_left: u16,
    pub burn_dps: i32,
    pub duration_ticks: u32,
}

state_hash!(PendingDualBreathFire {
    owner,
    team,
    origin,
    dir,
    total_distance,
    speed_per_tick,
    start_radius,
    end_radius,
    ticks_left,
    burn_dps,
    duration_ticks
});

/// An Ice Path linear wall (delays for `delay_ticks`, then persists for `remaining_ticks`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IcePathZone {
    pub owner: Entity,
    pub team: Team,
    pub start: Vec2,
    pub end: Vec2,
    pub radius: i32,
    pub delay_ticks: u16,
    pub remaining_ticks: u16,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub hit: Vec<Entity>,
}

state_hash!(IcePathZone {
    owner,
    team,
    start,
    end,
    radius,
    delay_ticks,
    remaining_ticks,
    damage,
    damage_amp_bp,
    stun_ticks,
    hit
});

/// Active Macropyre linear ground zone (with optional Scepter Pure/BKB-piercing & ice edges).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MacropyreZone {
    pub owner: Entity,
    pub team: Team,
    pub start: Vec2,
    pub end: Vec2,
    pub half_width: i32,
    pub remaining_ticks: u16,
    pub burn_interval: u16,
    pub linger_ticks: u32,
    pub tick_damage: i32,
    pub damage_kind: DamageKind,
    pub pierces_bkb: bool,
    pub ice_edge_radius: i32,
    pub ice_edge_offset: i32,
    pub ice_edge_linger_ticks: u32,
    pub ice_edge_slow_pct: i16,
}

state_hash!(MacropyreZone {
    owner,
    team,
    start,
    end,
    half_width,
    remaining_ticks,
    burn_interval,
    linger_ticks,
    tick_damage,
    damage_kind,
    pierces_bkb,
    ice_edge_radius,
    ice_edge_offset,
    ice_edge_linger_ticks,
    ice_edge_slow_pct
});

/// Delayed second attack projectile from Jakiro's Double Trouble innate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingDoubleTrouble {
    pub attacker: Entity,
    pub target: Entity,
    pub ticks_left: u16,
    pub damage_scale_bp: u16,
}

state_hash!(PendingDoubleTrouble {
    attacker,
    target,
    ticks_left,
    damage_scale_bp
});

/// Match-scoped Jakiro runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JakiroState {
    pub dual_breath_fires: Vec<PendingDualBreathFire>,
    pub ice_paths: Vec<IcePathZone>,
    pub macropyres: Vec<MacropyreZone>,
    pub double_troubles: Vec<PendingDoubleTrouble>,
}

impl StateHash for JakiroState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.dual_breath_fires.is_empty()
            && self.ice_paths.is_empty()
            && self.macropyres.is_empty()
            && self.double_troubles.is_empty()
        {
            return;
        }
        fnv.u8(0xf1);
        self.dual_breath_fires.state_hash(fnv);
        self.ice_paths.state_hash(fnv);
        self.macropyres.state_hash(fnv);
        self.double_troubles.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for JakiroState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            dual_breath_fires: vec![PendingDualBreathFire {
                owner: Entity::low(),
                team: Team::Radiant,
                origin: Vec2::ZERO,
                dir: Vec2 {
                    x: Fixed::ONE,
                    y: Fixed::ZERO,
                },
                total_distance: Fixed::from_int(850),
                speed_per_tick: Fixed::from_int(35),
                start_radius: 150,
                end_radius: 275,
                ticks_left: 6,
                burn_dps: 80,
                duration_ticks: 150,
            }],
            ice_paths: vec![IcePathZone {
                owner: Entity::low(),
                team: Team::Radiant,
                start: Vec2::ZERO,
                end: Vec2 {
                    x: Fixed::from_int(1100),
                    y: Fixed::ZERO,
                },
                radius: 150,
                delay_ticks: 6,
                remaining_ticks: 135,
                damage: 50,
                damage_amp_bp: 10_000,
                stun_ticks: 60,
                hit: vec![Entity::high()],
            }],
            macropyres: vec![MacropyreZone {
                owner: Entity::low(),
                team: Team::Radiant,
                start: Vec2::ZERO,
                end: Vec2 {
                    x: Fixed::from_int(1400),
                    y: Fixed::ZERO,
                },
                half_width: 250,
                remaining_ticks: 300,
                burn_interval: 15,
                linger_ticks: 30,
                tick_damage: 90,
                damage_kind: DamageKind::Pure,
                pierces_bkb: true,
                ice_edge_radius: 50,
                ice_edge_offset: 20,
                ice_edge_linger_ticks: 12,
                ice_edge_slow_pct: -60,
            }],
            double_troubles: vec![PendingDoubleTrouble {
                attacker: Entity::low(),
                target: Entity::high(),
                ticks_left: 6,
                damage_scale_bp: 5000,
            }],
        }
    }
}

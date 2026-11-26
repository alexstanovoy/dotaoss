//! World-level deterministic state for Bounty Hunter's Shuriken Toss bounces and Shadow Walk fade.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Fixed, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent Shuriken Toss projectiles in flight.
pub const MAX_SHURIKENS: usize = 32;

/// Maximum Track bounces per Shuriken Toss cast.
pub const MAX_SHURIKEN_BOUNCES: u8 = 16;

/// Maximum concurrent Shadow Walk fade/active states across a match.
pub const MAX_WIND_WALKS: usize = 32;

/// In-flight Shuriken Toss projectile (primary or Track bounce).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShurikenFlight {
    pub owner: Entity,
    pub team: Team,
    pub target: Entity,
    pub pos: Vec2,
    pub last_pos: Vec2,
    pub speed_per_tick: Fixed,
    pub level: u8,
    pub damage: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
    pub bounce_aoe: i32,
    pub scepter_jinada: bool,
    pub damage_amp_bp: i32,
    pub blockable: bool,
    pub reflected: bool,
    pub bounces_left: u8,
    pub hit: Vec<Entity>,
}

state_hash!(ShurikenFlight {
    owner,
    team,
    target,
    pos,
    last_pos,
    speed_per_tick,
    level,
    damage,
    slow_pct,
    slow_ticks,
    bounce_aoe,
    scepter_jinada,
    damage_amp_bp,
    blockable,
    reflected,
    bounces_left,
    hit
});

/// Active Shadow Walk / Friendly Shadow fade and invisibility-break stun state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindWalkState {
    pub unit: Entity,
    pub caster: Entity,
    pub fade_left: u16,
    pub faded: bool,
    pub move_speed_pct: i16,
    pub damage_reduction_pct: i16,
    pub stun_ticks: u32,
}

state_hash!(WindWalkState {
    unit,
    caster,
    fade_left,
    faded,
    move_speed_pct,
    damage_reduction_pct,
    stun_ticks
});

/// Match-scoped Bounty Hunter runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BountyHunterState {
    pub shurikens: Vec<ShurikenFlight>,
    pub wind_walks: Vec<WindWalkState>,
}

impl StateHash for BountyHunterState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.shurikens.is_empty() && self.wind_walks.is_empty() {
            return;
        }
        fnv.u8(0xa3);
        self.shurikens.state_hash(fnv);
        self.wind_walks.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for BountyHunterState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            shurikens: vec![ShurikenFlight {
                owner: Entity::low(),
                team: Team::Radiant,
                target: Entity::high(),
                pos: Vec2::ZERO,
                last_pos: Vec2 {
                    x: Fixed::from_int(300),
                    y: Fixed::ZERO,
                },
                speed_per_tick: Fixed::from_int(33),
                level: 3,
                damage: 310,
                slow_pct: 100,
                slow_ticks: 11,
                bounce_aoe: 1200,
                scepter_jinada: true,
                damage_amp_bp: 10_000,
                blockable: true,
                reflected: false,
                bounces_left: 16,
                hit: vec![Entity::high()],
            }],
            wind_walks: vec![WindWalkState {
                unit: Entity::low(),
                caster: Entity::low(),
                fade_left: 15,
                faded: false,
                move_speed_pct: 18,
                damage_reduction_pct: 20,
                stun_ticks: 45,
            }],
        }
    }
}

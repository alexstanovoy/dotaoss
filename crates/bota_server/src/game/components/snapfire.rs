//! World-level deterministic state for Snapfire's Firesnap Cookie hops, Lil' Shredder attack
//! counters, Gobble Up / Spit Out passengers, and Mortimer Kisses barrage globs. Contributes
//! zero bytes to `World`'s state hash when empty.

use bota_proto::{Fixed, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Bounded cap on concurrent Firesnap Cookie hops.
pub const MAX_COOKIE_HOPS: usize = 16;

/// Bounded cap on concurrent Lil' Shredder buff trackers.
pub const MAX_SHREDDERS: usize = 10;

/// Bounded cap on concurrent Gobble Up bellies.
pub const MAX_GOBBLES: usize = 10;

/// Bounded cap on concurrent Mortimer Kisses / Spit Out globs in flight.
pub const MAX_MAGMA_GLOBS: usize = 64;

/// Bounded cap on concurrent Mortimer Kisses channels.
pub const MAX_KISSES_CHANNELS: usize = 10;

/// Active Firesnap Cookie hop for an allied hero or creep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CookieHop {
    pub caster: Entity,
    pub jumper: Entity,
    pub team: Team,
    pub start_pos: Vec2,
    pub end_pos: Vec2,
    pub total_ticks: u16,
    pub elapsed_ticks: u16,
    pub impact_radius: i32,
    pub impact_damage: i32,
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub shard_glob: bool,
}

state_hash!(CookieHop {
    caster,
    jumper,
    team,
    start_pos,
    end_pos,
    total_ticks,
    elapsed_ticks,
    impact_radius,
    impact_damage,
    damage_amp_bp,
    stun_ticks,
    shard_glob
});

/// Active Lil' Shredder rapid-fire attack counter on a unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LilShredderState {
    pub owner: Entity,
    pub attacks_left: u8,
    pub base_damage: i32,
    pub damage_pct: i32,
    pub armor_tenths: i16,
    pub armor_ticks: u32,
    pub extra_targets: u8,
}

state_hash!(LilShredderState {
    owner,
    attacks_left,
    base_damage,
    damage_pct,
    armor_tenths,
    armor_ticks,
    extra_targets
});

/// Active Gobble Up belly holding a swallowed allied hero or creep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GobbleBelly {
    pub owner: Entity,
    pub passenger: Entity,
    pub remaining_ticks: u32,
}

state_hash!(GobbleBelly {
    owner,
    passenger,
    remaining_ticks
});

/// In-flight magma glob from Mortimer Kisses or Spit Out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MagmaGlob {
    pub owner: Entity,
    pub team: Team,
    pub target_pos: Vec2,
    pub ticks_left: u16,
    pub impact_radius: i32,
    pub impact_damage: i32,
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub burn_dps: i32,
    pub burn_interval: u16,
    pub burn_ground_ticks: u32,
    pub burn_linger_ticks: u32,
    pub move_slow_pct: i16,
    pub passenger: Option<Entity>,
    pub from_spit: bool,
}

state_hash!(MagmaGlob {
    owner,
    team,
    target_pos,
    ticks_left,
    impact_radius,
    impact_damage,
    damage_amp_bp,
    stun_ticks,
    burn_dps,
    burn_interval,
    burn_ground_ticks,
    burn_linger_ticks,
    move_slow_pct,
    passenger,
    from_spit
});

/// Active Mortimer Kisses channeled barrage state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MortimerChannel {
    pub caster: Entity,
    pub team: Team,
    pub target_pos: Vec2,
    pub level: u8,
    pub globs_left: u8,
    pub interval_ticks: u16,
    pub next_glob_in: u16,
    pub min_range: Fixed,
    pub max_range: Fixed,
    pub damage_amp_bp: i32,
}

state_hash!(MortimerChannel {
    caster,
    team,
    target_pos,
    level,
    globs_left,
    interval_ticks,
    next_glob_in,
    min_range,
    max_range,
    damage_amp_bp
});

/// Match-scoped Snapfire runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnapfireState {
    pub hops: Vec<CookieHop>,
    pub shredders: Vec<LilShredderState>,
    pub gobbles: Vec<GobbleBelly>,
    pub globs: Vec<MagmaGlob>,
    pub channels: Vec<MortimerChannel>,
}

impl StateHash for SnapfireState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.hops.is_empty()
            && self.shredders.is_empty()
            && self.gobbles.is_empty()
            && self.globs.is_empty()
            && self.channels.is_empty()
        {
            return;
        }
        fnv.u8(0xf3);
        self.hops.state_hash(fnv);
        self.shredders.state_hash(fnv);
        self.gobbles.state_hash(fnv);
        self.globs.state_hash(fnv);
        self.channels.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for SnapfireState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            hops: vec![CookieHop {
                caster: Entity::low(),
                jumper: Entity::low(),
                team: Team::Radiant,
                start_pos: Vec2::ZERO,
                end_pos: Vec2::from_ints(425, 0),
                total_ticks: 15,
                elapsed_ticks: 3,
                impact_radius: 300,
                impact_damage: 270,
                damage_amp_bp: 10_000,
                stun_ticks: 66,
                shard_glob: true,
            }],
            shredders: vec![LilShredderState {
                owner: Entity::low(),
                attacks_left: 5,
                base_damage: 65,
                damage_pct: 35,
                armor_tenths: -5,
                armor_ticks: 150,
                extra_targets: 0,
            }],
            gobbles: vec![GobbleBelly {
                owner: Entity::low(),
                passenger: Entity::high(),
                remaining_ticks: 90,
            }],
            globs: vec![MagmaGlob {
                owner: Entity::low(),
                team: Team::Radiant,
                target_pos: Vec2::from_ints(1200, 0),
                ticks_left: 30,
                impact_radius: 275,
                impact_damage: 320,
                damage_amp_bp: 10_000,
                stun_ticks: 0,
                burn_dps: 100,
                burn_interval: 15,
                burn_ground_ticks: 105,
                burn_linger_ticks: 30,
                move_slow_pct: 25,
                passenger: None,
                from_spit: false,
            }],
            channels: vec![MortimerChannel {
                caster: Entity::low(),
                team: Team::Radiant,
                target_pos: Vec2::from_ints(1200, 0),
                level: 2,
                globs_left: 7,
                interval_ticks: 18,
                next_glob_in: 18,
                min_range: Fixed::from_int(600),
                max_range: Fixed::from_int(3000),
                damage_amp_bp: 10_000,
            }],
        }
    }
}

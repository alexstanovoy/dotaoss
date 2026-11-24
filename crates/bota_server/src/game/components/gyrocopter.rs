//! World-level deterministic state for Gyrocopter's active Homing Missiles,
//! Call Down strikes, Afterburner stacks, missile vision grants, and Side Gunner clocks.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent Homing Missiles across a match (bounded DoS cap).
pub const MAX_HOMING_MISSILES: usize = 64;
/// Maximum pending Call Down strikes across a match (bounded DoS cap).
pub const MAX_CALL_DOWNS: usize = 64;
/// Maximum active Homing Missile impact vision grants across a match (bounded DoS cap).
pub const MAX_MISSILE_VISIONS: usize = 64;

/// An active Homing Missile unit tracking a target enemy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomingMissile {
    /// The destroyable ward entity representing this missile on the map.
    pub entity: Entity,
    pub owner: Entity,
    pub team: Team,
    pub target: Entity,
    pub damage: i32,
    pub stun_ticks: u16,
    pub damage_amp_bp: i32,
    /// Remaining arming ticks before the missile begins flying (`75` = 2.5s).
    pub pre_flight_ticks: u16,
    /// Current flight speed in milli-units/s (starts at `500_000`, accelerates by `500`/tick).
    pub speed_milli: i32,
    /// Whether Gyrocopter held Aghanim's Shard when launching this missile.
    pub shard: bool,
    /// Remaining ticks before Shard Rocket Barrage begins (`30` = 1.0s).
    pub shard_delay_ticks: u16,
    /// Widened Shard Rocket Barrage search radius in world units.
    pub shard_radius: i32,
    /// Tick when the missile was launched (used for 0.1s Shard rocket cadence).
    pub since: u32,
}

state_hash!(HomingMissile {
    entity,
    owner,
    team,
    target,
    damage,
    stun_ticks,
    damage_amp_bp,
    pre_flight_ticks,
    speed_milli,
    shard,
    shard_delay_ticks,
    shard_radius,
    since
});

impl HomingMissile {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        entity: Entity,
        owner: Entity,
        team: Team,
        target: Entity,
        damage: i32,
        stun_ticks: u16,
        damage_amp_bp: i32,
        shard: bool,
        shard_radius: i32,
        since: u32,
    ) -> Self {
        Self {
            entity,
            owner,
            team,
            target,
            damage,
            stun_ticks,
            damage_amp_bp,
            pre_flight_ticks: bota_core::rules::HOMING_MISSILE_PRE_FLIGHT_TICKS,
            speed_milli: bota_core::rules::HOMING_MISSILE_SPEED * 1000,
            shard,
            shard_delay_ticks: bota_core::rules::HOMING_MISSILE_SHARD_DELAY_TICKS,
            shard_radius,
            since,
        }
    }
}

/// One pending Call Down aerial missile strike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallDownStrike {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub radius: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub wait_ticks: u16,
}

state_hash!(CallDownStrike {
    owner,
    team,
    pos,
    radius,
    damage,
    damage_amp_bp,
    wait_ticks
});

/// One independent Afterburner bonus movement speed stack (stored in half-MS units).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AfterburnerStack {
    pub owner: Entity,
    pub half_ms: u16,
    pub ticks_left: u16,
}

state_hash!(AfterburnerStack {
    owner,
    half_ms,
    ticks_left
});

/// Temporary vision left at a Homing Missile impact site (`4.0s` = 120 ticks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissileVision {
    pub team: Team,
    pub pos: Vec2,
    pub ticks_left: u16,
}

state_hash!(MissileVision {
    team,
    pos,
    ticks_left
});

/// Per-hero Side Gunner (Aghanim's Scepter) periodic attack timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SideGunnerClock {
    pub owner: Entity,
    pub cooldown_ticks: u16,
}

state_hash!(SideGunnerClock {
    owner,
    cooldown_ticks
});

/// Match-scoped Gyrocopter runtime state. Emits zero bytes to `StateHash` when empty so
/// matches without Gyrocopter preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GyrocopterState {
    pub missiles: Vec<HomingMissile>,
    pub call_downs: Vec<CallDownStrike>,
    pub afterburner: Vec<AfterburnerStack>,
    pub vision: Vec<MissileVision>,
    pub side_gunners: Vec<SideGunnerClock>,
    /// Intra-tick `(owner, target)` Shard Homing Missile rocket hits excluded from Afterburner.
    pub shard_rocket_skips: Vec<(Entity, Entity)>,
}

impl GyrocopterState {
    #[allow(clippy::too_many_arguments)]
    pub fn push_call_down(
        &mut self,
        owner: Entity,
        team: Team,
        from: Vec2,
        center: Vec2,
        radius: i32,
        damage: i32,
        damage_amp_bp: i32,
    ) {
        use bota_core::rules as r;
        for i in 0..r::CALL_DOWN_TOTAL_STRIKES {
            let pos =
                bota_core::call_down_strike_pos(from, center, i, r::CALL_DOWN_STRIKE_SEPARATION);
            let wait_ticks =
                r::CALL_DOWN_FIRST_DELAY_TICKS + u16::from(i) * r::CALL_DOWN_STRIKE_DELAY_TICKS;
            if self.call_downs.len() >= MAX_CALL_DOWNS {
                self.call_downs.remove(0);
            }
            self.call_downs.push(CallDownStrike {
                owner,
                team,
                pos,
                radius,
                damage,
                damage_amp_bp,
                wait_ticks,
            });
        }
    }

    pub fn push_afterburner(
        &mut self,
        owner: Entity,
        half_ms: u16,
        ticks_left: u16,
        cap: usize,
    ) -> bool {
        if self.afterburner.iter().filter(|s| s.owner == owner).count() >= cap {
            return false;
        }
        self.afterburner.push(AfterburnerStack {
            owner,
            half_ms,
            ticks_left,
        });
        true
    }

    pub fn afterburner_totals(&self, owner: Entity) -> (u16, u16) {
        self.afterburner
            .iter()
            .filter(|s| s.owner == owner)
            .fold((0u16, 0u16), |(ms, t), s| {
                (ms.saturating_add(s.half_ms), t.max(s.ticks_left))
            })
    }

    pub fn tick_afterburner(&mut self) -> Vec<Entity> {
        let mut owners = Vec::new();
        self.afterburner.retain_mut(|s| {
            if !owners.contains(&s.owner) {
                owners.push(s.owner);
            }
            s.ticks_left = s.ticks_left.saturating_sub(1);
            s.ticks_left > 0
        });
        owners
    }

    pub fn tick_vision(&mut self) {
        self.vision.retain_mut(|v| {
            v.ticks_left = v.ticks_left.saturating_sub(1);
            v.ticks_left > 0
        });
    }

    pub fn side_gunner_ready(&mut self, owner: Entity) -> Option<usize> {
        let idx = match self.side_gunners.iter().position(|c| c.owner == owner) {
            Some(i) => i,
            None => {
                self.side_gunners.push(SideGunnerClock {
                    owner,
                    cooldown_ticks: 0,
                });
                self.side_gunners.len() - 1
            }
        };
        if self.side_gunners[idx].cooldown_ticks > 0 {
            self.side_gunners[idx].cooldown_ticks -= 1;
            None
        } else {
            Some(idx)
        }
    }
}

impl StateHash for GyrocopterState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.missiles.is_empty() {
            fnv.u8(0xde);
            self.missiles.state_hash(fnv);
        }
        if !self.call_downs.is_empty() {
            fnv.u8(0xdf);
            self.call_downs.state_hash(fnv);
        }
        if !self.afterburner.is_empty() {
            fnv.u8(0xe0);
            self.afterburner.state_hash(fnv);
        }
        if !self.vision.is_empty() {
            fnv.u8(0xe1);
            self.vision.state_hash(fnv);
        }
        if !self.side_gunners.is_empty() {
            fnv.u8(0xe2);
            self.side_gunners.state_hash(fnv);
        }
        if !self.shard_rocket_skips.is_empty() {
            fnv.u8(0xe3);
            self.shard_rocket_skips.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for GyrocopterState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            missiles: vec![HomingMissile {
                entity: crate::engine::Specimen::high(),
                owner: crate::engine::Specimen::high(),
                team: Team::Radiant,
                target: crate::engine::Specimen::low(),
                damage: 360,
                stun_ticks: 75,
                damage_amp_bp: 10_000,
                pre_flight_ticks: 75,
                speed_milli: 500_000,
                shard: true,
                shard_delay_ticks: 30,
                shard_radius: 700,
                since: 10,
            }],
            call_downs: vec![CallDownStrike {
                owner: crate::engine::Specimen::high(),
                team: Team::Radiant,
                pos: Vec2::ZERO,
                radius: 425,
                damage: 500,
                damage_amp_bp: 10_000,
                wait_ticks: 60,
            }],
            afterburner: vec![AfterburnerStack {
                owner: crate::engine::Specimen::high(),
                half_ms: 2,
                ticks_left: 150,
            }],
            vision: vec![MissileVision {
                team: Team::Radiant,
                pos: Vec2::ZERO,
                ticks_left: 120,
            }],
            side_gunners: vec![SideGunnerClock {
                owner: crate::engine::Specimen::high(),
                cooldown_ticks: 39,
            }],
            shard_rocket_skips: vec![(
                crate::engine::Specimen::high(),
                crate::engine::Specimen::low(),
            )],
        }
    }
}

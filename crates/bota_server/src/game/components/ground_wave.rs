use bota_proto::Vec2;

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum units one ground wave can record as struck (bounded safety cap).
pub const MAX_WAVE_STRUCK: usize = 128;

/// Collision geometry for a [`GroundWave`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaveShape {
    /// Constant half-width line along `(dir_x_milli, dir_y_milli)` from `0..=traveled`.
    Line { half_width: i32 },
    /// Line with angular spread: `half_width + fwd * tan_milli / 1000`.
    AngularCone { half_width: i32, tan_milli: i32 },
    /// Swept circle interpolating `start_radius -> end_radius` over `0..=max_distance`.
    ExpandingCone { start_radius: i32, end_radius: i32 },
    /// Expanding radial ring centered at `origin` with current radius `traveled`.
    ExpandingRing,
}

/// Ability-specific payload carried by a [`GroundWave`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WavePayload {
    EarthSpike {
        damage: i32,
        damage_amp_bp: i32,
        stun_ticks: u32,
    },
    SonicWave {
        total_damage: i32,
        damage_amp_bp: i32,
        knockback_distance: i32,
        knockback_ticks: u16,
        tick_rate_ticks: u16,
    },
    SluggerBody {
        damage: i32,
        damage_amp_bp: i32,
        vision: i32,
    },
    GushWave {
        gush: crate::game::GushPayload,
        vision_radius: i32,
    },
    Ravage {
        damage: i32,
        damage_amp_bp: i32,
        stun_ticks: u32,
    },
    CryptSwarm {
        damage: i32,
        damage_amp_bp: i32,
        slow_pct: u8,
        slow_ticks: u16,
    },
}

/// A directional ground wave or expanding cone travelling along the map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroundWave {
    pub owner: Entity,
    pub origin: Vec2,
    pub dir_x_milli: i32,
    pub dir_y_milli: i32,
    pub traveled: i32,
    pub max_distance: i32,
    pub speed: i32,
    pub shape: WaveShape,
    pub pierces_immunity: bool,
    pub struck: Vec<Entity>,
    pub payload: WavePayload,
}

impl GroundWave {
    /// Creates a fresh [`GroundWave`] with `traveled = 0` and empty `struck`.
    pub fn new(
        owner: Entity,
        origin: Vec2,
        dir_milli: (i32, i32),
        max_distance: i32,
        speed: i32,
        shape: WaveShape,
        payload: WavePayload,
    ) -> Self {
        Self {
            owner,
            origin,
            dir_x_milli: dir_milli.0,
            dir_y_milli: dir_milli.1,
            traveled: 0,
            max_distance,
            speed,
            shape,
            pierces_immunity: false,
            struck: Vec::new(),
            payload,
        }
    }
}

state_hash!(GroundWave {
    owner,
    origin,
    dir_x_milli,
    dir_y_milli,
    traveled,
    max_distance,
    speed,
    shape,
    pierces_immunity,
    struck,
    payload
});

impl StateHash for WaveShape {
    fn state_hash(&self, fnv: &mut Fnv) {
        match *self {
            Self::Line { half_width } => {
                fnv.u8(0);
                half_width.state_hash(fnv);
            }
            Self::AngularCone {
                half_width,
                tan_milli,
            } => {
                fnv.u8(1);
                half_width.state_hash(fnv);
                tan_milli.state_hash(fnv);
            }
            Self::ExpandingCone {
                start_radius,
                end_radius,
            } => {
                fnv.u8(2);
                start_radius.state_hash(fnv);
                end_radius.state_hash(fnv);
            }
            Self::ExpandingRing => {
                fnv.u8(3);
            }
        }
    }
}

impl StateHash for WavePayload {
    fn state_hash(&self, fnv: &mut Fnv) {
        match *self {
            Self::EarthSpike {
                damage,
                damage_amp_bp,
                stun_ticks,
            } => {
                fnv.u8(0);
                damage.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
                stun_ticks.state_hash(fnv);
            }
            Self::SonicWave {
                total_damage,
                damage_amp_bp,
                knockback_distance,
                knockback_ticks,
                tick_rate_ticks,
            } => {
                fnv.u8(1);
                total_damage.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
                knockback_distance.state_hash(fnv);
                knockback_ticks.state_hash(fnv);
                tick_rate_ticks.state_hash(fnv);
            }
            Self::SluggerBody {
                damage,
                damage_amp_bp,
                vision,
            } => {
                fnv.u8(2);
                damage.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
                vision.state_hash(fnv);
            }
            Self::GushWave {
                gush,
                vision_radius,
            } => {
                fnv.u8(4);
                gush.state_hash(fnv);
                vision_radius.state_hash(fnv);
            }
            Self::Ravage {
                damage,
                damage_amp_bp,
                stun_ticks,
            } => {
                fnv.u8(3);
                damage.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
                stun_ticks.state_hash(fnv);
            }
            Self::CryptSwarm {
                damage,
                damage_amp_bp,
                slow_pct,
                slow_ticks,
            } => {
                fnv.u8(5);
                damage.state_hash(fnv);
                damage_amp_bp.state_hash(fnv);
                slow_pct.state_hash(fnv);
                slow_ticks.state_hash(fnv);
            }
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for WaveShape {
    fn low() -> Self {
        Self::Line { half_width: 0 }
    }

    fn high() -> Self {
        Self::ExpandingCone {
            start_radius: 1,
            end_radius: 2,
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for WavePayload {
    fn low() -> Self {
        Self::EarthSpike {
            damage: 0,
            damage_amp_bp: 0,
            stun_ticks: 0,
        }
    }

    fn high() -> Self {
        Self::SonicWave {
            total_damage: 1,
            damage_amp_bp: 1,
            knockback_distance: 1,
            knockback_ticks: 1,
            tick_rate_ticks: 1,
        }
    }
}

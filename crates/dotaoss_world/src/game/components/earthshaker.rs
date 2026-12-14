use dotaoss_proto::{Team, Vec2};

use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::Entity;

/// Bounded safety cap on simultaneous active Fissure walls in the world.
pub const MAX_ACTIVE_FISSURES: usize = 32;

/// An active Earthshaker Fissure wall blocking unit movement/pathing until `expires_at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Fissure {
    pub caster: Entity,
    pub team: Team,
    pub start: Vec2,
    pub end: Vec2,
    pub wall_radius: i32,
    pub expires_at: u32,
    pub shard: bool,
}

impl Fissure {
    /// Builds a `TrackingProjectile` for an Echo Slam echo wave.
    pub fn echo_projectile(
        owner: Entity,
        target: Entity,
        last_pos: Vec2,
        damage: i32,
        damage_amp_bp: i32,
    ) -> crate::game::TrackingProjectile {
        crate::game::TrackingProjectile {
            owner,
            target,
            last_pos,
            speed: dotaoss_core::rules::ECHO_SLAM_PROJECTILE_SPEED,
            disjointable: false,
            payload: crate::game::TrackingPayload::EchoSlam {
                damage,
                damage_amp_bp,
            },
        }
    }

    /// Builds a `GroundWave` for a Slugger slain-body linear projectile.
    #[allow(clippy::too_many_arguments)]
    pub fn slugger_wave(
        owner: Entity,
        origin: Vec2,
        (dx, dy): (i32, i32),
        damage: i32,
        damage_amp_bp: i32,
        (half_width, vision): (i32, i32),
        struck: Vec<Entity>,
    ) -> crate::game::GroundWave {
        let mut wave = crate::game::GroundWave::new(
            owner,
            origin,
            (dx, dy),
            dotaoss_core::rules::SLUGGER_DISTANCE,
            dotaoss_core::rules::SLUGGER_SPEED,
            crate::game::WaveShape::Line { half_width },
            crate::game::WavePayload::SluggerBody {
                damage,
                damage_amp_bp,
            },
        );
        wave.struck = struck;
        wave.vision_radius = vision;
        wave
    }
}

/// Active Earthshaker Fissure walls. Emits zero bytes to `StateHash` when empty so
/// matches without Fissure preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct Fissures(pub Vec<Fissure>);

impl Fissures {
    pub fn is_idle(&self) -> bool {
        let Self(entries) = self;
        entries.is_empty()
    }
}

impl std::ops::Deref for Fissures {
    type Target = Vec<Fissure>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Fissures {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl StateHash for Fissures {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.0.is_empty() {
            fnv.u8(0xcf);
            self.0.state_hash(fnv);
        }
    }
}

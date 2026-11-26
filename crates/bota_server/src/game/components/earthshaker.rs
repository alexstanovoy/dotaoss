use bota_proto::{Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Bounded safety cap on simultaneous active Fissure walls in the world.
pub const MAX_ACTIVE_FISSURES: usize = 32;

/// An active Earthshaker Fissure wall blocking unit movement/pathing until `expires_at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
            speed: bota_core::rules::ECHO_SLAM_PROJECTILE_SPEED,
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
        aoe_bonus: i32,
        struck: Vec<Entity>,
    ) -> crate::game::GroundWave {
        crate::game::GroundWave {
            owner,
            origin,
            dir_x_milli: dx,
            dir_y_milli: dy,
            traveled: 0,
            max_distance: bota_core::rules::SLUGGER_DISTANCE,
            speed: bota_core::rules::SLUGGER_SPEED,
            shape: crate::game::WaveShape::Line {
                half_width: bota_core::widened(bota_core::rules::SLUGGER_WIDTH, aoe_bonus),
            },
            pierces_immunity: false,
            struck,
            payload: crate::game::WavePayload::SluggerBody {
                damage,
                damage_amp_bp,
                vision: bota_core::widened(bota_core::rules::SLUGGER_VISION, aoe_bonus),
            },
        }
    }

    /// Builds the `Push` arc for an Aghanim's Scepter Enchant Totem leap.
    pub fn totem_leap(
        caster: Entity,
        team: Team,
        from: Vec2,
        aim: Vec2,
        tick: u32,
        level: u8,
    ) -> crate::game::Push {
        crate::game::Push {
            source: caster,
            inflictor: bota_proto::Inflictor::Ability(bota_proto::AbilityId::ENCHANT_TOTEM),
            team,
            aim,
            speed: bota_proto::Fixed::ZERO,
            clear: from,
            effect: Some(bota_proto::EffectId::ENCHANT_TOTEM_LEAP),
            stuns: true,
            phase: crate::game::PushPhase::Arc {
                from,
                started: tick,
                duration: bota_core::rules::ENCHANT_TOTEM_SCEPTER_LEAP_TICKS,
                height: bota_core::rules::ENCHANT_TOTEM_SCEPTER_HEIGHT,
                tree_radius: 0,
                landing: Some(crate::game::Landing {
                    damage: 0,
                    health_growth: None,
                    level,
                    kind: bota_proto::DamageKind::Magical,
                    stun: 0,
                    damage_amp_bp: bota_core::rules::NOMINAL_BP,
                    leap: Some(crate::game::Leaping {
                        ability: bota_proto::AbilityId::ENCHANT_TOTEM,
                        level,
                        leaps_left: 0,
                    }),
                }),
            },
        }
    }

    /// Returns `(preferred_side, opposite_side)` push targets for a unit overlapping this Fissure,
    /// or `None` if already clear.
    pub fn push_candidates(
        &self,
        u_pos: Vec2,
        (dx, dy): (i32, i32),
        unit_radius: i32,
    ) -> Option<(Vec2, Vec2)> {
        let wall_clear = self.wall_radius + unit_radius;
        let dist_sq = bota_core::segment_distance_squared(u_pos, self.start, self.end);
        if dist_sq >= bota_core::rules::units(wall_clear).squared_raw() {
            return None;
        }
        let rx = i64::from(u_pos.x.to_int()) - i64::from(self.start.x.to_int());
        let ry = i64::from(u_pos.y.to_int()) - i64::from(self.start.y.to_int());
        let cross = rx.saturating_mul(i64::from(dy)) - ry.saturating_mul(i64::from(dx));
        let (nx, ny) = if cross >= 0 { (dy, -dx) } else { (-dy, dx) };
        let dist = (dist_sq as u64).isqrt() as i32 >> bota_proto::Fixed::FRAC_BITS;
        let needed = (wall_clear + 16 - dist).clamp(0, bota_core::rules::FISSURE_MAX_PUSH);
        let shift = |sx: i32, sy: i32, mag: i32| {
            let d = i64::from(bota_core::rules::units(mag).raw);
            let x = (i64::from(u_pos.x.raw) + d.saturating_mul(i64::from(sx)) / 1000)
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
            let y = (i64::from(u_pos.y.raw) + d.saturating_mul(i64::from(sy)) / 1000)
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
            bota_core::clamp_to_map(Vec2 {
                x: bota_proto::Fixed { raw: x },
                y: bota_proto::Fixed { raw: y },
            })
        };
        let opp_needed = (wall_clear + 16 + dist).clamp(0, bota_core::rules::FISSURE_MAX_PUSH);
        (needed > 0).then(|| (shift(nx, ny, needed), shift(-nx, -ny, opp_needed)))
    }
}

state_hash!(Fissure {
    caster,
    team,
    start,
    end,
    wall_radius,
    expires_at,
    shard
});

/// Active Earthshaker Fissure walls. Emits zero bytes to `StateHash` when empty so
/// matches without Fissure preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fissures(pub Vec<Fissure>);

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

#[cfg(test)]
impl crate::engine::Specimen for Fissures {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self(vec![Fissure {
            caster: crate::engine::Specimen::high(),
            team: Team::Radiant,
            start: Vec2::ZERO,
            end: Vec2::from_ints(500, 0),
            wall_radius: 24,
            expires_at: 240,
            shard: true,
        }])
    }
}

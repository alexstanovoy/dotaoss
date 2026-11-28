//! Shared directional ground-wave & expanding-cone system (`GroundWave`).

use bota_core::{facing_towards, kind_def, rules};
use bota_proto::{Angle, Fixed, Team, Vec2};

use crate::engine::Entity;
use crate::game::{GroundWave, MAX_WAVE_STRUCK, WavePayload, WaveShape, World};

/// Computes a deterministic unit direction `(dir_x_milli, dir_y_milli)` in `[-1000, 1000]`
/// and facing angle from `origin` towards `spot` (falling back to `fallback_facing` if equal).
pub(crate) fn unit_dir_milli(
    origin: Vec2,
    spot: Vec2,
    fallback_facing: Angle,
) -> (i32, i32, Angle) {
    let dx = i64::from(spot.x.raw) - i64::from(origin.x.raw);
    let dy = i64::from(spot.y.raw) - i64::from(origin.y.raw);
    let dist_sq = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
    if dist_sq > 0 {
        let len = ((dist_sq as u64).isqrt() as i64).max(1);
        (
            (dx.saturating_mul(1000) / len).clamp(-1000, 1000) as i32,
            (dy.saturating_mul(1000) / len).clamp(-1000, 1000) as i32,
            facing_towards(origin, spot),
        )
    } else {
        let ahead = bota_core::point_ahead(origin, fallback_facing, rules::units(1000));
        let fdx = i64::from(ahead.x.raw) - i64::from(origin.x.raw);
        let fdy = i64::from(ahead.y.raw) - i64::from(origin.y.raw);
        let flen = ((fdx
            .saturating_mul(fdx)
            .saturating_add(fdy.saturating_mul(fdy)) as u64)
            .isqrt() as i64)
            .max(1);
        (
            (fdx.saturating_mul(1000) / flen).clamp(-1000, 1000) as i32,
            (fdy.saturating_mul(1000) / flen).clamp(-1000, 1000) as i32,
            fallback_facing,
        )
    }
}

/// Offsets `origin` by `distance` world units along `(dir_x_milli, dir_y_milli) / 1000`.
pub(crate) fn offset_by_milli(
    origin: Vec2,
    dir_x_milli: i32,
    dir_y_milli: i32,
    distance: i32,
) -> Vec2 {
    let dist_raw = i64::from(rules::units(distance).raw);
    let x = (i64::from(origin.x.raw) + dist_raw.saturating_mul(i64::from(dir_x_milli)) / 1000)
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    let y = (i64::from(origin.y.raw) + dist_raw.saturating_mul(i64::from(dir_y_milli)) / 1000)
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    Vec2 {
        x: Fixed { raw: x },
        y: Fixed { raw: y },
    }
}

impl World {
    /// Spawns a [`GroundWave`] entity at `wave.origin` with facing `facing` on `side`.
    pub(crate) fn spawn_ground_wave(
        &mut self,
        facing: Angle,
        side: Team,
        wave: GroundWave,
    ) -> Entity {
        let entity = self.spawn_placed(wave.origin, facing, side);
        self.ground_wave.insert(entity, wave);
        entity
    }

    /// Advances every active [`GroundWave`] by one tick and dispatches hits.
    ///
    /// Waves go in this tick's entity order, and with no wave out the pass
    /// walks nothing else.
    pub(crate) fn tick_ground_waves(&mut self) {
        let mut entities = self.snapshot_component(|world| &world.ground_wave);
        if self.backwards {
            entities.reverse();
        }
        for entity in entities.iter().copied() {
            let Some(mut wave) = self.ground_wave.remove(entity) else {
                continue;
            };
            let side = self.team.get(entity).copied().unwrap_or(Team::Neutral);
            let prev_traveled = wave.traveled;
            let step = (wave.speed / rules::TICKS_PER_SECOND as i32).max(1);
            wave.traveled = wave.traveled.saturating_add(step).min(wave.max_distance);

            let cur_pos = offset_by_milli(
                wave.origin,
                wave.dir_x_milli,
                wave.dir_y_milli,
                wave.traveled,
            );
            let prev_pos = offset_by_milli(
                wave.origin,
                wave.dir_x_milli,
                wave.dir_y_milli,
                prev_traveled,
            );
            if let Some(transform) = self.transform.get_mut(entity) {
                transform.pos = cur_pos;
            }

            let candidates = self.take_entity_snapshot();
            for other in candidates.iter().copied() {
                if wave.struck.len() >= MAX_WAVE_STRUCK {
                    break;
                }
                if wave.struck.contains(&other)
                    || !self.alive(other)
                    || self.team.get(other).is_none_or(|&t| t == side)
                    || !self
                        .kind
                        .get(other)
                        .is_some_and(|&k| kind_def(k).struck_by_area_spells)
                    || self.is_spell_blocked(other, wave.pierces_immunity)
                {
                    continue;
                }
                let Some(vpos) = self.pos(other) else {
                    continue;
                };
                let hull = self.hull.get(other).map_or(0, |h| h.bound.to_int());
                if wave_hits(&wave, cur_pos, prev_pos, vpos, hull) {
                    wave.struck.push(other);
                    self.dispatch_wave_hit(other, &wave);
                }
            }
            self.recycle_entity_snapshot(candidates);

            if wave.traveled >= wave.max_distance {
                self.discard(entity);
            } else {
                self.ground_wave.insert(entity, wave);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    fn dispatch_wave_hit(&mut self, victim: Entity, wave: &GroundWave) {
        match wave.payload {
            WavePayload::EarthSpike {
                damage,
                damage_amp_bp,
                stun_ticks,
            } => self.apply_earth_spike_hit(victim, wave.owner, damage, damage_amp_bp, stun_ticks),
            WavePayload::SonicWave { .. } => self.apply_sonic_wave_hit(victim, wave),
            WavePayload::SluggerBody {
                damage,
                damage_amp_bp,
                ..
            } => self.apply_slugger_body_hit(victim, wave.owner, damage, damage_amp_bp),
            WavePayload::GushWave { .. } => self.apply_gush_wave_hit(victim, wave),
            WavePayload::Ravage { .. } => self.apply_ravage_hit(victim, wave),
            WavePayload::CryptSwarm { .. } => self.apply_crypt_swarm_hit(victim, wave),
        }
    }
}

fn wave_hits(wave: &GroundWave, cur_pos: Vec2, prev_pos: Vec2, vpos: Vec2, hull: i32) -> bool {
    match wave.shape {
        WaveShape::Line { half_width } => {
            let (fwd, perp) = project_onto_wave(wave, vpos);
            fwd >= -i64::from(hull)
                && fwd <= i64::from(wave.traveled) + i64::from(hull)
                && perp <= i64::from(half_width) + i64::from(hull)
        }
        WaveShape::AngularCone {
            half_width,
            tan_milli,
        } => {
            let (fwd, perp) = project_onto_wave(wave, vpos);
            let allowed = i64::from(half_width)
                + fwd.max(0).saturating_mul(i64::from(tan_milli)) / 1000
                + i64::from(hull);
            fwd >= -i64::from(hull)
                && fwd <= i64::from(wave.traveled) + i64::from(hull)
                && perp <= allowed
        }
        WaveShape::ExpandingCone {
            start_radius,
            end_radius,
        } => {
            let radius = start_radius
                + (i64::from(end_radius - start_radius) * i64::from(wave.traveled)
                    / i64::from(wave.max_distance.max(1))) as i32
                + hull;
            let radius_fixed = rules::units(radius);
            cur_pos.within(vpos, radius_fixed) || prev_pos.within(vpos, radius_fixed)
        }
        WaveShape::ExpandingRing => vpos.within(wave.origin, rules::units(wave.traveled)),
    }
}

fn project_onto_wave(wave: &GroundWave, vpos: Vec2) -> (i64, i64) {
    let rx = i64::from(vpos.x.to_int()) - i64::from(wave.origin.x.to_int());
    let ry = i64::from(vpos.y.to_int()) - i64::from(wave.origin.y.to_int());
    let dx = i64::from(wave.dir_x_milli);
    let dy = i64::from(wave.dir_y_milli);
    let fwd = (rx.saturating_mul(dx) + ry.saturating_mul(dy)) / 1000;
    let perp = (rx.saturating_mul(-dy) + ry.saturating_mul(dx)).abs() / 1000;
    (fwd, perp)
}

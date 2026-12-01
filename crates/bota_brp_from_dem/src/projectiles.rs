//! Tracking & linear projectile reconstruction from Source 2 user messages.
//!
//! Enforces every `bota_client_core` projectile invariant:
//! - strictly sorted by `EntityId` with no duplicates,
//! - `source` present only when present in `view.units`,
//! - `target` present only when present in `view.units` (or `view.loot` for attacks),
//! - `model` matches `bota_core::projectile_model` for attacks when `source` is present, and `None`
//!   for ability/item projectiles.

use std::collections::BTreeMap;

use bota_proto::limits::MAX_PROJECTILES;
use bota_proto::{
    EntityId, Inflictor, ProjectileModel, ProjectileView, SeenBy, Team, UnitView, Vec2,
};
use dotadem::Handle;
use dotadem::message::dota::{
    CreateLinearProjectile, LinearProjectile, Projectile, ProjectileLoc, TrackingProjectile,
};
use rustc_hash::FxHashMap;

use crate::fields::{dir_to_angle, source2_to_projectile_vec2, step_linear_pos, step_tracking_pos};

/// Base entity-index offset for synthetic projectile `EntityId`s so they never collide with
/// Source 2 entity indices (`0..16384`).
const PROJECTILE_IDX_BASE: u32 = 100_000;
const MAX_ACTIVE_TRACKED: usize = 512;

#[derive(Clone, Debug)]
struct ActiveProjectile {
    id: EntityId,
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    speed: f64,
    linear: bool,
    remaining_dist: f64,
    expire_secs: f32,
    team: Team,
    source_ent_idx: Option<u32>,
    target_ent_idx: Option<u32>,
    target_pos: Option<(f64, f64)>,
    inflictor: Option<Inflictor>,
    disjointable: bool,
}

/// Tracks active tracking and linear projectiles across ticks.
#[derive(Default)]
pub(crate) struct ProjectileTracker {
    next_id: u32,
    by_handle: BTreeMap<i32, ActiveProjectile>,
    unhandled: Vec<ActiveProjectile>,
}

impl ProjectileTracker {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn alloc_id(&mut self) -> EntityId {
        let idx = PROJECTILE_IDX_BASE.saturating_add(self.next_id);
        self.next_id = self.next_id.wrapping_add(1);
        EntityId { idx, generation: 1 }
    }

    /// Handles a `TE_Projectile` or `TE_ProjectileLoc` message.
    pub(crate) fn on_tracking(
        &mut self,
        msg: &TrackingProjectile<'_>,
        now_secs: f32,
        unit_pos_team: &dyn Fn(u32) -> Option<((f64, f64), Team)>,
        resolve_inflictor: &dyn Fn(u32) -> Option<Inflictor>,
    ) {
        if self.by_handle.len() + self.unhandled.len() >= MAX_ACTIVE_TRACKED {
            return;
        }
        match msg {
            TrackingProjectile::Entity(p) => {
                self.insert_tracking_entity(p, now_secs, unit_pos_team, resolve_inflictor);
            }
            TrackingProjectile::Location(p) => {
                self.insert_tracking_loc(p, now_secs, unit_pos_team);
            }
        }
    }

    fn insert_tracking_entity(
        &mut self,
        p: &Projectile<'_>,
        now_secs: f32,
        unit_pos_team: &dyn Fn(u32) -> Option<((f64, f64), Team)>,
        resolve_inflictor: &dyn Fn(u32) -> Option<Inflictor>,
    ) {
        let source_idx = p.source.and_then(|raw| {
            let h = Handle::from_raw(raw);
            h.is_valid().then_some(h.index())
        });
        let target_idx = p.target.and_then(|raw| {
            let h = Handle::from_raw(raw);
            h.is_valid().then_some(h.index())
        });
        let Some(((sx, sy), team)) = source_idx.and_then(unit_pos_team) else {
            return;
        };
        let target_pos = p
            .target_loc()
            .ok()
            .flatten()
            .and_then(|v| Some((f64::from(v.x?), f64::from(v.y?))))
            .or_else(|| target_idx.and_then(unit_pos_team).map(|(pos, _)| pos));
        let speed = f64::from(p.move_speed.unwrap_or(900).clamp(1, 10_000));
        let is_attack = p.is_attack.unwrap_or(false);
        let inflictor = if is_attack {
            None
        } else {
            p.ability.and_then(resolve_inflictor)
        };
        #[allow(clippy::float_arithmetic, reason = "projectile fallback expiry time")]
        let expire_secs = p
            .expire_time
            .filter(|&t| t.is_finite() && t > now_secs)
            .unwrap_or(now_secs + 5.0);
        let proj = ActiveProjectile {
            id: self.alloc_id(),
            x: sx,
            y: sy,
            vx: 0.0,
            vy: 0.0,
            speed,
            linear: false,
            remaining_dist: 0.0,
            expire_secs,
            team,
            source_ent_idx: source_idx,
            target_ent_idx: target_idx,
            target_pos,
            inflictor,
            disjointable: p.dodgeable.unwrap_or(false),
        };
        if let Some(handle) = p.handle.filter(|&h| h != 0) {
            self.by_handle.insert(handle, proj);
        } else {
            self.unhandled.push(proj);
        }
    }

    fn insert_tracking_loc(
        &mut self,
        p: &ProjectileLoc<'_>,
        now_secs: f32,
        unit_pos_team: &dyn Fn(u32) -> Option<((f64, f64), Team)>,
    ) {
        let source_idx = p.source.and_then(|raw| {
            let h = Handle::from_raw(raw);
            h.is_valid().then_some(h.index())
        });
        let target_idx = p.target.and_then(|raw| {
            let h = Handle::from_raw(raw);
            h.is_valid().then_some(h.index())
        });
        let Some((sx, sy)) = p
            .source_loc()
            .ok()
            .flatten()
            .and_then(|v| Some((f64::from(v.x?), f64::from(v.y?))))
            .or_else(|| source_idx.and_then(unit_pos_team).map(|(pos, _)| pos))
        else {
            return;
        };
        let team = source_idx
            .and_then(unit_pos_team)
            .map_or(Team::Neutral, |(_, t)| t);
        let target_pos = p
            .target_loc()
            .ok()
            .flatten()
            .and_then(|v| Some((f64::from(v.x?), f64::from(v.y?))))
            .or_else(|| target_idx.and_then(unit_pos_team).map(|(pos, _)| pos));
        let speed = f64::from(p.move_speed.unwrap_or(900).clamp(1, 10_000));
        #[allow(clippy::float_arithmetic, reason = "projectile fallback expiry time")]
        let expire_secs = p
            .expire_time
            .filter(|&t| t.is_finite() && t > now_secs)
            .unwrap_or(now_secs + 5.0);
        let proj = ActiveProjectile {
            id: self.alloc_id(),
            x: sx,
            y: sy,
            vx: 0.0,
            vy: 0.0,
            speed,
            linear: false,
            remaining_dist: 0.0,
            expire_secs,
            team,
            source_ent_idx: source_idx,
            target_ent_idx: target_idx,
            target_pos,
            inflictor: None,
            disjointable: p.dodgeable.unwrap_or(false),
        };
        if let Some(handle) = p.handle.filter(|&h| h != 0) {
            self.by_handle.insert(handle, proj);
        } else {
            self.unhandled.push(proj);
        }
    }

    pub(crate) fn on_destroy_tracking(&mut self, handle: i32) {
        self.by_handle.remove(&handle);
    }

    pub(crate) fn on_dodge(&mut self, entindex: i32, attacks_only: bool) {
        if entindex < 0 {
            return;
        }
        let idx = entindex as u32;
        let should_keep = |p: &ActiveProjectile| {
            !(p.disjointable
                && p.target_ent_idx == Some(idx)
                && (!attacks_only || p.inflictor.is_none()))
        };
        self.by_handle.retain(|_, p| should_keep(p));
        self.unhandled.retain(should_keep);
    }

    pub(crate) fn on_linear(
        &mut self,
        msg: &LinearProjectile<'_>,
        now_secs: f32,
        unit_pos_team: &dyn Fn(u32) -> Option<((f64, f64), Team)>,
    ) {
        match msg {
            LinearProjectile::Create(c) => self.insert_linear(c, now_secs, unit_pos_team),
            LinearProjectile::Destroy(d) => {
                if let Some(h) = d.handle {
                    self.by_handle.remove(&h);
                }
            }
            LinearProjectile::UpdateCpData(_) => {}
        }
    }

    fn insert_linear(
        &mut self,
        c: &CreateLinearProjectile<'_>,
        now_secs: f32,
        unit_pos_team: &dyn Fn(u32) -> Option<((f64, f64), Team)>,
    ) {
        if self.by_handle.len() + self.unhandled.len() >= MAX_ACTIVE_TRACKED {
            return;
        }
        let Some(origin) = c.origin().ok().flatten() else {
            return;
        };
        let (Some(ox), Some(oy)) = (origin.x, origin.y) else {
            return;
        };
        let (vx, vy) = c
            .velocity()
            .ok()
            .flatten()
            .and_then(|v| Some((f64::from(v.x?), f64::from(v.y?))))
            .unwrap_or((0.0, 0.0));
        let source_idx = c.entindex.and_then(|e| u32::try_from(e).ok());
        let team = source_idx
            .and_then(unit_pos_team)
            .map_or(Team::Neutral, |(_, t)| t);
        let dist = f64::from(c.distance.unwrap_or(1500.0).clamp(1.0, 20_000.0));
        #[allow(
            clippy::float_arithmetic,
            reason = "linear projectile lifetime estimate"
        )]
        let expire_secs = now_secs + 6.0;
        let proj = ActiveProjectile {
            id: self.alloc_id(),
            x: f64::from(ox),
            y: f64::from(oy),
            vx,
            vy,
            speed: f64::from(c.max_speed.unwrap_or(1000.0)),
            linear: true,
            remaining_dist: dist,
            expire_secs,
            team,
            source_ent_idx: source_idx,
            target_ent_idx: None,
            target_pos: None,
            inflictor: None,
            disjointable: false,
        };
        if let Some(handle) = c.handle.filter(|&h| h != 0) {
            self.by_handle.insert(handle, proj);
        } else {
            self.unhandled.push(proj);
        }
    }

    /// Advances active projectiles by `dt_secs` and projects them to sorted, validated
    /// `Vec<ProjectileView>`.
    pub(crate) fn step_and_project(
        &mut self,
        now_secs: f32,
        dt_secs: f64,
        units_by_src_idx: &FxHashMap<u32, (EntityId, (f64, f64), usize)>,
        units: &[UnitView],
        loot_by_src_idx: &FxHashMap<u32, EntityId>,
        point_seen: &dyn Fn(Vec2) -> SeenBy,
    ) -> Vec<ProjectileView> {
        let advance = |p: &mut ActiveProjectile| -> bool {
            if now_secs > p.expire_secs {
                return false;
            }
            if p.linear {
                let (nx, ny, moved) = step_linear_pos(p.x, p.y, p.vx, p.vy, dt_secs);
                p.x = nx;
                p.y = ny;
                #[allow(
                    clippy::float_arithmetic,
                    reason = "tracking linear projectile distance"
                )]
                {
                    p.remaining_dist -= moved;
                }
                p.remaining_dist > 0.0
            } else {
                if let Some(t_idx) = p.target_ent_idx
                    && let Some(&(_, tpos, _)) = units_by_src_idx.get(&t_idx)
                {
                    p.target_pos = Some(tpos);
                }
                let Some((tx, ty)) = p.target_pos else {
                    return false;
                };
                let (nx, ny, arrived) = step_tracking_pos(p.x, p.y, tx, ty, p.speed, dt_secs);
                p.x = nx;
                p.y = ny;
                !arrived
            }
        };

        self.by_handle.retain(|_, p| advance(p));
        self.unhandled.retain_mut(|p| advance(p));

        let mut out =
            Vec::with_capacity((self.by_handle.len() + self.unhandled.len()).min(MAX_PROJECTILES));
        for p in self.by_handle.values().chain(self.unhandled.iter()) {
            let source_unit = p
                .source_ent_idx
                .and_then(|idx| units_by_src_idx.get(&idx))
                .map(|&(eid, _, u_idx)| (eid, &units[u_idx]));
            let source = source_unit.map(|(eid, _)| eid);
            let target = p.target_ent_idx.and_then(|idx| {
                units_by_src_idx
                    .get(&idx)
                    .map(|&(eid, _, _)| eid)
                    .or_else(|| {
                        p.inflictor
                            .is_none()
                            .then(|| loot_by_src_idx.get(&idx).copied())
                            .flatten()
                    })
            });

            // `model` MUST be `None` if `inflictor.is_some()` and MUST satisfy
            // `matches!(model, ProjectileModel::Neutral(_)) == (team == Team::Neutral)` and
            // `bota_core::projectile_model(unit.kind, unit.hero, unit.neutral) == Some(model)`.
            // Dominated neutral creeps belong to Radiant/Dire while carrying `unit.neutral`, so
            // omit `model` for them to uphold the protocol invariant cleanly.
            let (team, model) = if p.inflictor.is_some() {
                (p.team, None)
            } else if let Some((_, u)) = source_unit {
                let m = bota_core::projectile_model(u.kind, u.hero, u.neutral).filter(|m| {
                    matches!(m, ProjectileModel::Neutral(_)) == (u.team == Team::Neutral)
                });
                (u.team, m)
            } else {
                (p.team, None)
            };

            let facing = if p.linear {
                dir_to_angle(p.vx, p.vy)
            } else if let Some((tx, ty)) = p.target_pos {
                #[allow(clippy::float_arithmetic, reason = "projectile heading delta")]
                let (dx, dy) = (tx - p.x, ty - p.y);
                dir_to_angle(dx, dy)
            } else {
                bota_proto::Angle { brads: 0 }
            };

            let pos = source2_to_projectile_vec2(p.x, p.y);
            let pos_seen = point_seen(pos);
            let src_seen = source_unit.and_then(|(_, u)| u.seen_by);
            let tgt_seen = p
                .target_ent_idx
                .and_then(|idx| units_by_src_idx.get(&idx))
                .and_then(|&(_, _, u_idx)| units[u_idx].seen_by);
            let seen_by = SeenBy {
                radiant: team == Team::Radiant
                    || pos_seen.radiant
                    || src_seen.is_some_and(|s| s.radiant)
                    || tgt_seen.is_some_and(|s| s.radiant),
                dire: team == Team::Dire
                    || pos_seen.dire
                    || src_seen.is_some_and(|s| s.dire)
                    || tgt_seen.is_some_and(|s| s.dire),
            };

            out.push(ProjectileView {
                id: p.id,
                pos,
                facing,
                team,
                ability: None,
                source,
                target,
                inflictor: p.inflictor,
                seen_by: Some(seen_by),
                model,
                disjointable: p.disjointable,
            });
        }

        out.sort_unstable_by_key(|p| p.id);
        out.dedup_by_key(|p| p.id);
        out.truncate(MAX_PROJECTILES);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bota_proto::{Angle, Attributes, Fixed, NeutralId, StatusFlags, UnitKind};

    fn dummy_neutral_unit(id: EntityId, team: Team) -> UnitView {
        UnitView {
            id,
            kind: UnitKind::CreepNeutral,
            team,
            pos: Vec2::from_ints(9216, 9216),
            facing: Angle::default(),
            hp: 500,
            max_hp: 500,
            mana: 0,
            max_mana: 0,
            move_speed: Fixed::from_int(300),
            attack_damage: 30,
            attack_range: Fixed::from_int(500),
            attack_time: 1500,
            attack_point: 300,
            attack_speed: 100,
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            collision: Fixed::from_int(16),
            bound: Fixed::from_int(16),
            vision_radius: Fixed::from_int(600),
            true_sight_radius: Fixed::ZERO,
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: None,
            owner: None,
            level: 3,
            abilities: Vec::new(),
            items: Vec::new(),
            effects: Vec::new(),
            attack_damage_min: 28,
            attack_damage_max: 32,
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            town_portal: None,
            neutral: Some(NeutralId(0)),
            cast: None,
            queue: Vec::new(),
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            seen_by: Some(SeenBy {
                radiant: true,
                dire: false,
            }),
            hit_health: None,
            vision_grant: None,
            cast_rates: None,
            gathering: None,
            lit_for: None,
            forced: None,
            channel: None,
            creep_tier: None,
            action_phase: None,
            attack_speed_fraction: 0,
            ability_layout_epoch: 0,
            active_item: None,
        }
    }

    #[test]
    fn dominated_neutral_attack_omits_neutral_projectile_model() {
        let mut tracker = ProjectileTracker::new();
        // Seed an attack projectile from a dominated neutral creep (team = Radiant, neutral = Some).
        tracker.by_handle.insert(
            42,
            ActiveProjectile {
                id: EntityId {
                    idx: 1,
                    generation: 1,
                },
                x: 0.0,
                y: 0.0,
                vx: 0.0,
                vy: 0.0,
                speed: 900.0,
                linear: false,
                remaining_dist: 0.0,
                expire_secs: 100.0,
                team: Team::Radiant,
                source_ent_idx: Some(77),
                target_ent_idx: None,
                target_pos: Some((500.0, 0.0)),
                inflictor: None,
                disjointable: true,
            },
        );
        let eid = EntityId {
            idx: 77,
            generation: 1,
        };
        let units = vec![dummy_neutral_unit(eid, Team::Radiant)];
        let mut by_src = FxHashMap::default();
        by_src.insert(77u32, (eid, (0.0, 0.0), 0usize));
        let loot = FxHashMap::default();
        let views = tracker.step_and_project(10.0, 1.0 / 30.0, &by_src, &units, &loot, &|_| {
            SeenBy::default()
        });
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].team, Team::Radiant);
        assert_eq!(
            views[0].model, None,
            "dominated neutral on Radiant must never emit ProjectileModel::Neutral"
        );
    }

    #[test]
    fn linear_projectile_uses_point_seen_callback_for_fow() {
        let mut tracker = ProjectileTracker::new();
        tracker.by_handle.insert(
            7,
            ActiveProjectile {
                id: EntityId {
                    idx: 2,
                    generation: 1,
                },
                x: 0.0,
                y: 0.0,
                vx: 300.0,
                vy: 0.0,
                speed: 300.0,
                linear: true,
                remaining_dist: 1000.0,
                expire_secs: 100.0,
                team: Team::Dire,
                source_ent_idx: None,
                target_ent_idx: None,
                target_pos: None,
                inflictor: None,
                disjointable: false,
            },
        );
        let units = Vec::new();
        let by_src = FxHashMap::default();
        let loot = FxHashMap::default();
        let hidden =
            tracker.step_and_project(10.0, 1.0 / 30.0, &by_src, &units, &loot, &|_| SeenBy {
                radiant: false,
                dire: false,
            });
        assert_eq!(hidden.len(), 1);
        assert_eq!(
            hidden[0].seen_by,
            Some(SeenBy {
                radiant: false,
                dire: true,
            })
        );
    }
}

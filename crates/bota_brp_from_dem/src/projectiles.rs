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
    AbilityId, EntityId, EventKind, Fixed, FlightEnd, Inflictor, ProjectileModel, ProjectileView,
    SceneAudience, SeenBy, Team, TetherHead, TetherSpan, TetherView, UnitView, Vec2,
};
use dotadem::Handle;
use dotadem::message::dota::{
    CreateLinearProjectile, LinearProjectile, Projectile, ProjectileLoc, TrackingProjectile,
};

type LaunchHint<'a> = dyn Fn(u32, bool, Option<u32>) -> Option<Inflictor> + 'a;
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
    is_attack: bool,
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
///
/// Tracking and linear projectiles use independent handle namespaces in Source 2 and are
/// stored in separate maps so a `DestroyLinearProjectile` never collides with a tracking handle.
#[derive(Clone, Debug)]
struct EndedProjectile {
    proj: ActiveProjectile,
    reason: FlightEnd,
}

#[derive(Default)]
pub(crate) struct ProjectileTracker {
    next_id: u32,
    tracking_by_handle: BTreeMap<i32, ActiveProjectile>,
    linear_by_handle: BTreeMap<i32, ActiveProjectile>,
    unhandled: Vec<ActiveProjectile>,
    pending_launched: Vec<ActiveProjectile>,
    pending_ended: Vec<EndedProjectile>,
}

impl ProjectileTracker {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn active_len(&self) -> usize {
        self.tracking_by_handle.len() + self.linear_by_handle.len() + self.unhandled.len()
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
        recent_cast_of_source: &LaunchHint<'_>,
    ) {
        if self.active_len() >= MAX_ACTIVE_TRACKED {
            return;
        }
        match msg {
            TrackingProjectile::Entity(p) => {
                self.insert_tracking_entity(
                    p,
                    now_secs,
                    unit_pos_team,
                    resolve_inflictor,
                    recent_cast_of_source,
                );
            }
            TrackingProjectile::Location(p) => {
                self.insert_tracking_loc(p, now_secs, unit_pos_team, recent_cast_of_source);
            }
        }
    }

    fn insert_tracking_entity(
        &mut self,
        p: &Projectile<'_>,
        now_secs: f32,
        unit_pos_team: &dyn Fn(u32) -> Option<((f64, f64), Team)>,
        resolve_inflictor: &dyn Fn(u32) -> Option<Inflictor>,
        recent_cast_of_source: &LaunchHint<'_>,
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
        let inflictor = match (
            is_attack,
            p.ability.filter(|&raw| Handle::from_raw(raw).is_valid()),
        ) {
            (true, _) => None,
            // Source 2's explicit ability handle is ground truth, including passive-base
            // abilities upgraded to active throws (e.g. Shard Liquid Courage) and proc launches.
            (false, Some(ability)) => resolve_inflictor(ability),
            (false, None) => {
                source_idx.and_then(|source| recent_cast_of_source(source, false, target_idx))
            }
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
            is_attack,
            remaining_dist: 0.0,
            expire_secs,
            team,
            source_ent_idx: source_idx,
            target_ent_idx: target_idx,
            target_pos,
            inflictor,
            disjointable: p.dodgeable.unwrap_or(false),
        };
        self.record_launched(&proj);
        if let Some(handle) = p.handle.filter(|&h| h != 0) {
            self.tracking_by_handle.insert(handle, proj);
        } else {
            self.unhandled.push(proj);
        }
    }

    fn insert_tracking_loc(
        &mut self,
        p: &ProjectileLoc<'_>,
        now_secs: f32,
        unit_pos_team: &dyn Fn(u32) -> Option<((f64, f64), Team)>,
        recent_cast_of_source: &LaunchHint<'_>,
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
        let is_attack = p.is_attack.unwrap_or(false);
        let inflictor = if is_attack {
            None
        } else {
            source_idx.and_then(|source| recent_cast_of_source(source, false, target_idx))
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
            is_attack,
            remaining_dist: 0.0,
            expire_secs,
            team,
            source_ent_idx: source_idx,
            target_ent_idx: target_idx,
            target_pos,
            inflictor,
            disjointable: p.dodgeable.unwrap_or(false),
        };
        self.record_launched(&proj);
        if let Some(handle) = p.handle.filter(|&h| h != 0) {
            self.tracking_by_handle.insert(handle, proj);
        } else {
            self.unhandled.push(proj);
        }
    }

    fn record_launched(&mut self, proj: &ActiveProjectile) {
        if self.pending_launched.len() < MAX_ACTIVE_TRACKED {
            self.pending_launched.push(proj.clone());
        }
    }

    fn record_ended(&mut self, proj: ActiveProjectile, reason: FlightEnd) {
        if self.pending_ended.len() < MAX_ACTIVE_TRACKED {
            self.pending_ended.push(EndedProjectile { proj, reason });
        }
    }

    pub(crate) fn on_destroy_tracking(&mut self, handle: i32) {
        if let Some(proj) = self.tracking_by_handle.remove(&handle) {
            self.record_ended(proj, FlightEnd::Impact);
        }
    }

    pub(crate) fn on_dodge(&mut self, entindex: i32, attacks_only: bool) {
        if entindex < 0 {
            return;
        }
        let idx = entindex as u32;
        let mut dodged = Vec::new();
        self.tracking_by_handle.retain(|_, p| {
            let drop_it =
                p.disjointable && p.target_ent_idx == Some(idx) && (!attacks_only || p.is_attack);
            if drop_it {
                dodged.push(p.clone());
            }
            !drop_it
        });
        self.unhandled.retain(|p| {
            let drop_it =
                p.disjointable && p.target_ent_idx == Some(idx) && (!attacks_only || p.is_attack);
            if drop_it {
                dodged.push(p.clone());
            }
            !drop_it
        });
        for proj in dodged {
            self.record_ended(proj, FlightEnd::Disjointed);
        }
    }

    pub(crate) fn on_linear(
        &mut self,
        msg: &LinearProjectile<'_>,
        now_secs: f32,
        unit_pos_team: &dyn Fn(u32) -> Option<((f64, f64), Team)>,
        recent_cast_of_source: &LaunchHint<'_>,
    ) {
        match msg {
            LinearProjectile::Create(c) => {
                self.insert_linear(c, now_secs, unit_pos_team, recent_cast_of_source);
            }
            LinearProjectile::Destroy(d) => {
                if let Some(h) = d.handle
                    && let Some(proj) = self.linear_by_handle.remove(&h)
                {
                    let reason = if proj.remaining_dist > 1.0 {
                        FlightEnd::Impact
                    } else {
                        FlightEnd::Expired
                    };
                    self.record_ended(proj, reason);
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
        recent_cast_of_source: &LaunchHint<'_>,
    ) {
        if self.active_len() >= MAX_ACTIVE_TRACKED {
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
        let inflictor = source_idx.and_then(|source| recent_cast_of_source(source, true, None));
        let dist = f64::from(c.distance.unwrap_or(1500.0).clamp(1.0, 25_000.0));
        #[allow(
            clippy::float_arithmetic,
            reason = "linear projectile lifetime estimate from distance and velocity"
        )]
        let (speed, expire_secs) = {
            let v_mag = (vx * vx + vy * vy).sqrt();
            let eff_speed = if v_mag.is_finite() && v_mag > 1.0 {
                v_mag
            } else {
                f64::from(c.max_speed.unwrap_or(1000.0)).max(100.0)
            };
            let ttl = (dist / eff_speed + 1.0).clamp(2.0, 30.0) as f32;
            (eff_speed, now_secs + ttl)
        };
        let proj = ActiveProjectile {
            id: self.alloc_id(),
            x: f64::from(ox),
            y: f64::from(oy),
            vx,
            vy,
            speed,
            linear: true,
            is_attack: false,
            remaining_dist: dist,
            expire_secs,
            team,
            source_ent_idx: source_idx,
            target_ent_idx: None,
            target_pos: None,
            inflictor,
            disjointable: false,
        };
        self.record_launched(&proj);
        if let Some(handle) = c.handle.filter(|&h| h != 0) {
            self.linear_by_handle.insert(handle, proj);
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
        let advance = |p: &mut ActiveProjectile| -> Option<FlightEnd> {
            if now_secs > p.expire_secs {
                return Some(FlightEnd::Expired);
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
                (p.remaining_dist <= 0.0).then_some(FlightEnd::Expired)
            } else {
                if let Some(t_idx) = p.target_ent_idx
                    && let Some(&(_, tpos, _)) = units_by_src_idx.get(&t_idx)
                {
                    p.target_pos = Some(tpos);
                }
                let Some((tx, ty)) = p.target_pos else {
                    return Some(FlightEnd::Expired);
                };
                let (nx, ny, arrived) = step_tracking_pos(p.x, p.y, tx, ty, p.speed, dt_secs);
                p.x = nx;
                p.y = ny;
                arrived.then_some(FlightEnd::Impact)
            }
        };

        let mut ended_now = Vec::new();
        self.tracking_by_handle.retain(|_, p| {
            if let Some(reason) = advance(p) {
                ended_now.push((p.clone(), reason));
                false
            } else {
                true
            }
        });
        self.linear_by_handle.retain(|_, p| {
            if let Some(reason) = advance(p) {
                ended_now.push((p.clone(), reason));
                false
            } else {
                true
            }
        });
        self.unhandled.retain_mut(|p| {
            if let Some(reason) = advance(p) {
                ended_now.push((p.clone(), reason));
                false
            } else {
                true
            }
        });
        for (proj, reason) in ended_now {
            self.record_ended(proj, reason);
        }

        let mut out = Vec::with_capacity(self.active_len().min(MAX_PROJECTILES));
        for p in self
            .tracking_by_handle
            .values()
            .chain(self.linear_by_handle.values())
            .chain(self.unhandled.iter())
        {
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
                        p.is_attack
                            .then(|| loot_by_src_idx.get(&idx).copied())
                            .flatten()
                    })
            });

            // `model` is emitted strictly for basic attack projectiles (`p.is_attack && inflictor.is_none()`)
            // and MUST satisfy `matches!(model, ProjectileModel::Neutral(_)) == (team == Team::Neutral)`
            // and `bota_core::projectile_model(unit.kind, unit.hero, unit.neutral_creep) == Some(model)`.
            // Linear spells and non-attack tracking projectiles always emit `model: None`.
            let (team, model) = if !p.is_attack || p.inflictor.is_some() {
                let team = source_unit.map_or(p.team, |(_, u)| u.team);
                (team, None)
            } else if let Some((_, u)) = source_unit {
                let m = bota_core::projectile_model(u.kind, u.hero, u.neutral_creep).filter(|m| {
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
            // Match `bota_server::World::seen_by_sides`: a projectile is visible to its own side
            // or to an opponent whose vision currently covers the projectile's position (never
            // leaking fogged skillshots or tracking missiles purely because their target is an ally).
            let seen_by = SeenBy {
                radiant: team == Team::Radiant || pos_seen.radiant,
                dire: team == Team::Dire || pos_seen.dire,
            };

            out.push(ProjectileView {
                id: p.id,
                pos,
                facing,
                team,
                source,
                target,
                inflictor: p.inflictor,
                seen_by: Some(seen_by),
                model,
                disjointable: p.disjointable,
                homing: !p.linear && p.target_ent_idx.is_some(),
            });
        }

        out.sort_unstable_by_key(|p| p.id);
        out.dedup_by_key(|p| p.id);
        out.truncate(MAX_PROJECTILES);
        out
    }

    /// Drains pending `ProjectileLaunched` and `ProjectileEnded` lifecycle events with
    /// visibility-scoped [`SceneAudience`], and builds active Meat Hook [`TetherView`] entries.
    pub(crate) fn drain_events_and_tethers(
        &mut self,
        units_by_src_idx: &FxHashMap<u32, (EntityId, (f64, f64), usize)>,
        units: &[UnitView],
        loot_by_src_idx: &FxHashMap<u32, EntityId>,
        point_seen: &dyn Fn(Vec2) -> SeenBy,
        events: &mut Vec<EventKind>,
    ) -> Vec<TetherView> {
        let resolve_unit = |idx: Option<u32>| -> Option<(EntityId, SeenBy, Team)> {
            let &(eid, _, u_idx) = units_by_src_idx.get(&idx?)?;
            let u = &units[u_idx];
            Some((
                eid,
                u.seen_by.unwrap_or(SeenBy {
                    radiant: true,
                    dire: true,
                }),
                u.team,
            ))
        };
        let resolve_target = |idx: Option<u32>, is_attack: bool| -> Option<(EntityId, SeenBy)> {
            if let Some((eid, seen, _)) = resolve_unit(idx) {
                return Some((eid, seen));
            }
            if is_attack && let Some(&lid) = idx.and_then(|i| loot_by_src_idx.get(&i)) {
                return Some((
                    lid,
                    SeenBy {
                        radiant: true,
                        dire: true,
                    },
                ));
            }
            None
        };

        for p in self.pending_launched.drain(..) {
            let from = source2_to_projectile_vec2(p.x, p.y);
            let src = resolve_unit(p.source_ent_idx);
            let tgt = resolve_target(p.target_ent_idx, p.is_attack);
            let team = src.map_or(p.team, |(_, _, t)| t);
            let pos_seen = point_seen(from);
            let ev_seen = SeenBy {
                radiant: team == Team::Radiant || pos_seen.radiant,
                dire: team == Team::Dire || pos_seen.dire,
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
            let speed_int = p.speed.clamp(0.0, 20_000.0) as i32;
            events.push(EventKind::ProjectileLaunched {
                missile: p.id,
                team,
                source: src.map(|(eid, _, _)| Box::new(eid)),
                target: tgt.map(|(eid, _)| Box::new(eid)),
                inflictor: p.inflictor,
                from,
                facing,
                speed: Fixed::from_int(speed_int),
                audience: Some(SceneAudience {
                    event: ev_seen,
                    source: src.map_or(SeenBy::default(), |(_, s, _)| s),
                    target: tgt.map_or(SeenBy::default(), |(_, s)| s),
                    point: SeenBy::default(),
                    level: SeenBy::default(),
                }),
            });
        }

        for EndedProjectile { proj: p, reason } in self.pending_ended.drain(..) {
            let at = source2_to_projectile_vec2(p.x, p.y);
            let src = resolve_unit(p.source_ent_idx);
            let tgt = resolve_target(p.target_ent_idx, p.is_attack);
            let team = src.map_or(p.team, |(_, _, t)| t);
            let pos_seen = point_seen(at);
            let ev_seen = SeenBy {
                radiant: team == Team::Radiant || pos_seen.radiant,
                dire: team == Team::Dire || pos_seen.dire,
            };
            events.push(EventKind::ProjectileEnded {
                missile: p.id,
                team,
                at,
                target: tgt.map(|(eid, _)| eid),
                reason,
                audience: Some(SceneAudience {
                    event: ev_seen,
                    source: SeenBy::default(),
                    target: tgt.map_or(SeenBy::default(), |(_, s)| s),
                    point: SeenBy::default(),
                    level: SeenBy::default(),
                }),
            });
        }

        // Build Meat Hook tethers for each active linear Meat Hook projectile.
        let mut tethers = Vec::new();
        for p in self.linear_by_handle.values().chain(self.unhandled.iter()) {
            if !p.linear || p.inflictor != Some(Inflictor::Ability(AbilityId::MEAT_HOOK)) {
                continue;
            }
            let Some(&(owner_eid, _, owner_u_idx)) =
                p.source_ent_idx.and_then(|i| units_by_src_idx.get(&i))
            else {
                continue;
            };
            let owner = &units[owner_u_idx];
            let head_pos = source2_to_projectile_vec2(p.x, p.y);
            let cast_direction = dir_to_angle(p.vx, p.vy);
            let speed = Fixed::from_int(p.speed.clamp(0.0, 20_000.0) as i32);
            let head_seen = point_seen(head_pos);
            let owner_seen = owner.seen_by.unwrap_or(SeenBy {
                radiant: true,
                dire: true,
            });
            for viewer in [Team::Radiant, Team::Dire] {
                let own = owner.team == viewer;
                let sees_source = own || owner_seen.by(viewer);
                let sees_head = own || head_seen.by(viewer);
                if !sees_source && !sees_head {
                    continue;
                }
                let head = sees_head.then_some(TetherHead {
                    cast_direction,
                    speed,
                    returning: false,
                    caught: None,
                    origin: own.then_some(owner.pos),
                });
                let spans = vec![TetherSpan {
                    start: owner.pos,
                    end: head_pos,
                    reaches_source: sees_source,
                    reaches_head: sees_head,
                }];
                tethers.push(TetherView {
                    id: p.id,
                    inflictor: Inflictor::Ability(AbilityId::MEAT_HOOK),
                    viewer,
                    source: sees_source.then_some(owner_eid),
                    head,
                    spans,
                });
            }
        }
        tethers
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bota_proto::{Angle, Attributes, Fixed, NeutralId, StatusFlags, UnitKind};

    fn dummy_neutral_unit(id: EntityId, team: Team) -> UnitView {
        UnitView {
            activity: Default::default(),
            objective_ready: None,
            deny: None,
            barriers: Vec::new(),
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
            vision_radius: Some(Fixed::from_int(600)),
            true_sight_radius: Some(Fixed::ZERO),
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
            neutral_creep: Some(NeutralId(0)),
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
            controllable_by: None,
            is_illusion: false,
            model_team_override: None,
            neutral: None,
            control_host: None,
            template: None,
            summoned_by: None,
        }
    }

    #[test]
    fn dominated_neutral_attack_omits_neutral_projectile_model() {
        let mut tracker = ProjectileTracker::new();
        // Seed an attack projectile from a dominated neutral creep (team = Radiant, neutral = Some).
        tracker.tracking_by_handle.insert(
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
                is_attack: true,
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
        tracker.linear_by_handle.insert(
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
                is_attack: false,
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

    #[test]
    fn linear_spells_omit_attack_model_keep_separate_handles_and_hide_in_fog() {
        let mut tracker = ProjectileTracker::new();
        let mut caster = dummy_neutral_unit(
            EntityId {
                idx: 10,
                generation: 1,
            },
            Team::Dire,
        );
        caster.kind = UnitKind::Hero;
        caster.hero = Some(bota_proto::HeroId::MIRANA);
        caster.neutral = None;
        caster.seen_by = Some(SeenBy {
            radiant: false,
            dire: true,
        });
        let mut ally_target = dummy_neutral_unit(
            EntityId {
                idx: 11,
                generation: 1,
            },
            Team::Radiant,
        );
        ally_target.kind = UnitKind::Hero;
        ally_target.hero = Some(bota_proto::HeroId::AXE);
        ally_target.neutral = None;
        ally_target.seen_by = Some(SeenBy {
            radiant: true,
            dire: true,
        });

        // Both tracking and linear share numeric handle 5; destroying linear 5 must not erase tracking 5.
        tracker.tracking_by_handle.insert(
            5,
            ActiveProjectile {
                id: EntityId {
                    idx: 100_000,
                    generation: 1,
                },
                x: 0.0,
                y: 0.0,
                vx: 0.0,
                vy: 0.0,
                speed: 900.0,
                linear: false,
                is_attack: false,
                remaining_dist: 0.0,
                expire_secs: 100.0,
                team: Team::Dire,
                source_ent_idx: Some(10),
                target_ent_idx: Some(11),
                target_pos: Some((1500.0, 0.0)),
                inflictor: None,
                disjointable: true,
            },
        );
        tracker.linear_by_handle.insert(
            5,
            ActiveProjectile {
                id: EntityId {
                    idx: 100_001,
                    generation: 1,
                },
                x: 0.0,
                y: 0.0,
                vx: 850.0,
                vy: 0.0,
                speed: 850.0,
                linear: true,
                is_attack: false,
                remaining_dist: 3000.0,
                expire_secs: 100.0,
                team: Team::Dire,
                source_ent_idx: Some(10),
                target_ent_idx: None,
                target_pos: None,
                inflictor: None,
                disjointable: false,
            },
        );

        let destroy_lin = dotadem::message::dota::DestroyLinearProjectile { handle: Some(5) };
        tracker.on_linear(
            &LinearProjectile::Destroy(destroy_lin),
            10.0,
            &|_| None,
            &|_, _, _| None,
        );
        assert!(tracker.linear_by_handle.is_empty());
        assert_eq!(tracker.tracking_by_handle.len(), 1);

        let units = vec![caster, ally_target];
        let mut by_src = FxHashMap::default();
        by_src.insert(10u32, (units[0].id, (0.0, 0.0), 0usize));
        by_src.insert(11u32, (units[1].id, (1500.0, 0.0), 1usize));
        let loot = FxHashMap::default();

        let views =
            tracker.step_and_project(10.0, 1.0 / 30.0, &by_src, &units, &loot, &|_| SeenBy {
                radiant: false,
                dire: true,
            });
        assert_eq!(views.len(), 1);
        assert_eq!(
            views[0].model, None,
            "non-attack projectile must not carry an auto-attack ProjectileModel"
        );
        assert_eq!(
            views[0].seen_by,
            Some(SeenBy {
                radiant: false,
                dire: true,
            }),
            "fogged enemy projectile targeting an ally must stay hidden from Radiant until seen"
        );
    }

    #[test]
    fn explicit_source_tracking_ability_preserves_shard_passive_throws() {
        let liquid_courage = crate::catalogue::catalogue()
            .ability_by_key("brewmaster_liquid_courage")
            .expect("brewmaster_liquid_courage in catalogue");
        assert!(
            bota_core::ability_def(liquid_courage).is_some_and(|def| def.passive),
            "base brewmaster_liquid_courage is flagged passive before Shard upgrade"
        );
        let mut tracker = ProjectileTracker::new();
        let valid_ability_handle = 100u32;
        let mut p = dotadem::message::dota::Projectile::decode(&[]).expect("empty projectile");
        p.source = Some(10);
        p.target = Some(11);
        p.move_speed = Some(1000);
        p.is_attack = Some(false);
        p.dodgeable = Some(false);
        p.handle = Some(77);
        p.ability = Some(valid_ability_handle);
        p.expire_time = Some(20.0);
        let msg = TrackingProjectile::Entity(p);
        tracker.on_tracking(
            &msg,
            10.0,
            &|idx| match idx {
                10 => Some(((0.0, 0.0), Team::Radiant)),
                11 => Some(((500.0, 0.0), Team::Radiant)),
                _ => None,
            },
            &|raw| (raw == valid_ability_handle).then_some(Inflictor::Ability(liquid_courage)),
            &|_, _, _| panic!("explicit Source 2 ability must not fall back to recent casts"),
        );
        let proj = tracker.tracking_by_handle.get(&77).expect("inserted");
        assert_eq!(proj.inflictor, Some(Inflictor::Ability(liquid_courage)));
    }
}

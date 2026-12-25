//! Tracking & linear projectile reconstruction from Source 2 user messages.
//!
//! Enforces every `dotaoss_client` projectile invariant:
//! - strictly sorted by `EntityId` with no duplicates,
//! - `source` present only when present in `view.units`,
//! - `target` present only when present in `view.units` (or `view.loot` for attacks),
//! - attack projectiles keep their launch model, and ability/item projectiles use their inflictor.

use std::collections::BTreeMap;

use dotadem::Handle;
use dotadem::message::dota::{
    CreateLinearProjectile, LinearProjectile, Projectile, ProjectileLoc, TrackingProjectile,
};
use dotaoss_proto::limits::MAX_PROJECTILES;
use dotaoss_proto::{
    EntityId, EventKind, Fixed, FlightEnd, Inflictor, ProjectileModel, ProjectileView,
    SceneAudience, SeenBy, Team, UnitKind, UnitView, Vec2, WorldView,
};

type LaunchHint<'a> = dyn Fn(Handle, bool, Option<Handle>) -> Option<Inflictor> + 'a;
type BodyPosition<'a> = dyn Fn(Handle) -> Option<((f64, f64), Team)> + 'a;
/// Whose the ability is that a missile flies of, and from whom it flies.
type HolderOf<'a> = dyn Fn(Handle, Handle) -> Option<Handle> + 'a;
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
    ax: f64,
    ay: f64,
    speed: f64,
    linear: bool,
    is_attack: bool,
    remaining_dist: f64,
    launch_tick: Option<u32>,
    expire_secs: Option<f32>,
    team: Team,
    source_handle: Option<Handle>,
    target_handle: Option<Handle>,
    target_pos: Option<(f64, f64)>,
    inflictor: Option<Inflictor>,
    model: Option<ProjectileModel>,
    disjointable: bool,
    /// How far ahead of its shooter it left, until it is first moved.
    head_start: f64,
    /// The server tick it came to its target at, if its blow is still to come.
    waits_since: Option<u32>,
}

/// How long the missile of an attack may wait at its target for the blow it deals, in ticks. A
/// missile that leaves its archer's bow behind the archer flies further than from the archer.
const BLOW_WAIT_TICKS: u32 = 4;
/// How far from its target the missile of a blow just dealt may be told: it leaves some archers well
/// ahead of them.
const BLOW_GAP: i32 = 400;

/// How far ahead of the one that shoots an attack's missile leaves, in world units, measured by how
/// soon its blows land. Of others the replay tells the blow itself.
fn muzzle_ahead(shooter: &UnitView) -> f64 {
    match shooter.kind {
        UnitKind::CreepRanged => 125.0,
        UnitKind::CreepNeutral if shooter.owner.is_none() => 80.0,
        _ => 0.0,
    }
}

/// Whether the replay tells the blows `source` deals `target`: those of heroes, of what is a
/// player's, and on buildings.
fn tells_blows(source: &UnitView, target: &UnitView) -> bool {
    let of_player = |unit: &UnitView| unit.kind == UnitKind::Hero || unit.owner.is_some();
    of_player(source) || of_player(target) || dotaoss_core::kind_def(target.kind).structure
}

pub(crate) struct ProjectileScene<'a> {
    pub(crate) units_by_src_idx: &'a FxHashMap<u32, (EntityId, (f64, f64), usize)>,
    pub(crate) units: &'a [UnitView],
    pub(crate) loot_by_src_idx: &'a FxHashMap<u32, EntityId>,
    pub(crate) is_active: &'a dyn Fn(Handle) -> bool,
}

impl ProjectileScene<'_> {
    fn unit(&self, handle: Option<Handle>) -> Option<(&UnitView, (f64, f64))> {
        let handle = handle.filter(|&handle| (self.is_active)(handle))?;
        let &(_, position, index) = self.units_by_src_idx.get(&handle.index())?;
        Some((&self.units[index], position))
    }

    fn loot(&self, handle: Option<Handle>) -> Option<EntityId> {
        let handle = handle.filter(|&handle| (self.is_active)(handle))?;
        self.loot_by_src_idx.get(&handle.index()).copied()
    }
}

impl ActiveProjectile {
    #[allow(
        clippy::float_arithmetic,
        reason = "integrating projectile motion in Source coordinates"
    )]
    fn advance(
        &mut self,
        server_tick: u32,
        now_secs: f32,
        mut dt_secs: f64,
        scene: &ProjectileScene<'_>,
    ) -> Option<FlightEnd> {
        if let Some(launch_tick) = self.launch_tick.take() {
            // A newly observed flight has only been moving since its own launch.
            let age = f64::from(server_tick.saturating_sub(launch_tick))
                / f64::from(dotaoss_core::rules::TICKS_PER_SECOND);
            dt_secs = dt_secs.min(age);
            let ttl = if self.linear {
                (self.remaining_dist / self.speed + 1.0).clamp(2.0, 30.0) as f32
            } else {
                5.0
            };
            if !self
                .expire_secs
                .is_some_and(|time| time.is_finite() && time > now_secs)
            {
                self.expire_secs = Some(now_secs + ttl);
            }
            if self.is_attack
                && let Some((source, _)) = scene.unit(self.source_handle)
            {
                self.head_start = muzzle_ahead(source);
                self.model = attack_model(source).filter(|model| {
                    self.team != Team::Neutral || matches!(model, ProjectileModel::Neutral(_))
                });
            }
        }
        if self.expire_secs.is_some_and(|time| now_secs > time) {
            return Some(FlightEnd::Expired);
        }
        if self.linear {
            return self.advance_linear(dt_secs);
        }
        if let Some((_, position)) = scene.unit(self.target_handle) {
            self.target_pos = Some(position);
        } else if self
            .target_handle
            .is_some_and(|handle| !(scene.is_active)(handle))
        {
            return Some(FlightEnd::Expired);
        }
        let Some((tx, ty)) = self.target_pos else {
            return Some(FlightEnd::Expired);
        };
        let ahead = std::mem::take(&mut self.head_start) / self.speed;
        let (nx, ny, arrived) =
            step_tracking_pos(self.x, self.y, tx, ty, self.speed, dt_secs + ahead);
        self.x = nx;
        self.y = ny;
        if !arrived {
            return None;
        }
        let blow_to_come = self.is_attack
            && scene
                .unit(self.source_handle)
                .zip(scene.unit(self.target_handle))
                .is_some_and(|((source, _), (target, _))| tells_blows(source, target));
        let since = *self.waits_since.get_or_insert(server_tick);
        let waits = blow_to_come && server_tick.saturating_sub(since) < BLOW_WAIT_TICKS;
        (!waits).then_some(FlightEnd::Impact)
    }

    #[allow(
        clippy::float_arithmetic,
        reason = "integrating projectile motion in Source coordinates"
    )]
    fn advance_linear(&mut self, dt_secs: f64) -> Option<FlightEnd> {
        let dvx = self.ax * dt_secs;
        let dvy = self.ay * dt_secs;
        let (nx, ny, moved) = step_linear_pos(
            self.x,
            self.y,
            self.vx + dvx * 0.5,
            self.vy + dvy * 0.5,
            dt_secs,
        );
        if moved >= self.remaining_dist {
            let portion = self.remaining_dist / moved;
            self.x += (nx - self.x) * portion;
            self.y += (ny - self.y) * portion;
            return Some(FlightEnd::Expired);
        }
        self.x = nx;
        self.y = ny;
        self.vx += dvx;
        self.vy += dvy;
        self.remaining_dist -= moved;
        None
    }

    #[allow(clippy::float_arithmetic, reason = "projectile heading delta")]
    fn facing(&self) -> dotaoss_proto::Angle {
        if self.linear {
            dir_to_angle(self.vx, self.vy)
        } else if let Some((tx, ty)) = self.target_pos {
            dir_to_angle(tx - self.x, ty - self.y)
        } else {
            dotaoss_proto::Angle::default()
        }
    }

    fn seen_by(&self, sight: SeenBy) -> SeenBy {
        SeenBy {
            radiant: self.team == Team::Radiant || sight.radiant,
            dire: self.team == Team::Dire || sight.dire,
        }
    }
}

/// Where in `view` the missile is of an attack that came in at `struck`: the oldest of `shooter`'s,
/// or with nobody named, the nearest.
fn missile_at(view: &WorldView, shooter: Option<EntityId>, struck: EntityId) -> Option<usize> {
    let target = view.unit(struck);
    let gap = |missile: &ProjectileView| {
        target.map_or(0, |target| {
            crate::convert::dist_sq_vec2(missile.pos, target.pos)
        })
    };
    let missiles = view.projectiles.iter().enumerate().filter(|(_, missile)| {
        missile.inflictor.is_none()
            && missile.target == target.map(|unit| unit.id)
            && missile.homing
            && missile.source.is_some()
            && (shooter.is_none() || missile.source == shooter)
            && target.is_none_or(|target| missile.pos.within(target.pos, Fixed::from_int(BLOW_GAP)))
    });
    let first = match shooter {
        Some(_) => missiles.min_by_key(|(_, missile)| missile.id),
        None => missiles.min_by_key(|(_, missile)| (gap(missile), missile.id)),
    };
    first.map(|(at, _)| at)
}

fn attack_model(unit: &UnitView) -> Option<ProjectileModel> {
    dotaoss_core::projectile_model(unit.kind, unit.hero, unit.neutral_creep)
}

fn projectile_handle(raw: Option<u32>) -> Option<Handle> {
    raw.map(Handle::from_raw).filter(|handle| handle.is_valid())
}

fn tracking_launch_tick(stamp: Option<i32>, server_tick: u32) -> u32 {
    stamp
        .and_then(|tick| u32::try_from(tick).ok())
        .filter(|&tick| tick > 0 && tick <= server_tick)
        .unwrap_or(server_tick)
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
    /// The attacks' missiles that ended since the last view, and who shot them.
    ended_attacks: Vec<(EntityId, EntityId)>,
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
        EntityId::new(idx, 1)
    }

    /// Handles a `TE_Projectile` or `TE_ProjectileLoc` message.
    pub(crate) fn on_tracking(
        &mut self,
        msg: &TrackingProjectile<'_>,
        server_tick: u32,
        unit_pos_team: &BodyPosition<'_>,
        holder_of: &HolderOf<'_>,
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
                    server_tick,
                    unit_pos_team,
                    holder_of,
                    resolve_inflictor,
                    recent_cast_of_source,
                );
            }
            TrackingProjectile::Location(p) => {
                self.insert_tracking_loc(p, server_tick, unit_pos_team, recent_cast_of_source);
            }
        }
    }

    fn insert_tracking_entity(
        &mut self,
        p: &Projectile<'_>,
        server_tick: u32,
        unit_pos_team: &BodyPosition<'_>,
        holder_of: &HolderOf<'_>,
        resolve_inflictor: &dyn Fn(u32) -> Option<Inflictor>,
        recent_cast_of_source: &LaunchHint<'_>,
    ) {
        let source_handle = projectile_handle(p.source);
        let target_handle = projectile_handle(p.target);
        let Some(((sx, sy), team)) = source_handle.and_then(unit_pos_team) else {
            return;
        };
        let is_attack = p.is_attack.unwrap_or(false);
        let spell = projectile_handle(p.ability).filter(|_| !is_attack);
        // A spell may fly from other than its caster: a Spark Wraith from the mark it lay in wait
        // at, an Echo Slam from each unit it struck.
        let (shooter, team) = spell
            .zip(source_handle)
            .and_then(|(spell, source)| holder_of(spell, source))
            .and_then(|caster| Some((Some(caster), unit_pos_team(caster)?.1)))
            .unwrap_or((source_handle, team));
        let target_pos = p
            .target_loc()
            .ok()
            .flatten()
            .and_then(|v| Some((f64::from(v.x?), f64::from(v.y?))))
            .or_else(|| target_handle.and_then(unit_pos_team).map(|(pos, _)| pos));
        let speed = f64::from(p.move_speed.unwrap_or(900).clamp(1, 10_000));
        let inflictor = match spell {
            // Source 2's explicit ability handle is ground truth, including passive-base
            // abilities upgraded to active throws (e.g. Shard Liquid Courage) and proc launches.
            Some(spell) => resolve_inflictor(spell.raw()),
            None if is_attack => None,
            None => {
                source_handle.and_then(|source| recent_cast_of_source(source, false, target_handle))
            }
        };
        let proj = ActiveProjectile {
            id: self.alloc_id(),
            x: sx,
            y: sy,
            vx: 0.0,
            vy: 0.0,
            ax: 0.0,
            ay: 0.0,
            speed,
            linear: false,
            is_attack,
            remaining_dist: 0.0,
            launch_tick: Some(tracking_launch_tick(p.launch_tick, server_tick)),
            expire_secs: p.expire_time,
            team,
            source_handle: shooter,
            target_handle,
            target_pos,
            inflictor,
            model: None,
            disjointable: p.dodgeable.unwrap_or(false),
            head_start: 0.0,
            waits_since: None,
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
        server_tick: u32,
        unit_pos_team: &BodyPosition<'_>,
        recent_cast_of_source: &LaunchHint<'_>,
    ) {
        // What no one shoots goes on from whom a missile has just struck: a glaive of Luna's on its
        // way to the next one. The server has no such missile, only the blow it comes to.
        let Some(source_handle) = projectile_handle(p.source) else {
            return;
        };
        let target_handle = projectile_handle(p.target);
        let Some((sx, sy)) = p
            .source_loc()
            .ok()
            .flatten()
            .and_then(|v| Some((f64::from(v.x?), f64::from(v.y?))))
            .or_else(|| unit_pos_team(source_handle).map(|(pos, _)| pos))
        else {
            return;
        };
        let team = unit_pos_team(source_handle).map_or(Team::Neutral, |(_, t)| t);
        let target_pos = p
            .target_loc()
            .ok()
            .flatten()
            .and_then(|v| Some((f64::from(v.x?), f64::from(v.y?))))
            .or_else(|| target_handle.and_then(unit_pos_team).map(|(pos, _)| pos));
        let speed = f64::from(p.move_speed.unwrap_or(900).clamp(1, 10_000));
        let is_attack = p.is_attack.unwrap_or(false);
        let inflictor = if is_attack {
            None
        } else {
            recent_cast_of_source(source_handle, false, target_handle)
        };
        let proj = ActiveProjectile {
            id: self.alloc_id(),
            x: sx,
            y: sy,
            vx: 0.0,
            vy: 0.0,
            ax: 0.0,
            ay: 0.0,
            speed,
            linear: false,
            is_attack,
            remaining_dist: 0.0,
            launch_tick: Some(tracking_launch_tick(p.launch_tick, server_tick)),
            expire_secs: p.expire_time,
            team,
            source_handle: Some(source_handle),
            target_handle,
            target_pos,
            inflictor,
            model: None,
            disjointable: p.dodgeable.unwrap_or(false),
            head_start: 0.0,
            waits_since: None,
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

    pub(crate) fn on_dodge(&mut self, target: Handle, attacks_only: bool) {
        let mut dodged = Vec::new();
        self.tracking_by_handle.retain(|_, p| {
            let drop_it =
                p.disjointable && p.target_handle == Some(target) && (!attacks_only || p.is_attack);
            if drop_it {
                dodged.push(p.clone());
            }
            !drop_it
        });
        self.unhandled.retain(|p| {
            let drop_it =
                p.disjointable && p.target_handle == Some(target) && (!attacks_only || p.is_attack);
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
        server_tick: u32,
        entity_handle: &dyn Fn(u32) -> Option<Handle>,
        unit_pos_team: &BodyPosition<'_>,
        recent_cast_of_source: &LaunchHint<'_>,
    ) {
        match msg {
            LinearProjectile::Create(c) => {
                let source_handle = c
                    .entindex
                    .and_then(|e| u32::try_from(e).ok())
                    .and_then(entity_handle);
                self.insert_linear(
                    c,
                    server_tick,
                    source_handle,
                    unit_pos_team,
                    recent_cast_of_source,
                );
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
        server_tick: u32,
        source_handle: Option<Handle>,
        unit_pos_team: &BodyPosition<'_>,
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
        let vector = |v: dotadem::message::net::Vector2D<'_>| {
            (
                f64::from(v.x.unwrap_or_default()),
                f64::from(v.y.unwrap_or_default()),
            )
        };
        let (vx, vy) = c.velocity().ok().flatten().map_or((0.0, 0.0), vector);
        let (ax, ay) = c.acceleration().ok().flatten().map_or((0.0, 0.0), vector);
        if ![vx, vy, ax, ay].into_iter().all(f64::is_finite) {
            return;
        }
        let team = source_handle
            .and_then(unit_pos_team)
            .map_or(Team::Neutral, |(_, t)| t);
        let inflictor = source_handle.and_then(|source| recent_cast_of_source(source, true, None));
        let distance = f64::from(
            c.distance
                .filter(|dist| dist.is_finite())
                .unwrap_or(1500.0)
                .clamp(1.0, 25_000.0),
        );
        let speed = vx.hypot(vy);
        let speed = if speed > 1.0 {
            speed
        } else {
            f64::from(c.max_speed.unwrap_or(1000.0)).max(100.0)
        };
        let proj = ActiveProjectile {
            id: self.alloc_id(),
            x: f64::from(ox),
            y: f64::from(oy),
            vx,
            vy,
            ax,
            ay,
            speed,
            linear: true,
            is_attack: false,
            remaining_dist: distance,
            launch_tick: Some(server_tick),
            expire_secs: None,
            team,
            source_handle,
            target_handle: None,
            target_pos: None,
            inflictor,
            model: None,
            disjointable: false,
            head_start: 0.0,
            waits_since: None,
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
        server_tick: u32,
        now_secs: f32,
        dt_secs: f64,
        scene: &ProjectileScene<'_>,
        point_seen: &dyn Fn(Vec2) -> SeenBy,
    ) -> Vec<ProjectileView> {
        let mut ended_now = Vec::new();
        let mut advance = |p: &mut ActiveProjectile| {
            if let Some(reason) = p.advance(server_tick, now_secs, dt_secs, scene) {
                ended_now.push((p.clone(), reason));
                false
            } else {
                true
            }
        };
        self.tracking_by_handle.retain(|_, p| advance(p));
        self.linear_by_handle.retain(|_, p| advance(p));
        self.unhandled.retain_mut(advance);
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
            let source = scene
                .unit(p.source_handle)
                .filter(|(unit, _)| {
                    p.model
                        .is_none_or(|model| attack_model(unit) == Some(model))
                })
                .map(|(unit, _)| unit.id);
            let target = scene
                .unit(p.target_handle)
                .map(|(unit, _)| unit.id)
                .or_else(|| p.is_attack.then(|| scene.loot(p.target_handle)).flatten());
            let pos = source2_to_projectile_vec2(p.x, p.y);
            out.push(ProjectileView {
                id: p.id,
                pos,
                facing: p.facing(),
                team: p.team,
                source,
                target,
                inflictor: p.inflictor,
                seen_by: Some(p.seen_by(point_seen(pos))),
                model: p.model,
                disjointable: p.disjointable,
                homing: p.target_handle.is_some(),
            });
        }

        out.sort_unstable_by_key(|p| p.id);
        out.dedup_by_key(|p| p.id);
        out.truncate(MAX_PROJECTILES);
        out
    }

    /// Ends the missiles of the blows and misses `events` tell: a replay tells when an attack was
    /// launched, and of its blow, but nothing of the flight between. A miss that names nobody was
    /// that of the missile nearest to the one it missed.
    pub(crate) fn land_attacks(&mut self, view: &mut WorldView, events: &mut Vec<EventKind>) {
        let mut landed = Vec::new();
        for index in 0..events.len() {
            let (shooter, struck) = match events[index] {
                EventKind::Damaged {
                    source: Some(source),
                    target,
                    inflictor: None,
                    ..
                } => (Some(source), target),
                EventKind::Missed { source, target } => (source, target),
                _ => continue,
            };
            let at = missile_at(view, shooter, struck).or_else(|| {
                let bodies = crate::convert::bodies::bodies_of(view, shooter?);
                bodies
                    .iter()
                    .find_map(|body| missile_at(view, Some(body.id), struck))
            });
            let Some(at) = at else {
                // Whom it killed is in the view no longer, and it was told to expire with that one.
                self.strike_with_ended(shooter, events);
                continue;
            };
            let missile = view.projectiles.remove(at);
            if let EventKind::Missed { source, .. } | EventKind::Damaged { source, .. } =
                &mut events[index]
            {
                *source = missile.source;
            }
            self.tracking_by_handle.retain(|_, p| p.id != missile.id);
            self.unhandled.retain(|p| p.id != missile.id);
            let target = view.unit(struck);
            landed.push(EventKind::ProjectileEnded {
                missile: missile.id,
                team: missile.team,
                at: missile.pos,
                target: target.map(|unit| unit.id),
                reason: FlightEnd::Impact,
                audience: Some(SceneAudience {
                    event: missile.seen_by.unwrap_or_default(),
                    source: SeenBy::default(),
                    target: target.and_then(|unit| unit.seen_by).unwrap_or_default(),
                    point: SeenBy::default(),
                    level: SeenBy::default(),
                }),
            });
        }
        events.append(&mut landed);
    }

    fn strike_with_ended(&self, shooter: Option<EntityId>, events: &mut [EventKind]) {
        let mut ended = self.ended_attacks.iter();
        let Some(&(struck_with, _)) = ended.find(|&&(_, by)| Some(by) == shooter) else {
            return;
        };
        for event in events {
            if let EventKind::ProjectileEnded {
                missile, reason, ..
            } = event
                && *missile == struck_with
            {
                *reason = FlightEnd::Impact;
            }
        }
    }

    /// Drains pending flight lifecycle events with visibility-scoped audiences.
    pub(crate) fn drain_events(
        &mut self,
        scene: &ProjectileScene<'_>,
        point_seen: &dyn Fn(Vec2) -> SeenBy,
        events: &mut Vec<EventKind>,
    ) {
        let resolve_unit = |handle| -> Option<(EntityId, SeenBy)> {
            let (unit, _) = scene.unit(handle)?;
            Some((
                unit.id,
                unit.seen_by.unwrap_or(SeenBy {
                    radiant: true,
                    dire: true,
                }),
            ))
        };
        let resolve_target = |handle, is_attack| -> Option<(EntityId, SeenBy)> {
            if let Some(unit) = resolve_unit(handle) {
                return Some(unit);
            }
            if is_attack && let Some(lid) = scene.loot(handle) {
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
            let src = resolve_unit(p.source_handle);
            let tgt = resolve_target(p.target_handle, p.is_attack);
            let speed_int = p.speed.clamp(0.0, 20_000.0) as i32;
            events.push(EventKind::ProjectileLaunched {
                missile: p.id,
                team: p.team,
                source: src.map(|(eid, _)| Box::new(eid)),
                target: tgt.map(|(eid, _)| Box::new(eid)),
                inflictor: p.inflictor,
                from,
                facing: p.facing(),
                speed: Fixed::from_int(speed_int),
                audience: Some(SceneAudience {
                    event: p.seen_by(point_seen(from)),
                    source: src.map_or(SeenBy::default(), |(_, s)| s),
                    target: tgt.map_or(SeenBy::default(), |(_, s)| s),
                    point: SeenBy::default(),
                    level: SeenBy::default(),
                }),
            });
        }

        self.ended_attacks.clear();
        for EndedProjectile { proj: p, reason } in self.pending_ended.drain(..) {
            let at = source2_to_projectile_vec2(p.x, p.y);
            if p.is_attack
                && let Some((shooter, _)) = resolve_unit(p.source_handle)
            {
                self.ended_attacks.push((p.id, shooter));
            }
            let tgt = resolve_target(p.target_handle, p.is_attack);
            events.push(EventKind::ProjectileEnded {
                missile: p.id,
                team: p.team,
                at,
                target: tgt.map(|(eid, _)| eid),
                reason,
                audience: Some(SceneAudience {
                    event: p.seen_by(point_seen(at)),
                    source: SeenBy::default(),
                    target: tgt.map_or(SeenBy::default(), |(_, s)| s),
                    point: SeenBy::default(),
                    level: SeenBy::default(),
                }),
            });
            let burst_on_the_ground = p.target_handle.is_none()
                && p.target_pos == Some((p.x, p.y))
                && matches!(p.inflictor, Some(Inflictor::Item(item))
                if dotaoss_core::item_def(item).is_some_and(|def| {
                    matches!(
                        def.effect,
                        dotaoss_core::UseSpec::Grenade(_)
                            | dotaoss_core::UseSpec::Bloodslinger(_)
                    )
                }));
            // The live server tells the landing of every spell that flew at a unit, and of no attack.
            let reached_its_unit = p.target_handle.is_some() && !p.is_attack;
            if reason == FlightEnd::Impact
                && (burst_on_the_ground || reached_its_unit)
                && let Some(inflictor) = p.inflictor
            {
                events.push(EventKind::Landed {
                    inflictor,
                    caster: resolve_unit(p.source_handle).map(|(id, _)| id),
                    at,
                    missile: Some(p.id),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{Angle, Attributes, Fixed, NeutralId, StatusFlags};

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
            attack_time: dotaoss_proto::GameSpan::from_millis(1500),
            attack_point: dotaoss_proto::GameSpan::from_millis(300),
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
            hidden_abilities: Vec::new(),
        }
    }

    #[test]
    fn dominated_neutral_attack_keeps_neutral_projectile_model() {
        let mut tracker = ProjectileTracker::new();
        // Seed an attack projectile from a dominated neutral creep (team = Radiant, neutral = Some).
        tracker.tracking_by_handle.insert(
            42,
            ActiveProjectile {
                id: EntityId::new(1, 1),
                x: 0.0,
                y: 0.0,
                vx: 0.0,
                vy: 0.0,
                ax: 0.0,
                ay: 0.0,
                speed: 900.0,
                linear: false,
                is_attack: true,
                remaining_dist: 0.0,
                launch_tick: Some(300),
                expire_secs: Some(100.0),
                team: Team::Radiant,
                source_handle: Some(Handle::new(77, 1)),
                target_handle: None,
                target_pos: Some((500.0, 0.0)),
                inflictor: None,
                model: None,
                disjointable: true,
                head_start: 0.0,
                waits_since: None,
            },
        );
        let eid = EntityId::new(77, 1);
        let units = vec![dummy_neutral_unit(eid, Team::Radiant)];
        let mut by_src = FxHashMap::default();
        by_src.insert(77u32, (eid, (0.0, 0.0), 0usize));
        let scene = ProjectileScene {
            units_by_src_idx: &by_src,
            units: &units,
            loot_by_src_idx: &FxHashMap::default(),
            is_active: &|_| true,
        };
        let views = tracker.step_and_project(300, 10.0, 1.0 / 30.0, &scene, &|_| SeenBy::default());
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].team, Team::Radiant);
        assert_eq!(
            views[0].model,
            units[0].neutral_creep.map(ProjectileModel::Neutral)
        );
    }

    #[test]
    fn linear_projectile_uses_point_seen_callback_for_fow() {
        let mut tracker = ProjectileTracker::new();
        tracker.linear_by_handle.insert(
            7,
            ActiveProjectile {
                id: EntityId::new(2, 1),
                x: 0.0,
                y: 0.0,
                vx: 300.0,
                vy: 0.0,
                ax: 0.0,
                ay: 0.0,
                speed: 300.0,
                linear: true,
                is_attack: false,
                remaining_dist: 1000.0,
                launch_tick: Some(300),
                expire_secs: Some(100.0),
                team: Team::Dire,
                source_handle: None,
                target_handle: None,
                target_pos: None,
                inflictor: None,
                model: None,
                disjointable: false,
                head_start: 0.0,
                waits_since: None,
            },
        );
        let units = Vec::new();
        let by_src = FxHashMap::default();
        let scene = ProjectileScene {
            units_by_src_idx: &by_src,
            units: &units,
            loot_by_src_idx: &FxHashMap::default(),
            is_active: &|_| true,
        };
        let hidden = tracker.step_and_project(300, 10.0, 1.0 / 30.0, &scene, &|_| SeenBy {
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
        let mut caster = dummy_neutral_unit(EntityId::new(10, 1), Team::Dire);
        caster.kind = UnitKind::Hero;
        caster.hero = Some(dotaoss_proto::HeroId::MIRANA);
        caster.neutral = None;
        caster.seen_by = Some(SeenBy {
            radiant: false,
            dire: true,
        });
        let mut ally_target = dummy_neutral_unit(EntityId::new(11, 1), Team::Radiant);
        ally_target.kind = UnitKind::Hero;
        ally_target.hero = Some(dotaoss_proto::HeroId::AXE);
        ally_target.neutral = None;
        ally_target.seen_by = Some(SeenBy {
            radiant: true,
            dire: true,
        });

        // Both tracking and linear share numeric handle 5; destroying linear 5 must not erase tracking 5.
        tracker.tracking_by_handle.insert(
            5,
            ActiveProjectile {
                id: EntityId::new(100_000, 1),
                x: 0.0,
                y: 0.0,
                vx: 0.0,
                vy: 0.0,
                ax: 0.0,
                ay: 0.0,
                speed: 900.0,
                linear: false,
                is_attack: false,
                remaining_dist: 0.0,
                launch_tick: Some(300),
                expire_secs: Some(100.0),
                team: Team::Dire,
                source_handle: Some(Handle::new(10, 1)),
                target_handle: Some(Handle::new(11, 1)),
                target_pos: Some((1500.0, 0.0)),
                inflictor: None,
                model: None,
                disjointable: true,
                head_start: 0.0,
                waits_since: None,
            },
        );
        tracker.linear_by_handle.insert(
            5,
            ActiveProjectile {
                id: EntityId::new(100_001, 1),
                x: 0.0,
                y: 0.0,
                vx: 850.0,
                vy: 0.0,
                ax: 0.0,
                ay: 0.0,
                speed: 850.0,
                linear: true,
                is_attack: false,
                remaining_dist: 3000.0,
                launch_tick: Some(300),
                expire_secs: Some(100.0),
                team: Team::Dire,
                source_handle: Some(Handle::new(10, 1)),
                target_handle: None,
                target_pos: None,
                inflictor: None,
                model: None,
                disjointable: false,
                head_start: 0.0,
                waits_since: None,
            },
        );

        let destroy_lin = dotadem::message::dota::DestroyLinearProjectile { handle: Some(5) };
        tracker.on_linear(
            &LinearProjectile::Destroy(destroy_lin),
            300,
            &|_| None,
            &|_| None,
            &|_, _, _| None,
        );
        assert!(tracker.linear_by_handle.is_empty());
        assert_eq!(tracker.tracking_by_handle.len(), 1);

        let units = vec![caster, ally_target];
        let mut by_src = FxHashMap::default();
        by_src.insert(10u32, (units[0].id, (0.0, 0.0), 0usize));
        by_src.insert(11u32, (units[1].id, (1500.0, 0.0), 1usize));
        let scene = ProjectileScene {
            units_by_src_idx: &by_src,
            units: &units,
            loot_by_src_idx: &FxHashMap::default(),
            is_active: &|_| true,
        };

        let views = tracker.step_and_project(300, 10.0, 1.0 / 30.0, &scene, &|_| SeenBy {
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
            dotaoss_core::ability_def(liquid_courage).is_some_and(|def| def.passive),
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
            300,
            &|handle| match handle.index() {
                10 => Some(((0.0, 0.0), Team::Radiant)),
                11 => Some(((500.0, 0.0), Team::Radiant)),
                _ => None,
            },
            &|_, _| None,
            &|raw| (raw == valid_ability_handle).then_some(Inflictor::Ability(liquid_courage)),
            &|_, _, _| panic!("explicit Source 2 ability must not fall back to recent casts"),
        );
        let proj = tracker.tracking_by_handle.get(&77).expect("inserted");
        assert_eq!(proj.inflictor, Some(Inflictor::Ability(liquid_courage)));
    }

    #[test]
    fn a_spell_is_of_whoever_cast_it_wherever_it_flies_from() {
        let (echo, struck, caster) = (Handle::new(20, 1), Handle::new(10, 1), Handle::new(12, 1));
        let launched = |is_attack| {
            let mut tracker = ProjectileTracker::new();
            let mut p = Projectile::decode(&[]).expect("empty projectile");
            p.source = Some(struck.raw());
            p.target = Some(11);
            p.is_attack = Some(is_attack);
            p.handle = Some(77);
            p.ability = Some(echo.raw());
            tracker.on_tracking(
                &TrackingProjectile::Entity(p),
                300,
                &|handle| match handle {
                    _ if handle == struck => Some(((500.0, 0.0), Team::Dire)),
                    _ if handle == caster => Some(((0.0, 0.0), Team::Radiant)),
                    _ => None,
                },
                &|held, _| (held == echo).then_some(caster),
                &|_| Some(Inflictor::Ability(dotaoss_proto::AbilityId::ECHO_SLAM)),
                &|_, _, _| None,
            );
            let proj = tracker.tracking_by_handle.remove(&77).expect("launched");
            (proj.x, proj.source_handle, proj.team)
        };
        assert_eq!(launched(false), (500.0, Some(caster), Team::Radiant));
        assert_eq!(launched(true), (500.0, Some(struck), Team::Dire));
    }

    #[test]
    fn a_missile_from_a_place_is_told_of_a_shooter_and_of_no_one_is_not() {
        let launched_by = |source| {
            let mut tracker = ProjectileTracker::new();
            let mut p = ProjectileLoc::decode(&[]).expect("empty projectile");
            p.source = source;
            p.target = Some(11);
            p.move_speed = Some(900);
            p.handle = Some(77);
            tracker.on_tracking(
                &TrackingProjectile::Location(p),
                300,
                &|_| Some(((0.0, 0.0), Team::Radiant)),
                &|_, _| None,
                &|_| None,
                &|_, _, _| None,
            );
            tracker.tracking_by_handle.len()
        };
        assert_eq!(launched_by(Some(10)), 1);
        assert_eq!(launched_by(None), 0, "a glaive between two whom it strikes");
    }

    const SHOOTER: EntityId = EntityId::new(10, 1);
    const TARGET: EntityId = EntityId::new(11, 1);

    fn shot(index: u32, x: f64) -> ActiveProjectile {
        ActiveProjectile {
            id: EntityId::new(PROJECTILE_IDX_BASE + index, 1),
            x,
            y: 0.0,
            vx: 0.0,
            vy: 0.0,
            ax: 0.0,
            ay: 0.0,
            speed: 900.0,
            linear: false,
            is_attack: true,
            remaining_dist: 0.0,
            launch_tick: Some(100),
            expire_secs: None,
            team: Team::Radiant,
            source_handle: Some(Handle::new(10, 1)),
            target_handle: Some(Handle::new(11, 1)),
            target_pos: None,
            inflictor: None,
            model: None,
            disjointable: true,
            head_start: 0.0,
            waits_since: None,
        }
    }

    fn unit(id: EntityId, kind: UnitKind, team: Team) -> UnitView {
        UnitView {
            kind,
            ..dummy_neutral_unit(id, team)
        }
    }

    /// The tracker and the view of a tick with these shots in flight, the shooter at the middle of
    /// the map and its target 600 units away.
    fn in_flight(shots: Vec<ActiveProjectile>) -> (ProjectileTracker, WorldView) {
        let mut target = unit(TARGET, UnitKind::Hero, Team::Dire);
        target.pos = source2_to_projectile_vec2(600.0, 0.0);
        let told = |shot: &ActiveProjectile| ProjectileView {
            id: shot.id,
            pos: source2_to_projectile_vec2(shot.x, shot.y),
            facing: Angle::default(),
            team: shot.team,
            source: Some(SHOOTER),
            target: Some(TARGET),
            inflictor: None,
            seen_by: None,
            model: None,
            disjointable: true,
            homing: true,
        };
        let view = WorldView {
            units: vec![unit(SHOOTER, UnitKind::Hero, Team::Radiant), target],
            projectiles: shots.iter().map(told).collect(),
            ..WorldView::default()
        };
        let tracker = ProjectileTracker {
            unhandled: shots,
            ..ProjectileTracker::new()
        };
        (tracker, view)
    }

    fn told_to_end(events: &[EventKind]) -> Vec<(EntityId, FlightEnd)> {
        let ends = events.iter().filter_map(|event| match event {
            EventKind::ProjectileEnded {
                missile, reason, ..
            } => Some((*missile, *reason)),
            _ => None,
        });
        ends.collect()
    }

    #[test]
    fn a_spell_that_reaches_its_unit_lands_and_an_attack_or_a_lost_one_does_not() {
        let bolt = Inflictor::Ability(dotaoss_proto::AbilityId::MAGIC_MISSILE);
        let spell = |index| ActiveProjectile {
            is_attack: false,
            inflictor: Some(bolt),
            ..shot(index, 600.0)
        };
        let landed_id = spell(1).id;
        let ended = |proj, reason| EndedProjectile { proj, reason };
        let mut tracker = ProjectileTracker {
            pending_ended: vec![
                ended(spell(1), FlightEnd::Impact),
                ended(spell(2), FlightEnd::Expired),
                ended(shot(3, 600.0), FlightEnd::Impact),
            ],
            ..ProjectileTracker::new()
        };
        let units = [unit(SHOOTER, UnitKind::Hero, Team::Radiant)];
        let by_index = FxHashMap::from_iter([(10, (SHOOTER, (0.0, 0.0), 0))]);
        let scene = ProjectileScene {
            units_by_src_idx: &by_index,
            units: &units,
            loot_by_src_idx: &FxHashMap::default(),
            is_active: &|_| true,
        };
        let mut events = Vec::new();
        tracker.drain_events(&scene, &|_| SeenBy::default(), &mut events);
        events.retain(|event| matches!(event, EventKind::Landed { .. }));
        assert_eq!(
            events,
            [EventKind::Landed {
                inflictor: bolt,
                caster: Some(SHOOTER),
                at: source2_to_projectile_vec2(600.0, 0.0),
                missile: Some(landed_id),
            }]
        );
    }

    #[test]
    fn a_blow_ends_the_missile_that_was_launched_first() {
        let (first, second) = (shot(1, 450.0), shot(2, 300.0));
        let ids = (first.id, second.id);
        let (mut tracker, mut view) = in_flight(vec![first, second]);
        let mut events = vec![EventKind::Damaged {
            source: Some(SHOOTER),
            target: TARGET,
            amount: 50,
            kind: dotaoss_proto::DamageKind::Physical,
            inflictor: None,
            removal: false,
            critical: false,
        }];
        tracker.land_attacks(&mut view, &mut events);
        assert_eq!(told_to_end(&events), [(ids.0, FlightEnd::Impact)]);
        let left: Vec<EntityId> = view.projectiles.iter().map(|missile| missile.id).collect();
        assert_eq!(left, [ids.1]);
        assert_eq!(tracker.unhandled.len(), 1);
    }

    #[test]
    fn a_miss_is_of_who_shot_the_missile_that_came_in() {
        let near = shot(1, 550.0);
        let id = near.id;
        let (mut tracker, mut view) = in_flight(vec![near]);
        let miss = |source| EventKind::Missed {
            source,
            target: TARGET,
        };
        let mut events = vec![miss(None)];
        tracker.land_attacks(&mut view, &mut events);
        assert_eq!(events[0], miss(Some(SHOOTER)));
        assert_eq!(told_to_end(&events), [(id, FlightEnd::Impact)]);
        // One that has far to fly yet was not it.
        let (mut tracker, mut view) = in_flight(vec![shot(2, 0.0)]);
        let mut events = vec![miss(None)];
        tracker.land_attacks(&mut view, &mut events);
        assert_eq!(events, [miss(None)]);
    }

    /// The ticks a shot of `source` takes to end, `distance` from the target it flies at.
    #[allow(clippy::float_arithmetic, reason = "a tick of the clock of the match")]
    fn ticks_of_flight(source: UnitKind, target: UnitKind, distance: f64) -> u32 {
        let units = [
            unit(SHOOTER, source, Team::Radiant),
            unit(TARGET, target, Team::Dire),
        ];
        let by_index = FxHashMap::from_iter([
            (10, (SHOOTER, (0.0, 0.0), 0)),
            (11, (TARGET, (distance, 0.0), 1)),
        ]);
        let scene = ProjectileScene {
            units_by_src_idx: &by_index,
            units: &units,
            loot_by_src_idx: &FxHashMap::default(),
            is_active: &|_| true,
        };
        let mut shot = shot(1, 0.0);
        let mut tick = 100;
        while shot
            .advance(tick, tick as f32 / 30.0, 1.0 / 30.0, &scene)
            .is_none()
        {
            tick += 1;
            assert!(tick < 200, "the shot never ends");
        }
        tick - 100
    }

    #[test]
    fn a_missile_waits_at_its_target_for_a_blow_the_replay_tells() {
        // At 900 a second it takes 20 ticks.
        let (creep, hero) = (UnitKind::CreepMelee, UnitKind::Hero);
        assert_eq!(ticks_of_flight(creep, creep, 600.0), 20);
        assert_eq!(ticks_of_flight(hero, creep, 600.0), 20 + BLOW_WAIT_TICKS);
        assert_eq!(
            ticks_of_flight(creep, UnitKind::Tower, 600.0),
            20 + BLOW_WAIT_TICKS
        );
    }

    #[test]
    fn a_ranged_creeps_missile_leaves_ahead_of_it() {
        let (ranged, melee) = (UnitKind::CreepRanged, UnitKind::CreepMelee);
        assert_eq!(ticks_of_flight(ranged, melee, 125.0 + 600.0), 20);
        assert_eq!(ticks_of_flight(ranged, melee, 100.0), 0);
    }

    #[test]
    fn projectile_projection_and_expiry_events_emit_in_deterministic_handle_order() {
        let make_linear = |id_idx: u32, expire_secs: f32| ActiveProjectile {
            id: EntityId::new(PROJECTILE_IDX_BASE + id_idx, 1),
            x: 0.0,
            y: 0.0,
            vx: 400.0,
            vy: 0.0,
            ax: 0.0,
            ay: 0.0,
            speed: 400.0,
            linear: true,
            is_attack: false,
            remaining_dist: 1200.0,
            launch_tick: None,
            expire_secs: Some(expire_secs),
            team: Team::Radiant,
            source_handle: None,
            target_handle: None,
            target_pos: None,
            inflictor: None,
            model: None,
            disjointable: false,
            head_start: 0.0,
            waits_since: None,
        };

        let make_tracking = |id_idx: u32, expire_secs: f32| ActiveProjectile {
            id: EntityId::new(PROJECTILE_IDX_BASE + id_idx, 1),
            x: 0.0,
            y: 0.0,
            vx: 0.0,
            vy: 0.0,
            ax: 0.0,
            ay: 0.0,
            speed: 900.0,
            linear: false,
            is_attack: false,
            remaining_dist: 0.0,
            launch_tick: None,
            expire_secs: Some(expire_secs),
            team: Team::Dire,
            source_handle: None,
            target_handle: None,
            target_pos: Some((1500.0, 0.0)),
            inflictor: None,
            model: None,
            disjointable: true,
            head_start: 0.0,
            waits_since: None,
        };

        let run = |tracking_order: &[(i32, u32, f32)], linear_order: &[(i32, u32, f32)]| {
            let mut tracker = ProjectileTracker::new();
            for &(handle, id_idx, expire_secs) in tracking_order {
                tracker
                    .tracking_by_handle
                    .insert(handle, make_tracking(id_idx, expire_secs));
            }
            for &(handle, id_idx, expire_secs) in linear_order {
                tracker
                    .linear_by_handle
                    .insert(handle, make_linear(id_idx, expire_secs));
            }
            let units = Vec::new();
            let by_src = FxHashMap::default();
            let scene = ProjectileScene {
                units_by_src_idx: &by_src,
                units: &units,
                loot_by_src_idx: &FxHashMap::default(),
                is_active: &|_| true,
            };
            let views = tracker.step_and_project(300, 10.0, 1.0 / 30.0, &scene, &|_| SeenBy {
                radiant: true,
                dire: true,
            });
            let mut events = Vec::new();
            tracker.drain_events(
                &scene,
                &|_| SeenBy {
                    radiant: true,
                    dire: true,
                },
                &mut events,
            );
            (views, events)
        };

        let sorted_tracking = [(10, 1, 5.0), (20, 2, 20.0), (30, 3, 5.0)];
        let scrambled_tracking = [(30, 3, 5.0), (10, 1, 5.0), (20, 2, 20.0)];
        let sorted_linear = [(5, 11, 5.0), (15, 12, 20.0), (25, 13, 5.0), (35, 14, 20.0)];
        let scrambled_linear = [(25, 13, 5.0), (35, 14, 20.0), (5, 11, 5.0), (15, 12, 20.0)];

        let (views_sorted, events_sorted) = run(&sorted_tracking, &sorted_linear);
        let (views_scrambled, events_scrambled) = run(&scrambled_tracking, &scrambled_linear);

        assert_eq!(views_sorted, views_scrambled);
        assert_eq!(events_sorted, events_scrambled);

        let ended_ids: Vec<EntityId> = events_scrambled
            .iter()
            .filter_map(|event| match *event {
                EventKind::ProjectileEnded { missile, .. } => Some(missile),
                _ => None,
            })
            .collect();
        // Expiring tracking handles (10 -> id 1, 30 -> id 3) precede expiring linear handles
        // (5 -> id 11, 25 -> id 13), each in ascending handle order regardless of insertion order.
        assert_eq!(
            ended_ids,
            vec![
                EntityId::new(PROJECTILE_IDX_BASE + 1, 1),
                EntityId::new(PROJECTILE_IDX_BASE + 3, 1),
                EntityId::new(PROJECTILE_IDX_BASE + 11, 1),
                EntityId::new(PROJECTILE_IDX_BASE + 13, 1),
            ]
        );
    }
}

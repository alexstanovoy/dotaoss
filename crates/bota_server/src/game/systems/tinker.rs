//! Tinker (`npc_dota_hero_tinker`) abilities (Dota 7.42): Laser, March of the Machines,
//! Deploy Turrets, Warp Flare (Shard), Keen Conveyance (linked to Rearm), Rearm, and Eureka!
//! (Innate item CDR).

use bota_core::heroes::tinker::TURRET_UNITS;
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, Scroll, StatDelta, UnitTargets,
    clamp_to_map, point_along, rules,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, RelocationCause,
    Target, Team, UnitKind, Vec2,
};

use super::ground_wave::unit_dir_milli;
use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::{
    Allegiance, Pierce, Radius, RemovalReason, StatBonus, TrackingPayload, TrackingProjectile,
    World, wire_id,
};
use bota_core::heroes::tinker::data::{
    TINKER_DEPLOY_TURRETS_V, TINKER_EUREKA_V, TINKER_KEEN_TELEPORT_V, TINKER_LASER_V,
    TINKER_MARCH_OF_THE_MACHINES_V, TINKER_WARP_GRENADE_V,
};

/// Hard per-owner cap on active March of the Machines spawner zones.
pub(crate) const MAX_MARCH_ZONES_PER_OWNER: usize = 6;
const MARCH_RATE: usize = TINKER_MARCH_OF_THE_MACHINES_V
    .machines_per_sec
    .first()
    .int() as usize;
const MARCH_DISTANCE: Fixed = rules::units(TINKER_MARCH_OF_THE_MACHINES_V.distance.first().int());
const MARCH_STEP: Fixed = Fixed::from_ratio(
    TINKER_MARCH_OF_THE_MACHINES_V.speed.first().int(),
    rules::TICKS_PER_SECOND as i32,
);
const MARCH_FLIGHT_TICKS: usize = (MARCH_DISTANCE.raw as usize).div_ceil(MARCH_STEP.raw as usize);
/// Bound the bots concurrently in flight, including waves that overlap after Rearm.
pub(crate) const MAX_MARCH_BOTS_PER_OWNER: usize = MAX_MARCH_ZONES_PER_OWNER
    * (MARCH_RATE * MARCH_FLIGHT_TICKS).div_ceil(rules::TICKS_PER_SECOND as usize);
/// Hard per-owner cap on pending Deploy Turrets drops.
const MAX_TURRET_DROPS_PER_OWNER: usize = 4;
/// Hard per-owner cap on active deployed Turrets.
pub(crate) const MAX_TURRETS_PER_OWNER: usize = 12;
/// Hard per-owner cap on active Turret missiles in flight.
pub(crate) const MAX_TURRET_MISSILES_PER_OWNER: usize = 32;
/// Scepter Shrink Ray debuff duration (15s = 450 ticks).
const SHRINK_RAY_DURATION_TICKS: u32 = 15 * rules::TICKS_PER_SECOND;
/// Max stacks for Scepter Shrink Ray.
const SHRINK_RAY_MAX_STACKS: u16 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MarchZone {
    pub owner: Entity,
    pub origin: Vec2,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub ticks_left: u16,
    pub spawn_accum: u16,
    pub level: u8,
    pub scepter: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MarchBot {
    pub owner: Entity,
    pub pos: Vec2,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub dist_left: Fixed,
    pub damage: i32,
    /// What the bot touches, and mends with Scepter. As the splash, Build 6997 lets no AoE bonus
    /// widen it: of March's radii only the area its bots set out over is
    /// `affected_by_aoe_increase`.
    pub collision_r: i32,
    pub splash_r: i32,
    pub heal_per_sec: i32,
    pub heal_ticks: u16,
}
#[derive(Clone, Copy)]
struct TurretDrop {
    pub owner: Entity,
    pub pos: Vec2,
    pub level: u8,
    pub scepter: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeployedTurret {
    pub unit: Entity,
    pub owner: Entity,
    pub level: u8,
    pub scepter: bool,
    pub fire_cd: u16,
    pub activates_at: u32,
    /// The hero it keeps firing at while that hero stays in its range and in sight.
    pub held: Option<Entity>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TurretMissile {
    pub owner: Entity,
    pub pos: Vec2,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub speed_per_tick: i32,
    pub dist_left: i32,
    pub damage: i32,
    pub splash_pct: i32,
    pub splash_r: i32,
    pub width: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct WarpFlare {
    origin: Vec2,
    range: i32,
    level: u8,
    damage: i32,
    amp: i32,
    duration: u32,
    reflected: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct KeenTeleportChannel {
    pub caster: Entity,
    pub target_unit: Entity,
    pub offset: Option<Vec2>,
}
/// Match-scoped deterministic runtime state for Tinker; emits 0 bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct TinkerState {
    pub march_zones: Vec<MarchZone>,
    pub march_bots: Vec<MarchBot>,
    pub turrets: Vec<DeployedTurret>,
    pub turret_missiles: Vec<TurretMissile>,
    pub keen_teleports: Vec<KeenTeleportChannel>,
}

impl TinkerState {
    pub fn is_idle(&self) -> bool {
        let Self {
            march_zones,
            march_bots,
            turrets,
            turret_missiles,
            keen_teleports,
        } = self;
        march_zones.is_empty()
            && march_bots.is_empty()
            && turrets.is_empty()
            && turret_missiles.is_empty()
            && keen_teleports.is_empty()
    }
}

impl StateHash for TinkerState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.march_zones.is_empty() {
            fnv.u8(0x51);
            self.march_zones.state_hash(fnv);
        }
        if !self.march_bots.is_empty() {
            fnv.u8(0x52);
            self.march_bots.state_hash(fnv);
        }
        if !self.turrets.is_empty() {
            fnv.u8(0x54);
            self.turrets.state_hash(fnv);
        }
        if !self.turret_missiles.is_empty() {
            fnv.u8(0x55);
            self.turret_missiles.state_hash(fnv);
        }
        if !self.keen_teleports.is_empty() {
            fnv.u8(0x56);
            self.keen_teleports.state_hash(fnv);
        }
    }
}

// Warp Flare's tracking speed is not declared in its ability values (Dota 7.42a: 1900 u/s).
const WARP_FLARE_PROJECTILE_SPEED: i32 = 1900;

fn keen_scroll() -> Scroll {
    Scroll {
        min_distance: TINKER_KEEN_TELEPORT_V.minimun_distance.first().int(),
        max_distance: TINKER_KEEN_TELEPORT_V.maximum_distance.first().int(),
        sight_radius: TINKER_KEEN_TELEPORT_V.vision_radius.first().int(),
    }
}

impl World {
    /// Innate — Eureka!: returns item cooldown reduction percentage (0..=60%) scaling with
    /// Intelligence (respects Break and illusions; AD-ready).
    pub(crate) fn eureka_item_cdr_pct(&self, entity: Entity) -> i32 {
        if self.carried_level(entity, Ab::EUREKA) == 0
            || self.broken(entity)
            || self.wears_illusion(entity)
        {
            return 0;
        }
        let int = self
            .stats
            .get(entity)
            .map_or(0, |s| s.attributes.intelligence.to_int().max(0));
        let per = TINKER_EUREKA_V.int_per_one_cdr.first().int().max(1);
        let cap = TINKER_EUREKA_V.max_cdr.first().int().clamp(0, 99);
        (int / per).min(cap)
    }

    /// Q — Laser: Pure damage + 100% Blind; Scepter adds stacking Shrink Ray (-9% max/current HP);
    /// L25R adds 300 AoE splash. Single Linken's/Lotus reflection via `BlockTiming::Cast`.
    pub(crate) fn cast_laser(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::LASER, target, None, false) else {
            return false;
        };
        if self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, uc.target, Ab::LASER, true)
        {
            return true;
        }
        let dmg = self.lv_int(caster, &TINKER_LASER_V.laser_damage, level);
        let blind_ticks = self.lv_ticks(caster, &TINKER_LASER_V.duration, level);
        let miss = self.lv_int(caster, &TINKER_LASER_V.miss_rate, level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Pure);

        self.apply_laser_hit(caster, uc.target, dmg, miss, blind_ticks, amp);
        self.apply_shrink_ray(caster, uc.target, level);

        let aoe = self.lv_int(caster, &TINKER_LASER_V.radius_explosion, level);
        if aoe > 0 {
            let splash_pct = self.lv_int(caster, &TINKER_LASER_V.splash_pct, level);
            let splash_dmg = dmg * splash_pct / 100;
            for enemy in self.enemy_area_targets(caster, uc.to, crate::game::Radius::aoe(aoe), true)
            {
                if enemy != uc.target {
                    self.apply_laser_hit(caster, enemy, splash_dmg, miss, blind_ticks, amp);
                }
            }
        }
        true
    }

    fn apply_laser_hit(
        &mut self,
        caster: Entity,
        victim: Entity,
        hit_dmg: i32,
        miss: i32,
        blind_ticks: u32,
        amp: i32,
    ) {
        self.push_spell_hit(Some(caster), Ab::LASER, victim, hit_dmg, Dk::Pure, amp);
        self.apply_ability_stat_mod(
            victim,
            Mk::stat_mod(
                Ef::TINKER_LASER_BLIND,
                StatDelta {
                    evasion_pct: -(miss as i16),
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            ),
            Some(caster),
            Ab::LASER,
            Some(blind_ticks),
        );
    }

    fn apply_shrink_ray(&mut self, caster: Entity, target: Entity, level: usize) {
        let shrink_pct = self.lv_int(caster, &TINKER_LASER_V.scepter_reduction_pct, level);
        if shrink_pct <= 0 {
            return;
        }
        self.add_modifier_stacks(
            target,
            Some(caster),
            Some(Inflictor::Ability(Ab::LASER)),
            Ef::TINKER_SHRINK_RAY,
            CoreDispel::Basic,
            1,
            SHRINK_RAY_MAX_STACKS,
            StatDelta::ZERO,
            Some(SHRINK_RAY_DURATION_TICKS),
        );
    }

    /// W — March of the Machines: spawns bounded waves of clockwork bots dealing Magical damage
    /// (and with Scepter, applying Repair Bots HoT to allied heroes).
    pub(crate) fn cast_march_of_the_machines(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((origin, aim, _)) =
            self.validate_point_cast(caster, Ab::MARCH_OF_THE_MACHINES, target, None)
        else {
            return false;
        };
        let owned = self
            .tinker
            .march_zones
            .iter()
            .filter(|z| z.owner == caster)
            .count();
        if owned >= MAX_MARCH_ZONES_PER_OWNER
            && let Some(idx) = self
                .tinker
                .march_zones
                .iter()
                .position(|z| z.owner == caster)
        {
            self.tinker.march_zones.remove(idx);
        }
        let facing = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let (dx, dy, _) = unit_dir_milli(origin, aim, facing);
        let dur = self
            .lv_ticks(caster, &TINKER_MARCH_OF_THE_MACHINES_V.duration, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        self.tinker.march_zones.push(MarchZone {
            owner: caster,
            origin,
            dir_x_milli: dx as i16,
            dir_y_milli: dy as i16,
            ticks_left: dur,
            spawn_accum: 0,
            level: level as u8,
            scepter: self.has_scepter(caster),
        });
        true
    }

    /// E — Deploy Turrets: after `drop_delay`, impacts AoE (Magical damage + knockback, pushing
    /// caster further if hit) and deploys 3 missile-firing turrets.
    pub(crate) fn cast_deploy_turrets(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((_, aim, side)) =
            self.validate_point_cast(caster, Ab::DEPLOY_TURRETS, target, None)
        else {
            return false;
        };
        self.owned_effects.records.ground_zones.trim_matches(
            MAX_TURRET_DROPS_PER_OWNER - 1,
            |zone| {
                zone.owner == caster && zone.ability == Ab::DEPLOY_TURRETS && zone.impact.is_some()
            },
        );
        let delay = self
            .lv_ticks(caster, &TINKER_DEPLOY_TURRETS_V.drop_delay, level)
            .max(1);
        let radius = self.lv_int(caster, &TINKER_DEPLOY_TURRETS_V.drop_aoe_radius, level);
        let scepter = self.has_scepter(caster);
        self.spawn_ground_zone(crate::game::GroundZone {
            fells_trees: true,
            ..crate::game::GroundZone::new(
                caster,
                side,
                Ab::DEPLOY_TURRETS,
                clamp_to_map(aim),
                radius,
                delay,
            )
            .with_impact(
                self.tick,
                crate::game::GroundImpactPayload::Turret {
                    level: level as u8,
                    scepter,
                },
            )
        });
        true
    }

    /// D (Shard) — Warp Flare: deals Magical damage, teleports target away (further when closer),
    /// slows MS, and reduces target's cast & attack range by 40% for 3s.
    pub(crate) fn cast_warp_grenade(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::WARP_GRENADE, target, None, false)
        else {
            return false;
        };
        let range = self.ability_cast_range(caster, Ab::WARP_GRENADE, (level + 1) as u8, false);
        let warp = WarpFlare {
            origin: uc.from,
            range: self.reach_of(caster, range),
            level: level as u8,
            damage: self.lv_int(caster, &TINKER_WARP_GRENADE_V.damage, level),
            amp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
            duration: self.lv_ticks(caster, &TINKER_WARP_GRENADE_V.debuff_duration, level),
            reflected: self.item_wave_c.reflecting,
        };
        self.spawn_tracking_projectile(
            uc.from,
            uc.side,
            TrackingProjectile {
                owner: caster,
                target: uc.target,
                last_pos: uc.to,
                speed: WARP_FLARE_PROJECTILE_SPEED,
                disjointable: true,
                payload: TrackingPayload::WarpFlare(warp),
            },
        );
        true
    }

    pub(super) fn warp_flare_impact(
        &mut self,
        missile: Entity,
        projectile: TrackingProjectile,
        warp: WarpFlare,
    ) {
        let TrackingProjectile {
            owner,
            target,
            last_pos,
            ..
        } = projectile;
        if !warp.reflected && self.alive(owner) {
            self.reflect_ability_if_echo_shell(
                owner,
                Ab::WARP_GRENADE,
                warp.level + 1,
                Target::Unit(wire_id(target)),
            );
        }
        if !self.resolve_unit_spell_target(owner, target, Ab::WARP_GRENADE, true) {
            return;
        }
        self.emit_projectile_landed(
            missile,
            Inflictor::Ability(Ab::WARP_GRENADE),
            owner,
            target,
            last_pos,
        );
        self.push_spell_hit(
            Some(owner),
            Ab::WARP_GRENADE,
            target,
            warp.damage,
            Dk::Magical,
            warp.amp,
        );
        if !self.blocks_instant_effect(target, false)
            && !self.is_spell_blocked(target, false)
            && !self
                .stats
                .get(target)
                .is_some_and(|stats| stats.forced_move_immune)
        {
            self.displace_warp_target(target, last_pos, warp);
        }
        self.apply_warp_debuff(owner, target, warp);
    }

    fn apply_warp_debuff(&mut self, owner: Entity, target: Entity, warp: WarpFlare) {
        let slow = self.lv_int(
            owner,
            &TINKER_WARP_GRENADE_V.movement_slow_pct,
            usize::from(warp.level),
        );
        self.apply_ability_stat_mod(
            target,
            Mk::stat_mod(
                Ef::TINKER_WARP_GRENADE,
                StatDelta {
                    move_speed_pct: -(slow as i16),
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            ),
            Some(owner),
            Ab::WARP_GRENADE,
            Some(warp.duration),
        );
    }

    fn displace_warp_target(&mut self, target: Entity, at: Vec2, warp: WarpFlare) {
        let factor = TINKER_WARP_GRENADE_V.warp_distance_factor.first().0;
        let max = TINKER_WARP_GRENADE_V.max_distance.first().int();
        let distance = warp.origin.distance_squared(at).isqrt();
        let remaining = i64::from(rules::units(warp.range).raw) - distance;
        let raw = (remaining.max(0) * i64::from(factor) / 1000)
            .min(i64::from(rules::units(max).raw)) as i32;
        if raw == 0 {
            return;
        }
        let destination = point_along(
            warp.origin,
            at,
            Fixed {
                raw: (distance as i32).saturating_add(raw),
            },
        );
        let landed = self.resolve_landing_for(target, destination).at;
        self.place_unit(target, landed, RelocationCause::Forced);
        self.forget_walk(target);
    }

    fn eligible_keen_tp_target(
        &self,
        caster: Entity,
        side: Team,
        level: usize,
        candidate: Entity,
    ) -> bool {
        if candidate == caster || !self.alive(candidate) || self.team.get(candidate) != Some(&side)
        {
            return false;
        }
        self.kind.get(candidate).is_some_and(|&kind| {
            bota_core::heroes::tinker::keen_destination_kind(kind, (level + 1) as u8)
                && (kind != UnitKind::Hero || !self.blocks_ally_targeting(candidate))
        })
    }

    pub(crate) fn keen_cast_has_destination(
        &self,
        caster: Entity,
        level: u8,
        target: Target,
    ) -> bool {
        let Some((side, _, aim)) =
            self.keen_anchor_and_aim(caster, usize::from(level.saturating_sub(1)), target)
        else {
            return false;
        };
        self.open_landing_known(side, caster, aim).is_some()
    }

    fn keen_destination(
        &self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<(Entity, Vec2)> {
        let (_, anchor, aim) = self.keen_anchor_and_aim(caster, level, target)?;
        self.open_landing_for(caster, aim)
            .map(|landing| (anchor, landing))
    }

    fn keen_anchor_and_aim(
        &self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<(Team, Entity, Vec2)> {
        let side = *self.team.get(caster)?;
        let eligible = |unit| self.eligible_keen_tp_target(caster, side, level, unit);
        let (anchor, clicked) = self.teleport_anchor(target, eligible)?;
        let scroll = keen_scroll();
        let aim = self.teleport_aim(
            caster,
            anchor,
            clicked,
            scroll.min_distance,
            scroll.max_distance,
        )?;
        Some((side, anchor, aim))
    }

    pub(crate) fn keen_teleport_begins(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        if !self.alive(caster) || self.rooted(caster) || self.leashed(caster) {
            return false;
        }
        let Some((anchor, landing)) = self.keen_destination(caster, level, target) else {
            return false;
        };
        let Some(at) = self.pos(anchor) else {
            return false;
        };
        let duration = self.keen_channel_ticks_for(caster, anchor, level);
        if !self.begin_teleport_at(
            caster,
            anchor,
            landing,
            duration,
            keen_scroll().sight_radius,
        ) {
            return false;
        }
        self.tinker
            .keen_teleports
            .retain(|channel| channel.caster != caster);
        self.tinker.keen_teleports.push(KeenTeleportChannel {
            caster,
            target_unit: anchor,
            offset: matches!(target, Target::Unit(_)).then_some(landing - at),
        });
        true
    }

    fn keen_channel_ticks_for(&self, caster: Entity, anchor: Entity, level: usize) -> u32 {
        let channel_time = if self.kind.get(anchor) == Some(&UnitKind::Outpost) {
            &TINKER_KEEN_TELEPORT_V.outpost_channel_time
        } else {
            &TINKER_KEEN_TELEPORT_V.ability_channel_time
        };
        self.lv_ticks(caster, channel_time, level)
    }

    pub(super) fn keen_channel_ticks(&self, caster: Entity, base: u32) -> u32 {
        self.teleport_of(caster)
            .filter(|teleport| teleport.live)
            .map_or(base, |teleport| {
                teleport.lands.saturating_sub(teleport.started)
            })
    }

    pub(crate) fn keen_teleport_holds(&mut self, caster: Entity, _target: Target) -> bool {
        if !self.teleport_holds(caster) {
            return false;
        }
        let Some(channel) = self
            .tinker
            .keen_teleports
            .iter()
            .find(|channel| channel.caster == caster)
        else {
            return false;
        };
        let Some(offset) = channel.offset else {
            return true;
        };
        let Some(at) = self.pos(channel.target_unit) else {
            return false;
        };
        let landing = clamp_to_map(at + offset);
        if let Some(teleport) = self.teleport_mut(caster) {
            teleport.landing = landing;
        }
        true
    }

    pub(crate) fn keen_teleport_cancels(&mut self, caster: Entity, _target: Target) {
        self.tinker
            .keen_teleports
            .retain(|channel| channel.caster != caster);
        self.break_teleport(caster);
    }

    pub(crate) fn keen_teleport_completes(&mut self, caster: Entity, target: Target) {
        if self.keen_teleport_holds(caster, target)
            && let Some(teleport) = self.teleport_of(caster)
        {
            self.finish_teleport_at(caster, teleport.landing);
        } else {
            self.break_teleport(caster);
        }
        self.tinker
            .keen_teleports
            .retain(|channel| channel.caster != caster);
    }

    /// R — Rearm: channels and on full completion refreshes all other ability cooldowns (NOT items).
    pub(crate) fn rearm_begins(&mut self, caster: Entity, _level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        self.apply_ability_mod(
            caster,
            Mk::state(Ef::TINKER_REARM, ModFlags::NONE),
            Some(caster),
            Ab::REARM,
            None,
        );
        true
    }

    pub(crate) fn rearm_holds(&mut self, caster: Entity, _target: Target) -> bool {
        self.alive(caster)
    }

    pub(crate) fn rearm_cancels(&mut self, caster: Entity, _target: Target) {
        self.remove_modifiers_where(caster, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::TINKER_REARM
        });
    }

    pub(crate) fn rearm_completes(&mut self, caster: Entity, _target: Target) {
        self.remove_modifiers_where(caster, RemovalReason::Expired, |h| {
            h.kind.effect_id() == Ef::TINKER_REARM
        });
        if !self.alive(caster) {
            return;
        }
        self.refresh_allowed_cooldowns(caster, false, |id| {
            !matches!(id, Ab::REARM | Ab::CEASELESS_DIRGE)
        });
    }

    /// Cleans up Tinker runtime state for `entity` on teardown boundaries.
    pub(crate) fn teardown_tinker(&mut self, entity: Entity, full: bool) {
        self.tinker.keen_teleports.retain(|ch| ch.caster != entity);
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::TINKER_REARM
        });
        if full {
            self.tinker.march_zones.retain(|z| z.owner != entity);
            self.tinker.march_bots.retain(|b| b.owner != entity);
            self.tinker.turret_missiles.retain(|m| m.owner != entity);
            let mut to_despawn = Vec::new();
            self.tinker.turrets.retain(|t| {
                if t.owner == entity {
                    to_despawn.push(t.unit);
                    false
                } else {
                    true
                }
            });
            for u in to_despawn {
                if self.alive(u) {
                    self.despawn(u);
                }
            }
        }
    }

    /// Per-tick pass for Tinker: March of the Machines, Deploy Turrets drops, Turret firing,
    /// and Turret missiles.
    pub(crate) fn tick_tinker(&mut self) {
        self.tick_march_zones();
        self.tick_march_bots();
        self.tick_turrets();
        self.tick_turret_missiles();
    }

    fn tick_march_zones(&mut self) {
        if self.tinker.march_zones.is_empty() {
            return;
        }
        let mut zones = std::mem::take(&mut self.tinker.march_zones);
        let tps = rules::TICKS_PER_SECOND as u16;
        zones.retain_mut(|z| {
            let accumulated = z.spawn_accum + MARCH_RATE as u16;
            z.spawn_accum = accumulated % tps;
            for _ in 0..accumulated / tps {
                self.spawn_march_bot(z);
            }
            z.ticks_left = z.ticks_left.saturating_sub(1);
            z.ticks_left > 0
        });
        self.tinker.march_zones = zones;
    }

    fn spawn_march_bot(&mut self, z: &MarchZone) {
        let owned = self
            .tinker
            .march_bots
            .iter()
            .filter(|b| b.owner == z.owner)
            .count();
        if owned >= MAX_MARCH_BOTS_PER_OWNER
            && let Some(idx) = self
                .tinker
                .march_bots
                .iter()
                .position(|b| b.owner == z.owner)
        {
            self.tinker.march_bots.remove(idx);
        }
        let lvl = usize::from(z.level);
        let radius = self.lv_aoe(z.owner, &TINKER_MARCH_OF_THE_MACHINES_V.radius, lvl);
        let dmg = self.lv_int(z.owner, &TINKER_MARCH_OF_THE_MACHINES_V.damage, lvl);
        let coll = self.lv_int(
            z.owner,
            &TINKER_MARCH_OF_THE_MACHINES_V.collision_radius,
            lvl,
        );
        let splash = self.lv_int(z.owner, &TINKER_MARCH_OF_THE_MACHINES_V.splash_radius, lvl);
        let (heal, heal_ticks) = if z.scepter {
            (
                self.lv_int(
                    z.owner,
                    &TINKER_MARCH_OF_THE_MACHINES_V.heal_per_second,
                    lvl,
                ),
                self.lv_ticks(z.owner, &TINKER_MARCH_OF_THE_MACHINES_V.heal_duration, lvl)
                    .min(u32::from(u16::MAX)) as u16,
            )
        } else {
            (0, 0)
        };
        let start = self.march_spawn_point(z, radius);
        self.tinker.march_bots.push(MarchBot {
            owner: z.owner,
            pos: start,
            dir_x_milli: z.dir_x_milli,
            dir_y_milli: z.dir_y_milli,
            dist_left: MARCH_DISTANCE,
            damage: dmg,
            collision_r: coll,
            splash_r: splash,
            heal_per_sec: heal,
            heal_ticks,
        });
    }

    fn march_spawn_point(&self, z: &MarchZone, radius: i32) -> Vec2 {
        let span = (radius * 2).max(1) as u32;
        let bots = u16::try_from(self.tinker.march_bots.len()).unwrap_or(u16::MAX);
        let lat = (self.spell_choice(z.owner, bots).below(span) as i32) - radius;
        let (dx, dy) = (i64::from(z.dir_x_milli), i64::from(z.dir_y_milli));
        let one = i64::from(Fixed::ONE.raw);
        clamp_to_map(Vec2 {
            x: Fixed {
                raw: z.origin.x.raw
                    + ((-dx * i64::from(radius) - dy * i64::from(lat)) * one / 1000) as i32,
            },
            y: Fixed {
                raw: z.origin.y.raw
                    + ((-dy * i64::from(radius) + dx * i64::from(lat)) * one / 1000) as i32,
            },
        })
    }

    fn apply_repair_bots_heal(&mut self, b: &MarchBot) {
        if b.heal_per_sec <= 0 || b.heal_ticks == 0 {
            return;
        }
        let Some(touch) = self.area_query(
            b.owner,
            Allegiance::Allies,
            b.pos,
            Radius::fixed(b.collision_r),
            Pierce::Bkb,
        ) else {
            return;
        };
        for ally in self.area_targets(touch.of_kinds(UnitTargets::HERO)) {
            self.refresh_repair_bots(ally, b);
        }
    }

    fn refresh_repair_bots(&mut self, ally: Entity, bot: &MarchBot) {
        let since = self
            .modifiers
            .get(ally)
            .and_then(|mods| {
                mods.active().find_map(|held| match held.kind {
                    Mk::Periodic {
                        effect: Ef::TINKER_REPAIR_BOTS,
                        since,
                        ..
                    } => Some(since),
                    _ => None,
                })
            })
            .unwrap_or(self.tick);
        let hot = Mk::Periodic {
            effect: Ef::TINKER_REPAIR_BOTS,
            interval_ticks: rules::TICKS_PER_SECOND as u16,
            amount: bot.heal_per_sec,
            kind: Dk::Magical,
            is_heal: true,
            lethal: false,
            since,
            delta: bota_core::PeriodicStats::ZERO,
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(
            ally,
            hot,
            Some(bot.owner),
            Ab::MARCH_OF_THE_MACHINES,
            Some(u32::from(bot.heal_ticks)),
        );
    }

    fn tick_march_bots(&mut self) {
        if self.tinker.march_bots.is_empty() {
            return;
        }
        let mut bots = std::mem::take(&mut self.tinker.march_bots);
        bots.retain_mut(|b| self.fly_march_bot(b));
        self.tinker.march_bots = bots;
    }

    /// Flies a bot one tick on. It mends the allied heroes it passes and bursts on the first
    /// enemy it touches. Answers whether it flies on.
    fn fly_march_bot(&mut self, b: &mut MarchBot) -> bool {
        let step = b.dist_left.min(MARCH_STEP);
        b.pos = clamp_to_map(
            b.pos
                + Vec2 {
                    x: step * Fixed::from_ratio(i32::from(b.dir_x_milli), 1000),
                    y: step * Fixed::from_ratio(i32::from(b.dir_y_milli), 1000),
                },
        );
        b.dist_left -= step;
        self.apply_repair_bots_heal(b);
        let touches = self
            .enemy_area_query(b.owner, b.pos, Radius::fixed(b.collision_r), true)
            .is_some_and(|touch| self.any_in_area(touch));
        if !touches {
            return b.dist_left > Fixed::ZERO;
        }
        let amp = self.outgoing_spell_amp_bp(Some(b.owner), Dk::Magical);
        for enemy in self.enemy_area_targets(b.owner, b.pos, Radius::fixed(b.splash_r), true) {
            self.push_spell_hit(
                Some(b.owner),
                Ab::MARCH_OF_THE_MACHINES,
                enemy,
                b.damage,
                Dk::Magical,
                amp,
            );
        }
        false
    }

    pub(super) fn land_turret_zone(
        &mut self,
        zone: &crate::game::GroundZone,
        level: u8,
        scepter: bool,
    ) {
        let drop = TurretDrop {
            owner: zone.owner,
            pos: zone.center,
            level,
            scepter,
        };
        self.impact_turret_drop(drop);
        self.spawn_deployed_turrets(drop);
    }

    fn knockback_from_turret_drop(
        &mut self,
        drop: TurretDrop,
        unit: Entity,
        distance: i32,
        duration: u32,
    ) {
        let Some(transform) = self.transform.get(unit) else {
            return;
        };
        let (dx, dy, _) = unit_dir_milli(drop.pos, transform.pos, transform.facing);
        let dir = Vec2 {
            x: Fixed::from_ratio(dx, 1000),
            y: Fixed::from_ratio(dy, 1000),
        };
        self.start_linear_displacement(
            drop.owner,
            Inflictor::Ability(Ab::DEPLOY_TURRETS),
            unit,
            Some(dir),
            distance,
            duration,
        );
    }

    fn impact_turret_drop(&mut self, d: TurretDrop) {
        let lvl = usize::from(d.level);
        let aoe = self.lv_int(d.owner, &TINKER_DEPLOY_TURRETS_V.drop_aoe_radius, lvl);
        let dmg = self.lv_int(d.owner, &TINKER_DEPLOY_TURRETS_V.drop_damage, lvl);
        let kb_enemy = self.lv_int(
            d.owner,
            &TINKER_DEPLOY_TURRETS_V.drop_knockback_distance,
            lvl,
        );
        let kb_self = self.lv_int(
            d.owner,
            &TINKER_DEPLOY_TURRETS_V.drop_knockback_distance_tinker,
            lvl,
        );
        let foe_duration = self.lv_ticks(
            d.owner,
            &TINKER_DEPLOY_TURRETS_V.drop_knockback_duration,
            lvl,
        );
        let self_duration = self.lv_ticks(
            d.owner,
            &TINKER_DEPLOY_TURRETS_V.drop_knockback_duration_tinker,
            lvl,
        );
        let amp = self.outgoing_spell_amp_bp(Some(d.owner), Dk::Magical);

        for enemy in self.enemy_area_targets(d.owner, d.pos, crate::game::Radius::aoe(aoe), true) {
            self.push_spell_hit(
                Some(d.owner),
                Ab::DEPLOY_TURRETS,
                enemy,
                dmg,
                Dk::Magical,
                amp,
            );
            if !self.blocks_instant_effect(enemy, false) {
                self.knockback_from_turret_drop(d, enemy, kb_enemy, foe_duration);
            }
        }
        if self.alive(d.owner)
            && let Some(cp) = self.pos(d.owner)
        {
            let widened = self.widened_of(d.owner, aoe);
            if cp.distance_squared(d.pos) <= i64::from(widened.raw).pow(2) {
                self.knockback_from_turret_drop(d, d.owner, kb_self, self_duration);
            }
        }
    }

    fn spawn_deployed_turrets(&mut self, d: TurretDrop) {
        let lvl = usize::from(d.level);
        let count = self
            .lv_int(d.owner, &TINKER_DEPLOY_TURRETS_V.turrets_per_drop, lvl)
            .clamp(1, 6);
        let pr = self.lv_int(
            d.owner,
            &TINKER_DEPLOY_TURRETS_V.turret_placement_radius,
            lvl,
        );
        let hp = self.lv_int(d.owner, &TINKER_DEPLOY_TURRETS_V.turret_hp, lvl);
        let dur = self.lv_ticks(d.owner, &TINKER_DEPLOY_TURRETS_V.turret_duration, lvl);
        let one = i64::from(Fixed::ONE.raw);
        const OFFSETS: [(i32, i32); 3] = [(1000, 0), (-500, 866), (-500, -866)];
        for i in 0..count as usize {
            let (ox, oy) = OFFSETS[i % OFFSETS.len()];
            let tpos = clamp_to_map(Vec2 {
                x: Fixed {
                    raw: d.pos.x.raw + (i64::from(ox) * i64::from(pr) * one / 1000) as i32,
                },
                y: Fixed {
                    raw: d.pos.y.raw + (i64::from(oy) * i64::from(pr) * one / 1000) as i32,
                },
            });
            let turret_def = &TURRET_UNITS[lvl.min(TURRET_UNITS.len() - 1)];
            let turret = self.spawn_timed_summon(
                d.owner,
                Ab::DEPLOY_TURRETS,
                turret_def,
                tpos,
                dur,
                None,
                MAX_TURRETS_PER_OWNER,
            );
            let extra_hp = (hp - turret_def.max_hp).max(0);
            if extra_hp > 0 {
                self.stat_bonus.insert(
                    turret,
                    StatBonus {
                        max_hp: extra_hp,
                        damage: 0,
                        ..Default::default()
                    },
                );
            }
            self.ensure_stats(turret);
            self.fill_pools(turret);
            let activation = self.lv_ticks(d.owner, &TINKER_DEPLOY_TURRETS_V.activation_time, lvl);
            // 7.41: one turret activates every half-second. The first uses activation_time.
            let stagger = i as u32 * (rules::TICKS_PER_SECOND / 2);
            let mut turret = DeployedTurret {
                unit: turret,
                owner: d.owner,
                level: d.level,
                scepter: d.scepter,
                fire_cd: 0,
                activates_at: self.tick + activation + stagger,
                held: None,
            };
            // The impact phase is after the ongoing turret phase. Integrate
            // only the new opening missile here, in its own launch tick.
            if turret.activates_at == self.tick
                && let Some(mut missile) = self.try_fire_turret(&mut turret)
                && self.advance_turret_missile(&mut missile)
            {
                self.tinker.turret_missiles.push(missile);
            }
            self.tinker.turrets.push(turret);
        }
    }

    fn tick_turrets(&mut self) {
        if self.tinker.turrets.is_empty() {
            return;
        }
        let mut turrets = std::mem::take(&mut self.tinker.turrets);
        let mut kept = Vec::with_capacity(turrets.len());
        for mut t in turrets.drain(..) {
            if !self.alive(t.unit) {
                continue;
            }
            if t.fire_cd > 0 {
                t.fire_cd -= 1;
            } else if self.tick >= t.activates_at
                && let Some(missile) = self.try_fire_turret(&mut t)
            {
                self.tinker.turret_missiles.push(missile);
            }
            kept.push(t);
        }
        self.tinker.turrets = kept;
    }

    fn try_fire_turret(&mut self, t: &mut DeployedTurret) -> Option<TurretMissile> {
        let tpos = self.pos(t.unit)?;
        let lvl = usize::from(t.level);
        let mut target_r = self.lv_int(t.owner, &TINKER_DEPLOY_TURRETS_V.missile_target_range, lvl);
        let mut missile_r = self.lv_int(t.owner, &TINKER_DEPLOY_TURRETS_V.missile_range, lvl);
        let mut speed = self.lv_int(t.owner, &TINKER_DEPLOY_TURRETS_V.missile_speed, lvl);
        let mut interval = self.lv_ticks(
            t.owner,
            &TINKER_DEPLOY_TURRETS_V.missile_spawn_interval,
            lvl,
        );
        if t.scepter && !self.has_scepter(t.owner) {
            target_r = target_r * 120 / 100;
            missile_r = missile_r * 120 / 100;
            speed = speed * 120 / 100;
            interval = interval.saturating_sub(9).max(1);
        }
        let aimed = self.turret_aim(t, tpos, target_r);
        t.held = aimed.map(|(target, _)| target);
        let (_, aim) = aimed?;
        let owned_m = self
            .tinker
            .turret_missiles
            .iter()
            .filter(|m| m.owner == t.owner)
            .count();
        if owned_m >= MAX_TURRET_MISSILES_PER_OWNER
            && let Some(idx) = self
                .tinker
                .turret_missiles
                .iter()
                .position(|m| m.owner == t.owner)
        {
            self.tinker.turret_missiles.remove(idx);
        }
        let (dx, dy, _) = unit_dir_milli(tpos, aim, Angle::default());
        let dmg = self.lv_int(t.owner, &TINKER_DEPLOY_TURRETS_V.missile_damage, lvl);
        let splash_pct = self.lv_int(t.owner, &TINKER_DEPLOY_TURRETS_V.splash_pct, lvl);
        let splash_r = self.lv_int(t.owner, &TINKER_DEPLOY_TURRETS_V.radius_explosion, lvl);
        let width = self.lv_int(t.owner, &TINKER_DEPLOY_TURRETS_V.missile_width, lvl);
        t.fire_cd = interval.clamp(1, u32::from(u16::MAX)) as u16;
        Some(TurretMissile {
            owner: t.owner,
            pos: tpos,
            dir_x_milli: dx as i16,
            dir_y_milli: dy as i16,
            speed_per_tick: (speed / rules::TICKS_PER_SECOND as i32).max(1),
            dist_left: missile_r,
            damage: dmg,
            splash_pct,
            splash_r,
            width,
        })
    }

    /// The hero a turret fires at and where it stands: the one it already fires at while it
    /// stays a target, else the nearest, equals by the match's seed.
    fn turret_aim(&self, turret: &DeployedTurret, at: Vec2, range: i32) -> Option<(Entity, Vec2)> {
        let side = self.team.get(turret.unit).copied()?;
        let heroes = self
            .enemy_area_targets(turret.owner, at, Radius::fixed(range), true)
            .into_iter()
            .filter(|&unit| self.is_hero(unit) && self.shows(side, unit));
        let away = |unit: Entity| self.pos(unit).map(|pos| pos.distance_squared(at));
        let target = self.best_ranked(
            turret.unit,
            turret.held,
            heroes.filter(|&unit| away(unit).is_some()),
            away,
        )?;
        Some((target, self.pos(target)?))
    }

    fn tick_turret_missiles(&mut self) {
        let mut missiles = std::mem::take(&mut self.tinker.turret_missiles);
        missiles.retain_mut(|missile| self.advance_turret_missile(missile));
        self.tinker.turret_missiles = missiles;
    }

    fn advance_turret_missile(&mut self, m: &mut TurretMissile) -> bool {
        let one = i64::from(Fixed::ONE.raw);
        m.pos = clamp_to_map(Vec2 {
            x: Fixed {
                raw: m.pos.x.raw
                    + (i64::from(m.dir_x_milli) * i64::from(m.speed_per_tick) * one / 1000) as i32,
            },
            y: Fixed {
                raw: m.pos.y.raw
                    + (i64::from(m.dir_y_milli) * i64::from(m.speed_per_tick) * one / 1000) as i32,
            },
        });
        m.dist_left -= m.speed_per_tick;

        let touched =
            self.enemy_area_targets(m.owner, m.pos, crate::game::Radius::aoe(m.width), true);
        let hit = self.best_ranked(m.owner, None, touched, |e| {
            self.pos(e).map_or(i64::MAX, |p| p.distance_squared(m.pos))
        });
        if let Some(primary) = hit {
            let amp = self.outgoing_spell_amp_bp(Some(m.owner), Dk::Magical);
            self.push_spell_hit(
                Some(m.owner),
                Ab::DEPLOY_TURRETS,
                primary,
                m.damage,
                Dk::Magical,
                amp,
            );
            let splash_dmg = m.damage * m.splash_pct / 100;
            if splash_dmg > 0 {
                let center = self.pos(primary).unwrap_or(m.pos);
                for enemy in self.enemy_area_targets(
                    m.owner,
                    center,
                    crate::game::Radius::aoe(m.splash_r),
                    true,
                ) {
                    if enemy != primary {
                        self.push_spell_hit(
                            Some(m.owner),
                            Ab::DEPLOY_TURRETS,
                            enemy,
                            splash_dmg,
                            Dk::Magical,
                            amp,
                        );
                    }
                }
            }
            return false;
        }
        m.dist_left > 0
    }
}

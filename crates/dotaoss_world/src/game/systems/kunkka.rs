//! Kunkka's abilities: Torrent, Tidebringer, X Marks the Spot / Return,
//! Admiral's Rum (innate), Tidal Wave (Aghanim's Shard), and Ghostship.

use dotaoss_core::heroes::kunkka::TIDAL_WAVE_DEPTH;
use dotaoss_core::heroes::kunkka::data::KUNKKA_TIDAL_WAVE;
use dotaoss_core::{
    Damage, Laying, Lv, ModFlags, ModifierKind, StatDelta, clamp_to_map, facing_towards, isqrt64,
    per_tick, percent_to_bp, point_ahead, rules, segment_distance_squared,
};
use dotaoss_proto::{AbilityId, Angle, DamageKind, EffectId, Fixed, Inflictor, Target, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{
    CooldownAdjust, Entity, Hit, Landed, Modifier, Push, Radius, RemovalReason, TidebringerStrike,
    World,
};
use dotaoss_core::heroes::kunkka::data::{
    KUNKKA_ADMIRALS_RUM_V, KUNKKA_GHOSTSHIP_V, KUNKKA_TIDAL_WAVE_V, KUNKKA_TIDEBRINGER_V,
    KUNKKA_TORRENT_V, KUNKKA_X_MARKS_THE_SPOT_V,
};

const MAX_TORRENTS: usize = 64;
const MAX_X_MARKS: usize = 32;
const MAX_TIDAL_WAVES: usize = 16;
const MAX_GHOSTSHIPS: usize = 32;
const MAX_CANNONBALLS: usize = 128;
const MAX_RUM_POOLS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PendingTorrent {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub delay_left: u32,
    pub total_damage: i32,
    pub stun_ticks: u32,
    pub slow_ticks: u32,
    pub slow_pct: i16,
    pub tick_interval: u16,
    pub erupted: bool,
    pub active_ticks_left: u32,
    pub next_beat_in: u16,
    pub total_beats: u16,
    pub beats_done: u16,
    pub victims: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct XMarkRecord {
    pub caster: Entity,
    pub target: Entity,
    pub mark_pos: Vec2,
    pub is_ally: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ActiveTidalWave {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub dir: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub damage: i32,
    pub knockback_dist: i32,
    pub knockback_ticks: u32,
    pub hit: Vec<Entity>,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ActiveGhostship {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub crash_pos: Vec2,
    pub dir: Vec2,
    pub delay_left: u32,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub width: i32,
    pub damage: i32,
    pub stun_ticks: u32,
    pub rum_duration: u32,
    pub rum_absorb_pct: i16,
    pub rum_ms_bp: i32,
    pub rum_granted: Vec<Entity>,
    pub fire_cannons: bool,
    pub cannon_volleys_left: u8,
    pub cannon_next_in: u16,
    pub cannon_interval: u16,
    pub cannon_damage: i32,
    pub cannon_speed_per_tick: Fixed,
    pub cannon_distance: Fixed,
    pub cannon_radius: i32,
    pub cannon_count: u8,
    pub forward_cannon_count: u8,
    pub base_cannon_rotation: i32,
    pub rotation_per_cannon: i32,
    pub initial_cannon_offset: i32,
    pub distance_between_cannons: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GhostshipCannonball {
    pub owner: Entity,
    /// The tick its volley was fired: one volley hits a unit once, with whichever ball gets there.
    pub fired_at: u32,
    pub team: Team,
    pub pos: Vec2,
    pub dir: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub damage: i32,
    pub hit: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RumPool {
    pub target: Entity,
    pub source: Entity,
    pub absorb_pct: i16,
    pub stored_damage: Fixed,
    pub delay_active: bool,
    pub delay_ticks_left: u32,
    pub next_beat_in: u16,
    pub total_beats: u16,
    pub beats_done: u16,
    pub delay_total_damage: Fixed,
}

/// Match-scoped Kunkka runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x92)]
pub struct KunkkaState {
    pub torrents: Vec<PendingTorrent>,
    pub x_marks: Vec<XMarkRecord>,
    pub tidal_waves: Vec<ActiveTidalWave>,
    pub ghostships: Vec<ActiveGhostship>,
    pub cannonballs: Vec<GhostshipCannonball>,
    pub rum_pools: Vec<RumPool>,
}

impl KunkkaState {
    pub fn is_idle(&self) -> bool {
        let Self {
            torrents,
            x_marks,
            tidal_waves,
            ghostships,
            cannonballs,
            rum_pools,
        } = self;
        torrents.is_empty()
            && x_marks.is_empty()
            && tidal_waves.is_empty()
            && ghostships.is_empty()
            && cannonballs.is_empty()
            && rum_pools.is_empty()
    }
}
fn unit_dir(from: Vec2, to: Vec2, fallback: Angle) -> Vec2 {
    if to == from {
        point_ahead(Vec2::ZERO, fallback, Fixed::ONE)
    } else {
        let delta = to - from;
        let len = isqrt64(delta.length_squared()).max(1);
        Vec2 {
            x: Fixed {
                raw: (i64::from(delta.x.raw) * i64::from(Fixed::ONE.raw) / len) as i32,
            },
            y: Fixed {
                raw: (i64::from(delta.y.raw) * i64::from(Fixed::ONE.raw) / len) as i32,
            },
        }
    }
}

fn step_along(pos: Vec2, dir: Vec2, dist: Fixed) -> Vec2 {
    let one = i64::from(Fixed::ONE.raw);
    clamp_to_map(Vec2 {
        x: Fixed {
            raw: pos.x.raw + (i64::from(dir.x.raw) * i64::from(dist.raw) / one) as i32,
        },
        y: Fixed {
            raw: pos.y.raw + (i64::from(dir.y.raw) * i64::from(dist.raw) / one) as i32,
        },
    })
}

impl World {
    pub(crate) fn has_active_x_mark(&self, caster: Entity) -> bool {
        self.kunkka.x_marks.iter().any(|m| m.caster == caster)
    }

    /// Q — Torrent: after a 1.6s delay, erupts at the target point dealing Magical damage over
    /// the stun duration (hits BKB), launching non-BKB enemies airborne (Stun) and slowing them.
    pub(crate) fn cast_torrent(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some((_, to, side)) =
            self.validate_point_cast(caster, AbilityId::TORRENT, target, None)
        else {
            return false;
        };
        let idx = level.min(3);
        let data = &KUNKKA_TORRENT_V;
        let radius = self.lv_int(caster, &data.radius, idx);
        let delay = self.lv_ticks(caster, &data.delay, idx).max(1);
        let total_damage = self.lv_int(caster, &data.torrent_damage, idx);
        let stun_ticks = self.lv_ticks(caster, &data.stun_duration, idx).max(1);
        let slow_ticks = self.lv_ticks(caster, &data.slow_duration, idx);
        let slow_pct = self
            .laid_stat(EffectId::TORRENT_SLOW, caster, idx)
            .delta
            .move_speed_pct();
        let tick_interval = self
            .lv_ticks(caster, &data.damage_tick_interval, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        // A beat as it erupts and one after every interval of it.
        let total_beats = (stun_ticks / u32::from(tick_interval) + 1) as u16;

        self.add_fow_viewer(
            side,
            to,
            self.lv_aoe(caster, &data.radius, idx),
            delay + stun_ticks,
        );
        if self.kunkka.torrents.len() >= MAX_TORRENTS {
            self.kunkka.torrents.remove(0);
        }
        self.kunkka.torrents.push(PendingTorrent {
            owner: caster,
            team: side,
            center: to,
            radius,
            delay_left: delay,
            total_damage,
            stun_ticks,
            slow_ticks,
            slow_pct,
            tick_interval,
            erupted: false,
            active_ticks_left: stun_ticks,
            next_beat_in: 1,
            total_beats,
            beats_done: 0,
            victims: Vec::new(),
        });
        true
    }

    /// W — Tidebringer (manual cast): launches a melee attack empowered with Tidebringer.
    pub(crate) fn cast_tidebringer(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let stats = self.stats.get(caster).copied()?;
        let ab = AbilityId::TIDEBRINGER;
        let range = self.ability_cast_range(caster, ab, (level + 1) as u8, false);
        let (on, blocked) =
            self.resolve_ability_unit_target(caster, ab, target, Some(range), false)?;
        if blocked
            || !self.attack_ready(caster)
            || self.disarmed(caster)
            || self.attack_immune(on)
            || !self.open_to_attack_from(caster, on)
        {
            return None;
        }
        let tidebringer = self.prepare_tidebringer(caster, on, true)?;
        self.strike_with_effect(caster, on, &stats, None, Some(tidebringer));
        let cooldown = self.attack_cycle_beats(caster);
        self.action.get_mut(caster)?.attack_cooldown = cooldown;
        Some(CooldownAdjust::Skip)
    }

    pub(super) fn prepare_tidebringer(
        &self,
        by: Entity,
        on: Entity,
        manual: bool,
    ) -> Option<TidebringerStrike> {
        let ab = AbilityId::TIDEBRINGER;
        let slot =
            self.abilities.get(by)?.slots.iter().find(|s| {
                s.id == ab && s.level > 0 && s.cooldown == 0 && (manual || s.auto_cast)
            })?;
        if !self.alive(by)
            || self.wears_illusion(by)
            || !self.passive_active(by, AbilityId::TIDEBRINGER)
            || !self.proc_target(by, on)
        {
            return None;
        }
        let level = usize::from(slot.level - 1).min(3);
        Some(TidebringerStrike {
            bonus_damage: self.lv_int(by, &KUNKKA_TIDEBRINGER_V.damage_bonus, level),
            armor_pierce_pct: self
                .lv_int(by, &KUNKKA_TIDEBRINGER_V.pierces_armor, level)
                .clamp(0, 100),
        })
    }

    /// Only a connected Tidebringer swing spends the ability cooldown and cleaves.
    pub(crate) fn on_attack_landed_kunkka(&mut self, blow: &Landed) {
        let Some(by) = blow.source else {
            return;
        };
        let on = blow.target;
        let ab = AbilityId::TIDEBRINGER;
        let level = self.carried_level(by, ab);
        let cd = self.ability_cooldown(by, ab, level);
        if let Some(slot) = self
            .abilities
            .get_mut(by)
            .and_then(|book| book.slots.iter_mut().find(|s| s.id == ab))
        {
            slot.cooldown = cd;
        }

        let idx = usize::from(level.saturating_sub(1)).min(3);
        let data = &KUNKKA_TIDEBRINGER_V;
        let cleave_pct = self.lv_int(by, &data.cleave_damage, idx);
        let start_w = self.lv_int(by, &data.cleave_starting_width, idx);
        let end_w = self.lv_int(by, &data.cleave_ending_width, idx);
        let dist = self.lv_int(by, &data.cleave_distance, idx);
        let slow = self.laid_stat(EffectId::TIDEBRINGER_SLOW, by, idx).delta;
        let slow_ticks = self.lv_ticks(by, &data.movespeed_slow_duration, idx);
        let cleaved = self.cleave_cone(
            by,
            Inflictor::Ability(ab),
            blow,
            (cleave_pct, cleave_pct),
            (Radius::aoe(start_w), Radius::aoe(end_w), Radius::aoe(dist)),
        );

        // L10L Tidebringer slow on primary target + all cleaved units.
        if slow.move_speed_bp < 0 && slow_ticks > 0 {
            let mut slow_targets = cleaved;
            if self.alive(on) {
                slow_targets.push(on);
            }
            for victim in slow_targets {
                self.apply_ability_stat_mod(
                    victim,
                    ModifierKind::stat_mod(EffectId::TIDEBRINGER_SLOW, slow, ModFlags::NONE),
                    Some(by),
                    ab,
                    Some(slow_ticks),
                );
            }
        }
    }

    /// E — X Marks the Spot: marks an allied (6s) or enemy (3s) hero and snaps them back to the
    /// marked position on expiry or manual Return. Linken's/Lotus handled by `BlockTiming::Cast`.
    pub(crate) fn cast_x_marks_the_spot(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let ab = AbilityId::X_MARKS_THE_SPOT;
        let Some(uc) = self.validate_unit_cast(caster, ab, target, None, false) else {
            return false;
        };
        let on = uc.target;
        let is_ally = self.team.get(caster) == self.team.get(on);
        let idx = level.min(3);
        let data = &KUNKKA_X_MARKS_THE_SPOT_V;
        let dur = if is_ally {
            self.lv_ticks(caster, &data.allied_duration, idx).max(1)
        } else {
            self.lv_ticks(caster, &data.duration, idx).max(1)
        };
        let fow_range = self.lv_int(caster, &data.fow_range, idx);
        let fow_ticks = self.lv_ticks(caster, &data.fow_duration, idx);
        if fow_range > 0 && fow_ticks > 0 {
            self.add_fow_viewer(uc.side, uc.to, fow_range, fow_ticks);
        }

        // Replace any previous X Mark from this caster.
        self.kunkka.x_marks.retain(|m| m.caster != caster);
        if self.kunkka.x_marks.len() >= MAX_X_MARKS {
            self.kunkka.x_marks.remove(0);
        }
        self.kunkka.x_marks.push(XMarkRecord {
            caster,
            target: on,
            mark_pos: uc.to,
            is_ally,
        });
        let allegiance = if is_ally {
            crate::game::ModifierAllegiance::Friendly
        } else {
            crate::game::ModifierAllegiance::Hostile
        };
        self.put_modifier_allegiant(
            on,
            Modifier::from_delta(
                ModifierKind::state(EffectId::X_MARKS_THE_SPOT, ModFlags::NONE),
                Some(caster),
                Some(Inflictor::Ability(ab)),
                Some(dur),
            ),
            allegiance,
        );
        self.ensure_stats(on);
        true
    }

    /// Sub-ability — Return: immediately returns the hero marked by `caster`'s X Marks the Spot.
    pub(crate) fn cast_kunkka_return(&mut self, caster: Entity) -> bool {
        let Some(pos) = self.kunkka.x_marks.iter().position(|m| m.caster == caster) else {
            return false;
        };
        let rec = self.kunkka.x_marks.remove(pos);
        self.execute_x_mark_return(rec);
        true
    }

    /// Called when `EffectId::X_MARKS_THE_SPOT` expires naturally on `unit`.
    pub(crate) fn on_kunkka_x_mark_expired(&mut self, unit: Entity, removed: &Modifier) {
        let Some(caster) = removed.source else {
            return;
        };
        if let Some(pos) = self
            .kunkka
            .x_marks
            .iter()
            .position(|m| m.caster == caster && m.target == unit)
        {
            let rec = self.kunkka.x_marks.remove(pos);
            self.execute_x_mark_return(rec);
        }
    }

    fn execute_x_mark_return(&mut self, rec: XMarkRecord) {
        if !self.entities.contains(rec.target) {
            return;
        }
        self.remove_modifiers_where(rec.target, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == EffectId::X_MARKS_THE_SPOT && h.source == Some(rec.caster)
        });
        if !self.alive(rec.target) {
            return;
        }
        if self
            .stats
            .get(rec.target)
            .is_some_and(|s| s.invulnerable || s.out_of_world)
        {
            return;
        }
        // Enemy return respects Debuff Immunity / Spell Immunity.
        if !rec.is_ally && self.blocks_instant_effect(rec.target, false) {
            return;
        }
        self.relocate_unit(
            rec.target,
            rec.mark_pos,
            crate::game::RelocateSpec {
                interrupt_channel: true,
                order: dotaoss_core::OrderAfter::Stop,
                ..Default::default()
            },
        );
        self.ensure_stats(rec.target);
    }

    /// Shard — Tidal Wave: releases a linear wave that deals Magical damage (hits BKB) and pushes
    /// non-BKB enemies along its path.
    pub(crate) fn cast_tidal_wave(&mut self, caster: Entity, target: Target) -> bool {
        let ab = AbilityId::TIDAL_WAVE;
        let Some((from, to, side)) = self.validate_point_cast(caster, ab, target, None) else {
            return false;
        };
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let dir = unit_dir(from, to, fallback);
        let data = &KUNKKA_TIDAL_WAVE;
        let speed = self.lv_int(caster, &KUNKKA_TIDAL_WAVE_V.speed, 0).max(1);
        let radius = self.lv_int(caster, &KUNKKA_TIDAL_WAVE_V.radius, 0);
        let damage = self.lv_int(caster, &KUNKKA_TIDAL_WAVE_V.damage, 0);
        let duration = self
            .lv_ticks(caster, &KUNKKA_TIDAL_WAVE_V.duration, 0)
            .max(1);
        let wave_dist = self
            .lv_int(caster, &KUNKKA_TIDAL_WAVE_V.wave_distance_tooltip, 0)
            .max(1);
        let kb_dist = self.lv_int(caster, &KUNKKA_TIDAL_WAVE_V.knockback_distance, 0);

        if self.kunkka.tidal_waves.len() >= MAX_TIDAL_WAVES {
            self.kunkka.tidal_waves.remove(0);
        }
        self.kunkka.tidal_waves.push(ActiveTidalWave {
            owner: caster,
            team: side,
            pos: step_along(from, dir, rules::units(data.cast_range[0] - wave_dist)),
            dir,
            distance_left: rules::units(wave_dist),
            speed_per_tick: per_tick(rules::units(speed)),
            radius,
            damage,
            knockback_dist: kb_dist,
            knockback_ticks: duration,
            hit: Vec::new(),
        });
        true
    }

    /// R — Ghostship: summons a phantom ship sailing toward the target crash point, granting
    /// allies Rum along the way and crashing for AoE Magical damage (hits BKB) + stun.
    /// Aghanim's Scepter launches a fleet of ships that fire cannonball volleys.
    pub(crate) fn cast_ghostship(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let ab = AbilityId::GHOSTSHIP;
        let Some((from, to, side)) = self.validate_point_cast(caster, ab, target, None) else {
            return false;
        };
        let idx = level.min(2);
        let ship = self.ghostship_for_cast(caster, side, from, to, idx);
        let fleet_count = self
            .lv_int(caster, &KUNKKA_GHOSTSHIP_V.fleet_count, idx)
            .max(1) as u32;
        let fleet_interval = self.lv_ticks(caster, &KUNKKA_GHOSTSHIP_V.fleet_interval, idx);
        for i in 0..fleet_count {
            if self.kunkka.ghostships.len() >= MAX_GHOSTSHIPS {
                self.kunkka.ghostships.remove(0);
            }
            let mut launched = ship.clone();
            launched.delay_left = i.saturating_mul(fleet_interval);
            self.kunkka.ghostships.push(launched);
        }
        true
    }

    fn ghostship_for_cast(
        &self,
        caster: Entity,
        side: Team,
        from: Vec2,
        to: Vec2,
        idx: usize,
    ) -> ActiveGhostship {
        let ship = &KUNKKA_GHOSTSHIP_V;
        let int = |value: &Lv| self.lv_int(caster, value, idx);
        let ticks = |value: &Lv| self.lv_ticks(caster, value, idx);
        let dir = unit_dir(from, to, self.facing_of(caster));
        let ship_dist = int(&ship.ghostship_distance).max(1);
        let ship_speed = int(&ship.ghostship_speed).max(1);
        let width = int(&ship.ghostship_width);
        let stun_ticks = ticks(&ship.stun_duration).max(1);
        let damage = int(&ship.ability_damage);
        let rum_factor = int(&ship.rum_factor).max(1);
        let (rum_duration, rum_absorb_pct, rum_ms_bp) =
            self.admirals_rum_values(caster, rum_factor);
        let fire_cannons = int(&ship.fire_cannons) > 0;
        let cannon_dmg_pct = int(&ship.cannon_ball_damage_pct);
        let cannon_damage = damage * cannon_dmg_pct / 100;
        let cannon_dist = int(&ship.cannon_ball_distance).max(1);
        let cannon_speed = int(&ship.cannon_ball_speed).max(1);
        let cannon_radius = int(&ship.cannon_ball_radius).max(1);
        let cannon_count = int(&ship.cannon_count).clamp(1, 8) as u8;
        let forward_cannon_count = int(&ship.forward_cannon_count).clamp(0, 8) as u8;
        let cannon_volleys = int(&ship.num_cannon_volleys).clamp(1, 8) as u8;
        let cannon_interval =
            ticks(&ship.cannon_fire_interval).clamp(1, u32::from(u16::MAX)) as u16;
        let neg_dir = Vec2 {
            x: Fixed { raw: -dir.x.raw },
            y: Fixed { raw: -dir.y.raw },
        };
        let spawn_pos = step_along(to, neg_dir, rules::units(ship_dist));

        ActiveGhostship {
            owner: caster,
            team: side,
            pos: spawn_pos,
            crash_pos: to,
            dir,
            delay_left: 0,
            distance_left: rules::units(ship_dist),
            speed_per_tick: per_tick(rules::units(ship_speed)),
            width,
            damage,
            stun_ticks,
            rum_duration,
            rum_absorb_pct,
            rum_ms_bp,
            rum_granted: Vec::new(),
            fire_cannons,
            cannon_volleys_left: if fire_cannons { cannon_volleys } else { 0 },
            cannon_next_in: cannon_interval,
            cannon_interval,
            cannon_damage,
            cannon_speed_per_tick: per_tick(rules::units(cannon_speed)),
            cannon_distance: rules::units(cannon_dist),
            cannon_radius,
            cannon_count,
            forward_cannon_count,
            base_cannon_rotation: int(&ship.base_cannon_rotation),
            rotation_per_cannon: int(&ship.rotation_per_cannon),
            initial_cannon_offset: int(&ship.initial_cannon_offset),
            distance_between_cannons: int(&ship.distance_between_cannons),
        }
    }

    fn admirals_rum_values(&self, caster: Entity, rum_factor: i32) -> (u32, i16, i32) {
        let base_rum_dur = self
            .lv_ticks(caster, &KUNKKA_ADMIRALS_RUM_V.buff_duration, 0)
            .max(1);
        let rum_duration = base_rum_dur.saturating_mul(rum_factor as u32);
        let rum = {
            let values = self.caster_values(caster);
            let factor = rum_factor.clamp(1, i32::from(u16::MAX)) as u16;
            let laying = Laying::new(0, &values).with_stacks(factor);
            Self::effect_stat(EffectId::GHOSTSHIP_RUM_ABSORB, &laying).delta
        };
        (rum_duration, -rum.incoming_damage_pct(), rum.move_speed_bp)
    }

    /// Applies Admiral's Rum / Ghostship Rum damage-absorb buff to `target`.
    fn apply_rum_absorb(
        &mut self,
        source: Entity,
        target: Entity,
        ability: AbilityId,
        duration_ticks: u32,
        absorb_pct: i16,
        ms_bp: i32,
    ) {
        if !self.alive(target) || duration_ticks == 0 {
            return;
        }
        let mut remaining = duration_ticks;
        let prev_absorb = self.modifiers.get(target).and_then(|mods| {
            mods.active()
                .find(|held| held.kind.effect_id() == EffectId::GHOSTSHIP_RUM_ABSORB)
                .map(|rum| -self.modifiers.delta(rum).incoming_damage_pct())
        });
        if let Some(prev_absorb) = prev_absorb
            && let Some(rum) = self.modifiers.get_mut(target).and_then(|mods| {
                mods.iter_mut().find(|held| {
                    held.ticks_left != Some(0)
                        && held.kind.effect_id() == EffectId::GHOSTSHIP_RUM_ABSORB
                })
            })
        {
            remaining = remaining.max(rum.ticks_left.unwrap_or(0));
            if prev_absorb > absorb_pct {
                rum.ticks_left = crate::game::OptTicks::some(remaining);
                rum.ticks_total =
                    crate::game::OptTicks::some(remaining.max(rum.ticks_total.unwrap_or(0)));
                return;
            }
        }
        self.apply_ability_mod(
            target,
            ModifierKind::stat_mod(
                EffectId::GHOSTSHIP_RUM_ABSORB,
                StatDelta {
                    move_speed_bp: ms_bp,
                    incoming_damage_bp: percent_to_bp(-absorb_pct),
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            ),
            Some(source),
            ability,
            Some(remaining),
        );
        self.record_rum_absorption(source, target, absorb_pct);
        self.ensure_stats(target);
    }

    fn record_rum_absorption(&mut self, source: Entity, target: Entity, absorb_pct: i16) {
        if let Some(pool) = self
            .kunkka
            .rum_pools
            .iter_mut()
            .find(|p| p.target == target && !p.delay_active)
        {
            pool.absorb_pct = absorb_pct;
            pool.source = source;
        } else {
            if self.kunkka.rum_pools.len() >= MAX_RUM_POOLS {
                self.kunkka.rum_pools.remove(0);
            }
            self.kunkka.rum_pools.push(RumPool {
                target,
                source,
                absorb_pct,
                stored_damage: Fixed::ZERO,
                delay_active: false,
                delay_ticks_left: 0,
                next_beat_in: 0,
                total_beats: 0,
                beats_done: 0,
                delay_total_damage: Fixed::ZERO,
            });
        }
    }

    /// On-damage hook: tracks absorbed damage for units wearing `GHOSTSHIP_RUM_ABSORB` and
    /// triggers Admiral's Rum innate when a hero drops below `damage_threshold`% HP to an enemy
    /// player's unit, to a structure or Roshan, or to another hero, his own side's among them
    /// (measured on build 7029).
    #[inline(never)]
    pub(crate) fn on_damage_kunkka(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.amount <= 0 && blow.health_lost <= Fixed::ZERO {
                continue;
            }
            let target = blow.target;
            if !self.alive(target) {
                continue;
            }
            // Accumulate absorbed damage for active Rum Absorb.
            if let Some(pool) = self
                .kunkka
                .rum_pools
                .iter_mut()
                .find(|p| p.target == target && !p.delay_active && !blow.removal)
            {
                let pct = i32::from(pool.absorb_pct).clamp(0, 95);
                if pct > 0 {
                    pool.stored_damage += blow.health_lost.mul_ratio(pct, 100 - pct);
                }
            }
            let source = self.classify_damage_source(blow.source, target);
            let by_another_hero = blow
                .source
                .is_some_and(|by| by != target && self.is_hero(by));
            if by_another_hero
                || source.is_hostile_player_controlled_or_roshan()
                || source == super::hitting::DamageSourceClass::HostileStructure
            {
                self.try_trigger_admirals_rum(target);
            }
        }
    }

    fn try_trigger_admirals_rum(&mut self, target: Entity) {
        // Trigger Admiral's Rum innate if below threshold HP, off cooldown, not broken/illusion.
        if !self.has_ability_or_innate(target, AbilityId::ADMIRALS_RUM)
            || self.wears_illusion(target)
            || !self.passive_active(target, AbilityId::ADMIRALS_RUM)
            || self.modifiers.get(target).is_some_and(|mods| {
                mods.active().any(|held| {
                    held.kind.effect_id() == EffectId::GHOSTSHIP_RUM_ABSORB
                        && held.inflictor == Some(Inflictor::Ability(AbilityId::GHOSTSHIP))
                })
            })
        {
            return;
        }
        let ready = self.abilities.get(target).is_some_and(|book| {
            book.slots
                .iter()
                .any(|s| s.id == AbilityId::ADMIRALS_RUM && s.level > 0 && s.cooldown == 0)
        });
        if !ready {
            return;
        }
        let (Some(hp), Some(max_hp)) = (
            self.health.get(target).map(|h| h.hp),
            self.stats.get(target).map(|s| s.max_hp),
        ) else {
            return;
        };
        let threshold = self.lv_int(target, &KUNKKA_ADMIRALS_RUM_V.damage_threshold, 0);
        if max_hp <= Fixed::ZERO
            || i64::from(hp.raw) * 100 > i64::from(max_hp.raw) * i64::from(threshold)
        {
            return;
        }
        let cd_ticks = self.lv_ticks(target, &KUNKKA_ADMIRALS_RUM_V.ability_cooldown, 0);
        let cd = self.cooldown_after_rate(target, cd_ticks);
        if let Some(book) = self.abilities.get_mut(target)
            && let Some(slot) = book
                .slots
                .iter_mut()
                .find(|s| s.id == AbilityId::ADMIRALS_RUM)
        {
            slot.cooldown = cd;
        }
        let (dur, absorb, ms) = self.admirals_rum_values(target, 1);
        self.apply_rum_absorb(target, target, AbilityId::ADMIRALS_RUM, dur, absorb, ms);
    }

    /// Called when `EffectId::GHOSTSHIP_RUM_ABSORB` expires naturally: converts stored damage into
    /// a non-lethal delayed damage debuff (`EffectId::GHOSTSHIP_RUM_DELAY`) over the same duration.
    pub(crate) fn on_kunkka_rum_absorb_expired(&mut self, unit: Entity, removed: &Modifier) {
        if !self.alive(unit) {
            self.kunkka
                .rum_pools
                .retain(|p| !(p.target == unit && !p.delay_active));
            return;
        }
        let Some(pos) = self
            .kunkka
            .rum_pools
            .iter()
            .position(|p| p.target == unit && !p.delay_active)
        else {
            return;
        };
        let mut pool = self.kunkka.rum_pools.remove(pos);
        if pool.stored_damage <= Fixed::ZERO {
            return;
        }
        let dur = removed
            .ticks_total
            .unwrap_or(5 * rules::TICKS_PER_SECOND)
            .max(rules::TICKS_PER_SECOND);
        let beats = (dur / rules::TICKS_PER_SECOND).max(1) as u16;
        pool.delay_active = true;
        pool.delay_ticks_left = dur;
        pool.next_beat_in = rules::TICKS_PER_SECOND as u16;
        pool.total_beats = beats;
        pool.beats_done = 0;
        pool.delay_total_damage = pool.stored_damage;
        self.kunkka.rum_pools.push(pool);
        self.apply_ability_stat_mod(
            unit,
            ModifierKind::state(EffectId::GHOSTSHIP_RUM_DELAY, ModFlags::NONE),
            Some(pool.source),
            AbilityId::ADMIRALS_RUM,
            Some(dur),
        );
    }

    /// Per-tick Kunkka update: advances Torrents, Tidal Waves, Ghostships, Cannonballs, and
    /// delayed Rum damage pools.
    #[inline(never)]
    pub(crate) fn tick_kunkka(&mut self) {
        self.tick_kunkka_torrents();
        self.tick_kunkka_tidal_waves();
        self.tick_kunkka_ghostships();
        self.tick_kunkka_cannonballs();
        self.tick_kunkka_rum_pools();
    }

    fn tick_kunkka_torrents(&mut self) {
        if self.kunkka.torrents.is_empty() {
            return;
        }
        let torrents = std::mem::take(&mut self.kunkka.torrents);
        let mut kept = Vec::with_capacity(torrents.len());
        for mut tor in torrents {
            if !tor.erupted {
                if tor.delay_left > 1 {
                    tor.delay_left -= 1;
                    kept.push(tor);
                    continue;
                }
                tor.erupted = true;
                tor.delay_left = 0;
                self.erupt_torrent(&mut tor);
            }

            if tor.next_beat_in <= 1 && tor.beats_done < tor.total_beats {
                let beat = i64::from(tor.beats_done);
                let beat_dmg = Damage::whole(tor.total_damage).slice(
                    beat,
                    beat + 1,
                    i64::from(tor.total_beats),
                );
                tor.beats_done += 1;
                tor.next_beat_in = tor.tick_interval;
                if beat_dmg > Damage::ZERO {
                    for &v in &tor.victims {
                        if self.alive(v)
                            && !self
                                .stats
                                .get(v)
                                .is_some_and(|s| s.invulnerable || s.out_of_world)
                        {
                            self.hits.push_back(Hit::spell_damage(
                                Some(tor.owner),
                                Some(Inflictor::Ability(AbilityId::TORRENT)),
                                v,
                                beat_dmg,
                                DamageKind::Magical,
                            ));
                        }
                    }
                }
            } else {
                tor.next_beat_in = tor.next_beat_in.saturating_sub(1);
            }

            tor.active_ticks_left = tor.active_ticks_left.saturating_sub(1);
            if tor.active_ticks_left > 0 || tor.beats_done < tor.total_beats {
                kept.push(tor);
            }
        }
        self.kunkka.torrents = kept;
    }

    fn erupt_torrent(&mut self, tor: &mut PendingTorrent) {
        // 7.42 BKB: Magical damage hits BKB'd enemies; stun & slow respect BKB.
        let enemies = self.enemy_area_targets(
            tor.owner,
            tor.center,
            crate::game::Radius::aoe(tor.radius),
            true,
        );
        tor.victims.clear();
        tor.victims.extend_from_slice(&enemies);
        for e in enemies {
            if self.is_spell_blocked(e, false) {
                continue;
            }
            if !self.blocks_instant_effect(e, false) {
                self.apply_ability_mod(
                    e,
                    // The torrent lifts its victim: a lifted unit passes through others.
                    ModifierKind::state(
                        EffectId::TORRENT_STUN,
                        ModFlags::STUNNED.and(ModFlags::PHASED),
                    ),
                    Some(tor.owner),
                    AbilityId::TORRENT,
                    Some(tor.stun_ticks),
                );
            }
            // Debuff immunity holds the slow back as long as it lasts, but not off.
            if tor.slow_pct < 0 && tor.slow_ticks > 0 {
                self.apply_ability_mod(
                    e,
                    ModifierKind::stat_mod(
                        EffectId::TORRENT_SLOW,
                        StatDelta {
                            move_speed_bp: percent_to_bp(tor.slow_pct),
                            ..StatDelta::ZERO
                        },
                        ModFlags::NONE,
                    ),
                    Some(tor.owner),
                    AbilityId::TORRENT,
                    Some(tor.stun_ticks.saturating_add(tor.slow_ticks)),
                );
            }
            self.ensure_stats(e);
        }
    }

    fn tick_kunkka_tidal_waves(&mut self) {
        if self.kunkka.tidal_waves.is_empty() {
            return;
        }
        let waves = std::mem::take(&mut self.kunkka.tidal_waves);
        let mut kept = Vec::with_capacity(waves.len());
        for mut w in waves {
            if w.distance_left <= Fixed::ZERO {
                continue;
            }
            let prev = w.pos;
            let step = w.speed_per_tick.min(w.distance_left).max(Fixed::EPSILON);
            let next = step_along(prev, w.dir, step);
            w.pos = next;
            w.distance_left = (w.distance_left - step).max(Fixed::ZERO);

            let half_width = self.ability_reach(w.owner, AbilityId::TIDAL_WAVE, w.radius / 2);
            let across = Vec2 {
                x: Fixed { raw: -w.dir.y.raw },
                y: w.dir.x,
            };
            let along = Vec2 {
                x: w.dir.y,
                y: Fixed { raw: -w.dir.x.raw },
            };
            let front = [across, along].map(|side| step_along(next, side, half_width));
            let candidates: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&e| !w.hit.contains(&e) && self.valid_area_enemy(w.team, e, true))
                .collect();
            let depth = rules::units(TIDAL_WAVE_DEPTH).squared_raw();
            for e in candidates {
                if self
                    .pos(e)
                    .is_some_and(|at| segment_distance_squared(at, front[0], front[1]) < depth)
                {
                    w.hit.push(e);
                    self.hit_tidal_wave_target(&w, e);
                }
            }
            if w.distance_left > Fixed::ZERO {
                kept.push(w);
            }
        }
        self.kunkka.tidal_waves = kept;
    }

    fn hit_tidal_wave_target(&mut self, w: &ActiveTidalWave, e: Entity) {
        if w.damage > 0 {
            self.hits.push_back(Hit::spell_damage(
                Some(w.owner),
                Some(Inflictor::Ability(AbilityId::TIDAL_WAVE)),
                e,
                w.damage,
                DamageKind::Magical,
            ));
        }
        if !self.blocks_instant_effect(e, false)
            && !self.stats.get(e).is_some_and(|s| s.forced_move_immune)
            && let Some(epos) = self.pos(e)
        {
            let aim = step_along(epos, w.dir, rules::units(w.knockback_dist));
            let speed = rules::units(
                (i64::from(w.knockback_dist) * i64::from(rules::TICKS_PER_SECOND)
                    / i64::from(w.knockback_ticks.max(1)))
                .max(1) as i32,
            );
            let push = Push {
                team: w.team,
                kind: crate::game::PushKind::Displace,
                effect: None,
                ..self.push_from(
                    w.owner,
                    Inflictor::Ability(AbilityId::TIDAL_WAVE),
                    [epos, aim],
                    speed,
                )
            };
            self.start_forced_motion(e, push);
            self.apply_ability_stat_mod(
                e,
                ModifierKind::state(EffectId::TIDAL_WAVE_KNOCKBACK, ModFlags::DISARMED),
                Some(w.owner),
                AbilityId::TIDAL_WAVE,
                Some(w.knockback_ticks.max(1)),
            );
            self.forget_walk(e);
        }
    }

    fn fire_ghostship_cannons(&mut self, ship: &ActiveGhostship) {
        let heading = facing_towards(Vec2::ZERO, ship.dir);
        for side in [-1, 1] {
            for cannon in 0..i32::from(ship.cannon_count) {
                let offset = ship.initial_cannon_offset + cannon * ship.distance_between_cannons;
                let degrees = 90 + ship.base_cannon_rotation - cannon * ship.rotation_per_cannon;
                let angle = Angle {
                    brads: heading
                        .brads
                        .wrapping_add((side * degrees * 65_536 / 360) as u16),
                };
                if self.kunkka.cannonballs.len() >= MAX_CANNONBALLS {
                    self.kunkka.cannonballs.remove(0);
                }
                self.kunkka.cannonballs.push(GhostshipCannonball {
                    owner: ship.owner,
                    fired_at: self.tick,
                    team: ship.team,
                    pos: step_along(ship.pos, ship.dir, rules::units(offset)),
                    dir: point_ahead(Vec2::ZERO, angle, Fixed::ONE),
                    distance_left: ship.cannon_distance,
                    speed_per_tick: ship.cannon_speed_per_tick,
                    radius: ship.cannon_radius,
                    damage: ship.cannon_damage,
                    hit: Vec::new(),
                });
            }
        }
        let fwd = i32::from(ship.forward_cannon_count);
        if fwd > 0 {
            let bow = step_along(
                ship.pos,
                ship.dir,
                rules::units(ship.distance_between_cannons),
            );
            let side_vec = Vec2 {
                x: Fixed {
                    raw: -ship.dir.y.raw,
                },
                y: ship.dir.x,
            };
            let neg_side = Vec2 {
                x: Fixed {
                    raw: -side_vec.x.raw,
                },
                y: Fixed {
                    raw: -side_vec.y.raw,
                },
            };
            for i in 0..fwd {
                let lateral = ((2 * i + 1) - fwd) * 50;
                let pos = if lateral > 0 {
                    step_along(bow, side_vec, rules::units(lateral))
                } else if lateral < 0 {
                    step_along(bow, neg_side, rules::units(-lateral))
                } else {
                    bow
                };
                if self.kunkka.cannonballs.len() >= MAX_CANNONBALLS {
                    self.kunkka.cannonballs.remove(0);
                }
                self.kunkka.cannonballs.push(GhostshipCannonball {
                    owner: ship.owner,
                    fired_at: self.tick,
                    team: ship.team,
                    pos,
                    dir: ship.dir,
                    distance_left: ship.cannon_distance,
                    speed_per_tick: ship.cannon_speed_per_tick,
                    radius: ship.cannon_radius,
                    damage: ship.cannon_damage,
                    hit: Vec::new(),
                });
            }
        }
    }

    fn tick_kunkka_ghostships(&mut self) {
        if self.kunkka.ghostships.is_empty() {
            return;
        }
        let ships = std::mem::take(&mut self.kunkka.ghostships);
        let mut kept = Vec::with_capacity(ships.len());
        for mut ship in ships {
            if ship.delay_left > 0 {
                ship.delay_left -= 1;
                kept.push(ship);
                continue;
            }
            let prev = ship.pos;
            let step = ship
                .speed_per_tick
                .min(ship.distance_left)
                .max(Fixed::EPSILON);
            let next = if ship.distance_left <= step {
                ship.crash_pos
            } else {
                step_along(prev, ship.dir, step)
            };
            ship.pos = next;
            ship.distance_left = (ship.distance_left - step).max(Fixed::ZERO);

            // Grant allies Rum along ship's path.
            let allies = self.allies_in_radius(ship.owner, next, ship.width, true);
            for ally in allies {
                if self.is_hero(ally) && !ship.rum_granted.contains(&ally) {
                    ship.rum_granted.push(ally);
                    self.apply_rum_absorb(
                        ship.owner,
                        ally,
                        AbilityId::GHOSTSHIP,
                        ship.rum_duration,
                        ship.rum_absorb_pct,
                        ship.rum_ms_bp,
                    );
                }
            }

            // Scepter cannonball volleys.
            if ship.fire_cannons && ship.cannon_volleys_left > 0 {
                if ship.cannon_next_in <= 1 {
                    ship.cannon_volleys_left -= 1;
                    ship.cannon_next_in = ship.cannon_interval;
                    self.fire_ghostship_cannons(&ship);
                } else {
                    ship.cannon_next_in -= 1;
                }
            }

            if ship.distance_left <= Fixed::ZERO {
                self.crash_ghostship(&ship);
            } else {
                kept.push(ship);
            }
        }
        self.kunkka.ghostships = kept;
    }

    fn crash_ghostship(&mut self, ship: &ActiveGhostship) {
        // Crash at `crash_pos`: Magical damage hits BKB, stun respects BKB.
        let enemies = self.enemy_area_targets(
            ship.owner,
            ship.crash_pos,
            crate::game::Radius::aoe(ship.width),
            true,
        );
        for e in enemies {
            if ship.damage > 0 {
                self.hits.push_back(Hit::spell_damage(
                    Some(ship.owner),
                    Some(Inflictor::Ability(AbilityId::GHOSTSHIP)),
                    e,
                    ship.damage,
                    DamageKind::Magical,
                ));
            }
            self.apply_ability_stat_mod(
                e,
                ModifierKind::Control {
                    control: dotaoss_core::Control::Stun,
                    effect: EffectId::STUNNED,
                },
                Some(ship.owner),
                AbilityId::GHOSTSHIP,
                Some(ship.stun_ticks),
            );
        }
    }

    fn tick_kunkka_cannonballs(&mut self) {
        if self.kunkka.cannonballs.is_empty() {
            return;
        }
        let balls = std::mem::take(&mut self.kunkka.cannonballs);
        let mut kept: Vec<GhostshipCannonball> = Vec::with_capacity(balls.len());
        let mut struck: Vec<(Entity, u32, Entity)> = Vec::new();
        for mut b in balls {
            if b.distance_left <= Fixed::ZERO {
                continue;
            }
            let prev = b.pos;
            let step = b.speed_per_tick.min(b.distance_left).max(Fixed::EPSILON);
            let next = step_along(prev, b.dir, step);
            b.pos = next;
            b.distance_left = (b.distance_left - step).max(Fixed::ZERO);

            let rad = rules::units(b.radius);
            let candidates: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&e| {
                    !b.hit.contains(&e)
                        && !struck.contains(&(b.owner, b.fired_at, e))
                        && self.valid_area_enemy(b.team, e, true)
                })
                .collect();
            for e in candidates {
                let hull = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
                let reach = rad + hull;
                let reach_sq = i64::from(reach.raw) * i64::from(reach.raw);
                if self
                    .pos(e)
                    .is_some_and(|p| segment_distance_squared(p, prev, next) <= reach_sq)
                {
                    struck.push((b.owner, b.fired_at, e));
                    if b.damage > 0 {
                        self.hits.push_back(Hit::spell_damage(
                            Some(b.owner),
                            Some(Inflictor::Ability(AbilityId::GHOSTSHIP)),
                            e,
                            b.damage,
                            DamageKind::Magical,
                        ));
                    }
                }
            }
            if b.distance_left > Fixed::ZERO {
                kept.push(b);
            }
        }
        for ball in &mut kept {
            let own = struck
                .iter()
                .filter(|&&(owner, fired_at, _)| (owner, fired_at) == (ball.owner, ball.fired_at));
            ball.hit.extend(own.map(|&(.., unit)| unit));
        }
        self.kunkka.cannonballs = kept;
    }

    fn tick_kunkka_rum_pools(&mut self) {
        if self.kunkka.rum_pools.is_empty() {
            return;
        }
        let pools = std::mem::take(&mut self.kunkka.rum_pools);
        let mut kept = Vec::with_capacity(pools.len());
        for mut pool in pools {
            if !self.alive(pool.target) {
                continue;
            }
            if !pool.delay_active {
                kept.push(pool);
                continue;
            }
            if pool.next_beat_in <= 1 && pool.beats_done < pool.total_beats {
                let prev = i32::from(pool.beats_done);
                let next = prev + 1;
                let total = i32::from(pool.total_beats).max(1);
                let dmg = pool.delay_total_damage.mul_ratio(next, total)
                    - pool.delay_total_damage.mul_ratio(prev, total);
                pool.beats_done += 1;
                pool.next_beat_in = rules::TICKS_PER_SECOND as u16;
                if dmg > Fixed::ZERO {
                    let mut hit = Hit::spell_damage(
                        Some(pool.source),
                        Some(Inflictor::Ability(AbilityId::ADMIRALS_RUM)),
                        pool.target,
                        dmg,
                        DamageKind::Pure,
                    )
                    .unamplified()
                    .with_removal(true);
                    hit.spares = true;
                    self.hits.push_back(hit);
                }
            } else {
                pool.next_beat_in = pool.next_beat_in.saturating_sub(1);
            }
            pool.delay_ticks_left = pool.delay_ticks_left.saturating_sub(1);
            if pool.delay_ticks_left > 0 && pool.beats_done < pool.total_beats {
                kept.push(pool);
            }
        }
        self.kunkka.rum_pools = kept;
    }

    #[inline(never)]
    pub(crate) fn teardown_kunkka(&mut self, entity: Entity, full: bool) {
        self.kunkka.rum_pools.retain(|p| p.target != entity);
        self.kunkka
            .x_marks
            .retain(|m| m.target != entity && (!full || m.caster != entity));
        if full {
            self.kunkka.torrents.retain(|t| t.owner != entity);
            self.kunkka.tidal_waves.retain(|w| w.owner != entity);
            self.kunkka.ghostships.retain(|s| s.owner != entity);
            self.kunkka.cannonballs.retain(|b| b.owner != entity);
        }
    }
}

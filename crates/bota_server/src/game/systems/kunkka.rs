//! Kunkka's abilities: Torrent, Tidebringer, X Marks the Spot / Return,
//! Admiral's Rum (innate), Tidal Wave (Aghanim's Shard), and Ghostship.

use bota_core::heroes::kunkka::data::{
    KUNKKA_ADMIRALS_RUM, KUNKKA_GHOSTSHIP, KUNKKA_TIDAL_WAVE, KUNKKA_TIDEBRINGER, KUNKKA_TORRENT,
    KUNKKA_X_MARKS_THE_SPOT,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind, StatDelta, Strike, clamp_to_map, facing_towards,
    isqrt64, per_tick, point_ahead, rules, segment_distance_squared,
};
use bota_proto::{AbilityId, Angle, DamageKind, EffectId, Fixed, Inflictor, Target, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{
    CooldownAdjust, Entity, Hit, Landed, Modifier, Push, PushPhase, RemovalReason,
    TidebringerStrike, World,
};

const MAX_TORRENTS: usize = 64;
const MAX_X_MARKS: usize = 32;
const MAX_TIDAL_WAVES: usize = 16;
const MAX_GHOSTSHIPS: usize = 32;
const MAX_CANNONBALLS: usize = 128;
const MAX_RUM_POOLS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingTorrent {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub delay_left: u32,
    pub total_damage: i32,
    pub damage_amp_bp: i32,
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

state_hash!(PendingTorrent {
    owner,
    team,
    center,
    radius,
    delay_left,
    total_damage,
    damage_amp_bp,
    stun_ticks,
    slow_ticks,
    slow_pct,
    tick_interval,
    erupted,
    active_ticks_left,
    next_beat_in,
    total_beats,
    beats_done,
    victims
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XMarkRecord {
    pub caster: Entity,
    pub target: Entity,
    pub mark_pos: Vec2,
    pub is_ally: bool,
}

state_hash!(XMarkRecord {
    caster,
    target,
    mark_pos,
    is_ally
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveTidalWave {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub dir: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub knockback_dist: i32,
    pub knockback_ticks: u32,
    pub hit: Vec<Entity>,
}

state_hash!(ActiveTidalWave {
    owner,
    team,
    pos,
    dir,
    distance_left,
    speed_per_tick,
    radius,
    damage,
    damage_amp_bp,
    knockback_dist,
    knockback_ticks,
    hit
});

#[derive(Clone, Debug, PartialEq, Eq)]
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
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub rum_duration: u32,
    pub rum_absorb_pct: i16,
    pub rum_ms_pct: i16,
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
    pub base_cannon_rotation: i32,
    pub rotation_per_cannon: i32,
    pub initial_cannon_offset: i32,
    pub distance_between_cannons: i32,
}

state_hash!(ActiveGhostship {
    owner,
    team,
    pos,
    crash_pos,
    dir,
    delay_left,
    distance_left,
    speed_per_tick,
    width,
    damage,
    damage_amp_bp,
    stun_ticks,
    rum_duration,
    rum_absorb_pct,
    rum_ms_pct,
    rum_granted,
    fire_cannons,
    cannon_volleys_left,
    cannon_next_in,
    cannon_interval,
    cannon_damage,
    cannon_speed_per_tick,
    cannon_distance,
    cannon_radius,
    cannon_count,
    base_cannon_rotation,
    rotation_per_cannon,
    initial_cannon_offset,
    distance_between_cannons
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GhostshipCannonball {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub dir: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub hit: Vec<Entity>,
}

state_hash!(GhostshipCannonball {
    owner,
    team,
    pos,
    dir,
    distance_left,
    speed_per_tick,
    radius,
    damage,
    damage_amp_bp,
    hit
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RumPool {
    pub target: Entity,
    pub source: Entity,
    pub absorb_pct: i16,
    pub stored_damage: i32,
    pub delay_active: bool,
    pub delay_ticks_left: u32,
    pub next_beat_in: u16,
    pub total_beats: u16,
    pub beats_done: u16,
    pub delay_total_damage: i32,
}

state_hash!(RumPool {
    target,
    source,
    absorb_pct,
    stored_damage,
    delay_active,
    delay_ticks_left,
    next_beat_in,
    total_beats,
    beats_done,
    delay_total_damage
});

/// Match-scoped Kunkka runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KunkkaState {
    pub torrents: Vec<PendingTorrent>,
    pub x_marks: Vec<XMarkRecord>,
    pub tidal_waves: Vec<ActiveTidalWave>,
    pub ghostships: Vec<ActiveGhostship>,
    pub cannonballs: Vec<GhostshipCannonball>,
    pub rum_pools: Vec<RumPool>,
}

impl StateHash for KunkkaState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.torrents.is_empty()
            && self.x_marks.is_empty()
            && self.tidal_waves.is_empty()
            && self.ghostships.is_empty()
            && self.cannonballs.is_empty()
            && self.rum_pools.is_empty()
        {
            return;
        }
        fnv.u8(0x92);
        self.torrents.state_hash(fnv);
        self.x_marks.state_hash(fnv);
        self.tidal_waves.state_hash(fnv);
        self.ghostships.state_hash(fnv);
        self.cannonballs.state_hash(fnv);
        self.rum_pools.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for KunkkaState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            torrents: Vec::new(),
            x_marks: vec![XMarkRecord {
                caster: crate::engine::Specimen::low(),
                target: crate::engine::Specimen::high(),
                mark_pos: Vec2::ZERO,
                is_ally: false,
            }],
            tidal_waves: Vec::new(),
            ghostships: Vec::new(),
            cannonballs: Vec::new(),
            rum_pools: Vec::new(),
        }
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
        let data = &KUNKKA_TORRENT;
        let radius = self.ab_int(caster, data, "radius", idx);
        let delay = self.ab_ticks(caster, data, "delay", idx).max(1);
        let total_damage = self.ab_int(caster, data, "torrent_damage", idx);
        let stun_ticks = self.ab_ticks(caster, data, "stun_duration", idx).max(1);
        let slow_ticks = self.ab_ticks(caster, data, "slow_duration", idx);
        let slow_pct = self.ab_int(caster, data, "movespeed_bonus", idx) as i16;
        let tick_interval = self
            .ab_ticks(caster, data, "damage_tick_interval", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let total_beats = (stun_ticks / u32::from(tick_interval)).max(1) as u16;
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        self.add_fow_viewer(
            side,
            to,
            self.ab_aoe(caster, data, "radius", idx),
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
            damage_amp_bp: amp,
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
            || self.broken(by)
            || !self.proc_target(by, on)
        {
            return None;
        }
        let level = usize::from(slot.level - 1).min(3);
        Some(TidebringerStrike {
            bonus_damage: self.ab_int(by, &KUNKKA_TIDEBRINGER, "damage_bonus", level),
            armor_pierce_pct: self
                .ab_int(by, &KUNKKA_TIDEBRINGER, "pierces_armor", level)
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
        let data = &KUNKKA_TIDEBRINGER;
        let cleave_pct = self.ab_int(by, data, "cleave_damage", idx);
        let start_w = self.ab_int(by, data, "cleave_starting_width", idx);
        let end_w = self.ab_int(by, data, "cleave_ending_width", idx);
        let dist = self.ab_int(by, data, "cleave_distance", idx);
        let slow_pct = self.ab_int(by, data, "movespeed_slow", idx) as i16;
        let slow_ticks = self.ab_ticks(by, data, "movespeed_slow_duration", idx);
        let cleaved = self.cleave(
            by,
            Inflictor::Ability(ab),
            blow,
            Strike::Cleave {
                hero_pct: cleave_pct,
                creep_pct: cleave_pct,
                start_radius: start_w,
                end_radius: end_w,
                distance: self.widened_of(by, dist).to_int(),
            },
        );

        // L10L Tidebringer slow on primary target + all cleaved units.
        if slow_pct < 0 && slow_ticks > 0 {
            let mut slow_targets = cleaved;
            if self.alive(on) {
                slow_targets.push(on);
            }
            for victim in slow_targets {
                if !self.is_debuff_immune(victim)
                    && !self.stats.get(victim).is_some_and(|s| s.spell_immune)
                {
                    self.apply_ability_mod(
                        victim,
                        ModifierKind::StatMod {
                            effect: EffectId::TIDEBRINGER_SLOW,
                            dispel: CoreDispel::Basic,
                            stackable: false,
                            delta: StatDelta {
                                move_speed_pct: slow_pct,
                                ..StatDelta::ZERO
                            },
                            flags: ModFlags::NONE,
                        },
                        Some(by),
                        ab,
                        Some(slow_ticks),
                    );
                    self.refresh_stats_of(victim);
                }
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
        let data = &KUNKKA_X_MARKS_THE_SPOT;
        let dur = if is_ally {
            self.ab_ticks(caster, data, "allied_duration", idx).max(1)
        } else {
            self.ab_ticks(caster, data, "duration", idx).max(1)
        };
        let fow_range = self.ab_int(caster, data, "fow_range", idx);
        let fow_ticks = self.ab_ticks(caster, data, "fow_duration", idx);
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
        self.apply_ability_mod(
            on,
            ModifierKind::StatMod {
                effect: EffectId::X_MARKS_THE_SPOT,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(caster),
            ab,
            Some(dur),
        );
        self.refresh_stats_of(on);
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
        if !rec.is_ally
            && (self.is_debuff_immune(rec.target)
                || self.stats.get(rec.target).is_some_and(|s| s.spell_immune))
        {
            return;
        }
        let landing = self.resolve_landing_for(rec.target, rec.mark_pos).at;
        if let Some(tr) = self.transform.get_mut(rec.target) {
            tr.pos = landing;
        }
        self.forget_walk(rec.target);
        self.refresh_stats_of(rec.target);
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
        let speed = self.ab_int(caster, data, "speed", 0).max(1);
        let radius = self.ab_int(caster, data, "radius", 0);
        let damage = self.ab_int(caster, data, "damage", 0);
        let duration = self.ab_ticks(caster, data, "duration", 0).max(1);
        let wave_dist = self.ab_int(caster, data, "wave_distance_tooltip", 0).max(1);
        let kb_dist = self.ab_int(caster, data, "knockback_distance", 0);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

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
            damage_amp_bp: amp,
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
            .ab_int(caster, &KUNKKA_GHOSTSHIP, "fleet_count", idx)
            .max(1) as u32;
        let fleet_interval = self.ab_ticks(caster, &KUNKKA_GHOSTSHIP, "fleet_interval", idx);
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
        let int = |key| self.ab_int(caster, &KUNKKA_GHOSTSHIP, key, idx);
        let ticks = |key| self.ab_ticks(caster, &KUNKKA_GHOSTSHIP, key, idx);
        let dir = unit_dir(from, to, self.facing_of(caster));
        let ship_dist = int("ghostship_distance").max(1);
        let ship_speed = int("ghostship_speed").max(1);
        let width = int("ghostship_width");
        let stun_ticks = ticks("stun_duration").max(1);
        let damage = int("AbilityDamage");
        let rum_factor = int("rum_factor").max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        let (rum_duration, rum_absorb_pct, rum_ms_pct) =
            self.admirals_rum_values(caster, rum_factor);
        let fire_cannons = int("fire_cannons") > 0;
        let cannon_dmg_pct = int("cannon_ball_damage_pct");
        let cannon_damage = damage * cannon_dmg_pct / 100;
        let cannon_dist = int("cannon_ball_distance").max(1);
        let cannon_speed = int("cannon_ball_speed").max(1);
        let cannon_radius = int("cannon_ball_radius").max(1);
        let cannon_count = int("cannon_count").clamp(1, 8) as u8;
        let cannon_volleys = int("num_cannon_volleys").clamp(1, 8) as u8;
        let cannon_interval = ticks("cannon_fire_interval").clamp(1, u32::from(u16::MAX)) as u16;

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
            damage_amp_bp: amp,
            stun_ticks,
            rum_duration,
            rum_absorb_pct,
            rum_ms_pct,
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
            base_cannon_rotation: int("base_cannon_rotation"),
            rotation_per_cannon: int("rotation_per_cannon"),
            initial_cannon_offset: int("initial_cannon_offset"),
            distance_between_cannons: int("distance_between_cannons"),
        }
    }

    fn admirals_rum_values(&self, caster: Entity, rum_factor: i32) -> (u32, i16, i16) {
        let base_rum_dur = self
            .ab_ticks(caster, &KUNKKA_ADMIRALS_RUM, "buff_duration", 0)
            .max(1);
        let base_rum_absorb = self.ab_int(caster, &KUNKKA_ADMIRALS_RUM, "ghostship_absorb", 0);
        let base_rum_ms = self
            .ab_val(caster, &KUNKKA_ADMIRALS_RUM, "movespeed_bonus", 0)
            .0
            / 1000;
        let rum_duration = base_rum_dur.saturating_mul(rum_factor as u32);
        let rum_absorb_pct = (base_rum_absorb * rum_factor).clamp(0, 80) as i16;
        let rum_ms_pct = (base_rum_ms * rum_factor).clamp(0, 100) as i16;
        (rum_duration, rum_absorb_pct, rum_ms_pct)
    }

    /// Applies Admiral's Rum / Ghostship Rum damage-absorb buff to `target`.
    fn apply_rum_absorb(
        &mut self,
        source: Entity,
        target: Entity,
        ability: AbilityId,
        duration_ticks: u32,
        absorb_pct: i16,
        ms_pct: i16,
    ) {
        if !self.alive(target) || duration_ticks == 0 {
            return;
        }
        let mut remaining = duration_ticks;
        if let Some(rum) = self.modifiers.get_mut(target).and_then(|mods| {
            mods.0.iter_mut().find(|held| {
                held.ticks_left != Some(0)
                    && held.kind.effect_id() == EffectId::GHOSTSHIP_RUM_ABSORB
            })
        }) && let ModifierKind::StatMod { delta, .. } = rum.kind
        {
            remaining = remaining.max(rum.ticks_left.unwrap_or(0));
            if -delta.incoming_damage_pct > absorb_pct {
                rum.ticks_left = Some(remaining);
                rum.ticks_total = Some(remaining.max(rum.ticks_total.unwrap_or(0)));
                return;
            }
        }
        self.apply_ability_mod(
            target,
            ModifierKind::StatMod {
                effect: EffectId::GHOSTSHIP_RUM_ABSORB,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: ms_pct,
                    incoming_damage_pct: -absorb_pct,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(source),
            ability,
            Some(remaining),
        );
        self.record_rum_absorption(source, target, absorb_pct);
        self.refresh_stats_of(target);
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
                stored_damage: 0,
                delay_active: false,
                delay_ticks_left: 0,
                next_beat_in: 0,
                total_beats: 0,
                beats_done: 0,
                delay_total_damage: 0,
            });
        }
    }

    /// On-damage hook: tracks absorbed damage for units wearing `GHOSTSHIP_RUM_ABSORB` and
    /// triggers Admiral's Rum innate when a hero drops below `damage_threshold`% HP.
    pub(crate) fn on_damage_kunkka(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.removal || blow.amount <= 0 {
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
                .find(|p| p.target == target && !p.delay_active)
            {
                let pct = i32::from(pool.absorb_pct).clamp(0, 95);
                if pct > 0 {
                    let absorbed =
                        (i64::from(blow.amount) * i64::from(pct) / i64::from(100 - pct)) as i32;
                    pool.stored_damage = pool.stored_damage.saturating_add(absorbed.max(1));
                }
            }
            if blow
                .source
                .is_some_and(|source| self.is_hero(source) && self.foes(source, target))
            {
                self.try_trigger_admirals_rum(target);
            }
        }
    }

    fn try_trigger_admirals_rum(&mut self, target: Entity) {
        // Trigger Admiral's Rum innate if below threshold HP, off cooldown, not broken/illusion.
        if !self.has_ability_or_innate(target, AbilityId::ADMIRALS_RUM)
            || self.wears_illusion(target)
            || self.broken(target)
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
            self.health.get(target).map(|h| h.hp.to_int()),
            self.stats.get(target).map(|s| s.max_hp.to_int()),
        ) else {
            return;
        };
        let threshold = self.ab_int(target, &KUNKKA_ADMIRALS_RUM, "damage_threshold", 0);
        if max_hp <= 0 || hp * 100 > max_hp * threshold {
            return;
        }
        let cd_ticks = self.ab_ticks(target, &KUNKKA_ADMIRALS_RUM, "AbilityCooldown", 0);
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
        if pool.stored_damage <= 0 {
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
        self.apply_ability_mod(
            unit,
            ModifierKind::StatMod {
                effect: EffectId::GHOSTSHIP_RUM_DELAY,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(pool.source),
            AbilityId::ADMIRALS_RUM,
            Some(dur),
        );
        self.refresh_stats_of(unit);
    }

    /// Per-tick Kunkka update: advances Torrents, Tidal Waves, Ghostships, Cannonballs, and
    /// delayed Rum damage pools.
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
                let prev = i32::from(tor.beats_done);
                let next = prev + 1;
                let total = i32::from(tor.total_beats).max(1);
                let beat_dmg =
                    (tor.total_damage * next) / total - (tor.total_damage * prev) / total;
                tor.beats_done += 1;
                tor.next_beat_in = tor.tick_interval;
                if beat_dmg > 0 {
                    for &v in &tor.victims {
                        if self.alive(v)
                            && !self
                                .stats
                                .get(v)
                                .is_some_and(|s| s.invulnerable || s.out_of_world)
                        {
                            self.hits.push_back(Hit::spell(
                                Some(tor.owner),
                                Some(Inflictor::Ability(AbilityId::TORRENT)),
                                v,
                                beat_dmg,
                                DamageKind::Magical,
                                tor.damage_amp_bp,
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
        let enemies = self.enemies_in_radius(tor.owner, tor.center, tor.radius, true);
        tor.victims = enemies.clone();
        for e in enemies {
            let immune =
                self.is_debuff_immune(e) || self.stats.get(e).is_some_and(|s| s.spell_immune);
            if !immune {
                self.apply_ability_mod(
                    e,
                    ModifierKind::StatMod {
                        effect: EffectId::TORRENT_STUN,
                        dispel: CoreDispel::Strong,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::STUNNED,
                    },
                    Some(tor.owner),
                    AbilityId::TORRENT,
                    Some(tor.stun_ticks),
                );
                if tor.slow_pct < 0 && tor.slow_ticks > 0 {
                    self.apply_ability_mod(
                        e,
                        ModifierKind::StatMod {
                            effect: EffectId::TORRENT_SLOW,
                            dispel: CoreDispel::Basic,
                            stackable: false,
                            delta: StatDelta {
                                move_speed_pct: tor.slow_pct,
                                ..StatDelta::ZERO
                            },
                            flags: ModFlags::NONE,
                        },
                        Some(tor.owner),
                        AbilityId::TORRENT,
                        Some(tor.stun_ticks.saturating_add(tor.slow_ticks)),
                    );
                }
                self.refresh_stats_of(e);
            }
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

            let half_w = self.widened_of(w.owner, w.radius / 2);
            let candidates: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&e| !w.hit.contains(&e) && self.valid_area_enemy(w.team, e, true))
                .collect();
            for e in candidates {
                let hull = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
                let reach = half_w + hull;
                let reach_sq = i64::from(reach.raw) * i64::from(reach.raw);
                if self
                    .pos(e)
                    .is_some_and(|p| segment_distance_squared(p, prev, next) <= reach_sq)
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
            self.hits.push_back(Hit::spell(
                Some(w.owner),
                Some(Inflictor::Ability(AbilityId::TIDAL_WAVE)),
                e,
                w.damage,
                DamageKind::Magical,
                w.damage_amp_bp,
            ));
        }
        let immune = self.is_debuff_immune(e) || self.stats.get(e).is_some_and(|s| s.spell_immune);
        if !immune
            && !self.stats.get(e).is_some_and(|s| s.forced_move_immune)
            && let Some(epos) = self.pos(e)
        {
            let aim = step_along(epos, w.dir, rules::units(w.knockback_dist));
            let speed = rules::units(
                (i64::from(w.knockback_dist) * i64::from(rules::TICKS_PER_SECOND)
                    / i64::from(w.knockback_ticks.max(1)))
                .max(1) as i32,
            );
            self.push.insert(
                e,
                Push {
                    source: w.owner,
                    inflictor: Inflictor::Ability(AbilityId::TIDAL_WAVE),
                    team: w.team,
                    aim,
                    speed,
                    clear: epos,
                    effect: Some(EffectId::TIDAL_WAVE_KNOCKBACK),
                    phase: PushPhase::Ground,
                    stuns: true,
                },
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
                    team: ship.team,
                    pos: step_along(ship.pos, ship.dir, rules::units(offset)),
                    dir: point_ahead(Vec2::ZERO, angle, Fixed::ONE),
                    distance_left: ship.cannon_distance,
                    speed_per_tick: ship.cannon_speed_per_tick,
                    radius: ship.cannon_radius,
                    damage: ship.cannon_damage,
                    damage_amp_bp: ship.damage_amp_bp,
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
                        ship.rum_ms_pct,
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
        let enemies = self.enemies_in_radius(ship.owner, ship.crash_pos, ship.width, true);
        for e in enemies {
            if ship.damage > 0 {
                self.hits.push_back(Hit::spell(
                    Some(ship.owner),
                    Some(Inflictor::Ability(AbilityId::GHOSTSHIP)),
                    e,
                    ship.damage,
                    DamageKind::Magical,
                    ship.damage_amp_bp,
                ));
            }
            let immune =
                self.is_debuff_immune(e) || self.stats.get(e).is_some_and(|s| s.spell_immune);
            if !immune {
                self.apply_ability_mod(
                    e,
                    ModifierKind::Control {
                        control: bota_core::Control::Stun,
                        effect: EffectId::STUNNED,
                    },
                    Some(ship.owner),
                    AbilityId::GHOSTSHIP,
                    Some(ship.stun_ticks),
                );
                self.refresh_stats_of(e);
            }
        }
    }

    fn tick_kunkka_cannonballs(&mut self) {
        if self.kunkka.cannonballs.is_empty() {
            return;
        }
        let balls = std::mem::take(&mut self.kunkka.cannonballs);
        let mut kept = Vec::with_capacity(balls.len());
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
                .filter(|&e| !b.hit.contains(&e) && self.valid_area_enemy(b.team, e, true))
                .collect();
            for e in candidates {
                let hull = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
                let reach = rad + hull;
                let reach_sq = i64::from(reach.raw) * i64::from(reach.raw);
                if self
                    .pos(e)
                    .is_some_and(|p| segment_distance_squared(p, prev, next) <= reach_sq)
                {
                    b.hit.push(e);
                    if b.damage > 0 {
                        self.hits.push_back(Hit::spell(
                            Some(b.owner),
                            Some(Inflictor::Ability(AbilityId::GHOSTSHIP)),
                            e,
                            b.damage,
                            DamageKind::Magical,
                            b.damage_amp_bp,
                        ));
                    }
                }
            }
            if b.distance_left > Fixed::ZERO {
                kept.push(b);
            }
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
                let dmg = (pool.delay_total_damage * next) / total
                    - (pool.delay_total_damage * prev) / total;
                pool.beats_done += 1;
                pool.next_beat_in = rules::TICKS_PER_SECOND as u16;
                if dmg > 0 {
                    let mut hit = Hit::spell(
                        Some(pool.source),
                        Some(Inflictor::Ability(AbilityId::ADMIRALS_RUM)),
                        pool.target,
                        dmg,
                        DamageKind::Pure,
                        rules::NOMINAL_BP,
                    )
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

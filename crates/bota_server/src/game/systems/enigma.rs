//! Enigma (`npc_dota_hero_enigma`) abilities: Malefice, Demonic Summoning,
//! Midnight Pulse, Event Horizon (innate), and Black Hole.

use bota_core::heroes::enigma::{
    DEMONIC_CONVERSION_HEALTH_COST, EIDOLON_UNIT, EVENT_HORIZON_VISION_CONE,
};
use bota_core::{
    Dispel as CoreDispel, Lv, ModFlags, ModifierKind as Mk, StatDelta, heading_of, move_towards,
    per_tick, point_ahead, rules,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team, Vec2,
};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{CooldownAdjust, GroundZone, Hit, RemovalReason, StatBonus, World};
use bota_core::heroes::enigma::data::{
    ENIGMA_BLACK_HOLE_V, ENIGMA_DEMONIC_CONVERSION_V, ENIGMA_EVENT_HORIZON_V, ENIGMA_MALEFICE_V,
    ENIGMA_MIDNIGHT_PULSE_V,
};

const MAX_MALEFICES: usize = 24;
const MAX_EIDOLONS_PER_OWNER: usize = 18;
const MAX_EIDOLONS_GLOBAL: usize = 64;
const MAX_BLACK_HOLES: usize = 10;

/// Active Malefice repeating stun/damage instance tracker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MaleficeTrack {
    pub caster: Entity,
    pub target: Entity,
    pub instances_left: u8,
    pub tick_rate: u16,
    pub next_tick_in: u16,
    pub stun_ticks: u16,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub eidolon_spawns: u8,
}

/// Tracked Eidolon summon for split-after-6-attacks mechanic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EidolonTrack {
    pub entity: Entity,
    pub owner: Entity,
    pub level: u8,
    pub attacks_done: u8,
    pub split_at: u8,
    pub can_split: bool,
    pub life_extension_ticks: u32,
}

/// Active Black Hole channel state.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BlackHoleChannel {
    pub caster: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub pull_per_tick: Fixed,
    pub tick_interval: u16,
    pub next_dmg_in: u16,
    pub pulses: u16,
    pub dps: i32,
    pub damage_amp_bp: i32,
    pub vision_radius: i32,
    pub scepter_pct_damage: i32,
    pub scepter_radius: i32,
    pub scepter_drag_per_tick: Fixed,
    pub pulled: Vec<(Entity, Vec2)>,
}

/// Match-scoped Enigma runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x61)]
pub struct EnigmaState {
    pub malefices: Vec<MaleficeTrack>,
    pub eidolons: Vec<EidolonTrack>,
    pub black_holes: Vec<BlackHoleChannel>,
}

impl EnigmaState {
    pub fn is_idle(&self) -> bool {
        let Self {
            malefices,
            eidolons,
            black_holes,
        } = self;
        malefices.is_empty() && eidolons.is_empty() && black_holes.is_empty()
    }
}
impl World {
    pub(in crate::game) fn pulse_midnight_pulse(&mut self, zone: &GroundZone, reach: Fixed) {
        let with = Inflictor::Ability(zone.ability);
        let candidates = self.take_entity_snapshot();
        let base_dps = zone.damage;
        let hp_pct = i64::from(zone.modifier_ticks);
        for unit in candidates.iter().copied() {
            if !self.valid_area_enemy(zone.team, unit, true)
                || self.modifiers.get(unit).is_some_and(|mods| {
                    mods.active()
                        .any(|m| m.kind.effect_id() == Ef::ENIGMA_MIDNIGHT_PULSE)
                })
            {
                continue;
            }
            let hull = self.hull.get(unit).map_or(Fixed::ZERO, |h| h.bound);
            if !self
                .pos(unit)
                .is_some_and(|p| p.within(zone.center, reach + hull))
            {
                continue;
            }
            let cur_hp = self.health.get(unit).map_or(0, |h| h.hp.to_int().max(0));
            // Midnight Pulse ticks every 0.5s (half of per-second base + current-HP% damage).
            let per_sec = i64::from(base_dps) + (i64::from(cur_hp) * hp_pct) / 100;
            let pulse_dmg = (per_sec / 2).max(1) as i32;
            let hit = Hit::spell(
                Some(zone.owner),
                Some(with),
                unit,
                pulse_dmg,
                zone.damage_kind,
                zone.damage_amp_bp,
            )
            .with_pierces_immunity(true);
            self.hits.push_back(hit);
            self.apply_ability_mod(
                unit,
                Mk::StatMod {
                    effect: Ef::ENIGMA_MIDNIGHT_PULSE,
                    dispel: bota_core::Dispel::No,
                    stackable: false,
                    delta: bota_core::StatDelta::ZERO,
                    flags: bota_core::ModFlags::NONE,
                },
                Some(zone.owner),
                zone.ability,
                Some(u32::from(zone.interval_ticks).max(1)),
            );
        }
        self.recycle_entity_snapshot(candidates);
    }

    /// Q — Malefice: repeating timed Stun + Magical damage ticks (Linken's/Lotus handled once by
    /// `BlockTiming::Cast` in `cast.rs`; BKB takes Magical damage without stun; Shard spawns an
    /// Eidolon and adds +0.3s stun per proc).
    pub(crate) fn cast_malefice(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::MALEFICE, target, None, false) else {
            return false;
        };
        let tick_rate = self
            .lv_ticks(caster, &ENIGMA_MALEFICE_V.tick_rate, lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let stun_ticks = self
            .lv_ticks(caster, &ENIGMA_MALEFICE_V.stun_duration, lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let damage = self.lv_int(caster, &ENIGMA_MALEFICE_V.damage, lvl);
        let instances = self
            .lv_int(caster, &ENIGMA_MALEFICE_V.stun_instances, lvl)
            .clamp(1, i32::from(u8::MAX)) as u8;
        let eidolon_spawns = self
            .lv_int(caster, &ENIGMA_MALEFICE_V.eidolon_spawns_per_tick, lvl)
            .clamp(0, i32::from(u8::MAX)) as u8;
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        // Fire instance 1 immediately.
        self.fire_malefice_proc(caster, uc.target, damage, amp, stun_ticks, eidolon_spawns);

        // Schedule remaining instances with Basic-dispellable tracker modifier.
        let remaining = instances.saturating_sub(1);
        if remaining > 0 {
            let total_dur = u32::from(remaining) * u32::from(tick_rate) + 1;
            self.apply_ability_stat_mod(
                uc.target,
                Mk::StatMod {
                    effect: Ef::ENIGMA_MALEFICE,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                },
                Some(caster),
                Ab::MALEFICE,
                Some(total_dur),
            );
            self.enigma
                .malefices
                .retain(|m| !(m.caster == caster && m.target == uc.target));
            if self.enigma.malefices.len() >= MAX_MALEFICES {
                self.enigma.malefices.remove(0);
            }
            self.enigma.malefices.push(MaleficeTrack {
                caster,
                target: uc.target,
                instances_left: remaining,
                tick_rate,
                next_tick_in: tick_rate,
                stun_ticks,
                damage,
                damage_amp_bp: amp,
                eidolon_spawns,
            });
        }
        true
    }

    fn fire_malefice_proc(
        &mut self,
        caster: Entity,
        target: Entity,
        damage: i32,
        amp: i32,
        stun_ticks: u16,
        eidolon_spawns: u8,
    ) {
        if !self.alive(target) {
            return;
        }
        if damage > 0 {
            self.push_spell_hit(Some(caster), Ab::MALEFICE, target, damage, Dk::Magical, amp);
        }
        // Build 6997: under debuff immunity the stun still lands with its
        // own timer and stays dormant; it takes hold if immunity ends first.
        self.apply_ability_stat_mod(
            target,
            Mk::Stunned,
            Some(caster),
            Ab::MALEFICE,
            Some(u32::from(stun_ticks)),
        );
        if eidolon_spawns > 0
            && self.is_hero(target)
            && self.alive(caster)
            && let Some(tpos) = self.pos(target)
        {
            let dc_lvl = usize::from(self.carried_level(caster, Ab::DEMONIC_CONVERSION).max(1) - 1);
            let dur = self
                .lv_ticks(
                    caster,
                    &ENIGMA_DEMONIC_CONVERSION_V.ability_duration,
                    dc_lvl,
                )
                .max(1);
            for i in 0..eidolon_spawns {
                let ang = Angle {
                    brads: u16::from(i).wrapping_mul(16_384).wrapping_add(4096),
                };
                let spot = bota_core::clamp_to_map(point_ahead(tpos, ang, rules::units(90)));
                self.spawn_eidolon(caster, spot, dc_lvl, dur, false);
            }
        }
    }

    /// W — Demonic Summoning: summons 3 Eidolons (+4 with L25L) that split into 2 after 6 attacks
    /// (bounded per-owner cap, clean teardown on ResetHero).
    pub(crate) fn cast_demonic_conversion(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some((_, to, _)) =
            self.validate_point_cast(caster, Ab::DEMONIC_CONVERSION, target, None)
        else {
            return false;
        };
        let count = self
            .lv_int(caster, &ENIGMA_DEMONIC_CONVERSION_V.spawn_count, lvl)
            .max(1) as usize;
        let offset = self
            .lv_int(caster, &ENIGMA_DEMONIC_CONVERSION_V.spawn_offset, lvl)
            .max(1);
        let dur = self
            .lv_ticks(caster, &ENIGMA_DEMONIC_CONVERSION_V.ability_duration, lvl)
            .max(1);

        let cost =
            DEMONIC_CONVERSION_HEALTH_COST[lvl.min(DEMONIC_CONVERSION_HEALTH_COST.len() - 1)];
        if let Some(hp) = self.health.get_mut(caster) {
            hp.hp = (hp.hp - Fixed::from_int(cost)).max(Fixed::ONE);
        }

        for i in 0..count {
            let brads = ((i as i32) * 65_536 / (count as i32)) as u16;
            let spot =
                bota_core::clamp_to_map(point_ahead(to, Angle { brads }, rules::units(offset)));
            self.spawn_eidolon(caster, spot, lvl, dur, true);
        }
        true
    }

    fn spawn_eidolon(
        &mut self,
        owner: Entity,
        spot: Vec2,
        lvl: usize,
        duration_ticks: u32,
        can_split: bool,
    ) {
        let eidolon = self.spawn_timed_summon(
            owner,
            Ab::DEMONIC_CONVERSION,
            &EIDOLON_UNIT,
            spot,
            duration_ticks,
            None,
            MAX_EIDOLONS_PER_OWNER,
        );
        if !can_split {
            let keep = 100
                - self.lv_int(
                    owner,
                    &ENIGMA_DEMONIC_CONVERSION_V.non_splitting_bounty_reduction,
                    lvl,
                );
            if let Some(bounty) = self.bounty.get_mut(eidolon) {
                bounty.gold.min = bounty.gold.min * keep / 100;
                bounty.gold.max = bounty.gold.max * keep / 100;
                bounty.xp = bounty.xp * keep / 100;
            }
        }
        self.apply_eidolon_stats(eidolon, owner, lvl);
        self.ensure_stats(eidolon);
        self.fill_pools(eidolon);

        let split_at = self
            .lv_int(owner, &ENIGMA_DEMONIC_CONVERSION_V.split_attack_count, lvl)
            .clamp(1, i32::from(u8::MAX)) as u8;
        let life_extension_ticks =
            self.lv_ticks(owner, &ENIGMA_DEMONIC_CONVERSION_V.life_extension, lvl);
        if self.enigma.eidolons.len() >= MAX_EIDOLONS_GLOBAL {
            self.enigma.eidolons.remove(0);
        }
        self.enigma.eidolons.push(EidolonTrack {
            entity: eidolon,
            owner,
            level: lvl as u8,
            attacks_done: 0,
            split_at,
            can_split,
            life_extension_ticks,
        });
    }

    fn apply_eidolon_stats(&mut self, eidolon: Entity, owner: Entity, lvl: usize) {
        let conversion = &ENIGMA_DEMONIC_CONVERSION_V;
        let value = |value: &Lv| self.lv_int(owner, value, lvl);
        let hp_pct = value(&conversion.current_health_pct);
        let owner_hp = self.health.get(owner).map_or(Fixed::ZERO, |pool| pool.hp);
        let bonus_hp = (i64::from(owner_hp.raw) * i64::from(hp_pct)
            / (100 * i64::from(Fixed::ONE.raw))) as i32;
        let max_hp =
            (value(&conversion.eidelon_max_health) + bonus_hp).max(1) - EIDOLON_UNIT.max_hp;
        let damage = value(&conversion.eidelon_base_damage)
            + value(&conversion.eidolon_bonus_damage)
            - EIDOLON_UNIT.damage;
        let stat_delta = |level_value: i32, base: i32| {
            (level_value - base).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
        };
        let delta = StatDelta {
            move_speed: stat_delta(
                value(&conversion.eidelon_base_movespeed),
                EIDOLON_UNIT.move_speed,
            ),
            attack_speed: value(&conversion.eidolon_bonus_attack_speed)
                .clamp(0, i32::from(i16::MAX)) as i16,
            magic_resist_pct: stat_delta(
                value(&conversion.eidolon_magic_resist),
                EIDOLON_UNIT.magic_resist_pct,
            ),
            attack_range: stat_delta(
                value(&conversion.eidolon_attack_range),
                EIDOLON_UNIT.attack_range,
            ),
            ..StatDelta::ZERO
        };
        if max_hp != 0 || damage != 0 {
            self.stat_bonus
                .insert(eidolon, StatBonus { max_hp, damage });
        }
        self.apply_ability_mod(
            eidolon,
            Mk::StatMod {
                effect: Ef::ENIGMA_EIDOLON,
                dispel: CoreDispel::No,
                stackable: false,
                delta,
                flags: ModFlags::NONE,
            },
            Some(owner),
            Ab::DEMONIC_CONVERSION,
            None,
        );
    }

    /// Splits a tracked Eidolon into 2 (healing and extending duration) after `split_attack_count`
    /// (6) attacks land.
    pub(crate) fn on_attack_landed_enigma(&mut self, attacker: Entity, target: Entity) {
        if self.structure(target)
            || matches!(
                self.kind.get(target),
                Some(
                    bota_proto::UnitKind::Ward
                        | bota_proto::UnitKind::Courier
                        | bota_proto::UnitKind::Roshan
                )
            )
        {
            return;
        }
        let Some(idx) = self
            .enigma
            .eidolons
            .iter()
            .position(|e| e.entity == attacker)
        else {
            return;
        };
        if !self.enigma.eidolons[idx].can_split || !self.alive(attacker) {
            return;
        }
        self.enigma.eidolons[idx].attacks_done =
            self.enigma.eidolons[idx].attacks_done.saturating_add(1);
        if self.enigma.eidolons[idx].attacks_done < self.enigma.eidolons[idx].split_at {
            return;
        }
        let info = self.enigma.eidolons[idx];
        self.enigma.eidolons[idx].can_split = false;

        // Heal original to full and extend its timed life by `life_extension`.
        self.fill_pools(attacker);
        let mut new_remaining = info.life_extension_ticks.max(1);
        if let Some(mods) = self.modifiers.get_mut(attacker) {
            for m in &mut mods.0 {
                if m.kind == Mk::TimedLife
                    && let Some(rem) = m.ticks_left
                {
                    m.prolong(info.life_extension_ticks);
                    new_remaining = rem.saturating_add(info.life_extension_ticks);
                }
            }
        }
        if let Some(exp) = self.expiry.get_mut(attacker) {
            exp.ticks_left = exp.ticks_left.saturating_add(info.life_extension_ticks);
            new_remaining = exp.ticks_left.max(new_remaining);
        }

        if let Some(pos) = self.pos(attacker)
            && self.alive(info.owner)
        {
            let spot =
                bota_core::clamp_to_map(point_ahead(pos, Angle { brads: 8192 }, rules::units(48)));
            self.spawn_eidolon(
                info.owner,
                spot,
                usize::from(info.level),
                new_remaining,
                false,
            );
        }
    }

    /// E — Midnight Pulse: destroys trees in `radius` and spawns a [`GroundZone`] dealing
    /// `base_damage + damage_percent%` of current HP per second as Magical damage (hits BKB).
    pub(crate) fn cast_midnight_pulse(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some((_, to, side)) =
            self.validate_point_cast(caster, Ab::MIDNIGHT_PULSE, target, None)
        else {
            return false;
        };
        let radius = self.lv_int(caster, &ENIGMA_MIDNIGHT_PULSE_V.radius, lvl);
        let base_damage = self.lv_int(caster, &ENIGMA_MIDNIGHT_PULSE_V.base_damage, lvl);
        let dmg_pct = self
            .lv_int(caster, &ENIGMA_MIDNIGHT_PULSE_V.damage_percent, lvl)
            .max(0) as u32;
        let duration = self
            .lv_ticks(caster, &ENIGMA_MIDNIGHT_PULSE_V.duration, lvl)
            .max(1);
        let tick_rate = self
            .lv_ticks(caster, &ENIGMA_MIDNIGHT_PULSE_V.tick_rate, lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        // Destroy all trees in widened radius.
        let widened_r = self.widened_of(caster, radius).to_int();
        self.fell_trees_along(to, to, widened_r, caster);

        self.spawn_ground_zone(GroundZone {
            owner: caster,
            team: side,
            ability: Ab::MIDNIGHT_PULSE,
            center: to,
            radius,
            remaining_ticks: duration,
            interval_ticks: tick_rate,
            next_tick_in: tick_rate,
            damage: base_damage,
            damage_kind: Dk::Magical,
            damage_amp_bp: amp,
            is_heal: false,
            affect_enemies: true,
            affect_allies: false,
            heroes_only: false,
            pierces_bkb: true,
            vision_radius: 0,
            modifier: None,
            // Encode `damage_percent` in `modifier_ticks` for `pulse_ground_zone`.
            modifier_ticks: dmg_pct,
        });
        true
    }

    /// R — Black Hole: channeled BKB-piercing AoE stun, inward pull, and Pure DoT.
    /// Scepter adds `scepter_pct_damage`% max-HP Pure damage and an outer pull ring (`scepter_radius`).
    pub(crate) fn black_hole_begins(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let lvl1 = self.carried_level(caster, Ab::BLACK_HOLE);
        if lvl1 == 0 {
            return None;
        }
        let lvl = usize::from(lvl1 - 1);
        let (_, center, side) = self.validate_point_cast(caster, Ab::BLACK_HOLE, target, None)?;
        self.black_hole_ends(caster, target);

        let radius = self.lv_int(caster, &ENIGMA_BLACK_HOLE_V.radius, lvl);
        let pull_speed = self
            .lv_int(caster, &ENIGMA_BLACK_HOLE_V.pull_speed, lvl)
            .max(0);
        let tick_interval = self
            .lv_ticks(caster, &ENIGMA_BLACK_HOLE_V.tick_rate, lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let dps = self.lv_int(caster, &ENIGMA_BLACK_HOLE_V.damage, lvl);
        let vision_radius = self
            .widened_of(
                caster,
                self.lv_int(caster, &ENIGMA_BLACK_HOLE_V.vision_radius, lvl),
            )
            .to_int();
        let scepter_pct_damage = self.lv_int(caster, &ENIGMA_BLACK_HOLE_V.scepter_pct_damage, lvl);
        let scepter_radius = self.lv_int(caster, &ENIGMA_BLACK_HOLE_V.scepter_radius, lvl);
        let scepter_drag = self
            .lv_int(caster, &ENIGMA_BLACK_HOLE_V.scepter_drag_speed, lvl)
            .max(0);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Pure);

        let widened_r = self.widened_of(caster, radius).to_int();
        self.fell_trees_along(center, center, widened_r, caster);

        if self.enigma.black_holes.len() >= MAX_BLACK_HOLES {
            let oldest = self.enigma.black_holes[0].caster;
            self.black_hole_ends(oldest, Target::None);
        }
        let mut bh = BlackHoleChannel {
            caster,
            team: side,
            center,
            radius,
            pull_per_tick: per_tick(rules::units(pull_speed)),
            tick_interval,
            next_dmg_in: tick_interval,
            pulses: 0,
            dps,
            damage_amp_bp: amp,
            vision_radius,
            scepter_pct_damage,
            scepter_radius,
            scepter_drag_per_tick: per_tick(rules::units(scepter_drag)),
            pulled: Vec::new(),
        };
        self.step_black_hole(&mut bh, false);
        self.enigma.black_holes.push(bh);
        Some(CooldownAdjust::None)
    }

    pub(crate) fn black_hole_during(&mut self, caster: Entity, _target: Target) -> bool {
        let Some(idx) = self
            .enigma
            .black_holes
            .iter()
            .position(|b| b.caster == caster)
        else {
            return false;
        };
        if !self.alive(caster) {
            self.black_hole_ends(caster, Target::None);
            return false;
        }
        let mut bh = self.enigma.black_holes.remove(idx);
        let deal_dmg = if bh.next_dmg_in <= 1 {
            bh.next_dmg_in = bh.tick_interval;
            bh.pulses = bh.pulses.saturating_add(1);
            true
        } else {
            bh.next_dmg_in -= 1;
            false
        };
        self.step_black_hole(&mut bh, deal_dmg);
        self.enigma.black_holes.insert(idx, bh);
        true
    }

    fn step_black_hole(&mut self, bh: &mut BlackHoleChannel, deal_dmg: bool) {
        if bh.vision_radius > 0 {
            self.add_fow_viewer(bh.team, bh.center, bh.vision_radius, 2);
        }
        let previously_pulled = std::mem::take(&mut bh.pulled);
        let inner = self.enemy_area_targets(bh.caster, bh.center, bh.radius, true);
        for &victim in &inner {
            self.apply_ability_stat_mod(
                victim,
                Mk::StatMod {
                    effect: Ef::ENIGMA_BLACK_HOLE,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::STUNNED,
                },
                Some(bh.caster),
                Ab::BLACK_HOLE,
                Some(2),
            );
            self.black_hole_pull(bh, victim, bh.pull_per_tick, &previously_pulled);
            if deal_dmg {
                self.black_hole_damage(bh, victim);
            }
        }

        // The Scepter ring pulls without stunning and respects debuff immunity.
        if bh.scepter_radius > bh.radius && bh.scepter_drag_per_tick > Fixed::ZERO {
            let outer = self.enemy_area_targets(bh.caster, bh.center, bh.scepter_radius, false);
            for victim in outer {
                if !inner.contains(&victim) && !self.blocks_instant_effect(victim, false) {
                    self.black_hole_pull(bh, victim, bh.scepter_drag_per_tick, &previously_pulled);
                }
            }
        }
        for (victim, origin) in previously_pulled {
            if !bh.pulled.iter().any(|&(unit, _)| unit == victim) {
                self.release_black_hole_victim(bh.caster, victim, origin);
            }
        }
    }

    fn black_hole_pull(
        &mut self,
        bh: &mut BlackHoleChannel,
        victim: Entity,
        speed: Fixed,
        previously_pulled: &[(Entity, Vec2)],
    ) {
        if self
            .stats
            .get(victim)
            .is_some_and(|stats| stats.forced_move_immune)
        {
            return;
        }
        let Some(transform) = self.transform.get_mut(victim) else {
            return;
        };
        let origin = previously_pulled
            .iter()
            .find(|&&(unit, _)| unit == victim)
            .map_or(transform.pos, |&(_, origin)| origin);
        bh.pulled.push((victim, origin));
        transform.pos = bota_core::clamp_to_map(move_towards(transform.pos, bh.center, speed));
    }

    fn black_hole_damage(&mut self, bh: &BlackHoleChannel, victim: Entity) {
        let max_hp = self.stats.get(victim).map_or(0, |s| s.max_hp.to_int());
        let dps_hundredths =
            i64::from(bh.dps) * 100 + i64::from(max_hp) * i64::from(bh.scepter_pct_damage);
        let per_pulse = dps_hundredths * i64::from(bh.tick_interval);
        let denominator = 100 * i64::from(rules::TICKS_PER_SECOND);
        let pulse = i64::from(bh.pulses);
        // Difference of cumulative whole damage carries fractions across pulses.
        let damage = per_pulse * pulse / denominator - per_pulse * (pulse - 1) / denominator;
        if damage > 0 {
            self.hits.push_back(
                Hit::spell(
                    Some(bh.caster),
                    Some(Inflictor::Ability(Ab::BLACK_HOLE)),
                    victim,
                    damage as i32,
                    Dk::Pure,
                    bh.damage_amp_bp,
                )
                .with_pierces_immunity(true),
            );
        }
    }

    pub(crate) fn black_hole_ends(&mut self, caster: Entity, _target: Target) {
        let Some(index) = self
            .enigma
            .black_holes
            .iter()
            .position(|bh| bh.caster == caster)
        else {
            return;
        };
        let bh = self.enigma.black_holes.remove(index);
        for (victim, origin) in bh.pulled {
            self.release_black_hole_victim(caster, victim, origin);
        }
    }

    fn release_black_hole_victim(&mut self, caster: Entity, victim: Entity, origin: Vec2) {
        if self.remove_modifiers_where(victim, RemovalReason::Teardown, |m| {
            m.kind.effect_id() == Ef::ENIGMA_BLACK_HOLE && m.source == Some(caster)
        }) > 0
        {
            self.ensure_stats(victim);
        }
        if self
            .enigma
            .black_holes
            .iter()
            .any(|bh| bh.pulled.iter().any(|&(unit, _)| unit == victim))
        {
            return;
        }
        if let Some(pos) = self.pos(victim) {
            let landing = self.resolve_landing_for(victim, pos);
            let at = if landing.cleared {
                landing.at
            } else {
                self.open_landing_for(victim, origin).unwrap_or(landing.at)
            };
            if let Some(transform) = self.transform.get_mut(victim) {
                transform.pos = at;
            }
        }
    }

    /// Per-tick Enigma update: Malefice ticks, Event Horizon aura, and dead Eidolon pruning.
    pub(crate) fn tick_enigma(&mut self) {
        self.tick_enigma_malefices();
        self.tick_enigma_event_horizon();
        if !self.enigma.eidolons.is_empty() {
            let alive_check: Vec<Entity> = self
                .enigma
                .eidolons
                .iter()
                .map(|e| e.entity)
                .filter(|&e| self.alive(e))
                .collect();
            self.enigma
                .eidolons
                .retain(|e| alive_check.contains(&e.entity));
        }
    }

    fn tick_enigma_malefices(&mut self) {
        if self.enigma.malefices.is_empty() {
            return;
        }
        let tracks = std::mem::take(&mut self.enigma.malefices);
        let mut kept = Vec::with_capacity(tracks.len());
        for mut track in tracks {
            if track.instances_left == 0 || !self.alive(track.target) {
                continue;
            }
            let still_has_mod = self.modifiers.get(track.target).is_some_and(|m| {
                m.active().any(|h| {
                    h.kind.effect_id() == Ef::ENIGMA_MALEFICE && h.source == Some(track.caster)
                })
            });
            if !still_has_mod {
                continue;
            }
            if track.next_tick_in <= 1 {
                self.fire_malefice_proc(
                    track.caster,
                    track.target,
                    track.damage,
                    track.damage_amp_bp,
                    track.stun_ticks,
                    track.eidolon_spawns,
                );
                track.instances_left -= 1;
                track.next_tick_in = track.tick_rate;
            } else {
                track.next_tick_in -= 1;
            }
            if track.instances_left > 0 {
                kept.push(track);
            }
        }
        self.enigma.malefices = kept;
    }

    /// Innate — Event Horizon: slows enemies within `radius` who are facing/moving away from the
    /// aura bearer by `speed_bonus`% (respects Break).
    fn tick_enigma_event_horizon(&mut self) {
        let bearers: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && !self.wears_illusion(e)
                    && !self.broken(e)
                    && self.carried_level(e, Ab::EVENT_HORIZON) > 0
            })
            .collect();
        for bearer in bearers {
            let Some(bpos) = self.pos(bearer) else {
                continue;
            };
            let radius = self.lv_int(bearer, &ENIGMA_EVENT_HORIZON_V.radius, 0);
            let slow_pct = self
                .lv_int(bearer, &ENIGMA_EVENT_HORIZON_V.speed_bonus, 0)
                .clamp(0, 100) as i16;
            if radius <= 0 || slow_pct <= 0 {
                continue;
            }
            let enemies = self.enemy_area_targets(bearer, bpos, radius, false);
            for enemy in enemies {
                let Some(t) = self.transform.get(enemy) else {
                    continue;
                };
                let away = t.pos - bpos;
                let fwd = heading_of(t.facing);
                let x = i128::from(fwd.x.to_int());
                let y = i128::from(fwd.y.to_int());
                let dot = i128::from(away.x.raw) * x + i128::from(away.y.raw) * y;
                if dot > 0
                    && (dot * 100_000).pow(2)
                        > i128::from(away.length_squared())
                            * (x * x + y * y)
                            * EVENT_HORIZON_VISION_CONE.pow(2)
                {
                    self.apply_ability_stat_mod(
                        enemy,
                        Mk::StatMod {
                            effect: Ef::ENIGMA_EVENT_HORIZON,
                            dispel: CoreDispel::No,
                            stackable: false,
                            delta: StatDelta {
                                move_speed_pct: -slow_pct,
                                ..StatDelta::ZERO
                            },
                            flags: ModFlags::NONE,
                        },
                        Some(bearer),
                        Ab::EVENT_HORIZON,
                        Some(15),
                    );
                }
            }
        }
    }

    /// Cleans all Enigma runtime state owned by or targeting `entity`.
    pub(crate) fn teardown_enigma(&mut self, entity: Entity, full: bool) {
        self.black_hole_ends(entity, Target::None);
        self.enigma.eidolons.retain(|e| e.entity != entity);
        self.enigma.malefices.retain(|m| m.target != entity);
        if full {
            for bh in &mut self.enigma.black_holes {
                bh.pulled.retain(|&(unit, _)| unit != entity);
            }
            self.enigma.malefices.retain(|m| m.caster != entity);
            self.enigma.eidolons.retain(|e| e.owner != entity);
        }
    }
}

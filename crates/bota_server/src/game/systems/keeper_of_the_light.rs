//! Keeper of the Light (`npc_dota_hero_keeper_of_the_light`) abilities:
//! Illuminate / Release, Blinding Light, Chakra Magic, Solar Bind,
//! Will-O-Wisp (Scepter), Spirit Form, and Bright Speed (innate).

use bota_core::heroes::keeper_of_the_light::WILL_O_WISP_UNIT;
use bota_core::heroes::keeper_of_the_light::data::{
    KEEPER_OF_THE_LIGHT_BLINDING_LIGHT, KEEPER_OF_THE_LIGHT_BRIGHT_SPEED,
    KEEPER_OF_THE_LIGHT_CHAKRA_MAGIC, KEEPER_OF_THE_LIGHT_ILLUMINATE,
    KEEPER_OF_THE_LIGHT_RADIANT_BIND, KEEPER_OF_THE_LIGHT_SPIRIT_FORM,
    KEEPER_OF_THE_LIGHT_WILL_O_WISP,
};
use bota_core::{
    Dispel, ModFlags, ModifierKind, StatDelta, ability_def, isqrt64, kind_def, rules,
    segment_distance_squared,
};
use bota_proto::{
    AbilityId, Angle, DamageKind, EffectId, Fixed, Inflictor, Target, Team, UnitKind, Vec2,
};

use super::ground_wave::{offset_by_milli, unit_dir_milli};
use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{CooldownAdjust, MAX_WAVE_STRUCK, World};

const MAX_KOTL_RECORDS: usize = 32;
const MAX_KOTL_WISPS: usize = 16;
const BLINDING_LIGHT_LANDING_TREE_RADIUS: i32 = 100;

const WISP_HYPNOSIS: ModifierKind = ModifierKind::StatMod {
    effect: EffectId::WILL_O_WISP,
    dispel: Dispel::Basic,
    delta: StatDelta::ZERO,
    flags: ModFlags::ROOTED
        .and(ModFlags::DISARMED)
        .and(ModFlags::SILENCED)
        .and(ModFlags::MUTED),
    stackable: false,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IlluminateCharge {
    pub caster: Entity,
    pub side: Team,
    pub origin: Vec2,
    pub dir_x_milli: i32,
    pub dir_y_milli: i32,
    pub level: u8,
    pub elapsed_ticks: u16,
    pub max_ticks: u16,
    pub is_ghost: bool,
    pub heal_pct: u16,
}

state_hash!(IlluminateCharge {
    caster,
    side,
    origin,
    dir_x_milli,
    dir_y_milli,
    level,
    elapsed_ticks,
    max_ticks,
    is_ghost,
    heal_pct
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IlluminateWave {
    pub caster: Entity,
    pub side: Team,
    pub origin: Vec2,
    pub dir_x_milli: i32,
    pub dir_y_milli: i32,
    pub traveled: i32,
    pub max_distance: i32,
    pub speed_per_tick: i32,
    pub radius: i32,
    pub damage: i32,
    pub heal: i32,
    pub amp_bp: i32,
    pub vision_radius: i32,
    pub vision_ticks: u32,
    pub struck: Vec<Entity>,
}

state_hash!(IlluminateWave {
    caster,
    side,
    origin,
    dir_x_milli,
    dir_y_milli,
    traveled,
    max_distance,
    speed_per_tick,
    radius,
    damage,
    heal,
    amp_bp,
    vision_radius,
    vision_ticks,
    struck
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlindingKnockback {
    pub caster: Entity,
    pub victim: Entity,
    pub remaining: Vec2,
    pub ticks_left: u16,
}

state_hash!(BlindingKnockback {
    caster,
    victim,
    remaining,
    ticks_left
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SolarBindTrack {
    pub victim: Entity,
    pub caster: Entity,
    pub last_pos: Vec2,
    pub moved: Fixed,
    pub slow_per_100: i16,
}

state_hash!(SolarBindTrack {
    victim,
    caster,
    last_pos,
    moved,
    slow_per_100
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WillOWispBeacon {
    pub caster: Entity,
    pub beacon: Entity,
    pub pos: Vec2,
    pub side: Team,
    pub pulses_left: u8,
    pub on: bool,
    pub phase_ticks: u16,
    pub on_ticks: u16,
    pub off_ticks: u16,
    pub radius: i32,
    pub damage: i32,
    pub pull_step: i32,
    pub targets: Vec<Entity>,
}

state_hash!(WillOWispBeacon {
    caster,
    beacon,
    pos,
    side,
    pulses_left,
    on,
    phase_ticks,
    on_ticks,
    off_ticks,
    radius,
    damage,
    pull_step,
    targets
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BrightSpeedTrack {
    pub unit: Entity,
    pub last_pos: Vec2,
    pub moved_accum: Fixed,
}

state_hash!(BrightSpeedTrack {
    unit,
    last_pos,
    moved_accum
});

/// Match-scoped Keeper of the Light runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KotlState {
    pub charges: Vec<IlluminateCharge>,
    pub waves: Vec<IlluminateWave>,
    pub knockbacks: Vec<BlindingKnockback>,
    pub solar_binds: Vec<SolarBindTrack>,
    pub wisps: Vec<WillOWispBeacon>,
    pub bright_tracks: Vec<BrightSpeedTrack>,
}

impl StateHash for KotlState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.charges.is_empty()
            && self.waves.is_empty()
            && self.knockbacks.is_empty()
            && self.solar_binds.is_empty()
            && self.wisps.is_empty()
            && self.bright_tracks.is_empty()
        {
            return;
        }
        fnv.u8(0x58);
        self.charges.state_hash(fnv);
        self.waves.state_hash(fnv);
        self.knockbacks.state_hash(fnv);
        self.solar_binds.state_hash(fnv);
        self.wisps.state_hash(fnv);
        self.bright_tracks.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for KotlState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            charges: vec![crate::engine::Specimen::high()],
            waves: vec![crate::engine::Specimen::high()],
            knockbacks: vec![crate::engine::Specimen::high()],
            solar_binds: vec![crate::engine::Specimen::high()],
            wisps: vec![crate::engine::Specimen::high()],
            bright_tracks: vec![crate::engine::Specimen::high()],
        }
    }
}

#[inline]
fn distance(a: Vec2, b: Vec2) -> Fixed {
    Fixed {
        raw: isqrt64(a.distance_squared(b)).min(i64::from(i32::MAX)) as i32,
    }
}

impl World {
    /// Whether `unit` currently has an active Illuminate channel or Spirit Form ghost charging.
    pub(crate) fn has_active_illuminate_charge(&self, unit: Entity) -> bool {
        self.kotl.charges.iter().any(|c| c.caster == unit)
    }

    /// Whether `unit` currently has active Spirit Form buff.
    pub(crate) fn has_spirit_form(&self, unit: Entity) -> bool {
        self.has_effect(unit, EffectId::SPIRIT_FORM)
    }

    pub(crate) fn cleanup_kotl_entity(&mut self, entity: Entity, full: bool) {
        self.on_unit_death_kotl(entity);
        self.kotl.bright_tracks.retain(|b| b.unit != entity);
        if !full {
            return;
        }
        self.kotl.waves.retain(|w| w.caster != entity);
        let mut binds = std::mem::take(&mut self.kotl.solar_binds);
        binds.retain(|bind| {
            if bind.caster != entity {
                return true;
            }
            self.remove_modifiers_where(
                bind.victim,
                crate::game::RemovalReason::Teardown,
                |held| held.source == Some(entity) && held.kind.effect_id() == EffectId::SOLAR_BIND,
            );
            self.refresh_stats_of(bind.victim);
            false
        });
        self.kotl.solar_binds = binds;
        let mut knockbacks = std::mem::take(&mut self.kotl.knockbacks);
        knockbacks.retain(|knockback| {
            if knockback.caster != entity {
                return true;
            }
            self.stop_blinding_knockback(*knockback);
            false
        });
        self.kotl.knockbacks = knockbacks;
        let mut wisps = std::mem::take(&mut self.kotl.wisps);
        wisps.retain_mut(|wisp| {
            if wisp.caster != entity {
                return true;
            }
            self.remove_wisp(wisp);
            false
        });
        self.kotl.wisps = wisps;
    }

    pub(crate) fn on_unit_death_kotl(&mut self, entity: Entity) {
        if let Some(pos) = self.kotl.wisps.iter().position(|w| w.beacon == entity) {
            let mut wisp = self.kotl.wisps.remove(pos);
            self.clear_wisp_hypnosis(&mut wisp);
        }
        self.kotl.charges.retain(|c| c.caster != entity);
        self.kotl.knockbacks.retain(|k| k.victim != entity);
        self.kotl.solar_binds.retain(|s| s.victim != entity);
    }

    fn clear_wisp_hypnosis(&mut self, wisp: &mut WillOWispBeacon) {
        for target in wisp.targets.drain(..) {
            self.take_modifier(target, WISP_HYPNOSIS, Some(wisp.beacon));
            self.refresh_stats_of(target);
        }
    }

    fn remove_wisp(&mut self, wisp: &mut WillOWispBeacon) {
        self.clear_wisp_hypnosis(wisp);
        if self.entities.contains(wisp.beacon) {
            self.despawn(wisp.beacon);
        }
    }

    /// Q — Illuminate: channels a wave of light (or spawns an independent Spirit Ghost during
    /// Spirit Form that also heals allies for `illuminate_heal`%).
    pub(crate) fn cast_illuminate(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some((_, aim, _)) =
            self.validate_point_cast(caster, AbilityId::ILLUMINATE, target, None)
        else {
            return false;
        };
        let Some(origin) = self.pos(caster) else {
            return false;
        };
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let (dx, dy, _) = unit_dir_milli(origin, aim, fallback);
        let idx = level.min(3);
        let max_ticks = self
            .ab_ticks(
                caster,
                &KEEPER_OF_THE_LIGHT_ILLUMINATE,
                "max_channel_time",
                idx,
            )
            .clamp(1, u32::from(u16::MAX)) as u16;
        let is_ghost = self.has_spirit_form(caster);
        let heal_pct = if is_ghost {
            let sf_lvl = self.carried_level(caster, AbilityId::SPIRIT_FORM).max(1);
            let sf_idx = usize::from(sf_lvl - 1).min(2);
            self.ab_int(
                caster,
                &KEEPER_OF_THE_LIGHT_SPIRIT_FORM,
                "illuminate_heal",
                sf_idx,
            )
            .clamp(0, 500) as u16
        } else {
            0
        };
        // Release any previous charge from this caster before starting a new one.
        if let Some(prev_idx) = self.kotl.charges.iter().position(|c| c.caster == caster) {
            let prev = self.kotl.charges.remove(prev_idx);
            self.launch_illuminate_wave(prev);
        }
        if self.kotl.charges.len() >= MAX_KOTL_RECORDS {
            self.kotl.charges.remove(0);
        }
        let side = self.team.get(caster).copied().unwrap_or(Team::Neutral);
        self.kotl.charges.push(IlluminateCharge {
            caster,
            side,
            origin,
            dir_x_milli: dx,
            dir_y_milli: dy,
            level: idx as u8,
            elapsed_ticks: 0,
            max_ticks,
            is_ghost,
            heal_pct,
        });
        true
    }

    pub(crate) fn illuminate_during(&mut self, caster: Entity, _target: Target) -> bool {
        let Some(index) = self
            .kotl
            .charges
            .iter()
            .position(|c| c.caster == caster && !c.is_ghost)
        else {
            return false;
        };
        self.advance_illuminate_charge(index);
        true
    }

    fn advance_illuminate_charge(&mut self, index: usize) {
        let charge = &mut self.kotl.charges[index];
        charge.elapsed_ticks = (charge.elapsed_ticks.saturating_add(1)).min(charge.max_ticks);
        let charge = *charge;
        let data = &KEEPER_OF_THE_LIGHT_ILLUMINATE;
        let level = usize::from(charge.level);
        let interval = self
            .ab_ticks(charge.caster, data, "channel_vision_interval", level)
            .max(1);
        let elapsed = u32::from(charge.elapsed_ticks);
        if elapsed != 1 && !elapsed.is_multiple_of(interval) {
            return;
        }
        let step = self.ab_int(charge.caster, data, "channel_vision_step", level);
        let at = offset_by_milli(
            charge.origin,
            charge.dir_x_milli,
            charge.dir_y_milli,
            step * (elapsed / interval) as i32,
        );
        let radius = self.ab_aoe(charge.caster, data, "channel_vision_radius", level);
        let ticks = self.ab_ticks(charge.caster, data, "channel_vision_duration", level);
        self.add_fow_viewer(charge.side, at, radius, ticks);
    }

    pub(crate) fn illuminate_release_channel(&mut self, caster: Entity, _target: Target) {
        if let Some(pos) = self
            .kotl
            .charges
            .iter()
            .position(|c| c.caster == caster && !c.is_ghost)
        {
            let charge = self.kotl.charges.remove(pos);
            self.launch_illuminate_wave(charge);
        }
    }

    /// Sub-ability — Release Illuminate (`ILLUMINATE_END`): releases active channel or Spirit Ghost.
    pub(crate) fn cast_illuminate_end(&mut self, caster: Entity) -> bool {
        let Some(pos) = self.kotl.charges.iter().position(|c| c.caster == caster) else {
            return false;
        };
        let charge = self.kotl.charges.remove(pos);
        let was_channel = !charge.is_ghost;
        self.launch_illuminate_wave(charge);
        if was_channel
            && let Some(act) = self.action.get(caster)
            && let crate::game::ActionState::CastAbility {
                slot,
                phase: crate::game::ActionPhase::During { .. },
                ..
            } = act.state
            && self.ability_in(caster, slot) == AbilityId::ILLUMINATE
        {
            self.cancel_action(caster);
        }
        true
    }

    fn launch_illuminate_wave(&mut self, charge: IlluminateCharge) {
        let idx = usize::from(charge.level).min(3);
        let data = &KEEPER_OF_THE_LIGHT_ILLUMINATE;
        let total_damage = self.ab_int(charge.caster, data, "total_damage", idx);
        let elapsed = i64::from(charge.elapsed_ticks.max(1));
        let max_t = i64::from(charge.max_ticks.max(1));
        let damage = ((i64::from(total_damage) * elapsed) / max_t) as i32;
        let heal = if charge.heal_pct > 0 {
            ((i64::from(damage) * i64::from(charge.heal_pct)) / 100) as i32
        } else {
            0
        };
        let max_distance = self.ab_int(charge.caster, data, "range", idx).max(1);
        let speed = self.ab_int(charge.caster, data, "speed", idx).max(1);
        let radius = self.ab_aoe(charge.caster, data, "radius", idx).max(1);
        let amp_bp = self.outgoing_spell_amp_bp(Some(charge.caster), DamageKind::Magical);
        if self.kotl.waves.len() >= MAX_KOTL_RECORDS {
            self.kotl.waves.remove(0);
        }
        self.kotl.waves.push(IlluminateWave {
            caster: charge.caster,
            side: charge.side,
            origin: charge.origin,
            dir_x_milli: charge.dir_x_milli,
            dir_y_milli: charge.dir_y_milli,
            traveled: 0,
            max_distance,
            speed_per_tick: (speed / rules::TICKS_PER_SECOND as i32).max(1),
            radius,
            damage,
            heal,
            amp_bp,
            vision_radius: self.ab_aoe(charge.caster, data, "vision_radius", idx),
            vision_ticks: self.ab_ticks(charge.caster, data, "vision_duration", idx),
            struck: Vec::new(),
        });
    }

    /// W — Blinding Light: ground AoE Magical damage, knockback away from center, and Blind miss.
    pub(crate) fn cast_blinding_light(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((_, aim, _)) =
            self.validate_point_cast(caster, AbilityId::BLINDING_LIGHT, target, None)
        else {
            return false;
        };
        let idx = level.min(3);
        let data = &KEEPER_OF_THE_LIGHT_BLINDING_LIGHT;
        let radius = self.ab_int(caster, data, "radius", idx);
        let damage = self.ab_int(caster, data, "damage", idx);
        let miss_rate = self.ab_int(caster, data, "miss_rate", idx).clamp(0, 100) as i16;
        let blind_ticks = self.ab_ticks(caster, data, "duration", idx);
        let kb_dist = self.ab_aoe(caster, data, "knockback_distance", idx);
        let kb_ticks = self
            .ab_ticks(caster, data, "knockback_duration", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        let blind_mod = ModifierKind::StatMod {
            effect: EffectId::BLINDING_LIGHT,
            dispel: Dispel::Basic,
            delta: StatDelta {
                evasion_pct: -miss_rate,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
            stackable: false,
        };
        for enemy in self.enemies_in_radius(caster, aim, radius, true) {
            self.push_spell_hit(
                Some(caster),
                AbilityId::BLINDING_LIGHT,
                enemy,
                damage,
                DamageKind::Magical,
                amp,
            );
            self.apply_ability_mod(
                enemy,
                blind_mod,
                Some(caster),
                AbilityId::BLINDING_LIGHT,
                Some(blind_ticks),
            );
            self.start_blinding_knockback(caster, enemy, aim, radius, kb_dist, kb_ticks);
            self.refresh_stats_of(enemy);
        }
        true
    }

    fn forced_move_allowed(&self, target: Entity) -> bool {
        self.alive(target)
            && !self.is_out_of_world(target)
            && !self.is_debuff_immune(target)
            && self
                .stats
                .get(target)
                .is_some_and(|s| !s.spell_immune && !s.forced_move_immune)
    }

    fn start_blinding_knockback(
        &mut self,
        caster: Entity,
        victim: Entity,
        center: Vec2,
        radius: i32,
        minimum: i32,
        ticks_left: u16,
    ) {
        if !self.forced_move_allowed(victim) {
            return;
        }
        let Some(at) = self.pos(victim) else {
            return;
        };
        let radius = self.widened_of(caster, radius);
        let distance = (radius - distance(center, at)).max(rules::units(minimum));
        let resist = self.stats.get(victim).map_or(0, |s| s.knockback_resist_bp);
        let scale = rules::NOMINAL_BP - resist.clamp(0, rules::NOMINAL_BP);
        let distance = distance * Fixed::from_ratio(scale, rules::NOMINAL_BP);
        if distance <= Fixed::ZERO {
            return;
        }
        let remaining = if center == at {
            let facing = self
                .transform
                .get(caster)
                .map_or(Angle::default(), |t| t.facing);
            bota_core::point_ahead(at, facing, distance) - at
        } else {
            bota_core::point_along(center, at, distance) - center
        };
        self.kotl.knockbacks.retain(|k| k.victim != victim);
        if self.kotl.knockbacks.len() >= MAX_KOTL_RECORDS {
            let old = self.kotl.knockbacks.remove(0);
            self.stop_blinding_knockback(old);
        }
        self.apply_ability_mod(
            victim,
            ModifierKind::Stunned,
            Some(caster),
            AbilityId::BLINDING_LIGHT,
            Some(u32::from(ticks_left)),
        );
        self.kotl.knockbacks.push(BlindingKnockback {
            caster,
            victim,
            remaining,
            ticks_left,
        });
    }

    fn stop_blinding_knockback(&mut self, knockback: BlindingKnockback) {
        self.remove_modifiers_where(
            knockback.victim,
            crate::game::RemovalReason::Replaced,
            |held| {
                held.kind == ModifierKind::Stunned
                    && held.source == Some(knockback.caster)
                    && held.inflictor == Some(Inflictor::Ability(AbilityId::BLINDING_LIGHT))
            },
        );
        self.refresh_stats_of(knockback.victim);
    }

    /// E — Chakra Magic: friendly-only mana restore (+self_bonus% on self), basic ability
    /// cooldown reduction, and L25R Strong Dispel.
    pub(crate) fn cast_chakra_magic(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) =
            self.validate_unit_cast(caster, AbilityId::CHAKRA_MAGIC, target, None, false)
        else {
            return false;
        };
        if self.team.get(uc.target) != self.team.get(caster) {
            return false;
        }
        let idx = level.min(3);
        let data = &KEEPER_OF_THE_LIGHT_CHAKRA_MAGIC;
        let base_mana = self.ab_int(caster, data, "mana_restore", idx);
        let self_bonus = if uc.target == caster {
            self.ab_int(caster, data, "self_bonus", idx)
        } else {
            0
        };
        let mana_restore = (i64::from(base_mana) * i64::from(100 + self_bonus) / 100) as i32;
        if mana_restore > 0
            && let Some(max_mp) = self.stats.get(uc.target).map(|s| s.max_mana)
            && let Some(m) = self.mana.get_mut(uc.target)
        {
            m.mana = (m.mana + Fixed::from_int(mana_restore)).min(max_mp);
        }

        let cooldown = self.ab_val(caster, data, "cooldown_reduction", idx).secs();
        let cd_red = bota_core::Ms(cooldown.0 * (100 + self_bonus) as u32 / 100).ticks();
        if cd_red > 0
            && let Some(book) = self.abilities.get_mut(uc.target)
        {
            for slot in &mut book.slots {
                if slot.cooldown > 0
                    && !(uc.target == caster && slot.id == AbilityId::CHAKRA_MAGIC)
                    && ability_def(slot.id).is_some_and(|d| !d.ultimate)
                {
                    slot.cooldown = slot.cooldown.saturating_sub(cd_red);
                }
            }
        }

        if self.ab_int(caster, data, "strong_dispel", idx) > 0 {
            self.dispel(
                uc.target,
                crate::game::Dispel::Debuffs,
                crate::game::DispelPower::Strong,
            );
            self.refresh_stats_of(uc.target);
        }
        true
    }

    pub(crate) fn solar_bind_refusal(&self, caster: Entity) -> Option<bota_proto::RejectReason> {
        use bota_proto::RejectReason;
        if !self.has_spirit_form(caster) {
            return Some(RejectReason::Disabled);
        }
        let max = self.solar_bind_max_charges(caster);
        if max > 1
            && self.death_prophet.charges.iter().any(|slot| {
                slot.owner == caster
                    && slot.ability == AbilityId::SOLAR_BIND
                    && slot.charges == 0
                    && slot.max_charges >= max
            })
        {
            return Some(RejectReason::OnCooldown);
        }
        None
    }

    fn solar_bind_max_charges(&self, caster: Entity) -> u8 {
        self.ab_int(
            caster,
            &KEEPER_OF_THE_LIGHT_RADIANT_BIND,
            "AbilityCharges",
            0,
        )
        .clamp(0, i32::from(u8::MAX)) as u8
    }

    pub(crate) fn spend_solar_bind_charge(&mut self, caster: Entity) -> Option<CooldownAdjust> {
        let max = self.solar_bind_max_charges(caster);
        if max <= 1 {
            return Some(CooldownAdjust::None);
        }
        let raw = self.ab_ticks(
            caster,
            &KEEPER_OF_THE_LIGHT_RADIANT_BIND,
            "AbilityChargeRestoreTime",
            0,
        );
        let restore = self.cooldown_after_rate(caster, raw);
        let (left, recharge) =
            self.death_prophet
                .spend_charge(caster, AbilityId::SOLAR_BIND, max, restore)?;
        Some(CooldownAdjust::Set(if left > 0 { 0 } else { recharge }))
    }

    pub(crate) fn cast_solar_bind(&mut self, caster: Entity, rank: u8, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, AbilityId::SOLAR_BIND, target, None, false)
        else {
            return false;
        };
        self.apply_solar_bind(caster, uc.target, uc.to, rank);
        true
    }

    pub(crate) fn reflect_solar_bind(&mut self, caster: Entity, target: Entity, rank: u8) {
        let Some(at) = self.pos(target) else {
            return;
        };
        if self.is_out_of_world(target) || self.stats.get(target).is_none_or(|s| s.invulnerable) {
            return;
        }
        let side = self.team.get(caster).copied().unwrap_or(Team::Neutral);
        if !self.try_spell_block(target, side) {
            self.apply_solar_bind(caster, target, at, rank);
        }
    }

    fn apply_solar_bind(&mut self, caster: Entity, victim: Entity, at: Vec2, rank: u8) {
        let index = usize::from(rank.saturating_sub(1)).min(2);
        let data = &KEEPER_OF_THE_LIGHT_RADIANT_BIND;
        let duration = self.ab_ticks(caster, data, "duration", index);
        let slow_per_100 = self.ab_int(caster, data, "slow", index).clamp(0, 100) as i16;
        let mr = self
            .ab_int(caster, data, "magic_resistance", index)
            .clamp(0, 100) as i16;
        let bind = ModifierKind::StatMod {
            effect: EffectId::SOLAR_BIND,
            dispel: Dispel::Basic,
            delta: StatDelta {
                magic_resist_pct: -mr,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
            stackable: false,
        };
        self.kotl.solar_binds.retain(|track| track.victim != victim);
        if self.kotl.solar_binds.len() >= MAX_KOTL_RECORDS {
            let old = self.kotl.solar_binds.remove(0);
            self.take_modifier(old.victim, bind, Some(old.caster));
            self.refresh_stats_of(old.victim);
        }
        self.apply_ability_mod(
            victim,
            bind,
            Some(caster),
            AbilityId::SOLAR_BIND,
            Some(duration),
        );
        self.refresh_stats_of(victim);
        self.kotl.solar_binds.push(SolarBindTrack {
            caster,
            victim,
            last_pos: at,
            moved: Fixed::ZERO,
            slow_per_100,
        });
    }

    /// F — Will-O-Wisp (Scepter): summons a destroyable Ignis Fatuus beacon pulsing hypnotic
    /// pull and Magical damage.
    pub(crate) fn cast_will_o_wisp(
        &mut self,
        caster: Entity,
        _level: usize,
        target: Target,
    ) -> bool {
        let Some((_, aim, _)) =
            self.validate_point_cast(caster, AbilityId::WILL_O_WISP, target, None)
        else {
            return false;
        };
        let data = &KEEPER_OF_THE_LIGHT_WILL_O_WISP;
        let on_count = self.ab_int(caster, data, "on_count", 0).clamp(1, 20) as u8;
        let radius = self.ab_int(caster, data, "radius", 0);
        let hit_count = self.ab_int(caster, data, "hit_count", 0).max(1) as u16;
        let damage = self.ab_int(caster, data, "wisp_damage", 0);
        let on_ticks = self.ab_ticks(caster, data, "on_duration", 0).max(1) as u16;
        let off_ticks = self.ab_ticks(caster, data, "off_duration", 0).max(1) as u16;
        let init_off = self
            .ab_ticks(caster, data, "off_duration_initial", 0)
            .max(1) as u16;
        let pull_step = (self.ab_int(caster, data, "fixed_movement_speed", 0)
            / rules::TICKS_PER_SECOND as i32)
            .max(1);
        let total_ticks = u32::from(init_off)
            + u32::from(on_count) * u32::from(on_ticks)
            + u32::from(on_count.saturating_sub(1)) * u32::from(off_ticks)
            + 2;
        if self.kotl.wisps.len() >= MAX_KOTL_WISPS {
            let mut oldest = self.kotl.wisps.remove(0);
            self.remove_wisp(&mut oldest);
        }
        let beacon = self.spawn_timed_summon(
            caster,
            AbilityId::WILL_O_WISP,
            &WILL_O_WISP_UNIT,
            aim,
            total_ticks,
            Some(hit_count),
            2,
        );
        self.mark_wisp_beacon(caster, beacon, total_ticks);
        let side = self.team.get(caster).copied().unwrap_or(Team::Neutral);
        self.kotl.wisps.push(WillOWispBeacon {
            caster,
            beacon,
            pos: aim,
            side,
            pulses_left: on_count,
            on: false,
            phase_ticks: init_off,
            on_ticks,
            off_ticks,
            radius,
            damage,
            pull_step,
            targets: Vec::new(),
        });
        true
    }

    fn mark_wisp_beacon(&mut self, caster: Entity, beacon: Entity, ticks: u32) {
        self.apply_ability_mod(
            beacon,
            ModifierKind::StatMod {
                effect: EffectId::WILL_O_WISP_BEACON,
                dispel: Dispel::No,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(caster),
            AbilityId::WILL_O_WISP,
            Some(ticks),
        );
    }

    /// R — Spirit Form: bonus MS, cast range, ghost Illuminate + ally heal, and unlocks Solar Bind.
    pub(crate) fn cast_spirit_form(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let idx = level.min(2);
        let data = &KEEPER_OF_THE_LIGHT_SPIRIT_FORM;
        let dur = self.ab_ticks(caster, data, "duration", idx);
        let cast_range = self.ab_int(caster, data, "cast_range", idx) as i16;
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::SPIRIT_FORM,
                dispel: Dispel::No,
                delta: StatDelta {
                    cast_range,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(caster),
            AbilityId::SPIRIT_FORM,
            Some(dur),
        );
        self.refresh_stats_of(caster);
        true
    }

    /// Per-tick pass for Keeper of the Light: Spirit Ghosts, Illuminate waves, Blinding Light
    /// knockbacks, Solar Bind distance-scaled slow, Will-O-Wisp pulses, Solar Bind charges,
    /// and Bright Speed movement vision.
    pub(crate) fn tick_kotl(&mut self) {
        self.tick_kotl_solar_bind_charges();
        self.tick_kotl_ghost_charges();
        self.tick_kotl_waves();
        self.tick_kotl_knockbacks();
        self.tick_kotl_solar_binds();
        self.tick_kotl_wisps();
        self.tick_kotl_bright_speed_vision();
    }

    fn tick_kotl_solar_bind_charges(&mut self) {
        let units: Vec<Entity> = self
            .seats
            .iter()
            .filter_map(|s| s.unit)
            .filter(|&e| {
                self.carried_level(e, AbilityId::SPIRIT_FORM) > 0
                    && self.solar_bind_max_charges(e) > 1
            })
            .collect();
        for unit in units {
            let data = &KEEPER_OF_THE_LIGHT_RADIANT_BIND;
            let max_c = self.solar_bind_max_charges(unit);
            let raw_restore = self.ab_ticks(unit, data, "AbilityChargeRestoreTime", 0);
            let restore = self.cooldown_after_rate(unit, raw_restore);
            if self
                .death_prophet
                .tick_charge(unit, AbilityId::SOLAR_BIND, max_c, restore)
                && let Some(book) = self.abilities.get_mut(unit)
                && let Some(slot) = book
                    .slots
                    .iter_mut()
                    .find(|s| s.id == AbilityId::SOLAR_BIND)
            {
                slot.cooldown = 0;
            }
        }
    }

    fn tick_kotl_ghost_charges(&mut self) {
        if self.kotl.charges.is_empty() {
            return;
        }
        let mut ready = Vec::new();
        for index in (0..self.kotl.charges.len()).rev() {
            if !self.kotl.charges[index].is_ghost {
                continue;
            }
            self.advance_illuminate_charge(index);
            if self.kotl.charges[index].elapsed_ticks >= self.kotl.charges[index].max_ticks {
                ready.push(self.kotl.charges.remove(index));
            }
        }
        for charge in ready.into_iter().rev() {
            self.launch_illuminate_wave(charge);
        }
    }

    fn tick_kotl_waves(&mut self) {
        if self.kotl.waves.is_empty() {
            return;
        }
        let mut waves = std::mem::take(&mut self.kotl.waves);
        waves.retain_mut(|wave| {
            let previous_distance = wave.traveled;
            let prev = offset_by_milli(
                wave.origin,
                wave.dir_x_milli,
                wave.dir_y_milli,
                wave.traveled,
            );
            wave.traveled = wave
                .traveled
                .saturating_add(wave.speed_per_tick)
                .min(wave.max_distance);
            let cur = offset_by_milli(
                wave.origin,
                wave.dir_x_milli,
                wave.dir_y_milli,
                wave.traveled,
            );
            let reach = Fixed::from_int(wave.radius);
            let sight_step = (wave.vision_radius / 4).max(1);
            if previous_distance == 0
                || previous_distance / sight_step != wave.traveled / sight_step
                || wave.traveled == wave.max_distance
            {
                self.add_fow_viewer(wave.side, cur, wave.vision_radius, wave.vision_ticks);
            }
            let mut nearby = Vec::new();
            self.bodies
                .near(cur, reach + rules::units(wave.speed_per_tick), |body| {
                    nearby.push(body.entity);
                });
            nearby.sort_unstable();
            for other in nearby {
                if wave.struck.len() >= MAX_WAVE_STRUCK {
                    break;
                }
                if !wave.struck.contains(&other) && self.alive(other) {
                    self.apply_illuminate_wave_hit(wave, other, prev, cur, reach);
                }
            }
            wave.traveled < wave.max_distance
        });
        self.kotl.waves = waves;
    }

    fn apply_illuminate_wave_hit(
        &mut self,
        wave: &mut IlluminateWave,
        other: Entity,
        prev: Vec2,
        cur: Vec2,
        reach: Fixed,
    ) {
        if self.is_out_of_world(other) {
            return;
        }
        let Some(vpos) = self.pos(other) else {
            return;
        };
        let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
        if segment_distance_squared(vpos, prev, cur) > (reach + hull).squared_raw() {
            return;
        }
        let other_side = self.team.get(other).copied();
        if other_side == Some(wave.side) {
            let healable = self.kind.get(other).is_some_and(|&k| {
                matches!(
                    k,
                    UnitKind::Hero
                        | UnitKind::CreepMelee
                        | UnitKind::CreepRanged
                        | UnitKind::CreepFlagbearer
                        | UnitKind::CreepSiege
                        | UnitKind::CreepNeutral
                )
            });
            if wave.heal > 0 && healable {
                wave.struck.push(other);
                let healed = super::restoration::heal(
                    other,
                    Fixed::from_int(wave.heal),
                    None,
                    &self.stats,
                    &mut self.health,
                    &mut self.modifiers,
                );
                if healed > Fixed::ZERO {
                    self.tell_healed(
                        (wave.caster, Inflictor::Ability(AbilityId::ILLUMINATE)),
                        other,
                        healed.to_int(),
                        0,
                    );
                }
            }
        } else if self
            .kind
            .get(other)
            .is_some_and(|&k| kind_def(k).struck_by_area_spells)
            && self
                .stats
                .get(other)
                .is_some_and(|s| !s.invulnerable && !s.out_of_world)
        {
            wave.struck.push(other);
            self.push_spell_hit(
                Some(wave.caster),
                AbilityId::ILLUMINATE,
                other,
                wave.damage,
                DamageKind::Magical,
                wave.amp_bp,
            );
        }
    }

    fn tick_kotl_knockbacks(&mut self) {
        if self.kotl.knockbacks.is_empty() {
            return;
        }
        let mut knockbacks = std::mem::take(&mut self.kotl.knockbacks);
        knockbacks.retain_mut(|knockback| self.step_blinding_knockback(knockback));
        self.kotl.knockbacks = knockbacks;
    }

    fn step_blinding_knockback(&mut self, knockback: &mut BlindingKnockback) -> bool {
        let victim = knockback.victim;
        let Some(at) = self
            .pos(victim)
            .filter(|_| self.forced_move_allowed(victim))
        else {
            self.stop_blinding_knockback(*knockback);
            return false;
        };
        let ticks = i32::from(knockback.ticks_left);
        let offset = Vec2 {
            x: Fixed {
                raw: knockback.remaining.x.raw / ticks,
            },
            y: Fixed {
                raw: knockback.remaining.y.raw / ticks,
            },
        };
        knockback.remaining -= offset;
        knockback.ticks_left -= 1;
        let aim = at + offset;
        let landed = if knockback.ticks_left == 0 {
            let landed = self.resolve_landing_for(victim, aim).at;
            self.fell_trees_along(
                landed,
                landed,
                BLINDING_LIGHT_LANDING_TREE_RADIUS,
                knockback.caster,
            );
            landed
        } else {
            bota_core::clamp_to_map(aim)
        };
        if let Some(transform) = self.transform.get_mut(victim) {
            transform.pos = landed;
        }
        knockback.ticks_left > 0
    }

    fn tick_kotl_solar_binds(&mut self) {
        let mut binds = std::mem::take(&mut self.kotl.solar_binds);
        binds.retain_mut(|track| self.step_solar_bind(track));
        self.kotl.solar_binds = binds;
    }

    fn step_solar_bind(&mut self, track: &mut SolarBindTrack) -> bool {
        let Some(at) = self.pos(track.victim).filter(|_| self.alive(track.victim)) else {
            return false;
        };
        let Some(modifier) = self.modifiers.get_mut(track.victim).and_then(|mods| {
            mods.0.iter_mut().find(|held| {
                held.ticks_left != Some(0)
                    && held.source == Some(track.caster)
                    && held.kind.effect_id() == EffectId::SOLAR_BIND
            })
        }) else {
            return false;
        };
        let moved = distance(track.last_pos, at);
        track.last_pos = at;
        if moved < rules::units(2000) {
            track.moved += moved;
        }
        let slow = (i64::from(track.moved.raw) * i64::from(track.slow_per_100)
            / i64::from(Fixed::ONE.raw))
        .clamp(0, 10_000) as i16;
        if modifier.move_speed_bp != -slow {
            modifier.move_speed_bp = -slow;
            self.refresh_stats_of(track.victim);
        }
        true
    }

    fn tick_kotl_wisps(&mut self) {
        if self.kotl.wisps.is_empty() {
            return;
        }
        let mut wisps = std::mem::take(&mut self.kotl.wisps);
        wisps.retain_mut(|wisp| self.step_kotl_wisp(wisp));
        self.kotl.wisps = wisps;
    }

    fn step_kotl_wisp(&mut self, wisp: &mut WillOWispBeacon) -> bool {
        if !self.alive(wisp.beacon) {
            self.clear_wisp_hypnosis(wisp);
            return false;
        }
        wisp.phase_ticks -= 1;
        if wisp.phase_ticks > 0 {
            if wisp.on {
                self.pull_wisp_targets(wisp);
            }
            return true;
        }
        if !wisp.on {
            wisp.on = true;
            wisp.phase_ticks = wisp.on_ticks;
            self.pull_wisp_targets(wisp);
            return true;
        }
        self.clear_wisp_hypnosis(wisp);
        wisp.on = false;
        wisp.pulses_left -= 1;
        if wisp.pulses_left == 0 {
            self.remove_wisp(wisp);
            return false;
        }
        wisp.phase_ticks = wisp.off_ticks;
        true
    }

    fn pull_wisp_targets(&mut self, wisp: &mut WillOWispBeacon) {
        let radius = self.widened_of(wisp.caster, wisp.radius);
        let mut nearby = Vec::new();
        self.bodies.near(wisp.pos, radius, |body| {
            if body.is_hero {
                nearby.push(body.entity);
            }
        });
        nearby.sort_unstable();
        for enemy in nearby {
            if self.team.get(enemy) == Some(&wisp.side)
                || !self.valid_area_enemy(wisp.side, enemy, true)
            {
                continue;
            }
            let Some(at) = self.pos(enemy) else {
                continue;
            };
            let hull = self.hull.get(enemy).map_or(Fixed::ZERO, |h| h.bound);
            if !at.within(wisp.pos, radius + hull) {
                continue;
            }
            if !wisp.targets.contains(&enemy) && wisp.targets.len() < MAX_WAVE_STRUCK {
                wisp.targets.push(enemy);
                self.hit_wisp_target(wisp, enemy);
            }
            let hypnotized = self.modifiers.get(enemy).is_some_and(|mods| {
                mods.active().any(|held| {
                    held.source == Some(wisp.beacon)
                        && held.kind.effect_id() == EffectId::WILL_O_WISP
                })
            });
            if !hypnotized || !self.forced_move_allowed(enemy) || at == wisp.pos {
                continue;
            }
            let step = wisp.pull_step.min(distance(at, wisp.pos).to_int());
            let (dx, dy, _) = unit_dir_milli(at, wisp.pos, Angle::default());
            let aim = offset_by_milli(at, dx, dy, step);
            let landed = self.resolve_landing_for(enemy, aim).at;
            if let Some(transform) = self.transform.get_mut(enemy) {
                transform.pos = landed;
            }
        }
    }

    fn hit_wisp_target(&mut self, wisp: &WillOWispBeacon, enemy: Entity) {
        let amp = self.outgoing_spell_amp_bp(Some(wisp.caster), DamageKind::Magical);
        self.push_spell_hit(
            Some(wisp.caster),
            AbilityId::WILL_O_WISP,
            enemy,
            wisp.damage,
            DamageKind::Magical,
            amp,
        );
        self.apply_ability_mod(
            enemy,
            WISP_HYPNOSIS,
            Some(wisp.beacon),
            AbilityId::WILL_O_WISP,
            Some(u32::from(wisp.phase_ticks)),
        );
        self.refresh_stats_of(enemy);
    }

    fn tick_kotl_bright_speed_vision(&mut self) {
        let carriers: Vec<(Entity, Vec2, Team)> = self
            .seats
            .iter()
            .filter_map(|s| s.unit)
            .filter_map(|e| {
                if !self.alive(e)
                    || self.broken(e)
                    || self.wears_illusion(e)
                    || !self.has_ability_or_innate(e, AbilityId::BRIGHT_SPEED)
                {
                    return None;
                }
                Some((e, self.pos(e)?, *self.team.get(e)?))
            })
            .collect();
        self.kotl
            .bright_tracks
            .retain(|t| carriers.iter().any(|(e, _, _)| *e == t.unit));
        let data = &KEEPER_OF_THE_LIGHT_BRIGHT_SPEED;
        for (unit, pos, side) in carriers {
            let step_dist = self.ab_int(unit, data, "movement_per_vision", 0).max(1);
            let vis_radius = self.ab_int(unit, data, "vision_radius", 0);
            let vis_ticks = self.ab_ticks(unit, data, "vision_duration", 0).max(1);
            if let Some(track) = self.kotl.bright_tracks.iter_mut().find(|t| t.unit == unit) {
                let moved = distance(track.last_pos, pos);
                track.last_pos = pos;
                if moved < rules::units(2000) {
                    track.moved_accum += moved;
                    let step = rules::units(step_dist);
                    if track.moved_accum >= step {
                        track.moved_accum.raw %= step.raw;
                        self.add_fow_viewer(side, pos, vis_radius, vis_ticks);
                    }
                }
            } else if self.kotl.bright_tracks.len() < MAX_KOTL_RECORDS {
                self.kotl.bright_tracks.push(BrightSpeedTrack {
                    unit,
                    last_pos: pos,
                    moved_accum: Fixed::ZERO,
                });
            }
        }
    }
}

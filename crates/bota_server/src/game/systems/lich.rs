//! Lich's abilities: Frost Blast, Frost Shield, Sinister Gaze, Ice Spire (Shard),
//! Chain Frost, and Death Charge innate.

use bota_core::heroes::clinkz::data::CLINKZ_DEATH_PACT_V;
use bota_core::heroes::rattletrap::data::RATTLETRAP_ROCKET_FLARE_V;
use bota_core::heroes::zeus::data::ZUUS_HEAVENLY_JUMP_V;
use bota_core::{
    Dispel, Lv, ModFlags, ModifierKind, StatDelta, facing_towards, isqrt64, move_towards, rules,
};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind};

use crate::engine::Entity;
use crate::game::{
    ActionPhase, ActionState, CooldownAdjust, Def, Event, Purpose, TrackingPayload,
    TrackingProjectile, World, wire_id,
};
use bota_core::heroes::lich::data::{
    LICH_CHAIN_FROST_V, LICH_DEATH_CHARGE_V, LICH_FROST_NOVA_V, LICH_FROST_SHIELD_V,
    LICH_ICE_SPIRE_V, LICH_SINISTER_GAZE_V,
};

impl World {
    pub(crate) fn is_own_ice_spire(&self, lich: Entity, unit: Entity) -> bool {
        self.alive(unit)
            && self.modifiers.get(unit).is_some_and(|m| {
                m.active().any(|h| {
                    h.source == Some(lich) && h.kind.effect_id() == EffectId::LICH_ICE_SPIRE
                })
            })
    }

    pub(crate) fn can_target_own_ice_spire(
        &self,
        caster: Entity,
        ability: AbilityId,
        unit: Entity,
    ) -> bool {
        matches!(ability, AbilityId::FROST_SHIELD | AbilityId::CHAIN_FROST)
            && self.is_own_ice_spire(caster, unit)
    }

    pub(crate) fn valid_lich_friendly_target(
        &self,
        caster: Entity,
        ability: AbilityId,
        on: Entity,
    ) -> bool {
        if self.team.get(on) != self.team.get(caster) {
            return false;
        }
        match ability {
            AbilityId::FROST_SHIELD => {
                self.can_target_own_ice_spire(caster, ability, on)
                    || self.kind.get(on).is_some_and(|&k| {
                        bota_core::heroes::lich::FROST_SHIELD.targets.takes(k, true)
                    })
            }
            AbilityId::DEATH_CHARGE => {
                on != caster
                    && self.kind.get(on).is_some_and(|&k| {
                        bota_core::heroes::lich::DEATH_CHARGE.targets.takes(k, true)
                    })
                    && !self.def.get(on).is_some_and(|Def(d)| d.ancient)
            }
            _ => true,
        }
    }

    pub(crate) fn is_channelling_scepter_gaze(&self, unit: Entity) -> bool {
        self.has_scepter(unit)
            && self.action.get(unit).is_some_and(|a| {
                matches!(
                    a.state,
                    ActionState::CastAbility {
                        slot,
                        phase: ActionPhase::During { .. },
                        ..
                    } if self.ability_in(unit, slot) == AbilityId::SINISTER_GAZE
                )
            })
    }

    /// Q — Frost Blast (`lich_frost_nova`): primary + AoE Magical damage and MS/AS slow.
    pub(crate) fn cast_frost_blast(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, AbilityId::FROST_BLAST, target, None, false)
        else {
            return false;
        };
        if self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, uc.target, AbilityId::FROST_BLAST, true)
        {
            return true;
        }
        let primary = uc.target;
        let center = uc.to;
        let dmg = self.lv_int(caster, &LICH_FROST_NOVA_V.damage, lvl);
        let aoe_dmg = self.lv_int(caster, &LICH_FROST_NOVA_V.aoe_damage, lvl);
        let rad = self.lv_int(caster, &LICH_FROST_NOVA_V.radius, lvl);
        let dur = self.lv_ticks(caster, &LICH_FROST_NOVA_V.ability_duration, lvl);
        let ms_slow = self.lv_int(caster, &LICH_FROST_NOVA_V.slow_movement_speed, lvl);
        let as_slow = self.lv_int(caster, &LICH_FROST_NOVA_V.slow_attack_speed_primary, lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let slow_mod = ModifierKind::StatMod {
            effect: EffectId::LICH_FROSTNOVA_SLOW,
            dispel: Dispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: ms_slow.clamp(-100, 100) as i16,
                attack_speed: as_slow.clamp(-1000, 1000) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.push_spell_hit(
            Some(caster),
            AbilityId::FROST_BLAST,
            primary,
            dmg,
            DamageKind::Magical,
            amp,
        );
        let mut victims = self.enemy_area_targets(caster, center, rad, true);
        if !victims.contains(&primary)
            && self.alive(primary)
            && !self.is_spell_blocked(primary, false)
        {
            victims.push(primary);
        }
        for v in victims {
            self.push_spell_hit(
                Some(caster),
                AbilityId::FROST_BLAST,
                v,
                aoe_dmg,
                DamageKind::Magical,
                amp,
            );
            self.apply_ability_mod(v, slow_mod, Some(caster), AbilityId::FROST_BLAST, Some(dur));
        }
        true
    }

    /// W — Frost Shield: allied attack damage reduction, optional L25 HP regen, and 1s AoE pulses.
    pub(crate) fn cast_frost_shield(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let uc = self.validate_unit_cast(caster, AbilityId::FROST_SHIELD, target, None, true)?;
        let on = uc.target;
        let mc = self
            .lv_int(caster, &LICH_FROST_SHIELD_V.ability_charges, lvl)
            .max(0) as u8;
        let cd = if mc > 0 {
            let restore = self.lv_ticks(
                caster,
                &LICH_FROST_SHIELD_V.ability_charge_restore_time,
                lvl,
            );
            self.spend_ability_charge(caster, AbilityId::FROST_SHIELD, mc, restore)?
        } else {
            CooldownAdjust::None
        };
        let red = self.lv_int(caster, &LICH_FROST_SHIELD_V.damage_reduction, lvl);
        let regen = self.lv_int(caster, &LICH_FROST_SHIELD_V.health_regen, lvl);
        let pulse_dmg = self.lv_int(caster, &LICH_FROST_SHIELD_V.damage, lvl);
        let interval = self
            .lv_ticks(caster, &LICH_FROST_SHIELD_V.interval, lvl)
            .max(1) as u16;
        let dur = self.lv_ticks(caster, &LICH_FROST_SHIELD_V.duration, lvl);
        let kind = ModifierKind::Periodic {
            effect: EffectId::LICH_FROST_SHIELD,
            dispel: Dispel::Basic,
            interval_ticks: interval,
            amount: pulse_dmg,
            kind: DamageKind::Magical,
            is_heal: false,
            lethal: true,
            since: self.tick,
            delta: StatDelta {
                incoming_damage_pct: -(red.clamp(0, 100) as i16),
                hp_regen_tenths: (regen.clamp(0, 1000) * 10) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(on, kind, Some(caster), AbilityId::FROST_SHIELD, Some(dur));
        self.refresh_stats_of(on);
        Some(cd)
    }

    pub(crate) fn pulse_frost_shield(
        &mut self,
        bearer: Entity,
        owner: Option<Entity>,
        pulse_dmg: i32,
    ) {
        let (Some(lich), Some(center)) = (owner, self.pos(bearer)) else {
            return;
        };
        if !self.alive(bearer) {
            return;
        }
        let lvl = usize::from(self.carried_level(lich, AbilityId::FROST_SHIELD).max(1) - 1);
        let rad = self.lv_int(lich, &LICH_FROST_SHIELD_V.radius, lvl);
        let ms_slow = self.lv_int(lich, &LICH_FROST_SHIELD_V.movement_slow, lvl);
        let slow_dur = self.lv_ticks(lich, &LICH_FROST_SHIELD_V.slow_duration, lvl);
        let amp = self.outgoing_spell_amp_bp(Some(lich), DamageKind::Magical);
        let slow_mod = ModifierKind::StatMod {
            effect: EffectId::LICH_FROST_SHIELD_SLOW,
            dispel: Dispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -(ms_slow.clamp(0, 100) as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        for v in self.enemy_area_targets(lich, center, rad, true) {
            self.push_spell_hit(
                Some(lich),
                AbilityId::FROST_SHIELD,
                v,
                pulse_dmg,
                DamageKind::Magical,
                amp,
            );
            self.apply_ability_mod(
                v,
                slow_mod,
                Some(lich),
                AbilityId::FROST_SHIELD,
                Some(slow_dur),
            );
        }
    }

    /// E — Sinister Gaze: channeled hypnotic pull toward Lich and current-mana drain (+Scepter AoE).
    pub(crate) fn sinister_gaze_begins(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        if !self.alive(caster) {
            return None;
        }
        let cpos = self.pos(caster)?;
        let lvl = usize::from(self.carried_level(caster, AbilityId::SINISTER_GAZE).max(1) - 1);
        let victims = if self.has_scepter(caster) {
            let (_, spot, _) =
                self.validate_point_cast(caster, AbilityId::SINISTER_GAZE, target, None)?;
            let aoe = self.lv_int(caster, &LICH_SINISTER_GAZE_V.aoe_scepter, lvl);
            self.enemy_area_targets(caster, spot, aoe, true)
        } else {
            let uc =
                self.validate_unit_cast(caster, AbilityId::SINISTER_GAZE, target, None, false)?;
            if !self.item_wave_c.reflecting
                || self.resolve_unit_spell_target(caster, uc.target, AbilityId::SINISTER_GAZE, true)
            {
                self.area_targets_from([uc.target])
            } else {
                self.area_targets_from([])
            }
        };
        let dur = self
            .lv_ticks(caster, &LICH_SINISTER_GAZE_V.channel_duration, lvl)
            .max(1);
        let dest_pct = self.lv_int(caster, &LICH_SINISTER_GAZE_V.destination, lvl);
        for v in victims {
            if !self.alive(v) || self.is_spell_blocked(v, false) {
                continue;
            }
            let dist = self
                .pos(v)
                .map_or(0, |p| (isqrt64(cpos.distance_squared(p)) >> 16) as i32);
            let total_pull = (dist * dest_pct / 100).clamp(0, i32::from(i16::MAX)) as i16;
            let kind = ModifierKind::StatMod {
                effect: EffectId::LICH_SINISTER_GAZE,
                dispel: Dispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed: total_pull,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::STUNNED,
            };
            self.apply_ability_mod(v, kind, Some(caster), AbilityId::SINISTER_GAZE, Some(dur));
            if !self.is_debuff_immune(v) {
                self.cancel_action(v);
                self.forget_walk(v);
            }
        }
        Some(CooldownAdjust::None)
    }

    pub(crate) fn sinister_gaze_holds(&mut self, caster: Entity, _target: Target) -> bool {
        let Some(cpos) = self.alive(caster).then(|| self.pos(caster)).flatten() else {
            return false;
        };
        let lvl = usize::from(self.carried_level(caster, AbilityId::SINISTER_GAZE).max(1) - 1);
        let drain_pct = self.lv_int(caster, &LICH_SINISTER_GAZE_V.mana_drain, lvl);
        let tps = rules::TICKS_PER_SECOND as i32;
        let mut active_any = false;
        let entities: Vec<Entity> = self.entities.iter().collect();
        for v in entities {
            let Some((total_pull, left, total)) = self.modifiers.get(v).and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    ModifierKind::StatMod {
                        effect: EffectId::LICH_SINISTER_GAZE,
                        delta,
                        ..
                    } if h.source == Some(caster) => {
                        Some((i32::from(delta.move_speed), h.ticks_left?, h.ticks_total?))
                    }
                    _ => None,
                })
            }) else {
                continue;
            };
            if !self.alive(v) || total == 0 {
                continue;
            }
            active_any = true;
            if self.is_debuff_immune(v) {
                continue;
            }
            let s = i64::from(total.saturating_sub(left));
            let t = i64::from(total);
            let step = (i64::from(total_pull) * (s + 1) / t - i64::from(total_pull) * s / t) as i32;
            if let Some(vpos) = self.pos(v) {
                let next = if step > 0 {
                    move_towards(vpos, cpos, rules::units(step))
                } else {
                    vpos
                };
                if let Some(tr) = self.transform.get_mut(v) {
                    if vpos != cpos {
                        tr.facing = facing_towards(vpos, cpos);
                    }
                    tr.pos = next;
                }
            }
            let rate = self.mana_loss_rate(v);
            if drain_pct > 0
                && let Some(mp) = self.mana.get_mut(v)
                && mp.mana > Fixed::ZERO
            {
                let take = (mp.mana * Fixed::from_ratio(drain_pct, 100 * tps))
                    .max(Fixed::from_ratio(1, tps));
                let take = super::applied::mana_loss_after(take, rate).min(mp.mana);
                mp.mana -= take;
                if let (Some(max_mp), Some(c_mp)) = (
                    self.stats.get(caster).map(|st| st.max_mana),
                    self.mana.get_mut(caster),
                ) {
                    c_mp.restore(take, max_mp);
                }
            }
        }
        active_any || self.has_scepter(caster)
    }

    pub(crate) fn sinister_gaze_ends(&mut self, caster: Entity, _target: Target) {
        let entities: Vec<Entity> = self.entities.iter().collect();
        for v in entities {
            self.remove_modifiers_where(v, crate::game::RemovalReason::Replaced, |h| {
                h.source == Some(caster) && h.kind.effect_id() == EffectId::LICH_SINISTER_GAZE
            });
        }
    }

    /// D (Shard) — Ice Spire: spawns a `4`-hero-hit icicle with `-25%` MS aura and Chain Frost bounce anchor.
    pub(crate) fn cast_ice_spire(&mut self, caster: Entity, _lvl: usize, target: Target) -> bool {
        if !self.alive(caster) || !self.has_shard(caster) {
            return false;
        }
        let Some((_, spot, _)) =
            self.validate_point_cast(caster, AbilityId::ICE_SPIRE, target, None)
        else {
            return false;
        };
        let dur = self.lv_ticks(caster, &LICH_ICE_SPIRE_V.duration, 0);
        let hits = self
            .lv_int(caster, &LICH_ICE_SPIRE_V.max_hero_attacks, 0)
            .max(1) as u16;
        let rad = self.lv_int(caster, &LICH_ICE_SPIRE_V.aura_radius, 0);
        let spire = self.spawn_timed_summon(
            caster,
            AbilityId::ICE_SPIRE,
            &bota_core::heroes::lich::ICE_SPIRE_UNIT,
            spot,
            dur,
            Some(hits),
            0,
        );
        let kind = ModifierKind::Periodic {
            effect: EffectId::LICH_ICE_SPIRE,
            dispel: Dispel::No,
            interval_ticks: 1,
            amount: rad,
            kind: DamageKind::Magical,
            is_heal: false,
            lethal: true,
            since: self.tick,
            delta: StatDelta::ZERO,
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(spire, kind, Some(caster), AbilityId::ICE_SPIRE, None);
        self.pulse_ice_spire(spire, Some(caster), rad);
        true
    }

    pub(crate) fn pulse_ice_spire(&mut self, spire: Entity, owner: Option<Entity>, rad: i32) {
        let (Some(lich), Some(spos)) = (owner, self.pos(spire)) else {
            return;
        };
        if !self.alive(spire) {
            return;
        }
        let ms_slow = self.lv_int(lich, &LICH_ICE_SPIRE_V.bonus_movespeed, 0);
        let debuff = ModifierKind::StatMod {
            effect: EffectId::LICH_ICE_SPIRE_DEBUFF,
            dispel: Dispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: ms_slow.clamp(-100, 100) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        for v in self.enemy_area_targets(lich, spos, rad, true) {
            self.apply_ability_mod(
                v,
                debuff,
                Some(lich),
                AbilityId::ICE_SPIRE,
                Some(rules::AURA_LINGER_TICKS),
            );
        }
    }

    /// Innate active — Death Charge: sacrifices an allied basic creep to restore mana and grant XP.
    pub(crate) fn cast_death_charge(
        &mut self,
        caster: Entity,
        _lvl: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let uc = self.validate_unit_cast(caster, AbilityId::DEATH_CHARGE, target, None, false)?;
        let on = uc.target;
        if !self.valid_lich_friendly_target(caster, AbilityId::DEATH_CHARGE, on) {
            return None;
        }
        let mc = self
            .lv_int(caster, &LICH_DEATH_CHARGE_V.ability_charges, 0)
            .max(1) as u8;
        let restore = self.lv_ticks(caster, &LICH_DEATH_CHARGE_V.ability_charge_restore_time, 0);
        let cd = self.spend_ability_charge(caster, AbilityId::DEATH_CHARGE, mc, restore)?;
        let cur_hp = self.health.get(on).map_or(0, |h| h.hp.to_int().max(0));
        let mana_pct = self.lv_int(
            caster,
            &LICH_DEATH_CHARGE_V.active_mana_restore_pct_of_health,
            0,
        );
        let mana_gain = cur_hp * mana_pct / 100;
        if mana_gain > 0 {
            let (_, refilled) = self.refill_pools(caster, caster, 0, mana_gain);
            if refilled > 0 {
                self.tell_healed(
                    (caster, Inflictor::Ability(AbilityId::DEATH_CHARGE)),
                    caster,
                    0,
                    refilled,
                );
            }
        }
        let xp_pct = self.lv_int(caster, &LICH_DEATH_CHARGE_V.xp_pct, 0);
        let base_xp = self.bounty.get(on).map_or(0, |b| b.xp);
        let xp_gain = base_xp * xp_pct / 100;
        if xp_gain > 0
            && let Some(seat) = self.seats.iter().position(|s| s.unit == Some(caster))
        {
            let mut ev = Vec::new();
            self.grant_xp(seat, xp_gain, &mut ev);
            self.events.extend(ev);
        }
        self.despawn(on);
        Some(cd)
    }

    /// R — Chain Frost: launches a bouncing frost orb at an enemy unit or Lich's Ice Spire.
    pub(crate) fn cast_chain_frost(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, AbilityId::CHAIN_FROST, target, None, false)
        else {
            return false;
        };
        self.launch_chain_frost(
            caster,
            lvl,
            uc.target,
            !self.is_own_ice_spire(caster, uc.target),
        )
    }

    pub(crate) fn launch_chain_frost(
        &mut self,
        caster: Entity,
        lvl: usize,
        on: Entity,
        blockable: bool,
    ) -> bool {
        let (Some(from), Some(to), Some(side)) = (
            self.pos(caster),
            self.pos(on),
            self.team.get(caster).copied(),
        ) else {
            return false;
        };
        let dmg = self.lv_int(caster, &LICH_CHAIN_FROST_V.damage, lvl);
        let jumps = self.lv_int(caster, &LICH_CHAIN_FROST_V.jumps, lvl).max(0) as u16;
        let unlimited = self.lv_int(caster, &LICH_CHAIN_FROST_V.has_unlimited_jumps, lvl) > 0;
        let bounces_left = if unlimited { 255 } else { jumps };
        let jump_range = self.lv_int(caster, &LICH_CHAIN_FROST_V.jump_range, lvl);
        let speed = self
            .lv_int(caster, &LICH_CHAIN_FROST_V.initial_projectile_speed, lvl)
            .max(100);
        let ms_slow = self.lv_int(caster, &LICH_CHAIN_FROST_V.slow_movement_speed, lvl);
        let as_slow = self.lv_int(caster, &LICH_CHAIN_FROST_V.slow_attack_speed, lvl);
        let slow_dur = self.lv_ticks(caster, &LICH_CHAIN_FROST_V.slow_duration, lvl);
        let slow_mod = ModifierKind::StatMod {
            effect: EffectId::LICH_CHAINFROST_SLOW,
            dispel: Dispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: ms_slow.clamp(-100, 100) as i16,
                attack_speed: as_slow.clamp(-1000, 1000) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        let proj = TrackingProjectile {
            owner: caster,
            target: on,
            last_pos: to,
            speed,
            disjointable: false,
            payload: TrackingPayload::SpellHit {
                ability: AbilityId::CHAIN_FROST,
                damage: dmg,
                damage_kind: DamageKind::Magical,
                damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical),
                stun_ticks: bounces_left,
                modifier: Some(slow_mod),
                modifier_ticks: slow_dur,
                aoe_radius: jump_range,
                pierces_bkb: false,
                blockable,
                reflected: self.item_wave_c.reflecting,
                source_team: side,
                lance_summon: None,
            },
        };
        self.spawn_tracking_projectile(from, side, proj);
        true
    }

    pub(crate) fn chain_frost_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::SpellHit {
            damage,
            damage_kind,
            damage_amp_bp,
            stun_ticks: bounces_left,
            modifier,
            modifier_ticks,
            aoe_radius: jump_range,
            blockable,
            reflected,
            source_team,
            ..
        } = proj.payload
        else {
            return;
        };
        let ab = AbilityId::CHAIN_FROST;
        let at = self.pos(proj.target).unwrap_or(proj.last_pos);
        self.emit_projectile_landed(missile, Inflictor::Ability(ab), proj.owner, proj.target, at);
        let lvl_u8 = self.carried_level(proj.owner, ab).max(1);
        let lvl = usize::from(lvl_u8 - 1);
        let vis_rad = self.lv_int(proj.owner, &LICH_CHAIN_FROST_V.vision_radius, lvl);
        if vis_rad > 0 {
            self.add_fow_viewer(source_team, at, vis_rad, rules::TICKS_PER_SECOND);
        }
        if blockable
            && self.alive(proj.target)
            && self.check_ability_spell_shield(
                proj.owner,
                proj.target,
                ab,
                lvl_u8,
                source_team,
                reflected,
            )
        {
            return;
        }
        if self.is_own_ice_spire(proj.owner, proj.target) {
            if self.wears_effect(proj.target, EffectId::LICH_FROST_SHIELD) {
                let fs_lvl = usize::from(
                    self.carried_level(proj.owner, AbilityId::FROST_SHIELD)
                        .max(1)
                        - 1,
                );
                let fs_dmg = self.lv_int(proj.owner, &LICH_FROST_SHIELD_V.damage, fs_lvl);
                self.pulse_frost_shield(proj.target, Some(proj.owner), fs_dmg);
            }
        } else if self.alive(proj.target) && !self.is_spell_blocked(proj.target, false) {
            if damage > 0 {
                self.push_spell_hit(
                    Some(proj.owner),
                    ab,
                    proj.target,
                    damage,
                    damage_kind,
                    damage_amp_bp,
                );
            }
            if let Some(kind) = modifier
                && modifier_ticks > 0
            {
                self.apply_ability_mod(
                    proj.target,
                    kind,
                    Some(proj.owner),
                    ab,
                    Some(modifier_ticks),
                );
            }
        }
        if bounces_left == 0 {
            return;
        }
        let reach = self.widened_of(proj.owner, jump_range);
        let enemies: Vec<Entity> = self
            .area_enemies(at, source_team, reach, false)
            .into_iter()
            .filter(|&e| e != proj.target && self.shows(source_team, e))
            .collect();
        let next_target = if !enemies.is_empty() {
            let pick = self
                .rng
                .global(Purpose::HitOrder)
                .below(enemies.len() as u32) as usize;
            Some(enemies[pick])
        } else {
            self.entities
                .iter()
                .filter(|&e| {
                    e != proj.target
                        && self.is_own_ice_spire(proj.owner, e)
                        && self.pos(e).is_some_and(|p| p.within(at, reach))
                })
                .min_by_key(|&e| self.pos(e).map_or(i64::MAX, |p| at.distance_squared(p)))
        };
        let Some(next) = next_target else {
            return;
        };
        let Some(next_pos) = self.pos(next) else {
            return;
        };
        let bonus_dmg = self.lv_int(proj.owner, &LICH_CHAIN_FROST_V.bonus_jump_damage, lvl);
        let bounce_spd = self
            .lv_int(proj.owner, &LICH_CHAIN_FROST_V.projectile_speed, lvl)
            .max(100);
        let next_bounces = bounces_left - 1;
        let bounce_proj = TrackingProjectile {
            owner: proj.owner,
            target: next,
            last_pos: next_pos,
            speed: bounce_spd,
            disjointable: false,
            payload: TrackingPayload::SpellHit {
                ability: ab,
                damage: damage.saturating_add(bonus_dmg),
                damage_kind,
                damage_amp_bp,
                stun_ticks: next_bounces,
                modifier,
                modifier_ticks,
                aoe_radius: jump_range,
                pierces_bkb: false,
                blockable: false,
                reflected,
                source_team,
                lance_summon: None,
            },
        };
        self.spawn_tracking_projectile(at, source_team, bounce_proj);
    }

    /// Death Charge passive mana restore on nearby unit death + L20 Chain Frost on Lich death.
    pub(crate) fn on_death_lich(&mut self, fallen: Entity, killer: Option<Entity>) {
        self.restore_death_charge_mana(fallen);
        self.cast_chain_frost_on_death(fallen, killer);
    }

    fn restore_death_charge_mana(&mut self, fallen: Entity) {
        // 1. Death Charge passive: any unit dying within 1200 radius of a living Lich restores
        // 2.5% max mana (creep) or 15% max mana (real hero).
        if let Some(fpos) = self.pos(fallen) {
            let is_hero = self.is_real_hero(fallen);
            let liches: Vec<Entity> = self
                .seats
                .iter()
                .filter_map(|s| s.unit)
                .filter(|&u| {
                    u != fallen
                        && self.has_ability_or_innate(u, AbilityId::DEATH_CHARGE)
                        && self.alive(u)
                        && !self.wears_illusion(u)
                        && !self.broken(u)
                        && self
                            .pos(u)
                            .is_some_and(|p| p.within(fpos, rules::units(1200)))
                })
                .collect();
            for lich in liches {
                let max_mp = self.stats.get(lich).map_or(0, |s| s.max_mana.to_int());
                let restore = if is_hero {
                    max_mp * 15 / 100
                } else {
                    max_mp * 25 / 1000
                };
                if restore > 0 {
                    let (_, refilled) = self.refill_pools(lich, lich, 0, restore);
                    if refilled > 0 {
                        self.tell_healed(
                            (lich, Inflictor::Ability(AbilityId::DEATH_CHARGE)),
                            lich,
                            0,
                            refilled,
                        );
                    }
                }
            }
        }
    }

    fn cast_chain_frost_on_death(&mut self, fallen: Entity, killer: Option<Entity>) {
        // 2. L20 Talent: Chain Frost on Lich Death (`should_fire_chain_frost_on_death`).
        if !self.wears_illusion(fallen) {
            let cf_lvl = self.carried_level(fallen, AbilityId::CHAIN_FROST);
            if cf_lvl > 0 {
                let idx = usize::from(cf_lvl - 1);
                if self.lv_int(
                    fallen,
                    &LICH_CHAIN_FROST_V.should_fire_chain_frost_on_death,
                    idx,
                ) > 0
                    && let Some(pos) = self.pos(fallen)
                {
                    let range = self.reach_of(
                        fallen,
                        self.ability_cast_range(fallen, AbilityId::CHAIN_FROST, cf_lvl, false),
                    );
                    let target = killer
                        .filter(|&k| {
                            k != fallen
                                && self.alive(k)
                                && self.hostile_unseen(fallen, k)
                                && self.spell_can_hit(AbilityId::CHAIN_FROST, k)
                                && self
                                    .pos(k)
                                    .is_some_and(|p| p.within(pos, rules::units(range)))
                        })
                        .or_else(|| {
                            self.enemy_area_targets(fallen, pos, range, true)
                                .into_iter()
                                .min_by_key(|&e| {
                                    let hero = self.kind.get(e) == Some(&UnitKind::Hero);
                                    let d2 =
                                        self.pos(e).map_or(i64::MAX, |p| pos.distance_squared(p));
                                    (!hero, d2)
                                })
                        });
                    if let Some(on) = target {
                        self.launch_chain_frost(fallen, idx, on, false);
                    }
                }
            }
        }
    }

    /// Ticks imported ability charge rules for learned abilities that use the shared store.
    pub(crate) fn tick_data_ability_charges(&mut self) {
        for idx in 0..self.seats.len() {
            let Some(e) = self.seats[idx].unit else {
                continue;
            };
            let charged = [
                (
                    AbilityId::HEAVENLY_JUMP,
                    &ZUUS_HEAVENLY_JUMP_V.ability_charges,
                    &ZUUS_HEAVENLY_JUMP_V.ability_charge_restore_time,
                ),
                (
                    AbilityId::FROST_SHIELD,
                    &LICH_FROST_SHIELD_V.ability_charges,
                    &LICH_FROST_SHIELD_V.ability_charge_restore_time,
                ),
                (
                    AbilityId::DEATH_CHARGE,
                    &LICH_DEATH_CHARGE_V.ability_charges,
                    &LICH_DEATH_CHARGE_V.ability_charge_restore_time,
                ),
                (
                    AbilityId::DEATH_PACT,
                    &CLINKZ_DEATH_PACT_V.ability_charges,
                    &CLINKZ_DEATH_PACT_V.ability_charge_restore_time,
                ),
                (
                    AbilityId::ROCKET_FLARE,
                    &RATTLETRAP_ROCKET_FLARE_V.ability_charges,
                    &RATTLETRAP_ROCKET_FLARE_V.ability_charge_restore_time,
                ),
            ];
            for (ability, charges, restore) in charged {
                self.tick_data_ability_charge(e, ability, charges, restore);
            }
        }
    }

    fn tick_data_ability_charge(&mut self, e: Entity, ab: AbilityId, charges: &Lv, restore: &Lv) {
        let Some(l) = self.carried_level(e, ab).checked_sub(1) else {
            return;
        };
        let lvl = usize::from(l);
        let mc = self.lv_int(e, charges, lvl).max(0) as u8;
        if mc == 0 {
            return;
        }
        let restore = self.lv_ticks(e, restore, lvl);
        let rec = self.cooldown_after_rate(e, restore);
        if self.death_prophet.tick_charge(e, ab, mc, rec)
            && let Some(book) = self.abilities.get_mut(e)
            && let Some(s) = book.slots.iter_mut().find(|s| s.id == ab)
        {
            s.cooldown = 0;
        }
    }

    /// Executes an immediate spell cast while Lich is channeling Scepter Sinister Gaze.
    pub(crate) fn cast_during_scepter_gaze(
        &mut self,
        unit: Entity,
        slot: bota_proto::AbilitySlot,
        target: Target,
        events: &mut Vec<Event>,
    ) -> bool {
        let id = self.ability_in(unit, slot);
        if id == AbilityId::SINISTER_GAZE || !self.is_channelling_scepter_gaze(unit) {
            return false;
        }
        let _ = wire_id(unit);
        let went = self.begin_ability(unit, slot, target);
        events.append(&mut self.events);
        went
    }
}

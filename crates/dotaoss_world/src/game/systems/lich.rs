//! Lich's abilities: Frost Blast, Frost Shield, Sinister Gaze, Ice Spire (Shard),
//! Chain Frost, and Death Charge innate.

use dotaoss_core::{
    ModFlags, ModifierKind, facing_towards, isqrt64, move_towards, per_tick, rules,
};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Fixed, Inflictor, Period, Target, UnitKind, Vec2,
};

use super::cadence::{beats, period_of};
use crate::engine::Entity;
use crate::game::owned_effect_records::ChainFrostLinger;
use crate::game::{
    ActionPhase, ActionState, AreaQuery, CooldownAdjust, Def, Event, Modifier, ModifierExtra,
    Pierce, TrackingPayload, TrackingProjectile, World, wire_id,
};
use dotaoss_core::heroes::lich::SINISTER_GAZE_DRAIN_PERIOD;
use dotaoss_core::heroes::lich::data::{
    LICH_CHAIN_FROST_V, LICH_DEATH_CHARGE_V, LICH_FROST_NOVA_V, LICH_FROST_SHIELD_V,
    LICH_ICE_SPIRE_V, LICH_SINISTER_GAZE_V,
};

/// Dota's server (`wsb_per2`): Frost Shield first pulses the third tick after the cast takes
/// effect, a whole second ahead of its interval, and every second after.
const FROST_SHIELD_FIRST_PULSE_TICKS: u16 = 3;
/// Dota 7.42a Chain Frost bounce interval before launching at the next target (`0.2s` = 6 ticks).
const CHAIN_FROST_BOUNCE_DELAY_TICKS: u32 = 6;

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
                // It goes on an invulnerable building, but on no unit that nothing reaches.
                self.can_target_own_ice_spire(caster, ability, on)
                    || self.kind.get(on).is_some_and(|&k| {
                        dotaoss_core::heroes::lich::FROST_SHIELD
                            .targets
                            .takes(k, true)
                            && (dotaoss_core::kind_def(k).structure
                                || !self.stats.get(on).is_some_and(|stats| stats.invulnerable))
                    })
            }
            AbilityId::DEATH_CHARGE => {
                on != caster
                    && self.kind.get(on).is_some_and(|&k| {
                        dotaoss_core::heroes::lich::DEATH_CHARGE
                            .targets
                            .takes(k, true)
                    })
                    && !self.def.get(on).is_some_and(|Def(d, _)| d.ancient)
            }
            _ => true,
        }
    }

    pub(crate) fn gazed_by_sinister_gaze(&self, unit: Entity) -> bool {
        self.working_modifiers(unit)
            .any(|h| h.kind.effect_id() == EffectId::LICH_SINISTER_GAZE)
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
        self.frost_blast_at(caster, lvl, uc.to, Some(uc.target));
        true
    }

    pub(super) fn frost_blast_at(
        &mut self,
        caster: Entity,
        lvl: usize,
        center: Vec2,
        primary: Option<Entity>,
    ) {
        let dmg = self.lv_int(caster, &LICH_FROST_NOVA_V.damage, lvl);
        let aoe_dmg = self.lv_int(caster, &LICH_FROST_NOVA_V.aoe_damage, lvl);
        let rad = self.lv_int(caster, &LICH_FROST_NOVA_V.radius, lvl);
        let dur = self.lv_ticks(caster, &LICH_FROST_NOVA_V.ability_duration, lvl);
        let slow_mod = ModifierKind::stat_mod(
            EffectId::LICH_FROSTNOVA_SLOW,
            self.laid_stat(EffectId::LICH_FROSTNOVA_SLOW, caster, lvl)
                .delta,
            ModFlags::NONE,
        );
        let mut victims =
            self.enemy_area_targets(caster, center, crate::game::Radius::aoe(rad), true);
        if let Some(primary) = primary {
            self.push_spell_hit(
                Some(caster),
                AbilityId::FROST_BLAST,
                primary,
                dmg,
                DamageKind::Magical,
            );
            if !victims.contains(&primary)
                && self.alive(primary)
                && !self.is_spell_blocked(primary, false)
            {
                victims.push(primary);
            }
        }
        for v in victims {
            self.push_spell_hit(
                Some(caster),
                AbilityId::FROST_BLAST,
                v,
                aoe_dmg,
                DamageKind::Magical,
            );
            self.apply_ability_stat_mod(
                v,
                slow_mod,
                Some(caster),
                AbilityId::FROST_BLAST,
                Some(dur),
            );
        }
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
        let cd = self.consume_ability_charge(caster, AbilityId::FROST_SHIELD)?;
        let pulse_dmg = self.lv_int(caster, &LICH_FROST_SHIELD_V.damage, lvl);
        let interval = self
            .lv_ticks(caster, &LICH_FROST_SHIELD_V.interval, lvl)
            .max(1) as u16;
        let dur = self.lv_ticks(caster, &LICH_FROST_SHIELD_V.duration, lvl);
        let kind = ModifierKind::periodic(
            EffectId::LICH_FROST_SHIELD,
            period_of(interval),
            pulse_dmg,
            DamageKind::Magical,
            false,
            true,
            self.tick,
            dotaoss_core::PeriodicStats::of(
                self.laid_stat(EffectId::LICH_FROST_SHIELD, caster, lvl)
                    .delta,
            ),
            ModFlags::NONE,
        );
        let shield = Modifier::from_delta(
            kind,
            Some(caster),
            Some(Inflictor::Ability(AbilityId::FROST_SHIELD)),
            Some(dur),
        )
        .with_extra(ModifierExtra {
            periodic_first_beat: FROST_SHIELD_FIRST_PULSE_TICKS,
            ..ModifierExtra::default()
        });
        self.put_stat_modifier(on, shield);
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
        if self.is_own_ice_spire(lich, bearer) {
            self.change_pips(
                bearer,
                dotaoss_core::QUARTERS_A_PIP,
                lich,
                Inflictor::Ability(AbilityId::FROST_SHIELD),
            );
        }
        let lvl = usize::from(self.carried_level(lich, AbilityId::FROST_SHIELD).max(1) - 1);
        let rad = self.lv_int(lich, &LICH_FROST_SHIELD_V.radius, lvl);
        let slow_dur = self.lv_ticks(lich, &LICH_FROST_SHIELD_V.slow_duration, lvl);
        let slow_mod = ModifierKind::stat_mod(
            EffectId::LICH_FROST_SHIELD_SLOW,
            self.laid_stat(EffectId::LICH_FROST_SHIELD_SLOW, lich, lvl)
                .delta,
            ModFlags::NONE,
        );
        for v in self.enemy_area_targets(lich, center, crate::game::Radius::aoe(rad), true) {
            self.push_spell_hit(
                Some(lich),
                AbilityId::FROST_SHIELD,
                v,
                pulse_dmg,
                DamageKind::Magical,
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
            self.enemy_area_targets(caster, spot, crate::game::Radius::aoe(aoe), true)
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
        // A gaze sent back holds Lich before his own takes hold of anyone, and he lets go at once.
        if self.gazed_by_sinister_gaze(caster) {
            return Some(CooldownAdjust::None);
        }
        for v in victims {
            if !self.alive(v) || self.is_spell_blocked(v, false) {
                continue;
            }
            let dist = self
                .pos(v)
                .map_or(0, |p| (isqrt64(cpos.distance_squared(p)) >> 16) as i32);
            // Dota 7.42a: Sinister Gaze pulls the victim at `dist * destination% / channel_duration`
            // (truncated to whole units) and sets their movement speed to that pull speed.
            let pull_speed =
                ((i64::from(dist) * i64::from(dest_pct) * i64::from(rules::TICKS_PER_SECOND))
                    / (100 * i64::from(dur)))
                .clamp(0, i64::from(i16::MAX)) as i32;
            self.put_modifier(
                v,
                Modifier::from_delta(
                    ModifierKind::state(EffectId::LICH_SINISTER_GAZE, ModFlags::NONE),
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::SINISTER_GAZE)),
                    Some(dur),
                )
                .with_cached_radius(Some(pull_speed)),
            );
            self.ensure_stats(v);
            if !self.blocks_instant_effect(v, false) {
                self.cancel_action(v);
                self.forget_walk(v);
                self.drain_mana_of_gazed(caster, lvl, v);
            }
        }
        Some(CooldownAdjust::None)
    }

    /// One beat of the mana that `caster` drains from a unit his Sinister Gaze holds.
    fn drain_mana_of_gazed(&mut self, caster: Entity, lvl: usize, gazed: Entity) {
        let drain_pct = self.lv_int(caster, &LICH_SINISTER_GAZE_V.mana_drain, lvl);
        let Some(mana) = self.mana.get(gazed).map(|pool| pool.mana) else {
            return;
        };
        if drain_pct <= 0 || mana <= Fixed::ZERO {
            return;
        }
        // The script gives the drain of a second: percent of the mana left, a point at least.
        let beat = i32::from(SINISTER_GAZE_DRAIN_PERIOD.get());
        let second = i32::from(Period::SECOND.get());
        let share = (mana * Fixed::from_ratio(drain_pct * beat, 100 * second))
            .max(Fixed::from_ratio(beat, second));
        let taken = self.drain_mana(gazed, share);
        self.restore_mana_from_ability(caster, caster, AbilityId::SINISTER_GAZE, taken);
    }

    pub(crate) fn sinister_gaze_holds(&mut self, caster: Entity, _target: Target) -> bool {
        let Some(cpos) = self.alive(caster).then(|| self.pos(caster)).flatten() else {
            return false;
        };
        let lvl = usize::from(self.carried_level(caster, AbilityId::SINISTER_GAZE).max(1) - 1);
        let mut active_any = false;
        let entities: Vec<Entity> = self.entities.iter().collect();
        for v in entities {
            let Some((pull_speed, total, left)) = self.modifiers.get(v).and_then(|m| {
                m.active().find_map(|h| {
                    (h.kind.effect_id() == EffectId::LICH_SINISTER_GAZE && h.source == Some(caster))
                        .then(|| {
                            Some((
                                self.modifiers.cached_radius(h)?,
                                h.ticks_total.get()?,
                                h.ticks_left.get()?,
                            ))
                        })
                        .flatten()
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
            if let Some(vpos) = self.pos(v) {
                let next = if pull_speed > 0 {
                    move_towards(vpos, cpos, per_tick(Fixed::from_int(pull_speed)))
                } else {
                    vpos
                };
                if let Some(tr) = self.transform.get_mut(v) {
                    if vpos != cpos {
                        tr.facing = facing_towards(vpos, cpos);
                    }
                    tr.step_to(next);
                }
            }
            let held_for = total.saturating_sub(left);
            if held_for > 0 && left > 0 && beats(held_for, SINISTER_GAZE_DRAIN_PERIOD) {
                self.drain_mana_of_gazed(caster, lvl, v);
            }
        }
        active_any || self.has_scepter(caster)
    }

    pub(crate) fn sinister_gaze_ends(&mut self, caster: Entity, _target: Target) {
        let entities: Vec<Entity> = self.entities.iter().collect();
        for v in entities {
            self.remove_stat_modifiers_where(v, crate::game::RemovalReason::Replaced, |h| {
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
        let spire = self.spawn_summon_with(
            caster,
            AbilityId::ICE_SPIRE,
            &dotaoss_core::heroes::lich::ICE_SPIRE_UNIT,
            spot,
            dur,
            Some(hits),
            0,
            super::spawn::SummonSpec {
                on_death: Some(AbilityId::FROST_BLAST),
                ..Default::default()
            },
        );
        let kind = ModifierKind::periodic(
            EffectId::LICH_ICE_SPIRE,
            Period::of_ticks::<1>(),
            rad,
            DamageKind::Magical,
            false,
            true,
            self.tick,
            dotaoss_core::PeriodicStats::ZERO,
            ModFlags::NONE,
        );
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
        let debuff = ModifierKind::stat_mod(
            EffectId::LICH_ICE_SPIRE_DEBUFF,
            self.laid_stat(EffectId::LICH_ICE_SPIRE_DEBUFF, lich, 0)
                .delta,
            ModFlags::NONE,
        );
        for v in self.enemy_area_targets(lich, spos, crate::game::Radius::aoe(rad), true) {
            self.apply_ability_mod(
                v,
                debuff,
                Some(lich),
                AbilityId::ICE_SPIRE,
                Some(rules::AURA_LINGER_TICKS),
            );
        }
    }

    /// Innate active — Sacrifice (`lich_death_charge`): kills an allied basic creep as a deny,
    /// turning its current health into mana and its experience bounty into Lich's own XP, apart
    /// from the deny experience its enemies earn.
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
        let cd = self.consume_ability_charge(caster, AbilityId::DEATH_CHARGE)?;
        let cur_hp = self.health.get(on).map_or(0, |h| h.hp.to_int().max(0));
        let mana_pct = self.lv_int(
            caster,
            &LICH_DEATH_CHARGE_V.active_mana_restore_pct_of_health,
            0,
        );
        let mana_gain = cur_hp * mana_pct / 100;
        self.restore_mana_from_ability(
            caster,
            caster,
            AbilityId::DEATH_CHARGE,
            Fixed::from_int(mana_gain),
        );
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
        self.kill_by_hp_removal(caster, on);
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
        let slow_dur = self.lv_ticks(caster, &LICH_CHAIN_FROST_V.slow_duration, lvl);
        let slow_mod = ModifierKind::stat_mod(
            EffectId::LICH_CHAINFROST_SLOW,
            self.laid_stat(EffectId::LICH_CHAINFROST_SLOW, caster, lvl)
                .delta,
            ModFlags::NONE,
        );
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

    pub(crate) fn chain_frost_impact(&mut self, missile: Entity, mut proj: TrackingProjectile) {
        let TrackingPayload::SpellHit {
            damage,
            damage_kind,
            stun_ticks: bounces_left,
            modifier,
            modifier_ticks,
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
        // Dota 7.42a: a spell block keeps the orb off its wearer alone, and it jumps on from there.
        let blocked = blockable
            && self.alive(proj.target)
            && self.check_ability_spell_shield(
                proj.owner,
                proj.target,
                ab,
                lvl_u8,
                source_team,
                reflected,
            );
        if self.is_own_ice_spire(proj.owner, proj.target) {
            self.change_pips(
                proj.target,
                -dotaoss_core::QUARTERS_A_PIP,
                proj.owner,
                Inflictor::Ability(ab),
            );
        } else if !blocked && self.alive(proj.target) && !self.is_spell_blocked(proj.target, false)
        {
            if damage > 0 {
                self.push_spell_hit(Some(proj.owner), ab, proj.target, damage, damage_kind);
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
        proj.last_pos = at;
        let detached = !self.alive(proj.target);
        if bounces_left == 0 || (detached && self.chain_frost_jump(&proj, None).is_none()) {
            return;
        }
        let ticks = self.lv_ticks(proj.owner, &LICH_CHAIN_FROST_V.frostbound_duration, lvl);
        let ready_at = self.tick.saturating_add(CHAIN_FROST_BOUNCE_DELAY_TICKS);
        let until = self
            .tick
            .saturating_add(ticks.max(CHAIN_FROST_BOUNCE_DELAY_TICKS + 1));
        self.register_owned_record(ChainFrostLinger {
            projectile: proj,
            team: source_team,
            ready_at,
            until,
            detached,
        });
    }

    /// Lets the orbs that linger on a unit jump on as it falls. One with nobody to jump to just
    /// then goes with it.
    pub(crate) fn detach_chain_frost_lingers_on(&mut self, entity: Entity) {
        let orbs = self
            .owned_effects
            .records
            .chain_frost_lingers
            .extract(|linger| linger.projectile.target == entity && !linger.detached);
        for mut linger in orbs {
            if self
                .chain_frost_jump(&linger.projectile, Some(entity))
                .is_some()
            {
                linger.detached = true;
                self.register_owned_record(linger);
            }
        }
    }

    pub(super) fn tick_chain_frost_lingers(&mut self) {
        self.advance_owned_records(|world, linger: &mut ChainFrostLinger| {
            if world.tick >= linger.until {
                return false;
            }
            let proj = &mut linger.projectile;
            if !linger.detached
                && world.shows(linger.team, proj.target)
                && let Some(at) = world.pos(proj.target)
            {
                proj.last_pos = at;
            }
            if world.tick < linger.ready_at {
                return true;
            }
            let on = (!linger.detached).then_some(proj.target);
            !world.bounce_chain_frost(*proj, on) && !linger.detached
        });
    }

    /// Whom Chain Frost jumps to from where it was last, other than `exclude`, and where they are.
    fn chain_frost_jump(
        &self,
        proj: &TrackingProjectile,
        exclude: Option<Entity>,
    ) -> Option<(Entity, Vec2)> {
        let TrackingPayload::SpellHit {
            aoe_radius: jump_range,
            source_team,
            ..
        } = proj.payload
        else {
            return None;
        };
        let at = proj.last_pos;
        let reach = self.ability_reach(proj.owner, AbilityId::CHAIN_FROST, jump_range);
        let mut enemies = self.area_targets(
            AreaQuery::enemies(source_team, at, reach, Pierce::NoBkb).seen_by(source_team),
        );
        if let Some(excluded) = exclude {
            enemies.retain(|&e| e != excluded);
        }
        let next = if enemies.is_empty() {
            self.entities
                .iter()
                .filter(|&e| {
                    exclude != Some(e)
                        && self.is_own_ice_spire(proj.owner, e)
                        && self.pos(e).is_some_and(|p| p.within(at, reach))
                })
                .min_by_key(|&e| self.pos(e).map_or(i64::MAX, |p| at.distance_squared(p)))?
        } else {
            enemies[self.spell_choice(proj.owner, 0).below(enemies.len() as u32) as usize]
        };
        Some((next, self.pos(next)?))
    }

    fn bounce_chain_frost(
        &mut self,
        mut proj: TrackingProjectile,
        exclude: Option<Entity>,
    ) -> bool {
        let Some((next, next_pos)) = self.chain_frost_jump(&proj, exclude) else {
            return false;
        };
        let TrackingPayload::SpellHit {
            ref mut damage,
            stun_ticks: ref mut bounces_left,
            ref mut blockable,
            source_team,
            ..
        } = proj.payload
        else {
            return false;
        };
        let at = proj.last_pos;
        let lvl = usize::from(
            self.carried_level(proj.owner, AbilityId::CHAIN_FROST)
                .saturating_sub(1),
        );
        let bonus_dmg = self.lv_int(proj.owner, &LICH_CHAIN_FROST_V.bonus_jump_damage, lvl);
        proj.speed = self
            .lv_int(proj.owner, &LICH_CHAIN_FROST_V.projectile_speed, lvl)
            .max(100);
        proj.target = next;
        proj.last_pos = next_pos;
        *damage = damage.saturating_add(bonus_dmg);
        *bounces_left -= 1;
        *blockable = false;
        self.spawn_tracking_projectile(at, source_team, proj);
        true
    }

    /// The L20 talent's Chain Frost on Lich's death.
    #[inline(never)]
    pub(crate) fn on_death_lich(&mut self, fallen: Entity, killer: Option<Entity>) {
        self.cast_chain_frost_on_death(fallen, killer);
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
                            self.enemy_area_targets(
                                fallen,
                                pos,
                                crate::game::Radius::aoe(range),
                                true,
                            )
                            .into_iter()
                            .min_by_key(|&e| {
                                let hero = self.kind.get(e) == Some(&UnitKind::Hero);
                                let d2 = self.pos(e).map_or(i64::MAX, |p| pos.distance_squared(p));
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

    /// Executes an immediate spell cast while Lich is channeling Scepter Sinister Gaze.
    pub(crate) fn cast_during_scepter_gaze(
        &mut self,
        unit: Entity,
        slot: crate::game::BookSlot,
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

/// Movement speed forced on a unit hypnotized by Lich's Sinister Gaze (`dist * destination% /
/// channel_duration`, truncated to whole units; Dota 7.42a build 6997).
pub(super) fn sinister_gaze_move_speed<'a>(
    working: impl Iterator<Item = &'a Modifier>,
    modifiers: &crate::game::ModifierTable,
) -> Option<i32> {
    working
        .filter(|held| held.kind.effect_id() == EffectId::LICH_SINISTER_GAZE)
        .filter_map(|held| modifiers.cached_radius(held))
        .min()
}

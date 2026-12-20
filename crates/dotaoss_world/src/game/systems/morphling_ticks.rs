//! What Morphling's casts leave running: Waveform dashes, Adaptive Strikes landing, Attribute
//! Shift moving points, and Morph forms running out.

use dotaoss_core::heroes::morphling::data as d;
use dotaoss_core::{ModFlags, ModifierKind, rules};
use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, Inflictor};

use crate::engine::Entity;
use crate::game::carriers::Carrier;
use crate::game::{MAX_WAVEFORM_HITS, World};

impl World {
    #[inline(never)]
    pub(crate) fn tick_morphling(&mut self) {
        self.tick_waveforms();
        self.tick_adaptive_strikes();
        self.tick_attribute_shifts();
        self.tick_morph_forms();
        self.tick_morph_echoes();
    }

    fn tick_waveforms(&mut self) {
        let mut waves = std::mem::take(&mut self.morphling.waveforms);
        waves.retain_mut(|wave| {
            let Some(at) = self.pos(wave.owner) else {
                return false;
            };
            let (next, arrived) = if wave.steps_left == 0 {
                (at, true)
            } else {
                let next = dotaoss_core::move_towards(at, wave.to, wave.step);
                wave.steps_left -= 1;
                if let Some(transform) = self.transform.get_mut(wave.owner) {
                    transform.step_to(dotaoss_core::clamp_to_map(next));
                }
                (next, wave.steps_left == 0 || next == wave.to)
            };
            let mut reached = self.enemy_area_targets(
                wave.owner,
                next,
                crate::game::Radius::aoe(wave.radius),
                false,
            );
            reached.retain(|unit| !wave.hit.contains(unit));
            reached.truncate(MAX_WAVEFORM_HITS.saturating_sub(wave.hit.len()));
            let amp = self.outgoing_spell_amp_bp(Some(wave.owner), DamageKind::Magical);
            for &victim in reached.iter() {
                wave.hit.push(victim);
                if wave.attacks {
                    let attack = super::strike::InstantAttackSpec {
                        proc_modifiers: false,
                        ..super::strike::InstantAttackSpec::with_procs(wave.owner, victim)
                    };
                    self.perform_instant_attack(attack);
                }
                self.push_spell_hit(
                    Some(wave.owner),
                    Ab::WAVEFORM,
                    victim,
                    wave.damage,
                    DamageKind::Magical,
                    amp,
                );
            }
            if arrived {
                // The wave flows over trees and cliffs; Morphling must step out onto ground.
                self.land_forced_move(wave.owner, dotaoss_core::clamp_to_map(next));
                self.remove_modifiers_where(wave.owner, crate::game::RemovalReason::Expired, |m| {
                    m.kind.effect_id() == Ef::WAVEFORM
                });
                self.ensure_stats(wave.owner);
            }
            !arrived && self.alive(wave.owner)
        });
        waves.append(&mut self.morphling.waveforms);
        self.morphling.waveforms = waves;
    }

    fn tick_adaptive_strikes(&mut self) {
        let mut strikes = std::mem::take(&mut self.morphling.strikes);
        strikes.retain_mut(|strike| {
            let in_flight = self.tracking.iter().any(|(_, proj)| {
                proj.owner == strike.owner
                    && proj.target == strike.target
                    && matches!(
                        proj.payload,
                        crate::game::TrackingPayload::SpellHit {
                            ability: Ab::ADAPTIVE_STRIKE,
                            ..
                        }
                    )
            });
            if in_flight {
                strike.land_in = strike.land_in.saturating_sub(1);
                return true;
            }
            if !self.alive(strike.target) {
                return false;
            }
            let (owner, target) = (strike.owner, strike.target);
            let landed = self.modifiers.get(target).is_some_and(|mods| {
                mods.active().any(|m| {
                    m.kind == ModifierKind::Stunned
                        && m.source == Some(owner)
                        && m.inflictor == Some(Inflictor::Ability(Ab::ADAPTIVE_STRIKE))
                        && m.ticks_left
                            .zip(m.ticks_total)
                            .is_some_and(|(left, total)| left + 1 >= total)
                })
            });
            if landed && !self.blocks_instant_effect(target, false) && strike.knockback > 0 {
                let from = self.pos(owner).unwrap_or_default();
                self.push_unit_away(
                    owner,
                    target,
                    Ab::ADAPTIVE_STRIKE,
                    from,
                    strike.knockback,
                    strike.knockback_ticks.max(1),
                );
                self.ensure_stats(target);
            }
            false
        });
        strikes.append(&mut self.morphling.strikes);
        self.morphling.strikes = strikes;
    }

    /// A shift moves one point an interval while its toggle is on and Morphling pays its mana,
    /// never taking an attribute below one. Health keeps its share of the pool.
    fn tick_attribute_shifts(&mut self) {
        for (effect, toward_agility) in [
            (Ef::ATTRIBUTE_SHIFT_AGI, true),
            (Ef::ATTRIBUTE_SHIFT_STR, false),
        ] {
            let shifters = self.snapshot_carrier(Carrier::Effect(effect), false);
            for &unit in shifters.iter() {
                self.step_attribute_shift(unit, toward_agility);
            }
            self.recycle_entity_snapshot(shifters);
        }
    }

    fn step_attribute_shift(&mut self, unit: Entity, toward_agility: bool) {
        let Some(at) = self
            .morphling
            .shifted
            .iter()
            .position(|held| held.owner == unit)
        else {
            return;
        };
        let (ability, rate, mana_cost, points) = if toward_agility {
            let shift = &d::MORPHLING_MORPH_AGI_V;
            let ability = Ab::ATTRIBUTE_SHIFT_AGI;
            (
                ability,
                &shift.morph_rate,
                &shift.mana_cost,
                &shift.points_per_tick,
            )
        } else {
            let shift = &d::MORPHLING_MORPH_STR_V;
            let ability = Ab::ATTRIBUTE_SHIFT_STR;
            (
                ability,
                &shift.morph_rate,
                &shift.mana_cost,
                &shift.points_per_tick,
            )
        };
        let level = usize::from(self.carried_level(unit, ability).max(1) - 1);
        let rate = self.lv_int(unit, rate, level).max(1);
        let entry = &mut self.morphling.shifted[at];
        entry.progress += u32::try_from(rate).unwrap_or(1);
        if entry.progress < rules::TICKS_PER_SECOND {
            return;
        }
        entry.progress -= rules::TICKS_PER_SECOND;
        // `mana_cost` is a second's worth, so each of `morph_rate` points pays its share.
        let cost = Fixed::from_int(self.lv_int(unit, mana_cost, level)) / Fixed::from_int(rate);
        let giving =
            self.shiftable_attribute(unit, toward_agility, self.morphling.shifted[at].agility);
        let mana = self.mana.get(unit).map_or(Fixed::ZERO, |m| m.mana);
        if mana < cost {
            self.cast_attribute_shift(unit, level, toward_agility);
            return;
        }
        let points = Fixed::from_int(self.lv_int(unit, points, level)).min(giving - Fixed::ONE);
        if points <= Fixed::ZERO {
            return;
        }
        self.spend_mana(unit, cost);
        let hp_before = self.health.get(unit).map_or(Fixed::ZERO, |h| h.hp);
        let restoration_bp = self
            .stats
            .get(unit)
            .map_or(rules::NOMINAL_BP, |s| s.restoration_bp);
        let step = if toward_agility { points } else { -points };
        self.morphling.shifted[at].agility += step;
        self.lay_shifted_points(unit, self.morphling.shifted[at].agility);
        // Attribute Shift toward Strength respects negative Health Restoration (e.g. Skadi).
        if !toward_agility
            && restoration_bp < rules::NOMINAL_BP
            && let Some(health) = self.health.get_mut(unit)
        {
            let gain = health.hp - hp_before;
            if gain > Fixed::ZERO {
                let scaled = Fixed {
                    raw: (i64::from(gain.raw) * i64::from(restoration_bp.max(0))
                        / i64::from(rules::NOMINAL_BP)) as i32,
                };
                health.hp = (hp_before + scaled).max(Fixed::ONE);
            }
        }
    }

    fn shiftable_attribute(&self, unit: Entity, toward_agility: bool, shifted: Fixed) -> Fixed {
        let Some(def) = self.def.get(unit).map(|def| def.0) else {
            return Fixed::ZERO;
        };
        let level = self
            .level
            .get(unit)
            .map_or(0, |level| i32::from(level.0.saturating_sub(1)));
        let learned = self
            .abilities
            .get(unit)
            .map_or(0, |book| i32::from(book.attribute_bonus));
        let attributes = def.attributes
            + def.per_level.attributes.scaled(Fixed::from_int(level))
            + dotaoss_proto::Attributes::all(learned * rules::ATTRIBUTE_BONUS_POINTS);
        if toward_agility {
            attributes.strength - shifted
        } else {
            attributes.agility + shifted
        }
    }

    /// Re-lays the shifted points as one modifier; `follow_pools` applies flat 1:1 HP per STR.
    pub(crate) fn lay_shifted_points(&mut self, unit: Entity, agility: Fixed) {
        self.remove_modifiers_where(unit, crate::game::RemovalReason::Replaced, |m| {
            m.kind.effect_id() == Ef::ATTRIBUTE_SHIFT
        });
        let shifted = ModifierKind::state(Ef::ATTRIBUTE_SHIFT, ModFlags::NONE);
        self.put_modifier(
            unit,
            crate::game::Modifier::from_delta(
                shifted,
                Some(unit),
                Some(Inflictor::Ability(Ab::ATTRIBUTE_SHIFT_AGI)),
                None,
            )
            .with_extra(crate::game::ModifierExtra {
                runtime: Some(crate::game::ModifierRuntime::AttributeShift(agility)),
                ..Default::default()
            }),
        );
        self.ensure_stats(unit);
    }

    fn tick_morph_forms(&mut self) {
        let now = self.tick;
        let entities = &self.entities;
        self.morphling
            .charge_history
            .retain(|held| held.charges.fully_ready_at() > now && entities.contains(held.owner));
        let mut ended = self.entity_scratch.take();
        ended.extend(self.morphling.forms.iter().filter_map(|form| {
            (form.expires_at <= now || !self.alive(form.owner)).then_some(form.owner)
        }));
        for &unit in ended.iter() {
            self.revert_morph(unit);
        }
        self.recycle_entity_snapshot(ended);
    }

    /// Drops a Morphling's runtime state when it leaves the match or is reset.
    pub(crate) fn teardown_morphling(&mut self, entity: Entity) {
        self.revert_morph(entity);
        let state = &mut self.morphling;
        state.waveforms.retain(|wave| wave.owner != entity);
        state
            .strikes
            .retain(|s| s.owner != entity && s.target != entity);
        state.shifted.retain(|held| held.owner != entity);
        state.charge_history.retain(|held| held.owner != entity);
    }
}

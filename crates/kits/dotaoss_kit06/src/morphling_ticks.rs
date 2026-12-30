use crate::kits::MorphlingKit2;
use dotaoss_core::heroes::morphling::data as d;
use dotaoss_core::{ModFlags, ModifierKind, rules};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, Inflictor};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::carriers::Carrier;
use dotaoss_sim::game::{MAX_WAVEFORM_HITS, World, retain_growing_state};

#[dotaoss_derive::kit(MorphlingTicksKit)]
impl World {
    #[inline(never)]
    pub fn tick_morphling(&mut self) {
        self.tick_waveforms();
        self.tick_adaptive_strikes();
        self.tick_attribute_shifts();
        self.tick_morph_forms();
        self.tick_morph_echoes();
    }

    fn tick_waveforms(&mut self) {
        retain_growing_state!(self.morphling.waveforms, |wave| {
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
                dotaoss_sim::game::Radius::aoe(wave.radius),
                false,
            );
            reached.retain(|unit| !wave.hit.contains(unit));
            reached.truncate(MAX_WAVEFORM_HITS.saturating_sub(wave.hit.len()));
            for &victim in reached.iter() {
                wave.hit.push(victim);
                if wave.attacks {
                    let attack = dotaoss_sim::game::systems::strike::InstantAttackSpec {
                        proc_modifiers: false,
                        ..dotaoss_sim::game::systems::strike::InstantAttackSpec::with_procs(
                            wave.owner,
                            victim,
                            dotaoss_core::Credit::Attack,
                        )
                    };
                    self.perform_instant_attack(attack);
                }
                self.magic_hit(wave.owner, Ab::WAVEFORM, victim, wave.damage);
            }
            if arrived {
                // The wave flows over trees and cliffs; Morphling must step out onto ground.
                self.remove_effect(
                    wave.owner,
                    dotaoss_sim::game::RemovalReason::Expired,
                    Ef::WAVEFORM,
                );
                self.land_forced_move(wave.owner, dotaoss_core::clamp_to_map(next));
            }
            !arrived && self.alive(wave.owner)
        });
    }

    fn tick_adaptive_strikes(&mut self) {
        retain_growing_state!(self.morphling.strikes, |strike| {
            let in_flight = self.tracking.iter().any(|(_, proj)| {
                proj.owner == strike.owner
                    && proj.target == strike.target
                    && matches!(
                        proj.payload,
                        dotaoss_sim::game::TrackingPayload::SpellHit {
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
            if landed
                && !self.blocks_instant_effect(target, false)
                && strike.knockback > 0
                && !self.stats.get(target).is_some_and(|s| s.forced_move_immune)
                && let Some(vpos) = self.pos(target)
            {
                let from = self.pos(owner).unwrap_or_default();
                self.interrupt_marci_motion(target);
                let facing = if vpos == from {
                    self.facing_of(owner)
                } else {
                    dotaoss_core::facing_towards(from, vpos)
                };
                let aim = dotaoss_core::clamp_to_map(dotaoss_core::point_ahead(
                    vpos,
                    facing,
                    rules::units(strike.knockback),
                ));
                // Adaptive Strike pushes at a constant 1200 units/s (40 units/tick) regardless of
                // knockback distance; `knockback_duration` is only the modifier window.
                let mut push = self.push_from(
                    owner,
                    Inflictor::Ability(Ab::ADAPTIVE_STRIKE),
                    [vpos, aim],
                    rules::units(dotaoss_core::engine_constants::ADAPTIVE_STRIKE_KNOCKBACK_SPEED),
                );
                push.kind = dotaoss_sim::game::PushKind::Displace;
                self.start_forced_motion(target, push);
                self.ensure_stats(target);
            }
            false
        });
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
        let level = dotaoss_core::Rank::learned(self.carried_level(unit, ability))
            .map_or(0, dotaoss_core::Rank::index);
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
            return;
        }
        let points = Fixed::from_int(self.lv_int(unit, points, level)).min(giving - Fixed::ONE);
        if points <= Fixed::ZERO {
            return;
        }
        self.spend_mana(unit, cost);
        let hp_before = self.health.get(unit).map_or(Fixed::ZERO, |h| h.hp);
        let max_before = self.stats.get(unit).map_or(Fixed::ZERO, |s| s.max_hp);
        let restoration_bp = self
            .stats
            .get(unit)
            .map_or(rules::NOMINAL_BP, |s| s.restoration.kept_bp);
        let step = if toward_agility { points } else { -points };
        self.morphling.shifted[at].agility += step;
        self.lay_shifted_points(unit, self.morphling.shifted[at].agility);
        // Attribute Shift toward Strength keeps the proportional health share uncut; only the
        // extra healing beyond the proportional increase is cut by restoration reductions (Skadi).
        if !toward_agility
            && restoration_bp < rules::NOMINAL_BP
            && let Some(max_after) = self.stats.get(unit).map(|s| s.max_hp)
            && let Some(health) = self.health.get_mut(unit)
        {
            let gain = health.hp - hp_before;
            if gain > Fixed::ZERO {
                let max_gain = (max_after - max_before).max(Fixed::ZERO);
                let share = if max_before > Fixed::ZERO {
                    let k = i64::from(max_gain.raw) * i64::from(hp_before.raw)
                        / (i64::from(max_before.raw) * i64::from(Fixed::ONE.raw));
                    Fixed::from_int(k as i32).min(gain)
                } else {
                    Fixed::ZERO
                };
                let heal = (gain - share).max(Fixed::ZERO);
                let cut_heal = Fixed {
                    raw: (i64::from(heal.raw) * i64::from(restoration_bp.max(0))
                        / i64::from(rules::NOMINAL_BP)) as i32,
                };
                health.hp = (hp_before + share + cut_heal).max(Fixed::ONE);
            }
        }
    }

    fn shiftable_attribute(&self, unit: Entity, toward_agility: bool, shifted: Fixed) -> Fixed {
        let Some(def) = self.def.get(unit).map(|def| def.0) else {
            return Fixed::ZERO;
        };
        let level = self.level.get(unit).map_or(1, |level| level.0);
        let learned = self
            .abilities
            .get(unit)
            .map_or(0, |book| i32::from(book.attribute_bonus));
        let attributes = dotaoss_core::attributes_at_level(def, level)
            + dotaoss_proto::Attributes::all(learned * rules::ATTRIBUTE_BONUS_POINTS);
        if toward_agility {
            attributes.strength - shifted
        } else {
            attributes.agility + shifted
        }
    }

    /// Re-lays the shifted points as one modifier; `follow_pools` applies flat 1:1 HP per STR.
    pub fn lay_shifted_points(&mut self, unit: Entity, agility: Fixed) {
        self.remove_effect(
            unit,
            dotaoss_sim::game::RemovalReason::Replaced,
            Ef::ATTRIBUTE_SHIFT,
        );
        let shifted = ModifierKind::state(Ef::ATTRIBUTE_SHIFT, ModFlags::NONE);
        self.put_modifier(
            unit,
            dotaoss_sim::game::Modifier::from_delta(
                shifted,
                Some(unit),
                Some(Inflictor::Ability(Ab::ATTRIBUTE_SHIFT_AGI)),
                None,
            )
            .with_extra(dotaoss_sim::game::ModifierExtra {
                runtime: Some(dotaoss_sim::game::ModifierRuntime::AttributeShift(agility)),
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
    pub fn teardown_morphling(&mut self, entity: Entity) {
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

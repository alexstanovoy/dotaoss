//! Dazzle's abilities: Poison Touch, Shallow Grave, Shadow Wave, Through the Realm
//! (Aghanim's Shard), Weave (`dazzle_innate_weave` innate), and Nothl Projection /
//! End Projection.

use dotaoss_core::heroes::dazzle::data::{DAZZLE_POISON_TOUCH, DAZZLE_SHALLOW_GRAVE};
use dotaoss_core::heroes::dazzle::stats::WeaveForm;
use dotaoss_core::{
    Dispel as CoreDispel, Laying, ModFlags, ModifierKind, StatDelta, clamp_to_map, isqrt64,
    item_def, kind_def, move_towards, per_tick, percent_to_bp, point_along, rules,
};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Fixed, Inflictor, ItemId, Period, RejectReason,
    RelocationCause, Target, UnitKind, Vec2,
};

use crate::engine::{Specimen, StateHash};
use crate::game::carriers::Carrier;
use crate::game::{CooldownAdjust, Entity, Hit, InstantAttackSpec, Modifier, RemovalReason, World};
use dotaoss_core::heroes::dazzle::data::{
    DAZZLE_INNATE_WEAVE_V, DAZZLE_NOTHL_PROJECTION_V, DAZZLE_POISON_TOUCH_V, DAZZLE_SHADOW_WAVE_V,
    DAZZLE_SHALLOW_GRAVE_V,
};

const POISON_TOUCH_HEX_MOVESPEED: i32 = 140;
/// Bounded DoS cap on concurrent Nothl Projections across a match.
pub const MAX_NOTHL_PROJECTIONS: usize = 16;

/// A Dazzle in Nothl Projection. His hero is the `body` that stays behind, stunned and open to
/// harm; the `soul` is a second body of his under the player's command.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct NothlProjectionLink {
    pub soul: Entity,
    pub body: Entity,
    /// `0` = active projection, `> 0` = soul returning to body (`ticks_left`),
    /// `< 0` = body pulling toward soul at `-phase_code` speed per tick (Fixed raw).
    pub phase_code: i32,
    /// Remaining outbound launch destination while traveling at `initial_travel_speed`.
    pub launch_dest: Option<Vec2>,
    /// What the soul has added to the charges of an item, or taken off them, that its body has not:
    /// the uses it made of its copy and what it gathered by itself.
    pub charges: Vec<(ItemId, i16)>,
}

/// Match-scoped Dazzle runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xa4)]
pub struct DazzleState {
    pub projections: Vec<NothlProjectionLink>,
}

impl DazzleState {
    pub fn is_idle(&self) -> bool {
        let Self { projections } = self;
        projections.is_empty()
    }
}

#[inline]
fn dist_units(a: Vec2, b: Vec2) -> i32 {
    (isqrt64(a.distance_squared(b)) >> Fixed::FRAC_BITS) as i32
}

impl World {
    pub(crate) fn is_in_nothl_projection(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == EffectId::NOTHL_PROJECTION_SOUL)
        })
    }

    /// The Dazzle whose spells `unit` casts: a soul's are its hero's, who outlives it.
    fn dazzle_behind(&self, unit: Entity) -> Entity {
        self.dazzle
            .projections
            .iter()
            .find(|link| link.soul == unit)
            .map_or(unit, |link| link.body)
    }

    /// Why `unit` does not cast `ability` as a soul. Dota 7.42a (build 7029): the Spell Steal of a
    /// Rubick's soul never goes off, so the spell that calls it home cannot be stolen over.
    pub(super) fn nothl_soul_refusal(
        &self,
        unit: Entity,
        ability: AbilityId,
    ) -> Option<RejectReason> {
        (ability == AbilityId::SPELL_STEAL && self.is_in_nothl_projection(unit))
            .then_some(RejectReason::NotCastable)
    }

    /// The other of the two bodies of a hero out in Nothl Projection: a soul's body, a body's soul.
    pub(super) fn nothl_counterpart(&self, unit: Entity) -> Option<Entity> {
        self.dazzle.projections.iter().find_map(|link| {
            if link.soul == unit {
                Some(link.body)
            } else {
                (link.body == unit).then_some(link.soul)
            }
        })
    }

    /// Whether `unit` is out in Nothl Projection, as the soul or as the body left behind.
    fn is_projecting(&self, unit: Entity) -> bool {
        self.nothl_counterpart(unit).is_some()
    }

    fn heal_dazzle_target(&mut self, caster: Entity, target: Entity, amount: i32) {
        // A soul has no health of its own to mend.
        if amount <= 0 || self.is_in_nothl_projection(target) {
            return;
        }
        super::restoration::heal_from(
            Some(caster),
            target,
            Fixed::from_int(amount),
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
    }

    /// Innate Weave (`dazzle_innate_weave`): applies stacking armor increase to affected allies
    /// and stacking armor reduction to affected enemies whenever Dazzle's abilities affect them.
    pub(crate) fn apply_dazzle_weave(&mut self, caster: Entity, target: Entity) {
        let caster = self.dazzle_behind(caster);
        if !self.alive(caster)
            || !self.alive(target)
            || !self.passive_active(caster, AbilityId::INNATE_WEAVE)
            || self.wears_illusion(caster)
            || !self.has_ability_or_innate(caster, AbilityId::INNATE_WEAVE)
        {
            return;
        }
        let data = &DAZZLE_INNATE_WEAVE_V;
        let dur_ticks = self.lv_ticks(caster, &data.duration, 0);
        let ally = self.team.get(caster) == self.team.get(target);
        let armor = {
            let values = self.caster_values(caster);
            let laying = Laying::new(0, &values).with_form(if ally {
                WeaveForm::Ally
            } else {
                WeaveForm::Enemy
            });
            Self::effect_stat(EffectId::INNATE_WEAVE_ARMOR, &laying).delta
        };
        self.add_modifier_stacks(
            target,
            Some(caster),
            Some(Inflictor::Ability(AbilityId::INNATE_WEAVE)),
            EffectId::INNATE_WEAVE_ARMOR,
            CoreDispel::Unstated,
            1,
            255,
            armor,
            Some(dur_ticks),
        );
    }

    /// Q — Poison Touch: releases a cone of poison homing projectiles that deal Physical damage
    /// over time and slow hit enemies; Dazzle's attacks refresh the duration and increase the slow.
    pub(crate) fn cast_poison_touch(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let ab = AbilityId::POISON_TOUCH;
        let range = dotaoss_core::ability_rank_value(DAZZLE_POISON_TOUCH.cast_range, level);
        let Some((primary, false)) =
            self.resolve_ability_unit_target(caster, ab, target, Some(range), false)
        else {
            return false;
        };
        self.foes(caster, primary) && self.release_poison_touch(caster, level, primary, false)
    }

    /// What is left of a Poison Touch its target blocked: the poison for the rest of the cone.
    pub(crate) fn poison_touch_past_block(&mut self, caster: Entity, level: usize, target: Target) {
        if let Some(primary) = self.unit_aimed_at(target) {
            self.release_poison_touch(caster, level, primary, true);
        }
    }

    fn release_poison_touch(
        &mut self,
        caster: Entity,
        level: usize,
        primary: Entity,
        blocked: bool,
    ) -> bool {
        let ab = AbilityId::POISON_TOUCH;
        let (Some(from), Some(to)) = (self.pos(caster), self.pos(primary)) else {
            return false;
        };

        let values = &DAZZLE_POISON_TOUCH_V;
        let start_radius = self.lv_int(caster, &values.start_radius, level);
        let end_radius = self.lv_int(caster, &values.end_radius, level);
        let end_distance = self.lv_int(caster, &values.end_distance, level);
        let max_targets = self.lv_int(caster, &values.targets, level).max(1) as usize;
        let dps = self.lv_int(caster, &values.damage, level);
        let slow = self.laid_stat(EffectId::POISON_TOUCH, caster, level).delta;
        let speed = self.lv_int(caster, &values.projectile_speed, level).max(1);
        let dur = self.lv_ticks(caster, &values.duration, level);
        let undispellable = self.lv_int(caster, &values.undispellable, level) > 0;
        let mut targets = vec![primary];
        let mut cone_enemies = self.enemies_in_cone(
            caster,
            from,
            to - from,
            end_distance,
            start_radius,
            end_radius,
            false,
        );
        cone_enemies.sort_by_key(|&e| self.pos(e).map_or(i64::MAX, |p| p.distance_squared(from)));
        for e in cone_enemies {
            if targets.len() >= max_targets {
                break;
            }
            if !targets.contains(&e) {
                targets.push(e);
            }
        }

        let mod_kind = ModifierKind::periodic(
            EffectId::POISON_TOUCH,
            Period::SECOND,
            dps,
            DamageKind::Physical,
            false,
            true,
            self.tick,
            dotaoss_core::PeriodicStats::of(slow),
            ModFlags::UNDISPELLABLE.when(undispellable),
        );

        // The poison deals its damage on its beats alone, the first as it takes hold; the
        // projectile strikes with nothing of its own.
        let thrower = self.dazzle_behind(caster);
        for victim in targets.into_iter().skip(usize::from(blocked)) {
            let missile = self.spawn_spell_projectile(
                caster,
                victim,
                ab,
                speed,
                true,
                0,
                DamageKind::Physical,
                0,
                Some(mod_kind),
                dur,
                0,
                false,
                false,
            );
            if let Some(thrown) = self.tracking.get_mut(missile) {
                thrown.owner = thrower;
            }
        }
        true
    }

    /// Called when a Poison Touch projectile impacts `victim`: applies Innate Weave and, if
    /// Dazzle is in Nothl Projection, hexes `victim` via `apply_hex`.
    pub(crate) fn on_dazzle_poison_touch_impact(&mut self, caster: Entity, victim: Entity) {
        if !self.alive(caster) || !self.alive(victim) {
            return;
        }
        // The poison's first beat lands through the armor Weave has yet to cut.
        if let Some(beat) = self.hits.iter().rposition(|hit| {
            hit.target == victim
                && hit.source == Some(caster)
                && hit.inflictor == Some(Inflictor::Ability(AbilityId::POISON_TOUCH))
        }) && let Some(hit) = self.hits.remove(beat)
        {
            self.resolve_single_hit_now(hit);
        }
        self.apply_dazzle_weave(caster, victim);
        if self.is_projecting(caster) {
            let np_lvl = self
                .carried_level(caster, AbilityId::NOTHL_PROJECTION)
                .max(1);
            let np_idx = usize::from(np_lvl - 1).min(2);
            let hex_ticks =
                self.lv_ticks(caster, &DAZZLE_NOTHL_PROJECTION_V.poison_touch_hex, np_idx);
            if hex_ticks > 0 {
                self.apply_hex(
                    caster,
                    victim,
                    Inflictor::Ability(AbilityId::POISON_TOUCH),
                    EffectId::POISON_TOUCH_HEX,
                    POISON_TOUCH_HEX_MOVESPEED,
                    hex_ticks,
                );
            }
        }
    }

    /// Whenever Dazzle attacks a unit affected by Poison Touch, refreshes the debuff duration
    /// and increases the movement slow by `bonus_slow` (preserving fractional milli-percent slow).
    pub(crate) fn on_attack_landed_poison_touch(&mut self, atk: Entity, def: Entity) {
        if !self.alive(atk) || !self.alive(def) || self.wears_illusion(atk) {
            return;
        }
        let atk = self.dazzle_behind(atk);
        let has_pt = self.modifiers.get(def).is_some_and(|m| {
            m.active()
                .any(|h| h.source == Some(atk) && h.kind.effect_id() == EffectId::POISON_TOUCH)
        });
        if !has_pt {
            return;
        }
        let lvl = self.carried_level(atk, AbilityId::POISON_TOUCH);
        let idx = usize::from(lvl.max(1) - 1);
        let base_slow_milli = self.lv(atk, &DAZZLE_POISON_TOUCH_V.slow, idx).0;
        let bonus_slow_milli = self.lv(atk, &DAZZLE_POISON_TOUCH_V.bonus_slow, idx).0;
        let mut refreshed = false;
        self.modifiers.edit_matching_with_delta(
            def,
            |h| {
                h.ticks_left != Some(0)
                    && h.source == Some(atk)
                    && matches!(
                        h.kind,
                        ModifierKind::Periodic {
                            effect: EffectId::POISON_TOUCH,
                            ..
                        }
                    )
            },
            |h, extra, delta| {
                h.ticks_left = h.ticks_total;
                let acc_milli = extra
                    .cached_radius
                    .unwrap_or(0)
                    .saturating_add(bonus_slow_milli);
                extra.cached_radius = Some(acc_milli);
                delta.move_speed_bp =
                    (base_slow_milli.saturating_add(acc_milli) / 10).max(percent_to_bp(-100));
                refreshed = true;
            },
        );
        if refreshed {
            self.ensure_stats(def);
        }
    }

    /// W — Shallow Grave: blesses an allied hero so its HP cannot drop below 1 from any damage
    /// (except Culling Blade execute) and amplifies incoming healing by `heal_amplify` per 10%
    /// missing HP. When cast during Nothl Projection, heals on expiration.
    pub(crate) fn cast_shallow_grave(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id) else {
            return false;
        };
        if !self.alive(caster)
            || !self.alive(on)
            || self.team.get(on) != self.team.get(caster)
            || self.kind.get(on) != Some(&UnitKind::Hero)
            || !self.can_see_of(caster, on)
        {
            return false;
        }
        let range = DAZZLE_SHALLOW_GRAVE
            .cast_range
            .first()
            .copied()
            .unwrap_or(900);
        if caster != on
            && !self.within_reach(
                caster,
                on,
                rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
            )
        {
            return false;
        }
        if on != caster && self.blocks_ally_targeting(on) {
            return false;
        }

        let dur = self.lv_ticks(caster, &DAZZLE_SHALLOW_GRAVE_V.duration, level);
        let amp = self.shallow_grave_amp(caster, level, on);
        let projected_at_cast = i32::from(self.is_in_nothl_projection(caster));

        let grave = Modifier::from_delta(
            ModifierKind::stat_mod(EffectId::SHALLOW_GRAVE, amp, ModFlags::NONE),
            Some(self.dazzle_behind(caster)),
            Some(Inflictor::Ability(AbilityId::SHALLOW_GRAVE)),
            Some(dur),
        );
        let grave = grave.with_cached_radius(Some(projected_at_cast));
        self.put_modifier(on, grave);
        self.apply_dazzle_weave(caster, on);
        self.ensure_stats(on);
        true
    }

    /// Evaluates Shallow Grave's Nothl Projection end-heal at the moment Shallow Grave expires.
    pub(crate) fn on_shallow_grave_expired(&mut self, unit: Entity, removed: &Modifier) {
        if !self.alive(unit) {
            return;
        }
        let Some(caster) = removed.source.filter(|&c| self.entities.contains(c)) else {
            return;
        };
        let empower =
            self.modifiers.cached_radius(removed).unwrap_or(0) > 0 || self.is_projecting(caster);
        if !empower {
            return;
        }
        let np_lvl = self.carried_level(caster, AbilityId::NOTHL_PROJECTION);
        if np_lvl == 0 {
            return;
        }
        let np_idx = usize::from(np_lvl - 1).min(2);
        let end_heal = self.lv_int(
            caster,
            &DAZZLE_NOTHL_PROJECTION_V.shallow_grave_heal,
            np_idx,
        );
        if end_heal > 0 {
            self.heal_dazzle_target(caster, unit, end_heal);
        }
    }

    /// Shallow Grave's heal amplification on `unit` as it stands now.
    fn shallow_grave_amp(&self, caster: Entity, rank: usize, unit: Entity) -> StatDelta {
        let missing_tens = self.missing_hp_tens(unit).clamp(0, i32::from(u16::MAX)) as u16;
        let values = self.caster_values(caster);
        let laying = Laying::new(rank, &values).with_stacks(missing_tens);
        Self::effect_stat(EffectId::SHALLOW_GRAVE, &laying).delta
    }

    fn missing_hp_tens(&self, unit: Entity) -> i32 {
        let (Some(hp), Some(max_hp)) = (
            self.health.get(unit).map(|h| h.hp.to_int()),
            self.stats.get(unit).map(|s| s.max_hp.to_int()),
        ) else {
            return 0;
        };
        if max_hp <= 0 {
            return 0;
        }
        // Of the whole percent it has, so a unit at its last point misses all ten.
        let held_pct = (hp.max(0) * 100 / max_hp).min(100);
        (100 - held_pct) / 10
    }

    /// E — Shadow Wave: arcs between allies (and enemies with Aghanim's Scepter), healing allies
    /// and dealing Physical damage around each bounced unit (piercing Debuff Immunity).
    pub(crate) fn cast_shadow_wave(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let data = &DAZZLE_SHADOW_WAVE_V;
        let range = self.lv_int(caster, &data.ability_cast_range, level);
        let cast =
            self.validate_unit_cast(caster, AbilityId::SHADOW_WAVE, target, Some(range), true)?;

        let bounce_radius = self.lv_aoe(caster, &data.bounce_radius, level);
        let damage_radius = self.lv_int(caster, &data.damage_radius, level);
        let max_other_targets = self.lv_int(caster, &data.max_targets, level).max(1) as usize;
        let amount = self.lv_int(caster, &data.damage, level);
        let chain = self.shadow_wave_chain(
            caster,
            cast.target,
            self.has_scepter(caster),
            bounce_radius,
            max_other_targets,
        );
        self.apply_shadow_wave(caster, level, cast.target, &chain, (damage_radius, amount));
        if self.is_in_nothl_projection(caster) {
            let np_lvl = self
                .carried_level(caster, AbilityId::NOTHL_PROJECTION)
                .max(1);
            let np_idx = usize::from(np_lvl - 1).min(2);
            let cdr_pct = self
                .lv_int(caster, &DAZZLE_NOTHL_PROJECTION_V.shadow_wave_cdr, np_idx)
                .clamp(0, 95);
            let base_cd = self.ability_cooldown(caster, AbilityId::SHADOW_WAVE, (level + 1) as u8);
            let reduced_cd = base_cd * ((100 - cdr_pct) as u32) / 100;
            Some(CooldownAdjust::Set(reduced_cd))
        } else {
            Some(CooldownAdjust::None)
        }
    }

    fn shadow_wave_chain(
        &self,
        caster: Entity,
        on: Entity,
        has_scepter: bool,
        bounce_radius: i32,
        max_other_targets: usize,
    ) -> Vec<Entity> {
        // Dazzle is always included; builds the bounce chain starting from `caster` and `on`.
        let mut chain = vec![caster];
        if on != caster {
            chain.push(on);
        }

        while chain.len() < max_other_targets + 1 {
            let last = *chain.last().expect("non-empty chain");
            let Some(last_pos) = self.pos(last) else {
                break;
            };
            let next = self
                .entities
                .iter()
                .filter(|&u| {
                    !chain.contains(&u)
                        && self.alive(u)
                        && !self.is_out_of_world(u)
                        && !self.stats.get(u).is_some_and(|s| s.invulnerable)
                        && self.kind.get(u).is_some_and(|&k| {
                            dotaoss_core::TargetFilter::HEROES_AND_BASIC.takes(k, true)
                        })
                        && (self.team.get(u) == self.team.get(caster)
                            || (has_scepter && self.foes(caster, u)))
                        && self
                            .pos(u)
                            .is_some_and(|p| p.within(last_pos, rules::units(bounce_radius)))
                })
                .min_by_key(|&u| {
                    let is_hero = self.kind.get(u) == Some(&UnitKind::Hero);
                    let dist = self
                        .pos(u)
                        .map_or(i64::MAX, |p| p.distance_squared(last_pos));
                    (!is_hero, dist)
                });
            let Some(next_unit) = next else {
                break;
            };
            chain.push(next_unit);
        }
        chain
    }

    fn apply_shadow_wave(
        &mut self,
        caster: Entity,
        level: usize,
        aimed: Entity,
        chain: &[Entity],
        (damage_radius, amount): (i32, i32),
    ) {
        let Some(side) = self.team.get(caster).copied() else {
            return;
        };
        for &unit in chain {
            let is_ally = self.team.get(unit) == Some(&side);
            let Some(unit_pos) = self.pos(unit) else {
                continue;
            };
            if unit == aimed {
                // The wave has mended Dazzle by the time it meets the shields of the enemy it was
                // aimed at (Dota 7.42a, build 7029), and goes no further than a block.
                if !is_ally
                    && self.check_ability_spell_shield(
                        caster,
                        unit,
                        AbilityId::SHADOW_WAVE,
                        (level + 1) as u8,
                        side,
                        self.running_reflected_cast(),
                    )
                {
                    return;
                }
                self.on_unit_spell_impact(caster, unit, AbilityId::SHADOW_WAVE);
            }
            if is_ally {
                self.mend_with_shadow_wave(caster, unit, amount);
                let enemies = self.enemy_area_targets(
                    caster,
                    unit_pos,
                    crate::game::Radius::aoe(damage_radius),
                    true,
                );
                for enemy in enemies {
                    self.strike_with_shadow_wave(caster, enemy, amount);
                }
            } else {
                // Scepter enemy bounce: damages the enemy, heals the allies around it, the ones the
                // chain passes through too, and attacks the one it was aimed at.
                self.strike_with_shadow_wave(caster, unit, amount);
                for ally in self.allies_in_radius(caster, unit_pos, damage_radius, true) {
                    self.mend_with_shadow_wave(caster, ally, amount);
                }
                if unit == aimed {
                    self.perform_instant_attack(InstantAttackSpec {
                        requires_attack_permission: true,
                        roll_damage: true,
                        inflictor: Some(Inflictor::Ability(AbilityId::SHADOW_WAVE)),
                        projectile_speed: self
                            .stats
                            .get(caster)
                            .and_then(|stats| stats.projectile_speed),
                        ..InstantAttackSpec::with_procs(caster, unit)
                    });
                }
            }
        }
    }

    fn mend_with_shadow_wave(&mut self, caster: Entity, ally: Entity, amount: i32) {
        self.heal_dazzle_target(caster, ally, amount);
        self.apply_dazzle_weave(caster, ally);
    }

    /// Lays Weave on `enemy` and damages it through the armor that leaves: each of a wave's hits
    /// meets one stack more than the last.
    fn strike_with_shadow_wave(&mut self, caster: Entity, enemy: Entity, amount: i32) {
        self.apply_dazzle_weave(caster, enemy);
        self.resolve_single_hit_now(
            Hit::spell_damage(
                Some(caster),
                Some(Inflictor::Ability(AbilityId::SHADOW_WAVE)),
                enemy,
                amount,
                DamageKind::Physical,
            )
            .with_pierces_immunity(true),
        );
    }

    /// R — Nothl Projection: Dazzle's hero stays where he is, stunned and open to harm, and his
    /// invulnerable, phased, tree-walking soul flies out to `target` under his player's command.
    pub(crate) fn cast_nothl_projection(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let aim = match target {
            Target::Pos(p) => p,
            Target::Unit(id) => match self.of_wire(id).and_then(|u| self.pos(u)) {
                Some(p) => p,
                None => return false,
            },
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => return false,
        };
        if !self.alive(caster) || self.is_projecting(caster) {
            return false;
        }
        let Some(from) = self.pos(caster) else {
            return false;
        };
        let idx = level.min(2);
        let data = &DAZZLE_NOTHL_PROJECTION_V;
        let max_range = self.lv_int(caster, &data.ability_cast_range, idx);
        if self.dazzle.projections.len() >= MAX_NOTHL_PROJECTIONS {
            let oldest = self.dazzle.projections[0].soul;
            self.finish_nothl_projection(oldest);
        }
        let dest = clamp_to_map(move_towards(
            from,
            clamp_to_map(aim),
            rules::units(max_range),
        ));
        let travel_speed = self.lv_int(caster, &data.initial_travel_speed, idx).max(1);
        let first_step = clamp_to_map(move_towards(
            from,
            dest,
            per_tick(Fixed::from_int(travel_speed)),
        ));
        let Some(soul) = self.field_double(caster, first_step) else {
            return false;
        };
        self.dazzle.projections.push(NothlProjectionLink {
            soul,
            body: caster,
            phase_code: 0,
            launch_dest: (first_step != dest).then_some(dest),
            charges: Vec::new(),
        });
        self.dress_nothl_soul(soul, caster, idx);
        // The soul's doing: a stolen spell that runs out meanwhile lets go of no body.
        self.apply_ability_stat_mod(
            caster,
            ModifierKind::Marker {
                effect: EffectId::NOTHL_PROJECTION_BODY,
            },
            Some(soul),
            AbilityId::NOTHL_PROJECTION,
            None,
        );
        let cause = Some(Inflictor::Ability(AbilityId::NOTHL_PROJECTION));
        self.tell_unit_spawned(soul, Some(caster), cause);
        true
    }

    /// Has a new soul face as `body` does, wait on its items as it does and share its pools, and
    /// keeps it out for `max_duration`, the first `min_duration` of it at least.
    fn dress_nothl_soul(&mut self, soul: Entity, body: Entity, rank: usize) {
        let data = &DAZZLE_NOTHL_PROJECTION_V;
        if let Some(facing) = self.transform.get(body).map(|at| at.facing)
            && let Some(at) = self.transform.get_mut(soul)
        {
            at.facing = facing;
        }
        if let Some(bag) = self.inventory.get(body).cloned()
            && let Some(copied) = self.inventory.get_mut(soul)
        {
            for stack in copied.every_stack_mut() {
                stack.cooldown = bag
                    .every_stack()
                    .find(|held| held.id == stack.id)
                    .map_or(0, |held| held.cooldown);
            }
        }
        for (item, wait) in self.item_clocks_of(body).to_vec() {
            self.owe_wait(soul, item, wait);
        }
        let least = self.lv_ticks(body, &data.min_duration, rank);
        if let Some(book) = self.abilities.get_mut(soul)
            && let Some(end) = book
                .slots
                .iter_mut()
                .find(|slot| slot.id == AbilityId::NOTHL_PROJECTION_END)
        {
            end.cooldown = least;
        }
        let longest = self.lv_ticks(body, &data.max_duration, rank);
        self.apply_ability_stat_mod(
            soul,
            ModifierKind::state(EffectId::NOTHL_PROJECTION_SOUL, ModFlags::FREE_PATHING),
            Some(body),
            AbilityId::NOTHL_PROJECTION,
            Some(longest),
        );
        self.copy_current_pools(body, soul);
    }

    /// Sub-ability — End Projection (`dazzle_nothl_projection_end`): glides Dazzle's soul back to
    /// his body over `soul_return_time` (`0.5s` = `15` ticks).
    pub(crate) fn cast_nothl_projection_end(&mut self, soul: Entity) -> bool {
        let Some(at) = self
            .dazzle
            .projections
            .iter()
            .position(|link| link.soul == soul && link.phase_code == 0)
        else {
            return false;
        };
        self.call_nothl_soul_back(at);
        true
    }

    fn call_nothl_soul_back(&mut self, at: usize) {
        let NothlProjectionLink { soul, body, .. } = self.dazzle.projections[at];
        if self.pos(soul) == self.pos(body) {
            self.finish_nothl_projection(soul);
            return;
        }
        let rank = self.nothl_rank(soul);
        let return_ticks = self
            .lv_ticks(soul, &DAZZLE_NOTHL_PROJECTION_V.soul_return_time, rank)
            .max(1);
        let link = &mut self.dazzle.projections[at];
        link.launch_dest = None;
        link.phase_code = return_ticks as i32;
        self.prolong_nothl_soul(soul, return_ticks + 2);
    }

    fn nothl_rank(&self, soul: Entity) -> usize {
        let level = self.carried_level(soul, AbilityId::NOTHL_PROJECTION);
        usize::from(level.max(1) - 1).min(2)
    }

    /// D (Aghanim's Shard) — Through the Realm (`dazzle_through_the_realm`): pulls Dazzle's body
    /// smoothly at `500` speed (`soul_return_min_speed`) toward his soul, unless a root or a leash
    /// holds the body.
    pub(crate) fn cast_through_the_realm(&mut self, soul: Entity) -> bool {
        let Some(at) = self
            .dazzle
            .projections
            .iter()
            .position(|link| link.soul == soul && link.phase_code == 0)
        else {
            return false;
        };
        let body = self.dazzle.projections[at].body;
        if self.rooted_or_leashed(body) {
            return false;
        }
        let speed = self
            .lv_int(
                soul,
                &DAZZLE_NOTHL_PROJECTION_V.soul_return_min_speed,
                self.nothl_rank(soul),
            )
            .max(500);
        let speed = Fixed::from_int(speed);
        if self
            .pos(soul)
            .zip(self.pos(body))
            .is_none_or(|(s, b)| s.within(b, per_tick(speed)))
        {
            self.join_nothl_soul(soul, body);
            return true;
        }
        if !self.start_body_follow(
            body,
            soul,
            AbilityId::THROUGH_THE_REALM,
            speed,
            Fixed::ZERO,
            crate::game::FollowControl::RootOrLeash,
        ) {
            return false;
        }
        let link = &mut self.dazzle.projections[at];
        link.launch_dest = None;
        link.phase_code = -speed.raw;
        self.prolong_nothl_soul(soul, 120);
        true
    }

    fn prolong_nothl_soul(&mut self, soul: Entity, least_ticks: u32) {
        self.modifiers.edit_matching(
            soul,
            |held| held.kind.effect_id() == EffectId::NOTHL_PROJECTION_SOUL,
            |held, _| held.prolong_to(least_ticks),
        );
    }

    /// Ends the projection with Dazzle where his soul stands.
    fn join_nothl_soul(&mut self, soul: Entity, body: Entity) {
        if let Some(at) = self.pos(soul) {
            self.place_unit(body, at, RelocationCause::Forced);
        }
        self.finish_nothl_projection(soul);
    }

    /// Ends the projection where Dazzle's body is: he waits on what his soul has used and is free.
    fn finish_nothl_projection(&mut self, soul: Entity) {
        let Some(at) = self
            .dazzle
            .projections
            .iter()
            .position(|link| link.soul == soul)
        else {
            return;
        };
        let link = self.dazzle.projections.remove(at);
        self.take_over_from_nothl_soul(&link);
        self.carry_fights_on(soul);
        self.despawn(soul);
        self.free_nothl_body(link.body);
    }

    /// Has the body wait on what its soul has used, and its items hold what the two have left of
    /// their charges. The mana the soul spent was its own.
    fn take_over_from_nothl_soul(&mut self, link: &NothlProjectionLink) {
        self.take_over_nothl_waits(link.soul, link.body);
        for &(item, change) in &link.charges {
            self.settle_nothl_charges(link.body, item, change);
        }
        self.sync_mirrored_inventories();
    }

    /// Dota 7.42a (build 7029): each ability and item waits for the longer of the two bodies'
    /// cooldowns, whatever Refresher Orb readied for the soul.
    fn take_over_nothl_waits(&mut self, soul: Entity, body: Entity) {
        if let Some(used) = self.abilities.get(soul).cloned()
            && let Some(book) = self.abilities.get_mut(body)
        {
            for slot in &mut book.slots {
                if let Some(twin) = used.slots.iter().find(|twin| twin.id == slot.id) {
                    slot.cooldown = slot.cooldown.max(twin.cooldown);
                }
            }
        }
        let on_stacks = self.inventory.get(soul).into_iter().flat_map(|bag| {
            bag.every_stack()
                .map(|stack| (stack.id, stack.cooldown))
                .collect::<Vec<_>>()
        });
        let waits: Vec<_> = on_stacks
            .chain(self.item_clocks_of(soul).iter().copied())
            .collect();
        for (item, wait) in waits {
            self.wait_at_least(body, item, wait);
        }
    }

    /// Starts `item`'s cooldown on `unit` and leaves the wait it owes already where that is longer.
    fn wait_at_least(&mut self, unit: Entity, item: ItemId, wait: u32) {
        let waits_as = dotaoss_core::item_wait_key(item);
        let owed = self
            .item_clocks_of(unit)
            .iter()
            .find_map(|&(held, left)| (held == waits_as).then_some(left));
        self.start_item_cooldown(unit, item, wait);
        if let Some(owed) = owed.filter(|&owed| wait > 0 && owed > wait) {
            self.owe_wait(unit, waits_as, owed);
        }
    }

    /// Notes that `unit`, if it is a soul, has changed the charges of its copy of `item` by `change`
    /// and its body has not.
    pub(super) fn note_nothl_charges(&mut self, unit: Entity, item: ItemId, change: i16) {
        let Some(link) = self.nothl_link_mut(unit).filter(|_| change != 0) else {
            return;
        };
        match link.charges.iter_mut().find(|(held, _)| *held == item) {
            Some((_, sum)) => *sum = sum.saturating_add(change),
            None => link.charges.push((item, change)),
        }
    }

    /// Changes the charges `body` has of `item` by `change`, its next stack's where one runs out or
    /// is full. A stack used up leaves its slot as it does in the user's own hands.
    ///
    /// Live Dota 7.42a (build 7029) puts the soul's count in the place of its body's instead: what
    /// the body gathered is lost, and of a stack the soul has used up the body keeps its own.
    fn settle_nothl_charges(&mut self, body: Entity, item: ItemId, mut change: i16) {
        let (Some(bag), Some(def)) = (self.inventory.get_mut(body), item_def(item)) else {
            return;
        };
        let most = match def.cast_charges {
            0 => u8::MAX,
            most => most,
        };
        for held in bag.slots.iter_mut().chain(bag.town_portal.iter_mut()) {
            let Some(stack) = held.as_mut().filter(|stack| stack.id == item) else {
                continue;
            };
            let had = i16::from(stack.charges);
            let has = had
                .saturating_add(change)
                .clamp(0, i16::from(most.max(stack.charges)));
            change -= has - had;
            stack.charges = u8::try_from(has).expect("clamped to a byte");
            stack.free_charges = stack.free_charges.min(stack.charges);
            if has < had && has == 0 && def.leaves_once_spent() {
                *held = None;
            }
        }
    }

    fn free_nothl_body(&mut self, body: Entity) {
        self.stop_body_follow(body, AbilityId::THROUGH_THE_REALM);
        self.remove_stat_modifiers_where(body, RemovalReason::Replaced, |held| {
            held.kind.effect_id() == EffectId::NOTHL_PROJECTION_BODY
        });
    }

    /// A soul falls with its body; a body whose soul is gone is free. A death leaves the hero, who
    /// may rise again, with the waits and the charges of the two; `full` leaves nothing of it.
    #[inline(never)]
    pub(crate) fn teardown_dazzle(&mut self, entity: Entity, full: bool) {
        let ended: Vec<_> = self
            .dazzle
            .projections
            .extract_if(.., |link| link.soul == entity || link.body == entity)
            .collect();
        for link in ended {
            if !full {
                self.take_over_from_nothl_soul(&link);
            }
            if link.body == entity {
                self.despawn(link.soul);
            }
            self.free_nothl_body(link.body);
        }
    }

    /// Ticks Shallow Grave dynamic missing-HP heal amplification and Nothl Projection: the health
    /// a soul shares, its leash and its way back, and Through the Realm's pull of the body.
    #[inline(never)]
    pub(crate) fn tick_dazzle(&mut self) {
        let entities =
            self.snapshot_carrier(Carrier::Effect(EffectId::SHALLOW_GRAVE), self.backwards);
        for entity in entities.iter().copied() {
            if !self.alive(entity) {
                continue;
            }
            self.refresh_shallow_grave_amp(entity);
        }
        self.recycle_entity_snapshot(entities);
        self.tick_nothl_projections();
    }

    pub(crate) fn refresh_shallow_grave_amp(&mut self, unit: Entity) {
        let Some((caster, old_amp)) = self.modifiers.get(unit).and_then(|m| {
            m.active().find_map(|held| match held.kind {
                ModifierKind::StatMod {
                    effect: EffectId::SHALLOW_GRAVE,
                    ..
                } => Some((held.source?, self.modifiers.delta(held).heal_amp_pct)),
                _ => None,
            })
        }) else {
            return;
        };

        let lvl = self.carried_level(caster, AbilityId::SHALLOW_GRAVE).max(1);
        let new_amp = self
            .shallow_grave_amp(caster, usize::from(lvl - 1), unit)
            .heal_amp_pct;
        if old_amp != new_amp {
            let mut updated = false;
            self.modifiers.edit_matching_with_delta(
                unit,
                |h| {
                    matches!(
                        h.kind,
                        ModifierKind::StatMod {
                            effect: EffectId::SHALLOW_GRAVE,
                            ..
                        }
                    )
                },
                |_h, _extra, delta| {
                    if !updated {
                        delta.heal_amp_pct = new_amp;
                        updated = true;
                    }
                },
            );
            if updated {
                self.ensure_stats(unit);
            }
        }
    }

    fn tick_nothl_projections(&mut self) {
        for link in self.dazzle.projections.clone() {
            let (soul, body) = (link.soul, link.body);
            if !self.alive(soul) || !self.alive(body) || !self.is_in_nothl_projection(soul) {
                self.finish_nothl_projection(soul);
                continue;
            }
            self.share_nothl_health(soul, body);

            // While in Nothl Projection, clear any building attack target on the soul.
            if let Some(t) = self.target_of(soul)
                && self.kind.get(t).is_some_and(|&k| kind_def(k).structure)
            {
                self.target.remove(soul);
            }

            let (Some(soul_pos), Some(body_pos)) = (self.pos(soul), self.pos(body)) else {
                self.finish_nothl_projection(soul);
                continue;
            };
            if link.phase_code > 0 {
                self.glide_nothl_soul_back(&link, soul_pos, body_pos);
            } else if link.phase_code < 0 {
                self.pull_nothl_body(&link, soul_pos, body_pos);
            } else if let Some(dest) = link.launch_dest {
                self.launch_nothl_soul(soul, soul_pos, dest);
            } else {
                self.hold_nothl_soul(soul, soul_pos, body_pos);
            }
        }
    }

    /// The health of a soul is its body's.
    fn share_nothl_health(&mut self, soul: Entity, body: Entity) {
        let most = self.stats.get(soul).map_or(Fixed::ONE, |s| s.max_hp);
        if let Some(hp) = self.health.get(body).map(|pool| pool.hp)
            && let Some(pool) = self.health.get_mut(soul)
        {
            pool.hp = hp.min(most);
        }
    }

    fn step_nothl_soul(&mut self, soul: Entity, to: Vec2) {
        if let Some(at) = self.transform.get_mut(soul) {
            at.step_to(to);
        }
    }

    fn nothl_link_mut(&mut self, soul: Entity) -> Option<&mut NothlProjectionLink> {
        self.dazzle
            .projections
            .iter_mut()
            .find(|link| link.soul == soul)
    }

    /// The soul glides back to its body over `soul_return_time` (`0.5s` = 15 ticks).
    fn glide_nothl_soul_back(
        &mut self,
        link: &NothlProjectionLink,
        soul_pos: Vec2,
        body_pos: Vec2,
    ) {
        let (soul, ticks_left) = (link.soul, link.phase_code);
        let step = rules::units((dist_units(soul_pos, body_pos) / ticks_left).max(1));
        let next = clamp_to_map(move_towards(soul_pos, body_pos, step));
        if ticks_left <= 1 || next == body_pos {
            self.finish_nothl_projection(soul);
            return;
        }
        self.step_nothl_soul(soul, next);
        if let Some(link) = self.nothl_link_mut(soul) {
            link.phase_code = ticks_left - 1;
        }
    }

    fn pull_nothl_body(&mut self, link: &NothlProjectionLink, soul_pos: Vec2, body_pos: Vec2) {
        let (soul, body) = (link.soul, link.body);
        if self.body_follows(body, AbilityId::THROUGH_THE_REALM) {
            return;
        }
        let speed = Fixed {
            raw: -link.phase_code,
        };
        if body_pos.within(soul_pos, per_tick(speed)) && !self.rooted_or_leashed(body) {
            self.join_nothl_soul(soul, body);
        } else if let Some(link) = self.nothl_link_mut(soul) {
            link.phase_code = 0;
        }
    }

    /// Flies a soul on to where it was sent, at `initial_travel_speed`.
    fn launch_nothl_soul(&mut self, soul: Entity, soul_pos: Vec2, dest: Vec2) {
        let speed = self
            .lv_int(
                soul,
                &DAZZLE_NOTHL_PROJECTION_V.initial_travel_speed,
                self.nothl_rank(soul),
            )
            .max(1);
        let step = per_tick(Fixed::from_int(speed));
        let next = clamp_to_map(move_towards(soul_pos, dest, step));
        self.step_nothl_soul(soul, next);
        self.forget_walk(soul);
        if next == dest
            && let Some(link) = self.nothl_link_mut(soul)
        {
            link.launch_dest = None;
        }
    }

    /// Pulls a soul that has strayed past its leash, and calls it back as its time runs out.
    fn hold_nothl_soul(&mut self, soul: Entity, soul_pos: Vec2, body_pos: Vec2) {
        let rank = self.nothl_rank(soul);
        let data = &DAZZLE_NOTHL_PROJECTION_V;
        let leash_start = Fixed::from_int(self.lv_int(soul, &data.leash_start, rank));
        let dist = Fixed {
            raw: isqrt64(soul_pos.distance_squared(body_pos)) as i32,
        };
        if dist > leash_start {
            let base_pull = self.lv_int(soul, &data.base_leash_pull, rank);
            let harder = self.lv(soul, &data.leash_increase, rank).hundredths();
            // Taken by the tick: what a soul far off is drawn back by in a second is no `Fixed`.
            let step = per_tick(Fixed::from_int(base_pull))
                + (dist - leash_start).mul_ratio(harder, 100 * rules::TICKS_PER_SECOND as i32);
            let pulled = point_along(soul_pos, body_pos, step.min(dist));
            self.step_nothl_soul(soul, clamp_to_map(pulled));
        }
        let left = self.modifiers.get(soul).and_then(|worn| {
            worn.active()
                .find(|held| held.kind.effect_id() == EffectId::NOTHL_PROJECTION_SOUL)
                .and_then(|held| held.ticks_left.get())
        });
        if left == Some(1)
            && let Some(at) = self
                .dazzle
                .projections
                .iter()
                .position(|link| link.soul == soul)
        {
            self.call_nothl_soul_back(at);
        }
    }
}

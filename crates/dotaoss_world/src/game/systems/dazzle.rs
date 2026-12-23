//! Dazzle's abilities: Poison Touch, Shallow Grave, Shadow Wave, Through the Realm
//! (Aghanim's Shard), Weave (`dazzle_innate_weave` innate), and Nothl Projection /
//! End Projection.

use dotaoss_core::heroes::dazzle::NOTHL_PROJECTION_BODY_UNIT;
use dotaoss_core::heroes::dazzle::data::{DAZZLE_POISON_TOUCH, DAZZLE_SHALLOW_GRAVE};
use dotaoss_core::heroes::dazzle::stats::WeaveForm;
use dotaoss_core::{
    Dispel as CoreDispel, Laying, ModFlags, ModifierKind, StatDelta, clamp_to_map, isqrt64,
    kind_def, move_towards, per_tick, percent_to_bp, point_along, rules,
};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Fixed, Inflictor, Period, RelocationCause, Target, UnitKind,
    Vec2,
};

use crate::engine::{Specimen, StateHash};
use crate::game::carriers::Carrier;
use crate::game::{
    CooldownAdjust, Entity, Hit, InstantAttackSpec, Landed, Modifier, RemovalReason, World,
};
use dotaoss_core::heroes::dazzle::data::{
    DAZZLE_INNATE_WEAVE_V, DAZZLE_NOTHL_PROJECTION_V, DAZZLE_POISON_TOUCH_V, DAZZLE_SHADOW_WAVE_V,
    DAZZLE_SHALLOW_GRAVE_V,
};

const POISON_TOUCH_HEX_MOVESPEED: i32 = 140;
/// Bounded DoS cap on concurrent Nothl Projections across a match.
pub const MAX_NOTHL_PROJECTIONS: usize = 16;

/// Active Nothl Projection link between Dazzle's invulnerable soul (`soul`) and his attackable
/// physical body (`body`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct NothlProjectionLink {
    pub soul: Entity,
    pub body: Entity,
    pub started_tick: u32,
    /// `0` = active projection, `> 0` = soul returning to body (`ticks_left`),
    /// `< 0` = body pulling toward soul at `-phase_code` speed per tick (Fixed raw).
    pub phase_code: i32,
    /// Shared HP pool snapshot from the last sync so heals/damage on either entity merge cleanly.
    pub last_hp: Fixed,
    /// Remaining outbound launch destination while traveling at `initial_travel_speed`.
    pub launch_dest: Option<Vec2>,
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

    /// Returns the physical body entity linked to `soul` during an active Nothl Projection.
    pub fn nothl_body_of(&self, soul: Entity) -> Option<Entity> {
        self.dazzle
            .projections
            .iter()
            .find(|l| l.soul == soul)
            .map(|l| l.body)
    }

    /// Returns the Dazzle soul entity linked to `body` during an active Nothl Projection.
    pub(crate) fn nothl_soul_of_body(&self, body: Entity) -> Option<Entity> {
        self.dazzle
            .projections
            .iter()
            .find(|l| l.body == body)
            .map(|l| l.soul)
    }

    fn sync_nothl_body_stats_and_hp(&mut self, soul: Entity, body: Entity) {
        if !self.entities.contains(soul) || !self.entities.contains(body) {
            return;
        }
        let max_hp = self.stats.get(soul).map_or(Fixed::ZERO, |s| s.max_hp);
        if let Some(soul_st) = self.stats.get(soul).copied()
            && let Some(body_st) = self.stats.get_mut(body)
        {
            body_st.max_hp = soul_st.max_hp;
            body_st.hp_regen = Fixed::ZERO;
            body_st.armor = soul_st.armor;
            body_st.armor_subunits = soul_st.armor_subunits;
            body_st.magic_resist = soul_st.magic_resist;
            body_st.restoration = soul_st.restoration;
            body_st.heal_restoration = soul_st.heal_restoration;
        }
        if let (Some(soul_hp), Some(body_hp)) = (
            self.health.get(soul).map(|h| h.hp),
            self.health.get(body).map(|h| h.hp),
        ) {
            let merged = if let Some(link) = self
                .dazzle
                .projections
                .iter_mut()
                .find(|l| l.soul == soul && l.body == body)
            {
                let soul_delta = soul_hp - link.last_hp;
                let body_delta = body_hp - link.last_hp;
                let combined = (link.last_hp + soul_delta + body_delta)
                    .clamp(Fixed::ZERO, max_hp.max(Fixed::ONE));
                link.last_hp = combined;
                combined
            } else {
                soul_hp
            };
            if let Some(soul_h) = self.health.get_mut(soul) {
                soul_h.hp = merged;
            }
            if let Some(body_h) = self.health.get_mut(body) {
                body_h.hp = merged;
            }
        }
    }

    fn heal_dazzle_target(&mut self, caster: Entity, target: Entity, amount: i32) {
        if amount <= 0 {
            return;
        }
        let target = self.nothl_soul_of_body(target).unwrap_or(target);
        super::restoration::heal_from(
            Some(caster),
            target,
            Fixed::from_int(amount),
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
        if let Some(body) = self.nothl_body_of(target) {
            self.sync_nothl_body_stats_and_hp(target, body);
        }
    }

    /// Innate Weave (`dazzle_innate_weave`): applies stacking armor increase to affected allies
    /// and stacking armor reduction to affected enemies whenever Dazzle's abilities affect them.
    pub(crate) fn apply_dazzle_weave(&mut self, caster: Entity, target: Entity) {
        let target = self.nothl_soul_of_body(target).unwrap_or(target);
        if !self.alive(caster)
            || !self.alive(target)
            || self.broken(caster)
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
        if let Some(body) = self.nothl_body_of(target) {
            self.sync_nothl_body_stats_and_hp(target, body);
        }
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
        for victim in targets.into_iter().skip(usize::from(blocked)) {
            self.spawn_spell_projectile(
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
        if self.is_in_nothl_projection(caster) {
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
        let Some(raw_on) = self.of_wire(id) else {
            return false;
        };
        if !self.alive(caster)
            || !self.alive(raw_on)
            || self.team.get(raw_on) != self.team.get(caster)
            || self.kind.get(raw_on) != Some(&UnitKind::Hero)
            || !self.can_see_of(caster, raw_on)
        {
            return false;
        }
        let range = DAZZLE_SHALLOW_GRAVE
            .cast_range
            .first()
            .copied()
            .unwrap_or(900);
        if caster != raw_on
            && !self.within_reach(
                caster,
                raw_on,
                rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
            )
        {
            return false;
        }
        let on = self.nothl_soul_of_body(raw_on).unwrap_or(raw_on);
        if on != caster && self.blocks_ally_targeting(on) {
            return false;
        }

        let dur = self.lv_ticks(caster, &DAZZLE_SHALLOW_GRAVE_V.duration, level);
        let amp = self.shallow_grave_amp(caster, level, on);
        let projected_at_cast = i32::from(self.is_in_nothl_projection(caster));

        let grave = Modifier::from_delta(
            ModifierKind::stat_mod(EffectId::SHALLOW_GRAVE, amp, ModFlags::NONE),
            Some(caster),
            Some(Inflictor::Ability(AbilityId::SHALLOW_GRAVE)),
            Some(dur),
        );
        let grave = grave.with_cached_radius(Some(projected_at_cast));
        self.put_modifier(on, grave);
        self.apply_dazzle_weave(caster, on);
        self.ensure_stats(on);
        if let Some(body) = self.nothl_body_of(on) {
            self.sync_nothl_body_stats_and_hp(on, body);
        }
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
        let empower = self.modifiers.cached_radius(removed).unwrap_or(0) > 0
            || self.is_in_nothl_projection(caster);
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
        let caster_body = self.nothl_body_of(caster);

        // Dazzle is always included; builds the bounce chain starting from `caster` and `on`.
        let mut chain = vec![caster];
        if on != caster && Some(on) != caster_body {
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
                        && Some(u) != caster_body
                        && self
                            .nothl_soul_of_body(u)
                            .is_none_or(|s| !chain.contains(&s))
                        && self.alive(u)
                        && !self.is_out_of_world(u)
                        && (!self.stats.get(u).is_some_and(|s| s.invulnerable)
                            || self.is_in_nothl_projection(u))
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
        let ally = self.nothl_soul_of_body(ally).unwrap_or(ally);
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

    /// R — Nothl Projection: leaves Dazzle's attackable physical body at `body_pos` with a shared
    /// HP link while projecting Dazzle's invulnerable, phased, tree-walking soul to `soul_pos`.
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
        if !self.alive(caster) || self.is_in_nothl_projection(caster) {
            return false;
        }
        let (Some(body_pos), Some(side)) = (self.pos(caster), self.team.get(caster).copied())
        else {
            return false;
        };
        let idx = level.min(2);
        let data = &DAZZLE_NOTHL_PROJECTION_V;
        let max_range = self.lv_int(caster, &data.ability_cast_range, idx);
        let max_dur = self.lv_ticks(caster, &data.max_duration, idx);

        if self.dazzle.projections.len() >= MAX_NOTHL_PROJECTIONS {
            let oldest = self.dazzle.projections[0].soul;
            self.finish_nothl_projection(oldest, true);
        }

        let body = self.spawn_body(&NOTHL_PROJECTION_BODY_UNIT, side, body_pos);
        self.give_hull(body, &NOTHL_PROJECTION_BODY_UNIT);
        if let Some(&h) = self.hero.get(caster) {
            self.hero.insert(body, h);
        }
        if let Some(&lvl) = self.level.get(caster) {
            self.level.insert(body, lvl);
        }
        if let Some(tr) = self.transform.get_mut(body) {
            tr.step_to(body_pos);
        }

        let soul_dest = clamp_to_map(move_towards(
            body_pos,
            clamp_to_map(aim),
            rules::units(max_range),
        ));
        let travel_speed = self.lv_int(caster, &data.initial_travel_speed, idx).max(1);
        let first_step = clamp_to_map(move_towards(
            body_pos,
            soul_dest,
            per_tick(Fixed::from_int(travel_speed)),
        ));
        let launch_dest = (first_step != soul_dest).then_some(soul_dest);
        if let Some(tr) = self.transform.get_mut(caster) {
            tr.step_to(first_step);
        }
        self.forget_walk(caster);
        let init_hp = self.health.get(caster).map_or(Fixed::ZERO, |h| h.hp);
        if let Some(body_h) = self.health.get_mut(body) {
            body_h.hp = init_hp;
        }

        self.put_modifier(
            caster,
            Modifier::from_delta(
                ModifierKind::state(EffectId::NOTHL_PROJECTION_SOUL, ModFlags::FREE_PATHING),
                Some(body),
                Some(Inflictor::Ability(AbilityId::NOTHL_PROJECTION)),
                Some(max_dur),
            ),
        );
        self.put_modifier(
            body,
            Modifier::new(
                ModifierKind::Marker {
                    effect: EffectId::NOTHL_PROJECTION_BODY,
                },
                Some(caster),
                Some(Inflictor::Ability(AbilityId::NOTHL_PROJECTION)),
                Some(max_dur),
            ),
        );
        self.dazzle.projections.push(NothlProjectionLink {
            soul: caster,
            body,
            started_tick: self.tick,
            phase_code: 0,
            last_hp: init_hp,
            launch_dest,
        });
        self.ensure_stats(caster);
        self.ensure_stats(body);
        self.sync_nothl_body_stats_and_hp(caster, body);
        true
    }

    /// Sub-ability — End Projection (`dazzle_nothl_projection_end`): enforces `min_duration`
    /// (`1.0s` = `30` ticks) and glides Dazzle's soul back to his physical body over
    /// `soul_return_time` (`0.5s` = `15` ticks).
    pub(crate) fn cast_nothl_projection_end(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) || !self.is_in_nothl_projection(caster) {
            return false;
        }
        let Some(link_idx) = self
            .dazzle
            .projections
            .iter()
            .position(|l| l.soul == caster && l.phase_code == 0)
        else {
            return false;
        };
        let started = self.dazzle.projections[link_idx].started_tick;
        let lvl = self
            .carried_level(caster, AbilityId::NOTHL_PROJECTION)
            .max(1);
        let idx = usize::from(lvl - 1).min(2);
        let data = &DAZZLE_NOTHL_PROJECTION_V;
        let min_ticks = self.lv_ticks(caster, &data.min_duration, idx);
        if self.tick.saturating_sub(started) < min_ticks {
            return false;
        }
        let return_ticks = self.lv_ticks(caster, &data.soul_return_time, idx).max(1) as i32;
        let body = self.dazzle.projections[link_idx].body;
        if self.pos(caster) == self.pos(body) {
            self.finish_nothl_projection(caster, true);
        } else {
            self.dazzle.projections[link_idx].launch_dest = None;
            self.dazzle.projections[link_idx].phase_code = return_ticks;
            self.extend_nothl_modifiers(caster, body, (return_ticks as u32) + 2);
        }
        true
    }

    /// D (Aghanim's Shard) — Through the Realm (`dazzle_through_the_realm`): usable even while
    /// stunned (but not while rooted or leashed); pulls Dazzle's physical body smoothly at `500`
    /// speed (`soul_return_min_speed`) toward his current soul position.
    pub(crate) fn cast_through_the_realm(&mut self, caster: Entity) -> bool {
        if !self.alive(caster)
            || !self.is_in_nothl_projection(caster)
            || self.rooted(caster)
            || self.leashed(caster)
        {
            return false;
        }
        let Some(link_idx) = self
            .dazzle
            .projections
            .iter()
            .position(|l| l.soul == caster && l.phase_code == 0)
        else {
            return false;
        };
        let lvl = self
            .carried_level(caster, AbilityId::NOTHL_PROJECTION)
            .max(1);
        let idx = usize::from(lvl - 1).min(2);
        let speed = self
            .lv_int(
                caster,
                &DAZZLE_NOTHL_PROJECTION_V.soul_return_min_speed,
                idx,
            )
            .max(500);
        let speed = Fixed::from_int(speed);
        let body = self.dazzle.projections[link_idx].body;
        if self.rooted_or_leashed(body) {
            return false;
        }
        if self
            .pos(caster)
            .zip(self.pos(body))
            .is_none_or(|(s, b)| s.within(b, per_tick(speed)))
        {
            self.finish_nothl_projection(caster, false);
        } else if self.start_body_follow(
            body,
            caster,
            AbilityId::THROUGH_THE_REALM,
            speed,
            Fixed::ZERO,
            crate::game::FollowControl::RootOrLeash,
        ) {
            self.dazzle.projections[link_idx].launch_dest = None;
            self.dazzle.projections[link_idx].phase_code = -speed.raw;
            self.extend_nothl_modifiers(caster, body, 120);
        } else {
            return false;
        }
        true
    }

    fn extend_nothl_modifiers(&mut self, soul: Entity, body: Entity, min_ticks: u32) {
        for (u, ef) in [
            (soul, EffectId::NOTHL_PROJECTION_SOUL),
            (body, EffectId::NOTHL_PROJECTION_BODY),
        ] {
            if let Some(mods) = self.modifiers.get_mut(u) {
                for h in mods.iter_mut() {
                    if h.kind.effect_id() == ef {
                        h.prolong_to(min_ticks);
                    }
                }
            }
        }
    }

    pub(crate) fn finish_nothl_projection(&mut self, caster: Entity, return_to_body: bool) {
        let body = self
            .dazzle
            .projections
            .iter()
            .position(|l| l.soul == caster)
            .map(|idx| self.dazzle.projections.remove(idx).body);
        let carried_debuffs: Vec<crate::game::ModifierWithExtra> = body
            .and_then(|b| self.modifiers.get(b))
            .map(|mods| {
                mods.active()
                    .filter(|h| {
                        !matches!(
                            h.kind.effect_id(),
                            EffectId::NOTHL_PROJECTION_BODY | EffectId::NOTHL_PROJECTION_SOUL
                        ) && h.is_hostile()
                    })
                    .copied()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
            .into_iter()
            .map(|held| self.modifiers.input_from(held))
            .collect();
        if return_to_body
            && let Some(b) = body
            && let Some(pos) = self.pos(b)
            && self.transform.get(caster).is_some()
        {
            self.place_unit(caster, clamp_to_map(pos), RelocationCause::Blink);
        }
        if let Some(b) = body
            && self.entities.contains(b)
        {
            self.despawn(b);
        }
        self.remove_stat_modifiers_where(caster, RemovalReason::Replaced, |h| {
            matches!(
                h.kind.effect_id(),
                EffectId::NOTHL_PROJECTION_SOUL | EffectId::NOTHL_PROJECTION_BODY
            )
        });
        if !carried_debuffs.is_empty() && self.alive(caster) {
            self.ensure_stats(caster);
            for debuff in carried_debuffs {
                self.apply_modifier(super::modifiers::ApplyCtx::fixed(caster), debuff);
            }
            self.ensure_stats(caster);
        }
    }

    #[inline(never)]
    pub(crate) fn teardown_dazzle(&mut self, entity: Entity, _full: bool) {
        let mut to_remove = Vec::new();
        self.dazzle.projections.retain(|l| {
            let hit = l.soul == entity || l.body == entity;
            if hit {
                to_remove.push(*l);
            }
            !hit
        });
        for link in to_remove {
            if link.soul != entity && self.entities.contains(link.soul) {
                self.remove_stat_modifiers_where(link.soul, RemovalReason::Teardown, |h| {
                    matches!(
                        h.kind.effect_id(),
                        EffectId::NOTHL_PROJECTION_SOUL | EffectId::NOTHL_PROJECTION_BODY
                    )
                });
            }
            if link.body != entity && self.entities.contains(link.body) {
                self.despawn(link.body);
            }
        }
    }

    /// Mirrors damage felt by any active Nothl Projection physical body onto Dazzle (`soul`),
    /// and transfers fatal blows onto `soul` so killing the physical body kills Dazzle with full
    /// kill credit.
    #[inline(never)]
    pub(crate) fn on_damage_dazzle(&mut self, felt: &mut [Landed]) {
        if self.dazzle.projections.is_empty() {
            return;
        }
        let links = self.dazzle.projections.clone();
        for link in links {
            let mut body_hurt = false;
            let mut fatal_on_body = false;
            for blow in felt.iter_mut() {
                if blow.target == link.body {
                    body_hurt = true;
                    if blow.fatal {
                        fatal_on_body = true;
                        blow.target = link.soul;
                    }
                }
            }
            if !body_hurt {
                continue;
            }
            let body_hp = self
                .health
                .get(link.body)
                .map_or(Fixed::ZERO, |h| h.hp)
                .max(Fixed::ZERO);
            if fatal_on_body || body_hp <= Fixed::ZERO {
                if let Some(bpos) = self.pos(link.body)
                    && self.transform.get(link.soul).is_some()
                {
                    self.place_unit(link.soul, bpos, RelocationCause::Forced);
                }
                if let Some(sh) = self.health.get_mut(link.soul) {
                    sh.hp = Fixed::ZERO;
                }
                self.finish_nothl_projection(link.soul, true);
            } else if let Some(sh) = self.health.get_mut(link.soul) {
                sh.hp = body_hp;
                if let Some(l) = self
                    .dazzle
                    .projections
                    .iter_mut()
                    .find(|l| l.soul == link.soul && l.body == link.body)
                {
                    l.last_hp = body_hp;
                }
            }
        }
    }

    /// Ticks Shallow Grave dynamic missing-HP heal amplification and Nothl Projection tether
    /// leash pull, soul glide return, and Through the Realm body pull.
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
        if self.dazzle.projections.is_empty() {
            return;
        }
        let links = self.dazzle.projections.clone();
        for link in links {
            let soul = link.soul;
            let body = link.body;
            if !self.alive(soul) || !self.alive(body) || !self.is_in_nothl_projection(soul) {
                self.finish_nothl_projection(soul, true);
                continue;
            }
            self.sync_nothl_body_stats_and_hp(soul, body);

            // While in Nothl Projection, clear any building attack target on the soul.
            if let Some(t) = self.target_of(soul)
                && self.kind.get(t).is_some_and(|&k| kind_def(k).structure)
            {
                self.target.remove(soul);
            }

            let (Some(soul_pos), Some(body_pos)) = (self.pos(soul), self.pos(body)) else {
                self.finish_nothl_projection(soul, true);
                continue;
            };

            if link.phase_code > 0 {
                // Soul gliding back to body over `soul_return_time` (`0.5s` = 15 ticks).
                let ticks_left = link.phase_code;
                if ticks_left <= 1 || soul_pos == body_pos {
                    self.finish_nothl_projection(soul, true);
                    continue;
                }
                let dist = dist_units(soul_pos, body_pos);
                let step = rules::units((dist / ticks_left).max(1));
                let next_pos = clamp_to_map(move_towards(soul_pos, body_pos, step));
                if let Some(tr) = self.transform.get_mut(soul) {
                    tr.step_to(next_pos);
                }
                if next_pos == body_pos {
                    self.finish_nothl_projection(soul, true);
                } else if let Some(l) = self.dazzle.projections.iter_mut().find(|l| l.soul == soul)
                {
                    l.phase_code = ticks_left - 1;
                }
                continue;
            }

            if link.phase_code < 0 {
                if self.body_follows(body, AbilityId::THROUGH_THE_REALM) {
                    continue;
                }
                let speed = Fixed {
                    raw: -link.phase_code,
                };
                if body_pos.within(soul_pos, per_tick(speed)) && !self.rooted_or_leashed(body) {
                    self.finish_nothl_projection(soul, false);
                } else if let Some(l) = self.dazzle.projections.iter_mut().find(|l| l.soul == soul)
                {
                    l.phase_code = 0;
                }
                continue;
            }

            // Active projection: advance outbound launch flight at `initial_travel_speed`,
            // then check natural expiration or leash pull.
            let lvl = self.carried_level(soul, AbilityId::NOTHL_PROJECTION).max(1);
            let idx = usize::from(lvl - 1).min(2);
            let data = &DAZZLE_NOTHL_PROJECTION_V;
            if let Some(dest) = link.launch_dest {
                let speed = self.lv_int(soul, &data.initial_travel_speed, idx).max(1);
                let next_pos = clamp_to_map(move_towards(
                    soul_pos,
                    dest,
                    per_tick(Fixed::from_int(speed)),
                ));
                if let Some(tr) = self.transform.get_mut(soul) {
                    tr.step_to(next_pos);
                }
                self.forget_walk(soul);
                if next_pos == dest
                    && let Some(l) = self.dazzle.projections.iter_mut().find(|l| l.soul == soul)
                {
                    l.launch_dest = None;
                }
                continue;
            }

            let left = self
                .modifiers
                .get(soul)
                .and_then(|m| {
                    m.active()
                        .find(|h| h.kind.effect_id() == EffectId::NOTHL_PROJECTION_SOUL)
                        .and_then(|h| h.ticks_left.get())
                })
                .unwrap_or(0);

            let leash_start = self.lv_int(soul, &data.leash_start, idx);
            let base_pull = self.lv_int(soul, &data.base_leash_pull, idx);
            let dist = dist_units(soul_pos, body_pos);
            if dist > leash_start {
                let over = dist - leash_start;
                let pull_per_sec = base_pull + over * 3 / 2;
                let pull_step = (pull_per_sec / (rules::TICKS_PER_SECOND as i32)).max(1);
                let pulled = clamp_to_map(point_along(
                    soul_pos,
                    body_pos,
                    rules::units(pull_step.min(dist)),
                ));
                if let Some(tr) = self.transform.get_mut(soul) {
                    tr.step_to(pulled);
                }
            }

            if left == 1 {
                let return_ticks = self.lv_ticks(soul, &data.soul_return_time, idx).max(1) as i32;
                if soul_pos == body_pos {
                    self.finish_nothl_projection(soul, true);
                } else if let Some(l) = self.dazzle.projections.iter_mut().find(|l| l.soul == soul)
                {
                    l.phase_code = return_ticks;
                    self.extend_nothl_modifiers(soul, body, (return_ticks as u32) + 2);
                }
            }
        }
    }
}

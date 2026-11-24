//! Dazzle's abilities: Poison Touch, Shallow Grave, Shadow Wave, Through the Realm
//! (Aghanim's Shard), Weave (`dazzle_innate_weave` innate), and Nothl Projection /
//! End Projection.

use bota_core::heroes::dazzle::NOTHL_PROJECTION_BODY_UNIT;
use bota_core::heroes::dazzle::data::{
    DAZZLE_INNATE_WEAVE, DAZZLE_NOTHL_PROJECTION, DAZZLE_POISON_TOUCH, DAZZLE_SHADOW_WAVE,
    DAZZLE_SHALLOW_GRAVE,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind, StatDelta, clamp_to_map, isqrt64, kind_def,
    move_towards, per_tick, point_along, rules,
};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{
    CooldownAdjust, Entity, Hit, InstantAttackSpec, Landed, Modifier, RemovalReason, World,
};

const POISON_TOUCH_HEX_MOVESPEED: i32 = 140;
/// Bounded DoS cap on concurrent Nothl Projections across a match.
pub const MAX_NOTHL_PROJECTIONS: usize = 16;

/// Active Nothl Projection link between Dazzle's invulnerable soul (`soul`) and his attackable
/// physical body (`body`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NothlProjectionLink {
    pub soul: Entity,
    pub body: Entity,
    pub started_tick: u32,
    /// `0` = active projection, `> 0` = soul returning to body (`ticks_left`),
    /// `< 0` = body pulling toward soul at `-phase_code` speed per tick (Fixed raw).
    pub phase_code: i32,
}

state_hash!(NothlProjectionLink {
    soul,
    body,
    started_tick,
    phase_code
});

/// Match-scoped Dazzle runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DazzleState {
    pub projections: Vec<NothlProjectionLink>,
}

impl StateHash for DazzleState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.projections.is_empty() {
            return;
        }
        fnv.u8(0xc7);
        self.projections.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for DazzleState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            projections: vec![NothlProjectionLink {
                soul: crate::engine::Specimen::low(),
                body: crate::engine::Specimen::high(),
                started_tick: 30,
                phase_code: 0,
            }],
        }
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
        if let Some(soul_st) = self.stats.get(soul).copied()
            && let Some(body_st) = self.stats.get_mut(body)
        {
            body_st.max_hp = soul_st.max_hp;
            body_st.armor = soul_st.armor;
            body_st.magic_resist_bp = soul_st.magic_resist_bp;
            body_st.restoration_bp = soul_st.restoration_bp;
        }
        if let Some(soul_hp) = self.health.get(soul).map(|h| h.hp)
            && let Some(body_h) = self.health.get_mut(body)
        {
            body_h.hp = soul_hp;
        }
    }

    fn heal_dazzle_target(&mut self, target: Entity, amount: i32) {
        if amount <= 0 {
            return;
        }
        let target = self.nothl_soul_of_body(target).unwrap_or(target);
        super::restoration::heal(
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
        let data = &DAZZLE_INNATE_WEAVE;
        let armor_tenths = (self.ab_val(caster, data, "armor_change", 0).0 / 100) as i16;
        let dur_ticks = self.ab_ticks(caster, data, "duration", 0);
        let ally = self.team.get(caster) == self.team.get(target);
        if !ally && self.is_debuff_immune(target) {
            return;
        }
        let signed_armor = if ally { armor_tenths } else { -armor_tenths };
        self.add_modifier_stacks(
            target,
            Some(caster),
            Some(Inflictor::Ability(AbilityId::INNATE_WEAVE)),
            EffectId::INNATE_WEAVE_ARMOR,
            CoreDispel::Basic,
            1,
            255,
            StatDelta {
                armor_tenths: signed_armor,
                ..StatDelta::ZERO
            },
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
        let idx = level.min(3);
        let data = &DAZZLE_POISON_TOUCH;
        let range = data.cast_range.get(idx).copied().unwrap_or(600);
        let Some((primary, false)) =
            self.resolve_ability_unit_target(caster, ab, target, Some(range), false)
        else {
            return false;
        };
        if !self.foes(caster, primary) {
            return false;
        }
        let (Some(from), Some(to)) = (self.pos(caster), self.pos(primary)) else {
            return false;
        };

        let start_radius = self.ab_int(caster, data, "start_radius", idx);
        let end_radius = self.ab_int(caster, data, "end_radius", idx);
        let end_distance = self.ab_int(caster, data, "end_distance", idx);
        let max_targets = self.ab_int(caster, data, "targets", idx).max(1) as usize;
        let dps = self.ab_int(caster, data, "damage", idx);
        let slow = self.ab_int(caster, data, "slow", idx) as i16;
        let speed = self.ab_int(caster, data, "projectile_speed", idx).max(1);
        let dur = self.ab_ticks(caster, data, "duration", idx);
        let undispellable = self.ab_int(caster, data, "undispellable", idx) > 0;
        let dispel = if undispellable {
            CoreDispel::No
        } else {
            CoreDispel::Basic
        };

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

        let mod_kind = ModifierKind::Periodic {
            effect: EffectId::POISON_TOUCH,
            dispel,
            interval_ticks: rules::TICKS_PER_SECOND as u16,
            amount: dps,
            kind: DamageKind::Physical,
            is_heal: false,
            lethal: true,
            since: self.tick,
            delta: StatDelta {
                move_speed_pct: slow,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };

        for victim in targets {
            self.spawn_spell_projectile(
                caster,
                victim,
                ab,
                speed,
                true,
                dps,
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
        self.apply_dazzle_weave(caster, victim);
        if self.is_in_nothl_projection(caster) && !self.is_debuff_immune(victim) {
            let np_lvl = self
                .carried_level(caster, AbilityId::NOTHL_PROJECTION)
                .max(1);
            let np_idx = usize::from(np_lvl - 1).min(2);
            let hex_ticks =
                self.ab_ticks(caster, &DAZZLE_NOTHL_PROJECTION, "poison_touch_hex", np_idx);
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
        let idx = usize::from(lvl.max(1) - 1).min(3);
        let base_slow = self.ab_int(atk, &DAZZLE_POISON_TOUCH, "slow", idx) as i16;
        let bonus_slow_milli = self
            .ab_val(atk, &DAZZLE_POISON_TOUCH, "bonus_slow", idx)
            .0
            .min(-1000);
        let mut refreshed = false;
        if let Some(mods) = self.modifiers.get_mut(def) {
            for h in &mut mods.0 {
                if h.ticks_left != Some(0)
                    && h.source == Some(atk)
                    && let ModifierKind::Periodic {
                        effect: EffectId::POISON_TOUCH,
                        ref mut delta,
                        ..
                    } = h.kind
                {
                    h.ticks_left = h.ticks_total;
                    let acc_milli = h
                        .cached_radius
                        .unwrap_or(0)
                        .saturating_add(bonus_slow_milli);
                    h.cached_radius = Some(acc_milli);
                    let total_bonus_pct = (acc_milli / 1000) as i16;
                    delta.move_speed_pct = base_slow.saturating_add(total_bonus_pct).max(-100);
                    refreshed = true;
                }
            }
        }
        if refreshed {
            self.refresh_stats_of(def);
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
        let idx = level.min(3);
        let data = &DAZZLE_SHALLOW_GRAVE;
        let range = data.cast_range.first().copied().unwrap_or(900);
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

        let dur = self.ab_ticks(caster, data, "duration", idx);
        let heal_amp_per_10 = self.ab_int(caster, data, "heal_amplify", idx);
        let missing_tens = self.missing_hp_tens(on);
        let init_heal_amp = (missing_tens * heal_amp_per_10) as i16;
        let projected_at_cast = i32::from(self.is_in_nothl_projection(caster));

        let mut grave = Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SHALLOW_GRAVE,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    heal_amp_pct: init_heal_amp,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(caster),
            Some(Inflictor::Ability(AbilityId::SHALLOW_GRAVE)),
            Some(dur),
        );
        grave.cached_radius = Some(projected_at_cast);
        self.put_modifier(on, grave);
        self.apply_dazzle_weave(caster, on);
        self.refresh_stats_of(on);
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
        let empower = removed.cached_radius.unwrap_or(0) > 0 || self.is_in_nothl_projection(caster);
        if !empower {
            return;
        }
        let np_lvl = self.carried_level(caster, AbilityId::NOTHL_PROJECTION);
        if np_lvl == 0 {
            return;
        }
        let np_idx = usize::from(np_lvl - 1).min(2);
        let end_heal = self.ab_int(
            caster,
            &DAZZLE_NOTHL_PROJECTION,
            "shallow_grave_heal",
            np_idx,
        );
        if end_heal > 0 {
            self.heal_dazzle_target(unit, end_heal);
        }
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
        let missing_pct = ((max_hp - hp).max(0) * 100 / max_hp).clamp(0, 100);
        missing_pct / 10
    }

    /// E — Shadow Wave: arcs between allies (and enemies with Aghanim's Scepter), healing allies
    /// and dealing Physical damage around each bounced unit (piercing Debuff Immunity).
    pub(crate) fn cast_shadow_wave(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let Target::Unit(id) = target else {
            return None;
        };
        let on = self.of_wire(id)?;
        if !self.alive(caster) || !self.alive(on) || !self.can_see_of(caster, on) {
            return None;
        }
        let has_scepter = self.has_scepter(caster);
        let same_team = self.team.get(on) == self.team.get(caster);
        if !same_team && !has_scepter {
            return None;
        }
        let kind = self.kind.get(on).copied()?;
        if !bota_core::TargetFilter::HEROES_AND_BASIC.takes(kind, true) {
            return None;
        }

        let idx = level.min(3);
        let data = &DAZZLE_SHADOW_WAVE;
        let range = self.ab_int(caster, data, "AbilityCastRange", idx);
        if caster != on
            && !self.within_reach(
                caster,
                on,
                rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
            )
        {
            return None;
        }

        let bounce_radius = self.ab_aoe(caster, data, "bounce_radius", idx);
        let damage_radius = self.ab_int(caster, data, "damage_radius", idx);
        let max_other_targets = self.ab_int(caster, data, "max_targets", idx).max(1) as usize;
        let amount = self.ab_int(caster, data, "damage", idx);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Physical);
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
                            bota_core::TargetFilter::HEROES_AND_BASIC.takes(k, true)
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

        let mut healed_allies: Vec<Entity> = Vec::new();
        for &unit in &chain {
            let is_ally = self.team.get(unit) == self.team.get(caster);
            let Some(unit_pos) = self.pos(unit) else {
                continue;
            };
            if is_ally {
                let canonical = self.nothl_soul_of_body(unit).unwrap_or(unit);
                if !healed_allies.contains(&canonical) {
                    healed_allies.push(canonical);
                    self.heal_dazzle_target(canonical, amount);
                    self.apply_dazzle_weave(caster, canonical);
                }
                let enemies = self.enemies_in_radius(caster, unit_pos, damage_radius, true);
                for enemy in enemies {
                    self.hits.push_back(
                        Hit::spell(
                            Some(caster),
                            Some(Inflictor::Ability(AbilityId::SHADOW_WAVE)),
                            enemy,
                            amount,
                            DamageKind::Physical,
                            amp,
                        )
                        .with_pierces_immunity(true),
                    );
                    self.apply_dazzle_weave(caster, enemy);
                }
            } else {
                // Scepter enemy bounce: damages the enemy, heals nearby allies not already healed by the chain, and performs an instant attack.
                self.hits.push_back(
                    Hit::spell(
                        Some(caster),
                        Some(Inflictor::Ability(AbilityId::SHADOW_WAVE)),
                        unit,
                        amount,
                        DamageKind::Physical,
                        amp,
                    )
                    .with_pierces_immunity(true),
                );
                self.apply_dazzle_weave(caster, unit);
                let allies = self.allies_in_radius(caster, unit_pos, damage_radius, true);
                for ally in allies {
                    let canonical = self.nothl_soul_of_body(ally).unwrap_or(ally);
                    if !chain.contains(&canonical) && !healed_allies.contains(&canonical) {
                        healed_allies.push(canonical);
                        self.heal_dazzle_target(canonical, amount);
                        self.apply_dazzle_weave(caster, canonical);
                    }
                }
                self.perform_instant_attack(InstantAttackSpec {
                    attacker: caster,
                    target: unit,
                    damage_override: None,
                    damage_scale_bp: rules::NOMINAL_BP as u16,
                    bonus_flat_damage: 0,
                    proc_modifiers: true,
                    true_strike: false,
                    can_miss: true,
                    roll_damage: true,
                    projectile_speed: None,
                    spell_inflictor: None,
                    item_potency: None,
                    reveal_attacker: false,
                    is_dagger: false,
                    min_crit_pct: 0,
                    no_cleave: false,
                });
            }
        }

        if self.is_in_nothl_projection(caster) {
            let np_lvl = self
                .carried_level(caster, AbilityId::NOTHL_PROJECTION)
                .max(1);
            let np_idx = usize::from(np_lvl - 1).min(2);
            let cdr_pct = self
                .ab_int(caster, &DAZZLE_NOTHL_PROJECTION, "shadow_wave_cdr", np_idx)
                .clamp(0, 95);
            let base_cd = self.ability_cooldown(caster, AbilityId::SHADOW_WAVE, (idx + 1) as u8);
            let reduced_cd = base_cd * ((100 - cdr_pct) as u32) / 100;
            Some(CooldownAdjust::Set(reduced_cd))
        } else {
            Some(CooldownAdjust::None)
        }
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
            Target::None => return false,
        };
        if !self.alive(caster) || self.is_in_nothl_projection(caster) {
            return false;
        }
        let (Some(body_pos), Some(side)) = (self.pos(caster), self.team.get(caster).copied())
        else {
            return false;
        };
        let idx = level.min(2);
        let data = &DAZZLE_NOTHL_PROJECTION;
        let max_range = self.ab_int(caster, data, "AbilityCastRange", idx);
        let max_dur = self.ab_ticks(caster, data, "max_duration", idx);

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
            tr.pos = body_pos;
        }

        let soul_pos = clamp_to_map(move_towards(
            body_pos,
            clamp_to_map(aim),
            rules::units(max_range),
        ));
        if let Some(tr) = self.transform.get_mut(caster) {
            tr.pos = soul_pos;
        }

        self.put_modifier(
            caster,
            Modifier::new(
                ModifierKind::StatMod {
                    effect: EffectId::NOTHL_PROJECTION_SOUL,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::INVULNERABLE
                        .and(ModFlags::PHASED)
                        .and(ModFlags::FREE_PATHING),
                },
                Some(body),
                Some(Inflictor::Ability(AbilityId::NOTHL_PROJECTION)),
                Some(max_dur),
            ),
        );
        self.put_modifier(
            body,
            Modifier::new(
                ModifierKind::StatMod {
                    effect: EffectId::NOTHL_PROJECTION_BODY,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::STUNNED
                        .and(ModFlags::SILENCED)
                        .and(ModFlags::DISARMED)
                        .and(ModFlags::MUTED),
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
        });
        self.refresh_stats_of(caster);
        self.refresh_stats_of(body);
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
        let data = &DAZZLE_NOTHL_PROJECTION;
        let min_ticks = self.ab_ticks(caster, data, "min_duration", idx);
        if self.tick.saturating_sub(started) < min_ticks {
            return false;
        }
        let return_ticks = self.ab_ticks(caster, data, "soul_return_time", idx).max(1) as i32;
        let body = self.dazzle.projections[link_idx].body;
        if self.pos(caster) == self.pos(body) {
            self.finish_nothl_projection(caster, true);
        } else {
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
            .ab_int(
                caster,
                &DAZZLE_NOTHL_PROJECTION,
                "soul_return_min_speed",
                idx,
            )
            .max(500);
        let speed_per_tick = per_tick(Fixed::from_int(speed));
        let body = self.dazzle.projections[link_idx].body;
        if self
            .pos(caster)
            .zip(self.pos(body))
            .is_none_or(|(s, b)| s.within(b, speed_per_tick))
        {
            self.finish_nothl_projection(caster, false);
        } else {
            self.dazzle.projections[link_idx].phase_code = -speed_per_tick.raw.max(1);
            self.extend_nothl_modifiers(caster, body, 120);
        }
        true
    }

    fn extend_nothl_modifiers(&mut self, soul: Entity, body: Entity, min_ticks: u32) {
        for (u, ef) in [
            (soul, EffectId::NOTHL_PROJECTION_SOUL),
            (body, EffectId::NOTHL_PROJECTION_BODY),
        ] {
            if let Some(mods) = self.modifiers.get_mut(u) {
                for h in &mut mods.0 {
                    if h.kind.effect_id() == ef
                        && let Some(ref mut left) = h.ticks_left
                        && *left < min_ticks
                    {
                        *left = min_ticks;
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
        if return_to_body
            && let Some(b) = body
            && let Some(pos) = self.pos(b)
            && let Some(tr) = self.transform.get_mut(caster)
        {
            tr.pos = clamp_to_map(pos);
        }
        if let Some(b) = body
            && self.entities.contains(b)
        {
            self.despawn(b);
        }
        self.remove_modifiers_where(caster, RemovalReason::Replaced, |h| {
            matches!(
                h.kind.effect_id(),
                EffectId::NOTHL_PROJECTION_SOUL | EffectId::NOTHL_PROJECTION_BODY
            )
        });
        self.refresh_stats_of(caster);
    }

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
                self.remove_modifiers_where(link.soul, RemovalReason::Teardown, |h| {
                    matches!(
                        h.kind.effect_id(),
                        EffectId::NOTHL_PROJECTION_SOUL | EffectId::NOTHL_PROJECTION_BODY
                    )
                });
                self.refresh_stats_of(link.soul);
            }
            if link.body != entity && self.entities.contains(link.body) {
                self.despawn(link.body);
            }
        }
    }

    /// Mirrors damage felt by any active Nothl Projection physical body onto Dazzle (`soul`),
    /// and transfers fatal blows onto `soul` so killing the physical body kills Dazzle with full
    /// kill credit.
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
                if let (Some(bpos), Some(tr)) =
                    (self.pos(link.body), self.transform.get_mut(link.soul))
                {
                    tr.pos = bpos;
                }
                if let Some(sh) = self.health.get_mut(link.soul) {
                    sh.hp = Fixed::ZERO;
                }
                self.finish_nothl_projection(link.soul, true);
            } else if let Some(sh) = self.health.get_mut(link.soul) {
                sh.hp = body_hp;
            }
        }
    }

    /// Ticks Shallow Grave dynamic missing-HP heal amplification and Nothl Projection tether
    /// leash pull, soul glide return, and Through the Realm body pull.
    pub(crate) fn tick_dazzle(&mut self) {
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            if !self.alive(entity) {
                continue;
            }
            self.tick_shallow_grave_unit(entity);
        }
        self.recycle_entity_snapshot(entities);
        self.tick_nothl_projections();
    }

    fn tick_shallow_grave_unit(&mut self, unit: Entity) {
        let Some(caster) = self.modifiers.get(unit).and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::SHALLOW_GRAVE)
                .and_then(|h| h.source)
        }) else {
            return;
        };

        let heal_amp_per_10 = {
            let lvl = self.carried_level(caster, AbilityId::SHALLOW_GRAVE).max(1);
            let idx = usize::from(lvl - 1).min(3);
            self.ab_int(caster, &DAZZLE_SHALLOW_GRAVE, "heal_amplify", idx)
        };
        let new_amp = (self.missing_hp_tens(unit) * heal_amp_per_10) as i16;
        if let Some(mods) = self.modifiers.get_mut(unit)
            && let Some(h) = mods
                .0
                .iter_mut()
                .find(|h| h.kind.effect_id() == EffectId::SHALLOW_GRAVE)
            && let ModifierKind::StatMod { ref mut delta, .. } = h.kind
        {
            delta.heal_amp_pct = new_amp;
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
                    tr.pos = next_pos;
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
                // Through the Realm: pulling body smoothly at `500` speed toward the soul.
                let step = Fixed {
                    raw: (-link.phase_code).max(1),
                };
                let next_body_pos = clamp_to_map(move_towards(body_pos, soul_pos, step));
                if let Some(tr) = self.transform.get_mut(body) {
                    tr.pos = next_body_pos;
                }
                if next_body_pos == soul_pos {
                    self.finish_nothl_projection(soul, false);
                }
                continue;
            }

            // Active projection: check natural expiration or leash pull.
            let left = self
                .modifiers
                .get(soul)
                .and_then(|m| {
                    m.active()
                        .find(|h| h.kind.effect_id() == EffectId::NOTHL_PROJECTION_SOUL)
                        .and_then(|h| h.ticks_left)
                })
                .unwrap_or(0);

            let lvl = self.carried_level(soul, AbilityId::NOTHL_PROJECTION).max(1);
            let idx = usize::from(lvl - 1).min(2);
            let data = &DAZZLE_NOTHL_PROJECTION;
            let leash_start = self.ab_int(soul, data, "leash_start", idx);
            let base_pull = self.ab_int(soul, data, "base_leash_pull", idx);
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
                    tr.pos = pulled;
                }
            }

            if left == 1 {
                let return_ticks = self.ab_ticks(soul, data, "soul_return_time", idx).max(1) as i32;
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

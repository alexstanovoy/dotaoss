//! Spirit Breaker's abilities: Charge of Darkness, Bulldoze, Greater Bash,
//! Planar Pocket (Aghanim's Shard), Empowering Haste (`spirit_breaker_bull_rush` innate),
//! and Nether Strike.

use bota_core::heroes::spirit_breaker::data::{
    SPIRIT_BREAKER_NETHER_STRIKE, SPIRIT_BREAKER_PLANAR_POCKET,
};
use bota_core::{
    BarrierKind, Dispel as CoreDispel, ModFlags, ModifierKind, Odds, StatDelta, clamp_to_map,
    facing_towards, isqrt64, kind_def, move_towards, per_tick, point_along, rules,
};
use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, Inflictor, RelocationCause, Target, UnitKind, Vec2,
};

use crate::game::specialist::AttackPrd;
use crate::game::{
    ContactClock, CooldownAdjust, Entity, Hit, MAX_CONTACT_SOURCES, Modifier, RemovalReason,
    UnitOrder, World, wire_id,
};
use bota_core::heroes::spirit_breaker::data::{
    SPIRIT_BREAKER_BULL_RUSH_V, SPIRIT_BREAKER_BULLDOZE_V, SPIRIT_BREAKER_CHARGE_OF_DARKNESS_V,
    SPIRIT_BREAKER_GREATER_BASH_V, SPIRIT_BREAKER_NETHER_STRIKE_V, SPIRIT_BREAKER_PLANAR_POCKET_V,
};

const GREATER_BASH_PRD_PLACE: usize = 14;
const CHARGE_ARRIVAL_RADIUS: i32 = 150;
const CHARGE_RETARGET_RADIUS: i32 = 4_000;
const GREATER_BASH_KNOCKBACK_TICKS: u32 = 15;
const NETHER_STRIKE_OFFSET: i32 = 64;

#[inline]
fn dist_units(a: Vec2, b: Vec2) -> i32 {
    (isqrt64(a.distance_squared(b)) >> Fixed::FRAC_BITS) as i32
}

impl World {
    pub(crate) fn is_charging_of_darkness(&self, unit: Entity) -> bool {
        self.has_sb_effect(unit, EffectId::CHARGE_OF_DARKNESS)
    }

    fn has_sb_effect(&self, unit: Entity, effect: EffectId) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == effect))
    }

    /// Q — Charge of Darkness: fixes sight on an enemy unit anywhere on the map and charges
    /// through all obstacles, bashing enemies along the path and stunning the target on arrival.
    /// Cooldown stays 0 while charging and starts when the charge ends or cancels.
    pub(crate) fn cast_charge_of_darkness(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let ab = AbilityId::CHARGE_OF_DARKNESS;
        let Some((on, false)) =
            self.resolve_ability_unit_target(caster, ab, target, Some(25_000), false)
        else {
            return None;
        };
        if !self.foes(caster, on) || self.structure(on) {
            return None;
        }
        self.end_charge_of_darkness(caster);

        let data = &SPIRIT_BREAKER_CHARGE_OF_DARKNESS_V;
        let max_bonus = self.lv_int(caster, &data.movement_speed, level);
        let min_pct = self.lv_int(caster, &data.min_movespeed_bonus_pct, level);
        let init_bonus = (max_bonus * min_pct / 100) as i16;

        // Pre-bump active Empowering Haste (`BULL_RUSH`) durations by +1 tick so `tick_modifiers`
        // (which runs before `tick_spirit_breaker`) never expires a 1-tick buff during Charge.
        if let Some(mods) = self.modifiers.get_mut(caster) {
            for h in &mut mods.0 {
                if h.kind.effect_id() == EffectId::BULL_RUSH
                    && h.ticks_left.is_some_and(|left| left > 0)
                {
                    h.prolong(1);
                }
            }
        }

        let charge_mod = Modifier::new(
            ModifierKind::stat_mod(
                EffectId::CHARGE_OF_DARKNESS,
                StatDelta {
                    move_speed: init_bonus,
                    ..StatDelta::ZERO
                },
                ModFlags::FREE_PATHING.and(ModFlags::UNBOUNDED_SPEED),
            ),
            Some(on),
            Some(Inflictor::Ability(ab)),
            None,
        );
        let charge_mod = charge_mod.with_cached_radius(Some(self.tick as i32));
        self.put_modifier(caster, charge_mod);

        self.put_modifier(
            on,
            Modifier::new(
                ModifierKind::state(EffectId::CHARGE_OF_DARKNESS_TARGET, ModFlags::NONE),
                Some(caster),
                Some(Inflictor::Ability(ab)),
                None,
            ),
        );

        if let Some(orders) = self.orders.get_mut(caster) {
            orders.current = UnitOrder::Idle;
            orders.pending = None;
        }
        if let Some(pos) = self.pos(on)
            && let Some(side) = self.team.get(caster).copied()
        {
            let vis_rad = self.lv_aoe(caster, &data.vision_radius, level);
            let vis_ticks = self.lv_ticks(caster, &data.vision_duration, level).max(2);
            self.add_fow_viewer(side, pos, vis_rad, vis_ticks);
        }
        self.ensure_stats(caster);
        self.ensure_stats(on);
        Some(CooldownAdjust::Set(0))
    }

    pub(crate) fn end_charge_of_darkness(&mut self, caster: Entity) {
        let prev_target = self.modifiers.get(caster).and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::CHARGE_OF_DARKNESS)
                .and_then(|h| h.source)
        });
        let removed = self.remove_modifiers_where(caster, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == EffectId::CHARGE_OF_DARKNESS
        });
        if removed > 0 {
            if let Some(mods) = self.modifiers.get_mut(caster) {
                for h in &mut mods.0 {
                    if h.kind.effect_id() == EffectId::BULL_RUSH
                        && let Some(ref mut left) = h.ticks_left
                        && *left > 1
                    {
                        *left -= 1;
                    }
                }
            }
            let lvl = self.carried_level(caster, AbilityId::CHARGE_OF_DARKNESS);
            if lvl > 0 {
                let cd = self.ability_cooldown(caster, AbilityId::CHARGE_OF_DARKNESS, lvl);
                if let Some(book) = self.abilities.get_mut(caster)
                    && let Some(slot) = book
                        .slots
                        .iter_mut()
                        .find(|s| s.id == AbilityId::CHARGE_OF_DARKNESS)
                {
                    slot.cooldown = cd;
                }
            }
            if let Some(t) = prev_target
                && let Some(pos) = self.pos(t)
                && let Some(side) = self.team.get(caster).copied()
            {
                let idx = usize::from(lvl.max(1) - 1);
                let data = &SPIRIT_BREAKER_CHARGE_OF_DARKNESS_V;
                let vis_rad = self.lv_aoe(caster, &data.vision_radius, idx);
                let vis_ticks = self.lv_ticks(caster, &data.vision_duration, idx).max(1);
                self.add_fow_viewer(side, pos, vis_rad, vis_ticks);
            }
        }
        if let Some(t) = prev_target
            && self.entities.contains(t)
        {
            self.remove_stat_modifiers_where(t, RemovalReason::Replaced, |h| {
                h.kind.effect_id() == EffectId::CHARGE_OF_DARKNESS_TARGET
                    && h.source == Some(caster)
            });
        }
        self.ensure_stats(caster);
    }

    /// Retargets any active Charge of Darkness aimed at `fallen` to the nearest living enemy unit
    /// within 4000u of `fallen`, or ends the charge if none exists.
    pub(crate) fn retarget_charge_on_death(&mut self, fallen: Entity) {
        let Some(fallen_pos) = self.pos(fallen) else {
            return;
        };
        let chargers: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&u| {
                self.modifiers.get(u).is_some_and(|m| {
                    m.active().any(|h| {
                        h.kind.effect_id() == EffectId::CHARGE_OF_DARKNESS
                            && h.source == Some(fallen)
                    })
                })
            })
            .collect();
        for sb in chargers {
            let next_target = self
                .enemy_area_targets(
                    sb,
                    fallen_pos,
                    crate::game::Radius::aoe(CHARGE_RETARGET_RADIUS),
                    true,
                )
                .into_iter()
                .filter(|&e| e != fallen && self.alive(e))
                .min_by_key(|&e| {
                    self.pos(e)
                        .map_or(i64::MAX, |p| p.distance_squared(fallen_pos))
                });
            if let Some(new_t) = next_target {
                if let Some(mods) = self.modifiers.get_mut(sb)
                    && let Some(h) = mods
                        .0
                        .iter_mut()
                        .find(|h| h.kind.effect_id() == EffectId::CHARGE_OF_DARKNESS)
                {
                    h.source = Some(new_t);
                }
                self.put_modifier(
                    new_t,
                    Modifier::new(
                        ModifierKind::state(EffectId::CHARGE_OF_DARKNESS_TARGET, ModFlags::NONE),
                        Some(sb),
                        Some(Inflictor::Ability(AbilityId::CHARGE_OF_DARKNESS)),
                        None,
                    ),
                );
                if let Some(pos) = self.pos(new_t)
                    && let Some(side) = self.team.get(sb).copied()
                {
                    let lvl = self.carried_level(sb, AbilityId::CHARGE_OF_DARKNESS).max(1);
                    let idx = usize::from(lvl - 1);
                    let data = &SPIRIT_BREAKER_CHARGE_OF_DARKNESS_V;
                    let vis_rad = self.lv_aoe(sb, &data.vision_radius, idx);
                    let vis_ticks = self.lv_ticks(sb, &data.vision_duration, idx).max(2);
                    self.add_fow_viewer(side, pos, vis_rad, vis_ticks);
                }
                self.ensure_stats(new_t);
            } else {
                self.end_charge_of_darkness(sb);
            }
        }
    }

    pub(crate) fn teardown_spirit_breaker(&mut self, entity: Entity, full: bool) {
        self.end_charge_of_darkness(entity);
        let live: Vec<Entity> = self.entities.iter().collect();
        for other in live {
            if full {
                let charging_entity = self.modifiers.get(other).is_some_and(|m| {
                    m.active().any(|h| {
                        h.kind.effect_id() == EffectId::CHARGE_OF_DARKNESS
                            && h.source == Some(entity)
                    })
                });
                if charging_entity {
                    self.end_charge_of_darkness(other);
                }
            }
            let removed = self.remove_modifiers_where(other, RemovalReason::Teardown, |h| {
                h.source == Some(entity)
                    && matches!(
                        h.kind.effect_id(),
                        EffectId::CHARGE_OF_DARKNESS_TARGET
                            | EffectId::PLANAR_POCKET
                            | EffectId::PLANAR_POCKET_AURA
                    )
            });
            if removed > 0 {
                self.ensure_stats(other);
            }
        }
    }

    /// W — Bulldoze: grants bonus movement speed, status resistance, and (with L20 talent)
    /// an all-damage barrier without interrupting Charge of Darkness.
    pub(crate) fn cast_bulldoze(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let data = &SPIRIT_BREAKER_BULLDOZE_V;
        let ms_pct = self.lv_int(caster, &data.movement_speed, level) as i16;
        let sr_pct = self.lv_int(caster, &data.status_resistance, level) as i16;
        let dur = self.lv_ticks(caster, &data.duration, level);
        let barrier = self.lv_int(caster, &data.damage_barrier, level);

        self.apply_ability_mod(
            caster,
            ModifierKind::stat_mod(
                EffectId::BULLDOZE,
                StatDelta {
                    move_speed_pct: ms_pct,
                    status_resist_pct: sr_pct,
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            ),
            Some(caster),
            AbilityId::BULLDOZE,
            Some(dur),
        );

        if barrier > 0 {
            self.apply_ability_mod(
                caster,
                ModifierKind::Barrier {
                    effect: EffectId::BULLDOZE_BARRIER,
                    dispel: CoreDispel::Basic,
                    kind: BarrierKind::All,
                    remaining: barrier,
                },
                Some(caster),
                AbilityId::BULLDOZE,
                Some(dur),
            );
        }
        self.ensure_stats(caster);
        true
    }

    /// E — Greater Bash passive attack proc (17% PRD chance, 1.2s cooldown, breakable).
    pub(crate) fn on_attack_landed_greater_bash(&mut self, atk: Entity, def: Entity) {
        if !self.alive(atk)
            || !self.alive(def)
            || self.broken(atk)
            || self.wears_illusion(atk)
            || !self.proc_target(atk, def)
        {
            return;
        }
        let lvl = self.carried_level(atk, AbilityId::GREATER_BASH);
        if lvl == 0 {
            return;
        }
        let cooled = self.abilities.get(atk).is_none_or(|b| {
            b.slots
                .iter()
                .find(|s| s.id == AbilityId::GREATER_BASH)
                .is_none_or(|s| s.cooldown == 0)
        });
        if !cooled {
            return;
        }
        let idx = usize::from(lvl - 1);
        let data = &SPIRIT_BREAKER_GREATER_BASH_V;
        let chance = self.lv_int(atk, &data.chance_pct, idx).clamp(0, 100) as u8;
        if !self.roll_attack_prd(
            atk,
            def,
            AttackPrd::Crit(GREATER_BASH_PRD_PLACE, 241),
            Odds::percent(chance),
        ) {
            return;
        }
        let cd_ticks = self.lv_ticks(atk, &data.ability_cooldown, idx);
        let cd = self.cooldown_after_rate(atk, cd_ticks);
        if let Some(book) = self.abilities.get_mut(atk)
            && let Some(slot) = book
                .slots
                .iter_mut()
                .find(|s| s.id == AbilityId::GREATER_BASH)
        {
            slot.cooldown = cd;
        }
        self.apply_greater_bash(atk, def, lvl, 1);
    }

    /// Applies Greater Bash damage (% of movement speed, Magical, pierces Debuff Immunity),
    /// knockback, stun, bonus self movement speed, and Empowering Haste (`BULL_RUSH`).
    pub(crate) fn apply_greater_bash(
        &mut self,
        caster: Entity,
        target: Entity,
        gb_lvl: u8,
        knockback_mult: i32,
    ) {
        if !self.alive(caster) || !self.alive(target) {
            return;
        }
        let idx = usize::from(gb_lvl.saturating_sub(1));
        let data = &SPIRIT_BREAKER_GREATER_BASH_V;
        let ms = self
            .stats
            .get(caster)
            .map_or(295, |s| s.move_speed.to_int());
        let dmg_pct = self.lv(caster, &data.damage, idx);
        let dmg = (ms * dmg_pct.0 / 100_000).max(0);
        let stun_ticks = self.lv_ticks(caster, &data.duration, idx).max(1);
        let raw_kb = self.lv_int(caster, &data.knockback_distance, idx) * knockback_mult.max(1);
        let kb_dist = self.scale_knockback_distance(caster, target, raw_kb).max(0);
        let speed_pct = self.lv_int(caster, &data.bonus_movespeed_pct, idx) as i16;
        let speed_ticks = self.lv_ticks(caster, &data.movespeed_duration, idx);

        let kb_mod = Modifier::new(
            ModifierKind::state(EffectId::GREATER_BASH_KNOCKBACK, ModFlags::STUNNED),
            Some(caster),
            Some(Inflictor::Ability(AbilityId::GREATER_BASH)),
            Some(stun_ticks),
        );
        let kb_mod = kb_mod.with_cached_radius(Some(kb_dist));
        self.put_modifier(target, kb_mod);

        if dmg > 0 {
            let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
            let hit = Hit::spell(
                Some(caster),
                Some(Inflictor::Ability(AbilityId::GREATER_BASH)),
                target,
                dmg,
                DamageKind::Magical,
                amp,
            )
            .with_pierces_immunity(true);
            self.hits.push_back(hit);
        }

        if speed_pct > 0 && speed_ticks > 0 {
            self.apply_ability_mod(
                caster,
                ModifierKind::stat_mod(
                    EffectId::GREATER_BASH_SPEED,
                    StatDelta {
                        move_speed_pct: speed_pct,
                        ..StatDelta::ZERO
                    },
                    ModFlags::NONE,
                ),
                Some(caster),
                AbilityId::GREATER_BASH,
                Some(speed_ticks),
            );
        }

        self.ensure_stats(target);
        self.ensure_stats(caster);
    }

    /// Innate Empowering Haste (`spirit_breaker_bull_rush`): grants stackable unbounded bonus
    /// movement speed whenever Spirit Breaker stuns an enemy (paused during Charge of Darkness).
    pub(super) fn on_spirit_breaker_stun(&mut self, caster: Entity, target: Entity) {
        if !self.alive(caster)
            || self.broken(caster)
            || self.wears_illusion(caster)
            || !self.has_ability_or_innate(caster, AbilityId::BULL_RUSH)
        {
            return;
        }
        let data = &SPIRIT_BREAKER_BULL_RUSH_V;
        let is_hero = self.kind.get(target) == Some(&UnitKind::Hero);
        let (pct, mut dur) = if is_hero {
            (
                self.lv_int(caster, &data.hero_movespeed_percent, 0) as i16,
                self.lv_ticks(caster, &data.hero_duration, 0),
            )
        } else {
            (
                self.lv_int(caster, &data.creep_movespeed_percent, 0) as i16,
                self.lv_ticks(caster, &data.creep_duration, 0),
            )
        };
        if pct > 0 && dur > 0 {
            if self.is_charging_of_darkness(caster) {
                dur = dur.saturating_add(1);
            }
            self.put_stat_modifier(
                caster,
                Modifier::new(
                    ModifierKind::StatMod {
                        effect: EffectId::BULL_RUSH,
                        stackable: true,
                        delta: StatDelta {
                            move_speed_pct: pct,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::UNBOUNDED_SPEED,
                    },
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::BULL_RUSH)),
                    Some(dur),
                ),
            );
        }
    }

    /// D (Aghanim's Shard) — Planar Pocket: grants Spirit Breaker +50% magic resistance and
    /// redirects enemy hero unit-targeted spells cast on the pocketed hero onto Spirit Breaker.
    pub(crate) fn cast_planar_pocket(
        &mut self,
        caster: Entity,
        _level: usize,
        target: Target,
    ) -> bool {
        let range = SPIRIT_BREAKER_PLANAR_POCKET
            .cast_range
            .first()
            .copied()
            .unwrap_or(700);
        let Some(uc) =
            self.validate_unit_cast(caster, AbilityId::PLANAR_POCKET, target, Some(range), false)
        else {
            return false;
        };
        let on = uc.target;
        let own = self.team.get(on) == Some(&uc.side);
        if on == caster || (!own && self.blocks_instant_effect(on, false)) {
            return false;
        }
        let dur = self.lv_ticks(caster, &SPIRIT_BREAKER_PLANAR_POCKET_V.duration, 0);
        let mr_pct =
            self.lv_int(caster, &SPIRIT_BREAKER_PLANAR_POCKET_V.magic_resistance, 0) as i16;

        self.put_modifier(
            caster,
            Modifier::new(
                ModifierKind::stat_mod(
                    EffectId::PLANAR_POCKET,
                    StatDelta {
                        magic_resist_pct: mr_pct,
                        ..StatDelta::ZERO
                    },
                    ModFlags::NONE,
                ),
                Some(on),
                Some(Inflictor::Ability(AbilityId::PLANAR_POCKET)),
                Some(dur),
            ),
        );
        self.put_modifier(
            on,
            Modifier::new(
                ModifierKind::state(EffectId::PLANAR_POCKET_AURA, ModFlags::NONE),
                Some(caster),
                Some(Inflictor::Ability(AbilityId::PLANAR_POCKET)),
                Some(dur),
            ),
        );
        self.ensure_stats(caster);
        self.ensure_stats(on);
        true
    }

    /// Returns the enemy Spirit Breaker holding an active Planar Pocket on `orig` within break range.
    fn planar_pocket_receiver(&self, enemy_caster: Entity, orig: Entity) -> Option<Entity> {
        for sb in self.entities.iter() {
            if sb == orig || !self.alive(sb) || !self.foes(enemy_caster, sb) {
                continue;
            }
            let has_pocket_on_orig = self.modifiers.get(sb).is_some_and(|m| {
                m.active().any(|h| {
                    h.kind.effect_id() == EffectId::PLANAR_POCKET && h.source == Some(orig)
                })
            }) && self.modifiers.get(orig).is_some_and(|m| {
                m.active().any(|h| {
                    h.kind.effect_id() == EffectId::PLANAR_POCKET_AURA && h.source == Some(sb)
                })
            });
            if !has_pocket_on_orig {
                continue;
            }
            let break_dist = self.lv_int(sb, &SPIRIT_BREAKER_PLANAR_POCKET_V.break_distance, 0);
            if self
                .pos(sb)
                .zip(self.pos(orig))
                .is_some_and(|(a, b)| a.within(b, rules::units(break_dist)))
            {
                return Some(sb);
            }
        }
        None
    }

    /// Checks if a unit-targeted spell cast by `enemy_caster` on `target` is redirected
    /// to a Spirit Breaker via an active Planar Pocket on `target`.
    pub(crate) fn redirect_planar_pocket(
        &self,
        enemy_caster: Entity,
        ability: AbilityId,
        target: Target,
    ) -> Option<Target> {
        if self.kind.get(enemy_caster) != Some(&UnitKind::Hero) {
            return None;
        }
        let Target::Unit(id) = target else {
            return None;
        };
        let orig = self.of_wire(id).filter(|&u| self.alive(u))?;
        let def = bota_core::ability_def(ability)?;
        let orig_kind = self.kind.get(orig).copied()?;
        let own = self.team.get(enemy_caster) == self.team.get(orig);
        if !def.targets.takes(orig_kind, own)
            || self.is_untargetable(orig)
            || !self.can_see_of(enemy_caster, orig)
            || self
                .stats
                .get(orig)
                .is_none_or(|s| s.out_of_world || s.invulnerable)
            || (!own && !self.spell_reaches(ability, orig))
        {
            return None;
        }
        let range = self.ability_cast_range(
            enemy_caster,
            ability,
            self.carried_level(enemy_caster, ability),
            own,
        );
        if range > 0
            && !self.within_reach(
                enemy_caster,
                orig,
                rules::units(self.reach_of(enemy_caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
            )
        {
            return None;
        }
        self.planar_pocket_receiver(enemy_caster, orig)
            .map(|sb| Target::Unit(wire_id(sb)))
    }

    /// Checks if a unit-targeted item used by `enemy_caster` on `target` is redirected
    /// to a Spirit Breaker via an active Planar Pocket on `target`.
    pub(crate) fn redirect_planar_pocket_item(
        &self,
        enemy_caster: Entity,
        def: &bota_core::ItemDef,
        target: Target,
    ) -> Option<Target> {
        if self.kind.get(enemy_caster) != Some(&UnitKind::Hero)
            || !def.behavior.has(bota_core::Behavior::UNIT_TARGET)
        {
            return None;
        }
        let Target::Unit(id) = target else {
            return None;
        };
        let orig = self.of_wire(id).filter(|&u| self.alive(u))?;
        if orig == enemy_caster
            || self.is_untargetable(orig)
            || !self.can_see_of(enemy_caster, orig)
            || self
                .stats
                .get(orig)
                .is_none_or(|s| s.out_of_world || s.invulnerable)
        {
            return None;
        }
        let own = self.team.get(enemy_caster) == self.team.get(orig);
        if own
            && !matches!(
                def.target_team,
                Some(bota_core::TargetTeam::Friendly | bota_core::TargetTeam::Both)
            )
        {
            return None;
        }
        let range = self.item_range_at(enemy_caster, def, orig);
        if range > 0
            && !self.within_reach(
                enemy_caster,
                orig,
                rules::units(self.reach_of(enemy_caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
            )
        {
            return None;
        }
        self.planar_pocket_receiver(enemy_caster, orig)
            .map(|sb| Target::Unit(wire_id(sb)))
    }

    /// R — Nether Strike: teleports to the opposite side of the target, delivers a Greater Bash
    /// with 2x (3x with Scepter) knockback distance, and deals bonus Magical damage piercing BKB.
    pub(crate) fn cast_nether_strike(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let ab = AbilityId::NETHER_STRIKE;
        let range = SPIRIT_BREAKER_NETHER_STRIKE
            .cast_range
            .first()
            .copied()
            .unwrap_or(700);
        let Some((on, false)) =
            self.resolve_ability_unit_target(caster, ab, target, Some(range), true)
        else {
            return false;
        };
        if !self.foes(caster, on) {
            return false;
        };
        let (Some(caster_pos), Some(target_pos)) = (self.pos(caster), self.pos(on)) else {
            return false;
        };
        self.end_charge_of_darkness(caster);

        let dist = dist_units(caster_pos, target_pos).max(1);
        let far_side = clamp_to_map(point_along(
            caster_pos,
            target_pos,
            rules::units(dist + NETHER_STRIKE_OFFSET),
        ));
        self.place_unit(caster, far_side, RelocationCause::Blink);
        if let Some(tr) = self.transform.get_mut(caster) {
            tr.facing = facing_towards(far_side, target_pos);
        }

        let idx = level.min(2);
        let kb_mult = self
            .lv_int(
                caster,
                &SPIRIT_BREAKER_GREATER_BASH_V.bonus_knockback_multiplier,
                0,
            )
            .max(2);
        let gb_lvl = self.carried_level(caster, AbilityId::GREATER_BASH);
        if gb_lvl > 0 {
            self.apply_greater_bash(caster, on, gb_lvl, kb_mult);
        }

        let bonus_dmg = self.lv_int(caster, &SPIRIT_BREAKER_NETHER_STRIKE_V.damage, idx);
        if bonus_dmg > 0 {
            let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
            let hit = Hit::spell(
                Some(caster),
                Some(Inflictor::Ability(ab)),
                on,
                bonus_dmg,
                DamageKind::Magical,
                amp,
            );
            self.hits.push_back(hit);
        }

        self.set_target(caster, on);
        if let Some(orders) = self.orders.get_mut(caster) {
            orders.current = UnitOrder::Attack {
                target: on,
                last_seen: target_pos,
            };
        }
        true
    }

    /// Ticks Charge of Darkness movement, pass-through/arrival Greater Bashes, Planar Pocket
    /// tether break distance, and Greater Bash knockback + Scepter cascading bashes.
    pub(crate) fn tick_spirit_breaker(&mut self) {
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            if !self.alive(entity) {
                continue;
            }
            self.tick_spirit_breaker_charge(entity);
            self.tick_planar_pocket(entity);
            self.tick_greater_bash_knockback(entity);
        }
        self.recycle_entity_snapshot(entities);
    }

    fn tick_spirit_breaker_charge(&mut self, caster: Entity) {
        let Some((target, start_tick)) = self.modifiers.get(caster).and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::CHARGE_OF_DARKNESS)
                .and_then(|h| {
                    Some((
                        h.source?,
                        self.modifiers.cached_radius(h).unwrap_or(0) as u32,
                    ))
                })
        }) else {
            return;
        };

        let cancelled_by_order = self.orders.get(caster).is_some_and(|o| {
            !matches!(o.current, UnitOrder::Idle)
                || o.pending.is_some_and(|p| match p {
                    crate::game::PendingCast::Ability { slot, .. } => {
                        let id = self.ability_in(caster, slot);
                        !matches!(
                            id,
                            AbilityId::CHARGE_OF_DARKNESS
                                | AbilityId::BULLDOZE
                                | AbilityId::PLANAR_POCKET
                        )
                    }
                    crate::game::PendingCast::Item { slot, .. } => self
                        .item_def_in(caster, usize::from(slot.0))
                        .is_none_or(|d| !d.behavior.has(bota_core::Behavior::IMMEDIATE)),
                })
        });

        if cancelled_by_order
            || self.held(caster)
            || self.rooted(caster)
            || self.leashed(caster)
            || self.feared(caster)
            || self.taunted(caster)
            || self.hexed(caster)
            || self.is_cycloned(caster)
            || self.is_out_of_world(caster)
        {
            self.end_charge_of_darkness(caster);
            return;
        }

        if !self.alive(target) {
            self.retarget_charge_on_death(target);
            return;
        }

        let idx = self.update_charge_speed(caster, start_tick);
        self.advance_charge_of_darkness(caster, target, idx);
    }

    fn update_charge_speed(&mut self, caster: Entity, start_tick: u32) -> usize {
        // Pause Empowering Haste (`BULL_RUSH`) durations during Charge of Darkness.
        if let Some(mods) = self.modifiers.get_mut(caster) {
            for h in &mut mods.0 {
                if h.kind.effect_id() == EffectId::BULL_RUSH
                    && h.ticks_left.is_some_and(|left| left > 0)
                {
                    h.prolong(1);
                }
            }
        }

        let lvl = self
            .carried_level(caster, AbilityId::CHARGE_OF_DARKNESS)
            .max(1);
        let idx = usize::from(lvl - 1);
        let data = &SPIRIT_BREAKER_CHARGE_OF_DARKNESS_V;
        let max_bonus = self.lv_int(caster, &data.movement_speed, idx);
        let min_pct = self.lv_int(caster, &data.min_movespeed_bonus_pct, idx);
        let windup_ticks = self.lv_ticks(caster, &data.windup_time, idx).max(1);
        let elapsed = self.tick.saturating_sub(start_tick).min(windup_ticks) as i32;
        let cur_pct = min_pct + (100 - min_pct) * elapsed / (windup_ticks as i32);
        let cur_bonus = (max_bonus * cur_pct / 100) as i16;

        if let Some(mods) = self.modifiers.get_mut(caster)
            && let Some(h) = mods
                .0
                .iter_mut()
                .find(|h| h.kind.effect_id() == EffectId::CHARGE_OF_DARKNESS)
            && let ModifierKind::StatMod { ref mut delta, .. } = h.kind
        {
            delta.move_speed = cur_bonus;
        }
        self.ensure_stats(caster);
        idx
    }

    fn advance_charge_of_darkness(&mut self, caster: Entity, target: Entity, idx: usize) {
        let data = &SPIRIT_BREAKER_CHARGE_OF_DARKNESS_V;
        let (Some(from), Some(to)) = (self.pos(caster), self.pos(target)) else {
            self.end_charge_of_darkness(caster);
            return;
        };
        if !self.is_out_of_world(target)
            && let Some(side) = self.team.get(caster).copied()
        {
            let vis_rad = self.lv_aoe(caster, &data.vision_radius, idx);
            self.add_fow_viewer(side, to, vis_rad, 2);
        }
        let ms = self
            .stats
            .get(caster)
            .map_or(Fixed::from_int(550), |s| s.move_speed);
        let step = per_tick(ms);
        let new_pos = clamp_to_map(move_towards(from, to, step));
        if let Some(tr) = self.transform.get_mut(caster) {
            tr.step_to(new_pos);
            if new_pos != to {
                tr.facing = facing_towards(from, to);
            }
        }

        // Pass-through Greater Bash on enemies within bash_radius (275, AoE-widened).
        let gb_lvl = self.carried_level(caster, AbilityId::GREATER_BASH);
        if gb_lvl > 0 {
            let bash_radius = self.lv_int(caster, &data.bash_radius, idx);
            let near = self.enemy_area_targets(
                caster,
                new_pos,
                crate::game::Radius::aoe(bash_radius),
                true,
            );
            for enemy in near {
                if enemy != target && !self.has_sb_effect(enemy, EffectId::GREATER_BASH_KNOCKBACK) {
                    self.apply_greater_bash(caster, enemy, gb_lvl, 1);
                }
            }
        }

        // Check arrival at primary target.
        if new_pos.within(to, rules::units(CHARGE_ARRIVAL_RADIUS)) {
            self.finish_charge_arrival(caster, target, to, gb_lvl, idx);
        }
    }

    fn finish_charge_arrival(
        &mut self,
        caster: Entity,
        target: Entity,
        to: Vec2,
        gb_lvl: u8,
        idx: usize,
    ) {
        let out_of_world = self.is_out_of_world(target);
        if !out_of_world && gb_lvl > 0 {
            self.apply_greater_bash(caster, target, gb_lvl, 1);
        }
        self.end_charge_of_darkness(caster);
        if out_of_world {
            return;
        }
        let stun_ticks = self.lv_ticks(
            caster,
            &SPIRIT_BREAKER_CHARGE_OF_DARKNESS_V.stun_duration,
            idx,
        );
        if !self.is_spell_blocked(target, false) {
            let mut stun = Modifier::new(
                ModifierKind::Stunned,
                Some(caster),
                Some(Inflictor::Ability(AbilityId::CHARGE_OF_DARKNESS)),
                Some(stun_ticks),
            );
            stun.flags
                .set(crate::game::ModifierFlags::SECONDARY_CONTROL, gb_lvl > 0);
            self.put_modifier(target, stun);
            self.ensure_stats(target);
        }
        self.set_target(caster, target);
        if let Some(orders) = self.orders.get_mut(caster) {
            orders.current = UnitOrder::Attack {
                target,
                last_seen: to,
            };
        }
    }

    fn tick_planar_pocket(&mut self, caster: Entity) {
        let Some(anchor) = self.modifiers.get(caster).and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::PLANAR_POCKET)
                .and_then(|h| h.source)
        }) else {
            return;
        };
        let break_dist = self.lv_int(caster, &SPIRIT_BREAKER_PLANAR_POCKET_V.break_distance, 0);
        let broken_tether = !self.alive(anchor)
            || !self
                .pos(caster)
                .zip(self.pos(anchor))
                .is_some_and(|(a, b)| a.within(b, rules::units(break_dist)));
        if broken_tether {
            self.remove_modifiers_where(caster, RemovalReason::Replaced, |h| {
                h.kind.effect_id() == EffectId::PLANAR_POCKET
            });
            if self.entities.contains(anchor) {
                self.remove_stat_modifiers_where(anchor, RemovalReason::Replaced, |h| {
                    h.kind.effect_id() == EffectId::PLANAR_POCKET_AURA && h.source == Some(caster)
                });
            }
            self.ensure_stats(caster);
        }
    }

    fn has_cascading_bash_cd(&self, unit: Entity, caster: Entity) -> bool {
        self.contacts.get(unit).is_some_and(|c| {
            c.0.iter().any(|k| {
                k.source == caster
                    && k.ability == AbilityId::GREATER_BASH
                    && k.effect == EffectId::GREATER_BASH_KNOCKBACK
                    && k.until > self.tick
            })
        })
    }

    fn record_cascading_bash_cd(&mut self, unit: Entity, caster: Entity, cd_ticks: u32) {
        if cd_ticks == 0 {
            return;
        }
        let until = self.tick.saturating_add(cd_ticks);
        let contacts = self.contacts.get_or_insert_with(unit, Default::default);
        if let Some(existing) = contacts.0.iter_mut().find(|k| {
            k.source == caster
                && k.ability == AbilityId::GREATER_BASH
                && k.effect == EffectId::GREATER_BASH_KNOCKBACK
        }) {
            existing.until = until;
            return;
        }
        if contacts.0.len() >= MAX_CONTACT_SOURCES {
            contacts.0.remove(0);
        }
        contacts.0.push(ContactClock {
            source: caster,
            ability: AbilityId::GREATER_BASH,
            effect: EffectId::GREATER_BASH_KNOCKBACK,
            until,
        });
    }

    fn tick_greater_bash_knockback(&mut self, victim: Entity) {
        let Some((caster, kb_raw, left, total)) = self.modifiers.get(victim).and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::GREATER_BASH_KNOCKBACK)
                .and_then(|h| {
                    Some((
                        h.source?,
                        self.modifiers.cached_radius(h).unwrap_or(0),
                        h.ticks_left.unwrap_or(0),
                        h.ticks_total.unwrap_or(0),
                    ))
                })
        }) else {
            return;
        };
        let elapsed = total.saturating_sub(left);
        if elapsed >= GREATER_BASH_KNOCKBACK_TICKS || kb_raw == 0 {
            return;
        }
        let kb_dist = kb_raw.abs();
        let step_units = (kb_dist / (GREATER_BASH_KNOCKBACK_TICKS as i32)).max(1);
        if let (Some(from), Some(to)) = (self.pos(caster), self.pos(victim)) {
            let dist = dist_units(from, to);
            let pushed = if dist > 0 {
                point_along(from, to, rules::units(dist + step_units))
            } else {
                Vec2 {
                    x: to.x + Fixed::from_int(step_units),
                    y: to.y,
                }
            };
            let clamped = clamp_to_map(pushed);
            if let Some(tr) = self.transform.get_mut(victim) {
                tr.step_to(clamped);
            }

            // Aghanim's Scepter cascading bash when colliding with another enemy unit during knockback.
            if kb_raw > 0
                && self.alive(caster)
                && self.has_scepter(caster)
                && !self.has_cascading_bash_cd(victim, caster)
                && let Some(side) = self.team.get(caster).copied()
            {
                let gb_lvl = self.carried_level(caster, AbilityId::GREATER_BASH).max(1);
                let idx = usize::from(gb_lvl - 1);
                let data = &SPIRIT_BREAKER_GREATER_BASH_V;
                let hero_hitbox = self.lv_int(caster, &data.cascading_bashes_hero_hitbox, idx);
                let creep_hitbox = self.lv_int(caster, &data.cascading_bashes_creep_hitbox, idx);
                let collided = self.entities.iter().find(|&other| {
                    if other == victim
                        || !self.valid_area_enemy(side, other, true)
                        || self.has_cascading_bash_cd(other, caster)
                    {
                        return false;
                    }
                    let hitbox = if self.kind.get(other) == Some(&UnitKind::Hero) {
                        hero_hitbox
                    } else {
                        creep_hitbox
                    };
                    hitbox > 0
                        && self
                            .pos(other)
                            .is_some_and(|p| p.within(clamped, rules::units(hitbox)))
                });
                if let Some(other) = collided {
                    let cascade_cd = self.lv_ticks(caster, &data.cascading_bash_cooldown, idx);
                    self.record_cascading_bash_cd(victim, caster, cascade_cd);
                    self.record_cascading_bash_cd(other, caster, cascade_cd);
                    let at = self.modifiers.get(victim).and_then(|row| {
                        row.0.iter().position(|held| {
                            held.kind.effect_id() == EffectId::GREATER_BASH_KNOCKBACK
                        })
                    });
                    if let Some(at) = at {
                        self.modifiers
                            .edit_extra(victim, at, |extra| extra.cached_radius = Some(-kb_dist));
                    }
                    let ms = self
                        .stats
                        .get(caster)
                        .map_or(295, |s| s.move_speed.to_int());
                    let dmg_pct = self.lv(caster, &data.damage, idx);
                    let base_dmg = (ms * dmg_pct.0 / 100_000).max(0);
                    let self_mult =
                        self.lv_int(caster, &data.cascading_bashes_damage_multiplier, idx);
                    let creep_pen = self.lv_int(caster, &data.cascading_bashes_creep_penalty, idx);
                    let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

                    let repeat_dmg = base_dmg * self_mult / 100;
                    if repeat_dmg > 0 {
                        self.hits.push_back(
                            Hit::spell(
                                Some(caster),
                                Some(Inflictor::Ability(AbilityId::GREATER_BASH)),
                                victim,
                                repeat_dmg,
                                DamageKind::Magical,
                                amp,
                            )
                            .with_pierces_immunity(true),
                        );
                    }

                    let other_is_creep = self.kind.get(other).is_some_and(|&k| kind_def(k).creep);
                    let other_dmg = if other_is_creep {
                        base_dmg * creep_pen.clamp(0, 100) / 100
                    } else {
                        base_dmg
                    };
                    if other_dmg > 0 {
                        self.hits.push_back(
                            Hit::spell(
                                Some(caster),
                                Some(Inflictor::Ability(AbilityId::GREATER_BASH)),
                                other,
                                other_dmg,
                                DamageKind::Magical,
                                amp,
                            )
                            .with_pierces_immunity(true),
                        );
                    }
                    let stun_ticks = self.lv_ticks(caster, &data.duration, idx).max(1);
                    let raw_other_kb = self.lv_int(caster, &data.knockback_distance, idx);
                    let other_kb_dist = self
                        .scale_knockback_distance(caster, other, raw_other_kb)
                        .max(0);
                    let other_kb_mod = Modifier::new(
                        ModifierKind::state(EffectId::GREATER_BASH_KNOCKBACK, ModFlags::STUNNED),
                        Some(caster),
                        Some(Inflictor::Ability(AbilityId::GREATER_BASH)),
                        Some(stun_ticks),
                    );
                    let other_kb_mod = other_kb_mod.with_cached_radius(Some(-other_kb_dist));
                    self.put_modifier(other, other_kb_mod);
                    self.ensure_stats(other);
                }
            }
        }
    }
}

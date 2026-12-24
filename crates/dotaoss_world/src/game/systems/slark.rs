//! Slark's abilities (Dota 7.42): Dark Pact, Pounce, Saltwater Shiv,
//! Depth Shroud (Shard), Essence Shift (Innate), and Shadow Dance (Barracuda + Active).

use dotaoss_core::{AbilityValue, ModifierKind, UnitTargets, kind_def, move_towards, rules};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Team, Vec2};

use crate::engine::Entity;
use crate::game::carriers::Carrier;
use crate::game::{
    AreaQuery, CastCx, CastResult, DepthShroudCloud, Dispel, DispelPower, Landed, Pierce,
    SlarkState, UnitOrder, WENT_OFF, World,
};

impl World {
    pub(crate) fn cast_dark_pact(&mut self, cast: CastCx) -> CastResult {
        let (c, lvl) = (cast.caster, cast.level);
        if !self.alive(c) {
            return None;
        }
        let total = self.tal_i32(c, rules::DARK_PACT_TOTAL_DAMAGE_VALUE, lvl);
        let rad = self
            .ability_reach(c, AbilityId::DARK_PACT, rules::DARK_PACT_RADIUS)
            .to_int()
            .max(0) as u16;
        let kind = SlarkState::dark_pact_mod(total, rad);
        self.put_mod(c, kind, c, AbilityId::DARK_PACT, None);
        WENT_OFF
    }

    pub(crate) fn cast_pounce(&mut self, cast: CastCx) -> CastResult {
        let (c, lvl) = (cast.caster, cast.level);
        let (at, facing, scepter) = (
            self.pos(c)?,
            self.transform.get(c)?.facing,
            self.has_scepter(c),
        );
        let adjust = self.consume_ability_charge(c, AbilityId::POUNCE)?;
        let dist = if scepter {
            self.tal_i32(c, rules::POUNCE_SCEPTER_DISTANCE_VALUE, lvl)
        } else {
            rules::POUNCE_DISTANCE
        };
        let to = SlarkState::pounce_dest(at, facing, dist);
        let kind = ModifierKind::Pounce {
            target_x: to.x.raw,
            target_y: to.y.raw,
            level: lvl as u8,
        };
        self.put_mod(c, kind, c, AbilityId::POUNCE, None);
        self.forget_walk(c);
        Some(adjust)
    }

    pub(crate) fn cast_saltwater_shiv(&mut self, cast: CastCx) -> CastResult {
        let (c, lvl, target) = (cast.caster, cast.level, cast.target);
        let st = self.stats.get(c).copied()?;
        let range = self.ability_cast_range(c, AbilityId::SALTWATER_SHIV, (lvl + 1) as u8, false);
        let Some((on, false)) = self.resolve_ability_unit_target(
            c,
            AbilityId::SALTWATER_SHIV,
            target,
            Some(range),
            false,
        ) else {
            return None;
        };
        if lvl > rules::SALTWATER_SHIV_MS_STEAL.len()
            || !self.attack_ready(c)
            || !self.alive(c)
            || self.disarmed(c)
            || !self.open_to_attack_from(c, on)
        {
            return None;
        }
        self.set_orb_attack_cooldown(c);
        let hits_before = self.hits.len();
        self.strike(c, on, &st);
        let mut tagged = false;
        for hit in self.hits.iter_mut().skip(hits_before) {
            if hit.attack && hit.source == Some(c) && hit.target == on && hit.inflictor.is_none() {
                hit.inflictor = Some(Inflictor::Ability(AbilityId::SALTWATER_SHIV));
                tagged = true;
                break;
            }
        }
        if !tagged {
            // Ranged Ability Draft carrier: tag the launched projectile instead.
            let last_proj = self
                .entities
                .iter()
                .filter(|&entity| {
                    self.projectile.get(entity).is_some_and(|proj| {
                        proj.source == Some(c) && proj.target == on && proj.inflictor.is_none()
                    })
                })
                .last();
            if let Some(entity) = last_proj
                && let Some(proj) = self.projectile.get_mut(entity)
            {
                proj.inflictor = Some(Inflictor::Ability(AbilityId::SALTWATER_SHIV));
            }
        }
        WENT_OFF
    }

    pub(crate) fn apply_saltwater_shiv(&mut self, c: Entity, v: Entity, lvl: usize) {
        if self.is_spell_blocked(v, false) {
            return;
        }
        let (debuff, buff) = SlarkState::saltwater_shiv_mods(lvl);
        let (ab, dur) = (
            AbilityId::SALTWATER_SHIV,
            Some(rules::SALTWATER_SHIV_DURATION_TICKS),
        );
        self.put_mod(v, debuff, c, ab, dur);
        self.put_mod(c, buff, c, ab, dur);
        self.ensure_stats(v);
        self.ensure_stats(c);
    }

    pub(crate) fn apply_essence_shift(&mut self, s: Entity, v: Entity, stacks: u8) {
        if stacks == 0
            || !self.has_ability_or_innate(s, AbilityId::ESSENCE_SHIFT)
            || !self.alive(s)
            || self.wears_illusion(s)
            || !self.passive_active(s, AbilityId::ESSENCE_SHIFT)
            || !self.is_non_illusion_hero(v)
            || !self.foes(s, v)
            || self.is_spell_blocked(v, true)
        {
            return;
        }
        let agi = self
            .tal_i32(s, rules::ESSENCE_SHIFT_AGI_GAIN_VALUE, 0)
            .max(1) as u8;
        let base_ms = self
            .talented(s, rules::ESSENCE_SHIFT_DURATION_VALUE, 0)
            .secs()
            .0;
        let lvl = self.level.get(s).map_or(1, |l| l.0);
        let dur = Some(dotaoss_core::essence_shift_duration_ticks(base_ms, lvl));
        let (ab, b, d) = (
            AbilityId::ESSENCE_SHIFT,
            ModifierKind::EssenceShiftBuff { agi },
            ModifierKind::EssenceShiftDebuff,
        );
        for _ in 0..stacks {
            self.put_mod(s, b, s, ab, dur);
            self.put_mod(v, d, s, ab, dur);
        }
        self.ensure_stats(s);
        self.ensure_stats(v);
    }

    pub(crate) fn on_attack_landed_slark(&mut self, by: Entity, on: Entity) {
        if self.wears_illusion(by) || !self.alive(by) || !self.foes(by, on) {
            return;
        }
        if self.has_ability_or_innate(by, AbilityId::ESSENCE_SHIFT) && self.is_non_illusion_hero(on)
        {
            self.apply_essence_shift(by, on, 1);
        }
        let ab = AbilityId::SALTWATER_SHIV;
        if !self.is_hero(on) || self.silenced(by) || !self.ability_auto_cast(by, ab) {
            return;
        }
        let Some((idx, lvl)) = self.abilities.get(by).and_then(|b| {
            b.slots.iter().enumerate().find_map(|(i, s)| {
                (s.id == ab && s.level > 0 && s.cooldown == 0).then_some((i, s.level))
            })
        }) else {
            return;
        };
        if !self.pay_attack_modifier_cost(by, ab, lvl) {
            return;
        }
        let cd = self.ability_cooldown(by, ab, lvl);
        self.set_ability_cooldown(by, idx, ab, Some(cd));
        self.apply_saltwater_shiv(by, on, usize::from(lvl - 1));
    }

    #[inline(never)]
    pub(crate) fn on_hero_death_slark(
        &mut self,
        fall: &crate::game::FallenBody,
        killer: Option<Entity>,
    ) {
        if !self.is_primary_hero(fall.root) {
            return;
        }
        let fallen = fall.body;
        let fpos = self.pos(fallen);
        let slarks = self
            .modifiers
            .get(fallen)
            .map_or_else(Vec::new, SlarkState::essence_sources);
        for s in slarks {
            let rad = self.ability_reach(
                s,
                AbilityId::ESSENCE_SHIFT,
                rules::ESSENCE_SHIFT_STEAL_RADIUS,
            );
            let near =
                self.alive(s) && fpos.zip(self.pos(s)).is_some_and(|(a, b)| a.within(b, rad));
            if killer != Some(s) && !near {
                continue;
            }
            let count = self
                .modifiers
                .get(s)
                .map_or(0, SlarkState::permanent_essence)
                .saturating_add(1);
            let kind = ModifierKind::Counter {
                effect: EffectId::ESSENCE_SHIFT_PERMANENT,
                count,
            };
            self.put_mod(s, kind, s, AbilityId::ESSENCE_SHIFT, None);
            self.add_modifier_stacks(
                fall.root,
                Some(s),
                Some(Inflictor::Ability(AbilityId::ESSENCE_SHIFT)),
                EffectId::ESSENCE_SHIFT_DEBUFF,
                dotaoss_core::Dispel::No,
                1,
                u16::MAX,
                self.laid_stat(EffectId::ESSENCE_SHIFT_DEBUFF, s, 0).delta,
                None,
            );
            self.ensure_stats(s);
            self.ensure_stats(fall.root);
        }
    }

    pub(crate) fn cast_shadow_dance(&mut self, cast: CastCx) -> CastResult {
        let (c, lvl) = (cast.caster, cast.level);
        if !self.alive(c) {
            return None;
        }
        let dur = self.tal_ticks(c, rules::SHADOW_DANCE_DURATION_VALUE, lvl);
        let bonus_as = self
            .tal_i32(c, rules::SHADOW_DANCE_ATTACK_SPEED_VALUE, lvl)
            .max(0) as u16;
        self.put_mod(
            c,
            ModifierKind::ShadowDance { bonus_as },
            c,
            AbilityId::SHADOW_DANCE,
            Some(dur),
        );
        self.ensure_stats(c);
        WENT_OFF
    }

    pub(crate) fn cast_depth_shroud(&mut self, cast: CastCx) -> CastResult {
        let c = cast.caster;
        let (_, at, team) = self.point_aimed(cast)?;
        let cloud = DepthShroudCloud {
            owner: c,
            team,
            pos: at,
            radius: self
                .ability_reach(c, AbilityId::DEPTH_SHROUD, rules::DEPTH_SHROUD_RADIUS)
                .to_int(),
            ticks_left: rules::DEPTH_SHROUD_DURATION_TICKS,
            bonus_as: self
                .tal_i32(c, rules::SHADOW_DANCE_ATTACK_SPEED_VALUE, 0)
                .max(0) as u16,
        };
        self.register_owned_record(cloud);
        self.apply_shroud_aura(cloud);
        WENT_OFF
    }

    pub(crate) fn on_neutral_damage_slark(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.attack
                && blow.inflictor == Some(Inflictor::Ability(AbilityId::SALTWATER_SHIV))
                && let Some(by) = blow.source
                && self.alive(by)
                && self.alive(blow.target)
                && self.foes(by, blow.target)
            {
                let lvl = usize::from(
                    self.carried_level(by, AbilityId::SALTWATER_SHIV)
                        .saturating_sub(1),
                );
                self.apply_saltwater_shiv(by, blow.target, lvl);
            }
            let neutral =
                blow.source.and_then(|s| self.team.get(s).copied()) == Some(Team::Neutral);
            if blow.amount > 0
                && self.carried_level(blow.target, AbilityId::SHADOW_DANCE) > 0
                && neutral
            {
                self.slark.barracuda_mut(blow.target).neutral_disable_ticks =
                    rules::SHADOW_DANCE_NEUTRAL_DISABLE_TICKS;
            }
        }
    }

    /// Extra distance beyond `leash_radius` at which a displaced victim breaks Pounce Leash
    /// (e.g., completing an already-channeling TP, Meat Hook, Force Staff, or Blink).
    const POUNCE_LEASH_BREAK_MARGIN: i32 = 100;

    pub(crate) fn enforce_pounce_leashes(&mut self) {
        enum LeashAction {
            Clamp(Entity, Vec2, Fixed),
            Break(Entity),
        }
        // No leash anywhere, as in every match without a Slark: nothing to scan.
        if !self.has_carriers(&[Carrier::Effect(EffectId::POUNCE_LEASH)]) {
            return;
        }
        let margin = rules::units(Self::POUNCE_LEASH_BREAK_MARGIN);
        let actions: Vec<LeashAction> = self
            .entities
            .iter()
            .filter_map(|e| {
                if self.is_debuff_immune(e) {
                    return None;
                }
                let (a, lim) = self
                    .alive(e)
                    .then(|| self.modifiers.get(e).and_then(SlarkState::pounce_leash))
                    .flatten()?;
                let pos = self.pos(e)?;
                if pos.within(a, lim) {
                    return None;
                }
                if !pos.within(a, lim + margin) {
                    Some(LeashAction::Break(e))
                } else {
                    Some(LeashAction::Clamp(e, a, lim))
                }
            })
            .collect();
        for action in actions {
            match action {
                LeashAction::Clamp(e, a, lim) => {
                    if let Some(t) = self.transform.get_mut(e) {
                        t.step_to(move_towards(a, t.pos, lim));
                    }
                }
                LeashAction::Break(e) => {
                    self.clear_mod(e, |k| matches!(k, ModifierKind::PounceLeash { .. }));
                    self.ensure_stats(e);
                }
            }
        }
    }

    #[inline(never)]
    pub(crate) fn tick_slark(&mut self) {
        self.tick_dark_pacts();
        self.tick_pounces();
        self.advance_owned_records(|world, c: &mut DepthShroudCloud| {
            if c.ticks_left == 0 {
                return false;
            }
            c.ticks_left -= 1;
            world.apply_shroud_aura(*c);
            c.ticks_left > 0
        });
        self.tick_barracudas();
    }

    fn tick_dark_pacts(&mut self) {
        let casters =
            self.entities_by(|e| self.has_mod(e, |k| matches!(k, ModifierKind::DarkPact { .. })));
        for c in casters {
            if !self.alive(c) {
                self.clear_mod(c, |k| matches!(k, ModifierKind::DarkPact { .. }));
                continue;
            }
            let Some((edmg, sdmg, rad)) = SlarkState::step_dark_pact(&mut self.modifiers, c) else {
                continue;
            };
            self.dispel(c, Dispel::Debuffs, DispelPower::Strong);
            if let (Some(at), Some(side)) = (self.pos(c), self.team.get(c).copied()) {
                let ab = AbilityId::DARK_PACT;
                for v in self.area_targets(AreaQuery::enemies(
                    side,
                    at,
                    Fixed::from_int(i32::from(rad)),
                    Pierce::NoBkb,
                )) {
                    if self.spell_can_hit(ab, v) {
                        self.magic_hit(c, ab, v, i32::from(edmg));
                    }
                }
            }
            if sdmg > 0 {
                let inf = Some(Inflictor::Ability(AbilityId::DARK_PACT));
                self.push_sparing(Some(c), c, i32::from(sdmg), DamageKind::Magical, inf);
            }
        }
    }

    fn tick_pounces(&mut self) {
        let leapers: Vec<_> = self
            .entities
            .iter()
            .filter_map(|e| {
                let p = self.modifiers.get(e).and_then(SlarkState::active_pounce)?;
                Some((e, p.0, p.1))
            })
            .collect();
        for (s, dest, level) in leapers {
            let interrupted = self.held(s)
                || self.held_by_hook(s)
                || self.push.contains(s)
                || self.is_out_of_world(s)
                || self.is_cycloned(s);
            let Some(from) = self.pos(s).filter(|_| self.alive(s) && !interrupted) else {
                self.clear_mod(s, |k| matches!(k, ModifierKind::Pounce { .. }));
                continue;
            };
            let step = dotaoss_core::pounce_step_per_tick(self.has_scepter(s));
            let next = move_towards(from, dest, step);
            let victim = self.pounce_target(s, next);
            if victim.is_none() && next != dest {
                self.move_pushed_unit(s, next);
                continue;
            }
            self.clear_mod(s, |k| matches!(k, ModifierKind::Pounce { .. }));
            self.fell_trees_along(next, next, rules::POUNCE_TREE_RADIUS, s);
            self.finish_push_position(s, next);
            if let Some(target) = victim {
                self.latch_pounce(s, target, usize::from(level));
            }
        }
    }

    fn pounce_target(&self, slark: Entity, at: Vec2) -> Option<Entity> {
        let side = *self.team.get(slark)?;
        let query = AreaQuery::enemies(side, at, rules::units(rules::POUNCE_RADIUS), Pierce::NoBkb)
            .of_kinds(UnitTargets::HERO)
            .nearest()
            .seeking(slark);
        // Prefer real heroes, retaining distance order within each class.
        self.area_targets(query)
            .into_iter()
            .min_by_key(|&unit| self.wears_illusion(unit))
    }

    fn latch_pounce(&mut self, slark: Entity, target: Entity, level: usize) {
        let Some(last_seen) = self.pos(target) else {
            return;
        };
        let stacks = dotaoss_core::ability_rank_value(&rules::POUNCE_ESSENCE_STACKS, level);
        self.apply_essence_shift(slark, target, stacks as u8);
        let ticks = self.tal_ticks(slark, rules::POUNCE_LEASH_DURATION_VALUE, level);
        // The leash is tied to where Slark caught his prey, not to where the prey stood.
        let anchor = self.pos(slark).unwrap_or(last_seen);
        let leash = SlarkState::pounce_leash_mod(anchor);
        self.put_mod(target, leash, slark, AbilityId::POUNCE, Some(ticks));
        if self.may_attack_on_order(slark, target) {
            self.set_order(slark, UnitOrder::Attack { target, last_seen });
            self.set_target(slark, target);
        }
    }

    fn apply_shroud_aura(&mut self, cloud: DepthShroudCloud) {
        let reach = rules::units(cloud.radius);
        let kind = ModifierKind::ShadowDance {
            bonus_as: cloud.bonus_as,
        };
        let barracuda = self
            .carried_level(cloud.owner, AbilityId::SHADOW_DANCE)
            .checked_sub(1)
            .map(|idx| self.barracuda_of(cloud.owner, usize::from(idx)));
        for ally in self.entities_by(|e| {
            self.alive(e)
                && self.team.get(e) == Some(&cloud.team)
                && self.kind.get(e).is_some_and(|&k| !kind_def(k).structure)
                && self.pos(e).is_some_and(|p| p.within(cloud.pos, reach))
        }) {
            let skip = self
                .modifiers
                .get(ally)
                .is_some_and(SlarkState::has_longer_shadow_dance);
            if !skip {
                self.put_mod(ally, kind, cloud.owner, AbilityId::DEPTH_SHROUD, Some(2));
                // Whoever has a Shadow Dance of its own keeps the passive by it.
                if self.carried_level(ally, AbilityId::SHADOW_DANCE) == 0
                    && let Some(passive) = barracuda
                {
                    let ability = AbilityId::DEPTH_SHROUD;
                    self.put_mod(ally, passive, cloud.owner, ability, Some(2));
                }
                self.ensure_stats(ally);
            }
        }
    }

    fn tick_barracudas(&mut self) {
        let delay = rules::SHADOW_DANCE_ACTIVATION_DELAY_TICKS;
        for s in self.entities_by(|e| {
            !self.wears_illusion(e) && self.carried_level(e, AbilityId::SHADOW_DANCE) > 0
        }) {
            let Some(&team) = self.team.get(s) else {
                continue;
            };
            let idx = usize::from(self.carried_level(s, AbilityId::SHADOW_DANCE) - 1);
            let active = self.has_mod(s, |k| matches!(k, ModifierKind::ShadowDance { .. }));
            let ok = self.alive(s) && self.passive_active(s, AbilityId::SHADOW_DANCE);
            let unseen = !self.can_see(team.enemy(), s);
            if self.slark.step_barracuda(s, ok, active, unseen, delay) {
                let kind = self.barracuda_of(s, idx);
                self.put_mod(s, kind, s, AbilityId::SHADOW_DANCE, None);
            } else {
                self.clear_mod(s, |k| k.effect_id() == EffectId::SHADOW_DANCE_PASSIVE_REGEN);
            }
        }
        self.slark
            .barracudas
            .retain(|b| self.entities.contains(b.unit));
    }

    /// What the passive of `slark`'s Shadow Dance gives whoever has it.
    fn barracuda_of(&self, slark: Entity, idx: usize) -> crate::game::StatBuff {
        let regen = self.tal_i32(slark, rules::SHADOW_DANCE_REGEN_VALUE, idx);
        SlarkState::barracuda_mod(idx, regen)
    }

    fn entities_by(&self, pred: impl Fn(Entity) -> bool) -> Vec<Entity> {
        self.entities.iter().filter(|&e| pred(e)).collect()
    }
    fn put_mod(
        &mut self,
        on: Entity,
        k: impl crate::game::AbilityModifier,
        src: Entity,
        ab: AbilityId,
        d: Option<u32>,
    ) {
        self.apply_ability_mod(on, k, Some(src), ab, d);
    }
    fn tal_i32(&self, u: Entity, v: &AbilityValue, lvl: usize) -> i32 {
        self.talented(u, v, lvl).trunc()
    }
    fn tal_ticks(&self, u: Entity, v: &AbilityValue, lvl: usize) -> u32 {
        self.talented(u, v, lvl).secs().ticks()
    }
    fn clear_mod(&mut self, e: Entity, pred: impl Fn(ModifierKind) -> bool) {
        self.remove_modifiers_where(e, crate::game::RemovalReason::Replaced, |h| pred(h.kind));
    }
    fn has_mod(&self, e: Entity, pred: impl Fn(ModifierKind) -> bool) -> bool {
        self.modifiers
            .get(e)
            .is_some_and(|m| m.active().any(|h| pred(h.kind)))
    }
}

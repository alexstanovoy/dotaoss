use dotaoss_core::heroes::monkey_king::data::{
    MONKEY_KING_BOUNDLESS_STRIKE_V, MONKEY_KING_JINGU_MASTERY_V, MONKEY_KING_MISCHIEF_V,
    MONKEY_KING_PRIMAL_SPRING_V, MONKEY_KING_TRANSFIGURATION_V, MONKEY_KING_TREE_DANCE_V,
    MONKEY_KING_WUKONGS_COMMAND_V, NPC_DOTA_HERO_MONKEY_KING,
};
use dotaoss_core::heroes::monkey_king::{OUTER_RING_INSET, SOLDIER_READY_TIME};
use dotaoss_core::{
    Dispel, ModFlags, ModifierKind, Ms, StatDelta, facing_towards, per_tick, point_ahead,
    point_along, rules, segment_distance_squared,
};
use dotaoss_proto::{
    AbilityId, EffectId, Fixed, Inflictor, RelocationCause, Target, Team, UnitKind, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::area_scratch::AreaTargets;
use dotaoss_sim::game::systems::monkey_king::{
    BoundlessJinguWaiver, MAX_MK_CHANNELS, MAX_MONKEY_KING_LEAPS, MAX_SCEPTER_SOLDIERS,
    MAX_SCEPTER_SOLDIERS_PER_OWNER, MAX_SCEPTER_TIMERS, MAX_TREE_PERCHES, MAX_WUKONG_ARENAS,
    MAX_WUKONG_ARENAS_PER_OWNER, MAX_WUKONG_SOLDIERS, MkLeapKind, MonkeyKingLeap,
    PrimalSpringChannel, ScepterSoldier, ScepterTimer, SoldierAttack, TreePerch, WukongArena,
    spawn_ring_soldiers, stack_soldier_jingu,
};
use dotaoss_sim::game::{
    Candidates, CastCx, CastResult, CooldownAdjust, DamageSourceClass, HitEffect,
    InstantAttackSpec, Landed, Modifier, RemovalReason, WENT_OFF, World,
};

#[dotaoss_derive::kit(MonkeyKingKit)]
impl World {
    fn push_mk_leap(
        &mut self,
        unit: Entity,
        aim: Vec2,
        duration: u32,
        ability: AbilityId,
        kind: MkLeapKind,
    ) -> bool {
        let (Some(from), Some(_)) = (self.pos(unit), self.team.get(unit)) else {
            return false;
        };
        if self.monkey_king.leaps.len() >= MAX_MONKEY_KING_LEAPS {
            return false;
        }
        let height = if let Some(row) = dotaoss_core::flight_row(ability) {
            let dist = Fixed {
                raw: dotaoss_core::isqrt64(from.distance_squared(aim)).min(i64::from(i32::MAX))
                    as i32,
            };
            row.height.peak_for(dist).to_int()
        } else {
            dotaoss_core::MONKEY_KING_LEAP_HEIGHT
        };
        let push = self
            .push_from(unit, Inflictor::Ability(ability), [from, aim], Fixed::ZERO)
            .in_arc(self.tick, duration, height, 0, None);
        if !self.start_forced_motion(unit, push) {
            return false;
        }
        self.leave_mk_perch(unit);
        self.monkey_king.leaps.retain(|leap| leap.unit != unit);
        self.monkey_king.leaps.push(MonkeyKingLeap {
            unit,
            ability,
            kind,
        });
        true
    }

    fn leave_mk_perch(&mut self, unit: Entity) {
        if !self.is_tree_perched(unit) {
            return;
        }
        self.monkey_king.perches.retain(|perch| perch.unit != unit);
        self.remove_stat_effect(unit, RemovalReason::Consumed, EffectId::TREE_DANCE_PERCH);
    }

    fn mk_leap_duration(&self, unit: Entity, to: Vec2, speed: i32) -> u32 {
        let from = self.pos(unit).unwrap_or(to);
        let distance = dotaoss_core::isqrt64(from.distance_squared(to));
        let per_tick = i64::from(per_tick(rules::units(speed.max(1))).raw.max(1));
        ((distance + per_tick - 1) / per_tick) as u32
    }

    fn unperch_unit(&mut self, unit: Entity, apply_stun: bool) {
        let had = self.monkey_king.perches.iter().any(|p| p.unit == unit);
        self.monkey_king.perches.retain(|p| p.unit != unit);
        self.remove_stat_effect(unit, RemovalReason::Consumed, EffectId::TREE_DANCE_PERCH);
        if !had {
            return;
        }
        if let Some(cur) = self.pos(unit) {
            let phased = self.phased(unit);
            let landing = if phased {
                let kind = self.kind.get(unit).copied();
                let body = self.landing_body(unit);
                self.open_landing_clear_of_bodies(&[unit], kind, body, cur)
                    .unwrap_or_else(|| self.settle_landing_for(unit, cur).at)
            } else {
                self.settle_landing_for(unit, cur).at
            };
            if let Some(t) = self.transform.get_mut(unit) {
                t.step_to(landing);
            }
            if phased
                && !self.monkey_king.unperch_settle.contains(&unit)
                && self.monkey_king.unperch_settle.len() < MAX_TREE_PERCHES
            {
                self.monkey_king.unperch_settle.push(unit);
            }
        }
        if apply_stun && self.alive(unit) {
            let stun_ticks = self.lv_ticks(
                unit,
                &MONKEY_KING_TREE_DANCE_V.unperched_stunned_duration,
                0,
            );
            self.lay_mod(
                unit,
                ModifierKind::Marker {
                    effect: EffectId::TREE_DANCE_UNPERCHED_STUN,
                },
                unit,
                AbilityId::TREE_DANCE,
                stun_ticks.max(1),
            );
        }
        self.ensure_stats(unit);
    }

    fn tick_mk_unperch_settle(&mut self) {
        if self.monkey_king.unperch_settle.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.monkey_king.unperch_settle);
        let mut kept = Vec::with_capacity(pending.len());
        for unit in pending {
            if !self.alive(unit) || self.is_tree_perched(unit) {
                continue;
            }
            if self.phased(unit) || self.landing_deferred(unit) {
                kept.push(unit);
                continue;
            }
            if let Some(cur) = self.pos(unit) {
                let kind = self.kind.get(unit).copied();
                let body = self.landing_body(unit);
                if self.overlaps_live_body(&[unit], kind, body, cur)
                    || !self.landing_clear(unit, cur)
                {
                    self.land_forced_move(unit, cur);
                }
            }
        }
        self.monkey_king.unperch_settle = kept;
    }

    pub fn end_mischief(&mut self, unit: Entity) {
        self.monkey_king
            .mischief_forms
            .retain(|form| form.unit != unit);
        if !self.is_mischief_active(unit) {
            return;
        }
        self.remove_stat_effect(unit, RemovalReason::Consumed, EffectId::MISCHIEF_TRANSFORM);
    }

    #[inline(never)]
    pub fn cleanup_monkey_king(&mut self, entity: Entity, full: bool) {
        if full && self.has_ability_slot(entity, AbilityId::JINGU_MASTERY) {
            let victims = self.take_entity_snapshot();
            for victim in victims.iter().copied().filter(|&victim| victim != entity) {
                self.remove_modifiers_where(victim, RemovalReason::Teardown, |held| {
                    held.source == Some(entity)
                        && held.kind.effect_id() == EffectId::JINGU_MASTERY_COUNTER
                });
            }
            self.recycle_entity_snapshot(victims);
        }
        self.monkey_king.perches.retain(|p| p.unit != entity);
        self.monkey_king.leaps.retain(|l| l.unit != entity);
        self.monkey_king.channels.retain(|c| c.unit != entity);
        self.monkey_king.arenas.retain(|a| a.owner != entity);
        self.monkey_king
            .scepter_soldiers
            .retain(|s| s.owner != entity);
        self.monkey_king
            .scepter_timers
            .retain(|t| t.owner != entity);
        self.monkey_king
            .mischief_forms
            .retain(|form| form.unit != entity);
        self.monkey_king
            .boundless_jingu_waivers
            .retain(|w| w.caster != entity);
        self.monkey_king.unperch_settle.retain(|&u| u != entity);
        self.remove_modifiers_where(entity, RemovalReason::Consumed, |h| {
            matches!(
                h.kind.effect_id(),
                EffectId::TREE_DANCE_PERCH
                    | EffectId::MISCHIEF_TRANSFORM
                    | EffectId::WUKONGS_COMMAND_BUFF
                    | EffectId::TRANSFIGURATION_HIDDEN
                    | EffectId::JINGU_MASTERY_BUFF
            ) || (h.inflictor == Some(Inflictor::Ability(AbilityId::MISCHIEF))
                && h.kind.effect_id() == EffectId::SHIELDED)
        });
    }

    fn boundless_strike_victims(
        &self,
        caster: Entity,
        from: Vec2,
        end: Vec2,
        radius: i32,
    ) -> Vec<Entity> {
        let side = self.team.get(caster).copied().unwrap_or(Team::Neutral);
        let mut victims: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && self.team.get(e).is_some_and(|&t| t != side)
                    && self.kind.get(e).is_some_and(|k| {
                        matches!(
                            k,
                            UnitKind::Hero
                                | UnitKind::CreepHero
                                | UnitKind::CreepMelee
                                | UnitKind::CreepFlagbearer
                                | UnitKind::CreepRanged
                                | UnitKind::CreepSiege
                                | UnitKind::CreepNeutral
                                | UnitKind::Roshan
                                | UnitKind::Tormentor
                        )
                    })
                    && !self
                        .stats
                        .get(e)
                        .is_some_and(|s| s.out_of_world || s.invulnerable)
                    && self.pos(e).is_some_and(|p| {
                        let hull = self.hull.get(e).map_or(Fixed::ZERO, |hull| hull.bound);
                        segment_distance_squared(p, from, end)
                            <= (rules::units(radius) + hull).squared_raw()
                    })
            })
            .collect();
        victims.sort_by_key(|e| e.index().0);
        victims
    }

    /// Q — Boundless Strike: line stun + guaranteed critical strike; Shard leaps to staff end.
    pub fn cast_boundless_strike(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let (from, to, _) =
            self.validate_point_cast(caster, AbilityId::BOUNDLESS_STRIKE, target, Some(0))?;
        let idx = level.min(3);
        let data = &MONKEY_KING_BOUNDLESS_STRIKE_V;
        let range = self.lv_int(caster, &data.strike_cast_range, idx).max(1);
        let radius = self.lv_aoe(caster, &data.strike_radius, idx).max(1);
        let crit_mult = self
            .lv_int(caster, &data.strike_crit_mult, idx)
            .clamp(100, 1000) as u16;
        let flat_dmg = self.lv_int(caster, &data.strike_flat_damage, idx);
        let stun_ticks = self.lv_ticks(caster, &data.stun_duration, idx).max(1);

        let end = if to == from {
            let facing = self.facing_of(caster);
            dotaoss_core::clamp_to_map(point_ahead(from, facing, rules::units(range)))
        } else {
            if let Some(t) = self.transform.get_mut(caster) {
                t.facing = facing_towards(from, to);
            }
            dotaoss_core::clamp_to_map(point_along(from, to, rules::units(range)))
        };

        let victims = self.boundless_strike_victims(caster, from, end, radius);
        let extra = victims.len().saturating_sub(1);
        if extra > 0 && self.has_effect(caster, EffectId::JINGU_MASTERY_BUFF) {
            self.monkey_king
                .boundless_jingu_waivers
                .retain(|w| w.caster != caster && w.tick == self.tick);
            self.monkey_king
                .boundless_jingu_waivers
                .push(BoundlessJinguWaiver {
                    caster,
                    tick: self.tick,
                    remaining: extra.min(usize::from(u16::MAX)) as u16,
                });
        }
        for &victim in &victims {
            self.strike_with_staff(caster, victim, flat_dmg, crit_mult, stun_ticks);
        }
        if self.has_shard(caster) {
            let aim = if from.within(to, rules::units(range)) {
                to
            } else {
                end
            };
            self.boundless_shard_spring(caster, aim, end, idx, victims);
        }
        WENT_OFF
    }

    fn strike_with_staff(
        &mut self,
        caster: Entity,
        victim: Entity,
        flat_dmg: i32,
        crit_mult: u16,
        stun_ticks: u32,
    ) {
        self.lay_stat_mod(
            victim,
            ModifierKind::Marker {
                effect: EffectId::BOUNDLESS_STRIKE_STUN,
            },
            caster,
            AbilityId::BOUNDLESS_STRIKE,
            stun_ticks,
        );
        self.perform_instant_attack(InstantAttackSpec {
            true_strike: true,
            can_miss: false,
            roll_damage: true,
            after_crit_bonus_damage: flat_dmg,
            min_crit_pct: crit_mult,
            reveal_attacker: true,
            ..InstantAttackSpec::with_procs(
                caster,
                victim,
                dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::BOUNDLESS_STRIKE),
            )
        });
    }

    fn boundless_shard_spring(
        &mut self,
        caster: Entity,
        aim: Vec2,
        end: Vec2,
        index: usize,
        mut victims: Vec<Entity>,
    ) {
        let data = &MONKEY_KING_BOUNDLESS_STRIKE_V;
        let scaling = self.lv_int(caster, &data.spring_channel_pct, index) as u16 * 100;
        let level = self.primal_spring_level(caster);
        let alt = self.abilities.get(caster).is_some_and(|book| {
            book.slots
                .iter()
                .any(|held| held.id == AbilityId::BOUNDLESS_STRIKE && held.auto_cast)
        });
        if alt {
            let duration = self.lv_ticks(caster, &data.duration, index);
            self.push_mk_leap(
                caster,
                aim,
                duration,
                AbilityId::BOUNDLESS_STRIKE,
                MkLeapKind::PrimalSpring {
                    level,
                    channel_bp: scaling,
                },
            );
        } else {
            victims.extend(self.primal_spring_victims(caster, end, level));
            victims.sort_unstable();
            victims.dedup();
            self.impact_primal_spring(caster, victims, level, scaling);
        }
    }

    /// Primal Spring ranks with Tree Dance: zero while that is not learned.
    fn primal_spring_level(&self, unit: Entity) -> u8 {
        self.carried_level(unit, AbilityId::TREE_DANCE)
            .max(self.carried_level(unit, AbilityId::PRIMAL_SPRING))
    }

    /// Leaps atop a tree the caster's side knows about.
    pub fn cast_tree_dance(&mut self, cast: CastCx) -> CastResult {
        let (caster, target) = (cast.caster, cast.target);
        let from = self.pos(caster)?;
        let (tree_at, rooted_index) = self.tree_dance_target(caster, target)?;
        let level = self.carried_level(caster, AbilityId::TREE_DANCE);
        let range = self.ability_cast_range(caster, AbilityId::TREE_DANCE, level, false);
        if !self.alive(caster) || !from.within(tree_at, rules::units(self.reach_of(caster, range)))
        {
            return None;
        }
        let speed = self.lv_int(caster, &MONKEY_KING_TREE_DANCE_V.leap_speed, 0);
        let duration = self.mk_leap_duration(caster, tree_at, speed);
        let kind = MkLeapKind::TreeDance {
            tree_at,
            rooted_index,
        };
        if !self.push_mk_leap(caster, tree_at, duration, AbilityId::TREE_DANCE, kind) {
            return None;
        }
        if let Some(t) = self.transform.get_mut(caster)
            && tree_at != from
        {
            t.facing = facing_towards(from, tree_at);
        }
        // The leap is on the cooldown too, so a landing leaves the whole of it.
        let cooldown = self.ability_cooldown(caster, AbilityId::TREE_DANCE, level);
        Some(CooldownAdjust::Set(duration + cooldown))
    }

    /// D — Primal Spring channel begin: requires perched state.
    pub fn primal_spring_begins(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        if !self.is_tree_perched(caster) {
            return None;
        }
        let (_, to, _) = self.point_aimed(cast)?;
        let lvl = self.primal_spring_level(caster).max(1);
        let max_ticks = self
            .ability_duration(caster, AbilityId::PRIMAL_SPRING, lvl)
            .max(1);
        self.monkey_king.channels.retain(|c| c.unit != caster);
        if self.monkey_king.channels.len() >= MAX_MK_CHANNELS {
            self.monkey_king.channels.remove(0);
        }
        self.monkey_king.channels.push(PrimalSpringChannel {
            unit: caster,
            target_pos: to,
            level: lvl,
            started_tick: self.tick,
            max_ticks,
        });
        WENT_OFF
    }

    pub fn primal_spring_holds(&mut self, caster: Entity, _: Target) -> bool {
        self.alive(caster)
            && self.is_tree_perched(caster)
            && self.is_channeling_primal_spring(caster)
    }

    pub fn primal_spring_ends(&mut self, caster: Entity, _: Target) {
        let Some(pos) = self
            .monkey_king
            .channels
            .iter()
            .position(|c| c.unit == caster)
        else {
            return;
        };
        let ch = self.monkey_king.channels.remove(pos);
        if !self.alive(caster) {
            return;
        }
        let elapsed = self.tick.saturating_sub(ch.started_tick).min(ch.max_ticks);
        let channel_bp = ((u64::from(elapsed) * 10_000) / u64::from(ch.max_ticks.max(1)))
            .clamp(1_000, 10_000) as u16;
        if !self.is_tree_perched(caster) {
            return;
        }
        let speed = self.lv_int(caster, &MONKEY_KING_TREE_DANCE_V.spring_leap_speed, 0);
        let duration = self.mk_leap_duration(caster, ch.target_pos, speed);
        self.push_mk_leap(
            caster,
            ch.target_pos,
            duration,
            AbilityId::PRIMAL_SPRING,
            MkLeapKind::PrimalSpring {
                level: ch.level,
                channel_bp,
            },
        );
    }

    pub fn cast_primal_spring_early(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        if !self.is_channeling_primal_spring(caster) {
            return None;
        }
        self.primal_spring_ends(caster, Target::None);
        self.cancel_action(caster);
        WENT_OFF
    }

    fn primal_spring_victims(&self, caster: Entity, at: Vec2, level: u8) -> AreaTargets {
        let index = usize::from(level.saturating_sub(1)).min(3);
        let radius = self.lv_int(caster, &MONKEY_KING_PRIMAL_SPRING_V.impact_radius, index);
        self.enemy_area_targets(caster, at, dotaoss_sim::game::Radius::aoe(radius), true)
    }

    fn consume_jingu_charge(
        &mut self,
        by: Entity,
        on: Entity,
        idx: usize,
        dealt: dotaoss_core::Damage,
        charges: i32,
    ) {
        if let Some(factor) = self.attack_lifesteal_factor(by, on, dealt.ceil()) {
            let ls_pct = self
                .lv_int(by, &MONKEY_KING_JINGU_MASTERY_V.lifesteal, idx)
                .max(0);
            let heal = dealt
                .ratio(i64::from(ls_pct) * i64::from(factor), 10_000)
                .health();
            if heal > Fixed::ZERO {
                let healed = dotaoss_sim::game::systems::restoration::lifesteal(
                    by,
                    heal,
                    &self.stats,
                    &mut self.health,
                    &mut self.modifiers,
                );
                if healed > Fixed::ZERO {
                    self.tell_healed(
                        (by, Inflictor::Ability(AbilityId::JINGU_MASTERY)),
                        by,
                        healed.to_int(),
                        0,
                    );
                }
            }
        }
        // Boundless Strike hitting multiple victims spends only one Jingu charge for the entire cast.
        let tick = self.tick;
        self.monkey_king
            .boundless_jingu_waivers
            .retain(|w| w.tick == tick && w.remaining > 0);
        if let Some(pos) = self
            .monkey_king
            .boundless_jingu_waivers
            .iter()
            .position(|w| w.caster == by)
        {
            self.monkey_king.boundless_jingu_waivers[pos].remaining -= 1;
            if self.monkey_king.boundless_jingu_waivers[pos].remaining == 0 {
                self.monkey_king.boundless_jingu_waivers.remove(pos);
            }
            return;
        }
        let next = charges - 1;
        if next <= 0 {
            self.remove_stat_effect(by, RemovalReason::Consumed, EffectId::JINGU_MASTERY_BUFF);
        } else {
            self.modifiers.edit_matching(
                by,
                |held| {
                    held.ticks_left != Some(0)
                        && held.kind.effect_id() == EffectId::JINGU_MASTERY_BUFF
                },
                |_, extra| extra.cached_radius = Some(next),
            );
        }
    }

    fn stack_jingu_counter(&mut self, by: Entity, on: Entity, idx: usize) {
        let data = &MONKEY_KING_JINGU_MASTERY_V;
        let req = self.lv_int(by, &data.required_hits, idx).max(1) as u16;
        let counter_ticks = self.lv_ticks(by, &data.counter_duration, idx).max(1);
        let stacks = self.add_modifier_stacks(
            on,
            Some(by),
            Some(Inflictor::Ability(AbilityId::JINGU_MASTERY)),
            EffectId::JINGU_MASTERY_COUNTER,
            Dispel::No,
            1,
            req,
            StatDelta::ZERO,
            Some(counter_ticks),
        );
        if stacks < req {
            return;
        }
        self.remove_modifiers_where(on, RemovalReason::Consumed, |h| {
            h.source == Some(by) && h.kind.effect_id() == EffectId::JINGU_MASTERY_COUNTER
        });
        let charges = self.lv_int(by, &data.charges, idx).max(1);
        let max_dur = self.lv_ticks(by, &data.max_duration, idx).max(1);
        self.put_stat_modifier(
            by,
            Modifier::from_delta(
                ModifierKind::stat_mod(
                    EffectId::JINGU_MASTERY_BUFF,
                    self.laid_stat(EffectId::JINGU_MASTERY_BUFF, by, idx).delta,
                    ModFlags::UNDISPELLABLE
                        .when(self.lv_int(by, &data.buff_is_undispellable, idx) > 0),
                ),
                Some(by),
                Some(Inflictor::Ability(AbilityId::JINGU_MASTERY)),
                Some(max_dur),
            )
            .with_cached_radius(Some(charges)),
        );
    }

    /// E — Jingu Mastery passive on attack landed.
    pub fn on_attack_landed_monkey_king(
        &mut self,
        by: Entity,
        on: Entity,
        dealt: dotaoss_core::Damage,
    ) {
        if !self.alive(by) || self.wears_illusion(by) {
            return;
        }
        let lvl = self.carried_level(by, AbilityId::JINGU_MASTERY);
        if lvl == 0 {
            return;
        }
        let idx = usize::from(lvl - 1).min(3);
        let active_charges = self.modifiers.get(by).and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::JINGU_MASTERY_BUFF)
                .and_then(|h| self.modifiers.cached_radius(h))
        });
        if let Some(charges) = active_charges {
            self.consume_jingu_charge(by, on, idx, dealt, charges);
        } else if self.passive_active(by, AbilityId::JINGU_MASTERY)
            && self.alive(on)
            && self.is_hero(on)
            && !self.wears_illusion(on)
            && self.foes(by, on)
        {
            self.stack_jingu_counter(by, on, idx);
        }
    }

    /// Innate — Mischief: disguises caster and grants brief damage immunity.
    pub fn cast_mischief(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        if !self.alive(caster) {
            return None;
        }
        if self.is_mischief_active(caster) {
            self.end_mischief(caster);
            return WENT_OFF;
        }
        let data = &MONKEY_KING_MISCHIEF_V;
        let invul_ticks = self.lv_ticks(caster, &data.invul_duration, 0).max(1);
        self.lay_mod(
            caster,
            ModifierKind::state(EffectId::SHIELDED, ModFlags::DAMAGE_IMMUNE),
            caster,
            AbilityId::MISCHIEF,
            invul_ticks,
        );
        self.apply_ability_stat_mod(
            caster,
            self.laid_mod(EffectId::MISCHIEF_TRANSFORM, caster, 0),
            Some(caster),
            AbilityId::MISCHIEF,
            None,
        );
        let creep = self.near_lane_creep_form(caster);
        self.monkey_king
            .mischief_forms
            .retain(|form| form.unit != caster);
        self.monkey_king
            .mischief_forms
            .push(dotaoss_sim::game::MischiefForm {
                unit: caster,
                as_creep: creep.is_some(),
                settled: false,
                creep,
            });
        WENT_OFF
    }

    pub fn cast_untransform(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        if !self.is_mischief_active(caster) {
            return None;
        }
        self.end_mischief(caster);
        WENT_OFF
    }

    pub fn cast_transfiguration(&mut self, cast: CastCx) -> CastResult {
        let (caster, target) = (cast.caster, cast.target);
        let (Target::Pos(aim), Some(from)) = (target, self.pos(caster)) else {
            return None;
        };
        let soldier = self
            .monkey_king
            .arenas
            .iter_mut()
            .find(|arena| arena.owner == caster)
            .and_then(|arena| {
                arena
                    .soldiers
                    .iter_mut()
                    .min_by_key(|soldier| soldier.pos.distance_squared(aim))
            })?;
        let to = std::mem::replace(&mut soldier.pos, from);
        self.leave_mk_perch(caster);
        self.disjoint(caster);
        let landing = self.settle_landing_for(caster, to).at;
        self.place_unit(caster, landing, RelocationCause::Blink);
        self.forget_walk(caster);
        let duration = self.lv_ticks(
            caster,
            &MONKEY_KING_TRANSFIGURATION_V.transfiguration_duration,
            0,
        );
        self.lay_stat_mod(
            caster,
            ModifierKind::Marker {
                effect: EffectId::TRANSFIGURATION_HIDDEN,
            },
            caster,
            AbilityId::TRANSFIGURATION,
            duration,
        );
        WENT_OFF
    }

    /// R — Wukong's Command: spawns ring of invulnerable monkey soldiers and bonus armor buff.
    pub fn cast_wukongs_command(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let (from, to, side) = self.point_aimed(cast)?;
        self.end_mischief(caster);
        let idx = level.min(2);
        let data = &MONKEY_KING_WUKONGS_COMMAND_V;
        let r1 = self.lv_aoe(caster, &data.first_radius, idx);
        let r2 = self.lv_aoe(caster, &data.second_radius, idx);
        let r3 = self.lv_aoe(caster, &data.third_radius, idx);
        let n1 = self.lv_int(caster, &data.num_first_soldiers, idx).max(0) as usize;
        let n2 = self.lv_int(caster, &data.num_second_soldiers, idx).max(0) as usize;
        let n3 = self.lv_int(caster, &data.num_third_soldiers, idx).max(0) as usize;
        let move_speed = self.lv_int(caster, &data.move_speed, idx).max(1);
        let attack_speed = self
            .stats
            .get(caster)
            .map_or(rules::BASE_ATTACK_SPEED, |s| s.attack_speed.to_int())
            .max(1) as u32;
        let windup_ticks = SOLDIER_READY_TIME.ticks()
            + Ms(NPC_DOTA_HERO_MONKEY_KING.attack_point.0 * 100 / attack_speed).ticks();
        let dur_ticks = self.lv_ticks(caster, &data.duration, idx).max(1);
        let outer_radius = if r3 > 0 && n3 > 0 { r3 } else { r2 };

        let mut soldiers = Vec::with_capacity((n1 + n2 + n3).min(MAX_WUKONG_SOLDIERS));
        for (radius, count) in [
            (r2 - OUTER_RING_INSET, n2),
            (r1, n1),
            (r3 - OUTER_RING_INSET, n3),
        ] {
            spawn_ring_soldiers(
                from,
                to,
                radius,
                count,
                move_speed,
                windup_ticks,
                &mut soldiers,
            );
        }

        let owner_count = self
            .monkey_king
            .arenas
            .iter()
            .filter(|a| a.owner == caster)
            .count();
        if owner_count >= MAX_WUKONG_ARENAS_PER_OWNER
            && let Some(pos) = self
                .monkey_king
                .arenas
                .iter()
                .position(|a| a.owner == caster)
        {
            self.monkey_king.arenas.remove(pos);
        }
        if self.monkey_king.arenas.len() >= MAX_WUKONG_ARENAS {
            let evicted = self.monkey_king.arenas.remove(0);
            self.remove_effect(
                evicted.owner,
                RemovalReason::Consumed,
                EffectId::WUKONGS_COMMAND_BUFF,
            );
        }
        self.monkey_king.arenas.push(WukongArena {
            owner: caster,
            team: side,
            center: to,
            outer_radius,
            level: (idx + 1) as u8,
            ticks_left: dur_ticks,
            grace_ticks: rules::TICKS_PER_SECOND as u16,
            soldiers,
        });
        self.sync_wukong_armor_buff(caster, idx, dur_ticks);
        let initial = self.lv_ticks(caster, &MONKEY_KING_TRANSFIGURATION_V.initial_cooldown, 0);
        if let Some(book) = self.abilities.get_mut(caster)
            && let Some(held) = book
                .slots
                .iter_mut()
                .find(|held| held.id == AbilityId::TRANSFIGURATION)
        {
            held.cooldown = held.cooldown.max(initial);
        }
        WENT_OFF
    }

    fn sync_wukong_armor_buff(&mut self, caster: Entity, idx: usize, ticks: u32) {
        self.lay_stat_mod(
            caster,
            self.laid_mod(EffectId::WUKONGS_COMMAND_BUFF, caster, idx),
            caster,
            AbilityId::WUKONGS_COMMAND,
            ticks.max(1),
        );
    }

    #[inline(never)]
    pub fn on_damage_monkey_king(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.amount <= 0 {
                continue;
            }
            let victim = blow.target;
            if self.is_mischief_active(victim) {
                self.end_mischief(victim);
            }
            if !blow.removal
                && blow.health_lost > Fixed::ZERO
                && matches!(
                    self.classify_damage_source(blow.source, victim),
                    DamageSourceClass::HostileHero | DamageSourceClass::HostilePlayerControlled
                )
                && !self.is_tree_perched(victim)
                && self.carried_level(victim, AbilityId::TREE_DANCE) > 0
            {
                let cd = self.lv_ticks(victim, &MONKEY_KING_TREE_DANCE_V.jump_damage_cooldown, 0);
                if let Some(book) = self.abilities.get_mut(victim)
                    && let Some(slot) = book
                        .slots
                        .iter_mut()
                        .find(|s| s.id == AbilityId::TREE_DANCE)
                {
                    slot.cooldown = slot.cooldown.max(cd);
                }
            }
        }
    }

    fn soldier_attack_nearest(&mut self, attack: SoldierAttack, candidates: &Candidates) {
        let owner = attack.owner;
        let Some(stats) = self.stats.get(owner).copied() else {
            return;
        };
        let Some(target) = self
            .near(owner, attack.pos, stats.attack_range, candidates)
            .filter(|&enemy| self.soldier_can_attack(attack, enemy, stats.attack_range))
            .min_by_key(|&enemy| {
                (
                    attack
                        .pos
                        .distance_squared(self.pos(enemy).unwrap_or(attack.pos)),
                    enemy,
                )
            })
        else {
            return;
        };
        let owner_jingu = self
            .modifiers
            .get(owner)
            .and_then(|mods| {
                mods.active().find_map(|held| match held.kind {
                    ModifierKind::StatMod {
                        effect: EffectId::JINGU_MASTERY_BUFF,
                        ..
                    } => Some(i32::from(self.modifiers.delta(held).damage)),
                    _ => None,
                })
            })
            .unwrap_or(0);
        self.perform_instant_attack_with_effect(
            InstantAttackSpec {
                damage_override: Some(stats.damage - owner_jingu + attack.jingu_bonus),
                ..InstantAttackSpec::with_procs(owner, target, dotaoss_core::Credit::Attack)
            },
            HitEffect::WukongSoldier {
                at: attack.pos,
                spawned_at: attack.spawned_at,
            },
        );
    }

    fn soldier_can_attack(&self, attack: SoldierAttack, target: Entity, reach: Fixed) -> bool {
        let Some(at) = self.pos(target) else {
            return false;
        };
        let hull = self.hull.get(target).map_or(Fixed::ZERO, |hull| hull.bound);
        if !at.within(attack.pos, reach + hull)
            || !self.hostile_unseen(attack.owner, target)
            || !self.shows(attack.team, target)
            || self.attack_immune(target)
        {
            return false;
        }
        if let Some((center, radius)) = attack.arena {
            return self.is_hero_or_creep_hero(target) && at.within(center, rules::units(radius));
        }
        if self.structure(target) {
            return self
                .pos(attack.owner)
                .is_some_and(|pos| at.within(pos, reach + hull));
        }
        self.valid_area_enemy(attack.team, target, true)
    }

    pub fn on_wukong_soldier_hit(&mut self, owner: Entity, spawned_at: Option<u32>, on: Entity) {
        let Some(spawned_at) = spawned_at else { return };
        let Some(index) = self
            .monkey_king
            .scepter_soldiers
            .iter()
            .position(|soldier| soldier.owner == owner && soldier.spawned_at == spawned_at)
        else {
            return;
        };
        let level = self.carried_level(owner, AbilityId::JINGU_MASTERY);
        if level == 0 {
            return;
        }
        let data = &MONKEY_KING_JINGU_MASTERY_V;
        let index_level = usize::from(level - 1);
        let is_jingu_target = self.is_hero(on)
            && !self.wears_illusion(on)
            && self.passive_active(owner, AbilityId::JINGU_MASTERY);
        let required = self.lv_int(owner, &data.required_hits, index_level) as u16;
        let until = self.tick + self.lv_ticks(owner, &data.counter_duration, index_level);
        let charges = self.lv_int(owner, &data.charges, index_level) as u16;
        let charged_until = self.tick + self.lv_ticks(owner, &data.max_duration, index_level);
        let soldier = &mut self.monkey_king.scepter_soldiers[index];
        if soldier.charges > 0 && soldier.charged_until > self.tick {
            soldier.charges -= 1;
        } else if is_jingu_target && stack_soldier_jingu(soldier, on, required, until, self.tick) {
            soldier.charges = charges;
            soldier.charged_until = charged_until;
        }
    }

    fn tick_mk_perches(&mut self) {
        if self.monkey_king.perches.is_empty() {
            return;
        }
        let perches = self.monkey_king.perches.clone();
        for p in perches {
            if !self.alive(p.unit) {
                self.unperch_unit(p.unit, false);
                continue;
            }
            let tree_stands = match p.rooted_index {
                Some(idx) => self.trees.rooted_stands(idx as usize),
                None => self.trees.planted().iter().any(|tree| tree.at == p.tree_at),
            };
            if !tree_stands {
                self.unperch_unit(p.unit, true);
            } else if self.command_locked(p.unit)
                || self
                    .pos(p.unit)
                    .is_some_and(|cur| !cur.within(p.tree_at, rules::units(24)))
            {
                self.unperch_unit(p.unit, false);
            }
        }
    }

    pub fn finish_mk_leap(&mut self, unit: Entity, at: Vec2, interrupted: bool) {
        let Some(index) = self
            .monkey_king
            .leaps
            .iter()
            .position(|leap| leap.unit == unit)
        else {
            return;
        };
        let leap = self.monkey_king.leaps.remove(index);
        let mut perched = false;
        let blocked_tree = self.rooted(unit) || self.leashed(unit);
        if !interrupted
            && !blocked_tree
            && let MkLeapKind::TreeDance {
                tree_at,
                rooted_index,
            } = leap.kind
        {
            perched = self.land_on_tree(unit, tree_at, rooted_index);
        }
        let landing = if perched {
            at
        } else {
            self.settle_landing_for(unit, at).at
        };
        if let Some(transform) = self.transform.get_mut(unit) {
            transform.step_to(landing);
        }
        if !interrupted && let MkLeapKind::PrimalSpring { level, channel_bp } = leap.kind {
            let victims = self.primal_spring_victims(unit, landing, level);
            self.impact_primal_spring(unit, victims, level, channel_bp);
        }
    }

    fn land_on_tree(&mut self, unit: Entity, tree_at: Vec2, rooted_index: Option<u32>) -> bool {
        let stands = match rooted_index {
            Some(index) => self.trees.rooted_stands(index as usize),
            None => self.trees.planted().iter().any(|tree| tree.at == tree_at),
        };
        if !stands || self.monkey_king.perches.len() >= MAX_TREE_PERCHES {
            return false;
        }
        self.monkey_king.perches.push(TreePerch {
            unit,
            tree_at,
            rooted_index,
        });
        self.apply_ability_stat_mod(
            unit,
            ModifierKind::state(EffectId::TREE_DANCE_PERCH, ModFlags::FREE_PATHING),
            Some(unit),
            AbilityId::TREE_DANCE,
            None,
        );
        true
    }

    fn tick_wukong_arenas(&mut self, attacks: &mut Vec<SoldierAttack>) {
        if self.monkey_king.arenas.is_empty() {
            return;
        }
        let mut arenas = std::mem::take(&mut self.monkey_king.arenas);
        let mut alive_arenas = Vec::with_capacity(arenas.len());
        for mut arena in arenas.drain(..) {
            let alive = self.alive(arena.owner);
            let owner_inside = alive
                && self
                    .pos(arena.owner)
                    .is_some_and(|p| p.within(arena.center, rules::units(arena.outer_radius)));
            if arena.ticks_left == 0 || !alive || (arena.grace_ticks == 0 && !owner_inside) {
                self.remove_stat_effect(
                    arena.owner,
                    RemovalReason::Consumed,
                    EffectId::WUKONGS_COMMAND_BUFF,
                );
                continue;
            }
            arena.grace_ticks = arena.grace_ticks.saturating_sub(1);
            arena.ticks_left -= 1;
            let atk_cd = self
                .lv_ticks(
                    arena.owner,
                    &MONKEY_KING_WUKONGS_COMMAND_V.attack_speed,
                    usize::from(arena.level.saturating_sub(1)).min(2),
                )
                .clamp(1, u32::from(u16::MAX)) as u16;
            for soldier in &mut arena.soldiers {
                if soldier.attack_cd > 0 {
                    soldier.attack_cd -= 1;
                } else {
                    attacks.push(SoldierAttack {
                        owner: arena.owner,
                        team: arena.team,
                        pos: soldier.pos,
                        arena: Some((arena.center, arena.outer_radius)),
                        spawned_at: None,
                        jingu_bonus: 0,
                    });
                    soldier.attack_cd = atk_cd - 1;
                }
            }
            alive_arenas.push(arena);
        }
        self.monkey_king.arenas = alive_arenas;
    }

    fn spawn_scepter_soldier(&mut self, owner: Entity, team: Team, pos: Vec2, dur: u16) {
        let count = self
            .monkey_king
            .scepter_soldiers
            .iter()
            .filter(|s| s.owner == owner)
            .count();
        if count >= MAX_SCEPTER_SOLDIERS_PER_OWNER
            && let Some(p) = self
                .monkey_king
                .scepter_soldiers
                .iter()
                .position(|s| s.owner == owner)
        {
            self.monkey_king.scepter_soldiers.remove(p);
        }
        if self.monkey_king.scepter_soldiers.len() >= MAX_SCEPTER_SOLDIERS {
            self.monkey_king.scepter_soldiers.remove(0);
        }
        self.monkey_king.scepter_soldiers.push(ScepterSoldier {
            owner,
            team,
            pos,
            ticks_left: dur,
            attack_cd: 0,
            spawned_at: self.tick,
            jingu: Vec::new(),
            charges: 0,
            charged_until: 0,
        });
    }

    fn advance_mk_scepter_timers(&mut self) {
        let scepter_owners: Vec<(Entity, Team, Vec2, usize)> = self
            .seats
            .iter()
            .filter_map(|s| {
                let e = s.unit?;
                if !self.alive(e) {
                    return None;
                }
                let lvl = self.carried_level(e, AbilityId::WUKONGS_COMMAND);
                if lvl == 0 || !self.has_scepter(e) {
                    return None;
                }
                Some((e, s.team, self.pos(e)?, usize::from(lvl - 1).min(2)))
            })
            .collect();
        // Keep active Scepter cooldown timers ticking while Scepter is absent so dropping and
        // picking it back up cannot reset the spawn cadence; forget a timer only once spent.
        self.monkey_king.scepter_timers.retain_mut(|t| {
            if !self.entities.contains(t.owner) {
                return false;
            }
            if scepter_owners.iter().any(|(e, _, _, _)| *e == t.owner) {
                return true;
            }
            if t.ticks_left <= 1 {
                false
            } else {
                t.ticks_left -= 1;
                true
            }
        });
        for (owner, team, pos, idx) in scepter_owners {
            self.tick_mk_scepter_owner(owner, team, pos, idx);
        }
    }

    fn tick_mk_scepter_owner(&mut self, owner: Entity, team: Team, pos: Vec2, idx: usize) {
        let interval = self
            .lv_ticks(
                owner,
                &MONKEY_KING_WUKONGS_COMMAND_V.scepter_spawn_interval,
                idx,
            )
            .clamp(1, u32::from(u16::MAX)) as u16;
        let dur = self
            .lv_ticks(
                owner,
                &MONKEY_KING_WUKONGS_COMMAND_V.scepter_spawn_duration,
                idx,
            )
            .clamp(1, u32::from(u16::MAX)) as u16;
        let spawn_now = if let Some(t) = self
            .monkey_king
            .scepter_timers
            .iter_mut()
            .find(|t| t.owner == owner)
        {
            if t.ticks_left <= 1 {
                t.ticks_left = interval;
                true
            } else {
                t.ticks_left -= 1;
                false
            }
        } else {
            if self.monkey_king.scepter_timers.len() < MAX_SCEPTER_TIMERS {
                self.monkey_king.scepter_timers.push(ScepterTimer {
                    owner,
                    ticks_left: interval,
                });
            }
            true
        };
        if spawn_now
            && !self.is_mischief_active(owner)
            && !self.is_tree_perched(owner)
            && !self
                .stats
                .get(owner)
                .is_some_and(|stats| stats.hides || stats.out_of_world)
        {
            self.spawn_scepter_soldier(owner, team, pos, dur);
        }
    }

    fn tick_mk_scepter_soldiers(&mut self, attacks: &mut Vec<SoldierAttack>) {
        self.advance_mk_scepter_timers();
        if self.monkey_king.scepter_soldiers.is_empty() {
            return;
        }
        let mut soldiers = std::mem::take(&mut self.monkey_king.scepter_soldiers);
        let mut alive_s = Vec::with_capacity(soldiers.len());
        for mut s in soldiers.drain(..) {
            if s.ticks_left == 0 || !self.alive(s.owner) {
                continue;
            }
            s.ticks_left -= 1;
            if s.attack_cd > 0 {
                s.attack_cd -= 1;
            } else {
                let atk_cd = self
                    .lv_ticks(s.owner, &MONKEY_KING_WUKONGS_COMMAND_V.attack_speed, 0)
                    .clamp(1, u32::from(u16::MAX)) as u16;
                let jingu = self.carried_level(s.owner, AbilityId::JINGU_MASTERY);
                let bonus = if jingu > 0 && s.charges > 0 && s.charged_until > self.tick {
                    self.lv_int(
                        s.owner,
                        &MONKEY_KING_JINGU_MASTERY_V.bonus_damage,
                        usize::from(jingu - 1),
                    )
                } else {
                    0
                };
                attacks.push(SoldierAttack {
                    owner: s.owner,
                    team: s.team,
                    pos: s.pos,
                    arena: None,
                    spawned_at: Some(s.spawned_at),
                    jingu_bonus: bonus,
                });
                s.attack_cd = atk_cd - 1;
            }
            alive_s.push(s);
        }
        self.monkey_king.scepter_soldiers = alive_s;
    }

    /// Per-tick pass for Monkey King (O(1) fast-path when no MK state or Scepter owner exists).
    #[inline(never)]
    pub fn tick_monkey_king(&mut self) {
        let has_scepter_wukong = self.seats.iter().any(|s| {
            s.unit.is_some_and(|e| {
                self.carried_level(e, AbilityId::WUKONGS_COMMAND) > 0 && self.has_scepter(e)
            })
        });
        if self.monkey_king.perches.is_empty()
            && self.monkey_king.leaps.is_empty()
            && self.monkey_king.arenas.is_empty()
            && self.monkey_king.scepter_soldiers.is_empty()
            && self.monkey_king.scepter_timers.is_empty()
            && self.monkey_king.mischief_forms.is_empty()
            && self.monkey_king.unperch_settle.is_empty()
            && !has_scepter_wukong
        {
            return;
        }
        if !self.monkey_king.mischief_forms.is_empty() {
            let mut forms = std::mem::take(&mut self.monkey_king.mischief_forms);
            forms.retain_mut(|form| {
                if !self.alive(form.unit) || !self.is_mischief_active(form.unit) {
                    return false;
                }
                if !form.settled {
                    let creep = self.near_lane_creep_form(form.unit);
                    form.as_creep = creep.is_some();
                    form.creep = creep;
                    form.settled = true;
                }
                true
            });
            self.monkey_king.mischief_forms = forms;
        }
        self.tick_mk_perches();
        self.tick_mk_unperch_settle();
        let interrupted_tree: Vec<Entity> = self
            .monkey_king
            .leaps
            .iter()
            .filter_map(|leap| {
                (matches!(leap.kind, MkLeapKind::TreeDance { .. })
                    && (self.rooted(leap.unit) || self.leashed(leap.unit)))
                .then_some(leap.unit)
            })
            .collect();
        for unit in interrupted_tree {
            self.push.remove(unit);
            let at = self.pos(unit).unwrap_or_default();
            self.finish_mk_leap(unit, at, true);
        }
        let pushes = &self.push;
        self.monkey_king.leaps.retain(|leap| {
            pushes.get(leap.unit).is_some_and(|push| {
                push.source == leap.unit && push.inflictor == Inflictor::Ability(leap.ability)
            })
        });
        let mut attacks = Vec::new();
        self.tick_wukong_arenas(&mut attacks);
        self.tick_mk_scepter_soldiers(&mut attacks);
        if !attacks.is_empty() {
            let candidates = self.candidates();
            for attack in attacks {
                self.soldier_attack_nearest(attack, &candidates);
            }
        }
    }
}

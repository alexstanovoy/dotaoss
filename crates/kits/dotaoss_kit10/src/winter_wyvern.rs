use dotaoss_core::heroes::winter_wyvern::data::WINTER_WYVERN_SPLINTER_BLAST;
use dotaoss_core::heroes::winter_wyvern::data::{
    WINTER_WYVERN_ARCTIC_BURN_V, WINTER_WYVERN_COLD_EMBRACE_V, WINTER_WYVERN_ELDWURMS_EDDA_V,
    WINTER_WYVERN_SPLINTER_BLAST_V, WINTER_WYVERN_WINTERS_CURSE_V,
};
use dotaoss_core::heroes::winter_wyvern::stats::ArcticBurnForm;
use dotaoss_core::{Laying, ModFlags, ModifierKind, isqrt64, rules};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Fixed, Inflictor, ItemId, Period, RejectReason, Target, Team,
    UnitKind,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::cadence::{period_of, period_of_ms};
use dotaoss_sim::game::systems::winter_wyvern::{
    CurseDuration, EddaPermit, MAX_CURSE_ENTRANTS, MAX_EDDA_GRANTED, MAX_WINTERS_CURSES,
};
use dotaoss_sim::game::{
    CastCx, CastResult, CooldownAdjust, Dispel, DispelPower, Drift, ItemStack, Modifier,
    RemovalReason, TrackingPayload, TrackingProjectile, WENT_OFF, World,
};

#[dotaoss_derive::kit(WinterWyvernKit)]
impl World {
    /// Q — Arctic Burn: grants unobstructed flying movement, bonus attack range, and current-HP%
    /// burning attacks. With Aghanim's Scepter, toggles flight on/off draining mana per second
    /// with bonus movement speed.
    pub fn cast_arctic_burn(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let idx = lvl.min(4);
        let data = &WINTER_WYVERN_ARCTIC_BURN_V;
        let scepter = self.has_scepter(caster);

        if scepter && self.is_arctic_burn_active(caster) {
            self.end_arctic_burn(caster);
            return Some(CooldownAdjust::Set(0));
        }

        self.winter_wyvern
            .arctic_burn_hits
            .retain(|&(c, _)| c != caster);
        let flight = {
            let values = self.caster_values(caster);
            let laying = Laying::new(idx, &values).with_form(ArcticBurnForm::of_scepter(scepter));
            Self::effect_stat(EffectId::ARCTIC_BURN_FLIGHT, &laying).delta
        };
        let dur = if scepter {
            None
        } else {
            Some(self.lv_ticks(caster, &data.duration, idx).max(1))
        };
        self.apply_ability_stat_mod(
            caster,
            ModifierKind::stat_mod(
                EffectId::ARCTIC_BURN_FLIGHT,
                flight,
                ModFlags::FLIES
                    .and(ModFlags::FLYING_VISION)
                    .and(ModFlags::FREE_PATHING),
            ),
            Some(caster),
            AbilityId::ARCTIC_BURN,
            dur,
        );
        Some(if scepter {
            CooldownAdjust::Set(0)
        } else {
            CooldownAdjust::None
        })
    }

    fn end_arctic_burn(&mut self, caster: Entity) {
        self.remove_effect(caster, RemovalReason::Expired, EffectId::ARCTIC_BURN_FLIGHT);
    }

    pub fn finish_arctic_burn(&mut self, caster: Entity) {
        self.winter_wyvern
            .arctic_burn_hits
            .retain(|&(c, _)| c != caster);
        self.ensure_stats(caster);
        if self.pathing_flight(caster) {
            return;
        }
        let r = self.lv_aoe(
            caster,
            &WINTER_WYVERN_ARCTIC_BURN_V.tree_destruction_radius,
            0,
        );
        self.settle_free_pathing_end(caster, Some(r));
    }

    /// Applies Arctic Burn slow + current-HP% Magical DoT when an attack lands while flying.
    pub fn on_attack_landed_winter_wyvern(&mut self, by: Entity, on: Entity) {
        if !self.is_arctic_burn_active(by)
            || self.wears_illusion(by)
            || !self.alive(on)
            || self.structure(on)
            || matches!(self.kind.get(on), Some(UnitKind::Ward | UnitKind::Roshan))
        {
            return;
        }
        let lvl = self.carried_level(by, AbilityId::ARCTIC_BURN).max(1);
        let idx = usize::from(lvl - 1).min(4);
        let data = &WINTER_WYVERN_ARCTIC_BURN_V;
        let pct_dmg = self.lv_int(by, &data.percent_damage, idx);
        let tick_rate = self.lv_ticks(by, &data.tick_rate, idx).max(1) as u16;
        let dur = self.lv_ticks(by, &data.damage_duration, idx).max(1);

        // Attach unconditionally: `modifier_suppressed_by_immunity` keeps slow dormant under BKB
        // while Magical periodic ticks still deal BKB-mitigated damage.
        self.lay_stat_mod(
            on,
            ModifierKind::periodic(
                EffectId::ARCTIC_BURN_SLOW,
                period_of(tick_rate),
                pct_dmg,
                DamageKind::Magical,
                false,
                false,
                self.tick,
                dotaoss_core::PeriodicStats::of(
                    self.laid_stat(EffectId::ARCTIC_BURN_SLOW, by, idx).delta,
                ),
                ModFlags::NONE,
            ),
            by,
            AbilityId::ARCTIC_BURN,
            dur,
        );
    }

    /// Periodic beat for `EffectId::ARCTIC_BURN_SLOW`: deals `percent_damage`% of current HP per second.
    pub fn pulse_arctic_burn(
        &mut self,
        victim: Entity,
        caster: Option<Entity>,
        pct_per_sec: i32,
        period: Period,
    ) {
        if !self.alive(victim) || pct_per_sec <= 0 {
            return;
        }
        let cur_hp = self.health.get(victim).map_or(0, |h| h.hp.to_int());
        let dmg = (i64::from(cur_hp) * i64::from(pct_per_sec) * i64::from(period.get())
            / (100 * i64::from(Period::SECOND.get()))) as i32;
        if dmg <= 0 {
            return;
        }
        let mut hit = dotaoss_sim::game::Hit::spell_damage(
            caster,
            dotaoss_core::Credit::Ability(AbilityId::ARCTIC_BURN),
            victim,
            dmg,
            DamageKind::Magical,
        );
        hit.spares = true;
        self.hits.push_back(hit);
    }

    /// W — Splinter Blast: launches a harmless primary projectile at `target` that shatters onto
    /// all nearby enemies for Magical damage + movement slow (+ L25L stun).
    pub fn cast_splinter_blast(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl, target) = (cast.caster, cast.level, cast.target);
        let Target::Unit(id) = target else {
            return None;
        };
        let on = self.of_wire(id).filter(|&u| self.alive(u))?;
        if !self.alive(caster) || on == caster || !self.can_see_of(caster, on) {
            return None;
        }
        let kind = self.kind.get(on).copied()?;
        if !dotaoss_core::TargetFilter::HEROES_AND_BASIC.takes(kind, true) {
            return None;
        }
        if self
            .stats
            .get(on)
            .is_none_or(|s| s.invulnerable || s.out_of_world)
        {
            return None;
        }
        let idx = lvl.min(4);
        let data = &WINTER_WYVERN_SPLINTER_BLAST;
        let range = data.cast_range.first().copied().unwrap_or(1150);
        if !self.within_reach(
            caster,
            on,
            rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
        ) {
            return None;
        }
        let values = &WINTER_WYVERN_SPLINTER_BLAST_V;
        let base_speed = self.lv_int(caster, &values.projectile_speed, idx).max(1);
        let max_time = self.lv_int(caster, &values.projectile_max_time, idx).max(1);
        let (Some(from), Some(to), Some(&source_team)) =
            (self.pos(caster), self.pos(on), self.team.get(caster))
        else {
            return None;
        };
        let dist = (isqrt64(from.distance_squared(to)) >> Fixed::FRAC_BITS) as i32;
        self.spawn_tracking_projectile(
            from,
            source_team,
            TrackingProjectile {
                owner: caster,
                target: on,
                last_pos: to,
                speed: base_speed.max(dist / max_time),
                disjointable: false,
                payload: TrackingPayload::SplinterBlast {
                    level: idx as u8 + 1,
                    source_team,
                    blockable: self.foes(caster, on),
                    reflected: self.is_reflecting_cast(),
                },
            },
        );
        WENT_OFF
    }

    /// Resolves Splinter Blast's primary projectile impact: checks Linken's/Lotus on enemy primary
    /// target, then shatters secondary projectiles onto all enemies within `split_radius`.
    pub fn splinter_blast_primary_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::SplinterBlast {
            level,
            blockable,
            reflected,
            source_team,
        } = proj.payload
        else {
            return;
        };
        self.emit_projectile_landed(missile, &proj, proj.last_pos);
        if blockable && self.block_splinter_blast(proj, reflected, source_team) {
            return;
        }
        self.shatter_splinter_blast(proj, level, reflected, source_team);
    }

    fn block_splinter_blast(
        &mut self,
        proj: TrackingProjectile,
        reflected: bool,
        source_team: Team,
    ) -> bool {
        if !self.alive(proj.target) {
            return false;
        }
        let excluded = self
            .stats
            .get(proj.target)
            .is_some_and(|s| s.invulnerable || s.out_of_world);
        let shield = self.resolve_spell_shield(
            proj.owner,
            proj.target,
            source_team,
            dotaoss_sim::game::systems::tracking::projectile_reflect_policy(
                AbilityId::SPLINTER_BLAST,
            ),
            reflected || excluded,
        );
        self.reflect_tracking_projectile(proj, shield.reflection);
        shield.blocked
    }

    fn shatter_splinter_blast(
        &mut self,
        proj: TrackingProjectile,
        level: u8,
        reflected: bool,
        source_team: Team,
    ) {
        let caster = proj.owner;
        if !self.entities.contains(caster) {
            return;
        }
        let idx = usize::from(level.saturating_sub(1));
        let data = &WINTER_WYVERN_SPLINTER_BLAST_V;
        let split_r = self.lv_int(caster, &data.split_radius, idx);
        let damage = self.lv_int(caster, &data.damage, idx).max(1);
        let slow_dur = self.lv_ticks(caster, &data.slow_duration, idx);
        let stun_ticks = self.lv_ticks(caster, &data.stun_duration, idx) as u16;
        let sec_speed = self
            .lv_int(caster, &data.secondary_projectile_speed, idx)
            .max(1);
        let slow_mod = Some(self.laid_mod(EffectId::SPLINTER_BLAST_SLOW, caster, idx));

        for enemy in self.enemy_area_targets(
            caster,
            proj.last_pos,
            dotaoss_sim::game::Radius::aoe(split_r),
            true,
        ) {
            if enemy == proj.target || !self.shows(source_team, enemy) {
                continue;
            }
            let last_pos = self.pos(enemy).unwrap_or(proj.last_pos);
            self.spawn_tracking_projectile(
                proj.last_pos,
                source_team,
                TrackingProjectile {
                    owner: caster,
                    target: enemy,
                    last_pos,
                    speed: sec_speed,
                    disjointable: true,
                    payload: TrackingPayload::SpellHit {
                        lance_summon: None,
                        ability: AbilityId::SPLINTER_BLAST,
                        damage,
                        damage_kind: DamageKind::Magical,
                        stun_ticks,
                        modifier: slow_mod,
                        modifier_ticks: slow_dur,
                        aoe_radius: 0,
                        pierces_bkb: true,
                        blockable: false,
                        reflected,
                        source_team,
                    },
                },
            );
        }
    }

    /// E — Cold Embrace: friendly-only ice cocoon stunning the ally while granting 100% Physical
    /// damage immunity and base + %max-HP healing per second.
    pub fn cast_cold_embrace(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl, target) = (cast.caster, cast.level, cast.target);
        let on = self.cold_embrace_target(caster, lvl, target)?;
        let data = &WINTER_WYVERN_COLD_EMBRACE_V;
        let dur = self.lv_ticks(caster, &data.duration, lvl).max(1);
        let period = period_of_ms(self.lv(caster, &data.tick_interval, lvl).secs());
        let max_hp = self.stats.get(on).map_or(Fixed::ZERO, |stats| stats.max_hp);
        let heal_pct_milli = self.lv(caster, &data.heal_percentage, lvl).0;
        let heal_per_sec = self.lv_fixed(caster, &data.heal_additive, lvl)
            + max_hp.mul_ratio(heal_pct_milli, 100_000);
        let pulse = heal_per_sec.mul_ratio(period.get().into(), Period::SECOND.get().into());
        let (amount, fraction) = Modifier::split_damage_amount(dotaoss_core::Damage::fixed(pulse));
        let kind = ModifierKind::periodic(
            EffectId::COLD_EMBRACE,
            period,
            amount,
            DamageKind::Magical,
            true,
            false,
            self.tick,
            dotaoss_core::PeriodicStats::ZERO,
            ModFlags::STUNNED,
        );
        self.cancel_action(on);
        self.put_stat_modifier(
            on,
            Modifier::from_delta(
                kind,
                Some(caster),
                Some(Inflictor::Ability(AbilityId::COLD_EMBRACE)),
                Some(dur),
            )
            .with_damage_fraction(fraction),
        );
        WENT_OFF
    }

    fn cold_embrace_target(&self, caster: Entity, level: usize, target: Target) -> Option<Entity> {
        let Target::Unit(id) = target else {
            return None;
        };
        let on = self.of_wire(id).filter(|&u| self.alive(u))?;
        if !self.alive(caster)
            || self.team.get(on) != self.team.get(caster)
            || !self.can_see_of(caster, on)
        {
            return None;
        }
        if (on != caster && self.blocks_ally_targeting(on))
            || self
                .stats
                .get(on)
                .is_none_or(|s| s.invulnerable || s.out_of_world)
        {
            return None;
        }
        let kind = self.kind.get(on).copied()?;
        if !dotaoss_core::TargetFilter::HEROES_AND_BASIC.takes(kind, true) {
            return None;
        }
        let range = self.ability_cast_range(caster, AbilityId::COLD_EMBRACE, level as u8 + 1, true);
        if caster != on
            && !self.within_reach(
                caster,
                on,
                rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
            )
        {
            return None;
        }
        Some(on)
    }

    /// Cold Embrace Shard expiry hook: grants `+damage_buff_pct`% base attack damage for
    /// `damage_buff_duration` seconds when emerging from the icy cocoon.
    pub fn on_cold_embrace_expired(&mut self, unit: Entity, removed: &Modifier) {
        if !self.alive(unit) {
            return;
        }
        let Some(caster) = removed.source.filter(|&c| self.entities.contains(c)) else {
            return;
        };
        let data = &WINTER_WYVERN_COLD_EMBRACE_V;
        let dmg_pct = self.lv_int(caster, &data.damage_buff_pct, 0);
        let dur = self.lv_ticks(caster, &data.damage_buff_duration, 0);
        if dmg_pct > 0 && dur > 0 {
            self.lay_stat_mod(
                unit,
                self.laid_mod(EffectId::COLD_EMBRACE_DAMAGE_BUFF, caster, 0),
                caster,
                AbilityId::COLD_EMBRACE,
                dur,
            );
        }
    }

    /// R — Winter's Curse: freezes the primary target through BKB and taunts eligible allies.
    /// The primary target and taunted allies take enemy damage only from the caster and the
    /// caster's controlled units. Nearby heroes and creeps extend the curse up to six seconds.
    pub fn cast_winters_curse(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        let on = uc.target;
        if self.is_reflecting_cast()
            && !self.resolve_unit_spell_target(caster, on, AbilityId::WINTERS_CURSE, true)
        {
            return WENT_OFF;
        }
        let idx = lvl.min(2);
        let base_ms = self
            .lv(caster, &WINTER_WYVERN_WINTERS_CURSE_V.duration, idx)
            .0;
        let dur_ticks = dotaoss_core::Dec(base_ms).secs().ticks().max(1);
        let durations = &mut self.winter_wyvern.curse_durations;
        durations.retain(|duration| duration.target != on);
        if durations.len() == MAX_WINTERS_CURSES {
            durations.remove(0);
        }
        durations.push(CurseDuration {
            target: on,
            entrants: Vec::new(),
            duration_ms: base_ms,
        });

        self.dispel(on, Dispel::Buffs, DispelPower::Basic);
        // The status resistance a buff gave goes with it, before the curse is laid.
        self.ensure_stats(on);
        self.cancel_action(on);
        let curse = Modifier::from_delta(
            ModifierKind::state(EffectId::WINTERS_CURSE_AURA, ModFlags::STUNNED),
            Some(caster),
            Some(Inflictor::Ability(AbilityId::WINTERS_CURSE)),
            Some(dur_ticks),
        );
        let curse = curse.with_cached_radius(Some(idx as i32));
        self.put_stat_modifier(on, curse);
        self.apply_winters_curse_taunt_aura(on, caster, idx);
        WENT_OFF
    }

    fn apply_winters_curse_taunt_aura(&mut self, cursed: Entity, caster: Entity, idx: usize) {
        if self
            .stats
            .get(cursed)
            .is_none_or(|s| s.out_of_world || s.invulnerable)
        {
            return;
        }
        let (Some(center), Some(cursed_team)) = (self.pos(cursed), self.team.get(cursed).copied())
        else {
            return;
        };
        let data = &WINTER_WYVERN_WINTERS_CURSE_V;
        let radius = self.lv_int(caster, &data.radius, idx);
        let wide_r = self.ability_reach(caster, AbilityId::WINTERS_CURSE, radius);
        let taunt = self
            .laid_stat(EffectId::WINTERS_CURSE_TAUNT, caster, idx)
            .delta;

        let allies: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&u| {
                u != cursed
                    && self.alive(u)
                    && !self.blocks_instant_effect(u, false)
                    && self.team.get(u).copied() == Some(cursed_team)
                    && self.kind.get(u).is_some_and(|&k| {
                        dotaoss_core::TargetFilter::HEROES_AND_BASIC.takes(k, true)
                    })
                    && self
                        .stats
                        .get(u)
                        .is_some_and(|s| !s.invulnerable && !s.out_of_world)
                    && self.pos(u).is_some_and(|p| {
                        let bound = self.hull.get(u).map_or(Fixed::ZERO, |h| h.bound);
                        p.within(center, wide_r + bound)
                    })
            })
            .collect();

        self.extend_winters_curse(cursed, caster, idx, &allies);
        let clock = self.winters_curse_clock(cursed);
        self.clear_stale_curse_taunts(cursed, &allies);
        for ally in allies {
            self.apply_curse_taunt(ally, cursed, taunt, clock);
        }
    }

    fn winters_curse_clock(&self, cursed: Entity) -> (u32, u32) {
        self.modifiers
            .get(cursed)
            .and_then(|mods| {
                mods.active()
                    .find(|h| h.kind.effect_id() == EffectId::WINTERS_CURSE_AURA)
                    .map(|h| {
                        let raw_left = h.ticks_left.unwrap_or(1).max(1);
                        let total = h.ticks_total.unwrap_or(raw_left).max(raw_left);
                        let left = raw_left.max(3).min(total);
                        (left, total)
                    })
            })
            .unwrap_or((1, 1))
    }

    fn apply_curse_taunt(
        &mut self,
        ally: Entity,
        cursed: Entity,
        taunt: dotaoss_core::StatDelta,
        (left, total): (u32, u32),
    ) {
        if self.taunted_by(ally) != Some(cursed) {
            self.cancel_action(ally);
            self.order_cast_off(ally);
        }
        self.apply_modifier(
            dotaoss_sim::game::systems::modifiers::ApplyCtx::fixed(ally),
            Modifier::from_delta(
                ModifierKind::stat_mod(EffectId::WINTERS_CURSE_TAUNT, taunt, ModFlags::TAUNTED),
                Some(cursed),
                Some(Inflictor::Ability(AbilityId::WINTERS_CURSE)),
                Some(left),
            ),
        );
        self.modifiers.edit_matching(
            ally,
            |h| h.kind.effect_id() == EffectId::WINTERS_CURSE_TAUNT && h.source == Some(cursed),
            |h, _| h.set_ticks_total(total),
        );
        if self.target_of(ally) != Some(cursed) {
            self.set_target(ally, cursed);
        }
        self.ensure_stats(ally);
    }

    fn clear_stale_curse_taunts(&mut self, cursed: Entity, keep: &[Entity]) {
        let stale: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&u| {
                !keep.contains(&u)
                    && self.modifiers.get(u).is_some_and(|m| {
                        m.active().any(|h| {
                            h.kind.effect_id() == EffectId::WINTERS_CURSE_TAUNT
                                && h.source == Some(cursed)
                        })
                    })
            })
            .collect();
        for unit in stale {
            self.remove_stat_modifiers_where(
                unit,
                dotaoss_sim::game::RemovalReason::Expired,
                |h| h.kind.effect_id() == EffectId::WINTERS_CURSE_TAUNT && h.source == Some(cursed),
            );
        }
    }

    fn extend_winters_curse(
        &mut self,
        cursed: Entity,
        caster: Entity,
        idx: usize,
        allies: &[Entity],
    ) {
        let data = &WINTER_WYVERN_WINTERS_CURSE_V;
        let limit = self.lv(caster, &data.max_duration, idx).0;
        let hero_bonus = self.lv(caster, &data.bonus_duration_per_hero, idx).0;
        let creep_bonus = self.lv(caster, &data.bonus_duration_per_creep, idx).0;
        let Some(at) = self
            .winter_wyvern
            .curse_durations
            .iter()
            .position(|duration| duration.target == cursed)
        else {
            return;
        };
        let before = self.winter_wyvern.curse_durations[at].duration_ms;
        for &ally in allies {
            let duration = &self.winter_wyvern.curse_durations[at];
            if duration.duration_ms >= limit || duration.entrants.len() == MAX_CURSE_ENTRANTS {
                break;
            }
            if duration.entrants.contains(&ally) {
                continue;
            }
            let bonus = if self.is_hero(ally) {
                hero_bonus
            } else if self
                .kind
                .get(ally)
                .is_some_and(|&kind| dotaoss_core::kind_def(kind).creep)
            {
                creep_bonus
            } else {
                continue;
            };
            let duration = &mut self.winter_wyvern.curse_durations[at];
            duration.entrants.push(ally);
            duration.duration_ms = (duration.duration_ms + bonus).min(limit);
        }
        let after = self.winter_wyvern.curse_durations[at].duration_ms;
        if after == before {
            return;
        }
        let Some(curse) = self.modifiers.get_mut(cursed).and_then(|mods| {
            mods.iter_mut()
                .find(|m| m.kind.effect_id() == EffectId::WINTERS_CURSE_AURA)
        }) else {
            return;
        };
        // Status resistance shortens the curse as it is laid, and nothing of what its allies add.
        let ticks = |milliseconds| dotaoss_core::Dec(milliseconds).secs().ticks();
        curse.prolong(ticks(after).saturating_sub(ticks(before)));
    }

    /// Per-tick maintenance: Winter's Curse taunt aura
    /// and starting grant / 10:00 unlock tracking for Eldwurm's Edda.
    #[inline(never)]
    pub fn tick_winter_wyvern(&mut self) {
        self.tick_winters_curse();
        self.tick_edda_delivery();
    }

    fn tick_winters_curse(&mut self) {
        let cursed_units: Vec<(Entity, Entity, usize)> = self
            .entities
            .iter()
            .filter_map(|u| {
                let h = self
                    .modifiers
                    .get(u)?
                    .active()
                    .find(|h| h.kind.effect_id() == EffectId::WINTERS_CURSE_AURA)?;
                let caster = h.source.filter(|&c| self.entities.contains(c))?;
                let idx = self.modifiers.cached_radius(h).unwrap_or(0).clamp(0, 2) as usize;
                Some((u, caster, idx))
            })
            .collect();
        self.winter_wyvern.curse_durations.retain(|duration| {
            cursed_units
                .iter()
                .any(|&(target, _, _)| target == duration.target)
        });
        for (cursed, caster, idx) in cursed_units {
            self.apply_winters_curse_taunt_aura(cursed, caster, idx);
        }
    }

    fn edda_cooldown_left(&self) -> u32 {
        let edda_cd = dotaoss_core::item_def(ItemId::ELDWURMS_EDDA).map_or(0, |def| def.cooldown);
        self.schedule()
            .horn
            .saturating_add(edda_cd)
            .saturating_sub(self.clock())
    }

    fn tick_edda_delivery(&mut self) {
        for hero in self.edda_recipients() {
            self.grant_edda(hero);
        }
        let cooldown = self.edda_cooldown_left();
        let granted = self.winter_wyvern.edda_granted.clone();
        for hero in granted {
            if let Some(slot) = self.edda_slot(hero)
                && let Some(bag) = self.inventory.get_mut(hero)
                && let Some(stack) = bag.usable_stack_mut(slot)
            {
                stack.cooldown = cooldown;
            }
        }
    }

    fn edda_recipients(&self) -> Vec<Entity> {
        self.entities
            .iter()
            .filter(|&unit| {
                self.is_non_illusion_hero(unit)
                    && self.passive_active(unit, AbilityId::ELDWURMS_EDDA)
                    && self.has_ability_or_innate(unit, AbilityId::ELDWURMS_EDDA)
                    && !self.winter_wyvern.edda_granted.contains(&unit)
                    && self
                        .abilities
                        .get(unit)
                        .is_none_or(|book| book.edda_skill.is_none())
                    && self.edda_slot(unit).is_none()
            })
            .collect()
    }

    fn grant_edda(&mut self, hero: Entity) {
        if self.winter_wyvern.edda_granted.len() >= MAX_EDDA_GRANTED {
            return;
        }
        let Some(&owner) = self.owner.get(hero) else {
            return;
        };
        let cooldown = self.edda_cooldown_left();
        let mut stack = ItemStack::granted(ItemId::ELDWURMS_EDDA, owner, self.tick, 0);
        stack.cooldown = cooldown;
        if self
            .inventory
            .get_mut(hero)
            .is_some_and(|bag| dotaoss_sim::game::systems::gear::place_innate_neutral(bag, stack))
        {
            self.winter_wyvern.edda_granted.push(hero);
        }
    }

    fn edda_slot(&self, hero: Entity) -> Option<usize> {
        let holder = self.owner.get(hero).copied();
        let bag = self.inventory.get(hero)?;
        if bag.neutral.is_some_and(|n| {
            n.artifact.id == ItemId::ELDWURMS_EDDA
                && !dotaoss_sim::game::systems::gear::item_muted_for_foreign_owner(
                    holder,
                    &n.artifact,
                )
        }) {
            return Some(dotaoss_proto::NEUTRAL_SLOT);
        }
        bag.slots
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .position(|slot| {
                slot.is_some_and(|item| {
                    item.id == ItemId::ELDWURMS_EDDA
                        && !dotaoss_sim::game::systems::gear::item_muted_for_foreign_owner(
                            holder, &item,
                        )
                })
            })
    }

    pub fn edda_permit(&self, hero: Entity, slot: usize) -> Result<EddaPermit, RejectReason> {
        let book = self.abilities.get(hero).ok_or(RejectReason::EmptySlot)?;
        let Some(skill) = book.slot(slot) else {
            return if slot == book.slots.len() && self.native_bar_innate(hero, book).is_some() {
                Err(RejectReason::NotCastable)
            } else {
                Err(RejectReason::EmptySlot)
            };
        };
        if !self.alive(hero)
            || !self.is_non_illusion_hero(hero)
            || !self.physical_inventory(hero)
            || book.edda_skill.is_some()
            || !dotaoss_core::heroes::winter_wyvern::edda_can_upgrade(skill.id)
        {
            return Err(RejectReason::NotCastable);
        }
        let item_slot = self.edda_slot(hero).ok_or(RejectReason::NotCastable)?;
        if self
            .inventory
            .get(hero)
            .and_then(|bag| bag.usable_stack(item_slot))
            .is_some_and(|item| item.cooldown > 0)
        {
            return Err(RejectReason::OnCooldown);
        }
        if !self
            .action_control(hero)
            .allows(dotaoss_core::control::Act::Item)
        {
            return Err(RejectReason::Disabled);
        }
        Ok(EddaPermit {
            hero,
            slot,
            item_slot,
        })
    }

    /// Consumes an Eldwurm's Edda for the ability it is permitted to raise.
    pub fn consume_edda(&mut self, permit: EddaPermit) -> Result<(), Drift> {
        let EddaPermit {
            hero,
            slot,
            item_slot,
        } = permit;
        let gone = Drift::new("the ability an Edda is to raise left its slot");
        let raised = self
            .abilities
            .get(hero)
            .and_then(|book| book.slot(slot))
            .ok_or(gone)?;
        let group = dotaoss_core::learn_group(raised.id);
        self.ensure_stats(hero);
        let level = self.level.get(hero).map_or(1, |level| level.0);
        let attr_bonus = self
            .abilities
            .get(hero)
            .map_or(0, |book| i32::from(book.attribute_bonus));
        let base_int = self.def.get(hero).map_or(Fixed::ZERO, |def| {
            dotaoss_core::attributes_at_level(def.0, level).intelligence
                + Fixed::from_int(dotaoss_core::rules::ATTRIBUTE_BONUS_POINTS * attr_bonus)
        });
        let pct = self.lv_int(hero, &WINTER_WYVERN_ELDWURMS_EDDA_V.tooltip_int_pct, 0);
        let bonus_int = (base_int * Fixed::from_ratio(pct, 100)).to_int() as i16;
        let book = self.abilities.get_mut(hero).ok_or(gone)?;
        book.edda_skill = Some(group);
        for held in &mut book.slots {
            if dotaoss_core::learn_group(held.id) == group {
                held.level += 1;
            }
        }
        if let Some(bag) = self.inventory.get_mut(hero) {
            if item_slot == dotaoss_proto::NEUTRAL_SLOT {
                bag.neutral = None;
            } else if let Some(held) = bag.slot_mut(item_slot) {
                *held = None;
            }
        }
        self.apply_ability_mod(
            hero,
            ModifierKind::stat_mod(
                EffectId::ELDWURMS_EDDA,
                Self::effect_stat(
                    EffectId::ELDWURMS_EDDA,
                    &Laying::unbonused(0).with_kept(&[i32::from(bonus_int)]),
                )
                .delta,
                ModFlags::NONE,
            ),
            Some(hero),
            AbilityId::ELDWURMS_EDDA,
            None,
        );
        self.sync_shard_abilities();
        self.ensure_stats(hero);
        Ok(())
    }

    /// Cleans Winter Wyvern runtime state on Death, Reincarnation, Reset, or Despawn.
    #[inline(never)]
    pub fn teardown_winter_wyvern(&mut self, entity: Entity, full: bool) {
        self.winter_wyvern
            .arctic_burn_hits
            .retain(|&(c, v)| c != entity && v != entity);
        self.winter_wyvern
            .curse_durations
            .retain(|duration| duration.target != entity);
        // Drop any Winter's Curse taunts locked onto `entity` when `entity` leaves play.
        let taunted: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&u| {
                self.modifiers.get(u).is_some_and(|m| {
                    m.active().any(|h| {
                        h.kind.effect_id() == EffectId::WINTERS_CURSE_TAUNT
                            && h.source == Some(entity)
                    })
                })
            })
            .collect();
        for u in taunted {
            self.remove_stat_modifiers_where(u, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == EffectId::WINTERS_CURSE_TAUNT && h.source == Some(entity)
            });
        }
        if full {
            self.winter_wyvern.edda_granted.retain(|&e| e != entity);
        }
    }
}

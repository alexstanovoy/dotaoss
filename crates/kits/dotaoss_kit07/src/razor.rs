use dotaoss_core::{
    AbilityValue, Buff, Dispel as CoreDispel, ModifierKind, Stat, StatDelta, isqrt64, kind_def,
    rules as r,
};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, UnitKind};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::cadence::period_of;
use dotaoss_sim::game::{
    AreaQuery, CastCx, CastResult, DelayedPlasmaField, Hit, Modifier, Pierce, PlasmaFieldRing,
    StaticLink, WENT_OFF, World,
};

#[dotaoss_derive::kit(RazorKit)]
impl World {
    /// How far a Razor's storm reaches while one is up: the radius it was cast with.
    fn eye_of_the_storm_radius(&self, razor: Entity) -> Option<Fixed> {
        let storm = self
            .modifiers
            .get(razor)?
            .active()
            .find(|held| matches!(held.kind, ModifierKind::EyeOfTheStorm { .. }))?;
        self.modifiers.cached_radius(storm).map(r::units)
    }

    fn rz_ticks(&self, u: Entity, v: &AbilityValue, lvl: usize) -> u32 {
        self.talented(u, v, lvl).secs().ticks()
    }

    fn rz_int(&self, u: Entity, v: &AbilityValue, lvl: usize) -> i32 {
        self.talented(u, v, lvl).0 / 1000
    }

    fn slow(&mut self, v: Entity, src: Entity, ab: AbilityId, ef: EffectId, pct: i32, dt: u32) {
        let buff = Buff::flat(&[(Stat::MovePct, -pct)]);
        let kind = dotaoss_sim::game::StatBuff {
            effect: ef,
            buff,
            undispellable: false,
        };
        self.lay_mod(v, kind, src, ab, dt);
    }

    /// Casts Plasma Field: expanding/contracting ring (+ delayed L25 2nd ring at `-30%` damage).
    pub fn cast_plasma_field(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        assert!(lvl <= r::PLASMA_FIELD_DAMAGE_MIN.len());
        let (Some(at), Some(side)) = (
            self.alive(caster).then(|| self.pos(caster)).flatten(),
            self.team.get(caster).copied(),
        ) else {
            return None;
        };
        let slow_dt = self.rz_ticks(caster, r::PLASMA_FIELD_SLOW_DURATION_VALUE, lvl);
        let rad = self.ability_reach_units(caster, AbilityId::PLASMA_FIELD, r::PLASMA_FIELD_RADIUS);
        let base = DelayedPlasmaField::primary(caster, side, at, lvl as u8, rad, slow_dt);
        self.register_owned_record(PlasmaFieldRing::from_delayed(base));
        let delay = self.rz_ticks(caster, r::PLASMA_FIELD_SECOND_RING_DELAY_VALUE, lvl);
        if delay > 0 {
            let cut = self.rz_int(caster, r::PLASMA_FIELD_SECOND_RING_REDUCTION_VALUE, lvl);
            self.register_owned_record(base.second_ring(cut, delay));
        }
        WENT_OFF
    }

    fn next_static_link_token(&self, owner: Entity, target: Entity) -> i32 {
        let in_use = |token: i32| {
            self.razor.links.iter().any(|l| l.token == token)
                || [owner, target].into_iter().any(|unit| {
                    self.modifiers.get(unit).is_some_and(|mods| {
                        mods.active().any(|held| {
                            matches!(
                                held.kind.effect_id(),
                                EffectId::STATIC_LINK_BUFF | EffectId::STATIC_LINK_DEBUFF
                            ) && self.modifiers.cached_radius(held) == Some(token)
                        })
                    })
                })
        };
        (1i32..).find(|&token| !in_use(token)).unwrap_or(1)
    }

    /// Casts Static Link on an enemy hero (pierces debuff immunity, undispellable).
    pub fn cast_static_link(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl, target) = (cast.caster, cast.level, cast.target);
        assert!(lvl <= r::STATIC_LINK_DRAIN_DURATION_TICKS.len());
        let ab = AbilityId::STATIC_LINK;
        let Some((on, false)) =
            self.resolve_ability_unit_target(caster, ab, target, Some(r::STATIC_LINK_RANGE), true)
        else {
            return None;
        };
        if self
            .razor
            .links
            .iter()
            .any(|l| l.owner == caster && l.target == on)
        {
            return None;
        }
        let drain = self.rz_int(caster, r::STATIC_LINK_DRAIN_RATE_VALUE, lvl);
        let as_r = drain.saturating_mul(self.rz_int(
            caster,
            r::STATIC_LINK_ATTACK_SPEED_FACTOR_VALUE,
            lvl,
        ));
        let brk = self.reach_of(caster, r::STATIC_LINK_RANGE) + r::STATIC_LINK_BREAK_BUFFER;
        let token = self.next_static_link_token(caster, on);
        let link = StaticLink::new(
            caster,
            on,
            token,
            drain,
            as_r,
            brk,
            dotaoss_core::ability_rank_value(&r::STATIC_LINK_DRAIN_DURATION_TICKS, lvl),
        );
        self.apply_static_link_mods(&link);
        self.razor.links.push(link);
        WENT_OFF
    }

    /// Casts Eye of the Storm: 30s stacking storm cloud striking every `strike_interval`
    /// (first strike occurs after one full interval, not at `dt = 0`).
    pub fn cast_eye_of_the_storm(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level.min(2));
        assert!(lvl < r::EYE_OF_THE_STORM_DAMAGE.len());
        if !self.alive(caster) {
            return None;
        }
        let step = self
            .rz_ticks(caster, r::EYE_OF_THE_STORM_INTERVAL_VALUE, lvl)
            .clamp(1, 255) as u8;
        let kind = ModifierKind::EyeOfTheStorm {
            level: lvl as u8,
            period: period_of(step),
            next_strike_tick: self.tick.saturating_add(u32::from(step)),
        };
        let radius = self.ability_reach_units(
            caster,
            AbilityId::EYE_OF_THE_STORM,
            r::EYE_OF_THE_STORM_RADIUS,
        );
        self.put_modifier(
            caster,
            Modifier::new(
                kind,
                Some(caster),
                Some(Inflictor::Ability(AbilityId::EYE_OF_THE_STORM)),
                Some(r::EYE_OF_THE_STORM_DURATION_TICKS),
            )
            .with_cached_radius(Some(radius)),
        );
        WENT_OFF
    }

    pub fn on_attack_landed_storm_surge(&mut self, by: Entity, on: Entity) {
        if !self
            .kind
            .get(by)
            .is_some_and(|&k| kind_def(k).structure || k == UnitKind::Ward)
        {
            self.try_trigger_storm_surge(on, by, false);
        }
    }

    pub fn on_targeted_by_spell_storm_surge(
        &mut self,
        commit: dotaoss_sim::game::systems::cast::CastCommit,
    ) {
        let caster = commit.caster;
        if let Some(on) = commit.unit
            && self
                .team
                .get(caster)
                .zip(self.team.get(on))
                .is_some_and(|(a, b)| a != b)
        {
            self.try_trigger_storm_surge(on, caster, true);
        }
    }

    fn try_trigger_storm_surge(&mut self, rz: Entity, src: Entity, guaranteed: bool) {
        let lvl = self.carried_level(rz, AbilityId::STORM_SURGE);
        if lvl == 0
            || !self.alive(rz)
            || !self.passive_active(rz, AbilityId::STORM_SURGE)
            || self.wears_illusion(rz)
        {
            return;
        }
        if !self.razor.storm_surge_ready(rz, self.tick) {
            return;
        }
        let idx = usize::from(lvl - 1);
        let storm_radius = self.eye_of_the_storm_radius(rz);
        let shard = self.has_shard(rz) && storm_radius.is_some();
        if !guaranteed {
            let m = if shard {
                self.rz_int(rz, r::STORM_SURGE_SHARD_CHANCE_MULT_VALUE, idx)
                    .max(1)
            } else {
                1
            };
            let pct = (r::STORM_SURGE_CHANCE_PCT * m).clamp(0, 100) as u32;
            if self.spell_choice_about(rz, src).below(100) >= pct {
                return;
            }
        }
        let cut = if shard {
            self.rz_ticks(rz, r::STORM_SURGE_SHARD_CD_REDUCTION_VALUE, idx)
        } else {
            0
        };
        let cd = r::STORM_SURGE_INTERNAL_CD_TICKS.saturating_sub(cut);
        self.razor
            .set_storm_surge_ready(rz, self.tick.saturating_add(cd));
        let (Some(at), Some(around), Some(side)) =
            (self.pos(rz), self.pos(src), self.team.get(rz).copied())
        else {
            return;
        };
        let mut foes = self.area_targets(
            AreaQuery::enemies(
                side,
                around,
                self.ability_reach(rz, AbilityId::STORM_SURGE, r::STORM_SURGE_RADIUS),
                Pierce::NoBkb,
            )
            .nearest()
            .seeking(rz),
        );
        let hero = self.is_hero(src);
        foes.sort_by_key(|&unit| self.is_hero(unit) != hero);
        if let Some(primary) = foes.iter().position(|&unit| unit == src) {
            foes[..=primary].rotate_right(1);
        }
        foes.truncate(r::STORM_SURGE_TARGET_COUNT);
        if let Some(reach) = storm_radius
            && shard
            && self.rz_int(rz, r::STORM_SURGE_SHARD_HIT_STORM_VALUE, idx) > 0
        {
            for e in self.area_targets(AreaQuery::enemies(side, at, reach, Pierce::NoBkb)) {
                if !foes.contains(&e) {
                    foes.push(e);
                }
            }
        }
        let dmg = self.rz_int(rz, r::STORM_SURGE_DAMAGE_VALUE, idx);
        let pct = self.rz_int(rz, r::STORM_SURGE_SLOW_PCT_VALUE, idx);
        let ab = AbilityId::STORM_SURGE;
        for v in foes {
            let mut hit = Hit::spell_damage(
                Some(rz),
                dotaoss_core::Credit::Ability(ab),
                v,
                dmg,
                DamageKind::Magical,
            )
            .with_flags(dotaoss_core::DamageFlags::REFLECTION);
            hit.spell = false; // Reflected damage: no spell lifesteal, cannot be reflected.
            self.hits.push_back(hit);
            self.slow(
                v,
                rz,
                ab,
                EffectId::STORM_SURGE_SLOW,
                pct,
                r::STORM_SURGE_SLOW_TICKS,
            );
        }
    }

    #[inline(never)]
    pub fn tick_razor(&mut self) {
        self.tick_plasma_fields();
        self.tick_static_links();
        self.tick_eye_of_the_storm();
        let now = self.tick;
        self.razor
            .storm_surge_cds
            .retain(|c| self.entities.contains(c.owner) && c.ready_tick > now);
    }

    fn tick_plasma_fields(&mut self) {
        self.advance_owned_records(|world, ring: &mut DelayedPlasmaField| {
            ring.last_pos = world.pos(ring.owner).unwrap_or(ring.last_pos);
            ring.wait_ticks = ring.wait_ticks.saturating_sub(1);
            if ring.wait_ticks > 0 {
                return true;
            }
            world.register_owned_record(PlasmaFieldRing::from_delayed(*ring));
            false
        });
        let half = r::PLASMA_FIELD_TOTAL_TICKS / 2;
        self.advance_owned_records(|world, ring: &mut PlasmaFieldRing| {
            ring.last_pos = world.pos(ring.owner).unwrap_or(ring.last_pos);
            let cur = dotaoss_core::plasma_field_radius_at(ring.elapsed_ticks, ring.max_radius);
            let out = ring.elapsed_ticks <= half;
            let outer = if out {
                cur + r::PLASMA_FIELD_RING_WIDTH / 2
            } else {
                ring.max_radius + r::PLASMA_FIELD_RING_WIDTH
            };
            let sr = r::units(outer + 64);
            for foe in world.area_targets(AreaQuery::enemies(
                ring.team,
                ring.last_pos,
                sr,
                Pierce::NoBkb,
            )) {
                let Some(fp) = world.pos(foe) else { continue };
                let dist = (isqrt64(ring.last_pos.distance_squared(fp)) >> Fixed::FRAC_BITS) as i32;
                let hull = world.hull.get(foe).map_or(0, |h| h.bound.to_int());
                if !ring.try_mark_hit(out, dist, hull, cur, r::PLASMA_FIELD_RING_WIDTH, foe) {
                    continue;
                }
                // How far the ring has come decides what it does, not how far off its victim is.
                let lvl = usize::from(ring.level);
                let dmg = dotaoss_core::plasma_field_damage(
                    lvl,
                    cur,
                    ring.max_radius,
                    ring.damage_scale_pct,
                );
                let pct = dotaoss_core::plasma_field_slow_pct(lvl, cur, ring.max_radius);
                let ab = AbilityId::PLASMA_FIELD;
                world.magic_hit(ring.owner, ab, foe, dmg);
                world.slow(
                    foe,
                    ring.owner,
                    ab,
                    EffectId::PLASMA_FIELD_SLOW,
                    pct,
                    u32::from(ring.slow_ticks),
                );
            }
            ring.elapsed_ticks += 1;
            ring.elapsed_ticks <= r::PLASMA_FIELD_TOTAL_TICKS
        });
    }

    fn tick_static_links(&mut self) {
        let (mut links, mut done) = (std::mem::take(&mut self.razor.links), Vec::new());
        links.retain_mut(|link| {
            let reach = r::units(link.break_range);
            let ok = self.alive(link.owner)
                && self.alive(link.target)
                && self
                    .pos(link.owner)
                    .zip(self.pos(link.target))
                    .is_some_and(|(a, b)| a.within(b, reach));
            if !ok {
                done.push(*link);
                return false;
            }
            if link.step_drain() {
                self.update_static_link_mods(link);
            }
            if link.elapsed_ticks >= r::STATIC_LINK_DRAIN_LENGTH_TICKS {
                done.push(*link);
                false
            } else {
                true
            }
        });
        self.razor.links = links;
        for link in done {
            self.finish_static_link(link);
        }
    }

    fn apply_static_link_mod_on(
        &mut self,
        unit: Entity,
        effect: EffectId,
        sign: i16,
        link: &StaticLink,
    ) {
        self.remove_modifiers_where_with_extra(
            unit,
            dotaoss_sim::game::RemovalReason::Replaced,
            |held, extra| {
                held.kind.effect_id() == effect && extra.cached_radius == Some(link.token)
            },
        );
        if !self.alive(unit) {
            return;
        }
        let as_per_dmg = if link.drain_rate > 0 {
            (link.as_rate / link.drain_rate).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
        } else {
            0
        };
        let mut per_stack = StatDelta::ZERO;
        per_stack.damage = sign;
        per_stack.attack_speed = sign.saturating_mul(as_per_dmg);
        let stacks = link.stolen_damage.clamp(0, i32::from(u16::MAX)) as u16;
        let dm = ModifierKind::stacks_mod(effect, CoreDispel::No, stacks, u16::MAX, per_stack);
        self.put_stat_modifier(
            unit,
            Modifier::from_delta(
                dm,
                Some(link.owner),
                Some(Inflictor::Ability(AbilityId::STATIC_LINK)),
                Some(link.drain_duration_ticks),
            )
            .with_cached_radius(Some(link.token))
            .with_pierces_immunity(true),
        );
    }

    fn apply_static_link_mods(&mut self, link: &StaticLink) {
        self.apply_static_link_mod_on(link.owner, EffectId::STATIC_LINK_BUFF, 1, link);
        self.apply_static_link_mod_on(link.target, EffectId::STATIC_LINK_DEBUFF, -1, link);
    }

    fn update_static_link_mod_on(
        &mut self,
        unit: Entity,
        effect: EffectId,
        sign: i16,
        link: &StaticLink,
    ) {
        if !self.alive(unit) {
            return;
        }
        let stacks = link.stolen_damage.clamp(0, i32::from(u16::MAX)) as u16;
        let mut updated = false;
        self.modifiers.edit_matching_with_delta(
            unit,
            |held| held.kind.effect_id() == effect,
            |held, extra, _delta| {
                if !updated
                    && extra.cached_radius == Some(link.token)
                    && let ModifierKind::Stacks {
                        stacks: ref mut count,
                        ..
                    } = held.kind
                {
                    *count = stacks;
                    updated = true;
                }
            },
        );
        if updated {
            self.ensure_stats(unit);
        } else {
            self.apply_static_link_mod_on(unit, effect, sign, link);
        }
    }

    fn update_static_link_mods(&mut self, link: &StaticLink) {
        self.update_static_link_mod_on(link.owner, EffectId::STATIC_LINK_BUFF, 1, link);
        self.update_static_link_mod_on(link.target, EffectId::STATIC_LINK_DEBUFF, -1, link);
    }

    fn remove_static_link_mod_on(
        &mut self,
        unit: Entity,
        effect: EffectId,
        token: i32,
        reason: dotaoss_sim::game::RemovalReason,
    ) {
        if self.remove_modifiers_where_with_extra(unit, reason, |held, extra| {
            held.kind.effect_id() == effect && extra.cached_radius == Some(token)
        }) > 0
        {
            self.ensure_stats(unit);
        }
    }

    fn finish_static_link(&mut self, link: StaticLink) {
        if link.stolen_damage > 0 || link.stolen_as > 0 {
            self.apply_static_link_mods(&link);
            return;
        }
        for (u, ef) in [
            (link.owner, EffectId::STATIC_LINK_BUFF),
            (link.target, EffectId::STATIC_LINK_DEBUFF),
        ] {
            self.remove_static_link_mod_on(
                u,
                ef,
                link.token,
                dotaoss_sim::game::RemovalReason::Replaced,
            );
        }
    }

    /// Breaks any active Static Link involving `entity`. On `full_reset` (Hero Demo Reset /
    /// Despawn), strips Static Link modifiers from both endpoints; on death/reincarnation,
    /// preserves earned stolen damage on whichever endpoint remains alive.
    #[inline(never)]
    pub fn teardown_static_links(&mut self, entity: Entity, full_reset: bool) {
        if self.razor.links.is_empty() {
            return;
        }
        let mut broken = Vec::new();
        self.razor.links.retain(|link| {
            if link.owner == entity || link.target == entity {
                broken.push(*link);
                false
            } else {
                true
            }
        });
        for link in broken {
            if full_reset {
                for (u, ef) in [
                    (link.owner, EffectId::STATIC_LINK_BUFF),
                    (link.target, EffectId::STATIC_LINK_DEBUFF),
                ] {
                    self.remove_static_link_mod_on(
                        u,
                        ef,
                        link.token,
                        dotaoss_sim::game::RemovalReason::Teardown,
                    );
                }
            } else {
                // On death/reincarnation, `entity` is leaving the map: strip its Static Link
                // modifier and leave the timed buff/debuff only on the surviving counterpart.
                let (dead_ef, other, other_ef, sign) = if link.owner == entity {
                    (
                        EffectId::STATIC_LINK_BUFF,
                        link.target,
                        EffectId::STATIC_LINK_DEBUFF,
                        -1i16,
                    )
                } else {
                    (
                        EffectId::STATIC_LINK_DEBUFF,
                        link.owner,
                        EffectId::STATIC_LINK_BUFF,
                        1i16,
                    )
                };
                self.remove_static_link_mod_on(
                    entity,
                    dead_ef,
                    link.token,
                    dotaoss_sim::game::RemovalReason::Teardown,
                );
                if link.stolen_damage > 0 || link.stolen_as > 0 {
                    self.apply_static_link_mod_on(other, other_ef, sign, &link);
                } else {
                    self.remove_static_link_mod_on(
                        other,
                        other_ef,
                        link.token,
                        dotaoss_sim::game::RemovalReason::Teardown,
                    );
                }
            }
        }
    }

    fn tick_eye_of_the_storm(&mut self) {
        let (mut due, now) = (Vec::new(), self.tick);
        for entity in self.entities.iter() {
            if !self.alive(entity) {
                continue;
            }
            // The strike timer changes neither derived stats nor carrier membership.
            let Some(on_it) = self.modifiers.get_mut_untracked(entity) else {
                continue;
            };
            for held in on_it.iter_mut() {
                if let ModifierKind::EyeOfTheStorm {
                    level,
                    period,
                    next_strike_tick,
                } = &mut held.kind
                    && now >= *next_strike_tick
                {
                    *next_strike_tick = now.saturating_add(u32::from(period.nearest_ticks()));
                    let left = held.ticks_left.unwrap_or(1);
                    due.push((entity, usize::from(*level), left));
                }
            }
        }
        for (caster, lvl, dt) in due {
            self.eye_of_the_storm_strike(caster, lvl, dt);
        }
    }

    fn eye_of_the_storm_strike(&mut self, caster: Entity, lvl: usize, dt: u32) {
        let (Some(at), Some(side), Some(rad)) = (
            self.pos(caster),
            self.team.get(caster).copied(),
            self.eye_of_the_storm_radius(caster),
        ) else {
            return;
        };
        let scepter = self.has_scepter(caster);
        let linked = self.static_link_target(caster);
        let query = AreaQuery::enemies(side, at, rad, Pierce::Bkb);
        let mut foes = self.area_targets(if scepter {
            query.including_buildings()
        } else {
            query
        });
        foes.retain(|&unit| self.stats.get(unit).is_none_or(|stats| !stats.hides));
        foes.sort_by_key(|&e| {
            (
                Some(e) != linked,
                self.health.get(e).map_or(Fixed::MAX, |h| h.hp),
                e,
            )
        });
        foes.truncate(if scepter { 2 } else { 1 });
        let dmg = r::EYE_OF_THE_STORM_DAMAGE[lvl.min(2)];
        let ab = AbilityId::EYE_OF_THE_STORM;
        let ef = EffectId::EYE_OF_THE_STORM_ARMOR;
        let inf = Some(Inflictor::Ability(ab));
        for target in foes {
            if !self.structure(target) {
                let prev = self.modifiers.get(target).map_or(0, |m| {
                    m.count_of(|count| ModifierKind::Counter {
                        effect: EffectId::EYE_OF_THE_STORM_ARMOR,
                        count,
                    })
                });
                let kind = ModifierKind::Counter {
                    effect: ef,
                    count: prev.saturating_add(1),
                };
                self.put_stat_modifier(
                    target,
                    Modifier::new(kind, Some(caster), inf, Some(dt.max(1)))
                        .with_pierces_immunity(true),
                );
            }
            let blow = Hit::spell_damage(
                Some(caster),
                dotaoss_core::Credit::Ability(ab),
                target,
                dmg,
                DamageKind::Physical,
            );
            self.hits.push_back(blow.with_pierces(true));
        }
    }
}

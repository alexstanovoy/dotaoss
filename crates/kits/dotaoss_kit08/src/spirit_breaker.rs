use dotaoss_core::heroes::spirit_breaker::data::{
    SPIRIT_BREAKER_BULL_RUSH_V, SPIRIT_BREAKER_BULLDOZE_V, SPIRIT_BREAKER_CHARGE_OF_DARKNESS_V,
    SPIRIT_BREAKER_GREATER_BASH_V, SPIRIT_BREAKER_NETHER_STRIKE_V, SPIRIT_BREAKER_PLANAR_POCKET_V,
};
use dotaoss_core::heroes::spirit_breaker::data::{
    SPIRIT_BREAKER_NETHER_STRIKE, SPIRIT_BREAKER_PLANAR_POCKET,
};
use dotaoss_core::heroes::spirit_breaker::stats::BullRushForm;
use dotaoss_core::{
    BarrierKind, Laying, ModFlags, ModifierKind, Odds, StatDelta, clamp_to_map, facing_towards,
    kind_def, move_towards, per_tick, point_along, rules,
};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Fixed, Inflictor, RelocationCause, Target, UnitKind, Vec2,
};
use dotaoss_sim::game::specialist::AttackPrd;
use dotaoss_sim::game::systems::cast_helpers::dist_units;
use dotaoss_sim::game::systems::spirit_breaker::{
    CHARGE_ARRIVAL_RADIUS, CHARGE_RETARGET_RADIUS, GREATER_BASH_PRD_PLACE, NETHER_STRIKE_OFFSET,
};
use dotaoss_sim::game::{
    BarrierStore, CastCx, CastResult, ContactClock, Entity, Hit, MAX_CONTACT_SOURCES, Modifier,
    OptTicks, RemovalReason, UnitOrder, WENT_OFF, World, wire_id,
};

#[dotaoss_derive::kit(SpiritBreakerKit)]
impl World {
    /// Q — Charge of Darkness: fixes sight on an enemy unit anywhere on the map and charges
    /// through all obstacles, bashing enemies along the path and stunning the target on arrival.
    /// Its cooldown, full from the cast, runs once the charge ends.
    pub fn cast_charge_of_darkness(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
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

        // Protect any 1-tick Empowering Haste (`BULL_RUSH`) row from expiring in `tick_modifiers`
        // before `update_charge_speed` pauses it, without inflating `ticks_total`.
        if let Some(mods) = self.modifiers.get_mut(caster) {
            for h in mods.iter_mut() {
                if h.kind.effect_id() == EffectId::BULL_RUSH
                    && let (Some(left), Some(total)) = (h.ticks_left.get(), h.ticks_total.get())
                    && left == 1
                    && left < total
                {
                    h.ticks_left = OptTicks::some(2);
                }
            }
        }

        let charge_mod = Modifier::from_delta(
            ModifierKind::stat_mod(
                EffectId::CHARGE_OF_DARKNESS,
                self.charge_stat(caster, level, 0),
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
            Modifier::from_delta(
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
        WENT_OFF
    }

    pub fn end_charge_of_darkness(&mut self, caster: Entity) {
        let prev_target = self.modifiers.get(caster).and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::CHARGE_OF_DARKNESS)
                .and_then(|h| h.source)
        });
        let removed = self.remove_effect(
            caster,
            RemovalReason::Replaced,
            EffectId::CHARGE_OF_DARKNESS,
        );
        if removed > 0 {
            let lvl = self.carried_level(caster, AbilityId::CHARGE_OF_DARKNESS);
            if let Some(t) = prev_target
                && let Some(pos) = self.pos(t)
                && let Some(side) = self.team.get(caster).copied()
            {
                let idx = dotaoss_core::Rank::learned(lvl).map_or(0, dotaoss_core::Rank::index);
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
    pub fn retarget_charge_on_death(&mut self, fallen: Entity) {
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
                    dotaoss_sim::game::Radius::aoe(CHARGE_RETARGET_RADIUS),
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
                        .iter_mut()
                        .find(|h| h.kind.effect_id() == EffectId::CHARGE_OF_DARKNESS)
                {
                    h.source = Some(new_t);
                }
                self.put_modifier(
                    new_t,
                    Modifier::from_delta(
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

    #[inline(never)]
    pub fn teardown_spirit_breaker(&mut self, entity: Entity, full: bool) {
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
    pub fn cast_bulldoze(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let data = &SPIRIT_BREAKER_BULLDOZE_V;
        let dur = self.lv_ticks(caster, &data.duration, level);
        let barrier = self.lv_int(caster, &data.damage_barrier, level);

        self.remove_effect(caster, RemovalReason::Replaced, EffectId::BULLDOZE);
        let barrier_pool = (barrier > 0)
            .then(|| {
                self.modifiers.create_barrier_pool(
                    [Some(caster), None],
                    Fixed::from_int(barrier),
                    BarrierKind::All,
                )
            })
            .flatten();
        let mut bulldoze = Modifier::from_delta(
            self.laid_mod(EffectId::BULLDOZE, caster, level),
            Some(caster),
            Some(Inflictor::Ability(AbilityId::BULLDOZE)),
            Some(dur),
        );
        if let Some(pool_id) = barrier_pool {
            bulldoze = bulldoze.with_barrier_store(BarrierStore::Pool(pool_id));
        }
        self.put_modifier(caster, bulldoze);
        if let Some(pool_id) = barrier_pool {
            self.modifiers.cleanup_unattached_pool(pool_id);
        }
        self.ensure_stats(caster);
        WENT_OFF
    }

    /// E — Greater Bash passive attack proc (17% PRD chance, 1.2s cooldown, breakable).
    pub fn on_attack_landed_greater_bash(&mut self, atk: Entity, def: Entity) {
        if !self.alive(atk)
            || !self.alive(def)
            || !self.passive_active(atk, AbilityId::GREATER_BASH)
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
    /// knockback, stun, and Empowering Haste (`BULL_RUSH`).
    pub fn apply_greater_bash(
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
        let stun_ticks = self.lv_ticks(caster, &data.duration, idx).max(1);
        let raw_kb = self.lv_int(caster, &data.knockback_distance, idx) * knockback_mult.max(1);
        let kb_ticks = self.lv_ticks(caster, &data.knockback_duration, idx).max(1);

        let kb_mod = Modifier::from_delta(
            ModifierKind::state(EffectId::GREATER_BASH_KNOCKBACK, ModFlags::NONE),
            Some(caster),
            Some(Inflictor::Ability(AbilityId::GREATER_BASH)),
            Some(stun_ticks),
        )
        .with_cached_radius(Some(i32::from(raw_kb > 0)));
        self.put_modifier(target, kb_mod);
        if let Some(from) = self.pos(caster) {
            self.push_unit_away(
                caster,
                target,
                AbilityId::GREATER_BASH,
                from,
                raw_kb,
                kb_ticks,
            );
        }

        let damage = self.greater_bash_damage(caster, idx);
        if damage > dotaoss_core::Damage::ZERO {
            let hit = Hit::spell_damage(
                Some(caster),
                dotaoss_core::Credit::Ability(AbilityId::GREATER_BASH),
                target,
                damage,
                DamageKind::Magical,
            )
            .with_pierces_immunity(true);
            self.hits.push_back(hit);
        }

        self.ensure_stats(target);
    }

    /// What a bash deals: a share of the speed `caster` has with the Empowering Haste of the stuns
    /// he has just laid.
    fn greater_bash_damage(&mut self, caster: Entity, level: usize) -> dotaoss_core::Damage {
        self.ensure_stats(caster);
        let speed = self
            .stats
            .get(caster)
            .map_or(Fixed::ZERO, |stats| stats.move_speed);
        let share = self.lv(caster, &SPIRIT_BREAKER_GREATER_BASH_V.damage, level);
        dotaoss_core::Damage::fixed(speed).ratio(i64::from(share.0), 100_000)
    }

    /// Innate Empowering Haste (`spirit_breaker_bull_rush`): grants stackable unbounded bonus
    /// movement speed whenever Spirit Breaker stuns an enemy (paused during Charge of Darkness).
    pub fn on_spirit_breaker_stun(&mut self, caster: Entity, target: Entity) {
        if !self.alive(caster)
            || !self.passive_active(caster, AbilityId::BULL_RUSH)
            || self.wears_illusion(caster)
            || !self.has_ability_or_innate(caster, AbilityId::BULL_RUSH)
        {
            return;
        }
        let data = &SPIRIT_BREAKER_BULL_RUSH_V;
        let is_hero = self.kind.get(target) == Some(&UnitKind::Hero);
        let dur = if is_hero {
            self.lv_ticks(caster, &data.hero_duration, 0)
        } else {
            self.lv_ticks(caster, &data.creep_duration, 0)
        };
        let speed = {
            let values = self.caster_values(caster);
            let laying = Laying::new(0, &values).with_form(if is_hero {
                BullRushForm::Hero
            } else {
                BullRushForm::Creep
            });
            Self::effect_stat(EffectId::BULL_RUSH, &laying).delta
        };
        if speed.move_speed_bp > 0 && dur > 0 {
            self.put_stat_modifier(
                caster,
                Modifier::from_delta(
                    ModifierKind::stat_mod_stackable(
                        EffectId::BULL_RUSH,
                        speed,
                        ModFlags::UNBOUNDED_SPEED,
                    ),
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::BULL_RUSH)),
                    Some(dur),
                ),
            );
            let speed_pct = (speed.move_speed_bp / 100) as u32;
            if speed_pct > 1 {
                self.put_modifier(
                    caster,
                    Modifier::new(
                        ModifierKind::Counter {
                            effect: EffectId::BULL_RUSH,
                            count: speed_pct - 1,
                        },
                        Some(caster),
                        Some(Inflictor::Ability(AbilityId::BULL_RUSH)),
                        Some(dur),
                    ),
                );
            }
        }
    }

    /// D (Aghanim's Shard) — Planar Pocket: grants Spirit Breaker +50% magic resistance and
    /// redirects enemy hero unit-targeted spells cast on the pocketed hero onto Spirit Breaker.
    pub fn cast_planar_pocket(&mut self, cast: CastCx) -> CastResult {
        let (caster, target) = (cast.caster, cast.target);
        let range = SPIRIT_BREAKER_PLANAR_POCKET
            .cast_range
            .first()
            .copied()
            .unwrap_or(700);
        let uc =
            self.validate_unit_cast(caster, AbilityId::PLANAR_POCKET, target, Some(range), false)?;
        let on = uc.target;
        let own = self.team.get(on) == Some(&uc.side);
        if on == caster {
            return None;
        }
        let dur = self.lv_ticks(caster, &SPIRIT_BREAKER_PLANAR_POCKET_V.duration, 0);

        self.put_modifier(
            caster,
            Modifier::from_delta(
                self.laid_mod(EffectId::PLANAR_POCKET_AURA, caster, 0),
                Some(on),
                Some(Inflictor::Ability(AbilityId::PLANAR_POCKET)),
                Some(dur),
            ),
        );
        if own || !self.blocks_instant_effect(on, false) {
            self.put_modifier(
                on,
                Modifier::from_delta(
                    ModifierKind::state(EffectId::PLANAR_POCKET, ModFlags::NONE),
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::PLANAR_POCKET)),
                    Some(dur),
                ),
            );
        }
        self.ensure_stats(caster);
        self.ensure_stats(on);
        WENT_OFF
    }

    /// Returns the enemy Spirit Breaker holding an active Planar Pocket on `orig` within break range.
    fn planar_pocket_receiver(&self, enemy_caster: Entity, orig: Entity) -> Option<Entity> {
        for sb in self.entities.iter() {
            if sb == orig || !self.alive(sb) || !self.foes(enemy_caster, sb) {
                continue;
            }
            let has_pocket_on_orig = self.modifiers.get(sb).is_some_and(|m| {
                m.active().any(|h| {
                    h.kind.effect_id() == EffectId::PLANAR_POCKET_AURA && h.source == Some(orig)
                })
            }) && self.modifiers.get(orig).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == EffectId::PLANAR_POCKET && h.source == Some(sb))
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
    pub fn redirect_planar_pocket(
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
        let def = dotaoss_core::ability_def(ability)?;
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
                rules::units(
                    self.reach_of(enemy_caster, range)
                        + dotaoss_core::ability_cast_range_buffer(ability),
                ),
            )
        {
            return None;
        }
        self.planar_pocket_receiver(enemy_caster, orig)
            .map(|sb| Target::Unit(wire_id(sb)))
    }

    /// Checks if a unit-targeted item used by `enemy_caster` on `target` is redirected
    /// to a Spirit Breaker via an active Planar Pocket on `target`.
    pub fn redirect_planar_pocket_item(
        &self,
        enemy_caster: Entity,
        def: &dotaoss_core::ItemDef,
        target: Target,
    ) -> Option<Target> {
        if self.kind.get(enemy_caster) != Some(&UnitKind::Hero)
            || !def.behavior.has(dotaoss_core::Behavior::UNIT_TARGET)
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
                Some(dotaoss_core::TargetTeam::Friendly | dotaoss_core::TargetTeam::Both)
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
    pub fn cast_nether_strike(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let ab = AbilityId::NETHER_STRIKE;
        let range = SPIRIT_BREAKER_NETHER_STRIKE
            .cast_range
            .first()
            .copied()
            .unwrap_or(700);
        let Some((on, false)) =
            self.resolve_ability_unit_target(caster, ab, target, Some(range), true)
        else {
            return None;
        };
        if !self.foes(caster, on) {
            return None;
        };
        let (Some(caster_pos), Some(target_pos)) = (self.pos(caster), self.pos(on)) else {
            return None;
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
            let hit = Hit::spell_damage(
                Some(caster),
                dotaoss_core::Credit::Ability(ab),
                on,
                bonus_dmg,
                DamageKind::Magical,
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
        WENT_OFF
    }

    /// Ticks Charge of Darkness movement, pass-through/arrival Greater Bashes, Planar Pocket
    /// tether break distance, and Greater Bash knockback + Scepter cascading bashes.
    #[inline(never)]
    pub fn tick_spirit_breaker(&mut self) {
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
        self.hold_charge_cooldown(caster);

        let cancelled_by_order = self.orders.get(caster).is_some_and(|o| {
            !matches!(o.current, UnitOrder::Idle)
                || o.pending.is_some_and(|p| match p {
                    dotaoss_sim::game::PendingCast::Ability { slot, .. } => {
                        let id = self.ability_in(caster, slot);
                        !matches!(
                            id,
                            AbilityId::CHARGE_OF_DARKNESS
                                | AbilityId::BULLDOZE
                                | AbilityId::PLANAR_POCKET
                        )
                    }
                    dotaoss_sim::game::PendingCast::Item { slot, .. } => self
                        .item_def_in(caster, usize::from(slot.index()))
                        .is_none_or(|d| !d.behavior.has(dotaoss_core::Behavior::IMMEDIATE)),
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

    /// Keeps the cooldown of a charge under way from running: it starts as the charge ends.
    fn hold_charge_cooldown(&mut self, caster: Entity) {
        let ability = AbilityId::CHARGE_OF_DARKNESS;
        let level = self.carried_level(caster, ability);
        let full = self.ability_cooldown(caster, ability, level);
        if let Some(book) = self.abilities.get_mut(caster)
            && let Some(slot) = book.slots.iter_mut().find(|slot| slot.id == ability)
            && slot.cooldown > 0
        {
            slot.cooldown = full.min(slot.cooldown + 1);
        }
    }

    /// What Charge of Darkness gives `caster` at `level` (counted from zero) `elapsed` ticks into
    /// the charge.
    fn charge_stat(&self, caster: Entity, level: usize, elapsed: u32) -> StatDelta {
        let values = self.caster_values(caster);
        let laying = Laying::new(level, &values).with_age(elapsed, 0);
        Self::effect_stat(EffectId::CHARGE_OF_DARKNESS, &laying).delta
    }

    fn update_charge_speed(&mut self, caster: Entity, start_tick: u32) -> usize {
        // Pause Empowering Haste (`BULL_RUSH`) durations during Charge of Darkness without
        // inflating `ticks_total`.
        if let Some(mods) = self.modifiers.get_mut(caster) {
            for h in mods.iter_mut() {
                if h.kind.effect_id() == EffectId::BULL_RUSH
                    && let (Some(left), Some(total)) = (h.ticks_left.get(), h.ticks_total.get())
                    && left > 0
                {
                    h.ticks_left = OptTicks::some((left + 1).min(total));
                }
            }
        }

        let lvl = self
            .carried_level(caster, AbilityId::CHARGE_OF_DARKNESS)
            .max(1);
        let idx = usize::from(lvl - 1);
        let charge = self.charge_stat(caster, idx, self.tick.saturating_sub(start_tick));

        let mut updated = false;
        self.modifiers.edit_matching_with_delta(
            caster,
            |h| {
                matches!(
                    h.kind,
                    ModifierKind::StatMod {
                        effect: EffectId::CHARGE_OF_DARKNESS,
                        ..
                    }
                )
            },
            |_h, _extra, delta| {
                if !updated {
                    *delta = charge;
                    updated = true;
                }
            },
        );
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
                dotaoss_sim::game::Radius::aoe(bash_radius),
                true,
            );
            for enemy in near {
                if enemy != target && !self.has_effect(enemy, EffectId::GREATER_BASH_KNOCKBACK) {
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
            stun.flags.set(
                dotaoss_sim::game::ModifierFlags::SECONDARY_CONTROL,
                gb_lvl > 0,
            );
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
                .find(|h| h.kind.effect_id() == EffectId::PLANAR_POCKET_AURA)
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
            self.remove_effect(
                caster,
                RemovalReason::Replaced,
                EffectId::PLANAR_POCKET_AURA,
            );
            if self.entities.contains(anchor) {
                self.remove_stat_modifiers_where(anchor, RemovalReason::Replaced, |h| {
                    h.kind.effect_id() == EffectId::PLANAR_POCKET && h.source == Some(caster)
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
        let mut current = victim;
        for step in 0..8 {
            let Some(next) = self.step_cascading_bash(current, step == 0) else {
                break;
            };
            current = next;
        }
    }

    fn step_cascading_bash(&mut self, victim: Entity, wait_move_phase: bool) -> Option<Entity> {
        if !self.push.get(victim).is_some_and(|p| {
            p.inflictor == Inflictor::Ability(AbilityId::GREATER_BASH)
                && (!wait_move_phase || self.tick > p.began.saturating_add(1))
        }) {
            return None;
        }
        let (caster, can_cascade) = self.modifiers.get(victim).and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::GREATER_BASH_KNOCKBACK)
                .and_then(|h| Some((h.source?, self.modifiers.cached_radius(h).unwrap_or(0) > 0)))
        })?;
        // Aghanim's Scepter cascading bash when colliding with another enemy unit during knockback.
        if !can_cascade
            || !self.alive(caster)
            || !self.has_scepter(caster)
            || self.has_cascading_bash_cd(victim, caster)
        {
            return None;
        }
        let (victim_pos, side) = (self.pos(victim)?, self.team.get(caster).copied()?);
        let gb_lvl = self.carried_level(caster, AbilityId::GREATER_BASH).max(1);
        let idx = usize::from(gb_lvl - 1);
        let data = &SPIRIT_BREAKER_GREATER_BASH_V;
        let hero_hitbox = self.lv_int(caster, &data.cascading_bashes_hero_hitbox, idx);
        let creep_hitbox = self.lv_int(caster, &data.cascading_bashes_creep_hitbox, idx);
        let other = self.entities.iter().find(|&other| {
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
            let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
            hitbox > 0
                && self
                    .pos(other)
                    .is_some_and(|p| p.within(victim_pos, rules::units(hitbox) + hull))
        })?;
        self.apply_cascading_bash(caster, victim, other, victim_pos, idx);
        Some(other)
    }

    fn apply_cascading_bash(
        &mut self,
        caster: Entity,
        victim: Entity,
        other: Entity,
        victim_pos: Vec2,
        idx: usize,
    ) {
        let data = &SPIRIT_BREAKER_GREATER_BASH_V;
        let cascade_cd = self.lv_ticks(caster, &data.cascading_bash_cooldown, idx);
        self.record_cascading_bash_cd(victim, caster, cascade_cd);
        let at = self.modifiers.get(victim).and_then(|row| {
            row.iter()
                .position(|held| held.kind.effect_id() == EffectId::GREATER_BASH_KNOCKBACK)
        });
        if let Some(at) = at {
            self.modifiers
                .edit_extra(victim, at, |extra| extra.cached_radius = Some(0));
        }
        let stun_ticks = self.lv_ticks(caster, &data.duration, idx).max(1);
        let raw_other_kb = self.lv_int(caster, &data.knockback_distance, idx);
        let kb_ticks = self.lv_ticks(caster, &data.knockback_duration, idx).max(1);
        let other_kb_mod = Modifier::from_delta(
            ModifierKind::state(EffectId::GREATER_BASH_KNOCKBACK, ModFlags::NONE),
            Some(caster),
            Some(Inflictor::Ability(AbilityId::GREATER_BASH)),
            Some(stun_ticks),
        )
        .with_cached_radius(Some(i32::from(raw_other_kb > 0)));
        self.put_modifier(other, other_kb_mod);
        self.push_unit_away(
            caster,
            other,
            AbilityId::GREATER_BASH,
            victim_pos,
            raw_other_kb,
            kb_ticks,
        );
        self.deal_cascading_bash_damage(caster, victim, other, idx);
        self.ensure_stats(other);
    }

    fn deal_cascading_bash_damage(
        &mut self,
        caster: Entity,
        victim: Entity,
        other: Entity,
        idx: usize,
    ) {
        let data = &SPIRIT_BREAKER_GREATER_BASH_V;
        let damage = self.greater_bash_damage(caster, idx);
        let creep = self
            .kind
            .get(other)
            .is_some_and(|&kind| kind_def(kind).creep);
        let other_share = if creep {
            self.lv_int(caster, &data.cascading_bashes_creep_penalty, idx)
                .clamp(0, 100)
        } else {
            100
        };
        let victim_share = self.lv_int(caster, &data.cascading_bashes_damage_multiplier, idx);
        for (on, share) in [(other, other_share), (victim, victim_share)] {
            let dealt = damage.percent(share);
            if dealt > dotaoss_core::Damage::ZERO {
                self.hits.push_back(
                    Hit::spell_damage(
                        Some(caster),
                        dotaoss_core::Credit::Ability(AbilityId::GREATER_BASH),
                        on,
                        dealt,
                        DamageKind::Magical,
                    )
                    .with_pierces_immunity(true),
                );
            }
        }
    }
}

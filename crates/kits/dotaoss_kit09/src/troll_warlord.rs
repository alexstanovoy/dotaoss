use dotaoss_core::heroes::troll_warlord::data::{
    TROLL_WARLORD_BATTLE_TRANCE_V, TROLL_WARLORD_BERSERKERS_RAGE_V, TROLL_WARLORD_FERVOR_V,
    TROLL_WARLORD_SWITCH_STANCE_V, TROLL_WARLORD_WHIRLING_AXES_MELEE_V,
    TROLL_WARLORD_WHIRLING_AXES_RANGED_V,
};
use dotaoss_core::{
    Dispel, Lv, ModFlags, ModifierKind, StatDelta, facing_towards, per_tick, rules,
    segment_distance_squared,
};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Team, UnitKind, Vec2};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::carriers::Carrier;
use dotaoss_sim::game::systems::troll_warlord::{
    BattleTranceLock, FervorTarget, MAX_AXE_CASTS, MAX_AXE_HITS, MAX_FERVOR_TRACKERS,
    MAX_TRANCE_UNITS, WhirlingAxes, whirling_trajectories,
};
use dotaoss_sim::game::{
    Candidates, CastCx, CastResult, Hit, HitEffect, InstantAttackSpec, Modifier, Purpose,
    RemovalReason, UnitOrder, WENT_OFF, World, push_bounded, retain_state,
};

#[dotaoss_derive::kit(TrollWarlordKit)]
impl World {}

#[dotaoss_derive::kit(TrollWarlordKit2)]
impl World {
    #[inline(never)]
    pub fn cleanup_troll_warlord(&mut self, entity: Entity, full: bool) {
        if full && self.has_ability_slot(entity, AbilityId::BATTLE_TRANCE) {
            for ally in self.kit_carrying_heroes() {
                self.remove_modifiers_where(ally, RemovalReason::Teardown, |held| {
                    held.source == Some(entity)
                        && held.kind.effect_id() == EffectId::BATTLE_TRANCE_ALLY
                });
            }
        }
        self.troll_warlord
            .fervor_targets
            .retain(|f| f.owner != entity && f.target != entity);
        self.troll_warlord.axes.retain(|s| s.owner != entity);
        self.troll_warlord.trance_units.retain_mut(|lock| {
            if lock.target == Some(entity) {
                lock.target = None;
            }
            lock.unit != entity
        });
        let in_melee = self.is_troll_melee(entity) && self.is_non_illusion_hero(entity);
        self.remove_modifiers_where(entity, RemovalReason::Consumed, |h| {
            matches!(
                h.kind.effect_id(),
                EffectId::TROLL_MELEE_STANCE | EffectId::FERVOR_STACKS | EffectId::BATTLE_TRANCE
            )
        });
        self.troll_warlord
            .fallen_in_melee
            .retain(|&unit| unit != entity);
        if in_melee && !full {
            self.troll_warlord.fallen_in_melee.push(entity);
        }
    }

    /// Innate — Switch Stance: toggles between Ranged (default) and Melee stance.
    pub fn cast_switch_stance(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        if !self.alive(caster) {
            return None;
        }
        if self.is_troll_melee(caster) {
            self.remove_effect(
                caster,
                RemovalReason::Consumed,
                EffectId::TROLL_MELEE_STANCE,
            );
            self.ensure_stats(caster);
        } else {
            self.take_melee_stance(caster);
        }
        WENT_OFF
    }

    fn take_melee_stance(&mut self, unit: Entity) {
        self.apply_ability_stat_mod(
            unit,
            ModifierKind::Marker {
                effect: EffectId::TROLL_MELEE_STANCE,
            },
            Some(unit),
            AbilityId::SWITCH_STANCE,
            None,
        );
    }

    /// Whoever fell in melee stance is in it again as soon as it is up.
    fn tick_fallen_in_melee(&mut self) {
        let mut fallen = std::mem::take(&mut self.troll_warlord.fallen_in_melee);
        fallen.retain(|&unit| {
            let up = self.alive(unit);
            if up {
                self.take_melee_stance(unit);
            }
            !up
        });
        self.troll_warlord.fallen_in_melee = fallen;
    }

    pub fn cast_whirling_axes_ranged(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let (origin, to, team) =
            self.validate_point_cast(caster, AbilityId::WHIRLING_AXES_RANGED, target, Some(0))?;
        let data = &TROLL_WARLORD_WHIRLING_AXES_RANGED_V;
        let index = level.min(3);
        let ability = AbilityId::WHIRLING_AXES_RANGED;
        let heading = if to == origin {
            self.transform.get(caster).map_or(0, |at| at.facing.brads)
        } else {
            facing_towards(origin, to).brads
        };
        let distance = rules::units(self.lv_int(caster, &data.axe_range, index));
        let speed = per_tick(rules::units(self.lv_int(caster, &data.axe_speed, index)));
        let duration = ((distance.raw + speed.raw - 1) / speed.raw) as u16;
        let debuff = self.whirling_axes_debuff(
            caster,
            ability,
            index,
            EffectId::WHIRLING_AXES_SLOW,
            &TROLL_WARLORD_WHIRLING_AXES_RANGED_V.axe_slow_duration,
        );
        self.store_whirling_axes(WhirlingAxes {
            owner: caster,
            team,
            ability,
            origin,
            heading,
            age: 0,
            duration,
            distance,
            speed,
            spread: self.lv_int(caster, &data.axe_spread, index),
            width: self.lv_aoe(caster, &data.axe_width, index),
            damage: self.lv_int(caster, &data.axe_damage, index),
            debuff: debuff.modifier,
            debuff_delta: debuff.delta.unwrap_or(StatDelta::ZERO),
            dispel_enemy: self.has_scepter(caster),
            hit: Vec::new(),
        });
        WENT_OFF
    }

    pub fn cast_whirling_axes_melee(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let (Some(origin), Some(team)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return None;
        };
        if !self.alive(caster) {
            return None;
        }
        if self.has_scepter(caster) {
            self.dispel(
                caster,
                dotaoss_sim::game::Dispel::Debuffs,
                dotaoss_sim::game::DispelPower::Basic,
            );
        }
        let data = &TROLL_WARLORD_WHIRLING_AXES_MELEE_V;
        let index = level.min(3);
        let ability = AbilityId::WHIRLING_AXES_MELEE;
        let width = self.lv_aoe(caster, &data.hit_radius, index);
        let debuff = self.whirling_axes_debuff(
            caster,
            ability,
            index,
            EffectId::WHIRLING_AXES_BLIND,
            &TROLL_WARLORD_WHIRLING_AXES_MELEE_V.blind_duration,
        );
        self.store_whirling_axes(WhirlingAxes {
            owner: caster,
            team,
            ability,
            origin,
            age: 0,
            spread: 0,
            heading: self.transform.get(caster).map_or(0, |at| at.facing.brads),
            duration: self.lv_ticks(caster, &data.whirl_duration, index) as u16,
            // The outer edge of the axes, not their middle, is what comes as far as `max_range`.
            distance: rules::units(self.lv_aoe(caster, &data.max_range, index) - width),
            width,
            speed: per_tick(rules::units(self.lv_int(
                caster,
                &data.axe_movement_speed,
                index,
            ))),
            damage: self.lv_int(caster, &data.damage, index),
            debuff: debuff.modifier,
            debuff_delta: debuff.delta.unwrap_or(StatDelta::ZERO),
            dispel_enemy: false,
            hit: Vec::new(),
        });
        WENT_OFF
    }

    fn whirling_axes_debuff(
        &self,
        caster: Entity,
        ability: AbilityId,
        index: usize,
        effect: EffectId,
        duration: &Lv,
    ) -> dotaoss_sim::game::ModifierWithExtra {
        let pierces = if ability == AbilityId::WHIRLING_AXES_MELEE {
            &TROLL_WARLORD_WHIRLING_AXES_MELEE_V.pierces_magic_immunity
        } else {
            &TROLL_WARLORD_WHIRLING_AXES_RANGED_V.pierces_magic_immunity
        };
        Modifier::from_delta(
            ModifierKind::stat_mod(
                effect,
                self.laid_stat(effect, caster, index).delta,
                Default::default(),
            ),
            Some(caster),
            Some(Inflictor::Ability(ability)),
            Some(self.lv_ticks(caster, duration, index)),
        )
        .with_pierces_immunity(self.lv_int(caster, pierces, index) > 0)
    }

    fn store_whirling_axes(&mut self, cast: WhirlingAxes) {
        push_bounded(&mut self.troll_warlord.axes, MAX_AXE_CASTS, cast);
    }

    fn pulse_whirling_axes(&mut self, cast: &mut WhirlingAxes, candidates: &Candidates) {
        let melee = cast.ability == AbilityId::WHIRLING_AXES_MELEE;
        let origin = if melee {
            self.pos(cast.owner).unwrap_or(cast.origin)
        } else {
            cast.origin
        };
        let reach = cast.distance + rules::units(cast.width);
        let paths = whirling_trajectories(cast, origin, melee);
        let mut enemies: Vec<_> = self
            .near(cast.owner, origin, reach, candidates)
            .filter(|&enemy| {
                self.kind.get(enemy) != Some(&UnitKind::Roshan)
                    && self.valid_area_enemy(cast.team, enemy, true)
            })
            .collect();
        enemies.sort_unstable();
        for enemy in enemies {
            if cast.hit.len() >= MAX_AXE_HITS {
                break;
            }
            if cast.hit.contains(&enemy) || !self.axes_intersect(enemy, cast.width, &paths) {
                continue;
            }
            cast.hit.push(enemy);
            self.land_whirling_axe(cast, enemy);
        }
        cast.origin = origin;
    }

    fn axes_intersect(&self, enemy: Entity, width: i32, paths: &[(Vec2, Vec2)]) -> bool {
        let Some(at) = self.pos(enemy) else {
            return false;
        };
        let hull = self.hull.get(enemy).map_or(Fixed::ZERO, |hull| hull.bound);
        let radius_squared = (rules::units(width) + hull).squared_raw();
        paths
            .iter()
            .any(|&(from, to)| segment_distance_squared(at, from, to) <= radius_squared)
    }

    fn land_whirling_axe(&mut self, cast: &WhirlingAxes, enemy: Entity) {
        if cast.dispel_enemy && !self.blocks_instant_effect(enemy, cast.debuff.pierces_immunity()) {
            self.dispel_enemy(enemy);
        }
        let hit = Hit::spell_damage(
            Some(cast.owner),
            dotaoss_core::Credit::Ability(cast.ability),
            enemy,
            cast.damage,
            DamageKind::Magical,
        )
        .with_pierces_immunity(cast.debuff.pierces_immunity());
        self.hits.push_back(hit);
        self.put_stat_modifier(
            enemy,
            dotaoss_sim::game::ModifierWithExtra::from(cast.debuff).with_delta(cast.debuff_delta),
        );
    }

    fn proc_berserkers_rage(&mut self, by: Entity, on: Entity, idx: usize) {
        let data = &TROLL_WARLORD_BERSERKERS_RAGE_V;
        let melee = self
            .stats
            .get(by)
            .is_some_and(|s| s.projectile_speed.is_none());
        if melee {
            let chance = self.lv_int(by, &data.ensnare_chance, idx).clamp(0, 100) as u32;
            if chance > 0 && self.rng.global(Purpose::Accuracy).below(100) < chance {
                let dur = self.lv_ticks(by, &data.ensnare_duration, idx).max(1);
                self.lay_stat_mod(
                    on,
                    ModifierKind::state(EffectId::BERSERKERS_RAGE_ENSNARE, Default::default()),
                    by,
                    AbilityId::BERSERKERS_RAGE,
                    dur,
                );
            }
            return;
        }
        let chance = self.lv_int(by, &data.maim_chance, idx).clamp(0, 100) as u32;
        if chance == 0 || self.rng.global(Purpose::Accuracy).below(100) >= chance {
            return;
        }
        let dur = self.lv_ticks(by, &data.maim_duration, idx).max(1);
        let dmg = self.lv_int(by, &data.maim_damage, idx);
        if dmg > 0 {
            self.push_spell_hit(
                Some(by),
                AbilityId::BERSERKERS_RAGE,
                on,
                dmg,
                DamageKind::Physical,
            );
        }
        self.lay_stat_mod(
            on,
            ModifierKind::stat_mod(
                EffectId::BERSERKERS_RAGE_MAIM,
                self.laid_stat(EffectId::BERSERKERS_RAGE_MAIM, by, idx)
                    .delta,
                Default::default(),
            ),
            by,
            AbilityId::BERSERKERS_RAGE,
            dur,
        );
    }

    fn proc_fervor(&mut self, by: Entity, on: Entity, idx: usize) {
        let same_target = self
            .troll_warlord
            .fervor_targets
            .iter()
            .find(|f| f.owner == by)
            .is_some_and(|f| f.target == on);
        if !same_target {
            self.troll_warlord.fervor_targets.retain(|f| f.owner != by);
            push_bounded(
                &mut self.troll_warlord.fervor_targets,
                MAX_FERVOR_TRACKERS,
                FervorTarget {
                    owner: by,
                    target: on,
                },
            );
            self.remove_effect(by, RemovalReason::Consumed, EffectId::FERVOR_STACKS);
            self.ensure_stats(by);
            if self.has_shard(by) {
                self.fire_fervor_shard(by, on, idx, 0);
            }
            return;
        }
        let stacks = self.add_fervor_stacks(by, idx, 1);

        if self.has_shard(by) {
            self.fire_fervor_shard(by, on, idx, stacks);
        }
    }

    /// Puts `added` more stacks of Fervor on `by`, all of them worth what one is now.
    fn add_fervor_stacks(&mut self, by: Entity, rank: usize, added: u16) -> u16 {
        let max_stacks = self.lv_int(by, &TROLL_WARLORD_FERVOR_V.max_stacks, rank);
        let stacks = self.add_modifier_stacks(
            by,
            Some(by),
            Some(Inflictor::Ability(AbilityId::FERVOR)),
            EffectId::FERVOR_STACKS,
            Dispel::No,
            added,
            max_stacks.clamp(1, 100) as u16,
            self.laid_stat(EffectId::FERVOR_STACKS, by, rank).delta,
            None,
        );
        self.ensure_stats(by);
        stacks
    }

    /// A talent or a level learned raises the stacks already there.
    fn refresh_fervor_stacks(&mut self) {
        let wearers = self.snapshot_carrier(Carrier::Effect(EffectId::FERVOR_STACKS), false);
        for &unit in &wearers {
            let Some(rank) = self.carried_level(unit, AbilityId::FERVOR).checked_sub(1) else {
                continue;
            };
            let rank = usize::from(rank).min(3);
            let worth = self.laid_stat(EffectId::FERVOR_STACKS, unit, rank).delta;
            let stale = self.modifiers.get(unit).is_some_and(|on_it| {
                on_it.active().any(|held| {
                    held.kind.effect_id() == EffectId::FERVOR_STACKS
                        && self.modifiers.delta(held) != worth
                })
            });
            if stale {
                self.add_fervor_stacks(unit, rank, 0);
            }
        }
        self.recycle_entity_snapshot(wearers);
    }

    fn fire_fervor_shard(&mut self, by: Entity, on: Entity, index: usize, stacks: u16) {
        let base = self.lv_int(by, &TROLL_WARLORD_FERVOR_V.base_chance, index);
        let per_stack = self.lv_int(
            by,
            &TROLL_WARLORD_FERVOR_V.extra_attack_chance_per_stack,
            index,
        );
        let chance = (base + per_stack * i32::from(stacks)).clamp(0, 100) as u32;
        if chance == 0 || self.rng.global(Purpose::Accuracy).below(100) >= chance {
            return;
        }
        let Some(origin) = self.pos(by) else { return };
        let Some(stats) = self.stats.get(by) else {
            return;
        };
        let stance = &TROLL_WARLORD_SWITCH_STANCE_V;
        let stance_range = if self.is_troll_melee(by) {
            stance.bonus_range.at(0).int()
        } else {
            0
        };
        let attack_range = stats.attack_range.to_int() + stance_range;
        let speed = self
            .def
            .get(by)
            .and_then(|def| def.0.projectile_speed)
            .unwrap_or(
                dotaoss_core::heroes::troll_warlord::data::NPC_DOTA_HERO_TROLL_WARLORD
                    .projectile_speed,
            );
        let buffer = self.lv_int(by, &TROLL_WARLORD_FERVOR_V.range_buffer, index);
        let side = self.team.get(by).copied().unwrap_or(Team::Neutral);
        let enemies = self.enemy_area_targets(
            by,
            origin,
            dotaoss_sim::game::Radius::aoe(attack_range + buffer),
            true,
        );
        let mut visible = enemies
            .iter()
            .copied()
            .filter(|&enemy| self.shows(side, enemy));
        if let Some(target) = visible
            .clone()
            .find(|&enemy| enemy != on)
            .or_else(|| visible.next())
        {
            self.perform_instant_attack_with_effect(
                InstantAttackSpec {
                    projectile_speed: Some(rules::units(speed)),
                    ..InstantAttackSpec::with_procs(
                        by,
                        target,
                        dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::FERVOR),
                    )
                },
                HitEffect::FervorShard,
            );
        }
    }

    pub fn on_attack_landed_troll_warlord(&mut self, by: Entity, on: Entity) {
        if !self.alive(by) || self.wears_illusion(by) {
            return;
        }
        let br_lvl = self.carried_level(by, AbilityId::BERSERKERS_RAGE);
        if br_lvl > 0
            && self.passive_active(by, AbilityId::BERSERKERS_RAGE)
            && self.alive(on)
            && self.foes(by, on)
        {
            self.proc_berserkers_rage(by, on, usize::from(br_lvl - 1).min(3));
        }
        // The first hit on any target resets Fervor. Repeat hits build stacks,
        // including on a structure, a ward or a denied ally.
        let fv_lvl = self.carried_level(by, AbilityId::FERVOR);
        if fv_lvl > 0 && self.passive_active(by, AbilityId::FERVOR) {
            self.proc_fervor(by, on, usize::from(fv_lvl - 1).min(3));
        }
    }

    fn share_battle_trance_with_allies(&mut self, caster: Entity, idx: usize, dur: u32) {
        let Some(side) = self.team.get(caster).copied() else {
            return;
        };
        let allies: Vec<Entity> = self
            .kit_carrying_heroes()
            .into_iter()
            .filter(|&e| e != caster && self.alive(e) && self.team.get(e) == Some(&side))
            .collect();
        let shared = self
            .laid_stat(EffectId::BATTLE_TRANCE_ALLY, caster, idx)
            .delta;
        for ally in allies {
            self.lay_stat_mod(
                ally,
                ModifierKind::stat_mod(EffectId::BATTLE_TRANCE_ALLY, shared, Default::default()),
                caster,
                AbilityId::BATTLE_TRANCE,
                dur,
            );
        }
    }

    /// R — Battle Trance: dispels self, grants AS/MS/SR/Lifesteal, HP >= 1 floor, forced attack.
    pub fn cast_battle_trance(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let idx = level.min(2);
        let data = &TROLL_WARLORD_BATTLE_TRANCE_V;
        let power = if self.lv_int(caster, &data.strong_dispel, idx) > 0 {
            dotaoss_sim::game::DispelPower::Strong
        } else {
            dotaoss_sim::game::DispelPower::Basic
        };
        self.dispel(caster, dotaoss_sim::game::Dispel::Debuffs, power);

        let dur = self.lv_ticks(caster, &data.trance_duration, idx).max(1);
        self.lay_stat_mod(
            caster,
            ModifierKind::stat_mod(
                EffectId::BATTLE_TRANCE,
                self.laid_stat(EffectId::BATTLE_TRANCE, caster, idx).delta,
                Default::default(),
            ),
            caster,
            AbilityId::BATTLE_TRANCE,
            dur,
        );

        if !self
            .troll_warlord
            .trance_units
            .iter()
            .any(|lock| lock.unit == caster)
        {
            push_bounded(
                &mut self.troll_warlord.trance_units,
                MAX_TRANCE_UNITS,
                BattleTranceLock {
                    unit: caster,
                    target: None,
                },
            );
        }
        self.queue.remove(caster);
        self.waiting.remove(caster);
        self.set_order(caster, UnitOrder::Stand);
        let share_pct = self.lv_int(caster, &data.attack_speed_share_percent, idx);
        if share_pct > 0 {
            self.share_battle_trance_with_allies(caster, idx, dur);
        }
        WENT_OFF
    }

    fn tick_whirling_axes(&mut self, candidates: &Candidates) {
        retain_state!(self.troll_warlord.axes, |cast| {
            if cast.ability == AbilityId::WHIRLING_AXES_MELEE && !self.alive(cast.owner) {
                return false;
            }
            cast.age += 1;
            self.pulse_whirling_axes(cast, candidates);
            cast.age < cast.duration
        });
    }

    fn trance_target(&self, lock: BattleTranceLock, candidates: &Candidates) -> Option<Entity> {
        let origin = self.pos(lock.unit)?;
        let side = *self.team.get(lock.unit)?;
        let range = rules::units(self.lv_aoe(lock.unit, &TROLL_WARLORD_BATTLE_TRANCE_V.range, 0));
        let eligible = |enemy| {
            self.valid_area_enemy(side, enemy, true)
                && self.pos(enemy).is_some_and(|at| at.within(origin, range))
                && !self.attack_immune(enemy)
        };
        if let Some(target) = lock.target.filter(|&target| eligible(target)) {
            return Some(target);
        }
        self.near(lock.unit, origin, range, candidates)
            .filter(|&enemy| eligible(enemy) && self.shows(side, enemy))
            .min_by_key(|&enemy| {
                (
                    !self.is_hero(enemy),
                    self.pos(enemy)
                        .map_or(i64::MAX, |at| origin.distance_squared(at)),
                    enemy,
                )
            })
    }

    fn tick_battle_trance_targets(&mut self, candidates: &Candidates) {
        retain_state!(self.troll_warlord.trance_units, |lock| {
            let unit = lock.unit;
            if !self.alive(unit) || !self.has_effect(unit, EffectId::BATTLE_TRANCE) {
                self.clear_trance_attack(unit, lock.target);
                return false;
            }
            let previous = lock.target;
            lock.target = self.trance_target(*lock, candidates);
            if lock.target.is_none() {
                self.clear_trance_attack(unit, previous);
            }
            self.set_trance_attack_states(unit, lock.target.is_some());
            if let Some(target) = lock.target {
                let last_seen = self.pos(target).unwrap_or(Vec2::ZERO);
                if let Some(orders) = self.orders.get_mut(unit) {
                    orders.current = UnitOrder::Attack { target, last_seen };
                }
                self.set_target(unit, target);
            }
            true
        });
    }

    fn clear_trance_attack(&mut self, unit: Entity, target: Option<Entity>) {
        if let Some(orders) = self.orders.get_mut(unit)
            && matches!(orders.current, UnitOrder::Attack { target: old, .. } if Some(old) == target)
        {
            orders.current = UnitOrder::Idle;
            self.target.remove(unit);
        }
    }

    fn set_trance_attack_states(&mut self, unit: Entity, attacking: bool) {
        if let Some(mods) = self.modifiers.get_mut(unit) {
            for held in mods.iter_mut() {
                if let ModifierKind::StatMod {
                    effect: EffectId::BATTLE_TRANCE,
                    flags,
                    ..
                } = &mut held.kind
                {
                    *flags = ModFlags::PHASED.and(ModFlags::UNSLOWABLE).when(attacking);
                }
            }
        }
    }

    #[inline(never)]
    pub fn tick_troll_warlord(&mut self) {
        self.tick_fallen_in_melee();
        self.refresh_fervor_stacks();
        if self.troll_warlord.axes.is_empty() && self.troll_warlord.trance_units.is_empty() {
            return;
        }
        let candidates = self.candidates();
        self.tick_whirling_axes(&candidates);
        self.tick_battle_trance_targets(&candidates);
    }
}

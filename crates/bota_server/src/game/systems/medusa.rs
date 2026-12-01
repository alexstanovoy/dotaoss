//! Medusa (`npc_dota_hero_medusa`) abilities: Split Shot, Mystic Snake, Gorgon's Grasp,
//! Cold Blooded (Shard), Mana Shield (innate), and Stone Gaze.

use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, ability_cooldown,
    cooldown_after, facing_gap, facing_towards, move_towards, per_tick, rules,
};
use bota_proto::{AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target};

use crate::engine::Entity;
use crate::game::{
    GorgonGraspVolley, InstantAttackSpec, MAX_GORGON_GRASPS, MAX_MYSTIC_SNAKES, MAX_STONE_GAZES,
    MysticSnakeFlight, RemovalReason, Stats, StoneGazeActive, StoneGazeWatcher, World,
};
use bota_core::heroes::medusa::data::{
    MEDUSA_GORGON_GRASP_V as GORGON_GRASP_V, MEDUSA_MYSTIC_SNAKE_V as MYSTIC_SNAKE_V,
    MEDUSA_SPLIT_SHOT_V as SPLIT_SHOT_V, MEDUSA_STONE_GAZE_V as STONE_GAZE_V,
};

/// Stone Gaze facing half-angle in brads (`arccos(0.087) ≈ 85°`, `85 * 65536 / 360`).
const STONE_GAZE_HALF_ANGLE_BRADS: u16 = 15_474;

impl World {
    /// Whether `unit` currently has Medusa's Split Shot toggle enabled.
    pub(crate) fn is_split_shot_active(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == Ef::MEDUSA_SPLIT_SHOT)
        })
    }

    /// Q — Split Shot toggle: enables or disables secondary attack arrows.
    pub(crate) fn toggle_split_shot(&mut self, caster: Entity, _level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        if self.is_split_shot_active(caster) {
            self.remove_modifiers_where(caster, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == Ef::MEDUSA_SPLIT_SHOT
            });
            return true;
        }
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::MEDUSA_SPLIT_SHOT,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::SPLIT_SHOT,
            None,
        );
        true
    }

    /// Fires secondary Split Shot projectiles on an attack when Split Shot is toggled on
    /// and the attacker is not broken (supports melee Ability Draft carriers via Medusa's
    /// default projectile speed).
    pub(crate) fn trigger_medusa_split_shot(
        &mut self,
        attacker: Entity,
        primary: Entity,
        stats: Stats,
        speed: Option<Fixed>,
    ) {
        let speed = speed.unwrap_or_else(|| {
            Fixed::from_int(bota_core::heroes::medusa::data::NPC_DOTA_HERO_MEDUSA.projectile_speed)
        });
        if self.broken(attacker) || !self.is_split_shot_active(attacker) {
            return;
        }
        let level_1 = self.carried_level(attacker, Ab::SPLIT_SHOT);
        if level_1 == 0 {
            return;
        }
        let level = usize::from(level_1 - 1);
        let Some(apos) = self.pos(attacker) else {
            return;
        };
        let arrow_count = self
            .lv_int(attacker, &SPLIT_SHOT_V.arrow_count, level)
            .max(0) as usize;
        if arrow_count == 0 {
            return;
        }
        let dmg_mod = self.lv_int(attacker, &SPLIT_SHOT_V.damage_modifier, level);
        let dmg_pct = (100 + dmg_mod).clamp(1, 300);
        let bonus_range = self.lv_int(attacker, &SPLIT_SHOT_V.split_shot_bonus_range, level);
        let reach = stats.attack_range + rules::units(bonus_range);
        let proc_modifiers = self.lv_int(attacker, &SPLIT_SHOT_V.process_procs, level) > 0;
        let attacker_team = self.team.get(attacker);

        let mut candidates: Vec<(i64, u32, Entity)> = self
            .entities
            .iter()
            .filter(|&e| {
                e != primary
                    && self.alive(e)
                    && self.team.get(e).is_some()
                    && self.team.get(e) != attacker_team
                    && self.kind.get(e).is_some_and(|&k| {
                        let def = bota_core::kind_def(k);
                        def.selectable
                            && !def.structure
                            && def.target_class != bota_core::TargetClass::Ward
                    })
                    && self.can_see_of(attacker, e)
                    && !self.is_out_of_world(e)
                    && !self.stats.get(e).is_some_and(|s| s.invulnerable)
                    && !self.attack_immune(e)
                    && self.open_to_attack_from(attacker, e)
                    && self.within_reach(attacker, e, reach)
            })
            .filter_map(|e| Some((self.pos(e)?.distance_squared(apos), e.index().0, e)))
            .collect();
        candidates.sort_by_key(|&(d2, idx, _)| (d2, idx));

        let scale_bp = (dmg_pct * 100).clamp(1, i32::from(u16::MAX)) as u16;
        for (_, _, target) in candidates.into_iter().take(arrow_count) {
            self.perform_instant_attack(InstantAttackSpec {
                proc_modifiers,
                roll_damage: true,
                damage_scale_bp: scale_bp,
                projectile_speed: Some(speed),
                ..InstantAttackSpec::with_procs(attacker, target)
            });
        }
    }

    /// W — Mystic Snake: launches a bouncing snake projectile that escalates Magical damage,
    /// steals max-mana% from enemies, optionally petrifies with Shard/Scepter, and returns mana.
    pub(crate) fn cast_mystic_snake(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::MYSTIC_SNAKE, target, None, false)
        else {
            return false;
        };
        let reflected = self.item_wave_c.reflecting;
        self.launch_mystic_snake(caster, uc.target, level, false, reflected);
        true
    }

    fn launch_mystic_snake(
        &mut self,
        caster: Entity,
        target: Entity,
        level: usize,
        from_cold_blooded: bool,
        reflected: bool,
    ) {
        let (Some(from), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return;
        };
        let speed = self
            .lv_int(caster, &MYSTIC_SNAKE_V.initial_speed, level)
            .max(1);
        let return_speed = self
            .lv_int(caster, &MYSTIC_SNAKE_V.return_speed, level)
            .max(1);
        let bounce_radius = self.lv_int(caster, &MYSTIC_SNAKE_V.radius, level);
        let jump_delay = self
            .lv_ticks(caster, &MYSTIC_SNAKE_V.jump_delay, level)
            .min(u32::from(u16::MAX)) as u16;
        let jumps_left = if from_cold_blooded {
            1
        } else {
            self.lv_int(caster, &MYSTIC_SNAKE_V.snake_jumps, level)
                .clamp(1, 32) as u8
        };
        let base_damage = self.lv_int(caster, &MYSTIC_SNAKE_V.snake_damage, level);
        let scale_pct = self.lv_int(caster, &MYSTIC_SNAKE_V.snake_scale, level);
        let mana_steal_pct = self.lv_int(caster, &MYSTIC_SNAKE_V.snake_mana_steal, level);
        let stone_base_ticks =
            self.lv_ticks(caster, &MYSTIC_SNAKE_V.stone_form_scepter_base, level);
        let stone_inc_ticks =
            self.lv_ticks(caster, &MYSTIC_SNAKE_V.stone_form_scepter_increment, level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        if self.medusa.snakes.len() >= MAX_MYSTIC_SNAKES {
            self.medusa.snakes.remove(0);
        }
        self.medusa.snakes.push(MysticSnakeFlight {
            owner: caster,
            team: side,
            level: level as u8,
            pos: from,
            target,
            returning: false,
            wait_ticks: 0,
            speed_per_tick: per_tick(rules::units(speed)),
            return_speed_per_tick: per_tick(rules::units(return_speed)),
            bounce_radius,
            jump_delay,
            jumps_left,
            bounces_done: 0,
            base_damage,
            scale_pct,
            mana_steal_pct,
            mana_stored: 0,
            damage_amp_bp: amp,
            stone_base_ticks,
            stone_inc_ticks,
            hit: Vec::new(),
            reflected,
            primary_checked: from_cold_blooded,
        });
    }

    /// Shard — Cold Blooded: fires a single-target Mystic Snake back at an enemy caster who
    /// targets the holder with a single-target spell while Cold Blooded is off cooldown.
    pub(crate) fn on_targeted_by_spell_cold_blooded(&mut self, caster: Entity, target: Target) {
        let Target::Unit(id) = target else {
            return;
        };
        let Some(defender) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return;
        };
        if !self.alive(caster)
            || !self.foes(caster, defender)
            || self.broken(defender)
            || self.wears_illusion(defender)
        {
            return;
        }
        let cd_rate = self
            .stats
            .get(defender)
            .map_or(rules::NOMINAL_BP, |s| s.cooldown_rate_bp);
        let wtf = self.wtf;
        let ready = self.abilities.get_mut(defender).is_some_and(|book| {
            let Some(slot) = book
                .slots
                .iter_mut()
                .find(|s| s.id == Ab::COLD_BLOODED && s.level > 0 && s.cooldown == 0)
            else {
                return false;
            };
            let base_cd = ability_cooldown(Ab::COLD_BLOODED, slot.level);
            slot.cooldown = if wtf {
                0
            } else {
                cooldown_after(base_cd, cd_rate)
            };
            true
        });
        if !ready {
            return;
        }
        let snake_level = usize::from(self.carried_level(defender, Ab::MYSTIC_SNAKE).max(1) - 1);
        self.launch_mystic_snake(defender, caster, snake_level, true, true);
    }

    /// E — Gorgon's Grasp: schedules 3 expanding ground rings dealing Magical burst damage and
    /// applying a Basic-dispellable root + Magical DoT to non-debuff-immune enemies.
    pub(crate) fn cast_gorgon_grasp(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((_, to, side)) = self.validate_point_cast(caster, Ab::GORGON_GRASP, target, None)
        else {
            return false;
        };
        let base_radius = self.lv_int(caster, &GORGON_GRASP_V.radius, level);
        let radius_grow = self.lv_int(caster, &GORGON_GRASP_V.radius_grow, level);
        let delay = self
            .lv_ticks(caster, &GORGON_GRASP_V.delay, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let volley_interval = self
            .lv_ticks(caster, &GORGON_GRASP_V.volley_interval, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let volley_count = self
            .lv_int(caster, &GORGON_GRASP_V.volley_count, level)
            .clamp(1, 16) as u8;
        let root_ticks = self
            .lv_ticks(caster, &GORGON_GRASP_V.duration, level)
            .max(1);
        let burst_damage = self.lv_int(caster, &GORGON_GRASP_V.damage, level);
        let dps = self.lv_int(caster, &GORGON_GRASP_V.damage_pers, level);
        let damage_interval = self
            .lv_ticks(caster, &GORGON_GRASP_V.damage_interval, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        if self.medusa.grasps.len() >= MAX_GORGON_GRASPS {
            self.medusa.grasps.remove(0);
        }
        self.medusa.grasps.push(GorgonGraspVolley {
            owner: caster,
            team: side,
            center: to,
            base_radius,
            radius_grow,
            volleys_left: volley_count,
            volleys_done: 0,
            next_volley_in: delay,
            volley_interval,
            burst_damage,
            tick_damage: dps,
            damage_interval,
            root_ticks,
            damage_amp_bp: amp,
        });
        true
    }

    /// R — Stone Gaze: grants bonus movement speed and slows/petrifies enemies looking at the
    /// caster (piercing Debuff Immunity).
    pub(crate) fn cast_stone_gaze(&mut self, caster: Entity, level: usize) -> bool {
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        if !self.alive(caster) {
            return false;
        }
        let duration = self.lv_ticks(caster, &STONE_GAZE_V.duration, level).max(1);
        let radius = self.lv_int(caster, &STONE_GAZE_V.radius, level);
        let speed_boost = self
            .lv_int(caster, &STONE_GAZE_V.speed_boost, level)
            .clamp(0, 300) as i16;
        let slow_pct = self.lv_int(caster, &STONE_GAZE_V.slow, level).clamp(0, 100) as i16;
        let face_ticks_needed = self
            .lv_ticks(caster, &STONE_GAZE_V.face_duration, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let stone_ticks = self
            .lv_ticks(caster, &STONE_GAZE_V.stone_duration, level)
            .max(1);

        self.apply_ability_stat_mod(
            caster,
            Mk::StatMod {
                effect: Ef::STONE_GAZE,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: speed_boost,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::STONE_GAZE,
            Some(duration),
        );

        self.medusa.stone_gazes.retain(|g| g.owner != caster);
        if self.medusa.stone_gazes.len() >= MAX_STONE_GAZES {
            self.medusa.stone_gazes.remove(0);
        }
        self.medusa.stone_gazes.push(StoneGazeActive {
            owner: caster,
            team: side,
            radius,
            remaining_ticks: duration,
            slow_pct,
            face_ticks_needed,
            stone_ticks,
            watchers: Vec::new(),
            petrified: Vec::new(),
        });
        true
    }

    /// Per-tick Medusa update: advances Mystic Snakes, Gorgon's Grasp rings, and Stone Gaze.
    pub(crate) fn tick_medusa(&mut self) {
        self.tick_mystic_snakes();
        self.tick_gorgon_grasps();
        self.tick_stone_gazes();
    }

    fn tick_mystic_snakes(&mut self) {
        if self.medusa.snakes.is_empty() {
            return;
        }
        let snakes = std::mem::take(&mut self.medusa.snakes);
        let mut kept = Vec::with_capacity(snakes.len());
        for mut snake in snakes {
            if snake.returning {
                if self.return_mystic_snake(&mut snake) {
                    kept.push(snake);
                }
                continue;
            }

            if snake.wait_ticks > 0 {
                snake.wait_ticks -= 1;
                if snake.wait_ticks == 0 {
                    if let Some(next_target) = self.next_snake_target(&snake) {
                        snake.target = next_target;
                    } else {
                        snake.returning = true;
                    }
                }
                kept.push(snake);
                continue;
            }

            if !self.alive(snake.target)
                || self.is_out_of_world(snake.target)
                || self.stats.get(snake.target).is_some_and(|s| s.invulnerable)
            {
                if snake.jumps_left > 0
                    && let Some(next_target) = self.next_snake_target(&snake)
                {
                    snake.target = next_target;
                    kept.push(snake);
                } else {
                    snake.returning = true;
                    kept.push(snake);
                }
                continue;
            }

            let Some(tpos) = self.pos(snake.target) else {
                snake.returning = true;
                kept.push(snake);
                continue;
            };
            snake.pos = move_towards(snake.pos, tpos, snake.speed_per_tick);
            if snake.pos != tpos {
                kept.push(snake);
                continue;
            }

            if self.hit_with_mystic_snake(&mut snake) {
                kept.push(snake);
            }
        }
        // Snakes launched while these resolved (a Lotus Orb's reflection, Cold Blooded) fly
        // on after them, within the same bound as any other launch.
        kept.append(&mut self.medusa.snakes);
        let excess = kept.len().saturating_sub(MAX_MYSTIC_SNAKES);
        kept.drain(..excess);
        self.medusa.snakes = kept;
    }

    fn hit_with_mystic_snake(&mut self, snake: &mut MysticSnakeFlight) -> bool {
        let target = snake.target;
        if !snake.primary_checked {
            snake.primary_checked = true;
            if self.check_ability_spell_shield(
                snake.owner,
                target,
                Ab::MYSTIC_SNAKE,
                snake.level + 1,
                snake.team,
                snake.reflected,
            ) {
                return false;
            }
        }

        snake.hit.push(target);
        let dmg_mult = 100 + i32::from(snake.bounces_done) * snake.scale_pct;
        let dmg = (i64::from(snake.base_damage) * i64::from(dmg_mult) / 100) as i32;
        self.push_spell_hit(
            Some(snake.owner),
            Ab::MYSTIC_SNAKE,
            target,
            dmg,
            Dk::Magical,
            snake.damage_amp_bp,
        );

        if self.alive(target) && !self.blocks_instant_effect(target, false) {
            // What the snake brings back is a share of each victim's maximum mana, whatever
            // the victim actually loses.
            if let Some(max_mana) = self.stats.get(target).map(|st| st.max_mana)
                && max_mana > Fixed::ZERO
                && snake.mana_steal_pct > 0
            {
                let steal =
                    (i64::from(max_mana.to_int()) * i64::from(snake.mana_steal_pct) / 100) as i32;
                self.drain_mana(target, Fixed::from_int(steal.max(0)));
                snake.mana_stored = snake.mana_stored.saturating_add(steal.max(0));
            }
            if snake.stone_base_ticks > 0 {
                let stone_ticks = snake
                    .stone_base_ticks
                    .saturating_add(u32::from(snake.bounces_done) * snake.stone_inc_ticks);
                self.apply_stone_gaze_petrify(snake.owner, target, stone_ticks);
            }
        }

        snake.bounces_done = snake.bounces_done.saturating_add(1);
        snake.jumps_left = snake.jumps_left.saturating_sub(1);
        if snake.jumps_left > 0 {
            if snake.jump_delay > 0 {
                snake.wait_ticks = snake.jump_delay;
            } else if let Some(next_target) = self.next_snake_target(snake) {
                snake.target = next_target;
            } else {
                snake.returning = true;
            }
        } else {
            snake.returning = true;
        }
        true
    }

    fn return_mystic_snake(&mut self, snake: &mut MysticSnakeFlight) -> bool {
        if !self.alive(snake.owner) {
            return false;
        }
        let Some(owner_pos) = self.pos(snake.owner) else {
            return false;
        };
        snake.pos = move_towards(snake.pos, owner_pos, snake.return_speed_per_tick);
        if snake.pos == owner_pos {
            if snake.mana_stored > 0
                && let (Some(mp), Some(st)) =
                    (self.mana.get_mut(snake.owner), self.stats.get(snake.owner))
            {
                mp.mana = (mp.mana + Fixed::from_int(snake.mana_stored)).min(st.max_mana);
            }
            return false;
        }
        true
    }

    fn next_snake_target(&self, snake: &MysticSnakeFlight) -> Option<Entity> {
        let mut candidates: Vec<(i64, u32, Entity)> = self
            .enemy_area_targets(snake.owner, snake.pos, snake.bounce_radius, true)
            .into_iter()
            .filter(|e| !snake.hit.contains(e))
            .filter_map(|e| Some((self.pos(e)?.distance_squared(snake.pos), e.index().0, e)))
            .collect();
        candidates.sort_by_key(|&(d2, idx, _)| (d2, idx));
        candidates.first().map(|&(_, _, e)| e)
    }

    fn tick_gorgon_grasps(&mut self) {
        if self.medusa.grasps.is_empty() {
            return;
        }
        let grasps = std::mem::take(&mut self.medusa.grasps);
        let mut kept = Vec::with_capacity(grasps.len());
        for mut g in grasps {
            if g.volleys_left == 0 {
                continue;
            }
            if g.next_volley_in > 1 {
                g.next_volley_in -= 1;
                kept.push(g);
                continue;
            }
            let ring_radius = g.base_radius + i32::from(g.volleys_done) * g.radius_grow;
            let victims = self.enemy_area_targets(g.owner, g.center, ring_radius, true);
            let now_tick = self.tick;
            for enemy in victims {
                self.push_spell_hit(
                    Some(g.owner),
                    Ab::GORGON_GRASP,
                    enemy,
                    g.burst_damage,
                    Dk::Magical,
                    g.damage_amp_bp,
                );
                if self.alive(enemy) {
                    self.apply_ability_mod(
                        enemy,
                        Mk::Periodic {
                            effect: Ef::GORGON_GRASP_ROOT,
                            dispel: CoreDispel::Basic,
                            interval_ticks: g.damage_interval,
                            amount: g.tick_damage,
                            kind: Dk::Magical,
                            is_heal: false,
                            lethal: true,
                            since: now_tick,
                            delta: StatDelta::ZERO,
                            flags: ModFlags::ROOTED.and(ModFlags::REVEALED),
                        },
                        Some(g.owner),
                        Ab::GORGON_GRASP,
                        Some(g.root_ticks),
                    );
                    if !self.blocks_instant_effect(enemy, false) {
                        self.forget_walk(enemy);
                    }
                    self.ensure_stats(enemy);
                }
            }
            g.volleys_done = g.volleys_done.saturating_add(1);
            g.volleys_left = g.volleys_left.saturating_sub(1);
            if g.volleys_left > 0 {
                g.next_volley_in = g.volley_interval;
                kept.push(g);
            }
        }
        self.medusa.grasps = kept;
    }

    fn tick_stone_gazes(&mut self) {
        if self.medusa.stone_gazes.is_empty() {
            return;
        }
        let mut gazes = std::mem::take(&mut self.medusa.stone_gazes);
        gazes.retain_mut(|g| {
            if g.remaining_ticks == 0 || !self.alive(g.owner) {
                return false;
            }
            let Some(mpos) = self.pos(g.owner) else {
                return false;
            };
            g.remaining_ticks -= 1;
            let enemies = self.enemy_area_targets(g.owner, mpos, g.radius, true);
            for enemy in enemies {
                if g.petrified.contains(&enemy) {
                    continue;
                }
                let Some(et) = self.transform.get(enemy).copied() else {
                    continue;
                };
                if et.pos != mpos
                    && facing_gap(et.facing, facing_towards(et.pos, mpos))
                        > STONE_GAZE_HALF_ANGLE_BRADS
                {
                    continue;
                }
                self.apply_ability_mod(
                    enemy,
                    Mk::StatMod {
                        effect: Ef::STONE_GAZE_FACING,
                        dispel: CoreDispel::No,
                        stackable: false,
                        delta: StatDelta {
                            move_speed_pct: -g.slow_pct,
                            attack_speed: -g.slow_pct,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    },
                    Some(g.owner),
                    Ab::STONE_GAZE,
                    Some(2),
                );
                let ticks = if let Some(w) = g.watchers.iter_mut().find(|w| w.victim == enemy) {
                    w.face_ticks = w.face_ticks.saturating_add(1);
                    w.face_ticks
                } else {
                    g.watchers.push(StoneGazeWatcher {
                        victim: enemy,
                        face_ticks: 1,
                    });
                    1
                };
                if ticks >= g.face_ticks_needed {
                    g.petrified.push(enemy);
                    self.remove_modifiers_where(enemy, RemovalReason::Consumed, |h| {
                        h.kind.effect_id() == Ef::STONE_GAZE_FACING && h.source == Some(g.owner)
                    });
                    self.apply_stone_gaze_petrify(g.owner, enemy, g.stone_ticks);
                } else {
                    self.ensure_stats(enemy);
                }
            }
            g.remaining_ticks > 0
        });
        self.medusa.stone_gazes = gazes;
    }

    fn apply_stone_gaze_petrify(&mut self, caster: Entity, target: Entity, stone_ticks: u32) {
        if !self.alive(target) {
            return;
        }
        if self.wears_illusion(target) {
            self.kill_illusion(caster, target, Inflictor::Ability(Ab::STONE_GAZE));
            return;
        }
        self.apply_ability_mod(
            target,
            Mk::StatMod {
                effect: Ef::STONE_GAZE_STONE,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::STUNNED,
            },
            Some(caster),
            Ab::STONE_GAZE,
            Some(stone_ticks),
        );
        self.forget_walk(target);
        self.ensure_stats(target);
    }

    pub(crate) fn teardown_medusa(&mut self, entity: Entity, full: bool) {
        self.medusa.stone_gazes.retain(|g| g.owner != entity);
        for g in &mut self.medusa.stone_gazes {
            g.watchers.retain(|w| w.victim != entity);
            g.petrified.retain(|&v| v != entity);
        }
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                Ef::STONE_GAZE | Ef::STONE_GAZE_FACING | Ef::STONE_GAZE_STONE
            )
        });
        if full {
            self.medusa.snakes.retain(|s| s.owner != entity);
            self.medusa.grasps.retain(|g| g.owner != entity);
            self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == Ef::MEDUSA_SPLIT_SHOT
            });
        }
    }
}

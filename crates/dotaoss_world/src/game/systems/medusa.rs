//! Medusa (`npc_dota_hero_medusa`) abilities: Split Shot, Mystic Snake, Gorgon's Grasp,
//! Cold Blooded (Shard), Mana Shield (innate), and Stone Gaze.

use dotaoss_core::{
    ModFlags, ModifierKind as Mk, StatDelta, ability_cooldown, clamp_to_map, cooldown_after,
    cos_str_to_brads, facing_gap, facing_towards, move_towards, per_tick, point_ahead, point_along,
    rules,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target,
};

use crate::engine::Entity;
use crate::game::{
    GorgonGraspVolley, InstantAttackSpec, MAX_GORGON_GRASPS, MAX_MYSTIC_SNAKES, MAX_STONE_GAZES,
    MysticSnakeFlight, RemovalReason, Stats, StoneGazeActive, StoneGazeWatcher, World,
};
use dotaoss_core::heroes::medusa::data::{
    MEDUSA_GORGON_GRASP_V as GORGON_GRASP_V, MEDUSA_MYSTIC_SNAKE_V as MYSTIC_SNAKE_V,
    MEDUSA_SPLIT_SHOT_V as SPLIT_SHOT_V, MEDUSA_STONE_GAZE_V as STONE_GAZE_V,
    MEDUSA_STONE_GAZE_VISION_CONE_RAW,
};

/// Stone Gaze facing half-angle in brads, hoisted from exact VPK `vision_cone` (`"0.08715"` ->
/// `15474` brads = `85.00°`) without milli truncation.
const STONE_GAZE_HALF_ANGLE_BRADS: u16 = cos_str_to_brads(MEDUSA_STONE_GAZE_VISION_CONE_RAW);
const _: () = assert!(STONE_GAZE_V.vision_cone.first().0 == 87);

/// Maximum retaliation distance for Cold Blooded (7.42a).
const COLD_BLOODED_RANGE: i32 = 2_000;

impl World {
    /// Whether `unit` currently has Medusa's Split Shot toggle enabled.
    pub(crate) fn is_split_shot_active(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == Ef::MEDUSA_SPLIT_SHOT)
        })
    }

    /// Q — Split Shot toggle: enables or disables secondary attack arrows and applies
    /// Split Shot's outgoing attack damage modifier to primary and secondary arrows alike.
    pub(crate) fn toggle_split_shot(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        if self.is_split_shot_active(caster) {
            self.remove_stat_modifiers_where(caster, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == Ef::MEDUSA_SPLIT_SHOT
            });
            return true;
        }
        self.apply_ability_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::MEDUSA_SPLIT_SHOT,
                self.laid_stat(Ef::MEDUSA_SPLIT_SHOT, caster, level).delta,
                ModFlags::NONE,
            ),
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
            Fixed::from_int(
                dotaoss_core::heroes::medusa::data::NPC_DOTA_HERO_MEDUSA.projectile_speed,
            )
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
        let expected_mod = Mk::stat_mod(
            Ef::MEDUSA_SPLIT_SHOT,
            self.laid_stat(Ef::MEDUSA_SPLIT_SHOT, attacker, level).delta,
            ModFlags::NONE,
        );
        if self.modifiers.get(attacker).is_some_and(|m| {
            m.active().any(|h| {
                h.kind.effect_id() == Ef::MEDUSA_SPLIT_SHOT
                    && (h.kind != expected_mod.kind
                        || self.modifiers.delta(h) != expected_mod.delta)
            })
        }) {
            self.apply_ability_stat_mod(
                attacker,
                expected_mod,
                Some(attacker),
                Ab::SPLIT_SHOT,
                None,
            );
        }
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
                        let def = dotaoss_core::kind_def(k);
                        def.selectable
                            && !def.structure
                            && def.target_class != dotaoss_core::TargetClass::Ward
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

        // Outgoing attack damage reduction is carried by `Ef::MEDUSA_SPLIT_SHOT`, so primary and
        // secondary arrows share the same reduced damage without double-scaling.
        for (_, _, target) in candidates.into_iter().take(arrow_count) {
            self.perform_instant_attack(InstantAttackSpec {
                proc_modifiers,
                roll_damage: true,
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
        // 7.42a: only Cold Blooded (Shard counter-snake) petrifies; normal Mystic Snake does not.
        let stone_base_ticks = if from_cold_blooded {
            self.lv_ticks(caster, &MYSTIC_SNAKE_V.stone_form_scepter_base, level)
        } else {
            0
        };
        let stone_inc_ticks = 0;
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
    pub(super) fn on_targeted_by_spell_cold_blooded(&mut self, commit: super::cast::CastCommit) {
        let Some(defender) = commit.unit.filter(|&unit| self.alive(unit)) else {
            return;
        };
        let caster = commit.caster;
        let range = i64::from(rules::units(COLD_BLOODED_RANGE).raw);
        if !self.alive(caster)
            || !self.foes(caster, defender)
            || self.broken(defender)
            || self.wears_illusion(defender)
            || commit
                .distance_squared
                .is_none_or(|distance| distance > range * range)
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
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::GORGON_GRASP, target, None)
        else {
            return false;
        };
        let base_radius = self.lv_int(caster, &GORGON_GRASP_V.radius, level);
        let radius_grow = self.lv_int(caster, &GORGON_GRASP_V.radius_grow, level);
        let spread_pct = self.lv_int(caster, &GORGON_GRASP_V.volley_spread_pct, level);
        let mut landing = self.lv(caster, &GORGON_GRASP_V.delay, level).secs();
        let interval = self
            .lv(caster, &GORGON_GRASP_V.volley_interval, level)
            .secs();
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

        let forward = if from == to {
            let facing = self
                .transform
                .get(caster)
                .map_or(Angle::default(), |t| t.facing);
            point_ahead(to, facing, Fixed::ONE)
        } else {
            to + (to - from)
        };
        // The cast point centers the second volley. Each gap scales with
        // the preceding volley's radius, including the gap behind the aim.
        let mut offset = -base_radius;
        for index in 0..volley_count {
            let step = rules::units(offset).scale_pct(spread_pct);
            let center = clamp_to_map(point_along(to, forward, step));
            if self.medusa.grasps.len() >= MAX_GORGON_GRASPS {
                self.medusa.grasps.remove(0);
            }
            self.medusa.grasps.push(GorgonGraspVolley {
                owner: caster,
                team: side,
                center,
                base_radius,
                radius_grow,
                volleys_left: 1,
                volleys_done: index,
                next_volley_in: landing.ticks().clamp(1, u32::from(u16::MAX)) as u16,
                volley_interval: interval.ticks().clamp(1, u32::from(u16::MAX)) as u16,
                burst_damage,
                tick_damage: dps,
                damage_interval,
                root_ticks,
                damage_amp_bp: amp,
                struck: Default::default(),
            });
            offset += base_radius + i32::from(index) * radius_grow;
            // Round each landing once, since 250 ms spans 7.5 ticks.
            landing.0 = landing.0.saturating_add(interval.0);
        }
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
        let slow_pct = -self
            .laid_stat(Ef::STONE_GAZE_FACING, caster, level)
            .delta
            .move_speed_pct;
        let face_ticks_needed = self
            .lv_ticks(caster, &STONE_GAZE_V.face_duration, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let stone_ticks = self
            .lv_ticks(caster, &STONE_GAZE_V.stone_duration, level)
            .max(1);

        self.apply_ability_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::STONE_GAZE,
                self.laid_stat(Ef::STONE_GAZE, caster, level).delta,
                ModFlags::NONE,
            ),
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
    #[inline(never)]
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
            // 7.42a: Mystic Snake restores mana to Medusa based on each target's max mana without
            // draining the target's mana pool.
            if let Some(max_mana) = self.stats.get(target).map(|st| st.max_mana)
                && max_mana > Fixed::ZERO
                && snake.mana_steal_pct > 0
            {
                let steal =
                    (i64::from(max_mana.to_int()) * i64::from(snake.mana_steal_pct) / 100) as i32;
                snake.mana_stored = snake.mana_stored.saturating_add(steal.max(0));
            }
            if snake.stone_base_ticks > 0 {
                self.apply_stone_gaze_petrify(snake.owner, target, snake.stone_base_ticks);
            }
        }

        snake.bounces_done = snake.bounces_done.saturating_add(1);
        snake.jumps_left = snake.jumps_left.saturating_sub(1);
        let base_speed = self
            .lv_int(
                snake.owner,
                &MYSTIC_SNAKE_V.initial_speed,
                usize::from(snake.level),
            )
            .max(1);
        let next_speed = base_speed * (100 + snake.scale_pct * i32::from(snake.bounces_done)) / 100;
        snake.speed_per_tick = per_tick(rules::units(next_speed.max(1)));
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
            self.restore_mana_from_ability(
                snake.owner,
                snake.owner,
                Ab::MYSTIC_SNAKE,
                Fixed::from_int(snake.mana_stored),
            );
            return false;
        }
        true
    }

    fn next_snake_target(&self, snake: &MysticSnakeFlight) -> Option<Entity> {
        let mut candidates: Vec<(i64, u32, Entity)> = self
            .enemy_area_targets(
                snake.owner,
                snake.pos,
                crate::game::Radius::aoe(snake.bounce_radius),
                true,
            )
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
        let mut grasps = std::mem::take(&mut self.medusa.grasps);
        let mut kept = Vec::with_capacity(grasps.len());
        let mut newly_struck: Vec<(Entity, u8, Entity)> = Vec::new();
        for mut g in grasps.drain(..) {
            if g.volleys_left == 0 {
                continue;
            }
            if g.next_volley_in > 1 {
                g.next_volley_in -= 1;
                kept.push(g);
                continue;
            }
            let ring_radius = g.base_radius + i32::from(g.volleys_done) * g.radius_grow;
            let victims = self.enemy_area_targets(
                g.owner,
                g.center,
                crate::game::Radius::aoe(ring_radius),
                true,
            );
            let now_tick = self.tick;
            for enemy in victims.into_iter().filter(|&enemy| g.struck.insert(enemy)) {
                newly_struck.push((g.owner, g.volleys_done, enemy));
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
                        Mk::periodic(
                            Ef::GORGON_GRASP_ROOT,
                            g.damage_interval,
                            g.tick_damage,
                            Dk::Magical,
                            false,
                            true,
                            now_tick,
                            dotaoss_core::PeriodicStats::ZERO,
                            ModFlags::ROOTED.and(ModFlags::REVEALED),
                        ),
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
        for (owner, done, enemy) in newly_struck {
            for pending in &mut kept {
                if pending.owner == owner && pending.volleys_done > done {
                    pending.struck.insert(enemy);
                }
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
            let enemies =
                self.enemy_area_targets(g.owner, mpos, crate::game::Radius::aoe(g.radius), true);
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
                    Mk::stat_mod(
                        Ef::STONE_GAZE_FACING,
                        StatDelta {
                            move_speed_pct: -g.slow_pct,
                            attack_speed: -g.slow_pct,
                            ..StatDelta::ZERO
                        },
                        ModFlags::NONE,
                    ),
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
            self.destroy_illusion_on_spell(caster, target, Inflictor::Ability(Ab::STONE_GAZE));
            return;
        }
        self.apply_ability_mod(
            target,
            Mk::state(Ef::STONE_GAZE_STONE, ModFlags::STUNNED),
            Some(caster),
            Ab::STONE_GAZE,
            Some(stone_ticks),
        );
        self.forget_walk(target);
        self.ensure_stats(target);
    }

    #[inline(never)]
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

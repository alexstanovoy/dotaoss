use dotaoss_core::heroes::sand_king::EPICENTER_SHARD_SLOW_DIVISOR;
use dotaoss_core::heroes::sand_king::data::{
    SANDKING_BURROWSTRIKE_V, SANDKING_CAUSTIC_FINALE_V, SANDKING_EPICENTER_V,
    SANDKING_SAND_STORM_V, SANDKING_SCORPION_STRIKE_V,
};
use dotaoss_core::{
    ModFlags, ModifierKind, StatDelta, clamp_to_map, facing_towards, move_towards, per_tick,
    percent_to_bp, rules,
};
use dotaoss_proto::RelocationCause;
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Team, Vec2};
use dotaoss_sim::engine::TeardownPolicy;
use dotaoss_sim::game::systems::sand_king::{
    ActiveEpicenter, ActiveSandStorm, BurrowstrikeTrail, BurrowstrikeTunnel, EpicenterShardTimer,
    MAX_BURROWSTRIKES, MAX_EPICENTERS, MAX_SAND_STORMS, MAX_SHARD_TIMERS, STINGER_ITEM_POTENCY,
};
use dotaoss_sim::game::{
    CastCx, CastResult, Entity, GroundZone, Hit, InstantAttackSpec, OwnedEffect, OwnedLifetime,
    RelocateSpec, RemovalReason, WENT_OFF, World, push_bounded, retain_growing_state, retain_state,
};

#[dotaoss_derive::kit(SandKingKit)]
impl World {
    /// Q — Burrowstrike: burrows to target point/unit along a line, dealing Magical damage
    /// (hits BKB), stunning non-BKB enemies, and applying Caustic Finale.
    pub fn cast_burrowstrike(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let ab = AbilityId::BURROWSTRIKE;
        let (from, raw_to, side) = self.validate_point_cast(caster, ab, target, Some(0))?;
        let idx = level.min(3);
        let data = &SANDKING_BURROWSTRIKE_V;
        let max_range = self.reach_of(caster, self.lv_int(caster, &data.ability_cast_range, idx));
        let clamped_to = if from.within(raw_to, rules::units(max_range)) {
            raw_to
        } else {
            clamp_to_map(move_towards(from, raw_to, rules::units(max_range)))
        };
        let dest = self.settle_landing_for(caster, clamped_to).at;
        if let Some(tr) = self.transform.get_mut(caster)
            && dest != from
        {
            tr.facing = facing_towards(from, dest);
        }
        self.schedule_burrowstrike_trail(caster, side, idx, from, dest);
        let mut hit = Vec::new();
        self.hit_burrowstrike_targets(caster, side, idx, from, from, &mut hit);
        if dest == from {
            self.finish_burrowstrike_surface(caster, dest);
            return WENT_OFF;
        }
        let speed = self.lv_int(caster, &data.burrow_speed, idx).max(1);
        self.cancel_displaced_motion(caster);
        let from = self.pos(caster).unwrap_or(from);
        self.forget_walk(caster);
        self.sand_king.tunnels.retain(|t| t.caster != caster);
        push_bounded(
            &mut self.sand_king.tunnels,
            MAX_BURROWSTRIKES,
            BurrowstrikeTunnel {
                caster,
                team: side,
                idx: idx as u8,
                caster_pos: from,
                front: from,
                to: dest,
                speed,
                surface: true,
                hit,
            },
        );
        WENT_OFF
    }

    fn finish_burrowstrike_surface(&mut self, caster: Entity, dest: Vec2) {
        if !self.alive(caster) {
            return;
        }
        let blink = RelocateSpec {
            cause: RelocationCause::Blink,
            ..Default::default()
        };
        let landed = self
            .acting_as(Inflictor::Ability(AbilityId::BURROWSTRIKE), |world| {
                world.relocate_unit(caster, dest, blink)
            })
            .landing();
        if let Some(landing) = landed {
            self.finish_burrowstrike_sand_storm(caster, landing);
        }
    }

    fn tick_burrowstrike_tunnels(&mut self) {
        retain_growing_state!(self.sand_king.tunnels, |tunnel| {
            if !self.alive(tunnel.caster) {
                return false;
            }
            if tunnel.surface && self.burrowstrike_displaced(tunnel.caster, tunnel.caster_pos) {
                tunnel.surface = false;
            }
            let prev = tunnel.front;
            let step = per_tick(rules::units(tunnel.speed));
            let next = move_towards(prev, tunnel.to, step);
            tunnel.front = next;
            self.hit_burrowstrike_targets(
                tunnel.caster,
                tunnel.team,
                usize::from(tunnel.idx),
                prev,
                next,
                &mut tunnel.hit,
            );
            if next == tunnel.to {
                if tunnel.surface {
                    self.finish_burrowstrike_surface(tunnel.caster, tunnel.to);
                }
                false
            } else {
                true
            }
        });
    }

    fn hit_burrowstrike_targets(
        &mut self,
        caster: Entity,
        side: Team,
        idx: usize,
        from: Vec2,
        to: Vec2,
        already_hit: &mut Vec<Entity>,
    ) {
        let ab = AbilityId::BURROWSTRIKE;
        let data = &SANDKING_BURROWSTRIKE_V;
        let width = self.lv_int(caster, &data.burrow_width, idx);
        let stun_ticks = self.lv_ticks(caster, &data.burrow_duration, idx).max(1);
        let air_ticks = self.lv_ticks(caster, &data.burrow_anim_time, idx);
        let damage = self.lv_int(caster, &data.ability_damage, idx);
        let widened_w = self.ability_reach(caster, AbilityId::BURROWSTRIKE, width);

        let victims = self.area_targets_along(
            dotaoss_sim::game::AreaQuery::enemies(
                side,
                from,
                widened_w,
                dotaoss_sim::game::Pierce::Bkb,
            ),
            to,
        );
        for e in victims {
            if already_hit.contains(&e) {
                continue;
            }
            already_hit.push(e);
            self.lay_stat_mod(
                e,
                ModifierKind::state(EffectId::BURROWSTRIKE_STUN, ModFlags::NONE),
                caster,
                ab,
                stun_ticks,
            );
            // The impact clock belongs to the victim and is independent of stun resistance.
            let entity = self.spawn();
            let impact = OwnedEffect::Lifetime(OwnedLifetime {
                entity,
                fires_at: self.tick.saturating_add(air_ticks),
                on_fire: Some(Hit::spell_damage(
                    Some(caster),
                    dotaoss_core::Credit::Ability(ab),
                    e,
                    damage,
                    DamageKind::Magical,
                )),
            });
            let team = self.team.get(e).copied().unwrap_or(Team::Neutral);
            if !self.register_owned_effect(e, team, TeardownPolicy::UNTIL_DEATH, impact) {
                self.despawn(entity);
            }
            if self.is_hero_or_creep_hero(e) {
                self.apply_caustic_finale(caster, e);
            }
        }
    }

    fn schedule_burrowstrike_trail(
        &mut self,
        caster: Entity,
        team: Team,
        idx: usize,
        from: Vec2,
        to: Vec2,
    ) {
        let stinger_level = self.carried_level(caster, AbilityId::SCORPION_STRIKE);
        if !self.has_scepter(caster) || self.sand_king.trails.len() == MAX_BURROWSTRIKES {
            return;
        }
        let data = &SANDKING_BURROWSTRIKE_V;
        let radius = self.lv_int(caster, &data.spine_radius, idx);
        let delay = self.lv_ticks(caster, &data.spine_duration, idx);
        let damage_pct = self.lv_int(caster, &data.spine_damage_pct, idx);
        self.sand_king.trails.push(BurrowstrikeTrail {
            caster,
            team,
            from,
            to,
            radius,
            damage_pct,
            stinger_level,
            pulse_tick: self.tick.saturating_add(delay),
        });
    }

    fn tick_burrowstrike_trails(&mut self) {
        let mut index = 0;
        while let Some(&trail) = self.sand_king.trails.get(index) {
            if self.tick < trail.pulse_tick {
                index += 1;
                continue;
            }
            self.sand_king.trails.remove(index);
            let radius = self.ability_reach(trail.caster, AbilityId::BURROWSTRIKE, trail.radius);
            let learned = trail
                .stinger_level
                .checked_sub(1)
                .map(|l| usize::from(l).min(3));
            for target in self.area_targets_along(
                dotaoss_sim::game::AreaQuery::enemies(
                    trail.team,
                    trail.from,
                    radius,
                    dotaoss_sim::game::Pierce::Bkb,
                ),
                trail.to,
            ) {
                if let Some(level) = learned {
                    self.stinger_attack(trail.caster, target, level, true, trail.damage_pct);
                } else {
                    self.stinger_spine_attack_unlearned(trail.caster, target, trail.damage_pct);
                }
            }
        }
    }

    fn stinger_spine_attack_unlearned(&mut self, caster: Entity, v: Entity, damage_pct: i32) {
        self.perform_instant_attack(InstantAttackSpec {
            true_strike: true,
            can_miss: false,
            roll_damage: true,
            post_scale_bonus_damage: 0,
            damage_scale_bp: (100 * damage_pct) as u16,
            item_potency: Some(STINGER_ITEM_POTENCY),
            reveal_attacker: true,
            ..InstantAttackSpec::with_procs(caster, v, dotaoss_core::Credit::Attack)
        });
    }

    /// Sand Storm conceals on cast. Only a subsequent reveal starts its fade delay.
    pub fn cast_sand_storm(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let (Some(center), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return None;
        };
        let idx = level.min(3);
        let data = &SANDKING_SAND_STORM_V;
        let duration = self.lv_ticks(caster, &data.ability_duration, idx).max(1);
        let radius = self.lv_int(caster, &data.sand_storm_radius, idx);
        let dps = self.lv_int(caster, &data.sand_storm_damage, idx);
        let tick_rate = self
            .lv_ticks(caster, &data.damage_tick_rate, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let fade_delay = self
            .lv_ticks(caster, &data.fade_delay, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let debuff = self.laid_stat(EffectId::SAND_STORM_SLOW, caster, idx).delta;
        let (slow_pct, blind_pct) = (-debuff.move_speed_pct(), -debuff.evasion_pct);

        self.disjoint(caster);
        self.end_sand_storm(caster);
        if self.sand_king.storms.len() >= MAX_SAND_STORMS {
            let old = self.sand_king.storms.remove(0);
            self.remove_sand_storm_mod(old.owner);
            self.remove_sand_storm_zone(old.owner);
        }
        self.sand_king.storms.push(ActiveSandStorm {
            owner: caster,
            team: side,
            center,
            radius,
            dps,
            tick_rate,
            next_beat_in: tick_rate,
            remaining_ticks: duration,
            fade_delay,
            slow_pct,
            blind_pct,
            keep_invis_tick: Some(self.tick),
        });
        let shown_radius = self.ability_reach_units(caster, AbilityId::SAND_STORM, radius);
        self.spawn_ground_zone(GroundZone {
            period: None,
            ..GroundZone::new(
                caster,
                side,
                AbilityId::SAND_STORM,
                center,
                shown_radius,
                duration,
            )
        });
        self.apply_sand_storm_cover(caster, duration, 0);
        WENT_OFF
    }

    fn apply_sand_storm_cover(&mut self, caster: Entity, ticks: u32, fade_left: u16) {
        self.lay_stat_mod(
            caster,
            ModifierKind::ItemInvis {
                effect: EffectId::SAND_STORM,
                fade_left,
                move_pct: 0,
                backstab_damage: 0,
                break_ticks: 0,
                magic_barrier_left: 0,
                phased: false,
            },
            caster,
            AbilityId::SAND_STORM,
            ticks,
        );
    }

    fn finish_burrowstrike_sand_storm(&mut self, caster: Entity, landing: Vec2) {
        let Some(index) = self.sand_king.storms.iter().position(|s| s.owner == caster) else {
            return;
        };
        let storm = self.sand_king.storms[index];
        if !landing.within(
            storm.center,
            self.ability_reach(caster, AbilityId::SAND_STORM, storm.radius),
        ) {
            self.end_sand_storm(caster);
            return;
        }
        // Burrowstrike ending inside the storm restores concealment immediately.
        self.sand_king.storms[index].keep_invis_tick = Some(self.tick);
        self.apply_sand_storm_cover(caster, storm.remaining_ticks, 0);
    }

    pub fn reset_sand_storm_fade(&mut self, caster: Entity) {
        let Some(storm) = self.sand_king.storms.iter_mut().find(|s| s.owner == caster) else {
            return;
        };
        // The post-cast reveal consumes the previous cover. The storm keeps running.
        let fade = if storm.keep_invis_tick.take() == Some(self.tick) {
            0
        } else {
            storm.fade_delay
        };
        let remaining = storm.remaining_ticks;
        self.apply_sand_storm_cover(caster, remaining, fade);
    }

    fn remove_sand_storm_mod(&mut self, caster: Entity) {
        if self.entities.contains(caster) {
            self.remove_stat_effect(caster, RemovalReason::Consumed, EffectId::SAND_STORM);
        }
    }

    fn remove_sand_storm_zone(&mut self, caster: Entity) {
        self.owned_effects
            .records
            .ground_zones
            .retain(|z| !(z.owner == caster && z.ability == AbilityId::SAND_STORM));
    }

    fn end_sand_storm(&mut self, caster: Entity) {
        let before = self.sand_king.storms.len();
        self.sand_king.storms.retain(|s| s.owner != caster);
        if self.sand_king.storms.len() != before {
            self.remove_sand_storm_mod(caster);
        }
        self.remove_sand_storm_zone(caster);
    }

    /// E — Stinger (`sandking_scorpion_strike`): strikes all enemies in AoE around target point
    /// with an instant attack + bonus attack damage (+40% in inner radius) and movement slow.
    pub fn cast_scorpion_strike(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let ab = AbilityId::SCORPION_STRIKE;
        let (from, to, _) = self.validate_point_cast(caster, ab, target, None)?;
        if to != from
            && let Some(tr) = self.transform.get_mut(caster)
        {
            tr.facing = facing_towards(from, to);
        }
        self.reset_sand_storm_fade(caster);

        let idx = level.min(3);
        let data = &SANDKING_SCORPION_STRIKE_V;
        let radius = self.lv_int(caster, &data.radius, idx);
        let inner_radius = self.lv_int(caster, &data.inner_radius, idx);
        let widened_inner = self.ability_reach(caster, AbilityId::SCORPION_STRIKE, inner_radius);
        for target in
            self.enemy_area_targets(caster, to, dotaoss_sim::game::Radius::aoe(radius), true)
        {
            let hull = self.hull.get(target).map_or(Fixed::ZERO, |h| h.bound);
            let in_inner = self
                .pos(target)
                .is_some_and(|p| p.within(to, widened_inner + hull));
            self.stinger_attack(caster, target, idx, in_inner, 100);
        }
        WENT_OFF
    }

    fn stinger_attack(
        &mut self,
        caster: Entity,
        v: Entity,
        idx: usize,
        in_inner: bool,
        damage_pct: i32,
    ) {
        let ab = AbilityId::SCORPION_STRIKE;
        let data = &SANDKING_SCORPION_STRIKE_V;
        let inner_bonus_pct = self.lv_int(caster, &data.inner_radius_bonus_damage_pct, idx);
        let damage_scale = (100 + inner_bonus_pct * i32::from(in_inner)) * damage_pct;
        let stinger_damage = self.lv_int(caster, &data.attack_damage, idx);
        self.perform_instant_attack(InstantAttackSpec {
            true_strike: true,
            can_miss: false,
            roll_damage: true,
            // The inner bonus is of his attack alone, not of what Stinger adds to it.
            post_scale_bonus_damage: stinger_damage * damage_pct / 100,
            damage_scale_bp: damage_scale as u16,
            item_potency: Some(STINGER_ITEM_POTENCY),
            reveal_attacker: true,
            ..InstantAttackSpec::with_procs(caster, v, dotaoss_core::Credit::Attack)
        });
        let slow = self
            .laid_stat(EffectId::SCORPION_STRIKE_SLOW, caster, idx)
            .delta;
        let slow_ticks = self.lv_ticks(caster, &data.debuff_duration, idx);
        if self.alive(v) && slow.move_speed_bp < 0 && slow_ticks > 0 {
            self.lay_stat_mod(
                v,
                ModifierKind::stat_mod(EffectId::SCORPION_STRIKE_SLOW, slow, ModFlags::NONE),
                caster,
                ab,
                slow_ticks,
            );
        }
    }

    /// Innate — Caustic Finale: applies venom debuff on attacks; explodes on death for AoE
    /// Magical damage (hits BKB). Respects Break!
    pub fn on_attack_landed_sand_king(&mut self, atk: Entity, def: Entity) {
        self.reset_sand_storm_fade(atk);
        self.apply_caustic_finale(atk, def);
    }

    pub fn apply_caustic_finale(&mut self, atk: Entity, def: Entity) {
        if !self.alive(atk)
            || !self.alive(def)
            || self.wears_illusion(atk)
            || !self.passive_active(atk, AbilityId::CAUSTIC_FINALE)
            || !self.has_ability_or_innate(atk, AbilityId::CAUSTIC_FINALE)
            || !self.proc_target(atk, def)
        {
            return;
        }
        let dur = self
            .lv_ticks(atk, &SANDKING_CAUSTIC_FINALE_V.caustic_finale_duration, 0)
            .max(1);
        self.lay_mod(
            def,
            ModifierKind::state(EffectId::CAUSTIC_FINALE_ORB, ModFlags::NONE),
            atk,
            AbilityId::CAUSTIC_FINALE,
            dur,
        );
    }

    /// Called before `teardown_unit_combat_state` on unit death: explodes Caustic Finale venom!
    #[inline(never)]
    pub fn on_death_sand_king(&mut self, fallen: Entity) {
        let Some(pos) = self.pos(fallen) else {
            return;
        };
        let source = self.modifiers.get(fallen).and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::CAUSTIC_FINALE_ORB)
                .and_then(|h| h.source)
        });
        let Some(caster) = source.filter(|&c| self.entities.contains(c)) else {
            return;
        };
        let max_hp = self.stats.get(fallen).map_or(0, |s| s.max_hp.to_int());
        let data = &SANDKING_CAUSTIC_FINALE_V;
        let radius = self.lv_int(caster, &data.caustic_finale_radius, 0);
        let flat = self.lv_int(caster, &data.caustic_finale_damage_flat, 0);
        let pct_milli = self.lv(caster, &data.caustic_finale_damage_pct, 0).0;
        let pct_dmg = (i64::from(max_hp) * i64::from(pct_milli) / 100_000) as i32;
        let dmg = flat.saturating_add(pct_dmg);
        if dmg <= 0 {
            return;
        }
        let enemies =
            self.enemy_area_targets(caster, pos, dotaoss_sim::game::Radius::aoe(radius), true);
        for e in enemies {
            if e != fallen {
                self.hits.push_back(Hit::spell_damage(
                    Some(caster),
                    dotaoss_core::Credit::Ability(AbilityId::CAUSTIC_FINALE),
                    e,
                    dmg,
                    DamageKind::Magical,
                ));
            }
        }
    }

    /// R — Epicenter: after the 2.0s cast point, emits expanding seismic pulses around the caster
    /// dealing Magical damage (hits BKB) and slowing move/attack speed.
    pub fn cast_epicenter(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let (Some(side), Some(last_pos)) = (self.team.get(caster).copied(), self.pos(caster))
        else {
            return None;
        };
        self.reset_sand_storm_fade(caster);

        let idx = level.min(2);
        let data = &SANDKING_EPICENTER_V;
        let pulses = self
            .lv_int(caster, &data.epicenter_pulses, idx)
            .clamp(1, 64) as u16;
        let damage = self.lv_int(caster, &data.epicenter_damage, idx);
        let base_radius = self.lv_int(caster, &data.epicenter_radius_base, idx);
        let radius_inc = self.lv_int(caster, &data.epicenter_radius_increment, idx);
        let slow = self.laid_stat(EffectId::EPICENTER_SLOW, caster, idx).delta;
        let (slow_ms, slow_as) = (slow.move_speed_pct(), slow.attack_speed);
        let slow_ticks = self.lv_ticks(caster, &data.linger_duration, idx).max(1);
        let total_ticks = self.lv_ticks(caster, &data.ability_duration, idx).max(1);

        push_bounded(
            &mut self.sand_king.epicenters,
            MAX_EPICENTERS,
            ActiveEpicenter {
                owner: caster,
                last_pos,
                team: side,
                level_idx: idx as u8,
                pulses_total: pulses,
                pulses_done: 0,
                total_ticks,
                elapsed_ticks: 0,
                damage,
                base_radius,
                radius_inc,
                slow_ms,
                slow_as,
                slow_ticks,
            },
        );
        self.lay_stat_mod(
            caster,
            ModifierKind::state(EffectId::EPICENTER, ModFlags::NONE),
            caster,
            AbilityId::EPICENTER,
            total_ticks,
        );
        WENT_OFF
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_epicenter_pulse(
        &mut self,
        caster: Entity,
        center: Vec2,
        radius: i32,
        damage: i32,
        slow_ms: i16,
        slow_as: i16,
        slow_ticks: u32,
    ) {
        // 7.42 BKB: Magical damage hits BKB'd enemies; slow respects BKB.
        let enemies =
            self.enemy_area_targets(caster, center, dotaoss_sim::game::Radius::aoe(radius), true);
        for e in enemies {
            if damage > 0 {
                self.hits.push_back(Hit::spell_damage(
                    Some(caster),
                    dotaoss_core::Credit::Ability(AbilityId::EPICENTER),
                    e,
                    damage,
                    DamageKind::Magical,
                ));
            }
            self.lay_stat_mod(
                e,
                ModifierKind::stat_mod(
                    EffectId::EPICENTER_SLOW,
                    StatDelta {
                        move_speed_bp: percent_to_bp(slow_ms),
                        attack_speed: slow_as,
                        ..StatDelta::ZERO
                    },
                    ModFlags::NONE,
                ),
                caster,
                AbilityId::EPICENTER,
                slow_ticks,
            );
        }
    }

    /// Per-tick Sand King update: advances Sand Storms, Epicenters, and Shard passive pulses.
    #[inline(never)]
    pub fn tick_sand_king(&mut self) {
        self.tick_burrowstrike_tunnels();
        self.tick_sand_storms();
        self.tick_epicenters();
        self.tick_epicenter_shard();
        self.tick_burrowstrike_trails();
    }

    fn tick_sand_storms(&mut self) {
        if self.sand_king.storms.is_empty() {
            return;
        }
        let storms = std::mem::take(&mut self.sand_king.storms);
        let mut kept = Vec::with_capacity(storms.len());
        for mut st in storms {
            if !self.alive(st.owner) || st.remaining_ticks == 0 {
                self.remove_sand_storm_mod(st.owner);
                self.remove_sand_storm_zone(st.owner);
                continue;
            }
            let widened_rad = self.ability_reach(st.owner, AbilityId::SAND_STORM, st.radius);
            let inside = self
                .pos(st.owner)
                .is_some_and(|p| p.within(st.center, widened_rad));
            if !inside {
                self.remove_sand_storm_mod(st.owner);
                self.remove_sand_storm_zone(st.owner);
                continue;
            }

            // Periodic Magical damage + L25 slow/blind aura.
            if st.next_beat_in <= 1 {
                st.next_beat_in = st.tick_rate;
                self.pulse_sand_storm(&st);
            } else {
                st.next_beat_in -= 1;
            }

            st.remaining_ticks = st.remaining_ticks.saturating_sub(1);
            if st.remaining_ticks > 0 {
                kept.push(st);
            } else {
                self.remove_sand_storm_mod(st.owner);
                self.remove_sand_storm_zone(st.owner);
            }
        }
        self.sand_king.storms = kept;
    }

    fn pulse_sand_storm(&mut self, st: &ActiveSandStorm) {
        let beat_dmg = st.dps * i32::from(st.tick_rate) / rules::TICKS_PER_SECOND as i32;
        let enemies = self.enemy_area_targets(
            st.owner,
            st.center,
            dotaoss_sim::game::Radius::aoe(st.radius),
            true,
        );
        for e in enemies {
            if beat_dmg > 0 {
                self.hits.push_back(Hit::spell_damage(
                    Some(st.owner),
                    dotaoss_core::Credit::Ability(AbilityId::SAND_STORM),
                    e,
                    beat_dmg,
                    DamageKind::Magical,
                ));
            }
            if st.slow_pct > 0 || st.blind_pct > 0 {
                self.lay_stat_mod(
                    e,
                    ModifierKind::stat_mod(
                        EffectId::SAND_STORM_SLOW,
                        StatDelta {
                            move_speed_bp: percent_to_bp(-st.slow_pct),
                            evasion_pct: -st.blind_pct,
                            ..StatDelta::ZERO
                        },
                        ModFlags::NONE,
                    ),
                    st.owner,
                    AbilityId::SAND_STORM,
                    15,
                );
            }
        }
    }

    fn tick_epicenters(&mut self) {
        retain_state!(self.sand_king.epicenters, |ep| {
            ep.elapsed_ticks = ep.elapsed_ticks.saturating_add(1);
            let target_done = ((u64::from(ep.elapsed_ticks) * u64::from(ep.pulses_total))
                / u64::from(ep.total_ticks.max(1)))
            .min(u64::from(ep.pulses_total)) as u16;
            if self.alive(ep.owner)
                && let Some(pos) = self.pos(ep.owner)
            {
                ep.last_pos = pos;
            }
            while ep.pulses_done < target_done {
                let rad = ep.base_radius + i32::from(ep.pulses_done) * ep.radius_inc;
                self.emit_epicenter_pulse(
                    ep.owner,
                    ep.last_pos,
                    rad,
                    ep.damage,
                    ep.slow_ms,
                    ep.slow_as,
                    ep.slow_ticks,
                );
                ep.pulses_done += 1;
            }
            ep.elapsed_ticks < ep.total_ticks && ep.pulses_done < ep.pulses_total
        });
    }

    /// Aghanim's Shard passive Epicenter pulse every `shard_interval` (3.0s) around any living
    /// non-illusion hero who has Epicenter learned and Shard active.
    fn tick_epicenter_shard(&mut self) {
        let holders: Vec<(Entity, u8)> = self
            .entities
            .iter()
            .filter_map(|e| {
                if !self.alive(e) || self.wears_illusion(e) || !self.has_shard(e) {
                    return None;
                }
                let lvl = self.carried_level(e, AbilityId::EPICENTER);
                (lvl > 0).then_some((e, lvl))
            })
            .collect();
        self.sand_king
            .shard_timers
            .retain(|t| holders.iter().any(|(e, _)| *e == t.owner));
        for (owner, lvl) in holders {
            let idx = usize::from(lvl - 1).min(2);
            let data = &SANDKING_EPICENTER_V;
            if self.lv_int(owner, &data.proc_passively, idx) <= 0 {
                continue;
            }
            let interval = self
                .lv_ticks(owner, &data.shard_interval, idx)
                .clamp(1, u32::from(u16::MAX)) as u16;
            let trigger = if let Some(timer) = self
                .sand_king
                .shard_timers
                .iter_mut()
                .find(|t| t.owner == owner)
            {
                if timer.next_in <= 1 {
                    timer.next_in = interval;
                    true
                } else {
                    timer.next_in -= 1;
                    false
                }
            } else {
                if self.sand_king.shard_timers.len() < MAX_SHARD_TIMERS {
                    self.sand_king.shard_timers.push(EpicenterShardTimer {
                        owner,
                        next_in: interval,
                    });
                }
                false
            };
            if trigger && let Some(pos) = self.pos(owner) {
                let rad = self.lv_int(owner, &data.shard_radius, idx);
                let dmg = self.lv_int(owner, &data.epicenter_damage, idx);
                let slow = self.laid_stat(EffectId::EPICENTER_SLOW, owner, idx).delta;
                let (slow_ms, slow_as) = (slow.move_speed_pct(), slow.attack_speed);
                let slow_ticks = (self.lv_ticks(owner, &data.linger_duration, idx)
                    / EPICENTER_SHARD_SLOW_DIVISOR)
                    .max(1);
                self.emit_epicenter_pulse(owner, pos, rad, dmg, slow_ms, slow_as, slow_ticks);
            }
        }
    }

    #[inline(never)]
    pub fn teardown_sand_king(&mut self, entity: Entity, full: bool) {
        if full {
            self.sand_king.trails.retain(|trail| trail.caster != entity);
            // An Epicenter goes on around the body of a Sand King who died in it.
            self.sand_king.epicenters.retain(|e| e.owner != entity);
        }
        self.sand_king
            .tunnels
            .retain(|tunnel| tunnel.caster != entity);
        self.end_sand_storm(entity);
        self.sand_king.shard_timers.retain(|t| t.owner != entity);
    }
}

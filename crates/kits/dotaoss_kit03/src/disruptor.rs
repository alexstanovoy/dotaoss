use dotaoss_core::heroes::disruptor::data::{
    DISRUPTOR_ELECTROMAGNETIC_REPULSION_V, DISRUPTOR_GLIMPSE_V, DISRUPTOR_KINETIC_FENCE_V,
    DISRUPTOR_KINETIC_FIELD_V, DISRUPTOR_STATIC_STORM_V, DISRUPTOR_THUNDER_STRIKE_V,
};
use dotaoss_core::heroes::disruptor::{
    MAX_THUNDER_STRIKES_ON_CORPSES, STATIC_STORM_PULSES_PER_SECOND,
};
use dotaoss_core::{
    Damage, ModFlags, ModifierKind as Mk, StatDelta, isqrt64, percent_to_bp, point_along, rules,
    segment_distance_squared,
};
use dotaoss_proto::{AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Vec2};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::cadence::{beats, period_of};
use dotaoss_sim::game::systems::cast_helpers::WallRun;
use dotaoss_sim::game::systems::disruptor::{
    CorpseStrike, GLIMPSE_HISTORY_LEN, GLIMPSE_SAMPLE_INTERVAL, GlimpseTravel, HeroPosHistory,
    KINETIC_WALL_MARGIN, KineticFence, KineticField, MAX_GLIMPSES, MAX_KINETIC_FENCES,
    MAX_KINETIC_FIELDS, MAX_STATIC_STORMS, RepulsionAccum, StaticStormZone, ThunderStrikePulse,
    closest_fence_point, next_thunder_strike, tick_barrier,
};
use dotaoss_sim::game::{
    CastCx, CastResult, Landed, Modifier, WENT_OFF, World, push_bounded, retain_state,
    segment_segment_distance_squared,
};

#[dotaoss_derive::kit(DisruptorKit)]
impl World {
    /// Q — Thunder Strike: strikes target enemy immediately and periodically for AoE Magical
    /// damage, brief 100% slow, and vision.
    pub fn cast_thunder_strike(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let aimed = self.unit_aimed(cast)?;
        let on = aimed.target;
        let pulse = self.initial_thunder_strike_pulse(caster, aimed.to, lvl);
        let strike = &DISRUPTOR_THUNDER_STRIKE_V;
        let remaining = self
            .lv_int(caster, &strike.strikes, lvl)
            .clamp(1, i32::from(u8::MAX)) as u8
            - 1;
        let interval = self
            .lv_ticks(caster, &strike.strike_interval, lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let bonus = self
            .lv_int(caster, &strike.strike_damage_bonus, lvl)
            .clamp(0, i32::from(u16::MAX)) as u16;

        let duration = u32::from(remaining) * u32::from(interval) + 1;
        let fresh = Mk::ThunderStrike {
            strikes_left: remaining,
            strike_idx: 1,
            period: period_of(interval),
            next_strike_in: interval,
            damage: pulse.damage as u16,
            bonus_per_strike: bonus,
            radius: pulse.radius,
            slow_pct: pulse.slow_pct,
            slow_ticks: pulse.slow_ticks,
        };
        if self.refresh_thunder_strike(on, caster, fresh, duration) {
            return WENT_OFF;
        }
        self.fire_thunder_strike_pulse(pulse);
        if remaining > 0 && self.alive(on) {
            self.lay_stat_mod(on, fresh, caster, Ab::THUNDER_STRIKE, duration);
        }
        WENT_OFF
    }

    fn refresh_thunder_strike(
        &mut self,
        on: Entity,
        caster: Entity,
        fresh: Mk,
        duration: u32,
    ) -> bool {
        let Some(mods) = self.modifiers.get_mut_untracked(on) else {
            return false;
        };
        let Some(held) = mods
            .iter_mut()
            .find(|h| h.ticks_left != Some(0) && matches!(h.kind, Mk::ThunderStrike { .. }))
        else {
            return false;
        };
        if let (
            Mk::ThunderStrike {
                strikes_left,
                period,
                damage,
                bonus_per_strike,
                radius,
                slow_pct,
                slow_ticks,
                ..
            },
            Mk::ThunderStrike {
                strikes_left: next_left,
                period: next_period,
                damage: next_damage,
                bonus_per_strike: next_bonus,
                radius: next_radius,
                slow_pct: next_slow_pct,
                slow_ticks: next_slow_ticks,
                ..
            },
        ) = (&mut held.kind, fresh)
        {
            *strikes_left = next_left;
            *period = next_period;
            *damage = next_damage;
            *bonus_per_strike = next_bonus;
            *radius = next_radius;
            *slow_pct = next_slow_pct;
            *slow_ticks = next_slow_ticks;
        }
        held.source = Some(caster);
        held.step_clock(dotaoss_core::ClockStep::Set(dotaoss_proto::Ticks::new(
            duration,
        )));
        true
    }

    fn initial_thunder_strike_pulse(
        &self,
        caster: Entity,
        center: Vec2,
        level: usize,
    ) -> ThunderStrikePulse {
        let strike = &DISRUPTOR_THUNDER_STRIKE_V;
        let number = |value| self.lv_int(caster, value, level);
        ThunderStrikePulse {
            caster,
            center,
            radius: number(&strike.radius).clamp(1, i32::from(u16::MAX)) as u16,
            damage: number(&strike.strike_damage).clamp(0, i32::from(u16::MAX)),
            slow_pct: -self
                .laid_stat(Ef::THUNDER_STRIKE_SLOW, caster, level)
                .delta
                .move_speed_pct() as u8,
            slow_ticks: self
                .lv_ticks(caster, &strike.slow_duration, level)
                .clamp(1, u32::from(u16::MAX)) as u16,
        }
    }

    fn fire_thunder_strike_pulse(&mut self, pulse: ThunderStrikePulse) {
        let ThunderStrikePulse {
            caster,
            center,
            radius,
            damage,
            slow_pct,
            slow_ticks,
        } = pulse;
        let radius = i32::from(radius);
        if let Some(side) = self.team.get(caster).copied() {
            let vis = self
                .ability_reach(caster, Ab::THUNDER_STRIKE, radius)
                .to_int();
            if vis > 0 {
                self.add_fow_viewer(side, center, vis, 60);
            }
        }
        let victims =
            self.enemy_area_targets(caster, center, dotaoss_sim::game::Radius::aoe(radius), true);
        for victim in victims {
            if damage > 0 {
                self.magic_hit(caster, Ab::THUNDER_STRIKE, victim, damage);
            }
            if self.alive(victim) && slow_pct > 0 {
                self.lay_stat_mod(
                    victim,
                    Mk::stat_mod(
                        Ef::THUNDER_STRIKE_SLOW,
                        StatDelta {
                            move_speed_bp: percent_to_bp(-i16::from(slow_pct)),
                            attack_speed: -i16::from(slow_pct),
                            ..StatDelta::ZERO
                        },
                        ModFlags::NONE,
                    ),
                    caster,
                    Ab::THUNDER_STRIKE,
                    u32::from(slow_ticks),
                );
            }
        }
    }

    /// W — Glimpse: sends target enemy hero back to their position 4 seconds ago and deals
    /// distance-scaled Magical damage. Supports L25R 2-charge talent.
    pub fn cast_glimpse(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl, target) = (cast.caster, cast.level, cast.target);
        let range = self.ability_cast_range(caster, Ab::GLIMPSE, (lvl + 1) as u8, false);
        let aimed = self.validate_unit_cast(caster, Ab::GLIMPSE, target, Some(range), false)?;
        let on = aimed.target;

        let adjust = self.consume_ability_charge(caster, Ab::GLIMPSE)?;
        if !self.blocks_instant_effect(on, false)
            && self.destroy_illusion_on_spell(caster, on, Inflictor::Ability(Ab::GLIMPSE))
        {
            return Some(adjust);
        }

        let cur_pos = aimed.to;
        let dest = self.glimpse_pos_4s_ago(on).unwrap_or(cur_pos);
        let dist = (isqrt64(cur_pos.distance_squared(dest)) >> Fixed::FRAC_BITS) as i32;
        let travel_ticks = (dist * rules::TICKS_PER_SECOND as i32 / 600).clamp(2, 54) as u16;
        let min_damage = self.lv_int(caster, &DISRUPTOR_GLIMPSE_V.min_damage, lvl);
        let max_damage = self.lv_int(caster, &DISRUPTOR_GLIMPSE_V.max_damage, lvl);
        let dmg_pct = self.lv_int(caster, &DISRUPTOR_GLIMPSE_V.damage_to_distance_pct, lvl);

        if self.disruptor.glimpses.len() >= MAX_GLIMPSES {
            self.disruptor.glimpses.remove(0);
        }
        let origin = self.running_cast_origin(Some(caster));
        self.disruptor.glimpses.push(GlimpseTravel {
            caster,
            target: on,
            dest,
            remaining_ticks: travel_ticks,
            min_damage,
            max_damage,
            dmg_pct,
            origin,
        });
        Some(adjust)
    }

    /// Returns `unit`'s recorded position ~4 seconds ago (or earliest recorded sample).
    pub fn glimpse_pos_4s_ago(&self, unit: Entity) -> Option<Vec2> {
        let hist = self.disruptor.pos_history.iter().find(|h| h.unit == unit)?;
        if hist.count == 0 {
            return None;
        }
        let idx = if usize::from(hist.count) < GLIMPSE_HISTORY_LEN {
            0
        } else {
            usize::from(hist.cursor) % GLIMPSE_HISTORY_LEN
        };
        Some(hist.samples[idx])
    }

    /// E — Kinetic Field: creates a delayed circular energy barrier trapping enemies inside.
    pub fn cast_kinetic_field(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let (_, to, side) = self.point_aimed(cast)?;
        let radius = self.ability_reach(
            caster,
            Ab::KINETIC_FIELD,
            self.lv_int(caster, &DISRUPTOR_KINETIC_FIELD_V.radius, lvl),
        );
        let formation = self
            .lv_ticks(caster, &DISRUPTOR_KINETIC_FIELD_V.formation_time, lvl)
            .min(u32::from(u16::MAX)) as u16;
        let duration = self
            .lv_ticks(caster, &DISRUPTOR_KINETIC_FIELD_V.duration, lvl)
            .max(1);
        let strike_on_touch =
            self.lv_int(caster, &DISRUPTOR_KINETIC_FIELD_V.strike_on_touch, lvl) > 0;

        push_bounded(
            &mut self.disruptor.fields,
            MAX_KINETIC_FIELDS,
            KineticField {
                owner: caster,
                team: side,
                center: to,
                radius,
                formation_left: formation,
                remaining_ticks: duration,
                strike_on_touch,
                trapped: Vec::new(),
            },
        );
        WENT_OFF
    }

    /// D (Shard) — Kinetic Fence: creates a straight energy wall perpendicular to caster->target.
    pub fn cast_kinetic_fence(&mut self, cast: CastCx) -> CastResult {
        let (caster, target) = (cast.caster, cast.target);
        let (to, normal, side) =
            self.resolve_wall_cast(caster, Ab::KINETIC_FENCE, target, WallRun::Along)?;
        let width = self.ability_reach(
            caster,
            Ab::KINETIC_FENCE,
            self.lv_int(caster, &DISRUPTOR_KINETIC_FENCE_V.wall_width, 0),
        );
        let (a, b) = dotaoss_sim::game::systems::cast_helpers::wall_endpoints(to, normal, width);
        let thickness = self
            .lv_int(caster, &DISRUPTOR_KINETIC_FENCE_V.wall_thickness, 0)
            .max(16);
        let half_thickness = rules::units(thickness / 2);
        let formation = self
            .lv_ticks(caster, &DISRUPTOR_KINETIC_FENCE_V.formation_time, 0)
            .min(u32::from(u16::MAX)) as u16;
        let duration = self
            .lv_ticks(caster, &DISRUPTOR_KINETIC_FENCE_V.duration, 0)
            .max(1);
        let strike_on_touch =
            self.lv_int(caster, &DISRUPTOR_KINETIC_FENCE_V.strike_on_touch, 0) > 0;

        push_bounded(
            &mut self.disruptor.fences,
            MAX_KINETIC_FENCES,
            KineticFence {
                owner: caster,
                team: side,
                a,
                b,
                normal,
                half_thickness,
                formation_left: formation,
                remaining_ticks: duration,
                strike_on_touch,
            },
        );
        WENT_OFF
    }

    /// R — Static Storm: creates a ground zone silencing (Scepter: +Muting) enemies and dealing
    /// ramping Magical damage over `pulses` pulses.
    pub fn cast_static_storm(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let (_, to, side) = self.point_aimed(cast)?;
        let radius = self.lv_int(caster, &DISRUPTOR_STATIC_STORM_V.radius, lvl);
        let pulses = self
            .lv_int(caster, &DISRUPTOR_STATIC_STORM_V.pulses, lvl)
            .clamp(1, i32::from(u8::MAX)) as u8;
        let damage_max = self.lv_int(caster, &DISRUPTOR_STATIC_STORM_V.damage_max, lvl);
        let duration = self
            .lv_ticks(caster, &DISRUPTOR_STATIC_STORM_V.duration, lvl)
            .max(1);
        let interval = (duration / u32::from(pulses)).max(1) as u16;
        let scepter = self.has_scepter(caster);

        let zone_id = self.alloc_zone_id();
        push_bounded(
            &mut self.disruptor.storms,
            MAX_STATIC_STORMS,
            StaticStormZone {
                owner: caster,
                team: side,
                center: to,
                radius,
                total_pulses: pulses,
                pulses_done: 0,
                period: period_of(interval),
                next_pulse_in: interval,
                damage_max,
                remaining_ticks: duration,
                scepter,
                zone_id,
            },
        );
        WENT_OFF
    }

    /// Per-tick Disruptor update: 4s hero position history, Glimpse charges & arrivals,
    /// Kinetic Field/Fence timers, Static Storm pulses & silence/mute, and Thunder Strike pulses.
    #[inline(never)]
    pub fn tick_disruptor(&mut self) {
        self.record_glimpse_positions();
        self.tick_glimpses();
        self.tick_kinetic_barriers();
        self.tick_static_storms();
        self.tick_thunder_strikes();
    }

    fn record_glimpse_positions(&mut self) {
        if !beats(self.tick, period_of(GLIMPSE_SAMPLE_INTERVAL))
            || !self.has_carriers(&[dotaoss_sim::game::carriers::Carrier::Ability(Ab::GLIMPSE)])
        {
            return;
        }
        for u in self.entities.iter() {
            if !self.alive(u) || !self.is_hero(u) {
                continue;
            }
            let Some(pos) = self.pos(u) else {
                continue;
            };
            if let Some(hist) = self.disruptor.pos_history.iter_mut().find(|h| h.unit == u) {
                let idx = usize::from(hist.cursor) % GLIMPSE_HISTORY_LEN;
                hist.samples[idx] = pos;
                hist.cursor = ((idx + 1) % GLIMPSE_HISTORY_LEN) as u8;
                if usize::from(hist.count) < GLIMPSE_HISTORY_LEN {
                    hist.count += 1;
                }
            } else {
                self.disruptor.pos_history.push(HeroPosHistory {
                    unit: u,
                    samples: [pos; GLIMPSE_HISTORY_LEN],
                    cursor: 1,
                    count: 1,
                });
            }
        }
    }

    fn tick_glimpses(&mut self) {
        retain_state!(self.disruptor.glimpses, |g| {
            if !self.alive(g.target) {
                return false;
            }
            if g.remaining_ticks > 1 {
                g.remaining_ticks -= 1;
                return true;
            }
            if self.blocks_instant_effect(g.target, false)
                || self
                    .stats
                    .get(g.target)
                    .is_some_and(|s| s.invulnerable || s.out_of_world)
            {
                return false;
            }
            let Some(cur_pos) = self.pos(g.target) else {
                return false;
            };
            let spec = dotaoss_sim::game::RelocateSpec {
                interrupt_channel: true,
                cancels_motion: true,
                order: dotaoss_core::OrderAfter::Stop,
                ..Default::default()
            };
            let Some(landing) = self
                .acting_as(dotaoss_proto::Inflictor::Ability(Ab::GLIMPSE), |world| {
                    world.relocate_unit(g.target, g.dest, spec)
                })
                .landing()
            else {
                return false;
            };
            let dist = (isqrt64(cur_pos.distance_squared(landing)) >> Fixed::FRAC_BITS) as i32;
            let dmg = (dist * g.dmg_pct / 100).clamp(g.min_damage, g.max_damage);
            if dmg > 0 {
                self.push_late_spell_hit(
                    g.origin,
                    Some(g.caster),
                    Ab::GLIMPSE,
                    g.target,
                    dmg,
                    Dk::Magical,
                );
            }
            false
        });
    }

    fn tick_kinetic_barriers(&mut self) {
        retain_state!(self.disruptor.fields, |field| {
            let forming = field.formation_left > 0;
            let keep = tick_barrier(&mut field.formation_left, &mut field.remaining_ticks);
            if forming && field.formation_left == 0 {
                field.trapped = self
                    .entities
                    .iter()
                    .filter(|&unit| {
                        self.valid_area_enemy(field.team, unit, true)
                            && self
                                .pos(unit)
                                .is_some_and(|p| p.within(field.center, field.radius))
                    })
                    .collect();
            }
            keep
        });
        self.disruptor.fences.retain_mut(|fence| {
            tick_barrier(&mut fence.formation_left, &mut fence.remaining_ticks)
        });
    }

    pub fn enforce_disruptor_barriers(&mut self, starts: &[(Entity, Vec2)]) {
        if starts.is_empty() {
            return;
        }
        let mut fields = std::mem::take(&mut self.disruptor.fields);
        for field in fields.iter_mut().filter(|f| f.formation_left == 0) {
            self.enforce_kinetic_field(field, starts);
        }
        self.disruptor.fields = fields;

        let mut fences = std::mem::take(&mut self.disruptor.fences);
        for fence in fences.iter_mut().filter(|f| f.formation_left == 0) {
            self.enforce_kinetic_fence(fence, starts);
        }
        self.disruptor.fences = fences;
    }

    fn ignores_kinetic_barrier(&self, unit: Entity) -> bool {
        self.blocks_instant_effect(unit, false)
    }

    fn enforce_kinetic_field(&mut self, field: &mut KineticField, starts: &[(Entity, Vec2)]) {
        let inner_limit = (field.radius
            - rules::units(dotaoss_data::measured::KINETIC_FIELD_INNER_MARGIN))
        .max(Fixed::ONE);
        let outer_limit = field.radius + rules::units(KINETIC_WALL_MARGIN);
        let mut next_trapped = Vec::new();
        for &(unit, prev_pos) in starts {
            if !self.valid_area_enemy(field.team, unit, true) {
                continue;
            }
            let Some(pos) = self.pos(unit) else {
                continue;
            };
            if self.ignores_kinetic_barrier(unit) {
                if pos.within(field.center, field.radius) {
                    next_trapped.push(unit);
                }
                continue;
            }
            let inside = |at: Vec2| at.within(field.center, field.radius);
            let was_in = field.trapped.contains(&unit) || inside(prev_pos);
            let limit = if was_in {
                next_trapped.push(unit);
                if pos.within(field.center, inner_limit) {
                    continue;
                }
                inner_limit
            } else {
                // An arc can cross both sides of the ring in one tick.
                if !pos.within(field.center, outer_limit)
                    && segment_distance_squared(field.center, prev_pos, pos)
                        > field.radius.squared_raw()
                {
                    continue;
                }
                outer_limit
            };
            let toward = if !was_in && (inside(pos) || !pos.within(field.center, outer_limit)) {
                prev_pos
            } else {
                pos
            };
            let clamped = point_along(field.center, toward, limit);
            self.place_at_barrier(unit, prev_pos, clamped, |at| inside(at) == was_in);
            if field.strike_on_touch && self.start_barrier_touch(field.owner, unit) {
                let rim = point_along(field.center, toward, field.radius);
                self.trigger_repulsion_on_victim(field.owner, unit, rim, true);
            }
        }
        field.trapped = next_trapped;
    }

    fn enforce_kinetic_fence(&mut self, fence: &mut KineticFence, starts: &[(Entity, Vec2)]) {
        let (a, b) = (fence.a, fence.b);
        let thickness_squared = fence.half_thickness.squared_raw();
        let tangent = b - a;
        let normal = if a == b {
            fence.normal
        } else {
            point_along(
                Vec2::ZERO,
                Vec2 {
                    x: tangent.y,
                    y: Fixed::ZERO - tangent.x,
                },
                Fixed::ONE,
            )
        };
        for &(unit, prev_pos) in starts {
            if !self.valid_area_enemy(fence.team, unit, true) || self.ignores_kinetic_barrier(unit)
            {
                continue;
            }
            let Some(pos) = self.pos(unit) else {
                continue;
            };
            let distance = |at| segment_distance_squared(at, a, b);
            if distance(pos) > thickness_squared
                && segment_segment_distance_squared(prev_pos, pos, a, b) != 0
            {
                continue;
            }
            let on_positive_side = |at: Vec2| {
                let rel = at - a;
                i64::from(rel.x.raw) * i64::from(normal.x.raw)
                    + i64::from(rel.y.raw) * i64::from(normal.y.raw)
                    >= 0
            };
            let positive = on_positive_side(prev_pos);
            let offset = fence.half_thickness + rules::units(KINETIC_WALL_MARGIN);
            let origin = closest_fence_point(pos, a, b);
            let clamped = point_along(
                origin,
                origin + normal,
                if positive {
                    offset
                } else {
                    Fixed::ZERO - offset
                },
            );
            self.place_at_barrier(unit, prev_pos, clamped, |at| {
                on_positive_side(at) == positive && distance(at) > thickness_squared
            });
            if fence.strike_on_touch
                && self.start_barrier_touch(fence.owner, unit)
                && let Some(at) = self.pos(unit)
            {
                self.trigger_repulsion_on_victim(
                    fence.owner,
                    unit,
                    closest_fence_point(at, a, b),
                    true,
                );
            }
        }
    }

    fn start_barrier_touch(&mut self, owner: Entity, victim: Entity) -> bool {
        let effect = Ef::DISRUPTOR_REPULSION_TOUCH_LOCKOUT;
        if self
            .modifiers
            .get(victim)
            .is_some_and(|held| held.in_lockout_family(effect))
        {
            return false;
        }
        let duration = self
            .lv_ticks(
                owner,
                &DISRUPTOR_ELECTROMAGNETIC_REPULSION_V.shard_touch_interval,
                0,
            )
            .max(1);
        self.apply_modifier(
            dotaoss_sim::game::systems::modifiers::ApplyCtx::fixed(victim),
            Modifier::from_delta(
                Mk::state(effect, ModFlags::NONE),
                Some(owner),
                Some(Inflictor::Ability(Ab::ELECTROMAGNETIC_REPULSION)),
                Some(duration),
            ),
        );
        true
    }

    fn tick_static_storms(&mut self) {
        if self.disruptor.storms.is_empty() {
            return;
        }
        let mut storms = std::mem::take(&mut self.disruptor.storms);
        let mut kept = Vec::with_capacity(storms.len());
        for mut storm in storms.drain(..) {
            if storm.remaining_ticks == 0 {
                continue;
            }
            let do_pulse = if storm.next_pulse_in <= 1 && storm.pulses_done < storm.total_pulses {
                storm.pulses_done += 1;
                storm.next_pulse_in = storm.period.nearest_ticks();
                true
            } else {
                storm.next_pulse_in = storm.next_pulse_in.saturating_sub(1);
                false
            };
            let pulse_dmg = if do_pulse {
                // Linearly ramps from 1/N to N/N of what a pulse deals of `damage_max`.
                Damage::whole(storm.damage_max).ratio(
                    i64::from(storm.pulses_done),
                    i64::from(storm.total_pulses) * STATIC_STORM_PULSES_PER_SECOND,
                )
            } else {
                Damage::ZERO
            };
            let flags = if storm.scepter {
                ModFlags::SILENCED.and(ModFlags::MUTED)
            } else {
                ModFlags::SILENCED
            };
            let victims = self.enemy_area_targets(
                storm.owner,
                storm.center,
                dotaoss_sim::game::Radius::aoe(storm.radius),
                true,
            );
            for victim in victims {
                if pulse_dmg > Damage::ZERO {
                    self.push_spell_damage(
                        Some(storm.owner),
                        Ab::STATIC_STORM,
                        victim,
                        pulse_dmg,
                        Dk::Magical,
                    );
                }
                self.lay_mod(
                    victim,
                    Mk::state(Ef::STATIC_STORM, flags),
                    storm.owner,
                    Ab::STATIC_STORM,
                    2,
                );
            }
            storm.remaining_ticks -= 1;
            if storm.remaining_ticks > 0 {
                kept.push(storm);
            }
        }
        self.disruptor.storms = kept;
    }

    fn tick_thunder_strikes(&mut self) {
        let mut due = Vec::new();
        for u in self.entities.iter() {
            if !self.alive(u) {
                continue;
            }
            let Some(pos) = self.pos(u) else {
                continue;
            };
            // Pulse progress changes neither derived stats nor carrier membership.
            let Some(mods) = self.modifiers.get_mut_untracked(u) else {
                continue;
            };
            for h in mods.iter_mut() {
                if h.ticks_left == Some(0) {
                    continue;
                }
                let held = *h;
                if let Some(caster) = h.source
                    && let Some(strike) = next_thunder_strike(&mut h.kind, caster, pos)
                {
                    due.push((held, strike));
                }
            }
        }
        // Each origin before any strike: a strike may take the modifiers of a later one's bearer.
        let origins: Vec<_> = due
            .iter()
            .map(|(held, _)| self.modifiers.extra(held).origin)
            .collect();
        for ((_, strike), origin) in due.into_iter().zip(origins) {
            let queued = self.hits.len();
            self.fire_thunder_strike_pulse(strike);
            self.bind_origin(queued, Some(strike.caster), origin);
        }
        self.tick_corpse_strikes();
    }

    fn tick_corpse_strikes(&mut self) {
        retain_state!(self.disruptor.corpse_strikes, |corpse| {
            if let Some(strike) = next_thunder_strike(&mut corpse.strikes, corpse.caster, corpse.at)
            {
                let queued = self.hits.len();
                self.fire_thunder_strike_pulse(strike);
                self.bind_origin(queued, Some(corpse.caster), corpse.origin);
            }
            matches!(corpse.strikes, Mk::ThunderStrike { strikes_left, .. } if strikes_left > 0)
        });
    }

    /// Has the Thunder Strikes on `fallen` go on where it fell.
    fn leave_thunder_strikes(&mut self, fallen: Entity) {
        let Some((at, worn)) = self.pos(fallen).zip(self.modifiers.get(fallen)) else {
            return;
        };
        for held in worn.active() {
            if let (Mk::ThunderStrike { strikes_left, .. }, Some(caster)) = (held.kind, held.source)
                && strikes_left > 0
                && self.disruptor.corpse_strikes.len() < MAX_THUNDER_STRIKES_ON_CORPSES
            {
                self.disruptor.corpse_strikes.push(CorpseStrike {
                    caster,
                    at,
                    strikes: held.kind,
                    origin: self.modifiers.extra(held).origin,
                });
            }
        }
    }

    fn trigger_repulsion_on_victim(
        &mut self,
        owner: Entity,
        victim: Entity,
        origin: Vec2,
        shard_touch: bool,
    ) {
        let int_val = self
            .stats
            .get(owner)
            .map_or(0, |s| s.attributes.intelligence.to_int());
        let dmg_per_int_milli = self
            .lv(
                owner,
                &DISRUPTOR_ELECTROMAGNETIC_REPULSION_V.damage_per_int,
                0,
            )
            .0;
        let dmg = (i64::from(int_val) * i64::from(dmg_per_int_milli) / 1000).max(0) as i32;
        if dmg > 0 {
            self.magic_hit(owner, Ab::ELECTROMAGNETIC_REPULSION, victim, dmg);
        }
        self.knock_back_from_repulsion(owner, victim, origin, shard_touch);
    }

    fn knock_back_from_repulsion(
        &mut self,
        owner: Entity,
        victim: Entity,
        origin: Vec2,
        shard_touch: bool,
    ) {
        if !self.alive(victim) || self.blocks_instant_effect(victim, false) {
            return;
        }
        let repulsion = &DISRUPTOR_ELECTROMAGNETIC_REPULSION_V;
        let radius = self.ability_reach(
            owner,
            Ab::ELECTROMAGNETIC_REPULSION,
            self.lv_int(owner, &repulsion.effect_radius, 0),
        );
        let duration = self
            .lv_ticks(owner, &repulsion.knockback_duration, 0)
            .max(1);
        let distance = self.pos(victim).map_or(0, |p| {
            (isqrt64(p.distance_squared(origin)) >> Fixed::FRAC_BITS) as i32
        });
        let mut knockback = (radius.to_int() - distance).max(0) + 50;
        if shard_touch {
            let percent = self.lv_int(owner, &repulsion.shard_touch_knockback_pct, 0);
            knockback = (knockback * percent / 100).max(25);
        }
        self.push_unit_away(
            owner,
            victim,
            Ab::ELECTROMAGNETIC_REPULSION,
            origin,
            knockback,
            duration,
        );
    }

    /// Damage hook for Disruptor's Electromagnetic Repulsion innate: accumulating >= 250 enemy
    /// damage within 7s triggers a cooldown-gated AoE Magical blast and knockback around Disruptor.
    #[inline(never)]
    pub fn on_damage_disruptor(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.amount <= 0 || blow.removal {
                continue;
            }
            let target = blow.target;
            if !self.alive(target)
                || !self.passive_active(target, Ab::ELECTROMAGNETIC_REPULSION)
                || self.wears_illusion(target)
                || !self.has_ability_or_innate(target, Ab::ELECTROMAGNETIC_REPULSION)
            {
                continue;
            }
            let Some(src) = blow.source.filter(|&src| self.foes(src, target)) else {
                continue;
            };
            let effect_r = self.ability_reach(
                target,
                Ab::ELECTROMAGNETIC_REPULSION,
                self.lv_int(
                    target,
                    &DISRUPTOR_ELECTROMAGNETIC_REPULSION_V.effect_radius,
                    0,
                ),
            );
            let in_radius = self.pos(target).zip(self.pos(src)).is_some_and(|(tp, sp)| {
                let hull = self.hull.get(src).map_or(Fixed::ZERO, |h| h.bound);
                tp.within(sp, effect_r + hull)
            });
            if !in_radius {
                continue;
            }
            if self.charge_repulsion(target, blow.health_lost)
                && let Some(origin) = self.pos(target)
            {
                let radius = self.lv_int(
                    target,
                    &DISRUPTOR_ELECTROMAGNETIC_REPULSION_V.effect_radius,
                    0,
                );
                for victim in self.enemy_area_targets(
                    target,
                    origin,
                    dotaoss_sim::game::Radius::aoe(radius),
                    true,
                ) {
                    self.trigger_repulsion_on_victim(target, victim, origin, false);
                }
            }
        }
    }

    fn charge_repulsion(&mut self, target: Entity, damage: Fixed) -> bool {
        let reset_ticks = self.lv_ticks(
            target,
            &DISRUPTOR_ELECTROMAGNETIC_REPULSION_V.damage_reset_interval,
            0,
        );
        let threshold = self.lv_int(
            target,
            &DISRUPTOR_ELECTROMAGNETIC_REPULSION_V.damage_threshold,
            0,
        );
        let entries = &mut self.disruptor.repulsion;
        let index = entries
            .iter()
            .position(|entry| entry.unit == target)
            .unwrap_or_else(|| {
                entries.push(RepulsionAccum {
                    unit: target,
                    damage: Fixed::ZERO,
                    last_tick: self.tick,
                });
                entries.len() - 1
            });
        let entry = &mut entries[index];
        if self.tick.saturating_sub(entry.last_tick) > reset_ticks {
            entry.damage = Fixed::ZERO;
        }
        entry.last_tick = self.tick;
        entry.damage += damage;
        if entry.damage < Fixed::from_int(threshold) {
            return false;
        }

        let ability = Ab::ELECTROMAGNETIC_REPULSION;
        let cooldown = self.ability_cooldown(target, ability, 1);
        let Some(slot) = self
            .abilities
            .get_mut(target)
            .and_then(|book| book.slots.iter_mut().find(|slot| slot.id == ability))
        else {
            return false;
        };
        if slot.cooldown != 0 {
            return false;
        }
        slot.cooldown = cooldown;
        self.disruptor.repulsion[index].damage = Fixed::ZERO;
        true
    }

    /// Lets `unit`, put down at `at` by a relocation, out of every Kinetic Field whose ring
    /// `at` lies outside.
    pub fn release_from_kinetic_fields(&mut self, unit: Entity, at: Vec2) {
        for field in &mut self.disruptor.fields {
            if !at.within(field.center, field.radius) {
                field.trapped.retain(|&held| held != unit);
            }
        }
    }

    /// Cleans up Disruptor runtime state on death, reincarnation, reset, or despawn.
    #[inline(never)]
    pub fn teardown_disruptor(&mut self, entity: Entity, full: bool) {
        self.disruptor
            .glimpses
            .retain(|g| g.target != entity && (!full || g.caster != entity));
        self.disruptor.repulsion.retain(|r| r.unit != entity);
        for f in &mut self.disruptor.fields {
            f.trapped.retain(|&u| u != entity);
        }
        if full {
            self.disruptor.pos_history.retain(|h| h.unit != entity);
            self.disruptor.corpse_strikes.retain(|c| c.caster != entity);
            self.disruptor.fields.retain(|f| f.owner != entity);
            self.disruptor.fences.retain(|f| f.owner != entity);
            self.disruptor.storms.retain(|s| s.owner != entity);
        } else {
            self.leave_thunder_strikes(entity);
        }
    }
}

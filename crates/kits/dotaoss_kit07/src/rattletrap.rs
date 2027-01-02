use dotaoss_core::heroes::rattletrap::POWER_COG_UNIT;
use dotaoss_core::heroes::rattletrap::data::{
    RATTLETRAP_BATTERY_ASSAULT_V, RATTLETRAP_HOOKSHOT_V, RATTLETRAP_JETPACK_V,
    RATTLETRAP_OVERCLOCKING_V, RATTLETRAP_POWER_COGS_V, RATTLETRAP_ROCKET_FLARE_V,
};
use dotaoss_core::heroes::rattletrap::stats::JetpackForm;
use dotaoss_core::{
    Dispel as CoreDispel, Laying, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map,
    facing_towards, move_towards, per_tick, percent_to_bp, point_ahead, point_along, rules as r,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, ItemId, Team, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::rattletrap::{
    BatteryAssaultState, COG_COUNT, Cog, CogRing, CogShock, HookshotState, Jetpack,
    MAX_COGS_PER_OWNER, MAX_ROCKET_FLARES, OVERCLOCKED_ROCKET_OFFSETS, RocketImpact,
};
use dotaoss_sim::game::{
    CastCx, CastResult, Purpose, RemovalReason, UnitOrder, WENT_OFF, WaveArrival, World,
    retain_state,
};

#[dotaoss_derive::kit(RattletrapKit)]
impl World {
    pub fn has_overclocking(&self, unit: Entity) -> bool {
        self.has_effect(unit, Ef::OVERCLOCKING)
    }

    pub fn consume_chainmail(&mut self, unit: Entity) {
        let per_chainmail = self.laid_stat(Ef::ARMOR_POWER_CHAINMAIL, unit, 0).delta;
        self.add_modifier_stacks(
            unit,
            Some(unit),
            Some(Inflictor::Item(ItemId::CHAINMAIL)),
            Ef::ARMOR_POWER_CHAINMAIL,
            CoreDispel::No,
            1,
            u16::MAX,
            per_chainmail,
            None,
        );
    }

    /// Q — Battery Assault: periodic random-target shrapnel dealing Magical damage + 0.1s ministun.
    pub fn cast_battery_assault(&mut self, cast: CastCx) -> CastResult {
        let (c, lvl) = (cast.caster, cast.level);
        if !self.alive(c) {
            return None;
        }
        let d = &RATTLETRAP_BATTERY_ASSAULT_V;
        let dur = self.lv_ticks(c, &d.duration, lvl);
        self.lay_mod(
            c,
            Mk::state(Ef::BATTERY_ASSAULT, ModFlags::NONE),
            c,
            Ab::BATTERY_ASSAULT,
            dur,
        );
        self.rattletrap.battery.retain(|b| b.unit != c);
        self.rattletrap.battery.push(BatteryAssaultState {
            unit: c,
            level: lvl as u8,
            next_pulse_in: 1,
        });
        WENT_OFF
    }

    pub fn cast_power_cogs(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let center = self.pos(caster).filter(|_| self.alive(caster))?;
        let d = &RATTLETRAP_POWER_COGS_V;
        let (radius_value, trigger_value, push_value) = if self.has_overclocking(caster) {
            (
                &d.cogs_radius_overclock,
                &d.trigger_distance_overclock,
                &d.push_duration_overclock,
            )
        } else {
            (&d.cogs_radius, &d.trigger_distance, &d.push_duration)
        };
        let radius = self.lv_int(caster, radius_value, level);
        let duration = self.lv_ticks(caster, &RATTLETRAP_POWER_COGS_V.duration, level);
        let hits = self.lv_int(caster, &RATTLETRAP_POWER_COGS_V.attacks_to_destroy, level) as u16;
        self.remove_cog_rings(caster);
        let cog_positions: Vec<Vec2> = (0..COG_COUNT)
            .map(|index| {
                let angle = Angle {
                    brads: (index * 65536 / COG_COUNT) as u16,
                };
                point_ahead(center, angle, r::units(radius))
            })
            .collect();
        let cogs = cog_positions
            .iter()
            .map(|&pos| self.spawn_power_cog(caster, pos, duration, hits))
            .collect();
        let extra_pull = self.lv_int(caster, &d.extra_pull_buffer, level);
        let inner_radius = r::units((radius + extra_pull).max(0));
        self.settle_power_cogs_units(caster, center, inner_radius, &cog_positions);
        let ring = CogRing {
            owner: caster,
            center,
            radius,
            trigger_dist: self.lv_int(caster, trigger_value, level),
            damage: self.lv_int(caster, &RATTLETRAP_POWER_COGS_V.damage, level),
            mana_burn: self.lv_int(caster, &RATTLETRAP_POWER_COGS_V.mana_burn, level),
            mana_burn_dmg_pct: self.lv_int(
                caster,
                &RATTLETRAP_POWER_COGS_V.mana_burn_as_damage_pct,
                level,
            ),
            push_len: self.lv_int(caster, &RATTLETRAP_POWER_COGS_V.push_length, level),
            push_ticks: self.lv_ticks(caster, push_value, level),
            cogs,
            level: level as u8,
        };
        self.rattletrap.cog_rings.push(ring);
        self.ensure_stats(caster);
        WENT_OFF
    }

    fn settle_power_cogs_units(
        &mut self,
        caster: Entity,
        center: Vec2,
        inner_radius: Fixed,
        cog_positions: &[Vec2],
    ) {
        let Some(side) = self.team.get(caster).copied() else {
            return;
        };
        let inside_enemies: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&unit| {
                self.valid_area_enemy(side, unit, true)
                    && self
                        .pos(unit)
                        .is_some_and(|pos| pos.within(center, inner_radius))
            })
            .collect();
        self.lay_bodies();
        for enemy in inside_enemies {
            if let Some(spot) = self.find_clear_space_for(enemy, center, true) {
                if let Some(tr) = self.transform.get_mut(enemy) {
                    tr.step_to(spot);
                }
                self.forget_walk(enemy);
                self.lay_bodies();
            }
        }
        let cog_col = r::units(POWER_COG_UNIT.collision);
        let overlapping: Vec<(Entity, Vec2)> = self
            .entities
            .iter()
            .filter_map(|unit| {
                if unit == caster
                    || !self.alive(unit)
                    || self.structure(unit)
                    || self.kind.get(unit) == Some(&dotaoss_proto::UnitKind::Ward)
                    || self.is_out_of_world(unit)
                    || self.pathing_flight(unit)
                    || self.phased(unit)
                {
                    return None;
                }
                let pos = self.pos(unit)?;
                let col = self
                    .hull
                    .get(unit)
                    .map_or(Fixed::ZERO, |hull| hull.collision);
                cog_positions
                    .iter()
                    .any(|&cog_pos| pos.within(cog_pos, col + cog_col))
                    .then_some((unit, pos))
            })
            .collect();
        for (unit, pos) in overlapping {
            if let Some(spot) = self.find_clear_space_for(unit, pos, true)
                && spot != pos
            {
                if let Some(tr) = self.transform.get_mut(unit) {
                    tr.step_to(spot);
                }
                self.forget_walk(unit);
                self.lay_bodies();
            }
        }
    }

    fn spawn_power_cog(&mut self, owner: Entity, pos: Vec2, duration: u32, hits: u16) -> Cog {
        let unit = self.spawn_timed_summon(
            owner,
            Ab::POWER_COGS,
            &POWER_COG_UNIT,
            pos,
            duration,
            Some(hits),
            MAX_COGS_PER_OWNER,
        );
        self.lay_mod(
            unit,
            Mk::state(Ef::POWER_COG, ModFlags::NONE),
            owner,
            Ab::POWER_COGS,
            duration,
        );
        Cog {
            unit,
            armed: true,
            destination: None,
        }
    }

    fn remove_cog_rings(&mut self, owner: Entity) {
        let previous: Vec<_> = self
            .rattletrap
            .cog_rings
            .extract_if(.., |ring| ring.owner == owner)
            .collect();
        for cog in previous.into_iter().flat_map(|ring| ring.cogs) {
            if self.entities.contains(cog.unit) {
                self.despawn(cog.unit);
            }
        }
    }

    pub fn cast_rocket_flare(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let (from, to, team) = self.point_aimed(cast)?;
        let overclocked = self.has_overclocking(caster);
        let rocket_count = if overclocked {
            1 + OVERCLOCKED_ROCKET_OFFSETS.len()
        } else {
            1
        };
        if self.rocket_count() > MAX_ROCKET_FLARES - rocket_count {
            return None;
        }
        let d = &RATTLETRAP_ROCKET_FLARE_V;
        let adjust = self.consume_ability_charge(caster, Ab::ROCKET_FLARE)?;
        let speed = self.lv_int(caster, &d.speed, level);
        let mut impact = RocketImpact {
            radius: self.lv_int(caster, &d.radius, level),
            damage: self.lv_int(caster, &d.damage, level),
            slow_pct: -self
                .laid_stat(Ef::ROCKET_FLARE_SLOW, caster, level)
                .delta
                .move_speed_pct(),
            slow_ticks: self.lv_ticks(caster, &d.slow_duration, level),
            vision_ticks: self.lv_ticks(caster, &d.duration, level),
            flight_vision_radius: self.lv_int(caster, &d.projectile_vision_radius, level),
            flight_vision_ticks: self.lv_ticks(caster, &d.projectile_vision_duration, level),
            flight_vision_interval: self.lv_ticks(caster, &d.projectile_vision_tick_rate, level),
            true_sight: self.lv_int(caster, &d.true_sight, level) > 0,
            vision_at: self.tick,
        };
        let extra = &RATTLETRAP_OVERCLOCKING_V;
        if overclocked {
            let damage = 100 + self.lv_int(caster, &extra.rocket_flare_damage_pct, 0);
            let duration = 100 + self.lv_int(caster, &extra.rocket_flare_duration_pct, 0) as u32;
            impact.damage = impact.damage * damage / 100;
            impact.vision_ticks = impact.vision_ticks * duration / 100;
            impact.slow_ticks = impact.slow_ticks * duration / 100;
        }
        let heading = facing_towards(from, to);
        let interval = self.lv_ticks(caster, &extra.rocket_flare_interval, 0);
        let offset =
            r::units(impact.radius * self.lv_int(caster, &extra.rocket_flare_offset_pct, 0) / 100);
        for index in 0..rocket_count {
            let aim = if index == 0 {
                to
            } else {
                let facing = Angle {
                    brads: heading
                        .brads
                        .wrapping_add(OVERCLOCKED_ROCKET_OFFSETS[index - 1]),
                };
                clamp_to_map(point_ahead(to, facing, offset))
            };
            let launch_at = self.tick + index as u32 * interval;
            impact.vision_at = launch_at;
            self.spawn_ground_missile(
                caster,
                (from, aim, team),
                Ab::ROCKET_FLARE,
                speed,
                launch_at,
                WaveArrival::Rocket(impact),
            );
        }
        Some(adjust)
    }

    pub fn rocket_count(&self) -> usize {
        self.ground_wave
            .iter()
            .filter(|(_, wave)| matches!(wave.on_arrive, Some(WaveArrival::Rocket(_))))
            .count()
    }

    /// D (Scepter) — Overclocking supercharges the caster’s Clockwerk abilities.
    pub fn cast_overclocking(&mut self, cast: CastCx) -> CastResult {
        let c = cast.caster;
        if !self.alive(c) || !self.has_scepter(c) {
            return None;
        }
        let dur = self.lv_ticks(c, &RATTLETRAP_OVERCLOCKING_V.buff_duration, 0);
        self.lay_stat_mod(
            c,
            Mk::state(Ef::OVERCLOCKING, ModFlags::NONE),
            c,
            Ab::OVERCLOCKING,
            dur,
        );
        if self.jetpack_flying(c) {
            let flight_delta = self.jetpack_flight(c).delta;
            self.modifiers.edit_matching_with_delta(
                c,
                |held| held.kind.effect_id() == Ef::JETPACK,
                |_held, _extra, delta| *delta = flight_delta,
            );
            self.ensure_stats(c);
        }
        WENT_OFF
    }

    /// The three-second recovery slows movement and attacks.
    pub fn on_overclocking_expired(&mut self, unit: Entity) {
        if !self.alive(unit) {
            return;
        }
        let dur = self.lv_ticks(unit, &RATTLETRAP_OVERCLOCKING_V.debuff_duration, 0);
        if dur > 0 {
            self.lay_stat_mod(
                unit,
                self.laid_mod(Ef::OVERCLOCKING_DEBUFF, unit, 0),
                unit,
                Ab::OVERCLOCKING,
                dur,
            );
        }
    }

    pub fn cast_jetpack(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        if !self.alive(caster) || !self.has_shard(caster) {
            return None;
        }
        let duration = self.lv_ticks(caster, &RATTLETRAP_JETPACK_V.duration, 0);
        self.rattletrap.jetpacks.retain(|it| it.unit != caster);
        self.rattletrap.jetpacks.push(Jetpack {
            unit: caster,
            until: self.tick + duration,
            flying: true,
        });
        self.lay_mod(
            caster,
            Mk::Marker {
                effect: Ef::JETPACK_TRACKER,
            },
            caster,
            Ab::JETPACK,
            duration,
        );
        self.take_off(caster, duration);
        let wait = self.ability_cooldown(caster, Ab::JETPACK_TOGGLE, 1);
        if let Some(book) = self.abilities.get_mut(caster)
            && let Some(toggle) = book
                .slots
                .iter_mut()
                .find(|slot| slot.id == Ab::JETPACK_TOGGLE)
        {
            toggle.cooldown = wait;
        }
        WENT_OFF
    }

    fn take_off(&mut self, unit: Entity, ticks: u32) {
        let flight = self.jetpack_flight(unit);
        self.lay_stat_mod(unit, flight, unit, Ab::JETPACK, ticks);
    }

    fn jetpack_flight(&self, unit: Entity) -> dotaoss_core::DeltaModifier {
        let values = self.caster_values(unit);
        let laying = Laying::new(0, &values).with_form(if self.has_overclocking(unit) {
            JetpackForm::Overclocked
        } else {
            JetpackForm::Plain
        });
        Mk::stat_mod(
            Ef::JETPACK,
            Self::effect_stat(Ef::JETPACK, &laying).delta,
            ModFlags::FLIES
                .and(ModFlags::FLYING_VISION)
                .and(ModFlags::FREE_PATHING)
                .and(ModFlags::DISARMED),
        )
    }

    /// Lands Clockwerk, or takes him off again for what is left of the Jetpack's time, which runs
    /// on while it is switched off.
    pub fn cast_jetpack_toggle(&mut self, cast: CastCx) -> CastResult {
        let unit = cast.caster;
        let now = self.tick;
        let mut jetpacks = self.rattletrap.jetpacks.iter_mut();
        let jetpack = jetpacks.find(|it| it.unit == unit && it.until > now)?;
        jetpack.flying = !jetpack.flying;
        let Jetpack { until, flying, .. } = *jetpack;
        if flying {
            self.take_off(unit, until - now);
        } else {
            self.remove_effect(unit, RemovalReason::Removed, Ef::JETPACK);
        }
        WENT_OFF
    }

    pub fn land_jetpack(&mut self, unit: Entity) {
        self.ensure_stats(unit);
        self.land_clockwerk_movement(unit);
    }

    fn land_clockwerk_movement(&mut self, unit: Entity) {
        if let Some(pos) = self.pos(unit) {
            let landing = self.settle_landing_for(unit, pos);
            if let Some(transform) = self.transform.get_mut(unit) {
                transform.step_to(landing.at);
            }
            self.forget_walk(unit);
        }
    }

    /// R — Hookshot: long-range grappling hook latching onto first unit (ally or enemy) with BKB-piercing stun.
    pub fn cast_hookshot(&mut self, cast: CastCx) -> CastResult {
        let (c, lvl, tgt) = (cast.caster, cast.level, cast.target);
        let range = self.reach_of(
            c,
            self.ability_cast_range(c, Ab::HOOKSHOT, (lvl + 1) as u8, false),
        );
        let (from, to, team) = self.validate_point_cast(c, Ab::HOOKSHOT, tgt, Some(range))?;
        let d = &RATTLETRAP_HOOKSHOT_V;
        let speed = self.lv_int(c, &d.speed, lvl).max(100);
        let latch_radius = self.lv_int(c, &d.latch_radius, lvl);
        let mut stun_radius = self.lv_int(c, &d.stun_radius, lvl);
        let mut stun_ticks = self.lv_ticks(c, &d.duration, lvl);
        let damage = self.lv_int(c, &d.damage, lvl);
        if self.has_overclocking(c) {
            let oc = &RATTLETRAP_OVERCLOCKING_V;
            let r_pct = self.lv_int(c, &oc.hookshot_radius_bonus_pct, 0);
            let d_pct = self.lv_int(c, &oc.hookshot_duration_bonus_pct, 0);
            stun_radius = stun_radius * (100 + r_pct) / 100;
            stun_ticks = (u64::from(stun_ticks) * (100 + d_pct) as u64 / 100) as u32;
        }
        let dir = if to == from {
            let facing = self.facing_of(c);
            point_ahead(from, facing, Fixed::ONE) - from
        } else {
            to - from
        };
        if let Some(tr) = self.transform.get_mut(c) {
            tr.facing = facing_towards(from, from + dir);
        }
        self.stop_hookshots(c, false);
        let facing = facing_towards(from, from + dir);
        let mut wave = dotaoss_sim::game::GroundWave::new(
            c,
            from,
            (0, 0),
            range,
            speed,
            dotaoss_sim::game::WaveShape::Swept {
                radius: r::units(latch_radius),
            },
            dotaoss_sim::game::WavePayload::Hookshot {
                stun_radius,
                stun_ticks,
                damage,
            },
        );
        wave.destination = Some(dotaoss_core::clamp_to_map(point_along(
            from,
            from + dir,
            r::units(range),
        )));
        wave.stop_on_first_hit = true;
        self.spawn_ground_wave(facing, team, wave);
        WENT_OFF
    }

    pub fn on_attack_landed_rattletrap(&mut self, attacker: Entity, target: Entity) {
        if !self.alive(target) || !self.owns_power_cog(attacker, target) {
            return;
        }
        let Some((from, pos)) = self.pos(attacker).zip(self.pos(target)) else {
            return;
        };
        let Some(ring) = self
            .rattletrap
            .cog_rings
            .iter()
            .find(|ring| ring.owner == attacker)
        else {
            return;
        };
        let distance = self.lv_int(
            attacker,
            &RATTLETRAP_POWER_COGS_V.projectile_distance,
            usize::from(ring.level),
        );
        let direction = if pos == from {
            self.facing_of(attacker)
        } else {
            facing_towards(from, pos)
        };
        let destination = clamp_to_map(point_ahead(pos, direction, r::units(distance)));
        if let Some(cog) = self
            .rattletrap
            .cog_rings
            .iter_mut()
            .flat_map(|ring| &mut ring.cogs)
            .find(|cog| cog.unit == target && cog.destination.is_none())
        {
            cog.destination = Some(destination);
            cog.armed = true;
        }
    }

    #[inline(never)]
    pub fn tick_rattletrap(&mut self) {
        self.tick_battery_assault();
        self.tick_power_cogs();
        self.tick_jetpacks();
        self.tick_hookshots();
    }

    fn tick_jetpacks(&mut self) {
        // Dota 7.42a build 6997: Jetpack moves the flying hero forward along its facing even
        // without an active move order.
        retain_state!(self.rattletrap.jetpacks, |jetpack| {
            // A flight a dispel cut short takes the rest of the Jetpack with it.
            let unit = jetpack.unit;
            let cut_short = jetpack.flying && !self.jetpack_flying(unit);
            if !self.alive(unit) || cut_short || jetpack.until <= self.tick {
                return false;
            }
            if !jetpack.flying
                || self.is_out_of_world(unit)
                || self.push.contains(unit)
                || self.controlled(unit, dotaoss_core::Control::Stun)
                || self.rooted(unit)
                || self.feared(unit)
                || self.taunted(unit)
                || self.is_channelling(unit)
            {
                return true;
            }
            if self.orders.get(unit).is_some_and(|order| {
                !matches!(
                    order.current,
                    UnitOrder::Idle | UnitOrder::Stand | UnitOrder::Hold
                )
            }) {
                return true;
            }
            let (Some(tf), Some(stats)) = (
                self.transform.get(unit).copied(),
                self.stats.get(unit).copied(),
            ) else {
                return true;
            };
            let along = dotaoss_core::Along::new(
                dotaoss_core::Path::Steered {
                    desired: None,
                    turn_rate: Angle {
                        brads: stats.turn_rate,
                    },
                },
                dotaoss_proto::Tick::new(self.tick),
                dotaoss_proto::Ticks::new(jetpack.until.saturating_sub(self.tick)),
                stats.move_speed,
            );
            let next = self.step_along(unit, tf.pos, along);
            if next != tf.pos
                && let Some(transform) = self.transform.get_mut(unit)
            {
                transform.step_to(next);
            }
            true
        });
    }

    fn tick_battery_assault(&mut self) {
        retain_state!(self.rattletrap.battery, |pulse| {
            if !self.alive(pulse.unit) || !self.has_effect(pulse.unit, Ef::BATTERY_ASSAULT) {
                return false;
            }
            pulse.next_pulse_in = pulse.next_pulse_in.saturating_sub(1);
            if pulse.next_pulse_in == 0 {
                pulse.next_pulse_in = self.lv_ticks(
                    pulse.unit,
                    &RATTLETRAP_BATTERY_ASSAULT_V.interval,
                    usize::from(pulse.level),
                ) as u16;
                self.fire_battery_assault(*pulse);
            }
            true
        });
    }

    fn fire_battery_assault(&mut self, pulse: BatteryAssaultState) {
        let caster = pulse.unit;
        let Some(origin) = self.pos(caster) else {
            return;
        };
        let level = usize::from(pulse.level);
        let overclocked = self.has_overclocking(caster);
        let radius_value = if overclocked {
            &RATTLETRAP_BATTERY_ASSAULT_V.overclocking_radius
        } else {
            &RATTLETRAP_BATTERY_ASSAULT_V.radius
        };
        let radius = self.lv_int(caster, radius_value, level);
        let side = self.team.get(caster).copied().unwrap_or(Team::Neutral);
        let foes: Vec<_> = self
            .enemy_area_targets(caster, origin, dotaoss_sim::game::Radius::aoe(radius), true)
            .into_iter()
            .filter(|&unit| self.shows(side, unit))
            .collect();
        if overclocked {
            for target in foes {
                self.battery_assault_hit(caster, target, level);
            }
        } else if !foes.is_empty() {
            let index = self
                .rng
                .global(Purpose::DamageRoll)
                .below(foes.len() as u32) as usize;
            self.battery_assault_hit(caster, foes[index], level);
        }
    }

    fn battery_assault_hit(&mut self, caster: Entity, target: Entity, level: usize) {
        let data = &RATTLETRAP_BATTERY_ASSAULT_V;
        let base = self.lv_int(caster, &data.damage, level);
        let multiplier = if self.is_hero(target) {
            1
        } else {
            self.lv_int(caster, &data.creep_damage_multiplier, level)
                .max(1)
        };
        self.magic_hit(caster, Ab::BATTERY_ASSAULT, target, base * multiplier);
        self.lay_mod(
            target,
            Mk::Stunned,
            caster,
            Ab::BATTERY_ASSAULT,
            dotaoss_core::ticks_of_ms(100),
        );
    }

    fn tick_power_cogs(&mut self) {
        retain_state!(self.rattletrap.cog_rings, |ring| {
            let mut shocked = Vec::new();
            for index in 0..ring.cogs.len() {
                self.tick_power_cog(ring, index, &mut shocked);
            }
            ring.cogs.retain(|cog| self.alive(cog.unit));
            !ring.cogs.is_empty()
        });
    }

    fn tick_power_cog(&mut self, ring: &mut CogRing, index: usize, shocked: &mut Vec<Entity>) {
        let mut cog = ring.cogs[index];
        let Some(pos) = self.pos(cog.unit).filter(|_| self.alive(cog.unit)) else {
            return;
        };
        let next = if let Some(destination) = cog.destination {
            let speed = self.lv_int(
                ring.owner,
                &RATTLETRAP_POWER_COGS_V.projectile_speed,
                usize::from(ring.level),
            );
            move_towards(pos, destination, per_tick(r::units(speed)))
        } else {
            // Clockwerk moves freely through his own stationary cogs, temporarily sinking them
            // (`PHASED`) while passing over them rather than destroying them.
            let sunk =
                self.alive(ring.owner) && self.within_reach(ring.owner, cog.unit, r::units(48));
            let desired = if sunk {
                ModFlags::PHASED
            } else {
                ModFlags::NONE
            };
            let mut changed = false;
            if let Some(mods) = self.modifiers.get_mut(cog.unit)
                && let Some(held) = mods
                    .iter_mut()
                    .find(|h| h.kind.effect_id() == Ef::POWER_COG)
            {
                let next_kind = Mk::state(Ef::POWER_COG, desired).kind;
                if held.kind != next_kind {
                    held.set_kind(next_kind);
                    changed = true;
                }
            }
            if changed {
                self.ensure_stats(cog.unit);
            }
            pos
        };
        if cog.armed
            && let Some(target) = self.cog_shock_target(ring, cog, pos, next, shocked)
        {
            shocked.push(target);
            self.shock_with_cog(ring, target, next);
            cog.armed = false;
        }
        if let Some(destination) = cog.destination {
            if let Some(transform) = self.transform.get_mut(cog.unit) {
                transform.step_to(next);
            }
            if next == destination {
                cog.destination = None;
            }
        }
        ring.cogs[index] = cog;
    }

    fn cog_shock_target(
        &self,
        ring: &CogRing,
        cog: Cog,
        from: Vec2,
        to: Vec2,
        shocked: &[Entity],
    ) -> Option<Entity> {
        let side = *self.team.get(ring.owner)?;
        self.entities
            .iter()
            .filter(|&enemy| {
                self.valid_area_enemy(side, enemy, false)
                    && (self.is_hero(enemy)
                        || (!self.is_ancient(enemy)
                            && self
                                .stats
                                .get(enemy)
                                .is_some_and(|stats| stats.max_mana > Fixed::ZERO)))
                    && !self.blocks_instant_effect(enemy, false)
                    && !shocked.contains(&enemy)
                    && !self.has_effect(enemy, Ef::POWER_COG_PUSH)
                    && (cog.destination.is_some()
                        || self.pos(enemy).is_some_and(|pos| {
                            !pos.within(ring.center, r::units(ring.radius - 16))
                        }))
                    && self.swept_hit(enemy, from, to, r::units(ring.trigger_dist))
            })
            .min_by_key(|&enemy| self.pos(enemy).map(|pos| pos.distance_squared(from)))
    }

    fn shock_with_cog(&mut self, ring: &CogRing, enemy: Entity, origin: Vec2) {
        if self.blocks_instant_effect(enemy, false) {
            return;
        }
        let shock = CogShock {
            owner: ring.owner,
            victim: enemy,
            damage: ring.damage,
            mana_burn: ring.mana_burn,
            mana_burn_dmg_pct: ring.mana_burn_dmg_pct,
        };
        if self
            .stats
            .get(enemy)
            .is_some_and(|stats| stats.forced_move_immune)
        {
            self.deliver_cog_shock(shock);
            return;
        }
        if self.has_effect(enemy, Ef::POWER_COG_PUSH) {
            return;
        }
        let Some(vpos) = self.pos(enemy) else {
            return;
        };
        self.rattletrap
            .cog_shocks
            .retain(|queued| queued.victim != enemy);
        self.rattletrap.cog_shocks.push(shock);
        self.lay_mod(
            enemy,
            Mk::state(Ef::POWER_COG_PUSH, ModFlags::NONE),
            ring.owner,
            Ab::POWER_COGS,
            ring.push_ticks,
        );
        self.interrupt_marci_motion(enemy);
        let facing = if vpos == origin {
            self.facing_of(ring.owner)
        } else {
            facing_towards(origin, vpos)
        };
        let aim = clamp_to_map(point_ahead(vpos, facing, r::units(ring.push_len)));
        let speed = Fixed::from_ratio(
            ring.push_len * r::TICKS_PER_SECOND as i32,
            ring.push_ticks.max(1) as i32,
        );
        let push = self
            .push_from(
                ring.owner,
                Inflictor::Ability(Ab::POWER_COGS),
                [vpos, aim],
                speed,
            )
            .with_clock(self.tick.saturating_sub(1), ring.push_ticks);
        if !self.start_forced_motion(enemy, push) {
            self.clear_cog_push(enemy);
        }
    }

    fn deliver_cog_shock(&mut self, shock: CogShock) {
        if !self.alive(shock.victim) || self.blocks_instant_effect(shock.victim, false) {
            return;
        }
        let drained = self
            .drain_mana(shock.victim, Fixed::from_int(shock.mana_burn))
            .to_int();
        let damage = shock.damage + drained * shock.mana_burn_dmg_pct / 100;
        self.push_piercing_spell_hit(
            Some(shock.owner),
            Ab::POWER_COGS,
            shock.victim,
            damage,
            Dk::Magical,
        );
    }

    pub fn clear_cog_push(&mut self, unit: Entity) {
        let shocks: Vec<_> = self
            .rattletrap
            .cog_shocks
            .extract_if(.., |shock| shock.victim == unit)
            .collect();
        self.remove_effect(unit, RemovalReason::Consumed, Ef::POWER_COG_PUSH);
        for shock in shocks {
            self.deliver_cog_shock(shock);
        }
    }

    pub fn end_cog_push(&mut self, unit: Entity) {
        self.rattletrap
            .cog_shocks
            .retain(|shock| shock.victim != unit);
        if self
            .push
            .get(unit)
            .is_some_and(|push| push.inflictor == Inflictor::Ability(Ab::POWER_COGS))
        {
            self.push.remove(unit);
            self.land_clockwerk_movement(unit);
        }
    }

    pub fn rocket_flight_vision(&mut self, side: Team, at: Vec2, rocket: &mut RocketImpact) {
        if self.tick >= rocket.vision_at {
            self.rocket_vision(
                side,
                at,
                rocket.flight_vision_radius,
                rocket.flight_vision_ticks,
                rocket.true_sight,
            );
            rocket.vision_at = self.tick + rocket.flight_vision_interval;
        }
    }

    fn rocket_vision(&mut self, side: Team, at: Vec2, radius: i32, ticks: u32, true_sight: bool) {
        let detection = if true_sight {
            r::units(radius)
        } else {
            Fixed::ZERO
        };
        self.add_fow_viewer_with_truesight(side, at, radius, detection, ticks);
    }

    pub fn impact_rocket(&mut self, owner: Entity, side: Team, at: Vec2, rocket: RocketImpact) {
        let vision_radius = self.ability_reach_units(owner, Ab::ROCKET_FLARE, rocket.radius);
        self.rocket_vision(
            side,
            at,
            vision_radius,
            rocket.vision_ticks,
            rocket.true_sight,
        );
        let slow = Mk::stat_mod(
            Ef::ROCKET_FLARE_SLOW,
            StatDelta {
                move_speed_bp: percent_to_bp(-rocket.slow_pct),
                ..StatDelta::ZERO
            },
            ModFlags::NONE,
        );
        for enemy in self.enemy_area_targets(
            owner,
            at,
            dotaoss_sim::game::Radius::aoe(rocket.radius),
            true,
        ) {
            self.magic_hit(owner, Ab::ROCKET_FLARE, enemy, rocket.damage);
            self.lay_stat_mod(enemy, slow, owner, Ab::ROCKET_FLARE, rocket.slow_ticks);
        }
    }

    fn tick_hookshots(&mut self) {
        retain_state!(self.rattletrap.hooks, |hook| {
            if !self.alive(hook.caster) || self.is_out_of_world(hook.caster) {
                self.finish_hookshot(hook);
                return false;
            }
            self.tick_hookshot_pull(hook, hook.latched)
        });
    }

    pub fn latch_hookshot(&mut self, wave: &dotaoss_sim::game::GroundWave, target: Entity) {
        let dotaoss_sim::game::WavePayload::Hookshot {
            stun_radius,
            stun_ticks,
            damage,
        } = wave.payload
        else {
            return;
        };
        let Some(team) = self.team.get(wave.owner).copied() else {
            return;
        };
        let caster = wave.owner;
        let hook = HookshotState {
            caster,
            team,
            speed_per_tick: Fixed::from_ratio(wave.speed, r::TICKS_PER_SECOND as i32),
            stun_radius,
            stun_ticks,
            damage,
            latched: target,
            hit: Vec::new(),
            pull_until: self.tick + 2 * r::TICKS_PER_SECOND,
        };
        self.apply_ability_mod(
            caster,
            Mk::state(Ef::HOOKSHOT, ModFlags::NONE),
            Some(caster),
            Ab::HOOKSHOT,
            None,
        );
        if self.foes(caster, target) {
            self.lay_mod(target, Mk::Stunned, caster, Ab::HOOKSHOT, hook.stun_ticks);
        }
        self.rattletrap.hooks.push(hook);
    }

    fn tick_hookshot_pull(&mut self, hook: &mut HookshotState, target: Entity) -> bool {
        let positions = self.pos(hook.caster).zip(self.pos(target));
        let Some((from, to)) = positions.filter(|_| {
            self.tick < hook.pull_until && self.hookshot_latchable(hook.caster, target)
        }) else {
            self.finish_hookshot(hook);
            return false;
        };
        let stop_dist = self
            .hull
            .get(hook.caster)
            .map_or(Fixed::ZERO, |hull| hull.collision)
            + self
                .hull
                .get(target)
                .map_or(Fixed::ZERO, |hull| hull.collision)
            + r::units(dotaoss_data::measured::HOOKSHOT_LANDING_MARGIN);
        let stop = if from == to {
            to
        } else {
            point_along(to, from, stop_dist)
        };
        let next = move_towards(from, stop, hook.speed_per_tick);
        if let Some(transform) = self.transform.get_mut(hook.caster) {
            transform.step_to(next);
        }
        self.forget_walk(hook.caster);
        let arrived = next == stop || next.within(to, stop_dist);
        let swept_to = if arrived { to } else { next };
        let stun_radius = self.ability_reach(hook.caster, Ab::HOOKSHOT, hook.stun_radius);
        let enemies: Vec<_> = self
            .entities
            .iter()
            .filter(|&enemy| {
                (arrived || enemy != target)
                    && !hook.hit.contains(&enemy)
                    && self.valid_area_enemy(hook.team, enemy, true)
                    && self.swept_hit(enemy, from, swept_to, stun_radius)
            })
            .collect();
        for enemy in enemies {
            self.hookshot_hit(hook, enemy);
        }
        if arrived {
            self.finish_hookshot(hook);
        }
        !arrived
    }

    fn hookshot_hit(&mut self, hook: &mut HookshotState, enemy: Entity) {
        hook.hit.push(enemy);
        self.push_piercing_spell_hit(
            Some(hook.caster),
            Ab::HOOKSHOT,
            enemy,
            hook.damage,
            Dk::Magical,
        );
        self.lay_mod(
            enemy,
            Mk::Stunned,
            hook.caster,
            Ab::HOOKSHOT,
            hook.stun_ticks,
        );
    }

    fn finish_hookshot(&mut self, hook: &HookshotState) {
        self.remove_stat_effect(hook.caster, RemovalReason::Replaced, Ef::HOOKSHOT);
        if let Some(pos) = self.pos(hook.caster) {
            self.lay_bodies();
            let landing = self
                .find_clear_space_for(hook.caster, pos, true)
                .unwrap_or_else(|| self.resolve_landing_for(hook.caster, pos).at);
            if let Some(transform) = self.transform.get_mut(hook.caster) {
                transform.step_to(landing);
            }
            self.forget_walk(hook.caster);
        }
    }

    fn stop_hookshots(&mut self, unit: Entity, as_target: bool) {
        self.discard_ground_flights(unit, Ab::HOOKSHOT);
        let stopped: Vec<_> = self
            .rattletrap
            .hooks
            .extract_if(.., |hook| {
                hook.caster == unit || (as_target && hook.latched == unit)
            })
            .collect();
        for hook in stopped {
            self.finish_hookshot(&hook);
        }
    }

    /// Cleans up Clockwerk runtime state on death, reincarnation, reset, or despawn.
    #[inline(never)]
    pub fn teardown_rattletrap(&mut self, entity: Entity, full: bool) {
        self.rattletrap.battery.retain(|b| b.unit != entity);
        self.rattletrap.jetpacks.retain(|it| it.unit != entity);
        self.rattletrap
            .cog_shocks
            .retain(|shock| shock.victim != entity && (!full || shock.owner != entity));
        self.stop_hookshots(entity, true);
        if full {
            self.remove_cog_rings(entity);
        }
    }
}

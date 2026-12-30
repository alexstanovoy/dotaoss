use dotaoss_core::heroes::luna::data::{
    LUNA_ECLIPSE_V, LUNA_LUCENT_BEAM_V, LUNA_LUNAR_BLESSING_V, LUNA_LUNAR_ORBIT_V,
    LUNA_MOON_GLAIVE_V,
};
use dotaoss_core::heroes::luna::stats::LunarBlessingForm;
use dotaoss_core::heroes::luna::{
    LUNAR_ORBIT_EXPANSION_PERCENT, LUNAR_ORBIT_RADIUS_PERCENT, LUNAR_ORBIT_SETTLED_TURN,
    LUNAR_ORBIT_START, MAX_ECLIPSES,
};
use dotaoss_core::{
    Damage, Laying, ModFlags, ModifierKind, UnitTargets, degrees_to_brads, per_tick, point_ahead,
    rules,
};
use dotaoss_proto::{AbilityId, Angle, DamageKind, EffectId, Fixed, Inflictor, Target, Team, Vec2};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::luna::{
    BeamCount, Eclipse, GlaiveTouch, LunarOrbit, MAX_MOON_GLAIVES, MOON_GLAIVE, MoonGlaiveChain,
    diminished_potency,
};
use dotaoss_sim::game::{
    AreaQuery, CastCx, CastResult, Category, GroundZone, Hit, InstantAttackSpec, Landed, Modifier,
    Pierce, Purpose, Radius, TrackingPayload, TrackingProjectile, WENT_OFF, World, push_bounded,
    retain_state, wire_id,
};

#[dotaoss_derive::kit(LunaKit)]
impl World {
    /// Strikes `victim` with a single Lucent Beam from `caster` at 0-based `beam_level`,
    /// dealing Magical `beam_damage` and optionally stunning for `stun_duration`.
    fn strike_lucent_beam(
        &mut self,
        caster: Entity,
        victim: Entity,
        beam_level: usize,
        stun: bool,
    ) {
        if let Some(at) = self.pos(victim) {
            self.emit_spot_landed(Inflictor::Ability(AbilityId::LUCENT_BEAM), caster, at);
        }
        let dmg = self.lv_int(caster, &LUNA_LUCENT_BEAM_V.beam_damage, beam_level);
        self.push_hit(
            Some(caster),
            victim,
            dmg,
            DamageKind::Magical,
            Some(Inflictor::Ability(AbilityId::LUCENT_BEAM)),
        );
        if stun {
            let stun_ticks = self.lv_ticks(caster, &LUNA_LUCENT_BEAM_V.stun_duration, beam_level);
            self.lay_mod(
                victim,
                ModifierKind::Stunned,
                caster,
                AbilityId::LUCENT_BEAM,
                stun_ticks,
            );
        }
    }

    /// Casts Lucent Beam: Magical damage and mini-stun on the target (with L25 Left talent,
    /// bounces to the closest 2 additional enemies within `lucent_beam_bounce_range`).
    pub fn cast_lucent_beam(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        self.strike_lucent_beam(caster, uc.target, level, true);

        let extra = self
            .lv_int(
                caster,
                &LUNA_LUCENT_BEAM_V.lucent_beam_additional_targets,
                level,
            )
            .max(0) as usize;
        let bounce_r = self.lv_int(caster, &LUNA_LUCENT_BEAM_V.lucent_beam_bounce_range, level);
        if extra > 0 && bounce_r > 0 {
            let mut candidates: Vec<(i64, Entity)> = self
                .enemy_area_targets(caster, uc.to, Radius::aoe(bounce_r), false)
                .into_iter()
                .filter(|&e| e != uc.target)
                .filter_map(|e| {
                    let pos = self.pos(e)?;
                    Some((pos.distance_squared(uc.to), e))
                })
                .collect();
            candidates.sort_by_key(|&(distance, unit)| (distance, self.tie_key(caster, unit)));
            for (_, extra_victim) in candidates.into_iter().take(extra) {
                self.strike_lucent_beam(caster, extra_victim, level, true);
            }
        }
        WENT_OFF
    }

    /// Casts Lunar Orbit: grants incoming damage reduction (plus Shard extra reduction and MS)
    /// and revolves collision-damaging glaives around Luna for `rotating_glaives_duration`.
    pub fn cast_lunar_orbit(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let duration = self.lv_ticks(caster, &LUNA_LUNAR_ORBIT_V.rotating_glaives_duration, level);
        self.lay_stat_mod(
            caster,
            self.laid_mod(EffectId::LUNAR_ORBIT, caster, level),
            caster,
            AbilityId::LUNAR_ORBIT,
            duration,
        );
        self.luna.orbits.retain(|orbit| orbit.luna != caster);
        self.luna.orbits.push(LunarOrbit {
            luna: caster,
            level: level as u8,
            heading: LUNAR_ORBIT_START,
            radius: Fixed::ZERO,
            touches: Vec::new(),
        });
        WENT_OFF
    }

    fn tick_lunar_orbits(&mut self) {
        retain_state!(self.luna.orbits, |orbit| self.step_lunar_orbit(orbit));
    }

    /// Turns the glaives; they strike once they have spread out to the whole orbit.
    fn step_lunar_orbit(&mut self, orbit: &mut LunarOrbit) -> bool {
        let Some(center) = self
            .pos(orbit.luna)
            .filter(|_| self.has_effect(orbit.luna, EffectId::LUNAR_ORBIT))
        else {
            return false;
        };
        let values = &LUNA_LUNAR_ORBIT_V;
        let level = usize::from(orbit.level);
        let full = self
            .lv_fixed(orbit.luna, &values.rotating_glaives_movement_radius, level)
            .scale_pct(LUNAR_ORBIT_RADIUS_PERCENT);
        let degrees_a_second = self.lv_int(orbit.luna, &values.rotating_glaives_speed, level);
        let turn = degrees_to_brads(degrees_a_second) / rules::TICKS_PER_SECOND as u16;
        if orbit.radius < full {
            let scale = &values.rotating_glaives_movement_radius_expand_speed_scale;
            let speed = degrees_a_second * self.lv_int(orbit.luna, scale, level);
            let spread = per_tick(Fixed::from_int(speed)).scale_pct(LUNAR_ORBIT_EXPANSION_PERCENT);
            orbit.heading.brads = orbit.heading.brads.wrapping_sub(turn);
            orbit.radius = (orbit.radius + spread).min(full);
        } else {
            let (part, whole) = LUNAR_ORBIT_SETTLED_TURN;
            let settled = (u32::from(turn) * part / whole) as u16;
            orbit.heading.brads = orbit.heading.brads.wrapping_sub(settled);
        }
        if orbit.radius == full {
            self.strike_with_orbit(orbit, center);
        }
        true
    }

    /// Every glaive strikes a foe as it comes into the glaive's reach, and not again until the
    /// glaive has left it.
    fn strike_with_orbit(&mut self, orbit: &mut LunarOrbit, center: Vec2) {
        let values = &LUNA_LUNAR_ORBIT_V;
        let level = usize::from(orbit.level);
        let reach = self.lv_int(orbit.luna, &values.rotating_glaives_hit_radius, level);
        let glaives = self
            .lv_int(orbit.luna, &values.rotating_glaives, level)
            .clamp(1, i32::from(u8::MAX)) as u8;
        let (heading, radius) = (orbit.heading, orbit.radius);
        let touches = |world: &World, touch: &GlaiveTouch| {
            let behind = (u32::from(u16::MAX) + 1) * u32::from(touch.glaive) / u32::from(glaives);
            let ahead = Angle::from_brads(heading.brads.wrapping_sub(behind as u16));
            let blade = point_ahead(center, ahead, radius);
            world.pos(touch.foe).is_some_and(|at| {
                at.within(blade, rules::units(reach) + world.area_bound(touch.foe))
            })
        };
        orbit.touches.retain(|touch| touches(self, touch));
        let swept = Radius::fixed(radius.to_int() + reach);
        for foe in self.enemy_area_targets(orbit.luna, center, swept, true) {
            for glaive in 0..glaives {
                let touch = GlaiveTouch { glaive, foe };
                if touches(self, &touch) && !orbit.touches.contains(&touch) {
                    orbit.touches.push(touch);
                    self.strike_with_glaive(orbit.luna, foe, level);
                }
            }
        }
    }

    /// A glaive deals a share of Luna's average attack damage, and a damage block answers to it.
    fn strike_with_glaive(&mut self, luna: Entity, foe: Entity, level: usize) {
        let share = &LUNA_LUNAR_ORBIT_V.rotating_glaives_collision_damage;
        let percent = self.lv_int(luna, share, level);
        let attack = self
            .stats
            .get(luna)
            .map_or(0, |stats| stats.damage + stats.damage_spread / 2);
        self.hits.push_back(Hit {
            category: Category::Glaive,
            pierces_immunity: true,
            ..Hit::spell_damage(
                Some(luna),
                dotaoss_core::Credit::Ability(AbilityId::LUNAR_ORBIT),
                foe,
                Damage::whole(attack).percent(percent),
                DamageKind::Physical,
            )
        });
    }

    /// Moon Glaives starts a chain with the attack's damage and item potency.
    pub fn on_attack_landed_moon_glaives(&mut self, blow: &Landed) {
        let Some(mut chain) = self.build_moon_glaive_chain(blow) else {
            return;
        };
        if self.launch_next_moon_glaive(chain.attacker, &mut chain) {
            if self.moon_glaives.chains.len() >= MAX_MOON_GLAIVES {
                let evicted = self.moon_glaives.chains.remove(0);
                self.drop_moon_glaive_missile(evicted.missile);
            }
            self.moon_glaives.chains.push(chain);
        }
    }

    fn build_moon_glaive_chain(&self, blow: &Landed) -> Option<MoonGlaiveChain> {
        let attacker = blow.source?;
        let target = blow.target;
        let lvl = self.carried_level(attacker, AbilityId::MOON_GLAIVE);
        if lvl == 0
            || !self.passive_active(attacker, AbilityId::MOON_GLAIVE)
            || blow.inflictor == Some(MOON_GLAIVE)
        {
            return None;
        }
        let (at, side) = (self.pos(target)?, *self.team.get(attacker)?);
        let idx = usize::from(lvl - 1);
        let owner = self.illusion.get(attacker).map_or(attacker, |i| i.owner());
        let values = &LUNA_MOON_GLAIVE_V;
        let bounces = self.lv_int(owner, &values.bounces, idx).clamp(0, 32) as u8;
        let keep_pct = 100
            - self
                .lv_int(owner, &values.damage_reduction_percent, idx)
                .clamp(0, 100);
        let keep_potency_pct = 100
            - self
                .lv_int(owner, &values.effectiveness_reduction_percent, idx)
                .clamp(0, 100);
        // Patch 7.42: Moon Glaives bounces do not inherit primary-target critical strike multipliers.
        let base_damage = if blow.critical {
            self.stats.get(attacker).map_or(blow.dealt_damage, |s| {
                Damage::whole((s.damage + s.damage_spread / 2).max(0))
            })
        } else {
            blow.dealt_damage
        };
        let damage = base_damage.percent(keep_pct).health();
        if bounces == 0 || damage <= Fixed::ZERO {
            return None;
        }
        let radius = rules::units(self.lv_aoe(owner, &values.range, idx));
        let speed = self
            .stats
            .get(attacker)
            .and_then(|s| s.projectile_speed)
            .map(|p| p.to_int())
            .filter(|&s| s > 0)
            .unwrap_or_else(|| {
                dotaoss_core::heroes::luna::LUNA
                    .projectile_speed
                    .unwrap_or(900)
            });
        Some(MoonGlaiveChain {
            missile: attacker,
            attacker,
            team: side,
            at,
            struck: vec![target],
            leaps_left: bounces,
            damage,
            keep_pct,
            radius,
            speed,
            item_potency: diminished_potency(blow.item_potency, keep_potency_pct),
            keep_potency_pct,
        })
    }

    /// Resolves one Moon Glaive bounce missile arriving at its target and launches the next bounce.
    pub fn land_moon_glaive(&mut self, missile: Entity, proj: TrackingProjectile) {
        let Some(pos) = self
            .moon_glaives
            .chains
            .iter()
            .position(|chain| chain.missile == missile)
        else {
            return;
        };
        let mut chain = self.moon_glaives.chains.remove(pos);
        let next = proj.target;
        let landed_at = self.pos(next).unwrap_or(proj.last_pos);
        self.emit_projectile_landed(missile, &proj, landed_at);
        if self.alive(next) {
            if self.stats.get(chain.attacker).is_some() {
                self.perform_instant_attack(InstantAttackSpec {
                    fixed_damage_override: Some(Damage::fixed(chain.damage)),
                    item_potency: Some(chain.item_potency),
                    can_miss: false,
                    no_crit: true,
                    no_lifesteal: true,
                    no_cleave: true,
                    ..InstantAttackSpec::with_procs(
                        chain.attacker,
                        next,
                        dotaoss_core::Credit::from_inflictor(MOON_GLAIVE),
                    )
                });
            } else {
                // A glaive in flight can outlive the attacker's entity and equipment.
                self.push_splash_fixed(
                    Some(chain.attacker),
                    next,
                    chain.damage,
                    Some(MOON_GLAIVE),
                    Category::Plain,
                );
            }
        }
        chain.struck.push(next);
        chain.at = landed_at;
        chain.leaps_left = chain.leaps_left.saturating_sub(1);
        chain.damage = chain.damage.scale_pct(chain.keep_pct);
        chain.item_potency = diminished_potency(chain.item_potency, chain.keep_potency_pct);
        if chain.leaps_left > 0
            && chain.damage > Fixed::ZERO
            && self.launch_next_moon_glaive(missile, &mut chain)
        {
            self.moon_glaives.chains.push(chain);
        }
    }

    fn launch_next_moon_glaive(&mut self, seeker: Entity, chain: &mut MoonGlaiveChain) -> bool {
        let from = chain
            .struck
            .last()
            .filter(|&&last| self.alive(last))
            .and_then(|&last| self.pos(last))
            .unwrap_or(chain.at);
        let nearest = |struck: &[Entity]| {
            self.entities
                .iter()
                .filter_map(|unit| {
                    if struck.contains(&unit)
                        || !self.hostile(seeker, unit)
                        || !self.is_foe(seeker, unit)
                    {
                        return None;
                    }
                    let position = self.pos(unit)?;
                    position
                        .within(from, chain.radius)
                        .then(|| (position.distance_squared(from), unit))
                })
                .min_by_key(|&(distance, unit)| (distance, self.tie_key(seeker, unit)))
                .map(|(_, unit)| unit)
        };
        let mut next = nearest(&chain.struck);
        if next.is_none() && chain.struck.len() > 1 {
            let last = *chain
                .struck
                .last()
                .expect("a glaive has hit at least one target");
            chain.struck.clear();
            chain.struck.push(last);
            next = nearest(&chain.struck);
        }
        let Some(next) = next else {
            return false;
        };
        let Some(next_pos) = self.pos(next) else {
            return false;
        };
        let missile = self.spawn_bounced_tracking_projectile(
            from,
            chain.team,
            TrackingProjectile {
                owner: chain.attacker,
                target: next,
                last_pos: next_pos,
                speed: chain.speed,
                disjointable: false,
                payload: TrackingPayload::MoonGlaive,
            },
            0,
        );
        self.tell_flight_launch(
            missile,
            chain.attacker,
            Some(next),
            Some(MOON_GLAIVE),
            rules::units(chain.speed),
        );
        chain.missile = missile;
        true
    }

    /// Casts Eclipse: turns day into temporary night for 10s and
    /// calls down `beams` Lucent Beams (no stun) on random nearby enemies, each taking no more
    /// than `hit_count` of one cast's. With Scepter, can target an allied unit or ground spot within 2500u.
    pub fn cast_eclipse(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        if !self.alive(caster) {
            return None;
        }
        let team = self.team.get(caster).copied()?;
        let scepter = self.has_scepter(caster);
        let (host, ground_pos) = match target {
            Target::None => (caster, None),
            Target::Unit(wid) if scepter => {
                let ally = self
                    .of_wire(wid)
                    .filter(|&u| self.alive(u) && self.team.get(u) == Some(&team))?;
                (ally, None)
            }
            Target::Pos(spot) if scepter => (caster, Some(dotaoss_core::clamp_to_map(spot))),
            _ => return None,
        };

        self.start_eclipse(caster, team, host, ground_pos, level);
        WENT_OFF
    }

    fn start_eclipse(
        &mut self,
        caster: Entity,
        team: Team,
        host: Entity,
        ground_pos: Option<Vec2>,
        level: usize,
    ) {
        let beams = self.lv_int(caster, &LUNA_ECLIPSE_V.beams, level).max(1) as u32;
        let interval = self
            .lv_ticks(caster, &LUNA_ECLIPSE_V.beam_interval, level)
            .max(1);
        let radius = self.lv_int(caster, &LUNA_ECLIPSE_V.radius, level);
        let night_ticks = self.lv_ticks(caster, &LUNA_ECLIPSE_V.night_duration, level);
        let eclipse_ticks = (beams - 1) * interval + 1;

        self.put_modifier(
            host,
            Modifier::from_delta(
                ModifierKind::state(EffectId::ECLIPSE, ModFlags::NONE),
                Some(caster),
                Some(Inflictor::Ability(AbilityId::ECLIPSE)),
                Some(eclipse_ticks),
            ),
        );
        // The night, and with a spot the sight of it, outlast the beams.
        let zone_center = ground_pos.or_else(|| self.pos(host)).unwrap_or(Vec2::ZERO);
        self.spawn_ground_zone(GroundZone {
            period: None,
            vision_radius: ground_pos.map_or(0, |_| radius),
            host: ground_pos.is_none().then_some(host),
            ..GroundZone::new(
                caster,
                team,
                AbilityId::ECLIPSE,
                zone_center,
                radius,
                night_ticks.max(eclipse_ticks),
            )
        });
        self.refresh_stats();

        let mut eclipse = Eclipse {
            luna: caster,
            host,
            spot: ground_pos,
            level: level as u8,
            interval,
            wait: interval,
            beams,
            called: 0,
            struck: Vec::new(),
        };
        self.call_eclipse_beam(&mut eclipse);
        push_bounded(&mut self.luna.eclipses, MAX_ECLIPSES, eclipse);
    }

    fn tick_eclipses(&mut self) {
        retain_state!(self.luna.eclipses, |eclipse| self.step_eclipse(eclipse));
    }

    fn step_eclipse(&mut self, eclipse: &mut Eclipse) -> bool {
        let worn = self.modifiers.get(eclipse.host).is_some_and(|mods| {
            mods.active().any(|held| {
                held.effect_id() == EffectId::ECLIPSE && held.source == Some(eclipse.luna)
            })
        });
        if !worn || !self.alive(eclipse.host) {
            return false;
        }
        eclipse.wait -= 1;
        if eclipse.wait == 0 {
            eclipse.wait = eclipse.interval;
            self.call_eclipse_beam(eclipse);
        }
        eclipse.called < eclipse.beams
    }

    /// Calls the next beam down on a random foe that has room for it.
    fn call_eclipse_beam(&mut self, eclipse: &mut Eclipse) {
        let beam = eclipse.called;
        eclipse.called += 1;
        let (luna, level) = (eclipse.luna, usize::from(eclipse.level));
        let radius = self.lv_int(luna, &LUNA_ECLIPSE_V.radius, level);
        let most = self.lv_int(luna, &LUNA_ECLIPSE_V.hit_count, level).max(1) as u32;
        let Some(query) = eclipse
            .spot
            .or_else(|| self.pos(eclipse.host))
            .and_then(|center| self.enemy_area_query(luna, center, Radius::aoe(radius), false))
        else {
            return;
        };
        let mut foes = self.area_targets(query.seen_by(query.side));
        foes.retain(|&foe| {
            !eclipse
                .struck
                .iter()
                .any(|count| count.foe == foe && count.beams >= most)
        });
        if foes.is_empty() {
            return;
        }
        let pick = self
            .rng
            .for_unit(
                Purpose::DamageRoll,
                wire_id(luna),
                (self.clock() as u8).wrapping_add(beam as u8),
            )
            .below(foes.len() as u32) as usize;
        let foe = foes[pick];
        match eclipse.struck.iter_mut().find(|count| count.foe == foe) {
            Some(count) => count.beams += 1,
            None => eclipse.struck.push(BeamCount { foe, beams: 1 }),
        }
        // Eclipse calls down Lucent Beams: with none learned they take nothing off whom they hit
        // (Dota 7.42a, build 7029). A drafted Eclipse, which may come without it, has rank 1's.
        let beam_level = match self.carried_level(luna, AbilityId::LUCENT_BEAM) {
            0 if !self.drafted_kits.enabled => return,
            learned => dotaoss_core::Rank::learned(learned).map_or(0, dotaoss_core::Rank::index),
        };
        self.strike_lucent_beam(luna, foe, beam_level, false);
    }

    /// Per-tick pass for Luna: the Lunar Blessing aura, the glaives of Lunar Orbit and the beams
    /// of Eclipse.
    #[inline(never)]
    pub fn tick_luna(&mut self) {
        self.tick_lunar_blessing();
        self.tick_lunar_orbits();
        self.tick_eclipses();
    }

    fn tick_lunar_blessing(&mut self) {
        let mut lunas: Vec<(Entity, Team, Vec2)> = Vec::new();
        for unit in self.entities.iter() {
            if self.carried_level(unit, AbilityId::LUNAR_BLESSING) > 0
                && self.can_emit_aura(unit)
                && self.passive_active(unit, AbilityId::LUNAR_BLESSING)
                && !self.wears_illusion(unit)
                && let (Some(&side), Some(at)) = (self.team.get(unit), self.pos(unit))
            {
                lunas.push((unit, side, at));
            }
        }
        self.apply_lunar_blessing(lunas);
    }

    fn apply_lunar_blessing(&mut self, lunas: Vec<(Entity, Team, Vec2)>) {
        let global = self.time_of_day().night;
        for (luna, side, from) in lunas {
            let reach = rules::units(self.lv_aoe(luna, &LUNA_LUNAR_BLESSING_V.radius, 0));
            let [ally_bonus, own_bonus] =
                [LunarBlessingForm::Ally, LunarBlessingForm::Own].map(|form| {
                    let values = self.caster_values(luna);
                    let laying = Laying::new(0, &values).with_form(form);
                    Self::effect_stat(EffectId::LUNAR_BLESSING, &laying).delta
                });
            let query = AreaQuery::allies(
                side,
                from,
                if global { Fixed::MAX } else { reach },
                Pierce::Bkb,
            )
            .of_kinds(UnitTargets::HERO);
            for u in self.area_targets(query) {
                if !global && self.pos(u).is_none_or(|at| !at.within(from, reach)) {
                    continue;
                }
                let bonus = if u == luna { own_bonus } else { ally_bonus };
                let fresh = Modifier::from_delta(
                    ModifierKind::stat_mod(EffectId::LUNAR_BLESSING, bonus, ModFlags::NONE),
                    Some(luna),
                    Some(Inflictor::Ability(AbilityId::LUNAR_BLESSING)),
                    Some(rules::AURA_LINGER_TICKS),
                )
                .with_breakable(true);
                self.apply_modifier(
                    dotaoss_sim::game::systems::modifiers::ApplyCtx::fixed(u),
                    fresh,
                );
            }
        }
    }
}

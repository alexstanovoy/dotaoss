use dotaoss_core::heroes::arc_warden::data::{
    ARC_WARDEN_FLUX_V, ARC_WARDEN_MAGNETIC_FIELD, ARC_WARDEN_MAGNETIC_FIELD_V,
    ARC_WARDEN_SPARK_WRAITH_V, ARC_WARDEN_TEMPEST_DOUBLE_V,
};
use dotaoss_core::{GoldRange, Laying, ModFlags, ModifierKind, StatDelta, percent_to_bp, rules};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, RuneKind, Vec2};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::arc_warden::{
    FIELD_LINGER_TICKS, FIELD_TARGETS, SPELL_TARGETS, wraith_vision_zone,
};
use dotaoss_sim::game::systems::cadence::{beats, period_of};
use dotaoss_sim::game::systems::fight::other_side;
use dotaoss_sim::game::{
    AreaQuery, Bounty, CastCx, CastResult, CooldownAdjust, DoubleCooldown, FluxBurn, GroundZone,
    HeroBodyRole, Hit, Infusion, InventoryRole, MAX_DOUBLE_COOLDOWNS, MAX_FLUXES,
    MAX_INFUSED_BODIES, MAX_INFUSION_STACKS, MAX_MAGNETIC_FIELDS, MAX_SPARK_WRAITHS,
    MAX_TEMPEST_DOUBLES, MagneticField, Missed, Modifier, ModifierRuntime, Pierce, Prefer,
    RemovalReason, SparkWraith, TempestDouble, TrackingPayload, TrackingProjectile, WENT_OFF,
    World,
};

#[dotaoss_derive::kit(ArcWardenKit)]
impl World {
    /// Q: Flux. Slows its target, and burns it for as long as no unit of its side stands near it.
    pub fn cast_flux(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let aimed = self.unit_aimed(cast)?;
        if self.is_reflecting_cast()
            && !self.resolve_unit_spell_target(caster, aimed.target, AbilityId::FLUX, true)
        {
            return WENT_OFF;
        }
        let beat_ticks = self.lv_ticks(caster, &ARC_WARDEN_FLUX_V.think_interval, level);
        let id = self.next_flux_instance_id(aimed.target);
        let burn = FluxBurn {
            id,
            caster,
            target: aimed.target,
            // It burns as it lands.
            next_beat: self.tick,
            ends_at: self.tick + self.lv_ticks(caster, &ARC_WARDEN_FLUX_V.duration, level),
            beat_ticks: beat_ticks.max(1) as u16,
            beats: 0,
            alone: self.flux_target_alone(caster, aimed.target),
            damage_per_second: self.lv_int(caster, &ARC_WARDEN_FLUX_V.damage_per_second, level),
            slow_pct: -self
                .laid_stat(EffectId::FLUX_DEBUFF, caster, level)
                .delta
                .move_speed_pct(),
            silences: self.lv_int(caster, &ARC_WARDEN_FLUX_V.applies_silence, level) > 0,
        };
        let fluxes = &mut self.arc_warden.fluxes;
        if fluxes.len() >= MAX_FLUXES {
            fluxes.remove(0);
        }
        fluxes.push(burn);
        self.wear_flux(burn);
        WENT_OFF
    }

    fn next_flux_instance_id(&self, target: Entity) -> u32 {
        let from_fluxes = self
            .arc_warden
            .fluxes
            .iter()
            .map(|b| b.id)
            .max()
            .unwrap_or(0);
        let from_mods = self
            .modifiers
            .get(target)
            .into_iter()
            .flat_map(|m| m.active())
            .filter_map(|h| match self.modifiers.runtime(h) {
                Some(ModifierRuntime::FluxInstance(id)) => Some(id),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        from_fluxes.max(from_mods).wrapping_add(1).max(1)
    }

    /// Whether no other unit of the target's side stands within the search radius of it.
    fn flux_target_alone(&self, caster: Entity, target: Entity) -> bool {
        let (Some(&side), Some(at)) = (self.team.get(caster), self.pos(target)) else {
            return true;
        };
        // `search_radius` is not `affected_by_aoe_increase` in the 6997 VPK.
        let reach = rules::units(self.lv_int(caster, &ARC_WARDEN_FLUX_V.search_radius, 0));
        let mut query = AreaQuery::enemies(side, at, reach, Pierce::Bkb);
        query.kinds = SPELL_TARGETS;
        let mut company = 0;
        self.for_each_in_area(query, |unit| {
            if unit != target && self.team.get(unit) == self.team.get(target) {
                company += 1;
            }
        });
        company == 0
    }

    /// Puts on the target what its burn shows now: the slow, and the silence only while it is alone.
    fn wear_flux(&mut self, burn: FluxBurn) {
        let flags = if burn.alone && burn.silences {
            ModFlags::SILENCED
        } else {
            ModFlags::NONE
        };
        let modifier = Modifier::from_delta(
            ModifierKind::stat_mod(
                EffectId::FLUX_DEBUFF,
                StatDelta {
                    move_speed_bp: percent_to_bp(-burn.slow_pct),
                    ..StatDelta::ZERO
                },
                flags,
            ),
            Some(burn.caster),
            Some(Inflictor::Ability(AbilityId::FLUX)),
            Some(burn.ends_at.saturating_sub(self.tick).max(1)),
        );
        self.put_stat_modifier(
            burn.target,
            modifier.with_extra(dotaoss_sim::game::ModifierExtra {
                runtime: Some(ModifierRuntime::FluxInstance(burn.id)),
                ..Default::default()
            }),
        );
    }

    fn flux_is_worn(&self, burn: &FluxBurn) -> bool {
        self.modifiers.get(burn.target).is_some_and(|worn| {
            worn.active().any(|held| {
                held.kind.effect_id() == EffectId::FLUX_DEBUFF
                    && held.source == Some(burn.caster)
                    && self.modifiers.runtime(held) == Some(ModifierRuntime::FluxInstance(burn.id))
            })
        })
    }

    fn tick_fluxes(&mut self) {
        for at in (0..self.arc_warden.fluxes.len()).rev() {
            let mut burn = self.arc_warden.fluxes[at];
            let last_beat = self.tick >= burn.ends_at;
            if !self.alive(burn.target) || (!last_beat && !self.flux_is_worn(&burn)) {
                self.arc_warden.fluxes.remove(at);
                continue;
            }
            if self.tick < burn.next_beat {
                continue;
            }
            self.beat_flux(&mut burn, !last_beat);
            burn.next_beat = self.tick + u32::from(burn.beat_ticks);
            if !last_beat {
                self.arc_warden.fluxes[at] = burn;
            } else {
                self.arc_warden.fluxes.remove(at);
            }
        }
    }

    /// One beat of a burn: damage while alone, and the silence it lays follows who stands near.
    fn beat_flux(&mut self, burn: &mut FluxBurn, keep_modifier: bool) {
        let alone = self.flux_target_alone(burn.caster, burn.target);
        burn.beats += 1;
        if alone && !self.is_spell_blocked(burn.target, false) {
            let amount = dotaoss_core::Damage::whole(burn.damage_per_second).ratio(
                i64::from(burn.beat_ticks),
                i64::from(dotaoss_core::rules::TICKS_PER_SECOND),
            );
            self.hits.push_back(Hit::spell_damage(
                Some(burn.caster),
                dotaoss_core::Credit::Ability(AbilityId::FLUX),
                burn.target,
                amount,
                DamageKind::Magical,
            ));
        }
        if keep_modifier && alone != burn.alone {
            burn.alone = alone;
            self.wear_flux(*burn);
        }
    }

    /// W: Magnetic Field. Raises a zone that speeds up allies inside and shields them from
    /// attackers outside.
    pub fn cast_magnetic_field(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let (_, center, team) = self.point_aimed(cast)?;
        let data = &ARC_WARDEN_MAGNETIC_FIELD_V;
        let field = MagneticField {
            owner: caster,
            team,
            center,
            radius: self.lv_aoe(caster, &data.radius, level),
            ends_at: self.tick + self.lv_ticks(caster, &data.duration, level),
            attack_speed: self
                .laid_stat(EffectId::MAGNETIC_FIELD_BUFF, caster, level)
                .delta
                .attack_speed,
        };
        let fields = &mut self.arc_warden.fields;
        if fields.len() >= MAX_MAGNETIC_FIELDS {
            fields.remove(0);
        }
        fields.push(field);
        self.start_magnetic_runes(field, level);
        // The talent's cooldown cut lives in the value, which the shared cooldown read ignores.
        let cooldown = self.lv_ticks(caster, &data.ability_cooldown, level);
        Some(CooldownAdjust::Set(
            self.cooldown_after_rate(caster, cooldown),
        ))
    }

    fn tick_fields(&mut self) {
        let tick = self.tick;
        self.arc_warden.fields.retain(|field| tick < field.ends_at);
        for at in 0..self.arc_warden.fields.len() {
            let field = self.arc_warden.fields[at];
            let radius = rules::units(field.radius);
            let mut query =
                AreaQuery::enemies(other_side(field.team), field.center, radius, Pierce::Bkb);
            query.kinds = FIELD_TARGETS;
            for ally in self.area_targets(query) {
                if self.team.get(ally) == Some(&field.team) {
                    self.speed_up_in_field(&field, ally);
                }
            }
        }
    }

    fn start_magnetic_runes(&mut self, field: MagneticField, level: usize) {
        use dotaoss_sim::game::owned_effect_records::MagneticRuneMotion;

        let read = |key| ARC_WARDEN_MAGNETIC_FIELD.value(key).at(level).int();
        let acceleration = read("rune_pull_strength");
        let cap = read("rune_pull_max_speed_as_multiplier_of_pull_strength");
        self.owned_effects
            .records
            .magnetic_runes
            .retain(|motion| motion.field != field);
        self.register_owned_record(MagneticRuneMotion {
            field,
            pull_radius: rules::units(read("rune_pull_radius")),
            activation_radius: rules::units(field.radius + read("rune_activate_radius_buffer")),
            acceleration_per_tick: Fixed::from_ratio(acceleration, rules::TICKS_PER_SECOND as i32),
            max_speed: if cap > 0 {
                rules::units(acceleration * cap)
            } else {
                Fixed::MAX
            },
            falloff: read("rune_pull_falloff_multiplier"),
            speeds: Vec::new(),
        });
    }

    fn tick_magnetic_runes(&mut self) {
        let fields: Vec<_> = self
            .owned_effects
            .records
            .magnetic_runes
            .iter()
            .filter(|motion| {
                self.arc_warden.fields.contains(&motion.field) && self.alive(motion.field.owner)
            })
            .map(|motion| (motion.field, motion.pull_radius))
            .collect();
        self.advance_owned_records(
            |world, motion: &mut dotaoss_sim::game::owned_effect_records::MagneticRuneMotion| {
                if !world.arc_warden.fields.contains(&motion.field) {
                    return false;
                }
                world.move_magnetic_runes(motion, &fields);
                true
            },
        );
    }

    fn move_magnetic_runes(
        &mut self,
        motion: &mut dotaoss_sim::game::owned_effect_records::MagneticRuneMotion,
        fields: &[(MagneticField, Fixed)],
    ) {
        let field = motion.field;
        let eligible = |world: &World, rune, at: dotaoss_proto::Vec2| {
            fields
                .iter()
                .filter(|(candidate, radius)| {
                    (*radius <= Fixed::ZERO || at.within(candidate.center, *radius))
                        && world.shows(candidate.team, rune)
                })
                .min_by_key(|(candidate, _)| at.distance_squared(candidate.center))
                .is_some_and(|(candidate, _)| *candidate == field)
        };
        let runes: Vec<_> = self
            .rune
            .iter()
            .filter_map(|(entity, &rune)| {
                let at = self.pos(entity)?;
                (!self.rune_is_dragged(entity) && eligible(self, entity, at))
                    .then_some((entity, rune, at))
            })
            .collect();
        let old = std::mem::take(&mut motion.speeds);
        for (entity, rune, at) in runes {
            let distance = Fixed {
                raw: dotaoss_core::isqrt64(at.distance_squared(field.center)) as i32,
            };
            let force = if motion.pull_radius > Fixed::ZERO {
                ((motion.pull_radius - distance) / motion.pull_radius
                    * Fixed::from_int(motion.falloff))
                .clamp(Fixed::ZERO, Fixed::ONE)
            } else {
                Fixed::ONE
            };
            let previous = old
                .iter()
                .find(|(unit, _)| *unit == entity)
                .map_or(Fixed::ZERO, |(_, speed)| *speed);
            let speed = (previous + motion.acceleration_per_tick * force).min(motion.max_speed);
            let next = dotaoss_core::move_towards(at, field.center, dotaoss_core::per_tick(speed));
            if next.within(field.center, motion.activation_radius) {
                self.despawn(entity);
                self.activate_rune(field.owner, rune.kind, rune.gold, false);
            } else if let Some(transform) = self.transform.get_mut(entity) {
                transform.step_to(next);
                motion.speeds.push((entity, speed));
            }
        }
    }

    fn speed_up_in_field(&mut self, field: &MagneticField, ally: Entity) {
        let fresh = !self.modifiers.get(ally).is_some_and(|worn| {
            worn.active().any(|held| {
                held.kind.effect_id() == EffectId::MAGNETIC_FIELD_BUFF
                    && held.source == Some(field.owner)
            })
        });
        self.lay_mod(
            ally,
            ModifierKind::stat_mod(
                EffectId::MAGNETIC_FIELD_BUFF,
                StatDelta {
                    attack_speed: field.attack_speed,
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            ),
            field.owner,
            AbilityId::MAGNETIC_FIELD,
            FIELD_LINGER_TICKS,
        );
        self.lay_mod(
            ally,
            ModifierKind::state(EffectId::MAGNETIC_FIELD_EVASION, ModFlags::NONE),
            field.owner,
            AbilityId::MAGNETIC_FIELD,
            FIELD_LINGER_TICKS,
        );
        if fresh {
            self.ensure_stats(ally);
        }
    }

    /// Drops an attack swung from outside a field at a target standing inside one, before the
    /// blows are ordered: a field's evasion is certain, so it consumes no chance roll.
    pub fn screen_attacks_at_magnetic_fields(&mut self) {
        if self.arc_warden.fields.is_empty() {
            return;
        }
        let mut at = 0;
        while at < self.hits.len() {
            let hit = self.hits[at];
            if self.field_shields(&hit) {
                self.hits.remove(at);
                self.missed.push_back(Missed {
                    source: hit.source,
                    target: hit.target,
                });
            } else {
                at += 1;
            }
        }
    }

    fn field_shields(&self, hit: &Hit) -> bool {
        let Some(source) = hit.source.filter(|_| hit.attack && !hit.pierces) else {
            return false;
        };
        let Some(&side) = self.team.get(hit.target) else {
            return false;
        };
        // `affects_buildings "0"`: a building inside a field is attacked as anywhere else.
        if self
            .kind
            .get(hit.target)
            .is_some_and(|&kind| dotaoss_core::kind_def(kind).structure)
        {
            return false;
        }
        self.arc_warden.fields.iter().any(|field| {
            field.team == side
                && self.stands_in_field(field, hit.target)
                && !self.stands_in_field(field, source)
        })
    }

    fn stands_in_field(&self, field: &MagneticField, unit: Entity) -> bool {
        let hull = self.hull.get(unit).map_or(Fixed::ZERO, |hull| hull.bound);
        self.pos(unit)
            .is_some_and(|at| at.within(field.center, rules::units(field.radius) + hull))
    }

    /// E: Spark Wraith. A zone that wakes after its delay and sends one wraith at an enemy.
    pub fn cast_spark_wraith(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let (_, center, team) = self.point_aimed(cast)?;
        let data = &ARC_WARDEN_SPARK_WRAITH_V;
        let lifetime = self.lv_ticks(caster, &data.duration, level);
        let wraith = SparkWraith {
            owner: caster,
            team,
            center,
            radius: self.lv_aoe(caster, &data.radius, level),
            active_at: self.tick + self.lv_ticks(caster, &data.base_activation_delay, level),
            ends_at: self.tick + lifetime,
            damage: self.lv_int(caster, &data.spark_damage_base, level),
            slow_ticks: self.lv_ticks(caster, &data.ministun_duration, level),
            slow_pct: -self
                .laid_stat(EffectId::SPARK_WRAITH_SLOW, caster, level)
                .delta
                .move_speed_pct(),
            speed: self.lv_int(caster, &data.wraith_speed_base, level),
            vision_ticks: self.lv_ticks(caster, &data.wraith_vision_duration, level),
            launched: false,
        };
        if self.arc_warden.wraiths.len() >= MAX_SPARK_WRAITHS {
            let oldest = self.arc_warden.wraiths.remove(0);
            self.remove_wraith_vision(&oldest);
        }
        self.arc_warden.wraiths.push(wraith);
        let vision = self.lv_aoe(caster, &data.wraith_vision_radius, level);
        self.spawn_ground_zone(wraith_vision_zone(&wraith, vision, lifetime));
        WENT_OFF
    }

    fn remove_wraith_vision(&mut self, wraith: &SparkWraith) {
        self.owned_effects.records.ground_zones.retain(|zone| {
            !(zone.owner == wraith.owner
                && zone.ability == AbilityId::SPARK_WRAITH
                && zone.center == wraith.center)
        });
    }

    fn tick_wraiths(&mut self) {
        for at in (0..self.arc_warden.wraiths.len()).rev() {
            let wraith = self.arc_warden.wraiths[at];
            if self.tick >= wraith.ends_at {
                self.remove_wraith_vision(&wraith);
                self.arc_warden.wraiths.remove(at);
            } else if !wraith.launched && self.wraith_is_thinking(&wraith) {
                self.wake_wraith(at);
            }
        }
    }

    fn wraith_is_thinking(&self, wraith: &SparkWraith) -> bool {
        let think = self.lv_ticks(wraith.owner, &ARC_WARDEN_SPARK_WRAITH_V.think_interval, 0);
        self.tick >= wraith.active_at
            && beats(self.tick - wraith.active_at, period_of(think.max(1)))
    }

    /// One look of an active wraith: it takes the nearest visible enemy and leaves at once.
    fn wake_wraith(&mut self, at: usize) {
        let wraith = self.arc_warden.wraiths[at];
        let mut query = AreaQuery::enemies(
            wraith.team,
            wraith.center,
            rules::units(wraith.radius),
            Pierce::NoBkb,
        );
        query.kinds = SPELL_TARGETS;
        let Some(victim) = self.acquire(wraith.owner, query, Prefer::Nearest) else {
            return;
        };
        self.launch_wraith(&wraith, victim);
        let held = &mut self.arc_warden.wraiths[at];
        held.launched = true;
        held.ends_at = self.tick + wraith.vision_ticks;
        let until = held.ends_at;
        for zone in self.owned_effects.records.ground_zones.iter_mut() {
            if zone.owner == wraith.owner
                && zone.ability == AbilityId::SPARK_WRAITH
                && zone.center == wraith.center
            {
                zone.remaining_ticks = until - self.tick;
            }
        }
    }

    fn launch_wraith(&mut self, wraith: &SparkWraith, victim: Entity) {
        let slow = ModifierKind::stat_mod(
            EffectId::SPARK_WRAITH_SLOW,
            StatDelta {
                move_speed_bp: percent_to_bp(-wraith.slow_pct),
                ..StatDelta::ZERO
            },
            ModFlags::NONE,
        );
        let last_pos = self.pos(victim).unwrap_or(wraith.center);
        self.spawn_tracking_projectile(
            wraith.center,
            wraith.team,
            TrackingProjectile {
                owner: wraith.owner,
                target: victim,
                last_pos,
                speed: wraith.speed.max(1),
                // "Spark Wraiths can not be disjointed." (6997 `spark_wraith_Note0`)
                disjointable: false,
                payload: TrackingPayload::SpellHit {
                    ability: AbilityId::SPARK_WRAITH,
                    damage: wraith.damage,
                    damage_kind: DamageKind::Magical,
                    stun_ticks: 0,
                    modifier: Some(slow),
                    modifier_ticks: wraith.slow_ticks,
                    aoe_radius: 0,
                    pierces_bkb: false,
                    blockable: dotaoss_core::ability_def(AbilityId::SPARK_WRAITH)
                        .is_some_and(|def| def.block != dotaoss_core::BlockTiming::Never),
                    reflected: false,
                    source_team: wraith.team,
                    lance_summon: None,
                },
            },
        );
    }

    /// Runic Infusion: a Power Rune taken by Arc Warden or his double feeds both bodies.
    pub fn on_rune_arc_warden(&mut self, taker: Entity, kind: RuneKind) {
        if !dotaoss_core::POWER_RUNES.has(kind)
            || !self.has_ability_or_innate(taker, AbilityId::RUNIC_INFUSION)
        {
            return;
        }
        self.add_infusion_stack(taker);
        let twin = match self.hero_body_role.get(taker) {
            Some(HeroBodyRole::TempestDouble { main, .. }) => Some(*main),
            _ => self.double_of(taker),
        };
        if let Some(twin) = twin {
            self.add_infusion_stack(twin);
        }
    }

    fn add_infusion_stack(&mut self, body: Entity) {
        let held = self
            .arc_warden
            .infusions
            .iter()
            .position(|row| row.body == body);
        let stacks = match held {
            Some(at) => {
                let row = &mut self.arc_warden.infusions[at];
                row.stacks = (row.stacks + 1).min(MAX_INFUSION_STACKS);
                row.stacks
            }
            None if self.arc_warden.infusions.len() < MAX_INFUSED_BODIES => {
                self.arc_warden.infusions.push(Infusion { body, stacks: 1 });
                1
            }
            None => return,
        };
        self.wear_infusion(body, stacks);
    }

    fn wear_infusion(&mut self, body: Entity, stacks: u16) {
        let per_stack = {
            let values = self.caster_values(body);
            let laying = Laying::new(0, &values).with_stacks(1);
            Self::effect_stat(EffectId::RUNIC_INFUSION_STACKS, &laying)
        };
        self.put_modifier(
            body,
            Modifier::from_delta(
                ModifierKind::stacks_mod(
                    EffectId::RUNIC_INFUSION_STACKS,
                    dotaoss_core::Dispel::No,
                    stacks,
                    MAX_INFUSION_STACKS,
                    per_stack.delta,
                ),
                Some(body),
                Some(Inflictor::Ability(AbilityId::RUNIC_INFUSION)),
                None,
            ),
        );
        self.ensure_stats(body);
    }

    /// The body of the main hero's live double.
    fn double_of(&self, main: Entity) -> Option<Entity> {
        self.arc_warden
            .doubles
            .iter()
            .find(|double| double.main == main)
            .map(|double| double.body)
    }

    /// R: Tempest Double. A controllable copy of the caster that lasts a while and weakens as
    /// it ages. Casting again replaces the old copy.
    pub fn cast_tempest_double(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let (_, at, _) = self.point_aimed(cast)?;
        if let Some(old) = self.double_of(caster) {
            self.save_double_cooldowns(caster, old);
            self.despawn(old);
        }
        let body = self.field_double(caster, at)?;
        if !self.dress_double(caster, body, level) {
            self.despawn(body);
            return None;
        }
        self.tell_unit_spawned(
            body,
            Some(caster),
            Some(Inflictor::Ability(AbilityId::TEMPEST_DOUBLE)),
        );
        WENT_OFF
    }

    /// Fields a second body of `main`'s hero at `at`, under its player's command: its level, its
    /// abilities as they stand and a copy of its bag.
    pub fn field_double(&mut self, main: Entity, at: Vec2) -> Option<Entity> {
        let seat = &self.seats[self.seat_of(main)?];
        let (slot, bkb_uses) = (seat.slot, seat.bkb_uses);
        let hero = *self.hero.get(main)?;
        let team = *self.team.get(main)?;
        let body = self.spawn_hero(team, at, slot, hero);
        self.inventory.remove(body);
        let role = HeroBodyRole::TempestDouble {
            main,
            spawned_at: self.tick,
            bkb_uses,
        };
        if !self.set_hero_body_role(body, role)
            || !self.set_inventory_role(body, InventoryRole::DoubleClonedCDs)
        {
            self.despawn(body);
            return None;
        }
        if let (Some(book), Some(&hero_level)) = (self.abilities.get(main), self.level.get(main)) {
            let mut book = book.clone();
            // Dota 7.42a (build 7029): leveling a new body up to its hero's level auto-levels
            // `special_bonus_attributes` on the empty levels (15..=17, 19..=22), a Tempest Double's
            // and a Nothl Projection soul's alike, whatever the hero itself has learned of them.
            book.attribute_bonus = book
                .attribute_bonus
                .max(rules::auto_attribute_bonus_ranks(hero_level.0));
            self.abilities.insert(body, book);
            self.level.insert(body, hero_level);
        }
        Some(body)
    }

    /// Makes `body` the Tempest Double of `main`: fresh abilities, bounty, penalty and shard runes.
    fn dress_double(&mut self, main: Entity, body: Entity, level: usize) -> bool {
        if self.arc_warden.doubles.len() >= MAX_TEMPEST_DOUBLES {
            return false;
        }
        if let Some(book) = self.abilities.get_mut(body) {
            let tick = self.tick;
            let saved = &self.arc_warden.double_cooldowns;
            book.slots.iter_mut().for_each(|slot| {
                slot.cooldown = saved
                    .iter()
                    .find(|cd| cd.main == main && cd.ability == slot.id)
                    .map_or(0, |cd| cd.ready_at.saturating_sub(tick));
            });
        }
        let data = &ARC_WARDEN_TEMPEST_DOUBLE_V;
        let lifetime = self.lv_ticks(main, &data.duration, level);
        self.give_timed_life(
            body,
            lifetime,
            (
                Some(main),
                Some(Inflictor::Ability(AbilityId::TEMPEST_DOUBLE)),
            ),
        );
        self.arc_warden.doubles.push(TempestDouble {
            main,
            body,
            rank: level.min(usize::from(u8::MAX)) as u8,
        });
        let bounty = Bounty {
            gold: GoldRange::exactly(self.lv_int(main, &data.bounty_gold, level)),
            bonus: 0,
            team: 0,
            xp: self.lv_int(main, &data.bounty_xp, level),
        };
        self.bounty.insert(body, bounty);
        self.copy_infusion(main, body);
        self.ensure_stats(body);
        self.copy_current_pools(main, body);
        self.wear_shard_runes(main, body, level);
        self.wear_double_penalty(body);
        true
    }

    pub fn copy_current_pools(&mut self, main: Entity, body: Entity) {
        let Some(stats) = self.stats.get(body).copied() else {
            return;
        };
        let main_hp = self
            .health
            .get(main)
            .map_or(stats.max_hp, |pool| pool.hp)
            .clamp(Fixed::ONE, stats.max_hp.max(Fixed::ONE));
        let main_mp = self
            .mana
            .get(main)
            .map_or(stats.max_mana, |pool| pool.mana)
            .clamp(Fixed::ZERO, stats.max_mana.max(Fixed::ZERO));
        if let Some(pool) = self.health.get_mut(body) {
            pool.hp = main_hp;
        }
        if let Some(pool) = self.mana.get_mut(body) {
            pool.mana = main_mp;
        }
    }

    fn copy_infusion(&mut self, main: Entity, body: Entity) {
        let held = self
            .arc_warden
            .infusions
            .iter()
            .find(|row| row.body == main);
        if let Some(stacks) = held.map(|row| row.stacks)
            && self.arc_warden.infusions.len() < MAX_INFUSED_BODIES
        {
            self.arc_warden.infusions.push(Infusion { body, stacks });
            self.wear_infusion(body, stacks);
        }
    }

    /// Shard: the double wears the Haste, Arcane and Invisibility rune bonuses for a while.
    fn wear_shard_runes(&mut self, main: Entity, body: Entity, level: usize) {
        let data = &ARC_WARDEN_TEMPEST_DOUBLE_V;
        let ticks = self.lv_ticks(main, &data.rune_duration, level);
        if ticks == 0 {
            return;
        }
        for (granted, rune) in [
            (&data.haste_rune, ModifierKind::RuneHaste),
            (&data.arcane_rune, ModifierKind::RuneArcane),
            (&data.invis_rune, ModifierKind::RuneInvisibility),
        ] {
            if self.lv_int(main, granted, level) > 0 {
                self.put_modifier(body, Modifier::new(rune, Some(body), None, Some(ticks)));
            }
        }
    }

    /// Puts the penalty of the double's age on it, which grows over its lifetime.
    fn wear_double_penalty(&mut self, body: Entity) {
        let Some(&double) = self.arc_warden.doubles.iter().find(|row| row.body == body) else {
            return;
        };
        let Some((remaining, total)) = self
            .timed_life(body)
            .and_then(|held| held.ticks_left.zip(held.ticks_total))
        else {
            return;
        };
        let mut delta = {
            let values = self.caster_values(double.main);
            let laying = Laying::new(usize::from(double.rank), &values)
                .with_age(total.saturating_sub(remaining), total);
            Self::effect_stat(EffectId::TEMPEST_DOUBLE_PENALTY, &laying).delta
        };
        // The slow rides on the modifier's extra state, as the stat sums read it there.
        let move_speed_bp = std::mem::take(&mut delta.move_speed_bp);
        let penalty = Modifier::from_delta(
            ModifierKind::stat_mod(EffectId::TEMPEST_DOUBLE_PENALTY, delta, ModFlags::NONE),
            None,
            Some(Inflictor::Ability(AbilityId::TEMPEST_DOUBLE)),
            None,
        );
        self.put_modifier(
            body,
            penalty.with_extra(dotaoss_sim::game::ModifierExtra {
                move_speed_bp,
                ..Default::default()
            }),
        );
        self.ensure_stats(body);
    }

    fn tick_doubles(&mut self) {
        let tick = self.tick;
        self.arc_warden
            .double_cooldowns
            .retain(|cd| cd.ready_at > tick);
        for at in (0..self.arc_warden.doubles.len()).rev() {
            self.wear_double_penalty(self.arc_warden.doubles[at].body);
        }
    }

    fn save_double_cooldowns(&mut self, main: Entity, double: Entity) {
        self.arc_warden
            .double_cooldowns
            .retain(|cd| cd.main != main);
        let Some(book) = self.abilities.get(double) else {
            return;
        };
        let tick = self.tick;
        for slot in &book.slots {
            if slot.cooldown > 0 && self.arc_warden.double_cooldowns.len() < MAX_DOUBLE_COOLDOWNS {
                self.arc_warden.double_cooldowns.push(DoubleCooldown {
                    main,
                    ability: slot.id,
                    ready_at: tick.saturating_add(slot.cooldown),
                });
            }
        }
    }

    #[inline(never)]
    pub fn tick_arc_warden(&mut self) {
        self.tick_fluxes();
        self.tick_fields();
        self.tick_magnetic_runes();
        self.tick_wraiths();
        self.tick_doubles();
    }

    /// Hands what a departing Tempest Double cast to its main hero: the Fluxes, Magnetic Fields
    /// and Spark Wraiths it owns, and the marks they keep on the units they hold.
    pub fn hand_double_spells_to(&mut self, double: Entity, main: Entity) {
        self.save_double_cooldowns(main, double);
        let state = &mut self.arc_warden;
        for burn in state.fluxes.iter_mut().filter(|burn| burn.caster == double) {
            burn.caster = main;
        }
        for field in state
            .fields
            .iter_mut()
            .filter(|field| field.owner == double)
        {
            field.owner = main;
        }
        for wraith in state
            .wraiths
            .iter_mut()
            .filter(|wraith| wraith.owner == double)
        {
            wraith.owner = main;
        }
        let rune_motions = self
            .owned_effects
            .records
            .magnetic_runes
            .extract(|motion| motion.field.owner == double);
        for mut motion in rune_motions {
            motion.field.owner = main;
            self.register_owned_record(motion);
        }
        self.hand_double_wraith_effects_to(double, main);
        self.hand_double_spell_modifiers_to(double, main);
    }

    fn hand_double_wraith_effects_to(&mut self, double: Entity, main: Entity) {
        // Re-register the zones so their teardown owner follows the wraiths.
        let zones = self
            .owned_effects
            .records
            .ground_zones
            .extract(|zone| zone.owner == double && zone.ability == AbilityId::SPARK_WRAITH);
        for zone in zones {
            self.spawn_ground_zone(GroundZone {
                owner: main,
                ..zone
            });
        }
        let missiles: Vec<_> = self
            .tracking
            .iter()
            .filter_map(|(unit, projectile)| {
                (projectile.owner == double
                    && matches!(
                        projectile.payload,
                        TrackingPayload::SpellHit {
                            ability: AbilityId::SPARK_WRAITH,
                            ..
                        }
                    ))
                .then_some(unit)
            })
            .collect();
        for missile in missiles {
            if let Some(projectile) = self.tracking.get_mut(missile) {
                projectile.owner = main;
            }
        }
    }

    fn hand_double_spell_modifiers_to(&mut self, double: Entity, main: Entity) {
        let handed = |held: &Modifier| {
            held.source == Some(double)
                && matches!(
                    held.kind.effect_id(),
                    EffectId::FLUX_DEBUFF
                        | EffectId::MAGNETIC_FIELD_BUFF
                        | EffectId::MAGNETIC_FIELD_EVASION
                )
        };
        let marked: Vec<_> = self
            .modifiers
            .iter()
            .filter(|(_, worn)| worn.active().any(handed))
            .map(|(unit, _)| unit)
            .collect();
        for unit in marked {
            self.merge_double_field_buff(unit, double, main);
            self.modifiers.edit_matching(unit, handed, |held, _| {
                held.source = Some(main);
            });
        }
    }

    fn merge_double_field_buff(&mut self, unit: Entity, double: Entity, main: Entity) {
        let is_field = |held: &Modifier| {
            matches!(
                held.kind.effect_id(),
                EffectId::MAGNETIC_FIELD_BUFF | EffectId::MAGNETIC_FIELD_EVASION
            )
        };
        let field_ticks = |source| {
            self.modifiers.get(unit)?.active().find_map(|held| {
                (is_field(held) && held.source == Some(source))
                    .then_some(held.ticks_left.get())
                    .flatten()
            })
        };
        if let (Some(main_ticks), Some(double_ticks)) = (field_ticks(main), field_ticks(double)) {
            let redundant = if double_ticks <= main_ticks {
                double
            } else {
                main
            };
            self.remove_stat_modifiers_where(unit, RemovalReason::Replaced, |held| {
                is_field(held) && held.source == Some(redundant)
            });
        }
    }

    /// Clears everything Arc Warden state holds for a body that leaves the world or is reset.
    pub fn teardown_arc_warden(&mut self, unit: Entity) {
        let burns: Vec<FluxBurn> = self
            .arc_warden
            .fluxes
            .iter()
            .filter(|burn| burn.caster == unit)
            .copied()
            .collect();
        for burn in burns {
            self.remove_modifiers_where(
                burn.target,
                dotaoss_sim::game::RemovalReason::Teardown,
                |held| held.kind.effect_id() == EffectId::FLUX_DEBUFF && held.source == Some(unit),
            );
        }
        let state = &mut self.arc_warden;
        state
            .fluxes
            .retain(|burn| burn.caster != unit && burn.target != unit);
        state.fields.retain(|field| field.owner != unit);
        state.wraiths.retain(|wraith| wraith.owner != unit);
        state
            .doubles
            .retain(|double| double.main != unit && double.body != unit);
        state.infusions.retain(|row| row.body != unit);
        state.double_cooldowns.retain(|cd| cd.main != unit);
    }
}

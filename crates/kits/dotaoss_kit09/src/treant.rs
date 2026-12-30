use dotaoss_core::heroes::treant::NATURES_GRASP_INTERVAL;
use dotaoss_core::heroes::treant::data::{
    TREANT_EYES_IN_THE_FOREST_V, TREANT_LEECH_SEED_V, TREANT_LIVING_ARMOR_V,
    TREANT_NATURES_GRASP_V, TREANT_NATURES_GUISE_V, TREANT_OVERGROWTH_V,
};
use dotaoss_core::{
    ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, facing_towards, kind_def, move_towards,
    per_tick, percent_to_bp, rules as r,
};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, FlightEnd, Inflictor, Period, Target,
    Team, UnitKind, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::cadence::{beats, period_of, period_of_ms};
use dotaoss_sim::game::systems::hitting::DamageBasis;
use dotaoss_sim::game::systems::treant::{
    EnchantedTree, FOREST_EYE, GuiseGrace, LeechHeal, LeechPulse, LivingArmorBlock,
    MAX_ENCHANTED_TREES, MAX_LEECH_PULSES, MAX_LIVING_ARMORS, MAX_VINE_CASTS, MAX_VINE_NEXT_HITS,
    MAX_VINE_PER_CAST, VineCast,
};
use dotaoss_sim::game::{
    AreaQuery, CastCx, CastResult, Category, CooldownAdjust, Landed, Pierce, RemovalReason, Tree,
    WENT_OFF, World, push_bounded, retain_state,
};

#[dotaoss_derive::kit(TreantKit)]
impl World {
    pub fn has_standing_tree_within(&self, at: Vec2, radius: Fixed) -> bool {
        let reach = i64::from(radius.raw);
        let rooted = self
            .trees
            .rooted_near(at, reach)
            .any(|i| self.trees.spots()[i].within(at, radius));
        rooted || self.trees.planted().iter().any(|t| t.at.within(at, radius))
    }

    fn nearest_standing_tree(
        &self,
        from: Vec2,
        max_range: Fixed,
        aim: Vec2,
    ) -> Option<(Tree, Vec2)> {
        let reach = i64::from(max_range.raw);
        let mut best: Option<(i64, Tree, Vec2)> = None;
        for i in self.trees.rooted_near(from, reach) {
            let at = self.trees.spots()[i];
            if !at.within(from, max_range) {
                continue;
            }
            let d2 = at.distance_squared(aim);
            if best.is_none_or(|(bd, _, _)| d2 < bd) {
                best = Some((d2, Tree::Rooted(i), at));
            }
        }
        for planted in self.trees.planted() {
            if !planted.at.within(from, max_range) {
                continue;
            }
            let d2 = planted.at.distance_squared(aim);
            if best.is_none_or(|(bd, _, _)| d2 < bd) {
                best = Some((d2, Tree::Planted(planted.id), planted.at));
            }
        }
        best.map(|(_, tree, at)| (tree, at))
    }

    pub fn cast_natures_grasp(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let (from, to, team) = self.point_aimed(cast)?;
        if self.treant.vine_casts.len() >= MAX_VINE_CASTS {
            return None;
        }
        let data = &TREANT_NATURES_GRASP_V;
        let spacing = self.lv_int(caster, &data.vine_spawn_interval, lvl).max(1);
        let distance =
            (dotaoss_core::isqrt64(from.distance_squared(to)) >> Fixed::FRAC_BITS) as i32;
        let count = ((distance + spacing - 1) / spacing + 1) as usize;
        let centers = (0..count.min(MAX_VINE_PER_CAST))
            .map(|index| move_towards(from, to, r::units(spacing * index as i32)))
            .collect();
        let aimed = VineCast {
            owner: caster,
            team,
            centers,
            radius: self.ability_reach(
                caster,
                Ab::NATURES_GRASP,
                self.lv_int(caster, &data.latch_range, lvl),
            ),
            vision: self.lv_aoe(caster, &data.latch_vision, lvl),
            damage: Fixed::from_ratio(
                self.lv_int(caster, &data.damage_per_second, lvl) * NATURES_GRASP_INTERVAL.0 as i32,
                1_000,
            ),
            slow_pct: -self
                .laid_stat(Ef::NATURES_GRASP, caster, lvl)
                .delta
                .move_speed_pct(),
            started: self.tick,
            creation: self.lv_ticks(caster, &data.creation_interval, lvl),
            latch: self.lv_ticks(caster, &data.initial_latch_delay, lvl),
            duration: self.lv_ticks(caster, &data.vines_duration, lvl),
        };
        self.treant.vine_casts.push(aimed);
        WENT_OFF
    }

    /// Sends one pulse's heals from the seeded unit to the allies around it.
    fn launch_leech_heals(&mut self, pulse: &LeechPulse) {
        let caster = pulse.owner;
        let Some(&team) = self.team.get(caster) else {
            return;
        };
        if pulse.heal_per_pulse <= Fixed::ZERO {
            return;
        }
        let speed = r::units(self.lv_int(caster, &TREANT_LEECH_SEED_V.projectile_speed, 0));
        let mut allies = self.leech_allies_near(caster, pulse.pos, pulse.radius);
        allies.sort_by_key(|&a| {
            let missing = self
                .stats
                .get(a)
                .zip(self.health.get(a))
                .map_or(0, |(s, h)| (s.max_hp - h.hp).raw);
            let is_hero = self.kind.get(a) == Some(&UnitKind::Hero);
            (!is_hero, -missing)
        });
        for ally in allies.into_iter().take(usize::from(pulse.max_units)) {
            if self.treant.leech_heals.len() >= MAX_LEECH_PULSES {
                return;
            }
            let aim = self.pos(ally).unwrap_or(pulse.pos);
            let facing = facing_towards(pulse.pos, aim);
            let body =
                self.launch_linear_flight(caster, Ab::LEECH_SEED, pulse.pos, facing, team, speed);
            self.treant.leech_heals.push(LeechHeal {
                owner: caster,
                body,
                ally,
                at: pulse.pos,
                speed_per_tick: per_tick(speed),
                amount: pulse.heal_per_pulse,
            });
        }
    }

    fn tick_leech_heals(&mut self) {
        retain_state!(self.treant.leech_heals, |heal| {
            let Some(aim) = self.pos(heal.ally).filter(|_| self.alive(heal.ally)) else {
                self.finish_linear_flight(heal.body, heal.at, None, FlightEnd::Expired);
                return false;
            };
            heal.at = move_towards(heal.at, aim, heal.speed_per_tick);
            if !heal.at.within(aim, self.area_bound(heal.ally)) {
                self.move_linear_flight(heal.body, heal.at);
                return true;
            }
            self.finish_linear_flight(heal.body, heal.at, Some(heal.ally), FlightEnd::Impact);
            self.heal_from_ability(heal.owner, heal.ally, Ab::LEECH_SEED, heal.amount);
            false
        });
    }

    fn leech_allies_near(&self, caster: Entity, center: Vec2, radius: i32) -> Vec<Entity> {
        let mut allies = Vec::new();
        let reach = self.ability_reach(caster, Ab::LEECH_SEED, radius);
        self.bodies.near(center, reach, |body| {
            let unit = body.entity;
            if self.alive(unit)
                && self.team.get(unit) == self.team.get(caster)
                && self.kind.get(unit).is_some_and(|&kind| {
                    kind_def(kind).struck_by_area_spells
                        && kind_def(kind).selectable
                        && kind != UnitKind::Courier
                })
                && self
                    .stats
                    .get(unit)
                    .is_some_and(|s| !s.out_of_world && !s.invulnerable)
                && self
                    .pos(unit)
                    .is_some_and(|at| at.within(center, reach + body.bound))
            {
                allies.push(unit);
            }
        });
        allies.sort_unstable();
        allies
    }

    fn apply_leech_seed(&mut self, caster: Entity, victim: Entity, lvl: usize, attack: Fixed) {
        let Some(center) = self.pos(victim) else {
            return;
        };
        let data = &TREANT_LEECH_SEED_V;
        let duration = self.lv_ticks(caster, &data.duration, lvl).max(1);
        let damage = self.lv_int(caster, &data.leech_damage, lvl);
        self.magic_hit(caster, Ab::LEECH_SEED, victim, damage);
        let control = Mk::Marker {
            effect: Ef::LEECH_SEED,
        };
        self.lay_stat_mod(victim, control, caster, Ab::LEECH_SEED, duration);
        let flat = self.lv_int(caster, &data.flat_heal, lvl);
        let pct = self.lv_int(caster, &data.leech_heal, lvl);
        let pulses = self
            .lv_int(caster, &data.healing_pulse_count, lvl)
            .clamp(1, 10) as u8;
        let interval = (duration / u32::from(pulses.saturating_sub(1).max(1))).max(1) as u16;
        let pulse = LeechPulse {
            owner: caster,
            target: victim,
            pos: center,
            radius: self.lv_int(caster, &data.radius, lvl),
            heal_per_pulse: Fixed::from_int(flat) + attack.scale_pct(pct),
            leech_pct: pct,
            max_units: self.lv_int(caster, &data.max_heal_units, lvl).clamp(1, 20) as u8,
            pulses_left: pulses,
            period: period_of(interval),
            // The first waits for the seed's own damage, which it leeches as well.
            next_pulse_in: 1,
        };
        push_bounded(&mut self.treant.leech_pulses, MAX_LEECH_PULSES, pulse);
    }

    pub fn cast_leech_seed(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let aimed = self.unit_aimed(cast)?;
        if self.disarmed(caster)
            || !self.leech_seed_target(aimed.target)
            || !self.open_to_attack_from(caster, aimed.target)
        {
            return None;
        }
        self.launch_orb_attack(
            caster,
            aimed.target,
            dotaoss_sim::game::HitEffect::LeechSeed { level: lvl as u8 },
        );
        WENT_OFF
    }

    fn leech_seed_target(&self, on: Entity) -> bool {
        self.kind.get(on).is_some_and(|&kind| {
            kind_def(kind).struck_by_area_spells
                && kind_def(kind).selectable
                && !kind_def(kind).structure
                && !matches!(kind, UnitKind::Ward | UnitKind::Courier)
        })
    }

    fn is_living_armor_target(&self, side: Team, u: Entity) -> bool {
        self.alive(u)
            && self.team.get(u) == Some(&side)
            && self.kind.get(u).is_some_and(|&k| {
                k == UnitKind::Hero
                    || kind_def(k).structure
                    || (kind_def(k).struck_by_area_spells && k != UnitKind::Courier)
            })
            && self
                .stats
                .get(u)
                .is_some_and(|s| !s.out_of_world && !s.invulnerable)
    }

    fn resolve_living_armor_targets(
        &self,
        caster: Entity,
        side: Team,
        target: Target,
        aoe_r: i32,
    ) -> Vec<Entity> {
        let mut out = Vec::new();
        let center = match target {
            Target::Unit(id) => {
                let Some(u) = self
                    .of_wire(id)
                    .filter(|&u| self.is_living_armor_target(side, u))
                else {
                    return out;
                };
                if aoe_r == 0 {
                    out.push(u);
                    return out;
                }
                self.pos(u).unwrap_or(Vec2::ZERO)
            }
            Target::Pos(raw) => {
                let pt = clamp_to_map(raw);
                if aoe_r == 0 {
                    let best = self
                        .entities
                        .iter()
                        .filter(|&u| {
                            self.is_living_armor_target(side, u)
                                && self
                                    .kind
                                    .get(u)
                                    .is_some_and(|&k| k == UnitKind::Hero || kind_def(k).structure)
                        })
                        .min_by_key(|&u| self.pos(u).map_or(i64::MAX, |p| p.distance_squared(pt)));
                    if let Some(u) = best {
                        out.push(u);
                    }
                    return out;
                }
                pt
            }
            _ => return out,
        };
        let reach = self.ability_reach(caster, Ab::LIVING_ARMOR, aoe_r);
        for u in self.entities.iter() {
            if !self.is_living_armor_target(side, u) {
                continue;
            }
            let hull = self.hull.get(u).map_or(Fixed::ZERO, |h| h.bound);
            if self.pos(u).is_some_and(|p| p.within(center, reach + hull)) {
                out.push(u);
            }
        }
        out
    }

    fn put_living_armor_block(
        &mut self,
        source: Entity,
        unit: Entity,
        block_base: i32,
        loss: i32,
        threshold: i32,
    ) {
        if let Some(entry) = self
            .treant
            .living_armor_blocks
            .iter_mut()
            .find(|b| b.unit == unit)
        {
            entry.source = source;
            entry.block_left = block_base;
            entry.block_loss = loss;
            entry.threshold = threshold;
        } else {
            if self.treant.living_armor_blocks.len() >= MAX_LIVING_ARMORS {
                let oldest = self.treant.living_armor_blocks.remove(0);
                self.remove_living_armor(oldest);
            }
            self.treant.living_armor_blocks.push(LivingArmorBlock {
                source,
                unit,
                block_left: block_base,
                block_loss: loss,
                threshold,
            });
        }
    }

    /// E — Living Armor: global friendly-only buff (heroes, creeps, and buildings) granting
    /// HP regen and decaying damage block. L25L talent applies in 450 AoE.
    pub fn cast_living_armor(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl, target) = (cast.caster, cast.level, cast.target);
        if !self.alive(caster) {
            return None;
        }
        let side = self.team.get(caster).copied()?;
        let d = &TREANT_LIVING_ARMOR_V;
        let aoe_r = self.lv_int(caster, &d.aoe_radius, lvl);
        let recipients = self.resolve_living_armor_targets(caster, side, target, aoe_r);
        if recipients.is_empty() {
            return None;
        }
        let dur = self.lv_ticks(caster, &d.duration, lvl);
        let block_base = self.lv_int(caster, &d.damage_block_base, lvl);
        let block_loss = self.lv_int(caster, &d.damage_block_loss, lvl).max(0);
        let threshold = self.lv_int(caster, &d.damage_block_threshold, lvl).max(0);
        let delta = self.laid_stat(Ef::LIVING_ARMOR, caster, lvl).delta;
        let buff = dotaoss_core::DeltaModifier {
            kind: Mk::Counter {
                effect: Ef::LIVING_ARMOR,
                count: block_base.max(0) as u32,
            },
            delta,
        };
        for u in recipients {
            self.lay_stat_mod(u, buff, caster, Ab::LIVING_ARMOR, dur);
            self.put_living_armor_block(caster, u, block_base, block_loss, threshold);
        }
        WENT_OFF
    }

    fn remove_living_armor(&mut self, block: LivingArmorBlock) {
        self.remove_stat_modifiers_where(block.unit, RemovalReason::Teardown, |held| {
            held.kind.effect_id() == Ef::LIVING_ARMOR && held.source == Some(block.source)
        });
    }

    pub fn remove_exhausted_living_armor(&mut self) {
        let mut blocks = std::mem::take(&mut self.treant.living_armor_blocks);
        blocks.retain(|&block| {
            if block.block_left <= 0 {
                self.remove_living_armor(block);
                false
            } else {
                true
            }
        });
        self.treant.living_armor_blocks = blocks;
    }

    pub fn cast_eyes_in_the_forest(&mut self, cast: CastCx) -> CastResult {
        let (caster, target) = (cast.caster, cast.target);
        if !self.has_shard(caster) || !self.alive(caster) {
            return None;
        }
        let (from, team) = (self.pos(caster)?, self.team.get(caster).copied()?);
        let aim = match target {
            Target::Pos(at) => clamp_to_map(at),
            Target::Unit(id) => self.pos(self.of_wire(id)?)?,
            _ => return None,
        };
        let data = &TREANT_EYES_IN_THE_FOREST_V;
        let range = self.ability_cast_range(caster, Ab::EYES_IN_THE_FOREST, 1, false);
        let reach = r::units(self.reach_of(caster, range) + r::CAST_RANGE_MOTION_BUFFER);
        let (tree, at) = self.nearest_standing_tree(from, reach, aim)?;
        let adjust = self.consume_ability_charge(caster, Ab::EYES_IN_THE_FOREST)?;
        self.remove_eyes_where(|_, eye| eye.owner == caster && eye.tree == tree);
        let duration = self.lv_ticks(caster, &data.duration, 0);
        let hits = self.lv_int(caster, &data.hits_to_kill, 0) as u16;
        let unit = self.spawn_timed_summon(
            caster,
            Ab::EYES_IN_THE_FOREST,
            &FOREST_EYE,
            at,
            duration,
            Some(hits),
            MAX_ENCHANTED_TREES,
        );
        self.remove_eye_hosts();
        let vision_radius = self.lv_aoe(caster, &data.vision_aoe, 0);
        self.treant.eyes.push(EnchantedTree {
            owner: caster,
            team,
            tree,
            at,
            vision_radius,
            unit,
        });
        Some(adjust)
    }

    pub fn remove_eye_hosts(&mut self) -> bool {
        self.remove_eyes_where(|world, eye| {
            world.trees.spot(eye.tree).is_none() || !world.alive(eye.unit)
        })
    }

    pub fn cast_overgrowth(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let from = self.pos(caster).filter(|_| self.alive(caster))?;
        let data = &TREANT_OVERGROWTH_V;
        let duration = self.lv_ticks(caster, &data.duration, lvl).max(1);
        let radius = self.lv_int(caster, &data.radius, lvl);
        let debuff = Mk::periodic(
            Ef::OVERGROWTH,
            Period::SECOND,
            self.lv_int(caster, &data.damage, lvl),
            Dk::Magical,
            false,
            true,
            self.tick,
            dotaoss_core::PeriodicStats::ZERO,
            ModFlags::REVEALED,
        );
        for victim in
            self.enemy_area_targets(caster, from, dotaoss_sim::game::Radius::aoe(radius), true)
        {
            self.lay_stat_mod(victim, debuff, caster, Ab::OVERGROWTH, duration);
        }
        let bloom_duration = self.lv_ticks(caster, &data.bloom_duration, lvl);
        if bloom_duration > 0 {
            let bloom = Mk::Marker {
                effect: Ef::SUPER_BLOOM,
            };
            self.lay_stat_mod(caster, bloom, caster, Ab::OVERGROWTH, bloom_duration);
        }
        WENT_OFF
    }

    pub fn on_attack_landed_treant(&mut self, by: Entity, on: Entity, blow: &Landed) {
        if self.wears_illusion(by) || !self.alive(on) || !self.leech_seed_target(on) {
            return;
        }
        if let dotaoss_sim::game::HitEffect::LeechSeed { level } = blow.effect {
            self.apply_leech_seed(by, on, usize::from(level), blow.health_lost);
        }
        self.try_super_bloom_splash(by, on, blow);
    }

    pub fn maybe_consume_leech_seed(
        &mut self,
        by: Entity,
        on: Entity,
    ) -> dotaoss_sim::game::HitEffect {
        use dotaoss_sim::game::HitEffect;
        if self.wears_illusion(by)
            || self.silenced(by)
            || !self.passive_active(by, Ab::LEECH_SEED)
            || !self.foes(by, on)
            || !self.leech_seed_target(on)
        {
            return HitEffect::None;
        }
        let Some((index, slot)) = self.abilities.get(by).and_then(|book| {
            book.slots
                .iter()
                .enumerate()
                .find(|(_, slot)| {
                    slot.id == Ab::LEECH_SEED
                        && slot.level > 0
                        && slot.auto_cast
                        && slot.cooldown == 0
                })
                .map(|(index, slot)| (index, *slot))
        }) else {
            return HitEffect::None;
        };
        if !self.pay_attack_modifier_cost(by, Ab::LEECH_SEED, slot.level) {
            return HitEffect::None;
        }
        let cooldown = if self.wtf {
            0
        } else {
            self.ability_cooldown(by, Ab::LEECH_SEED, slot.level)
        };
        self.abilities.get_mut(by).expect("Leech Seed book").slots[index].cooldown = cooldown;
        HitEffect::LeechSeed {
            level: slot.level - 1,
        }
    }

    fn try_super_bloom_splash(&mut self, by: Entity, on: Entity, blow: &Landed) {
        let in_bloom = self
            .modifiers
            .get(by)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::SUPER_BLOOM));
        if !in_bloom {
            return;
        }
        let og_lvl = usize::from(self.carried_level(by, Ab::OVERGROWTH).clamp(1, 3) - 1);
        let d = &TREANT_OVERGROWTH_V;
        let splash_pct = self.lv_int(by, &d.splash_pct, og_lvl);
        let splash_r = self.lv_int(by, &d.splash_radius, og_lvl);
        let splash_dmg = blow.dealt_damage.percent(splash_pct).health();
        if splash_r <= 0 || splash_dmg <= Fixed::ZERO {
            return;
        }
        for v in
            self.enemy_area_targets(by, blow.at, dotaoss_sim::game::Radius::aoe(splash_r), true)
        {
            if v != on {
                self.push_splash_fixed(
                    Some(by),
                    v,
                    splash_dmg,
                    Some(Inflictor::Ability(Ab::OVERGROWTH)),
                    Category::Plain,
                );
            }
        }
    }

    #[inline(never)]
    pub fn on_damage_treant(&mut self, felt: &[Landed]) {
        for blow in felt {
            let unit = blow.target;
            if blow.inflictor == Some(Inflictor::Ability(Ab::LEECH_SEED)) {
                self.leech_seed_damage(blow);
            }
            if blow.removal
                || blow.amount <= 0
                || !self.alive(unit)
                || self.carried_level(unit, Ab::NATURES_GUISE) == 0
                || self
                    .treant
                    .guise_grace
                    .iter()
                    .any(|state| state.unit == unit && state.walking)
                || !blow.source.is_some_and(|source| {
                    self.owner.contains(source) && self.team.get(source) != self.team.get(unit)
                })
            {
                continue;
            }
            let cd = self.lv_ticks(unit, &TREANT_NATURES_GUISE_V.cooldown_time, 0);
            let lockout = Mk::Marker {
                effect: Ef::NATURES_GUISE_CD,
            };
            self.lay_mod(unit, lockout, unit, Ab::NATURES_GUISE, cd);
        }
    }

    /// Adds what the seed's own damage came to to the heals of the seed that dealt it.
    fn leech_seed_damage(&mut self, blow: &Landed) {
        let mut newest = self.treant.leech_pulses.iter_mut().rev();
        if let Some(pulse) =
            newest.find(|pulse| Some(pulse.owner) == blow.source && pulse.target == blow.target)
        {
            let dealt = blow.amount(DamageBasis::AfterMitigation);
            pulse.heal_per_pulse += dealt.percent(pulse.leech_pct).health();
        }
    }

    fn tick_vine_casts(&mut self) {
        let tick = self.tick;
        self.treant
            .vine_next_hits
            .retain(|&(_, _, next)| next > tick);
        retain_state!(self.treant.vine_casts, |cast| {
            let age = self.tick.saturating_sub(cast.started);
            if age >= (cast.centers.len() - 1) as u32 * cast.creation + cast.duration {
                return false;
            }
            if age >= cast.latch {
                self.pulse_vine_cast(cast, age);
            }
            true
        });
    }

    fn pulse_vine_cast(&mut self, cast: &mut VineCast, age: u32) {
        let interval = period_of_ms(NATURES_GRASP_INTERVAL);
        let mut victims = Vec::new();
        for (index, &center) in cast.centers.iter().enumerate() {
            let latch_at = cast.latch + index as u32 * cast.creation;
            if cast.alive_at(age, index) && age >= latch_at && beats(age - latch_at, interval) {
                victims.extend(self.walking_area_targets(AreaQuery::enemies(
                    cast.team,
                    center,
                    cast.radius,
                    Pierce::Bkb,
                )));
            }
        }
        if victims.is_empty() {
            return;
        }
        victims.sort_unstable();
        victims.dedup();
        let owner = cast.owner;
        let tick = self.tick;
        victims.retain(|victim| {
            !self
                .treant
                .vine_next_hits
                .iter()
                .any(|&(o, unit, _)| o == owner && unit == *victim)
        });
        if victims.is_empty() {
            return;
        }
        // Vines from the same owner beat no more often than one, even across overlapping casts.
        let next = tick + u32::from(interval.ticks_ceil()) - 1;
        for &victim in &victims {
            push_bounded(
                &mut self.treant.vine_next_hits,
                MAX_VINE_NEXT_HITS,
                (owner, victim, next),
            );
        }
        let slow = Mk::stat_mod(
            Ef::NATURES_GRASP,
            StatDelta {
                move_speed_bp: percent_to_bp(-cast.slow_pct),
                ..StatDelta::ZERO
            },
            ModFlags::NONE,
        );
        for victim in victims {
            self.lay_mod(
                victim,
                slow,
                cast.owner,
                Ab::NATURES_GRASP,
                u32::from(interval.ticks_ceil()) + 1,
            );
            self.hits.push_back(dotaoss_sim::game::Hit::spell_damage(
                Some(cast.owner),
                dotaoss_core::Credit::Ability(Ab::NATURES_GRASP),
                victim,
                cast.damage,
                Dk::Magical,
            ));
            self.ensure_stats(victim);
        }
    }

    fn tick_eyes(&mut self) {
        self.remove_eye_hosts();
    }

    fn tick_leech_pulses(&mut self) {
        retain_state!(self.treant.leech_pulses, |p| {
            if self.alive(p.target)
                && let Some(tpos) = self.pos(p.target)
            {
                p.pos = tpos;
            }
            p.next_pulse_in = p.next_pulse_in.saturating_sub(1);
            if p.next_pulse_in == 0 {
                self.launch_leech_heals(p);
                p.pulses_left = p.pulses_left.saturating_sub(1);
                p.next_pulse_in = p.period.nearest_ticks();
            }
            p.pulses_left > 0
        });
    }

    fn near_guise_tree(&self, unit: Entity) -> bool {
        let reach = self.ability_reach(
            unit,
            Ab::NATURES_GUISE,
            self.lv_int(unit, &TREANT_NATURES_GUISE_V.radius, 0),
        );
        self.pos(unit)
            .is_some_and(|at| self.has_standing_tree_within(at, reach))
    }

    fn update_natures_guise_for(&mut self, unit: Entity) {
        let near = self.near_guise_tree(unit);
        let index = self
            .treant
            .guise_grace
            .iter()
            .position(|state| state.unit == unit);
        let mut state = index.map_or(
            GuiseGrace {
                unit,
                ticks_left: 0,
                invisible: false,
                walking: false,
            },
            |index| self.treant.guise_grace[index],
        );
        let locked = self.has_effect(unit, Ef::NATURES_GUISE_CD);
        if near {
            state.walking |= !locked;
            state.ticks_left = self.lv_ticks(unit, &TREANT_NATURES_GUISE_V.grace_time, 0) as u16;
        } else {
            state.ticks_left = state.ticks_left.saturating_sub(1);
        }
        if state.ticks_left == 0 {
            if state.invisible {
                self.start_guise_cooldown(unit);
            }
            state.walking = false;
            state.invisible = false;
        }
        self.set_guise_stats(unit, near, state);
        match (index, state.ticks_left > 0) {
            (Some(index), true) => self.treant.guise_grace[index] = state,
            (Some(index), false) => {
                self.treant.guise_grace.remove(index);
            }
            (None, true) => self.treant.guise_grace.push(state),
            (None, false) => {}
        }
    }

    fn set_guise_stats(&mut self, unit: Entity, near: bool, state: GuiseGrace) {
        let flags = if state.walking {
            ModFlags::TREE_WALKING
        } else {
            ModFlags::NONE
        };
        let flags = if state.invisible {
            flags.and(ModFlags::INVISIBLE)
        } else {
            flags
        };
        let delta = if near {
            self.laid_stat(Ef::NATURES_GUISE, unit, 0).delta
        } else {
            StatDelta::ZERO
        };
        let modifier = Mk::stat_mod(Ef::NATURES_GUISE, delta, flags);
        if delta.move_speed_bp == 0 && flags == ModFlags::NONE {
            if self.has_effect(unit, Ef::NATURES_GUISE) {
                self.remove_stat_effect(unit, RemovalReason::Replaced, Ef::NATURES_GUISE);
            }
        } else if !self.wears(unit, modifier) {
            self.apply_ability_stat_mod(unit, modifier, Some(unit), Ab::NATURES_GUISE, None);
        }
    }

    pub fn cast_natures_guise(&mut self, cast: CastCx) -> CastResult {
        let unit = cast.caster;
        let state = self
            .treant
            .guise_grace
            .iter_mut()
            .find(|state| state.unit == unit)?;
        if !state.walking || state.invisible {
            return None;
        }
        state.invisible = true;
        let state = *state;
        self.set_guise_stats(unit, self.near_guise_tree(unit), state);
        Some(CooldownAdjust::Set(0))
    }

    pub fn break_guise_on_attack(&mut self, unit: Entity) {
        if let Some(state) = self
            .treant
            .guise_grace
            .iter_mut()
            .find(|state| state.unit == unit && state.invisible)
        {
            state.invisible = false;
            let state = *state;
            self.start_guise_cooldown(unit);
            self.set_guise_stats(unit, self.near_guise_tree(unit), state);
        }
    }

    fn start_guise_cooldown(&mut self, unit: Entity) {
        let cooldown = if self.wtf {
            0
        } else {
            self.ability_cooldown(unit, Ab::NATURES_GUISE, 1)
        };
        if let Some(book) = self.abilities.get_mut(unit)
            && let Some(slot) = book
                .slots
                .iter_mut()
                .find(|slot| slot.id == Ab::NATURES_GUISE)
        {
            slot.cooldown = cooldown;
        }
    }

    fn tick_natures_guise(&mut self) {
        let holders: Vec<Entity> = self
            .seats
            .iter()
            .filter_map(|s| s.unit)
            .filter(|&u| self.alive(u) && self.carried_level(u, Ab::NATURES_GUISE) > 0)
            .collect();
        for u in holders {
            self.update_natures_guise_for(u);
        }
    }

    /// Per-tick update for Nature's Grasp vines, Eyes in the Forest, Leech Seed pulses,
    /// Living Armor housekeeping, and Nature's Guise innate tree-walking/invisibility.
    #[inline(never)]
    pub fn tick_treant(&mut self) {
        self.tick_vine_casts();
        self.tick_eyes();
        self.tick_leech_heals();
        self.tick_leech_pulses();
        if !self.treant.living_armor_blocks.is_empty() {
            let modifiers = &self.modifiers;
            self.treant.living_armor_blocks.retain(|b| {
                modifiers
                    .get(b.unit)
                    .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::LIVING_ARMOR))
            });
        }
        self.tick_natures_guise();
    }

    /// Cleans up Treant Protector runtime state on death, reincarnation, reset, or despawn.
    #[inline(never)]
    pub fn teardown_treant(&mut self, entity: Entity, full: bool) {
        let mut blocks = std::mem::take(&mut self.treant.living_armor_blocks);
        blocks.retain(|&block| {
            if block.unit == entity || (full && block.source == entity) {
                self.remove_living_armor(block);
                false
            } else {
                true
            }
        });
        self.treant.living_armor_blocks = blocks;
        if self
            .treant
            .guise_grace
            .iter()
            .any(|state| state.unit == entity && state.invisible)
        {
            self.start_guise_cooldown(entity);
        }
        self.treant.guise_grace.retain(|g| g.unit != entity);
        self.treant
            .vine_next_hits
            .retain(|&(owner, victim, _)| victim != entity && (!full || owner != entity));
        if full {
            self.treant.vine_casts.retain(|p| p.owner != entity);
            self.remove_eyes_where(|_, eye| eye.owner == entity);
            self.treant.leech_pulses.retain(|p| p.owner != entity);
            retain_state!(self.treant.leech_heals, |heal| {
                let ends = heal.owner == entity;
                if ends {
                    self.finish_linear_flight(heal.body, heal.at, None, FlightEnd::Expired);
                }
                !ends
            });
        }
    }
}

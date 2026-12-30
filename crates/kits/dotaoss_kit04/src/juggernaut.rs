use dotaoss_core::heroes::juggernaut::HEALING_WARD_UNIT;
use dotaoss_core::heroes::juggernaut::data::{
    JUGGERNAUT_BLADE_DANCE_V as BLADE_DANCE_V, JUGGERNAUT_BLADE_FURY_V as BLADE_FURY_V,
    JUGGERNAUT_BLADEFORM_V as BLADEFORM_V, JUGGERNAUT_HEALING_WARD_V as HEALING_WARD_V,
    JUGGERNAUT_OMNI_SLASH_V as OMNI_SLASH_V,
};
use dotaoss_core::{
    Dispel as CoreDispel, ModifierKind as Mk, attack_gain, beats, facing_towards, point_ahead,
    rules,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, EffectId as Ef, Fixed, Inflictor, RelocationCause, Target,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::cadence::{self, period_of};
use dotaoss_sim::game::systems::juggernaut::{BladeformClock, OMNISLASH_GRACE_TICKS};
use dotaoss_sim::game::{
    CastCx, CastResult, Dispel, DispelPower, InstantAttackSpec, Landed, RemovalReason, WENT_OFF,
    World,
};

#[dotaoss_derive::kit(JuggernautKit)]
impl World {
    pub fn has_blade_fury(&self, unit: Entity) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|m| m.active().any(|h| matches!(h.kind, Mk::BladeFury { .. })))
    }

    pub fn has_omnislash(&self, unit: Entity) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|m| m.active().any(|h| matches!(h.kind, Mk::Omnislash { .. })))
    }

    /// Q — Blade Fury: applies a Basic Dispel, grants Debuff Immunity + 80% magic resistance,
    /// deals Magical damage every 0.2s in a 260 radius, and applies a Basic Dispel when it ends.
    /// With Scepter he may attack during the spin, at 75% damage and Item Potency.
    pub fn cast_blade_fury(&mut self, cast: CastCx) -> CastResult {
        let (jugg, lvl) = (cast.caster, cast.level);
        if !self.alive(jugg) || self.has_omnislash(jugg) {
            return None;
        }
        if let Some(action) = self.action.get_mut(jugg)
            && matches!(action.state, dotaoss_sim::game::ActionState::Attack { .. })
        {
            action.state = dotaoss_sim::game::ActionState::Ready;
            action.attack_cooldown = 0;
        }
        self.dispel(jugg, Dispel::Debuffs, DispelPower::Basic);
        let dur = self.lv_ticks(jugg, &BLADE_FURY_V.duration, lvl);
        let radius = self.lv_int(jugg, &BLADE_FURY_V.blade_fury_radius, lvl) as u16;
        let dps = self.lv_int(jugg, &BLADE_FURY_V.blade_fury_damage, lvl);
        let interval = self
            .lv_ticks(jugg, &BLADE_FURY_V.blade_fury_damage_tick, lvl)
            .max(1) as u8;
        let tick_damage = (dps * i32::from(interval) / rules::TICKS_PER_SECOND as i32)
            .clamp(0, i32::from(u16::MAX)) as u16;
        let move_speed = self.lv_int(jugg, &BLADE_FURY_V.bonus_movespeed, lvl) as i16;
        let scepter_pct = self
            .lv_int(jugg, &BLADE_FURY_V.scepter_attack_damage_pct, lvl)
            .clamp(0, 100) as u8;

        self.lay_stat_mod(
            jugg,
            Mk::BladeFury {
                tick_damage,
                radius,
                move_speed,
                scepter_attack_pct: scepter_pct,
                since: self.tick,
            },
            jugg,
            Ab::BLADE_FURY,
            dur,
        );
        // Dota's spin strikes in the cast's own tick, then every beat: 25 blows in the 5 s.
        self.blade_fury_blow(jugg, tick_damage, radius);
        WENT_OFF
    }

    /// W — Healing Ward: summons a movable Healing Ward for 25s (1 hero hit to kill, 2 with Shard)
    /// emitting a 400-radius percentage max-HP heal aura that lingers for 2.5s.
    pub fn cast_healing_ward(&mut self, cast: CastCx) -> CastResult {
        let (jugg, lvl) = (cast.caster, cast.level);
        let (_, to, _) = self.point_aimed(cast)?;
        let hits = self
            .lv_int(jugg, &HEALING_WARD_V.healing_ward_hits_to_kill_tooltip, lvl)
            .max(1) as u16;
        let dur = self.lv_ticks(jugg, &HEALING_WARD_V.ability_duration, lvl);
        self.spawn_timed_summon(
            jugg,
            Ab::HEALING_WARD,
            &HEALING_WARD_UNIT,
            to,
            dur,
            Some(hits),
            1,
        );
        WENT_OFF
    }

    /// E — Blade Dance L25 talent (`+40% Blade Dance Lifesteal`): heals Juggernaut on critical hits.
    pub fn on_blade_dance_crit_landed(&mut self, jugg: Entity, blow: &Landed) {
        if !blow.critical
            || blow.stolen_damage == dotaoss_core::Damage::ZERO
            || !self.passive_active(jugg, Ab::BLADE_DANCE)
            || self.wears_illusion(jugg)
            || self.carried_level(jugg, Ab::BLADE_DANCE) == 0
        {
            return;
        }
        let ls_pct = self.lv_int(jugg, &BLADE_DANCE_V.blade_dance_lifesteal, 0);
        if ls_pct <= 0 {
            return;
        }
        let heal_amt = blow.stolen_damage.percent(ls_pct).health();
        if heal_amt > Fixed::ZERO {
            let healed = dotaoss_sim::game::systems::restoration::heal_from(
                Some(jugg),
                jugg,
                heal_amt,
                None,
                &self.stats,
                &mut self.health,
                &mut self.modifiers,
            );
            if healed > Fixed::ZERO {
                self.tell_healed(
                    (jugg, Inflictor::Ability(Ab::BLADE_DANCE)),
                    jugg,
                    healed.to_int(),
                    0,
                );
            }
        }
    }

    #[inline(never)]
    pub fn teardown_juggernaut(&mut self, entity: Entity) {
        self.reset_bladeform_clock(entity);
    }

    fn reset_bladeform_clock(&mut self, unit: Entity) {
        self.juggernaut.bladeform.retain(|clock| clock.unit != unit);
    }

    /// Hostile non-HP-removal damage resets the Bladeform stack clock and moves any held stacks
    /// into a non-refreshing 2.0s linger preserving fractional agility.
    #[inline(never)]
    pub fn on_damage_juggernaut(&mut self, felt: &[Landed]) {
        for blow in felt {
            let u = blow.target;
            if blow.removal
                || blow.amount <= 0
                || !blow.source.is_some_and(|src| self.foes(src, u))
                || !self.alive(u)
                || self.carried_level(u, Ab::BLADEFORM) == 0
                || self.wears_illusion(u)
            {
                continue;
            }
            self.reset_bladeform_clock(u);
            if self.has_effect(u, Ef::BLADEFORM_LINGER) {
                continue;
            }
            let stacks = self.stacks_of(u, Ef::BLADEFORM);
            if stacks == 0 {
                continue;
            }
            self.remove_stat_effect(u, RemovalReason::Consumed, Ef::BLADEFORM);
            let dur = self.lv_ticks(u, &BLADEFORM_V.linger_duration, 0).max(1);
            let per_stack = self.laid_stat(Ef::BLADEFORM, u, 0).delta;
            self.lay_stat_mod(
                u,
                Mk::stacks_mod(
                    Ef::BLADEFORM_LINGER,
                    CoreDispel::No,
                    stacks,
                    stacks,
                    per_stack,
                ),
                u,
                Ab::BLADEFORM,
                dur,
            );
        }
    }

    pub fn on_cast_omnislash(&mut self, cast: CastCx) -> CastResult {
        let (jugg, target) = (cast.caster, cast.target);
        let lvl = dotaoss_sim::game::level_of(self, jugg, Ab::OMNISLASH);
        dotaoss_sim::game::plain(self.cast_omnislash(jugg, lvl, target))
    }

    /// Linken's Sphere blocks Omnislash's initial slash on cast, while Juggernaut still enters
    /// Omnislash and continues slashing after one attack interval (Dota 7.42a build 6997).
    pub fn on_blocked_omnislash(&mut self, cast: CastCx) {
        let (jugg, target) = (cast.caster, cast.target);
        if !self.alive(jugg) || self.has_blade_fury(jugg) {
            return;
        }
        let Target::Unit(id) = target else {
            return;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return;
        };
        let lvl = dotaoss_sim::game::level_of(self, jugg, Ab::OMNISLASH);
        self.enter_omnislash(jugg, lvl, on, false);
    }

    /// R — Omnislash: basic dispels and disjoints Juggernaut, grants invulnerability, +25/30/35
    /// bonus damage, and +40 attack speed, and slashes eligible enemies within 425 radius at
    /// 1.4x Juggernaut's attack rate.
    pub fn cast_omnislash(&mut self, jugg: Entity, lvl: usize, target: Target) -> bool {
        if self.has_blade_fury(jugg) {
            return false;
        }
        // A Lotus Orb sends its copy off first, and neither he nor its wearer can be hurt by then.
        let answered = matches!(target, Target::Unit(id) if self
            .of_wire(id)
            .is_some_and(|on| self.has_omnislash(on)));
        let Some(uc) = self.validate_unit_cast(jugg, Ab::OMNISLASH, target, None, answered) else {
            return false;
        };
        let slashes = !answered && !self.is_reflecting_cast();
        self.enter_omnislash(jugg, lvl, uc.target, slashes);
        true
    }

    fn enter_omnislash(&mut self, jugg: Entity, lvl: usize, target: Entity, initial_slash: bool) {
        self.cancel_action(jugg);
        self.dispel(jugg, Dispel::Debuffs, DispelPower::Basic);
        self.disjoint(jugg);
        let dur = self.lv_ticks(jugg, &OMNI_SLASH_V.duration, lvl).max(1);
        let bonus_damage = self.lv_int(jugg, &OMNI_SLASH_V.bonus_damage, lvl) as i16;
        let bonus_as = self.lv_int(jugg, &OMNI_SLASH_V.bonus_attack_speed, lvl) as i16;
        let radius = self.lv_int(jugg, &OMNI_SLASH_V.omni_slash_radius, lvl) as u16;
        let rate_milli = self
            .lv(jugg, &OMNI_SLASH_V.attack_rate_multiplier, lvl)
            .0
            .max(1000) as u32;
        self.lay_stat_mod(
            jugg,
            Mk::Omnislash {
                bonus_damage,
                bonus_as,
                radius,
                next_slash_tick: self.tick,
            },
            jugg,
            Ab::OMNISLASH,
            dur,
        );
        self.position_omnislash_on(jugg, target);
        if initial_slash {
            self.perform_instant_attack(InstantAttackSpec {
                roll_damage: true,
                reveal_attacker: true,
                ..InstantAttackSpec::with_procs(
                    jugg,
                    target,
                    dotaoss_core::Credit::Ability(Ab::OMNISLASH),
                )
            });
        }
        let next_tick = self.tick + self.jugg_attack_interval_ticks(jugg, rate_milli);
        if let Some(mods) = self.modifiers.get_mut(jugg) {
            for h in mods.iter_mut() {
                if let Mk::Omnislash {
                    next_slash_tick, ..
                } = &mut h.kind
                {
                    *next_slash_tick = next_tick;
                }
            }
        }
    }

    fn jugg_attack_interval_ticks(&self, jugg: Entity, rate_milli: u32) -> u32 {
        let Some(stats) = self.stats.get(jugg) else {
            return 15;
        };
        let len = u64::from(beats(stats.attack_time));
        let gain = u64::from(attack_gain(stats.attack_speed).max(1));
        let denom = gain.saturating_mul(u64::from(rate_milli.max(1)));
        len.saturating_mul(1000).div_ceil(denom.max(1)).max(1) as u32
    }

    fn position_omnislash_on(&mut self, jugg: Entity, victim: Entity) {
        if let Some(vpos) = self.pos(victim) {
            let brads = self
                .pos(jugg)
                .filter(|&p| p != vpos)
                .map_or(0, |p| facing_towards(vpos, p).brads);
            let hop_pos = point_ahead(vpos, Angle { brads }, rules::units(64));
            let face = facing_towards(hop_pos, vpos);
            self.place_unit(
                jugg,
                dotaoss_core::clamp_to_map(hop_pos),
                RelocationCause::Blink,
            );
            if let Some(t) = self.transform.get_mut(jugg) {
                t.facing = face;
            }
        }
        self.set_target(jugg, victim);
    }

    fn perform_omnislash_step(&mut self, jugg: Entity, victim: Entity) {
        self.position_omnislash_on(jugg, victim);
        if self.attack_immune(victim)
            || self
                .stats
                .get(victim)
                .is_some_and(|stats| stats.invulnerable)
        {
            return;
        }
        self.perform_instant_attack(InstantAttackSpec {
            roll_damage: true,
            reveal_attacker: true,
            ..InstantAttackSpec::with_procs(
                jugg,
                victim,
                dotaoss_core::Credit::Ability(Ab::OMNISLASH),
            )
        });
    }

    /// Whom Omnislash goes on to: also one no attack can hurt right now, ethereal or invulnerable,
    /// so that it does not end on him (measured on build 7029), while honoring permanently
    /// invulnerable units such as Elder Titan's Astral Spirit (`ImmuneToOmnislash`).
    fn eligible_slash_targets(&self, jugg: Entity, reach: Fixed) -> Vec<Entity> {
        let Some(at) = self.pos(jugg) else {
            return Vec::new();
        };
        self.entities
            .iter()
            .filter(|&other| {
                let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
                self.is_combat_unit_non_building(other)
                    && !self.def.get(other).is_some_and(|d| d.0.invulnerable)
                    && self.foes(jugg, other)
                    && self.can_see_of(jugg, other)
                    && !self.is_out_of_world(other)
                    && self.pos(other).is_some_and(|p| p.within(at, reach + hull))
            })
            .collect()
    }

    /// Per-tick Juggernaut update: Blade Fury damage & Scepter attacks,
    /// Bladeform stack accumulation, and Omnislash jumps.
    #[inline(never)]
    pub fn tick_juggernaut(&mut self) {
        let entities = self.take_entity_snapshot();
        for unit in entities.iter().copied() {
            if !self.alive(unit) {
                continue;
            }
            let active_mods: Vec<Mk> = self
                .modifiers
                .get(unit)
                .map(|m| {
                    m.active()
                        .filter_map(|h| match h.kind {
                            Mk::BladeFury { .. } | Mk::Omnislash { .. } => Some(h.kind),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            for kind in active_mods {
                match kind {
                    Mk::BladeFury {
                        tick_damage,
                        radius,
                        scepter_attack_pct,
                        since,
                        ..
                    } => self.tick_blade_fury(unit, tick_damage, radius, scepter_attack_pct, since),
                    Mk::Omnislash {
                        radius,
                        next_slash_tick,
                        ..
                    } if self.tick >= next_slash_tick => {
                        self.tick_omnislash(unit, radius, next_slash_tick);
                    }
                    _ => {}
                }
            }
            self.tick_bladeform(unit);
        }
        self.recycle_entity_snapshot(entities);
    }

    /// One Blade Fury blow on every enemy around the spinning hero.
    fn blade_fury_blow(&mut self, unit: Entity, tick_damage: u16, radius: u16) {
        let Some(at) = self.pos(unit) else {
            return;
        };
        for enemy in self.enemy_area_targets(
            unit,
            at,
            dotaoss_sim::game::Radius::aoe(i32::from(radius)),
            false,
        ) {
            self.magic_hit(unit, Ab::BLADE_FURY, enemy, i32::from(tick_damage));
        }
    }

    fn tick_blade_fury(
        &mut self,
        unit: Entity,
        tick_damage: u16,
        radius: u16,
        scepter_attack_pct: u8,
        since: u32,
    ) {
        let elapsed = self.tick.saturating_sub(since);
        let level = dotaoss_core::Rank::learned(self.carried_level(unit, Ab::BLADE_FURY))
            .map_or(0, dotaoss_core::Rank::index);
        let beat = self
            .lv_ticks(unit, &BLADE_FURY_V.blade_fury_damage_tick, level)
            .max(1);
        if elapsed > 0 && cadence::beats(elapsed, period_of(beat)) {
            self.blade_fury_blow(unit, tick_damage, radius);
        }
        if scepter_attack_pct > 0 {
            self.tick_blade_fury_scepter_attack(unit);
        }
    }

    /// Aghanim's Scepter Blade Fury automatically strikes a nearby attackable enemy within melee
    /// attack reach while Juggernaut is moving, on his normal attack interval (75% damage and item
    /// potency are already folded into stats by `ModifierKind::BladeFury`).
    fn tick_blade_fury_scepter_attack(&mut self, unit: Entity) {
        let moving = self.orders.get(unit).is_some_and(|o| {
            matches!(
                o.current,
                dotaoss_sim::game::UnitOrder::Move { .. }
                    | dotaoss_sim::game::UnitOrder::Direction { .. }
                    | dotaoss_sim::game::UnitOrder::Follow { .. }
            )
        });
        if !moving
            || self.disarmed(unit)
            || self.held(unit)
            || self.hexed(unit)
            || !self.attack_ready(unit)
        {
            return;
        }
        let Some(at) = self.pos(unit) else {
            return;
        };
        let reach = self.stats.get(unit).map_or(Fixed::ZERO, |s| s.attack_range);
        let target = self
            .entities
            .iter()
            .filter(|&other| {
                self.foes(unit, other)
                    && self.may_attack_on_order(unit, other)
                    && self.open_to_attack_from(unit, other)
                    && !self.attack_immune(other)
                    && self.within_reach(unit, other, reach)
            })
            .min_by_key(|&other| {
                (
                    self.pos(other).map_or(i64::MAX, |p| p.distance_squared(at)),
                    other.index(),
                )
            });
        let Some(victim) = target else {
            return;
        };
        self.perform_instant_attack(InstantAttackSpec {
            roll_damage: true,
            reveal_attacker: true,
            ..InstantAttackSpec::with_procs(unit, victim, dotaoss_core::Credit::Attack)
        });
        let cycle = self.attack_cycle_beats(unit);
        if let Some(action) = self.action.get_mut(unit) {
            action.attack_cooldown = cycle;
        }
    }

    fn tick_omnislash(&mut self, unit: Entity, radius: u16, next_slash_tick: u32) {
        let candidates = self.eligible_slash_targets(unit, rules::units(i32::from(radius)));
        if candidates.is_empty() {
            if self.tick.saturating_sub(next_slash_tick) >= OMNISLASH_GRACE_TICKS {
                self.remove_stat_modifiers_where(unit, RemovalReason::Replaced, |h| {
                    matches!(h.kind, Mk::Omnislash { .. })
                });
            }
        } else {
            let pick = if candidates.len() == 1 {
                0
            } else {
                self.spell_choice(unit, 0).below(candidates.len() as u32) as usize
            };
            let victim = candidates[pick];
            self.perform_omnislash_step(unit, victim);
            let lvl = dotaoss_core::Rank::learned(self.carried_level(unit, Ab::OMNISLASH))
                .map_or(0, dotaoss_core::Rank::index);
            let rate_milli = self
                .lv(unit, &OMNI_SLASH_V.attack_rate_multiplier, lvl)
                .0
                .max(1000) as u32;
            let next_tick = self.tick + self.jugg_attack_interval_ticks(unit, rate_milli);
            if let Some(mods) = self.modifiers.get_mut(unit) {
                for h in mods.iter_mut() {
                    if let Mk::Omnislash {
                        next_slash_tick: ref mut next,
                        ..
                    } = h.kind
                    {
                        *next = next_tick;
                    }
                }
            }
        }
    }

    fn tick_bladeform(&mut self, unit: Entity) {
        // Innate Bladeform stack gain on a hero-relative timer while out of combat and not Broken.
        if self.wears_illusion(unit) || self.carried_level(unit, Ab::BLADEFORM) == 0 {
            return;
        }
        let max_stacks = self.lv_int(unit, &BLADEFORM_V.max_stacks, 0).clamp(1, 100) as u16;
        if !self.passive_active(unit, Ab::BLADEFORM)
            || self.stacks_of(unit, Ef::BLADEFORM) >= max_stacks
        {
            self.reset_bladeform_clock(unit);
            return;
        }
        let gain_ticks = self.lv_ticks(unit, &BLADEFORM_V.stack_gain_time, 0).max(1);
        let level = self.level.get(unit).map_or(1, |level| level.0);
        let aoe_bonus = self.aoe_bonus_of(unit);
        let elapsed = if let Some(clock) = self
            .juggernaut
            .bladeform
            .iter_mut()
            .find(|clock| clock.unit == unit)
        {
            if (clock.level, clock.aoe_bonus) != (level, aoe_bonus) {
                (clock.level, clock.aoe_bonus) = (level, aoe_bonus);
                clock.elapsed = 0;
            }
            clock.elapsed = clock.elapsed.saturating_add(1);
            u32::from(clock.elapsed)
        } else {
            self.juggernaut.bladeform.push(BladeformClock {
                unit,
                elapsed: 1,
                level,
                aoe_bonus,
            });
            1
        };
        if elapsed >= gain_ticks {
            self.reset_bladeform_clock(unit);
            self.add_modifier_stacks(
                unit,
                Some(unit),
                Some(Inflictor::Ability(Ab::BLADEFORM)),
                Ef::BLADEFORM,
                CoreDispel::No,
                1,
                max_stacks,
                self.laid_stat(Ef::BLADEFORM, unit, 0).delta,
                None,
            );
        }
    }
}

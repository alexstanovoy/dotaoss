//! Juggernaut's abilities: Blade Fury, Healing Ward, Blade Dance, Bladeform, and Omnislash.

use bota_core::heroes::juggernaut::{
    BLADE_DANCE_DATA, BLADE_FURY_DATA, BLADEFORM_DATA, HEALING_WARD_DATA, HEALING_WARD_UNIT,
    OMNI_SLASH_DATA,
};
use bota_core::{
    Dispel as CoreDispel, ItemPotency, ModFlags, ModifierKind as Mk, StatDelta, attack_gain, beats,
    facing_towards, point_ahead, rules,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target,
};

use crate::engine::Entity;
use crate::game::{
    Dispel, DispelPower, InstantAttackSpec, Landed, Modifier, Purpose, RemovalReason, World,
};

impl World {
    pub(crate) fn has_blade_fury(&self, unit: Entity) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|m| m.active().any(|h| matches!(h.kind, Mk::BladeFury { .. })))
    }

    pub(crate) fn has_omnislash(&self, unit: Entity) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|m| m.active().any(|h| matches!(h.kind, Mk::Omnislash { .. })))
    }

    /// Q — Blade Fury: applies a Basic Dispel, grants Debuff Immunity + 80% magic resistance,
    /// deals Magical damage every 0.2s in a 260 radius, and applies a Basic Dispel when it ends.
    /// With Scepter, attacks nearby enemies during the spin at 75% damage and Item Potency.
    pub(crate) fn cast_blade_fury(&mut self, jugg: Entity, lvl: usize) -> bool {
        if !self.alive(jugg) || self.has_omnislash(jugg) {
            return false;
        }
        if let Some(action) = self.action.get_mut(jugg)
            && matches!(action.state, crate::game::ActionState::Attack { .. })
        {
            action.state = crate::game::ActionState::Ready;
            action.attack_cooldown = 0;
        }
        self.dispel(jugg, Dispel::Debuffs, DispelPower::Basic);
        let dur = self.ab_ticks(jugg, BLADE_FURY_DATA, "duration", lvl);
        let radius = self.ab_int(jugg, BLADE_FURY_DATA, "blade_fury_radius", lvl) as u16;
        let dps = self.ab_int(jugg, BLADE_FURY_DATA, "blade_fury_damage", lvl);
        let interval = self
            .ab_ticks(jugg, BLADE_FURY_DATA, "blade_fury_damage_tick", lvl)
            .max(1) as u8;
        let tick_damage = (dps * i32::from(interval) / rules::TICKS_PER_SECOND as i32)
            .clamp(0, i32::from(u16::MAX)) as u16;
        let move_speed = self.ab_int(jugg, BLADE_FURY_DATA, "bonus_movespeed", lvl) as i16;
        let scepter_pct = self
            .ab_int(jugg, BLADE_FURY_DATA, "scepter_attack_damage_pct", lvl)
            .clamp(0, 100) as u8;
        self.apply_ability_mod(
            jugg,
            Mk::BladeFury {
                tick_damage,
                radius,
                move_speed,
                scepter_attack_pct: scepter_pct,
                since: self.tick,
            },
            Some(jugg),
            Ab::BLADE_FURY,
            Some(dur),
        );
        self.refresh_stats_of(jugg);
        true
    }

    /// W — Healing Ward: summons a movable Healing Ward for 25s (1 hero hit to kill, 2 with Shard)
    /// emitting a 400-radius percentage max-HP heal aura that lingers for 2.5s.
    pub(crate) fn cast_healing_ward(&mut self, jugg: Entity, lvl: usize, target: Target) -> bool {
        let Some((_, to, _)) = self.validate_point_cast(jugg, Ab::HEALING_WARD, target, None)
        else {
            return false;
        };
        let hits = self
            .ab_int(
                jugg,
                HEALING_WARD_DATA,
                "healing_ward_hits_to_kill_tooltip",
                lvl,
            )
            .max(1) as u16;
        let dur = self.ab_ticks(jugg, HEALING_WARD_DATA, "AbilityDuration", lvl);
        self.spawn_timed_summon(
            jugg,
            Ab::HEALING_WARD,
            &HEALING_WARD_UNIT,
            to,
            dur,
            Some(hits),
            1,
        );
        true
    }

    /// E — Blade Dance L25 talent (`+40% Blade Dance Lifesteal`): heals Juggernaut on critical hits.
    pub(crate) fn on_blade_dance_crit_landed(&mut self, jugg: Entity, blow: &Landed) {
        if !blow.critical
            || blow.stolen <= 0
            || self.broken(jugg)
            || self.wears_illusion(jugg)
            || self.carried_level(jugg, Ab::BLADE_DANCE) == 0
        {
            return;
        }
        let ls_pct = self.ab_int(jugg, BLADE_DANCE_DATA, "blade_dance_lifesteal", 0);
        if ls_pct <= 0 {
            return;
        }
        let heal_amt = (i64::from(blow.stolen) * i64::from(ls_pct) / 100) as i32;
        if heal_amt > 0 {
            let healed = super::restoration::heal_from(
                Some(jugg),
                jugg,
                Fixed::from_int(heal_amt),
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

    /// Enemy hero damage pauses Bladeform stack gain and clears stacks after a 2.0s linger.
    pub(crate) fn on_damage_juggernaut(&mut self, felt: &[Landed]) {
        for blow in felt {
            if !blow.removal
                && blow.amount > 0
                && blow
                    .source
                    .is_some_and(|source| self.is_hero(source) && self.foes(source, blow.target))
                && self.alive(blow.target)
                && self.carried_level(blow.target, Ab::BLADEFORM) > 0
                && !self.wears_illusion(blow.target)
            {
                let linger_ticks = self
                    .ab_ticks(blow.target, BLADEFORM_DATA, "linger_duration", 0)
                    .max(1);
                let linger = Mk::StatMod {
                    effect: Ef::BLADEFORM_LINGER,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                };
                self.apply_ability_mod(
                    blow.target,
                    linger,
                    Some(blow.target),
                    Ab::BLADEFORM,
                    Some(linger_ticks),
                );
            }
        }
    }

    /// R — Omnislash: basic dispels and disjoints Juggernaut, grants invulnerability, +25/30/35
    /// bonus damage, and +40 attack speed, and slashes eligible enemies within 425 radius at
    /// 1.4x Juggernaut's attack rate.
    pub(crate) fn cast_omnislash(&mut self, jugg: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(jugg, Ab::OMNISLASH, target, None, false) else {
            return false;
        };
        if self.has_blade_fury(jugg) {
            self.remove_modifiers_where(jugg, RemovalReason::Replaced, |m| {
                matches!(m.kind, Mk::BladeFury { .. })
            });
        }
        self.cancel_action(jugg);
        self.dispel(jugg, Dispel::Debuffs, DispelPower::Basic);
        self.disjoint_tracking_projectiles(jugg);
        let dur = self.ab_ticks(jugg, OMNI_SLASH_DATA, "duration", lvl).max(1);
        let bonus_damage = self.ab_int(jugg, OMNI_SLASH_DATA, "bonus_damage", lvl) as i16;
        let bonus_as = self.ab_int(jugg, OMNI_SLASH_DATA, "bonus_attack_speed", lvl) as i16;
        let radius = self.ab_int(jugg, OMNI_SLASH_DATA, "omni_slash_radius", lvl) as u16;
        let rate_milli = self
            .ab_val(jugg, OMNI_SLASH_DATA, "attack_rate_multiplier", lvl)
            .0
            .max(1000) as u32;
        self.apply_ability_mod(
            jugg,
            Mk::Omnislash {
                bonus_damage,
                bonus_as,
                radius,
                next_slash_tick: self.tick,
            },
            Some(jugg),
            Ab::OMNISLASH,
            Some(dur),
        );
        self.refresh_stats_of(jugg);
        self.perform_omnislash_step(jugg, uc.target);
        let next_tick = self.tick + self.jugg_attack_interval_ticks(jugg, rate_milli);
        if let Some(mods) = self.modifiers.get_mut(jugg) {
            for h in &mut mods.0 {
                if let Mk::Omnislash {
                    next_slash_tick, ..
                } = &mut h.kind
                {
                    *next_slash_tick = next_tick;
                }
            }
        }
        true
    }

    fn jugg_attack_interval_ticks(&self, jugg: Entity, rate_milli: u32) -> u32 {
        let Some(stats) = self.stats.get(jugg) else {
            return 15;
        };
        let len = u64::from(beats(stats.attack_time));
        let gain = u64::from(attack_gain(stats.attack_speed).max(1));
        let denom = gain.saturating_mul(u64::from(rate_milli.max(1)));
        (len.saturating_mul(1000) / denom.max(1)).max(1) as u32
    }

    fn perform_omnislash_step(&mut self, jugg: Entity, victim: Entity) {
        if let Some(vpos) = self.pos(victim) {
            let brads = self
                .pos(jugg)
                .filter(|&p| p != vpos)
                .map_or(0, |p| facing_towards(vpos, p).brads);
            let hop_pos = point_ahead(vpos, Angle { brads }, rules::units(64));
            let face = facing_towards(hop_pos, vpos);
            if let Some(t) = self.transform.get_mut(jugg) {
                t.pos = bota_core::clamp_to_map(hop_pos);
                t.facing = face;
            }
        }
        self.set_target(jugg, victim);
        self.perform_instant_attack(InstantAttackSpec {
            roll_damage: true,
            reveal_attacker: true,
            ..InstantAttackSpec::with_procs(jugg, victim)
        });
    }

    fn eligible_omnislash_targets(&self, jugg: Entity, radius: u16) -> Vec<Entity> {
        let Some(at) = self.pos(jugg) else {
            return Vec::new();
        };
        let reach = self.widened_of(jugg, i32::from(radius));
        self.entities
            .iter()
            .filter(|&other| {
                let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
                self.alive(other)
                    && self.foes(jugg, other)
                    && self.can_see_of(jugg, other)
                    && !self.is_out_of_world(other)
                    && !self.stats.get(other).is_some_and(|s| s.invulnerable)
                    && !self.attack_immune(other)
                    && self.pos(other).is_some_and(|p| p.within(at, reach + hull))
            })
            .collect()
    }

    /// Per-tick Juggernaut update: Blade Fury damage & Scepter attacks, Healing Ward aura,
    /// Bladeform stack accumulation, and Omnislash jumps.
    pub(crate) fn tick_juggernaut(&mut self) {
        // 1. Healing Ward aura (400 radius, 2.5s linger, heals % of target's max HP every 1.0s).
        let wards: Vec<(Entity, Entity)> = self
            .timed_summons
            .iter()
            .filter(|s| s.ability == Ab::HEALING_WARD && self.alive(s.entity))
            .map(|s| (s.entity, s.owner))
            .collect();
        for (ward, jugg) in wards {
            let Some(wpos) = self.pos(ward) else {
                continue;
            };
            let lvl = usize::from(self.carried_level(jugg, Ab::HEALING_WARD).max(1) - 1);
            let radius = self.ab_aoe(jugg, HEALING_WARD_DATA, "healing_ward_aura_radius", lvl);
            let heal_milli_pct = self
                .ab_val(jugg, HEALING_WARD_DATA, "healing_ward_heal_amount", lvl)
                .0;
            for ally in self.allies_in_radius(ward, wpos, radius, true) {
                let max_hp = self
                    .stats
                    .get(ally)
                    .map_or(0, |st| st.max_hp.to_int().max(0));
                let hps = (i64::from(max_hp) * i64::from(heal_milli_pct) / 100_000).max(1) as i32;
                let prev_since = self.modifiers.get(ally).and_then(|m| {
                    m.active().find_map(|h| match h.kind {
                        Mk::Periodic {
                            effect: Ef::HEALING_WARD_HEAL,
                            since,
                            ..
                        } => Some(since),
                        _ => None,
                    })
                });
                let hot = Mk::Periodic {
                    effect: Ef::HEALING_WARD_HEAL,
                    dispel: CoreDispel::No,
                    interval_ticks: rules::TICKS_PER_SECOND as u16,
                    amount: hps,
                    kind: Dk::Pure,
                    is_heal: true,
                    lethal: false,
                    since: prev_since.unwrap_or(self.tick),
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                };
                self.put_modifier(
                    ally,
                    Modifier::new(
                        hot,
                        Some(jugg),
                        Some(Inflictor::Ability(Ab::HEALING_WARD)),
                        Some(75),
                    ),
                );
            }
        }

        // 2. Hero modifiers: Blade Fury, Omnislash, and Bladeform stack accumulation.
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
                    } => {
                        let elapsed = self.tick.saturating_sub(since);
                        if elapsed > 0
                            && elapsed.is_multiple_of(6)
                            && let Some(at) = self.pos(unit)
                        {
                            let amp = self.outgoing_spell_amp_bp(Some(unit), Dk::Magical);
                            for enemy in self.enemies_in_radius(unit, at, i32::from(radius), false)
                            {
                                self.push_spell_hit(
                                    Some(unit),
                                    Ab::BLADE_FURY,
                                    enemy,
                                    i32::from(tick_damage),
                                    Dk::Magical,
                                    amp,
                                );
                            }
                        }
                        if scepter_attack_pct > 0 && elapsed > 0 {
                            let atk_interval = self.jugg_attack_interval_ticks(unit, 1000);
                            if elapsed.is_multiple_of(atk_interval) {
                                let candidates = self.eligible_omnislash_targets(unit, radius);
                                let victim = self
                                    .target_of(unit)
                                    .filter(|t| candidates.contains(t))
                                    .or_else(|| {
                                        let at = self.pos(unit)?;
                                        candidates.into_iter().min_by_key(|&e| {
                                            let dist_sq = self
                                                .pos(e)
                                                .map_or(i64::MAX, |p| p.distance_squared(at));
                                            (dist_sq, e.index().0)
                                        })
                                    });
                                if let Some(victim) = victim {
                                    self.perform_instant_attack(InstantAttackSpec {
                                        roll_damage: true,
                                        damage_scale_bp: u16::from(scepter_attack_pct) * 100,
                                        item_potency: Some(ItemPotency::from_percent(
                                            scepter_attack_pct,
                                        )),
                                        ..InstantAttackSpec::with_procs(unit, victim)
                                    });
                                }
                            }
                        }
                    }
                    Mk::Omnislash {
                        radius,
                        next_slash_tick,
                        ..
                    } if self.tick >= next_slash_tick => {
                        let candidates = self.eligible_omnislash_targets(unit, radius);
                        if candidates.is_empty() {
                            self.remove_modifiers_where(unit, RemovalReason::Replaced, |h| {
                                matches!(h.kind, Mk::Omnislash { .. })
                            });
                            self.refresh_stats_of(unit);
                        } else {
                            let pick = if candidates.len() == 1 {
                                0
                            } else {
                                self.rng
                                    .global(Purpose::HitOrder)
                                    .below(candidates.len() as u32)
                                    as usize
                            };
                            let victim = candidates[pick];
                            self.perform_omnislash_step(unit, victim);
                            let lvl =
                                usize::from(self.carried_level(unit, Ab::OMNISLASH).max(1) - 1);
                            let rate_milli = self
                                .ab_val(unit, OMNI_SLASH_DATA, "attack_rate_multiplier", lvl)
                                .0
                                .max(1000) as u32;
                            let next_tick =
                                self.tick + self.jugg_attack_interval_ticks(unit, rate_milli);
                            if let Some(mods) = self.modifiers.get_mut(unit) {
                                for h in &mut mods.0 {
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
                    _ => {}
                }
            }

            // 3. Innate Bladeform stack gain while out of combat (no BLADEFORM_LINGER) and not Broken.
            if !self.wears_illusion(unit)
                && !self.broken(unit)
                && self.carried_level(unit, Ab::BLADEFORM) > 0
            {
                let has_linger = self.modifiers.get(unit).is_some_and(|m| {
                    m.active()
                        .any(|h| h.kind.effect_id() == Ef::BLADEFORM_LINGER)
                });
                if !has_linger {
                    let gain_ticks = self
                        .ab_ticks(unit, BLADEFORM_DATA, "stack_gain_time", 0)
                        .max(1);
                    if self.tick > 0 && self.tick.is_multiple_of(gain_ticks) {
                        let max_stacks = self
                            .ab_int(unit, BLADEFORM_DATA, "max_stacks", 0)
                            .clamp(1, 100) as u16;
                        let ms_pct =
                            self.ab_int(unit, BLADEFORM_DATA, "movement_speed_pct_per_stack", 0)
                                as i16;
                        self.add_modifier_stacks(
                            unit,
                            Some(unit),
                            Some(Inflictor::Ability(Ab::BLADEFORM)),
                            Ef::BLADEFORM,
                            CoreDispel::No,
                            1,
                            max_stacks,
                            StatDelta {
                                move_speed_pct: ms_pct,
                                ..StatDelta::ZERO
                            },
                            None,
                        );
                    }
                }
            }
        }
        self.recycle_entity_snapshot(entities);
    }
}

//! Lion's abilities: Earth Spike, Hex, Mana Drain, Finger of Death, and To Hell and Back.

use bota_core::{ModifierKind, ability_def, facing_towards, kind_def, rules};
use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, Inflictor, SlotId, Target, Team, UnitKind, Vec2,
};

use crate::engine::Entity;
use crate::game::{EarthSpike, Hit, HitEffect, ManaDrainState, Modifier, World};

/// Maximum units one Earth Spike wave can record as struck (bounded safety cap).
const MAX_EARTH_SPIKE_STRUCK: usize = 128;

impl World {
    /// Applies a Hex debuff (reusable for Lion Hex, Scythe of Vyse, Shadow Shaman).
    /// Instantly destroys illusions unless spell immune or invulnerable.
    pub(crate) fn apply_hex(
        &mut self,
        caster: Entity,
        victim: Entity,
        inflictor: Inflictor,
        effect: EffectId,
        movespeed: i32,
        duration_ticks: u32,
    ) {
        if !self.alive(victim) {
            return;
        }
        if self
            .stats
            .get(victim)
            .is_some_and(|s| s.spell_immune || s.invulnerable)
        {
            return;
        }
        if self.wears_illusion(victim) {
            self.kill_illusion(caster, victim, inflictor);
            return;
        }
        self.put_modifier(
            victim,
            Modifier::new(
                ModifierKind::Hexed { movespeed, effect },
                Some(caster),
                Some(inflictor),
                Some(duration_ticks),
            ),
        );
        self.refresh_stats_of(victim);
    }

    /// Instantly destroys an illusion through the normal hit/death pipeline.
    fn kill_illusion(&mut self, caster: Entity, illusion: Entity, inflictor: Inflictor) {
        let amount = self
            .health
            .get(illusion)
            .map_or(10_000, |h| h.hp.to_int().max(1).saturating_add(1000));
        self.hits.push_back(Hit {
            proc: None,
            blockable_source_team: None,
            source: Some(caster),
            inflictor: Some(inflictor),
            target: illusion,
            amount,
            kind: DamageKind::Pure,
            damage_amp_bp: rules::NOMINAL_BP,
            attack: false,
            spell: true,
            striker: None,
            pierces: false,
            uphill: false,
            effect: HitEffect::None,
            laid: crate::game::Laid::NONE,
            removal: true,
            spares: false,
            riders: crate::game::Riders::NONE,
            category: crate::game::Category::Plain,
        });
    }

    /// Casts Earth Spike towards a point or unit target.
    pub(crate) fn cast_earth_spike(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        if level >= rules::EARTH_SPIKE_DAMAGE.len() || !self.alive(caster) {
            return false;
        }
        let (Some(from), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return false;
        };
        let spot = match target {
            Target::Pos(p) => p,
            Target::Unit(id) => {
                let Some(on) = self.of_wire(id).filter(|on| self.alive(*on)) else {
                    return false;
                };
                if !self.can_see_of(caster, on) || !self.hostile(caster, on) {
                    return false;
                }
                let Some(def) = ability_def(AbilityId::EARTH_SPIKE) else {
                    return false;
                };
                let Some(kind) = self.kind.get(on).copied() else {
                    return false;
                };
                if !def.targets.takes(kind, false) {
                    return false;
                }
                let Some(p) = self.pos(on) else {
                    return false;
                };
                p
            }
            Target::None => return false,
        };
        let base_range = self.ability_cast_range(
            caster,
            AbilityId::EARTH_SPIKE,
            u8::try_from(level + 1).unwrap_or(4),
            false,
        );
        let cast_range = self.reach_of(caster, base_range);
        let max_distance = bota_core::earth_spike_travel_distance(cast_range);

        let dx = i64::from(spot.x.raw) - i64::from(from.x.raw);
        let dy = i64::from(spot.y.raw) - i64::from(from.y.raw);
        let dist_sq = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
        let (dir_x, dir_y, len) = if dist_sq > 0 {
            let len = isqrt_i64(dist_sq).max(1);
            (dx, dy, len)
        } else {
            (1000, 0, 1000)
        };
        let dist_raw = i64::from(rules::units(max_distance).raw);
        let end = Vec2 {
            x: Fixed {
                raw: (i64::from(from.x.raw) + dir_x.saturating_mul(dist_raw) / len)
                    .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            },
            y: Fixed {
                raw: (i64::from(from.y.raw) + dir_y.saturating_mul(dist_raw) / len)
                    .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            },
        };
        let width = bota_core::widened(rules::EARTH_SPIKE_WIDTH, self.aoe_bonus_of(caster));
        let cone = self
            .talented(caster, rules::EARTH_SPIKE_CONE_VALUE, level)
            .int()
            > 0;
        let damage = rules::EARTH_SPIKE_DAMAGE[level];
        let stun_ticks = rules::EARTH_SPIKE_STUN_TICKS[level];
        let damage_amp_bp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        let wave = self.spawn_placed(from, facing_towards(from, end), side);
        self.earth_spike.insert(
            wave,
            EarthSpike {
                owner: caster,
                origin: from,
                end,
                traveled: 0,
                max_distance,
                speed: rules::EARTH_SPIKE_SPEED,
                width,
                cone,
                damage,
                damage_amp_bp,
                stun_ticks,
                struck: Vec::new(),
            },
        );
        true
    }

    /// Advances every active Earth Spike wave by one tick.
    pub fn tick_earth_spikes(&mut self) {
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            let Some(mut spike) = self.earth_spike.remove(entity) else {
                continue;
            };
            let side = self.team.get(entity).copied().unwrap_or(Team::Neutral);
            let step = (spike.speed / rules::TICKS_PER_SECOND as i32).max(1);
            spike.traveled = spike.traveled.saturating_add(step).min(spike.max_distance);

            let dx = i64::from(spike.end.x.to_int()) - i64::from(spike.origin.x.to_int());
            let dy = i64::from(spike.end.y.to_int()) - i64::from(spike.origin.y.to_int());
            let len = isqrt_i64(dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))).max(1);

            let candidates: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&other| {
                    self.alive(other)
                        && self.team.get(other).is_some_and(|&t| t != side)
                        && self
                            .kind
                            .get(other)
                            .is_some_and(|&k| kind_def(k).struck_by_area_spells)
                        && !self
                            .stats
                            .get(other)
                            .is_some_and(|s| s.spell_immune || s.invulnerable)
                        && !spike.struck.contains(&other)
                })
                .collect();

            let with = Inflictor::Ability(AbilityId::EARTH_SPIKE);
            for other in candidates {
                if spike.struck.len() >= MAX_EARTH_SPIKE_STRUCK {
                    break;
                }
                let Some(pos) = self.pos(other) else {
                    continue;
                };
                let rx = i64::from(pos.x.to_int()) - i64::from(spike.origin.x.to_int());
                let ry = i64::from(pos.y.to_int()) - i64::from(spike.origin.y.to_int());
                let fwd = (rx.saturating_mul(dx) + ry.saturating_mul(dy)) / len;
                if fwd < 0 || fwd > i64::from(spike.traveled) {
                    continue;
                }
                let perp = (rx.saturating_mul(-dy) + ry.saturating_mul(dx)).abs() / len;
                // 30° cone = ±15° around cast direction (tan(15°) ≈ 0.268).
                let allowed_half_width = if spike.cone {
                    i64::from(spike.width) + fwd.saturating_mul(268) / 1000
                } else {
                    i64::from(spike.width)
                };
                if perp > allowed_half_width {
                    continue;
                }
                spike.struck.push(other);
                self.put_modifier(
                    other,
                    Modifier::new(
                        ModifierKind::EarthSpikeStun,
                        Some(spike.owner),
                        Some(with),
                        Some(spike.stun_ticks),
                    ),
                );
                self.hits.push_back(Hit {
                    proc: None,
                    blockable_source_team: None,
                    source: Some(spike.owner),
                    inflictor: Some(with),
                    target: other,
                    amount: spike.damage,
                    kind: DamageKind::Magical,
                    damage_amp_bp: spike.damage_amp_bp,
                    attack: false,
                    spell: true,
                    striker: None,
                    pierces: false,
                    uphill: false,
                    effect: HitEffect::None,
                    laid: crate::game::Laid::NONE,
                    removal: false,
                    spares: false,
                    riders: crate::game::Riders::NONE,
                    category: crate::game::Category::Plain,
                });
            }

            if spike.traveled >= spike.max_distance {
                self.discard(entity);
            } else {
                self.earth_spike.insert(entity, spike);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Casts Hex (`lion_voodoo`), instantly transforming the target (and AoE enemies with L25 talent).
    pub(crate) fn cast_hex(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        if level >= rules::HEX_DURATION_TICKS.len() || !self.alive(caster) {
            return false;
        }
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|on| self.alive(*on)) else {
            return false;
        };
        if !self.can_see_of(caster, on) || !self.hostile(caster, on) {
            return false;
        }
        let (Some(side), Some(center), Some(kind), Some(def)) = (
            self.team.get(caster).copied(),
            self.pos(on),
            self.kind.get(on).copied(),
            ability_def(AbilityId::HEX),
        ) else {
            return false;
        };
        if !def.targets.takes(kind, false)
            || self
                .stats
                .get(on)
                .is_some_and(|s| s.spell_immune || s.invulnerable)
        {
            return false;
        }
        let range = rules::HEX_RANGE[level];
        if !self.within_reach(caster, on, rules::units(self.reach_of(caster, range))) {
            return false;
        }
        let aoe_radius = self.talented(caster, rules::HEX_RADIUS_VALUE, level).int();
        let victims: Vec<Entity> = if aoe_radius > 0 {
            let reach = self.widened_of(caster, aoe_radius);
            self.entities
                .iter()
                .filter(|&other| {
                    other == on
                        || (self.alive(other)
                            && self.team.get(other).is_some_and(|&t| t != side)
                            && self
                                .kind
                                .get(other)
                                .is_some_and(|&k| kind_def(k).struck_by_area_spells)
                            && !self
                                .stats
                                .get(other)
                                .is_some_and(|s| s.spell_immune || s.invulnerable)
                            && self.pos(other).is_some_and(|p| p.within(center, reach)))
                })
                .collect()
        } else {
            vec![on]
        };

        let duration = rules::HEX_DURATION_TICKS[level];
        for victim in victims {
            self.apply_hex(
                caster,
                victim,
                Inflictor::Ability(AbilityId::HEX),
                EffectId::LION_VOODOO,
                rules::HEX_MOVESPEED,
                duration,
            );
        }
        true
    }

    /// Starts channeling Mana Drain on an enemy or allied unit.
    pub(crate) fn cast_mana_drain(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        if level >= 4 || !self.alive(caster) {
            return false;
        }
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|on| self.alive(*on)) else {
            return false;
        };
        if on == caster || !self.can_see_of(caster, on) {
            return false;
        }
        let (Some(side), Some(target_side), Some(center), Some(kind), Some(def)) = (
            self.team.get(caster).copied(),
            self.team.get(on).copied(),
            self.pos(on),
            self.kind.get(on).copied(),
            ability_def(AbilityId::MANA_DRAIN),
        ) else {
            return false;
        };
        let ally = target_side == side;
        if !def.targets.takes(kind, ally) {
            return false;
        }
        if self
            .stats
            .get(on)
            .is_some_and(|s| s.invulnerable || (!ally && (s.spell_immune || s.hides)))
        {
            return false;
        }
        if !self.within_reach(
            caster,
            on,
            rules::units(self.reach_of(caster, rules::MANA_DRAIN_RANGE)),
        ) {
            return false;
        }

        // Clean up any previous Mana Drain state defensively.
        self.mana_drain_ends(caster, target);

        let mana_per_sec = self
            .talented(caster, rules::MANA_DRAIN_RATE_VALUE, level)
            .int();
        let break_distance = self
            .talented(caster, rules::MANA_DRAIN_BREAK_VALUE, level)
            .int();
        let slow_pct = self
            .talented(caster, rules::MANA_DRAIN_MOVESPEED_VALUE, level)
            .int();
        let extra_targets = self
            .talented(caster, rules::MANA_DRAIN_SHARD_TARGETS_VALUE, level)
            .int()
            .max(0) as usize;
        let shard_mr = self
            .talented(caster, rules::MANA_DRAIN_MAGIC_RESIST_VALUE, level)
            .int();

        let mut targets = vec![on];
        if !ally && extra_targets > 0 {
            let search = rules::units(rules::MANA_DRAIN_SHARD_SEARCH_RADIUS);
            let mut extras: Vec<(bool, bool, i64, Entity)> = self
                .entities
                .iter()
                .filter(|&other| {
                    other != on
                        && self.alive(other)
                        && self.team.get(other).is_some_and(|&t| t != side)
                        && self.can_see_of(caster, other)
                        && self
                            .kind
                            .get(other)
                            .is_some_and(|&k| def.targets.takes(k, false))
                        && !self
                            .stats
                            .get(other)
                            .is_some_and(|s| s.invulnerable || s.spell_immune || s.hides)
                        && self.pos(other).is_some_and(|p| p.within(center, search))
                })
                .map(|other| {
                    let has_mana = self
                        .stats
                        .get(other)
                        .is_some_and(|s| s.max_mana > Fixed::ZERO);
                    let is_hero = self.kind.get(other) == Some(&UnitKind::Hero);
                    let dist_sq = self.pos(other).map_or(i64::MAX, |p| {
                        let dx = i64::from(p.x.to_int()) - i64::from(center.x.to_int());
                        let dy = i64::from(p.y.to_int()) - i64::from(center.y.to_int());
                        dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
                    });
                    // Sort: has_mana true first, is_hero true first, closest first, entity id tiebreak.
                    (!has_mana, !is_hero, dist_sq, other)
                })
                .collect();
            extras.sort_by_key(|&(no_mana, not_hero, dist_sq, e)| (no_mana, not_hero, dist_sq, e));
            for (_, _, _, extra) in extras.into_iter().take(extra_targets) {
                targets.push(extra);
            }
        }

        let with = Some(Inflictor::Ability(AbilityId::MANA_DRAIN));
        for &t in &targets {
            let move_pct = if ally {
                slow_pct * rules::MANA_DRAIN_ALLY_PCT / 100
            } else {
                let empty = self.mana.get(t).is_none_or(|m| m.mana <= Fixed::ZERO);
                slow_pct
                    + if empty {
                        rules::MANA_DRAIN_EMPTY_SLOW_PCT
                    } else {
                        0
                    }
            };
            self.put_modifier(
                t,
                Modifier::new(
                    ModifierKind::ManaDrain { move_pct, ally },
                    Some(caster),
                    with,
                    None,
                ),
            );
            self.refresh_stats_of(t);
        }
        if shard_mr > 0 {
            self.put_modifier(
                caster,
                Modifier::new(
                    ModifierKind::ManaDrainImmunity {
                        magic_resist_pct: shard_mr,
                    },
                    Some(caster),
                    with,
                    None,
                ),
            );
            self.refresh_stats_of(caster);
        }
        self.mana_drain.insert(
            caster,
            ManaDrainState {
                targets,
                ally,
                level: level as u8,
                break_distance,
                mana_per_sec,
                slow_pct,
                ticks_elapsed: 0,
                max_ticks: rules::MANA_DRAIN_DURATION_TICKS,
            },
        );
        true
    }

    /// Runs one tick of an active Mana Drain channel (`false` breaks the channel).
    pub(crate) fn mana_drain_holds(&mut self, caster: Entity, _target: Target) -> bool {
        let Some(mut state) = self.mana_drain.remove(caster) else {
            return false;
        };
        let Some(caster_pos) = self.pos(caster) else {
            self.cleanup_mana_drain_targets(caster, &state.targets, state.ally);
            return false;
        };
        state.ticks_elapsed = state.ticks_elapsed.saturating_add(1);
        let break_reach = rules::units(state.break_distance);

        let mut kept = Vec::with_capacity(state.targets.len());
        let mut dropped = Vec::new();
        for t in state.targets {
            let valid = self.alive(t)
                && self
                    .pos(t)
                    .is_some_and(|p| caster_pos.within(p, break_reach))
                && !self.stats.get(t).is_some_and(|s| {
                    s.invulnerable
                        || (!state.ally && (s.spell_immune || (s.hides && s.true_sight_immune)))
                });
            if valid {
                kept.push(t);
            } else {
                dropped.push(t);
            }
        }
        self.cleanup_mana_drain_targets(caster, &dropped, state.ally);
        state.targets = kept;

        if state.targets.is_empty() || state.ticks_elapsed > state.max_ticks {
            self.mana_drain.insert(caster, state);
            return false;
        }

        if state
            .ticks_elapsed
            .is_multiple_of(rules::MANA_DRAIN_TICK_TICKS)
        {
            let per_pulse = Fixed::from_ratio(
                state.mana_per_sec * rules::MANA_DRAIN_TICK_TICKS as i32,
                rules::TICKS_PER_SECOND as i32,
            );
            let with = Inflictor::Ability(AbilityId::MANA_DRAIN);
            let mut surviving = Vec::with_capacity(state.targets.len());
            for t in state.targets {
                if !state.ally {
                    if self.wears_illusion(t) {
                        self.take_modifier(
                            t,
                            ModifierKind::ManaDrain {
                                move_pct: 0,
                                ally: false,
                            },
                            Some(caster),
                        );
                        self.kill_illusion(caster, t, with);
                        continue;
                    }
                    let drained = if let Some(mp) = self.mana.get_mut(t) {
                        let take = mp.mana.min(per_pulse).max(Fixed::ZERO);
                        mp.mana -= take;
                        take
                    } else {
                        Fixed::ZERO
                    };
                    if drained > Fixed::ZERO
                        && let Some(max_mp) = self.stats.get(caster).map(|s| s.max_mana)
                        && let Some(mp) = self.mana.get_mut(caster)
                    {
                        mp.mana = (mp.mana + drained).min(max_mp);
                    }
                    let empty = self.mana.get(t).is_none_or(|m| m.mana <= Fixed::ZERO);
                    let move_pct = state.slow_pct
                        + if empty {
                            rules::MANA_DRAIN_EMPTY_SLOW_PCT
                        } else {
                            0
                        };
                    self.put_modifier(
                        t,
                        Modifier::new(
                            ModifierKind::ManaDrain {
                                move_pct,
                                ally: false,
                            },
                            Some(caster),
                            Some(with),
                            None,
                        ),
                    );
                    self.refresh_stats_of(t);
                    surviving.push(t);
                } else {
                    let ally_pulse = Fixed::from_ratio(
                        state.mana_per_sec
                            * rules::MANA_DRAIN_TICK_TICKS as i32
                            * rules::MANA_DRAIN_ALLY_PCT,
                        rules::TICKS_PER_SECOND as i32 * 100,
                    );
                    let given = if let Some(mp) = self.mana.get_mut(caster) {
                        let take = mp.mana.min(ally_pulse).max(Fixed::ZERO);
                        mp.mana -= take;
                        take
                    } else {
                        Fixed::ZERO
                    };
                    if given > Fixed::ZERO
                        && let Some(max_mp) = self.stats.get(t).map(|s| s.max_mana)
                        && let Some(mp) = self.mana.get_mut(t)
                    {
                        mp.mana = (mp.mana + given).min(max_mp);
                    }
                    surviving.push(t);
                }
            }
            state.targets = surviving;
        }

        let alive = !state.targets.is_empty();
        self.mana_drain.insert(caster, state);
        alive
    }

    /// Cleans up all Mana Drain tethers and Shard immunity when the channel ends.
    pub(crate) fn mana_drain_ends(&mut self, caster: Entity, _target: Target) {
        if let Some(state) = self.mana_drain.remove(caster) {
            self.cleanup_mana_drain_targets(caster, &state.targets, state.ally);
        }
        self.take_modifier(
            caster,
            ModifierKind::ManaDrainImmunity {
                magic_resist_pct: 0,
            },
            Some(caster),
        );
        self.refresh_stats_of(caster);
    }

    fn cleanup_mana_drain_targets(&mut self, caster: Entity, targets: &[Entity], ally: bool) {
        for &t in targets {
            self.take_modifier(
                t,
                ModifierKind::ManaDrain { move_pct: 0, ally },
                Some(caster),
            );
            if self.alive(t) {
                self.refresh_stats_of(t);
            }
        }
    }

    /// Casts Finger of Death: places 0.25s delay marker on target and grants built-in melee fist
    /// unless alt-cast (`Order::ToggleAuto`) is toggled ON.
    pub(crate) fn cast_finger_of_death(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        if level >= 3 || !self.alive(caster) {
            return false;
        }
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|on| self.alive(*on)) else {
            return false;
        };
        if !self.can_see_of(caster, on) || !self.hostile(caster, on) {
            return false;
        }
        let (Some(kind), Some(def)) = (
            self.kind.get(on).copied(),
            ability_def(AbilityId::FINGER_OF_DEATH),
        ) else {
            return false;
        };
        if !def.targets.takes(kind, false)
            || self
                .stats
                .get(on)
                .is_some_and(|s| s.spell_immune || s.invulnerable)
        {
            return false;
        }
        if !self.within_reach(
            caster,
            on,
            rules::units(self.reach_of(caster, rules::FINGER_RANGE)),
        ) {
            return false;
        }

        let kills = self
            .modifiers
            .get(caster)
            .map_or(0, |m| m.count_of(ModifierKind::finger_kills));
        let base_damage = self
            .talented(caster, rules::FINGER_DAMAGE_VALUE, level)
            .int();
        let per_kill = self
            .talented(caster, rules::FINGER_DAMAGE_PER_KILL_VALUE, level)
            .int();
        let damage = bota_core::finger_of_death_damage(base_damage, kills, per_kill);
        let damage_amp_bp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let splash_radius = self
            .talented(caster, rules::FINGER_SPLASH_RADIUS_VALUE, level)
            .int();
        let with = Some(Inflictor::Ability(AbilityId::FINGER_OF_DEATH));

        self.put_modifier(
            on,
            Modifier::new(
                ModifierKind::FingerOfDeathDelay {
                    damage,
                    damage_amp_bp,
                    splash_radius,
                    grace_ticks: rules::FINGER_GRACE_TICKS,
                },
                Some(caster),
                with,
                Some(rules::FINGER_DELAY_TICKS),
            ),
        );

        // 7.42 built-in melee cleaving fist buff, disabled when alt-cast is toggled ON.
        if !self.ability_auto_cast(caster, AbilityId::FINGER_OF_DEATH) {
            let punch_ticks = self
                .talented(caster, rules::FINGER_PUNCH_DURATION_VALUE, level)
                .secs()
                .ticks();
            let cleave_pct = self
                .talented(caster, rules::FINGER_CLEAVE_PCT_VALUE, level)
                .int()
                .clamp(0, 100) as u8;
            self.put_modifier(
                caster,
                Modifier::new(
                    ModifierKind::FingerPunch {
                        level: level as u8,
                        cleave_pct,
                    },
                    Some(caster),
                    with,
                    Some(punch_ticks),
                ),
            );
            self.refresh_stats_of(caster);
        }
        true
    }

    /// Resolves Finger of Death after its 0.25s delay expires.
    pub(crate) fn resolve_finger_of_death(
        &mut self,
        primary: Entity,
        source: Option<Entity>,
        damage: i32,
        damage_amp_bp: i32,
        splash_radius: i32,
        grace_ticks: u32,
    ) {
        if !self.alive(primary) {
            return;
        }
        let Some(center) = self.pos(primary) else {
            return;
        };
        let caster_side = source
            .and_then(|s| self.team.get(s).copied())
            .or_else(|| self.team.get(primary).map(|t| t.enemy()))
            .unwrap_or(Team::Neutral);
        let with = Some(Inflictor::Ability(AbilityId::FINGER_OF_DEATH));

        let mut struck = Vec::new();
        let primary_dodged = self
            .stats
            .get(primary)
            .is_some_and(|s| s.invulnerable || s.spell_immune || (s.hides && s.true_sight_immune));
        if !primary_dodged {
            struck.push(primary);
        }
        if splash_radius > 0 {
            let reach = source.map_or(rules::units(splash_radius), |s| {
                self.widened_of(s, splash_radius)
            });
            for other in self.entities.iter() {
                if other == primary
                    || !self.alive(other)
                    || self.team.get(other) == Some(&caster_side)
                    || !self
                        .kind
                        .get(other)
                        .is_some_and(|&k| kind_def(k).struck_by_area_spells)
                    || self
                        .stats
                        .get(other)
                        .is_some_and(|s| s.invulnerable || s.spell_immune)
                {
                    continue;
                }
                if self.pos(other).is_some_and(|p| p.within(center, reach)) {
                    struck.push(other);
                }
            }
        }

        for victim in struck {
            if self.is_real_hero(victim) && source.is_some() {
                self.put_modifier(
                    victim,
                    Modifier::new(
                        ModifierKind::FingerOfDeathGrace,
                        source,
                        with,
                        Some(grace_ticks),
                    ),
                );
            }
            self.hits.push_back(Hit {
                proc: None,
                blockable_source_team: None,
                source,
                inflictor: with,
                target: victim,
                amount: damage,
                kind: DamageKind::Magical,
                damage_amp_bp,
                attack: false,
                spell: true,
                striker: None,
                pierces: false,
                uphill: false,
                effect: HitEffect::None,
                laid: crate::game::Laid::NONE,
                removal: false,
                spares: false,
                riders: crate::game::Riders::NONE,
                category: crate::game::Category::Plain,
            });
        }
    }

    /// Updates Lion's Finger of Death kill stacks and To Hell and Back innate on hero death.
    pub(crate) fn on_hero_death_lion(
        &mut self,
        fallen: Entity,
        credited_hero: Option<Entity>,
        killer: Option<Entity>,
        assists_mask: u16,
    ) {
        if !self.is_real_hero(fallen) {
            return;
        }
        let Some(fallen_side) = self.team.get(fallen).copied() else {
            return;
        };
        let fallen_slot = self.seat_of(fallen).map(|idx| self.seats[idx].slot);

        // 1. Finger of Death kill counter: grace debuff OR killed by Lion's empowered melee fist.
        let mut stack_earners: Vec<Entity> = Vec::new();
        if let Some(mods) = self.modifiers.get(fallen) {
            for held in mods.active() {
                if held.kind == ModifierKind::FingerOfDeathGrace
                    && let Some(src) = held.source
                    && self.entities.contains(src)
                    && self.team.get(src).is_some_and(|&t| t != fallen_side)
                    && !stack_earners.contains(&src)
                {
                    stack_earners.push(src);
                }
            }
        }
        if let Some(k) = killer
            && self.entities.contains(k)
            && self.team.get(k).is_some_and(|&t| t != fallen_side)
            && self.modifiers.get(k).is_some_and(|mods| {
                mods.active()
                    .any(|h| matches!(h.kind, ModifierKind::FingerPunch { .. }))
            })
            && !stack_earners.contains(&k)
        {
            stack_earners.push(k);
        }
        for earner in stack_earners {
            let prev = self
                .modifiers
                .get(earner)
                .map_or(0, |m| m.count_of(ModifierKind::finger_kills));
            self.put_modifier(
                earner,
                Modifier::new(
                    ModifierKind::FingerOfDeathKillCounter {
                        count: prev.saturating_add(1),
                    },
                    Some(earner),
                    Some(Inflictor::Ability(AbilityId::FINGER_OF_DEATH)),
                    None,
                ),
            );
            if self.alive(earner) {
                self.refresh_stats_of(earner);
            }
        }

        // 2. To Hell and Back innate: clear Back From Hell on kill/assist, grant To Hell while victim is dead.
        let lion_seats: Vec<(Entity, SlotId)> = self
            .seats
            .iter()
            .filter_map(|seat| {
                if seat.hero == HeroId::LION
                    && seat.team != fallen_side
                    && let Some(unit) = seat.unit
                    && self.alive(unit)
                {
                    Some((unit, seat.slot))
                } else {
                    None
                }
            })
            .collect();

        for (lion, lion_slot) in lion_seats {
            let assisted =
                lion_slot.0 < 16 && (assists_mask & (1u16 << u32::from(lion_slot.0))) != 0;
            let participated = credited_hero == Some(lion) || assisted;
            if !participated {
                continue;
            }
            self.take_modifier(
                lion,
                ModifierKind::ToHellAndBackRespawnBuff { spell_amp_pct: 0 },
                Some(lion),
            );
            if !self.broken(lion)
                && let Some(victim_slot) = fallen_slot
            {
                let mut victims = self.to_hell_victims.remove(lion).unwrap_or_default();
                if !victims.dead_seats.contains(&victim_slot) {
                    victims.dead_seats.push(victim_slot);
                }
                self.to_hell_victims.insert(lion, victims);
                self.put_modifier(
                    lion,
                    Modifier::new(
                        ModifierKind::ToHellAndBackBuff {
                            debuff_amp_pct: rules::TO_HELL_DEBUFF_AMP_PCT,
                        },
                        Some(lion),
                        Some(Inflictor::Ability(AbilityId::TO_HELL_AND_BACK)),
                        None,
                    ),
                );
            }
            self.refresh_stats_of(lion);
        }
    }

    /// Updates Lion's To Hell and Back innate when any hero respawns or resurrects via Aegis.
    pub(crate) fn on_hero_respawn_lion(&mut self, respawned_index: usize) {
        let Some(respawned_seat) = self.seats.get(respawned_index) else {
            return;
        };
        let respawned_slot = respawned_seat.slot;
        let is_lion = respawned_seat.hero == HeroId::LION;
        let respawned_unit = respawned_seat.unit;

        // Expire To Hell on any Lion whose tracked dead victims have all respawned.
        let tracked_lions: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| self.to_hell_victims.contains(e))
            .collect();
        for lion in tracked_lions {
            let Some(mut victims) = self.to_hell_victims.remove(lion) else {
                continue;
            };
            victims.dead_seats.retain(|&s| s != respawned_slot);
            if victims.dead_seats.is_empty() {
                self.take_modifier(
                    lion,
                    ModifierKind::ToHellAndBackBuff { debuff_amp_pct: 0 },
                    Some(lion),
                );
                if self.alive(lion) {
                    self.refresh_stats_of(lion);
                }
            } else {
                self.to_hell_victims.insert(lion, victims);
            }
        }

        // Back From Hell: grant +15% spell amp for 90s when Lion respawns or resurrects via Aegis.
        if is_lion
            && let Some(lion) = respawned_unit
            && self.alive(lion)
        {
            self.put_modifier(
                lion,
                Modifier::new(
                    ModifierKind::ToHellAndBackRespawnBuff {
                        spell_amp_pct: rules::TO_HELL_SPELL_AMP_PCT,
                    },
                    Some(lion),
                    Some(Inflictor::Ability(AbilityId::TO_HELL_AND_BACK)),
                    Some(rules::TO_HELL_RESPAWN_TICKS),
                ),
            );
            self.refresh_stats_of(lion);
        }
    }
}

/// Deterministic integer square root for non-negative `i64`.
fn isqrt_i64(n: i64) -> i64 {
    if n <= 0 {
        return 0;
    }
    let u = n as u64;
    let mut x = (u as f64).sqrt() as u64;
    while x.saturating_mul(x) > u {
        x -= 1;
    }
    while (x + 1).saturating_mul(x + 1) <= u {
        x += 1;
    }
    x as i64
}

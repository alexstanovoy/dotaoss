//! Venomancer (`npc_dota_hero_venomancer`) abilities: Venomous Gale, Snakebite,
//! Plague Ward, Poison Sting (innate), and Noxious Plague.

use bota_core::heroes::venomancer::PLAGUE_WARD_UNIT;
use bota_core::{
    GoldRange, ModFlags, ModifierKind as Mk, clamp_to_map, isqrt64, per_tick, point_ahead, rules,
    segment_distance_squared,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind,
    Vec2,
};

use crate::engine::Entity;
use crate::game::{
    Bounty, MAX_GALE_HITS, MAX_NOXIOUS_PLAGUES, MAX_PLAGUE_WARDS_PER_OWNER, MAX_VENOMOUS_GALES,
    PlagueSpread, RemovalReason, StatBonus, TrackingProjectile, VenomousGaleWave, World,
};
use bota_core::heroes::venomancer::data::{
    VENOMANCER_NOXIOUS_PLAGUE_V as NOXIOUS_PLAGUE_V, VENOMANCER_PLAGUE_WARD_V as PLAGUE_WARD_V,
    VENOMANCER_POISON_STING_V as POISON_STING_V, VENOMANCER_SNAKEBITE_V as SNAKEBITE_V,
    VENOMANCER_VENOMOUS_GALE_V as VENOMOUS_GALE_V,
};

impl World {
    /// Q — Venomous Gale: linear skillshot dealing strike damage + slow + 3s Magical DoT.
    /// Shard adds +200 range, +300 speed, and spawns 2 Plague Wards on enemy hero hits.
    pub(crate) fn cast_venomous_gale(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::VENOMOUS_GALE, target, None)
        else {
            return false;
        };
        let raw_dir = to - from;
        let dir = if raw_dir.length_squared() > 0 {
            raw_dir
        } else {
            let facing = self
                .transform
                .get(caster)
                .map_or(Angle::default(), |t| t.facing);
            point_ahead(Vec2::ZERO, facing, Fixed::ONE)
        };
        let range = self.reach_of(
            caster,
            self.lv_int(caster, &VENOMOUS_GALE_V.ability_cast_range, level),
        );
        let speed = self.lv_int(caster, &VENOMOUS_GALE_V.speed, level).max(1);
        let radius = self.lv_int(caster, &VENOMOUS_GALE_V.radius, level);
        let strike_damage = self.lv_int(caster, &VENOMOUS_GALE_V.strike_damage, level);
        let tick_damage = self.lv_int(caster, &VENOMOUS_GALE_V.tick_damage, level);
        let tick_interval = self
            .lv_ticks(caster, &VENOMOUS_GALE_V.tick_interval, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let slow_pct = self
            .lv_int(caster, &VENOMOUS_GALE_V.movement_slow, level)
            .clamp(-100, 0) as i16;
        let duration = self
            .lv_ticks(caster, &VENOMOUS_GALE_V.duration, level)
            .max(1);
        let create_wards = if self.lv_int(caster, &VENOMOUS_GALE_V.create_wards, level) > 0 {
            self.lv_int(caster, &VENOMOUS_GALE_V.num_created_wards_tooltip, level)
                .clamp(0, 8) as u8
        } else {
            0
        };
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        if self.venomancer.gales.len() >= MAX_VENOMOUS_GALES {
            self.venomancer.gales.remove(0);
        }
        self.venomancer.gales.push(VenomousGaleWave {
            owner: caster,
            team: side,
            level: level as u8,
            pos: from,
            dir,
            speed_per_tick: per_tick(rules::units(speed)),
            distance_left: rules::units(range.max(1)),
            radius,
            strike_damage,
            tick_damage,
            tick_interval,
            slow_pct,
            duration,
            create_wards,
            damage_amp_bp: amp,
            hit: Vec::new(),
        });
        true
    }

    /// W — Snakebite: unit-target Magical strike + 0.5s periodic Magical DoT over 6s.
    /// L20 talent makes Snakebite undispellable.
    pub(crate) fn cast_snakebite(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::SNAKEBITE, target, None, false) else {
            return false;
        };
        let on = uc.target;
        let reflecting = self.item_wave_c.reflecting;
        if !self.resolve_unit_spell_target(caster, on, Ab::SNAKEBITE, reflecting) {
            return true;
        }
        let base_dmg = self.lv_int(caster, &SNAKEBITE_V.base_damage, level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        if base_dmg > 0 {
            self.push_spell_hit(Some(caster), Ab::SNAKEBITE, on, base_dmg, Dk::Magical, amp);
        }
        let dur = self.lv_ticks(caster, &SNAKEBITE_V.duration, level).max(1);
        let interval = self
            .lv_ticks(caster, &SNAKEBITE_V.damage_interval, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let dps = self.lv_int(caster, &SNAKEBITE_V.tick_damage, level);
        let beat_dmg = (i64::from(dps) * i64::from(interval) / i64::from(rules::TICKS_PER_SECOND))
            .max(0) as i32;
        let undispellable = self.lv_int(caster, &SNAKEBITE_V.undispellable, level) > 0;
        if self.alive(on) {
            self.apply_ability_stat_mod(
                on,
                Mk::Periodic {
                    effect: Ef::VENOMANCER_SNAKEBITE,

                    interval_ticks: interval,
                    amount: beat_dmg,
                    kind: Dk::Magical,
                    is_heal: false,
                    lethal: true,
                    delta: bota_core::PeriodicStats::ZERO,
                    flags: ModFlags::UNDISPELLABLE.when(undispellable),
                    since: self.tick,
                },
                Some(caster),
                Ab::SNAKEBITE,
                Some(dur),
            );
        }
        true
    }

    /// E — Plague Ward: summons an immobile, magic-immune ward that inherits Poison Sting at 50%.
    pub(crate) fn cast_plague_ward(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((_, to, _)) = self.validate_point_cast(caster, Ab::PLAGUE_WARD, target, None)
        else {
            return false;
        };
        let dur = self.lv_ticks(caster, &PLAGUE_WARD_V.duration, level).max(1);
        self.spawn_plague_ward(caster, clamp_to_map(to), level, dur);
        true
    }

    pub(crate) fn spawn_plague_ward(
        &mut self,
        owner: Entity,
        spot: Vec2,
        level: usize,
        duration_ticks: u32,
    ) -> Entity {
        let max_hp = self
            .lv_int(owner, &PLAGUE_WARD_V.ward_max_health, level)
            .max(1);
        let dmg = self
            .lv_int(owner, &PLAGUE_WARD_V.ward_base_damage, level)
            .max(1);
        let gold_min = self
            .lv_int(owner, &PLAGUE_WARD_V.ward_gold_bounty_min, level)
            .max(0);
        let gold_max = self
            .lv_int(owner, &PLAGUE_WARD_V.ward_gold_bounty_max, level)
            .max(gold_min);

        let ward = self.spawn_summon_with(
            owner,
            Ab::PLAGUE_WARD,
            &PLAGUE_WARD_UNIT,
            spot,
            duration_ticks,
            None,
            MAX_PLAGUE_WARDS_PER_OWNER,
            super::spawn::SummonSpec {
                initial_intent: super::spawn::SummonIntent::NearbyEnemy,
                ..Default::default()
            },
        );
        self.stat_bonus.insert(
            ward,
            StatBonus {
                max_hp: max_hp - PLAGUE_WARD_UNIT.max_hp,
                damage: dmg - PLAGUE_WARD_UNIT.damage,
                ..Default::default()
            },
        );
        self.bounty.insert(
            ward,
            Bounty {
                gold: GoldRange {
                    min: gold_min,
                    max: gold_max,
                },
                bonus: 0,
                team: 0,
                xp: PLAGUE_WARD_UNIT.bounty_xp,
            },
        );
        let magic_immune = self.lv_int(owner, &PLAGUE_WARD_V.magic_immune, level) > 0;
        let flags = if magic_immune {
            ModFlags::DEBUFF_IMMUNE
        } else {
            ModFlags::NONE
        };
        self.apply_ability_stat_mod(
            ward,
            Mk::state(Ef::VENOMANCER_PLAGUE_WARD, flags),
            Some(owner),
            Ab::PLAGUE_WARD,
            None,
        );
        self.fill_pools(ward);
        ward
    }

    /// Innate — Poison Sting: attacks by a carrier of `POISON_STING` (100% potency) or its
    /// Plague Wards (`poison_sting_potency`%, 50%) apply slow, Magical DoT, and
    /// L10 HP regen reduction. Respects Break.
    pub(crate) fn on_attack_landed_venomancer(&mut self, by: Entity, on: Entity) {
        if self.alive(by) && !self.is_spell_blocked(by, false) {
            let snakebite_caster = self.modifiers.get(by).and_then(|mods| {
                mods.active().find_map(|held| {
                    (held.kind.effect_id() == Ef::VENOMANCER_SNAKEBITE)
                        .then_some(held.source)
                        .flatten()
                })
            });
            if let Some(caster) = snakebite_caster {
                let level =
                    usize::from(self.carried_level(caster, Ab::SNAKEBITE).saturating_sub(1)).min(3);
                let base_dmg = self.lv_int(caster, &SNAKEBITE_V.base_damage, level);
                if base_dmg > 0 {
                    let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
                    self.push_spell_hit(
                        Some(caster),
                        Ab::SNAKEBITE,
                        by,
                        base_dmg,
                        Dk::Magical,
                        amp,
                    );
                }
            }
        }
        if !self.alive(on)
            || self.structure(on)
            || self.kind.get(on) == Some(&UnitKind::Ward)
            || self.is_spell_blocked(on, false)
        {
            return;
        }
        let (owner, from_ward) = if let Some(summon) = self
            .timed_summons
            .iter()
            .find(|s| s.entity == by && s.ability == Ab::PLAGUE_WARD)
        {
            (summon.owner, true)
        } else {
            (by, false)
        };
        if !self.entities.contains(owner)
            || self.wears_illusion(by)
            || self.carried_level(owner, Ab::POISON_STING) == 0
            || (!from_ward && self.broken(owner))
        {
            return;
        }
        let potency = if from_ward {
            self.lv_int(owner, &PLAGUE_WARD_V.poison_sting_potency, 0)
                .clamp(0, 100)
        } else {
            100
        };
        let dur = self.lv_ticks(owner, &POISON_STING_V.duration, 0).max(1);
        let raw_dps = self.lv_int(owner, &POISON_STING_V.damage, 0);
        let dps = (i64::from(raw_dps) * i64::from(potency) / 100) as i32;
        let raw_slow = self.lv_int(owner, &POISON_STING_V.movement_speed, 0);
        let slow = ((i64::from(raw_slow) * i64::from(potency) / 100).clamp(0, 100)) as i16;
        let raw_regen = self.lv_int(owner, &POISON_STING_V.hp_regen_reduction, 0);
        let regen_cut = ((i64::from(raw_regen) * i64::from(potency) / 100).clamp(0, 100)) as i16;

        let effect = if from_ward {
            Ef::VENOMANCER_POISON_STING_WARD
        } else {
            Ef::VENOMANCER_POISON_STING
        };
        self.apply_ability_stat_mod(
            on,
            Mk::Periodic {
                effect,
                interval_ticks: rules::TICKS_PER_SECOND as u16,
                amount: dps,
                kind: Dk::Magical,
                is_heal: false,
                lethal: !from_ward,
                delta: bota_core::PeriodicStats {
                    move_speed_pct: -slow,
                    heal_amp_pct: -regen_cut,
                    ..bota_core::PeriodicStats::ZERO
                },
                flags: ModFlags::NONE,
                since: self.tick,
            },
            Some(owner),
            Ab::POISON_STING,
            Some(dur),
        );
    }

    /// R — Noxious Plague: launches a homing projectile that deals impact damage and infects
    /// the target with a max-HP% DoT and slow aura that spreads on expiry or death.
    pub(crate) fn cast_noxious_plague(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::NOXIOUS_PLAGUE, target, None, false)
        else {
            return false;
        };
        let speed = self
            .lv_int(caster, &NOXIOUS_PLAGUE_V.projectile_speed, level)
            .max(1);
        let impact_dmg = self.lv_int(caster, &NOXIOUS_PLAGUE_V.impact_damage, level);
        self.spawn_spell_projectile(
            caster,
            uc.target,
            Ab::NOXIOUS_PLAGUE,
            speed,
            false,
            impact_dmg,
            Dk::Magical,
            0,
            None,
            level as u32,
            0,
            true,
            true,
        );
        true
    }

    /// Resolves Noxious Plague projectile arrival (after Linken's/Lotus handling in `tracking.rs`).
    pub(crate) fn noxious_plague_impact(&mut self, proj: TrackingProjectile) {
        let caster = proj.owner;
        let victim = proj.target;
        if !self.alive(victim)
            || self
                .stats
                .get(victim)
                .is_some_and(|s| s.invulnerable || s.out_of_world)
        {
            return;
        }
        let lvl = match proj.payload {
            crate::game::TrackingPayload::SpellHit { modifier_ticks, .. } => {
                (modifier_ticks as usize).min(2)
            }
            _ => usize::from(self.carried_level(caster, Ab::NOXIOUS_PLAGUE).max(1) - 1),
        };
        let impact_dmg = self.lv_int(caster, &NOXIOUS_PLAGUE_V.impact_damage, lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        if impact_dmg > 0 {
            let mut hit = crate::game::Hit::spell(
                Some(caster),
                Some(Inflictor::Ability(Ab::NOXIOUS_PLAGUE)),
                victim,
                impact_dmg,
                Dk::Magical,
                amp,
            );
            hit.spares = true;
            self.hits.push_back(hit);
        }
        let data = &NOXIOUS_PLAGUE_V;
        let duration = self.lv_ticks(caster, &data.debuff_duration, lvl).max(1);
        let interval_ticks = self
            .lv_ticks(caster, &data.damage_tick_rate, lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let reduce_pct = self
            .lv_int(caster, &data.impact_damage_reduce, lvl)
            .clamp(0, 100);
        self.infect_noxious_plague(PlagueSpread {
            owner: caster,
            victim,
            duration,
            radius: self.lv_aoe(caster, &data.debuff_radius, lvl),
            spreads_left: self.lv_int(caster, &data.spread_count, lvl).clamp(0, 8) as u8,
            impact_damage: (i64::from(impact_dmg) * i64::from(100 - reduce_pct) / 100) as i32,
            damage_amp_bp: amp,
            dot: Mk::Periodic {
                effect: Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY,
                interval_ticks,
                amount: self.lv_int(caster, &data.damage_per_second, lvl),
                kind: Dk::Magical,
                is_heal: false,
                lethal: false,
                delta: bota_core::PeriodicStats {
                    move_speed_pct: -self.lv_int(caster, &data.movement_slow, lvl).clamp(0, 100)
                        as i16,
                    magic_resist_pct: -self.lv_int(caster, &data.mres_reduce, lvl).clamp(0, 100)
                        as i16,
                    ..bota_core::PeriodicStats::ZERO
                },
                flags: ModFlags::UNDISPELLABLE,
                since: self.tick,
            },
            infected: vec![victim],
        });
    }

    fn infect_noxious_plague(&mut self, mut spread: PlagueSpread) {
        let PlagueSpread { owner, victim, .. } = spread;
        let existing_remaining = self.modifiers.get(victim).and_then(|mods| {
            mods.active()
                .find(|held| {
                    matches!(
                        held.kind.effect_id(),
                        Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY
                            | Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS
                    )
                })
                .and_then(|held| held.ticks_left)
        });
        let duration = existing_remaining.unwrap_or(spread.duration).max(1);
        spread.duration = duration;
        self.venomancer.plagues.retain(|p| p.victim != victim);
        self.remove_modifiers_where(victim, RemovalReason::Replaced, |held| {
            held.kind.effect_id() == Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS
        });
        if self.venomancer.plagues.len() >= MAX_NOXIOUS_PLAGUES {
            let oldest = &self.venomancer.plagues[0];
            self.remove_modifiers_where(oldest.victim, RemovalReason::Replaced, |held| {
                held.kind.effect_id() == Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS
            });
        }
        if let Mk::Periodic { ref mut since, .. } = spread.dot {
            *since = self.tick;
        }
        let ctx = super::modifiers::ApplyCtx::fixed(victim);
        let inflictor = Some(Inflictor::Ability(Ab::NOXIOUS_PLAGUE));
        let dot = crate::game::Modifier::new(spread.dot, Some(owner), inflictor, Some(duration));
        self.apply_modifier(ctx, dot);
        self.apply_modifier(
            ctx,
            crate::game::Modifier::new(
                Mk::state(Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS, ModFlags::NONE),
                Some(owner),
                inflictor,
                Some(duration),
            ),
        );
        self.ensure_stats(victim);
        self.fire_periodic_beat(victim, &dot);
        self.venomancer.plagues.push(spread);
    }

    pub(crate) fn tick_venomous_gales(&mut self) {
        if self.venomancer.gales.is_empty() {
            return;
        }
        let waves = std::mem::take(&mut self.venomancer.gales);
        let mut kept = Vec::with_capacity(waves.len());
        for mut wave in waves {
            if wave.distance_left <= Fixed::ZERO || wave.speed_per_tick <= Fixed::ZERO {
                continue;
            }
            let prev = wave.pos;
            let step = wave
                .speed_per_tick
                .max(Fixed::EPSILON)
                .min(wave.distance_left);
            let next = advance_dir(prev, wave.dir, step);
            wave.pos = next;
            wave.distance_left = (wave.distance_left - step).max(Fixed::ZERO);

            let reach = self.widened_of(wave.owner, wave.radius);
            let candidates = self.take_entity_snapshot();
            for other in candidates.iter().copied() {
                if wave.hit.len() >= MAX_GALE_HITS {
                    break;
                }
                if wave.hit.contains(&other) || !self.valid_area_enemy(wave.team, other, true) {
                    continue;
                }
                let Some(vpos) = self.pos(other) else {
                    continue;
                };
                let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
                let hits = vpos.within(next, reach + hull)
                    || vpos.within(prev, reach + hull)
                    || segment_distance_squared(vpos, prev, next) <= (reach + hull).squared_raw();
                if !hits {
                    continue;
                }
                wave.hit.push(other);
                if wave.strike_damage > 0 {
                    self.push_spell_hit(
                        Some(wave.owner),
                        Ab::VENOMOUS_GALE,
                        other,
                        wave.strike_damage,
                        Dk::Magical,
                        wave.damage_amp_bp,
                    );
                }
                if self.alive(other) {
                    self.apply_ability_mod(
                        other,
                        Mk::Periodic {
                            effect: Ef::VENOMANCER_VENOMOUS_GALE,
                            interval_ticks: wave.tick_interval,
                            amount: wave.tick_damage,
                            kind: Dk::Magical,
                            is_heal: false,
                            lethal: true,
                            delta: bota_core::PeriodicStats {
                                move_speed_pct: wave.slow_pct,
                                ..bota_core::PeriodicStats::ZERO
                            },
                            flags: ModFlags::NONE,
                            since: self.tick,
                        },
                        Some(wave.owner),
                        Ab::VENOMOUS_GALE,
                        Some(wave.duration),
                    );
                    self.ensure_stats(other);
                }
                if wave.create_wards > 0
                    && self.is_hero(other)
                    && self.entities.contains(wave.owner)
                {
                    let ward_lvl =
                        usize::from(self.carried_level(wave.owner, Ab::PLAGUE_WARD).max(1) - 1);
                    let ward_dur = self
                        .lv_ticks(wave.owner, &PLAGUE_WARD_V.duration, ward_lvl)
                        .max(1);
                    for i in 0..wave.create_wards {
                        let brads = ((u32::from(i)) * 65_536 / u32::from(wave.create_wards)) as u16;
                        let spot =
                            clamp_to_map(point_ahead(vpos, Angle { brads }, rules::units(80)));
                        self.spawn_plague_ward(wave.owner, spot, ward_lvl, ward_dur);
                    }
                }
            }
            self.recycle_entity_snapshot(candidates);
            if wave.distance_left > Fixed::ZERO {
                kept.push(wave);
            }
        }
        self.venomancer.gales = kept;
    }

    pub(super) fn on_noxious_plague_removed(
        &mut self,
        host: Entity,
        caster: Entity,
        reason: RemovalReason,
    ) {
        let plagues = &mut self.venomancer.plagues;
        let Some(index) = plagues
            .iter()
            .position(|spread| spread.victim == host && spread.owner == caster)
        else {
            return;
        };
        let mut spread = plagues.remove(index);
        if spread.spreads_left == 0
            || !matches!(
                reason,
                RemovalReason::Expired | RemovalReason::Dispelled | RemovalReason::Death
            )
        {
            return;
        }
        let Some(center) = self.pos(host) else {
            return;
        };
        let carried: Vec<_> = self
            .modifiers
            .get(host)
            .into_iter()
            .flat_map(|mods| mods.active())
            .filter(|held| {
                held.source == Some(caster)
                    && matches!(
                        held.kind.effect_id(),
                        Ef::VENOMANCER_SNAKEBITE
                            | Ef::VENOMANCER_VENOMOUS_GALE
                            | Ef::VENOMANCER_POISON_STING
                            | Ef::VENOMANCER_POISON_STING_WARD
                    )
            })
            .copied()
            .collect();
        let mut targets = self.enemy_area_targets(
            caster,
            center,
            crate::game::Radius::aoe(spread.radius),
            true,
        );
        targets.retain(|enemy| !spread.infected.contains(enemy));
        spread.infected.extend(targets.iter().copied());
        spread.spreads_left -= 1;
        let deals_impact = self.is_hero(host) && spread.impact_damage > 0;
        for enemy in targets {
            if deals_impact {
                let mut hit = crate::game::Hit::spell(
                    Some(caster),
                    Some(Inflictor::Ability(Ab::NOXIOUS_PLAGUE)),
                    enemy,
                    spread.impact_damage,
                    Dk::Magical,
                    spread.damage_amp_bp,
                );
                hit.spares = true;
                self.hits.push_back(hit);
            }
            for mut debuff in carried.iter().copied() {
                if let Mk::Periodic { ref mut since, .. } = debuff.kind {
                    *since = self.tick;
                }
                if let Some(full) = debuff.ticks_total {
                    debuff.ticks_left = Some(full);
                }
                self.apply_modifier(super::modifiers::ApplyCtx::fixed(enemy), debuff);
            }
            self.infect_noxious_plague(PlagueSpread {
                victim: enemy,
                ..spread.clone()
            });
        }
    }
}

fn advance_dir(pos: Vec2, dir: Vec2, step: Fixed) -> Vec2 {
    let dx = i64::from(dir.x.raw);
    let dy = i64::from(dir.y.raw);
    let len = isqrt64(dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)));
    if len <= 0 {
        return Vec2 {
            x: pos.x + step,
            y: pos.y,
        };
    }
    let sx = (i128::from(dx) * i128::from(step.raw) / i128::from(len))
        .clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32;
    let sy = (i128::from(dy) * i128::from(step.raw) / i128::from(len))
        .clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32;
    Vec2 {
        x: Fixed {
            raw: pos.x.raw.saturating_add(sx),
        },
        y: Fixed {
            raw: pos.y.raw.saturating_add(sy),
        },
    }
}

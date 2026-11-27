//! Venomancer (`npc_dota_hero_venomancer`) abilities: Venomous Gale, Snakebite,
//! Plague Ward, Poison Sting (innate), and Noxious Plague.

use bota_core::heroes::venomancer::{
    NOXIOUS_PLAGUE_DATA, PLAGUE_WARD_DATA, PLAGUE_WARD_UNIT, POISON_STING_DATA, SNAKEBITE_DATA,
    VENOMOUS_GALE_DATA,
};
use bota_core::{
    Dispel as CoreDispel, GoldRange, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map,
    isqrt64, per_tick, point_ahead, rules, segment_distance_squared,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Target, UnitKind, Vec2,
};

use crate::engine::Entity;
use crate::game::{
    Bounty, GaleSlowTrack, MAX_GALE_HITS, MAX_NOXIOUS_PLAGUES, MAX_PLAGUE_WARDS_PER_OWNER,
    MAX_VENOMOUS_GALES, NoxiousPlagueHost, RemovalReason, StatBonus, TrackingProjectile,
    VenomousGaleWave, World,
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
            self.ab_int(caster, VENOMOUS_GALE_DATA, "AbilityCastRange", level),
        );
        let speed = self
            .ab_int(caster, VENOMOUS_GALE_DATA, "speed", level)
            .max(1);
        let radius = self.ab_int(caster, VENOMOUS_GALE_DATA, "radius", level);
        let strike_damage = self.ab_int(caster, VENOMOUS_GALE_DATA, "strike_damage", level);
        let tick_damage = self.ab_int(caster, VENOMOUS_GALE_DATA, "tick_damage", level);
        let tick_interval = self
            .ab_ticks(caster, VENOMOUS_GALE_DATA, "tick_interval", level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let slow_pct = self
            .ab_int(caster, VENOMOUS_GALE_DATA, "movement_slow", level)
            .clamp(-100, 0) as i16;
        let duration = self
            .ab_ticks(caster, VENOMOUS_GALE_DATA, "duration", level)
            .max(1);
        let create_wards = if self.ab_int(caster, VENOMOUS_GALE_DATA, "create_wards", level) > 0 {
            self.ab_int(
                caster,
                VENOMOUS_GALE_DATA,
                "num_created_wards_tooltip",
                level,
            )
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
        let base_dmg = self.ab_int(caster, SNAKEBITE_DATA, "base_damage", level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        if base_dmg > 0 {
            self.push_spell_hit(Some(caster), Ab::SNAKEBITE, on, base_dmg, Dk::Magical, amp);
        }
        let dur = self
            .ab_ticks(caster, SNAKEBITE_DATA, "duration", level)
            .max(1);
        let interval = self
            .ab_ticks(caster, SNAKEBITE_DATA, "damage_interval", level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let dps = self.ab_int(caster, SNAKEBITE_DATA, "tick_damage", level);
        let beat_dmg = (i64::from(dps) * i64::from(interval) / i64::from(rules::TICKS_PER_SECOND))
            .max(0) as i32;
        let undispellable = self.ab_int(caster, SNAKEBITE_DATA, "undispellable", level) > 0;
        let dispel = if undispellable {
            CoreDispel::No
        } else {
            CoreDispel::Basic
        };
        if self.alive(on) {
            self.apply_ability_mod(
                on,
                Mk::Periodic {
                    effect: Ef::VENOMANCER_SNAKEBITE,
                    dispel,
                    interval_ticks: interval,
                    amount: beat_dmg,
                    kind: Dk::Magical,
                    is_heal: false,
                    lethal: true,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                    since: self.tick,
                },
                Some(caster),
                Ab::SNAKEBITE,
                Some(dur),
            );
            self.refresh_stats_of(on);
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
        let dur = self
            .ab_ticks(caster, PLAGUE_WARD_DATA, "duration", level)
            .max(1);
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
            .ab_int(owner, PLAGUE_WARD_DATA, "ward_max_health", level)
            .max(1);
        let dmg = self
            .ab_int(owner, PLAGUE_WARD_DATA, "ward_base_damage", level)
            .max(1);
        let gold_min = self
            .ab_int(owner, PLAGUE_WARD_DATA, "ward_gold_bounty_min", level)
            .max(0);
        let gold_max = self
            .ab_int(owner, PLAGUE_WARD_DATA, "ward_gold_bounty_max", level)
            .max(gold_min);

        let ward = self.spawn_timed_summon(
            owner,
            Ab::PLAGUE_WARD,
            &PLAGUE_WARD_UNIT,
            spot,
            duration_ticks,
            None,
            MAX_PLAGUE_WARDS_PER_OWNER,
        );
        self.stat_bonus.insert(
            ward,
            StatBonus {
                max_hp: max_hp - PLAGUE_WARD_UNIT.max_hp,
                damage: dmg - PLAGUE_WARD_UNIT.damage,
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
        let magic_immune = self.ab_int(owner, PLAGUE_WARD_DATA, "magic_immune", level) > 0;
        let flags = if magic_immune {
            ModFlags::DEBUFF_IMMUNE
        } else {
            ModFlags::NONE
        };
        self.apply_ability_mod(
            ward,
            Mk::StatMod {
                effect: Ef::VENOMANCER_PLAGUE_WARD,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags,
            },
            Some(owner),
            Ab::PLAGUE_WARD,
            None,
        );
        self.refresh_stats_of(ward);
        self.fill_pools(ward);
        ward
    }

    /// Innate — Poison Sting: attacks by a carrier of `POISON_STING` (100% potency) or its
    /// Plague Wards (`poison_sting_potency`%, 50%) apply slow, non-lethal Magical DoT, and
    /// L10 HP regen reduction. Respects Break.
    pub(crate) fn on_attack_landed_venomancer(&mut self, by: Entity, on: Entity) {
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
            self.ab_int(owner, PLAGUE_WARD_DATA, "poison_sting_potency", 0)
                .clamp(0, 100)
        } else {
            100
        };
        let dur = self
            .ab_ticks(owner, POISON_STING_DATA, "duration", 0)
            .max(1);
        let raw_dps = self.ab_int(owner, POISON_STING_DATA, "damage", 0);
        let dps = (i64::from(raw_dps) * i64::from(potency) / 100) as i32;
        let raw_slow = self.ab_int(owner, POISON_STING_DATA, "movement_speed", 0);
        let slow = ((i64::from(raw_slow) * i64::from(potency) / 100).clamp(0, 100)) as i16;
        let raw_regen = self.ab_int(owner, POISON_STING_DATA, "hp_regen_reduction", 0);
        let regen_cut = ((i64::from(raw_regen) * i64::from(potency) / 100).clamp(0, 100)) as i16;

        let effect = if from_ward {
            if self.has_effect(on, Ef::VENOMANCER_POISON_STING) {
                return;
            }
            Ef::VENOMANCER_POISON_STING_WARD
        } else {
            self.remove_modifiers_where(on, RemovalReason::Replaced, |h| {
                h.kind.effect_id() == Ef::VENOMANCER_POISON_STING_WARD
            });
            Ef::VENOMANCER_POISON_STING
        };

        self.apply_ability_mod(
            on,
            Mk::Periodic {
                effect,
                dispel: CoreDispel::Basic,
                interval_ticks: rules::TICKS_PER_SECOND as u16,
                amount: dps,
                kind: Dk::Magical,
                is_heal: false,
                lethal: false,
                delta: StatDelta {
                    move_speed_pct: -slow,
                    heal_amp_pct: -regen_cut,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                since: self.tick,
            },
            Some(owner),
            Ab::POISON_STING,
            Some(dur),
        );
        self.refresh_stats_of(on);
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
            .ab_int(caster, NOXIOUS_PLAGUE_DATA, "projectile_speed", level)
            .max(1);
        let impact_dmg = self.ab_int(caster, NOXIOUS_PLAGUE_DATA, "impact_damage", level);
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
        let impact_dmg = self.ab_int(caster, NOXIOUS_PLAGUE_DATA, "impact_damage", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        if impact_dmg > 0 {
            self.push_spell_hit(
                Some(caster),
                Ab::NOXIOUS_PLAGUE,
                victim,
                impact_dmg,
                Dk::Magical,
                amp,
            );
        }
        let dur = self
            .ab_ticks(caster, NOXIOUS_PLAGUE_DATA, "debuff_duration", lvl)
            .max(1);
        let dps_pct = self
            .ab_int(caster, NOXIOUS_PLAGUE_DATA, "damage_per_second", lvl)
            .clamp(0, 100) as u8;
        let tick_interval = self
            .ab_ticks(caster, NOXIOUS_PLAGUE_DATA, "damage_tick_rate", lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let radius = self.ab_int(caster, NOXIOUS_PLAGUE_DATA, "debuff_radius", lvl);
        let slow_pct = self
            .ab_int(caster, NOXIOUS_PLAGUE_DATA, "movement_slow", lvl)
            .clamp(0, 100) as i16;
        let mres_reduce = self
            .ab_int(caster, NOXIOUS_PLAGUE_DATA, "mres_reduce", lvl)
            .clamp(0, 100) as i16;
        let spread_count = self
            .ab_int(caster, NOXIOUS_PLAGUE_DATA, "spread_count", lvl)
            .clamp(0, 8) as u8;
        let reduce_pct = self
            .ab_int(caster, NOXIOUS_PLAGUE_DATA, "impact_damage_reduce", lvl)
            .clamp(0, 100);
        let spread_impact_damage =
            (i64::from(impact_dmg) * i64::from(100 - reduce_pct) / 100).max(0) as i32;
        let side = self
            .team
            .get(caster)
            .copied()
            .unwrap_or(bota_proto::Team::Neutral);

        self.infect_noxious_plague(
            caster,
            side,
            victim,
            lvl as u8,
            Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY,
            dps_pct,
            tick_interval,
            dur,
            radius,
            slow_pct,
            mres_reduce,
            spread_count,
            spread_impact_damage,
            amp,
            vec![victim],
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn infect_noxious_plague(
        &mut self,
        owner: Entity,
        team: bota_proto::Team,
        victim: Entity,
        level: u8,
        effect: Ef,
        dps_pct: u8,
        tick_interval: u16,
        duration: u32,
        radius: i32,
        slow_pct: i16,
        mres_reduce: i16,
        spreads_left: u8,
        spread_impact_damage: i32,
        damage_amp_bp: i32,
        infected: Vec<Entity>,
    ) {
        let last_pos = self.pos(victim).unwrap_or(Vec2::ZERO);
        let is_hero = self.is_hero(victim);
        let mut actual_remaining = duration;
        if self.alive(victim) {
            self.apply_ability_mod(
                victim,
                Mk::StatMod {
                    effect,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta {
                        magic_resist_pct: -mres_reduce,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(owner),
                Ab::NOXIOUS_PLAGUE,
                Some(duration),
            );
            if let Some(mods) = self.modifiers.get(victim)
                && let Some(rem) = mods
                    .active()
                    .find(|h| h.kind.effect_id() == effect && h.source == Some(owner))
                    .and_then(|h| h.ticks_left)
            {
                actual_remaining = rem.max(1);
            }
            self.refresh_stats_of(victim);
        }
        self.venomancer.plagues.retain(|p| p.victim != victim);
        if self.venomancer.plagues.len() >= MAX_NOXIOUS_PLAGUES {
            self.venomancer.plagues.remove(0);
        }
        self.venomancer.plagues.push(NoxiousPlagueHost {
            owner,
            team,
            victim,
            is_hero,
            last_pos,
            level,
            dps_pct,
            tick_interval,
            next_tick_in: tick_interval,
            remaining_ticks: actual_remaining,
            duration,
            radius,
            slow_pct,
            mres_reduce,
            spreads_left,
            spread_impact_damage,
            damage_amp_bp,
            infected,
        });
    }

    /// Per-tick Venomancer update: advances Venomous Gale waves, decays Gale slow, and ticks/spreads Noxious Plague.
    pub(crate) fn tick_venomancer(&mut self) {
        self.tick_venomous_gales();
        self.tick_gale_slows();
        self.tick_noxious_plagues();
    }

    fn tick_venomous_gales(&mut self) {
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
                            dispel: CoreDispel::Basic,
                            interval_ticks: wave.tick_interval,
                            amount: wave.tick_damage,
                            kind: Dk::Magical,
                            is_heal: false,
                            lethal: true,
                            delta: StatDelta {
                                move_speed_pct: wave.slow_pct,
                                ..StatDelta::ZERO
                            },
                            flags: ModFlags::NONE,
                            since: self.tick,
                        },
                        Some(wave.owner),
                        Ab::VENOMOUS_GALE,
                        Some(wave.duration),
                    );
                    let total_ticks = self
                        .modifiers
                        .get(other)
                        .and_then(|m| {
                            m.active()
                                .find(|h| h.kind.effect_id() == Ef::VENOMANCER_VENOMOUS_GALE)
                                .and_then(|h| h.ticks_left)
                        })
                        .unwrap_or(wave.duration)
                        .max(1);
                    self.venomancer.gale_slows.retain(|g| g.victim != other);
                    if self.venomancer.gale_slows.len() >= MAX_GALE_HITS {
                        self.venomancer.gale_slows.remove(0);
                    }
                    self.venomancer.gale_slows.push(GaleSlowTrack {
                        victim: other,
                        initial_slow: wave.slow_pct,
                        total_ticks,
                    });
                    self.refresh_stats_of(other);
                }
                if wave.create_wards > 0
                    && self.is_hero(other)
                    && self.entities.contains(wave.owner)
                {
                    let ward_lvl =
                        usize::from(self.carried_level(wave.owner, Ab::PLAGUE_WARD).max(1) - 1);
                    let ward_dur = self
                        .ab_ticks(wave.owner, PLAGUE_WARD_DATA, "duration", ward_lvl)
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

    fn tick_noxious_plagues(&mut self) {
        if self.venomancer.plagues.is_empty() {
            return;
        }
        let hosts = std::mem::take(&mut self.venomancer.plagues);
        let mut kept = Vec::with_capacity(hosts.len());
        let mut spreads: Vec<NoxiousPlagueHost> = Vec::new();
        for mut host in hosts {
            if let Some(p) = self.pos(host.victim) {
                host.last_pos = p;
            }
            let alive = self.alive(host.victim);
            if !alive || host.remaining_ticks == 0 {
                if host.spreads_left > 0 {
                    spreads.push(host);
                }
                continue;
            }
            if host.next_tick_in <= 1 {
                let max_hp = self.stats.get(host.victim).map_or(0, |s| s.max_hp.to_int());
                let tick_dmg =
                    (i64::from(max_hp) * i64::from(host.dps_pct) * i64::from(host.tick_interval)
                        / (100 * i64::from(rules::TICKS_PER_SECOND)))
                    .max(0) as i32;
                if tick_dmg > 0 {
                    self.push_spell_hit(
                        Some(host.owner),
                        Ab::NOXIOUS_PLAGUE,
                        host.victim,
                        tick_dmg,
                        Dk::Magical,
                        host.damage_amp_bp,
                    );
                }
                host.next_tick_in = host.tick_interval.max(1);
            } else {
                host.next_tick_in -= 1;
            }
            self.tick_noxious_plague_slow(&host);
            host.remaining_ticks = host.remaining_ticks.saturating_sub(1);
            if host.remaining_ticks == 0 {
                if host.spreads_left > 0 {
                    spreads.push(host);
                }
            } else {
                kept.push(host);
            }
        }
        self.venomancer.plagues = kept;

        for host in spreads {
            self.spread_noxious_plague(host);
        }
    }

    fn tick_noxious_plague_slow(&mut self, host: &NoxiousPlagueHost) {
        // Slow aura around infected host.
        let aura_victims = self.enemy_area_targets(host.owner, host.last_pos, host.radius, true);
        for enemy in aura_victims {
            if !self.is_debuff_immune(enemy) {
                self.apply_ability_mod(
                    enemy,
                    Mk::StatMod {
                        effect: Ef::VENOMANCER_NOXIOUS_PLAGUE_SECONDARY,
                        dispel: CoreDispel::No,
                        stackable: false,
                        delta: StatDelta {
                            move_speed_pct: -host.slow_pct,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    },
                    Some(host.owner),
                    Ab::NOXIOUS_PLAGUE,
                    Some(2),
                );
                self.refresh_stats_of(enemy);
            }
        }
    }

    fn spread_noxious_plague(&mut self, host: NoxiousPlagueHost) {
        let candidates = self.enemy_area_targets(host.owner, host.last_pos, host.radius, true);
        let mut next_infected = host.infected.clone();
        let mut targets = Vec::new();
        for enemy in candidates {
            if !next_infected.contains(&enemy) {
                next_infected.push(enemy);
                targets.push(enemy);
            }
        }
        for enemy in targets {
            if host.is_hero && host.spread_impact_damage > 0 {
                self.push_spell_hit(
                    Some(host.owner),
                    Ab::NOXIOUS_PLAGUE,
                    enemy,
                    host.spread_impact_damage,
                    Dk::Magical,
                    host.damage_amp_bp,
                );
            }
            self.infect_noxious_plague(
                host.owner,
                host.team,
                enemy,
                host.level,
                Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS,
                host.dps_pct,
                host.tick_interval,
                host.duration,
                host.radius,
                host.slow_pct,
                host.mres_reduce,
                host.spreads_left - 1,
                host.spread_impact_damage,
                host.damage_amp_bp,
                next_infected.clone(),
            );
        }
    }

    fn tick_gale_slows(&mut self) {
        if self.venomancer.gale_slows.is_empty() {
            return;
        }
        let tracks = std::mem::take(&mut self.venomancer.gale_slows);
        let mut kept = Vec::with_capacity(tracks.len());
        for g in tracks {
            if !self.alive(g.victim) {
                continue;
            }
            let mut still_active = false;
            let mut changed = false;
            if let Some(mods) = self.modifiers.get_mut(g.victim) {
                for m in &mut mods.0 {
                    if let Mk::Periodic {
                        effect: Ef::VENOMANCER_VENOMOUS_GALE,
                        delta,
                        ..
                    } = &mut m.kind
                        && let Some(rem) = m.ticks_left
                    {
                        still_active = true;
                        let new_slow = (i64::from(g.initial_slow) * i64::from(rem)
                            / i64::from(g.total_ticks.max(1)))
                        .clamp(-100, 0) as i16;
                        if delta.move_speed_pct != new_slow {
                            delta.move_speed_pct = new_slow;
                            changed = true;
                        }
                    }
                }
            }
            if changed {
                self.refresh_stats_of(g.victim);
            }
            if still_active {
                kept.push(g);
            }
        }
        self.venomancer.gale_slows = kept;
    }

    pub(crate) fn teardown_venomancer(&mut self, entity: Entity, full: bool) {
        self.venomancer.gale_slows.retain(|g| g.victim != entity);
        if full {
            self.venomancer.gales.retain(|w| w.owner != entity);
            self.venomancer
                .plagues
                .retain(|p| p.owner != entity && p.victim != entity);
            let all = self.take_entity_snapshot();
            for unit in all.iter().copied() {
                let removed = self.remove_modifiers_where(unit, RemovalReason::Teardown, |h| {
                    h.source == Some(entity)
                        && matches!(
                            h.kind.effect_id(),
                            Ef::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY
                                | Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS
                                | Ef::VENOMANCER_NOXIOUS_PLAGUE_SECONDARY
                        )
                });
                if removed > 0 {
                    self.refresh_stats_of(unit);
                }
            }
            self.recycle_entity_snapshot(all);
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

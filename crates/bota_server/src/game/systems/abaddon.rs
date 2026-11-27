//! Abaddon (`npc_dota_hero_abaddon`) abilities: Mist Coil, Aphotic Shield, Curse of Avernus,
//! Withering Mist (innate), and Borrowed Time.

use bota_core::heroes::abaddon::{
    APHOTIC_SHIELD_DATA, BORROWED_TIME_DATA, CURSE_OF_AVERNUS_DATA, MIST_COIL_DATA,
    WITHERING_MIST_DATA,
};
use bota_core::{
    BarrierKind, Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, rules,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind, Vec2,
};

use crate::engine::Entity;
use crate::game::{
    AphoticShieldTrack, CooldownAdjust, Dispel, DispelPower, Hit, HitEffect, InstantAttackSpec,
    Landed, MAX_APHOTIC_SHIELDS, RemovalReason, TrackingProjectile, World,
};

impl World {
    fn aphotic_charge_params(&self, unit: Entity, lvl: usize) -> (u8, u32) {
        let max_c = self
            .ab_int(unit, APHOTIC_SHIELD_DATA, "AbilityCharges", lvl)
            .max(1) as u8;
        let base = self.ab_ticks(unit, APHOTIC_SHIELD_DATA, "AbilityChargeRestoreTime", lvl);
        (max_c, self.cooldown_after_rate(unit, base).max(1))
    }

    fn aphotic_slot_cd(&self, unit: Entity) -> u32 {
        if self.wtf {
            return 0;
        }
        self.death_prophet
            .charges
            .iter()
            .find(|s| s.owner == unit && s.ability == Ab::APHOTIC_SHIELD)
            .map_or(0, |s| if s.charges == 0 { s.recharge_left } else { 0 })
    }

    fn set_abaddon_slot_cd(&mut self, unit: Entity, id: Ab, cd: u32) {
        if let Some(b) = self.abilities.get_mut(unit)
            && let Some(s) = b.slots.iter_mut().find(|s| s.id == id)
        {
            s.cooldown = cd;
        }
    }

    /// Q — Mist Coil (`abaddon_death_coil`): deals Pure self-damage (can deny self, heals during
    /// Borrowed Time) and launches a homing projectile that heals an ally or deals Magical damage
    /// and slows an enemy. With Scepter, affects an AoE at `potency`% and performs an instant
    /// attack on enemies hit.
    pub(crate) fn cast_mist_coil(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let range = self.ability_cast_range(caster, Ab::MIST_COIL, (level + 1) as u8, false);
        let Some((on, ally)) =
            self.resolve_ability_unit_target(caster, Ab::MIST_COIL, target, Some(range), true)
        else {
            return false;
        };
        if on == caster {
            return false;
        }
        let damage_heal = self.ab_int(caster, MIST_COIL_DATA, "damage_heal", level);
        let self_pct = self.ab_int(caster, MIST_COIL_DATA, "self_damage_pct", level);
        let self_damage = (i64::from(damage_heal) * i64::from(self_pct) / 100) as i32;
        if self_damage > 0 {
            let mut self_hit = Hit::spell(
                Some(caster),
                Some(Inflictor::Ability(Ab::MIST_COIL)),
                caster,
                self_damage,
                Dk::Pure,
                rules::NOMINAL_BP,
            );
            self_hit.pierces_immunity = true;
            self_hit.spares = true;
            self.hits.push_back(self_hit);
        }
        let speed = self
            .ab_int(caster, MIST_COIL_DATA, "missile_speed", level)
            .max(1);
        self.spawn_spell_projectile(
            caster,
            on,
            Ab::MIST_COIL,
            speed,
            true,
            damage_heal,
            Dk::Magical,
            0,
            None,
            0,
            0,
            true,
            !ally,
        );
        true
    }

    /// Impact handler for Mist Coil homing projectile (primary target + Scepter AoE & attack).
    pub(crate) fn mist_coil_impact(&mut self, proj: TrackingProjectile) {
        let (caster, primary) = (proj.owner, proj.target);
        if !self.alive(primary)
            || self.is_out_of_world(primary)
            || self.stats.get(primary).is_some_and(|s| s.invulnerable)
        {
            return;
        }
        let level = usize::from(self.carried_level(caster, Ab::MIST_COIL).max(1) - 1);
        let base_val = self.ab_int(caster, MIST_COIL_DATA, "damage_heal", level);
        let effect_dur = self.ab_ticks(caster, MIST_COIL_DATA, "duration", level);
        let ms_pct = self
            .ab_int(caster, MIST_COIL_DATA, "movement_speed_pct", level)
            .clamp(0, 100) as i16;
        let aoe_radius = self.ab_int(caster, MIST_COIL_DATA, "effect_radius", level);
        let perform_attack = self.ab_int(caster, MIST_COIL_DATA, "perform_attack", level) > 0;
        let potency = self.ab_int(caster, MIST_COIL_DATA, "potency", level);
        let attack_pct = self
            .ab_int(
                caster,
                MIST_COIL_DATA,
                "damage_percentage_on_perform_attack",
                level,
            )
            .max(0);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        let ally = self.team.get(caster) == self.team.get(primary);
        let item_potency_pct = if potency > 0 { potency } else { 100 };
        self.apply_mist_coil_target(
            caster,
            primary,
            ally,
            base_val,
            amp,
            effect_dur,
            ms_pct,
            perform_attack,
            attack_pct,
            item_potency_pct,
        );

        if aoe_radius > 0
            && let Some(center) = self.pos(primary)
        {
            let sec_val = (i64::from(base_val) * i64::from(item_potency_pct) / 100) as i32;
            let secondary = if ally {
                self.area_targets_from(self.allies_in_radius(caster, center, aoe_radius, false))
            } else {
                self.enemy_area_targets(caster, center, aoe_radius, true)
            };
            for unit in secondary {
                if unit == primary || unit == caster {
                    continue;
                }
                self.apply_mist_coil_target(
                    caster,
                    unit,
                    ally,
                    sec_val,
                    amp,
                    effect_dur,
                    ms_pct,
                    perform_attack,
                    attack_pct,
                    item_potency_pct,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_mist_coil_target(
        &mut self,
        caster: Entity,
        target: Entity,
        ally: bool,
        amount: i32,
        amp: i32,
        effect_dur: u32,
        ms_pct: i16,
        perform_attack: bool,
        attack_pct: i32,
        item_potency_pct: i32,
    ) {
        if !self.alive(target) {
            return;
        }
        if ally {
            if amount > 0 {
                let healed = super::restoration::heal(
                    target,
                    Fixed::from_int(amount),
                    None,
                    &self.stats,
                    &mut self.health,
                    &mut self.modifiers,
                );
                if healed > Fixed::ZERO {
                    self.tell_healed(
                        (caster, Inflictor::Ability(Ab::MIST_COIL)),
                        target,
                        healed.to_int(),
                        0,
                    );
                }
            }
            if effect_dur > 0 && ms_pct > 0 {
                self.apply_ability_mod(
                    target,
                    Mk::StatMod {
                        effect: Ef::MIST_COIL_ALLY_BUFF,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta {
                            move_speed_pct: ms_pct,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    },
                    Some(caster),
                    Ab::MIST_COIL,
                    Some(effect_dur),
                );
                self.refresh_stats_of(target);
            }
            return;
        }
        if amount > 0 {
            self.push_spell_hit(
                Some(caster),
                Ab::MIST_COIL,
                target,
                amount,
                Dk::Magical,
                amp,
            );
        }
        if effect_dur > 0
            && ms_pct > 0
            && !self.is_debuff_immune(target)
            && !self.stats.get(target).is_some_and(|s| s.spell_immune)
        {
            self.apply_ability_mod(
                target,
                Mk::StatMod {
                    effect: Ef::MIST_COIL_EFFECT,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: -ms_pct,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(caster),
                Ab::MIST_COIL,
                Some(effect_dur),
            );
            self.refresh_stats_of(target);
        }
        if perform_attack && self.alive(caster) && self.alive(target) {
            let scaled = self.stats.get(caster).map_or(0, |s| s.damage) * attack_pct / 100;
            let potency =
                bota_core::ItemPotency::from_percent(item_potency_pct.clamp(0, 100) as u8);
            self.perform_instant_attack(InstantAttackSpec {
                damage_override: Some(scaled),
                item_potency: Some(potency),
                reveal_attacker: false,
                hit_effect: HitEffect::MistCoilAttack,
                ..InstantAttackSpec::with_procs(caster, target)
            });
        }
    }

    /// W — Aphotic Shield (`abaddon_aphotic_shield`): friendly-only Strong Dispel + universal
    /// `ModifierKind::Barrier` that explodes for AoE Magical damage when broken, expired,
    /// dispelled, or replaced. Supports L25 2-charge talent and Aghanim's Shard absorb-to-damage.
    pub(crate) fn cast_aphotic_shield(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let Target::Unit(id) = target else {
            return None;
        };
        let on = self.of_wire(id).filter(|&u| self.alive(u))?;
        if !self.alive(caster)
            || self.team.get(on) != self.team.get(caster)
            || self.structure(on)
            || matches!(self.kind.get(on), Some(UnitKind::Ward | UnitKind::Courier))
            || self.is_out_of_world(on)
            || self.stats.get(on).is_some_and(|s| s.invulnerable)
        {
            return None;
        }
        let range = self.ability_cast_range(caster, Ab::APHOTIC_SHIELD, (level + 1) as u8, false);
        let reach = rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER);
        if !self.within_reach(caster, on, reach) {
            return None;
        }
        let (max_c, restore) = self.aphotic_charge_params(caster, level);
        let adjust = if max_c > 1 && !self.wtf && !self.item_wave_c.reflecting {
            self.death_prophet
                .spend_charge(caster, Ab::APHOTIC_SHIELD, max_c, restore)?;
            CooldownAdjust::Set(self.aphotic_slot_cd(caster))
        } else {
            CooldownAdjust::None
        };

        // Re-casting Aphotic Shield on a unit that already has one detonates the old shield first.
        if let Some(pos) = self.abaddon.shields.iter().position(|s| s.unit == on) {
            let old = self.abaddon.shields.remove(pos);
            self.explode_aphotic_shield(old);
        }

        self.dispel(on, Dispel::Debuffs, DispelPower::Strong);

        let absorb = self
            .ab_int(caster, APHOTIC_SHIELD_DATA, "damage_absorb", level)
            .max(1);
        let dur = self
            .ab_ticks(caster, APHOTIC_SHIELD_DATA, "duration", level)
            .max(1);
        let radius = self.ab_int(caster, APHOTIC_SHIELD_DATA, "radius", level);
        let absorb_to_dmg = self
            .ab_int(caster, APHOTIC_SHIELD_DATA, "absorb_to_damage", level)
            .clamp(0, 500) as u16;
        let absorb_aoe = self.ab_int(caster, APHOTIC_SHIELD_DATA, "absorb_damage_aoe", level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        let side = self.team.get(caster).copied()?;

        self.apply_ability_mod(
            on,
            Mk::Barrier {
                effect: Ef::APHOTIC_SHIELD,
                dispel: CoreDispel::Basic,
                kind: BarrierKind::All,
                remaining: absorb,
            },
            Some(caster),
            Ab::APHOTIC_SHIELD,
            Some(dur),
        );
        self.refresh_stats_of(on);

        if self.abaddon.shields.len() >= MAX_APHOTIC_SHIELDS {
            self.abaddon.shields.remove(0);
        }
        self.abaddon.shields.push(AphoticShieldTrack {
            unit: on,
            caster,
            team: side,
            initial_absorb: absorb,
            absorbed: 0,
            radius,
            absorb_to_damage_pct: absorb_to_dmg,
            absorb_damage_aoe: absorb_aoe,
            damage_amp_bp: amp,
        });
        Some(adjust)
    }

    /// Detonates an Aphotic Shield for AoE Magical damage around `track.unit` (7.42 BKB rules:
    /// magical damage hits debuff-immune enemies).
    pub(crate) fn explode_aphotic_shield(&mut self, track: AphoticShieldTrack) {
        let Some(center) = self.pos(track.unit) else {
            return;
        };
        let shard_bonus = if track.absorb_to_damage_pct > 0 && track.absorbed > 0 {
            (i64::from(track.absorbed) * i64::from(track.absorb_to_damage_pct) / 100) as i32
        } else {
            0
        };
        let total_dmg = track.initial_absorb.saturating_add(shard_bonus);
        if total_dmg <= 0 {
            return;
        }
        let radius = if track.absorb_to_damage_pct > 0 && track.absorb_damage_aoe > track.radius {
            track.absorb_damage_aoe
        } else {
            track.radius
        };
        let victims = self.enemy_area_targets_for_team(track.caster, track.team, center, radius);
        for enemy in victims {
            self.push_spell_hit(
                Some(track.caster),
                Ab::APHOTIC_SHIELD,
                enemy,
                total_dmg,
                Dk::Magical,
                track.damage_amp_bp,
            );
        }
    }

    fn enemy_area_targets_for_team(
        &self,
        caster: Entity,
        team: bota_proto::Team,
        center: Vec2,
        radius: i32,
    ) -> Vec<Entity> {
        let reach = self.widened_of(caster, radius);
        self.entities
            .iter()
            .filter(|&e| {
                self.valid_area_enemy(team, e, true)
                    && self.pos(e).is_some_and(|p| {
                        let hull = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
                        p.within(center, reach + hull)
                    })
            })
            .collect()
    }

    /// Called immediately after `feel_hits` to sync Aphotic Shield absorbed amounts and detonate
    /// any shield whose barrier was depleted to 0 during `hitting_system`.
    pub(crate) fn sync_aphotic_shields_after_hits(&mut self) {
        if self.abaddon.shields.is_empty() {
            return;
        }
        let mut exploded = Vec::new();
        let mut kept = Vec::with_capacity(self.abaddon.shields.len());
        for mut track in std::mem::take(&mut self.abaddon.shields) {
            let remaining = self.modifiers.get(track.unit).and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Barrier {
                        effect: Ef::APHOTIC_SHIELD,
                        remaining,
                        ..
                    } => Some(remaining),
                    _ => None,
                })
            });
            match remaining {
                Some(rem) => {
                    track.absorbed = (track.initial_absorb - rem).max(0);
                    kept.push(track);
                }
                None => {
                    track.absorbed = track.initial_absorb;
                    exploded.push(track);
                }
            }
        }
        self.abaddon.shields = kept;
        for track in exploded {
            self.explode_aphotic_shield(track);
        }
    }

    /// Called from `on_modifier_removed` when `EffectId::APHOTIC_SHIELD` expires or is dispelled.
    pub(crate) fn on_aphotic_shield_removed(&mut self, unit: Entity, reason: RemovalReason) {
        if let Some(pos) = self.abaddon.shields.iter().position(|s| s.unit == unit) {
            let track = self.abaddon.shields.remove(pos);
            if matches!(reason, RemovalReason::Expired | RemovalReason::Dispelled) {
                self.explode_aphotic_shield(track);
            }
        }
    }

    /// E — Curse of Avernus (`abaddon_frostmourne`): on-attack passive applying slow + Magical
    /// DoT (works on buildings with 0 DoT) and granting bonus attack speed to any ally attacking
    /// a cursed target (1.5x for the curse's owner).
    pub(crate) fn on_attack_landed_abaddon(&mut self, by: Entity, on: Entity) {
        if !self.alive(on) || matches!(self.kind.get(on), Some(UnitKind::Ward | UnitKind::Courier))
        {
            return;
        }
        // 1. Apply Curse of Avernus if attacker carries it (respects Break, not illusions).
        let lvl = self.carried_level(by, Ab::CURSE_OF_AVERNUS);
        if lvl > 0
            && !self.broken(by)
            && !self.wears_illusion(by)
            && !self.is_debuff_immune(on)
            && !self.stats.get(on).is_some_and(|s| s.spell_immune)
        {
            let idx = usize::from(lvl - 1);
            let dur = self
                .ab_ticks(by, CURSE_OF_AVERNUS_DATA, "curse_duration", idx)
                .max(1);
            let slow_pct = self
                .ab_int(by, CURSE_OF_AVERNUS_DATA, "curse_slow", idx)
                .clamp(0, 100) as i16;
            let interval = self
                .ab_ticks(by, CURSE_OF_AVERNUS_DATA, "curse_interval", idx)
                .max(1) as u16;
            let dps = self.ab_int(by, CURSE_OF_AVERNUS_DATA, "curse_dps", idx);
            let tower_penalty =
                self.ab_int(by, CURSE_OF_AVERNUS_DATA, "tower_dps_penalty_pct", idx);
            let effective_dps = if self.structure(on) {
                (i64::from(dps) * i64::from((100 - tower_penalty).max(0)) / 100) as i32
            } else {
                dps
            };
            let beat_dmg = (i64::from(effective_dps) * i64::from(interval)
                / i64::from(rules::TICKS_PER_SECOND)) as i32;
            let prev_since = self.modifiers.get(on).and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Periodic {
                        effect: Ef::CURSE_OF_AVERNUS_DEBUFF,
                        since,
                        ..
                    } => Some(since),
                    _ => None,
                })
            });
            let kind = Mk::Periodic {
                effect: Ef::CURSE_OF_AVERNUS_DEBUFF,
                dispel: CoreDispel::Basic,
                interval_ticks: interval,
                amount: beat_dmg,
                kind: Dk::Magical,
                is_heal: false,
                lethal: true,
                since: prev_since.unwrap_or(self.tick),
                delta: StatDelta {
                    move_speed_pct: -slow_pct,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            };
            self.apply_ability_mod(on, kind, Some(by), Ab::CURSE_OF_AVERNUS, Some(dur + 1));
            self.refresh_stats_of(on);
        }

        // 2. Any allied unit attacking a cursed target gains Curse of Avernus bonus attack speed.
        let curse_source = self.modifiers.get(on).and_then(|m| {
            m.active().find_map(|h| {
                (h.kind.effect_id() == Ef::CURSE_OF_AVERNUS_DEBUFF).then_some(h.source)
            })
        });
        if let Some(Some(owner)) = curse_source
            && self.team.get(by) == self.team.get(owner)
            && self.alive(by)
        {
            let c_lvl = self.carried_level(owner, Ab::CURSE_OF_AVERNUS).max(1);
            let idx = usize::from(c_lvl - 1);
            let dur = self
                .ab_ticks(owner, CURSE_OF_AVERNUS_DATA, "curse_duration", idx)
                .max(1);
            let bonus_as = if by == owner {
                self.ab_val(owner, CURSE_OF_AVERNUS_DATA, "curse_self_attack_speed", idx)
                    .0
                    / 1000
            } else {
                self.ab_int(owner, CURSE_OF_AVERNUS_DATA, "curse_attack_speed", idx)
            }
            .clamp(0, i32::from(i16::MAX)) as i16;
            if bonus_as > 0 {
                self.apply_ability_mod(
                    by,
                    Mk::StatMod {
                        effect: Ef::CURSE_OF_AVERNUS_BUFF,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta {
                            attack_speed: bonus_as,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    },
                    Some(owner),
                    Ab::CURSE_OF_AVERNUS,
                    Some(dur),
                );
                self.refresh_stats_of(by);
            }
        }
    }

    /// Innate — Withering Mist (`abaddon_withering_mist`): dealing damage to an enemy applies
    /// health restoration reduction scaling linearly between `min_heal_reduction_pct` and
    /// `max_heal_reduction_pct` based on missing HP (respects Break).
    pub(crate) fn on_damage_abaddon(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.removal
                || blow.reflected
                || blow.amount <= 0
                || matches!(blow.inflictor, Some(Inflictor::Item(_)))
            {
                continue;
            }
            let Some(by) = blow.source.filter(|&e| self.entities.contains(e)) else {
                continue;
            };
            if self.carried_level(by, Ab::WITHERING_MIST) == 0
                || !self.alive(by)
                || self.broken(by)
                || self.wears_illusion(by)
                || !self.alive(blow.target)
                || !self.foes(by, blow.target)
                || self.structure(blow.target)
                || matches!(
                    self.kind.get(blow.target),
                    Some(UnitKind::Ward | UnitKind::Courier)
                )
                || self.is_debuff_immune(blow.target)
                || self.stats.get(blow.target).is_some_and(|s| s.spell_immune)
            {
                continue;
            }
            let max_hp = self
                .stats
                .get(blow.target)
                .map_or(Fixed::ONE, |s| s.max_hp.max(Fixed::ONE));
            let cur_hp = self
                .health
                .get(blow.target)
                .map_or(Fixed::ZERO, |h| h.hp.max(Fixed::ZERO));
            let missing_pct = ((i64::from(max_hp.raw - cur_hp.raw).max(0) * 100)
                / i64::from(max_hp.raw).max(1))
            .clamp(0, 100) as i32;
            let min_red = self.ab_int(by, WITHERING_MIST_DATA, "min_heal_reduction_pct", 0);
            let max_red = self.ab_int(by, WITHERING_MIST_DATA, "max_heal_reduction_pct", 0);
            let red = (min_red + (max_red - min_red) * missing_pct / 100).clamp(0, 100) as i16;
            let dur = self.ab_ticks(by, WITHERING_MIST_DATA, "duration", 0).max(1);
            if red > 0 {
                self.apply_ability_mod(
                    blow.target,
                    Mk::StatMod {
                        effect: Ef::WITHERING_MIST,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta {
                            heal_amp_pct: -red,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    },
                    Some(by),
                    Ab::WITHERING_MIST,
                    Some(dur),
                );
                self.refresh_stats_of(blow.target);
            }
        }
    }

    /// R — Borrowed Time (`abaddon_borrowed_time`): active cast (castable while stunned, NOT while
    /// silenced). Applies Strong Dispel and converts incoming damage into healing.
    pub(crate) fn cast_borrowed_time(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        self.activate_borrowed_time(caster, level);
        true
    }

    /// Shared Borrowed Time activation for both manual cast and passive auto-trigger.
    pub(crate) fn activate_borrowed_time(&mut self, caster: Entity, level: usize) {
        self.dispel(caster, Dispel::Debuffs, DispelPower::Strong);
        let dur = self
            .ab_ticks(caster, BORROWED_TIME_DATA, "duration", level)
            .max(1);
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::BORROWED_TIME,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::BORROWED_TIME,
            Some(dur),
        );
        self.refresh_stats_of(caster);
    }

    /// Post-hit callback when Borrowed Time passively auto-triggers inside `hitting_system`:
    /// applies the Strong Dispel (the undispellable Borrowed Time buff & cooldown were already
    /// placed atomically inside `hitting_system`).
    pub(crate) fn trigger_borrowed_time_dispel(&mut self, hero: Entity) {
        if self.alive(hero) {
            self.dispel(hero, Dispel::Debuffs, DispelPower::Strong);
            self.refresh_stats_of(hero);
        }
    }

    /// Routes Borrowed Time damage-to-heal conversion through `restoration::heal` and emits
    /// `EventKind::Healed` so restoration modifiers (Withering Mist, Ice Blast, Skadi, Holy
    /// Locket) apply accurately.
    pub(crate) fn apply_borrowed_time_heal(&mut self, hero: Entity, amount: i32) {
        if !self.alive(hero) || amount <= 0 {
            return;
        }
        let healed = super::restoration::heal(
            hero,
            Fixed::from_int(amount),
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
        if healed > Fixed::ZERO {
            self.tell_healed(
                (hero, Inflictor::Ability(Ab::BORROWED_TIME)),
                hero,
                healed.to_int(),
                0,
            );
        }
    }

    /// Per-tick Abaddon update: ticks L25 Aphotic Shield charges.
    pub(crate) fn tick_abaddon(&mut self) {
        for index in 0..self.seats.len() {
            let Some(hero) = self.seats[index].unit else {
                continue;
            };
            let lvl = self.carried_level(hero, Ab::APHOTIC_SHIELD);
            if lvl > 0 {
                let (max_c, restore) = self.aphotic_charge_params(hero, usize::from(lvl - 1));
                if max_c > 1
                    && self
                        .death_prophet
                        .tick_charge(hero, Ab::APHOTIC_SHIELD, max_c, restore)
                {
                    self.set_abaddon_slot_cd(hero, Ab::APHOTIC_SHIELD, 0);
                }
            }
        }
    }

    pub(crate) fn teardown_abaddon(&mut self, entity: Entity, full: bool) {
        if full {
            self.abaddon
                .shields
                .retain(|s| s.unit != entity && s.caster != entity);
        } else {
            self.abaddon.shields.retain(|s| s.unit != entity);
        }
    }
}

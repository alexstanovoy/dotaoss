//! Abaddon (`npc_dota_hero_abaddon`) abilities: Mist Coil, Aphotic Shield, Curse of Avernus,
//! Withering Mist (innate), and Borrowed Time.

use dotaoss_core::{
    BarrierKind, Dispel as CoreDispel, EffectStat, Laying, ModFlags, ModifierKind as Mk, StatDelta,
    rules,
};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind, Vec2,
};

use crate::engine::Entity;
use crate::game::{
    AphoticShieldTrack, CooldownAdjust, Dispel, DispelPower, Hit, HitEffect, InstantAttackSpec,
    Landed, MAX_APHOTIC_SHIELDS, Modifier, ModifierExtra, RemovalReason, TrackingProjectile, World,
};
use dotaoss_core::heroes::abaddon::data::{
    ABADDON_APHOTIC_SHIELD_V as APHOTIC_SHIELD_V, ABADDON_BORROWED_TIME_V as BORROWED_TIME_V,
    ABADDON_DEATH_COIL_V as MIST_COIL_V, ABADDON_FROSTMOURNE_V as CURSE_OF_AVERNUS_V,
    ABADDON_WITHERING_MIST_V as WITHERING_MIST_V,
};

impl World {
    /// Q — Mist Coil (`abaddon_death_coil`): deals Pure self-damage (can deny self, heals during
    /// Borrowed Time) and launches a homing projectile that heals an ally or deals Magical damage
    /// and slows an enemy. With Scepter, affects an AoE at `potency`% and performs an instant
    /// attack on enemies hit.
    pub(crate) fn cast_mist_coil(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let range = self.ability_cast_range(caster, Ab::MIST_COIL, (level + 1) as u8, false);
        let Some(cast) = self.validate_unit_cast(caster, Ab::MIST_COIL, target, Some(range), false)
        else {
            return false;
        };
        let on = cast.target;
        if on == caster {
            return false;
        }
        let ally = self.team.get(on) == Some(&cast.side);
        let damage_heal = self.lv_int(caster, &MIST_COIL_V.damage_heal, level);
        let self_pct = self.lv_int(caster, &MIST_COIL_V.self_damage_pct, level);
        let self_damage = (i64::from(damage_heal) * i64::from(self_pct) / 100) as i32;
        if self_damage > 0 {
            // Dota 7.42a: Mist Coil's Pure self-damage is non-lethal (Note0), damages Aphotic
            // Shield and other barriers before health (Note1), ignores outgoing spell amp and
            // spell lifesteal, pierces Debuff Immunity, and is amplified by incoming damage
            // amplification (e.g. Flesh Golem +30%: 128 -> 167).
            let mut self_hit = Hit::spell(
                Some(caster),
                Some(Inflictor::Ability(Ab::MIST_COIL)),
                caster,
                self_damage,
                Dk::Pure,
                rules::NOMINAL_BP,
            )
            .with_flags(
                dotaoss_core::DamageFlags::NON_LETHAL
                    .union(dotaoss_core::DamageFlags::NO_SPELL_AMPLIFICATION)
                    .union(dotaoss_core::DamageFlags::NO_SPELL_LIFESTEAL),
            );
            self_hit.spell = false;
            self_hit.pierces_immunity = true;
            self.hits.push_back(self_hit);
        }
        let speed = self
            .lv_int(caster, &MIST_COIL_V.missile_speed, level)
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
        let base_val = self.lv_int(caster, &MIST_COIL_V.damage_heal, level);
        let effect_dur = self.lv_ticks(caster, &MIST_COIL_V.duration, level);
        let aoe_radius = self.lv_int(caster, &MIST_COIL_V.effect_radius, level);
        let perform_attack = self.lv_int(caster, &MIST_COIL_V.perform_attack, level) > 0;
        let potency = self.lv_int(caster, &MIST_COIL_V.potency, level);
        let attack_pct = self
            .lv_int(
                caster,
                &MIST_COIL_V.damage_percentage_on_perform_attack,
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
            level,
            perform_attack,
            attack_pct,
            item_potency_pct,
        );

        if aoe_radius > 0
            && let Some(center) = self.pos(primary)
        {
            let allies = self.allies_in_radius(caster, center, aoe_radius, false);
            let enemies =
                self.enemy_area_targets(caster, center, crate::game::Radius::aoe(aoe_radius), true);
            for (unit, is_ally) in allies
                .into_iter()
                .map(|u| (u, true))
                .chain(enemies.into_iter().map(|u| (u, false)))
            {
                if unit == primary || unit == caster {
                    continue;
                }
                self.apply_mist_coil_target(
                    caster,
                    unit,
                    is_ally,
                    base_val,
                    amp,
                    effect_dur,
                    level,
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
        level: usize,
        perform_attack: bool,
        attack_pct: i32,
        item_potency_pct: i32,
    ) {
        if !self.alive(target) {
            return;
        }
        if ally {
            if amount > 0 {
                self.heal_from_ability(caster, target, Ab::MIST_COIL, Fixed::from_int(amount));
            }
            let haste = self.laid_stat(Ef::MIST_COIL_ALLY_BUFF, caster, level);
            if effect_dur > 0 && haste != EffectStat::ZERO {
                self.apply_ability_stat_mod(
                    target,
                    Mk::stat_mod(Ef::MIST_COIL_ALLY_BUFF, haste.delta, ModFlags::NONE),
                    Some(caster),
                    Ab::MIST_COIL,
                    Some(effect_dur),
                );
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
        let slow = self.laid_stat(Ef::MIST_COIL_EFFECT, caster, level);
        if effect_dur > 0 && slow != EffectStat::ZERO {
            self.apply_ability_stat_mod(
                target,
                Mk::stat_mod(Ef::MIST_COIL_EFFECT, slow.delta, ModFlags::NONE),
                Some(caster),
                Ab::MIST_COIL,
                Some(effect_dur),
            );
        }
        if perform_attack && self.alive(caster) && self.alive(target) {
            let scaled = self.stats.get(caster).map_or(0, |s| s.damage) * attack_pct / 100;
            let potency =
                dotaoss_core::ItemPotency::from_percent(item_potency_pct.clamp(0, 100) as u8);
            self.perform_instant_attack(InstantAttackSpec {
                damage_override: Some(scaled),
                item_potency: Some(potency),
                reveal_attacker: false,
                hit_effect: HitEffect::MistCoilAttack,
                no_cleave: true,
                ..InstantAttackSpec::with_procs(caster, target)
            });
        }
    }

    fn aphotic_shield_target(
        &self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<Entity> {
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
        Some(on)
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
        let on = self.aphotic_shield_target(caster, level, target)?;
        let side = self.team.get(caster).copied()?;
        let adjust = self.consume_ability_charge(caster, Ab::APHOTIC_SHIELD)?;

        self.remove_modifiers_where(on, RemovalReason::Replaced, |held| {
            held.kind.effect_id() == Ef::APHOTIC_SHIELD
        });

        self.dispel(on, Dispel::Debuffs, DispelPower::Strong);

        let absorb = self
            .lv_int(caster, &APHOTIC_SHIELD_V.damage_absorb, level)
            .max(1);
        let dur = self
            .lv_ticks(caster, &APHOTIC_SHIELD_V.duration, level)
            .max(1);
        let radius = self.lv_int(caster, &APHOTIC_SHIELD_V.radius, level);
        let absorb_to_dmg = self
            .lv_int(caster, &APHOTIC_SHIELD_V.absorb_to_damage, level)
            .clamp(0, 500) as u16;
        let absorb_aoe = self.lv_int(caster, &APHOTIC_SHIELD_V.absorb_damage_aoe, level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        self.apply_ability_stat_mod(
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

        if self.abaddon.shields.len() >= MAX_APHOTIC_SHIELDS {
            self.abaddon.shields.remove(0);
        }
        self.abaddon.shields.push(AphoticShieldTrack {
            unit: on,
            caster,
            team: side,
            initial_absorb: absorb,
            radius,
            absorb_to_damage_pct: absorb_to_dmg,
            absorb_damage_aoe: absorb_aoe,
            damage_amp_bp: amp,
        });
        Some(adjust)
    }

    /// Detonates an Aphotic Shield for AoE Magical damage around `track.unit` (7.42 BKB rules:
    /// magical damage hits debuff-immune enemies). Shard absorbed damage is reflected immediately
    /// on each absorption in [`Self::on_aphotic_shield_absorbed`].
    pub(crate) fn explode_aphotic_shield(&mut self, track: AphoticShieldTrack) {
        let Some(center) = self.pos(track.unit) else {
            return;
        };
        let total_dmg = track.initial_absorb;
        if total_dmg <= 0 {
            return;
        }
        let victims =
            self.enemy_area_targets_for_team(track.caster, track.team, center, track.radius);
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
        team: dotaoss_proto::Team,
        center: Vec2,
        radius: i32,
    ) -> Vec<Entity> {
        let reach = self.widened_of(caster, radius);
        self.entities
            .iter()
            .filter(|&e| {
                self.valid_area_enemy(team, e, true)
                    && self.target_visible_to_side(e, team)
                    && self.pos(e).is_some_and(|p| {
                        let hull = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
                        p.within(center, reach + hull)
                    })
            })
            .collect()
    }

    /// Called from `on_modifier_removed` when `EffectId::APHOTIC_SHIELD` expires or is dispelled.
    pub(crate) fn on_aphotic_shield_removed(&mut self, unit: Entity, reason: RemovalReason) {
        if let Some(pos) = self.abaddon.shields.iter().position(|s| s.unit == unit) {
            let track = self.abaddon.shields.remove(pos);
            if matches!(
                reason,
                RemovalReason::Expired
                    | RemovalReason::Dispelled
                    | RemovalReason::Consumed
                    | RemovalReason::Replaced
            ) {
                self.explode_aphotic_shield(track);
            }
        }
    }

    /// Dispatches barrier-absorption hooks owned by hero kits (Shard Aphotic Shield).
    pub(crate) fn on_barrier_absorbed(
        &mut self,
        target: Entity,
        effect: Ef,
        absorbed: dotaoss_core::Damage,
        reflected: bool,
    ) {
        if effect == Ef::APHOTIC_SHIELD && !reflected {
            self.on_aphotic_shield_absorbed(target, absorbed);
        }
    }

    /// Shard Aphotic Shield: immediately reflects `absorb_to_damage_pct`% (75%) of absorbed
    /// damage as reflected Magical damage to visible enemies within `absorb_damage_aoe` (675).
    fn on_aphotic_shield_absorbed(&mut self, target: Entity, absorbed: dotaoss_core::Damage) {
        let Some(&track) = (absorbed > dotaoss_core::Damage::ZERO)
            .then(|| self.abaddon.shields.iter().find(|s| s.unit == target))
            .flatten()
        else {
            return;
        };
        let dmg = absorbed
            .percent(i32::from(track.absorb_to_damage_pct))
            .health();
        let Some(center) = (dmg > Fixed::ZERO).then(|| self.pos(target)).flatten() else {
            return;
        };
        let radius = track.absorb_damage_aoe.max(track.radius);
        for enemy in self.enemy_area_targets_for_team(track.caster, track.team, center, radius) {
            let mut hit = Hit::spell_fixed(
                Some(track.caster),
                Some(Inflictor::Ability(Ab::APHOTIC_SHIELD)),
                enemy,
                dmg,
                Dk::Magical,
                track.damage_amp_bp,
            );
            hit.reflected = true;
            self.hits.push_back(hit);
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
        if lvl > 0 && !self.broken(by) && !self.wears_illusion(by) {
            let idx = usize::from(lvl - 1);
            let dur = self
                .lv_ticks(by, &CURSE_OF_AVERNUS_V.curse_duration, idx)
                .max(1);
            let slow = self.laid_stat(Ef::CURSE_OF_AVERNUS_DEBUFF, by, idx);
            let interval = self
                .lv_ticks(by, &CURSE_OF_AVERNUS_V.curse_interval, idx)
                .max(1) as u16;
            let dps = self.lv_int(by, &CURSE_OF_AVERNUS_V.curse_dps, idx);
            let tower_penalty = self.lv_int(by, &CURSE_OF_AVERNUS_V.tower_dps_penalty_pct, idx);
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
                interval_ticks: interval,
                amount: beat_dmg,
                kind: Dk::Magical,
                is_heal: false,
                lethal: true,
                since: prev_since.unwrap_or(self.tick),
                delta: dotaoss_core::PeriodicStats::of(slow.delta),
                flags: ModFlags::NONE,
            };
            self.apply_ability_stat_mod(on, kind, Some(by), Ab::CURSE_OF_AVERNUS, Some(dur + 1));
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
                .lv_ticks(owner, &CURSE_OF_AVERNUS_V.curse_duration, idx)
                .max(1);
            let haste = {
                let values = self.caster_values(owner);
                let laying = Laying::new(idx, &values).with_on_caster(by == owner);
                Self::effect_stat(Ef::CURSE_OF_AVERNUS_BUFF, &laying)
            };
            if haste.attack_speed > Fixed::ZERO {
                let kind = Mk::stat_mod(Ef::CURSE_OF_AVERNUS_BUFF, haste.delta, ModFlags::NONE);
                let modifier = Modifier::new(
                    kind,
                    Some(owner),
                    Some(Inflictor::Ability(Ab::CURSE_OF_AVERNUS)),
                    Some(dur),
                )
                .with_extra(ModifierExtra {
                    attack_speed_flat: haste.attack_speed,
                    ..ModifierExtra::default()
                });
                self.put_stat_modifier(by, modifier);
            }
        }
    }

    /// Innate — Withering Mist (`abaddon_withering_mist`): dealing damage to an enemy applies
    /// health restoration reduction scaling linearly between `min_heal_reduction_pct` and
    /// `max_heal_reduction_pct` based on missing HP (respects Break).
    #[inline(never)]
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
            {
                continue;
            }
            let (least, most) = {
                let values = self.caster_values(by);
                let cut = |health| {
                    let laying = Laying::new(0, &values).with_wearer_health(health);
                    Self::effect_stat(Ef::WITHERING_MIST, &laying).restoration_cut_bp / 100
                };
                (cut(Fixed::ONE), cut(Fixed::ZERO))
            };
            let dur = self.lv_ticks(by, &WITHERING_MIST_V.duration, 0).max(1);
            self.put_stat_modifier(
                blow.target,
                crate::game::Modifier::new(
                    Mk::stat_mod(
                        Ef::WITHERING_MIST,
                        StatDelta {
                            heal_amp_pct: -(least as i16),
                            ..StatDelta::ZERO
                        },
                        ModFlags::NONE,
                    ),
                    Some(by),
                    Some(Inflictor::Ability(Ab::WITHERING_MIST)),
                    Some(dur),
                )
                .with_cached_radius(Some(most)),
            );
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
            .lv_ticks(caster, &BORROWED_TIME_V.duration, level)
            .max(1);
        self.apply_ability_stat_mod(
            caster,
            Mk::state(Ef::BORROWED_TIME, ModFlags::NONE),
            Some(caster),
            Ab::BORROWED_TIME,
            Some(dur),
        );
    }

    /// Post-hit callback when Borrowed Time passively auto-triggers inside `hitting_system`:
    /// applies the Strong Dispel (the undispellable Borrowed Time buff & cooldown were already
    /// placed atomically inside `hitting_system`).
    pub(crate) fn trigger_borrowed_time_dispel(&mut self, hero: Entity) {
        if self.alive(hero) {
            self.dispel(hero, Dispel::Debuffs, DispelPower::Strong);
            self.ensure_stats(hero);
        }
    }

    /// Routes Borrowed Time damage-to-heal conversion through `restoration::heal` and emits
    /// `EventKind::Healed` so restoration modifiers (Withering Mist, Ice Blast, Skadi, Holy
    /// Locket) apply accurately.
    pub(crate) fn apply_borrowed_time_heal(&mut self, hero: Entity, amount: Fixed) {
        if self.alive(hero) && amount > Fixed::ZERO {
            self.heal_from_ability(hero, hero, Ab::BORROWED_TIME, amount);
        }
    }

    #[inline(never)]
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

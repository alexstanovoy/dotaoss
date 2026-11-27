//! Zeus's abilities: Arc Lightning, Lightning Bolt, Heavenly Jump, Nimbus (Scepter),
//! Lightning Hands (Shard), Thundergod's Wrath, and Static Field innate.

use bota_core::heroes::zeus::{
    ZUUS_ARC_LIGHTNING, ZUUS_CLOUD, ZUUS_HEAVENLY_JUMP, ZUUS_LIGHTNING_BOLT, ZUUS_LIGHTNING_HANDS,
    ZUUS_STATIC_FIELD, ZUUS_THUNDERGODS_WRATH,
};
use bota_core::{Dispel, ModFlags, ModifierKind, StatDelta, kind_def, rules};
use bota_proto::{AbilityId, DamageKind, EffectId, Target, Team, UnitKind, Vec2};

use crate::engine::Entity;
use crate::game::{ChainLife, CooldownAdjust, CrystalCloneHop, World};

impl World {
    pub(crate) fn wears_effect(&self, unit: Entity, effect: EffectId) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == effect))
    }

    pub(crate) fn spend_ability_charge(
        &mut self,
        caster: Entity,
        ability: AbilityId,
        max_charges: u8,
        restore_ticks: u32,
    ) -> Option<CooldownAdjust> {
        if self.wtf {
            return Some(CooldownAdjust::Set(0));
        }
        let rec = self.cooldown_after_rate(caster, restore_ticks);
        let (left, rem) = self
            .death_prophet
            .spend_charge(caster, ability, max_charges, rec)?;
        Some(CooldownAdjust::Set(if left == 0 { rem } else { 0 }))
    }

    /// Static Field innate: deals `damage_health_pct`% of target's current HP as Magical damage.
    pub(crate) fn apply_static_field(&mut self, caster: Entity, target: Entity) {
        if !self.alive(caster)
            || self.wears_illusion(caster)
            || self.broken(caster)
            || !self.has_ability_or_innate(caster, AbilityId::STATIC_FIELD)
            || !self.alive(target)
            || self.is_spell_blocked(target, false)
            || !self.kind.get(target).is_some_and(|&k| {
                !kind_def(k).structure && k != UnitKind::Ward && k != UnitKind::Courier
            })
        {
            return;
        }
        let pct_milli = self
            .ab_val(caster, ZUUS_STATIC_FIELD, "damage_health_pct", 0)
            .0;
        let cur_hp = self.health.get(target).map_or(0, |h| h.hp.to_int().max(0));
        let dmg = (i64::from(cur_hp) * i64::from(pct_milli) / 100_000) as i32;
        if dmg > 0 {
            let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
            self.push_spell_hit(
                Some(caster),
                AbilityId::STATIC_FIELD,
                target,
                dmg,
                DamageKind::Magical,
                amp,
            );
        }
    }

    pub(crate) fn launch_arc_chain(
        &mut self,
        caster: Entity,
        first: Entity,
        damage: i32,
        max_leaps: u8,
        radius: i32,
        delay_ticks: u32,
    ) {
        self.apply_static_field(caster, first);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        self.spawn_chain_cast(
            caster,
            AbilityId::ARC_LIGHTNING,
            first,
            damage,
            DamageKind::Magical,
            100,
            max_leaps,
            radius,
            delay_ticks.max(1),
            ChainLife::Outlives,
            Some(amp),
        );
    }

    /// Q — Arc Lightning: unit-targeted chain lightning with L15 `-20%` cd/mana and L20 `+60` dmg.
    pub(crate) fn cast_arc_lightning(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some(uc) =
            self.validate_unit_cast(caster, AbilityId::ARC_LIGHTNING, target, None, false)
        else {
            return false;
        };
        if self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, uc.target, AbilityId::ARC_LIGHTNING, true)
        {
            return true;
        }
        let dmg = self.ab_int(caster, ZUUS_ARC_LIGHTNING, "arc_damage", lvl);
        let jumps = self.ab_int(caster, ZUUS_ARC_LIGHTNING, "jump_count", lvl);
        let rad = self.ab_int(caster, ZUUS_ARC_LIGHTNING, "radius", lvl);
        let delay = self
            .ab_ticks(caster, ZUUS_ARC_LIGHTNING, "jump_delay", lvl)
            .max(1);
        let leaps = (jumps - 1).clamp(0, 255) as u8;
        self.launch_arc_chain(caster, uc.target, dmg, leaps, rad, delay);
        true
    }

    pub(crate) fn strike_lightning_bolt(
        &mut self,
        caster: Entity,
        lvl: usize,
        spot: Vec2,
        primary: Option<Entity>,
    ) {
        let Some(side) = self.team.get(caster).copied() else {
            return;
        };
        let sight_rad = self.ab_aoe(caster, ZUUS_LIGHTNING_BOLT, "sight_radius_day", lvl);
        let ts_rad = self.ab_aoe(caster, ZUUS_LIGHTNING_BOLT, "true_sight_radius", lvl);
        let sight_dur = self.ab_ticks(caster, ZUUS_LIGHTNING_BOLT, "sight_duration", lvl);
        self.add_fow_viewer_with_truesight(side, spot, sight_rad, rules::units(ts_rad), sight_dur);
        let aoe = self.ab_int(caster, ZUUS_LIGHTNING_BOLT, "aoe_radius", lvl);
        let victims = if aoe > 0 {
            let mut list = self.enemy_area_targets(caster, spot, aoe, true);
            if let Some(p) = primary
                && !list.contains(&p)
            {
                list.push(p);
            }
            list
        } else {
            self.area_targets_from(primary)
        };
        let dmg = self.ab_int(caster, ZUUS_LIGHTNING_BOLT, "damage", lvl);
        let stun = self.ab_ticks(caster, ZUUS_LIGHTNING_BOLT, "ministun_duration", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        for v in victims {
            if self.alive(v) && !self.is_spell_blocked(v, false) {
                self.apply_static_field(caster, v);
                self.push_spell_hit(
                    Some(caster),
                    AbilityId::LIGHTNING_BOLT,
                    v,
                    dmg,
                    DamageKind::Magical,
                    amp,
                );
                self.apply_ability_mod(
                    v,
                    ModifierKind::Stunned,
                    Some(caster),
                    AbilityId::LIGHTNING_BOLT,
                    Some(stun),
                );
            }
        }
    }

    /// W — Lightning Bolt: unit or ground-point target (`325` spread_aoe search), ministun, True Sight.
    pub(crate) fn cast_lightning_bolt(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        match target {
            Target::Unit(_) => {
                let Some(uc) =
                    self.validate_unit_cast(caster, AbilityId::LIGHTNING_BOLT, target, None, false)
                else {
                    return false;
                };
                if !self.resolve_unit_spell_target(
                    caster,
                    uc.target,
                    AbilityId::LIGHTNING_BOLT,
                    self.item_wave_c.reflecting,
                ) {
                    return true;
                }
                self.strike_lightning_bolt(caster, lvl, uc.to, Some(uc.target));
                true
            }
            Target::Pos(_) => {
                let Some((_, spot, _)) =
                    self.validate_point_cast(caster, AbilityId::LIGHTNING_BOLT, target, None)
                else {
                    return false;
                };
                let spread = self.ab_int(caster, ZUUS_LIGHTNING_BOLT, "spread_aoe", lvl);
                let chosen = self
                    .enemy_area_targets(caster, spot, spread, true)
                    .into_iter()
                    .min_by_key(|&e| {
                        let is_hero = self.kind.get(e) == Some(&UnitKind::Hero);
                        let d2 = self.pos(e).map_or(i64::MAX, |p| spot.distance_squared(p));
                        (!is_hero, d2)
                    });
                let strike_pos = chosen.and_then(|e| self.pos(e)).unwrap_or(spot);
                self.strike_lightning_bolt(caster, lvl, strike_pos, chosen);
                true
            }
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => false,
        }
    }

    /// E — Heavenly Jump: disjoints, leaps forward over `0.5s`, grants flying vision, shocks nearest enemies.
    pub(crate) fn cast_heavenly_jump(
        &mut self,
        caster: Entity,
        lvl: usize,
    ) -> Option<CooldownAdjust> {
        if !self.alive(caster) {
            return None;
        }
        let (pos, side) = (self.pos(caster)?, *self.team.get(caster)?);
        let mc = self
            .ab_int(caster, ZUUS_HEAVENLY_JUMP, "AbilityCharges", lvl)
            .max(0) as u8;
        let cd = if mc > 0 {
            let restore =
                self.ab_ticks(caster, ZUUS_HEAVENLY_JUMP, "AbilityChargeRestoreTime", lvl);
            self.spend_ability_charge(caster, AbilityId::HEAVENLY_JUMP, mc, restore)?
        } else {
            CooldownAdjust::None
        };
        self.disjoint(caster);
        let hop_dist = self.ab_int(caster, ZUUS_HEAVENLY_JUMP, "hop_distance", lvl);
        let hop_ticks = self
            .ab_ticks(caster, ZUUS_HEAVENLY_JUMP, "hop_duration", lvl)
            .max(1);
        let hop_mod = ModifierKind::StatMod {
            effect: EffectId::ZEUS_HEAVENLY_JUMP,
            dispel: Dispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(
            caster,
            hop_mod,
            Some(caster),
            AbilityId::HEAVENLY_JUMP,
            Some(hop_ticks),
        );
        let brads = self.transform.get(caster).map_or(0, |t| t.facing.brads);
        if self.crystal_maiden.clone_hops.len() >= crate::game::MAX_CLONE_HOPS {
            self.crystal_maiden.clone_hops.remove(0);
        }
        self.crystal_maiden.clone_hops.push(CrystalCloneHop::new(
            caster,
            brads,
            hop_dist,
            hop_ticks as u16,
        ));
        let vis_rad = self.ab_aoe(caster, ZUUS_HEAVENLY_JUMP, "vision_radius", lvl);
        let vis_dur = self.ab_ticks(caster, ZUUS_HEAVENLY_JUMP, "vision_duration", lvl);
        self.add_fow_viewer(side, pos, vis_rad, vis_dur);

        self.shock_heavenly_jump_targets(caster, lvl, pos);
        Some(cd)
    }

    fn shock_heavenly_jump_targets(&mut self, caster: Entity, lvl: usize, pos: Vec2) {
        let range = self.ab_int(caster, ZUUS_HEAVENLY_JUMP, "range", lvl);
        let max_targets = self
            .ab_int(caster, ZUUS_HEAVENLY_JUMP, "targets", lvl)
            .max(1) as usize;
        let dmg = self.ab_int(caster, ZUUS_HEAVENLY_JUMP, "damage", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let ms_slow = self.ab_int(caster, ZUUS_HEAVENLY_JUMP, "move_slow", lvl);
        let as_slow = self.ab_int(caster, ZUUS_HEAVENLY_JUMP, "aspd_slow", lvl);
        let slow_dur = self.ab_ticks(caster, ZUUS_HEAVENLY_JUMP, "duration", lvl);
        let slow_mod = ModifierKind::StatMod {
            effect: EffectId::ZEUS_STATIC_FIELD_SLOW,
            dispel: Dispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -(ms_slow.clamp(0, 100) as i16),
                attack_speed: -(as_slow.clamp(0, 1000) as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        let mut cands = self.enemy_area_targets(caster, pos, range, true);
        cands.retain(|&e| self.can_see_of(caster, e));
        cands.sort_unstable_by_key(|&e| {
            let is_hero = self.kind.get(e) == Some(&UnitKind::Hero);
            let d2 = self.pos(e).map_or(i64::MAX, |p| pos.distance_squared(p));
            (!is_hero, d2, e.index().0)
        });
        for v in cands.into_iter().take(max_targets) {
            self.apply_static_field(caster, v);
            self.push_spell_hit(
                Some(caster),
                AbilityId::HEAVENLY_JUMP,
                v,
                dmg,
                DamageKind::Magical,
                amp,
            );
            self.apply_ability_mod(
                v,
                slow_mod,
                Some(caster),
                AbilityId::HEAVENLY_JUMP,
                Some(slow_dur),
            );
        }
    }

    /// D (Scepter) — Nimbus: global storm cloud firing Lightning Bolts every `cloud_bolt_interval`.
    pub(crate) fn cast_nimbus(&mut self, caster: Entity, _lvl: usize, target: Target) -> bool {
        if !self.alive(caster) || !self.has_scepter(caster) {
            return false;
        }
        let Some((_, spot, _)) = self.validate_point_cast(caster, AbilityId::NIMBUS, target, None)
        else {
            return false;
        };
        let dur = self.ab_ticks(caster, ZUUS_CLOUD, "cloud_duration", 0);
        let hits = self
            .ab_int(caster, ZUUS_CLOUD, "tooltip_fragile_pips", 0)
            .max(1) as u16;
        let rad = self.ab_int(caster, ZUUS_CLOUD, "cloud_radius", 0);
        let base_int = self
            .ab_ticks(caster, ZUUS_CLOUD, "cloud_bolt_interval", 0)
            .max(1);
        let interval = self.cooldown_after_rate(caster, base_int).max(1) as u16;
        let cloud = self.spawn_timed_summon(
            caster,
            AbilityId::NIMBUS,
            &bota_core::heroes::zeus::NIMBUS_UNIT,
            spot,
            dur,
            Some(hits),
            0,
        );
        let kind = ModifierKind::Periodic {
            effect: EffectId::ZEUS_CLOUD,
            dispel: Dispel::No,
            interval_ticks: interval,
            amount: rad,
            kind: DamageKind::Magical,
            is_heal: false,
            lethal: true,
            since: self.tick,
            delta: StatDelta::ZERO,
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(cloud, kind, Some(caster), AbilityId::NIMBUS, None);
        self.pulse_nimbus(cloud, Some(caster), rad);
        true
    }

    pub(crate) fn pulse_nimbus(&mut self, cloud: Entity, owner: Option<Entity>, rad: i32) {
        let (Some(zeus), Some(cpos)) = (owner, self.pos(cloud)) else {
            return;
        };
        if !self.alive(cloud) {
            return;
        }
        let bolt_lvl = usize::from(self.carried_level(zeus, AbilityId::LIGHTNING_BOLT).max(1) - 1);
        let chosen = self
            .enemy_area_targets(zeus, cpos, rad, true)
            .into_iter()
            .min_by_key(|&e| {
                let is_hero = self.kind.get(e) == Some(&UnitKind::Hero);
                let d2 = self.pos(e).map_or(i64::MAX, |p| cpos.distance_squared(p));
                (!is_hero, d2)
            });
        if let Some(on) = chosen
            && let Some(tpos) = self.pos(on)
        {
            self.strike_lightning_bolt(zeus, bolt_lvl, tpos, Some(on));
        }
    }

    pub(crate) fn enable_lightning_hands(&mut self, caster: Entity) {
        let as_bonus = self.ab_int(caster, ZUUS_LIGHTNING_HANDS, "attack_speed_bonus", 0) as i16;
        let kind = ModifierKind::StatMod {
            effect: EffectId::ZEUS_LIGHTNING_HANDS,
            dispel: Dispel::No,
            stackable: false,
            delta: StatDelta {
                attack_speed: as_bonus,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(caster, kind, Some(caster), AbilityId::LIGHTNING_HANDS, None);
        if let Some(book) = self.abilities.get_mut(caster)
            && let Some(s) = book
                .slots
                .iter_mut()
                .find(|s| s.id == AbilityId::LIGHTNING_HANDS)
        {
            s.auto_cast = true;
        }
    }

    /// F (Shard) — Lightning Hands: toggles `+20` attack speed and attack-proc Arc Lightning.
    pub(crate) fn toggle_lightning_hands(&mut self, caster: Entity, _lvl: usize) -> bool {
        if !self.alive(caster) || !self.has_shard(caster) {
            return false;
        }
        if self.wears_effect(caster, EffectId::ZEUS_LIGHTNING_HANDS) {
            self.remove_modifiers_where(caster, crate::game::RemovalReason::Replaced, |h| {
                h.kind.effect_id() == EffectId::ZEUS_LIGHTNING_HANDS
            });
            if let Some(book) = self.abilities.get_mut(caster)
                && let Some(s) = book
                    .slots
                    .iter_mut()
                    .find(|s| s.id == AbilityId::LIGHTNING_HANDS)
            {
                s.auto_cast = false;
            }
        } else {
            self.enable_lightning_hands(caster);
        }
        self.refresh_stats_of(caster);
        true
    }

    pub(crate) fn on_attack_landed_lightning_hands(&mut self, attacker: Entity, target: Entity) {
        if !self.alive(attacker) || self.broken(attacker) || !self.alive(target) {
            return;
        }
        let real = self.illusion.get(attacker).map_or(attacker, |i| i.owner());
        if !self.wears_effect(real, EffectId::ZEUS_LIGHTNING_HANDS)
            || !self.kind.get(target).is_some_and(|&k| {
                !kind_def(k).structure && k != UnitKind::Ward && k != UnitKind::Courier
            })
        {
            return;
        }
        let raw_arc = self.carried_level(real, AbilityId::ARC_LIGHTNING);
        let arc_lvl = if raw_arc == 0 && self.drafted_kits.enabled {
            1
        } else {
            raw_arc
        };
        if arc_lvl == 0 {
            return;
        }
        let idx = usize::from(arc_lvl - 1);
        let base_dmg = self.ab_int(real, ZUUS_ARC_LIGHTNING, "arc_damage", idx);
        let pct = self.ab_int(real, ZUUS_LIGHTNING_HANDS, "arc_lightning_damage_pct", 0);
        let mut dmg = base_dmg * pct / 100;
        if self.wears_illusion(attacker) {
            dmg = dmg * 20 / 100;
        }
        if dmg <= 0 {
            return;
        }
        let jumps = self.ab_int(real, ZUUS_ARC_LIGHTNING, "jump_count", idx);
        let rad = self.ab_int(real, ZUUS_ARC_LIGHTNING, "radius", idx);
        let delay = self
            .ab_ticks(real, ZUUS_ARC_LIGHTNING, "jump_delay", idx)
            .max(1);
        let leaps = (jumps - 1).clamp(0, 255) as u8;
        self.launch_arc_chain(attacker, target, dmg, leaps, rad, delay);
    }

    /// R — Thundergod's Wrath: global Magical damage and True Sight on all enemy heroes.
    pub(crate) fn cast_thundergods_wrath(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        let dmg = self.ab_int(caster, ZUUS_THUNDERGODS_WRATH, "damage", lvl);
        let sight_rad = self.ab_aoe(caster, ZUUS_THUNDERGODS_WRATH, "sight_radius_day", lvl);
        let sight_dur = self.ab_ticks(caster, ZUUS_THUNDERGODS_WRATH, "sight_duration", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let enemies: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && self.is_real_hero(e)
                    && self
                        .team
                        .get(e)
                        .is_some_and(|&t| t != side && t != Team::Neutral)
            })
            .collect();
        for v in enemies {
            let is_invis = self.stats.get(v).is_some_and(|s| s.hides)
                || self.modifiers.get(v).is_some_and(|m| {
                    m.active().any(|h| {
                        matches!(
                            h.kind,
                            ModifierKind::RuneInvisibility
                                | ModifierKind::RuneDisguise
                                | ModifierKind::SmokeOfDeceit { .. }
                        )
                    })
                });
            let unseen_invis = !self.can_see(side, v) && is_invis;
            if let Some(vpos) = self.pos(v) {
                self.add_fow_viewer_with_truesight(
                    side,
                    vpos,
                    sight_rad,
                    rules::units(sight_rad),
                    sight_dur,
                );
            }
            if !unseen_invis && !self.is_spell_blocked(v, false) {
                self.apply_static_field(caster, v);
                self.push_spell_hit(
                    Some(caster),
                    AbilityId::THUNDERGODS_WRATH,
                    v,
                    dmg,
                    DamageKind::Magical,
                    amp,
                );
            }
        }
        true
    }
}

//! The Primal Split Brewlings' spells: Earth's Hurl Boulder, Demolish and Earth Element;
//! Storm's Dispel Magic, Cyclone and Wind Walk; Fire's Cinder Dash, Permanent Immolation and
//! Permanent Phase; and the Scepter's Cancel every Brewling carries.

use bota_core::heroes::brewmaster::data::{
    BREWMASTER_EARTH_HURL_BOULDER_V, BREWMASTER_EARTH_PULVERIZE_V, BREWMASTER_EARTH_SPELL_IMMUNITY,
    BREWMASTER_EARTH_SPELL_IMMUNITY_V, BREWMASTER_FIRE_PERMANENT_IMMOLATION_V,
    BREWMASTER_FIRE_PHASE_V, BREWMASTER_FIRE_PULL, BREWMASTER_FIRE_PULL_V,
    BREWMASTER_PRIMAL_SPLIT_V, BREWMASTER_STORM_CYCLONE_V, BREWMASTER_STORM_DISPEL_MAGIC_V,
    BREWMASTER_STORM_WIND_WALK_V,
};
use bota_core::{ModFlags, ModifierKind, StatDelta, kind_def, rules};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target};

use crate::engine::Entity;
use crate::game::{DispelPower, Modifier, ModifierExtra, World, level_of};

impl World {
    /// Earth Element and Permanent Phase hold from the moment a Brewling steps out.
    pub(super) fn give_brewling_passives(&mut self, unit: Entity, priority: usize) {
        let (ability, effect, delta, flags, slow_resist_bp) = match priority {
            0 => {
                let delta = StatDelta {
                    magic_resist_pct: self.lv_int(
                        unit,
                        &BREWMASTER_EARTH_SPELL_IMMUNITY_V.magic_resist,
                        0,
                    ) as i16,
                    status_resist_pct: self.lv_int(
                        unit,
                        &BREWMASTER_EARTH_SPELL_IMMUNITY_V.status_resist,
                        0,
                    ) as i16,
                    ..StatDelta::ZERO
                };
                let slow_resist_bp = BREWMASTER_EARTH_SPELL_IMMUNITY
                    .value("slow_resist")
                    .first()
                    .hundredths() as i16;
                (
                    AbilityId::EARTH_ELEMENT,
                    EffectId::EARTH_ELEMENT,
                    delta,
                    ModFlags::NONE,
                    slow_resist_bp,
                )
            }
            2 => {
                let delta = StatDelta {
                    status_resist_pct: self.lv_int(
                        unit,
                        &BREWMASTER_FIRE_PHASE_V.status_resistance,
                        0,
                    ) as i16,
                    ..StatDelta::ZERO
                };
                (
                    AbilityId::PERMANENT_PHASE,
                    EffectId::PERMANENT_PHASE,
                    delta,
                    ModFlags::PHASED,
                    0,
                )
            }
            _ => return,
        };
        let kind = ModifierKind::stat_mod(effect, delta, flags);
        let inflictor = Some(Inflictor::Ability(ability));
        let modifier = Modifier::new(kind, Some(unit), inflictor, None).with_extra(ModifierExtra {
            slow_resist_bp,
            ..ModifierExtra::default()
        });
        self.apply_modifier(super::modifiers::ApplyCtx::fixed(unit), modifier);
    }

    /// Earth: a stunning boulder.
    pub(crate) fn cast_hurl_boulder(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(cast) =
            self.validate_unit_cast(caster, AbilityId::HURL_BOULDER, target, None, false)
        else {
            return false;
        };
        let stun = self.lv_ticks(caster, &BREWMASTER_EARTH_HURL_BOULDER_V.duration, level);
        self.spawn_spell_projectile(
            caster,
            cast.target,
            AbilityId::HURL_BOULDER,
            self.lv_int(caster, &BREWMASTER_EARTH_HURL_BOULDER_V.speed, level),
            true,
            self.lv_int(caster, &BREWMASTER_EARTH_HURL_BOULDER_V.damage, level),
            DamageKind::Magical,
            u16::try_from(stun).unwrap_or(u16::MAX),
            None,
            0,
            0,
            false,
            true,
        );
        true
    }

    /// Earth's Demolish: its attacks hit buildings harder.
    pub(crate) fn on_attack_landed_brewling(&mut self, by: Entity, on: Entity) {
        let level = self.carried_level(by, AbilityId::DEMOLISH);
        let building = self
            .kind
            .get(on)
            .is_some_and(|&kind| kind_def(kind).structure);
        if level == 0 || !building || self.broken(by) || !self.alive(on) {
            return;
        }
        let bonus = self.lv_int(
            by,
            &BREWMASTER_EARTH_PULVERIZE_V.bonus_building_damage,
            usize::from(level - 1),
        );
        let inflictor = Some(Inflictor::Ability(AbilityId::DEMOLISH));
        self.push_hit(Some(by), on, bonus, DamageKind::Physical, inflictor);
    }

    /// Storm: an area dispel; enemy summons and illusions in it take its damage.
    pub(crate) fn cast_dispel_magic(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((_, aim, _)) =
            self.validate_point_cast(caster, AbilityId::DISPEL_MAGIC, target, None)
        else {
            return false;
        };
        let radius = self.lv_int(caster, &BREWMASTER_STORM_DISPEL_MAGIC_V.radius, level);
        let damage = self.lv_int(caster, &BREWMASTER_STORM_DISPEL_MAGIC_V.damage, level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let reach = self.widened_of(caster, radius);
        let mut enemies =
            self.enemy_area_targets(caster, aim, crate::game::Radius::aoe(radius), false);
        // Storm Dispel Magic affects invulnerable units (e.g. Storm Cyclone / Eul's Cyclone).
        for entity in self.entities.iter() {
            if enemies.contains(&entity)
                || !self.alive(entity)
                || !self.foes(caster, entity)
                || self.is_out_of_world(entity)
                || !self.stats.get(entity).is_some_and(|s| s.invulnerable)
                || self
                    .kind
                    .get(entity)
                    .is_none_or(|&kind| !kind_def(kind).struck_by_area_spells)
            {
                continue;
            }
            if self.pos(entity).is_some_and(|at| at.within(aim, reach)) {
                enemies.push(entity);
            }
        }
        for &enemy in enemies.iter() {
            if !self.blocks_instant_effect(enemy, false) {
                self.dispel(enemy, crate::game::Dispel::Buffs, DispelPower::Basic);
                self.remove_modifiers_where(enemy, crate::game::RemovalReason::Dispelled, |held| {
                    matches!(
                        held.kind,
                        ModifierKind::Cyclone {
                            effect: EffectId::STORM_CYCLONE,
                            ..
                        }
                    )
                });
            }
            if !self.is_spell_blocked(enemy, false)
                && (self.wears_illusion(enemy)
                    || self.timed_summons.0.iter().any(|s| s.entity == enemy))
            {
                let ability = AbilityId::DISPEL_MAGIC;
                self.push_spell_hit(
                    Some(caster),
                    ability,
                    enemy,
                    damage,
                    DamageKind::Magical,
                    amp,
                );
            }
            self.ensure_stats(enemy);
        }
        let mut allies = self.allies_in_radius(caster, aim, radius, true);
        for entity in self.entities.iter() {
            if allies.contains(&entity)
                || !self.alive(entity)
                || self.foes(caster, entity)
                || self.team.get(entity) != self.team.get(caster)
                || self.is_out_of_world(entity)
                || !self.stats.get(entity).is_some_and(|s| s.invulnerable)
                || self
                    .kind
                    .get(entity)
                    .is_none_or(|&kind| !kind_def(kind).struck_by_area_spells)
            {
                continue;
            }
            if self.pos(entity).is_some_and(|at| at.within(aim, reach)) {
                allies.push(entity);
            }
        }
        for ally in allies {
            self.dispel(ally, crate::game::Dispel::Debuffs, DispelPower::Basic);
            self.ensure_stats(ally);
        }
        true
    }

    /// Storm: lifts an enemy out of the fight, longer for a unit than for a hero.
    pub(crate) fn cast_storm_cyclone(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(cast) =
            self.validate_unit_cast(caster, AbilityId::STORM_CYCLONE, target, None, false)
        else {
            return false;
        };
        let duration = if self.is_hero(cast.target) {
            &BREWMASTER_STORM_CYCLONE_V.duration_hero
        } else {
            &BREWMASTER_STORM_CYCLONE_V.duration_unit
        };
        let ticks = self.lv_ticks(caster, duration, level);
        let kind = ModifierKind::Cyclone {
            effect: EffectId::STORM_CYCLONE,
            drop_damage: self.lv_int(caster, &BREWMASTER_STORM_CYCLONE_V.landing_damage, level),
            movable_speed: 0,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical),
        };
        let inflictor = Some(Inflictor::Ability(AbilityId::STORM_CYCLONE));
        self.cancel_action(cast.target);
        self.disjoint(cast.target);
        self.put_modifier(
            cast.target,
            Modifier::new(kind, Some(caster), inflictor, Some(ticks)),
        );
        self.ensure_stats(cast.target);
        true
    }

    /// Storm Brewling's Wind Walk grants invisibility itself, so completing the cast must not
    /// trigger the generic post-cast reveal in `systems/actions.rs`.
    pub(crate) fn preserves_invisibility_brewling(id: AbilityId) -> bool {
        id == AbilityId::WIND_WALK
    }

    /// Storm: fades into invisibility; the attack that breaks it strikes harder.
    pub(crate) fn cast_wind_walk(&mut self, caster: Entity, level: usize) -> bool {
        let kind = ModifierKind::ItemInvis {
            effect: EffectId::WIND_WALK,
            fade_left: u16::try_from(self.lv_ticks(
                caster,
                &BREWMASTER_STORM_WIND_WALK_V.fade_time,
                level,
            ))
            .unwrap_or(0),
            move_pct: self.lv_int(
                caster,
                &BREWMASTER_STORM_WIND_WALK_V.bonus_movement_speeed,
                level,
            ),
            backstab_damage: self.lv_int(caster, &BREWMASTER_STORM_WIND_WALK_V.bonus_damage, level),
            break_ticks: 0,
            magic_barrier_left: 0,
            phased: true,
        };
        let ticks = self.lv_ticks(caster, &BREWMASTER_STORM_WIND_WALK_V.duration, level);
        let inflictor = Some(Inflictor::Ability(AbilityId::WIND_WALK));
        self.apply_modifier(
            super::modifiers::ApplyCtx::fixed(caster),
            Modifier::new(kind, Some(caster), inflictor, Some(ticks)),
        );
        self.ensure_stats(caster);
        true
    }

    /// Fire: carries both units along the vector and burns an enemy on arrival.
    pub(crate) fn cast_cinder_dash(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(cast) =
            self.validate_unit_cast(caster, AbilityId::CINDER_DASH, target, None, false)
        else {
            return false;
        };
        let data = &BREWMASTER_FIRE_PULL_V;
        let distance = rules::units(self.lv_int(caster, &data.pull_distance, level));
        let duration = self
            .talented(caster, BREWMASTER_FIRE_PULL.value("pull_duration"), level)
            .secs()
            .ticks();
        let end = self
            .cast_commit(caster, AbilityId::CINDER_DASH, target)
            .vector_end
            .unwrap_or(cast.from);
        let direction =
            super::cast_helpers::unit_dir_or_facing(cast.to, end, self.facing_of(caster));
        let delta = bota_proto::Vec2 {
            x: direction.x * distance,
            y: direction.y * distance,
        };
        let inflictor = Inflictor::Ability(AbilityId::CINDER_DASH);
        let landing =
            (self.team.get(cast.target) != Some(&cast.side)).then(|| crate::game::Landing {
                damage: self.lv_int(caster, &data.damage, level),
                health_growth: None,
                level: level as u8 + 1,
                kind: DamageKind::Magical,
                stun: 0,
                damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical),
                leap: None,
                area_radius: 0,
            });
        let leg = |from, landing| {
            self.push_from(
                caster,
                inflictor,
                [from, bota_core::clamp_to_map(from + delta)],
                Fixed::ZERO,
            )
            .in_arc(self.tick, duration, 0, 0, landing)
        };
        let brewling = leg(cast.from, None);
        let victim = leg(cast.to, landing);
        if !self.can_start_forced_motion(caster, &brewling)
            || !self.can_start_forced_motion(cast.target, &victim)
        {
            return false;
        }
        self.start_forced_motion(caster, brewling);
        if cast.target != caster {
            self.start_forced_motion(cast.target, victim);
        }
        true
    }

    /// Fire: burns the enemies around every unbroken holder once a second.
    fn tick_permanent_immolation(&mut self) {
        if !self.tick.is_multiple_of(rules::TICKS_PER_SECOND) {
            return;
        }
        let burners: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&unit| {
                self.carried_level(unit, AbilityId::PERMANENT_IMMOLATION) > 0
                    && self.alive(unit)
                    && !self.broken(unit)
            })
            .collect();
        for burner in burners {
            let Some(from) = self.pos(burner) else {
                continue;
            };
            let level = level_of(self, burner, AbilityId::PERMANENT_IMMOLATION);
            let radius = self.lv_int(
                burner,
                &BREWMASTER_FIRE_PERMANENT_IMMOLATION_V.radius,
                level,
            );
            let damage = self.lv_int(
                burner,
                &BREWMASTER_FIRE_PERMANENT_IMMOLATION_V.damage,
                level,
            );
            let amp = self.outgoing_spell_amp_bp(Some(burner), DamageKind::Magical);
            let victims =
                self.enemy_area_targets(burner, from, crate::game::Radius::aoe(radius), false);
            for &victim in victims.iter() {
                let ability = AbilityId::PERMANENT_IMMOLATION;
                self.push_spell_hit(
                    Some(burner),
                    ability,
                    victim,
                    damage,
                    DamageKind::Magical,
                    amp,
                );
            }
        }
    }

    /// The Scepter's Cancel: the split ends now, returning Brewmaster as at its expiry.
    pub(crate) fn cast_primal_split_cancel(&mut self, unit: Entity, _level: usize) -> bool {
        let Some(hero) = self.main_hero_of(unit).filter(|&hero| hero != unit) else {
            return false;
        };
        let level = level_of(self, hero, AbilityId::PRIMAL_SPLIT);
        let enabled = self.lv_int(hero, &BREWMASTER_PRIMAL_SPLIT_V.primal_split_cancel, level) > 0;
        enabled && self.expire_substitution(hero)
    }

    pub(crate) fn tick_brewmaster(&mut self) {
        self.roll_cinder_barrels();
        self.tick_pending_splits();
        self.tick_brawlers();
        self.tick_permanent_immolation();
        self.prune_liquid_courage();
    }

    fn prune_liquid_courage(&mut self) {
        let tick = self.tick;
        self.brewmaster
            .courage
            .retain(|window| tick <= window.window_until || tick < window.ready_at);
    }

    /// Drops what Brewmaster's state holds for a unit leaving the world.
    pub(crate) fn teardown_brewmaster(&mut self, entity: Entity) {
        let state = &mut self.brewmaster;
        state.stances.retain(|entry| entry.hero != entity);
        state.courage.retain(|window| window.hero != entity);
        state.barrels.retain(|barrel| barrel.caster != entity);
        state.splits.retain(|split| split.hero != entity);
    }
}

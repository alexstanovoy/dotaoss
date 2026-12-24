//! Necrophos: Death Pulse, Ghost Shroud, Heartstopper Aura, Reaper's Scythe, Death Seeker, Sadist.

use dotaoss_core::{Buff, ModifierKind as Mk, Stat, rules as r};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId, Fixed, Inflictor, Team, UnitKind, Vec2,
};

use super::cadence::{beats, period_of};
use crate::engine::Entity;
use crate::game::{
    AreaQuery, CastCx, CastResult, Hit, Modifier, Pierce, Radius, TrackingPayload as Tp,
    TrackingProjectile as Proj, WENT_OFF, World, disabled_in, plain,
};

impl World {
    pub(crate) fn is_death_seeker_hidden(&self, unit: Entity) -> bool {
        self.wears(unit, Mk::DeathSeekerHide)
    }

    /// Q: Death Pulse, from where he stands.
    pub(crate) fn cast_death_pulse(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let origin = self.pos(caster).filter(|_| self.alive(caster))?;
        plain(self.emit_death_pulse(caster, cast.level, origin))
    }

    pub(crate) fn emit_death_pulse(&mut self, caster: Entity, level: usize, origin: Vec2) -> bool {
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        let dmg = dotaoss_core::ability_rank_value(&r::DEATH_PULSE_DAMAGE, level);
        let heal = self
            .talented(caster, r::DEATH_PULSE_HEAL_VALUE, level)
            .trunc();
        let reach = self.ability_reach(caster, Ab::DEATH_PULSE, r::DEATH_PULSE_RADIUS);
        self.heal_from_ability(caster, caster, Ab::DEATH_PULSE, Fixed::from_int(heal));

        let enemies =
            self.area_targets(AreaQuery::enemies(side, origin, reach, Pierce::NoBkb).seen_by(side));
        let mut allies = self.area_targets(AreaQuery::allies(side, origin, reach, Pierce::NoBkb));
        allies.retain(|&u| u != caster && self.kind.get(u) != Some(&UnitKind::Courier));
        for (target, ally) in enemies
            .into_iter()
            .map(|t| (t, false))
            .chain(allies.into_iter().map(|t| (t, true)))
        {
            let Some(last_pos) = self.pos(target) else {
                continue;
            };
            let payload = Tp::DeathPulse {
                damage: if ally { 0 } else { dmg },
                heal: if ally { heal } else { 0 },
                ally,
            };
            let proj = Proj {
                owner: caster,
                target,
                last_pos,
                speed: r::DEATH_PULSE_SPEED,
                disjointable: false,
                payload,
            };
            self.spawn_tracking_projectile(origin, side, proj);
        }
        true
    }

    pub(crate) fn death_pulse_impact(&mut self, missile: Entity, proj: Proj) {
        let Tp::DeathPulse { damage, heal, ally } = proj.payload else {
            return;
        };
        let (ab, t) = (Ab::DEATH_PULSE, proj.target);
        self.emit_projectile_landed(
            missile,
            Inflictor::Ability(ab),
            proj.owner,
            t,
            proj.last_pos,
        );
        if !self.alive(t) || self.stats.get(t).is_some_and(|s| s.invulnerable) {
            return;
        }
        if ally {
            self.heal_from_ability(proj.owner, t, ab, Fixed::from_int(heal));
        } else if !self.is_spell_blocked(t, false) && damage > 0 {
            self.magic_hit(proj.owner, ab, t, damage);
        }
    }

    pub(crate) fn cast_ghost_shroud(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        assert!(level <= r::GHOST_SHROUD_DURATION.len());
        if !self.alive(caster) {
            return None;
        }
        let slow = self
            .talented(caster, r::GHOST_SHROUD_SLOW_VALUE, level)
            .trunc()
            .clamp(0, 100);
        let kind = Mk::GhostShroud {
            heal_bonus_pct: dotaoss_core::ability_rank_value(&r::GHOST_SHROUD_HEAL_BONUS, level)
                as u8,
            magic_resist_cut_pct: r::GHOST_SHROUD_MAGIC_RESIST_CUT as u8,
            slow_pct: slow as u8,
            slow_radius: r::GHOST_SHROUD_SLOW_RADIUS,
        };
        let dur = Some(dotaoss_core::ability_rank_value(
            &r::GHOST_SHROUD_DURATION,
            level,
        ));
        self.apply_ability_stat_mod(caster, kind, Some(caster), Ab::GHOST_SHROUD, dur);
        WENT_OFF
    }

    pub(crate) fn cast_reapers_scythe(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, t) = (cast.caster, cast.level.min(2), cast.target);
        assert!(level < r::REAPERS_SCYTHE_HP_PER_KILL.len());
        let (ab, rng) = (Ab::REAPERS_SCYTHE, Some(r::REAPERS_SCYTHE_RANGE));
        let Some((on, false)) = self.resolve_ability_unit_target(caster, ab, t, rng, false) else {
            return None;
        };
        let per_hp = self
            .talented(caster, r::REAPERS_SCYTHE_DAMAGE_PER_HP_VALUE, level)
            .0;
        if !self.blocks_instant_effect(on, false) {
            self.cancel_action(on);
        }
        let kind = Mk::ReapersScythe {
            level: level as u8,
            damage_per_hp_milli: per_hp.clamp(0, i32::from(u16::MAX)) as u16,
        };
        self.apply_ability_mod(
            on,
            kind,
            Some(caster),
            ab,
            Some(r::REAPERS_SCYTHE_DEBUFF_TICKS),
        );
        WENT_OFF
    }

    pub(crate) fn tick_reapers_scythe(&mut self, entity: Entity, m: Modifier) {
        let Mk::ReapersScythe {
            damage_per_hp_milli: per_hp,
            ..
        } = m.kind
        else {
            return;
        };
        if m.ticks_left != Some(r::REAPERS_SCYTHE_POST_DAMAGE_TICKS + 1)
            || !self.alive(entity)
            || self.is_spell_blocked(entity, false)
        {
            return;
        }
        let max_hp = self.stats.get(entity).map_or(0, |s| s.max_hp.to_int());
        let cur_hp = self.health.get(entity).map_or(0, |h| h.hp.to_int());
        let dmg = dotaoss_core::reapers_scythe_damage(max_hp, cur_hp, i32::from(per_hp));
        if dmg > 0 {
            self.push_spell_hit(
                m.source,
                Ab::REAPERS_SCYTHE,
                entity,
                dmg,
                DamageKind::Magical,
            );
        }
    }

    pub(crate) fn reapers_scythe_override(
        &self,
        fall: &crate::game::FallenBody,
    ) -> Option<(Entity, u8)> {
        if !self.is_primary_hero(fall.root) {
            return None;
        }
        self.modifiers
            .get(fall.body)?
            .active()
            .find_map(|h| match h.kind {
                Mk::ReapersScythe { level, .. } => Some((h.source?, level)),
                _ => None,
            })
    }

    #[inline(never)]
    pub(crate) fn on_death_necrophos(
        &mut self,
        fall: &crate::game::FallenBody,
        killer: Option<Entity>,
        scythe: Option<(Entity, u8)>,
    ) {
        if let Some((necro, level)) = scythe {
            let add = r::REAPERS_SCYTHE_HP_PER_KILL[usize::from(level).min(2)];
            let had = self
                .modifiers
                .get(necro)
                .map_or(0, |m| m.count_of(Mk::reapers_scythe_kills));
            let kind = Mk::reapers_scythe_kills(had.saturating_add(add));
            let inf = Some(Inflictor::Ability(Ab::REAPERS_SCYTHE));
            self.put_modifier(necro, Modifier::new(kind, Some(necro), inf, None));
        }
        let Some(necro) = scythe.map(|(n, _)| n).or(killer) else {
            return;
        };
        if !self.alive(necro)
            || !self.has_ability_or_innate(necro, Ab::SADIST)
            || self.wears_illusion(necro)
            || !self.passive_active(necro, Ab::SADIST)
        {
            return;
        }
        let stacks = if self.is_primary_hero(fall.root) {
            r::SADIST_HERO_MULTIPLIER
        } else {
            1
        };
        let regen_milli =
            dotaoss_core::sadist_regen_milli(self.level.get(necro).map_or(1, |l| l.0));
        let dur = self
            .talented(necro, r::SADIST_DURATION_VALUE, 0)
            .secs()
            .ticks();
        let kind = Mk::SadistStack {
            regen_milli,
            stacks,
        };
        self.apply_ability_mod(necro, kind, Some(necro), Ab::SADIST, Some(dur));
    }

    pub(crate) fn cast_death_seeker(&mut self, cast: CastCx) -> CastResult {
        let (caster, target) = (cast.caster, cast.target);
        let ab = Ab::DEATH_SEEKER;
        let aimed = self.validate_unit_cast(caster, ab, target, None, false)?;
        // The Shard grants a cast even at rank zero. Only a learned Pulse can carry the caster.
        let level = self.carried_level(caster, Ab::DEATH_PULSE);
        if level == 0 {
            return WENT_OFF;
        }
        let arrival = crate::game::WaveArrival::DeathSeeker {
            target: aimed.target,
            level,
            reflected: self.item_wave_c.reflecting,
        };
        self.spawn_ground_missile(
            caster,
            (aimed.from, aimed.to, aimed.side),
            ab,
            r::DEATH_SEEKER_SPEED,
            self.tick,
            arrival,
        );
        self.apply_ability_mod(caster, Mk::DeathSeekerHide, Some(caster), ab, None);
        self.forget_walk(caster);
        self.ensure_stats(caster);
        WENT_OFF
    }

    pub(crate) fn release_death_seeker(&mut self, necro: Entity, at: Vec2) {
        self.remove_stat_modifiers_where(necro, crate::game::RemovalReason::Replaced, |h| {
            h.kind == Mk::DeathSeekerHide
        });
        if self.alive(necro) {
            self.relocate_unit(
                necro,
                at,
                crate::game::RelocateSpec {
                    ends_motion: true,
                    ..Default::default()
                },
            );
        }
    }

    pub(super) fn death_seeker_impact(
        &mut self,
        missile: Entity,
        owner: Entity,
        t: Entity,
        at: Vec2,
        level: u8,
        reflected: bool,
    ) {
        let ab = Ab::DEATH_SEEKER;
        let source_team = self.team.get(missile).copied().unwrap_or(Team::Neutral);
        self.emit_point_projectile_landed(missile, Inflictor::Ability(ab), owner, at, source_team);
        self.release_death_seeker(owner, at);
        if self.alive(t)
            && self.foes(owner, t)
            && !self.stats.get(t).is_some_and(|s| s.invulnerable)
            && self.resolve_projectile_spell_shield(missile, owner, t, ab, source_team, reflected)
        {
            return;
        }
        // In 7.42a the impact emits Death Pulse without applying the old ethereal debuff.
        if self.alive(owner) {
            let origin = self.pos(owner).unwrap_or(at);
            self.emit_death_pulse(owner, usize::from(level - 1), origin);
        }
    }

    #[inline(never)]
    pub(crate) fn tick_necrophos(&mut self) {
        for unit in self.entities.iter().collect::<Vec<_>>() {
            if !self.can_emit_aura(unit) || self.is_death_seeker_hidden(unit) {
                continue;
            }
            let Some(at) = self.pos(unit) else {
                continue;
            };
            if let Some((slow, rad)) = self.modifiers.get(unit).and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::GhostShroud {
                        slow_pct,
                        slow_radius,
                        ..
                    } => Some((slow_pct, slow_radius)),
                    _ => None,
                })
            }) {
                let kind = crate::game::StatBuff {
                    effect: EffectId::NECROPHOS_GHOST_SHROUD_AURA,
                    buff: Buff::of(Stat::MovePct, [-i32::from(slow); 4]),
                    undispellable: false,
                };
                for foe in self.enemy_area_targets(unit, at, Radius::aoe(rad), false) {
                    self.apply_ability_mod(
                        foe,
                        kind,
                        Some(unit),
                        Ab::GHOST_SHROUD,
                        Some(r::AURA_LINGER_TICKS),
                    );
                }
            }
            let hs = self.carried_level(unit, Ab::HEARTSTOPPER_AURA);
            if hs > 0 {
                self.apply_heartstopper_aura(unit, at, usize::from(hs - 1));
            }
        }
    }

    fn apply_heartstopper_aura(&mut self, unit: Entity, at: Vec2, idx: usize) {
        let decay = dotaoss_core::ability_rank_value(&r::HEARTSTOPPER_DECAY_MILLI_PCT, idx);
        let cut = self
            .talented(unit, r::HEARTSTOPPER_HEAL_REDUCTION_VALUE, idx)
            .trunc();
        let scepter = self
            .talented(unit, r::HEARTSTOPPER_REGEN_TO_DAMAGE_VALUE, idx)
            .trunc();
        let raw = self.stats.get(unit).map_or(0, |s| s.hp_regen.raw);
        let bonus = dotaoss_core::heartstopper_scepter_dps_milli(raw, scepter);
        let inf = Some(Inflictor::Ability(Ab::HEARTSTOPPER_AURA));
        for foe in self.enemy_area_targets(unit, at, Radius::aoe(r::HEARTSTOPPER_RADIUS), true) {
            if self.def.get(foe).is_some_and(|d| d.0.ancient) {
                continue;
            }
            let since = self
                .modifiers
                .get(foe)
                .and_then(|m| {
                    m.active().find_map(|h| match h.kind {
                        Mk::HeartstopperAura { since, .. } if h.source == Some(unit) => Some(since),
                        _ => None,
                    })
                })
                .unwrap_or(self.tick);
            let kind = Mk::HeartstopperAura {
                decay_milli_pct: decay,
                scepter_bonus_dps_milli: bonus,
                heal_reduction_pct: cut.clamp(0, 100) as u8,
                since,
            };
            self.put_modifier(
                foe,
                Modifier::new(kind, Some(unit), inf, Some(2)).with_breakable(true),
            );
        }
    }

    pub(crate) fn tick_heartstopper(&mut self, entity: Entity, m: Modifier) {
        let Mk::HeartstopperAura {
            decay_milli_pct: decay,
            scepter_bonus_dps_milli: bonus,
            since,
            ..
        } = m.kind
        else {
            return;
        };
        let dt = self.tick.saturating_sub(since);
        if disabled_in(&self.modifiers, &m)
            || !self.alive(entity)
            || dt == 0
            || !beats(dt, period_of(r::HEARTSTOPPER_TICK_TICKS))
        {
            return;
        }
        let max_hp = self.stats.get(entity).map_or(0, |s| s.max_hp.to_int());
        let dmg = dotaoss_core::heartstopper_tick_damage(max_hp, decay, bonus);
        if dmg > 0 {
            let inf = Some(Inflictor::Ability(Ab::HEARTSTOPPER_AURA));
            let hit =
                Hit::spell_damage(m.source, inf, entity, dmg, DamageKind::Magical).unamplified();
            self.hits
                .push_back(hit.with_removal(true).with_pierces_immunity(true));
        }
    }
}

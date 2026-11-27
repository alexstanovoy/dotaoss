//! Necrophos: Death Pulse, Ghost Shroud, Heartstopper Aura, Reaper's Scythe, Death Seeker, Sadist.

use bota_core::{Buff, ModifierKind as Mk, Stat, kind_def, rules as r};
use bota_proto::{
    AbilityId as Ab, DamageKind, EffectId, Fixed, Inflictor, Target, Team, UnitKind, Vec2,
};

use crate::engine::Entity;
use crate::game::{
    Hit, LandingBody, Modifier, TrackingPayload as Tp, TrackingProjectile as Proj, World,
    disabled_in,
};

impl World {
    pub(crate) fn is_death_seeker_hidden(&self, unit: Entity) -> bool {
        self.wears(unit, Mk::DeathSeekerHide)
    }

    fn necro_heal(&mut self, caster: Entity, target: Entity, amount: i32) {
        if amount > 0 && self.alive(target) {
            let amt = Fixed::from_int(amount);
            super::restoration::heal_from(
                Some(caster),
                target,
                amt,
                None,
                &self.stats,
                &mut self.health,
                &mut self.modifiers,
            );
        }
    }

    pub(crate) fn emit_death_pulse(&mut self, caster: Entity, level: usize, origin: Vec2) -> bool {
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        let dmg = bota_core::ability_rank_value(&r::DEATH_PULSE_DAMAGE, level);
        let heal = self
            .talented(caster, r::DEATH_PULSE_HEAL_VALUE, level)
            .trunc();
        let reach = self.widened_of(caster, r::DEATH_PULSE_RADIUS);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        self.necro_heal(caster, caster, heal);

        let mut list: Vec<(Entity, Vec2, bool)> = self
            .area_enemies(origin, side, reach, false)
            .into_iter()
            .filter_map(|e| Some((e, self.pos(e)?, false)))
            .collect();
        for u in self.entities.iter() {
            let ok = u != caster
                && self.alive(u)
                && self.team.get(u) == Some(&side)
                && !self.stats.get(u).is_some_and(|s| s.invulnerable)
                && self.kind.get(u).is_some_and(|&k| {
                    k == UnitKind::Hero
                        || (kind_def(k).struck_by_area_spells && k != UnitKind::Courier)
                });
            if ok && let Some(pos) = self.pos(u).filter(|p| p.within(origin, reach)) {
                list.push((u, pos, true));
            }
        }
        for (target, last_pos, ally) in list {
            let payload = Tp::DeathPulse {
                damage: if ally { 0 } else { dmg },
                heal: if ally { heal } else { 0 },
                damage_amp_bp: if ally { r::NOMINAL_BP } else { amp },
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
        let Tp::DeathPulse {
            damage,
            heal,
            damage_amp_bp: amp,
            ally,
        } = proj.payload
        else {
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
            self.necro_heal(proj.owner, t, heal);
        } else if !self.is_spell_blocked(t, false) && damage > 0 {
            self.push_spell_hit(Some(proj.owner), ab, t, damage, DamageKind::Magical, amp);
        }
    }

    pub(crate) fn cast_ghost_shroud(&mut self, caster: Entity, level: usize) -> bool {
        assert!(level <= r::GHOST_SHROUD_DURATION.len());
        if !self.alive(caster) {
            return false;
        }
        let slow = self
            .talented(caster, r::GHOST_SHROUD_SLOW_VALUE, level)
            .trunc()
            .clamp(0, 100);
        let kind = Mk::GhostShroud {
            heal_bonus_pct: bota_core::ability_rank_value(&r::GHOST_SHROUD_HEAL_BONUS, level) as u8,
            magic_resist_cut_pct: r::GHOST_SHROUD_MAGIC_RESIST_CUT as u8,
            slow_pct: slow as u8,
            slow_radius: r::GHOST_SHROUD_SLOW_RADIUS,
        };
        let dur = Some(bota_core::ability_rank_value(
            &r::GHOST_SHROUD_DURATION,
            level,
        ));
        self.apply_ability_stat_mod(caster, kind, Some(caster), Ab::GHOST_SHROUD, dur);
        true
    }

    pub(crate) fn cast_reapers_scythe(&mut self, caster: Entity, level: usize, t: Target) -> bool {
        assert!(level < r::REAPERS_SCYTHE_HP_PER_KILL.len());
        let (ab, rng) = (Ab::REAPERS_SCYTHE, Some(r::REAPERS_SCYTHE_RANGE));
        let Some((on, false)) = self.resolve_ability_unit_target(caster, ab, t, rng, false) else {
            return false;
        };
        let per_hp = self
            .talented(caster, r::REAPERS_SCYTHE_DAMAGE_PER_HP_VALUE, level)
            .0;
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        self.cancel_action(on);
        let kind = Mk::ReapersScythe {
            level: level as u8,
            damage_per_hp_milli: per_hp.clamp(0, i32::from(u16::MAX)) as u16,
            damage_amp_bp: amp,
        };
        self.apply_ability_mod(
            on,
            kind,
            Some(caster),
            ab,
            Some(r::REAPERS_SCYTHE_DEBUFF_TICKS),
        );
        true
    }

    pub(crate) fn tick_reapers_scythe(&mut self, entity: Entity, m: Modifier) {
        let Mk::ReapersScythe {
            damage_per_hp_milli: per_hp,
            damage_amp_bp: amp,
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
        let dmg = bota_core::reapers_scythe_damage(max_hp, cur_hp, i32::from(per_hp));
        if dmg > 0 {
            self.push_spell_hit(
                m.source,
                Ab::REAPERS_SCYTHE,
                entity,
                dmg,
                DamageKind::Magical,
                amp,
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
            || self.broken(necro)
        {
            return;
        }
        let stacks = if self.is_primary_hero(fall.root) {
            r::SADIST_HERO_MULTIPLIER
        } else {
            1
        };
        let regen_milli = bota_core::sadist_regen_milli(self.level.get(necro).map_or(1, |l| l.0));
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

    pub(crate) fn cast_death_seeker(&mut self, caster: Entity, target: Target) -> bool {
        if !self.has_shard(caster) && !self.item_wave_c.reflecting {
            return false;
        }
        let ab = Ab::DEATH_SEEKER;
        let rng = Some(r::DEATH_SEEKER_RANGE);
        let Some((on, _)) = self.resolve_ability_unit_target(caster, ab, target, rng, false) else {
            return false;
        };
        let (Some(from), Some(to), Some(side)) = (
            self.pos(caster),
            self.pos(on),
            self.team.get(caster).copied(),
        ) else {
            return false;
        };
        if on == caster {
            return false;
        }
        let payload = Tp::DeathSeeker {
            death_pulse_level: self.carried_level(caster, Ab::DEATH_PULSE),
            ethereal_ticks: r::DEATH_SEEKER_ETHEREAL_TICKS as u16,
            magic_resist_cut_pct: r::DEATH_SEEKER_MAGIC_RESIST_CUT as u8,
            reflected: self.item_wave_c.reflecting,
        };
        let proj = Proj {
            owner: caster,
            target: on,
            last_pos: to,
            speed: r::DEATH_SEEKER_SPEED,
            disjointable: false,
            payload,
        };
        self.spawn_tracking_projectile(from, side, proj);
        self.apply_ability_mod(caster, Mk::DeathSeekerHide, Some(caster), ab, None);
        self.forget_walk(caster);
        self.ensure_stats(caster);
        true
    }

    pub(crate) fn release_death_seeker(&mut self, necro: Entity, at: Vec2) {
        self.remove_modifiers_where(necro, crate::game::RemovalReason::Replaced, |h| {
            h.kind == Mk::DeathSeekerHide
        });
        if !self.alive(necro) {
            return;
        }
        if let (Some(def), Some(side)) =
            (self.def.get(necro).copied(), self.team.get(necro).copied())
        {
            let landed = self
                .resolve_landing_as(LandingBody::of_def(def.0, side), at)
                .at;
            if let Some(t) = self.transform.get_mut(necro) {
                t.pos = landed;
            }
        }
        self.ensure_stats(necro);
    }

    pub(crate) fn death_seeker_impact(&mut self, missile: Entity, proj: Proj) {
        let Tp::DeathSeeker {
            death_pulse_level: dp_lvl,
            ethereal_ticks: eth_ticks,
            magic_resist_cut_pct: mr_cut,
            reflected,
        } = proj.payload
        else {
            return;
        };
        let (ab, t) = (Ab::DEATH_SEEKER, proj.target);
        self.emit_projectile_landed(
            missile,
            Inflictor::Ability(ab),
            proj.owner,
            t,
            proj.last_pos,
        );
        self.release_death_seeker(proj.owner, proj.last_pos);
        if self.alive(t) && !self.stats.get(t).is_some_and(|s| s.invulnerable) {
            let ally = self.team.get(proj.owner) == self.team.get(t);
            let source_team = self.team.get(missile).copied().unwrap_or(Team::Neutral);
            if !ally && !reflected {
                self.reflect_ability_if_echo_shell(
                    proj.owner,
                    ab,
                    1,
                    Target::Unit(crate::game::wire_id(t)),
                );
            }
            if !ally && self.try_spell_block(t, source_team) {
                return;
            }
            if ally || !self.is_spell_blocked(t, false) {
                let kind = Mk::Ethereal {
                    pct: i32::from(mr_cut),
                };
                self.apply_ability_stat_mod(
                    t,
                    kind,
                    Some(proj.owner),
                    ab,
                    Some(u32::from(eth_ticks)),
                );
            }
        }
        if dp_lvl > 0 && self.alive(proj.owner) {
            let origin = self.pos(proj.owner).unwrap_or(proj.last_pos);
            self.emit_death_pulse(proj.owner, usize::from(dp_lvl - 1), origin);
        }
    }

    pub(crate) fn tick_necrophos(&mut self) {
        for unit in self.entities.iter().collect::<Vec<_>>() {
            if !self.can_emit_aura(unit) || self.is_death_seeker_hidden(unit) {
                continue;
            }
            let (Some(at), Some(side)) = (self.pos(unit), self.team.get(unit).copied()) else {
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
                let kind = Mk::StatBuff {
                    effect: EffectId::NECROPHOS_GHOST_SHROUD_AURA,
                    buff: Buff::of(Stat::MovePct, [-i32::from(slow); 4]),
                    undispellable: false,
                };
                for foe in self.area_enemies(at, side, self.widened_of(unit, rad), false) {
                    if !self.is_spell_blocked(foe, false) {
                        self.apply_ability_mod(foe, kind, Some(unit), Ab::GHOST_SHROUD, Some(2));
                    }
                }
            }
            let hs = self.carried_level(unit, Ab::HEARTSTOPPER_AURA);
            if hs > 0 {
                self.apply_heartstopper_aura(unit, at, side, usize::from(hs - 1));
            }
        }
    }

    fn apply_heartstopper_aura(&mut self, unit: Entity, at: Vec2, side: Team, idx: usize) {
        let idx = idx.min(r::HEARTSTOPPER_DECAY_MILLI_PCT.len() - 1);
        let decay = r::HEARTSTOPPER_DECAY_MILLI_PCT[idx];
        let cut = self
            .talented(unit, r::HEARTSTOPPER_HEAL_REDUCTION_VALUE, idx)
            .int();
        let scepter = self
            .talented(unit, r::HEARTSTOPPER_REGEN_TO_DAMAGE_VALUE, idx)
            .int();
        let raw = self.stats.get(unit).map_or(0, |s| s.hp_regen.raw);
        let bonus = bota_core::heartstopper_scepter_dps_milli(raw, scepter);
        let reach = self.widened_of(unit, r::HEARTSTOPPER_RADIUS);
        let inf = Some(Inflictor::Ability(Ab::HEARTSTOPPER_AURA));
        for foe in self.area_enemies(at, side, reach, true) {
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
                Modifier {
                    breakable: true,
                    ..Modifier::new(kind, Some(unit), inf, Some(2))
                },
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
            || !dt.is_multiple_of(r::HEARTSTOPPER_TICK_TICKS)
        {
            return;
        }
        let max_hp = self.stats.get(entity).map_or(0, |s| s.max_hp.to_int());
        let dmg = bota_core::heartstopper_tick_damage(max_hp, decay, bonus);
        if dmg > 0 {
            let inf = Some(Inflictor::Ability(Ab::HEARTSTOPPER_AURA));
            let hit = Hit::spell(
                m.source,
                inf,
                entity,
                dmg,
                DamageKind::Magical,
                r::NOMINAL_BP,
            );
            self.hits
                .push_back(hit.with_removal(true).with_pierces_immunity(true));
        }
    }
}

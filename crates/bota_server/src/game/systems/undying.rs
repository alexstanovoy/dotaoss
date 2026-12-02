//! Undying (`npc_dota_hero_undying`):
//! - Q — Decay (`undying_decay`)
//! - W — Soul Rip (`undying_soul_rip`)
//! - E — Tombstone (`undying_tombstone`) + Shard Grab Ally bunker + Deathlust Zombies
//! - D (Shard) — Undying Bite (`undying_bite`)
//! - Innate — Ceaseless Dirge (`undying_ceaseless_dirge`)
//! - R — Flesh Golem (`undying_flesh_golem`)

use bota_core::heroes::undying::{TOMBSTONE_UNIT, TOMBSTONE_ZOMBIE_UNIT};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, QUARTERS_A_PIP, StatDelta, move_towards,
    rules as r,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind, Vec2,
};

use crate::engine::Entity;
use crate::game::{Def, Modifier, RemovalReason, StatBonus, UnitOrder, World};
use bota_core::heroes::undying::data::{
    UNDYING_BITE_V, UNDYING_CEASELESS_DIRGE_V, UNDYING_DECAY_V, UNDYING_FLESH_GOLEM_V,
    UNDYING_SOUL_RIP_V, UNDYING_TOMBSTONE_V,
};

impl World {
    /// Whether `entity` is an Undying Tombstone summon.
    pub(crate) fn is_tombstone_unit(&self, entity: Entity) -> bool {
        self.def
            .get(entity)
            .is_some_and(|Def(d)| core::ptr::eq(*d, &TOMBSTONE_UNIT))
    }

    /// Whether `entity` is an Undying Tombstone Zombie summon.
    pub(crate) fn is_tombstone_zombie(&self, entity: Entity) -> bool {
        self.def
            .get(entity)
            .is_some_and(|Def(d)| core::ptr::eq(*d, &TOMBSTONE_ZOMBIE_UNIT))
    }

    /// Q — Decay: AoE Magical damage (2x vs creeps) and temporary Strength steal from enemy heroes.
    pub(crate) fn cast_decay(&mut self, u: Entity, lvl: usize, target: Target) -> bool {
        let Some((_from, to, _side)) = self.validate_point_cast(u, Ab::DECAY, target, None) else {
            return false;
        };
        let d = &UNDYING_DECAY_V;
        let radius = self.lv_int(u, &d.radius, lvl);
        let base_dmg = self.lv_int(u, &d.decay_damage, lvl);
        let creep_mult = self.lv_int(u, &d.creep_damage_multiplier, lvl).max(1);
        let str_steal = self.lv_int(u, &d.str_steal, lvl).max(0) as u16;
        let dur = self.lv_ticks(u, &d.decay_duration, lvl);
        let amp = self.outgoing_spell_amp_bp(Some(u), Dk::Magical);
        let enemies = self.enemy_area_targets(u, to, radius, true);
        let mut total_stolen: u16 = 0;
        for &v in &enemies {
            if self.is_non_illusion_hero(v)
                && !self.blocks_instant_effect(v, false)
                && str_steal > 0
            {
                self.put_decay_steal(v, u, Ef::DECAY_DEBUFF, -i32::from(str_steal), dur);
                total_stolen = total_stolen.saturating_add(str_steal);
            }
        }
        if total_stolen > 0 {
            self.put_decay_steal(u, u, Ef::DECAY_BUFF, i32::from(total_stolen), dur);
        }
        for v in enemies {
            let dmg = if self.is_hero(v) {
                base_dmg
            } else {
                base_dmg * creep_mult
            };
            self.push_spell_hit(Some(u), Ab::DECAY, v, dmg, Dk::Magical, amp);
        }
        true
    }

    /// One Decay's Strength steal on `unit`, `strength` up or down for `ticks`. Every cast's steal
    /// runs out on its own clock, as each of Dota's Decay instances does: a recast refreshes none
    /// of the earlier ones.
    fn put_decay_steal(
        &mut self,
        unit: Entity,
        undying: Entity,
        effect: Ef,
        strength: i32,
        ticks: u32,
    ) {
        let kind = Mk::StatMod {
            effect,
            dispel: CoreDispel::No,
            stackable: true,
            delta: StatDelta {
                str_delta: strength.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        let decay = Some(Inflictor::Ability(Ab::DECAY));
        let steal = Modifier::new(kind, Some(undying), decay, Some(ticks));
        self.put_stat_modifier(unit, steal);
    }

    /// Each independent steal contributes its Strength to one visible Decay counter.
    pub(crate) fn decay_counter_strength(kind: Mk) -> Option<u32> {
        match kind {
            Mk::StatMod {
                effect: Ef::DECAY_BUFF | Ef::DECAY_DEBUFF,
                delta,
                ..
            } => Some(u32::from(delta.str_delta.unsigned_abs())),
            _ => None,
        }
    }

    /// W — Soul Rip: draws non-lethal Magical HP Removal from up to `max_units` units around
    /// the target to heal an allied unit (or restore pip health on Tombstone) or damage an enemy unit.
    pub(crate) fn cast_soul_rip(&mut self, u: Entity, lvl: usize, target: Target) -> bool {
        let d = &UNDYING_SOUL_RIP_V;
        let Some(uc) = self.validate_unit_cast(u, Ab::SOUL_RIP, target, None, false) else {
            return false;
        };
        let Some(&t_kind) = self.kind.get(uc.target) else {
            return false;
        };
        let is_ally = self.team.get(uc.target) == Some(&uc.side);
        let is_tomb = self.is_tombstone_unit(uc.target);
        if bota_core::kind_def(t_kind).structure
            || t_kind == UnitKind::Courier
            || (t_kind == UnitKind::Ward && !(is_ally && is_tomb))
        {
            return false;
        }
        if !is_ally
            && !self.resolve_unit_spell_target(
                u,
                uc.target,
                Ab::SOUL_RIP,
                self.item_wave_c.reflecting,
            )
        {
            return true;
        }
        let inf = Inflictor::Ability(Ab::SOUL_RIP);
        let total = self.rip_soul_sources(u, uc.target, uc.to, lvl);
        if is_ally && is_tomb {
            let pips = self.lv_int(u, &d.tombstone_heal, lvl).max(0);
            let add = Fixed::from_int(pips * QUARTERS_A_PIP);
            if let (Some(hp), Some(s)) = (self.health.get_mut(uc.target), self.stats.get(uc.target))
            {
                let before = hp.hp;
                hp.hp = (hp.hp + add).min(s.max_hp);
                let healed = (hp.hp - before).to_int();
                if healed > 0 {
                    self.tell_healed((u, inf), uc.target, healed, 0);
                }
            }
        } else if is_ally {
            if total > 0 {
                let healed = super::restoration::heal_from(
                    Some(u),
                    uc.target,
                    Fixed::from_int(total),
                    None,
                    &self.stats,
                    &mut self.health,
                    &mut self.modifiers,
                )
                .to_int();
                if healed > 0 {
                    self.tell_healed((u, inf), uc.target, healed, 0);
                }
            }
        } else if total > 0 {
            let amp = self.outgoing_spell_amp_bp(Some(u), Dk::Magical);
            self.push_spell_hit(Some(u), Ab::SOUL_RIP, uc.target, total, Dk::Magical, amp);
        }
        true
    }

    fn rip_soul_sources(&mut self, u: Entity, target: Entity, center: Vec2, lvl: usize) -> i32 {
        let d = &UNDYING_SOUL_RIP_V;
        let radius = self.widened_of(u, self.lv_int(u, &d.radius, lvl));
        let max_units = self.lv_int(u, &d.max_units, lvl).max(0) as usize;
        let dmg_per_unit = self.lv_int(u, &d.damage_per_unit, lvl).max(0);
        let inf = Inflictor::Ability(Ab::SOUL_RIP);
        let mut ripped = Vec::new();
        for e in self.entities.iter() {
            if ripped.len() >= max_units {
                break;
            }
            if e == u || e == target || !self.alive(e) || self.is_out_of_world(e) {
                continue;
            }
            if self.stats.get(e).is_some_and(|s| s.invulnerable) {
                continue;
            }
            let Some(&k) = self.kind.get(e) else {
                continue;
            };
            if !(k == UnitKind::Hero || bota_core::kind_def(k).creep) {
                continue;
            }
            if self.pos(e).is_some_and(|p| center.within(p, radius)) {
                ripped.push(e);
            }
        }
        let count = ripped.len() as i32;
        for e in ripped {
            if dmg_per_unit > 0 {
                self.push_sparing(Some(u), e, dmg_per_unit, Dk::Magical, Some(inf), true);
            }
        }
        count * dmg_per_unit
    }

    /// E — Tombstone: summons a Tombstone at target point (or bunkers an allied hero with Shard).
    pub(crate) fn cast_tombstone(&mut self, u: Entity, lvl: usize, target: Target) -> bool {
        let Some((_from, to, side)) = self.validate_point_cast(u, Ab::TOMBSTONE, target, None)
        else {
            return false;
        };
        let tomb = self.spawn_tombstone_at(u, lvl, to);
        if self.has_shard(u)
            && let Target::Unit(wid) = target
            && let Some(ally) = self.of_wire(wid)
            && ally != u
            && self.alive(ally)
            && self.is_non_illusion_hero(ally)
            && self.team.get(ally) == Some(&side)
            && !self.has_tombstone_bunker_cd(ally)
        {
            self.bunker_ally_in_tombstone(tomb, ally);
        }
        true
    }

    fn has_tombstone_bunker_cd(&self, u: Entity) -> bool {
        self.modifiers.get(u).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == Ef::TOMBSTONE_BUNKER_CD)
        })
    }

    pub(crate) fn bunker_ally_in_tombstone(&mut self, tomb: Entity, ally: Entity) {
        let dur = self
            .modifiers
            .get(tomb)
            .and_then(|m| {
                m.active()
                    .find(|h| h.kind == Mk::TimedLife)
                    .and_then(|h| h.ticks_left)
            })
            .unwrap_or(900);
        let bunker = Mk::StatMod {
            effect: Ef::TOMBSTONE_BUNKER,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::INVULNERABLE.and(ModFlags::PHASED),
        };
        self.cancel_action(ally);
        self.order_cast_off(ally);
        self.apply_ability_mod(
            ally,
            bunker,
            Some(tomb),
            Ab::TOMBSTONE,
            Some(dur.saturating_add(2)),
        );
        if let Some(at) = self.pos(tomb)
            && let Some(tr) = self.transform.get_mut(ally)
        {
            tr.pos = at;
        }
        self.set_order(ally, UnitOrder::Idle);
        self.forget_walk(ally);
        self.ensure_stats(ally);
    }

    pub(crate) fn eject_from_tombstone(&mut self, ally: Entity, stun_penalty: bool) {
        let tomb = self.modifiers.get(ally).and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == Ef::TOMBSTONE_BUNKER)
                .and_then(|h| h.source)
        });
        let origin = tomb.and_then(|t| self.pos(t)).or_else(|| self.pos(ally));
        self.remove_modifiers_where(ally, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::TOMBSTONE_BUNKER
        });
        if let Some(from) = origin {
            let landing = self.resolve_landing_for(ally, from);
            if let Some(tr) = self.transform.get_mut(ally) {
                tr.pos = landing.at;
            }
            self.forget_walk(ally);
        }
        let cd_ticks = self
            .lv_ticks(ally, &UNDYING_TOMBSTONE_V.tombstone_bunker_cd, 0)
            .max(60);
        let cd_mod = Mk::StatMod {
            effect: Ef::TOMBSTONE_BUNKER_CD,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(ally, cd_mod, tomb, Ab::TOMBSTONE, Some(cd_ticks));
        if stun_penalty {
            let stun_ticks = self
                .lv_ticks(ally, &UNDYING_TOMBSTONE_V.tombstone_stun_penalty, 0)
                .max(60);
            self.apply_ability_mod(ally, Mk::Stunned, tomb, Ab::TOMBSTONE, Some(stun_ticks));
        }
        self.ensure_stats(ally);
    }

    pub(crate) fn spawn_tombstone_at(&mut self, u: Entity, lvl: usize, at: Vec2) -> Entity {
        let d = &UNDYING_TOMBSTONE_V;
        let dur = self.lv_ticks(u, &d.duration, lvl);
        let hits = self.lv_int(u, &d.tombstone_health, lvl).max(1) as u16;
        let tomb =
            self.spawn_timed_summon(u, Ab::TOMBSTONE, &TOMBSTONE_UNIT, at, dur, Some(hits), 4);
        self.spawn_tombstone_zombies(u, tomb, lvl);
        tomb
    }

    pub(crate) fn spawn_tombstone_zombies(&mut self, u: Entity, tomb: Entity, lvl: usize) {
        let Some(center) = self.alive(tomb).then(|| self.pos(tomb)).flatten() else {
            return;
        };
        let Some(side) = self.team.get(u).copied() else {
            return;
        };
        let d = &UNDYING_TOMBSTONE_V;
        let radius = self.lv_int(u, &d.radius, lvl);
        let z_hits = self.lv_int(u, &d.zombie_health, lvl).max(1) as u16;
        let rem = self
            .modifiers
            .get(tomb)
            .and_then(|m| {
                m.active()
                    .find(|h| h.kind == Mk::TimedLife)
                    .and_then(|h| h.ticks_left)
            })
            .unwrap_or(450);
        let enemies = self.enemy_area_targets(u, center, radius, true);
        for v in enemies {
            if self
                .kind
                .get(v)
                .is_some_and(|&k| k == UnitKind::Ward || k == UnitKind::Courier)
            {
                continue;
            }
            if !self.shows(side, v) {
                continue;
            }
            self.spawn_zombie_for_target(u, v, rem, z_hits);
        }
    }

    pub(crate) fn spawn_zombie_for_target(
        &mut self,
        u: Entity,
        target: Entity,
        dur: u32,
        hits: u16,
    ) -> Option<Entity> {
        let at = self.pos(target)?;
        let z = self.spawn_timed_summon(
            u,
            Ab::UNDYING_BITE,
            &TOMBSTONE_ZOMBIE_UNIT,
            at,
            dur.max(1),
            Some(hits.max(1)),
            24,
        );
        let bonus_dmg = self.lv_int(u, &UNDYING_TOMBSTONE_V.zombie_bonus_damage, 0);
        if bonus_dmg > 0 {
            let max_hp = self.stat_bonus.get(z).map_or(0, |b| b.max_hp);
            self.stat_bonus.insert(
                z,
                StatBonus {
                    max_hp,
                    damage: bonus_dmg,
                },
            );
            self.ensure_stats(z);
        }
        self.set_target(z, target);
        self.set_order(
            z,
            UnitOrder::Attack {
                target,
                last_seen: at,
            },
        );
        Some(z)
    }

    /// D (Shard) — Undying Bite: lunges toward an enemy unit, deals Physical damage, slows/reduces
    /// target damage, and spawns a 3-pip Zombie (`3s` vs heroes, `20s` vs creeps).
    pub(crate) fn cast_undying_bite(&mut self, u: Entity, lvl: usize, target: Target) -> bool {
        if !self.has_shard(u) {
            return false;
        }
        let d = &UNDYING_BITE_V;
        let Some(uc) = self.validate_unit_cast(u, Ab::UNDYING_BITE, target, None, false) else {
            return false;
        };
        let dist = self.lv_int(u, &d.lunge_distance, lvl).max(0);
        if dist > 0 {
            let step = move_towards(uc.from, uc.to, r::units(dist));
            let landing = self.resolve_landing_for(u, step);
            if let Some(tr) = self.transform.get_mut(u) {
                tr.pos = landing.at;
            }
            self.forget_walk(u);
        }
        let dmg = self.lv_int(u, &d.damage, lvl);
        let amp = self.outgoing_spell_amp_bp(Some(u), Dk::Physical);
        self.push_spell_hit(Some(u), Ab::UNDYING_BITE, uc.target, dmg, Dk::Physical, amp);
        let z_dur = if self.is_hero(uc.target) {
            self.lv_ticks(u, &d.zombie_duration, lvl)
        } else {
            self.lv_ticks(u, &d.creep_zombie_duration, lvl)
        }
        .max(30);
        let z_hits = self.lv_int(u, &d.zombie_health, lvl).max(1) as u16;
        let z_slow = self.lv_int(u, &d.zombie_slow, lvl).abs();
        let z_dmg_red = self.lv_int(u, &d.zombie_damage_reduction, lvl).abs();
        if z_slow > 0 || z_dmg_red > 0 {
            let bite_debuff = Mk::StatMod {
                effect: Ef::TOMBSTONE_ZOMBIE_DEATHLUST,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: -(z_slow as i16),
                    damage_pct: -(z_dmg_red as i16),
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            };
            self.apply_ability_stat_mod(
                uc.target,
                bite_debuff,
                Some(u),
                Ab::UNDYING_BITE,
                Some(z_dur),
            );
        }
        self.spawn_zombie_for_target(u, uc.target, z_dur, z_hits);
        true
    }

    /// R — Flesh Golem: transforms Undying for 40s, granting percentage Strength, MS, and plague attacks.
    pub(crate) fn cast_flesh_golem(&mut self, u: Entity, lvl: usize) -> bool {
        if !self.alive(u) {
            return false;
        }
        let d = &UNDYING_FLESH_GOLEM_V;
        let dur = self.lv_ticks(u, &d.duration, lvl);
        let ms = self.lv_int(u, &d.movement_bonus, lvl);
        let buff = Mk::StatMod {
            effect: Ef::FLESH_GOLEM,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                move_speed: ms as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.apply_ability_stat_mod(u, buff, Some(u), Ab::FLESH_GOLEM, Some(dur));
        true
    }

    /// Per-tick Undying update: periodic Tombstone zombie waves and Shard bunker maintenance.
    pub(crate) fn tick_undying(&mut self) {
        let mut waves = Vec::new();
        for s in &self.timed_summons.0 {
            if s.ability == Ab::TOMBSTONE && self.alive(s.entity) {
                let Some((left, total)) = self.modifiers.get(s.entity).and_then(|m| {
                    m.active()
                        .find(|h| h.kind == Mk::TimedLife)
                        .and_then(|h| h.ticks_left.zip(h.ticks_total))
                }) else {
                    continue;
                };
                let elapsed = total.saturating_sub(left);
                let lvl = usize::from(self.carried_level(s.owner, Ab::TOMBSTONE).max(1) - 1).min(3);
                let interval = self
                    .lv_ticks(s.owner, &UNDYING_TOMBSTONE_V.zombie_interval, lvl)
                    .max(1);
                if elapsed > 0 && elapsed.is_multiple_of(interval) {
                    waves.push((s.owner, s.entity, lvl));
                }
            }
        }
        for (owner, tomb, lvl) in waves {
            self.spawn_tombstone_zombies(owner, tomb, lvl);
        }

        let mut eject = Vec::new();
        for e in self.entities.iter() {
            let Some((tomb, left, total)) = self.modifiers.get(e).and_then(|m| {
                m.active().find_map(|h| {
                    (h.kind.effect_id() == Ef::TOMBSTONE_BUNKER).then_some((
                        h.source,
                        h.ticks_left.unwrap_or(0),
                        h.ticks_total.unwrap_or(0),
                    ))
                })
            }) else {
                continue;
            };
            let tomb_alive = tomb.is_some_and(|t| self.alive(t));
            let wants_exit = total.saturating_sub(left) >= 60
                && self.orders.get(e).is_some_and(|o| {
                    o.pending.is_some()
                        || o.immediate.is_some()
                        || !matches!(o.current, UnitOrder::Idle | UnitOrder::Stand)
                });
            if !tomb_alive || wants_exit {
                let destroyed = tomb.is_some_and(|t| {
                    !self.alive(t) && self.health.get(t).is_some_and(|h| h.hp <= Fixed::ZERO)
                });
                eject.push((e, destroyed && !wants_exit));
            }
        }
        for (ally, stun) in eject {
            self.eject_from_tombstone(ally, stun);
        }
    }

    /// Applies Flesh Golem plague/zombie procs and Tombstone Zombie Deathlust slow/frenzy on attack.
    pub(crate) fn on_attack_landed_undying(&mut self, by: Entity, on: Entity) {
        if !self.alive(on)
            || self.kind.get(on).is_some_and(|&k| {
                bota_core::kind_def(k).structure || k == UnitKind::Ward || k == UnitKind::Courier
            })
        {
            return;
        }
        if !self.wears_illusion(by)
            && self
                .modifiers
                .get(by)
                .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::FLESH_GOLEM))
        {
            self.apply_flesh_golem_attack(by, on);
        }

        if self.is_tombstone_zombie(by) {
            self.add_modifier_stacks(
                on,
                Some(by),
                Some(Inflictor::Ability(Ab::TOMBSTONE)),
                Ef::TOMBSTONE_ZOMBIE_DEATHLUST,
                CoreDispel::Basic,
                1,
                50,
                StatDelta {
                    move_speed_pct: -5,
                    ..StatDelta::ZERO
                },
                Some(75),
            );
            self.ensure_stats(on);

            let low_hp = self
                .health
                .get(on)
                .zip(self.stats.get(on))
                .is_some_and(|(h, s)| {
                    s.max_hp > Fixed::ZERO
                        && i64::from(h.hp.raw) * 100 < i64::from(s.max_hp.raw) * 40
                });
            if low_hp {
                let owner = self
                    .timed_summons
                    .0
                    .iter()
                    .find(|s| s.entity == by)
                    .map(|s| s.owner);
                let tomb_lvl = owner.map_or(0, |u| {
                    usize::from(self.carried_level(u, Ab::TOMBSTONE).max(1) - 1).min(3)
                });
                let bonus_ms = [35i16, 40, 45, 50][tomb_lvl];
                let bonus_as = [50i16, 60, 70, 80][tomb_lvl];
                let frenzy = Mk::StatMod {
                    effect: Ef::TOMBSTONE_ZOMBIE_DEATHLUST,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: bonus_ms,
                        attack_speed: bonus_as,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                };
                self.apply_ability_stat_mod(by, frenzy, Some(by), Ab::TOMBSTONE, Some(75));
            }
        }
    }

    fn apply_flesh_golem_attack(&mut self, by: Entity, on: Entity) {
        let lvl = usize::from(self.carried_level(by, Ab::FLESH_GOLEM).max(1) - 1).min(2);
        let d = &UNDYING_FLESH_GOLEM_V;
        let slow = self.lv_int(by, &d.slow, lvl).abs();
        let amp = self.lv_int(by, &d.damage_amp, lvl);
        let dur = self.lv_ticks(by, &d.slow_duration, lvl);
        let plague = Mk::StatMod {
            effect: Ef::FLESH_GOLEM_PLAGUE,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -(slow as i16),
                incoming_damage_pct: amp as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.apply_ability_stat_mod(on, plague, Some(by), Ab::FLESH_GOLEM, Some(dur));
        if self.lv_int(by, &d.spawn_zombie_on_attack, lvl) > 0 {
            let z_dur = self.lv_ticks(by, &d.zombie_duration, lvl).max(30);
            self.spawn_zombie_for_target(by, on, z_dur, 1);
        }
    }

    /// Handles Tombstone destruction bunker ejection and L25 "Tombstone on Death" talent.
    pub(crate) fn on_death_undying(&mut self, entity: Entity) {
        if self.is_tombstone_unit(entity) {
            let bunkered: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&e| {
                    self.modifiers.get(e).is_some_and(|m| {
                        m.active().any(|h| {
                            h.kind.effect_id() == Ef::TOMBSTONE_BUNKER && h.source == Some(entity)
                        })
                    })
                })
                .collect();
            for ally in bunkered {
                self.eject_from_tombstone(ally, true);
            }
            return;
        }
        if self.is_non_illusion_hero(entity)
            && self.carried_level(entity, Ab::TOMBSTONE) > 0
            && self.has_bonus_key(entity, "special_bonus_unique_undying_3")
            && let Some(at) = self.pos(entity)
        {
            let lvl = usize::from(self.carried_level(entity, Ab::TOMBSTONE) - 1).min(3);
            self.spawn_tombstone_at(entity, lvl, at);
        }
    }

    /// Innate Ceaseless Dirge: when off cooldown, triggers rapid fountain respawn on death.
    pub(crate) fn adjust_respawn_ceaseless_dirge(
        &mut self,
        entity: Entity,
        index: usize,
        wait: u32,
    ) -> (u32, bool) {
        if self.carried_level(entity, Ab::CEASELESS_DIRGE) == 0 || self.wears_illusion(entity) {
            return (wait, false);
        }
        let ready = self.abilities.get(entity).is_some_and(|b| {
            b.slots
                .iter()
                .any(|s| s.id == Ab::CEASELESS_DIRGE && s.level > 0 && s.cooldown == 0)
        });
        if !ready {
            return (wait, false);
        }
        // Ceaseless Dirge takes no cooldown reduction: its authored wait, whatever the rate.
        let cd = if self.wtf {
            0
        } else {
            bota_core::ability_cooldown(Ab::CEASELESS_DIRGE, 1)
        };
        if let Some(b) = self.abilities.get_mut(entity)
            && let Some(slot) = b.slots.iter_mut().find(|s| s.id == Ab::CEASELESS_DIRGE)
        {
            slot.cooldown = cd;
        }
        let delay = self
            .lv_ticks(entity, &UNDYING_CEASELESS_DIRGE_V.respawn_delay, 0)
            .max(1);
        self.seats[index].respawn_spot.at = None;
        (wait.min(delay), true)
    }

    /// Whether `seat` is dead and awaiting Undying's Ceaseless Dirge 2.0s auto-respawn
    /// (`ECON-08`: blocks `Order::Buyback`).
    pub(crate) fn has_ceaseless_dirge_pending(&self, seat: &crate::game::Seat) -> bool {
        seat.dead()
            && seat.unit.is_some_and(|hero| {
                self.modifiers.get(hero).is_some_and(|m| {
                    m.active()
                        .any(|h| h.kind.effect_id() == Ef::CEASELESS_DIRGE_BUFF)
                })
            })
    }

    /// Marks a dead hero (after `lay_hero_down`) as respawning via Ceaseless Dirge.
    pub(crate) fn mark_ceaseless_dirge_pending(&mut self, entity: Entity, wait: u32) {
        let delay = self
            .lv_ticks(entity, &UNDYING_CEASELESS_DIRGE_V.respawn_delay, 0)
            .max(60);
        let buff = Mk::StatMod {
            effect: Ef::CEASELESS_DIRGE_BUFF,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(
            entity,
            buff,
            Some(entity),
            Ab::CEASELESS_DIRGE,
            Some(wait.saturating_add(delay)),
        );
    }

    /// Refreshes `Ef::CEASELESS_DIRGE_BUFF` to exact `respawn_delay` (`2.0s = 60 ticks`) on respawn
    /// ONLY when the respawn was triggered by Ceaseless Dirge.
    pub(crate) fn on_hero_respawn_undying(&mut self, index: usize) {
        let Some(hero) = self.seats.get(index).and_then(|s| s.unit) else {
            return;
        };
        if !self.alive(hero) {
            return;
        }
        let pending = self.modifiers.get(hero).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == Ef::CEASELESS_DIRGE_BUFF)
        });
        if !pending {
            return;
        }
        let dur = self
            .lv_ticks(hero, &UNDYING_CEASELESS_DIRGE_V.respawn_delay, 0)
            .max(60);
        let buff = Mk::StatMod {
            effect: Ef::CEASELESS_DIRGE_BUFF,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::NONE,
        };
        self.apply_ability_stat_mod(hero, buff, Some(hero), Ab::CEASELESS_DIRGE, Some(dur));
    }
}

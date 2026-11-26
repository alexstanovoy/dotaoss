//! Witch Doctor's abilities: Paralyzing Cask, Voodoo Restoration, Maledict,
//! Death Ward, Shard Voodoo Switcheroo, and innate Gris-Gris.

use bota_core::{ModifierKind, ability_def, kind_def, rules};
use bota_proto::{AbilityId, DamageKind, Fixed, Inflictor, ItemId, Target, Team, UnitKind, Vec2};

use crate::engine::Entity;
use crate::game::{
    CaskBounce, CooldownAdjust, DeathWard, GoldPool, Hit, Missed, Modifier, Purpose,
    TrackingPayload, TrackingProjectile, World,
};

const THIRD_MS_PER_TICK: u16 = 100;

#[inline]
fn dist_sq(a: Vec2, b: Vec2) -> i64 {
    let (dx, dy) = (
        i64::from(a.x.raw) - i64::from(b.x.raw),
        i64::from(a.y.raw) - i64::from(b.y.raw),
    );
    dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
}

impl World {
    pub(crate) fn is_switcheroo_hidden(&self, unit: Entity) -> bool {
        self.wears(unit, ModifierKind::VoodooSwitcheroo)
    }

    pub(crate) fn is_voodoo_restoration_on(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|m| {
            m.active()
                .any(|h| matches!(h.kind, ModifierKind::VoodooRestorationAura { .. }))
        })
    }

    /// Synchronizes Shard- and Scepter-granted ability slots (`granted_by_shard`,
    /// `granted_by_scepter`) with each hero's upgrade state.
    pub(crate) fn sync_shard_abilities(&mut self) {
        let ad = self.drafted_kits.enabled;
        let seats: Vec<_> = self
            .seats
            .iter()
            .filter_map(|s| s.unit.map(|u| (u, s.upgrades.shard, self.has_scepter(u))))
            .collect();
        for (hero, has_shard, has_scepter) in seats {
            let mut enable_lh = false;
            if let Some(book) = self.abilities.get_mut(hero) {
                if ad {
                    let existing: Vec<AbilityId> = book.slots.iter().map(|s| s.id).collect();
                    let is_tail_slot = |id: AbilityId| {
                        id == AbilityId::FREEZING_FIELD_STOP
                            || id == AbilityId::NOTHL_PROJECTION_END
                            || id == AbilityId::SIDE_GUNNER
                            || bota_core::ABILITIES[usize::from(id.0)].every_unit
                            || (bota_core::is_hero_innate(id)
                                && ability_def(id).is_none_or(|d| d.passive))
                    };
                    let is_passive_tail_slot = |id: AbilityId| {
                        id == AbilityId::SIDE_GUNNER
                            || bota_core::ABILITIES[usize::from(id.0)].every_unit
                            || (bota_core::is_hero_innate(id)
                                && ability_def(id).is_none_or(|d| d.passive))
                    };
                    for &id in &existing {
                        for &sub in bota_core::linked_sub_abilities(id) {
                            if !book.slots.iter().any(|s| s.id == sub) {
                                let pos = if matches!(
                                    sub,
                                    AbilityId::FREEZING_FIELD_STOP
                                        | AbilityId::NOTHL_PROJECTION_END
                                ) {
                                    book.slots
                                        .iter()
                                        .position(|s| is_passive_tail_slot(s.id))
                                        .unwrap_or(book.slots.len())
                                } else {
                                    book.slots
                                        .iter()
                                        .position(|s| is_tail_slot(s.id))
                                        .unwrap_or(book.slots.len())
                                };
                                book.slots.insert(
                                    pos,
                                    crate::game::AbilityState {
                                        id: sub,
                                        level: 0,
                                        cooldown: 0,
                                        auto_cast: false,
                                    },
                                );
                            }
                        }
                        if has_scepter
                            && let Some(scepter_sub) = bota_core::scepter_granted_ability(id)
                        {
                            for sub in std::iter::once(scepter_sub)
                                .chain(bota_core::linked_sub_abilities(scepter_sub).iter().copied())
                            {
                                if !book.slots.iter().any(|s| s.id == sub) {
                                    let pos = if sub == AbilityId::SIDE_GUNNER {
                                        book.slots
                                            .iter()
                                            .position(|s| is_passive_tail_slot(s.id))
                                            .unwrap_or(book.slots.len())
                                    } else {
                                        book.slots
                                            .iter()
                                            .position(|s| is_tail_slot(s.id))
                                            .unwrap_or(book.slots.len())
                                    };
                                    book.slots.insert(
                                        pos,
                                        crate::game::AbilityState {
                                            id: sub,
                                            level: 0,
                                            cooldown: 0,
                                            auto_cast: false,
                                        },
                                    );
                                }
                            }
                        }
                        if has_shard && let Some(shard_sub) = bota_core::shard_granted_ability(id) {
                            for sub in std::iter::once(shard_sub)
                                .chain(bota_core::linked_sub_abilities(shard_sub).iter().copied())
                            {
                                if !book.slots.iter().any(|s| s.id == sub) {
                                    let pos = book
                                        .slots
                                        .iter()
                                        .position(|s| is_tail_slot(s.id))
                                        .unwrap_or(book.slots.len());
                                    book.slots.insert(
                                        pos,
                                        crate::game::AbilityState {
                                            id: sub,
                                            level: 0,
                                            cooldown: 0,
                                            auto_cast: false,
                                        },
                                    );
                                }
                            }
                        }
                    }
                }
                let np_lvl = book
                    .slots
                    .iter()
                    .find(|s| s.id == AbilityId::NOTHL_PROJECTION)
                    .map(|s| s.level);
                let linked_levels: Vec<(AbilityId, u8)> = book
                    .slots
                    .iter()
                    .flat_map(|s| {
                        bota_core::linked_sub_abilities(s.id)
                            .iter()
                            .filter(|&&sub| {
                                !matches!(sub, AbilityId::RAZE_MID | AbilityId::RAZE_FAR)
                            })
                            .map(move |&sub| (sub, s.level))
                    })
                    .collect();
                for slot in &mut book.slots {
                    if let Some(def) = ability_def(slot.id) {
                        if def.granted_by_shard && def.granted_by_scepter && ad {
                            slot.level = u8::from(has_shard || has_scepter);
                        } else if def.granted_by_shard {
                            if slot.id == AbilityId::LIGHTNING_HANDS && slot.level == 0 && has_shard
                            {
                                enable_lh = true;
                            }
                            slot.level = if slot.id == AbilityId::THROUGH_THE_REALM {
                                if has_shard {
                                    if ad {
                                        np_lvl.unwrap_or(1).max(1)
                                    } else {
                                        np_lvl.unwrap_or(0)
                                    }
                                } else {
                                    0
                                }
                            } else {
                                u8::from(has_shard)
                            };
                        } else if def.granted_by_scepter
                            || (ad && slot.id == AbilityId::SIDE_GUNNER)
                        {
                            slot.level = u8::from(has_scepter);
                        } else if let Some(&(_, parent_lvl)) =
                            linked_levels.iter().find(|&&(sub, _)| sub == slot.id)
                        {
                            slot.level = parent_lvl.min(def.max_level);
                        }
                    }
                }
            }
            if enable_lh {
                self.enable_lightning_hands(hero);
            }
        }
    }

    fn cask_stun_ticks(&self, target: Entity) -> u16 {
        if self.kind.get(target) == Some(&UnitKind::Hero) {
            rules::PARALYZING_CASK_HERO_STUN_TICKS
        } else {
            rules::PARALYZING_CASK_CREEP_STUN_TICKS
        }
    }

    /// Casts Paralyzing Cask at an enemy hero or basic unit (non-disjointable bouncing projectile).
    pub(crate) fn cast_paralyzing_cask(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        assert!(level < rules::PARALYZING_CASK_BASE_DAMAGE.len());
        let ab = AbilityId::PARALYZING_CASK;
        let Some((on, false)) = self.resolve_ability_unit_target(
            caster,
            ab,
            target,
            Some(rules::PARALYZING_CASK_RANGE),
            false,
        ) else {
            return false;
        };
        let (Some(from), Some(to), Some(side)) = (
            self.pos(caster),
            self.pos(on),
            self.team.get(caster).copied(),
        ) else {
            return false;
        };
        let bounces = self
            .talented(caster, rules::PARALYZING_CASK_BOUNCES_VALUE, level)
            .int()
            .clamp(0, 255) as u8;
        let bounce_range = bota_core::widened(
            rules::PARALYZING_CASK_BOUNCE_RANGE,
            self.aoe_bonus_of(caster),
        );
        let proj = TrackingProjectile {
            owner: caster,
            target: on,
            last_pos: to,
            speed: rules::PARALYZING_CASK_SPEED,
            disjointable: false,
            payload: TrackingPayload::ParalyzingCask {
                bounces_left: bounces,
                bounce_index: 0,
                base_damage: rules::PARALYZING_CASK_BASE_DAMAGE[level],
                bounce_bonus_damage: rules::PARALYZING_CASK_BOUNCE_BONUS_DAMAGE,
                stun_ticks: self.cask_stun_ticks(on),
                bounce_range,
                bounce_delay_ticks: rules::PARALYZING_CASK_BOUNCE_DELAY_TICKS,
                damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical),
                source_team: side,
                primary: true,
                level: (level + 1) as u8,
                reflected: self.item_wave_c.reflecting,
            },
        };
        self.spawn_tracking_projectile(from, side, proj);
        true
    }

    /// Resolves a Paralyzing Cask impact and schedules its delayed bounce if bounces remain.
    pub(crate) fn paralyzing_cask_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::ParalyzingCask {
            bounces_left,
            bounce_index,
            base_damage,
            bounce_bonus_damage,
            stun_ticks,
            bounce_range,
            bounce_delay_ticks,
            damage_amp_bp,
            source_team,
            primary,
            level,
            reflected,
        } = proj.payload
        else {
            return;
        };
        let ab = AbilityId::PARALYZING_CASK;
        self.emit_projectile_landed(
            missile,
            Inflictor::Ability(ab),
            proj.owner,
            proj.target,
            proj.last_pos,
        );
        if primary
            && self.check_ability_spell_shield(
                proj.owner,
                proj.target,
                ab,
                level,
                source_team,
                reflected,
            )
        {
            return;
        }
        if !self.is_spell_blocked(proj.target, false) {
            let dmg =
                bota_core::paralyzing_cask_damage(base_damage, bounce_bonus_damage, bounce_index);
            self.push_spell_hit(
                Some(proj.owner),
                ab,
                proj.target,
                dmg,
                DamageKind::Magical,
                damage_amp_bp,
            );
            self.apply_ability_mod(
                proj.target,
                ModifierKind::Stunned,
                Some(proj.owner),
                ab,
                Some(u32::from(stun_ticks)),
            );
        }
        if bounces_left > 0 {
            let next = TrackingPayload::ParalyzingCask {
                bounces_left: bounces_left - 1,
                bounce_index: bounce_index.saturating_add(1),
                base_damage,
                bounce_bonus_damage,
                stun_ticks,
                bounce_range,
                bounce_delay_ticks,
                damage_amp_bp,
                source_team,
                primary: false,
                level,
                reflected,
            };
            if self.witch_doctor.cask_bounces.len() >= crate::game::MAX_CASK_BOUNCES {
                self.witch_doctor.cask_bounces.remove(0);
            }
            self.witch_doctor.cask_bounces.push(CaskBounce {
                owner: proj.owner,
                team: source_team,
                from_target: proj.target,
                pos: proj.last_pos,
                wait_ticks: bounce_delay_ticks,
                payload: next,
            });
        }
    }

    /// Toggles Voodoo Restoration ON/OFF (`IGNORE_CHANNEL` — never interrupts Death Ward).
    pub(crate) fn toggle_voodoo_restoration(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        if self.is_voodoo_restoration_on(caster) {
            self.voodoo_restoration_off(caster);
            return true;
        }
        let kind = ModifierKind::VoodooRestorationAura {
            level: level as u8,
            since: self.tick,
        };
        self.apply_ability_mod(
            caster,
            kind,
            Some(caster),
            AbilityId::VOODOO_RESTORATION,
            None,
        );
        self.refresh_voodoo_restoration_aura(caster, level as u8);
        true
    }

    pub(crate) fn voodoo_restoration_off(&mut self, owner: Entity) {
        self.remove_modifiers_where(owner, crate::game::RemovalReason::Replaced, |h| {
            matches!(h.kind, ModifierKind::VoodooRestorationAura { .. })
        });
    }

    /// Ticks Voodoo Restoration aura: pays upkeep mana every `0.33s` (`10` ticks) and refreshes
    /// `0.5s` (`15`-tick) lingering `VoodooRestorationHeal` buffs on allies in radius.
    pub(crate) fn tick_voodoo_restoration(&mut self, caster: Entity, level: u8, since: u32) {
        if !self.alive(caster) {
            return;
        }
        let elapsed = self.tick.saturating_sub(since);
        let idx = usize::from(level).min(rules::VOODOO_RESTORATION_HEAL_PER_SEC.len() - 1);
        if elapsed > 0 && elapsed.is_multiple_of(rules::VOODOO_RESTORATION_INTERVAL_TICKS) {
            let mps = self
                .talented(caster, rules::VOODOO_RESTORATION_MANA_PER_SEC_VALUE, idx)
                .0;
            if !self.wtf {
                let upkeep = Fixed::from_ratio(mps, 3000);
                if self.mana.get(caster).map_or(Fixed::ZERO, |m| m.mana) < upkeep {
                    self.voodoo_restoration_off(caster);
                    return;
                }
                if let Some(pool) = self.mana.get_mut(caster) {
                    pool.mana -= upkeep;
                }
            }
        }
        self.refresh_voodoo_restoration_aura(caster, level);
    }

    fn refresh_voodoo_restoration_aura(&mut self, caster: Entity, level: u8) {
        let (Some(at), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return;
        };
        let idx = usize::from(level).min(rules::VOODOO_RESTORATION_HEAL_PER_SEC.len() - 1);
        let radius = self.widened_of(caster, rules::VOODOO_RESTORATION_RADIUS);
        let heal_per_sec = rules::VOODOO_RESTORATION_HEAL_PER_SEC[idx];
        let bonus_pct = self
            .talented(caster, rules::VOODOO_RESTORATION_BONUS_HEAL_PCT_VALUE, idx)
            .int()
            .clamp(0, 255) as u8;
        let allies: Vec<_> = self
            .entities
            .iter()
            .filter(|&a| {
                self.alive(a)
                    && self.team.get(a) == Some(&side)
                    && self.kind.get(a).is_some_and(|&k| {
                        k == UnitKind::Hero
                            || (kind_def(k).struck_by_area_spells && k != UnitKind::Courier)
                    })
                    && !self.stats.get(a).is_some_and(|s| s.invulnerable)
                    && self.pos(a).is_some_and(|p| {
                        let hull = self.hull.get(a).map_or(Fixed::ZERO, |h| h.bound);
                        p.within(at, radius + hull)
                    })
            })
            .collect();
        let linger = Some(rules::VOODOO_RESTORATION_LINGER_TICKS);
        for ally in allies {
            let since = self
                .modifiers
                .get(ally)
                .and_then(|m| {
                    m.active().find_map(|h| match h.kind {
                        ModifierKind::VoodooRestorationHeal { since, .. }
                            if h.source == Some(caster) =>
                        {
                            Some(since)
                        }
                        _ => None,
                    })
                })
                .unwrap_or(self.tick);
            self.apply_ability_mod(
                ally,
                ModifierKind::VoodooRestorationHeal {
                    heal_per_sec,
                    bonus_pct,
                    since,
                },
                Some(caster),
                AbilityId::VOODOO_RESTORATION,
                linger,
            );
        }
    }

    /// Pulses Voodoo Restoration healing every `0.33s` (`10` ticks) while active or lingering.
    pub(crate) fn tick_voodoo_restoration_heal(
        &mut self,
        entity: Entity,
        heal_per_sec: i32,
        bonus_pct: u8,
        since: u32,
    ) {
        let elapsed = self.tick.saturating_sub(since);
        if elapsed == 0
            || !elapsed.is_multiple_of(rules::VOODOO_RESTORATION_INTERVAL_TICKS)
            || !self.alive(entity)
            || self.stats.get(entity).is_some_and(|s| s.invulnerable)
        {
            return;
        }
        let base = Fixed::from_ratio(heal_per_sec, 3);
        let bonus = if bonus_pct > 0 {
            Fixed::from_ratio(
                self.stats.get(entity).map_or(0, |s| s.max_hp.to_int()) * i32::from(bonus_pct),
                300,
            )
        } else {
            Fixed::ZERO
        };
        self.heal_entity(entity, base + bonus);
    }

    /// Casts Maledict in a `200`-radius AoE (widened by AoE), affecting enemy real heroes only.
    pub(crate) fn cast_maledict(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        assert!(level < rules::MALEDICT_DPS.len());
        let Target::Pos(center) = target else {
            return false;
        };
        let Some(side) = self
            .alive(caster)
            .then(|| self.team.get(caster).copied())
            .flatten()
        else {
            return false;
        };
        let radius = self.widened_of(caster, rules::MALEDICT_RADIUS);
        let dur = self
            .talented(caster, rules::MALEDICT_DURATION_VALUE, level)
            .secs()
            .ticks();
        let bursts = self
            .talented(caster, rules::MALEDICT_BURSTS_VALUE, level)
            .int()
            .clamp(1, 255) as u8;
        let interval = (dur / u32::from(bursts)).max(1) as u16;
        let spread_pct = self
            .talented(caster, rules::MALEDICT_SPREAD_PCT_VALUE, level)
            .int()
            .clamp(0, 100) as u8;
        let spread_radius = self
            .talented(caster, rules::MALEDICT_SPREAD_RADIUS_VALUE, level)
            .int();
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let dps = rules::MALEDICT_DPS[level];
        for victim in self.area_enemies(center, side, radius, false) {
            if self.is_real_hero(victim) {
                let kind = ModifierKind::Maledict {
                    dps,
                    burst_pct: rules::MALEDICT_BURST_PCT[level] as u8,
                    start_hp: self.health.get(victim).map_or(0, |h| h.hp.to_int()),
                    burst_interval: interval,
                    bursts_done: 0,
                    total_bursts: bursts,
                    since: self.tick,
                    damage_amp_bp: amp,
                    spread_on_death: spread_pct > 0 && spread_radius > 0,
                    spread_pct,
                    spread_radius,
                };
                self.apply_ability_mod(
                    victim,
                    kind,
                    Some(caster),
                    AbilityId::MALEDICT,
                    Some(dur + 1),
                );
                if dps / 2 > 0 {
                    self.push_spell_hit(
                        Some(caster),
                        AbilityId::MALEDICT,
                        victim,
                        dps / 2,
                        DamageKind::Magical,
                        amp,
                    );
                }
            }
        }
        true
    }

    /// Ticks Maledict: `0.5s` base Magical DoT + periodic lost-HP bursts.
    pub(crate) fn tick_maledict(&mut self, entity: Entity, modifier: Modifier) {
        let ModifierKind::Maledict {
            dps,
            burst_pct,
            start_hp,
            burst_interval,
            bursts_done,
            total_bursts,
            since,
            damage_amp_bp,
            ..
        } = modifier.kind
        else {
            return;
        };
        if !self.alive(entity) {
            return;
        }
        let (elapsed, ab) = (self.tick.saturating_sub(since), AbilityId::MALEDICT);
        if elapsed > 0
            && elapsed.is_multiple_of(rules::MALEDICT_DOT_INTERVAL_TICKS)
            && !self.is_spell_blocked(entity, false)
            && dps / 2 > 0
        {
            self.push_spell_hit(
                modifier.source,
                ab,
                entity,
                dps / 2,
                DamageKind::Magical,
                damage_amp_bp,
            );
        }
        let due = if modifier.ticks_left == Some(1) {
            total_bursts
        } else {
            (elapsed / u32::from(burst_interval.max(1))).min(u32::from(total_bursts)) as u8
        };
        if due > bursts_done {
            if !self.is_spell_blocked(entity, false) {
                let cur_hp = self.health.get(entity).map_or(0, |h| h.hp.to_int());
                let dmg = bota_core::maledict_burst_damage(start_hp, cur_hp, burst_pct);
                if dmg > 0 {
                    self.push_spell_hit(
                        modifier.source,
                        ab,
                        entity,
                        dmg,
                        DamageKind::Magical,
                        damage_amp_bp,
                    );
                }
            }
            if let Some(on_it) = self.modifiers.get_mut(entity)
                && let Some(held) = on_it
                    .0
                    .iter_mut()
                    .find(|h| h.kind == modifier.kind && h.source == modifier.source)
                && let ModifierKind::Maledict {
                    bursts_done: ref mut done,
                    ..
                } = held.kind
            {
                *done = due;
            }
        }
    }

    /// L20 left talent: spreads a `75%` strength/duration Maledict projectile (`1200` speed) on death.
    pub(crate) fn on_death_maledict_spread(&mut self, victim: Entity) {
        let Some(from) = self.pos(victim) else { return };
        let spreads: Vec<_> = self
            .modifiers
            .get(victim)
            .into_iter()
            .flat_map(|m| m.active())
            .filter_map(|h| match h.kind {
                ModifierKind::Maledict {
                    spread_on_death: true,
                    ..
                } => Some((
                    h.source?,
                    h.kind,
                    h.ticks_total.map(|t| t.saturating_sub(1)).unwrap_or(360),
                )),
                _ => None,
            })
            .collect();
        for (caster, kind, total_ticks) in spreads {
            let ModifierKind::Maledict {
                dps,
                burst_pct,
                total_bursts,
                damage_amp_bp,
                spread_pct,
                spread_radius,
                ..
            } = kind
            else {
                continue;
            };
            let Some(side) = self.team.get(caster).copied() else {
                continue;
            };
            let next = self
                .area_enemies(from, side, rules::units(spread_radius), false)
                .into_iter()
                .filter(|&e| e != victim && self.is_real_hero(e) && self.shows(side, e))
                .min_by_key(|&e| self.pos(e).map_or(i64::MAX, |p| dist_sq(p, from)));
            let Some((target, to)) = next.and_then(|t| Some((t, self.pos(t)?))) else {
                continue;
            };
            let pct = i32::from(spread_pct);
            let dur = ((i64::from(total_ticks) * i64::from(pct)) / 100).max(1) as u16;
            let proj = TrackingProjectile {
                owner: caster,
                target,
                last_pos: to,
                speed: rules::MALEDICT_SPREAD_SPEED,
                disjointable: false,
                payload: TrackingPayload::MaledictSpread {
                    dps: dps * pct / 100,
                    burst_pct: (i32::from(burst_pct) * pct / 100) as u8,
                    burst_interval: (u32::from(dur) / u32::from(total_bursts.max(1))).max(1) as u16,
                    total_bursts,
                    duration_ticks: dur,
                    damage_amp_bp,
                },
            };
            self.spawn_tracking_projectile(from, side, proj);
        }
    }

    pub(crate) fn maledict_spread_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::MaledictSpread {
            dps,
            burst_pct,
            burst_interval,
            total_bursts,
            duration_ticks,
            damage_amp_bp,
        } = proj.payload
        else {
            return;
        };
        let ab = AbilityId::MALEDICT;
        self.emit_projectile_landed(
            missile,
            Inflictor::Ability(ab),
            proj.owner,
            proj.target,
            proj.last_pos,
        );
        if self.alive(proj.target) && !self.is_spell_blocked(proj.target, false) {
            let kind = ModifierKind::Maledict {
                dps,
                burst_pct,
                start_hp: self.health.get(proj.target).map_or(0, |h| h.hp.to_int()),
                burst_interval,
                bursts_done: 0,
                total_bursts,
                since: self.tick,
                damage_amp_bp,
                spread_on_death: false,
                spread_pct: 0,
                spread_radius: 0,
            };
            self.apply_ability_mod(
                proj.target,
                kind,
                Some(proj.owner),
                ab,
                Some(u32::from(duration_ticks) + 1),
            );
            if dps / 2 > 0 {
                self.push_spell_hit(
                    Some(proj.owner),
                    ab,
                    proj.target,
                    dps / 2,
                    DamageKind::Magical,
                    damage_amp_bp,
                );
            }
        }
    }

    pub(crate) fn death_ward_begins(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let Target::Pos(pos) = target else {
            return None;
        };
        if !self.alive(caster) {
            return None;
        }
        self.spawn_death_ward(
            caster,
            pos,
            rules::DEATH_WARD_CHANNEL_TICKS as u16,
            bota_core::death_ward_interval_third_ms(0),
            false,
        );
        Some(CooldownAdjust::None)
    }

    pub(crate) fn death_ward_holds(&mut self, caster: Entity, _target: Target) -> bool {
        self.alive(caster)
            && self
                .witch_doctor
                .death_wards
                .iter()
                .any(|w| w.owner == caster && !w.from_switcheroo)
    }

    pub(crate) fn death_ward_ends(&mut self, caster: Entity, _target: Target) {
        self.witch_doctor
            .death_wards
            .retain(|w| !(w.owner == caster && !w.from_switcheroo));
    }

    /// Casts Shard-granted Voodoo Switcheroo: hides & makes WD invulnerable for `2.5s` while
    /// spawning a `-45` AS Death Ward at his position (uses L1 stats if Death Ward is unlearned).
    pub(crate) fn cast_voodoo_switcheroo(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) || !self.has_shard(caster) {
            return false;
        }
        let Some(pos) = self.pos(caster) else {
            return false;
        };
        let dur = rules::VOODOO_SWITCHEROO_DURATION_TICKS;
        self.disjoint(caster);
        self.cancel_action(caster);
        self.apply_ability_mod(
            caster,
            ModifierKind::VoodooSwitcheroo,
            Some(caster),
            AbilityId::VOODOO_SWITCHEROO,
            Some(dur),
        );
        self.spawn_death_ward(
            caster,
            pos,
            dur as u16,
            bota_core::death_ward_interval_third_ms(rules::VOODOO_SWITCHEROO_AS_REDUCTION),
            true,
        );
        self.refresh_stats_of(caster);
        true
    }

    fn spawn_death_ward(
        &mut self,
        caster: Entity,
        pos: Vec2,
        ticks_left: u16,
        interval_third_ms: u16,
        from_switcheroo: bool,
    ) {
        let Some(team) = self.team.get(caster).copied() else {
            return;
        };
        let lvl = usize::from(self.carried_level(caster, AbilityId::DEATH_WARD).max(1) - 1).min(2);
        let bounce = self
            .talented(caster, rules::DEATH_WARD_BOUNCE_RADIUS_VALUE, lvl)
            .int();
        if self.witch_doctor.death_wards.len() >= crate::game::MAX_DEATH_WARDS {
            self.witch_doctor.death_wards.remove(0);
        }
        self.witch_doctor.death_wards.push(DeathWard {
            owner: caster,
            team,
            pos,
            damage: self
                .talented(caster, rules::DEATH_WARD_DAMAGE_VALUE, lvl)
                .int(),
            range: rules::DEATH_WARD_ATTACK_RANGE[lvl],
            interval_third_ms,
            accum_third_ms: interval_third_ms,
            ticks_left,
            from_switcheroo,
            scepter_bounce_radius: if bounce > 0 {
                bota_core::widened(bounce, self.aoe_bonus_of(caster))
            } else {
                0
            },
            scepter_lifesteal_pct: self
                .talented(caster, rules::DEATH_WARD_SCEPTER_LIFESTEAL_VALUE, lvl)
                .int()
                .clamp(0, 100) as u8,
        });
    }

    /// Resolves a Death Ward Pure-damage attack (50% True Strike, Scepter bounce + 10% lifesteal).
    pub(crate) fn death_ward_shot_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::DeathWardShot {
            damage,
            scepter_lifesteal_pct,
            bounce_radius,
            hit_count,
            mut hit,
        } = proj.payload
        else {
            return;
        };
        let ab = AbilityId::DEATH_WARD;
        self.emit_projectile_landed(
            missile,
            Inflictor::Ability(ab),
            proj.owner,
            proj.target,
            proj.last_pos,
        );
        if !self.alive(proj.target)
            || self
                .stats
                .get(proj.target)
                .is_some_and(|s| s.invulnerable || s.ethereal)
        {
            return;
        }
        let evasion = self.stats.get(proj.target).map_or(0, |s| s.evasion.get());
        if evasion > 0 {
            let miss = (u64::from(evasion)
                * u64::from((100 - rules::DEATH_WARD_BONUS_ACCURACY_PCT).max(0) as u32)
                / 100) as u32;
            if self
                .rng
                .global(Purpose::HitOrder)
                .below(bota_core::Odds::WHOLE)
                < miss
            {
                self.missed.push_back(Missed {
                    source: Some(proj.owner),
                    target: proj.target,
                });
                return;
            }
        }
        let blow = Hit {
            attack: true,
            spell: false,
            reflected: true,
            pierces: true,
            ..Hit::spell(
                Some(proj.owner),
                Some(Inflictor::Ability(ab)),
                proj.target,
                damage,
                DamageKind::Pure,
                rules::NOMINAL_BP,
            )
            .with_pierces_immunity(true)
        };
        self.hits.push_back(blow);
        if scepter_lifesteal_pct > 0 && self.alive(proj.owner) {
            self.heal_entity(
                proj.owner,
                Fixed::from_ratio(damage * i32::from(scepter_lifesteal_pct), 100),
            );
        }
        if bounce_radius > 0
            && usize::from(hit_count) < hit.len()
            && let Some(side) = self.team.get(proj.owner).copied()
        {
            hit[usize::from(hit_count)] = proj.target;
            let next_count = hit_count + 1;
            if let Some((target, to)) = self.find_death_ward_target(
                proj.last_pos,
                side,
                bounce_radius,
                &hit[..usize::from(next_count)],
            ) {
                let next = TrackingProjectile {
                    owner: proj.owner,
                    target,
                    last_pos: to,
                    speed: rules::DEATH_WARD_PROJECTILE_SPEED,
                    disjointable: true,
                    payload: TrackingPayload::DeathWardShot {
                        damage,
                        scepter_lifesteal_pct,
                        bounce_radius,
                        hit_count: next_count,
                        hit,
                    },
                };
                self.spawn_tracking_projectile(proj.last_pos, side, next);
            }
        }
    }

    fn find_death_ward_target(
        &self,
        center: Vec2,
        side: Team,
        range: i32,
        exclude: &[Entity],
    ) -> Option<(Entity, Vec2)> {
        let reach = rules::units(range);
        let target = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && self.team.get(e).is_some_and(|&t| t != side)
                    && self.kind.get(e) == Some(&UnitKind::Hero)
                    && !exclude.contains(&e)
                    && self.shows(side, e)
                    && !self
                        .stats
                        .get(e)
                        .is_some_and(|s| s.invulnerable || s.ethereal || s.hides)
                    && self.pos(e).is_some_and(|p| p.within(center, reach))
            })
            .min_by_key(|&e| self.pos(e).map_or(i64::MAX, |p| dist_sq(p, center)))?;
        Some((target, self.pos(target)?))
    }

    /// Consumes Gris-Gris: grants all accumulated gold as reliable gold and clears the counter.
    pub(crate) fn consume_grisgris(&mut self, user: Entity) -> bool {
        let Some(seat_idx) = self.seat_of(user) else {
            return false;
        };
        let gold = self
            .modifiers
            .get(user)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    ModifierKind::GrisGrisCounter { gold, .. } => Some(gold),
                    _ => None,
                })
            })
            .unwrap_or(0);
        self.remove_modifiers_where(user, crate::game::RemovalReason::Consumed, |h| {
            matches!(h.kind, ModifierKind::GrisGrisCounter { .. })
        });
        if gold > 0 {
            self.seats[seat_idx].earn_gold(gold as i32, GoldPool::Reliable);
        }
        true
    }

    /// Captures `100%` of Witch Doctor's unreliable death gold loss into Gris-Gris while held.
    pub(crate) fn on_death_grisgris(&mut self, hero: Entity, loss: i32) {
        if loss <= 0 || !self.carries_grisgris(hero) {
            return;
        }
        let captured = (loss * rules::GRISGRIS_DEATH_GOLD_PCT / 100).max(0) as u32;
        if let Some(on_it) = self.modifiers.get_mut(hero)
            && let Some(ModifierKind::GrisGrisCounter { gold, .. }) =
                on_it.0.iter_mut().find_map(|h| match &mut h.kind {
                    k @ ModifierKind::GrisGrisCounter { .. } => Some(k),
                    _ => None,
                })
        {
            *gold = gold.saturating_add(captured);
        }
    }

    fn carries_grisgris(&self, hero: Entity) -> bool {
        self.inventory
            .get(hero)
            .is_some_and(|bag| bag.slots.iter().flatten().any(|s| s.id == ItemId::GRISGRIS))
    }

    fn heal_entity(&mut self, entity: Entity, amount: Fixed) {
        if amount <= Fixed::ZERO {
            return;
        }
        let max_hp = self.stats.get(entity).map_or(Fixed::ZERO, |s| s.max_hp);
        if let Some(health) = self.health.get_mut(entity)
            && health.hp > Fixed::ZERO
        {
            health.hp = (health.hp + amount).min(max_hp);
        }
    }

    /// Per-tick Witch Doctor maintenance: delayed Cask bounces, Death Ward attacks, and Gris-Gris.
    pub(crate) fn tick_witch_doctor(&mut self) {
        self.tick_cask_bounces();
        self.tick_death_wards();
        self.tick_grisgris();
    }

    fn tick_cask_bounces(&mut self) {
        if self.witch_doctor.cask_bounces.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.witch_doctor.cask_bounces);
        let mut keep = Vec::new();
        for mut b in pending {
            if b.wait_ticks > 1 {
                b.wait_ticks -= 1;
                keep.push(b);
                continue;
            }
            let TrackingPayload::ParalyzingCask { bounce_range, .. } = b.payload else {
                continue;
            };
            let next = self
                .area_enemies(b.pos, b.team, rules::units(bounce_range), false)
                .into_iter()
                .filter(|&e| e != b.from_target && self.shows(b.team, e))
                .min_by_key(|&e| self.pos(e).map_or(i64::MAX, |p| dist_sq(p, b.pos)));
            if let Some((target, to)) = next.and_then(|t| Some((t, self.pos(t)?))) {
                let mut payload = b.payload;
                if let TrackingPayload::ParalyzingCask {
                    ref mut stun_ticks, ..
                } = payload
                {
                    *stun_ticks = self.cask_stun_ticks(target);
                }
                let proj = TrackingProjectile {
                    owner: b.owner,
                    target,
                    last_pos: to,
                    speed: rules::PARALYZING_CASK_SPEED,
                    disjointable: false,
                    payload,
                };
                self.spawn_tracking_projectile(b.pos, b.team, proj);
            }
        }
        self.witch_doctor.cask_bounces.extend(keep);
    }

    fn tick_death_wards(&mut self) {
        if self.witch_doctor.death_wards.is_empty() {
            return;
        }
        let mut wards = std::mem::take(&mut self.witch_doctor.death_wards);
        let mut shots = Vec::new();
        wards.retain_mut(|w| {
            let ok =
                self.alive(w.owner) && (!w.from_switcheroo || self.is_switcheroo_hidden(w.owner));
            if !ok || w.ticks_left == 0 {
                return false;
            }
            w.ticks_left -= 1;
            w.accum_third_ms = w.accum_third_ms.saturating_add(THIRD_MS_PER_TICK);
            while w.accum_third_ms >= w.interval_third_ms {
                w.accum_third_ms -= w.interval_third_ms;
                shots.push(*w);
            }
            w.ticks_left > 0
        });
        self.witch_doctor.death_wards = wards;
        for w in shots {
            if let Some((target, to)) = self.find_death_ward_target(w.pos, w.team, w.range, &[]) {
                let proj = TrackingProjectile {
                    owner: w.owner,
                    target,
                    last_pos: to,
                    speed: rules::DEATH_WARD_PROJECTILE_SPEED,
                    disjointable: true,
                    payload: TrackingPayload::DeathWardShot {
                        damage: w.damage,
                        scepter_lifesteal_pct: w.scepter_lifesteal_pct,
                        bounce_radius: w.scepter_bounce_radius,
                        hit_count: 0,
                        hit: [w.owner; 8],
                    },
                };
                self.spawn_tracking_projectile(w.pos, w.team, proj);
            }
        }
    }

    fn tick_grisgris(&mut self) {
        let interval = rules::GRISGRIS_GOLD_INTERVAL_TICKS;
        let heroes: Vec<_> = self.seats.iter().filter_map(|s| s.unit).collect();
        for hero in heroes {
            if !self.carries_grisgris(hero) {
                continue;
            }
            if let Some(on_it) = self.modifiers.get_mut(hero) {
                for held in &mut on_it.0 {
                    if let ModifierKind::GrisGrisCounter { gold, since } = &mut held.kind {
                        let elapsed = self.tick.saturating_sub(*since);
                        if elapsed > 0 && elapsed.is_multiple_of(interval) {
                            *gold = gold.saturating_add(1);
                        }
                    }
                }
            }
        }
    }
}

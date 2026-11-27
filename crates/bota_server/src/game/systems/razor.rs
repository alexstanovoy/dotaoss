//! Razor's abilities: Plasma Field, Static Link, Storm Surge, Eye of the Storm,
//! and innate Unstable Current.

use bota_core::{AbilityValue, Buff, ModifierKind, Stat, isqrt64, kind_def, rules as r};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind, Vec2};

use crate::engine::Entity;
use crate::game::{DelayedPlasmaField, Hit, PlasmaFieldRing, Purpose, StaticLink, World};

#[inline]
fn dist_sq(a: Vec2, b: Vec2) -> i64 {
    let (dx, dy) = (
        i64::from(a.x.raw) - i64::from(b.x.raw),
        i64::from(a.y.raw) - i64::from(b.y.raw),
    );
    dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
}

impl World {
    pub(crate) fn static_link_target(&self, caster: Entity) -> Option<Entity> {
        self.razor.active_link_target(caster)
    }

    pub(crate) fn has_active_eye_of_the_storm(&self, razor: Entity) -> bool {
        self.modifiers.get(razor).is_some_and(|m| {
            m.active()
                .any(|h| matches!(h.kind, ModifierKind::EyeOfTheStorm { .. }))
        })
    }

    fn rz_ticks(&self, u: Entity, v: &AbilityValue, lvl: usize) -> u32 {
        self.talented(u, v, lvl).secs().ticks()
    }

    fn rz_int(&self, u: Entity, v: &AbilityValue, lvl: usize) -> i32 {
        self.talented(u, v, lvl).0 / 1000
    }

    fn slow(&mut self, v: Entity, src: Entity, ab: AbilityId, ef: EffectId, pct: i32, dt: u32) {
        let buff = Buff::flat(&[(Stat::MovePct, -pct)]);
        let kind = ModifierKind::StatBuff {
            effect: ef,
            buff,
            undispellable: false,
        };
        self.apply_ability_mod(v, kind, Some(src), ab, Some(dt));
    }

    /// Casts Plasma Field: expanding/contracting ring (+ delayed L25 2nd ring at `-30%` damage).
    pub(crate) fn cast_plasma_field(&mut self, caster: Entity, lvl: usize) -> bool {
        assert!(lvl <= r::PLASMA_FIELD_DAMAGE_MIN.len());
        let (Some(at), Some(side)) = (
            self.alive(caster).then(|| self.pos(caster)).flatten(),
            self.team.get(caster).copied(),
        ) else {
            return false;
        };
        let slow_dt = self.rz_ticks(caster, r::PLASMA_FIELD_SLOW_DURATION_VALUE, lvl);
        let rad = bota_core::widened(r::PLASMA_FIELD_RADIUS, self.aoe_bonus_of(caster));
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let base = DelayedPlasmaField::primary(caster, side, at, lvl as u8, rad, slow_dt, amp);
        if self.razor.rings.len() >= crate::game::MAX_PLASMA_RINGS {
            self.razor.rings.remove(0);
        }
        self.razor.rings.push(PlasmaFieldRing::from_delayed(base));
        let delay = self.rz_ticks(caster, r::PLASMA_FIELD_SECOND_RING_DELAY_VALUE, lvl);
        if delay > 0 {
            let cut = self.rz_int(caster, r::PLASMA_FIELD_SECOND_RING_REDUCTION_VALUE, lvl);
            if self.razor.delayed_rings.len() >= crate::game::MAX_PLASMA_RINGS {
                self.razor.delayed_rings.remove(0);
            }
            self.razor.delayed_rings.push(base.second_ring(cut, delay));
        }
        true
    }

    /// Casts Static Link on an enemy hero (pierces debuff immunity, undispellable).
    pub(crate) fn cast_static_link(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        assert!(lvl <= r::STATIC_LINK_DRAIN_DURATION_TICKS.len());
        let ab = AbilityId::STATIC_LINK;
        let Some((on, false)) =
            self.resolve_ability_unit_target(caster, ab, target, Some(r::STATIC_LINK_RANGE), true)
        else {
            return false;
        };
        for old in self.razor.take_links_of(caster) {
            self.finish_static_link(old);
        }
        let drain = self.rz_int(caster, r::STATIC_LINK_DRAIN_RATE_VALUE, lvl);
        let as_r = drain.saturating_mul(self.rz_int(
            caster,
            r::STATIC_LINK_ATTACK_SPEED_FACTOR_VALUE,
            lvl,
        ));
        let brk = self.reach_of(caster, r::STATIC_LINK_RANGE) + r::STATIC_LINK_BREAK_BUFFER;
        let link = StaticLink::new(
            caster,
            on,
            drain,
            as_r,
            brk,
            bota_core::ability_rank_value(&r::STATIC_LINK_DRAIN_DURATION_TICKS, lvl),
        );
        self.apply_static_link_mods(&link, None);
        self.razor.links.push(link);
        true
    }

    /// Casts Eye of the Storm: 30s stacking storm cloud striking every `strike_interval`
    /// (first strike occurs after one full interval, not at `dt = 0`).
    pub(crate) fn cast_eye_of_the_storm(&mut self, caster: Entity, lvl: usize) -> bool {
        assert!(lvl < r::EYE_OF_THE_STORM_DAMAGE.len());
        if !self.alive(caster) {
            return false;
        }
        let step = self
            .rz_ticks(caster, r::EYE_OF_THE_STORM_INTERVAL_VALUE, lvl)
            .clamp(1, 255) as u8;
        let (scepter, dur) = (self.has_scepter(caster), r::EYE_OF_THE_STORM_DURATION_TICKS);
        let kind = ModifierKind::EyeOfTheStorm {
            level: lvl as u8,
            interval_ticks: step,
            next_strike_tick: self.tick.saturating_add(u32::from(step)),
            scepter,
        };
        self.apply_ability_mod(
            caster,
            kind,
            Some(caster),
            AbilityId::EYE_OF_THE_STORM,
            Some(dur),
        );
        true
    }

    pub(crate) fn on_attack_landed_storm_surge(&mut self, by: Entity, on: Entity) {
        if !self
            .kind
            .get(by)
            .is_some_and(|&k| kind_def(k).structure || k == UnitKind::Ward)
        {
            self.try_trigger_storm_surge(on, by, false);
        }
    }

    pub(crate) fn on_targeted_by_spell_storm_surge(&mut self, caster: Entity, target: Target) {
        if let Target::Unit(wire) = target
            && let Some(on) = self.of_wire(wire)
            && self
                .team
                .get(caster)
                .zip(self.team.get(on))
                .is_some_and(|(a, b)| a != b)
        {
            self.try_trigger_storm_surge(on, caster, true);
        }
    }

    fn try_trigger_storm_surge(&mut self, rz: Entity, src: Entity, guaranteed: bool) {
        let lvl = self.carried_level(rz, AbilityId::STORM_SURGE);
        if lvl == 0 || !self.alive(rz) || self.broken(rz) || self.wears_illusion(rz) {
            return;
        }
        if !self.razor.storm_surge_ready(rz, self.tick) {
            return;
        }
        let idx = usize::from(lvl - 1);
        let shard = self.has_shard(rz) && self.has_active_eye_of_the_storm(rz);
        if !guaranteed {
            let m = if shard {
                self.rz_int(rz, r::STORM_SURGE_SHARD_CHANCE_MULT_VALUE, idx)
                    .max(1)
            } else {
                1
            };
            let pct = (r::STORM_SURGE_CHANCE_PCT * m).clamp(0, 100) as u32;
            if self.rng.global(Purpose::HitOrder).below(100) >= pct {
                return;
            }
        }
        let cut = if shard {
            self.rz_ticks(rz, r::STORM_SURGE_SHARD_CD_REDUCTION_VALUE, idx)
        } else {
            0
        };
        let cd = r::STORM_SURGE_INTERNAL_CD_TICKS.saturating_sub(cut);
        self.razor
            .set_storm_surge_ready(rz, self.tick.saturating_add(cd));
        let (Some(at), Some(side)) = (self.pos(rz), self.team.get(rz).copied()) else {
            return;
        };
        let mut foes =
            self.area_enemies(at, side, self.widened_of(rz, r::STORM_SURGE_RADIUS), false);
        foes.sort_by_key(|&e| {
            (
                e != src,
                self.pos(e).map_or(i64::MAX, |p| dist_sq(p, at)),
                e,
            )
        });
        foes.truncate(r::STORM_SURGE_TARGET_COUNT);
        if shard && self.rz_int(rz, r::STORM_SURGE_SHARD_HIT_STORM_VALUE, idx) > 0 {
            let sr = self.widened_of(rz, r::EYE_OF_THE_STORM_RADIUS);
            for e in self.area_enemies(at, side, sr, false) {
                if !foes.contains(&e) {
                    foes.push(e);
                }
            }
        }
        let dmg = self.rz_int(rz, r::STORM_SURGE_DAMAGE_VALUE, idx);
        let pct = self.rz_int(rz, r::STORM_SURGE_SLOW_PCT_VALUE, idx);
        let amp = self.outgoing_spell_amp_bp(Some(rz), DamageKind::Magical);
        let ab = AbilityId::STORM_SURGE;
        for v in foes {
            let mut hit = Hit::spell(
                Some(rz),
                Some(Inflictor::Ability(ab)),
                v,
                dmg,
                DamageKind::Magical,
                amp,
            );
            hit.spell = false; // Reflected damage: no spell lifesteal, cannot be reflected.
            self.hits.push_back(hit);
            self.slow(
                v,
                rz,
                ab,
                EffectId::STORM_SURGE_SLOW,
                pct,
                r::STORM_SURGE_SLOW_TICKS,
            );
        }
    }

    pub(crate) fn tick_razor(&mut self) {
        self.tick_plasma_fields();
        self.tick_static_links();
        self.tick_eye_of_the_storm();
        let now = self.tick;
        self.razor
            .storm_surge_cds
            .retain(|c| self.entities.contains(c.owner) && c.ready_tick > now);
    }

    fn tick_plasma_fields(&mut self) {
        let mut delayed = std::mem::take(&mut self.razor.delayed_rings);
        delayed.retain_mut(|d| {
            d.last_pos = self.pos(d.owner).unwrap_or(d.last_pos);
            d.wait_ticks = d.wait_ticks.saturating_sub(1);
            if d.wait_ticks == 0 {
                if self.razor.rings.len() >= crate::game::MAX_PLASMA_RINGS {
                    self.razor.rings.remove(0);
                }
                self.razor.rings.push(PlasmaFieldRing::from_delayed(*d));
                false
            } else {
                true
            }
        });
        self.razor.delayed_rings = delayed;
        let half = r::PLASMA_FIELD_TOTAL_TICKS / 2;
        let mut rings = std::mem::take(&mut self.razor.rings);
        rings.retain_mut(|ring| {
            ring.last_pos = self.pos(ring.owner).unwrap_or(ring.last_pos);
            ring.elapsed_ticks = ring.elapsed_ticks.saturating_add(1);
            let cur = bota_core::plasma_field_radius_at(ring.elapsed_ticks, ring.max_radius);
            let out = ring.elapsed_ticks <= half;
            let outer = (if out { cur } else { ring.max_radius }) + r::PLASMA_FIELD_RING_WIDTH;
            let sr = r::units(outer + 64);
            for foe in self.area_enemies(ring.last_pos, ring.team, sr, false) {
                let Some(fp) = self.pos(foe) else { continue };
                let dist = (isqrt64(dist_sq(ring.last_pos, fp).max(0)) >> Fixed::FRAC_BITS) as i32;
                let hull = self.hull.get(foe).map_or(0, |h| h.bound.to_int());
                if !ring.try_mark_hit(out, dist, hull, cur, r::PLASMA_FIELD_RING_WIDTH, foe) {
                    continue;
                }
                let lvl = usize::from(ring.level);
                let dmg = bota_core::plasma_field_damage(
                    lvl,
                    dist,
                    ring.max_radius,
                    ring.damage_scale_pct,
                );
                let pct = bota_core::plasma_field_slow_pct(lvl, dist, ring.max_radius);
                let ab = AbilityId::PLASMA_FIELD;
                self.push_spell_hit(
                    Some(ring.owner),
                    ab,
                    foe,
                    dmg,
                    DamageKind::Magical,
                    ring.damage_amp_bp,
                );
                self.slow(
                    foe,
                    ring.owner,
                    ab,
                    EffectId::PLASMA_FIELD_SLOW,
                    pct,
                    u32::from(ring.slow_ticks),
                );
            }
            ring.elapsed_ticks < r::PLASMA_FIELD_TOTAL_TICKS
        });
        self.razor.rings = rings;
    }

    fn tick_static_links(&mut self) {
        let (mut links, mut done) = (std::mem::take(&mut self.razor.links), Vec::new());
        links.retain_mut(|link| {
            let reach = r::units(link.break_range);
            let ok = self.alive(link.owner)
                && self.alive(link.target)
                && self
                    .pos(link.owner)
                    .zip(self.pos(link.target))
                    .is_some_and(|(a, b)| a.within(b, reach));
            if !ok {
                done.push(*link);
                return false;
            }
            if link.step_drain() {
                self.apply_static_link_mods(link, None);
            }
            if link.elapsed_ticks >= r::STATIC_LINK_DRAIN_LENGTH_TICKS {
                done.push(*link);
                false
            } else {
                true
            }
        });
        self.razor.links = links;
        for link in done {
            self.finish_static_link(link);
        }
    }

    fn apply_static_link_mods(&mut self, link: &StaticLink, dur: Option<u32>) {
        let pairs = [
            (link.owner, EffectId::STATIC_LINK_BUFF, 1),
            (link.target, EffectId::STATIC_LINK_DEBUFF, -1),
        ];
        for (unit, effect, s) in pairs {
            if self.alive(unit) {
                let buff = Buff::flat(&[
                    (Stat::Damage, s * link.stolen_damage),
                    (Stat::AttackSpeed, s * link.stolen_as),
                ]);
                let kind = ModifierKind::StatBuff {
                    effect,
                    buff,
                    undispellable: true,
                };
                self.apply_ability_stat_mod(
                    unit,
                    kind,
                    Some(link.owner),
                    AbilityId::STATIC_LINK,
                    dur,
                );
            }
        }
    }

    fn finish_static_link(&mut self, link: StaticLink) {
        if link.stolen_damage > 0 || link.stolen_as > 0 {
            self.apply_static_link_mods(&link, Some(link.drain_duration_ticks));
            return;
        }
        for (u, ef) in [
            (link.owner, EffectId::STATIC_LINK_BUFF),
            (link.target, EffectId::STATIC_LINK_DEBUFF),
        ] {
            self.remove_modifiers_where(u, crate::game::RemovalReason::Replaced, |h| {
                h.kind.effect_id() == ef
            });
        }
    }

    /// Breaks any active Static Link involving `entity`. On `full_reset` (Hero Demo Reset /
    /// Despawn), strips Static Link modifiers from both endpoints; on death/reincarnation,
    /// preserves earned stolen damage on whichever endpoint remains alive.
    pub(crate) fn teardown_static_links(&mut self, entity: Entity, full_reset: bool) {
        if self.razor.links.is_empty() {
            return;
        }
        let mut broken = Vec::new();
        self.razor.links.retain(|link| {
            if link.owner == entity || link.target == entity {
                broken.push(*link);
                false
            } else {
                true
            }
        });
        for link in broken {
            if full_reset {
                for (u, ef) in [
                    (link.owner, EffectId::STATIC_LINK_BUFF),
                    (link.target, EffectId::STATIC_LINK_DEBUFF),
                ] {
                    self.remove_stat_modifiers_where(
                        u,
                        crate::game::RemovalReason::Teardown,
                        |h| h.kind.effect_id() == ef,
                    );
                }
            } else {
                // On death/reincarnation, `entity` is leaving the map: strip its Static Link
                // modifier and leave the timed buff/debuff only on the surviving counterpart.
                let (dead_ef, other, other_ef, sign) = if link.owner == entity {
                    (
                        EffectId::STATIC_LINK_BUFF,
                        link.target,
                        EffectId::STATIC_LINK_DEBUFF,
                        -1,
                    )
                } else {
                    (
                        EffectId::STATIC_LINK_DEBUFF,
                        link.owner,
                        EffectId::STATIC_LINK_BUFF,
                        1,
                    )
                };
                self.remove_modifiers_where(entity, crate::game::RemovalReason::Teardown, |h| {
                    h.kind.effect_id() == dead_ef
                });
                if link.stolen_damage > 0 || link.stolen_as > 0 {
                    if self.alive(other) {
                        let buff = Buff::flat(&[
                            (Stat::Damage, sign * link.stolen_damage),
                            (Stat::AttackSpeed, sign * link.stolen_as),
                        ]);
                        let kind = ModifierKind::StatBuff {
                            effect: other_ef,
                            buff,
                            undispellable: true,
                        };
                        self.apply_ability_stat_mod(
                            other,
                            kind,
                            Some(link.owner),
                            AbilityId::STATIC_LINK,
                            Some(link.drain_duration_ticks),
                        );
                    }
                } else {
                    self.remove_modifiers_where(other, crate::game::RemovalReason::Teardown, |h| {
                        h.kind.effect_id() == other_ef
                    });
                }
            }
        }
    }

    fn tick_eye_of_the_storm(&mut self) {
        let (mut due, now) = (Vec::new(), self.tick);
        for entity in self.entities.iter() {
            if !self.alive(entity) {
                continue;
            }
            // The strike timer changes neither derived stats nor carrier membership.
            let Some(on_it) = self.modifiers.get_mut_untracked(entity) else {
                continue;
            };
            for held in on_it.0.iter_mut() {
                if let ModifierKind::EyeOfTheStorm {
                    level,
                    interval_ticks,
                    next_strike_tick,
                    scepter,
                } = &mut held.kind
                    && now >= *next_strike_tick
                {
                    *next_strike_tick = now.saturating_add(u32::from(*interval_ticks));
                    let left = held.ticks_left.unwrap_or(1);
                    due.push((entity, usize::from(*level), *scepter, left));
                }
            }
        }
        for (caster, lvl, scepter, dt) in due {
            self.eye_of_the_storm_strike(caster, lvl, scepter, dt);
        }
    }

    fn eye_of_the_storm_strike(&mut self, caster: Entity, lvl: usize, scepter: bool, dt: u32) {
        let (Some(at), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return;
        };
        let rad = self.widened_of(caster, r::EYE_OF_THE_STORM_RADIUS);
        let linked = self.static_link_target(caster);
        let mut foes: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && self.team.get(e).is_some_and(|&t| t != side)
                    && self.kind.get(e).is_some_and(|&k| {
                        kind_def(k).struck_by_area_spells || (scepter && kind_def(k).structure)
                    })
                    && !self.stats.get(e).is_some_and(|s| s.invulnerable || s.hides)
                    && self.pos(e).is_some_and(|p| {
                        let hull = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
                        p.within(at, rad + hull)
                    })
            })
            .collect();
        foes.sort_by_key(|&e| {
            (
                Some(e) != linked,
                self.health.get(e).map_or(Fixed::MAX, |h| h.hp),
                e,
            )
        });
        foes.truncate(if scepter { 2 } else { 1 });
        let dmg = r::EYE_OF_THE_STORM_DAMAGE[lvl.min(2)];
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Physical);
        let ab = AbilityId::EYE_OF_THE_STORM;
        let ef = EffectId::EYE_OF_THE_STORM_ARMOR;
        let inf = Some(Inflictor::Ability(ab));
        for target in foes {
            let prev = self.modifiers.get(target).map_or(0, |m| {
                m.count_of(|count| ModifierKind::Counter {
                    effect: EffectId::EYE_OF_THE_STORM_ARMOR,
                    count,
                })
            });
            let kind = ModifierKind::Counter {
                effect: ef,
                count: prev.saturating_add(1),
            };
            self.apply_ability_stat_mod(target, kind, Some(caster), ab, Some(dt.max(1)));
            let blow = Hit::spell(Some(caster), inf, target, dmg, DamageKind::Physical, amp);
            self.hits.push_back(blow.with_pierces(true));
        }
    }
}

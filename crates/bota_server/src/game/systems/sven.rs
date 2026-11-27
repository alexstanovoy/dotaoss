//! Sven's abilities: Storm Hammer, Warcry, and God's Strength.
//! Great Cleave hooks into [`World::land_strikes`], and Wrath of God is derived
//! from Sven's innate modifier in [`derive_stats`].

use bota_core::{ModifierKind, ability_def, kind_def, rules};
use bota_proto::{AbilityId, DamageKind, Inflictor, Target, Team, UnitKind, Vec2};

use crate::engine::Entity;
use crate::game::{
    Hit, HitEffect, LandingBody, Modifier, TrackingPayload, TrackingProjectile, UnitOrder, World,
};

impl World {
    /// Whether `unit` currently has alt-cast / autocast toggled on for `id`.
    pub(crate) fn ability_auto_cast(&self, unit: Entity, id: AbilityId) -> bool {
        self.abilities.get(unit).is_some_and(|book| {
            book.slots
                .iter()
                .any(|slot| slot.id == id && slot.auto_cast)
        })
    }

    /// Why a toggle of `held` may not go through now: turning a drafted
    /// Shadow Poison's autocast off detonates its stacks, a cast of Release
    /// that a stun, a silence or a hex refuses as it refuses any other.
    pub(crate) fn toggle_refusal(
        &self,
        unit: Entity,
        held: &crate::game::AbilityState,
    ) -> Option<bota_proto::RejectReason> {
        let releases =
            held.id == AbilityId::SHADOW_POISON && held.auto_cast && self.drafted_kits.enabled;
        let release = AbilityId::SHADOW_POISON_RELEASE;
        (releases
            && ability_def(release).is_none_or(|def| !self.cast_control_allows(unit, release, def)))
        .then_some(bota_proto::RejectReason::Disabled)
    }

    /// Toggles alt-cast / autocast on `slot` of `unit`.
    pub(crate) fn toggle_auto_cast(&mut self, unit: Entity, slot: usize) {
        let draft = self.drafted_kits.enabled;
        let held = self.abilities.get(unit).and_then(|book| book.slot(slot));
        if held.is_some_and(|held| self.toggle_refusal(unit, held).is_some()) {
            return;
        }
        if let Some(book) = self.abilities.get_mut(unit)
            && let Some(held) = book.slots.get_mut(slot)
            && ability_def(held.id).is_some_and(|def| def.alt_cast)
            && (draft || held.id != AbilityId::SHADOW_POISON)
            && held.level > 0
        {
            held.auto_cast = !held.auto_cast;
            if held.id == AbilityId::SHADOW_POISON && !held.auto_cast {
                self.cast_shadow_poison_release(unit);
            }
        }
    }

    /// Whether `unit` is currently flying inside a Scepter Storm Hammer.
    pub(crate) fn is_stormbolt_hidden(&self, unit: Entity) -> bool {
        self.wears(unit, ModifierKind::StormboltHide)
    }

    /// Casts Storm Hammer at an enemy hero or basic unit.
    pub(crate) fn cast_storm_bolt(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        assert!(level <= rules::STORM_BOLT_DAMAGE.len());
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|on| self.alive(*on)) else {
            return false;
        };
        if !self.alive(caster) || (!self.unrestricted_cast_target() && !self.can_see_of(caster, on))
        {
            return false;
        }
        let (Some(from), Some(to), Some(side), Some(target_kind), Some(def)) = (
            self.pos(caster),
            self.pos(on),
            self.team.get(caster).copied(),
            self.kind.get(on).copied(),
            ability_def(AbilityId::STORM_BOLT),
        ) else {
            return false;
        };
        let own = self.team.get(on) == Some(&side);
        if own || !def.targets.takes(target_kind, own) {
            return false;
        }
        let scepter = self.has_scepter(caster);
        if !scepter && self.stats.get(on).is_some_and(|s| s.invulnerable) {
            return false;
        }
        let range = bota_core::storm_bolt_range(scepter);
        if !self.unrestricted_cast_target()
            && !self.within_reach(
                caster,
                on,
                rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
            )
        {
            return false;
        }
        let carrying_sven = scepter && !self.ability_auto_cast(caster, AbilityId::STORM_BOLT);
        let damage = bota_core::ability_rank_value(&rules::STORM_BOLT_DAMAGE, level)
            + if carrying_sven {
                rules::STORM_BOLT_SCEPTER_BONUS_DAMAGE
            } else {
                0
            };
        let stun_ticks = self
            .talented(caster, rules::STORM_BOLT_STUN_VALUE, level)
            .secs()
            .ticks();
        let damage_amp_bp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        self.spawn_tracking_projectile(
            from,
            side,
            TrackingProjectile {
                owner: caster,
                target: on,
                last_pos: to,
                speed: bota_core::storm_bolt_speed(scepter),
                disjointable: true,
                payload: TrackingPayload::StormBolt {
                    damage,
                    stun_ticks,
                    aoe: bota_core::ability_rank_value(&rules::STORM_BOLT_AOE, level),
                    damage_amp_bp,
                    scepter,
                    carrying_sven,
                    level: (level + 1) as u8,
                    reflected: self.item_wave_c.reflecting,
                },
            },
        );
        if carrying_sven {
            self.put_modifier(
                caster,
                Modifier::new(
                    ModifierKind::StormboltHide,
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::STORM_BOLT)),
                    None,
                ),
            );
            self.forget_walk(caster);
            self.ensure_stats(caster);
        }
        true
    }

    /// Releases Sven from any Storm Hammer carrying him (used on detach/death/reset).
    pub(crate) fn release_stormbolt_of(&mut self, owner: Entity) {
        self.remove_modifiers_where(owner, crate::game::RemovalReason::Replaced, |held| {
            held.kind == ModifierKind::StormboltHide
        });
        for entity in self.entities.iter().collect::<Vec<_>>() {
            if let Some(proj) = self.tracking.get_mut(entity)
                && proj.owner == owner
                && let TrackingPayload::StormBolt {
                    ref mut carrying_sven,
                    ..
                } = proj.payload
            {
                *carrying_sven = false;
            }
        }
    }

    /// Ends Sven's flight, placing him on valid ground near `at` and optionally
    /// issuing an immediate attack on `attack_target`.
    pub(crate) fn release_stormbolt_sven(
        &mut self,
        sven: Entity,
        at: Vec2,
        attack_target: Option<Entity>,
    ) {
        self.remove_modifiers_where(sven, crate::game::RemovalReason::Replaced, |held| {
            held.kind == ModifierKind::StormboltHide
        });
        if !self.alive(sven) {
            return;
        }
        if let (Some(def), Some(side)) = (self.def.get(sven).copied(), self.team.get(sven).copied())
        {
            let landed = self
                .resolve_landing_as(LandingBody::of_def(def.0, side), at)
                .at;
            if let Some(transform) = self.transform.get_mut(sven) {
                transform.pos = landed;
            }
        }
        self.ensure_stats(sven);
        if let Some(target) = attack_target
            && self.alive(target)
            && self.hostile(sven, target)
            && let Some(target_pos) = self.pos(target)
        {
            self.set_order(
                sven,
                UnitOrder::Attack {
                    target,
                    last_seen: target_pos,
                },
            );
            self.set_target(sven, target);
        }
    }

    /// Resolves a Storm Hammer arriving at its target.
    pub(crate) fn storm_bolt_impact(&mut self, bolt_entity: Entity, proj: TrackingProjectile) {
        let TrackingPayload::StormBolt {
            damage,
            stun_ticks,
            aoe,
            damage_amp_bp,
            scepter,
            carrying_sven,
            level,
            reflected,
        } = proj.payload
        else {
            return;
        };
        let with = Inflictor::Ability(AbilityId::STORM_BOLT);
        let side = self.team.get(bolt_entity).copied().unwrap_or(Team::Neutral);
        self.emit_projectile_landed(bolt_entity, with, proj.owner, proj.target, proj.last_pos);

        let sven_landing = if carrying_sven {
            let sven_bound = self
                .hull
                .get(proj.owner)
                .map_or(rules::units(rules::HERO_BOUND), |h| h.bound);
            let target_bound = self
                .hull
                .get(proj.target)
                .map_or(rules::units(rules::HERO_BOUND), |h| h.bound);
            let offset =
                sven_bound + target_bound + rules::units(rules::STORM_BOLT_SCEPTER_LANDING_MARGIN);
            let approach = self
                .transform
                .get(bolt_entity)
                .map(|t| t.facing)
                .unwrap_or_default();
            let back = bota_proto::Angle {
                brads: approach.brads.wrapping_add(32768),
            };
            bota_core::clamp_to_map(bota_core::point_ahead(proj.last_pos, back, offset))
        } else {
            proj.last_pos
        };

        if self.alive(proj.target)
            && !self.stats.get(proj.target).is_some_and(|s| s.invulnerable)
            && self.check_ability_spell_shield(
                proj.owner,
                proj.target,
                AbilityId::STORM_BOLT,
                level,
                side,
                reflected,
            )
        {
            if carrying_sven {
                self.release_stormbolt_sven(proj.owner, sven_landing, Some(proj.target));
            }
            return;
        }

        let reach = self.widened_of(proj.owner, aoe);
        let struck: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&other| {
                let hull = self
                    .hull
                    .get(other)
                    .map_or(bota_proto::Fixed::ZERO, |h| h.bound);
                self.alive(other)
                    && self.team.get(other).is_some_and(|&t| t != side)
                    && self
                        .kind
                        .get(other)
                        .is_some_and(|&k| kind_def(k).struck_by_area_spells)
                    && self
                        .pos(other)
                        .is_some_and(|pos| pos.within(proj.last_pos, reach + hull))
            })
            .collect();

        for other in struck {
            let immune = self.stats.get(other).is_some_and(|s| s.spell_immune);
            if scepter && !immune {
                self.dispel(
                    other,
                    crate::game::Dispel::Buffs,
                    crate::game::DispelPower::Basic,
                );
                self.ensure_stats(other);
            }
            if self.stats.get(other).is_some_and(|s| s.invulnerable) {
                continue;
            }
            self.hits.push_back(
                Hit::spell(
                    Some(proj.owner),
                    Some(with),
                    other,
                    damage,
                    DamageKind::Magical,
                    damage_amp_bp,
                )
                .with_effect(HitEffect::Stun { ticks: stun_ticks }),
            );
        }

        if carrying_sven {
            self.release_stormbolt_sven(proj.owner, sven_landing, Some(proj.target));
        }
    }

    /// Casts Warcry: immediate armor and movement speed buff to Sven and nearby allies.
    /// With Aghanim's Shard: +200 radius, +3% MS, undispellable, and 350 physical damage barrier.
    pub(crate) fn cast_warcry(&mut self, caster: Entity, level: usize) -> bool {
        assert!(level <= rules::WARCRY_ARMOR.len());
        if !self.alive(caster) {
            return false;
        }
        let (Some(at), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return false;
        };
        let shard = self.has_shard(caster);
        let reach = self.widened_of(
            caster,
            self.talented(caster, rules::WARCRY_RADIUS_VALUE, level)
                .trunc(),
        );
        let duration = self
            .talented(caster, rules::WARCRY_DURATION_VALUE, level)
            .secs()
            .ticks();
        let armor = self
            .talented(caster, rules::WARCRY_ARMOR_VALUE, level)
            .trunc();
        let move_pct = self
            .talented(caster, rules::WARCRY_MOVESPEED_VALUE, level)
            .trunc();
        let with = Some(Inflictor::Ability(AbilityId::WARCRY));

        let allies: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&ally| {
                self.alive(ally)
                    && self.team.get(ally) == Some(&side)
                    && self.kind.get(ally).is_some_and(|&k| {
                        k == UnitKind::Hero
                            || (kind_def(k).struck_by_area_spells && k != UnitKind::Courier)
                    })
                    && !self.stats.get(ally).is_some_and(|s| s.invulnerable)
                    && (ally == caster
                        || self.pos(ally).is_some_and(|p| {
                            let hull = self
                                .hull
                                .get(ally)
                                .map_or(bota_proto::Fixed::ZERO, |h| h.bound);
                            p.within(at, reach + hull)
                        }))
            })
            .collect();

        for ally in allies {
            self.put_modifier(
                ally,
                Modifier::new(
                    ModifierKind::StatBuff {
                        effect: bota_proto::EffectId::WARCRY,
                        buff: bota_core::Buff::flat(&[
                            (bota_core::Stat::Armor, armor),
                            (bota_core::Stat::MovePct, move_pct),
                        ]),
                        undispellable: shard,
                    },
                    Some(caster),
                    with,
                    Some(duration),
                ),
            );
            if shard {
                self.put_modifier(
                    ally,
                    Modifier::new(
                        ModifierKind::Barrier {
                            effect: bota_proto::EffectId::WARCRY_BARRIER,
                            dispel: bota_core::Dispel::No,
                            kind: bota_core::BarrierKind::Physical,
                            remaining: rules::WARCRY_SHARD_BARRIER,
                        },
                        Some(caster),
                        with,
                        Some(duration),
                    ),
                );
            }
            self.ensure_stats(ally);
        }
        true
    }

    /// Casts God's Strength: boosts white attack damage and grants slow resistance.
    pub(crate) fn cast_gods_strength(&mut self, caster: Entity, level: usize) -> bool {
        assert!(level < rules::GODS_STRENGTH_DAMAGE_PCT.len());
        if !self.alive(caster) {
            return false;
        }
        let damage_pct = self
            .talented(caster, rules::GODS_STRENGTH_DAMAGE_VALUE, level)
            .int();
        let slow_resist_pct = self
            .talented(caster, rules::GODS_STRENGTH_SLOW_RESIST_VALUE, level)
            .int();
        self.put_stat_modifier(
            caster,
            Modifier::new(
                ModifierKind::StatBuff {
                    effect: bota_proto::EffectId::GODS_STRENGTH,
                    buff: bota_core::Buff::flat(&[
                        (bota_core::Stat::DamagePct, damage_pct),
                        (bota_core::Stat::SlowResistPct, slow_resist_pct),
                    ]),
                    undispellable: false,
                },
                Some(caster),
                Some(Inflictor::Ability(AbilityId::GODS_STRENGTH)),
                Some(rules::GODS_STRENGTH_DURATION_TICKS),
            ),
        );
        true
    }
}

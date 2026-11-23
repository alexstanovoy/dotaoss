//! Sven's abilities: Storm Hammer, Warcry, and God's Strength.
//! Great Cleave hooks into [`World::land_strikes`], and Wrath of God is derived
//! from Sven's innate modifier in [`derive_stats`].

use bota_core::{
    ModifierKind, ability_def, facing_towards, kind_def, move_towards, per_tick, rules,
};
use bota_proto::{AbilityId, DamageKind, EventKind, Inflictor, Target, Team, UnitKind, Vec2};

use crate::engine::Entity;
use crate::game::{
    Event, Hit, HitEffect, LandingBody, Modifier, StormBolt, UnitOrder, World, wire_id,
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

    /// Toggles alt-cast / autocast on `slot` of `unit`.
    pub(crate) fn toggle_auto_cast(&mut self, unit: Entity, slot: usize) {
        if let Some(book) = self.abilities.get_mut(unit)
            && let Some(held) = book.slots.get_mut(slot)
            && ability_def(held.id).is_some_and(|def| def.alt_cast)
            && held.level > 0
        {
            held.auto_cast = !held.auto_cast;
        }
    }

    /// Whether `unit` is currently flying inside a Scepter alt-cast Storm Hammer.
    pub(crate) fn is_stormbolt_hidden(&self, unit: Entity) -> bool {
        self.wears(unit, ModifierKind::StormboltHide)
    }

    /// Casts Storm Hammer at an enemy hero or basic unit.
    pub(crate) fn cast_storm_bolt(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        assert!(level < rules::STORM_BOLT_DAMAGE.len());
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|on| self.alive(*on)) else {
            return false;
        };
        if !self.alive(caster) || !self.can_see_of(caster, on) {
            return false;
        }
        let (Some(from), Some(to), Some(side), Some(target_kind)) = (
            self.pos(caster),
            self.pos(on),
            self.team.get(caster).copied(),
            self.kind.get(on).copied(),
        ) else {
            return false;
        };
        let own = self.team.get(on) == Some(&side);
        let Some(def) = ability_def(AbilityId::STORM_BOLT) else {
            return false;
        };
        if own || !def.targets.takes(target_kind, own) {
            return false;
        }
        let scepter = self.has_scepter(caster);
        // Without Scepter, invulnerable targets cannot be targeted.
        if !scepter && self.stats.get(on).is_some_and(|s| s.invulnerable) {
            return false;
        }
        let range = bota_core::storm_bolt_range(scepter);
        if !self.within_reach(caster, on, rules::units(self.reach_of(caster, range))) {
            return false;
        }
        let carrying_sven = scepter && self.ability_auto_cast(caster, AbilityId::STORM_BOLT);
        let speed = bota_core::storm_bolt_speed(scepter);
        let damage = rules::STORM_BOLT_DAMAGE[level]
            + if carrying_sven {
                rules::STORM_BOLT_SCEPTER_BONUS_DAMAGE
            } else {
                0
            };
        let stun_ticks = self
            .talented(caster, rules::STORM_BOLT_STUN_VALUE, level)
            .secs()
            .ticks();
        let aoe = rules::STORM_BOLT_AOE[level];
        let damage_amp_bp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        let bolt = self.spawn_placed(from, facing_towards(from, to), side);
        self.storm_bolt.insert(
            bolt,
            StormBolt {
                owner: caster,
                target: on,
                last_pos: to,
                speed,
                damage,
                stun_ticks,
                aoe,
                damage_amp_bp,
                scepter,
                carrying_sven,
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
            self.refresh_stats_of(caster);
        }
        true
    }

    /// Advances every Storm Hammer in flight one tick, resolving impacts on arrival.
    pub fn tick_storm_bolts(&mut self) {
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            let Some(mut bolt) = self.storm_bolt.get(entity).copied() else {
                continue;
            };
            if self.alive(bolt.target)
                && let Some(pos) = self.pos(bolt.target)
            {
                bolt.last_pos = pos;
            }
            let Some((next, facing)) = self.transform.get_mut(entity).map(|at| {
                let next = move_towards(at.pos, bolt.last_pos, per_tick(rules::units(bolt.speed)));
                at.pos = next;
                at.facing = facing_towards(next, bolt.last_pos);
                (next, at.facing)
            }) else {
                if bolt.carrying_sven {
                    self.release_stormbolt_sven(bolt.owner, bolt.last_pos, None);
                }
                self.storm_bolt.remove(entity);
                self.discard(entity);
                continue;
            };
            if bolt.carrying_sven {
                if self.alive(bolt.owner)
                    && self.is_stormbolt_hidden(bolt.owner)
                    && self.has_scepter(bolt.owner)
                {
                    if let Some(sven_t) = self.transform.get_mut(bolt.owner) {
                        sven_t.pos = next;
                        sven_t.facing = facing;
                    }
                } else {
                    if self.alive(bolt.owner) && self.is_stormbolt_hidden(bolt.owner) {
                        self.release_stormbolt_sven(bolt.owner, next, None);
                    }
                    bolt.carrying_sven = false;
                }
            }
            if next == bolt.last_pos {
                self.storm_bolt_impact(entity, bolt);
                self.storm_bolt.remove(entity);
                self.discard(entity);
            } else {
                self.storm_bolt.insert(entity, bolt);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Disjoints any in-flight Storm Hammers targeting `unit`.
    pub(crate) fn disjoint_storm_bolts(&mut self, unit: Entity) {
        let bolts: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| self.storm_bolt.get(e).is_some_and(|b| b.target == unit))
            .collect();
        for entity in bolts {
            if let Some(bolt) = self.storm_bolt.get(entity).copied() {
                if bolt.carrying_sven
                    && let Some(at) = self.pos(entity)
                {
                    self.release_stormbolt_sven(bolt.owner, at, None);
                }
                self.storm_bolt.remove(entity);
                self.discard(entity);
            }
        }
    }

    /// Releases Sven from any Storm Hammer carrying him (used on detach/death/reset).
    pub(crate) fn release_stormbolt_of(&mut self, owner: Entity) {
        if let Some(on_it) = self.modifiers.get_mut(owner) {
            on_it
                .0
                .retain(|held| held.kind != ModifierKind::StormboltHide);
        }
        for entity in self.entities.iter().collect::<Vec<_>>() {
            if let Some(bolt) = self.storm_bolt.get_mut(entity)
                && bolt.owner == owner
            {
                bolt.carrying_sven = false;
            }
        }
    }

    /// Ends Sven's flight, placing him on valid ground near `at` and optionally
    /// issuing an immediate attack on `attack_target`.
    fn release_stormbolt_sven(&mut self, sven: Entity, at: Vec2, attack_target: Option<Entity>) {
        if let Some(on_it) = self.modifiers.get_mut(sven) {
            on_it
                .0
                .retain(|held| held.kind != ModifierKind::StormboltHide);
        }
        if !self.alive(sven) {
            return;
        }
        if let (Some(def), Some(side)) = (self.def.get(sven).copied(), self.team.get(sven).copied())
        {
            let body = LandingBody::of_def(def.0, side);
            let landed = self.resolve_landing_as(body, at).at;
            if let Some(transform) = self.transform.get_mut(sven) {
                transform.pos = landed;
            }
        }
        self.refresh_stats_of(sven);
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
    fn storm_bolt_impact(&mut self, bolt_entity: Entity, bolt: StormBolt) {
        let with = Inflictor::Ability(AbilityId::STORM_BOLT);
        let side = self.team.get(bolt_entity).copied().unwrap_or(Team::Neutral);
        self.events.push(Event::Fact {
            kind: EventKind::Landed {
                inflictor: with,
                caster: Some(wire_id(bolt.owner)),
                at: bolt.last_pos,
                missile: Some(wire_id(bolt_entity)),
            },
            visible_to: self.who_sees_spot(bolt.last_pos, side),
            gold_hidden_from: None,
            source_told_to: self.who_may_name(Some(bolt.owner)),
        });

        let primary_alive = self.alive(bolt.target);
        let primary_invuln = self.stats.get(bolt.target).is_some_and(|s| s.invulnerable);
        if primary_alive
            && !primary_invuln
            && let Some(activation) = super::spell_block::absorb(
                bolt.target,
                side,
                &mut self.abilities,
                &self.stats,
                &self.modifiers,
                &self.team,
                self.wtf,
            )
        {
            self.tell_ability_triggered(activation.unit, activation.ability);
            if bolt.carrying_sven {
                self.release_stormbolt_sven(bolt.owner, bolt.last_pos, Some(bolt.target));
            }
            return;
        }

        let reach = self.widened_of(bolt.owner, bolt.aoe);
        let struck: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&other| {
                self.alive(other)
                    && self.team.get(other).is_some_and(|&t| t != side)
                    && self
                        .kind
                        .get(other)
                        .is_some_and(|&k| kind_def(k).struck_by_area_spells)
                    && self
                        .pos(other)
                        .is_some_and(|pos| pos.within(bolt.last_pos, reach))
            })
            .collect();

        for other in struck {
            if self.stats.get(other).is_some_and(|s| s.spell_immune) {
                continue;
            }
            if bolt.scepter {
                self.dispel(
                    other,
                    crate::game::Dispel::Buffs,
                    crate::game::DispelPower::Basic,
                );
                self.refresh_stats_of(other);
            }
            if self.stats.get(other).is_some_and(|s| s.invulnerable) {
                continue;
            }
            self.hits.push_back(Hit {
                proc: None,
                blockable_source_team: None,
                source: Some(bolt.owner),
                inflictor: Some(with),
                target: other,
                amount: bolt.damage,
                kind: DamageKind::Magical,
                damage_amp_bp: bolt.damage_amp_bp,
                attack: false,
                spell: true,
                striker: None,
                pierces: false,
                uphill: false,
                effect: HitEffect::Stun {
                    ticks: bolt.stun_ticks,
                },
                laid: crate::game::Laid::NONE,
                removal: false,
                spares: false,
                riders: crate::game::Riders::NONE,
                category: crate::game::Category::Plain,
            });
        }

        if bolt.carrying_sven {
            self.release_stormbolt_sven(bolt.owner, bolt.last_pos, Some(bolt.target));
        }
    }

    /// Casts Warcry: immediate armor and movement speed buff to Sven and nearby allies.
    /// With Aghanim's Shard: +200 radius, +3% MS, undispellable, and 350 physical damage barrier.
    pub(crate) fn cast_warcry(&mut self, caster: Entity, level: usize) -> bool {
        assert!(level < rules::WARCRY_ARMOR.len());
        if !self.alive(caster) {
            return false;
        }
        let (Some(at), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return false;
        };
        let shard = self.has_shard(caster);
        let radius = self
            .talented(caster, rules::WARCRY_RADIUS_VALUE, level)
            .int();
        let reach = self.widened_of(caster, radius);
        let duration = self
            .talented(caster, rules::WARCRY_DURATION_VALUE, level)
            .secs()
            .ticks();
        let armor = self
            .talented(caster, rules::WARCRY_ARMOR_VALUE, level)
            .int();
        let move_pct = self
            .talented(caster, rules::WARCRY_MOVESPEED_VALUE, level)
            .int();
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
                    && (ally == caster || self.pos(ally).is_some_and(|p| p.within(at, reach)))
            })
            .collect();

        for ally in allies {
            self.put_modifier(
                ally,
                Modifier::new(
                    ModifierKind::Warcry {
                        armor,
                        move_pct,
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
                        ModifierKind::WarcryBarrier {
                            left: rules::WARCRY_SHARD_BARRIER,
                        },
                        Some(caster),
                        with,
                        Some(duration),
                    ),
                );
            }
            self.refresh_stats_of(ally);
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
        let with = Some(Inflictor::Ability(AbilityId::GODS_STRENGTH));
        self.put_modifier(
            caster,
            Modifier::new(
                ModifierKind::GodsStrength {
                    damage_pct,
                    slow_resist_pct,
                },
                Some(caster),
                with,
                Some(rules::GODS_STRENGTH_DURATION_TICKS),
            ),
        );
        self.refresh_stats_of(caster);
        true
    }
}

//! The neutral AI's casting: which spell a neutral lets go, and at whom.
//!
//! Every tick a neutral that is awake, set on a target and free to act reads
//! its spells in slot order and orders the first that is off cooldown and
//! paid for and whose [`dotaoss_core::CastRule`] picks something (the decider is
//! `cast_rule.rs`). Ordering is all it does: the cast point,
//! the cost, the cooldown and the backswing are the action machinery's, the
//! same as a hero's. A cast is only ordered at something already in its
//! reach, since a neutral walking in to cast would drop the target it is
//! fighting; Dota's neutrals walk in. `foes_within` checks centre-to-centre
//! distance; `foes_reaching` adds the target's hull radius for area shouts.

use dotaoss_core::{
    Among, CastRule, NeutralAbility, NeutralKind, Pick, Spell, UnitTargets, When, Within, kind_def,
    rules,
};
use dotaoss_proto::{Aim, Target, Team, Vec2};

use crate::game::{
    AbilityState, ActionState, AreaQuery, Entity, PendingCast, Pierce, Purpose, UnitOrder, World,
    wire_id,
};

impl World {
    /// Runs everything a neutral's spells leave going, then lets each
    /// neutral order the spell it wants.
    pub fn tick_neutral_spells(&mut self) {
        self.tick_chains();
        self.tick_pulsers();
        self.tick_bouncers();
        self.tick_pushes();
        self.tick_purges();
        self.tick_journey_contacts();
        self.tick_searing_swoops();
        let entities = self.take_entity_snapshot();
        for caster in entities.iter().copied() {
            if self.little_friend(caster).is_some()
                || self.hero.contains(caster)
                || !self.knows_neutral_matching(caster, |ability| {
                    matches!(
                        ability.spell(),
                        Spell::Cast {
                            when: When::Think(_),
                            ..
                        }
                    )
                })
            {
                continue;
            }
            if self
                .neutral_cast_wait
                .get(caster)
                .is_some_and(|&due| self.tick >= due)
            {
                self.neutral_cast_wait.remove(caster);
            }
            // A unit a seat controls has no aggression to cast by; what its seat switched to
            // autocast is cast by [`World::wanted_autocast`], with no chance to roll.
            let controlled = self.neutral_ai.get(caster).is_none();
            let wanted = if controlled {
                self.wanted_autocast(caster)
            } else {
                self.wanted_cast(caster)
            };
            if let Some((slot, target)) = wanted {
                let slot = crate::game::BookSlot::new(slot as u8);
                let id = self.ability_in(caster, slot);
                if !controlled && !self.follows_through(caster, id) {
                    continue;
                }
                if self.migrating(caster) {
                    self.note_journey_stop(caster, id);
                }
                let pending = PendingCast::Ability { slot, target };
                let immediate = self
                    .abilities
                    .get(caster)
                    .and_then(|b| b.slots.get(usize::from(slot.index())))
                    .and_then(|s| dotaoss_core::ability_def(s.id))
                    .is_some_and(|d| d.immediate());
                if immediate {
                    if let Some(orders) = self.orders.get_mut(caster) {
                        orders.immediate = Some(pending);
                    }
                } else {
                    self.order_cast(caster, pending);
                }
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// This simulation rolls once before issuing a cast and uses the cooldown
    /// to delay the caster's next probabilistic attempt after a miss.
    fn follows_through(&mut self, caster: Entity, id: dotaoss_proto::AbilityId) -> bool {
        let Some(Spell::Cast {
            chance: Some(chance),
            ..
        }) = NeutralAbility::of(id).map(|ability| *ability.spell())
        else {
            return true;
        };
        if self.rng.global(Purpose::NeutralCast).below(100) as i32 >= chance.pct {
            let wait = dotaoss_core::ticks_of_ms(chance.wait_ms);
            self.neutral_cast_wait
                .insert(caster, self.tick.saturating_add(wait));
            return false;
        }
        true
    }

    /// Whether a neutral is awake, staying in camp and free to begin a spell.
    fn free_to_cast(&self, caster: Entity) -> bool {
        let awake = self
            .neutral_ai
            .get(caster)
            .is_some_and(|ai| ai.awake && !ai.going_home);
        awake && self.free_to_act(caster)
    }

    /// Whether a unit is in no cast, holds no cast ordered and may cast but for a silence.
    fn free_to_act(&self, caster: Entity) -> bool {
        let busy = matches!(
            self.action.get(caster).map(|action| action.state),
            None | Some(ActionState::CastAbility { .. } | ActionState::UseItem { .. })
        );
        let control = dotaoss_core::control::ActionControl {
            silenced: false,
            ..self.action_control(caster)
        };
        !busy
            && self.pending_cast(caster).is_none()
            && control.allows(dotaoss_core::control::Act::Cast)
    }

    /// The first spell a neutral wants to cast now, and at what.
    fn wanted_cast(&self, caster: Entity) -> Option<(usize, Target)> {
        let held = self
            .target_of(caster)
            .or_else(|| self.neutral_ai.get(caster).and_then(|ai| ai.roused_by))
            .or_else(|| self.migrating(caster).then_some(caster))
            .filter(|held| self.alive(*held))?;
        let book = self.abilities.get(caster)?;
        for (slot, state) in book.active_entries() {
            let Some(ability) = NeutralAbility::of(state.id) else {
                continue;
            };
            let Spell::Cast {
                when: When::Think(rule),
                ..
            } = *ability.spell()
            else {
                continue;
            };
            let def = &ability.entry().def;
            let hesitating = matches!(
                ability.spell(),
                Spell::Cast {
                    chance: Some(_),
                    ..
                }
            ) && self.neutral_cast_wait.contains(caster);
            if hesitating {
                continue;
            }
            let journey = self.journey_can_cast(caster, ability);
            let enabled = if self.migrating(caster) {
                journey
            } else {
                self.free_to_cast(caster) || (def.cast_while_stunned && self.alive(caster))
            };
            if !enabled
                || (self.silenced(caster) && !def.cast_while_silenced() && !journey)
                || !self.castable(caster, state)
            {
                continue;
            }
            if let Some(target) = self.cast_by_rule(caster, ability, state.level, &rule, held) {
                return Some((slot, target));
            }
        }
        None
    }

    /// The first autocast spell of a neutral its seat controls that has someone to go at, and at
    /// whom. Like a hero's autocast it only fires while the unit is standing about, and at what
    /// is already in cast range.
    fn wanted_autocast(&self, caster: Entity) -> Option<(usize, Target)> {
        self.owner_seat_of(caster)?;
        let at = self.pos(caster)?;
        let side = *self.team.get(caster)?;
        let calm = matches!(
            self.orders.get(caster).map(|orders| orders.current),
            Some(
                UnitOrder::Idle
                    | UnitOrder::Stand
                    | UnitOrder::Hold
                    | UnitOrder::AttackMove { .. }
                    | UnitOrder::Patrol { .. }
            )
        );
        if !calm || !self.free_to_act(caster) {
            return None;
        }
        let book = self.abilities.get(caster)?;
        for (slot, state) in book.active_entries() {
            let Some(ability) = NeutralAbility::of(state.id) else {
                continue;
            };
            let Spell::Cast {
                when: When::Think(rule),
                ..
            } = *ability.spell()
            else {
                continue;
            };
            let def = &ability.entry().def;
            let Among::Allies(within) = rule.among else {
                continue;
            };
            if !state.auto_cast
                || def.aim != Aim::Unit
                || (self.silenced(caster) && !def.cast_while_silenced())
                || !self.castable(caster, state)
            {
                continue;
            }
            let reach = rules::units(match within {
                Within::CastRange => {
                    self.ability_cast_range(caster, state.id, state.level, !def.at_an_enemy)
                }
                Within::Radius(radius) => radius,
            });
            let query = AreaQuery::allies(side, at, reach, Pierce::Bkb)
                .of_kinds(UnitTargets::HERO.and(UnitTargets::BASIC))
                .seeking(caster);
            // Each candidate stands in as the unit the rule is set on, so that the marks and
            // needs of the AI's own rule are the ones read.
            let held = CastRule {
                among: Among::Held,
                pick: Pick::First,
                ..rule
            };
            let candidates = self.area_targets(query).into_iter().filter(|&unit| {
                self.pos(unit).is_some_and(|pos| pos.within(at, reach))
                    && self
                        .cast_by_rule(caster, ability, state.level, &held, unit)
                        .is_some()
            });
            let chosen = self.best_ranked(caster, None, candidates, |unit| {
                self.autocast_key(rule.pick, at, unit)
            });
            if let Some(unit) = chosen {
                return Some((slot, Target::Unit(wire_id(unit))));
            }
        }
        None
    }

    /// How early a rule's pick takes a unit: lowest first.
    fn autocast_key(&self, pick: Pick, from: Vec2, unit: Entity) -> i64 {
        match pick {
            Pick::First => 0,
            Pick::Nearest => self
                .pos(unit)
                .map_or(i64::MAX, |pos| pos.distance_squared(from)),
            Pick::LeastHp => self
                .health
                .get(unit)
                .map_or(i64::MAX, |health| i64::from(health.hp.to_int())),
            Pick::LeastHealthPct => {
                let hp = self
                    .health
                    .get(unit)
                    .map(|health| i64::from(health.hp.to_int()));
                let most = self
                    .stats
                    .get(unit)
                    .map(|stats| i64::from(stats.max_hp.to_int()));
                hp.zip(most)
                    .map_or(i64::MAX, |(hp, most)| hp * 100 / most.max(1))
            }
        }
    }

    /// Whether a spell is learned, off cooldown and paid for.
    fn castable(&self, caster: Entity, state: &AbilityState) -> bool {
        let cost = self.ability_mana_cost(caster, state.id, state.level);
        state.level > 0
            && state.cooldown == 0
            && self.mana.get(caster).map_or(0, |m| m.mana.to_int()) >= cost
    }

    /// Whether `other` is something a neutral's spells strike: not a
    /// building, a ward, a courier or anything damage passes by, and not of
    /// its side.
    pub fn is_foe(&self, caster: Entity, other: Entity) -> bool {
        self.hostile_unseen(caster, other)
            && self.kind.get(other).is_some_and(|kind| {
                let def = kind_def(*kind);
                !def.structure && !def.fixed
            })
    }

    /// Every foe whose centre lies within a radius of a spot, in slot order.
    pub fn foes_within(
        &self,
        caster: Entity,
        at: Vec2,
        radius: dotaoss_proto::Fixed,
    ) -> Vec<Entity> {
        self.foes_near(caster, at, radius).collect()
    }

    /// Every foe whose hull reaches within a radius of a spot, in slot order.
    pub fn foes_reaching(
        &self,
        caster: Entity,
        at: Vec2,
        radius: dotaoss_proto::Fixed,
    ) -> Vec<Entity> {
        self.entities
            .iter()
            .filter(|other| self.is_foe(caster, *other))
            .filter(|other| self.reaches_hull(at, *other, radius))
            .collect()
    }

    /// Lets the neutrals of a camp answer the fall of one of their own: each
    /// that carries a spell for it and is free to cast it rolls its chance on
    /// the match's dice, and casts at whoever struck the blow.
    pub fn avenge(&mut self, fallen: &[(Entity, Option<Entity>)]) {
        for &(dead, killer) in fallen {
            let (Some(kind), Some(home), Some(killer)) = (
                self.neutral.get(dead).copied(),
                self.camp_home.get(dead).copied(),
                killer,
            ) else {
                continue;
            };
            let slain_by_a_side = self
                .team
                .get(killer)
                .is_some_and(|side| *side != Team::Neutral);
            if !slain_by_a_side || !self.alive(killer) {
                continue;
            }
            let mates: Vec<Entity> = self
                .entities
                .iter()
                .filter(|mate| {
                    *mate != dead
                        && self
                            .camp_home
                            .get(*mate)
                            .is_some_and(|h| home.camp.is_some() && h.camp == home.camp)
                        && self.knows_neutral_matching(*mate, |ability| {
                            matches!(
                                ability.spell(),
                                Spell::Cast {
                                    when: When::MateFalls { kind: target, .. },
                                    ..
                                } if *target == kind
                            )
                        })
                })
                .collect();
            for mate in mates {
                self.avenge_with(mate, kind, killer);
            }
        }
    }

    /// One neutral's answer to the fall of a neutral of a kind.
    fn avenge_with(&mut self, mate: Entity, fallen: NeutralKind, killer: Entity) {
        if !self.free_to_cast(mate) {
            return;
        }
        let Some((slot, chance, ability, level)) = self.avenging_slot(mate, fallen) else {
            return;
        };
        if self.rng.global(Purpose::NeutralCast).below(100) as i32 >= chance {
            return;
        }
        let (Some(from), Some(there)) = (self.pos(mate), self.pos(killer)) else {
            return;
        };
        let range = rules::units(dotaoss_core::ability_cast_range(ability.id(), level));
        let spot = if from.within(there, range) {
            there
        } else {
            dotaoss_core::point_along(from, there, range)
        };
        let slot = crate::game::BookSlot::new(slot as u8);
        let target = Target::Pos(spot);
        self.order_cast(mate, PendingCast::Ability { slot, target });
    }

    /// The slot of the first spell a neutral holds for the fall of a kind
    /// that is learned, off cooldown and paid for, with its chance.
    fn avenging_slot(
        &self,
        mate: Entity,
        fallen: NeutralKind,
    ) -> Option<(usize, i32, NeutralAbility, u8)> {
        let book = self.abilities.get(mate)?;
        book.active_entries().find_map(|(slot, state)| {
            let ability = NeutralAbility::of(state.id)?;
            let Spell::Cast {
                when: When::MateFalls { kind, chance_pct },
                ..
            } = *ability.spell()
            else {
                return None;
            };
            (kind == fallen && self.castable(mate, state)).then_some((
                slot,
                chance_pct,
                ability,
                state.level,
            ))
        })
    }
}

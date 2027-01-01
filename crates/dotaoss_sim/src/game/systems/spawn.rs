//! Putting an entity into the world with everything its kind needs.

use dotaoss_core::Spell;
use dotaoss_core::bounded_pool::SUMMON_BUDGET;
use dotaoss_core::{
    COURIER, COURIER_ABILITIES, HERO, ModifierKind, NeutralAbility, NeutralKind, UnitDef,
    effect_def, hero_def, neutral_ability_level, rules,
};
use dotaoss_proto::{
    AbilityId, Angle, CreepTier, EventKind, Fixed, HeroId, Inflictor, SceneAudience, SlotId, Team,
    Vec2,
};

use crate::game::specialist::{SummonMirror, SummonOverlay, SummonRule};
use crate::game::{
    AbilityBook, AbilityState, Action, ActionState, AppliedModifier, AppliedOrigin, Bounty,
    CampHome, Def, Drift, Entity, Errand, Event, EventVisibility, Expiry, Health, Hull, Inventory,
    Lane, LaneAi, Level, MAX_SPAWN_MODIFIERS, Mana, March, Mark, Modifier, Modifiers, Motion,
    NeutralAi, Orders, Plan, Rax, Route, Tier, Transform, UnitOrder, Upgrades, World,
    check_spawn_modifier, hero_kit, wire_id,
};

#[derive(Clone, Copy, Default)]
pub enum SummonIntent {
    #[default]
    Idle,
    Attack {
        target: Entity,
        last_seen: Vec2,
    },
    NearbyEnemy,
}

#[derive(Clone, Copy, Default)]
pub struct SummonSpec {
    pub on_death: Option<AbilityId>,
    pub bound_target: Option<Entity>,
    pub bound_parent: Option<Entity>,
    pub mirror: SummonMirror,
    pub initial_intent: SummonIntent,
}

/// Which building of a side one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Fountain,
    Ancient,
    Tower { lane: u8, tier: u8 },
    Barracks { lane: u8, ranged: bool },
    Filler,
}

fn neutral_ability_book(kind: NeutralKind, level: u8) -> AbilityBook {
    AbilityBook {
        slots: kind
            .neutral()
            .abilities
            .iter()
            .map(|ability| AbilityState {
                id: ability.id(),
                level: level.min(ability.entry().def.max_level),
                cooldown: 0,
                auto_cast: dotaoss_core::passive_policy::autocast_on_learn(ability.id()),
            })
            .collect(),
        ..AbilityBook::default()
    }
}

impl World {
    /// What every kind stands on: where it is, what it is, whose it is, and
    /// the pools it fills once its stats are known.
    ///
    /// Health and mana start empty; [`derive_stats`](crate::game::derive_stats)
    /// fills them the first time it sees the entity.
    pub fn spawn_body(&mut self, def: &'static UnitDef, team: Team, pos: Vec2) -> Entity {
        // Moving bodies share placement before creation, including rune copies.
        // Immobile map objects and planted wards retain their own placement rules.
        let body = crate::game::LandingBody::of_def(def, team);
        let pos = if def.move_speed > 0 && !self.field_placement_clear(body, pos) {
            self.resolve_landing_as(body, pos).at
        } else {
            pos
        };
        let entity = self.spawn();
        self.def
            .insert(entity, Def::placed(self.map, def, team, pos));
        self.kind.insert(entity, def.kind);
        if let Some(tier @ (CreepTier::Super | CreepTier::Mega)) = def.tier {
            assert!(dotaoss_core::kind_def(def.kind).lane_creep);
            self.creep_tier.insert(entity, tier);
        }
        if def.base_level > 1 {
            self.level.insert(entity, Level(def.base_level));
        }
        self.set_team(entity, team);
        self.transform.insert(
            entity,
            Transform {
                pos,
                facing: Angle::default(),
            },
        );
        self.health.insert(entity, Health { hp: Fixed::ZERO });
        let innate = def.innate.iter();
        let worn = innate.map(|&kind| Modifier::new(kind, Some(entity), None, None));
        self.modifiers
            .insert(entity, Modifiers::from_vec(worn.collect()));
        if def.max_mana > 0 {
            self.mana.insert(entity, Mana::new(Fixed::ZERO));
        }
        if !def.abilities.is_empty() {
            self.abilities.insert(
                entity,
                crate::game::AbilityBook {
                    slots: def
                        .abilities
                        .iter()
                        .map(|&id| crate::game::AbilityState {
                            id,
                            level: 1,
                            cooldown: 0,
                            auto_cast: false,
                        })
                        .collect(),
                    ..crate::game::AbilityBook::default()
                },
            );
        }
        if def.bounty_gold.max > 0 || def.bounty_xp > 0 || def.bounty_team > 0 {
            self.bounty.insert(
                entity,
                Bounty {
                    gold: def.bounty_gold,
                    bonus: 0,
                    team: def.bounty_team,
                    xp: def.bounty_xp,
                },
            );
        }
        self.apply_spawn_modifiers(entity);
        entity
    }

    /// Puts every trusted match-setup modifier that takes a unit on it, each
    /// with its own countdown, replacing what setup put there before.
    ///
    /// Runs for every body stood up, a respawned hero included. What a cheat
    /// put on the unit is left alone. Panics on a rule that was never checked.
    pub fn apply_spawn_modifiers(&mut self, entity: Entity) {
        if self.spawn_modifiers.is_empty() {
            return;
        }
        assert!(
            self.spawn_modifiers.len() <= MAX_SPAWN_MODIFIERS,
            "a match may carry at most {} spawn modifiers",
            MAX_SPAWN_MODIFIERS
        );
        let Some(Def(def, _)) = self.def.get(entity).copied() else {
            return;
        };
        let team = self.team.get(entity).copied();
        let mut applied = self.applied.get(entity).cloned().unwrap_or_default();
        applied.retain(|held| held.origin != AppliedOrigin::Setup);
        let mut fits = true;
        for (at, rule) in self.spawn_modifiers.iter().enumerate() {
            if let Err(error) = check_spawn_modifier(rule) {
                panic!("spawn modifier {at} was applied without being checked: {error}");
            }
            if rule.select.takes(def.kind, team) {
                fits &= applied.try_push(AppliedModifier {
                    spec: rule.spec,
                    ticks_left: rule.duration.ticks_left(),
                    origin: AppliedOrigin::Setup,
                });
            }
        }
        if !fits {
            self.note_drift(Drift::new(
                "a unit carries more applied modifiers than it may",
            ));
        } else if applied.is_empty() {
            self.applied.remove(entity);
        } else {
            self.applied.insert(entity, applied);
        }
    }

    /// Puts the trusted match-setup modifiers on every unit already standing.
    pub fn apply_spawn_modifiers_to_all(&mut self) {
        if self.spawn_modifiers.is_empty() {
            return;
        }
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            self.apply_spawn_modifiers(entity);
        }
        self.recycle_entity_snapshot(entities);
    }

    /// The room a body takes on the ground and the edge it is reached at.
    pub fn give_hull(&mut self, entity: Entity, def: &UnitDef) {
        self.hull.insert(
            entity,
            Hull {
                collision: Fixed::from_int(def.collision),
                bound: Fixed::from_int(def.bound),
            },
        );
    }

    pub fn give_summon_spell(
        &mut self,
        unit: crate::game::Entity,
        id: dotaoss_proto::AbilityId,
        cooldown: u32,
    ) {
        if !self.action.contains(unit) {
            self.give_action(unit);
        }
        if !self.orders.contains(unit) {
            self.give_orders(unit);
        }
        self.abilities.insert(
            unit,
            crate::game::AbilityBook {
                slots: vec![crate::game::AbilityState {
                    id,
                    level: 1,
                    cooldown,
                    auto_cast: false,
                }],
                ..crate::game::AbilityBook::default()
            },
        );
    }

    pub fn give_action(&mut self, entity: Entity) {
        self.action.insert(
            entity,
            Action {
                state: ActionState::Ready,
                attack_cooldown: 0,
                orb: None,
            },
        );
    }

    /// A body that takes orders, told nothing yet, with the route, the plan
    /// and the motion a walk keeps, all empty.
    pub fn give_orders(&mut self, entity: Entity) {
        self.orders.insert(
            entity,
            Orders {
                current: UnitOrder::Idle,
                cooldown: 0,
                release_cooldown: 0,
                demoted: None,
                pending: None,
                pending_tolerance: None,
                pending_gap: None,
                turning_to: None,
                immediate: None,
            },
        );
        self.route.insert(entity, Route::none());
        self.plan.insert(entity, Plan::none());
        self.motion.insert(entity, Motion::default());
    }

    /// Builds a hero's fresh ability book, including the map's objective interactions.
    pub fn fresh_hero_book(&self, hero: HeroId) -> AbilityBook {
        let mut book = hero_kit(hero);
        book.grant(1);
        for slot in &mut book.slots {
            if slot.level > 0
                && dotaoss_core::ability_def(slot.id)
                    .is_some_and(|def| dotaoss_core::cast_plan::cast_plan(def).cooldown_at_spawn)
            {
                slot.cooldown = dotaoss_core::ability_cooldown(slot.id, slot.level);
            }
        }
        book.slots
            .extend(self.interactions().map(|id| AbilityState {
                id,
                level: 1,
                cooldown: 0,
                auto_cast: false,
            }));
        super::invoker::lay_out_invoked_spells(&mut book);
        super::kez::lay_out_disciplines(&mut book);
        super::morphling::lay_out_shifts(&mut book);
        book
    }

    /// Puts a hero on the map for a seat.
    pub fn spawn_hero(&mut self, team: Team, pos: Vec2, slot: SlotId, hero: HeroId) -> Entity {
        let body = hero_def(hero).map_or(&HERO, |def| def.unit);
        let entity = self.spawn_body(body, team, pos);
        if let Some(transform) = self.transform.get_mut(entity) {
            transform.facing = rules::hero_spawn_facing(team);
        }
        self.give_hull(entity, body);
        self.give_action(entity);
        self.give_orders(entity);
        self.owner.insert(entity, slot);
        self.hero.insert(entity, hero);
        self.active_heroes.invalidate();
        self.level.insert(entity, Level(1));
        let book = self.fresh_hero_book_for(slot, hero);
        self.abilities.insert(entity, book);
        let mut bag = Inventory::of_hero(slot, self.tick);
        if self.has_ability_or_innate(entity, dotaoss_proto::AbilityId::GRIS_GRIS) {
            super::gear::place_innate_neutral(
                &mut bag,
                crate::game::ItemStack::granted(
                    dotaoss_proto::ItemId::GRISGRIS,
                    slot,
                    self.tick,
                    1,
                ),
            );
        }
        self.inventory.insert(entity, bag);
        if self.has_ability_or_innate(entity, dotaoss_proto::AbilityId::BEX_MADNESS) {
            self.apply_ability_stat_mod(
                entity,
                ModifierKind::stat_mod(
                    dotaoss_proto::EffectId::BEX_MADNESS_INTRINSIC,
                    dotaoss_core::StatDelta::ZERO,
                    dotaoss_core::ModFlags::NONE,
                ),
                Some(entity),
                dotaoss_proto::AbilityId::BEX_MADNESS,
                None,
            );
        }
        if self.has_ability_or_innate(entity, dotaoss_proto::AbilityId::SWITCH_DISCIPLINE) {
            self.apply_discipline(entity, false);
        }
        entity
    }

    /// Lays a seat's hero down for `wait` ticks: it leaves the map and keeps
    /// all else, as Dota's dead hero, which is never created again (see
    /// [`World::leave_the_map`]). Counting the death and paying for it are
    /// the caller's: an Aegis's rising is a lying down that counts as none.
    pub fn lay_hero_down(&mut self, index: usize, wait: u32) {
        self.mark_changed();
        assert!(wait > 0, "a hero lies dead at least a tick");
        let Some(hero) = self.seats[index].unit else {
            return;
        };
        self.leave_the_map(hero);
        self.seats[index].death_recap = None;
        self.seats[index].fell = self.tick;
        self.seats[index].respawn_left = wait;
        // Its numbers are those of what it still wears.
        self.refresh_stats();
    }

    pub fn tell_initial_hero_spawns(&mut self) {
        for index in 0..self.seats.len() {
            if let Some(hero) = self.seats[index].unit {
                self.tell_unit_spawned(hero, None, None);
            }
        }
    }

    pub fn tell_unit_spawned(
        &mut self,
        unit: Entity,
        source: Option<Entity>,
        inflictor: Option<Inflictor>,
    ) {
        let (Some(body), Some(&kind)) = (self.transform.get(unit), self.kind.get(unit)) else {
            return;
        };
        let illusion = self.wears_illusion(unit);
        if let Some(cause) = inflictor.filter(|_| !illusion) {
            self.summoned_by.insert(unit, cause);
        }
        let visible_to = if illusion {
            self.team
                .get(unit)
                .map_or(EventVisibility::Nobody, |&team| {
                    EventVisibility::of(team == Team::Radiant, team == Team::Dire)
                })
        } else {
            self.scene_actor_audience(unit)
        };
        let source_told_to = source.map_or(EventVisibility::Nobody, |source| {
            self.scene_actor_audience(source)
        });
        self.events.push(Event::Fact {
            kind: EventKind::UnitSpawned {
                unit: wire_id(unit),
                kind: self.project_unit_kind(unit, kind),
                hero: self.hero.get(unit).copied(),
                source: source.map(|source| Box::new(wire_id(source))),
                inflictor,
                at: body.pos,
                facing: body.facing,
                audience: Some(SceneAudience {
                    event: visible_to.seen_by(),
                    source: source_told_to.seen_by(),
                    ..SceneAudience::default()
                }),
            },
            visible_to,
            gold_hidden_from: None,
            source_told_to,
        });
    }

    fn tell_unit_respawned(&mut self, unit: Entity) {
        let Some(body) = self.transform.get(unit) else {
            return;
        };
        let visible_to = self.scene_actor_audience(unit);
        self.events.push(Event::Fact {
            kind: EventKind::UnitRespawned {
                unit: wire_id(unit),
                at: body.pos,
                facing: body.facing,
                audience: Some(SceneAudience {
                    event: visible_to.seen_by(),
                    ..SceneAudience::default()
                }),
            },
            visible_to,
            gold_hidden_from: None,
            source_told_to: visible_to,
        });
    }

    /// Stands a seat's fallen hero up at `at`, full and fresh, with no order
    /// in hand: the same entity that fell. Where it stands up and what it
    /// wears for it are the caller's: the fountain's invulnerability for a
    /// respawn, nothing for an Aegis's rising.
    pub fn raise_fallen_hero(&mut self, index: usize, at: Vec2) {
        let at = match self.seats[index].unit {
            Some(hero) if self.entities.contains(hero) => self.settle_landing_for(hero, at).at,
            _ => at,
        };
        let Some(hero) = self.seats[index].unit else {
            return;
        };
        let body = hero_def(self.seats[index].hero).map_or(&HERO, |def| def.unit);
        if !self.stand_on_the_map(hero, body, at) {
            self.seats[index].respawn_left = 1;
            return;
        }
        self.seats[index].respawn_left = 0;
        self.seats[index].death_recap = None;
        self.seats[index].reincarnating_at = None;
        if self.seats[index].created {
            self.set_order(hero, crate::game::UnitOrder::Stand);
        }
        self.settle();
        self.fill_pools(hero);
        if let Some(book) = self.abilities.get_mut(hero) {
            for slot in &mut book.slots {
                if slot.id == dotaoss_proto::AbilityId::FOWL_PLAY {
                    slot.cooldown = 0;
                }
            }
        }
        self.fill_cheese_barrier(hero);
        self.on_hero_respawn_lion(index);
        self.on_hero_respawn_undying(index);
        self.tell_unit_respawned(hero);
    }

    /// Takes a unit that respawns (a hero, a courier) off the map and keeps
    /// it: it stands nowhere, so nothing sees it, aims at it, walks round it
    /// or reaches it with an aura; it acts on nothing and takes no order; its
    /// pools are empty. Its book, its bag, its level and what it gathered stay
    /// on it; the modifiers Dota removes on death go.
    fn leave_the_map(&mut self, unit: Entity) {
        self.detach_body(unit);
        self.remove_modifiers_where(unit, crate::game::RemovalReason::Teardown, |held| {
            !(held.ticks_left != Some(0)
                && effect_def(held.kind.effect_id()).is_some_and(|def| def.kept_through_death))
        });
        if let Some(health) = self.health.get_mut(unit) {
            health.hp = Fixed::ZERO;
        }
        if let Some(mana) = self.mana.get_mut(unit) {
            mana.mana = Fixed::ZERO;
        }
    }

    /// Puts a unit taken off the map back on it at `at`, as `body` stands:
    /// seen by its own side from this moment, with a body, ready to act and
    /// told nothing, its match-setup modifiers put on afresh.
    fn stand_on_the_map(&mut self, unit: Entity, body: &UnitDef, at: Vec2) -> bool {
        let Some(team) = self.team.get(unit).copied() else {
            return false;
        };
        let mut placement = self.landing_body(unit);
        placement.radius = Fixed::from_int(body.collision);
        let Some(at) = self.place_body(placement, at) else {
            return false;
        };
        self.transform.insert(
            unit,
            Transform {
                pos: at,
                facing: Angle::default(),
            },
        );
        self.demo_last_transform.remove(unit);
        self.set_team(unit, team);
        self.give_hull(unit, body);
        self.give_action(unit);
        self.give_orders(unit);
        self.apply_spawn_modifiers(unit);
        true
    }

    /// Lays a seat's courier down for `wait` ticks, off the map as a fallen
    /// hero is: the same courier stands again, with what it carried.
    pub fn lay_courier_down(&mut self, index: usize, wait: u32) {
        assert!(wait > 0, "a courier lies dead at least a tick");
        let Some(courier) = self.seats[index].courier else {
            return;
        };
        self.leave_the_map(courier);
        self.seats[index].courier_left = wait;
    }

    /// Stands a seat's fallen courier up at `at`, full, phased and on no
    /// errand, as it first stood. Returns whether the courier was placed on the map.
    pub fn raise_fallen_courier(&mut self, index: usize, at: Vec2) -> bool {
        let Some(courier) = self.seats[index].courier else {
            return false;
        };
        if !self.stand_on_the_map(courier, &COURIER, at) {
            self.seats[index].courier_left = 1;
            return false;
        }
        self.put_courier_phased(courier);
        self.errand.insert(courier, Errand::None);
        self.seats[index].courier_left = 0;
        self.settle();
        self.fill_pools(courier);
        true
    }

    /// Puts a lane creep on the map, to march its lane from where it stands.
    pub fn spawn_creep(
        &mut self,
        def: &'static UnitDef,
        team: Team,
        pos: Vec2,
        lane: u8,
        upgrades: u32,
    ) -> Entity {
        let next = self
            .lane_routes
            .as_ref()
            .filter(|_| team != Team::Neutral)
            .and_then(|routes| {
                routes
                    .get(dotaoss_core::team_index(team))
                    .and_then(|side| side.get(usize::from(lane)))
            })
            .and_then(|route| {
                route
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, spot)| pos.distance_squared(**spot))
                    .map(|(step, _)| u16::try_from(step).unwrap_or(u16::MAX))
            })
            .unwrap_or(0);
        self.spawn_creep_with_next(def, team, pos, lane, upgrades, next)
    }

    /// Puts a lane creep on the map, marching its lane from waypoint `next`.
    pub fn spawn_creep_with_next(
        &mut self,
        def: &'static UnitDef,
        team: Team,
        pos: Vec2,
        lane: u8,
        upgrades: u32,
        next: u16,
    ) -> Entity {
        let entity = self.spawn_body(def, team, pos);
        self.give_hull(entity, def);
        self.give_action(entity);
        self.give_orders(entity);
        self.lane.insert(entity, Lane(lane));
        self.set_upgrades(entity, def, upgrades);
        if def.kind == dotaoss_proto::UnitKind::CreepFlagbearer {
            self.pledge_flag_bonus(entity);
        }
        self.march.insert(
            entity,
            March {
                next,
                off_lane_ticks: 0,
            },
        );
        self.lane_ai.insert(
            entity,
            LaneAi {
                last_seen: None,
                keep_until: 0,
                roused_by: None,
                roused_at_own: false,
                first_wave: false,
                aggro_unlocked: false,
            },
        );
        entity
    }

    /// Puts a neutral on the map at its camp, asleep, with its abilities at
    /// the level a neutral spawned now holds them at.
    pub fn spawn_neutral(
        &mut self,
        kind: NeutralKind,
        pos: Vec2,
        camp: u8,
        upgrades: u32,
    ) -> Entity {
        self.spawn_neutral_home(kind, pos, Some(camp), upgrades)
    }

    /// The same neutral lifecycle for camp members and independent bosses.
    pub fn spawn_neutral_home(
        &mut self,
        kind: NeutralKind,
        pos: Vec2,
        camp: Option<u8>,
        upgrades: u32,
    ) -> Entity {
        let def = kind.def();
        let entity = self.spawn_body(def, Team::Neutral, pos);
        if def.collision > 0 || def.bound > 0 {
            self.give_hull(entity, def);
        }
        if def.damage > 0 {
            self.give_action(entity);
        }
        self.give_orders(entity);
        self.neutral.insert(entity, kind);
        let clock_steps = kind.neutral().growth.map_or(0, |growth| {
            growth.clock.count(self.clock(), self.schedule())
        });
        let steps = upgrades.max(clock_steps);
        self.set_neutral_upgrades(entity, steps);
        if kind
            .neutral()
            .abilities
            .contains(&dotaoss_core::NeutralAbility::GoldUpgrade)
            && let Spell::GoldUpgrade {
                gold_pct, xp_pct, ..
            } = dotaoss_core::NeutralAbility::GoldUpgrade.spell()
        {
            let (gold, xp) = def.upgraded_bounty(steps);
            let gold = self.roll_gold_times(gold, 1) * gold_pct / 100;
            if let Some(bounty) = self.bounty.get_mut(entity) {
                bounty.gold = dotaoss_core::GoldRange::exactly(gold);
                bounty.xp = xp * xp_pct / 100;
            }
        }
        let level = neutral_ability_level(self.clock(), self.schedule());
        self.abilities
            .insert(entity, neutral_ability_book(kind, level));
        let intrinsics: Vec<_> = kind
            .neutral()
            .abilities
            .iter()
            .filter_map(|ability| {
                let breakable = match ability.spell() {
                    Spell::Intrinsic { .. } | Spell::GoldUpgrade { .. } => false,
                    Spell::Block { breakable, .. } => *breakable,
                    _ => return None,
                };
                let mut held = Modifier::new(
                    ModifierKind::Spell {
                        ability: *ability,
                        level: level.min(ability.entry().def.max_level),
                        amount: 0,
                    },
                    Some(entity),
                    Some(Inflictor::Ability(ability.id())),
                    None,
                );
                held.set_breakable(breakable);
                Some(held)
            })
            .collect();
        for held in intrinsics {
            self.put_modifier(entity, held);
        }
        self.camp_home.insert(
            entity,
            CampHome {
                camp,
                home: pos,
                stacked: false,
                stacked_by: None,
            },
        );
        self.neutral_ai.insert(
            entity,
            NeutralAi {
                leash_left: kind.neutral().home.window,
                reaggro_block: 0,
                going_home: false,
                roused_by: None,
                fleeing: None,
                awake: false,
            },
        );
        entity
    }

    /// Records how many upgrade intervals a creep stands after, and sets
    /// what killing it pays to its kind's bounty raised by as many steps.
    pub fn set_upgrades(&mut self, entity: Entity, def: &UnitDef, upgrades: u32) {
        self.upgrades
            .insert(entity, Upgrades(upgrades.min(rules::WAVE_UPGRADE_CAP)));
        self.raise_bounty(entity, def, upgrades);
    }

    /// Raises a neutral that grows with the clock by `count` intervals:
    /// Dota's hidden neutral_upgrade, a modifier no client is told of. One
    /// that does not grow is left as it is.
    pub fn set_neutral_upgrades(&mut self, entity: Entity, count: u32) {
        let Some(kind) = self.neutral.get(entity).copied() else {
            return;
        };
        if kind == dotaoss_core::NeutralKind::SkeletonWarrior {
            return;
        }
        let Some(growth) = kind.neutral().growth else {
            return;
        };
        self.modifiers.set_count(
            ModifierKind::neutral_upgrade,
            count,
            (entity, growth.ability.id()),
        );
        if self.team.get(entity) == Some(&Team::Neutral)
            && !kind
                .neutral()
                .abilities
                .contains(&dotaoss_core::NeutralAbility::GoldUpgrade)
        {
            self.raise_bounty(entity, kind.def(), count);
        }
    }

    /// Raises a living neutral creep's innate ability slots and intrinsic spell modifiers to
    /// `target_level` (clamped to each ability's `max_level`, never downgrading higher ranks).
    pub fn raise_neutral_abilities(&mut self, entity: Entity, target_level: u8) {
        let most = |ability: NeutralAbility| target_level.min(ability.entry().def.max_level);
        // To open a row for writing has the unit's stats worked out anew, and this is asked of every neutral on every
        // tick: almost always nothing rises.
        let learns = self.abilities.get(entity).is_some_and(|book| {
            book.slots.iter().any(|slot| {
                NeutralAbility::of(slot.id).is_some_and(|ability| slot.level < most(ability))
            })
        });
        let grows = self.modifiers.get(entity).is_some_and(|mods| {
            mods.iter().any(|held| {
                held.source == Some(entity)
                    && matches!(held.kind, ModifierKind::Spell { ability, level, .. } if level < most(ability))
            })
        });
        if !learns && !grows {
            return;
        }
        if let Some(book) = self.abilities.get_mut(entity) {
            for slot in &mut book.slots {
                if let Some(ability) = NeutralAbility::of(slot.id) {
                    slot.level = slot.level.max(most(ability));
                }
            }
        }
        if let Some(mods) = self.modifiers.get_mut(entity) {
            for held in mods.iter_mut() {
                if held.source == Some(entity)
                    && let ModifierKind::Spell {
                        ability,
                        ref mut level,
                        ..
                    } = held.kind
                {
                    *level = (*level).max(most(ability));
                }
            }
        }
        self.ensure_stats(entity);
    }

    /// What killing a creep pays once it has been raised by `upgrades`
    /// intervals.
    fn raise_bounty(&mut self, entity: Entity, def: &UnitDef, upgrades: u32) {
        if let Some(bounty) = self.bounty.get_mut(entity) {
            (bounty.gold, bounty.xp) = def.upgraded_bounty(upgrades);
        }
    }

    /// Puts a building on the map at its place.
    pub fn spawn_building(
        &mut self,
        def: &'static UnitDef,
        team: Team,
        pos: Vec2,
        place: Place,
    ) -> Entity {
        let entity = self.spawn_body(def, team, pos);
        if let Some(facing) = self.building_facing(team, pos, place)
            && let Some(tr) = self.transform.get_mut(entity)
        {
            tr.facing = facing;
        }
        self.give_hull(entity, def);
        self.give_action(entity);
        self.give_backdoor(entity);
        match place {
            Place::Fountain | Place::Ancient | Place::Filler => {}
            Place::Tower { lane, tier } => {
                self.lane.insert(entity, Lane(lane));
                self.tier.insert(entity, Tier(tier));
                self.give_orders(entity);
            }
            Place::Barracks { lane, ranged } => {
                self.lane.insert(entity, Lane(lane));
                self.rax.insert(entity, Rax { ranged });
            }
        }
        entity
    }

    fn building_facing(&self, team: Team, pos: Vec2, place: Place) -> Option<dotaoss_proto::Angle> {
        let side = dotaoss_core::side_index(team)?;
        match place {
            Place::Fountain => Some(self.map.fountain_poses[side].facing),
            Place::Ancient => self.map.ancient_poses[side].map(|pose| pose.facing),
            Place::Tower { .. } => {
                let (rows, poses) = if side == 0 {
                    (self.map.radiant_towers, self.map.radiant_tower_poses)
                } else {
                    (self.map.dire_towers, self.map.dire_tower_poses)
                };
                rows.iter()
                    .position(|&(_, _, at)| at == pos)
                    .and_then(|idx| poses.get(idx))
                    .map(|pose| pose.facing)
            }
            Place::Barracks { .. } => self.map.barracks[side]
                .iter()
                .position(|&(_, _, at)| at == pos)
                .and_then(|idx| self.map.barracks_poses[side].get(idx))
                .map(|pose| pose.facing),
            Place::Filler => self.map.fillers[side]
                .iter()
                .position(|&at| at == pos)
                .and_then(|idx| self.map.filler_poses[side].get(idx))
                .map(|pose| pose.facing),
        }
    }

    /// Puts one of the map's objectives up: a building that stands where it
    /// is put, takes room and does nothing of its own.
    pub fn spawn_objective(&mut self, def: &'static UnitDef, team: Team, pos: Vec2) -> Entity {
        let entity = self.spawn_body(def, team, pos);
        self.give_hull(entity, def);
        entity
    }

    /// Puts a courier on the map for a seat, carrying what it is handed.
    pub fn spawn_courier(
        &mut self,
        team: Team,
        pos: Vec2,
        slot: SlotId,
        load: Inventory,
    ) -> Entity {
        let entity = self.spawn_body(&COURIER, team, pos);
        self.give_hull(entity, &COURIER);
        self.give_action(entity);
        self.give_orders(entity);
        self.owner.insert(entity, slot);
        self.inventory.insert(entity, load);
        let mut book = AbilityBook {
            slots: COURIER_ABILITIES
                .into_iter()
                .chain(dotaoss_core::COURIER_HIDDEN_ABILITIES)
                .map(|id| AbilityState {
                    id,
                    level: 0,
                    cooldown: 0,
                    auto_cast: false,
                })
                .collect(),
            tree: None,
            talent_keys: None,
            talents: dotaoss_proto::Talents::default(),
            attribute_bonus: 0,
            free_levels: 0,
            edda_skill: None,
            layout: Default::default(),
            aoe_kept: Vec::new(),
        };
        book.slots
            .extend(self.every_units_interactions().map(|id| AbilityState {
                id,
                level: 0,
                cooldown: 0,
                auto_cast: false,
            }));
        book.grant(1);
        self.abilities.insert(entity, book);
        self.level.insert(entity, Level(1));
        self.put_courier_phased(entity);
        self.errand.insert(entity, Errand::None);
        entity
    }

    /// Phased from the start (Liquipedia, Courier: "The permanent phased
    /// movement is granted by a status buff", `modifier_phased`).
    fn put_courier_phased(&mut self, courier: Entity) {
        self.put_modifier(
            courier,
            Modifier::new(ModifierKind::Phased, Some(courier), None, None),
        );
    }

    /// Raises an entity to a level: what its kind gains a level comes with
    /// it ([`UnitDef::per_level`]), the bounty its fall pays every enemy
    /// seat and the abilities the level opens among them.
    pub fn set_level(&mut self, entity: Entity, level: u8) {
        self.level.insert(entity, Level(level));
        if let (Some(Def(def, _)), Some(bounty)) =
            (self.def.get(entity).copied(), self.bounty.get_mut(entity))
        {
            bounty.team = def.bounty_team + def.per_level.team_gold * (i32::from(level.max(1)) - 1);
        }
        if let Some(book) = self.abilities.get_mut(entity) {
            book.grant(level);
        }
    }

    /// Stands a ward at a spot for so many ticks; `by` is who stood it, and
    /// with what.
    pub fn spawn_ward(
        &mut self,
        def: &'static UnitDef,
        (team, pos): (Team, Vec2),
        ticks: u32,
        by: (Option<Entity>, Option<Inflictor>),
    ) -> Entity {
        let entity = self.spawn_body(def, team, pos);
        if def.collision > 0 || def.bound > 0 {
            self.give_hull(entity, def);
        }
        if by.1 == Some(Inflictor::Item(dotaoss_proto::ItemId::OBSERVER_WARD)) {
            let planter = by.0.and_then(|planter| self.owner_seat_of(planter));
            self.observer_planters.insert(entity, planter);
        }
        self.give_timed_life(entity, ticks, by);
        self.ensure_stats(entity);
        self.tell_unit_spawned(entity, by.0, by.1);
        entity
    }

    /// Gives a unit a life of so many ticks, as Dota's `modifier_kill`: it is
    /// gone once the modifier runs out. `by` is who called it up, and with
    /// what.
    pub fn give_timed_life(
        &mut self,
        unit: Entity,
        ticks: u32,
        (source, inflictor): (Option<Entity>, Option<Inflictor>),
    ) {
        self.put_modifier(
            unit,
            Modifier::new(ModifierKind::TimedLife, source, inflictor, Some(ticks)),
        );
    }

    pub fn timed_life(&self, unit: Entity) -> Option<&Modifier> {
        self.modifiers
            .get(unit)?
            .active()
            .find(|held| held.kind == ModifierKind::TimedLife)
    }

    /// An entity of a side standing at a spot, with nothing else to it.
    pub fn spawn_placed(&mut self, pos: Vec2, facing: Angle, side: Team) -> Entity {
        let entity = self.spawn();
        self.transform.insert(entity, Transform { pos, facing });
        self.set_team(entity, side);
        entity
    }

    /// Takes an entity [`World::spawn_placed`] stood up out of the world.
    pub fn discard(&mut self, entity: Entity) {
        self.transform.remove(entity);
        self.team.remove(entity);
        self.despawn(entity);
    }

    /// Leaves an ability's mark at a spot, on the caster's side, for so many
    /// ticks. Zero ticks leaves one that stands until it is taken.
    pub fn spawn_mark(
        &mut self,
        ability: AbilityId,
        owner: Entity,
        pos: Vec2,
        ticks: u32,
    ) -> Entity {
        let side = self.team.get(owner).copied().unwrap_or(Team::Neutral);
        let entity = self.spawn_placed(pos, Angle::default(), side);
        self.mark.insert(entity, Mark { ability, owner });
        if ticks > 0 {
            self.expiry.insert(entity, Expiry { ticks_left: ticks });
        }
        entity
    }

    pub fn take_mark(&mut self, entity: Entity) {
        self.mark.remove(entity);
        self.expiry.remove(entity);
        self.discard(entity);
    }

    /// The mark one caster's ability is showing, if it is showing one.
    pub fn mark_of(&self, owner: Entity, ability: AbilityId) -> Option<Entity> {
        self.entities.iter().find(|entity| {
            self.mark
                .get(*entity)
                .is_some_and(|mark| mark.owner == owner && mark.ability == ability)
        })
    }

    /// Makes room for one more timed summon of `owner`, forgetting the dead ones first.
    ///
    /// `owner_cap` is a rule of the ability (a recast that replaces the last cast's units, the
    /// oldest first), never a bound on memory: an ability without that rule passes zero. What
    /// bounds the match is [`SUMMON_BUDGET`], which `side` can never spend on the other's behalf.
    pub fn reserve_timed_summon_slot(
        &mut self,
        owner: Entity,
        side: Team,
        ability: AbilityId,
        owner_cap: usize,
    ) {
        const _: () = assert!(crate::game::MAX_TIMED_SUMMONS == SUMMON_BUDGET.total());
        let mut existing = std::mem::take(&mut self.timed_summons.0);
        existing.retain(|s| self.alive(s.entity));
        let mut evicted = Vec::new();
        if owner_cap > 0 {
            let matching = existing
                .iter()
                .filter(|s| s.owner == owner && s.ability == ability)
                .count();
            let mut drop_matching = (matching + 1).saturating_sub(owner_cap);
            if drop_matching > 0 {
                existing.retain(|s| {
                    if drop_matching > 0 && s.owner == owner && s.ability == ability {
                        drop_matching -= 1;
                        evicted.push(s.entity);
                        false
                    } else {
                        true
                    }
                });
            }
        }
        let side_count = existing
            .iter()
            .filter(|s| self.team.get(s.entity).copied().unwrap_or(Team::Neutral) == side)
            .count();
        let spent = existing.len() >= SUMMON_BUDGET.total();
        if side_count >= SUMMON_BUDGET.share(side) || spent {
            let victim = existing
                .iter()
                .position(|s| s.owner == owner)
                .or_else(|| {
                    existing.iter().position(|s| {
                        self.team.get(s.entity).copied().unwrap_or(Team::Neutral) == side
                    })
                })
                .or_else(|| spent.then_some(0));
            if let Some(idx) = victim {
                evicted.push(existing.remove(idx).entity);
            }
        }
        self.timed_summons.0 = existing;
        for old in evicted {
            if self.entities.contains(old) {
                self.despawn(old);
            }
        }
    }

    pub fn spawn_remnant_unit(
        &mut self,
        owner: Entity,
        def: &'static dotaoss_core::UnitDef,
        ability: AbilityId,
        at: Vec2,
        ticks: u32,
    ) -> Entity {
        let team = self.team.get(owner).copied().unwrap_or(Team::Neutral);
        let entity = self.spawn_body(def, team, at);
        if let Some(slot) = self.owner.get(owner).copied() {
            self.owner.insert(entity, slot);
        }
        self.give_timed_life(
            entity,
            ticks,
            (Some(owner), Some(Inflictor::Ability(ability))),
        );
        self.ensure_stats(entity);
        self.fill_pools(entity);
        self.tell_unit_spawned(entity, Some(owner), Some(Inflictor::Ability(ability)));
        entity
    }

    /// Spawns a bounded hero summon or ward of `def` at `pos` owned by `owner` for `ability`,
    /// attaching `TimedLife` (`duration_ticks`), optional fixed hero-hit count health (`fixed_hits`,
    /// where each hero attack removes 1 pip = 4 quarter-pips), and enforcing `owner_cap` (FIFO
    /// expiring the oldest active summon of `(owner, ability)` when over cap) plus `ResetHero`
    /// cleanup.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_timed_summon(
        &mut self,
        owner: Entity,
        ability: AbilityId,
        def: &'static UnitDef,
        pos: Vec2,
        duration_ticks: u32,
        fixed_hits: Option<u16>,
        owner_cap: usize,
    ) -> Entity {
        self.spawn_timed_summon_with_radius(
            owner,
            ability,
            def,
            pos,
            duration_ticks,
            fixed_hits,
            owner_cap,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_summon_with(
        &mut self,
        owner: Entity,
        ability: AbilityId,
        def: &'static UnitDef,
        pos: Vec2,
        ticks: u32,
        hits: Option<u16>,
        cap: usize,
        spec: SummonSpec,
    ) -> Entity {
        let unit = self.spawn_timed_summon(owner, ability, def, pos, ticks, hits, cap);
        if spec.on_death.is_some()
            || spec.bound_target.is_some()
            || spec.bound_parent.is_some()
            || spec.mirror != SummonMirror::None
        {
            let overlay = self.summon_overlay(owner, spec.mirror, SummonOverlay::default());
            self.specialist.summon_rules.0.push(SummonRule {
                unit,
                owner,
                on_death: spec.on_death,
                bound_target: spec.bound_target,
                bound_parent: spec.bound_parent,
                mirror: spec.mirror,
                overlay,
            });
            if overlay != SummonOverlay::default() {
                self.settle_entity_stats(unit);
            }
        }
        let order = match spec.initial_intent {
            SummonIntent::Idle => None,
            SummonIntent::Attack { target, last_seen } if self.alive(target) => {
                Some(UnitOrder::Attack { target, last_seen })
            }
            SummonIntent::Attack { .. } => None,
            SummonIntent::NearbyEnemy => self
                .enemy_area_query(unit, pos, crate::game::Radius::aoe(def.acquisition), true)
                .and_then(|query| self.acquire(unit, query, crate::game::Prefer::HeroThenNearest))
                .and_then(|target| {
                    self.pos(target)
                        .map(|last_seen| UnitOrder::Attack { target, last_seen })
                }),
        };
        if let Some(order) = order {
            self.set_order(unit, order);
        }
        unit
    }

    fn summon_overlay(
        &self,
        owner: Entity,
        mirror: SummonMirror,
        previous: SummonOverlay,
    ) -> SummonOverlay {
        // Live 7029: Clinkz Skeleton Archers keep mirroring the dead owner's live stats
        // (so dropping a Divine Rapier on death drops archer damage from 92 -> 22, while
        // non-droppable items like Sacred Relic stay mirrored).
        if let SummonMirror::AttackRangeAndDamage { damage_pct } = mirror {
            return self.stats.get(owner).map_or(
                SummonOverlay {
                    attack_range: previous.attack_range,
                    attack_damage: previous.attack_damage,
                    ..SummonOverlay::default()
                },
                |stats| {
                    let avg_twice = i64::from(stats.damage) * 2 + i64::from(stats.damage_spread);
                    let damage = (avg_twice * i64::from(damage_pct) / 200)
                        .clamp(1, i64::from(i32::MAX)) as i32;
                    SummonOverlay {
                        attack_range: Some(stats.attack_range),
                        attack_damage: Some(damage),
                        ..SummonOverlay::default()
                    }
                },
            );
        }
        let Some(stats) = self.stats.get(owner).filter(|_| self.alive(owner)) else {
            return match mirror {
                SummonMirror::Pace => SummonOverlay {
                    pace: previous.pace,
                    ..SummonOverlay::default()
                },
                SummonMirror::AttackRange => SummonOverlay {
                    attack_range: previous.attack_range,
                    ..SummonOverlay::default()
                },
                _ => SummonOverlay::default(),
            };
        };
        match mirror {
            SummonMirror::Concealment { fade_ticks } if stats.hides => {
                let ready_at = previous
                    .concealment_ready_at
                    .unwrap_or_else(|| self.tick.saturating_add(fade_ticks));
                let hides = self.tick >= ready_at;
                SummonOverlay {
                    hides,
                    concealment_ready_at: Some(ready_at),
                    true_sight_immune: hides && stats.true_sight_immune,
                    ..SummonOverlay::default()
                }
            }
            SummonMirror::Pace => SummonOverlay {
                pace: previous.pace.or(Some(stats.move_speed)),
                ..SummonOverlay::default()
            },
            SummonMirror::AttackRange => SummonOverlay {
                attack_range: Some(stats.attack_range),
                ..SummonOverlay::default()
            },
            _ => SummonOverlay::default(),
        }
    }

    pub fn tick_summon_specs(&mut self) {
        let mut summons = std::mem::take(&mut self.specialist.summon_rules.0);
        summons.sort_unstable_by_key(|summon| summon.unit);
        let mut changed = Vec::new();
        summons.retain_mut(|summon| {
            if !self.alive(summon.unit) {
                return false;
            }
            if summon
                .bound_target
                .is_some_and(|target| !self.alive(target))
                || summon
                    .bound_parent
                    .is_some_and(|parent| !self.alive(parent))
            {
                self.despawn(summon.unit);
                return false;
            }
            let next = self.summon_overlay(summon.owner, summon.mirror, summon.overlay);
            if next != summon.overlay {
                summon.overlay = next;
                changed.push(summon.unit);
            }
            true
        });
        self.specialist.summon_rules.0 = summons;
        for unit in changed {
            self.settle_entity_stats(unit);
        }
    }

    pub fn settle_summon_fall(&mut self, fallen: &super::fight::FallenBody) {
        let rules = &self.specialist.summon_rules.0;
        if let Some((summon, ability, center)) = rules
            .iter()
            .find(|summon| summon.unit == fallen.body)
            .and_then(|summon| Some((*summon, summon.on_death?, fallen.pos?)))
        {
            let level = self.carried_level(summon.owner, ability);
            if level > 0 {
                match ability {
                    AbilityId::FROST_BLAST => {
                        self.frost_blast_at(summon.owner, usize::from(level - 1), center, None)
                    }
                    _ => unreachable!("unhandled summon death ability"),
                }
            }
        }
        let mut dependents: Vec<_> = self
            .specialist
            .summon_rules
            .0
            .iter()
            .filter(|summon| {
                summon.bound_target == Some(fallen.body)
                    || summon.bound_target == Some(fallen.root)
                    || summon.bound_parent == Some(fallen.body)
                    || summon.bound_parent == Some(fallen.root)
            })
            .map(|summon| summon.unit)
            .collect();
        dependents.sort_unstable();
        for unit in dependents {
            self.despawn(unit);
        }
    }

    /// Variant of [`Self::spawn_timed_summon`] that captures an explosion radius on creation.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_timed_summon_with_radius(
        &mut self,
        owner: Entity,
        ability: AbilityId,
        def: &'static UnitDef,
        pos: Vec2,
        duration_ticks: u32,
        fixed_hits: Option<u16>,
        owner_cap: usize,
        explosion_radius: Option<Fixed>,
    ) -> Entity {
        let team = self.team.get(owner).copied().unwrap_or(Team::Neutral);
        self.reserve_timed_summon_slot(owner, team, ability, owner_cap);
        let body = crate::game::LandingBody::of_def(def, team);
        let phased = def
            .innate
            .iter()
            .any(|m| matches!(*m, dotaoss_core::ModifierKind::Phased));
        let pos = if def.collision > 0
            && !def.flies
            && !def.pathing_flight
            && !phased
            && !matches!(
                ability,
                AbilityId::THE_SWARM
                    | AbilityId::PHANTOMS_EMBRACE
                    | AbilityId::POWER_COGS
                    | AbilityId::MASS_SERPENT_WARD
                    | AbilityId::SUPERNOVA
            )
            && self.overlaps_live_body(&[], Some(def.kind), body, pos)
        {
            self.open_landing_clear_of_bodies(&[], Some(def.kind), body, pos)
                .unwrap_or(pos)
        } else {
            pos
        };
        let entity = self.spawn_body(def, team, pos);
        if def.collision > 0 || def.bound > 0 {
            self.give_hull(entity, def);
        }
        if def.damage > 0 {
            self.give_action(entity);
        }
        if def.move_speed > 0 || def.damage > 0 {
            self.give_orders(entity);
        }
        if let Some(slot) = self.owner.get(owner).copied() {
            self.owner.insert(entity, slot);
        }
        self.give_summon_gate_warp(entity, def);
        if let Some(hits) = fixed_hits.filter(|&h| h > 0) {
            let target_hp = i32::from(hits) * dotaoss_core::QUARTERS_A_PIP;
            self.stat_bonus.insert(
                entity,
                crate::game::StatBonus {
                    max_hp: target_hp - def.max_hp,
                    damage: 0,
                    ..Default::default()
                },
            );
        }
        if duration_ticks > 0 {
            self.give_timed_life(
                entity,
                duration_ticks,
                (Some(owner), Some(Inflictor::Ability(ability))),
            );
        }
        self.timed_summons.push(crate::game::TimedSummon {
            entity,
            owner,
            ability,
            fixed_hits: fixed_hits.filter(|&h| h > 0),
            explosion_radius,
            invisible_again_at: None,
        });
        self.ensure_stats(entity);
        self.fill_pools(entity);
        self.tell_unit_spawned(entity, Some(owner), Some(Inflictor::Ability(ability)));
        entity
    }

    /// Spawns a unit `owner` controls for `ticks`, brought by an item rather than an ability
    /// (Book of the Dead): no per-ability cap, as the item's cooldown outlasts its summons.
    pub fn spawn_item_summon(
        &mut self,
        owner: Entity,
        item: dotaoss_proto::ItemId,
        def: &'static UnitDef,
        pos: Vec2,
        ticks: u32,
    ) -> Entity {
        let team = self.team.get(owner).copied().unwrap_or(Team::Neutral);
        let body = crate::game::LandingBody::of_def(def, team);
        let phased = def
            .innate
            .iter()
            .any(|m| matches!(*m, dotaoss_core::ModifierKind::Phased));
        let pos = if def.collision > 0
            && !def.flies
            && !def.pathing_flight
            && !phased
            && self.overlaps_live_body(&[], Some(def.kind), body, pos)
        {
            self.open_landing_clear_of_bodies(&[], Some(def.kind), body, pos)
                .unwrap_or(pos)
        } else {
            pos
        };
        let entity = self.spawn_body(def, team, pos);
        self.give_hull(entity, def);
        self.give_action(entity);
        self.give_orders(entity);
        if let Some(slot) = self.owner.get(owner).copied() {
            self.owner.insert(entity, slot);
        }
        if (def.template == dotaoss_core::NECRONOMICON_WARRIOR.template
            || def.template == dotaoss_core::NECRONOMICON_ARCHER.template)
            && let Some(book) = self.abilities.get_mut(entity)
        {
            for slot in &mut book.slots {
                slot.level = dotaoss_core::ability_def(slot.id).map_or(1, |d| d.max_level);
            }
        }
        self.give_summon_gate_warp(entity, def);
        self.give_timed_life(entity, ticks, (Some(owner), Some(Inflictor::Item(item))));
        self.ensure_stats(entity);
        self.fill_pools(entity);
        self.tell_unit_spawned(entity, Some(owner), Some(Inflictor::Item(item)));
        entity
    }

    /// Grants hidden `TWIN_GATE_WARP` to mobile, player-controlled summons (`OBJ-09`).
    pub fn give_summon_gate_warp(&mut self, entity: Entity, def: &'static UnitDef) {
        if def.move_speed == 0
            || !self.owner.contains(entity)
            || dotaoss_core::kind_def(def.kind).fixed
        {
            return;
        }
        let book = self
            .abilities
            .get_or_insert_with(entity, AbilityBook::default);
        if !book.slots.iter().any(|s| s.id == AbilityId::TWIN_GATE_WARP) {
            book.slots.push(AbilityState {
                id: AbilityId::TWIN_GATE_WARP,
                level: 1,
                cooldown: 0,
                auto_cast: false,
            });
        }
    }

    /// Puts one unit of any kind on the map with what its numbers call for:
    /// a hull for a collision or bound size, an action for damage, orders for a speed,
    /// a march for a lane creep kind.
    pub fn spawn_unit(&mut self, def: &'static UnitDef, team: Team, pos: Vec2) -> Entity {
        let entity = self.spawn_body(def, team, pos);
        if def.collision > 0 || def.bound > 0 {
            self.give_hull(entity, def);
        }
        if def.damage > 0 {
            self.give_action(entity);
        }
        if def.move_speed > 0 || def.kind == dotaoss_proto::UnitKind::Tower {
            self.give_orders(entity);
        }
        if dotaoss_core::kind_def(def.kind).lane_creep {
            self.march.insert(
                entity,
                March {
                    next: 0,
                    off_lane_ticks: 0,
                },
            );
        }
        entity
    }

    /// Fills a unit's pools to whatever its derived stats allow. A unit with
    /// no stats yet is left alone.
    pub fn fill_pools(&mut self, entity: Entity) {
        let Some(stats) = self.stats.get(entity).copied() else {
            return;
        };
        if let Some(health) = self.health.get_mut(entity) {
            health.hp = stats.max_hp;
        }
        if let Some(mana) = self.mana.get_mut(entity) {
            mana.mana = stats.max_mana;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_neutral_is_raised_once_and_then_left_settled() {
        let mut world = World::new(&crate::game::systems::kit_calls::STUB_KITS);
        for kind in dotaoss_core::NEUTRALS.iter().map(|neutral| neutral.kind) {
            let creep = world.spawn_neutral(kind, Vec2::from_ints(4_000, 4_000), 0, 0);
            let levels = |world: &World| -> Vec<u8> {
                let spells = world.modifiers.get(creep).expect("modifiers").iter();
                let learned = world.abilities.get(creep).expect("abilities").slots.iter();
                learned
                    .map(|slot| slot.level)
                    .chain(spells.filter_map(|held| match held.kind {
                        ModifierKind::Spell { level, .. } => Some(level),
                        _ => None,
                    }))
                    .collect()
            };
            // Without a definition it has no stats, which only a world with kits can settle.
            world.def.remove(creep);
            let before = levels(&world);
            world.raise_neutral_abilities(creep, 4);
            let raised = levels(&world);
            assert!(raised.iter().zip(&before).all(|(now, was)| now >= was));

            world.abilities.clear_stat_changes();
            world.modifiers.clear_stat_changes();
            world.raise_neutral_abilities(creep, 4);
            world.raise_neutral_abilities(creep, 1);
            assert_eq!(levels(&world), raised, "{kind:?}");
            let slot = creep.index();
            assert!(!world.abilities.stat_changed(slot), "{kind:?}");
            assert!(!world.modifiers.stat_changed(slot), "{kind:?}");
        }
    }
}

//! The Lotus Pools: what they grow and when, the row of plucks a hero makes
//! standing in one, and a lotus eaten.

use dotaoss_core::disclosure::{advance_lotuses, lotus_next_growth};
use dotaoss_core::{PLUCK_TICKS, POOL_GROWTH, POOL_MAX_LOTUSES, grown_at, lotus_item};
use dotaoss_proto::{EventKind, Inflictor, LotusTier, Target, Team, UnitKind};

use crate::game::{Entity, Event, EventVisibility, ItemStack, Purpose, World, wire_id};

impl World {
    /// Grows each pool's lotus on the minute marks of the game clock, rounds
    /// what it holds up into the tier it grows from the time of the game,
    /// and runs the plucking in it. The three-minute clock is the game's, so
    /// a pool that is full waits for the next mark.
    pub(crate) fn tick_pools(&mut self) {
        if self.pool.is_empty() {
            return;
        }
        let clock = self.clock();
        let grows = POOL_GROWTH.firing_at(clock, self.schedule()).is_some();
        let mut stack: [Option<Entity>; 8] = [None; 8];
        let mut len = 0usize;
        let mut overflow = Vec::new();
        for entity in self.entities.iter() {
            if self.pool.get(entity).is_none() {
                continue;
            }
            if len < stack.len() {
                stack[len] = Some(entity);
                len += 1;
            } else {
                overflow.push(entity);
            }
        }
        for entity in stack[..len].iter().flatten().copied().chain(overflow) {
            let Some(mut pool) = self.pool.get(entity).copied() else {
                continue;
            };
            let tier = grown_at(clock, self.schedule());
            for known in pool.known_lotuses.iter_mut().flatten() {
                *known = advance_lotuses(*known, pool.tier, tier, u32::from(grows));
            }
            pool.lotuses = advance_lotuses(pool.lotuses, pool.tier, tier, 0);
            pool.tier = tier;
            if grows && pool.lotuses < POOL_MAX_LOTUSES {
                pool.lotuses += 1;
                let visible_to = self.pos(entity).map_or(EventVisibility::Nobody, |at| {
                    EventVisibility::of(
                        self.can_see_point(Team::Radiant, at),
                        self.can_see_point(Team::Dire, at),
                    )
                });
                self.events.push(Event::Fact {
                    kind: EventKind::LotusGrown {
                        pool: wire_id(entity),
                        tier: pool.tier,
                    },
                    visible_to,
                    gold_hidden_from: None,
                    source_told_to: visible_to,
                });
            }
            self.pool.insert(entity, pool);
            self.pluck_in(entity);
        }
    }

    /// Whether a hero could pluck a pool's lotus now: a real hero that
    /// stands in the world and has room for it in its inventory or backpack.
    fn may_pluck(&self, hero: Entity, tier: LotusTier) -> bool {
        self.is_non_illusion_hero(hero)
            && self.alive(hero)
            && !self.is_out_of_world(hero)
            && self
                .inventory
                .get(hero)
                .is_some_and(|bag| bag.receiving_slot(&self.lotus_stack(hero, tier)).is_some())
    }

    /// One lotus of a tier as a hero would be handed it.
    fn lotus_stack(&self, hero: Entity, tier: LotusTier) -> ItemStack {
        let owner = self
            .owner
            .get(hero)
            .copied()
            .unwrap_or(dotaoss_proto::SlotId::of::<0>());
        ItemStack::granted(lotus_item(tier), owner, self.tick, 1)
    }

    /// Runs a pool's plucking one tick: the heroes of one side alone in its
    /// radius, with room for a lotus, run its countdown; an enemy hero that
    /// could pluck as well runs it back; and a pool holding nothing is not
    /// plucked. A countdown that comes to its end hands one of those heroes
    /// the lotus, and the next of the row takes less time.
    fn pluck_in(&mut self, pool_at: Entity) {
        let Some(mut pool) = self.pool.get(pool_at).copied() else {
            return;
        };
        let Some(mut zone) = self.zone.get(pool_at).copied() else {
            return;
        };
        if pool.lotuses == 0 {
            zone.side = None;
            zone.progress = 0;
            pool.streak = 0;
            zone.ticks = PLUCK_TICKS[0];
            self.zone.insert(pool_at, zone);
            self.pool.insert(pool_at, pool);
            return;
        }
        let tier = pool.tier;
        let done = self.run_zone_of(pool_at, &|world, hero| world.may_pluck(hero, tier));
        let Some(mut zone) = self.zone.get(pool_at).copied() else {
            return;
        };
        match done {
            Some(side) => {
                self.hand_lotus(pool_at, &mut pool, side);
                pool.streak = (pool.streak + 1).min(PLUCK_TICKS.len() as u8 - 1);
            }
            // Nobody who could pluck stands there: the row is over, though the
            // countdown only rewinds.
            None if !self.pluckers_in(pool_at, tier) => pool.streak = 0,
            None => {}
        }
        zone.ticks = PLUCK_TICKS[usize::from(pool.streak)];
        self.zone.insert(pool_at, zone);
        self.pool.insert(pool_at, pool);
    }

    /// Whether a hero that could pluck a pool's lotus stands in its radius.
    fn pluckers_in(&self, pool_at: Entity, tier: LotusTier) -> bool {
        let (Some(at), Some(zone)) = (self.pos(pool_at), self.zone.get(pool_at)) else {
            return false;
        };
        self.entities.iter().any(|hero| {
            self.may_pluck(hero, tier)
                && self
                    .pos(hero)
                    .is_some_and(|pos| pos.within(at, zone.radius))
        })
    }

    /// Hands the lotus a pool let go of to one of `side`'s heroes in its
    /// radius that has room for it, drawn at random.
    fn hand_lotus(&mut self, pool_at: Entity, pool: &mut crate::game::LotusPool, side: Team) {
        let (Some(at), Some(zone)) = (self.pos(pool_at), self.zone.get(pool_at).copied()) else {
            return;
        };
        let tier = pool.tier;
        let candidates: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&hero| {
                self.team.get(hero) == Some(&side)
                    && self.kind.get(hero) == Some(&UnitKind::Hero)
                    && self.may_pluck(hero, tier)
                    && self
                        .pos(hero)
                        .is_some_and(|pos| pos.within(at, zone.radius))
            })
            .collect();
        if candidates.is_empty() {
            return;
        }
        let mut draw = self
            .rng
            .for_unit(Purpose::Lotus, wire_id(pool_at), pool.plucked as u8);
        let hero = candidates[draw.below(candidates.len() as u32) as usize];
        let stack = self.lotus_stack(hero, tier);
        if !self
            .inventory
            .get_mut(hero)
            .is_some_and(|bag| bag.receive(stack))
        {
            return;
        }
        let before = pool.lotuses;
        pool.lotuses -= 1;
        pool.plucked += 1;
        let visible_to = self.who_sees_spot(at, side);
        for team in [Team::Radiant, Team::Dire] {
            if !visible_to.tells(team)
                && let Some(idx) = dotaoss_core::side_index(team)
            {
                pool.known_lotuses[idx].get_or_insert(before);
            }
        }
        let seen_by = self.who_may_name(Some(hero));
        self.events.push(Event::Fact {
            kind: EventKind::LotusPlucked {
                pool: wire_id(pool_at),
                unit: Some(wire_id(hero)),
                tier,
            },
            visible_to,
            gold_hidden_from: None,
            source_told_to: seen_by,
        });
    }

    /// Eats a lotus, Cheese or the like: the user, or an allied hero in reach
    /// when the item may be aimed at one, is mended by `restore` health and
    /// mana at once. Any hero eats one: an illusion included [LIQ Healing
    /// Lotus].
    pub(crate) fn eat_item(
        &mut self,
        user: Entity,
        target: Target,
        restore: (i32, i32),
        with: Inflictor,
        reach: i32,
    ) -> bool {
        let on = match target {
            Target::None => user,
            Target::Unit(named) => match self.of_wire(named) {
                Some(on) => on,
                None => return false,
            },
            Target::Pos(..) | Target::Vector { .. } | Target::VectorUnit { .. } => return false,
        };
        if !self.is_hero(on) || !self.alive(on) || self.team.get(on) != self.team.get(user) {
            return false;
        }
        // Edge to edge, as the walk-in measured it.
        if user != on && !self.within_reach(user, on, dotaoss_core::rules::units(reach)) {
            return false;
        }
        self.restore_pools(user, on, restore, Some(with));
        if with == Inflictor::Item(dotaoss_proto::ItemId::ROYALE_WITH_CHEESE)
            && let Some(def) = dotaoss_core::item_def(dotaoss_proto::ItemId::ROYALE_WITH_CHEESE)
        {
            let duration = def.value_int("duration").max(1) as u32
                * 60
                * dotaoss_core::rules::TICKS_PER_SECOND;
            self.put_modifier(
                on,
                crate::game::Modifier::new(
                    dotaoss_core::ModifierKind::Barrier {
                        effect: dotaoss_proto::EffectId::ROYALE_WITH_CHEESE_SHIELD,
                        dispel: dotaoss_core::Dispel::No,
                        kind: dotaoss_core::BarrierKind::All,
                        remaining: def.value_int("shield").max(0),
                    },
                    Some(user),
                    Some(with),
                    Some(duration),
                ),
            );
            self.neutral_items_rt.arm_cheese_barrier(on, self.tick);
        }
        true
    }

    /// Clears stale lotus-count memory for any side that currently has sight of a pool.
    pub(crate) fn note_pool_sightings(&mut self) {
        if self.pool.is_empty() {
            return;
        }
        let mut stack: [Option<(Entity, dotaoss_proto::Vec2)>; 8] = [None; 8];
        let mut len = 0usize;
        let mut overflow = Vec::new();
        for entity in self.entities.iter() {
            if self.pool.get(entity).is_none() {
                continue;
            }
            let Some(at) = self.pos(entity) else {
                continue;
            };
            if len < stack.len() {
                stack[len] = Some((entity, at));
                len += 1;
            } else {
                overflow.push((entity, at));
            }
        }
        for (entity, at) in stack[..len].iter().flatten().copied().chain(overflow) {
            for team in [Team::Radiant, Team::Dire] {
                if self.can_see_point(team, at)
                    && let Some(idx) = dotaoss_core::side_index(team)
                    && let Some(pool) = self.pool.get_mut(entity)
                {
                    pool.known_lotuses[idx] = None;
                }
            }
        }
    }

    /// What every pool holds, for `viewer`.
    pub(crate) fn project_pools(
        &self,
        viewer: Option<Team>,
        pools: &mut Vec<dotaoss_proto::PoolView>,
    ) {
        let clock = self.clock();
        pools.clear();
        pools.extend(self.entities.iter().filter_map(|entity| {
            let pool = self.pool.get(entity)?;
            let lotuses = match viewer {
                Some(team)
                    if !self
                        .pos(entity)
                        .is_some_and(|at| self.can_see_point(team, at)) =>
                {
                    dotaoss_core::side_index(team)
                        .and_then(|idx| pool.known_lotuses[idx])
                        .unwrap_or(pool.lotuses)
                }
                _ => pool.lotuses,
            };
            Some(dotaoss_proto::PoolView {
                id: wire_id(entity),
                tier: pool.tier,
                lotuses,
                next_in: lotus_next_growth(lotuses, clock, self.schedule())
                    .map(dotaoss_proto::Ticks::new),
            })
        }));
        pools.sort_unstable_by_key(|pool: &dotaoss_proto::PoolView| pool.id);
    }
}

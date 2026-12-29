//! The jungle: filling camps, and what a neutral does once drawn off one.

use dotaoss_core::{
    CampDef, FLOODED_CREEPS, NeutralKind, Roster, SpawnBox, flooded_creeps, flooded_evolutions,
    jungle_upgrades, neutral_spawn_due, rosters_of, rules,
};
use dotaoss_proto::{Team, UnitKind, Vec2};

use crate::game::{Entity, Landed, NeutralAi, Purpose, Spots, UnitOrder, World};

impl World {
    /// Fills every unblocked camp on the minute mark: a dry camp with a
    /// roster other than the one it last put out, a flooded one with its
    /// amphibians as far as they have evolved. On the mark of an evolution a
    /// flooded camp that nothing holds trades the creeps it has for the
    /// evolved ones.
    ///
    /// A camp with a unit standing in its box puts nothing out.
    pub fn fill_camps(&mut self) {
        self.raise_neutrals();
        self.evolve_flooded_camps();
        if self.creeps_halted || !neutral_spawn_due(self.clock(), self.schedule()) {
            return;
        }
        self.fill_camps_now();
    }

    /// Evolves existing unstacked idle flooded camps on their 5-minute game-clock marks,
    /// independently of `creeps_halted` (just like `raise_neutrals`).
    fn evolve_flooded_camps(&mut self) {
        let upgrades = jungle_upgrades(self.clock(), self.schedule());
        let mut evolved = false;
        for (index, camp) in self.map.camps.iter().enumerate() {
            let index = u8::try_from(index).expect("a map holds fewer than 256 camps");
            if !camp.flooded || !self.evolves_now(camp) {
                continue;
            }
            let has_own = self.entities.iter().any(|beast| {
                self.alive(beast)
                    && self
                        .camp_home
                        .get(beast)
                        .is_some_and(|home| home.camp == Some(index))
            });
            if !has_own {
                continue;
            }
            self.clear_flooded(index, camp.spawn_box);
            if !self.anything_in(camp.spawn_box) {
                let creeps = self.flooded_spawn(index, camp);
                self.stand_camp(index, camp.pos, &creeps, upgrades, false, None);
                evolved = true;
            }
        }
        if evolved {
            self.settle();
        }
    }

    /// Fills every camp with nothing in its spawn box, now.
    pub fn fill_camps_now(&mut self) {
        let upgrades = jungle_upgrades(self.clock(), self.schedule());
        for (index, camp) in self.map.camps.iter().enumerate() {
            let index = u8::try_from(index).expect("a map holds fewer than 256 camps");
            if camp.flooded && self.evolves_now(camp) {
                self.clear_flooded(index, camp.spawn_box);
            }
            if self.anything_in(camp.spawn_box) {
                continue;
            }
            let (stacked, stacked_by) = self.camp_stack_info(index);
            if camp.flooded {
                let creeps = self.flooded_spawn(index, camp);
                self.stand_camp(index, camp.pos, &creeps, upgrades, stacked, stacked_by);
            } else if let Some(roster) = self.draw_roster(index, camp) {
                self.stand_camp(
                    index,
                    camp.pos,
                    roster.creeps,
                    upgrades,
                    stacked,
                    stacked_by,
                );
            }
        }
        self.settle();
    }

    /// A roster for a dry camp other than the one it last put out.
    fn draw_roster(&mut self, index: u8, camp: &CampDef) -> Option<&'static Roster> {
        let at = usize::from(index);
        let last = self.camp_last.get(at).copied().unwrap_or(u8::MAX);
        let mut fresh: Vec<_> = rosters_of(camp).collect();
        // A camp with only one choice can repeat it after a clear.
        if fresh.len() > 1 {
            fresh.retain(|(id, _)| *id != last);
        }
        if fresh.is_empty() {
            return None;
        }
        let pick = self
            .rng
            .global(Purpose::NeutralSpawn)
            .below(fresh.len() as u32);
        let (id, roster) = fresh[pick as usize];
        if self.camp_last.len() <= at {
            self.camp_last.resize(at + 1, u8::MAX);
        }
        self.camp_last[at] = id;
        Some(roster)
    }

    /// Detects whether `camp` already has living neutral creeps standing outside its spawn box
    /// (making this spawn a stack) and identifies the player seat that pulled/stacked them.
    fn camp_stack_info(&self, camp: u8) -> (bool, Option<dotaoss_proto::SlotId>) {
        let existing: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&beast| {
                self.alive(beast)
                    && self
                        .camp_home
                        .get(beast)
                        .is_some_and(|home| home.camp == Some(camp))
            })
            .collect();
        if existing.is_empty() {
            return (false, None);
        }
        for &beast in &existing {
            for candidate in [
                self.neutral_ai.get(beast).and_then(|ai| ai.roused_by),
                self.target_of(beast),
            ]
            .into_iter()
            .flatten()
            {
                if let Some(slot) = self.owner_seat_of(candidate) {
                    return (true, Some(slot));
                }
            }
        }
        for unit in self.entities.iter() {
            if let Some(UnitOrder::Attack { target, .. }) = self.orders.get(unit).map(|o| o.current)
                && existing.contains(&target)
                && let Some(slot) = self.owner_seat_of(unit)
            {
                return (true, Some(slot));
            }
        }
        (true, None)
    }

    /// Stands creeps in a row across a camp's spot.
    fn stand_camp(
        &mut self,
        camp: u8,
        pos: Vec2,
        creeps: &[NeutralKind],
        upgrades: u32,
        stacked: bool,
        stacked_by: Option<dotaoss_proto::SlotId>,
    ) {
        for (slot, kind) in creeps.iter().enumerate() {
            let across = (slot as i32 - (creeps.len() as i32 - 1) / 2) * rules::CAMP_SPAWN_SPACING;
            let beast = self.spawn_neutral(*kind, pos + Vec2::from_ints(across, 0), camp, upgrades);
            if stacked && let Some(home) = self.camp_home.get_mut(beast) {
                home.stacked = true;
                home.stacked_by = stacked_by;
                self.put_modifier(
                    beast,
                    crate::game::Modifier::new(
                        dotaoss_core::ModifierKind::Marker {
                            effect: dotaoss_proto::EffectId::STACKED_NEUTRAL,
                        },
                        None,
                        None,
                        None,
                    ),
                );
            }
        }
    }

    /// Whether this tick evolves a flooded camp.
    fn evolves_now(&self, camp: &CampDef) -> bool {
        let clock = self.clock();
        clock > 0
            && flooded_evolutions(camp, clock, self.schedule())
                != flooded_evolutions(camp, clock - 1, self.schedule())
    }

    /// Takes a flooded camp's creeps off the map for its evolution, unless
    /// the camp is stacked, one of them is awake or walking home, or anything
    /// but its own stands in its box: then the evolved creeps wait for its next fill.
    fn clear_flooded(&mut self, camp: u8, spawn_box: SpawnBox) {
        let own: Vec<Entity> = self
            .entities
            .iter()
            .filter(|beast| {
                self.camp_home
                    .get(*beast)
                    .is_some_and(|home| home.camp == Some(camp))
            })
            .collect();
        let stacked = own.len() > FLOODED_CREEPS
            || own
                .iter()
                .any(|&beast| self.camp_home.get(beast).is_some_and(|h| h.stacked));
        let held = own.iter().any(|beast| {
            self.neutral_ai
                .get(*beast)
                .is_some_and(|ai| ai.awake || ai.going_home || ai.fleeing.is_some())
        });
        let blocked = self.entities.iter().any(|other| {
            !own.contains(&other) && self.alive(other) && self.blocks_camp(other, spawn_box)
        });
        if stacked || held || blocked {
            return;
        }
        for beast in own {
            self.despawn(beast);
        }
    }

    /// What a flooded camp puts out now: its creeps as far as they have
    /// evolved, save that a creep evolved part way through a size is not
    /// put out again while the one already out still stands.
    fn flooded_spawn(&self, camp: u8, def: &CampDef) -> [NeutralKind; FLOODED_CREEPS] {
        let done = flooded_evolutions(def, self.clock(), self.schedule());
        let mut creeps = flooded_creeps(def, done);
        let whole = flooded_creeps(def, done - done % FLOODED_CREEPS as u32);
        let mut standing: Vec<NeutralKind> = self
            .entities
            .iter()
            .filter(|beast| {
                self.alive(*beast)
                    && self
                        .camp_home
                        .get(*beast)
                        .is_some_and(|home| home.camp == Some(camp))
            })
            .filter_map(|beast| self.neutral.get(beast).copied())
            .collect();
        for (creep, plain) in creeps.iter_mut().zip(whole) {
            if *creep == plain {
                continue;
            }
            if let Some(at) = standing.iter().position(|kind| kind == creep) {
                standing.swap_remove(at);
                *creep = plain;
            }
        }
        creeps
    }

    /// Raises every neutral standing to the upgrades the clock has reached:
    /// Dota's upgrades reach the living, not only those spawned after.
    fn raise_neutrals(&mut self) {
        let ability_level = dotaoss_core::neutral_ability_level(self.clock(), self.schedule());
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            if !self.alive(entity) {
                continue;
            }
            let Some(kind) = self.neutral.get(entity).copied() else {
                continue;
            };
            if kind == dotaoss_core::NeutralKind::SkeletonWarrior {
                continue;
            }
            if let Some(growth) = kind.neutral().growth {
                let now = growth.clock.count(self.clock(), self.schedule());
                let had = self.modifiers.get(entity).map_or(0, |m| {
                    m.count_of(dotaoss_core::ModifierKind::neutral_upgrade)
                });
                if now > had {
                    self.set_neutral_upgrades(entity, now);
                }
            }
            if ability_level > 1 {
                self.raise_neutral_abilities(entity, ability_level);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Whether anything blocks a camp's spawn box.
    fn anything_in(&self, spawn_box: SpawnBox) -> bool {
        self.entities
            .iter()
            .any(|entity| self.blocks_camp(entity, spawn_box))
    }

    /// A grounded unit or a ward whose definition blocks camps can keep the camp's spawn box occupied.
    fn blocks_camp(&self, entity: Entity, spawn_box: SpawnBox) -> bool {
        self.alive(entity)
            && self.loot.get(entity).is_none()
            && self.pos(entity).is_some_and(|pos| spawn_box.contains(pos))
            && self.def.get(entity).is_none_or(|def| def.0.blocks_camp)
            && self.kind.get(entity) != Some(&UnitKind::Courier)
            && self
                .stats
                .get(entity)
                .is_none_or(|stats| !stats.out_of_world && !stats.cyclone)
            && !self.is_psionic_trap(entity)
            && !self.is_tossed(entity)
            && !self.has_effect(entity, dotaoss_proto::EffectId::TORRENT_STUN)
            && self.push.get(entity).is_none_or(|push| {
                push.height(self.tick) < rules::units(rules::CAMP_SPAWN_BOX_Z_CEILING)
            })
    }

    /// Runs down every neutral's patience and sends home the ones led too far.
    ///
    /// A neutral gives up when it has stood past its guard distance for
    /// longer than its window, which only coming back within that distance
    /// starts again (Liquipedia, *Neutral Creeps*, Losing Aggro: a blow does
    /// not; a pulled camp fought by a lane wave turns for home after five
    /// seconds and the wave follows it in). Walking home it takes nothing on
    /// and nothing near wakes it until it is back. At night it sleeps: nothing coming near wakes
    /// it (Liquipedia, Time of Day: a neutral's aggro range is 0 by night).
    pub fn tick_jungle(&mut self) {
        if self.neutral_ai.is_empty() {
            return;
        }
        let night = self.time_of_day().night;
        let mut entities = self.snapshot_component(|w| &w.neutral_ai);
        if self.backwards {
            entities.reverse();
        }
        let mut wakers = std::mem::take(&mut self.jungle_spots);
        let mut laid = false;
        let mut camp_not_home: Option<[u16; 64]> = None;
        for entity in entities.iter().copied() {
            let (Some(mut ai), Some(home), Some(at)) = (
                self.neutral_ai.get(entity).copied(),
                self.camp_home.get(entity).copied(),
                self.pos(entity),
            ) else {
                continue;
            };
            let policy = self
                .neutral
                .get(entity)
                .map_or(&dotaoss_core::JUNGLE_HOME, |kind| kind.neutral().home);
            let needs_camp_check = ai.going_home || ai.leash_left != policy.window;
            let camp_slot = home.camp.map(usize::from).filter(|&c| c < 64);
            if needs_camp_check && camp_slot.is_some() && camp_not_home.is_none() {
                camp_not_home = Some(self.count_camps_not_home());
            }
            let was_not_home = if camp_not_home.is_some() && camp_slot.is_some() {
                self.beast_not_home(entity, &ai, home.home, policy)
            } else {
                false
            };
            let camp_home_ready = if !needs_camp_check {
                true
            } else if let (Some(counts), Some(slot)) = (&camp_not_home, camp_slot) {
                debug_assert!(counts[slot] >= u16::from(was_not_home));
                counts[slot].saturating_sub(u16::from(was_not_home)) == 0
            } else {
                self.camp_all_home(entity, home.camp)
            };
            let held = self.rooted(entity) || self.held_cannot_walk(entity);
            if ai.going_home
                && held
                && let Some(motion) = self.motion.get_mut(entity)
            {
                motion.still = 0;
            }
            let settled_near_home = !held
                && self
                    .motion
                    .get(entity)
                    .is_some_and(|motion| motion.still >= rules::TICKS_PER_SECOND);
            if let Some(order) = self.neutral_retreat_order(
                &mut ai,
                policy,
                at,
                home.home,
                camp_home_ready,
                settled_near_home,
            ) {
                self.set_order(entity, order);
                if let (Some(counts), Some(slot)) = (&mut camp_not_home, camp_slot) {
                    let now_not_home = self.beast_not_home(entity, &ai, home.home, policy);
                    debug_assert!(counts[slot] >= u16::from(was_not_home));
                    counts[slot] = counts[slot]
                        .saturating_sub(u16::from(was_not_home))
                        .saturating_add(u16::from(now_not_home));
                }
                self.neutral_ai.insert(entity, ai);
                continue;
            }
            // Asleep it wakes by day for what comes right up to it; from
            // further off, and at night from anywhere, nothing but a blow
            // wakes it.
            if !ai.awake && !ai.going_home && ai.reaggro_block == 0 && !(night && policy.sleeps) {
                if !laid {
                    self.lay_wakers(&mut wakers);
                    laid = true;
                }
                ai.awake = self.anything_hostile_near(entity, policy.aggro_range, &wakers);
            }
            if !ai.going_home
                && let Some(target) = self.target_of(entity)
                && self.alive(target)
            {
                let Some(their_at) = self.pos(target) else {
                    continue;
                };
                self.set_order(entity, UnitOrder::AttackMove { pos: their_at });
            }
            if let (Some(counts), Some(slot)) = (&mut camp_not_home, camp_slot) {
                let now_not_home = self.beast_not_home(entity, &ai, home.home, policy);
                debug_assert!(counts[slot] >= u16::from(was_not_home));
                counts[slot] = counts[slot]
                    .saturating_sub(u16::from(was_not_home))
                    .saturating_add(u16::from(now_not_home));
            }
            self.neutral_ai.insert(entity, ai);
        }
        if let Some(counts) = camp_not_home {
            debug_assert_eq!(counts, self.count_camps_not_home());
        }
        wakers.clear();
        self.jungle_spots = wakers;
        self.recycle_entity_snapshot(entities);
    }

    fn beast_not_home(
        &self,
        beast: Entity,
        ai: &NeutralAi,
        home: Vec2,
        policy: &dotaoss_core::HomeDef,
    ) -> bool {
        if !self.alive(beast) {
            return false;
        }
        let in_guard = self
            .pos(beast)
            .is_some_and(|pos| pos.within(home, rules::units(policy.guard)));
        ai.going_home || ai.fleeing.is_some() || !in_guard
    }

    fn count_camps_not_home(&self) -> [u16; 64] {
        let mut counts = [0u16; 64];
        for (beast, home) in self.camp_home.iter() {
            let Some(slot) = home.camp.map(usize::from).filter(|&c| c < 64) else {
                continue;
            };
            if !self.alive(beast) {
                continue;
            }
            let Some(ai) = self.neutral_ai.get(beast) else {
                continue;
            };
            let policy = self
                .neutral
                .get(beast)
                .map_or(&dotaoss_core::JUNGLE_HOME, |kind| kind.neutral().home);
            if self.beast_not_home(beast, ai, home.home, policy) {
                counts[slot] = counts[slot].saturating_add(1);
            }
        }
        counts
    }

    /// Whether every other living creep of `camp` is back within its guard distance and not
    /// retreating or fleeing. Full leash resets only when the entire camp is home.
    fn camp_all_home(&self, self_entity: Entity, camp: Option<u8>) -> bool {
        let Some(camp) = camp else {
            return true;
        };
        for (beast, home) in self.camp_home.iter() {
            if beast == self_entity || home.camp != Some(camp) || !self.alive(beast) {
                continue;
            }
            let Some(ai) = self.neutral_ai.get(beast) else {
                continue;
            };
            let policy = self
                .neutral
                .get(beast)
                .map_or(&dotaoss_core::JUNGLE_HOME, |kind| kind.neutral().home);
            let in_guard = self
                .pos(beast)
                .is_some_and(|pos| pos.within(home.home, rules::units(policy.guard)));
            if ai.going_home || ai.fleeing.is_some() || !in_guard {
                return false;
            }
        }
        true
    }

    fn neutral_retreat_order(
        &self,
        ai: &mut NeutralAi,
        policy: &dotaoss_core::HomeDef,
        at: Vec2,
        home: Vec2,
        camp_home_ready: bool,
        settled_near_home: bool,
    ) -> Option<UnitOrder> {
        let back = rules::units(policy.back);
        let guard = rules::units(policy.guard);
        ai.reaggro_block = ai.reaggro_block.saturating_sub(1);
        if ai.going_home {
            ai.awake = false;
            if at.within(home, dotaoss_proto::Fixed::ONE)
                || (at.within(home, guard) && settled_near_home)
            {
                ai.going_home = false;
                if camp_home_ready {
                    ai.leash_left = policy.window;
                } else {
                    ai.leash_left = ai.leash_left.max(policy.short_window);
                }
                return Some(UnitOrder::Idle);
            }
            return Some(UnitOrder::Move { pos: home });
        }
        if at.within(home, guard) {
            if camp_home_ready {
                ai.leash_left = policy.window;
            }
        } else {
            ai.leash_left = ai.leash_left.saturating_sub(1);
            if ai.leash_left == 0 {
                ai.going_home = true;
                ai.reaggro_block = policy.reaggro_block;
            }
        }
        let (destination, until) = ai.fleeing?;
        if !ai.going_home && self.tick < until && !at.within(destination, back) {
            return Some(UnitOrder::Move { pos: destination });
        }
        ai.fleeing = None;
        ai.going_home = true;
        ai.reaggro_block = policy.reaggro_block;
        Some(UnitOrder::Move { pos: home })
    }

    /// Lays out every live, placed entity of a side other than the neutrals':
    /// the only ones a neutral would fight. Nothing tick_jungle does moves,
    /// kills or turns them, so one layout serves the whole pass.
    fn lay_wakers(&self, wakers: &mut Spots<Entity>) {
        wakers.clear();
        for entity in self.entities.iter() {
            let side = self.team.get(entity).copied();
            if side.is_none() || side == Some(Team::Neutral) || !self.alive(entity) {
                continue;
            }
            if let Some(transform) = self.transform.get(entity) {
                wakers.push(transform.pos, entity);
            }
        }
        wakers.sort();
    }

    /// Whether anything this entity would fight stands within a reach of it.
    ///
    /// A neutral fights nothing of its own side and nothing dead, so it asks
    /// only `wakers` within the square about it; anything else asks every
    /// entity. The answer is the same either way: a pure test over a set.
    fn anything_hostile_near(&self, entity: Entity, range: i32, wakers: &Spots<Entity>) -> bool {
        let Some(at) = self.pos(entity) else {
            return false;
        };
        let reach = rules::units(range);
        let hostile = |other: Entity| {
            self.pos(other).is_some_and(|pos| pos.within(at, reach)) && self.hostile(entity, other)
        };
        if self.team.get(entity) == Some(&Team::Neutral) {
            wakers.around(at, i64::from(reach.raw).abs()).any(hostile)
        } else {
            let mut found = false;
            self.for_each_area_candidate(at, reach, |other| {
                if !found && self.entities.contains(other) && hostile(other) {
                    found = true;
                }
            });
            found
        }
    }

    /// Wakes a struck neutral, and every other camp neutral within
    /// [`rules::NEUTRAL_AGGRO_SPREAD`] of it, onto whoever struck it: a
    /// camp standing together answers as one, while a neutral led off from
    /// it, or the rest of a stack left at home, answers only for what it
    /// stands near. What is still blocked from waking is not called back.
    /// One walking home once its block ran out turns back for
    /// [`policy.short_window`] (Liquipedia, *Neutral Creeps*, Losing
    /// Aggro). Approximation: Dota gives the full window again once every
    /// creep of the camp is home; here each creep's own return does. A blow
    /// wakes them from as far as [`rules::NEUTRAL_DAMAGE_AGGRO_RANGE`], seen
    /// or not.
    pub fn rouse_camps(&mut self, felt: &[Landed]) {
        for blow in felt {
            let (Some(by), Some(_)) = (blow.source, self.camp_home.get(blow.target)) else {
                continue;
            };
            if self.neutral_ai.get(blow.target).is_none()
                || !self.alive(by)
                || self.migrating(blow.target)
            {
                continue;
            }
            let (Some(here), Some(there)) = (self.pos(blow.target), self.pos(by)) else {
                continue;
            };
            let policy = self
                .neutral
                .get(blow.target)
                .map_or(&dotaoss_core::JUNGLE_HOME, |kind| kind.neutral().home);
            let hidden_attacker = self
                .stats
                .get(by)
                .is_some_and(|s| s.hides && !s.out_of_world)
                || self.modifiers.get(by).is_some_and(|mods| {
                    mods.active()
                        .any(|m| matches!(m.kind, dotaoss_core::ModifierKind::SmokeOfDeceit { .. }))
                });
            if hidden_attacker {
                if blow.amount > 0 && !blow.removal && self.foes(by, blow.target) {
                    self.flee_camp_from_unseen(blow.target, here, there, policy);
                }
                continue;
            }
            if !here.within(there, rules::units(policy.damage_aggro_range)) {
                continue;
            }
            let spread = rules::units(policy.aggro_spread);
            for beast in self.entities.iter() {
                let near = beast == blow.target
                    || self.pos(beast).is_some_and(|at| at.within(here, spread));
                let Some(home) = self.camp_home.get(beast) else {
                    continue;
                };
                if !near || (beast != blow.target && home.camp.is_none()) {
                    continue;
                }
                let Some(mut ai) = self.neutral_ai.get(beast).copied() else {
                    continue;
                };
                if ai.reaggro_block > 0 || !self.alive(beast) {
                    continue;
                }
                ai.fleeing = None;
                if ai.going_home || ai.leash_left == 0 {
                    ai.going_home = false;
                    ai.leash_left = self
                        .neutral
                        .get(beast)
                        .map_or(&dotaoss_core::JUNGLE_HOME, |kind| kind.neutral().home)
                        .short_window;
                }
                ai.roused_by = Some(by);
                ai.awake = true;
                self.neutral_ai.insert(beast, ai);
            }
        }
    }

    fn flee_camp_from_unseen(
        &mut self,
        struck: Entity,
        here: Vec2,
        attacker: Vec2,
        policy: &dotaoss_core::HomeDef,
    ) {
        let spread = rules::units(policy.aggro_spread);
        let fleeing: Vec<(Entity, Vec2)> = self
            .entities
            .iter()
            .filter_map(|beast| {
                let at = self.pos(beast)?;
                let home = self.camp_home.get(beast)?;
                let near = beast == struck || (home.camp.is_some() && at.within(here, spread));
                near.then_some((beast, at))
            })
            .collect();
        for (creep, at) in fleeing {
            let creep_policy = self
                .neutral
                .get(creep)
                .map_or(policy, |kind| kind.neutral().home);
            self.flee_smoked_attacker(creep, at, attacker, creep_policy);
        }
    }

    fn flee_smoked_attacker(
        &mut self,
        creep: Entity,
        at: Vec2,
        attacker: Vec2,
        policy: &dotaoss_core::HomeDef,
    ) {
        let Some(mut ai) = self.neutral_ai.get(creep).copied() else {
            return;
        };
        if ai.going_home || ai.fleeing.is_some() || !self.alive(creep) {
            return;
        }
        let away = super::cast_helpers::unit_dir_or_facing(attacker, at, self.facing_of(creep));
        let destination =
            dotaoss_core::clamp_to_map(at + away * rules::units(policy.damage_aggro_range));
        ai.fleeing = Some((destination, self.tick.saturating_add(policy.short_window)));
        ai.roused_by = None;
        ai.awake = false;
        self.neutral_ai.insert(creep, ai);
        self.target.remove(creep);
        self.set_order(creep, UnitOrder::Move { pos: destination });
    }
}

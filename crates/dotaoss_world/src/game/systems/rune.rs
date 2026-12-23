//! Runes: the schedule that puts them out, the hero that takes one, what each
//! does, and the Bottle that keeps one.

use dotaoss_core::{
    BOTTLE_LESSER_RUNE_CHARGES, BOTTLE_REFILL_PERIOD_TICKS, BOTTLE_RUNE_TICKS, Drink, ModifierKind,
    POWER_ROTATION, RUNE_PLACEMENT_ATTEMPTS, RUNE_SPACING, RuneSpot, RuneSpotKind,
    SHIELD_BARRIER_PCT, WATER_RUNE_HP, WATER_RUNE_MANA, bounty_rune_gold, rules, rune_spot,
    rune_ticks, runes_due, side_index,
};
use dotaoss_proto::{
    Angle, EntityId, EventKind, Fixed, Inflictor, ItemId, RuneKind, RuneSet, Target, Team,
    UnitKind, Vec2,
};

use super::illusion::{IllusionLifetime, IllusionSpec};
use crate::game::carriers::Carrier;
use crate::game::{
    Entity, Event, EventVisibility, HeldRune, Modifier, Purpose, Rune, Transform, Visibility,
    World, wire_id,
};

impl World {
    /// Sets which kinds of rune the match spawns.
    pub(crate) fn stand_up_runes(&mut self, runes: RuneSet) {
        self.runes = runes;
    }

    /// Puts out the runes the game clock owes this tick, after taking away
    /// the river's untaken ones when the river turns over.
    pub(crate) fn tick_runes(&mut self) {
        let due = runes_due(self.clock(), self.schedule(), self.rules.opening_runes);
        if !due.any() || self.runes.is_empty() {
            return;
        }
        if due.river_turns() {
            self.clear_river_runes();
        }
        let spots = self.map.rune_spots;
        if due.opening_bounty {
            for at in 0..spots.len() {
                self.put_rune(RuneKind::Bounty, at);
            }
        }
        if due.jungle_bounty {
            for at in jungle_spots(spots) {
                self.put_rune(RuneKind::Bounty, at);
            }
        }
        if due.water {
            for at in river_spots(spots) {
                self.put_rune(RuneKind::Water, at);
            }
        }
        if due.power {
            self.put_power_rune();
        }
    }

    /// The rune spot of the map nearest a point: what a cheat's rune appears
    /// at. Of two as near, the earlier.
    pub(crate) fn nearest_rune_spot(&self, near: Vec2) -> Option<usize> {
        self.map
            .rune_spots
            .iter()
            .enumerate()
            .min_by_key(|(_, spot)| spot.at.distance_squared(near))
            .map(|(at, _)| at)
    }

    /// River spawners replace every rune they produced, including their
    /// opening bounties. Jungle spawners retain untaken runes.
    fn clear_river_runes(&mut self) {
        let gone: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&entity| {
                self.rune.get(entity).is_some_and(|rune| {
                    self.map
                        .rune_spots
                        .get(usize::from(rune.spot))
                        .is_some_and(|spot| spot.kind == RuneSpotKind::River)
                })
            })
            .collect();
        for entity in gone {
            self.rune.remove(entity);
            self.despawn(entity);
        }
    }

    fn replace_rune_illusions(&mut self, hero: Entity) {
        let Some(from) = self.transform.get(hero).copied() else {
            return;
        };
        if self.team.get(hero).is_none()
            || self.owner.get(hero).is_none()
            || self.hero.get(hero).is_none()
        {
            return;
        }
        let full_pools = self.stats.get(hero).is_some_and(|stats| {
            self.health
                .get(hero)
                .is_some_and(|health| health.hp == stats.max_hp)
                && self
                    .mana
                    .get(hero)
                    .is_some_and(|mana| mana.mana == stats.max_mana)
        });
        let (old, others): (Vec<_>, Vec<_>) = self
            .owned_illusions(hero)
            .partition(|&unit| self.is_rune_illusion(unit));
        if full_pools && others.is_empty() {
            self.make_rune_illusions(hero);
            return;
        }
        for other in old {
            self.despawn(other);
        }
        self.dispel(
            hero,
            crate::game::Dispel::Debuffs,
            crate::game::DispelPower::Basic,
        );
        self.set_order(hero, crate::game::UnitOrder::Stand);
        let ranged = self
            .stats
            .get(hero)
            .is_some_and(|stats| stats.projectile_speed.is_some());
        let taken_bp = if ranged {
            dotaoss_core::ILLUSION_RANGED_TAKEN_BP
        } else {
            dotaoss_core::ILLUSION_MELEE_TAKEN_BP
        };
        for nth in 0..dotaoss_core::ILLUSION_RUNE_COUNT {
            let pos = self.illusion_ring_pos(hero, from, nth, dotaoss_core::ILLUSION_RUNE_COUNT);
            self.spawn_illusion(IllusionSpec {
                owner: hero,
                template_unit: hero,
                pos,
                facing: from.facing,
                dealt_bp: dotaoss_core::ILLUSION_DEALT_BP,
                taken_bp,
                item_potency: dotaoss_core::ItemPotency::ILLUSION_RUNE,
                inflictor: None,
                lifetime: IllusionLifetime::OnIllusion(dotaoss_core::ILLUSION_RUNE_TICKS),
                bounty_override: None,
                copy_hp_mana: true,
            });
        }
        self.disjoint(hero);
        self.call_off_aims_at(hero);
        self.settle();
    }

    fn is_rune_illusion(&self, entity: Entity) -> bool {
        self.modifiers.get(entity).is_some_and(|mods| {
            mods.active()
                .any(|held| held.kind == ModifierKind::Illusion && held.inflictor.is_none())
        })
    }

    /// Puts a power rune of the next kind of the cycle at a river spot drawn
    /// at random, both from a stream of this spawn's own.
    fn put_power_rune(&mut self) {
        let Some((kind, at, cycle)) = self.next_power_rune() else {
            return;
        };
        self.rune_draws += 1;
        self.rune_cycle = cycle;
        self.put_rune(kind, at);
    }

    pub(crate) fn predicted_power_rune(&self) -> Option<Vec2> {
        let (_, spot, _) = self.next_power_rune()?;
        Some(self.map.rune_spots[spot].at)
    }

    fn next_power_rune(&self) -> Option<(RuneKind, usize, dotaoss_core::PowerCycle)> {
        let mut river = river_spots(self.map.rune_spots);
        let count = river_spots(self.map.rune_spots).count();
        if count == 0 || self.runes.and(POWER_ROTATION).is_empty() {
            return None;
        }
        let key = EntityId::new(self.rune_draws, 0);
        let mut stream = self.rng.for_unit(Purpose::Rune, key, 0);
        let mut cycle = self.rune_cycle;
        let kind = cycle.draw(self.runes, |n| stream.below(n))?;
        let at = river.nth(stream.below(count as u32) as usize)?;
        Some((kind, at, cycle))
    }

    /// Stands a rune on a spot, if its kind is in the match's rules and the
    /// spot has room, and tells both sides.
    pub(crate) fn put_rune(&mut self, kind: RuneKind, spot: usize) {
        if !self.runes.has(kind) {
            return;
        }
        let origin = self.map.rune_spots[spot].at;
        let lying = self
            .entities
            .iter()
            .filter(|&entity| {
                self.rune
                    .get(entity)
                    .is_some_and(|rune| usize::from(rune.spot) == spot && !rune.away)
            })
            .count();
        if lying >= dotaoss_proto::MAX_RUNES_AT_SPOT {
            return;
        }
        let at = self.rune_position(origin, spot);
        let gold = if kind == RuneKind::Bounty {
            bounty_rune_gold(self.clock(), self.schedule())
        } else {
            0
        };
        let entity = self.spawn();
        self.transform.insert(
            entity,
            Transform {
                pos: at,
                facing: dotaoss_proto::Angle::default(),
            },
        );
        // A row in the sight table is what makes it something sides can see.
        self.visibility.insert(entity, Visibility::NONE);
        self.rune.insert(
            entity,
            Rune {
                kind,
                spot: spot as u8,
                gold,
                away: false,
            },
        );
        self.events.push(Event::Fact {
            kind: EventKind::RuneSpawned { kind, at },
            // Finalized with the snapshot's sight after movement and actions.
            visible_to: EventVisibility::Nobody,
            gold_hidden_from: None,
            source_told_to: EventVisibility::Everyone,
        });
    }

    /// Where a new rune appears for a spawner at `origin`: on the origin itself unless a rune
    /// lies nearer than [`RUNE_SPACING`] to it, as the installed server does [SRV, see
    /// [`dotaoss_core::rune_spot`]]; else on the first spot of the rings around it, turned by a
    /// phase drawn at random for this placement, that has no rune nearer than that. Runes
    /// stay where they appeared (Valve 7.29: a Bounty Rune no longer disappears when a new one
    /// spawns, it spawns alongside the previous one). The one addition to the reference: a spot
    /// on ground nothing can stand on is skipped, so that no rune lies out of a hero's reach.
    /// After all the attempts the last spot is taken, as the server takes it.
    fn rune_position(&self, origin: Vec2, spot: usize) -> Vec2 {
        let occupied: Vec<Vec2> = self
            .entities
            .iter()
            .filter(|&entity| self.rune.get(entity).is_some())
            .filter_map(|entity| self.pos(entity))
            .collect();
        let spacing = rules::units(RUNE_SPACING).squared_raw();
        let free = |at: Vec2| {
            occupied
                .iter()
                .all(|other| at.distance_squared(*other) >= spacing)
        };
        if free(origin) {
            return origin;
        }
        // The stream is the spawner's at this clock (`for_unit` keys the unit's index and the
        // source, not its generation): two spawners placing on one tick do not share a phase. A
        // spawner that places several runes on one tick takes the draws in turn, the nth rune
        // standing on the map after the nth, so that no two placements share one.
        let key = EntityId::new(self.clock(), 0);
        let source = u8::try_from(spot).expect("a map has fewer than 256 rune spawners");
        let mut stream = self.rng.for_unit(Purpose::RunePlace, key, source);
        for _ in 0..occupied.len() {
            stream.below(1 << 16);
        }
        let phase = Angle {
            brads: stream.below(1 << 16) as u16,
        };
        let mut last = origin;
        for attempt in 1..RUNE_PLACEMENT_ATTEMPTS {
            last = rune_spot(origin, phase, attempt);
            if free(last) && self.clearance.stands_clear(last) {
                return last;
            }
        }
        last
    }

    /// A spawn discloses exactly the rune that the completed tick's snapshot shows.
    pub(crate) fn note_rune_spawns(&self, events: &mut [Event]) {
        for event in events {
            let EventKind::RuneSpawned { kind, at } = event.kind() else {
                continue;
            };
            let rune = self.entities.iter().find(|&entity| {
                self.rune.get(entity).is_some_and(|rune| rune.kind == kind)
                    && self.pos(entity) == Some(at)
            });
            let shown = |team| rune.is_some_and(|entity| self.shows(team, entity));
            let told = EventVisibility::of(shown(Team::Radiant), shown(Team::Dire));
            event.tell_to(told);
        }
    }

    /// Whether a hook is dragging a rune: what a hook drags is nobody's
    /// until it lies again.
    pub(crate) fn rune_is_dragged(&self, rune: Entity) -> bool {
        self.largo.rune_pulls.iter().any(|pull| pull.rune == rune)
            || self
                .lone_druid
                .fetches
                .iter()
                .any(|fetch| fetch.is_rune && fetch.target == rune)
            || self
                .entities
                .iter()
                .filter_map(|hook| self.hook.get(hook).and_then(|hook| hook.caught))
                .any(|caught| caught == rune)
    }

    /// A hero ordered to take a rune within reach puts it into its Bottle or into effect.
    pub(crate) fn take_rune(&mut self, hero: Entity, rune: Rune) {
        let Rune { kind, gold, .. } = rune;
        if let Some(slot) = self.empty_bottle_of(hero)
            && let Some(stack) = self
                .inventory
                .get_mut(hero)
                .and_then(|bag| bag.slot_mut(slot))
                .and_then(Option::as_mut)
        {
            stack.touched = true;
            stack.for_sale = false;
            stack.rune = Some(HeldRune {
                kind,
                ticks_left: BOTTLE_RUNE_TICKS,
                gold,
                was_full: stack.charges >= full_charges(stack.id),
            });
            let told = self
                .team
                .get(hero)
                .copied()
                .map_or(EventVisibility::Nobody, EventVisibility::OneTeam);
            self.events.push(Event::Fact {
                kind: EventKind::RuneBottled {
                    unit: wire_id(hero),
                    kind,
                },
                visible_to: told,
                gold_hidden_from: None,
                source_told_to: told,
            });
            return;
        }
        self.activate_rune(hero, kind, gold, false);
    }

    /// The first slot of the inventory proper holding a Bottle with no rune
    /// in it. A Bottle in the backpack stores nothing.
    fn empty_bottle_of(&self, hero: Entity) -> Option<usize> {
        let bag = self.inventory.get(hero)?;
        (0..dotaoss_core::rules::INVENTORY_SLOTS).find(|&slot| {
            bag.slot(slot).copied().flatten().is_some_and(|stack| {
                stack.mute == 0 && stack.rune.is_none() && stores_runes(stack.id)
            })
        })
    }

    /// A rune takes effect on a hero, and both sides that see it are told.
    pub(crate) fn activate_rune(&mut self, hero: Entity, kind: RuneKind, gold: i32, bottled: bool) {
        self.on_rune_arc_warden(hero, kind);
        let told = self.who_may_know(hero, self.team.get(hero).copied());
        self.events.push(Event::Fact {
            kind: EventKind::RuneActivated {
                unit: wire_id(hero),
                kind,
                bottled,
                gold: (kind == RuneKind::Bounty).then_some(gold),
            },
            visible_to: told,
            gold_hidden_from: None,
            source_told_to: told,
        });
        match kind {
            RuneKind::Water => {
                self.restore_pools(hero, hero, (WATER_RUNE_HP, WATER_RUNE_MANA), None);
            }
            RuneKind::Bounty => self.pay_bounty_rune(hero, gold),
            RuneKind::Haste => self.wear_rune(hero, ModifierKind::RuneHaste, kind),
            RuneKind::AmplifyDamage => self.wear_rune(hero, ModifierKind::RuneAmplifyDamage, kind),
            RuneKind::Arcane => self.wear_rune(hero, ModifierKind::RuneArcane, kind),
            RuneKind::Regeneration => {
                self.wear_rune(hero, ModifierKind::RuneRegeneration { damped: 0 }, kind);
            }
            RuneKind::Invisibility => self.wear_rune(hero, ModifierKind::RuneInvisibility, kind),
            RuneKind::Shield => self.wear_shield(hero),
            RuneKind::Illusion => self.replace_rune_illusions(hero),
        }
    }

    /// Puts a power rune's modifier on a hero for its time, refreshing the
    /// one it wore of the kind.
    fn wear_rune(&mut self, hero: Entity, modifier: ModifierKind, kind: RuneKind) {
        self.put_modifier(
            hero,
            Modifier::new(modifier, Some(hero), None, Some(rune_ticks(kind))),
        );
    }

    /// A Shield Rune: a barrier of half the hero's maximum health. A hero
    /// that wears one already has its time renewed and its barrier left
    /// as it is [LIQ Runes: "Reapplying the buff refreshes the duration, but
    /// does not refresh the damage barrier values"].
    fn wear_shield(&mut self, hero: Entity) {
        let ticks = rune_ticks(RuneKind::Shield);
        let held = self.modifiers.get(hero).and_then(|on_it| {
            on_it.active().find_map(|held| match held.kind {
                ModifierKind::RuneShield { left } => Some(left),
                _ => None,
            })
        });
        let left = held.unwrap_or_else(|| {
            let max = self
                .stats
                .get(hero)
                .map_or(Fixed::ZERO, |stats| stats.max_hp);
            (i64::from(max.to_int()) * i64::from(SHIELD_BARRIER_PCT) / 100) as i32
        });
        self.put_modifier(
            hero,
            Modifier::new(
                ModifierKind::RuneShield { left },
                Some(hero),
                None,
                Some(ticks),
            ),
        );
    }

    /// A Bounty Rune pays every seat of the hero's side, living or fallen,
    /// through its hero's gold income.
    fn pay_bounty_rune(&mut self, hero: Entity, gold: i32) {
        let Some(side) = self.team.get(hero).copied() else {
            return;
        };
        for index in 0..self.seats.len() {
            if self.seats[index].team == side {
                self.award_gold(index, gold, crate::game::GoldPool::Reliable);
            }
        }
        self.pay_goblins_greed_bounty_rune(side, gold);
    }

    /// Uses a Bottle: it lets out the rune it holds on its user, or it is
    /// drunk by its user or by an allied hero in reach.
    pub(crate) fn use_bottle(
        &mut self,
        user: Entity,
        slot: usize,
        target: Target,
        drink: Drink,
    ) -> bool {
        let Some(stack) = self.held_in_bag(user, slot) else {
            return false;
        };
        if let Some(rune) = stack.rune {
            // A stored rune cannot be shared [LOC
            // DOTA_Tooltip_ability_item_bottle_Note0].
            if !matches!(target, Target::None) && target != Target::Unit(wire_id(user)) {
                return false;
            }
            self.let_out_rune(user, slot, rune);
            return true;
        }
        self.drink_from_bottle(user, target, drink)
    }

    /// The rune in a Bottle takes effect, and the Bottle is refilled: whole
    /// for a power rune, and for a Bounty or Water Rune whole if the Bottle
    /// was full when the rune was stored, two charges more otherwise [LOC
    /// DOTA_Tooltip_ability_item_bottle_Description and _Note1].
    fn let_out_rune(&mut self, user: Entity, slot: usize, rune: HeldRune) {
        let holder = self.item_charge_holder(user, slot);
        if let Some(stack) = self
            .inventory
            .get_mut(holder)
            .and_then(|bag| bag.slot_mut(slot))
            .and_then(Option::as_mut)
        {
            let full = full_charges(stack.id);
            stack.rune = None;
            stack.touched = true;
            stack.charges = match rune.kind {
                RuneKind::Water | RuneKind::Bounty if !rune.was_full => stack
                    .charges
                    .saturating_add(BOTTLE_LESSER_RUNE_CHARGES)
                    .min(full),
                _ => full,
            };
        }
        self.sync_mirrored_inventories();
        self.activate_rune(user, rune.kind, rune.gold, true);
    }

    /// A drink: the mending of the Bottle's regeneration on its user, or on
    /// an allied hero within reach.
    fn drink_from_bottle(&mut self, user: Entity, target: Target, drink: Drink) -> bool {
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
        // Edge to edge and lengthened by what the user carries, as the walk-in measured it.
        let reach = dotaoss_core::rules::units(self.reach_of(user, drink.range));
        if user != on && !self.within_reach(user, on, reach) {
            return false;
        }
        // Raw fixed-point per tick, rounded up as every mend is: whole hundredths lost 0.65
        // health and 0.06 mana of a 110/60 drink over its 81 ticks.
        let per_tick = |total: i32| dotaoss_core::mend_per_tick(total, drink.ticks).raw;
        let with = Inflictor::Item(ItemId::BOTTLE);
        self.put_modifier(
            on,
            Modifier::new(
                ModifierKind::BottleRegeneration {
                    hp_per_tick: per_tick(drink.health),
                    mana_per_tick: per_tick(drink.mana),
                },
                Some(user),
                Some(with),
                Some(drink.ticks),
            ),
        );
        let missing = |max: Fixed, held: Fixed| (max - held).to_int().max(0);
        let hp = self
            .stats
            .get(on)
            .zip(self.health.get(on))
            .map_or(0, |(stats, pool)| missing(stats.max_hp, pool.hp));
        let mana = self
            .stats
            .get(on)
            .zip(self.mana.get(on))
            .map_or(0, |(stats, pool)| missing(stats.max_mana, pool.mana));
        self.tell_refilled(
            on,
            drink.health.min(hp),
            drink.mana.min(mana),
            Some((user, with)),
        );
        true
    }

    /// Tells who may know that a hero was mended by `hp` health and `mana`
    /// mana, by `by` when somebody's hand did it.
    pub(crate) fn tell_refilled(
        &mut self,
        on: Entity,
        hp: i32,
        mana: i32,
        by: Option<(Entity, Inflictor)>,
    ) {
        if hp <= 0 && mana <= 0 {
            return;
        }
        self.events.push(Event::Fact {
            kind: EventKind::Healed {
                source: by.map(|(source, _)| wire_id(source)),
                target: wire_id(on),
                amount: hp,
                mana,
                inflictor: by.map(|(_, with)| with),
            },
            visible_to: self.who_may_know(on, None),
            gold_hidden_from: None,
            source_told_to: self.who_may_name(by.map(|(source, _)| source)),
        });
    }

    /// Advances physical hero and bear Bottles. A held rune expires on its
    /// own clock; empty Bottles refill on the fountain aura's whole-second beat.
    pub(crate) fn tick_bottles(&mut self) {
        let beat = self.clock().is_multiple_of(BOTTLE_REFILL_PERIOD_TICKS);
        let holders = self.take_entity_snapshot();
        for holder in holders.iter().copied() {
            if !self.has_hero_inventory(holder) || !self.physical_inventory(holder) {
                continue;
            }
            if self.alive(holder) {
                self.tick_bottles_of(holder, beat);
            } else if let Some(bag) = self.inventory.get_mut(holder) {
                for stack in bag.every_stack_mut() {
                    let Some(rune) = stack.rune.as_mut() else {
                        continue;
                    };
                    rune.ticks_left = rune.ticks_left.saturating_sub(1);
                    if rune.ticks_left == 0 {
                        stack.rune = None;
                    }
                }
            }
        }
        self.recycle_entity_snapshot(holders);
    }

    fn tick_bottles_of(&mut self, hero: Entity, beat: bool) {
        let fountain = beat && self.has_effect(hero, dotaoss_proto::EffectId::FOUNTAIN);
        for slot in 0..dotaoss_core::rules::INVENTORY_SLOTS {
            let Some(stack) = self.held_in_bag(hero, slot) else {
                continue;
            };
            if !stores_runes(stack.id) {
                continue;
            }
            let Some(rune) = stack.rune else {
                let full = full_charges(stack.id);
                if fountain && stack.mute == 0 && stack.charges < full {
                    self.set_charges(hero, slot, full);
                }
                continue;
            };
            if rune.ticks_left <= 1 {
                self.let_out_rune(hero, slot, rune);
            } else if let Some(held) = self
                .inventory
                .get_mut(hero)
                .and_then(|bag| bag.slot_mut(slot))
                .and_then(Option::as_mut)
                .and_then(|stack| stack.rune.as_mut())
            {
                held.ticks_left = rune.ticks_left - 1;
            }
        }
    }

    fn set_charges(&mut self, hero: Entity, slot: usize, charges: u8) {
        if let Some(stack) = self
            .inventory
            .get_mut(hero)
            .and_then(|bag| bag.slot_mut(slot))
            .and_then(Option::as_mut)
        {
            stack.charges = charges;
        }
    }

    /// Whether a unit stands within its own side's fountain: as far as the
    /// Rejuvenation Aura reaches [LIQ Bottle/Changelogs: 7.38].
    pub(super) fn in_own_fountain(&self, unit: Entity, side: Team) -> bool {
        let Some(fountain) = side_index(side).and_then(|index| self.map.fountains.get(index))
        else {
            return false;
        };
        self.pos(unit).is_some_and(|pos| {
            pos.within(*fountain, rules::units(rules::fountain_heal_radius(side)))
        })
    }

    /// Runs the damping of the Regeneration Runes down, and ends the ones
    /// whose wearer is full in both pools: the rune is over "upon
    /// replenishing 100% max health and max mana" [LIQ Runes].
    pub(crate) fn tick_rune_regeneration(&mut self) {
        let entities = self.snapshot_carrier(
            Carrier::Effect(dotaoss_proto::EffectId::RUNE_REGENERATION),
            self.backwards,
        );
        for entity in entities.iter().copied() {
            let full = self
                .stats
                .get(entity)
                .zip(self.health.get(entity).zip(self.mana.get(entity)))
                .is_none_or(|(stats, (hp, mana))| {
                    hp.hp >= stats.max_hp && mana.mana >= stats.max_mana
                });
            if let Some(on_it) = self.modifiers.get_mut(entity) {
                for held in on_it.iter_mut() {
                    if let ModifierKind::RuneRegeneration { damped } = &mut held.kind {
                        *damped = damped.saturating_sub(1);
                    }
                }
            }
            if full {
                self.remove_modifiers_where(entity, crate::game::RemovalReason::Consumed, |held| {
                    matches!(held.kind, ModifierKind::RuneRegeneration { .. })
                });
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// A blow from a hero damps the Regeneration Runes its target wears for
    /// [`dotaoss_core::REGENERATION_DAMP_TICKS`]: damage of a player (a hero
    /// or its illusion), of any side, that took health off after every
    /// reduction; not one's own, not a burn that is not a player's.
    pub(crate) fn damp_rune_regeneration(&mut self, felt: &[crate::game::Landed]) {
        for blow in felt {
            let by_a_player = blow.amount > 0
                && blow.source != Some(blow.target)
                && blow.source.is_some_and(|source| {
                    self.is_player_owned_unit(source)
                        || self.kind.get(source) == Some(&UnitKind::Roshan)
                });
            if !by_a_player {
                continue;
            }
            if let Some(on_it) = self.modifiers.get_mut(blow.target) {
                for held in on_it.iter_mut() {
                    if let ModifierKind::RuneRegeneration { damped } = &mut held.kind {
                        *damped = dotaoss_core::REGENERATION_DAMP_TICKS as u16;
                    }
                }
            }
        }
    }

    /// Grants Disguise at the fade boundary and checks its proximity break after movement.
    pub(crate) fn tick_rune_disguise(&mut self) {
        const TOTAL: u32 = dotaoss_core::INVISIBILITY_RUNE_TICKS;
        const DISGUISE_TICKS: u32 = TOTAL - dotaoss_core::INVISIBILITY_FADE_TICKS;
        let range = rules::units(dotaoss_core::INVISIBILITY_DISGUISE_RADIUS);
        let mut updates = Vec::new();
        for seat in &self.seats {
            let team = seat.team;
            self.for_each_seat_body(
                seat.slot,
                seat.unit,
                crate::game::BodyFilter::KIT_CARRIERS,
                |hero| {
                    if !self.alive(hero) {
                        return;
                    }
                    let Some(modifiers) = self.modifiers.get(hero) else {
                        return;
                    };
                    let disguised = modifiers
                        .active()
                        .any(|held| held.kind == ModifierKind::RuneDisguise);
                    let just_faded = modifiers.active().any(|held| {
                        held.kind == ModifierKind::RuneInvisibility
                            && held.ticks_total == Some(TOTAL)
                            && held.ticks_left == Some(DISGUISE_TICKS)
                    });
                    if !disguised && !just_faded {
                        return;
                    }
                    let Some(at) = self.pos(hero) else {
                        return;
                    };
                    let broken = self.enemy_breaks_disguise(team, at, range);
                    if disguised && broken {
                        updates.push((hero, false));
                    } else if just_faded && !disguised && !broken {
                        updates.push((hero, true));
                    }
                },
            );
        }
        for (hero, grant) in updates {
            if grant {
                self.put_stat_modifier(
                    hero,
                    Modifier::new(
                        ModifierKind::RuneDisguise,
                        Some(hero),
                        None,
                        Some(DISGUISE_TICKS),
                    ),
                );
            } else {
                self.end_disguise(hero);
            }
        }
    }

    pub(crate) fn enemy_breaks_disguise(&self, side: Team, at: Vec2, range: Fixed) -> bool {
        self.entities
            .iter()
            .any(|enemy| self.breaks_disguise(enemy, side, at, range))
    }

    // The proximity break counts only real heroes, towers and the fountain.
    pub(super) fn breaks_disguise(
        &self,
        enemy: Entity,
        side: Team,
        at: Vec2,
        range: Fixed,
    ) -> bool {
        let Some(&enemy_team) = self.team.get(enemy) else {
            return false;
        };
        if enemy_team == side || enemy_team == Team::Neutral || !self.alive(enemy) {
            return false;
        }
        let Some((&kind, place)) = self.kind.get(enemy).zip(self.pos(enemy)) else {
            return false;
        };
        dotaoss_core::visibility::breaks_disguise(kind, self.is_real_hero(enemy), at, place, range)
    }

    fn end_disguise(&mut self, unit: Entity) {
        if self.remove_modifiers_where(unit, crate::game::RemovalReason::Consumed, |held| {
            held.kind == ModifierKind::RuneDisguise
        }) > 0
        {
            self.ensure_stats(unit);
        }
    }

    pub(crate) fn reveal_from_attack(&mut self, unit: Entity, target: Entity) {
        self.end_mischief(unit);
        self.break_silent_as_the_grave(unit);
        self.reveal_all_but_wind_walk(unit, false);
        self.break_meld(unit);
        self.end_disguise(unit);
        self.break_cloak_and_dagger(unit);
        if self.is_hero_or_creep_hero(target) || self.structure(target) {
            self.break_blur(unit);
        }
        if self.remove_modifiers_where(unit, crate::game::RemovalReason::Consumed, |held| {
            held.kind.effect_id() == dotaoss_proto::EffectId::HOODWINK_DECOY_INVIS
        }) > 0
        {
            self.ensure_stats(unit);
        }
    }

    /// An executed ability or item removes the rune's invisibility.
    pub(crate) fn reveal(&mut self, unit: Entity, preserves_walk: bool) {
        self.reveal_cast_invisibility(unit, preserves_walk);
        self.break_meld(unit);
    }

    pub(super) fn reveal_cast_invisibility(&mut self, unit: Entity, preserves_walk: bool) {
        self.reveal_wind_walk(unit);
        self.reveal_all_but_wind_walk(unit, preserves_walk);
    }

    /// What an attack ends as it is let go. Shadow Walk is no part of it: only the hit ends that
    /// ([`World::end_wind_walk_on_hit`]).
    fn reveal_all_but_wind_walk(&mut self, unit: Entity, preserves_walk: bool) {
        if self.remove_modifiers_where(unit, crate::game::RemovalReason::Consumed, |held| {
            held.kind.effect_id() == dotaoss_proto::EffectId::JUXTAPOSE_INVIS
        }) > 0
        {
            self.ensure_stats(unit);
        }
        self.remove_modifiers_where(unit, crate::game::RemovalReason::Consumed, |held| {
            held.kind == ModifierKind::RuneInvisibility
        });
        self.reveal_item_invis(unit);
        self.break_ghost_walk(unit);
        self.break_ravens_veil(unit);
        self.reset_sand_storm_fade(unit);
        self.break_moonlight_shadow_invis(unit);
        if !preserves_walk {
            self.break_skeleton_walk(unit);
        }
    }
}

/// The indices of the river spots among a map's.
fn river_spots(spots: &'static [RuneSpot]) -> impl Iterator<Item = usize> {
    spots
        .iter()
        .enumerate()
        .filter(|(_, spot)| spot.kind == RuneSpotKind::River)
        .map(|(at, _)| at)
}

/// The indices of the jungle spots among a map's.
fn jungle_spots(spots: &'static [RuneSpot]) -> impl Iterator<Item = usize> {
    spots
        .iter()
        .enumerate()
        .filter(|(_, spot)| matches!(spot.kind, RuneSpotKind::Jungle(_)))
        .map(|(at, _)| at)
}

/// Whether an item keeps runes.
pub(crate) fn stores_runes(id: ItemId) -> bool {
    dotaoss_core::item_def(id).is_some_and(|def| def.stores_runes())
}

/// The charges an item holds full: those it is bought with, which for a
/// Bottle its row asserts are its `max_charges`.
fn full_charges(id: ItemId) -> u8 {
    dotaoss_core::item_def(id).map_or(0, |def| def.charges)
}

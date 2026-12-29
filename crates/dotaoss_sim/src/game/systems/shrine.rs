//! The Shrines of Wisdom, and the standing-zone countdown they run: Dota
//! 7.41's `ability_xp_fountain` and its contested countdown.

use dotaoss_core::{
    ModifierKind, SHRINE_FIRST_AFTER_HORN, shrine_activations, shrine_xp, side_index,
};
use dotaoss_proto::{EventKind, ObjectiveKind, Team, UnitKind};

use crate::game::{Entity, Event, EventVisibility, Modifier, Purpose, World, wire_id};

impl World {
    /// Charges every Shrine on each activation of the game clock, from
    /// [`SHRINE_FIRST_AFTER_HORN`] past the horn on, and runs each charged Shrine's countdown;
    /// one a side runs out is gathered by that side. A charge waits for its
    /// side however long it takes: one charge at most, never two.
    pub fn tick_shrines(&mut self) {
        if !self.objectives.has(ObjectiveKind::Shrines) {
            return;
        }
        let clock = self.clock();
        let schedule = self.schedule();
        let activated = clock >= schedule.horn + SHRINE_FIRST_AFTER_HORN
            && shrine_activations(clock, schedule) != shrine_activations(clock - 1, schedule);
        let mut stack: [Option<Entity>; 8] = [None; 8];
        let mut len = 0usize;
        let mut overflow = Vec::new();
        for entity in self.entities.iter() {
            if self.kind.get(entity) == Some(&UnitKind::Shrine) && self.zone.get(entity).is_some() {
                if len < stack.len() {
                    stack[len] = Some(entity);
                    len += 1;
                } else {
                    overflow.push(entity);
                }
            }
        }
        for shrine in stack[..len].iter().flatten().copied().chain(overflow) {
            if activated && !self.wears(shrine, ModifierKind::ShrineReady) {
                self.put_modifier(
                    shrine,
                    Modifier::new(ModifierKind::ShrineReady, None, None, None),
                );
            }
            if !self.wears(shrine, ModifierKind::ShrineReady) {
                continue;
            }
            if let Some(side) = self.run_zone(shrine) {
                self.gather_shrine(shrine, side);
            }
        }
    }

    /// Runs the standing-zone countdown an entity keeps one tick (matching Dota 7.42a build 7029):
    /// advances while heroes of one side stand alone within its radius (a hero banished out of the
    /// world stands in none; a Cycloned one still does; an opposing side standing alone takes over
    /// and continues existing progress), rewinds at 1x while empty, and rewinds at 2x while
    /// contested by both sides. Answers the side it ran out for this tick, starting it afresh.
    pub fn run_zone(&mut self, keeper: Entity) -> Option<Team> {
        self.run_zone_of(keeper, &|_, _| true)
    }

    /// [`World::run_zone`] counting only the heroes `counts` answers for: a
    /// Lotus Pool takes no notice of a hero that could not pluck.
    pub fn run_zone_of(
        &mut self,
        keeper: Entity,
        counts: &dyn Fn(&World, Entity) -> bool,
    ) -> Option<Team> {
        let mut zone = *self.zone.get(keeper)?;
        let at = self.pos(keeper)?;
        let mut present = [false; 2];
        for unit in self.entities.iter() {
            let standing = self.kind.get(unit) == Some(&UnitKind::Hero)
                && self.illusion.get(unit).is_none()
                && self.alive(unit)
                && !self.is_out_of_world(unit)
                && counts(self, unit)
                && self
                    .pos(unit)
                    .is_some_and(|pos| pos.within(at, zone.radius));
            if let (true, Some(side)) = (standing, self.team.get(unit).copied())
                && let Some(index) = side_index(side)
            {
                present[index] = true;
            }
        }
        let alone = match present {
            [true, false] => Some(Team::Radiant),
            [false, true] => Some(Team::Dire),
            _ => None,
        };
        let contested = present == [true, true];
        match alone {
            Some(side) => {
                zone.side = Some(side);
                zone.progress = (zone.progress + 1).min(zone.ticks);
            }
            None => {
                let rate = if contested { 2 } else { 1 };
                zone.progress = zone.progress.saturating_sub(rate);
                if zone.progress == 0 {
                    zone.side = None;
                }
            }
        }
        let done = zone.side.filter(|_| zone.progress >= zone.ticks);
        if done.is_some() {
            zone.side = None;
            zone.progress = 0;
        }
        self.zone.insert(keeper, zone);
        done
    }

    /// A side gathered a Shrine: the experience of this activation goes to
    /// one of its heroes standing in it in the world, drawn at random, and to its hero
    /// with the least experience but that one [PN 7.38, 7.33c], and both
    /// sides are told.
    fn gather_shrine(&mut self, shrine: Entity, side: Team) {
        self.take_modifier(shrine, ModifierKind::ShrineReady, None);
        let activation = shrine_activations(self.clock(), self.schedule());
        let xp = shrine_xp(activation);
        let Some(zone) = self.zone.get(shrine).copied() else {
            return;
        };
        let Some(at) = self.pos(shrine) else {
            return;
        };
        let gatherers: Vec<usize> = (0..self.seats.len())
            .filter(|&index| {
                let seat = &self.seats[index];
                seat.team == side
                    && self.entities.iter().any(|unit| {
                        self.kind.get(unit) == Some(&UnitKind::Hero)
                            && self.illusion.get(unit).is_none()
                            && self.owner.get(unit) == Some(&seat.slot)
                            && self.alive(unit)
                            && !self.is_out_of_world(unit)
                            && self
                                .pos(unit)
                                .is_some_and(|pos| pos.within(at, zone.radius))
                    })
            })
            .collect();
        let gatherer = (!gatherers.is_empty()).then(|| {
            let mut draw = self
                .rng
                .for_unit(Purpose::Shrine, wire_id(shrine), activation as u8);
            gatherers[draw.below(gatherers.len() as u32) as usize]
        });
        let least = (0..self.seats.len())
            .filter(|&index| self.seats[index].team == side && Some(index) != gatherer)
            .min_by_key(|&index| (self.seats[index].xp, self.seats[index].slot));
        let mut events = Vec::new();
        for seat in gatherer.into_iter().chain(least) {
            self.grant_xp(seat, xp, &mut events);
        }
        self.events.append(&mut events);
        self.events.push(Event::Fact {
            kind: EventKind::ShrineActivated {
                unit: wire_id(shrine),
                team: side,
                xp,
                by: gatherer.and_then(|seat| self.seats[seat].unit).map(wire_id),
            },
            visible_to: self.who_sees_spot(at, side),
            gold_hidden_from: None,
            source_told_to: EventVisibility::OneTeam(side),
        });
    }
}

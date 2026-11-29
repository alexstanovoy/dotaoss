//! The recorder: watches the records of a replay and writes the metadata file of its match.
//!
//! It reads only what the replay's records hold, the match's start, the whole-map views, the
//! batches of events and the end, and never the clock, a connection or chat, so what it writes
//! is a function of the records alone: the server runs it while the match goes on, and a tool
//! running it over a complete replay afterwards writes the same bytes. A capped replay yields
//! only prefix metadata; the server can retain full-match metadata separately. It is read-only on the match.

use std::collections::HashMap;

use bota_proto::{
    EntityId, EventKind, MatchInfo, MatchStats, PlayerView, ReplayRecord, ServerMsg, SlotId, Team,
    UnitKind, WorldView,
};

use super::record::{self, MatchRulesMeta, MetaHeader, MetaRecord, SeatIdentity, Who, stat};
use super::write::Writer;
use crate::limits::{MAX_MINUTES, MAX_TRACKED};

#[cfg(test)]
mod tests;

const MINUTE_TICKS: u32 = 60 * bota_core::rules::TICKS_PER_SECOND;

/// Everything about one seat that the file counts up from events.
#[derive(Clone, Copy, Default)]
struct Tally {
    hero_damage: i64,
    structure_damage: i64,
    healing: i64,
}

/// What a seat held at the latest view.
#[derive(Clone, Default)]
struct Held {
    slot: u8,
    team: u8,
    stats: Vec<(u16, i64)>,
    items: Vec<Option<u16>>,
}

/// Where the recorder is in the match: only a running match is recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// No `MatchStart` yet.
    Waiting,
    Running,
    /// Decided, ended from outside, or finished: nothing more is recorded.
    Ended,
}

#[derive(Clone)]
pub struct Recorder {
    out: Writer,
    pregame: u32,
    /// The seats, in the order the first view lists them.
    seats: Vec<Held>,
    tallies: Vec<Tally>,
    /// Every hero body seen, with the seat that drove it (an index into `seats`).
    bodies: HashMap<EntityId, usize>,
    /// Every hero seen on the map, a created one and an illusion among them, with its side: what
    /// damage to a hero is counted against.
    heroes: HashMap<EntityId, Team>,
    /// The buildings of the first view, with their kind and side.
    structures: HashMap<EntityId, (UnitKind, Team)>,
    structure_records: u32,
    recorded_leaves: [bool; bota_proto::limits::MAX_SEATS],
    recorded_names: [bool; bota_proto::limits::MAX_SEATS],
    identities: [Option<SeatIdentity>; bota_proto::limits::MAX_SEATS],
    tick: u32,
    next_minute: u32,
    phase: Phase,
}

impl Default for Recorder {
    fn default() -> Self {
        Recorder {
            out: Writer::default(),
            pregame: bota_core::rules::DOTA_PREGAME_TICKS,
            seats: Vec::new(),
            tallies: Vec::new(),
            bodies: HashMap::new(),
            heroes: HashMap::new(),
            structures: HashMap::new(),
            structure_records: 0,
            recorded_leaves: [false; bota_proto::limits::MAX_SEATS],
            recorded_names: [false; bota_proto::limits::MAX_SEATS],
            identities: std::array::from_fn(|_| None),
            tick: 0,
            next_minute: 0,
            phase: Phase::Waiting,
        }
    }
}

fn side(team: Team) -> Option<u8> {
    match team {
        Team::Radiant => Some(0),
        Team::Dire => Some(1),
        Team::Neutral => None,
    }
}

impl Recorder {
    pub fn new() -> Recorder {
        Recorder::default()
    }

    /// Takes the next record of a replay; those it has no use for pass unseen.
    pub fn push(&mut self, record: &ReplayRecord) {
        match record {
            ReplayRecord::Msg(ServerMsg::MatchStart { info }) => self.start(info),
            ReplayRecord::Msg(ServerMsg::Snapshot { view }) => self.view(view),
            ReplayRecord::Msg(ServerMsg::Events { tick, events }) => self.events(*tick, events),
            ReplayRecord::Msg(ServerMsg::MatchOver { winner, stats }) => {
                self.conclude(Some(stats), Some(*winner));
            }
            // Ended from outside: the numbers up to the end count, and the match was not decided.
            ReplayRecord::Msg(ServerMsg::MatchAborted {
                stats: Some(stats), ..
            }) => self.conclude(Some(stats), None),
            ReplayRecord::Leave { tick, slot } => self.leave(*tick, slot.0),
            ReplayRecord::SeatName { slot, name, bot } => self.name(slot.0, name, *bot),
            ReplayRecord::Msg(ServerMsg::SeatIdentity(identity)) => self.identity(identity),
            _ => {}
        }
    }

    fn running(&self) -> bool {
        self.phase == Phase::Running
    }

    fn leave(&mut self, tick: u32, slot: u8) {
        if !self.running() {
            return;
        }
        let Some(recorded) = self.recorded_leaves.get_mut(usize::from(slot)) else {
            return;
        };
        if !*recorded {
            // A permanent departure must survive a full normal budget, including in an
            // abandoned match with no result. At most MAX_SEATS facts use the end reserve.
            *recorded = self.out.push(&MetaRecord::Leave { tick, slot }, true);
        }
    }

    fn identity(&mut self, identity: &bota_proto::SeatIdentity) {
        if !self.running() {
            return;
        }
        let Some(previous) = self.identities.get_mut(usize::from(identity.slot.0)) else {
            return;
        };
        let identity = SeatIdentity::from(identity);
        let holds = identity.name.len() <= record::MAX_SEAT_NAME_BYTES
            && identity
                .version
                .as_deref()
                .is_none_or(record::valid_seat_version);
        if holds
            && previous.as_ref() != Some(&identity)
            && self
                .out
                .push(&MetaRecord::SeatIdentity(identity.clone()), false)
        {
            *previous = Some(identity);
        }
    }

    fn name(&mut self, slot: u8, name: &str, bot: bool) {
        if !self.running() {
            return;
        }
        let Some(recorded) = self.recorded_names.get_mut(usize::from(slot)) else {
            return;
        };
        if !*recorded && !name.is_empty() && name.len() <= record::MAX_SEAT_NAME_BYTES {
            *recorded = self.out.push(
                &MetaRecord::SeatName {
                    slot,
                    name: name.to_owned(),
                    bot,
                },
                false,
            );
        }
    }

    /// The match begins.
    pub fn start(&mut self, info: &MatchInfo) {
        if self.phase != Phase::Waiting {
            return;
        }
        self.phase = Phase::Running;
        self.pregame = info.rules.pregame_ticks;
        let header = MetaHeader {
            magic: MetaHeader::MAGIC,
            schema: MetaHeader::SCHEMA,
            wire_fingerprint: bota_core::WIRE_FINGERPRINT,
            rules_version: 0,
            match_id: info.match_id,
            map: info.map.0,
            tick_rate: info.tick_rate,
            pregame_ticks: info.rules.pregame_ticks,
            catalogue_items: info.catalogue.items,
            catalogue_digest: info.catalogue.digest,
        };
        self.out.push(&MetaRecord::Header(header), false);
        self.out.push(
            &MetaRecord::RulesIdentity {
                identity: bota_core::RULES_IDENTITY,
            },
            false,
        );
        self.out.push(
            &MetaRecord::MatchRules(MatchRulesMeta {
                preset: info.rules.preset as u8,
                wave_lanes: info.rules.wave_lanes.bits,
                objectives: info.rules.objectives.bits,
                runes: info.rules.runes.bits,
                opening_runes: info.rules.opening_runes,
                universal_shop: info.rules.universal_shop,
                shop_range: info.rules.shop_range,
                free_purchases: info.rules.free_purchases,
                death_limit: info.rules.death_limit,
                tower_ends_it: info.rules.tower_ends_it,
                side_towers_invulnerable: info.rules.side_towers_invulnerable,
                base_blockers: info.rules.base_blockers,
                simultaneous_end: info.rules.simultaneous_end,
                default_hero: info.rules.default_hero.map(|id| id.0),
                fixed_respawn_ticks: info.rules.fixed_respawn_ticks,
                respawn_where_fell: info.rules.respawn_where_fell,
                use_hero_starts: info.rules.use_hero_starts,
                needs_cheats: info.rules.needs_cheats,
            }),
            false,
        );
    }

    /// The whole-map view of a tick.
    pub fn view(&mut self, view: &WorldView) {
        if !self.running() {
            return;
        }
        self.tick = view.tick;
        if self.seats.is_empty() {
            self.seat_up(view);
        }
        for player in &view.players {
            if let (Some(unit), Some(at)) = (player.unit, self.seat_of(player.slot))
                && self.bodies.len() < MAX_TRACKED
            {
                self.bodies.insert(unit, at);
            }
        }
        for unit in view.units.iter().filter(|u| u.kind == UnitKind::Hero) {
            if self.heroes.len() < MAX_TRACKED {
                self.heroes.entry(unit.id).or_insert(unit.team);
            }
        }
        for at in 0..self.seats.len() {
            if let Some(player) = view
                .players
                .iter()
                .find(|p| p.slot.0 == self.seats[at].slot)
            {
                self.hold(view, player, at);
            }
        }
        let minute = view.game_tick().saturating_sub(self.pregame) / MINUTE_TICKS;
        while self.next_minute <= minute.min(MAX_MINUTES) {
            self.sample(false);
            self.next_minute += 1;
        }
    }

    fn seat_of(&self, slot: SlotId) -> Option<usize> {
        self.seats.iter().position(|s| s.slot == slot.0)
    }

    /// The seats and the buildings of the first view.
    fn seat_up(&mut self, view: &WorldView) {
        for player in &view.players {
            let Some(team) = side(player.team) else {
                continue;
            };
            let slot = player.slot.0;
            self.seats.push(Held {
                slot,
                team,
                ..Held::default()
            });
            self.tallies.push(Tally::default());
            self.out.push(
                &MetaRecord::Seat {
                    slot,
                    team,
                    hero: player.hero.0,
                },
                false,
            );
        }
        for unit in &view.units {
            if bota_core::kind_def(unit.kind).structure && self.structures.len() < MAX_TRACKED {
                self.structures.insert(unit.id, (unit.kind, unit.team));
            }
        }
    }

    /// What a seat holds in this view, kept for the next sample.
    fn hold(&mut self, view: &WorldView, player: &PlayerView, at: usize) {
        let tally = self.tallies[at];
        let (last_hits, denies) = player
            .creep_score
            .map_or((0, 0), |c| (c.last_hits, c.denies));
        let carried = carried(view, player);
        let held = &mut self.seats[at];
        held.stats.clear();
        held.stats.extend([
            (stat::GOLD, i64::from(player.gold.unwrap_or(0))),
            (stat::XP, i64::from(player.xp)),
            (stat::LEVEL, i64::from(player.level)),
            (stat::KILLS, i64::from(player.kills)),
            (stat::DEATHS, i64::from(player.deaths)),
            (stat::ASSISTS, i64::from(player.assists)),
            (stat::LAST_HITS, i64::from(last_hits)),
            (stat::DENIES, i64::from(denies)),
            (stat::HERO_DAMAGE, tally.hero_damage),
            (stat::STRUCTURE_DAMAGE, tally.structure_damage),
            (stat::HEALING, tally.healing),
        ]);
        if let Some(worth) = player.current_net_worth {
            held.stats.push((stat::NET_WORTH, i64::from(worth)));
        }
        held.items = carried.iter().map(|i| i.as_ref().map(|i| i.id.0)).collect();
    }

    /// A sample of every seat as of the latest view.
    fn sample(&mut self, closing: bool) {
        for at in 0..self.seats.len() {
            let tally = self.tallies[at];
            let held = &mut self.seats[at];
            // The damage and the healing the events told since the view.
            for (id, value) in [
                (stat::HERO_DAMAGE, tally.hero_damage),
                (stat::STRUCTURE_DAMAGE, tally.structure_damage),
                (stat::HEALING, tally.healing),
            ] {
                if let Some(entry) = held.stats.iter_mut().find(|(s, _)| *s == id) {
                    entry.1 = value;
                }
            }
            let record = MetaRecord::Sample {
                tick: self.tick,
                slot: held.slot,
                stats: held.stats.clone(),
            };
            self.out.push(&record, closing);
        }
    }

    /// A batch of events.
    fn events(&mut self, tick: u32, events: &[EventKind]) {
        if !self.running() {
            return;
        }
        for event in events {
            self.event(tick, event);
        }
    }

    fn event(&mut self, tick: u32, event: &EventKind) {
        match event {
            EventKind::Damaged {
                source: Some(source),
                target,
                amount,
                ..
            } => self.damage(*source, *target, *amount),
            EventKind::Healed {
                source: Some(source),
                target,
                amount,
                ..
            } => self.heal(*source, *target, *amount),
            EventKind::Died {
                unit,
                killer,
                bounty,
                ..
            } => self.death(tick, *unit, *killer, bounty.unwrap_or(0)),
            EventKind::ItemBought { slot, item } => {
                self.out.push(
                    &MetaRecord::Purchase {
                        tick,
                        slot: slot.0,
                        item: item.0,
                    },
                    false,
                );
            }
            EventKind::LevelUp { unit, level } => {
                if let Some(at) = self.bodies.get(unit) {
                    let slot = self.seats[*at].slot;
                    self.out.push(
                        &MetaRecord::LevelUp {
                            tick,
                            slot,
                            level: *level,
                        },
                        false,
                    );
                }
            }
            EventKind::StructureDestroyed {
                unit,
                team,
                lane,
                tier,
                ranged,
                ..
            } => {
                if let (Some((kind, _)), Some(team)) = (self.structures.get(unit), side(*team)) {
                    let written = self.out.push(
                        &MetaRecord::Structure {
                            tick,
                            kind: *kind as u8,
                            team,
                        },
                        false,
                    );
                    if written {
                        self.out.push(
                            &MetaRecord::StructureLocation {
                                index: self.structure_records,
                                lane: *lane,
                                tier: *tier,
                                ranged: *ranged,
                            },
                            false,
                        );
                        self.structure_records += 1;
                    }
                }
            }
            _ => {}
        }
    }

    fn damage(&mut self, source: EntityId, target: EntityId, amount: i32) {
        let Some(&from) = self.bodies.get(&source) else {
            return;
        };
        let amount = i64::from(amount);
        if let Some(team) = self.heroes.get(&target) {
            if side(*team).is_some_and(|team| team != self.seats[from].team) {
                self.tallies[from].hero_damage += amount;
            }
        } else if let Some((_, team)) = self.structures.get(&target)
            && side(*team).is_some_and(|team| team != self.seats[from].team)
        {
            self.tallies[from].structure_damage += amount;
        }
    }

    fn heal(&mut self, source: EntityId, target: EntityId, amount: i32) {
        if let (Some(&from), Some(&to)) = (self.bodies.get(&source), self.bodies.get(&target))
            && self.seats[from].team == self.seats[to].team
            && amount > 0
        {
            self.tallies[from].healing += i64::from(amount);
        }
    }

    fn death(&mut self, tick: u32, unit: EntityId, killer: Option<EntityId>, gold: i32) {
        let who = |recorder: &Recorder, id: EntityId| {
            recorder
                .bodies
                .get(&id)
                .map(|&at| Who::Hero(recorder.seats[at].slot))
        };
        let victim = match who(self, unit) {
            Some(victim) => victim,
            None if self.heroes.contains_key(&unit) => Who::Other,
            None => return,
        };
        let killer = killer.map(|k| who(self, k).unwrap_or(Who::Other));
        self.out.push(
            &MetaRecord::Kill {
                tick,
                victim,
                killer,
                gold,
            },
            false,
        );
    }

    /// The running match ends: the final samples, what each hero carried, and, for a match decided
    /// for `winner`, the end. One ended from outside or never decided has no `End` record.
    fn conclude(&mut self, stats: Option<&MatchStats>, winner: Option<Team>) {
        if !self.running() {
            return;
        }
        if let Some(stats) = stats {
            for left in &stats.leaves {
                self.leave(left.tick, left.slot.0);
            }
        }
        self.phase = Phase::Ended;
        if let Some(stats) = stats {
            for earned in &stats.slots {
                if let Some(at) = self.seat_of(earned.slot) {
                    let held = &mut self.seats[at];
                    held.stats.retain(|(id, _)| *id != stat::NET_WORTH);
                    held.stats.extend([
                        (stat::NET_WORTH, i64::from(earned.current_net_worth)),
                        (stat::GOLD_EARNED, i64::from(earned.net_worth)),
                    ]);
                }
            }
        }
        self.sample(true);
        for held in &self.seats {
            let record = MetaRecord::Inventory {
                tick: self.tick,
                slot: held.slot,
                items: held.items.clone(),
            };
            self.out.push(&record, true);
        }
        if let Some(winner) = winner {
            self.out.push(
                &MetaRecord::End {
                    tick: self.tick,
                    winner: side(winner),
                },
                true,
            );
        }
    }

    /// The file. A match that was not decided is ended without an `End` record.
    pub fn finish(mut self) -> Vec<u8> {
        self.conclude(None, None);
        self.out.into_bytes()
    }
}

impl From<&bota_proto::SeatIdentity> for SeatIdentity {
    fn from(identity: &bota_proto::SeatIdentity) -> SeatIdentity {
        SeatIdentity {
            slot: record::SlotId(identity.slot.0),
            name: identity.name.clone(),
            bot: identity.bot,
            version: identity.version.clone(),
        }
    }
}

/// The items a seat's hero carries, inventory then backpack: those of its body, or of what it
/// fell with.
fn carried(view: &WorldView, player: &PlayerView) -> Vec<Option<bota_proto::ItemView>> {
    if let Some(unit) = player.unit.and_then(|id| view.unit(id)) {
        return unit.items.clone();
    }
    player
        .kit
        .as_ref()
        .map_or_else(Vec::new, |kit| kit.items.clone())
}

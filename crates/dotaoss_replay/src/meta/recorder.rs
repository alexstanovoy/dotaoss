//! The recorder: watches the records of a replay and writes the metadata file of its match.
//!
//! It reads only what the replay's records hold, the match's start, the whole-map views, the
//! batches of events and the end, and never the clock, a connection or chat, so what it writes
//! is a function of the records alone: the server runs it while the match goes on, and a tool
//! running it over a complete replay afterwards writes the same bytes. A capped replay yields
//! only prefix metadata; the server can retain full-match metadata separately. It is read-only on the match.

use std::collections::{BTreeMap, BTreeSet};

use dotaoss_proto::{
    EntityId, EventKind, GoldWhy, MatchInfo, MatchStats, Payment, PickPhase, PlayerView,
    ReplayRecord, ServerMsg, SlotId, Team, Tick, UnitKind, WorldView,
};

use super::record::{
    self, DraftStepKind, MatchRulesMeta, MetaHeader, MetaRecord, Origin, SeatIdentity, Who, stat,
};
use super::write::Writer;
use crate::limits::{MAX_MINUTES, MAX_TRACKED};

#[cfg(test)]
mod tests;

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
    Running(dotaoss_core::rules::MatchSchedule),
    /// Decided, ended from outside, or finished: nothing more is recorded.
    Ended,
}

#[derive(Clone)]
pub struct Recorder {
    out: Writer,
    /// The seats, in the order the first view lists them.
    seats: Vec<Held>,
    tallies: Vec<Tally>,
    /// Every real seat hero body seen, with the seat that drove it (an index into `seats`).
    bodies: BTreeMap<EntityId, usize>,
    /// Every unit controlled by a seat (hero body, illusion, summon, clone, ward, bear, courier).
    owners: BTreeMap<EntityId, usize>,
    /// Every non-illusion hero seen on the map (seat hero or spawned hero), with its side: what
    /// damage to a hero is counted against.
    heroes: BTreeMap<EntityId, Team>,
    /// Every body Source counts as a hero when it is healed (hero bodies, illusions and clones
    /// included, and the Spirit Bear): what a restoration counts as healing when it lands on one.
    healable: BTreeSet<EntityId>,
    /// The buildings seen on the map, with their kind and side.
    structures: BTreeMap<EntityId, (UnitKind, Team)>,
    recorded_leaves: [bool; dotaoss_proto::limits::MAX_SEATS],
    identities: [Option<SeatIdentity>; dotaoss_proto::limits::MAX_SEATS],
    pending_leaves: [Option<Tick>; dotaoss_proto::limits::MAX_SEATS],
    pending_identities: [Option<SeatIdentity>; dotaoss_proto::limits::MAX_SEATS],
    pending_draft: Vec<MetaRecord>,
    draft_at_ms: u32,
    draft_last_phase: Option<u8>,
    draft_seen_bans: Vec<(Option<u8>, u16)>,
    draft_seen_picks: Vec<(u8, u16)>,
    draft_seen_captains: [Option<u8>; 2],
    draft_seen_abilities: Vec<(u8, u16)>,
    draft_opened: bool,
    tick: Tick,
    next_minute: u32,
    pending_minute: Option<u32>,
    phase: Phase,
    origin: Origin,
    rules_identity: u64,
}

impl Default for Recorder {
    fn default() -> Self {
        Recorder {
            out: Writer::default(),
            seats: Vec::new(),
            tallies: Vec::new(),
            bodies: BTreeMap::new(),
            owners: BTreeMap::new(),
            heroes: BTreeMap::new(),
            healable: BTreeSet::new(),
            structures: BTreeMap::new(),
            recorded_leaves: [false; dotaoss_proto::limits::MAX_SEATS],
            identities: std::array::from_fn(|_| None),
            pending_leaves: [None; dotaoss_proto::limits::MAX_SEATS],
            pending_identities: std::array::from_fn(|_| None),
            pending_draft: Vec::new(),
            draft_at_ms: 0,
            draft_last_phase: None,
            draft_seen_bans: Vec::new(),
            draft_seen_picks: Vec::new(),
            draft_seen_captains: [None; 2],
            draft_seen_abilities: Vec::new(),
            draft_opened: false,
            tick: Tick::ZERO,
            next_minute: 0,
            pending_minute: None,
            phase: Phase::Waiting,
            origin: Origin::LiveServer,
            rules_identity: dotaoss_core::BUILD_FINGERPRINT,
        }
    }
}

fn side(team: Team) -> Option<u8> {
    match team {
        Team::Radiant => Some(0),
        Team::Dire => Some(1),
        Team::Neutral | Team::Demo => None,
    }
}

impl Recorder {
    pub fn new() -> Recorder {
        Recorder::default()
    }

    /// Sets the recording provenance written into match metadata. Must be called before `start`.
    /// Defaults to [`Origin::LiveServer`].
    pub fn set_origin(&mut self, origin: Origin) {
        self.origin = origin;
    }

    /// Builder form of [`Self::set_origin`].
    #[must_use]
    pub fn with_origin(mut self, origin: Origin) -> Self {
        self.origin = origin;
        self
    }

    /// Sets the 64-bit simulation/rules identity emitted in [`MetaRecord::RulesIdentity`].
    /// Must be called before `start`. Defaults to `dotaoss_core::BUILD_FINGERPRINT` for
    /// world-free replay consumers; live simulation hosts pass `dotaoss_world::SIM_FINGERPRINT`.
    pub fn set_rules_identity(&mut self, identity: u64) {
        self.rules_identity = identity;
    }

    /// Builder form of [`Self::set_rules_identity`].
    #[must_use]
    pub fn with_rules_identity(mut self, identity: u64) -> Self {
        self.rules_identity = identity;
        self
    }

    /// Takes the next record of a replay; those it has no use for pass unseen.
    pub fn push(&mut self, record: &ReplayRecord) {
        match record {
            ReplayRecord::Msg(ServerMsg::MatchStart { info }) => self.start(info),
            ReplayRecord::Msg(ServerMsg::Spectate(rec)) => {
                self.spectate(rec.tick, &rec.view, &rec.events);
            }
            ReplayRecord::Msg(ServerMsg::Tick(rec)) => {
                self.spectate(rec.tick, &rec.view, &rec.events);
            }
            ReplayRecord::Msg(ServerMsg::MatchOver { winner, stats }) => {
                self.conclude(Some(stats), Some(*winner));
            }
            // Ended from outside: the numbers up to the end count, and the match was not decided.
            ReplayRecord::Msg(ServerMsg::MatchAborted {
                stats: Some(stats), ..
            }) => self.conclude(Some(stats), None),
            ReplayRecord::Leave { tick, slot } => self.leave(*tick, slot.index()),
            ReplayRecord::Msg(ServerMsg::SeatIdentity(identity)) => self.identity(identity),
            ReplayRecord::LobbyClock { since_open } => {
                self.draft_at_ms = since_open.millis();
            }
            ReplayRecord::Msg(ServerMsg::LobbyState { pick, .. }) => {
                self.observe_lobby_pick(pick);
            }
            ReplayRecord::DraftFacts(facts) => {
                for &(team, hero) in &facts.bans {
                    let key = (team.and_then(side), hero.0);
                    if !self.draft_seen_bans.contains(&key) {
                        self.draft_seen_bans.push(key);
                        self.draft_meta(MetaRecord::DraftStep {
                            at_ms: self.draft_at_ms,
                            kind: DraftStepKind::Ban,
                            team: key.0,
                            slot: None,
                            hero: Some(key.1),
                            ability: None,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    fn observe_lobby_pick(&mut self, pick: &PickPhase) {
        if !self.draft_opened {
            let (mode, first_pick) = match pick {
                PickPhase::CaptainsMode(cm) => (2, side(cm.first_pick)),
                PickPhase::AbilityDraft(_) => (18, None),
                _ => (1, None),
            };
            self.draft_meta(MetaRecord::DraftOpened { mode, first_pick });
        }
        let code = crate::draft::phase_code(pick);
        if self.draft_last_phase != Some(code) {
            self.draft_last_phase = Some(code);
            self.draft_meta(MetaRecord::DraftPhase {
                at_ms: self.draft_at_ms,
                phase: code,
            });
        }
        match pick {
            PickPhase::CaptainsMode(cm) => {
                for (team_idx, cap) in [cm.radiant_captain, cm.dire_captain]
                    .into_iter()
                    .enumerate()
                {
                    if let Some(slot) = cap.map(SlotId::index)
                        && self.draft_seen_captains[team_idx] != Some(slot)
                    {
                        self.draft_seen_captains[team_idx] = Some(slot);
                        self.draft_meta(MetaRecord::DraftStep {
                            at_ms: self.draft_at_ms,
                            kind: DraftStepKind::Captain,
                            team: Some(team_idx as u8),
                            slot: Some(slot),
                            hero: None,
                            ability: None,
                        });
                    }
                }
                for &hero in &cm.bans {
                    let key = (None, hero.0);
                    if !self.draft_seen_bans.contains(&key) {
                        self.draft_seen_bans.push(key);
                        self.draft_meta(MetaRecord::DraftStep {
                            at_ms: self.draft_at_ms,
                            kind: DraftStepKind::Ban,
                            team: None,
                            slot: None,
                            hero: Some(hero.0),
                            ability: None,
                        });
                    }
                }
                for (team_idx, picks) in [&cm.radiant_picks, &cm.dire_picks].into_iter().enumerate()
                {
                    for &hero in picks {
                        let key = (team_idx as u8, hero.0);
                        if !self.draft_seen_picks.contains(&key) {
                            self.draft_seen_picks.push(key);
                            self.draft_meta(MetaRecord::DraftStep {
                                at_ms: self.draft_at_ms,
                                kind: DraftStepKind::Pick,
                                team: Some(team_idx as u8),
                                slot: None,
                                hero: Some(hero.0),
                                ability: None,
                            });
                        }
                    }
                }
            }
            PickPhase::AbilityDraft(ad) => {
                for entry in &ad.pool.abilities {
                    if let Some(slot) = entry.taken_by.map(SlotId::index) {
                        let key = (slot, entry.ability.0);
                        if !self.draft_seen_abilities.contains(&key) {
                            self.draft_seen_abilities.push(key);
                            self.draft_meta(MetaRecord::DraftStep {
                                at_ms: self.draft_at_ms,
                                kind: DraftStepKind::AbilityPick,
                                team: None,
                                slot: Some(slot),
                                hero: None,
                                ability: Some(entry.ability.0),
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Records a unified draft metadata entry (`DraftOpened`, `DraftStep`, or `DraftPhase`),
    /// buffering before `MatchStart` and emitting directly once the match has started.
    pub fn draft_meta(&mut self, record: MetaRecord) {
        let valid = match record {
            MetaRecord::DraftOpened { first_pick, .. } => first_pick.is_none_or(|t| t < 2),
            MetaRecord::DraftStep { team, slot, .. } => {
                team.is_none_or(|t| t < 2)
                    && slot.is_none_or(|s| usize::from(s) < dotaoss_proto::limits::MAX_SEATS)
            }
            MetaRecord::DraftPhase { .. } => true,
            _ => false,
        };
        if !valid {
            return;
        }
        if matches!(record, MetaRecord::DraftOpened { .. }) {
            if self.draft_opened {
                return;
            }
            self.draft_opened = true;
        }
        if self.phase == Phase::Waiting {
            const MAX_PENDING_DRAFT: usize = 256;
            if self.pending_draft.len() < MAX_PENDING_DRAFT {
                self.pending_draft.push(record);
            }
            return;
        }
        if self.running() {
            self.out.push(&record, false);
        }
    }

    #[cfg(all(feature = "writer", not(target_arch = "wasm32")))]
    pub(crate) fn has_match_start(&self) -> bool {
        self.phase != Phase::Waiting
    }

    fn running(&self) -> bool {
        matches!(self.phase, Phase::Running(_))
    }

    fn leave(&mut self, tick: Tick, slot: u8) {
        let Some(idx) = usize::from(slot)
            .lt(&dotaoss_proto::limits::MAX_SEATS)
            .then_some(usize::from(slot))
        else {
            return;
        };
        if self.phase == Phase::Waiting {
            self.pending_leaves[idx].get_or_insert(tick);
            return;
        }
        if !self.running() {
            return;
        }
        let recorded = &mut self.recorded_leaves[idx];
        if !*recorded {
            // A permanent departure must survive a full normal budget, including in an
            // abandoned match with no result. At most MAX_SEATS facts use the end reserve.
            *recorded = self.out.push(
                &MetaRecord::Leave {
                    tick: tick.index(),
                    slot,
                },
                true,
            );
        }
    }

    fn record_identity(&mut self, identity: SeatIdentity) {
        let idx = usize::from(identity.slot.0);
        if idx >= dotaoss_proto::limits::MAX_SEATS {
            return;
        }
        let holds = identity.name.len() <= record::MAX_SEAT_NAME_BYTES
            && identity
                .version
                .as_deref()
                .is_none_or(record::valid_seat_version);
        if !holds {
            return;
        }
        if self.phase == Phase::Waiting {
            self.pending_identities[idx] = Some(identity);
            return;
        }
        if !self.running() {
            return;
        }
        let previous = &mut self.identities[idx];
        if previous.as_ref() != Some(&identity)
            && self
                .out
                .push(&MetaRecord::SeatIdentity(identity.clone()), false)
        {
            *previous = Some(identity);
        }
    }

    fn identity(&mut self, identity: &dotaoss_proto::SeatIdentity) {
        self.record_identity(SeatIdentity::from(identity));
    }

    // A prefix can end before MatchStart. In that case no map or clock is known:
    // use the unassigned map number and zero the absent match and catalogue fields.
    fn write_header(
        &mut self,
        match_start: Option<(
            &MatchInfo,
            dotaoss_proto::TickRate,
            dotaoss_core::rules::MatchSchedule,
        )>,
    ) {
        let header = MetaHeader {
            magic: MetaHeader::MAGIC,
            schema: MetaHeader::SCHEMA,
            wire_fingerprint: dotaoss_core::BUILD_FINGERPRINT,
            rules_version: 0,
            match_id: match_start.map_or(0, |(info, _, _)| info.match_id),
            map: match_start.map_or(u16::MAX, |(info, _, _)| info.map.0),
            tick_rate: match_start.map_or(0, |(_, rate, _)| rate.per_second()),
            pregame_ticks: match_start.map_or(0, |(_, _, schedule)| schedule.pregame().count()),
            catalogue_items: match_start.map_or(0, |(info, _, _)| info.catalogue),
            catalogue_digest: 0,
        };
        self.out.push(&MetaRecord::Header(header), false);
        self.out.push(
            &MetaRecord::RulesIdentity {
                identity: self.rules_identity,
            },
            false,
        );
    }

    /// The match begins.
    pub fn start(&mut self, info: &MatchInfo) {
        if self.phase != Phase::Waiting {
            return;
        }
        let Ok(rate) = info.tick_rate() else { return };
        let Ok(schedule) = dotaoss_core::rules::MatchSchedule::new(&info.rules, rate) else {
            return;
        };
        self.phase = Phase::Running(schedule);
        self.write_header(Some((info, rate, schedule)));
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
                fixed_respawn_ticks: info
                    .rules
                    .fixed_respawn_ticks
                    .map(dotaoss_proto::Ticks::count),
                respawn_where_fell: info.rules.respawn_where_fell,
                use_hero_starts: info.rules.use_hero_starts,
                needs_cheats: info.rules.needs_cheats,
            }),
            false,
        );
        self.out.push(&MetaRecord::Origin(self.origin), false);
        let pending_draft = std::mem::take(&mut self.pending_draft);
        for record in pending_draft {
            self.out.push(&record, false);
        }
        for slot in 0..dotaoss_proto::limits::MAX_SEATS {
            if let Some(identity) = self.pending_identities[slot].take() {
                self.record_identity(identity);
            }
            if let Some(tick) = self.pending_leaves[slot].take() {
                self.leave(tick, slot as u8);
            }
        }
    }

    /// An atomic per-tick view and its events.
    pub fn spectate(&mut self, tick: Tick, view: &WorldView, events: &[EventKind]) {
        self.view(view);
        self.events(tick, events);
    }

    /// The whole-map view of a tick.
    pub fn view(&mut self, view: &WorldView) {
        let Phase::Running(schedule) = self.phase else {
            return;
        };
        for skipped in &view.skipped_ticks {
            self.events(skipped.tick, &skipped.events);
        }
        if view.tick > self.tick {
            self.close_minute();
        }
        self.tick = view.tick;
        if self.seats.is_empty() {
            self.seat_up(view);
        }
        for player in &view.players {
            if let (Some(unit), Some(at)) = (player.unit, self.seat_of(player.slot)) {
                if self.bodies.contains_key(&unit) || self.bodies.len() < MAX_TRACKED {
                    self.bodies.insert(unit, at);
                }
                if self.owners.contains_key(&unit) || self.owners.len() < MAX_TRACKED {
                    self.owners.insert(unit, at);
                }
                if self.heroes.contains_key(&unit) || self.heroes.len() < MAX_TRACKED {
                    self.heroes.insert(unit, player.team);
                }
                self.mark_healable(unit);
            }
        }
        for unit in &view.units {
            if let Some(owner) = unit.owner.and_then(|slot| self.seat_of(slot))
                && (self.owners.contains_key(&unit.id) || self.owners.len() < MAX_TRACKED)
            {
                self.owners.insert(unit.id, owner);
            }
            if counts_as_hero_when_healed(unit, &view.players) {
                self.mark_healable(unit.id);
            }
            if unit.kind == UnitKind::Hero {
                if is_illusion(unit) {
                    self.heroes.remove(&unit.id);
                } else if self.heroes.len() < MAX_TRACKED {
                    self.heroes.entry(unit.id).or_insert(unit.team);
                }
            } else if dotaoss_core::kind_def(unit.kind).structure
                && self.structures.len() < MAX_TRACKED
            {
                self.structures
                    .entry(unit.id)
                    .or_insert((unit.kind, unit.team));
            }
        }
        for at in 0..self.seats.len() {
            if let Some(player) = view
                .players
                .iter()
                .find(|p| p.slot.index() == self.seats[at].slot)
            {
                self.hold(view, player, at);
            }
        }
        let clock = view.game_time();
        if let Ok(elapsed) = u32::try_from(clock.since_horn()) {
            let minute = elapsed
                / schedule
                    .tick_rate()
                    .ticks(dotaoss_core::rules::MINUTE)
                    .count();
            self.pending_minute = Some(minute.min(MAX_MINUTES));
        }
    }

    #[cfg(any(
        feature = "reader",
        all(feature = "writer", not(target_arch = "wasm32"))
    ))]
    pub(crate) fn keyframe(&mut self, tick: u32, offset: u64) {
        if self.running() {
            self.out.push(&MetaRecord::Keyframe { tick, offset }, false);
        }
    }

    #[cfg(all(feature = "writer", not(target_arch = "wasm32")))]
    pub(crate) fn dota_highlight(&mut self, tick: u32, demo_tick: u32) {
        if self.running() && self.origin == Origin::DotaDem {
            self.out
                .push(&MetaRecord::DotaHighlight { tick, demo_tick }, false);
        }
    }

    #[cfg(all(feature = "writer", not(target_arch = "wasm32")))]
    pub(crate) fn dota_team_name(&mut self, team: u8, name: String) {
        if self.running()
            && self.origin == Origin::DotaDem
            && team < 2
            && !name.is_empty()
            && name.len() <= record::MAX_TEAM_NAME_BYTES
        {
            self.out
                .push(&MetaRecord::DotaTeamName { team, name }, false);
        }
    }

    #[cfg(all(feature = "writer", not(target_arch = "wasm32")))]
    pub(crate) fn dota_showcase(&mut self, showcase: record::DotaShowcase) {
        if self.running()
            && self.origin == Origin::DotaDem
            && showcase.end_demo_tick > showcase.start_demo_tick
        {
            self.out.push(&MetaRecord::DotaShowcase(showcase), false);
        }
    }

    #[cfg(all(feature = "writer", not(target_arch = "wasm32")))]
    pub(crate) fn dota_showcase_wearable(
        &mut self,
        slot: u8,
        equip_slot: u32,
        item_def: u32,
        style: Option<u32>,
    ) {
        if self.running() && self.origin == Origin::DotaDem {
            self.out.push(
                &MetaRecord::DotaShowcaseWearable {
                    slot,
                    equip_slot,
                    item_def,
                    style,
                },
                false,
            );
        }
    }

    // Snapshot records precede their same-tick event batches.
    fn close_minute(&mut self) {
        if let Some(minute) = self.pending_minute.take() {
            while self.next_minute <= minute {
                self.sample(false);
                self.next_minute += 1;
            }
        }
    }

    fn seat_of(&self, slot: SlotId) -> Option<usize> {
        self.seats.iter().position(|s| s.slot == slot.index())
    }

    /// The seats and the buildings of the first view.
    fn seat_up(&mut self, view: &WorldView) {
        for player in &view.players {
            let Some(team) = side(player.team) else {
                continue;
            };
            let slot = player.slot.index();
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
            if dotaoss_core::kind_def(unit.kind).structure && self.structures.len() < MAX_TRACKED {
                self.structures.insert(unit.id, (unit.kind, unit.team));
            }
        }
    }

    /// What a seat holds in this view, kept for the next sample.
    fn hold(&mut self, view: &WorldView, player: &PlayerView, at: usize) {
        let tally = self.tallies[at];
        let (last_hits, denies) = player
            .creep_score()
            .map_or((0, 0), |c| (c.last_hits, c.denies));
        let items = carried(view, player);
        let held = &mut self.seats[at];
        held.stats.clear();
        held.stats.extend([
            (stat::GOLD, i64::from(player.gold().unwrap_or(0))),
            (stat::XP, i64::from(player.xp())),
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
        if let Some(worth) = player.current_net_worth() {
            held.stats.push((stat::NET_WORTH, i64::from(worth)));
        }
        held.items = items;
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
                tick: self.tick.index(),
                slot: held.slot,
                stats: held.stats.clone(),
            };
            self.out.push(&record, closing);
        }
    }

    /// A batch of events.
    fn events(&mut self, tick: Tick, events: &[EventKind]) {
        if !self.running() {
            return;
        }
        if tick > self.tick {
            self.close_minute();
        }
        for event in events {
            self.event(tick.index(), event, events);
        }
    }

    fn event(&mut self, tick: u32, event: &EventKind, batch: &[EventKind]) {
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
                credited_hero,
                ..
            } => {
                let bounty = batch
                    .iter()
                    .find_map(|ev| match *ev {
                        EventKind::Paid {
                            payment:
                                Payment::Gold {
                                    amount,
                                    why: GoldWhy::KillBounty,
                                    ..
                                },
                            from: Some(victim),
                            ..
                        } if victim == *unit => Some(amount),
                        _ => None,
                    })
                    .unwrap_or(0);
                self.death(
                    tick,
                    *unit,
                    credited_hero.as_deref().copied().or(*killer),
                    bounty,
                );
            }
            EventKind::ItemBought { slot, item } => {
                self.out.push(
                    &MetaRecord::Purchase {
                        tick,
                        slot: slot.index(),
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
                    self.out.push(
                        &MetaRecord::Structure {
                            tick,
                            kind: *kind as u8,
                            team,
                            lane: *lane,
                            tier: *tier,
                            ranged: *ranged,
                        },
                        false,
                    );
                }
            }
            _ => {}
        }
    }

    fn damage(&mut self, source: EntityId, target: EntityId, amount: i32) {
        let Some(&from) = self.owners.get(&source) else {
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

    fn mark_healable(&mut self, unit: EntityId) {
        if self.healable.len() < MAX_TRACKED {
            self.healable.insert(unit);
        }
    }

    /// The scoreboard credits a seat with what its units restore to a hero body other than the
    /// restoring unit itself, whichever seat or side the recipient is on. A bear, a clone, an
    /// illusion or a ward counts as another body even when the recipient is its owner's hero.
    fn heal(&mut self, source: EntityId, target: EntityId, amount: i32) {
        if source != target
            && amount > 0
            && self.healable.contains(&target)
            && let Some(&from) = self.owners.get(&source)
        {
            self.tallies[from].healing += i64::from(amount);
        }
    }

    fn death(&mut self, tick: u32, unit: EntityId, killer: Option<EntityId>, gold: i32) {
        let victim = match self.bodies.get(&unit) {
            Some(&at) => Who::Hero(self.seats[at].slot),
            None if self.heroes.contains_key(&unit) => Who::Other,
            None => return,
        };
        let killer = killer.map(|k| {
            self.owners
                .get(&k)
                .map_or(Who::Other, |&at| Who::Hero(self.seats[at].slot))
        });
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
        self.close_minute();
        if let Some(stats) = stats {
            for left in &stats.leaves {
                self.leave(left.tick, left.slot.index());
            }
        }
        self.phase = Phase::Ended;
        if let Some(stats) = stats {
            for earned in &stats.slots {
                if let Some(at) = self.seat_of(earned.slot) {
                    self.tallies[at].hero_damage = i64::from(earned.hero_damage);
                    self.tallies[at].structure_damage = i64::from(earned.structure_damage);
                    let held = &mut self.seats[at];
                    for (id, value) in [
                        (stat::KILLS, i64::from(earned.kills)),
                        (stat::DEATHS, i64::from(earned.deaths)),
                        (stat::ASSISTS, i64::from(earned.assists)),
                        (stat::LAST_HITS, i64::from(earned.last_hits)),
                        (stat::DENIES, i64::from(earned.denies)),
                    ] {
                        if let Some(entry) = held.stats.iter_mut().find(|(s, _)| *s == id) {
                            entry.1 = value;
                        }
                    }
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
                tick: self.tick.index(),
                slot: held.slot,
                items: held.items.clone(),
            };
            self.out.push(&record, true);
        }
        if let Some(winner) = winner {
            self.out.push(
                &MetaRecord::End {
                    tick: self.tick.index(),
                    winner: side(winner),
                },
                true,
            );
        }
    }

    /// The file. A match that was not decided is ended without an `End` record.
    pub fn finish(mut self) -> Vec<u8> {
        if self.phase == Phase::Waiting {
            self.write_header(None);
            self.out.push(&MetaRecord::Origin(self.origin), false);
        } else {
            self.conclude(None, None);
        }
        self.out.into_bytes()
    }
}

impl From<&dotaoss_proto::SeatIdentity> for SeatIdentity {
    fn from(identity: &dotaoss_proto::SeatIdentity) -> SeatIdentity {
        SeatIdentity {
            slot: record::SlotId(identity.slot.index()),
            name: identity.name.clone(),
            bot: identity.bot,
            version: identity.version.clone(),
        }
    }
}

/// Whether Source's terminal healing ledger takes a restoration of this unit as healing a hero:
/// its combat log flags hero bodies and the Spirit Bear (the hero-like creep a Lone Druid seat
/// commands) as heroes. Other hero-like creeps (familiars, golems, brewlings) are unproven and
/// stay out.
fn counts_as_hero_when_healed(unit: &dotaoss_proto::UnitView, players: &[PlayerView]) -> bool {
    match unit.kind {
        UnitKind::Hero => true,
        UnitKind::CreepHero => players.iter().any(|player| {
            Some(player.slot) == unit.owner && player.hero == dotaoss_proto::HeroId::LONE_DRUID
        }),
        _ => false,
    }
}

fn is_illusion(unit: &dotaoss_proto::UnitView) -> bool {
    unit.effects.iter().any(|e| {
        matches!(
            e.id,
            dotaoss_proto::EffectId::ILLUSION | dotaoss_proto::EffectId::REFLECTION_ILLUSION
        )
    })
}

/// What a seat's hero held in this view, in fixed slot order fitting within `MetaRecord::Inventory`
/// (max 32 slots):
/// - `0..9`: hero inventory (6) + backpack (3)
/// - `9`: hero town portal scroll
/// - `10..16`: home stash (6)
/// - `16..25`: courier bag (9)
/// - `25..27`: neutral artifact & enchantment (2)
fn carried(view: &WorldView, player: &PlayerView) -> Vec<Option<u16>> {
    use dotaoss_proto::limits::{COURIER_ITEM_SLOTS, HERO_ITEM_SLOTS, STASH_SLOTS};

    let (bag, town_portal, neutral) = if let Some(unit) = player.unit.and_then(|id| view.unit(id)) {
        (
            unit.items.as_slice(),
            unit.town_portal.as_ref(),
            unit.neutral,
        )
    } else if let Some(kit) = player.kit() {
        (kit.items.as_slice(), kit.town_portal.as_ref(), kit.neutral)
    } else {
        (&[][..], None, None)
    };
    let stash = player.stash().unwrap_or(&[]);
    let courier = view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Courier && u.owner == Some(player.slot))
        .map(|u| u.items.as_slice())
        .or(player.courier_bag())
        .unwrap_or(&[]);

    let mut out = Vec::with_capacity(HERO_ITEM_SLOTS + 1 + STASH_SLOTS + COURIER_ITEM_SLOTS + 2);
    let push_fixed = |out: &mut Vec<Option<u16>>, slice: &[Option<dotaoss_proto::ItemView>], n| {
        for idx in 0..n {
            out.push(
                slice
                    .get(idx)
                    .and_then(|slot| slot.as_ref())
                    .map(|i| i.id.0),
            );
        }
    };
    push_fixed(&mut out, bag, HERO_ITEM_SLOTS);
    out.push(town_portal.map(|i| i.id.0));
    push_fixed(&mut out, stash, STASH_SLOTS);
    push_fixed(&mut out, courier, COURIER_ITEM_SLOTS);
    out.push(neutral.and_then(|slot| slot.artifact).map(|id| id.0));
    out.push(
        neutral
            .and_then(|slot| slot.enchantment)
            .map(|ench| ench.item.0),
    );
    out
}

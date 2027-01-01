//! Events reported by Source user messages and by transitions in replicated state.

#[cfg(feature = "viewer")]
use super::item_procs::ItemProcs;
use super::*;
use dotadem::kinds::overhead_alerts;
use dotadem::message::dota::{ChatEvent, ChatEventType, OverheadEvent, TrackingProjectile};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Announcement {
    HeroKilled {
        victim: i32,
        credited: i32,
    },
    RuneDenied {
        player: i32,
        kind: RuneKind,
        time: Option<u32>,
    },
    Wisdom {
        player: i32,
        xp: i32,
    },
    RoshanKilled(Option<Team>),
    RoshanRoar(Team),
    BannerPlanted(Option<Team>),
    AegisTaken(i32),
    AegisDenied(Option<i32>),
}

impl Announcement {
    fn read(chat: &ChatEvent) -> Option<Self> {
        let player = chat.playerid_1;
        let player_team = || {
            player
                .and_then(team_from_dota)
                .filter(|&side| side != Team::Neutral)
        };
        Some(match chat.event_type? {
            ChatEventType::HERO_KILL => Self::HeroKilled {
                victim: player?,
                credited: chat.playerid_2.filter(|&pid| pid >= 0)?,
            },
            ChatEventType::RUNE_DENY => Self::RuneDenied {
                player: player?,
                kind: rune_from_dota(i32::try_from(chat.value?).ok()?)?,
                time: chat.time.filter(|time| time.is_finite()).map(f32::to_bits),
            },
            ChatEventType::RUNE_PICKUP if chat.value == Some(8) => Self::Wisdom {
                player: player?,
                xp: chat
                    .value2
                    .filter(|&xp| xp > 0 && Some(xp) == chat.value3)
                    .and_then(|xp| i32::try_from(xp).ok())?,
            },
            ChatEventType::ROSHAN_KILL => Self::RoshanKilled(player_team()),
            ChatEventType::ROSHAN_ROAR => Self::RoshanRoar(player_team()?),
            // For this announcement the first player field carries the planting team.
            ChatEventType::BANNER_PLANTED => Self::BannerPlanted(player_team()),
            ChatEventType::AEGIS | ChatEventType::AEGIS_STOLEN => Self::AegisTaken(player?),
            ChatEventType::DENIED_AEGIS => Self::AegisDenied(player.filter(|&pid| pid >= 0)),
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct AttackLaunch {
    attacker: Handle,
    target: Option<Handle>,
    tick: Option<u32>,
}

impl AttackLaunch {
    fn read(message: &TrackingProjectile<'_>) -> Option<Self> {
        let (attack, source, target, tick) = match message {
            TrackingProjectile::Entity(p) => (p.is_attack, p.source, p.target, p.launch_tick),
            TrackingProjectile::Location(p) => (p.is_attack, p.source, p.target, p.launch_tick),
        };
        let handle = |raw: Option<u32>| Some(Handle::from_raw(raw?)).filter(|h| h.is_valid());
        (attack == Some(true)).then_some(())?;
        Some(Self {
            attacker: handle(source)?,
            target: handle(target),
            tick: tick.and_then(|n| u32::try_from(n).ok()).filter(|&n| n > 0),
        })
    }
}

struct MissAlert {
    index: u32,
    handle: Option<Handle>,
}

const TEAM_CACHE_GEN_CAP: usize = 4_096;

/// Two-generation bounded cache of entity handle -> last observed [`Team`].
/// Rotating generations keeps recently deleted casters available without wiping the
/// entire cache at once or exceeding `2 * TEAM_CACHE_GEN_CAP` entries.
#[derive(Default)]
pub(super) struct BoundedTeamCache {
    current: FxHashMap<u32, Team>,
    previous: FxHashMap<u32, Team>,
}

impl BoundedTeamCache {
    pub(super) fn insert(&mut self, handle: u32, team: Team) {
        if self.current.len() >= TEAM_CACHE_GEN_CAP && !self.current.contains_key(&handle) {
            self.previous = std::mem::take(&mut self.current);
        }
        self.current.insert(handle, team);
    }

    pub(super) fn get(&self, handle: &u32) -> Option<&Team> {
        self.current
            .get(handle)
            .or_else(|| self.previous.get(handle))
    }
}

#[cfg(feature = "viewer")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HasteClass {
    None,
    Always,
    ItemTimed(u32),
    CourierOnly,
    CourierFountain,
    Hightail,
    BattleTrance,
    PrimalBeastTrample,
    Exorcism,
    WispOvercharge,
}

#[derive(Default)]
pub(super) struct TickPassMemory {
    /// Previously visible planted `CDOTA_TempTree` handles -> positions, bounded by `MAX_PLANTED_TREES`.
    pub(super) prev_planted_trees: BTreeMap<u32, Vec2>,
    /// First-seen spawn tick per live Bounty Rune entity handle, bounded by `MAX_SNAPSHOT_RUNES`.
    pub(super) bounty_rune_spawn_tick: BTreeMap<u32, u32>,
    /// Non-illusion heroes actively channeling an objective capture on the prior tick.
    pub(super) prev_capture_channelers: Vec<(EntityId, Team, Vec2, UnitKind)>,
    /// Standing barracks count per side `[Radiant, Dire]` from the previous tick.
    pub(super) prev_standing_barracks: [u8; 2],
    /// Last observed team per entity handle (for lingering debuffs from deleted casters), bounded.
    pub(super) handle_team_cache: BoundedTeamCache,
    /// Per-`modifier_class` cached haste classification, bounded.
    #[cfg(feature = "viewer")]
    pub(super) haste_class_cache: std::cell::RefCell<Vec<Option<HasteClass>>>,
}

#[derive(Default)]
pub(super) struct SourceEvents {
    announcements: Vec<Announcement>,
    launches: Vec<AttackLaunch>,
    misses: Vec<MissAlert>,
    #[cfg(feature = "viewer")]
    pub(super) item_procs: ItemProcs,
    prev_runes: Vec<RuneView>,
    removed_runes: Vec<(u32, RuneView)>,
    wisdom: [WisdomClaim; dotaoss_proto::game_limits::MAX_SEATS],
    roshan_killer: Option<Team>,
    gates: GateChannels,
    banners: BannerPlacements,
    public_loot: GroundPickups,
    pub(super) tick_memory: TickPassMemory,
    aegis_taken: BTreeMap<SlotId, u32>,
}

impl SourceEvents {
    pub(super) fn clear_pending(&mut self) {
        self.announcements.clear();
        self.launches.clear();
        self.misses.clear();
        #[cfg(feature = "viewer")]
        self.item_procs.clear_pending();
    }

    pub(super) fn chat(&mut self, chat: &ChatEvent) {
        if self.announcements.len() < MAX_EVENTS_PER_BATCH
            && let Some(fact) = Announcement::read(chat)
        {
            self.announcements.push(fact);
        }
    }

    /// The players whose heroes this batch announces as killed, each with the player who is credited.
    pub(super) fn hero_kills(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.announcements
            .iter()
            .filter_map(|notice| match *notice {
                Announcement::HeroKilled { victim, credited } => Some((victim, credited)),
                _ => None,
            })
    }

    pub(super) fn attack(&mut self, message: &TrackingProjectile<'_>) {
        if self.launches.len() < MAX_EVENTS_PER_BATCH
            && let Some(launch) = AttackLaunch::read(message)
        {
            self.launches.push(launch);
        }
    }

    pub(super) fn miss(&mut self, message: &OverheadEvent, entities: Option<&Entities>) {
        if self.misses.len() < MAX_EVENTS_PER_BATCH
            && message.message_type.is_some_and(|kind| {
                matches!(
                    kind.0,
                    overhead_alerts::MISS | overhead_alerts::EVADE | overhead_alerts::FORCE_MISS
                )
            })
            && let Some(index) = message.target_entindex.and_then(|n| u32::try_from(n).ok())
        {
            self.misses.push(MissAlert {
                index,
                handle: entities.and_then(|es| es.get(index)).map(Entity::handle),
            });
        }
    }
}

impl Converter {
    pub(super) fn project_source_events(
        &mut self,
        server_tick: u32,
        now_secs: f32,
        entities: &Entities,
        tables: &StringTables,
        view: &mut WorldView,
        events: &mut Vec<EventKind>,
    ) {
        let state = &mut self.source_events;
        let resolve = |handle| replay_entity_id(handle, &self.slot_serial, &self.slot_generation);
        let mut misses_by_target = FxHashMap::<EntityId, usize>::default();
        if !state.misses.is_empty() {
            for event in events.iter() {
                if let EventKind::Missed { target, .. } = event {
                    *misses_by_target.entry(*target).or_default() += 1;
                }
            }
        }
        for MissAlert { index, handle } in state.misses.drain(..) {
            // The overhead recipient and player fields describe who saw the popup. Only its
            // display entity gives a unit handle, so leave the attacker unspecified.
            if let Some(target) = handle
                .or_else(|| entities.get(index).map(Entity::handle))
                .and_then(resolve)
            {
                // An evade can arrive both as a combat log row and as an overhead alert.
                if let Some(reported) = misses_by_target.get_mut(&target)
                    && *reported > 0
                {
                    *reported -= 1;
                    continue;
                }
                events.push(EventKind::Missed {
                    source: None,
                    target,
                });
            }
        }
        let mut emitted = BTreeSet::new();
        for launch in state.launches.drain(..) {
            if !emitted.insert(launch) {
                continue;
            }
            let Some(attacker) = resolve(launch.attacker).filter(|id| view.unit(*id).is_some())
            else {
                continue;
            };
            let target = launch
                .target
                .and_then(resolve)
                .filter(|id| view.unit(*id).is_some() || view.loot.iter().any(|l| l.id == *id));
            let event = EventKind::AttackLaunched { attacker, target };
            let vt = view.tick.index();
            let release = launch
                .tick
                .and_then(|tick| server_tick.checked_sub(tick))
                .and_then(|back| vt.checked_sub(back))
                .filter(|&tick| {
                    tick < vt && self.last_emitted_tick.is_some_and(|prev| tick > prev)
                });
            add_at_sample(view, events, release, event);
        }
        state
            .gates
            .step(view, entities, tables, &self.modifiers, now_secs, events);
        self.project_objective_chats(entities, view, events);
    }

    fn project_objective_chats(
        &mut self,
        entities: &Entities,
        view: &WorldView,
        events: &mut Vec<EventKind>,
    ) {
        let state = &mut self.source_events;
        let vt = view.tick.index();
        let hero_position = |p: &PlayerView| {
            let id = p.unit?;
            let at = view.unit(id).map(|body| body.pos).or_else(|| {
                let body = entities.get(id.index())?;
                let index = id.index() as usize;
                if self.slot_serial.get(index).copied().flatten() != Some(body.handle().serial())
                    || self.slot_generation.get(index).copied() != Some(id.generation())
                {
                    return None;
                }
                self.layouts
                    .get(&body.class_id())?
                    .pos
                    .read_vec2(entities, body)
            })?;
            Some((id, at))
        };
        for seat in &self.active_seats {
            let Some(player) = view.player(seat.slot) else {
                continue;
            };
            let data = if seat.team == Team::Radiant {
                &self.radiant_data
            } else {
                &self.dire_data
            };
            let count = data
                .handle
                .and_then(|h| entities.by_handle(h))
                .and_then(|e| read_i32(e, data.wisdom_shrines_taken[seat.team_slot].as_ref()));
            let mut claimants = Vec::new();
            if let Some(primary) = hero_position(player) {
                claimants.push(primary);
            }
            for body in view.units.iter().filter(|body| {
                body.owner == Some(seat.slot)
                    && body.kind == UnitKind::Hero
                    && !body.is_illusion
                    && Some(body.id) != player.unit
            }) {
                if claimants.len() >= WisdomClaim::MAX_HERO_BODIES {
                    break;
                }
                claimants.push((body.id, body.pos));
            }
            state.wisdom[usize::from(seat.slot.index())].sample(view, &claimants, count);
        }
        state.banners.observe(view);
        state
            .removed_runes
            .retain(|(at, _)| vt.saturating_sub(*at) <= BROADCAST_TICKS);
        state.removed_runes.extend(
            state
                .prev_runes
                .iter()
                .filter(|rune| view.runes.binary_search_by_key(&rune.id, |r| r.id).is_err())
                .map(|rune| (vt, *rune)),
        );
        let slot = |pid| self.player_id_to_slot.get(&pid).copied();
        let player = |pid| view.player(slot(pid)?);
        let mut denied_runes = rustc_hash::FxHashSet::default();
        for notice in state.announcements.drain(..) {
            match notice {
                Announcement::RuneDenied {
                    player: pid,
                    kind,
                    time,
                } => {
                    if let Some(p) = player(pid)
                        && let Some(primary) = p.unit
                        && denied_runes.insert((primary, kind, time))
                    {
                        let mut live_deniers: Vec<(EntityId, Vec2)> = Vec::new();
                        if let Some(body) = view.unit(primary) {
                            live_deniers.push((body.id, body.pos));
                        }
                        for body in view.units.iter().filter(|body| {
                            body.id != primary
                                && body.owner == Some(p.slot)
                                && !matches!(
                                    body.kind,
                                    UnitKind::Courier
                                        | UnitKind::Ward
                                        | UnitKind::Banner
                                        | UnitKind::Shrine
                                        | UnitKind::TwinGate
                                )
                        }) {
                            live_deniers.push((body.id, body.pos));
                        }
                        let origins = hero_position(p)
                            .map(|(_, at)| at)
                            .into_iter()
                            .chain(live_deniers.iter().map(|&(_, at)| at));
                        if let Some(at) = rune_denial_site(kind, origins, &mut state.removed_runes)
                        {
                            let denier = live_deniers
                                .iter()
                                .min_by_key(|&&(id, pos)| (dist_sq_vec2(pos, at), id != primary))
                                .map_or(primary, |&(id, _)| id);
                            events.push(EventKind::RuneDenied {
                                unit: denier,
                                kind,
                                at,
                                team: p.team,
                            });
                        }
                    }
                }
                Announcement::Wisdom { player: pid, xp } => {
                    if let Some(p) = player(pid) {
                        state.wisdom[usize::from(p.slot.index())].chat = Some((vt, xp));
                    }
                }
                // Read by `project_combat_entries`, with the deaths it belongs to.
                Announcement::HeroKilled { .. } => {}
                Announcement::RoshanKilled(side) => state.roshan_killer = side,
                Announcement::RoshanRoar(team) if state.roshan_killer == Some(team) => {
                    events.push(EventKind::BossRoared {
                        objective: ObjectiveKind::Roshan,
                        team,
                    });
                }
                Announcement::RoshanRoar(_) => {}
                Announcement::BannerPlanted(team) => {
                    state.banners.chats.push((team, vt));
                }
                Announcement::AegisTaken(pid) => {
                    if let Some(p) = player(pid) {
                        events.push(EventKind::ItemTaken {
                            item: ItemId::AEGIS,
                            by: p.slot,
                            team: p.team,
                        });
                    }
                }
                Announcement::AegisDenied(pid) => {
                    let denier = pid.and_then(player);
                    events.push(EventKind::ItemDestroyed {
                        item: ItemId::AEGIS,
                        by: denier.map(|p| p.slot),
                        team: denier.map_or(Team::Neutral, |p| p.team),
                    });
                }
            }
        }
        for p in &view.players {
            if let Some(event) = state.wisdom[usize::from(p.slot.index())].take_event(vt, p.team) {
                events.push(event);
            }
        }
        state.banners.emit(vt, events);
        state.prev_runes.clone_from(&view.runes);
        state
            .aegis_taken
            .retain(|_, at| vt.saturating_sub(*at) <= 5);
        events.retain(|event| {
            if let EventKind::ItemTaken {
                item: ItemId::AEGIS,
                by,
                ..
            } = event
            {
                state.aegis_taken.insert(*by, vt).is_none()
            } else {
                true
            }
        });
    }

    pub(super) fn diff_public_ground(
        &mut self,
        tick: u32,
        current: BTreeMap<Handle, ItemId>,
        entities: &Entities,
        events: &mut Vec<EventKind>,
    ) {
        self.source_events
            .public_loot
            .record_disappeared(tick, current);
        if !self.source_events.public_loot.has_pending() {
            return;
        }
        let mut holders: FxHashMap<Handle, (SlotId, Team)> = FxHashMap::default();
        for seat in &self.active_seats {
            let Some(hero) = seat
                .hero_handle
                .and_then(|h| entities.by_handle(h))
                .filter(|e| e.is_active())
            else {
                continue;
            };
            let Some(layout) = self.layouts.get(&hero.class_id()) else {
                continue;
            };
            for path in layout.items.iter().take(dotaoss_core::BAG_SLOTS).flatten() {
                if let Some(handle) = hero.handle_at(path) {
                    holders.insert(handle, (seat.slot, seat.team));
                }
            }
        }
        for entity in entities.iter().filter(|e| e.is_active()) {
            let Some(layout) = self.layouts.get(&entity.class_id()) else {
                continue;
            };
            if layout.items.is_empty()
                || read_bool(entity, layout.is_phantom.as_ref()) == Some(true)
            {
                continue;
            }
            let Some(owner) = self.owner_seat_for_bag_carrier(entity, layout) else {
                continue;
            };
            for path in layout.items.iter().take(dotaoss_core::BAG_SLOTS).flatten() {
                if let Some(handle) = entity.handle_at(path) {
                    holders.entry(handle).or_insert(owner);
                }
            }
        }
        self.source_events.public_loot.resolve_pending(
            tick,
            |handle| holders.get(&handle).copied(),
            events,
        );
    }

    fn owner_seat_for_bag_carrier(
        &self,
        entity: &Entity,
        layout: &UnitClassLayout,
    ) -> Option<(SlotId, Team)> {
        if let Some(seat) = self
            .active_seats
            .iter()
            .find(|s| s.hero_handle == Some(entity.handle()))
        {
            return Some((seat.slot, seat.team));
        }
        let by_owner_handle = layout
            .owner_entity
            .as_ref()
            .and_then(|p| entity.handle_at(p))
            .or_else(|| layout.owner_npc.as_ref().and_then(|p| entity.handle_at(p)))
            .and_then(|owner_h| {
                self.active_seats
                    .iter()
                    .find(|s| s.hero_handle == Some(owner_h))
                    .map(|s| (s.slot, s.team))
            });
        if by_owner_handle.is_some() {
            return by_owner_handle;
        }
        let pid = read_player_id(entity, layout.hero_player_id.as_ref())
            .or_else(|| read_player_id(entity, layout.player_owner.as_ref()))?;
        let slot = *self.player_id_to_slot.get(&pid)?;
        self.active_seats
            .iter()
            .find(|s| s.slot == slot)
            .map(|s| (s.slot, s.team))
    }
}

pub(super) fn add_at_sample(
    view: &mut WorldView,
    events: &mut Vec<EventKind>,
    tick: Option<u32>,
    event: EventKind,
) {
    if let Some(tick) = tick {
        let skipped = &mut view.skipped_ticks;
        let tick = Tick::new(tick);
        match skipped.binary_search_by_key(&tick, |step| step.tick) {
            Ok(index) if skipped[index].events.len() < MAX_EVENTS_PER_BATCH => {
                skipped[index].events.push(event);
                return;
            }
            Err(index) if skipped.len() < dotaoss_proto::MAX_SKIPPED_TICKS => {
                skipped.insert(
                    index,
                    SkippedTick {
                        tick,
                        events: vec![event],
                    },
                );
                return;
            }
            _ => {}
        }
    }
    events.push(event);
}

fn rune_denial_site(
    kind: RuneKind,
    origins: impl Iterator<Item = Vec2> + Clone,
    removed: &mut Vec<(u32, RuneView)>,
) -> Option<Vec2> {
    let distance = |pos| origins.clone().map(|at| dist_sq_vec2(pos, at)).min();
    let same_kind = removed
        .iter()
        .enumerate()
        .filter(|(_, (_, rune))| rune.kind == kind);
    // A removal in the denial's sample is stronger evidence than a closer
    // rune that disappeared in an earlier sample, possibly from a pickup.
    let latest = same_kind.clone().map(|(_, (tick, _))| *tick).max();
    let mut candidates = same_kind.filter(|(_, (tick, _))| Some(*tick) == latest);
    if let Some(first) = candidates.next() {
        let index = if let Some(second) = candidates.next() {
            let nearest = candidates
                .chain([first, second])
                .filter_map(|(i, (_, rune))| Some((distance(rune.pos)?, rune.id, i)))
                .min();
            nearest?.2
        } else {
            first.0
        };
        return Some(removed.swap_remove(index).1.pos);
    }
    // The chat has no position. Match it to the nearest compatible spawn when the rune
    // was already removed by the time of the announcement.
    dotaoss_core::DOTA_RUNE_SPOTS
        .iter()
        .filter(|spot| kind == RuneKind::Bounty || spot.kind == dotaoss_core::RuneSpotKind::River)
        .filter_map(|spot| Some((distance(spot.at)?, spot.at)))
        .min()
        .map(|(_, at)| at)
}

fn nearby_shrine(view: &WorldView, hero: Vec2) -> Option<EntityId> {
    // The two replicated Source coordinates each pass through a signed f32
    // cell-plus-offset sum. Allow at most the resulting world-position error.
    let radius = Fixed::from_int(dotaoss_core::SHRINE_RADIUS) + Fixed::from_ratio(1, 512);
    let mut shrines = view
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Shrine && hero.within(u.pos, radius));
    let shrine = shrines.next()?;
    shrines.next().is_none().then_some(shrine.id)
}

#[derive(Default)]
struct WisdomClaim {
    count: Option<i32>,
    previous: Vec<(u32, EntityId, Vec2)>,
    award: Option<(u32, EntityId, EntityId)>,
    chat: Option<(u32, i32)>,
}

impl WisdomClaim {
    const MAX_HERO_BODIES: usize = 8;

    fn sample(&mut self, view: &WorldView, heroes: &[(EntityId, Vec2)], count: Option<i32>) {
        let vt = view.tick.index();
        let current: Vec<(u32, EntityId, Vec2)> = heroes
            .iter()
            .take(Self::MAX_HERO_BODIES)
            .map(|&(id, at)| (vt, id, at))
            .collect();
        let previous = std::mem::replace(&mut self.previous, current.clone());
        let old_count = std::mem::replace(&mut self.count, count);
        if !old_count
            .and_then(|n| n.checked_add(1))
            .is_some_and(|n| Some(n) == count)
        {
            return;
        }
        let within_sample = |t| vt.saturating_sub(t) <= BROADCAST_TICKS;
        self.award = current
            .into_iter()
            .chain(previous.into_iter().filter(|(tick, id, _)| {
                within_sample(*tick)
                    && (heroes.is_empty() || heroes.iter().any(|(cur_id, _)| cur_id == id))
            }))
            .find_map(|(_, id, at)| Some((vt, id, nearby_shrine(view, at)?)));
    }

    fn take_event(&mut self, tick: u32, team: Team) -> Option<EventKind> {
        let (gathered, by, unit) = self.award?;
        let (announced, xp) = self.chat?;
        if tick.saturating_sub(gathered.min(announced)) > BROADCAST_TICKS {
            return None;
        }
        self.award = None;
        self.chat = None;
        Some(EventKind::ShrineActivated {
            unit,
            team,
            xp,
            by: Some(by),
        })
    }
}

#[derive(Default)]
struct GroundPickups {
    ground: BTreeMap<Handle, ItemId>,
    gone: BTreeMap<Handle, (u32, ItemId)>,
}

impl GroundPickups {
    fn record_disappeared(&mut self, tick: u32, current: BTreeMap<Handle, ItemId>) {
        for (handle, item) in std::mem::replace(&mut self.ground, current) {
            if !self.ground.contains_key(&handle)
                && self.gone.len() < MAX_EVENTS_PER_BATCH
                && dotaoss_core::item_def(item).is_some_and(|d| d.public_loot)
            {
                self.gone.insert(handle, (tick, item));
            }
        }
    }

    fn has_pending(&self) -> bool {
        !self.gone.is_empty()
    }

    fn resolve_pending(
        &mut self,
        tick: u32,
        carrier: impl Fn(Handle) -> Option<(SlotId, Team)>,
        events: &mut Vec<EventKind>,
    ) {
        self.gone.retain(|&handle, &mut (removed, item)| {
            if self.ground.contains_key(&handle) || tick.saturating_sub(removed) > 3 {
                false
            } else if let Some((by, team)) = carrier(handle) {
                events.push(EventKind::ItemTaken { item, by, team });
                false
            } else {
                true
            }
        });
    }

    #[cfg(test)]
    fn step(
        &mut self,
        tick: u32,
        current: BTreeMap<Handle, ItemId>,
        carrier: impl Fn(Handle) -> Option<(SlotId, Team)>,
        events: &mut Vec<EventKind>,
    ) {
        self.record_disappeared(tick, current);
        self.resolve_pending(tick, carrier, events);
    }
}

#[derive(Default)]
struct BannerPlacements {
    banners: Vec<EntityId>,
    births: Vec<(Team, Vec2, u32)>,
    chats: Vec<(Option<Team>, u32)>,
}

impl BannerPlacements {
    fn observe(&mut self, view: &WorldView) {
        let vt = view.tick.index();
        self.births
            .retain(|&(_, _, tick)| vt.saturating_sub(tick) <= 5);
        let mut announced = Vec::new();
        for banner in view.units.iter().filter(|u| u.kind == UnitKind::Banner) {
            if !self.banners.contains(&banner.id) {
                self.births.push((banner.team, banner.pos, vt));
            }
            announced.push(banner.id);
        }
        self.banners = announced;
    }

    fn emit(&mut self, tick: u32, events: &mut Vec<EventKind>) {
        let item = ItemId::ROSHANS_BANNER;
        if !dotaoss_core::item_def(item).is_some_and(|d| d.public_placement) {
            return;
        }
        self.chats.retain(|&(team, at)| {
            if tick.saturating_sub(at) > 5 {
                return false;
            }
            let matching = self
                .births
                .iter()
                .enumerate()
                .filter(|(_, (side, _, born))| {
                    team.is_none_or(|team| *side == team) && at.abs_diff(*born) <= 5
                })
                // The oldest compatible birth has the earliest expiry. Equal-tick
                // births use their positions as a stable tie breaker.
                .min_by_key(|(_, (_, pos, born))| (*born, *pos));
            if let Some((index, _)) = matching {
                let (team, at, _) = self.births.remove(index);
                events.push(EventKind::ItemPlaced { item, team, at });
                return false;
            }
            true
        });
    }
}

#[derive(Default)]
struct GateChannels {
    prev_tick: Option<u32>,
    active: Vec<GateChannel>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GateWarpKind {
    TwinGate,
    FiendsGate { channel_ticks: u32 },
}

struct GateChannel {
    actor: EntityId,
    at: Vec2,
    started: f32,
    ability: Handle,
    kind: GateWarpKind,
}

impl GateChannels {
    fn step(
        &mut self,
        view: &WorldView,
        entities: &Entities,
        tables: &StringTables,
        modifiers: &ModifierTracker,
        now: f32,
        events: &mut Vec<EventKind>,
    ) {
        let mut active = Vec::new();
        for body in view.units.iter().filter(|u| u.team != Team::Neutral) {
            let Some(parent) = entities.get(body.id.index()).map(Entity::handle) else {
                continue;
            };
            if let Some((modifier, ability, kind)) = modifiers
                .for_entity(parent.index(), parent.raw())
                .find_map(|m| {
                    let ability = Handle::from_raw(m.ability_handle?);
                    if m.caster_handle != Some(parent.raw()) || !m.creation_time.is_finite() {
                        return None;
                    }
                    let mod_name = modifiers.modifier_name(m, tables)?;
                    let ab_cls = entities.class_of(entities.by_handle(ability)?)?.name();
                    let kind = match (mod_name, ab_cls) {
                        ("modifier_twin_gate_warp_channel", "CDOTA_Ability_Twin_Gate_Portal_Warp") => {
                            GateWarpKind::TwinGate
                        }
                        (
                            "modifier_underlord_portal_warp_channel",
                            "CDOTA_Ability_AbyssalUnderlord_Portal_Warp",
                        ) => {
                            let portal_level =
                                dark_portal_level_for_team(view, body.team).unwrap_or(m.ability_level);
                            let idx = usize::try_from(portal_level.max(1) - 1).unwrap_or(0);
                            let channel_ticks = dotaoss_core::heroes::abyssal_underlord::data::ABYSSAL_UNDERLORD_DARK_PORTAL_V
                                .warp_channel_duration
                                .at(idx)
                                .secs()
                                .ticks();
                            GateWarpKind::FiendsGate { channel_ticks }
                        }
                        _ => return None,
                    };
                    Some((m, ability, kind))
                })
            {
                let kind = self
                    .active
                    .iter()
                    .find(|live| {
                        live.actor == body.id
                            && live.ability == ability
                            && live.started.to_bits() == modifier.creation_time.to_bits()
                    })
                    .map_or(kind, |live| live.kind);
                active.push(GateChannel {
                    actor: body.id,
                    at: body.pos,
                    started: modifier.creation_time,
                    ability,
                    kind,
                });
            }
        }
        let previous = std::mem::replace(&mut self.active, active);
        let vt = view.tick.index();
        let elapsed = self
            .prev_tick
            .replace(vt)
            .map_or(0, |tick| vt.saturating_sub(tick));
        for before in previous {
            // The same actor can immediately replace the outgoing channel with a new
            // channel at the exit. Match the actual modifier lifetime across snapshots.
            if self.active.iter().any(|live| {
                live.actor == before.actor
                    && live.ability == before.ability
                    && live.started.to_bits() == before.started.to_bits()
            }) {
                continue;
            }
            if let Some(event) = before.arrival(view, now, elapsed) {
                events.push(event);
            }
        }
    }
}

fn dark_portal_level_for_team(view: &WorldView, team: Team) -> Option<i32> {
    let from_live = view
        .units
        .iter()
        .filter(|u| u.team == team && !u.is_illusion)
        .find_map(|u| {
            u.abilities
                .iter()
                .chain(u.hidden_abilities())
                .find(|a| a.id == AbilityId::DARK_PORTAL)
                .and_then(|a| a.level)
                .filter(|&lvl| lvl > 0)
        });
    let level = from_live.or_else(|| {
        view.players
            .iter()
            .filter(|p| p.team == team)
            .find_map(|p| {
                p.kit()?
                    .abilities
                    .iter()
                    .find(|a| a.id == AbilityId::DARK_PORTAL)
                    .and_then(|a| a.level)
                    .filter(|&lvl| lvl > 0)
            })
    })?;
    Some(i32::from(level))
}

impl GateChannel {
    fn arrival(&self, view: &WorldView, now: f32, elapsed: u32) -> Option<EventKind> {
        let expected_ticks = match self.kind {
            GateWarpKind::TwinGate => dotaoss_core::WARP_CHANNEL_TICKS,
            GateWarpKind::FiendsGate { channel_ticks } => channel_ticks,
        };
        // One HLTV broadcast spans up to three simulation ticks.
        if !(1..=3).contains(&elapsed)
            || secs_to_ticks(crate::fields::delta_secs(now, Some(self.started)) as f32)
                .abs_diff(expected_ticks)
                > elapsed
        {
            return None;
        }
        let unit = view.unit(self.actor).filter(|u| u.hp > 0)?;
        let gate_team = match self.kind {
            GateWarpKind::TwinGate => Team::Neutral,
            GateWarpKind::FiendsGate { .. } if unit.team != Team::Neutral => unit.team,
            GateWarpKind::FiendsGate { .. } => return None,
        };
        let mut gates = view
            .units
            .iter()
            .filter(|u| u.kind == UnitKind::TwinGate && u.team == gate_team);
        let (first, second) = (gates.next()?, gates.next()?);
        if gates.next().is_some() {
            return None;
        }
        let reach_units = match self.kind {
            GateWarpKind::TwinGate => dotaoss_core::WARP_STOP_DISTANCE,
            GateWarpKind::FiendsGate { .. } => {
                dotaoss_core::heroes::abyssal_underlord::data::ABYSSAL_UNDERLORD_PORTAL_WARP
                    .cast_range[0]
                    .max(dotaoss_core::WARP_STOP_DISTANCE)
            }
        };
        let reach = Fixed::from_int(reach_units);
        let (from, to) = match (
            self.at.within(first.pos, reach),
            self.at.within(second.pos, reach),
        ) {
            (true, false) => (first, second),
            (false, true) => (second, first),
            _ => return None,
        };
        let south_exit = to.pos + Vec2::from_ints(0, -dotaoss_core::WARP_EXIT_SOUTH);
        // Landings use the bounded clear-space search, and another sampled tick may
        // already include movement from the exit.
        let displacement = Fixed::from_int(
            rules::SCROLL_LANDING_RINGS * rules::SCROLL_LANDING_STEP
                + rules::MAX_MOVE_SPEED * elapsed as i32 / rules::TICKS_PER_SECOND as i32,
        );
        let landed = match self.kind {
            GateWarpKind::TwinGate => unit.pos.within(south_exit, displacement),
            GateWarpKind::FiendsGate { .. } => {
                unit.pos.within(to.pos, displacement) || unit.pos.within(south_exit, displacement)
            }
        };
        landed.then_some(EventKind::GateWarped {
            from: from.id,
            to: to.id,
            unit: Some(self.actor),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(idx: u32) -> EntityId {
        EntityId::new(idx, 1)
    }

    fn empty_entities() -> Entities {
        let serializers = Serializers::from_bytes(&[]).unwrap();
        let info = dotadem::message::demo::ClassInfo::decode(&[]).unwrap();
        let classes = Classes::new(&serializers, &info, 1).unwrap();
        Entities::with_limits(serializers, classes, Limits::default())
    }

    fn unit(idx: u32, kind: UnitKind, pos: Vec2) -> UnitView {
        UnitView {
            activity: Default::default(),
            objective_ready: None,
            barriers: Vec::new(),
            id: id(idx),
            kind,
            team: Team::Neutral,
            pos,
            facing: Default::default(),
            hp: 450,
            max_hp: 450,
            mana: 0,
            max_mana: 0,
            move_speed: Fixed::ZERO,
            attack_damage: 0,
            attack_damage_min: 0,
            attack_damage_max: 0,
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            attack_range: Fixed::ZERO,
            attack_time: GameSpan::from_millis(1700),
            attack_point: GameSpan::from_millis(300),
            attack_speed: Fixed::from_int(100),
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            collision: Fixed::ZERO,
            bound: Fixed::ZERO,
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: None,
            owner: None,
            level: 1,
            abilities: Vec::new(),
            items: Vec::new(),
            effects: Vec::new(),
            town_portal: None,
            neutral_creep: None,
            seen_by: None,
            hit_health: None,
            vision_grant: None,
            gathering: None,
            lit_for: None,
            forced: None,
            creep_tier: None,
            action: None,
            host: None,
            look: 0,
            upgrades: dotaoss_proto::UnitUpgrades::default(),
            is_illusion: false,
            neutral: None,
            template: None,
            summoned_by: None,
            own: None,
        }
    }

    fn druid() -> PlayerView {
        PlayerView {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::LONE_DRUID,
            unit: Some(id(13)),
            level: 4,
            kills: 0,
            deaths: 1,
            assists: 0,
            respawn_left: Ticks::new(80),
            seen_at: None,
            bought_back_at: None,
            abandoned: false,
            connected: true,
            own: None,
        }
    }

    #[test]
    fn wave4_b12_bear_channel_can_complete_at_a_displaced_exit_while_its_hero_is_dead() {
        let origin = Vec2::from_ints(1000, 18000);
        let destination = Vec2::from_ints(17000, 1000);
        let landing = destination + Vec2::from_ints(58, -dotaoss_core::WARP_EXIT_SOUTH);
        let mut bear = unit(11, UnitKind::CreepHero, landing);
        bear.owner = Some(SlotId::of::<0>());
        bear.team = Team::Radiant;
        let view = WorldView {
            units: vec![
                bear,
                unit(21, UnitKind::TwinGate, origin),
                unit(22, UnitKind::TwinGate, destination),
            ],
            players: vec![druid()],
            ..Default::default()
        };
        let channel = GateChannel {
            actor: id(11),
            at: origin + Vec2::from_ints(0, -100),
            started: 40.0,
            ability: Handle::new(23, 1),
            kind: GateWarpKind::TwinGate,
        };
        assert_eq!(
            channel.arrival(&view, 44.0, 2),
            Some(EventKind::GateWarped {
                from: id(21),
                to: id(22),
                unit: Some(id(11)),
            })
        );
        assert!(channel.arrival(&view, 43.0, 2).is_none());
    }

    #[test]
    fn a_warp_between_the_maps_gates_is_told_with_an_underlords_portals_standing() {
        let origin = Vec2::from_ints(1000, 18000);
        let destination = Vec2::from_ints(17000, 1000);
        let landing = destination + Vec2::from_ints(58, -dotaoss_core::WARP_EXIT_SOUTH);
        let mut portal = unit(20, UnitKind::TwinGate, Vec2::from_ints(9000, 9000));
        portal.team = Team::Dire;
        let mut bear = unit(11, UnitKind::CreepHero, landing);
        bear.owner = Some(SlotId::of::<0>());
        bear.team = Team::Radiant;
        let view = WorldView {
            units: vec![
                bear,
                portal,
                unit(21, UnitKind::TwinGate, origin),
                unit(22, UnitKind::TwinGate, destination),
            ],
            players: vec![druid()],
            ..Default::default()
        };
        let channel = GateChannel {
            actor: id(11),
            at: origin + Vec2::from_ints(0, -100),
            started: 40.0,
            ability: Handle::new(23, 1),
            kind: GateWarpKind::TwinGate,
        };
        assert!(matches!(
            channel.arrival(&view, 44.0, 2),
            Some(EventKind::GateWarped { .. })
        ));
    }

    #[test]
    fn wave4_b14_each_roar_matches_the_most_recent_roshan_kill() {
        let mut converter = Converter::new(&ConvertOptions::default());
        let entities = empty_entities();
        let mut out = Vec::new();
        converter.source_events.announcements.extend([
            Announcement::RoshanKilled(Some(Team::Radiant)),
            Announcement::RoshanRoar(Team::Radiant),
            Announcement::RoshanRoar(Team::Dire),
            Announcement::RoshanRoar(Team::Radiant),
            Announcement::RoshanKilled(Some(Team::Dire)),
            Announcement::RoshanRoar(Team::Dire),
        ]);
        converter.project_objective_chats(&entities, &WorldView::default(), &mut out);
        assert_eq!(
            out,
            [Team::Radiant, Team::Radiant, Team::Dire].map(|team| EventKind::BossRoared {
                objective: ObjectiveKind::Roshan,
                team,
            })
        );
    }

    #[test]
    fn wave4_b18_teleport_landing_before_modifier_removal_uses_the_channel_origin() {
        let destination = Vec2::from_ints(15000, 15000);
        let mut hero = unit(11, UnitKind::Hero, Vec2::from_ints(500, 700));
        let mut converter = Converter::new(&ConvertOptions::default());
        converter.hero_entity_id.insert(SlotId::of::<0>(), hero.id);
        let mut out = Vec::new();
        let mut channel = TeleportView {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            building: id(17),
            destination,
            ticks_left: Ticks::new(40),
            ticks_total: Ticks::new(90),
        };
        converter.diff_teleports(&[channel], std::slice::from_ref(&hero), &mut out);
        hero.pos = destination;
        channel.ticks_left = Ticks::new(1);
        converter.diff_teleports(&[channel], std::slice::from_ref(&hero), &mut out);
        converter.diff_teleports(&[], &[hero], &mut out);
        assert_eq!(
            out,
            [EventKind::Teleported {
                slot: SlotId::of::<0>(),
                landed: true,
            }]
        );
    }

    #[test]
    fn wave4_b22_delayed_denial_uses_the_recent_rune_site_even_if_the_seat_is_dead() {
        let mut converter = Converter::new(&ConvertOptions::default());
        let entities = empty_entities();
        let mut out = Vec::new();
        let mut view = WorldView {
            players: vec![druid()],
            tick: Tick::new(100),
            ..Default::default()
        };
        let at = dotaoss_core::DOTA_RUNE_SPOTS[0].at;
        view.runes.push(RuneView {
            id: id(16),
            kind: RuneKind::Haste,
            pos: at,
            gold: None,
            seen_by: None,
            expires_at: None,
        });
        converter.player_id_to_slot.insert(0, SlotId::of::<0>());
        converter.project_objective_chats(&entities, &view, &mut out);
        view.tick = Tick::new(view.tick.index() + 2);
        view.runes.clear();
        converter.project_objective_chats(&entities, &view, &mut out);
        view.tick = Tick::new(view.tick.index() + 2);
        converter
            .source_events
            .announcements
            .push(Announcement::RuneDenied {
                player: 0,
                kind: RuneKind::Haste,
                time: None,
            });
        converter.project_objective_chats(&entities, &view, &mut out);
        assert_eq!(
            out,
            [EventKind::RuneDenied {
                unit: id(13),
                kind: RuneKind::Haste,
                at,
                team: Team::Radiant,
            }]
        );
    }

    #[test]
    fn wave4_b22_current_denial_wins_over_the_nearer_rune_picked_last_sample() {
        let kind = RuneKind::Water;
        let rune = |idx, pos| RuneView {
            id: id(idx),
            kind,
            pos,
            gold: None,
            seen_by: None,
            expires_at: None,
        };
        let northwest = dotaoss_core::DOTA_RUNE_SPOTS[0].at;
        let southeast = dotaoss_core::DOTA_RUNE_SPOTS[1].at;
        let mut removed = vec![(6933, rune(17, southeast)), (6935, rune(16, northwest))];
        // The seat's hero just collected the nearby Water Rune. Its summon denies the other.
        assert_eq!(
            rune_denial_site(kind, std::iter::once(southeast), &mut removed),
            Some(northwest)
        );
    }

    #[test]
    fn wave4_b23_two_nearby_banner_births_consume_two_team_chats_once() {
        let mut banners = BannerPlacements::default();
        let first = Vec2::from_ints(2000, 1900);
        let second = Vec2::from_ints(1000, 1100);
        let team = Team::Dire;
        banners
            .births
            .extend([(team, first, 10), (team, second, 12)]);
        banners.chats.extend([(Some(team), 10), (Some(team), 12)]);
        let mut out = Vec::new();
        banners.emit(12, &mut out);
        banners.emit(14, &mut out);
        assert_eq!(
            out,
            [first, second].map(|at| EventKind::ItemPlaced {
                item: ItemId::ROSHANS_BANNER,
                team,
                at,
            })
        );
    }

    #[test]
    fn wave4_b24_shrine_radius_accepts_a_source_rounding_step_at_the_edge() {
        let at = Vec2::from_ints(4000, 6000);
        let view = WorldView {
            units: vec![unit(11, UnitKind::Shrine, at)],
            ..Default::default()
        };
        let edge = at + Vec2::from_ints(dotaoss_core::SHRINE_RADIUS, 0);
        let rounded_edge = Vec2 {
            x: edge.x + Fixed::EPSILON,
            ..edge
        };
        assert_eq!(nearby_shrine(&view, rounded_edge), Some(id(11)));
        assert_eq!(nearby_shrine(&view, edge + Vec2::from_ints(1, 0)), None);
    }

    #[test]
    fn wave4_b24_wisdom_claim_joins_a_one_tick_skew_in_either_order() {
        let at = Vec2::from_ints(4000, 6000);
        let mut view = WorldView {
            tick: Tick::new(99),
            units: vec![unit(11, UnitKind::Shrine, at)],
            ..Default::default()
        };
        for (announcement, emits) in [(100, true), (102, true), (105, false)] {
            let mut claim = WisdomClaim::default();
            view.tick = Tick::new(99);
            claim.sample(&view, &[(id(13), at)], Some(1));
            view.tick = Tick::new(101);
            claim.sample(&view, &[(id(13), at + Vec2::from_ints(500, 0))], Some(2));
            claim.chat = Some((announcement, 400));
            let tick = 101.max(announcement);
            assert_eq!(
                claim.take_event(tick, Team::Radiant),
                emits.then_some(EventKind::ShrineActivated {
                    unit: id(11),
                    team: Team::Radiant,
                    xp: 400,
                    by: Some(id(13)),
                })
            );
            assert!(claim.take_event(tick + 1, Team::Radiant).is_none());
        }
    }

    #[test]
    fn public_pickup_requires_the_same_ground_item_lifetime_in_the_carriers_bag() {
        let old_gem = Handle::new(15, 1);
        let gem = Handle::new(15, 2);
        let rapier = Handle::new(20, 3);
        let banner = Handle::new(30, 1);
        let by = SlotId::of::<7>();
        let team = Team::Dire;
        let mut ground = GroundPickups::default();
        let mut events = Vec::new();
        ground.step(
            21,
            [
                (gem, ItemId::GEM_OF_TRUE_SIGHT),
                (rapier, ItemId::RAPIER),
                (banner, ItemId::ROSHANS_BANNER),
            ]
            .into(),
            |_| None,
            &mut events,
        );
        ground.step(
            23,
            BTreeMap::new(),
            |h| (h == old_gem || h == banner || h == rapier).then_some((by, team)),
            &mut events,
        );
        assert_eq!(
            events,
            [EventKind::ItemTaken {
                item: ItemId::RAPIER,
                by,
                team
            }]
        );
        events.clear();
        ground.step(
            25,
            BTreeMap::new(),
            |h| (h == gem || h == rapier).then_some((by, team)),
            &mut events,
        );
        assert_eq!(
            events,
            [EventKind::ItemTaken {
                item: ItemId::GEM_OF_TRUE_SIGHT,
                by,
                team
            }]
        );
    }

    #[test]
    fn banner_announcement_uses_the_new_banners_site_once() {
        let mut banners = BannerPlacements::default();
        let team = Team::Radiant;
        let at = Vec2::from_ints(1000, 2000);
        banners.births.push((team, at, 22));
        let mut events = Vec::new();
        banners.emit(22, &mut events);
        assert!(
            events.is_empty(),
            "a birth alone does not identify a placement"
        );
        banners.chats.extend([(Some(team), 23), (Some(team), 23)]);
        banners.emit(23, &mut events);
        assert_eq!(
            events,
            [EventKind::ItemPlaced {
                item: ItemId::ROSHANS_BANNER,
                team,
                at
            }]
        );
    }
}

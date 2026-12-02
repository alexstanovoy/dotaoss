//! Events reported by Source user messages and by transitions in replicated state.

use super::*;
use dotadem::kinds::overhead_alerts;
use dotadem::message::dota::{ChatEvent, ChatEventType, OverheadEvent, TrackingProjectile};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Announcement {
    RuneDenied { player: i32, kind: RuneKind },
    Wisdom { player: i32, xp: i32 },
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
            ChatEventType::RUNE_DENY => Self::RuneDenied {
                player: player?,
                kind: rune_from_dota(i32::try_from(chat.value?).ok()?)?,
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

#[derive(Default)]
pub(super) struct SourceEvents {
    announcements: Vec<Announcement>,
    launches: Vec<AttackLaunch>,
    misses: Vec<MissAlert>,
    prev_runes: Vec<RuneView>,
    wisdom_counts: [Option<i32>; bota_proto::game_limits::MAX_SEATS],
    roshan_killer: Option<Team>,
    gates: GateChannels,
    banners: BannerPlacements,
    public_loot: GroundPickups,
    aegis_taken: BTreeMap<SlotId, u32>,
}

impl SourceEvents {
    pub(super) fn clear_pending(&mut self) {
        self.announcements.clear();
        self.launches.clear();
        self.misses.clear();
    }

    pub(super) fn is_empty(&self) -> bool {
        self.announcements.is_empty() && self.launches.is_empty() && self.misses.is_empty()
    }

    pub(super) fn chat(&mut self, chat: &ChatEvent) {
        if self.announcements.len() < MAX_EVENTS_PER_BATCH
            && let Some(fact) = Announcement::read(chat)
        {
            self.announcements.push(fact);
        }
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
        let resolve = |handle: Handle| {
            let index = handle.index() as usize;
            let serial = self.slot_serial.get(index).copied().flatten()?;
            (serial == handle.serial()).then(|| EntityId {
                idx: handle.index(),
                generation: self.slot_generation[index],
            })
        };
        for MissAlert { index, handle } in state.misses.drain(..) {
            // The overhead recipient and player fields describe who saw the popup. Only its
            // display entity gives a unit handle, so leave the attacker unspecified.
            if let Some(target) = handle
                .or_else(|| entities.get(index).map(Entity::handle))
                .and_then(resolve)
            {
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
            let release = launch
                .tick
                .and_then(|tick| server_tick.checked_sub(tick))
                .and_then(|back| view.tick.checked_sub(back))
                .filter(|&tick| {
                    tick < view.tick && self.last_emitted_tick.is_some_and(|prev| tick > prev)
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
        let previous = state.wisdom_counts;
        for seat in &self.active_seats {
            let data = if seat.team == Team::Radiant {
                &self.radiant_data
            } else {
                &self.dire_data
            };
            state.wisdom_counts[usize::from(seat.slot.0)] = data
                .handle
                .and_then(|h| entities.by_handle(h))
                .and_then(|e| read_i32(e, data.wisdom_shrines_taken[seat.team_slot].as_ref()));
        }
        state.banners.observe(view);
        let slot = |pid| self.player_id_to_slot.get(&pid).copied();
        let player = |pid| view.player(slot(pid)?);
        let hero = |p: &PlayerView| view.unit(p.unit?);
        let mut wisdom_claimed = BTreeSet::new();
        let mut denied_runes = rustc_hash::FxHashSet::default();
        for notice in state.announcements.drain(..) {
            match notice {
                Announcement::RuneDenied { player: pid, kind } => {
                    if let Some(p) = player(pid)
                        && let Some(unit) = p.unit
                        && denied_runes.insert((unit, kind))
                    {
                        // The seat can deny a rune with a controlled unit even when its hero
                        // is dead. Its primary hero still identifies the seat on the wire.
                        let origin = hero(p).map(|body| body.pos).or_else(|| {
                            let body = entities.get(unit.idx)?;
                            self.layouts.get(&body.class_id())?.pos.read_vec2(body)
                        });
                        if let Some(at) =
                            rune_denial_site(kind, origin, &state.prev_runes, &view.runes)
                        {
                            events.push(EventKind::RuneDenied {
                                unit,
                                kind,
                                at,
                                team: p.team,
                            });
                        }
                    }
                }
                Announcement::Wisdom { player: pid, xp } => {
                    if let Some(p) = player(pid)
                        && let index = usize::from(p.slot.0)
                        && previous[index]
                            .and_then(|old| old.checked_add(1))
                            .is_some_and(|n| Some(n) == state.wisdom_counts[index])
                        && let Some(unit) = hero(p)
                        && let Some(shrine) = nearby_shrine(view, unit.pos)
                        && wisdom_claimed.insert(p.slot)
                    {
                        events.push(EventKind::ShrineActivated {
                            unit: shrine,
                            team: p.team,
                            xp,
                            by: Some(unit.id),
                        });
                    }
                }
                Announcement::RoshanKilled(side) => state.roshan_killer = side,
                Announcement::RoshanRoar(team) if state.roshan_killer == Some(team) => {
                    state.roshan_killer = None;
                    events.push(EventKind::BossRoared {
                        objective: ObjectiveKind::Roshan,
                        team,
                    });
                }
                Announcement::RoshanRoar(_) => {}
                Announcement::BannerPlanted(team) => {
                    state.banners.chats.push((team, view.tick));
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
        state.banners.emit(view.tick, events);
        state.prev_runes.clone_from(&view.runes);
        state
            .aegis_taken
            .retain(|_, at| view.tick.saturating_sub(*at) <= 5);
        events.retain(|event| {
            if let EventKind::ItemTaken {
                item: ItemId::AEGIS,
                by,
                ..
            } = event
            {
                state.aegis_taken.insert(*by, view.tick).is_none()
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
        self.source_events.public_loot.step(
            tick,
            current,
            |handle| {
                self.active_seats.iter().find_map(|seat| {
                    let hero = entities.get(seat.hero_ent_idx?).filter(|e| e.is_active())?;
                    let paths = &self.layouts.get(&hero.class_id())?.items;
                    paths
                        .iter()
                        .take(bota_core::BAG_SLOTS)
                        .flatten()
                        .any(|p| hero.handle_at(p) == Some(handle))
                        .then_some((seat.slot, seat.team))
                })
            },
            events,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_pickup_requires_the_same_ground_item_lifetime_in_the_carriers_bag() {
        let old_gem = Handle::new(15, 1);
        let gem = Handle::new(15, 2);
        let rapier = Handle::new(20, 3);
        let banner = Handle::new(30, 1);
        let by = SlotId(7);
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

fn add_at_sample(
    view: &mut WorldView,
    events: &mut Vec<EventKind>,
    tick: Option<u32>,
    event: EventKind,
) {
    if let Some(tick) = tick {
        let skipped = &mut view.skipped_ticks;
        match skipped.binary_search_by_key(&tick, |step| step.tick) {
            Ok(index) if skipped[index].events.len() < MAX_EVENTS_PER_BATCH => {
                skipped[index].events.push(event);
                return;
            }
            Err(index) if skipped.len() < bota_proto::MAX_SKIPPED_TICKS => {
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
    origin: Option<Vec2>,
    before: &[RuneView],
    after: &[RuneView],
) -> Option<Vec2> {
    let mut removed = before
        .iter()
        .filter(|r| r.kind == kind && !after.iter().any(|new| new.id == r.id));
    if let Some(first) = removed.next() {
        return match origin {
            Some(hero) => Some(
                removed
                    .chain(Some(first))
                    .min_by_key(|r| dist_sq_vec2(r.pos, hero))?
                    .pos,
            ),
            None => removed.next().is_none().then_some(first.pos),
        };
    }
    // The chat has no position. Match it to the nearest compatible spawn when the rune
    // was already removed by the time of the announcement.
    let hero = origin?;
    bota_core::DOTA_RUNE_SPOTS
        .iter()
        .filter(|spot| kind == RuneKind::Bounty || spot.kind == bota_core::RuneSpotKind::River)
        .min_by_key(|spot| dist_sq_vec2(spot.at, hero))
        .map(|spot| spot.at)
}

fn nearby_shrine(view: &WorldView, hero: Vec2) -> Option<EntityId> {
    let mut shrines = view.units.iter().filter(|u| {
        u.kind == UnitKind::Shrine && hero.within(u.pos, Fixed::from_int(bota_core::SHRINE_RADIUS))
    });
    let shrine = shrines.next()?;
    shrines.next().is_none().then_some(shrine.id)
}

#[derive(Default)]
struct GroundPickups {
    ground: BTreeMap<Handle, ItemId>,
    gone: BTreeMap<Handle, (u32, ItemId)>,
}

impl GroundPickups {
    fn step(
        &mut self,
        tick: u32,
        current: BTreeMap<Handle, ItemId>,
        carrier: impl Fn(Handle) -> Option<(SlotId, Team)>,
        events: &mut Vec<EventKind>,
    ) {
        for (handle, item) in std::mem::replace(&mut self.ground, current) {
            if !self.ground.contains_key(&handle)
                && bota_core::item_def(item).is_some_and(|d| d.public_loot)
            {
                self.gone.insert(handle, (tick, item));
            }
        }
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
}

#[derive(Default)]
struct BannerPlacements {
    banners: Vec<EntityId>,
    births: Vec<(Team, Vec2, u32)>,
    chats: Vec<(Option<Team>, u32)>,
}

impl BannerPlacements {
    fn observe(&mut self, view: &WorldView) {
        self.births
            .retain(|&(_, _, tick)| view.tick.saturating_sub(tick) <= 5);
        let mut announced = Vec::new();
        for banner in view.units.iter().filter(|u| u.kind == UnitKind::Banner) {
            if !self.banners.contains(&banner.id) {
                self.births.push((banner.team, banner.pos, view.tick));
            }
            announced.push(banner.id);
        }
        self.banners = announced;
    }

    fn emit(&mut self, tick: u32, events: &mut Vec<EventKind>) {
        let item = ItemId::ROSHANS_BANNER;
        if !bota_core::item_def(item).is_some_and(|d| d.public_placement) {
            return;
        }
        self.chats.retain(|&(team, at)| {
            if tick.saturating_sub(at) > 5 {
                return false;
            }
            let mut matches = self
                .births
                .iter()
                .enumerate()
                .filter(|(_, (side, _, born))| {
                    team.is_none_or(|team| *side == team) && at.abs_diff(*born) <= 5
                });
            if let Some((index, _)) = matches.next()
                && matches.next().is_none()
            {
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

struct GateChannel {
    slot: SlotId,
    actor: EntityId,
    at: Vec2,
    deaths: u16,
    started: f32,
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
        for p in view.players.iter().filter(|p| p.respawn_left == 0) {
            let Some(body) = p.unit.and_then(|id| view.unit(id)) else {
                continue;
            };
            let Some(parent) = entities.get(body.id.idx).map(Entity::handle) else {
                continue;
            };
            if let Some(modifier) = modifiers
                .for_entity(parent.index(), parent.raw())
                .find(|m| {
                    m.caster_handle == Some(parent.raw())
                        && m.name(tables) == Some("modifier_twin_gate_warp_channel")
                        && m.creation_time.is_finite()
                        && m.ability_handle
                            .and_then(|h| entities.by_handle(Handle::from_raw(h)))
                            .and_then(|e| entities.class_of(e))
                            .is_some_and(|c| c.name() == "CDOTA_Ability_Twin_Gate_Portal_Warp")
                })
            {
                active.push(GateChannel {
                    slot: p.slot,
                    actor: body.id,
                    at: body.pos,
                    deaths: p.deaths,
                    started: modifier.creation_time,
                });
            }
        }
        let previous = std::mem::replace(&mut self.active, active);
        let elapsed = self
            .prev_tick
            .replace(view.tick)
            .map_or(0, |tick| view.tick.saturating_sub(tick));
        for before in previous {
            if self.active.iter().any(|live| live.slot == before.slot) {
                continue;
            }
            if let Some(event) = before.arrival(view, now, elapsed) {
                events.push(event);
            }
        }
    }
}

impl GateChannel {
    fn arrival(&self, view: &WorldView, now: f32, elapsed: u32) -> Option<EventKind> {
        // One HLTV broadcast spans up to three simulation ticks.
        if !(1..=3).contains(&elapsed)
            || secs_to_ticks(crate::fields::delta_secs(now, Some(self.started)) as f32)
                .abs_diff(bota_core::WARP_CHANNEL_TICKS)
                > elapsed
        {
            return None;
        }
        let p = view.player(self.slot)?;
        let unit = view.unit(self.actor)?;
        if p.unit != Some(self.actor) || p.deaths != self.deaths || p.respawn_left != 0 {
            return None;
        }
        let mut gates = view.units.iter().filter(|u| u.kind == UnitKind::TwinGate);
        let (first, second) = (gates.next()?, gates.next()?);
        if gates.next().is_some() {
            return None;
        }
        let reach = Fixed::from_int(bota_core::WARP_STOP_DISTANCE);
        let (from, to) = match (
            self.at.within(first.pos, reach),
            self.at.within(second.pos, reach),
        ) {
            (true, false) => (first, second),
            (false, true) => (second, first),
            _ => return None,
        };
        let exit = to.pos + Vec2::from_ints(0, -bota_core::WARP_EXIT_SOUTH);
        unit.pos
            .within(exit, Fixed::from_int(1))
            .then_some(EventKind::GateWarped {
                from: from.id,
                to: to.id,
                unit: Some(self.actor),
            })
    }
}

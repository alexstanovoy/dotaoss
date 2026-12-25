//! Everything a match is created from.

use dotaoss_proto::{
    EntityId, EventKind, Inflictor, ItemId, LaneSet, MapId, MatchInfo, MatchRules, ObjectiveSet,
    Pick, RuneSet, SlotId, Team, TickMode, Vec2, game_limits::MAX_SEATS,
};

use crate::game::{
    EconomyEvent, EconomyEventError, MAX_ECONOMY_EVENTS, MAX_SPAWN_MODIFIERS, MatchRng,
    SpawnModifier, SpawnModifierError, check_economy_event, check_spawn_modifier,
};

/// Upper bound on [`MatchConfig::death_limit_override`] and [`MatchRules::death_limit`].
pub const MAX_DEATH_LIMIT_OVERRIDE: u16 = dotaoss_core::rules::MAX_DEATH_LIMIT;
/// Upper bound on [`MatchConfig::fixed_respawn_override`] and [`MatchRules::fixed_respawn_ticks`].
pub const MAX_FIXED_RESPAWN_OVERRIDE: u32 = dotaoss_core::rules::MAX_FIXED_RESPAWN_TICKS;

/// Why a match description was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchConfigError {
    /// More spawn modifiers than a match may carry.
    TooManySpawnModifiers { count: usize },
    /// One spawn modifier is not one a match may carry.
    SpawnModifier {
        at: usize,
        error: SpawnModifierError,
    },
    /// One pick seats nobody a match can play with.
    Pick { at: usize, error: PickError },
    /// Retired or unknown map id.
    UnsupportedMap { map: MapId },
    /// Wave lanes the map's geometry does not have.
    WaveLanes { refused: LaneSet, map: MapId },
    /// Objectives the map holds no data for or the simulation does not play.
    Objectives { refused: ObjectiveSet, map: MapId },
    /// Runes the map has no spots for or the simulation does not play.
    Runes { refused: RuneSet, map: MapId },
    /// More economic events than a match may carry.
    TooManyEconomyEvents { count: usize },
    /// One economic event is not one a match may carry.
    EconomyEvent { at: usize, error: EconomyEventError },
    /// Match rules played only with cheats on (Hero Demo), set up without them.
    NeedsCheats { map: MapId, rules: MatchRules },
    /// Match rules contain an out-of-range numeric value (e.g. shop range, death limit, respawn, pregame).
    RuleOutOfRange { error: dotaoss_core::RuleBoundError },
    /// A death-limit override outside `1..=MAX_DEATH_LIMIT_OVERRIDE`.
    DeathLimitOverride { limit: u16 },
    /// A fixed respawn override outside `1..=MAX_FIXED_RESPAWN_OVERRIDE`.
    FixedRespawnOverride { ticks: u32 },
    /// An invalid [`dotaoss_proto::DraftedKit`] slice in [`crate::game::World::new_ability_draft`].
    DraftedKit { error: crate::game::DraftKitError },
}

/// What is wrong with a [`Pick`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickError {
    /// No seat of a match has this slot.
    NoSuchSlot { slot: SlotId },
    /// A pick before it has the same slot.
    SlotTaken { slot: SlotId },
    /// Only Radiant and Dire have seats.
    NoSuchSide { team: Team },
}

impl core::fmt::Display for PickError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            PickError::NoSuchSlot { slot } => {
                write!(f, "slot {} is past the {MAX_SEATS} seats", slot.index())
            }
            PickError::SlotTaken { slot } => {
                write!(f, "slot {} is picked for twice", slot.index())
            }
            PickError::NoSuchSide { team } => write!(f, "{team:?} has no seats"),
        }
    }
}

/// Whether every pick has a side that plays and a slot of its own.
fn check_picks(picks: &[Pick]) -> Result<(), MatchConfigError> {
    for (at, pick) in picks.iter().enumerate() {
        let slot = pick.slot;
        let error = if slot.seat().is_none() {
            PickError::NoSuchSlot { slot }
        } else if picks.iter().take(at).any(|other| other.slot == slot) {
            PickError::SlotTaken { slot }
        } else if dotaoss_core::side_index(pick.team).is_none() {
            PickError::NoSuchSide { team: pick.team }
        } else {
            continue;
        };
        return Err(MatchConfigError::Pick { at, error });
    }
    Ok(())
}

impl core::fmt::Display for MatchConfigError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            MatchConfigError::TooManySpawnModifiers { count } => write!(
                f,
                "{count} spawn modifiers exceed the {MAX_SPAWN_MODIFIERS} a match may carry"
            ),
            MatchConfigError::SpawnModifier { at, error } => {
                write!(f, "spawn modifier {at} is refused: {error}")
            }
            MatchConfigError::Pick { at, error } => write!(f, "pick {at} is refused: {error}"),
            MatchConfigError::UnsupportedMap { map } => match dotaoss_core::validate_map_id(*map) {
                Err(error) => write!(f, "{error}"),
                Ok(def) => write!(f, "unexpected map {} ({})", map.0, def.name),
            },
            MatchConfigError::WaveLanes { refused, map } => {
                let def = dotaoss_core::map_of(*map);
                write!(
                    f,
                    "map '{}' has no such wave lanes: {refused} (it has: {})",
                    def.name,
                    def.playable_lanes()
                )
            }
            MatchConfigError::Objectives { refused, map } => {
                let def = dotaoss_core::map_of(*map);
                write!(
                    f,
                    "map '{}' plays no such objectives: {refused} (it plays: {})",
                    def.name,
                    def.playable_objectives()
                )
            }
            MatchConfigError::Runes { refused, map } => {
                let def = dotaoss_core::map_of(*map);
                write!(
                    f,
                    "map '{}' spawns no such runes: {refused} (it spawns: {})",
                    def.name,
                    def.playable_runes()
                )
            }
            MatchConfigError::TooManyEconomyEvents { count } => write!(
                f,
                "{count} economic events exceed the {MAX_ECONOMY_EVENTS} a match may carry"
            ),
            MatchConfigError::EconomyEvent { at, error } => {
                write!(f, "economic event {at} is refused: {error}")
            }
            MatchConfigError::NeedsCheats { rules, .. } => {
                write!(f, "rules '{}' require cheats on", rules.preset)
            }
            MatchConfigError::RuleOutOfRange { error } => write!(f, "{error}"),
            MatchConfigError::DeathLimitOverride { limit } => write!(
                f,
                "death_limit_override {limit} must be in 1..={MAX_DEATH_LIMIT_OVERRIDE}"
            ),
            MatchConfigError::FixedRespawnOverride { ticks } => write!(
                f,
                "fixed_respawn_override {ticks} must be in 1..={MAX_FIXED_RESPAWN_OVERRIDE}"
            ),
            MatchConfigError::DraftedKit { error } => {
                write!(f, "ability draft kit is refused: {error}")
            }
        }
    }
}

impl std::error::Error for MatchConfigError {}

/// Full server-side description of one match.
///
/// [`MatchConfig::info`] is the part a participant may see; the rest never
/// leaves the server.
#[derive(Clone)]
pub struct MatchConfig {
    /// Identifies this match in logs and replay files. A label only: no
    /// randomness is derived from it.
    pub match_id: u64,
    /// Server secret the match randomness is derived from.
    pub master_key: [u8; 32],
    /// Which of the key's streams the match randomness reads. Secret like the key.
    pub stream: u64,
    /// Every seat and its hero, sorted by slot.
    pub picks: Vec<Pick>,
    /// Which map is being played.
    pub map: MapId,
    /// How the server advances ticks.
    pub mode: TickMode,
    /// In lockstep, how long to wait for an acknowledgement before advancing
    /// with an empty order, in ticks of the server's wall-clock pace.
    pub ack_timeout_ticks: u32,
    /// Whether cheat orders are honoured.
    pub cheats: bool,
    /// Trusted modifiers put on units as they are stood up, and on those
    /// already standing when the match begins. `MAX_SPAWN_MODIFIERS` at most.
    pub spawn_modifiers: Vec<SpawnModifier>,
    /// Whether structures keep at least 1 hp: they take damage and draw aggro
    /// as usual but never fall.
    pub immortal_structures: bool,
    /// Whether heroes keep at least 1 hp: they take damage as usual but never
    /// die, so no match ends by hero deaths.
    pub immortal_heroes: bool,
    /// Starting gold a seat loses for picking after the selection time.
    pub starting_gold_lost: Vec<(dotaoss_proto::SlotId, i32)>,
    /// Match rules layered on top of the map geometry (wave lanes, objectives,
    /// runes, shop access, end conditions, respawn rules, sandbox conveniences).
    pub rules: MatchRules,
    /// The items the match plays with: the catalogue every seat holds.
    pub catalogue: dotaoss_core::Catalogue,
    /// Trusted local setup's economic events, `MAX_ECONOMY_EVENTS` at most.
    /// A served match never carries one: its setup cannot name one, and
    /// [`MatchConfig::info`] tells of none.
    pub economy_events: Vec<EconomyEvent>,
    /// Whether Dota 7.42 neutral item crafting and Madstone are enabled in this match.
    /// Off by default so existing matches, replays, and determinism digests are unchanged.
    pub neutral_items: bool,
    /// Optional custom death limit overriding the map's default death cap (`1..=1000`).
    pub death_limit_override: Option<u16>,
    /// Optional fixed hero respawn duration in ticks (`1..=MAX_FIXED_RESPAWN_OVERRIDE`).
    pub fixed_respawn_override: Option<u32>,
    /// Server-local option: when `true`, teleporting a unit via `Cheat::Teleport` clears any
    /// lingering fountain aura immediately instead of requiring 90+ linger ticks. Always `false`
    /// in production and never serialized on the wire.
    pub skip_fountain_linger: bool,
}

impl std::fmt::Debug for MatchConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MatchConfig")
            .field("match_id", &self.match_id)
            .field("master_key", &"[redacted]")
            .field("stream", &"[redacted]")
            .field("picks", &self.picks)
            .field("map", &self.map)
            .field("mode", &self.mode)
            .field("ack_timeout_ticks", &self.ack_timeout_ticks)
            .field("cheats", &self.cheats)
            .field("spawn_modifiers", &self.spawn_modifiers)
            .field("immortal_structures", &self.immortal_structures)
            .field("immortal_heroes", &self.immortal_heroes)
            .field("starting_gold_lost", &self.starting_gold_lost)
            .field("rules", &self.rules)
            .field("catalogue", &self.catalogue)
            .field("economy_events", &self.economy_events)
            .field("neutral_items", &self.neutral_items)
            .field("death_limit_override", &self.death_limit_override)
            .field("fixed_respawn_override", &self.fixed_respawn_override)
            .field("skip_fountain_linger", &self.skip_fountain_linger)
            .finish()
    }
}

impl MatchConfig {
    /// Derive this match's independent 256-bit side-projection key (decoupled from gameplay RNG).
    pub fn projection_key(&self) -> dotaoss_core::projection::ProjectionKey {
        let secrets = crate::game::MatchSecrets {
            master_key: self.master_key,
            stream: self.stream,
            match_id: self.match_id,
        };
        dotaoss_core::projection::ProjectionKey::from_bytes(secrets.projection_key_bytes())
    }

    /// Whether neutral item crafting and Madstone are enabled by default for `map` and `preset`:
    /// enabled for standard Dota (`DOTA_ID` + `RulePreset::Default` or `RulePreset::CaptainsMode`).
    pub fn default_neutral_items(map: MapId, preset: dotaoss_proto::RulePreset) -> bool {
        map == dotaoss_core::DOTA_ID && preset.is_standard_dota()
    }

    /// The hidden randomness of this match.
    pub fn rng(&self) -> MatchRng {
        MatchRng::new(&self.master_key, self.stream)
    }

    /// Independent RNG stream for interactive and automatic Ability Draft pool/pick generation,
    /// isolated from gameplay [`Self::rng`].
    pub(crate) fn draft_rng(&self) -> MatchRng {
        crate::game::MatchSecrets {
            master_key: self.master_key,
            stream: self.stream,
            match_id: self.match_id,
        }
        .draft_rng()
    }

    /// The starting gold a seat lost to a late pick.
    pub fn gold_lost_by(&self, slot: dotaoss_proto::SlotId) -> i32 {
        self.starting_gold_lost
            .iter()
            .filter(|(lost, _)| *lost == slot)
            .map(|(_, gold)| gold)
            .sum()
    }

    /// Whether the description may build a match. Every pick must have a slot
    /// of its own and a side that plays, the spawn modifiers and
    /// the economic events must fit their bounds and every one of them must
    /// be valid, and the map must play every objective and rune asked for.
    pub fn validate(&self) -> Result<(), MatchConfigError> {
        check_picks(&self.picks)?;
        if self.spawn_modifiers.len() > MAX_SPAWN_MODIFIERS {
            return Err(MatchConfigError::TooManySpawnModifiers {
                count: self.spawn_modifiers.len(),
            });
        }
        for (at, rule) in self.spawn_modifiers.iter().enumerate() {
            check_spawn_modifier(rule)
                .map_err(|error| MatchConfigError::SpawnModifier { at, error })?;
        }
        if self.economy_events.len() > MAX_ECONOMY_EVENTS {
            return Err(MatchConfigError::TooManyEconomyEvents {
                count: self.economy_events.len(),
            });
        }
        let slots = self.picks.iter().map(|pick| pick.slot).collect::<Vec<_>>();
        for (at, event) in self.economy_events.iter().enumerate() {
            check_economy_event(event, &slots, self.catalogue)
                .map_err(|error| MatchConfigError::EconomyEvent { at, error })?;
        }
        check_match_rules(self.map, self.rules, self.cheats)?;
        if let Some(limit) = self.death_limit_override
            && !(1..=MAX_DEATH_LIMIT_OVERRIDE).contains(&limit)
        {
            return Err(MatchConfigError::DeathLimitOverride { limit });
        }
        if let Some(ticks) = self.fixed_respawn_override
            && !(1..=MAX_FIXED_RESPAWN_OVERRIDE).contains(&ticks)
        {
            return Err(MatchConfigError::FixedRespawnOverride { ticks });
        }
        Ok(())
    }

    /// Match rules with per-match overrides (`death_limit_override`,
    /// `fixed_respawn_override`) applied.
    pub fn effective_rules(&self) -> MatchRules {
        let mut rules = self.rules;
        if let Some(limit) = self.death_limit_override {
            rules.death_limit = limit;
        }
        if let Some(ticks) = self.fixed_respawn_override {
            rules.fixed_respawn_ticks = Some(dotaoss_proto::Ticks::new(ticks));
        }
        rules
    }

    /// The projection onto the wire. Carries no secret.
    pub fn info(&self) -> MatchInfo {
        let map = dotaoss_core::map_of(self.map);
        let terrain = crate::game::terrain_of(map);
        let rules = self.effective_rules();
        MatchInfo {
            match_id: self.match_id,
            map: self.map,
            tick_rate: dotaoss_core::rules::TICKS_PER_SECOND as u16,
            trees: crate::game::tree_positions(map, terrain),
            terrain_cells: crate::game::TERRAIN_CELLS as u32,
            terrain_rle: crate::game::Ground::wire_rle(terrain),
            opaque_cells: crate::game::fow_wall_cells(terrain),
            mode: self.mode,
            picks: self.picks.clone(),
            shop: dotaoss_core::shop_entries(self.catalogue),
            fountains: map.fountains,
            cheats: self.cheats,
            catalogue: self.catalogue.items(),
            secret_shops: map
                .secret_shops
                .iter()
                .map(dotaoss_core::ShopZone::view)
                .collect(),
            neutral_items: self.neutral_items,
            rules,
        }
    }
}

/// Whether a map plays the rules asked of it: valid map id, valid wave lanes,
/// playable objectives and runes, bounded shop range, and cheats when required.
pub fn check_match_rules(
    map: MapId,
    rules: MatchRules,
    cheats: bool,
) -> Result<(), MatchConfigError> {
    let def =
        dotaoss_core::validate_map_id(map).map_err(|_| MatchConfigError::UnsupportedMap { map })?;
    // Hero Demo is a sandbox, and what it gives (free purchases, control of the heroes a
    // cheat creates) comes only with cheats: however a match is set up, it is not without them.
    if rules.needs_cheats && !cheats {
        return Err(MatchConfigError::NeedsCheats { map, rules });
    }
    dotaoss_core::check_rule_bounds(&rules)
        .map_err(|error| MatchConfigError::RuleOutOfRange { error })?;
    let refused = rules.wave_lanes.without(def.playable_lanes());
    if !refused.is_empty() {
        return Err(MatchConfigError::WaveLanes { refused, map });
    }
    let refused = rules.objectives.without(def.playable_objectives());
    if !refused.is_empty() {
        return Err(MatchConfigError::Objectives { refused, map });
    }
    let refused = rules.runes.without(def.playable_runes());
    if !refused.is_empty() {
        return Err(MatchConfigError::Runes { refused, map });
    }
    Ok(())
}

/// One accepted order of a seat, in internal ability-book coordinates, as the world takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// Which seat gave it.
    pub slot: dotaoss_proto::SlotId,
    /// Which unit it is for, in the simulation's handles. Absent means the
    /// seat's own hero.
    pub unit: Option<dotaoss_proto::EntityId>,
    /// The order itself, in the simulation's handles and internal ability-book indices.
    pub order: crate::game::WorldOrder,
    /// How it interacts with the unit's current action and pending queue.
    pub queue: dotaoss_proto::QueueMode,
    /// The number its seat gave it, to answer a refusal with.
    pub seq: u32,
}

impl Command {
    /// Constructs a unit-order command from a wire HUD [`dotaoss_proto::Order`].
    pub fn unit(
        slot: dotaoss_proto::SlotId,
        unit: Option<dotaoss_proto::EntityId>,
        order: dotaoss_proto::Order,
        queue: dotaoss_proto::QueueMode,
        seq: u32,
    ) -> Self {
        Self {
            slot,
            unit,
            order: crate::game::WorldOrder::from_hud(order),
            queue,
            seq,
        }
    }

    /// Constructs a seat-level command.
    pub const fn seat(
        slot: dotaoss_proto::SlotId,
        order: dotaoss_proto::SeatOrder,
        seq: u32,
    ) -> Self {
        Self {
            slot,
            unit: None,
            order: crate::game::WorldOrder::Seat(order),
            queue: dotaoss_proto::QueueMode::Now,
            seq,
        }
    }

    /// Constructs a cheat command.
    pub fn cheat(
        slot: dotaoss_proto::SlotId,
        unit: Option<dotaoss_proto::EntityId>,
        cheat: dotaoss_proto::Cheat,
        seq: u32,
    ) -> Self {
        Self {
            slot,
            unit,
            order: crate::game::WorldOrder::Cheat(Box::new(cheat)),
            queue: dotaoss_proto::QueueMode::Now,
            seq,
        }
    }

    /// Builds a [`Command`] from a wire [`dotaoss_proto::RecordedOrder`].
    pub fn from_recorded(
        slot: dotaoss_proto::SlotId,
        order: dotaoss_proto::RecordedOrder,
        seq: u32,
    ) -> Self {
        let (unit, order, queue) = crate::game::WorldOrder::from_recorded(order);
        Self {
            slot,
            unit,
            order,
            queue,
            seq,
        }
    }

    /// Converts this command to a wire [`dotaoss_proto::SlotOrder`] when its ability slots fit HUD bounds.
    pub fn try_told(&self) -> Option<dotaoss_proto::SlotOrder> {
        Some(dotaoss_proto::SlotOrder {
            slot: self.slot,
            order: self
                .order
                .clone()
                .try_into_recorded(self.unit, self.queue)?,
        })
    }

    /// Whether it waits behind the current action rather than interrupting it: given with
    /// [`QueueMode::Append`](dotaoss_proto::QueueMode::Append) or
    /// [`QueueMode::ReplaceQueued`](dotaoss_proto::QueueMode::ReplaceQueued), and of the orders
    /// that queue.
    pub const fn queued(&self) -> bool {
        !matches!(self.queue, dotaoss_proto::QueueMode::Now) && self.order.queues()
    }
}

/// Who may learn that an event happened. Limits the player streams;
/// spectators see every event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventVisibility {
    /// Both teams.
    Everyone,
    /// One team only.
    OneTeam(Team),
    /// Neither team: something of the jungle nobody saw.
    Nobody,
}

impl EventVisibility {
    pub(crate) fn seen_by(self) -> dotaoss_proto::SeenBy {
        dotaoss_proto::SeenBy {
            radiant: self.tells(Team::Radiant),
            dire: self.tells(Team::Dire),
        }
    }

    /// The audience of the two teams told: Radiant when `radiant`, Dire
    /// when `dire`.
    pub fn of(radiant: bool, dire: bool) -> EventVisibility {
        match (radiant, dire) {
            (true, true) => EventVisibility::Everyone,
            (true, false) => EventVisibility::OneTeam(Team::Radiant),
            (false, true) => EventVisibility::OneTeam(Team::Dire),
            (false, false) => EventVisibility::Nobody,
        }
    }

    /// Whether a team is among those told.
    pub fn tells(self, team: Team) -> bool {
        match self {
            EventVisibility::Everyone => true,
            EventVisibility::OneTeam(told) => told == team,
            EventVisibility::Nobody => false,
        }
    }
}

/// One thing that happened during a tick, with its audience.
#[derive(Clone, Debug)]
pub enum Event {
    Fact {
        kind: EventKind,
        visible_to: EventVisibility,
        /// Non-hero kill income is known only to the side that earned it.
        gold_hidden_from: Option<Team>,
        /// Hidden dealers are unnamed unless a public announcement names them.
        source_told_to: EventVisibility,
    },
    /// An item can have a visible user and a private destination. That audience is local to
    /// this fact rather than a default that an unrelated event could accidentally inherit.
    ItemUsed {
        caster: Option<EntityId>,
        item: ItemId,
        at: Option<Vec2>,
        target: Option<EntityId>,
        visible_to: EventVisibility,
        point_told_to: EventVisibility,
        target_told_to: EventVisibility,
        source_told_to: EventVisibility,
    },
    AttackLaunched {
        attacker: dotaoss_proto::EntityId,
        target: dotaoss_proto::EntityId,
        visible_to: EventVisibility,
        target_told_to: EventVisibility,
    },
    /// A unit's position jumped. Each end is told only to the sides that saw the unit there,
    /// so the ends carry audiences of their own.
    Jump {
        entity: dotaoss_proto::EntityId,
        from: Vec2,
        to: Vec2,
        cause: dotaoss_proto::RelocationCause,
        inflictor: Option<Inflictor>,
        visible_to: EventVisibility,
        from_told_to: EventVisibility,
        to_told_to: EventVisibility,
    },
    ItemProc {
        item: dotaoss_proto::ItemId,
        carrier: EntityId,
        target: Option<EntityId>,
        visible_to: EventVisibility,
        carrier_told_to: EventVisibility,
        target_told_to: EventVisibility,
    },
}

impl Event {
    pub fn kind(&self) -> EventKind {
        match self {
            Self::AttackLaunched {
                attacker, target, ..
            } => EventKind::AttackLaunched {
                attacker: *attacker,
                target: Some(*target),
            },
            Self::Fact { kind, .. } => kind.clone(),
            Self::Jump {
                entity,
                from,
                to,
                cause,
                inflictor,
                ..
            } => EventKind::PositionDiscontinuity {
                entity: *entity,
                from: Some(*from),
                to: Some(*to),
                cause: *cause,
                inflictor: *inflictor,
            },
            Self::ItemUsed {
                caster,
                item,
                at,
                target,
                ..
            } => EventKind::ItemUsed {
                caster: *caster,
                item: *item,
                at: *at,
                target: *target,
            },
            Self::ItemProc {
                item,
                carrier,
                target,
                ..
            } => EventKind::ItemProc {
                item: *item,
                carrier: Some(*carrier),
                target: *target,
            },
        }
    }

    pub fn visible_to(&self) -> EventVisibility {
        match self {
            Self::Fact { visible_to, .. }
            | Self::ItemUsed { visible_to, .. }
            | Self::Jump { visible_to, .. }
            | Self::ItemProc { visible_to, .. }
            | Self::AttackLaunched { visible_to, .. } => *visible_to,
        }
    }

    pub fn source_told_to(&self) -> EventVisibility {
        match self {
            Self::AttackLaunched { visible_to, .. } | Self::Jump { visible_to, .. } => *visible_to,
            Self::ItemProc {
                carrier_told_to, ..
            } => *carrier_told_to,
            Self::Fact { source_told_to, .. } | Self::ItemUsed { source_told_to, .. } => {
                *source_told_to
            }
        }
    }

    pub fn gold_hidden_from(&self) -> Option<Team> {
        match self {
            Self::Fact {
                gold_hidden_from, ..
            } => *gold_hidden_from,
            Self::ItemUsed { .. }
            | Self::AttackLaunched { .. }
            | Self::Jump { .. }
            | Self::ItemProc { .. } => None,
        }
    }

    pub fn tell_to(&mut self, told: EventVisibility) {
        match self {
            Self::AttackLaunched { visible_to, .. } => *visible_to = told,
            Self::Jump {
                visible_to,
                from_told_to,
                to_told_to,
                ..
            } => {
                *visible_to = told;
                *from_told_to = told;
                *to_told_to = told;
            }
            Self::ItemProc {
                visible_to,
                carrier_told_to,
                target_told_to,
                ..
            } => {
                *visible_to = told;
                *carrier_told_to = told;
                *target_told_to = told;
            }
            Self::Fact {
                visible_to,
                source_told_to,
                ..
            }
            | Self::ItemUsed {
                visible_to,
                source_told_to,
                ..
            } => {
                *visible_to = told;
                *source_told_to = told;
            }
        }
    }
}

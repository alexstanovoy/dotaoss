//! Everything a match is created from.

use bota_proto::{
    EntityId, EventKind, Fixed, ItemId, LaneSet, MapId, MatchInfo, MatchRules, ObjectiveSet, Pick,
    RuneSet, Team, TickMode, Vec2,
};

use crate::game::{
    EconomyEvent, EconomyEventError, MAX_ECONOMY_EVENTS, MAX_SPAWN_MODIFIERS, MatchRng,
    SpawnModifier, SpawnModifierError, check_economy_event, check_spawn_modifier,
};

/// Upper bound on [`MatchConfig::death_limit_override`] and [`MatchRules::death_limit`].
pub const MAX_DEATH_LIMIT_OVERRIDE: u16 = bota_core::rules::MAX_DEATH_LIMIT;
/// Upper bound on [`MatchConfig::fixed_respawn_override`] and [`MatchRules::fixed_respawn_ticks`].
pub const MAX_FIXED_RESPAWN_OVERRIDE: u32 = bota_core::rules::MAX_FIXED_RESPAWN_TICKS;
/// Upper bound on [`MatchRules::pregame_ticks`].
pub const MAX_PREGAME_TICKS: u32 = bota_core::rules::MAX_PREGAME_TICKS;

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
    /// Match rules contain an out-of-range value (e.g. shop range).
    InvalidRules { message: &'static str },
    /// A death-limit override outside `1..=MAX_DEATH_LIMIT_OVERRIDE`.
    DeathLimitOverride { limit: u16 },
    /// A fixed respawn override outside `1..=MAX_FIXED_RESPAWN_OVERRIDE`.
    FixedRespawnOverride { ticks: u32 },
    /// An invalid [`bota_proto::DraftedKit`] slice in [`crate::game::World::new_ability_draft`].
    DraftedKit { error: crate::game::DraftKitError },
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
            MatchConfigError::UnsupportedMap { map } => match bota_core::validate_map_id(*map) {
                Err(message) => f.write_str(&message),
                Ok(def) => write!(f, "unexpected map {} ({})", map.0, def.name),
            },
            MatchConfigError::WaveLanes { refused, map } => {
                let def = bota_core::map_of(*map);
                write!(
                    f,
                    "map '{}' has no such wave lanes: {refused} (it has: {})",
                    def.name,
                    def.playable_lanes()
                )
            }
            MatchConfigError::Objectives { refused, map } => {
                let def = bota_core::map_of(*map);
                write!(
                    f,
                    "map '{}' plays no such objectives: {refused} (it plays: {})",
                    def.name,
                    def.playable_objectives()
                )
            }
            MatchConfigError::Runes { refused, map } => {
                let def = bota_core::map_of(*map);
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
            MatchConfigError::InvalidRules { message } => f.write_str(message),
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
#[derive(Clone, Debug)]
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
    pub starting_gold_lost: Vec<(bota_proto::SlotId, i32)>,
    /// Match rules layered on top of the map geometry (wave lanes, objectives,
    /// runes, shop access, end conditions, respawn rules, sandbox conveniences).
    pub rules: MatchRules,
    /// The items the match plays with: the catalogue every seat holds.
    pub catalogue: bota_core::Catalogue,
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
}

impl MatchConfig {
    /// The hidden randomness of this match.
    pub fn rng(&self) -> MatchRng {
        MatchRng::new(&self.master_key, self.stream)
    }

    /// The starting gold a seat lost to a late pick.
    pub fn gold_lost_by(&self, slot: bota_proto::SlotId) -> i32 {
        self.starting_gold_lost
            .iter()
            .filter(|(lost, _)| *lost == slot)
            .map(|(_, gold)| gold)
            .sum()
    }

    /// Whether the description may build a match. The spawn modifiers and
    /// the economic events must fit their bounds and every one of them must
    /// be valid, and the map must play every objective and rune asked for.
    pub fn validate(&self) -> Result<(), MatchConfigError> {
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
            rules.fixed_respawn_ticks = Some(ticks);
        }
        rules
    }

    /// The projection onto the wire. Carries no secret.
    pub fn info(&self) -> MatchInfo {
        let map = bota_core::map_of(self.map);
        let terrain = crate::game::terrain_of(map);
        let rules = self.effective_rules();
        MatchInfo {
            match_id: self.match_id,
            map: self.map,
            tick_rate: bota_core::rules::TICKS_PER_SECOND as u16,
            pregame_ticks: rules.pregame_ticks,
            trees: crate::game::tree_positions(map, terrain),
            terrain_cells: crate::game::TERRAIN_CELLS as u32,
            terrain_rle: crate::game::Ground::wire_rle(terrain),
            opaque_cells: crate::game::fow_wall_cells(terrain),
            mode: self.mode,
            picks: self.picks.clone(),
            shop: bota_core::shop_entries(self.catalogue),
            fountains: map.fountains,
            shop_range: rules.shop_range,
            cheats: self.cheats,
            objectives: rules.objectives,
            runes: rules.runes,
            catalogue: self.catalogue.prefix(),
            secret_shops: map
                .secret_shops
                .iter()
                .map(bota_core::ShopZone::view)
                .collect(),
            universal_shop: rules.universal_shop,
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
        bota_core::validate_map_id(map).map_err(|_| MatchConfigError::UnsupportedMap { map })?;
    // Hero Demo is a sandbox, and what it gives (free purchases, control of the heroes a
    // cheat creates) comes only with cheats: however a match is set up, it is not without them.
    if rules.needs_cheats && !cheats {
        return Err(MatchConfigError::NeedsCheats { map, rules });
    }
    if !(0..=Fixed::MAX.to_int()).contains(&rules.shop_range) {
        return Err(MatchConfigError::InvalidRules {
            message: "shop range must fit nonnegative fixed-point coordinates",
        });
    }
    if rules.death_limit > MAX_DEATH_LIMIT_OVERRIDE {
        return Err(MatchConfigError::InvalidRules {
            message: "death_limit must be in 0..=MAX_DEATH_LIMIT_OVERRIDE",
        });
    }
    if let Some(ticks) = rules.fixed_respawn_ticks
        && !(1..=MAX_FIXED_RESPAWN_OVERRIDE).contains(&ticks)
    {
        return Err(MatchConfigError::InvalidRules {
            message: "fixed_respawn_ticks must be in 1..=MAX_FIXED_RESPAWN_OVERRIDE",
        });
    }
    if !(1..=MAX_PREGAME_TICKS).contains(&rules.pregame_ticks) {
        return Err(MatchConfigError::InvalidRules {
            message: "pregame_ticks must be in 1..=MAX_PREGAME_TICKS",
        });
    }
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

/// One accepted order of a seat, as the world takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    /// Which seat gave it.
    pub slot: bota_proto::SlotId,
    /// Which unit it is for, in the simulation's handles. Absent means the
    /// seat's own hero.
    pub unit: Option<bota_proto::EntityId>,
    /// The order itself, in the simulation's handles.
    pub order: bota_proto::Order,
    /// Whether it waits its turn in the unit's queue.
    pub queue: bool,
    /// The number its seat gave it, to answer a refusal with.
    pub seq: u32,
}

impl Command {
    /// The order as the wire tells it.
    pub const fn told(&self) -> bota_proto::SlotOrder {
        bota_proto::SlotOrder {
            slot: self.slot,
            unit: self.unit,
            order: self.order,
            queue: self.queue,
        }
    }

    /// Whether it goes into its unit's queue rather than replace it: given
    /// queued, and of the orders that queue.
    pub const fn queued(&self) -> bool {
        self.queue && bota_core::order_queues(self.order)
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
        source_told_to: EventVisibility,
    },
    AttackLaunched {
        attacker: bota_proto::EntityId,
        target: bota_proto::EntityId,
        visible_to: EventVisibility,
        target_told_to: EventVisibility,
    },
    /// Equipped neutral item state whose public enemy view comes from the
    /// real hero when visible or a visible illusion's frozen bag when fogged,
    /// while own side and full spectators always see the real hero's state.
    NeutralEquipped {
        slot: bota_proto::SlotId,
        team: Team,
        own: Option<crate::game::NeutralEquippedKey>,
        enemy: Option<crate::game::NeutralEquippedKey>,
        visible_to: EventVisibility,
    },
    /// Runtime neutral-slot state whose cooldown expiry and modified mana cost
    /// stay private to the owning side (enemies receive `ready_at: 0` and the
    /// observed body's `enemy_active` / `enemy_nominal_mana_cost` via
    /// `perspective::told_as`).
    NeutralSlotState {
        slot: bota_proto::SlotId,
        team: Team,
        ready_at: u32,
        active: bool,
        mana_cost: i32,
        enemy_active: bool,
        enemy_nominal_mana_cost: i32,
        visible_to: EventVisibility,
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
            Self::NeutralEquipped { slot, own, .. } => match own {
                Some(key) => EventKind::NeutralEquipped {
                    slot: *slot,
                    artifact: key.artifact,
                    enchantment: key.enchantment,
                    enchantment_level: key.enchantment_level,
                    tier: key.tier,
                },
                None => EventKind::NeutralEquipped {
                    slot: *slot,
                    artifact: ItemId(0),
                    enchantment: ItemId(0),
                    enchantment_level: 0,
                    tier: 0,
                },
            },
            Self::NeutralSlotState {
                slot,
                ready_at,
                active,
                mana_cost,
                ..
            } => EventKind::NeutralSlotState {
                slot: *slot,
                ready_at: *ready_at,
                active: *active,
                mana_cost: *mana_cost,
            },
        }
    }

    pub fn visible_to(&self) -> EventVisibility {
        match self {
            Self::Fact { visible_to, .. }
            | Self::ItemUsed { visible_to, .. }
            | Self::AttackLaunched { visible_to, .. }
            | Self::NeutralEquipped { visible_to, .. }
            | Self::NeutralSlotState { visible_to, .. } => *visible_to,
        }
    }

    pub fn source_told_to(&self) -> EventVisibility {
        match self {
            Self::AttackLaunched { visible_to, .. }
            | Self::NeutralEquipped { visible_to, .. }
            | Self::NeutralSlotState { visible_to, .. } => *visible_to,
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
            | Self::NeutralEquipped { .. }
            | Self::NeutralSlotState { .. } => None,
        }
    }

    pub fn tell_to(&mut self, told: EventVisibility) {
        match self {
            Self::AttackLaunched { visible_to, .. }
            | Self::NeutralEquipped { visible_to, .. }
            | Self::NeutralSlotState { visible_to, .. } => *visible_to = told,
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

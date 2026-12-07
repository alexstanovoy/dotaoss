//! Declarative scenario, seat, and match-configuration builders for [`TestServer`].

use std::time::Duration;

use bota_core::{Catalogue, DOTA_ID, rules, rules_for};
use bota_proto::{
    AbilityId, Cheat, DraftedKit, HeroId, ItemId, MapId, MatchRules, ModifierSpec, Pick,
    RulePreset, SlotId, TalentSlot, Team, TickMode, UnitKind, Vec2,
};
use bota_server::game::{
    EconomyEvent as ServerEconomyEvent, MatchConfig, ModifierDuration as ServerModifierDuration,
    OrderDelay as ServerOrderDelay, SpawnCategory as ServerSpawnCategory,
    SpawnModifier as ServerSpawnModifier, SpawnSelector as ServerSpawnSelector,
    SpawnTarget as ServerSpawnTarget,
};

use crate::actor::SeatHandle;
use crate::server::TestServer;
use crate::{
    ARENA_EAST, ARENA_WEST, IntoItem, IntoTalent, duration_to_ticks_ceil, duration_to_ticks_min1,
};

/// Per-seat order delivery latency configured in [`Duration`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SeatDelay {
    /// Minimum delay every order waits.
    pub base: Duration,
    /// Maximum random jitter added on top of `base` (zero disables jitter).
    pub jitter: Duration,
}

impl SeatDelay {
    /// Zero order delay.
    pub const NONE: Self = Self {
        base: Duration::ZERO,
        jitter: Duration::ZERO,
    };

    /// Fixed delay with no jitter.
    #[must_use]
    pub const fn fixed(base: Duration) -> Self {
        Self {
            base,
            jitter: Duration::ZERO,
        }
    }

    /// Fixed delay plus uniform random jitter up to `jitter`.
    #[must_use]
    pub const fn with_jitter(base: Duration, jitter: Duration) -> Self {
        Self { base, jitter }
    }

    fn to_server(self, tick_rate: u16) -> ServerOrderDelay {
        ServerOrderDelay {
            base: duration_to_ticks_ceil(self.base, tick_rate),
            jitter: duration_to_ticks_ceil(self.jitter, tick_rate),
        }
    }
}

/// Group of unit kinds selected by a [`SpawnModifier`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnCategory {
    Hero,
    LaneCreep,
    NeutralCreep,
    Structure,
}

impl SpawnCategory {
    const fn to_server(self) -> ServerSpawnCategory {
        match self {
            Self::Hero => ServerSpawnCategory::Hero,
            Self::LaneCreep => ServerSpawnCategory::LaneCreep,
            Self::NeutralCreep => ServerSpawnCategory::NeutralCreep,
            Self::Structure => ServerSpawnCategory::Structure,
        }
    }
}

/// Exact kind or category targeted by a [`SpawnSelector`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnTarget {
    Kind(UnitKind),
    Category(SpawnCategory),
}

impl SpawnTarget {
    const fn to_server(self) -> ServerSpawnTarget {
        match self {
            Self::Kind(kind) => ServerSpawnTarget::Kind(kind),
            Self::Category(cat) => ServerSpawnTarget::Category(cat.to_server()),
        }
    }
}

/// Which spawned units receive a [`SpawnModifier`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpawnSelector {
    pub team: Option<Team>,
    pub targets: Vec<SpawnTarget>,
}

impl SpawnSelector {
    #[must_use]
    pub fn all() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn team(team: Team) -> Self {
        Self {
            team: Some(team),
            targets: Vec::new(),
        }
    }

    #[must_use]
    pub fn category(category: SpawnCategory) -> Self {
        Self {
            team: None,
            targets: vec![SpawnTarget::Category(category)],
        }
    }

    #[must_use]
    pub fn kind(kind: UnitKind) -> Self {
        Self {
            team: None,
            targets: vec![SpawnTarget::Kind(kind)],
        }
    }

    #[must_use]
    pub fn with_team(mut self, team: Team) -> Self {
        self.team = Some(team);
        self
    }

    #[must_use]
    pub fn with_target(mut self, target: SpawnTarget) -> Self {
        self.targets.push(target);
        self
    }

    fn to_server(&self) -> ServerSpawnSelector {
        ServerSpawnSelector {
            team: self.team,
            targets: self
                .targets
                .iter()
                .copied()
                .map(SpawnTarget::to_server)
                .collect(),
        }
    }
}

/// Lifetime of a [`SpawnModifier`] on each spawned unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModifierDuration {
    /// Lasts until the unit dies; reapplied on respawn.
    MatchLong,
    /// Lasts for a bounded simulation [`Duration`].
    For(Duration),
}

impl ModifierDuration {
    #[track_caller]
    fn to_server(self, tick_rate: u16) -> ServerModifierDuration {
        match self {
            Self::MatchLong => ServerModifierDuration::MatchLong,
            Self::For(duration) => {
                ServerModifierDuration::Ticks(duration_to_ticks_min1(duration, tick_rate))
            }
        }
    }
}

/// Trusted match-setup modifier applied to units as they spawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnModifier {
    pub select: SpawnSelector,
    pub spec: ModifierSpec,
    pub duration: ModifierDuration,
}

impl SpawnModifier {
    #[must_use]
    pub fn match_long(select: SpawnSelector, spec: ModifierSpec) -> Self {
        Self {
            select,
            spec,
            duration: ModifierDuration::MatchLong,
        }
    }

    #[must_use]
    pub fn timed(select: SpawnSelector, spec: ModifierSpec, duration: Duration) -> Self {
        Self {
            select,
            spec,
            duration: ModifierDuration::For(duration),
        }
    }

    #[track_caller]
    fn to_server(&self, tick_rate: u16) -> ServerSpawnModifier {
        ServerSpawnModifier {
            select: self.select.to_server(),
            spec: self.spec,
            duration: self.duration.to_server(tick_rate),
        }
    }
}

/// Scheduled match-setup gold and item grant for a seat at elapsed simulation time `at`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EconomyEvent {
    pub slot: SlotId,
    pub at: Duration,
    pub gold: i32,
    pub items: Vec<ItemId>,
}

impl EconomyEvent {
    #[must_use]
    pub fn gold(slot: SlotId, at: Duration, gold: i32) -> Self {
        Self {
            slot,
            at,
            gold,
            items: Vec::new(),
        }
    }

    #[must_use]
    pub fn items(slot: SlotId, at: Duration, items: Vec<ItemId>) -> Self {
        Self {
            slot,
            at,
            gold: 0,
            items,
        }
    }

    fn to_server(&self, tick_rate: u16) -> ServerEconomyEvent {
        ServerEconomyEvent {
            slot: self.slot,
            tick: duration_to_ticks_ceil(self.at, tick_rate),
            gold: self.gold,
            items: self.items.clone(),
        }
    }
}

#[derive(Clone, Debug)]
enum SetupOp {
    LevelTo(u8),
    Learn(AbilityId, u8),
    MaxAbilities,
    Refresh,
    Talent(TalentSlot),
    Item(ItemId),
    Shard,
    Scepter,
    Gold(i32),
    Facing(Vec2),
}

/// Declarative specification of one seated player in a [`TestServer`] scenario.
#[derive(Clone, Debug)]
pub struct SeatSpec {
    team: Team,
    hero: HeroId,
    pos: Option<Vec2>,
    setup: Vec<SetupOp>,
}

impl SeatSpec {
    #[must_use]
    pub fn radiant(hero: HeroId) -> Self {
        Self::new(Team::Radiant, hero)
    }

    #[must_use]
    pub fn dire(hero: HeroId) -> Self {
        Self::new(Team::Dire, hero)
    }

    #[must_use]
    pub fn new(team: Team, hero: HeroId) -> Self {
        Self {
            team,
            hero,
            pos: None,
            setup: Vec::new(),
        }
    }

    #[must_use]
    pub fn at(mut self, pos: Vec2) -> Self {
        self.pos = Some(pos);
        self
    }

    /// Target hero level (e.g. `15` adds 14 levels from level 1).
    #[must_use]
    pub fn level(mut self, level: u8) -> Self {
        self.setup.push(SetupOp::LevelTo(level));
        self
    }

    #[must_use]
    pub fn learn(mut self, ability: AbilityId, ranks: u8) -> Self {
        self.setup.push(SetupOp::Learn(ability, ranks));
        self
    }

    #[must_use]
    pub fn max_abilities(mut self) -> Self {
        self.setup.push(SetupOp::MaxAbilities);
        self
    }

    #[must_use]
    pub fn refresh(mut self) -> Self {
        self.setup.push(SetupOp::Refresh);
        self
    }

    /// Learns a talent specified as [`TalentSlot`], [`bota_core::Talent`], or Dota talent key.
    #[track_caller]
    #[must_use]
    pub fn talent(mut self, talent: impl IntoTalent) -> Self {
        self.setup
            .push(SetupOp::Talent(talent.resolve_talent(self.hero)));
        self
    }

    #[track_caller]
    #[must_use]
    pub fn item(mut self, item: impl IntoItem) -> Self {
        self.setup.push(SetupOp::Item(item.resolve_item()));
        self
    }

    #[must_use]
    pub fn shard(mut self) -> Self {
        self.setup.push(SetupOp::Shard);
        self
    }

    #[must_use]
    pub fn scepter(mut self) -> Self {
        self.setup.push(SetupOp::Scepter);
        self
    }

    /// Sets this seat's unspent gold to `amount` during scenario staging.
    #[must_use]
    pub fn gold(mut self, amount: i32) -> Self {
        self.setup.push(SetupOp::Gold(amount));
        self
    }

    /// Turns this hero to face `toward` (preserving its staged position) during setup.
    #[must_use]
    pub fn facing(mut self, toward: Vec2) -> Self {
        self.setup.push(SetupOp::Facing(toward));
        self
    }
}

type RuleEdit = Box<dyn FnOnce(&mut MatchRules)>;

/// Fluent builder for a deterministic black-box [`TestServer`].
///
/// Defaults match real Dota rules (real fog of war, creeps enabled, mortal heroes) unless
/// opted out via explicit methods like [`Self::no_creeps`], [`Self::all_vision`], or
/// [`Self::arena_defaults`].
pub struct ScenarioBuilder {
    map: MapId,
    preset: RulePreset,
    rule_edits: Vec<RuleEdit>,
    seed: u64,
    master_key: Option<[u8; 32]>,
    cheats: bool,
    disable_creeps: bool,
    all_vision: Option<bool>,
    wtf: Option<bool>,
    neutral_items: bool,
    immortal_heroes: bool,
    immortal_structures: bool,
    recorded: bool,
    spectator: bool,
    clear_fountain_linger: bool,
    delays: Option<Vec<SeatDelay>>,
    seat_delays: Vec<(usize, SeatDelay)>,
    spawn_modifiers: Vec<SpawnModifier>,
    starting_gold_lost: Vec<(SlotId, i32)>,
    economy_events: Vec<EconomyEvent>,
    catalogue: Catalogue,
    ability_draft: Option<Vec<DraftedKit>>,
    death_limit_override: Option<u16>,
    fixed_respawn_override: Option<Duration>,
    at_game_time: Option<u32>,
    time_of_day: Option<bool>,
    facing_each_other: bool,
}

impl Default for ScenarioBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl ScenarioBuilder {
    #[must_use]
    pub fn new() -> Self {
        Self {
            map: DOTA_ID,
            preset: RulePreset::Default,
            rule_edits: Vec::new(),
            seed: 7,
            master_key: None,
            cheats: true,
            disable_creeps: false,
            all_vision: None,
            wtf: None,
            neutral_items: false,
            immortal_heroes: false,
            immortal_structures: true,
            recorded: false,
            spectator: false,
            clear_fountain_linger: true,
            delays: None,
            seat_delays: Vec::new(),
            spawn_modifiers: Vec::new(),
            starting_gold_lost: Vec::new(),
            economy_events: Vec::new(),
            catalogue: Catalogue::FULL,
            ability_draft: None,
            death_limit_override: None,
            fixed_respawn_override: None,
            at_game_time: None,
            time_of_day: None,
            facing_each_other: false,
        }
    }

    #[must_use]
    pub fn map(mut self, map: MapId) -> Self {
        self.map = map;
        self
    }

    #[must_use]
    pub fn preset(mut self, preset: RulePreset) -> Self {
        self.preset = preset;
        self
    }

    #[must_use]
    pub fn game_mode(self, preset: RulePreset) -> Self {
        self.preset(preset)
    }

    #[must_use]
    pub fn rule(mut self, edit: impl FnOnce(&mut MatchRules) + 'static) -> Self {
        self.rule_edits.push(Box::new(edit));
        self
    }

    #[must_use]
    pub fn seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }

    #[must_use]
    pub fn master_key(mut self, key: [u8; 32]) -> Self {
        self.master_key = Some(key);
        self
    }

    #[must_use]
    pub fn cheats(mut self, on: bool) -> Self {
        self.cheats = on;
        self
    }

    #[must_use]
    pub fn no_creeps(mut self) -> Self {
        self.disable_creeps = true;
        self
    }

    #[must_use]
    pub fn all_vision(mut self, on: bool) -> Self {
        self.all_vision = Some(on);
        self
    }

    #[must_use]
    pub fn with_fog(self) -> Self {
        self.all_vision(false)
    }

    /// Enables or disables global WTF mode (zero cooldown / zero mana cost) after match start.
    #[must_use]
    pub fn wtf(mut self, on: bool) -> Self {
        self.wtf = Some(on);
        self
    }

    #[must_use]
    pub fn neutral_items(mut self, on: bool) -> Self {
        self.neutral_items = on;
        self
    }

    #[must_use]
    pub fn immortal_heroes(mut self, on: bool) -> Self {
        self.immortal_heroes = on;
        self
    }

    #[must_use]
    pub fn immortal_structures(mut self, on: bool) -> Self {
        self.immortal_structures = on;
        self
    }

    #[must_use]
    pub fn with_replay_parity(mut self) -> Self {
        self.recorded = true;
        self
    }

    /// Validates a fogless full-map [`bota_client_core::ClientSession::spectator`] on every step.
    #[must_use]
    pub fn with_spectator(mut self) -> Self {
        self.spectator = true;
        self
    }

    #[must_use]
    pub fn keep_fountain_linger(mut self) -> Self {
        self.clear_fountain_linger = false;
        self
    }

    /// Sets per-seat order delays matching the seat roster length.
    #[must_use]
    pub fn delays(mut self, delays: Vec<SeatDelay>) -> Self {
        self.delays = Some(delays);
        self
    }

    /// Configures fixed order latency for one seat by zero-based seat index.
    #[must_use]
    pub fn order_delay(mut self, seat_idx: usize, delay: Duration) -> Self {
        self.seat_delays.push((seat_idx, SeatDelay::fixed(delay)));
        self
    }

    /// Configures order latency plus uniform random jitter for one seat by zero-based seat index.
    #[must_use]
    pub fn order_delay_with_jitter(
        mut self,
        seat_idx: usize,
        base: Duration,
        jitter: Duration,
    ) -> Self {
        self.seat_delays
            .push((seat_idx, SeatDelay::with_jitter(base, jitter)));
        self
    }

    #[must_use]
    pub fn spawn_modifiers(mut self, modifiers: Vec<SpawnModifier>) -> Self {
        self.spawn_modifiers = modifiers;
        self
    }

    #[must_use]
    pub fn starting_gold_lost(mut self, lost: Vec<(SlotId, i32)>) -> Self {
        self.starting_gold_lost = lost;
        self
    }

    #[must_use]
    pub fn economy_events(mut self, events: Vec<EconomyEvent>) -> Self {
        self.economy_events = events;
        self
    }

    #[must_use]
    pub fn catalogue(mut self, catalogue: Catalogue) -> Self {
        self.catalogue = catalogue;
        self
    }

    #[must_use]
    pub fn ability_draft(mut self, kits: Vec<DraftedKit>) -> Self {
        self.ability_draft = Some(kits);
        self
    }

    #[must_use]
    pub fn death_limit(mut self, limit: u16) -> Self {
        self.death_limit_override = Some(limit);
        self
    }

    /// Overrides hero respawn duration to a fixed [`Duration`].
    #[must_use]
    pub fn fixed_respawn(mut self, duration: Duration) -> Self {
        self.fixed_respawn_override = Some(duration);
        self
    }

    /// Advances the post-horn Dota game clock to `secs` seconds during setup.
    #[must_use]
    pub fn at_game_time(mut self, secs: u32) -> Self {
        self.at_game_time = Some(secs);
        self
    }

    /// Sets the global time-of-day cycle to night during setup.
    #[must_use]
    pub fn night(mut self) -> Self {
        self.time_of_day = Some(true);
        self
    }

    /// Sets the global time-of-day cycle to day during setup.
    #[must_use]
    pub fn day(mut self) -> Self {
        self.time_of_day = Some(false);
        self
    }

    /// Turns staged heroes to face their opposing counterpart (or nearest opposing hero) after placement.
    #[must_use]
    pub fn facing_each_other(mut self) -> Self {
        self.facing_each_other = true;
        self
    }

    /// Explicit opt-in arena defaults: `no_creeps`, `all_vision(true)`, `neutral_items(true)`,
    /// mortal heroes, immortal structures.
    #[must_use]
    pub fn arena_defaults(mut self) -> Self {
        self.disable_creeps = true;
        self.all_vision = Some(true);
        self.neutral_items = true;
        self.immortal_heroes = false;
        self.immortal_structures = true;
        self
    }

    /// Locks in a fixed-size seat roster so [`SeatedBuilder::build`] returns `(TestServer, [SeatHandle; N])`.
    #[must_use]
    pub fn seats<const N: usize>(self, seats: [SeatSpec; N]) -> SeatedBuilder<N> {
        SeatedBuilder {
            builder: self,
            seats,
        }
    }

    /// Locks in a dynamic seat roster so [`DynSeatedBuilder::build`] returns `(TestServer, Vec<SeatHandle>)`.
    #[must_use]
    pub fn seats_vec(self, seats: Vec<SeatSpec>) -> DynSeatedBuilder {
        DynSeatedBuilder {
            builder: self,
            seats,
        }
    }

    #[track_caller]
    fn build_seats(self, seats: &[SeatSpec]) -> (TestServer, Vec<SeatHandle>) {
        assert!(
            !seats.is_empty(),
            "bota_testkit: scenario requires at least one seat"
        );
        if !self.cheats {
            let mut offenders = Vec::new();
            if self.disable_creeps {
                offenders.push("no_creeps");
            }
            if self.all_vision.is_some() {
                offenders.push("all_vision/with_fog");
            }
            if self.wtf.is_some() {
                offenders.push("wtf");
            }
            if self.at_game_time.is_some() {
                offenders.push("at_game_time");
            }
            if self.time_of_day.is_some() {
                offenders.push("day/night");
            }
            if self.facing_each_other {
                offenders.push("facing_each_other");
            }
            if seats.iter().any(|s| s.pos.is_some()) {
                offenders.push("SeatSpec::at");
            }
            if seats.iter().any(|s| !s.setup.is_empty()) {
                offenders.push("SeatSpec setup ops (level/learn/item/gold/facing/...)");
            }
            assert!(
                offenders.is_empty(),
                "bota_testkit: cheat-dependent builder options {:?} cannot be combined with `.cheats(false)`",
                offenders
            );
        }

        let tick_rate = u16::try_from(rules::TICKS_PER_SECOND).expect("tick rate fits u16");
        let mut match_rules = rules_for(self.map, self.preset);
        for edit in self.rule_edits {
            edit(&mut match_rules);
        }
        let picks: Vec<Pick> = seats
            .iter()
            .enumerate()
            .map(|(slot, spec)| Pick {
                slot: SlotId(u8::try_from(slot).expect("seat slot fits u8")),
                team: spec.team,
                hero: spec.hero,
            })
            .collect();
        let master_key = self.master_key.unwrap_or_else(|| {
            let mut key = [0u8; 32];
            for (i, chunk) in key.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                *chunk = self.seed.wrapping_add(i as u64).to_le_bytes();
            }
            key
        });

        let mut delays: Vec<ServerOrderDelay> = match self.delays {
            Some(list) => {
                assert_eq!(
                    list.len(),
                    seats.len(),
                    "bota_testkit: SeatDelay count ({}) must match seat count ({})",
                    list.len(),
                    seats.len()
                );
                list.into_iter().map(|d| d.to_server(tick_rate)).collect()
            }
            None => vec![ServerOrderDelay::NONE; seats.len()],
        };
        for (seat_idx, delay) in self.seat_delays {
            assert!(
                seat_idx < seats.len(),
                "bota_testkit: order_delay seat index {seat_idx} out of range (seat count {})",
                seats.len()
            );
            delays[seat_idx] = delay.to_server(tick_rate);
        }

        let spawn_modifiers = self
            .spawn_modifiers
            .iter()
            .map(|m| m.to_server(tick_rate))
            .collect();
        let economy_events = self
            .economy_events
            .iter()
            .map(|ev| ev.to_server(tick_rate))
            .collect();
        let fixed_respawn_override = self
            .fixed_respawn_override
            .map(|dur| duration_to_ticks_min1(dur, tick_rate));

        let cfg = MatchConfig {
            match_id: self.seed,
            master_key,
            stream: self.seed,
            picks,
            map: self.map,
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 150,
            cheats: self.cheats,
            skip_fountain_linger: false,
            spawn_modifiers,
            immortal_structures: self.immortal_structures,
            immortal_heroes: self.immortal_heroes,
            starting_gold_lost: self.starting_gold_lost,
            rules: match_rules,
            catalogue: self.catalogue,
            economy_events,
            neutral_items: self.neutral_items,
            death_limit_override: self.death_limit_override,
            fixed_respawn_override,
        };
        let (mut server, handles) = TestServer::start_internal(
            &cfg,
            self.ability_draft.as_deref(),
            &delays,
            self.recorded,
            self.spectator,
        );

        if self.cheats {
            let delay_budget = |seat_idx: usize| -> u32 {
                delays[seat_idx]
                    .base
                    .saturating_add(delays[seat_idx].jitter)
            };
            let max_delay_all = delays
                .iter()
                .map(|d| d.base.saturating_add(d.jitter))
                .max()
                .unwrap_or(0);
            let flush_seat = |srv: &mut TestServer, seat_idx: usize| {
                let d = delay_budget(seat_idx);
                if d > 0 {
                    srv.step_ticks(d);
                }
            };

            if self.disable_creeps {
                server.world_cheat(Cheat::CreepSpawning { on: false });
            }
            if let Some(vision) = self.all_vision {
                server.all_vision(vision);
            }
            if let Some(wtf) = self.wtf {
                server.wtf(wtf);
            }
            flush_seat(&mut server, 0);

            let any_placed = seats.iter().any(|spec| spec.pos.is_some());
            for (i, spec) in seats.iter().enumerate() {
                if let Some(pos) = spec.pos {
                    server.hero(handles[i]).at(pos);
                    flush_seat(&mut server, i);
                }
            }
            if any_placed && self.clear_fountain_linger {
                let linger_ticks = rules::FOUNTAIN_HEAL_LINGER_TICKS + 2;
                server.step_ticks(linger_ticks);
            }
            for (i, spec) in seats.iter().enumerate() {
                let h = handles[i];
                for op in &spec.setup {
                    match *op {
                        SetupOp::LevelTo(lvl) => {
                            server.hero(h).level(lvl);
                        }
                        SetupOp::Learn(ab, ranks) => {
                            server.hero(h).learn(ab, ranks);
                        }
                        SetupOp::MaxAbilities => {
                            server.hero(h).max_abilities();
                        }
                        SetupOp::Refresh => {
                            server.hero(h).refresh();
                        }
                        SetupOp::Talent(slot) => {
                            server.hero(h).talent(slot);
                        }
                        SetupOp::Item(id) => {
                            server.hero(h).item(id);
                        }
                        SetupOp::Shard => {
                            server.hero(h).shard();
                        }
                        SetupOp::Scepter => {
                            server.hero(h).scepter();
                        }
                        SetupOp::Gold(amount) => {
                            server.hero(h).set_gold(amount);
                        }
                        SetupOp::Facing(toward) => {
                            server.hero(h).face_toward(toward);
                        }
                    }
                    flush_seat(&mut server, i);
                }
            }
            if self.facing_each_other && handles.len() >= 2 {
                let positions: Vec<(SeatHandle, Vec2)> = handles
                    .iter()
                    .copied()
                    .filter_map(|h| server.try_view(h).map(|v| (h, v.pos)))
                    .collect();
                for &(h, pos) in &positions {
                    let target = positions
                        .iter()
                        .copied()
                        .filter(|&(other, _)| other != h && other.team != h.team)
                        .min_by_key(|&(_, other_pos)| pos.distance_squared(other_pos))
                        .or_else(|| {
                            positions
                                .iter()
                                .copied()
                                .filter(|&(other, _)| other != h)
                                .min_by_key(|&(_, other_pos)| pos.distance_squared(other_pos))
                        });
                    if let Some((_, toward)) = target {
                        server.hero(h).face_toward(toward);
                        flush_seat(&mut server, h.index());
                    }
                }
            }
            if let Some(secs) = self.at_game_time {
                server.set_game_time(secs);
                flush_seat(&mut server, 0);
            }
            if let Some(night) = self.time_of_day {
                server.time_of_day(night);
                flush_seat(&mut server, 0);
            }
            if max_delay_all > 0 {
                server.step_ticks(max_delay_all);
            }
            server.clear_events();
        }
        (server, handles)
    }
}

/// Builder stage holding a fixed-size seat roster `[SeatSpec; N]`.
pub struct SeatedBuilder<const N: usize> {
    builder: ScenarioBuilder,
    seats: [SeatSpec; N],
}

impl<const N: usize> SeatedBuilder<N> {
    #[track_caller]
    #[must_use]
    pub fn build(self) -> (TestServer, [SeatHandle; N]) {
        let (server, handles) = self.builder.build_seats(&self.seats);
        let arr: [SeatHandle; N] = handles.try_into().expect("seat handle count matches N");
        (server, arr)
    }
}

/// Builder stage holding a dynamic seat roster `Vec<SeatSpec>`.
pub struct DynSeatedBuilder {
    builder: ScenarioBuilder,
    seats: Vec<SeatSpec>,
}

impl DynSeatedBuilder {
    #[track_caller]
    #[must_use]
    pub fn build(self) -> (TestServer, Vec<SeatHandle>) {
        self.builder.build_seats(&self.seats)
    }
}

impl TestServer {
    /// Entry point for declarative scenario construction.
    #[must_use]
    pub fn builder() -> ScenarioBuilder {
        ScenarioBuilder::new()
    }

    /// Standard 1v1 arena duel on `DOTA_ID`: Radiant at [`ARENA_WEST`], Dire at [`ARENA_EAST`],
    /// creeps disabled, `all_vision(true)`, `neutral_items(true)`, fountain linger cleared.
    #[track_caller]
    #[must_use]
    pub fn arena_duel(radiant: HeroId, dire: HeroId) -> (Self, [SeatHandle; 2]) {
        Self::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(radiant).at(ARENA_WEST),
                SeatSpec::dire(dire).at(ARENA_EAST),
            ])
            .build()
    }
}

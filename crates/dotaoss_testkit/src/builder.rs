//! Declarative scenario, seat, and match-configuration builders for [`TestServer`].

#[cfg(feature = "parity")]
use std::path::PathBuf;
use std::time::Duration;

use dotaoss_core::{Catalogue, DOTA_ID, rules_for, rules_for_rate};
use dotaoss_proto::{
    AbilityId, Cheat, ControlKind, DraftedKit, HeroId, ItemId, MapId, MatchRules, ModifierSpec,
    Pick, RulePreset, SlotId, TalentSlot, Team, TickMode, TickRate, UnitKind, Vec2,
};
use dotaoss_sim::{
    EconomyEvent as ServerEconomyEvent, MatchConfig, ModifierDuration as ServerModifierDuration,
    OrderDelay as ServerOrderDelay, SpawnCategory as ServerSpawnCategory,
    SpawnModifier as ServerSpawnModifier, SpawnSelector as ServerSpawnSelector,
    SpawnTarget as ServerSpawnTarget,
};

use crate::actor::SeatHandle;
use crate::combat::{arena_east, arena_offset};
use crate::server::TestServer;
use crate::vscript::ir::DotaBugRef;
use crate::{
    ARENA_EAST, ARENA_WEST, DurationExt, IntoItem, IntoTalent, duration_to_ticks_ceil,
    duration_to_ticks_min1,
};

/// Concise alias for [`SeatSpec`] used in [`TestServer::arena`].
pub type Seat = SeatSpec;

/// Per-seat order delivery latency configured in [`Duration`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SeatDelay {
    pub base: Duration,
    pub jitter: Duration,
}

impl SeatDelay {
    pub const NONE: Self = Self {
        base: Duration::ZERO,
        jitter: Duration::ZERO,
    };

    #[must_use]
    pub const fn fixed(base: Duration) -> Self {
        Self {
            base,
            jitter: Duration::ZERO,
        }
    }

    fn to_server(self, tick_rate: TickRate) -> ServerOrderDelay {
        ServerOrderDelay {
            base: duration_to_ticks_ceil(self.base, tick_rate),
            jitter: duration_to_ticks_ceil(self.jitter, tick_rate),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnCategory {
    Hero,
    LaneCreep,
    NeutralCreep,
    Structure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnTarget {
    Kind(UnitKind),
    Category(SpawnCategory),
}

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

    fn to_server(&self) -> ServerSpawnSelector {
        ServerSpawnSelector {
            team: self.team,
            targets: self
                .targets
                .iter()
                .map(|&t| match t {
                    SpawnTarget::Kind(k) => ServerSpawnTarget::Kind(k),
                    SpawnTarget::Category(c) => ServerSpawnTarget::Category(match c {
                        SpawnCategory::Hero => ServerSpawnCategory::Hero,
                        SpawnCategory::LaneCreep => ServerSpawnCategory::LaneCreep,
                        SpawnCategory::NeutralCreep => ServerSpawnCategory::NeutralCreep,
                        SpawnCategory::Structure => ServerSpawnCategory::Structure,
                    }),
                })
                .collect(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModifierDuration {
    MatchLong,
    For(Duration),
}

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
    fn to_server(&self, tick_rate: TickRate) -> ServerSpawnModifier {
        let duration = match self.duration {
            ModifierDuration::MatchLong => ServerModifierDuration::MatchLong,
            ModifierDuration::For(d) => {
                ServerModifierDuration::Ticks(duration_to_ticks_min1(d, tick_rate))
            }
        };
        ServerSpawnModifier {
            select: self.select.to_server(),
            spec: self.spec,
            duration,
        }
    }
}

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
    fn to_server(&self, tick_rate: TickRate) -> ServerEconomyEvent {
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
    Pools(u8, u8),
    Vitals(Option<i32>, Option<i32>),
    Neutral(u8, ItemId, Option<ItemId>, bool),
    NoAutoAttack,
    Disarmed,
    Held,
}

/// Declarative specification of one seated player in a [`TestServer`] scenario.
#[derive(Clone, Debug)]
pub struct SeatSpec {
    team: Team,
    hero: HeroId,
    pos: Option<Vec2>,
    teleport_requires_halt: bool,
    setup: Vec<SetupOp>,
}

macro_rules! seat_ops {
    ($( $name:ident ( $( $arg:ident : $ty:ty ),* ) => $expr:expr ),* $(,)?) => {
        $(
            #[must_use]
            pub fn $name(mut self, $( $arg : $ty ),*) -> Self {
                self.setup.push($expr);
                self
            }
        )*
    };
}

impl SeatSpec {
    #[must_use]
    pub fn rad(hero: HeroId) -> Self {
        Self::new(Team::Radiant, hero)
    }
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
            teleport_requires_halt: true,
            setup: Vec::new(),
        }
    }
    /// The seat's "Teleports Require Hold/Stop to Cancel" option, a setting of Dota's client.
    ///
    /// - `true` (default, as in Dota): an order given while its unit channels a teleport is sent
    ///   to wait for it. The oracle spawns the hero owned by a bot seat.
    /// - `false`: such an order cancels the teleport. The oracle spawns the hero ownerless
    ///   (`CreateUnitByName(..., nil, nil, team)`), which cancels teleport channels on incoming
    ///   orders in live Dota 7.42a without a no-op convar.
    #[must_use]
    pub fn teleport_requires_halt(mut self, enabled: bool) -> Self {
        self.teleport_requires_halt = enabled;
        self
    }
    #[must_use]
    pub fn at(mut self, pos: Vec2) -> Self {
        self.pos = Some(pos);
        self
    }
    #[must_use]
    pub fn east(self, dx: i32) -> Self {
        self.at(arena_east(dx))
    }
    #[must_use]
    pub fn offset(self, dx: i32, dy: i32) -> Self {
        self.at(arena_offset(dx, dy))
    }

    seat_ops!(
        level(level: u8) => SetupOp::LevelTo(level),
        learn(ability: AbilityId, ranks: u8) => SetupOp::Learn(ability, ranks),
        max_abilities() => SetupOp::MaxAbilities,
        refresh() => SetupOp::Refresh,
        shard() => SetupOp::Shard,
        scepter() => SetupOp::Scepter,
        gold(amount: i32) => SetupOp::Gold(amount),
        facing(toward: Vec2) => SetupOp::Facing(toward),
        pools(hp_pct: u8, mp_pct: u8) => SetupOp::Pools(hp_pct, mp_pct),
        vitals(hp: i32, mana: i32) => SetupOp::Vitals(Some(hp), Some(mana)),
        hp(hp: i32) => SetupOp::Vitals(Some(hp), None),
        mana(mana: i32) => SetupOp::Vitals(None, Some(mana)),
        no_auto_attack() => SetupOp::NoAutoAttack,
        disarmed() => SetupOp::Disarmed,
        held() => SetupOp::Held,
    );

    /// Suppresses idle/hold auto-attack acquisition and stops the hero without applying fake
    /// `StatusFlags::DISARMED`. Explicit `attack()` orders, taunts, and duels still attack.
    #[must_use]
    pub fn passive(self) -> Self {
        self.no_auto_attack().held()
    }

    #[must_use]
    pub fn skills(mut self, pairs: &[(AbilityId, u8)]) -> Self {
        self.setup
            .extend(pairs.iter().map(|&(ab, r)| SetupOp::Learn(ab, r)));
        self
    }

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

    #[track_caller]
    #[must_use]
    pub fn items<I: IntoItem>(mut self, items: impl IntoIterator<Item = I>) -> Self {
        self.setup
            .extend(items.into_iter().map(|i| SetupOp::Item(i.resolve_item())));
        self
    }

    #[track_caller]
    #[must_use]
    pub fn neutral(self, tier: u8, artifact: impl IntoItem, enchantment: Option<ItemId>) -> Self {
        self.push_neutral(tier, artifact, enchantment, false)
    }

    #[track_caller]
    #[must_use]
    pub fn neutral_curio(
        self,
        tier: u8,
        artifact: impl IntoItem,
        enchantment: Option<ItemId>,
    ) -> Self {
        self.push_neutral(tier, artifact, enchantment, true)
    }

    #[track_caller]
    fn push_neutral(
        mut self,
        tier: u8,
        artifact: impl IntoItem,
        enchantment: Option<ItemId>,
        curio: bool,
    ) -> Self {
        self.setup.push(SetupOp::Neutral(
            tier,
            artifact.resolve_item(),
            enchantment,
            curio,
        ));
        self
    }

    pub(crate) const fn team_value(&self) -> Team {
        self.team
    }
    pub(crate) const fn hero_value(&self) -> HeroId {
        self.hero
    }
    pub(crate) const fn pos_value(&self) -> Option<Vec2> {
        self.pos
    }
    pub(crate) const fn teleport_requires_halt_value(&self) -> bool {
        self.teleport_requires_halt
    }
    pub(crate) fn has_neutral_curio(&self) -> bool {
        self.setup
            .iter()
            .rev()
            .find_map(|op| match *op {
                SetupOp::Neutral(_, _, _, curio) => Some(curio),
                _ => None,
            })
            .unwrap_or(false)
    }
    pub(crate) fn is_held(&self) -> bool {
        self.setup.iter().any(|op| matches!(op, SetupOp::Held))
    }
    pub(crate) fn is_no_auto_attack(&self) -> bool {
        self.setup
            .iter()
            .any(|op| matches!(op, SetupOp::NoAutoAttack))
    }
    pub(crate) fn is_disarmed(&self) -> bool {
        self.setup.iter().any(|op| matches!(op, SetupOp::Disarmed))
    }
    pub(crate) fn talent_slots(&self) -> Vec<TalentSlot> {
        self.setup
            .iter()
            .filter_map(|op| match *op {
                SetupOp::Talent(slot) => Some(slot),
                _ => None,
            })
            .collect()
    }
}

type RuleEdit = Box<dyn FnOnce(&mut MatchRules)>;

/// Fluent builder for a deterministic black-box [`TestServer`].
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
    #[cfg(feature = "parity")]
    dump_replay_dir: Option<PathBuf>,
    clear_fountain_linger: bool,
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
    passive_all: bool,
    no_auto_attack_all: bool,
    expected_dota_bug: Option<DotaBugRef>,
}

impl Default for ScenarioBuilder {
    fn default() -> Self {
        Self::new()
    }
}

macro_rules! builder_setters {
    (
        val: [ $( $vf:ident : $vt:ty ),* $(,)? ],
        opt: [ $( $om:ident => $of:ident : $ot:ty ),* $(,)? ],
        flag: [ $( $fm:ident => $ff:ident = $fv:expr ),* $(,)? ],
    ) => {
        $(
            #[must_use]
            pub fn $vf(mut self, val: $vt) -> Self {
                self.$vf = val;
                self
            }
        )*
        $(
            #[must_use]
            pub fn $om(mut self, val: $ot) -> Self {
                self.$of = Some(val);
                self
            }
        )*
        $(
            #[must_use]
            pub fn $fm(mut self) -> Self {
                self.$ff = $fv;
                self
            }
        )*
    };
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
            #[cfg(feature = "parity")]
            dump_replay_dir: None,
            clear_fountain_linger: true,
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
            passive_all: false,
            no_auto_attack_all: false,
            expected_dota_bug: None,
        }
    }

    /// Marks this scenario as asserting an intended rule where Valve's Dota 7.42a currently has a
    /// known bug. In `DotaOSS` (`cargo test`), the test MUST PASS; in live Dota 7.42a VScript,
    /// failure is classified as `xfail` and passing is flagged as `xpass`.
    #[must_use]
    pub fn expect_dota_bug(mut self, id: impl Into<String>, reason: impl Into<String>) -> Self {
        self.expected_dota_bug = Some(DotaBugRef::new(id, reason));
        self
    }

    builder_setters!(
        val: [
            map: MapId,
            preset: RulePreset,
            seed: u64,
            cheats: bool,
            neutral_items: bool,
            immortal_heroes: bool,
            immortal_structures: bool,
            spawn_modifiers: Vec<SpawnModifier>,
            starting_gold_lost: Vec<(SlotId, i32)>,
            economy_events: Vec<EconomyEvent>,
            catalogue: Catalogue,
        ],
        opt: [
            master_key => master_key: [u8; 32],
            all_vision => all_vision: bool,
            wtf => wtf: bool,
            ability_draft => ability_draft: Vec<DraftedKit>,
            death_limit => death_limit_override: u16,
            fixed_respawn => fixed_respawn_override: Duration,
            at_game_time => at_game_time: u32,
        ],
        flag: [
            no_creeps => disable_creeps = true,
            with_fog => all_vision = Some(false),
            with_replay_parity => recorded = true,
            with_spectator => spectator = true,
            keep_fountain_linger => clear_fountain_linger = false,
            night => time_of_day = Some(true),
            day => time_of_day = Some(false),
            facing_each_other => facing_each_other = true,
            passive => passive_all = true,
            no_auto_attack => no_auto_attack_all = true,
        ],
    );

    /// Overrides [`crate::DUMP_REPLAY_DIR_ENV`] for this scenario, writing its deterministic
    /// spectator `.drp` replay into `dir` on normal [`TestServer`] drop (or explicit
    /// [`TestServer::dump_replay`]).
    #[cfg(feature = "parity")]
    #[must_use]
    pub fn dump_replay_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.dump_replay_dir = Some(dir.into());
        self
    }

    #[must_use]
    pub fn rule(mut self, edit: impl FnOnce(&mut MatchRules) + 'static) -> Self {
        self.rule_edits.push(Box::new(edit));
        self
    }

    #[must_use]
    pub fn order_delay(mut self, seat_idx: usize, delay: Duration) -> Self {
        self.seat_delays.push((seat_idx, SeatDelay::fixed(delay)));
        self
    }

    #[must_use]
    pub fn arena_defaults(mut self) -> Self {
        self.disable_creeps = true;
        self.all_vision = Some(true);
        self.neutral_items = true;
        self.immortal_heroes = false;
        self.immortal_structures = true;
        self
    }

    #[must_use]
    pub fn seats<const N: usize>(self, seats: [SeatSpec; N]) -> SeatedBuilder<N> {
        SeatedBuilder {
            builder: self,
            seats,
        }
    }

    #[must_use]
    pub fn seats_vec(self, seats: Vec<SeatSpec>) -> DynSeatedBuilder {
        DynSeatedBuilder {
            builder: self,
            seats,
        }
    }

    #[track_caller]
    fn build_seats(
        self,
        kits: &'static dotaoss_sim::KitCalls,
        seats: &[SeatSpec],
    ) -> (TestServer, Vec<SeatHandle>) {
        assert!(
            !seats.is_empty(),
            "dotaoss_testkit: scenario requires at least one seat"
        );
        if !self.cheats {
            let offenders: Vec<&str> = [
                (self.disable_creeps, "no_creeps"),
                (self.all_vision.is_some(), "all_vision/with_fog"),
                (self.wtf.is_some(), "wtf"),
                (self.at_game_time.is_some(), "at_game_time"),
                (self.time_of_day.is_some(), "day/night"),
                (self.facing_each_other, "facing_each_other"),
                (self.passive_all, "passive"),
                (self.no_auto_attack_all, "no_auto_attack"),
                (seats.iter().any(|s| s.pos.is_some()), "SeatSpec::at"),
                (
                    seats.iter().any(|s| !s.setup.is_empty()),
                    "SeatSpec setup ops",
                ),
            ]
            .into_iter()
            .filter_map(|(flag, name)| flag.then_some(name))
            .collect();
            assert!(
                offenders.is_empty(),
                "dotaoss_testkit: cheat-dependent builder options {offenders:?} cannot be combined with `.cheats(false)`"
            );
        }

        let has_rule_edits = !self.rule_edits.is_empty();
        let has_delays = !self.seat_delays.is_empty();
        let has_economy_or_spawn_mods = !self.economy_events.is_empty()
            || !self.starting_gold_lost.is_empty()
            || !self.spawn_modifiers.is_empty();
        let has_ability_draft = self.ability_draft.is_some();

        let picks: Vec<Pick> = seats
            .iter()
            .enumerate()
            .map(|(slot, spec)| Pick {
                slot: SlotId::new(u8::try_from(slot).expect("seat slot fits u8"))
                    .expect("seat slot within bounds"),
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
        let any_placed = seats.iter().any(|spec| spec.pos.is_some());
        let any_neutral = seats
            .iter()
            .any(|s| s.setup.iter().any(|op| matches!(op, SetupOp::Neutral(..))));
        let mut cfg = MatchConfig {
            match_id: self.seed,
            master_key,
            stream: self.seed,
            picks,
            map: self.map,
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 150,
            cheats: self.cheats,
            spawn_modifiers: Vec::new(),
            immortal_structures: self.immortal_structures,
            immortal_heroes: self.immortal_heroes,
            starting_gold_lost: self.starting_gold_lost,
            rules: rules_for(self.map, self.preset),
            catalogue: self.catalogue,
            economy_events: Vec::new(),
            neutral_items: self.neutral_items || any_neutral,
            death_limit_override: self.death_limit_override,
            fixed_respawn_override: None,
            skip_fountain_linger: self.cheats && any_placed && self.clear_fountain_linger,
        };
        // Resolve game durations from the server's settings. The lockstep acknowledgement
        // timeout is on the host's scheduling clock.
        let tick_rate = cfg
            .info()
            .tick_rate()
            .expect("valid game rate in match config");
        cfg.rules = rules_for_rate(self.map, self.preset, tick_rate);
        for edit in self.rule_edits {
            edit(&mut cfg.rules);
        }
        cfg.spawn_modifiers = self
            .spawn_modifiers
            .iter()
            .map(|m| m.to_server(tick_rate))
            .collect();
        cfg.economy_events = self
            .economy_events
            .iter()
            .map(|event| event.to_server(tick_rate))
            .collect();
        cfg.fixed_respawn_override = self
            .fixed_respawn_override
            .map(|delay| duration_to_ticks_min1(delay, tick_rate));
        let mut delays = vec![ServerOrderDelay::NONE; seats.len()];
        for (seat_idx, delay) in self.seat_delays {
            assert!(
                seat_idx < seats.len(),
                "dotaoss_testkit: order_delay seat index {seat_idx} out of range (seat count {})",
                seats.len()
            );
            delays[seat_idx] = delay.to_server(tick_rate);
        }

        let (mut server, handles) = TestServer::start_internal(
            kits,
            &cfg,
            self.ability_draft.as_deref(),
            &delays,
            self.recorded,
            self.spectator,
            #[cfg(feature = "parity")]
            self.dump_replay_dir,
        );
        for (i, spec) in seats.iter().enumerate() {
            if spec.is_no_auto_attack() || self.passive_all || self.no_auto_attack_all {
                server.set_seat_no_auto_attack(handles[i], true);
            }
            server.teleport_requires_halt[i] = spec.teleport_requires_halt;
        }

        let pending_recorder = crate::vscript::export_dir().map(|dir| {
            crate::vscript::recorder::ScenarioRecorder::new(
                dir.to_path_buf(),
                server.tick_rate(),
                self.seed,
                self.map,
                self.preset,
                has_rule_edits,
                self.recorded,
                self.spectator,
                self.all_vision,
                self.disable_creeps,
                self.wtf,
                self.time_of_day,
                has_ability_draft,
                has_delays,
                has_economy_or_spawn_mods,
                seats,
            )
        });

        if self.cheats {
            let flush = |srv: &mut TestServer, idx: usize| {
                let d = delays[idx].base.saturating_add(delays[idx].jitter);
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
            flush(&mut server, 0);

            if delays.iter().all(|d| d.base == 0 && d.jitter == 0) {
                for team in [Team::Radiant, Team::Dire] {
                    let placements: Vec<(usize, Vec2)> = seats
                        .iter()
                        .enumerate()
                        .filter(|(_, spec)| spec.team == team)
                        .filter_map(|(i, spec)| spec.pos.map(|pos| (i, pos)))
                        .collect();
                    server.teleport_seats_simultaneously(&placements);
                }
            } else {
                for (i, spec) in seats.iter().enumerate() {
                    if let Some(pos) = spec.pos {
                        server.hero(handles[i]).at(pos);
                        flush(&mut server, i);
                    }
                }
            }
            for (i, spec) in seats.iter().enumerate() {
                let h = handles[i];
                for op in &spec.setup {
                    let cmd = server.hero(h);
                    let _ = match *op {
                        SetupOp::LevelTo(lvl) => cmd.level(lvl),
                        SetupOp::Learn(ab, r) => cmd.learn(ab, r),
                        SetupOp::MaxAbilities => cmd.max_abilities(),
                        SetupOp::Refresh => cmd.refresh(),
                        SetupOp::Talent(slot) => cmd.talent(slot),
                        SetupOp::Item(id) => cmd.item(id),
                        SetupOp::Shard => cmd.shard(),
                        SetupOp::Scepter => cmd.scepter(),
                        SetupOp::Gold(amt) => cmd.set_gold(amt),
                        SetupOp::Facing(t) => cmd.face_toward(t),
                        SetupOp::Pools(hp, mp) => cmd.set_pools(hp, mp),
                        SetupOp::Vitals(hp, mp) => cmd.set_vitals(hp, mp),
                        SetupOp::Neutral(t, a, e, c) => cmd.equip_neutral(t, a, e, c),
                        SetupOp::NoAutoAttack => cmd,
                        SetupOp::Disarmed => cmd.control(h, ControlKind::Disarm, 600.s()),
                        SetupOp::Held => cmd.hold(),
                    };
                    flush(&mut server, i);
                }
            }
            if self.facing_each_other && handles.len() >= 2 {
                let positions: Vec<(SeatHandle, Vec2)> = handles
                    .iter()
                    .copied()
                    .filter_map(|h| server.try_view(h).map(|v| (h, v.pos)))
                    .collect();
                for &(h, pos) in &positions {
                    let closest = |enemy_only: bool| {
                        positions
                            .iter()
                            .copied()
                            .filter(|&(o, _)| o != h && (!enemy_only || o.team != h.team))
                            .min_by_key(|&(_, p)| pos.distance_squared(p))
                    };
                    if let Some((_, toward)) = closest(true).or_else(|| closest(false)) {
                        server.hero(h).face_toward(toward);
                        flush(&mut server, h.index());
                    }
                }
            }
            if self.passive_all {
                for &h in &handles {
                    server.hero(h).hold();
                    flush(&mut server, h.index());
                }
            }
            if let Some(secs) = self.at_game_time {
                server.set_game_time(secs);
                flush(&mut server, 0);
            }
            if let Some(night) = self.time_of_day {
                server.time_of_day(night);
                flush(&mut server, 0);
            }
            let max_delay = delays
                .iter()
                .map(|d| d.base.saturating_add(d.jitter))
                .max()
                .unwrap_or(0);
            if max_delay > 0 {
                server.step_ticks(max_delay);
            }
            server.clear_events();
        }
        if let Some(mut rec) = pending_recorder {
            let views: Vec<Option<&dotaoss_proto::UnitView>> =
                (0..seats.len()).map(|i| server.own_hero_view(i)).collect();
            let has_shard: Vec<bool> = (0..seats.len())
                .map(|i| {
                    server
                        .own_player_view(i)
                        .and_then(|p| p.upgrades())
                        .is_some_and(|u| u.shard)
                })
                .collect();
            let has_scepter: Vec<bool> = (0..seats.len())
                .map(|i| {
                    server
                        .own_player_view(i)
                        .and_then(|p| p.upgrades())
                        .is_some_and(|u| u.scepter_blessing)
                })
                .collect();
            let attr_bonus: Vec<u8> = (0..seats.len())
                .map(|i| server.own_attribute_bonus(i))
                .collect();
            rec.finalize_setup(
                server.current_tick(),
                seats,
                &views,
                &has_shard,
                &has_scepter,
                &attr_bonus,
                self.passive_all,
                self.no_auto_attack_all,
            );
            if let Some(bug) = self.expected_dota_bug {
                rec.set_expected_dota_bug(bug);
            }
            // Builder options the Dota export does not reproduce: a run without them would check
            // a different scenario, so the export says so instead.
            let untranslated: Vec<&str> = [
                (self.immortal_heroes, "immortal_heroes"),
                (self.fixed_respawn_override.is_some(), "fixed_respawn"),
                (self.death_limit_override.is_some(), "death_limit"),
                (self.at_game_time.is_some(), "at_game_time"),
                (self.catalogue != Catalogue::FULL, "catalogue"),
            ]
            .into_iter()
            .filter_map(|(set, name)| set.then_some(name))
            .collect();
            if !untranslated.is_empty() {
                rec.mark_unsupported(crate::vscript::UnsupportedReason::Other(format!(
                    "builder options with no Dota counterpart in the export: {}",
                    untranslated.join(", ")
                )));
            }
            server.attach_vscript_recorder(rec);
        }
        (server, handles)
    }
}

/// Builder stage holding a fixed-size seat roster `[SeatSpec; N]`.
pub struct SeatedBuilder<const N: usize> {
    builder: ScenarioBuilder,
    seats: [SeatSpec; N],
}

macro_rules! forward_seated {
    ($( $name:ident ( $( $arg:ident : $ty:ty ),* ) ),* $(,)?) => {
        $(
            #[must_use]
            pub fn $name(mut self, $( $arg : $ty ),*) -> Self {
                self.builder = self.builder.$name($( $arg ),*);
                self
            }
        )*
    };
}

impl<const N: usize> SeatedBuilder<N> {
    forward_seated!(
        map(map: MapId),
        preset(preset: RulePreset),
        seed(seed: u64),
        master_key(key: [u8; 32]),
        all_vision(on: bool),
        with_fog(),
        wtf(on: bool),
        neutral_items(on: bool),
        immortal_heroes(on: bool),
        immortal_structures(on: bool),
        with_replay_parity(),
        with_spectator(),
        keep_fountain_linger(),
        order_delay(seat_idx: usize, delay: Duration),
        death_limit(limit: u16),
        fixed_respawn(duration: Duration),
        at_game_time(secs: u32),
        night(),
        day(),
        facing_each_other(),
        passive(),
        no_auto_attack(),
    );

    #[cfg(feature = "parity")]
    #[must_use]
    pub fn dump_replay_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.builder = self.builder.dump_replay_dir(dir);
        self
    }

    #[must_use]
    pub fn rule(mut self, edit: impl FnOnce(&mut MatchRules) + 'static) -> Self {
        self.builder = self.builder.rule(edit);
        self
    }

    #[must_use]
    pub fn expect_dota_bug(mut self, id: impl Into<String>, reason: impl Into<String>) -> Self {
        self.builder = self.builder.expect_dota_bug(id, reason);
        self
    }

    #[track_caller]
    #[must_use]
    pub fn build_with(self, kits: &'static dotaoss_sim::KitCalls) -> (TestServer, [SeatHandle; N]) {
        let (server, handles) = self.builder.build_seats(kits, &self.seats);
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
    #[cfg(feature = "parity")]
    #[must_use]
    pub fn dump_replay_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.builder = self.builder.dump_replay_dir(dir);
        self
    }

    #[must_use]
    pub fn expect_dota_bug(mut self, id: impl Into<String>, reason: impl Into<String>) -> Self {
        self.builder = self.builder.expect_dota_bug(id, reason);
        self
    }

    #[track_caller]
    #[must_use]
    pub fn build_with(self, kits: &'static dotaoss_sim::KitCalls) -> (TestServer, Vec<SeatHandle>) {
        self.builder.build_seats(kits, &self.seats)
    }
}

impl TestServer {
    #[must_use]
    pub fn builder() -> ScenarioBuilder {
        ScenarioBuilder::new()
    }

    /// Compact declarative arena scenario with `arena_defaults()` already enabled.
    #[must_use]
    pub fn arena<const N: usize>(mut seats: [SeatSpec; N]) -> SeatedBuilder<N> {
        for (i, seat) in seats.iter_mut().enumerate() {
            if seat.pos.is_none() {
                seat.pos = Some(if i == 0 {
                    ARENA_WEST
                } else {
                    arena_east(250 * i as i32)
                });
            }
        }
        Self::builder().arena_defaults().seats(seats)
    }

    #[track_caller]
    #[must_use]
    pub fn arena_duel_with(
        kits: &'static dotaoss_sim::KitCalls,
        radiant: HeroId,
        dire: HeroId,
    ) -> (Self, [SeatHandle; 2]) {
        Self::arena([Seat::rad(radiant), Seat::dire(dire).at(ARENA_EAST)]).build_with(kits)
    }

    #[track_caller]
    #[must_use]
    pub fn fountain_duel_with(
        kits: &'static dotaoss_sim::KitCalls,
        radiant: HeroId,
        dire: HeroId,
    ) -> (Self, [SeatHandle; 2]) {
        Self::builder()
            .arena_defaults()
            .keep_fountain_linger()
            .seats([Seat::rad(radiant), Seat::dire(dire)])
            .build_with(kits)
    }
}

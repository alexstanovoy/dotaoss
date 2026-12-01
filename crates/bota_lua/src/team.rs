use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bota_client_core::{ClientSession, IssuedOrder};
use bota_proto::{HeroId, MapId, SlotId, Team};
use luagee::{Args, Error, Keys, Limit, Limits, Lua, LuaError, TableId, Value, Vm};

use crate::{
    BindingError, api,
    state::{Snapshot, State},
    vector,
};

mod chat;
mod local;
pub use local::LocalSeatTick;

const MAX_SCRIPTS: usize = 128;
const MAX_DIAGNOSTICS: usize = 64;
// Keep bounded diagnostics, including with a hostile received minion roster.
const MAX_CALLBACK_FAILURES: usize = 64;
const MAX_DIAGNOSTIC_BYTES: usize = 2048;
const MODE_INTERVAL: u32 = 9;
const WARNING_INTERVAL: u32 = 30;
/// The longest wait before a source whose load failed is loaded again: 30 seconds.
const MAX_LOAD_RETRY_TICKS: u32 = 900;
const HOST_LOOKUP_FUEL: u64 = 64;
/// Maximum configurable fuel budget for one-time script chunk initialization.
pub const MAX_INITIALIZATION_FUEL: u64 = 10_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BotSeat {
    pub slot: SlotId,
    pub hero: HeroId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptKind {
    Takeover,
    ItemPurchase,
    AbilityItemUsage,
    Mode(u8),
    HeroSelection,
    TeamDesires,
    Minion,
}

struct Script {
    slot: SlotId,
    kind: ScriptKind,
    function: Value,
    environment: TableId,
    name: Value,
    initialized: bool,
    init_budget_used: bool,
    /// Loads that failed in a row, and the first tick the next may run.
    load_failures: u32,
    load_retry_at: u32,
}

#[derive(Debug)]
pub struct BotTurn {
    pub slot: SlotId,
    pub orders: Vec<IssuedOrder>,
    pub chat: Vec<bota_proto::Line>,
}

#[derive(Debug)]
pub struct ScriptFailure {
    pub slot: SlotId,
    pub error: Error,
    pub fuel_exhaustions: u64,
    /// Emit this diagnostic now; repeated fuel failures are reported once per thirty ticks.
    pub report: bool,
}

/// Source initializations, attempted hooks and additional team-hook errors; missing functions do not count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HookActivity {
    pub initializations: u64,
    pub scripted: u64,
    pub native: u64,
    /// Additional errors after the first reported team-hook error in each turn.
    pub suppressed_team_errors: u64,
    /// Callback failures beyond the retained diagnostics. Included in match failure counts.
    pub suppressed_callback_errors: u64,
}
impl std::ops::AddAssign for HookActivity {
    fn add_assign(&mut self, other: Self) {
        self.suppressed_callback_errors = self
            .suppressed_callback_errors
            .saturating_add(other.suppressed_callback_errors);
        self.initializations = self.initializations.saturating_add(other.initializations);
        self.scripted = self.scripted.saturating_add(other.scripted);
        self.native = self.native.saturating_add(other.native);
        self.suppressed_team_errors = self
            .suppressed_team_errors
            .saturating_add(other.suppressed_team_errors);
    }
}
impl HookActivity {
    fn since(self, previous: Self) -> Self {
        Self {
            suppressed_callback_errors: self
                .suppressed_callback_errors
                .saturating_sub(previous.suppressed_callback_errors),
            initializations: self
                .initializations
                .saturating_sub(previous.initializations),
            scripted: self.scripted.saturating_sub(previous.scripted),
            native: self.native.saturating_sub(previous.native),
            suppressed_team_errors: self
                .suppressed_team_errors
                .saturating_sub(previous.suppressed_team_errors),
        }
    }
}

#[derive(Debug, Default)]
pub struct TeamTurn {
    pub statistics: Option<crate::statistics::TurnStatistics>,
    pub hook_activity: HookActivity,
    pub bots: Vec<BotTurn>,
    pub failures: Vec<ScriptFailure>,
}

impl TeamTurn {
    /// Every failed callback, including diagnostics omitted from the bounded retained list.
    pub fn failure_count(&self) -> u64 {
        (self.failures.len() as u64)
            .saturating_add(self.hook_activity.suppressed_team_errors)
            .saturating_add(self.hook_activity.suppressed_callback_errors)
    }
}

#[derive(Debug)]
pub struct SelectionTurn {
    pub seats: Vec<BotSeat>,
    pub complete: bool,
    pub failures: Vec<ScriptFailure>,
}

/// Where the seats' heroes come from when hero selection ends.
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Picks {
    /// Decided now from the draft's picks and the lobby.
    Decide,
    /// Already chosen by the recorded draft being replayed.
    Recorded,
}

#[derive(Default)]
struct Schedule {
    modes_loaded: bool,
    active: Option<ActiveMode>,
    /// The first tick its modes are weighed again ([`arbitration_wait`]).
    next_arbitration: Option<u32>,
    fuel_exhaustions: u64,
    last_warning: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ActiveMode {
    mode: u8,
    script: Option<usize>,
}

struct FuelDrain {
    function: Value,
    overhead: u64,
    charge: Rc<Cell<u64>>,
}

/// One team's interpreter. It consumes filtered sessions and returns ordinary orders, without I/O or threads.
/// Call it once per increasing simulation tick; the native worker supplies wall-time enforcement.
pub struct LuaTeam {
    lua: Lua,
    state: Rc<RefCell<State>>,
    scripts: Vec<Script>,
    schedules: Vec<Schedule>,
    diagnostics: Vec<String>,
    limits: Limits,
    initialization_fuel: u64,
    separate_initialization: bool,
    vm_tick_fuel: u64,
    tick_fuel: u64,
    seat_fuel: Option<u64>,
    fuel_drain: Option<FuelDrain>,
    source_bytes: usize,
    last_tick: Option<u32>,
    last_selection_tick: Option<u32>,
    set_environment: Value,
    get_environment: Value,
    modules: Option<Arc<crate::modules::Sources>>,
    module_root: Option<Value>,
    module_scope: crate::modules::ModuleScope,
    incoming_chat: Option<chat::Inbox>,
    default_mode: Value,
    default_auxiliary: Value,
    lane_desire_reader: Value,
    hook_activity: HookActivity,
    collect_callback_errors: bool,
    callback_errors: Vec<(SlotId, Error)>,
    failed_initializations: Vec<bool>,
    /// Whether the current think has spent a script's one-time initialization fuel, which a tick's wall deadline is
    /// not sized for. Shared so that the native worker's caller can read it while the think runs.
    initializing: Arc<AtomicBool>,
    #[cfg(feature = "local-arena")]
    arena_fuel_exhaustions: u64,
}

impl LuaTeam {
    /// Supplies the public lobby roster for pack selection before any callbacks run.
    pub fn set_selection_lobby(
        &mut self,
        map: MapId,
        rules: bota_proto::RulePreset,
        lobby: &bota_client_core::Lobby,
    ) -> Result<(), BindingError> {
        if self.last_tick.is_some() || self.last_selection_tick.is_some() {
            return Err(BindingError::Configuration(
                "the selection lobby must be set before execution",
            ));
        }
        let mut state = self.state.borrow_mut();
        state.selection_lobby = Some(crate::api::players::SelectionLobby::new(
            map, rules, lobby, &state,
        )?);
        Ok(())
    }

    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    pub(crate) fn refresh_selection_lobby(
        &mut self,
        map: MapId,
        rules: bota_proto::RulePreset,
        lobby: &bota_client_core::Lobby,
    ) -> Result<(), BindingError> {
        let mut state = self.state.borrow_mut();
        state.selection_lobby = Some(crate::api::players::SelectionLobby::new(
            map, rules, lobby, &state,
        )?);
        state.picks.fill(None);
        Ok(())
    }

    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    pub(crate) fn selection_proposals(&self) -> Vec<BotSeat> {
        let state = self.state.borrow();
        state
            .seats
            .iter()
            .zip(&state.picks)
            .filter_map(|(seat, &hero)| {
                Some(BotSeat {
                    slot: seat.slot,
                    hero: hero?,
                })
            })
            .collect()
    }

    /// Declares bot-controlled wire seats supplied by the trusted host, before execution.
    /// Scripted seats are always bots; every other undeclared seat is treated as human.
    pub fn set_bot_declarations(&mut self, slots: &[SlotId]) -> Result<(), BindingError> {
        if self.last_tick.is_some() || self.last_selection_tick.is_some() {
            return Err(BindingError::Configuration(
                "bot declarations must be set before execution",
            ));
        }
        self.state.borrow_mut().declared_bots = crate::api::players::bot_declarations(slots)?;
        Ok(())
    }

    /// Lists the actual installed API in an isolated interpreter, without loading a pack.
    /// Each line is a tab-separated namespace and name; this is a presence inventory, not a signature check.
    pub fn api_catalogue() -> Result<String, BindingError> {
        let mut team = Self::new(
            Team::Radiant,
            &[BotSeat {
                slot: SlotId(0),
                hero: HeroId::SHADOW_FIEND,
            }],
            Limits::DEFAULT,
            Keys {
                hash: [17, 19],
                random: 23,
            },
        )?;
        team.lua.begin_tick();
        api::install_workshop_extensions(&mut team.lua, team.state.clone())?;
        let state = team.state.borrow();
        let arguments = [
            Value::Table(team.lua.globals()),
            state.unit_methods.map_or(Value::Nil, Value::Table),
            state.ability_methods.map_or(Value::Nil, Value::Table),
        ];
        drop(state);
        let function = team
            .lua
            .load("=api_catalogue", include_bytes!("api_catalogue.lua"))?;
        let values = team.lua.call(function, &arguments)?;
        let bytes = values
            .first()
            .and_then(|&value| team.lua.bytes(value))
            .ok_or(BindingError::Configuration(
                "API catalogue did not return text",
            ))?;
        String::from_utf8(bytes.to_vec())
            .map_err(|_| BindingError::Configuration("API catalogue is not UTF-8"))
    }

    pub fn new(
        team: Team,
        seats: &[BotSeat],
        limits: Limits,
        keys: Keys,
    ) -> Result<Self, BindingError> {
        Self::new_measured(team, seats, limits, keys, false)
    }

    /// Enables bounded embedding measurements; never exposes them to scripts.
    pub fn new_measured(
        team: Team,
        seats: &[BotSeat],
        limits: Limits,
        keys: Keys,
        measured: bool,
    ) -> Result<Self, BindingError> {
        Self::new_with_initialization_fuel(
            team,
            seats,
            limits,
            limits.fuel_per_call,
            keys,
            measured,
        )
    }

    /// Configures a separate one-time initialization fuel budget per script chunk,
    /// distinct from per-tick `Think` callback fuel.
    pub fn new_with_initialization_fuel(
        team: Team,
        seats: &[BotSeat],
        limits: Limits,
        initialization_fuel: u64,
        keys: Keys,
        measured: bool,
    ) -> Result<Self, BindingError> {
        if initialization_fuel > MAX_INITIALIZATION_FUEL {
            return Err(BindingError::Configuration(
                "script initialization fuel exceeds host limit",
            ));
        }
        Self::build(
            team,
            seats,
            limits,
            initialization_fuel,
            keys,
            measured,
            initialization_fuel > limits.fuel_per_call,
        )
    }

    fn build(
        team: Team,
        seats: &[BotSeat],
        limits: Limits,
        initialization_fuel: u64,
        keys: Keys,
        measured: bool,
        separate_initialization: bool,
    ) -> Result<Self, BindingError> {
        validate_seats(team, seats)?;
        // Platform math would make a script's orders depend on the host's libm, so no embedder may select it.
        let limits = limits.with_math_mode(crate::MathMode::Deterministic);
        let managed_fuel = separate_initialization || seats.len() > 1;
        let (vm_limits, vm_tick_fuel) = vm_fuel_limits(
            limits,
            managed_fuel.then_some(if separate_initialization {
                initialization_fuel
            } else {
                limits.fuel_per_tick
            }),
        );
        let mut lua = Lua::new(vm_limits, keys)?;
        let state = Rc::new(RefCell::new(State::new(team, seats)));
        let storage = lua
            .vm()
            .userdata(state.clone(), None, crate::state::HOST_STORAGE_BYTES)?;
        lua.pin(storage)?;
        let statistics = measured.then(crate::statistics::collector);
        state.borrow_mut().statistics = statistics.clone();
        install_team_globals(&mut lua, state.clone(), statistics.clone())?;
        let (default_mode, default_auxiliary, lane_desire_reader) =
            install_host_helpers(&mut lua, state.clone(), statistics)?;
        let fuel_drain = managed_fuel
            .then(|| install_fuel_drain(&mut lua, vm_tick_fuel))
            .transpose()?;
        api::undefined_reads::install(&mut lua, state.clone())?;
        let set_environment = lua.global("setfenv")?;
        let get_environment = lua.global("getfenv")?;
        lua.pin(set_environment)?;
        lua.pin(get_environment)?;
        // Trace the installed catalogue at setup so its first collection is outside the first Think.
        lua.collect()?;
        Ok(Self {
            lua,
            state,
            scripts: Vec::new(),
            schedules: (0..seats.len()).map(|_| Schedule::default()).collect(),
            diagnostics: Vec::new(),
            limits,
            initialization_fuel,
            separate_initialization,
            vm_tick_fuel,
            tick_fuel: limits.fuel_per_tick,
            seat_fuel: None,
            fuel_drain,
            source_bytes: 0,
            last_tick: None,
            last_selection_tick: None,
            set_environment,
            get_environment,
            modules: None,
            module_root: None,
            module_scope: crate::modules::ModuleScope::default(),
            incoming_chat: None,
            default_mode,
            default_auxiliary,
            lane_desire_reader,
            hook_activity: HookActivity::default(),
            collect_callback_errors: false,
            callback_errors: Vec::with_capacity(MAX_CALLBACK_FAILURES),
            failed_initializations: vec![false; MAX_SCRIPTS],
            initializing: Arc::default(),
            #[cfg(feature = "local-arena")]
            arena_fuel_exhaustions: 0,
        })
    }

    /// A trusted, bounded loader. Native packs are preloaded so loading cannot block a think.
    pub fn set_loader(&mut self, loader: impl luagee::Loader + 'static) {
        self.lua.set_loader(loader);
    }

    /// Installs immutable sources and charges retained storage, including bounded nested loader copies.
    pub fn set_modules(&mut self, modules: crate::ModuleBank) -> Result<(), BindingError> {
        self.set_sources(modules.freeze(self.limits)?)
    }

    pub(crate) fn set_sources(
        &mut self,
        modules: Arc<crate::modules::Sources>,
    ) -> Result<(), BindingError> {
        if self.module_root.is_some() || self.last_tick.is_some() {
            return Err(BindingError::Configuration(
                "modules must be installed once before thinking",
            ));
        }
        let root = self
            .lua
            .vm()
            .userdata(modules.clone(), None, modules.retained_bytes)?;
        self.lua.pin(root)?;
        self.module_scope.install(&mut self.lua, modules.clone())?;
        if modules.prepare {
            self.lua.begin_tick();
            api::install_workshop_extensions(&mut self.lua, self.state.clone())?;
            api::abilities::install_workshop_index(&mut self.lua, &self.state)?;
            self.lua.collect()?;
        }
        let mut state = self.state.borrow_mut();
        state.activity_profiles = modules.activity_profiles.clone();
        state.workshop_layout = modules.prepare;
        self.modules = Some(modules);
        self.module_root = Some(root);
        Ok(())
    }

    /// Exercises binding roots under the interpreter's collection stress modes.
    pub fn set_gc_stress(&mut self, stress: luagee::GcStress) {
        self.lua.set_gc_stress(stress);
    }

    /// Compiles one override. Its chunk first runs with a current snapshot, before its first hook.
    pub fn add_script(
        &mut self,
        slot: SlotId,
        kind: ScriptKind,
        name: &str,
        source: &[u8],
    ) -> Result<(), BindingError> {
        if !self
            .state
            .borrow()
            .seats
            .iter()
            .any(|seat| seat.slot == slot)
            || name.len() > 256
        {
            return Err(BindingError::Configuration(
                "script slot or name is invalid",
            ));
        }
        let shared = matches!(kind, ScriptKind::TeamDesires | ScriptKind::HeroSelection);
        if self
            .scripts
            .iter()
            .any(|script| script.kind == kind && (shared || script.slot == slot))
        {
            return Err(BindingError::Configuration("duplicate script override"));
        }
        if self.scripts.len() >= MAX_SCRIPTS
            || source.len() > self.limits.module_size
            || source.len() > self.limits.scripts_size.saturating_sub(self.source_bytes)
        {
            return Err(BindingError::Configuration("script source limit exceeded"));
        }
        let script = self.prepare_script(slot, kind, name, source)?;
        self.scripts.push(script);
        self.source_bytes += source.len();
        Ok(())
    }

    fn prepare_script(
        &mut self,
        slot: SlotId,
        kind: ScriptKind,
        name: &str,
        source: &[u8],
    ) -> Result<Script, BindingError> {
        let mut roots = Vec::with_capacity(3);
        let result = (|| {
            let function = self.lua.load(name, source)?;
            self.lua.pin(function)?;
            roots.push(function);
            let environment = self.lua.vm().new_table()?;
            self.lua.pin(Value::Table(environment))?;
            roots.push(Value::Table(environment));
            let metatable = self.lua.vm().new_table()?;
            let key = self.lua.string(b"__index")?;
            let globals = self.lua.globals();
            self.lua
                .vm()
                .raw_set(metatable, key, Value::Table(globals))?;
            self.lua.vm().set_metatable(environment, Some(metatable))?;
            let name = self.lua.string(name.as_bytes())?;
            self.lua.pin(name)?;
            roots.push(name);
            if self.last_tick.is_none() {
                self.lua.begin_tick();
            }
            self.lua
                .call(self.set_environment, &[function, Value::Table(environment)])?;
            Ok(Script {
                slot,
                kind,
                function,
                environment,
                name,
                initialized: false,
                init_budget_used: false,
                load_failures: 0,
                load_retry_at: 0,
            })
        })();
        if result.is_err() {
            for root in roots {
                let _ = self.lua.unpin(root);
            }
        }
        result
    }

    pub fn think(&mut self, session: &ClientSession) -> Result<TeamTurn, BindingError> {
        if session.team() != self.state.borrow().team {
            return Err(BindingError::Configuration(
                "think needs this team's filtered session",
            ));
        }
        self.think_snapshot(Snapshot::capture(session)?)
    }

    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    pub(crate) fn host_checkpoint(&self) -> Vec<crate::state::HostCheckpoint> {
        self.state
            .borrow()
            .bots
            .iter()
            .map(|bot| bot.checkpoint())
            .collect()
    }

    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    pub(crate) fn restore_host(&mut self, checkpoint: Vec<crate::state::HostCheckpoint>) {
        let mut state = self.state.borrow_mut();
        assert_eq!(
            checkpoint.len(),
            state.bots.len(),
            "native acknowledgements belong to this team"
        );
        for (bot, checkpoint) in state.bots.iter_mut().zip(checkpoint) {
            bot.restore(checkpoint);
        }
    }

    fn validate_snapshot_tick(&self, snapshot: &Snapshot) -> Result<(), BindingError> {
        let terminal_transition = snapshot.ended.is_some()
            && self
                .state
                .borrow()
                .snapshot
                .as_ref()
                .is_some_and(|previous| previous.ended.is_none());
        if snapshot.team != self.state.borrow().team
            || self.last_tick.is_some_and(|last| {
                snapshot.tick < last || snapshot.tick == last && !terminal_transition
            })
        {
            return Err(BindingError::Configuration(
                "think requires an increasing tick for this team",
            ));
        }
        Ok(())
    }

    pub(crate) fn think_snapshot(&mut self, snapshot: Snapshot) -> Result<TeamTurn, BindingError> {
        self.validate_snapshot_tick(&snapshot)?;
        let statistics = self.state.borrow().statistics.clone();
        if let Some(stats) = &statistics {
            let mut data = stats.borrow_mut();
            data.tick = snapshot.tick;
            data.capture_ns = 0;
            data.handles_ns = 0;
            data.api_handles_ns = 0;
            data.api_cpu_ns = 0;
            data.api_depth = 0;
            for entry in &mut data.api {
                entry.calls = 0;
                entry.cpu_ns = 0;
            }
        }
        let capture_began = statistics.as_ref().map(|_| crate::statistics::cpu_now());
        self.state.borrow_mut().prepare_sight(&snapshot);
        if let (Some(stats), Some(began)) = (&statistics, capture_began) {
            let elapsed = crate::statistics::cpu_now().saturating_sub(began);
            let mut data = stats.borrow_mut();
            data.capture_ns = data.capture_ns.saturating_add(elapsed);
        }
        let began = statistics
            .as_ref()
            .map(|_| (crate::statistics::cpu_now(), crate::statistics::wall_now()));
        let mut result = self.think_snapshot_inner(snapshot)?;
        if let (Some(stats), Some((cpu, wall))) = (statistics, began) {
            let mut data = stats.borrow_mut();
            data.cpu_ns = crate::statistics::cpu_now().saturating_sub(cpu);
            data.scale_to_cpu_time(crate::statistics::wall_now().saturating_sub(wall));
            data.fuel = self.tick_fuel_spent();
            result.statistics = Some(data.clone());
        }
        Ok(result)
    }
    fn think_snapshot_inner(&mut self, snapshot: Snapshot) -> Result<TeamTurn, BindingError> {
        let tick = snapshot.tick;
        let assign_lanes = snapshot.map.id == bota_core::DOTA_ID
            && snapshot.rules().preset == bota_proto::RulePreset::Default;
        let activity_before = self.hook_activity;
        self.last_tick = Some(tick);
        self.replace_snapshot(snapshot)?;
        self.begin_host_tick()?;
        let seats = self.state.borrow().seats.clone();
        self.state.borrow_mut().current_slot = seats[0].slot;
        self.module_scope.set(None);
        self.state.borrow_mut().orders.clear();
        self.state.borrow_mut().chat.clear();
        let _ = self.complete_once(0);
        self.state.borrow_mut().flush_actions(0, true);
        self.callback_errors.clear();
        self.failed_initializations.fill(false);
        for (failed, script) in self.failed_initializations.iter_mut().zip(&self.scripts) {
            *failed = script.load_retry_at > tick;
        }
        self.collect_callback_errors = true;
        if seats.len() > 1 {
            // Reserve at least an equal share for the team's seats so team hooks cannot starve them.
            let team_share = self.limits.fuel_per_tick / (seats.len() as u64 + 1);
            self.seat_fuel = Some(team_share);
        }
        if assign_lanes && let Err(error) = self.assign_lanes() {
            self.record_callback_error(error);
        }
        if let Err(error) = self.run_team() {
            self.record_callback_error(error);
        }
        self.seat_fuel = None;
        let reserve_per_seat = if seats.len() > 1 {
            self.tick_fuel / seats.len() as u64
        } else {
            0
        };
        let mut result = TeamTurn::default();
        let chat = self.take_chat();
        for (index, seat) in seats.iter().enumerate() {
            if seats.len() > 1 {
                let later = (seats.len() - 1 - index) as u64;
                let floor = later.saturating_mul(reserve_per_seat);
                self.seat_fuel = Some(self.tick_fuel.saturating_sub(floor));
            }
            self.state.borrow_mut().current_slot = seat.slot;
            self.module_scope.set(Some(seat.slot));
            if index != 0 {
                self.state.borrow_mut().orders.clear();
                self.state.borrow_mut().chat.clear();
                let _ = self.complete_once(index);
                self.state.borrow_mut().flush_actions(index, true);
            }
            for error in self.deliver_chat(&chat) {
                self.record_callback_error(error);
            }
            if let Err(error) = self.run_seat(index, seat.slot, tick) {
                self.record_callback_error(error);
            }
            let mut state = self.state.borrow_mut();
            if state.bots[index]
                .pending_once
                .is_some_and(|pending| pending.launched)
            {
                state.bots[index].pending_once = None;
            }
            result.bots.push(BotTurn {
                slot: seat.slot,
                chat: std::mem::take(&mut state.chat),
                orders: std::mem::take(&mut state.orders),
            });
        }
        self.seat_fuel = None;
        self.module_scope.set(None);
        self.collect_callback_errors = false;
        let mut errors = std::mem::take(&mut self.callback_errors);
        for (slot, error) in errors.drain(..) {
            let index = seats
                .iter()
                .position(|seat| seat.slot == slot)
                .expect("configured callback seat");
            result.failures.push(self.failure(index, slot, tick, error));
        }
        self.callback_errors = errors;
        result.hook_activity = self.hook_activity.since(activity_before);
        Ok(result)
    }

    fn replace_snapshot(&mut self, snapshot: Snapshot) -> Result<(), BindingError> {
        // A think starts with this snapshot: it has not spent initialization fuel yet.
        self.initializing.store(false, Ordering::Release);
        let retired = {
            let mut state = self.state.borrow_mut();
            api::runes::observe(&mut state, &snapshot);
            api::trees::prune(&mut state, &snapshot);
            state.snapshot = Some(snapshot);
            state.purchases = None;
            state.retire_handles()
        };
        for table in retired {
            self.lua.unpin(Value::Table(table))?;
        }
        Ok(())
    }

    fn complete_once(&mut self, index: usize) -> Option<crate::state::PendingOnce> {
        let mut state = self.state.borrow_mut();
        let mut pending = state.bots[index].pending_once?;
        if state
            .player(pending.source)
            .is_none_or(|player| player.respawn_left > 0)
        {
            state.bots[index].pending_once = None;
            return None;
        }
        let snapshot = state.snapshot.as_ref()?;
        pending.launched |= snapshot.attacks.iter().any(|fact| {
            fact.tick > pending.tick
                && fact.source == pending.source
                && fact.target.is_none_or(|target| target == pending.target)
        });
        if !pending.launched
            && pending
                .expires_at
                .is_some_and(|deadline| snapshot.tick >= deadline)
        {
            state.bots[index].pending_once = None;
            return None;
        }
        state.bots[index].pending_once = Some(pending);
        if pending.launched {
            assert!(
                state.orders.is_empty(),
                "the completion pass precedes this bot's hooks"
            );
            state.bots[index].actions[0].clear(false);
            state
                .orders
                .push(IssuedOrder::hero(bota_proto::Order::Move {
                    target: bota_proto::Target::None,
                }));
        }
        Some(pending)
    }

    /// Runs one selection frame; unknown heroes use the configured fallback and foreign seats are ignored.
    pub fn select_heroes(&mut self, tick: u32) -> Result<SelectionTurn, BindingError> {
        if self.last_tick.is_some() || self.last_selection_tick.is_some_and(|last| tick <= last) {
            return Err(BindingError::Configuration(
                "an increasing selection tick before the match is required",
            ));
        }
        self.last_selection_tick = Some(tick);
        self.begin_host_tick()?;
        let index = self
            .scripts
            .iter()
            .position(|script| script.kind == ScriptKind::HeroSelection);
        {
            let mut state = self.state.borrow_mut();
            state.selecting = true;
            state.selection_tick = tick;
        }
        let chat = self.take_chat();
        let errors = self.deliver_chat(&chat);
        let previous_calls = self.hook_activity.scripted;
        let ended = index.map_or(Ok(Vec::new()), |index| self.call_hook(index, "Think", &[]));
        self.state.borrow_mut().selecting = false;
        let slot = self.state.borrow().seats[0].slot;
        let failures = errors
            .into_iter()
            .chain(ended.err())
            .map(|error| self.failure(0, slot, tick, error))
            .collect();
        let state = self.state.borrow();
        let complete = self.hook_activity.scripted == previous_calls
            || state.picks.iter().all(Option::is_some);
        let seats = state
            .seats
            .iter()
            .enumerate()
            .map(|(index, seat)| BotSeat {
                slot: seat.slot,
                hero: state.picks[index].unwrap_or(seat.hero),
            })
            .collect();
        Ok(SelectionTurn {
            seats,
            complete,
            failures,
        })
    }

    /// Ends hero selection: later thinks are gameplay turns, and no fuel warning of the draft silences the first one
    /// of gameplay. The seats' heroes are those `picks` says.
    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    pub(crate) fn finish_selection(&mut self, picks: Picks) -> Result<Vec<BotSeat>, BindingError> {
        let mut state = self.state.borrow_mut();
        if picks == Picks::Decide {
            crate::api::players::complete_selection(&mut state)?;
        }
        state.selection_finished = true;
        for schedule in &mut self.schedules {
            schedule.last_warning = None;
        }
        Ok(state.seats.clone())
    }

    /// Set while a think spends one-time initialization fuel, and kept until the next think starts.
    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    pub(crate) fn initialization_signal(&self) -> Arc<AtomicBool> {
        self.initializing.clone()
    }

    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    pub(crate) fn selection_initialized(&self) -> bool {
        self.scripts
            .iter()
            .any(|script| script.kind == ScriptKind::HeroSelection && script.initialized)
    }

    pub(crate) fn prepare_selection(&mut self) -> Result<(), BindingError> {
        if !self
            .scripts
            .iter()
            .any(|script| script.kind == ScriptKind::HeroSelection)
        {
            let slot = self.state.borrow().seats[0].slot;
            self.add_pack_file(slot, ScriptKind::HeroSelection, "hero_selection")?;
        }
        Ok(())
    }

    /// Loads each hero override, falling back to its generic override.
    pub fn load_pack(&mut self) -> Result<(), BindingError> {
        self.prepare_selection()?;
        let seats = self.state.borrow().seats.clone();
        self.add_pack_file(seats[0].slot, ScriptKind::TeamDesires, "team_desires")?;
        for seat in seats {
            let hero = bota_core::hero_def(seat.hero)
                .expect("registered hero")
                .key
                .strip_prefix("npc_dota_hero_")
                .expect("hero key prefix");
            for (prefix, kind) in [
                ("bot", ScriptKind::Takeover),
                ("ability_item_usage", ScriptKind::AbilityItemUsage),
                ("item_purchase", ScriptKind::ItemPurchase),
            ] {
                if !self.add_pack_file(seat.slot, kind, &format!("{prefix}_{hero}"))? {
                    self.add_pack_file(seat.slot, kind, &format!("{prefix}_generic"))?;
                }
            }
            if !self
                .scripts
                .iter()
                .any(|script| script.slot == seat.slot && script.kind == ScriptKind::Takeover)
            {
                self.load_modes(seat.slot)?;
            }
        }
        Ok(())
    }

    fn load_modes(&mut self, slot: SlotId) -> Result<(), BindingError> {
        let seat = self
            .state
            .borrow()
            .seats
            .iter()
            .position(|seat| seat.slot == slot)
            .expect("configured seat");
        let hero = bota_core::hero_def(self.state.borrow().seats[seat].hero)
            .expect("registered hero")
            .key
            .strip_prefix("npc_dota_hero_")
            .expect("hero prefix");
        for (index, mode) in BOT_MODES.iter().enumerate() {
            let kind = ScriptKind::Mode((index + 1) as u8);
            if self
                .scripts
                .iter()
                .any(|script| script.slot == slot && script.kind == kind)
            {
                continue;
            }
            if !self.add_pack_file(slot, kind, &format!("mode_{mode}_{hero}"))? {
                self.add_pack_file(slot, kind, &format!("mode_{mode}_generic"))?;
            }
        }
        self.schedules[seat].modes_loaded = true;
        Ok(())
    }

    fn add_pack_file(
        &mut self,
        slot: SlotId,
        kind: ScriptKind,
        stem: &str,
    ) -> Result<bool, BindingError> {
        let modules = self
            .modules
            .clone()
            .ok_or(BindingError::Configuration("a module bank is required"))?;
        let name = format!("bots/{stem}");
        let Some(source) = modules.get(&name) else {
            return Ok(false);
        };
        self.add_script(slot, kind, &name, source)?;
        Ok(true)
    }

    fn initialize(&mut self, index: usize) -> Result<(), Error> {
        if self.scripts[index].initialized {
            return Ok(());
        }
        self.hook_activity.initializations = self.hook_activity.initializations.saturating_add(1);
        let function = self.scripts[index].function;
        let name = self.scripts[index].name;
        let values = if !self.scripts[index].init_budget_used && self.separate_initialization {
            self.scripts[index].init_budget_used = true;
            self.call_init(function, &[name])
        } else {
            self.scripts[index].init_budget_used = true;
            self.call_script(function, &[name])
        };
        let seat = self.state.borrow().bot_index();
        self.state.borrow_mut().flush_actions(seat, false);
        let values = values?;
        let environment = if let Some(Value::Table(table)) = values.first() {
            *table
        } else {
            let get_env = self.get_environment;
            let values = self.call_script(get_env, &[function])?;
            match values.first() {
                Some(Value::Table(table)) => *table,
                _ => return Err(runtime_error("script environment is not a table")),
            }
        };
        if environment != self.scripts[index].environment {
            self.lua.pin(Value::Table(environment))?;
            self.lua
                .unpin(Value::Table(self.scripts[index].environment))?;
            self.scripts[index].environment = environment;
        }
        self.scripts[index].initialized = true;
        Ok(())
    }

    fn record_callback_error(&mut self, mut error: Error) {
        #[cfg(feature = "local-arena")]
        self.record_arena_fuel_failure(&error);
        truncate_error(&mut error);
        let failure = (self.state.borrow().current_slot, error);
        if self.callback_errors.len() < MAX_CALLBACK_FAILURES {
            self.callback_errors.push(failure);
        } else {
            self.hook_activity.suppressed_callback_errors = self
                .hook_activity
                .suppressed_callback_errors
                .saturating_add(1);
            // Retain the first diagnostics and the final failure (often tick fuel exhaustion).
            self.callback_errors[MAX_CALLBACK_FAILURES - 1] = failure;
        }
    }

    fn call_hook(
        &mut self,
        index: usize,
        hook: &'static str,
        args: &[Value],
    ) -> Result<Vec<Value>, Error> {
        if self.collect_callback_errors && self.failed_initializations[index] {
            return Ok(Vec::new());
        }
        let result = self.call_hook_inner(index, hook, args);
        match result {
            Err(error) if self.collect_callback_errors => {
                if !self.scripts[index].initialized {
                    self.fail_load(index);
                }
                if matches!(
                    hook,
                    "GetDesire"
                        | "TeamThink"
                        | "UpdateLaneAssignments"
                        | "UpdatePushLaneDesires"
                        | "UpdateDefendLaneDesires"
                        | "UpdateFarmLaneDesires"
                        | "UpdateRoamDesire"
                        | "UpdateRoshanDesire"
                ) {
                    return Err(error);
                }
                self.record_callback_error(error);
                Ok(Vec::new())
            }
            other => other,
        }
    }

    fn call_hook_inner(
        &mut self,
        index: usize,
        hook: &'static str,
        args: &[Value],
    ) -> Result<Vec<Value>, Error> {
        self.initialize(index)?;
        let environment = self.scripts[index].environment;
        let vm = self.lua.vm();
        let key = vm.new_string(hook.as_bytes()).map_err(callback_error)?;
        let function = vm.raw_get(environment, key).map_err(callback_error)?;
        if function == Value::Nil {
            return Ok(Vec::new());
        }
        self.hook_activity.scripted = self.hook_activity.scripted.saturating_add(1);
        let result = self.call_script(function, args);
        let index = self.state.borrow().bot_index();
        self.state.borrow_mut().flush_actions(index, false);
        result
    }

    fn run_team(&mut self) -> Result<(), Error> {
        let baselines = {
            let state = self.state.borrow();
            if state.workshop_layout {
                state.snapshot.as_ref().and_then(|snapshot| {
                    crate::default_bot::baseline_lane_desires(snapshot, state.team)
                })
            } else {
                None
            }
        };
        let index = self
            .scripts
            .iter()
            .position(|script| script.kind == ScriptKind::TeamDesires);
        let Some(index) = index else {
            let mut state = self.state.borrow_mut();
            let mut desires = crate::state::TeamDesires::default();
            if let Some((push, defend, farm)) = baselines {
                desires.baseline_push = Some(push);
                desires.baseline_defend = Some(defend);
                desires.baseline_farm = Some(farm);
            }
            state.team_desires = desires;
            return Ok(());
        };
        {
            let mut state = self.state.borrow_mut();
            if let Some((push, defend, farm)) = baselines {
                state.team_desires.baseline_push = Some(push);
                state.team_desires.baseline_defend = Some(defend);
                state.team_desires.baseline_farm = Some(farm);
            } else {
                state.team_desires.baseline_push = None;
                state.team_desires.baseline_defend = None;
                state.team_desires.baseline_farm = None;
            }
        }
        let mut first_error = self.call_hook(index, "TeamThink", &[]).err();
        let push = self.lane_desires(index, "UpdatePushLaneDesires");
        let defend = self.lane_desires(index, "UpdateDefendLaneDesires");
        match (push, defend) {
            (Ok(push), Ok(defend)) => {
                let mut state = self.state.borrow_mut();
                state.team_desires.push = push;
                state.team_desires.defend = defend;
            }
            (push, defend) => {
                for error in [push.err(), defend.err()].into_iter().flatten() {
                    self.record_team_error(&mut first_error, error);
                }
            }
        }
        match self.lane_desires(index, "UpdateFarmLaneDesires") {
            Ok(farm) => self.state.borrow_mut().team_desires.farm = farm,
            Err(error) => self.record_team_error(&mut first_error, error),
        }
        match self.call_hook(index, "UpdateRoamDesire", &[]) {
            Ok(values) => match self.decode_roam_desire(&values) {
                Ok((desire, target)) => {
                    let mut state = self.state.borrow_mut();
                    state.team_desires.roam = desire;
                    state.team_desires.roam_target = target;
                }
                Err(error) => self.record_team_error(&mut first_error, error),
            },
            Err(error) => self.record_team_error(&mut first_error, error),
        }
        match self.call_hook(index, "UpdateRoshanDesire", &[]) {
            Ok(values) => {
                let desire = match values.first() {
                    Some(Value::Number(value)) if value.is_finite() => value.clamp(0.0, 1.0),
                    _ => 0.0,
                };
                self.state.borrow_mut().team_desires.roshan = desire;
            }
            Err(error) => self.record_team_error(&mut first_error, error),
        }
        first_error.map_or(Ok(()), Err)
    }

    fn decode_roam_desire(
        &mut self,
        values: &[Value],
    ) -> Result<(f64, Option<bota_proto::EntityId>), Error> {
        let (raw_desire, raw_target) = match values.first() {
            Some(&Value::Table(table)) => {
                let vm = self.lua.vm();
                vm.charge_fuel(4).map_err(callback_error)?;
                let desire = vm
                    .raw_get(table, Value::Number(1.0))
                    .map_err(callback_error)?;
                let target = vm
                    .raw_get(table, Value::Number(2.0))
                    .map_err(callback_error)?;
                (desire, target)
            }
            Some(&first) => (first, values.get(1).copied().unwrap_or(Value::Nil)),
            None => (Value::Nil, Value::Nil),
        };
        let desire = match raw_desire {
            Value::Number(value) if value.is_finite() => {
                let clamped = value.clamp(0.0, 1.0);
                if clamped == 0.0 { 0.0 } else { clamped }
            }
            _ => 0.0,
        };
        let state = self.state.borrow();
        let target = state.id(raw_target).filter(|&id| state.tracked(id));
        Ok((desire, target))
    }

    fn assign_lanes(&mut self) -> Result<(), Error> {
        let Some(index) = self
            .scripts
            .iter()
            .position(|script| script.kind == ScriptKind::HeroSelection)
        else {
            return Ok(());
        };
        let values = self.call_hook(index, "UpdateLaneAssignments", &[])?;
        let table = match values.first() {
            None | Some(Value::Nil) => return Ok(()),
            Some(Value::Table(table)) => *table,
            _ => {
                return Err(runtime_error(
                    "UpdateLaneAssignments must return a lane table",
                ));
            }
        };
        let vm = self.lua.vm();
        vm.charge_fuel(32).map_err(callback_error)?;
        let mut lanes = [0; 5];
        for (index, lane) in lanes.iter_mut().enumerate() {
            *lane = match vm
                .raw_get(table, Value::Number((index + 1) as f64))
                .map_err(callback_error)?
            {
                Value::Nil | Value::Number(0.0) => 0,
                Value::Number(1.0) => 1,
                Value::Number(2.0) => 2,
                Value::Number(3.0) => 3,
                _ => {
                    return Err(runtime_error(
                        "UpdateLaneAssignments lanes must be integers in 0..3",
                    ));
                }
            };
        }
        self.state.borrow_mut().assigned_lanes = lanes;
        Ok(())
    }

    fn record_team_error(&mut self, first: &mut Option<Error>, error: Error) {
        if first.is_none() {
            *first = Some(error);
        } else {
            #[cfg(feature = "local-arena")]
            self.record_arena_fuel_failure(&error);
            self.hook_activity.suppressed_team_errors =
                self.hook_activity.suppressed_team_errors.saturating_add(1);
        }
    }

    fn lane_desires(
        &mut self,
        index: usize,
        hook: &'static str,
    ) -> Result<Option<crate::state::LaneDesires>, Error> {
        let values = self.call_hook(index, hook, &[])?;
        let Some(&value) = values.first().filter(|&&value| value != Value::Nil) else {
            return Ok(None);
        };
        let reader = self.lane_desire_reader;
        let decoded = self.call_script(reader, &[value])?;
        match decoded.as_slice() {
            [Value::Number(top), Value::Number(mid), Value::Number(bot)] => {
                Ok(Some(crate::state::LaneDesires::from_engine_order([
                    *top, *mid, *bot,
                ])))
            }
            _ => Err(runtime_error("invalid host lane-desire decoder result")),
        }
    }

    fn run_seat(&mut self, seat: usize, slot: SlotId, tick: u32) -> Result<(), Error> {
        let takeover = self
            .scripts
            .iter()
            .position(|script| script.slot == slot && script.kind == ScriptKind::Takeover);
        let workshop = self.state.borrow().workshop_layout;
        let full_takeover = match takeover {
            Some(index) => self.has_hook_or(index, "Think", !workshop)?,
            None => false,
        };
        let minion = self.minion_script(slot, takeover)?;
        if full_takeover {
            self.call_hook(takeover.expect("takeover hook"), "Think", &[])?;
        } else {
            if !self.schedules[seat].modes_loaded && self.modules.is_some() {
                self.load_modes(slot).map_err(binding_error)?;
            }
            if let Err(error) = self.run_mode(seat, slot, tick) {
                self.record_callback_error(error);
            }
        }
        let usage = self
            .scripts
            .iter()
            .position(|script| script.slot == slot && script.kind == ScriptKind::AbilityItemUsage);
        let mut default_item = false;
        for (hook, default) in [
            (
                "AbilityUsageThink",
                Some(crate::default_bot::AuxiliaryHook::Ability),
            ),
            ("ItemUsageThink", None),
            (
                "CourierUsageThink",
                Some(crate::default_bot::AuxiliaryHook::Courier),
            ),
            ("BuybackUsageThink", None),
            (
                "AbilityLevelUpThink",
                Some(crate::default_bot::AuxiliaryHook::Level),
            ),
        ] {
            if let Some(index) = usage
                && self.has_hook(index, hook)?
            {
                self.call_hook(index, hook, &[])?;
            } else if !full_takeover
                && !(hook == "CourierUsageThink" && !workshop && minion.is_some())
                && let Some(default) = default
            {
                self.call_auxiliary(default)?;
            } else if !full_takeover && hook == "ItemUsageThink" {
                default_item = true;
            }
        }
        if default_item {
            self.call_auxiliary(crate::default_bot::AuxiliaryHook::Item)?;
        }
        let purchase = self
            .scripts
            .iter()
            .position(|script| script.slot == slot && script.kind == ScriptKind::ItemPurchase);
        if let Some(index) = purchase
            && self.has_hook(index, "ItemPurchaseThink")?
        {
            self.call_hook(index, "ItemPurchaseThink", &[])?;
        } else if !full_takeover {
            self.call_auxiliary(crate::default_bot::AuxiliaryHook::Purchase)?;
        }
        self.run_minions(slot, minion)
    }

    fn call_auxiliary(&mut self, hook: crate::default_bot::AuxiliaryHook) -> Result<(), Error> {
        self.hook_activity.native = self.hook_activity.native.saturating_add(1);
        let auxiliary = self.default_auxiliary;
        let result = self.call_script(auxiliary, &[Value::Number(f64::from(hook as u8))]);
        match result {
            Err(error) if self.collect_callback_errors => {
                self.record_callback_error(error);
                Ok(())
            }
            other => other.map(|_| ()),
        }
    }

    fn run_mode(&mut self, seat: usize, slot: SlotId, tick: u32) -> Result<(), Error> {
        let clamp_desire = self.state.borrow().workshop_layout;
        if self.schedules[seat]
            .next_arbitration
            .is_none_or(|next| tick >= next)
        {
            let mut best = None;
            let mut desire = 0.0;
            for mode in 1..=BOT_MODES.len() as u8 {
                let index = self.scripts.iter().position(|script| {
                    script.slot == slot && script.kind == ScriptKind::Mode(mode)
                });
                let values = if let Some(index) = index {
                    match self.call_hook(index, "GetDesire", &[]) {
                        Ok(values) => values,
                        Err(error) => {
                            self.record_callback_error(error);
                            continue;
                        }
                    }
                } else {
                    Vec::new()
                };
                let value = match mode_desire(mode, values.first().copied(), clamp_desire)? {
                    Some(value) => value,
                    None => self.call_default(mode, false)?,
                };
                if value > desire {
                    best = Some(ActiveMode {
                        mode,
                        script: index,
                    });
                    desire = value;
                }
            }
            self.transition(seat, best, desire)?;
            let schedule = &self.schedules[seat];
            let wait = arbitration_wait(seat, self.schedules.len(), schedule.next_arbitration);
            self.schedules[seat].next_arbitration = Some(tick.saturating_add(wait));
        }
        if let Some(active) = self.schedules[seat].active {
            if let Some(index) = active.script
                && self.has_hook(index, "Think")?
            {
                self.call_hook(index, "Think", &[])?;
            } else {
                self.call_default(active.mode, true)?;
            }
        }
        Ok(())
    }

    fn call_default(&mut self, mode: u8, thinking: bool) -> Result<f64, Error> {
        self.hook_activity.native = self.hook_activity.native.saturating_add(1);
        let default_mode = self.default_mode;
        let result = self.call_script(
            default_mode,
            &[Value::Number(f64::from(mode)), Value::Boolean(thinking)],
        )?;
        Ok(match result.first() {
            Some(Value::Number(value)) => *value,
            _ => 0.0,
        })
    }

    fn begin_host_tick(&mut self) -> Result<(), Error> {
        self.tick_fuel = self.limits.fuel_per_tick;
        self.seat_fuel = None;
        if self.fuel_drain.is_some() {
            self.set_vm_budget(self.limits.fuel_per_call.min(self.tick_fuel))?;
        } else {
            self.lua.begin_tick();
        }
        Ok(())
    }

    fn tick_fuel_spent(&self) -> u64 {
        if self.fuel_drain.is_some() {
            self.limits.fuel_per_tick.saturating_sub(self.tick_fuel)
        } else {
            self.limits
                .fuel_per_tick
                .saturating_sub(self.lua.tick_fuel_left())
        }
    }

    fn set_vm_budget(&mut self, budget: u64) -> Result<(), Error> {
        let drain = self
            .fuel_drain
            .as_ref()
            .expect("separate initialization budget");
        self.lua.begin_tick();
        drain
            .charge
            .set(self.vm_tick_fuel - budget - drain.overhead);
        match self.lua.call(drain.function, &[]) {
            Err(Error::Limit(Limit::FuelPerCall)) => {}
            Err(other) => return Err(other),
            Ok(_) => unreachable!("fuel_drain always exits before post-call gc_point"),
        }
        assert_eq!(self.lua.tick_fuel_left(), budget, "VM fuel drain");
        Ok(())
    }

    pub(super) fn call_script(
        &mut self,
        function: Value,
        args: &[Value],
    ) -> Result<Vec<Value>, Error> {
        if self.fuel_drain.is_none() {
            return self.lua.call(function, args);
        }
        let available = self
            .seat_fuel
            .map_or(self.tick_fuel, |seat| seat.min(self.tick_fuel));
        let limit = if self.limits.fuel_per_call <= available {
            Limit::FuelPerCall
        } else {
            Limit::FuelPerTick
        };
        let budget = self.limits.fuel_per_call.min(available);
        if budget == 0 {
            return Err(Error::Limit(limit));
        }
        self.set_vm_budget(budget)?;
        let result = self.lua.call(function, args);
        let spent = budget - self.lua.tick_fuel_left();
        self.tick_fuel -= spent;
        if let Some(seat) = &mut self.seat_fuel {
            *seat = seat.saturating_sub(spent);
        }
        let remaining = self
            .seat_fuel
            .map_or(self.tick_fuel, |seat| seat.min(self.tick_fuel));
        self.set_vm_budget(
            self.limits
                .fuel_per_call
                .min(remaining)
                .max(HOST_LOOKUP_FUEL),
        )?;
        match result {
            Err(Error::Limit(Limit::FuelPerCall | Limit::FuelPerTick)) => Err(Error::Limit(limit)),
            other => other,
        }
    }

    fn call_init(&mut self, function: Value, args: &[Value]) -> Result<Vec<Value>, Error> {
        if self.initialization_fuel == 0 {
            return Err(Error::Limit(Limit::FuelPerCall));
        }
        self.initializing.store(true, Ordering::Release);
        self.set_vm_budget(self.initialization_fuel)?;
        let result = self.lua.call(function, args);
        self.set_vm_budget(
            self.limits
                .fuel_per_call
                .min(self.tick_fuel)
                .max(HOST_LOOKUP_FUEL),
        )?;
        match result {
            Err(Error::Limit(Limit::FuelPerCall | Limit::FuelPerTick)) => {
                Err(Error::Limit(Limit::FuelPerCall))
            }
            other => other,
        }
    }

    /// A source whose load failed is not loaded again this tick, and then waits twice as long as
    /// after its previous failure, up to [`MAX_LOAD_RETRY_TICKS`]: a script that fails as it loads
    /// (one requiring a module its pack lacks) costs a few attempts, not one every tick, while a
    /// failure that passes (a load cut short by the tick's fuel) is still retried.
    fn fail_load(&mut self, index: usize) {
        self.failed_initializations[index] = true;
        let tick = self.last_tick.unwrap_or(0);
        let script = &mut self.scripts[index];
        let wait = 1u32
            .checked_shl(script.load_failures)
            .unwrap_or(u32::MAX)
            .min(MAX_LOAD_RETRY_TICKS);
        script.load_failures = script.load_failures.saturating_add(1);
        script.load_retry_at = tick.saturating_add(wait);
    }

    fn has_hook(&mut self, index: usize, hook: &str) -> Result<bool, Error> {
        self.has_hook_or(index, hook, true)
    }

    fn has_hook_or(
        &mut self,
        index: usize,
        hook: &str,
        on_init_failure: bool,
    ) -> Result<bool, Error> {
        if self.collect_callback_errors && self.failed_initializations[index] {
            return Ok(on_init_failure);
        }
        if let Err(error) = self.initialize(index) {
            if !self.collect_callback_errors {
                return Err(error);
            }
            self.fail_load(index);
            self.record_callback_error(error);
            return Ok(on_init_failure);
        }
        let environment = self.scripts[index].environment;
        let key = self.lua.string(hook.as_bytes())?;
        Ok(self
            .lua
            .vm()
            .raw_get(environment, key)
            .map_err(callback_error)?
            != Value::Nil)
    }

    fn transition(
        &mut self,
        seat: usize,
        next: Option<ActiveMode>,
        desire: f64,
    ) -> Result<(), Error> {
        if self.schedules[seat].active != next {
            if let Some(ActiveMode {
                script: Some(index),
                ..
            }) = self.schedules[seat].active
            {
                self.call_hook(index, "OnEnd", &[])?;
            }
            self.schedules[seat].active = None;
            self.state.borrow_mut().bots[seat].mode = 0;
            if let Some(ActiveMode {
                script: Some(index),
                ..
            }) = next
            {
                self.call_hook(index, "OnStart", &[])?;
            }
            self.schedules[seat].active = next;
        }
        let mode = next.map_or(0, |active| active.mode);
        self.state.borrow_mut().bots[seat].mode = mode;
        self.state.borrow_mut().bots[seat].desire = desire;
        Ok(())
    }

    fn minion_script(
        &mut self,
        slot: SlotId,
        takeover: Option<usize>,
    ) -> Result<Option<usize>, Error> {
        let dedicated = self
            .scripts
            .iter()
            .position(|script| script.slot == slot && script.kind == ScriptKind::Minion);
        for index in [dedicated, takeover].into_iter().flatten() {
            if self.has_hook_or(index, "MinionThink", false)? {
                return Ok(Some(index));
            }
        }
        Ok(None)
    }

    fn run_minions(&mut self, slot: SlotId, index: Option<usize>) -> Result<(), Error> {
        let Some(index) = index else {
            return Ok(());
        };
        // Every unit the seat drives besides its hero: its courier first, then its summons,
        // illusions and dominated creeps, as the world takes orders naming them.
        let units = self.state.borrow().driven_units(slot);
        for unit in units {
            let value = self
                .state
                .borrow_mut()
                .handle(self.lua.vm(), Some(unit))
                .map_err(callback_error)?;
            self.call_hook(index, "MinionThink", &[value])?;
        }
        Ok(())
    }

    fn failure(
        &mut self,
        index: usize,
        slot: SlotId,
        tick: u32,
        mut error: Error,
    ) -> ScriptFailure {
        truncate_error(&mut error);
        let schedule = &mut self.schedules[index];
        let report = if matches!(error, Error::Limit(Limit::FuelPerCall | Limit::FuelPerTick)) {
            schedule.fuel_exhaustions = schedule.fuel_exhaustions.saturating_add(1);
            let report = schedule
                .last_warning
                .is_none_or(|last| tick.saturating_sub(last) >= WARNING_INTERVAL);
            if report {
                schedule.last_warning = Some(tick);
            }
            report
        } else {
            let mut message = error.to_string();
            truncate(&mut message, MAX_DIAGNOSTIC_BYTES);
            let unseen = !self.diagnostics.contains(&message);
            if unseen && self.diagnostics.len() < MAX_DIAGNOSTICS {
                self.diagnostics.push(message);
                true
            } else {
                false
            }
        };
        ScriptFailure {
            slot,
            error,
            fuel_exhaustions: schedule.fuel_exhaustions,
            report,
        }
    }
}

fn vm_fuel_limits(limits: Limits, initialization_fuel: Option<u64>) -> (Limits, u64) {
    let Some(initialization_fuel) = initialization_fuel else {
        return (limits, limits.fuel_per_tick);
    };
    let vm_tick_fuel = limits
        .fuel_per_tick
        .max(initialization_fuel)
        .max(HOST_LOOKUP_FUEL)
        .saturating_add(16);
    (
        // The drain may need nearly a full VM tick. The host sets each script's actual budget.
        limits
            .with_fuel_per_call(vm_tick_fuel)
            .with_fuel_per_tick(vm_tick_fuel),
        vm_tick_fuel,
    )
}

fn install_team_globals(
    lua: &mut Lua,
    state: Rc<RefCell<State>>,
    statistics: Option<crate::statistics::SharedStatistics>,
) -> Result<(), BindingError> {
    let vectors = crate::statistics::registering(statistics.clone(), || vector::install(lua))?;
    for (index, name) in BOT_MODES.iter().enumerate() {
        lua.set_global(
            &format!("BOT_MODE_{}", name.to_ascii_uppercase()),
            Value::Number((index + 1) as f64),
        )?;
    }
    crate::statistics::registering(statistics, || api::install(lua, state, vectors))
}

fn install_host_helpers(
    lua: &mut Lua,
    state: Rc<RefCell<State>>,
    statistics: Option<crate::statistics::SharedStatistics>,
) -> Result<(Value, Value, Value), BindingError> {
    let default_mode = crate::statistics::registering(statistics.clone(), || {
        crate::default_bot::install(lua, state.clone())
    })?;
    lua.pin(default_mode)?;
    let default_auxiliary = crate::statistics::registering(statistics.clone(), || {
        crate::default_bot::install_auxiliary(lua, state)
    })?;
    lua.pin(default_auxiliary)?;
    let lane_desire_reader = install_lane_desire_reader(lua, statistics)?;
    Ok((default_mode, default_auxiliary, lane_desire_reader))
}

fn install_fuel_drain(lua: &mut Lua, vm_tick_fuel: u64) -> Result<FuelDrain, BindingError> {
    let charge = Rc::new(Cell::new(0));
    let call_charge = charge.clone();
    let function = lua.function(
        "fuel_drain",
        Rc::new(move |vm, _| {
            vm.charge_fuel(call_charge.get())?;
            // Exit before `Lua::call`'s post-call `gc_point()` check so resetting fuel never
            // bills or triggers garbage collection on behalf of a script that left `memory > cap`.
            Err(LuaError::Limit(Limit::FuelPerCall))
        }),
    )?;
    lua.pin(function)?;
    lua.begin_tick();
    match lua.call(function, &[]) {
        Err(Error::Limit(Limit::FuelPerCall)) => {}
        Err(other) => return Err(other.into()),
        Ok(_) => unreachable!("fuel_drain always exits before post-call gc_point"),
    }
    let overhead = vm_tick_fuel - lua.tick_fuel_left();
    Ok(FuelDrain {
        function,
        overhead,
        charge,
    })
}

fn install_lane_desire_reader(
    lua: &mut Lua,
    statistics: Option<crate::statistics::SharedStatistics>,
) -> Result<Value, BindingError> {
    let raw_next = lua.global("next")?;
    lua.pin(raw_next)?;
    let reader = crate::statistics::registering(statistics, || {
        lua.function(
            "team_lane_desires",
            crate::statistics::instrument(
                "other",
                Rc::new(move |vm, args| lane_desire_values(vm, args, raw_next)),
            ),
        )
    })?;
    lua.pin(reader)?;
    Ok(reader)
}

fn validate_seats(team: Team, seats: &[BotSeat]) -> Result<(), BindingError> {
    crate::api::players::validate_team_size(seats.len())?;
    if team == Team::Neutral || seats.is_empty() {
        return Err(BindingError::Configuration(
            "a Lua team needs one to five seats on a playing side",
        ));
    }
    for (index, seat) in seats.iter().enumerate() {
        if bota_core::hero_def(seat.hero).is_none()
            || seats[..index].iter().any(|other| other.slot == seat.slot)
        {
            return Err(BindingError::Configuration(
                "Lua seats need distinct slots and registered heroes",
            ));
        }
    }
    Ok(())
}

fn truncate(message: &mut String, limit: usize) {
    if message.len() > limit {
        let mut end = limit;
        while !message.is_char_boundary(end) {
            end -= 1;
        }
        message.truncate(end);
        message.shrink_to_fit();
    }
}

fn truncate_error(error: &mut Error) {
    match error {
        Error::Runtime { message, traceback } => {
            truncate(message, MAX_DIAGNOSTIC_BYTES);
            traceback.truncate(16);
            for frame in traceback {
                truncate(frame, 512);
            }
        }
        Error::Syntax { chunk, message, .. } => {
            truncate(chunk, 256);
            truncate(message, MAX_DIAGNOSTIC_BYTES);
        }
        // A limit, a refusal of the limits, or a kind of error this host does not know yet (the interpreter's errors are
        // non-exhaustive): short, fixed messages, nothing to cut.
        _ => {}
    }
}

/// Ticks until a seat weighs its modes again: every [`MODE_INTERVAL`] ticks, but after its first
/// arbitration each seat but the first waits less, so that the team's seats weigh their modes on
/// ticks spread over the interval instead of all on one tick, which would spend the tick's fuel.
fn arbitration_wait(seat: usize, seats: usize, next: Option<u32>) -> u32 {
    if next.is_some() || seats <= 1 {
        return MODE_INTERVAL;
    }
    let offset = (seat * MODE_INTERVAL as usize / seats) as u32;
    assert!(offset < MODE_INTERVAL);
    MODE_INTERVAL - offset
}

/// A mode's `GetDesire` result: none (nil or nothing) asks for the native desire. Workshop packs
/// clamp a finite number into [0, 1] and, as the reference engine reads the result as a Lua
/// number, a boolean as zero.
fn mode_desire(mode: u8, value: Option<Value>, workshop: bool) -> Result<Option<f64>, Error> {
    let desire = match value {
        None | Some(Value::Nil) => return Ok(None),
        Some(Value::Number(value)) if value.is_finite() && (0.0..=1.0).contains(&value) => value,
        Some(Value::Number(value))
            if workshop && value.is_finite() && (value as f32).is_finite() =>
        {
            value.clamp(0.0, 1.0)
        }
        Some(Value::Boolean(_)) if workshop => 0.0,
        Some(other) => {
            let name = BOT_MODES.get(usize::from(mode) - 1).copied().unwrap_or("?");
            let shown = match other {
                Value::Number(number) => number.to_string(),
                Value::Boolean(flag) => flag.to_string(),
                _ => "a value of another type".to_owned(),
            };
            return Err(runtime_error(&format!(
                "mode desire of {name} must be a finite number between zero and one, not {shown}"
            )));
        }
    };
    Ok(Some(if desire == 0.0 { 0.0 } else { desire }))
}

fn runtime_error(message: &str) -> Error {
    Error::Runtime {
        message: message.to_owned(),
        traceback: Vec::new(),
    }
}

fn lane_desire_values(vm: &mut Vm, args: Args, raw_next: Value) -> Result<usize, LuaError> {
    let Value::Table(table) = vm.arg(args, 0) else {
        return Err(vm.error(
            "team lane desires must be a table of three finite numbers between zero and one",
        ));
    };
    let mut values = [Value::Nil; 3];
    for (index, output) in values.iter_mut().enumerate() {
        let value = vm.raw_get(table, Value::Number((index + 1) as f64))?;
        if !matches!(value, Value::Number(number) if number.is_finite() && (0.0..=1.0).contains(&number))
        {
            return Err(vm.error(
                "team lane desires must be a table of three finite numbers between zero and one",
            ));
        }
        *output = match value {
            Value::Number(0.0) => Value::Number(0.0),
            _ => value,
        };
    }
    let mut key = Value::Nil;
    for count in 0..=3 {
        let entry = vm.call(raw_next, &[Value::Table(table), key])?;
        key = entry.first().copied().unwrap_or(Value::Nil);
        if key == Value::Nil && count == 3 {
            return vm.results(&values);
        }
        if key == Value::Nil || count == 3 {
            return Err(vm.error("team lane desires must have exactly three array entries"));
        }
    }
    unreachable!("the fourth raw iteration always returns")
}

fn binding_error(error: BindingError) -> Error {
    match error {
        BindingError::Lua(error) => error,
        BindingError::Callback(error) => callback_error(error),
        other => runtime_error(&other.to_string()),
    }
}

fn callback_error(error: luagee::LuaError) -> Error {
    match error {
        luagee::LuaError::Limit(limit) => Error::Limit(limit),
        other => runtime_error(&format!("host operation failed: {other:?}")),
    }
}

/// Translate private scheduler indices to public API mode ids.
pub(crate) const fn engine_mode(mode: u8) -> u8 {
    match mode {
        7..=13 => mode + 1,
        14..=20 => mode + 2,
        21 => 7,
        22 => 26,
        _ => mode,
    }
}

pub(crate) const BOT_MODES: &[&str] = &[
    "laning",
    "attack",
    "roam",
    "retreat",
    "secret_shop",
    "side_shop",
    "push_tower_top",
    "push_tower_mid",
    "push_tower_bot",
    "defend_tower_top",
    "defend_tower_mid",
    "defend_tower_bot",
    "assemble",
    "team_roam",
    "farm",
    "defend_ally",
    "evasive_maneuvers",
    "roshan",
    "item",
    "ward",
    "rune",
    "outpost",
];

#[cfg(test)]
#[path = "team/desire_tests.rs"]
mod desire_tests;

#[cfg(test)]
#[path = "team/default_fuel_tests.rs"]
mod default_fuel_tests;

#[cfg(test)]
#[path = "team/schedule_tests.rs"]
mod schedule_tests;

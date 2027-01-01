use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::engine::{Error, Keys, Limit, Limits, Lua, LuaError, TableId, Value, Vm};
use dotaoss_bot_sdk::BotSession;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_proto::{HeroId, MapId, SlotId, Team};

use crate::{
    BindingError, api,
    state::{Snapshot, SpareSnapshot, State},
    vector,
};

mod chat;

const MAX_SCRIPTS: usize = 192;
const MAX_DIAGNOSTICS: usize = 64;
// Keep bounded diagnostics, including with a hostile received minion roster.
const MAX_CALLBACK_FAILURES: usize = 64;
const MAX_DIAGNOSTIC_BYTES: usize = 2048;
#[cfg(test)]
use dotaoss_bot::MODE_INTERVAL;
use dotaoss_bot::{BOT_MODES, arbitration_wait};
const WARNING_INTERVAL: u32 = 30;
/// The longest wait before a source whose load failed is loaded again: 30 seconds.
const MAX_LOAD_RETRY_TICKS: u32 = 900;
/// Maximum configurable fuel budget for one-time script chunk initialization.
pub const MAX_INITIALIZATION_FUEL: u64 = 10_000_000;

pub use dotaoss_bot_sdk::draft::BotSeat;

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
    label: String,
    initialized: bool,
    init_budget_used: bool,
    /// Loads that failed in a row, and the first tick the next may run.
    load_failures: u32,
    load_retry_at: u32,
}

/// Which fuel budget terminated a Lua call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FuelBudgetClass {
    /// One-time chunk initialization budget (`initialization_fuel`).
    Initialization,
    /// Single-callback budget (`fuel_per_call`).
    PerCall,
    /// Team-hook reservation slice before seats run (`fuel_per_tick / (seats + 1)`).
    TeamShare,
    /// Per-seat reservation floor protecting later seats on a multi-seat team.
    SeatShare,
    /// Whole-team turn fuel budget (`fuel_per_tick`).
    TeamTick,
}

/// Per-class fuel exhaustion counters for structured diagnostics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "native", derive(serde::Serialize))]
pub struct FuelExhaustionsByClass {
    pub initialization: u64,
    pub per_call: u64,
    pub team_share: u64,
    pub seat_share: u64,
    pub team_tick: u64,
}

impl FuelExhaustionsByClass {
    #[cfg(feature = "native")]
    pub(crate) fn record(&mut self, class: FuelBudgetClass) {
        match class {
            FuelBudgetClass::Initialization => self.initialization += 1,
            FuelBudgetClass::PerCall => self.per_call += 1,
            FuelBudgetClass::TeamShare => self.team_share += 1,
            FuelBudgetClass::SeatShare => self.seat_share += 1,
            FuelBudgetClass::TeamTick => self.team_tick += 1,
        }
    }

    #[cfg(feature = "native")]
    pub fn saturating_sub(self, earlier: Self) -> Self {
        Self {
            initialization: self.initialization.saturating_sub(earlier.initialization),
            per_call: self.per_call.saturating_sub(earlier.per_call),
            team_share: self.team_share.saturating_sub(earlier.team_share),
            seat_share: self.seat_share.saturating_sub(earlier.seat_share),
            team_tick: self.team_tick.saturating_sub(earlier.team_tick),
        }
    }
}

impl std::ops::AddAssign for FuelExhaustionsByClass {
    fn add_assign(&mut self, rhs: Self) {
        self.initialization = self.initialization.saturating_add(rhs.initialization);
        self.per_call = self.per_call.saturating_add(rhs.per_call);
        self.team_share = self.team_share.saturating_add(rhs.team_share);
        self.seat_share = self.seat_share.saturating_add(rhs.seat_share);
        self.team_tick = self.team_tick.saturating_add(rhs.team_tick);
    }
}

pub(super) struct CallbackFailure {
    slot: SlotId,
    script: String,
    phase: &'static str,
    fuel_budget: Option<FuelBudgetClass>,
    error: Error,
}

#[derive(Debug)]
pub struct BotTurn {
    pub slot: SlotId,
    pub orders: Vec<IssuedOrder>,
    pub actions: Vec<dotaoss_proto::MatchAction>,
    pub chat: Vec<dotaoss_proto::Line>,
}

#[derive(Debug)]
pub struct ScriptFailure {
    pub slot: SlotId,
    pub script: String,
    pub phase: &'static str,
    pub error: Error,
    pub fuel_budget: Option<FuelBudgetClass>,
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

#[cfg(feature = "aot")]
#[derive(Clone)]
struct SharedLoader(Arc<std::sync::Mutex<Box<dyn crate::engine::Loader>>>);

#[cfg(feature = "aot")]
impl crate::engine::Loader for SharedLoader {
    fn load(&mut self, module: &crate::engine::ModuleName) -> Option<Vec<u8>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .load(module)
    }
}

#[cfg(feature = "aot")]
struct AotState {
    keys: Keys,
    measured: bool,
    gc_stress: crate::GcStress,
    stack_bytes: usize,
    custom_loader: Option<SharedLoader>,
    compiled: bool,
    lookup_done: bool,
    explain: bool,
}

#[cfg(feature = "aot")]
impl AotState {
    fn new(keys: Keys, measured: bool, compiled: bool, lookup_done: bool) -> Self {
        Self {
            keys,
            measured,
            gc_stress: crate::GcStress::Off,
            stack_bytes: crate::DEFAULT_ASSUMED_STACK_BYTES,
            custom_loader: None,
            compiled,
            lookup_done,
            explain: false,
        }
    }
}

/// One team's interpreter. It consumes filtered sessions and returns ordinary orders, without I/O or threads.
/// Call it once per increasing simulation tick; the native worker supplies wall-time enforcement.
pub struct LuaTeam {
    slots: Vec<SlotId>,
    last_turn: TeamTurn,
    lua: Lua,
    state: api::Shared,
    scripts: Vec<Script>,
    schedules: Vec<Schedule>,
    diagnostics: Vec<String>,
    limits: Limits,
    #[cfg(feature = "aot")]
    aot: AotState,
    initialization_fuel: u64,
    separate_initialization: bool,
    tick_fuel: u64,
    seat_fuel: Option<u64>,
    seat_fuel_class: Option<FuelBudgetClass>,
    active_script: String,
    active_phase: &'static str,
    last_fuel_budget: Option<FuelBudgetClass>,
    source_bytes: usize,
    last_tick: Option<u32>,
    last_selection_tick: Option<u32>,
    selection_syntax_error: Option<Error>,
    modules: Option<Arc<crate::modules::Sources>>,
    module_root: Option<Value>,
    module_scope: crate::modules::ModuleScope,
    incoming_chat: Option<chat::Inbox>,
    default_mode: Value,
    default_auxiliary: Value,
    hook_activity: HookActivity,
    collect_callback_errors: bool,
    callback_errors: Vec<CallbackFailure>,
    failed_initializations: Vec<bool>,
    /// Whether the current think has spent a script's one-time initialization fuel, which a tick's wall deadline is
    /// not sized for. Shared so that the native worker's caller can read it while the think runs.
    initializing: Arc<AtomicBool>,
    /// The snapshot before the current one, whose memory the next one takes over. Shared as `initializing` is.
    spare: SpareSnapshot,
    #[cfg(feature = "native")]
    fuel_exhaustions: u64,
    #[cfg(feature = "native")]
    exhaustions_by_class: FuelExhaustionsByClass,
}

const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<LuaTeam>();
};

impl dotaoss_bot_sdk::Bot for LuaTeam {
    fn seats(&self) -> &[SlotId] {
        &self.slots
    }

    fn set_stack_bytes(&mut self, bytes: usize) {
        LuaTeam::set_stack_bytes(self, bytes);
    }

    fn think(
        &mut self,
        turn: dotaoss_bot_sdk::Turn<'_>,
        out: &mut dotaoss_bot_sdk::Commands,
    ) -> Result<(), dotaoss_bot_sdk::BotError> {
        use dotaoss_bot_sdk::BotError;
        let _ = turn.validate(&self.slots, out)?;
        if self
            .last_tick
            .is_some_and(|tick| tick.checked_add(1) != Some(turn.tick.index()))
        {
            return Err(BotError::new(dotaoss_bot_sdk::memory::MemoryError(
                "repeated or missing bot turn",
            )));
        }
        self.last_turn = self.think_team(turn.sessions).map_err(BotError::new)?;
        for bot in &self.last_turn.bots {
            for order in &bot.orders {
                out.push(bot.slot, order.clone()).map_err(BotError::new)?;
            }
            for action in &bot.actions {
                out.action(bot.slot, *action).map_err(BotError::new)?;
            }
            for line in &bot.chat {
                out.say(bot.slot, line.clone()).map_err(BotError::new)?;
            }
        }
        Ok(())
    }
}

impl LuaTeam {
    /// Diagnostics of the latest turn run through the shared bot interface.
    pub fn last_turn(&self) -> &TeamTurn {
        &self.last_turn
    }

    /// Whether this team's VM is running a compiled ahead-of-time pack program rather than the
    /// open-mode evaluator/interpreter.
    #[must_use]
    pub fn is_aot_compiled(&self) -> bool {
        #[cfg(feature = "aot")]
        {
            self.aot.compiled
        }
        #[cfg(not(feature = "aot"))]
        {
            false
        }
    }

    /// Enables or disables AOT deoptimization explanation logging on this team's VM.
    pub fn set_aot_explain(&mut self, enabled: bool) {
        #[cfg(feature = "aot")]
        {
            self.aot.explain = enabled;
        }
        crate::engine::explain(&mut self.lua, enabled);
    }

    /// Drains any AOT deoptimization explanations recorded since the previous call.
    pub fn take_aot_explained(&mut self) -> Vec<String> {
        crate::engine::take_explained(&mut self.lua)
    }

    /// Configures the native thread stack budget in bytes for AOT-compiled Lua execution and
    /// anchors the runtime stack guard to the current thread's stack frame.
    ///
    /// Newly created [`LuaTeam`] instances conservatively assume
    /// [`crate::DEFAULT_ASSUMED_STACK_BYTES`] (2 MiB, matching `std::thread`'s default). Call
    /// this near the top of the thread driving [`LuaTeam::think`] when that thread was spawned
    /// with a larger stack (such as [`crate::required_stack_size`], 16 MiB), or after moving a
    /// `LuaTeam` to another thread. No-op when `feature = "aot"` is disabled.
    ///
    /// **Safety contract:** passing a value larger than the executing thread's actual OS stack
    /// disables timely guard trips and can abort the process on deep compiled recursion.
    ///
    /// **Parity note:** at 16 MiB, deeply recursive Lua functions with large native frames
    /// (e.g. ~60 live table-valued locals per call) hit the stack guard earlier (~1,750 frames)
    /// and spend different fuel than the interpreter's 10,000-frame limit; exact fuel and depth
    /// parity on such deep recursion requires at least a 128 MiB thread stack.
    pub fn set_stack_bytes(&mut self, bytes: usize) {
        #[cfg(feature = "aot")]
        {
            self.aot.stack_bytes = bytes;
            self.lua.set_stack_bytes(bytes);
        }
        #[cfg(not(feature = "aot"))]
        {
            let _ = bytes;
        }
    }

    fn set_lobby(
        &mut self,
        map: MapId,
        rules: dotaoss_proto::RulePreset,
        lobby: &dotaoss_client_sdk::Lobby,
        reset_picks: bool,
    ) -> Result<(), BindingError> {
        let mut state = self.state.borrow_mut();
        state.selection_lobby = Some(crate::api::players::SelectionLobby::new(
            map, rules, lobby, &state,
        )?);
        if reset_picks {
            state.picks.fill(None);
            state.cm_actions.clear();
        }
        Ok(())
    }

    /// Supplies the public lobby roster for pack selection before any callbacks run.
    pub fn set_selection_lobby(
        &mut self,
        map: MapId,
        rules: dotaoss_proto::RulePreset,
        lobby: &dotaoss_client_sdk::Lobby,
    ) -> Result<(), BindingError> {
        if self.last_tick.is_some() || self.last_selection_tick.is_some() {
            return Err(BindingError::Configuration(
                "the selection lobby must be set before execution",
            ));
        }
        self.set_lobby(map, rules, lobby, false)
    }

    /// Refreshes the public lobby roster during multi-frame hero selection (e.g. Captains Mode).
    pub fn update_selection_lobby(
        &mut self,
        map: MapId,
        rules: dotaoss_proto::RulePreset,
        lobby: &dotaoss_client_sdk::Lobby,
    ) -> Result<(), BindingError> {
        if self.last_tick.is_some() {
            return Err(BindingError::Configuration(
                "the selection lobby cannot be updated after gameplay begins",
            ));
        }
        self.set_lobby(map, rules, lobby, true)
    }

    /// Drains any Captains Mode actions (`SetCMCaptain`, `CMBanHero`, `CMPickHero`) emitted by the
    /// latest selection frame.
    pub fn take_cm_actions(&mut self) -> Vec<crate::CmAction> {
        std::mem::take(&mut self.state.borrow_mut().cm_actions)
    }

    /// Returns any Captains Mode actions emitted by the latest selection frame without draining.
    pub fn cm_actions(&self) -> Vec<crate::CmAction> {
        self.state.borrow().cm_actions.clone()
    }

    /// Whether a valid `hero_selection.lua` script is loaded for this team.
    pub fn has_hero_selection_script(&self) -> bool {
        self.selection_syntax_error.is_none()
            && self.script_index(None, ScriptKind::HeroSelection).is_some()
    }

    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    pub(crate) fn refresh_selection_lobby(
        &mut self,
        map: MapId,
        rules: dotaoss_proto::RulePreset,
        lobby: &dotaoss_client_sdk::Lobby,
    ) -> Result<(), BindingError> {
        self.set_lobby(map, rules, lobby, true)
    }

    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    pub fn selection_proposals(&self) -> Vec<BotSeat> {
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

    /// Drops what the heroes are taken to be doing on this team's orders, for a host that did not send
    /// those orders. The next turn then finds each hero as its unit is, not busy with an order it never
    /// got. The courier and the other bodies keep their actions.
    pub fn forget_hero_actions(&mut self) {
        for bot in &mut self.state.borrow_mut().bots {
            bot.actions[0].clear(false);
            bot.reset_body_continuations(0, true);
        }
    }

    /// Lists the actual installed API in an isolated interpreter, without loading a pack.
    /// Each line is a tab-separated namespace and name; this is a presence inventory, not a signature check.
    pub fn api_catalogue() -> Result<String, BindingError> {
        let mut team = Self::new(
            Team::Radiant,
            &[BotSeat {
                slot: SlotId::of::<0>(),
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
            limits.fuel_per_call.min(MAX_INITIALIZATION_FUEL),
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
            initialization_fuel != limits.fuel_per_call,
        )
    }

    #[cfg(feature = "native")]
    pub fn new_with_isolated_initialization(
        team: dotaoss_proto::Team,
        seats: &[BotSeat],
        limits: crate::engine::Limits,
        initialization_fuel: u64,
        keys: crate::engine::Keys,
    ) -> Result<Self, BindingError> {
        if initialization_fuel > MAX_INITIALIZATION_FUEL {
            return Err(BindingError::Configuration(
                "script initialization fuel exceeds host limit",
            ));
        }
        Self::build(team, seats, limits, initialization_fuel, keys, false, true)
    }

    #[cfg(feature = "native")]
    pub fn turn_fuel(&self) -> (u64, u64) {
        (self.tick_fuel_spent(), self.fuel_exhaustions)
    }

    #[cfg(feature = "native")]
    pub fn fuel_exhaustions(&self) -> FuelExhaustionsByClass {
        self.exhaustions_by_class
    }

    #[cfg(feature = "native")]
    fn record_fuel_failure(&mut self, class: Option<FuelBudgetClass>) {
        if let Some(class) = class {
            self.fuel_exhaustions += 1;
            self.exhaustions_by_class.record(class);
        }
    }

    #[cfg(feature = "native")]
    #[allow(
        clippy::too_many_arguments,
        reason = "internal constructor forwarding team setup fields with pre-frozen module sources"
    )]
    pub(crate) fn new_with_sources(
        team: Team,
        seats: &[BotSeat],
        limits: Limits,
        initialization_fuel: u64,
        keys: Keys,
        measured: bool,
        separate_initialization: bool,
        declared_bot_slots: &[SlotId],
        sources: Arc<crate::modules::Sources>,
        aot_explain: bool,
    ) -> Result<Self, BindingError> {
        if initialization_fuel > MAX_INITIALIZATION_FUEL {
            return Err(BindingError::Configuration(
                "script initialization fuel exceeds host limit",
            ));
        }
        let limits = limits.with_math_mode(crate::MathMode::Deterministic);
        #[cfg(feature = "aot")]
        let (lua, aot_compiled) =
            match crate::engine::lookup_pack(&sources.fingerprint, sources.prepare, limits) {
                Some(program) => (
                    crate::engine::open_program(
                        program,
                        limits,
                        keys,
                        crate::DEFAULT_ASSUMED_STACK_BYTES,
                    )?,
                    true,
                ),
                None => (crate::engine::open_fallback(limits, keys)?, false),
            };
        #[cfg(not(feature = "aot"))]
        let lua = crate::engine::open_fallback(limits, keys)?;
        let mut lua_team = Self::build_with_lua(
            team,
            seats,
            limits,
            initialization_fuel,
            keys,
            measured,
            separate_initialization,
            lua,
            #[cfg(feature = "aot")]
            aot_compiled,
            #[cfg(feature = "aot")]
            true,
        )?;
        if aot_explain {
            lua_team.set_aot_explain(true);
        }
        if !declared_bot_slots.is_empty() {
            lua_team.set_bot_declarations(declared_bot_slots)?;
        }
        lua_team.set_sources(sources)?;
        Ok(lua_team)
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
        let limits = limits.with_math_mode(crate::MathMode::Deterministic);
        let lua = crate::engine::open_fallback(limits, keys)?;
        Self::build_with_lua(
            team,
            seats,
            limits,
            initialization_fuel,
            keys,
            measured,
            separate_initialization,
            lua,
            #[cfg(feature = "aot")]
            false,
            #[cfg(feature = "aot")]
            false,
        )
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "internal constructor forwarding build parameters alongside opened Lua instance"
    )]
    fn build_with_lua(
        team: Team,
        seats: &[BotSeat],
        limits: Limits,
        initialization_fuel: u64,
        keys: Keys,
        measured: bool,
        separate_initialization: bool,
        mut lua: Lua,
        #[cfg(feature = "aot")] aot_compiled: bool,
        #[cfg(feature = "aot")] aot_lookup_done: bool,
    ) -> Result<Self, BindingError> {
        validate_seats(team, seats)?;
        // Platform math would make a script's orders depend on the host's libm, so no embedder may select it.
        let limits = limits.with_math_mode(crate::MathMode::Deterministic);
        let state = api::Shared::new(State::new(team, seats, keys));
        let statistics = measured.then(crate::statistics::collector);
        state.borrow_mut().statistics = statistics.clone();
        let (default_mode, default_auxiliary) =
            init_lua(&mut lua, state.clone(), statistics.as_ref())?;
        let mut slots: Vec<_> = seats.iter().map(|seat| seat.slot).collect();
        slots.sort_unstable();
        Ok(Self {
            slots,
            last_turn: TeamTurn::default(),
            lua,
            state,
            scripts: Vec::new(),
            schedules: (0..seats.len()).map(|_| Schedule::default()).collect(),
            diagnostics: Vec::new(),
            limits,
            #[cfg(feature = "aot")]
            aot: AotState::new(keys, measured, aot_compiled, aot_lookup_done),
            initialization_fuel,
            separate_initialization,
            tick_fuel: limits.fuel_per_tick,
            seat_fuel: None,
            seat_fuel_class: None,
            active_script: String::new(),
            active_phase: "",
            last_fuel_budget: None,
            source_bytes: 0,
            last_tick: None,
            last_selection_tick: None,
            selection_syntax_error: None,
            modules: None,
            module_root: None,
            module_scope: crate::modules::ModuleScope::default(),
            incoming_chat: None,
            default_mode,
            default_auxiliary,
            hook_activity: HookActivity::default(),
            collect_callback_errors: false,
            callback_errors: Vec::with_capacity(MAX_CALLBACK_FAILURES),
            failed_initializations: vec![false; MAX_SCRIPTS],
            initializing: Arc::default(),
            spare: SpareSnapshot::default(),
            #[cfg(feature = "native")]
            fuel_exhaustions: 0,
            #[cfg(feature = "native")]
            exhaustions_by_class: FuelExhaustionsByClass::default(),
        })
    }

    #[cfg(feature = "aot")]
    fn reopen_aot_program(
        &mut self,
        program: &'static luagee_aot_rt::rt::Program,
    ) -> Result<(), BindingError> {
        let (team, seats, declared_bots, selection_lobby, picks, cm_actions) = {
            let mut old = self.state.borrow_mut();
            (
                old.team,
                old.seats.clone(),
                old.declared_bots,
                old.selection_lobby.take(),
                old.picks.clone(),
                std::mem::take(&mut old.cm_actions),
            )
        };
        let mut lua =
            crate::engine::open_program(program, self.limits, self.aot.keys, self.aot.stack_bytes)?;
        let state = api::Shared::new(State::new(team, &seats, self.aot.keys));
        let statistics = self.aot.measured.then(crate::statistics::collector);
        {
            let mut borrowed = state.borrow_mut();
            borrowed.declared_bots = declared_bots;
            borrowed.selection_lobby = selection_lobby;
            borrowed.picks = picks;
            borrowed.cm_actions = cm_actions;
            borrowed.statistics = statistics.clone();
        }
        let (default_mode, default_auxiliary) =
            init_lua(&mut lua, state.clone(), statistics.as_ref())?;
        if let Some(loader) = self.aot.custom_loader.clone() {
            lua.set_loader(loader);
        }
        lua.set_gc_stress(self.aot.gc_stress);
        crate::engine::explain(&mut lua, self.aot.explain);
        self.lua = lua;
        self.state = state;
        self.default_mode = default_mode;
        self.default_auxiliary = default_auxiliary;
        self.aot.compiled = true;
        Ok(())
    }

    /// A trusted, bounded loader. Native packs are preloaded so loading cannot block a think.
    pub fn set_loader(&mut self, loader: impl crate::engine::Loader + 'static) {
        #[cfg(feature = "aot")]
        {
            let shared = SharedLoader(Arc::new(std::sync::Mutex::new(Box::new(loader))));
            self.aot.custom_loader = Some(shared.clone());
            self.lua.set_loader(shared);
        }
        #[cfg(not(feature = "aot"))]
        {
            self.lua.set_loader(loader);
        }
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
        #[cfg(feature = "aot")]
        if !self.aot.compiled && !self.aot.lookup_done && self.scripts.is_empty() {
            self.aot.lookup_done = true;
            if let Some(program) =
                crate::engine::lookup_pack(&modules.fingerprint, modules.prepare, self.limits)
            {
                self.reopen_aot_program(program)?;
            }
        }
        let root = self
            .lua
            .vm()
            .userdata(modules.clone(), None, modules.retained_bytes)?;
        self.lua.pin(root)?;
        self.module_scope.install(&mut self.lua, modules.clone())?;
        if modules.prepare {
            self.lua.begin_tick();
            use_dotas_lua_library(&mut self.lua)?;
            api::install_workshop_extensions(&mut self.lua, self.state.clone())?;
            api::abilities::install_workshop_index(&mut self.lua, &self.state)?;
            self.lua.collect()?;
        }
        let mut state = self.state.borrow_mut();
        state.activity_profiles = modules.activity_profiles.clone();
        state.workshop_layout = modules.prepare;
        state
            .mutable_vectors
            .store(modules.prepare, Ordering::Relaxed);
        self.modules = Some(modules);
        self.module_root = Some(root);
        Ok(())
    }

    /// Exercises binding roots under the interpreter's collection stress modes.
    pub fn set_gc_stress(&mut self, stress: crate::engine::GcStress) {
        #[cfg(feature = "aot")]
        {
            self.aot.gc_stress = stress;
        }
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
        if self.script_index((!shared).then_some(slot), kind).is_some() {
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
            let globals = self.lua.globals();
            self.lua
                .vm()
                .raw_set_field(metatable, b"__index", Value::Table(globals))?;
            self.lua.vm().set_metatable(environment, Some(metatable))?;
            let label = name.to_owned();
            let name = self.lua.string(name.as_bytes())?;
            self.lua.pin(name)?;
            roots.push(name);
            self.lua.set_env(function, environment)?;
            Ok(Script {
                slot,
                kind,
                function,
                environment,
                name,
                label,
                initialized: false,
                init_budget_used: false,
                load_failures: 0,
                load_retry_at: 0,
            })
        })();
        if result.is_err() {
            for root in roots {
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "preserving the original script load error during best-effort root rollback"
                )]
                let _ = self.lua.unpin(root);
            }
        }
        result
    }

    pub fn think(&mut self, session: &BotSession) -> Result<TeamTurn, BindingError> {
        self.think_team(&[session])
    }

    pub fn think_team(&mut self, sessions: &[&BotSession]) -> Result<TeamTurn, BindingError> {
        let first = *sessions.first().ok_or(BindingError::Configuration(
            "think needs this team's filtered session",
        ))?;
        if first.team() != self.state.borrow().team {
            return Err(BindingError::Configuration(
                "think needs this team's filtered session",
            ));
        }
        let snapshot = self.spare.capture_team(sessions)?;
        self.think_snapshot(snapshot)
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
        let assign_lanes =
            snapshot.map.id == dotaoss_core::DOTA_ID && snapshot.rules().preset.is_standard_dota();
        let activity_before = self.hook_activity;
        let previous_tick = self.last_tick.replace(tick);
        self.replace_snapshot(snapshot)?;
        self.begin_host_tick();
        let seats = self.state.borrow().seats.clone();
        self.state.borrow_mut().current_slot = None;
        self.module_scope.set(None);
        self.callback_errors.clear();
        let paths = self
            .state
            .borrow_mut()
            .workshop_paths
            .as_mut()
            .map(|paths| (paths.dispatch, std::mem::take(&mut paths.pending)));
        self.failed_initializations.fill(false);
        for (failed, script) in self.failed_initializations.iter_mut().zip(&self.scripts) {
            *failed = script.load_retry_at > tick;
        }
        self.collect_callback_errors = true;
        if seats.len() > 1 {
            // Reserve at least an equal share for the team's seats so team hooks cannot starve them.
            let team_share = self.limits.fuel_per_tick / (seats.len() as u64 + 1);
            self.seat_fuel = Some(team_share);
            self.seat_fuel_class = Some(FuelBudgetClass::TeamShare);
        }
        if assign_lanes && let Err(error) = self.assign_lanes() {
            self.record_callback_error(error);
        }
        self.run_team();
        self.seat_fuel = None;
        self.seat_fuel_class = None;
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
                self.seat_fuel_class = Some(FuelBudgetClass::SeatShare);
            }
            self.state.borrow_mut().current_slot = Some(seat.slot);
            self.module_scope.set(Some(seat.slot));
            self.prepare_seat_turn(index);
            for failure in self.deliver_chat(&chat) {
                self.push_callback_failure(failure);
            }
            if let Some(previous_tick) = previous_tick {
                self.deliver_events(previous_tick);
            }
            if let Some((dispatch, requests)) = &paths {
                for request in requests.iter().filter(|request| request.seat == seat.slot) {
                    let id = Value::Number(f64::from(request.id));
                    self.active_script.clear();
                    self.active_script.push_str("workshop_path");
                    self.active_phase = "PathCallback";
                    if let Err(error) = self.call_script(*dispatch, &[id, request.callback]) {
                        self.record_callback_error(error);
                    }
                    self.state
                        .borrow_mut()
                        .workshop_paths
                        .as_mut()
                        .expect("installed path callbacks")
                        .release(request.id);
                    if let Err(error) = self.lua.unpin(request.callback) {
                        self.last_fuel_budget = None;
                        self.record_callback_error(error);
                    }
                }
            }
            if let Err(error) = self.run_seat(index, seat.slot, tick) {
                self.record_callback_error(error);
            }
            let mut state = self.state.borrow_mut();
            if state.bots[index].actions.pending(None) > 0 {
                state.flush_actions(index, false);
            }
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
                actions: std::mem::take(&mut state.actions),
            });
        }
        self.seat_fuel = None;
        self.seat_fuel_class = None;
        self.state.borrow_mut().current_slot = None;
        self.module_scope.set(None);
        self.collect_callback_errors = false;
        let mut errors = std::mem::take(&mut self.callback_errors);
        for captured in errors.drain(..) {
            let index = seats
                .iter()
                .position(|seat| seat.slot == captured.slot)
                .expect("configured callback seat");
            result.failures.push(self.failure(index, tick, captured));
        }
        self.callback_errors = errors;
        result.hook_activity = self.hook_activity.since(activity_before);
        Ok(result)
    }

    fn deliver_events(&mut self, previous_tick: u32) {
        let (dispatch, deliveries) = {
            let state = self.state.borrow();
            let Some(callbacks) = &state.workshop_callbacks else {
                return;
            };
            (
                callbacks.dispatch,
                api::callbacks::deliveries(&state, previous_tick),
            )
        };
        for index in deliveries {
            self.active_script.clear();
            self.active_script.push_str("workshop_event");
            self.active_phase = "EventCallback";
            self.hook_activity.scripted = self.hook_activity.scripted.saturating_add(1);
            if let Err(error) = self.call_script(dispatch, &[Value::Number(index as f64)]) {
                self.record_callback_error(error);
            }
        }
    }

    fn replace_snapshot(&mut self, mut snapshot: Snapshot) -> Result<(), BindingError> {
        // A think starts with this snapshot: it has not spent initialization fuel yet.
        self.initializing.store(false, Ordering::Release);
        let retired = {
            let mut state = self.state.borrow_mut();
            api::runes::observe(&mut state, &snapshot);
            api::trees::prune(&mut state, &snapshot);
            if state.workshop_layout {
                snapshot.remember(state.snapshot.as_ref());
            }
            self.spare.keep(state.snapshot.replace(snapshot));
            state.purchases = None;
            state.retire_handles()
        };
        for table in retired {
            self.lua.unpin(Value::Table(table))?;
        }
        Ok(())
    }

    fn complete_once(&mut self, index: usize) -> Option<crate::state::PendingOnce> {
        self.state.borrow_mut().policy(index).complete_once()
    }

    /// Runs one selection frame; unknown heroes use the configured fallback and foreign seats are ignored.
    pub fn select_heroes(&mut self, tick: u32) -> Result<SelectionTurn, BindingError> {
        if self.last_tick.is_some() || self.last_selection_tick.is_some_and(|last| tick <= last) {
            return Err(BindingError::Configuration(
                "an increasing selection tick before the match is required",
            ));
        }
        self.last_selection_tick = Some(tick);
        self.begin_host_tick();
        let index = self.script_index(None, ScriptKind::HeroSelection);
        {
            let mut state = self.state.borrow_mut();
            state.selecting = true;
            state.selection_tick = tick;
            state.cm_actions.clear();
        }
        let chat = self.take_chat();
        let mut captured = self.deliver_chat(&chat);
        let previous_calls = self.hook_activity.scripted;
        let ended = if let Some(index) = index {
            self.call_hook(index, "Think", &[])
        } else if let Some(error) = &self.selection_syntax_error {
            self.active_script.clear();
            self.active_script.push_str("bots/hero_selection");
            self.active_phase = "initialization";
            Err(error.clone())
        } else {
            Ok(Vec::new())
        };
        self.state.borrow_mut().selecting = false;
        if let Err(error) = ended {
            captured.push(self.capture_callback_failure(error));
        }
        let failures = captured
            .into_iter()
            .map(|failure| self.failure(0, tick, failure))
            .collect();
        let state = self.state.borrow();
        let in_cm = state
            .selection_lobby
            .as_ref()
            .is_some_and(|lobby| lobby.cm_active);
        let complete = if in_cm {
            self.hook_activity.scripted == previous_calls
                || (state
                    .selection_lobby
                    .as_ref()
                    .and_then(|lobby| lobby.cm.as_ref())
                    .is_some_and(|cm| cm.phase == dotaoss_proto::CaptainsModePhase::HeroAssign)
                    && state.picks.iter().all(Option::is_some))
        } else {
            self.hook_activity.scripted == previous_calls || state.picks.iter().all(Option::is_some)
        };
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

    /// Where this team leaves the snapshots it is done with, for whoever captures the next one.
    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    pub(crate) fn spare_snapshot(&self) -> SpareSnapshot {
        self.spare.clone()
    }

    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    pub(crate) fn selection_initialized(&self) -> bool {
        self.script_index(None, ScriptKind::HeroSelection)
            .is_some_and(|index| self.scripts[index].initialized)
    }

    pub fn prepare_selection(&mut self) -> Result<(), BindingError> {
        if self.selection_syntax_error.is_none()
            && self.script_index(None, ScriptKind::HeroSelection).is_none()
        {
            let slot = self.state.borrow().seats[0].slot;
            match self.add_pack_file(slot, ScriptKind::HeroSelection, "hero_selection") {
                Ok(_) => (),
                Err(BindingError::Lua(error @ Error::Syntax { .. })) => {
                    self.selection_syntax_error = Some(error);
                }
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// Loads each hero override, falling back to its generic override.
    pub fn load_pack(&mut self) -> Result<(), BindingError> {
        self.prepare_selection()?;
        let seats = self.state.borrow().seats.clone();
        self.add_pack_file_lenient(seats[0].slot, ScriptKind::TeamDesires, "team_desires")?;
        for seat in seats {
            let hero = dotaoss_core::hero_def(seat.hero)
                .expect("registered hero")
                .key
                .strip_prefix("npc_dota_hero_")
                .expect("hero key prefix");
            for (prefix, kind) in [
                ("bot", ScriptKind::Takeover),
                ("ability_item_usage", ScriptKind::AbilityItemUsage),
                ("item_purchase", ScriptKind::ItemPurchase),
            ] {
                if !self.add_pack_file_lenient(seat.slot, kind, &format!("{prefix}_{hero}"))? {
                    self.add_pack_file_lenient(seat.slot, kind, &format!("{prefix}_generic"))?;
                }
            }
            if self
                .script_index(Some(seat.slot), ScriptKind::Takeover)
                .is_none()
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
        let hero = dotaoss_core::hero_def(self.state.borrow().seats[seat].hero)
            .expect("registered hero")
            .key
            .strip_prefix("npc_dota_hero_")
            .expect("hero prefix");
        for (index, mode) in BOT_MODES.iter().enumerate() {
            let kind = ScriptKind::Mode((index + 1) as u8);
            if self.script_index(Some(slot), kind).is_some() {
                continue;
            }
            if !self.add_pack_file_lenient(slot, kind, &format!("mode_{mode}_{hero}"))? {
                self.add_pack_file_lenient(slot, kind, &format!("mode_{mode}_generic"))?;
            }
        }
        self.schedules[seat].modes_loaded = true;
        Ok(())
    }

    fn add_pack_file_lenient(
        &mut self,
        slot: SlotId,
        kind: ScriptKind,
        stem: &str,
    ) -> Result<bool, BindingError> {
        let workshop = self.state.borrow().workshop_layout;
        match self.add_pack_file(slot, kind, stem) {
            Err(BindingError::Lua(Error::Syntax { .. })) if workshop => Ok(false),
            other => other,
        }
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
        self.active_script = self.scripts[index].label.clone();
        self.active_phase = "initialization";
        let function = self.scripts[index].function;
        let name = self.scripts[index].name;
        let values = if !self.scripts[index].init_budget_used && self.separate_initialization {
            self.scripts[index].init_budget_used = true;
            self.call_init(function, &[name])
        } else {
            self.scripts[index].init_budget_used = true;
            self.call_script(function, &[name])
        };
        let seat = self.state.borrow().active_bot_index();
        if let Some(seat) = seat {
            self.state.borrow_mut().flush_actions(seat, false);
        }
        let values = values?;
        let environment = match values.first() {
            Some(Value::Table(table)) => *table,
            _ => self
                .lua
                .env(function)
                .ok_or_else(|| runtime_error("script environment is not a table"))?,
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

    pub(super) fn capture_callback_failure(&mut self, mut error: Error) -> CallbackFailure {
        let fuel_budget = if matches!(error, Error::Limit(Limit::FuelPerCall | Limit::FuelPerTick))
        {
            self.last_fuel_budget.or(Some(match error {
                Error::Limit(Limit::FuelPerCall) => FuelBudgetClass::PerCall,
                _ => FuelBudgetClass::TeamTick,
            }))
        } else {
            None
        };
        truncate_error(&mut error);
        let state = self.state.borrow();
        let slot = state.current_slot.unwrap_or(state.seats[0].slot);
        CallbackFailure {
            slot,
            script: self.active_script.clone(),
            phase: self.active_phase,
            fuel_budget,
            error,
        }
    }

    fn push_callback_failure(&mut self, failure: CallbackFailure) {
        #[cfg(feature = "native")]
        self.record_fuel_failure(failure.fuel_budget);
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

    fn record_callback_error(&mut self, error: Error) {
        let failure = self.capture_callback_failure(error);
        self.push_callback_failure(failure);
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
        let function = self
            .lua
            .vm()
            .raw_get_field(environment, hook.as_bytes())
            .map_err(callback_error)?;
        if function == Value::Nil {
            return Ok(Vec::new());
        }
        self.active_script = self.scripts[index].label.clone();
        self.active_phase = hook;
        self.hook_activity.scripted = self.hook_activity.scripted.saturating_add(1);
        let result = self.call_script(function, args);
        let index = self.state.borrow().active_bot_index();
        if let Some(index) = index {
            self.state.borrow_mut().flush_actions(index, false);
        }
        result
    }

    fn run_team(&mut self) {
        let baselines = {
            let state = self.state.borrow();
            state
                .workshop_layout
                .then(|| {
                    state.snapshot.as_ref().and_then(|snapshot| {
                        crate::defaults::baseline_lane_desires(snapshot, state.team)
                    })
                })
                .flatten()
        };
        let index = self.script_index(None, ScriptKind::TeamDesires);
        {
            let mut state = self.state.borrow_mut();
            if index.is_none() {
                state.team_desires = crate::state::TeamDesires::default();
            }
            let (push, defend, farm) =
                baselines.map_or((None, None, None), |(p, d, f)| (Some(p), Some(d), Some(f)));
            state.team_desires.baseline_push = push;
            state.team_desires.baseline_defend = defend;
            state.team_desires.baseline_farm = farm;
        }
        let Some(index) = index else {
            return;
        };
        let mut first_error = None;
        if let Err(error) = self.call_hook(index, "TeamThink", &[]) {
            self.record_team_error(&mut first_error, error);
        }
        let push = self
            .lane_desires(index, "UpdatePushLaneDesires")
            .map_err(|error| self.record_team_error(&mut first_error, error));
        let defend = self
            .lane_desires(index, "UpdateDefendLaneDesires")
            .map_err(|error| self.record_team_error(&mut first_error, error));
        if let (Ok(push), Ok(defend)) = (push, defend) {
            let mut state = self.state.borrow_mut();
            state.team_desires.push = push;
            state.team_desires.defend = defend;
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
        if let Some(failure) = first_error {
            self.push_callback_failure(failure);
        }
    }

    fn decode_roam_desire(
        &mut self,
        values: &[Value],
    ) -> Result<(f64, Option<dotaoss_proto::EntityId>), Error> {
        let (raw_desire, raw_target) = match values.first() {
            Some(&Value::Table(table)) => self.with_budget(|vm| {
                vm.charge_fuel(4)?;
                Ok((
                    vm.raw_get(table, Value::Number(1.0))?,
                    vm.raw_get(table, Value::Number(2.0))?,
                ))
            })?,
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
        let Some(index) = self.script_index(None, ScriptKind::HeroSelection) else {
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
        let lanes = self.with_budget(|vm| {
            vm.charge_fuel(32)?;
            let mut lanes = [0; 5];
            for (index, lane) in lanes.iter_mut().enumerate() {
                *lane = match vm.raw_get(table, Value::Number((index + 1) as f64))? {
                    Value::Nil | Value::Number(0.0) => 0,
                    Value::Number(1.0) => 1,
                    Value::Number(2.0) => 2,
                    Value::Number(3.0) => 3,
                    _ => {
                        return Err(
                            vm.error("UpdateLaneAssignments lanes must be integers in 0..3")
                        );
                    }
                };
            }
            Ok(lanes)
        })?;
        self.state.borrow_mut().assigned_lanes = lanes;
        Ok(())
    }

    fn record_team_error(&mut self, first: &mut Option<CallbackFailure>, error: Error) {
        let captured = self.capture_callback_failure(error);
        if first.is_none() {
            *first = Some(captured);
        } else {
            #[cfg(feature = "native")]
            self.record_fuel_failure(captured.fuel_budget);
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
        let workshop = self.state.borrow().workshop_layout;
        self.with_budget(|vm| decode_lane_desires(vm, value, workshop))
    }

    fn run_seat(&mut self, seat: usize, slot: SlotId, tick: u32) -> Result<(), Error> {
        let takeover = self.script_index(Some(slot), ScriptKind::Takeover);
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
        if !workshop || !full_takeover {
            self.run_usage(slot, full_takeover, workshop, minion.is_some())?;
        }
        let purchase = self.script_index(Some(slot), ScriptKind::ItemPurchase);
        if let Some(index) = purchase
            && self.has_hook(index, "ItemPurchaseThink")?
        {
            self.call_hook(index, "ItemPurchaseThink", &[])?;
        } else if !full_takeover {
            self.call_auxiliary(crate::defaults::AuxiliaryHook::Purchase)?;
        }
        self.run_minions(slot, minion)
    }

    fn run_usage(
        &mut self,
        slot: SlotId,
        full_takeover: bool,
        workshop: bool,
        has_minion_script: bool,
    ) -> Result<(), Error> {
        let usage = self.script_index(Some(slot), ScriptKind::AbilityItemUsage);
        let mut default_item = false;
        for (hook, default) in [
            (
                "AbilityUsageThink",
                Some(crate::defaults::AuxiliaryHook::Ability),
            ),
            ("ItemUsageThink", None),
            (
                "CourierUsageThink",
                Some(crate::defaults::AuxiliaryHook::Courier),
            ),
            ("BuybackUsageThink", None),
            (
                "AbilityLevelUpThink",
                Some(crate::defaults::AuxiliaryHook::Level),
            ),
        ] {
            if let Some(index) = usage
                && self.has_hook(index, hook)?
            {
                self.call_hook(index, hook, &[])?;
            } else if !full_takeover
                && !(hook == "CourierUsageThink" && !workshop && has_minion_script)
                && let Some(default) = default
            {
                self.call_auxiliary(default)?;
            } else if !full_takeover && hook == "ItemUsageThink" {
                default_item = true;
            }
        }
        if default_item {
            self.call_auxiliary(crate::defaults::AuxiliaryHook::Item)?;
        }
        Ok(())
    }

    fn call_auxiliary(&mut self, hook: crate::defaults::AuxiliaryHook) -> Result<(), Error> {
        self.active_script.clear();
        self.active_script.push_str("default_bot");
        self.active_phase = "default_auxiliary";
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
        let workshop = self.state.borrow().workshop_layout;
        if self.schedules[seat]
            .next_arbitration
            .is_none_or(|next| tick >= next)
        {
            let mut best = None;
            let (mut best_weight, mut desire) = (0.0, 0.0);
            for mode in 1..=BOT_MODES.len() as u8 {
                let index = self.script_index(Some(slot), ScriptKind::Mode(mode));
                if index.is_none() && !dotaoss_bot::falls_back_to_stock(mode) {
                    continue;
                }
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
                let value = match mode_desire(mode, values.first().copied(), workshop)? {
                    Some(value) => value,
                    None => self.call_default(mode, false)?,
                };
                let bid = ActiveMode {
                    mode,
                    script: index,
                };
                let weight = bid_weight(value, self.schedules[seat].active == Some(bid));
                if weight > best_weight {
                    best = Some(bid);
                    (best_weight, desire) = (weight, value);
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
        self.active_script.clear();
        self.active_script.push_str("default_bot");
        self.active_phase = "default_mode";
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

    fn script_index(&self, slot: Option<SlotId>, kind: ScriptKind) -> Option<usize> {
        self.scripts
            .iter()
            .position(|script| script.kind == kind && slot.is_none_or(|slot| script.slot == slot))
    }

    fn prepare_seat_turn(&mut self, index: usize) {
        {
            let mut state = self.state.borrow_mut();
            // The first seat carries any MatchAction::DebugPause staged by a team hook in `state.actions`.
            state.orders.clear();
            state.chat.clear();
        }
        let _ = self.complete_once(index);
        self.state.borrow_mut().flush_actions(index, true);
    }

    fn begin_host_tick(&mut self) {
        self.tick_fuel = self.limits.fuel_per_tick;
        self.seat_fuel = None;
        self.seat_fuel_class = None;
        self.last_fuel_budget = None;
        self.lua.begin_tick();
    }

    fn tick_fuel_spent(&self) -> u64 {
        self.limits.fuel_per_tick.saturating_sub(self.tick_fuel)
    }

    fn call_budget(&self) -> (u64, Limit, FuelBudgetClass) {
        let (available, seat_binding) = match self.seat_fuel {
            Some(seat) if seat < self.tick_fuel => (seat, true),
            _ => (self.tick_fuel, false),
        };
        if self.limits.fuel_per_call <= available {
            (
                self.limits.fuel_per_call,
                Limit::FuelPerCall,
                FuelBudgetClass::PerCall,
            )
        } else if seat_binding {
            (
                available,
                Limit::FuelPerTick,
                self.seat_fuel_class.unwrap_or(FuelBudgetClass::SeatShare),
            )
        } else {
            (available, Limit::FuelPerTick, FuelBudgetClass::TeamTick)
        }
    }

    fn spend_fuel(&mut self, spent: u64) {
        self.tick_fuel = self.tick_fuel.saturating_sub(spent);
        if let Some(seat) = &mut self.seat_fuel {
            *seat = seat.saturating_sub(spent);
        }
    }

    pub(super) fn call_script(
        &mut self,
        function: Value,
        args: &[Value],
    ) -> Result<Vec<Value>, Error> {
        let (budget, limit, class) = self.call_budget();
        let (result, spent) = self
            .lua
            .call_with_budget(function, args, budget, limit, true);
        self.spend_fuel(spent);
        self.last_fuel_budget = matches!(
            result,
            Err(Error::Limit(Limit::FuelPerCall | Limit::FuelPerTick))
        )
        .then_some(class);
        result
    }

    fn call_init(&mut self, function: Value, args: &[Value]) -> Result<Vec<Value>, Error> {
        if self.initialization_fuel == 0 {
            self.last_fuel_budget = Some(FuelBudgetClass::Initialization);
            return Err(Error::Limit(Limit::FuelPerCall));
        }
        self.initializing.store(true, Ordering::Release);
        let result = self
            .lua
            .call_with_budget(
                function,
                args,
                self.initialization_fuel,
                Limit::FuelPerCall,
                false,
            )
            .0;
        self.last_fuel_budget = matches!(
            result,
            Err(Error::Limit(Limit::FuelPerCall | Limit::FuelPerTick))
        )
        .then_some(FuelBudgetClass::Initialization);
        result
    }

    fn with_budget<T>(
        &mut self,
        f: impl FnOnce(&mut Vm) -> Result<T, LuaError>,
    ) -> Result<T, Error> {
        let (budget, limit, class) = self.call_budget();
        let (result, spent) = self.lua.with_budget(budget, limit, f);
        self.spend_fuel(spent);
        self.last_fuel_budget = matches!(
            result,
            Err(Error::Limit(Limit::FuelPerCall | Limit::FuelPerTick))
        )
        .then_some(class);
        result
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
        Ok(self
            .lua
            .vm()
            .raw_get_field(environment, hook.as_bytes())
            .map_err(callback_error)?
            != Value::Nil)
    }

    fn transition(
        &mut self,
        seat: usize,
        next: Option<ActiveMode>,
        desire: f64,
    ) -> Result<(), Error> {
        let mode = next.map_or(0, |active| active.mode);
        if self.schedules[seat].active != next {
            let previous = self.schedules[seat].active;
            if let Some(ActiveMode {
                script: Some(index),
                ..
            }) = previous
            {
                self.call_hook(index, "OnEnd", &[])?;
            }
            self.schedules[seat].active = next;
            {
                let mut state = self.state.borrow_mut();
                if previous.is_some_and(|active| engine_mode(active.mode) == 2)
                    && state.bots[seat].default_target
                {
                    state.bots[seat].target = None;
                    state.bots[seat].default_target = false;
                }
                state.bots[seat].mode = mode;
                state.bots[seat].desire = desire;
            }
            if let Some(ActiveMode {
                script: Some(index),
                ..
            }) = next
            {
                self.call_hook(index, "OnStart", &[])?;
            }
        } else {
            let mut state = self.state.borrow_mut();
            state.bots[seat].mode = mode;
            state.bots[seat].desire = desire;
        }
        Ok(())
    }

    fn minion_script(
        &mut self,
        slot: SlotId,
        takeover: Option<usize>,
    ) -> Result<Option<usize>, Error> {
        let dedicated = self.script_index(Some(slot), ScriptKind::Minion);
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
            let value = crate::engine::with_vm(&mut self.lua, |vm| {
                self.state.borrow_mut().handle(vm, Some(unit))
            })
            .map_err(callback_error)?;
            self.call_hook(index, "MinionThink", &[value])?;
        }
        Ok(())
    }

    fn failure(&mut self, index: usize, tick: u32, mut captured: CallbackFailure) -> ScriptFailure {
        truncate_error(&mut captured.error);
        let schedule = &mut self.schedules[index];
        let report = if matches!(
            captured.error,
            Error::Limit(Limit::FuelPerCall | Limit::FuelPerTick)
        ) {
            schedule.fuel_exhaustions = schedule.fuel_exhaustions.saturating_add(1);
            let report = schedule
                .last_warning
                .is_none_or(|last| tick.saturating_sub(last) >= WARNING_INTERVAL);
            if report {
                schedule.last_warning = Some(tick);
            }
            report
        } else {
            let mut message = captured.error.to_string();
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
            slot: captured.slot,
            script: captured.script,
            phase: captured.phase,
            error: captured.error,
            fuel_budget: captured.fuel_budget,
            fuel_exhaustions: schedule.fuel_exhaustions,
            report,
        }
    }
}

fn init_lua(
    lua: &mut Lua,
    state: api::Shared,
    statistics: Option<&crate::statistics::SharedStatistics>,
) -> Result<(Value, Value), BindingError> {
    let storage = lua
        .vm()
        .userdata(state.clone(), None, crate::state::HOST_STORAGE_BYTES)?;
    lua.pin(storage)?;
    install_team_globals(lua, state.clone(), statistics)?;
    let helpers = install_host_helpers(lua, state.clone())?;
    api::undefined_reads::install(lua, state)?;
    // Trace the installed catalogue at setup so its first collection is outside the first Think.
    lua.collect()?;
    Ok(helpers)
}

fn install_team_globals(
    lua: &mut Lua,
    state: api::Shared,
    statistics: Option<&crate::statistics::SharedStatistics>,
) -> Result<(), BindingError> {
    let mutable = state.borrow().mutable_vectors.clone();
    let vectors = vector::install_measured(lua, statistics, Some(mutable))?;
    api::install(lua, state, vectors)
}

/// The Lua a Workshop pack sees in Dota 7.42a: 5.1 without `debug` and `utf8`, and with the 5.0 names `string.gfind`
/// and `math.mod`, which its 5.1 keeps for `string.gmatch` and `math.fmod`. A pack's error handlers that call
/// `debug.traceback` raise there, so they must raise here too.
fn use_dotas_lua_library(lua: &mut Lua) -> Result<(), BindingError> {
    for absent in ["debug", "utf8"] {
        lua.set_global(absent, Value::Nil)?;
    }
    for (library, current_name, old_name) in
        [("string", "gmatch", "gfind"), ("math", "fmod", "mod")]
    {
        let Value::Table(table) = lua.global(library)? else {
            return Err(BindingError::Configuration(
                "the Lua string and math libraries must exist before Dota's aliases are added",
            ));
        };
        let function = lua.vm().raw_get_field(table, current_name.as_bytes())?;
        lua.vm()
            .raw_set_field(table, old_name.as_bytes(), function)?;
    }
    if let Value::Table(package) = lua.global("package")?
        && lua.vm().raw_get_field(package, b"path")? == Value::Nil
    {
        let path = lua.string(b"./?.lua")?;
        lua.vm().raw_set_field(package, b"path", path)?;
    }
    Ok(())
}

fn install_host_helpers(lua: &mut Lua, state: api::Shared) -> Result<(Value, Value), BindingError> {
    let default_mode = crate::defaults::install(lua, state.clone())?;
    lua.pin(default_mode)?;
    let default_auxiliary = crate::defaults::install_auxiliary(lua, state)?;
    lua.pin(default_auxiliary)?;
    Ok((default_mode, default_auxiliary))
}

fn validate_seats(team: Team, seats: &[BotSeat]) -> Result<(), BindingError> {
    crate::api::players::validate_team_size(seats.len())?;
    if team == Team::Neutral || seats.is_empty() {
        return Err(BindingError::Configuration(
            "a Lua team needs one to five seats on a playing side",
        ));
    }
    for (index, seat) in seats.iter().enumerate() {
        if dotaoss_core::hero_def(seat.hero).is_none()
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

/// What a mode's desire weighs against the others' bids: a tenth more for the mode that already
/// runs, so that two close desires do not flip the hero back and forth.
#[expect(
    clippy::float_arithmetic,
    reason = "a desire is a Lua number, and one IEEE 754 product is the same on every host"
)]
fn bid_weight(desire: f64, running: bool) -> f64 {
    if running { desire * 1.1 } else { desire }
}

/// A mode's `GetDesire` result: none (nil or nothing) asks for the native desire. A Workshop pack
/// may want a mode by more than 1, which outbids every mode that wants no more than all of it. A
/// negative, boolean or non-finite answer contributes no desire.
fn mode_desire(mode: u8, value: Option<Value>, workshop: bool) -> Result<Option<f64>, Error> {
    let desire = match value {
        None | Some(Value::Nil) => return Ok(None),
        Some(Value::Number(value)) if value.is_finite() && (0.0..=1.0).contains(&value) => value,
        Some(Value::Number(value)) if workshop && value.is_finite() => value.max(0.0),
        Some(Value::Number(_)) if workshop => 0.0,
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

fn decode_lane_desires(
    vm: &mut Vm,
    value: Value,
    workshop: bool,
) -> Result<Option<crate::state::LaneDesires>, LuaError> {
    vm.charge_fuel(1)?;
    let Value::Table(table) = value else {
        if workshop {
            return Ok(None);
        }
        return Err(vm.error(
            "team lane desires must be a table of three finite numbers between zero and one",
        ));
    };
    let mut values = [0.0; 3];
    for (index, output) in values.iter_mut().enumerate() {
        let raw = vm.raw_get(table, Value::Number((index + 1) as f64))?;
        let number = match raw {
            Value::Number(number) if number.is_finite() && (0.0..=1.0).contains(&number) => number,
            Value::Number(number) if workshop && number.is_finite() => number.clamp(0.0, 1.0),
            _ if workshop => return Ok(None),
            _ => {
                return Err(vm.error(
                    "team lane desires must be a table of three finite numbers between zero and one",
                ));
            }
        };
        *output = if number == 0.0 { 0.0 } else { number };
    }
    if workshop {
        return Ok(Some(crate::state::LaneDesires::from_engine_order(values)));
    }
    let mut key = Value::Nil;
    for count in 0..=3 {
        match vm.raw_next(table, key)? {
            None if count == 3 => {
                return Ok(Some(crate::state::LaneDesires::from_engine_order(values)));
            }
            Some((next_key, _)) if count < 3 => key = next_key,
            _ => {
                return Err(vm.error("team lane desires must have exactly three array entries"));
            }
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

fn callback_error(error: crate::engine::LuaError) -> Error {
    match error {
        crate::engine::LuaError::Limit(limit) => Error::Limit(limit),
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
        23 => 15,
        24..=26 => mode + 4,
        _ => mode,
    }
}

#[cfg(test)]
#[path = "team/desire_tests.rs"]
mod desire_tests;

#[cfg(test)]
#[path = "team/default_fuel_tests.rs"]
mod default_fuel_tests;

#[cfg(test)]
#[path = "team/schedule_tests.rs"]
mod schedule_tests;

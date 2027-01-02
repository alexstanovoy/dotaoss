use crate::{
    BotSeat, Keys, Limits, LuaTeam, ModuleBank, SCRIPT_LIMITS, TeamTurn, modules::Sources,
    state::Snapshot,
};
use dotaoss_bot_sdk::{BotSession, OrderRefusal, TeamMemory};
use dotaoss_client_sdk::SessionEnd;
use dotaoss_proto::{MapId, ServerMsg, SlotId, Team};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const MAX_CONSECUTIVE_LATE_TICKS: u8 = 3;
/// Default process-wide cap on concurrent Lua worker threads.
pub const DEFAULT_MAX_WORKERS: usize = 32;
/// Default one-time script-chunk / module-load fuel budget per override script.
pub const DEFAULT_INITIALIZATION_FUEL: u64 = 4_000_000;
/// Upper bound on configurable one-time script initialization fuel.
pub const MAX_INITIALIZATION_FUEL: u64 = crate::MAX_INITIALIZATION_FUEL;
// The opt-in real-time transport budgets leave room in a 33 ms tick for work outside Lua.
const LIVE_LIMITS: Limits = SCRIPT_LIMITS
    .with_fuel_per_call(250_000)
    .with_fuel_per_tick(800_000);

#[derive(Clone, Debug)]
pub struct NativeConfig {
    pub team: Team,
    pub seats: Vec<BotSeat>,
    pub limits: Limits,
    /// Bounded one-time fuel budget for each script's initial chunk/module load,
    /// kept separate from per-tick `Think` callback fuel.
    pub initialization_fuel: u64,
    pub keys: Keys,
    pub think_timeout: Duration,
    pub startup_timeout: Duration,
    pub hero_selection: HeroSelection,
    /// Map, rule preset, and public roster captured before the host runs the pack's selection callbacks.
    pub selection_lobby: Option<(MapId, dotaoss_proto::RulePreset, dotaoss_client_sdk::Lobby)>,
    /// Trusted wire-seat declarations. Undeclared foreign seats are treated as human.
    pub declared_bot_slots: Vec<SlotId>,
    pub statistics: bool,
    /// Use bounded fuel without a wall deadline. Enabled by default.
    pub deterministic: bool,
    /// Process-wide concurrent worker thread cap; `None` disables the cap, and `Some(0)` is refused.
    pub max_workers: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeroSelection {
    /// Run the pack's selection hook, retaining configured heroes as fallbacks.
    Pack,
    /// Use the configured heroes and run only the gameplay hooks.
    Fixed,
}
impl NativeConfig {
    pub fn new(team: Team, seats: Vec<BotSeat>, keys: Keys) -> Self {
        Self {
            team,
            seats,
            keys,
            limits: SCRIPT_LIMITS,
            initialization_fuel: DEFAULT_INITIALIZATION_FUEL,
            think_timeout: Duration::from_millis(33),
            startup_timeout: Duration::from_secs(30),
            hero_selection: HeroSelection::Pack,
            selection_lobby: None,
            declared_bot_slots: Vec::new(),
            statistics: false,
            deterministic: true,
            max_workers: Some(DEFAULT_MAX_WORKERS),
        }
    }

    /// Opt into the real-time transport's ability to discard whole turns after a deadline.
    pub fn with_live_deadline(mut self, timeout: Duration) -> Self {
        self.think_timeout = timeout;
        self.deterministic = false;
        self.limits.fuel_per_call = self.limits.fuel_per_call.min(LIVE_LIMITS.fuel_per_call);
        self.limits.fuel_per_tick = self.limits.fuel_per_tick.min(LIVE_LIMITS.fuel_per_tick);
        self
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub enum NativeError {
    Setup(String),
    Input(String),
    Deadline,
    Panicked,
    Retired,
    Closed,
}
impl std::fmt::Display for NativeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Setup(message) | Self::Input(message) => message,
            Self::Deadline => "Lua team exceeded its wall-time budget",
            Self::Panicked => "Lua team retired after a host panic",
            Self::Retired => "Lua team is retired",
            Self::Closed => "Lua team worker closed",
        })
    }
}
impl std::error::Error for NativeError {}
type Reply = Result<TeamTurn, NativeError>;
pub(super) struct Request {
    capture_ns: u64,
    measure: bool,
    team: Team,
    ended: Option<SessionEnd>,
    memory: Arc<TeamMemory>,
    refusals: Vec<OrderRefusal>,
    previous_discarded: bool,
    /// Take an undo checkpoint before executing only when a turn may arrive too late and be discarded.
    checkpoint: bool,
}

#[cfg(test)]
type AfterSendDeadline = Box<dyn FnOnce(&mut Duration) + Send>;

/// Public roster facts presented at each executed live draft frame.
#[derive(Clone)]
pub(super) struct DraftReplay {
    map: MapId,
    rules: dotaoss_proto::RulePreset,
    frames: Arc<[ServerMsg]>,
}

impl DraftReplay {
    pub(super) fn new(
        map: MapId,
        rules: dotaoss_proto::RulePreset,
        frames: Vec<ServerMsg>,
    ) -> Self {
        Self {
            map,
            rules,
            frames: frames.into(),
        }
    }
}

/// One request at a time on a dedicated stack. Late outputs are discarded; three consecutive
/// missed ticks retire the worker. A successful timely reply resets that streak, and a tick spent on one-time script
/// initialization, which its own fuel bounds, does not extend it.
/// Cleanup never waits on the caller. Retired workers finish bounded fuel asynchronously; a process-wide
/// permit bounds active and retiring workers together to 32. Native limits cannot exceed the script host's.
pub struct NativeTeam {
    #[cfg(test)]
    // Allows a test to expire a sent request after the worker reaches its reply barrier.
    after_send: Option<AfterSendDeadline>,
    #[cfg(test)]
    // Lets a test act while the caller waits for a reply, before the wait can end.
    before_wait: Option<Box<dyn FnOnce() + Send>>,
    requests: Option<SyncSender<Request>>,
    replies: Option<Receiver<Reply>>,
    worker: Option<JoinHandle<()>>,
    team: Team,
    seats: Vec<BotSeat>,
    timeout: Duration,
    deterministic: bool,
    last_tick: Option<u32>,
    last_ended: bool,
    in_flight: bool,
    late_ticks: u8,
    deadline_ticks: u64,
    discard_previous: bool,
    /// The worker's [`LuaTeam::initialization_signal`].
    initializing: Arc<AtomicBool>,
    failures: FailureLedger,
    statistics: Option<crate::statistics::RunStatistics>,
    draft: Option<DraftReplay>,
    aot_compiled: bool,
}

/// The script failures of every turn a team settled, split by whether its orders were returned or discarded late.
/// The match result and the summary both read this one ledger, so they never disagree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FailureLedger {
    pub accepted: u64,
    pub discarded: u64,
}

/// Whether a finished turn's orders were returned to the caller or discarded because they came too late.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Accepted,
    Discarded,
}

impl NativeTeam {
    pub fn new(config: NativeConfig, modules: ModuleBank) -> Result<Self, NativeError> {
        Self::start(config, modules, || {})
    }
    fn start(
        config: NativeConfig,
        modules: ModuleBank,
        before_start: impl FnOnce() + Send + 'static,
    ) -> Result<Self, NativeError> {
        let sources = modules.freeze(config.limits).map_err(setup)?;
        Self::start_sources(config, sources, before_start, None)
    }

    pub(super) fn start_sources(
        config: NativeConfig,
        sources: Arc<Sources>,
        before_start: impl FnOnce() + Send + 'static,
        draft: Option<DraftReplay>,
    ) -> Result<Self, NativeError> {
        validate_config(&config)?;
        let measured = config.statistics;
        let deterministic = config.deterministic;
        let permit = WorkerPermit::acquire(config.max_workers)?;
        let (requests, input) = mpsc::sync_channel(1);
        let (output, replies) = mpsc::sync_channel(1);
        let (ready, startup) = mpsc::sync_channel(1);
        let (team, timeout, startup_timeout) =
            (config.team, config.think_timeout, config.startup_timeout);
        let replay = draft.clone();
        let stack_size = crate::required_stack_size(&config.limits);
        let worker = thread::Builder::new()
            .name("lua_team".to_owned())
            .stack_size(stack_size)
            .spawn(move || {
                let _permit = permit;
                match catch_unwind(AssertUnwindSafe(|| {
                    before_start();
                    build_from_sources(
                        config,
                        sources,
                        Some(&input),
                        replay.as_ref(),
                        Some(stack_size),
                    )
                })) {
                    Ok(Ok((mut lua, seats))) => {
                        lua.set_stack_bytes(stack_size);
                        let compiled = lua.is_aot_compiled();
                        let shared = (lua.initialization_signal(), compiled);
                        if ready.send(Ok((seats, shared))).is_ok() {
                            run(&mut lua, input, output);
                        }
                    }
                    Ok(Err(error)) => {
                        if ready.send(Err(error)).is_err() {
                            tracing::warn!(
                                "startup listener closed before receiving worker setup error"
                            );
                        }
                    }
                    Err(_) => {
                        if ready.send(Err(NativeError::Panicked)).is_err() {
                            tracing::warn!("startup listener closed before receiving worker panic");
                        }
                    }
                }
            })
            .map_err(|_| NativeError::Setup("could not create Lua team worker".to_owned()))?;
        let startup = if deterministic {
            startup.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            startup.recv_timeout(startup_timeout)
        };
        match startup {
            Ok(Ok((seats, (initializing, compiled)))) => {
                let mut native = Self::running(requests, replies, worker, team, seats, timeout);
                native.deterministic = deterministic;
                native.initializing = initializing;
                native.statistics = measured.then(Default::default);
                native.draft = draft;
                native.aot_compiled = compiled;
                Ok(native)
            }
            result => {
                drop(requests);
                drop(replies);
                drop(worker);
                Err(match result {
                    Ok(Err(error)) => error,
                    Err(RecvTimeoutError::Timeout) => NativeError::Deadline,
                    Err(RecvTimeoutError::Disconnected) => NativeError::Closed,
                    Ok(Ok(_)) => unreachable!("successful startup was handled above"),
                })
            }
        }
    }
    /// A team whose worker answers behind `requests` and `replies`, before its first turn:
    /// unmeasured, live, and not replaying a draft.
    fn running(
        requests: SyncSender<Request>,
        replies: Receiver<Reply>,
        worker: JoinHandle<()>,
        team: Team,
        seats: Vec<BotSeat>,
        timeout: Duration,
    ) -> Self {
        Self {
            requests: Some(requests),
            replies: Some(replies),
            worker: Some(worker),
            team,
            seats,
            timeout,
            deterministic: false,
            last_tick: None,
            last_ended: false,
            in_flight: false,
            late_ticks: 0,
            deadline_ticks: 0,
            #[cfg(test)]
            after_send: None,
            #[cfg(test)]
            before_wait: None,
            discard_previous: false,
            initializing: Arc::default(),
            failures: FailureLedger::default(),
            statistics: None,
            draft: None,
            aot_compiled: false,
        }
    }

    /// Whether the worker VM is running a compiled ahead-of-time pack program.
    #[must_use]
    pub fn is_aot_compiled(&self) -> bool {
        self.aot_compiled
    }

    pub(super) fn draft_frames(&self) -> Option<Arc<[ServerMsg]>> {
        self.draft.as_ref().map(|draft| Arc::clone(&draft.frames))
    }

    pub fn seats(&self) -> &[BotSeat] {
        &self.seats
    }
    pub fn retired(&self) -> bool {
        self.requests.is_none()
    }
    pub fn think(&mut self, session: &BotSession) -> Result<TeamTurn, NativeError> {
        self.think_team(&[session])
    }

    #[expect(
        clippy::disallowed_types,
        reason = "opt-in live host wall-clock deadline outside deterministic mode"
    )]
    pub fn think_team(&mut self, sessions: &[&BotSession]) -> Result<TeamTurn, NativeError> {
        if self.retired() {
            return Err(NativeError::Retired);
        }
        if self.deterministic {
            return self.think_deterministic(sessions);
        }
        let began = Instant::now();
        let mut request = self.prepare_request(sessions, true)?;
        // A tick that waits for an initializing turn spends its wall time on that turn. The turn
        // may start initializing during the wait, so the flag is read when the wait ends.
        let mut waited_on_initialization = false;
        if self.in_flight {
            let previous = self.receive(began);
            waited_on_initialization = self.initializing();
            match previous {
                // This reply belongs to the previously missed tick, never the new one.
                Ok(turn) => self.settle(&turn, Verdict::Discarded),
                Err(NativeError::Deadline) => return self.late(waited_on_initialization),
                Err(error) => return Err(error),
            }
        }
        if self.remaining(began).is_none() {
            return self.late(waited_on_initialization);
        }
        request.previous_discarded = self.discard_previous;
        if self
            .requests
            .as_ref()
            .expect("active worker")
            .try_send(request)
            .is_err()
        {
            self.retire();
            return Err(NativeError::Closed);
        }
        self.discard_previous = false;
        self.in_flight = true;
        #[cfg(test)]
        if let Some(after_send) = self.after_send.take() {
            after_send(&mut self.timeout);
        }
        self.answer(began, waited_on_initialization)
    }

    /// The reply to the request just sent: its turn when it came within the deadline, else a
    /// late tick whose turn, if any, is discarded.
    #[expect(
        clippy::disallowed_types,
        reason = "opt-in live host wall-clock deadline outside deterministic mode"
    )]
    fn answer(&mut self, began: Instant, waited_on_initialization: bool) -> Reply {
        match self.receive(began) {
            Ok(turn) if began.elapsed() <= self.timeout => {
                self.late_ticks = 0;
                self.settle(&turn, Verdict::Accepted);
                Ok(turn)
            }
            late @ (Ok(_) | Err(NativeError::Deadline)) => {
                if let Ok(turn) = &late {
                    self.settle(turn, Verdict::Discarded);
                }
                self.discard_previous = true;
                let initializing = waited_on_initialization || self.initializing();
                self.late(initializing)
            }
            Err(error) => Err(error),
        }
    }

    fn prepare_request(
        &mut self,
        sessions: &[&BotSession],
        checkpoint: bool,
    ) -> Result<Request, NativeError> {
        let first = *sessions.first().ok_or_else(|| {
            NativeError::Input("worker needs its team's filtered session".to_owned())
        })?;
        if first.team() != self.team {
            return Err(NativeError::Input(
                "worker needs its team's filtered session".to_owned(),
            ));
        }
        let measure = self.statistics.is_some();
        let capture_start = measure.then(crate::statistics::cpu_now);
        let (memory, tick, ended) = Snapshot::validate_team_memory(sessions)
            .map_err(|error| NativeError::Input(error.to_string()))?;
        if self.last_tick.is_some_and(|last| {
            tick < last || tick == last && !(ended.is_some() && !self.last_ended)
        }) {
            return Err(NativeError::Input("worker tick must increase".to_owned()));
        }
        let memory = Arc::clone(memory);
        let refusal_count: usize = sessions.iter().map(|s| s.refusals().len()).sum();
        let mut refusals = Vec::with_capacity(refusal_count);
        if refusal_count > 0 {
            for session in sessions {
                refusals.extend_from_slice(session.refusals());
            }
        }
        let capture_ns = capture_start.map_or(0, |start| {
            crate::statistics::cpu_now().saturating_sub(start)
        });
        self.last_ended = ended.is_some();
        self.last_tick = Some(tick);
        Ok(Request {
            capture_ns,
            measure,
            team: self.team,
            ended,
            memory,
            refusals,
            previous_discarded: false,
            checkpoint,
        })
    }

    fn think_deterministic(&mut self, sessions: &[&BotSession]) -> Reply {
        let request = self.prepare_request(sessions, false)?;
        self.requests
            .as_ref()
            .expect("active worker")
            .send(request)
            .map_err(|_| NativeError::Closed)?;
        let reply = self
            .replies
            .as_ref()
            .expect("active worker")
            .recv()
            .map_err(|_| NativeError::Closed)?;
        if let Ok(turn) = &reply {
            self.settle(turn, Verdict::Accepted);
        }
        if reply.is_err() {
            self.retire();
        }
        reply
    }

    pub fn statistics(&self) -> Option<&crate::statistics::RunStatistics> {
        self.statistics.as_ref()
    }

    pub fn failures(&self) -> FailureLedger {
        self.failures
    }

    /// Counts a finished turn's failures once, in the ledger and, when measured, in the summary.
    fn settle(&mut self, turn: &TeamTurn, verdict: Verdict) {
        let count = match verdict {
            Verdict::Accepted => &mut self.failures.accepted,
            Verdict::Discarded => &mut self.failures.discarded,
        };
        *count = count.saturating_add(turn.failure_count());
        if let Some(summary) = &mut self.statistics {
            record_turn(summary, turn, verdict);
        }
    }

    #[expect(
        clippy::disallowed_types,
        reason = "opt-in live host wall-clock deadline outside deterministic mode"
    )]
    fn remaining(&self, began: Instant) -> Option<Duration> {
        self.timeout
            .checked_sub(began.elapsed())
            .filter(|left| !left.is_zero())
    }

    #[expect(
        clippy::disallowed_types,
        reason = "opt-in live host wall-clock deadline outside deterministic mode"
    )]
    fn receive(&mut self, began: Instant) -> Reply {
        #[cfg(test)]
        if let Some(before_wait) = self.before_wait.take() {
            before_wait();
        }
        let Some(remaining) = self.remaining(began) else {
            return Err(NativeError::Deadline);
        };
        match self
            .replies
            .as_ref()
            .expect("active worker")
            .recv_timeout(remaining)
        {
            Ok(result) => {
                self.in_flight = false;
                if result.is_err() {
                    self.retire();
                }
                result
            }
            Err(RecvTimeoutError::Timeout) => Err(NativeError::Deadline),
            Err(RecvTimeoutError::Disconnected) => {
                self.retire();
                Err(NativeError::Closed)
            }
        }
    }

    /// Total turns that missed their wall deadline, including recoverable misses.
    pub fn deadline_ticks(&self) -> u64 {
        self.deadline_ticks
    }

    fn initializing(&self) -> bool {
        self.initializing.load(Ordering::Acquire)
    }

    /// Discards a late turn. One-time initialization is bounded by its own fuel, not by the tick deadline, so a tick
    /// spent on it is counted as late but does not move the team toward retirement.
    fn late(&mut self, initializing: bool) -> Reply {
        if let (Some(summary), Some(tick)) = (&mut self.statistics, self.last_tick) {
            summary.late.record(tick);
            summary.discarded.record_once_recent(tick);
        }
        self.deadline_ticks = self.deadline_ticks.saturating_add(1);
        if initializing {
            return Err(NativeError::Deadline);
        }
        self.late_ticks = self.late_ticks.saturating_add(1);
        if self.late_ticks >= MAX_CONSECUTIVE_LATE_TICKS {
            self.retire();
        }
        Err(NativeError::Deadline)
    }
    fn retire(&mut self) {
        self.requests.take();
        self.replies.take();
    }
}
impl Drop for NativeTeam {
    fn drop(&mut self) {
        self.retire();
        self.worker.take();
    }
}
pub(super) fn build(
    config: NativeConfig,
    modules: ModuleBank,
    input: Option<&Receiver<Request>>,
    draft: Option<&DraftReplay>,
) -> Result<(LuaTeam, Vec<BotSeat>), NativeError> {
    let sources = modules.freeze(config.limits).map_err(setup)?;
    build_from_sources(config, sources, input, draft, None)
}

fn build_from_sources(
    config: NativeConfig,
    sources: Arc<Sources>,
    input: Option<&Receiver<Request>>,
    draft: Option<&DraftReplay>,
    stack_bytes: Option<usize>,
) -> Result<(LuaTeam, Vec<BotSeat>), NativeError> {
    validate_config(&config)?;
    let (mut lua, seats) = if let Some(draft) = draft {
        let mut lua = make_team(
            &config,
            &config.seats,
            sources,
            config.statistics,
            stack_bytes,
        )?;
        replay_draft_frames(&mut lua, draft.map, draft.rules, &draft.frames)?;
        (lua, config.seats)
    } else {
        match config.hero_selection {
            HeroSelection::Pack => {
                let (draft, seats) = offline_picks(&config, sources.clone(), input, stack_bytes)?;
                let lua = if sources.prepare {
                    draft
                } else {
                    make_team(&config, &seats, sources, config.statistics, stack_bytes)?
                };
                (lua, seats)
            }
            HeroSelection::Fixed => {
                let lua = make_team(
                    &config,
                    &config.seats,
                    sources,
                    config.statistics,
                    stack_bytes,
                )?;
                (lua, config.seats)
            }
        }
    };
    lua.load_pack().map_err(setup)?;
    Ok((lua, seats))
}

pub(super) const MAX_DRAFT_FAILURES: u32 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DraftOutcome {
    pub complete: bool,
    pub failures: u32,
    pub fuel_exhaustions: u32,
    pub init_failed: bool,
    pub fallback: bool,
}

pub(super) fn replay_draft_frames(
    lua: &mut LuaTeam,
    map: MapId,
    rules: dotaoss_proto::RulePreset,
    frames: &[ServerMsg],
) -> Result<(), NativeError> {
    lua.prepare_selection().map_err(setup)?;
    let mut lobby = dotaoss_client_sdk::Lobby::default();
    let mut failures = 0u32;
    for (index, frame) in frames.iter().enumerate() {
        lobby.observe(frame);
        lua.refresh_selection_lobby(map, rules, &lobby)
            .map_err(setup)?;
        let outcome = draft_frame(lua, index as u32 * 2, &mut failures)?;
        if outcome.fallback {
            break;
        }
    }
    lua.finish_selection(crate::Picks::Recorded)
        .map_err(setup)?;
    Ok(())
}

fn offline_picks(
    config: &NativeConfig,
    sources: Arc<Sources>,
    input: Option<&Receiver<Request>>,
    stack_bytes: Option<usize>,
) -> Result<(LuaTeam, Vec<BotSeat>), NativeError> {
    let measured = sources.prepare && config.statistics;
    let mut lua = make_team(config, &config.seats, sources, measured, stack_bytes)?;
    lua.prepare_selection().map_err(setup)?;
    if let Some((map, rules, lobby)) = &config.selection_lobby {
        lua.set_selection_lobby(*map, *rules, lobby)
            .map_err(setup)?;
    }
    let mut failures = 0u32;
    for frame in 0..crate::api::world::SELECTION_TICKS / 2 {
        if input
            .is_some_and(|input| matches!(input.try_recv(), Err(mpsc::TryRecvError::Disconnected)))
        {
            return Err(NativeError::Closed);
        }
        let outcome = draft_frame(&mut lua, frame * 2, &mut failures)?;
        if outcome.complete || outcome.fallback {
            break;
        }
    }
    let seats = lua.finish_selection(crate::Picks::Decide).map_err(setup)?;
    Ok((lua, seats))
}

pub(super) fn prepare_draft(
    config: &NativeConfig,
    sources: Arc<Sources>,
) -> Result<LuaTeam, NativeError> {
    let mut lua = make_team(config, &config.seats, sources, false, None)?;
    lua.prepare_selection().map_err(setup)?;
    Ok(lua)
}

/// Runs one `hero_selection.lua` tick with bounded recovery: chunk initialization failure triggers
/// immediate fallback, while `Think()` errors/fuel exhaustions tolerate up to [`MAX_DRAFT_FAILURES`]
/// failures before triggering fallback (preserving all already-submitted legal picks).
pub(super) fn draft_frame(
    lua: &mut LuaTeam,
    tick: u32,
    prior_failures: &mut u32,
) -> Result<DraftOutcome, NativeError> {
    let turn = lua.select_heroes(tick).map_err(setup)?;
    if turn.failures.is_empty() {
        return Ok(DraftOutcome {
            complete: turn.complete,
            ..DraftOutcome::default()
        });
    }
    let failures = u32::try_from(turn.failures.len()).unwrap_or(u32::MAX);
    let fuel_exhaustions = u32::try_from(
        turn.failures
            .iter()
            .filter(|failure| failure.fuel_budget.is_some())
            .count(),
    )
    .unwrap_or(u32::MAX);
    let init_failed = !lua.selection_initialized()
        || turn
            .failures
            .iter()
            .any(|failure| failure.phase == "initialization");
    *prior_failures = prior_failures.saturating_add(failures);
    let fallback = init_failed || *prior_failures >= MAX_DRAFT_FAILURES;
    Ok(DraftOutcome {
        complete: turn.complete || fallback,
        failures,
        fuel_exhaustions,
        init_failed,
        fallback,
    })
}

fn make_team(
    config: &NativeConfig,
    seats: &[BotSeat],
    sources: Arc<Sources>,
    measured: bool,
    stack_bytes: Option<usize>,
) -> Result<LuaTeam, NativeError> {
    let mut team = LuaTeam::new_with_sources(
        config.team,
        seats,
        config.limits,
        config.initialization_fuel,
        config.keys,
        measured,
        config.initialization_fuel != config.limits.fuel_per_call,
        &config.declared_bot_slots,
        sources,
        false,
    )
    .map_err(setup)?;
    if let Some(bytes) = stack_bytes {
        team.set_stack_bytes(bytes);
    }
    Ok(team)
}

pub(super) fn validate_config(config: &NativeConfig) -> Result<(), NativeError> {
    crate::api::players::validate_team_size(config.seats.len()).map_err(setup)?;
    crate::api::players::bot_declarations(&config.declared_bot_slots).map_err(setup)?;
    if !config.deterministic
        && (config.startup_timeout.is_zero()
            || config.startup_timeout > Duration::from_secs(120)
            || config.think_timeout > Duration::from_secs(10))
    {
        return Err(NativeError::Setup(
            "native time budgets are outside their bounds".to_owned(),
        ));
    }
    if config.initialization_fuel == 0 || config.initialization_fuel > MAX_INITIALIZATION_FUEL {
        return Err(NativeError::Setup(
            "native initialization fuel is outside its bounds".to_owned(),
        ));
    }
    if config.max_workers == Some(0) {
        return Err(NativeError::Setup(
            "native worker limit must be at least one".to_owned(),
        ));
    }
    if !bounded_limits(config.limits) {
        return Err(NativeError::Setup(
            "native limits may only reduce the script host limits".to_owned(),
        ));
    }
    Ok(())
}

fn run(lua: &mut LuaTeam, input: Receiver<Request>, output: SyncSender<Reply>) {
    run_with_reply_hook(lua, input, output, |_| {});
}
fn run_with_reply_hook(
    lua: &mut LuaTeam,
    input: Receiver<Request>,
    output: SyncSender<Reply>,
    mut before_reply: impl FnMut(&Reply),
) {
    let spare = lua.spare_snapshot();
    let mut previous = None;
    while let Ok(request) = input.recv() {
        if let Some(checkpoint) = previous.take()
            && request.previous_discarded
        {
            lua.restore_host(checkpoint);
        }
        let checkpoint = request.checkpoint.then(|| lua.host_checkpoint());
        let Request {
            capture_ns,
            measure,
            team,
            ended,
            memory,
            refusals,
            ..
        } = request;
        let mut total_capture_ns = capture_ns;
        let mut reply = guarded_call(|| {
            let started = measure.then(crate::statistics::cpu_now);
            let snapshot = spare.capture_memory(&memory, team, ended, &refusals)?;
            drop(memory);
            drop(refusals);
            if let Some(started) = started {
                total_capture_ns = total_capture_ns
                    .saturating_add(crate::statistics::cpu_now().saturating_sub(started));
            }
            lua.think_snapshot(snapshot)
        });
        let panicked = matches!(reply, Err(NativeError::Panicked));
        if let Ok(turn) = &mut reply {
            account_request_capture(turn, total_capture_ns);
        }
        previous = checkpoint;
        before_reply(&reply);
        if output.send(reply).is_err() || panicked {
            break;
        }
    }
}
fn account_request_capture(turn: &mut TeamTurn, request_ns: u64) {
    if let Some(data) = &mut turn.statistics {
        data.capture_ns = data.capture_ns.saturating_add(request_ns);
    }
}

pub(super) fn setup(error: crate::BindingError) -> NativeError {
    let mut message = error.to_string();
    if message.len() > 4096 {
        let mut end = 4096;
        while !message.is_char_boundary(end) {
            end -= 1;
        }
        message.truncate(end);
    }
    NativeError::Setup(message)
}

static LIVE_WORKERS: AtomicUsize = AtomicUsize::new(0);
pub(super) struct WorkerPermit<'a>(&'a AtomicUsize);
impl WorkerPermit<'static> {
    pub(super) fn acquire(limit: Option<usize>) -> Result<Self, NativeError> {
        WorkerPermit::acquire_from(&LIVE_WORKERS, limit)
    }
}
impl<'a> WorkerPermit<'a> {
    fn acquire_from(counter: &'a AtomicUsize, limit: Option<usize>) -> Result<Self, NativeError> {
        counter
            .try_update(Ordering::AcqRel, Ordering::Acquire, |live| {
                if limit.is_none_or(|cap| live < cap) {
                    live.checked_add(1)
                } else {
                    None
                }
            })
            .map(|_| Self(counter))
            .map_err(|_| NativeError::Setup("native worker capacity is exhausted".to_owned()))
    }
}
impl Drop for WorkerPermit<'_> {
    fn drop(&mut self) {
        let previous = self.0.fetch_sub(1, Ordering::Release);
        assert!(previous > 0, "a worker owns its permit");
    }
}
fn bounded_limits(limits: Limits) -> bool {
    let cap = SCRIPT_LIMITS;
    limits.fuel_per_call <= cap.fuel_per_call
        && limits.fuel_per_tick <= cap.fuel_per_tick
        && limits.memory <= cap.memory
        && limits.string_length <= cap.string_length
        && limits.call_depth <= cap.call_depth
        && limits.syntax_depth <= cap.syntax_depth
        && limits.pattern_depth <= cap.pattern_depth
        && limits.function_upvalues <= cap.function_upvalues
        && limits.module_size <= cap.module_size
        && limits.scripts_size <= cap.scripts_size
        && limits.module_count <= cap.module_count
        && limits.math_mode == cap.math_mode
}

#[cfg(test)]
mod tests;

/// Records a turn's measurements; only an accepted turn's failures count as the summary's script failures.
pub(super) fn record_turn(
    summary: &mut crate::statistics::RunStatistics,
    turn: &TeamTurn,
    verdict: Verdict,
) {
    if let Some(data) = &turn.statistics {
        summary.record(data);
        if verdict == Verdict::Discarded {
            summary.discarded_script_failures = summary
                .discarded_script_failures
                .saturating_add(turn.failure_count());
        } else {
            summary.script_failures = summary
                .script_failures
                .saturating_add(turn.hook_activity.suppressed_team_errors)
                .saturating_add(turn.hook_activity.suppressed_callback_errors);
        }
        for failure in &turn.failures {
            if verdict == Verdict::Accepted {
                summary.failure(&failure.error.to_string());
            }
            if matches!(
                failure.error,
                crate::engine::Error::Limit(
                    crate::engine::Limit::FuelPerCall | crate::engine::Limit::FuelPerTick
                )
            ) {
                summary.fuel_exhaustions.record(data.tick);
            }
        }
    }
}

pub(super) fn guarded_call(call: impl FnOnce() -> Result<TeamTurn, crate::BindingError>) -> Reply {
    match catch_unwind(AssertUnwindSafe(call)) {
        Ok(result) => result.map_err(|error| NativeError::Input(error.to_string())),
        Err(_) => Err(NativeError::Panicked),
    }
}

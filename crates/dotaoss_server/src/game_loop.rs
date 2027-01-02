//! The server: lobby phase, then the tick loop in either mode.

use std::collections::HashMap;
#[cfg(any(test, feature = "test-support"))]
use std::net::IpAddr;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use dotaoss_core::{BUILD_ID, CaptainsModeConfig, Catalogue, rules};
use dotaoss_proto::{
    AbortReason, ClientMsg, EventKind, GameSpan, Heard, HeroId, MAX_SEATS, MapId, MatchInfo,
    MatchLeave, MatchReport, PickPhase, PlayerId, RejectReason, ReplayRecord, Role, RulePreset,
    SeatKey, ServerMsg, SideRecord, SlotId, Team, Tick, TickMode, TickRate, WorldView,
    encode_frame_to_vec,
};
use dotaoss_wire::MonoTime;
#[cfg(any(test, feature = "test-support"))]
use dotaoss_wire::memory::FaultPipe;
use dotaoss_wire::time::Clock;
#[cfg(any(test, feature = "test-support"))]
use dotaoss_wire::time::VirtualClock;

use self::chat::Rates;
use crate::chat::ChatOpts;
use crate::lobby::{ReservedSeat, Roster, RosterSeat};
use crate::net::{
    AdmissionDeadlines, Connection, FrameStream, Linger, ListenerFailure, Listeners,
    LiveConnections, NetEvent, Terms,
};
use crate::outside::{Ask, Outside, wire_seconds};
use crate::replay::ReplayWriter;
use crate::spectators::Spectators;
use dotaoss_world::MatchKits as _;
use dotaoss_world::{
    AbilityDraftConfig, AdTimings, AllPickTimings, CmTimings, DraftPhase, DraftSeat, DraftSetup,
    HostFact, Match as WorldMatch, MatchAction, MatchCommand, MatchSecrets, MatchSetup, OrderDelay,
    RefusedOrder, Sandbox, Side, SubmitError,
};

mod chat;
mod participants;
#[cfg(test)]
mod transport_tests;

/// Simulation tick index of a spawned [`WorldMatch`] (frozen during pause).
#[inline]
fn sim_tick(game: &WorldMatch) -> u32 {
    game.sim_tick().map_or(0, dotaoss_proto::Tick::index)
}

/// Converts a duration to 30 Hz host ticks, rounding any positive duration up.
#[inline]
fn duration_to_host_ticks(duration: Duration) -> u32 {
    if duration.is_zero() {
        return 0;
    }
    let ms = u32::try_from(duration.as_nanos().div_ceil(1_000_000)).unwrap_or(u32::MAX);
    TickRate::DOTA.ticks_ceil(GameSpan::from_millis(ms)).count()
}

/// Elapsed 30 Hz host ticks from `origin` to `now` (floor).
#[inline]
fn elapsed_host_ticks(origin: MonoTime, now: MonoTime) -> u64 {
    let nanos = now.saturating_duration_since(origin).as_nanos();
    let ticks =
        nanos.saturating_mul(u128::from(dotaoss_world::draft::TICKS_PER_SECOND)) / 1_000_000_000;
    u64::try_from(ticks).unwrap_or(u64::MAX)
}

/// Minimum duration past an origin needed to reach `ticks` 30 Hz host ticks (`elapsed_host_ticks >= ticks`).
#[inline]
fn host_ticks_duration(ticks: u64) -> Duration {
    let nanos = u128::from(ticks)
        .saturating_mul(1_000_000_000)
        .div_ceil(u128::from(dotaoss_world::draft::TICKS_PER_SECOND));
    Duration::new(
        u64::try_from(nanos / 1_000_000_000).unwrap_or(u64::MAX),
        (nanos % 1_000_000_000) as u32,
    )
}

/// How long a connection may stay silent before it is dropped as dead.
/// WebSocket control replies count as traffic even while the client app is busy.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(5);

pub use dotaoss_wire::server::HELLO_DEADLINE;
use dotaoss_wire::{Greeting, NonHello};

/// The share of [`ServerOpts::max_connections`] that connections which have not said Hello may
/// hold at most, so that the rest is always room for those that did. One source holds at most
/// its bounds of them ([`groups`](crate::net::groups)); connections that said Hello have no
/// bound per source: players behind one address all play.
pub const STRANGERS_SHARE_DIVISOR: usize = 4;

/// How long a lobby without a deadline of its own waits for a first seat to
/// be held before an unjoined match is abandoned.
pub const UNJOINED_AFTER: Duration = Duration::from_secs(60);

/// Spectators that may watch through one seat's key at once, by default.
pub const DEFAULT_SPECTATORS_PER_SEAT: usize = 7;

/// Everything the command line decides.
#[derive(Clone, Debug)]
pub struct ServerOpts {
    /// How ticks advance.
    pub mode: TickMode,
    /// Ticks per wall-clock second: the pace alone. Game time always runs
    /// [`rules::TICKS_PER_SECOND`] ticks a second, which is what the welcome and the
    /// match info tell, so a faster pace plays the same game sooner.
    pub tick_rate: u16,
    /// Seats in the match.
    pub players: u8,
    /// Where to write the replay. Absent records nothing.
    pub replay: Option<PathBuf>,
    /// The most bytes the replay file may reach: the replay is closed whole before it grows
    /// past this, and the result says it was cut short. Absent for no cap.
    pub replay_max_bytes: Option<u64>,
    /// Where to write the match's metadata file (see `dotaoss_replay`), recorded from the same
    /// records as the replay. Absent writes none (it is recorded whenever a replay is, for the
    /// replay's trailer).
    pub meta: Option<PathBuf>,
    /// Seed of the match randomness. Drawn from the operating system when
    /// absent, and then never known to anyone.
    pub seed: Option<u64>,
    /// The public label of the match. Absent, one drawn from the key (the same
    /// for the same seed); no randomness is ever derived from it.
    pub match_id: Option<u64>,
    /// Seats held back for key holders, in slot order. With none, seats go to
    /// whoever asks first.
    pub reserved: Vec<ReservedSeat>,
    /// What a referee's connection must present. Without it no referee is
    /// admitted.
    pub referee_key: Option<SeatKey>,
    /// With reserved seats, the lobby phase ends this long after the server
    /// starts listening at the latest; a seat still without a pick then gets the
    /// map's default hero or a random one.
    pub start_after: Option<Duration>,
    /// Most connections held at once, a peer let go counted until its
    /// connection's threads have ended. Absent for no bound.
    pub max_connections: Option<usize>,
    /// Which map to play (`dota` = 0, `demo` = 1).
    pub map: MapId,
    /// Named rule preset layered on top of the map (`default`, `solo_mid`, `hero_demo`).
    pub rules: dotaoss_proto::RulePreset,
    /// Whether cheat orders are honoured.
    pub cheats: bool,
    /// Cheats with several reserved seats: a matchmaking service's lobby whose owner turned them
    /// on, every seat told before readying (`--lobby-cheats`). Without it, several reserved seats
    /// are people playing each other, whose matches never cheat.
    pub lobby_cheats: bool,
    /// Whether structures keep at least 1 hp and never fall.
    pub immortal_structures: bool,
    /// Whether heroes keep at least 1 hp and never die.
    pub immortal_heroes: bool,
    /// Whether neutral item crafting and Madstone are enabled. Off by default.
    pub neutral_items: bool,
    /// Which of the map's objectives stand. Absent: the map's default.
    pub objectives: Option<dotaoss_proto::ObjectiveSet>,
    /// Which kinds of rune spawn. Absent: the map's default.
    pub runes: Option<dotaoss_proto::RuneSet>,
    /// Whether the last seat is a dummy: a hero that stays put and never acts.
    pub dummy_seat: bool,
    /// Whether the match starts with the seats held: once somebody holds a seat and every seat
    /// held is ready (no seat empty below the last held one), the seats after it are dropped, with
    /// no hero, bot or dummy in their place. Off, the match waits for every seat of `players`.
    pub seated_start: bool,
    /// Lockstep: how many tick-lengths to wait for a straggler.
    pub ack_timeout_ticks: u32,
    /// How long a connection may send nothing, or take nothing of what is
    /// sent, before it is dropped as dead. Absent waits for ever.
    pub idle_timeout: Option<Duration>,
    /// How late the seats' orders take effect: nothing for no delay, one for
    /// every seat, or one per seat in slot order.
    pub order_delays: Vec<OrderDelay>,
    /// Messages a connection may send a second, on top of a few for every
    /// tick it is sent (see [`Allowance`](crate::net::Allowance)); a peer that
    /// sends more is cut off.
    pub messages_per_sec: NonZeroU32,
    /// Spectators that may watch through one reserved seat's key at once.
    pub max_spectators_per_seat: usize,
    /// Who may watch without a seat's key.
    pub spectators: Spectators,
    /// The heroes a seat may pick, and a seat without a pick is given one
    /// of. Absent allows every hero.
    pub heroes: Option<Vec<HeroId>>,
    /// End the match unplayed when, as the lobby phase runs out of time
    /// ([`ServerOpts::start_after`], or [`UNJOINED_AFTER`] without it), no seat is
    /// held, or a reserved seat is not: whoever reserved it did not come, and no
    /// hero is drawn to play for them.
    pub abandon_unjoined: bool,
    /// End the match unplayed once every seat has been empty this long.
    pub empty_after: Option<Duration>,
    /// How long the seats have to pick once all are held; Dota's default is
    /// [`rules::PICK_SECS`](dotaoss_core::rules::PICK_SECS). Past it a seat
    /// without a hero loses starting gold until it picks, and is given a
    /// random one after the penalty phase.
    pub pick_time: Duration,
    /// How long past the pick time a seat without a hero may lose gold before
    /// it is given one: [`rules::PICK_PENALTY_SECS`].
    pub pick_penalty_time: Duration,
    /// How long the tactical phase lasts once every seat has picked, when a
    /// human plays: Dota's [`rules::TACTICAL_SECS`](dotaoss_core::rules::TACTICAL_SECS).
    pub tactical_time: Duration,
    /// Whether two seats may pick the same hero (Dota's 1v1 Solo Mid and Mid
    /// Only allow it). When not, a hero some seat holds is refused to the
    /// others, and a drawn hero is never one that is held.
    pub same_heroes: bool,
    /// Whether this match runs an interactive Ability Draft instead of All Pick / Captains Mode.
    pub ability_draft: bool,
    /// Who may talk, and what the replay keeps of it.
    pub chat: ChatOpts,
}

impl ServerOpts {
    /// Resolves the match's full rules from `map`, `rules`, and any explicit
    /// `--objectives` / `--runes` overrides.
    pub fn resolved_rules(&self) -> dotaoss_proto::MatchRules {
        let mut rules = dotaoss_core::rules_for(self.map, self.rules);
        if let Some(objectives) = self.objectives {
            rules.objectives = objectives;
        }
        if let Some(runes) = self.runes {
            rules.runes = runes;
        }
        rules
    }
}

/// The longest pick time that can be asked for.
pub const MAX_PICK_TIME: Duration = Duration::from_secs(24 * 60 * 60);

/// Events already queued that the closing lobby hears at most (see `close_lobby`): far more than
/// a lobby's seats say between two looks.
const MAX_LOBBY_DRAIN: usize = 4096;

/// Minimum interval between consecutive `LobbyState` broadcasts in the lobby phase (at most 20/s),
/// while the first change after an idle span flushes immediately with zero latency.
pub const LOBBY_BROADCAST_INTERVAL: Duration = Duration::from_millis(50);

/// How often the server broadcasts updated Captains Mode phase/reserve timers while waiting for
/// captain or player input.
const CM_TICK_BROADCAST_INTERVAL: Duration = Duration::from_millis(500);

/// How a match ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchEnd {
    /// It was played to a winner or a draw ([`Team::Neutral`]).
    Over {
        winner: Team,
        report: MatchReport,
        /// The slot of a player whose leaving gave the match away; the winner is then
        /// the other team.
        left: Option<u8>,
        /// The replay was closed short of the match's end (its size cap, a failed write).
        replay_truncated: bool,
    },
    /// Nobody played it: no seat was held when the lobby ran out of time, a reserved
    /// seat was not (its player never came), a seat left for good during the picks
    /// (Dota cancels a match abandoned in hero selection), or every seat was empty for
    /// good or for longer than allowed. There is no result.
    Abandoned {
        /// Permanent departures accepted before abandonment; pick-phase ticks are zero.
        leaves: Vec<MatchLeave>,
        /// The reserved seats nobody held when the lobby ran out of time, so that whoever
        /// reserved the others can be told the match did not start for want of them.
        absent: Vec<SlotId>,
    },
    /// The service that runs the server ended it before it was played out, at its time limit or
    /// by asking ([`crate::outside`]). Every connection was told ([`ServerMsg::MatchAborted`]),
    /// the replay closed. It is nobody's win: there is a report, of the match as far as it went,
    /// but no winner.
    Aborted {
        reason: AbortReason,
        /// The match as far as it went. None when it ended before the match began.
        report: Option<MatchReport>,
        /// The replay was closed short of the match's end (its size cap, a failed write).
        replay_truncated: bool,
    },
}

/// Runs one match on already-bound listeners and returns how it ended.
/// Fails before the lobby opens when the options contradict themselves, the
/// replay file cannot be created or the listeners cannot be started.
pub fn run(listeners: impl Into<Listeners>, opts: ServerOpts) -> std::io::Result<MatchEnd> {
    run_with(listeners, opts, Outside::default())
}

/// [`run`] for a server a service looks after: the match is also ended when `outside` says so (a
/// time limit, a request to stop), see [`crate::outside`].
pub fn run_with(
    listeners: impl Into<Listeners>,
    opts: ServerOpts,
    outside: Outside,
) -> std::io::Result<MatchEnd> {
    run_inner(
        listeners,
        opts,
        None,
        outside,
        None,
        #[cfg(test)]
        TestHooks::default(),
    )
}

/// [`run_with`] for Captains Mode with an explicit [`CaptainsModeConfig`] (e.g. deterministic side
/// selection or custom phase timers in tests).
pub fn run_captains_mode_with_config(
    listeners: impl Into<Listeners>,
    opts: ServerOpts,
    cm_config: CaptainsModeConfig,
    outside: Outside,
) -> std::io::Result<MatchEnd> {
    run_inner(
        listeners,
        opts,
        None,
        outside,
        Some(cm_config),
        #[cfg(test)]
        TestHooks::default(),
    )
}

/// [`run_with`] with explicit public launch provenance, retained in metadata and replay trailers.
pub fn run_with_profiles(
    listeners: impl Into<Listeners>,
    opts: ServerOpts,
    profiles: dotaoss_replay::meta::Profiles,
    outside: Outside,
) -> std::io::Result<MatchEnd> {
    if profiles
        .seats()
        .iter()
        .any(|(slot, _)| *slot >= opts.players)
    {
        return Err(std::io::Error::other(
            "profile account outside the match roster",
        ));
    }
    run_inner(
        listeners,
        opts,
        Some(profiles),
        outside,
        None,
        #[cfg(test)]
        TestHooks::default(),
    )
}

/// [`run_with`] for a Dota 7.42 Ability Draft match (`--ability-draft`), running a deterministic
/// 5-round snake draft over the match RNG to assign each seat's cross-hero drafted kit.
pub fn run_ability_draft(
    listeners: impl Into<Listeners>,
    mut opts: ServerOpts,
    profiles: Option<dotaoss_replay::meta::Profiles>,
    outside: Outside,
) -> std::io::Result<MatchEnd> {
    opts.ability_draft = true;
    if let Some(ref profiles) = profiles
        && profiles
            .seats()
            .iter()
            .any(|(slot, _)| *slot >= opts.players)
    {
        return Err(std::io::Error::other(
            "profile account outside the match roster",
        ));
    }
    run_inner(
        listeners,
        opts,
        profiles,
        outside,
        None,
        #[cfg(test)]
        TestHooks::default(),
    )
}

/// What a test overrides on a listening server.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct TestHooks {
    pub hello_deadline: Option<Duration>,
}

/// [`run`] with clocks a test holds.
#[cfg(test)]
pub(crate) fn run_hooked(
    listeners: impl Into<Listeners>,
    opts: ServerOpts,
    hooks: TestHooks,
) -> std::io::Result<MatchEnd> {
    run_inner(listeners, opts, None, Outside::default(), None, hooks)
}

fn run_inner(
    listeners: impl Into<Listeners>,
    opts: ServerOpts,
    profiles: Option<dotaoss_replay::meta::Profiles>,
    outside: Outside,
    cm_config_override: Option<CaptainsModeConfig>,
    #[cfg(test)] hooks: TestHooks,
) -> std::io::Result<MatchEnd> {
    check_opts(&opts).map_err(std::io::Error::other)?;
    let secrets = draw_secrets(opts.seed, opts.match_id)?;
    let mut replay = ReplayWriter::open_with_profiles(
        opts.replay.as_deref(),
        opts.replay_max_bytes,
        opts.meta.as_deref(),
        // The replay always carries its metadata file at its end, so a player knows the
        // match's length, result, kills and keyframes before it reads the stream.
        true,
        profiles,
    )?;
    replay.set_rules_identity(dotaoss_world::SIM_FINGERPRINT);
    let (tx, rx) = channel();
    let listeners = listeners.into();
    let (admission_deadlines, clock) = listeners.time()?;
    listeners.start_with_deadlines(&tx, admission_deadlines.clone())?;
    let ad_config = opts.ability_draft.then(AbilityDraftConfig::default);
    let mut server = configured_server(ServerInit {
        opts,
        secrets,
        replay,
        channels: (tx, rx),
        outside,
        clock,
        admission_deadlines,
        cm_config: cm_config_override,
        ad_config,
        #[cfg(test)]
        hooks,
    })?;
    let lobby = server.lobby_phase();
    server.after_lobby(lobby)
}

fn build_draft_match(
    opts: &ServerOpts,
    roster: &Roster,
    secrets: &MatchSecrets,
    cm_config: Option<CaptainsModeConfig>,
    ad_config: Option<AbilityDraftConfig>,
) -> std::io::Result<WorldMatch> {
    let seats: Vec<DraftSeat> = roster
        .seats
        .iter()
        .map(|seat| {
            if seat.dummy {
                DraftSeat::dummy(seat.slot, seat.team)
            } else {
                DraftSeat::player(seat.slot, seat.team)
            }
        })
        .collect();
    let strategy_ticks = duration_to_host_ticks(opts.tactical_time);
    let draft = if let Some(mut config) = ad_config {
        config.seat_count = u8::try_from(seats.len()).unwrap_or(u8::MAX);
        DraftSetup::AbilityDraft(AdTimings {
            seats,
            config,
            strategy_ticks,
        })
    } else if opts.rules == RulePreset::CaptainsMode {
        DraftSetup::CaptainsMode(CmTimings {
            seats,
            allowed_heroes: opts.heroes.clone(),
            config: cm_config,
            strategy_ticks,
        })
    } else {
        let forced_hero = match opts.heroes.as_deref() {
            Some([only]) if opts.same_heroes => Some(*only),
            _ => None,
        };
        let resolved = opts.resolved_rules();
        DraftSetup::AllPick(AllPickTimings {
            seats,
            allowed_heroes: opts.heroes.clone(),
            same_heroes: opts.same_heroes,
            forced_hero,
            default_hero: resolved.default_hero,
            select_ticks: duration_to_host_ticks(opts.pick_time),
            penalty_ticks: duration_to_host_ticks(opts.pick_penalty_time),
            strategy_ticks,
        })
    };
    let sandbox =
        (opts.cheats || opts.immortal_structures || opts.immortal_heroes).then(|| Sandbox {
            cheats: opts.cheats,
            immortal_structures: opts.immortal_structures,
            immortal_heroes: opts.immortal_heroes,
            ..Sandbox::default()
        });
    let setup = MatchSetup {
        map: opts.map,
        rules: opts.resolved_rules(),
        mode: opts.mode,
        ack_timeout_ticks: opts.ack_timeout_ticks,
        draft,
        delays: opts.order_delays.clone(),
        starting_gold_lost: Vec::new(),
        neutral_items: opts.neutral_items,
        catalogue: Catalogue::FULL,
        sandbox,
        chat: opts.chat.seats,
        disconnect_grace_ticks: None,
    };
    WorldMatch::new_waiting(&setup, secrets)
        .map_err(|error| std::io::Error::other(format!("the match setup was refused: {error}")))
}

struct ServerInit {
    opts: ServerOpts,
    secrets: MatchSecrets,
    replay: ReplayWriter,
    channels: (Sender<NetEvent>, Receiver<NetEvent>),
    outside: Outside,
    clock: Clock,
    admission_deadlines: AdmissionDeadlines,
    cm_config: Option<CaptainsModeConfig>,
    ad_config: Option<AbilityDraftConfig>,
    #[cfg(test)]
    hooks: TestHooks,
}

fn configured_server(init: ServerInit) -> std::io::Result<Server> {
    let ServerInit {
        opts,
        secrets,
        replay,
        channels: (tx, rx),
        outside,
        clock,
        admission_deadlines,
        cm_config,
        ad_config,
        #[cfg(test)]
        hooks,
    } = init;
    let roster = match_roster(&opts);
    let draft_match = build_draft_match(&opts, &roster, &secrets, cm_config, ad_config)?;
    if opts.spectators == Spectators::Open {
        tracing::warn!(
            "--spectators open: anyone may watch the whole map live; for local use only"
        );
    }
    Ok(Server {
        rates: Rates::new(clock.now()),
        heard: Vec::new(),
        lobby_dirty: false,
        last_lobby_flush: None,
        replay,
        opts,
        rx,
        tx,
        inbound: crate::net::InboundBudget::default(),
        conns: Vec::new(),
        parting: Vec::new(),
        live: LiveConnections::default(),
        linger: Linger::SERVED,
        spectators: Vec::new(),
        referees: Vec::new(),
        roster,
        next_player: 1,
        told: participants::Told::default(),
        started: clock.now(),
        clock,
        driven: false,
        outside,
        draft_match: Some(draft_match),
        draft_origin: None,
        draft_ticks: 0,
        left: Vec::new(),
        world_tick: Arc::new(AtomicU32::new(0)),
        admission_deadlines,
        listener_failed: None,
        #[cfg(not(test))]
        hello_deadline: HELLO_DEADLINE,
        #[cfg(test)]
        hello_deadline: hooks
            .hello_deadline
            .unwrap_or(HELLO_DEADLINE)
            .clamp(Duration::from_nanos(1), HELLO_DEADLINE),
        #[cfg(test)]
        panic_at_tick: None,
        #[cfg(test)]
        panic_on_setup: false,
        #[cfg(test)]
        panic_on_receive_order: false,
    })
}

/// An in-process match with the same admission, lobby and tick turns as
/// the listening server. The caller supplies elapsed time (`MonoTime(u64)`) and framed bytes.
/// No listener, per-peer worker, file writer or timer thread is started.
#[cfg(any(test, feature = "test-support"))]
pub struct MemoryHost {
    server: Server,
    virtual_clock: VirtualClock,
    peers: std::collections::BTreeMap<PlayerId, FaultPipe>,
    phase: MemoryPhase,
    finished_replay: Option<dotaoss_replay::writer::ReplayBuffers>,
}

#[cfg(any(test, feature = "test-support"))]
enum MemoryPhase {
    Lobby {
        start: Option<MonoTime>,
        abandon: Option<MonoTime>,
    },
    Playing(Box<Running>),
    PendingEnd(MatchEnd),
    Finished,
}

#[cfg(any(test, feature = "test-support"))]
struct Running {
    game: WorldMatch,
    pace: Pace,
    inbox: Inbox,
    progress: TurnState,
    replay: ReplayWriter,
}

#[cfg(any(test, feature = "test-support"))]
impl MemoryHost {
    /// A seeded host with no file output. Virtual time starts at [`MonoTime::ZERO`]
    /// and only durations passed to [`Self::advance`] move its clock.
    pub fn new(opts: ServerOpts) -> std::io::Result<Self> {
        Self::build(opts, false, None, None)
    }

    /// A seeded host that records a full `.drp` replay and `.meta` trailer in memory,
    /// retrievable via [`Self::take_replay`] after the match finishes.
    pub fn new_recorded(opts: ServerOpts) -> std::io::Result<Self> {
        Self::build(opts, true, None, None)
    }

    /// A seeded Captains Mode host with an explicit [`CaptainsModeConfig`].
    pub fn new_captains_mode(
        opts: ServerOpts,
        cm_config: CaptainsModeConfig,
    ) -> std::io::Result<Self> {
        Self::build(opts, false, Some(cm_config), None)
    }

    /// A seeded interactive Ability Draft host with an optional [`AbilityDraftConfig`].
    pub fn new_ability_draft(
        mut opts: ServerOpts,
        ad_config: Option<AbilityDraftConfig>,
    ) -> std::io::Result<Self> {
        opts.ability_draft = true;
        Self::build(opts, false, None, Some(ad_config.unwrap_or_default()))
    }

    fn build(
        opts: ServerOpts,
        recorded: bool,
        cm_config: Option<CaptainsModeConfig>,
        ad_config: Option<AbilityDraftConfig>,
    ) -> std::io::Result<Self> {
        let invalid = |message| std::io::Error::new(std::io::ErrorKind::InvalidInput, message);
        check_opts(&opts).map_err(std::io::Error::other)?;
        if opts.seed.is_none() {
            return Err(invalid("in-memory matches require a seed"));
        }
        if opts.replay.is_some() || opts.meta.is_some() {
            return Err(invalid("in-memory matches have no replay files"));
        }
        let secrets = draw_secrets(opts.seed, opts.match_id)?;
        let replay = if recorded {
            ReplayWriter::buffered(opts.replay_max_bytes, true)?
        } else {
            ReplayWriter::disabled()
        };
        let ad_config = ad_config.or_else(|| opts.ability_draft.then(AbilityDraftConfig::default));
        let virtual_clock = VirtualClock::new();
        let mut server = configured_server(ServerInit {
            opts,
            secrets,
            replay,
            channels: channel(),
            outside: Outside::default(),
            clock: Clock::Virtual(virtual_clock.clone()),
            admission_deadlines: AdmissionDeadlines::default(),
            cm_config,
            ad_config,
            #[cfg(test)]
            hooks: TestHooks::default(),
        })?;
        server.driven = true;
        let (start, abandon) = server.lobby_deadlines(MonoTime::ZERO);
        Ok(Self {
            server,
            virtual_clock,
            peers: Default::default(),
            phase: MemoryPhase::Lobby { start, abandon },
            finished_replay: None,
        })
    }

    /// Current virtual timestamp of this host.
    #[inline]
    pub fn now(&self) -> MonoTime {
        self.server.clock.now()
    }

    /// Open a deterministic in-memory peer connection with no source IP.
    pub fn connect(&mut self) -> std::io::Result<PlayerId> {
        self.connect_from(None)
    }

    /// Open a deterministic in-memory peer connection with an optional synthetic peer IP.
    pub fn connect_from(&mut self, peer: Option<IpAddr>) -> std::io::Result<PlayerId> {
        if matches!(
            self.phase,
            MemoryPhase::Finished | MemoryPhase::PendingEnd(_)
        ) {
            return Err(std::io::ErrorKind::NotConnected.into());
        }
        self.reap_evicted_pipes();
        if self.server.live.count() >= crate::net::MAX_PENDING_CONNECTIONS {
            return Err(std::io::ErrorKind::WouldBlock.into());
        }
        let id = self
            .server
            .reserve_peer(peer)
            .ok_or(std::io::ErrorKind::WouldBlock)?;
        self.reap_evicted_pipes();
        let now = self.server.clock.now();
        let hello_window = self.server.hello_deadline;
        let (conn, pipe) =
            FaultPipe::pair(id, peer, &self.server.connection_terms(), now, hello_window)?;
        self.server.conns.push(conn);
        self.peers.insert(id, pipe);
        Ok(id)
    }

    fn reap_evicted_pipes(&mut self) {
        let mut evicted = Vec::new();
        for (&id, pipe) in &mut self.peers {
            let tracked =
                self.server.conn(id).is_some() || self.server.parting.iter().any(|c| c.id == id);
            if !tracked {
                let _ = pipe.link.server.disconnect();
                if pipe.link.server.is_closed() && !pipe.has_pending_up() {
                    evicted.push(id);
                }
            }
        }
        if self.peers.len() >= crate::net::MAX_PENDING_CONNECTIONS {
            for id in evicted {
                self.peers.remove(&id);
            }
        }
    }

    /// Mutably borrow `peer`'s deterministic [`FaultPipe`] to inject splits, stalls,
    /// half-close, raw bytes, or downstream deflate bombs.
    pub fn pipe_mut(&mut self, peer: PlayerId) -> Option<&mut FaultPipe> {
        self.peers.get_mut(&peer)
    }

    /// Extract at most one queued upstream [`NetEvent`] from `peer` without feeding it to the
    /// server yet (allows tests to hold inbound-budget permits or inspect raw breaches).
    pub fn pump_event(&mut self, peer: PlayerId) -> Option<NetEvent> {
        let now = self.server.clock.now();
        self.peers.get_mut(&peer)?.pump_up(now)
    }

    /// Feed a previously extracted [`NetEvent`] into the host's lobby or match loop.
    pub fn feed_event(&mut self, event: NetEvent) {
        self.event(event);
        self.reap_evicted_pipes();
    }

    /// Drain raw server->client wire bytes without unpacking (for outer-frame/compression inspection).
    pub fn raw_transmit(&mut self, peer: PlayerId) -> std::io::Result<Option<Vec<u8>>> {
        let now = self.server.clock.now();
        let pipe = self
            .peers
            .get_mut(&peer)
            .ok_or(std::io::ErrorKind::NotConnected)?;
        let Some(bytes) = pipe.link.server.poll_transmit(now)? else {
            return Ok(None);
        };
        let copy = bytes.to_vec();
        pipe.link.server.written(copy.len())?;
        Ok(Some(copy))
    }

    /// Pump at most one queued upstream chunk/frame from `peer`'s [`FaultPipe`] into the server.
    pub fn pump(&mut self, peer: PlayerId) -> bool {
        if matches!(
            self.phase,
            MemoryPhase::Finished | MemoryPhase::PendingEnd(_)
        ) || self.server.conn(peer).is_none()
        {
            return false;
        }
        let now = self.server.clock.now();
        let event = self.peers.get_mut(&peer).and_then(|pipe| pipe.pump_up(now));
        if let Some(event) = event {
            self.event(event);
        }
        !matches!(
            self.phase,
            MemoryPhase::Finished | MemoryPhase::PendingEnd(_)
        ) && self.server.conn(peer).is_some()
    }

    /// Pump all ready upstream bytes from `peer`'s [`FaultPipe`] into the server.
    pub fn pump_all(&mut self, peer: PlayerId) -> bool {
        let mut steps = 0usize;
        while self.peers.get(&peer).is_some_and(FaultPipe::has_pending_up) && steps < 65_536 {
            if !self.pump(peer) {
                return false;
            }
            steps += 1;
            if self
                .peers
                .get(&peer)
                .is_none_or(|p| p.link.server.is_closed())
            {
                return false;
            }
        }
        self.is_connected(peer)
    }

    /// Consume up to one frame directly, returning false when this peer can send
    /// no more. A partial frame stays with its connection.
    pub fn input(&mut self, peer: PlayerId, input: &mut &[u8]) -> bool {
        let Some(pipe) = self.peers.get_mut(&peer) else {
            return false;
        };
        if matches!(
            self.phase,
            MemoryPhase::Finished | MemoryPhase::PendingEnd(_)
        ) || self.server.conn(peer).is_none()
        {
            return false;
        }
        if let Some(event) = pipe.link.server.receive(self.server.clock.now(), input) {
            self.event(event);
        }
        !matches!(
            self.phase,
            MemoryPhase::Finished | MemoryPhase::PendingEnd(_)
        ) && self.server.conn(peer).is_some()
    }

    /// Poll a reply without advancing time. Drain any final replies after
    /// the match result, including a queued refusal for an evicted peer.
    pub fn recv(&mut self, peer: PlayerId) -> std::io::Result<Option<ServerMsg>> {
        self.peers
            .get_mut(&peer)
            .ok_or(std::io::ErrorKind::NotConnected)?
            .recv(self.server.clock.now())
    }

    /// Sudden TCP RST: tears down both directions and removes the peer immediately.
    pub fn rst(&mut self, peer: PlayerId) {
        let Some(mut pipe) = self.peers.remove(&peer) else {
            return;
        };
        if let Some(event) = pipe.rst() {
            self.event(event);
        } else {
            self.server.parting.retain(|conn| conn.id != peer);
        }
    }

    /// Half-close client->server writes while allowing downstream [`Self::recv`] to drain.
    pub fn half_close_write(&mut self, peer: PlayerId) {
        let event = self
            .peers
            .get_mut(&peer)
            .and_then(FaultPipe::half_close_write);
        if let Some(event) = event {
            self.event(event);
        }
    }

    pub fn disconnect(&mut self, peer: PlayerId) {
        let Some(mut pipe) = self.peers.remove(&peer) else {
            return;
        };
        if let Some(event) = pipe.link.server.disconnect() {
            self.event(event);
        }
    }

    /// Whether the server still tracks `peer` as an active connection.
    pub fn is_connected(&self, peer: PlayerId) -> bool {
        self.server.conn(peer).is_some()
    }

    /// Number of parting (lingering stranger) connections currently tracked by the host.
    pub fn parting_count(&self) -> usize {
        self.server.parting.len()
    }

    /// Take the finished buffered replay (`.drp` + `.meta`) produced by [`Self::new_recorded`].
    pub fn take_replay(&mut self) -> Option<dotaoss_replay::writer::ReplayBuffers> {
        self.finished_replay.take()
    }

    fn event(&mut self, event: NetEvent) {
        let panicked = match &mut self.phase {
            MemoryPhase::Lobby { .. } => {
                self.server.hear_in_lobby(event);
                None
            }
            MemoryPhase::Playing(running) => {
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    self.server.match_event(
                        event,
                        &mut running.game,
                        &mut running.inbox,
                        &mut running.replay,
                    );
                }));
                match res {
                    Ok(()) => None,
                    Err(payload) => {
                        let msg = panic_payload_message(&*payload);
                        tracing::error!("match event panicked: {msg}");
                        let end = self.server.abort_panicked_match(&mut running.replay, true);
                        self.server.close_all();
                        Some(end)
                    }
                }
            }
            MemoryPhase::PendingEnd(_) | MemoryPhase::Finished => None,
        };
        if let Some(end) = panicked {
            self.phase = MemoryPhase::PendingEnd(end);
        }
    }

    /// The last published tick, while a match is running.
    pub fn tick(&self) -> Option<u32> {
        match &self.phase {
            MemoryPhase::Playing(running) => {
                running.game.sim_tick().map(dotaoss_proto::Tick::index)
            }
            _ => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn inject_panic_at_tick(&mut self, tick: u32) {
        self.server.panic_at_tick = Some(tick);
    }

    #[cfg(test)]
    pub(crate) fn inject_panic_on_setup(&mut self) {
        self.server.panic_on_setup = true;
    }

    #[cfg(test)]
    pub(crate) fn inject_panic_on_receive_order(&mut self) {
        self.server.panic_on_receive_order = true;
    }

    /// Process due connection deadlines and at most one lobby transition
    /// or simulation tick. Never wait for another peer or the wall clock.
    pub fn advance(&mut self, elapsed: Duration) -> std::io::Result<Option<MatchEnd>> {
        let now = self
            .server
            .clock
            .now()
            .checked_add(elapsed)
            .filter(|at| at.checked_add(MAX_PICK_TIME).is_some())
            .ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::InvalidInput, "host clock overflow")
            })?;
        self.virtual_clock.set(now);
        self.server.drop_strangers(now);
        let expired: Vec<_> = self
            .peers
            .values_mut()
            .filter_map(|pipe| pipe.link.server.on_timeout(now))
            .collect();
        for event in expired {
            self.event(event);
        }
        self.reap_evicted_pipes();
        let end = match &mut self.phase {
            MemoryPhase::Lobby { start, abandon } => {
                let (start, mut abandon) = (*start, *abandon);
                let result = self.advance_lobby(now, start, &mut abandon)?;
                if let MemoryPhase::Lobby { abandon: slot, .. } = &mut self.phase {
                    *slot = abandon;
                }
                match result {
                    Some(end) => end,
                    None => return Ok(None),
                }
            }
            MemoryPhase::Playing(_) => match self.advance_playing(now) {
                Some(end) => end,
                None => return Ok(None),
            },
            MemoryPhase::PendingEnd(_) => {
                let MemoryPhase::PendingEnd(end) =
                    std::mem::replace(&mut self.phase, MemoryPhase::Finished)
                else {
                    unreachable!("matched PendingEnd")
                };
                return Ok(Some(end));
            }
            MemoryPhase::Finished => return Err(std::io::ErrorKind::NotConnected.into()),
        };
        self.phase = MemoryPhase::Finished;
        Ok(Some(end))
    }

    fn advance_lobby(
        &mut self,
        now: MonoTime,
        start: Option<MonoTime>,
        abandon: &mut Option<MonoTime>,
    ) -> std::io::Result<Option<MatchEnd>> {
        let Some(lobby) = self
            .server
            .lobby_turn()
            .or_else(|| self.server.expire_lobby(now, start, abandon))
        else {
            return Ok(None);
        };
        if let Lobby::Match(mut game) = lobby {
            let mut replay = std::mem::replace(&mut self.server.replay, ReplayWriter::disabled());
            if let Err(msg) = self.server.spawn_match_guarded(&mut game) {
                tracing::error!("match setup panicked: {msg}");
                let end = self.server.abort_panicked_match(&mut replay, false);
                let (stats, buffers) = replay.finish_buffered();
                self.finished_replay = buffers;
                self.server.close_all();
                return Ok(Some(with_truncated(end, stats.truncated)));
            }
            let (pace, inbox) = self.server.begin_match(&game, &mut replay);
            self.phase = MemoryPhase::Playing(Box::new(Running {
                game: *game,
                pace,
                inbox,
                progress: TurnState::default(),
                replay,
            }));
            return Ok(None);
        }
        let replay = std::mem::replace(&mut self.server.replay, ReplayWriter::disabled());
        let (stats, buffers) = replay.finish_buffered();
        self.finished_replay = buffers;
        Ok(Some(with_truncated(
            self.server.after_lobby(lobby)?,
            stats.truncated,
        )))
    }

    fn advance_playing(&mut self, now: MonoTime) -> Option<MatchEnd> {
        let MemoryPhase::Playing(running) = &mut self.phase else {
            return None;
        };
        running.pace.now = Some(now);
        let end = self.server.tick_turn_guarded(
            &mut running.game,
            &mut running.replay,
            &mut running.pace,
            &mut running.inbox,
            &mut running.progress,
        )?;
        let replay = std::mem::replace(&mut running.replay, ReplayWriter::disabled());
        let (stats, buffers) = replay.finish_buffered();
        self.finished_replay = buffers;
        self.server.close_all();
        Some(with_truncated(end, stats.truncated))
    }
}

/// The seats of a match: its reservations when it has any, else open ones.
fn match_roster(opts: &ServerOpts) -> Roster {
    match opts.reserved.len() {
        0 => Roster::new(opts.players, opts.dummy_seat),
        _ => Roster::reserved(&opts.reserved),
    }
}

impl Server {
    /// Plays the match the lobby set up, or ends the server as the lobby ended.
    fn after_lobby(&mut self, lobby: Lobby) -> std::io::Result<MatchEnd> {
        match lobby {
            Lobby::Match(game) => self.match_phase(*game),
            Lobby::Abandoned { absent } => {
                let end = MatchEnd::Abandoned {
                    leaves: self.left.clone(),
                    absent,
                };
                self.outside.tell(&end);
                self.close_all();
                Ok(end)
            }
            Lobby::Aborted(reason) => {
                self.broadcast(&ServerMsg::MatchAborted {
                    reason,
                    stats: None,
                });
                let replay = std::mem::replace(&mut self.replay, ReplayWriter::disabled());
                let replay_truncated = replay.finish();
                let end = MatchEnd::Aborted {
                    reason,
                    report: None,
                    replay_truncated,
                };
                self.outside.tell(&end);
                self.close_all();
                Ok(end)
            }
            Lobby::ListenerFailed(failure) => {
                self.broadcast(&ServerMsg::MatchAborted {
                    reason: AbortReason::Internal,
                    stats: None,
                });
                let replay = std::mem::replace(&mut self.replay, ReplayWriter::disabled());
                let _ = replay.finish();
                self.close_all();
                Err(std::io::Error::other(failure))
            }
        }
    }
}

/// How the lobby phase ended.
enum Lobby {
    /// The match begins with this delegated [`WorldMatch`] ready to spawn tick 0.
    Match(Box<WorldMatch>),
    /// Nobody played: no seat was held in time, a reserved seat was not (`absent`), or a seat
    /// left for good during the picks.
    Abandoned { absent: Vec<SlotId> },
    /// The service ended the match before it began.
    Aborted(AbortReason),
    /// A supervised accept loop died; exit cleanly with an error so the launcher restarts.
    ListenerFailed(ListenerFailure),
}

/// Seats a side holds at most: a Dota lobby's team has five slots.
pub const MAX_SIDE_SEATS: usize = 5;

const _: () = assert!(2 * MAX_SIDE_SEATS == MAX_SEATS);

/// What the options must agree on beyond what their types hold; [`run`]
/// checks it before anything else.
pub fn check_opts(opts: &ServerOpts) -> Result<(), String> {
    let seats = check_seats(opts)?;
    // Cheats are for a match with nobody to cheat against: one its host starts for itself, or
    // one reserved seat (a service's Demo Hero). Two or more reserved seats are what a
    // matchmaking service launches for people playing each other, whose matches never cheat,
    // unless it says the match is a lobby's whose owner turned them on for everyone.
    if opts.cheats && opts.reserved.len() > 1 && !opts.lobby_cheats {
        return Err(
            "cheats are for a local match, one reserved seat or a lobby's (--lobby-cheats): \
             not with several reserved seats"
                .to_owned(),
        );
    }
    if opts.lobby_cheats && !opts.cheats {
        return Err("lobby cheats are cheats: --lobby-cheats turns them on".to_owned());
    }
    // Reserved seats are exactly the lineup, and a dummy is a seat nobody holds.
    if opts.seated_start && (!opts.reserved.is_empty() || opts.dummy_seat) {
        return Err(
            "a seated start is for open seats: not with reserved or dummy seats".to_owned(),
        );
    }
    dotaoss_world::check_match_rules(opts.map, opts.resolved_rules(), opts.cheats).map_err(
        |error| {
            match error {
                // The command line's own flag for it.
                dotaoss_world::MatchConfigError::NeedsCheats { .. } => {
                    format!("{error} (--cheats)")
                }
                error => error.to_string(),
            }
        },
    )?;
    if opts.pick_time > MAX_PICK_TIME
        || opts.pick_penalty_time > MAX_PICK_TIME
        || opts.tactical_time > MAX_PICK_TIME
    {
        return Err(format!(
            "the pick and tactical times are at most {} s",
            MAX_PICK_TIME.as_secs()
        ));
    }
    dotaoss_world::check_order_delays(&opts.order_delays, seats)
        .map_err(|error| error.to_string())?;
    check_heroes(opts, seats)
}

/// The heroes a match offers: each one that exists, once, enough for every seat to pick its own
/// unless seats may share one.
fn check_heroes(opts: &ServerOpts, seats: usize) -> Result<(), String> {
    let offered = opts
        .heroes
        .as_ref()
        .map_or(dotaoss_core::HEROES.len(), Vec::len);
    if opts.rules == RulePreset::CaptainsMode && offered < dotaoss_core::CM_DRAFT_STEPS {
        return Err(format!(
            "rules 'captains_mode' require at least {} heroes in the pool, got {offered}",
            dotaoss_core::CM_DRAFT_STEPS
        ));
    }
    if !opts.same_heroes && offered < seats {
        return Err(format!(
            "{seats} seats cannot each pick another hero out of {offered}"
        ));
    }
    if let Some(heroes) = &opts.heroes {
        if heroes.is_empty() {
            return Err("the allowed heroes name none".to_owned());
        }
        if let Some(hero) = heroes
            .iter()
            .find(|h| dotaoss_core::hero_def(**h).is_none())
        {
            return Err(format!("hero {} does not exist", hero.0));
        }
        // Heroes that exist, each once, are no more than the heroes there are: a client refuses a
        // lobby offering more.
        if let Some((_, hero)) = heroes
            .iter()
            .enumerate()
            .find(|(at, hero)| heroes[..*at].contains(hero))
        {
            return Err(format!("the allowed heroes name hero {} twice", hero.0));
        }
    }
    Ok(())
}

/// The seats of the match, which every per-seat table of the match is sized for: at most
/// [`MAX_SEATS`], each on Radiant or Dire, at most [`MAX_SIDE_SEATS`] a side.
fn check_seats(opts: &ServerOpts) -> Result<usize, String> {
    let seats = match opts.reserved.len() {
        0 => usize::from(opts.players),
        reserved => reserved,
    };
    if seats > MAX_SEATS {
        return Err(format!(
            "a match holds at most {MAX_SEATS} seats, not {seats}"
        ));
    }
    for (slot, seat) in opts.reserved.iter().enumerate() {
        if !matches!(seat.team, Team::Radiant | Team::Dire) {
            return Err(format!(
                "reserved seat {slot} plays for {:?}: a seat plays for Radiant or Dire",
                seat.team
            ));
        }
        if let crate::lobby::VersionSource::Fixed(Some(version)) = &seat.version {
            if !dotaoss_proto::valid_version(version) {
                return Err("invalid reserved version".to_owned());
            }
            if seat.kind != Some(Role::Bot) {
                return Err("only a bot reservation may have a version".to_owned());
            }
        }
    }
    let sides = match opts.reserved.len() {
        // Unreserved seats alternate, Radiant first.
        0 => [seats.div_ceil(2), seats / 2],
        _ => [Team::Radiant, Team::Dire].map(|side| {
            opts.reserved
                .iter()
                .filter(|seat| seat.team == side)
                .count()
        }),
    };
    if sides.iter().any(|seats| *seats > MAX_SIDE_SEATS) {
        return Err(format!(
            "a side holds at most {MAX_SIDE_SEATS} seats, as a Dota lobby's team does"
        ));
    }
    if opts.rules == RulePreset::CaptainsMode {
        if opts.map != dotaoss_core::DOTA_ID {
            return Err("rules 'captains_mode' require map 'dota'".to_owned());
        }
        if sides != [MAX_SIDE_SEATS, MAX_SIDE_SEATS] {
            return Err(format!(
                "rules 'captains_mode' require {MAX_SIDE_SEATS} Radiant and {MAX_SIDE_SEATS} Dire seats"
            ));
        }
        if opts.dummy_seat {
            return Err("rules 'captains_mode' do not allow a dummy seat".to_owned());
        }
        if opts.seated_start {
            return Err("rules 'captains_mode' do not allow a seated start".to_owned());
        }
        if opts.same_heroes {
            return Err("rules 'captains_mode' do not allow duplicate heroes".to_owned());
        }
    }
    if opts.ability_draft {
        if opts.rules == RulePreset::CaptainsMode {
            return Err("--ability-draft cannot be combined with rules 'captains_mode'".to_owned());
        }
        if opts.seated_start {
            return Err("--ability-draft does not allow a seated start".to_owned());
        }
        if opts.heroes.is_some() {
            return Err("--ability-draft does not allow --heroes".to_owned());
        }
        if opts.same_heroes {
            return Err("--ability-draft does not allow duplicate heroes".to_owned());
        }
    }
    Ok(seats)
}

/// The secrets of the match: from the seed when one was given, else from a
/// key drawn from the operating system; the label replaced by the one given.
fn draw_secrets(seed: Option<u64>, match_id: Option<u64>) -> std::io::Result<MatchSecrets> {
    let mut secrets = match seed {
        Some(seed) => MatchSecrets::seeded(seed),
        None => {
            let mut key = [0u8; 32];
            getrandom::fill(&mut key).map_err(|error| std::io::Error::other(error.to_string()))?;
            MatchSecrets::of_key(key)
        }
    };
    if let Some(match_id) = match_id {
        secrets.match_id = match_id;
    }
    Ok(secrets)
}

/// Draws a cryptographically random rejoin token for an unreserved seat.
fn mint_rejoin_key() -> Result<SeatKey, RejectReason> {
    let mut bytes = [0u8; 32];
    if let Err(error) = getrandom::fill(&mut bytes) {
        tracing::error!(error = %error, "failed to draw rejoin key from OS RNG");
        return Err(RejectReason::NotAdmitted);
    }
    Ok(SeatKey(bytes))
}

type SideProjection = (Team, Option<Vec<u8>>, Option<Vec<u8>>, Arc<[EventKind]>);

/// A connection that said Hello as a spectator.
struct Watcher {
    id: PlayerId,
    watch: Watch,
    /// The name it announced, as a seat's is shown.
    name: String,
}

/// How a spectator watches. Only a keyless one chooses its eyes (`ViewAs`); absent eyes watch
/// the whole map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Watch {
    /// Through the eyes of the seat its key opens, live, with its orders.
    Seat(SlotId),
    /// Live, without orders ([`Spectators::Open`]).
    Live { eyes: Option<SlotId> },
}

impl Watch {
    /// The seat whose eyes it watches through.
    fn eyes(self) -> Option<SlotId> {
        match self {
            Watch::Seat(slot) => Some(slot),
            Watch::Live { eyes } => eyes,
        }
    }

    /// Whether a seat's key fixed its eyes.
    fn locked(self) -> bool {
        matches!(self, Watch::Seat(_))
    }
}

/// What a Hello entitles its connection to.
enum Admission {
    /// The first open seat.
    AnySeat,
    /// A seat reserved for the key.
    Seat(SlotId),
    /// A spectator.
    Watch(Watch),
    Referee,
}

struct Server {
    opts: ServerOpts,
    /// When the lobby opened, by [`Server::clock`].
    started: MonoTime,
    /// The lobby's time.
    clock: Clock,
    /// Whether the caller feeds each turn its input ([`MemoryHost`]) instead of the server waiting for it.
    driven: bool,
    /// What the service that runs the server asks of it: a time limit, a request to stop.
    outside: Outside,
    admission_deadlines: AdmissionDeadlines,
    listener_failed: Option<ListenerFailure>,
    hello_deadline: Duration,
    #[cfg(test)]
    panic_at_tick: Option<u32>,
    #[cfg(test)]
    panic_on_setup: bool,
    #[cfg(test)]
    panic_on_receive_order: bool,
    referees: Vec<PlayerId>,
    rx: Receiver<NetEvent>,
    /// Cloned into every connection's async reader task; keeps `rx` open.
    tx: Sender<NetEvent>,
    inbound: crate::net::InboundBudget,
    conns: Vec<Connection>,
    /// Connections let go that are still read on (see [`Linger`]): strangers of their source,
    /// the first to be cut short for a newcomer. One leaves once its reader has ended.
    parting: Vec<Connection>,
    /// Connections that still hold live transport tasks, those let go among them.
    live: LiveConnections,
    /// How long a peer let go is read on.
    linger: Linger,
    spectators: Vec<Watcher>,
    roster: Roster,
    next_player: u32,
    /// What each greeted connection is called on the wire.
    told: participants::Told,
    /// The tick the world stands on, for the connections' async reader tasks to date the orders
    /// they read. Written by the tick loop and never read by it.
    world_tick: Arc<AtomicU32>,
    /// Delegated [`WorldMatch`] owning all lobby draft rules, timers, and hero assignments.
    draft_match: Option<WorldMatch>,
    /// Clock origin when drafting began, mapped onto 30 Hz host ticks.
    draft_origin: Option<MonoTime>,
    /// Host ticks already advanced into `draft_match`.
    draft_ticks: u64,
    /// Permanent departures, shared by admission, input handling and the final report.
    /// A pick-phase departure has tick zero because the world has not started.
    left: Vec<MatchLeave>,
    /// What each connection may still say.
    rates: Rates,
    /// The lines the replay is yet to be given, in the order taken in.
    heard: Vec<Heard>,
    /// Whether the lobby state changed while draining the current batch of lobby events.
    lobby_dirty: bool,
    /// When the last `LobbyState` broadcast was sent, for [`LOBBY_BROADCAST_INTERVAL`] throttling.
    last_lobby_flush: Option<MonoTime>,
    /// Where the lobby's lines go; the match takes it over.
    replay: ReplayWriter,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct SeatAck {
    last_sent: u32,
    acked: u32,
}

/// Tracks the latest snapshot tick emitted to and acknowledged by each seat.
#[derive(Clone, Debug, PartialEq, Eq)]
struct AckLedger {
    seats: Vec<SeatAck>,
}

impl AckLedger {
    fn new(seats: usize) -> Self {
        Self {
            seats: vec![SeatAck::default(); seats],
        }
    }

    fn note_sent(&mut self, slot: SlotId, tick: u32) {
        if let Some(entry) = self.seats.get_mut(usize::from(slot.index())) {
            entry.last_sent = entry.last_sent.max(tick);
        }
    }

    /// Accepts an acknowledgement only up to the latest tick emitted to this seat.
    fn record(&mut self, slot: SlotId, tick: u32) -> bool {
        let Some(entry) = self.seats.get_mut(usize::from(slot.index())) else {
            return false;
        };
        if tick > entry.last_sent {
            return false;
        }
        entry.acked = entry.acked.max(tick);
        true
    }

    /// Resets a reconnecting seat so it acknowledges from the next emitted tick.
    fn reset_on_reconnect(&mut self, slot: SlotId, world_tick: u32) {
        if let Some(entry) = self.seats.get_mut(usize::from(slot.index())) {
            entry.last_sent = world_tick;
            entry.acked = world_tick;
        }
    }

    fn acked(&self, slot: SlotId) -> u32 {
        self.seats
            .get(usize::from(slot.index()))
            .map_or(0, |entry| entry.acked)
    }
}

/// Host pacing bridge while [`WorldMatch`] holds an active pause.
#[derive(Clone, Copy, Debug)]
struct PauseClock {
    started: MonoTime,
    host_ticks_done: u64,
}

/// What the seats sent during the match.
struct Inbox {
    /// The latest snapshot tick sent to and acknowledged by each seat.
    acks: AckLedger,
    /// Highest order sequence settled (accepted or rejected) per seat for reconnect handoff.
    committed: [u32; dotaoss_proto::limits::MAX_SEATS],
    /// Recent bounded order fates per seat reported in [`ServerMsg::Resumed`].
    fates: [std::collections::VecDeque<dotaoss_proto::OrderFate>; dotaoss_proto::limits::MAX_SEATS],
    /// Whether the seat has reconnected and is waiting for its new connection's first order
    /// before clearing the prior connection's `committed` / `fates` window.
    pending_reset: [bool; dotaoss_proto::limits::MAX_SEATS],
    /// Last `PauseView` broadcast to clients (used to suppress redundant per-tick notices).
    last_pause_notice: Option<dotaoss_proto::PauseView>,
    /// Active host-tick pacing bridge while the match is paused.
    pause_clock: Option<PauseClock>,
}

impl Inbox {
    fn new(seats: usize) -> Self {
        Self {
            acks: AckLedger::new(seats),
            committed: [0; dotaoss_proto::limits::MAX_SEATS],
            fates: std::array::from_fn(|_| std::collections::VecDeque::new()),
            pending_reset: [false; dotaoss_proto::limits::MAX_SEATS],
            last_pause_notice: None,
            pause_clock: None,
        }
    }

    fn begin_connection_orders_if_needed(&mut self, slot: SlotId) {
        let idx = usize::from(slot.index());
        if idx < dotaoss_proto::limits::MAX_SEATS && self.pending_reset[idx] {
            self.committed[idx] = 0;
            self.fates[idx].clear();
            self.pending_reset[idx] = false;
        }
    }

    fn note_accepted(&mut self, slot: SlotId, seq: u32, tick: u32) {
        let idx = usize::from(slot.index());
        if idx >= dotaoss_proto::limits::MAX_SEATS {
            return;
        }
        self.committed[idx] = self.committed[idx].max(seq);
        let fates = &mut self.fates[idx];
        if let Some(existing) = fates.iter_mut().find(|f| f.seq == seq) {
            existing.tick = Tick::new(tick);
            existing.rejected = None;
            return;
        }
        if fates.len() >= dotaoss_proto::limits::MAX_RESUMED_FATES {
            fates.pop_front();
        }
        fates.push_back(dotaoss_proto::OrderFate {
            seq,
            tick: Tick::new(tick),
            rejected: None,
        });
    }

    fn note_rejected(&mut self, slot: SlotId, seq: u32, tick: u32, reason: RejectReason) {
        let idx = usize::from(slot.index());
        if idx >= dotaoss_proto::limits::MAX_SEATS {
            return;
        }
        self.committed[idx] = self.committed[idx].max(seq);
        let fates = &mut self.fates[idx];
        if let Some(existing) = fates.iter_mut().find(|f| f.seq == seq) {
            existing.tick = Tick::new(tick);
            existing.rejected = Some(reason);
            return;
        }
        if fates.len() >= dotaoss_proto::limits::MAX_RESUMED_FATES {
            fates.pop_front();
        }
        fates.push_back(dotaoss_proto::OrderFate {
            seq,
            tick: Tick::new(tick),
            rejected: Some(reason),
        });
    }
}

#[derive(Default)]
struct TurnState {
    empty_since: Option<MonoTime>,
    waiting_since: Option<MonoTime>,
    recorded_leaves: usize,
}

/// The wall-clock or virtual timing of the tick loop.
struct Pace {
    /// When the first tick began.
    started: MonoTime,
    /// One tick of wall-clock time.
    period: Duration,
    /// Lockstep: how long to wait for a straggler's acknowledgement.
    ack_timeout: Duration,
    clock: Clock,
    now: Option<MonoTime>,
}

impl Pace {
    fn realtime_due(&self, tick: u32) -> MonoTime {
        self.started.saturating_add(self.period * tick)
    }

    fn now(&self) -> MonoTime {
        self.now.unwrap_or_else(|| self.clock.now())
    }
}

impl Server {
    fn conn(&self, id: PlayerId) -> Option<&Connection> {
        self.conns.iter().find(|c| c.id == id)
    }

    /// Tells every connection that has said Hello.
    fn broadcast(&self, msg: &ServerMsg) {
        for conn in self.conns.iter().filter(|c| self.greeted(c.id)) {
            conn.send(msg);
        }
    }

    fn broadcast_lobby(&mut self) {
        self.lobby_dirty = true;
    }

    fn flush_lobby(&mut self) {
        if !self.lobby_dirty {
            return;
        }
        let now = self.clock.now();
        if self
            .last_lobby_flush
            .is_some_and(|last| now < last + LOBBY_BROADCAST_INTERVAL)
        {
            return;
        }
        let pick = self.draft_pick_phase();
        self.force_flush_lobby_for(pick);
    }

    fn draft_pick_phase(&self) -> PickPhase {
        self.draft_match
            .as_ref()
            .map_or(PickPhase::Waiting, WorldMatch::draft_pick_phase)
    }

    fn force_flush_lobby_for(&mut self, pick: PickPhase) {
        if !std::mem::take(&mut self.lobby_dirty) {
            return;
        }
        let now = self.clock.now();
        self.last_lobby_flush = Some(now);
        let msg = self.lobby_state_for(pick);
        if let ServerMsg::LobbyState {
            slots,
            same_heroes,
            pick,
            heroes,
        } = &msg
            && self.draft_origin.is_some()
        {
            let since_ms = u32::try_from(now.saturating_duration_since(self.started).as_millis())
                .unwrap_or(u32::MAX);
            let mut facts = dotaoss_proto::DraftFacts::default();
            if let PickPhase::CaptainsMode(cm) = pick.as_ref() {
                facts.bans = cm.bans.iter().map(|&hero| (None, hero)).collect();
            }
            for row in slots {
                if let Some(hero) = row.hero
                    && !row.ready
                {
                    facts.considered.push((row.slot, hero));
                }
            }
            let facts = (!facts.bans.is_empty()
                || !facts.hidden.is_empty()
                || !facts.considered.is_empty()
                || !facts.inspected.is_empty()
                || !facts.lanes.is_empty())
            .then_some(facts);
            dotaoss_replay::draft::record_draft_update(
                &mut self.replay,
                dotaoss_replay::draft::DraftUpdate {
                    since_open: dotaoss_proto::GameSpan::from_millis(since_ms),
                    lobby: Some(dotaoss_replay::draft::LobbySnapshot {
                        slots: slots.clone(),
                        same_heroes: *same_heroes,
                        pick: (**pick).clone(),
                        heroes: heroes.clone(),
                    }),
                    facts,
                },
                None,
            );
        }
        let mut side_msgs: [Option<ServerMsg>; 2] = [None, None];
        for conn in self.conns.iter().filter(|c| self.greeted(c.id)) {
            match self.sight_of(conn.id).and_then(|(_, team)| team) {
                Some(team) if let Some(idx) = dotaoss_core::side_index(team) => {
                    let filtered =
                        side_msgs[idx].get_or_insert_with(|| lobby_state_for_team(&msg, team));
                    conn.send_lobby(filtered);
                }
                _ => conn.send_lobby(&msg),
            }
        }
    }

    fn lobby_state_for_conn(&self, id: PlayerId) -> ServerMsg {
        let msg = self.lobby_state();
        match self.sight_of(id).and_then(|(_, team)| team) {
            Some(team) => lobby_state_for_team(&msg, team),
            None => msg,
        }
    }

    fn next_lobby_flush_due(&self) -> Option<MonoTime> {
        self.lobby_dirty
            .then_some(self.last_lobby_flush)
            .flatten()
            .map(|last| last + LOBBY_BROADCAST_INTERVAL)
    }

    fn lobby_state(&self) -> ServerMsg {
        self.lobby_state_for(self.draft_pick_phase())
    }

    fn lobby_state_for(&self, pick: PickPhase) -> ServerMsg {
        let slots = self.roster.lobby_slots(|slot| {
            self.draft_match
                .as_ref()
                .and_then(|game| game.draft_seat_state(slot))
                .unwrap_or((None, false))
        });
        ServerMsg::LobbyState {
            slots,
            same_heroes: self.opts.same_heroes,
            pick: Box::new(pick),
            heroes: self.allowed_heroes(),
        }
    }

    /// Ends a connection the server is done with: what is queued still goes
    /// out before it hangs up. One that never said Hello, or was refused at it,
    /// is read on meanwhile as a stranger of its source (see [`Server::let_go`]).
    fn drop_conn(&mut self, id: PlayerId) {
        let stranger = !self.greeted(id);
        self.let_go(id, stranger);
    }

    /// Ends a connection as [`Server::drop_conn`] does, `stranger` saying
    /// whether it is no one's: such a connection, read on for a while, counts
    /// as a stranger of its source until its reader ends, and is the first a
    /// newcomer cuts short. One that said Hello is read on outside the bounds:
    /// players that drop together never lock their address out.
    fn let_go(&mut self, id: PlayerId, stranger: bool) {
        if let Some(conn) = self.forget(id) {
            conn.close();
            if stranger {
                self.parting.push(conn);
            }
        }
    }

    /// Ends the connection of a peer that is gone or hopeless.
    fn lose_conn(&mut self, id: PlayerId) {
        if let Some(conn) = self.forget(id) {
            conn.abort();
        }
    }

    /// Takes a connection out of every list.
    fn forget(&mut self, id: PlayerId) -> Option<Connection> {
        self.rates.forget(id);
        self.told.take(id);
        self.spectators.retain(|w| w.id != id);
        self.referees.retain(|&p| p != id);
        let at = self.conns.iter().position(|c| c.id == id)?;
        Some(self.conns.remove(at))
    }

    /// Whether a Hello was accepted from this connection.
    fn greeted(&self, id: PlayerId) -> bool {
        self.roster.seat_of(id).is_some()
            || self.spectators.iter().any(|w| w.id == id)
            || self.referees.contains(&id)
    }

    /// Takes in what the network says: adopts a new stream, lets a departed
    /// peer go and tells the others (the lobby as it now stands, or in a
    /// match who left), and hands a message back. A peer that broke the
    /// protocol is told of to the operator and closed: the protocol has no
    /// message to answer it with, and dialing again would not mend it. A peer gone otherwise is reset. What a connection already
    /// dropped still said is not heard.
    fn hear(&mut self, event: NetEvent, in_match: bool) -> Option<(PlayerId, ClientMsg)> {
        let (id, broken) = match event {
            NetEvent::Msg(id, msg) => {
                if let Some(seat) = self.roster.seat_of(id)
                    && self.has_left(seat.slot)
                {
                    return None;
                }
                return self.conn(id).is_some().then(|| (id, msg.into_message()));
            }
            NetEvent::Connected(stream) => {
                self.adopt(stream);
                return None;
            }
            NetEvent::Disconnected(id) => (id, true),
            NetEvent::Breached(id, breach) => {
                let seat = self.roster.seat_of(id).map_or_else(
                    || "no seat".to_string(),
                    |seat| format!("seat {}", seat.slot.index()),
                );
                tracing::warn!("player {} ({seat}) {breach}; closing its connection", id.0);
                (id, false)
            }
            NetEvent::ListenerFailed(failure) => {
                tracing::error!(
                    listener = failure.listener,
                    detail = %failure.detail,
                    "listener supervisor reported fatal failure; ending server"
                );
                self.listener_failed = Some(failure);
                return None;
            }
        };
        // A connection let go is read on no more: it is not parting any longer.
        self.parting.retain(|c| c.id != id);
        // A connection already refused or dropped was told of then; one that
        // never said hello is nobody's business.
        self.evict_peer_conn(id, in_match, broken);
        None
    }

    /// Canonical phase-aware peer teardown: mid-match preserves seat identity
    /// (`role`, `name`, `claim`) via [`Roster::disconnect`], while lobby
    /// eviction reopens the seat via [`Roster::release`].
    fn evict_peer_conn(&mut self, id: PlayerId, in_match: bool, broken: bool) {
        if self.conn(id).is_none() {
            return;
        }
        let slot = self.roster.seat_of(id).map(|seat| seat.slot);
        let told = self.told.take(id);
        if in_match {
            self.roster.disconnect(id);
        } else {
            self.roster.release(id);
            if let Some(slot) = slot
                && let Some(game) = self.draft_match.as_mut()
            {
                game.release_draft_seat(slot);
            }
        }
        if broken {
            self.lose_conn(id);
        } else {
            // Both `Disconnected` and `Breached` are the reader's final event, so no reader
            // remains to later clear `parting`; never park an already-ended stranger there.
            self.let_go(id, false);
        }
        if let Some(told) = told {
            self.tell_departure(told, slot, in_match);
        }
    }

    /// Lets go of every connection that has not said Hello within
    /// [`HELLO_DEADLINE`].
    fn drop_strangers(&mut self, now: MonoTime) {
        let late: Vec<_> = self
            .conns
            .iter()
            .filter(|conn| conn.hello_due().is_some_and(|due| due <= now))
            .map(|conn| conn.id)
            .collect();
        for id in late {
            self.drop_conn(id);
        }
    }

    /// When the next connection still without a Hello runs out of time.
    fn next_stranger_deadline(&self) -> Option<MonoTime> {
        self.conns.iter().filter_map(Connection::hello_due).min()
    }

    /// Reserves the next unique connection id, returning `None` instead of wrapping.
    fn allocate_player_id(&mut self) -> Option<PlayerId> {
        next_player_id(&mut self.next_player)
    }

    /// Accepts a fresh stream and hands out a `PlayerId`, unless its source
    /// already holds as many connections that have not said Hello as its bounds
    /// allow ([`groups`](crate::net::groups)). A server that holds as many
    /// connections as it may, or as many strangers as their share
    /// ([`STRANGERS_SHARE_DIVISOR`]), lets a stranger go to make room (see
    /// [`Server::make_room`]), never a connection that said Hello; with none,
    /// the stream is let go.
    fn reserve_peer(&mut self, source: Option<std::net::IpAddr>) -> Option<PlayerId> {
        if let Some(peer) = source {
            let strangers = self.strangers().filter_map(|c| c.peer);
            if crate::net::over_bound(peer, strangers) {
                return None;
            }
        }
        if let Some(most) = self.opts.max_connections {
            let strangers = self.strangers().count();
            let full = self.conns.len().max(self.live.count()) >= most;
            let crowded = strangers >= (most / STRANGERS_SHARE_DIVISOR).max(1);
            let from = source.map(crate::net::source);
            if (full || crowded) && !self.make_room(most, from) {
                return None;
            }
        }
        let Some(id) = self.allocate_player_id() else {
            tracing::warn!("player id space exhausted; refusing connection");
            return None;
        };
        Some(id)
    }

    fn adopt(&mut self, stream: Box<dyn FrameStream>) {
        let Some(id) = self.reserve_peer(stream.peer()) else {
            return;
        };
        let spawned = Connection::spawn(
            id,
            stream,
            &self.connection_terms(),
            &self.admission_deadlines,
            self.hello_deadline,
        );
        match spawned {
            Ok(conn) => self.conns.push(conn),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) => {}
            Err(error) => tracing::warn!(error = %error, "could not take a connection"),
        }
    }

    fn connection_terms(&self) -> Terms<'_> {
        Terms {
            build_id: BUILD_ID,
            inbound: &self.inbound,
            events: &self.tx,
            idle_timeout: self.opts.idle_timeout,
            messages_per_sec: self.opts.messages_per_sec,
            world_tick: &self.world_tick,
            live: &self.live,
            linger: &self.linger,
        }
    }

    /// Lets a stranger go, at once, for a newcomer from `from`: one of another source let go and
    /// still read on first; then one of the source that holds the most, so that a source flooding
    /// the server lets its own go and not a fair client's that is about to say Hello; among
    /// sources holding as many, another's than the newcomer's; then the oldest. A newcomer that
    /// would only let its own source's go takes no place: it would churn its own. Whether there is
    /// room then: a connection let go still holds live transport tasks for a moment, so the live
    /// ones may pass `most` by those, never by more than `most` again.
    fn make_room(&mut self, most: usize, from: Option<crate::net::Group>) -> bool {
        // The strangers, lingering ones marked, and how many each source holds, in one pass.
        let mut held: HashMap<Option<crate::net::Group>, usize> = HashMap::new();
        let unheard = self.conns.iter().filter(|c| !self.greeted(c.id));
        let strangers: Vec<(bool, Option<crate::net::Group>, MonoTime, PlayerId)> = unheard
            .map(|c| (false, c))
            .chain(self.parting.iter().map(|c| (true, c)))
            .map(|(parting, c)| {
                let source = c.peer.map(crate::net::source);
                *held.entry(source).or_default() += 1;
                (parting, source, c.opened, c.id)
            })
            .collect();
        let oldest = strangers
            .iter()
            .max_by_key(|(parting, source, opened, _)| {
                let other = *source != from;
                (
                    *parting && other,
                    held[source],
                    other,
                    std::cmp::Reverse(*opened),
                )
            })
            .map(|(_, source, _, id)| (*id, *source));
        let Some((oldest, source)) = oldest else {
            return false;
        };
        if source == from {
            return false;
        }
        match self.parting.iter().position(|c| c.id == oldest) {
            Some(at) => self.parting.remove(at).abort(),
            None => self.lose_conn(oldest),
        }
        self.conns.len() < most && self.live.count() < most.saturating_mul(2)
    }

    /// The connections that are no one's: those that have not said Hello, and those let go
    /// that are still read on.
    fn strangers(&self) -> impl Iterator<Item = &Connection> + Clone {
        self.conns
            .iter()
            .filter(|c| !self.greeted(c.id))
            .chain(&self.parting)
    }

    /// What a Hello may have: with reserved seats no seat without the key for
    /// it, and a referee only ever with the referee key.
    fn admit(&self, role: Role, key: Option<&SeatKey>) -> Option<Admission> {
        match role {
            Role::Referee => {
                let wanted = self.opts.referee_key.as_ref()?;
                (key? == wanted).then_some(Admission::Referee)
            }
            Role::Spectator => self.admit_spectator(key).map(Admission::Watch),
            Role::Player | Role::Bot if self.opts.reserved.is_empty() => Some(Admission::AnySeat),
            Role::Player | Role::Bot => {
                let slot = self.roster.seat_for_key(&self.opts.reserved, key?)?;
                if self.has_left(slot) {
                    return None;
                }
                let kind = self.opts.reserved[usize::from(slot.index())].kind;
                // The reservation knows what the account is; a client that says
                // otherwise would bend the tactical phase rule, so it is refused.
                kind.is_none_or(|kind| kind == role)
                    .then_some(Admission::Seat(slot))
            }
        }
    }

    /// How a spectator may watch: through the seat its key opens (reserved,
    /// or claimed on a server without reservations), else as
    /// [`ServerOpts::spectators`] lets anyone. With reserved seats a key that
    /// opens none admits nothing.
    fn admit_spectator(&self, key: Option<&SeatKey>) -> Option<Watch> {
        let reserved = !self.opts.reserved.is_empty();
        let seat = key.and_then(|key| match reserved {
            true => self.roster.seat_for_key(&self.opts.reserved, key),
            false => self.roster.seat_for_claim(key),
        });
        if let Some(slot) = seat.filter(|slot| !self.has_left(*slot)) {
            return Some(Watch::Seat(slot));
        }
        if reserved && key.is_some() {
            return None;
        }
        match self.opts.spectators {
            Spectators::Off => None,
            Spectators::Open => Some(Watch::Live { eyes: None }),
        }
    }

    /// A Hello: seats players and bots, registers spectators and referees.
    ///
    /// Returns whether the peer was accepted; one that was not is told why
    /// ([`ServerMsg::Refused`]) and closed. `info` carries the running match
    /// to a connection joining after the start.
    fn greet(&mut self, id: PlayerId, hello: Greeting, info: Option<&MatchInfo>) -> bool {
        if self.greeted(id) {
            return true; // a second Hello changes nothing
        }
        let admitted = self.admit_greeting(id, hello, info.is_some());
        let (slot, rejoin) = match admitted {
            Ok(admitted) => admitted,
            Err(reason) => {
                if let Some(conn) = self.conn(id) {
                    conn.send(&ServerMsg::Refused { reason });
                }
                self.drop_conn(id);
                return false;
            }
        };
        let Some(told) = self.told.give(id, slot.is_some()) else {
            if info.is_some() {
                self.roster.disconnect(id);
            } else {
                let forced = self.forced_hero().is_some();
                let released_slot = self.roster.seat_of_mut(id).map(|seat| {
                    seat.claim = None;
                    seat.slot
                });
                self.roster.release(id);
                if let Some(slot) = released_slot
                    && let Some(game) = self.draft_match.as_mut()
                {
                    if forced {
                        game.clear_forced_seat(slot);
                    }
                    game.release_draft_seat(slot);
                }
            }
            self.spectators.retain(|w| w.id != id);
            self.referees.retain(|&r| r != id);
            if let Some(conn) = self.conn(id) {
                conn.send(&ServerMsg::Refused {
                    reason: RejectReason::NotAdmitted,
                });
            }
            self.drop_conn(id);
            return false;
        };
        let late_warning = self.outside.warned_remaining();
        if let Some(conn) = self.conn(id) {
            if slot.is_some() {
                conn.seat();
            } else {
                conn.greet();
            }
            conn.send(&ServerMsg::Welcome {
                player_id: told,
                slot,
                tick_rate: rules::TICKS_PER_SECOND as u16,
                mode: self.opts.mode,
                rejoin,
            });
            if let Some(info) = info {
                conn.send(&ServerMsg::MatchStart {
                    info: Box::new(info.clone()),
                });
            }
            // A connection that comes after the warning went out (a seat dialing again, a mid-match
            // spectator) is told what is left, as the others were.
            if let Some(remaining) = late_warning {
                conn.send(&ServerMsg::TimeLimitNear {
                    remaining_secs: wire_seconds(remaining),
                });
            }
        }
        self.tell_seat_identities(id, slot);
        true
    }

    fn admit_greeting(
        &mut self,
        id: PlayerId,
        hello: Greeting,
        started: bool,
    ) -> Result<(Option<SlotId>, SeatKey), RejectReason> {
        let Greeting {
            role,
            name,
            key,
            agent: version,
        } = hello;
        match self.admit(role, key.as_ref()) {
            None => Err(RejectReason::NotAdmitted),
            Some(Admission::AnySeat) => self
                .client_version(role, version)
                .and_then(|version| self.any_seat(id, role, name, version, key, started))
                .map(|(slot, rejoin)| (Some(slot), rejoin)),
            Some(Admission::Seat(slot)) => {
                let reserved = &self.opts.reserved[usize::from(slot.index())];
                let name = reserved.name.clone();
                let rejoin = reserved.key;
                let version = match &reserved.version {
                    crate::lobby::VersionSource::Fixed(version) => Ok(version.clone()),
                    crate::lobby::VersionSource::Client => self.client_version(role, version),
                };
                version
                    .and_then(|version| self.take_seat(id, role, slot, name, version))
                    .map(|()| (Some(slot), rejoin))
            }
            Some(Admission::Watch(watch)) => self
                .client_version(role, version)
                .and_then(|_| self.watch(id, watch, &name))
                .map(|()| (None, SeatKey([0; 32]))),
            Some(Admission::Referee) => self.client_version(role, version).map(|_| {
                self.referees.push(id);
                (None, SeatKey([0; 32]))
            }),
        }
    }

    fn client_version(
        &self,
        role: Role,
        version: Option<String>,
    ) -> Result<Option<String>, RejectReason> {
        if version.is_some() && role != Role::Bot {
            return Err(RejectReason::VersionNotAllowed);
        }
        if version
            .as_deref()
            .is_some_and(|version| !dotaoss_proto::valid_version(version))
        {
            return Err(RejectReason::BadVersion);
        }
        Ok(version)
    }

    /// An unreserved seat: the one a server-minted key claimed before, else in
    /// the lobby the first open one with a fresh server-minted rejoin key.
    /// Seats are not handed out mid-match to whoever asks.
    fn any_seat(
        &mut self,
        id: PlayerId,
        role: Role,
        name: String,
        version: Option<String>,
        key: Option<SeatKey>,
        started: bool,
    ) -> Result<(SlotId, SeatKey), RejectReason> {
        if let Some(key) = key
            && let Some(slot) = self.roster.seat_for_claim(&key)
        {
            return self
                .take_seat(id, role, slot, name, version)
                .map(|()| (slot, key));
        }
        if started {
            return Err(RejectReason::NotAdmitted);
        }
        let forced = self.forced_hero();
        let rejoin = mint_rejoin_key()?;
        let slot = {
            let seat = self
                .roster
                .free_seat_mut()
                .ok_or(RejectReason::NotAdmitted)?;
            seat.hold(id, name, role, version);
            seat.claim = Some(rejoin);
            seat.slot
        };
        if let Some(game) = self.draft_match.as_mut() {
            game.set_draft_seat_bot(slot, role == Role::Bot);
            if let Some(hero) = forced {
                game.force_seat_hero(slot, hero);
            }
        }
        Ok((slot, rejoin))
    }

    /// Registers a spectator, unless the seat its key opens already admitted
    /// as many as it may.
    fn watch(&mut self, id: PlayerId, watch: Watch, name: &str) -> Result<(), RejectReason> {
        if let Watch::Seat(slot) = watch {
            if self.has_left(slot) {
                return Err(RejectReason::NotAdmitted);
            }
            let watching = self.spectators.iter().filter(|w| w.watch == watch).count();
            if watching >= self.opts.max_spectators_per_seat {
                return Err(RejectReason::NotAdmitted);
            }
        } else if let Some(reason) = self.no_room_to_watch(id) {
            tracing::warn!("player {} may not watch: {reason}", id.0);
            return Err(RejectReason::NotAdmitted);
        }
        self.spectators.push(Watcher {
            id,
            watch,
            name: dotaoss_core::clean_name(name),
        });
        Ok(())
    }

    /// Why a keyless watcher would be one too many, if it would: watchers are
    /// never let go for room, so their source holds [`MAX_WATCHERS_PER_GROUP`]
    /// of them at most in each of its groups, and all of them take a share of
    /// [`ServerOpts::max_connections`] at most ([`STRANGERS_SHARE_DIVISOR`]).
    ///
    /// [`MAX_WATCHERS_PER_GROUP`]: crate::net::MAX_WATCHERS_PER_GROUP
    fn no_room_to_watch(&self, id: PlayerId) -> Option<&'static str> {
        let keyless = || {
            self.spectators
                .iter()
                .filter(|w| !w.watch.locked())
                .filter_map(|w| self.conn(w.id))
        };
        if let Some(most) = self.opts.max_connections
            && keyless().count() >= (most / STRANGERS_SHARE_DIVISOR).max(1)
        {
            return Some("the watchers fill their share of the connections");
        }
        let peer = self.conn(id).and_then(|c| c.peer)?;
        crate::net::over_watchers_bound(peer, keyless().filter_map(|c| c.peer))
            .then_some("its address holds as many watchers as it may")
    }

    /// Seats a connection in a seat its key entitles it to, unless it left for good or a live
    /// connection holds it. A disconnection alone lets the seat be taken back.
    fn take_seat(
        &mut self,
        id: PlayerId,
        role: Role,
        slot: SlotId,
        name: String,
        version: Option<String>,
    ) -> Result<(), RejectReason> {
        if self.has_left(slot) {
            return Err(RejectReason::NotAdmitted);
        }
        let forced = self.forced_hero();
        let seat = &mut self.roster.seats[usize::from(slot.index())];
        if seat.player.is_some() {
            return Err(RejectReason::SeatHeld);
        }
        seat.hold(id, name, role, version);
        if let Some(game) = self.draft_match.as_mut() {
            game.set_draft_seat_bot(slot, role == Role::Bot);
            if let Some(hero) = forced {
                game.force_seat_hero(slot, hero);
            }
        }
        Ok(())
    }

    /// The hero every seat is given when the pool names one and two seats may hold the same: a
    /// forced pick, as Dota's modes with one hero make, so nobody chooses.
    fn forced_hero(&self) -> Option<HeroId> {
        match self.allowed_heroes().as_slice() {
            [only] if self.opts.same_heroes => Some(*only),
            _ => None,
        }
    }

    /// When a lobby opened at `opened` starts the match whoever is ready, and
    /// when it gives up on a match nobody joined; none for a wait too long to
    /// reach.
    fn lobby_deadlines(&self, opened: MonoTime) -> (Option<MonoTime>, Option<MonoTime>) {
        let start_by = self
            .opts
            .start_after
            .and_then(|after| opened.checked_add(after));
        let abandon_by = (self.opts.abandon_unjoined)
            .then(|| self.opts.start_after.unwrap_or(UNJOINED_AFTER))
            .and_then(|after| opened.checked_add(after));
        (start_by, abandon_by)
    }

    /// Collects seats and picks until everyone is ready, or until the time
    /// set for it runs out. Abandoned when the time ran out with no seat held
    /// and such a match is to be abandoned; aborted when the service ends it.
    fn lobby_phase(&mut self) -> Lobby {
        let (start_by, mut abandon_by) = self.lobby_deadlines(self.started);
        loop {
            if let Some(ended) = self.lobby_turn() {
                return ended;
            }
            let now = self.clock.now();
            let deadline = start_by
                .into_iter()
                .chain(abandon_by)
                .chain(self.next_draft_due(now))
                .chain(self.next_lobby_flush_due())
                .chain(self.outside_looks_again(now))
                .min();
            let Some(event) = self.lobby_event(deadline) else {
                if let Some(ended) = self.expire_lobby(self.clock.now(), start_by, &mut abandon_by)
                {
                    return ended;
                }
                continue;
            };
            if let Some(ended) = self.drain_lobby_batch(event) {
                return ended;
            }
        }
    }

    fn lobby_turn(&mut self) -> Option<Lobby> {
        if let Some(failure) = self.listener_failed.take() {
            return Some(Lobby::ListenerFailed(failure));
        }
        if let Some(reason) = self.outside_ends() {
            return Some(Lobby::Aborted(reason));
        }
        if self.left_during_picks() {
            return Some(Lobby::Abandoned { absent: Vec::new() });
        }
        if self.run_draft_clock(self.clock.now()) {
            return Some(self.close_lobby());
        }
        self.flush_lobby();
        None
    }

    fn expire_lobby(
        &mut self,
        now: MonoTime,
        start_by: Option<MonoTime>,
        abandon_by: &mut Option<MonoTime>,
    ) -> Option<Lobby> {
        if abandon_by.is_some_and(|by| now >= by) {
            let absent = self.roster.absent(&self.opts.reserved);
            if !self.roster.anyone_seated() || !absent.is_empty() {
                tracing::info!(
                    "the lobby ran out of time with {} reserved seat(s) not held; the match is abandoned",
                    absent.len()
                );
                return Some(Lobby::Abandoned { absent });
            }
            *abandon_by = None;
        }
        if start_by.is_some_and(|by| now >= by) {
            let _ = self.advance_draft_clock(now);
            if let Some(game) = self.draft_match.as_mut() {
                let _ = game.force_complete_to_pending();
            }
            return Some(self.close_lobby());
        }
        None
    }

    fn drain_lobby_batch(&mut self, first: NetEvent) -> Option<Lobby> {
        if let Some(ended) = self.lobby_ends_on(first) {
            return Some(ended);
        }
        for _ in 0..MAX_LOBBY_DRAIN {
            if self.run_draft_clock(self.clock.now()) {
                return Some(self.close_lobby());
            }
            let Ok(next) = self.rx.try_recv() else {
                break;
            };
            if let Some(ended) = self.lobby_ends_on(next) {
                return Some(ended);
            }
        }
        self.flush_lobby();
        None
    }

    /// Hears one event of the lobby. The answer is how the lobby ends, when the event ends it.
    fn lobby_ends_on(&mut self, event: NetEvent) -> Option<Lobby> {
        self.hear_in_lobby(event);
        if let Some(failure) = self.listener_failed.take() {
            return Some(Lobby::ListenerFailed(failure));
        }
        self.left_during_picks()
            .then(|| Lobby::Abandoned { absent: Vec::new() })
    }

    /// One event of the lobby, heard and recorded.
    fn hear_in_lobby(&mut self, event: NetEvent) {
        if let Some((id, msg)) = self.hear(event, false) {
            self.lobby_message(id, msg);
            let mut replay = std::mem::replace(&mut self.replay, ReplayWriter::disabled());
            self.record_heard(&mut replay);
            self.replay = replay;
        }
    }

    /// Whether a seat left for good during the picks: the match is cancelled.
    fn left_during_picks(&self) -> bool {
        let Some(left) = self.left.first() else {
            return false;
        };
        tracing::info!(
            "seat {} left for good during the picks; the match is cancelled",
            left.slot.index()
        );
        true
    }

    /// The lobby closes: what was already said in it is heard in it first, so a
    /// [`MatchAction::Leave`] queued behind the last readiness cancels the match instead of
    /// forfeiting one that never began, and a listener that failed meanwhile ends the server
    /// before the match begins. Then hands off the delegated [`WorldMatch`].
    fn close_lobby(&mut self) -> Lobby {
        let phase_before = self.draft_pick_phase();
        for _ in 0..MAX_LOBBY_DRAIN {
            let Ok(event) = self.rx.try_recv() else {
                break;
            };
            if let Some(ended) = self.lobby_ends_on(event) {
                return ended;
            }
        }
        self.flush_lobby_before_close(&phase_before);
        let game = self
            .draft_match
            .take()
            .expect("closing lobby holds a draft match");
        Lobby::Match(Box::new(game))
    }

    /// What the service asks of the server now: the warning of the time limit is told to every
    /// connection here, once; the reason to end the match, if there is one, is the answer.
    fn outside_ends(&mut self) -> Option<AbortReason> {
        match self.outside.ask(self.outside.elapsed()) {
            Ask::Nothing => None,
            Ask::Warn { remaining } => {
                tracing::warn!(
                    "the time limit is {} s away; the players are told",
                    remaining.as_secs()
                );
                self.broadcast(&ServerMsg::TimeLimitNear {
                    remaining_secs: wire_seconds(remaining),
                });
                None
            }
            Ask::End(reason) => {
                tracing::info!(?reason, "the match is ended from outside");
                Some(reason)
            }
        }
    }

    /// When the lobby has to look at what the service asks again, if it watches anything.
    /// `now` is the time of [`Server::clock`], which the service's own clock may differ from.
    fn outside_looks_again(&self, now: MonoTime) -> Option<MonoTime> {
        let after = self.outside.look_again_in(self.outside.elapsed())?;
        now.checked_add(after)
    }

    /// One message in the lobby.
    fn lobby_message(&mut self, id: PlayerId, msg: ClientMsg) {
        let msg = match Greeting::from_message(msg) {
            Ok(hello) => {
                if !self.greeted(id) && self.greet(id, hello, None) {
                    self.lobby_after_hello(id);
                }
                return;
            }
            Err(other) => {
                if !self.greeted(id) {
                    self.drop_conn(id);
                    return;
                }
                other
            }
        };
        match msg {
            NonHello::Draft(action) => {
                let ticked = self.advance_draft_clock(self.clock.now());
                let changed = if let Some(slot) = self.roster.seat_of(id).map(|seat| seat.slot)
                    && let Some(game) = self.draft_match.as_mut()
                {
                    let before = game.draft_hash();
                    game.submit(slot, 0, None, MatchCommand::Draft(action))
                        .is_ok()
                        && game.draft_hash() != before
                } else {
                    false
                };
                if ticked || changed {
                    self.broadcast_lobby();
                }
            }
            NonHello::Say(line) => self.say(id, line, None),
            NonHello::Compress(_) => self.compress(id),
            // A seat left for good before the match begins: nobody plays it, as Dota cancels a
            // match abandoned during hero selection.
            NonHello::Match(MatchAction::Leave) => {
                if let Some(seat) = self.roster.seat_of(id) {
                    let slot = seat.slot;
                    if self.depart(slot, 0)
                        && let Some(game) = self.draft_match.as_mut()
                    {
                        let _cancelled = game
                            .submit(slot, 0, None, MatchCommand::Match(MatchAction::Leave))
                            .is_ok();
                    }
                }
            }
            NonHello::Order { .. }
            | NonHello::SeatOrder { .. }
            | NonHello::Cheat { .. }
            | NonHello::Ack { .. }
            | NonHello::ViewAs { .. }
            | NonHello::Camera(_)
            | NonHello::Pong
            | NonHello::Probe { .. }
            | NonHello::Match(
                MatchAction::Pause | MatchAction::Unpause | MatchAction::DebugPause,
            ) => {}
        }
    }

    /// The next thing the network says in the lobby, or nothing once the
    /// lobby's time is up. Connections that never said Hello are let go
    /// meanwhile.
    fn lobby_event(&mut self, deadline: Option<MonoTime>) -> Option<NetEvent> {
        loop {
            let now = self.clock.now();
            self.drop_strangers(now);
            if deadline.is_some_and(|deadline| now >= deadline) {
                return None;
            }
            let wait = deadline
                .map(|deadline| deadline.saturating_duration_since(now))
                .into_iter()
                .chain(
                    self.next_stranger_deadline()
                        .map(|due| due.saturating_duration_since(now)),
                )
                .min();
            let Some(wait) = wait else {
                return self.rx.recv().ok();
            };
            match self.rx.recv_timeout(wait) {
                Ok(event) => return Some(event),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    /// Advances active draft/strategy host ticks up to `now` without spawning tick 0 yet.
    /// Returns `true` if stepping transitioned a phase or reached a periodic CM/AD broadcast.
    fn advance_draft_clock(&mut self, now: MonoTime) -> bool {
        let Some(game) = self.draft_match.as_mut() else {
            return false;
        };
        if game.draft_waiting() || game.draft_pending_start() {
            return false;
        }
        let origin = *self.draft_origin.get_or_insert(now);
        let target_ticks = elapsed_host_ticks(origin, now);
        let phase_before = game.draft_pick_phase();
        let hash_before = game.draft_hash();
        while self.draft_ticks < target_ticks && !game.draft_pending_start() {
            let _ = game.step_draft_tick();
            self.draft_ticks = self.draft_ticks.saturating_add(1);
        }
        let phase_after = game.draft_pick_phase();
        let phase_changed =
            std::mem::discriminant(&phase_before) != std::mem::discriminant(&phase_after);
        let cm_or_ad = matches!(
            game.draft_phase(),
            Some(DraftPhase::CaptainsMode(_) | DraftPhase::AbilityDraft(_))
        );
        let periodic = cm_or_ad
            && (game.draft_hash() != hash_before
                || self.last_lobby_flush.is_none_or(|flushed| {
                    now.saturating_duration_since(flushed) >= CM_TICK_BROADCAST_INTERVAL
                }));
        phase_changed || periodic
    }

    /// Starts, advances and finishes the delegated [`WorldMatch`] draft clock as time passes
    /// and the seats lock in; returns `true` once the match is ready to start.
    fn run_draft_clock(&mut self, now: MonoTime) -> bool {
        let phase_before = self.draft_pick_phase();
        let mut transitioned = false;
        if self
            .draft_match
            .as_ref()
            .is_some_and(WorldMatch::draft_waiting)
        {
            self.close_to_seated();
            if self.roster.all_held()
                && let Some(game) = self.draft_match.as_mut()
            {
                transitioned = game.begin_draft();
                self.draft_origin = Some(now);
                self.draft_ticks = 0;
            }
        }
        let stepped = self.advance_draft_clock(now);
        let ready = self
            .draft_match
            .as_ref()
            .is_some_and(|game| game.draft_pending_start() || game.sim_tick().is_some());
        if !ready && (transitioned || stepped) {
            self.broadcast_lobby();
        }
        if ready {
            self.flush_lobby_before_close(&phase_before);
        }
        ready
    }

    /// Next instant at which the delegated draft clock hits a phase/turn boundary or periodic
    /// countdown broadcast.
    fn next_draft_due(&self, now: MonoTime) -> Option<MonoTime> {
        let game = self.draft_match.as_ref()?;
        let origin = self.draft_origin?;
        let extra_ticks = u64::from(game.draft_next_boundary_ticks()?);
        let boundary_due = origin.checked_add(host_ticks_duration(
            self.draft_ticks.saturating_add(extra_ticks),
        ));
        if matches!(
            game.draft_phase(),
            Some(DraftPhase::CaptainsMode(_) | DraftPhase::AbilityDraft(_))
        ) {
            let tick_due = self
                .last_lobby_flush
                .map_or(now, |flushed| flushed + CM_TICK_BROADCAST_INTERVAL);
            return Some(boundary_due.map_or(tick_due, |due| due.min(tick_due)));
        }
        boundary_due
    }

    /// With a seated start, closes the roster to the players seated once they are all ready; the
    /// order delays, one per seat, go with the seats dropped.
    fn close_to_seated(&mut self) {
        if !self.opts.seated_start {
            return;
        }
        let keep = {
            let Some(game) = self.draft_match.as_ref() else {
                return;
            };
            self.roster
                .close_to_seated(|slot| game.draft_seat_state(slot).is_some_and(|(_, ready)| ready))
        };
        if let Some(keep) = keep {
            self.opts.order_delays.truncate(keep);
            if let Some(game) = self.draft_match.as_mut() {
                assert!(game.close_draft_to_seated(keep));
            }
        }
    }

    fn flush_lobby_before_close(&mut self, phase_before: &PickPhase) {
        let skipped_tactical = self
            .draft_match
            .as_ref()
            .is_some_and(|game| game.draft_pending_start() && game.draft_only_bots());
        let pick = if skipped_tactical {
            phase_before.clone()
        } else {
            self.draft_pick_phase()
        };
        self.force_flush_lobby_for(pick);
    }

    /// The heroes a seat may pick.
    fn allowed_heroes(&self) -> Vec<HeroId> {
        match &self.opts.heroes {
            None => (0..dotaoss_core::HEROES.len() as u16).map(HeroId).collect(),
            Some(heroes) => heroes.clone(),
        }
    }

    /// Runs the match to its end. Any unexpected panic during match setup or stepping is caught
    /// and aborts only this match with [`AbortReason::Internal`].
    fn match_phase(&mut self, mut game: WorldMatch) -> std::io::Result<MatchEnd> {
        let mut replay = std::mem::replace(&mut self.replay, ReplayWriter::disabled());
        let end = match self.spawn_match_guarded(&mut game) {
            Ok(()) => self.play_match(&mut game, &mut replay),
            Err(msg) => {
                tracing::error!("match setup failed: {msg}");
                self.abort_panicked_match(&mut replay, false)
            }
        };
        let replay_truncated = replay.finish();
        if let Some(failure) = self.listener_failed.take() {
            self.close_all();
            return Err(std::io::Error::other(failure));
        }
        let end = with_truncated(end, replay_truncated);
        // The service hears of the end now, its replay closed whole, whatever the players do next.
        let decided_at = self.outside.elapsed();
        self.outside.tell(&end);
        // A fallen Ancient (a match decided in the world, not given away) is shown to its end by
        // every client: the world stands as it fell, and each player is let go when its client
        // has shown it.
        if matches!(
            end,
            MatchEnd::Over {
                winner: Team::Radiant | Team::Dire,
                left: None,
                ..
            }
        ) {
            self.linger(decided_at);
        }
        self.close_all();
        Ok(end)
    }

    fn spawn_match_guarded(&self, game: &mut WorldMatch) -> Result<(), String> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.spawn_match(game)))
            .map_err(|payload| panic_payload_message(&*payload).to_owned())?
            .then_some(())
            .ok_or_else(|| "the lobby closed on a draft that makes no match".to_owned())
    }

    fn sync_match_seats(&self, game: &mut WorldMatch) {
        for seat in &self.roster.seats {
            game.set_seat_flags(seat.slot, seat.player.is_some(), seat.dummy);
        }
    }

    /// `false` when no match can be made of the draft the lobby closed on.
    fn spawn_match(&self, game: &mut WorldMatch) -> bool {
        #[cfg(test)]
        if self.panic_on_setup {
            panic!("simulated match setup panic");
        }
        if game.sim_tick().is_none() && !game.spawn_if_pending() {
            return false;
        }
        self.sync_match_seats(game);
        true
    }

    fn play_match(&mut self, game: &mut WorldMatch, replay: &mut ReplayWriter) -> MatchEnd {
        let (mut pace, mut inbox) = self.begin_match(game, replay);
        self.run_ticks(game, replay, &mut pace, &mut inbox)
    }

    fn begin_match(&mut self, game: &WorldMatch, replay: &mut ReplayWriter) -> (Pace, Inbox) {
        let start = ServerMsg::MatchStart {
            info: Box::new(game.info().clone()),
        };
        self.broadcast(&start);
        replay.record(&ReplayRecord::Msg(start));
        self.record_identities(replay);
        let period = Duration::from_nanos(1_000_000_000 / u64::from(self.opts.tick_rate.max(1)));
        let pace = Pace {
            started: self.clock.now(),
            period,
            ack_timeout: period * self.opts.ack_timeout_ticks.max(1),
            clock: self.clock.clone(),
            now: None,
        };
        let inbox = Inbox::new(self.roster.seats.len());
        (pace, inbox)
    }

    fn run_ticks(
        &mut self,
        game: &mut WorldMatch,
        replay: &mut ReplayWriter,
        pace: &mut Pace,
        inbox: &mut Inbox,
    ) -> MatchEnd {
        let mut state = TurnState::default();
        loop {
            if let Some(end) = self.tick_turn_guarded(game, replay, pace, inbox, &mut state) {
                return end;
            }
        }
    }

    /// Runs one full match turn (input intake, order/chat admission, abandon handling,
    /// stepping, tick publication, and finish/abort stats) under a single panic guard so an
    /// unexpected panic aborts only this match with [`AbortReason::Internal`].
    fn tick_turn_guarded(
        &mut self,
        game: &mut WorldMatch,
        replay: &mut ReplayWriter,
        pace: &mut Pace,
        inbox: &mut Inbox,
        state: &mut TurnState,
    ) -> Option<MatchEnd> {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.tick_turn(game, replay, pace, inbox, state)
        })) {
            Ok(end) => end,
            Err(payload) => {
                let msg = panic_payload_message(&*payload);
                tracing::error!("match turn panicked: {msg}");
                Some(self.abort_panicked_match(replay, true))
            }
        }
    }

    fn tick_turn(
        &mut self,
        game: &mut WorldMatch,
        replay: &mut ReplayWriter,
        pace: &mut Pace,
        inbox: &mut Inbox,
        state: &mut TurnState,
    ) -> Option<MatchEnd> {
        if game.pause().is_some() && inbox.pause_clock.is_none() {
            let _ = self.update_pause(game, inbox, pace, replay);
        }
        if self.driven {
            if let Some(reason) = self.outside_ends() {
                return Some(self.abort_match(reason, game, replay));
            }
            if game.pause().is_none() {
                let since = state.waiting_since.unwrap_or(pace.started);
                let due = self.gather_deadline(game, inbox, pace, since);
                if !self.turn_ready(game, inbox, pace.now(), due) {
                    return None;
                }
                state.waiting_since = Some(pace.now());
            }
        } else if let Some(reason) = self.gather_input(game, inbox, pace, replay) {
            return Some(self.abort_match(reason, game, replay));
        }
        self.record_heard(replay);
        for left in &self.left[state.recorded_leaves..] {
            replay.record(&ReplayRecord::Leave {
                tick: left.tick,
                slot: left.slot,
            });
        }
        state.recorded_leaves = self.left.len();
        let forfeit = game.pending_forfeit();
        if game.victor().is_none()
            && forfeit.is_none()
            && self.deserted(&mut state.empty_since, pace.now())
        {
            tracing::info!("every seat is empty; the match is abandoned");
            return Some(MatchEnd::Abandoned {
                leaves: self.left.clone(),
                absent: Vec::new(),
            });
        }
        let was_paused = inbox.pause_clock.is_some() || game.pause().is_some();
        let paused = self.update_pause(game, inbox, pace, replay);
        if was_paused && !paused {
            state.waiting_since = Some(pace.now());
        }
        if (paused || was_paused) && forfeit.is_none() {
            return None;
        }
        if !paused {
            self.advance_match_tick(game, inbox, replay);
            if game.pause().is_some() {
                let _ = self.update_pause(game, inbox, pace, replay);
            }
        }
        let decided = game
            .victor()
            .map(|winner| (winner, game.forfeit_leaver()))
            .or_else(|| forfeit.map(|(winner, slot)| (winner, Some(slot))));
        decided.map(|(winner, left)| self.finish_match(game, replay, winner, left))
    }

    fn advance_match_tick(
        &mut self,
        game: &mut WorldMatch,
        inbox: &mut Inbox,
        replay: &mut ReplayWriter,
    ) {
        let before = sim_tick(game);
        #[cfg(test)]
        if self.panic_at_tick == Some(before + 1) {
            panic!("simulated match step panic at tick {}", before + 1);
        }
        let _ = game.step();
        let after = sim_tick(game);
        for seat in &mut self.roster.seats {
            if let Some((team, _hero)) = game.seat_info(seat.slot) {
                seat.team = team;
            }
        }
        self.world_tick.store(after, Ordering::Relaxed);
        self.refuse(after, game.last_refused(), inbox);
        let taken = game.last_taken_orders();
        if !taken.is_empty() {
            replay.record(&ReplayRecord::Orders {
                tick: Tick::new(after),
                orders: taken.to_vec(),
            });
        }
        if after != before {
            self.publish_tick(game, &mut inbox.acks, replay);
        }
    }

    fn finish_match(
        &mut self,
        game: &WorldMatch,
        replay: &mut ReplayWriter,
        winner: Team,
        left: Option<SlotId>,
    ) -> MatchEnd {
        let mut stats = game.stats();
        stats.leaves = self.left.clone();
        let over = ServerMsg::MatchOver {
            winner,
            stats: stats.clone(),
        };
        replay.record(&ReplayRecord::Msg(over.clone()));
        self.broadcast(&over);
        let picks = game.info().picks.clone();
        MatchEnd::Over {
            winner,
            report: MatchReport { picks, stats },
            left: left.map(SlotId::index),
            replay_truncated: false,
        }
    }

    /// Keeps the connections of a match that is over until each has left, at most the outside's
    /// linger from the decision (`decided_at`, on the outside's clock), or until the service asks
    /// the server to stop. What the network says is heard (a peer that leaves is let go), but
    /// nothing the peers say changes anything any more, and a newcomer is turned away.
    fn linger(&mut self, decided_at: Duration) {
        let until = decided_at.saturating_add(self.outside.linger());
        while self.watched(until) {
            let now = self.clock.now();
            self.drop_strangers(now);
            let linger_due = now + until.saturating_sub(self.outside.elapsed());
            let wake = linger_due
                .min(self.outside_looks_again(now).unwrap_or(linger_due))
                .min(self.next_stranger_deadline().unwrap_or(linger_due));
            match self.rx.recv_timeout(wake.saturating_duration_since(now)) {
                Ok(NetEvent::Connected(stream)) => drop(stream),
                Ok(NetEvent::Disconnected(id)) => {
                    self.parting.retain(|conn| conn.id != id);
                    self.lose_conn(id);
                }
                Ok(NetEvent::Breached(id, _)) => self.drop_conn(id),
                Ok(NetEvent::ListenerFailed(failure)) => {
                    // The service has the result already, which a failure now would void.
                    tracing::warn!(
                        listener = failure.listener,
                        detail = %failure.detail,
                        "a listener failed after the end of the match, when newcomers are turned away anyway"
                    );
                }
                Ok(NetEvent::Msg(..))
                | Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
            }
        }
    }

    /// Whether somebody who said Hello is still connected, within the linger and with no request
    /// to stop.
    fn watched(&self, until: Duration) -> bool {
        !self.outside.stop_asked()
            && self.outside.elapsed() < until
            && self.conns.iter().any(|conn| self.greeted(conn.id))
    }

    /// The service ends the match: everybody is told and shown the last tick, the replay gets
    /// the same word, and the match is reported as far as it went.
    fn abort_match(
        &mut self,
        reason: AbortReason,
        game: &WorldMatch,
        replay: &mut ReplayWriter,
    ) -> MatchEnd {
        let mut stats = game.stats();
        stats.leaves = self.left.clone();
        let aborted = ServerMsg::MatchAborted {
            reason,
            stats: Some(stats.clone()),
        };
        replay.record(&ReplayRecord::Msg(aborted.clone()));
        self.broadcast(&aborted);
        MatchEnd::Aborted {
            reason,
            report: Some(MatchReport {
                picks: game.info().picks.clone(),
                stats,
            }),
            replay_truncated: false,
        }
    }

    /// Aborts only this match after an unexpected panic inside match setup or a match turn
    /// without querying potentially inconsistent simulation state.
    ///
    /// Only writes `MatchAborted` to the replay when `match_started` is true (so a setup panic
    /// never leaves an orphan `MatchAborted` in a replay that never received `MatchStart`).
    fn abort_panicked_match(&mut self, replay: &mut ReplayWriter, match_started: bool) -> MatchEnd {
        let reason = AbortReason::Internal;
        let aborted = ServerMsg::MatchAborted {
            reason,
            stats: None,
        };
        if match_started {
            replay.record(&ReplayRecord::Msg(aborted.clone()));
        }
        self.broadcast(&aborted);
        MatchEnd::Aborted {
            reason,
            report: None,
            replay_truncated: false,
        }
    }

    /// Ends every connection once what is queued for it has gone out.
    fn close_all(&self) {
        for conn in &self.conns {
            conn.close_and_wait();
        }
    }

    /// Whether the match is over for want of players: every seat is empty
    /// and none may be taken back, or every seat has been empty for longer
    /// than [`ServerOpts::empty_after`]. Otherwise a player who may come back
    /// keeps an empty match going to its end.
    fn deserted(&self, empty_since: &mut Option<MonoTime>, now: MonoTime) -> bool {
        if self.remaining_seats().any(|seat| seat.player.is_some()) {
            *empty_since = None;
            return false;
        }
        if !self.returnable() {
            return true;
        }
        let since = *empty_since.get_or_insert(now);
        self.opts
            .empty_after
            .is_some_and(|after| now.saturating_duration_since(since) >= after)
    }

    /// Seats whose holders have not left for good, whether connected or not.
    fn remaining_seats(&self) -> impl Iterator<Item = &RosterSeat> {
        self.roster
            .seats
            .iter()
            .filter(|seat| !self.has_left(seat.slot))
    }

    /// Whether any seat still in the match has a reserved or previously claimed key.
    fn returnable(&self) -> bool {
        self.remaining_seats()
            .any(|seat| !self.opts.reserved.is_empty() || seat.claim.is_some())
    }

    /// Whether a seat was explicitly reserved by the host as [`Role::Bot`]. Only host-reserved
    /// bot seats receive [`ServerMsg::WorkshopCastability`], never self-declared bots on open or
    /// untyped seats.
    fn seat_gets_castability(&self, slot: SlotId) -> bool {
        self.opts
            .reserved
            .get(usize::from(slot.index()))
            .is_some_and(|reserved| reserved.kind == Some(Role::Bot))
    }

    /// Sends a finished tick to every connection watching live, each through
    /// its own eyes and in its side's names, and records it.
    fn publish_tick(
        &mut self,
        game: &mut WorldMatch,
        acks: &mut AckLedger,
        replay: &mut ReplayWriter,
    ) {
        let open_eyes = |team| has_open_eyes(&self.spectators, team, |id| self.sight_of(id));
        let bots = [Team::Radiant, Team::Dire].map(|team| {
            self.roster.seats.iter().any(|seat| {
                seat.team == team
                    && seat.role == Some(Role::Bot)
                    && self.seat_gets_castability(seat.slot)
                    && seat.player.is_some()
            })
        });
        let told = tell_tick(game, open_eyes, bots, replay);
        self.send_live_ticks(game, &told, acks);
    }

    fn send_live_ticks(&mut self, game: &mut WorldMatch, told: &ToldTick, acks: &mut AckLedger) {
        let watching =
            |id: PlayerId| self.roster.seat_of(id).is_some() || self.watcher(id).is_some();
        let locked = |id: PlayerId| self.watcher(id).is_some_and(|w| w.watch.locked());
        let tick = sim_tick(game);
        let wire_tick = Tick::new(tick);
        let mut seat_orders_buf = Vec::new();
        for conn in self.conns.iter().filter(|c| watching(c.id)) {
            let Some((eyes, viewing)) = self.sight_of(conn.id) else {
                continue;
            };
            let seat = self.roster.seat_of(conn.id);
            let side = told.sides.iter().find(|(team, ..)| Some(*team) == viewing);
            let open = seat.is_none() && !locked(conn.id);
            let (frame, events) = match side {
                Some((_, frame, open_frame, side_events)) => (
                    if open { open_frame } else { frame },
                    Arc::clone(side_events),
                ),
                None => (
                    if open {
                        &told.open_full_frame
                    } else {
                        &told.full_frame
                    },
                    Arc::clone(&told.full_events),
                ),
            };
            if let Some(frame) = frame {
                let workshop = seat
                    .filter(|seat| {
                        seat.role == Some(Role::Bot) && self.seat_gets_castability(seat.slot)
                    })
                    .and_then(|seat| dotaoss_core::side_index(seat.team))
                    .and_then(|side| told.castability[side].clone());
                conn.send_tick(frame.clone(), wire_tick, events, workshop, false);
                if let Some(seat) = seat {
                    acks.note_sent(seat.slot, tick);
                }
            }
            if let (Some(eyes), Some(side)) = (
                eyes.filter(|_| locked(conn.id)),
                viewing.and_then(Side::from_team),
            ) {
                game.seat_orders_into(eyes, side, &mut seat_orders_buf);
                if !seat_orders_buf.is_empty() {
                    conn.send(&ServerMsg::Orders {
                        tick: wire_tick,
                        orders: seat_orders_buf.clone(),
                    });
                }
            }
        }
    }

    /// The spectator connection `id` is, if it is one.
    fn watcher(&self, id: PlayerId) -> Option<&Watcher> {
        self.spectators.iter().find(|watcher| watcher.id == id)
    }

    /// The seat a connection borrows eyes from and the side it sees as.
    ///
    /// A seated connection sees as its own side and borrows nothing; a
    /// spectator sees as the side of the seat it chose. No side sees
    /// everything.
    fn sight_of(&self, id: PlayerId) -> Option<(Option<SlotId>, Option<Team>)> {
        if let Some(seat) = self.roster.seat_of(id) {
            return Some((None, Some(seat.team)));
        }
        let watcher = self.spectators.iter().find(|watcher| watcher.id == id)?;
        // Missing or revoked private eyes grant no feed, rather than falling back to
        // the unrestricted view represented by a spectator's absent public eyes.
        if let Watch::Seat(slot) = watcher.watch
            && self.has_left(slot)
        {
            return None;
        }
        let eyes = watcher.watch.eyes();
        let team = eyes
            .and_then(|slot| self.roster.seats.get(usize::from(slot.index())))
            .map(|seat| seat.team);
        Some((eyes, team))
    }

    fn watches_pause(&self, id: PlayerId) -> bool {
        self.roster
            .seat_of(id)
            .is_some_and(|seat| !self.has_left(seat.slot))
            || self.spectators.iter().any(|watcher| watcher.id == id)
    }

    fn advance_pause_ticks(&self, game: &mut WorldMatch, inbox: &mut Inbox, now: MonoTime) {
        let Some(clock) = &mut inbox.pause_clock else {
            return;
        };
        let target = elapsed_host_ticks(clock.started, now);
        while clock.host_ticks_done < target && game.pause().is_some() {
            let _ = game.step();
            clock.host_ticks_done = clock.host_ticks_done.saturating_add(1);
        }
    }

    fn maybe_broadcast_pause(
        &self,
        game: &mut WorldMatch,
        inbox: &mut Inbox,
        replay: &mut ReplayWriter,
    ) -> bool {
        let Some(view) = game.pause() else {
            return false;
        };
        let notice = |pause: dotaoss_proto::PauseView| {
            (
                pause.paused_by,
                pause.resume_countdown.count().div_ceil(30),
                pause.unpause_lock.count().div_ceil(30),
            )
        };
        if inbox
            .last_pause_notice
            .is_none_or(|last| notice(last) != notice(view))
        {
            let tick = Tick::new(sim_tick(game));
            let open_eyes = |team| has_open_eyes(&self.spectators, team, |id| self.sight_of(id));
            let (full_frame, open_full_frame) = {
                let rec = game.record();
                let full_frame = spectate_frame(tick, &rec.view, &[]);
                let open_full_frame = open_eyes(None)
                    .then(|| open_spectate_frame_of(tick, &rec.view, &[], full_frame.as_ref()))
                    .flatten();
                if let Some(frame) = &full_frame {
                    replay.record_spectate(tick, &rec.view, &[], frame);
                }
                (full_frame, open_full_frame)
            };
            let sides = [Side::Radiant, Side::Dire].map(|side| {
                let team = side.team();
                let side_rec = game.project_side(side, false).0;
                let frame = tick_parts_frame(tick, team, &side_rec.view, &[]);
                let open_frame = open_eyes(Some(team))
                    .then(|| {
                        open_tick_parts_frame_of(tick, team, &side_rec.view, &[], frame.as_ref())
                    })
                    .flatten();
                (team, frame, open_frame)
            });
            let locked = |id: PlayerId| self.watcher(id).is_some_and(|w| w.watch.locked());
            for conn in self.conns.iter().filter(|conn| self.watches_pause(conn.id)) {
                let Some((_, viewing)) = self.sight_of(conn.id) else {
                    continue;
                };
                let open = self.roster.seat_of(conn.id).is_none() && !locked(conn.id);
                let frame = match sides.iter().find(|(team, ..)| Some(*team) == viewing) {
                    Some((_, frame, open_frame)) => {
                        if open {
                            open_frame
                        } else {
                            frame
                        }
                    }
                    None => {
                        if open {
                            &open_full_frame
                        } else {
                            &full_frame
                        }
                    }
                };
                if let Some(frame) = frame {
                    conn.send_tick(frame.clone(), tick, Arc::from([]), None, true);
                }
            }
            inbox.last_pause_notice = Some(view);
            return true;
        }
        false
    }

    fn send_pause_snapshot(&self, id: PlayerId, game: &mut WorldMatch) {
        let Some(conn) = self.conn(id) else {
            return;
        };
        let Some((_, viewing)) = self.sight_of(id) else {
            return;
        };
        let tick = Tick::new(sim_tick(game));
        let open = self.roster.seat_of(id).is_none()
            && !self.watcher(id).is_some_and(|w| w.watch.locked());
        let frame = match viewing.and_then(Side::from_team) {
            Some(side) => {
                let team = side.team();
                let side_rec = game.project_side(side, false).0;
                if open {
                    open_tick_parts_frame_of(tick, team, &side_rec.view, &[], None)
                } else {
                    tick_parts_frame(tick, team, &side_rec.view, &[])
                }
            }
            None => {
                let rec = game.record();
                if open {
                    open_spectate_frame_of(tick, &rec.view, &[], None)
                } else {
                    spectate_frame(tick, &rec.view, &[])
                }
            }
        };
        if let Some(frame) = frame {
            conn.send_tick(frame, tick, Arc::from([]), None, true);
        }
    }

    fn finish_pause_clock(inbox: &mut Inbox, pace: &mut Pace, now: MonoTime) {
        if let Some(clock) = inbox.pause_clock.take() {
            pace.started = pace
                .started
                .saturating_add(now.saturating_duration_since(clock.started));
        }
        inbox.last_pause_notice = None;
    }

    /// Drives [`WorldMatch`]'s host-tick pause state machine from the host clock while paused,
    /// broadcasting same-tick pause updates whenever the visible countdown or lock changes.
    fn update_pause(
        &self,
        game: &mut WorldMatch,
        inbox: &mut Inbox,
        pace: &mut Pace,
        replay: &mut ReplayWriter,
    ) -> bool {
        let now = pace.now();
        if game.pause().is_none() {
            Self::finish_pause_clock(inbox, pace, now);
            return false;
        }
        if inbox.pause_clock.is_none() {
            inbox.pause_clock = Some(PauseClock {
                started: now,
                host_ticks_done: 0,
            });
        }
        self.advance_pause_ticks(game, inbox, now);
        if game.pause().is_none() {
            Self::finish_pause_clock(inbox, pace, now);
            return false;
        }
        self.maybe_broadcast_pause(game, inbox, replay);
        true
    }

    fn gather_deadline(
        &self,
        game: &WorldMatch,
        inbox: &Inbox,
        pace: &Pace,
        now: MonoTime,
    ) -> MonoTime {
        if game.pause().is_some() {
            let poll = now + Duration::from_millis(100);
            if let (Some(clock), Some(left)) = (inbox.pause_clock, game.pause_ticks_until_resume())
            {
                let resume = clock.started
                    + host_ticks_duration(clock.host_ticks_done.saturating_add(u64::from(left)));
                poll.min(resume)
            } else {
                poll
            }
        } else {
            match self.opts.mode {
                TickMode::Realtime => pace.realtime_due(sim_tick(game) + 1),
                TickMode::Lockstep => now + pace.ack_timeout,
            }
        }
    }

    fn turn_ready(
        &self,
        game: &WorldMatch,
        inbox: &Inbox,
        now: MonoTime,
        deadline: MonoTime,
    ) -> bool {
        now >= deadline
            || (game.pause().is_none()
                && self.opts.mode == TickMode::Lockstep
                && self.all_acked(sim_tick(game), &inbox.acks))
    }

    /// Waits out the tick according to the mode, handling messages meanwhile. The wait is never
    /// longer than the outside's next look ([`Self::outside_looks_again`]), so a request to stop
    /// or a limit that falls due ends the match from here, within that look, even while a
    /// lockstep seat that does not acknowledge holds the tick for its whole timeout: the reason
    /// to end the match is the answer.
    fn gather_input(
        &mut self,
        game: &mut WorldMatch,
        inbox: &mut Inbox,
        pace: &Pace,
        replay: &mut ReplayWriter,
    ) -> Option<AbortReason> {
        let now = pace.now();
        let mut was_paused = game.pause().is_some();
        let mut deadline = self.gather_deadline(game, inbox, pace, now);
        loop {
            let now = pace.now();
            let is_paused = game.pause().is_some();
            if is_paused != was_paused {
                was_paused = is_paused;
                deadline = self.gather_deadline(game, inbox, pace, now);
            }
            self.drop_strangers(now);
            if self.listener_failed.is_some() {
                return Some(AbortReason::Internal);
            }
            if let Some(reason) = self.outside_ends() {
                return Some(reason);
            }
            let now = pace.now();
            if self.turn_ready(game, inbox, now, deadline) {
                return None;
            }
            #[cfg(test)]
            assert!(
                pace.now.is_none(),
                "a driven tick unexpectedly waited for input"
            );
            let wake = deadline
                .min(self.outside_looks_again(now).unwrap_or(deadline))
                .min(self.next_stranger_deadline().unwrap_or(deadline));
            match self.rx.recv_timeout(wake.saturating_duration_since(now)) {
                Ok(event) => {
                    let wake_early = self.match_event(event, game, inbox, replay);
                    if self.listener_failed.is_some() {
                        return Some(AbortReason::Internal);
                    }
                    if wake_early {
                        return None;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    fn match_event(
        &mut self,
        event: NetEvent,
        game: &mut WorldMatch,
        inbox: &mut Inbox,
        replay: &mut ReplayWriter,
    ) -> bool {
        let disconnected_slot = match &event {
            NetEvent::Disconnected(id) | NetEvent::Breached(id, _) => {
                self.roster.seat_of(*id).map(|seat| seat.slot)
            }
            _ => None,
        };
        if let Some((id, msg)) = self.hear(event, true) {
            if self.pause_message(id, &msg, game, inbox) {
                return true;
            }
            self.receive_in_match(id, msg, game, inbox, replay);
        } else if let Some(slot) = disconnected_slot {
            self.advance_pause_ticks(game, inbox, self.clock.now());
            game.host(HostFact::Disconnected(slot));
            self.maybe_broadcast_pause(game, inbox, replay);
        }
        false
    }

    fn pause_message(
        &self,
        id: PlayerId,
        msg: &ClientMsg,
        game: &mut WorldMatch,
        inbox: &mut Inbox,
    ) -> bool {
        let action = match msg {
            ClientMsg::Match(MatchAction::Pause) => MatchAction::Pause,
            ClientMsg::Match(MatchAction::Unpause) => MatchAction::Unpause,
            ClientMsg::Match(MatchAction::DebugPause) => MatchAction::DebugPause,
            _ => return false,
        };
        let Some(seat) = self
            .roster
            .seat_of(id)
            .filter(|seat| !self.has_left(seat.slot))
        else {
            return false;
        };
        if action == MatchAction::DebugPause && seat.role != Some(Role::Bot) {
            return false;
        }
        self.advance_pause_ticks(game, inbox, self.clock.now());
        game.submit(seat.slot, 0, None, MatchCommand::Match(action))
            .is_ok()
    }

    fn has_left(&self, slot: SlotId) -> bool {
        self.left.iter().any(|left| left.slot == slot)
    }

    /// Accepts a permanent departure once, preserving its first server tick.
    fn depart(&mut self, slot: SlotId, tick: u32) -> bool {
        if self.has_left(slot) {
            return false;
        }
        assert!(self.left.len() < self.roster.seats.len());
        self.left.push(MatchLeave {
            slot,
            tick: Tick::new(tick),
        });
        let watchers: Vec<_> = self
            .spectators
            .iter()
            .filter(|watcher| watcher.watch == Watch::Seat(slot))
            .map(|watcher| watcher.id)
            .collect();
        for watcher in watchers {
            self.drop_conn(watcher);
        }
        true
    }

    /// One message that arrives while the match runs.
    fn receive_in_match(
        &mut self,
        id: PlayerId,
        msg: ClientMsg,
        game: &mut WorldMatch,
        inbox: &mut Inbox,
        replay: &mut ReplayWriter,
    ) {
        let msg = match Greeting::from_message(msg) {
            Ok(hello) => return self.greet_in_match(id, hello, game, inbox, replay),
            Err(other) => {
                if !self.greeted(id) {
                    self.drop_conn(id);
                    return;
                }
                other
            }
        };
        let tick = sim_tick(game);
        match msg {
            NonHello::Order {
                seq,
                unit,
                order,
                seen,
                queue,
                layout,
            } => {
                self.receive_order(
                    id,
                    seq,
                    seen,
                    layout,
                    MatchCommand::Unit { unit, order, queue },
                    game,
                    inbox,
                );
            }
            NonHello::SeatOrder { seq, order, seen } => {
                self.receive_order(id, seq, seen, None, MatchCommand::Seat(order), game, inbox);
            }
            NonHello::Cheat {
                seq,
                unit,
                cheat,
                seen,
            } => {
                self.receive_order(
                    id,
                    seq,
                    seen,
                    None,
                    MatchCommand::Cheat {
                        unit,
                        cheat: *cheat,
                    },
                    game,
                    inbox,
                );
            }
            NonHello::Ack { tick } => {
                if let Some(seat) = self.roster.seat_of(id) {
                    let _ = inbox.acks.record(seat.slot, tick.index());
                }
            }
            NonHello::ViewAs { seat } => {
                // Public spectators may choose the team view of any match seat, including
                // one that departed. Its key-locked access is revoked separately.
                let eyes = seat
                    .map(dotaoss_proto::SeatSlot::slot)
                    .filter(|seat| self.roster.seats.iter().any(|s| s.slot == *seat));
                if let Some(spectator) = self.spectators.iter_mut().find(|w| w.id == id)
                    && let Watch::Live { eyes: chosen } = &mut spectator.watch
                    && *chosen != eyes
                {
                    *chosen = eyes;
                }
            }
            NonHello::Say(line) => self.say(id, line, Some(game)),
            NonHello::Compress(_) => self.compress(id),
            NonHello::Match(MatchAction::Leave) => {
                if let Some(seat) = self.roster.seat_of(id) {
                    let slot = seat.slot;
                    if self.depart(slot, tick) {
                        self.advance_pause_ticks(game, inbox, self.clock.now());
                        game.host(HostFact::Abandoned(slot));
                        self.maybe_broadcast_pause(game, inbox, replay);
                    }
                }
            }
            // Where a player looks is the player's own: a camera report is never kept or told.
            NonHello::Camera(_)
            | NonHello::Draft(_)
            | NonHello::Pong
            | NonHello::Probe { .. }
            | NonHello::Match(
                MatchAction::Pause | MatchAction::Unpause | MatchAction::DebugPause,
            ) => {}
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "order intake unpacks wire fields alongside mutable match state"
    )]
    fn receive_order(
        &self,
        id: PlayerId,
        seq: u32,
        seen: Option<Tick>,
        layout: Option<u32>,
        command: MatchCommand,
        game: &mut WorldMatch,
        inbox: &mut Inbox,
    ) {
        let Some(seat) = self.roster.seat_of(id) else {
            return;
        };
        #[cfg(test)]
        if self.panic_on_receive_order {
            panic!("simulated receive_order panic");
        }
        let slot = seat.slot;
        let tick = sim_tick(game);
        inbox.begin_connection_orders_if_needed(slot);
        if game.pause().is_some() {
            inbox.note_rejected(slot, seq, tick, RejectReason::NotReady);
            if let Some(conn) = self.conn(id) {
                conn.send(&ServerMsg::OrderRejected {
                    seq,
                    reason: RejectReason::NotReady,
                });
            }
            return;
        }
        if let MatchCommand::Unit { unit, order, .. } = &command
            && let Err(reason) = game.check_ability_layout(slot, *unit, order, layout)
        {
            inbox.note_rejected(slot, seq, tick, reason);
            if let Some(conn) = self.conn(id) {
                conn.send(&ServerMsg::OrderRejected { seq, reason });
            }
            return;
        }
        let Some(connection) = self.told.get(id) else {
            return;
        };
        let res = game.submit_from(slot, seq, seen, Some(connection), command);
        match res {
            Ok(()) => inbox.note_accepted(slot, seq, tick),
            Err(err) => {
                let reason = match err {
                    SubmitError::Order(reason) => reason,
                    SubmitError::MatchOver
                    | SubmitError::NoSuchSeat(_)
                    | SubmitError::Draft(_)
                    | SubmitError::Chat(_) => RejectReason::NotReady,
                };
                inbox.note_rejected(slot, seq, tick, reason);
                if let Some(conn) = self.conn(id) {
                    conn.send(&ServerMsg::OrderRejected { seq, reason });
                }
            }
        }
    }

    fn greet_in_match(
        &mut self,
        id: PlayerId,
        hello: Greeting,
        game: &mut WorldMatch,
        inbox: &mut Inbox,
        replay: &mut ReplayWriter,
    ) {
        let info = game.info().clone();
        if self.greeted(id) || !self.greet(id, hello, Some(&info)) {
            return;
        }
        let tick = sim_tick(game);
        if let Some(seat) = self.roster.seat_of_mut(id) {
            let slot = seat.slot;
            let team = seat.team;
            let identity = seat.identity();
            // The joining seat can acknowledge from the next simulation tick.
            inbox.acks.reset_on_reconnect(slot, tick);
            self.advance_pause_ticks(game, inbox, self.clock.now());
            game.host(HostFact::Reconnected(slot));
            replay.record(&ReplayRecord::Msg(ServerMsg::SeatIdentity(identity)));
            if let Some(side) = Side::from_team(team) {
                let baseline = (**game.side(side)).clone();
                let slot_idx = usize::from(slot.index());
                let committed = inbox.committed[slot_idx];
                let fates = inbox.fates[slot_idx].iter().copied().collect();
                inbox.pending_reset[slot_idx] = true;
                if let Some(conn) = self.conn(id) {
                    conn.send(&ServerMsg::Resumed {
                        committed,
                        fates,
                        baseline: Box::new(baseline),
                    });
                }
            }
        }
        let broadcast = self.maybe_broadcast_pause(game, inbox, replay);
        if !broadcast && game.pause().is_some() && self.watches_pause(id) {
            self.send_pause_snapshot(id, game);
        }
    }

    /// Tells each seat of its orders that no longer held when their tick came.
    fn refuse(&self, tick: u32, refused: &[RefusedOrder], inbox: &mut Inbox) {
        for refusal in refused {
            inbox.note_rejected(refusal.slot, refusal.seq, tick, refusal.reason);
            let seat = self.roster.seats.get(usize::from(refusal.slot.index()));
            let holder = seat.and_then(|seat| seat.player);
            if let Some(conn) = holder.and_then(|id| self.conn(id)) {
                conn.send(&ServerMsg::OrderRejected {
                    seq: refusal.seq,
                    reason: refusal.reason,
                });
            }
        }
    }

    /// Whether every connected seat still playing has acknowledged this tick.
    fn all_acked(&self, tick: u32, acks: &AckLedger) -> bool {
        self.remaining_seats()
            .filter(|s| s.player.is_some())
            .all(|s| acks.acked(s.slot) >= tick)
    }
}

/// Extracts a readable message from a caught panic payload.
fn panic_payload_message(payload: &(dyn std::any::Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("unknown panic")
}

/// The end, with whether its replay was cut short.
fn with_truncated(end: MatchEnd, truncated: bool) -> MatchEnd {
    match end {
        MatchEnd::Over {
            winner,
            report,
            left,
            ..
        } => MatchEnd::Over {
            winner,
            report,
            left,
            replay_truncated: truncated,
        },
        MatchEnd::Aborted { reason, report, .. } => MatchEnd::Aborted {
            reason,
            report,
            replay_truncated: truncated,
        },
        abandoned @ MatchEnd::Abandoned { .. } => abandoned,
    }
}

fn open_spectate_frame_of(
    tick: Tick,
    view: &WorldView,
    events: &[EventKind],
    raw_frame: Option<&Vec<u8>>,
) -> Option<Vec<u8>> {
    if !dotaoss_core::projection::open_view_needs_redaction(view) {
        return raw_frame
            .cloned()
            .or_else(|| spectate_frame(tick, view, events));
    }
    let open = dotaoss_core::projection::redact_open_view(view);
    spectate_frame(tick, &open, events)
}

fn open_tick_parts_frame_of(
    tick: Tick,
    team: Team,
    view: &WorldView,
    events: &[EventKind],
    raw_frame: Option<&Vec<u8>>,
) -> Option<Vec<u8>> {
    if !dotaoss_core::projection::open_view_needs_redaction(view) {
        return raw_frame
            .cloned()
            .or_else(|| tick_parts_frame(tick, team, view, events));
    }
    let open = dotaoss_core::projection::redact_open_view(view);
    tick_parts_frame(tick, team, &open, events)
}

/// A finished tick as each audience is sent it.
struct ToldTick {
    full_frame: Option<Vec<u8>>,
    /// The view of everything for open-eyed spectators, when any may watch.
    open_full_frame: Option<Vec<u8>>,
    full_events: Arc<[EventKind]>,
    sides: [SideProjection; 2],
    castability: [Option<Vec<u8>>; 2],
}

/// Projects a finished tick through [`WorldMatch`]'s recycled spectator and side buffers and
/// records the atomic full-map record in the replay. `open_eyes` says which views open-eyed
/// spectators may watch.
fn tell_tick(
    game: &mut WorldMatch,
    open_eyes: impl Fn(Option<Team>) -> bool,
    bots: [bool; 2],
    replay: &mut ReplayWriter,
) -> ToldTick {
    let recorded = replay.takes_records();
    let (full_frame, open_full_frame, full_events) = {
        let rec = game.record();
        let full_frame = spectate_frame(rec.tick, &rec.view, &rec.events);
        let open_full_frame = open_eyes(None)
            .then(|| open_spectate_frame_of(rec.tick, &rec.view, &rec.events, full_frame.as_ref()))
            .flatten();
        if let Some(frame) = &full_frame {
            if recorded && !rec.side_facts.is_empty() {
                replay.record(&ReplayRecord::SideFacts(rec.side_facts.clone()));
            }
            replay.record_spectate(rec.tick, &rec.view, &rec.events, frame);
        }
        let full_events: Arc<[EventKind]> = Arc::from(rec.events.as_slice());
        (full_frame, open_full_frame, full_events)
    };
    let mut observations = Vec::new();
    let mut castability = [None, None];
    let sides = [Side::Radiant, Side::Dire].map(|side| {
        let index = side.index();
        let team = side.team();
        let (side_rec, bot_cast, replay_cast) = game.project_side(side, recorded || bots[index]);
        if bots[index]
            && let Some(local) = bot_cast
        {
            castability[index] = Some(
                encode_frame_to_vec(&ServerMsg::WorkshopCastability(local.clone()))
                    .expect("bounded Workshop observation fits one frame"),
            );
        }
        if recorded && let Some(raw) = replay_cast {
            observations.push(raw.clone());
        }
        let frame = tick_frame(side_rec);
        let open_frame = open_eyes(Some(team))
            .then(|| {
                open_tick_parts_frame_of(
                    side_rec.tick,
                    side_rec.team,
                    &side_rec.view,
                    &side_rec.events,
                    frame.as_ref(),
                )
            })
            .flatten();
        let side_events: Arc<[EventKind]> = Arc::from(side_rec.events.as_slice());
        (team, frame, open_frame, side_events)
    });
    if full_frame.is_some() {
        for observation in observations {
            replay.record(&ReplayRecord::Msg(ServerMsg::WorkshopCastability(
                observation,
            )));
        }
    }
    ToldTick {
        full_frame,
        open_full_frame,
        full_events,
        sides,
        castability,
    }
}

/// Redacts unconfirmed opposing picks from a [`ServerMsg::LobbyState`] for viewers on `team`.
fn lobby_state_for_team(msg: &ServerMsg, team: Team) -> ServerMsg {
    let mut filtered = msg.clone();
    if let ServerMsg::LobbyState { slots, .. } = &mut filtered {
        for row in slots {
            if row.team != team && !row.ready {
                row.hero = None;
            }
        }
    }
    filtered
}

/// An atomic full-map `ServerMsg::Spectate` frame ready to queue. None, told on stderr as an
/// error, when the record exceeds the frame bound.
fn spectate_frame(tick: Tick, view: &WorldView, events: &[EventKind]) -> Option<Vec<u8>> {
    ServerMsg::encode_spectate_frame(tick, view, events)
        .inspect_err(|error| {
            tracing::error!(
                error = %error,
                "the spectate record of tick {} does not encode; it is not sent",
                tick.index()
            );
        })
        .ok()
}

/// An atomic side `ServerMsg::Tick` frame ready to queue (orders stripped on live feed).
fn tick_frame(record: &SideRecord) -> Option<Vec<u8>> {
    ServerMsg::encode_tick_without_orders_frame(record)
        .inspect_err(|error| {
            tracing::error!(
                team = ?record.team,
                error = %error,
                "the tick record of tick {} does not encode; it is not sent",
                record.tick.index()
            );
        })
        .ok()
}

/// An atomic side `ServerMsg::Tick` frame encoded from borrowed parts.
fn tick_parts_frame(
    tick: Tick,
    team: Team,
    view: &WorldView,
    events: &[EventKind],
) -> Option<Vec<u8>> {
    ServerMsg::encode_tick_parts_frame(tick, team, view, events, &[])
        .inspect_err(|error| {
            tracing::error!(
                ?team,
                error = %error,
                "the tick record of tick {} does not encode; it is not sent",
                tick.index()
            );
        })
        .ok()
}

/// Missing sight grants no open feed; an authorized full-map view is explicitly present.
fn has_open_eyes(
    watchers: &[Watcher],
    team: Option<Team>,
    sight_of: impl Fn(PlayerId) -> Option<(Option<SlotId>, Option<Team>)>,
) -> bool {
    watchers.iter().any(|watcher| {
        matches!(watcher.watch, Watch::Live { .. })
            && sight_of(watcher.id).is_some_and(|(_, viewed)| viewed == team)
    })
}

/// Allocates the next unique `PlayerId`, refusing to wrap past `u32::MAX`.
fn next_player_id(next_player: &mut u32) -> Option<PlayerId> {
    let next = next_player.checked_add(1)?;
    let id = PlayerId(*next_player);
    *next_player = next;
    Some(id)
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::limits::{MAX_EFFECTS_PER_UNIT, MAX_PAYLOAD_LEN, MAX_VIEW_UNITS};
    use dotaoss_proto::{
        DraftAction, EffectId, EffectView, EntityId, FullRecord, HeroId, MatchAction, ServerMsg,
        Tick, Ticks, payload_len,
    };
    use std::time::{Duration, Instant};

    use super::{draw_secrets, spectate_frame};

    fn test_match_config(
        map: dotaoss_proto::MapId,
        preset: dotaoss_proto::RulePreset,
    ) -> dotaoss_world::MatchConfig {
        dotaoss_world::MatchConfig {
            starting_gold_lost: Vec::new(),
            economy_events: Vec::new(),
            match_id: 7,
            stream: 7,
            master_key: [3; 32],
            picks: vec![dotaoss_proto::Pick {
                slot: dotaoss_proto::SlotId::of::<0>(),
                team: dotaoss_proto::Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            }],
            map,
            rules: dotaoss_core::rules_for(map, preset),
            mode: dotaoss_proto::TickMode::Lockstep,
            ack_timeout_ticks: 30,
            cheats: false,
            spawn_modifiers: Vec::new(),
            immortal_structures: false,
            immortal_heroes: false,
            neutral_items: false,
            death_limit_override: None,
            fixed_respawn_override: None,
            skip_fountain_linger: false,
            catalogue: dotaoss_core::Catalogue::FULL,
        }
    }

    fn match_full_view() -> dotaoss_proto::WorldView {
        let cfg = test_match_config(dotaoss_core::DOTA_ID, dotaoss_proto::RulePreset::Default);
        use dotaoss_world::MatchKits as _;
        let mut game = super::WorldMatch::from_config(&cfg, &[], crate::chat::SeatChat::Pings)
            .expect("valid match");
        game.record().view.clone()
    }

    #[test]
    fn a_watcher_without_sight_never_enables_a_team_or_full_map_snapshot() {
        use super::{Watcher, has_open_eyes};
        use dotaoss_proto::{PlayerId, Team};
        let watchers = [Watcher {
            id: PlayerId(7),
            watch: super::Watch::Live { eyes: None },
            name: String::new(),
        }];
        for team in [None, Some(Team::Radiant), Some(Team::Dire)] {
            assert!(
                !has_open_eyes(&watchers, team, |_| None),
                "a watcher without sight must not request an open snapshot for {team:?}"
            );
        }
        assert!(
            has_open_eyes(&watchers, None, |_| Some((None, None))),
            "an explicitly authorized public full-map view remains valid"
        );
        assert!(has_open_eyes(&watchers, Some(Team::Radiant), |_| Some((
            None,
            Some(Team::Radiant)
        ))));
        assert!(!has_open_eyes(&watchers, Some(Team::Dire), |_| Some((
            None,
            Some(Team::Radiant)
        ))));
    }

    /// The frame encoded from a borrowed view is the spectate message's, byte for byte.
    #[test]
    fn a_snapshot_frame_is_the_snapshot_messages_bytes() {
        let view = match_full_view();
        let tick = view.tick;
        let message = dotaoss_proto::encode_frame_to_vec(&ServerMsg::Spectate(Box::new(
            FullRecord::new(tick, view.clone(), Vec::new()),
        )))
        .expect("a frame");
        assert_eq!(spectate_frame(tick, &view, &[]), Some(message));
    }

    /// Per-field bounds do not guarantee that the aggregate snapshot fits a frame.
    #[test]
    fn an_oversized_snapshot_produces_no_frame_without_panicking() {
        let mut view = match_full_view();
        let tick = view.tick;
        let mut unit = view.units[0].clone();
        unit.effects = vec![
            EffectView {
                effective_controls: 0,
                id: EffectId::SHADOWRAZE,
                key: 0,
                time: Some(dotaoss_proto::CooldownView {
                    left: Ticks::new(u32::MAX),
                    total: Ticks::new(u32::MAX),
                }),
                stacks: Some(u32::MAX),
                caster: Some(EntityId::new(u32::MAX, u32::MAX)),
                inflictor: None,
            };
            MAX_EFFECTS_PER_UNIT
        ];
        view.units = (0..MAX_VIEW_UNITS as u32)
            .map(|idx| {
                let mut unit = unit.clone();
                unit.id = EntityId::new(idx, 1);
                unit
            })
            .collect();
        assert!(
            payload_len(&ServerMsg::Spectate(Box::new(FullRecord::new(
                tick,
                view.clone(),
                Vec::new(),
            ))))
            .expect("a size")
                > MAX_PAYLOAD_LEN
        );
        let sent = std::panic::catch_unwind(move || spectate_frame(tick, &view, &[]));
        assert!(sent.is_ok(), "spectate_frame panicked on an oversized view");
        assert_eq!(sent.ok().flatten(), None, "a frame past the bound is sent");
    }

    #[test]
    fn an_unseeded_match_draws_a_fresh_key_and_keeps_the_label_given() {
        let a = draw_secrets(None, Some(42)).expect("os randomness");
        let b = draw_secrets(None, Some(42)).expect("os randomness");
        assert_eq!((a.match_id, b.match_id), (42, 42));
        assert_ne!(a.master_key, b.master_key);
    }

    #[test]
    fn ack_ledger_rejects_future_ticks_and_resets_cleanly_on_reconnect() {
        use super::AckLedger;
        use dotaoss_proto::SlotId;

        let slot = SlotId::of::<0>();
        let mut ledger = AckLedger::new(2);
        assert_eq!(ledger.acked(slot), 0);
        assert!(!ledger.record(slot, u32::MAX));
        assert!(!ledger.record(slot, 1));
        assert_eq!(ledger.acked(slot), 0);

        ledger.note_sent(slot, 1);
        assert!(!ledger.record(slot, 2));
        assert!(ledger.record(slot, 1));
        assert_eq!(ledger.acked(slot), 1);

        ledger.note_sent(slot, 5);
        assert!(ledger.record(slot, 5));
        assert_eq!(ledger.acked(slot), 5);
        ledger.reset_on_reconnect(slot, 3);
        assert_eq!(ledger.acked(slot), 3);
        assert!(!ledger.record(slot, 4));
        assert!(!ledger.record(slot, u32::MAX));
        ledger.note_sent(slot, 4);
        assert!(ledger.record(slot, 4));
        assert_eq!(ledger.acked(slot), 4);
    }

    /// A Map2 5v5 driven to the middle by a seeded stream of attack-moves and casts, with
    /// illusion heroes on both sides: what the served loop projects every tick.
    struct Skirmish5v5 {
        game: super::WorldMatch,
        seats: Vec<dotaoss_proto::SlotId>,
        fountains: [dotaoss_proto::Vec2; 2],
        seq: u32,
        state: u64,
    }

    impl Skirmish5v5 {
        fn new() -> Self {
            use dotaoss_proto::{AbilitySlot, Cheat, Order, Pick, SlotId, Team};
            let heroes = [
                HeroId::PHANTOM_LANCER,
                HeroId::NAGA_SIREN,
                HeroId::CRYSTAL_MAIDEN,
                HeroId::TERRORBLADE,
                HeroId::LINA,
                HeroId::CHAOS_KNIGHT,
                HeroId::AXE,
                HeroId::SNIPER,
                HeroId::PUDGE,
                HeroId::LION,
            ];
            let picks: Vec<Pick> = heroes
                .iter()
                .enumerate()
                .map(|(slot, &hero)| Pick {
                    slot: SlotId::new(slot as u8).expect("slot"),
                    team: if slot % 2 == 0 {
                        Team::Radiant
                    } else {
                        Team::Dire
                    },
                    hero,
                })
                .collect();
            let seats: Vec<SlotId> = picks.iter().map(|pick| pick.slot).collect();
            let cfg = dotaoss_world::MatchConfig {
                picks,
                cheats: true,
                ..test_match_config(dotaoss_core::DOTA_ID, dotaoss_proto::RulePreset::SoloMid)
            };
            use dotaoss_world::MatchKits as _;
            let mut game = super::WorldMatch::from_config(&cfg, &[], crate::chat::SeatChat::Pings)
                .expect("valid match");
            let fountains = dotaoss_core::map_of(game.info().map).fountains;
            let mut seq = 1u32;
            // Level every hero to 6 and learn all four abilities so illusions stand from the first fights.
            for &slot in &seats {
                game.submit(
                    slot,
                    seq,
                    None,
                    super::MatchCommand::Cheat {
                        unit: None,
                        cheat: Cheat::Levels { count: 5 },
                    },
                )
                .expect("submit level cheat");
                seq += 1;
            }
            let _ = game.step();
            for ability_slot in 0..4u8 {
                for &slot in &seats {
                    match game.submit(
                        slot,
                        seq,
                        None,
                        super::MatchCommand::Unit {
                            unit: None,
                            order: Order::Learn {
                                slot: AbilitySlot::new(ability_slot).expect("ability slot"),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    ) {
                        Ok(()) | Err(dotaoss_world::SubmitError::Order(_)) => {}
                        Err(err) => panic!("unexpected submit error: {err:?}"),
                    }
                    seq += 1;
                }
                let _ = game.step();
            }
            Self {
                game,
                seats,
                fountains,
                seq,
                state: 0x5eed_5555_0000_0001,
            }
        }

        fn draw(&mut self) -> u64 {
            self.state ^= self.state << 13;
            self.state ^= self.state >> 7;
            self.state ^= self.state << 17;
            self.state
        }

        fn step(&mut self) {
            use dotaoss_proto::{AbilitySlot, AttackTarget, Order, Target, Vec2};
            if self.game.tick().index().is_multiple_of(3) {
                let [radiant, dire] = self.fountains;
                let middle = Vec2::from_ints(
                    (radiant.x.to_int() + dire.x.to_int()) / 2,
                    (radiant.y.to_int() + dire.y.to_int()) / 2,
                );
                let seats = self.seats.clone();
                for slot in seats {
                    let dx = (self.draw() % 1601) as i32 - 800;
                    let dy = (self.draw() % 1601) as i32 - 800;
                    let near = Vec2::from_ints(middle.x.to_int() + dx, middle.y.to_int() + dy);
                    let order = match self.draw() % 8 {
                        0 => Order::Cast {
                            slot: AbilitySlot::new((self.draw() % 4) as u8).expect("slot"),
                            target: Target::None,
                        },
                        1 => Order::Cast {
                            slot: AbilitySlot::new((self.draw() % 4) as u8).expect("slot"),
                            target: Target::Pos(near),
                        },
                        _ => Order::Attack {
                            target: AttackTarget::Pos(near),
                        },
                    };
                    let cmd = super::MatchCommand::Unit {
                        unit: None,
                        order,
                        queue: dotaoss_proto::QueueMode::Now,
                    };
                    if self.game.submit(slot, self.seq, None, cmd).is_ok() {
                        self.seq += 1;
                    }
                }
            }
            let _ = self.game.step();
        }
    }

    fn told_bytes(told: &super::ToldTick) -> Vec<Option<&[u8]>> {
        let mut bytes = vec![told.full_frame.as_deref(), told.open_full_frame.as_deref()];
        for (_, frame, open_frame, _) in &told.sides {
            bytes.push(frame.as_deref());
            bytes.push(open_frame.as_deref());
        }
        bytes
    }

    /// Views kept from tick to tick, with open-eyed spectators on and off, tell a 5v5 with
    /// illusions byte for byte as views projected on a fresh clone.
    #[test]
    fn kept_tick_views_tell_a_5v5_as_fresh_views_do() {
        let mut skirmish = Skirmish5v5::new();
        let mut replay = crate::replay::ReplayWriter::disabled();
        let mut disguised_ticks = 0;
        for tick in 0..2_400u32 {
            skirmish.step();
            let open = tick % 7 < 3;
            let mut fresh_game = skirmish.game.clone();
            let kept = super::tell_tick(&mut skirmish.game, |_| open, [false; 2], &mut replay);
            let fresh = super::tell_tick(&mut fresh_game, |_| open, [false; 2], &mut replay);
            assert_eq!(
                told_bytes(&kept),
                told_bytes(&fresh),
                "tick {}",
                skirmish.game.tick().index()
            );
            let rec = skirmish.game.record();
            disguised_ticks += usize::from(!rec.side_facts.is_empty());
        }
        assert!(
            disguised_ticks > 100,
            "illusions produced side facts on {disguised_ticks} ticks"
        );
    }

    /// The served recorder writes the side facts of the ticks an illusion stands on, each right
    /// before its snapshot, and nothing on the ticks none does.
    #[test]
    fn the_served_recorder_writes_side_facts_before_the_snapshots_of_ticks_with_an_illusion() {
        use dotaoss_proto::ReplayRecord;
        use std::io::Read;

        let mut skirmish = Skirmish5v5::new();
        let mut replay = crate::replay::ReplayWriter::buffered(None, false).expect("buffered");
        let mut with_illusion = Vec::new();
        for _ in 0..2_400u32 {
            skirmish.step();
            super::tell_tick(&mut skirmish.game, |_| false, [false; 2], &mut replay);
            let rec = skirmish.game.record();
            with_illusion.push((rec.tick.index(), !rec.side_facts.is_empty()));
        }
        let (stats, buffers) = replay.finish_buffered();
        assert!(!stats.truncated, "the recording is whole");
        let mut unpacked = dotaoss_replay::reader::UnpackedReplay::new(std::io::Cursor::new(
            buffers.expect("buffers").replay,
        ));
        let mut reader = dotaoss_proto::FrameReader::new();
        let mut chunk = vec![0u8; 64 * 1024];
        let mut recorded = Vec::new();
        let mut facts_of = None;
        let mut join = dotaoss_replay::keyframes::JoinSkip::default();
        loop {
            while let Some(record) = reader.next_message::<ReplayRecord>().expect("a record") {
                if !join.admits(&record) {
                    continue;
                }
                match record {
                    ReplayRecord::SideFacts(facts) => {
                        assert!(!facts.is_empty(), "empty facts are not written");
                        assert_eq!(facts_of.replace(facts.tick), None, "one set a tick");
                    }
                    ReplayRecord::Msg(ServerMsg::Spectate(rec)) => {
                        recorded.push((rec.tick.index(), facts_of.take() == Some(rec.tick)));
                    }
                    _ => assert_eq!(facts_of, None, "facts are followed by their snapshot"),
                }
            }
            let limit = chunk.len().min(reader.remaining_room());
            let read = unpacked
                .read(&mut chunk[..limit])
                .expect("a readable replay");
            if read == 0 {
                break;
            }
            reader.push(&chunk[..read]).expect("push");
        }
        assert_eq!(recorded, with_illusion);
        assert!(recorded.iter().any(|&(_, facts)| facts), "illusions stood");
        assert!(
            recorded.iter().any(|&(_, facts)| !facts),
            "some ticks had none"
        );
    }

    /// Prints the wall time the served loop spends telling a 5v5 tick to open-eyed
    /// spectators too, kept views against fresh ones. Run with `--ignored --nocapture`.
    #[test]
    #[ignore = "timing probe, not a check"]
    fn a_5v5_publication_timing_probe() {
        let mut skirmish = Skirmish5v5::new();
        for _ in 0..3_600 {
            skirmish.step();
        }
        let mut replay = crate::replay::ReplayWriter::disabled();
        const MEASURED: u32 = 3_000;
        let (mut fresh_time, mut kept_time) = (Duration::ZERO, Duration::ZERO);
        let mut units = 0;
        for tick in 0..MEASURED {
            skirmish.step();
            let mut fresh_game = skirmish.game.clone();
            units += skirmish.game.record().view.units.len();
            for kept in [tick % 2 == 0, tick % 2 == 1] {
                let started = Instant::now();
                let told = if kept {
                    super::tell_tick(&mut skirmish.game, |_| true, [false; 2], &mut replay)
                } else {
                    super::tell_tick(&mut fresh_game, |_| true, [false; 2], &mut replay)
                };
                let spent = started.elapsed();
                drop(told);
                if kept {
                    kept_time += spent;
                } else {
                    fresh_time += spent;
                }
            }
        }
        let per_tick = |spent: Duration| spent.as_secs_f64() * 1e6 / f64::from(MEASURED);
        eprintln!(
            "5v5 publication over {MEASURED} ticks, {} units/tick: fresh {:.1} us/tick, kept {:.1} us/tick",
            units / MEASURED as usize,
            per_tick(fresh_time),
            per_tick(kept_time),
        );
    }

    #[test]
    fn player_id_allocation_refuses_overflow_instead_of_wrapping() {
        use dotaoss_proto::PlayerId;

        let mut next = u32::MAX - 1;
        assert_eq!(
            super::next_player_id(&mut next),
            Some(PlayerId(u32::MAX - 1))
        );
        assert_eq!(next, u32::MAX);
        assert_eq!(super::next_player_id(&mut next), None);
        assert_eq!(next, u32::MAX);
    }

    #[test]
    fn lockstep_unpause_after_long_pause_refreshes_deadline_and_waits_for_acks() {
        use dotaoss_proto::{ClientMsg, NavTarget, Order, Role, SeatKey, SlotId, Vec2};

        let opts = super::ServerOpts {
            mode: dotaoss_proto::TickMode::Lockstep,
            tick_rate: 30,
            idle_timeout: None,
            rules: dotaoss_proto::RulePreset::SoloMid,
            ack_timeout_ticks: 60, // 2 seconds
            ..crate::net::tests::realtime(5)
        };
        let secrets = draw_secrets(opts.seed, None).expect("secrets");
        let (tx, rx) = super::channel();
        let mut server = super::configured_server(super::ServerInit {
            opts,
            secrets,
            replay: super::ReplayWriter::disabled(),
            channels: (tx.clone(), rx),
            outside: super::Outside::default(),
            clock: super::Clock::Wall,
            admission_deadlines: super::AdmissionDeadlines::default(),
            cm_config: None,
            ad_config: None,
            hooks: super::TestHooks::default(),
        })
        .expect("configured server");
        let keys = [SeatKey([11; 32]), SeatKey([12; 32])];
        let ids = keys.map(|key| {
            let id = server.allocate_player_id().expect("player id");
            let conn = super::Connection::without_writer(id, &server.connection_terms());
            server.conns.push(conn);
            for msg in [
                ClientMsg::hello(Role::Bot, "bot", Some(key)),
                ClientMsg::Draft(dotaoss_proto::DraftAction::PickHero(HeroId::SHADOW_FIEND)),
                ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(true)),
            ] {
                let event = server.conn(id).expect("conn").test_input(msg);
                server.hear_in_lobby(event);
            }
            id
        });
        assert!(server.run_draft_clock(server.clock.now()));
        let super::Lobby::Match(mut game) = server.close_lobby() else {
            panic!("both seats are ready");
        };
        server.spawn_match(&mut game);
        let mut replay =
            super::ReplayWriter::buffered(None, false).expect("buffered replay writer");
        let (mut pace, mut inbox) = server.begin_match(&game, &mut replay);

        // Advance to tick 1 with neither seat having acknowledged tick 1 yet.
        server.advance_match_tick(&mut game, &mut inbox, &mut replay);
        assert_eq!(super::sim_tick(&game), 1);
        assert!(!server.all_acked(super::sim_tick(&game), &inbox.acks));

        // Simulate a 10-second pause (5x longer than ack_timeout = 2s) whose resume countdown has
        // just expired via deterministic host ticks.
        let now = pace.started + Duration::from_secs(10);
        let pause_started = pace.started;
        let start_pause = |g: &mut super::WorldMatch, ib: &mut super::Inbox| {
            g.debug_pause(SlotId::of::<0>()).expect("start debug pause");
            for _ in 0..dotaoss_world::PAUSE_MIN_TICKS {
                let _ = g.step();
            }
            g.submit(
                SlotId::of::<0>(),
                0,
                None,
                super::MatchCommand::Match(super::MatchAction::Unpause),
            )
            .expect("request unpause");
            ib.pause_clock = Some(super::PauseClock {
                started: pause_started,
                host_ticks_done: u64::from(dotaoss_world::PAUSE_MIN_TICKS),
            });
        };
        let mut check_game = game.clone();
        let mut check_inbox = super::Inbox::new(2);
        start_pause(&mut game, &mut inbox);
        start_pause(&mut check_game, &mut check_inbox);

        // Queue seat 0's post-unpause order + ack and seat 1's ack for tick 1, then leave + ack
        // tick 2 so `run_ticks` exits cleanly without waiting out an ack timeout.
        let move_order = Order::Move {
            target: NavTarget::Pos(Vec2::from_ints(500, 500)),
        };
        let send = |id, msg| {
            let event = server.conn(id).expect("conn").test_input(msg);
            tx.send(event).expect("queue net event");
        };
        send(
            ids[0],
            ClientMsg::Order {
                seq: 42,
                unit: None,
                order: move_order,
                seen: Some(Tick::new(1)),
                queue: dotaoss_proto::QueueMode::Now,
                layout: None,
            },
        );
        send(ids[0], ClientMsg::Ack { tick: Tick::new(1) });
        send(ids[1], ClientMsg::Ack { tick: Tick::new(1) });
        send(ids[0], ClientMsg::Match(MatchAction::Leave));
        send(ids[1], ClientMsg::Ack { tick: Tick::new(2) });

        // Verify the refreshed unpaused deadline adds a full `ack_timeout` past unpause time.
        let mut check_pace = super::Pace {
            started: pause_started,
            period: pace.period,
            ack_timeout: pace.ack_timeout,
            clock: super::Clock::Wall,
            now: Some(now),
        };
        let mut check_replay = super::ReplayWriter::disabled();
        assert!(!server.update_pause(
            &mut check_game,
            &mut check_inbox,
            &mut check_pace,
            &mut check_replay
        ));
        assert_eq!(
            server.gather_deadline(&check_game, &check_inbox, &check_pace, now),
            now + check_pace.ack_timeout,
            "lockstep deadline after unpause must be refreshed to unpause_time + ack_timeout"
        );

        // Drive the actual tick loop: advance pause past its resume countdown so `run_ticks`
        // enters right as unpause completes, then refreshes the lockstep deadline and applies
        // tick 1's queued order on tick 2.
        for _ in 0..dotaoss_proto::PAUSE_RESUME_TICKS {
            let _ = game.step();
        }
        assert!(game.pause().is_none(), "resume countdown completed");
        let _end = server.run_ticks(&mut game, &mut replay, &mut pace, &mut inbox);
        assert_eq!(inbox.acks.acked(SlotId::of::<0>()), 1);
        assert_eq!(inbox.acks.acked(SlotId::of::<1>()), 2);

        let (_stats, buffers) = replay.finish_buffered();
        let mut unpacked = dotaoss_replay::reader::UnpackedReplay::new(std::io::Cursor::new(
            buffers.expect("replay buffers").replay,
        ));
        let mut reader = dotaoss_proto::FrameReader::new();
        let mut chunk = vec![0u8; 64 * 1024];
        let mut tick2_order_applied = false;
        let mut join = dotaoss_replay::keyframes::JoinSkip::default();
        loop {
            while let Some(record) = reader
                .next_message::<dotaoss_proto::ReplayRecord>()
                .expect("valid replay record")
            {
                if !join.admits(&record) {
                    continue;
                }
                if let dotaoss_proto::ReplayRecord::Orders { tick, orders } = record
                    && tick == Tick::new(2)
                {
                    tick2_order_applied = orders.iter().any(|applied| {
                        applied.slot == SlotId::of::<0>()
                            && matches!(
                                &applied.order,
                                dotaoss_proto::RecordedOrder::Unit { order, .. } if *order == move_order
                            )
                    });
                }
            }
            let limit = chunk.len().min(reader.remaining_room());
            let read =
                std::io::Read::read(&mut unpacked, &mut chunk[..limit]).expect("unpack replay");
            if read == 0 {
                break;
            }
            reader.push(&chunk[..read]).expect("push");
        }
        assert!(
            tick2_order_applied,
            "unpausing after a pause longer than ack_timeout must wait on a refreshed lockstep deadline and apply tick 1's order on tick 2"
        );
    }

    #[test]
    fn panicking_match_aborts_with_internal_without_crashing_sibling_match() {
        use dotaoss_proto::{AbortReason, ClientMsg, Role, SeatKey, Team, TickMode};

        let make_host = |seed: u64| {
            let mut opts = crate::net::tests::realtime(5);
            opts.mode = TickMode::Realtime;
            opts.players = 2;
            opts.seed = Some(seed);
            opts.reserved = vec![
                crate::lobby::ReservedSeat {
                    key: SeatKey([seed as u8; 32]),
                    name: "r".to_owned(),
                    team: Team::Radiant,
                    kind: None,
                    version: crate::lobby::VersionSource::Client,
                },
                crate::lobby::ReservedSeat {
                    key: SeatKey([seed as u8 + 100; 32]),
                    name: "d".to_owned(),
                    team: Team::Dire,
                    kind: None,
                    version: crate::lobby::VersionSource::Client,
                },
            ];
            let mut host = super::MemoryHost::new(opts).expect("memory host");
            let mut peers = Vec::new();
            for key_byte in [seed as u8, seed as u8 + 100] {
                let peer = host.connect().expect("connect");
                let mut preamble = dotaoss_proto::encode_preamble(
                    dotaoss_proto::WIRE_PREAMBLE_MAGIC,
                    dotaoss_core::BUILD_ID,
                )
                .to_vec();
                preamble.extend(
                    dotaoss_proto::encode_frame_to_vec(&ClientMsg::hello(
                        Role::Player,
                        "p",
                        Some(SeatKey([key_byte; 32])),
                    ))
                    .expect("hello"),
                );
                preamble.extend(
                    dotaoss_proto::encode_frame_to_vec(&ClientMsg::Draft(DraftAction::PickHero(
                        HeroId::SHADOW_FIEND,
                    )))
                    .expect("pick"),
                );
                preamble.extend(
                    dotaoss_proto::encode_frame_to_vec(&ClientMsg::Draft(DraftAction::SetReady(
                        true,
                    )))
                    .expect("ready"),
                );
                let mut slice = preamble.as_slice();
                while !slice.is_empty() {
                    assert!(host.input(peer, &mut slice));
                }
                peers.push(peer);
            }
            // Start the match from lobby.
            assert!(
                host.advance(Duration::ZERO)
                    .expect("lobby advance")
                    .is_none()
            );
            (host, peers)
        };

        let (mut panicking, panic_peers) = make_host(1);
        let (mut sibling, sibling_peers) = make_host(2);
        panicking.inject_panic_at_tick(2);

        let tick_dt = Duration::from_millis(200);
        // Tick 1 succeeds on both matches.
        assert!(panicking.advance(tick_dt).expect("tick 1").is_none());
        assert_eq!(panicking.tick(), Some(1));
        assert!(sibling.advance(tick_dt).expect("sibling tick 1").is_none());
        assert_eq!(sibling.tick(), Some(1));

        // Tick 2 panics inside `panicking`: caught cleanly, aborted with AbortReason::Internal.
        let end = panicking
            .advance(tick_dt)
            .expect("panic must be caught, not propagated")
            .expect("panicking match terminates");
        assert!(
            matches!(
                end,
                super::MatchEnd::Aborted {
                    reason: AbortReason::Internal,
                    ..
                }
            ),
            "expected AbortReason::Internal, got {end:?}"
        );
        let mut saw_abort = false;
        while let Ok(Some(msg)) = panicking.recv(panic_peers[0]) {
            if matches!(
                msg,
                ServerMsg::MatchAborted {
                    reason: AbortReason::Internal,
                    ..
                }
            ) {
                saw_abort = true;
            }
        }
        assert!(
            saw_abort,
            "connected client must receive ServerMsg::MatchAborted(Internal)"
        );

        // Sibling match continues ticking completely undisturbed.
        for expected in 2..=5u32 {
            assert!(
                sibling.advance(tick_dt).expect("sibling tick").is_none(),
                "sibling match must keep running"
            );
            assert_eq!(sibling.tick(), Some(expected));
        }
        let mut saw_tick5 = false;
        while let Ok(Some(msg)) = sibling.recv(sibling_peers[0]) {
            if matches!(msg, ServerMsg::Tick(rec) if rec.tick == Tick::new(5)) {
                saw_tick5 = true;
            }
        }
        assert!(
            saw_tick5,
            "sibling match must publish tick 5 snapshot cleanly"
        );
    }

    #[test]
    fn receive_order_panic_aborts_only_affected_match_with_internal() {
        use dotaoss_proto::{
            AbortReason, ClientMsg, NavTarget, Order, Role, SeatKey, Team, TickMode,
        };

        let make_host = |seed: u64| {
            let mut opts = crate::net::tests::realtime(5);
            opts.mode = TickMode::Realtime;
            opts.players = 2;
            opts.seed = Some(seed);
            opts.reserved = vec![
                crate::lobby::ReservedSeat {
                    key: SeatKey([seed as u8; 32]),
                    name: "r".to_owned(),
                    team: Team::Radiant,
                    kind: None,
                    version: crate::lobby::VersionSource::Client,
                },
                crate::lobby::ReservedSeat {
                    key: SeatKey([seed as u8 + 100; 32]),
                    name: "d".to_owned(),
                    team: Team::Dire,
                    kind: None,
                    version: crate::lobby::VersionSource::Client,
                },
            ];
            let mut host = super::MemoryHost::new(opts).expect("memory host");
            let mut peers = Vec::new();
            for key_byte in [seed as u8, seed as u8 + 100] {
                let peer = host.connect().expect("connect");
                let mut preamble = dotaoss_proto::encode_preamble(
                    dotaoss_proto::WIRE_PREAMBLE_MAGIC,
                    dotaoss_core::BUILD_ID,
                )
                .to_vec();
                preamble.extend(
                    dotaoss_proto::encode_frame_to_vec(&ClientMsg::hello(
                        Role::Player,
                        "p",
                        Some(SeatKey([key_byte; 32])),
                    ))
                    .expect("hello"),
                );
                preamble.extend(
                    dotaoss_proto::encode_frame_to_vec(&ClientMsg::Draft(DraftAction::PickHero(
                        HeroId::SHADOW_FIEND,
                    )))
                    .expect("pick"),
                );
                preamble.extend(
                    dotaoss_proto::encode_frame_to_vec(&ClientMsg::Draft(DraftAction::SetReady(
                        true,
                    )))
                    .expect("ready"),
                );
                let mut slice = preamble.as_slice();
                while !slice.is_empty() {
                    assert!(host.input(peer, &mut slice));
                }
                peers.push(peer);
            }
            assert!(
                host.advance(Duration::ZERO)
                    .expect("lobby advance")
                    .is_none()
            );
            (host, peers)
        };

        // Case 1: MemoryHost live order-intake panic aborts only the affected match.
        let (mut panicking, panic_peers) = make_host(11);
        let (mut sibling, _sibling_peers) = make_host(12);
        let tick_dt = Duration::from_millis(200);
        assert!(panicking.advance(tick_dt).expect("tick 1").is_none());
        assert!(sibling.advance(tick_dt).expect("sibling tick 1").is_none());

        panicking.inject_panic_on_receive_order();
        let order_frame = dotaoss_proto::encode_frame_to_vec(&ClientMsg::Order {
            seq: 1,
            unit: None,
            order: Order::Move {
                target: NavTarget::Pos(dotaoss_proto::Vec2::ZERO),
            },
            seen: Some(Tick::new(1)),
            queue: dotaoss_proto::QueueMode::Now,
            layout: None,
        })
        .expect("order frame");
        let mut slice = order_frame.as_slice();
        assert!(
            !panicking.input(panic_peers[0], &mut slice),
            "panicking order intake must close the match cleanly without unwinding"
        );
        let end = panicking
            .advance(tick_dt)
            .expect("pending internal end")
            .expect("match ended");
        assert!(matches!(
            end,
            super::MatchEnd::Aborted {
                reason: AbortReason::Internal,
                report: None,
                ..
            }
        ));
        let mut saw_abort = false;
        while let Ok(Some(msg)) = panicking.recv(panic_peers[0]) {
            if matches!(
                msg,
                ServerMsg::MatchAborted {
                    reason: AbortReason::Internal,
                    stats: None,
                }
            ) {
                saw_abort = true;
            }
        }
        assert!(saw_abort, "client must receive MatchAborted(Internal)");
        assert!(sibling.advance(tick_dt).expect("sibling tick 2").is_none());
        assert_eq!(sibling.tick(), Some(2));

        // Case 2: Real Server::run_ticks -> gather_input -> match_event -> receive_order panic.
        let mut opts = crate::net::tests::realtime(5);
        opts.mode = TickMode::Lockstep;
        opts.players = 2;
        opts.seed = Some(13);
        opts.reserved = vec![
            crate::lobby::ReservedSeat {
                key: SeatKey([21; 32]),
                name: "r".to_owned(),
                team: Team::Radiant,
                kind: None,
                version: crate::lobby::VersionSource::Client,
            },
            crate::lobby::ReservedSeat {
                key: SeatKey([22; 32]),
                name: "d".to_owned(),
                team: Team::Dire,
                kind: None,
                version: crate::lobby::VersionSource::Client,
            },
        ];
        let secrets = draw_secrets(opts.seed, None).expect("secrets");
        let (tx, rx) = super::channel();
        let mut server = super::configured_server(super::ServerInit {
            opts,
            secrets,
            replay: super::ReplayWriter::disabled(),
            channels: (tx.clone(), rx),
            outside: super::Outside::default(),
            clock: super::Clock::Wall,
            admission_deadlines: super::AdmissionDeadlines::default(),
            cm_config: None,
            ad_config: None,
            hooks: super::TestHooks::default(),
        })
        .expect("configured server");
        let ids = [SeatKey([21; 32]), SeatKey([22; 32])].map(|key| {
            let id = server.allocate_player_id().expect("player id");
            let conn = super::Connection::without_writer(id, &server.connection_terms());
            server.conns.push(conn);
            for msg in [
                ClientMsg::hello(Role::Player, "p", Some(key)),
                ClientMsg::Draft(dotaoss_proto::DraftAction::PickHero(HeroId::SHADOW_FIEND)),
                ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(true)),
            ] {
                let event = server.conn(id).expect("conn").test_input(msg);
                server.hear_in_lobby(event);
            }
            id
        });
        assert!(server.run_draft_clock(server.clock.now()));
        let super::Lobby::Match(mut game) = server.close_lobby() else {
            panic!("both seats are ready");
        };
        server.spawn_match(&mut game);
        let mut replay =
            super::ReplayWriter::buffered(None, false).expect("buffered replay writer");
        let (mut pace, mut inbox) = server.begin_match(&game, &mut replay);
        server.panic_on_receive_order = true;
        let event = server
            .conn(ids[0])
            .expect("conn")
            .test_input(ClientMsg::Order {
                seq: 1,
                unit: None,
                order: Order::Move {
                    target: NavTarget::Pos(dotaoss_proto::Vec2::ZERO),
                },
                seen: Some(Tick::ZERO),
                queue: dotaoss_proto::QueueMode::Now,
                layout: None,
            });
        tx.send(event).expect("send order event");
        let end = server.run_ticks(&mut game, &mut replay, &mut pace, &mut inbox);
        assert!(matches!(
            end,
            super::MatchEnd::Aborted {
                reason: AbortReason::Internal,
                report: None,
                ..
            }
        ));
    }

    #[test]
    fn setup_panic_aborts_with_internal_and_leaves_no_orphan_replay_abort() {
        use dotaoss_proto::{AbortReason, ClientMsg, Role, SeatKey, Team, TickMode};

        // Case 1: MemoryHost setup panic returns MatchEnd::Aborted(Internal, None).
        let mut opts = crate::net::tests::realtime(5);
        opts.mode = TickMode::Realtime;
        opts.players = 2;
        opts.seed = Some(31);
        opts.reserved = vec![
            crate::lobby::ReservedSeat {
                key: SeatKey([31; 32]),
                name: "r".to_owned(),
                team: Team::Radiant,
                kind: None,
                version: crate::lobby::VersionSource::Client,
            },
            crate::lobby::ReservedSeat {
                key: SeatKey([32; 32]),
                name: "d".to_owned(),
                team: Team::Dire,
                kind: None,
                version: crate::lobby::VersionSource::Client,
            },
        ];
        let mut host = super::MemoryHost::new(opts.clone()).expect("memory host");
        host.inject_panic_on_setup();
        let mut peers = Vec::new();
        for key_byte in [31u8, 32u8] {
            let peer = host.connect().expect("connect");
            let mut preamble = dotaoss_proto::encode_preamble(
                dotaoss_proto::WIRE_PREAMBLE_MAGIC,
                dotaoss_core::BUILD_ID,
            )
            .to_vec();
            preamble.extend(
                dotaoss_proto::encode_frame_to_vec(&ClientMsg::hello(
                    Role::Player,
                    "p",
                    Some(SeatKey([key_byte; 32])),
                ))
                .expect("hello"),
            );
            preamble.extend(
                dotaoss_proto::encode_frame_to_vec(&ClientMsg::Draft(
                    dotaoss_proto::DraftAction::PickHero(HeroId::SHADOW_FIEND),
                ))
                .expect("pick"),
            );
            preamble.extend(
                dotaoss_proto::encode_frame_to_vec(&ClientMsg::Draft(
                    dotaoss_proto::DraftAction::SetReady(true),
                ))
                .expect("ready"),
            );
            let mut slice = preamble.as_slice();
            while !slice.is_empty() {
                assert!(host.input(peer, &mut slice));
            }
            peers.push(peer);
        }
        let end = host
            .advance(Duration::ZERO)
            .expect("setup panic must be caught")
            .expect("setup panic terminates match");
        assert!(matches!(
            end,
            super::MatchEnd::Aborted {
                reason: AbortReason::Internal,
                report: None,
                ..
            }
        ));
        let mut saw_abort = false;
        while let Ok(Some(msg)) = host.recv(peers[0]) {
            if matches!(
                msg,
                ServerMsg::MatchAborted {
                    reason: AbortReason::Internal,
                    stats: None,
                }
            ) {
                saw_abort = true;
            }
        }
        assert!(saw_abort, "peer must be told MatchAborted(Internal)");

        // Case 2: Real Server::match_phase setup panic writes NO MatchAborted to replay
        // because MatchStart was never written.
        let dir = std::env::temp_dir();
        let replay_path = dir.join(format!(
            "dotaoss-setup-panic-replay-{}.drp",
            std::process::id()
        ));
        let replay = super::ReplayWriter::open(Some(&replay_path), None, None, false)
            .expect("open replay file");
        let secrets = draw_secrets(opts.seed, None).expect("secrets");
        let (tx, rx) = super::channel();
        let mut server = super::configured_server(super::ServerInit {
            opts,
            secrets,
            replay,
            channels: (tx, rx),
            outside: super::Outside::default(),
            clock: super::Clock::Wall,
            admission_deadlines: super::AdmissionDeadlines::default(),
            cm_config: None,
            ad_config: None,
            hooks: super::TestHooks::default(),
        })
        .expect("configured server");
        for key in [SeatKey([31; 32]), SeatKey([32; 32])] {
            let id = server.allocate_player_id().expect("player id");
            let conn = super::Connection::without_writer(id, &server.connection_terms());
            server.conns.push(conn);
            for msg in [
                ClientMsg::hello(Role::Player, "p", Some(key)),
                ClientMsg::Draft(dotaoss_proto::DraftAction::PickHero(HeroId::SHADOW_FIEND)),
                ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(true)),
            ] {
                let event = server.conn(id).expect("conn").test_input(msg);
                server.hear_in_lobby(event);
            }
        }
        assert!(server.run_draft_clock(server.clock.now()));
        let super::Lobby::Match(game) = server.close_lobby() else {
            panic!("both seats ready");
        };
        server.panic_on_setup = true;
        let end = server.match_phase(*game).expect("setup panic caught");
        assert!(matches!(
            end,
            super::MatchEnd::Aborted {
                reason: AbortReason::Internal,
                report: None,
                ..
            }
        ));
        let bytes = std::fs::read(&replay_path).expect("read replay file");
        std::fs::remove_file(&replay_path).expect("remove temp replay");
        let mut unpacked = dotaoss_replay::reader::UnpackedReplay::new(std::io::Cursor::new(bytes));
        let mut reader = dotaoss_proto::FrameReader::new();
        let mut chunk = vec![0u8; 4096];
        let mut records = Vec::new();
        loop {
            while let Some(rec) = reader
                .next_message::<dotaoss_proto::ReplayRecord>()
                .expect("valid replay record")
            {
                records.push(rec);
            }
            let read = std::io::Read::read(&mut unpacked, &mut chunk).expect("read unpacked");
            if read == 0 {
                break;
            }
            reader.push(&chunk[..read]).expect("push");
        }
        assert!(
            !records.iter().any(|rec| matches!(
                rec,
                dotaoss_proto::ReplayRecord::Msg(
                    dotaoss_proto::ServerMsg::MatchAborted { .. }
                        | dotaoss_proto::ServerMsg::MatchStart { .. }
                )
            )),
            "setup panic before MatchStart must not emit orphan MatchAborted into replay, got {records:?}"
        );
    }

    #[test]
    fn client_version_rejects_invalid_bot_version_and_human_version() {
        use dotaoss_proto::{RejectReason, Role};

        let host = super::MemoryHost::new(crate::net::tests::realtime(5)).expect("memory host");
        for bad in ["", " v1", "v1 ", "v1\nline", "v1\u{200b}", "v1\0"] {
            assert_eq!(
                host.server.client_version(Role::Bot, Some(bad.into())),
                Err(RejectReason::BadVersion),
                "defense-in-depth client_version must reject malformed bot version {bad:?}"
            );
        }
        assert_eq!(
            host.server.client_version(Role::Player, Some("v1".into())),
            Err(RejectReason::VersionNotAllowed)
        );
        assert_eq!(
            host.server
                .client_version(Role::Bot, Some("v1 (clean)".into())),
            Ok(Some("v1 (clean)".into()))
        );
        assert_eq!(host.server.client_version(Role::Bot, None), Ok(None));
    }

    fn real_socket_opts(
        players: u8,
        reserved: Vec<crate::lobby::ReservedSeat>,
    ) -> super::ServerOpts {
        super::ServerOpts {
            pick_time: Duration::from_secs(dotaoss_core::rules::PICK_SECS),
            pick_penalty_time: Duration::from_secs(dotaoss_core::rules::PICK_PENALTY_SECS),
            tactical_time: Duration::ZERO,
            same_heroes: true,
            ability_draft: false,
            chat: crate::chat::ChatOpts::DEFAULT,
            mode: dotaoss_proto::TickMode::Lockstep,
            tick_rate: 30,
            players,
            replay: None,
            replay_max_bytes: None,
            meta: None,
            seed: Some(5),
            match_id: None,
            reserved,
            referee_key: None,
            start_after: None,
            max_connections: None,
            map: dotaoss_core::DOTA_ID,
            rules: dotaoss_proto::RulePreset::SoloMid,
            cheats: false,
            lobby_cheats: false,
            immortal_structures: false,
            immortal_heroes: false,
            neutral_items: false,
            objectives: None,
            runes: None,
            dummy_seat: false,
            seated_start: false,
            ack_timeout_ticks: 150,
            idle_timeout: None,
            order_delays: Vec::new(),
            messages_per_sec: crate::net::DEFAULT_MESSAGES_PER_SEC,
            max_spectators_per_seat: super::DEFAULT_SPECTATORS_PER_SEAT,
            spectators: crate::spectators::Spectators::Off,
            heroes: None,
            abandon_unjoined: false,
            empty_after: Some(Duration::ZERO),
        }
    }

    #[test]
    fn lobby_state_hides_enemy_unconfirmed_pick_over_real_socket() {
        use dotaoss_client_sdk::{Link, Transport, greet};
        use dotaoss_proto::{ClientMsg, DraftAction, HeroId, LobbySlot, Role, ServerMsg};

        fn wait_lobby(
            link: &mut Link,
            mut pred: impl FnMut(&[LobbySlot]) -> bool,
            label: &str,
        ) -> Vec<LobbySlot> {
            for _ in 0..80 {
                let Some(msg) = link.recv().expect("recv lobby") else {
                    panic!("{label}: link closed unexpectedly");
                };
                if let ServerMsg::LobbyState { slots, .. } = msg
                    && pred(&slots)
                {
                    return slots;
                }
            }
            panic!("{label}: timed out waiting for matching LobbyState");
        }

        let wait = Duration::from_secs(10);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let address = listener.local_addr().expect("local addr").to_string();
        let server =
            std::thread::spawn(move || super::run(listener, real_socket_opts(4, Vec::new())));

        let mut rad_a = Link::connect(&address, wait).expect("rad_a connect");
        let w_rad_a = greet(&mut rad_a, Role::Player, "rad-a", None).expect("rad_a welcome");
        let mut dire_a = Link::connect(&address, wait).expect("dire_a connect");
        let w_dire_a = greet(&mut dire_a, Role::Player, "dire-a", None).expect("dire_a welcome");
        let mut rad_b = Link::connect(&address, wait).expect("rad_b connect");
        let _w_rad_b = greet(&mut rad_b, Role::Player, "rad-b", None).expect("rad_b welcome");
        let mut dire_b = Link::connect(&address, wait).expect("dire_b connect");
        let _w_dire_b = greet(&mut dire_b, Role::Player, "dire-b", None).expect("dire_b welcome");

        let slot_rad_a = w_rad_a.slot.expect("rad_a slot");
        let slot_dire_a = w_dire_a.slot.expect("dire_a slot");

        // Radiant seat picks Sniper without readying; Dire seat picks Pudge without readying.
        rad_a
            .send(&ClientMsg::Draft(DraftAction::PickHero(HeroId::SNIPER)))
            .expect("rad pick");
        dire_a
            .send(&ClientMsg::Draft(DraftAction::PickHero(HeroId::PUDGE)))
            .expect("dire pick");

        // Radiant ally sees Radiant's unconfirmed Sniper, never Dire's unconfirmed Pudge.
        let rad_slots = wait_lobby(
            &mut rad_b,
            |slots| {
                slots
                    .iter()
                    .any(|r| r.slot == slot_rad_a && r.hero == Some(HeroId::SNIPER) && !r.ready)
            },
            "radiant ally sees unconfirmed sniper",
        );
        let dire_row_to_rad = rad_slots
            .iter()
            .find(|r| r.slot == slot_dire_a)
            .expect("dire row");
        assert_eq!(
            dire_row_to_rad.hero, None,
            "Radiant must not see Dire's unconfirmed pick"
        );

        // Dire ally sees Dire's unconfirmed Pudge, never Radiant's unconfirmed Sniper.
        let dire_slots = wait_lobby(
            &mut dire_b,
            |slots| {
                slots
                    .iter()
                    .any(|r| r.slot == slot_dire_a && r.hero == Some(HeroId::PUDGE) && !r.ready)
            },
            "dire ally sees unconfirmed pudge",
        );
        let rad_row_to_dire = dire_slots
            .iter()
            .find(|r| r.slot == slot_rad_a)
            .expect("rad row");
        assert_eq!(
            rad_row_to_dire.hero, None,
            "Dire must not see Radiant's unconfirmed Sniper before ready"
        );
        assert!(!rad_row_to_dire.ready);

        // Once Radiant readies (locks), Dire sees Sniper with ready=true.
        rad_a
            .send(&ClientMsg::Draft(DraftAction::SetReady(true)))
            .expect("rad ready");
        let dire_after_lock = wait_lobby(
            &mut dire_b,
            |slots| slots.iter().any(|r| r.slot == slot_rad_a && r.ready),
            "dire sees locked sniper",
        );
        let locked_row = dire_after_lock
            .iter()
            .find(|r| r.slot == slot_rad_a)
            .expect("rad row after lock");
        assert_eq!(locked_row.hero, Some(HeroId::SNIPER));
        assert!(locked_row.ready);

        drop((rad_a, rad_b, dire_a, dire_b));
        assert!(server.join().is_ok(), "server thread panicked");
    }

    #[test]
    fn workshop_castability_requires_host_reserved_bot_seat_over_real_socket() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

        use dotaoss_bot_sdk::play_seat;
        use dotaoss_client_sdk::{IssuedOrder, Link, Transport};
        use dotaoss_proto::{
            AbilitySlot, AttackTarget, ClientMsg, HeroId, Order, Role, SeatKey, ServerMsg, Team,
            WorkshopCastabilityView,
        };
        use dotaoss_wire::{ClientConfig, Greeting};

        use crate::lobby::{ReservedSeat, VersionSource};

        #[derive(Default)]
        struct Observed {
            castability_msgs: AtomicU32,
            ticks: AtomicU32,
            in_sight: AtomicU32,
            done: AtomicBool,
        }

        struct WatchLink {
            link: Link,
            obs: Arc<Observed>,
            asks: bool,
            pending: Option<WorkshopCastabilityView>,
        }

        impl Transport for WatchLink {
            fn recv(&mut self) -> std::io::Result<Option<ServerMsg>> {
                if self.obs.done.load(Relaxed) {
                    return Err(std::io::Error::other("done"));
                }
                let msg = self.link.recv()?;
                match &msg {
                    Some(ServerMsg::WorkshopCastability(view)) => self.pending = Some(view.clone()),
                    Some(ServerMsg::Tick(record)) => {
                        let ticks = self.obs.ticks.fetch_add(1, Relaxed);
                        if let Some(cast) = self.pending.take()
                            && self.asks
                        {
                            for (id, ready) in &cast.units {
                                if record
                                    .view
                                    .unit(*id)
                                    .is_some_and(|u| u.hero.is_some() && ready.abilities != 0)
                                {
                                    self.obs.castability_msgs.fetch_add(1, Relaxed);
                                    self.obs.done.store(true, Relaxed);
                                }
                            }
                        }
                        let sees_enemy = record
                            .view
                            .units
                            .iter()
                            .any(|u| u.hero.is_some() && u.team != record.team);
                        if (self.asks
                            && sees_enemy
                            && self.obs.in_sight.fetch_add(1, Relaxed) >= 40)
                            || ticks > 6_000
                        {
                            self.obs.done.store(true, Relaxed);
                        }
                    }
                    _ => {}
                }
                Ok(msg)
            }
            fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
                self.link.send(msg)
            }
        }

        let wait = Duration::from_secs(20);
        let run_case = |reserved: Option<Option<Role>>, says: Role| -> Result<(u32, u32), String> {
            let keyed = reserved.is_some();
            let seats = reserved.map_or_else(Vec::new, |kind| {
                vec![
                    ReservedSeat {
                        version: VersionSource::Client,
                        key: SeatKey([1; 32]),
                        name: "one".into(),
                        team: Team::Radiant,
                        kind: None,
                    },
                    ReservedSeat {
                        version: VersionSource::Client,
                        key: SeatKey([2; 32]),
                        name: "two".into(),
                        team: Team::Dire,
                        kind,
                    },
                ]
            });
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
            let address = listener.local_addr().expect("local addr").to_string();
            let server =
                std::thread::spawn(move || super::run(listener, real_socket_opts(2, seats)));

            let obs = Arc::new(Observed::default());
            let join_seat = |role: Role, name: &str, key: Option<SeatKey>, asks: bool| {
                let mut link = Link::connect(&address, wait).map_err(|e| e.to_string())?;
                let greeting = Greeting {
                    role,
                    name: name.into(),
                    key,
                    agent: None,
                };
                let seated = ClientConfig {
                    build_id: dotaoss_core::BUILD_ID,
                }
                .join(&mut link, greeting, HeroId::SHADOW_FIEND)
                .map_err(|e| format!("{e:?}"))?;
                let mut watch = WatchLink {
                    link,
                    obs: Arc::clone(&obs),
                    asks,
                    pending: None,
                };
                Ok::<_, String>(std::thread::spawn(move || {
                    let _finished = play_seat(&mut watch, seated, &mut (), |session| {
                        let enemy = dotaoss_core::fountain_pos(session.map(), session.enemy());
                        [
                            IssuedOrder::hero(Order::Learn {
                                slot: AbilitySlot::of::<0>(),
                            }),
                            IssuedOrder::hero(Order::Attack {
                                target: AttackTarget::Pos(enemy),
                            }),
                        ]
                    })
                    .is_ok();
                }))
            };

            let key = |k: u8| keyed.then_some(SeatKey([k; 32]));
            let other = join_seat(Role::Player, "one", key(1), false).expect("other seat joins");
            match join_seat(says, "two", key(2), true) {
                Ok(player) => {
                    player.join().expect("player thread");
                    other.join().expect("other thread");
                    assert!(server.join().is_ok(), "server thread panicked");
                    Ok((
                        obs.castability_msgs.load(Relaxed),
                        obs.in_sight.load(Relaxed),
                    ))
                }
                Err(err) => {
                    obs.done.store(true, Relaxed);
                    drop((other, server));
                    Err(err)
                }
            }
        };

        // 1. Open seat, self-declared Bot -> zero castability messages.
        let (msgs, seen) = run_case(None, Role::Bot).expect("open bot joins");
        assert!(seen >= 40, "enemy hero must stand in sight (got {seen})");
        assert_eq!(
            msgs, 0,
            "open seat claiming Role::Bot must receive no castability"
        );

        // 2. Open seat, Player -> zero castability messages.
        let (msgs, seen) = run_case(None, Role::Player).expect("open player joins");
        assert!(seen >= 40, "enemy hero must stand in sight (got {seen})");
        assert_eq!(
            msgs, 0,
            "open seat claiming Role::Player must receive no castability"
        );

        // 3. Reserved without kind, self-declared Bot -> zero castability messages.
        let (msgs, seen) = run_case(Some(None), Role::Bot).expect("untyped reserved bot joins");
        assert!(seen >= 40, "enemy hero must stand in sight (got {seen})");
        assert_eq!(
            msgs, 0,
            "reserved seat without explicit Role::Bot kind must receive no castability"
        );

        // 4. Reserved as Role::Bot, says Bot -> receives castability messages.
        let (msgs, _) = run_case(Some(Some(Role::Bot)), Role::Bot).expect("reserved bot joins");
        assert!(
            msgs > 0,
            "seat explicitly reserved as Role::Bot must receive WorkshopCastability"
        );

        // 5. Reserved as Role::Player, says Bot -> refused.
        assert!(
            run_case(Some(Some(Role::Player)), Role::Bot).is_err(),
            "seat reserved as Role::Player must refuse Role::Bot"
        );
    }
}

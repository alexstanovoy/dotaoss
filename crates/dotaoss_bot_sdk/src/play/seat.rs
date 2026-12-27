//! A single seat's whole match in one call: [`play_seat`] drives a seat from
//! the lobby to the end and asks the caller for its orders once per tick.

use core::convert::Infallible;
use core::fmt;

use dotaoss_client_sdk::{
    IngestError, Ingested, IssueError, IssuedOrder, Observer, Seat, Seated, SessionError,
    SessionOptions, SubmitError, Transport,
};
use dotaoss_proto::{ClientMsg, MatchAction, ServerMsg, SlotId, Team};

use crate::BotSession;

/// How a match ended for the seat that played it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub slot: SlotId,
    pub team: Team,
    /// The side that won; [`Team::Neutral`] for a draw.
    pub winner: Team,
    /// The last tick the seat was shown.
    pub ticks: u32,
    /// Orders refused by client admission or the server (orders dropped on
    /// `TooManyPending` end the turn without being counted here).
    pub rejections: u32,
    /// Orders for the hero that were not sent because the hero was dead on
    /// the tick they were decided: the server refuses every one of them.
    /// Courier orders go out whatever the hero's state.
    pub unsent_while_dead: u32,
}

/// Why a match could not be played to its end.
#[derive(Debug)]
pub enum PlayError<E = Infallible> {
    /// The connection failed.
    Io(std::io::Error),
    /// The server's stream broke the rules of a match.
    Session(SessionError),
    /// The observer refused what it was shown.
    Observer(E),
    /// The server closed the connection before the match ended.
    Closed,
    /// The service that runs the server ended the match before it was played out: nobody won.
    Aborted(dotaoss_proto::AbortReason),
}

impl<E: fmt::Display> fmt::Display for PlayError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "connection to the server failed: {error}"),
            Self::Session(error) => write!(f, "session protocol error ({error})"),
            Self::Observer(error) => write!(f, "{error}"),
            Self::Closed => f.write_str("the server closed the connection before the match ended"),
            Self::Aborted(reason) => write!(f, "the match was ended before its end: {reason:?}"),
        }
    }
}

impl<E: fmt::Debug + fmt::Display> std::error::Error for PlayError<E> {}

impl<E> From<std::io::Error> for PlayError<E> {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl<E> From<SessionError> for PlayError<E> {
    fn from(error: SessionError) -> Self {
        Self::Session(error)
    }
}

impl<E> From<IngestError<E>> for PlayError<E> {
    fn from(error: IngestError<E>) -> Self {
        match error {
            IngestError::Session(error) => Self::Session(error),
            IngestError::Observer(error) => Self::Observer(error),
        }
    }
}

/// Plays a joined seat to the end of its match.
pub fn play_seat<T, O, D, I>(
    transport: &mut T,
    seated: Seated,
    observer: &mut O,
    mut decide: D,
) -> Result<Outcome, PlayError<O::Error>>
where
    T: Transport,
    O: Observer,
    D: FnMut(&BotSession) -> I,
    I: IntoIterator<Item = IssuedOrder>,
{
    let mut stream = TurnStream::new(seated);
    loop {
        if let Some(outcome) =
            stream.receive(transport, observer, PauseResponse::Resume, |_| Ok(()))?
        {
            return Ok(outcome);
        }
        let Some(session) = stream.session_mut() else {
            return Err(PlayError::Session(SessionError::Stream(
                "tick arrived before MatchStart",
            )));
        };
        let mut counts = IssueCounts::default();
        let turn_result = take_turn(transport, session, &mut decide, &mut counts);
        stream.withheld(counts.unsent);
        stream.refused(counts.refused);
        match turn_result {
            Ok(()) => {}
            Err(PlayError::Io(err)) if super::is_peer_closed(&err) => {
                for _ in 0..super::MAX_DRAIN_TICKS {
                    match stream.receive(transport, observer, PauseResponse::Wait, |_| Ok(())) {
                        Ok(Some(outcome)) => return Ok(outcome),
                        Ok(None) => continue,
                        Err(PlayError::Aborted(reason)) => return Err(PlayError::Aborted(reason)),
                        Err(PlayError::Observer(obs_err)) => {
                            return Err(PlayError::Observer(obs_err));
                        }
                        Err(_) => return Err(PlayError::Io(err)),
                    }
                }
                return Err(PlayError::Io(err));
            }
            Err(err) => return Err(err),
        }
    }
}

/// A single client resumes a paused game when allowed. A team host can leave the
/// decision to the lobby.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseResponse {
    Wait,
    Resume,
}

/// The part of a joined connection that folds messages up to a complete turn.
/// Both single-seat clients and coordinated teams use the same receive path.
pub struct TurnStream {
    seat: Box<Seat<BotSession>>,
    match_id: Option<u64>,
    rejections: u32,
    unsent: u32,
}

impl TurnStream {
    pub fn new(seated: Seated) -> Self {
        Self {
            seat: Box::new(Seat::for_session(seated, SessionOptions::default())),
            match_id: None,
            rejections: 0,
            unsent: 0,
        }
    }

    pub fn session(&self) -> Option<&BotSession> {
        self.seat.session()
    }

    pub fn session_mut(&mut self) -> Option<&mut BotSession> {
        self.seat.session_mut()
    }

    pub fn match_id(&self) -> Option<u64> {
        self.match_id
    }

    pub fn withheld(&mut self, count: u32) {
        self.unsent = self.unsent.saturating_add(count);
    }

    pub fn refused(&mut self, count: u32) {
        self.rejections = self.rejections.saturating_add(count);
    }

    /// Stop at a decision boundary or the final outcome. A recorder receives the
    /// same filtered stream, starting at MatchStart.
    pub fn receive<O: Observer>(
        &mut self,
        transport: &mut impl Transport,
        observer: &mut O,
        pause: PauseResponse,
        mut record: impl FnMut(&ServerMsg) -> std::io::Result<()>,
    ) -> Result<Option<Outcome>, PlayError<O::Error>> {
        for _ in 0..65536 {
            let msg = transport.recv()?.ok_or(PlayError::Closed)?;
            if let ServerMsg::MatchStart { info } = &msg {
                if self.match_id.is_some_and(|id| id != info.match_id) {
                    return Err(PlayError::Session(SessionError::Stream(
                        "changed match on a joined seat",
                    )));
                }
                self.match_id = Some(info.match_id);
            }
            if self.match_id.is_some() {
                record(&msg)?;
            }
            match self.seat.ingest(msg, observer)? {
                Ingested::Tick { .. } => {
                    if let Some(state) = self
                        .seat
                        .session()
                        .and_then(|session| session.current())
                        .and_then(|view| view.pause)
                        && should_unpause(pause, state)
                    {
                        transport.send(&ClientMsg::Match(MatchAction::Unpause))?;
                    }
                    return Ok(None);
                }
                Ingested::Paused {
                    pause: Some(state), ..
                } if should_unpause(pause, state) => {
                    transport.send(&ClientMsg::Match(MatchAction::Unpause))?;
                }
                Ingested::Rejected { .. } => self.rejections = self.rejections.saturating_add(1),
                Ingested::Resumed { resend } => {
                    for order in resend {
                        transport.send(&order.message())?;
                    }
                }
                Ingested::Passed(message) => {
                    if matches!(*message, ServerMsg::Ping) {
                        transport.send(&ClientMsg::Pong)?;
                    }
                }
                Ingested::Aborted { reason, .. } => return Err(PlayError::Aborted(reason)),
                Ingested::Over { winner, .. } => {
                    let Some(session) = self.seat.session() else {
                        return Err(PlayError::Session(SessionError::Stream(
                            "MatchOver arrived before MatchStart",
                        )));
                    };
                    let Some(slot) = session.slot() else {
                        return Err(PlayError::Session(SessionError::Stream(
                            "joined match has no seat slot",
                        )));
                    };
                    return Ok(Some(Outcome {
                        slot,
                        team: session.team(),
                        winner,
                        ticks: session.current().map_or(0, |view| view.tick.index()),
                        rejections: self.rejections,
                        unsent_while_dead: self.unsent,
                    }));
                }
                _ => {}
            }
        }
        Err(PlayError::Io(std::io::Error::other(
            "server sent too many messages without a complete tick",
        )))
    }
}

#[derive(Default)]
pub(super) struct IssueCounts {
    pub sent: u64,
    pub unsent: u32,
    pub refused: u32,
}

/// Filters `orders` through [`crate::orders::delivery`], issues admitted ones over `transport`,
/// counts held-back dead-hero orders and local refusals into `counts`, and stops the batch on
/// `TooManyPending`.
pub(super) fn issue_orders<E>(
    transport: &mut impl Transport,
    session: &mut BotSession,
    orders: impl IntoIterator<Item = IssuedOrder>,
    counts: &mut IssueCounts,
    map_issue: impl Fn(IssueError) -> E,
    map_io: impl Fn(std::io::Error) -> E,
) -> Result<(), E> {
    for order in orders {
        match crate::orders::delivery(session, order.clone()) {
            crate::orders::Delivery::Send => {}
            crate::orders::Delivery::Bodiless => {
                counts.unsent = counts.unsent.saturating_add(1);
                continue;
            }
            crate::orders::Delivery::Repeat => continue,
        }
        let mut seat = session.seated().map_err(&map_issue)?;
        let seen = seat.latest();
        match seat.issue(order, seen, |outgoing| {
            transport.send(&outgoing.clone().message())
        }) {
            Ok(_) => counts.sent += 1,
            Err(SubmitError::Issue(IssueError::Refused(_))) => {
                counts.refused = counts.refused.saturating_add(1);
            }
            Err(SubmitError::Issue(IssueError::TooManyPending)) => break,
            Err(SubmitError::Enqueue(err)) => return Err(map_io(err)),
            Err(SubmitError::Issue(err)) => return Err(map_issue(err)),
        }
    }
    Ok(())
}

fn should_unpause(pause: PauseResponse, state: dotaoss_proto::PauseView) -> bool {
    pause == PauseResponse::Resume
        && state.paused_by.is_some()
        && state.unpause_lock.is_zero()
        && state.resume_countdown.is_zero()
}

/// Sends what the bot decided on the tick, then the acknowledgement, recording
/// counts into `counts` even if sending fails partway through.
fn take_turn<E, I: IntoIterator<Item = IssuedOrder>>(
    transport: &mut impl Transport,
    session: &mut BotSession,
    decide: &mut impl FnMut(&BotSession) -> I,
    counts: &mut IssueCounts,
) -> Result<(), PlayError<E>> {
    let orders = decide(session);
    issue_orders(
        transport,
        session,
        orders,
        counts,
        issue_to_play_error,
        PlayError::Io,
    )?;
    if let Some(tick) = session.end_turn() {
        transport.send(&ClientMsg::Ack { tick })?;
    }
    Ok(())
}

fn issue_to_play_error<E>(error: IssueError) -> PlayError<E> {
    match error {
        IssueError::NoBaseline => PlayError::Session(SessionError::NoSnapshot),
        IssueError::SeqExhausted => PlayError::Session(SessionError::SequenceExhausted),
        IssueError::NotSeated => PlayError::Session(SessionError::Stream(
            "cannot issue orders without an assigned seat",
        )),
        IssueError::Ended => PlayError::Session(SessionError::Stream(
            "cannot issue orders after the match ended",
        )),
        IssueError::FutureSeen { .. } => PlayError::Session(SessionError::Stream(
            "order seen tick is ahead of latest snapshot",
        )),
        IssueError::StaleSeen { .. } => {
            PlayError::Session(SessionError::Stream("order seen tick lags latest snapshot"))
        }
        IssueError::TooManyPending => PlayError::Session(SessionError::Stream(
            "too many unconfirmed orders in flight",
        )),
        IssueError::Refused(reason) => PlayError::Session(SessionError::Refused(reason)),
    }
}

/// Connects, takes a seat with `hero`, and plays the match to its end.
#[cfg(not(target_arch = "wasm32"))]
pub fn play_link<I: IntoIterator<Item = IssuedOrder>>(
    address: &str,
    name: &str,
    hero: dotaoss_proto::HeroId,
    decide: impl FnMut(&BotSession) -> I,
) -> Result<Outcome, PlayError> {
    play_at(
        dotaoss_client_sdk::Endpoint::parse(address)?,
        name,
        hero,
        decide,
    )
}

/// Connects to `endpoint` and plays, as [`play_link`] does.
#[cfg(not(target_arch = "wasm32"))]
pub fn play_at<I: IntoIterator<Item = IssuedOrder>>(
    endpoint: dotaoss_client_sdk::Endpoint,
    name: &str,
    hero: dotaoss_proto::HeroId,
    decide: impl FnMut(&BotSession) -> I,
) -> Result<Outcome, PlayError> {
    let (mut link, seated) = dotaoss_client_sdk::Link::join_at(
        endpoint,
        name,
        hero,
        None,
        dotaoss_client_sdk::DEFAULT_IO_TIMEOUT,
        dotaoss_client_sdk::Redial::DEFAULT,
    )?;
    play_seat(&mut link, seated, &mut (), decide)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use dotaoss_proto::{
        ClientMsg, MatchAction, MatchStats, PauseView, PlayerId, ServerMsg, SlotId, Team, Tick,
        TickMode, Ticks, Vec2,
    };

    use super::*;

    struct ScriptedTransport {
        inbound: VecDeque<ServerMsg>,
        outbound: Vec<ClientMsg>,
    }

    impl Transport for ScriptedTransport {
        fn recv(&mut self) -> std::io::Result<Option<ServerMsg>> {
            Ok(self.inbound.pop_front())
        }

        fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
            self.outbound.push(msg.clone());
            Ok(())
        }
    }

    #[test]
    fn play_automatically_sends_unpause_when_paused_without_lock_or_countdown() {
        use crate::session::tests::{side_record, test_match_info, unit_row, view_at};
        use dotaoss_proto::UnitKind;

        let info = test_match_info();
        let hero_id = info.picks[0].hero;
        let mut hero = unit_row(1, UnitKind::Hero, 600);
        hero.owner = Some(SlotId::of::<0>());
        let base = view_at(0, vec![hero]);
        let with_pause = |pause: PauseView| {
            let mut view = base.clone();
            view.pause = Some(pause);
            ServerMsg::Tick(Box::new(side_record(view)))
        };
        let mut transport = ScriptedTransport {
            inbound: VecDeque::from([
                ServerMsg::MatchStart {
                    info: Box::new(info),
                },
                ServerMsg::Tick(Box::new(side_record(base.clone()))),
                with_pause(PauseView {
                    paused_by: Some(SlotId::of::<0>()),
                    resume_countdown: Ticks::ZERO,
                    unpause_lock: Ticks::new(900),
                }),
                with_pause(PauseView {
                    paused_by: Some(SlotId::of::<0>()),
                    resume_countdown: Ticks::ZERO,
                    unpause_lock: Ticks::ZERO,
                }),
                with_pause(PauseView {
                    paused_by: Some(SlotId::of::<0>()),
                    resume_countdown: Ticks::new(90),
                    unpause_lock: Ticks::ZERO,
                }),
                ServerMsg::MatchOver {
                    winner: Team::Radiant,
                    stats: MatchStats {
                        duration: Ticks::ZERO,
                        leaves: Vec::new(),
                        slots: Vec::new(),
                    },
                },
            ]),
            outbound: Vec::new(),
        };
        let seated = Seated {
            player: PlayerId(1),
            slot: SlotId::of::<0>(),
            tick_rate: 30,
            mode: TickMode::Lockstep,
            hero: Some(hero_id),
            rejoin: None,
        };
        let outcome =
            play_seat(&mut transport, seated, &mut (), |_| std::iter::empty()).expect("played");
        assert_eq!(outcome.winner, Team::Radiant);
        assert_eq!(
            transport.outbound,
            vec![
                ClientMsg::Ack { tick: Tick::ZERO },
                ClientMsg::Match(MatchAction::Unpause),
            ],
            "play must send Unpause once when unlocked and no countdown is active"
        );
    }

    #[test]
    fn play_survives_locally_refused_order_and_continues_to_match_over() {
        use crate::session::tests::{side_record, test_match_info, unit_row, view_at};
        use dotaoss_proto::{ItemSlot, Order, Target, UnitKind};

        let mut hero = unit_row(1, UnitKind::Hero, 600);
        hero.owner = Some(SlotId::of::<0>());
        let mut view = view_at(1, vec![hero]);
        view.viewer = Some(Team::Radiant);
        view.players[0].unit = Some(view.units[0].id);

        let info = test_match_info();
        let hero_id = info.picks[0].hero;
        let mut transport = ScriptedTransport {
            inbound: VecDeque::from([
                ServerMsg::MatchStart {
                    info: Box::new(info),
                },
                ServerMsg::Tick(Box::new(side_record(view))),
                ServerMsg::MatchOver {
                    winner: Team::Radiant,
                    stats: MatchStats {
                        duration: Ticks::new(1),
                        leaves: Vec::new(),
                        slots: Vec::new(),
                    },
                },
            ]),
            outbound: Vec::new(),
        };
        let seated = Seated {
            player: PlayerId(1),
            slot: SlotId::of::<0>(),
            tick_rate: 30,
            mode: TickMode::Lockstep,
            hero: Some(hero_id),
            rejoin: None,
        };
        let illegal = IssuedOrder::hero(Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::None,
        });
        let legal = IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::None,
        });
        let outcome = play_seat(&mut transport, seated, &mut (), |_| {
            [illegal.clone(), legal.clone()]
        })
        .expect("refused order must not abort play");
        assert_eq!(outcome.winner, Team::Radiant);
        assert_eq!(outcome.rejections, 1);
        assert_eq!(
            transport
                .outbound
                .iter()
                .filter(|msg| matches!(msg, ClientMsg::Order { .. }))
                .count(),
            1,
            "only the legal order should reach the wire"
        );
        assert!(matches!(
            transport.outbound.last(),
            Some(ClientMsg::Ack { tick }) if *tick == Tick::new(1)
        ));
    }

    #[test]
    fn play_stops_turn_on_too_many_pending_and_maps_issue_errors_to_session() {
        use crate::session::tests::{side_record, test_match_info, unit_row, view_at};
        use dotaoss_proto::{Fixed, Order, UnitKind};

        let mut hero = unit_row(1, UnitKind::Hero, 600);
        hero.owner = Some(SlotId::of::<0>());
        let mut view = view_at(1, vec![hero]);
        view.viewer = Some(Team::Radiant);
        view.players[0].unit = Some(view.units[0].id);

        let info = test_match_info();
        let hero_id = info.picks[0].hero;
        let mut transport = ScriptedTransport {
            inbound: VecDeque::from([
                ServerMsg::MatchStart {
                    info: Box::new(info),
                },
                ServerMsg::Tick(Box::new(side_record(view))),
                ServerMsg::MatchOver {
                    winner: Team::Radiant,
                    stats: MatchStats {
                        duration: Ticks::new(1),
                        leaves: Vec::new(),
                        slots: Vec::new(),
                    },
                },
            ]),
            outbound: Vec::new(),
        };
        let seated = Seated {
            player: PlayerId(1),
            slot: SlotId::of::<0>(),
            tick_rate: 30,
            mode: TickMode::Lockstep,
            hero: Some(hero_id),
            rejoin: None,
        };
        let pending_cap = (dotaoss_proto::MAX_ORDER_DELAY_TICKS as usize + 1)
            * dotaoss_proto::MAX_ORDERS_PER_TICK;
        let burst: Vec<IssuedOrder> = (0..(pending_cap + 4))
            .map(|i| {
                IssuedOrder::hero(Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(Vec2 {
                        x: Fixed::from_int(i as i32 + 1),
                        y: Fixed::from_int(1),
                    }),
                })
            })
            .collect();
        let outcome = play_seat(&mut transport, seated, &mut (), |_| burst.clone())
            .expect("TooManyPending must end the turn cleanly, not abort the match");
        assert_eq!(outcome.winner, Team::Radiant);
        let sent = transport
            .outbound
            .iter()
            .filter(|msg| matches!(msg, ClientMsg::Order { .. }))
            .count();
        assert_eq!(sent, pending_cap);
        assert!(matches!(
            issue_to_play_error::<Infallible>(IssueError::NotSeated),
            PlayError::Session(_)
        ));
    }

    #[test]
    fn bot_joining_settled_pause_unpauses_on_initial_tick() {
        use crate::session::tests::{side_record, test_match_info, unit_row, view_at};
        use dotaoss_proto::{PauseView, UnitKind};

        let mut hero = unit_row(1, UnitKind::Hero, 600);
        hero.owner = Some(SlotId::of::<0>());
        let mut view = view_at(10, vec![hero]);
        view.viewer = Some(Team::Radiant);
        view.players[0].unit = Some(view.units[0].id);
        view.pause = Some(PauseView {
            paused_by: Some(SlotId::of::<0>()),
            resume_countdown: Ticks::ZERO,
            unpause_lock: Ticks::ZERO,
        });

        let info = test_match_info();
        let hero_id = info.picks[0].hero;
        let mut transport = ScriptedTransport {
            inbound: VecDeque::from([
                ServerMsg::MatchStart {
                    info: Box::new(info),
                },
                ServerMsg::Tick(Box::new(side_record(view))),
                ServerMsg::MatchOver {
                    winner: Team::Radiant,
                    stats: MatchStats {
                        duration: Ticks::new(10),
                        leaves: Vec::new(),
                        slots: Vec::new(),
                    },
                },
            ]),
            outbound: Vec::new(),
        };
        let seated = Seated {
            player: PlayerId(1),
            slot: SlotId::of::<0>(),
            tick_rate: 30,
            mode: TickMode::Lockstep,
            hero: Some(hero_id),
            rejoin: None,
        };
        let outcome = play_seat(&mut transport, seated, &mut (), |_| [])
            .expect("bot must survive settled pause on join");
        assert_eq!(outcome.winner, Team::Radiant);
        assert!(
            transport
                .outbound
                .contains(&ClientMsg::Match(MatchAction::Unpause)),
            "bot joining an already-settled pause must send Unpause, sent: {:?}",
            transport.outbound
        );
    }

    #[test]
    fn play_seat_drains_buffered_ticks_and_handles_abort_eof_and_read_error() {
        use crate::session::tests::{side_record, test_match_info, unit_row, view_at};
        use dotaoss_proto::{AbortReason, UnitKind};

        struct FaultSendTransport {
            inbound: VecDeque<std::io::Result<Option<ServerMsg>>>,
            send_error: std::io::ErrorKind,
        }
        impl Transport for FaultSendTransport {
            fn recv(&mut self) -> std::io::Result<Option<ServerMsg>> {
                self.inbound.pop_front().unwrap_or(Ok(None))
            }
            fn send(&mut self, _: &ClientMsg) -> std::io::Result<()> {
                Err(std::io::Error::new(
                    self.send_error,
                    "server closed after sending end frame",
                ))
            }
        }

        let make_view = |tick: u32| {
            let mut hero = unit_row(1, UnitKind::Hero, 600);
            hero.owner = Some(SlotId::of::<0>());
            let mut view = view_at(tick, vec![hero]);
            view.viewer = Some(Team::Radiant);
            view.players[0].unit = Some(view.units[0].id);
            ServerMsg::Tick(Box::new(side_record(view)))
        };
        let make_seated = || {
            let info = test_match_info();
            let hero_id = info.picks[0].hero;
            (
                info,
                Seated {
                    player: PlayerId(1),
                    slot: SlotId::of::<0>(),
                    tick_rate: 30,
                    mode: TickMode::Lockstep,
                    hero: Some(hero_id),
                    rejoin: None,
                },
            )
        };

        // Case 1: [Tick 10, Tick 11, MatchOver] (realtime 1-tick lag) -> loops past Tick 11 to MatchOver.
        let (info, seated) = make_seated();
        let mut transport = FaultSendTransport {
            inbound: VecDeque::from([
                Ok(Some(ServerMsg::MatchStart {
                    info: Box::new(info),
                })),
                Ok(Some(make_view(10))),
                Ok(Some(make_view(11))),
                Ok(Some(ServerMsg::MatchOver {
                    winner: Team::Radiant,
                    stats: MatchStats {
                        duration: Ticks::new(11),
                        leaves: Vec::new(),
                        slots: Vec::new(),
                    },
                })),
            ]),
            send_error: std::io::ErrorKind::BrokenPipe,
        };
        let outcome = play_seat(&mut transport, seated, &mut (), |_| [])
            .expect("buffered [Tick, MatchOver] must drain cleanly");
        assert_eq!(outcome.winner, Team::Radiant);
        assert_eq!(outcome.ticks, 11);

        // Case 2: ConnectionAborted + buffered MatchAborted -> returns PlayError::Aborted.
        let (info, seated) = make_seated();
        let mut transport = FaultSendTransport {
            inbound: VecDeque::from([
                Ok(Some(ServerMsg::MatchStart {
                    info: Box::new(info),
                })),
                Ok(Some(make_view(10))),
                Ok(Some(ServerMsg::MatchAborted {
                    reason: AbortReason::TimeLimit,
                    stats: None,
                })),
            ]),
            send_error: std::io::ErrorKind::ConnectionAborted,
        };
        let err = play_seat(&mut transport, seated, &mut (), |_| [])
            .expect_err("buffered MatchAborted must return PlayError::Aborted");
        assert!(matches!(err, PlayError::Aborted(AbortReason::TimeLimit)));

        // Case 3: Drain reads buffered Tick 11 then hits EOF -> returns original BrokenPipe.
        let (info, seated) = make_seated();
        let mut transport = FaultSendTransport {
            inbound: VecDeque::from([
                Ok(Some(ServerMsg::MatchStart {
                    info: Box::new(info),
                })),
                Ok(Some(make_view(10))),
                Ok(Some(make_view(11))),
                Ok(None),
            ]),
            send_error: std::io::ErrorKind::BrokenPipe,
        };
        let err = play_seat(&mut transport, seated, &mut (), |_| [])
            .expect_err("EOF without MatchOver must return original BrokenPipe");
        assert!(
            matches!(err, PlayError::Io(ref io) if io.kind() == std::io::ErrorKind::BrokenPipe)
        );

        // Case 4: Drain hits transport read error -> returns original ConnectionReset.
        let (info, seated) = make_seated();
        let mut transport = FaultSendTransport {
            inbound: VecDeque::from([
                Ok(Some(ServerMsg::MatchStart {
                    info: Box::new(info),
                })),
                Ok(Some(make_view(10))),
                Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "read timed out",
                )),
            ]),
            send_error: std::io::ErrorKind::ConnectionReset,
        };
        let err = play_seat(&mut transport, seated, &mut (), |_| [])
            .expect_err("read error during drain must return original ConnectionReset");
        assert!(
            matches!(err, PlayError::Io(ref io) if io.kind() == std::io::ErrorKind::ConnectionReset)
        );
    }
}

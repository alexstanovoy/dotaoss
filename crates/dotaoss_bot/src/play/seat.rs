//! A single seat's whole match in one call: [`play_seat`] drives a seat from
//! the lobby to the end and asks the caller for its orders once per tick.

use core::convert::Infallible;
use core::fmt;

use dotaoss_client::{
    IngestError, Ingested, IssueError, IssuedOrder, MatchStatic, Observer, Seat, Seated,
    SessionError, SessionOptions, SubmitError, Transport,
};
use dotaoss_proto::{ClientMsg, ServerMsg, SlotId, Team};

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
        let (unsent, refused) = take_turn(transport, session, &mut decide)?;
        stream.withheld(unsent);
        stream.refused(refused);
    }
}

/// A single client resumes a paused game when allowed. A team host can leave the
/// decision to the lobby.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseResponse {
    Wait,
    Resume,
}

enum StreamSeat {
    Lobby(Box<Seat>),
    Started {
        seated: Option<Seated>,
        session: Box<BotSession>,
        resuming: bool,
        broken: bool,
    },
}

impl StreamSeat {
    fn new(seated: Seated, options: SessionOptions) -> Self {
        Self::Lobby(Box::new(Seat::new(seated, options)))
    }

    fn session(&self) -> Option<&BotSession> {
        match self {
            Self::Lobby(_) => None,
            Self::Started { session, .. } => Some(session),
        }
    }

    fn session_mut(&mut self) -> Option<&mut BotSession> {
        match self {
            Self::Lobby(_) => None,
            Self::Started { session, .. } => Some(session),
        }
    }

    fn ingest<O: Observer>(
        &mut self,
        msg: ServerMsg,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        match self {
            Self::Lobby(seat) => {
                let ingested = seat.ingest(msg, obs)?;
                if matches!(ingested, Ingested::Started { .. }) {
                    let placeholder = Seat::watching(SessionOptions::default());
                    let prev = std::mem::replace(seat.as_mut(), placeholder);
                    let (seated, started_session) = prev.into_parts();
                    if let Some(client_session) = started_session {
                        *self = Self::Started {
                            seated,
                            session: Box::new(BotSession::new(client_session)),
                            resuming: false,
                            broken: false,
                        };
                    }
                }
                Ok(ingested)
            }
            Self::Started {
                seated,
                session,
                resuming,
                broken,
            } => {
                if *broken {
                    return Err(
                        SessionError::Stream("server stream already broke the match rules").into(),
                    );
                }
                let result = match msg {
                    ServerMsg::Welcome {
                        player_id, slot, ..
                    } => {
                        if slot != session.slot() {
                            Err(SessionError::Stream(
                                "server welcomed a reconnect to another seat",
                            )
                            .into())
                        } else {
                            if let Some(seat_info) = seated.as_mut() {
                                seat_info.player = player_id;
                            }
                            session.bind_connection(player_id);
                            *resuming = true;
                            Ok(Ingested::Passed(Box::new(msg)))
                        }
                    }
                    ServerMsg::MatchStart { info } if *resuming => {
                        match MatchStatic::new(&info) {
                            Ok(statics) if *statics == **session.statics() => {
                                *resuming = false;
                                session
                                    .resume()
                                    .map(|resend| Ingested::Resumed { resend })
                                    .map_err(Into::into)
                            }
                            Ok(_) => Err(SessionError::Stream("server resumed another match").into()),
                            Err(err) => Err(err.into()),
                        }
                    }
                    other => {
                        if matches!(other, ServerMsg::Snapshot { .. }) {
                            *resuming = false;
                        }
                        session.ingest(other, obs)
                    }
                };
                *broken = matches!(result, Err(IngestError::Session(_)));
                result
            }
        }
    }
}

/// The part of a joined connection that folds messages up to a complete turn.
/// Both single-seat clients and coordinated teams use the same receive path.
pub struct TurnStream {
    seat: StreamSeat,
    match_id: Option<u64>,
    rejections: u32,
    unsent: u32,
}

impl TurnStream {
    pub fn new(seated: Seated) -> Self {
        Self {
            seat: StreamSeat::new(seated, SessionOptions::default()),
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
                Ingested::TickComplete { .. } => return Ok(None),
                Ingested::Rejected { .. } => self.rejections = self.rejections.saturating_add(1),
                Ingested::Resumed { resend } => {
                    for order in resend {
                        transport.send(&order.message())?;
                    }
                }
                Ingested::Passed(message) => match *message {
                    ServerMsg::Ping => transport.send(&ClientMsg::Pong)?,
                    ServerMsg::PauseChanged { pause: state, .. }
                        if pause == PauseResponse::Resume
                            && state.paused_by.is_some()
                            && state.unpause_locked_ticks == 0
                            && state.resume_countdown_ticks == 0 =>
                    {
                        transport.send(&ClientMsg::Unpause)?
                    }
                    _ => {}
                },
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
                        ticks: session.current().map_or(0, |view| view.tick),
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

/// Sends what the bot decided on the tick, then the acknowledgement, and
/// says how many hero orders it held back for a dead hero and how many were
/// refused locally before hitting the wire.
fn take_turn<E, I: IntoIterator<Item = IssuedOrder>>(
    transport: &mut impl Transport,
    session: &mut BotSession,
    decide: &mut impl FnMut(&BotSession) -> I,
) -> Result<(u32, u32), PlayError<E>> {
    let hero_down = session.own_hero().is_none();
    let own_hero_id = session.own_player().and_then(|player| player.unit);
    let retained_body = own_hero_id.is_some();
    let mut unsent = 0u32;
    let mut refused = 0u32;
    for order in decide(session) {
        if hero_down
            && (order.unit.is_none() || order.unit == own_hero_id)
            && dotaoss_core::order_waits_for_hero(order.order, retained_body)
        {
            unsent = unsent.saturating_add(1);
            continue;
        }
        if session.ledger().repeats(order) {
            continue;
        }
        let mut seat = session.seated().map_err(issue_to_play_error)?;
        let seen = seat.latest();
        match seat.issue(order, seen, |outgoing| transport.send(&outgoing.message())) {
            Ok(_) => {}
            Err(SubmitError::Issue(IssueError::Refused(_))) => {
                refused = refused.saturating_add(1);
                continue;
            }
            Err(SubmitError::Issue(IssueError::TooManyPending)) => break,
            Err(SubmitError::Enqueue(err)) => return Err(PlayError::Io(err)),
            Err(SubmitError::Issue(err)) => return Err(issue_to_play_error(err)),
        }
    }
    if let Some(tick) = session.end_turn() {
        transport.send(&ClientMsg::Ack { tick })?;
    }
    Ok((unsent, refused))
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
    play_at(dotaoss_client::Endpoint::parse(address)?, name, hero, decide)
}

/// Connects to `endpoint` and plays, as [`play_link`] does.
#[cfg(not(target_arch = "wasm32"))]
pub fn play_at<I: IntoIterator<Item = IssuedOrder>>(
    endpoint: dotaoss_client::Endpoint,
    name: &str,
    hero: dotaoss_proto::HeroId,
    decide: impl FnMut(&BotSession) -> I,
) -> Result<Outcome, PlayError> {
    let (mut link, seated) = dotaoss_client::Link::join_at(
        endpoint,
        name,
        hero,
        None,
        dotaoss_client::DEFAULT_IO_TIMEOUT,
        dotaoss_client::Redial::DEFAULT,
    )?;
    play_seat(&mut link, seated, &mut (), decide)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use dotaoss_proto::{
        ClientMsg, HeroId, MapId, MatchInfo, MatchStats, ObjectiveSet, PauseView, Pick, PlayerId,
        RuneSet, ServerMsg, SlotId, Team, TickMode, Vec2,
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

    fn match_info() -> MatchInfo {
        MatchInfo {
            match_id: 1,
            map: MapId(0),
            tick_rate: 30,
            trees: Vec::new(),
            terrain_cells: 128,
            terrain_rle: vec![(16384, 0x80)],
            opaque_cells: Vec::new(),
            mode: TickMode::Lockstep,
            picks: vec![Pick {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            }],
            shop: Vec::new(),
            fountains: [Vec2::ZERO; 2],
            secret_shops: Vec::new(),
            neutral_items: false,
            cheats: false,
            catalogue: dotaoss_core::Catalogue::FULL.items(),
            rules: dotaoss_proto::MatchRules {
                pregame_ticks: 0,
                shop_range: 0,
                objectives: ObjectiveSet::NONE,
                runes: RuneSet::NONE,
                universal_shop: false,
                ..dotaoss_core::rules_for(MapId(0), dotaoss_proto::RulePreset::SoloMid)
            },
        }
    }

    #[test]
    fn play_automatically_sends_unpause_when_paused_without_lock_or_countdown() {
        let mut transport = ScriptedTransport {
            inbound: VecDeque::from([
                ServerMsg::MatchStart { info: match_info() },
                ServerMsg::PauseChanged {
                    tick: 0,
                    pause: PauseView {
                        paused_by: Some(SlotId(0)),
                        resume_countdown_ticks: 0,
                        unpause_locked_ticks: 900,
                    },
                },
                ServerMsg::PauseChanged {
                    tick: 0,
                    pause: PauseView {
                        paused_by: Some(SlotId(0)),
                        resume_countdown_ticks: 0,
                        unpause_locked_ticks: 0,
                    },
                },
                ServerMsg::PauseChanged {
                    tick: 0,
                    pause: PauseView {
                        paused_by: Some(SlotId(0)),
                        resume_countdown_ticks: 90,
                        unpause_locked_ticks: 0,
                    },
                },
                ServerMsg::MatchOver {
                    winner: Team::Radiant,
                    stats: MatchStats {
                        duration: 0,
                        leaves: Vec::new(),
                        slots: Vec::new(),
                    },
                },
            ]),
            outbound: Vec::new(),
        };
        let seated = Seated {
            player: PlayerId(1),
            slot: SlotId(0),
            tick_rate: 30,
            mode: TickMode::Lockstep,
            hero: Some(HeroId::SHADOW_FIEND),
            rejoin: None,
        };
        let outcome =
            play_seat(&mut transport, seated, &mut (), |_| std::iter::empty()).expect("played");
        assert_eq!(outcome.winner, Team::Radiant);
        assert_eq!(
            transport.outbound,
            vec![ClientMsg::Unpause],
            "play must send Unpause once when unlocked and no countdown is active"
        );
    }

    #[test]
    fn play_survives_locally_refused_order_and_continues_to_match_over() {
        use crate::session::tests::{test_match_info, unit_row, view_at};
        use dotaoss_proto::{ItemSlot, Order, Target, UnitKind};

        let mut hero = unit_row(1, UnitKind::Hero, 600);
        hero.owner = Some(SlotId(0));
        let mut view = view_at(1, vec![hero]);
        view.viewer = Some(Team::Radiant);
        view.players[0].unit = Some(view.units[0].id);

        let info = test_match_info();
        let hero_id = info.picks[0].hero;
        let mut transport = ScriptedTransport {
            inbound: VecDeque::from([
                ServerMsg::MatchStart { info },
                ServerMsg::Snapshot { view },
                ServerMsg::Events {
                    tick: 1,
                    events: Vec::new(),
                },
                ServerMsg::MatchOver {
                    winner: Team::Radiant,
                    stats: MatchStats {
                        duration: 1,
                        leaves: Vec::new(),
                        slots: Vec::new(),
                    },
                },
            ]),
            outbound: Vec::new(),
        };
        let seated = Seated {
            player: PlayerId(1),
            slot: SlotId(0),
            tick_rate: 30,
            mode: TickMode::Lockstep,
            hero: Some(hero_id),
            rejoin: None,
        };
        let illegal = IssuedOrder::hero(Order::Use {
            slot: ItemSlot(0),
            target: Target::None,
        });
        let legal = IssuedOrder::hero(Order::Move {
            target: Target::None,
        });
        let outcome = play_seat(&mut transport, seated, &mut (), |_| [illegal, legal])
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
            Some(ClientMsg::Ack { tick: 1 })
        ));
    }

    #[test]
    fn play_stops_turn_on_too_many_pending_and_maps_issue_errors_to_session() {
        use crate::session::tests::{test_match_info, unit_row, view_at};
        use dotaoss_proto::{Fixed, Order, Target, UnitKind};

        let mut hero = unit_row(1, UnitKind::Hero, 600);
        hero.owner = Some(SlotId(0));
        let mut view = view_at(1, vec![hero]);
        view.viewer = Some(Team::Radiant);
        view.players[0].unit = Some(view.units[0].id);

        let info = test_match_info();
        let hero_id = info.picks[0].hero;
        let mut transport = ScriptedTransport {
            inbound: VecDeque::from([
                ServerMsg::MatchStart { info },
                ServerMsg::Snapshot { view },
                ServerMsg::Events {
                    tick: 1,
                    events: Vec::new(),
                },
                ServerMsg::MatchOver {
                    winner: Team::Radiant,
                    stats: MatchStats {
                        duration: 1,
                        leaves: Vec::new(),
                        slots: Vec::new(),
                    },
                },
            ]),
            outbound: Vec::new(),
        };
        let seated = Seated {
            player: PlayerId(1),
            slot: SlotId(0),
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
                    target: Target::Pos(Vec2 {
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
}

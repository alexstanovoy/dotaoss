//! A bot's whole match in one call: [`play`] drives a seat from the lobby to
//! the end and asks the bot for its orders once per tick.

use core::convert::Infallible;
use core::fmt;

use bota_proto::{ClientMsg, ServerMsg, SlotId, Team};

use crate::handshake::Seated;
use crate::observer::Observer;
use crate::orders::IssuedOrder;
use crate::seat::Seat;
use crate::session::{ClientSession, IngestError, Ingested, SessionError, SessionOptions};
use crate::transport::Transport;

/// How a match ended for the seat that played it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub slot: SlotId,
    pub team: Team,
    /// The side that won; [`Team::Neutral`] for a draw.
    pub winner: Team,
    /// The last tick the seat was shown.
    pub ticks: u32,
    /// Orders the server refused.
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
    Aborted(bota_proto::AbortReason),
}

impl<E: fmt::Display> fmt::Display for PlayError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "connection to the server failed: {error}"),
            Self::Session(error) => write!(
                f,
                "the server's stream broke the protocol ({error}); build the client and the \
                 server from matching commits"
            ),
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
///
/// Every tick, once its events are in, `decide` is shown the session and
/// returns the orders it wants: none, one (an `Option`) or several. An order
/// that repeats the one standing is not sent again, nor is an order for the
/// hero while it is dead that needs its body (counted in
/// [`Outcome::unsent_while_dead`]; buying, selling, swapping and learning go out); the
/// rest go out numbered, and the tick is acknowledged. The observer sees the
/// stream as [`ClientSession::ingest`] folds it.
///
/// A transport that dials again after a break (a [`Link`](crate::Link) does)
/// hands on the fresh connection's welcome and match start; the seat picks
/// the match up from them and the standing orders go out again. A ping that
/// reaches the loop is answered.
pub fn play<T, O, D, I>(
    transport: &mut T,
    seated: Seated,
    observer: &mut O,
    mut decide: D,
) -> Result<Outcome, PlayError<O::Error>>
where
    T: Transport,
    O: Observer,
    D: FnMut(&ClientSession) -> I,
    I: IntoIterator<Item = IssuedOrder>,
{
    let mut seat = Seat::new(seated, SessionOptions::default());
    let mut rejections = 0u32;
    let mut unsent_while_dead = 0u32;
    // Each message makes progress: the session bounds the ones without a
    // snapshot, and snapshot ticks only rise.
    loop {
        let msg = transport.recv()?.ok_or(PlayError::Closed)?;
        match seat.ingest(msg, observer)? {
            Ingested::TickComplete { .. } => {
                let session = seat.session_mut().expect("a tick comes after the start");
                let unsent = take_turn(transport, session, &mut decide)?;
                unsent_while_dead = unsent_while_dead.saturating_add(unsent);
            }
            Ingested::Rejected { .. } => rejections = rejections.saturating_add(1),
            Ingested::Resumed { resend } => {
                for order in resend {
                    transport.send(&order.message())?;
                }
            }
            Ingested::Passed(msg) if matches!(*msg, ServerMsg::Ping) => {
                transport.send(&ClientMsg::Pong)?;
            }
            Ingested::Passed(msg)
                if matches!(
                    *msg,
                    ServerMsg::PauseChanged { pause, .. }
                        if pause.paused_by.is_some()
                            && pause.unpause_locked_ticks == 0
                            && pause.resume_countdown_ticks == 0
                ) =>
            {
                transport.send(&ClientMsg::Unpause)?;
            }
            Ingested::Aborted { reason, .. } => return Err(PlayError::Aborted(reason)),
            Ingested::Over { winner, .. } => {
                let session = seat.session().expect("the end comes after the start");
                return Ok(Outcome {
                    slot: session.slot().unwrap_or(seated.slot),
                    team: session.team(),
                    winner,
                    ticks: session.current().map_or(0, |view| view.tick),
                    rejections,
                    unsent_while_dead,
                });
            }
            _ => {}
        }
    }
}

/// Sends what the bot decided on the tick, then the acknowledgement, and
/// says how many hero orders it held back for a dead hero.
fn take_turn<E, I: IntoIterator<Item = IssuedOrder>>(
    transport: &mut impl Transport,
    session: &mut ClientSession,
    decide: &mut impl FnMut(&ClientSession) -> I,
) -> Result<u32, PlayError<E>> {
    let hero_down = session.own_hero().is_none();
    let retained_body = session
        .own_player()
        .is_some_and(|player| player.unit.is_some());
    let mut unsent = 0u32;
    for order in decide(session) {
        if hero_down
            && order.unit.is_none()
            && bota_core::order_waits_for_hero(order.order, retained_body)
        {
            unsent = unsent.saturating_add(1);
            continue;
        }
        if session.ledger().repeats(order) {
            continue;
        }
        let outgoing = session.issue(order)?;
        transport.send(&outgoing.message())?;
    }
    if let Some(tick) = session.end_turn() {
        transport.send(&ClientMsg::Ack { tick })?;
    }
    Ok(unsent)
}

#[cfg(not(target_arch = "wasm32"))]
impl crate::socket::Link {
    /// Connects, takes a seat with `hero` and plays the match to its end, as
    /// [`play`] does.
    pub fn play<I: IntoIterator<Item = IssuedOrder>>(
        address: &str,
        name: &str,
        hero: bota_proto::HeroId,
        decide: impl FnMut(&ClientSession) -> I,
    ) -> Result<Outcome, PlayError> {
        Self::play_at(crate::socket::Endpoint::parse(address)?, name, hero, decide)
    }

    /// Connects to `endpoint` and plays, as [`Link::play`](crate::socket::Link::play) does.
    pub fn play_at<I: IntoIterator<Item = IssuedOrder>>(
        endpoint: crate::socket::Endpoint,
        name: &str,
        hero: bota_proto::HeroId,
        decide: impl FnMut(&ClientSession) -> I,
    ) -> Result<Outcome, PlayError> {
        let (mut link, seated) = Self::join_at(
            endpoint,
            name,
            hero,
            None,
            crate::transport::DEFAULT_IO_TIMEOUT,
            crate::redial::Redial::DEFAULT,
        )?;
        play(&mut link, seated, &mut (), decide)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use bota_proto::{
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
            pregame_ticks: 0,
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
            shop_range: 0,
            secret_shops: Vec::new(),
            universal_shop: false,
            neutral_items: false,
            cheats: false,
            objectives: ObjectiveSet::NONE,
            runes: RuneSet::NONE,
            catalogue: bota_core::Catalogue::FULL.prefix(),
            rules: bota_proto::MatchRules {
                pregame_ticks: 0,
                shop_range: 0,
                objectives: ObjectiveSet::NONE,
                runes: RuneSet::NONE,
                universal_shop: false,
                ..bota_core::rules_for(MapId(0), bota_proto::RulePreset::SoloMid)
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
        };
        let outcome =
            play(&mut transport, seated, &mut (), |_| std::iter::empty()).expect("played");
        assert_eq!(outcome.winner, Team::Radiant);
        assert_eq!(
            transport.outbound,
            vec![ClientMsg::Unpause],
            "play must send Unpause once when unlocked and no countdown is active"
        );
    }
}

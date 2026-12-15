//! One connection's way into a match: the lobby, the start, then the session.

use dotaoss_proto::{
    LobbySlot, MAX_SEATS, MapId, OutgoingOrder, PlayerId, Role, RulePreset, SeatIdentity,
    ServerMsg, SlotId, Team, Vec2,
};

use crate::chat::{Hearer, heard_fits};
use crate::lobby::Seated;
use crate::match_static::MatchStatic;
use crate::observer::Observer;
use crate::session::{ClientSession, IngestError, Ingested, SessionError, SessionOptions};

/// A match session driven by [`Seat`] after `MatchStart`.
///
/// Implemented by [`ClientSession`] and by higher-level session wrappers (such as
/// `dotaoss_bot::BotSession`) so all callers share one lobby and reconnect state machine.
pub trait SessionDriver: Sized {
    /// Wraps a freshly started [`ClientSession`] created from `MatchStart`.
    fn from_client(session: ClientSession) -> Self;

    /// Underlying core protocol session.
    fn client(&self) -> &ClientSession;

    /// Rebinds this session to a reconnected connection identity.
    #[must_use]
    fn bind_connection(&mut self, player: PlayerId) -> bool;

    /// Picks the match up again on a fresh connection.
    fn resume(&mut self) -> Result<Vec<OutgoingOrder>, SessionError>;

    /// Folds one post-start server message into the session.
    fn ingest<O: Observer>(
        &mut self,
        msg: ServerMsg,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>>;
}

impl SessionDriver for ClientSession {
    fn from_client(session: ClientSession) -> Self {
        session
    }

    fn client(&self) -> &ClientSession {
        self
    }

    fn bind_connection(&mut self, player: PlayerId) -> bool {
        ClientSession::bind_connection(self, player)
    }

    fn resume(&mut self) -> Result<Vec<OutgoingOrder>, SessionError> {
        ClientSession::resume(self)
    }

    fn ingest<O: Observer>(
        &mut self,
        msg: ServerMsg,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        ClientSession::ingest(self, msg, obs)
    }
}

/// The capacities to offer when configuring a local lobby, Radiant then Dire.
/// A host may reserve fewer seats.
pub const fn lobby_team_sizes(preset: RulePreset) -> [u8; 2] {
    match preset {
        RulePreset::Default | RulePreset::CaptainsMode => [(MAX_SEATS / 2) as u8; 2],
        RulePreset::SoloMid | RulePreset::HeroDemo => [1, 1],
    }
}

/// Messages a server may send before the match starts. The lobby tells little
/// (the welcome, seats, picks, departures); a stream that never starts is
/// broken.
pub const MAX_MESSAGES_BEFORE_MATCH_START: usize = 4096;

/// The stream of a seat (or a spectator) from the lobby to the end of the
/// match, over one connection or several.
///
/// Before `MatchStart` it passes lobby messages through and refuses anything
/// that belongs to a match; `MatchStart` builds the session (checked against
/// the welcome and the pick for a seat); after it every message goes to
/// [`ClientSession::ingest`].
///
/// Before the start, each `Welcome` marks a logical connection boundary. Identical scenery
/// may repeat across that boundary; a duplicate without an intervening welcome is refused.
/// The stream has no physical socket ids, so it cannot distinguish a reconnect from a server
/// repeating the welcome on one socket. The opening-message budget therefore spans all
/// welcomes, rather than allowing an untrusted server to renew it indefinitely.
///
/// A seated client's original tick rate and mode remain anchored in `Seated`: reconnects
/// replace its connection/seat ids, not the match clock. `MatchStart` must still agree with
/// those original terms. A watching seat takes its authoritative timing from `MatchStart`.
///
/// A `Welcome` after the start means the client connected again: it must
/// name the same seat, the next message must be the same match's start, and
/// that start resumes the session ([`Ingested::Resumed`]).
#[derive(Clone, Debug)]
pub struct Seat<S = ClientSession> {
    seated: Option<Seated>,
    options: SessionOptions,
    session: Option<S>,
    /// Match-lifetime opening budget, deliberately retained across welcomes.
    before_start: usize,
    /// A fresh connection was welcomed and its match start is due.
    resuming: bool,
    /// The lobby's seats and their sides, as last told, for checking chat.
    lobby_seats: Vec<(SlotId, Team)>,
    /// Public seat identities announced before `MatchStart`, carried into the session on start.
    seat_identities: [Option<SeatIdentity>; MAX_SEATS],
    /// The map and trees the server told on joining, which the match start must state again.
    scenery: Option<(MapId, Vec<Vec2>)>,
    scenery_on_connection: bool,
    /// The server broke the stream's rules: nothing it sends after is folded in. A new
    /// connection starts a new [`Seat`].
    broken: bool,
}

impl Seat<ClientSession> {
    /// The stream of the seat a welcome assigned.
    pub const fn new(seated: Seated, options: SessionOptions) -> Seat<ClientSession> {
        Seat::for_session(seated, options)
    }

    /// The stream of a connection with no seat: a spectator's, or a replay's.
    pub const fn watching(options: SessionOptions) -> Seat<ClientSession> {
        Seat::watching_for(options)
    }
}

impl<S: SessionDriver> Seat<S> {
    /// The stream of the seat a welcome assigned, wrapping `MatchStart` in `S`.
    pub const fn for_session(seated: Seated, options: SessionOptions) -> Self {
        Seat {
            seated: Some(seated),
            options,
            session: None,
            before_start: 0,
            resuming: false,
            lobby_seats: Vec::new(),
            seat_identities: [const { None }; MAX_SEATS],
            scenery: None,
            scenery_on_connection: false,
            broken: false,
        }
    }

    /// The stream of a connection with no seat (spectator or replay), wrapping `MatchStart` in `S`.
    pub const fn watching_for(options: SessionOptions) -> Self {
        Seat {
            seated: None,
            options,
            session: None,
            before_start: 0,
            resuming: false,
            lobby_seats: Vec::new(),
            seat_identities: [const { None }; MAX_SEATS],
            scenery: None,
            scenery_on_connection: false,
            broken: false,
        }
    }

    /// Folds one server message in: [`Ingested::Started`] for the match
    /// start, [`Ingested::Passed`] for the lobby before it, and whatever the
    /// session makes of it after.
    ///
    /// A stream error ends the stream: every later message is refused, a valid one too.
    pub fn ingest<O: Observer>(
        &mut self,
        msg: ServerMsg,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        if self.broken {
            return Err(SessionError::Stream("server stream already broke the match rules").into());
        }
        let ingested = self.ingest_open(msg, obs);
        self.broken = matches!(ingested, Err(IngestError::Session(_)));
        ingested
    }

    fn ingest_open<O: Observer>(
        &mut self,
        msg: ServerMsg,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        if self.session.is_some() {
            return self.ingest_started(msg, obs);
        }
        match msg {
            // Chat flows however long the lobby lasts.
            ServerMsg::Ping | ServerMsg::SayRefused { .. } => {
                return Ok(Ingested::Passed(Box::new(msg)));
            }
            ServerMsg::Heard(heard) => return Ok(self.lobby_heard(heard)),
            _ => {}
        }
        self.before_start += 1;
        if self.before_start > MAX_MESSAGES_BEFORE_MATCH_START {
            return Err(
                SessionError::Stream("server sent too many messages before MatchStart").into(),
            );
        }
        self.ingest_before_start::<O>(msg)
    }

    fn ingest_before_start<O: Observer>(
        &mut self,
        msg: ServerMsg,
    ) -> Result<Ingested, IngestError<O::Error>> {
        let refused = match msg {
            ServerMsg::MatchStart { info } => return Ok(self.start(&info)?),
            // Ended before it began: no numbers, nobody dialled again.
            ServerMsg::MatchAborted { reason, stats } => {
                if let Some(stats) = &stats {
                    crate::session::validate_match_stats_bounds(stats)?;
                }
                return Ok(Ingested::Aborted { reason, stats });
            }
            ServerMsg::Snapshot { .. } => "server sent Snapshot before MatchStart",
            ServerMsg::PauseChanged { .. } => "server changed the pause before MatchStart",
            ServerMsg::WorkshopCastability(_) => {
                "server sent Workshop castability before MatchStart"
            }
            ServerMsg::Events { .. } => "server sent Events before MatchStart",
            ServerMsg::OrderRejected { .. } => "server rejected an order before MatchStart",
            ServerMsg::MatchOver { .. } => "server sent MatchOver before MatchStart",
            ServerMsg::Refused { reason } => return Err(SessionError::Refused(reason).into()),
            ServerMsg::Compressed(_) => {
                "a compressed part reached the seat: the transport did not unpack it"
            }
            ServerMsg::Heard(_) | ServerMsg::SayRefused { .. } => {
                return Ok(Ingested::Passed(Box::new(msg)));
            }
            ServerMsg::Welcome { .. }
            | ServerMsg::Scenery { .. }
            | ServerMsg::LobbyState { .. }
            | ServerMsg::SeatIdentity(_)
            | ServerMsg::ParticipantLeft { .. }
            | ServerMsg::Orders { .. }
            | ServerMsg::Echo { .. }
            | ServerMsg::OrderReceived { .. }
            | ServerMsg::TimeLimitNear { .. }
            | ServerMsg::Ping => return Ok(self.pass_before_start(msg)?),
        };
        Err(SessionError::Stream(refused).into())
    }

    fn pass_before_start(&mut self, msg: ServerMsg) -> Result<Ingested, SessionError> {
        match msg {
            ServerMsg::Welcome {
                player_id, slot, ..
            } => {
                self.scenery_on_connection = false;
                if let (Some(seated), Some(slot)) = (&mut self.seated, slot) {
                    seated.player = player_id;
                    seated.slot = slot;
                }
            }
            ServerMsg::Scenery { map, ref trees } => self.remember_scenery(map, trees)?,
            ServerMsg::LobbyState {
                ref slots,
                ref heroes,
                ref pick,
                ..
            } => {
                crate::session::validate_lobby(slots, heroes, pick)?;
                self.lobby_seats = slots.iter().map(|seat| (seat.slot, seat.team)).collect();
                self.sync_lobby_identities(slots);
            }
            ServerMsg::SeatIdentity(ref identity) => {
                crate::session::validate_seat_identity_before_start(&self.lobby_seats, identity)?;
                if let Some(entry) = self.seat_identities.get_mut(usize::from(identity.slot.0)) {
                    *entry = Some(identity.clone());
                }
            }
            ServerMsg::ParticipantLeft {
                slot: Some(slot), ..
            } => {
                crate::session::validate_slot_in_bounds(slot)?;
                if let Some(entry) = self.seat_identities.get_mut(usize::from(slot.0)) {
                    *entry = None;
                }
            }
            ServerMsg::ParticipantLeft { slot: None, .. }
            | ServerMsg::Orders { .. }
            | ServerMsg::Echo { .. }
            | ServerMsg::OrderReceived { .. }
            | ServerMsg::TimeLimitNear { .. }
            | ServerMsg::Ping => {}
            _ => {
                return Err(SessionError::Stream("unexpected message before MatchStart"));
            }
        }
        Ok(Ingested::Passed(Box::new(msg)))
    }

    /// A message after the start: a fresh connection's welcome and match
    /// start resume the session; anything else is the session's.
    fn ingest_started<O: Observer>(
        &mut self,
        msg: ServerMsg,
        obs: &mut O,
    ) -> Result<Ingested, IngestError<O::Error>> {
        let Some(session) = self.session.as_mut() else {
            return Err(SessionError::Stream("server message arrived before MatchStart").into());
        };
        match msg {
            ServerMsg::Welcome {
                player_id, slot, ..
            } => {
                if slot != session.client().slot() {
                    return Err(SessionError::Stream(
                        "server welcomed a reconnect to another seat",
                    )
                    .into());
                }
                if session.bind_connection(player_id)
                    && let Some(seated) = &mut self.seated
                {
                    seated.player = player_id;
                }
                self.resuming = true;
                Ok(Ingested::Passed(Box::new(msg)))
            }
            ServerMsg::MatchStart { info } if self.resuming => {
                if *MatchStatic::new(&info)? != **session.client().statics() {
                    return Err(SessionError::Stream("server resumed another match").into());
                }
                self.resuming = false;
                let resend = session.resume()?;
                Ok(Ingested::Resumed { resend })
            }
            other => {
                if matches!(other, ServerMsg::Snapshot { .. }) {
                    self.resuming = false;
                }
                session.ingest(other, obs)
            }
        }
    }

    /// Passes a lobby line on when this connection could have been told it.
    fn lobby_heard(&self, heard: dotaoss_proto::Heard) -> Ingested {
        let mine = self.seated.as_ref().map(|seated| seated.slot);
        let side = self
            .lobby_seats
            .iter()
            .find(|(slot, _)| Some(*slot) == mine)
            .map(|(_, team)| *team);
        let hearer = Hearer {
            seated: mine.is_some(),
            side,
            seats: &self.lobby_seats,
            tick: None,
        };
        match heard_fits(&heard, hearer) {
            true => Ingested::Passed(Box::new(ServerMsg::Heard(heard))),
            false => Ingested::Unheard,
        }
    }

    fn start(&mut self, info: &dotaoss_proto::MatchInfo) -> Result<Ingested, SessionError> {
        // What the client built before the start, from the scenery, must be what the match is.
        if let Some((map, trees)) = &self.scenery
            && (*map != info.map || *trees != info.trees)
        {
            return Err(SessionError::Stream("server told another scenery"));
        }
        let mut session = match &self.seated {
            Some(seated) => ClientSession::start(seated, info, self.options)?,
            None => ClientSession::spectator(MatchStatic::new(info)?, self.options),
        };
        for identity in self.seat_identities.iter().flatten() {
            if session.statics().pick(identity.slot).is_some() {
                session.record_seat_identity(identity.clone());
            }
        }
        let started = Ingested::Started {
            slot: session.slot(),
            team: session.team(),
        };
        self.session = Some(S::from_client(session));
        Ok(started)
    }

    fn sync_lobby_identities(&mut self, slots: &[LobbySlot]) {
        for slot in slots {
            let Some(entry) = self.seat_identities.get_mut(usize::from(slot.slot.0)) else {
                continue;
            };
            if slot.name.is_empty() {
                *entry = None;
                continue;
            }
            let bot = slot.role == Some(Role::Bot);
            let version = entry
                .as_ref()
                .filter(|prev| prev.name == slot.name && prev.bot == bot)
                .and_then(|prev| prev.version.clone());
            *entry = Some(SeatIdentity {
                slot: slot.slot,
                name: slot.name.clone(),
                bot,
                version,
            });
        }
    }

    fn remember_scenery(&mut self, map: MapId, trees: &[Vec2]) -> Result<(), SessionError> {
        dotaoss_core::validate_map_id(map).map_err(|_| SessionError::UnsupportedMap(map))?;
        if self.scenery_on_connection {
            return Err(SessionError::Stream("server sent Scenery twice"));
        }
        if let Some((known_map, known_trees)) = &self.scenery {
            if *known_map != map || known_trees != trees {
                return Err(SessionError::Stream("server told another scenery"));
            }
        } else {
            self.scenery = Some((map, trees.to_vec()));
        }
        self.scenery_on_connection = true;
        Ok(())
    }

    /// The seat the welcome assigned; none for a spectator or a replay.
    pub const fn seated(&self) -> Option<&Seated> {
        self.seated.as_ref()
    }

    /// The map and trees the server told on joining, until the match starts and states them.
    pub fn scenery(&self) -> Option<(MapId, &[Vec2])> {
        self.scenery.as_ref().map(|(map, trees)| (*map, &trees[..]))
    }

    /// Last announced public identity for `seat`, before or after `MatchStart`.
    pub fn seat_identity(&self, seat: SlotId) -> Option<&SeatIdentity> {
        if let Some(session) = &self.session {
            session.client().seat_identity(seat)
        } else {
            self.seat_identities
                .get(usize::from(seat.0))
                .and_then(Option::as_ref)
        }
    }

    /// The session, once the match has started.
    pub const fn session(&self) -> Option<&S> {
        self.session.as_ref()
    }

    /// The session, once the match has started, for issuing orders.
    pub const fn session_mut(&mut self) -> Option<&mut S> {
        self.session.as_mut()
    }
}

#[cfg(test)]
mod tests;

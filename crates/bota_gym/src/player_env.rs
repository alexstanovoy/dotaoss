//! A ready-made [`Episode`]: every seat's client session folded on the workers.

use std::sync::Arc;

use bota_client_core::{
    AckPolicy, ClientSession, IssuedOrder, MatchStatic, SessionOptions, SharedTeamView,
};
use bota_proto::{Line, MatchStats, OutgoingOrder, ServerMsg};
use bota_replay::meta::Meta;
use bota_server::local::{LocalMatch, LocalMessage};

use crate::game::{Access, Advance, MAX_ORDERS_PER_TICK, MAX_SEATS, Player, Privileged, Truth};
use crate::{Episode, Game, GameId, GymError, MatchSpec};

/// One order per seat, or none: what a [`PlayerEnv`] step takes by default.
pub type SeatOrders = [Option<IssuedOrder>; MAX_SEATS];

/// What one [`PlayerEnv`] step hands its seats: each seat's orders for the turn, in the order
/// its client issues them.
pub trait SeatActions: Send {
    /// Most orders one seat issues in one turn; at most [`MAX_ORDERS_PER_TICK`].
    const PER_SEAT: usize;

    /// Seat `seat`'s orders; `None` entries are skipped.
    fn seat(&self, seat: usize) -> &[Option<IssuedOrder>];

    /// The seat's pings and calls for the first tick of the turn.
    fn lines(&self, _seat: usize) -> &[Line] {
        &[]
    }
}

impl SeatActions for SeatOrders {
    const PER_SEAT: usize = 1;

    fn seat(&self, seat: usize) -> &[Option<IssuedOrder>] {
        core::slice::from_ref(&self[seat])
    }
}

/// Up to `N` orders per seat for one turn, in the order given: clients may issue several orders
/// per turn (stop, learn an ability, buy, then attack). `N` is at most [`MAX_ORDERS_PER_TICK`],
/// what the server lets take effect for one seat on one tick; the storage is fixed, nothing is
/// allocated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeatBatches<const N: usize> {
    orders: [[Option<IssuedOrder>; N]; MAX_SEATS],
}

impl<const N: usize> SeatBatches<N> {
    const FITS: () = assert!(N >= 1 && N <= MAX_ORDERS_PER_TICK);

    /// No orders for any seat.
    pub const fn new() -> Self {
        let () = Self::FITS;
        Self {
            orders: [[None; N]; MAX_SEATS],
        }
    }

    /// Adds `order` after seat `seat`'s others; refuses a seat beyond [`MAX_SEATS`] or a
    /// full batch.
    pub fn push(&mut self, seat: usize, order: IssuedOrder) -> Result<(), GymError> {
        let batch = self
            .orders
            .get_mut(seat)
            .ok_or(GymError::Config("a seat must be below MAX_SEATS"))?;
        let free = batch
            .iter_mut()
            .find(|slot| slot.is_none())
            .ok_or(GymError::OrderBatch { seat, len: N + 1 })?;
        *free = Some(order);
        Ok(())
    }
}

impl<const N: usize> Default for SeatBatches<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> SeatActions for SeatBatches<N> {
    const PER_SEAT: usize = N;

    fn seat(&self, seat: usize) -> &[Option<IssuedOrder>] {
        &self.orders[seat]
    }
}

/// How a [`PlayerEnv`] run makes the match of a game from its id and plan.
pub type SpecFn<P> = dyn Fn(GameId, &P) -> MatchSpec + Send + Sync;

/// What every [`PlayerEnv`] of a run shares.
pub struct PlayerEnvConfig<P> {
    /// Ticks between decisions, `1..=MAX_ADVANCE_TICKS` (bota runs 30 ticks a second).
    pub decision_ticks: u32,
    /// The match of each game, from its id and plan; derive its seed from the id
    /// ([`GameId::seed`]) for a run that replays.
    pub spec: Box<SpecFn<P>>,
}

/// How one game of a [`PlayerEnv`] went.
#[derive(Clone, Debug)]
pub struct Finished<P> {
    pub game: GameId,
    pub plan: P,
    /// How the last step ended: the winner, or the cut at the tick limit.
    pub end: Advance,
    /// The tick the game ended on.
    pub tick: u32,
    /// The final statistics every seat was told in `MatchOver`; none for a game cut at its tick
    /// limit, which tells no seat.
    pub result: Option<MatchStats>,
    /// The match metadata, when the spec recorded it: a `PlayerEnv<_, Privileged>` only.
    pub meta: Option<Meta>,
}

/// One game seen through its seats' own clients: each seat's [`ClientSession`] folds exactly the
/// stream a connection to a server would carry, on the worker, and the caller's policy reads
/// those sessions between steps and answers with the seats' orders: one per seat with
/// [`SeatOrders`] (the default), or up to `N` per seat with `PlayerEnv<P, A, SeatBatches<N>>`.
///
/// The caller plays every seat, so it holds every seat's session: a policy acting for one seat
/// should read that seat's session alone, as its client would. `PlayerEnv<P, Privileged>` also
/// offers [`PlayerEnv::truth`] for training signals that may see everything;
/// `PlayerEnv<P>` (= `PlayerEnv<P, Player>`) has no way to it, and its finished games carry only
/// what every seat was told.
pub struct PlayerEnv<P, A: Access = Player, Act: SeatActions = SeatOrders> {
    id: GameId,
    plan: P,
    game: Game<A>,
    sessions: Vec<ClientSession>,
    /// The turn's orders as sent, sized once for every seat's most orders.
    outgoing: Vec<OutgoingOrder>,
    actions: core::marker::PhantomData<fn(Act)>,
}

impl<P, A: Access, Act: SeatActions> PlayerEnv<P, A, Act> {
    /// What seat `seat`'s client knows: its side's current view, the tracks of what it saw,
    /// its own orders.
    pub fn seat(&self, seat: usize) -> &ClientSession {
        &self.sessions[seat]
    }

    pub fn seat_count(&self) -> usize {
        self.sessions.len()
    }

    pub fn plan(&self) -> &P {
        &self.plan
    }

    pub fn tick(&self) -> u32 {
        self.game.tick()
    }
}

impl<P, Act: SeatActions> PlayerEnv<P, Privileged, Act> {
    /// The whole truth of the match: for training signals and measurements, never a policy's
    /// input.
    pub fn truth(&self) -> Truth<'_> {
        self.game.truth()
    }
}

impl<P: Clone + Send, A: Access, Act: SeatActions> Episode for PlayerEnv<P, A, Act> {
    type Shared = PlayerEnvConfig<P>;
    type Plan = P;
    type Action = Act;
    type Finished = Finished<P>;
    type Error = GymError;

    fn start(shared: &Self::Shared, id: GameId, plan: P) -> Result<Self, GymError> {
        let spec = (shared.spec)(id, &plan);
        let (game, mut opening) = Game::<A>::new_shared(&spec)?;
        let info = match opening
            .first()
            .and_then(|stream| stream.first())
            .and_then(LocalMessage::as_wire)
        {
            Some(ServerMsg::MatchStart { info }) => info,
            _ => {
                return Err(GymError::Stream {
                    seat: 0,
                    problem: "the opening does not begin with MatchStart",
                });
            }
        };
        let statics = MatchStatic::new(info).map_err(|error| session_error(0, error))?;
        let options = SessionOptions {
            ack: AckPolicy::Never,
            ..SessionOptions::default()
        };
        let mut sessions = info
            .picks
            .iter()
            .enumerate()
            .map(|(seat, pick)| {
                ClientSession::seat(Arc::clone(&statics), pick.slot, None, options)
                    .map_err(|error| session_error(seat, error))
            })
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(sessions.len(), opening.len());
        for stream in &mut opening {
            stream.remove(0);
        }
        fold_local(&mut sessions, &mut opening)?;
        let outgoing = Vec::with_capacity(sessions.len() * Act::PER_SEAT);
        Ok(Self {
            id,
            plan,
            game,
            sessions,
            outgoing,
            actions: core::marker::PhantomData,
        })
    }

    fn step(
        &mut self,
        shared: &Self::Shared,
        action: Act,
    ) -> Result<Option<Finished<P>>, GymError> {
        // Every seat's orders, issued by its session in the order given, then each seat's run.
        self.outgoing.clear();
        let mut ends = [0; MAX_SEATS];
        for (seat, session) in self.sessions.iter_mut().enumerate() {
            for order in action.seat(seat).iter().flatten() {
                let sent = session.issue(*order).map_err(|error| GymError::Session {
                    seat,
                    error: error.to_string(),
                })?;
                self.outgoing.push(sent);
            }
            ends[seat] = self.outgoing.len();
        }
        let mut batches: [&[OutgoingOrder]; MAX_SEATS] = [&[]; MAX_SEATS];
        let mut begin = 0;
        for (batch, &end) in batches.iter_mut().zip(&ends).take(self.sessions.len()) {
            *batch = &self.outgoing[begin..end];
            begin = end;
        }
        let sessions = &mut self.sessions;
        let seats = sessions.len();
        let lines: [&[Line]; MAX_SEATS] = core::array::from_fn(|seat| {
            if seat < seats {
                action.lines(seat)
            } else {
                &[]
            }
        });
        let end = self.game.advance_ticks(
            &batches[..seats],
            &lines[..seats],
            shared.decision_ticks,
            |step, local| fold_tick(sessions, step.streams, local),
        )?;
        if !end.done() {
            return Ok(None);
        }
        Ok(Some(Finished {
            game: self.id,
            plan: self.plan.clone(),
            end,
            tick: self.game.tick(),
            result: self.game.result().map(|(_, stats)| stats.clone()),
            meta: A::take_meta(&mut self.game)?,
        }))
    }

    fn game(&self) -> GameId {
        self.id
    }
}

fn fold_tick(
    sessions: &mut [ClientSession],
    mut streams: Vec<Vec<LocalMessage>>,
    local: &mut LocalMatch,
) -> Result<(), GymError> {
    // Once the seats accept a new view, their previous views can be returned.
    let mut retired = [None, None];
    for view in sessions.iter().filter_map(ClientSession::previous_arc) {
        if let Some(side) = view.viewer.and_then(bota_core::side_index) {
            retired[side].get_or_insert_with(|| Arc::clone(view));
        }
    }
    fold_local(sessions, &mut streams)?;
    local.recycle_streams(streams);
    local.recycle_snapshots(retired.map(|view| view.map(LocalMessage::Snapshot)));
    Ok(())
}

fn fold_local(
    sessions: &mut [ClientSession],
    streams: &mut [Vec<LocalMessage>],
) -> Result<(), GymError> {
    let mut frames = Vec::new();
    for (seat, (session, stream)) in sessions.iter_mut().zip(streams).enumerate() {
        for message in stream.drain(..) {
            match message {
                LocalMessage::Snapshot(view) => {
                    let identity = Arc::as_ptr(&view);
                    let shared = if let Some((_, shared)) =
                        frames.iter().find(|(held, _)| *held == identity)
                    {
                        shared
                    } else {
                        let shared = SharedTeamView::new(session.statics(), view)
                            .map_err(|error| session_error(seat, error))?;
                        frames.push((identity, shared));
                        &frames.last().expect("just inserted the frame").1
                    };
                    session
                        .ingest_shared_team_view(shared)
                        .map_err(|error| session_error(seat, error))?;
                }
                other => {
                    session
                        .ingest(other.into_wire(), &mut ())
                        .map_err(|error| session_error(seat, error))?;
                }
            }
        }
    }
    Ok(())
}

fn session_error(seat: usize, error: impl core::fmt::Display) -> GymError {
    GymError::Session {
        seat,
        error: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bota_proto::{HeroId, Pick, SlotId, Team};

    #[test]
    fn local_view_fanout_keeps_only_the_current_and_previous_team_frames() {
        let picks = (0..10)
            .map(|slot| Pick {
                slot: SlotId(slot),
                team: if slot < 5 { Team::Radiant } else { Team::Dire },
                hero: HeroId::PUDGE,
            })
            .collect();
        let spec = MatchSpec::new(bota_core::MAP2_ID, picks, 13, 60);
        let (mut game, opening) = Game::<Player>::new_shared(&spec).unwrap();
        let Some(ServerMsg::MatchStart { info }) = opening[0][0].as_wire() else {
            panic!("expected opening match terms");
        };
        let statics = MatchStatic::new(info).unwrap();
        let mut sessions: Vec<_> = info
            .picks
            .iter()
            .map(|pick| {
                ClientSession::seat(statics.clone(), pick.slot, None, SessionOptions::default())
                    .unwrap()
            })
            .collect();
        let mut history = Vec::new();
        let mut buffers = Vec::new();
        let mut tick = 0;
        game.advance_ticks(&[&[][..]; 10], &[], 8, |step, local| {
            let views = [0, 5].map(|seat| {
                let LocalMessage::Snapshot(view) = &step.streams[seat][0] else {
                    panic!("idle seat received a snapshot");
                };
                assert!(!view.units.is_empty());
                (Arc::downgrade(view), view.units.as_ptr())
            });
            fold_tick(&mut sessions, step.streams, local)?;
            let pointers = views.each_ref().map(|(_, ptr)| *ptr);
            if tick >= 3 {
                assert_eq!(pointers, buffers[tick - 3]);
            }
            buffers.push(pointers);
            for (view, _) in views {
                assert_eq!(view.strong_count(), 5);
                history.push((tick, view));
            }
            assert!(
                history.iter().all(|(at, view)| {
                    view.strong_count() == if *at + 1 < tick { 0 } else { 5 }
                })
            );
            tick += 1;
            Ok::<_, GymError>(())
        })
        .unwrap();
        drop(sessions);
        assert!(history.iter().all(|(_, view)| view.upgrade().is_none()));
    }
}

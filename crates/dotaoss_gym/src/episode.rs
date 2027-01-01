//! A ready-made [`Episode`]: every seat's client session folded on the workers.

use dotaoss_bot_sdk::BotSession;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_proto::{Line, MatchStats};
use dotaoss_replay::meta::Meta;

use crate::game::{Access, Advance, MAX_ORDERS_PER_TICK, MAX_SEATS, Player, Privileged, Truth};
use crate::{Episode, GameId, GymError, MatchSpec, Seated};

/// One order per seat, or none: what a [`SeatEpisode`] step takes by default.
pub type SeatOrders = [Option<IssuedOrder>; MAX_SEATS];

/// What one [`SeatEpisode`] step hands its seats: each seat's orders for the turn, in the order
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatBatches<const N: usize> {
    orders: [[Option<IssuedOrder>; N]; MAX_SEATS],
}

impl<const N: usize> SeatBatches<N> {
    const FITS: () = assert!(N >= 1 && N <= MAX_ORDERS_PER_TICK);

    /// No orders for any seat.
    pub const fn new() -> Self {
        let () = Self::FITS;
        Self {
            orders: [const { [const { None }; N] }; MAX_SEATS],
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

/// How a [`SeatEpisode`] run makes the match of a game from its id and plan.
pub type SpecFn<P> = dyn Fn(GameId, &P) -> MatchSpec + Send + Sync;

/// What every [`SeatEpisode`] of a run shares.
pub struct EpisodeConfig<P> {
    /// Ticks between decisions, `1..=MAX_ADVANCE_TICKS` (DotaOSS runs 30 ticks a second).
    pub decision_ticks: u32,
    /// The match of each game, from its id and plan; derive its seed from the id
    /// ([`GameId::seed`]) for a run that replays.
    pub spec: Box<SpecFn<P>>,
}

/// How one game of a [`SeatEpisode`] went.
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
    /// The match metadata, when the spec recorded it: a `SeatEpisode<_, Privileged>` only.
    pub meta: Option<Meta>,
}

/// One game seen through its seats' own clients: each seat's [`ClientSession`] folds exactly the
/// stream a connection to a server would carry, on the worker, and the caller's policy reads
/// those sessions between steps and answers with the seats' orders: one per seat with
/// [`SeatOrders`] (the default), or up to `N` per seat with `SeatEpisode<P, A, SeatBatches<N>>`.
///
/// The caller plays every seat, so it holds every seat's session: a policy acting for one seat
/// should read that seat's session alone, as its client would. `SeatEpisode<P, Privileged>` also
/// offers [`SeatEpisode::truth`] for training signals that may see everything;
/// `SeatEpisode<P>` (= `SeatEpisode<P, Player>`) has no way to it, and its finished games carry only
/// what every seat was told.
pub struct SeatEpisode<P, A: Access = Player, Act: SeatActions = SeatOrders> {
    id: GameId,
    plan: P,
    seated: Seated<A>,
    actions: core::marker::PhantomData<fn(Act)>,
}

impl<P, A: Access, Act: SeatActions> SeatEpisode<P, A, Act> {
    /// What seat `seat`'s client knows: its side's current view, the tracks of what it saw,
    /// its own orders.
    pub fn seat(&self, seat: usize) -> &BotSession {
        self.seated.seat_at(seat)
    }

    pub fn seat_count(&self) -> usize {
        self.seated.seat_count()
    }

    pub fn plan(&self) -> &P {
        &self.plan
    }

    pub fn tick(&self) -> u32 {
        self.seated.tick()
    }

    /// Recent refused orders across all seats in roster order.
    pub fn refusals(&self) -> Vec<dotaoss_bot_sdk::OrderRefusal> {
        self.seated.refusals()
    }
}

impl<P, Act: SeatActions> SeatEpisode<P, Privileged, Act> {
    /// The whole truth of the match: for training signals and measurements, never a policy's
    /// input.
    pub fn truth(&self) -> Truth<'_> {
        self.seated.truth()
    }
}

impl<P: Clone + Send, A: Access, Act: SeatActions> Episode for SeatEpisode<P, A, Act> {
    type Shared = EpisodeConfig<P>;
    type Plan = P;
    type Action = Act;
    type Finished = Finished<P>;
    type Error = GymError;

    fn start(shared: &Self::Shared, id: GameId, plan: P) -> Result<Self, GymError> {
        let spec = (shared.spec)(id, &plan);
        Ok(Self {
            id,
            plan,
            seated: Seated::new(&spec)?,
            actions: core::marker::PhantomData,
        })
    }

    fn step(
        &mut self,
        shared: &Self::Shared,
        action: Act,
    ) -> Result<Option<Finished<P>>, GymError> {
        let end = self.seated.act(&action, shared.decision_ticks)?;
        if !end.done() {
            return Ok(None);
        }
        Ok(Some(Finished {
            game: self.id,
            plan: self.plan.clone(),
            end,
            tick: self.seated.tick(),
            result: self.seated.game.result().map(|(_, stats)| stats.clone()),
            meta: A::take_meta(&mut self.seated.game)?,
        }))
    }

    fn game(&self) -> GameId {
        self.id
    }
}

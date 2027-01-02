//! One client session per seat. The owner supplies orders or asks bots to do so.
use crate::{
    Access, Advance, Game, GymError, MAX_ORDERS_PER_TICK, MAX_SEATS, MatchSpec, Player, Privileged,
    Truth, seat_seed,
};
use dotaoss_bot_sdk::{
    Bot, BotRng, BotSession, Commands, Turn,
    orders::{Delivery, delivery},
};
use dotaoss_client_sdk::{AckPolicy, IssuedOrder, MatchStatic, SessionOptions, SharedTeamView};
use dotaoss_proto::{Line, MatchInfo, MatchStats, OutgoingOrder, ServerMsg, SlotId, Team};
use dotaoss_world::local::{LocalMatch, LocalMessage};
use std::sync::Arc;

/// Every seat receives only its projected stream, including order rejections and chat.
pub struct Seated<A: Access = Player> {
    pub(crate) game: Game<A>,
    sessions: Vec<BotSession>,
    orders: Vec<Vec<OutgoingOrder>>,
    lines: Vec<Vec<Line>>,
    seed: u64,
    controllers: Vec<Controller>,
    poisoned: bool,
}

#[derive(Debug)]
pub struct Stepped {
    pub tick: u32,
    pub outcome: Option<Team>,
    pub limited: bool,
    pub paused: bool,
}

/// How a match ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchOutcome {
    /// One side won the match.
    Won(Team),
    /// The match ended in a draw.
    Draw,
    /// The match reached its tick limit without ending.
    Cut,
    /// The match stopped early via a pause action.
    Stopped,
}

#[derive(Debug)]
pub struct MatchResult {
    pub outcome: MatchOutcome,
    pub stats: MatchStats,
    pub ticks: u32,
}

impl<A: Access> Seated<A> {
    pub fn new(spec: &MatchSpec) -> Result<Self, GymError> {
        let (game, opening) = Game::new_shared(spec)?;
        Self::open(game, opening, spec.seed).map(|(seated, _)| seated)
    }

    pub fn from_lobby(
        lobby: crate::LocalLobby,
        seed: u64,
        limit: u32,
    ) -> Result<(Self, MatchInfo), GymError> {
        let (game, opening) = Game::from_lobby(lobby, limit)?;
        Self::open(game, opening, seed)
    }

    fn open(
        game: Game<A>,
        mut opening: Vec<Vec<LocalMessage>>,
        seed: u64,
    ) -> Result<(Self, MatchInfo), GymError> {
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
                BotSession::seat(Arc::clone(&statics), pick.slot, None, options)
                    .map_err(|error| session_error(seat, error))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if sessions.len() != opening.len() || opening.iter().any(|stream| {
            !matches!(stream.first().and_then(LocalMessage::as_wire), Some(ServerMsg::MatchStart {info: other}) if other == info)
        }) {
            return Err(GymError::Config("local seats received different match terms"));
        }
        let info = info.clone();
        for stream in &mut opening {
            stream.remove(0);
        }
        fold_local(&mut sessions, &mut opening)?;
        let seats = sessions.len();
        Ok((
            Self {
                game,
                sessions,
                orders: vec![Vec::new(); seats],
                lines: vec![Vec::new(); seats],
                seed,
                controllers: Vec::new(),
                poisoned: false,
            },
            *info,
        ))
    }

    pub fn tick(&self) -> u32 {
        self.game.tick()
    }

    pub fn outcome(&self) -> Option<Team> {
        self.game.result().map(|(team, _)| team)
    }

    pub const fn is_paused(&self) -> bool {
        self.game.is_paused()
    }

    /// Submits a match-level action (e.g. `MatchAction::DebugPause`, `Pause`, `Unpause`) for
    /// `slot` and folds the resulting pause snapshot into every seat's session.
    pub fn match_action(
        &mut self,
        slot: SlotId,
        action: dotaoss_proto::MatchAction,
    ) -> Result<(), GymError> {
        if self.poisoned {
            return Err(GymError::Poisoned);
        }
        if self.game.is_over() {
            return Err(GymError::MatchOver);
        }
        let _ = self.position(slot)?;
        let streams = self.game.match_action(slot, action)?;
        for (seat, (session, stream)) in self.sessions.iter_mut().zip(streams).enumerate() {
            for message in stream {
                session
                    .ingest(message, &mut ())
                    .map_err(|error| session_error(seat, error))?;
            }
        }
        Ok(())
    }

    /// Resumes a match paused by `MatchAction::DebugPause`. The next step advances again.
    pub fn resume_debug_pause(&mut self) {
        self.game.resume_debug_pause();
    }

    pub fn seat_count(&self) -> usize {
        self.sessions.len()
    }

    pub fn session(&self, slot: SlotId) -> Result<&BotSession, GymError> {
        Ok(&self.sessions[self.position(slot)?])
    }

    /// Recent refused orders across all seats in roster order.
    pub fn refusals(&self) -> Vec<dotaoss_bot_sdk::OrderRefusal> {
        self.sessions
            .iter()
            .flat_map(|session| session.refusals().iter().cloned())
            .collect()
    }

    pub(crate) fn seat_at(&self, position: usize) -> &BotSession {
        &self.sessions[position]
    }

    // Streams are in roster order. Missing slots do not leave holes in the roster.
    fn position(&self, slot: SlotId) -> Result<usize, GymError> {
        self.sessions
            .iter()
            .position(|s| s.slot() == Some(slot))
            .ok_or(GymError::Config("unknown match seat"))
    }

    pub fn issue(&mut self, slot: SlotId, order: IssuedOrder) -> Result<u32, GymError> {
        self.ready()?;
        let seat = self.position(slot)?;
        if self.orders[seat].len() >= MAX_ORDERS_PER_TICK {
            return Err(GymError::OrderBatch {
                seat,
                len: self.orders[seat].len() + 1,
            });
        }
        let (sessions, orders) = (&mut self.sessions, &mut self.orders);
        let mut seat_ref = sessions[seat]
            .seated()
            .map_err(|e| session_error(seat, e))?;
        let seen = seat_ref.latest();
        let seq = seat_ref
            .issue_unchecked(order, seen, |outgoing| {
                orders[seat].push(outgoing.clone());
                Ok::<_, core::convert::Infallible>(())
            })
            .map_err(|e| session_error(seat, e))?;
        Ok(seq)
    }

    fn ready(&self) -> Result<(), GymError> {
        if self.poisoned {
            return Err(GymError::Poisoned);
        }
        if self.game.is_over() {
            return Err(GymError::MatchOver);
        }
        if let Some(limit) = self.game.tick_limit()
            && self.tick() >= limit
        {
            return Err(GymError::TickLimit {
                tick: self.tick(),
                limit,
            });
        }
        Ok(())
    }

    fn refuse_paused_orders(&mut self) {
        for (session, orders) in self.sessions.iter_mut().zip(&mut self.orders) {
            for order in orders.drain(..) {
                session.ingest_rejection(order.seq, dotaoss_proto::RejectReason::NotReady);
            }
        }
        self.lines.iter_mut().for_each(Vec::clear);
    }

    pub fn step(&mut self) -> Result<Stepped, GymError> {
        if self.game.is_paused() {
            self.ready()?;
            self.refuse_paused_orders();
            return Ok(Stepped {
                tick: self.tick(),
                outcome: None,
                limited: false,
                paused: true,
            });
        }
        let advance = self.advance(1, |_| {})?;
        Ok(Stepped {
            tick: self.tick(),
            outcome: advance.winner,
            limited: advance.limited,
            paused: false,
        })
    }

    pub(crate) fn act(
        &mut self,
        action: &impl crate::SeatActions,
        ticks: u32,
    ) -> Result<Advance, GymError> {
        for seat in 0..self.sessions.len() {
            for order in action.seat(seat).iter().flatten() {
                self.issue(
                    self.sessions[seat].slot().expect("seated session"),
                    order.clone(),
                )?;
            }
            let lines = action.lines(seat);
            if lines.len() > crate::MAX_LINES_PER_TICK {
                return Err(GymError::LineBatch {
                    seat,
                    len: lines.len(),
                });
            }
            self.lines[seat].extend_from_slice(lines);
        }
        self.advance(ticks, |_| {})
    }

    fn advance(
        &mut self,
        ticks: u32,
        mut record: impl FnMut(&dotaoss_world::local::LocalSharedStep),
    ) -> Result<Advance, GymError> {
        self.ready()?;
        let seats = self.seat_count();
        let batches: [&[OutgoingOrder]; MAX_SEATS] =
            std::array::from_fn(|i| self.orders.get(i).map_or(&[][..], Vec::as_slice));
        let lines: [&[Line]; MAX_SEATS] =
            std::array::from_fn(|i| self.lines.get(i).map_or(&[][..], Vec::as_slice));
        let result =
            self.game
                .advance_ticks(&batches[..seats], &lines[..seats], ticks, |step, local| {
                    record(&step);
                    fold_tick(&mut self.sessions, step.streams, local)
                });
        self.orders.iter_mut().for_each(Vec::clear);
        self.lines.iter_mut().for_each(Vec::clear);
        result
    }

    /// Validate every seat before invoking any policy. A failed decision never reaches a ledger.
    pub fn step_with(&mut self, bots: &mut [&mut dyn Bot]) -> Result<Stepped, GymError> {
        self.ready()?;
        self.validate(bots)?;
        if self.game.is_paused() {
            self.refuse_paused_orders();
            return Ok(Stepped {
                tick: self.tick(),
                outcome: None,
                limited: false,
                paused: true,
            });
        }
        self.decide(bots)?;
        self.step()
    }

    fn decide(&mut self, bots: &mut [&mut dyn Bot]) -> Result<(), GymError> {
        self.poisoned = true;
        for (bot, controller) in bots.iter_mut().zip(&mut self.controllers) {
            controller.think(*bot, &self.sessions, self.game.tick())?;
        }
        self.submit()
    }

    /// One match loop for all controllers. The caller can request the cutoff observation
    /// for diagnostics. No order can reach the world after the last step.
    fn run(
        &mut self,
        mut decide: impl FnMut(&mut Self) -> Result<(), GymError>,
        mut record: impl FnMut(&dotaoss_world::local::LocalSharedStep),
        observe_cutoff: bool,
    ) -> Result<(), GymError> {
        for _ in 0..=crate::MAX_TICK_LIMIT {
            match self.ready() {
                Ok(()) => {}
                Err(GymError::TickLimit { .. }) if observe_cutoff => return decide(self),
                Err(GymError::TickLimit { .. }) => return Ok(()),
                Err(error) => return Err(error),
            }
            decide(self)?;
            if self.game.is_paused() {
                self.refuse_paused_orders();
                return Ok(());
            }
            if self.advance(1, &mut record)?.winner.is_some() {
                return Ok(());
            }
        }
        Err(GymError::TickLimit {
            tick: self.tick(),
            limit: crate::MAX_TICK_LIMIT,
        })
    }

    fn validate(&mut self, bots: &[&mut dyn Bot]) -> Result<(), GymError> {
        if bots.is_empty() || bots.len() > self.seat_count() {
            return Err(GymError::Config(
                "expected between one controller and the number of seats",
            ));
        }
        if !self.controllers.is_empty() {
            if bots.len() != self.controllers.len()
                || bots
                    .iter()
                    .zip(&self.controllers)
                    .any(|(bot, controller)| bot.seats() != controller.commands.seats())
            {
                return Err(GymError::Config("bot seat plan changed"));
            }
            return Ok(());
        }
        let mut used = [false; MAX_SEATS];
        let mut controllers = Vec::with_capacity(bots.len());
        for bot in bots {
            let slots = bot.seats();
            let commands =
                Commands::for_seats(slots).map_err(|_| GymError::Config("invalid bot seat set"))?;
            let team = self.session(slots[0])?.team();
            for &slot in slots {
                if self.session(slot)?.team() != team {
                    return Err(GymError::Config("a bot cannot control both teams"));
                }
                if std::mem::replace(&mut used[usize::from(slot.index())], true) {
                    return Err(GymError::Config("bot seats overlap"));
                }
            }
            let seed = seat_seed(self.seed, usize::from(slots[0].index()));
            controllers.push(Controller {
                commands,
                rng: BotRng::new(seed),
            });
        }
        self.controllers = controllers;
        Ok(())
    }

    fn submit(&mut self) -> Result<(), GymError> {
        for controller in &self.controllers {
            for &slot in controller.commands.seats() {
                let seat = self.position(slot)?;
                if !self.orders[seat].is_empty() || !self.lines[seat].is_empty() {
                    return Err(GymError::Config("cannot issue for a bot-controlled seat"));
                }
            }
        }
        let mut actions = Vec::new();
        for controller in &self.controllers {
            for (slot, line) in controller.commands.lines() {
                let seat = self.position(slot)?;
                self.lines[seat].push(line.clone());
            }
            for (slot, order) in controller.commands.iter() {
                let seat = self.position(slot)?;
                let session = &mut self.sessions[seat];
                if delivery(session, order.clone()) == Delivery::Send {
                    let mut seat_ref = session.seated().map_err(|e| session_error(seat, e))?;
                    let seen = seat_ref.latest();
                    let orders = &mut self.orders[seat];
                    seat_ref
                        .issue_unchecked(order.clone(), seen, |outgoing| {
                            orders.push(outgoing.clone());
                            Ok::<_, core::convert::Infallible>(())
                        })
                        .map_err(|e| session_error(seat, e))?;
                }
            }
            for (slot, action) in controller.commands.actions() {
                let _ = self.position(slot)?;
                actions.push((slot, *action));
            }
        }
        for (slot, action) in actions {
            if let Ok(streams) = self.game.match_action(slot, action) {
                for (seat, (session, stream)) in self.sessions.iter_mut().zip(streams).enumerate() {
                    for message in stream {
                        session
                            .ingest(message, &mut ())
                            .map_err(|error| session_error(seat, error))?;
                    }
                }
            }
        }
        self.poisoned = false;
        Ok(())
    }
}

#[derive(Clone)]
struct Controller {
    commands: Commands,
    rng: BotRng,
}

impl Controller {
    fn think(
        &mut self,
        bot: &mut dyn Bot,
        sessions: &[BotSession],
        tick: u32,
    ) -> Result<(), GymError> {
        self.commands.clear();
        let mut controlled = [&sessions[0]; MAX_SEATS / 2];
        let count = self.commands.seats().len();
        for (view, &slot) in controlled.iter_mut().zip(self.commands.seats()) {
            *view = sessions
                .iter()
                .find(|s| s.slot() == Some(slot))
                .ok_or(GymError::Config("missing controlled seat"))?;
        }
        let turn = Turn {
            tick: dotaoss_proto::Tick::new(tick),
            sessions: &controlled[..count],
            rng: &mut self.rng,
        };
        let seats = &controlled[..count];
        bot.think(turn, &mut self.commands)
            .map_err(|e| GymError::Bot(e.to_string()))?;
        if bot.seats() != self.commands.seats()
            || bot
                .seats()
                .iter()
                .copied()
                .map(Some)
                .ne(seats.iter().map(|session| session.slot()))
        {
            return Err(GymError::Config("bot seat plan changed"));
        }
        Ok(())
    }
}

#[path = "teams.rs"]
mod teams;
pub use teams::TeamStats;

impl Seated<Privileged> {
    pub fn truth(&self) -> Truth<'_> {
        self.game.truth()
    }
    pub fn hash(&self) -> u64 {
        self.truth().hash()
    }
    pub fn fork(&self) -> Self {
        Self {
            game: self.game.clone(),
            sessions: self.sessions.clone(),
            orders: self.orders.clone(),
            lines: self.lines.clone(),
            seed: self.seed,
            controllers: self.controllers.clone(),
            poisoned: self.poisoned,
        }
    }
}

pub fn play_match(spec: &MatchSpec, bots: &mut [&mut dyn Bot]) -> Result<MatchResult, GymError> {
    let mut game = Seated::<Player>::new(spec)?;
    game.validate(bots)?;
    if game
        .controllers
        .iter()
        .map(|controller| controller.commands.seats().len())
        .sum::<usize>()
        != game.seat_count()
    {
        return Err(GymError::Config("every match seat needs a bot"));
    }
    game.run(|game| game.decide(bots), |_| {}, false)?;
    let ticks = game.tick();
    let (outcome, stats) = match game.game.result() {
        Some((team, stats)) => (outcome_from_winner(Some(team), false), stats.clone()),
        None => (
            outcome_from_winner(None, game.is_paused()),
            game.game.stats(),
        ),
    };
    Ok(MatchResult {
        outcome,
        stats,
        ticks,
    })
}

const fn outcome_from_winner(winner: Option<Team>, paused: bool) -> MatchOutcome {
    match winner {
        Some(Team::Neutral) => MatchOutcome::Draw,
        Some(team) => MatchOutcome::Won(team),
        None if paused => MatchOutcome::Stopped,
        None => MatchOutcome::Cut,
    }
}

fn fold_tick(
    sessions: &mut [BotSession],
    mut streams: Vec<Vec<LocalMessage>>,
    local: &mut LocalMatch,
) -> Result<(), GymError> {
    // Once the seats accept a new view, their previous views can be returned.
    let mut retired = [None, None];
    for record in sessions.iter().filter_map(|s| s.previous_arc()) {
        if let Some(side) = record.view.viewer.and_then(dotaoss_core::side_index) {
            retired[side].get_or_insert_with(|| Arc::clone(record));
        }
    }
    fold_local(sessions, &mut streams)?;
    local.recycle_streams(streams);
    local.recycle_snapshots(retired.map(|record| record.map(LocalMessage::Tick)));
    Ok(())
}

fn fold_local(
    sessions: &mut [BotSession],
    streams: &mut [Vec<LocalMessage>],
) -> Result<(), GymError> {
    let mut cursors = [0usize; MAX_SEATS];
    let mut dirty_sides = [false; 2];
    let seat_count = sessions.len().min(streams.len());
    loop {
        // Consume all leading non-Tick wire messages per seat before folding the shared tick.
        for seat in 0..seat_count {
            while let Some(LocalMessage::Wire(wire)) = streams[seat].get(cursors[seat]) {
                let msg = (**wire).clone();
                let sync_needed = matches!(
                    msg,
                    ServerMsg::Heard(_) | ServerMsg::WorkshopCastability(_)
                );
                sessions[seat]
                    .ingest(msg, &mut ())
                    .map_err(|error| session_error(seat, error))?;
                if sync_needed
                    && let Some(side) = dotaoss_core::side_index(sessions[seat].team())
                {
                    dirty_sides[side] = true;
                }
                cursors[seat] += 1;
            }
        }

        // Group seats whose next message shares the same Arc<SideRecord> pointer (at most 2 sides).
        let mut groups: [(usize, *const dotaoss_proto::SideRecord, [usize; MAX_SEATS], usize); 2] =
            [(0, std::ptr::null(), [0; MAX_SEATS], 0); 2];
        let mut group_count = 0usize;
        let mut extra_ticks: Vec<(usize, Arc<dotaoss_proto::SideRecord>)> = Vec::new();
        for seat in 0..seat_count {
            let Some(LocalMessage::Tick(record)) = streams[seat].get(cursors[seat]) else {
                continue;
            };
            let ptr = Arc::as_ptr(record);
            if let Some(group) = groups[..group_count].iter_mut().find(|g| g.1 == ptr) {
                group.2[group.3] = seat;
                group.3 += 1;
            } else if group_count < groups.len() {
                let mut seats = [0; MAX_SEATS];
                seats[0] = seat;
                groups[group_count] = (seat, ptr, seats, 1);
                group_count += 1;
            } else {
                extra_ticks.push((seat, Arc::clone(record)));
            }
        }
        if group_count == 0 && extra_ticks.is_empty() {
            break;
        }
        for &(first_seat, _, ref seat_buf, len) in &groups[..group_count] {
            if let Some(LocalMessage::Tick(record)) = streams[first_seat].get(cursors[first_seat]) {
                let shared =
                    SharedTeamView::new(sessions[first_seat].statics(), Arc::clone(record))
                        .map_err(|error| session_error(first_seat, error))?;
                BotSession::fold_shared_team_view(sessions, &seat_buf[..len], &shared)
                    .map_err(|(seat, error)| session_error(seat, error))?;
                if let Some(side) = dotaoss_core::side_index(shared.team()) {
                    dirty_sides[side] = false;
                }
            }
            for &seat in &seat_buf[..len] {
                cursors[seat] += 1;
            }
        }
        for (seat, record) in extra_ticks {
            let shared = SharedTeamView::new(sessions[seat].statics(), record)
                .map_err(|error| session_error(seat, error))?;
            BotSession::fold_shared_team_view(sessions, &[seat], &shared)
                .map_err(|(seat, error)| session_error(seat, error))?;
            cursors[seat] += 1;
        }
    }

    // Sync shared TeamMemory once per side if a Heard or WorkshopCastability arrived after the last Tick.
    for (side, &dirty) in dirty_sides.iter().enumerate() {
        if dirty {
            let mut side_seats = [0usize; MAX_SEATS];
            let mut len = 0usize;
            for (seat, session) in sessions.iter().enumerate() {
                if dotaoss_core::side_index(session.team()) == Some(side) {
                    side_seats[len] = seat;
                    len += 1;
                }
            }
            BotSession::sync_shared_team_memory(sessions, &side_seats[..len]);
        }
    }

    for stream in streams.iter_mut() {
        stream.clear();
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
    use dotaoss_proto::{HeroId, Pick, SlotId, Team};

    #[test]
    fn local_view_fanout_keeps_only_the_current_and_previous_team_frames() {
        let picks = (0..10)
            .map(|slot| Pick {
                slot: SlotId::new(slot).expect("slot"),
                team: if slot < 5 { Team::Radiant } else { Team::Dire },
                hero: HeroId::PUDGE,
            })
            .collect();
        let spec = MatchSpec::solo_mid(picks, 13, 60);
        let (mut game, opening) = Game::<Player>::new_shared(&spec).unwrap();
        let Some(ServerMsg::MatchStart { info }) = opening[0][0].as_wire() else {
            panic!("expected opening match terms");
        };
        let statics = MatchStatic::new(info).unwrap();
        let mut sessions: Vec<_> = info
            .picks
            .iter()
            .map(|pick| {
                BotSession::seat(statics.clone(), pick.slot, None, SessionOptions::default())
                    .unwrap()
            })
            .collect();
        let mut history = Vec::new();
        let mut buffers = Vec::new();
        let mut tick = 0;
        game.advance_ticks(&[&[][..]; 10], &[], 8, |step, local| {
            let views = [0, 5].map(|seat| {
                let LocalMessage::Tick(record) = &step.streams[seat][0] else {
                    panic!("idle seat received a Tick record");
                };
                assert!(!record.view.units.is_empty());
                (Arc::downgrade(record), record.view.units.as_ptr())
            });
            fold_tick(&mut sessions, step.streams, local)?;
            let pointers = views.each_ref().map(|(_, ptr)| *ptr);
            if tick >= 3 {
                assert_eq!(pointers, buffers[tick - 3]);
            }
            buffers.push(pointers);
            for (view, _) in views {
                // 5 per-seat ClientSession::current references + 1 shared TeamMemory::record reference.
                assert_eq!(view.strong_count(), 6);
                history.push((tick, view));
            }
            for side in [0..5, 5..10] {
                let first_mem = sessions[side.start].team_memory().expect("team memory");
                for seat in side {
                    assert!(Arc::ptr_eq(
                        first_mem,
                        sessions[seat].team_memory().expect("team memory")
                    ));
                }
            }
            assert!(history.iter().all(|(at, view)| {
                let expected = if *at == tick {
                    6
                } else if *at + 1 == tick {
                    5
                } else {
                    0
                };
                view.strong_count() == expected
            }));
            tick += 1;
            Ok::<_, GymError>(())
        })
        .unwrap();
        drop(sessions);
        assert!(history.iter().all(|(_, view)| view.upgrade().is_none()));
    }

    #[test]
    fn match_outcome_distinguishes_won_draw_cut_and_stopped() {
        assert_eq!(
            outcome_from_winner(Some(Team::Radiant), false),
            MatchOutcome::Won(Team::Radiant)
        );
        assert_eq!(
            outcome_from_winner(Some(Team::Dire), false),
            MatchOutcome::Won(Team::Dire)
        );
        assert_eq!(
            outcome_from_winner(Some(Team::Neutral), false),
            MatchOutcome::Draw
        );
        assert_eq!(outcome_from_winner(None, false), MatchOutcome::Cut);
        assert_eq!(outcome_from_winner(None, true), MatchOutcome::Stopped);
    }
}

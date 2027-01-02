//! Vectorised in-process matches with owned workers: [`Envs`].

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use dotaoss_bot_sdk::Commands;

use crate::{
    Access, GameId, GymError, MAX_ADVANCE_TICKS, MAX_QUEUE, MAX_SLOTS, MAX_THREADS, Match,
    MatchSpec, Player, Report, Start, WorkerConfig,
};

type NextFn = Arc<dyn Fn(GameId) -> (MatchSpec, Start) + Send + Sync>;

enum EnvJob<A: Access> {
    Start {
        position: usize,
        id: GameId,
        reply: SyncSender<EnvReply<A>>,
    },
    Step {
        position: usize,
        id: GameId,
        game: Box<Match<A>>,
        orders: Commands,
        reply: SyncSender<EnvReply<A>>,
    },
}

enum EnvFailure {
    Error(GymError),
    Panicked,
}

type EnvOutcome<A> = Result<(GameId, Box<Match<A>>, Option<(GameId, Report)>), EnvFailure>;
type EnvReply<A> = (usize, EnvOutcome<A>);
type Collected<A> = (Vec<(GameId, Box<Match<A>>)>, Vec<(GameId, Report)>);

/// Vectorised matches stepped together on an owned worker pool.
///
/// Each place runs an endless sequence of matches (`GameId { slot: place, game: 0, 1, … }`):
/// when a match finishes during [`Envs::step`], its `(GameId, Report)` is returned in place order
/// and the next match starts on the same worker before the step returns.
///
/// Results are independent of worker thread count and queue size. `Envs<Privileged>` exposes
/// [`Match::critic`] on each entry of [`Envs::games`]; `Envs<Player>` does not.
pub struct Envs<A: Access = Player> {
    sender: Option<SyncSender<EnvJob<A>>>,
    threads: Vec<JoinHandle<()>>,
    reply_tx: SyncSender<EnvReply<A>>,
    reply_rx: Receiver<EnvReply<A>>,
    ids: Vec<GameId>,
    games: Vec<Match<A>>,
    poisoned: bool,
}

impl<A: Access> Envs<A> {
    /// Creates `places` concurrent matches (`1..=MAX_SLOTS`), stepping 1 tick per [`Envs::step`].
    pub fn new(
        workers: WorkerConfig,
        places: usize,
        next: impl Fn(GameId) -> MatchSpec + Send + Sync + 'static,
    ) -> Result<Self, GymError> {
        Self::with_decision_ticks(workers, places, 1, next)
    }

    /// Creates `places` concurrent matches, advancing `decision_ticks` ticks per [`Envs::step`].
    pub fn with_decision_ticks(
        workers: WorkerConfig,
        places: usize,
        decision_ticks: u32,
        next: impl Fn(GameId) -> MatchSpec + Send + Sync + 'static,
    ) -> Result<Self, GymError> {
        Self::with_start(workers, places, decision_ticks, move |id| {
            (next(id), Start::Fresh)
        })
    }

    /// Creates `places` concurrent matches with custom [`Start`] per game (fresh, late, or
    /// checkpointed).
    pub fn with_start(
        workers: WorkerConfig,
        places: usize,
        decision_ticks: u32,
        next: impl Fn(GameId) -> (MatchSpec, Start) + Send + Sync + 'static,
    ) -> Result<Self, GymError> {
        if !(1..=MAX_THREADS).contains(&workers.threads) {
            return Err(GymError::Config("worker threads must be 1..=MAX_THREADS"));
        }
        if !(1..=MAX_QUEUE).contains(&workers.queue) {
            return Err(GymError::Config("worker queue must be 1..=MAX_QUEUE"));
        }
        if !(1..=MAX_SLOTS).contains(&places) {
            return Err(GymError::Config("Envs places must be 1..=MAX_SLOTS"));
        }
        if !(1..=MAX_ADVANCE_TICKS).contains(&decision_ticks) {
            return Err(GymError::Config(
                "decision_ticks must be 1..=MAX_ADVANCE_TICKS",
            ));
        }

        let next: NextFn = Arc::new(next);
        let (sender, receiver) = sync_channel::<EnvJob<A>>(workers.queue);
        let receiver = Arc::new(Mutex::new(receiver));
        let mut threads = Vec::with_capacity(workers.threads);
        for index in 0..workers.threads {
            let receiver = Arc::clone(&receiver);
            let next = Arc::clone(&next);
            let cpus = workers.cpus.clone();
            let handle = std::thread::Builder::new()
                .name(format!("{}-{index}", workers.name))
                .spawn(move || {
                    if let Some(cpus) = cpus
                        && let Err(error) = crate::topology::pin_current_thread(&cpus)
                    {
                        tracing::warn!(worker = index, %error, "failed to pin worker thread");
                    }
                    worker_loop(&receiver, &next, decision_ticks);
                })
                .map_err(|_| GymError::Config("a worker thread could not be spawned"))?;
            threads.push(handle);
        }

        let (reply_tx, reply_rx) = sync_channel(places);
        let mut envs = Self {
            sender: Some(sender),
            threads,
            reply_tx,
            reply_rx,
            ids: Vec::with_capacity(places),
            games: Vec::with_capacity(places),
            poisoned: false,
        };
        envs.start_all(places)?;
        Ok(envs)
    }

    fn start_all(&mut self, places: usize) -> Result<(), GymError> {
        let sender = self.sender.as_ref().ok_or(GymError::Stopped)?;
        for position in 0..places {
            let id = GameId {
                slot: position,
                game: 0,
            };
            sender
                .send(EnvJob::Start {
                    position,
                    id,
                    reply: self.reply_tx.clone(),
                })
                .map_err(|_| GymError::Stopped)?;
        }
        let (slots, _) = self.collect(places)?;
        for (id, game) in slots {
            self.ids.push(id);
            self.games.push(*game);
        }
        Ok(())
    }

    /// Current live matches in place order.
    #[must_use]
    pub fn games(&self) -> &[Match<A>] {
        &self.games
    }

    /// Mutable access to live matches in place order.
    pub fn games_mut(&mut self) -> &mut [Match<A>] {
        &mut self.games
    }

    /// Active [`GameId`] of each place, in place order.
    #[must_use]
    pub fn game_ids(&self) -> &[GameId] {
        &self.ids
    }

    /// Applies one [`Commands`] batch per place, advances every match by `decision_ticks`, and
    /// returns the `(GameId, Report)` of every match that finished on this step in place order.
    pub fn step(&mut self, orders: &[Commands]) -> Result<Vec<(GameId, Report)>, GymError> {
        if self.poisoned {
            return Err(GymError::Poisoned);
        }
        let count = self.games.len();
        if orders.len() != count {
            return Err(GymError::ActionCount {
                expected: count,
                got: orders.len(),
            });
        }
        let sender = self.sender.as_ref().ok_or(GymError::Stopped)?;
        self.poisoned = true;
        let drained_games = std::mem::take(&mut self.games);
        let drained_ids = std::mem::take(&mut self.ids);
        let mut submitted = 0usize;
        let mut send_err = None;
        for (position, ((id, game), batch)) in drained_ids
            .into_iter()
            .zip(drained_games)
            .zip(orders)
            .enumerate()
        {
            if send_err.is_some() {
                continue;
            }
            let job = EnvJob::Step {
                position,
                id,
                game: Box::new(game),
                orders: batch.clone(),
                reply: self.reply_tx.clone(),
            };
            match sender.send(job) {
                Ok(()) => submitted += 1,
                Err(_) => send_err = Some(GymError::Stopped),
            }
        }
        let (slots, finished) = self.collect(submitted)?;
        if let Some(error) = send_err {
            return Err(error);
        }
        for (id, game) in slots {
            self.ids.push(id);
            self.games.push(*game);
        }
        self.poisoned = false;
        Ok(finished)
    }

    fn collect(&mut self, count: usize) -> Result<Collected<A>, GymError> {
        let mut slots: Vec<Option<(GameId, Box<Match<A>>)>> = (0..count).map(|_| None).collect();
        let mut finished: Vec<Option<(GameId, Report)>> = (0..count).map(|_| None).collect();
        let mut failure: Option<(usize, EnvFailure)> = None;
        for _ in 0..count {
            let (position, outcome) = self.reply_rx.recv().expect("Envs retains a reply sender");
            match outcome {
                Ok((id, game, done)) => {
                    slots[position] = Some((id, game));
                    finished[position] = done;
                }
                Err(error) => {
                    if failure.as_ref().is_none_or(|(first, _)| position < *first) {
                        failure = Some((position, error));
                    }
                }
            }
        }
        if let Some((position, error)) = failure {
            return Err(match error {
                EnvFailure::Error(err) => err,
                EnvFailure::Panicked => GymError::Panicked { position },
            });
        }
        let ready = slots
            .into_iter()
            .map(|entry| entry.expect("every submitted place replied"))
            .collect();
        let reports = finished.into_iter().flatten().collect();
        Ok((ready, reports))
    }
}

impl<A: Access> Drop for Envs<A> {
    fn drop(&mut self) {
        self.sender.take();
        for handle in self.threads.drain(..) {
            if handle.join().is_err() {
                tracing::warn!("dotaoss_gym Envs worker panicked during shutdown");
            }
        }
    }
}

fn worker_loop<A: Access>(
    receiver: &Mutex<Receiver<EnvJob<A>>>,
    next: &NextFn,
    decision_ticks: u32,
) {
    loop {
        let job = match receiver.lock() {
            Ok(rx) => rx.recv(),
            Err(_) => return,
        };
        let Ok(job) = job else { return };
        serve_job(job, next, decision_ticks);
    }
}

fn serve_job<A: Access>(job: EnvJob<A>, next: &NextFn, decision_ticks: u32) {
    let (position, reply) = match &job {
        EnvJob::Start {
            position, reply, ..
        }
        | EnvJob::Step {
            position, reply, ..
        } => (*position, reply.clone()),
    };
    let mut answered = false;
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let result = run_job(job, next, decision_ticks);
        #[expect(
            clippy::let_underscore_must_use,
            reason = "Envs may have dropped after an earlier error"
        )]
        let _ = reply.send((position, result));
        answered = true;
    }));
    if let Err(payload) = outcome {
        drop_payload(payload);
        if !answered {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "Envs may have dropped before panic reply"
            )]
            let _ = reply.send((position, Err(EnvFailure::Panicked)));
        }
    }
}

fn drop_payload(payload: Box<dyn Any + Send>) {
    if let Err(second) = catch_unwind(AssertUnwindSafe(|| drop(payload)))
        && let Err(third) = catch_unwind(AssertUnwindSafe(|| drop(second)))
    {
        std::mem::forget(third);
    }
}

fn run_job<A: Access>(job: EnvJob<A>, next: &NextFn, decision_ticks: u32) -> EnvOutcome<A> {
    match job {
        EnvJob::Start { id, .. } => {
            let (spec, start) = next(id);
            let game = Match::<A>::start(&spec, start).map_err(EnvFailure::Error)?;
            Ok((id, Box::new(game), None))
        }
        EnvJob::Step {
            id,
            mut game,
            orders,
            ..
        } => {
            game.give_direct(&orders).map_err(EnvFailure::Error)?;
            let progress = game.advance(decision_ticks).map_err(EnvFailure::Error)?;
            if progress.done() || progress.paused {
                let meta = A::take_meta(&mut game.game).map_err(EnvFailure::Error)?;
                let mut report = game.stop();
                report.meta = meta;
                let next_id = id.next().map_err(EnvFailure::Error)?;
                let (spec, start) = next(next_id);
                let fresh = Match::<A>::start(&spec, start).map_err(EnvFailure::Error)?;
                Ok((next_id, Box::new(fresh), Some((id, report))))
            } else {
                Ok((id, game, None))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{End, Privileged, derive_seed};
    use dotaoss_bot_sdk::attack;
    use dotaoss_proto::{AttackTarget, HeroId, Pick, SlotId, Team};

    fn run_envs(threads: usize) -> Vec<(GameId, u64, u32, End)> {
        let mut envs = Envs::<Privileged>::with_decision_ticks(
            WorkerConfig {
                threads,
                queue: 4,
                cpus: None,
                name: "envs-test".to_owned(),
            },
            4,
            3,
            |id| {
                let picks = vec![
                    Pick {
                        slot: SlotId::of::<0>(),
                        team: Team::Radiant,
                        hero: HeroId::PUDGE,
                    },
                    Pick {
                        slot: SlotId::of::<1>(),
                        team: Team::Dire,
                        hero: HeroId::SHADOW_FIEND,
                    },
                ];
                let seed = id.seed(77, 1).expect("seed");
                MatchSpec::solo_mid(picks, seed, 25)
            },
        )
        .expect("envs");

        let mut reports = Vec::new();
        for step_idx in 0..20 {
            let mut batch = Vec::with_capacity(envs.games().len());
            for (place, game) in envs.games().iter().enumerate() {
                // Privileged Envs exposes critic() beside actor SeatView.
                assert!(game.critic().tick() >= 1);
                let mut cmds = game.commands();
                for seat in game.seats() {
                    if let Some(hero) = seat.hero() {
                        let draw =
                            derive_seed(step_idx, place as u64, u64::from(seat.slot().index()));
                        if draw.is_multiple_of(3) {
                            let _ = hero.pos;
                            cmds.push(
                                seat.slot(),
                                attack(AttackTarget::Pos(seat.enemy_fountain())),
                            )
                            .expect("stage order");
                        }
                    }
                }
                batch.push(cmds);
            }
            for (id, report) in envs.step(&batch).expect("step") {
                reports.push((id, report.digest, report.ticks, report.end));
            }
        }
        reports
    }

    #[test]
    fn envs_is_deterministic_across_worker_thread_counts() {
        let one = run_envs(1);
        let four = run_envs(4);
        assert!(
            one.len() >= 8,
            "expected every place to complete >= 2 games"
        );
        assert_eq!(one, four);
    }
}

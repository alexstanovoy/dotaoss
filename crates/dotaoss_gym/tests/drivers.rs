//! The drivers' contracts under misuse and failure, on episodes that simulate nothing.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;

use dotaoss_gym::{Episode, GameId, GymError, Lockstep, Tournament, WorkerConfig, Workers};

#[derive(Debug, PartialEq, Eq)]
struct Error(GymError);

impl From<GymError> for Error {
    fn from(error: GymError) -> Self {
        Self(error)
    }
}

/// A panic payload whose own destructor panics.
struct Bomb;

impl Drop for Bomb {
    fn drop(&mut self) {
        panic!("the panic payload's destructor panics too");
    }
}

/// What a step does besides counting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Count,
    /// Panics with a payload that panics when dropped.
    Bomb,
}

/// A game that only counts its steps and lasts `plan` steps.
struct Steps {
    id: GameId,
    steps: u64,
    length: u64,
}

impl Episode for Steps {
    type Shared = ();
    type Plan = u64;
    type Action = Act;
    type Finished = u64;
    type Error = Error;

    fn start(_: &(), id: GameId, length: u64) -> Result<Self, Error> {
        Ok(Self {
            id,
            steps: 0,
            length,
        })
    }

    fn step(&mut self, _: &(), act: Act) -> Result<Option<u64>, Error> {
        if act == Act::Bomb {
            std::panic::panic_any(Bomb);
        }
        self.steps += 1;
        Ok((self.steps == self.length).then_some(self.steps))
    }

    fn game(&self) -> GameId {
        self.id
    }
}

fn one_worker() -> WorkerConfig {
    WorkerConfig {
        threads: 1,
        queue: 1,
        cpus: None,
        name: "drivers".to_owned(),
    }
}

fn steps(env: &Lockstep<'_, Steps>) -> Vec<u64> {
    env.episodes().iter().map(|episode| episode.steps).collect()
}

/// Runs `test` on its own thread and fails, rather than hangs, when it does not end in time.
/// The deadline is a hang guard only: a passing run ends in milliseconds.
fn or_hangs(test: impl FnOnce() + Send + 'static) {
    let (done, finished) = channel();
    std::thread::spawn(move || {
        test();
        done.send(()).expect("the watchdog waits");
    });
    finished
        .recv_timeout(dotaoss_dev_features::hang_guard())
        .expect("the test finished: a driver hung or the test panicked");
}

#[test]
fn a_panic_whose_payload_panics_when_dropped_is_answered_and_the_worker_lives_on() {
    or_hangs(|| {
        std::thread::scope(|scope| {
            let workers = Workers::spawn(scope, one_worker(), &()).expect("workers");
            let mut failing: Lockstep<Steps> =
                Lockstep::start(workers.clone(), vec![0, 1], &100).expect("started");
            assert_eq!(
                failing.step([Act::Count, Act::Bomb], &100, |_, _| {}),
                Err(Error(GymError::Panicked { position: 1 }))
            );
            // The only worker still serves another driver.
            let mut healthy: Lockstep<Steps> =
                Lockstep::start(workers, vec![2], &100).expect("started");
            healthy
                .step([Act::Count], &100, |_, _| {})
                .expect("the worker survived");
            assert_eq!(steps(&healthy), [1]);
        });
    });
}

/// Error conversions of [`Counted`], which only one test uses.
static CONVERSIONS: AtomicUsize = AtomicUsize::new(0);

/// An error type whose conversions are counted where the caller's code runs.
#[derive(Debug)]
struct Counted;

impl From<GymError> for Counted {
    fn from(_: GymError) -> Self {
        CONVERSIONS.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

/// [`Steps`] with a counted error type.
struct Quiet(Steps);

impl Episode for Quiet {
    type Shared = ();
    type Plan = u64;
    type Action = ();
    type Finished = u64;
    type Error = Counted;

    fn start(_: &(), id: GameId, length: u64) -> Result<Self, Counted> {
        Ok(Self(Steps {
            id,
            steps: 0,
            length,
        }))
    }

    fn step(&mut self, _: &(), (): ()) -> Result<Option<u64>, Counted> {
        Ok(self.0.step(&(), Act::Count).expect("counting never fails"))
    }

    fn game(&self) -> GameId {
        self.0.id
    }
}

#[test]
fn a_successful_job_converts_no_error() {
    std::thread::scope(|scope| {
        let workers = Workers::spawn(scope, one_worker(), &()).expect("workers");
        let mut env: Lockstep<Quiet> =
            Lockstep::start(workers.clone(), vec![0, 1], &3).expect("started");
        let mut tournament: Tournament<Quiet> =
            Tournament::new(workers, 1, [2, 2, 2], 2).expect("started");
        for _ in 0..4 {
            env.step([(); 2], &3, |_, _| {}).expect("a step");
        }
        while !tournament.is_over() {
            let count = tournament.live().len();
            tournament
                .step(vec![(); count], |_, _| Ok(()))
                .expect("a round");
        }
        assert_eq!(CONVERSIONS.load(Ordering::Relaxed), 0);
    });
}

#[test]
fn a_wrong_action_count_steps_no_episode_and_leaves_the_driver_usable() {
    std::thread::scope(|scope| {
        let workers = Workers::spawn(scope, one_worker(), &()).expect("workers");
        let mut env: Lockstep<Steps> =
            Lockstep::start(workers.clone(), vec![0, 1], &100).expect("started");
        let short = env.step([Act::Count], &100, |_, _| {});
        assert_eq!(
            short,
            Err(Error(GymError::ActionCount {
                expected: 2,
                got: 1
            }))
        );
        let long = env.step([Act::Count; 3], &100, |_, _| {});
        assert_eq!(
            long,
            Err(Error(GymError::ActionCount {
                expected: 2,
                got: 3
            }))
        );
        assert_eq!(steps(&env), [0, 0], "no episode moved");
        env.step([Act::Count; 2], &100, |_, _| {})
            .expect("a full batch after a refused one");
        assert_eq!(steps(&env), [1, 1]);

        let mut tournament: Tournament<Steps> =
            Tournament::new(workers, 1, [5, 5], 2).expect("started");
        assert_eq!(
            tournament.step([Act::Count], |_, _| Ok(())),
            Err(Error(GymError::ActionCount {
                expected: 2,
                got: 1
            }))
        );
        let moved: Vec<u64> = tournament.live().iter().map(|e| e.steps).collect();
        assert_eq!(moved, [0, 0]);
        tournament
            .step([Act::Count; 2], |_, _| Ok(()))
            .expect("a full batch after a refused one");
    });
}

#[test]
fn a_failure_in_the_middle_of_a_step_spends_the_driver() {
    std::thread::scope(|scope| {
        let workers = Workers::spawn(scope, one_worker(), &()).expect("workers");
        let mut env: Lockstep<Steps> =
            Lockstep::start(workers.clone(), vec![0, 1], &100).expect("started");
        assert_eq!(
            env.step([Act::Bomb, Act::Count], &100, |_, _| {}),
            Err(Error(GymError::Panicked { position: 0 }))
        );
        for _ in 0..2 {
            assert_eq!(
                env.step([Act::Count; 2], &100, |_, _| {}),
                Err(Error(GymError::Poisoned))
            );
        }
        let mut tournament: Tournament<Steps> =
            Tournament::new(workers, 1, [5, 5], 2).expect("started");
        assert_eq!(
            tournament.step([Act::Count, Act::Bomb], |_, _| Ok(())),
            Err(Error(GymError::Panicked { position: 1 }))
        );
        assert_eq!(
            tournament.step([Act::Count; 2], |_, _| Ok(())),
            Err(Error(GymError::Poisoned))
        );
    });
}

/// A game that panics on every step with its action as the payload.
struct Thrower(GameId);

impl Episode for Thrower {
    type Shared = ();
    type Plan = ();
    type Action = Arc<Vec<u8>>;
    type Finished = ();
    type Error = Error;

    fn start(_: &(), id: GameId, (): ()) -> Result<Self, Error> {
        Ok(Self(id))
    }

    fn step(&mut self, _: &(), payload: Arc<Vec<u8>>) -> Result<Option<()>, Error> {
        std::panic::panic_any(payload)
    }

    fn game(&self) -> GameId {
        self.0
    }
}

#[test]
fn an_ordinary_panic_payload_is_freed_before_the_driver_hears_of_it() {
    std::thread::scope(|scope| {
        let workers = Workers::spawn(scope, one_worker(), &()).expect("workers");
        for _ in 0..16 {
            let payload = Arc::new(vec![7u8; 1 << 20]);
            let witness = Arc::downgrade(&payload);
            let mut env: Lockstep<Thrower> =
                Lockstep::start(workers.clone(), vec![0], &()).expect("started");
            assert_eq!(
                env.step([payload], &(), |_, _| {}),
                Err(Error(GymError::Panicked { position: 0 }))
            );
            assert!(witness.upgrade().is_none(), "the payload was dropped");
        }
    });
}

/// A panic payload whose destructor panics again, with the data it holds as that panic's
/// payload: an ordinary one.
struct Twice(Option<Arc<Vec<u8>>>);

impl Drop for Twice {
    fn drop(&mut self) {
        std::panic::panic_any(self.0.take());
    }
}

/// A game whose every step panics with a [`Twice`] of its action; the shared counter counts the
/// steps that ran.
struct Relay(GameId);

impl Episode for Relay {
    type Shared = AtomicUsize;
    type Plan = ();
    type Action = Arc<Vec<u8>>;
    type Finished = ();
    type Error = Error;

    fn start(_: &AtomicUsize, id: GameId, (): ()) -> Result<Self, Error> {
        Ok(Self(id))
    }

    fn step(&mut self, ran: &AtomicUsize, data: Arc<Vec<u8>>) -> Result<Option<()>, Error> {
        ran.fetch_add(1, Ordering::Relaxed);
        std::panic::panic_any(Twice(Some(data)))
    }

    fn game(&self) -> GameId {
        self.0
    }
}

type Tracked = (Vec<Arc<Vec<u8>>>, Vec<std::sync::Weak<Vec<u8>>>);

fn megabytes(count: usize) -> Tracked {
    let data: Vec<_> = (0..count).map(|_| Arc::new(vec![9u8; 1 << 20])).collect();
    let witnesses = data.iter().map(Arc::downgrade).collect();
    (data, witnesses)
}

fn live(witnesses: &[std::sync::Weak<Vec<u8>>]) -> usize {
    witnesses
        .iter()
        .filter(|witness| witness.upgrade().is_some())
        .count()
}

#[test]
fn a_destructors_ordinary_second_payload_is_dropped_too() {
    let ran = AtomicUsize::new(0);
    let (data, witnesses) = megabytes(16);
    std::thread::scope(|scope| {
        let workers = Workers::spawn(scope, one_worker(), &ran).expect("workers");
        let mut env: Lockstep<Relay> =
            Lockstep::start(workers.clone(), (0..16).collect(), &()).expect("started");
        assert_eq!(
            env.step(data, &(), |_, _| {}),
            Err(Error(GymError::Panicked { position: 0 }))
        );
        // The pool still takes healthy jobs after a double-panicking payload.
        assert!(Lockstep::<Relay>::start(workers, vec![0], &()).is_ok());
    });
    assert_eq!(ran.load(Ordering::Relaxed), 16);
    assert_eq!(live(&witnesses), 0);
}

/// Panics whenever a panic is turned into it: caller code running on the driver's thread.
#[derive(Debug, PartialEq, Eq)]
struct Touchy(GymError);

impl From<GymError> for Touchy {
    fn from(error: GymError) -> Self {
        assert!(
            !matches!(error, GymError::Panicked { .. }),
            "the conversion panics"
        );
        Self(error)
    }
}

/// [`Steps`] whose error converts with a panic.
struct TouchySteps(Steps);

impl Episode for TouchySteps {
    type Shared = ();
    type Plan = u64;
    type Action = Act;
    type Finished = u64;
    type Error = Touchy;

    fn start(_: &(), id: GameId, length: u64) -> Result<Self, Touchy> {
        Ok(Self(Steps {
            id,
            steps: 0,
            length,
        }))
    }

    fn step(&mut self, _: &(), act: Act) -> Result<Option<u64>, Touchy> {
        self.0.step(&(), act).map_err(|Error(error)| Touchy(error))
    }

    fn game(&self) -> GameId {
        self.0.id
    }
}

fn unwinds(step: impl FnOnce()) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(step)).is_err()
}

#[test]
fn a_driver_whose_callers_code_unwinds_mid_step_is_spent() {
    std::thread::scope(|scope| {
        let workers = Workers::spawn(scope, one_worker(), &()).expect("workers");
        let mut env: Lockstep<TouchySteps> =
            Lockstep::start(workers.clone(), vec![0, 1], &100).expect("started");
        assert!(unwinds(|| drop(env.step(
            [Act::Bomb, Act::Count],
            &100,
            |_, _| {}
        ))));
        assert_eq!(
            env.step([Act::Count; 2], &100, |_, _| {}),
            Err(Touchy(GymError::Poisoned))
        );
        let mut tournament: Tournament<TouchySteps> =
            Tournament::new(workers.clone(), 0, [100, 100], 2).expect("started");
        assert!(unwinds(|| drop(
            tournament.step([Act::Bomb, Act::Count], |_, _| Ok(()))
        )));
        assert_eq!(
            tournament.step([Act::Count; 2], |_, _| Ok(())),
            Err(Touchy(GymError::Poisoned))
        );
        let mut env: Lockstep<TouchySteps> =
            Lockstep::start(workers.clone(), vec![0, 1], &1).expect("started");
        assert!(unwinds(|| {
            drop(env.step([Act::Count; 2], &1, |_, _: u64| -> () {
                panic!("booking fails")
            }))
        }));
        assert_eq!(
            env.step([Act::Count; 2], &1, |_, _| {}),
            Err(Touchy(GymError::Poisoned))
        );
        let mut tournament: Tournament<TouchySteps> =
            Tournament::new(workers, 0, [1, 1], 2).expect("started");
        assert!(unwinds(|| {
            drop(
                tournament.step([Act::Count; 2], |_, _| -> Result<(), Touchy> {
                    panic!("booking fails")
                }),
            )
        }));
        assert_eq!(
            tournament.step([Act::Count; 2], |_, _| Ok(())),
            Err(Touchy(GymError::Poisoned))
        );
    });
}

/// A plan that holds a handle to the pool its games run on.
#[derive(Clone)]
struct Owning<'scope> {
    pool: Workers<'scope, Captive<'scope>>,
}

struct Captive<'scope> {
    id: GameId,
    _pool: Workers<'scope, Captive<'scope>>,
}

impl<'scope> Episode for Captive<'scope> {
    type Shared = ();
    type Plan = Owning<'scope>;
    type Action = ();
    type Finished = ();
    type Error = Error;

    fn start(_: &(), id: GameId, plan: Owning<'scope>) -> Result<Self, Error> {
        Ok(Self {
            id,
            _pool: plan.pool,
        })
    }

    fn step(&mut self, _: &(), (): ()) -> Result<Option<()>, Error> {
        Ok(None)
    }

    fn game(&self) -> GameId {
        self.id
    }
}

#[test]
fn a_healthy_pool_shuts_down_once_its_games_and_handles_are_dropped() {
    or_hangs(|| {
        std::thread::scope(|scope| {
            let config = WorkerConfig {
                queue: 3,
                ..one_worker()
            };
            let workers = Workers::spawn(scope, config, &()).expect("workers");
            let plan = Owning {
                pool: workers.clone(),
            };
            let mut env: Lockstep<Captive> =
                Lockstep::start(workers, vec![0, 1, 2], &plan).expect("started");
            assert_eq!(env.step([(), (), ()], &plan, |_, _| {}), Ok(()));
            drop(env);
            drop(plan);
        });
    });
}

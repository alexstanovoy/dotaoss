//! Deadlines for admission resources whose owner may be waiting for the simulation.

use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::Instant;

type Key = (Instant, u64);
type Cleanup = Box<dyn FnOnce() + Send>;

#[derive(Clone, Default)]
pub struct AdmissionDeadlines {
    owner: Arc<Owner>,
}

#[derive(Default)]
struct Owner {
    schedule: Arc<Schedule>,
}

#[derive(Default)]
struct Schedule {
    state: Mutex<State>,
    wake: Condvar,
}

#[derive(Default)]
struct State {
    actions: BTreeMap<Key, Cleanup>,
    next: u64,
    stopped: bool,
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.schedule
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .stopped = true;
        self.schedule.wake.notify_one();
    }
}

/// A registered deadline, cancelled when the resource is finished or admitted.
pub(crate) struct AdmissionDeadline {
    deadlines: AdmissionDeadlines,
    key: Key,
}

impl AdmissionDeadline {
    pub(crate) fn cancel(&self) {
        let schedule = &self.deadlines.owner.schedule;
        let removed = schedule
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .actions
            .remove(&self.key);
        if removed.is_some() {
            schedule.wake.notify_one();
        }
    }
}

impl Drop for AdmissionDeadline {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl AdmissionDeadlines {
    pub fn start() -> io::Result<Self> {
        let deadlines = Self::default();
        let schedule = Arc::clone(&deadlines.owner.schedule);
        thread::Builder::new()
            .name("dotaoss-admission-deadlines".into())
            .spawn(move || schedule.run())?;
        Ok(deadlines)
    }

    pub(crate) fn arm(
        &self,
        due: Instant,
        cleanup: impl FnOnce() + Send + 'static,
    ) -> AdmissionDeadline {
        let schedule = &self.owner.schedule;
        let mut state = schedule
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let key = (due, state.next);
        state.next = state.next.wrapping_add(1);
        state.actions.insert(key, Box::new(cleanup));
        drop(state);
        schedule.wake.notify_one();
        AdmissionDeadline {
            deadlines: self.clone(),
            key,
        }
    }

    #[cfg(test)]
    pub(crate) fn expire_at(&self, now: Instant) {
        loop {
            let action = self
                .owner
                .schedule
                .state
                .lock()
                .expect("admission timer lock")
                .take_due(now);
            let Some(action) = action else { return };
            action();
        }
    }
}

impl State {
    fn next_due(&self) -> Option<Instant> {
        self.actions.first_key_value().map(|((due, _), _)| *due)
    }

    fn take_due(&mut self, now: Instant) -> Option<Cleanup> {
        if self.next_due()? > now {
            return None;
        }
        self.actions.pop_first().map(|(_, action)| action)
    }
}

impl Schedule {
    fn run(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        while !state.stopped {
            let now = Instant::now();
            if let Some(action) = state.take_due(now) {
                drop(state);
                action();
                state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            } else if let Some(due) = state.next_due() {
                state = self
                    .wake
                    .wait_timeout(state, due - now)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            } else {
                state = self
                    .wake
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }
    }
}

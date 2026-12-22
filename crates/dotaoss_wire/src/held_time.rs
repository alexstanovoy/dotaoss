//! Time for a listening server under test that stands still until the test moves it.

use std::io;
use std::sync::mpsc::channel;
use std::time::Duration;

use crate::MonoTime;
use crate::server::AdmissionDeadlines;
use crate::time::VirtualClock;

/// The network runtime and the clock of one server over real sockets (see [`crate::server::Listeners::held_by`]).
///
/// However long a busy machine takes to run a thread, no idle timeout, heartbeat or deadline of the server comes
/// due before [`Self::advance`] brings it about.
pub struct HeldTime {
    clock: VirtualClock,
    deadlines: AdmissionDeadlines,
}

impl HeldTime {
    /// Starts the runtime on a thread of its own, at [`MonoTime::ZERO`]. It runs as long as this or a connection does.
    pub fn start() -> io::Result<Self> {
        Ok(Self {
            clock: VirtualClock::new(),
            deadlines: AdmissionDeadlines::start_held()?,
        })
    }

    /// Moves time on by `by` at once: whatever falls due meanwhile happens after it, late.
    #[expect(clippy::expect_used, reason = "test-support helper")]
    pub fn advance(&self, by: Duration) {
        let (done, moved) = channel();
        let clock = self.clock.clone();
        let (runtime, _running) = self.deadlines.runtime_handle().expect("started");
        runtime.spawn(async move {
            tokio::time::advance(by).await;
            clock.advance(by);
            done.send(()).expect("the caller waits");
        });
        moved.recv().expect("the held runtime runs");
    }

    /// The time since [`Self::start`] that [`Self::advance`] let pass.
    #[must_use]
    pub fn now(&self) -> MonoTime {
        self.clock.now()
    }

    /// The runtime, for connections that are spawned without a server.
    #[must_use]
    pub fn deadlines(&self) -> AdmissionDeadlines {
        self.deadlines.clone()
    }

    pub(crate) fn clock(&self) -> VirtualClock {
        self.clock.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_stands_still_until_it_is_advanced_however_idle_the_runtime_is() {
        let time = HeldTime::start().expect("runtime");
        let (fired, heard) = channel();
        let deadline = time.deadlines().arm(Duration::from_secs(60), move || {
            fired.send(()).expect("the test waits");
        });
        // Every step takes the runtime through its idle state, where paused time would move on by itself.
        for _ in 0..59 {
            time.advance(Duration::from_secs(1));
            assert!(heard.try_recv().is_err(), "due only after 60 s");
        }
        assert_eq!(time.now(), MonoTime::from_secs(59));
        time.advance(Duration::from_secs(1));
        heard
            .recv_timeout(dotaoss_dev_features::hang_guard())
            .expect("due now");
        drop(deadline.expect("armed"));
    }

    #[test]
    fn a_connections_time_is_the_held_one_on_whatever_thread_it_is_read() {
        let time = HeldTime::start().expect("runtime");
        time.advance(Duration::from_secs(7));
        let read = time.deadlines().now().expect("started");
        assert_eq!(read, MonoTime::from_secs(7));
    }
}

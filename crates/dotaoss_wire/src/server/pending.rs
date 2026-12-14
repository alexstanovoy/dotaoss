//! Reservations follow completed connections through the simulation's adoption inbox.

use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};

use super::{AdmissionDeadline, AdmissionDeadlines, FrameStream, Place, Places, Split};

/// Completed TCP/WebSocket connections awaiting adoption; handshakes have a separate pool.
pub const MAX_PENDING_CONNECTIONS: usize = 64;

/// Time completed transports can spend waiting for the simulation to adopt them.
const PENDING_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub(super) struct PendingAdmissions {
    held: Arc<AtomicUsize>,
    sources: Places,
    deadlines: AdmissionDeadlines,
}

impl PendingAdmissions {
    pub(super) fn new(deadlines: AdmissionDeadlines) -> Self {
        Self {
            held: Arc::default(),
            sources: Places::default(),
            deadlines,
        }
    }

    pub(super) fn take(&self, peer: Option<IpAddr>) -> Option<PendingAdmission> {
        let source = self
            .sources
            .take(peer.unwrap_or(Ipv4Addr::UNSPECIFIED.into()))?;
        self.held
            .try_update(Ordering::AcqRel, Ordering::Acquire, |held| {
                (held < MAX_PENDING_CONNECTIONS).then_some(held + 1)
            })
            .ok()?;
        Some(PendingAdmission {
            held: Arc::clone(&self.held),
            _source: source,
            deadlines: self.deadlines.clone(),
        })
    }
}

pub(super) struct PendingAdmission {
    held: Arc<AtomicUsize>,
    _source: Place,
    deadlines: AdmissionDeadlines,
}

impl PendingAdmission {
    pub(super) fn stream(self, stream: Box<dyn FrameStream>) -> Box<dyn FrameStream> {
        Box::new(self.stream_at(stream, Instant::now()))
    }

    fn stream_at(self, stream: Box<dyn FrameStream>, now: Instant) -> PendingStream {
        let peer = stream.peer();
        let stream = Arc::new(Mutex::new(Some(stream)));
        let pending = Arc::clone(&stream);
        let due = now + PENDING_TIMEOUT;
        let deadline = self.deadlines.arm(due, move || {
            let expired = pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            drop(expired);
        });
        PendingStream {
            _deadline: deadline,
            stream,
            peer,
            due,
            _admission: self,
        }
    }
}

impl Drop for PendingAdmission {
    fn drop(&mut self) {
        self.held.fetch_sub(1, Ordering::AcqRel);
    }
}

struct PendingStream {
    _deadline: AdmissionDeadline,
    stream: Arc<Mutex<Option<Box<dyn FrameStream>>>>,
    peer: Option<IpAddr>,
    due: Instant,
    // Keep the queue slot and the source reservation even after closing the socket. Otherwise
    // a stalled server could accumulate arbitrarily many expired entries in its event channel.
    _admission: PendingAdmission,
}

impl PendingStream {
    fn take(&self, now: impl FnOnce() -> Instant) -> io::Result<Box<dyn FrameStream>> {
        let (stream, in_time) = {
            let mut slot = self.stream.lock().unwrap_or_else(PoisonError::into_inner);
            (slot.take(), now() < self.due)
        };
        match stream {
            Some(stream) if in_time => Ok(stream),
            _ => Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "pending admission expired",
            )),
        }
    }
}

impl FrameStream for PendingStream {
    fn peer(&self) -> Option<IpAddr> {
        self.peer
    }

    fn split(
        self: Box<Self>,
        id: dotaoss_proto::PlayerId,
        timeout: Option<Duration>,
    ) -> io::Result<Split> {
        self.take(Instant::now)?.split(id, timeout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::PlayerId;
    use std::sync::atomic::AtomicBool;

    struct Watched(Arc<AtomicBool>);

    impl FrameStream for Watched {
        fn split(self: Box<Self>, _: PlayerId, _: Option<Duration>) -> io::Result<Split> {
            panic!("the test drops the pending transport before splitting");
        }
    }

    impl Drop for Watched {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    #[test]
    fn pending_transports_expire_while_their_queue_slots_stay_reserved() {
        let timers = AdmissionDeadlines::default();
        let pool = PendingAdmissions::new(timers.clone());
        let dropped = Arc::new(AtomicBool::new(false));
        let now = Instant::now();
        let due = now + PENDING_TIMEOUT;
        let mut pending: Vec<_> = (1..=MAX_PENDING_CONNECTIONS)
            .map(|source| {
                pool.take(Some(Ipv4Addr::new(127, 0, 0, source as u8).into()))
                    .unwrap()
                    .stream_at(Box::new(Watched(Arc::clone(&dropped))), now)
            })
            .collect();
        timers.expire_at(due - Duration::from_nanos(1));
        assert!(!dropped.load(Ordering::Relaxed));
        timers.expire_at(due);
        assert!(
            pending
                .iter()
                .all(|entry| entry.stream.lock().unwrap().is_none())
        );
        assert!(dropped.load(Ordering::Relaxed));
        let fresh = Some(Ipv4Addr::new(127, 0, 0, 200).into());
        assert!(
            pool.take(fresh).is_none(),
            "the queue still holds all of its entries"
        );
        assert!(
            matches!(pending[0].take(|| due), Err(error) if error.kind() == io::ErrorKind::TimedOut)
        );
        drop(pending.pop());
        assert!(
            pool.take(fresh).is_some(),
            "consuming one entry returns its slot"
        );
    }

    #[test]
    fn a_pending_transport_cannot_be_adopted_after_its_deadline_even_before_cleanup_runs() {
        let timers = AdmissionDeadlines::default();
        let pool = PendingAdmissions::new(timers);
        let dropped = Arc::new(AtomicBool::new(false));
        let now = Instant::now();
        let pending = pool
            .take(None)
            .unwrap()
            .stream_at(Box::new(Watched(Arc::clone(&dropped))), now);
        assert!(
            matches!(pending.take(|| now + PENDING_TIMEOUT), Err(error) if error.kind() == io::ErrorKind::TimedOut)
        );
        assert!(dropped.load(Ordering::Relaxed));
    }
}

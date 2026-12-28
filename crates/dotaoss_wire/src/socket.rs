//! The two socket [`Transport`]s: the blocking [`Link`] with timeouts, and a
//! threaded [`Net`] whose poll never blocks the caller. Both answer the
//! server's pings themselves and dial the server again after the connection
//! breaks, by a [`Redial`] policy.
#![allow(
    clippy::disallowed_types,
    reason = "the connect deadline and receive timing read the clock"
)]

mod frames;
mod tcp;
#[cfg(feature = "websocket")]
mod ws;

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::task::Waker;
use std::thread;
use std::time::{Duration, Instant};

use dotaoss_proto::{ClientMsg, ServerMsg};

use crate::client::{Conn, Delivery};
use crate::receipts::Receipt;
use crate::redial::{Redial, Rejoin, redial};
use crate::transport::{DEFAULT_IO_TIMEOUT, Transport};
use crate::weight::message_weight;
use crate::{Build, ClientConfig};
pub(crate) use frames::FrameSink;
use frames::{FrameSource, FrameStream, send_message};

pub use frames::Endpoint;
#[cfg(any(test, feature = "test-support"))]
pub use tcp::TcpTestClient;
pub use tcp::open_tcp;
#[cfg(feature = "websocket")]
pub use ws::TlsConfig;

use crate::inbox::{MAX_INBOX, MAX_INBOX_BYTES};
/// How often a reader waiting for room looks whether its caller is gone.
const INBOX_RECHECK: Duration = Duration::from_millis(100);
/// How often a reader that waits for room speaks to the server, which would otherwise take its
/// silence for a dead link: well within the shortest idle bound a server may be set to.
const KEEP_ALIVE: Duration = Duration::from_millis(500);

/// What the reader hands its caller, with the counted bytes it holds.
type Inbound = (std::io::Result<ServerMsg>, usize);

/// One framed connection that blocks on every read, up to a timeout.
///
/// A connection that breaks (an error, the timeout, a reset) is dialed again
/// inside [`Transport::recv`], and the stream goes on with the server's
/// welcome to the fresh connection; a send that fails is kept for it. A clean
/// close by the server is the end.
pub struct Link {
    endpoint: Endpoint,
    build_id: [u8; 32],
    timeout: Duration,
    redial: Redial,
    rejoin: Rejoin,
    stream: Box<dyn FrameStream>,
    receive_wait: Duration,
    /// Why the connection broke while sending; the next receive dials again.
    broken: Option<std::io::Error>,
    /// The memory every message goes out in.
    frame: Vec<u8>,
}

impl Link {
    /// Dial the selected carrier with the application's build identity.
    pub fn open(
        endpoint: Endpoint,
        timeout: Duration,
        config: ClientConfig,
    ) -> std::io::Result<Self> {
        if timeout.is_zero() {
            return Err(std::io::Error::other("server I/O timeout must be positive"));
        }
        Ok(Self {
            stream: endpoint.open(config.build_id, timeout, timeout)?,
            endpoint,
            build_id: config.build_id,
            timeout,
            redial: Redial::DEFAULT,
            rejoin: Rejoin::new(),
            receive_wait: Duration::ZERO,
            broken: None,
            frame: Vec::new(),
        })
    }

    /// The same link, dialing again by `redial` after a break;
    /// [`Redial::OFF`] makes a break the caller's error.
    pub fn with_redial(mut self, redial: Redial) -> Self {
        self.redial = redial;
        self
    }

    fn write(&mut self, message: &ClientMsg) -> std::io::Result<()> {
        send_message(&mut *self.stream, message, &mut self.frame)
    }

    fn read_message(&mut self) -> std::io::Result<Option<ServerMsg>> {
        let read = self.stream.read_message();
        self.receive_wait = self.receive_wait.saturating_add(self.stream.take_wait());
        read
    }

    /// Dials again after `cause`, when that is wanted.
    fn reconnect(&mut self, cause: std::io::Error) -> std::io::Result<()> {
        if !may_redial(self.redial, &self.rejoin, &cause) {
            return Err(cause);
        }
        let (endpoint, build_id, timeout) = (&self.endpoint, self.build_id, self.timeout);
        let mut spent = self.rejoin.spent;
        let rejoin = &mut self.rejoin;
        let dialed = redial(
            self.redial,
            &mut spent,
            cause,
            thread::sleep,
            || endpoint.open(build_id, timeout, timeout),
            |mut stream| {
                stream.send_frames(&rejoin.greeting()?)?;
                Ok(stream)
            },
        );
        self.rejoin.spent = spent;
        self.stream = dialed?;
        self.broken = None;
        Ok(())
    }
}

impl Transport for Link {
    fn recv(&mut self) -> std::io::Result<Option<ServerMsg>> {
        self.receive_wait = Duration::ZERO;
        loop {
            let cause = if let Some(cause) = self.broken.take_if(|err| !is_peer_closed(err)) {
                cause
            } else {
                let drain = self.broken.is_some();
                match self.read_message() {
                    Ok(Some(ServerMsg::Ping)) => {
                        if !drain {
                            self.broken = self.write(&ClientMsg::Pong).err();
                        }
                        continue;
                    }
                    Ok(Some(message)) if self.rejoin.heard(&message) => self.rejoin.again(),
                    Ok(Some(message)) => {
                        if self.rejoin.finished() {
                            self.broken = None;
                        }
                        return Ok(Some(message));
                    }
                    Ok(None) => match self.broken.take() {
                        Some(cause) if !self.rejoin.finished() => cause,
                        _ => return Ok(None),
                    },
                    Err(read_err) if read_err.kind() == ErrorKind::InvalidData => {
                        self.broken = None;
                        read_err
                    }
                    Err(read_err) => self.broken.take().unwrap_or(read_err),
                }
            };
            self.reconnect(cause)?;
        }
    }

    fn take_receive_wait(&mut self) -> Option<Duration> {
        Some(std::mem::take(&mut self.receive_wait))
    }

    fn wants_compression(&self) -> bool {
        true
    }

    fn send(&mut self, message: &ClientMsg) -> std::io::Result<()> {
        let message = outgoing(self.redial, &mut self.rejoin, message);
        match self.write(&message) {
            Err(error) if may_redial(self.redial, &self.rejoin, &error) => {
                self.rejoin.unsent(message);
                self.broken = Some(error);
                Ok(())
            }
            sent => sent,
        }
    }
}

/// The message as it goes out: noted for a later connection when the
/// transport dials again.
fn outgoing(policy: Redial, rejoin: &mut Rejoin, message: &ClientMsg) -> ClientMsg {
    if policy.attempts > 0 {
        rejoin.outgoing(message)
    } else {
        message.clone()
    }
}

/// Whether a connection broken by `cause` is dialed again: the policy allows
/// it, the match has not ended, and the server's stream was not corrupt.
fn may_redial(policy: Redial, rejoin: &Rejoin, cause: &std::io::Error) -> bool {
    policy.attempts > 0 && rejoin.wanted() && cause.kind() != ErrorKind::InvalidData
}

/// Whether `error` indicates the peer has already closed or reset its side, so buffered
/// inbound messages (such as `MatchOver` or `MatchAborted`) should be drained before redialing.
fn is_peer_closed(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::BrokenPipe | ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
    )
}

/// A socket with a reader thread behind it.
///
/// Messages wait in a bounded channel; [`Net::poll`] hands over whatever has
/// arrived without ever blocking the render loop, and [`Transport::recv`]
/// waits for the next one. The reader answers the server's pings, and after
/// a break dials again in the background while the caller goes on: sends
/// meanwhile are kept for the fresh connection, and [`Net::is_redialing`]
/// says so.
pub struct Net<B> {
    build: std::marker::PhantomData<B>,
    shared: Arc<Shared>,
    /// What the reader read, then the error that stopped it, if one did.
    inbox: Receiver<Inbound>,
    /// The error [`Net::poll`] met, kept for the next [`Transport::recv`].
    failure: Option<std::io::Error>,
}

const UP: u8 = 0;
const REDIALING: u8 = 1;
const CLOSED: u8 = 2;

/// Orders and lobby updates buffered while `REDIALING` after the fresh stream's greeting went out.
const MAX_PENDING_AFTER_GREET: usize = 64;

/// The writing half of a [`Net`] and its state, shared by the caller and the
/// reader thread.
struct Shared {
    out: Mutex<Outgoing>,
    build_id: [u8; 32],
    io_timeout: Duration,
    state: AtomicU8,
    close_status: std::sync::atomic::AtomicU16,
    build_mismatch: Mutex<Option<crate::BuildMismatchError>>,
    /// Counted bytes (wire or decoded heap weight) of the messages in the inbox.
    held: Mutex<usize>,
    /// Signalled when the caller takes messages out of the inbox.
    taken: Condvar,
    /// The clock the meter is stamped on: monotonic, from the connection's start.
    epoch: Instant,
    #[cfg(test)]
    test_elapsed: Mutex<Option<Duration>>,
    controls: Mutex<Conn>,
    waker: Mutex<Option<Waker>>,
}

struct Outgoing {
    sink: Box<dyn FrameSink>,
    redial: Redial,
    rejoin: Rejoin,
    /// A send failed or the link is reconnecting: sends queue for the fresh
    /// connection until the server confirms it (`UP`), rather than writing into
    /// a broken or unconfirmed sink.
    broken: bool,
    /// The fresh stream was greeted during `REDIALING`; later sends buffer here
    /// until `UP` (flushed) or the next redial attempt (moved to `rejoin.unsent`).
    greeted: bool,
    pending_after_greet: VecDeque<ClientMsg>,
    /// The reader thread has exited for good.
    closed: bool,
    /// The memory every message goes out in.
    frame: Vec<u8>,
}

impl Outgoing {
    fn write(&mut self, message: &ClientMsg) -> std::io::Result<()> {
        send_message(&mut *self.sink, message, &mut self.frame)
    }

    /// Sends one message; one that fails (or arrives while reconnecting) while
    /// a redial will follow is kept for the fresh connection and is no error.
    fn send(&mut self, message: &ClientMsg) -> std::io::Result<()> {
        let message = outgoing(self.redial, &mut self.rejoin, message);
        if self.broken {
            if !self.closed && self.redial.attempts > 0 && self.rejoin.wanted() {
                if self.greeted {
                    self.defer_after_greet(message);
                } else {
                    self.rejoin.unsent(message);
                }
                return Ok(());
            }
            return Err(std::io::Error::new(
                ErrorKind::BrokenPipe,
                "the connection is broken",
            ));
        }
        match self.write(&message) {
            Err(error) if may_redial(self.redial, &self.rejoin, &error) => {
                self.rejoin.unsent(message);
                if is_peer_closed(&error) {
                    // Peer already closed/reset: let the reader drain any buffered MatchOver
                    // or MatchAborted instead of discarding the receive queue via shutdown(Both).
                    self.broken = true;
                } else {
                    self.break_off();
                }
                Ok(())
            }
            sent => sent,
        }
    }

    fn defer_after_greet(&mut self, msg: ClientMsg) {
        if matches!(
            msg,
            ClientMsg::Order { .. }
                | ClientMsg::SeatOrder { .. }
                | ClientMsg::Cheat { .. }
                | ClientMsg::Draft(
                    dotaoss_proto::DraftAction::PickHero(_)
                        | dotaoss_proto::DraftAction::SetReady(_)
                )
                | ClientMsg::ViewAs { .. }
                | ClientMsg::Compress(_)
        ) {
            if self.pending_after_greet.len() == MAX_PENDING_AFTER_GREET {
                self.pending_after_greet.pop_front();
            }
            self.pending_after_greet.push_back(msg);
        }
    }

    fn drain_pending_to_rejoin(&mut self) {
        for msg in self.pending_after_greet.drain(..) {
            self.rejoin.unsent(msg);
        }
    }

    /// Marks the connection broken and wakes the reader.
    fn break_off(&mut self) {
        self.broken = true;
        self.sink.abort();
    }
}

impl Shared {
    fn new(
        sink: Box<dyn FrameSink>,
        redial: Redial,
        io_timeout: Duration,
        config: ClientConfig,
    ) -> Arc<Self> {
        Arc::new(Self {
            out: Mutex::new(Outgoing {
                sink,
                redial,
                rejoin: Rejoin::new(),
                broken: false,
                greeted: false,
                pending_after_greet: VecDeque::new(),
                closed: false,
                frame: Vec::new(),
            }),
            build_id: config.build_id,
            io_timeout,
            state: AtomicU8::new(UP),
            close_status: std::sync::atomic::AtomicU16::new(0),
            build_mismatch: Mutex::new(None),
            held: Mutex::new(0),
            taken: Condvar::new(),
            epoch: Instant::now(),
            #[cfg(test)]
            test_elapsed: Mutex::default(),
            controls: Mutex::default(),
            waker: Mutex::new(None),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Outgoing> {
        self.out
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The server answers on the fresh connection: the redial is over. A
    /// connection that opened but is not answered (a black hole, a held
    /// seat) is still being redialed.
    /// Queues a message for the caller once the inbox has room for its bytes
    /// (an empty inbox takes any one); false when the caller is gone.
    fn hand_over(
        self: &Arc<Self>,
        tx: &SyncSender<Inbound>,
        stream: &mut dyn FrameSource,
        msg: ServerMsg,
    ) -> bool {
        self.hand_over_with(tx, stream, msg, Instant::now, |held| {
            drop(
                self.taken
                    .wait_timeout(held, INBOX_RECHECK)
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
            );
        })
    }

    fn hand_over_with(
        self: &Arc<Self>,
        tx: &SyncSender<Inbound>,
        stream: &mut dyn FrameSource,
        mut msg: ServerMsg,
        now: impl Fn() -> Instant,
        mut wait: impl FnMut(MutexGuard<'_, usize>),
    ) -> bool {
        let bytes = message_weight(&msg);
        let mut last_word = now();
        loop {
            let mut held = self
                .held
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if *held == 0 || held.saturating_add(bytes) <= MAX_INBOX_BYTES {
                // Counted before it can be taken, so that the caller's release never runs ahead.
                *held = held.saturating_add(bytes);
                match tx.try_send((Ok(msg), bytes)) {
                    Ok(()) => {
                        drop(held);
                        self.wake();
                        return true;
                    }
                    Err(TrySendError::Disconnected(_)) => return false,
                    Err(TrySendError::Full((Ok(kept), _))) => {
                        debug_assert!(
                            *held >= bytes,
                            "socket inbox held {} bytes, rolling back {bytes}",
                            *held
                        );
                        *held = held.saturating_sub(bytes);
                        msg = kept;
                    }
                    Err(TrySendError::Full((Err(_), _))) => {
                        debug_assert!(
                            *held >= bytes,
                            "socket inbox held {} bytes, rolling back {bytes}",
                            *held
                        );
                        *held = held.saturating_sub(bytes);
                        return false;
                    }
                }
            }
            if Arc::strong_count(self) == 1 {
                return false;
            }
            wait(held);
            // A caller that does not take messages (a minimised window draws no frames) must not
            // cost the seat: the server lets go of a client it has not heard from, and this thread
            // answers its pings only while it reads.
            if now().duration_since(last_word) >= KEEP_ALIVE {
                let skip_keep_alive = {
                    let out = self.lock();
                    out.broken || out.rejoin.finished()
                };
                if skip_keep_alive {
                    // The write half is already broken (for example, a peer-closed send while
                    // draining `MatchOver`) or the match is finished; avoid aborting the socket
                    // or discarding the message being handed over.
                    last_word = now();
                    continue;
                }
                if !self.answer_ping() {
                    // The connection is broken and is dialed again: what it was to hand over
                    // belongs to it and goes with it, and the next read tells the reader so.
                    return true;
                }
                if stream.write_queued().is_err() {
                    self.lock().break_off();
                    return true;
                }
                last_word = now();
            }
        }
    }

    fn wake(&self) {
        let waker = self
            .waker
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// The caller took messages of `bytes` payload bytes out of the inbox.
    fn release(&self, bytes: usize) {
        if bytes > 0 {
            let mut held = self
                .held
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            debug_assert!(
                *held >= bytes,
                "socket inbox held {} bytes, releasing {bytes}",
                *held
            );
            *held = held.saturating_sub(bytes);
            drop(held);
            self.taken.notify_one();
        }
    }

    fn heard_from_server(&self) -> bool {
        if self
            .state
            .compare_exchange(REDIALING, UP, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            return false;
        }
        let mut out = self.lock();
        out.broken = false;
        out.greeted = false;
        while let Some(msg) = out.pending_after_greet.pop_front() {
            if out.write(&msg).is_err() {
                out.rejoin.unsent(msg);
                out.drain_pending_to_rejoin();
                out.break_off();
                break;
            }
        }
        true
    }

    fn elapsed(&self) -> Duration {
        #[cfg(test)]
        if let Some(elapsed) = *self
            .test_elapsed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
        {
            return elapsed;
        }
        self.epoch.elapsed()
    }

    /// Sends a probe when one is due, stamped as the socket takes it.
    fn probe_if_due(&self) {
        let due = self.controls().probe(self.elapsed());
        if let Some(probe) = due {
            let mut out = self.lock();
            if !out.broken && out.write(&probe).is_err() {
                out.break_off();
            }
        }
    }

    fn controls(&self) -> MutexGuard<'_, Conn> {
        self.controls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Sends a `Pong`; false, with the connection marked broken, when it cannot.
    fn answer_ping(&self) -> bool {
        let mut out = self.lock();
        if out.broken {
            return false;
        }
        if out.write(&ClientMsg::Pong).is_err() {
            out.break_off();
            return false;
        }
        true
    }

    /// Dials again after `cause` when that is wanted, and returns the reading
    /// half of the fresh connection. The caller is never locked out for
    /// longer than a greeting takes.
    fn reconnect(
        &self,
        endpoint: &Endpoint,
        cause: std::io::Error,
    ) -> std::io::Result<Box<dyn FrameSource>> {
        let (policy, mut spent) = {
            let mut out = self.lock();
            if !may_redial(out.redial, &out.rejoin, &cause) {
                return Err(cause);
            }
            out.drain_pending_to_rejoin();
            out.greeted = false;
            out.break_off();
            (out.redial, out.rejoin.spent)
        };
        if self.state.swap(REDIALING, Ordering::AcqRel) != REDIALING {
            self.wake();
        }
        let dialed = redial(
            policy,
            &mut spent,
            cause,
            thread::sleep,
            || endpoint.open(self.build_id, self.io_timeout, self.io_timeout),
            |mut stream| {
                let mut out = self.lock();
                out.drain_pending_to_rejoin();
                stream.send_frames(&out.rejoin.greeting()?)?;
                let (reader, sink) = stream.split()?;
                out.sink = sink;
                out.greeted = true;
                Ok(reader)
            },
        );
        self.lock().rejoin.spent = spent;
        dialed
    }
}

/// The native driver's local monotonic timeline. Other drivers can
/// supply a virtual elapsed duration through the same interface.
pub fn monotonic_clock() -> impl Fn() -> Duration {
    let origin = Instant::now();
    move || origin.elapsed()
}

impl<B: Build> crate::TimedTransport for Net<B> {
    fn recv_timeout(&mut self, wait: Duration) -> std::io::Result<Option<ServerMsg>> {
        Net::recv_timeout(self, wait)
    }
}

impl<B: Build> Net<B> {
    /// Receives one message, or returns None if the wait expired. A closed connection is an error.
    pub fn recv_timeout(&mut self, wait: Duration) -> std::io::Result<Option<ServerMsg>> {
        if let Some(error) = self.failure.take() {
            return Err(error);
        }
        match self.inbox.recv_timeout(wait) {
            Ok((message, bytes)) => {
                self.shared.release(bytes);
                message.map(Some)
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(std::io::Error::new(
                ErrorKind::UnexpectedEof,
                "server closed during the lobby",
            )),
        }
    }

    /// Connects and starts reading; a break is dialed again by
    /// [`Redial::DEFAULT`].
    pub fn connect(addr: &str) -> std::io::Result<Self> {
        Self::connect_with(addr, Redial::DEFAULT)
    }

    /// Connects and starts reading; a break is dialed again by `redial`.
    pub fn connect_with(addr: &str, redial: Redial) -> std::io::Result<Self> {
        let endpoint = Endpoint::parse(addr)?;
        Self::open(endpoint, redial)
    }

    /// Connects to `endpoint` and starts reading; a break is dialed again by
    /// `redial`.
    pub fn open(endpoint: Endpoint, redial: Redial) -> std::io::Result<Self> {
        Self::open_with_timeout(endpoint, redial, DEFAULT_IO_TIMEOUT)
    }

    /// Uses the given timeout for connecting and for I/O, including after a redial.
    pub fn open_with_timeout(
        endpoint: Endpoint,
        redial: Redial,
        timeout: Duration,
    ) -> std::io::Result<Self> {
        if timeout.is_zero() {
            return Err(std::io::Error::other("server I/O timeout must be positive"));
        }
        let config = B::config();
        let stream = endpoint.open(config.build_id, timeout, timeout)?;
        let (reader, sink) = stream.split()?;
        let (tx, inbox) = sync_channel(MAX_INBOX);
        let shared = Shared::new(sink, redial, timeout, config);
        let thread_shared = Arc::clone(&shared);
        thread::spawn(move || read_on(thread_shared, &endpoint, reader, &tx));
        Ok(Net {
            build: std::marker::PhantomData,
            shared,
            inbox,
            failure: None,
        })
    }

    /// Replace the notification target. Wakes once at registration and when a message
    /// arrives or the connection state changes. The caller can then drain [`Self::poll`].
    pub fn set_waker(&self, waker: Waker) {
        *self
            .shared
            .waker
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(waker.clone());
        waker.wake();
    }

    /// Everything that arrived since the last poll.
    pub fn poll(&mut self) -> Vec<ServerMsg> {
        self.shared.probe_if_due();
        let mut messages = Vec::new();
        for (next, bytes) in self.inbox.try_iter() {
            self.shared.release(bytes);
            match next {
                Ok(msg) => messages.push(msg),
                Err(error) => self.failure = Some(error),
            }
        }
        messages
    }

    /// The smoothed round trip of the connection, once a probe has come back: timed by the
    /// socket (see [`crate::PingMeter`]), so it moves in milliseconds, not in ticks or frames.
    pub fn ping(&self) -> Option<Duration> {
        self.shared.controls().ping()
    }

    /// Orders sent that the server has not yet said it received.
    pub fn pending_orders(&self) -> usize {
        self.shared.controls().receipts().pending()
    }

    /// The smoothed time from sending an order to hearing it was received, once one was.
    pub fn order_latency(&self) -> Option<Duration> {
        self.shared.controls().receipts().smoothed()
    }

    /// The latest order receipt.
    pub fn last_receipt(&self) -> Option<Receipt> {
        self.shared.controls().receipts().last()
    }

    /// Whether the connection has ended for good.
    pub fn is_closed(&self) -> bool {
        // Acquire: a closed link has handed over every message it will, and they are in the
        // inbox by now (the store of `CLOSED` releases them).
        self.shared.state.load(Ordering::Acquire) == CLOSED
    }

    /// The status from the final WebSocket close frame, when it had one.
    pub fn websocket_close_status(&self) -> Option<u16> {
        let status = self.shared.close_status.load(Ordering::Relaxed);
        (status != 0).then_some(status)
    }

    /// The build mismatch that terminated the link, if the server's 40-byte preamble disagreed.
    pub fn build_mismatch(&self) -> Option<crate::BuildMismatchError> {
        *self
            .shared
            .build_mismatch
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether the connection broke and is not yet back: being dialed again,
    /// or dialed and not yet answered by the server.
    pub fn is_redialing(&self) -> bool {
        self.shared.state.load(Ordering::Relaxed) == REDIALING
    }
}

/// The reader thread: hands messages to the caller and answers pings, dials
/// again after a break, and ends after a clean close, a failure it does not
/// dial again after, or once the caller has let go of the [`Net`].
fn read_on(
    shared: Arc<Shared>,
    endpoint: &Endpoint,
    stream: Box<dyn FrameSource>,
    tx: &SyncSender<Inbound>,
) {
    let caller_gone = |shared: &Arc<Shared>| Arc::strong_count(shared) == 1;
    let mut stream = Some(stream);
    while let Some(mut active) = stream.take() {
        let (mut gone, mut held) = (false, false);
        let read = read_messages(&mut *active, |stream, msg| {
            let delivery = shared.controls().on_message(shared.elapsed(), &msg);
            if delivery != Delivery::Application {
                if shared.heard_from_server() {
                    shared.wake();
                }
                gone = caller_gone(&shared);
                if delivery == Delivery::Pong {
                    shared.answer_ping();
                }
                return !gone;
            }
            held = shared.lock().rejoin.heard(&msg);
            if !held {
                shared.heard_from_server();
            }
            gone = !held && !shared.hand_over(tx, stream, msg);
            !gone && !held
        });
        let (broken, finished) = {
            let guard = shared.lock();
            (guard.broken, guard.rejoin.finished())
        };
        let cause = match read {
            _ if gone || caller_gone(&shared) => break,
            _ if held => shared.lock().rejoin.again(),
            Err(cause) => cause,
            Ok(()) if broken && !finished => {
                std::io::Error::new(ErrorKind::BrokenPipe, "failed to send client message")
            }
            Ok(()) => {
                if let Some(status) = active.websocket_close_status() {
                    shared.close_status.store(status, Ordering::Relaxed);
                }
                break;
            }
        };
        drop(active);
        match shared.reconnect(endpoint, cause) {
            Ok(fresh) => stream = Some(fresh),
            Err(error) => {
                if let Some(mismatch) = crate::build_mismatch(&error) {
                    *shared
                        .build_mismatch
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(mismatch);
                }
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "client receiver may already have been dropped before reconnect error"
                )]
                let _ = tx.send((Err(error), 0));
                break;
            }
        }
    }
    shared.lock().closed = true;
    shared.state.store(CLOSED, Ordering::Release);
    shared.wake();
}

/// Hands every message read to `take` until the server closes cleanly or
/// `take` declines one; a read or decode failure is the error.
fn read_messages(
    stream: &mut dyn FrameSource,
    mut take: impl FnMut(&mut dyn FrameSource, ServerMsg) -> bool,
) -> std::io::Result<()> {
    while let Some(msg) = stream.read_message()? {
        if !take(&mut *stream, msg) {
            break;
        }
    }
    Ok(())
}

impl<B: Build> Transport for Net<B> {
    /// Waits for the next message; none once the server closed cleanly, and
    /// the error once reading failed for good.
    fn recv(&mut self) -> std::io::Result<Option<ServerMsg>> {
        if let Some(error) = self.failure.take() {
            return Err(error);
        }
        self.shared.probe_if_due();
        match self.inbox.recv() {
            Ok((next, bytes)) => {
                self.shared.release(bytes);
                next.map(Some)
            }
            Err(_) => Ok(None),
        }
    }

    /// Sends one message. A failed send the reader will not dial again after
    /// marks the connection closed.
    fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
        self.shared.controls().sent(self.shared.elapsed(), msg);
        self.shared.lock().send(msg).inspect_err(|_| {
            self.shared.state.store(CLOSED, Ordering::Relaxed);
        })
    }

    fn wants_compression(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests;

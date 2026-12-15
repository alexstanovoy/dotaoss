//! One connected peer: reader thread, writer thread, outbox.

use std::io;
use std::net::{IpAddr, Shutdown, TcpStream};
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::Duration;

use dotaoss_proto::{
    ClientMsg, MAX_CLIENT_PAYLOAD_LEN, PREAMBLE_LEN, PlayerId, PreambleError, ServerMsg,
    WIRE_PREAMBLE_MAGIC, check_preamble, decode_payload, encode_frame_to_vec, encode_preamble,
};

use super::inbound::{PeerBudget, Refused};
use super::outbox::{Write, Writer};
use crate::MonoTime;
use crate::frame::{Decoder, FrameError, payload};
use crate::server::{
    AdmissionDeadline, AdmissionDeadlines, Allowance, Breach, FrameSource, FrameStream, Linger,
    Outbox, Parting, ReadEnd, Split,
};
use crate::time::WallClock;

/// Everything that reaches the server thread from the network.
pub enum NetEvent {
    /// A peer connected: its TCP handshake, and on a WebSocket listener its
    /// TLS and upgrade, are done.
    Connected(Box<dyn FrameStream>),
    /// A peer sent a message.
    Msg(PlayerId, super::QueuedClientMessage),
    /// A peer's connection ended, cleanly or not.
    Disconnected(PlayerId),
    /// A peer broke the protocol, and will be heard from no more.
    Breached(PlayerId, Breach),
}

/// The server-side handle of one peer.
pub struct Connection {
    /// Wire identity of the peer.
    pub id: PlayerId,
    /// When it was adopted, for the deadline of its Hello.
    pub opened: MonoTime,
    /// The address it comes from, which the bounds per source count ([`groups`]); none when
    /// the transport cannot tell.
    pub peer: Option<IpAddr>,
    /// The socket underneath, kept to abort the connection from the server
    /// thread.
    socket: Arc<Mutex<Option<TcpStream>>>,
    outbox: Arc<Outbox>,
    /// The peer's share of the inbound queue.
    budget: Arc<PeerBudget>,
    /// Ticks queued for the peer; each adds to its allowance.
    ticks_sent: Arc<AtomicU32>,
    hello: Weak<HelloWindow>,
    hello_deadline: MonoTime,
}

/// The global limit on connections that have not yet been welcomed.
const MAX_UNGREETED: usize = 64;

#[derive(Clone, Default)]
pub struct LiveConnections {
    total: Arc<AtomicUsize>,
    ungreeted: Arc<AtomicUsize>,
}

impl LiveConnections {
    /// How many connections hold threads now.
    pub fn count(&self) -> usize {
        self.total.load(Ordering::Acquire)
    }

    fn hold(&self) -> std::io::Result<Hold> {
        self.ungreeted
            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                (count < MAX_UNGREETED).then_some(count + 1)
            })
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::WouldBlock))?;
        self.total.fetch_add(1, Ordering::AcqRel);
        Ok(Hold {
            live: self.clone(),
            ungreeted: AtomicBool::new(true),
        })
    }
}

struct Hold {
    live: LiveConnections,
    ungreeted: AtomicBool,
}

impl Hold {
    fn greeted(&self) {
        if self.ungreeted.swap(false, Ordering::AcqRel) {
            self.live.ungreeted.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.greeted();
        self.live.total.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Until it is welcomed, the connection's threads keep a reservation and a hard cutoff.
struct HelloWindow {
    deadline: Option<AdmissionDeadline>,
    hold: Hold,
    socket: Arc<Mutex<Option<TcpStream>>>,
}

impl HelloWindow {
    fn greeted(&self) {
        if let Some(deadline) = &self.deadline {
            deadline.cancel();
        }
        self.hold.greeted();
    }
}

impl Drop for HelloWindow {
    fn drop(&mut self) {
        if self.hold.ungreeted.load(Ordering::Acquire) {
            close_unwelcomed(&self.socket);
        }
    }
}

fn close_unwelcomed(socket: &Mutex<Option<TcpStream>>) {
    let socket = socket
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(socket) = socket
        && let Err(err) = socket.shutdown(Shutdown::Both)
        && !matches!(
            err.kind(),
            std::io::ErrorKind::NotConnected
                | std::io::ErrorKind::BrokenPipe
                | std::io::ErrorKind::ConnectionReset
        )
    {
        eprintln!("dotaoss_wire: shutdown of unwelcomed socket failed: {err}");
    }
}

/// What every connection of a server is held to, and where it reports.
pub struct Terms<'a> {
    pub events: &'a Sender<NetEvent>,
    pub inbound: &'a super::InboundBudget,
    /// A peer that sends or takes no traffic for this long is reported gone.
    /// WebSocket control frames count so a busy browser can keep its seat.
    pub idle_timeout: Option<Duration>,
    /// A peer that sends more than this many messages a second (see
    /// [`Allowance`]) is reported as a [`Breach::Flood`].
    pub messages_per_sec: NonZeroU32,
    /// The tick the world is at, which the receipts of orders tell.
    pub world_tick: &'a Arc<AtomicU32>,
    /// The connections that hold threads.
    pub live: &'a LiveConnections,
    /// How long a peer let go is read on.
    pub linger: &'a Linger,
    /// Exact 256-bit build identity exchanged in the raw 40-byte wire preamble.
    pub build_id: [u8; 32],
}

impl Connection {
    /// Adopts a connected peer on the server's `terms`: spawns its reader and
    /// writer threads, which count among the live connections until both
    /// have ended. Fails when the system has no socket handle or thread left
    /// for it; the reader is spawned last, so a failed connection never
    /// reports an event.
    pub fn spawn(
        id: PlayerId,
        stream: Box<dyn FrameStream>,
        terms: &Terms<'_>,
        deadlines: &AdmissionDeadlines,
        hello_window: Duration,
    ) -> std::io::Result<Connection> {
        let hold = terms.live.hold()?;
        let peer = stream.peer();
        let Split {
            source,
            sink,
            socket,
        } = stream.split(id, terms.idle_timeout)?;
        let opened = WallClock::now();
        let hello_deadline = opened.checked_add(hello_window).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "hello deadline overflows")
        })?;
        let outbox = Outbox::new(terms.linger);
        let budget = terms.inbound.peer(terms.idle_timeout);
        let socket = Arc::new(Mutex::new(Some(socket)));
        let hard_stop = Arc::clone(&socket);
        let blocked_writer = Arc::clone(&outbox);
        let blocked_reader = Arc::clone(&budget);
        // Normally the server sends a graceful close at the Hello deadline. A peer that will
        // not read it, or a paused server, cannot extend the socket's lifetime indefinitely.
        let hard_deadline = hello_deadline
            .checked_add(super::STRANGER_CLOSE_GRACE)
            .and_then(WallClock::to_instant)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "close deadline overflows")
            })?;
        let deadline = deadlines.arm(hard_deadline, move || {
            blocked_reader.close();
            blocked_writer.abort();
            close_unwelcomed(&hard_stop);
        });
        let hello = Arc::new(HelloWindow {
            deadline: Some(deadline),
            hold,
            socket: Arc::clone(&socket),
        });
        let reader_outbox = Arc::clone(&outbox);
        let writer_outbox = Arc::clone(&outbox);
        let writer_hello = Arc::clone(&hello);
        let build_id = terms.build_id;
        thread::Builder::new().spawn(move || {
            let _held = writer_hello;
            writer_outbox.run_writer(sink, build_id);
        })?;
        let ticks_sent = Arc::new(AtomicU32::new(0));
        let receiver = Receiver::new(id, terms, opened, &ticks_sent, &budget, reader_outbox);
        let events = terms.events.clone();
        let connection = Connection {
            id,
            opened,
            peer,
            socket,
            outbox,
            budget,
            ticks_sent,
            hello: Arc::downgrade(&hello),
            hello_deadline,
        };
        if let Err(error) = thread::Builder::new().spawn(move || {
            let _held = hello;
            read_loop(source, events, receiver, build_id)
        }) {
            connection.abort();
            return Err(error);
        }
        Ok(connection)
    }

    /// Adopt an ordered byte link driven by the caller. No socket, worker
    /// or timer is created. Deliver each returned event before reading on.
    pub fn in_memory(id: PlayerId, terms: &Terms<'_>, now: MonoTime) -> io::Result<(Self, Conn)> {
        Self::in_memory_with(id, None, terms, now, super::HELLO_DEADLINE)
    }

    /// Like [`Self::in_memory`], attaching a synthetic peer source address and custom Hello window.
    pub fn in_memory_with(
        id: PlayerId,
        peer: Option<IpAddr>,
        terms: &Terms<'_>,
        now: MonoTime,
        hello_window: Duration,
    ) -> io::Result<(Self, Conn)> {
        let hello_deadline = now.checked_add(hello_window).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "hello deadline overflows")
        })?;
        let socket = Arc::new(Mutex::new(None));
        let hello = Arc::new(HelloWindow {
            deadline: None,
            hold: terms.live.hold()?,
            socket: Arc::clone(&socket),
        });
        let ticks_sent = Arc::new(AtomicU32::new(0));
        let budget = terms.inbound.peer_with_wait(Duration::ZERO);
        let outbox = Outbox::new(terms.linger);
        let receiver = Receiver::new(id, terms, now, &ticks_sent, &budget, Arc::clone(&outbox));
        let connection = Self {
            id,
            opened: now,
            peer,
            socket,
            outbox,
            budget,
            ticks_sent,
            hello: Arc::downgrade(&hello),
            hello_deadline,
        };
        let link = Conn {
            receiver,
            writer: Writer::new(now),
            decoder: Decoder::default(),
            build_id: terms.build_id,
            preamble: [0; PREAMBLE_LEN],
            preamble_len: 0,
            preamble_ok: false,
            idle_timeout: terms.idle_timeout,
            last_read: now,
            now,
            hello: Some(hello),
            hello_deadline,
            bytes: encode_preamble(WIRE_PREAMBLE_MAGIC, terms.build_id).to_vec(),
            written: 0,
            closed: false,
        };
        Ok((connection, link))
    }

    #[cfg(any(test, feature = "test-support"))]
    #[expect(clippy::expect_used, reason = "test-support helper")]
    pub fn without_writer(id: PlayerId, terms: &Terms<'_>) -> Self {
        Self::in_memory(id, terms, MonoTime::ZERO)
            .expect("test connection")
            .0
    }

    #[cfg(any(test, feature = "test-support"))]
    #[expect(clippy::expect_used, reason = "test-support helper")]
    pub fn test_input(&self, msg: ClientMsg) -> NetEvent {
        NetEvent::Msg(
            self.id,
            self.budget.queue(msg).expect("input queue has room"),
        )
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn test_output(&self) -> Option<Vec<u8>> {
        self.outbox.take_for_test()
    }

    /// The first successful grant cancels the greeting deadline.
    pub fn hello_due(&self) -> Option<MonoTime> {
        self.budget.awaiting_hello().then_some(self.hello_deadline)
    }

    /// Promotes a greeted non-seat peer (spectator or referee) from its one-frame handshake slot
    /// onto the shared unseated queue.
    pub fn greet(&self) {
        self.greeted();
        self.budget.greet();
    }

    /// Has the peer's messages draw on the seats' share of the inbound queue, which the
    /// peers without a seat cannot use up.
    pub fn seat(&self) {
        self.greeted();
        self.budget.seat();
    }

    fn greeted(&self) {
        if let Some(hello) = self.hello.upgrade() {
            hello.greeted();
        }
    }

    /// Queues a message that must arrive.
    pub fn send(&self, msg: &ServerMsg) {
        if let Ok(frame) = encode_frame_to_vec(msg) {
            self.outbox.push(frame);
        }
    }

    /// Queues a lobby state frame, coalescing with any unsent lobby state in the outbox.
    pub fn send_lobby(&self, msg: &ServerMsg) {
        if let Ok(frame) = encode_frame_to_vec(msg) {
            self.outbox.push_lobby(frame);
        }
    }

    /// Queues a line of chat, which never goes out compressed.
    pub fn send_chat(&self, msg: &ServerMsg) {
        if let Ok(frame) = encode_frame_to_vec(msg) {
            self.outbox.push_chat(frame);
        }
    }

    /// Compresses everything sent after this but chat; once is enough.
    pub fn compress(&self) {
        self.outbox.compress();
    }

    /// Queues an atomic tick frame (`ServerMsg::Tick` or `ServerMsg::Spectate`), replacing any
    /// older coalescible tick still waiting.
    pub fn send_tick(
        &self,
        frame: Vec<u8>,
        tick: dotaoss_proto::Tick,
        events: Arc<[dotaoss_proto::EventKind]>,
        workshop: Option<Vec<u8>>,
        pause_update: bool,
    ) {
        self.ticks_sent.fetch_add(1, Ordering::Relaxed);
        self.outbox
            .push_tick(frame, tick, events, workshop, pause_update);
    }

    /// Ends the connection at the end of the match: wakes any reader waiting on the
    /// inbound queue, waits for what is queued to reach the socket, and reads on until the peer
    /// hangs up.
    pub fn close_and_wait(&self) {
        self.budget.close();
        self.outbox.close(Parting::MatchOver);
        if self
            .socket
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
        {
            self.outbox.wait_sent();
        }
    }

    /// Lets the peer go: wakes any reader waiting on the inbound queue, the writer drains
    /// what is queued and hangs up, and the connection is read on for a bounded while only.
    pub fn close(&self) {
        self.budget.close();
        self.outbox.close(Parting::LetGo);
    }

    /// Drops the connection of a peer that is gone or hopeless, without a
    /// word: what is queued is dropped, and the socket is reset rather than
    /// closed once the threads let go of it, so a client that is still there
    /// learns its connection broke (and may dial again) rather than that the
    /// server ended it.
    pub fn abort(&self) {
        self.budget.close();
        let socket = self
            .socket
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(socket) = socket.as_ref() {
            if let Err(err) = socket2::SockRef::from(socket).set_linger(Some(Duration::ZERO))
                && !matches!(
                    err.kind(),
                    std::io::ErrorKind::NotConnected | std::io::ErrorKind::InvalidInput
                )
            {
                eprintln!("dotaoss_wire: set_linger(0) failed during abort: {err}");
            }
            if let Err(err) = socket.shutdown(Shutdown::Read)
                && !matches!(
                    err.kind(),
                    std::io::ErrorKind::NotConnected
                        | std::io::ErrorKind::BrokenPipe
                        | std::io::ErrorKind::ConnectionReset
                )
            {
                eprintln!("dotaoss_wire: shutdown(Read) failed during abort: {err}");
            }
        }
        self.outbox.abort();
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.budget.close();
    }
}

/// The input machine shared by stream, WebSocket and in-process drivers.
/// Only the native driver may wait for a shared queue reservation.
struct Receiver {
    id: PlayerId,
    opened: MonoTime,
    allowance: Allowance,
    budget: Arc<PeerBudget>,
    outbox: Arc<Outbox>,
    world_tick: Arc<AtomicU32>,
}

impl Receiver {
    fn new(
        id: PlayerId,
        terms: &Terms<'_>,
        opened: MonoTime,
        sent: &Arc<AtomicU32>,
        budget: &Arc<PeerBudget>,
        outbox: Arc<Outbox>,
    ) -> Self {
        Self {
            id,
            opened,
            allowance: Allowance::new(terms.messages_per_sec, Arc::clone(sent), opened),
            budget: Arc::clone(budget),
            outbox,
            world_tick: Arc::clone(terms.world_tick),
        }
    }

    /// Queue first. A native reader can wait for capacity, so the receipt
    /// must sample the clock and world tick only after the host accepts it.
    fn on_frame(
        &mut self,
        frame: &[u8],
        now: impl Fn() -> MonoTime,
        deliver: impl FnOnce(NetEvent) -> bool,
    ) -> Result<bool, ReadEnd> {
        if !self.allowance.take(now()) {
            return Err(ReadEnd::Breach(Breach::Flood));
        }
        let bytes = payload::<MAX_CLIENT_PAYLOAD_LEN>(frame)?;
        let msg =
            decode_payload::<ClientMsg>(bytes).map_err(|_| ReadEnd::Breach(Breach::Undecodable))?;
        match msg {
            ClientMsg::Pong => return Ok(true),
            ClientMsg::Probe { id } => {
                self.urgent(ServerMsg::Echo { id });
                return Ok(true);
            }
            _ => {}
        }
        let order = match msg {
            ClientMsg::Order { seq, .. } => Some(seq),
            _ => None,
        };
        let queued = match self.budget.queue(msg) {
            Ok(queued) => queued,
            Err(Refused::PeerBacklog) => return Err(ReadEnd::Breach(Breach::InputBacklog)),
            Err(Refused::TimedOut) => return Err(ReadEnd::Gone),
            Err(Refused::Closed) => return Ok(false),
        };
        if !deliver(NetEvent::Msg(self.id, queued)) {
            return Ok(false);
        }
        if let Some(seq) = order
            && self.budget.is_seated()
        {
            self.urgent(ServerMsg::OrderReceived {
                seq,
                tick: dotaoss_proto::Tick::new(
                    self.world_tick.load(Ordering::Relaxed).saturating_add(1),
                ),
                at_us: u64::try_from(now().saturating_duration_since(self.opened).as_micros())
                    .unwrap_or(u64::MAX),
            });
        }
        Ok(true)
    }

    fn urgent(&self, msg: ServerMsg) {
        if let Ok(frame) = encode_frame_to_vec(&msg) {
            self.outbox.push_urgent(frame);
        }
    }

    fn end(&self, end: ReadEnd) -> NetEvent {
        self.outbox.reader_ended();
        match end {
            ReadEnd::Gone => NetEvent::Disconnected(self.id),
            ReadEnd::Breach(breach) => NetEvent::Breached(self.id, breach),
        }
    }
}

impl From<FrameError> for ReadEnd {
    fn from(error: FrameError) -> Self {
        Self::Breach(match error {
            FrameError::Unframed => Breach::Unframed,
            FrameError::Oversized { len } => Breach::Oversized { len },
        })
    }
}

/// Once the host stops listening, drain until the peer or linger closes
/// the stream. Closing with unread bytes could reset the peer before it
/// gets the last messages.
fn read_loop(
    mut source: Box<dyn FrameSource>,
    events: Sender<NetEvent>,
    mut receiver: Receiver,
    expected_build_id: [u8; 32],
) {
    let end = match source.read_preamble() {
        Err(end) => end,
        Ok(raw) => match check_preamble(&raw, WIRE_PREAMBLE_MAGIC, expected_build_id) {
            Err(PreambleError::BuildMismatch { theirs, .. }) => {
                ReadEnd::Breach(Breach::BuildMismatch { theirs })
            }
            Err(PreambleError::BadMagic(_)) => ReadEnd::Breach(Breach::Unframed),
            Ok(()) => {
                let mut listening = true;
                loop {
                    let frame = match source.next_frame() {
                        Ok(frame) => frame,
                        Err(end) => break end,
                    };
                    if !listening || receiver.budget.is_closed() {
                        continue;
                    }
                    match receiver
                        .on_frame(&frame, WallClock::now, |event| events.send(event).is_ok())
                    {
                        Ok(active) => listening = active,
                        Err(end) => break end,
                    }
                }
            }
        },
    };
    #[expect(
        clippy::let_underscore_must_use,
        reason = "server event loop may already have exited and dropped its receiver"
    )]
    let _ = events.send(receiver.end(end));
}

/// Nonblocking side of a connection. Present each fragment once and
/// acknowledge only bytes the carrier accepted. Times share the origin
/// passed to [`Connection::in_memory`].
pub struct Conn {
    receiver: Receiver,
    writer: Writer,
    decoder: Decoder<MAX_CLIENT_PAYLOAD_LEN>,
    build_id: [u8; 32],
    preamble: [u8; PREAMBLE_LEN],
    preamble_len: usize,
    preamble_ok: bool,
    idle_timeout: Option<Duration>,
    last_read: MonoTime,
    now: MonoTime,
    hello: Option<Arc<HelloWindow>>,
    hello_deadline: MonoTime,
    bytes: Vec<u8>,
    written: usize,
    closed: bool,
}

impl Conn {
    pub fn id(&self) -> PlayerId {
        self.receiver.id
    }

    /// Consume at most one frame. A control or fragment yields no event.
    pub fn receive(&mut self, now: MonoTime, bytes: &mut &[u8]) -> Option<NetEvent> {
        if let Some(end) = self.on_timeout(now) {
            return Some(end);
        }
        if self.hello.is_none() || bytes.is_empty() {
            return None;
        }
        self.last_read = now;
        if !self.preamble_ok {
            let need = PREAMBLE_LEN - self.preamble_len;
            let take = need.min(bytes.len());
            self.preamble[self.preamble_len..self.preamble_len + take]
                .copy_from_slice(&bytes[..take]);
            self.preamble_len += take;
            *bytes = &bytes[take..];
            if self.preamble_len < PREAMBLE_LEN {
                return None;
            }
            match check_preamble(&self.preamble, WIRE_PREAMBLE_MAGIC, self.build_id) {
                Ok(()) => self.preamble_ok = true,
                Err(PreambleError::BuildMismatch { theirs, .. }) => {
                    return self.end(ReadEnd::Breach(Breach::BuildMismatch { theirs }));
                }
                Err(PreambleError::BadMagic(_)) => {
                    return self.end(ReadEnd::Breach(Breach::Unframed));
                }
            }
            if bytes.is_empty() {
                return None;
            }
        }
        let frame = match self.decoder.next(bytes) {
            Ok(Some(frame)) => frame,
            Ok(None) => return None,
            Err(error) => return self.end(error.into()),
        };
        let mut pending = None;
        match self.receiver.on_frame(
            &frame,
            || now,
            |event| {
                pending = Some(event);
                true
            },
        ) {
            Ok(_) => pending,
            Err(end) => self.end(end),
        }
    }

    fn end(&mut self, end: ReadEnd) -> Option<NetEvent> {
        self.hello.take()?;
        Some(self.receiver.end(end))
    }

    /// A broken or half-closed carrier. Reports the departure only once.
    pub fn disconnect(&mut self) -> Option<NetEvent> {
        self.end(ReadEnd::Gone)
    }

    fn expires(&self) -> Option<MonoTime> {
        self.hello.as_ref()?;
        let admission = self
            .receiver
            .budget
            .awaiting_hello()
            .then_some(self.hello_deadline);
        let idle = self
            .idle_timeout
            .and_then(|limit| self.last_read.checked_add(limit));
        admission.into_iter().chain(idle).min()
    }

    /// Earliest pending ping, idle limit or absolute greeting deadline.
    pub fn poll_timeout(&self) -> Option<MonoTime> {
        if self.is_closed() {
            return None;
        }
        self.expires()
            .into_iter()
            .chain([self.writer.ping_due])
            .min()
    }

    pub fn on_timeout(&mut self, now: MonoTime) -> Option<NetEvent> {
        if now < self.now || self.expires().is_some_and(|deadline| now >= deadline) {
            return self.disconnect();
        }
        self.now = now;
        None
    }

    /// A partial transmission remains stable until [`Self::written`].
    pub fn poll_transmit(&mut self, now: MonoTime) -> io::Result<Option<&[u8]>> {
        if now < self.now {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "connection clock regressed",
            ));
        }
        self.now = now;
        if self.closed {
            return Ok(None);
        }
        if self.written == self.bytes.len() {
            match self.writer.poll(&self.receiver.outbox, now) {
                Write::Wait => return Ok(None),
                Write::Abort | Write::HangUp(_) => {
                    self.closed = true;
                    return Ok(None);
                }
                Write::Bytes(bytes) => {
                    self.bytes = bytes;
                    self.written = 0;
                }
            }
        }
        Ok(Some(&self.bytes[self.written..]))
    }

    pub fn written(&mut self, count: usize) -> io::Result<()> {
        if count > self.bytes.len() - self.written {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "acknowledged more bytes than offered",
            ));
        }
        self.written += count;
        Ok(())
    }

    pub fn is_closed(&self) -> bool {
        self.closed || self.hello.is_none()
    }
}

/// How long an accept loop rests after a failed accept, so a lasting
/// failure (no file handles left) does not spin it.
pub const ACCEPT_RETRY: Duration = Duration::from_millis(10);

pub(super) fn accept_pending(
    listener: std::net::TcpListener,
    events: Sender<NetEvent>,
    pending: super::pending::PendingAdmissions,
) {
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let Some(admission) = pending.take(stream.peer_addr().ok().map(|peer| peer.ip()))
                else {
                    continue;
                };
                if events
                    .send(NetEvent::Connected(admission.stream(Box::new(stream))))
                    .is_err()
                {
                    return;
                }
            }
            Err(_) => thread::sleep(ACCEPT_RETRY),
        }
    }
}

/// For test transports that carry their data in memory but need a socket for the abort handle.
#[cfg(any(test, feature = "test-support"))]
#[expect(clippy::expect_used, reason = "test-support helper")]
pub fn test_socket_pair() -> (TcpStream, TcpStream) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let client = TcpStream::connect(listener.local_addr().expect("address")).expect("connect");
    (client, listener.accept().expect("accept").0)
}

#[cfg(test)]
mod tests {
    use super::super::HELLO_DEADLINE;
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn unwelcomed_peers_are_cut_off_even_when_the_simulation_is_not_reading() {
        let (events, incoming) = mpsc::channel();
        let deadlines = AdmissionDeadlines::default();
        let terms = Terms {
            events: &events,
            inbound: &crate::server::InboundBudget::default(),
            idle_timeout: None,
            messages_per_sec: super::super::DEFAULT_MESSAGES_PER_SEC,
            world_tick: &Arc::new(AtomicU32::new(0)),
            live: &LiveConnections::default(),
            linger: &Linger::SERVED,
            build_id: crate::test_config().build_id,
        };
        let id = PlayerId(1);
        let (_client, socket) = test_socket_pair();
        let conn =
            Connection::spawn(id, Box::new(socket), &terms, &deadlines, HELLO_DEADLINE).unwrap();
        let cutoff = conn.opened + HELLO_DEADLINE + super::super::STRANGER_CLOSE_GRACE;
        let cutoff_instant = WallClock::to_instant(cutoff).unwrap();
        deadlines.expire_at(cutoff_instant - Duration::from_nanos(1));
        assert!(conn.socket.lock().unwrap().is_some());
        deadlines.expire_at(cutoff_instant);
        assert!(
            conn.socket.lock().unwrap().is_none(),
            "the shutdown releases the socket held by the simulation"
        );
        assert!(matches!(
            incoming.recv_timeout(Duration::from_secs(120)).unwrap(),
            NetEvent::Disconnected(player) if player == id
        ));
    }

    #[test]
    fn the_ungreeted_thread_cap_applies_until_hello_or_both_threads_finish() {
        let live = LiveConnections::default();
        let held: Vec<_> = (0..MAX_UNGREETED).map(|_| live.hold().unwrap()).collect();
        assert!(
            matches!(live.hold(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
        );
        held[0].greeted();
        let replacement = live
            .hold()
            .expect("the welcomed connection freed its reservation");
        assert!(live.hold().is_err());
        drop(replacement);
        assert!(live.hold().is_ok());
    }
}

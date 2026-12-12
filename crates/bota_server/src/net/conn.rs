//! One connected peer: reader thread, writer thread, outbox.

use std::net::{IpAddr, Shutdown, TcpStream};
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

use bota_proto::{
    ClientMsg, EventKind, LEN_PREFIX, PlayerId, ServerMsg, decode_payload, encode_frame_to_vec,
};

use crate::net::inbound::Refused;
use crate::net::{
    AdmissionDeadline, AdmissionDeadlines, Allowance, Breach, FrameSource, FrameStream, Linger,
    Outbox, Parting, ReadEnd, Split,
};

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
    pub opened: Instant,
    /// The address it comes from, which the bounds per source count ([`groups`]); none when
    /// the transport cannot tell.
    pub peer: Option<IpAddr>,
    /// The socket underneath, kept to abort the connection from the server
    /// thread.
    socket: Arc<Mutex<Option<TcpStream>>>,
    outbox: Arc<Outbox>,
    /// The peer's share of the inbound queue.
    budget: Arc<super::inbound::PeerBudget>,
    /// Ticks queued for the peer; each adds to its allowance.
    ticks_sent: Arc<AtomicU32>,
    hello: Weak<HelloWindow>,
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
    deadline: AdmissionDeadline,
    hold: Hold,
    socket: Arc<Mutex<Option<TcpStream>>>,
}

impl HelloWindow {
    fn greeted(&self) {
        self.deadline.cancel();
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
    let socket = socket.lock().expect("connection socket lock").take();
    if let Some(socket) = socket {
        let _ = socket.shutdown(Shutdown::Both);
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
}

enum DataOutcome {
    Continue,
    Stopped,
    TimedOut,
}

struct ReaderEvents {
    channel: Sender<NetEvent>,
    budget: Arc<super::inbound::PeerBudget>,
}

impl ReaderEvents {
    /// Whether the simulation is still listening. A peer is breached only for holding more
    /// than its own bound; a full shared queue makes it wait up to its deadline, not breach.
    fn data(&self, id: PlayerId, message: ClientMsg) -> Result<DataOutcome, Breach> {
        let queued = match self.budget.queue(message) {
            Ok(queued) => queued,
            Err(Refused::PeerBacklog) => return Err(Breach::InputBacklog),
            Err(Refused::Closed) => return Ok(DataOutcome::Stopped),
            Err(Refused::TimedOut) => return Ok(DataOutcome::TimedOut),
        };
        if self.channel.send(NetEvent::Msg(id, queued)).is_ok() {
            Ok(DataOutcome::Continue)
        } else {
            Ok(DataOutcome::Stopped)
        }
    }
}

impl Connection {
    /// Adopts a connected peer on the server's `terms`: spawns its reader and
    /// writer threads, which count among the live connections until both
    /// have ended. Fails when the system has no socket handle or thread left
    /// for it; the reader is spawned last, so a failed connection never
    /// reports an event.
    pub(crate) fn spawn(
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
        let opened = Instant::now();
        let outbox = Outbox::new(terms.linger);
        let budget = terms.inbound.peer(terms.idle_timeout);
        let socket = Arc::new(Mutex::new(socket));
        let hard_stop = Arc::clone(&socket);
        let blocked_writer = Arc::clone(&outbox);
        let blocked_reader = Arc::clone(&budget);
        // Normally the server sends a graceful close at the Hello deadline. A peer that will
        // not read it, or a paused server, cannot extend the socket's lifetime indefinitely.
        let deadline = deadlines.arm(
            opened + hello_window + super::STRANGER_CLOSE_GRACE,
            move || {
                blocked_reader.close();
                blocked_writer.abort();
                close_unwelcomed(&hard_stop);
            },
        );
        let hello = Arc::new(HelloWindow {
            deadline,
            hold,
            socket: Arc::clone(&socket),
        });
        let reader_outbox = Arc::clone(&outbox);
        let writer_outbox = Arc::clone(&outbox);
        let writer_hello = Arc::clone(&hello);
        thread::Builder::new().spawn(move || {
            let _held = writer_hello;
            writer_outbox.run_writer(sink);
        })?;
        let ticks_sent = Arc::new(AtomicU32::new(0));
        let allowance = Allowance::new(terms.messages_per_sec, Arc::clone(&ticks_sent), opened);
        let events = ReaderEvents {
            channel: terms.events.clone(),
            budget: Arc::clone(&budget),
        };
        let world_tick = Arc::clone(terms.world_tick);
        let connection = Connection {
            id,
            opened,
            peer,
            socket,
            outbox,
            budget,
            ticks_sent,
            hello: Arc::downgrade(&hello),
        };
        if let Err(error) = thread::Builder::new().spawn(move || {
            let _held = hello;
            read_loop(
                id,
                source,
                events,
                allowance,
                &reader_outbox,
                opened,
                &world_tick,
            )
        }) {
            connection.abort();
            return Err(error);
        }
        Ok(connection)
    }

    #[cfg(test)]
    pub(crate) fn without_writer(id: PlayerId, terms: &Terms<'_>) -> Self {
        Self {
            id,
            opened: Instant::now(),
            peer: None,
            socket: Arc::new(Mutex::new(None)),
            outbox: Outbox::new(terms.linger),
            budget: terms.inbound.peer(terms.idle_timeout),
            ticks_sent: Arc::new(AtomicU32::new(0)),
            hello: Weak::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn test_input(&self, msg: ClientMsg) -> NetEvent {
        NetEvent::Msg(
            self.id,
            self.budget.queue(msg).expect("input queue has room"),
        )
    }

    #[cfg(test)]
    pub(crate) fn test_output(&self) -> Option<Vec<u8>> {
        self.outbox.take_for_test()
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

    /// Queues a tick, its encoded snapshot frame and the events of it this
    /// peer may know, replacing any tick still waiting.
    pub fn send_tick(
        &self,
        snapshot: Vec<u8>,
        tick: u32,
        events: Vec<EventKind>,
        workshop: Option<Vec<u8>>,
    ) {
        self.ticks_sent.fetch_add(1, Ordering::Relaxed);
        self.outbox.push_tick(snapshot, tick, events, workshop);
    }

    /// Ends the connection at the end of the match: wakes any reader waiting on the
    /// inbound queue, waits for what is queued to reach the socket, and reads on until the peer
    /// hangs up.
    pub fn close_and_wait(&self) {
        self.budget.close();
        self.outbox.close(Parting::MatchOver);
        self.outbox.wait_sent();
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
        let socket = self.socket.lock().expect("connection socket lock");
        if let Some(socket) = socket.as_ref() {
            let _ = socket2::SockRef::from(socket).set_linger(Some(Duration::ZERO));
            let _ = socket.shutdown(Shutdown::Read);
        }
        self.outbox.abort();
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.budget.close();
    }
}

/// Reads the peer's messages until it hangs up, breaks the connection, stays
/// silent past the idle timeout, breaks the protocol or spends its
/// allowance. A [`ClientMsg::Pong`] only shows the peer alive, which reading
/// it did. A [`ClientMsg::Probe`] is answered here, on the spot, ahead of what
/// waits in the outbox: the simulation never sees it, so the peer times the
/// line and not the tick.
///
/// A peer that holds more of the data queue than its own bound stops this reader and is breached.
/// The simulation consumes the already queued prefix, then disconnects the sender; no order is
/// silently dropped. Terminal events are not charged to the data budget, so exhaustion cannot hide
/// the disconnect. A queue full of other peers' messages only makes this reader wait for room.
///
/// Once the server stops listening, the reader still drains the connection
/// until the peer hangs up, or, for a peer let go, until the writer shuts the
/// reading side a while after its own hang-up: a socket closed with bytes
/// unread resets the connection, and the peer would lose what it has not
/// read yet, the end of the match among it.
fn read_loop(
    id: PlayerId,
    mut source: Box<dyn FrameSource>,
    events: ReaderEvents,
    mut allowance: Allowance,
    outbox: &Outbox,
    opened: Instant,
    world_tick: &AtomicU32,
) {
    let mut listened = true;
    let breach = loop {
        let frame = match source.next_frame() {
            Ok(frame) => frame,
            Err(ReadEnd::Gone) => break None,
            Err(ReadEnd::Breach(breach)) => break Some(breach),
        };
        if !listened {
            continue;
        }
        if !allowance.take(Instant::now()) {
            break Some(Breach::Flood);
        }
        match decode_payload::<ClientMsg>(&frame[LEN_PREFIX..]) {
            Ok(ClientMsg::Pong) => {}
            Ok(ClientMsg::Probe { id }) => {
                if let Ok(echo) = encode_frame_to_vec(&ServerMsg::Echo { id }) {
                    outbox.push_urgent(echo);
                }
            }
            Ok(msg) => {
                let order_seq = match msg {
                    ClientMsg::Order { seq, .. } => Some(seq),
                    _ => None,
                };
                match events.data(id, msg) {
                    Ok(DataOutcome::Continue) => {
                        if let Some(seq) = order_seq
                            && events.budget.is_seated()
                        {
                            let received = ServerMsg::OrderReceived {
                                seq,
                                tick: world_tick.load(Ordering::Relaxed).saturating_add(1),
                                at_us: u64::try_from(opened.elapsed().as_micros())
                                    .unwrap_or(u64::MAX),
                            };
                            if let Ok(frame) = encode_frame_to_vec(&received) {
                                outbox.push_urgent(frame);
                            }
                        }
                    }
                    Ok(DataOutcome::Stopped) => listened = false,
                    Ok(DataOutcome::TimedOut) => break None,
                    Err(breach) => break Some(breach),
                }
            }
            Err(_) => break Some(Breach::Undecodable),
        }
    };
    let _ = events.channel.send(match breach {
        None => NetEvent::Disconnected(id),
        Some(breach) => NetEvent::Breached(id, breach),
    });
    outbox.reader_ended();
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
#[cfg(test)]
pub(crate) fn test_socket_pair() -> (TcpStream, Option<TcpStream>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let client = TcpStream::connect(listener.local_addr().expect("address")).expect("connect");
    (client, Some(listener.accept().expect("accept").0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_loop::HELLO_DEADLINE;
    use std::sync::mpsc;

    #[test]
    fn unwelcomed_peers_are_cut_off_even_when_the_simulation_is_not_reading() {
        let (events, incoming) = mpsc::channel();
        let deadlines = AdmissionDeadlines::default();
        let terms = Terms {
            events: &events,
            inbound: &crate::net::InboundBudget::default(),
            idle_timeout: None,
            messages_per_sec: super::super::DEFAULT_MESSAGES_PER_SEC,
            world_tick: &Arc::new(AtomicU32::new(0)),
            live: &LiveConnections::default(),
            linger: &Linger::SERVED,
        };
        let id = PlayerId(1);
        let (_client, socket) = test_socket_pair();
        let conn = Connection::spawn(
            id,
            Box::new(socket.expect("TCP socket")),
            &terms,
            &deadlines,
            HELLO_DEADLINE,
        )
        .unwrap();
        let cutoff = conn.opened + HELLO_DEADLINE + super::super::STRANGER_CLOSE_GRACE;
        deadlines.expire_at(cutoff - Duration::from_nanos(1));
        assert!(conn.socket.lock().unwrap().is_some());
        deadlines.expire_at(cutoff);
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

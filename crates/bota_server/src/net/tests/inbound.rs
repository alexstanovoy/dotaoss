//! Message reservations remain held until the simulation consumes its events.

use super::*;
use crate::net::{
    Connection, FrameSource, FrameStream, Linger, LiveConnections, NetEvent, ReadEnd, Split, Terms,
};
use std::sync::Arc;

struct WatchedStream(TcpStream, mpsc::Sender<()>);
struct WatchedSource(Box<dyn FrameSource>, mpsc::Sender<()>);

impl FrameSource for WatchedSource {
    fn next_frame(&mut self) -> Result<Vec<u8>, ReadEnd> {
        self.0.next_frame()
    }
}
impl Drop for WatchedSource {
    fn drop(&mut self) {
        let _ = self.1.send(());
    }
}
impl FrameStream for WatchedStream {
    fn split(
        self: Box<Self>,
        id: bota_proto::PlayerId,
        timeout: Option<Duration>,
    ) -> std::io::Result<Split> {
        let Self(stream, ended) = *self;
        let mut split = Box::new(stream).split(id, timeout)?;
        split.source = Box::new(WatchedSource(split.source, ended));
        Ok(split)
    }
}

fn connection(
    id: u32,
    events: &mpsc::Sender<NetEvent>,
    live: &LiveConnections,
    inbound: &crate::net::InboundBudget,
) -> (Connection, TcpStream, mpsc::Receiver<()>) {
    connection_with_linger(id, events, live, inbound, &Linger::SERVED)
}

fn connection_with_linger(
    id: u32,
    events: &mpsc::Sender<NetEvent>,
    live: &LiveConnections,
    inbound: &crate::net::InboundBudget,
    linger: &Linger,
) -> (Connection, TcpStream, mpsc::Receiver<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
    let peer = TcpStream::connect(listener.local_addr().unwrap()).expect("peer");
    let (stream, _) = listener.accept().expect("accepted");
    let (ended, done) = mpsc::channel();
    let tick = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let terms = Terms {
        events,
        inbound,
        live,
        world_tick: &tick,
        linger,
        idle_timeout: Some(HANG_GUARD),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
    };
    let connection = Connection::spawn(
        bota_proto::PlayerId(id),
        Box::new(WatchedStream(stream, ended)),
        &terms,
        &crate::net::AdmissionDeadlines::default(),
        HELLO_DEADLINE,
    )
    .expect("connection threads");
    (connection, peer, done)
}

fn send_while_consumer_is_held(peer: &mut TcpStream, done: &mpsc::Receiver<()>, count: usize) {
    let frame = encode_frame_to_vec(&ClientMsg::SetReady(true)).expect("encoded");
    peer.write_all(&frame.repeat(count)).expect("messages sent");
    peer.shutdown(std::net::Shutdown::Write)
        .expect("finished sending");
    done.recv_timeout(HANG_GUARD)
        .expect("the reader finished before the consumer runs");
}

#[test]
fn inbound_queue_bounds_one_peer_without_losing_its_terminal_event() {
    let (send, receive) = mpsc::channel();
    let live = LiveConnections::default();
    let inbound = crate::net::InboundBudget::default();
    let (connection, mut peer, done) = connection(1, &send, &live, &inbound);
    connection.greet();
    send_while_consumer_is_held(&mut peer, &done, 65);
    let events: Vec<_> = receive.try_iter().collect();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, NetEvent::Msg(..)))
            .count(),
        64,
        "a peer may queue only its bounded prefix"
    );
    assert!(
        matches!(events.last(), Some(NetEvent::Breached(..))),
        "the overload signal still reaches the consumer"
    );
    if let Some(NetEvent::Breached(_, reason)) = events.last() {
        assert_eq!(
            reason.to_string(),
            "reached the queued client message limit"
        );
    }
    connection.abort();
}

#[test]
fn inbound_queue_bounds_all_peers_and_a_full_queue_makes_a_peer_wait_instead_of_leave() {
    let (send, receive) = mpsc::channel();
    let live = LiveConnections::default();
    let inbound = crate::net::InboundBudget::default();
    let mut connections = Vec::new();
    for id in 0..16 {
        let (connection, mut peer, done) = connection(id, &send, &live, &inbound);
        connection.greet();
        send_while_consumer_is_held(&mut peer, &done, 65);
        connections.push((connection, peer));
    }
    let events: Vec<_> = receive.try_iter().collect();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, NetEvent::Msg(..)))
            .count(),
        1024,
        "all peers share a bounded data queue"
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, NetEvent::Breached(..)))
            .count(),
        16,
        "each peer is breached for its own 65th message, and data exhaustion cannot suppress that"
    );
    let (waiting, mut peer, _done) = connection(100, &send, &live, &inbound);
    waiting.greet();
    let frame = encode_frame_to_vec(&ClientMsg::SetReady(true)).expect("encoded");
    peer.write_all(&frame)
        .expect("a message sent into a full queue");
    // Consuming the events gives the waiting reader its room; whichever comes first of the two
    // is what the reader did with the message: queued it, or breached the peer.
    drop(events);
    let first = receive
        .recv_timeout(HANG_GUARD)
        .expect("the waiting message is queued once there is room");
    assert!(
        matches!(first, NetEvent::Msg(bota_proto::PlayerId(100), _)),
        "a peer is not breached for what the others queued"
    );
    waiting.abort();
    for (connection, _) in connections {
        connection.abort();
    }
}

#[test]
fn a_reader_waiting_for_room_ends_when_its_connection_is_dropped() {
    let (send, receive) = mpsc::channel();
    let live = LiveConnections::default();
    let inbound = crate::net::InboundBudget::default();
    let mut connections = Vec::new();
    for id in 0..16 {
        let (connection, mut peer, done) = connection(id, &send, &live, &inbound);
        connection.greet();
        send_while_consumer_is_held(&mut peer, &done, 64);
        connections.push((connection, peer));
    }
    let (waiting, mut peer, done) = connection(100, &send, &live, &inbound);
    waiting.greet();
    let frame = encode_frame_to_vec(&ClientMsg::SetReady(true)).expect("encoded");
    peer.write_all(&frame)
        .expect("a message sent into a full queue");
    // The queue stays full: nothing consumes it, so only the drop can end the waiting reader.
    waiting.abort();
    done.recv_timeout(HANG_GUARD)
        .expect("the reader stopped waiting for room");
    assert!(
        receive
            .try_iter()
            .all(|event| !matches!(event, NetEvent::Msg(bota_proto::PlayerId(100), _))),
        "a dropped connection's message is not queued"
    );
    for (connection, _) in connections {
        connection.abort();
    }
}

fn fill_unseated(
    send: &mpsc::Sender<NetEvent>,
    live: &LiveConnections,
    inbound: &crate::net::InboundBudget,
) -> Vec<(Connection, TcpStream)> {
    let mut connections = Vec::new();
    for id in 0..16 {
        let (connection, mut peer, done) = connection(id, send, live, inbound);
        connection.greet();
        send_while_consumer_is_held(&mut peer, &done, 64);
        connections.push((connection, peer));
    }
    assert_eq!(inbound.held(), (1024, 0));
    connections
}

#[test]
fn closing_a_connection_while_its_reader_waits_ends_the_reader_and_leaves_no_slot_held() {
    let (send, receive) = mpsc::channel();
    let live = LiveConnections::default();
    let inbound = crate::net::InboundBudget::default();
    let fillers = fill_unseated(&send, &live, &inbound);
    let held_events: Vec<_> = receive.try_iter().collect();
    let frame = encode_frame_to_vec(&ClientMsg::SetReady(true)).expect("encoded");

    let zero_linger = Linger::For(Duration::ZERO);
    let (closed, mut closed_peer, closed_done) =
        connection_with_linger(100, &send, &live, &inbound, &zero_linger);
    closed.greet();
    let (matched, mut matched_peer, matched_done) =
        connection_with_linger(101, &send, &live, &inbound, &zero_linger);
    matched.greet();
    let (dropped, mut dropped_peer, dropped_done) =
        connection_with_linger(102, &send, &live, &inbound, &zero_linger);
    dropped.greet();
    for peer in [&mut closed_peer, &mut matched_peer, &mut dropped_peer] {
        peer.write_all(&frame).expect("sent into full queue");
    }
    inbound.wait_for_waiters(3);
    assert_eq!(inbound.waiters(), 3);

    // Every way a connection ends must wake its parked reader while the shared queue stays full.
    closed.close();
    matched.close_and_wait();
    let _ = matched_peer.shutdown(std::net::Shutdown::Write);
    // Mimics Server::let_go for a greeted peer (close then drop without keeping in parting).
    dropped.close();
    drop(dropped);
    let _ = dropped_peer.shutdown(std::net::Shutdown::Write);

    closed_done
        .recv_timeout(HANG_GUARD)
        .expect("Connection::close must end a parked reader");
    matched_done
        .recv_timeout(HANG_GUARD)
        .expect("Connection::close_and_wait must end a parked reader");
    dropped_done
        .recv_timeout(HANG_GUARD)
        .expect("dropping a connection must end a parked reader");

    assert_eq!(inbound.waiters(), 0, "no reader may remain parked");
    assert_eq!(
        inbound.held(),
        (1024, 0),
        "closed connections must hold no shared slot"
    );

    // Draining the fillers' messages must never let any closed connection push a dead message.
    drop(held_events);
    assert_eq!(inbound.held(), (0, 0), "every slot is released");
    for event in receive.try_iter() {
        assert!(
            !matches!(event, NetEvent::Msg(bota_proto::PlayerId(100..=102), _)),
            "a closed connection pushed a dead message after draining"
        );
    }
    for (connection, _) in fillers {
        connection.abort();
    }
    while live.count() > 0 {
        thread::yield_now();
    }
}

#[test]
fn seating_a_peer_wakes_its_reader_from_a_full_unseated_queue() {
    let (send, receive) = mpsc::channel();
    let live = LiveConnections::default();
    let inbound = crate::net::InboundBudget::default();
    let fillers = fill_unseated(&send, &live, &inbound);
    let held_events: Vec<_> = receive.try_iter().collect();

    let (conn, mut peer, _done) = connection(200, &send, &live, &inbound);
    conn.greet();
    let frame = encode_frame_to_vec(&ClientMsg::SetReady(true)).expect("encoded");
    peer.write_all(&frame).expect("sent into full queue");
    inbound.wait_for_waiters(1);

    // Unseated stays full; seating the peer must wake its reader onto the seats' share.
    conn.seat();
    let first = receive
        .recv_timeout(HANG_GUARD)
        .expect("seating must wake a reader parked on the full unseated queue");
    assert!(matches!(first, NetEvent::Msg(bota_proto::PlayerId(200), _)));
    assert_eq!(inbound.waiters(), 0);
    assert_eq!(inbound.held(), (1024, 1));

    drop(first);
    drop(held_events);
    conn.abort();
    for (connection, _) in fillers {
        connection.abort();
    }
}

#[test]
fn a_reader_waiting_past_its_deadline_stops_waiting_and_leaves_no_slot_held() {
    let (send, receive) = mpsc::channel();
    let live = LiveConnections::default();
    let inbound = crate::net::InboundBudget::with_wait_limit(Duration::ZERO);
    let fillers = fill_unseated(&send, &live, &inbound);
    let held_events: Vec<_> = receive.try_iter().collect();

    let (waiting, mut peer, done) = connection(300, &send, &live, &inbound);
    waiting.greet();
    let frame = encode_frame_to_vec(&ClientMsg::SetReady(true)).expect("encoded");
    peer.write_all(&frame).expect("sent into full queue");

    done.recv_timeout(HANG_GUARD)
        .expect("an expired wait deadline must end the parked reader");
    assert_eq!(inbound.waiters(), 0);
    assert_eq!(inbound.held(), (1024, 0));
    let outcome = receive
        .recv_timeout(HANG_GUARD)
        .expect("a timed-out reader reports a clean disconnect");
    assert!(
        matches!(outcome, NetEvent::Disconnected(bota_proto::PlayerId(300))),
        "expected clean Disconnected on wait deadline expiry"
    );

    drop(held_events);
    waiting.abort();
    for (connection, _) in fillers {
        connection.abort();
    }
}

#[test]
fn a_replacement_seat_is_not_blocked_by_a_kicked_seats_residual_messages() {
    let (send, receive) = mpsc::channel();
    let live = LiveConnections::default();
    // A zero wait limit turns any unintended wait on the seats' share into an immediate failure.
    let inbound = crate::net::InboundBudget::with_wait_limit(Duration::ZERO);
    let mut seats = Vec::new();
    for id in 0..bota_proto::limits::MAX_SEATS as u32 {
        let (conn, mut peer, done) = connection(id, &send, &live, &inbound);
        conn.seat();
        send_while_consumer_is_held(&mut peer, &done, 64);
        seats.push((conn, peer));
    }
    let held_events: Vec<_> = receive.try_iter().collect();
    assert_eq!(
        inbound.held(),
        (0, bota_proto::limits::MAX_SEATS * 64),
        "all seats hold their full backlog"
    );

    // Seat 0 is kicked while its 64 seated messages remain unconsumed in the channel.
    seats[0].0.close();
    let (replacement, mut replacement_peer, replacement_done) =
        connection(500, &send, &live, &inbound);
    replacement.seat();
    send_while_consumer_is_held(&mut replacement_peer, &replacement_done, 64);

    let queued: Vec<_> = receive
        .try_iter()
        .filter(|event| matches!(event, NetEvent::Msg(bota_proto::PlayerId(500), _)))
        .collect();
    assert_eq!(
        queued.len(),
        64,
        "a replacement seat must queue its full bound without waiting on a kicked seat's residual messages"
    );
    assert_eq!(inbound.waiters(), 0);

    drop(queued);
    drop(held_events);
    replacement.abort();
    for (conn, _) in seats {
        conn.abort();
    }
}

#[test]
fn a_pre_hello_peer_gets_its_first_frame_when_unseated_is_full_and_cannot_queue_a_second() {
    let (send, receive) = mpsc::channel();
    let live = LiveConnections::default();
    let inbound = crate::net::InboundBudget::with_wait_limit(Duration::ZERO);
    let fillers = fill_unseated(&send, &live, &inbound);
    let held_events: Vec<_> = receive.try_iter().collect();

    let (fresh, mut peer, done) = connection(400, &send, &live, &inbound);
    let hello = encode_frame_to_vec(&ClientMsg::hello(
        Role::Bot,
        "returning",
        None,
        bota_core::WIRE_FINGERPRINT,
    ))
    .expect("encoded");
    let second = encode_frame_to_vec(&ClientMsg::SetReady(true)).expect("encoded");
    peer.write_all(&hello).expect("hello sent");
    peer.write_all(&second).expect("second frame sent");

    // Frame 1 (Hello) must queue immediately despite unseated == 1024.
    let first = receive
        .recv_timeout(HANG_GUARD)
        .expect("pre-Hello first frame must queue even when unseated is full");
    assert!(
        matches!(first, NetEvent::Msg(bota_proto::PlayerId(400), _)),
        "expected Hello Msg from pre-Hello peer, got something else"
    );
    assert_eq!(
        inbound.held(),
        (1024, 0),
        "a handshake frame must not draw from the shared unseated bucket"
    );

    // Frame 2 before Hello is processed must NOT queue (with zero wait limit, it exits cleanly).
    done.recv_timeout(HANG_GUARD)
        .expect("second pre-Hello frame must not queue");
    assert!(
        receive
            .try_iter()
            .all(|event| !matches!(event, NetEvent::Msg(bota_proto::PlayerId(400), _))),
        "a pre-Hello peer must not queue more than its first frame"
    );

    drop(first);
    drop(held_events);
    fresh.abort();
    for (conn, _) in fillers {
        conn.abort();
    }
}

#[test]
fn a_waiting_reader_takes_the_next_freed_slot_ahead_of_fresh_arrivals() {
    let (send, receive) = mpsc::channel();
    let live = LiveConnections::default();
    let inbound = crate::net::InboundBudget::default();
    let fillers = fill_unseated(&send, &live, &inbound);
    let mut held_events: Vec<_> = receive.try_iter().collect();

    let (waiter, mut waiter_peer, _done) = connection(410, &send, &live, &inbound);
    waiter.greet();
    let frame = encode_frame_to_vec(&ClientMsg::SetReady(true)).expect("encoded");
    waiter_peer.write_all(&frame).expect("sent into full queue");
    inbound.wait_for_waiters(1);

    // Free one actual queued Msg (not a trailing Disconnected event), then immediately attempt a
    // synchronous barging arrival on a zero wait limit. Strict FIFO queueing refuses the barger so
    // the parked waiter receives the freed slot.
    let barger = inbound.peer_with_wait(Duration::ZERO);
    barger.greet();
    let msg_idx = held_events
        .iter()
        .position(|event| matches!(event, NetEvent::Msg(..)))
        .expect("one held message");
    drop(held_events.swap_remove(msg_idx));
    assert!(
        barger.queue(ClientMsg::SetReady(true)).is_err(),
        "a fresh arrival must not barge ahead of a parked waiter"
    );

    let next = receive
        .recv_timeout(HANG_GUARD)
        .expect("the parked waiter receives the freed slot");
    assert!(matches!(next, NetEvent::Msg(bota_proto::PlayerId(410), _)));
    assert_eq!(inbound.waiters(), 0);

    drop(next);
    drop(held_events);
    waiter.abort();
    for (conn, _) in fillers {
        conn.abort();
    }
}

#[test]
fn a_recorded_peer_preserves_frames_and_reports_a_bad_prefix_after_the_greeting() {
    let hello = ClientMsg::hello(Role::Bot, "recorded", None, bota_core::WIRE_FINGERPRINT);
    let ready = ClientMsg::SetReady(true);
    let mut bytes = encode_frame_to_vec(&hello).unwrap();
    bytes.extend(encode_frame_to_vec(&ready).unwrap());
    let len = bota_proto::MAX_CLIENT_PAYLOAD_LEN + 1;
    bytes.extend((len as u32).to_le_bytes());
    let (send, receive) = mpsc::channel();
    Listeners::in_memory(vec![Box::new(std::io::Cursor::new(bytes))])
        .unwrap()
        .start(&send)
        .unwrap();
    let next = || receive.recv_timeout(HANG_GUARD).expect("next event");
    let NetEvent::Connected(stream) = next() else {
        panic!("expected a connection")
    };
    let terms = Terms {
        events: &send,
        inbound: &crate::net::InboundBudget::default(),
        live: &LiveConnections::default(),
        idle_timeout: None,
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        world_tick: &Arc::default(),
        linger: &Linger::SERVED,
    };
    let id = bota_proto::PlayerId(7);
    let conn = Connection::spawn(
        id,
        stream,
        &terms,
        &crate::net::AdmissionDeadlines::default(),
        HELLO_DEADLINE,
    )
    .unwrap();
    for expected in [hello, ready] {
        let NetEvent::Msg(who, msg) = next() else {
            panic!("expected a client message")
        };
        assert_eq!(who, id);
        assert_eq!(msg.into_message(), expected);
        conn.seat();
    }
    assert!(
        matches!(next(), NetEvent::Breached(who, crate::net::Breach::Oversized { len: reported }) if who == id && reported == len)
    );
    conn.close_and_wait();
}

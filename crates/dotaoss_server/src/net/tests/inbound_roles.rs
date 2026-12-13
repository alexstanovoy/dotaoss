//! A peer is cut off only for what it sent itself: however many strangers and spectators fill
//! the queue of messages the server has not yet heard, a seated player's next message is
//! queued and heard, and its connection stays.

use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;

use super::*;
use crate::game_loop::{Hold, TestHooks};
use crate::net::{MAX_QUEUED_CLIENT_MESSAGES, MAX_QUEUED_MESSAGES_PER_PEER};
use crate::spectators::Spectators;

/// Peers that, each at its own bound, hold the whole of the shared queue between them.
const CROWD: usize = MAX_QUEUED_CLIENT_MESSAGES / MAX_QUEUED_MESSAGES_PER_PEER;

/// Who fills the queue.
#[derive(Clone, Copy, Debug)]
enum Crowd {
    /// Connections that never say Hello.
    Strangers,
    /// Connections that said Hello as watchers.
    Spectators,
}

/// A server whose lobby the test can stop reading, with one seat held by a bot that has said
/// Hello and nothing else.
fn server_with_a_seated_bot() -> (std::net::SocketAddr, Arc<Hold>, TestClient) {
    let hold = Arc::new(Hold::default());
    let mut opts = realtime(31);
    opts.spectators = Spectators::Open;
    let addr = start_hooked_server(
        opts,
        TestHooks {
            hold: Some(Arc::clone(&hold)),
            ..Default::default()
        },
    );
    let mut bot = TestClient::connect(addr);
    bot.hello(Role::Bot, None);
    bot.recv_until(|msg| matches!(msg, ServerMsg::Welcome { .. }).then_some(()));
    (addr, hold, bot)
}

/// A client dialling from `127.0.0.<last>`: a server bounds the watchers of one source, so a
/// crowd of them comes from as many as it has members.
fn connect_from_source(addr: std::net::SocketAddr, last: u8) -> TestClient {
    let socket =
        socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None).expect("a socket");
    let source = std::net::SocketAddr::from(([127, 0, 0, last], 0));
    socket.bind(&source.into()).expect("a loopback source");
    socket.connect(&addr.into()).expect("connect");
    let stream = TcpStream::from(socket);
    stream
        .set_read_timeout(Some(HANG_GUARD))
        .expect("set timeout");
    TestClient {
        stream,
        reader: Inbox::default(),
    }
}

fn hold_the_lobby(hold: &Hold) {
    let started = Instant::now();
    hold.held.store(true, SeqCst);
    while !hold.holding.load(SeqCst) {
        assert!(started.elapsed() < HANG_GUARD, "lobby hold never engaged");
        thread::yield_now();
    }
}

/// Opens `CROWD` connections of `kind`: spectators greet and queue 64 messages each to fill the
/// shared unseated bucket completely (probing after all 64); strangers have not said Hello so
/// each queues at most its 1 handshake frame (probing after frame 1, then sending 63 more that
/// remain blocked pre-Hello).
fn fill_the_queue(addr: std::net::SocketAddr, kind: Crowd, hold: &Hold) -> Vec<TestClient> {
    let mut crowd = Vec::new();
    for _ in 0..CROWD {
        let mut peer = match kind {
            Crowd::Strangers => TestClient::connect(addr),
            Crowd::Spectators => connect_from_source(addr, 2 + crowd.len() as u8),
        };
        match kind {
            Crowd::Strangers => {
                peer.send(&ClientMsg::Probe { id: 0 });
                peer.recv_until(|msg| matches!(msg, ServerMsg::Echo { id: 0 }).then_some(()));
            }
            Crowd::Spectators => {
                peer.hello(Role::Spectator, None);
                peer.recv_until(|msg| matches!(msg, ServerMsg::Welcome { .. }).then_some(()));
            }
        }
        crowd.push(peer);
    }
    hold_the_lobby(hold);
    for peer in &mut crowd {
        match kind {
            Crowd::Spectators => {
                for _ in 0..MAX_QUEUED_MESSAGES_PER_PEER {
                    peer.send(&ClientMsg::SetReady(true));
                }
                peer.send(&ClientMsg::Probe { id: 1 });
                peer.recv_until(|msg| matches!(msg, ServerMsg::Echo { id: 1 }).then_some(()));
            }
            Crowd::Strangers => {
                peer.send(&ClientMsg::SetReady(true));
                peer.send(&ClientMsg::Probe { id: 1 });
                peer.recv_until(|msg| matches!(msg, ServerMsg::Echo { id: 1 }).then_some(()));
                for _ in 1..MAX_QUEUED_MESSAGES_PER_PEER {
                    peer.send(&ClientMsg::SetReady(true));
                }
            }
        }
    }
    crowd
}

fn a_seat_is_heard_while(kind: Crowd) {
    let (addr, hold, mut bot) = server_with_a_seated_bot();
    let _crowd = fill_the_queue(addr, kind, &hold);
    bot.send(&say(Audience::All, "still here"));
    // The reader answers a probe only after queueing the message before it: receiving Echo while
    // the lobby is still held proves the seat drew on its own share rather than waiting on the
    // full unseated queue.
    bot.send(&ClientMsg::Probe { id: 2 });
    bot.recv_until(|msg| matches!(msg, ServerMsg::Echo { id: 2 }).then_some(()));
    hold.held.store(false, SeqCst);
    let heard = bot.recv_until(|msg| match msg {
        ServerMsg::Heard(heard) => Some(heard.line.body),
        _ => None,
    });
    assert_eq!(heard, Body::Text("still here".to_owned()));
}

#[test]
fn a_seated_player_is_heard_while_strangers_fill_the_shared_queue() {
    a_seat_is_heard_while(Crowd::Strangers);
}

#[test]
fn a_seated_player_is_heard_while_spectators_fill_the_shared_queue() {
    a_seat_is_heard_while(Crowd::Spectators);
}

#[test]
fn a_reconnecting_seat_holder_is_heard_and_seated_while_the_shared_queue_is_full() {
    let hold = Arc::new(Hold::default());
    let mut opts = realtime(32);
    opts.spectators = Spectators::Open;
    let addr = start_hooked_server(
        opts,
        TestHooks {
            hold: Some(Arc::clone(&hold)),
            ..Default::default()
        },
    );
    let key = dotaoss_proto::SeatKey([9; 32]);
    let mut original = TestClient::connect(addr);
    original.hello(Role::Bot, Some(key));
    let slot = original.recv_until(|msg| match msg {
        ServerMsg::Welcome { slot, .. } => Some(slot),
        _ => None,
    });
    assert_eq!(slot, Some(SlotId(0)));
    original.leave();

    // Open the reconnecting TCP link before holding the lobby so adopt() spawns its reader, while
    // it has not yet sent Hello.
    let mut reconnector = TestClient::connect(addr);
    reconnector.send(&ClientMsg::Probe { id: 0 });
    reconnector.recv_until(|msg| matches!(msg, ServerMsg::Echo { id: 0 }).then_some(()));

    let _crowd = fill_the_queue(addr, Crowd::Spectators, &hold);

    // Send Hello while the shared unseated bucket is held completely full by spectators.
    // Receiving Echo for the Probe right behind Hello proves Hello queued without waiting on
    // the full unseated bucket.
    reconnector.hello(Role::Bot, Some(key));
    reconnector.send(&ClientMsg::Probe { id: 2 });
    reconnector.recv_until_within(
        Duration::from_secs(15),
        "reconnecting seat's Hello was not answered while the shared queue was full",
        |msg| matches!(msg, ServerMsg::Echo { id: 2 }).then_some(()),
    );

    hold.held.store(false, SeqCst);
    let returned = reconnector.recv_until(|msg| match msg {
        ServerMsg::Welcome { slot, .. } => Some(slot),
        _ => None,
    });
    assert_eq!(returned, Some(SlotId(0)));
    reconnector.send(&say(Audience::All, "back in seat"));
    let heard = reconnector.recv_until(|msg| match msg {
        ServerMsg::Heard(heard) => Some(heard.line.body),
        _ => None,
    });
    assert_eq!(heard, Body::Text("back in seat".to_owned()));
}

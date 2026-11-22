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
    hold.held.store(true, SeqCst);
    while !hold.holding.load(SeqCst) {
        thread::yield_now();
    }
}

/// Opens `CROWD` connections of `kind`, each of which queues as many messages as one peer may,
/// and returns once the server's reader of each has queued them all: its probe, answered by the
/// reader itself, comes after the messages before it.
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
        for _ in 0..MAX_QUEUED_MESSAGES_PER_PEER {
            peer.send(&ClientMsg::SetReady(true));
        }
        peer.send(&ClientMsg::Probe { id: 1 });
        peer.recv_until(|msg| matches!(msg, ServerMsg::Echo { id: 1 }).then_some(()));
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

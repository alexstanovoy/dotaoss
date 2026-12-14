//! How the threaded [`Net`] ends: a clean close is no message, a broken
//! connection is an error.

mod lobby;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use dotaoss_proto::{
    ClientMsg, HeroId, PlayerId, RejectReason, Role, SeatKey, ServerMsg, SlotId, TickMode,
    encode_frame_to_vec,
};

use crate::{Endpoint, Link, Net, Redial, Transport};

fn hello() -> ClientMsg {
    ClientMsg::hello(Role::Bot, "net", None, dotaoss_core::WIRE_FINGERPRINT)
}

fn wake_events(link: &Net) -> mpsc::Receiver<()> {
    use std::sync::Arc;
    use std::task::{Wake, Waker};

    struct Notify(mpsc::Sender<()>);
    impl Wake for Notify {
        fn wake(self: Arc<Self>) {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "test waker may fire after receiver is dropped"
            )]
            let _ = self.0.send(());
        }
    }

    let (notify, wakes) = mpsc::channel();
    link.set_waker(Waker::from(Arc::new(Notify(notify))));
    wakes
        .recv_timeout(Duration::from_secs(10))
        .expect("registration wakes for any queued data");
    wakes
}

#[test]
fn an_inbound_message_and_link_end_wake_a_caller_without_polling() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = listener.local_addr().expect("address").to_string();
    let (advance, steps) = mpsc::channel();
    let peer = thread::spawn(move || {
        let (mut peer, _) = listener.accept().expect("accept");
        steps.recv().expect("send after registration");
        let message = ServerMsg::Refused {
            reason: RejectReason::SeatHeld,
        };
        peer.write_all(&encode_frame_to_vec(&message).expect("encode"))
            .expect("deliver message");
        steps.recv().expect("close after delivery");
    });
    let mut link = Net::connect_with(&address, Redial::OFF).expect("connect");
    let wakes = wake_events(&link);
    advance.send(()).expect("send a message");
    wakes
        .recv_timeout(Duration::from_secs(10))
        .expect("inbound message must wake its caller");
    assert!(matches!(
        link.poll().as_slice(),
        [ServerMsg::Refused {
            reason: RejectReason::SeatHeld
        }]
    ));
    advance.send(()).expect("close the link");
    wakes
        .recv_timeout(Duration::from_secs(10))
        .expect("link end must wake its caller");
    assert!(link.is_closed());
    peer.join().expect("peer closed");
}

#[test]
fn a_clean_close_is_no_message() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr").to_string();
    let server = thread::spawn(move || {
        let (mut peer, _) = listener.accept().expect("accept");
        let mut buf = [0u8; 256];
        let _ = peer.read(&mut buf).expect("the hello arrives");
    });
    let mut net = Net::connect_with(&addr, Redial::OFF).expect("connect");
    net.send(&hello()).expect("send");
    server.join().expect("the server side ends");
    assert!(net.recv().expect("no error").is_none());
}

#[test]
fn a_reset_connection_is_an_error() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr").to_string();
    let server = thread::spawn(move || {
        let (peer, _) = listener.accept().expect("accept");
        // Closing with the hello unread makes the kernel reset the connection: peeking waits
        // for it to be there, and leaves it unread.
        let mut buf = [0u8; 256];
        assert!(peer.peek(&mut buf).expect("the hello arrives") > 0);
        drop(peer);
    });
    let mut net = Net::connect_with(&addr, Redial::OFF).expect("connect");
    net.send(&hello()).expect("send");
    server.join().expect("the server side ends");
    net.recv().expect_err("a reset is not a clean close");
}

#[test]
fn a_redial_lasts_until_the_server_answers_on_the_fresh_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr").to_string();
    let (greeted, hello_again) = mpsc::channel();
    let (answer, go) = mpsc::channel();
    let server = thread::spawn(move || {
        let (first, _) = listener.accept().expect("accept");
        let mut buf = [0u8; 256];
        // Dropped with the hello unread, the connection is reset: a break to dial again after.
        assert!(first.peek(&mut buf).expect("the hello arrives") > 0);
        drop(first);
        let (mut fresh, _) = listener.accept().expect("the client dials again");
        let _ = fresh.read(&mut buf).expect("the hello arrives again");
        // Connected and greeted, but nothing back until the test says so: a black hole.
        greeted.send(()).expect("the test listens");
        go.recv().expect("the test answers");
        fresh
            .write_all(&encode_frame_to_vec(&ServerMsg::Ping).expect("encode"))
            .expect("ping");
        // Held open until the client has taken the ping in.
        go.recv().expect_err("the test is done");
    });
    let mut net = Net::connect(&addr).expect("connect");
    net.send(&hello()).expect("send");
    hello_again.recv().expect("the fresh connection is greeted");
    assert!(net.is_redialing(), "no word from the fresh connection yet");
    let wakes = wake_events(&net);
    answer.send(()).expect("the server waits");
    wakes
        .recv_timeout(Duration::from_secs(300))
        .expect("the server answered");
    assert!(!net.is_redialing());
    assert!(!net.is_closed());
    drop(answer);
    server.join().expect("the server side ends");
}

/// A server that floods a caller who stalled: the reader stops taking bytes
/// once the inbox holds its bound of payload, so the server's writes stall
/// too. It took a thousand messages whatever their size, and a decoded
/// message can take sixteen times its payload.
#[test]
fn a_stalled_caller_holds_a_bounded_inbox_of_a_flooding_server() {
    use dotaoss_proto::{LobbySlot, SlotId, Team};
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr").to_string();
    let slot = LobbySlot {
        slot: SlotId(0),
        team: Team::Radiant,
        name: "x".repeat(64 * 1024),
        role: None,
        hero: None,
        ready: false,
    };
    let frame = encode_frame_to_vec(&ServerMsg::LobbyState {
        slots: vec![slot],
        same_heroes: true,
        pick: dotaoss_proto::PickPhase::Waiting,
        heroes: Vec::new(),
        catalogue: dotaoss_core::Catalogue::FULL.prefix(),
    })
    .expect("encode");
    let server = thread::spawn(move || {
        let (mut peer, _) = listener.accept().expect("accept");
        peer.set_write_timeout(Some(Duration::from_secs(2)))
            .expect("timeout");
        let mut written = 0usize;
        while written < 1024 * frame.len() && peer.write_all(&frame).is_ok() {
            written += frame.len();
        }
        written
    });
    let net = Net::connect_with(&addr, Redial::OFF).expect("connect");
    let written = server.join().expect("the server side ends");
    drop(net);
    assert!(
        written < 40 * 1024 * 1024,
        "{written} bytes were taken in for a caller that read none"
    );
}

/// A client that comes back to its seat with the seat's key (a new process, a new link) may
/// find the server still holding it for the old connection, which the server has not yet seen
/// end: it is refused (SeatHeld), and dials again by its policy until the seat is let go.
#[test]
fn a_seat_still_held_for_the_old_connection_is_taken_once_it_is_let_go() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr").to_string();
    let server = thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let (mut first, _) = listener.accept().expect("accept");
        let _ = first.read(&mut buf).expect("the hello arrives");
        let held = ServerMsg::Refused {
            reason: RejectReason::SeatHeld,
        };
        first
            .write_all(&encode_frame_to_vec(&held).expect("encode"))
            .expect("refused");
        drop(first);
        let (mut fresh, _) = listener.accept().expect("the client dials again");
        let _ = fresh.read(&mut buf).expect("the hello arrives again");
        let welcome = ServerMsg::Welcome {
            player_id: PlayerId(1),
            slot: Some(SlotId(0)),
            tick_rate: 30,
            mode: TickMode::Lockstep,
        };
        fresh
            .write_all(&encode_frame_to_vec(&welcome).expect("encode"))
            .expect("welcome");
        // Held open until the client has its seat.
        while fresh.read(&mut buf).is_ok_and(|read| read > 0) {}
    });
    let redial = Redial {
        attempts: 3,
        first_wait: Duration::from_millis(1),
        longest_wait: Duration::from_millis(1),
    };
    let endpoint = Endpoint::parse(&addr).expect("an endpoint");
    let key = Some(SeatKey([7; 32]));
    let (link, seated) = Link::join_at(
        endpoint,
        "net",
        HeroId::SHADOW_FIEND,
        key,
        Duration::from_secs(30),
        redial,
    )
    .expect("the seat, once the old connection let it go");
    assert_eq!(seated.slot, SlotId(0));
    drop(link);
    server.join().expect("the server side ends");
}

/// Reads the frames of one hello and the catalogue after it from a fresh connection.
fn read_greeting(peer: &mut std::net::TcpStream) -> (ClientMsg, ClientMsg) {
    let mut frames = dotaoss_proto::FrameReader::new();
    let mut said = Vec::new();
    let mut buf = [0u8; 4096];
    while said.len() < 2 {
        let read = peer.read(&mut buf).expect("the greeting arrives");
        assert!(read > 0, "the client closed before its catalogue");
        frames.push(&buf[..read]);
        while let Some(msg) = frames.next_message::<ClientMsg>().expect("a client frame") {
            said.push(msg);
        }
    }
    (said[0].clone(), said[1].clone())
}

/// A server of an earlier wire this build admits (`dotaoss_core::ADMITTED_WIRES`) answers this
/// build's hello with `WireMismatch` naming its own and closes: the client dials again speaking
/// that wire, says that build's items, and is welcomed: each wire it admits, none when it admits
/// none. Any other wire stays refused (`a_server_of_a_wire_not_admitted_is_not_dialed_again`).
#[test]
fn a_server_of_an_admitted_earlier_wire_is_dialed_again_in_its_wire() {
    for &earlier in dotaoss_core::ADMITTED_WIRES {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr").to_string();
        let server = thread::spawn(move || {
            let (mut first, _) = listener.accept().expect("accept");
            let (hello, catalogue) = read_greeting(&mut first);
            let mismatch = ServerMsg::WireMismatch {
                server_fingerprint: earlier.wire,
            };
            first
                .write_all(&encode_frame_to_vec(&mismatch).expect("encode"))
                .expect("mismatch");
            drop(first);
            let (mut fresh, _) = listener.accept().expect("the client dials again");
            let again = read_greeting(&mut fresh);
            let welcome = ServerMsg::Welcome {
                player_id: PlayerId(1),
                slot: Some(SlotId(0)),
                tick_rate: 30,
                mode: TickMode::Lockstep,
            };
            fresh
                .write_all(&encode_frame_to_vec(&welcome).expect("encode"))
                .expect("welcome");
            let mut buf = [0u8; 4096];
            while fresh.read(&mut buf).is_ok_and(|read| read > 0) {}
            ((hello, catalogue), again)
        });
        let redial = Redial {
            attempts: 3,
            first_wait: Duration::from_millis(1),
            longest_wait: Duration::from_millis(1),
        };
        let endpoint = Endpoint::parse(&addr).expect("an endpoint");
        let (link, seated) = Link::join_at(
            endpoint,
            "net",
            HeroId::SHADOW_FIEND,
            None,
            Duration::from_secs(30),
            redial,
        )
        .expect("a seat on the earlier wire");
        assert_eq!(seated.slot, SlotId(0));
        drop(link);
        let ((hello, catalogue), (hello_again, catalogue_again)) =
            server.join().expect("the server side ends");
        let wire = |hello: &ClientMsg| match hello {
            ClientMsg::Hello {
                wire_fingerprint, ..
            } => *wire_fingerprint,
            other => panic!("a hello first, not {other:?}"),
        };
        assert_eq!(wire(&hello), dotaoss_core::WIRE_FINGERPRINT);
        assert_eq!(
            catalogue,
            ClientMsg::Catalogue(dotaoss_core::Catalogue::FULL.prefix())
        );
        assert_eq!(wire(&hello_again), earlier.wire);
        assert_eq!(catalogue_again, ClientMsg::Catalogue(earlier.catalogue));
    }
}

/// A link dials one server through `redial` and takes a seat as a lone Shadow Fiend.
fn join_once(addr: &str) -> std::io::Result<crate::Seated> {
    let redial = Redial {
        attempts: 3,
        first_wait: Duration::from_millis(1),
        longest_wait: Duration::from_millis(1),
    };
    let endpoint = Endpoint::parse(addr).expect("an endpoint");
    Link::join_at(
        endpoint,
        "net",
        HeroId::SHADOW_FIEND,
        None,
        Duration::from_secs(30),
        redial,
    )
    .map(|(_, seated)| seated)
}

/// Answers a connection's greeting with a `WireMismatch` naming `named`, and closes it; the
/// hello's wire comes back.
fn mismatch(peer: &mut std::net::TcpStream, named: u64) -> u64 {
    let (hello, _) = read_greeting(peer);
    let mismatch = ServerMsg::WireMismatch {
        server_fingerprint: named,
    };
    peer.write_all(&encode_frame_to_vec(&mismatch).expect("encode"))
        .expect("mismatch");
    match hello {
        ClientMsg::Hello {
            wire_fingerprint, ..
        } => wire_fingerprint,
        other => panic!("a hello first, not {other:?}"),
    }
}

/// Whether anyone dialed the listener since: checked once the client gave up, so nothing can
/// come later.
fn dialed_again(listener: &TcpListener) -> bool {
    listener.set_nonblocking(true).expect("nonblocking");
    match listener.accept() {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => false,
        Err(error) => panic!("the listener failed: {error}"),
    }
}

/// A server of a wire this build does not admit stays refused: no second dial.
#[test]
fn a_server_of_a_wire_not_admitted_is_not_dialed_again() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr").to_string();
    let other = dotaoss_core::WIRE_FINGERPRINT ^ 1;
    assert!(!dotaoss_core::admits_wire(other));
    let (gave_up, given_up) = mpsc::channel();
    let server = thread::spawn(move || {
        let (mut first, _) = listener.accept().expect("accept");
        mismatch(&mut first, other);
        drop(first);
        given_up.recv().expect("the client gave up");
        dialed_again(&listener)
    });
    let refused = join_once(&addr).expect_err("refused");
    gave_up.send(()).expect("the server waits");
    assert!(
        refused.to_string().contains(&format!("{other:016x}")),
        "{refused}"
    );
    assert!(
        !server.join().expect("the server side ends"),
        "dialed again"
    );
}

/// One fallback a link: a server that, spoken to in the admitted wire it named, names yet another
/// wire the client admits (here this build's own, which the client began with) is not followed
/// round; the client stops with the three wires named, and dials no third time. For each wire it
/// admits, none when it admits none.
#[test]
fn a_second_wire_named_after_the_fallback_is_a_hard_failure() {
    for &earlier in dotaoss_core::ADMITTED_WIRES {
        let own = dotaoss_core::WIRE_FINGERPRINT;
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr").to_string();
        let (gave_up, given_up) = mpsc::channel();
        let server = thread::spawn(move || {
            let (mut first, _) = listener.accept().expect("accept");
            let asked = mismatch(&mut first, earlier.wire);
            drop(first);
            let (mut second, _) = listener.accept().expect("the client dials again");
            let fell_back = mismatch(&mut second, own);
            drop(second);
            given_up.recv().expect("the client gave up");
            (asked, fell_back, dialed_again(&listener))
        });
        let refused = join_once(&addr).expect_err("refused");
        gave_up.send(()).expect("the server waits");
        let (asked, fell_back, third) = server.join().expect("the server side ends");
        assert_eq!((asked, fell_back), (own, earlier.wire));
        assert!(!third, "dialed a third time");
        assert_eq!(
            refused.to_string(),
            format!(
                "the server named wire {own:016x} after this client had fallen back from {own:016x} \
to {:016x}, the one fallback a link makes; not dialing again",
                earlier.wire
            )
        );
    }
}

/// A game link named by an IPv6 address, `wss://[::1]:port`, connects: the server's name for TLS
/// is the address without its brackets, checked against the certificate's address.
#[cfg(feature = "websocket")]
#[test]
fn a_link_opens_to_a_wss_server_named_by_an_ipv6_address() {
    use std::sync::Arc;

    use rustls::pki_types::PrivateKeyDer;
    use rustls::pki_types::pem::PemObject;

    let cert_pem = include_str!("../../tests/tls/ip_loopback_cert.pem");
    let key_pem = include_str!("../../tests/tls/ip_loopback_key.pem");
    let chain = rustls::pki_types::CertificateDer::pem_slice_iter(cert_pem.as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .expect("the certificate");
    let key = PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).expect("the key");
    let server_config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .expect("TLS 1.3")
    .with_no_client_auth()
    .with_single_cert(chain, key)
    .expect("a certificate that fits its key");
    let listener = TcpListener::bind("[::1]:0").expect("bind the IPv6 loopback");
    let port = listener.local_addr().expect("address").port();
    let (done, finished) = mpsc::channel::<()>();
    let server = thread::spawn(move || {
        let (tcp, _) = listener.accept().expect("accept");
        let connection =
            rustls::ServerConnection::new(Arc::new(server_config)).expect("a connection");
        let stream = rustls::StreamOwned::new(connection, tcp);
        let socket = tungstenite::accept(stream).map_err(|error| error.to_string());
        finished
            .recv_timeout(Duration::from_secs(10))
            .expect("client finished handshake test");
        socket.map(|_| ())
    });
    let tls = crate::TlsConfig::trust_pem(cert_pem).expect("the certificate is trusted");
    let endpoint = Endpoint::parse(&format!("wss://[::1]:{port}"))
        .expect("an endpoint")
        .with_tls(tls);

    let opened = Link::open(endpoint, Duration::from_secs(10));
    let opened = opened.err().map(|error| error.to_string());
    done.send(()).expect("the server waits");

    assert_eq!(opened, None, "the client could not open the link");
    assert_eq!(server.join().expect("the server thread"), Ok(()));
}

#[test]
fn redialing_net_preserves_orders_across_seat_held_and_flushes_on_welcome() {
    use dotaoss_proto::{FrameReader, Order};

    fn read_n_client_msgs(peer: &mut std::net::TcpStream, count: usize) -> Vec<ClientMsg> {
        let mut reader = FrameReader::new();
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        while out.len() < count {
            let n = peer.read(&mut buf).expect("read client frame");
            assert!(
                n > 0,
                "unexpected EOF waiting for {count} msgs, got {out:?}"
            );
            reader.push(&buf[..n]);
            while let Some(msg) = reader.next_message::<ClientMsg>().expect("valid frame") {
                out.push(msg);
            }
        }
        out
    }

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr").to_string();
    let (second_ready_tx, second_ready_rx) = mpsc::channel();
    let (send_seat_held_tx, send_seat_held_rx) = mpsc::channel();
    let (third_ready_tx, third_ready_rx) = mpsc::channel();
    let (send_welcome_tx, send_welcome_rx) = mpsc::channel();

    let order_a = ClientMsg::Order {
        seq: 11,
        unit: None,
        order: Order::Glyph,
        seen: Some(1),
        queue: false,
    };
    let order_b = ClientMsg::Order {
        seq: 12,
        unit: None,
        order: Order::Buyback,
        seen: Some(2),
        queue: false,
    };
    let order_c = ClientMsg::Order {
        seq: 13,
        unit: None,
        order: Order::Glyph,
        seen: Some(3),
        queue: false,
    };

    let server = thread::spawn(move || {
        // Connection 1: reset right after Hello arrives.
        let (first, _) = listener.accept().expect("accept 1");
        let mut peek = [0u8; 256];
        assert!(first.peek(&mut peek).expect("peek hello") > 0);
        drop(first);

        // Connection 2: receive Hello, pause while client queues order_a, then reply SeatHeld.
        let (mut second, _) = listener.accept().expect("accept 2");
        let second_msgs = read_n_client_msgs(&mut second, 1);
        assert!(matches!(second_msgs[0], ClientMsg::Hello { .. }));
        second_ready_tx.send(()).expect("notify second ready");
        send_seat_held_rx.recv().expect("wait to send SeatHeld");
        second
            .write_all(
                &encode_frame_to_vec(&ServerMsg::Refused {
                    reason: RejectReason::SeatHeld,
                })
                .expect("encode SeatHeld"),
            )
            .expect("write SeatHeld");
        drop(second);

        // Connection 3: greeting must include Hello + order_a; then pause while client queues
        // order_b, reply Welcome, and receive order_b (flushed on UP) followed by order_c.
        let (mut third, _) = listener.accept().expect("accept 3");
        let greeted = read_n_client_msgs(&mut third, 2);
        third_ready_tx.send(()).expect("notify third ready");
        send_welcome_rx.recv().expect("wait to send Welcome");
        third
            .write_all(
                &encode_frame_to_vec(&ServerMsg::Welcome {
                    player_id: PlayerId(1),
                    slot: Some(SlotId(0)),
                    tick_rate: 30,
                    mode: TickMode::Lockstep,
                })
                .expect("encode Welcome"),
            )
            .expect("write Welcome");
        let after_welcome = read_n_client_msgs(&mut third, 2);
        (greeted, after_welcome)
    });

    let redial = Redial {
        attempts: 5,
        first_wait: Duration::from_millis(1),
        longest_wait: Duration::from_millis(5),
    };
    let mut net = Net::connect_with(&addr, redial).expect("connect");
    net.send(&hello()).expect("send hello");

    second_ready_rx.recv().expect("second greeted");
    assert!(net.is_redialing(), "still REDIALING before server answers");
    net.send(&order_a).expect("queue order_a while REDIALING");
    send_seat_held_tx.send(()).expect("trigger SeatHeld");

    third_ready_rx.recv().expect("third greeted with order_a");
    assert!(
        net.is_redialing(),
        "still REDIALING on third attempt before Welcome"
    );
    net.send(&order_b)
        .expect("queue order_b after greet while REDIALING");
    send_welcome_tx.send(()).expect("trigger Welcome");

    let welcome = net
        .recv_timeout(Duration::from_secs(5))
        .expect("recv Welcome");
    assert!(matches!(welcome, Some(ServerMsg::Welcome { .. })));
    assert!(!net.is_redialing(), "UP once Welcome is received");
    net.send(&order_c).expect("send order_c once UP");

    let (greeted, after_welcome) = server.join().expect("server done");
    assert!(matches!(greeted[0], ClientMsg::Hello { .. }));
    assert_eq!(
        greeted[1], order_a,
        "order sent while REDIALING must survive SeatHeld and arrive in the next greeting"
    );
    assert_eq!(
        after_welcome,
        vec![order_b, order_c],
        "order sent after greet while REDIALING must flush on UP before later live orders"
    );
}

#[cfg(feature = "websocket")]
#[test]
fn websocket_redialing_net_queues_orders_until_up_instead_of_dropping_into_dead_ws_sink() {
    use dotaoss_proto::{LEN_PREFIX, Order, decode_payload};
    use tungstenite::Message;

    fn read_ws_client_msg(ws: &mut tungstenite::WebSocket<std::net::TcpStream>) -> ClientMsg {
        loop {
            match ws.read().expect("read ws frame") {
                Message::Binary(bytes) => {
                    return decode_payload(&bytes[LEN_PREFIX..]).expect("decode client msg");
                }
                Message::Ping(_) | Message::Pong(_) => {}
                other => panic!("unexpected ws message: {other:?}"),
            }
        }
    }

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr").to_string();
    let (second_ready_tx, second_ready_rx) = mpsc::channel();
    let (send_seat_held_tx, send_seat_held_rx) = mpsc::channel();
    let (third_ready_tx, third_ready_rx) = mpsc::channel();
    let (send_welcome_tx, send_welcome_rx) = mpsc::channel();

    let order_1 = ClientMsg::Order {
        seq: 21,
        unit: None,
        order: Order::Glyph,
        seen: Some(1),
        queue: false,
    };
    let order_2 = ClientMsg::Order {
        seq: 22,
        unit: None,
        order: Order::Buyback,
        seen: Some(2),
        queue: false,
    };
    let order_3 = ClientMsg::Order {
        seq: 23,
        unit: None,
        order: Order::Glyph,
        seen: Some(3),
        queue: false,
    };

    let server = thread::spawn(move || {
        // WS #1: read Hello, then drop TCP without close handshake to force REDIALING.
        let (tcp1, _) = listener.accept().expect("accept ws 1");
        let mut ws1 = tungstenite::accept(tcp1).expect("handshake ws 1");
        assert!(matches!(
            read_ws_client_msg(&mut ws1),
            ClientMsg::Hello { .. }
        ));
        drop(ws1);

        // WS #2: read Hello, let client send order_1 while REDIALING, then reply SeatHeld.
        let (tcp2, _) = listener.accept().expect("accept ws 2");
        let mut ws2 = tungstenite::accept(tcp2).expect("handshake ws 2");
        assert!(matches!(
            read_ws_client_msg(&mut ws2),
            ClientMsg::Hello { .. }
        ));
        second_ready_tx.send(()).expect("notify ws 2 ready");
        send_seat_held_rx.recv().expect("wait for SeatHeld");
        ws2.send(Message::Binary(
            encode_frame_to_vec(&ServerMsg::Refused {
                reason: RejectReason::SeatHeld,
            })
            .expect("encode SeatHeld")
            .into(),
        ))
        .expect("send SeatHeld");
        drop(ws2);

        // WS #3: greeting carries Hello + order_1; after Welcome, order_2 flushes then order_3.
        let (tcp3, _) = listener.accept().expect("accept ws 3");
        let mut ws3 = tungstenite::accept(tcp3).expect("handshake ws 3");
        let g0 = read_ws_client_msg(&mut ws3);
        let g1 = read_ws_client_msg(&mut ws3);
        third_ready_tx.send(()).expect("notify ws 3 ready");
        send_welcome_rx.recv().expect("wait for Welcome");
        ws3.send(Message::Binary(
            encode_frame_to_vec(&ServerMsg::Welcome {
                player_id: PlayerId(1),
                slot: Some(SlotId(0)),
                tick_rate: 30,
                mode: TickMode::Lockstep,
            })
            .expect("encode Welcome")
            .into(),
        ))
        .expect("send Welcome");
        let a0 = read_ws_client_msg(&mut ws3);
        let a1 = read_ws_client_msg(&mut ws3);
        (vec![g0, g1], vec![a0, a1])
    });

    let redial = Redial {
        attempts: 5,
        first_wait: Duration::from_millis(1),
        longest_wait: Duration::from_millis(5),
    };
    let mut net = Net::connect_with(&format!("ws://{addr}"), redial).expect("ws connect");
    net.send(&hello()).expect("send hello");

    second_ready_rx.recv().expect("ws 2 greeted");
    assert!(net.is_redialing());
    net.send(&order_1).expect("queue order_1 while REDIALING");
    send_seat_held_tx.send(()).expect("send SeatHeld");

    third_ready_rx.recv().expect("ws 3 greeted with order_1");
    assert!(net.is_redialing());
    net.send(&order_2)
        .expect("queue order_2 after greet while REDIALING");
    send_welcome_tx.send(()).expect("send Welcome");

    let welcome = net
        .recv_timeout(Duration::from_secs(5))
        .expect("recv Welcome");
    assert!(matches!(welcome, Some(ServerMsg::Welcome { .. })));
    assert!(!net.is_redialing());
    net.send(&order_3).expect("send order_3 once UP");

    let (greeted, after_welcome) = server.join().expect("ws server done");
    assert!(matches!(greeted[0], ClientMsg::Hello { .. }));
    assert_eq!(greeted[1], order_1);
    assert_eq!(after_welcome, vec![order_2, order_3]);
}

mod weight {
    use dotaoss_proto::{
        EntityId, Inflictor, ItemId, MapId, MatchInfo, ObjectiveSet, RuneSet, ServerMsg, ShopEntry,
        ShopZoneView, Team, TetherSpan, TetherView, TickMode, Vec2, WorldView,
    };

    use dotaoss_wire::message_weight;

    pub(super) fn empty_match_info() -> MatchInfo {
        MatchInfo {
            match_id: 1,
            map: MapId(0),
            tick_rate: 30,
            trees: Vec::new(),
            terrain_cells: 128,
            terrain_rle: vec![(16_384, 0x80)],
            opaque_cells: Vec::new(),
            mode: TickMode::Lockstep,
            picks: Vec::new(),
            shop: Vec::new(),
            fountains: [Vec2::ZERO; 2],
            secret_shops: Vec::new(),
            neutral_items: false,
            cheats: false,
            catalogue: dotaoss_core::Catalogue::FULL.prefix(),
            rules: dotaoss_proto::MatchRules {
                pregame_ticks: 0,
                shop_range: 0,
                objectives: ObjectiveSet::NONE,
                runes: RuneSet::NONE,
                universal_shop: false,
                ..dotaoss_core::rules_for(MapId(0), dotaoss_proto::RulePreset::SoloMid)
            },
        }
    }

    #[test]
    fn match_start_and_snapshot_weights_include_nested_shop_and_tether_spans() {
        let base_info = empty_match_info();
        let base_start = message_weight(&ServerMsg::MatchStart {
            info: base_info.clone(),
        });
        let mut rich_info = base_info;
        rich_info.shop.push(ShopEntry {
            id: ItemId::BOOTS,
            cost: 500,
            components: vec![ItemId::IRON_BRANCH; 4],
            alternatives: vec![vec![ItemId::MANGO; 3], vec![ItemId::CLARITY; 2]],
            secret_shop: false,
        });
        rich_info.secret_shops.push(ShopZoneView {
            pos: Vec2::ZERO,
            corners: vec![Vec2::ZERO; 4],
        });
        let rich_start = message_weight(&ServerMsg::MatchStart { info: rich_info });
        let expected_nested = size_of::<ShopEntry>()
            + 4 * size_of::<ItemId>()
            + 2 * size_of::<Vec<ItemId>>()
            + 5 * size_of::<ItemId>()
            + size_of::<ShopZoneView>()
            + 4 * size_of::<Vec2>();
        assert_eq!(rich_start - base_start, expected_nested);

        let base_snap = message_weight(&ServerMsg::Snapshot {
            view: WorldView::default(),
        });
        let span = TetherSpan {
            start: Vec2::ZERO,
            end: Vec2::from_ints(100, 0),
            reaches_source: true,
            reaches_head: true,
        };
        let mut rich_view = WorldView::default();
        rich_view.tethers.push(TetherView {
            id: EntityId {
                idx: 1,
                generation: 1,
            },
            inflictor: Inflictor::Item(ItemId::BOOTS),
            viewer: Team::Radiant,
            source: None,
            head: None,
            spans: vec![span; 8],
        });
        let rich_snap = message_weight(&ServerMsg::Snapshot { view: rich_view });
        assert_eq!(
            rich_snap - base_snap,
            size_of::<TetherView>() + 8 * size_of::<TetherSpan>()
        );
    }
}

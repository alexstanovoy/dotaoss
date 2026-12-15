//! Client reconnects, probes and receipts over real TCP, WebSocket and TLS wires.
//! The match clock and traffic shaping are exercised separately with a driven transport.

use std::io;
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use dotaoss_bot::{Outcome, play_seat};
use dotaoss_client::{ClientSession, IssuedOrder, Link, Net, Redial, Transport, join};
use dotaoss_core::fountain_pos;
use dotaoss_proto::{ClientMsg, HeroId, Order, ServerMsg, Target};
use dotaoss_server::game_loop::run;
use dotaoss_server::net::Listeners;

use crate::wire::{self, Wire, endpoint};

const WAIT: Duration = Duration::from_secs(120);
const HERO: HeroId = HeroId::SHADOW_FIEND;

fn listen(wire: Wire) -> (Listeners, SocketAddr) {
    let tcp = TcpListener::bind("127.0.0.1:0").expect("a port");
    let tcp_addr = tcp.local_addr().expect("bound");
    match wire {
        Wire::Tcp => (tcp.into(), tcp_addr),
        #[cfg(feature = "websocket")]
        Wire::Ws | Wire::Wss => {
            use dotaoss_server::net::{Tls, WsListener};
            use std::path::Path;
            let ws = TcpListener::bind("127.0.0.1:0").expect("a port");
            let ws_addr = ws.local_addr().expect("bound");
            let tls = (wire == Wire::Wss).then(|| {
                Tls::from_pem_files(Path::new(wire::CERT), Path::new(wire::KEY))
                    .expect("the test TLS")
            });
            let ws = WsListener::new(ws, tls);
            (Listeners::with_websocket(tcp, ws), ws_addr)
        }
    }
}

over_every_wire!(
    a_dropped_link_reconnects_to_the_same_seat_and_hero,
    a_dropped_threaded_net_reconnects_to_the_same_seat_and_hero,
    probes_and_order_receipts_do_not_wait_for_a_tick,
);

fn serve(wire: Wire, dummy_seat: bool) -> SocketAddr {
    let (listeners, addr) = listen(wire);
    let mut opts = crate::common::server_opts();
    opts.dummy_seat = dummy_seat;
    opts.empty_after = None;
    // Each client controls advancement with its acknowledgements. A withheld ack freezes
    // the world while the test completes a reconnect or exchanges probes and orders.
    opts.ack_timeout_ticks = 1_000_000;
    thread::spawn(move || run(listeners, opts));
    addr
}

fn attack_move(session: &ClientSession) -> Option<IssuedOrder> {
    let enemy = fountain_pos(session.map(), session.enemy());
    Some(IssuedOrder::hero(Order::Attack {
        target: Target::Pos(enemy),
    }))
}

/// Relays the real bytes in both directions. During the first connection, shutting down
/// the two reading halves unblocks the pumps so the zero linger closes both ends with RST.
fn relay(client: TcpStream, upstream: TcpStream, cut: Option<Receiver<()>>) {
    for stream in [&client, &upstream] {
        stream.set_nodelay(true).unwrap();
    }
    thread::scope(|scope| {
        for (from, to) in [(&client, &upstream), (&upstream, &client)] {
            let reset = cut.is_some();
            scope.spawn(move || {
                let (mut from, mut to) = (from, to);
                if let Err(err) = io::copy(&mut from, &mut to)
                    && !matches!(
                        err.kind(),
                        io::ErrorKind::ConnectionReset
                            | io::ErrorKind::BrokenPipe
                            | io::ErrorKind::NotConnected
                            | io::ErrorKind::UnexpectedEof
                    )
                {
                    eprintln!("bad_links proxy copy ended: {err}");
                }
                if !reset
                    && let Err(err) = to.shutdown(Shutdown::Write)
                    && !matches!(
                        err.kind(),
                        io::ErrorKind::NotConnected
                            | io::ErrorKind::BrokenPipe
                            | io::ErrorKind::ConnectionReset
                    )
                {
                    eprintln!("bad_links proxy shutdown failed: {err}");
                }
            });
        }
        if let Some(cut) = cut {
            cut.recv_timeout(WAIT)
                .expect("both clients reached the cut tick");
            for stream in [&client, &upstream] {
                socket2::SockRef::from(stream)
                    .set_linger(Some(Duration::ZERO))
                    .unwrap();
                stream.shutdown(Shutdown::Read).unwrap();
            }
        }
    });
}

fn reconnect(
    wire: Wire,
    mut transport: impl Transport,
    cut: mpsc::Sender<()>,
    rejoined: mpsc::Sender<()>,
) -> Outcome {
    let seated = join(&mut transport, "returning", HERO, None).expect("a seat");
    let mut transport = Rejoining {
        transport,
        rejoined: Some(rejoined),
    };
    let mut cut = Some(cut);
    let mut last = 0;
    let outcome = play_seat(&mut transport, seated, &mut (), |session| {
        let tick = session.current().unwrap().tick;
        assert!(tick > last);
        last = tick;
        assert_eq!(session.slot(), Some(seated.slot));
        assert_eq!(session.own_player().unwrap().hero, HERO);
        if tick >= 1500
            && let Some(cut) = cut.take()
        {
            cut.send(()).unwrap();
        }
        attack_move(session)
    })
    .unwrap_or_else(|error| panic!("{wire:?} after tick {last}: {error:?}"));
    assert!(last > 1600, "the rejoined client played on");
    assert_eq!(outcome.slot, seated.slot);
    outcome
}

fn reset_match(wire: Wire, threaded: bool) {
    // A broken fixture can keep a lockstep match alive on pings forever. Give the test
    // a watchdog independently of the I/O guards on individual frames.
    let (finished, done) = mpsc::channel();
    let worker = thread::spawn(move || {
        play_through_reset(wire, threaded);
        #[expect(
            clippy::let_underscore_must_use,
            reason = "watchdog receiver may already have timed out"
        )]
        let _ = finished.send(());
    });
    assert_ne!(
        done.recv_timeout(Duration::from_secs(300)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    worker.join().unwrap();
}

fn play_through_reset(wire: Wire, threaded: bool) {
    let server = serve(wire, false);
    let relay_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = endpoint(wire, &relay_listener.local_addr().unwrap().to_string());
    let (cut_at, cut) = mpsc::channel();
    let (old_left, connect_again) = mpsc::channel();
    let (new_joined, play_on) = mpsc::channel();
    let line = thread::spawn(move || {
        let (client, _) = relay_listener.accept().unwrap();
        relay(client, TcpStream::connect(server).unwrap(), Some(cut));
        // The second dial may reach the listen queue. Do not forward its Hello until
        // the real server reported the old connection gone to the steady client.
        connect_again
            .recv_timeout(WAIT)
            .expect("the old connection was released");
        let (client, _) = relay_listener.accept().unwrap();
        drop(relay_listener);
        relay(client, TcpStream::connect(server).unwrap(), None);
    });
    let returning = thread::spawn(move || {
        if threaded {
            reconnect(
                wire,
                Net::open_with_timeout(address, Redial::DEFAULT, WAIT).unwrap(),
                cut_at,
                new_joined,
            )
        } else {
            reconnect(wire, Link::open(address, WAIT).unwrap(), cut_at, new_joined)
        }
    });
    let mut steady = Link::open(endpoint(wire, &server.to_string()), WAIT).unwrap();
    let seated = join(&mut steady, "steady", HERO, None).unwrap();
    let mut steady = WatchingLink {
        link: steady,
        departure: Some((old_left, play_on)),
    };
    let outcome = play_seat(&mut steady, seated, &mut (), |s| attack_move(s)).unwrap();
    assert!(steady.departure.is_none());
    assert_eq!(returning.join().unwrap().winner, outcome.winner);
    line.join().unwrap();
}

struct WatchingLink {
    link: Link,
    departure: Option<(mpsc::Sender<()>, Receiver<()>)>,
}

impl Transport for WatchingLink {
    fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
        let msg = self.link.recv()?;
        if matches!(msg, Some(ServerMsg::ParticipantLeft { .. })) {
            let (left, rejoined) = self.departure.take().expect("one departure");
            left.send(()).unwrap();
            // Rejoin is acknowledged by the server without the simulation advancing.
            // Keep the steady bot from finishing the game while the other client dials.
            rejoined
                .recv_timeout(WAIT)
                .expect("the replacement was welcomed");
        }
        Ok(msg)
    }

    fn send(&mut self, msg: &ClientMsg) -> io::Result<()> {
        self.link.send(msg)
    }
}

struct Rejoining<T> {
    transport: T,
    rejoined: Option<mpsc::Sender<()>>,
}

impl<T: Transport> Transport for Rejoining<T> {
    fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
        let msg = self.transport.recv()?;
        if matches!(msg, Some(ServerMsg::Welcome { .. }))
            && let Some(rejoined) = self.rejoined.take()
        {
            rejoined.send(()).unwrap();
        }
        Ok(msg)
    }

    fn send(&mut self, msg: &ClientMsg) -> io::Result<()> {
        self.transport.send(msg)
    }
}

fn a_dropped_link_reconnects_to_the_same_seat_and_hero(wire: Wire) {
    reset_match(wire, false);
}

fn a_dropped_threaded_net_reconnects_to_the_same_seat_and_hero(wire: Wire) {
    reset_match(wire, true);
}

fn probes_and_order_receipts_do_not_wait_for_a_tick(wire: Wire) {
    let server = serve(wire, true);
    let mut link = Link::open(endpoint(wire, &server.to_string()), WAIT).unwrap();
    join(&mut link, "timed", HERO, None).unwrap();
    let latest = loop {
        if let ServerMsg::Snapshot { view } = link.recv().unwrap().unwrap() {
            break view.tick;
        }
    };
    assert_eq!(latest, 1);
    for seq in 1..=4 {
        link.send(&ClientMsg::Probe { id: seq }).unwrap();
        link.send(&ClientMsg::Order {
            seq,
            unit: None,
            order: Order::Move {
                target: Target::None,
            },
            seen: Some(latest),
            queue: false,
        })
        .unwrap();
        let (mut echoed, mut received) = (false, false);
        while !(echoed && received) {
            match link.recv().unwrap().unwrap() {
                ServerMsg::Snapshot { .. } => {
                    panic!("the match advanced without an acknowledgement")
                }
                ServerMsg::Echo { id } => {
                    assert_eq!(id, seq);
                    echoed = true;
                }
                ServerMsg::OrderReceived {
                    seq: order, tick, ..
                } => {
                    assert_eq!(order, seq);
                    assert_eq!(tick, latest + 1);
                    received = true;
                }
                _ => {}
            }
        }
    }
    link.send(&ClientMsg::LeaveGame).unwrap();
}

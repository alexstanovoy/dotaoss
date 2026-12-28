//! Three fast tick-5 loopback socket smokes (`Tcp`, `Ws`, `Wss`):
//! 1. Reconnect at tick 5 across a real RST cut using server-minted `Welcome.rejoin`,
//! 2. Half-open idle detection releasing a silent seat over a real OS socket,
//! 3. Malformed undecodable bytes dropping only the offending peer while healthy peers continue.
//!
//! Full deterministic bad-network matrix (all 8 fault modes) runs in `dotaoss_testkit::host_faults`.

use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use dotaoss_client_sdk::{Link, Redial, Transport, join};
use dotaoss_proto::{
    ClientMsg, FrameReader, HeroId, MAX_CLIENT_PAYLOAD_LEN, PREAMBLE_LEN, Role, ServerMsg, SlotId,
    WIRE_PREAMBLE_MAGIC, check_preamble, encode_frame_to_vec, encode_preamble,
};
use dotaoss_server::game_loop::run;
use dotaoss_server::net::{HeldTime, Listeners};

use crate::wire::{self, Wire, dial, endpoint};

const WAIT: Duration = crate::common::IO_GUARD;
/// The server pings a silent peer this often over TCP, and over a WebSocket with [`IDLE`].
const PING: Duration = Duration::from_secs(1);
/// Three pings: a peer that answers late, on a busy machine, still answers in time.
const IDLE: Duration = Duration::from_secs(3);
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

over_every_wire!(socket_smoke);

fn socket_smoke(wire: Wire) {
    reconnect_at_tick_five(wire);
    half_open_idle_releases_seat(wire);
    malformed_bytes_drop_offender_alone(wire);
}

/// 1. Cut returning peer's real loopback socket with RST at tick 5; verify `Link` redials
///    over `wire` with server-minted `Welcome.rejoin` and both bots reach tick 7 cleanly.
fn reconnect_at_tick_five(wire: Wire) {
    let (listeners, server_addr) = listen(wire);
    let mut opts = crate::common::server_opts();
    opts.empty_after = Some(Duration::ZERO);
    opts.ack_timeout_ticks = 1_000_000;
    let server = thread::spawn(move || run(listeners, opts));

    let relay_listener = TcpListener::bind("127.0.0.1:0").expect("relay port");
    let relay_ep = endpoint(
        wire,
        &relay_listener.local_addr().expect("addr").to_string(),
    );
    let (cut_tx, cut_rx) = mpsc::channel();
    let (left_tx, left_rx) = mpsc::channel();
    let (rejoined_tx, rejoined_rx) = mpsc::channel();

    let relay_thread = thread::spawn(move || {
        let (client, _) = relay_listener.accept().expect("first accept");
        relay_rst(
            client,
            TcpStream::connect(server_addr).expect("up1"),
            Some(cut_rx),
        );
        left_rx.recv_timeout(WAIT).expect("old connection released");
        let (client2, _) = relay_listener.accept().expect("second accept");
        drop(relay_listener);
        relay_rst(client2, TcpStream::connect(server_addr).expect("up2"), None);
    });

    let returning = thread::spawn(move || {
        let mut link = Link::open(relay_ep, WAIT).expect("open returning");
        let seated = join(&mut link, "returning", HERO, None).expect("join returning");
        let mut cut = Some(cut_tx);
        let mut rejoined = Some(rejoined_tx);
        let mut tick = 0u32;
        while tick < 7 {
            let msg = link.recv().expect("recv").expect("open");
            match msg {
                ServerMsg::Welcome { slot, .. } => {
                    assert_eq!(slot, Some(seated.slot));
                    if let Some(tx) = rejoined.take() {
                        tx.send(()).expect("notify rejoined");
                    }
                }
                ServerMsg::Tick(rec) => {
                    let next = rec.tick.index();
                    assert!(next > tick);
                    tick = next;
                    if tick == 5
                        && let Some(tx) = cut.take()
                    {
                        tx.send(()).expect("trigger rst at tick 5");
                        continue;
                    }
                    drop(link.send(&ClientMsg::Ack { tick: rec.tick }));
                }
                _ => {}
            }
        }
        drop(link.send(&ClientMsg::Match(dotaoss_proto::MatchAction::Leave)));
        assert!(cut.is_none(), "RST happened at tick 5");
        assert!(rejoined.is_none(), "client reconnected over {wire:?}");
    });

    let mut steady = Link::open(endpoint(wire, &server_addr.to_string()), WAIT)
        .expect("open steady")
        .with_redial(Redial::OFF);
    let _ = join(&mut steady, "steady", HERO, None).expect("join steady");
    let mut left_tx = Some(left_tx);
    let mut rejoined_rx = Some(rejoined_rx);
    loop {
        match steady.recv().expect("steady recv") {
            Some(ServerMsg::ParticipantLeft { slot: Some(_), .. }) => {
                if let Some(tx) = left_tx.take() {
                    tx.send(()).expect("notify departure");
                }
                if let Some(rx) = rejoined_rx.take() {
                    rx.recv_timeout(WAIT).expect("returning re-welcomed");
                }
            }
            Some(ServerMsg::Tick(rec)) => {
                steady
                    .send(&ClientMsg::Ack { tick: rec.tick })
                    .expect("ack");
            }
            Some(ServerMsg::MatchOver { .. }) | None => break,
            Some(_) => {}
        }
    }
    returning.join().expect("returning bot");
    relay_thread.join().expect("relay");
    assert!(server.join().expect("server thread").is_ok());
}

/// A line in front of the server that tells the test about everything its client sends.
struct Line {
    address: SocketAddr,
    /// Whether what the client sends is lost from now on, with both connections left open.
    dead: Arc<AtomicBool>,
    /// Told of everything once the server's side of the line has it.
    answers: Receiver<()>,
}

impl Line {
    fn to(server: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = listener.local_addr().expect("bound");
        let dead = Arc::new(AtomicBool::new(false));
        let lost = Arc::clone(&dead);
        let (sent, answers) = mpsc::channel();
        thread::spawn(move || {
            let (mut client, _) = listener.accept().expect("the client");
            let mut upstream = TcpStream::connect(server).expect("the server");
            for stream in [&client, &upstream] {
                stream.set_nodelay(true).expect("nodelay");
            }
            let mut client_down = client.try_clone().expect("another handle");
            let mut upstream_down = upstream.try_clone().expect("another handle");
            thread::spawn(move || {
                drop(io::copy(&mut upstream_down, &mut client_down));
                drop(client_down.shutdown(Shutdown::Write));
            });
            let mut buf = [0u8; 4096];
            while let Ok(n @ 1..) = client.read(&mut buf) {
                if lost.load(Ordering::Acquire) {
                    continue;
                }
                if upstream.write_all(&buf[..n]).is_err() || sent.send(()).is_err() {
                    break;
                }
            }
            drop(upstream.shutdown(Shutdown::Write));
        });
        Self {
            address,
            dead,
            answers,
        }
    }
}

/// Moves the server's time on by one ping, and waits until each peer has answered since or is gone. One that is not
/// waited for could be starved of its turn until the server gives up on it.
fn ping(time: &HeldTime, answers: &[&Receiver<()>]) {
    for answers in answers {
        while answers.try_recv().is_ok() {}
    }
    time.advance(PING);
    for answers in answers {
        if let Err(RecvTimeoutError::Timeout) = answers.recv_timeout(WAIT) {
            panic!("a peer never answered its ping");
        }
    }
}

fn relay_rst(client: TcpStream, upstream: TcpStream, cut: Option<Receiver<()>>) {
    for stream in [&client, &upstream] {
        stream.set_nodelay(true).expect("nodelay");
    }
    thread::scope(|scope| {
        for (from, to) in [(&client, &upstream), (&upstream, &client)] {
            let reset = cut.is_some();
            scope.spawn(move || {
                let (mut from, mut to) = (from, to);
                drop(io::copy(&mut from, &mut to));
                if !reset {
                    drop(to.shutdown(Shutdown::Write));
                }
            });
        }
        if let Some(cut) = cut {
            cut.recv_timeout(WAIT).expect("cut signal");
            for stream in [&client, &upstream] {
                drop(socket2::SockRef::from(stream).set_linger(Some(Duration::ZERO)));
                drop(stream.shutdown(Shutdown::Read));
            }
        }
    });
}

fn raw_dial_and_greet(wire: Wire, addr: &str, name: &str) -> (TcpStream, Option<SlotId>) {
    let dialed = dial(wire, addr);
    let mut stream = TcpStream::connect(&dialed).expect("dial");
    stream.set_read_timeout(Some(WAIT)).expect("timeout");
    stream
        .write_all(&encode_preamble(
            WIRE_PREAMBLE_MAGIC,
            dotaoss_core::BUILD_ID,
        ))
        .expect("preamble");
    let hello = encode_frame_to_vec(&ClientMsg::hello(Role::Bot, name, None)).expect("encode");
    stream.write_all(&hello).expect("hello");

    let mut srv_preamble = [0u8; PREAMBLE_LEN];
    stream.read_exact(&mut srv_preamble).expect("srv preamble");
    check_preamble(&srv_preamble, WIRE_PREAMBLE_MAGIC, dotaoss_core::BUILD_ID)
        .expect("valid preamble");

    let mut reader = FrameReader::new();
    let mut buf = [0u8; 4096];
    loop {
        while let Some(msg) = reader.next_message::<ServerMsg>().expect("decode") {
            if let ServerMsg::Welcome { slot, .. } = msg {
                return (stream, slot);
            }
        }
        let n = stream.read(&mut buf).expect("read");
        assert!(n > 0, "server hung up before Welcome");
        reader.push(&buf[..n]).expect("push");
    }
}

/// 2. Real half-open black hole over `wire` (the line stops forwarding client->server after Welcome,
///    so neither TCP Pongs nor WebSocket control Pongs reach the server): a healthy quiet peer
///    survives two idle timeouts via automatic pings while the black-holed peer is evicted and
///    its seat is reclaimed by a fresh client.
fn half_open_idle_releases_seat(wire: Wire) {
    let (listeners, addr) = listen(wire);
    let time = HeldTime::start().expect("runtime");
    let mut opts = crate::common::server_opts();
    opts.players = 2;
    opts.idle_timeout = Some(IDLE);
    let _server = thread::spawn({
        let listeners = listeners.held_by(&time);
        move || run(listeners, opts)
    });

    let healthy_line = Line::to(addr);
    let mut healthy = Link::open(endpoint(wire, &healthy_line.address.to_string()), WAIT)
        .expect("connect healthy")
        .with_redial(Redial::OFF);
    let healthy_lobby =
        dotaoss_client_sdk::greet(&mut healthy, Role::Bot, "healthy", None).expect("greet healthy");
    assert_eq!(healthy_lobby.slot, Some(SlotId::of::<0>()));
    // Pump `healthy.recv()` on a background thread so Link automatically answers TCP/WS pings, until
    // the lobby shows it who took the seat of the silent peer.
    let healthy_ep_alive = thread::spawn(move || {
        loop {
            match healthy.recv() {
                Ok(Some(ServerMsg::LobbyState { slots, .. })) if slots[1].name == "fresh" => break,
                Ok(Some(_)) => {}
                other => return Err(format!("healthy peer dropped unexpectedly: {other:?}")),
            }
        }
        healthy
            .send(&ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(
                true,
            )))
            .map_err(|err| format!("healthy send failed: {err}"))
    });

    let silent_line = Line::to(addr);
    let mut silent = Link::open(endpoint(wire, &silent_line.address.to_string()), WAIT)
        .expect("connect silent")
        .with_redial(Redial::OFF);
    let lobby = dotaoss_client_sdk::greet(&mut silent, Role::Bot, "silent", None).expect("greet");
    assert_eq!(lobby.slot, Some(SlotId::of::<1>()));
    silent_line.dead.store(true, Ordering::Release);

    let frozen = time.now();
    while time.now() < frozen + 2 * IDLE {
        ping(&time, &[&healthy_line.answers]);
    }
    // Server closes the half-open peer on idle timeout (EOF or Close frame).
    while let Ok(Some(_)) = silent.recv() {}
    drop(silent);

    // Seat 1 is released and claimable, while healthy peer still holds seat 0!
    let mut fresh = Link::open(endpoint(wire, &addr.to_string()), WAIT)
        .expect("connect fresh")
        .with_redial(Redial::OFF);
    let fresh_lobby =
        dotaoss_client_sdk::greet(&mut fresh, Role::Bot, "fresh", None).expect("reclaim");
    assert_eq!(
        fresh_lobby.slot,
        Some(SlotId::of::<1>()),
        "half-open idle timeout released seat 1 while healthy held seat 0 over {wire:?}"
    );
    // The lobby tells of a change at most every 50 ms.
    time.advance(PING);
    healthy_ep_alive
        .join()
        .expect("healthy thread")
        .expect("healthy peer survived idle timeout");
}

/// 3. Malformed undecodable frame and oversized frame/message drop only the offending socket
///    while the healthy peer continues undisturbed over TCP, WS, and WSS.
fn malformed_bytes_drop_offender_alone(wire: Wire) {
    let (listeners, addr) = listen(wire);
    let mut opts = crate::common::server_opts();
    opts.players = 2;
    opts.idle_timeout = None;
    let _server = thread::spawn(move || run(listeners, opts));
    let addr_str = addr.to_string();

    let (mut healthy, s0) = raw_dial_and_greet(wire, &addr_str, "healthy");
    assert_eq!(s0, Some(SlotId::of::<0>()));
    let (mut bad, s1) = raw_dial_and_greet(wire, &addr_str, "bad");
    assert_eq!(s1, Some(SlotId::of::<1>()));

    // 3a. Malformed undecodable payload drops only the offender.
    let payload = [0xFFu8, 0xFF, 0xFF, 0xFF, 0x0F];
    let mut frame = (payload.len() as u32).to_le_bytes().to_vec();
    frame.extend_from_slice(&payload);
    bad.write_all(&frame).expect("send malformed");
    let mut sink = Vec::new();
    drop(bad.read_to_end(&mut sink));

    // 3b. Oversized client frame (exceeds MAX_CLIENT_PAYLOAD_LEN on TCP and WS/WSS message cap)
    //     drops only the offender before allocating / admitting, and frees seat 1 again.
    let (mut oversize, reclaimed) = raw_dial_and_greet(wire, &addr_str, "oversize");
    assert_eq!(reclaimed, Some(SlotId::of::<1>()));
    let oversize_len = (MAX_CLIENT_PAYLOAD_LEN + 1) as u32;
    let mut big = Vec::with_capacity(4 + oversize_len as usize);
    big.extend_from_slice(&oversize_len.to_le_bytes());
    big.resize(4 + oversize_len as usize, 0u8);
    drop(oversize.write_all(&big));
    sink.clear();
    drop(oversize.read_to_end(&mut sink));

    // Seat 1 is free for a clean newcomer and healthy peer on seat 0 stays open.
    let (_fresh, reclaimed2) = raw_dial_and_greet(wire, &addr_str, "fresh");
    assert_eq!(reclaimed2, Some(SlotId::of::<1>()));
    let ready = encode_frame_to_vec(&ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(
        true,
    )))
    .expect("ready");
    healthy.write_all(&ready).expect("healthy peer still open");
}

/// Plays a seat that keeps up and never redials until the match ends, telling `evicted` once the
/// other seat has left.
fn play_steadily(address: SocketAddr, name: &str, evicted: mpsc::Sender<()>) {
    let mut link = Link::open(endpoint(Wire::Tcp, &address.to_string()), WAIT)
        .expect("open steady")
        .with_redial(Redial::OFF);
    let _ = join(&mut link, name, HERO, None).expect("join steady");
    let mut evicted = Some(evicted);
    loop {
        match link.recv().expect("steady recv") {
            Some(ServerMsg::ParticipantLeft { slot: Some(_), .. }) => {
                if let Some(evicted) = evicted.take() {
                    evicted.send(()).expect("the test waits");
                }
            }
            Some(ServerMsg::Tick(rec)) => {
                let ack = ClientMsg::Ack { tick: rec.tick };
                link.send(&ack).expect("ack steady");
            }
            Some(ServerMsg::MatchOver { .. }) | None => break,
            Some(_) => {}
        }
    }
}

/// What a seat that goes silent in the middle of a match tells the test, and what it waits for.
struct Quiet {
    /// Acknowledged the first tick; from here on it neither reads nor sends.
    silent: mpsc::Sender<()>,
    evicted: Receiver<()>,
    /// Has its seat back, and told of everything it sends from then on.
    answers: mpsc::Sender<()>,
    /// Leaves the match for good.
    leave: Receiver<()>,
}

/// Plays a seat that stays silent past the server's idle timeout while its kernel and socket remain
/// up. The server's `abort()` must send RST (never FIN ahead of RST), so that `Link::recv` redials by
/// itself with its `Welcome.rejoin` key and has its seat back.
fn play_with_a_silence(address: SocketAddr, name: &str, cues: Quiet) {
    let mut link = Link::open(endpoint(Wire::Tcp, &address.to_string()), WAIT)
        .expect("open quiet")
        .with_redial(Redial::DEFAULT);
    let seated = join(&mut link, name, HERO, None).expect("join quiet");
    // The match has started by tick 1, so the seat's identity persists across the disconnect. The echo
    // proves that the server has read all of this by now: its idle timeout runs from here.
    loop {
        match link.recv().expect("recv initial").expect("open") {
            ServerMsg::Tick(rec) => {
                link.send(&ClientMsg::Ack { tick: rec.tick }).expect("ack");
                link.send(&ClientMsg::Probe { id: 1 }).expect("probe");
            }
            ServerMsg::Echo { id: 1 } => break,
            _ => {}
        }
    }
    cues.silent.send(()).expect("the test waits");
    cues.evicted
        .recv_timeout(WAIT)
        .expect("server evicted quiet seat on idle timeout");
    let mut rewelcomed = false;
    loop {
        match link
            .recv()
            .expect("Link with Redial::DEFAULT must recover after TCP abort")
            .expect("TCP abort must reset, never clean-EOF the Link")
        {
            ServerMsg::Welcome { slot, .. } => {
                assert_eq!(slot, Some(seated.slot));
                rewelcomed = true;
                let _gone = cues.answers.send(());
            }
            ServerMsg::Tick(rec) if rewelcomed => {
                link.send(&ClientMsg::Ack { tick: rec.tick }).expect("ack");
                let _gone = cues.answers.send(());
                if cues.leave.try_recv().is_ok() {
                    drop(link.send(&ClientMsg::Match(dotaoss_proto::MatchAction::Leave)));
                    break;
                }
            }
            _ => {}
        }
    }
}

#[test]
fn tcp_idle_timeout_abort_lets_redial_client_reclaim_seat() {
    let (listeners, server_addr) = listen(Wire::Tcp);
    let time = HeldTime::start().expect("runtime");
    let mut opts = crate::common::server_opts();
    opts.idle_timeout = Some(IDLE);
    opts.empty_after = Some(Duration::ZERO);
    opts.ack_timeout_ticks = 1_000_000;
    let server = thread::spawn({
        let listeners = listeners.held_by(&time);
        move || run(listeners, opts)
    });

    let (silent, went_silent) = mpsc::channel();
    let (evicted_tx, evicted) = mpsc::channel();
    let (answers, back) = mpsc::channel();
    let (leave_tx, leave) = mpsc::channel();
    let cues = Quiet {
        silent,
        evicted,
        answers,
        leave,
    };
    let quiet = thread::spawn(move || play_with_a_silence(server_addr, "quiet", cues));
    let line = Line::to(server_addr);
    let steady_addr = line.address;
    let steady = thread::spawn(move || play_steadily(steady_addr, "steady", evicted_tx));

    went_silent.recv_timeout(WAIT).expect("the match began");
    let since = time.now();
    while time.now() < since + IDLE {
        ping(&time, &[&line.answers]);
    }
    back.recv_timeout(WAIT)
        .expect("quiet peer reclaimed seat after TCP abort");
    leave_tx.send(()).expect("quiet plays on");
    quiet.join().expect("quiet thread");
    steady.join().expect("steady thread");
    assert!(server.join().expect("server thread").is_ok());
}

/// Concurrent real-socket TCP + WebSocket bad-network stress test over the unified single-thread
/// `tokio` server driver exercising simultaneously:
/// 1. Healthy playing TCP seat (`Link` + `Redial::OFF`),
/// 2. Idle TCP seat with `Redial::DEFAULT` recovering after TCP `abort()`,
/// 3. Slow-but-steady TCP spectator surviving past `idle_timeout` via progress reset,
/// 4. Backlogged WebSocket spectator keeping its seat via control `Ping` heartbeats,
/// 5. Refused-hello 4-byte-frame flooder cut off cleanly after 64 KiB drain cap,
/// 6. `dotaoss_client_sdk::AsyncLink` spectator enabling `ClientMsg::Compress(Codec::Deflate)`.
#[cfg(feature = "websocket")]
#[test]
fn multi_client_tcp_ws_bad_network_stress() {
    use dotaoss_server::net::WsListener;
    use dotaoss_server::spectators::Spectators;

    let tcp_listener = TcpListener::bind("127.0.0.1:0").expect("tcp port");
    let tcp_addr = tcp_listener.local_addr().expect("tcp addr");
    let ws_listener = TcpListener::bind("127.0.0.1:0").expect("ws port");
    let ws_addr = ws_listener.local_addr().expect("ws addr");
    let time = HeldTime::start().expect("runtime");
    let listeners =
        Listeners::with_websocket(tcp_listener, WsListener::new(ws_listener, None)).held_by(&time);

    let mut opts = crate::common::server_opts();
    opts.players = 2;
    opts.spectators = Spectators::Open;
    opts.idle_timeout = Some(IDLE);
    opts.empty_after = Some(Duration::ZERO);
    opts.ack_timeout_ticks = 1_000_000;
    let server = thread::spawn(move || run(listeners, opts));

    let (silent, went_silent) = mpsc::channel();
    let (evicted_tx, evicted) = mpsc::channel();
    let (answers, back) = mpsc::channel();
    let (leave_tx, leave) = mpsc::channel();
    let cues = Quiet {
        silent,
        evicted,
        answers,
        leave,
    };
    let quiet_seat = thread::spawn(move || play_with_a_silence(tcp_addr, "stress-quiet", cues));
    let steady_line = Line::to(tcp_addr);
    let steady_addr = steady_line.address;
    let steady_seat =
        thread::spawn(move || play_steadily(steady_addr, "stress-steady", evicted_tx));
    went_silent
        .recv_timeout(WAIT)
        .expect("match reached live tick 1");

    let async_line = Line::to(tcp_addr);
    let async_addr = async_line.address;
    let (async_ready_tx, async_ready) = mpsc::channel();
    let async_peer = thread::spawn(move || spectate_compressed(async_addr, async_ready_tx));
    let mut backlogged = BackloggedSpectator::join(ws_addr);
    let mut slow = SlowSpectator::join(tcp_addr);
    // No time passes here, so the server cannot be waiting for the refused peer's linger to run out.
    flood_after_a_refusal(tcp_addr);
    async_ready
        .recv_timeout(WAIT)
        .expect("async spectator greeted and enabled compression");

    // The match waits for the silent seat until its idle timeout.
    let since = time.now();
    while time.now() < since + IDLE {
        ping(&time, &[&steady_line.answers, &async_line.answers]);
        backlogged.answer_heartbeat();
        slow.read_a_little();
    }
    back.recv_timeout(WAIT)
        .expect("idle TCP peer reclaimed its seat via Redial::DEFAULT");
    // Now it runs as fast as both seats acknowledge. Nobody reads for the two raw spectators but
    // here, so the server has more for them than they take.
    while time.now() < since + 2 * IDLE || slow.read <= 16 * 1024 || backlogged.frames < 15 {
        assert!(
            time.now() < since + 100 * PING,
            "the spectators see no match"
        );
        ping(&time, &[&steady_line.answers, &async_line.answers, &back]);
        backlogged.answer_heartbeat();
        slow.read_a_little();
    }
    async_peer.join().expect("async peer joined");
    // The end of the match waits for what each connection still has to send, and no time passes.
    drop((backlogged, slow));
    leave_tx.send(()).expect("quiet plays on");
    quiet_seat.join().expect("quiet seat joined");
    steady_seat.join().expect("steady seat joined");
    assert!(server.join().expect("server thread").is_ok());
}

/// Spectates over a [`dotaoss_client_sdk::AsyncLink`] with deflate compression for ten ticks.
#[cfg(feature = "websocket")]
fn spectate_compressed(address: SocketAddr, ready: mpsc::Sender<()>) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .expect("async client rt");
    rt.block_on(async move {
        let mut link = dotaoss_client_sdk::AsyncLink::connect(&address.to_string(), WAIT)
            .await
            .expect("AsyncLink connect");
        let lobby = link
            .greet(Role::Spectator, "stress-async-spec", None)
            .await
            .expect("AsyncLink greet");
        assert_eq!(lobby.slot, None);
        // Confirm the server has processed Hello and Greet's Deflate request before held time advances.
        link.send(&ClientMsg::Probe { id: 1 })
            .await
            .expect("send probe");
        let mut spectate_ticks = 0u32;
        loop {
            match link.recv().await.expect("AsyncLink recv") {
                Some(ServerMsg::Echo { id: 1 }) => break,
                Some(ServerMsg::Spectate(_)) => spectate_ticks += 1,
                Some(ServerMsg::Compressed(_)) => {
                    panic!("AsyncLink must unpack ServerMsg::Compressed transparently")
                }
                Some(_) => {}
                None => panic!("AsyncLink closed before Probe Echo"),
            }
        }
        ready
            .send(())
            .expect("notify test that async spectator is ready");
        while spectate_ticks < 10 {
            match link.recv().await.expect("AsyncLink recv") {
                Some(ServerMsg::Spectate(_)) => spectate_ticks += 1,
                Some(ServerMsg::Compressed(_)) => {
                    panic!("AsyncLink must unpack ServerMsg::Compressed transparently")
                }
                Some(_) => {}
                None => panic!("AsyncLink closed before 10 compressed spectate ticks"),
            }
        }
        link.shutdown().await.expect("AsyncLink shutdown");
    });
}

/// Connects with a small receive buffer, which the server soon fills.
#[cfg(feature = "websocket")]
fn narrow_connection(address: SocketAddr) -> TcpStream {
    let socket = TcpStream::connect(address).expect("connect");
    drop(socket2::SockRef::from(&socket).set_recv_buffer_size(64 * 1024));
    socket.set_read_timeout(Some(WAIT)).expect("read timeout");
    socket.set_write_timeout(Some(WAIT)).expect("write timeout");
    socket
}

#[cfg(feature = "websocket")]
fn preamble_and_hello(role: Role, name: &str) -> [Vec<u8>; 2] {
    [
        encode_preamble(WIRE_PREAMBLE_MAGIC, dotaoss_core::BUILD_ID).to_vec(),
        encode_frame_to_vec(&ClientMsg::hello(role, name, None)).expect("hello"),
    ]
}

/// A WebSocket spectator that reads only as far as the next heartbeat.
#[cfg(feature = "websocket")]
struct BackloggedSpectator {
    ws: tokio_tungstenite::tungstenite::WebSocket<TcpStream>,
    frames: usize,
}

#[cfg(feature = "websocket")]
impl BackloggedSpectator {
    fn join(address: SocketAddr) -> Self {
        use tokio_tungstenite::tungstenite::{Message, client};

        let url = format!("ws://{address}");
        let (mut ws, _) = client(url, narrow_connection(address)).expect("ws upgrade");
        for greeting in preamble_and_hello(Role::Spectator, "stress-ws-spec") {
            ws.send(Message::Binary(greeting.into())).expect("ws hello");
        }
        // The server counts its heartbeats from its first message on.
        ws.read().expect("the server's preamble");
        Self { ws, frames: 0 }
    }

    fn answer_heartbeat(&mut self) {
        use tokio_tungstenite::tungstenite::Message;

        while !matches!(
            self.ws.read().expect("backlogged WS spectator stays"),
            Message::Ping(_)
        ) {
            self.frames += 1;
        }
        self.ws.flush().expect("the automatic WebSocket reply");
    }
}

/// A TCP spectator that reads far less than the server has for it, and answers what it reads.
#[cfg(feature = "websocket")]
struct SlowSpectator {
    socket: TcpStream,
    read: usize,
}

#[cfg(feature = "websocket")]
impl SlowSpectator {
    fn join(address: SocketAddr) -> Self {
        let mut socket = narrow_connection(address);
        for greeting in preamble_and_hello(Role::Spectator, "stress-slow-tcp") {
            socket.write_all(&greeting).expect("hello");
        }
        Self { socket, read: 0 }
    }

    /// Takes no more than its receive buffer holds, but so much that the server gets to write on.
    fn read_a_little(&mut self) {
        let mut buf = [0u8; 64 * 1024];
        let n = self
            .socket
            .read(&mut buf)
            .expect("slow-but-steady TCP spectator must survive past idle_timeout");
        assert!(n > 0, "slow-but-steady TCP spectator unexpectedly closed");
        self.read += n;
        let pong = encode_frame_to_vec(&ClientMsg::Pong).expect("pong");
        self.socket.write_all(&pong).expect("still connected");
    }
}

/// Asks a full match for a seat, and once refused sends empty frames for as long as the server takes them.
#[cfg(feature = "websocket")]
fn flood_after_a_refusal(address: SocketAddr) {
    let mut socket = narrow_connection(address);
    for greeting in preamble_and_hello(Role::Bot, "stress-flooder") {
        socket.write_all(&greeting).expect("hello");
    }
    let mut answer = Vec::new();
    socket
        .read_to_end(&mut answer)
        .expect("the server hangs up");
    let mut frames = FrameReader::new();
    frames.push(&answer[PREAMBLE_LEN..]).expect("room");
    let refused = std::iter::from_fn(|| frames.next_message::<ServerMsg>().expect("a frame"))
        .any(|message| matches!(message, ServerMsg::Refused { .. }));
    assert!(refused, "both seats are taken");

    // It is read on for a while, up to 64 KiB. This is 16 MiB: far more than the sockets' buffers hold.
    let flood = [0u8; 4096];
    let cut_off = (0..4096).find_map(|_| socket.write_all(&flood).err());
    let error = cut_off.expect("a refused flooder is read on past its drain cap");
    assert!(
        !matches!(
            error.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
        ),
        "the server neither reads a refused flooder nor cuts it off"
    );
}

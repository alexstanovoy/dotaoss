//! Three fast tick-5 loopback socket smokes (`Tcp`, `Ws`, `Wss`):
//! 1. Reconnect at tick 5 across a real RST cut using server-minted `Welcome.rejoin`,
//! 2. Half-open idle detection releasing a silent seat over a real OS socket,
//! 3. Malformed undecodable bytes dropping only the offending peer while healthy peers continue.
//!
//! Full deterministic bad-network matrix (all 8 fault modes) runs in `dotaoss_testkit::host_faults`.

use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use dotaoss_client::{Link, Redial, Transport, join};
use dotaoss_proto::{
    ClientMsg, FrameReader, HeroId, MAX_CLIENT_PAYLOAD_LEN, PREAMBLE_LEN, Role, ServerMsg, SlotId,
    WIRE_PREAMBLE_MAGIC, check_preamble, encode_frame_to_vec, encode_preamble,
};
use dotaoss_server::game_loop::run;
use dotaoss_server::net::Listeners;

use crate::wire::{self, Wire, dial, endpoint};

const WAIT: Duration = Duration::from_secs(30);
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

/// 2. Real half-open black hole over `wire` (relay stops forwarding client->server after Welcome,
///    so neither TCP Pongs nor WebSocket control Pongs reach the server): a healthy quiet peer
///    survives the idle timeout via automatic pings while the black-holed peer is evicted and
///    its seat is reclaimed by a fresh client.
fn half_open_idle_releases_seat(wire: Wire) {
    let (listeners, addr) = listen(wire);
    let mut opts = crate::common::server_opts();
    opts.players = 2;
    // TCP pings go out every 1 s, so use 1.5 s on TCP to prove a healthy quiet peer survives.
    opts.idle_timeout = Some(match wire {
        Wire::Tcp => Duration::from_millis(1_500),
        #[cfg(feature = "websocket")]
        Wire::Ws | Wire::Wss => Duration::from_millis(150),
    });
    opts.empty_after = Some(Duration::from_secs(5));
    let _server = thread::spawn(move || run(listeners, opts));

    let mut healthy = Link::open(endpoint(wire, &addr.to_string()), WAIT)
        .expect("connect healthy")
        .with_redial(Redial::OFF);
    let healthy_lobby =
        dotaoss_client::greet(&mut healthy, Role::Bot, "healthy", None).expect("greet healthy");
    assert_eq!(healthy_lobby.slot, Some(SlotId::of::<0>()));
    // Pump `healthy.recv()` on a background thread so Link automatically answers TCP/WS pings.
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let healthy_ep_alive = thread::spawn(move || {
        while done_rx.try_recv().is_err() {
            match healthy.recv() {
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

    // Relay forwards normally until `freeze_rx` fires, then stops forwarding client->server
    // bytes while holding both sockets open (exact half-open black hole without FIN/RST).
    let blackhole_listener = TcpListener::bind("127.0.0.1:0").expect("blackhole port");
    let blackhole_addr = blackhole_listener.local_addr().expect("addr");
    let (freeze_tx, freeze_rx) = mpsc::channel::<()>();
    let (closed_tx, closed_rx) = mpsc::channel::<()>();
    let relay = thread::spawn(move || {
        let (mut client, _) = blackhole_listener.accept().expect("accept");
        let mut upstream = TcpStream::connect(addr).expect("upstream");
        let mut client_w = client.try_clone().expect("clone c");
        let mut upstream_r = upstream.try_clone().expect("clone u");
        let frozen = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let frozen_up = std::sync::Arc::clone(&frozen);
        let up = thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n @ 1..) = client.read(&mut buf) {
                if !frozen_up.load(std::sync::atomic::Ordering::Acquire)
                    && upstream.write_all(&buf[..n]).is_err()
                {
                    break;
                }
            }
        });
        let down = thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n @ 1..) = upstream_r.read(&mut buf) {
                if client_w.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
            drop(client_w.shutdown(Shutdown::Write));
            let _closed = closed_tx.send(());
        });
        freeze_rx.recv_timeout(WAIT).expect("freeze signal");
        frozen.store(true, std::sync::atomic::Ordering::Release);
        let _closed = closed_rx.recv_timeout(WAIT);
        drop((up, down));
    });

    let mut silent = Link::open(endpoint(wire, &blackhole_addr.to_string()), WAIT)
        .expect("connect silent")
        .with_redial(Redial::OFF);
    let lobby = dotaoss_client::greet(&mut silent, Role::Bot, "silent", None).expect("greet");
    assert_eq!(lobby.slot, Some(SlotId::of::<1>()));
    freeze_tx.send(()).expect("engage half-open black hole");

    // Server closes the half-open peer on idle timeout (EOF or Close frame).
    while let Ok(Some(_)) = silent.recv() {}
    drop(silent);
    relay.join().expect("relay finished");

    // Seat 1 is released and claimable, while healthy peer still holds seat 0!
    let mut fresh = Link::open(endpoint(wire, &addr.to_string()), WAIT)
        .expect("connect fresh")
        .with_redial(Redial::OFF);
    let fresh_lobby = dotaoss_client::greet(&mut fresh, Role::Bot, "fresh", None).expect("reclaim");
    assert_eq!(
        fresh_lobby.slot,
        Some(SlotId::of::<1>()),
        "half-open idle timeout released seat 1 while healthy held seat 0 over {wire:?}"
    );
    done_tx.send(()).expect("stop healthy");
    // Prompt a LobbyState broadcast so `healthy.recv()` wakes cleanly and checks `done_rx`.
    fresh
        .send(&ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(
            true,
        )))
        .expect("wake healthy");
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

/// P0-1 E2E: a TCP `Link` with `Redial::DEFAULT` stays silent past the server's idle timeout
/// while its kernel/socket remain up. Server `abort()` must send RST (never FIN ahead of RST)
/// so `Link::recv` automatically redials with its `Welcome.rejoin` key and reclaims its seat.
#[test]
fn tcp_idle_timeout_abort_lets_redial_client_reclaim_seat() {
    let (listeners, server_addr) = listen(Wire::Tcp);
    let mut opts = crate::common::server_opts();
    // TCP pings go out every 1 s, so 1.5 s keeps `steady` alive even during lobby startup while
    // `quiet` (which stops reading/acking after tick 1) deterministically hits the idle timeout.
    opts.idle_timeout = Some(Duration::from_millis(1_500));
    opts.empty_after = Some(Duration::ZERO);
    opts.ack_timeout_ticks = 1_000_000;
    let server = thread::spawn(move || run(listeners, opts));

    let (evicted_tx, evicted_rx) = mpsc::channel::<()>();
    let (reclaimed_tx, reclaimed_rx) = mpsc::channel::<()>();

    let quiet = thread::spawn(move || {
        let mut link = Link::open(endpoint(Wire::Tcp, &server_addr.to_string()), WAIT)
            .expect("open quiet")
            .with_redial(Redial::DEFAULT);
        let seated = join(&mut link, "quiet", HERO, None).expect("join quiet");
        // Advance to tick 1 so the match has started and seat identity persists across disconnect.
        loop {
            if let ServerMsg::Tick(rec) = link.recv().expect("recv initial").expect("open") {
                link.send(&ClientMsg::Ack { tick: rec.tick }).expect("ack");
                break;
            }
        }
        // Stop reading/sending completely until the server evicts us on idle timeout (`abort`).
        evicted_rx.recv_timeout(WAIT).expect("server evicted quiet");
        // Resuming `recv()` must observe ConnectionReset (not clean EOF), auto-redial with
        // `Welcome.rejoin`, receive a fresh Welcome for the same slot, and continue ticking.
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
                    let _sent = reclaimed_tx.send(());
                }
                ServerMsg::Tick(rec) if rewelcomed => {
                    drop(link.send(&ClientMsg::Ack { tick: rec.tick }));
                    drop(link.send(&ClientMsg::Match(dotaoss_proto::MatchAction::Leave)));
                    break;
                }
                _ => {}
            }
        }
    });

    let mut steady = Link::open(endpoint(Wire::Tcp, &server_addr.to_string()), WAIT)
        .expect("open steady")
        .with_redial(Redial::OFF);
    let _ = join(&mut steady, "steady", HERO, None).expect("join steady");
    let mut notified_eviction = false;
    loop {
        match steady.recv().expect("steady recv") {
            Some(ServerMsg::ParticipantLeft { slot: Some(_), .. }) if !notified_eviction => {
                notified_eviction = true;
                evicted_tx.send(()).expect("notify quiet");
            }
            Some(ServerMsg::Tick(rec)) => {
                steady
                    .send(&ClientMsg::Ack { tick: rec.tick })
                    .expect("ack steady");
            }
            Some(ServerMsg::MatchOver { .. }) | None => break,
            Some(_) => {}
        }
    }
    reclaimed_rx
        .recv_timeout(WAIT)
        .expect("quiet peer reclaimed seat after TCP abort");
    quiet.join().expect("quiet thread");
    assert!(server.join().expect("server thread").is_ok());
}

/// Concurrent real-socket TCP + WebSocket bad-network stress test over the unified single-thread
/// W10 `tokio` server driver exercising simultaneously:
/// 1. Healthy playing TCP seat (`Link` + `Redial::OFF`),
/// 2. Idle TCP seat with `Redial::DEFAULT` recovering after TCP `abort()` (P0-1),
/// 3. Slow-but-steady TCP spectator surviving past `idle_timeout` via progress reset (P1-4),
/// 4. Backlogged WebSocket spectator keeping its seat via control `Ping` heartbeats (P1-5),
/// 5. Refused-hello 4-byte-frame flooder cut off cleanly after 64 KiB drain cap (P1-2),
/// 6. `dotaoss_client::AsyncLink` spectator enabling `ClientMsg::Compress(Codec::Deflate)` (P1-6).
#[cfg(feature = "websocket")]
#[test]
fn multi_client_tcp_ws_bad_network_stress() {
    use dotaoss_server::net::WsListener;
    use dotaoss_server::spectators::Spectators;
    use tokio_tungstenite::tungstenite::{Bytes, Message, client as ws_client};

    let tcp_listener = TcpListener::bind("127.0.0.1:0").expect("tcp port");
    let tcp_addr = tcp_listener.local_addr().expect("tcp addr");
    let ws_listener = TcpListener::bind("127.0.0.1:0").expect("ws port");
    let ws_addr = ws_listener.local_addr().expect("ws addr");
    let listeners = Listeners::with_websocket(tcp_listener, WsListener::new(ws_listener, None));

    let mut opts = crate::common::server_opts();
    opts.players = 2;
    opts.spectators = Spectators::Open;
    opts.idle_timeout = Some(Duration::from_millis(1_500));
    opts.empty_after = Some(Duration::ZERO);
    opts.ack_timeout_ticks = 1_000_000;
    let server = thread::spawn(move || run(listeners, opts));

    let (match_live_tx, match_live_rx) = mpsc::channel::<()>();
    let (evicted_tx, evicted_rx) = mpsc::channel::<()>();
    let (reclaimed_tx, reclaimed_rx) = mpsc::channel::<()>();
    let (async_done_tx, async_done_rx) = mpsc::channel::<()>();
    let (ws_done_tx, ws_done_rx) = mpsc::channel::<()>();
    let (slow_done_tx, slow_done_rx) = mpsc::channel::<()>();
    let (flood_done_tx, flood_done_rx) = mpsc::channel::<()>();

    // 2. Idle TCP seat with `Redial::DEFAULT` (P0-1).
    let quiet_seat = thread::spawn(move || {
        let mut link = Link::open(endpoint(Wire::Tcp, &tcp_addr.to_string()), WAIT)
            .expect("open quiet")
            .with_redial(Redial::DEFAULT);
        let seated = join(&mut link, "stress-quiet", HERO, None).expect("join quiet");
        loop {
            if let ServerMsg::Tick(rec) = link.recv().expect("quiet tick 1").expect("open") {
                link.send(&ClientMsg::Ack { tick: rec.tick }).expect("ack");
                break;
            }
        }
        evicted_rx
            .recv_timeout(WAIT)
            .expect("server evicted quiet seat on idle timeout");
        let mut rewelcomed = false;
        loop {
            match link
                .recv()
                .expect("Redial::DEFAULT must recover after TCP abort")
                .expect("TCP abort must reset, never clean-EOF")
            {
                ServerMsg::Welcome { slot, .. } => {
                    assert_eq!(slot, Some(seated.slot));
                    rewelcomed = true;
                    let _sent = reclaimed_tx.send(());
                }
                ServerMsg::Tick(rec) if rewelcomed => {
                    drop(link.send(&ClientMsg::Ack { tick: rec.tick }));
                    // Wait until all concurrent stress peers verified their invariants before leaving.
                    async_done_rx.recv_timeout(WAIT).expect("async done");
                    ws_done_rx.recv_timeout(WAIT).expect("ws done");
                    slow_done_rx.recv_timeout(WAIT).expect("slow done");
                    flood_done_rx.recv_timeout(WAIT).expect("flood done");
                    drop(link.send(&ClientMsg::Match(dotaoss_proto::MatchAction::Leave)));
                    break;
                }
                _ => {}
            }
        }
    });

    // 1. Healthy playing TCP seat (`Redial::OFF`).
    let steady_seat = thread::spawn(move || {
        let mut steady = Link::open(endpoint(Wire::Tcp, &tcp_addr.to_string()), WAIT)
            .expect("open steady")
            .with_redial(Redial::OFF);
        let _ = join(&mut steady, "stress-steady", HERO, None).expect("join steady");
        let mut live_signaled = false;
        let mut eviction_signaled = false;
        loop {
            match steady.recv().expect("steady recv") {
                Some(ServerMsg::ParticipantLeft { slot: Some(_), .. }) if !eviction_signaled => {
                    eviction_signaled = true;
                    evicted_tx.send(()).expect("notify quiet");
                }
                Some(ServerMsg::Tick(rec)) => {
                    if !live_signaled {
                        live_signaled = true;
                        let _sent = match_live_tx.send(());
                    }
                    steady
                        .send(&ClientMsg::Ack { tick: rec.tick })
                        .expect("ack steady");
                }
                Some(ServerMsg::MatchOver { .. }) | None => break,
                Some(_) => {}
            }
        }
    });

    match_live_rx
        .recv_timeout(WAIT)
        .expect("match reached live tick 1");

    // 6. `dotaoss_client::AsyncLink` spectator enabling `ClientMsg::Compress(Codec::Deflate)` (P1-6).
    let async_peer = thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .expect("async client rt");
        rt.block_on(async move {
            let mut link = dotaoss_client::AsyncLink::connect(&tcp_addr.to_string(), WAIT)
                .await
                .expect("AsyncLink connect");
            let lobby = link
                .greet(Role::Spectator, "stress-async-spec", None)
                .await
                .expect("AsyncLink greet");
            assert_eq!(lobby.slot, None);
            link.send(&ClientMsg::Compress(dotaoss_proto::Codec::Deflate))
                .await
                .expect("send compress");
            let mut spectate_ticks = 0u32;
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
        let _sent = async_done_tx.send(());
    });

    // 4. Backlogged WebSocket spectator keeping its connection via control Ping heartbeats (P1-5).
    let ws_peer = thread::spawn(move || {
        let socket = TcpStream::connect(ws_addr).expect("ws connect");
        drop(socket2::SockRef::from(&socket).set_recv_buffer_size(64 * 1024));
        socket.set_read_timeout(Some(WAIT)).expect("ws timeout");
        let (mut ws, _) = ws_client(format!("ws://{ws_addr}"), socket).expect("ws upgrade");
        let preamble = encode_preamble(WIRE_PREAMBLE_MAGIC, dotaoss_core::BUILD_ID);
        ws.send(Message::Binary(Bytes::copy_from_slice(&preamble)))
            .expect("ws preamble");
        let hello = encode_frame_to_vec(&ClientMsg::hello(Role::Spectator, "stress-ws-spec", None))
            .expect("hello");
        ws.send(Message::Binary(Bytes::from(hello)))
            .expect("ws hello");
        let mut saw_ping = false;
        let mut binary_msgs = 0usize;
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(3) {
            match ws.read() {
                Ok(Message::Ping(_)) => {
                    saw_ping = true;
                    if binary_msgs >= 15 {
                        break;
                    }
                }
                Ok(Message::Binary(_)) => {
                    binary_msgs += 1;
                    // Drain slowly so WS stays busy across heartbeat intervals (~500 ms).
                    thread::sleep(Duration::from_millis(12));
                    if saw_ping && binary_msgs >= 15 {
                        break;
                    }
                }
                Ok(_) => {}
                Err(err) => panic!("backlogged WS spectator failed: {err:?}"),
            }
        }
        assert!(
            saw_ping,
            "backlogged WS spectator must receive WebSocket control Ping heartbeats"
        );
        drop(ws);
        let _sent = ws_done_tx.send(());
    });

    // 3. Slow-but-steady TCP spectator reading past `idle_timeout` (P1-4).
    let slow_tcp = thread::spawn(move || {
        let mut sock = TcpStream::connect(tcp_addr).expect("slow tcp connect");
        drop(socket2::SockRef::from(&sock).set_recv_buffer_size(64 * 1024));
        sock.set_read_timeout(Some(WAIT))
            .expect("slow read timeout");
        sock.write_all(&encode_preamble(
            WIRE_PREAMBLE_MAGIC,
            dotaoss_core::BUILD_ID,
        ))
        .expect("preamble");
        let hello =
            encode_frame_to_vec(&ClientMsg::hello(Role::Spectator, "stress-slow-tcp", None))
                .expect("hello");
        sock.write_all(&hello).expect("hello");
        let pong = encode_frame_to_vec(&ClientMsg::Pong).expect("pong");
        let mut buf = [0u8; 4096];
        let mut total = 0usize;
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_millis(1_800) {
            let n = sock
                .read(&mut buf)
                .expect("slow-but-steady TCP spectator must survive past idle_timeout");
            assert!(n > 0, "slow-but-steady TCP spectator unexpectedly closed");
            total += n;
            drop(sock.write_all(&pong));
            thread::sleep(Duration::from_millis(20));
        }
        assert!(total > 16 * 1024, "expected steady stream of ticks");
        let _sent = slow_done_tx.send(());
    });

    // 5. Refused-hello 4-byte-frame flooder cut off cleanly after exceeding 64 KiB drain cap (P1-2).
    let flooder = thread::spawn(move || {
        let mut sock = TcpStream::connect(tcp_addr).expect("flood connect");
        sock.set_read_timeout(Some(Duration::from_secs(3)))
            .expect("flood read timeout");
        sock.set_write_timeout(Some(Duration::from_secs(3)))
            .expect("flood write timeout");
        sock.write_all(&encode_preamble(
            WIRE_PREAMBLE_MAGIC,
            dotaoss_core::BUILD_ID,
        ))
        .expect("preamble");
        // Match is full (2/2 seats taken): requesting a Bot seat is Refused + let go.
        let hello = encode_frame_to_vec(&ClientMsg::hello(Role::Bot, "stress-flooder", None))
            .expect("hello");
        sock.write_all(&hello).expect("hello");
        // Blast 96 KiB of 4-byte zero-length frames; server must cut off the flooder promptly.
        let flood = vec![0u8; 96 * 1024];
        drop(sock.write_all(&flood));
        let mut drain = [0u8; 4096];
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(3) {
            match sock.read(&mut drain) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "refused flooder must be cut off promptly rather than lingering 10 s"
        );
        let _sent = flood_done_tx.send(());
    });

    reclaimed_rx
        .recv_timeout(WAIT)
        .expect("idle TCP peer reclaimed its seat via Redial::DEFAULT");
    async_peer.join().expect("async peer joined");
    ws_peer.join().expect("ws peer joined");
    slow_tcp.join().expect("slow tcp peer joined");
    flooder.join().expect("flooder peer joined");
    quiet_seat.join().expect("quiet seat joined");
    steady_seat.join().expect("steady seat joined");
    assert!(server.join().expect("server thread").is_ok());
}

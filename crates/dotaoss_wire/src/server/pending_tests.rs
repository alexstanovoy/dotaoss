//! Accepted sockets remain bounded while the simulation is not consuming its inbox.

use super::*;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::time::Duration;

const UPGRADE: &[u8] = b"GET / HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\n\
Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";

const WAIT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy)]
enum ConnectMode {
    /// Connects over raw TCP and sends byte 0 so it passes the 2 s TCP first-byte gate into
    /// `PendingAdmissions` (parallel to `WsUpgrade` passing the WS handshake gate).
    TcpAdmit,
    /// Connects over WebSocket and completes the HTTP 101 upgrade into `PendingAdmissions`.
    WsUpgrade,
    /// Connects without sending any bytes (stalls inside the pre-admission handshake pool).
    Silent,
}

fn connect_from(source: u8, port: u16, mode: ConnectMode) -> TcpStream {
    let socket =
        socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None).expect("a socket");
    socket
        .bind(&std::net::SocketAddr::from(([127, 0, 0, source], 0)).into())
        .expect("a source");
    socket
        .connect(&std::net::SocketAddr::from(([127, 0, 0, 1], port)).into())
        .expect("connect");
    let mut stream: TcpStream = socket.into();
    stream.set_read_timeout(Some(WAIT)).expect("a hang guard");
    match mode {
        ConnectMode::TcpAdmit => {
            stream.write_all(b"D").expect("tcp first byte");
        }
        ConnectMode::WsUpgrade => {
            stream.write_all(UPGRADE).expect("upgrade");
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") && head.len() < 4096 {
                let mut byte = [0];
                stream.read_exact(&mut byte).expect("the upgrade completes");
                head.push(byte[0]);
            }
            assert!(head.starts_with(b"HTTP/1.1 101"), "an upgrade response");
        }
        ConnectMode::Silent => {}
    }
    stream
}

fn listeners() -> (u16, u16, mpsc::Receiver<NetEvent>, AdmissionDeadlines) {
    let tcp = TcpListener::bind("127.0.0.1:0").expect("TCP listener");
    let ws = TcpListener::bind("127.0.0.1:0").expect("WebSocket listener");
    let ports = (
        tcp.local_addr().unwrap().port(),
        ws.local_addr().unwrap().port(),
    );
    let deadlines = AdmissionDeadlines::start().expect("runtime");
    let listeners = Listeners::with_websocket(tcp, WsListener::new(ws, None));
    let (send, recv) = mpsc::channel();
    listeners
        .start_with_deadlines(&send, deadlines.clone())
        .expect("listeners start");
    (ports.0, ports.1, recv, deadlines)
}

fn rejected(stream: &mut TcpStream) {
    let mut byte = [0];
    match stream.read(&mut byte) {
        Ok(0) => {}
        Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => {}
        other => panic!("an excess pending socket must close, not remain queued: {other:?}"),
    }
}

fn take_pending(recv: &mpsc::Receiver<NetEvent>) -> Box<dyn FrameStream> {
    match recv.recv_timeout(WAIT).expect("an admitted stream") {
        NetEvent::Connected(stream) => stream,
        _ => panic!("only incoming connections are queued before adoption"),
    }
}

#[test]
fn pending_admissions_share_a_source_bound_across_tcp_and_websocket() {
    let (tcp, ws, recv, _deadlines) = listeners();
    let mut clients = Vec::new();
    let mut held = Vec::new();
    for n in 0..MAX_PER_IPV4 {
        clients.push(connect_from(
            1,
            if n % 2 == 0 { tcp } else { ws },
            if n % 2 == 0 {
                ConnectMode::TcpAdmit
            } else {
                ConnectMode::WsUpgrade
            },
        ));
        // HTTP 101 / TCP first byte precedes adoption reservation. The event, still unadopted, is the fence.
        held.push(take_pending(&recv));
    }
    rejected(&mut connect_from(1, tcp, ConnectMode::TcpAdmit));
    let mut excess = connect_from(1, ws, ConnectMode::WsUpgrade);
    rejected(&mut excess);
    // Taking a queued stream alone does not release its reservation: adoption still owns it.
    let pending = held.pop().expect("a held stream");
    rejected(&mut connect_from(1, tcp, ConnectMode::TcpAdmit));
    drop(pending);
    let fresh = connect_from(1, ws, ConnectMode::WsUpgrade);
    drop(take_pending(&recv));
    assert!(
        recv.try_recv().is_err(),
        "no excess socket entered the queue"
    );
    drop((held, clients, fresh));
}

#[test]
fn pending_admissions_share_a_global_bound_across_tcp_and_websocket() {
    let (tcp, ws, recv, _deadlines) = listeners();
    let mut clients = Vec::new();
    let mut held = Vec::new();
    for n in 0..MAX_PENDING_CONNECTIONS {
        clients.push(connect_from(
            n as u8 + 1,
            if n % 2 == 0 { tcp } else { ws },
            if n % 2 == 0 {
                ConnectMode::TcpAdmit
            } else {
                ConnectMode::WsUpgrade
            },
        ));
        held.push(take_pending(&recv));
    }
    rejected(&mut connect_from(100, tcp, ConnectMode::TcpAdmit));
    drop(held);
    let fresh = connect_from(100, ws, ConnectMode::WsUpgrade);
    drop(take_pending(&recv));
    assert!(
        recv.try_recv().is_err(),
        "no excess socket entered the queue"
    );
    drop((clients, fresh));
}

#[test]
fn stalled_websocket_handshakes_leave_tcp_adoption_capacity() {
    let tcp = TcpListener::bind("127.0.0.1:0").expect("TCP listener");
    let ws = TcpListener::bind("127.0.0.1:0").expect("WebSocket listener");
    let (tcp_port, ws_port) = (
        tcp.local_addr().unwrap().port(),
        ws.local_addr().unwrap().port(),
    );
    let (started, handshakes) = mpsc::channel();
    let ws = WsListener::new(ws, None).hold_handshakes(started);
    let (events, incoming) = mpsc::channel();
    let _deadlines = AdmissionDeadlines::start().expect("runtime");
    Listeners::with_websocket(tcp, ws)
        .start_with_deadlines(&events, _deadlines.clone())
        .expect("listeners start");
    let stalled: Vec<_> = (0..64)
        .map(|n| connect_from(n / 4 + 1, ws_port, ConnectMode::Silent))
        .collect();
    for _ in 0..64 {
        handshakes
            .recv_timeout(WAIT)
            .expect("all stalled upgrades entered their pool");
    }
    let client = connect_from(200, tcp_port, ConnectMode::TcpAdmit);
    drop(take_pending(&incoming));
    drop((stalled, client));
}

#[test]
fn idle_websocket_sockets_from_four_sources_cannot_block_an_honest_upgrade() {
    let tcp = TcpListener::bind("127.0.0.1:0").expect("TCP listener");
    let ws = TcpListener::bind("127.0.0.1:0").expect("WebSocket listener");
    let ws_port = ws.local_addr().unwrap().port();
    let (started, handshakes) = mpsc::channel();
    let ws = WsListener::new(ws, None).hold_handshakes(started);
    let (events, incoming) = mpsc::channel();
    let _deadlines = AdmissionDeadlines::start().expect("runtime");
    Listeners::with_websocket(tcp, ws)
        .start_with_deadlines(&events, _deadlines.clone())
        .expect("listeners start");
    let stalled: Vec<_> = (0..64)
        .map(|n| connect_from(n / 16 + 1, ws_port, ConnectMode::Silent))
        .collect();
    // Each of the 4 sources fills its per-source cap (4), occupying 16 slots in total.
    for _ in 0..16 {
        handshakes
            .recv_timeout(WAIT)
            .expect("per-source stalled upgrades entered the pool");
    }
    let honest = connect_from(5, ws_port, ConnectMode::WsUpgrade);
    drop(take_pending(&incoming));
    drop((stalled, honest));
}

#[test]
fn full_websocket_handshake_pool_evicts_busiest_source_for_newcomer() {
    let tcp = TcpListener::bind("127.0.0.1:0").expect("TCP listener");
    let ws = TcpListener::bind("127.0.0.1:0").expect("WebSocket listener");
    let ws_port = ws.local_addr().unwrap().port();
    let (started, handshakes) = mpsc::channel();
    let ws = WsListener::new(ws, None).hold_handshakes(started);
    let (events, incoming) = mpsc::channel();
    let _deadlines = AdmissionDeadlines::start().expect("runtime");
    Listeners::with_websocket(tcp, ws)
        .start_with_deadlines(&events, _deadlines.clone())
        .expect("listeners start");
    let stalled: Vec<_> = (0..64)
        .map(|n| connect_from(n / 4 + 1, ws_port, ConnectMode::Silent))
        .collect();
    for _ in 0..64 {
        handshakes
            .recv_timeout(WAIT)
            .expect("all 64 handshake slots filled");
    }
    let honest = connect_from(200, ws_port, ConnectMode::WsUpgrade);
    drop(take_pending(&incoming));
    drop((stalled, honest));
}

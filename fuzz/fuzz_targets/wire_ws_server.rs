//! Deterministic end-to-end WebSocket server transport fuzzer over `tokio::io::duplex` and
//! paused time.
//!
//! Drives `spawn_ws_acceptor` -> `HandshakeTable` -> `open_timed` (2s first-byte / 10s deadline)
//! -> `upgrade` -> `PendingAdmissions` -> `Connection::spawn` -> `ws_read_task`/`ws_write_task`
//! -> `state::Conn` with zero OS sockets and zero wall-clock time.
#![no_main]

use std::collections::BTreeMap;
use std::future::poll_fn;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::num::NonZeroU32;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::sync::mpsc as std_mpsc;
use std::task::Poll;
use std::time::Duration;

use dotaoss_proto::{
    ClientMsg, Codec, MAX_CLIENT_PAYLOAD_LEN, PlayerId, Role, ServerMsg, SlotId, TickMode,
    WIRE_PREAMBLE_MAGIC, encode_frame_to_vec, encode_preamble,
};
use dotaoss_wire::server::{
    Accepted, Acceptor, AdmissionDeadlines, Breach, Connection, HANDSHAKE_DEADLINE, HELLO_DEADLINE,
    InboundBudget, Linger, LiveConnections, MAX_CLIENT_MESSAGE, MAX_PENDING_CONNECTIONS,
    MockSocketControl, NetEvent, PendingAdmissions, Terms, spawn_ws_acceptor,
};
use libfuzzer_sys::fuzz_target;
use tokio::io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf, ReadHalf, WriteHalf};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

const MAX_OPS: usize = 48;
const MAX_PEERS: usize = 8;
const MAX_CHUNK: usize = 2048;
const DUPLEX_CAPACITY: usize = 8192;
const BUILD_ID: [u8; 32] = [0x53; 32];

const VALID_WS_UPGRADE: &[u8] = b"GET / HTTP/1.1\r\n\
Host: localhost\r\n\
Upgrade: websocket\r\n\
Connection: Upgrade\r\n\
Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
Sec-WebSocket-Version: 13\r\n\r\n";

struct Cursor<'a> {
    data: &'a [u8],
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    fn u8(&mut self) -> Option<u8> {
        let (&first, rest) = self.data.split_first()?;
        self.data = rest;
        Some(first)
    }

    fn u16(&mut self) -> Option<u16> {
        let (chunk, rest) = self.data.split_at_checked(2)?;
        self.data = rest;
        Some(u16::from_le_bytes([chunk[0], chunk[1]]))
    }

    fn slice(&mut self, max_len: usize) -> Option<&'a [u8]> {
        let len = usize::from(self.u16()?) % (max_len + 1);
        let take = len.min(self.data.len());
        let (chunk, rest) = self.data.split_at_checked(take)?;
        self.data = rest;
        Some(chunk)
    }
}

struct DuplexAcceptor {
    rx: mpsc::UnboundedReceiver<(
        ReadHalf<DuplexStream>,
        WriteHalf<DuplexStream>,
        MockSocketControl,
        IpAddr,
    )>,
}

impl Acceptor for DuplexAcceptor {
    type Read = ReadHalf<DuplexStream>;
    type Write = WriteHalf<DuplexStream>;
    type Control = MockSocketControl;

    async fn accept(&mut self) -> io::Result<Accepted<Self::Read, Self::Write, Self::Control>> {
        match self.rx.recv().await {
            Some((r, w, c, ip)) => Ok(Accepted::Stream(r, w, c, ip)),
            None => Ok(Accepted::Closed),
        }
    }
}

fn peer_ip(idx: u8) -> IpAddr {
    match idx % 8 {
        0 => IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10)),
        1 => IpAddr::V4(Ipv4Addr::new(192, 0, 2, 11)),
        2 => IpAddr::V6(Ipv4Addr::new(192, 0, 2, 10).to_ipv6_mapped()),
        3 => IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 10, 1, 0, 0, 0, 1)),
        4 => IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 10, 1, 0, 0, 0, 2)),
        5 => IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 10, 2, 0, 0, 0, 1)),
        6 => IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 11, 1, 0, 0, 0, 1)),
        _ => IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 12, 1, 0, 0, 0, 1)),
    }
}

struct PeerHalf {
    read: ReadHalf<DuplexStream>,
    write: Option<WriteHalf<DuplexStream>>,
}

/// Encodes one RFC 6455 client-to-server WebSocket wire frame.
fn encode_ws_frame(
    opcode: u8,
    fin: bool,
    masked: bool,
    mask_key: [u8; 4],
    payload: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(14 + payload.len());
    let b0 = (if fin { 0x80 } else { 0 }) | (opcode & 0x0f);
    out.push(b0);
    let mask_bit = if masked { 0x80 } else { 0 };
    if payload.len() <= 125 {
        out.push(mask_bit | (payload.len() as u8));
    } else if payload.len() <= usize::from(u16::MAX) {
        out.push(mask_bit | 126);
        out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        out.push(mask_bit | 127);
        out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    if masked {
        out.extend_from_slice(&mask_key);
        for (i, &b) in payload.iter().enumerate() {
            out.push(b ^ mask_key[i & 3]);
        }
    } else {
        out.extend_from_slice(payload);
    }
    out
}

async fn try_write_nonblocking(write: &mut WriteHalf<DuplexStream>, bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return true;
    }
    let mut offset = 0usize;
    for _ in 0..4 {
        if offset >= bytes.len() {
            return true;
        }
        let step = poll_fn(
            |cx| match Pin::new(&mut *write).poll_write(cx, &bytes[offset..]) {
                Poll::Ready(res) => Poll::Ready(Some(res)),
                Poll::Pending => Poll::Ready(None),
            },
        )
        .await;
        match step {
            Some(Ok(0)) | Some(Err(_)) => return false,
            Some(Ok(n)) => offset = offset.saturating_add(n),
            None => return true,
        }
    }
    true
}

async fn try_read_nonblocking(read: &mut ReadHalf<DuplexStream>, max_bytes: usize) -> usize {
    let mut total = 0usize;
    let mut scratch = [0u8; 1024];
    while total < max_bytes {
        let want = (max_bytes - total).min(scratch.len());
        let step = poll_fn(|cx| {
            let mut buf = ReadBuf::new(&mut scratch[..want]);
            match Pin::new(&mut *read).poll_read(cx, &mut buf) {
                Poll::Ready(Ok(())) => Poll::Ready(Some(buf.filled().len())),
                Poll::Ready(Err(_)) => Poll::Ready(Some(0)),
                Poll::Pending => Poll::Ready(None),
            }
        })
        .await;
        match step {
            Some(0) | None => break,
            Some(n) => total = total.saturating_add(n),
        }
    }
    total
}

async fn yield_steps(n: usize) {
    for _ in 0..n {
        tokio::task::yield_now().await;
    }
}

fn build_ws_payload(kind: u8, extra: &[u8]) -> Vec<u8> {
    match kind % 9 {
        0 => encode_preamble(WIRE_PREAMBLE_MAGIC, BUILD_ID).to_vec(),
        1 => {
            let mut wrong = BUILD_ID;
            wrong[0] ^= 0xff;
            encode_preamble(WIRE_PREAMBLE_MAGIC, wrong).to_vec()
        }
        2 => encode_frame_to_vec(&ClientMsg::hello(Role::Player, "ws", None)).unwrap_or_default(),
        3 => encode_frame_to_vec(&ClientMsg::hello(Role::Spectator, "wswatch", None))
            .unwrap_or_default(),
        4 => encode_frame_to_vec(&ClientMsg::Pong).unwrap_or_default(),
        5 => encode_frame_to_vec(&ClientMsg::Probe { id: 11 }).unwrap_or_default(),
        6 => encode_frame_to_vec(&ClientMsg::Compress(Codec::Deflate)).unwrap_or_default(),
        7 => vec![0xAB; MAX_CLIENT_MESSAGE + 1],
        _ => extra.to_vec(),
    }
}

struct LiveConn {
    conn: Connection,
    welcomed: bool,
}

fuzz_target!(|data: &[u8]| {
    if data.is_empty() {
        return;
    }
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
    {
        Ok(rt) => rt,
        Err(_) => return,
    };

    rt.block_on(async move {
        let mut cursor = Cursor::new(data);
        let rate_raw = u32::from(cursor.u8().unwrap_or(32)).max(4);
        let messages_per_sec = NonZeroU32::new(rate_raw).unwrap_or(NonZeroU32::MIN);
        let idle_secs = cursor.u8().unwrap_or(0) % 5;
        let idle_timeout = (idle_secs > 0).then(|| Duration::from_secs(u64::from(idle_secs)));

        let (obs_tx, mut obs_rx) = mpsc::unbounded_channel();
        let deadlines =
            AdmissionDeadlines::from_handle(Handle::current()).with_task_observer(obs_tx);
        let pending =
            PendingAdmissions::start_with_deadlines(&deadlines).expect("pending admissions starts");
        let (events_tx, events_rx) = std_mpsc::channel();
        let (accept_tx, accept_rx) = mpsc::unbounded_channel();

        spawn_ws_acceptor(
            DuplexAcceptor { rx: accept_rx },
            None,
            events_tx.clone(),
            pending.clone(),
            &deadlines,
        )
        .expect("spawn ws acceptor");

        let inbound = InboundBudget::default();
        let world_tick = Arc::new(AtomicU32::new(1));
        let live = LiveConnections::default();
        let linger = Linger::For(Duration::from_secs(1));
        let terms = Terms {
            events: &events_tx,
            inbound: &inbound,
            idle_timeout,
            messages_per_sec,
            world_tick: &world_tick,
            live: &live,
            linger: &linger,
            build_id: BUILD_ID,
        };

        let mut peers: [Option<PeerHalf>; MAX_PEERS] = std::array::from_fn(|_| None);
        let mut conns: BTreeMap<u32, LiveConn> = BTreeMap::new();
        let mut next_player_id = 1u32;

        let drain_events =
            |conns: &mut BTreeMap<u32, LiveConn>, next_player_id: &mut u32, auto_mode: u8| {
                while let Ok(ev) = events_rx.try_recv() {
                    match ev {
                        NetEvent::Connected(stream) => {
                            if conns.len() < 16 && (auto_mode & 0x80) == 0 {
                                let id = *next_player_id;
                                *next_player_id = next_player_id.saturating_add(1);
                                if let Ok(conn) = Connection::spawn(
                                    PlayerId(id),
                                    stream,
                                    &terms,
                                    &deadlines,
                                    HELLO_DEADLINE,
                                ) {
                                    conns.insert(
                                        id,
                                        LiveConn {
                                            conn,
                                            welcomed: false,
                                        },
                                    );
                                }
                            } else {
                                drop(stream);
                            }
                        }
                        NetEvent::Msg(pid, qmsg) => {
                            let msg = qmsg.into_message();
                            if let Some(entry) = conns.get_mut(&pid.0) {
                                if matches!(msg, ClientMsg::Hello { .. }) {
                                    match auto_mode % 4 {
                                        0 => {
                                            entry.conn.greet();
                                            entry.welcomed = true;
                                            entry.conn.send(&ServerMsg::Welcome {
                                                player_id: pid,
                                                slot: None,
                                                tick_rate: 30,
                                                mode: TickMode::Realtime,
                                                rejoin: dotaoss_proto::SeatKey([3; 32]),
                                            });
                                        }
                                        1 => {
                                            entry.conn.seat();
                                            entry.welcomed = true;
                                            entry.conn.send(&ServerMsg::Welcome {
                                                player_id: pid,
                                                slot: Some(SlotId::of::<0>()),
                                                tick_rate: 30,
                                                mode: TickMode::Realtime,
                                                rejoin: dotaoss_proto::SeatKey([4; 32]),
                                            });
                                        }
                                        2 => entry.conn.close(),
                                        _ => {}
                                    }
                                } else if matches!(msg, ClientMsg::Compress(_)) {
                                    entry.conn.compress();
                                }
                            }
                        }
                        NetEvent::Breached(pid, breach) => {
                            if let Breach::Oversized { len } = breach {
                                assert!(
                                    len > MAX_CLIENT_PAYLOAD_LEN,
                                    "WS Oversized breach reported length <= limit: {len}"
                                );
                            }
                            if let Breach::BuildMismatch { theirs } = breach {
                                assert_ne!(
                                    theirs, BUILD_ID,
                                    "WS BuildMismatch reported matching build_id"
                                );
                            }
                            conns.remove(&pid.0);
                        }
                        NetEvent::Disconnected(pid) => {
                            conns.remove(&pid.0);
                        }
                        NetEvent::ListenerFailed(failure) => {
                            panic!("unexpected ws listener failure: {failure}");
                        }
                    }
                }
            };

        for _ in 0..MAX_OPS {
            let Some(op) = cursor.u8() else {
                break;
            };
            match op % 10 {
                0 => {
                    // Connect duplex peer
                    let slot = usize::from(cursor.u8().unwrap_or(0)) % MAX_PEERS;
                    let ip_idx = cursor.u8().unwrap_or(0);
                    let fail_opts = (op & 0x80) != 0;
                    let (client_end, server_end) = tokio::io::duplex(DUPLEX_CAPACITY);
                    let (cr, cw) = tokio::io::split(client_end);
                    let (sr, sw) = tokio::io::split(server_end);
                    let ip = peer_ip(ip_idx);
                    let mut ctrl = MockSocketControl::new(Some(ip));
                    if fail_opts {
                        ctrl = ctrl.with_failing_options();
                    }
                    peers[slot] = Some(PeerHalf {
                        read: cr,
                        write: Some(cw),
                    });
                    let _ = accept_tx.send((sr, sw, ctrl, ip));
                    yield_steps(4).await;
                }
                1 => {
                    // Send valid HTTP upgrade (optionally split into two chunks)
                    let slot = usize::from(cursor.u8().unwrap_or(0)) % MAX_PEERS;
                    let split_byte = cursor.u8().unwrap_or(255);
                    let split = usize::from(split_byte).min(VALID_WS_UPGRADE.len());
                    if let Some(peer) = &mut peers[slot]
                        && let Some(w) = &mut peer.write
                    {
                        let _ = try_write_nonblocking(w, &VALID_WS_UPGRADE[..split]).await;
                        if split < VALID_WS_UPGRADE.len() && (split_byte & 1) == 0 {
                            yield_steps(3).await;
                            let _ = try_write_nonblocking(w, &VALID_WS_UPGRADE[split..]).await;
                        }
                    }
                    yield_steps(5).await;
                }
                2 => {
                    // Send raw bytes (corrupt HTTP headers, fragmented frames, raw binary)
                    let slot = usize::from(cursor.u8().unwrap_or(0)) % MAX_PEERS;
                    let bytes = cursor.slice(MAX_CHUNK).unwrap_or(&[]);
                    if let Some(peer) = &mut peers[slot]
                        && let Some(w) = &mut peer.write
                    {
                        let _ = try_write_nonblocking(w, bytes).await;
                    }
                    yield_steps(3).await;
                }
                3 => {
                    // Send structured RFC 6455 WebSocket frame
                    let slot = usize::from(cursor.u8().unwrap_or(0)) % MAX_PEERS;
                    let hdr = cursor.u8().unwrap_or(0x82);
                    let kind = cursor.u8().unwrap_or(0);
                    let extra = cursor.slice(MAX_CHUNK).unwrap_or(&[]);
                    let opcode = match hdr & 0x07 {
                        0 => 0x0,         // Continuation
                        1 => 0x1,         // Text
                        2 | 3 | 4 => 0x2, // Binary (weighted higher for deeper state)
                        5 => 0x8,         // Close
                        6 => 0x9,         // Ping
                        _ => 0xA,         // Pong
                    };
                    let fin = (hdr & 0x80) != 0 || opcode >= 0x8;
                    let masked = (hdr & 0x40) == 0;
                    let payload = if opcode == 0x2 {
                        build_ws_payload(kind, extra)
                    } else if opcode == 0x8 && extra.len() >= 2 {
                        extra[..extra.len().min(125)].to_vec()
                    } else {
                        extra[..extra.len().min(125)].to_vec()
                    };
                    let frame =
                        encode_ws_frame(opcode, fin, masked, [0x12, 0x34, 0x56, 0x78], &payload);
                    if let Some(peer) = &mut peers[slot]
                        && let Some(w) = &mut peer.write
                    {
                        let _ = try_write_nonblocking(w, &frame).await;
                    }
                    yield_steps(4).await;
                }
                4 => {
                    // Burst of masked WS control frames (exercises 128/s control-frame flood limit)
                    let slot = usize::from(cursor.u8().unwrap_or(0)) % MAX_PEERS;
                    let count = usize::from(cursor.u8().unwrap_or(40)).min(200);
                    let opcode = if (op & 0x80) != 0 { 0x9 } else { 0xA };
                    let one = encode_ws_frame(opcode, true, true, [0xAA, 0xBB, 0xCC, 0xDD], &[]);
                    let mut burst = Vec::with_capacity(one.len() * count);
                    for _ in 0..count {
                        burst.extend_from_slice(&one);
                    }
                    if let Some(peer) = &mut peers[slot]
                        && let Some(w) = &mut peer.write
                    {
                        let _ = try_write_nonblocking(w, &burst).await;
                    }
                    yield_steps(6).await;
                }
                5 => {
                    // Client drains server bytes (HTTP 101 + WS frames)
                    let slot = usize::from(cursor.u8().unwrap_or(0)) % MAX_PEERS;
                    let credit = usize::from(cursor.u16().unwrap_or(1024)).min(4096);
                    if let Some(peer) = &mut peers[slot] {
                        let _ = try_read_nonblocking(&mut peer.read, credit).await;
                    }
                    yield_steps(2).await;
                }
                6 => {
                    // Advance virtual time
                    let ms = u64::from(cursor.u16().unwrap_or(100) % 12_000).max(1);
                    tokio::time::advance(Duration::from_millis(ms)).await;
                    yield_steps(6).await;
                }
                7 => {
                    // Server step: adopt pending + process messages
                    let auto_mode = cursor.u8().unwrap_or(0);
                    drain_events(&mut conns, &mut next_player_id, auto_mode);
                    yield_steps(3).await;
                }
                8 => {
                    // Server action on live connection
                    let idx = usize::from(cursor.u8().unwrap_or(0));
                    let act = cursor.u8().unwrap_or(0);
                    if !conns.is_empty() {
                        let key = *conns.keys().nth(idx % conns.len()).unwrap_or(&0);
                        if let Some(entry) = conns.get_mut(&key) {
                            match act % 5 {
                                0 => entry.conn.send(&ServerMsg::Ping),
                                1 => entry.conn.compress(),
                                2 => {
                                    entry.conn.greet();
                                    entry.welcomed = true;
                                }
                                3 => entry.conn.close(),
                                _ => entry.conn.abort(),
                            }
                        }
                    }
                    yield_steps(3).await;
                }
                _ => {
                    // Half-close or drop peer
                    let slot = usize::from(cursor.u8().unwrap_or(0)) % MAX_PEERS;
                    if (op & 0x80) != 0 {
                        if let Some(peer) = &mut peers[slot] {
                            peer.write = None;
                        }
                    } else {
                        peers[slot] = None;
                    }
                    yield_steps(3).await;
                }
            }

            assert!(
                pending.active_count() <= MAX_PENDING_CONNECTIONS,
                "WS pending count exceeded cap: {}",
                pending.active_count()
            );
            assert!(
                live.count() <= 64,
                "WS live connection count exceeded cap: {}",
                live.count()
            );
        }

        // Shutdown & deadline closure check.
        drop(accept_tx);
        drain_events(&mut conns, &mut next_player_id, 0x83);

        let deadline_span = HANDSHAKE_DEADLINE + HELLO_DEADLINE + Duration::from_secs(15);
        for _ in 0..8 {
            tokio::time::advance(deadline_span / 4).await;
            yield_steps(6).await;
            drain_events(&mut conns, &mut next_player_id, 0x83);
        }
        for (pid, entry) in &conns {
            assert!(
                entry.welcomed,
                "unwelcomed ws peer {pid} survived past handshake + hello + linger"
            );
        }

        for (_, entry) in std::mem::take(&mut conns) {
            entry.conn.abort();
        }
        for slot in &mut peers {
            *slot = None;
        }
        drop(pending);
        drop(events_tx);
        while events_rx.try_recv().is_ok() {}
        drop(deadlines);

        for _ in 0..6 {
            tokio::time::advance(Duration::from_secs(5)).await;
            yield_steps(8).await;
        }
        obs_rx.close();
        while let Some(join) = obs_rx.recv().await {
            if !join.is_finished() {
                join.abort();
            }
            if let Err(err) = join.await {
                assert!(!err.is_panic(), "ws transport task panicked: {err:?}");
            }
        }
    });
});

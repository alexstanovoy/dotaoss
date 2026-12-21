//! Deterministic end-to-end TCP server transport fuzzer over `tokio::io::duplex` and paused time.
//!
//! Drives `spawn_tcp_acceptor` -> `TCP_FIRST_BYTE_DEADLINE` -> `PendingAdmissions` ->
//! `Connection::spawn` -> `state::Conn` -> `Outbox` with zero OS sockets and zero wall-clock time.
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
    ClientMsg, Codec, DraftAction, HeroId, MAX_CLIENT_PAYLOAD_LEN, NavTarget, Order, PlayerId,
    QueueMode, Role, ServerMsg, SlotId, Tick, TickMode, Vec2, WIRE_PREAMBLE_MAGIC,
    encode_frame_to_vec, encode_preamble,
};
use dotaoss_wire::server::{
    Accepted, Acceptor, AdmissionDeadlines, Breach, Connection, HELLO_DEADLINE, InboundBudget,
    Linger, LiveConnections, MAX_PENDING_CONNECTIONS, MockSocketControl, NetEvent,
    PendingAdmissions, TCP_FIRST_BYTE_DEADLINE, Terms, spawn_tcp_acceptor,
};
use libfuzzer_sys::fuzz_target;
use tokio::io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf, ReadHalf, WriteHalf};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

const MAX_OPS: usize = 48;
const MAX_PEERS: usize = 8;
const MAX_CHUNK: usize = 2048;
const DUPLEX_CAPACITY: usize = 4096;
const BUILD_ID: [u8; 32] = [0x42; 32];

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
    match idx % 10 {
        0 => IpAddr::V4(Ipv4Addr::new(198, 51, 100, 1)),
        1 => IpAddr::V4(Ipv4Addr::new(198, 51, 100, 2)),
        2 => IpAddr::V6(Ipv4Addr::new(198, 51, 100, 1).to_ipv6_mapped()),
        3 => IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 1, 1, 0, 0, 0, 1)),
        4 => IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 1, 1, 0, 0, 0, 2)),
        5 => IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 1, 2, 0, 0, 0, 1)),
        6 => IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 2, 1, 0, 0, 0, 1)),
        7 => IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 3, 1, 0, 0, 0, 1)),
        8 => IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9)),
        _ => IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 4, 1, 0, 0, 0, 1)),
    }
}

struct PeerHalf {
    read: ReadHalf<DuplexStream>,
    write: Option<WriteHalf<DuplexStream>>,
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

fn build_client_frame(kind: u8, extra: &[u8]) -> Vec<u8> {
    match kind % 9 {
        0 => encode_frame_to_vec(&ClientMsg::hello(Role::Player, "fuzz", None)).unwrap_or_default(),
        1 => encode_frame_to_vec(&ClientMsg::hello(Role::Spectator, "watch", None))
            .unwrap_or_default(),
        2 => encode_frame_to_vec(&ClientMsg::Pong).unwrap_or_default(),
        3 => encode_frame_to_vec(&ClientMsg::Probe { id: 7 }).unwrap_or_default(),
        4 => encode_frame_to_vec(&ClientMsg::Compress(Codec::Deflate)).unwrap_or_default(),
        5 => encode_frame_to_vec(&ClientMsg::Order {
            seq: 1,
            unit: None,
            order: Order::Move {
                target: NavTarget::Pos(Vec2::from_ints(100, 100)),
            },
            seen: Some(Tick::new(1)),
            queue: QueueMode::Now,
        })
        .unwrap_or_default(),
        6 => encode_frame_to_vec(&ClientMsg::Draft(DraftAction::PickHero(
            HeroId::SHADOW_FIEND,
        )))
        .unwrap_or_default(),
        7 => {
            // Deliberate oversized length prefix (> MAX_CLIENT_PAYLOAD_LEN).
            let over = u32::try_from(MAX_CLIENT_PAYLOAD_LEN + 1).unwrap_or(u32::MAX);
            over.to_le_bytes().to_vec()
        }
        _ => {
            // Valid length prefix over arbitrary fuzz body (exercises Undecodable).
            let take = extra.len().min(MAX_CLIENT_PAYLOAD_LEN);
            let mut out = Vec::with_capacity(4 + take);
            out.extend_from_slice(&(take as u32).to_le_bytes());
            out.extend_from_slice(&extra[..take]);
            out
        }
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
        let idle_secs = cursor.u8().unwrap_or(0) % 6;
        let idle_timeout = (idle_secs > 0).then(|| Duration::from_secs(u64::from(idle_secs)));

        let (obs_tx, mut obs_rx) = mpsc::unbounded_channel();
        let deadlines =
            AdmissionDeadlines::from_handle(Handle::current()).with_task_observer(obs_tx);
        let pending =
            PendingAdmissions::start_with_deadlines(&deadlines).expect("pending admissions starts");
        let (events_tx, events_rx) = std_mpsc::channel();
        let (accept_tx, accept_rx) = mpsc::unbounded_channel();

        spawn_tcp_acceptor(
            DuplexAcceptor { rx: accept_rx },
            events_tx.clone(),
            pending.clone(),
            &deadlines,
        )
        .expect("spawn tcp acceptor");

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
                                                rejoin: dotaoss_proto::SeatKey([1; 32]),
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
                                                rejoin: dotaoss_proto::SeatKey([2; 32]),
                                            });
                                        }
                                        2 => {
                                            entry.conn.close();
                                        }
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
                                    "Oversized breach reported length <= limit: {len}"
                                );
                            }
                            if let Breach::BuildMismatch { theirs } = breach {
                                assert_ne!(
                                    theirs, BUILD_ID,
                                    "BuildMismatch reported matching build_id"
                                );
                            }
                            conns.remove(&pid.0);
                        }
                        NetEvent::Disconnected(pid) => {
                            conns.remove(&pid.0);
                        }
                        NetEvent::ListenerFailed(failure) => {
                            panic!("unexpected tcp listener failure: {failure}");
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
                    // Send raw bytes
                    let slot = usize::from(cursor.u8().unwrap_or(0)) % MAX_PEERS;
                    let bytes = cursor.slice(MAX_CHUNK).unwrap_or(&[]);
                    if let Some(peer) = &mut peers[slot]
                        && let Some(w) = &mut peer.write
                    {
                        let _ = try_write_nonblocking(w, bytes).await;
                    }
                    yield_steps(3).await;
                }
                2 => {
                    // Send valid or mismatched 40-byte preamble
                    let slot = usize::from(cursor.u8().unwrap_or(0)) % MAX_PEERS;
                    let flags = cursor.u8().unwrap_or(0);
                    let mut id = BUILD_ID;
                    if (flags & 1) != 0 {
                        id[0] ^= 0xff;
                    }
                    let preamble = encode_preamble(WIRE_PREAMBLE_MAGIC, id);
                    let split = usize::from(flags >> 1) % (preamble.len() + 1);
                    if let Some(peer) = &mut peers[slot]
                        && let Some(w) = &mut peer.write
                    {
                        let _ = try_write_nonblocking(w, &preamble[..split]).await;
                        if (flags & 2) == 0 && split < preamble.len() {
                            yield_steps(2).await;
                            let _ = try_write_nonblocking(w, &preamble[split..]).await;
                        }
                    }
                    yield_steps(3).await;
                }
                3 => {
                    // Send structured or adversarial framed ClientMsg
                    let slot = usize::from(cursor.u8().unwrap_or(0)) % MAX_PEERS;
                    let kind = cursor.u8().unwrap_or(0);
                    let extra = cursor.slice(128).unwrap_or(&[]);
                    let frame = build_client_frame(kind, extra);
                    if let Some(peer) = &mut peers[slot]
                        && let Some(w) = &mut peer.write
                    {
                        let _ = try_write_nonblocking(w, &frame).await;
                    }
                    yield_steps(3).await;
                }
                4 => {
                    // Client drains server bytes (read credit)
                    let slot = usize::from(cursor.u8().unwrap_or(0)) % MAX_PEERS;
                    let credit = usize::from(cursor.u16().unwrap_or(512)).min(4096);
                    if let Some(peer) = &mut peers[slot] {
                        let _ = try_read_nonblocking(&mut peer.read, credit).await;
                    }
                    yield_steps(2).await;
                }
                5 => {
                    // Advance virtual time
                    let ms = u64::from(cursor.u16().unwrap_or(100) % 12_000).max(1);
                    tokio::time::advance(Duration::from_millis(ms)).await;
                    yield_steps(6).await;
                }
                6 => {
                    // Server adopts pending connections and reacts to messages
                    let auto_mode = cursor.u8().unwrap_or(0);
                    drain_events(&mut conns, &mut next_player_id, auto_mode);
                    yield_steps(3).await;
                }
                7 => {
                    // Server action on an existing connection
                    let idx = usize::from(cursor.u8().unwrap_or(0));
                    let act = cursor.u8().unwrap_or(0);
                    if !conns.is_empty() {
                        let key = *conns.keys().nth(idx % conns.len()).unwrap_or(&0);
                        if let Some(entry) = conns.get_mut(&key) {
                            match act % 6 {
                                0 => entry.conn.send(&ServerMsg::Ping),
                                1 => entry.conn.compress(),
                                2 => {
                                    entry.conn.greet();
                                    entry.welcomed = true;
                                }
                                3 => {
                                    entry.conn.seat();
                                    entry.welcomed = true;
                                }
                                4 => entry.conn.close(),
                                _ => entry.conn.abort(),
                            }
                        }
                    }
                    yield_steps(3).await;
                }
                8 => {
                    // Client half-close write
                    let slot = usize::from(cursor.u8().unwrap_or(0)) % MAX_PEERS;
                    if let Some(peer) = &mut peers[slot] {
                        peer.write = None;
                    }
                    yield_steps(3).await;
                }
                _ => {
                    // Drop client peer
                    let slot = usize::from(cursor.u8().unwrap_or(0)) % MAX_PEERS;
                    peers[slot] = None;
                    yield_steps(3).await;
                }
            }

            assert!(
                pending.active_count() <= MAX_PENDING_CONNECTIONS,
                "pending count exceeded cap: {}",
                pending.active_count()
            );
            assert!(
                live.count() <= 64,
                "live connection count exceeded cap: {}",
                live.count()
            );
        }

        // Shutdown phase: stop accepting, verify every unwelcomed peer closes by its deadline.
        drop(accept_tx);
        drain_events(&mut conns, &mut next_player_id, 0x83);

        // Advance well past first-byte (2s) + hello (10s) + linger (1s) + margin.
        let deadline_span = TCP_FIRST_BYTE_DEADLINE + HELLO_DEADLINE + Duration::from_secs(15);
        for _ in 0..8 {
            tokio::time::advance(deadline_span / 4).await;
            yield_steps(6).await;
            drain_events(&mut conns, &mut next_player_id, 0x83);
        }
        for (pid, entry) in &conns {
            assert!(
                entry.welcomed,
                "unwelcomed tcp peer {pid} survived past deadline + linger"
            );
        }

        // Clean teardown so every spawned transport task exits and can be checked for panics.
        for (_, entry) in conns.drain_filter_compat() {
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
                assert!(!err.is_panic(), "tcp transport task panicked: {err:?}");
            }
        }
    });
});

trait DrainMap<K, V> {
    fn drain_filter_compat(&mut self) -> Vec<(K, V)>;
}

impl<K: Ord, V> DrainMap<K, V> for BTreeMap<K, V> {
    fn drain_filter_compat(&mut self) -> Vec<(K, V)> {
        std::mem::take(self).into_iter().collect()
    }
}

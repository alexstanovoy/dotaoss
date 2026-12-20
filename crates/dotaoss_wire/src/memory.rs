//! Caller-driven in-memory links and deterministic [`FaultPipe`] without OS sockets,
//! worker threads, or wall-clock time (`MonoTime(u64)` only).

use std::io;
use std::net::IpAddr;
use std::time::Duration;

use dotaoss_proto::{
    ClientMsg, PlayerId, ServerMsg, WIRE_PREAMBLE_MAGIC, encode_frame_to_vec, encode_preamble,
};

use crate::MonoTime;
use crate::client::Stream;
use crate::server::{Conn, Connection, HELLO_DEADLINE, NetEvent, Terms};

/// Ordered in-memory client/server byte link driven strictly by [`MonoTime`].
pub struct Link {
    pub server: Conn,
    client: Stream,
}

impl Link {
    /// Create a connected server/client link pair starting at virtual time `now`.
    pub fn pair(id: PlayerId, terms: &Terms<'_>, now: MonoTime) -> io::Result<(Connection, Self)> {
        Self::pair_with(id, None, terms, now, HELLO_DEADLINE)
    }

    /// Create a pair with an optional synthetic peer address and custom Hello window.
    pub fn pair_with(
        id: PlayerId,
        peer: Option<IpAddr>,
        terms: &Terms<'_>,
        now: MonoTime,
        hello_window: Duration,
    ) -> io::Result<(Connection, Self)> {
        let (connection, server) = Connection::in_memory_with(id, peer, terms, now, hello_window)?;
        Ok((
            connection,
            Self {
                server,
                client: Stream::new(terms.build_id),
            },
        ))
    }

    /// Receive at most one decoded message. Partial writes leave remaining bytes buffered.
    pub fn recv(&mut self, now: MonoTime) -> io::Result<Option<ServerMsg>> {
        if let Some(message) = self.client.next(&mut &[][..])? {
            return Ok(Some(message));
        }
        while let Some(mut bytes) = self.server.poll_transmit(now)? {
            let offered = bytes.len();
            let message = self.client.next(&mut bytes)?;
            let taken = offered.saturating_sub(bytes.len());
            self.server.written(taken)?;
            if message.is_some() {
                return Ok(message);
            }
        }
        Ok(None)
    }
}

/// Deterministic fault-injecting pipe over [`Link`] supporting RST, split/coalesced frames,
/// stalls/idle timeouts, truncated/malformed bytes, independent half-close, floods/oversize/
/// deflate-bombs, slow-peer outbox backpressure/eviction, and fresh-pipe reconnects.
pub struct FaultPipe {
    pub link: Link,
    up_buf: Vec<u8>,
    down_buf: Vec<u8>,
    up_stall_until: MonoTime,
    up_max_chunk: Option<usize>,
    down_max_chunk: Option<usize>,
    up_eof: bool,
    down_eof: bool,
}

impl FaultPipe {
    pub fn new(link: Link) -> Self {
        Self {
            link,
            up_buf: Vec::new(),
            down_buf: Vec::new(),
            up_stall_until: MonoTime::ZERO,
            up_max_chunk: None,
            down_max_chunk: None,
            up_eof: false,
            down_eof: false,
        }
    }

    pub fn pair(
        id: PlayerId,
        peer: Option<IpAddr>,
        terms: &Terms<'_>,
        now: MonoTime,
        hello_window: Duration,
    ) -> io::Result<(Connection, Self)> {
        let (conn, link) = Link::pair_with(id, peer, terms, now, hello_window)?;
        Ok((conn, Self::new(link)))
    }

    /// Queue the 40-byte wire preamble upstream (valid or mismatched `build_id`).
    pub fn queue_preamble(&mut self, build_id: [u8; 32]) {
        if !self.up_eof {
            self.up_buf
                .extend_from_slice(&encode_preamble(WIRE_PREAMBLE_MAGIC, build_id));
        }
    }

    /// Encode and queue one [`ClientMsg`] frame upstream (coalescing with buffered bytes).
    pub fn queue_msg(&mut self, msg: &ClientMsg) -> io::Result<()> {
        if self.up_eof {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let frame = encode_frame_to_vec(msg)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        self.up_buf.extend_from_slice(&frame);
        Ok(())
    }

    /// Queue raw arbitrary bytes upstream (truncated frames, malformed payloads, bad preambles).
    pub fn queue_raw_up(&mut self, bytes: &[u8]) {
        if !self.up_eof {
            self.up_buf.extend_from_slice(bytes);
        }
    }

    /// Inject raw bytes directly into the client's downstream receive stream (e.g. deflate bomb).
    pub fn inject_raw_down(&mut self, bytes: &[u8]) {
        self.down_buf.extend_from_slice(bytes);
    }

    /// Limit upstream delivery per [`Self::pump_up`] step (`Some(n)` splits frames across boundaries).
    pub fn set_up_chunk_limit(&mut self, max_bytes: Option<usize>) {
        self.up_max_chunk = max_bytes.map(|n| n.max(1));
    }

    /// Limit downstream reads per [`Self::recv`] step (`Some(n)` splits frames across boundaries).
    pub fn set_down_chunk_limit(&mut self, max_bytes: Option<usize>) {
        self.down_max_chunk = max_bytes.map(|n| n.max(1));
    }

    /// Hold upstream delivery silent until `until` (for virtual-tick stalls & idle timeout tests).
    pub fn stall_up_until(&mut self, until: MonoTime) {
        self.up_stall_until = until;
    }

    /// Half-close the client->server write direction while keeping server->client reads open.
    pub fn half_close_write(&mut self) -> Option<NetEvent> {
        self.up_eof = true;
        if self.up_buf.is_empty() {
            self.link.server.disconnect()
        } else {
            None
        }
    }

    /// Half-close the server->client read direction (client stops draining server frames).
    pub fn half_close_read(&mut self) {
        self.down_eof = true;
    }

    /// Sudden TCP RST / drop: discards both buffers and disconnects immediately.
    pub fn rst(&mut self) -> Option<NetEvent> {
        self.up_eof = true;
        self.down_eof = true;
        self.up_buf.clear();
        self.down_buf.clear();
        self.link.server.disconnect()
    }

    /// Whether buffered upstream bytes remain undelivered.
    pub fn has_pending_up(&self) -> bool {
        !self.up_buf.is_empty()
    }

    /// Deliver up to one upstream chunk or frame into the server at virtual time `now`.
    pub fn pump_up(&mut self, now: MonoTime) -> Option<NetEvent> {
        if let Some(ev) = self.link.server.on_timeout(now) {
            self.up_buf.clear();
            return Some(ev);
        }
        if self.link.server.is_closed() {
            self.up_buf.clear();
            return None;
        }
        if now < self.up_stall_until {
            return None;
        }
        if self.up_buf.is_empty() {
            return if self.up_eof {
                self.link.server.disconnect()
            } else {
                None
            };
        }
        let limit = self
            .up_max_chunk
            .map_or(self.up_buf.len(), |n| n.min(self.up_buf.len()));
        let mut slice = self.up_buf.get(..limit).unwrap_or_default();
        let event = self.link.server.receive(now, &mut slice);
        let consumed = limit.saturating_sub(slice.len());
        self.up_buf.drain(..consumed);
        if self.link.server.is_closed() {
            self.up_buf.clear();
        }
        if event.is_some() {
            return event;
        }
        if self.up_eof && self.up_buf.is_empty() {
            return self.link.server.disconnect();
        }
        None
    }

    /// Receive at most one decoded [`ServerMsg`] downstream, honoring half-close and splits.
    pub fn recv(&mut self, now: MonoTime) -> io::Result<Option<ServerMsg>> {
        if self.down_eof {
            return Ok(None);
        }
        loop {
            if !self.down_buf.is_empty() {
                let mut slice = self.down_buf.as_slice();
                let decoded = self.link.client.next(&mut slice)?;
                let consumed = self.down_buf.len().saturating_sub(slice.len());
                self.down_buf.drain(..consumed);
                if decoded.is_some() {
                    return Ok(decoded);
                }
            } else if let Some(msg) = self.link.client.next(&mut &[][..])? {
                return Ok(Some(msg));
            }
            let Some(bytes) = self.link.server.poll_transmit(now)? else {
                return Ok(None);
            };
            let take = self
                .down_max_chunk
                .map_or(bytes.len(), |n| n.min(bytes.len()));
            if let Some(chunk) = bytes.get(..take) {
                self.down_buf.extend_from_slice(chunk);
            }
            self.link.server.written(take)?;
        }
    }
}

/// Encode a `ServerMsg::Compressed` raw DEFLATE bomb expanding to `uncompressed_zeros` zero bytes.
pub fn encode_deflate_bomb_frame(uncompressed_zeros: usize) -> io::Result<Vec<u8>> {
    let raw = miniz_oxide::deflate::compress_to_vec(&vec![0u8; uncompressed_zeros], 6);
    encode_frame_to_vec(&ServerMsg::Compressed(raw))
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;
    use std::sync::Arc;
    use std::sync::atomic::AtomicU32;
    use std::sync::mpsc;

    use super::*;
    use crate::server::{Breach, HELLO_DEADLINE, InboundBudget, Linger, LiveConnections};
    use dotaoss_proto::{ClientMsg, MAX_PAYLOAD_LEN, PlayerId, Role, ServerMsg};

    const TEST_BUILD: [u8; 32] = [0x5A; 32];

    struct Fixture {
        _rx: mpsc::Receiver<NetEvent>,
        tx: mpsc::Sender<NetEvent>,
        inbound: InboundBudget,
        tick: Arc<AtomicU32>,
        live: LiveConnections,
    }

    impl Fixture {
        fn new() -> Self {
            let (tx, _rx) = mpsc::channel();
            Self {
                _rx,
                tx,
                inbound: InboundBudget::default(),
                tick: Arc::new(AtomicU32::new(0)),
                live: LiveConnections::default(),
            }
        }

        fn terms(&self, idle_timeout: Option<Duration>) -> Terms<'_> {
            Terms {
                events: &self.tx,
                inbound: &self.inbound,
                idle_timeout,
                messages_per_sec: NonZeroU32::new(60).expect("nonzero"),
                world_tick: &self.tick,
                live: &self.live,
                linger: &Linger::SERVED,
                build_id: TEST_BUILD,
            }
        }
    }

    #[test]
    fn fault_pipe_handles_split_and_coalesced_frames() {
        let now = MonoTime::ZERO;
        let fx = Fixture::new();
        let (conn, mut pipe) =
            FaultPipe::pair(PlayerId(1), None, &fx.terms(None), now, HELLO_DEADLINE).expect("pair");
        pipe.queue_preamble(TEST_BUILD);
        pipe.queue_msg(&ClientMsg::hello(Role::Player, "split", None))
            .expect("queue hello");
        pipe.set_up_chunk_limit(Some(3));

        let mut hello = None;
        while pipe.has_pending_up() {
            if let Some(ev) = pipe.pump_up(now) {
                hello = Some(ev);
            }
        }
        match hello {
            Some(NetEvent::Msg(PlayerId(1), q)) => {
                assert!(matches!(q.into_message(), ClientMsg::Hello { .. }));
            }
            _ => panic!("expected Hello message"),
        }
        conn.greet();

        // Coalesced upstream frames delivered in 3-byte chunks after greeting.
        pipe.queue_msg(&ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(
            true,
        )))
        .expect("queue ready");
        pipe.queue_msg(&ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(
            false,
        )))
        .expect("queue unready");
        let mut after = Vec::new();
        while pipe.has_pending_up() {
            if let Some(ev) = pipe.pump_up(now) {
                after.push(ev);
            }
        }
        assert_eq!(after.len(), 2);
        let mut iter = after.into_iter();
        match iter.next() {
            Some(NetEvent::Msg(PlayerId(1), q)) => {
                assert!(matches!(
                    q.into_message(),
                    ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(true))
                ));
            }
            _ => panic!("expected SetReady(true) message"),
        }
        match iter.next() {
            Some(NetEvent::Msg(PlayerId(1), q)) => {
                assert!(matches!(
                    q.into_message(),
                    ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(false))
                ));
            }
            _ => panic!("expected SetReady(false) message"),
        }

        // Coalesced downstream frames read in 5-byte chunks.
        conn.send(&ServerMsg::Echo { id: 1 });
        conn.send(&ServerMsg::Echo { id: 2 });
        pipe.set_down_chunk_limit(Some(5));
        assert!(matches!(
            pipe.recv(now).expect("r1"),
            Some(ServerMsg::Echo { id: 1 })
        ));
        assert!(matches!(
            pipe.recv(now).expect("r2"),
            Some(ServerMsg::Echo { id: 2 })
        ));
        assert!(pipe.recv(now).expect("r3").is_none());
    }

    #[test]
    fn fault_pipe_stalls_then_idle_drops_at_virtual_time() {
        let t0 = MonoTime::ZERO;
        let idle = Duration::from_secs(5);
        let fx = Fixture::new();
        let (_conn, mut pipe) =
            FaultPipe::pair(PlayerId(2), None, &fx.terms(Some(idle)), t0, HELLO_DEADLINE)
                .expect("pair");
        pipe.queue_preamble(TEST_BUILD);
        pipe.queue_msg(&ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(
            true,
        )))
        .expect("queue ready");
        pipe.stall_up_until(t0 + Duration::from_secs(10));

        assert!(pipe.pump_up(t0 + Duration::from_secs(4)).is_none());
        let drop_ev = pipe.pump_up(t0 + idle);
        assert!(matches!(drop_ev, Some(NetEvent::Disconnected(PlayerId(2)))));
    }

    #[test]
    fn fault_pipe_half_close_oversize_and_deflate_bomb_rejected() {
        let t0 = MonoTime::ZERO;
        let fx = Fixture::new();
        let (conn, mut pipe) =
            FaultPipe::pair(PlayerId(3), None, &fx.terms(None), t0, HELLO_DEADLINE).expect("pair");
        // Half-close write notifies server while still letting client drain queued server reply.
        conn.send(&ServerMsg::Echo { id: 9 });
        let ev = pipe.half_close_write();
        assert!(matches!(ev, Some(NetEvent::Disconnected(PlayerId(3)))));
        assert!(matches!(
            pipe.recv(t0).expect("recv"),
            Some(ServerMsg::Echo { id: 9 })
        ));

        // Deflate bomb expanding past MAX_PAYLOAD_LEN fails downstream decode cleanly.
        let bomb = encode_deflate_bomb_frame(MAX_PAYLOAD_LEN + 1024).expect("encode bomb");
        pipe.inject_raw_down(&bomb);
        let err = pipe.recv(t0).expect_err("deflate bomb must fail");
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);

        // Oversized upstream length prefix triggers Breach::Oversized immediately.
        let (_c2, mut bad) =
            FaultPipe::pair(PlayerId(4), None, &fx.terms(None), t0, HELLO_DEADLINE).expect("pair2");
        bad.queue_preamble(TEST_BUILD);
        bad.queue_raw_up(&u32::MAX.to_le_bytes());
        let mut breach = None;
        while bad.has_pending_up() {
            if let Some(ev) = bad.pump_up(t0) {
                breach = Some(ev);
                break;
            }
        }
        assert!(matches!(
            breach,
            Some(NetEvent::Breached(PlayerId(4), Breach::Oversized { .. }))
        ));
    }
}

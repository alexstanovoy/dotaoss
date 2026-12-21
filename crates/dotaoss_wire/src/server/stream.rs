//! What a connection's async tasks read frames from and write frames to: a TCP
//! stream, or a WebSocket served beside it. Everything above (Hello, seats,
//! pings, the idle timeout, coming back, refusals and the allowance) is the
//! same for both.

use std::fmt;
use std::io;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use dotaoss_proto::build_id_short_hex;
use tokio::runtime::Handle;
use tokio::sync::watch;

use crate::server::admission_deadlines::{TaskClock, TaskObserver};
use crate::server::conn::{HelloWindow, Receiver};
use crate::server::{NetEvent, OutboxReader};

/// The kernel send buffer of one connection, in bytes: about four Map2 snapshots (3.3-3.8 KB
/// each).
pub const SEND_BUFFER_BYTES: usize = 16 * 1024;

/// How a peer broke the protocol. It is heard from no more, and its
/// connection is closed rather than reset: dialing again would not mend it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Breach {
    /// A frame announced more than a client may send: `len` bytes of payload
    /// over TCP, of message over a WebSocket.
    Oversized { len: usize },
    /// Bytes that are no frame: a WebSocket text message, or a binary one
    /// whose length prefix disagrees with its size.
    Unframed,
    /// A frame whose payload decodes to no message.
    Undecodable,
    /// More messages than the connection's allowance.
    Flood,
    /// The peer's 40-byte raw wire preamble carried a different `BUILD_ID`.
    BuildMismatch { theirs: [u8; 32] },
    /// The consumer has not drained this peer's or the server's bounded data queue.
    InputBacklog,
}

impl fmt::Display for Breach {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Breach::Oversized { len } => write!(
                f,
                "announced a frame of {len} bytes, more than a client may send"
            ),
            Breach::Unframed => write!(f, "sent bytes that are no frame"),
            Breach::Undecodable => write!(f, "sent an undecodable message"),
            Breach::Flood => write!(f, "sent more messages than its allowance"),
            Breach::BuildMismatch { theirs } => {
                write!(f, "build mismatch: peer {}", build_id_short_hex(theirs))
            }
            Breach::InputBacklog => write!(f, "reached the queued client message limit"),
        }
    }
}

/// Why a peer will be read from no more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadEnd {
    /// It hung up, broke the connection or sent nothing for the idle timeout.
    Gone,
    /// It broke the protocol.
    Breach(Breach),
}

/// Context passed into [`FrameStream::spawn_tasks`] when adopting a peer onto the server's
/// single `tokio` runtime.
pub struct SpawnContext {
    pub(crate) runtime: Handle,
    pub(crate) clock: TaskClock,
    pub(crate) task_observer: Option<TaskObserver>,
    pub(crate) events: Sender<NetEvent>,
    pub(crate) receiver: Receiver,
    pub(crate) outbox: OutboxReader,
    pub(crate) hello: Arc<HelloWindow>,
    pub(crate) abort_rx: watch::Receiver<bool>,
    pub(crate) idle_timeout: Option<Duration>,
    pub(crate) build_id: [u8; 32],
}

/// One peer's transport: whole frames in and out, driven asynchronously on the server's `tokio`
/// runtime with zero per-connection OS threads.
pub trait FrameStream: Send {
    /// Spawns the async read and write tasks for this transport onto `ctx.runtime`.
    fn spawn_tasks(self: Box<Self>, ctx: SpawnContext) -> io::Result<()>;

    /// The address the peer connects from, for the bounds per source; none when the transport
    /// cannot tell, and all such peers count as one source.
    fn peer(&self) -> Option<IpAddr> {
        None
    }
}

/// Test-only synchronous frame sink used by `OutboxReader::run_test_writer`.
#[cfg(any(test, feature = "test-support"))]
pub trait TestFrameSink: Send {
    fn send_preamble(&mut self, preamble: [u8; dotaoss_proto::PREAMBLE_LEN]) -> io::Result<()>;
    fn send_frames(&mut self, frames: Vec<u8>) -> io::Result<()>;
    fn hang_up(&mut self);
    fn shut_read(&mut self);
}

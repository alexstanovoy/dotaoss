//! How a client talks to a server: the [`Transport`] a session reads from and
//! writes to. The socket implementations live in the native socket driver and are
//! left out when compiling for the browser.

use std::time::Duration;

use dotaoss_proto::{ClientMsg, ServerMsg};

/// How long a socket transport waits on the server before it takes the
/// connection for broken, by default. The server pings every second, so five
/// seconds of silence is a dead link, not a quiet lobby.
pub const DEFAULT_IO_TIMEOUT: Duration = Duration::from_secs(5);

/// A framed connection to a match server.
pub trait Transport {
    /// Reads the next server message, or no message after a clean close.
    fn recv(&mut self) -> std::io::Result<Option<ServerMsg>>;

    fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()>;

    /// Time spent waiting on the socket since the last call, for the caller's
    /// own timing; none for a transport that does not measure it.
    fn take_receive_wait(&mut self) -> Option<Duration> {
        None
    }

    /// Whether this transport crosses a real network link and should ask the server for
    /// stream compression (`ClientMsg::Compress(Codec::Deflate)`) by default after `Hello`.
    /// In-memory transports return `false`.
    fn wants_compression(&self) -> bool {
        false
    }
}

/// A receive with a bounded wait. None means the interval expired.
/// EOF and broken connections return errors.
pub trait TimedTransport: Transport {
    fn recv_timeout(&mut self, wait: Duration) -> std::io::Result<Option<ServerMsg>>;
}

/// Hands the first seat's already-consumed MatchStart to the session exactly
/// once. Every other seat reads its own untouched stream.
pub struct LobbyLink<T> {
    link: T,
    start: Option<Box<dotaoss_proto::MatchInfo>>,
}

impl<T> LobbyLink<T> {
    pub fn resume(
        connections: Vec<(T, crate::Seated)>,
        info: dotaoss_proto::MatchInfo,
    ) -> Vec<(Self, crate::Seated)> {
        let mut start = Some(Box::new(info));
        connections
            .into_iter()
            .map(|(link, seat)| {
                (
                    Self {
                        link,
                        start: start.take(),
                    },
                    seat,
                )
            })
            .collect()
    }
}

impl<T: Transport> Transport for LobbyLink<T> {
    fn recv(&mut self) -> std::io::Result<Option<ServerMsg>> {
        match self.start.take() {
            Some(info) => Ok(Some(ServerMsg::MatchStart { info })),
            None => self.link.recv(),
        }
    }

    fn send(&mut self, message: &ClientMsg) -> std::io::Result<()> {
        self.link.send(message)
    }

    fn take_receive_wait(&mut self) -> Option<Duration> {
        self.link.take_receive_wait()
    }

    fn wants_compression(&self) -> bool {
        self.link.wants_compression()
    }
}

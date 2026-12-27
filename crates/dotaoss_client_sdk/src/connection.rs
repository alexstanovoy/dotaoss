//! Bind the wire driver to this build's catalogue and the session's errors.
//! Keep the existing entry points for callers and the bot play loop.

pub mod lobby;

use dotaoss_core::rules;
use dotaoss_proto::{HeroId, Role, SeatKey};
use dotaoss_wire::{Build, ClientConfig, Greeting, HandshakeError, Transport};

use crate::lobby::{Lobby, Seated};
use crate::session::SessionError;

impl dotaoss_wire::latency::OrderDelaySource for crate::ClientSession {
    fn order_delay(&self) -> Option<u32> {
        self.order_delay().map(dotaoss_proto::Ticks::count)
    }
}

pub struct Rules;

impl Build for Rules {
    fn config() -> ClientConfig {
        ClientConfig {
            build_id: dotaoss_core::BUILD_ID,
        }
    }
}

/// A name the server would show as it is (cut to its length): 1 to
/// [`rules::MAX_ANNOUNCED_NAME_BYTES`] bytes, trimmed, of text that keeps
/// the chat's character rules ([`dotaoss_core::name_fault`]).
fn validate_name(name: &str) -> std::io::Result<()> {
    match dotaoss_core::name_fault(name) {
        None => Ok(()),
        Some(fault) => Err(std::io::Error::other(format!(
            "client name {name:?} is unfit ({fault:?}): 1 to {} bytes, trimmed, without \
control, bidi or invisible characters",
            rules::MAX_ANNOUNCED_NAME_BYTES
        ))),
    }
}

fn validate_agent(agent: &str) -> std::io::Result<()> {
    if dotaoss_proto::valid_version(agent) {
        Ok(())
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "client agent {agent:?} is unfit: 1 to {} bytes of trimmed printable ASCII",
                dotaoss_proto::MAX_VERSION_LEN
            ),
        ))
    }
}

fn greeting(
    role: Role,
    name: &str,
    agent: Option<&str>,
    key: Option<SeatKey>,
) -> std::io::Result<Greeting> {
    validate_name(name)?;
    if let Some(agent) = agent {
        validate_agent(agent)?;
    }
    Ok(Greeting {
        role,
        name: name.into(),
        key,
        agent: agent.map(str::to_owned),
    })
}

fn as_session_error(error: HandshakeError) -> std::io::Error {
    match error {
        HandshakeError::Io(err) => err,
        HandshakeError::BuildMismatch { ours, theirs } => {
            std::io::Error::other(SessionError::BuildMismatch { ours, theirs })
        }
        HandshakeError::Refused(reason) => std::io::Error::other(SessionError::Refused(reason)),
        other => std::io::Error::other(other),
    }
}

/// Takes a seat: says hello (with the key a server with reserved seats asks
/// for), waits for the welcome, picks `hero` and says ready.
pub fn join(
    transport: &mut impl Transport,
    name: &str,
    hero: HeroId,
    key: Option<SeatKey>,
) -> std::io::Result<Seated> {
    join_with_agent(transport, name, None, hero, key)
}

/// As [`join`], reporting an optional client `agent` tag.
pub fn join_with_agent(
    transport: &mut impl Transport,
    name: &str,
    agent: Option<&str>,
    hero: HeroId,
    key: Option<SeatKey>,
) -> std::io::Result<Seated> {
    Rules::config()
        .join(transport, greeting(Role::Bot, name, agent, key)?, hero)
        .map_err(as_session_error)
}

/// Says hello and waits for the welcome, answering pings meanwhile; what the
/// lobby phase has told so far comes back. A spectator takes no seat, so its
/// lobby has none.
pub fn greet(
    transport: &mut impl Transport,
    role: Role,
    name: &str,
    key: Option<SeatKey>,
) -> std::io::Result<Lobby> {
    greet_with_agent(transport, role, name, None, key)
}

/// As [`greet`], reporting an optional client `agent` tag.
pub fn greet_with_agent(
    transport: &mut impl Transport,
    role: Role,
    name: &str,
    agent: Option<&str>,
    key: Option<SeatKey>,
) -> std::io::Result<Lobby> {
    let welcome = Rules::config()
        .greet(transport, greeting(role, name, agent, key)?)
        .map_err(as_session_error)?;
    Ok(Lobby {
        me: Some(welcome.player),
        slot: welcome.slot,
        rejoin: welcome.slot.map(|_| welcome.rejoin),
        tick_rate: welcome.tick_rate,
        mode: Some(welcome.mode),
        ..Default::default()
    })
}

#[cfg(all(target_arch = "wasm32", feature = "web"))]
pub mod web {
    use std::task::Waker;
    use std::time::Duration;

    use dotaoss_proto::{ClientMsg, ServerMsg};
    use dotaoss_wire::{LinkEnd, LiveLink};

    /// A live match over a browser WebSocket bound to this build's [`dotaoss_core::BUILD_ID`].
    pub struct WebSocketLink(dotaoss_wire::WebSocketLink);

    impl WebSocketLink {
        /// Starts connecting to `url` with this build's raw 40-byte preamble.
        pub fn connect(url: &str) -> std::io::Result<Self> {
            dotaoss_wire::WebSocketLink::connect(url, dotaoss_core::BUILD_ID).map(Self)
        }
    }

    impl LiveLink for WebSocketLink {
        fn set_waker(&mut self, waker: Waker) {
            self.0.set_waker(waker);
        }
        fn poll(&mut self) -> Vec<ServerMsg> {
            self.0.poll()
        }
        fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
            self.0.send(msg)
        }
        fn is_closed(&self) -> bool {
            self.0.is_closed()
        }
        fn is_connecting(&self) -> bool {
            self.0.is_connecting()
        }
        fn ending(&self) -> Option<LinkEnd> {
            self.0.ending()
        }
        fn away(&self) -> Option<Duration> {
            self.0.away()
        }
        fn is_redialing(&self) -> bool {
            self.0.is_redialing()
        }
        fn ping(&self) -> Option<Duration> {
            self.0.ping()
        }
        fn pending_orders(&self) -> usize {
            self.0.pending_orders()
        }
        fn order_latency(&self) -> Option<Duration> {
            self.0.order_latency()
        }
    }
}

#[cfg(all(feature = "transport", not(target_arch = "wasm32")))]
pub mod socket {
    use super::*;
    use dotaoss_proto::{ClientMsg, ServerMsg};
    use dotaoss_wire::{DEFAULT_IO_TIMEOUT, Redial};
    use std::io;
    use std::time::Duration;

    #[cfg(feature = "websocket")]
    pub use dotaoss_wire::TlsConfig;
    pub use dotaoss_wire::{Endpoint, open_tcp};
    pub type Net = dotaoss_wire::Net<Rules>;

    /// A blocking connection with the local build's catalogue and bot entry points.
    pub struct Link(dotaoss_wire::Link);

    impl Transport for Link {
        fn send(&mut self, msg: &ClientMsg) -> io::Result<()> {
            self.0.send(msg)
        }
        fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
            self.0.recv()
        }
        fn take_receive_wait(&mut self) -> Option<Duration> {
            self.0.take_receive_wait()
        }
    }

    impl Link {
        pub fn connect(address: &str, timeout: Duration) -> io::Result<Self> {
            Self::open(Endpoint::parse(address)?, timeout)
        }

        pub fn open(endpoint: Endpoint, timeout: Duration) -> io::Result<Self> {
            dotaoss_wire::Link::open(endpoint, timeout, Rules::config()).map(Self)
        }

        pub fn with_redial(self, policy: Redial) -> Self {
            Self(self.0.with_redial(policy))
        }

        /// Connects and takes a seat, as [`join`] does.
        pub fn join(
            address: &str,
            name: &str,
            hero: HeroId,
            key: Option<SeatKey>,
        ) -> std::io::Result<(Self, Seated)> {
            Self::join_with_timeout(address, name, hero, key, DEFAULT_IO_TIMEOUT)
        }

        /// Connects with one timeout for establishing and using the connection,
        /// and takes a seat.
        pub fn join_with_timeout(
            address: &str,
            name: &str,
            hero: HeroId,
            key: Option<SeatKey>,
            timeout: Duration,
        ) -> std::io::Result<(Self, Seated)> {
            Self::join_with_redial(address, name, hero, key, timeout, Redial::DEFAULT)
        }

        /// Connects with one timeout for establishing and using the connection,
        /// dialing again after a break by `redial`, and takes a seat.
        pub fn join_with_redial(
            address: &str,
            name: &str,
            hero: HeroId,
            key: Option<SeatKey>,
            timeout: Duration,
            redial: Redial,
        ) -> std::io::Result<(Self, Seated)> {
            let endpoint = Endpoint::parse(address)?;
            Self::join_at(endpoint, name, hero, key, timeout, redial)
        }

        /// Connects to `endpoint`, as [`Link::join_with_redial`] does.
        pub fn join_at(
            endpoint: Endpoint,
            name: &str,
            hero: HeroId,
            key: Option<SeatKey>,
            timeout: Duration,
            redial: Redial,
        ) -> std::io::Result<(Self, Seated)> {
            validate_name(name)?;
            let mut link = Self::open(endpoint, timeout)?.with_redial(redial);
            let seated = join(&mut link, name, hero, key)?;
            Ok((link, seated))
        }
    }
}

#[cfg(all(feature = "tokio", not(target_arch = "wasm32")))]
pub mod async_link {
    use std::io;
    use std::time::Duration;

    use dotaoss_proto::{ClientMsg, Role, SeatKey, ServerMsg};

    use super::{Rules, as_session_error, greeting};
    use crate::lobby::Lobby;
    use dotaoss_wire::Build;

    /// An async `tokio` TCP connection bound to this build's [`dotaoss_core::BUILD_ID`].
    pub struct AsyncLink(dotaoss_wire::AsyncLink);

    impl AsyncLink {
        /// Connects asynchronously to `address` within `timeout`.
        pub async fn connect(address: &str, timeout: Duration) -> io::Result<Self> {
            dotaoss_wire::AsyncLink::connect(address, timeout, Rules::config())
                .await
                .map(Self)
        }

        /// Sends one [`ClientMsg`].
        pub async fn send(&mut self, msg: &ClientMsg) -> io::Result<()> {
            self.0.send(msg).await
        }

        /// Receives the next [`ServerMsg`], answering pings automatically.
        pub async fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
            self.0.recv().await
        }

        /// Says hello and awaits the server's welcome.
        pub async fn greet(
            &mut self,
            role: Role,
            name: &str,
            key: Option<SeatKey>,
        ) -> io::Result<Lobby> {
            self.greet_with_agent(role, name, None, key).await
        }

        /// As [`Self::greet`], reporting an optional client `agent` tag.
        pub async fn greet_with_agent(
            &mut self,
            role: Role,
            name: &str,
            agent: Option<&str>,
            key: Option<SeatKey>,
        ) -> io::Result<Lobby> {
            let welcome = self
                .0
                .greet(greeting(role, name, agent, key)?)
                .await
                .map_err(as_session_error)?;
            Ok(Lobby {
                me: Some(welcome.player),
                slot: welcome.slot,
                rejoin: welcome.slot.map(|_| welcome.rejoin),
                tick_rate: welcome.tick_rate,
                mode: Some(welcome.mode),
                ..Default::default()
            })
        }

        /// Gracefully shuts down the write half of the connection.
        pub async fn shutdown(&mut self) -> io::Result<()> {
            self.0.shutdown().await
        }
    }
}

#[cfg(test)]
#[cfg(all(feature = "transport", not(target_arch = "wasm32")))]
mod tests;

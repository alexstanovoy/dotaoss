//! Bind the wire driver to this build's catalogue and the session's errors.
//! Keep the existing entry points for callers and the bot play loop.

pub mod lobby;

use dotaoss_core::rules;
use dotaoss_proto::{ClientMsg, HeroId, Role, SeatKey};
use dotaoss_wire::{Build, ClientConfig, Greeting, HandshakeError, Transport};

use crate::lobby::{Lobby, Seated};
use crate::session::SessionError;

impl dotaoss_wire::latency::OrderDelaySource for crate::ClientSession {
    fn order_delay(&self) -> Option<u32> {
        self.order_delay()
    }
}

pub struct Rules;

impl Build for Rules {
    fn config() -> ClientConfig {
        ClientConfig {
            wire: dotaoss_core::WIRE_FINGERPRINT,
            full: dotaoss_core::Catalogue::FULL.prefix(),
            prefix: |wire| dotaoss_core::spoken_items(wire).map(|items| items.prefix()),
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

fn greeting(
    wire: u64,
    role: Role,
    name: &str,
    version: Option<&str>,
    key: Option<SeatKey>,
) -> std::io::Result<Greeting> {
    validate_name(name)?;
    Ok(Greeting {
        role,
        name: name.into(),
        key,
        version: version.map(str::to_owned),
        wire_fingerprint: wire,
    })
}

fn as_session_error(error: HandshakeError) -> std::io::Error {
    match error {
        HandshakeError::Io(err) => err,
        HandshakeError::WireMismatch(server) => {
            std::io::Error::other(SessionError::WireMismatch { server })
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
    join_on(transport, dotaoss_core::WIRE_FINGERPRINT, name, hero, key)
}

/// As [`join`], speaking `wire` (see [`greet_on`]).
pub fn join_on(
    transport: &mut impl Transport,
    wire: u64,
    name: &str,
    hero: HeroId,
    key: Option<SeatKey>,
) -> std::io::Result<Seated> {
    join_on_with_version(transport, wire, name, None, hero, key)
}

pub fn join_on_with_version(
    transport: &mut impl Transport,
    wire: u64,
    name: &str,
    version: Option<&str>,
    hero: HeroId,
    key: Option<SeatKey>,
) -> std::io::Result<Seated> {
    Rules::config()
        .join(
            transport,
            greeting(wire, Role::Bot, name, version, key)?,
            hero,
        )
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
    greet_on(transport, dotaoss_core::WIRE_FINGERPRINT, role, name, key)
}

/// As [`greet`], speaking `wire`: this build's own, or one it admits
/// ([`dotaoss_core::ADMITTED_WIRES`], a matchmaker's handoff names the server's),
/// whose build's items it then says it holds ([`catalogue_after`]).
pub fn greet_on(
    transport: &mut impl Transport,
    wire: u64,
    role: Role,
    name: &str,
    key: Option<SeatKey>,
) -> std::io::Result<Lobby> {
    greet_on_with_version(transport, wire, role, name, None, key)
}

pub fn greet_on_with_version(
    transport: &mut impl Transport,
    wire: u64,
    role: Role,
    name: &str,
    version: Option<&str>,
    key: Option<SeatKey>,
) -> std::io::Result<Lobby> {
    let welcome = Rules::config()
        .greet(transport, greeting(wire, role, name, version, key)?)
        .map_err(as_session_error)?;
    Ok(Lobby {
        me: Some(welcome.player),
        slot: welcome.slot,
        tick_rate: welcome.tick_rate,
        mode: Some(welcome.mode),
        ..Default::default()
    })
}

/// The local catalogue for a client sending its own greeting.
pub fn catalogue() -> ClientMsg {
    ClientMsg::Catalogue(Rules::config().full)
}

/// The catalogue offered on the wire named by a greeting.
pub fn catalogue_after(hello: &ClientMsg) -> ClientMsg {
    Rules::config().catalogue_after(hello)
}

#[cfg(all(feature = "transport", not(target_arch = "wasm32")))]
pub mod socket {
    use super::*;
    use dotaoss_proto::ServerMsg;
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

#[cfg(all(test, feature = "transport", not(target_arch = "wasm32")))]
mod tests;

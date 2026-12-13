//! Greeting and catalogue exchange. The host decides which wire and
//! credential to admit. No game catalogue is linked into the transport.

use dotaoss_proto::{
    CataloguePrefix, ClientMsg, HeroId, PlayerId, RejectReason, Role, SeatKey, ServerMsg, SlotId,
    TickMode,
};
use std::io;

use crate::Transport;

const MAX_MESSAGES_BEFORE_WELCOME: usize = 64;

/// The fields shared by both versions of Hello.
pub struct Greeting {
    pub role: Role,
    pub name: String,
    pub key: Option<SeatKey>,
    pub wire_fingerprint: u64,
    pub version: Option<String>,
}

impl Greeting {
    pub fn from_message(message: ClientMsg) -> Result<Self, ClientMsg> {
        match message {
            ClientMsg::Hello {
                role,
                name,
                key,
                wire_fingerprint,
            } => Ok(Self {
                role,
                name,
                key,
                wire_fingerprint,
                version: None,
            }),
            ClientMsg::HelloVersion {
                role,
                name,
                key,
                wire_fingerprint,
                version,
            } => Ok(Self {
                role,
                name,
                key,
                wire_fingerprint,
                version,
            }),
            other => Err(other),
        }
    }

    /// The host supplies its compatibility policy. A rejection names
    /// the host's fingerprint for the client's single negotiation attempt.
    pub fn check_wire(
        &self,
        server_fingerprint: u64,
        admits: impl FnOnce(u64) -> bool,
    ) -> Result<(), Box<ServerMsg>> {
        if admits(self.wire_fingerprint) {
            Ok(())
        } else {
            Err(Box::new(ServerMsg::WireMismatch { server_fingerprint }))
        }
    }

    fn message(self) -> ClientMsg {
        ClientMsg::hello_with_version(
            self.role,
            self.name,
            self.key,
            self.wire_fingerprint,
            self.version,
        )
    }
}

/// The application supplies its own supported wire fingerprints and the
/// corresponding bounded catalogue prefixes.
#[derive(Clone, Copy)]
pub struct ClientConfig {
    pub wire: u64,
    pub full: CataloguePrefix,
    pub prefix: fn(u64) -> Option<CataloguePrefix>,
}

pub trait Build {
    fn config() -> ClientConfig;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Welcome {
    pub player: PlayerId,
    pub slot: Option<SlotId>,
    pub tick_rate: u16,
    pub mode: TickMode,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum HandshakeError {
    Io(io::Error),
    WireMismatch(u64),
    Refused(RejectReason),
}

impl std::fmt::Display for HandshakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => error.fmt(f),
            Self::Refused(reason) => write!(f, "greeting refused ({reason:?})"),
            Self::WireMismatch(wire) => write!(f, "server speaks another wire ({wire:016x})"),
        }
    }
}

impl std::error::Error for HandshakeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for HandshakeError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl ClientConfig {
    pub fn catalogue_after(&self, hello: &ClientMsg) -> ClientMsg {
        let prefix = match hello {
            ClientMsg::Hello {
                wire_fingerprint, ..
            }
            | ClientMsg::HelloVersion {
                wire_fingerprint, ..
            } => (self.prefix)(*wire_fingerprint),
            _ => None,
        };
        ClientMsg::Catalogue(prefix.unwrap_or(self.full))
    }

    pub fn greet(
        &self,
        link: &mut impl Transport,
        greeting: Greeting,
    ) -> Result<Welcome, HandshakeError> {
        let hello = greeting.message();
        link.send(&hello)?;
        link.send(&self.catalogue_after(&hello))?;
        for _ in 0..MAX_MESSAGES_BEFORE_WELCOME {
            match link.recv()? {
                None => {
                    return Err(
                        io::Error::other("server closed the connection before Welcome").into(),
                    );
                }
                Some(ServerMsg::Welcome {
                    player_id,
                    slot,
                    tick_rate,
                    mode,
                }) => {
                    return Ok(Welcome {
                        player: player_id,
                        slot,
                        tick_rate,
                        mode,
                    });
                }
                Some(ServerMsg::WireMismatch { server_fingerprint }) => {
                    return Err(HandshakeError::WireMismatch(server_fingerprint));
                }
                Some(ServerMsg::Refused { reason }) => return Err(HandshakeError::Refused(reason)),
                Some(ServerMsg::Ping) => link.send(&ClientMsg::Pong)?,
                _ => {}
            }
        }
        Err(io::Error::other(format!(
            "server sent {MAX_MESSAGES_BEFORE_WELCOME} messages without Welcome"
        ))
        .into())
    }

    pub fn join(
        &self,
        link: &mut impl Transport,
        greeting: Greeting,
        hero: HeroId,
    ) -> Result<Seated, HandshakeError> {
        let welcome = self.greet(link, greeting)?;
        let slot = welcome.slot.ok_or_else(|| {
            io::Error::other("server accepted the client without assigning a seat")
        })?;
        link.send(&ClientMsg::PickHero { hero })?;
        link.send(&ClientMsg::SetReady(true))?;
        Ok(Seated {
            player: welcome.player,
            slot,
            tick_rate: welcome.tick_rate,
            mode: welcome.mode,
            hero: Some(hero),
        })
    }
}
/// A seat assigned by the server's welcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seated {
    /// The connection identity assigned by the server.
    pub player: PlayerId,
    pub slot: SlotId,
    /// Simulation ticks per second.
    pub tick_rate: u16,
    pub mode: TickMode,
    /// The hero the seat picked, when it picked on joining; the match start
    /// must then give the seat that hero.
    pub hero: Option<HeroId>,
}

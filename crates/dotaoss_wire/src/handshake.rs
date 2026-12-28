//! Greeting exchange and build-mismatch error types.
//!
//! Both peers exchange and match a raw 40-byte build preamble
//! (`b"DOTAOSS1" || BUILD_ID`) before any postcard frame is decoded.
//! No game catalogue is linked into the transport.

use std::fmt;
use std::io;

use dotaoss_proto::{
    CameraTarget, ClientMsg, Codec, DraftAction, EntityId, HeroId, Line, MatchAction, Order,
    PlayerId, QueueMode, RejectReason, Role, SeatKey, ServerMsg, SlotId, Tick, TickMode,
    build_id_short_hex,
};

use crate::Transport;

pub(crate) const MAX_MESSAGES_BEFORE_WELCOME: usize = 64;

/// Payload attached to an `io::ErrorKind::InvalidData` error when the remote
/// peer's 40-byte wire preamble carries a different 256-bit `BUILD_ID`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildMismatchError {
    pub ours: [u8; 32],
    pub theirs: [u8; 32],
}

impl fmt::Display for BuildMismatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "build mismatch: client {} vs server {}",
            build_id_short_hex(&self.ours),
            build_id_short_hex(&self.theirs)
        )
    }
}

impl std::error::Error for BuildMismatchError {}

/// Extracts a [`BuildMismatchError`] from an [`io::Error`] returned by a transport.
pub fn build_mismatch(error: &io::Error) -> Option<BuildMismatchError> {
    error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<BuildMismatchError>())
        .copied()
}

pub(crate) fn build_mismatch_io(ours: [u8; 32], theirs: [u8; 32]) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        BuildMismatchError { ours, theirs },
    )
}

/// Any [`ClientMsg`] variant other than [`ClientMsg::Hello`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NonHello {
    Draft(DraftAction),
    Match(MatchAction),
    Order {
        seq: u32,
        unit: Option<EntityId>,
        order: Order,
        seen: Option<Tick>,
        queue: QueueMode,
        layout: Option<u32>,
    },
    Ack {
        tick: Tick,
    },
    ViewAs {
        seat: Option<dotaoss_proto::SeatSlot>,
    },
    Pong,
    Say(Line),
    Compress(Codec),
    Probe {
        id: u32,
    },
    Camera(CameraTarget),
    SeatOrder {
        seq: u32,
        order: dotaoss_proto::SeatOrder,
        seen: Option<Tick>,
    },
    Cheat {
        seq: u32,
        unit: Option<EntityId>,
        cheat: Box<dotaoss_proto::Cheat>,
        seen: Option<Tick>,
    },
}

/// The fields of [`ClientMsg::Hello`].
pub struct Greeting {
    pub role: Role,
    pub name: String,
    pub key: Option<SeatKey>,
    pub agent: Option<String>,
}

impl Greeting {
    pub fn from_message(message: ClientMsg) -> Result<Self, NonHello> {
        match message {
            ClientMsg::Hello {
                role,
                name,
                key,
                agent,
            } => Ok(Self {
                role,
                name,
                key,
                agent,
            }),
            ClientMsg::Draft(action) => Err(NonHello::Draft(action)),
            ClientMsg::Match(action) => Err(NonHello::Match(action)),
            ClientMsg::Order {
                seq,
                unit,
                order,
                seen,
                queue,
                layout,
            } => Err(NonHello::Order {
                seq,
                unit,
                order,
                seen,
                queue,
                layout,
            }),
            ClientMsg::Ack { tick } => Err(NonHello::Ack { tick }),
            ClientMsg::ViewAs { seat } => Err(NonHello::ViewAs { seat }),
            ClientMsg::Pong => Err(NonHello::Pong),
            ClientMsg::Say(line) => Err(NonHello::Say(line)),
            ClientMsg::Compress(codec) => Err(NonHello::Compress(codec)),
            ClientMsg::Probe { id } => Err(NonHello::Probe { id }),
            ClientMsg::Camera(camera) => Err(NonHello::Camera(camera)),
            ClientMsg::SeatOrder { seq, order, seen } => {
                Err(NonHello::SeatOrder { seq, order, seen })
            }
            ClientMsg::Cheat {
                seq,
                unit,
                cheat,
                seen,
            } => Err(NonHello::Cheat {
                seq,
                unit,
                cheat,
                seen,
            }),
        }
    }

    /// Validates client-supplied greeting fields before sending on the wire.
    pub fn validate(&self) -> io::Result<()> {
        if let Some(agent) = self.agent.as_deref()
            && !dotaoss_proto::valid_version(agent)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "client agent {agent:?} is unfit: 1 to {} bytes of trimmed printable ASCII",
                    dotaoss_proto::MAX_VERSION_LEN
                ),
            ));
        }
        Ok(())
    }

    pub(crate) fn into_message(self) -> io::Result<ClientMsg> {
        self.validate()?;
        Ok(ClientMsg::hello_with_agent(
            self.role, self.name, self.key, self.agent,
        ))
    }
}

/// The build identity a client exchanges in its raw 40-byte preamble.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientConfig {
    pub build_id: [u8; 32],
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
    pub rejoin: SeatKey,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum HandshakeError {
    Io(io::Error),
    BuildMismatch { ours: [u8; 32], theirs: [u8; 32] },
    Refused(RejectReason),
}

impl fmt::Display for HandshakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => error.fmt(f),
            Self::Refused(reason) => write!(f, "greeting refused ({reason:?})"),
            Self::BuildMismatch { ours, theirs } => write!(
                f,
                "build mismatch: client {} vs server {}",
                build_id_short_hex(ours),
                build_id_short_hex(theirs)
            ),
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
        if let Some(BuildMismatchError { ours, theirs }) = build_mismatch(&error) {
            return Self::BuildMismatch { ours, theirs };
        }
        Self::Io(error)
    }
}

fn is_peer_closed_io(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::BrokenPipe
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
    )
}

impl ClientConfig {
    pub fn greet(
        &self,
        link: &mut impl Transport,
        greeting: Greeting,
    ) -> Result<Welcome, HandshakeError> {
        let hello = greeting.into_message()?;
        let send_err = match link.send(&hello) {
            Ok(()) if link.wants_compression() => {
                link.send(&ClientMsg::Compress(Codec::Deflate)).err()
            }
            Ok(()) => None,
            Err(err) => Some(err),
        };
        if let Some(err) = send_err {
            if is_peer_closed_io(&err) {
                for _ in 0..MAX_MESSAGES_BEFORE_WELCOME {
                    match link.recv() {
                        Ok(Some(ServerMsg::Refused { reason })) => {
                            return Err(HandshakeError::Refused(reason));
                        }
                        Ok(Some(_)) => {}
                        Ok(None) => break,
                        Err(read_err) if read_err.kind() == io::ErrorKind::InvalidData => {
                            return Err(HandshakeError::from(read_err));
                        }
                        Err(_) => break,
                    }
                }
            }
            return Err(err.into());
        }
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
                    rejoin,
                }) => {
                    return Ok(Welcome {
                        player: player_id,
                        slot,
                        tick_rate,
                        mode,
                        rejoin,
                    });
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
        link.send(&ClientMsg::Draft(dotaoss_proto::DraftAction::PickHero(
            hero,
        )))?;
        link.send(&ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(
            true,
        )))?;
        Ok(Seated {
            player: welcome.player,
            slot,
            tick_rate: welcome.tick_rate,
            mode: welcome.mode,
            hero: Some(hero),
            rejoin: Some(welcome.rejoin),
        })
    }
}

pub use dotaoss_proto::Seated;

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{DraftAction, MatchAction};

    #[test]
    fn greeting_from_message_splits_hello_and_non_hello() {
        let hello = ClientMsg::hello_with_agent(Role::Bot, "bot", None, Some("v1".into()));
        let greeting = Greeting::from_message(hello).expect("Hello yields Greeting");
        assert_eq!(greeting.role, Role::Bot);
        assert_eq!(greeting.name, "bot");
        assert_eq!(greeting.agent.as_deref(), Some("v1"));

        assert_eq!(
            Greeting::from_message(ClientMsg::Pong).err(),
            Some(NonHello::Pong)
        );
        assert_eq!(
            Greeting::from_message(ClientMsg::Draft(DraftAction::SetReady(true))).err(),
            Some(NonHello::Draft(DraftAction::SetReady(true)))
        );
        assert_eq!(
            Greeting::from_message(ClientMsg::Match(MatchAction::Leave)).err(),
            Some(NonHello::Match(MatchAction::Leave))
        );
    }

    #[test]
    fn greeting_validate_rejects_invalid_agent_with_invalid_input() {
        for bad in ["", " v1", "v1 ", "v1\nline", "v1\u{200b}", "v1\0"] {
            let greeting = Greeting {
                role: Role::Bot,
                name: "bot".into(),
                key: None,
                agent: Some(bad.into()),
            };
            let err = greeting
                .into_message()
                .expect_err("invalid agent must be rejected locally");
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
            assert!(
                err.to_string().contains("client agent"),
                "unexpected error message: {err}"
            );
        }
        let ok = Greeting {
            role: Role::Bot,
            name: "bot".into(),
            key: None,
            agent: Some("v1.0 (clean)".into()),
        };
        assert!(ok.into_message().is_ok());
    }

    #[test]
    fn greet_surfaces_invalid_data_and_build_mismatch_over_peer_closed_send() {
        struct StubTransport {
            send_err: io::ErrorKind,
            recv_res: Option<io::Result<Option<ServerMsg>>>,
        }

        impl Transport for StubTransport {
            fn send(&mut self, _msg: &ClientMsg) -> io::Result<()> {
                Err(io::Error::new(self.send_err, "peer closed"))
            }

            fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
                self.recv_res.take().unwrap_or(Ok(None))
            }
        }

        let cfg = ClientConfig { build_id: [1; 32] };
        let greeting = || Greeting {
            role: Role::Bot,
            name: "bot".into(),
            key: None,
            agent: None,
        };

        // BuildMismatch takes precedence over BrokenPipe from send.
        let mut mismatch = StubTransport {
            send_err: io::ErrorKind::BrokenPipe,
            recv_res: Some(Err(build_mismatch_io([1; 32], [2; 32]))),
        };
        let err = cfg
            .greet(&mut mismatch, greeting())
            .expect_err("must report BuildMismatch");
        assert!(matches!(
            err,
            HandshakeError::BuildMismatch { ours, theirs } if ours == [1; 32] && theirs == [2; 32]
        ));

        // Non-mismatch InvalidData (e.g. bad magic / corrupt stream) also takes precedence.
        let mut bad_magic = StubTransport {
            send_err: io::ErrorKind::ConnectionReset,
            recv_res: Some(Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid server build preamble",
            ))),
        };
        let err = cfg
            .greet(&mut bad_magic, greeting())
            .expect_err("must report InvalidData");
        assert!(matches!(
            err,
            HandshakeError::Io(ref io_err) if io_err.kind() == io::ErrorKind::InvalidData
        ));

        // ServerMsg::Refused also takes precedence over peer-closed send.
        let mut refused = StubTransport {
            send_err: io::ErrorKind::BrokenPipe,
            recv_res: Some(Ok(Some(ServerMsg::Refused {
                reason: RejectReason::NotAdmitted,
            }))),
        };
        let err = cfg
            .greet(&mut refused, greeting())
            .expect_err("must report Refused");
        assert!(matches!(
            err,
            HandshakeError::Refused(RejectReason::NotAdmitted)
        ));
    }
}

//! Dialing the server again after a connection broke, for the socket
//! transports: when to try, and what a fresh connection must say again.

use std::collections::VecDeque;
use std::time::Duration;

use crate::ClientConfig;
use dotaoss_proto::{ClientMsg, RejectReason, Role, SeatKey, ServerMsg};

/// How a socket transport dials the server again after its connection broke
/// (an error, a timeout, a reset; never a clean close by the server).
///
/// A fresh connection says the latest `Hello`, pick, readiness and choice of
/// eyes again, so the server seats it as before, and the session picks the
/// match up again from the next snapshot. While
/// the server still holds the seat for the old connection (it has not yet
/// found it dead) it refuses the fresh one with
/// [`RejectReason::SeatHeld`]; that counts as a failed attempt, and the
/// attempts of one break are counted until a fresh connection is welcomed.
/// So does a seat's first `Hello` when it is refused so: a client that comes
/// back with the seat's key (a new process, a new link) may find its old
/// connection not yet let go, which the server only learns when it sees it
/// end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Redial {
    /// Attempts after one break before giving up; zero never dials again.
    pub attempts: u32,
    /// The wait before the first attempt. Each failed attempt doubles it.
    pub first_wait: Duration,
    /// The longest wait between two attempts.
    pub longest_wait: Duration,
}

impl Redial {
    /// Never dial again: a broken connection is the caller's error.
    pub const OFF: Redial = Redial {
        attempts: 0,
        first_wait: Duration::ZERO,
        longest_wait: Duration::ZERO,
    };

    /// About two and a half minutes of attempts, at most four seconds apart.
    pub const DEFAULT: Redial = Redial {
        attempts: 40,
        first_wait: Duration::from_millis(100),
        longest_wait: Duration::from_secs(4),
    };

    /// The wait before attempt `attempt`, counted from zero.
    fn wait(self, attempt: u32) -> Duration {
        self.first_wait
            .saturating_mul(1 << attempt.min(16))
            .min(self.longest_wait)
    }
}

impl Default for Redial {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Orders whose sending failed kept for the next connection, at most.
const MAX_UNSENT: usize = 64;

/// What a fresh connection must say again so the server seats it as before:
/// the latest `Hello`, pick, readiness and choice of eyes sent, then the
/// orders whose sending failed, which therefore never arrived and are safe
/// to send again.
///
/// A seat's `Hello` without a key goes out with a key supplied by the driver, so a server
/// without reserved seats can give the seat back to the same client.
pub struct Rejoin {
    config: ClientConfig,
    key: Option<SeatKey>,
    hello: Option<ClientMsg>,
    catalogue: Option<ClientMsg>,
    pick: Option<ClientMsg>,
    ready: Option<ClientMsg>,
    eyes: Option<ClientMsg>,
    compress: Option<ClientMsg>,
    unsent: VecDeque<ClientMsg>,
    /// The match is over, the server speaks another wire or refused the
    /// client for good: nothing to come back to.
    finished: bool,
    /// A seat's `Hello` went out, on the first connection or a fresh one,
    /// and was not yet welcomed.
    rejoining: bool,
    /// Attempts spent since the connection broke, until a welcome.
    pub(crate) spent: u32,
    /// Why the server's last word asked for a fresh connection.
    again: Again,
    /// Where the link stands in choosing a wire: one fallback at most, ever.
    wire: Negotiation,
}

/// The wire a link speaks, as the servers it met had it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Negotiation {
    /// The wire the caller's hello named, which no server refused.
    Asked,
    /// A server refused the asked wire naming this one, which the client admits and speaks
    /// from then on: no further switch.
    FellBack { from: u64, to: u64 },
}

/// Why a fresh connection is dialed though the server answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Again {
    /// The old connection still holds the seat.
    SeatHeld,
    /// The server speaks this wire, an earlier one this build admits: the fresh
    /// connection speaks it.
    Wire(u64),
    /// After the one fallback from `from` to `to`, a server named yet another wire:
    /// nothing to dial again for.
    Contradicted { from: u64, to: u64, named: u64 },
}

impl Rejoin {
    pub fn new(config: ClientConfig, key: Option<SeatKey>) -> Rejoin {
        Rejoin {
            config,
            key,
            hello: None,
            catalogue: None,
            pick: None,
            ready: None,
            eyes: None,
            compress: None,
            unsent: VecDeque::new(),
            finished: false,
            rejoining: false,
            spent: 0,
            again: Again::SeatHeld,
            wire: Negotiation::Asked,
        }
    }

    /// The message as it goes out, noted for a later connection.
    pub fn outgoing(&mut self, msg: &ClientMsg) -> ClientMsg {
        let mut msg = msg.clone();
        if let ClientMsg::Hello { role, key, .. } | ClientMsg::HelloVersion { role, key, .. } =
            &mut msg
            && matches!(role, Role::Player | Role::Bot)
        {
            if key.is_none() {
                key.clone_from(&self.key);
            }
            self.rejoining = true;
        }
        let kept = match msg {
            ClientMsg::Hello { .. } | ClientMsg::HelloVersion { .. } => &mut self.hello,
            ClientMsg::Catalogue(_) => &mut self.catalogue,
            ClientMsg::PickHero { .. } => &mut self.pick,
            ClientMsg::SetReady(_) => &mut self.ready,
            ClientMsg::ViewAs { .. } => &mut self.eyes,
            ClientMsg::Compress(_) => &mut self.compress,
            // A line said into a broken connection is lost, as in Dota.
            // Captains Mode draft actions are phase-sensitive and never replayed blindly on redial.
            ClientMsg::Order { .. }
            | ClientMsg::Ack { .. }
            | ClientMsg::Pong
            | ClientMsg::Probe { .. }
            | ClientMsg::LeaveGame
            | ClientMsg::Pause
            | ClientMsg::Unpause
            | ClientMsg::SetCaptain { .. }
            | ClientMsg::CmBan { .. }
            | ClientMsg::CmPick { .. }
            | ClientMsg::Camera(_)
            | ClientMsg::Say(_) => {
                return msg;
            }
        };
        *kept = Some(msg.clone());
        msg
    }

    /// Keeps an order that failed to go out; the oldest give way.
    pub fn unsent(&mut self, msg: ClientMsg) {
        if matches!(msg, ClientMsg::Order { .. }) {
            if self.unsent.len() == MAX_UNSENT {
                self.unsent.pop_front();
            }
            self.unsent.push_back(msg);
        }
    }

    /// Notes what the server said, and whether the caller dials again: the
    /// server refused a fresh connection only because the old one still holds
    /// the seat, or it speaks an earlier wire this build admits
    /// (according to the supplied catalogue), which the hello did not speak: from
    /// then on it does, and the catalogue says that build's items at most.
    /// That fallback happens once in the life of the link: a server naming a
    /// wire after it is a hard failure ([`Rejoin::again`] names the three
    /// wires), so no server makes the client go round its wires. A server can
    /// only move the client to a wire its build explicitly admits, each backed
    /// by a verified corpus; the server was the authority on the match anyway.
    /// After the end of the match, any other refused wire or any other refusal
    /// there is nothing to dial again for. [`Rejoin::again`] tells why.
    pub fn heard(&mut self, msg: &ServerMsg) -> bool {
        match msg {
            ServerMsg::Welcome { .. } => {
                self.rejoining = false;
                self.spent = 0;
                self.unsent.clear();
            }
            ServerMsg::Refused {
                reason: RejectReason::SeatHeld,
            } if self.rejoining => {
                self.again = Again::SeatHeld;
                return true;
            }
            ServerMsg::WireMismatch { server_fingerprint } => {
                return self.mismatched(*server_fingerprint);
            }
            ServerMsg::MatchOver { .. }
            | ServerMsg::MatchAborted { .. }
            | ServerMsg::Refused { .. } => {
                self.finished = true;
            }
            _ => {}
        }
        false
    }

    /// A server refused the hello's wire naming `named`: the one fallback to
    /// it when the link has made none and admits it (dial again), a hard
    /// failure after a fallback (the caller is told, nothing dialed), a
    /// refusal otherwise.
    fn mismatched(&mut self, named: u64) -> bool {
        self.finished = true;
        match self.wire {
            Negotiation::Asked => {
                let from = self.spoken_wire();
                if self.speak(named) {
                    self.wire = Negotiation::FellBack { from, to: named };
                    self.again = Again::Wire(named);
                    self.finished = false;
                    return true;
                }
                false
            }
            Negotiation::FellBack { from, to } => {
                self.again = Again::Contradicted { from, to, named };
                true
            }
        }
    }

    /// The wire the kept hello speaks; this build's own before any hello.
    fn spoken_wire(&self) -> u64 {
        match &self.hello {
            Some(
                ClientMsg::Hello {
                    wire_fingerprint, ..
                }
                | ClientMsg::HelloVersion {
                    wire_fingerprint, ..
                },
            ) => *wire_fingerprint,
            _ => self.config.wire,
        }
    }

    /// Speaks `wire` on the next connection, when this build admits it and the
    /// hello spoke another; whether it does.
    fn speak(&mut self, wire: u64) -> bool {
        let Some(items) = (self.config.prefix)(wire) else {
            return false;
        };
        let Some(
            ClientMsg::Hello {
                wire_fingerprint, ..
            }
            | ClientMsg::HelloVersion {
                wire_fingerprint, ..
            },
        ) = self.hello.as_mut()
        else {
            return false;
        };
        if *wire_fingerprint == wire {
            return false;
        }
        *wire_fingerprint = wire;
        if let Some(ClientMsg::Catalogue(told)) = self.catalogue.as_mut()
            && told.items > items.items
        {
            *told = items;
        }
        true
    }

    /// Why the caller dials again after [`Rejoin::heard`] said so.
    pub fn again(&self) -> std::io::Error {
        match self.again {
            Again::SeatHeld => seat_held(),
            Again::Wire(wire) => std::io::Error::new(
                std::io::ErrorKind::ConnectionRefused,
                format!(
                    "the server speaks the earlier wire {wire:016x}, which this client admits; \
dialing again speaking it"
                ),
            ),
            Again::Contradicted { from, to, named } => std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "the server named wire {named:016x} after this client had fallen back from \
{from:016x} to {to:016x}, the one fallback a link makes; not dialing again"
                ),
            ),
        }
    }

    /// Whether a broken connection is worth dialing again: a `Hello` went
    /// out and the match has not ended.
    pub fn wanted(&self) -> bool {
        self.hello.is_some() && !self.finished
    }

    /// Says everything again on a fresh connection.
    pub fn greeting(&mut self) -> std::io::Result<Vec<Vec<u8>>> {
        let greeting = [
            &self.hello,
            &self.catalogue,
            &self.compress,
            &self.pick,
            &self.ready,
            &self.eyes,
        ];
        let frames = greeting
            .into_iter()
            .flatten()
            .chain(&self.unsent)
            .map(crate::client::encode)
            .collect::<std::io::Result<Vec<_>>>()?;
        self.rejoining = true;
        Ok(frames)
    }
}

/// The server refused a fresh connection because the old one still holds
/// the seat.
pub(crate) fn seat_held() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::AddrInUse,
        "the server still holds the seat for the broken connection",
    )
}

/// Dials again by `policy`, `spent` attempts of it already used since the
/// break, handing each fresh stream to `adopt` (which greets the server on
/// it) until one is adopted; the error says why the connection broke and why
/// it could not be made again.
pub fn redial<S>(
    policy: Redial,
    spent: &mut u32,
    cause: std::io::Error,
    mut wait: impl FnMut(Duration),
    mut dial: impl FnMut() -> std::io::Result<S>,
    mut adopt: impl FnMut(S) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut last = None;
    while *spent < policy.attempts {
        wait(policy.wait(*spent));
        *spent += 1;
        match dial().and_then(&mut adopt) {
            Ok(()) => return Ok(()),
            Err(error) => last = Some(error),
        }
    }
    Err(match last {
        None => cause,
        Some(last) => std::io::Error::new(
            cause.kind(),
            format!(
                "{cause}; gave up after {} attempts to reconnect: {last}",
                policy.attempts
            ),
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{FrameReader, Order, PlayerId, SlotId, TickMode};

    fn delivered(join: &mut Rejoin) -> Vec<ClientMsg> {
        let mut reader = FrameReader::new();
        let mut delivered = Vec::new();
        for frame in join.greeting().unwrap() {
            reader.push(&frame);
            while let Some(msg) = reader.next_message::<ClientMsg>().expect("valid frame") {
                delivered.push(msg);
            }
        }
        delivered
    }

    #[test]
    fn unsent_orders_survive_seat_held_retry_until_welcome() {
        let mut rejoin = Rejoin::new(crate::test_config(), None);
        let hello = rejoin.outgoing(&ClientMsg::hello(
            Role::Bot,
            "rejoiner",
            Some(SeatKey([5; 32])),
            crate::test_config().wire,
        ));
        let order = ClientMsg::Order {
            seq: 42,
            unit: None,
            order: Order::Glyph,
            seen: Some(7),
            queue: false,
        };
        rejoin.unsent(order.clone());

        assert_eq!(delivered(&mut rejoin), vec![hello.clone(), order.clone()]);

        // First redial attempt hits Refused(SeatHeld) because old socket has not timed out yet.
        assert!(rejoin.heard(&ServerMsg::Refused {
            reason: RejectReason::SeatHeld,
        }));

        // Second redial attempt must still send the queued unsent order!
        assert_eq!(
            delivered(&mut rejoin),
            vec![hello.clone(), order],
            "queued unsent orders must survive Refused(SeatHeld) and be resent on the next attempt"
        );

        // Once welcomed, unsent is cleared so a later break does not replay already-delivered orders.
        assert!(!rejoin.heard(&ServerMsg::Welcome {
            player_id: PlayerId(1),
            slot: Some(SlotId(0)),
            tick_rate: 30,
            mode: TickMode::Lockstep,
        }));
        assert_eq!(delivered(&mut rejoin), vec![hello]);
    }
}

#[cfg(test)]
mod faults {
    use super::*;
    use dotaoss_proto::{Order, PlayerId, SlotId, TickMode};
    use std::io;

    #[test]
    fn repeated_breaks_retry_only_the_unconfirmed_suffix_until_welcome() {
        let policy = Redial {
            attempts: 6,
            first_wait: Duration::from_millis(100),
            longest_wait: Duration::from_millis(250),
        };
        for seed in [4_u64, 37, 93] {
            let mut network = seed;
            let mut failures = 0;
            let mut elapsed = Duration::ZERO;
            let mut join = Rejoin::new(crate::test_config(), Some(SeatKey([3; 32])));
            let hello = join.outgoing(&ClientMsg::hello(Role::Bot, "test", None, 37));
            let order = ClientMsg::Order {
                seq: 7,
                unit: None,
                order: Order::Glyph,
                seen: Some(4),
                queue: false,
            };
            join.unsent(order.clone());
            let mut spent = 0;
            let mut attempts = 0;
            let mut offered = Vec::new();
            for _ in 0..policy.attempts {
                let result = redial(
                    policy,
                    &mut spent,
                    io::ErrorKind::ConnectionReset.into(),
                    |wait| elapsed += wait,
                    || {
                        attempts += 1;
                        network = network.wrapping_mul(6364136223846793005).wrapping_add(1);
                        if network >> 62 == 0 && failures < 2 {
                            failures += 1;
                            return Err(io::ErrorKind::ConnectionReset.into());
                        }
                        Ok(())
                    },
                    |()| {
                        let batch = join.greeting()?;
                        offered.push(batch);
                        Ok(())
                    },
                );
                result.unwrap_or_else(|error| panic!("seed {seed}: {error}"));
                if offered.len() == 2 {
                    break;
                }
                assert!(join.heard(&ServerMsg::Refused {
                    reason: RejectReason::SeatHeld
                }));
            }
            let expected = vec![
                crate::client::encode(&hello).unwrap(),
                crate::client::encode(&order).unwrap(),
            ];
            assert_eq!(offered, [expected.clone(), expected], "seed {seed}");
            assert_eq!(attempts, failures + 2);
            assert_eq!(elapsed, Duration::from_millis(100 + 200 + 250 * failures));
            assert!(!join.heard(&ServerMsg::Welcome {
                player_id: PlayerId(5),
                slot: Some(SlotId(1)),
                tick_rate: 30,
                mode: TickMode::Lockstep,
            }));
            assert_eq!(
                join.greeting().unwrap(),
                [crate::client::encode(&hello).unwrap()]
            );
        }
    }

    #[test]
    fn a_permanently_broken_link_exhausts_its_retry_budget() {
        let mut attempts = 0;
        let mut waits = Vec::new();
        let result = redial::<()>(
            Redial::DEFAULT,
            &mut attempts,
            io::ErrorKind::ConnectionReset.into(),
            |wait| waits.push(wait),
            || Err(io::ErrorKind::ConnectionRefused.into()),
            |_| panic!("never connected"),
        );
        assert_eq!(attempts, Redial::DEFAULT.attempts);
        assert_eq!(waits.len(), 40);
        assert_eq!(waits[0], Duration::from_millis(100));
        assert_eq!(waits[39], Duration::from_secs(4));
        let error = result.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::ConnectionReset);
        assert!(
            error
                .to_string()
                .contains("gave up after 40 attempts to reconnect")
        );
    }
}

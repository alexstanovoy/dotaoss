//! Dialing the server again after a connection broke, for the socket
//! transports: when to try, and what a fresh connection must say again.

use std::collections::VecDeque;
use std::time::Duration;

use dotaoss_proto::{ClientMsg, DraftAction, RejectReason, Role, ServerMsg};

/// How a socket transport dials the server again after its connection broke
/// (an error, a timeout, a reset; never a clean close by the server).
///
/// A fresh connection says the latest `Hello` (carrying the server-minted
/// `Welcome.rejoin` key), pick, readiness and choice of eyes again, so the
/// server seats it as before, and the session picks the match up again from
/// the next snapshot. While the server still holds the seat for the old
/// connection (it has not yet found it dead) it refuses the fresh one with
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
/// the latest `Hello` (updated with the server-minted `Welcome.rejoin` key
/// once seated), pick, readiness and choice of eyes sent, then the orders
/// whose sending failed, which therefore never arrived and are safe to send
/// again.
#[derive(Default)]
pub struct Rejoin {
    hello: Option<ClientMsg>,
    pick: Option<ClientMsg>,
    ready: Option<ClientMsg>,
    eyes: Option<ClientMsg>,
    compress: Option<ClientMsg>,
    unsent: VecDeque<ClientMsg>,
    /// The match is over or the server refused the client for good: nothing to
    /// come back to.
    finished: bool,
    /// A seat's `Hello` went out, on the first connection or a fresh one,
    /// and was not yet welcomed.
    rejoining: bool,
    /// Attempts spent since the connection broke, until a welcome.
    pub(crate) spent: u32,
}

impl Rejoin {
    pub fn new() -> Rejoin {
        Rejoin::default()
    }

    /// The message as it goes out, noted for a later connection.
    pub fn outgoing(&mut self, msg: &ClientMsg) -> ClientMsg {
        let msg = msg.clone();
        if let ClientMsg::Hello { role, .. } = &msg
            && matches!(role, Role::Player | Role::Bot)
        {
            self.rejoining = true;
        }
        let kept = match msg {
            ClientMsg::Hello { .. } => &mut self.hello,
            ClientMsg::Draft(DraftAction::PickHero(_)) => &mut self.pick,
            ClientMsg::Draft(DraftAction::SetReady(_)) => &mut self.ready,
            ClientMsg::ViewAs { .. } => &mut self.eyes,
            ClientMsg::Compress(_) => &mut self.compress,
            // A line said into a broken connection is lost, as in Dota.
            // Phase-sensitive draft actions (CM/AD) and match controls are never replayed blindly on redial.
            ClientMsg::Order { .. }
            | ClientMsg::SeatOrder { .. }
            | ClientMsg::Cheat { .. }
            | ClientMsg::Ack { .. }
            | ClientMsg::Pong
            | ClientMsg::Probe { .. }
            | ClientMsg::Draft(_)
            | ClientMsg::Match(_)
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
        if matches!(
            msg,
            ClientMsg::Order { .. } | ClientMsg::SeatOrder { .. } | ClientMsg::Cheat { .. }
        ) {
            if self.unsent.len() == MAX_UNSENT {
                self.unsent.pop_front();
            }
            self.unsent.push_back(msg);
        }
    }

    /// Notes what the server said, and whether the caller dials again: true
    /// only when the server refused a fresh connection because the old one
    /// still holds the seat. On [`ServerMsg::Welcome`] for a seat, records the
    /// server-minted `rejoin` key into the kept `Hello` for future redials.
    pub fn heard(&mut self, msg: &ServerMsg) -> bool {
        match msg {
            ServerMsg::Welcome { slot, rejoin, .. } => {
                if slot.is_some()
                    && let Some(ClientMsg::Hello { key, .. }) = self.hello.as_mut()
                {
                    *key = Some(*rejoin);
                }
                self.rejoining = false;
                self.spent = 0;
                self.unsent.clear();
            }
            ServerMsg::Refused {
                reason: RejectReason::SeatHeld,
            } if self.rejoining => {
                return true;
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

    /// Why the caller dials again after [`Rejoin::heard`] said so.
    pub fn again(&self) -> std::io::Error {
        seat_held()
    }

    /// Whether a broken connection is worth dialing again: a `Hello` went
    /// out and the match has not ended.
    pub fn wanted(&self) -> bool {
        self.hello.is_some() && !self.finished
    }

    /// Whether the match is over or the server refused the client for good.
    pub fn finished(&self) -> bool {
        self.finished
    }

    /// Says everything again on a fresh connection.
    pub fn greeting(&mut self) -> std::io::Result<Vec<Vec<u8>>> {
        let greeting = [
            &self.hello,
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
pub fn redial<S, T>(
    policy: Redial,
    spent: &mut u32,
    cause: std::io::Error,
    mut wait: impl FnMut(Duration),
    mut dial: impl FnMut() -> std::io::Result<S>,
    mut adopt: impl FnMut(S) -> std::io::Result<T>,
) -> std::io::Result<T> {
    let mut last = None;
    while *spent < policy.attempts {
        wait(policy.wait(*spent));
        *spent = spent.saturating_add(1);
        match dial().and_then(&mut adopt) {
            Ok(adopted) => return Ok(adopted),
            Err(error) if crate::build_mismatch(&error).is_some() => return Err(error),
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
    use dotaoss_proto::{FrameReader, PlayerId, SeatKey, SlotId, TickMode};

    fn delivered(join: &mut Rejoin) -> Vec<ClientMsg> {
        let mut reader = FrameReader::new();
        let mut delivered = Vec::new();
        for frame in join.greeting().unwrap() {
            reader.push(&frame).unwrap();
            while let Some(msg) = reader.next_message::<ClientMsg>().expect("valid frame") {
                delivered.push(msg);
            }
        }
        delivered
    }

    #[test]
    fn unsent_orders_survive_seat_held_retry_until_welcome() {
        let mut rejoin = Rejoin::new();
        let hello = rejoin.outgoing(&ClientMsg::hello(
            Role::Bot,
            "rejoiner",
            Some(SeatKey([5; 32])),
        ));
        let order = ClientMsg::SeatOrder {
            seq: 42,
            order: dotaoss_proto::SeatOrder::Glyph,
            seen: Some(dotaoss_proto::Tick::new(7)),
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

        // Once welcomed, unsent is cleared and server-minted rejoin key is adopted.
        let minted = SeatKey([9; 32]);
        assert!(!rejoin.heard(&ServerMsg::Welcome {
            player_id: PlayerId(1),
            slot: Some(SlotId::of::<0>()),
            tick_rate: 30,
            mode: TickMode::Lockstep,
            rejoin: minted,
        }));
        assert_eq!(
            delivered(&mut rejoin),
            vec![ClientMsg::hello(Role::Bot, "rejoiner", Some(minted))]
        );
    }

    #[test]
    fn unkeyed_seat_adopts_server_minted_rejoin_key_from_welcome() {
        let mut rejoin = Rejoin::new();
        let sent = rejoin.outgoing(&ClientMsg::hello(Role::Player, "open", None));
        assert_eq!(sent, ClientMsg::hello(Role::Player, "open", None));
        let minted = SeatKey([0x42; 32]);
        assert!(!rejoin.heard(&ServerMsg::Welcome {
            player_id: PlayerId(2),
            slot: Some(SlotId::of::<0>()),
            tick_rate: 30,
            mode: TickMode::Realtime,
            rejoin: minted,
        }));
        assert_eq!(
            delivered(&mut rejoin),
            vec![ClientMsg::hello(Role::Player, "open", Some(minted))]
        );
    }
}

#[cfg(test)]
mod faults {
    use super::*;
    use dotaoss_proto::{PlayerId, SeatKey, SlotId, TickMode};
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
            let mut join = Rejoin::new();
            let hello = join.outgoing(&ClientMsg::hello(Role::Bot, "test", None));
            let order = ClientMsg::SeatOrder {
                seq: 7,
                order: dotaoss_proto::SeatOrder::Glyph,
                seen: Some(dotaoss_proto::Tick::new(4)),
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
            let minted = SeatKey([3; 32]);
            assert!(!join.heard(&ServerMsg::Welcome {
                player_id: PlayerId(5),
                slot: Some(SlotId::of::<1>()),
                tick_rate: 30,
                mode: TickMode::Lockstep,
                rejoin: minted,
            }));
            let welcomed_hello = ClientMsg::hello(Role::Bot, "test", Some(minted));
            assert_eq!(
                join.greeting().unwrap(),
                [crate::client::encode(&welcomed_hello).unwrap()]
            );
        }
    }

    #[test]
    fn redial_short_circuits_immediately_on_build_mismatch_preserving_typed_error() {
        let ours = [0x11; 32];
        let theirs = [0x22; 32];
        let mut attempts = 0;
        let mut dial_calls = 0;
        let err = redial::<(), ()>(
            Redial::DEFAULT,
            &mut attempts,
            io::ErrorKind::ConnectionReset.into(),
            |_| {},
            || {
                dial_calls += 1;
                Err(crate::build_mismatch_io(ours, theirs))
            },
            |_| panic!("never adopted"),
        )
        .unwrap_err();
        assert_eq!(dial_calls, 1, "must not retry after a build mismatch");
        assert_eq!(attempts, 1);
        assert_eq!(
            crate::build_mismatch(&err),
            Some(crate::BuildMismatchError { ours, theirs }),
            "typed BuildMismatchError must be preserved intact"
        );
    }

    #[test]
    fn a_permanently_broken_link_exhausts_its_retry_budget() {
        let mut attempts = 0;
        let mut waits = Vec::new();
        let result = redial::<(), ()>(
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

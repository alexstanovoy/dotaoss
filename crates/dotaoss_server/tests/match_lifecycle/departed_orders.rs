//! A departed seat cannot continue issuing orders through its existing connection.

use std::net::TcpListener;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use dotaoss_bot_sdk::{PlayError, play_seat as play};
use dotaoss_client_sdk::{IssuedOrder, Link, Transport, join};
use dotaoss_core::fountain_pos;
use dotaoss_proto::{
    ClientMsg, HeroId, Order, ReplayRecord, SeatKey, ServerMsg, SlotId, Team, Vec2,
};
use dotaoss_server::OrderDelay;
use dotaoss_server::game_loop::{MatchEnd, ServerOpts, run};
use dotaoss_server::lobby::ReservedSeat;

use crate::common::reserved_seat as seat;

fn opts(reserved: Vec<ReservedSeat>, replay: PathBuf) -> ServerOpts {
    ServerOpts {
        players: 3,
        replay: Some(replay),
        reserved,
        order_delays: vec![OrderDelay { base: 1, jitter: 0 }; 3],
        empty_after: Some(Duration::ZERO),
        ..crate::common::server_opts()
    }
}

/// Acknowledges every tick. At `leave_at` it sends `MatchAction::Leave`; then, three ticks apart, it sends an
/// order of its own for its hero, as a client that kept playing would.
struct LeaveThenOrder {
    link: Link,
    leave_at: u32,
    left_at: Option<u32>,
    injected: u32,
}

impl Transport for LeaveThenOrder {
    fn recv(&mut self) -> std::io::Result<Option<ServerMsg>> {
        self.link.recv()
    }

    fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
        self.link.send(msg)?;
        let ClientMsg::Ack { tick } = msg else {
            return Ok(());
        };
        let left_at = self.left_at;
        match left_at {
            None if tick.index() >= self.leave_at => {
                self.left_at = Some(tick.index());
                self.link
                    .send(&ClientMsg::Match(dotaoss_proto::MatchAction::Leave))
            }
            Some(left) if self.injected < 3 && tick.index() >= left + 3 * (self.injected + 1) => {
                self.injected += 1;
                self.link.send(&ClientMsg::Order {
                    seq: 1000 + self.injected,
                    unit: None,
                    order: Order::Attack {
                        target: dotaoss_proto::AttackTarget::Pos(Vec2::from_ints(7500, 7500)),
                    },
                    seen: Some(*tick),
                    queue: dotaoss_proto::QueueMode::Now,
                    layout: None,
                })
            }
            _ => Ok(()),
        }
    }
}

#[test]
fn a_seat_that_left_for_good_has_no_orders_applied_after_its_departure() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("departed_orders_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch directory");
    let replay = dir.join(format!("orders-{}.drp", std::process::id()));
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let reserved = vec![
        seat(1, "host", Team::Radiant),
        seat(2, "friend", Team::Radiant),
        seat(3, "enemy", Team::Dire),
    ];
    let server = thread::spawn({
        let replay = replay.clone();
        move || run(listener, opts(reserved, replay))
    });
    let host = {
        let address = address.clone();
        thread::spawn(move || {
            let mut link = Link::connect(&address, crate::common::IO_GUARD).expect("connected");
            let seated = join(
                &mut link,
                "host",
                HeroId::SHADOW_FIEND,
                Some(SeatKey([1; 32])),
            )
            .expect("a seat");
            let mut transport = LeaveThenOrder {
                link,
                leave_at: 60,
                left_at: None,
                injected: 0,
            };
            // The scripted decisions keep ordering the hero too, so the replay holds the seat's
            // orders from before its departure.
            assert!(matches!(
                play(&mut transport, seated, &mut (), |session| {
                    let enemy = fountain_pos(session.map(), session.enemy());
                    Some(IssuedOrder::hero(Order::Attack {
                        target: dotaoss_proto::AttackTarget::Pos(enemy),
                    }))
                }),
                Ok(_) | Err(PlayError::Closed | PlayError::Io(_))
            ));
            transport.injected
        })
    };
    let friend = {
        let address = address.clone();
        thread::spawn(move || {
            let mut link = Link::connect(&address, crate::common::IO_GUARD).expect("connected");
            let seated = join(
                &mut link,
                "friend",
                HeroId::SHADOW_FIEND,
                Some(SeatKey([2; 32])),
            )
            .expect("a seat");
            play(&mut link, seated, &mut (), |_| Vec::new()).expect("played");
        })
    };
    let enemy = {
        let address = address.clone();
        thread::spawn(move || {
            let mut link = Link::connect(&address, crate::common::IO_GUARD).expect("connected");
            let seated = join(
                &mut link,
                "enemy",
                HeroId::SHADOW_FIEND,
                Some(SeatKey([3; 32])),
            )
            .expect("a seat");
            let mut leaving = LeaveAndHangUp {
                link,
                leave_at: 240,
            };
            assert!(matches!(
                play(&mut leaving, seated, &mut (), |_| Vec::new()),
                Ok(_) | Err(PlayError::Closed | PlayError::Io(_))
            ));
        })
    };
    let injected = host.join().expect("the host thread");
    friend.join().expect("the friend thread");
    enemy.join().expect("the enemy thread");
    let end = server.join().expect("the server").expect("it ran");
    let MatchEnd::Over { report, .. } = end else {
        panic!("the match ends with a result: {end:?}");
    };
    let left = report
        .stats
        .leaves
        .iter()
        .find(|left| left.slot == SlotId::of::<0>())
        .map(|left| left.tick)
        .expect("the host's departure is reported");
    assert_eq!(
        injected, 3,
        "precondition: the seat sent its three orders after it left"
    );

    let (mut before, mut after): (u32, Vec<u32>) = (0, Vec::new());
    let mut raw: Vec<u32> = Vec::new();
    for record in crate::common::replay_records(&replay) {
        if let ReplayRecord::Orders { tick, orders } = record {
            for order in orders
                .iter()
                .filter(|order| order.slot == SlotId::of::<0>())
            {
                if tick <= left {
                    before += 1;
                } else {
                    after.push(tick.index());
                    if let dotaoss_proto::RecordedOrder::Unit {
                        order:
                            Order::Attack {
                                target: dotaoss_proto::AttackTarget::Pos(at),
                            },
                        ..
                    } = &order.order
                        && *at == Vec2::from_ints(7500, 7500)
                    {
                        raw.push(tick.index());
                    }
                }
            }
        }
    }
    let left_tick = left.index();
    assert!(
        before > 0,
        "precondition: the hero took orders before it left at tick {left_tick}"
    );
    assert!(
        after.is_empty(),
        "the seat left for good at tick {left_tick}, yet {} of its orders were applied afterwards, first at tick {}; {} of them are the raw orders it sent after MatchAction::Leave, first applied at tick {}",
        after.len(),
        after.first().copied().unwrap_or(0),
        raw.len(),
        raw.first().copied().unwrap_or(0)
    );
}

/// Acknowledges every tick; once `leave_at` is acknowledged it sends `MatchAction::Leave` and hangs up.
struct LeaveAndHangUp {
    link: Link,
    leave_at: u32,
}

impl Transport for LeaveAndHangUp {
    fn recv(&mut self) -> std::io::Result<Option<ServerMsg>> {
        self.link.recv()
    }

    fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
        self.link.send(msg)?;
        match msg {
            ClientMsg::Ack { tick } if tick.index() >= self.leave_at => {
                self.link
                    .send(&ClientMsg::Match(dotaoss_proto::MatchAction::Leave))?;
                Err(std::io::Error::other("hung up after leaving"))
            }
            _ => Ok(()),
        }
    }
}

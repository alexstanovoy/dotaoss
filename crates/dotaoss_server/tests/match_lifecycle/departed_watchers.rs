//! A key-locked spectator loses its private team view when its seat leaves permanently.

use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use dotaoss_bot_sdk::{PlayError, play_seat as play};
use dotaoss_client::{Link, Transport, greet, join};
use dotaoss_proto::{ClientMsg, HeroId, Role, SeatKey, ServerMsg, SlotId, Team};
use dotaoss_server::OrderDelay;
use dotaoss_server::game_loop::{MatchEnd, ServerOpts, run};
use dotaoss_server::lobby::ReservedSeat;

use crate::common::reserved_seat as seat;

fn opts(reserved: Vec<ReservedSeat>) -> ServerOpts {
    ServerOpts {
        players: 3,
        reserved,
        order_delays: vec![OrderDelay { base: 1, jitter: 0 }; 3],
        empty_after: Some(Duration::from_secs(5)),
        ..crate::common::server_opts()
    }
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

#[test]
fn a_key_locked_watcher_of_a_seat_that_left_for_good_gets_no_more_of_its_team_view() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let reserved = vec![
        seat(1, "host", Team::Radiant),
        seat(2, "friend", Team::Radiant),
        seat(3, "enemy", Team::Dire),
    ];
    let server = thread::spawn(move || run(listener, opts(reserved)));
    let (watching, admitted) = std::sync::mpsc::channel();
    // Admit the watcher before any player can start or leave the match.
    let watcher = {
        let address = address.clone();
        thread::spawn(move || {
            let mut link = Link::connect(&address, crate::common::IO_GUARD).expect("connected");
            greet(
                &mut link,
                Role::Spectator,
                "watcher",
                Some(SeatKey([1; 32])),
            )
            .expect("the key admits a watcher through the host's seat");
            watching.send(()).expect("watcher admitted");
            let mut views: Vec<(u32, Option<Team>)> = Vec::new();
            while let Some(message) = link.recv().expect("the watcher's feed") {
                match message {
                    ServerMsg::Ping => link.send(&ClientMsg::Pong).expect("pong"),
                    ServerMsg::Tick(rec) => views.push((rec.tick.index(), rec.view.viewer)),
                    ServerMsg::Spectate(rec) => views.push((rec.tick.index(), rec.view.viewer)),
                    ServerMsg::MatchOver { .. } => break,
                    _ => {}
                }
            }
            views
        })
    };
    admitted
        .recv_timeout(Duration::from_secs(300))
        .expect("watcher admission");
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
            let mut leaving = LeaveAndHangUp { link, leave_at: 60 };
            assert!(matches!(
                play(&mut leaving, seated, &mut (), |_| Vec::new()),
                Ok(_) | Err(PlayError::Closed | PlayError::Io(_))
            ));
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
    host.join().expect("the host thread");
    friend.join().expect("the friend thread");
    enemy.join().expect("the enemy thread");
    let views = watcher.join().expect("the watcher thread");
    let end = server.join().expect("the server").expect("it ran");
    let MatchEnd::Over { report, .. } = end else {
        panic!("the match ends with a result: {end:?}");
    };
    let left = report
        .stats
        .leaves
        .iter()
        .find(|left| left.slot == SlotId(0))
        .map(|left| left.tick.index())
        .expect("the host's departure is reported");
    assert!(
        views
            .iter()
            .any(|(tick, viewer)| *tick <= left && *viewer == Some(Team::Radiant)),
        "precondition: the watcher saw its team's view before the departure at tick {left}"
    );
    let leaked: Vec<u32> = views
        .iter()
        .filter(|(tick, viewer)| *tick > left && *viewer == Some(Team::Radiant))
        .map(|(tick, _)| *tick)
        .collect();
    assert!(
        leaked.is_empty(),
        "the seat left for good at tick {left}, yet its key-locked watcher still received its team's view {} times, first at tick {}",
        leaked.len(),
        leaked.first().copied().unwrap_or(0)
    );
}

#[test]
fn match_over_stays_terminal_when_another_spectator_disconnects_during_linger() {
    use std::io::{self, Read, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::thread;
    use std::time::Duration;

    use dotaoss_bot_sdk::play_seat;
    use dotaoss_client::{IssuedOrder, Link, Redial, Transport, greet};
    use dotaoss_proto::{
        Cheat, ClientMsg, FrameReader, HeroId, Order, PREAMBLE_LEN, Role, ServerMsg, Target, Team,
        UnitKind, WIRE_PREAMBLE_MAGIC, decode_preamble, encode_frame_to_vec, encode_preamble,
    };
    use dotaoss_server::game_loop::{MatchEnd, ServerOpts, run_with};
    use dotaoss_server::outside::{Clock, Outside, StopRequest, VirtualClock};
    use dotaoss_server::spectators::Spectators;

    const IO_TIMEOUT: Duration = crate::common::IO_GUARD;
    const LINGER: Duration = Duration::from_secs(60);

    struct TcpPeer {
        stream: TcpStream,
        frames: FrameReader,
    }

    impl Transport for TcpPeer {
        fn send(&mut self, message: &ClientMsg) -> io::Result<()> {
            self.stream
                .write_all(&encode_frame_to_vec(message).map_err(io::Error::other)?)
        }

        fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
            let mut buffer = [0; 8192];
            loop {
                if let Some(message) = self.frames.next_message().map_err(io::Error::other)? {
                    return Ok(Some(message));
                }
                let limit = buffer.len().min(self.frames.remaining_room());
                let read = self.stream.read(&mut buffer[..limit])?;
                if read == 0 {
                    return Ok(None);
                }
                self.frames
                    .push(&buffer[..read])
                    .map_err(io::Error::other)?;
            }
        }
    }

    fn receive_match_over(peer: &mut impl Transport) -> Team {
        for _ in 0..64 {
            match peer.recv().expect("read the match stream") {
                Some(ServerMsg::MatchOver { winner, .. }) => return winner,
                Some(_) => {}
                None => panic!("the server closed before MatchOver"),
            }
        }
        panic!("the server did not send MatchOver within 64 messages");
    }

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let address = listener.local_addr().expect("loopback address");
    let clock = VirtualClock::new();
    let outside = Outside::on_clock(None, StopRequest::NEVER, Clock::Virtual(clock.clone()))
        .lingering(LINGER);
    let options = ServerOpts {
        players: 1,
        cheats: true,
        spectators: Spectators::Open,
        ..crate::common::server_opts()
    };
    let server = thread::spawn(move || run_with(listener, options, outside));
    let mut staying = Link::connect(&address.to_string(), IO_TIMEOUT)
        .expect("watcher connects")
        .with_redial(Redial::OFF);
    greet(&mut staying, Role::Spectator, "staying", None).expect("watcher admitted");
    let mut stream =
        TcpStream::connect_timeout(&address, IO_TIMEOUT).expect("second watcher connects");
    stream
        .set_read_timeout(Some(IO_TIMEOUT))
        .expect("bound socket read");
    stream
        .set_write_timeout(Some(IO_TIMEOUT))
        .expect("bound socket write");
    stream
        .write_all(&encode_preamble(
            WIRE_PREAMBLE_MAGIC,
            dotaoss_core::BUILD_ID,
        ))
        .expect("write client preamble");
    let mut server_preamble = [0u8; PREAMBLE_LEN];
    stream
        .read_exact(&mut server_preamble)
        .expect("read server preamble");
    assert_eq!(
        decode_preamble(&server_preamble, WIRE_PREAMBLE_MAGIC).expect("valid server preamble"),
        dotaoss_core::BUILD_ID
    );
    let mut departing = TcpPeer {
        stream,
        frames: FrameReader::new(),
    };
    greet(&mut departing, Role::Spectator, "departing", None).expect("second watcher admitted");

    let (mut player, seated) = Link::join_with_redial(
        &address.to_string(),
        "player",
        HeroId::SVEN,
        None,
        IO_TIMEOUT,
        Redial::OFF,
    )
    .expect("player joins the Solo Mid match");
    let mut decision = 0;
    let outcome = play_seat(&mut player, seated, &mut (), |session| {
        decision += 1;
        let cheat = match decision {
            1 => Cheat::AllVision { on: true },
            2 => Cheat::StartGame,
            _ => {
                let tower = session
                    .current()
                    .and_then(|view| {
                        view.units
                            .iter()
                            .find(|unit| unit.kind == UnitKind::Tower && unit.team == Team::Dire)
                    })
                    .expect("enemy Solo Mid tower in view");
                Cheat::Destroy {
                    target: Target::Unit(tower.id),
                }
            }
        };
        vec![IssuedOrder::hero(Order::cheat(cheat))]
    })
    .expect("play to the result");
    assert_eq!(outcome.winner, Team::Radiant);
    assert_eq!(receive_match_over(&mut staying), Team::Radiant);
    assert_eq!(receive_match_over(&mut departing), Team::Radiant);

    departing
        .stream
        .shutdown(Shutdown::Write)
        .expect("watcher disconnects");
    let departing_closed = (0..16).any(|_| match departing.recv() {
        Ok(None) => true,
        Err(error) if error.kind() == io::ErrorKind::ConnectionReset => true,
        Ok(Some(ServerMsg::Ping)) => false,
        other => {
            panic!("expected the server to close the departing watcher's socket: {other:?}")
        }
    });
    assert!(
        departing_closed,
        "the server closes the departing watcher's socket"
    );
    clock.set_elapsed(LINGER);
    let after_match = std::iter::from_fn(|| staying.recv().expect("read through clean close"))
        .take(16)
        .collect::<Vec<_>>();
    let end = server
        .join()
        .expect("server thread joins")
        .expect("server completes");
    assert!(matches!(
        end,
        MatchEnd::Over {
            winner: Team::Radiant,
            ..
        }
    ));
    assert!(
        after_match.is_empty(),
        "expected MatchOver to be the last match message during linger. Got {after_match:?} after it"
    );
}

//! A seat that leaves the match for good while a teammate still plays: the match runs on for the
//! others, as Dota's does, and ends only as matches end (a side gone, or an empty match after
//! `empty_after`). The teammate here dropped its first connection and took its seat back with its
//! key: what the leaver last saw of the lobby says nothing of who plays on, so the server, not
//! the leaver's client, decides when the match ends.

use std::net::TcpListener;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use dotaoss_bot_sdk::{PlayError, play_seat as play};
use dotaoss_client_sdk::{Link, Transport, join};
use dotaoss_proto::{ClientMsg, HeroId, SeatKey, ServerMsg, Team};
use dotaoss_server::OrderDelay;
use dotaoss_server::game_loop::{MatchEnd, ServerOpts, run};
use dotaoss_server::lobby::ReservedSeat;

/// How long a test waits for what must come, at most: a hang guard, not a measure.
const HANG_GUARD: Duration = dotaoss_dev_features::hang_guard();

fn opts(reserved: Vec<ReservedSeat>) -> ServerOpts {
    ServerOpts {
        players: 3,
        reserved,
        order_delays: vec![OrderDelay { base: 1, jitter: 0 }; 3],
        empty_after: Some(Duration::ZERO),
        ..crate::common::server_opts()
    }
}

/// A link that leaves the match for good once it has acknowledged `leave_at`, and `go` has said
/// to: a seat that is still empty when its teammate's leave is heard does not count as held by
/// anyone, which is a different scenario from the one under test.
struct Leaving {
    link: Link,
    leave_at: Option<u32>,
    go: Option<Receiver<()>>,
    on_friend_left: Option<Sender<()>>,
}

impl Transport for Leaving {
    fn recv(&mut self) -> std::io::Result<Option<ServerMsg>> {
        let msg = self.link.recv()?;
        if let Some(ServerMsg::ParticipantLeft {
            slot: Some(slot), ..
        }) = &msg
            && *slot == dotaoss_proto::SlotId::of::<1>()
            && let Some(tx) = self.on_friend_left.take()
        {
            let _notified = tx.send(());
        }
        Ok(msg)
    }

    fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
        self.link.send(msg)?;
        if let (ClientMsg::Ack { tick }, Some(at)) = (msg, self.leave_at)
            && tick.index() >= at
        {
            self.leave_at = None;
            if let Some(go) = self.go.take() {
                go.recv_timeout(HANG_GUARD)
                    .expect("the teammate's seat never came back");
            }
            self.link
                .send(&ClientMsg::Match(dotaoss_proto::MatchAction::Leave))?;
            self.link
                .send(&ClientMsg::Match(dotaoss_proto::MatchAction::Leave))?;
        }
        Ok(())
    }
}

fn seat(key: u8, name: &str, team: Team) -> ReservedSeat {
    ReservedSeat {
        version: dotaoss_server::lobby::VersionSource::Client,
        key: SeatKey([key; 32]),
        name: name.to_owned(),
        team,
        kind: None,
    }
}

/// Joins `address` with `key` as `name`, leaving for good at `leave_at`, and plays to the end:
/// the team that won, and the last tick shown.
fn player(
    address: String,
    key: u8,
    name: &'static str,
    leave_at: Option<u32>,
    go: Option<Receiver<()>>,
    on_friend_left: Option<Sender<()>>,
) -> thread::JoinHandle<(Team, u32)> {
    thread::spawn(move || {
        let mut link = Link::connect(&address, crate::common::IO_GUARD).expect("connected");
        let seated = join(
            &mut link,
            name,
            HeroId::SHADOW_FIEND,
            Some(SeatKey([key; 32])),
        )
        .expect("a seat");
        let mut leaving = Leaving {
            link,
            leave_at,
            go,
            on_friend_left,
        };
        let outcome = play(&mut leaving, seated, &mut (), |_| Vec::new()).expect("played");
        (outcome.winner, outcome.ticks)
    })
}

/// The friend: drops its connection at tick 30, waits causally until the server announces its
/// departure to its teammate, then takes its seat back with its key, tells `back` and plays to the end.
fn friend_dropping_then_back(
    address: &str,
    friend_left: Receiver<()>,
    back: &Sender<()>,
) -> (Team, u32) {
    let key = Some(SeatKey([2; 32]));
    let mut first = Link::connect(address, crate::common::IO_GUARD).expect("connected");
    let seated = join(&mut first, "friend", HeroId::SHADOW_FIEND, key).expect("a seat");
    let mut dropping = Dropping {
        link: first,
        drop_at: 30,
    };
    assert!(matches!(
        play(&mut dropping, seated, &mut (), |_| Vec::new()),
        Ok(_) | Err(PlayError::Closed | PlayError::Io(_))
    ));
    drop(dropping);
    friend_left
        .recv_timeout(HANG_GUARD)
        .expect("the server released the friend's seat");
    let mut link = Link::connect(address, crate::common::IO_GUARD).expect("connected");
    let seated = join(&mut link, "friend", HeroId::SHADOW_FIEND, key).expect("reclaimed seat");
    back.send(()).expect("the host waits for the friend");
    let outcome = play(&mut link, seated, &mut (), |_| Vec::new()).expect("played");
    (outcome.winner, outcome.ticks)
}

fn recorded_leaves(path: &std::path::Path) -> Vec<dotaoss_proto::MatchLeave> {
    use std::io::Read;
    let mut stream =
        dotaoss_replay::reader::UnpackedReplay::new(std::fs::File::open(path).expect("replay"));
    let mut reader = dotaoss_proto::FrameReader::new();
    let mut buffer = [0_u8; 64 * 1024];
    let mut last_snapshot = 0;
    let mut leaves = Vec::new();
    loop {
        let limit = buffer.len().min(reader.remaining_room());
        let count = stream.read(&mut buffer[..limit]).expect("replay stream");
        if count == 0 {
            break;
        }
        reader.push(&buffer[..count]).expect("push");
        let mut join = dotaoss_replay::keyframes::JoinSkip::default();
        while let Some(record) = reader
            .next_message::<dotaoss_proto::ReplayRecord>()
            .expect("frame")
        {
            if !join.admits(&record) {
                continue;
            }
            match record {
                dotaoss_proto::ReplayRecord::Msg(ServerMsg::Spectate(rec)) => {
                    last_snapshot = rec.tick.index();
                }
                dotaoss_proto::ReplayRecord::Leave { tick, slot } => {
                    assert_eq!(
                        tick.index(),
                        last_snapshot,
                        "a departure names its acceptance boundary before the next advance"
                    );
                    leaves.push(dotaoss_proto::MatchLeave { slot, tick });
                }
                _ => {}
            }
        }
    }
    leaves
}

#[test]
fn a_match_runs_on_for_a_teammate_after_a_seat_leaves_for_good() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let reserved = vec![
        seat(1, "host", Team::Radiant),
        seat(2, "friend", Team::Radiant),
        seat(3, "enemy", Team::Dire),
    ];
    // The temporary directory: a checkout built with CARGO_TARGET_DIR has no `target/`.
    let directory = std::env::temp_dir();
    let meta = directory.join(format!("team-leave-{}.meta", std::process::id()));
    let replay = meta.with_extension("drp");
    let mut options = opts(reserved);
    options.meta = Some(meta.clone());
    options.replay = Some(replay.clone());
    let server = thread::spawn(move || run(listener, options));
    // The friend's connection drops once the match is on, and its seat is taken back with the key
    // before the host leaves: a drop in the lobby, or a leave heard while the seat is empty, are
    // other scenarios.
    let (back, host_may_leave) = channel();
    let (friend_left_tx, friend_left_rx) = channel();
    let host = player(
        address.clone(),
        1,
        "host",
        Some(60),
        Some(host_may_leave),
        Some(friend_left_tx),
    );
    let enemy = player(address.clone(), 3, "enemy", Some(240), None, None);
    let friend = {
        let address = address.clone();
        thread::spawn(move || friend_dropping_then_back(&address, friend_left_rx, &back))
    };
    host.join().expect("the host played");
    let (friend_won, friend_ticks) = friend.join().expect("the friend played");
    let (enemy_won, _) = enemy.join().expect("the enemy played");
    assert!(
        friend_ticks > 240,
        "the match ran on after the host left: the friend saw tick {friend_ticks}"
    );
    assert_eq!((friend_won, enemy_won), (Team::Radiant, Team::Radiant));
    let end = server.join().expect("the server").expect("it ran");
    assert!(
        matches!(
            end,
            MatchEnd::Over {
                winner: Team::Radiant,
                left: Some(_),
                ..
            }
        ),
        "the side that stayed won when the other left: {end:?}"
    );
    let MatchEnd::Over { report, .. } = end else {
        unreachable!()
    };
    assert_eq!(
        report
            .stats
            .leaves
            .iter()
            .map(|left| left.slot.index())
            .collect::<Vec<_>>(),
        [0, 2],
        "both permanent departures, not the dropped/reclaimed teammate"
    );
    assert!(report.stats.leaves[0].tick.index() >= 60);
    assert!(report.stats.leaves[0].tick < report.stats.leaves[1].tick);
    assert!(report.stats.leaves[1].tick.index() >= 240);
    assert!(report.stats.leaves[1].tick.index() < report.stats.duration.count());
    assert_eq!(recorded_leaves(&replay), report.stats.leaves);
    let bytes = std::fs::read(&meta).expect("metadata");
    let rebuilt = dotaoss_replay::reader::meta_of_replay_with_rules_identity(
        std::fs::File::open(&replay).expect("replay"),
        dotaoss_world::SIM_FINGERPRINT,
    )
    .expect("offline metadata");
    assert_eq!(
        rebuilt,
        dotaoss_replay::reader::ReplayMeta::Whole(bytes.clone()),
        "live and offline recording agree"
    );
    let recorded = dotaoss_replay::meta::decode(&bytes).expect("read metadata");
    let leaves: Vec<_> = recorded
        .records
        .iter()
        .filter_map(|record| match record {
            dotaoss_replay::meta::MetaRecord::Leave { tick, slot } => Some((*slot, *tick)),
            _ => None,
        })
        .collect();
    assert_eq!(
        leaves,
        report
            .stats
            .leaves
            .iter()
            .map(|left| (left.slot.index(), left.tick.index()))
            .collect::<Vec<_>>()
    );
    for path in [&meta, &replay] {
        std::fs::remove_file(path).expect("remove temp team_leave file");
    }
}

/// A link that drops its connection, without leaving, once it has acknowledged `drop_at`.
struct Dropping {
    link: Link,
    drop_at: u32,
}

impl Transport for Dropping {
    fn recv(&mut self) -> std::io::Result<Option<ServerMsg>> {
        self.link.recv()
    }

    fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
        self.link.send(msg)?;
        match msg {
            ClientMsg::Ack { tick } if tick.index() >= self.drop_at => {
                Err(std::io::Error::other("dropped"))
            }
            _ => Ok(()),
        }
    }
}

/// Every seat drops its connection mid-match, nobody leaving for good: the seats may be taken
/// back, so the match waits, and once every seat has been empty for `empty_after` it ends with
/// no result (the server of a client-hosted game that everyone left ends by itself).
#[test]
fn a_match_everyone_dropped_ends_once_it_was_empty_long_enough() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let mut opts = opts(vec![
        seat(1, "host", Team::Radiant),
        seat(2, "friend", Team::Radiant),
        seat(3, "enemy", Team::Dire),
    ]);
    opts.empty_after = Some(Duration::from_secs(1));
    // The temporary directory: a checkout built with CARGO_TARGET_DIR has no `target/`.
    let directory = std::env::temp_dir();
    let meta = directory.join(format!("team-drop-{}.meta", std::process::id()));
    opts.meta = Some(meta.clone());
    let (ended, end) = std::sync::mpsc::channel();
    thread::spawn(move || {
        ended
            .send(run(listener, opts))
            .expect("test awaits server end");
    });
    let players: Vec<_> = [(1, "host"), (2, "friend"), (3, "enemy")]
        .into_iter()
        .map(|(key, name)| {
            let address = address.clone();
            thread::spawn(move || {
                let mut link = Link::connect(&address, crate::common::IO_GUARD).expect("connected");
                let seated = join(
                    &mut link,
                    name,
                    HeroId::SHADOW_FIEND,
                    Some(SeatKey([key; 32])),
                )
                .expect("a seat");
                let mut dropping = Dropping { link, drop_at: 30 };
                // Ends when the link drops itself: the connection goes with it.
                assert!(matches!(
                    play(&mut dropping, seated, &mut (), |_| Vec::new()),
                    Ok(_) | Err(PlayError::Closed | PlayError::Io(_))
                ));
            })
        })
        .collect();
    for player in players {
        player.join().expect("a player");
    }
    let end = end
        .recv_timeout(HANG_GUARD)
        .expect("the empty match ended")
        .expect("it ran");
    assert_eq!(
        end,
        MatchEnd::Abandoned {
            leaves: Vec::new(),
            absent: Vec::new()
        },
        "no result for a match nobody plays"
    );
    let recorded = dotaoss_replay::meta::decode(&std::fs::read(&meta).expect("metadata"))
        .expect("read metadata");
    std::fs::remove_file(&meta).expect("remove temp meta");
    assert!(!recorded.complete);
    assert!(
        !recorded
            .records
            .iter()
            .any(|record| matches!(record, dotaoss_replay::meta::MetaRecord::Leave { .. })),
        "ordinary disconnections remain reconnectable even when the server abandons an empty match"
    );
}

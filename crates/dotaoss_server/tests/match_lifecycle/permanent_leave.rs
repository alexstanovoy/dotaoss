//! Permanent departures remain final and survive a capped replay.

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use dotaoss_bot_sdk::{PlayError, play_seat as play};
use dotaoss_client_sdk::{Link, Transport, join};
use dotaoss_proto::{ClientMsg, HeroId, SeatKey, ServerMsg, Team};
use dotaoss_replay::meta::{MetaRecord, decode};
use dotaoss_server::OrderDelay;
use dotaoss_server::game_loop::{MatchEnd, ServerOpts, run};
use dotaoss_server::lobby::ReservedSeat;

use crate::common::reserved_seat as seat;

fn opts(reserved: Vec<ReservedSeat>) -> ServerOpts {
    ServerOpts {
        players: 3,
        reserved,
        order_delays: vec![OrderDelay { base: 1, jitter: 0 }; 3],
        empty_after: Some(Duration::ZERO),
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

/// Acknowledges every tick; once `leave_at` is acknowledged it sends `MatchAction::Leave` and plays on.
struct LeaveAndStay {
    link: Link,
    leave_at: u32,
    sent: bool,
}

impl Transport for LeaveAndStay {
    fn recv(&mut self) -> std::io::Result<Option<ServerMsg>> {
        self.link.recv()
    }

    fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
        self.link.send(msg)?;
        if let ClientMsg::Ack { tick } = msg
            && tick.index() >= self.leave_at
            && !self.sent
        {
            self.sent = true;
            self.link
                .send(&ClientMsg::Match(dotaoss_proto::MatchAction::Leave))?;
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// The key was refused after the holder left for good.
    Refused,
    /// The key took the seat again after the holder left for good.
    Reseated,
}

/// The host leaves at tick 60, hangs up, waits causally for the server to announce its departure
/// to its teammate, and then asks for its seat back with its key.
fn host_leaves_then_asks_again(address: &str, host_left: mpsc::Receiver<()>) -> Verdict {
    let mut link = Link::connect(address, crate::common::IO_GUARD).expect("connected");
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
    drop(leaving);
    host_left
        .recv_timeout(crate::common::IO_GUARD)
        .expect("server released departed host seat");
    let mut again = Link::connect(address, crate::common::IO_GUARD).expect("connected");
    match join(
        &mut again,
        "host",
        HeroId::SHADOW_FIEND,
        Some(SeatKey([1; 32])),
    ) {
        Ok(_) => Verdict::Reseated,
        Err(error) => {
            assert!(
                !error.to_string().contains("SeatHeld"),
                "seat should be released, not held: {error}"
            );
            Verdict::Refused
        }
    }
}

struct WatchHostLeft {
    link: Link,
    tx: Option<mpsc::Sender<()>>,
}

impl Transport for WatchHostLeft {
    fn recv(&mut self) -> std::io::Result<Option<ServerMsg>> {
        let msg = self.link.recv()?;
        if let Some(ServerMsg::ParticipantLeft {
            slot: Some(slot), ..
        }) = &msg
            && *slot == dotaoss_proto::SlotId::of::<0>()
            && let Some(tx) = self.tx.take()
        {
            let _notified = tx.send(());
        }
        Ok(msg)
    }

    fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
        self.link.send(msg)
    }
}

#[test]
fn a_seat_whose_holder_left_for_good_is_not_taken_back_with_its_key() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let reserved = vec![
        seat(1, "host", Team::Radiant),
        seat(2, "friend", Team::Radiant),
        seat(3, "enemy", Team::Dire),
    ];
    let server = thread::spawn(move || run(listener, opts(reserved)));
    let (host_left_tx, host_left_rx) = mpsc::channel();
    let host = {
        let address = address.clone();
        thread::spawn(move || host_leaves_then_asks_again(&address, host_left_rx))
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
            let mut watching = WatchHostLeft {
                link,
                tx: Some(host_left_tx),
            };
            play(&mut watching, seated, &mut (), |_| Vec::new()).expect("played");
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
    let verdict = host.join().expect("the host thread");
    friend.join().expect("the friend thread");
    enemy.join().expect("the enemy thread");
    let end = server.join().expect("the server").expect("it ran");
    let MatchEnd::Over { report, .. } = end else {
        panic!("the match ends with a result: {end:?}");
    };
    assert_eq!(
        verdict,
        Verdict::Refused,
        "the host sent MatchAction::Leave at tick 60 and its departure is recorded at {:?}; \
         its key still took the seat back",
        report.stats.leaves
    );
}

/// A cap large enough for compact `MatchStart` plus opening ticks when unreserved, yet reached
/// well before tick 900 (the whole 900-tick replay compresses to ~50 KiB).
const CAP: u64 = 20 << 10;
/// A cap smaller than the 56-byte header plus compressed `MatchStart`, so the prefix closes
/// before `MatchStart` and carries no trailer.
const PRE_START_CAP: u64 = 160;

#[test]
fn a_departure_after_the_replay_cap_is_in_the_metadata_the_result_reports() {
    for (cap, has_trailer, reason) in [
        (
            PRE_START_CAP,
            false,
            "a prefix capped before MatchStart has no trailer",
        ),
        (CAP, true, "a trailer fits inside its whole-file cap"),
    ] {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("permanent_leave_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch directory");
        let replay = dir.join(format!("cap-{}-{cap}.drp", std::process::id()));
        let meta = replay.with_extension("meta");
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = listener.local_addr().expect("bound").to_string();
        let options = ServerOpts {
            replay: Some(replay.clone()),
            replay_max_bytes: Some(cap),
            meta: Some(meta.clone()),
            players: 2,
            dummy_seat: true,
            order_delays: Vec::new(),
            empty_after: None,
            map: dotaoss_core::DOTA_ID,
            rules: dotaoss_proto::RulePreset::SoloMid,
            seed: Some(3),
            ..opts(Vec::new())
        };
        let server = thread::spawn(move || run(listener, options));
        let (link, seated) =
            crate::common::join_seat(&address, "leaver", HeroId::SHADOW_FIEND, None)
                .expect("a seat");
        let mut leaving = LeaveAndStay {
            link,
            leave_at: 900,
            sent: false,
        };
        assert!(matches!(
            play(&mut leaving, seated, &mut (), |_| Vec::new()),
            Ok(_) | Err(PlayError::Closed | PlayError::Io(_))
        ));
        let end = server.join().expect("the server").expect("it ran");
        let MatchEnd::Over {
            report,
            replay_truncated,
            ..
        } = end
        else {
            panic!("the match ends with a result: {end:?}");
        };
        assert!(
            replay_truncated,
            "precondition: the replay was closed at its cap"
        );
        let reported: Vec<(u8, u32)> = report
            .stats
            .leaves
            .iter()
            .map(|left| (left.slot.index(), left.tick.index()))
            .collect();
        assert!(
            !reported.is_empty(),
            "precondition: the result reports the departure"
        );
        let recorded = decode(&std::fs::read(&meta).expect("metadata")).expect("metadata decodes");
        let leaves: Vec<(u8, u32)> = recorded
            .records
            .iter()
            .filter_map(|record| match record {
                MetaRecord::Leave { slot, tick } => Some((*slot, *tick)),
                _ => None,
            })
            .collect();
        assert_eq!(
            leaves, reported,
            "the metadata of a replay closed at its cap lost the departure the result reports"
        );
        let file_size = std::fs::metadata(&replay).expect("replay size").len();
        assert!(
            file_size <= cap,
            "capped replay {file_size} B exceeded cap {cap} B"
        );
        let prefix =
            dotaoss_replay::trailer::find(&mut std::fs::File::open(&replay).expect("replay"))
                .expect("trailer read");
        assert_eq!(prefix.is_some(), has_trailer, "{reason}");
        if let Some(prefix) = prefix {
            let prefix = decode(&prefix).expect("prefix metadata");
            assert!(
                !prefix.complete,
                "a capped prefix carries no later match result"
            );
            assert!(
                !prefix
                    .records
                    .iter()
                    .any(|record| matches!(record, MetaRecord::Leave { .. })),
                "the prefix trailer must not describe the later departure"
            );
        }
    }
}

#[test]
fn public_profile_provenance_survives_full_and_capped_replays_without_seat_secrets() {
    use dotaoss_replay::meta::Profiles;
    for (label, context) in [
        ("local", Profiles::default()),
        (
            "public",
            Profiles::new(
                Some("wss://match.example/control".into()),
                vec![(0, Some(42)), (1, None)],
            )
            .expect("public context"),
        ),
    ] {
        for cap in [None, Some(CAP * 2)] {
            let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
                .join(format!("profile-provenance-{}", std::process::id()));
            std::fs::create_dir_all(&dir).expect("scratch");
            let replay = dir.join(format!("{label}-{cap:?}.drp"));
            let meta = replay.with_extension("meta");
            let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
            let address = listener.local_addr().expect("address").to_string();
            let options = ServerOpts {
                replay: Some(replay.clone()),
                meta: Some(meta.clone()),
                replay_max_bytes: cap,
                players: 2,
                dummy_seat: true,
                order_delays: Vec::new(),
                empty_after: None,
                ..opts(Vec::new())
            };
            let launch = context.clone();
            let server = thread::spawn(move || {
                dotaoss_server::game_loop::run_with_profiles(
                    listener,
                    options,
                    launch,
                    dotaoss_server::outside::Outside::default(),
                )
            });
            let (link, seated) =
                crate::common::join_seat(&address, "player", HeroId::SHADOW_FIEND, None)
                    .expect("seat");
            let mut leaving = LeaveAndStay {
                link,
                leave_at: 900,
                sent: false,
            };
            assert!(matches!(
                play(&mut leaving, seated, &mut (), |_| Vec::new()),
                Ok(_) | Err(PlayError::Closed | PlayError::Io(_))
            ));
            let end = server
                .join()
                .expect("server thread")
                .expect("server result");
            assert!(matches!(end, MatchEnd::Over { .. }));
            let full = decode(&std::fs::read(&meta).expect("sidecar")).expect("metadata");
            assert!(full.complete);
            assert_eq!(
                full.profiles(),
                Some(context.clone()),
                "sidecar identifies the matchmaker and public accounts"
            );
            let carried =
                dotaoss_replay::trailer::find(&mut std::fs::File::open(&replay).expect("replay"))
                    .expect("trailer read")
                    .expect("trailer");
            let prefix = decode(&carried).expect("prefix metadata");
            assert_eq!(prefix.profiles(), Some(context.clone()));
            assert_eq!(
                prefix.complete,
                cap.is_none(),
                "a capped trailer describes only its recorded prefix"
            );
            if let Some(cap) = cap {
                assert!(std::fs::metadata(&replay).expect("size").len() <= cap);
            }
            std::fs::remove_file(replay).expect("remove replay");
            std::fs::remove_file(meta).expect("remove metadata");
        }
    }
}

#[test]
fn a_mismatched_public_profile_roster_is_rejected_before_ready() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_dotaoss_server"))
        .args([
            "--port",
            "0",
            "--players",
            "2",
            "--matchmaker",
            "wss://match.example/control",
            "--profile-accounts",
            "42",
        ])
        .env_remove("DOTAOSS_SEATS")
        .env_remove("DOTAOSS_REFEREE_KEY")
        .output()
        .expect("server exits after invalid launch context");
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("profile accounts must match the roster in slot order")
    );
    assert!(
        !String::from_utf8_lossy(&output.stdout)
            .lines()
            .any(|line| line == "READY"),
        "invalid provenance must not advertise a usable server"
    );
}

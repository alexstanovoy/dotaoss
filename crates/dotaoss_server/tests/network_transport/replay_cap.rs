//! A replay under a size cap: the server closes the file whole before it grows past the cap, plays
//! the match on, and ends it with its result and the news that the replay was cut short.

use std::net::TcpListener;
use std::thread;

use dotaoss_bot_sdk::play_seat as play;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::fountain_pos;
use dotaoss_proto::{FrameReader, HeroId, Order, ReplayRecord, ServerMsg};
use dotaoss_replay::reader::UnpackedReplay;
use dotaoss_server::game_loop::{MatchEnd, ServerOpts, run};

fn opts() -> ServerOpts {
    ServerOpts {
        seed: Some(3),
        dummy_seat: true,
        empty_after: None,
        ..crate::common::server_opts()
    }
}

/// A cap the opening of the match (the full snapshots) fills long before its end.
const CAP: u64 = 64 << 10;

#[test]
fn a_replay_over_its_cap_is_closed_whole_and_the_match_is_played_on() {
    let path = std::env::temp_dir().join(format!("dotaoss-replay-cap-{}.drp", std::process::id()));
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let mut options = opts();
    options.replay = Some(path.clone());
    options.replay_max_bytes = Some(CAP);
    let server = thread::spawn(move || run(listener, options));
    let (mut link, seated) =
        crate::common::join_seat(&address, "attack-move", HeroId::SHADOW_FIEND, None)
            .expect("a seat");
    play(&mut link, seated, &mut (), |session| {
        let enemy = fountain_pos(session.map(), session.enemy());
        Some(IssuedOrder::hero(Order::Attack {
            target: dotaoss_proto::AttackTarget::Pos(enemy),
        }))
    })
    .expect("the match is played to its end");
    let end = server
        .join()
        .expect("the server thread")
        .expect("a clean end");
    let MatchEnd::Over {
        replay_truncated, ..
    } = end
    else {
        panic!("the match ends with a result: {end:?}");
    };
    assert!(replay_truncated, "the result says the replay was cut short");

    let size = std::fs::metadata(&path).expect("the replay").len();
    assert!(size <= CAP, "{size} bytes under the cap of {CAP}");
    let mut unpacked = UnpackedReplay::new(std::fs::File::open(&path).expect("the replay"));
    let mut reader = FrameReader::new();
    let mut chunk = vec![0u8; 64 * 1024];
    let (mut records, mut over) = (0, false);
    let mut join = dotaoss_replay::keyframes::JoinSkip::default();
    loop {
        while let Some(record) = reader
            .next_message::<ReplayRecord>()
            .expect("a whole record")
        {
            if !join.admits(&record) {
                continue;
            }
            records += 1;
            over |= matches!(record, ReplayRecord::Msg(ServerMsg::MatchOver { .. }));
        }
        let limit = chunk.len().min(reader.remaining_room());
        let read = std::io::Read::read(&mut unpacked, &mut chunk[..limit])
            .expect("a stream closed whole unpacks to its end");
        if read == 0 {
            break;
        }
        reader.push(&chunk[..read]).expect("push");
    }
    std::fs::remove_file(&path).expect("remove temp replay_cap file");
    assert!(records > 1, "the replay holds the match's opening");
    assert!(!over, "the match went on past the end of the replay");
}

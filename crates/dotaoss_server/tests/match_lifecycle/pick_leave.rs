//! A seat that leaves for good during the picks ([`ClientMsg::LeaveGame`] in the lobby) cancels
//! the match, as Dota cancels one abandoned during hero selection: the server ends with no
//! result, and the seat that stayed is never shown a match. The leaver here does what a client's
//! LEAVE does after a DISCONNECT: it takes its seat again with its key, then leaves.

use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use dotaoss_client::{Link, Transport, greet};
use dotaoss_proto::{ClientMsg, HeroId, Role, SeatKey, ServerMsg, SlotId};
use dotaoss_server::game::OrderDelay;
use dotaoss_server::game_loop::{MatchEnd, ServerOpts, run};

fn opts() -> ServerOpts {
    ServerOpts {
        order_delays: vec![OrderDelay { base: 1, jitter: 0 }; 2],
        empty_after: Some(Duration::from_secs(5)),
        ..crate::common::server_opts()
    }
}

/// A seat taken with `key` and a hero picked, not ready.
fn sit(address: &str, name: &str, key: SeatKey) -> Link {
    let mut link = Link::connect(address, crate::common::IO_GUARD).expect("connected");
    greet(&mut link, Role::Player, name, Some(key)).expect("a seat");
    link.send(&ClientMsg::PickHero {
        hero: HeroId::SHADOW_FIEND,
    })
    .expect("a pick");
    link
}

fn wait_for_seat(link: &mut Link, watched: SlotId, held: bool) {
    loop {
        let msg = link
            .recv()
            .expect("the link holds")
            .expect("the server is in its lobby");
        if let ServerMsg::LobbyState { slots, .. } = msg
            && slots
                .iter()
                .any(|slot| slot.slot == watched && slot.role.is_some() == held)
        {
            return;
        }
    }
}

#[test]
fn a_seat_that_leaves_during_the_picks_cancels_the_match() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let (ended, end) = std::sync::mpsc::channel();
    thread::spawn(move || {
        ended
            .send(run(listener, opts()))
            .expect("test awaits server end");
    });
    let (leaver, stayer) = (SeatKey([1; 32]), SeatKey([2; 32]));
    let mut stays = sit(&address, "stays", stayer);
    let leaver_link = sit(&address, "leaves", leaver);
    wait_for_seat(&mut stays, SlotId(1), true);
    // Take the same seat back once the other client sees it become free.
    drop(leaver_link);
    wait_for_seat(&mut stays, SlotId(1), false);
    let mut back = Link::connect(&address, crate::common::IO_GUARD).expect("connected");
    greet(&mut back, Role::Player, "leaves", Some(leaver)).expect("the seat is back");
    back.send(&ClientMsg::LeaveGame).expect("left");
    let end = end
        .recv_timeout(crate::common::IO_GUARD)
        .expect("the server ended")
        .expect("ran");
    assert_eq!(
        end,
        MatchEnd::Abandoned {
            leaves: vec![dotaoss_proto::MatchLeave {
                slot: dotaoss_proto::SlotId(1),
                tick: 0
            }],
            absent: Vec::new()
        },
        "the match is cancelled: no result"
    );
    // The seat that stayed was never shown a match.
    loop {
        match stays.recv() {
            Ok(Some(ServerMsg::MatchStart { .. } | ServerMsg::Snapshot { .. })) => {
                panic!("a match began after a seat left during the picks")
            }
            Ok(Some(_)) => {}
            // The server closed it: the match is over for it too.
            Ok(None) => break,
            Err(error) => panic!("the seat that stayed was not let go: {error}"),
        }
    }
}

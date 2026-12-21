//! The client library's bot loop plays a lockstep match against the server
//! over a real socket, to its end: the loop of the `attack_move` example,
//! over a compressed link as a bot far from its server would ask for.

use std::net::TcpListener;
use std::thread;

use dotaoss_bot_sdk::play_seat as play;
use dotaoss_client::{IssuedOrder, Transport};
use dotaoss_core::fountain_pos;
use dotaoss_proto::{ClientMsg, Codec, HeroId, ItemId, Order, ServerMsg, SlotId, Team, TickMode};
use dotaoss_server::game_loop::{MatchEnd, ServerOpts, run};
use dotaoss_server::spectators::Spectators;

fn opts() -> ServerOpts {
    ServerOpts {
        seed: Some(3),
        dummy_seat: true,
        empty_after: None,
        ..crate::common::server_opts()
    }
}

fn spectator_scenery(link: &mut dotaoss_client::Link, seat: &mut dotaoss_client::Seat) {
    for _ in 0..4096 {
        let message = link
            .recv()
            .expect("spectator link holds")
            .expect("spectator receives scenery");
        let scenery = matches!(message, ServerMsg::Scenery { .. });
        seat.ingest(message, &mut ())
            .expect("valid reconnect messages are accepted");
        if scenery {
            return;
        }
    }
    panic!("the spectator did not receive scenery");
}

#[test]
fn a_spectator_reconnects_during_picks_and_plays_after_the_scenery_is_repeated() {
    use dotaoss_client::{Endpoint, Link, Redial, Seat, SessionOptions};
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let mut options = opts();
    options.players = 1;
    options.dummy_seat = false;
    options.mode = TickMode::Realtime;
    options.spectators = Spectators::Open;
    let server = thread::spawn(move || run(listener, options));
    let connect = || {
        Link::open(
            Endpoint::parse(&address).expect("an endpoint"),
            crate::common::IO_GUARD,
        )
        .expect("connected")
        .with_redial(Redial::OFF)
    };
    let mut seat = Seat::watching(SessionOptions::default());
    let mut link = connect();
    let hello = ClientMsg::hello(dotaoss_proto::Role::Spectator, "watching", None);
    link.send(&hello).expect("send first hello");
    spectator_scenery(&mut link, &mut seat);
    let trees = seat
        .scenery()
        .expect("real scenery was received")
        .1
        .to_vec();
    assert!(!trees.is_empty(), "real scenery was received");
    link = connect();
    link.send(&hello).expect("send reconnect hello");
    spectator_scenery(&mut link, &mut seat);
    assert_eq!(
        seat.scenery().expect("repeated scenery").1,
        trees.as_slice()
    );
    let (mut driver, _) =
        crate::common::join_seat(&address, "driver", HeroId::SHADOW_FIEND, None).expect("a seat");
    for _ in 0..4096 {
        if seat.session().and_then(|s| s.current()).is_some() {
            break;
        }
        let message = link
            .recv()
            .expect("spectator link holds")
            .expect("match starts for reconnected spectator");
        seat.ingest(message, &mut ())
            .expect("the match stream remains valid");
    }
    assert!(
        seat.session().and_then(|s| s.current()).is_some(),
        "the match starts for the reconnected spectator"
    );
    driver
        .send(&ClientMsg::Match(dotaoss_proto::MatchAction::Leave))
        .expect("end the match");
    server.join().expect("server thread").expect("match ended");
}

/// A participant joining before the match starts is told the map and its trees right after the
/// welcome, ahead of the lobby and the match start, and the match start states the same list: a
/// client builds the scenery before the hero is picked.
#[test]
fn a_participant_joining_before_the_start_is_told_the_trees_the_match_will_state() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    thread::spawn(move || run(listener, opts()));
    let (mut link, _) =
        crate::common::join_seat(&address, "scenery", HeroId::SHADOW_FIEND, None).expect("a seat");
    let (mut told, mut order) = (None, Vec::new());
    let info = loop {
        match link.recv().expect("the server speaks") {
            Some(ServerMsg::Scenery { map, trees }) => {
                order.push("Scenery");
                told = Some((map, trees));
            }
            Some(ServerMsg::LobbyState { .. }) => order.push("LobbyState"),
            Some(ServerMsg::MatchStart { info }) => break info,
            _ => {}
        }
    };
    let (map, trees) = told.expect("the trees were told before the start");
    assert_eq!(
        order.first(),
        Some(&"Scenery"),
        "told ahead of the lobby: {order:?}"
    );
    assert_eq!(map, info.map, "the map");
    assert!(!trees.is_empty(), "the map has trees");
    assert_eq!(trees, info.trees, "the match states the trees it was told");
}

#[test]
fn the_attack_move_bot_plays_a_lockstep_match_to_its_end() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let server = thread::spawn(move || run(listener, opts()));
    let (mut link, seated) =
        crate::common::join_seat(&address, "attack-move", HeroId::SHADOW_FIEND, None)
            .expect("a seat");
    link.send(&ClientMsg::Compress(Codec::Deflate))
        .expect("the request goes out");
    // While the hero lies dead it still shops, as a Dota player does: one
    // Tango a death, into its persistent inventory.
    let (mut shopped, mut carried, mut stashed) = (false, false, false);
    let outcome = play(&mut link, seated, &mut (), |session| {
        let enemy = fountain_pos(session.map(), session.enemy());
        let me = session.own_player();
        carried |= me.and_then(|me| me.kit.as_ref()).is_some_and(|kit| {
            kit.items
                .iter()
                .flatten()
                .any(|item| item.id == ItemId::TANGO)
        });
        let stash = me.and_then(|me| me.stash.as_ref());
        stashed |=
            stash.is_some_and(|stash| stash.iter().flatten().any(|item| item.id == ItemId::TANGO));
        let dead = session.own_hero().is_none();
        let buy = dead && !shopped;
        shopped = dead;
        [
            buy.then_some(IssuedOrder::hero(Order::Buy {
                item: ItemId::TANGO,
            })),
            Some(IssuedOrder::hero(Order::Attack {
                target: dotaoss_proto::AttackTarget::Pos(enemy),
            })),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
    })
    .expect("the match is played to its end");
    assert!(carried, "a Tango bought while dead enters the carried kit");
    assert!(
        !stashed,
        "the available inventory takes priority over the stash"
    );
    assert_eq!(
        (outcome.slot, outcome.team),
        (SlotId::of::<0>(), Team::Radiant)
    );
    assert!(outcome.ticks > 0);
    assert_eq!(
        outcome.rejections, 0,
        "only a live hero is sent a body's orders; the shop takes a dead one's"
    );
    assert!(
        outcome.unsent_while_dead > 0,
        "the hero fell under the tower and was held back while dead"
    );
    server
        .join()
        .expect("the server thread")
        .expect("a clean end");
}

/// Dota's LEAVE GAME: the seat that leaves a running match loses it at once, and the server names
/// the leaver. A seat that merely disconnects is waited for.
#[test]
fn a_seat_that_leaves_loses_the_match() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let mut options = opts();
    options.mode = TickMode::Realtime;
    options.dummy_seat = false;
    let server = thread::spawn(move || run(listener, options));
    let (mut stayer, seated) =
        crate::common::join_seat(&address, "stays", HeroId::SHADOW_FIEND, None).expect("a seat");
    let (mut leaver, _) =
        crate::common::join_seat(&address, "leaves", HeroId::SHADOW_FIEND, None).expect("a seat");
    let stays = thread::spawn(move || play(&mut stayer, seated, &mut (), |_| Vec::new()));
    // The match runs once a snapshot comes.
    while !matches!(
        leaver.recv().expect("the link holds"),
        Some(ServerMsg::Tick(_))
    ) {}
    leaver
        .send(&ClientMsg::Match(dotaoss_proto::MatchAction::Leave))
        .expect("sent");
    drop(leaver);
    let end = server.join().expect("the server thread").expect("an end");
    let MatchEnd::Over { winner, left, .. } = end else {
        panic!("the match ends with a result: {end:?}");
    };
    assert_eq!((winner, left), (Team::Radiant, Some(1)));
    stays.join().expect("the stayer").expect("it saw the end");
}

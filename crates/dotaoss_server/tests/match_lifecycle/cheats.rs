//! Dota's cheats end to end: a client types each command (in its chat or
//! console form, through the client library's parser) into a lockstep match
//! over a real socket, and sees what it did in the views that come back; a
//! match without cheats refuses every one; the replay records that cheats
//! were on and every cheat used; and a match of several reserved seats (what the
//! matchmaking service launches for people playing each other) cannot be started with them,
//! while one reserved seat (a service's Demo Hero) and a lobby whose owner turned them on
//! (`--lobby-cheats`) can.

use std::path::PathBuf;
use std::thread;

use dotaoss_client_sdk::{Ingested, IssuedOrder, Link, Seat, SessionOptions, Transport};
use dotaoss_proto::{Cheat, HeroId, MapId, Order, RejectReason, ServerMsg, SlotId};
use dotaoss_server::game_loop::{ServerOpts, check_opts};
use dotaoss_server::lobby::ReservedSeat;

use crate::common::serve;

fn opts(cheats: bool, replay: Option<PathBuf>) -> ServerOpts {
    ServerOpts {
        players: 1,
        replay,
        map: MapId(1),
        rules: dotaoss_proto::RulePreset::Default,
        cheats,
        ..crate::common::server_opts()
    }
}

#[test]
fn several_reserved_seats_cheat_only_in_a_lobby_that_turned_them_on() {
    let mut reserved = opts(true, None);
    reserved.players = 2;
    reserved.reserved = (0..2)
        .map(|seat| ReservedSeat {
            version: dotaoss_server::lobby::VersionSource::Client,
            key: dotaoss_proto::SeatKey([seat; 32]),
            name: format!("p{seat}"),
            team: if seat == 0 {
                dotaoss_proto::Team::Radiant
            } else {
                dotaoss_proto::Team::Dire
            },
            kind: None,
        })
        .collect();
    assert!(
        check_opts(&reserved).is_err(),
        "matchmaking's matches stay clean"
    );
    // A lobby whose owner turned cheats on, as the service says with --lobby-cheats.
    reserved.lobby_cheats = true;
    assert!(check_opts(&reserved).is_ok(), "a lobby's match may cheat");
    reserved.cheats = false;
    assert!(
        check_opts(&reserved).is_err(),
        "lobby cheats without cheats are no option"
    );
    reserved.lobby_cheats = false;
    assert!(check_opts(&reserved).is_ok());
    // A lone reserved seat has nobody to cheat against: a Demo Hero.
    let mut demo = opts(true, None);
    demo.players = 1;
    demo.reserved = reserved.reserved[..1].to_vec();
    assert!(check_opts(&demo).is_ok(), "one seat may cheat");
    assert!(
        check_opts(&opts(true, None)).is_ok(),
        "a local match may cheat"
    );
}

#[test]
fn a_queued_launch_refuses_the_hero_demo_without_cheats() {
    // What a matchmaking service launches for people playing each other: several reserved
    // seats and no cheats. The refusal is the one every way of setting up a match gives.
    let mut queued = opts(false, None);
    queued.map = dotaoss_core::DEMO_ID;
    queued.rules = dotaoss_proto::RulePreset::HeroDemo;
    queued.players = 2;
    queued.reserved = (0..2)
        .map(|seat| ReservedSeat {
            version: dotaoss_server::lobby::VersionSource::Client,
            key: dotaoss_proto::SeatKey([seat; 32]),
            name: format!("p{seat}"),
            team: if seat == 0 {
                dotaoss_proto::Team::Radiant
            } else {
                dotaoss_proto::Team::Dire
            },
            kind: None,
        })
        .collect();
    assert_eq!(
        check_opts(&queued),
        Err("rules 'hero_demo' require cheats on (--cheats)".to_owned())
    );
    // A lobby whose owner turned cheats on may play it.
    queued.cheats = true;
    queued.lobby_cheats = true;
    assert_eq!(check_opts(&queued), Ok(()));
}

#[test]
fn multi_reserved_seat_hero_demo_startup_enforces_cheats_and_lobby_cheats() {
    let make = |players: u8, cheats: bool, lobby_cheats: bool| {
        let mut o = opts(cheats, None);
        o.map = dotaoss_core::DEMO_ID;
        o.rules = dotaoss_proto::RulePreset::HeroDemo;
        o.players = players;
        o.lobby_cheats = lobby_cheats;
        o.reserved = (0..players)
            .map(|seat| ReservedSeat {
                version: dotaoss_server::lobby::VersionSource::Client,
                key: dotaoss_proto::SeatKey([seat; 32]),
                name: format!("p{seat}"),
                team: if seat % 2 == 0 {
                    dotaoss_proto::Team::Radiant
                } else {
                    dotaoss_proto::Team::Dire
                },
                kind: None,
            })
            .collect();
        o
    };
    assert!(
        check_opts(&make(2, false, false)).is_err(),
        "2 reserved seats without cheats on map 3 refused"
    );
    assert!(
        check_opts(&make(2, true, false)).is_err(),
        "2 reserved seats with --cheats but without --lobby-cheats on map 3 refused"
    );
    assert!(
        check_opts(&make(2, false, true)).is_err(),
        "2 reserved seats with --lobby-cheats without --cheats refused"
    );
    assert_eq!(
        check_opts(&make(2, true, true)),
        Ok(()),
        "2 reserved seats with --cheats and --lobby-cheats on map 3 accepted"
    );
    assert!(
        check_opts(&make(1, false, false)).is_err(),
        "1 reserved seat without cheats on map 3 refused"
    );
    assert_eq!(
        check_opts(&make(1, true, false)),
        Ok(()),
        "1 reserved seat with --cheats on map 3 (solo Demo Hero) accepted"
    );
}

fn send_order(
    link: &mut Link,
    session: &mut dotaoss_client_sdk::ClientSession,
    issued: IssuedOrder,
) {
    let mut ready = session.seated().expect("seated");
    let seen = ready.latest();
    ready
        .issue_unchecked(issued, seen, |outgoing| {
            link.send(&outgoing.clone().message())
        })
        .expect("issued and sent");
}

fn probe_departed_hero_orders(
    address: &str,
    name: &str,
    key: u8,
    orders: &[fn(dotaoss_proto::EntityId) -> IssuedOrder],
    ready_rx: std::sync::mpsc::Receiver<()>,
    done_tx: std::sync::mpsc::Sender<()>,
) -> Vec<RejectReason> {
    use dotaoss_proto::{ClientMsg, SeatKey};
    let (mut link, seated) = crate::common::join_seat(
        address,
        name,
        HeroId::SHADOW_FIEND,
        Some(SeatKey([key; 32])),
    )
    .expect("peer seated");
    let mut seat = Seat::new(seated, SessionOptions::default());
    let mut ready = false;
    let mut sent = 0usize;
    let mut waiting = false;
    let mut refusals = Vec::new();
    for _ in 0..2_000 {
        let Ok(Some(msg)) = link.recv() else { break };
        match seat.ingest(msg, &mut ()).expect("sound") {
            Ingested::Rejected { reason, .. } => {
                refusals.push(reason);
                waiting = false;
                if refusals.len() == orders.len() {
                    done_tx.send(()).expect("notify main probe thread");
                }
            }
            Ingested::Tick { .. } => {
                if !ready && ready_rx.try_recv().is_ok() {
                    ready = true;
                }
                let session = seat.session_mut().expect("started");
                let departed = session
                    .current()
                    .and_then(|v| v.player(SlotId::of::<1>()))
                    .and_then(|p| p.unit);
                if ready
                    && let Some(departed) = departed
                    && !waiting
                    && sent < orders.len()
                {
                    let issued = orders[sent](departed);
                    let mut ready = session.seated().expect("seated");
                    let seen = ready.latest();
                    if ready
                        .issue_unchecked(issued, seen, |outgoing| {
                            link.send(&outgoing.clone().message())
                        })
                        .is_ok()
                    {
                        sent += 1;
                        waiting = true;
                    }
                }
                if let Some(tick) = session.end_turn()
                    && link.send(&ClientMsg::Ack { tick }).is_err()
                {
                    break;
                }
            }
            Ingested::Over { .. } | Ingested::Aborted { .. } => break,
            _ => {}
        }
    }
    refusals
}

fn spawn_leaver(address: String) -> thread::JoinHandle<()> {
    use dotaoss_proto::{ClientMsg, SeatKey};
    thread::spawn(move || {
        let (mut link, seated) = crate::common::join_seat(
            &address,
            "leaver",
            HeroId::SHADOW_FIEND,
            Some(SeatKey([2; 32])),
        )
        .expect("leaver seated");
        let mut seat = Seat::new(seated, SessionOptions::default());
        let mut ticks = 0u32;
        for _ in 0..200 {
            let Ok(Some(msg)) = link.recv() else { break };
            if let Ingested::Tick { .. } = seat.ingest(msg, &mut ()).expect("sound") {
                ticks += 1;
                if let Some(tick) = seat.session_mut().and_then(|s| s.end_turn())
                    && link.send(&ClientMsg::Ack { tick }).is_err()
                {
                    break;
                }
                if ticks == 2 {
                    link.send(&ClientMsg::Match(dotaoss_proto::MatchAction::Leave))
                        .expect("send Leave");
                    break;
                }
            }
        }
    })
}

#[test]
fn a_departed_players_hero_stays_uncontrollable_and_unremovable_with_cheats_on() {
    use dotaoss_proto::{ClientMsg, NavTarget, SeatKey, Team};

    let make_seat = |key: u8, name: &str, team: Team| ReservedSeat {
        version: dotaoss_server::lobby::VersionSource::Client,
        key: SeatKey([key; 32]),
        name: name.to_owned(),
        team,
        kind: None,
    };
    let mut o = opts(true, None);
    o.players = 3;
    o.lobby_cheats = true;
    o.reserved = vec![
        make_seat(1, "keeper", Team::Radiant),
        make_seat(2, "leaver", Team::Radiant),
        make_seat(3, "enemy", Team::Dire),
    ];
    let (address, server) = serve(o);
    let leaver = spawn_leaver(address.clone());

    let (departed_tx, departed_rx) = std::sync::mpsc::channel();
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let addr_enemy = address.clone();
    let enemy = thread::spawn(move || {
        let enemy_orders: [fn(dotaoss_proto::EntityId) -> IssuedOrder; 3] = [
            |unit| {
                IssuedOrder::unit(
                    Some(unit),
                    Order::Move {
                        target: NavTarget::None,
                    },
                )
            },
            |unit| IssuedOrder::cheat_on(Some(unit), Cheat::RemoveHero),
            |unit| IssuedOrder::cheat_on(Some(unit), Cheat::Suicide),
        ];
        probe_departed_hero_orders(&addr_enemy, "enemy", 3, &enemy_orders, departed_rx, done_tx)
    });

    let (mut link, seated) = crate::common::join_seat(
        &address,
        "keeper",
        HeroId::SHADOW_FIEND,
        Some(SeatKey([1; 32])),
    )
    .expect("keeper seated");
    let mut seat = Seat::new(seated, SessionOptions::default());
    // An allied teammate inherits unit control of an abandoned ally, but cheats remain refused on
    // another real player's hero.
    let orders = [
        Cheat::RemoveHero,
        Cheat::Suicide,
        Cheat::Levels { count: 1 },
    ];
    let (mut leaver_gone, mut forwarded, mut all_vision, mut enemy_done) =
        (false, false, false, false);
    let (mut sent, mut waiting) = (0usize, false);
    let mut refusals = Vec::new();
    let mut last_view = None;
    for _ in 0..2_000 {
        if !enemy_done && done_rx.try_recv().is_ok() {
            enemy_done = true;
        }
        if refusals.len() == orders.len() && enemy_done {
            break;
        }
        let msg = link.recv().expect("recv").expect("open");
        match seat.ingest(msg, &mut ()).expect("sound") {
            Ingested::Passed(boxed) => {
                if matches!(
                    *boxed,
                    ServerMsg::ParticipantLeft {
                        slot: Some(slot),
                        ..
                    } if slot == SlotId::of::<1>()
                ) {
                    leaver_gone = true;
                }
            }
            Ingested::Rejected { reason, .. } => {
                refusals.push(reason);
                waiting = false;
            }
            Ingested::Tick { .. } => {
                let session = seat.session_mut().expect("started");
                let view = session.current().expect("view").clone();
                if !all_vision {
                    send_order(
                        &mut link,
                        session,
                        IssuedOrder::cheat(Cheat::AllVision { on: true }),
                    );
                    all_vision = true;
                } else if leaver_gone && !waiting && sent < orders.len() {
                    let departed_hero = view
                        .player(SlotId::of::<1>())
                        .and_then(|p| p.unit)
                        .expect("departed");
                    if !forwarded {
                        departed_tx.send(()).expect("notify enemy probe thread");
                        forwarded = true;
                    }
                    send_order(
                        &mut link,
                        session,
                        IssuedOrder::cheat_on(Some(departed_hero), orders[sent]),
                    );
                    sent += 1;
                    waiting = true;
                }
                last_view = Some(view);
                if let Some(tick) = session.end_turn() {
                    link.send(&ClientMsg::Ack { tick }).expect("acked");
                }
            }
            Ingested::Over { .. } | Ingested::Aborted { .. } => break,
            _ => {}
        }
    }
    assert!(leaver_gone, "leaver's PlayerLeft was heard");
    assert_eq!(
        refusals,
        vec![RejectReason::NotYourUnit; orders.len()],
        "cheats targeting a departed teammate's hero must be refused with NotYourUnit"
    );
    let view = last_view.expect("a snapshot");
    assert!(
        view.player(SlotId::of::<1>())
            .is_some_and(|p| p.respawn_left.is_zero()),
        "departed player's hero stayed in the match and alive"
    );
    link.send(&ClientMsg::Match(dotaoss_proto::MatchAction::Leave))
        .expect("send Leave");
    drop(link);
    leaver.join().expect("leaver thread");
    let enemy_refusals = enemy.join().expect("enemy thread");
    assert_eq!(
        enemy_refusals,
        vec![RejectReason::NotYourUnit; 3],
        "an enemy must not control or cheat a departed player's hero"
    );
    server.join().expect("server thread");
}

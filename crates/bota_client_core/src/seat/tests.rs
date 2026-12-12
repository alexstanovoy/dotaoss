use bota_proto::{
    HeroId, MapId, MatchInfo, ObjectiveSet, Pick, RuneSet, ServerMsg, SlotId, Team, TickMode, Vec2,
};

use super::Seat;
use crate::session::{IngestError, Ingested, SessionError, SessionOptions};

fn info(trees: Vec<Vec2>) -> MatchInfo {
    MatchInfo {
        match_id: 1,
        map: MapId(0),
        tick_rate: 30,
        trees,
        terrain_cells: 128,
        terrain_rle: vec![(16384, 0x80)],
        opaque_cells: Vec::new(),
        mode: TickMode::Lockstep,
        picks: vec![Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::PUDGE,
        }],
        shop: Vec::new(),
        fountains: [Vec2::ZERO; 2],
        secret_shops: Vec::new(),
        neutral_items: false,
        cheats: false,
        catalogue: bota_core::Catalogue::FULL.prefix(),
        rules: bota_proto::MatchRules {
            pregame_ticks: 0,
            shop_range: 0,
            objectives: ObjectiveSet::NONE,
            runes: RuneSet::NONE,
            universal_shop: false,
            ..bota_core::rules_for(MapId(0), bota_proto::RulePreset::SoloMid)
        },
    }
}

fn trees() -> Vec<Vec2> {
    vec![Vec2::from_ints(128, 256), Vec2::from_ints(512, 64)]
}

fn scenery(map: u16, trees: Vec<Vec2>) -> ServerMsg {
    ServerMsg::Scenery {
        map: MapId(map),
        trees,
    }
}

fn welcome() -> ServerMsg {
    ServerMsg::Welcome {
        player_id: bota_proto::PlayerId(1),
        slot: None,
        tick_rate: 30,
        mode: TickMode::Realtime,
    }
}

#[test]
fn scenery_reconnect_keeps_the_same_trees_and_starts_the_match() {
    let mut seat = Seat::watching(SessionOptions::default());
    for _ in 0..2 {
        seat.ingest(welcome(), &mut ())
            .expect("a fresh connection welcomed");
        seat.ingest(scenery(0, trees()), &mut ())
            .expect("the same scenery on a fresh connection");
    }
    assert!(matches!(
        seat.ingest(
            ServerMsg::MatchStart {
                info: info(trees())
            },
            &mut ()
        ),
        Ok(Ingested::Started { .. })
    ));
    assert_eq!(
        refusal(&mut seat, scenery(0, trees())),
        "server sent Scenery after MatchStart"
    );
}

#[test]
fn scenery_reconnect_refuses_changed_scenery_and_duplicate_on_one_connection() {
    for changed in [scenery(1, trees()), scenery(0, Vec::new())] {
        let mut seat = Seat::watching(SessionOptions::default());
        seat.ingest(welcome(), &mut ()).expect("welcomed");
        seat.ingest(scenery(0, trees()), &mut ())
            .expect("the first scenery");
        seat.ingest(welcome(), &mut ()).expect("welcomed again");
        assert_eq!(refusal(&mut seat, changed), "server told another scenery");
    }
    let mut seat = Seat::watching(SessionOptions::default());
    seat.ingest(scenery(0, trees()), &mut ())
        .expect("the first scenery");
    seat.ingest(welcome(), &mut ()).expect("welcomed again");
    seat.ingest(scenery(0, trees()), &mut ())
        .expect("the repeated scenery");
    assert_eq!(
        refusal(&mut seat, scenery(0, trees())),
        "server sent Scenery twice"
    );
}

/// What the seat refused a message with.
fn refusal(seat: &mut Seat, msg: ServerMsg) -> &'static str {
    match seat.ingest(msg, &mut ()) {
        Err(IngestError::Session(SessionError::Stream(why))) => why,
        other => panic!("the seat took it: {other:?}"),
    }
}

#[test]
fn a_match_that_states_the_trees_it_was_told_starts() {
    let mut seat = Seat::watching(SessionOptions::default());
    assert!(matches!(
        seat.ingest(scenery(0, trees()), &mut ()),
        Ok(Ingested::Passed(_))
    ));
    assert_eq!(
        seat.scenery().map(|(map, t)| (map, t.len())),
        Some((MapId(0), 2))
    );
    let started = seat.ingest(
        ServerMsg::MatchStart {
            info: info(trees()),
        },
        &mut (),
    );
    assert!(
        matches!(started, Ok(Ingested::Started { .. })),
        "{started:?}"
    );
}

#[test]
fn a_match_start_with_other_trees_than_the_scenery_told_is_refused() {
    let mut seat = Seat::watching(SessionOptions::default());
    seat.ingest(scenery(0, Vec::new()), &mut ())
        .expect("passed");
    let why = refusal(
        &mut seat,
        ServerMsg::MatchStart {
            info: info(trees()),
        },
    );
    assert_eq!(why, "server told another scenery");
}

#[test]
fn a_match_start_on_another_map_than_the_scenery_told_is_refused() {
    let mut seat = Seat::watching(SessionOptions::default());
    seat.ingest(scenery(1, trees()), &mut ()).expect("passed");
    let why = refusal(
        &mut seat,
        ServerMsg::MatchStart {
            info: info(trees()),
        },
    );
    assert_eq!(why, "server told another scenery");
}

#[test]
fn scenery_told_twice_before_the_start_is_refused() {
    let mut seat = Seat::watching(SessionOptions::default());
    seat.ingest(scenery(0, trees()), &mut ()).expect("passed");
    assert_eq!(
        refusal(&mut seat, scenery(0, trees())),
        "server sent Scenery twice"
    );
}

#[test]
fn scenery_refuses_retired_map_ids() {
    for id in [2u16, 3] {
        let mut seat = Seat::watching(SessionOptions::default());
        assert_eq!(
            seat.ingest(scenery(id, trees()), &mut ()),
            Err(IngestError::Session(SessionError::UnsupportedMap(MapId(
                id
            ))))
        );
    }
}

#[test]
fn scenery_after_the_match_start_is_a_stream_error() {
    let mut seat = Seat::watching(SessionOptions::default());
    seat.ingest(
        ServerMsg::MatchStart {
            info: info(trees()),
        },
        &mut (),
    )
    .expect("started");
    assert_eq!(
        refusal(&mut seat, scenery(0, trees())),
        "server sent Scenery after MatchStart"
    );
}

fn team_pick(index: u8) -> Pick {
    Pick {
        slot: SlotId(index),
        team: if index < 5 { Team::Radiant } else { Team::Dire },
        hero: HeroId::PUDGE,
    }
}

fn team_view(statics: &crate::MatchStatic, team: Team, tick: u32) -> bota_proto::WorldView {
    let players = statics
        .roster()
        .iter()
        .map(|pick| {
            let friendly = pick.team == team;
            bota_proto::PlayerView {
                slot: pick.slot,
                team: pick.team,
                hero: pick.hero,
                unit: None,
                level: 1,
                xp: 0,
                gold: friendly.then_some(600),
                stash: friendly.then(Vec::new),
                kit: None,
                kills: 0,
                deaths: 0,
                assists: 0,
                respawn_left: 1,
                creep_score: None,
                seen_at: friendly.then_some(tick),
                backpack: None,
                bought_back_at: None,
                buyback: None,
                upgrades: None,
                scepter_active: None,
                current_net_worth: None,
                courier_bag: None,
                courier_respawn_left: None,
                reliable_gold: None,
                abandoned: false,
                death_cost: None,
                death_time: None,
            }
        })
        .collect();
    bota_proto::WorldView {
        tick,
        viewer: Some(team),
        players,
        ..Default::default()
    }
}

#[test]
fn ten_sessions_share_team_views_with_wire_parity_and_two_frame_retention() {
    use crate::{ClientSession, MatchStatic, SharedTeamView};
    use bota_proto::{LEN_PREFIX, decode_payload, encode_frame_to_vec};
    use std::sync::Arc;

    let mut match_info = info(Vec::new());
    match_info.picks = (0..10).map(team_pick).collect();
    let statics = MatchStatic::new(&match_info).unwrap();
    let mut local: Vec<_> = statics
        .roster()
        .iter()
        .map(|pick| {
            ClientSession::seat(statics.clone(), pick.slot, None, SessionOptions::default())
                .unwrap()
        })
        .collect();
    let mut wire = local.clone();
    let mut history = Vec::new();
    for tick in 1..=8 {
        for team in [Team::Radiant, Team::Dire] {
            let view = Arc::new(team_view(&statics, team, tick));
            let shared = SharedTeamView::new(&statics, view.clone()).unwrap();
            let bytes = encode_frame_to_vec(&ServerMsg::Snapshot {
                view: (*view).clone(),
            })
            .unwrap();
            for (local, wire) in local
                .iter_mut()
                .zip(&mut wire)
                .filter(|(seat, _)| seat.team() == team)
            {
                assert_eq!(
                    local.ingest_shared_team_view(&shared).unwrap(),
                    wire.ingest(decode_payload(&bytes[LEN_PREFIX..]).unwrap(), &mut ())
                        .unwrap(),
                );
                let end = ServerMsg::Events {
                    tick,
                    events: vec![],
                };
                assert_eq!(
                    local.ingest(end.clone(), &mut ()),
                    wire.ingest(end, &mut ())
                );
                assert_eq!(local, wire);
                assert!(core::ptr::eq(local.current().unwrap(), view.as_ref()));
            }
            let other = local.iter_mut().find(|seat| seat.team() != team).unwrap();
            assert_eq!(
                other.ingest_shared_team_view(&shared),
                Err(SessionError::WrongViewer(Some(team), other.team())),
            );
            drop(shared);
            assert_eq!(Arc::strong_count(&view), 6);
            history.push((tick, Arc::downgrade(&view)));
        }
        assert!(
            history
                .iter()
                .all(|(at, view)| view.strong_count() == if *at + 1 < tick { 0 } else { 5 })
        );
    }
}

#[test]
fn a_shared_team_view_rejects_enemy_private_fields_before_fanout() {
    let mut match_info = info(Vec::new());
    match_info.picks = (0..10).map(team_pick).collect();
    let statics = crate::MatchStatic::new(&match_info).unwrap();
    let mut view = team_view(&statics, Team::Radiant, 1);
    view.players[5].gold = Some(700);
    assert_eq!(
        crate::SharedTeamView::new(&statics, view.into()).unwrap_err(),
        SessionError::Stream("a side's view tells what the other side keeps to itself"),
    );
}

#[test]
fn a_shared_team_view_is_bound_to_the_match_descriptor_instance() {
    use crate::{ClientSession, MatchStatic, SharedTeamView};

    let match_info = info(Vec::new());
    let statics = MatchStatic::new(&match_info).unwrap();
    let other = MatchStatic::new(&match_info).unwrap();
    let shared = SharedTeamView::new(&other, team_view(&other, Team::Radiant, 1).into()).unwrap();
    let mut seat =
        ClientSession::seat(statics, SlotId(0), None, SessionOptions::default()).unwrap();
    assert_eq!(
        seat.ingest_shared_team_view(&shared).unwrap_err(),
        SessionError::Stream("shared view belongs to another match"),
    );
}

#[test]
fn a_snapshot_without_a_viewer_cannot_be_shared_as_a_team_view() {
    use crate::{MatchStatic, SharedTeamView};

    let statics = MatchStatic::new(&info(Vec::new())).unwrap();
    let mut view = team_view(&statics, Team::Radiant, 1);
    view.viewer = None;
    assert_eq!(
        SharedTeamView::new(&statics, view.into()).unwrap_err(),
        SessionError::Stream("a shared view requires a playable team"),
    );
}

#[test]
fn a_spectator_cannot_ingest_a_shared_team_view() {
    use crate::{ClientSession, MatchStatic, SharedTeamView};

    let statics = MatchStatic::new(&info(Vec::new())).unwrap();
    let shared =
        SharedTeamView::new(&statics, team_view(&statics, Team::Radiant, 1).into()).unwrap();
    let mut spectator = ClientSession::spectator(statics, SessionOptions::default());
    assert_eq!(
        spectator.ingest_shared_team_view(&shared).unwrap_err(),
        SessionError::Stream("a shared team view requires a seat"),
    );
}

#[test]
fn pre_match_start_rejects_duplicate_lobby_and_invalid_seat_slots() {
    use bota_proto::{LobbySlot, PickPhase, PlayerId, SeatIdentity};

    let lobby = |slots: Vec<SlotId>| ServerMsg::LobbyState {
        slots: slots
            .into_iter()
            .map(|slot| LobbySlot {
                slot,
                team: Team::Radiant,
                name: "p".into(),
                role: None,
                hero: None,
                ready: false,
            })
            .collect(),
        same_heroes: false,
        pick: PickPhase::Waiting,
        heroes: Vec::new(),
        catalogue: bota_core::Catalogue::FULL.prefix(),
    };
    let mut seat = Seat::watching(SessionOptions::default());
    assert_eq!(
        refusal(&mut seat, lobby(vec![SlotId(0), SlotId(0)])),
        "lobby repeats a slot"
    );
    // A refusal ends the stream, so each case starts a stream of its own.
    let lobbied = || {
        let mut seat = Seat::watching(SessionOptions::default());
        seat.ingest(lobby(vec![SlotId(0)]), &mut ())
            .expect("valid lobby");
        seat
    };
    for bad in [SlotId(255), SlotId(3)] {
        assert_eq!(
            refusal(
                &mut lobbied(),
                ServerMsg::SeatIdentity(SeatIdentity {
                    slot: bad,
                    name: "rogue".into(),
                    bot: false,
                    version: None,
                })
            ),
            "seat identity names an unknown slot"
        );
    }
    assert_eq!(
        refusal(
            &mut lobbied(),
            ServerMsg::ParticipantLeft {
                player_id: PlayerId(1),
                slot: Some(SlotId(255)),
            }
        ),
        "slot is outside the supported seat range"
    );
}

#[test]
fn pre_match_start_match_aborted_rejects_invalid_stats() {
    use bota_proto::{AbortReason, MatchLeave, MatchStats, SlotStats};

    let stat = |slot| SlotStats {
        slot,
        kills: 0,
        deaths: 0,
        assists: 0,
        last_hits: 0,
        denies: 0,
        net_worth: 0,
        hero_damage: 0,
        structure_damage: 0,
        current_net_worth: 0,
    };
    for stats in [
        MatchStats {
            duration: 0,
            slots: vec![stat(SlotId(255))],
            leaves: Vec::new(),
        },
        MatchStats {
            duration: 0,
            slots: vec![stat(SlotId(1)), stat(SlotId(0))],
            leaves: Vec::new(),
        },
        MatchStats {
            duration: 0,
            slots: Vec::new(),
            leaves: vec![MatchLeave {
                slot: SlotId(255),
                tick: 0,
            }],
        },
    ] {
        let mut aborted = Seat::watching(SessionOptions::default());
        assert!(matches!(
            aborted.ingest(
                ServerMsg::MatchAborted {
                    reason: AbortReason::Stopped,
                    stats: Some(stats),
                },
                &mut (),
            ),
            Err(IngestError::Session(SessionError::Stream(_)))
        ));
    }
}

#[test]
fn a_stream_error_ends_the_stream_before_a_later_valid_snapshot() {
    let started = || {
        let mut seat = Seat::watching(SessionOptions::default());
        let start = ServerMsg::MatchStart {
            info: info(trees()),
        };
        seat.ingest(start, &mut ()).expect("started");
        seat
    };
    let snapshot = |seat: &Seat| {
        let statics = seat.session.as_ref().expect("a session").statics();
        let mut view = team_view(statics, Team::Radiant, 1);
        view.viewer = None;
        ServerMsg::Snapshot { view }
    };
    let mut healthy = started();
    let accepted = healthy.ingest(snapshot(&healthy), &mut ());
    assert!(
        matches!(accepted, Ok(Ingested::Snapshot { .. })),
        "{accepted:?}"
    );
    let mut broken = started();
    assert_eq!(
        refusal(&mut broken, scenery(2, trees())),
        "server sent Scenery after MatchStart"
    );
    let later = snapshot(&broken);
    assert_eq!(
        refusal(&mut broken, later),
        "server stream already broke the match rules"
    );
}

#[test]
fn a_lobby_past_its_bounds_breaks_the_stream_and_is_not_kept() {
    let row = |slot: u8, name: String| bota_proto::LobbySlot {
        slot: SlotId(slot),
        team: Team::Radiant,
        name,
        role: None,
        hero: None,
        ready: false,
    };
    let state = |slots| bota_proto::ServerMsg::LobbyState {
        slots,
        same_heroes: true,
        pick: bota_proto::PickPhase::Waiting,
        heroes: Vec::new(),
        catalogue: bota_core::Catalogue::FULL.prefix(),
    };
    let crowded = (0..=crate::MAX_SEATS as u8)
        .map(|slot| row(slot, "seat".to_owned()))
        .collect();
    let long = vec![row(
        0,
        "n".repeat(bota_core::rules::MAX_SHOWN_NAME_BYTES + 1),
    )];
    let lobby = |heroes| ServerMsg::LobbyState {
        slots: Vec::new(),
        same_heroes: true,
        pick: bota_proto::PickPhase::Waiting,
        heroes,
        catalogue: bota_core::Catalogue::FULL.prefix(),
    };
    let every: Vec<_> = (0..bota_core::HEROES.len() as u16).map(HeroId).collect();
    let mut seat = Seat::watching(SessionOptions::default());
    let all = lobby(every.clone());
    assert_eq!(
        seat.ingest(all.clone(), &mut ()),
        Ok(Ingested::Passed(Box::new(all)))
    );
    for (msg, field, limit) in [
        (state(crowded), "LobbyState.slots", crate::MAX_SEATS),
        (
            state(long),
            "LobbySlot.name",
            bota_core::rules::MAX_SHOWN_NAME_BYTES,
        ),
        (
            lobby(vec![HeroId::PUDGE; every.len() + 1]),
            "LobbyState.heroes",
            every.len(),
        ),
    ] {
        let mut seat = Seat::watching(SessionOptions::default());
        assert_eq!(
            seat.ingest(msg, &mut ()),
            Err(IngestError::Session(SessionError::LimitExceeded {
                field,
                actual: limit + 1,
                limit
            }))
        );
        assert!(seat.session().is_none());
        assert_eq!(
            refusal(&mut seat, welcome()),
            "server stream already broke the match rules"
        );
    }
}
